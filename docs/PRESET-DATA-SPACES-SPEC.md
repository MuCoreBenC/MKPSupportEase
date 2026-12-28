# 预设数据空间与发布体系规格（M0–M4）

> **现行口径（2026-12-18）：只有一个交付空间 `production`。** `development` 与 `testing`
> 两个空间连同其目录、配置、生成器已删除；分支本身就是隔离，客户端永远读
> `preset-data/production/delivery/`（main 分支），`workbench/data-space.json` 固定 production。
> 下文 M0–M4 是多空间时期的设计档案，**凡写「三空间 / 四空间 / development / testing」处
> 均以本段为准**，不再作为现行约束；保留仅为追溯兼容规则、身份与解析协议的来由。
>
> 2026-12-18 追加：旧客户端兼容链 `presets/delivery/` 已彻底删除，不保留兼容投影；
> `workbench/bootstrap.json` 旧入口已删除，客户端唯一内置身份由 `workbench/data-spaces.json` 提供；
> 唯一权威源是 `presets/`，唯一正式交付面是 `preset-data/production/delivery/`，由单一生成器一次生成。
> 下文所有提到旧 `presets/delivery/` 兼容链、旧 bootstrap 或多空间的内容均为历史档案。
>
> 2026-12-11。状态：历史设计冻结档案。证据来源：`.scratch/main-isolation-audit.md`。
> 与既有文档的关系：本文是 `docs/PRESET-RELEASE-REDESIGN.md` 的数据空间补充（历史）。

## 1. 目的、范围与不可修改边界

### 1.1 一句话目标

**现行：一个交付空间、一套统一解析与下载协议。** 分支即隔离，目录名不承担架构版本管理。
（历史档案原目标：一套新架构、四个隔离数据空间、统一解析与下载协议。）

### 1.2 核心原则（用户定案，不可协商）

| 原则 | 内容 |
|---|---|
| 旧体系冻结 | `presets/delivery/` 不做格式统一、不迁移内容；唯一例外是 §2.3 的旧端兼容投影，只为让 0.0.18 能继续读 |
| 用途命名 | `production` / `development` / `testing` 是数据空间，不是版本；禁止 `v2`/`v3` 代际目录名 |
| 交付后向兼容 | 交付 catalog 不得含旧端未知字段；源侧字段保留在源数据里，由生成器投影剔除，不削弱源 TOML 严格校验 |
| Tag 时间唯一 | 「云端发布」时间只来自资产 Tag 的发布时间；目录 `publishedAt`、`history[].at`、文件 mtime 都不是这一格 |
| 空间即边界 | 三空间各有独立 Catalog、Manifest、资产文件、发布记录；互不读取、互不覆盖 |
| 身份与空间分离 | **`production/development/testing` 不得进入资产身份或兼容规则**；身份由正式 Tag（`preset-v*`/`slicer-YYYYMMDD`）、测试 Tag（`test-preset-v*`/`test-slicer-YYYYMMDD`）或开发快照 ID（`dev-rev-<完整 commit SHA>`）决定；SHA 只做完整性 |
| 快照不冒充正式 | development 靠 `dev-rev-*` 快照身份确认，**不创建 `preset-v*` 正式 Tag**；`assetReleases` 为空是设计如此，不得判「没有记录发布线」 |
| 范围与身份分离 | 客户端适用范围由 `structure-signatures.toml` 的 `minClient`/`maxClientExclusive` 决定（SemVer 上下界）；改范围只重生成 Catalog，不动资产字节 / SHA / Tag |
| 统一解析 | 三空间共用同一 `resolve_assets`，只读各自 Catalog；客户端不拼目录、不按版本号硬编码物理路径 |
| 兼容判据 | 结构签名 + 能力规则决定能否读取；客户端版本号只进兼容规则，不决定物理目录 |
| Resolution 下载 | 下载目标一律由后端 Resolution 决定，前端不自行维护第二套文件定位 |
| 一份人工源 | `presets/**` 是唯一可编辑源；三空间只放生成物，模型字节只在 `presets/assets/models/` 留一份，不在各空间复制 |
| 声明与唯一源一致 | `catalog.assets[].delivery='download'` 的模型必须在同空间 `catalog.files[]` 有条目；条目用 `remoteRoot='repo'` + `remotePath='presets/assets/models/…'` 指回唯一源，SHA/size 由该字节计算，缺口由 `check:file-truth` 拦截 |
| 模型不是预设版本 | 模型走 `catalog.files[]` 固定交付件管道，不进 `assetReleases`；同一目录条目生成到 production / development / testing，本机落点仍是各空间 `assets/models/` |
| 共享源寻址 | Resolver 只按 `source.json` 与 `catalog.files[].remotePath/remoteRoot` 拼远端地址；`path` 始终表达本机落点，前端不拼 URL |
| 覆盖范围 | 所有 `assets.toml` 中 download 型静态资产（模型 / 图标 / BBS 配置 / 引导图）都由同一个生成器登记；`bundled` 图片不进下载管道，继续随程序包走 |
| 落盘与事务 | `assetReleases` 只表示预设 / 切片器的版本线与 Tag，模型等固定资产不伪造发布记录；固定资产按 `catalog.files[].path` 直接落盘，不进 `content/` 与 `delivery-index.json`，回执也从同一路径读回 |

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
| `preset-data/development` | 新开发客户端 | `dev-rev-<完整 commit SHA>` 开发快照（展示短 SHA） | 允许反复生成新快照；同一 commit 身份不变 | 开发分支/本地生成 |
| `preset-data/testing` | 主分支测试客户端 | 测试用 Tag（严格隔离范围） | 测试资产可重复发布，Tag 语义仍不可变 | 主分支测试发布事务 |

### 2.3 不可修改边界的硬约束

- `presets/delivery/` 的资产字节、source.json、manifest.json **不得**在 M0–M4 中被修改、移动或"统一格式"；内置 bootstrap 与仓库页 custom 源仍按原路径寻址（证据：§10.1）。
- **一次性兼容投影例外**：只改 `catalog.json` 的 Asset 形状，剔除 0.0.18 不认识的字段（当前是 `variants`），让旧端能继续读；源数据里的字段不删、不改语义、不削弱源 TOML 校验。该投影必须由生成器和 `scripts/check-catalog-compat.mjs` 钉住，不靠手工改交付产物。
- 理由（实测）：0.0.18 读当前 catalog 报 `unknown field 'variants' at line 801`，整页进入启动失败；这是兼容口径问题，不是文件损坏，也不能靠让旧端读新空间解决。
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

**当前能力**（审计核验）：`src-tauri/build.rs:82-91` 支持 `MKPSE_PRESET_SOURCE` / `MKPSE_PRESET_SOURCE_GITEE` 环境变量覆盖构建期 URL，回退由 `src-tauri/build.rs:138-155` 读取 `workbench/bootstrap.json`；`runtime/source.rs:100,107` 用 `option_env!` 消费。**没有**按 feature/档位自动切不同 URL 的机制（`src-tauri/build.rs:125-130` 的 `MKPSE_BUILD_TIER` 只是指纹）。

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
| 测试身份 | Git Tag `test-preset-v<基准>.<序号>` / `test-slicer-<n>` | **独立命名空间**（见 §5.3）；走与正式 Tag **完全相同**的解析、不可变性、SHA 校验与发布闸门 | 不复用正式 Tag 名、不因测试前缀绕过闸门 |
| 开发身份 | `dev-rev-<摘要前缀>`（Catalog.developmentRevision + 开发快照 ID） | 每次生成新快照产生新 ID；**同一 ID 内容不可变**（见 §5.4）；与正式 Tag 彼此独立 | 不推进正式序号、不假冒正式 Tag、不把旧 ID 静默改成新内容 |
| 完整性 | SHA-256（AssetRelease.sha256 / CatalogFile.sha256 / content digest） | 只校验字节未被篡改 | 不作为版本身份、不决定目录 |

### 5.2 禁止混用（硬规则）

- `production` 只能消费正式 Tag；`development` 只能消费开发快照 ID；`testing` 用严格隔离的测试 Tag 范围。
- 数据空间名（`production`/`development`/`testing`）**不得**写入 Tag、assetKey、compatibility rule、catalog 身份字段；它们不是资产版本。
- 开发快照不得写 production 的 assetReleases 或发布账本；测试发布不得写 production 资产。
- 旧 `serial`/`publishSerial` 已退役（M1 清零），任何空间不得复活。

### 5.3 测试 Tag 命名空间（架构级硬约束）

**问题**：Git Tag 是全仓库共享的，不属于某个目录。`testing` 与 `production` 若都用 `preset-v0.0.19.001`，两者不能指向不同提交；测试先建了该 Tag，正式发布就无法再用同名。**因此测试 Tag 必须使用独立命名空间。**

| 用途 | Tag 前缀 | 示例 |
|---|---|---|
| 正式 | `preset-v*` / `slicer-v*` | `preset-v0.0.19.1` |
| 测试 | `test-preset-v*` / `test-slicer-*` | `test-preset-v0.0.19.1`、`test-slicer-1` |

规则：
- `testing` 空间**只能**使用 `test-preset-v*` / `test-slicer-*` Tag；禁止使用正式前缀。
- 测试 Tag 必须走与正式 Tag **完全相同**的解析、不可变、SHA 校验与发布闸门——前缀只是命名空间隔离，**不是闸门豁免**。任何"因为带 test- 前缀就跳过校验"的实现都是违规。
- 测试 Tag **永久保留**（与正式 Tag 同样不可删除、不可覆盖），因为快照身份与内容绑定，删除会让历史记录断链。
- 测试发布记录与正式发布记录**分账**：testing 有自己的 Tag 账本，不写入 production 账本；正式账本不收录 `test-*` Tag。二者可通过前缀机械区分。
- 正式用户数据源**永不指向** testing 空间或其测试 Tag。

#### 5.3.1 测试 Tag 的 Git 闸门矩阵（现状取证与要求）

Tag 是全仓库共享的 Git 对象，闸门分三层。**当前代码对 `test-*` 存在系统性落差**，M0/M2 必须补齐后才能宣称"测试走与正式相同的闸门"。

| 层 | 现状（代码证据） | 测试 Tag 必须满足的要求 |
|---|---|---|
| **本地 hook** `scripts/hooks/pre-push` | `:77-93` 的 `case` 只匹配 `preset-v*\|slicer-v*`：要求 annotated（`:84-86`）+ 指向 main 祖先（`:87-90`），然后 `continue`。`test-*` **不匹配**，落到通用软件 tag 分支（`:95-116`）：要求 `MKP_RELEASE_TX=1`（`:101`）、名字等于 `v$VER`（`:107-109`）、annotated + main 祖先 —— 手工推测试 Tag 会被 `name != v$VER` 拒绝，**实际上无法推送** | 新增 `test-preset-v*\|test-slicer-*` 分支，**复用预设分支的 annotated + main 祖先判据**；不许落软件 `v$VER` 分支；不许因 `test-` 前缀跳过 annotated/祖先检查 |
| **服务端 ruleset** `scripts/setup-ruleset.mjs` | `TAG_RULESET` include `refs/tags/v*`（`:121`）、`PRESET_TAG_RULESET` include `refs/tags/preset-v*`/`slicer-v*`（`:133`），两者只有 `deletion` 规则（`:122,135`）。`test-*` **无任何服务端删除保护**，与 §5.3"永久保留"冲突。服务端无 annotated 规则（注释 `:114,126`） | 新增/扩展 ruleset 覆盖 `refs/tags/test-preset-v*`、`refs/tags/test-slicer-*`，至少 `deletion` 规则，保证测试 Tag 不可删除；annotated 仍由本地 hook 兜 |
| **发布闸** `scripts/check-preset-release.mjs` | `judgePresetRelease`（`:46-84`）不校验 tag 名前缀；SHA 仅判字段存在（`:73-77`），不比对资产字节；不做同 Tag 同 SHA 幂等/异 SHA 拒绝；CLI 传 `allowEmpty:true`（`:102`）使"目录有正式 Tag"恒真 —— 文件头"Tag + SHA"名不副实 | 机械分账：正式账只收 `preset-v*`/`slicer-v*`，testing 账只收 `test-*`（§5.3 分账规则）；前缀白名单校验；资产字节 SHA 与登记 `sha256` 真实比对；同 Tag 同 SHA 幂等、异 SHA 拒绝；去掉掩盖空目录的 `allowEmpty:true`。**测试 Tag 不得因前缀豁免任何一项** |
| **发布事务凭据** | hook 里 `MKP_RELEASE_TX=1` 由发布内核 `Git::push_tag` 注入（注释 `:98-100`）；预设分支本身不要求该变量，软件分支要求 | 测试 Tag 必须由发布事务推送（带 `MKP_RELEASE_TX=1`），不得手工 `git tag` 绕过清单与事后核对；正式与测试 Tag 共用同一套推送路径 |

**结论**：当前只有"本地预设 annotated/祖先"与"服务端正式 Tag 删除保护"两块到位；测试 Tag 本地被错挡、服务端裸奔、发布闸无前缀/SHA/不可变性判定。**M0 只定这层规范，M2 负责让 hook / ruleset / 发布闸脚本真正支持 test- 前缀，M3 实测。**

### 5.4 开发快照 ID 不可变（架构级硬约束）

- 每次生成新快照 → 产生**新的** `dev-rev-<摘要前缀>`。
- **同一 `dev-rev` 对应的内容不可变**：不允许同一 ID 对应不同 SHA。
- 反复修改开发资产，必须生成新的快照 ID；不允许把旧 ID 静默改写成新内容。
- development 可以清理旧快照，但清理是删除整条快照，**不是**把旧 ID 重指向新内容。
- "允许反复发布"指的是允许不断产生新快照，不等于允许覆盖同一个快照身份。

### 5.5 共享缓存边界

四个空间**可以共用本地 SHA 内容缓存**（`content/<sha>` 按字节去重是安全的，SHA 即完整性判据），但**不得共用**发布索引（`assetReleases` / Tag 账本）、来源账本（`run/provenance.json` 中按空间隔离的条目）或空间身份。**相同字节只存一份，不等于 development 的来源记录可以当 production 的。** 来源记录必须携带实际来源空间与身份，跨空间引用来源记录视为违规。

---

## 6. 统一解析协议与兼容性表达

### 6.1 解析算法（现状，复用）

`resolve_assets`（`asset_resolver.rs:108`）现状顺序：通道 → 资产 → 状态 → 快速筛选 → 最终兼容 → 按版本取最大/切片器取最新。

- `judge_compatibility`（`:74-87`）：最终判据只看 `schema_version` + `required_capabilities`。
- `quick_filter`（`:91-104`）：按 `schema_version + required_capabilities` 找 rule，**只返回 `!rule.min_client.is_empty()`，不比较版本号**（`:103`）；注释 `:101-102` 明说无版本号入参。
- `can_read`（`structure.rs:496-499`）：版本比较在这条独立路径上（签名命中 或 `APP_VERSION >= min_client`），资产解析器不消费它。
- 发布侧兼容性（`asset_release.rs:181-189`）：按 `r.signature == catalog.structure_signature` 取 rule（已修 `first()` 问题），写进每条 release 的 Compatibility。

### 6.2 两类兼容性必须分离（架构级，M1 核心）

**先分清两件事，不许混为一谈**：

| 维度 | 回答的问题 | 载体 | 判定位置 |
|---|---|---|---|
| **结构兼容性** | 客户端是否具备解析某种预设**结构**的能力？ | `structureSignature` + `schemaVersion` + `requiredCapabilities` | `judge_compatibility`（`asset_resolver.rs:74-87`） |
| **最低客户端版本要求** | 这份**资产**要求客户端至少到哪个版本？ | `minClientVersion`（`Compatibility.client_version_hint` / `CompatibilityRule.min_client`） | 当前只在 `quick_filter`（`:91-104`）判非空；版本比较在 `can_read`（`structure.rs:496-499`） |

**硬性约束：不人为制造 schema3。**

- 不能为了让 `0.0.18` 与 `0.0.19` 两个客户端产生不同解析结果，就编造一个实际不存在的结构差异并升 schema。
- **只有结构真的变了**（字段/语义/解析方式变化）才新增 schema 代次与结构签名；否则结构兼容性维持现状。
- 若真实结构未变，仅"新资产要求客户端 ≥0.0.19"——这是**最低版本约束**，由版本规则表达，不升级 schema、不伪造 capability。
- 反过来：若结构真的新增能力（如新字段必须被识别），则必须登记新 schema + `requiredCapabilities`，且旧客户端因缺能力被拒——这是结构兼容性，不是版本号游戏。

**示例（用户给定）**：

| 资产 | 结构要求 | 最低客户端版本 | 解析含义 |
|---|---|---|---|
| 旧资产 A | schema2 | 0.0.18 | 结构没变，0.0.18 可读 |
| 新资产 B | 若结构真变则 schema3；否则仍 schema2 | 0.0.19 | 0.0.18 因**版本**不够被排除（不是因为 schema） |

**M1 要补齐的设计（需先定模型，再改码）**：
1. 明确 `min_client` 在资产解析链中的职责：当前 `quick_filter` 只判非空（`:103`），不比较版本；须设计让 ResolveInput 携带客户端版本提示并参与最终筛选的**明确规则**，且与 `can_read` 的版本比较语义一致，不许两套版本判据打架。
2. 让**不同资产可带不同 Compatibility**（现状发布器按目录签名给所有 MKP release 套同一份，`asset_release.rs:167-249`）——不管是结构差异还是最低版本差异，都要能逐资产表达。
3. 若确有真实结构变化才登记 schema3 + 对应 capability；否则只补最低版本表达，**不新增 schema**。
4. 验收：旧客户端（能力 `[1,2]` + 版本 0.0.18）解析到旧资产；新客户端（版本 0.0.19）解析到新资产；两种结果都能说清是"结构不够"还是"版本不够"。

### 6.2b sourceChannel 不承担空间路由

- `sourceChannel` 只是 Catalog 的**来源声明**（official/development），当前解析器通道差异只进 `based_on` 分叉（`asset_resolver.rs:122-125`），不砍候选、不寻址。
- **空间隔离由选定的 Source URL 与该空间的 Catalog 决定**（§4），不由 `sourceChannel` 决定。
- 禁止把 `sourceChannel` 当空间选择器：否则 development 与 production 会共用一套 Catalog 又靠字段分流，重新引入两套判断逻辑。即使某空间声明 `sourceChannel=development`，它也只描述来源性质，不表示该 Catalog 属于 development 空间。

### 6.3 空索引回退

`asset_releases=[]` 时 `resolve_assets` 返回 `chosen:None / compat:NoCandidate`；下载闸回退 `IndexNotReady`，只保留旧目录 SHA 校验。三空间正式产物**不得**长期停留在此回退态（production 尤其禁止）。

### 6.4 交付 catalog 的后向兼容（M1 实测补充）

- 旧端 0.0.18 的 `Asset` 严格拒未知字段；当前交付 catalog 的 `variants` 会让它整页报 `Corrupted`。**交付形状必须按旧端字段表投影**，而不是让旧端读新空间、也不是放宽源 TOML 校验。
- 投影只发生在生成交付 `catalog.json` 的那一步；工作台源结构继续保留 `variants`，新端解析用宽容 DTO 吃掉未来未知字段。
- 0.0.18 还要求 `catalogId` 与 `publishSerial` 同生同死。交付面补一个固定的兼容携带值（当前 `2`，见 `LEGACY_DELIVERY_PUBLISH_SERIAL`），**只让旧端能读**，新端不得拿它做身份、判定或时间，也不进 `revision_of`。
- `scripts/check-catalog-compat.mjs` 用旧端字段表和身份成对规则逐项检查生成产物，并挂进 `npm run lint`；不兼容的 catalog 不得进入交付目录。

### 6.5 catalog 级兼容闸（下载前）

- 下载前先做一次纯计算判定：结构签名 / schema / 必需能力 / 最低客户端版本；目录级不兼容返回 `E_CATALOG_INCOMPATIBLE_001`，**不取字节、不写本地 catalog、不进入 Resolution**。
- 进入 Resolution 后若发布声明与目录登记不一致，返回 `E_CATALOG_RELEASE_MISMATCH_001`；若没有可用候选或声明无效，返回 `E_CATALOG_RELEASE_UNAVAILABLE_001`。这两个都是云端数据问题，不写「客户端不支持」。
- 兼容性在 catalog 拉取后缓存一次复用，不让三个下载入口各判一套。
- 不兼容 ≠ 损坏：界面保留正常壳与导航，在 HERO 卡或行内标出「数据不兼容」；真实损坏仍按错误处理。旧端若遇到不兼容目录，继续读最后兼容的本地数据，不被整页失败挡住。

### 6.6 「云端发布」时间口径

- 唯一来源：资产 Tag 的发布时间（`assetReleases[].published_at` 或 `publish-tag.json entries[].publishedAt`）。
- `history[].at` / `sourceVersionAt` 仍只表示「来源版本时间」，两者并排、不互相顶替。
- 目录 `publishedAt`、文件 mtime、`# release_time` 都不是这一格。查不到 Tag 记录 ⇒ 界面显示「未知」，不编造时间。

---

## 7. 发布产物与 testing 命名空间

### 7.1 发布器现状

- `build_releases_for_publish`（`asset_release.rs:167-171`）+ `Catalog::set_asset_releases`（`catalog.rs:891-894`）存在；发布路径在 `workbench/app/delivery.rs` 调用。
- dry-run（`plan_publish` 定义在 `delivery.rs:2027`，其行为说明见 `delivery.rs:1953-1958`）只报不写盘，**不产可消费索引文件**（审计确认）；因此 M2 必须有"真写入 testing/production 独立目录"的发布路径。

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
- **testing 只能用 `test-preset-v*` / `test-slicer-*` Tag**（§5.3），且走与正式 Tag **相同的闸门**：不可变、同 Tag 同 SHA 幂等、异 SHA 拒绝、SHA 校验；测试前缀不豁免任何检查。
- 测试 Tag 必须由**发布事务**推送（带 `MKP_RELEASE_TX=1`），不得手工 `git tag`；本地 hook / 服务端 ruleset / 发布闸脚本对 `test-*` 的支持见 §5.3.1 闸门矩阵，M2 补齐、M3 实测。
- 测试发布记录**单独成账**，与正式 Tag 账本分离；`test-*` 不进正式索引，正式 Tag 不进 testing 账本。测试 Tag 永久保留（服务端删除保护见 §5.3.1）。
- 必须能在此空间验证：同 Tag 同 SHA 幂等、同 Tag 异 SHA 拒绝、旧/新客户端能力分别解析、新版本发布后旧客户端仍拿最后兼容资产。
- testing 的发布记录视为永久测试记录；正式用户数据源**不指向** testing。

---

## 8. M0–M4 阶段规格

### M0 数据空间与入口规范

- **目标**：建三空间骨架与入口选择规则；旧 delivery 确认为不可修改边界。
- **前置**：本文 §1/§2/§4 冻结。
- **改动面**：新增 `preset-data/{production,development,testing}/{delivery,mkp,assets}` 目录与各自最小 source/catalog/manifest；构建期入口映射（基于 `build.rs:82-91` 扩展）；测试确认旧端 bootstrap 仍可用。
- **验收**：[ ] 三空间目录与文件齐备且互不引用；[ ] 旧 delivery 逐文件 SHA 未变；[ ] 构建配置可选择唯一空间；[ ] 客户端无按版本猜目录代码。

### M1 兼容性模型（不得与 M2 合并）

- **目标**：把"结构兼容性"与"最低客户端版本要求"建模清楚；旧/新客户端能力能正确区分；交付 catalog 对旧端后向兼容；不兼容目录在下载前被拦且界面不塌。**不是强行造 schema3。**
- **前置**：M0；真实结构能力定义（若无真实结构变化则不新增 schema）。
- **改动面**：`presets/structure-signatures.toml`（仅在结构真变时加代次）；版本最低要求表达；`asset_resolver.rs` 版本入参与筛选规则（与 `can_read` 语义一致）；发布器支持逐资产不同 Compatibility；交付 catalog 字段投影（§6.4）；catalog 级兼容闸与 `E_CATALOG_INCOMPATIBLE_001`（§6.5）；「云端发布」改取 Tag 时间（§6.6）；错误态降级为正常界面标记。
- **验收**：[ ] 两类兼容性在数据结构与判据上分离；[ ] 若结构未变则无人为 schema3；[ ] 旧客户端（0.0.18 能力）解析到旧资产、新客户端（0.0.19）解析到新资产；[ ] 能说清每次排除是"结构不够"还是"版本不够"；[ ] 无旧序号参与选择；[ ] `npm run lint` 含 `check-catalog-compat.mjs`，生成产物无旧端未知字段；[ ] 0.0.18 真端能读兼容投影后的 catalog；[ ] 不兼容 catalog 不下载且界面仍正常显示；[ ] 「云端发布」取 Tag 时间，无 Tag 显示未知。

### M2 发布产物与测试 Tag

- **目标**：真发布写独立目录、assetReleases 非空、引用一致；测试 Tag 命名空间与分账可用。
- **前置**：M1 完成（兼容模型未定前不生成正式索引，避免返工）。
- **改动面**：发布器输出路径可配置到三空间；测试发布命令（非 dry-run）；**测试 Tag `test-preset-v*`/`test-slicer-*` 生成与校验**（复用正式闸门）；testing 独立账本。
- **验收**：[ ] catalog.assetReleases 非空且 Tag 属于本空间资产；[ ] manifest/files/资产 SHA 一致；[ ] 发布不写其他空间；[ ] dry-run 与真发布路径明确区分；[ ] 测试 Tag 不复用正式名、单独成账、永久保留；[ ] 本地 hook 对 `test-*` 要求 annotated + 指向 main 祖先（不落软件 `v$VER` 分支）；[ ] 服务端 ruleset 保护 `test-*` 不被删除；[ ] 发布闸对 `test-*` 做前缀白名单、资产字节 SHA 真实比对、同 Tag 幂等/异 SHA 拒绝（不豁免）；[ ] 测试 Tag 由发布事务推送（带 `MKP_RELEASE_TX=1`）。详见 §5.3.1 闸门矩阵。

### M3 主分支真实端到端实测

- **目标**：在 main 代码 + testing 空间，用**两个真实客户端构建**走完整链路。
- **前置**：M2。
- **关键约束**：**不得只在 Rust 单测里手动构造两个 `ClientCapabilities` 就宣称兼容发布通过。** 必须准备两个真实客户端构建：
  - **旧能力客户端**：实际携带旧 `ClientCapabilities`（结构签名/能力对应 0.0.18 口径）。
  - **新能力客户端**：实际携带新结构签名与能力（对应 0.0.19 口径）。
  两者都必须真实走 `source → Catalog → Resolver → Resolution → 下载 → 事务提交` 全链路。
- **改动面**：构建配置（产出两个能力的客户端）；testing 空间实测流程；不改架构。
- **验收**：[ ] 两个真实客户端构建各自完成全链路下载；[ ] 旧客户端解析到旧资产、新客户端解析到新资产；[ ] 旧客户端读旧入口、新客户端读 testing；[ ] 同 Tag 幂等/异 SHA 拒绝（含 test- Tag）；[ ] 崩溃恢复后四状态一致；[ ] production 资产零变化。

### M4 正式入口启用

- **目标**：新正式客户端指向 production；开发继续 development。
- **前置**：M3 全绿。
- **改动面**：构建配置默认入口切到 production；旧入口保留。
- **验收**：[ ] 正式客户端只读 production；[ ] 开发客户端只读 development；[ ] 旧客户端仍读 presets/delivery；[ ] 退役旧入口是独立决定，不在本阶段执行。

---

## 9. SOP（发布流程）

| 场景 | 来源 | 身份 | 目标空间 | 是否可覆盖 | 用途 |
|---|---|---|---|---|---|
| 开发快照 | 开发分支/本地 | `dev-rev-*`（同 ID 内容不可变，反复改=新 ID） | development | 是（不断生成新快照，不覆盖旧 ID） | 开发迭代与反复下载测试 |
| 主分支测试发布 | main | `test-preset-v*` / `test-slicer-*`（独立命名空间，永久保留） | testing | Tag 不可变、资产可重复发布 | 真实验收发布链，不污染正式 |
| 正式发布 | main | `preset-v*` / `slicer-v*` Tag | production | 否 | 正式用户消费 |

- 开发快照不推进正式序号、不写 production；同一 `dev-rev` 内容不可变，变更必须产生新 ID（§5.4）。
- 测试发布跑真实代码但写 testing，正式数据源不指向 testing；测试 Tag 走正式闸门、单独成账（§5.3、§7.3）。
- 正式 Tag 不可覆盖；同 Tag 异 SHA 必须被拒；测试 Tag 同样不可覆盖。
- 四空间共用本地 SHA 内容缓存，但不共用发布索引、来源账本或空间身份（§5.5）。
- `sourceChannel` 只是来源声明，不决定空间；空间由 Source URL + Catalog 决定（§6.2b）。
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
| 本地 hook 仅 `preset-v*\|slicer-v*` 走预设分支（annotated + main 祖先），`test-*` 误落软件 `v$VER` 分支被拒 | `scripts/hooks/pre-push:77-93,95-116` |
| 服务端 ruleset 只保护 `v*` 与 `preset-v*`/`slicer-v*` 删除，`test-*` 无保护 | `scripts/setup-ruleset.mjs:121,133,135` |
| 发布闸无前缀校验、SHA 只判字段存在、`allowEmpty:true` 掩盖空目录 | `scripts/check-preset-release.mjs:46-84,73-77,102` |
| 旧 spec 三处过时 | `preset-versioning-spec.md:131,187,230` 对比 `catalog.rs:995-997`、`asset_resolver.rs:122-125` |

### 10.2 每阶段可勾选判据

见 §8 各 M 阶段的 `[ ]` 项。**不接受"编译通过"或"测试全绿"单独作为阶段完成证据**；每个判据必须指向具体文件/测试/实测记录。

### 10.3 终审检查

- [ ] 全文无 `v2`/`v3` 等代际目录名
- [ ] 三空间命名统一为 `preset-data/{production,development,testing}`
- [ ] 旧 `presets/delivery/` 未被改写（SHA 对照）
- [ ] `production/development/testing` 未被写成身份或兼容字段
- [ ] 测试 Tag 使用 `test-preset-v*`/`test-slicer-*`，且明确走正式闸门、单独成账、永久保留
- [ ] §5.3.1 三层闸门矩阵写明：本地 hook 的 annotated/main 祖先与不落软件分支、服务端 ruleset 删除保护、发布闸前缀/SHA/不可变性校验与发布事务凭据
- [ ] M2 验收含三层闸门判据；§10.1 证据表含 pre-push / setup-ruleset / check-preset-release 三行
- [ ] 结构兼容性与最低客户端版本要求分离，无"为测试造 schema3"残留
- [ ] 交付 catalog 对旧端做字段投影，`check-catalog-compat.mjs` 挂进 lint
- [ ] 不兼容 catalog 在下载前被拦，界面降级为正常壳 + 标记，不进整页失败
- [ ] 「云端发布」时间只取 Tag，`history[].at` 仍只作来源版本时间
- [ ] `sourceChannel` 明确不承担空间路由
- [ ] `dev-rev` 不可变性写明（同 ID 不同 SHA 禁止、变更生成新 ID）
- [ ] M3 要求两个真实客户端构建走全链路，非仅构造 ClientCapabilities
- [ ] 共享 SHA 缓存但不共享索引/来源账/空间身份的约束写明
- [ ] M0–M4 保持不合并，M1/M2 依赖关系明确
- [ ] 每个 M 阶段有前置、边界、判据
- [ ] 所有引用可在代码中定位或明确标注"审计推定"
