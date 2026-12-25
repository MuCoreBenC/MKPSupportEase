> 2026-12-18 现行口径：唯一权威源 `presets/`，唯一正式交付面 `preset-data/production/delivery/`；
> 单一生成器一次产出交付目录 + 随包产物；旧 `presets/delivery/`、`gen-catalog`、`sync-shared-assets`
> 与 `workbench/bootstrap.json` 已退役。
> 两条独立链路：普通预设同步 `npm run preset:sync`（生成 → 数据/SHA 校验 → 普通提交推送，**不改
> `publish-tag.json` / 不建正式 Tag / 不做正式发布审计**）；正式预设发布 `npm run preset:publish`
> （默认预演，`--confirm` 走正式发布事务）。下文如仍有旧命令/旧路径描述，以本段为准。

# 预设工作流：改 TOML → 生成 → 发布

> 铁律在 `AGENTS.md`（精简、必须遵守）。这里是**怎么做**：命令、参数、数据来源、
> 发布事务的状态顺序、失败恢复与验收。两份不同步时，以 `AGENTS.md` 的约束为准。

## 0.1 版本体系：MKP 走语义版本，切片器走日期版本

- 旧 `0.0.6.x` 预设资产、旧 Tag、旧 `slicer-YYYYMMDD[.N]` 日期记录全部原样保留，不删除、不覆盖、不迁移。
- **MKP 预设**：新发布基准取当前客户端版本系列（`APP_VERSION` 的 `major.minor.patch`，现为 `0.0.20`），
  不再取 `minClientVersion`（`0.0.6` 只是结构兼容下限，不冒充发布版本）。只有 MKP 内容 SHA 变化才递增
  `0.0.20.N`，Tag 为 `preset-v0.0.20.N`；客户端版本升级会开始新系列，但同系列内未变化不产生新版本。
- **切片器配置**：版本身份始终是日期 `slicer-YYYYMMDD[.N]`，同一天多次内容变化用 `.2`、`.3` 递增。
  切片器只在自身内容 SHA 变化时生成新版本，不跟随 MKP 发布批次，也不受客户端版本升级影响；
  8 份配置按各自 `fileName` 作为独立 `asset_key`，不再按 4 个 `machine_id` 合并。
- `assetReleases` 只追加、不删旧条目；尚未投入使用的 `slicer-v0.0.20.0` 试验记录会在重建索引时清理，
  旧日期历史保留。`publish-tag.json` 保留旧 entries，MKP 新系列从 `preset-v0.0.20.0` 起递增；
  普通同步（`reconcile_asset_releases`）与正式发布共用同一规划规则。
- 客户端历史按版本号从新到旧排序：`0.0.20.x` 置顶，旧 `0.0.6.x` 其次，切片器日期版本按日期/修订号排序。
- 功能分支是正常发布分支：执行 `preset:publish` 不需要切到或合并 `main`；下一版本只依据当前分支的
  发布账本与 `catalog.json` 决定，不依赖 `origin/main`。发布提交只包含发布产物白名单（见
  `git::STAGE_ALLOWLIST`），不会夹带源码改动。
- `assetReleases[].commitSha` / `publish-tag.json.commitSha` 的语义是 **sourceCommit**：本次发布所基于的
  源码提交（发布开始时 HEAD，也就是发布提交的父提交）；发布提交自身（publishCommit）记在发布回执 /
  `publish-history.json` / git 历史里，不写进同一笔提交的目录或账本（自引用无法表示）。

## 0. 三件事，别混

```text
源文件改动        presets/*.toml（人 / AI 直接改）
生成目录变化      presets generate —— 交付产物与 catalog 重算（生成未发布）
普通同步          npm run preset:sync —— 生成 + 校验 + 普通提交推送（不推进正式 Tag）
正式发布          npm run preset:publish —— 走 presets publish，唯一推进预设批次号
                  · 参数类（MKP 预设内容变了）→ preset-v0.0.20.N +1
                  · 资源类（引导图 / 教程 / 资产 / 切片器）→ 放行，不占预设批次号（账本记资源修订）
```

改了源 TOML 而忘了生成，**不会**让程序宣称云端有新版本；生成完而没发布，
**不会**让任何客户端看到新版本。这三件事在盘上是三个不同的状态。
普通同步提交的「已生成、未发布」快照与正式发布是两个独立入口，不是同一个脚本的两个参数。

> 只是要"编三个客户端试一下"，看 [`SOP-BUILD-THREE.md`](SOP-BUILD-THREE.md)，不在这条发布链上。

## 1. 命令

| 命令 | 做什么 | 写盘 | 推进序号 / Tag | 退出码 |
|---|---|---|---|---|
| `presets check` | 跑发布闸（结构 / 引用 / 交付约束） | 否 | 否 | 0 / 2 |
| `presets generate [--all]` | 跑生成器、重算 catalog | 是 | **否** | 0 / 2 |
| `presets diff` | 盘上 vs "真生成会写成什么" | 否 | 否 | 0（有差异也 0） |
| `presets rebuild-index --check` | 预演从账本摘要 + git 历史重建发布索引真源 `release-index.jsonl`（零写入） | **否** | 否 | 0 |
| `presets rebuild-index --confirm` | 把重建候选写回 `preset-data/production/release-index.jsonl`（随后必须跑 `generate` 派生 catalog） | 是 | 否 | 0 / 1 / 2 |
| `presets credentials` | 按盘上真字节重写 manifest（与工作台按钮同一内核） | 是 | 否 | 0 / 1 |
| `presets verify` | catalog / manifest / 账本 / SHA 一致性 | 否 | 否 | 0 / 1 |
| `presets publish --dry-run` | 预演说会写成第几号 | **否** | 否 | 0 / 2 |
| `presets publish` | 正式发布事务（只经 `npm run preset:publish -- --confirm` 调用） | 是 | **是** | 0 / 1 / 2 |
| `npm run preset:sync` | 普通同步：生成 → 数据/SHA 校验 → 提交生成未发布快照 → 快进推送（预演零写入，`--confirm` 执行） | 是（确认时） | **否** | 0 / 1 |
| `npm run preset:publish` | 正式发布入口（预演零写入，`--confirm` 走正式发布事务） | 是（确认时） | **是** | 0 / 1 |
| `npm run check:artifacts` | 产物边界：开发产物有没有混进正式交付 | 否 | 否 | 0 / 1 |

- **stdout** 一行 JSON（脚本 / AI 解析），**stderr** 人话摘要。
- 退出码：`0` 成功 · `1` 执行失败或校验未通过 · `2` 闸门拦下（要人处理）。
- 所有命令的 JSON 都有 `command` / `ok` / `changed` / `summary` 四格，其余按命令追加。
- 实现：`src-tauri/src/bin/presets.rs` → `workbench::app` 里那几个自由函数。
  **与工作台同一段代码**，不是第二套。

```bash
cargo run --bin presets --features workbench -- check
cargo run --bin presets --features workbench -- generate
cargo run --bin presets --features workbench -- publish --dry-run
cargo run --bin presets --features workbench -- publish
```

## 2. 日常改动（只改参数，不发布）

```text
1. 改 presets/ 下的源 TOML（随便改，AI 也一样）
2. presets check        闸有没有红
3. presets diff         哪些产物会变
4. presets generate     需要时刷新（序号 / Tag 不动）
5. presets verify       盘上还自洽吗
```

要提交这批「已生成、未发布」的改动，走独立入口：

```bash
npm run preset:sync              # 预演零写入（计划 + 待生成差异 + 工作区状态）
npm run preset:sync -- --confirm # 生成 → 数据/SHA 校验 → 普通提交 → 快进推送当前功能分支
```

`preset:sync` 不调用 `presets publish`、不改 `publish-tag.json`、不建正式 Tag、不跑 Rust 全量测试；
提交信息是普通同步语义。要推进正式 Tag / 发布账本，另走 `npm run preset:publish -- --confirm`。

改生成器代码本身（`crates/preset/**`、`src-tauri/src/workbench/**`、`src-tauri/src/bin/presets.rs`）不在
`preset:sync` 的白名单里：把生成器改动与它重新生成的产物放进同一笔普通提交，推送时会自动触发
Rust 静态检查（fmt + clippy）与数据检查；生成器测试由 CI 的 `rust` job 跑。

第 4 步之后 `catalog.json` 的 `revision` 会变（内容变了），但
`publishSerial` / 正式 Tag **不变** —— 那正是"改了但没发"的盘上样子。

**改过预设字节（包括 AI 改 `presets/assets/**` / `presets/**/*.toml` 后生成）必须同笔做完
第 4、5 步。** 工作台里盘上字节变了、`manifest.json` 的 SHA / size 没跟上，就会显示
「发布凭据已失效」；这时点工作台的「更新发布凭据」，或跑 `presets credentials`
（两者同一段内核，只重写 `manifest.json`，不推进序号、不写 `source.json`、不提交），
再跑 `presets verify`。**不许手改 manifest 蒙混过关**，也不许把"凭据失效"当成可以带病发布。

### 2a. 正式空间下发

改过预设源后，交付数据不能只停在仓库里。交付空间只有 `production`（main 分支的
`preset-data/production/delivery/`），分支即隔离，不再有 development 快照：

```text
1. presets generate
2. presets:sync-assets
3. node scripts/check-catalog-compat.mjs        ← 交付 catalog 后向兼容
4. 把 preset-data/production/delivery/** 同笔推到 GitHub 与 Gitee 的 main 分支
5. node scripts/check-local-catalog.mjs --source preset-data/production/delivery/catalog.json
```

只有远端目录 revision 与本地一致，才叫「下发完成」；本机是否跟上，用同一条诊断脚本看
`stale` 一格。不要靠删用户数据来证明下发成功。

## 3. 发布事务的状态顺序

本节只属于**正式发布**（`npm run preset:publish -- --confirm` 调 `presets publish`）。
普通同步 `npm run preset:sync` 不进入本事务：不写发布账本、不推进序号 / Tag、不做发布审计。

```text
⓪ 草稿干净？                       脏 ⇒ 拒（零副作用）
① 发布闸（audit_with）             红 ⇒ BlockedAudit，零写入
② 读"发布前"的目录指纹（只读）
③ --dry-run 在这里分流             ← 早于任何写盘；零写入、不分配序号
④ 生成（Scope::Stale）
⑤ 分配序号 ← 唯一分配点
   账本在 ⇒ max(账本.serial, 盘上 catalog.publishSerial) + 1
   账本不在 ⇒ 1（这条线第一次发布）
⑥ 发布身份闸（publish/identity）    换线 / 不前进 ⇒ 拒
⑦ 落地：manifest → catalog → source → **账本**（四份都在 stage 之前写完）
⑧ stage 白名单（preset-data/production/delivery/ 等）★目录与账本进同一笔 commit★
⑨ commit
⑩ push（失败 ⇒ 下一次重跑走"只补 push"）
⑪ PR / MR（已有回读容忍）
```

第 ⑩ 步的 push **两个远端都要推**：GitHub 的 `origin` 与 Gitee 的 `gitee`，推同一个分支。
Gitee 凭证已登记在工作区，可以直接推；两边分叉时先 `git fetch gitee` 再合并，
**不许 force push 覆盖任一边**。推完跑 `npm run check:remotes` 只读核对；只推一边会让两个数据源看到不同代次的目录，客户端按源读到旧数据。

需要在旧目录上复现问题时，用 `chore/legacy-catalog-fixture` 分支当自定义数据源；
不要在功能分支回退预设来造旧现场。该分支只做夹具，不发布、不合并。

### 为什么要"账本与目录同一笔 commit"

一次发布写四份 JSON，它们不是一次原子提交。真正的原子性由 git 给：
四份都在 `preset-data/production/delivery/` 下，一次 stage 收进同一笔 commit。
于是"目录说 43 号、账本说 42 号"这种半截状态要么根本没提交，
要么被 `publish/identity` 拦住。

### 写盘顺序为什么是 manifest → catalog → source → 账本

`catalog.publishSerial` 是权威，账本只记"我发到几号了"。
所以恢复规则是**单向**的：盘上 catalog 更大 ⇒ 上一次写到一半断了 ⇒
下一号取 `max` 再 +1（那一号已经露出去了，绝不复用）。

## 4. 失败恢复

| 失败点 | 现场 | 重跑怎么办 |
|---|---|---|
| ③⑤ 中途写失败 | catalog 新的、账本旧的 | 正常跑：`max(账本, catalog) + 1`，回执会说上次有中断 |
| ⑥ 闸红 | 未提交，盘上脏 | 按闸的说明修；不许手改账本 |
| ⑧⑨ stage / commit 失败 | 未提交 | 生成是幂等的，重跑即可 |
| **⑩ push 失败** | **本地已有提交（含 N 号），远端没有** | 重跑 → 判据"HEAD 改过 catalog.json 且账本与盘上目录同代" ⇒ **只补一次 push**，不重新生成、不重新分配 |
| ⑪ PR 失败 | 已推送 | 回读那一份开着的 PR，不重复建 |

`presets verify` 会报"账本与目录不是同一代" —— 那就是半截发布的信号。

### 发布索引真源（`release-index.jsonl`）缺失 / 冲突 / 派生不一致

发布索引的唯一真源是 `preset-data/production/release-index.jsonl`（与 `publish-tag.json` 同层，管理台账，不进 `delivery/`）；`delivery/catalog.json` 的 `assetReleases` 是由单一派生函数生成的交付投影（客户端协议不变）。每批发布追加一行：

```json
{"schema":1,"kind":"params","tag":"preset-v0.0.20.14","publishedAt":"...","commitSha":"...","releases":[ /* AssetRelease 对象 */ ]}
```

- 只追加：已有行不删不改；git 冲突保留两侧全部行；同一组行无论物理顺序都派生出逐字节相同的 `assetReleases`（按 `publishedAt/tag/kind/commitSha/整行` canonical 排序后合并；同身份同 SHA 取最新行，同身份异 SHA 报 `E_RELEASE_INDEX_CONFLICT_001`）。
- 只有正式发布追加新行（`presets publish` / `npm run preset:publish -- --confirm`），且与 catalog/manifest/source/账本同笔提交；`generate` / `preset:sync` 只读派生，绝不写 jsonl。
- 生成 / 发布 / 校验在真源缺失/为空/解析失败/冲突/派生不一致时立即报错（`E_RELEASE_INDEX_LOST_001` / `E_PUBLISH_INDEX_LOST_002` / `E_PUBLISH_INDEX_LOST_003` / `E_RELEASE_INDEX_CONFLICT_001`），不再沿用旧 catalog 的 `assetReleases`，也不兜底。
- `presets verify` / `presets check` 与 Hook / CI 发布闸跑同一张判据表：索引文件可解析 / 索引文件无冲突 / 索引派生一致 / 索引批次 Tag 已入账 / 索引文件相对基线不收缩 / 索引覆盖已发布快照 / 索引与历史无 SHA 冲突 / 索引相对基线不收缩 / 账本相对基线不自减 / 索引改动须经发布或合法恢复。

恢复步骤（唯一合法路径，禁手贴 JSON / 禁删行）：

```bash
npm run presets -- rebuild-index --check     # 只读预演：报来源摘要/提交、jsonl 行数与派生条数、missingDigests、historyOnly
npm run presets -- rebuild-index --confirm   # 只写回 release-index.jsonl（不改 catalog/账本、不盖 publishedAt）
npm run presets -- generate                  # 从 jsonl 派生 catalog 并重算 revision/随包 catalog（diff 应为 0 份）
npm run presets -- verify --allow-unpublished
node scripts/check-preset-release.mjs --base HEAD
```

说明：

- 重建首选源是账本摘要定位到的已发布目录快照（从 git 历史的 `catalog.json` 取 `assetReleases`）；历史 catalog 快照不可用时回退 `release-index.jsonl` 的 git 历史行并集（输出 `source: "jsonl-history"`）。历史并集里比最新已发布快照多出的旧残影列在 `historyOnly`，不自动并入。
- 历史中同一身份出现不同 SHA 直接报 `E_RELEASE_INDEX_CONFLICT_001`，不猜不覆盖。
- 浅克隆历史不完整会直接报错（先 `git fetch --unshallow`）。
- `generate --reconcile-index` 与 `reconcile_asset_releases` 只做只读校验（真源存在且与 catalog 派生一致），不再写入索引条目。
- 客户端协议不变：客户端仍读取 `catalog.json` 的派生 `assetReleases`，无需发版/升级窗口。


## 5. 判定口径（客户端侧）

```text
catalogId     发布线身份（本程序自己的线 `support-ease`；GitHub / Gitee 镜像因为
              同一笔提交而天然同 ID。**与切片器厂商的官方目录无关** —— 这套预设是
              第三方整理分发的，别把它写成 official）
publishSerial 单调序号（只增不减；回滚也 +1）。**从 1 开始**是计数器，不是版本号
文件 SHA-256  这一份内容
```

| 情形 | 结论 | 给更新按钮 |
|---|---|---|
| 同线、**同分支**、同号、同字节 | `current` | 否 |
| 同线、同分支、云端号更大、字节变了 | `outdated` | **是（唯一一档）** |
| 同线、同分支、云端号更大、字节没变 | `unchanged` | 否 |
| 同线、同分支、云端号更小 | `newer`（云端较旧） | 否 |
| 同线、**分支不同** | `elsewhere` | 否 |
| 不同线 | `elsewhere` | 否 |
| 来源记录缺发布线 / 老目录没身份 / 来源不在目录 | `unverified` | 否 |
| 同线、同号、字节却变了 | `inconsistent`（报异常） | 否 |

**能比的是「同一条发布线 + 同一条 ref」**，两者缺一不可：

- `catalogId` 跨镜像共享（GitHub ↔ Gitee 是同一笔提交的两个远端）⇒ 换镜像**不算换线**；
- 但同一个仓库的 `main` 与 `feat/x` 各数各的号（各自的发布账本）⇒ 换分支**不比较**，
  否则拿 43 和 42 比大小是假问题；
- 判的是 **ref**，不是整串 `平台#仓库@ref`；`source-ledger` 里没记地址（文件搬到
  另一台机器）时退回只按发布线判 —— "不知道"不等于"不同"，不据此下结论。

`publishedAt` 与来源文件头的 `# release_time` 只做展示（后者只出现在历史来源记录里，现役产物头已不写这一行；`preset_recipes.toml` 于 2026-11-12 整链退役）。唯一实现：`runtime::local::based_on`。

## 6. 基线规则（下载 ≠ 接受版本）

来源记录是文件头注释块里那 5 行（缺谁不写谁）：

```text
# based_on:              我从哪一份拷的（发布根相对路径）
# history[].at: 来源文件头的 release_time（历史配方的写作日期，只做展示）
# history[].sha256:       来源那一刻的全文摘要
# based_on_catalog:      来源属于哪条发布线
# based_on_serial:       来源是那条线的第几号
```

后两行**两端实现都要认识**（客户端 `runtime::lineage`、内核 `preset::lineage`）：
剥旧来源记录的判据是同一份键表，漏认 ⇒ 副本再拷副本时旧的不会被剥掉、解析先命中旧行，
来源记录就成了骗人的（两端由 `workbench::lineage_parity` 钉住）。

| 动作 | 来源记录 |
|---|---|
| 云端「下载」 | 写 `based_on` + `sha256` + 目录当刻的 `catalogId` / `serial`；**不代表已接受** |
| 逐参数「更新」全部处理完 | **唯一**把来源记录推到当前版的动作用；序号前进 |
| 部分更新（还有没表态的项） | 来源记录原样保留，序号**不前进**（仍显示有新版） |
| 编辑保存 | 保留来源记录，序号不动 |
| 撞名导入 / 另存 | 新文件按"下载"规则建来源记录，旧文件一个字节不动 |
| 老来源记录（无发布线） | 不写、不猜 ⇒ `unverified` |

## 7. 产物边界（开发时别把生成物带进正式交付）

三层生成物都在 git 里（客户端要按 URL 直接取），所以 `.gitignore` 挡不住它们：

```text
presets/…（源）
  → crates/preset/assets/presets/*.toml、src-tauri/src/runtime/catalog.generated.json
      （include_str! 编进客户端：随包预设解析的就是它）
  → preset-data/production/delivery/**（catalog / manifest / 9 份产物；客户端 Bootstrap 读它）
```

`npm run check:artifacts` 执行三条判据，**pre-push 与 CI 各一次**（`--no-verify` 绕不过远端）：

| 判据 | 红了说明 |
|---|---|
| R1 交付目录变了、`publish-serial.json` 没变 | 这批产物**不是发布产生的**（正式发布必写账本） |
| R2 内核产物变了、`presets/` 源没变 | 产物无源，几乎必然是测试时重生成留下的 |
| R3 本该被忽略的路径进了变更 | `dist/`、沙箱、临时脚本被 `git add -f` 强加了 |

**它抓不到**"源改了但忘了还原"—— 那是 diff 里一处正常改动，机器分不出有意还是遗忘。
那件事要靠人看，或者用 `presets diff` 把改动摆出来。

逃生口 `ALLOW_PRESET_ARTIFACTS=1`（只放掉这一道，会写进 CI 日志）。
本地只跑某个范围：`npm run check:artifacts -- --base origin/main` 或 `-- --staged`。

### 老发布链已删除（2026-10-28）

`scripts/publish-presets.mjs` 与 `npm run publish:presets` **都已删除**（git 历史里还在）。
它是**第二个生成出口**，而且不写发布账本 —— 两个理由都是硬伤：

- 它**不生成**，只提交 `preset-data/production/delivery/` 的现存字节（测试残留会被原样发出去）；
- 它**不写发布账本**，发出去的目录没有 `catalogId` / `publishSerial`，客户端会判
  `unverified` —— 谁都不提示更新。

正式发布只有一条路：`npm run presets -- publish`（分配序号、校验、提交、推送、开 PR
一次做完，且目录与账本进同一笔提交）。

## 8. 验收

```bash
cargo fmt --all --check
cargo clippy --all-targets --features workbench -- -D warnings
cargo test --lib
cargo test --features workbench --lib
npm run build && npm run check:i18n && npm run lint && npx tsc -b --force
npm run check:artifacts          # 产物边界（CI 同一条）
```

故障注入判据在 `src-tauri/src/workbench/app/fault_tests.rs`（F1–F8），
判定矩阵在 `src-tauri/src/runtime/local.rs` 的 `based_on` 测试组。

### 客户端存储（2026-10-29 改判）—— 手工核对五项

改到 `runtime::{content,delivery_index,migrate,recovery}` 或 `ipc::{catalog,local,recovery}` 时，
除上面那组命令外还要在真机上核这几条（自动判据在各自模块的 `tests` 里，这里说的是**盘面**）：

1. **一份内容一份**：同一份云端原文下载两次、或两个 path 内容相同 ⇒ `content/` 只多一个
   `<sha>.toml`，**不产生** `delivery/<path>` 文件。
2. **换代不丢旧版**：`check_remote_update` → `apply_remote_update` 之后，旧 `sha` 仍在
   `content/` 里（被索引 / 来源记录 / 回收 / 待处理更新之一引用），三方更新仍读得出来。
3. **断网点下载**：明确报"取不到当前云端文件"，`run/delivery-index.json` 不出现这一条 ——
   不许出现"已下载"，也不许静默复用旧内容。
4. **删除进回收站**：`recovery/<id>/` 里有文件 + 原文镜像 + 来源账；设置页「最近删除」看得到、
   恢复得回来，恢复后**不是**使用中。
5. **清理按引用**：`content/` 里被当前索引 / 用户来源记录 `history[].sha256` / 回收记录 /
   `appState.paramDecisions` 水位引用的 sha 一个都不许少；只清"没人引用且超 30 天或 20 份"的。

盘上旧的 `delivery/**` + `baseline/<sha>.toml` 由 `run/storage-v2.json` 那次迁移搬进
`content/`：**全部写成功才删旧目录**，失败保留原状、下次启动重试。
