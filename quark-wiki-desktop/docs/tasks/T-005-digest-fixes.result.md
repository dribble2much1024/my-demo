# T-005 执行报告 · 提炼功能缺陷修复

> 关联：T-004 验收发现的两处缺陷
> 执行方：Claude Code
> 日期：2026-12-03
> 状态：已完成

## 1. 改动清单

| 文件 | 内容 |
|---|---|
| `src-tauri/src/digest.rs` | 新增 `yaml_quote(s)`；`save_digest` 的 `title` 行与每个 `sources` 项改用 `yaml_quote` 包裹；更新 `save_digest_writes_frontmatter_and_sources` 断言为带引号形态；新增单测 `save_digest_escapes_yaml_scalars` |
| `src-tauri/src/commands.rs` | 新增内部函数 `merge_test_config(base, base_url, api_key, model)`；`test_llm_config` 改为接收三个 `Option<String>` 并只读不写；新增单测 `test_llm_config_does_not_persist` |
| `src/main.js` | `openSettings` 的「测试连接」不再先调 `save_llm_config`，改为把 `baseUrl` / `apiKey` / `model` 直接传给 `test_llm_config` |

## 2. `cargo check` 结果原文

```
    Checking app v0.1.0 (D:\workspace\my-demo\quark-wiki-desktop\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.41s
```

无 error、无 warning。

## 3. `cargo test` 结果原文

```
running 19 tests
...
test commands::tests::test_llm_config_does_not_persist ... ok
...
test digest::tests::save_digest_escapes_yaml_scalars ... ok
test digest::tests::save_digest_writes_frontmatter_and_sources ... ok

test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

running 3 tests  (tests\core.rs)
test path_safety ... ok
test tree_and_search ... ok
test crud_and_history ... ok
test result: ok. 3 passed; 0 failed
```

新增的两个测试 `save_digest_escapes_yaml_scalars`、`test_llm_config_does_not_persist` 均通过，既有单测全部通过。

## 4. 手工验证

用标题 `redis: 缓存 "汇总"`、sources `a#b:c.md` 跑一次 `save_digest`，生成文件 frontmatter 原文：

```yaml
---
title: "redis: 缓存 \"汇总\""
type: digest
created: 2026-12-03
sources:
  - "a#b:c.md"
---
```

## 5. 与要求不一致的地方及原因

- 无功能偏差。
- `test_llm_config_does_not_persist` 按任务书要求写入并读回真实 `~/.quarkwiki/llm.json`，因此测试先备份原文件、结束时还原（`Some` 写回、`None` 删除），避免污染本机配置。这是实现测试所必需的副作用，非功能改动。

## 6. 未完成部分

无。未加新依赖，未改 `recall.rs` / `searchmod.rs` / `vault.rs` / `llm.rs`，未动 Web 版与其他 docs。
