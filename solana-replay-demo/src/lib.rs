//! Solana 防重放机制的最小可运行模型。
//!
//! Solana 没有以太坊那样的账户 nonce，它靠三层机制挡住重放：
//!
//! 1. **时间窗**：交易必须引用一个 recent blockhash，该 hash 只在最近 150 个 slot 内有效
//!    （`MAX_PROCESSING_AGE`），超过就 `BlockhashNotFound`。
//! 2. **签名绑定**：签名覆盖整条 message（含 blockhash），攻击者无法把旧交易的
//!    blockhash 换成新的来"续命"，改了就是 `SignatureFailure`。
//! 3. **状态缓存去重**：每个处理过的签名都会进 status cache，再提交一次就是
//!    `AlreadyProcessed`。
//!
//! 需要离线签名、多签或长期挂单时，用 **durable nonce** 把时间窗换成"一次性票据"：
//! nonce 账户里存的 hash 被当作 recent blockhash 使用，交易成功后 nonce 立刻推进，
//! 同一份签名再也用不了第二次。

pub mod bank;
pub mod blockhash;
pub mod nonce;
pub mod tx;

pub use bank::{Bank, Slot, TxError, TxOutcome};
pub use blockhash::{BlockhashQueue, Hash, MAX_PROCESSING_AGE, MAX_RECENT_BLOCKHASHES};
pub use ed25519_dalek::SigningKey;
pub use nonce::NonceAccount;
pub use tx::{transfer_tx, Instruction, Message, Pubkey, Signature, Transaction};

/// 从单字节种子确定性地派生一对密钥，方便 demo 里复现。
pub fn keypair(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(7).wrapping_add(1);
    SigningKey::from_bytes(&bytes)
}

/// 取公钥字节。
pub fn pubkey(key: &SigningKey) -> Pubkey {
    key.verifying_key().to_bytes()
}

/// 十六进制打印，长字节串只看前 8 字节。
pub fn short(bytes: &[u8]) -> String {
    bytes.iter().take(8).map(|b| format!("{b:02x}")).collect()
}
