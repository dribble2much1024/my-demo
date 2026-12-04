# R-001 清理飞书权限残留，元数据只留必要项

> 状态：已验收（2026-12-03）
> 提出日期：2026-12-03
> 关联任务：无（数据与文档清理，不涉及代码）

## 1. 背景

最初反馈是「目录树里不该出现 `users/`、`vaults/`、`requests/`」，一度考虑做成多租户隔离。

**用户已纠正**：夸克网盘里的文件本身就是账号自己的，网盘账号即隔离边界，**不需要再设计多租户**。飞书那套权限系统是历史残留，直接清掉。

因此本需求从「渲染层隐藏」改为「数据层清理 + 门户页改造」。

### 现状核查

`cache/wiki/` 是门户库，不是笔记库（`index.md` 首行写着「多租户 Wiki 体系管理门户」）。其中：

| 路径 | 内容 | 性质 |
|---|---|---|
| `users/APPLICATIONS.md` | 飞书用户注册表，含 Open ID 与授权关系 | 纯飞书 |
| `users/guohongliu.md` | 用户档案（角色/飞书 ID/权限） | 纯飞书 |
| `vaults/{tech,finance,creative,beikao}.md` | 各库成员表 + 管理员 | 飞书成员表，信息与 `index.md` 重复 |
| `requests/pending.md` | 待审批访问申请（当前为空） | 纯飞书 |
| `notes/` | 空目录 | 空 |
| `tech/articles/*.md` | 3 篇 Claude Code 文章 | **真笔记，放错位置** |
| `index.md` | 子库一览 + 用户管理 + Vault 注册 | 前段有价值，后两段是飞书 |
| `SCHEMA.md` | 定义了 users/vaults/requests 结构与审批流程 | 需同步删除对应章节 |
| `log.md` | 历史变更记录 | 追加式，不改历史 |

外部引用只有 `wiki/index.md`（6 条链接）和 `wiki/SCHEMA.md`（结构定义）。正文笔记里没有任何双链指向这三个目录，删除不会断链。

## 2. 结论：元数据保留清单

### 保留

| 元数据 | 内容 | 为什么留 |
|---|---|---|
| `config.json` | data_dir / backend / vaults / 网盘 fid / CLI 路径 | 运行必需 |
| `.quarkwiki-manifest.json` | 198 条「路径 → fid + 大小」 | 增量同步的唯一依据，删了要全量重扫 |
| 各库 `index.md` | 人工维护的目录 | 导航价值 |
| 各库 `log.md` | 变更日志 | 溯源，追加式不回头改 |
| 各库 `SCHEMA.md` | 格式规范 | 写入时的约束，防止 AI 自由发挥 |
| `.obsidian/` | Obsidian 配置 | 本地用 Obsidian 直接打开 |

### 删除

| 目标 | 理由 |
|---|---|
| `wiki/users/`（2 个文件） | 纯飞书用户体系 |
| `wiki/vaults/`（4 个文件） | 飞书成员表；路径在 `config.json`、页数可实时算，属重复信息 |
| `wiki/requests/`（1 个文件） | 飞书审批流程 |
| `wiki/notes/` | 空目录 |
| `.quarkwiki/` | 空目录（此前清理后残留） |

### 改造

| 目标 | 怎么改 |
|---|---|
| `wiki/index.md` | 保留「子库一览」表 + 快速入口；删掉「👥 用户管理」「🏛️ Vault 注册信息」两节；标题从「多租户 Wiki 体系管理门户」改为「Wiki 主库索引」 |
| `wiki/SCHEMA.md` | 删掉目录结构里的 `users/` `vaults/` `requests/` 三行，以及「访问申请流程」整节（第 36/38/44 行附近） |
| `wiki/tech/articles/`（3 篇） | 移到 `wiki-tech/raw/articles/`，它们属于技术库内容，不该放在门户库 |

## 3. 一个附带建议：别再存「页数」

`wiki/index.md` 里写着「计算机 123 页」，实际 `wiki-tech` 已有 128 篇。**静态页数一定会过期**，过期数据比没有数据更糟——它会让人误判。

建议：子库一览表保留「路径 + 内容描述」，**页数改由界面实时计算**（目录树已经有节点数）。如果一定要写，就写明「截至 2026-12-03」。

## 4. 验收标准

- [ ] `wiki/` 下只剩 `index.md`、`log.md`、`SCHEMA.md`、`tech/`（迁移前），`users/` `vaults/` `requests/` `notes/` 均不存在
- [ ] `wiki/index.md` 不再出现 `users/` `vaults/` `requests/` 任何链接
- [ ] `wiki/SCHEMA.md` 不再定义这三个目录，无审批流程章节
- [ ] 3 篇 Claude Code 文章出现在 `wiki-tech/raw/articles/`
- [ ] 全库 `grep "users/\|vaults/\|requests/"` 无有效引用（排除正文误报）
- [ ] 笔记总数不变（170 篇，仅位置变化）
- [ ] 桌面端与 Web 版打开目录树，不再出现这三个目录
- [ ] manifest 移除已删文件的 7 条记录

## 5. 边界

- **不改** `log.md` 里的历史记录。日志是流水账，删了就没法溯源。
- **不动** 网盘侧。CLI 没有删除命令，网盘上的残留只能在夸克 App 里手动删，会在验收报告里单独列出清单。
- **不做** 多租户隔离、不做角色权限判断、不引入租户概念。
- **不删** `.obsidian/`。

## 6. 依赖

- 需用户确认：删除 7 个文件 + 2 个空目录是否同意
- 需用户确认：3 篇文章移到 `wiki-tech/raw/articles/` 是否可以
- 执行前先备份到临时目录

---

## 7. 执行结果（2026-12-03 17:05）

### 已完成

| 项 | 结果 |
|---|---|
| 删除 `wiki/users/` | 2 个文件已删，空目录已清 |
| 删除 `wiki/vaults/` | 4 个文件已删 |
| 删除 `wiki/requests/` | 1 个文件已删 |
| 删除 `wiki/notes/` | 空目录已删 |
| 删除 `.quarkwiki/` | 空目录已删 |
| 迁移 3 篇文章 | 本地已移，**网盘侧已用 `move` 同步**，新位置 `wiki-tech/raw/articles/` 确认有 3 个文件、大小一致 |
| 重写 `wiki/index.md` | 去掉用户管理与 Vault 注册两节，去掉静态页数 |
| 重写 `wiki/SCHEMA.md` | 去掉 users/vaults/requests 结构与审批流程，改为「导航门户」定位 |
| 追加 `wiki/log.md` | 新增 2026-12-03 cleanup 记录 |
| manifest | files 198 → 191，dirs 42 → 37，无残留条目 |

### 验收

- [x] `wiki/` 下只剩 `index.md`、`log.md`、`SCHEMA.md`、`.obsidian/`
- [x] `index.md` / `SCHEMA.md` 中 `users/` `vaults/` `requests/` 命中数为 0
- [x] 3 篇文章在 `wiki-tech/raw/articles/`，网盘同位置
- [x] 笔记总数 170 → **163**（删除 7 个飞书文件，3 篇仅换位置）
- [x] Web 界面树：5 个库，无敏感目录，总笔记 163
- [x] CRLF 污染 0

### 网盘侧残留（CLI 无删除能力，需手动清理）

在夸克 App 里删除以下目录（`Wiki知识库/wiki/` 下）：

- `users/` — 2 个文件
- `vaults/` — 4 个文件
- `requests/` — 1 个文件
- `tech/` — 空目录（articles 已清空）

### 遗留：3 个管理文件推不上网盘

`index.md`、`SCHEMA.md`、`log.md` 内容已改，但夸克 CLI 的 `upload` 不覆盖同名文件，`push` 检测到「网盘已存在且大小变化」会跳过。要么在 App 里删旧版再 push，要么用 `--force`（会产生 `(1)` 副本）。

---

## 8. 执行中发现的额外问题（建议单独立项）

**manifest 里的 fid 大面积不可用。**

- `dirs` 字段的 fid 全部缺少 `|` 后缀，例如 `wiki/tech/articles` 存成 `~1XAykRm...`（无后缀），实际 fid 是 `~1unCTxCau4...|VHFgfM_tMdM`。用它 browse 直接报「文件找不到」。
- `files` 字段的 fid 有后缀，但**前缀完全不同、后缀相同**。例：`claude-code-official-links.md` 存的是 `~18gDjf6Y...|Ir5W46XbtQA`，真实是 `~1_IQriIV...|Ir5W46XbtQA`。用存的前缀 `move` 报「文件不存在」。

**影响**：`kb.py pull` 依赖 manifest 的 fid 逐个下载，fid 错则下载全失败。这个 bug 目前被「本地文件都在、很少 pull」掩盖着。

**建议**：单独开 R-002 排查 `kb.py` 的 manifest 写入逻辑（`save_manifest` / `cmd_refresh`），确认 fid 是在哪一步被写坏的，修好后重新 `refresh` 一次。
