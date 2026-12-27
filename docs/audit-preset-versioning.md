# 预设版本管理体系 · 现状只读取证审计

> 性质：**只读取证报告 + 决策落地记录**。对应 Spec §18「必须在实施前完成的架构审计」十项。
> 日期：2026-12-10。审计取证期间未修改任何代码、未触发任何发布。
> 结论口径：每项归入四类之一 —— **可复用 / 需调整 / 需新增 / 需决策**。
> 本报告的用途是冻结数据模型前的取证基线；具体技术方案见 `docs/preset-versioning-spec.md`。
> **2026-12-10 修订**：作者已就五个原待决项定案，并追加套餐解析规则。取证事实不变；本文 §"待决问题的最终处理"记录定案结果。Tag 命名统一为 `preset-v*`（软件仍为 `v*`）；出厂预设文件要求**取消**。

---

## 结论总览

| # | Spec §18 审计项 | 结论 | 一句话 |
|---|---|---|---|
| 1 | Catalog / Manifest / SourceManifest 字段与职责 | 可复用 + 需调整 | `Catalog` 已是唯一扩展点，缺发布身份/兼容声明五格 |
| 2 | `publishSerial` 写入位置 | 可复用 + 需调整 | 生产分配点与写入点各一处，口径需从"主分支+1"改为按系列派生 |
| 3 | `generate` / `publish` / `bump-serial` 行为 | 可复用 + 需新增 | 三者职责清晰；预设 publish 链不建 Tag |
| 4 | 同序号不同内容的处理 | 需调整（决策已定） | 只有客户端判 `Inconsistent`；发布侧视为"待发布中间态"；**保留渠道隔离**，正式/开发分开判 |
| 5 | `clientVersionRange` / `minClientVersion` / `structureSignature` | 需调整 + 需新增（决策已定） | `clientVersionRange` 全仓 0 命中；**扩展现有结构规则体系为单一真值**，不新建平行表 |
| 6 | MKP TOML / BBS JSON 解析 | 可复用 + 需调整 | `deny_unknown_fields` 已是"未知字段拒绝"的现成机制，未接进状态机 |
| 7 | 下载 / SHA / 来源记录事务边界 | 需调整 + 需新增 | 单文件原子写齐全，缺跨文件事务与崩溃恢复 |
| 8 | GitHub Tag 创建 / 验证 / 保护能力 | 可复用 + 需新增 | 软件 `v*` tag 链成熟；预设 `preset-v*` 命名空间与保护规则需单独设计 |
| 9 | Catalog 获取对历史 Tag 的兼容 | **需新增（最大缺口）** | 运行时只读当前目录，无 tag 列表 / 映射 / 历史回放 |
| 10 | 出厂预设与远端预设身份关系 | 需求已取消 | 作者定案：安装包不含预设文件，首启只取 Catalog、预设从云端下载 |

**三个锁定决策的核对结果**：①兼容性"结构版本+能力为最终判据、客户端版本范围仅筛选"目前**无现成实现**（只有单值 `minClientVersion` 做快速筛选）→ 扩展现有结构规则体系；②"Tag 存内容、Catalog 存可用性与最新"的**Catalog 侧一半已具备**，Tag 侧完全缺失 → 以 `preset-v*` Tag 为正式身份补齐；③**出厂预设兜底要求已取消** —— 安装包不含预设文件，首启只取 Catalog，预设一律从云端下载。

---

## 项 1 · Catalog / Manifest / SourceManifest 字段与职责

**分类：可复用 + 需调整**

### 取证

- `src-tauri/src/runtime/catalog.rs:59-150` — `struct Catalog` 真实字段：`catalog_schema`(:60)、`revision`(:62)、`published_at`(:67)、`brands`(:70)、`machines`(:73)、`assets`(:78)、`groups`(:83)、`asset_lqip`(:89)、`bundles`(:92)、`registry`(:95)、`plates`(:99)、`files`(:102)、`generated_at_by_file`(:107)、`structure_signature`(:117)、`min_client_version`(:122)、`catalog_id`(:137)、`publish_serial`(:149)。
- `src-tauri/src/runtime/catalog.rs:334-347` — `struct CatalogFile`：`kind / file_name / path / machine_id / version_id / sha256 / size`。
- `src-tauri/src/runtime/catalog.rs:900-933` — `revision_of` 的输入**只有 10 项**：`brands / machines / assets / groups / asset_lqip / bundles / registry / plates / files / generated_at_by_file`，取 SHA256 前 16 位。
- `src-tauri/src/runtime/catalog.rs:113-115, :135, :147, :39` — `structure_signature`、`publish_serial`、`catalog_id`、`published_at` **明确不进 `revision_of`**；`:1637-1641` 测试钉死这一口径。
- `src-tauri/src/workbench/app/delivery.rs:2120-2135` — 发布定稿 `publish_into`：内容字段由 `build_from_presets_lenient` 填，发布侧盖 `catalog_id / publish_serial / published_at`；`:2147-2149` `apply_min_client` 填最低客户端。
- `src-tauri/src/bin/gen-catalog.rs:39-58` — `generate` 侧不分配发布身份，沿用盘上已有值。
- `presets/delivery/manifest.json:2-15` / `delivery.rs:2151-2158` — manifest v3：`manifestVersion / channel / updated / minimumClient / version / assets[]`，**仅工作台用**。
- `src-tauri/src/runtime/resolver.rs:64-83` / `presets/delivery/source.json:2-8` — `SourceManifest`：`catalog / manifest / release / releasePreview / content / files_root`（`files_root` 只认 `.` / `..`），**客户端寻址必需**。
- `src-tauri/src/workbench/app/publish_book.rs:92-126` — 发布账本 `Book`：`serial_schema / catalog_id / serial / revision / catalog_hash / commit_sha`；`catalog_hash` 是 catalog.json 全文 SHA（回答"账本说的那版是不是盘上这份"）。
- `docs/kb/00-INDEX.md:30` — 职责分工：catalog 客户端必需、source 客户端寻址必需、manifest 仅工作台、publish-serial 仅工作台。

### 结论

`Catalog` + `source.json` + `publish_book` 三层已覆盖 Spec §4「发布索引」的大部分职责，**应在这上面扩展，不另建平行索引**。缺的是：`presetReleaseId / tag / commitSha / compatibility / status / channel` 六格语义位。新增字段须遵守 `#[serde(default)]` 老目录可读，并明确是否进 `revision_of`（建议不进，与 `publish_serial` 同类）。

---

## 项 2 · `publishSerial` 写入位置

**分类：可复用 + 需调整**

### 取证

- `src-tauri/src/workbench/app/publish_tx.rs:748-769` — **唯一分配点**：基准是远端 main 的号 +1（`main_serial`），读不到才降级 `max(本机账本, 盘上 catalog)+1`，都没有则 1。注释自称"唯一分配点"。
- `src-tauri/src/workbench/app/delivery.rs:2002` — **唯一生产写入点**：`publish_book::save(delivery_root, &ledger)`；`:1993-2001` 组装 `Book`。
- `src-tauri/src/workbench/app/publish_book.rs:227-233` — `save()` 原子写 `publish-serial.json` 的唯一实现。
- `delivery.rs:2134, :861` — catalog 的 `publishSerial` 有两处赋值（`publish_into` 与 `catalog_from_artifacts`），都只写入传来的 `identity.serial`，**不分配**。
- `publish_tx.rs:665-688, :293` — `--dry-run` 在写盘前分流到 `plan_only`，**零写入、不分配号**。
- `scripts/preset-test-server/server.mjs:148-153` — 测试服务只在 HTTP **响应**里 +1，`publishedAt` 不动，盘上字节不变。
- 读点：`runtime/local.rs:506,523`、`workbench/app/mod.rs:243,271,281`、`build.rs:167-170`、`bin/presets.rs:284,300,364`。前端 TS 为展示用途。

### 结论

单一写入点是可复用的重要资产 —— 把"按主分支 +1"改成"按 `presetReleaseId` 系列派生"，改动面可控。**需调整**：`publish_book.rs` 的 `Book` 要能表达"某客户端系列下的预设发布序号"，而不是全局单调号。

---

## 项 3 · `generate` / `publish` / `bump-serial` 行为

**分类：可复用 + 需新增**

### 取证

- `src-tauri/src/bin/presets.rs:84-99, :75-80` — 分派 `generate / publish / check / verify / diff`，解析 `--dry-run / --republish / --confirm`。
- `presets.rs:271-305` — `cmd_generate`：生成交付产物、只**读**序号，摘要明确"序号未推进"。
- `presets.rs:562-588` + `publish_tx.rs:488-494` — `publish` 流程：audit 红则零写入 → generate → publish_into → finalize_consistency。
- `publish_tx.rs:694-735` — 内容无变化走 `NoChange`：零写入、不推进序号（`--republish` 是逃生口）。
- `publish_tx.rs:867-966` — 本地 git：stage 白名单 → commit → push → 可选建 PR。
- `src-tauri/src/workbench/app/git.rs:660-676, :567-570` — `tag / tag_at` 存在，但注释明确是"发布软件版本那一半"；**`publish_tx` 全文无 `tag()` 调用，预设 publish 不建 Tag**。
- `server.mjs:29-36, :83-84, :148-156` — `bump-serial` 只改响应中的 `catalog.publishSerial`，`publishedAt` 不拨；工作台启动按钮默认带该开关。

### 结论

三者行为边界清晰，可直接复用。**需新增**：预设正式发布事务里的"建不可变 Tag + 校验 Tag 内容"环节；开发源的 `--channel development` 声明（现有 `bump-serial` 是临时规避，不承载 Spec §5 的通道语义）。

---

## 项 4 · 同序号不同内容的处理

**分类：需调整（关键冲突，决策已定：保留渠道隔离）**

### 取证

- `src-tauri/src/runtime/local.rs:523-535` — **唯一**产生 `BasedOn::Inconsistent` 的判定：`cloud_serial == source_serial && !same_content`。`:177,191,2362` 仅为枚举/映射/测试。判定逻辑全仓仅此一处。
- `src-tauri/src/runtime/local.rs:195-201` — `allows_update()` 只放 `Outdated`，`Inconsistent` 不给按钮（防止用户在不明状态下覆盖文件）。
- `src-tauri/src/workbench/app/publish_book.rs:169-172` — `matches_catalog` 只比 `catalog_hash == sha256(catalog.json)`，**不判同号异构**。
- `publish_book.rs:237-259` — `inspect` 只输出 `NoBook / InSync / Stale`，按 hash 判，不按序号+内容。
- `workbench/app/audit.rs:401-412` — `identity_plan`：`Stale` 且盘上号==账本号 ⇒ `pending_publish`（"生成过还没发布，发一次就同一代"），**不是 Inconsistent**。
- `audit.rs:474-507` — 发布闸 `assert_release_identity` 只查发布线一致与 `next_serial > book.serial`，无内容校验。
- `workbench/app/mod.rs:268-299` — `verify_delivery` 对"同号 hash 不同"给**提示性 problem**，非异常码。

### 结论

**这是截图那次"云端数据异常"的根源，也是 Spec 与现状的核心冲突**：同一个"同号异构"事实，客户端判"数据坏了"，发布侧判"待发布的正常中间态"。**定案：保留渠道隔离** —— 正式源同号异构判 `Inconsistent`（数据异常、不给更新），开发源同修订换新内容判正常 `Outdated`。现状没有通道概念，实施时需在 `Catalog` 引入 `source_channel`，并让 `based_on` 按通道分叉（先改 `docs/PRESET-UPDATE-SPEC.md` 状态表）。

---

## 项 5 · `clientVersionRange` / `minClientVersion` / `structureSignature`

**分类：需调整 + 需新增（决策已定：扩展现有结构规则体系）**

### 取证

- **全仓检索 `clientVersionRange` / `client_version_range`：0 命中**。不存在版本区间字段，也未找到等价结构。实际只有**单值最低版本**。
- `runtime/catalog.rs:118-122` — `min_client_version: Option<String>`，`#[serde(default)]`。
- `runtime/catalog.rs:108-117` — `structure_signature: String`，`#[serde(default)]`。
- `runtime/structure.rs:344-350` — 规则表项只有 `signature / minClient / note`。
- `presets/structure-signatures.toml:20-36, :38-52` — **当前登记 2 代**：`cb1080919d39b2bd → 0.0.1`、`2242174c52e8a9b6 → 0.0.6`。
- `runtime/structure.rs:95` — `SUPPORTED_SIGNATURES = ["cb1080919d39b2bd", "2242174c52e8a9b6"]`。
- `runtime/structure.rs:469-471` — `can_read(signature, min_client)`：签名命中**或** `APP_VERSION >= min_client` 时可读。
- `runtime/update.rs:55-58, :27-34` — `min_client_version` 只进独立的 `readable` 结论，**不进 `up_to_date`**；"谁新"只用 `revision / catalog_id / publish_serial`（`:69-84`）。
- `catalog.rs:900-932` — 这两格都**不进 `revision_of`**。
- `workbench/app/audit.rs:1123-1160` — `presets check` 有结构闸（规则缺失或签名不支持则失败）；`presets verify`（`mod.rs:231-301`）与 `generate` 无此检查。

### 结论

Spec 设想的 `clientVersionRange` 在本仓**从未存在**，无需兼容包袱。现有的"结构签名 → 最低客户端"是**快速筛选**的现成实现，与锁定决策①兼容，但**不是** Spec 要的"结构版本 + 能力声明"最终判据。**定案：扩展现有结构规则体系（`structure-signatures.toml`）为 schema/capability 单一真值表，不新建独立能力清单**——避免出现两套真值。

---

## 项 6 · MKP TOML / BBS JSON 解析

**分类：可复用 + 需调整**

### 取证

- `crates/preset/src/read.rs:21-45` — 先剥离 `[mkp_source]` 再 `toml::from_str::<TomlConfig>`，`\r\n` 归一后重试。
- `crates/preset/src/model.rs:1-5` — **`deny_unknown_fields`**：出现模型没有的键即解析失败。
- `crates/preset/src/read.rs:66-86` — 未知字段错误改写成"这份预设比本程序新（多了 key）"，错误码仍 `E_TOML_PARSE_001`。
- `crates/preset/src/model.rs:532-537` — `TomlConfig` 只有 `[toolhead]` / `[wiping]`；各配置结构带 `serde(default)`（字段缺失走默认）。
- `crates/preset/src/read.rs:47-50` — 缺 `# machine:` 报硬错误 `E_CFG_PARSE_001`。
- `src-tauri/src/ipc/bbs.rs:250-298` — BBS JSON 用 `serde_json::Value` 取键，**未取到的键忽略**；坏 JSON 填 `broken`，不丢项。
- `src/app/bbs/useBbsData.ts:111` — BBS 单份正文原文透传，`JSON.parse` 在前端，Rust 侧不校验。
- `runtime/structure.rs:132-155, :171-230` — 结构签名算法：epoch + 必填字段路径的 JSON 形态，取 SHA256 前 16 位；只收"删掉后无法解析"的必填字段。
- `catalog.rs:57-59, :66-107` — `Catalog` **没有** `deny_unknown_fields`，大量字段带 `serde(default)`，旧目录可读。

### 结论

`deny_unknown_fields` + `serde(default)` 天然实现了 Spec §6 要的"必要字段变化拒绝、可选字段默认"。**需调整**：把 `E_TOML_PARSE_001` 的"这份预设比本程序新"接进 Spec §7.5 的六档结果（`UnsupportedSchema / MissingCapability`），并进入两个状态出口；现在它只是一个解析错误，没有兼容语义。

---

## 项 7 · 下载 / SHA / 来源记录事务边界

**分类：需调整 + 需新增**

### 取证

- `src-tauri/src/ipc/catalog.rs:704-921` — `fetch_cloud_preset` 主流程：`:711-717` 防并发、`:748` 取字节、`:765-788` 固定源/身份快照、`:799-835` 保存副本并记来源、`:916-919` **不改当前使用状态**。
- `runtime/delivery.rs:262-286` — 顺序：`fetch` 到内存 → SHA 校验 → 大小校验，任一失败不落盘。
- `delivery.rs:296-316` — 字节有变化时旧份先原子写入 `archive/<path>`；`:318-328` 先 `content::ensure` 入库再 `delivery_index::record_file` 写索引。
- `runtime/content.rs:79-95` — 内容仓库 `content/<sha256>.toml` 幂等落盘，`atomic_write`。
- `runtime/download.rs:20-24` — 明确"**不假装原子**"：字节落盘 → 写文件尾 `[mkp_source]` → 记运行索引，无法一起原子提交。
- `runtime/provenance.rs:3-18` — `[mkp_source]` 写在用户预设文件**尾部**，随文件走；`run/provenance.json` 只作程序侧索引。
- `ipc/catalog.rs:826-834, :860-868, :881-889` — `record_download` 失败转 `indexed=false`，**不使下载整体失败**。
- `ipc/catalog.rs:1507-1529` — 换代顺序：读旧索引 → `content::ensure_referenced` 先入库（失败停在旧目录）→ `release_bytes` 换目录 → `delivery_index::sync` → `content::gc`；后两步失败只告警。
- `src-tauri/src/fsx/atomic.rs:58-120` — 全仓唯一写盘出口：同目录临时文件 → 写 → `sync_all` → `persist` → fsync 父目录。
- `runtime/recovery.rs:1-19` — `recovery/` 是用户删除的回收站，**不是下载事务恢复日志**。

### 结论

单文件原子写、SHA 前置校验、换代三段顺序都是可复用资产。**需新增**：Spec §10 的六阶段状态机里"目标复核""崩溃恢复日志""跨文件一致提交"三件 —— 现有证据明确显示没有覆盖"字节 + 文件尾来源 + 运行索引 + 事件账"的单一事务。

---

## 项 8 · GitHub Tag 创建 / 验证 / 保护能力

**分类：可复用 + 需新增**

### 取证

- `workbench/app/platform/github.rs:214-243` — `create_release`：`POST /repos/{o}/{r}/releases`，body 带 `tag_name / draft / prerelease / target_commitish`；失败按 tag 回读做幂等。
- `github.rs:307-319, :351-387, :389-440` — `find_release`（含草稿）、`update_release / delete_release`、`upload_asset`（先清同名）。
- `workbench/app/git.rs:660-677` — `tag` / `tag_at`（annotated）；`:711-733` `push_tag`；`:443-489` `remote_tag_commit` 用 `ls-remote` 验证远端 tag 并剥皮到提交。
- `release/seal.rs:62-88` — 正式 tag 指向冻结源码 `source_commit`，同名 tag 指向不同提交则拒绝。
- `scripts/hooks/pre-push:65-101` — tag 闸：带 `MKP_RELEASE_TX=1`、名字等于 `v<version>`、annotated、指向 main 上的提交。
- `scripts/setup-ruleset.mjs:24-25, :112-122` — 远端 ruleset `tags-v-no-delete`，**只保护 `refs/tags/v*` 的删除**。
- `release/mod.rs:192-202`、`bin/ship.rs:88-89, :129-132`、`bin/presets.rs:126-127` — 真发布必须 `--confirm`，dry-run 零副作用。

### 结论

软件发布线的 tag/封版/资产/授权构件成熟，**可直接复用其原语**。缺三件：①`preset-v*`（MKP）与 `slicer-v*`（切片器）独立命名空间；②预设 tag 的远端保护规则（现行 ruleset 只保护 `v*`）；③预设 publish 链里建 tag 的步骤。注意 `pre-push` 闸⑤要求 tag 名等于 `v<package.json version>`，为 `preset-v*` 设计通道时需单独设闸，避免与其冲突（待决③已定案：单独设计预设 Tag 规则）。

---

## 项 9 · Catalog 获取对历史 Tag 的兼容

**分类：需新增（最大缺口）**

### 取证

- `src-tauri/src/runtime/mod.rs:154-174` — 运行时只读释放到数据根的 `catalog.json`，`catalog_for_ui` 用 `EMBEDDED_CATALOG` 补 bundled 资产，**不写盘**。
- `src-tauri/src/runtime/resolver.rs:251-254` — catalog 地址由 `source.json` 的相对引用拼出（`join(delivery, manifest.catalog)`），**不拼 tag/revision**。
- `workbench/bootstrap.json:2-3` — 默认入口固定在 GitHub / Gitee 的 **`main`** 分支 raw 地址。
- `workbench/app/delivery.rs:155, :204-208, :247-251` — 规范化仓库地址时补 `DEFAULT_REF = "main"`；显式 blob/raw 地址会保留人给的 ref（`serial_strip.rs:273-281` 用 `feat-x` 验证）。
- `src-tauri/src/ipc/catalog.rs:1442-1443, :1487-1489` — 检查/应用更新从当前 source 解析 `catalog_url()`，没有 tag 选择。
- `src-tauri/src/ipc/preset_baseline.rs:51` / `src/api/contract.ts:3040` — 明确"历史版本没法按摘要重下"。
- `runtime/versions.rs:8-10, :56-78` — 版本链是本机 `archive/catalogs/*.json`，换代时追加旧目录；`release.rs:142-169` 写链。这是**本机换代记忆，不是远端目录回放**。

### 结论

**完全不具备** Spec §3/§9 要求的"按 Tag 取历史目录/自动发现最新兼容版本"能力：没有 tag 列表、tag→目录映射、历史目录下载、revocation 状态。这是五个阶段里工作量最大的新增项。可复用的只有"自定义源保留显式 ref"这一现成行为 —— 它可作为"按固定 tag 取某一份目录"的过渡实现，但不能替代发布索引。

---

## 项 10 · 出厂预设与远端预设身份关系

**分类：需求已取消（作者定案：安装包不含预设文件）**

### 取证

- `crates/preset/build.rs:27-60` / `src/lib.rs:82-87` — 构建期扫 `crates/preset/assets/presets/`，生成 `BUILTIN_PRESETS`，`include_str!` 编进二进制。
- `src-tauri/src/runtime/mod.rs:184-186` — `EMBEDDED_CATALOG = include_bytes!("catalog.generated.json")`；`:180` 注释"随安装包走的那份 catalog"。
- `runtime/catalog.generated.json:3, :8366-8367` — 出厂 catalog 有 `revision`，**无** `publishedAt / catalogId / publishSerial`；末尾只有 `structureSignature / minClientVersion`。
- `catalog.generated.json:8125-8132` — 出厂 MKP 条目**无** `sha256 / size`；远端 `presets/delivery/catalog.json:8126-8134` 则有。
- `crates/preset/tests/builtin_presets_match_dir.rs:125-135` — 断言出厂文件**无** `[mkp_source]`。
- `A1-standard.toml` 出厂件带 `# generated_at` 头、远端件没有 —— **两者不是同一字节，不可能同 SHA**。
- `runtime/release.rs:104-115` — `ensure_released` 若目录已存在则不写，只把 catalog 原子写到数据根。
- `runtime/release.rs:296-307` — 测试 `release_places_nothing_but_the_catalog`：**首启只释放 catalog，不释放预设文件**。
- `runtime/baseline.rs:1, :31-36` — `baseline-local/` 是用户文件"最近一次与云端逐字节一致落盘"的镜像，不是首启释放。

### 结论

**定案：取消出厂预设文件要求。** 安装包不含预设文件；首启只获取 Catalog，预设一律从云端下载。审计取证事实（出厂 TOML 与出厂 catalog 都在但首启不释放预设文件）保留，但不再需要"补齐离线兜底"——Spec §8 的出厂预设章节整体移除。由此 `baseline-local/` 仍只作用户文件的原文镜像，与出厂无关（AGENTS.md §1.5）。

---

## 待决问题的最终处理（已定案）

| # | 原待决问题 | 最终处理 | 对实施的影响 |
|---|---|---|---|
| ① | `based_on` 是否按渠道分叉 | **保留渠道隔离**：正式源同号异构 → `Inconsistent`；开发源同修订换内容 → 正常 `Outdated` | `Catalog` 增 `source_channel`；`docs/PRESET-UPDATE-SPEC.md` 先改表再改 `based_on` |
| ② | 兼容性真值放哪里 | **保留单一真值，扩展现有结构规则体系**（`structure-signatures.toml` → schema/capability 表） | 不新建第二张能力表；`clientVersionRange` 仍 0 命中，无需兼容 |
| ③ | 预设 Tag 与软件 Tag 闸冲突 | **单独设计预设 Tag 规则**：正式身份用 `preset-v*`，与软件 `v*` 分闸、分保护规则 | 不复用 `pre-push` 闸⑤的名字校验；ruleset 增 `preset-v*` 规则 |
| ④ | 是否需要出厂预设文件 | **取消**：安装包不含预设文件，首启只取 Catalog，预设从云端下载 | 删除 Spec §8 出厂预设章节；`baseline-local/` 与出厂无关 |
| ⑤ | `PresetReleaseId` 与 `publishSerial` | **以预设 Tag 作为正式版本身份**；`publishSerial` 是否保留待 Spec §数据结构冻结给出明确结论 | `preset-v*` 是唯一正式身份，避免两套序号真值 |

**追加锁定（本轮新增，影响数据结构与下载流程）**：

- **资产独立**：MKP 预设与切片器预设是两类独立资产，各自管理版本；MKP 必须按客户端兼容性选最新可用版本，切片器默认用最新版本。
- **套餐不参与版本**：套餐只声明需要的资产（MKP + 切片器），不保存预设副本、不锁定版本、不自行判断版本；只负责组合与下载。
- **统一解析器**：预设页单独下载与首页套餐下载必须调用同一资产解析与兼容性判断流程，任何入口都不能自己决定版本；下载结果记录实际使用的资产版本便于追溯。
- **历史保留**：`preset-v*` Tag 长期保留，旧客户端仍能获取最后一个兼容的 MKP 版本。

> 上述定案已回写 `docs/preset-versioning-spec.md`；审计取证事实（本文各节证据）不因定案而改变。

---

## 审计方法与边界

- 取证工具：`code-explorer` 四组并行只读探查（共 235 次工具调用），`lsp-code-analysis` 技能加载后尝试 LSP 交叉核对；LSP 初始化超时，按技能规定回退到 `search_content`，两条"唯一出口"断言已用文本检索确认。
- 证据以**当前工作树**为准；未运行任何构建、测试、发布命令。
- 未逐行读取 284KB 的 `presets/delivery/catalog.json`；其字段以 struct 定义 + 写入逻辑 + 抽样行号为准。
- 审计产物：本报告；配套目标架构见 `docs/preset-versioning-spec.md`。
