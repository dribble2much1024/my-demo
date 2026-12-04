# QuarkWiki Desktop — 功能点与技术方案

> 基于现有的 `quark-wiki` skill（纯文件驱动 Web 版），用 Rust + GUI 框架做桌面端。
> 桌面端要把 Web 版刻意砍掉的能力（浏览统计、引用计数、标星、主题提炼）加回来，并且这次**不再靠实时扫盘**，而是靠 SQLite + 向量索引。

---

## 0. 一句话定位

| | Web 版（现有 skill） | 桌面版（本项目） |
|---|---|---|
| 定位 | 零依赖、单文件、随时可扔 | 带索引与语义能力的长期主力库 |
| 数据 | Markdown 文件即全部 | 文件 + 可重建的派生索引 |
| 统计 | 无（已砍） | 浏览 / 反链 / 标星，落 SQLite |
| 检索 | 逐文件扫盘 + 字面打分 | BM25 倒排 + 向量混合召回 |
| 提炼 | 无（已砍） | 召回 → 聚类 → 人工确认 → LLM 合成 → 沉淀 |

### 最重要的设计原则

**Markdown 文件是唯一真相源，数据库只是可删除、可重建的派生缓存。**

推论：
- 删掉 `index.db` 和 `search/` 重启即可全量重建，不丢内容
- Obsidian 照常打开、夸克同步照常工作
- DB 只存「文件里没有的东西」：浏览记录、标星、向量、分词索引
- 任何"文件改了但 DB 没跟上"的情况，靠 `hash` 比对自动修复

这条原则是整套架构的地基，后面所有设计都服从它。

---

## 1. 功能点清单

### 1.1 基础能力（从 Web 版继承，行为不变）

| # | 功能 | 说明 |
|---|---|---|
| 1 | 多库结构 | wiki / wiki-tech / wiki-beikao / wiki-creative / wiki-finance，Obsidian 兼容 |
| 2 | Markdown 渲染 | 标题、表格、代码块、引用、图片、`[[wikilink]]` |
| 3 | 目录树 | 折叠展开、当前节点高亮、**定位按钮**（准星，展开父级 + 滚到视口中间 + 闪三下） |
| 4 | 打开 / 编辑 / 保存 / 删除 | 前端自绘弹窗（不用原生 `alert/prompt`，WebView 里会被禁用） |
| 5 | 新建笔记 | 写 frontmatter 骨架 → 落盘 → 刷新树 |
| 6 | frontmatter 解析 | `title/type/tags/sources/created/updated/source_url` |
| 7 | index.md / log.md | `add` 只追加一行，不覆盖人工维护的目录 |
| 8 | 返回导航 | 视图栈（`navStack` + `currentRenderer`），Alt+← 也可退 |
| 9 | 夸克网盘同步 | status / pull / push / refresh，manifest 按文件大小增量 |

### 1.2 恢复的功能（本次重点，桌面端重做）

| # | 功能 | Web 版原实现 | 桌面端新实现 |
|---|---|---|---|
| 10 | **浏览次数** | 打开就 POST `/api/view`，落 `views.json` | `doc_view` 事件表 + `doc_stat.views` 物化；**30 秒去抖**，同一篇反复打开只算一次 |
| 11 | **引用次数** | 扫所有 md 前 800 字数 `[[链接]]` | `link` 表倒排索引，索引时增量维护；查询 O(1) |
| 12 | **标星** | `views.json` 里一个布尔 | `doc_stat.starred` + `starred_at` + `note`（可写收藏理由） |
| 13 | **主题提炼** | 4-gram Jaccard + 素材包 + 剪贴板交接 | 向量聚类 + 人工多选确认 + 内置 LLM 流式合成，全在应用内闭环 |
| 14 | **排序与筛选** | 索引页下拉（引用/浏览/名称） | 索引视图多列排序 + 按库/类型/标签/标星筛选 |
| 15 | **统计概览** | 一行「共 N 篇 · 被引用 M 篇 · 累计打开 K 次」 | 独立统计面板：热门 Top N、长期未访问、标签分布 |

### 1.3 桌面端新增（有了 DB 和向量库才做得成）

| # | 功能 | 价值 |
|---|---|---|
| 16 | **语义检索** | 自然语言问「Redis 主从切换丢数据怎么办」能召回相关笔记，不必命中关键词 |
| 17 | **混合检索** | BM25 + 向量 RRF 融合，路径/文件名精确命中仍给最高权重（保留原五档打分的直觉） |
| 18 | **相关推荐** | 打开一篇时右侧显示「语义相近的 5 篇」，替代原来靠人工维护的双链 |
| 19 | **近重复检测** | 向量余弦 > 0.92 聚类，比 4-gram Jaccard 更能识别同义改写 |
| 20 | **反链面板** | 右侧显示「谁引用了我」，点进去跳转 |
| 21 | **增量合并提示** | 新素材与已有提炼页 `sources` 重合度过高时，提示"合并进原篇"而非新建 |
| 22 | **阅读历史** | 最近打开列表，支持"继续上次阅读" |
| 23 | **全文索引离线可用** | 倒排索引落盘，启动即可搜，不再逐文件读前 8KB |

### 1.4 明确不做（避免范围失控）

- 云协作 / 多人编辑
- 移动端
- 自建模型训练
- 图片 OCR（沿用 Web 版的做法：需要时手工处理）
- 富文本所见即所得编辑器（保持 Markdown 源码编辑 + 实时预览，这是知识库的取舍）

---

## 2. 技术选型

> 版本均为 2026-12 查询 crates.io 得到的当前稳定版。

### 2.1 GUI 框架：推荐 **Tauri 2.13**

| 维度 | **Tauri 2.13** | egui / eframe 0.38 | Slint | Dioxus |
|---|---|---|---|---|
| 渲染 | 系统 WebView（WebView2） | 自绘（wgpu/glow） | 自绘 | WebView 或 Blitz |
| Markdown 渲染质量 | ★★★★★ 直接用现成 JS 渲染器 | ★★★ `egui_commonmark` 表格/代码偏弱 | ★★ 需自己实现 | ★★★★ |
| 文本选择 / 复制 / 滚动惯性 | 浏览器级 | 手写 | 手写 | 浏览器级 |
| 复用现有 `index.html` | **可直接搬** | 全部重写 | 全部重写 | 部分重写 |
| 中文输入法（IME） | 原生支持 | 0.3x 后基本可用但仍有坑 | 可用 | 原生 |
| 安装包体积 | ~8MB + 系统 WebView | ~6MB 全静态 | ~8MB | ~8MB |
| 生态（托盘、自动更新、单实例） | 插件齐全 | 需自己接 | 较少 | 成长中 |
| 纯 Rust（无 JS） | ✗ | ✓ | ✓ | 部分 |

**结论：选 Tauri 2.13。**

理由：
1. 这个应用 80% 的界面是"渲染 Markdown + 一棵树 + 一个搜索框"，Web 技术在这件事上领先自绘框架一个量级。`egui_commonmark` 渲染带合并单元格的中文表格、代码块横向滚动、图片懒加载，都要额外写不少代码且效果仍不如浏览器。
2. 现有 `index.html`（651 行，已验证可用）可以整体搬进 `src/`，直接省掉 M0 阶段一半工作量。
3. 真正需要 Rust 的部分——索引、向量、SQLite、同步、LLM 调用——本来就在后端，和 UI 框架无关。

**如果坚持纯 Rust 自绘**，第二选择是 egui 0.38：单文件二进制、无 WebView 依赖、启动更快，代价是文本渲染与编辑体验要打磨很久。这个取舍建议由你拍板（见第 9 节）。

### 2.2 数据层：SQLite + rusqlite

| 组件 | 选型 | 理由 |
|---|---|---|
| 数据库 | **SQLite（WAL 模式）** | 单文件、零运维、事务安全、可随时删除重建 |
| 驱动 | **rusqlite 0.43** | 同步 API 简单直接，加载扩展（sqlite-vec）最方便 |
| 连接池 | deadpool-sqlite 0.14 | 配合 `tokio::task::spawn_blocking`，避免 async 传染到全栈 |
| 迁移 | rusqlite_migration 或 `PRAGMA user_version` 手写 | 版本化 DDL，升级不丢数据 |

> 为什么不用 `sqlx`：它对 SQLite 扩展的加载比较绕，而 `sqlite-vec` 需要注册 auto-extension。本地单用户应用也不需要连接池级别的并发，rusqlite 更省心。

### 2.3 检索层：tantivy + jieba 分词

| 组件 | 选型 | 说明 |
|---|---|---|
| 全文索引 | **tantivy 0.27** | 真 BM25、snippet 高亮、短语/模糊查询，比 FTS5 强一档 |
| 中文分词 | **tantivy-jieba 0.21** | 给 tantivy 提供 jieba Tokenizer，中文按词切分 |
| 分词词典 | jieba-rs 0.11 | 支持自定义词典（把技术术语、库名加进去，如 `Redisson`、`ByteBuf`） |

**为什么不用 SQLite FTS5**：`unicode61` 不切中文；`trigram` 要求查询 ≥ 3 字符，而「面经」「网关」这类 2 字词直接失效。手工用 jieba 预分词写入 FTS5 可行，但 snippet 高亮会变成带空格的分词串，显示难看。tantivy 的分词器接口正好解决这件事。

索引文件放 `<data_dir>/.quarkwiki/search/`，与 DB 同级、同样可删可重建。

### 2.4 向量层：sqlite-vec

| 组件 | 选型 | 说明 |
|---|---|---|
| 向量存储 | **sqlite-vec 0.1.9** | SQLite 扩展，向量和元数据同库同事务，删除文档时向量级联清理 |
| 检索方式 | 暴力 KNN（`MATCH` + `k`） | 1 万 chunk 量级下 < 20ms，够用；不必上 HNSW |
| 升级路径 | LanceDB 0.42 | 若 chunk 超 10 万或需要 IVF/HNSW，再迁 |

**为什么不用 LanceDB 起步**：LanceDB 是列存 + 版本化写入，适合批量导入和 ANN 大规模检索，但**频繁单文件小改**会产生大量小版本文件、需要 compaction。知识库恰好是"一天改十几次、每次改一篇"的模式，行级 upsert 的 SQLite 更合身。

**为什么不用内存 HNSW（usearch/hnsw_rs）**：每次启动都要重建图，170 篇还好，几千篇就要等几秒。落盘可复用的 sqlite-vec 更稳。

### 2.5 Embedding

| 方案 | 选型 | 说明 |
|---|---|---|
| 默认（本地） | **fastembed 7.8 + `bge-small-zh-v1.5`** | 512 维，中文语义质量好，量化 ONNX 约 30–60MB，首次运行下载 |
| 备选（本地） | ort 2.0.0-rc.15 直接加载 ONNX | fastembed 的 `try_new_from_user_defined` 若配置不顺，退回裸 ort |
| 备选（远程） | reqwest 调 OpenAI / DeepSeek / 智谱 / 阿里百炼 | 用户填 API Key，质量更高但要走网络、有成本 |

模型缓存到 `~/.cache/quarkwiki/models/`。**首次索引在后台线程跑，带进度条**，不阻塞界面（170 篇约 30–60 秒）。

### 2.6 Markdown 解析

| 用途 | 选型 |
|---|---|
| 抽取 frontmatter | gray_matter 0.3（注意：`serde_yaml` 已废弃，需换 `serde_yaml_ng` 或 `saphyr`） |
| 抽取 `[[wikilink]]` / `[md](link)` | pulldown-cmark 0.13 走一遍事件流，或直接正则（wikilink 不是标准语法，正则更省事） |
| 渲染 | 前端 JS（沿用现有 `renderDoc`，或换 `markdown-it` + `highlight.js`） |

Rust 侧只需要"解析出结构"，不需要"渲染成 HTML"——渲染交给前端。

### 2.7 其他关键依赖

| 用途 | 选型 |
|---|---|
| 异步运行时 | tokio 1.54 |
| 文件监听 | notify 9.0 + notify-debouncer-full（500ms 防抖） |
| 内容哈希 | blake3 1.8（判断文件是否真的变了） |
| 并行索引 | rayon 1.12（多文件并行抽正文、算 embedding） |
| HTTP | reqwest 0.13（LLM 调用、可选的同步重写） |
| 序列化 | serde / serde_json |
| 日志 | tracing + tracing-subscriber |

### 2.8 夸克同步

**v1：子进程调用现有 `quark-drive.cjs`。**
- 已验证可用，零重写风险
- Rust 侧 spawn Node，解析 NDJSON 输出
- 代价：依赖用户机器上有 Node（本机已有 v22.22.2）

**v2：用 reqwest 重写。**
- 去掉 Node 依赖，安装包更干净
- 但夸克的 OAuth 刷新、分片上传、重名不覆盖等坑都要重新踩一遍

抽象成 `trait SyncBackend { async fn status/pull/push/refresh }`，v1 是 `QuarkCliBackend`，v2 换 `QuarkHttpBackend`，上层不动。

---

## 3. 数据库设计

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

-- ========== 文档 ==========
CREATE TABLE doc (
  id       INTEGER PRIMARY KEY,
  path     TEXT NOT NULL UNIQUE,   -- 相对 data_dir，如 wiki-tech/notes/redis-interview-qa.md
  vault    TEXT NOT NULL,
  title    TEXT,
  type     TEXT,                   -- concept | note | entity | comparison | raw | digest
  tags     TEXT,                   -- JSON 数组
  size     INTEGER,
  mtime    INTEGER,
  hash     TEXT,                   -- blake3(正文)，变了才重建索引
  created  TEXT,
  updated  TEXT
);
CREATE INDEX idx_doc_vault ON doc(vault);
CREATE INDEX idx_doc_type  ON doc(type);

-- ========== 计数与标星（物化，避免每次 COUNT） ==========
CREATE TABLE doc_stat (
  doc_id         INTEGER PRIMARY KEY REFERENCES doc(id) ON DELETE CASCADE,
  views          INTEGER NOT NULL DEFAULT 0,
  last_viewed_at INTEGER,
  refs           INTEGER NOT NULL DEFAULT 0,   -- 被 wikilink 引用的次数
  digested       INTEGER NOT NULL DEFAULT 0,   -- 被提炼页收录的次数
  starred        INTEGER NOT NULL DEFAULT 0,
  starred_at     INTEGER,
  star_note      TEXT
);
CREATE INDEX idx_stat_starred ON doc_stat(starred, starred_at);

-- ========== 浏览事件（明细，可算停留时长与趋势） ==========
CREATE TABLE doc_view (
  id          INTEGER PRIMARY KEY,
  doc_id      INTEGER NOT NULL REFERENCES doc(id) ON DELETE CASCADE,
  viewed_at   INTEGER NOT NULL,
  duration_ms INTEGER,             -- 关闭/切换时回填，未回填为 NULL
  source      TEXT                 -- tree | search | wikilink | related | history
);
CREATE INDEX idx_view_doc ON doc_view(doc_id, viewed_at DESC);

-- ========== 链接（双链倒排） ==========
CREATE TABLE link (
  src_id   INTEGER NOT NULL REFERENCES doc(id) ON DELETE CASCADE,
  dst_path TEXT NOT NULL,          -- 原始目标（可能是未解析的 wikilink）
  dst_id   INTEGER REFERENCES doc(id) ON DELETE SET NULL,
  kind     TEXT NOT NULL,          -- wikilink | md_link
  PRIMARY KEY (src_id, dst_path, kind)
);
CREATE INDEX idx_link_dst     ON link(dst_id, kind);
CREATE INDEX idx_link_dstpath ON link(dst_path);

-- ========== 提炼页 → 来源 ==========
CREATE TABLE digest_source (
  digest_id INTEGER NOT NULL REFERENCES doc(id) ON DELETE CASCADE,
  source_id INTEGER NOT NULL REFERENCES doc(id) ON DELETE CASCADE,
  PRIMARY KEY (digest_id, source_id)
);

-- ========== 分块（向量检索的最小单位） ==========
CREATE TABLE chunk (
  id       INTEGER PRIMARY KEY,
  doc_id   INTEGER NOT NULL REFERENCES doc(id) ON DELETE CASCADE,
  seq      INTEGER NOT NULL,       -- 块序号
  heading  TEXT,                   -- 所属 h2 标题，用于展示"来自哪一节"
  text     TEXT NOT NULL,
  start    INTEGER,                -- 在原文中的字符偏移，用于跳转定位
  UNIQUE (doc_id, seq)
);

-- ========== 向量（sqlite-vec） ==========
-- 语法以 sqlite-vec 0.1.9 官方 README 为准
CREATE VIRTUAL TABLE vec_chunk USING vec0(
  embedding FLOAT[512] distance_metric=cosine,
  +chunk_id INTEGER,
  +doc_id   INTEGER
);

-- ========== 提炼任务（人工确认后落库，支持中断恢复） ==========
CREATE TABLE digest_task (
  id          INTEGER PRIMARY KEY,
  topic       TEXT NOT NULL,
  vault       TEXT,
  status      TEXT NOT NULL,       -- collecting | confirming | composing | done | failed
  candidates  TEXT,                -- JSON：召回结果与相似度
  selected    TEXT,                -- JSON：用户勾选的 doc_id
  target_path TEXT,
  llm_model   TEXT,
  created_at  INTEGER,
  updated_at  INTEGER,
  error       TEXT
);
```

**几个设计取舍**

- `doc_stat` 单独一张表而不是放 `doc` 里：计数更新极频繁，和文档元数据分表能减少锁竞争，也方便整体重算（`UPDATE ... SET refs = (SELECT COUNT(*) ...)`）。
- `link.dst_path` 保留原文：wikilink 可能指向不存在的页面（`dst_id` 为 NULL），这种"悬空链接"恰恰是有价值的待写清单。
- `chunk.start` 存字符偏移：搜索结果点进去能直接滚到对应段落，而不是从头读。
- `digest_task` 落库：LLM 合成长文可能几十秒到几分钟，中途关窗口要能恢复，不能只放内存。

---

## 4. 关键流程

### 4.1 增量索引

```
启动
 └─ 扫描 data_dir 下所有 .md（跳过 . 开头的目录）
     └─ 对每个文件算 blake3 → 与 doc.hash 比对
         ├─ 相同 → 跳过（不读全文，只读 stat + 哈希）
         └─ 不同/新文件 → 加入待索引队列
             └─ rayon 并行：抽 frontmatter → 抽链接 → 分块 → 算 embedding
                 └─ 单事务写入：doc / link / chunk / vec_chunk / fts
                     └─ 索引结束后批量重算 doc_stat.refs / digested
```

运行期由 `notify` 监听：文件保存 → 500ms 防抖 → 只重索引该文件。

**分块策略**：按 `##` 标题切，单块 ≤ 800 字符；超长段落按句号再切；相邻块重叠 80 字符防止跨块语义断裂。单块太短（< 80 字）就并入下一块。

### 4.2 浏览计数（含去抖，这是 Web 版踩过的坑）

Web 版 bug：`save()` 和「取消编辑」都调 `openFile()`，而无条件上报浏览 → **每保存一次多算一次**，测试中把某篇刷到 10 次。

桌面版修法：
1. 前端 `open_doc(path, source)` → Rust `record_view`
2. Rust 侧维护 `last_view: HashMap<doc_id, Instant>`，**同一篇 30 秒内重复打开直接返回**（不入库）
3. 真正的"重新阅读"（间隔 > 30 分钟）才新增 `doc_view` 行
4. 编辑保存后的重绘**不经过** `open_doc`，走单独的 `refresh_doc_view()`（只重渲染，不计次）

停留时长：前端在切换文档 / 窗口失焦 / 关闭时上报 `duration_ms`，回填到最近一条 `doc_view`。

### 4.3 引用计数

两个独立指标，别混成一个数：

| 指标 | 来源 | 含义 |
|---|---|---|
| `refs` | `link` 表 `kind='wikilink'` 且 `dst_id = X` | 有多少篇正文链到我（普通反链） |
| `digested` | `digest_source` 表 | 有多少篇提炼页把我当来源收录 |

索引结束时批量重算（不逐次累加，避免漂移）：

```sql
UPDATE doc_stat SET refs = (
  SELECT COUNT(DISTINCT src_id) FROM link WHERE dst_id = doc_stat.doc_id AND kind = 'wikilink'
);
UPDATE doc_stat SET digested = (
  SELECT COUNT(*) FROM digest_source WHERE source_id = doc_stat.doc_id
);
```

### 4.4 标星

`doc_stat.starred` 切换 + `starred_at` 时间戳 + 可选 `star_note`（一句话写为什么值得回看）。
索引视图可筛「只看标星」，按 `starred_at DESC` 排。

### 4.5 主题提炼（五步，全在应用内闭环）

```
① 召回      主题词 ──┬─→ tantivy BM25 top 50
                     └─→ 主题词 embedding → vec_chunk KNN top 50
                          └─→ RRF 融合（k=60）→ 去重 → 取 top 20~30

② 聚类      对召回集合做两两余弦，> 0.92 视为近重复
             → 每簇取"信息量最大"的一篇作代表（长度 × 标题层级加权）

③ 人工确认  原生列表：勾选框 + 标题 + 路径 + 摘要 + 与主题的相似度
             近重复的折叠成一组，可展开挑代表
             默认全选"代表篇"，重复篇默认不选

④ 合成      reqwest 调 LLM（OpenAI 兼容接口），流式返回
             提示词：去重合并、同一结论留最准的一条、标出矛盾点、每块保留 [[来源]]
             结果在中间栏可编辑，确认后才落盘

⑤ 沉淀      写 md（frontmatter 带 sources）→ 更新 doc/link/digest_source
             → 给每个来源页末尾加 `> 已提炼至 [[slug]]（日期）`
             → 重算 refs/digested
```

与 Web 版的关键差异：
- **不再有"素材包"中间文件**，召回结果直接进 `digest_task.candidates`（JSON），不落一堆 md
- **不再靠剪贴板交接**，LLM 在应用内调用
- 合成结果**可编辑后再存**，不是一次性生成
- 重复提炼时检测 `sources` 重合度，超过 60% 提示"合并进原篇"

### 4.6 混合检索

```
query
 ├─ 预处理：识别 `#tag`、`vault:wiki-tech`、`type:digest` 等前缀 → 变成 SQL 过滤条件
 ├─ 关键词路：jieba 分词 → tantivy BM25 → top 50（含 snippet）
 ├─ 语义路：embedding → vec_chunk KNN → top 50
 ├─ 融合：RRF（score = Σ 1/(60 + rank)）
 └─ 加权：路径/文件名精确匹配 ×1.5（保留原五档打分的直觉）
```

结果列表显示：标题 + 路径 + 命中片段（关键词高亮）+ 来源标签（`关键词` / `语义` / `路径匹配`）。

---

## 5. 架构与目录

```
quark-wiki-desktop/
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs
│       ├── state.rs          # AppState：db 池、tantivy reader、embedder、watcher
│       ├── commands/         # #[tauri::command]，前端唯一入口
│       │   ├── doc.rs        # tree / read / save / create / delete
│       │   ├── search.rs     # keyword / semantic / hybrid
│       │   ├── stat.rs       # record_view / toggle_star / stats
│       │   ├── digest.rs     # collect / cluster / compose_stream / commit
│       │   └── sync.rs       # status / pull / push / refresh
│       ├── db/
│       │   ├── mod.rs        # 连接池、迁移
│       │   ├── schema.rs     # DDL
│       │   └── repo.rs       # doc / stat / link / chunk 的读写
│       ├── index/
│       │   ├── scanner.rs    # 扫盘 + blake3 比对 + 队列
│       │   ├── chunker.rs    # 按 h2 分块
│       │   ├── fts.rs        # tantivy 建索引 / 查询 / snippet
│       │   └── vector.rs     # sqlite-vec 写入 / KNN
│       ├── embed/
│       │   ├── mod.rs        # trait Embedder
│       │   ├── local.rs      # fastembed / ort
│       │   └── remote.rs     # OpenAI 兼容
│       ├── md/
│       │   ├── frontmatter.rs
│       │   └── links.rs      # wikilink / md_link 抽取
│       ├── vault/
│       │   ├── config.rs     # 读 config.json，兼容现有格式
│       │   └── manifest.rs   # 复用 .quarkwiki-manifest.json
│       ├── sync/
│       │   ├── mod.rs        # trait SyncBackend
│       │   └── quark_cli.rs  # v1：spawn node
│       └── llm/
│           └── client.rs     # OpenAI 兼容 + SSE 流式
├── src/                      # 前端（从现有 index.html 拆出来）
│   ├── index.html
│   ├── app.js
│   ├── views/
│   │   ├── tree.js           # 目录树 + 定位
│   │   ├── doc.js            # 文档渲染 + 编辑
│   │   ├── search.js         # 搜索结果
│   │   ├── index-panel.js    # 索引视图（排序 / 标星 / 引用）
│   │   ├── digest.js         # 提炼工作台
│   │   └── stats.js          # 统计面板
│   └── styles.css
└── docs/
    └── DESIGN.md
```

### 界面布局

```
┌──────────────────────────────────────────────────────────────────┐
│ 搜索框（支持 #tag / vault: / type:）      ☆标星  编辑  同步  设置 │
├──────────────┬───────────────────────────────────┬───────────────┤
│ 目录 │ 搜索  │                                   │ 大纲           │
│ 索引 │ 提炼  │         Markdown 正文             │ 反链 (12)      │
│ ──────────── │                                   │ 相关推荐 (5)   │
│              │                                   │ 被提炼 (3)     │
│  ▾ wiki-tech │                                   │               │
│    ▾ notes   │                                   │               │
│      redis…  │                                   │               │
│      mysql…  │                                   │               │
├──────────────┴───────────────────────────────────┴───────────────┤
│ 索引完成 · 170 篇 · 2 分钟前同步 · 向量模型 bge-small-zh          │
└──────────────────────────────────────────────────────────────────┘
```

左栏做成 **4 个可切换 tab**（目录 / 搜索 / 索引 / 提炼），比 Web 版"整页跳转再返回"更符合桌面习惯，也解决了当初「点了具体文章回不去上级页面」的问题——因为不再有页面跳转，只是栏内切换。

右栏是 Web 版没有的：**大纲 + 反链 + 相关推荐 + 被提炼**，这正是"引用计数"最自然的呈现方式——不是列表里的一个数字，而是打开文章就能看到"谁引用了我"。

---

## 6. 性能预算

| 操作 | 目标 | 依据 |
|---|---|---|
| 冷启动到可交互 | < 800ms | DB 已建索引，只查元数据 |
| 目录树加载 | < 20ms | 一条 SQL 取全部 doc，前端渲染 |
| 全文搜索（170 篇） | < 30ms | tantivy 内存 reader |
| 全文搜索（1 万篇） | < 100ms | 同上 |
| 向量检索（1 万 chunk） | < 20ms | sqlite-vec 暴力 KNN |
| 打开一篇笔记 | < 50ms | 读文件 + 渲染 |
| 增量索引（单文件） | < 200ms | 不含 embedding |
| 增量索引（含 embedding） | < 800ms/篇 | 本地 CPU 推理 |
| 首次全量索引（170 篇） | 30–60s | 主要是 embedding，后台跑 |

> 对照：Web 版 `/api/tree` 优化后是 10.7ms（170 篇），但它每次都要 `walk` 文件系统。桌面版直接查表，且**不需要在 tree 里附带任何统计**——统计走独立的 `stat` 查询。

---

## 7. 实施阶段

| 里程碑 | 内容 | 产出 |
|---|---|---|
| **M0 骨架** | Tauri 2 工程 + 三栏布局 + 目录树 + 渲染 + 打开/编辑/保存/删除 + 定位按钮 | 功能等价 Web 版，能日常用 |
| **M1 索引层** | SQLite schema + 扫描器 + 增量索引 + tantivy 全文检索 | 搜索升级为 BM25，支持中文分词与高亮 |
| **M2 统计层** | `record_view` + `refs` 计算 + 标星 + 索引视图 + 统计面板 + 反链面板 | **浏览/引用/标星回来了** |
| **M3 语义层** | embedding + sqlite-vec + 混合检索 + 相关推荐 + 近重复检测 | 语义搜索可用 |
| **M4 提炼台** | 召回 + 聚类 + 人工确认 + LLM 流式合成 + 沉淀 + 来源标记 | **主题提炼回来了**，且闭环 |
| **M5 同步与打包** | 夸克同步接入 + 设置页 + 安装包 + 自动更新 | 可分发 |

M0–M2 是"恢复原能力"，M3–M4 是"做得比原来好"。建议 M2 做完就先自用一段时间，验证统计口径对不对，再进 M3。

---

## 8. 风险与对策

| 风险 | 影响 | 对策 |
|---|---|---|
| 中文分词质量差，召回不准 | 搜索体感差 | 自定义词典加技术术语；保留关键词路兜底；对比测试 jieba vs 字级 bigram |
| 首次 embedding 要下 30–60MB 模型 | 首启慢、离线不可用 | 后台下载 + 进度条；提供"跳过语义功能"开关，纯关键词也能用 |
| LLM 合成长文超上下文 | 提炼失败或质量差 | 按主题簇分批合成再合并；显示 token 估算；允许只选部分候选 |
| tantivy 索引与文件不一致 | 搜到已删内容 | 索引写入与 DB 更新放同一事务边界；提供"重建索引"按钮；启动时校验 doc 数量 |
| Tauri 依赖 WebView2 | 老系统装不上 | Win10/11 自带；安装包内置 WebView2 bootstrapper |
| 夸克 CLI 依赖 Node | 分发时用户没装 Node | v1 明确标注依赖；v2 用 reqwest 重写 |
| 统计口径漂移 | 数字对不上 | 计数一律批量重算而非累加；提供"重算统计"命令 |

---

## 9. 已确认的技术决策（2026-12-02）

| 决策项 | 选定方案 | 影响 |
|---|---|---|
| GUI 框架 | **Tauri 2.13** | 复用现有 `index.html`；接受 WebView2 依赖；不是纯 Rust 自绘 |
| LLM 合成 | **应用内直连 API**（OpenAI 兼容） | 需要设置页填 API Key；M4 要做流式渲染与可编辑预览 |
| 夸克同步 | **v1 子进程调 `quark-drive.cjs`** | 保留 Node 依赖；用 `trait SyncBackend` 抽象，v2 可换 reqwest |

### 环境核对（本机已就绪）

| 组件 | 版本 |
|---|---|
| rustc / cargo | 1.98.1 |
| Node / npm | 22.22.2 / 10.9.7 |
| WebView2 Runtime | 158.0.4370.33 |

M0 无阻塞，可直接开工。

---

## 10. 用户数据保障

"用户数据如何保证"其实是四个不同的问题，混在一起谈会漏项：

| 问题 | 关心什么 | 主要手段 |
|---|---|---|
| **会不会丢** | 崩溃、误删、改错、磁盘故障 | 原子写入 + 软删除 + 版本历史 + 可重建索引 |
| **会不会漏** | 笔记内容被发到第三方 | 本地优先 + 最小化外发 + 密钥进钥匙串 + 零遥测 |
| **会不会乱** | 外部改动、多实例、同步冲突 | 单一写者 + 哈希检测 + 冲突三选一 |
| **会不会被绑架** | 换个工具就打不开 | 标准 Markdown + 标准 SQLite + 整库导出 |

### 10.1 不丢：写入安全

**（1）原子写入。** 现有 Web 版是 `fs.writeFileSync(abs, content)` 直接覆盖——写到一半崩溃，文件就被截断成半篇。桌面版改成：

```
写 .<文件名>.tmp → File::sync_all() 落盘 → fs::rename(tmp, target) 原子替换
```

`rename` 在同一分区是原子的，断电最坏情况是"要么旧内容、要么新内容"，不会出现半篇。`sync_all()` 不能省——否则数据还在页缓存里，掉电就没了。

**（2）编辑态自动保存。** 编辑时 2 秒防抖自动写盘，不依赖用户点"保存"。同时每 15 秒把编辑缓冲快照到 `.quarkwiki/crash/<doc_id>.draft`，下次启动检测到残留 draft 时提示"上次有未保存内容，是否恢复"。

**（3）软删除 + 回收站。** 现有 Web 版 `fs.unlinkSync` 删了就没了。桌面版改为移到：

```
.quarkwiki/trash/<ISO时间戳>/<原相对路径>
```

保留 30 天，启动时清理过期项，UI 提供回收站可还原。这是对现有实现最直接的一处改进。

**（4）版本历史。** 保存前若内容哈希变化，把**旧版本**存到 `.quarkwiki/history/<doc_id>/<hash前8位>.md`（用 hash 当文件名，天然去重）。保留策略：最近 20 个版本 + 7 天前的每天保留最后一个。

体积估算：170 篇 × 20 版本 × 平均 5KB ≈ 17MB，可接受。改错了能回滚，比"文件是真相源所以不会丢"实在得多——文件确实不会丢，但会被改坏。

**（5）SQLite 崩溃安全。**

```sql
PRAGMA journal_mode = WAL;      -- 崩溃安全，已提交事务不丢
PRAGMA synchronous  = NORMAL;   -- WAL 下的推荐值，不会损坏，最坏丢最后几个事务
```

启动时跑 `PRAGMA quick_check`（比 `integrity_check` 快得多）。校验失败就把 `index.db` 改名成 `index.db.corrupt.<时间戳>`，自动重建，并提示用户"索引已重建，笔记文件未受影响"。

**（6）索引永远可重建。** 这是第 0 节那条原则的实际价值：`index.db` 和 `search/` 全删，重启后 30–60 秒重建完毕，一篇笔记都不少。所以这两个目录可以放心当作"随时可弃的缓存"，用户手动删、杀毒软件误删、迁移到新机器，都不构成数据损失。

### 10.2 不漏：隐私边界

引入 LLM 和 embedding 之后，这是最容易出问题的地方。

**（1）本地优先。** 语义检索用的 embedding 默认在本地算（fastembed + bge-small-zh），**全文不出机器**。只有"提炼合成"这一步必须外发，而且只在用户主动点「合成」时发生，绝不在后台偷跑。

**（2）外发前明确告知。** 点合成时弹窗写清楚：

> 将发送 **12 篇**笔记、约 **38,000 tokens** 到 DeepSeek（api.deepseek.com）
> [查看将要发送的内容]　[取消]　[确认发送]

"查看将要发送的内容"展开的就是实际请求体里的原文，用户能核对、能删掉敏感段落再发。

**（3）最小化发送。** 三个收敛点：
- 只发用户**勾选**的候选篇目，不是全库
- 每篇只发**命中的章节**（chunk）+ 标题上下文，不是全文——长文尤其重要
- 提示词可编辑，用户能手动删段落

**（4）密钥进系统钥匙串。** API Key 用 `keyring` crate 存 Windows 凭据管理器 / macOS Keychain，**绝不写进明文配置文件**。`config.json` 里只存一个引用名（如 `quarkwiki/llm/deepseek`）。

**（5）零遥测。** 不集成任何 analytics。日志只写本地文件，默认 INFO 级别，**不记录正文内容**（只记路径、耗时、错误码）。崩溃转储默认关闭，开启时明确列出会包含哪些信息。

**（6）不开网络端口。** 现有 Web 版监听 `127.0.0.1:7788`，同机任何程序都能访问（虽然是本机，但浏览器里的恶意页面也能打）。桌面版走 Tauri 的进程内 IPC，**不监听任何 TCP 端口**，攻击面小一截。

**（7）DB 加密（可选，非默认）。** 浏览记录、标星、搜索历史属于隐私。可以用 SQLCipher（`rusqlite` 的 `bundled-sqlcipher` feature）加密 `index.db`，密码取自钥匙串。

但要说清楚：**Markdown 文件本身是明文的**，DB 加密只保护元数据，边际收益有限。所以做成设置项，默认关闭，只在"共用电脑"场景下建议打开。

### 10.3 不乱：一致性

**（1）单一写者。** 用 `tauri-plugin-single-instance`，第二次启动时聚焦已有窗口而不是开新实例。两个进程同时写同一批文件是数据损坏的经典来源。

**（2）外部改动感知。** `notify` 监听数据目录，Obsidian 里改完 500ms 内被感知并重新索引。打开笔记时记下 `hash`，保存前再比对一次：
- hash 没变 → 正常保存
- hash 变了（app 打开期间被外部改过）→ 弹窗三选一：**覆盖 / 另存为副本 / 放弃我的修改**

**（3）同步冲突。** `push` 前先 `refresh` 远端清单比对大小，远端比本地新则提示先 `pull`。复用现有 manifest 逻辑，不引入新的冲突模型——夸克 CLI 本来就不支持覆盖上传，反而天然避免了"互相覆盖"。

### 10.4 不被绑架：可迁移

- 数据是**标准 Markdown + YAML frontmatter**，任何编辑器能读，Obsidian 直接打开
- 索引是**标准 SQLite 文件**，`sqlite3` 命令行就能查
- 数据目录默认放 `~/QuarkWiki`，**不放 AppData 隐藏目录**，用户随时能看见、能备份、能挪走
- 提供"导出整库"（打包 zip，含附件）
- 卸载 app 不影响数据目录

### 10.5 对照：现有 Web 版的四个缺口

| 缺口 | Web 版现状 | 桌面版 |
|---|---|---|
| 保存非原子 | `fs.writeFileSync` 直接覆盖，崩溃可能截断 | tmp + `sync_all` + `rename` |
| 删除即真删 | `fs.unlinkSync`，无回收站 | 软删除 + 30 天回收站 |
| 无版本历史 | 改错只能靠网盘旧副本 | `history/` 按哈希存版本，可回滚 |
| 监听本机端口 | `127.0.0.1:7788` | Tauri IPC，无端口 |

### 10.6 一句话总结

**文件永远是真的，索引永远可以重来，外发永远要你点头，删掉永远还能捞回来。**


