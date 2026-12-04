# T-004 LLM 合成 + 落盘

> 关联需求：R-003（阶段二）
> 前置：T-003（召回引擎）必须已完成并通过验收
> 派发日期：2026-12-03
> 验收状态：已交付（代码通过，界面待人工点按，2 处缺陷转 T-005）→ 见 `T-004-digest-llm.result.md`

## 目标

在 T-003 的召回视图上，补上「勾选 → 提炼 → 流式生成 → 可编辑 → 落盘」这一段闭环。

用户输入关键词召回一批文章，勾选其中几篇，点「提炼」，LLM 依据这些文章合成一篇汇总，结果可以在界面里改，改完存成一篇带 `sources` 的笔记。

## 当前状态

项目根：`D:\workspace\my-demo\quark-wiki-desktop`

T-003 完成后应有：

- `src-tauri/src/recall.rs` — `recall(base, vaults, query) -> Vec<RecallHit>`，`RecallHit { path, title, score, snippets, matched }`
- `src-tauri/src/commands.rs` — `recall_docs` 命令
- `src/main.js` — `recallView(isBack)`，含输入框、结果列表、勾选 Set
- `src/index.html` — 顶部栏 `#btnRecall`

参考现有实现，不要重写它们：

- `src-tauri/src/fsops.rs` — `read_doc` / `save_doc` / `create_doc`，注意 `create_doc` 只生成骨架，写自定义内容要用 `save_doc`
- `src-tauri/src/config.rs` — 配置加载，`config_path()` 里的候选顺序可参考
- `src/main.js` — `openModal(html)` 返回 Promise，`[name]` 字段自动收集成对象，`[data-act="ok"]` 触发 resolve；`toast(msg)`；`setView(renderer, isBack)`
- `src/index.html` — `#mask` / `#modal` 弹窗容器

## 要改什么

### 1. 新增 `src-tauri/src/llm.rs`

配置结构：

```rust
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct LlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_tokens: u32,
}
```

- `path()` → `~/.quarkwiki/llm.json`（**不要**放项目目录，**不要**放 data_dir，避免被 `kb.py` 推到网盘）
- `load()` — 文件不存在返回 `Default`，`max_tokens` 缺省 8000，`base_url` 缺省 `https://api.deepseek.com/v1`，`model` 缺省 `deepseek-chat`
- `save(&self)` — 创建父目录后写入，权限失败原样返回错误
- `ready(&self) -> bool` — `base_url` / `api_key` / `model` 三者都非空

**给前端看的视图**（不要把完整 key 发给前端）：

```rust
#[derive(Serialize)]
pub struct LlmConfigView {
    pub base_url: String,
    pub model: String,
    pub max_tokens: u32,
    pub has_key: bool,
    pub key_tail: String,   // 仅末 4 位，如 "…a1b2"；无 key 时为空
}
```

### 2. 新增 `src-tauri/src/digest.rs`

**a. 上下文拼装**

```rust
pub struct Context {
    pub text: String,      // 拼好的材料正文
    pub used: Vec<String>, // 实际采用的路径
    pub chars: usize,
}
pub fn build_context(base: &Path, paths: &[String]) -> Context
```

- 按传入顺序读文件（前端已按相关度降序传）
- 每篇去掉 frontmatter，保留正文；单篇上限 **8000 字符**（按 `char_indices` 边界截断，加 `…（已截断）`）
- 总预算 **40000 字符**，超出就从尾部丢弃整篇（保持顺序，不要跳着丢）
- 每篇前加分隔头：`## <标题>\n<path>\n\n`
- 文件读失败跳过，不中断

**b. 提示词**

```rust
pub fn build_prompt(query: &str, ctx: &Context) -> (String, String)  // (system, user)
```

system 固定内容（照抄，不要自由发挥）：

```
你是知识库整理助手。用户会给你若干篇笔记，要求你按主题合成一篇汇总。
硬性要求：
1. 只使用给定材料中的信息，不得补充材料之外的事实、数字或结论。
2. 合并重复观点，同一件事只说一次，不要按原文逐篇复述。
3. 按主题分节，用二级标题；保留关键技术细节、命令、数字。
4. 材料之间如有冲突，明确指出分歧，不要自行裁决。
5. 全文用中文，Markdown 格式，不要输出 frontmatter。
6. 结尾用「## 引用来源」列出用到的文章路径，格式为 - [[路径]]。
如果材料与问题无关，直接说明「材料中没有相关内容」，不要编造。
```

user 内容：

```
关键词：<query>

材料如下：
<ctx.text>
```

**c. 流式调用**

```rust
pub async fn stream_chat(
    cfg: &LlmConfig,
    system: &str,
    user: &str,
    cancel: Arc<AtomicBool>,
    on_delta: impl FnMut(&str),
) -> Result<(), String>
```

- `POST {base_url}/chat/completions`，`stream: true`
- 请求头 `Authorization: Bearer <key>`、`Content-Type: application/json`
- 逐行读 SSE，只处理 `data: ` 开头的行，`[DONE]` 结束
- 取 `choices[0].delta.content`，非空就回调
- 每读一段检查 `cancel`，为真则立即返回 `Err("已取消")`
- 非 200 时读出响应体原文返回，**不要吞异常**：`Err(format!("HTTP {}：{}", status, body))`
- 超时 120 秒

**d. 落盘**

```rust
pub fn save_digest(base: &Path, path: &str, title: &str, body: &str, sources: &[String], overwrite: bool) -> Result<String, String>
```

- 目标文件已存在且 `overwrite == false` → `Err("文件已存在：<path>")`，由前端弹窗询问是否覆盖
- frontmatter 固定四项：

```yaml
---
title: <title>
type: digest
created: <YYYY-MM-DD>
sources:
  - <path1>
  - <path2>
---
```

- 正文前若已含 frontmatter 则剥掉再加，避免双份
- 父目录不存在时创建
- 返回最终相对路径

### 3. 新增依赖

`src-tauri/Cargo.toml` 加：

```toml
reqwest = { version = "0.12", default-features = false, features = ["json", "stream", "rustls-tls"] }
futures-util = "0.3"
```

只加这两个，不要引入其他 HTTP / SSE 库。

### 4. `src-tauri/src/commands.rs`

```rust
#[tauri::command]
pub fn get_llm_config() -> llm::LlmConfigView

#[tauri::command]
pub fn save_llm_config(base_url: String, api_key: String, model: String, max_tokens: u32) -> Result<(), String>
// api_key 传空字符串表示「不修改已存的 key」

#[tauri::command]
pub async fn test_llm_config() -> Result<String, String>
// 发一条 max_tokens=8 的短请求，成功返回模型回复的前 50 字符，失败返回错误原文

#[tauri::command]
pub fn digest_estimate(state: State<AppState>, paths: Vec<String>) -> serde_json::Value
// 返回 { used: usize, chars: usize, estTokens: usize }，estTokens 按 chars/1.6 估算取整

#[tauri::command]
pub async fn digest_run(
    window: tauri::Window,
    state: State<'_, AppState>,
    query: String,
    paths: Vec<String>,
) -> Result<(), String>
// 依次发事件：digest-start { used, chars } → digest-chunk { delta } 多次 → digest-done { text }
// 出错发 digest-error { message }，并且也返回 Err

#[tauri::command]
pub fn digest_cancel(state: State<AppState>)

#[tauri::command]
pub fn save_digest_doc(
    state: State<AppState>,
    path: String,
    title: String,
    body: String,
    sources: Vec<String>,
    overwrite: bool,
) -> Result<String, String>
```

`digest_run` 注意：

- 先把 `cfg`、`base` 拷成 owned 值再做 await，避免跨 await 持 `State`
- `window.emit(...)` 失败忽略即可，不要因此中断生成
- 未配置 Key 时直接 `Err("未配置 LLM，请先在「设置」里填写 API Key")`
- 取消标记用 `state` 里的 `Arc<AtomicBool>`，**每次 `digest_run` 开头重置为 false**

### 5. `src-tauri/src/state.rs`

`AppState` 加一个字段：

```rust
pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
```

`new()` 里初始化。字段 `pub`，`digest.rs` 直接用。

### 6. `src-tauri/src/lib.rs`

`mod llm;`、`mod digest;` 加进模块列表；六个新命令加进 `generate_handler!`。

### 7. `src/index.html`

顶部栏 `#btnRecall` 右边加 `<button id="btnSettings">设置</button>`。

### 8. `src/main.js`

**a. 设置弹窗 `openSettings()`**

用 `openModal` 复用现有弹窗，四个字段：

- `base_url`（默认 `https://api.deepseek.com/v1`）
- `api_key`（`type="password"`，placeholder 显示「已保存 …a1b2，留空则不修改」或「未配置」）
- `model`（默认 `deepseek-chat`）
- `max_tokens`（`type="number"`，默认 8000）

弹窗里除「取消 / 保存」外，再加一个「测试连接」按钮（`data-act` 机制只认 ok/cancel，所以这个按钮单独 `id="btnTest"` 绑定，点击后把按钮文字改成「测试中…」，调 `test_llm_config`，结果用 `toast` 展示，不关闭弹窗）。

保存：`save_llm_config`，成功后 `toast('已保存')` 并关闭。

**b. 召回视图加「提炼」区**

在 T-003 的结果列表下方加：

- 一行统计：`已选 N 篇 · 约 M 字 · 预计 X tokens`，勾选变化时调 `digest_estimate` 刷新
- 一个「提炼」主按钮（`id="btnDigest"`），未勾选时 disabled
- 一个输出区（`id="digestOut"`），初始隐藏

**c. 流式接收**

在 `main.js` 顶部（模块级，只绑一次）：

```js
const { listen } = window.__TAURI__.event;
let digestText = '';
listen('digest-start', (e) => { ... });
listen('digest-chunk', (e) => { digestText += e.payload.delta; 更新输出区; });
listen('digest-done', (e) => { ... });
listen('digest-error', (e) => { toast(e.payload.message, 6000); ... });
```

输出区渲染：

- 生成中：`<pre class="digest-live">` 直接追加文本，**不要**每帧跑 Markdown 渲染（会卡），结束后再渲染
- 生成中显示「停止」按钮，调 `digest_cancel`
- 结束后把 `<pre>` 换成 `<textarea class="digest-edit">` 可编辑，值就是生成结果
- 结束后出现两个按钮：「保存」和「重新生成」

**d. 保存**

点「保存」→ `openModal` 让用户填：

- 目标路径（`input name="path"`，默认 `当前第一个库/notes/recall-<slug>.md`，slug 由关键词取前 20 字符、空格换 `-`、去掉路径非法字符）
- 标题（`input name="title"`，默认 `关键词 · 汇总`）

调 `save_digest_doc`；返回 `Err` 且信息含「已存在」时，用 `askConfirm` 问「文件已存在，覆盖吗？」，确认后带 `overwrite: true` 重试。

成功后 `toast('已保存到 ' + path)`，调 `loadTree()` 刷新目录树。

### 9. `src/styles.css`

补四类样式，沿用现有变量：

- `.digest-bar` — 统计行 + 按钮行
- `.digest-live` — 生成中的 `<pre>`，`white-space: pre-wrap`、等宽字体、最大高度 60vh 可滚动
- `.digest-edit` — 编辑用 textarea，撑满宽度、`min-height: 320px`、等宽字体
- `.digest-out` — 输出区容器，顶部有分隔线

不要引入新色系。

## 验收标准

- [ ] `cargo check` 通过
- [ ] `cargo test` 通过，且覆盖：
  - `build_context` 的单篇截断与总量丢弃（造 3 篇超长假文件，断言 `used` 少于输入）
  - `save_digest` 的「已存在不覆盖」返回 Err
  - `save_digest` 生成的 frontmatter 含 `type: digest` 与 `sources` 列表
- [ ] 设置弹窗能存能读，重启应用后配置还在（`~/.quarkwiki/llm.json`）
- [ ] 「测试连接」在 Key 正确时返回内容，Key 错误时显示 HTTP 401 原文
- [ ] 未配置 Key 时点「提炼」，toast 提示「未配置 LLM」，不进入生成中状态
- [ ] 勾选 3 篇点提炼，文字逐段出现在输出区（不是一次性刷出）
- [ ] 生成中点「停止」，立刻停下且不报未捕获异常
- [ ] 生成结束可编辑 textarea，改完保存后文件内容与编辑一致
- [ ] 保存的文件 frontmatter 含 `title` / `type: digest` / `created` / `sources`，正文末尾有 `## 引用来源`
- [ ] 保存后目录树自动出现新文件，点开能正常阅读
- [ ] 目标文件已存在时弹确认框，选取消则不覆盖
- [ ] 现有功能不受影响：目录树、打开笔记、编辑保存、搜索、召回、返回导航、拉取/推送

## 边界

- 不做多轮对话，一次生成一份
- 不做「重新生成时保留上一次」的版本管理
- 不做 token 精确计数，按 `chars / 1.6` 估算即可，界面标注「约」
- 不引入 keyring，Key 存明文文件（设置页需注明「Key 以明文保存在本机 ~/.quarkwiki/llm.json」）
- 不改 Web 版 `quark-wiki-skill`
- 不改 `docs/` 下任何文件（除本任务自己的 result 报告）
- 不重构 `recall.rs` / `searchmod.rs`

## 报告格式

1. 改了哪些文件（新增/修改分开列）
2. `cargo check` 结果原文
3. `cargo test` 结果原文
4. 实测记录：设置保存 → 测试连接 → 召回 → 勾选 3 篇 → 提炼 → 停止 → 重新生成 → 编辑 → 保存，每步的结果（成功/失败、耗时、异常信息）
5. 与要求不一致的地方及原因
6. 未完成部分
