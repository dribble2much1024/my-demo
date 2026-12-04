# R-002 隐藏子库管理文件 + 修复 manifest fid

> 状态：待确认
> 提出日期：2026-12-03
> 关联任务：T-002（桌面端隐藏）、线 A 自查（fid 修复）

## 1. 背景

两件事合并处理：

**（1）子库管理文件不该出现在目录树里。** 每个子库根下都有 `index.md`（目录）、`log.md`（变更日志）、`SCHEMA.md`（格式规范）。这些是给维护者和 AI 看的管理文件，不是用户要读的笔记。`wiki-tech/log.md` 已有 36KB、`index.md` 15KB，混在树里既碍眼又干扰。

**（2）pull 用的 fid 会过期，下载必然失败。** R-001 清理时用 manifest 里的 fid 调 `move`，报「文件不存在」。实测后确认根因不是「manifest 脏了」，而是**夸克 fid 本身是临时签名**：

同一个目录连查两次，5 个文件的 fid 前缀全部不同、后缀完全相同：

```
第1次  ~1MRO-jP7T4ysEclCu5Uo2gSI2MhOgnEp6WDMEwQB9XVRqBcYMEg2VcC2o9i8BhqIKLzEV6igZqO4tHZutdwcxXg|8Grb4qmUWYY
第2次  ~1a9UnuyyKal0oqxxKOoMPfiIKayCLItsU_t9XUsOveBAPCI3jAt1-GS-FKYG4lhXIsCcVqiTMixaikCaoVDyHpM|8Grb4qmUWYY
```

结构是 `~<临时签名>|<稳定文件ID>`。前半段每次请求重新生成，过期即失效。

这解释了 `move` 那三个文件为什么 2 个失败 1 个成功——成功那个的签名还没过期。也解释了抽样 `wiki-finance/concepts` 的 5 个文件、manifest 与网盘**0 个一致**。

**影响**：`kb.py pull` 直接用 `m["files"][rel]["fid"]` 调 `download`，签名过期就全失败。`push` 的 `ensure_remote_dir` 也直接信任 `m["dirs"]` 缓存的 fid，上传新文件到已有目录时会失败。这两个缺陷目前被「本地文件都在、很少 pull / push 新文件」掩盖着。

**修复方向**：不用 manifest 里的 fid 做远端操作，改为用时从根逐层 `browse` 重建当前索引。

## 2. 验收标准

### 隐藏部分

- [ ] 目录树中不显示任何库根下的 `index.md`、`log.md`、`SCHEMA.md`
- [ ] 搜索不返回这三个文件
- [ ] 子目录里的同名文件**不受影响**（如 `notes/index.md` 若存在则正常显示）
- [ ] 隐藏后树内 markdown 节点为 **149** 个（163 总数 − 14 个库根管理文件），其余全部可见
- [ ] Web 版与桌面端表现一致
- [ ] 文件本身不删除、不移动，只是不展示

### fid 部分

- [ ] `kb.py refresh` 重建后，`dirs` 里每个 fid 都带完整 `|` 后缀
- [ ] 随机抽 3 个 `files` 条目，用 manifest 里的 fid 调 `download` 能成功
- [ ] 抽查结果与 `browse` 返回的真实 fid 一致

## 3. 落点判定

**双端 + 线 A**

- 隐藏部分：两条线都渲染同一批目录，必须同批改，否则同一个库在 Web 版和桌面端显示不一致
- fid 部分：只涉及 `kb.py`（线 A），与桌面端无关

## 4. 实现约束

**隐藏规则要写成共享常量**，两边用同一组文件名，不能各自硬编码：

```
隐藏文件名（仅库根第一层）：index.md, log.md, SCHEMA.md
```

理由：这是「共享约定」，两边不一致会让用户困惑。规则集中在一个地方，将来加文件只改一处。

**只匹配库根第一层**，不做全路径匹配。因为 `notes/index.md` 这类可能是正常笔记，全路径隐藏会误伤。

## 5. 边界

- **不隐藏** `assets/`、`raw/`、空目录（本次用户未选）
- **不删除**任何文件，纯展示层过滤
- **不改** 文件内容
- 不引入新依赖

## 6. 已知遗留（不在本次范围）

`wiki/users`、`vaults`、`requests`、`tech` 四个空目录在 R-001 删除后**又被重建**了，原因是夸克网盘客户端在同步远端目录结构。文件没回来，只有空壳。

因为本次不隐藏空目录，这四个空目录仍会显示在树里。两个处理办法：

1. 在夸克 App 里删掉远端这四个目录（治本）
2. 后续单独加「隐藏空目录」规则（治标，且能顺带解决其他空壳问题）

建议做法 1，因为治本。

---

## 7. 执行结果（2026-12-03 17:20）

### 隐藏部分：双端已完成

**桌面端**（Claude Code 执行，报告见 `docs/tasks/T-002-hide-meta-files.result.md`）

- `vault.rs`：`HIDDEN_ROOT_FILES` 常量 + `is_hidden()` + `walk()` 过滤 + 4 个单元测试
- `searchmod.rs`：引用同一函数，搜索同样过滤
- `cargo check` 12.75s 通过，`cargo test --lib` 4 passed

**Web 版**（我直接改）

- `server.js`：新增 `HIDDEN_ROOT_FILES` Set + `isHidden(rel)`，`walk()` 与 `search()` 内部 `walkDir()` 各加一处过滤
- 语法检查通过，逻辑单测 8/8 通过（含 `wiki-tech/notes/index.md` 不命中、`index.md` 裸文件名不命中）
- 已同步到运行副本 `~/.workbuddy-ai/skills/quark-wiki/scripts/server.js`

**口径修正**：隐藏后树内 markdown 为 **149**（163 − 14 个库根管理文件），不是 163。原验收标准写错了，已更正。

### fid 部分：已修复

新增 `build_remote_index(cli, cfg)`：从 `remote_root_fid` 开始逐层 `browse`，重建当前有效的 `dirs` / `files` 映射。

- `cmd_pull`：先算需要下载的，**非空时**才重建索引，用当前 fid 下载；下载完把索引写回 manifest
- `cmd_push`：先扫本地算 todo，**非空时**才重建索引，`ensure_remote_dir` 用的就是当前有效 fid

两处都做了「没有待办就不付 browse 成本」的短路，避免日常空跑时多花 30 秒。

**实测**：`build_remote_index` 耗时 **32.7s**，返回 42 个目录、207 个文件，**207/207 文件 fid 含 `|`、42/42 目录 fid 有效**。

`kb.py` 736 → 805 行，`py_compile` 通过，已同步运行副本。

### 遗留

1. **Web 版未做集成验证**。逻辑单测通过，但界面实测需要起服务，此前用户要求不要重启，故留待下次。
2. **网盘文件数 207 > manifest 191，多 16 个**。可能是历史重复副本（`xxx(1).md`）或 manifest 缺项。`build_remote_index` 现在能拿到全量真实清单，可用 `kb.py dupes` 或比对确认。
3. **空目录不隐藏**（用户决定）。`wiki/users`、`vaults`、`requests`、`tech` 四个空壳目录仍会显示在树里，因为夸克网盘客户端在同步远端目录结构，只删本地会被重建。**用户选择去夸克 App 删远端目录根治，不新增空目录过滤规则。**
