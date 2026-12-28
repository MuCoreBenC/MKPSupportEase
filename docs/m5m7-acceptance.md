# M5–M7 专项验收报告（Tag 身份体系）

> 2026-12-10。分支 `feat/preset-versioning-rework`。M1 基线 `8389a73b`。
> 本轮先只读审计（`.scratch/m5m7-audit.md`），再修复缺陷，再验收。
> 不推送、不建 PR、不真发布。

## 总览

| 模块 | 审计结论 | 修复后验收 |
|---|---|---|
| M5 兼容解析 | 部分成立（兼容性真值取 first() 与当前 gen2 矛盾） | **成立**：按结构签名取 rule，多代 rule 回归钉死 |
| M6 套餐解析 | 部分成立（resolutions 不参与下载、切片器 key 错、无对照） | **成立**：唯一解析器 + 逐字段对照测试 + 切片器 key 兜底 + 去重 |
| M7 下载事务 | 不成立（来源账失败被吞、无补偿、无故障演练） | **部分成立**：来源账失败补偿回滚 + 2 条故障演练；跨文件原子事务/崩溃恢复仍未实现（见未完成项） |
| 来源记录真实性 | 有真 bug（两处 first()） | **成立**：按目标资产查 release，多资产回归钉死 |

---

## M5 兼容性解析

### 真实调用链

`asset_resolver::resolve_assets`（`runtime/asset_resolver.rs:108`）→ `resolve_one`（:116）→ 通道/资产/状态过滤 → `quick_filter`（:91，minClient 只缩小范围）→ `judge_compatibility`（:74，仅 `schema_version` + `required_capabilities`）→ MKP 按版本序号取最大（:164）/ 切片器取最新（:138）。

发布侧真值：`build_releases_for_publish`（`asset_release.rs:167`）→ 按 `catalog.structure_signature` 在 `compatibility_rules` 中查对应 rule（:179，本轮修复）→ 写 `AssetRelease.compatibility`。

客户端能力：`src/api/assetCapabilities.ts` `[1,2]` 与 `structure-signatures.toml` 两代、`structure.rs::SUPPORTED_SIGNATURES` 三处当前一致。gate 内 `SUPPORTED_SCHEMA_VERSIONS=[1,2]` 与前端一致。

### 缺陷与修复

- 缺陷：`asset_release.rs:179` 原取 `compatibility_rules.first()`，gen1 在首位时会把 gen2 目录的发布标成 schema 1，与 `min_client_version=0.0.6` 矛盾。
- 修复：按 `catalog.structure_signature` 查 rule；测试夹具放入 gen1 在前、gen2 签名匹配的 rule，断言发布拿到 schema 2（红则 first() 复活）。

### 验收场景与通过

`runtime::asset_resolver` 8 个测试、`runtime::asset_release` 6 个测试通过，覆盖：
- S1 旧客户端（schema 1）拿 `0.19.1.8`、新客户端（schema 3）拿 `0.21.1.0`；
- 缺能力拒绝、撤回版本跳过、索引未就绪回退；
- 同 Tag 异 SHA 闸拒绝、同 Tag 同 SHA 放行；
- 多代 rule 按签名取真值（本轮新增）；
- 多资产来源 Tag 归属（本轮新增）。

---

## M6 套餐统一解析

### 真实调用链

后端：`ipc/presets.rs::resolve_asset_versions`（:535）→ `asset_resolver::resolve_assets`（唯一解析器）；`gate_download`（`asset_resolver.rs:195`）也调同一函数 —— 两入口共用。

套餐声明：`presets/bundles.toml` 只有 assetRefs id，无版本；`version_files_dto`（`presets.rs:391`）只按 catalog 算文件清单，不自行选版本。

### 本轮修复

1. 切片器 assetKey：前端套餐清单传 `'bbs'` 与实际发布键不符 → 命令层按 catalog 中实际 Slicer 资产键纠正（`presets.rs:545`），索引通了不再 `NoCandidate`。
2. 重复资产：请求按 `(assetKind, assetKey)` 去重（`presets.rs:563`）。
3. Resolution 可逐字段比对：`Resolution` derive `PartialEq, Eq`。

### 实际 Resolution 对照数据

测试 `bundle_and_single_download_yield_identical_resolutions`（`asset_resolver.rs:290`）对同一 Catalog（MKP `0.19.1.8` schema1、Slicer `3`）与同一客户端能力 `[1,2]`：

| 入口 | assetKind | assetKey | version | tag | compat |
|---|---|---|---|---|---|
| 套餐（一次请求 2 项） | mkp | A1_MINI-fast | 0.19.1.8 | preset-v0.19.1.8 | Compatible |
| 单独下载（逐项请求） | mkp | A1_MINI-fast | 0.19.1.8 | preset-v0.19.1.8 | Compatible |
| 套餐 | slicer | core | 3 | slicer-v3 | Compatible |
| 单独下载 | slicer | core | 3 | slicer-v3 | Compatible |

断言 `bundle == singles` 通过 —— 逐字段（含 sha256/compat）完全一致。

### 未完成项

前端 `resolutions` 仍只作为附带信息（`useBundleFiles.ts`），下载目标由 `getVersionFiles` 决定；当前 `assetReleases` 为空（未真发布），解析链在真实数据上空转回退。Resolution 正确性已由后端测试证明，但"前端下载目标改由 Resolution 驱动"需真索引数据后才有实际意义 —— 见未完成项清单。

---

## M7 下载事务

### 成立的场景（已有或本轮补）

| 场景 | 证据 |
|---|---|
| 同 Tag 同 SHA 幂等 | 闸校验 `release.sha256 == file.sha256`（`catalog.rs:78`）；content 按 SHA 不重复写 |
| 同 Tag 不同 SHA 拒绝 | 闸返回 `E_CATALOG_RELEASE_MISMATCH_001`（`catalog.rs` 的 `gate_catalog_file`），不是客户端兼容性错误 |
| 下载中断不提交 | 完整字节进内存+校验后才落盘（`delivery.rs:267-289`） |
| SHA 错误不提交 | `delivery.rs:269-275`，读回再验 `:926-934` |
| 批量前置兼容闸 | `catalog.rs:560-577` 全过再下 |
| **来源账写失败 → 回滚文件** | 本轮新增 `commit_or_rollback_file`（`catalog.rs`），账失败删刚写的文件 |
| 故障演练 | 本轮新增 `m7_fault_tests` 2 条：账失败回滚文件 / 账成功保留文件 |

### 未完成项（如实标注，不宣称完成）

1. **跨文件原子事务**：content → delivery_index → 用户文件 → 来源账四步仍非原子；无 redo/undo 日志。
2. **提交中崩溃恢复**：`recovery.rs` 是回收站、`backup.rs` 是全量恢复，都不是事务日志。
3. **套餐整批回滚**：下载/SHA 失败是逐份提交、逐份回报（`delivery.rs:992-1005`），与"某一资产失败整批不提交"不符。
4. **预设 TOML 内容解析校验**：下载路径只验 SHA/size/UTF-8，未跑 `crates/preset::read`。
5. **端到端 fetch_cloud_preset 事务测试**：命令依赖 AppHandle，本轮用纯函数故障演练覆盖补偿逻辑，未做命令级集成测试。

按用户"M7 成立/不成立不能互相代替"的口径：**M7 判定为部分成立，跨文件事务与崩溃恢复未达标**，不做"完成"宣称。

---

## 来源记录真实性

### 缺陷与修复

- 两处 `catalog.asset_releases.first()`（`ipc/local.rs:1324`、`ipc/param_sync.rs:840`）→ 修复为 `asset_resolver::release_of_cloud_file(catalog, file_name)`，按目标文件的资产键查。
- 文件尾 `[mkp_source]` 不写 tag → 修复 `save_cloud_as_new_in` 接收 `release: Option<&AssetRelease>`，写 `release_tag/release_version/content_digest/asset_kind/asset_key`；调用点传入 gate 结果。
- `record_baseline` 传 `None` 擦除 `content_digest` → 保留旧账 digest（本轮 `source_sha256=None` 路径改保留）。

### 多资产回归

`source_tag_comes_from_the_target_asset_not_the_first_release`（`asset_resolver.rs`）：`asset_releases` 中 A1_MINI 在前、P1S 在后，按 `P1S-lite.toml` 查 → 得到 `preset-v0.21.1.0` / `P1S/lite` / `d2`，证明 Tag 属于目标资产而非第一条。

---

## F1–F10 故障演练结果

`workbench/app/fault_tests.rs` 的 F1–F10 是**发布身份**故障演练（与 M7 下载事务不同），本轮全部通过（含同 Tag 异内容拒绝、Tag 不可复用）。本轮新增 M7 下载事务故障演练 2 条（账失败回滚/成功保留），全量测试通过数字见收尾报告。

---

## 结论

M5、M6 修复后成立；M7 部分成立（补偿与故障演练已补，跨文件原子事务/崩溃恢复/套餐整批回滚未完成）。来源记录真实性 bug 已修并用多资产场景钉死。

下一步授权项：①前端 Resolution 驱动下载目标（需真索引数据）；②M7 跨文件事务日志与崩溃恢复；③GitHub 正式 Tag 链路验证。本轮不做这三项。
