//! durable nonce 账户 —— 把"时间窗"换成"一次性票据"。
//!
//! 普通交易靠 blockhash 的新鲜度防重放，代价是必须在线、必须在 150 个 slot 内上链。
//! 离线签名、多签审批、托管放款这类场景等不了那么久，于是有了 nonce 账户：
//!
//! - 账户里存着一个 `durable_nonce`（一个 32 字节 hash）；
//! - 交易把 `durable_nonce` 当作 `recent_blockhash` 填进去，**跳过**年龄检查；
//! - 交易成功后，nonce 立刻推进成当前最新 blockhash，旧签名随之作废。
//!
//! 所以它的防重放语义是"一次性票据"：签一次只能用一次，用掉就换票。

use sha2::{Digest, Sha256};

use crate::blockhash::Hash;
use crate::tx::Pubkey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonceAccount {
    pub address: Pubkey,
    pub authority: Pubkey,
    /// 当前这张"票"的值，交易里填在 `recent_blockhash` 位置。
    pub durable_nonce: Hash,
}

impl NonceAccount {
    pub fn new(authority: Pubkey, initial_nonce: Hash) -> Self {
        Self {
            address: Self::derive_address(&authority, &initial_nonce),
            authority,
            durable_nonce: initial_nonce,
        }
    }

    /// 真实链上 nonce 账户是独立的系统账户，地址由 `CreateAccount` 时随机生成；
    /// 这里用 (authority, nonce) 派生，保证 demo 可复现。
    pub fn derive_address(authority: &Pubkey, nonce: &Hash) -> Pubkey {
        let mut hasher = Sha256::new();
        hasher.update(b"solana-replay-demo/nonce-account");
        hasher.update(authority);
        hasher.update(nonce);
        hasher.finalize().into()
    }

    /// 交易里的 `recent_blockhash` 必须**等于**账户里的 nonce 值，否则拒绝。
    pub fn verify(&self, tx_blockhash: &Hash) -> bool {
        &self.durable_nonce == tx_blockhash
    }

    /// 交易成功后推进 nonce：换成当前 bank 的最新 blockhash。
    pub fn advance(&mut self, new_nonce: Hash) {
        self.durable_nonce = new_nonce;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonce_is_single_use() {
        let authority = [1u8; 32];
        let mut account = NonceAccount::new(authority, [42u8; 32]);
        assert!(account.verify(&[42u8; 32]));

        account.advance([43u8; 32]);
        assert!(!account.verify(&[42u8; 32]));
        assert!(account.verify(&[43u8; 32]));
    }
}
