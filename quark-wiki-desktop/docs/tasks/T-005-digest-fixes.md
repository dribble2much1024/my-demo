# T-005 提炼功能缺陷修复

> 关联：T-004 验收发现的两处缺陷
> 派发日期：2026-12-03
> 验收状态：已交付（19 + 3 测试全绿，WorkBuddy 独立复跑确认）→ 见 `T-005-digest-fixes.result.md`
> 预估规模：小（只改 3 个文件，不动架构）

## 目标

修掉 T-004 遗留的两个缺陷。**不要顺手加新功能、不要重构**。

## 缺陷 1 · frontmatter 的 title / sources 未做 YAML 转义

### 现状

`src-tauri/src/digest.rs` 的 `save_digest`：

```rust
fm.push_str(&format!("title: {}\n", title.trim()));
...
for s in sources {
    fm.push_str(&format!("  - {s}\n"));
}
```

标题含冒号时产出非法 YAML：

```yaml
title: redis: 缓存 · 汇总
```

标准 YAML 解析器读不出 `title`。`sources` 同理，路径含 `#` / `:` / 引号时也会坏。

### 要改成

新增一个内部函数：

```rust
/// 把任意字符串安全地写进 YAML 双引号标量。
fn yaml_quote(s: &str) -> String
```

规则：

- 先转义 `\` → `\\`
- 再转义 `"` → `\"`
- 换行 `\n` → `\n`（字面两字符 `\` + `n`）
- 用双引号包裹返回：`"..."`

`save_digest` 里：

```rust
fm.push_str(&format!("title: {}\n", yaml_quote(title.trim())));
...
fm.push_str(&format!("  - {}\n", yaml_quote(s)));
```

### 验收

新增单测 `save_digest_escapes_yaml_scalars`：

- 标题传 `redis: 缓存 "汇总"`，落盘后文件里该行为 `title: "redis: 缓存 \"汇总\""`
- sources 传含 `#` 的路径，对应行被双引号包裹
- 用 `serde_yaml` 之外的方式验证即可（**不要加 serde_yaml 依赖**），断言字符串形态正确就够

同时确保既有单测 `save_digest_writes_frontmatter_and_sources` 仍然通过（它断言的可能是未加引号的形态，需要同步更新断言）。

## 缺陷 2 · 「测试连接」会顺带把表单值落盘

### 现状

`src-tauri/src/commands.rs`：

```rust
#[tauri::command]
pub async fn test_llm_config() -> Result<String, String> {
    let cfg = llm::LlmConfig::load();   // 只能读已存的
    ...
}
```

前端 `openSettings()` 里只能「先 `save_llm_config` 再 `test_llm_config`」。后果：用户填错 Key、点测试、看到失败、点「取消」退出 —— 错 Key 已经写进 `~/.quarkwiki/llm.json`。

### 要改成

`test_llm_config` 接受可选覆盖，**不写文件**：

```rust
#[tauri::command]
pub async fn test_llm_config(
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
) -> Result<String, String>
```

逻辑：

1. `let mut cfg = llm::LlmConfig::load();`
2. `base_url` 有非空值则覆盖 `cfg.base_url`
3. `api_key` 有非空值则覆盖 `cfg.api_key`；**为空则沿用已存的 key**（这样「只改 base_url 不重填 key」也能测）
4. `model` 有非空值则覆盖 `cfg.model`
5. `cfg.max_tokens = 8`（测试用最短请求）
6. `cfg.ready()` 为 false → `Err("未配置 LLM，请先在「设置」里填写 API Key")`
7. 其余流程不变（`stream_chat` + 收集前 50 字符）
8. **整个过程不调用 `cfg.save()`**

前端 `openSettings()` 里把「先 save 再 test」改成只传参：

```js
const reply = await invoke('test_llm_config', {
  baseUrl: vals.base_url,
  apiKey: vals.api_key,
  model: vals.model,
});
```

去掉那次 `save_llm_config` 调用。`baseUrl` / `apiKey` / `model` 参数名按 Tauri v2 的 camelCase→snake_case 映射，与现有 `save_llm_config` 保持一致。

### 验收

新增单测 `test_llm_config_does_not_persist`：

- 造一个临时 `LlmConfig` 落盘（api_key = "old"）
- 调用内部逻辑时传 `api_key = Some("new")`
- 断言 `LlmConfig::load()` 读回来的仍是 `"old"`

如果 `test_llm_config` 里逻辑不好直接单测，就把它抽成内部函数：

```rust
fn merge_test_config(
    base: &LlmConfig,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
) -> LlmConfig
```

单测只测 `merge_test_config` + 断言不落盘（调用前后读文件比对）。

## 边界

- 只改 `src-tauri/src/digest.rs`、`src-tauri/src/commands.rs`、`src/main.js`（`openSettings` 里那一段）
- 不加新依赖
- 不改 `recall.rs` / `searchmod.rs` / `vault.rs` / `llm.rs` 的结构
- 不加「点标题打开原文」等新功能，那是另一件事
- 不改 `docs/` 下任何文件（除本任务自己的 result 报告）
- 不改 Web 版

## 报告格式

1. 改了哪些文件、各改了什么
2. `cargo check` 结果原文
3. `cargo test` 结果原文（要能看到新增的两个测试名）
4. 手工验证：用一段含冒号的标题跑一次 `save_digest`，贴出生成文件的 frontmatter 原文
5. 与要求不一致的地方及原因
6. 未完成部分
