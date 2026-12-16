# 预设兼容契约：谁说什么算数

> 一句话：**发布方声明需求，客户端声明能力，后端把两者比一次。**
> 谁也不能替对方说话。

## 1. 责任边界

| 内容 | 负责方 | 可信来源 |
| --- | --- | --- |
| 客户端版本 | 构建系统 | `Cargo.toml` ← `version.toml` |
| 构建类型（DEV / 安装版 / 绿色版） | 构建入口 | `MKPSE_BUILD_KIND` 编译期注入 |
| 能解析哪些字段 | 客户端代码 | `TomlConfig` 序列化反射（`parsed_fields`） |
| 参数页能编辑哪些 | 客户端代码 | 随包 `catalog.generated.json` 的注册表 |
| 后处理实际消费哪些 | 客户端代码 | `CONSUMED_VERIFIED` + 改值→IR 用例 |
| 预设要求什么 | 发布方 | `AssetRelease` 的兼容声明（M2） |
| 当前版本声明是什么 | 身份当前版本属性 | 精确匹配该版本发布声明生成的兼容约束快照；版本变了整套替换，同版本只补空；客户端升级只重判不改写 |
| 现在兼不兼容 | 后端判定器 | 当前客户端能力 + 冻结声明，实时重算 |

**禁止**：发布方在 `presets/` 里登记“某个客户端版本认识哪些字段”。旧的
`structure-signatures.toml` 的 `clientFields` 就是这件事，已退役。

## 1.5 三层分离：版本发现 / 兼容性判断 / 执行能力（2026-12-16）

- **版本发现**：回答云端有没有更新的版本（`UpdateState.none / available / blocked` 的事实部分；最新候选版本由后端解析结果 `latestVersion` 给出，不因不兼容而隐藏）。
- **兼容性判断**：后端 `asset_resolver` 对最新候选与当前客户端给出 `latestCompat` / `latestReason` / 要求范围（`latestMinClient`、`latestMaxClientExclusive`、`latestTargets`）与最后兼容版本 `lastCompatibleVersion`。
- **执行能力**：前端 `UpdateAction` 由状态统一派生：`none` / `update` / `download-compatible` / `disabled`；按钮只是呈现。**保留 `fallbackBlockedBy` 保护，不删除**。
- `blocked` 时列表操作列与详情只显示一颗灰色禁用的「更新」；详情显示「有更新，但最新版本不兼容当前客户端」、具体阻塞原因、完整 SemVer 的兼容性要求（如 `0.0.20-preview.7 ～ 0.0.20-preview.9`）、兼容版本（最后兼容版本；没有则「没有可下载的兼容版本」）与发布范围。
- 「更新到兼容版本」入口只在本地版本**严格低于**最后兼容版本、且后端验证过最后兼容版本时出现在详情；本地版本等于/高于最后兼容版本、本地版本未知或没有可用兼容版本时不显示。列表操作列不出现兼容版本入口。
- 详情更新信息不显示重复的当前客户端、总判定、数据结构诊断（schema/能力/字段）、当前可下载与文件生成（文件生成在下载/更新历史里）；阻塞原因不再重复当前客户端版本。
- 列表、云端详情、本地详情、右键菜单共用同一派生结果；本地行右侧仍只有使用/在用。
- 发布范围按当前客户端渠道展示：正式版显示正式范围（`minClient` / `maxClientExclusive`）；dev 或测试版（版本号含 `-preview.`）显示结构规则登记的 `previewMinClient` / `previewMaxClientExclusive`，缺省回退正式范围。preview 范围字段只做展示，不参与兼容判定。
- `previewMinClient` / `previewMaxClientExclusive` 必须随交付目录与随包目录一起下发，不能在「旧端兼容投影」里剔除。`v0.0.18` 的 `Catalog` 既没有 `deny_unknown_fields`，也没有 `compatibilityRules` 字段（严格拒收只发生在 `presetdata/assets.rs` 的 `Asset`），所以这两个字段不会让旧端拒收整份目录；工作台投影与 `scripts/check-catalog-compat.mjs` 都必须守住这一点。
- 客户端构建标签细分：正式安装版 / 正式绿色版 / 测试安装版 / 测试绿色版 / DEV 开发版，由 `buildKind` 与版本号是否 `-preview.` 统一派生。

## 2. 能力的四个集合

| 集合 | 含义 | 来源 | 不包含什么 |
| --- | --- | --- | --- |
| `parsed` | 能解析（不报未知键） | `preset::model::parsed_fields()` | 不代表能编辑、能消费 |
| `editable` | 参数页能改 | 注册表 `key` 的 `section.tomlKey` | 不代表后处理会读 |
| `consumed` | 后处理读它 | 见下节三级 | 不代表能编辑 |
| `projected` | 能识别、不可完整处理 | 旧端投影（当前为空） | 不是“兼容” |

`editable` 与 `parsed` 的键口径必须一致：注册表的 `key` 是参数路径
（`toolhead.offset.x`），TOML 键是 `tomlKey`（`offset_x`），能力清单统一用
`section.tomlKey`（`toolhead.offset_x`）。

## 3. 消费的三级证据

| 级别 | 含义 | 允许怎么展示 |
| --- | --- | --- |
| `unconsumed` | 解析得到，但后处理没有消费声明 | 「未消费」 |
| `declared` | 注册表里有，按约定会被读，**没有改值验证** | 「已登记（未验证）」 |
| `verified` | 有「改值 → IR 变化」的测试证据 | 「已验证」 |

规则：**没进 `CONSUMED_VERIFIED` 的一律不许标 `verified`**，`capability` 模块的
测试会拦。M1 覆盖 20 条核心参数；其余如实标 `declared`，以后逐步加用例。

## 4. 契约哈希

六个集合 + 版本 + 构建类型规范化后取 SHA-256（`CapabilityManifest.contract_hash`）。

- 回答“两份能力清单是不是同一份”；
- **不回答**“谁更新”（先后只看版本号）；
- 下载流水冻结它，用来判断“这份文件是哪个能力面下的客户端下的”。

## 5. 精确版本匹配与旧数据

兼容快照归稳定身份的当前版本属性（见 [`PRESET-IDENTITY-SPEC.md`](PRESET-IDENTITY-SPEC.md)）：

- 只按**精确版本身份**匹配发布声明（云端原文 SHA 优先，其次资产键 + 精确版本号 / Tag，
  或开发快照身份）；多条同时命中或找不到 ⇒ 不猜，保持 `unknown`（`missing=["compatibilitySnapshot"]`），
  **绝不按资产键取当前最新规则顶替旧版本**。
- 旧文件 / 旧下载记录**不删除、不覆盖**；身份对账时若旧属性为空且文件尾最新版本能精确
  匹配到当前目录某条发布声明，可补全该快照；匹配不到仍保持 unknown。
- 版本变了（本地更新 / 重新下载接受新版）：整套替换当前版本属性；新版本没有精确声明就
  置空，不沿用旧版本快照。同版本下已有非空快照保留，只补空字段。
- 旧下载流水的 `compatibility` 字段只保留反序列化兼容；新下载流水不再写它，也不作为
  运行期兼容结论的来源。

## 6. 当前实现状态（M1）

- `crates/preset/src/model.rs`：`TomlConfig` / `ToolheadConfig` / `WipingConfig` 加
  `Serialize`，`parsed_fields()` 从结构体反射键名；测试覆盖顶层与 section、serde
  rename（`MKP_retract`）、默认值、未知键拒绝。
- `src-tauri/src/runtime/capability.rs`：四集 + 消费三级 + `contract_hash`，进程内算一次。
- `src-tauri/src/runtime/client_identity.rs`：`ClientIdentity` 带 `capabilities`，
  `get_client_identity` 一并返回。
- `asset_resolver::CAPABILITIES`：已实现能力清单的唯一来源（当前为空）。

M2 起把发布声明搬进 `AssetRelease` 并新增四段判定；M5 删掉前端 `compatOf` 与旧文案。

## 7. 当前实现状态（M2 · M3）

**M2 声明与判定**

- `AssetRelease` 自带 `clientVersionRange` / `requiredStructureSignature`；判定优先读它，缺了才退目录规则并标 `declaredFrom = catalogRule`（正式发布的声明源仍待 M5）。
- `compat::judge` 是唯一判定：版本 / schema / 能力 / 字段四段独立，结果 `{ pass, reason, missing }`；`asset_resolver` 只做结果映射。
- 发布自洽（`requiredFields` 必须在发布 manifest 里）⇒ 缺则 `InvalidDeclaration`；
  客户端能力（`requiredFields` 必须在 `capability::manifest().parsed` 的末段里）⇒ 缺则 `MissingCapability` 并点名。
- 旧 `clientFields` / `ClientFieldProfile` / `judge_fields` 全仓退役（规则源、目录产物、审计、前端参数能力都不再用）。

**M3 下载事务**

- 契约哈希 `contract_hash` 规范化：能力 / 版本名单 / 必需字段排序去重后取 SHA-256；
  重排或重复不改变哈希，改任何一格都变。
- 冻结的是**声明**（范围 / schema / 能力 / 字段 / 签名 / 哈希），不是兼容结论；
  客户端升级后用 `compat::judge_snapshot_now` 对同一快照重判，快照与哈希一字不改。
  快照的归属从下载流水改为稳定身份的当前版本属性（`runtime::identity`）。
- 流水身份：`clientVersion` + `clientBuildKind`（dev / installed / portable）+ `buildFingerprint`
  全部由编译期显式声明；同一路径重复下载只追加、不覆盖（`append` 按 id 幂等）。
- 文件关联：下载写 `[mkp_source.download]` 块（`record_id` / `client_version` / `client_build` / `at`），
  文件改名或搬走后仍按 `record_id` 找回那一次事务；`situation` 只读视图带当前兼容结论 `compat`。
- 旧记录（`Derived` / `Migrated`）不在新事务的写入路径上：新下载只追加 `Transaction`，
  失败回滚只撤本次 id；旧流水不迁移、不删除。

## 8. M4 现状（兼容结论进 DTO、更新与兼容分离）

- `LocalSituationDto.compat`（`compat::CompatVerdict`）随本地预设 DTO 返回：四段各自
  `pass / reason / missing` + 合成 `compatible`；前端 `PresetTable` 与 `presetDetailModel`
  只翻这段结论，`compatOf`（前端自比版本）已删除。
- `PresetCompatSnapshot` 契约补 `declaredFrom` / `contractHash`，与后端字段对齐。
- `updateStatusOf` 不再用 `fallbackBlockedBy` 改写更新状态文案：兼容只停操作（action=none）
  并给 `why`（阻塞版本与实际下载版本），更新状态仍由 `basedOn` 决定。
- `based_on` / `judge_against` 不再读会被覆盖的 `run/provenance.json`：来源身份与来路只认
  文件尾 `[mkp_source]`；旧账仅剩 `get_local_preset_files` DTO 的展示字段在用（退役留给 M5）。

## 9. M6 收尾口径（字段键、生成时间、四语显示）

- **字段能力键**：参数页的 `ParamDef.key` 是内部主键（`toolhead.offset.x`），能力判定必须用
  `ParamDef.meta.tomlKey` 或注册表 `tomlKey`（`offset_x`）。`fieldInRelease` /
  `knownByClient` 不再用点号末段猜键名；X/Y/Z 是三个独立字段，不再共用 `offset` 路径末段。
  A–G 的 `requiresClientVersion` 仍按发布声明锁定，文件真实缺键仍直接置灰。
- **development 生成时间**：`make-development-snapshot.mjs` 是唯一生成事务。它在生成时取一个
  `generatedAt`，盖进所有 development 预设字节头，并同步 `catalog.files` / `manifest.assets` /
  `assetReleases` 的 SHA 与 size，以及 `generatedAtByFile`。不手改预设头，不碰正式空间。
- **时间语义**：`发布时间` 是 development release 的 `publishedAt`，行上仍写短日期，悬停给
  `YYYY-MM-DD HH:mm`；`文件生成` 是生成事务写进这批字节的 `generatedAt`。两者同源不同义。
- **版本名四语**：列表里的版本名按当前界面语言从 `name / nameEn / nameTw / nameJa` 选；
  缺该语种回落中文，再回落 id。`compat` 这类无译名保持原样。
- **旧记录**：旧下载记录不迁移、不覆盖；身份对账时按精确版本匹配补全空属性，匹配不到
  保持未知；新下载 / 更新写入身份当前版本属性，详情三行由 `compat::judge_snapshot_now` 填出。

## 10. development-only 发布声明（补洞）

- development 生成事务为每个普通 `mkp_preset` 生成一条 development-only AssetRelease：
  assetKey 取 `machineId/versionId`，sourcePath 指向真实字节，SHA/size 由同一事务重算。
- 该声明**不写** `clientVersionRange` 与 `requiredStructureSignature`：范围与签名继续从目录规则
  回落，`declaredFrom = catalogRule`，不制造第二套版本真值。
- 目的只是让下载路径能冻结 CompatSnapshot 与 contractHash；它不是 `presets publish` 产物，
  也不是正式发布契约生成器。正式链路仍是独立后续里程碑。
- 普通 development 预设下载 / 更新时冻结当前版本的精确声明；旧记录通过身份对账按精确
  版本补全，匹配不到仍未知。

## 11. 内容结构探针 vs 云端发布兼容声明（2026-12-16）

这是两件事，不许互相替代：

| 判据 | 回答 | 实现 | 用途 |
| --- | --- | --- | --- |
| 内容结构探针 | 本地预设 TOML 能否被**当前客户端解析器**按结构契约读回 | `crates/preset/src/schema.rs`：`probe_preset_compat`（`Compatible / UnknownKey / MissingRequired / TypeMismatch / MissingMachine / Syntax / UnsupportedSchema`）、`preset_schema_signature`、`preset_contract_epoch` | 本地列表/更新决策判断内容结构是否兼容；不看参数值、SHA、mtime、修改历史 |
| 云端发布兼容声明 | 云端这一版发布声明要求当前客户端是否满足（版本范围 / schemaVersion / capabilities / requiredFields） | `runtime::compat::judge_snapshot_now`（基于身份 `current_version.compatibility` 冻结快照） | 详情展示、下载闸、更新阻塞与兼容版本入口 |

- 内容探针只做解析结构分类，不写盘、不改解析口径；`deny_unknown_fields` 不放宽。
- 缺可选字段因 serde 默认值仍判 `Compatible`；用户只改参数值一定 `Compatible`。
- 文件头 `# schema_version` 缺行按老文件放过；有行且不在当前支持清单才判 `UnsupportedSchema`。
- 旧提交 `556851c2` 的 `ensure_preset_readable` 语义（下载前把不可读结构挡住）在本分支只作为内容探针复用，不改变现有下载闸的四段判定。
