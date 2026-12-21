//! recent blockhash 队列 —— Solana 防重放的第一道防线。
//!
//! 每个 slot 产出一个新的 blockhash，队列只保留最近的 [`MAX_RECENT_BLOCKHASHES`] 个。
//! 交易里写死的 `recent_blockhash` 一旦被挤出队列，或者年龄超过
//! [`MAX_PROCESSING_AGE`]，就再也无法上链。
//!
//! 两个数字为什么不一样？300 是"内存里还记着多少个"，150 是"还认多少个"。
//! 中间那 150 个属于缓冲区：分叉、leader 轮次抖动、网络重传时，
//! 节点仍然能判断"这个 hash 我见过，但已经过期了"，而不是含糊的"没见过"。

use std::collections::VecDeque;

use sha2::{Digest, Sha256};

pub type Hash = [u8; 32];

/// 队列容量：最近 300 个 blockhash。
pub const MAX_RECENT_BLOCKHASHES: usize = 300;
/// 有效窗口：blockhash 年龄超过 150 个 slot 即过期（约 60~90 秒）。
pub const MAX_PROCESSING_AGE: usize = MAX_RECENT_BLOCKHASHES / 2;

/// 最近 blockhash 队列，队首是最新的。
#[derive(Debug, Clone)]
pub struct BlockhashQueue {
    queue: VecDeque<Hash>,
    max_len: usize,
}

impl Default for BlockhashQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockhashQueue {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::with_capacity(MAX_RECENT_BLOCKHASHES),
            max_len: MAX_RECENT_BLOCKHASHES,
        }
    }

    /// 压入一个新的 blockhash，超容量后丢弃最老的一个。
    pub fn push(&mut self, hash: Hash) {
        self.queue.push_front(hash);
        while self.queue.len() > self.max_len {
            self.queue.pop_back();
        }
    }

    /// 最新的 blockhash（签名时应该用的那个）。
    pub fn last(&self) -> Hash {
        self.queue.front().copied().unwrap_or([0u8; 32])
    }

    /// 年龄：0 表示就是最新块，`None` 表示已经不在队列里。
    pub fn get_hash_age(&self, hash: &Hash) -> Option<usize> {
        self.queue.iter().position(|h| h == hash)
    }

    /// 这个 hash 是否还在队列中（不管有没有过期）。
    pub fn contains(&self, hash: &Hash) -> bool {
        self.get_hash_age(hash).is_some()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// 由 (父 hash, slot) 派生 blockhash。真实链上是 PoH 序列的哈希，这里用 sha256 代替。
    pub fn derive(prev: &Hash, slot: u64) -> Hash {
        let mut hasher = Sha256::new();
        hasher.update(b"solana-replay-demo/blockhash");
        hasher.update(prev);
        hasher.update(slot.to_le_bytes());
        hasher.finalize().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_counts_from_the_tip() {
        let mut q = BlockhashQueue::new();
        let h0 = BlockhashQueue::derive(&[0u8; 32], 0);
        q.push(h0);
        assert_eq!(q.get_hash_age(&h0), Some(0));

        let h1 = BlockhashQueue::derive(&h0, 1);
        q.push(h1);
        assert_eq!(q.get_hash_age(&h1), Some(0));
        assert_eq!(q.get_hash_age(&h0), Some(1));
    }

    #[test]
    fn eviction_forgets_old_hashes() {
        let mut q = BlockhashQueue::new();
        let mut prev = [0u8; 32];
        let mut oldest = [0u8; 32];
        for slot in 0..(MAX_RECENT_BLOCKHASHES as u64 + 10) {
            prev = BlockhashQueue::derive(&prev, slot);
            oldest = prev;
            q.push(prev);
        }
        assert_eq!(q.len(), MAX_RECENT_BLOCKHASHES);
        // 最早那个早被挤掉了
        let genesis = BlockhashQueue::derive(&[0u8; 32], 0);
        assert!(!q.contains(&genesis));
        assert!(q.contains(&oldest));
    }
}
