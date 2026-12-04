# T-002 执行结果：桌面端隐藏子库管理文件

> 关联需求：R-002
> 派发日期：2026-12-03
> 验收状态：**通过**（含一处口径修正）

## 1. 实际改动

`src-tauri/src/vault.rs`

- 新增 `pub const HIDDEN_ROOT_FILES: [&str; 3] = ["index.md", "log.md", "SCHEMA.md"]`
- 新增 `pub fn is_hidden(rel: &str) -> bool`：`rel.matches('/').count() == 1` 且文件名 `eq_ignore_ascii_case` 命中清单
- `walk()` 的 markdown 分支加 `if is_hidden(&child_rel) { continue; }`
- 追加 `#[cfg(test)] mod tests`，4 个用例

`src-tauri/src/searchmod.rs`

- 改为 `use crate::vault::{is_hidden, is_markdown};`
- `walk()` 的 markdown 分支加同样的判断

`src/main.js` 未改动。

## 2. 验证

```
Compiling app v0.1.0 (D:\workspace\my-demo\quark-wiki-desktop\src-tauri)
 Finished `dev` profile [unoptimized + debuginfo] target(s) in 12.75s
```

`cargo test --lib`：`test result: ok. 4 passed; 0 failed`

| 输入 | 期望 | 实际 |
|---|---|---|
| `wiki-tech/index.md` | true | true |
| `wiki-tech/notes/index.md` | false | false |
| `wiki-tech/SCHEMA.md` | true（大小写不敏感） | true |
| `wiki/index.md` | true | true |

## 3. 一处口径修正（执行方主动提出）

任务书原验收标准写「笔记数不变，应为 163 篇」，这是**错的**。

163 是数据目录下全部 markdown 总数，其中已包含 14 个库根管理文件：

| 库 | 全部 md | 库根管理文件 | 隐藏后展示 |
|---|---|---|---|
| wiki | 3 | 3 | 0 |
| wiki-tech | 131 | 3 | 128 |
| wiki-beikao | 10 | 2 | 8 |
| wiki-creative | 8 | 3 | 5 |
| wiki-finance | 11 | 3 | 8 |
| **合计** | **163** | **14** | **149** |

隐藏这 14 个后，树内必然是 149。执行方没有硬凑 163，而是把差异算清并说明原因，处理正确。

## 4. 边界遵守

- 未删除、未移动、未改写任何文件
- 未隐藏 `assets/`、`raw/`、空目录
- 未改 `docs/DESIGN.md`
- 未触碰 `quark-wiki-skill`（另一条线）
- 未引入新依赖

## 5. 遗留提示

`cargo test` 期间有两条无害告警 `error deleting lock file for incremental compilation ... 拒绝访问 (os error 5)`，是 Windows 下 target 增量目录锁文件清理失败，不影响编译与测试。
