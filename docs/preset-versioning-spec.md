# 预设版本管理体系 · 完整架构基线（Spec）

> 性质：**目标架构基线（已冻结待实施）**。本文把作者确认的八项决定、五个待决问题的处理、以及套餐/资产/兼容新规则整理为可交给本地 AI 按里程碑实施的规格。
> 取证依据：`docs/audit-preset-versioning.md`（§18 十项只读取证，2026-12-10）。本文**不改任何代码、不授权任何真发布**。
> 修订记录：2026-12-10 初版；同日按作者决定修订 —— 取消出厂预设文件、Tag 命名统一为 `preset-v*`、纳入"资产独立版本 + 按兼容性选择 + 套餐动态组合 + 统一解析器"。

---

## 0. 一句话与贯穿原则

> **资产独立版本管理、按客户端兼容性选择、套餐动态组合。**

**贯穿全架构的原则（不可违反）**：

> **任何入口都不能自己决定预设版本。** 用户在预设页单独下载、在首页点套餐下载，最终都必须经过**同一个资产解析与兼容性判断流程**。套餐只声明需要哪些资产，版本由解析器决定；下载结果记录实际使用的资产版本以便追溯。

由此推出的三条硬约束：

1. 单独下载 MKP 与套餐下载 MKP，兼容性判断和版本选择结果**必须相同**。
2. 切片器不参与兼容性判断，任何客户端都取最新版本。
3. 增加新套餐、新预设类型、修改套餐资产组合，都不需要重新设计版本管理。

---

## 1. 八项锁定决定

| # | 项目 | 最终决定 | 对架构的直接影响 |
|---|---|---|---|
| 1 | 出厂预设 | **不需要**，安装包不包含预设文件 | 首启只取 Catalog；预设一律从云端下载；无离线预设兜底 |
| 2 | Catalog | 首次启动可以获取 Catalog，预设从云端下载 | Catalog 是发现入口，不携带预设字节 |
| 3 | 正式预设版本 | **与 Git Tag 绑定**，命名 `preset-v*` | Tag 是正式身份；独立于软件 `v*` Tag |
| 4 | 开发阶段 | 本地服务器或分支源独立产生开发快照，**不消耗正式版本号** | `development` 通道；无正式 Tag |
| 5 | MKP 兼容性 | **必须判断**，自动选择客户端能使用的最新版本 | 兼容判据是版本选择的前置条件 |
| 6 | 切片器预设 | **默认使用最新版本** | 不进兼容性判据，仅校验内容 SHA |
| 7 | 套餐 | **只负责组合资产，不维护自己的预设版本** | 套餐清单只有资产引用，不含版本/副本 |
| 8 | 历史版本 | 保留 Git Tag，旧客户端仍能获取适合自己的旧预设 | 索引保留所有受支持历史版本，Tag 不可覆盖 |

**Tag 命名空间**（软件与预设分离，互不触发对方发布）：

| 用途 | 命名 | 示例 |
|---|---|---|
| 客户端软件 | `v<客户端版本>` | `v0.19.1`、`v0.21.1` |
| MKP 正式预设 | `preset-v<客户端基准>.<系列序号>` | `preset-v0.19.1.0`、`preset-v0.19.1.8`、`preset-v0.21.1.0` |
| 切片器正式预设 | `slicer-v<独立序号>` | `slicer-v1`、`slicer-v2`、`slicer-v3` |
| 开发快照 | **不建正式 Tag**，只写开发修订标识 | `dev-rev-<摘要前缀>` |

---

## 2. 五个待决问题的处理（回写审计）

| # | 原待决问题 | 最终处理 |
|---|---|---|
| ① | `based_on` 是否按渠道分叉 | **保留渠道隔离**：正式源同号异构 → `Inconsistent`；开发源同修订换新内容 → 正常 `Outdated`。先改 `docs/PRESET-UPDATE-SPEC.md` 状态表。 |
| ② | 兼容性真值放哪里 | **保留单一真值，扩展现有结构规则体系**：`presets/structure-signatures.toml` 扩为 schema/capability 表，不新建第二张能力表。 |
| ③ | 预设 Tag 与软件 Tag 闸冲突 | **单独设计预设 Tag 规则**：`preset-v*` / `slicer-v*` 不复用 `pre-push` 闸⑤的 `v<package.json version>` 名字校验；ruleset 增独立保护规则。 |
| ④ | 是否需要出厂预设文件 | **取消**：安装包不含预设文件。Spec 原 §8 出厂预设章节整体移除；`baseline-local/` 仍只作用户文件原文镜像，与出厂无关。 |
| ⑤ | `PresetReleaseId` 与 `publishSerial` | **以预设 Tag 作为正式版本身份**；`publishSerial` 的处理见 §4.5（结论：退为审计/展示量，不参与版本选择与兼容判定）。 |

---

## 3. 资产模型

### 3.1 两类独立资产

| 资产 | 版本管理方式 | 兼容性 | 选择规则 |
|---|---|---|---|
| **MKP 预设** | 按客户端版本系列独立演进（如 `0.19.1.8`、`0.21.1.0`） | 必须判断：结构版本 + 必需能力；新客户端可读旧结构，旧客户端拒绝不认识的新结构 | 在兼容候选中选**系列发布序号最大**的一份 |
| **切片器预设** | 独立序号（S1/S2/S3…），与客户端版本无关 | 不判断（兼容性足够强），只做内容 SHA 完整性校验 | 取**序号最新**的一份 |

两类资产各自发布、各自 Tag、各自索引，**不共享版本号**。

### 3.2 资产身份定义

| 身份 | 语义 | 示例 | 真值落点 |
|---|---|---|---|
| `ClientVersion` | 客户端软件版本，只 `x.y.z` / `x.y.z-preview.N`，**没有 `-dev`**（AGENTS.md §4.5） | `0.19.1`、`0.21.1` | `src-tauri/Cargo.toml version` |
| `AssetKey` | 资产标识（机器/版本组合或切片器档标识） | `A1_MINI-fast`、`slicer-core` | Catalog `files[].machine_id/version_id` / 切片器条目 |
| `ReleaseTag` | 一次正式发布的不可变身份 | `preset-v0.19.1.8` | Git Tag，指向完整快照提交 |
| `ReleaseVersion` | Tag 中的可读版本号 | `0.19.1.8`（MKP）、`3`（切片器） | Catalog 发布索引 |
| `SourceChannel` | `official` / `development`，**由数据源显式声明** | `official` | Catalog / 数据源响应字段；客户端不靠 IP / URL / 分支猜 |
| `ContentDigest` | 内容 SHA-256，证明实际文件字节 | — | `CatalogFile.sha256` + `content/<sha>.toml` |
| `Compatibility` | 结构版本 + 必需能力；客户端版本提示仅快速筛选 | `schemaVersion:3, requiredCapabilities:[...]` | 扩展后的结构规则表 + 发布索引 |

### 3.3 版本关系实例（验收基线）

| 时间 | MKP 预设 | 切片器预设 |
|---|---|---|
| 软件 `0.19.1` 发布 | `0.19.1.0`（初始） | S1 |
| 后续预设更新 | `0.19.1.8` | S2 |
| 软件 `0.21.1` 发布 | `0.21.1.0`（结构不兼容旧客户端） | S3 |

解析结果（**这是验收必须逐字满足的场景**）：

| 客户端 | 解析出的 MKP | 解析出的切片器 | 理由 |
|---|---|---|---|
| `0.19.1`（旧） | `0.19.1.8` | **S3**（最新） | `0.21.1.0` 结构不兼容 → 排除；同系列取最大兼容序号；切片器不判兼容 |
| `0.21.1`（新） | `0.21.1.0` | **S3**（最新） | 新结构受支持 → 取最新系列版本；切片器同上 |

旧客户端不会因新版发布失去可用 MKP；新客户端自动获取适合自己的 MKP；两者都拿到**相同的最新切片器**。

### 3.4 套餐清单（Bundle）

套餐**不是**一份预设，也不保存任何预设副本。它只是一张资产声明：

```text
Bundle {
  id, name,
  assets: [
    { kind: "mkp",    assetKey: "A1_MINI-fast" },
    { kind: "slicer", assetKey: "slicer-core" }
  ]
}
```

**禁止出现**在套餐清单里的字段：预设版本号、Tag、SHA、文件字节、"锁定某次发布"的时间或序号。套餐可以有自己的展示 id/name，但**没有预设版本**。

套餐下载流程 = 对 `assets[]` 每一项调用统一解析器 → 得到每项的实际版本与 SHA → 逐项走下载事务 → 记录本次解析结果。

---

## 4. 数据结构冻结

### 4.1 `Catalog` 扩展字段（在现有 `Catalog` 上扩展，不建平行系统）

> 全部 `#[serde(default)]`，老目录可读。是否进 `revision_of` 按 §4.6。

| 字段 | 类型 | 语义 | 进 revision |
|---|---|---|---|
| `sourceChannel` | `Option<String>` | `official` / `development`，数据源显式声明 | 否 |
| `developmentRevision` | `Option<String>` | 开发快照修订标识（摘要前缀），仅开发通道有 | 否 |
| `assetReleases` | `Vec<AssetRelease>` | 所有受支持正式发布的索引（MKP + 切片器） | 是（内容索引变化即目录内容变化） |
| `bundles` | 现有字段 | 资产声明清单（§3.4），本就进 `revision_of` | 是（沿用现状） |
| `compatibilityRules` | `Option<...>` | 从结构规则表派生的 schema/capability 声明，随目录下发供客户端判定 | 是 |

**不新增** `presetReleaseId` 顶层字段——正式身份就是 `AssetRelease.tag`（见 §4.5 结论）。

### 4.2 `AssetRelease`（发布索引条目）

| 字段 | 类型 | 语义 |
|---|---|---|
| `assetKind` | `mkp` / `slicer` | 资产类型，决定选择规则 |
| `assetKey` | `String` | 资产标识 |
| `tag` | `String` | 正式身份：`preset-v…` / `slicer-v…` |
| `commitSha` | `String` | Tag 对应提交身份（可追溯） |
| `version` | `String` | 可读版本号（`0.19.1.8` / `3`） |
| `baseClientVersion` | `Option<String>` | 仅 MKP：所属客户端系列（快速筛选用） |
| `compatibility` | `Option<Compatibility>` | 仅 MKP：结构版本 + 必需能力 |
| `sha256` | `String` | 发布内容摘要（可信字节） |
| `status` | `active / withdrawn` | 撤回版本不参与推荐，但保留历史 |
| `publishedAt` | `String` | 正式发布时间（展示，不参与判定） |

索引由发布事务从 Git Tag 生成；客户端只读索引，**不在运行时枚举 Git Tag**。

### 4.3 兼容性声明（扩展现有 `structure-signatures.toml` 为单一真值）

现状：两代规则 `cb1080919d39b2bd → minClient 0.0.1`、`2242174c52e8a9b6 → minClient 0.0.6`。扩展每项：

| 字段 | 语义 | 角色 |
|---|---|---|
| `signature` | 结构签名（现有） | 快速筛选 |
| `minClient` | 最低正式客户端（现有） | **仅快速筛选**，不参与最终判定 |
| `schemaVersion` | 结构版本（新增） | **最终判据** |
| `requiredCapabilities` | 必需能力列表（新增） | **最终判据** |

客户端构建时声明 `supportedSchemas`（结构版本集合）与 `capabilities`（能力集合），由代码与结构规则共同维护，不由用户填写。判定顺序：先 `minClient`/签名筛掉明显不可用者 → 再按 `schemaVersion` + `requiredCapabilities` 作最终判定 → 输出六档兼容结果之一（§5.3）。

### 4.4 渠道规则

- `sourceChannel` 必须由数据源**显式声明**：正式源 `official`；本地测试服务用 `--channel development` 声明 `development`。
- 客户端**不得**通过 `127.0.0.1`、URL 形态、分支名推断渠道。
- 开发快照有 `developmentRevision`，**无**正式 `tag`；正式发布有 `tag`，**无** `developmentRevision`。
- 同号异构按渠道分叉（决定①）：`official` 同号不同 SHA → `Inconsistent`；`development` 同修订换内容 → 正常 `Outdated`。

### 4.5 `publishSerial` 的处置结论

**结论：不再是版本身份，退为审计/展示量；本阶段保留字段，不参与版本选择、兼容判定、用户可见界面。**

理由与边界：

- 正式身份由 `preset-v*` / `slicer-v*` Tag 唯一承担（决定③、待决⑤）；MKP 系列版本从 `baseClientVersion + 系列序号` 得出，不从全局号派生。
- 现有 `publish_tx.rs:748-769`（唯一分配点）与 `delivery.rs:2002`（账本写入）是成熟资产，**本阶段保留不动**，避免一次性改动发布内核与 verify 链；但它的值只留在发布账本与 `Catalog.publish_serial` 里供内部一致性检查（账本 ↔ catalog 同代），**解析器与兼容判据不得读取它**。
- 不得出现两套序号真值：任何"这是第几版"的用户可见表述只来自 Tag 中的版本号；`publishSerial` 不显示、不参与比较。
- 后续里程碑可视需要彻底移除字段；本基线不要求，也不因此改动现有发布闸。

### 4.6 `revision_of` 归类规则

沿用现状（审计项 1）：`bundles` 本就进 `revision_of`，因为资产声明是目录内容；`assetReleases` 作为内容索引同样进；`publishedAt / catalogId / publishSerial / structureSignature / sourceChannel / developmentRevision / tag / commitSha` 均是"关于发布的元数据"而非内容，**不进** `revision_of`。

**重要语义**：Catalog 的 `revision` 变化（例如索引新增一条发布）**不等于**"某个预设有了新版本"。是否"有新版本"由统一解析器按资产逐个判定（对应现有 `Unchanged` 状态：发布前进了但这份字节没变）。

### 4.7 下载记录扩展（追溯实际使用的资产版本）

下载记录（`[mkp_source]` 尾部记录与 `run/provenance.json` 运行索引）新增：

| 字段 | 语义 |
|---|---|
| `sourceChannel` | 实际下载的渠道 |
| `releaseTag` | 实际使用的正式 Tag（开发快照记 `developmentRevision`） |
| `releaseVersion` | 实际使用的资产版本号 |
| `assetKind` / `assetKey` | 资产身份 |
| `contentDigest` | 本次字节 SHA |

套餐下载时对 `assets[]` 每一项各记一条，便于回答"这次套餐实际用了哪个版本的 MKP 和切片器"。

---

## 5. 统一资产解析器（架构核心）

### 5.1 契约

```text
resolveAssets(input) -> Resolution[]
  input:
    clientVersion          客户端版本
    clientCapabilities     支持的 schemaVersion 集合 + 能力集合
    sourceChannel          official / development（数据源声明）
    catalog                Catalog（assetReleases + compatibilityRules）
    requests               AssetRequest[]（每项 assetKind + assetKey）
                            —— 单独下载传一项；套餐下载传全部资产项
  output (每项一个 Resolution):
    assetKind, assetKey
    chosenRelease          选中的 AssetRelease（tag + version + sha256）
    compatibility          Compatible / CompatibleWithMigration / …（§5.3）
    reason                 未选中或拒绝的原因码
    resolvedAt             解析时刻（审计用）
```

### 5.2 选择规则（按顺序执行，不得跳步）

1. **通道过滤**：只保留与 `sourceChannel` 一致的发布；开发通道不读正式 Tag，正式通道不读开发快照。
2. **资产过滤**：按 `assetKind` + `assetKey` 取候选。
3. **状态过滤**：排除 `withdrawn` / `invalid`。
4. **MKP 快速筛选**：`baseClientVersion` / `minClient` / 结构签名只用于缩小候选，**不作为最终判据**（决定①）。
5. **MKP 最终判据**：对候选逐个做 `schemaVersion` + `requiredCapabilities` 判定，只保留 `Compatible` / `CompatibleWithMigration`。
6. **MKP 排序**：在兼容候选中按**系列发布序号**取最大（版本号第四段），**不按 `publishSerial`、不按时间、不按全仓库最新 Tag**。
7. **切片器**：跳过 4–6，直接取序号最新的一份。
8. **无候选**：返回明确原因（`UnsupportedSchema` / `MissingCapability` / `NoCompatibleRelease`），**绝不拿不兼容预设凑数**。

### 5.3 六档兼容结果

| 结果 | 含义 | 用户侧动作 |
|---|---|---|
| `Compatible` | 完全兼容 | 允许下载、使用 |
| `CompatibleWithMigration` | 需安全迁移 | 迁移后允许使用 |
| `UnsupportedSchema` | 不支持的结构版本 | 提示更新客户端，保留本地可用预设 |
| `MissingCapability` | 缺少必需能力 | 提示更新客户端，保留本地可用预设 |
| `InvalidDeclaration` | 兼容声明无效 | 禁止使用 |
| `InvalidContent` | 文件结构或内容错误 | 禁止使用 |

### 5.4 单一入口约束（防止入口各判一套）

- 解析器只在一个模块实现一次；预设页单独下载、首页套餐下载都调用它，只是 `requests` 长度不同。
- 禁止在页面组件、下载命令、套餐逻辑里再写版本比较或兼容判断——与 AGENTS.md §6.6"状态只有两个出口"同理：**版本选择只有一个出口**。
- 解析结果写入下载记录（§4.7），因此"单独下载"与"套餐下载"的追溯记录格式一致，可直接比对。
- 验收时以同一组输入分别走两个入口，**逐字段比对 `Resolution[]` 必须完全一致**。

### 5.5 错误与降级

- Catalog 索引读取失败：保留本地已可用预设，提示"暂时无法连接数据源"，**不进入 `Inconsistent`**。
- 兼容声明缺失/损坏：`InvalidDeclaration`，禁止下载，不猜。
- 不兼容：不提交、不下载、不替换；本地有可用预设时保留并提示更新客户端。

---

## 6. 模块设计

### 模块 A · 开发与正式发布体系（解决"云端数据异常"）

**职责**：开发数据不污染正式历史；正式预设以 Tag 为身份。

- 本地测试服务 `scripts/preset-test-server/server.mjs` 增 `--channel development`，响应中显式声明 `sourceChannel=development` + `developmentRevision`；保留 `--bump-serial` 作为过渡手段，但不再是渠道判据。
- 开发期间反复生成、下载、修改：每次生成新摘要与新 `developmentRevision`；同一修订不允许对应不同内容（内容寻址 SHA 校验）。
- 开发快照**不消耗正式 Tag**；分支合并到主分支**不自动消耗**正式预设版本。
- 正式发布事务：以主分支最终内容为唯一依据 → 生成不可变快照 → 建 `preset-v*` / `slicer-v*` Tag → 校验 Tag 内容与索引声明一致 → 更新 `assetReleases` → 标记完成。
- 同一正式 Tag 不允许对应不同内容；同名异指拒绝（复用 `release/seal.rs:62-88` 的"同名 tag 指向不同提交则拒绝"判据）；Tag 建后不可移动、不可覆盖；修复发新版本。
- 渠道分叉落地：正式源同号异构 → `Inconsistent`；开发源同修订换内容 → 正常 `Outdated`。这就是截图那次异常在架构上的解决。
- **授权边界**：Tag 创建/推送、`presets publish`、`npm run ship` 一律需**当次明确授权**；`--dry-run` 零写入可自由演练。

### 模块 B · 客户端兼容性与历史版本（解决"版本兼容"）

**职责**：任何客户端都能找到自己可用的最新预设，且不误用不兼容内容。

- 新客户端读旧预设：`Compatible` / `CompatibleWithMigration` 时允许；迁移规则必须显式定义，不能静默丢失会改变行为的重要配置。
- 旧客户端读新结构：`schemaVersion` / `requiredCapabilities` 任一不满足 → `UnsupportedSchema` / `MissingCapability`，拒绝下载与应用，提示更新客户端，保留本地可用预设。
- 自动发现：客户端读 Catalog `assetReleases`（发布时由 Tag 生成）→ 走统一解析器 → 取最新兼容版本；不枚举 Git Tag、不选全仓库最新。
- 找不到兼容版本：本地有预设 → "暂时没有找到适用于当前客户端的更新，当前预设仍可继续使用"；本地也没有 → "没有找到适用于当前客户端的预设，请检查网络或更新客户端"。
- 旧客户端停止维护后：`preset-v0.19.1.*` Tag 长期保留，索引继续收录，旧客户端仍能下载最后兼容版本（如 `0.19.1.8`）；撤回版本标 `withdrawn` 但不删 Tag。
- 未知且必要的字段不得静默忽略（复用 MKP `deny_unknown_fields` 的现成语义，接进 `InvalidContent` / `MissingCapability`）。

### 模块 C · 套餐资产解析（解决"套餐版本混乱"）

**职责**：套餐只组合，不决定版本。

- 套餐清单只有资产引用（§3.4），无版本、无副本、无锁。
- 首页点套餐下载：把 `assets[]` 交给统一解析器（§5），与预设页单独下载走**同一个函数**。
- MKP 项按客户端兼容性解析（模块 B 的规则）；切片器项取最新版本。
- 下载结果逐项记录实际使用的 Tag / 版本 / SHA（§4.7），可追溯"这次套餐用了什么"。
- 新增套餐、新预设类型、改资产组合：只改清单声明，不改版本管理逻辑。

---

## 7. 状态机与流程

### 7.1 开发生成流程

```mermaid
flowchart TD
  A[开发者修改 presets 源] --> B[presets generate]
  B --> C[本地测试服务 --channel development]
  C --> D[生成 developmentRevision 与内容摘要]
  D --> E[以 Catalog 相同形状端出 sourceChannel=development]
  E --> F[客户端解析: 开发通道快照]
  F --> G[反复下载/修改/验证]
  G -->|不推进正式 Tag| D
```

### 7.2 正式发布流程

```mermaid
flowchart TD
  A[主分支合并后的最终内容] --> B[正式发布事务 --confirm]
  B --> C{内容相对上一 Tag 有变化?}
  C -->|否| Z[零写入, 不推进, 不留 commit]
  C -->|是| D[生成不可变快照: catalog + manifest + 文件 + 兼容声明]
  D --> E[创建 preset-v* / slicer-v* Tag 指向快照提交]
  E --> F{同名 Tag 指向不同提交?}
  F -->|是| X[拒绝发布]
  F -->|否| G[校验 Tag 内容与索引声明一致]
  G --> H[更新 assetReleases 索引, status=active]
  H --> I[客户端可发现新版本]
```

### 7.3 客户端检查流程

```mermaid
flowchart TD
  A[读取客户端版本与能力] --> B[获取 Catalog 与 assetReleases]
  B --> C{读取成功?}
  C -->|否| D[保留本地可用预设, 提示数据源不可用]
  C -->|是| E[按通道与资产过滤候选]
  E --> F[统一解析器逐资产判定]
  F --> G{有兼容候选?}
  G -->|否| H[提示更新客户端 / 无可用预设]
  G -->|是| I[取最新兼容版本, 显示更新信息]
  I --> J[用户确认下载]
```

### 7.4 兼容版本选择状态机

```mermaid
stateDiagram-v2
  [*] --> 候选收集
  候选收集 --> 通道过滤: sourceChannel 匹配
  通道过滤 --> 状态过滤: 排除 withdrawn/invalid
  状态过滤 --> 快速筛选: minClient/签名 (仅缩小范围)
  快速筛选 --> 结构判定: schemaVersion
  结构判定 --> 能力判定: requiredCapabilities
  能力判定 --> Compatible: 全部满足
  结构判定 --> UnsupportedSchema: 结构版本不支持
  能力判定 --> MissingCapability: 缺少必需能力
  能力判定 --> CompatibleWithMigration: 需安全迁移
  Compatible --> 取最大系列序号
  CompatibleWithMigration --> 取最大系列序号
  取最大系列序号 --> [*]
  UnsupportedSchema --> 拒绝并提示更新客户端
  MissingCapability --> 拒绝并提示更新客户端
  拒绝并提示更新客户端 --> [*]
```

> 切片器资产不进入上述状态机，直接走到"取最新序号"。

### 7.5 单独下载流程

```mermaid
flowchart TD
  A[预设页点下载/更新] --> B[构造 AssetRequest 单项]
  B --> C[统一资产解析器]
  C --> D{解析成功且兼容?}
  D -->|否| E[不下载, 按原因提示]
  D -->|是| F[下载事务: 目标确认→下载→SHA/兼容校验→目标复核→提交→确认]
  F --> G[写来源记录: tag/版本/渠道/SHA]
  G --> H[状态出口 based_on / updateStatusOf 出结果]
```

### 7.6 套餐下载流程

```mermaid
flowchart TD
  A[首页点套餐下载] --> B[读取套餐资产声明 assets]
  B --> C[对每项构造 AssetRequest]
  C --> D[统一资产解析器]
  D --> E[MKP 项: 按兼容性选最新兼容版本]
  D --> F[切片器项: 选最新版本]
  E --> G[下载事务逐项执行]
  F --> G
  G --> H[逐项记录实际资产版本]
  H --> I[完成: 与单独下载结果一致]
```

---

## 8. 验收场景

沿用审计的 M1–M7，并补入套餐与渠道场景。以下每条都必须可自动化或可手工复现。

| 编号 | 场景 | 预期 |
|---|---|---|
| M1 | 版本身份 | 软件 `v*` 与预设 `preset-v*` 分开；Tag 指向完整快照；同一 Tag 不允许不同内容；开发修订不进正式号 |
| M2 | 开发源 | `--channel development` 显式声明；反复生成不推进正式 Tag；同修订换内容被拒；开发与正式共用同一套 Catalog/DTO/下载协议 |
| M3 | 历史 Tag | 可按 `preset-v0.19.1.8` 取回历史；旧客户端系列最后有效版本可见；停止维护不影响获取 |
| M4 | 兼容性 8 项 | 新客户端读旧结构通过或迁移；旧客户端读新结构拒绝；缺可选字段用默认值；缺必要字段拒绝；语义变化必须迁移；未声明能力不直接用；无法判断则拒绝 |
| M5 | 旧客户端保障 | 不升级也有可用预设；远端不可用保留本地预设；旧客户端拿最后兼容 MKP + 最新切片器 |
| M6 | 下载事务 | 失败不破坏旧文件；SHA 不符不提交；不兼容不提交；崩溃可恢复；文件与来源记录一致；不同来源同名不串 |
| M7 | 正式发布幂等 | main 有 `.8`，开发分支产生 20 次修订，PR 合并后 main 仍 `.8`，正式发布才 `.9`；重复事务不重复推进；并发串行 |
| **S1** | **0.19.1 / 0.21.1 并存** | 旧客户端：MKP `0.19.1.8` + 切片器 S3；新客户端：MKP `0.21.1.0` + 切片器 S3；切片器版本两者相同 |
| **S2** | **套餐 = 单独下载** | 同一客户端、同一 Catalog，套餐下载与单独下载的 `Resolution[]` 逐字段一致；下载记录都含实际资产版本 |
| **S3** | **云端数据异常消失** | 开发源同修订换新内容 → 正常 `Outdated`（可更新）；正式源同号异构 → `Inconsistent`（异常），两者状态不同 |
| **S4** | **Tag 不可变** | 对已存在 `preset-v0.19.1.8` 用不同内容发布 → 拒绝；撤回版本标 `withdrawn` 但 Tag 仍在 |
| **S5** | **无兼容版本** | `0.19.1` 面对只有 `0.21.1.0` 的远端 → 提示更新客户端；本地有预设时不被清除 |
| **S6** | **套餐增改不重设计** | 新增一个套餐 / 新增切片器资产 / 改套餐资产组合，只改清单声明，解析器与版本逻辑零改动 |

**S1 的详细对照表见 §3.3**，它是整份 Spec 最重要的验收基线。

---

## 9. 风险与回滚口径

| 风险 | 缓解 |
|---|---|
| 一次性大改造 | 按 §里程碑分阶段；每阶段可回退；复用现有 Catalog / 发布事务 / Tag 原语，不建平行系统 |
| 两套序号真值 | `publishSerial` 退为审计量，解析器与界面都不读；版本只来自 Tag |
| 两个下载入口各判一套 | 统一解析器唯一实现，`Resolution[]` 可比对；禁止页面层再判版本 |
| 状态乱 | 先改 `docs/PRESET-UPDATE-SPEC.md` 表，再改 `based_on` / `updateStatusOf` 两个出口（AGENTS.md §6.6） |
| 发布误操作 | 真发布当次授权；`--dry-run` 演练；Tag 命名与保护单独设计；失败保留现场 |
| 文案违规 | 用户可见文案走四语文案表 + `messages.toml`；遵守 `docs/COPY-STYLE.md`；本基线只定义语义 |

**回滚**：每阶段走分支 + PR（AGENTS.md §5.6）；生成物不提交测试残留，必要时 `git restore`；真发布失败保留现场，不放宽闸门。

---

## 10. 边界

- 本基线是**设计冻结**，不授权代码改动、不授权真发布；任何 Tag 创建 / 推送 / `presets publish` / `npm run ship` 仍需当次明确许可。
- 状态出口仍只有两个：后端 `runtime::local::based_on`、前端 `updateStatusOf`；本轮只引用，不改状态表。
- 用户可见文案口径沿用 `docs/COPY-STYLE.md`，本轮只定义语义不写具体文案键。
- 取证事实见 `docs/audit-preset-versioning.md`；本文所有"结论/决定"以作者定案为准，证据不被推翻。
