//! `Bank`：把三层防重放拼起来的地方。
//!
//! 处理一笔交易的顺序和真实 runtime 一致：
//!
//! ```text
//! ① 验签        -> SignatureFailure        （签名不覆盖当前 message 就出局）
//! ② 查重        -> AlreadyProcessed        （签名处理过就出局）
//! ③ 查有效期    -> BlockhashNotFound        （blockhash 太老/没见过就出局）
//!    走 nonce 的 -> BlockhashNotValidForNonce（nonce 不匹配就出局）
//! ④ 执行指令    -> InsufficientFunds
//! ⑤ 记账 + 推进 nonce
//! ```
//!
//! 注意 ② 在 ③ 之前：一笔被重放的交易哪怕 blockhash 还新鲜，也会先撞上 `AlreadyProcessed`。

use std::collections::HashMap;
use std::fmt;

use sha2::{Digest, Sha256};

use crate::blockhash::{BlockhashQueue, Hash, MAX_PROCESSING_AGE};
use crate::nonce::NonceAccount;
use crate::tx::{Instruction, Pubkey, Signature, Transaction};

pub type Slot = u64;

/// 错误变体名对齐 `solana_sdk::transaction::TransactionError`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxError {
    /// 签名与 message 不匹配（含被篡改的 blockhash / 金额）。
    SignatureFailure,
    /// 签名者不是 fee payer，或 nonce authority 没签。
    MissingRequiredSignature,
    /// 这个签名已经处理过了。
    AlreadyProcessed,
    /// blockhash 不在队列里，或年龄超过 150 个 slot。
    BlockhashNotFound,
    /// 走 nonce 路径时，交易里的 blockhash 与账户里的 nonce 不一致。
    BlockhashNotValidForNonce,
    NonceAccountNotFound,
    InsufficientFunds,
}

impl TxError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignatureFailure => "SignatureFailure",
            Self::MissingRequiredSignature => "MissingRequiredSignature",
            Self::AlreadyProcessed => "AlreadyProcessed",
            Self::BlockhashNotFound => "BlockhashNotFound",
            Self::BlockhashNotValidForNonce => "BlockhashNotValidForNonce",
            Self::NonceAccountNotFound => "NonceAccountNotFound",
            Self::InsufficientFunds => "InsufficientFunds",
        }
    }

    /// 给 demo 输出用的中文解释。
    pub fn explain(self) -> &'static str {
        match self {
            Self::SignatureFailure => {
                "签名与 message 不匹配：篡改 blockhash / 金额 / 收款人都会导致签名失效"
            }
            Self::MissingRequiredSignature => {
                "缺少必要签名：签名者不是 fee payer 或 nonce authority"
            }
            Self::AlreadyProcessed => "签名已处理过：status cache 命中，重放被拦下",
            Self::BlockhashNotFound => "blockhash 已过期或从未见过：超出 150 个 slot 的有效窗口",
            Self::BlockhashNotValidForNonce => "nonce 不匹配：这张票据已经被用掉了",
            Self::NonceAccountNotFound => "nonce 账户不存在",
            Self::InsufficientFunds => "余额不足",
        }
    }
}

impl fmt::Display for TxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for TxError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxOutcome {
    pub slot: Slot,
    pub lamports_transferred: u64,
    /// 如果这笔交易推进了 durable nonce，记录推进后的值。
    pub nonce_advanced_to: Option<Hash>,
}

/// 一个极简的 bank：持有 blockhash 队列、status cache、nonce 账户和余额表。
pub struct Bank {
    slot: Slot,
    blockhash_queue: BlockhashQueue,
    /// signature -> 处理时的 slot。真实实现是 fork 感知的 StatusCache。
    status_cache: HashMap<Signature, Slot>,
    nonce_accounts: HashMap<Pubkey, NonceAccount>,
    balances: HashMap<Pubkey, u64>,
}

impl Default for Bank {
    fn default() -> Self {
        Self::new()
    }
}

impl Bank {
    pub fn new() -> Self {
        let mut blockhash_queue = BlockhashQueue::new();
        let genesis = BlockhashQueue::derive(&[0u8; 32], 0);
        blockhash_queue.push(genesis);
        Self {
            slot: 0,
            blockhash_queue,
            status_cache: HashMap::new(),
            nonce_accounts: HashMap::new(),
            balances: HashMap::new(),
        }
    }

    // ---------- 状态读取 ----------

    pub fn slot(&self) -> Slot {
        self.slot
    }

    /// 当前应该用来签名的 blockhash。
    pub fn latest_blockhash(&self) -> Hash {
        self.blockhash_queue.last()
    }

    pub fn blockhash_age(&self, hash: &Hash) -> Option<usize> {
        self.blockhash_queue.get_hash_age(hash)
    }

    pub fn balance(&self, pubkey: &Pubkey) -> u64 {
        self.balances.get(pubkey).copied().unwrap_or(0)
    }

    pub fn is_processed(&self, signature: &Signature) -> bool {
        self.status_cache.contains_key(signature)
    }

    pub fn nonce_account(&self, address: &Pubkey) -> Option<&NonceAccount> {
        self.nonce_accounts.get(address)
    }

    // ---------- 状态变更 ----------

    pub fn deposit(&mut self, pubkey: Pubkey, lamports: u64) {
        *self.balances.entry(pubkey).or_insert(0) += lamports;
    }

    /// 推进一个 slot：产出新的 blockhash。老 hash 的年龄随之 +1。
    pub fn advance_slot(&mut self) -> Hash {
        let prev = self.blockhash_queue.last();
        self.slot += 1;
        let hash = BlockhashQueue::derive(&prev, self.slot);
        self.blockhash_queue.push(hash);
        hash
    }

    pub fn advance_slots(&mut self, n: u64) -> Hash {
        let mut last = self.latest_blockhash();
        for _ in 0..n {
            last = self.advance_slot();
        }
        last
    }

    /// 开一个 nonce 账户，初始 nonce = 当前最新 blockhash。
    pub fn create_nonce_account(&mut self, authority: Pubkey) -> Pubkey {
        let account = NonceAccount::new(authority, self.latest_blockhash());
        let address = account.address;
        self.nonce_accounts.insert(address, account);
        address
    }

    /// **仅供演示**：清空 status cache，模拟缓存被裁剪、或者换了一台没同步过这笔交易的节点。
    ///
    /// 清空之后重放之所以还能被挡住，靠的就是 blockhash 过期或 nonce 推进——
    /// 这正是"纵深防御"的意义：任何一层单独失效都不至于失守。
    pub fn clear_status_cache(&mut self) {
        self.status_cache.clear();
    }

    // ---------- 核心：处理交易 ----------

    pub fn process_transaction(&mut self, tx: &Transaction) -> Result<TxOutcome, TxError> {
        // ① 签名必须覆盖当前 message
        if !tx.verify() {
            return Err(TxError::SignatureFailure);
        }
        if tx.signer != tx.message.payer {
            return Err(TxError::MissingRequiredSignature);
        }

        // ② 签名去重
        if self.status_cache.contains_key(&tx.signature) {
            return Err(TxError::AlreadyProcessed);
        }

        // ③ 有效期：走 nonce 的交易跳过年龄检查
        let mut nonce_account_to_advance = None;
        for ix in &tx.message.instructions {
            if let Instruction::AdvanceNonce {
                nonce_account,
                authority,
            } = ix
            {
                let account = self
                    .nonce_accounts
                    .get(nonce_account)
                    .ok_or(TxError::NonceAccountNotFound)?;
                if &account.authority != authority || authority != &tx.signer {
                    return Err(TxError::MissingRequiredSignature);
                }
                if !account.verify(&tx.message.recent_blockhash) {
                    return Err(TxError::BlockhashNotValidForNonce);
                }
                nonce_account_to_advance = Some(*nonce_account);
            }
        }
        if nonce_account_to_advance.is_none() {
            self.check_blockhash_age(&tx.message.recent_blockhash)?;
        }

        // ④ 执行
        let lamports_transferred = self.execute(&tx.message.instructions)?;

        // ⑤ 记账：签名进 status cache，nonce 推进
        self.status_cache.insert(tx.signature, self.slot);
        let nonce_advanced_to = match nonce_account_to_advance {
            Some(address) => {
                let current = self
                    .nonce_accounts
                    .get(&address)
                    .map(|account| account.durable_nonce)
                    .unwrap_or_default();
                let new_nonce = self.next_durable_nonce(&current);
                if let Some(account) = self.nonce_accounts.get_mut(&address) {
                    account.advance(new_nonce);
                }
                Some(new_nonce)
            }
            None => None,
        };

        Ok(TxOutcome {
            slot: self.slot,
            lamports_transferred,
            nonce_advanced_to,
        })
    }

    fn check_blockhash_age(&self, hash: &Hash) -> Result<(), TxError> {
        match self.blockhash_queue.get_hash_age(hash) {
            // 从未见过（或已被挤出 300 条队列）
            None => Err(TxError::BlockhashNotFound),
            // 还在队列里，但超过有效窗口
            Some(age) if age > MAX_PROCESSING_AGE => Err(TxError::BlockhashNotFound),
            Some(_) => Ok(()),
        }
    }

    /// 先算全部增减、校验余额，再一次性落账，避免"半途失败留下脏状态"。
    fn execute(&mut self, instructions: &[Instruction]) -> Result<u64, TxError> {
        let mut deltas: HashMap<Pubkey, i128> = HashMap::new();
        let mut transferred = 0u64;

        for ix in instructions {
            if let Instruction::Transfer { from, to, lamports } = ix {
                *deltas.entry(*from).or_default() -= *lamports as i128;
                *deltas.entry(*to).or_default() += *lamports as i128;
                transferred += lamports;
            }
        }

        for (pubkey, delta) in &deltas {
            if *delta < 0 && self.balance(pubkey) as i128 + *delta < 0 {
                return Err(TxError::InsufficientFunds);
            }
        }

        for (pubkey, delta) in deltas {
            let entry = self.balances.entry(pubkey).or_insert(0);
            *entry = (*entry as i128 + delta) as u64;
        }

        Ok(transferred)
    }

    /// 计算下一个 nonce 值。
    ///
    /// 这里有个容易被忽略的坑：新 nonce **必须**和旧值不同。如果偷懒写成
    /// "nonce = 当前最新 blockhash"，而账户创建和这笔交易恰好发生在同一个 slot，
    /// 新旧值就会相同——重放又会通过。真实 runtime 把 recent blockhashes 里最老和
    /// 最新的 hash 混在一起哈希，正是为了保证一定推进；这里用 (旧 nonce, 最新
    /// blockhash, slot) 派生，同样保证单调推进且不可预测。
    fn next_durable_nonce(&self, current: &Hash) -> Hash {
        let mut hasher = Sha256::new();
        hasher.update(b"solana-replay-demo/next-nonce");
        hasher.update(current);
        hasher.update(self.blockhash_queue.last());
        hasher.update(self.slot.to_le_bytes());
        hasher.finalize().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keypair, pubkey, transfer_tx};

    #[test]
    fn fresh_transaction_succeeds() {
        let mut bank = Bank::new();
        let alice = keypair(1);
        let bob = keypair(2);
        bank.deposit(pubkey(&alice), 1_000_000);

        let tx = transfer_tx(&alice, pubkey(&bob), 1_000, bank.latest_blockhash());
        let outcome = bank.process_transaction(&tx).unwrap();

        assert_eq!(outcome.lamports_transferred, 1_000);
        assert_eq!(bank.balance(&pubkey(&alice)), 999_000);
        assert_eq!(bank.balance(&pubkey(&bob)), 1_000);
    }

    #[test]
    fn replay_is_already_processed() {
        let mut bank = Bank::new();
        let alice = keypair(1);
        let bob = keypair(2);
        bank.deposit(pubkey(&alice), 1_000_000);

        let tx = transfer_tx(&alice, pubkey(&bob), 1_000, bank.latest_blockhash());
        bank.process_transaction(&tx).unwrap();
        assert_eq!(
            bank.process_transaction(&tx),
            Err(TxError::AlreadyProcessed)
        );
        assert_eq!(bank.balance(&pubkey(&bob)), 1_000);
    }
}
