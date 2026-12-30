//! 运行时说明书（catalog）：首屏需要的**全部定义** + 每份交付文件的 SHA 与下载落点。
//!
//! # 它是谁的产物
//!
//! 发布构建（`npm run presets -- generate --all`）从**层①**（`<repo>/presets` 的源 TOML +
//! `crates/preset/assets/presets` 的交付产物真字节）构建出来，落成
//! `src/runtime/catalog.generated.json` 编进二进制（**层②**），首启释放进
//! `<appDataDir>/catalog.json`（**层③**）。层③的运行时只读释放下来的那一份。
//! 工作台发布（`wb_publish`）用同一个构建本体产出 `dist/catalog.json` ——
//! **发布方与消费方说的是同一种语言**（两端共用契约，R11 起生效）。
//!
//! # 加厚（第二圈）：definition 进 catalog
//!
//! 从"只有机型/版本/文件清单"长出**完整定义**：品牌、机型的全部字段（含尺寸与禁区）、
//! 资产、套餐、字段定义与界面布局。definition 的类型**直接复用** [`crate::presetdata`]
//! 的 serde 类型（`Asset` / `Bundle` / `ParamDef` / `Dimensions` / `TabMeta`…）——
//! 它们本来就是这些事实的类型化表达，另造一套镜像只会让两边慢慢漂。
//! 从此客户端首屏只读 catalog 这**一个文件**，不再解析 13 份源 TOML（旧世界退役）。
//!
//! [`CATALOG_SCHEMA`] 表达格式代次：**加字段不升号**（definition 全部带
//! `#[serde(default)]`，旧 catalog 也能读，缺的定义当"没有"），改语义才升。
//!
//! # revision 是什么
//!
//! 对 brands + machines + assets + bundles + registry + files 的稳定序列化取的
//! SHA256 前 16 位 ——「这份目录描述的输入和上次是不是同一份」。definition 在输入里：
//! 改一个字段定义、挪一个布局项，revision 就变，检查更新看得见。它**不是**完整性校验
//! （那是文件条目里每个 `sha256` 的事）。
//!
//! # `publishedAt`（2026-10-06）：目录里唯一的可信时间
//!
//! 预设页云端表的「时间」要显示"这次发布的时刻"，来源只有发布侧的落盘那一刻 ——
//! 所以 `publishedAt` 由**发布侧写**（工作台 `write_catalog_json`，与 manifest 的
//! `updated` 同一个戳），随目录字节走到每台客户端。两条边界：
//!
//! - **随包 bootstrap 目录不带它**：单一生成器 的产物必须逐字节可复现
//!   （`embedded_matches_rebuild` 钉着），而且"随包"没有发布事件 —— 编一个就是撒谎；
//!   那种目录在界面上照实说「未知」；
//! - **不进 revision 输入**：同内容重发指纹不变，检查更新不该被一次重发惊动；
//!   `#[serde(default)]` 也进不了结构签名（探针判的就是"删了还能不能解析"）。

use postprocess::diag::messages;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;
use crate::presetdata::{Asset, Bundle, Dimensions, LayoutTab, MachineVersion, ParamDef, TabMeta};

/// 目录格式的代次。读到的文件比这新 → `CORRUPTED`（程序老）；比这旧同理（文件是旧程序写的，
/// 这一版还没有那种文件，判据先立着）
pub const CATALOG_SCHEMA: u32 = 1;

/// 交付面给 0.0.18 的兼容携带值：最后一次旧体系的 `publishSerial`。
/// 只让旧端"有这一格"从而能读目录；新端不拿它做身份、判定或时间，也不进 revision。
pub const LEGACY_DELIVERY_PUBLISH_SERIAL: u64 = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub catalog_schema: u32,
    /// 目录指纹。源或交付产物变了它就变
    pub revision: String,
    /// **发布时刻**（RFC3339 / UTC，秒级）。发布侧落盘时盖（工作台 `write_catalog_json`，
    /// 与 manifest 的 `updated` 同一个戳）；随包 bootstrap 目录**刻意不带**（见模块头），
    /// 界面对那种目录照实说「未知」
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    /// 品牌清单（机型文件里写的是 id，给人看的名字在这里）
    #[serde(default)]
    pub brands: Vec<crate::presetdata::Brand>,
    /// 机型的完整定义：元信息、尺寸、版本、禁区
    #[serde(default)]
    pub machines: Vec<CatalogMachine>,
    /// 资产定义（图标 / 模型 / 切片器预设的登记，总纲欠账 #3 的登记面）。
    /// 整机图**在**这里（`type = 'Image'`，2026-10-03 恢复登记）：它随包但不进
    /// `files[]` —— 那是 `dest_of_asset` 按交付档位拦的，不按类型拦。
    #[serde(default)]
    pub assets: Vec<Asset>,
    /// **分组登记**（2026-10-16）：哪几张图共用同一份标注源稿 —— 组名 / 成员 / 每个成员的角色。
    /// 客户端按它挑图（作者：「客户端也不该写死 id」），工作台按它摆"套装"。
    /// 与 `assets` 同一类东西：进 catalog = 云端可消费 ⇒ 改组不用重编客户端。
    #[serde(default)]
    pub groups: Vec<crate::presetdata::Group>,
    /// **图片教程**（`presets/tutorials.toml`）：标题 / 步骤 / 有序图片页，四语文案随目录下发。
    /// 客户端 TutorialModal 只按 id 取，不认识文案在代码里的哪个键。
    #[serde(default)]
    pub tutorials: Vec<crate::presetdata::Tutorial>,
    /// 引导图的极小占位图：资产 id → `data:image/webp;base64,…`。
    ///
    /// 由生成时按资产真字节生成，随目录下发；客户端只拿它铺底，不拿它当成品图。
    /// 老目录没有这一格 ⇒ 空字典（缺图时照旧往下落，不白屏）。
    #[serde(default)]
    pub asset_lqip: BTreeMap<String, String>,
    /// 套餐定义（一版一套：MKP 与配套 BBS 的成套配发关系）
    #[serde(default)]
    pub bundles: Vec<Bundle>,
    /// 字段定义与界面布局（参数表 74 条 + 页签/分组元数据 + 参数摆放）
    #[serde(default)]
    pub registry: CatalogRegistry,
    /// 打印板（2026-10-02）：机型只持引用（`plateIds`），几何在这里。
    /// 塔地图按 `defaultPlateId` 从这一份里按 id 查板
    #[serde(default)]
    pub plates: Vec<crate::presetdata::Plate>,
    /// 一份交付文件。`path` 是相对**内部根**的落点 —— 下载它就该落到那（铁律 3：
    /// 没下载就没有；下载了才出现在 `mkp/`）
    pub files: Vec<CatalogFile>,
    /// 文件名 → 这一份产物**写出来**的时刻（内核产物头 `# generated_at`）。
    /// 交付产物是确定性字节、不带那一行，所以生成时从内核产物读出来随目录下发；
    /// 不是发布时间、不是下载时间，缺的那一份不进这张表，界面照实写「未知」。
    #[serde(default)]
    pub generated_at_by_file: BTreeMap<String, String>,
    /// **结构代次签名**（`runtime::structure`）——「这批数据是什么结构」的机器真值。
    ///
    /// 客户端拿它跟自己的 `SUPPORTED_SIGNATURES` 对：命中就说明"这个构建有读懂它的
    /// 代码"，**不看版本号**（Dev 场景：安装包还没发出去也不该把自己锁死）。
    ///
    /// `#[serde(default)]` 是刻意的：老客户端读到这一格不认识也该照常解析（旧版的
    /// 判断只剩 [`Catalog::min_client_version`] 那条路）。**不进 [`revision_of`]** ——
    /// 它是结构的函数，内容不变它就不变，没理由惊动"检查更新"。
    #[serde(default)]
    pub structure_signature: String,
    /// **当前交付快照的字段清单**（由 `runtime::structure` 从类型探针生成）——
    /// 工作台用它解释"某客户端为什么兼容/不兼容"；不进 `revision_of`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_manifest: Option<super::structure::FieldManifest>,
    /// **最低正式客户端版本**（`presets/structure-signatures.toml` 里登记的）——
    /// "读得懂这一代的最老那个正式版"。`None` = 规则表还没登记这一代
    /// （发布闸会拦住，所以**发出去的目录里不会缺它**）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_client_version: Option<String>,
    /// **发布线身份**（`support-ease`）：逻辑上是同一条发布线的目录都写同一个值 ——
    /// GitHub / Gitee 镜像与随包 bootstrap 因为来自同一仓库的同一笔提交而天然同 ID。
    ///
    /// ★ 它是**本程序自己的交付线名**（取自产品名），**不代表任何厂商官方身份**：
    ///   这套预设是第三方整理分发的。不写 = 不知道是哪条线，**不是"默认官方"**。
    ///
    /// # 为什么不能推导
    ///
    /// 路径、品牌、机型集合相同**都不证明**是同一条线（作者 2026-10-28）：两个独立目录
    /// 恰好长一样，也会是不同的演化。所以它只能由发布账本（
    /// `preset-data/production/delivery/publish-tag.json`）持有并被抄进这里，不从别处推。
    ///
    /// **不进 [`revision_of`]**：与 `published_at` 同一条理由 —— 它不描述目录内容。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    /// 旧端兼容携带的 `publishSerial`（见 `LEGACY_DELIVERY_PUBLISH_SERIAL`）。
    /// 新端不使用它；不进 `revision_of`、不进身份、不进时间口径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_serial: Option<u64>,
    /// **数据源通道**：`official` / `development`。由数据源显式声明，不靠地址或分支推断。
    /// 正式/开发同为同版本异构时分叉判定（正式→`Inconsistent`，开发→正常更新）。
    /// **不进 [`revision_of`]**（关于发布的元数据）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_channel: Option<String>,
    /// 开发修订标识。开发快照每次生成新值；正式发布目录不带这一格。
    /// **不进 [`revision_of`]**。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub development_revision: Option<String>,
    /// 发布索引：各资产的可下载正式版本。客户端只读它来发现可用版本，
    /// 不在运行时枚举 Git Tag。**不进 `revision_of`** —— 它是发布元数据
    /// （与 正式 Tag 同类），纳入会让每次重算的指纹对不上。
    #[serde(default)]
    pub asset_releases: Vec<AssetRelease>,
    /// 兼容性规则的目录侧副本（从结构规则表派生），随目录下发供客户端判定。
    /// 进 [`revision_of`]：规则变化必须被"检查更新"看见。
    #[serde(default)]
    pub compatibility_rules: Vec<CompatibilityRule>,
    /// 来源更新时间：交付快照中实际数据最近一次变更的 Git 提交时间。
    /// 由生成阶段算好烘焙进目录；不进 [`revision_of`]，服务器重启/重新生成都不改。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_updated_at: Option<String>,
    /// 与上面对应的完整 commit SHA，供追溯究竟是哪一次数据变更。
    /// 不进 [`revision_of`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_updated_commit: Option<String>,
    /// 逐资产 Git 来源快照（键 = `files[].path`）。生成阶段才有；旧目录缺这一格 ⇒ 空表。
    /// 不进 [`revision_of`]。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub asset_source_snapshots: BTreeMap<String, super::source_snapshot::AssetSourceSnapshot>,
}

/// 资产类型。两类独立管理版本：MKP 按客户端兼容性选择，切片器直接取最新。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    Mkp,
    Slicer,
}

/// 发布状态。撤回版本保留历史但不参与推荐。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReleaseStatus {
    #[default]
    Active,
    Withdrawn,
    Invalid,
}

/// 一份正式资产发布（发布索引条目）。Tag 是正式身份，SHA 证明字节。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRelease {
    pub asset_kind: AssetKind,
    pub asset_key: String,
    /// 正式身份：MKP 为 `preset-v…`，切片器为 `slicer-YYYYMMDD[.N]`
    pub tag: String,
    /// 该版本发布时所基于的源码提交（sourceCommit，发布提交的父提交），便于追溯
    pub commit_sha: String,
    /// 可读版本号，如 `0.19.1.8` / `3`
    pub version: String,
    /// 仅 MKP：所属客户端版本系列（快速筛选用）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_client_version: Option<String>,
    /// 仅 MKP：结构版本 + 必需能力（最终判据）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<Compatibility>,
    /// 这一条发布自己的字段清单；缺省时沿用目录顶层 fieldManifest。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_manifest: Option<super::structure::FieldManifest>,
    /// 这一版的真实字节路径；回落到旧版本时按它取字节，不用当前目录路径冒充。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    pub sha256: String,
    /// 历史字节大小；回落旧候选时按它核对下载。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// 这条发布面向哪些客户端版本；空 = 不限（普通体系照旧）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_client_versions: Vec<String>,
    /// 内容变化类型：unchanged / valueChange / capabilityAdd / breakingDelete / parameterValueRemoved。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_kind: String,
    /// 使用这份发布必须存在的字段；缺任何一个都不允许下载。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_fields: Vec<String>,
    /// 这一版发布自带的客户端版本范围；`None` = 旧产物，判定时才回落目录规则（并标来源）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version_range: Option<ClientVersionRange>,
    /// 这一版要求的结构签名（`structure-signatures.toml` 的 signature）；`None` = 不声明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_structure_signature: Option<String>,
    #[serde(default)]
    pub status: ReleaseStatus,
    pub published_at: String,
}

/// 一版发布**自己声明**的客户端版本范围（版本段的唯一真值）。
///
/// 只在 `min`/`max` 都缺时才算“没声明”；`targets` 仍由 `AssetRelease.target_client_versions`
/// 承载（精确名单优先于区间），这里不重复一份。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientVersionRange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_exclusive: Option<String>,
}

/// 兼容判据：结构版本 + 必需能力。客户端版本提示只作快速筛选。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compatibility {
    pub schema_version: u32,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version_hint: Option<String>,
}

/// 目录侧兼容性规则条目（从结构规则表派生的单一真值副本）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityRule {
    pub signature: String,
    pub schema_version: u32,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    /// 基线旧字段（删除/改形态才算真不兼容）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub baseline_fields: Vec<String>,
    /// 仅快速筛选，不参与最终判定
    pub min_client: String,
    /// 客户端版本上限（不含）。空 = 无上限。
    /// 与 `min_client` 一起决定适用范围；不进资产身份与 SHA。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_client_exclusive: Option<String>,
    /// 测试版/dev 客户端展示用的范围下界（含）；只做展示，不参与兼容判定。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_min_client: Option<String>,
    /// 测试版/dev 客户端展示用的范围上界（不含）；只做展示，不参与兼容判定。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_max_client_exclusive: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// catalog 里 definition 的注册表部分：字段定义 + 分组元数据 + 参数摆放。
///
/// 与 [`crate::presetdata::ParamRegistry`] 的差别只有**没有写回状态**（`DocumentMut`
/// 与文件路径是工作台的编辑侧资产）——读所需的 params / tabs / layout 三样原样在。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRegistry {
    #[serde(default)]
    pub params: Vec<ParamDef>,
    /// 页签与分组的元数据（中文名、排序、图标的唯一权威）
    #[serde(default)]
    pub tabs: Vec<TabMeta>,
    /// 参数摆放（`layout_schema`：哪个参数落在哪个 section、section 级可见性）
    #[serde(default)]
    pub layout: Vec<LayoutTab>,
}

/// 一台机型的完整定义。与 [`crate::presetdata::Machine`] 的只读视图同构 ——
/// 那边拖着 `DocumentMut`（保真写回用），这边是纯数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogMachine {
    pub id: String,
    /// 界面上显示的名字。空串当"没有"处理（访问方法会给 id）
    pub display: String,
    /// TOML 里的 `name` 字段（实测有的机型 display 才是人看的，name 是空串）
    #[serde(default)]
    pub name: String,
    /// **品牌显示名**（构建时已从 brands.toml 换算，与 get_machines 同一条）
    pub brand: String,
    #[serde(default)]
    pub default_bundle: Option<String>,
    /// 外部别名（`A1C` / `A1F` 这种）。**不许与任何机型 ID 相撞**（构建源已保证）
    #[serde(default)]
    pub external_aliases: Vec<String>,
    /// **资产 id**（不是路径）：机型图。2026-10-03 起源里真写它
    /// （`image = 'a1-image'`，指向台账 `type = 'image'` 的那条），客户端按 id 查
    /// `assets[]` 拿 `path` 拼 `/assets/<path>` —— **不再有第二张表**。
    #[serde(default)]
    pub image: Option<String>,
    /// **第二个图位**：装了快拆件那张外观图（今天只有 A1 mini 有）。客户端在选到版本
    /// 那一级显示它，缺则回落 `image`。见 `presetdata::Machine::image_variant`
    #[serde(default)]
    pub image_variant: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// 这台机型能用的打印板 id（`plates` 域里按 id 查）。空 = 没有板规格
    #[serde(default)]
    pub plate_ids: Vec<String>,
    /// 默认用哪一块板（塔地图按它选）。`None` = 没指定
    #[serde(default)]
    pub default_plate_id: Option<String>,
    /// `None` = 占位机型，还没配 `[dimensions]`
    #[serde(default)]
    pub dimensions: Option<Dimensions>,
    pub versions: Vec<MachineVersion>,
    /// 禁区。没有就是空数组（构建源里只有 P1S / P2S / X1C 有）
    #[serde(default)]
    pub zones: Vec<crate::presetdata::Zone>,
}

/// 层①的资产载荷根（`presets/assets.toml` 里 `path` 的基准），相对仓库根。
///
/// **它不是运行时数据**：构建期从它读产物、算 SHA/大小。
/// 2026-10-03 从 `public/assets` 搬来（产品数据资源住一起；`public/` 那个资产目录之后退役）。
pub const REPO_ASSET_ROOT: &str = "presets/assets";

/// **发布根**（`catalog.path` 的基准，即 Manifest 的 `filesRoot: ".."` 落点）—— 相对仓库根。
///
/// ★ 2026-10-04 定：**发布根 = `presets/`**。交付根（`preset-data/production/delivery/`，source.json
/// 所在目录）是它的子目录；`catalog.path` 相对发布根，客户端由 Manifest 的
/// `filesRoot` 声明跳出去 —— 锚点差异是 Resolver 的实现细节
/// （`docs/RESOURCE-ADDRESSING-ROADMAP.md` §2.4）。
pub const REPO_PUBLISH_ROOT: &str = "presets";

/// 资产在发布根下的第一段目录名：`assets/<台账 path>`。
///
/// ★ **这一段不能省**：`baseUrl` = `.../preset-data/production/delivery/`，A 类资产在 `.../presets/assets/` ——
/// 兄弟目录，必须靠这个前缀跳到正确位置。见 `docs/PUBLISH-ARCHITECTURE.md` §2.2。
const ASSET_PREFIX: &str = "assets";

/// B 类渲染产物（MKP 预设 TOML）在发布根下的目录：`delivery/mkp/presets/`。
///
/// 与 [`ASSET_PREFIX`] 对称：A 类原地不动，B 类落在 `delivery/` 里（它源里没有实体）。
pub const PRESET_DEST_DIR: &str = "delivery/mkp/presets";

/// 交付文件的**种类**（第三圈第一刀起不止一种）。
///
/// 规矩：**新增一种外部资源 = 加一个常量 + 一个落点目录**，不新增存储体系、不新增下载路径。
/// 管道、校验、归档、进度全是既有的那些。
pub mod kind {
    /// MKP 预设（随软件发布的成品内容）
    pub const PRESET: &str = "mkp_preset";
    /// 切片器预设。今天只有 BBS（`slicer = 'bbs'`、档位 `profile = 'process'`）
    pub const BBS_CONFIG: &str = "bbs_config";
    /// 测试 / 校准用的 3mf 模型
    pub const MODEL: &str = "model";
    /// 机型图标
    pub const ICON: &str = "icon";
    /// 引导图成品图（按资产 id + SHA 缓存，不进预设下载列表）
    pub const GUIDE: &str = "guide";
    /// 校准档表 OTA 份（`calibration_models.toml` 的在线副本，走 sha256 校验）
    pub const CALIBRATION_TABLE: &str = "calibration_table";
}

/// 资产在**本机**的存储策略。
///
/// 这是唯一的存储判据：由 `catalog.files[].kind` 决定，下载事务、内容索引、
/// 文本读取、状态与清理都只读它。新增资产类型必须显式落进其中一档。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoragePolicy {
    /// 预设正文：字节进内容仓库，运行索引记 path → sha；用户副本另算。
    #[default]
    Content,
    /// 固定资产：字节直接落到 `catalog.files[].path`，不进内容仓库与索引。
    Delivery,
}

/** 资产种类 → 本机存储策略。 */
pub fn storage_policy(kind: &str) -> StoragePolicy {
    match kind {
        kind::PRESET | kind::BBS_CONFIG | kind::CALIBRATION_TABLE => StoragePolicy::Content,
        _ => StoragePolicy::Delivery,
    }
}

/** 资产种类 → 发布版本索引类型。固定资产没有版本线，返回 `None`。 */
pub fn release_kind(kind: &str) -> Option<AssetKind> {
    match kind {
        kind::PRESET => Some(AssetKind::Mkp),
        kind::BBS_CONFIG => Some(AssetKind::Slicer),
        _ => None,
    }
}

/// 资产台账里的类型 → 目录里的 kind。
///
/// **返回 `None` 就是不登记**。今天三种：
///
/// - `Image`：图片**不进下载面**（整机图 / 品牌图都走 `bundled` 档随包，
///   客户端靠构建期装配拿它们，不按 URL 取）；
/// - `Guide`（2026-12-05）：引导图走云端交付，成品图按资产 id + SHA 取；
///   只有 `bundled` 档仍会在这里被 `dest_of_asset` 拦掉；
/// - `MkPreset`：MKP 预设的产物文件**已经**作为 `files` 条目进来了（B 类，
///   生成侧算的，落点 `delivery/mkp/presets/…`）—— 台账这一条只登记「哪一版叫什么、归谁」，
///   再登记一份文件条目就是同一个文件两条真相（作者 2026-10-03）。
///
/// 注意判据是**类型**，不是交付档位：`bundled` 档照样走这一支，只是被
/// [`dest_of_asset`] 在更早一步按档位拦掉。
fn kind_of_asset(asset_kind: crate::presetdata::AssetKind) -> Option<&'static str> {
    match asset_kind {
        crate::presetdata::AssetKind::SlicerProfile => Some(kind::BBS_CONFIG),
        crate::presetdata::AssetKind::Model => Some(kind::MODEL),
        crate::presetdata::AssetKind::Icon => Some(kind::ICON),
        crate::presetdata::AssetKind::Image => None,
        crate::presetdata::AssetKind::Guide => Some(kind::GUIDE),
        crate::presetdata::AssetKind::CalibrationTable => Some(kind::CALIBRATION_TABLE),
        crate::presetdata::AssetKind::MkPreset => None,
    }
}

/// 资产在**发布根**下的相对路径：`assets/<台账 path>`。
///
/// # 唯一路径语义（2026-10-04 作者裁决 C，**甲**）
///
/// 这一个值同时是**三件事**，没有第二套路由规则：
///
/// ```text
/// catalog.path │
///              ├─ 云端取哪：  <publish-root>/assets/…      （Git 仓库里的真实位置）
///              └─ 本地放哪：  <appDataDir>/assets/…        （下载落点，同一相对路径）
/// ```
///
/// **它不再按 kind 猜目录**。以前是 `mkp/<kind 目录>/<去掉类型前缀>` —— 那让
/// 同一份字节在云端与本地各有一套算法，任何目录调整都得改两处。现在台账 `path`
/// 的基准是**资产载荷根**（`presets/assets/`），而载荷根相对发布根就是 `assets/`，
/// 所以只补这一段前缀，形状原样保留。
///
/// ★ `assets/` 这一段不能省：客户端 `baseUrl` 锚在 `source.json` 所在目录
/// （`preset-data/production/delivery/`），而 A 类资产在 `presets/assets/` —— 兄弟目录，故必须带
/// `assets/` 才拼得对。见 `docs/PUBLISH-ARCHITECTURE.md` §2.2。
fn asset_dest(asset_path: &str) -> String {
    format!("{ASSET_PREFIX}/{asset_path}")
}

/// 一条资产在**发布根 / 客户端内部根**下的落点：`assets/<台账 path>`。
///
/// **两端共用这一处算法**（客户端拼 URL 与落点、工作台发布复制）。
///
/// 返回 `None` = 这一份**不进交付集合**（客户端不会去 URL 取它）。两种情形：
///
/// 1. **交付档位是 `bundled`**（作者 2026-10-03）—— 台账里登记、工作台可管，
///    但它**随程序包带进客户端、不下载不更新**（整机图 / 品牌图）。这是主路径。
/// 2. **类型在下载面没有落点**（今天的 `Image`，与上一条重叠但判据不同）。
pub fn dest_of_asset(asset: &crate::presetdata::Asset) -> Option<String> {
    if asset.delivery == crate::presetdata::assets::Delivery::Bundled {
        return None;
    }
    kind_of_asset(asset.kind).map(|_| asset_dest(&asset.path))
}

/// 一份交付文件的**身份与落点**：有这一份、它叫什么、下载它该落到哪。
///
/// # 期望值是可选的（2026-10-04）
///
/// `sha256` / `size` 只在**发布侧**登记（工作台对 `dist/` 真字节算 —— 远端目录是下载
/// 校验的权威）。**随包 bootstrap 目录不登记它们**：交付产物的字节不在这一侧，
/// 拿构建用 TOML 算出来的 SHA 只是自找不同步（它会落后于云端、把下载判成 `SHA_MISMATCH`）。
///
/// `None` = "这一侧不该为它背书"，与 `Some` 的"这是权威期望值"是两回事，类型上分得开。
/// 详见总纲 §1③「catalog 的一生：bootstrap → OTA → 当前」。
///
/// `path` 是相对**内部根**的落点（铁律 3），形状统一为 `mkp/<kind 目录>/…`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFile {
    pub kind: String,
    /// 界面上的名字与下载时用的键。**必须唯一** —— 批量下载按它分辨"哪一份成了"
    pub file_name: String,
    pub path: String,
    /**
     * 云端取字节的相对路径；缺省时用 `path`。
     *
     * 共享资产（模型等）只有一份人工源，目录条目进三个数据空间，但字节不复制：
     * `path` 仍是本机落点，`remotePath` 指回仓库里的唯一源。
     */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_path: Option<String>,
    /// `repo` = `remotePath` 相对仓库根；缺省 = 相对 `source.json` 的 `filesRoot`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_root: Option<String>,
    /// 归属机型。**非预设类的资产没有版本概念时为空串**（空串 = 不适用，不是"没查出来"）
    pub machine_id: String,
    pub version_id: String,
    /// 交付产物真字节的期望值（产品规则 §10 的校验用它）。`None` = 这一侧不登记
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl CatalogFile {
    /// 普通交付文件：远端锚就用本机落点，调用方只补业务字段。
    pub fn new(
        kind: impl Into<String>,
        path: impl Into<String>,
        file_name: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            file_name: file_name.into(),
            path: path.into(),
            remote_path: None,
            remote_root: None,
            machine_id: String::new(),
            version_id: String::new(),
            sha256: None,
            size: None,
        }
    }

    /// 下载校验的期望值。`None` **不是"校验通过"**，是"这份期望值不在这一侧"——
    /// 调用方据此跳过字节校验，交给 OTA 目录生效后的那次下载。
    pub fn expected_sha(&self) -> Option<&str> {
        self.sha256.as_deref()
    }

    /// 期望大小（也当下载水位用）。`None` = 这一侧不知道，不设上限
    pub fn expected_size(&self) -> Option<u64> {
        self.size
    }

    /// 资产发布索引里的唯一键。
    ///
    /// - MKP 预设：`机型/版本`（如 `A1/STANDARD`）；
    /// - 切片器配置：**每份配置文件独立身份**，用 `fileName`（目录保证唯一），
    ///   不再按 `machine_id` 合并——同一机型的 0.2/0.4 两份配置必须各自有版本身份。
    pub fn asset_key(&self) -> String {
        if self.kind == kind::BBS_CONFIG {
            self.file_name.clone()
        } else if self.version_id.is_empty() {
            self.machine_id.clone()
        } else {
            format!("{}/{}", self.machine_id, self.version_id)
        }
    }
}

impl Catalog {
    /// 这一代目录正式发布的 Tag 集合（排序去重，作身份/换代判据）。
    /// 空集合 = 还没发布过正式预设（随包目录 / 索引未就绪），照实说，不编。
    pub fn asset_tags(&self) -> std::collections::BTreeSet<String> {
        self.asset_releases
            .iter()
            .filter(|r| !r.tag.is_empty())
            .map(|r| r.tag.clone())
            .collect()
    }

    /// **当前资产自己的**正式 Tag 集合（版本判定只能用这一格；别的资产升级不代表这份有新版本）。
    pub fn asset_tags_for(
        &self,
        kind: AssetKind,
        asset_key: &str,
    ) -> std::collections::BTreeSet<String> {
        self.asset_releases
            .iter()
            .filter(|r| r.asset_kind == kind && r.asset_key == asset_key && !r.tag.is_empty())
            .map(|r| r.tag.clone())
            .collect()
    }

    /// 切片器文件对应的 Tag 集合：新条目按独立文件键匹配；旧日期历史按
    /// `machine_id + 内容 SHA`（当前文件或来源记录里的 SHA）只读匹配，
    /// 避免同一机型的两份配置互相串版本，也兼容旧本地来源记录。
    pub fn slicer_asset_tags_for(
        &self,
        file: &CatalogFile,
        source_sha: Option<&str>,
    ) -> std::collections::BTreeSet<String> {
        let key = file.asset_key();
        let current_sha = file.expected_sha();
        self.asset_releases
            .iter()
            .filter(|r| {
                r.asset_kind == AssetKind::Slicer
                    && !r.tag.is_empty()
                    && (r.asset_key == key
                        || (r.asset_key == file.machine_id
                            && (current_sha.is_some_and(|s| r.sha256 == s)
                                || source_sha.is_some_and(|s| r.sha256 == s))))
            })
            .map(|r| r.tag.clone())
            .collect()
    }

    /// 交付面后向兼容投影：剔除 0.0.18 的 `Asset` 严格拒收的字段（当前只有 `variants`）。
    /// 只改内存里的交付视图；源台账的 `variants` 仍保留，可继续切换变体。
    pub fn project_for_delivery(&mut self) {
        for asset in &mut self.assets {
            asset.variants.clear();
        }
        /* 0.0.18 的 Catalog 没有 compatibilityRules 字段，也不是 deny_unknown_fields：
        范围上下界不会被旧端拒收。preview 范围必须随交付目录下发，否则 dev 客户端
        只能回退到正式范围。 */
        for rule in &mut self.compatibility_rules {
            rule.baseline_fields.clear();
        }
        /* fieldManifest 是新端工作台的判据，旧端不认识；交付面不携带。 */
        self.field_manifest = None;
        /* 新体系的内容语义也不属于旧端字段表，交付面剔除，避免改旧 revision。 */
        for release in &mut self.asset_releases {
            release.target_client_versions.clear();
            release.content_kind.clear();
            release.required_fields.clear();
        }
        /* 0.0.18 要求 catalogId 与 publishSerial 同生同死；新体系不用序号，
        这里只补一个固定的兼容携带值，不参与身份 / 判定 / 时间。 */
        if self.catalog_id.is_some() {
            self.publish_serial = Some(LEGACY_DELIVERY_PUBLISH_SERIAL);
        }
    }

    /// 「云端发布」时刻的唯一来源：当前目录里有效资产 Tag 的发布时间。
    /// 空集合 / 没有时间 ⇒ `None`（界面照实说未知），不回落目录 `publishedAt` 或文件 mtime。
    pub fn latest_release_published_at(&self) -> Option<String> {
        self.asset_releases
            .iter()
            .filter(|r| r.status == ReleaseStatus::Active)
            .map(|r| r.published_at.as_str())
            .filter(|s| !s.is_empty())
            .max()
            .map(str::to_owned)
    }

    pub fn parse(bytes: &[u8]) -> Result<Catalog, AppError> {
        let catalog: Catalog = serde_json::from_slice(bytes).map_err(|e| {
            AppError::corrupted(messages::text("ui.runtime.catalog.377", &[]))
                .with_detail(e.to_string())
        })?;
        if catalog.catalog_schema != CATALOG_SCHEMA {
            return Err(AppError::corrupted(messages::text(
                "ui.runtime.catalog.378",
                &[
                    ("v1", &catalog.catalog_schema.to_string()),
                    ("v2", &CATALOG_SCHEMA.to_string()),
                ],
            )));
        }
        Ok(catalog)
    }

    /// **这份目录属于哪条发布线**（`None` = 不知道）。
    pub fn line(&self) -> Option<&str> {
        self.catalog_id.as_deref()
    }

    /// 产物形态：pretty JSON + 结尾换行（进仓库当判据资产，diff 要能看）
    pub fn to_pretty_json(&self) -> Result<String, AppError> {
        let mut s = serde_json::to_string_pretty(self).map_err(|e| {
            AppError::internal(messages::text("ui.runtime.catalog.379", &[]))
                .with_detail(e.to_string())
        })?;
        s.push('\n');
        Ok(s)
    }

    /// **② 里没有、而随包那份有的「随包」资产**，从随包那份补进这份的副本 ——
    /// 「随包那份只兜底」（作者 2026-10-16 定的口径）。
    ///
    /// # 为什么要有这么一步
    ///
    /// 随包资产（`delivery = bundled`：机型整机图、品牌图、引导图…）的**字节随程序本体走**
    /// —— 构建期复制进 `/assets/`，客户端**不下载、不更新**它（见 [`dest_of_asset`]）。
    /// 那么"它叫什么、在哪"这件事，**程序自己带着的那份目录就足以作答**；
    /// ②（从云端来的那份）只是"恰好也登记着它"。
    ///
    /// 而 ② 是 OTA 来的、可能**比程序旧**（`ensure_released` 只在缺文件时铺底；
    /// 进预设页那次后台对齐又是"指纹不一样就采用远端"，**没有先后概念**）。
    /// 于是会出现：程序里明明带着两张引导图，② 却是加它们之前的那一版 ⇒ 界面上
    /// 找 id 找不到、图凭空消失（2026-10-16 实测，作者：「诶图片不见了」）。
    /// 补上这一条之后，**随包的东西不再依赖任何一份云端文件**。
    ///
    /// # 只补 bundled，且**② 里有的绝不动**
    ///
    /// - 缺的是 `bundled` ⇒ 补（它的字节就在程序里，补了立刻能显示）；
    /// - 缺的是别的（进交付集合、要按需下载的那些）⇒ **不补** —— 那些要配云端字节
    ///   与 `files[]` 才成立，凭空补一条只会给出一个下不到的条目（"不下载不使用"）；
    /// - ② 里**已经有**同 id 的 ⇒ 一个字不动（② 是运行时的真值，铁律 4）。
    pub fn with_missing_bundled_from(&self, embedded: &Catalog) -> Catalog {
        let mut out = self.clone();
        for asset in &embedded.assets {
            if asset.delivery != crate::presetdata::assets::Delivery::Bundled {
                continue;
            }
            if out.assets.iter().any(|a| a.id == asset.id) {
                continue;
            }
            out.assets.push(asset.clone());
        }
        /*
         * 占位图也只补空位：老目录认得这张资产、却没有 LQIP 时，随包那份可以提供；
         * 目录里根本没有这条资产就不补 —— 不能凭空造一张"这版还没有的图"。
         */
        for (id, url) in &embedded.asset_lqip {
            if out.asset_lqip.contains_key(id) {
                continue;
            }
            if out.assets.iter().any(|a| a.id.eq_ignore_ascii_case(id)) {
                out.asset_lqip.insert(id.clone(), url.clone());
            }
        }
        /*
         * **分组也要兜底**（2026-10-16）：客户端靠 `catalog.groups` 挑图（不认文件名），
         * ② 若比程序旧（还没有这一组），那套引导图就会"两张图都在、却不知道哪张是浅色"
         * —— 与资产那条同一个病。补法同样保守：**id 不在 out 里**、且**成员在补完后的
         * `assets` 里都找得到**的组才补（否则凭空造出一条指着不存在资产的登记）。
         */
        for g in &embedded.groups {
            if out.groups.iter().any(|x| x.id == g.id) {
                continue;
            }
            let all_present = g.members.iter().all(|m| {
                out.assets
                    .iter()
                    .any(|a| a.id.eq_ignore_ascii_case(m.asset.trim()))
            });
            if all_present {
                out.groups.push(g.clone());
            }
        }
        /*
         * **教程也只补空位**：老目录还没有这一格（或这一条教程）时，随包那份能提供；
         * ② 里已有的 id 一个字不动。补之前看它在补完后的 assets 里全找得到。
         */
        for t in &embedded.tutorials {
            if out
                .tutorials
                .iter()
                .any(|x| x.id.eq_ignore_ascii_case(&t.id))
            {
                continue;
            }
            let all_present = t.pages.iter().all(|p| {
                out.assets
                    .iter()
                    .any(|a| a.id.eq_ignore_ascii_case(p.asset.trim()))
            });
            if all_present {
                out.tutorials.push(t.clone());
            }
        }
        /*
         * **机型的图位也要兜底**（2026-10-30 作者：「随包的到底受不受云端的影响？
         * 云端的比较旧、随包的比较新，会被覆盖吗」）。
         *
         * 上面那条只补了 `assets` / `groups`，机型自己的 `image` / `imageVariant` /
         * `icon` 是**机型行上的字段**，② 旧 ⇒ 那几格是 `None` ⇒ 首页查不到图、
         * 一路回落到品牌字标。2026-10-30 补 P2S / X1C 外观图时正撞上这条：
         * 程序里带着图、盘上那份目录（第 1 号）里 `image` 还是空，界面上就是没图。
         *
         * 补法同口径，**只补空位、② 说了话就一个字不动**：
         * - ② 那台机型的 `image` 是 `None` 且随包那份有 ⇒ 抄随包那份的；
         * - `imageVariant` / `icon` 同理；
         * - ② 里根本没有这台机型（停用了 / 新加的）⇒ **不补** —— 机型在不在是目录说了算。
         */
        for m in &mut out.machines {
            let Some(src) = embedded.machines.iter().find(|x| x.id == m.id) else {
                continue;
            };
            if m.image.is_none() {
                m.image = src.image.clone();
            }
            if m.image_variant.is_none() {
                m.image_variant = src.image_variant.clone();
            }
            if m.icon.is_none() {
                m.icon = src.icon.clone();
            }
        }
        out
    }
}

impl Catalog {
    /// 从**层①**构建：`<repo>/presets`（源定义）+ `crates/preset/assets/presets`（交付产物真字节）。
    ///
    /// 产物字节取**入库**的那一份（`BUILTIN_PRESETS` 编进二进制的同一批文件）——
    /// `preset-data/production/delivery/` 是本机 gitignore 掉的暂存，进不了 CI，不能当判据输入。
    /// 每个机型版本都必须配齐产物，缺一份就失败 —— 宁可红着，不让目录里出现
    /// 「版本在、文件没有」这种静默的坑（那正是要收掉的旧账）。
    pub fn build_from_repo(repo_root: &Path) -> Result<Catalog, AppError> {
        Self::build_from_repo_with_cache(repo_root, None)
    }

    /// 与 [`Self::build_from_repo`] 同一条构造路径，额外接受进程级共享缓存。
    /// 引导图（即便随包侧 `FileHashes::None`）仍按真字节算 SHA 与 LQIP，
    /// 传 `Some(&FileHashCache::new())` 可让预检等高频命令跨请求复用这 13 张图的编解码；
    /// `None` 是无缓存原行为（CLI / 测试沿用）。输出字节完全一致。
    pub(crate) fn build_from_repo_with_cache(
        repo_root: &Path,
        cache: Option<&FileHashCache>,
    ) -> Result<Catalog, AppError> {
        let mut presets =
            crate::presetdata::Presets::load_from(&repo_root.join(REPO_PUBLISH_ROOT))?;
        // 资产载荷根（`presets/assets.toml` 里 `path` 的基准）。**只有构建期有仓库时才给得出** ——
        // 用户机器上那份定义还在，但载荷没有：那种时候资产一律表现为"还没下载"，
        // catalog 里登记的是"应该有这些文件"，不是"这些文件已经在了"。
        presets.set_asset_root(&repo_root.join(REPO_ASSET_ROOT));
        let assets = repo_root
            .join("crates")
            .join("preset")
            .join("assets")
            .join("presets");
        /*
         * **随包 bootstrap 目录：不读交付产物字节、不算 SHA**（2026-10-04）。
         *
         * `artifacts_dir`（`crates/preset/assets/presets/`）是构建用 TOML，不是客户端内置的
         * 最终资源（`mkp/` 初始为空是铁律 3）。以前拿它的真字节算 SHA 写进随包目录，
         * 那份期望值注定与云端不同步、下载必 `SHA_MISMATCH`。
         *
         * 于是走 `FileHashes::None`：条目照出（`get_version_files` 要用），`sha256`/`size`
         * 留 `None` —— 期望值归 OTA 目录。产物存在性由 `tests/builtin_presets_match_dir.rs`
         * 与工作台 `presets/rendered` 判据守着（旧 `gen-presets --check` 已退役）。
         */
        let (catalog, missing) = Self::collect(&presets, &assets, FileHashes::None, cache);
        if let Some(first) = missing.first() {
            return Err(AppError::not_found(messages::text(
                "ui.runtime.catalog.380",
                &[("first", &first.to_string())],
            )));
        }
        // 随包那份也要带「最低正式客户端版本」—— 客户端首启释放的就是它。
        // 查不到就留空：这一层不裁决"能不能发"（那是发布闸 ⑫ 的事）。
        let rules = crate::runtime::structure::RuleTable::load_from_repo(repo_root)?;
        let mut catalog = catalog.finalize();
        catalog.apply_min_client(&rules);
        catalog.source_channel = Some("official".to_owned());
        Ok(catalog)
    }

    /// 从**已加载的预设源 + 一个产物目录**构建（**发布侧**语义）。
    ///
    /// - 安装包侧已改走 [`Catalog::build_from_repo`]（随包 bootstrap 目录，不算 SHA）；
    /// - 发布侧（工作台 `wb_publish`）：产物目录 = `delivery/mkp/presets`（与客户端落点同形），
    ///   **宽松**——没有产物的版本是合法状态（交付集合本来就不含它），跳过。
    ///
    /// 保留这个严格版是**给手工/未来的严格发布**用；当前工作台只调宽松版。
    pub fn build_from_presets(
        presets: &crate::presetdata::Presets,
        artifacts_dir: &Path,
    ) -> Result<Catalog, AppError> {
        let (catalog, missing) =
            Self::collect(presets, artifacts_dir, FileHashes::FromArtifacts, None);
        if let Some(first) = missing.first() {
            return Err(AppError::not_found(messages::text(
                "ui.runtime.catalog.381",
                &[("first", &first.to_string())],
            )));
        }
        Ok(catalog.finalize())
    }

    /// 宽松版：没有产物的版本合法，只登记真实存在的产物。工作台发布 `dist/catalog.json` 用它。
    ///
    /// **对真字节算 SHA**（发布侧是期望值的权威）。
    pub fn build_from_presets_lenient(
        presets: &crate::presetdata::Presets,
        artifacts_dir: &Path,
    ) -> Catalog {
        Self::build_from_presets_lenient_with_cache(presets, artifacts_dir, None)
    }

    /// 与 [`Self::build_from_presets_lenient`] 同一条构造路径，额外接受一次调用内的
    /// 文件哈希缓存；`None` 就是无缓存的原行为（CLI / 测试沿用）。输出字节完全一致。
    pub(crate) fn build_from_presets_lenient_with_cache(
        presets: &crate::presetdata::Presets,
        artifacts_dir: &Path,
        cache: Option<&FileHashCache>,
    ) -> Catalog {
        let (catalog, _) = Self::collect(presets, artifacts_dir, FileHashes::FromArtifacts, cache);
        catalog.finalize()
    }

    /// 走一遍源 + 产物目录。返回目录与**缺失清单**（严格/宽松由调用方裁决）。
    ///
    /// definition 直接从已加载的 [`crate::presetdata::Presets`] 抄——那里是**加载期校验过**
    /// 的定义（id 唯一、引用落地、布局双射），catalog 不做第二次校验：同一份数据两套门禁,
    /// 就会有两套不同的答案。
    ///
    /// [`FileHashes`] 说**交付文件的期望值这一侧该不该算**：发布侧对真字节算
    /// （`FromArtifacts`），随包 bootstrap 侧不算（`None`）。见 [`CatalogFile`] 的说明。
    fn collect(
        presets: &crate::presetdata::Presets,
        artifacts_dir: &Path,
        hashes: FileHashes,
        cache: Option<&FileHashCache>,
    ) -> (Catalog, Vec<String>) {
        // 品牌显示名：机型文件里写的是 id，给人看的是 brands.toml 里的名字（与 get_machines 同一条）
        let brands: std::collections::HashMap<&str, &str> = presets
            .catalog
            .brands()
            .iter()
            .map(|b| (b.id.as_str(), b.name.as_str()))
            .collect();

        let mut machines = Vec::new();
        let mut files = Vec::new();
        let mut generated_at_by_file = BTreeMap::new();
        let mut missing = Vec::new();
        let mut asset_lqip = BTreeMap::new();

        for m in presets.catalog.machines() {
            /*
             * **停用的机型整台不进目录**（2026-10-30）：机型与它的预设文件都不发。
             * 客户端因此看不到它（`getMachines` 读的就是这份目录），后处理也查不到它
             * （`hook` 按"目录里没有这台机型"拒绝）。源文件照留、引用都不用动 ——
             * 重新启用 = 去掉 `enabled = false` 再发一版。
             */
            if !m.enabled {
                continue;
            }
            machines.push(CatalogMachine {
                id: m.id.clone(),
                display: if m.display.trim().is_empty() {
                    m.id.clone()
                } else {
                    m.display.clone()
                },
                name: m.name.clone(),
                brand: brands
                    .get(m.brand.as_str())
                    .map(|s| (*s).to_owned())
                    .unwrap_or_else(|| m.brand.clone()),
                default_bundle: m.default_bundle.clone(),
                external_aliases: m.external_aliases.clone(),
                image: m.image.clone(),
                image_variant: m.image_variant.clone(),
                icon: m.icon.clone(),
                plate_ids: m.plate_ids.clone(),
                default_plate_id: m.default_plate_id.clone(),
                dimensions: m.dimensions.clone(),
                versions: m.versions.clone(),
                zones: presets
                    .catalog
                    .zones(&m.id)
                    .map(<[crate::presetdata::Zone]>::to_vec)
                    .unwrap_or_default(),
            });

            for v in &m.versions {
                let file_name = crate::presetdata::mkp_file_name(&m.id, &v.id);
                let (sha256, size) = match file_read(artifacts_dir, &file_name, hashes, cache) {
                    Ok(hit) => hit,
                    Err(e) => {
                        missing.push(format!("{} / {}（{}）", m.id, v.id, e));
                        continue;
                    }
                };
                if let Some(at) = generated_at_of(presets.root(), &file_name) {
                    generated_at_by_file.insert(file_name.clone(), at);
                }
                files.push(CatalogFile {
                    kind: kind::PRESET.to_owned(),
                    path: format!("{PRESET_DEST_DIR}/{file_name}"),
                    file_name,
                    machine_id: m.id.clone(),
                    version_id: v.id.clone(),
                    sha256,
                    size,
                    ..Default::default()
                });
            }
        }

        // 资产载荷（第三圈第一刀：切片器预设 / BBS）。
        // **登记的是盘上真文件的字节**：定义说有、文件不在 = 缺失（交给调用方裁决严格还是宽松），
        // 绝不登记一个"应该在但没见到"的条目——那等于把期望值编进目录里。
        for asset in presets.delivery_assets() {
            let Some(kind) = kind_of_asset(asset.kind) else {
                continue;
            };
            let Ok(full) = presets.assets.resolve(asset) else {
                missing.push(format!(
                    "资产 {}（{}）：这一侧没有资产载荷根",
                    asset.id, asset.path
                ));
                continue;
            };
            let Some(file_name) = Path::new(&asset.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
            else {
                missing.push(format!(
                    "资产 {}（{}）：路径取不出文件名",
                    asset.id, asset.path
                ));
                continue;
            };
            /*
             * 引导图是图片缓存的身份来源：哪怕这一侧是随包 bootstrap 目录，也要按真字节
             * 算出 SHA（图本体在仓库里，与发布侧是同一份字节）。预设文件的期望值仍只归
             * 发布目录，所以那条老口径一点不动。
             */
            let (sha256, size) = if asset.kind == crate::presetdata::AssetKind::Guide {
                match read_guide(&full, cache) {
                    Ok((sha, len, lqip)) => {
                        if let Some(url) = lqip {
                            asset_lqip.insert(asset.id.clone(), url);
                        }
                        (Some(sha), Some(len))
                    }
                    Err(_) => {
                        missing.push(::postprocess::diag::messages::text(
                            "ui.runtime.catalog.asset_payload_missing",
                            &[("id", &asset.id), ("path", &asset.path)],
                        ));
                        continue;
                    }
                }
            } else {
                match hashes {
                    // 发布侧：对载荷真字节算期望值
                    FileHashes::FromArtifacts => match read_hashed(&full, cache) {
                        Ok((sha, len)) => (Some(sha), Some(len)),
                        Err(_) => {
                            missing.push(::postprocess::diag::messages::text(
                                "ui.runtime.catalog.asset_payload_missing",
                                &[("id", &asset.id), ("path", &asset.path)],
                            ));
                            continue;
                        }
                    },
                    // 随包侧：不算 —— 期望值归 OTA 目录（见 [`CatalogFile`]）
                    FileHashes::None => (None, None),
                }
            };
            files.push(CatalogFile {
                kind: kind.to_owned(),
                path: asset_dest(&asset.path),
                file_name,
                /* 共享资产只有一份人工源（presets/assets/…），交付目录不复制副本；
                远端取字节指回仓库唯一源。 */
                remote_path: Some(format!("presets/assets/{}", asset.path)),
                remote_root: Some("repo".to_owned()),
                machine_id: asset.machine_id.clone().unwrap_or_default(),
                version_id: String::new(),
                sha256,
                size,
            });
        }

        (
            Catalog {
                catalog_schema: CATALOG_SCHEMA,
                revision: String::new(),
                // 发布时刻只归发布侧盖 —— 构建出来的目录（随包 / 预检）一律不带
                published_at: None,
                brands: presets.catalog.brands().to_vec(),
                machines,
                /* 资产与套餐都收窄到**交付面**：停用机型连同它的套餐、它的独占资产
                一起退出（作者口径 2026-11-07）。源文件照留，只是不进目录。 */
                assets: presets.delivery_assets().into_iter().cloned().collect(),
                groups: presets.assets.groups().to_vec(),
                tutorials: presets.tutorials.items().to_vec(),
                asset_lqip,
                bundles: presets.delivery_bundles().into_iter().cloned().collect(),
                registry: CatalogRegistry {
                    params: presets.registry.params().to_vec(),
                    tabs: presets.registry.tabs().to_vec(),
                    layout: presets.registry.layout().to_vec(),
                },
                plates: presets.catalog.plates().cloned().collect(),
                files,
                generated_at_by_file,
                // 两格都由 `finalize` 收口（签名从自己算；最低版本由发布侧查规则表填）
                structure_signature: String::new(),
                field_manifest: None,
                min_client_version: None,
                /*
                 * **构建出来的目录不带发布身份**（2026-10-28）：它回答不了"这是哪条线的
                 * 第几次发布"—— 那是发布事务的事（`publish_into` 从账本抄进来）。
                 * 随包 bootstrap 也走这条路 ⇒ 它要么是发布产物（带身份），要么老实说不知道。
                 */
                catalog_id: None,
                publish_serial: None,
                /* 构建出的目录不带发布身份：通道/开发修订由发布侧或测试服务注入，
                发布索引与兼容规则由后续阶段从 Tag / 规则表填入。 */
                source_channel: None,
                development_revision: None,
                asset_releases: Vec::new(),
                compatibility_rules: Vec::new(),
                source_updated_at: None,
                source_updated_commit: None,
                asset_source_snapshots: BTreeMap::new(),
            },
            missing,
        )
    }

    /// 收口。构建路径（严格/宽松）与将来的手工组装都从这里过 ——
    /// revision 与结构签名的算法各只有这一处。
    ///
    /// 签名的样本是**自己**（`to_value(&self)`）而不是随包那份：随包那份是上一代的
    /// 产物，拿它算出来的是上一代的结构 —— 那正好会漏掉"这一次改了结构"。
    /// 自指没问题：`structureSignature` 有 `#[serde(default)]`，它进不了必填清单。
    pub(crate) fn finalize(mut self) -> Catalog {
        self.field_manifest = None;
        self.structure_signature = crate::runtime::structure::signature_of_catalog(&self);
        self.field_manifest = Some(crate::runtime::structure::field_manifest_of_catalog(&self));
        self.revision = revision_of(&self);
        self
    }

    /// 把规则表登记的最低客户端版本与兼容性规则副本填进来（发布侧与构建侧各调一次）。
    ///
    /// **查不到就留 `None`** —— 这一层不裁决"能不能发"，那是发布闸 ⑫ 的事。
    /// 但发出去的目录不会缺它：闸红着就出不了门。
    ///
    /// 兼容规则副本是目录内容（进 `revision_of`），填完必须重算指纹；
    /// `min_client_version` 本身不进指纹，但重算一并覆盖，保持指纹与内容同源。
    pub fn apply_min_client(&mut self, rules: &crate::runtime::structure::RuleTable) {
        self.min_client_version = rules
            .rule_of(&self.structure_signature)
            .map(|r| r.min_client.clone());
        self.compatibility_rules = rules.compatibility_rules();
        self.revision = revision_of(self);
    }

    /// 写入正式发布索引并重算指纹。索引是目录内容（进 `revision_of`）——
    /// 发布定稿在快照 revision 之前调用它，保证写盘的字节与账本记的是同一代。
    pub fn set_asset_releases(&mut self, releases: Vec<AssetRelease>) {
        self.asset_releases = releases;
        self.revision = revision_of(self);
    }

    /// 在 `project_for_delivery()` 等会改动指纹输入的操作之后重算 `revision`。
    /// 生成候选与发布定稿必须都走这一步，否则同一份源会算出两个不同的指纹。
    pub fn refresh_revision(&mut self) {
        self.revision = revision_of(self);
    }

    /* ---------- 消费端的只读访问面（ipc/presets 的九条命令从这里出数） ---------- */

    /// 按 ID 找机型。**别名不走这里** —— 别名是外部叫法，不是主键
    pub fn machine(&self, id: &str) -> Option<&CatalogMachine> {
        self.machines.iter().find(|m| m.id == id)
    }

    /// 品牌清单
    pub fn brands(&self) -> &[crate::presetdata::Brand] {
        &self.brands
    }

    /// 资产定义清单
    pub fn assets(&self) -> &[Asset] {
        &self.assets
    }

    /// 套餐定义清单
    pub fn bundles(&self) -> &[Bundle] {
        &self.bundles
    }

    /// 参数定义清单
    pub fn params(&self) -> &[ParamDef] {
        &self.registry.params
    }

    /// 显示用的机型名：`display` 空串当"没有"，给 id
    pub fn display_of(m: &CatalogMachine) -> &str {
        if m.display.trim().is_empty() {
            &m.id
        } else {
            m.display.as_str()
        }
    }

    /// 按 id 取资产。**大小写不敏感**（与 presetdata 的 `Assets::get` 同一口径——
    /// 机型文件引用时不保证大小写一致）
    pub fn asset(&self, id: &str) -> Option<&Asset> {
        let want = id.trim().to_lowercase();
        self.assets.iter().find(|a| a.id.to_lowercase() == want)
    }

    /// 按 id 取套餐。**大小写不敏感**（与 presetdata 的 `Bundles::get` 同一口径）
    pub fn bundle(&self, id: &str) -> Option<&Bundle> {
        let want = id.trim().to_lowercase();
        self.bundles.iter().find(|b| b.id.to_lowercase() == want)
    }

    /// 按全局主键找参数定义
    pub fn param(&self, key: &str) -> Option<&ParamDef> {
        self.registry.params.iter().find(|p| p.key == key)
    }

    /// 一个 section 的中文名与组内序（中文名与顺序的唯一权威是 `[[tabs]]`，
    /// `layout_schema` 全文没有 label / order——与 ParamRegistry::section_meta 同一条）
    pub fn section_meta(&self, section_id: &str) -> Option<&crate::presetdata::SectionMeta> {
        self.registry
            .tabs
            .iter()
            .flat_map(|t| t.sections.iter())
            .find(|s| s.id == section_id)
    }

    /// 某个机型版本的交付文件条目。MKP 产物的路径由 catalog 登记给出，
    /// **不再由命名规则重算** —— 首屏唯一数据源 = catalog（总纲判据 4）
    pub fn file_of(&self, machine_id: &str, version_id: &str) -> Option<&CatalogFile> {
        self.files
            .iter()
            .find(|f| f.machine_id == machine_id && f.version_id == version_id)
    }
}

/// 对 definition + files 的稳定序列化取摘要。`revision` 本身不在输入里，没有自指问题。
/// definition 在输入里：改字段定义、挪布局、换套餐，检查更新都看得见
///
/// ★ **发布身份（`catalogId` / 正式 Tag）刻意不进这里**（作者 2026-10-28）：
///   `revision` 是内容指纹，同内容重发不许变；序号是另一件事（顺序，不是内容）。
///   两者混一个数，就又回到"一个字段同时回答三个问题"的老毛病。
fn revision_of(catalog: &Catalog) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Payload<'a> {
        brands: &'a [crate::presetdata::Brand],
        machines: &'a [CatalogMachine],
        assets: &'a [Asset],
        /// ★ 分组也在指纹里：改组（换成员）必须是"检查更新看得见"的一次变化 ——
        /// 不然云端换了组，客户端比 `revision` 说"已是最新"，那套图就一直是旧的
        groups: &'a [crate::presetdata::Group],
        /// 教程同样在指纹里：改了文案 / 步骤 / 页序，客户端检查更新必须看得见
        tutorials: &'a [crate::presetdata::Tutorial],
        asset_lqip: &'a BTreeMap<String, String>,
        bundles: &'a [Bundle],
        registry: &'a CatalogRegistry,
        plates: &'a [crate::presetdata::Plate],
        files: &'a [CatalogFile],
        /// 生成时间也是目录描述的一份事实：老目录没有这一格、新目录有，
        /// 不纳入指纹的话客户端刷新会判「已是最新」，永远拿不到它。
        generated_at_by_file: &'a BTreeMap<String, String>,
        /// 兼容规则是目录内容：规则变了检查更新必须看得见。
        compatibility_rules: &'a [CompatibilityRule],
        /* 发布索引不进指纹：它是"哪个 Tag 是哪一版"的元数据（与发布身份同类），
        不是预设内容。纳入会让每次重算因 publishedAt/commitSha 不同而 revision 永远
        对不上，破坏发布幂等。索引变化随整份 catalog 字节下发，客户端照样读得到。 */
    }
    /* 客户端适用范围不进内容指纹：它与资产身份独立变化（改范围不换代、不发新 Tag）。
    指纹只看规则的身份性字段；上限值变化时目录字节随下发Refresh，revision 保持稳定。 */
    let fingerprint_rules: Vec<CompatibilityRule> = catalog
        .compatibility_rules
        .iter()
        .map(|r| CompatibilityRule {
            max_client_exclusive: None,
            preview_min_client: None,
            preview_max_client_exclusive: None,
            baseline_fields: Vec::new(),
            ..r.clone()
        })
        .collect();
    let bytes = serde_json::to_vec(&Payload {
        brands: &catalog.brands,
        machines: &catalog.machines,
        assets: &catalog.assets,
        groups: &catalog.groups,
        tutorials: &catalog.tutorials,
        asset_lqip: &catalog.asset_lqip,
        bundles: &catalog.bundles,
        registry: &catalog.registry,
        plates: &catalog.plates,
        files: &catalog.files,
        generated_at_by_file: &catalog.generated_at_by_file,
        compatibility_rules: &fingerprint_rules,
    })
    .unwrap_or_default();
    hex(&Sha256::digest(&bytes))[..16].to_owned()
}

/// SHA256 摘要的 hex 字符串。构建器算指纹、delivery 校验落盘字节，共用这一条实现
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 一级 stat 索引的一条：`路径 + mtime + size` 对应的内容 SHA。
///
/// 命中即直接返回，连读盘都跳过；mtime 或 size 任一不符就重读重算并替换。
#[derive(Debug, Clone)]
struct StatEntry {
    mtime: Option<SystemTime>,
    size: u64,
    sha256: String,
}

/// 进程级内容寻址共享缓存（工作台档多条命令、多个 `spawn_blocking` 线程共用）。
///
/// 两级索引：
/// - **stat 索引** `PathBuf → StatEntry`：先 `metadata` 核对 `mtime + size`，
///   命中不读盘、不哈希；变了才重读重算并替换，绝不跨请求复用陈旧读盘结果。
/// - **内容寻址索引** `sha256 → Arc<Option<String>>`（LQIP）：同一份内容无论多少路径
///   引用、跨多少条命令，引导图解码 / 缩放 / WebP 编码只做一次。
///
/// 只存进程内存，不写盘；用 `Arc` + `Mutex` 满足 `Send + Sync`。
/// 锁只在查表 / 插入时短暂持有，读盘与哈希都在锁外。
#[derive(Debug, Default)]
struct AssetCache {
    entries: Mutex<HashMap<PathBuf, StatEntry>>,
    lqip_by_sha: Mutex<HashMap<String, Arc<Option<String>>>>,
}

impl AssetCache {
    fn stat(&self, path: &Path) -> Result<StatEntry, std::io::Error> {
        let meta = std::fs::metadata(path)?;
        let mtime = meta.modified().ok();
        let size = meta.len();
        if let Some(hit) = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
        {
            if hit.mtime == mtime && hit.size == size {
                return Ok(hit.clone());
            }
        }
        let bytes = std::fs::read(path)?;
        let entry = StatEntry {
            mtime,
            size: bytes.len() as u64,
            sha256: hex(&Sha256::digest(&bytes)),
        };
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), entry.clone());
        Ok(entry)
    }

    fn lqip(&self, path: &Path) -> Result<Option<String>, std::io::Error> {
        let entry = self.stat(path)?;
        if let Some(hit) = self
            .lqip_by_sha
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&entry.sha256)
        {
            return Ok((**hit).clone());
        }
        // 内容寻址未命中：读盘算一次，按内容 sha256 归档。
        let bytes = std::fs::read(path)?;
        let result = Arc::new(lqip_data_url(&bytes));
        let out = (*result).clone();
        self.lqip_by_sha
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(entry.sha256.clone(), result);
        Ok(out)
    }
}

/// 进程级共享缓存的轻量句柄。
///
/// `new()` 绑定进程内唯一一份 [`AssetCache`]（[`OnceLock`] 懒初始化），
/// 于是所有命令、所有工作线程共享同一份 stat 与内容寻址索引；
/// 对外方法与 `Option<&FileHashCache>` 调用链保持不变，天然 `Send + Sync`。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FileHashCache;

impl FileHashCache {
    fn asset() -> &'static AssetCache {
        static ASSET_CACHE: OnceLock<AssetCache> = OnceLock::new();
        ASSET_CACHE.get_or_init(AssetCache::default)
    }

    #[cfg_attr(not(feature = "workbench"), allow(dead_code))]
    pub(crate) fn new() -> Self {
        Self
    }

    /// 读盘算 SHA256 与字节数；命中「路径 + mtime + size」则复用。
    /// 任何读盘失败按原语义明确报错，不退化成「大概一致」。
    pub(crate) fn sha256_and_size(&self, path: &Path) -> Result<(String, u64), std::io::Error> {
        let e = Self::asset().stat(path)?;
        Ok((e.sha256, e.size))
    }

    /// 引导图 LQIP：按内容 sha256 复用，同一份内容只解码 / 编码一次。
    pub(crate) fn lqip(&self, path: &Path) -> Result<Option<String>, std::io::Error> {
        Self::asset().lqip(path)
    }
}

/// 读盘算 `(sha256, size)`；`cache` 为 `Some` 时命中「路径 + mtime + size」即复用。
fn read_hashed(
    path: &Path,
    cache: Option<&FileHashCache>,
) -> Result<(String, u64), std::io::Error> {
    match cache {
        Some(c) => c.sha256_and_size(path),
        None => {
            let bytes = std::fs::read(path)?;
            Ok((hex(&Sha256::digest(&bytes)), bytes.len() as u64))
        }
    }
}

/// 引导图：一次拿到 `(sha256, size, lqip)`，三者都随同一份缓存复用。
fn read_guide(
    path: &Path,
    cache: Option<&FileHashCache>,
) -> Result<(String, u64, Option<String>), std::io::Error> {
    match cache {
        Some(c) => {
            let (sha, size) = c.sha256_and_size(path)?;
            let lqip = c.lqip(path)?;
            Ok((sha, size, lqip))
        }
        None => {
            let bytes = std::fs::read(path)?;
            Ok((
                hex(&Sha256::digest(&bytes)),
                bytes.len() as u64,
                lqip_data_url(&bytes),
            ))
        }
    }
}

/// 从成品图生成一张 24px 级的 WebP 占位图（data URL）。
///
/// 这一步只在构建期跑：图本体来自 `presets/assets/`，随机性为零，同一批字节必得同一串。
/// 失败就当没有占位图 —— 客户端那条路本来就允许缺 LQIP。
fn lqip_data_url(bytes: &[u8]) -> Option<String> {
    use image::{GenericImageView, ImageEncoder};

    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = img.dimensions();
    let longest = w.max(h).max(1);
    const MAX: u32 = 24;
    let scale = MAX as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let small = img
        .resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
        .blur(0.6);

    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .write_image(
            small.to_rgba8().as_raw(),
            small.width(),
            small.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(format!("data:image/webp;base64,{}", base64_encode(&out)))
}

/// 不带依赖的 base64 编码（LQIP 生成与图片缓存的 data URL 共用）。
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    match bytes.len() - i {
        1 => {
            let n = (bytes[i] as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push_str("==");
        }
        2 => {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// 交付文件的期望值（`sha256` / `size`）这一侧该不该算。
///
/// 两个构建入口各选一边，见 [`CatalogFile`] 的长注释：
/// - [`FileHashes::FromArtifacts`] —— 发布侧（产物就在手边，期望值的权威）；
/// - [`FileHashes::None`] —— 随包 bootstrap 侧（产物不在这一侧，期望值归 OTA 目录）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileHashes {
    FromArtifacts,
    None,
}

/// 一份产物的生成时刻。交付产物是确定性字节、不带 `# generated_at`，
/// 所以从同一版本的内核产物头读；读不到就 `None`，不拿发布时间或 mtime 顶。
fn generated_at_of(presets_root: &Path, file_name: &str) -> Option<String> {
    let repo_path = presets_root
        .parent()
        .map(|p| p.join("crates/preset/assets/presets").join(file_name));
    /* 工作台影子根不在仓库下：走唯一的入库产物目录解析（只在 workbench 档编进来）。 */
    #[cfg(feature = "workbench")]
    let candidates = vec![
        repo_path,
        Some(preset::generate::assets_dir().join(file_name)),
    ];
    #[cfg(not(feature = "workbench"))]
    let candidates = vec![repo_path];
    for path in candidates.into_iter().flatten() {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Some(at) = preset::read::parse_generated_at_from_content(&text) {
                return Some(at);
            }
        }
    }
    None
}

/// 一份入库产物的 `(sha256, size)`：**算不算**由 [`FileHashes`] 定，
/// **在不在**两种情况都要查（"版本在、文件没有"是静默的坑，两种目录都不许出现）。
fn file_read(
    dir: &Path,
    file_name: &str,
    hashes: FileHashes,
    cache: Option<&FileHashCache>,
) -> Result<(Option<String>, Option<u64>), String> {
    match hashes {
        FileHashes::FromArtifacts => match read_hashed(&dir.join(file_name), cache) {
            Ok((sha, len)) => Ok((Some(sha), Some(len))),
            Err(_) => Err(file_name.to_owned()),
        },
        // 随包侧只确认存在性（不读字节）——期望值归 OTA 目录
        FileHashes::None => match dir.join(file_name).exists() {
            true => Ok((None, None)),
            false => Err(file_name.to_owned()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_hash_cache_hits_and_invalidates_on_change() {
        let dir = std::env::temp_dir().join(format!(
            "mkpse_hash_cache_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blob.bin");
        let cache = AssetCache::default();

        crate::fsx::atomic::atomic_write(&path, b"alpha").unwrap();
        let e1 = cache.stat(&path).unwrap();
        assert_eq!(e1.size, 5);
        assert_eq!(e1.sha256, hex(&Sha256::digest(b"alpha")));
        // 命中：同一份缓存再算一次结果一致（缓存条目应被复用）
        let e1_again = cache.stat(&path).unwrap();
        assert_eq!(
            (e1_again.sha256.clone(), e1_again.size),
            (e1.sha256.clone(), e1.size)
        );
        assert_eq!(cache.entries.lock().unwrap().len(), 1);

        // 内容变了、字节数一样 ⇒ 靠 mtime 失效重算（等 1 秒保证 Windows mtime 变化）
        std::thread::sleep(std::time::Duration::from_millis(1100));
        crate::fsx::atomic::atomic_write(&path, b"beta!").unwrap();
        let e2 = cache.stat(&path).unwrap();
        assert_eq!(e2.size, 5);
        assert_eq!(e2.sha256, hex(&Sha256::digest(b"beta!")));
        assert_ne!(e2.sha256, e1.sha256, "变了的内容不能被旧缓存命中");
        assert_eq!(cache.entries.lock().unwrap().len(), 1, "失效后替换而非堆积");

        // 不存在的文件按原语义明确报错
        assert!(cache.stat(&dir.join("missing.bin")).is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_hash_cache_handles_share_the_process_cache() {
        let dir = std::env::temp_dir().join(format!(
            "mkpse_shared_cache_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shared.bin");
        crate::fsx::atomic::atomic_write(&path, b"same-content").unwrap();

        // 两条独立句柄必须命中同一进程级缓存：先写后改，第二条句柄立即看到新 sha
        let a = FileHashCache::new();
        let b = FileHashCache::new();
        let (sha1, size1) = a.sha256_and_size(&path).unwrap();
        assert_eq!(b.sha256_and_size(&path).unwrap(), (sha1.clone(), size1));

        std::thread::sleep(std::time::Duration::from_millis(1100));
        crate::fsx::atomic::atomic_write(&path, b"changed-content").unwrap();
        let (sha2, size2) = b.sha256_and_size(&path).unwrap();
        assert_ne!(sha2, sha1);
        assert_eq!(a.sha256_and_size(&path).unwrap(), (sha2, size2));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lqip_is_reused_by_content_across_paths() {
        let dir = std::env::temp_dir().join(format!(
            "mkpse_lqip_cache_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // 两份内容完全相同、路径不同的引导图（哪怕不是合法图片，LQIP 统一返回 None）
        let p1 = dir.join("a.bin");
        let p2 = dir.join("b.bin");
        crate::fsx::atomic::atomic_write(&p1, b"identical bytes").unwrap();
        crate::fsx::atomic::atomic_write(&p2, b"identical bytes").unwrap();

        let cache = AssetCache::default();
        assert_eq!(cache.lqip(&p1).unwrap(), cache.lqip(&p2).unwrap());
        assert_eq!(
            cache.lqip_by_sha.lock().unwrap().len(),
            1,
            "同一内容只应有一条 LQIP 条目"
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn storage_policy_is_declared_by_kind() {
        assert_eq!(
            storage_policy(kind::PRESET),
            StoragePolicy::Content,
            "MKP 预设必须走内容仓库"
        );
        assert_eq!(
            storage_policy(kind::BBS_CONFIG),
            StoragePolicy::Content,
            "BBS 预设是文本型版本资产，必须走内容仓库"
        );
        for k in [kind::MODEL, kind::ICON, kind::GUIDE, "font", "unknown"] {
            assert_eq!(storage_policy(k), StoragePolicy::Delivery, "{k} 是固定资产");
        }
    }

    #[test]
    fn release_kind_is_only_declared_for_versioned_assets() {
        assert_eq!(release_kind(kind::PRESET), Some(AssetKind::Mkp));
        assert_eq!(release_kind(kind::BBS_CONFIG), Some(AssetKind::Slicer));
        for k in [kind::MODEL, kind::ICON, kind::GUIDE, "font", "unknown"] {
            assert_eq!(release_kind(k), None, "{k} 不进发布索引");
        }
    }

    /// 真仓库的源 + 入库产物 → 真目录。与 `embedded_matches_rebuild` 共用这条输入
    fn repo_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// 生成时间从内核产物头继承，随目录下发；交付产物本身仍是确定性字节。
    #[test]
    fn generated_at_travels_with_the_catalog() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("真目录构建不出来");
        let at = catalog
            .generated_at_by_file
            .get("A1_MINI-fast260326.toml")
            .expect("这份内核产物有 generated_at");
        assert!(at.starts_with("2026-"), "真值应该是生成时刻：{at}");
    }

    #[test]
    fn delivery_projection_removes_fields_old_clients_reject() {
        let mut catalog = Catalog::build_from_repo(&repo_root()).expect("真目录构建不出来");
        assert!(
            catalog.assets.iter().any(|a| !a.variants.is_empty()),
            "真源本来有 variants，投影才有意义"
        );
        let preview_range = catalog
            .compatibility_rules
            .iter()
            .find(|r| r.preview_min_client.is_some())
            .map(|r| {
                (
                    r.preview_min_client.clone(),
                    r.preview_max_client_exclusive.clone(),
                )
            })
            .expect("源规则表登记了 preview 范围");
        catalog.catalog_id = Some("support-ease".to_owned());
        catalog.project_for_delivery();
        assert!(catalog.assets.iter().all(|a| a.variants.is_empty()));
        assert_eq!(catalog.publish_serial, Some(LEGACY_DELIVERY_PUBLISH_SERIAL));
        assert!(
            catalog.compatibility_rules.iter().any(|r| (
                r.preview_min_client.clone(),
                r.preview_max_client_exclusive.clone()
            ) == preview_range),
            "交付投影后 preview 范围必须仍在，dev 客户端要靠它显示适用范围"
        );
        let json = catalog.to_pretty_json().unwrap();
        assert!(!json.contains("\"variants\""));
        assert!(json.contains("\"publishSerial\": 2"));
    }

    #[test]
    fn cloud_publish_time_comes_from_tag_only() {
        let catalog: Catalog = serde_json::from_str(
            r#"{
              "catalogSchema": 1,
              "revision": "r",
              "files": [],
              "publishedAt": "2020-01-01T00:00:00Z",
              "assetReleases": [
                {"assetKind":"mkp","assetKey":"A1/fast","tag":"preset-v0.0.1.1","commitSha":"a","version":"0.0.1.1","sha256":"s","publishedAt":"2026-12-10T10:00:00Z"},
                {"assetKind":"mkp","assetKey":"A1/fast","tag":"preset-v0.0.1.2","commitSha":"b","version":"0.0.1.2","sha256":"s","status":"withdrawn","publishedAt":"2026-12-11T10:00:00Z"}
              ]
            }"#,
        )
        .expect("目录 JSON 解析");
        assert_eq!(
            catalog.latest_release_published_at().as_deref(),
            Some("2026-12-10T10:00:00Z"),
            "撤回的 Tag 不参与；目录 publishedAt 不顶替"
        );

        let catalog = Catalog {
            published_at: Some("2020-01-01T00:00:00Z".to_owned()),
            ..Catalog::default()
        };
        assert_eq!(catalog.latest_release_published_at(), None);
    }

    /// 引导图是可缓存的云端资产：目录里要有真 SHA 与 LQIP；整机图仍只随包。
    #[test]
    fn guide_assets_are_delivered_with_hashes_and_placeholders() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("真目录构建不出来");
        let guides: Vec<&CatalogFile> = catalog
            .files
            .iter()
            .filter(|f| f.kind == kind::GUIDE)
            .collect();
        assert!(guides.len() >= 4, "教程图与打开方式图都要进交付面");
        for f in &guides {
            assert!(f.sha256.as_ref().is_some_and(|s| s.len() == 64));
            assert!(f.size.unwrap_or(0) > 0, "{} 该有真字节数", f.file_name);
            assert!(f.path.starts_with("assets/guides/"));
        }
        for a in catalog
            .assets
            .iter()
            .filter(|a| a.kind == crate::presetdata::AssetKind::Guide)
        {
            let lqip = catalog
                .asset_lqip
                .get(&a.id)
                .unwrap_or_else(|| panic!("引导图 {} 缺占位图", a.id));
            assert!(lqip.starts_with("data:image/webp;base64,"));
        }
        assert!(
            catalog
                .asset_lqip
                .keys()
                .all(|id| catalog.asset(id).is_some()),
            "不许给台账里没有的资产造占位图"
        );
    }

    #[test]
    fn builds_machines_and_files_of_every_kind() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");
        assert_eq!(
            catalog.machines.len(),
            4,
            "4 台机型 —— `enabled = false` 的 P2S 整天不进目录"
        );
        assert_eq!(
            catalog
                .machines
                .iter()
                .map(|m| m.versions.len())
                .sum::<usize>(),
            8,
            "8 个版本，每个版本一份交付产物"
        );
        assert_eq!(catalog.revision.len(), 16, "指纹取 16 位");

        // 预设：8 份，落点 `delivery/mkp/presets/` 下（发布根基准，B 类）
        // （P2S 停用：它的产物文件仍留在交付目录里，但目录不登记它）
        let presets: Vec<&CatalogFile> = catalog
            .files
            .iter()
            .filter(|f| f.kind == kind::PRESET)
            .collect();
        assert_eq!(presets.len(), 8, "每个启用的版本一份预设");
        assert!(
            presets
                .iter()
                .all(|f| f.path.starts_with(&format!("{PRESET_DEST_DIR}/"))),
            "预设一律落在 {PRESET_DEST_DIR}/ 下：{:?}",
            presets.iter().map(|f| &f.path).collect::<Vec<_>>()
        );

        // 资产（第三圈）：**每一种登记过的类型都与 presets/assets.toml 的条数对齐** ——
        // 少登记一条就是"目录说有、下载不到"，多登记一条就是"目录在编数据"
        let source = crate::presetdata::Presets::load_from(&repo_root().join("presets"))
            .expect("源读得出来");
        for asset_kind in [
            crate::presetdata::AssetKind::SlicerProfile,
            crate::presetdata::AssetKind::Model,
            crate::presetdata::AssetKind::Icon,
        ] {
            let want = kind_of_asset(asset_kind).expect("这一类是要登记的");
            /* 比的是**交付面**那一份台账（停用机型独占的资产不进目录），
            不是整本 assets.toml —— 拿全部条目比会永远差那几条 */
            let in_toml = source
                .delivery_assets()
                .into_iter()
                .filter(|a| a.kind == asset_kind)
                .count();
            let got = catalog.files.iter().filter(|f| f.kind == want).count();
            assert_eq!(got, in_toml, "{want} 的条目数与资产台账对齐");
            assert!(got > 0, "{want} 这一类台账里确实有货");
            // ★ 唯一路径语义（2026-10-04）：一律落在 `assets/<台账 path>` 下 ——
            // 不再按 kind 分目录（那是第二套路由规则，已废）
            assert!(
                catalog
                    .files
                    .iter()
                    .filter(|f| f.kind == want)
                    .all(|f| f.path.starts_with(&format!("{ASSET_PREFIX}/"))),
                "{want} 一律落在 {ASSET_PREFIX}/ 下（发布根基准）"
            );
        }

        // **整机图在台账里，但用 `bundled` 档不进交付**（作者 2026-10-03 改判，撤销
        // 2026-10-01 第三刀的剥离）。这条判据守的就是那条边界：
        //   - 台账里**要**有它（工作台要看得见、选得着 —— 硬编码进客户端源码是错的，
        //     不会编程的用户改不了图）；
        //   - catalog 的 `files[]` 里**要没有**它（不进交付预设那一档，客户端不下载）。
        // 拦的地方是 `dest_of_asset`（**按交付档位拦**，不是按类型拦）。
        let images = source
            .assets
            .items()
            .iter()
            .filter(|a| a.kind == crate::presetdata::AssetKind::Image)
            .collect::<Vec<_>>();
        assert!(
            !images.is_empty(),
            "整机图在台账里（bundled 档）—— 第三刀把它搬进客户端源码是错的，已作废"
        );
        assert!(
            images
                .iter()
                .all(|a| a.delivery == crate::presetdata::assets::Delivery::Bundled),
            "整机图一律 bundled 档：台账登记、工作台可管，但不进交付预设那一档"
        );
        assert!(
            !catalog
                .files
                .iter()
                .any(|f| images.iter().any(|a| f.path.ends_with(&a.path))),
            "整机图不进 catalog 的 files[]（bundled 档 = 客户端不下载）"
        );
        assert!(
            !catalog
                .files
                .iter()
                .any(|f| f.path.starts_with("mkp/images/")),
            "下载区没有 images 这一类：整机图不进 Delivery"
        );
        // 反空转：catalog 的资产定义与台账**逐条对齐**（不是只数一个总数）
        // —— 上面那条 `assets.len() == source.delivery_assets().len()` 就是它。

        // 文件条目与命名规则对得上：`{机型}-{版本小写}.toml`，落点在发布根下。
        // **不点名某一份** —— 业务改版本 id 时这里跟着走。
        let sample = catalog
            .files
            .iter()
            .find(|f| f.kind == kind::PRESET)
            .expect("交付目录里至少一份预设");
        assert_eq!(
            sample.file_name,
            preset::generate::file_name(&sample.machine_id, &sample.version_id),
            "文件名必须由 (机型, 版本) 算出来"
        );
        assert_eq!(
            sample.path,
            format!("delivery/mkp/presets/{}", sample.file_name),
            "落点 = 发布根 + 文件名"
        );
        /*
         * ★ **随包 bootstrap 目录不登记交付文件期望值**（2026-10-04）。
         *
         * 这条以前断言 `sha256` 是 64 位 hex —— 那正是旧语义（拿构建用 TOML 的真字节
         * 算 SHA 写进随包目录），于是那份期望值注定与云端不同步、下载必 `SHA_MISMATCH`。
         * 现在 `build_from_repo` 走 `FileHashes::None`：条目照出（还给 `get_version_files`
         * 用），但期望值留空，归 OTA 目录。判据反过来咬"没有期望值"。
         */
        assert!(
            sample.expected_sha().is_none() && sample.expected_size().is_none(),
            "随包 bootstrap 目录不许登记交付文件期望值：{sample:?}"
        );
        // 但"有这一份 + 叫什么 + 落哪"三件事实都得对（去 SHA 不是去条目）
        assert!(sample.file_name.ends_with(".toml"));
        // 落点是**发布根基准**（B 类渲染产物在 `dist/` 下），同时就是客户端内部落点
        assert!(
            sample.path.starts_with(PRESET_DEST_DIR),
            "B 类产物一律落在 {PRESET_DEST_DIR}/ 下：{}",
            sample.path
        );
    }

    /// **打印板随 catalog 下发，机型的引用都能落地**（2026-10-02，③ 的判据）。
    ///
    /// 板是独立实体：几何只住 `presets/plates/*.toml`，机型只持引用。这条钉四件事：
    ///   ① 目录里真有 2 块板，几何（w/d/frame/path/bodyPath）一格不少；
    ///   ② 每台写 `plateIds` 的机型，每一项都能在 `plates` 里查到；
    ///   ③ `defaultPlateId` 必须在自己的 `plateIds` 里（否则塔地图会去选一块用不了的板）；
    ///   ④ A43 那 5 个机型映射去重成了 2 块（A1/P1S/P2S/X1C 同一块、A1_MINI 另一块）。
    #[test]
    fn plates_ride_along_and_machine_refs_resolve() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");

        assert_eq!(catalog.plates.len(), 2, "两个机型映射去重成 2 块板");
        let by_id: std::collections::HashMap<&str, &crate::presetdata::Plate> =
            catalog.plates.iter().map(|p| (p.id.as_str(), p)).collect();
        let single = by_id.get("single-latch-256").expect("单卡舌那块在");
        assert_eq!((single.w, single.d), (258.0, 276.0));
        assert_eq!(
            (
                single.frame.x,
                single.frame.y,
                single.frame.w,
                single.frame.h
            ),
            (1.0, 8.5, 256.0, 256.0),
            "可打印区归板（机型 bedSize 是涂胶/运动口径 260×255，不是这个）"
        );
        assert!(single.body_path.starts_with('M') && single.path.starts_with('M'));
        assert!(single.path.contains('Z'), "轮廓是闭合路径");

        let dual = by_id.get("dual-latch-180").expect("双卡舌那块在");
        assert_eq!((dual.w, dual.d), (184.0, 197.1));
        assert_eq!((dual.frame.w, dual.frame.h), (180.0, 180.0));

        // 每一台机型的引用都能落地
        for m in &catalog.machines {
            for id in &m.plate_ids {
                assert!(
                    by_id.contains_key(id.as_str()),
                    "{} 的板 {id} 要能查到",
                    m.id
                );
            }
            if let Some(default) = m.default_plate_id.as_deref() {
                assert!(
                    m.plate_ids.iter().any(|id| id == default),
                    "{} 的默认板必须在自己的 plateIds 里",
                    m.id
                );
            }
        }

        // A43 的映射去重：三台同一块、A1_MINI 另一块（P2S 停用后不在目录里）
        let expect: &[(&str, &str)] = &[
            ("A1", "single-latch-256"),
            ("P1S", "single-latch-256"),
            ("X1C", "single-latch-256"),
            ("A1_MINI", "dual-latch-180"),
        ];
        for (mid, plate) in expect {
            let m = catalog
                .machine(mid)
                .unwrap_or_else(|| panic!("{mid} 在目录里"));
            assert_eq!(
                m.default_plate_id.as_deref(),
                Some(*plate),
                "{mid} 的默认板"
            );
        }

        // 指纹要跟着板定义走：改一块板的几何，revision 就该变
        let mut tweaked = catalog.clone();
        tweaked.plates[0].w += 1.0;
        assert_ne!(
            super::revision_of(&tweaked),
            catalog.revision,
            "板几何变了指纹就必须变（否则会拿到过期的目录）"
        );
    }

    /// **每一份交付文件都要能唯一定位**（`file_name` 是下载与"已下载"的键）。
    ///
    /// 这条守的是将来接更多资产时的那个坑：两个目录下都叫 `process.json` 的话，
    /// 批量下载的结果与"已下载清单"会串在一起 —— 而那种错在界面上表现为
    /// "点了这一份、勾上的是那一份"。
    #[test]
    fn every_file_has_a_unique_name_and_destination() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");

        let mut names = std::collections::HashSet::new();
        for f in &catalog.files {
            assert!(
                names.insert(f.file_name.as_str()),
                "文件名撞车：{}",
                f.file_name
            );
            assert!(
                f.path.starts_with("assets/") || f.path.starts_with("delivery/"),
                "落点必须是发布根基准（assets/ 或 delivery/）：{}",
                f.path
            );
            assert!(!f.path.contains(".."), "落点不许有 `..`：{}", f.path);
        }
        let mut paths = std::collections::HashSet::new();
        for f in &catalog.files {
            assert!(paths.insert(f.path.as_str()), "落点撞车：{}", f.path);
        }
    }

    /// **随包 bootstrap 目录：登记条目、不登记期望值**（2026-10-04 起）。
    ///
    /// 这条以前叫 `file_sizes_match_the_bytes_on_disk`，防的是"登记了 size/SHA 但没读
    /// 文件"。现在随包侧**根本不登记** `size`/`sha256`（见 [`CatalogFile`]）——
    /// 那条职责落到发布侧（工作台 `wb_publish` 对 `dist/` 真字节算）。
    ///
    /// 于是这条改成钉**去 SHA 之后仍成立的三件事**：
    ///   ① 每一份交付文件都有条目（去 SHA ≠ 去条目）；
    ///   ② 预设 / 资产条目的 `size`/`sha256` 一律 `None`；
    ///   ③ 条目的载荷**在盘上真的存在**（`crates/preset/assets/…`）——
    ///      这条仍有价值：它防"目录列了一份没有的产物"，与 SHA 无关。
    ///
    /// ★ 引导图是唯一的例外：它按 SHA 缓存，字节就在随包目录里，SHA 随目录一起发。
    #[test]
    fn bundled_catalog_lists_files_without_expecting_their_bytes() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");
        let repo = repo_root();

        let source =
            crate::presetdata::Presets::load_from(&repo.join("presets")).expect("源读得出来");
        for f in catalog
            .files
            .iter()
            .filter(|f| f.kind != kind::PRESET && f.kind != kind::GUIDE)
        {
            assert!(
                f.expected_sha().is_none() && f.expected_size().is_none(),
                "随包侧不许登记期望值：{}",
                f.file_name
            );
            let asset = source
                .assets
                .items()
                .iter()
                .find(|a| asset_dest(&a.path) == f.path)
                .unwrap_or_else(|| panic!("{} 在资产台账里找不到", f.path));
            /*
             * ★ 「登记面 == 实体面」的核心判据：`catalog.path` 去掉 `assets/` 前缀就是
             * 载荷根里的相对位置 —— 它必须真的在。发布侧那一半由
             * `workbench::app::delivery::audit_catalog` 与 `publish_into` 的收尾核对守着。
             */
            let on_disk = repo.join(REPO_ASSET_ROOT).join(&asset.path);
            assert!(
                on_disk.is_file(),
                "目录列了这一份，载荷却不在：{}（{}）",
                f.path,
                on_disk.display()
            );
            assert_eq!(
                f.path,
                format!("{ASSET_PREFIX}/{}", asset.path),
                "catalog.path 必须是「发布根基准」：assets/ + 台账 path"
            );
        }
    }

    /// **发布侧算真期望值**：产物在 `artifacts_dir` 里时，`sha256`/`size` 就是对真字节算的。
    ///
    /// 这条是上一条的镜像：随包侧不登记，发布侧**必须**登记（远端目录是下载期望值的权威）。
    /// 两边都不登记 = 下载永远没有依据。
    #[test]
    fn published_catalog_expects_the_real_bytes() {
        let repo = repo_root();
        let presets =
            crate::presetdata::Presets::load_from(&repo.join("presets")).expect("源读得出来");
        let artifacts = repo
            .join("crates")
            .join("preset")
            .join("assets")
            .join("presets");
        let catalog = Catalog::build_from_presets_lenient(&presets, &artifacts);

        let mkp: Vec<&CatalogFile> = catalog
            .files
            .iter()
            .filter(|f| f.kind == kind::PRESET)
            .collect();
        assert!(!mkp.is_empty(), "发布侧该登记 MKP 交付文件");
        for f in mkp {
            let bytes = std::fs::read(artifacts.join(&f.file_name))
                .unwrap_or_else(|e| panic!("产物 {} 读不出来：{e}", f.file_name));
            assert_eq!(
                f.expected_size(),
                Some(bytes.len() as u64),
                "{} 的大小",
                f.file_name
            );
            assert_eq!(
                f.expected_sha(),
                Some(hex(&Sha256::digest(&bytes)).as_str()),
                "{} 的 SHA 要对真字节算",
                f.file_name
            );
        }
    }

    /// **加厚判据：definition 真的进了 catalog。**
    ///
    /// 这不是"字段存在"的形状检查，而是**反空转**的精确计数 —— collect 忘抄某一域
    /// （assets / bundles / registry 各一行代码），客户端那一屏就静默地缺一块。
    /// 条数与源 TOML 对齐（变了要在提交里说清为什么，与 presetdata 的真数据判据同一纪律）
    #[test]
    fn the_definition_travels_with_the_catalog() {
        /* 构目录要过机型表（别名 / 尺寸校验）；库内没有备用数据源 —— 判据自己装一份，
        和产品入口装的是同一份随包数据。 */
        crate::boot::install_machine_tables_for_tests();
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");

        assert_eq!(catalog.brands.len(), 1, "实测 1 个品牌");
        assert_eq!(
            catalog.assets.len(),
            41,
            "实测 41 条交付资产定义（已排除停用机型 P2S 的 3 条；含 2026-12-24 新增的
             1 条校准档表 OTA 份与 2026-12-25 新增的 1 条引导图 guide-bambu-calib-mode）——
             2026-11-30：Bambu Studio 后处理教程的四页截图进台账（guide 类、bundled）；
             2026-11-07：P2S 停用 ⇒ 归它的三条（外观图 / BBS / MKP 预设）一起退出目录；
             2026-10-03：整机图回到台账（bundled 档）、MKP 预设也进了台账（mkPreset 类、
             登记归属不登记路径；两者都不进 files[]）；2026-10-16：引导图进台账（guide 类、bundled）；
             2026-10-18：Z 校准加长版进台账（model 类）；2026-10-19：XY 校准加长版进台账（model 类）；
             2026-10-30：P2S / X1C 外观图进台账（image 类、bundled）；
             2026-11-12：整体版校准模型进台账（model 类，Z 与 XY 合在一个 3MF）"
        );
        assert_eq!(
            catalog.bundles.len(),
            8,
            "2026-10-03 起一版一套：A1 三版 + A1_MINI 三版 + P1S / X1C 各一（照 C15 模型重排）；\
             2026-11-07：P2S 停用 ⇒ P2S_default 一起退出目录"
        );
        assert!(
            !catalog.registry.params.is_empty(),
            "字段定义该跟着 catalog 走"
        );
        assert!(
            !catalog.registry.tabs.is_empty() && !catalog.registry.layout.is_empty(),
            "页签元数据与参数摆放都该在"
        );

        // 机型的完整字段跟着走：别名、尺寸与版本定义。
        // **不点名具体版本 id 与显示名** —— 那些随业务演进，这里验的是「字段真的带过来了」。
        let a1 = catalog.machine("A1").expect("A1 必须在");
        assert!(!a1.external_aliases.is_empty(), "A1 配了别名");
        for alias in &a1.external_aliases {
            assert_eq!(
                postprocess::postproc::machine_dims::normalize_to_canonical(alias),
                "A1",
                "别名 {alias} 该能归一回来"
            );
        }
        assert!(a1.dimensions.is_some(), "A1 配了 [dimensions]");
        assert!(!a1.versions.is_empty(), "A1 至少一个版本");
        for v in &a1.versions {
            assert!(
                !v.id.is_empty() && !v.name.is_empty(),
                "版本 id 与显示名都要带过来：{v:?}"
            );
        }

        // 禁区：只有 P1S / P2S / X1C 有
        assert!(catalog.machine("A1").unwrap().zones.is_empty());
        assert!(
            !catalog.machine("P1S").unwrap().zones.is_empty(),
            "P1S 有禁区"
        );

        // 访问面：`file_of` 是 MKP 引用的唯一出处（不再按命名规则重算）。
        // 取目录里任意一份，验「按身份查得到同一份」；不写死名字。
        let sample = catalog
            .files
            .iter()
            .find(|f| f.kind == kind::PRESET)
            .expect("交付目录里至少一份预设");
        let f = catalog
            .file_of(&sample.machine_id, &sample.version_id)
            .expect("file_of 要找得到目录里那一份");
        assert_eq!(f.path, sample.path);
        assert!(catalog.file_of("A1", "NOPE").is_none());
    }

    /// definition 的 serde 往返必须无损：序列化出去的 catalog 解析回来，逐字段一致。
    /// 加厚引入了一整批复用类型（ParamDef / LayoutTab / Dimensions…），任何一处的
    /// serde 属性配错（缺 default、rename 不对）都会在这里现形 —— 而不是等客户端首屏空了才查
    #[test]
    fn the_thick_catalog_round_trips_through_json() {
        let catalog = Catalog::build_from_repo(&repo_root()).expect("构建不该失败");
        let json = catalog.to_pretty_json().expect("序列化失败");
        let back = Catalog::parse(json.as_bytes()).expect("自己写出的目录要读得回来");
        assert_eq!(back.revision, catalog.revision);
        assert_eq!(back.machines.len(), catalog.machines.len());
        assert_eq!(back.assets.len(), catalog.assets.len());
        assert_eq!(back.bundles.len(), catalog.bundles.len());
        assert_eq!(back.registry.params.len(), catalog.registry.params.len());
        assert_eq!(back.registry.layout.len(), catalog.registry.layout.len());
        // 抽一条参数逐字段比：serde 属性配错最先在这种地方现形
        assert_eq!(
            back.registry.params[0].key, catalog.registry.params[0].key,
            "第一条参数的 key 往返丢了"
        );
    }

    #[test]
    fn revision_tracks_the_inputs() {
        let mut a = Catalog::build_from_repo(&repo_root()).unwrap();
        let b = Catalog::build_from_repo(&repo_root()).unwrap();
        assert_eq!(a.revision, b.revision, "同样的输入，指纹必须一样");

        // 交付文件的期望值变了 → 指纹得跟着变（发布侧换了一版产物就是这种情形）
        a.files[0].sha256 = Some("0".repeat(64));
        a.revision = revision_of(&a);
        assert_ne!(a.revision, b.revision, "文件字节变了，指纹得跟着变");

        // **definition 也在指纹的输入里**：改一个字段定义，检查更新要看得见
        a.registry.params[0].label = "改过的名字".to_owned();
        a.revision = revision_of(&a);
        assert_ne!(a.revision, b.revision, "定义变了，指纹也得跟着变");
    }

    /// 格式代次不认就拒 —— 往前与往后都不许静默错读
    #[test]
    fn parse_rejects_a_future_schema() {
        let json = r#"{ "catalogSchema": 99, "revision": "x", "machines": [], "files": [] }"#;
        let e = Catalog::parse(json.as_bytes()).unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::Corrupted);
    }

    /// **发布身份同生同死**（2026-10-28）：只写了一格 = 被手工改坏，不猜另一半。
    ///
    /// 三支一起咬：两格都缺（老目录）照常读、只缺一个就 `CORRUPTED`、两格都在就照读。
    /// 判据只认形状，不认值 —— "哪个 ID 才算官方"是发布账本的事，不在解析层。
    /// 序号已移除：目录身份只有 `catalogId` + `assetReleases[].tag`，缺就照实说不知道。
    #[test]
    fn the_release_identity_is_read_all_or_nothing() {
        let base = r#""catalogSchema": 1, "revision": "abc", "machines": [], "files": []"#;

        let neither = format!("{{ {base} }}");
        let c = Catalog::parse(neither.as_bytes()).expect("老目录（没身份）照常读");
        assert_eq!(c.line(), None, "没写 = 不知道是哪条线，不是默认官方");
        assert!(c.asset_tags().is_empty());

        let id_only = format!(r#"{{ {base}, "catalogId": "support-ease" }}"#);
        let c = Catalog::parse(id_only.as_bytes()).expect("只有线身份也照读（Tag 可以还没发）");
        assert_eq!(c.line(), Some("support-ease"));
        assert!(c.asset_tags().is_empty(), "没发过预设 ⇒ Tag 集合为空，不编");
    }

    /// **发布身份不进内容指纹**：同内容重发（只有序号变）`revision` 必须不变。
    ///
    /// 反过来咬的是"别拿发布元数据冒充内容"：Tag 集合 / 发布线 / 发布时刻变了而
    /// `revision` 一分没动 = 一次没有内容变化的发布（判定据此判 `Unchanged`）。
    #[test]
    fn the_release_identity_stays_out_of_the_content_fingerprint() {
        let catalog = Catalog::build_from_repo(&repo_root()).unwrap();
        let before = catalog.revision.clone();

        let mut republished = catalog.clone();
        republished.catalog_id = Some("support-ease".to_owned());
        republished.published_at = Some("2026-10-28T00:00:00Z".to_owned());
        assert_eq!(
            revision_of(&republished),
            before,
            "Tag / 发布线 / 发布时刻都不描述内容 —— 指纹一动，OTA 就会以为内容变了"
        );

        /* 内容真的变了才许动指纹（这里改一份的字节） */
        let mut changed = republished.clone();
        changed.files[0].sha256 = Some("0".repeat(64));
        assert_ne!(revision_of(&changed), before, "内容变了，指纹得跟着变");
    }

    /// **随包那份只兜底**（2026-10-16，作者「编译进去的，就只当兜底」）——
    /// 三条一起咬：② 里没有的 bundled 补上、② 里已有的**绝不动**、下载面**不许补**。
    ///
    /// 反面就是那次事故：程序里带着两张引导图，② 是加它们之前的那一版
    /// ⇒ 界面按 id 找不着、图凭空消失（作者：「诶图片不见了」）。
    #[test]
    fn bundled_assets_fall_back_to_the_embedded_catalog_only_when_missing() {
        use crate::presetdata::assets::Delivery;
        use crate::presetdata::AssetKind;

        fn asset(id: &str, kind: AssetKind, path: &str, delivery: Delivery) -> Asset {
            Asset {
                id: id.to_owned(),
                kind,
                machine_id: None,
                name: id.to_owned(),
                path: path.to_owned(),
                version_id: None,
                slicer: None,
                profile: None,
                delivery,
                calibration: String::new(),
                variants: Vec::new(),
            }
        }

        let released = Catalog {
            assets: vec![asset(
                "a1-image",
                AssetKind::Image,
                "printers/a1.webp",
                Delivery::Bundled,
            )],
            ..Catalog::default()
        };
        let embedded = Catalog {
            assets: vec![
                /* ② 里也有这条（随包那份里路径不同）—— 以 ② 为准 */
                asset(
                    "a1-image",
                    AssetKind::Image,
                    "printers/换过的路径.webp",
                    Delivery::Bundled,
                ),
                /* ② 里没有 —— 该补（引导图就是这么丢的） */
                asset(
                    "guide-open-with-light",
                    AssetKind::Guide,
                    "guides/open-with-light.png",
                    Delivery::Bundled,
                ),
                /* 要按需下载的，② 里没有 —— 不许补（补了就是个下不到的条目） */
                asset(
                    "mkp-support-models",
                    AssetKind::Model,
                    "models/support-test.3mf",
                    Delivery::Download,
                ),
            ],
            ..Catalog::default()
        };

        let merged = released.with_missing_bundled_from(&embedded);

        assert_eq!(merged.assets.len(), 2, "只补进来一条");
        assert_eq!(
            merged.asset("a1-image").map(|a| a.path.as_str()),
            Some("printers/a1.webp"),
            "② 里已有的那条一个字都不许动"
        );
        assert_eq!(
            merged
                .asset("guide-open-with-light")
                .map(|a| a.path.as_str()),
            Some("guides/open-with-light.png"),
            "② 里没有的随包条目，从随包那份补上"
        );
        assert!(
            merged.asset("mkp-support-models").is_none(),
            "下载面的条目不许凭空补"
        );
        assert_eq!(released.assets.len(), 1, "原那份不动（补的是一份副本）");
    }

    /// **机型的图位同样兜底**（2026-10-30）：程序带着图、云上那份目录还是老的一版
    /// （机型行的 `image` 空着）—— 界面上不该没图。
    ///
    /// 边界同 [`Catalog::with_missing_bundled_from`] 那条：
    /// 只补**空位**，② 说了话的一个字不动；② 里根本没有这台机型就不补。
    #[test]
    fn machine_image_slots_backfill_from_the_bundled_catalog() {
        let machine = |id: &str, image: Option<&str>, icon: Option<&str>| CatalogMachine {
            id: id.to_owned(),
            display: id.to_owned(),
            name: String::new(),
            brand: String::new(),
            default_bundle: None,
            external_aliases: Vec::new(),
            image: image.map(str::to_owned),
            image_variant: None,
            icon: icon.map(str::to_owned),
            plate_ids: Vec::new(),
            default_plate_id: None,
            dimensions: None,
            versions: Vec::new(),
            zones: Vec::new(),
        };

        let released = Catalog {
            machines: vec![
                /* ② 还没配图（加图之前那一版目录） */
                machine("P2S", None, None),
                /* ② 已经说了话 —— 以它为准 */
                machine("A1", Some("a1-image-old"), Some("a1-icon")),
            ],
            ..Catalog::default()
        };
        let embedded = Catalog {
            machines: vec![
                machine("P2S", Some("p2s-image"), Some("p1s-icon")),
                machine("A1", Some("a1-image"), Some("a1-icon")),
                /* ② 里没有这台（停用 / 新加）—— 不许凭空补 */
                machine("X1C", Some("x1c-image"), None),
            ],
            ..Catalog::default()
        };

        let merged = released.with_missing_bundled_from(&embedded);

        assert_eq!(merged.machines.len(), 2, "机型条数由 ② 定，不补新机型");
        assert_eq!(
            merged.machine("P2S").and_then(|m| m.image.as_deref()),
            Some("p2s-image"),
            "空着的图位从随包那份补上"
        );
        assert_eq!(
            merged.machine("P2S").and_then(|m| m.icon.as_deref()),
            Some("p1s-icon"),
            "图标同理"
        );
        assert_eq!(
            merged.machine("A1").and_then(|m| m.image.as_deref()),
            Some("a1-image-old"),
            "② 里已有的一格都不许动"
        );
        assert!(merged.machine("X1C").is_none(), "② 里没有的机型不补");
    }
}
