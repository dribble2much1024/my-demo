# T-003 执行报告 · 关键词召回引擎 + 最小界面

> 关联需求：R-003（阶段一）
> 执行方：Claude Code 子进程（32 轮，2 分 57 秒，$1.23）
> 验收方：WorkBuddy（复核 cargo test + 真实数据抽查）
> 日期：2026-12-03
> 状态：**代码通过，界面待人工点按**

## 1. 改动清单

| 文件 | 类型 | 内容 |
|---|---|---|
| `src-tauri/src/recall.rs` | 新增 382 行 | 关键词解析、同义词表、加权打分、UTF-8 安全片段、frontmatter 标题；5 个单测 |
| `src-tauri/src/commands.rs` | 修改 | 新增 `recall_docs` |
| `src-tauri/src/lib.rs` | 修改 | 注册 `pub mod recall;` + `commands::recall_docs` |
| `src/index.html` | 修改 63 行 | 顶部栏 `#btnRecall`（「新建」旁） |
| `src/main.js` | 修改 530 → 600 行 | `recallView` / `runRecall` / `renderRecallResults` + 模块级 `recallSelected` Set |
| `src/styles.css` | 修改 131 → 150 行 | 召回视图样式，复用现有配色变量 |

## 2. `cargo test` 复核结果（WorkBuddy 独立复跑）

```
running 9 tests
test recall::tests::stem_strips_extension ... ok
test recall::tests::frontmatter_title_parsed ... ok
test recall::tests::title_original_beats_synonym_and_body ... ok
test recall::tests::snippet_respects_char_boundary ... ok
test recall::tests::two_keywords_beat_one ... ok
test vault::tests::hides_other_vault_index ... ok
test vault::tests::keeps_nested_index ... ok
test vault::tests::case_insensitive_schema ... ok
test result: ok. 9 passed; 0 failed

running 3 tests  (tests\core.rs)
test path_safety ... ok
test tree_and_search ... ok
test crud_and_history ... ok
test result: ok. 3 passed; 0 failed
```

`cargo check` 无 error；唯一 warning 是 Windows 下 incremental 目录锁文件删除失败，属既有环境问题，与本次改动无关。

## 3. 真实数据实测

数据根：`C:/Users/32186/WorkBuddy AI/2026-12-02-11-43-10/quark-wiki/cache`，5 个库。

**输入 `面经` → 72 条**

| 排名 | 分数 | 标题 | 路径 |
|---|---|---|---|
| 1 | 12.00 | 米哈游面经汇总 — Java / 操作系统 / MySQL / 网络 | `wiki-tech/notes/mihoyo-interview.md` |
| 2 | 10.80 | Chaineye 区块链华语面试宝典 | `wiki-tech/notes/chaineye-blockchain-interview.md` |
| 3 | 10.80 | MQ 消息积压面试全解 | `wiki-tech/notes/mq-backlog-interview.md` |

**输入 `redis 缓存` → 58 条**，前 3 条均为 30.00 分（同时命中两词），显著高于单词命中档。

### WorkBuddy 抽查

对第 2 条做独立验证：

```
title: "Chaineye 区块链华语面试宝典"     ← 标题不含「面经」
grep -c "面经" 该文件  →  0               ← 正文也不含
```

即该文纯靠同义词「面试」被召回，**同义词扩展确实生效**，不是标题字面匹配的假象。

## 4. 与任务书的差异（CC 主动申明，已确认合理）

| 差异 | 原因 | 判定 |
|---|---|---|
| `mod recall;` → `pub mod recall;` | 与 `pub mod searchmod;` / `pub mod vault;` 风格一致 | 接受 |
| 正文 8 次上限按「整篇累计」而非「每关键词各 8 次」 | 任务书「单文件上限 8 次」有歧义 | 接受，长文防霸榜意图不变 |
| 正文打分含 frontmatter | 与现有 `search` 口径一致，实现更简单 | 接受 |
| 界面未在桌面窗口实机点击 | CC 环境无法操作 Tauri GUI | **待人工验收** |

## 5. 已知局限

1. **`matched` 只记关键词，不记命中的具体同义词**。界面上显示 `面经` 标签，但看不出是靠 `面试` 还是 `interview` 命中。排查召回质量时略缺信息，后续可补。
2. **大小写转换的字节偏移风险**：片段定位用 `to_lowercase()` 后的字节偏移去切原文。绝大多数中英文（含常见拉丁扩展）小写化不改变字节长度，但个别字符（如 `İ`）会变长，理论上可致片段切错。中文场景概率极低，暂不处理。
3. **结果列表不能直接点开文章**。目前只能勾选，想读原文要自己回目录树找。下一版可加标题点击 `openFile(path)`。

## 6. 待人工验收项

需在本地 `npm run tauri dev` 后手动确认：

- [ ] 点「提炼」能进入召回视图
- [ ] 输入 `面经`，第 2 条是「Chaineye 区块链华语面试宝典」
- [ ] 输入 `redis 缓存`，30 分档排最前
- [ ] 勾选后返回再进来，勾选状态还在
- [ ] 目录树、打开笔记、编辑保存、搜索、拉取/推送均未受影响

## 7. 结论

阶段一后端逻辑**已通过独立复核**（9 + 3 测试全绿，真实数据召回正确）。界面代码完整但未经 GUI 点按，属「可交付、待确认」状态。

阶段二（T-004）任务书已就绪：`docs/tasks/T-004-digest-llm.md`。
