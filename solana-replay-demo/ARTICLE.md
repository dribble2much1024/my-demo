# Solana 的防重放是怎么做的：时间窗、签名绑定与一次性票据

> 所属：区块链 / Solana 运行时 / 交易安全

一笔转账交易，说到底就是一段几十上百字节的公开数据。Alice 签名之后把它广播出去，
这段字节就躺在了 mempool 里、区块浏览器里、任意一个 RPC 节点的日志里。任何人捡起来都能再发一次。

如果没有防重放，验证者把同一笔交易打包两次，Bob 就收到 2 SOL，Alice 被扣两次。
这是双花最朴素的形式，也是每个链在第一天就必须回答的问题。

以太坊的答案是账户 nonce：每个账户维护一个自增计数器，交易里写死序号，序号用过就作废。
Solana 没有账户 nonce，它选了另一条路——**让交易本身带上保质期**。

这篇文章用一个不到 800 行的 Rust 模型，把 Solana 的这套机制拆开看：
blockhash 的有效窗口、签名如何绑定时间、status cache 怎么去重，以及离线签名时用的 durable nonce。

```
cargo run
```

## 一、时间窗：recent blockhash 的 150 / 300 双窗口

Solana 每个 slot（约 400ms）产出一个新的 blockhash。交易必须引用其中一个，写在 message 的
`recent_blockhash` 字段里。这个引用有两层含义：**你是谁**（签名绑定），以及**什么时候之前有效**（保质期）。

节点维护一个队列：

```rust
pub const MAX_RECENT_BLOCKHASHES: usize = 300;
pub const MAX_PROCESSING_AGE: usize = MAX_RECENT_BLOCKHASHES / 2;  // 150
```

内存里记着最近 300 个 blockhash，但只认最近 150 个。年龄从队首算起，0 是最新块：

```rust
pub fn get_hash_age(&self, hash: &Hash) -> Option<usize> {
    self.queue.iter().position(|h| h == hash)
}
```

校验就是一句话：

```rust
match self.blockhash_queue.get_hash_age(hash) {
    None => Err(TxError::BlockhashNotFound),                    // 从没见过，或已被挤出 300 条
    Some(age) if age > MAX_PROCESSING_AGE => Err(TxError::BlockhashNotFound),  // 还在，但过期了
    Some(_) => Ok(()),
}
```

注意两个数字不相等不是笔误。中间那 150 个属于缓冲区：分叉、leader 轮次抖动、网络重传的时候，
节点仍然能判断"这个 hash 我见过，只是过期了"，而不是含糊地"没见过"。对上层来说错误码是同一个
`BlockhashNotFound`，但对排障、对重试策略，这个区分有意义。

150 个 slot 大约是 60 秒。也就是说：**一笔交易的"可上链窗口"只有一分钟左右**。
钱包必须在这段时间内签好、发出去、被确认，否则就要拿新 blockhash 重签。

## 二、签名绑定：攻击者没法给旧交易"续命"

第一层防线看起来很容易绕过——攻击者把过期的 blockhash 换成一个新的不就行了？

不行，因为 blockhash 在 message 里面，而签名覆盖整条 message：

```rust
pub fn verify(&self) -> bool {
    let Ok(verifying_key) = VerifyingKey::from_bytes(&self.signer) else { return false };
    let signature = EdSignature::from_bytes(&self.signature);
    verifying_key.verify_strict(&self.message.encode(), &signature).is_ok()
}
```

`Message::encode()` 把 payer、`recent_blockhash`、每条指令的金额和收款人全部拼进字节流：

```rust
out.extend_from_slice(&self.payer);
out.extend_from_slice(&self.recent_blockhash);
out.push(self.instructions.len() as u8);
for ix in &self.instructions { ix.encode(&mut out); }
```

所以攻击者只有两个选择：保留旧 blockhash（过期，被第一层拦下），或者换新 blockhash
（签名失效，`SignatureFailure`）。想生成一个合法的新签名？那需要 Alice 的私钥——
可要是有私钥，他直接转钱就行了，何必重放。

这就是为什么"防重放"不是单独一个开关，而是密码学绑定和时间语义长在一起。

## 三、状态去重：AlreadyProcessed

前两层挡的是"过期交易"。但还有一类更直接的重放：**完全新鲜的交易，原样再发一次**。
blockhash 没过期，签名也完全合法——这时候只能靠记账。

每个处理过的签名都会进 status cache，再提交就撞墙：

```rust
// ② 签名去重
if self.status_cache.contains_key(&tx.signature) {
    return Err(TxError::AlreadyProcessed);
}
```

顺序很关键：去重在有效期检查**之前**。所以一笔被重放的交易，哪怕 blockhash 还很新鲜，
拿到的也是 `AlreadyProcessed`，而不是让你误以为是时间问题。

真实链上这条错误很常见，日志里长这样：

```
Transaction simulation failed: This transaction has already been processed
```

## 四、离线签名怎么办：durable nonce

三层防线组合起来很好用，但代价很硬：**签名必须在一分钟内广播出去**。

离线冷钱包、多签审批、托管放款、交易所批量提现，这些流程天然等不了 60 秒。Solana 的解法是
durable nonce：把"时间窗"换成"一次性票据"。

nonce 账户里存着一个 32 字节的 hash：

```rust
pub struct NonceAccount {
    pub address: Pubkey,
    pub authority: Pubkey,
    pub durable_nonce: Hash,   // 当前这张"票"
}
```

交易把 `durable_nonce` 填进 `recent_blockhash` 的位置，同时带上一条 `AdvanceNonce` 指令。
runtime 看到这笔交易走 nonce 路径，就**跳过**年龄检查，改为校验票据是否对得上：

```rust
if !account.verify(&tx.message.recent_blockhash) {
    return Err(TxError::BlockhashNotValidForNonce);
}
```

交易成功之后，nonce 立刻推进，旧票据作废：

```rust
Some(address) => {
    let new_nonce = self.next_durable_nonce(&current);
    self.nonce_accounts.get_mut(&address).unwrap().advance(new_nonce);
    Some(new_nonce)
}
```

于是语义从"一分钟内有效"变成"签一次只能用一次"。放两天再广播也能上链，但同一份签名
第二次提交一定失败。演示里就是这样：

```
签完放了 1000 个 slot，现在 slot = 1000……
✅ 依然上链成功：走 nonce 路径，跳过 blockhash 年龄检查
票据已推进为 f3e16aefeb6b68af，同一份签名作废
```

## 五、一个真实的坑：推进后的 nonce 不能等于旧值

写这个 demo 的时候，第一版 `next_durable_nonce` 图省事，直接返回"当前最新 blockhash"。
测试立刻红了：

```
durable_nonce_is_single_use ... FAILED
left: Ok(TxOutcome { ... })
right: Err(BlockhashNotValidForNonce)
```

原因是：nonce 账户创建和这笔交易发生在同一个 slot，最新 blockhash 没变，
推进后的 nonce 和旧值一模一样。票据没换，重放自然又通过了。

真实 runtime 不会踩这个坑——它把 recent blockhashes 里最老和最新的 hash 混在一起哈希，
保证新值一定与旧值不同。这里的实现采用同样的思路：

```rust
fn next_durable_nonce(&self, current: &Hash) -> Hash {
    let mut hasher = Sha256::new();
    hasher.update(b"solana-replay-demo/next-nonce");
    hasher.update(current);
    hasher.update(self.blockhash_queue.last());
    hasher.update(self.slot.to_le_bytes());
    hasher.finalize().into()
}
```

这个不变量值得单独写个断言：**nonce 推进必须是单调的**，否则整个 nonce 机制形同虚设。
测试里就是这么写的：

```rust
assert_ne!(before, after);  // 关键不变量
```

## 六、和以太坊 nonce 的对比

| | 以太坊 | Solana |
| --- | --- | --- |
| 防重放凭据 | 账户 nonce（自增序号） | recent blockhash（时间戳式） |
| 有效期 | 永久有效，直到被打包 | 约 150 个 slot（60 秒） |
| 顺序性 | 严格有序，nonce 5 没上链则 6 也上不了 | 无全局顺序，交易并行 |
| 卡单处理 | 发一笔同 nonce 高 gas 的替换交易 | 等它过期，用新 blockhash 重签 |
| 离线签名 | 天然支持 | 需要 durable nonce |
| 状态依赖 | 需要知道账户当前 nonce | 只需要一个近期 blockhash |

差异的根源是执行模型。以太坊按账户串行执行，nonce 顺手就做了顺序控制和防重放；
Solana 要并行，账户级自增序号会变成全局瓶颈，于是把"顺序"换成"时间"，
用几乎零成本的 blockhash 比较替代状态查询。

代价也很明确：**交易有了保质期**。这也是 Solana 用户最常见的困惑之一——
"为什么我的交易老是过期？"因为从签名到上链，你只有一分钟。

## 七、在真实链上观察这套机制

三个错误码就是三层防线，都能在 RPC 日志里直接看到：

```
BlockhashNotFound           # 交易过期，重新拿 blockhash 签名
AlreadyProcessed            # 这笔已经上过链了，别重复发
SignatureFailure            # 签名不对，通常是消息被改过或用了错误的密钥
```

CLI 里对应的操作：

```bash
# 看一笔交易的状态
solana confirm -v <SIGNATURE>

# durable nonce 三件套
solana create-nonce-account <NONCE_ACCOUNT> 0.0015
solana nonce <NONCE_ACCOUNT>        # 查看当前票据
solana new-nonce <NONCE_ACCOUNT>    # 手动推进（作废所有已签未发的交易）
```

`solana new-nonce` 是个很实用的运维动作：一旦私钥可能泄露，推进 nonce 就能让所有
离线签好还没广播的交易瞬间失效。

## 八、这套设计的边界

- **时间窗靠本地时钟吗？** 不靠。年龄是"在队列里的位置"，和 wall clock 无关。
- **分叉上的重放？** status cache 是 fork 感知的，同一笔交易在两条分叉上可能各自成功一次，
  最终只有一条分叉存活，另一条回滚。这不是漏洞，是共识层要处理的事。
- **缓存被裁剪后重放？** 这就是为什么时间窗必须独立存在。演示里的场景 4 专门做了这件事：
  清空 status cache 再重放，`BlockhashNotFound` 兜住了。
- **nonce 账户的钱？** 需要 rent-exempt 押金，且只有 authority 能推进。

跑一遍 `cargo run`，六个场景会把这三层防线依次演给你看；
`cargo test` 里的 23 个用例则把"每层单独失效时下一层还在"写成了断言。
