# T-002 桌面端隐藏子库管理文件

> 关联需求：R-002
> 派发日期：2026-12-03
> 验收状态：待执行

## 目标

让目录树和搜索结果不再显示各子库根下的 `index.md`、`log.md`、`SCHEMA.md` 三个管理文件。文件本身不动，只是不展示。

## 当前状态

项目根：`D:\workspace\my-demo\quark-wiki-desktop`

- `src-tauri\src\vault.rs` — `build_tree()` 构建目录树，内部 `walk(dir: &Path, rel: &str)` 递归。`rel` 是相对库根的路径，库根时 `rel` 等于库名（如 `wiki-tech`，不含 `/`），库内子目录时形如 `wiki-tech/notes`。
- `src-tauri\src\searchmod.rs` — `search()` 全文检索，内部 `walk(dir, rel, kw, hits)` 递归。起点 `rel` 为空串，第一层是库名，第二层才是库内文件。
- 两处现在都只跳过 `name.starts_with('.')`。

## 要改什么

### 1. `src-tauri\src\vault.rs`

新增一个公开常量，作为隐藏规则的唯一来源：

```rust
/// 各子库根下不展示的管理文件。只匹配库根第一层，子目录里的同名文件不受影响。
pub const HIDDEN_ROOT_FILES: [&str; 3] = ["index.md", "log.md", "SCHEMA.md"];

/// 判断是否应隐藏。rel 为文件相对库根的路径。
pub fn is_hidden(rel: &str) -> bool { ... }
```

`is_hidden` 的判定：`rel` 中斜杠数量恰好为 1（即「库名/文件名」两层），且文件名（不区分大小写）命中 `HIDDEN_ROOT_FILES`。

在 `walk()` 里，遇到 markdown 文件时先调 `is_hidden(&child_rel)`，命中就 `continue`。

**注意**：`walk` 的 `rel` 在库根时是库名（`wiki-tech`），此时文件 `child_rel` 是 `wiki-tech/index.md`，斜杠数 1，命中。子目录里的文件 `child_rel` 是 `wiki-tech/notes/index.md`，斜杠数 2，不命中。这正是要的行为。

### 2. `src-tauri\src\searchmod.rs`

`use crate::vault::is_hidden;`，在 `walk()` 里遇到 markdown 文件时同样先判 `is_hidden(&child_rel)`，命中就 `continue`。

`searchmod` 的 `child_rel` 从空串开始拼接，第一层是库名（`wiki-tech`），第二层是 `wiki-tech/index.md`，斜杠数 1，与 vault 侧口径一致。

### 3. 不要动前端

`src\main.js` 不需要改。过滤在后端做，前端拿到的树已经是干净的。

## 验收标准

- [ ] `cargo check` 通过（在 `src-tauri` 目录下跑）
- [ ] `is_hidden("wiki-tech/index.md")` 返回 true
- [ ] `is_hidden("wiki-tech/notes/index.md")` 返回 false
- [ ] `is_hidden("wiki-tech/SCHEMA.md")` 返回 true（大小写不敏感）
- [ ] `is_hidden("wiki/index.md")` 返回 true
- [ ] 目录树里每个库的第一层不再出现这三个文件，但笔记数不变（应为 163 篇）
- [ ] 搜索「SCHEMA」不再返回管理文件本身

可以用 `cargo test` 或临时 `#[cfg(test)]` 模块验证 `is_hidden` 的四个用例，验证完保留测试即可。

## 边界

- 不删除、不移动、不改写任何文件
- 不隐藏 `assets/`、`raw/`、空目录
- 不改 `docs/DESIGN.md`
- 不改 `C:\Users\32186\WorkBuddy AI\2026-12-02-11-43-10\quark-wiki-skill`（另一条线）
- 不引入新依赖

## 报告格式

1. 改了哪些文件
2. `cargo check` 结果原文
3. `is_hidden` 四个用例的实际返回
4. 与要求不一致的地方及原因
5. 未完成部分
