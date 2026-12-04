# T-003 关键词召回引擎 + 最小界面

> 关联需求：R-003（阶段一）
> 派发日期：2026-12-03
> 验收状态：已交付（代码通过，界面待人工点按）→ 见 `T-003-recall-engine.result.md`

## 目标

在桌面端加一个「提炼」入口：输入关键词，召回知识库里的相关文章，按相关度排序，显示命中片段，可勾选。

**本任务不接 LLM**，只做召回和展示。LLM 合成是下一个任务。

## 当前状态

项目根：`D:\workspace\my-demo\quark-wiki-desktop`

- `src-tauri/src/searchmod.rs` — 现有简单搜索，单关键词字面匹配，参考它的遍历方式
- `src-tauri/src/vault.rs` — `is_markdown(name)`、`is_hidden(rel)` 两个工具函数，**直接复用**
- `src-tauri/src/commands.rs` — 命令定义，参考 `search` 命令的写法
- `src-tauri/src/lib.rs` — `generate_handler!` 注册命令
- `src/index.html`（62 行）— 顶部栏 + 三栏布局
- `src/main.js`（530 行）— 视图栈模式，`setView(renderer)` / `showHome()` / `goBack()`，新视图照这个写
- `src/styles.css`（131 行）

## 要改什么

### 1. 新增 `src-tauri/src/recall.rs`

数据结构：

```rust
#[derive(Serialize, Clone)]
pub struct RecallHit {
    pub path: String,
    pub title: String,
    pub score: f64,
    pub snippets: Vec<String>,
    pub matched: Vec<String>,
}
```

主函数：

```rust
pub fn recall(base: &Path, vaults: &[String], query: &str) -> Vec<RecallHit>
```

实现要点：

**a. 关键词解析**：按空白切分，去重，丢弃长度 < 1 的词。英文统一转小写。

**b. 同义词表**：内置常量 `DEFAULT_SYNONYMS: &[(&str, &[&str])]`，初始内容：

```
面经   -> interview, 面试, 面题
缓存   -> cache, caching, redis
数据库 -> database, db, mysql, sql
并发   -> concurrent, concurrency, 并行
分布式 -> distributed, 集群
算法   -> algorithm, leetcode, 刷题
网络   -> network, tcp, http
性能   -> performance, 优化, optimize
```

若数据根目录下存在 `synonyms.json`（格式 `{"面经": ["interview"], ...}`），读出来合并进默认表，同名以文件为准。

**c. 打分**（各项相加，同义词命中乘以 0.6）：

| 位置 | 原词命中 | 同义词命中 |
|---|---|---|
| 标题（文件名去 `.md`） | 10 | 6 |
| 路径（不含文件名） | 5 | 3 |
| 正文（每次命中 +1，单文件上限 8 次） | 1/次 | 0.6/次 |

多关键词时：命中的关键词种类数记为 `k`，总分再乘 `(1 + 0.25 * (k - 1))`，让同时命中多个词的排在前面。

**d. 片段提取**：正文里每处命中，取前后各 80 字符（按字符边界切，不能切坏 UTF-8），压缩空白；同一文件最多 3 段，去重。

**e. 标题**：优先从正文 frontmatter 的 `title:` 取，取不到用文件名去扩展名。

**f. 过滤**：遍历时跳过 `.` 开头目录、非 markdown 文件，并调用 `vault::is_hidden(rel)` 跳过库根管理文件（与搜索口径一致）。

**g. 排序**：按 `score` 降序，取前 100 条。

### 2. `src-tauri/src/commands.rs`

新增命令：

```rust
#[tauri::command]
pub fn recall_docs(state: State<AppState>, q: String) -> Vec<recall::RecallHit> {
    recall::recall(&state.base, &state.cfg.vaults, &q)
}
```

### 3. `src-tauri/src/lib.rs`

`mod recall;` 加进模块列表，`commands::recall_docs` 加进 `generate_handler!`。

### 4. `src/index.html`

顶部栏加一个按钮 `<button id="btnRecall">提炼</button>`，放在「新建」旁边。中间栏保持不动，召回视图复用现有的内容区渲染。

### 5. `src/main.js`

新增 `recallView(isBack)` 函数：

- 用 `setView(recallView, isBack)` 进栈，保证能返回
- 渲染内容：
  - 顶部一个输入框（placeholder：`输入关键词，空格分隔，如：redis 缓存`）+「召回」按钮
  - 下方结果区
- 点「召回」调 `invoke('recall_docs', { q })`，渲染结果列表
- 每条结果：勾选框、标题、路径（小字灰色）、相关度（保留 1 位小数）、命中词标签、片段（最多 3 段，每段前加 `…`）
- 空结果时显示「没有匹配的文章，试试减少关键词」
- 勾选状态存在模块级 `Set` 里，切换视图不丢

绑定 `$('#btnRecall').onclick = () => recallView();`

### 6. `src/styles.css`

加召回视图的样式：输入行、结果卡片、命中词标签（小圆角 pill）、片段（灰底、等宽行距）。沿用现有配色变量，不要引入新色系。

## 验收标准

- [ ] `cargo check` 通过
- [ ] `cargo test` 通过，且包含对打分函数的用例：
  - 标题命中原词 > 标题命中同义词 > 路径命中 > 正文命中
  - 两个词都命中的分数 > 只命中一个
- [ ] 界面点「提炼」进入召回视图，输入 `面经` 能召回标题不含「面经」但含 interview 的文章
- [ ] 输入 `redis 缓存`，同时命中两者的排在最前
- [ ] 每条结果显示标题、路径、相关度、命中词、片段
- [ ] 勾选框可切换，返回再进来勾选状态还在
- [ ] 现有功能不受影响：目录树、打开笔记、编辑保存、搜索、返回导航

## 边界

- **不接 LLM**，不做「提炼」按钮的合成逻辑，本任务只到召回展示
- 不引入 embedding / 向量库
- 不加新依赖（serde 已有）
- 不改 `docs/` 下任何文件
- 不改 Web 版 `quark-wiki-skill`
- 不重构现有 search，两者并存

## 报告格式

1. 改了哪些文件
2. `cargo check` 结果原文
3. `cargo test` 结果原文
4. 实测：输入 `面经` 和 `redis 缓存` 各召回多少条，前 3 条是什么
5. 与要求不一致的地方及原因
6. 未完成部分
