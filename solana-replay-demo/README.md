# solana-replay-demo

用 Rust 复刻 Solana 的防重放机制：**recent blockhash 有效期窗口 + 签名绑定 + status cache 去重 + durable nonce**。

不依赖 Solana 节点，纯本地跑，用来把"为什么同一笔交易不能被打包两次"这件事拆到字节级别看清楚。

```
cargo run     # 六个攻击/防御场景
cargo test    # 23 个用例（8 单元 + 15 集成）
```

## 为什么需要防重放

一笔"Alice 转 1 SOL 给 Bob"的交易，本质是一段公开的字节。任何人拿到它都能再广播一次。
如果没有防重放，矿工/验证者打包两次，Bob 就收到 2 SOL，Alice 的余额被扣两次——这就是双花。

## 三层防线

| 层 | 机制 | 失败时的错误 | 代码 |
| --- | --- | --- | --- |
| ① 时间窗 | 交易必须引用一个 recent blockhash，年龄 ≤ 150 个 slot | `BlockhashNotFound` | `src/blockhash.rs` |
| ② 签名绑定 | 签名覆盖整条 message（含 blockhash），改一个字节即失效 | `SignatureFailure` | `src/tx.rs` |
| ③ 状态去重 | 处理过的签名进 status cache，重复提交直接拒 | `AlreadyProcessed` | `src/bank.rs` |
| + 离线场景 | durable nonce 把时间窗换成一次性票据，用完即推进 | `BlockhashNotValidForNonce` | `src/nonce.rs` |

任何一层单独失效都不至于失守：缓存被裁剪时靠时间窗兜底，时间窗被绕过时靠 nonce 兜底。

## 六个场景

| 场景 | 做了什么 | 结果 |
| --- | --- | --- |
| 1 | blockhash 新鲜，正常转账 | ✅ 上链 |
| 2 | 原样重放同一份字节 | ⛔ `AlreadyProcessed` |
| 3 | 把 blockhash 换成新的给旧交易续命 | ⛔ `SignatureFailure` |
| 4 | 隔 200 slot 再提交（缓存已清空） | ⛔ `BlockhashNotFound`（hash 还在队列里，只是过期） |
| 5 | 隔 350 slot（已被挤出 300 条队列） | ⛔ `BlockhashNotFound`（节点不认识这个 hash） |
| 6 | durable nonce 离线签名，1000 slot 后广播 | ✅ 上链；重放 ⛔；清缓存再放 ⛔ `BlockhashNotValidForNonce` |

## 代码结构

```
src/
├── lib.rs        模块导出 + 确定性密钥派生
├── blockhash.rs  BlockhashQueue：300 条队列、150 有效窗口
├── tx.rs         Message / Transaction / ed25519 签名
├── nonce.rs      NonceAccount：durable nonce 的存储与推进
├── bank.rs       Bank：验签 → 去重 → 查有效期 → 执行 → 记账
└── main.rs       六个场景的演示
tests/replay.rs   行为契约：每层防线单独失效时下一层还在
```

### 和真实 Solana 的对照

| 本项目 | Solana / Agave | 说明 |
| --- | --- | --- |
| `BlockhashQueue` | `blockhash_queue::BlockhashQueue` | 常量同为 300 / 150 |
| `Transaction` | `solana_sdk::transaction::Transaction` | 简化为单签名 |
| `NonceAccount` | `SystemInstruction::AdvanceNonceAccount` | 状态结构一致 |
| `Bank::process_transaction` | `Bank::process_transaction` | 检查顺序一致 |
| `TxError` | `TransactionError` | 变体名对齐 |
| `Bank::clear_status_cache` | 缓存裁剪 / 换节点 | 仅演示用，制造"去重层失效" |

## 关键常量

```rust
pub const MAX_RECENT_BLOCKHASHES: usize = 300;  // 内存里记多少个
pub const MAX_PROCESSING_AGE: usize = MAX_RECENT_BLOCKHASHES / 2;  // 还认多少个 = 150
```

两个数字不一样是刻意设计的：中间 150 个是缓冲区，让节点能区分"见过但过期"和"从没见过"，
在分叉、leader 抖动、网络重传时行为更稳定。150 个 slot ≈ 60 秒。

## 简化之处

- 单签名，没有 account keys 压缩和 address lookup table；
- 没有手续费、租金、计算单元；
- status cache 不区分 fork（真实实现是 fork 感知的）；
- blockhash 用 sha256(父 hash, slot) 代替 PoH 序列；
- 没有 vote / 共识，`advance_slot()` 就是手动推进一个 slot。

这些简化不影响防重放的因果链：验签、查有效期、查重、推进 nonce 的顺序和真实 runtime 一致。
