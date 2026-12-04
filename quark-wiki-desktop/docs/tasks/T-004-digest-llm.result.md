# T-004 执行报告 · LLM 合成 + 落盘

> 关联需求：R-003（阶段二）
> 执行方：Claude Code 子进程（52 轮，6 分 44 秒，$3.44）
> 验收方：WorkBuddy（复核 cargo test + 代码审查 + 契约核对）
> 日期：2026-12-03
> 状态：**代码通过，界面待人工点按；2 处缺陷已由 T-005 修复**

## 1. 改动清单

| 文件 | 类型 | 内容 |
|---|---|---|
| `src-tauri/src/llm.rs` | 新增 101 行 | `LlmConfig`（固定 `~/.quarkwiki/llm.json`）+ `LlmConfigView`（不回传完整 key） |
| `src-tauri/src/digest.rs` | 新增 453 行 | `build_context` / `build_prompt` / `stream_chat` / `save_digest`，8 个单测 |
| `src-tauri/Cargo.toml` | 修改 | 仅加 `reqwest`（json/stream/rustls-tls）+ `futures-util` |
| `src-tauri/src/state.rs` | 修改 | `AppState.cancel: Arc<AtomicBool>` |
| `src-tauri/src/commands.rs` | 修改 | 7 个新命令 |
| `src-tauri/src/lib.rs` | 修改 | 注册 `mod llm` / `mod digest` + 7 命令 |
| `src/index.html` | 修改 | `#btnSettings` |
| `src/main.js` | 修改 600 → 846 行 | 设置弹窗、提炼区、流式监听、可编辑输出、保存/覆盖确认 |
| `src/styles.css` | 修改 150 → 168 行 | `.digest-bar` / `.digest-live` / `.digest-edit` / `.digest-out` |

## 2. `cargo test` 复核（WorkBuddy 独立复跑）

```
running 17 tests
test digest::tests::build_context_truncates_single_doc ... ok
test digest::tests::build_context_drops_tail_when_over_budget ... ok
test digest::tests::save_digest_refuses_existing_without_overwrite ... ok
test digest::tests::save_digest_strips_existing_frontmatter ... ok
test digest::tests::save_digest_writes_frontmatter_and_sources ... ok
test digest::tests::stream_chat_aborts_immediately_when_cancelled ... ok
test digest::tests::stream_chat_parses_sse_deltas ... ok
test digest::tests::stream_chat_reports_http_status_and_body ... ok
（recall 5 个 + vault 4 个均 ok）
test result: ok. 17 passed; 0 failed

running 3 tests  (tests\core.rs)  → 3 passed
```

`cargo check` 无 error、无 warning。CC 用本地 mock HTTP 服务真实驱动了 SSE 增量、401 原文、取消三条路径，不是只测纯函数。

## 3. WorkBuddy 代码审查结论

### 做对的地方

| 检查点 | 结论 |
|---|---|
| 事件契约 | Rust 发 `digest-start/chunk/done/error`，JS 四个 `listen` 全对上，payload 字段名一致 |
| 路径安全 | `save_digest` 走 `fsops::safe_join`，`../` 逃逸被拦 |
| Key 不外泄 | 前端只拿 `has_key` + 末 4 位，完整 key 不出 Rust |
| 不跨 await 持 State | `digest_run` 先 clone `base`/`cancel` 再 await，写法正确 |
| 取消语义 | 请求前 + 每读一段各查一次 `AtomicBool`，「未开始即停」也能立刻返回 |
| 未配置拦截 | `runDigest` 先查 `cfg.has_key`，不进入生成中状态 |
| 不吞异常 | 非 200 返回 `HTTP <status>：<body 原文>`，401 能直接看到 |
| 中文渲染 | 流式期间只 `pre.textContent +=`，不跑 Markdown 解析，避免卡顿；结束后才给 textarea |

### 发现 2 处缺陷（CC 未提或只提了一半）

**缺陷 1 · frontmatter 的 title 没做 YAML 转义**（CC 未提）

`save_digest` 直接 `format!("title: {}\n", title.trim())`。如果标题里含冒号，产出：

```yaml
title: redis: 缓存 · 汇总
```

这是非法 YAML，后续 `recall.rs` 的 `frontmatter_title` 虽然能侥幸解析，但任何标准 YAML 解析器（含 Obsidian、Python frontmatter 库、Web 版解析）都会读不出标题。`sources` 每项同样未加引号，路径含 `#` 或 `:` 时也会坏。

默认标题 `<关键词> · 汇总` 一般不含冒号，所以正常路径不炸，但用户手改标题就会踩。

**修法**：title 与每个 source 都用双引号包裹并转义内部 `"` 和 `\`。

**缺陷 2 · 「测试连接」会顺带把表单落盘**（CC 主动申明）

`test_llm_config` 读的是已存配置，所以前端只能「先 save 再 test」。副作用：用户填了个错 Key，点测试看到失败，再点「取消」退出 —— 错 Key 已经写进 `~/.quarkwiki/llm.json` 了。下次点提炼会用这个错 Key。

**修法**：`test_llm_config` 改成接受可选覆盖参数（`base_url` / `api_key` / `model` 三个 `Option<String>`），前端把表单值直接传进去测，不落盘。只有点「保存」才写文件。

## 4. 与任务书的差异（CC 申明，已确认合理）

| 差异 | 原因 | 判定 |
|---|---|---|
| 总量丢弃测试用 6 篇而非 3 篇 | 单篇上限 8000，3 篇最多 24000 < 40000 预算，触发不到丢弃分支 | 接受，测试更实 |
| 「六个新命令」实为 7 个 | 任务书自己列了 7 个 | 接受 |
| `test_llm_config` 先存后测 | 见缺陷 2 | **需修** |
| `stream_chat` 额外加请求前取消检查 | 让「未开始即停」也立刻返回 | 接受 |

## 5. 待人工验收（必须本地跑）

`cd D:\workspace\my-demo\quark-wiki-desktop && npm run tauri dev`

- [ ] 点「设置」，填 DeepSeek 的 base_url / api_key / model，保存后重开应用配置还在
- [ ] 「测试连接」Key 正确时 toast 显示模型回复，Key 错误时显示 `HTTP 401：…`
- [ ] 未配置 Key 时点「提炼」，toast 提示「未配置 LLM」
- [ ] 勾 3 篇点「提炼」，文字**逐段**出现（不是一次性刷出）
- [ ] 生成中点「停止」，立刻停下，不弹未捕获异常
- [ ] 结束后 textarea 可编辑，改完保存，文件内容与编辑一致
- [ ] 保存的文件 frontmatter 含 `title` / `type: digest` / `created` / `sources`，正文末尾有 `## 引用来源`
- [ ] 保存后目录树自动出现新文件，点开能读
- [ ] 目标文件已存在时弹确认框，选取消则不覆盖
- [ ] 回归：目录树、打开笔记、编辑保存、搜索、召回、返回、拉取/推送

## 6. 结论

阶段二后端逻辑完整且经独立测试验证，前端接线契约正确。**两处缺陷不影响「能不能跑通」，但会在用户手改标题、或测试失败后取消时出问题**，建议在人工验收前先修。

修复任务书已就绪：`docs/tasks/T-005-digest-fixes.md`。
