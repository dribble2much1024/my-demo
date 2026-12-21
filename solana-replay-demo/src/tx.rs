//! 交易结构：message + 签名。
//!
//! 这里刻意保留了真实 Solana 的关键点——**签名覆盖整条 message，message 里含
//! recent blockhash**。所以签名一旦生成，就同时绑定了"谁授权"和"在哪个时间窗内有效"。

use ed25519_dalek::{Signature as EdSignature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::blockhash::Hash;

pub type Pubkey = [u8; 32];
pub type Signature = [u8; 64];

/// 序列化前缀，避免不同协议的字节串撞车。
const WIRE_PREFIX: &[u8] = b"solana-replay-demo/v1";

/// 只保留两种指令，够演示"转账被重放"这个场景。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Transfer {
        from: Pubkey,
        to: Pubkey,
        lamports: u64,
    },
    /// 推进 durable nonce 账户，同时把 nonce 当作 recent blockhash 使用。
    AdvanceNonce {
        nonce_account: Pubkey,
        authority: Pubkey,
    },
}

impl Instruction {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Transfer { from, to, lamports } => {
                out.push(0);
                out.extend_from_slice(from);
                out.extend_from_slice(to);
                out.extend_from_slice(&lamports.to_le_bytes());
            }
            Self::AdvanceNonce {
                nonce_account,
                authority,
            } => {
                out.push(1);
                out.extend_from_slice(nonce_account);
                out.extend_from_slice(authority);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub payer: Pubkey,
    pub recent_blockhash: Hash,
    pub instructions: Vec<Instruction>,
}

impl Message {
    pub fn new(payer: Pubkey, recent_blockhash: Hash, instructions: Vec<Instruction>) -> Self {
        Self {
            payer,
            recent_blockhash,
            instructions,
        }
    }

    /// 稳定的 wire format。真实链上是 bincode 序列化，这里手工拼，字节序一目了然。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        out.extend_from_slice(WIRE_PREFIX);
        out.extend_from_slice(&self.payer);
        out.extend_from_slice(&self.recent_blockhash);
        out.push(self.instructions.len() as u8);
        for ix in &self.instructions {
            ix.encode(&mut out);
        }
        out
    }

    /// message 指纹，日志里用来区分"同一笔"还是"另一笔"。
    pub fn fingerprint(&self) -> Hash {
        Sha256::digest(self.encode()).into()
    }
}

#[derive(Clone, Debug)]
pub struct Transaction {
    /// 签名者公钥。demo 里简化为单签，真实交易是 signatures 数组 + account keys。
    pub signer: Pubkey,
    pub signature: Signature,
    pub message: Message,
}

impl Transaction {
    /// 用私钥对 message 签名。
    pub fn sign(key: &SigningKey, message: Message) -> Self {
        let signature = key.sign(&message.encode()).to_bytes();
        Self {
            signer: key.verifying_key().to_bytes(),
            signature,
            message,
        }
    }

    /// 校验签名是否覆盖当前 message 的每一个字节。
    ///
    /// 只要有人改了 `recent_blockhash`（想给旧交易续命）、改了金额、改了收款人，
    /// 签名立刻失效——这是"防重放"能成立的前提。
    pub fn verify(&self) -> bool {
        let Ok(verifying_key) = VerifyingKey::from_bytes(&self.signer) else {
            return false;
        };
        let signature = EdSignature::from_bytes(&self.signature);
        verifying_key
            .verify_strict(&self.message.encode(), &signature)
            .is_ok()
    }

    pub fn signature_hex(&self) -> String {
        self.signature
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// 构造一笔普通转账交易。
pub fn transfer_tx(
    key: &SigningKey,
    to: Pubkey,
    lamports: u64,
    recent_blockhash: Hash,
) -> Transaction {
    let from = key.verifying_key().to_bytes();
    let message = Message::new(
        from,
        recent_blockhash,
        vec![Instruction::Transfer { from, to, lamports }],
    );
    Transaction::sign(key, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keypair;

    #[test]
    fn signature_covers_blockhash() {
        let alice = keypair(1);
        let bob = keypair(2);
        let mut tx = transfer_tx(&alice, bob.verifying_key().to_bytes(), 1_000, [7u8; 32]);
        assert!(tx.verify());

        // 把 blockhash 换成新的，签名不再成立
        tx.message.recent_blockhash = [9u8; 32];
        assert!(!tx.verify());
    }

    #[test]
    fn signature_covers_amount() {
        let alice = keypair(1);
        let bob = keypair(2);
        let mut tx = transfer_tx(&alice, bob.verifying_key().to_bytes(), 1_000, [7u8; 32]);
        if let Instruction::Transfer { lamports, .. } = &mut tx.message.instructions[0] {
            *lamports = 999_999;
        }
        assert!(!tx.verify());
    }

    #[test]
    fn different_messages_have_different_fingerprints() {
        let alice = keypair(1);
        let bob = keypair(2).verifying_key().to_bytes();
        let a = transfer_tx(&alice, bob, 10, [1u8; 32]);
        let b = transfer_tx(&alice, bob, 10, [2u8; 32]);
        assert_ne!(a.message.fingerprint(), b.message.fingerprint());
    }
}
