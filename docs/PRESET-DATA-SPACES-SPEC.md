# 预设数据空间与发布体系规格（M0–M4）

> 2026-12-11。状态：**设计冻结，待逐里程碑实施**。本文件只定规格，不改代码、不建 Tag、不真发布。
> 证据来源：`.scratch/main-isolation-audit.md`（主分支新旧数据源隔离审计）；所有事实性断言附代码证据或注明来自审计。
> 与既有文档的关系：本文是 `docs/PRESET-RELEASE-REDESIGN.md` 的**数据空间与入口补充**；`docs/preset-versioning-spec.md` 可作术语参考，但其三处过时结论见 §1.3，不得照抄。

## 1. 目的、范围与不可修改边界

### 1.1 一句话目标

**一套新架构、四个隔离数据空间、一套统一解析与下载协议。** 新旧不兼容、开发不进正式、目录名不承担架构版本管理。

### 1.2 核心原则（用户定案，不可协商）

| 原则 | 内容 |
|---|---|
| 旧体系冻结 | `presets/delivery/` 完全不动，不兼容、不迁移、不为"统一格式"改写 |
| 用途命名 | `production` / `development` / `testing` 是数据空间，不是版本；禁止 `v2`/`v3` 代际目录名 |
| 空间即边界 | 三空间各有独立 Catalog、Manifest、资产文件、发布记录；互不读取、互不覆盖 |
| 身份与空间分离 | **`production/development/testing` 不得进入资产身份或兼容规则**；身份由正式 Tag（`preset-v*`/`slicer-v*`）或开发快照 ID（`dev-rev-*`）决定；SHA 只做完整性 |
| 统一解析 | 三空间共用同一 `resolve_assets`，只读各自 Catalog；客户端不拼目录、不按版本号硬编码物理路径 |
| 兼容判据 | 结构签名 + 能力规则决定能否读取；客户端版本号只进兼容规则，不决定物理目录 |
| Resolution 下载 | 下载目标一律由后端 Resolution 决定，前端不自行维护第二套文件定位 |

### 1.3 旧文档过时结论（禁止照抄）

- `docs/preset-versioning-spec.md:131,187` 称 `assetReleases` 进 `revision_of` —— **过时**。代码 `src-tauri/src/runtime/catalog.rs:995-997` 明确"发布索引不进指纹"；`PRESET-RELEASE-REDESIGN.md:162` 同口径。
- `docs/preset-versioning-spec.md:230` 称通道过滤"只保留与 sourceChannel 一致的发布" —— **过时**。当前 `asset_resolver.rs:122-125` 明说通道差异体现在 `based_on` 分叉，不砍候选。
- `docs/preset-versioning-spec.md:187` 仍提 `publishSerial` —— **已退役**（M1 收尾 `8389a73b` 清零）。

### 1.4 验收总判据

旧客户端继续可用且零改动；新正式/开发/测试三空间端到端可独立运行；任一空间发布不污染其他空间；崩溃恢复后文件、content、索引、来源账一致（复用 M7-A 验收）。

---

## 2. 四数据空间目录规范

### 2.1 目录树

```text
presets/
├── delivery/                    # 【冻结】旧体系，旧客户端消费；任何阶段不得修改
│   ├── source.json              #   sourceSchema=2, filesRoot=".."
│   ├── catalog.json
│   ├── manifest.json
│   ├── release.json
│   ├── release-preview.json
│   ├── content/
│   └── mkp/presets/             #   旧资产，路径由 catalog.files[].path 声明
│
preset-data/
├── production/                  # 新正式客户端消费；正式 Tag；不可覆盖
│   ├── delivery/                #   source.json / catalog.json / manifest.json / release.json / content/
│   ├── mkp/                     #   assetFilesRoot 指向的资产根（相对 delivery）
│   └── assets/                  #   图标 / 模型 / 切片器配置
├── development/                 # 新开发客户端消费；dev-rev-*；允许反复迭代
│   ├── delivery/
│   ├── mkp/
│   └── assets/
└── testing/                     # 主分支真实发布流程的隔离测试区
    ├── delivery/
    ├── mkp/
    └── assets/
```

### 2.2 空间职责与规则表

| 空间 | 使用者 | 身份 | 是否可覆盖 | 数据来源 |
|---|---|---|---|---|
| `presets/delivery` | 旧客户端 | 旧体系（已冻结） | 不适用 | 保持现状，只读引用 |
| `preset-data/production` | 新正式客户端 | 正式 `preset-v*`/`slicer-v*` Tag | 禁止（Tag 不可变） | 主分支正式发布事务 |
| `preset-data/development` | 新开发客户端 | `dev-rev-<摘要前缀>` 开发快照 | 允许反复生成 | 开发分支/本地生成 |
| `preset-data/testing` | 主分支测试客户端 | 测试用 Tag（严格隔离范围） | 测试资产可重复发布，Tag 语义仍不可变 | 主分支测试发布事务 |

### 2.3 不可修改边界的硬约束

- `presets/delivery/` 的任何文件（含 source.json / catalog.json / manifest.json / 资产）**不得**在 M0–M4 中被修改、移动、重建或"统一格式"。
- 理由（审计）：内置 bootstrap `workbench/bootstrap.json:2-3` 固定指向 `.../main/presets/delivery/source.json`；仓库页/分支页 custom 源硬编码 `REPO_DELIVERY_DIR="presets/delivery"`（`source.rs:537,546-551,574-575`）。改动会同时打破两类旧端寻址。
- 旧端寻址准确表述：**不枚举远端目录，按 Manifest 声明 + 少量固定候选路径解析**（`resolver.rs:254,300,313-323`；`source.rs:559-594` 固定 4 候选、`:608-609` 命中即停）。不是"绝对只认一条固定路径"，但同样不会发现新空间。

### 2.4 三空间互相隔离的硬约束

- 每个空间有**自己的** `delivery/source.json`、`catalog.json`、`manifest.json`、发布记录、资产文件。
- `development` 不是 `production` 的分支名或响应改写；它是独立磁盘目录与独立索引（当前开发服务 `scripts/preset-test-server/server.mjs` 只在 HTTP 响应里改字段，不满足此要求，M0/M2 必须补真实独立空间）。
- `testing` 跑的是**真实发布代码**（与 production 同一套 Catalog/Manifest/Tag/下载事务），只是写入独立目录；禁止另写简化测试逻辑。
- 任何代码不得跨空间直读资产；只能通过该空间的 `source.json` → `catalog.json` → Resolution 寻址。

---

## 3. source.json / catalog.json / manifest.json 与资产布局

### 3.1 source.json（每空间一份）

沿用现有 schema（`presets/delivery/source.json:2-8` 为基线）：

```json
{
  "sourceSchema": 2,
  "catalog": "catalog.json",
  "manifest": "manifest.json",
  "release": "release.json",
  "releasePreview": "release-preview.json",
  "content": "content/",
  "filesRoot": ".."
}
```

- `filesRoot: ".."` 表示资产根是 `delivery/` 的父目录（即 `preset-data/<space>/`），因此 `mkp/`、`assets/` 必须与 `delivery/` 同级。
- Resolver 拼址：`catalog` 走 `join(delivery, manifest.catalog)`（`resolver.rs:254`），资产走 `join(files_root(), file.path)`（`:300`），`".."` 锚点为 `parent_dir(delivery)`（`:317`）。
- 新空间的 `catalog.files[].path` 必须以 `mkp/`、`assets/` 开头（相对空间根），不得复用旧 `delivery/mkp/...` 前缀，除非新空间刻意保持同构（M0 定死一种，不再漂）。

### 3.2 catalog.json（每空间一份）

字段基线：`Catalog` 定义 `src-tauri/src/runtime/catalog.rs:59`。新空间必须声明：

| 字段 | 要求 | 备注 |
|---|---|---|
| `catalogSchema` / `revision` / `generatedAt` | 必有 | 既有 |
| `structureSignature` | 必有 | 决定兼容性 rule |
| `sourceChannel` | production/testing 用正式口径；development 用 `development` | **不参与寻址**（`asset_resolver.rs:122-125`），只进 based_on 分叉 |
| `developmentRevision` | 仅 development | 开发快照 ID 载体 |
| `assetReleases` | 必有（可空但应有发布后填充） | **不进 `revision_of`**（`catalog.rs:995-997`） |
| `compatibilityRules` | 必有 | 进 revision |
| `files` | 必有 | `path` 相对空间根、`sha256`/`size` 真值 |

当前现状：`presets/delivery/catalog.json:8420` 是 `"assetReleases": []`（字段存在但空），且**没有** `sourceChannel`。新空间不得继承这个"空索引 + 无通道"状态作为正式产物。

### 3.3 manifest.json / release 记录

- `manifest.json` 声明 source.json 中的键名，schema 固定 2（`resolver.rs:57,108-116` 拒绝非 2）。
- 每空间有独立 `release.json` / `release-preview.json` / `content/`。
- 发布记录（Tag 账本）每空间一份，禁止 development/testing 写 production 的账本。

### 3.4 资产目录

- `preset-data/<space>/mkp/`：MKP 预设原文，按 `catalog.files[].path` 定位。
- `preset-data/<space>/assets/`：图标 / 模型 / 切片器 JSON。
- 内容仓库（`content/<sha>`）在**本地 appDataDir**，不是仓库内空间的一部分；跨空间共用本地 content 按 SHA 去重是安全的（SHA 即身份完整性判据）。

---

## 4. 入口选择机制（两层）

### 4.1 第一层：选数据空间

**当前能力**（审计核验）：`src-tauri/build.rs:82-91` 支持 `MKPSE_PRESET_SOURCE` / `MKPSE_PRESET_SOURCE_GITEE` 环境变量覆盖构建期 URL，回退由 `src-tauri/build.rs:138-155` 读取 `workbench/bootstrap.json`；`runtime/source.rs:100,107` 用 `option_env!` 消费。**没有**按 feature/档位自动切不同 URL 的机制（`:125-130` 的 `MKPSE_BUILD_TIER` 只是指纹）。

**规格要求**（M0 实现）：
- 构建配置或明确的数据源配置决定客户端消费哪个空间，**只能三选一**：production / development / testing。
- 建议映射（待 M0 定死）：
  - 正式构建 → `preset-data/production/delivery/source.json`
  - 开发构建 → `preset-data/development/delivery/source.json`
  - 测试构建 → `preset-data/testing/delivery/source.json`
- 入口一旦选定，运行时不得自行切换到另一空间；自定义源（custom）仍按既有 `source.rs:559-594` 固定候选探测，但不得用它绕到别的空间去读资产。
- 禁止"客户端根据版本号猜目录"——版本号只进兼容规则（§6），不参与空间/路径决定。

### 4.2 第二层：按能力解析资产（三空间共用）

```
选定空间的 source.json
  → 该空间 catalog.json（含 assetReleases / compatibilityRules）
  → resolve_assets（同一算法，只读传入 Catalog）
  → Resolution（assetKind / assetKey / version / tag / sha256 / compat）
  → 按 Resolution 下载（后端把 Resolution 映射到该空间 CatalogFile）
  → download_tx 事务提交（content / index / 用户文件 / 来源账）
```

- 三空间共用 `asset_resolver::resolve_assets`（`src-tauri/src/runtime/asset_resolver.rs:108`）；差异只在传入的 Catalog 与 ClientCapabilities。
- 下载闸 `gate_download`（`asset_resolver.rs:195-199`）按 assetKey 校验候选 release，空索引回退 `IndexNotReady`（不硬拒）。
- 客户端不得自行拼 URL 或按版本硬编码文件夹；所有路径来自该空间 `catalog.files[].path` + `filesRoot`。

---

## 5. 身份体系与禁止混用

### 5.1 三类身份

| 类别 | 载体 | 规则 | 不做什么 |
|---|---|---|---|
| 正式身份 | Git Tag `preset-v<基准>.<序号>` / `slicer-v<n>` | 指向完整快照；不可变；同 Tag 同 SHA 幂等、异 SHA 拒绝 | 不按目录名编 Tag |
| 开发身份 | `dev-rev-<摘要前缀>`（Catalog.developmentRevision + 开发快照 ID） | 允许反复生成；每次生成新快照身份；与正式 Tag 彼此独立 | 不推进正式序号、不假冒正式 Tag |
| 完整性 | SHA-256（AssetRelease.sha256 / CatalogFile.sha256 / content digest） | 只校验字节未被篡改 | 不作为版本身份、不决定目录 |

### 5.2 禁止混用（硬规则）

- `production` 只能消费正式 Tag；`development` 只能消费开发快照 ID；`testing` 用严格隔离的测试 Tag 范围。
- 数据空间名（`production`/`development`/`testing`）**不得**写入 Tag、assetKey、compatibility rule、catalog 身份字段；它们不是资产版本。
- 开发快照不得写 production 的 assetReleases 或发布账本；测试发布不得写 production 资产。
- 旧 `serial`/`publishSerial` 已退役（M1 清零），任何空间不得复活。

---

## 6. 统一解析协议与兼容性表达

### 6.1 解析算法（现状，复用）

`resolve_assets`（`asset_resolver.rs:108`）现状顺序：通道 → 资产 → 状态 → 快速筛选 → 最终兼容 → 按版本取最大/切片器取最新。

- `judge_compatibility`（`:74-87`）：最终判据只看 `schema_version` + `required_capabilities`。
- `quick_filter`（`:91-104`）：按 `schema_version + required_capabilities` 找 rule，**只返回 `!rule.min_client.is_empty()`，不比较版本号**（`:103`）；注释 `:101-102` 明说无版本号入参。
- `can_read`（`structure.rs:496-499`）：版本比较在这条独立路径上（签名命中 或 `APP_VERSION >= min_client`），资产解析器不消费它。
- 发布侧兼容性（`asset_release.rs:181-189`）：按 `r.signature == catalog.structure_signature` 取 rule（已修 `first()` 问题），写进每条 release 的 Compatibility。

### 6.2 M1 要补齐的能力（现状缺口）

审计核验：规则表只有 2 代（`presets/structure-signatures.toml:20-24` gen1 schema1/minClient 0.0.1；`:40-44` gen2 schema2/minClient 0.0.6），两代 `requiredCapabilities` 都是空数组 → **能力维度未被使用**。`SUPPORTED_SCHEMA_VERSIONS=[1,2]`（`asset_resolver.rs:183`）与 `SUPPORTED_SIGNATURES`（`structure.rs:95`）与两代登记对齐，数量上无缺口；缺口是"表达不了只兼容新版本的资产"。

M1 必须：
1. 定义 schema3 对应的**真实结构能力**（不是编造），登记到 `structure-signatures.toml`，并给 generation 对应 `requiredCapabilities`。
2. 让**不同资产可带不同 Compatibility**（现状发布器按目录签名给所有 MKP release 套同一份，`asset_release.rs:167-249`）。
3. 明确 `min_client` 的职责：当前只在 `quick_filter` 判非空；若需按版本筛选，须扩展 ResolveInput 传入客户端版本提示并写比较逻辑；**不得**用客户端版本号决定物理目录。
4. 验收：旧客户端能力（`supported_schema_versions:[1,2]`）只能解析到最后兼容版本；新客户端（含 schema3 capability）解析到新版本。

### 6.3 空索引回退

`asset_releases=[]` 时 `resolve_assets` 返回 `chosen:None / compat:NoCandidate`；下载闸回退 `IndexNotReady`，只保留旧目录 SHA 校验。三空间正式产物**不得**长期停留在此回退态（production 尤其禁止）。

---

## 7. 发布产物与 testing 命名空间

### 7.1 发布器现状

- `build_releases_for_publish`（`asset_release.rs:167-171`）+ `Catalog::set_asset_releases`（`catalog.rs:891-894`）存在；发布路径在 `workbench/app/delivery.rs` 调用。
- dry-run（`plan_publish`，`delivery.rs:1953-1958`）只报不写盘，**不产可消费索引文件**（审计确认）；因此 M2 必须有"真写入 testing/production 独立目录"的发布路径。

### 7.2 每空间发布产物清单

一次真实发布应在目标空间产出并保持一致：
1. `delivery/catalog.json`（assetReleases 非空、指向本空间 release）
2. `delivery/manifest.json`（schema 2，声明键）
3. `delivery/release.json` / `release-preview.json`
4. `mkp/`、`assets/` 下的真实资产字节
5. 测试空间额外保留测试 Tag 范围清单

### 7.3 testing 空间规则

- 主分支跑**真实发布代码**，输出写 `preset-data/testing/`，与 production 资产、Tag 账本、Catalog 完全隔离。
- testing 用真实 Catalog/Manifest/Tag 解析/下载事务（复用 M7-A 机制），不另写简化测试逻辑。
- 必须能在此空间验证：同 Tag 同 SHA 幂等、同 Tag 异 SHA 拒绝、旧/新客户端能力分别解析、新版本发布后旧客户端仍拿最后兼容资产。
- testing 的发布记录视为永久测试记录；正式用户数据源**不指向** testing。

---

## 8. M0–M4 阶段规格

### M0 数据空间与入口规范

- **目标**：建三空间骨架与入口选择规则；旧 delivery 确认为不可修改边界。
- **前置**：本文 §1/§2/§4 冻结。
- **改动面**：新增 `preset-data/{production,development,testing}/{delivery,mkp,assets}` 目录与各自最小 source/catalog/manifest；构建期入口映射（基于 `build.rs:82-91` 扩展）；测试确认旧端 bootstrap 仍可用。
- **验收**：[ ] 三空间目录与文件齐备且互不引用；[ ] 旧 delivery 逐文件 SHA 未变；[ ] 构建配置可选择唯一空间；[ ] 客户端无按版本猜目录代码。

### M1 兼容表达能力

- **目标**：schema3 + 能力位 + 不同资产不同兼容规则。
- **前置**：M0；真实结构能力定义。
- **改动面**：`presets/structure-signatures.toml`；`asset_release.rs` 发布器；`asset_resolver.rs` 若需版本入参则扩展 ResolveInput。
- **验收**：[ ] schema3 登记且 requiredCapabilities 非空；[ ] 两条 release 可带不同 Compatibility；[ ] 旧客户端解析到最后兼容版；[ ] 无旧序号参与选择。

### M2 发布产物

- **目标**：真发布写独立目录、assetReleases 非空、引用一致。
- **前置**：M1。
- **改动面**：发布器输出路径可配置到三空间；测试发布命令（非 dry-run）；testing 账本。
- **验收**：[ ] catalog.assetReleases 非空且 Tag 属于本空间资产；[ ] manifest/files/资产 SHA 一致；[ ] 发布不写其他空间；[ ] dry-run 与真发布路径明确区分。

### M3 主分支真实发布与下载测试

- **目标**：在 main 代码 + testing 空间走完整链路。
- **前置**：M2。
- **改动面**：测试流程/SOP，不改架构。
- **验收**：[ ] 正式 Tag 解析 → Resolution → 下载事务成功；[ ] 旧/新客户端并存（旧读旧入口、新读 testing）；[ ] 同 Tag 幂等/异 SHA 拒绝；[ ] 崩溃恢复后四状态一致；[ ] production 资产零变化。

### M4 正式入口启用

- **目标**：新正式客户端指向 production；开发继续 development。
- **前置**：M3 全绿。
- **改动面**：构建配置默认入口切到 production；旧入口保留。
- **验收**：[ ] 正式客户端只读 production；[ ] 开发客户端只读 development；[ ] 旧客户端仍读 presets/delivery；[ ] 退役旧入口是独立决定，不在本阶段执行。

---

## 9. SOP（发布流程）

| 场景 | 来源 | 身份 | 目标空间 | 是否可覆盖 | 用途 |
|---|---|---|---|---|---|
| 开发快照 | 开发分支/本地 | `dev-rev-*` | development | 是（反复生成） | 开发迭代与反复下载测试 |
| 主分支测试发布 | main | 测试 Tag（隔离范围） | testing | Tag 不可变、资产可重复发布 | 真实验收发布链，不污染正式 |
| 正式发布 | main | `preset-v*`/`slicer-v*` Tag | production | 否 | 正式用户消费 |

- 开发快照不推进正式序号、不写 production。
- 测试发布跑真实代码但写 testing，正式数据源不指向 testing。
- 正式 Tag 不可覆盖；同 Tag 异 SHA 必须被拒。
- 旧 `presets/delivery/` 不参与以上任何流程。

---

## 10. 验收清单与证据索引

### 10.1 现状核查表（本文基线）

| 结论 | 证据 |
|---|---|
| 旧 bootstrap 指向 `presets/delivery/source.json` | `workbench/bootstrap.json:2-3` |
| 旧 filesRoot 为 `..`，资产 URL = `<base>/presets/<path>` | `presets/delivery/source.json:8`、`resolver.rs:300,313-323` |
| 旧端不枚举远端，按声明 + 4 固定候选解析 | `source.rs:559-594,608-609` |
| Catalog 已有 source_channel/development_revision/asset_releases/compatibility_rules | `runtime/catalog.rs:144,148,153,157` |
| assetReleases 字段存在但为空、无 sourceChannel | `presets/delivery/catalog.json:8420`、全文件 0 匹配 |
| assetReleases 不进 revision | `runtime/catalog.rs:995-997` |
| resolve_assets / gate_download 存在 | `asset_resolver.rs:108`、`asset_resolver.rs:195-199` |
| build_releases_for_publish / set_asset_releases 存在 | `asset_release.rs:167-171`、`catalog.rs:891-894` |
| 下载事务已具备 | `runtime/download_tx.rs:118,361`（execute_transaction / recover_all） |
| 兼容规则两代、能力全空 | `presets/structure-signatures.toml:20-24,40-44` |
| min_client 只判非空不比版本 | `asset_resolver.rs:103` |
| 发布器按结构签名查 rule（非 first） | `asset_release.rs:184` |
| 构建期 env 覆盖存在、无空间切换机制 | `build.rs:82-91`、`source.rs:100,107` |
| 旧 spec 三处过时 | `preset-versioning-spec.md:131,187,230` 对比 `catalog.rs:995-997`、`asset_resolver.rs:122-125` |

### 10.2 每阶段可勾选判据

见 §8 各 M 阶段的 `[ ]` 项。**不接受"编译通过"或"测试全绿"单独作为阶段完成证据**；每个判据必须指向具体文件/测试/实测记录。

### 10.3 终审检查

- [ ] 全文无 `v2`/`v3` 等代际目录名
- [ ] 三空间命名统一为 `preset-data/{production,development,testing}`
- [ ] 旧 `presets/delivery/` 未被改写（SHA 对照）
- [ ] `production/development/testing` 未被写成身份或兼容字段
- [ ] 每个 M 阶段有前置、边界、判据
- [ ] 所有引用可在代码中定位或明确标注"审计推定"
