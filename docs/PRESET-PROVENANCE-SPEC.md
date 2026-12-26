# 预设溯源规范（客户端身份 · 下载流水 · 三结论）

> 这一页定义「一份预设从哪来、谁下的、现在要不要更新/兼不兼容/改没改过」的**唯一数据模型**。
> 状态怎么显示看 `docs/PRESET-UPDATE-SPEC.md`；用户话怎么说看 `docs/COPY-STYLE.md`。
> 本页只写现状与规则，不写历史。

## 1. 五个维度，不许混用

| 维度 | 真值 | 定格时刻 | 客户端升级后 |
| --- | --- | --- | --- |
| 客户端版本 | `APP_VERSION`（`version.toml` → `CARGO_PKG_VERSION`） | 每次运行读当前二进制 | 变 |
| 客户端构建类型 | 编译期 `MKPSE_BUILD_KIND` | 编译时 | 变 |
| 稳定身份 ID | `run/preset-identities.json` + 文件尾 `[mkp_source].identity_id` | 下载 / 导入 / 复制首次登记 | **不变**（更新 / 改名 / 使用保持） |
| 预设版本 | 来源记录 `release_version`（文件尾优先）/ 身份当前版本属性 | 下载落盘 / 接受更新时 | 版本变化时更新 |
| 预设来源身份 | `channel` + `platform#repo@branch` | 下载落盘时 | **不变** |
| 下载事务 | `DownloadRecord.id` | 下载提交时 | **不变** |

下载时间、内容 SHA 属于下载事务的记录内容；固定来源与首次下载归属进身份 `fixed`，当前版本与
兼容声明快照进身份 `current_version`（唯一真源 `run/preset-identities.json`，见 `PRESET-IDENTITY-SPEC.md`）。

## 2. 客户端构建类型

### 2.1 取值

只有三值：

| `MKPSE_BUILD_KIND` | 用户显示 | i18n 键 |
| --- | --- | --- |
| `dev` | DEV 开发版 | `settings.update.buildDev` |
| `installed` | 安装版 | `settings.update.buildInstalled` |
| `portable` | 绿色版 | `settings.update.buildPortable` |

`npm run ship -- --what local` 打出的是安装包，注入 `installed`，**不是**第四种类型。
`buildKind` 不进下载记录的预设维度，只进「谁下载的」。

### 2.2 注入与校验

- `src-tauri/build.rs` 白名单校验；`release` profile 缺值 **panic**（发布物不许猜）。
- `debug` profile 缺值回落 `dev` 并 `cargo:warning`。依据是 `PROFILE` 这一构建配置事实，不是版本号、路径或调试文件推断。
- 必须 `cargo:rerun-if-env-changed=MKPSE_BUILD_KIND`，否则切档不重编会沿用上一次的类型。
- 注入点四处，缺一条就是「某条路编出来的包没有身份」：
  1. `scripts/tauri-dev.mjs` → `dev`
  2. `src-tauri/src/workbench/app/release/build.rs`（真发版构建）→ `installed`
  3. `scripts/ship.mjs --what local` → `installed`
  4. `scripts/build-windows-installer.mjs`：安装版 → `installed`，绿色版 → `portable`

### 2.3 运行期出口

`get_client_identity()` 返回 `{ version, buildKind, fingerprint }`。
`is_portable_install()` 只服务数据根选择，**不再当身份**。

## 3. 下载流水（append-only）

落点：`<appDataDir>/run/download-records.json`。**只追加，不按 path 去重，不改写旧条目。**
`run/provenance.json` 降级为「path → 最近一条 record id」的可重建索引。

> 2026-12-15 起：**下载流水只记录下载事务历史**；当前预设的稳定身份与属性（含兼容声明
> 快照）的唯一真源是 `run/preset-identities.json`（见 [`PRESET-IDENTITY-SPEC.md`](PRESET-IDENTITY-SPEC.md)）。
> 新流水不再写 `compatibility`；旧流水的该字段只保留反序列化兼容，不参与运行期判定。
>
> 2026-12-16 起：**下载/更新事务历史正式账 = `PresetIdentity.transactions`**（下载与更新各记一条，最新事务供详情展示、最早下载供「最初下载时间」）。`run/download-records.json` 新流程停写，只作旧数据迁移来源与只读兼容；文件尾 `[mkp_source.download]` 仅作文件来源凭据；`preset_events.json` 只记程序管理交付区事件；参数修改历史独立。职责边界见 `PRESET-IDENTITY-SPEC.md` §3.5–3.6。

### 3.1 条目字段

| 字段 | 语义 | 缺失时 |
| --- | --- | --- |
| `id` | 稳定标识（`sha256(kind+path+content_sha256+at_nanos+txid)` 前 16 位） | 不可能缺 |
| `kind` | `transaction` / `migrated` / `derived` | 不可能缺 |
| `at` | 下载时刻（UTC 秒）；`derived` 条目这里是文件尾发布时刻，另存 `derived_from` | — |
| `path` | **当时的落点**，不是身份 | — |
| `cloud_file` / `preset_id` | 云端文件名 / `machine_id/version_id` | null |
| `preset_version` / `release_tag` | 预设版本与正式身份 | null |
| `catalog_id` / `revision` | 发布线与目录指纹 | null |
| `published_at` | **该预设版本**的发布时刻，不是下载时刻 | null |
| `source_channel` / `source_ref` | `official` / `development`；`平台#仓库@分支` | null |
| `content_sha256` | 云端原文摘要（漂移判据的对照值） | 不可能缺（缺则下载不成立） |
| `client_version` / `client_build_kind` / `build_fingerprint` | **下载那一刻**的客户端身份 | null（旧数据） |
| `compatibility` | 该预设版本的兼容约束快照 | null |
| `via` | `preset` / `bundle` / `home` | — |

### 3.2 兼容约束快照

```rust
pub struct CompatSnapshot {
    pub schema_version: Option<u32>,
    pub required_capabilities: Vec<String>,
    pub min_client: Option<String>,            // 闭
    pub max_client_exclusive: Option<String>,  // 开
    pub target_client_versions: Vec<String>,
    pub required_fields: Vec<String>,
    pub signature: Option<String>,
}
```

来源：`catalog.asset_releases[]` 中**与当前版本精确匹配**的发布条目的 `compatibility` /
`target_client_versions` / `required_fields` / 范围 / 结构签名，加上目录规则回落
（`declaration_hash` 规范化）。快照的归属是稳定身份的 `current_version.compatibility`（不是下载流水）。

规则：判「这份预设对当前客户端兼容吗」**优先读身份当前版本属性里的快照**，缺失时只按
当前版本的精确发布声明补生成；不许拿当前目录最新规则替代本版规则。精确匹配不上 ⇒
`unknown` + `missing: ["compatibilitySnapshot"]`，不硬判。

### 3.3 文件尾关联

`SourceRef` 增三格可选字段：`client_version`、`client_build`、`download_record_id`。
`SourceProvenance` 增可选 `identity_id`（稳定身份锚点；旧文件缺失由对账按路径登记）。

- 下载落盘时写入；`duplicate_from_local` 继承；编辑保存、逐项合并、改名都保住。
- 旧文件没有这三格 ⇒ null，界面显示「历史构建类型未知」，**绝不按当前客户端反推**。
- 关联顺序：文件尾 `identity_id` → 身份账；其次旧 `download_record_id` → 流水 `id`；再按
  `content_sha256 + preset_version`；最后才按 `path`（并标 `recordMissing`）。

## 4. 事务边界与恢复

两个独立文件不天然原子，全部靠 `TxLog`：

| 阶段 | 写入 |
| --- | --- |
| `Prepared` | 事务日志落盘，含 `record_id` |
| `Staged` | 旧字节 `.old`、新字节 `.stage` |
| `Committing` | content → index → 用户文件（含 `[mkp_source]`）→ 来源账 → **流水追加** |
| 读回 | content / 索引 / 用户文件逐字节比 + 流水确有 `record_id` 且摘要一致；身份快照按事务日志提交 / 回滚 |

`recover` 的矩阵：

| 磁盘状态 | 流水动作 |
| --- | --- |
| `New` | 按 `record_id` 幂等追加（已存在则不重复） |
| `Old` | 按 `record_id` 移除本事务条目 |
| `Absent` | 同 `Old`（绝不凭日志造用户文件） |
| `Unknown` | 只在文件 SHA == `new_sha` 时补追加，否则不动 |

追加实现：读整份 → `retain(id !=)` → push → 原子写。**不按条目数截断**，避免误删并发写入的条目。

## 5. 三个结论，各自独立

| 结论 | 唯一真值 | 禁止 |
| --- | --- | --- |
| 是否有更新 | 本地预设版本 vs 当前来源可用发布版本（`resolve_asset_versions`） | 用兼容结论反推 |
| 是否兼容 | 当前客户端身份 vs **身份当前版本属性里的兼容约束快照**（精确匹配该版本发布声明） | 用云端最新版规则替代 |
| 是否修改 | `sha256(strip_for_compare(盘上正文))` vs 流水 `content_sha256` | 拿含尾部记录的整份 SHA 比 |

三者互不短路。「有新版本 + 当前版本兼容 + 未修改」可以同时成立。

`BasedOn` 只答版本关系（决定操作按钮），不再承载兼容与漂移。

### 5.1 原因码

`no_release_line` 拆成四个可解释的码：

| 码 | 条件 | 结论 |
| --- | --- | --- |
| `no_dev_identity` | 开发分支、来源记录没有合法 `dev_rev` | `unverified` |
| `dev_snapshot_outdated` | `dev_rev` 合法、ref 与 `catalogId` 相同、但与 `developmentRevision` 不等 | **`outdated`（有新版本）** |
| `no_catalog_in_record` | 履历末条与 `origin` 都没有 `catalog` | `unverified` |
| `no_release_tag` | 有发布线、ref 相同，但来源缺 `release_tag` | `unverified` |

`source_catalog` / `source_sha256` 必须有 `origin` 兜底（与 `release_tag` 一致）：履历末条稀疏、`origin` 齐全不许误判。

### 5.2 版本比较

唯一入口 `asset_release::compare_version`（先比 base 三段，再比系列序号）。前端 `compareReleaseVersions` 同口径。删除只取 Tag 末段的比较。

必须覆盖的矩阵：

| # | 输入 | 期望 |
| --- | --- | --- |
| 1 | `0.0.20.7` → `0.0.20.8` | 前进 |
| 2 | `0.0.20.9` → `0.0.21.0` | 前进 |
| 3 | `0.0.20-preview.8` / `0.0.20` | 按 base 相同、第四段/预发布规则处理，不许抛错 |
| 4 | 同版本不同 Tag | 判「不同发布」，不比大小 |
| 5 | 最新版存在但当前客户端不可下载 | 更新=有，可下载=另一版 |
| 6 | 开发快照前进、版本号未变 | 有新版本 |

## 6. 旧数据迁移

| 来源 | `kind` | 字段处理 | 界面 |
| --- | --- | --- | --- |
| 新下载事务 | `transaction` | 全字段 | 完整下载记录 |
| 旧 `provenance.json` 条目 | `migrated` | `at` 保留；客户端/构建 = null | 历史记录 |
| 仅文件尾可推导 | `derived` | 版本/摘要来自文件尾；`at` 是发布时刻，另存 `derived_from` | 历史快照 |
| 无法确定 | 同上 | 写 null | 未知 |

- 幂等：id 由 `kind + path + content_sha256 + at` 确定性生成，重复运行不产生重复条目。
- 完成标记 `run/records-v1.json` 只在**全部条目成功后**写入；中途失败可重跑。
- 迁移不改写任何用户文件，只读文件尾。
- `derived` 的 `at` **永不**填「最初下载时间」。

## 7. 展示规则

- 本地行与云端行用同一个 `detailModelOf(row)`，输出 `header / local / cloud / compat / missing / diagnostics`。
- 行徽章 ≤ 8 字：`未下载` / `有新版本` / `已是最新` / `已修改` / `记录缺失` / `不比较` / `云端较旧`。
- Git SHA、`catalogId`、`revision`、`recordId` 只进折叠「诊断信息」。
- 缺段显示占位（`云端不可用`），不隐藏整段。
- 「最初下载时间」= 同一 `preset_id + content_sha256` 最早一条流水的 `at`；`LocalProvenance.at` 只进诊断。

## 8. 验收场景

1. `0.0.20-preview.8 · dev` 下载 `0.0.20.8`（development）→ 流水含客户端版本、构建类型、来源分支、内容 SHA、兼容快照。
2. 装 `0.0.21 · installed` 同数据根 → 仍显示「0.0.20-preview.8 · DEV 下载」，本地版本仍 `0.0.20.8`。
3. 云端发 `0.0.20.9` → 有新版本；当前客户端不兼容时同时写「当前可下载 0.0.20.8」。
4. 正文改一个参数 → `已修改`，下载记录与客户端不变，重启仍识别。
5. 备份恢复与换源 → 流水仍在；stable ↔ development 不串记录；断网时本地三段仍完整。

## 9. 测试落点

| 规则 | 测试 |
| --- | --- |
| 流水追加 / 幂等 / 不覆盖 | `cargo test runtime::download_records` |
| 崩溃恢复补/撤流水 | `cargo test runtime::download_tx`（`after_user_file`、`after_ledger`、`after_commit`） |
| 原因码与 dev 前进 | `cargo test runtime::local`（`dev_snapshot_outdated`、四个新码） |
| 版本矩阵 | `cargo test runtime::asset_release` + `npx vitest run src/app/presets`（`versionRangeText`） |
| 三结论独立 | `cargo test runtime::situation` + `src/app/presets/presetDetailModel.test.ts` |
| 状态表 | `src/app/presets/presetTree.test.ts`（表驱动） |
| 迁移幂等 | `cargo test runtime::migrate_records` |
