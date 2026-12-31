//! 交付层（b05 Task 12）：`preset-data/production/delivery/` 的**目录类 JSON** 与资产复制。
//!
//! # catalog.json 归生成管，不归发布管
//!
//! `catalog.json` 的 `files[]` 是**按候选字节**登记的（size / sha256），而"生成"正是
//! 产生候选字节的那一步 —— 所以它是 `generate_transaction` 的写入项，与 TOML、三份
//! content JSON 同一个事务。发布只**读**它（并把它一起推出去），不重算。
//!
//! 因此判断一份产物"要不要写"不能只看**内容**变没变：盘上那份如果还带着渲染器
//! 已经不写的字段（`# generated_at:` 这类），内容一样、字节不一样，留着就与目录登记
//! 永久差几个字节。生成说"没有哪一份会变"、检查卡同时报"清单和文件对不上"，
//! 两边都自认为对，永不自愈。判据见 [`delivery_diffs`] 的 `stale_shape`。
//!
//! # 目录结构定稿（12.1；**2026-10-02 与客户端落点对齐**）
//!
//! 交付根就是「客户端拿 URL 直取的那个根」（数据源地址指向它）。所以这里的相对路径
//! **不是发布侧的自由**，而是契约的一半 —— 客户端下载用的地址是
//! `数据源地址 + catalog 里登记的那个相对位置`：
//!
//! ```text
//! preset-data/production/delivery/                       ← 数据源地址指向的根
//! ├── catalog.json                    **两端共用契约**（与客户端 runtime::Catalog 同
//! │                                   schema；客户端按 join_url(base,"catalog.json") 取）
//! ├── manifest.json                   发布账：本次发了哪些文件、SHA、大小（最后写）
//! ├── content/                        目录类 JSON（那一面的清单，客户端暂不读）
//! │   ├── machine_catalog.json        机型 + 版本 + 关系（12.2）
//! │   ├── bundles.json                套餐 + 包含什么（12.3）
//! │   └── assets_index.json           资产清单 + 位置 + 归属（12.4）
//! └── mkp/presets/<preset_file_name>  **B 类渲染产物**（`wb_generate` 落的，9 份起）
//! ```
//!
//! ★ **2026-10-04「唯一路径语义」（裁决 C/甲）之后，`delivery/` 只装两类东西**：
//! 上面这些**自产元数据**与 **B 类渲染产物**（源里没有实体、必须落盘的那几份 TOML）。
//! **A 类资产（BBS / 模型 / 图标）不在这里** —— 它们原地住在 `presets/assets/…`，
//! `catalog.path` 直接指过去（`assets/…`，相对**发布根 `presets/`**）。
//! 所以发布根下的形状是：
//!
//! ```text
//! presets/                 ← 发布根（`catalog.path` 的基准）
//! ├── assets/…             ← A 类：唯一实体，不复制（不再有 delivery/mkp/{bbs,icons,models}）
//! └── delivery/
//!     ├── catalog.json / manifest.json / source.json / content/**
//!     └── mkp/presets/…    ← B 类：渲染产物（`catalog.path` = `delivery/mkp/presets/…`）
//! ```
//!
//! **落点由 catalog 说了算**：交付集合里每一个文件的相对路径，都等于它在
//! `catalog.json` 的 `files[].path`（两边共用 [`crate::runtime::catalog::dest_of_asset`]
//! 一处算法）。发布侧**不再自己拼一遍** —— 曾经这里是 `assets/<载荷 path>` +
//! `presets/mkp/<名字>`，而客户端认的落点是 `mkp/<kind 目录>/…`：URL 拼得上、
//! 落点对不上，上传成功、客户端点下载却 404。这一类错在两边各自"看着对"的时候最难查，
//! 所以 [`publish_into`] 收尾时**逐条核对**盘上真字节（见那个函数的最后一段）。
//!
//! **`mkp/presets/` 子层保留**（不收成 `mkp/` 一层）：MKP 预设与 BBS 预设是两类预设
//! （G-3 的切片器开放维度），子层给「按预设类型」留位置。它同时也是客户端那一侧的
//! 落点形状（`catalog.path` 的 `delivery/` 之后那一段），改名就会两边不同形。
//!
//! # 12.5 「文件名字段全部由命名函数算出」的边界
//!
//! - **MKP 产物名**：由 [`crate::workbench::app::build::preset_file_name`]（权威实现
//!   `preset::preset_file_name`）算出，交付侧不出现一个手写文件名；
//! - **资产 path**：是**登记值**（assets.toml 的唯一一份路径），目录 JSON 原样引用、
//!   不重新拼接 —— 「不存在手写字面量」指的是生成器里不再出现第二份名字，不是要求
//!   把登记值改成计算值。BBS 文件名为什么保持登记值见 9.3a（旧云端代号，未裁决）。
//!
//! # sha256 / size 为什么不在这里
//!
//! 那是**交付物**的属性，发布时按真实字节算（Task 13.6，与 manifest 扩容一起做）。
//! assets_index 只管「清单、位置、归属」三样。
//!
//! # 13.x 发布（Task 13）：可达集合、残留拦截、manifest v3
//!
//! - **交付集合**（[`deliverable_set`]）是从引用关系**算出来**的文件相对路径全集 ——
//!   manifest 不维护第二份资产列表，它是这个集合的哈希清单；
//! - **残留拦截**（13.4 / doc §9.1）：发布前扫描交付目录，不在集合内的文件一律列出，
//!   **有残留就中止发布、不写 manifest** —— 残留会被消费端真的下载到，而且它多半是
//!   构建器自己留下的历史产物；[`clean_strays`] 是显式的清理动作，走
//!   `workbench/.trash/delivery/<stamp>/` 回收（保留相对路径，可还原），不直接删；
//! - **manifest v3**：assets 扩到**全部交付文件**（mkp_preset 9 条 + 引用集资产 13 条），
//!   **删掉了 `bundles` 字段** —— 那是从上游透传的第二份套餐列表，它的 `assetRefs`
//!   还是旧资产 id 空间（`a1_bbs_mkpprocess…`），跟新的 assets_index 根本 join 不上；
//!   套餐的唯一真相是 `content/bundles.json`。结构变了，`manifestVersion` 升 3。
//! - **两类 id 的边界**（审查点名核实过）：manifest 条目有两种命名空间 ——
//!   `mkp_preset` 条目的 id 就是**产物名**（`A1-standard.toml`，命名规则算出，
//!   资产域 enum 刻意没有 mkpPreset 档，doc §12.5），资产条目的 id 用**资产域**
//!   Asset.id（`a1-image`）。`machine_catalog.json` 版本条目的 `mkpPresetAssetId`
//!   是**连接键**（指向 manifest 里 mkp_preset 条目），不是资产域 Asset ID ——
//!   词汇撞名，域不同。删掉上游之后，这个连接键不再来自上游 manifest，
//!   而是与产物名同一份计算值。
//! - **resourceType 词汇**：新条目用资产域 `kind.key()`（`image` / `icon` / `model` /
//!   `slicerProfile`），不用上游的 `bbs_profile` —— manifest 与 assets_index 是同一批
//!   资产的两种视图，join 键（id + type）必须一致；旧词汇是迁移输入（doc §6.2）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppError;
use crate::runtime::catalog::FileHashCache;
use crate::workbench::domain::derive::{Book, VersionIdentity};
use crate::workbench::domain::BuildState;
use crate::workbench::presets::{Asset, AssetKind};

/// 交付根下的**产品资源区**：与客户端下载区 `mkp/` 同名同形（见模块头）。
/// 交付集合里每一个文件都落在它下面，相对路径 = catalog 的 `files[].path`。
/// 常量本体住在 [`crate::workbench::paths`] —— 读侧（生成状态兜底）也要用，
/// 这里 re-export 保持原引用不断。
pub use crate::workbench::paths::{MKP_DIR, MKP_PRESETS_DIR};
/// 目录类 JSON 的子目录
/// **交付根相对发布根的位置**（`preset-data/production/delivery`）。
///
/// 单独具名是因为它不只用于"拼路径"：git 那一层要按它判断
/// 「HEAD 这笔动过交付目录没有」（幂等恢复）与「本次发布基于哪一笔源码提交」（账本 `commit_sha`）。
/// 两处各写一遍字面量就迟早会有一处漏改。
pub const DELIVERY_DIR_REL: &str = crate::workbench::paths::DELIVERY_DIR_REL;

pub const CONTENT_DIR: &str = "content";
/// manifest 的固定文件名
pub const MANIFEST_FILE: &str = "manifest.json";
/// 新世界目录的固定文件名（两端共用契约：与客户端 `runtime::Catalog` 同 schema）
/// —— **与 [`crate::runtime::source::CATALOG_FILE`] 同一个值**（直接引用它：
/// 同一份名字写在两处，迟早有一处改了另一处没改）
pub const NEW_CATALOG_FILE: &str = crate::runtime::source::CATALOG_FILE;
/// 云端源入口文件（Source Manifest）的固定名。客户端拿它解析寻址规则
/// （见 `runtime::source` / `runtime::resolver`）——第十七刀起它是发布产物的一部分
pub const SOURCE_FILE: &str = "source.json";

/// 从交付根反查预设源根（新布局 `<repo>/presets`，测试夹具 `<publish_root>`）。
pub fn presets_root_of(delivery_root: &Path) -> PathBuf {
    crate::workbench::paths::presets_root_of_delivery(delivery_root)
}

/// catalog 单条文件条目在仓库里的实际落点（只读核对用）。
///
/// - `remoteRoot = "repo"` 的共享资产：唯一源在 `<repo>/presets/assets/...`（remotePath = `presets/assets/...`），
///   测试夹具里没有这棵树时退回 `publish_root + path`；
/// - 其余：`delivery_root.parent() + path`（新布局 = `preset-data/production/` + `delivery/mkp/presets/...`，
///   夹具 = `publish_root/` + `delivery/...`）。
pub fn catalog_file_on_disk(
    delivery_root: &Path,
    f: &crate::runtime::catalog::CatalogFile,
) -> PathBuf {
    let parent = delivery_root.parent().unwrap_or(delivery_root);
    if f.remote_root.as_deref() == Some("repo") {
        if let Some(remote) = &f.remote_path {
            let presets_root = presets_root_of(delivery_root);
            if let Some(repo) = presets_root.parent() {
                let p = repo.join(remote);
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    parent.join(&f.path)
}

/// **Source Manifest v2** 的正文：寻址规则声明（`runtime::resolver`）——
/// catalog / manifest / release / content / filesRoot，**全部相对引用**。
///
/// 相对引用不是风格偏好，是**双镜像共存的生死线**：同一份文件随同一笔提交推
/// GitHub 与 Gitee 两个远端，写死任何一个绝对地址等于把另一个镜像的用户指回去。
/// `filesRoot: ".."` 是**全局锚点规则**（"catalog.files 从交付目录的上一层算"），
/// 不是 Entry 路径的一部分；它只在这一处出现，进过评审（总纲铁律 ⑤⑥）。
pub fn bootstrap_json() -> serde_json::Value {
    serde_json::json!({
        "sourceSchema": crate::runtime::resolver::MANIFEST_SCHEMA,
        "catalog": NEW_CATALOG_FILE,
        "manifest": MANIFEST_FILE,
        "release": crate::runtime::source::RELEASE_FILE,
        /* 预览清单（2026-11-05 双通道）：可选格，加它不升 `sourceSchema`。
         * 老客户端的二进制里没有解析分支，永远不会读这份 —— 结构上就不会被预览版打扰。
         * 只由用户主动点「重新检查」时读。 */
        "releasePreview": crate::runtime::source::RELEASE_PREVIEW_FILE,
        /* 每平台一份独立清单（各自版本 + 分离 .sig）：Windows 端只读这两格，
         * 不回退到 macOS 的 release.json；老客户端不认识这两格，行为不变。 */
        "releaseWindows": crate::runtime::source::RELEASE_WINDOWS_FILE,
        "releaseWindowsPreview": crate::runtime::source::RELEASE_WINDOWS_PREVIEW_FILE,
        "content": format!("{CONTENT_DIR}/"),
        "filesRoot": "..",
    })
}

/// 云端源（Bootstrap）默认分支与**默认交付路径**：仓库地址补成 `main/<这里>`
/// （`source.json` 在交付根里，见模块头）。
///
/// 这是**产品契约的一半**："我有一个仓库" → 系统自己去 `main` 的交付目录找 Bootstrap。
/// 用户不必知道 `raw.githubusercontent.com` / `blob` / `preset-data/production/delivery` / `source.json`
/// 中的任何一个 —— 那正是 Bootstrap 作为内部机制的意义。
const DEFAULT_REF: &str = "main";
/// 交付根相对仓库根的路径（`preset-data/production/delivery`），与 `paths::delivery_root()` 同一处布局
const DELIVERY_REL_PATH: &str = "preset-data/production/delivery";

/// 云端源（Bootstrap）地址的**规范化** —— 工作台输入侧的唯一一处。
///
/// 产品契约（作者 2026-10-02 定死）——**用户只表达"我有一个仓库"，其余是系统的事**：
///
/// | 输入 | 结果 |
/// | --- | --- |
/// | GitHub 仓库地址 `https://github.com/<o>/<r>` | ✅ 补成 `main/preset-data/production/delivery/source.json` 的 raw |
/// | GitHub `.git` 克隆地址 `https://github.com/<o>/<r>.git` | ✅ 同上（`.git` 只是写法，去掉即可） |
/// | GitHub blob 页 `…/blob/<ref>/<path>` | ✅ 按人指的那份转 raw（尊重他显式的选择） |
/// | 已是 raw / 别的 http(s)（自建源） | ✅ 原样（只收拾空白与尾斜杠） |
/// | GitHub `tree/…` 目录页 | ❌ 拒（无法表达"要哪个发布入口"） |
/// | 空 / 非 http(s) | ❌ 拒 |
///
/// **Gitee 是同一座桥**（2026-10-05 双云端源）：仓库地址 / `.git` / blob 页的契约与
/// GitHub 完全对称，只有 raw 的落点不同 —— Gitee 的 raw 与网页**同域**
/// （`gitee.com/<o>/<r>/raw/<ref>/<path>`），所以比 GitHub 多认一种"已经是 raw"的形状
/// （GitHub 的 raw 住在别的域名上，天然落进"自建源原样"那一行）。
///
/// **`.git` 不是产品语义**：它只是克隆地址的一种写法，规范化时去掉。
pub fn normalize_bootstrap_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument("Bootstrap 地址是空的"));
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
    {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() < 2 {
            return Err(AppError::invalid_argument(
                "这不是一个 GitHub 仓库地址 —— 要 <owner>/<repo> 两段",
            )
            .with_detail(format!("收到：{trimmed}")));
        }
        let owner = parts[0];
        /* 仓库名可能带 `.git` 后缀（克隆地址的写法）—— 去掉，它不是产品语义 */
        let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
        if repo.is_empty() {
            return Err(
                AppError::invalid_argument("这不是一个 GitHub 仓库地址 —— 仓库名是空的")
                    .with_detail(format!("收到：{trimmed}")),
            );
        }

        /* ① 仓库地址（两段，且第二段就是那个仓库）：补默认 ref + 默认交付路径 */
        if parts.len() == 2 {
            return Ok(format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{DEFAULT_REF}/{DELIVERY_REL_PATH}/{SOURCE_FILE}"
            ));
        }

        /* ② blob 页：人显式指了哪一份（含 ref 与路径），按他指的转 —— 尊重显式选择 */
        if parts[2] == "blob" && parts.len() >= 5 {
            return Ok(format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{}/{}",
                parts[3],
                parts[4..].join("/")
            ));
        }

        /* ③ 其余（`tree/…` 目录页、仓库下的别的路径）→ 拒：说不清"要哪个发布入口" */
        return Err(AppError::invalid_argument(
            "这是 GitHub 的目录页，不是一个文件 —— 请填**仓库地址**（我们会自动定位发布入口），或指向 source.json 的 blob 链接",
        )
        .with_detail(format!("收到：{trimmed}")));
    }
    if let Some(rest) = trimmed
        .strip_prefix("https://gitee.com/")
        .or_else(|| trimmed.strip_prefix("http://gitee.com/"))
    {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() < 2 {
            return Err(AppError::invalid_argument(
                "这不是一个 Gitee 仓库地址 —— 要 <owner>/<repo> 两段",
            )
            .with_detail(format!("收到：{trimmed}")));
        }
        let owner = parts[0];
        /* 仓库名可能带 `.git` 后缀（克隆地址的写法）—— 去掉，它不是产品语义 */
        let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
        if repo.is_empty() {
            return Err(
                AppError::invalid_argument("这不是一个 Gitee 仓库地址 —— 仓库名是空的")
                    .with_detail(format!("收到：{trimmed}")),
            );
        }

        /* ① 仓库地址（两段，且第二段就是那个仓库）：补默认 ref + 默认交付路径 */
        if parts.len() == 2 {
            return Ok(format!(
                "https://gitee.com/{owner}/{repo}/raw/{DEFAULT_REF}/{DELIVERY_REL_PATH}/{SOURCE_FILE}"
            ));
        }

        /* ② 已是 raw 直链：原样（Gitee 的 raw 与网页同域，得在分支里认出来，
        不能落进下面的"自建源"—— 但结果一致，就是原样吐回去） */
        if parts[2] == "raw" && parts.len() >= 5 {
            return Ok(trimmed.to_owned());
        }

        /* ③ blob 页：人显式指了哪一份（含 ref 与路径），按他指的转 raw —— 与 GitHub 对称 */
        if parts[2] == "blob" && parts.len() >= 5 {
            return Ok(format!(
                "https://gitee.com/{owner}/{repo}/raw/{}/{}",
                parts[3],
                parts[4..].join("/")
            ));
        }

        /* ④ 其余（`tree/…` 目录页、仓库下的别的路径）→ 拒：说不清"要哪个发布入口" */
        return Err(AppError::invalid_argument(
            "这是 Gitee 的目录页，不是一个文件 —— 请填**仓库地址**（我们会自动定位发布入口），或指向 source.json 的 raw 直链",
        )
        .with_detail(format!("收到：{trimmed}")));
    }
    let ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if !ok {
        return Err(AppError::invalid_argument(format!(
            "Bootstrap 地址只认 http:// 或 https://，填进来的是 {trimmed}"
        )));
    }
    Ok(trimmed.to_owned())
}

/// content 子树的三份文件（相对交付根）
pub const CONTENT_FILES: [&str; 3] = [
    "content/machine_catalog.json",
    "content/bundles.json",
    "content/assets_index.json",
];

/* ---------- 三份目录 JSON 的形状 ---------- */

/// 12.3：套餐。字段就是 `bundles.toml` 那五个 ——
/// 消费端按 `assetRefs` join [`assets_index_json`] 的 id（MKP 预设也在 `assetRefs` 里：
/// 它 2026-10-03 进了资产库，`type = 'mkPreset'`）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BundleEntry<'a> {
    id: &'a str,
    display: &'a str,
    machine_id: &'a str,
    asset_refs: &'a [String],
    updated_at: &'a Option<String>,
}

/// 12.4：资产索引的一条。**只有引用可达的资产进交付**（可达性收窄：
/// 没被任何有效内容引用的文件不进交付 —— 规则正文见 `PUBLISH-ARCHITECTURE.md` §4.5）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetIndexEntry<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: AssetKind,
    machine_id: &'a Option<String>,
    name: &'a str,
    /// **交付根相对的落点**（`mkp/…`）—— 与 catalog 的 `CatalogFile.path` 同值。
    /// 曾经这里是"相对 `assets/` 的一段、与资产根同形"，对齐后统一成 catalog 那套
    /// （算出来的，所以是 owned）
    path: String,
    slicer: &'a Option<String>,
    profile: &'a Option<String>,
}

/// 12.2：版本条目。`mkpPresetAssetId` 是**连接键**（指向 manifest 的 assets[].id），
/// 产物本体不在 JSON 里、也不在这里重新算文件名 —— manifest 与 presets/mkp/ 已有
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionEntry<'a> {
    id: &'a str,
    name: &'a str,
    tag: &'a Option<String>,
    recommended_bundle: &'a Option<String>,
    mkp_preset_asset_id: Option<String>,
}

/// 12.2：机型条目。占位机型（A2L）也在：`hasDimensions: false` 就是它的标注 ——
/// 与上游契约同形（四处皆空的占位机型同样进上游清单），消费端按这个跳过
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MachineEntry<'a> {
    id: &'a str,
    display: &'a str,
    brand: &'a str,
    external_aliases: &'a [String],
    /// 引用资产 id（join assets_index），不是文件路径
    image: &'a Option<String>,
    icon: &'a Option<String>,
    default_bundle: &'a Option<String>,
    has_dimensions: bool,
    versions: Vec<VersionEntry<'a>>,
}

/* ---------- 引用可达集（12.4 的输入） ---------- */

/// **被有效内容引用的资产**：机型 `image` / `icon` + 套餐 `assetRefs`。
///
/// 这就是「可达性」的引用面（语义正文见 `PUBLISH-ARCHITECTURE.md` §4.5）。
/// 去重靠资产 id（大小写不敏感），顺序照 assets.toml 的登记顺序 —— 稳定的输出
/// 才有稳定的 diff。**不在集合里的不进交付**（夹具的 a1-extra-image、
/// 真数据的三份模型与四份 0.2mm BBS 都是刻意的反例）。
pub fn referenced_assets(book: &Book<'_>) -> Vec<Asset> {
    let mut used: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // 引用面取**①层真源**（presets.catalog）：image/icon 的字段全在那里；
    // book.machines() 的 CatalogMachine 是它的投影（没有 image）
    for m in book.presets.catalog.machines() {
        // 占位机型不参与交付，它引用的图也不进（A2L 本来就没有图；
        // 将来给它登记了图，可达性也要等它先有 [dimensions]）
        if !m.has_dimensions {
            continue;
        }
        // 停用机型整支退出交付面（与 catalog 同一判据，判据在 presetdata 那一处）
        if !m.enabled {
            continue;
        }
        if let Some(id) = m.image.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            used.insert(id.to_lowercase());
        }
        if let Some(id) = m.icon.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            used.insert(id.to_lowercase());
        }
        // 版本描述里引用的图片也在资产库里登记，必须进可达集，
        // 否则交付目录里没有它的字节，客户端按 assetId 取不到缩略图
        for v in &m.versions {
            for id in &v.description_images {
                let id = id.trim();
                if !id.is_empty() {
                    used.insert(id.to_lowercase());
                }
            }
        }
    }
    // 停用机型的套餐一起停用 —— 它引用的资产也就不再可达
    for b in book.presets.delivery_bundles() {
        for r in &b.asset_refs {
            used.insert(r.trim().to_lowercase());
        }
    }
    book.presets
        .delivery_assets()
        .into_iter()
        .filter(|a| used.contains(&a.id.to_lowercase()))
        .cloned()
        .collect()
}

/* ---------- JSON 组装（纯函数，写盘在 write_content） ---------- */

/// 12.2：机型目录。**机型与版本的清单、关系全部来自 presets 域**，
/// mkpPresetAssetId 是唯一一处从产物侧（manifest）带过来的连接键
pub fn machine_catalog_json(book: &Book<'_>) -> serde_json::Value {
    /* 停用机型整支退出交付面（与 `catalog.json` 同一判据）：这份 content JSON
    也是客户端可寻址的，留着它等于"目录里没有、文件里还在" */
    let machines: Vec<MachineEntry<'_>> = book
        .presets
        .catalog
        .machines()
        .iter()
        .filter(|m| m.enabled)
        .map(|m| MachineEntry {
            id: &m.id,
            display: &m.display,
            brand: &m.brand,
            external_aliases: &m.external_aliases,
            image: &m.image,
            icon: &m.icon,
            default_bundle: &m.default_bundle,
            has_dimensions: m.has_dimensions,
            versions: m
                .versions
                .iter()
                .map(|v| {
                    let uid = format!("{}/{}", m.id, v.id);
                    VersionEntry {
                        id: &v.id,
                        name: &v.name,
                        tag: &v.tag,
                        recommended_bundle: &v.recommended_bundle,
                        // 连接键指向 manifest 里这一版的 mkp_preset 条目，
                        // 值就是产物名（命名规则算出）。占位版本（没有可产出的东西）
                        // 不进交付，连接键照实留空
                        mkp_preset_asset_id: book
                            .version(&uid)
                            .filter(|_| book.build_state(&uid) != BuildState::NoResources)
                            .map(|x| x.mkp_file.clone()),
                    }
                })
                .collect(),
        })
        .collect();
    let brands: Vec<serde_json::Value> = book
        .presets
        .catalog
        .brands()
        .iter()
        .map(|b| serde_json::json!({ "id": b.id, "name": b.name, "logo": b.logo }))
        .collect();
    serde_json::json!({ "brands": brands, "machines": machines })
}

/// 12.3：套餐目录。`bundles.toml` 的直出 —— 那边五个字段 + `presets` 就是契约
pub fn bundles_json(book: &Book<'_>) -> serde_json::Value {
    /* 只编进**交付面**的套餐：停用机型的套餐一起停用（客户端看不到它） */
    let bundles: Vec<BundleEntry<'_>> = book
        .presets
        .delivery_bundles()
        .into_iter()
        .map(|b| BundleEntry {
            id: &b.id,
            display: &b.display,
            machine_id: &b.machine_id,
            asset_refs: &b.asset_refs,
            updated_at: &b.updated_at,
        })
        .collect();
    serde_json::json!({ "bundles": bundles })
}

/// 12.4：资产索引。**只编进交付的那部分**（[`referenced_assets`]），
/// 位置是**交付根相对的落点**（`mkp/…`，与 catalog 的 `CatalogFile.path` 同值 —— 同一处算法）
pub fn assets_index_json(assets: &[Asset]) -> serde_json::Value {
    let entries: Vec<AssetIndexEntry<'_>> = assets
        .iter()
        .filter_map(|a| {
            // 台账里不登记进交付的那一类（今天的 `image`）不进索引 ——
            // **索引与 catalog 的登记面必须一致**：索引里有、catalog 里没有，
            // 就成了"发布了却没人能下载到"的静默坑
            let path = crate::runtime::catalog::dest_of_asset(a)?;
            Some(AssetIndexEntry {
                id: &a.id,
                kind: a.kind,
                machine_id: &a.machine_id,
                name: &a.name,
                path,
                slicer: &a.slicer,
                profile: &a.profile,
            })
        })
        .collect();
    serde_json::json!({ "assets": entries })
}

/* ---------- 落盘 ---------- */

/// 一次交付的内容写入结果
#[derive(Debug)]
pub struct DistContent {
    /// 三份目录 JSON（machine_catalog / bundles / assets_index）
    pub content_files: usize,
    /// 体检通过的 A 类资产数（**不复制**，只确认载荷根里真有那份文件；2026-10-04 起）
    pub assets_checked: usize,
}

/// `content/` 三份目录 JSON 的**正文**（纯函数，不落盘）。
///
/// ★ **写盘与预演共用这一处构造**：生成前确认要如实说"这几份会不会变"
/// （作者 2026-10-07：「我希望它还能显示一个会变化的 Json」）——
/// 预演自己再拼一份 JSON 的话，"预演说会变、真生成又不写"这种谎就躲不掉了。
pub fn content_json_texts(book: &Book<'_>) -> Result<Vec<(&'static str, String)>, AppError> {
    let referenced = referenced_assets(book);
    let values: [(&'static str, serde_json::Value); 3] = [
        (CONTENT_FILES[0], machine_catalog_json(book)),
        (CONTENT_FILES[1], bundles_json(book)),
        (CONTENT_FILES[2], assets_index_json(&referenced)),
    ];
    values
        .into_iter()
        .map(|(rel, v)| Ok((rel, serde_json::to_string_pretty(&v)?)))
        .collect()
}

/// 写三份目录 JSON，并把引用可达的资产从资产根复制进交付根（`mkp/<kind 目录>/…`）。
///
/// **资产根是参数**（依赖注入）：生产上是 `public/assets/`，测试给临时目录 ——
/// 「登记了但文件不在」在这里是错误（加载期只查 id 认不认得出，
/// 文件在不在正是发布要守的最后一道），但缺了它的测试就造不出夹具。
///
/// 落点**由 [`crate::runtime::catalog::dest_of_asset`] 给出**，不在这里拼第二次：
/// 客户端就是按那个相对位置取文件的。复制走「读源 → 原子写目标」：
/// 交付目录是只读输出（生成器的唯一出口，总纲铁律 ②），原子写保证半份文件不会出现在那里。
pub fn write_content(
    delivery_root: &Path,
    asset_root: &Path,
    book: &Book<'_>,
) -> Result<DistContent, AppError> {
    let referenced = referenced_assets(book);

    for (rel, text) in content_json_texts(book)? {
        crate::fsx::atomic::atomic_write(&delivery_root.join(rel), text.as_bytes())?;
    }

    /*
     * ★ A 类资产**不复制**（2026-10-04 作者裁决 C/甲）。
     *
     * A 类（BBS / 模型 / 图标）在 `presets/assets/` 就是唯一实体，`catalog.path`
     * 直接指它（`assets/…`，相对发布根 `presets/`）—— 云端取的就是这一份，
     * 再复制一份进 `delivery/` 等于让同一份字节有第二个真相（那正是 404 与
     * "登记面 ≠ 实体面"的根）。
     *
     * 这里保留的是**体检**：确认每一条能交付的资产，它的文件真的在载荷根里。
     * 缺了当场报错（发布不该发一个取不到的 promise），但**不写任何东西到 delivery**。
     * 发布闸的「登记面 == 实体面」那一项（`docs/PUBLISH-ARCHITECTURE.md` §5.2 ⑦）
     * 检查的就是这件事。
     */
    let checked = check_referenced_assets(asset_root, &referenced)?;

    Ok(DistContent {
        content_files: 3,
        assets_checked: checked,
    })
}

/// 引用可达的 A 类资产在载荷根里真有文件（只读）。生成与发布共用这一处体检。
fn check_referenced_assets(asset_root: &Path, referenced: &[Asset]) -> Result<usize, AppError> {
    let mut checked = 0usize;
    for a in referenced {
        // 不登记的那一类不进交付（与 catalog / 资产索引同一口径）
        if crate::runtime::catalog::dest_of_asset(a).is_none() {
            continue;
        }
        let src = asset_root.join(&a.path);
        if !src.is_file() {
            return Err(AppError::not_found(format!(
                "资产 {} 的文件不在：{}",
                a.id,
                src.display()
            ))
            .with_detail(
                "A 类资产在发布根下原地交付（不复制进 delivery）—— 文件必须在载荷根里真实存在"
                    .to_owned(),
            ));
        }
        checked += 1;
    }
    Ok(checked)
}

/// **只读核对**：[`write_content`] 该写的东西现在都还在不在（一个字节都不写）。
///
/// 拆出 plan/commit 之后它的位置变了（2026-10-28）：`publish_into` 不再自己往
/// `delivery/` 里拷资产 —— 那是"生成"那一刀的事。发布只负责核对"该在的都在"，
/// 少一份就当场报错（缺的那份不能由发布悄悄补上：补出来的东西没人审过）。
fn check_content(delivery_root: &Path, book: &Book<'_>) -> Result<DistContent, AppError> {
    let mut missing: Vec<String> = Vec::new();
    for (rel, _) in content_json_texts(book)? {
        if !delivery_root.join(rel).is_file() {
            missing.push(rel.to_owned());
        }
    }
    for a in &referenced_assets(book) {
        if crate::runtime::catalog::dest_of_asset(a).is_none() {
            continue;
        }
        /*
         * A 类资产在发布根（`presets/assets/`）原地交付，不在 `delivery/` 下 ——
         * 与 `write_content` 的体检同一口径（`dest_of_asset` 给出落点）。
         */
        let Some(rel) = crate::runtime::catalog::dest_of_asset(a) else {
            continue;
        };
        if !presets_root_of(delivery_root).join(&rel).is_file() {
            missing.push(rel);
        }
    }
    if !missing.is_empty() {
        return Err(
            AppError::not_found(format!("{} 份交付内容不在盘上", missing.len())).with_detail(
                format!(
                    "{}。先在生成视角里生成，再发布 —— 发布不替你补内容",
                    missing.join("、")
                ),
            ),
        );
    }
    Ok(DistContent {
        content_files: 3,
        assets_checked: referenced_assets(book).len(),
    })
}

/* ---------- 发布（b05 Task 13） ---------- */

/// **`delivery/` 里该有什么**（13.1）：本次发布应当存在于交付目录的全部文件，
/// 相对 `delivery/` 的路径。
///
/// ★ 2026-10-04（裁决 C/甲）起，这里**只含 delivery 自己的东西**：
///
/// - `content/` 三份自产 · `manifest.json` · `catalog.json` · `source.json`；
/// - **B 类渲染产物** `mkp/presets/<file_name>`（源里没有实体，必须落 delivery）。
///
/// **A 类资产不在这个集合里** —— 它们原地住在 `presets/assets/`，不复制进 delivery。
/// 所以这份集合的用途是 `scan_strays`（扫 delivery 残留）：*残留 = delivery 里有、这里没有*。
///
/// 想查"客户端能不能取到某条 catalog 条目"用的是另一个函数
/// （[`every_registered_path_is_reachable`] 那一路），判据是 **发布根 + `catalog.path`**
/// 而不是 delivery —— 两者的面不一样，别混。
pub fn delivery_expected_set(book: &Book<'_>) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    set.extend(CONTENT_FILES.map(str::to_owned));
    set.insert(MANIFEST_FILE.to_owned());
    set.insert(NEW_CATALOG_FILE.to_owned());
    set.insert(SOURCE_FILE.to_owned());
    set.extend(expected_products(book));
    /* 发布账本已迁到 production 根（交付目录之外），不在交付集合里。 */
    // ★ `release.json` 也住交付根（M6，2026-10-05 起）：它是**软件发布链**的信息源
    //   （客户端按 Source Manifest 的 `release` 声明取它），与预设产物同目录、不同链。
    //   不把它算进应有集合，发布闸的残留审计会永远拦着预设发布 —— 而且点「清理残留」
    //   会把客户端检查软件更新要用的那份扔进回收站（真机踩过，2026-10-06）。
    set.extend(SOFTWARE_RELEASE_FILES.iter().map(|s| (*s).to_owned()));
    //   分离签名与清单同批落交付根，属于软件发布链；与 `is_frozen` / `stage_of` 同一口径，
    //   不进预设生成事务，也不算残留。
    set.extend(SOFTWARE_RELEASE_FILES.iter().map(|s| format!("{s}.sig")));
    set
}

/// 软件发布链的全部清单（每平台 × 每通道一份）—— 都住交付根，不进预设生成事务。
/// 前缀一致的 `.sig` 也随清单同批，见 `is_frozen` / `stage_of`。
pub const SOFTWARE_RELEASE_FILES: &[&str] = &[
    crate::runtime::source::RELEASE_FILE,
    crate::runtime::source::RELEASE_PREVIEW_FILE,
    crate::runtime::source::RELEASE_WINDOWS_FILE,
    crate::runtime::source::RELEASE_WINDOWS_PREVIEW_FILE,
];

/// 交付目录里**该有产物**的那些版本 —— 「谁该有产物」的唯一出处。
///
/// 判据只有一条：占位版本（`NoResources`）没有可产出的东西，不进集合。
/// **不认 `enabled`**（作者 2026-11-08 裁决）：停用只决定"读不读、登不登记"，
/// 不决定产物在不在 —— 停用机型的产物字节留在交付目录，所以它们仍属于应有集合，
/// `scan_strays` 才不会被指使去清掉它们。
pub fn expected_versions<'a>(book: &'a Book<'_>) -> Vec<&'a VersionIdentity> {
    book.versions()
        .iter()
        .filter(|v| book.build_state(&v.uid) != BuildState::NoResources)
        .collect()
}

/// 交付目录里应有的产物路径（相对交付根）：[`expected_versions`] 的路径形态。
pub fn expected_products(book: &Book<'_>) -> BTreeSet<String> {
    expected_versions(book)
        .into_iter()
        .map(|v| format!("{MKP_PRESETS_DIR}/{}", v.mkp_file))
        .collect()
}

/// 发布清单里**登记**的那些版本：在应有产物之上再滤掉停用机型。
///
/// 与 [`expected_versions`] 是两个视图、不是两套判据：同一批版本，一个答"盘上该有什么"
/// （不认 `enabled`），一个答"清单登记谁"（认 `enabled`）。删除与清理只许按前者 ——
/// 按后者收口就会把停用机型的产物删掉。
pub fn published_versions<'a>(book: &'a Book<'_>) -> Vec<&'a VersionIdentity> {
    expected_versions(book)
        .into_iter()
        .filter(|v| !machine_disabled(book, &v.machine_id))
        .collect()
}

/// 这台机型在源里停用了吗（`enabled = false`）。
///
/// **停用只影响「发不发 / 显不显示」，不影响产物在不在**：客户端目录不列这台机型
/// （`runtime::catalog` 是唯一解释这个开关的地方），发布清单也不登记它的产物。
/// 交付目录里已经存在的产物字节**一个字节都不动** —— 不删、不改、不进回收站。
pub(super) fn machine_disabled(book: &Book<'_>, machine_id: &str) -> bool {
    book.presets
        .catalog
        .machine(machine_id)
        .is_some_and(|m| !m.enabled)
}

/// 产物名（`mkp/presets/<file>` 里那一段）属于停用机型吗。
///
/// 反查不到版本 = 不是停用：把判定交回「漏登记」那条严格判据，不拿停用给它兜底。
pub(super) fn product_disabled(book: &Book<'_>, mkp_file: &str) -> bool {
    book.versions()
        .iter()
        .find(|v| v.mkp_file == mkp_file)
        .is_some_and(|v| machine_disabled(book, &v.machine_id))
}

/* ---------- 候选集与受管范围 ---------- */

/// 预设产物组的 id
pub const GROUP_PRESETS: &str = "presets";
/// 目录与清单一的组 id
pub const GROUP_CATALOG: &str = "catalog";
/// 发布定稿 / 版本交付独占的组 id
pub const GROUP_FROZEN: &str = "frozen";
/// 不在生成器管理范围内的组 id
pub const GROUP_OTHER: &str = "other";

/// **生成器独占管理清单**：只有命中这里的文件才允许由生成事务新增、修改或删除。
///
/// 判定依据的是「这一类路径由生成器产出」，不是「本次候选集里有没有它」——
/// 源里删掉一个版本时，旧产物仍落在前缀内，才能据此判「待删除」。
/// 发布凭据、软件发布清单、资产落点与用户文件都不在这里，一律不碰。
pub fn is_managed(rel: &str) -> bool {
    if CONTENT_FILES.contains(&rel) || rel == NEW_CATALOG_FILE {
        return true;
    }
    let Some(rest) = rel.strip_prefix(&format!("{MKP_PRESETS_DIR}/")) else {
        return false;
    };
    !rest.is_empty() && !rest.contains('/') && rest.ends_with(".toml")
}

/// 由发布定稿 / 版本交付事务独占的文件：不进候选集、不进生成事务、不判删除。
fn is_frozen(rel: &str) -> bool {
    rel == MANIFEST_FILE
        || rel == SOURCE_FILE
        || SOFTWARE_RELEASE_FILES.contains(&rel)
        || SOFTWARE_RELEASE_FILES
            .iter()
            .any(|f| rel.strip_prefix(f).is_some_and(|rest| rest == ".sig"))
}

fn group_of(rel: &str) -> &'static str {
    if rel.starts_with(&format!("{MKP_PRESETS_DIR}/")) {
        GROUP_PRESETS
    } else if is_frozen(rel) {
        GROUP_FROZEN
    } else if CONTENT_FILES.contains(&rel) || rel == NEW_CATALOG_FILE || rel == SOURCE_FILE {
        GROUP_CATALOG
    } else {
        GROUP_OTHER
    }
}

/// 一份产物相对当前源的比较结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    /// 盘上没有，候选集里有
    Added,
    /// 盘上有，但字节与重算结果不同
    Modified,
    /// 盘上有、命中受管清单、候选集里没有
    Removed,
    /// 盘上字节与重算结果一致
    Same,
    /// 盘上有，但不在生成器管理范围内 —— 只报，绝不删
    Unmanaged,
    /// 由发布定稿 / 版本交付事务独占
    Frozen,
}

/// 一份文件的逐字节比较结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub rel: String,
    pub kind: DiffKind,
    pub before_size: Option<u64>,
    pub after_size: Option<u64>,
    /// 首处差异的人话（没有差异 = `None`）
    pub first_diff: Option<String>,
    /// 分组 id
    pub group: String,
}

/// 一组产物的摘要。前端只按 `all_same` 决定默认折叠，不自己数。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryGroup {
    pub id: String,
    pub label: String,
    pub total: usize,
    pub modified: usize,
    pub added: usize,
    pub removed: usize,
    pub unmanaged: usize,
    pub all_same: bool,
}

/// 从当前源机械性重算出的一份应有产物。`want` 就是不落任何时间字段的确定性字节。
#[derive(Debug, Clone)]
pub struct Candidate {
    pub rel: String,
    pub want: Vec<u8>,
    /// `false` = 只重算比对，由发布定稿负责写盘（今天只有 `source.json`）
    pub writable: bool,
}

fn first_difference(old: &[u8], want: &[u8]) -> String {
    let at = old
        .iter()
        .zip(want)
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| old.len().min(want.len()));
    format!(
        "第 {at} 字节起不同（盘上 {} B / 应有 {} B）",
        old.len(),
        want.len()
    )
}

/// 从 `artifacts` 目录里的产物字节构造这一代目录。
/// [`built_catalog`] 与候选集重算共用这一处，区别只在产物字节来自盘上还是候选集。
fn catalog_from_artifacts_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    published_at: Option<&str>,
    identity: &PublishIdentity,
    artifacts: &Path,
    cache: &FileHashCache,
) -> Result<crate::runtime::catalog::Catalog, AppError> {
    let mut catalog = crate::runtime::catalog::Catalog::build_from_presets_lenient_with_cache(
        book.presets,
        artifacts,
        Some(cache),
    );
    let rules = crate::runtime::structure::RuleTable::load(&presets_root_of(delivery_root))?;
    catalog.apply_min_client(&rules);
    /* 正式交付面的空间身份由生成规则固定写出，不再由迁移/同步脚本手填。 */
    catalog.source_channel = Some("official".to_owned());
    catalog.published_at = published_at.map(str::to_owned);
    catalog.catalog_id = identity.catalog_id.clone();
    /* 交付面按旧端字段表投影；源台账的 variants 仍留在 presets/assets.toml 里。 */
    catalog.project_for_delivery();
    /* 发布索引唯一真源是 `preset-data/production/release-index.jsonl`（管理台账）：
    生成只读 jsonl 并派生 `assetReleases`，不再从盘上旧 catalog 沿用。
    账本记过历史而真源缺失/为空/损坏 ⇒ 直接失败（不生成"看似正常"的快照）；
    修复走 `presets rebuild-index`，随后重新 generate。 */
    let ledger = super::publish_book::load(delivery_root)?;
    catalog.asset_releases = super::release_index_file::load_derived(
        delivery_root,
        ledger.as_ref(),
        super::release_index::E_RELEASE_INDEX_LOST_001,
        "生成失败：发布索引真源缺失或不完整；先运行 presets rebuild-index --check",
    )?;
    /* ★ `project_for_delivery()` 会清掉 assets[].variants 等指纹输入；必须在这里重算，
     * 否则生成候选的 revision 停留在投影前，而发布定稿的 `set_asset_releases()` 算的是
     * 投影后 —— 两边同一份源却永远差一个 revision，工作台一直报 catalog.json 待更新。 */
    catalog.refresh_revision();
    Ok(catalog)
}

/// 算一遍候选集。**不读时钟、不写交付目录**：同一份源连算两遍必须逐字节相同。
#[cfg(test)]
fn candidate_once(delivery_root: &Path, book: &Book<'_>) -> Result<Vec<Candidate>, AppError> {
    candidate_once_with_cache(delivery_root, book, &FileHashCache::new())
}

fn candidate_once_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    cache: &FileHashCache,
) -> Result<Vec<Candidate>, AppError> {
    let mut out: Vec<Candidate> = Vec::new();

    // 预设 TOML：渲染器的纯正文，不含写盘时刻。
    // 版本集合与 [`expected_versions`] 同一处算 —— 候选集不再另有一套「谁该有产物」。
    for v in expected_versions(book) {
        let rendered = super::build::render(book, &v.uid)?;
        out.push(Candidate {
            rel: format!("{MKP_PRESETS_DIR}/{}", v.mkp_file),
            want: rendered.text.into_bytes(),
            writable: true,
        });
    }

    // 三份目录 JSON
    for (rel, text) in content_json_texts(book)? {
        out.push(Candidate {
            rel: rel.to_owned(),
            want: text.into_bytes(),
            writable: true,
        });
    }

    // catalog.json 的 files[] 登记的是产物真字节哈希 —— 必须按**候选** TOML 算，
    // 不能按盘上那份旧产物算，否则"算出来的目录"与"写完之后该有的目录"是两代。
    // 借一个临时目录走与真生成完全相同的目录构造路径，保证字节形状一致。
    let tmp = tempfile::tempdir()
        .map_err(|e| AppError::io("建不出候选集临时目录").with_detail(e.to_string()))?;
    for c in &out {
        if c.rel.starts_with(&format!("{MKP_PRESETS_DIR}/")) {
            let name = c.rel.rsplit('/').next().unwrap_or(&c.rel);
            crate::fsx::atomic::atomic_write(&tmp.path().join(name), &c.want)?;
        }
    }
    let published = published_at_of(delivery_root);
    let identity = PublishIdentity::inherit_from(delivery_root);
    let catalog_text = catalog_from_artifacts_with_cache(
        delivery_root,
        book,
        published.as_deref(),
        &identity,
        tmp.path(),
        cache,
    )?
    .to_pretty_json()?;
    out.push(Candidate {
        rel: NEW_CATALOG_FILE.to_owned(),
        want: catalog_text.into_bytes(),
        writable: true,
    });

    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// **确定性硬闸**：同一份源连算两次，路径与字节必须逐份一致。
/// 不一致就地失败 —— 不继续比较，也不允许写盘。
pub fn candidate_set(delivery_root: &Path, book: &Book<'_>) -> Result<Vec<Candidate>, AppError> {
    candidate_set_with_cache(delivery_root, book, &FileHashCache::new())
}

/// 同 [`candidate_set`]，但两次确定性计算共享一次调用内的文件哈希缓存：
/// 渲染与逐字节比较**一次不省**，只是第二遍不再重复读盘 / SHA256 同一批资产。
pub(crate) fn candidate_set_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    cache: &FileHashCache,
) -> Result<Vec<Candidate>, AppError> {
    let first = candidate_once_with_cache(delivery_root, book, cache)?;
    let second = candidate_once_with_cache(delivery_root, book, cache)?;
    if first.len() != second.len() {
        return Err(AppError::internal(format!(
            "候选集不稳定：两次算出的份数不同（{} / {}）",
            first.len(),
            second.len()
        )));
    }
    for (a, b) in first.iter().zip(&second) {
        if a.rel != b.rel || a.want != b.want || a.writable != b.writable {
            return Err(
                AppError::internal(format!("候选集不稳定：{} 两次算出的字节不同", a.rel))
                    .with_detail(first_difference(&a.want, &b.want)),
            );
        }
    }
    Ok(first)
}

/// 只读比较：候选集 vs 盘上字节，外加受管清单内的待删除与范围外的未纳管。
/// 任何读不出来、算不出来的情况都明确失败，不退化成「大概一致」。
pub fn delivery_diffs(
    delivery_root: &Path,
    book: &Book<'_>,
) -> Result<(Vec<Candidate>, Vec<FileDiff>), AppError> {
    delivery_diffs_with_cache(delivery_root, book, &FileHashCache::new())
}

pub(crate) fn delivery_diffs_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    cache: &FileHashCache,
) -> Result<(Vec<Candidate>, Vec<FileDiff>), AppError> {
    let candidates = candidate_set_with_cache(delivery_root, book, cache)?;
    let known: BTreeSet<&str> = candidates.iter().map(|c| c.rel.as_str()).collect();
    let mut diffs: Vec<FileDiff> = Vec::new();

    for c in &candidates {
        let path = delivery_root.join(&c.rel);
        let old = match std::fs::read(&path) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(AppError::io(format!("读不出 {}，无法完成比较", c.rel))
                    .with_detail(e.to_string()));
            }
        };
        let (kind, before_size, first_diff) = match old {
            None => (DiffKind::Added, None, Some("盘上还没有这一份".to_owned())),
            Some(bytes) => {
                /* 「要不要写」只有一处判据（[`crate::workbench::up_to_date`]）：同内容
                 * **且**同形状。内容一致但盘上还带着已废弃的写盘字段时判「待更新」——
                 * 不写的话那几个字节永远留着，而 `catalog.json` 按候选字节登记
                 * size / sha，两边永久对不上。 */
                if crate::workbench::up_to_date(&c.rel, &bytes, &c.want) {
                    (DiffKind::Same, Some(bytes.len() as u64), None)
                } else {
                    let norm_old = crate::workbench::normalize_for_compare(&c.rel, &bytes);
                    let norm_want = crate::workbench::normalize_for_compare(&c.rel, &c.want);
                    let why = if norm_old == norm_want {
                        "内容一致，盘上这份还带着已废弃的字段（写一次清掉）".to_owned()
                    } else {
                        first_difference(&norm_old, &norm_want)
                    };
                    (DiffKind::Modified, Some(bytes.len() as u64), Some(why))
                }
            }
        };
        diffs.push(FileDiff {
            rel: c.rel.clone(),
            kind,
            before_size,
            after_size: Some(c.want.len() as u64),
            first_diff,
            group: group_of(&c.rel).to_owned(),
        });
    }

    // 盘上有、候选集里没有的：受管清单内才判待删除，范围外只报未纳管。
    let mut found: Vec<PathBuf> = Vec::new();
    collect_files(delivery_root, &mut found);
    for path in found {
        let Ok(rel_path) = path.strip_prefix(delivery_root) else {
            return Err(AppError::internal(format!(
                "交付根内的文件取不出相对路径：{}",
                path.display()
            )));
        };
        let rel = rel_path.to_string_lossy().replace('\\', "/");
        if known.contains(rel.as_str()) || is_frozen(&rel) {
            continue;
        }
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        let kind = if is_managed(&rel) {
            DiffKind::Removed
        } else {
            DiffKind::Unmanaged
        };
        diffs.push(FileDiff {
            rel: rel.clone(),
            kind,
            before_size: size,
            after_size: None,
            first_diff: Some(if kind == DiffKind::Removed {
                "当前源不再产出这一份".to_owned()
            } else {
                "不在生成器管理范围内，不会被删除".to_owned()
            }),
            group: group_of(&rel).to_owned(),
        });
    }

    // 发布 / 版本交付独占的文件也照实列出来，但不参与比较、不进事务。
    for rel in [
        MANIFEST_FILE,
        SOURCE_FILE,
        crate::runtime::source::RELEASE_FILE,
        crate::runtime::source::RELEASE_PREVIEW_FILE,
        crate::runtime::source::RELEASE_WINDOWS_FILE,
        crate::runtime::source::RELEASE_WINDOWS_PREVIEW_FILE,
    ] {
        let path = delivery_root.join(rel);
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        diffs.push(FileDiff {
            rel: rel.to_owned(),
            kind: DiffKind::Frozen,
            before_size: size,
            after_size: None,
            first_diff: None,
            group: GROUP_FROZEN.to_owned(),
        });
    }

    diffs.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok((candidates, diffs))
}

fn group_label(id: &str) -> &'static str {
    match id {
        GROUP_PRESETS => "MKP 预设",
        GROUP_CATALOG => "目录与清单",
        GROUP_FROZEN => "发布定稿",
        _ => "范围外文件",
    }
}

/// 分组摘要由后端算好，前端只按 `all_same` 决定折叠。
pub fn delivery_groups(diffs: &[FileDiff]) -> Vec<DeliveryGroup> {
    [GROUP_PRESETS, GROUP_CATALOG, GROUP_FROZEN, GROUP_OTHER]
        .into_iter()
        .filter_map(|id| {
            let rows: Vec<&FileDiff> = diffs.iter().filter(|d| d.group == id).collect();
            if rows.is_empty() {
                return None;
            }
            let modified = rows.iter().filter(|d| d.kind == DiffKind::Modified).count();
            let added = rows.iter().filter(|d| d.kind == DiffKind::Added).count();
            let removed = rows.iter().filter(|d| d.kind == DiffKind::Removed).count();
            let unmanaged = rows
                .iter()
                .filter(|d| d.kind == DiffKind::Unmanaged)
                .count();
            Some(DeliveryGroup {
                id: id.to_owned(),
                label: group_label(id).to_owned(),
                total: rows.len(),
                modified,
                added,
                removed,
                unmanaged,
                all_same: modified + added + removed + unmanaged == 0,
            })
        })
        .collect()
}

/// 一份交付文件**是谁写的**（决定界面上那句"已生成 / 还没发布"）。
///
/// 生成与发布是两道事务，写出的文件不是同一批 —— 界面上要分开说，人才知道
/// 「改了备注 / 套餐之后，哪些文件会跟着变」（作者 2026-10-07 的疑问）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStage {
    /// 生成时算出并写盘（`mkp/presets/*.toml`、`content/*.json`、`catalog.json`）
    Generate,
    /// **发布时定稿**才写（`manifest.json`、`source.json`）—— 生成不替发布定稿
    Publish,
    /// 软件发布链的东西（`release.json`）—— 与预设发布同目录、不同链
    Software,
}

/// 一份交付文件**现在处于哪一档**（2026-10-19）。
///
/// 与 [`BuildState`]（参数快照指纹）是两件事：那个判"配方改完还没重新生成"，
/// 这个判"盘上的字节与交付目录登记的对不对得上" —— 改了 3MF / 手改了 TOML
/// 不会动任何版本的 `BuildState`，但会让对应的目录条目变成 `Pending`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeliveryState {
    /// 还没有这一份（还没生成 / 还没发布）
    Missing,
    /// 内容一致
    UpToDate,
    /// 盘上有，但字节与从当前源重算出的应有内容不同
    Pending,
    /// 盘上有、命中受管清单、当前源不再产出 —— 待删除
    Removed,
    /// 盘上有，但不在生成器管理范围内 —— 只展示，不碰
    Unmanaged,
}

/// 「交付预设」卡里的一份交付文件。
///
/// 名单就是 [`delivery_expected_set`]（= 发布闸判残留用的**同一份集合**）——
/// 界面不另拼一份"大概有这些"，免得又一处两说。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryFile {
    /// 相对交付根的路径（`mkp/presets/A1-standard.toml`、`content/bundles.json`…）
    pub rel: String,
    /// 盘上有这一份没有
    pub exist: bool,
    /// 字节数（不存在 = 0）
    pub size: u64,
    /// 谁写的（见 [`DeliveryStage`]）
    pub stage: DeliveryStage,
    /// 与目录登记的关系（见 [`DeliveryState`]）
    pub state: DeliveryState,
    /// 目录里登记的大小（没登记 = `None`）
    pub registered_size: Option<u64>,
    /// `pending` 的**原因**（`None` = 不是 pending）。
    ///
    /// 2026-10-20：同一屏上「已生成 / 待更新」互相打架，根因是三把尺子混在一句话里。
    /// 拆开之后界面能说实话：配方快照旧 → 「待更新」；台账跟上了但目录登记没跟上 →
    /// 「待重算目录」；重新渲染的字节不同 → 「待更新（模板改过）」
    pub pending_reason: Option<DeliveryPendingReason>,
    /// 相对当前源重算后逐字节比出来的结论 —— 界面状态徽标只认这一格
    pub diff: DiffKind,
    /// 分组 id（见 [`DeliveryGroup`]）
    pub group: String,
}

/// 一份交付文件为什么 `pending`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeliveryPendingReason {
    /// 配方快照旧 —— 生成记录（台账指纹）对不上
    Build,
    /// 台账跟上了，但 `catalog.json` 里登记的 size/sha 对不上（目录没重算）
    Registry,
    /// 盘上的字节与**重新渲染**的结果不同（模板 / 注释改过）
    Content,
}

/// 一条**资产字节漂移**：`catalog.json` 里登记的某一份文件，与盘上真字节对不上。
///
/// 与 [`DeliveryFile`] 分开：这些是 A 类载荷（3MF / BBS / 图标），原地住在
/// `presets/assets/`，**不在交付目录里** —— 它们进的是目录的 `files[]`，
/// 不进 `delivery_expected_set`。作者改了 3MF 之后该看到的提示就在这里。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryDrift {
    /// `catalog.path`（**发布根相对**，如 `assets/models/ZOffset_Calibration_ext.3mf`）
    pub path: String,
    /// 目录登记的大小（没登记 = `None`）
    pub registered_size: Option<u64>,
    /// 盘上实际大小（取不到 = `None`）
    pub actual_size: Option<u64>,
    /// 为什么算漂移
    pub reason: DriftReason,
}

/// 漂移的四种原因（与 [`audit_catalog`] 的原话一一对应，界面按它给一句话）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DriftReason {
    /// 登记了，发布根里取不到
    Missing,
    /// 大小不同（改了字节 / 换了一版）
    Size,
    /// 大小相同、字节不同（内容动过）
    Bytes,
    /// 目录没登记 SHA / 大小 —— 这一条本身就该重算目录
    NoExpectation,
}

/// 「生成与发布」页要的一整套交付读数（2026-10-19）。
///
/// 页面外只摆汇总，点开才看明细 —— 作者：「后续预设会越来越多，不可能都显示出来」。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryStatus {
    /// 交付集合里的每一份（含全部 `mkp/presets/*.toml` 与附属 JSON）
    pub files: Vec<DeliveryFile>,
    /// 与目录登记不一致的每一条（含 A 类资产，如 3MF）—— 非空 ⇒ `catalog.json` 待重新生成
    pub drift: Vec<DeliveryDrift>,
    /// **待更新 / 未生成**的版本 uid（TOML 里 state != upToDate）——
    /// 明细底部的「生成待更新项」直接拿它当队列，不再由前端从 `BuildState` 推一遍
    pub pending_uids: Vec<String>,
    /// `catalog.json` 的盘上修改时间（RFC3339 / UTC；没有 = `None`）
    pub catalog_modified: Option<String>,
    /// `manifest.json` 的盘上修改时间（同上）
    pub manifest_modified: Option<String>,
    /// `catalog.json` 读不出来时的原话（正常 = `None`）
    pub catalog_error: Option<String>,
    /// 逐份逐字节比较的结论（含待删除与未纳管）
    pub diffs: Vec<FileDiff>,
    /// 分组摘要，后端算好；前端只按 `all_same` 决定折叠
    pub groups: Vec<DeliveryGroup>,
    /// 发布凭据是否已经失效（只读诊断）
    pub manifest_stale: bool,
    /// 失效条目，逐条点名
    pub manifest_reasons: Vec<String>,
}

/// 交付文件的分类：只认那几个**固定名**，其余都算生成写的（含 `mkp/presets/*.toml`）。
fn stage_of(rel: &str) -> DeliveryStage {
    if rel == MANIFEST_FILE || rel == SOURCE_FILE {
        DeliveryStage::Publish
    } else if SOFTWARE_RELEASE_FILES.contains(&rel)
        || SOFTWARE_RELEASE_FILES
            .iter()
            .any(|f| rel.strip_prefix(f).is_some_and(|rest| rest == ".sig"))
    {
        DeliveryStage::Software
    } else {
        DeliveryStage::Generate
    }
}

/// **交付读数**（只读）：交付集合里每一份的现况 + 目录登记漂移 + 两份清单的时间。
///
/// 供「交付预设」卡展出 —— 作者 2026-10-07：「我现在只能知道这个 TOML 的生成，
/// 我不知道这些其他的……还有什么文件需要生成的，我也想看到」；2026-10-19 起
/// 页面只摆汇总，明细在模态框里看。
pub fn delivery_status(delivery_root: &Path, book: &Book<'_>) -> Result<DeliveryStatus, AppError> {
    delivery_status_with_cache(delivery_root, book, &FileHashCache::new())
}

pub(crate) fn delivery_status_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    cache: &FileHashCache,
) -> Result<DeliveryStatus, AppError> {
    let (_candidates, diffs) = delivery_diffs_with_cache(delivery_root, book, cache)?;
    let groups = delivery_groups(&diffs);
    let (manifest_stale, manifest_reasons) = manifest_diagnosis_with_cache(delivery_root, cache)?;

    let catalog_path = delivery_root.join(NEW_CATALOG_FILE);
    let (catalog, catalog_error) = match std::fs::read(&catalog_path) {
        Err(_) => (None, None),
        Ok(raw) => match serde_json::from_slice::<crate::runtime::catalog::Catalog>(&raw) {
            Ok(c) => (Some(c), None),
            Err(e) => (
                None,
                Some(format!(
                    "catalog.json 读不出来（{e}）—— 客户端按它做下载校验，坏了要重算"
                )),
            ),
        },
    };
    let drift: Vec<DeliveryDrift> = match catalog.as_ref() {
        Some(c) => drift_of_with_cache(c, delivery_root, cache)
            .into_iter()
            .map(|(d, _)| d)
            .collect(),
        None => Vec::new(),
    };

    // 产物名 → 版本 uid，供生成队列反查
    let uid_of: BTreeMap<String, String> = book
        .build_rows()
        .into_iter()
        .filter_map(|r| r.mkp_file.map(|f| (f, r.uid)))
        .collect();
    let mut pending: BTreeSet<String> = BTreeSet::new();
    let mut files: Vec<DeliveryFile> = Vec::with_capacity(diffs.len());

    for d in &diffs {
        let path = delivery_root.join(&d.rel);
        /* 只要「在不在」与「字节数」，不必把整份文件再读一遍（目录里可能有数 MB 的 JSON）。
         * `metadata` 直接给长度，语义与原先整读后的 `bytes.len()` 一致；读不出来按不存在处理。 */
        let size = match std::fs::metadata(&path) {
            Ok(m) => Some(m.len()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(AppError::io(format!("读不出 {}，交付状态判不了", d.rel))
                    .with_detail(e.to_string()));
            }
        };
        let exist = size.is_some();
        let size = size.unwrap_or(0);
        let registered_size = catalog
            .as_ref()
            .and_then(|c| registered_entry(c, &d.rel))
            .and_then(|e| e.size);

        let (state, why) = match d.kind {
            DiffKind::Same => (DeliveryState::UpToDate, None),
            DiffKind::Added => (DeliveryState::Missing, None),
            DiffKind::Modified => (DeliveryState::Pending, Some(DeliveryPendingReason::Content)),
            DiffKind::Removed => (DeliveryState::Removed, Some(DeliveryPendingReason::Content)),
            DiffKind::Unmanaged => (DeliveryState::Unmanaged, None),
            DiffKind::Frozen => {
                if exist {
                    (DeliveryState::UpToDate, None)
                } else {
                    (DeliveryState::Missing, None)
                }
            }
        };
        if matches!(d.kind, DiffKind::Added | DiffKind::Modified) {
            if let Some(name) = d.rel.strip_prefix(&format!("{MKP_PRESETS_DIR}/")) {
                if let Some(uid) = uid_of.get(name) {
                    pending.insert(uid.clone());
                }
            }
        }
        files.push(DeliveryFile {
            stage: stage_of(&d.rel),
            rel: d.rel.clone(),
            exist,
            size,
            state,
            registered_size,
            pending_reason: why,
            diff: d.kind,
            group: d.group.clone(),
        });
    }

    let pending_uids: Vec<String> = book
        .build_rows()
        .into_iter()
        .map(|r| r.uid)
        .filter(|uid| pending.contains(uid))
        .collect();

    Ok(DeliveryStatus {
        files,
        drift,
        pending_uids,
        catalog_modified: mtime_of(&catalog_path),
        manifest_modified: mtime_of(&delivery_root.join(MANIFEST_FILE)),
        catalog_error,
        diffs,
        groups,
        manifest_stale,
        manifest_reasons,
    })
}

/// 目录里登记这一份交付文件的那一条（`catalog.path` 以**发布根**为基准，
/// 交付目录是它的 `delivery/` 子目录 —— 前缀只有这一处补）。
fn registered_entry<'a>(
    catalog: &'a crate::runtime::catalog::Catalog,
    rel: &str,
) -> Option<&'a crate::runtime::catalog::CatalogFile> {
    let want = format!("delivery/{rel}");
    catalog.files.iter().find(|f| f.path == want)
}

/// 盘上一份文件的修改时间（RFC3339 / UTC）。文件不在 = `None`
fn mtime_of(path: &Path) -> Option<String> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()
        .map(crate::workbench::clock::iso8601_of)
}

/// **登记面 vs 真字节**：`catalog.files[]` 里每一条按 `发布根 + path` 读盘比对。
///
/// 返回 `(结构化漂移, 人话消息)` 一一对应 —— 消息给 [`audit_catalog`]（预检那条待办），
/// 结构给 [`delivery_status`]（生成页的提示）。判据只有这一处。
#[cfg(test)]
fn drift_of(
    catalog: &crate::runtime::catalog::Catalog,
    delivery_root: &Path,
) -> Vec<(DeliveryDrift, String)> {
    drift_of_with_cache(catalog, delivery_root, &FileHashCache::new())
}

fn drift_of_with_cache(
    catalog: &crate::runtime::catalog::Catalog,
    delivery_root: &Path,
    cache: &FileHashCache,
) -> Vec<(DeliveryDrift, String)> {
    let mut out = Vec::new();
    for f in catalog.files.iter() {
        let on_disk = catalog_file_on_disk(delivery_root, f);
        let Some(size) = f.expected_size() else {
            out.push((
                DeliveryDrift {
                    path: f.path.clone(),
                    registered_size: f.size,
                    actual_size: std::fs::metadata(&on_disk).ok().map(|m| m.len()),
                    reason: DriftReason::NoExpectation,
                },
                format!("{}（目录没登记 SHA / 大小）", f.path),
            ));
            continue;
        };
        let Ok((actual_sha, actual_size)) = cache.sha256_and_size(&on_disk) else {
            out.push((
                DeliveryDrift {
                    path: f.path.clone(),
                    registered_size: f.size,
                    actual_size: None,
                    reason: DriftReason::Missing,
                },
                format!(
                    "{}（登记了，发布根里取不到：{}）",
                    f.path,
                    on_disk.display()
                ),
            ));
            continue;
        };
        if let Some(expected_sha) = f.expected_sha() {
            if actual_size != size {
                out.push((
                    DeliveryDrift {
                        path: f.path.clone(),
                        registered_size: f.size,
                        actual_size: Some(actual_size),
                        reason: DriftReason::Size,
                    },
                    format!(
                        "{}（目录记 {:?} 字节，实际 {} 字节）",
                        f.path, f.size, actual_size
                    ),
                ));
                continue;
            }
            if actual_sha != expected_sha {
                out.push((
                    DeliveryDrift {
                        path: f.path.clone(),
                        registered_size: f.size,
                        actual_size: Some(actual_size),
                        reason: DriftReason::Bytes,
                    },
                    format!("{}（大小相同，字节不同）", f.path),
                ));
            }
        }
    }
    out
}

/// 递归收集 `dir` 下的全部文件，返回**以 `/` 分隔**的相对路径。
/// 目录不存在（还没发布过）= 空集合
fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

/// **残留扫描**（13.4）：交付目录里存在、但不在本次交付集合内的文件。
///
/// 按字典序返回，同样的残留每次都得到同样的清单 —— 列表顺序就是处理顺序。
pub fn scan_strays(delivery_root: &Path, expected: &BTreeSet<String>) -> Vec<String> {
    let mut found: Vec<PathBuf> = Vec::new();
    collect_files(delivery_root, &mut found);
    let mut strays: Vec<String> = found
        .iter()
        .filter_map(|p| p.strip_prefix(delivery_root).ok())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !expected.contains(rel))
        .collect();
    strays.sort();
    strays
}

/// **清理残留**（13.5）：把残留文件移进 `trash_root/delivery/<stamp>/`（保留相对路径）。
///
/// 走回收而不是直接删 ——「删错了」在交付场景没有自动恢复，回收站有。
/// rename 在同一卷上是原子的；返回清理的文件数。
pub fn clean_strays(
    delivery_root: &Path,
    strays: &[String],
    trash_root: &Path,
    stamp: &str,
) -> Result<usize, AppError> {
    let mut moved = 0usize;
    for rel in strays {
        let src = delivery_root.join(rel);
        let dst = trash_root.join("delivery").join(stamp).join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::io(format!("建不出回收目录 {}", parent.display()))
                    .with_detail(e.to_string())
            })?;
        }
        std::fs::rename(&src, &dst).map_err(|e| {
            AppError::io(format!(
                "移不动残留文件：{} → {}",
                src.display(),
                dst.display()
            ))
            .with_detail(e.to_string())
        })?;
        moved += 1;
    }
    Ok(moved)
}

/* ---------- 发布凭据的只读诊断 ---------- */

/// 一条凭据失效：哪一份、为什么。
///
/// 结构化的一份，人话由 [`manifest_diagnosis`] 折出来 —— 两处读同一份判据，
/// 不会出现"界面说 9 条、诊断说 8 条"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestDrift {
    /// 发布根相对路径（`delivery/mkp/presets/A1-standard.toml`）
    pub rel: String,
    pub kind: ManifestDriftKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestDriftKind {
    /// 登记了，盘上取不到
    Missing,
    /// 大小不符（登记多少 / 盘上多少）
    Size { registered: u64, actual: u64 },
    /// 大小相同但字节不同
    Sha,
    /// 字节对得上，但**这一代目录里已经没有它**（停用机型 / 退出交付面的资产）——
    /// 定稿重写 manifest 时会被去掉，所以它同样属于「更新发布凭据」能修的那一类
    Unlisted,
}

/// **只读**：`manifest.json` 登记的每条资产逐条与盘上真字节比，返回结构化的失效清单。
///
/// 生成 / 普通保存改变了最终文件之后，这里能点名哪一条失效。重算 sha / size / 内容
/// 一致性仍归发布定稿；这里一个字节都不写，也不改发布清单。
pub fn manifest_drift(delivery_root: &Path) -> Result<Vec<ManifestDrift>, AppError> {
    manifest_drift_with_cache(delivery_root, &FileHashCache::new())
}

pub(crate) fn manifest_drift_with_cache(
    delivery_root: &Path,
    cache: &FileHashCache,
) -> Result<Vec<ManifestDrift>, AppError> {
    let path = delivery_root.join(MANIFEST_FILE);
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(
                AppError::io("manifest.json 读不出来，无法核对发布凭据").with_detail(e.to_string())
            );
        }
    };
    let value: serde_json::Value = serde_json::from_slice(&raw).map_err(|e| {
        AppError::corrupted("manifest.json 解析不了，无法核对发布凭据").with_detail(e.to_string())
    })?;
    let Some(assets) = value.get("assets").and_then(serde_json::Value::as_array) else {
        return Err(AppError::corrupted(
            "manifest.json 没有 assets[]，无法核对发布凭据",
        ));
    };
    /* 这一代目录登记了哪些 path —— 用来认「manifest 还多登着一条」。
    读不出来就只做字节核对（不拿"读不到目录"去判人多了几条）。 */
    let registered: Option<std::collections::BTreeSet<String>> =
        std::fs::read(delivery_root.join(NEW_CATALOG_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<crate::runtime::catalog::Catalog>(&b).ok())
            .map(|c| c.files.into_iter().map(|f| f.path).collect());

    let mut out: Vec<ManifestDrift> = Vec::new();
    for a in assets {
        let rel = a.get("relativePath").and_then(serde_json::Value::as_str);
        let sha = a.get("sha256").and_then(serde_json::Value::as_str);
        let size = a.get("size").and_then(serde_json::Value::as_u64);
        let (Some(rel), Some(sha), Some(size)) = (rel, sha, size) else {
            return Err(AppError::corrupted(
                "manifest.assets[] 有一条缺 relativePath / sha256 / size，无法核对",
            ));
        };
        let full = if rel.starts_with("delivery/") {
            delivery_root.parent().unwrap_or(delivery_root).join(rel)
        } else {
            presets_root_of(delivery_root).join(rel)
        };
        let kind = match cache.sha256_and_size(&full) {
            Err(_) => ManifestDriftKind::Missing,
            Ok((_, actual)) if actual != size => ManifestDriftKind::Size {
                registered: size,
                actual,
            },
            Ok((actual_sha, _)) if actual_sha != sha => ManifestDriftKind::Sha,
            /* 字节对得上，但目录里已经没有这一条 —— 定稿重写会把它去掉 */
            Ok(_) if registered.as_ref().is_some_and(|set| !set.contains(rel)) => {
                ManifestDriftKind::Unlisted
            }
            Ok(_) => continue,
        };
        out.push(ManifestDrift {
            rel: rel.to_owned(),
            kind,
        });
    }
    Ok(out)
}

/// [`manifest_drift`] 的人话版：`(有没有失效, 逐条原因)`。发布读数与交付检查读它。
///
/// 清单还不存在时**不算失效**（首次发布前就是这个状态），照实说一句。
pub fn manifest_diagnosis(delivery_root: &Path) -> Result<(bool, Vec<String>), AppError> {
    manifest_diagnosis_with_cache(delivery_root, &FileHashCache::new())
}

pub(crate) fn manifest_diagnosis_with_cache(
    delivery_root: &Path,
    cache: &FileHashCache,
) -> Result<(bool, Vec<String>), AppError> {
    if !delivery_root.join(MANIFEST_FILE).is_file() {
        return Ok((false, vec!["还没有发布清单，发布定稿后才有".to_owned()]));
    }
    let drift = manifest_drift_with_cache(delivery_root, cache)?;
    let reasons = drift
        .iter()
        .map(|d| match d.kind {
            ManifestDriftKind::Missing => format!("{}：登记了，盘上取不到", d.rel),
            ManifestDriftKind::Size { registered, actual } => format!(
                "{}：大小不符（登记 {registered} B，盘上 {actual} B）",
                d.rel
            ),
            ManifestDriftKind::Sha => format!("{}：字节不符（SHA-256 对不上）", d.rel),
            ManifestDriftKind::Unlisted => {
                format!("{}：目录里已经没有这一条了（还登在清单里）", d.rel)
            }
        })
        .collect();
    Ok((!drift.is_empty(), reasons))
}

/* ---------- 生成事务 ---------- */

/// 一次生成事务的结果。只有全量回读验证通过才交给调用方去记成功账。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOutcome {
    /// 真写了盘的相对路径
    pub written: Vec<String>,
    /// 移进回收站的相对路径
    pub removed: Vec<String>,
    /// 内容一致、没动的相对路径
    pub unchanged: Vec<String>,
    /// 回读验证通过的份数（写入 + 删除）
    pub verified: usize,
}

/// 生成事务的现场：写盘前的原字节，与已经移进回收站的文件。
///
/// 新增、修改、删除走的是同一个事务 —— 任何一步失败都按这份现场逐份还原。
pub struct GenerateTx {
    backup: BTreeMap<String, Option<Vec<u8>>>,
    moved: Vec<(String, PathBuf)>,
}

impl GenerateTx {
    /// 写盘**之前**把每一份受影响文件的原样读进内存。
    /// 读不出来（权限 / 不是文件）就当场失败，不带着半份现场往下走。
    pub fn backup(delivery_root: &Path, rels: &[String]) -> Result<Self, AppError> {
        let mut backup = BTreeMap::new();
        for rel in rels {
            let path = delivery_root.join(rel);
            let old = match std::fs::read(&path) {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    return Err(AppError::io(format!("备份不了 {rel}，生成事务中止"))
                        .with_detail(e.to_string()));
                }
            };
            backup.insert(rel.clone(), old);
        }
        Ok(Self {
            backup,
            moved: Vec::new(),
        })
    }

    /// 删除**只**对受管清单内的文件生效，且沿用 [`clean_strays`] 的回收站落点：
    /// 不真删，出事能移回来。范围外文件在这里会被明确拒绝，不是静默跳过。
    pub fn remove_managed(
        &mut self,
        delivery_root: &Path,
        trash_root: &Path,
        stamp: &str,
        rels: &[String],
    ) -> Result<Vec<String>, AppError> {
        let mut removed = Vec::new();
        for rel in rels {
            if !is_managed(rel) || is_frozen(rel) {
                return Err(AppError::invalid_argument(format!(
                    "{rel} 不在生成器独占管理清单内，拒绝删除"
                )));
            }
            let src = delivery_root.join(rel);
            let dst = trash_root.join("delivery").join(stamp).join(rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    AppError::io(format!("建不出回收目录 {}", parent.display()))
                        .with_detail(e.to_string())
                })?;
            }
            std::fs::rename(&src, &dst).map_err(|e| {
                AppError::io(format!("移不动 {rel}，生成事务中止")).with_detail(e.to_string())
            })?;
            self.moved.push((rel.clone(), dst));
            removed.push(rel.clone());
        }
        Ok(removed)
    }

    /// **回读验证**：写入的每一份逐字节等于候选字节（不剥任何字段），
    /// 删除的每一份确实不在盘上。任何一份对不上都明确失败。
    pub fn verify(
        &self,
        delivery_root: &Path,
        expected: &[(String, Vec<u8>)],
    ) -> Result<usize, AppError> {
        let mut verified = 0usize;
        for (rel, want) in expected {
            let got = std::fs::read(delivery_root.join(rel)).map_err(|e| {
                AppError::io(format!("回读验证失败：{rel} 读不出来")).with_detail(e.to_string())
            })?;
            if got != *want {
                return Err(
                    AppError::internal(format!("回读验证失败：{rel} 的字节与候选不一致"))
                        .with_detail(first_difference(&got, want)),
                );
            }
            verified += 1;
        }
        for (rel, _) in &self.moved {
            if delivery_root.join(rel).exists() {
                return Err(AppError::internal(format!(
                    "回读验证失败：{rel} 删除后仍在盘上"
                )));
            }
            verified += 1;
        }
        Ok(verified)
    }

    /// 这一轮事务实际影响的相对路径（写入 + 删除），供回执点名。
    pub fn affected(&self) -> Vec<String> {
        self.backup
            .keys()
            .cloned()
            .chain(self.moved.iter().map(|(rel, _)| rel.clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// 按现场逐份还原。还原本身失败也报错 —— 绝不把「回滚没成功」说成成功。
    pub fn rollback(&self, delivery_root: &Path) -> Result<(), AppError> {
        let mut errors: Vec<String> = Vec::new();
        for (rel, old) in &self.backup {
            let path = delivery_root.join(rel);
            let result = match old {
                Some(bytes) => crate::fsx::atomic::atomic_write(&path, bytes),
                None => match std::fs::remove_file(&path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(AppError::io(e.to_string())),
                },
            };
            if let Err(e) = result {
                errors.push(format!("{rel}：{e}"));
            }
        }
        for (rel, dst) in &self.moved {
            let src = delivery_root.join(rel);
            if let Some(parent) = src.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    errors.push(format!("{rel}：建不回目录（{e}）"));
                    continue;
                }
            }
            if let Err(e) = std::fs::rename(dst, &src) {
                errors.push(format!("{rel}：移不回来（{e}）"));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(AppError::internal("生成事务回滚没有全部完成").with_detail(errors.join("；")))
        }
    }
}

/// **整批生成事务**：算完整候选集 → 备份 → 新增 / 修改 / 删除 → 失败整体回滚 →
/// 成功后逐份回读验证。只有全量验证通过才把结果交给调用方去记成功账。
///
/// `allowed` 是本次用户确认写入的相对路径；`None` = 全部候选。`picked` 之外的
/// 候选不写，但受管清单内不再产出的文件仍按同一事务删除。
pub fn generate_transaction(
    delivery_root: &Path,
    trash_root: &Path,
    asset_root: &Path,
    book: &Book<'_>,
    stamp: &str,
    allowed: Option<&BTreeSet<String>>,
    force: bool,
) -> Result<GenerateOutcome, AppError> {
    // 资产体检在写盘之前，与「生成不替发布补内容」同一道闸
    check_referenced_assets(asset_root, &referenced_assets(book))?;
    // 候选集自带连算两次的确定性硬闸；算不出来就不该动盘
    let cache = FileHashCache::new();
    let (candidates, diffs) = delivery_diffs_with_cache(delivery_root, book, &cache)?;

    let mut writes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut unchanged: Vec<String> = Vec::new();
    for c in &candidates {
        if !c.writable {
            continue;
        }
        let Some(d) = diffs.iter().find(|x| x.rel == c.rel) else {
            return Err(AppError::internal(format!(
                "候选 {} 没有比较结论，无法确认归属",
                c.rel
            )));
        };
        if !is_managed(&c.rel) || is_frozen(&c.rel) {
            return Err(AppError::internal(format!(
                "候选 {} 不在受管清单内，生成事务中止",
                c.rel
            )));
        }
        let permitted = allowed.map_or(true, |set| set.contains(&c.rel));
        let needs_write = matches!(d.kind, DiffKind::Added | DiffKind::Modified) || force;
        if permitted && needs_write {
            writes.push((c.rel.clone(), c.want.clone()));
        } else if permitted {
            unchanged.push(c.rel.clone());
        }
    }
    let removals: Vec<String> = diffs
        .iter()
        .filter(|d| d.kind == DiffKind::Removed)
        .map(|d| d.rel.clone())
        .collect();

    let mut affected: Vec<String> = writes.iter().map(|(r, _)| r.clone()).collect();
    affected.extend(removals.iter().cloned());
    let mut tx = GenerateTx::backup(delivery_root, &affected)?;

    let applied = (|| -> Result<Vec<String>, AppError> {
        for (rel, want) in &writes {
            crate::fsx::atomic::atomic_write(&delivery_root.join(rel), want)?;
        }
        tx.remove_managed(delivery_root, trash_root, stamp, &removals)
    })();

    let result = applied.and_then(|removed| {
        let verified = tx.verify(delivery_root, &writes)?;
        Ok(GenerateOutcome {
            written: writes.iter().map(|(r, _)| r.clone()).collect(),
            removed,
            unchanged,
            verified,
        })
    });

    match result {
        Ok(outcome) => Ok(outcome),
        Err(e) => match tx.rollback(delivery_root) {
            Ok(()) => Err(e),
            Err(rollback_err) => Err(AppError::internal(format!("生成事务失败且回滚未完成：{e}"))
                .with_detail(rollback_err.message)),
        },
    }
}

/// manifest 里一条资产。**两种命名空间共存**（见模块头「两类 id 的边界」）：
/// mkp_preset 条目的 id 来自上游，资产条目的 id 是资产域 Asset.id
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistAsset {
    pub id: String,
    pub resource_type: String,
    pub machine_id: String,
    pub file_name: String,
    pub relative_path: String,
    pub sha256: String,
    pub size: u64,
}

/// 发布的元信息（从调用方带进来：clock 与渠道常量都不属于交付层）。
///
/// `version` 原先是上游 manifest 的包版本，上游删掉后没有来源、照实留空。
///
/// **最低客户端版本不在这一格里**（2026-10-04）：它只有一个来源 —— 结构规则表里对
/// 当前结构签名的那条登记，由 [`publish_into`] 自己查（见那里）。放两份必然漂，
/// 而"漂"的表现是发出去的目录说一套、manifest 说另一套。
#[derive(Debug, Clone)]
pub struct PublishMeta {
    pub stamp: String,
    pub channel: String,
    pub version: String,
    /// **这一代分到的发布身份**（`catalogId` + 正式 Tag）。
    ///
    /// `None` = 沿用盘上那一份（"重算目录"这类非发布场景）；正式发布由
    /// `publish_tx` 从账本取了号再填进来。传进来的是**已经分配好的**号，
    /// 交付层不自己数数 —— 分配只有一处（见 `publish_book` 文件头）。
    pub identity: Option<PublishIdentity>,
    /// **sourceCommit**：本次发布所基于的源码提交（发布开始时 HEAD，完整 SHA）。
    ///
    /// 发布事务随后会在它之上创建发布提交（publishCommit），因此这里记录的是发布提交的父提交。
    /// 只写进目录索引 / 账本，只做事后追溯 —— 幂等恢复**不读它**（读 `head_touches` + `InSync`），
    /// 所以它缺失、甚至写错，都不会让发布判据误判。
    /// `None` = 第一次发布 / 读不出 git（都照实留空，不编一个 sha）。
    pub commit_sha: Option<String>,
}

/// 一次发布的产出计数
#[derive(Debug)]
pub struct PublishOutcome {
    /// manifest.assets 条目数（mkp 产物 + 资产）
    pub files: usize,
    /// 其中资产条目数
    pub assets_copied: usize,
    /// 其中 mkp 产物条目数
    pub presets: usize,
    /// 这次发出去的目录里的**最低正式客户端版本**（结构规则表登记的）。
    /// `None` = 这一代还没登记 —— 发布闸会拦住这件事，所以正常路径上不会是 `None`
    pub minimum_client: Option<String>,
}

/// **发布核心**（13.1–13.8）：闸门在命令层（[`super::build::wb_publish`] 先跑校验），
/// 这里从「算交付集合」到「manifest 落盘」一条路走完：
///
/// 1. **残留扫描**：不在交付集合内的文件一律列出，**有残留就中止** ——
///    一个字节都不写，manifest 更不会写（13.4）；
/// 2. 写三份目录 JSON + 复制引用集资产（Task 12 的 [`write_content`]）；
/// 3. 读 mkp 产物与已复制的资产字节，**按发布出去的那份算 sha256**（13.6）；
/// 4. 产出 `catalog.json`（两端共用契约），并**逐条核对它的 `path` 在交付根里真有
///    那份文件、字节也对得上** —— 发布布局 = 客户端落点，这条错了在这里就红；
/// 5. manifest 最后写（13.7，原子写）。
pub fn publish_into(
    delivery_root: &Path,
    asset_root: &Path,
    book: &Book<'_>,
    meta: &PublishMeta,
) -> Result<PublishOutcome, AppError> {
    let plan = plan_publish(delivery_root, asset_root, book, meta)?;
    plan.write(delivery_root)
}

/// **一次发布要落地的东西**（[`plan_publish`] 算出来、[`PublishPlan::write`] 写下去）。
///
/// 拆这两半是为了两件必须分开的事（作者 2026-10-28）：
///
/// - **预演**（`publish --dry-run` / 工作台「预演」）要能说出"这次会发什么、第几号"，
///   却**一个字节都不许写** —— 所以它只走到 `plan_publish` 就返回；
/// - **落地**必须是"先全算完、再一次性写"，不能算到一半写一半（那是发布目录与账本
///   各说一代的来源）。
#[derive(Debug, Clone)]
pub struct PublishPlan {
    /// 这一代的目录（已带 `catalogId` / 正式 Tag / `publishedAt`）。
    pub catalog: crate::runtime::catalog::Catalog,
    /// 这一代的清单（`manifest.json`）。
    pub manifest: serde_json::Value,
    /// 这一代分到的发布身份 —— 账本按它写。
    pub identity: PublishIdentity,
    /// 这次复制/核对过的资产条数。
    pub assets_copied: usize,
    /// 这一代有几份预设产物。
    pub presets: usize,
    /// 发出去几份文件（manifest 的 assets 条数）。
    pub files: usize,
    /// 这一代的目录内容指纹（= `catalog.revision` 的快照，方便回执与账本同源取用）。
    pub revision: String,
    /// **sourceCommit**：本次发布所基于的源码提交 —— 见
    /// [`PublishMeta::commit_sha`] 与 `publish_book::Book::commit_sha`。
    pub commit_sha: Option<String>,
    /// 本批待追加到 `release-index.jsonl` 的一行（真源按批追加）。
    pub index_batch: super::release_index::IndexLine,
}

impl PublishPlan {
    /// **落地**：`release-index.jsonl` 追加 → manifest → catalog → source → 账本，全部原子写。
    ///
    /// 顺序有讲究：
    ///
    /// - jsonl 真源先追加（只保留旧字节 + 补新行）：失败即停，后续一份都不写；
    /// - catalog 由含新批次的真源派生结果构造，重算 revision 后写；
    /// - 账本**最后**：它写成功 = 这一代整代落地。
    ///
    /// 但**四份不构成一次原子提交** —— 中途断掉时盘上是"新 catalog + 旧账本"，
    /// 下次发布靠 [`crate::workbench::app::publish_book::Book::next_after`] 取最大值
    /// 继续往上编号，不会重号。真正的"同一次提交"由 git 那一层保证：这四份都在
    /// `preset-data/production/delivery/` 下，`STAGE_ALLOWLIST` 会把它们一起加进**同一笔** commit。
    pub fn write(self, delivery_root: &Path) -> Result<PublishOutcome, AppError> {
        /* 真源先追加：旧文件字节保持不变，只在其后补这一行；失败即停（后续一份都不写）。 */
        super::release_index_file::append_batch(delivery_root, &self.index_batch)?;
        crate::fsx::atomic::atomic_write_json(&delivery_root.join(MANIFEST_FILE), &self.manifest)?;
        let text = self.catalog.to_pretty_json()?;
        crate::fsx::atomic::atomic_write(&delivery_root.join(NEW_CATALOG_FILE), text.as_bytes())?;
        /* Bootstrap：客户端"云端内置地址"指向的就是它（`resolve_source` 解析它拿两个地址） */
        crate::fsx::atomic::atomic_write_json(&delivery_root.join(SOURCE_FILE), &bootstrap_json())?;
        /* ★ 账本最后写；且**必须在 git stage 之前** —— 这样它与 catalog 进同一笔 commit。
        身份是 Tag，完整性是 catalog 全文 SHA；同 Tag 异摘要在此拒绝。 */
        if let Some(line) = &self.identity.catalog_id {
            let mut ledger = crate::workbench::app::publish_book::load(delivery_root)
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    crate::workbench::app::publish_book::Book::new_line(line.clone())
                });
            ledger.catalog_hash = crate::workbench::app::publish_book::sha256_hex(text.as_bytes());
            ledger.commit_sha = self.commit_sha.clone();
            let stamp = self.catalog.published_at.clone().unwrap_or_default();
            if let Some(tag) = &self.identity.tag {
                ledger.record(tag.clone(), ledger.catalog_hash.clone(), stamp)?;
            } else {
                /* 资源类发布：不占预设批次号，只记一条资源修订摘要。 */
                ledger.record_resource_revision(ledger.catalog_hash.clone(), stamp);
            }
            crate::workbench::app::publish_book::save(delivery_root, &ledger)?;
        }
        Ok(PublishOutcome {
            files: self.files,
            assets_copied: self.assets_copied,
            presets: self.presets,
            minimum_client: self.catalog.min_client_version.clone(),
        })
    }
}

/// **算出这一次发布要落地的东西，一个字节都不写。**
///
/// `meta.identity` 决定这一代的发布身份（`None` = 沿用盘上那一份，只在
/// "重算目录"这类非发布场景出现）。预演与真正落地走**同一个**函数 ——
/// 预演说的就是真发会写的那一代。
pub fn plan_publish(
    delivery_root: &Path,
    asset_root: &Path,
    book: &Book<'_>,
    meta: &PublishMeta,
) -> Result<PublishPlan, AppError> {
    plan_publish_with_cache(delivery_root, asset_root, book, meta, &FileHashCache::new())
}

pub(crate) fn plan_publish_with_cache(
    delivery_root: &Path,
    asset_root: &Path,
    book: &Book<'_>,
    meta: &PublishMeta,
    cache: &FileHashCache,
) -> Result<PublishPlan, AppError> {
    let identity = meta
        .identity
        .clone()
        .unwrap_or_else(|| PublishIdentity::inherit_from(delivery_root));
    let expected = delivery_expected_set(book);

    // 13.4：**先扫残留，再动任何一个字节**。带着残留写新内容，
    // 等于默认「这批历史产物是好的」—— 而没人验证过它
    let strays = scan_strays(delivery_root, &expected);
    if !strays.is_empty() {
        return Err(AppError::invalid_argument(format!(
            "交付目录里有 {} 个不在本次交付集合内的残留文件，先清理再发布",
            strays.len()
        ))
        .with_detail(strays.join("、")));
    }

    /*
     * ★ 这里**必须**已经由调用方把内容生成好了（`generate_with(Scope::Stale)` 那一刀）。
     *
     * 早先 `publish_into` 自己调 `write_content` 往里拷资产；拆成 plan/commit 之后
     * 它挪到了调用方（只有真落地才允许写盘），所以这里退化成一次只读核对：
     * 该在的都在不在。少一份就是"生成没跑完"，不该由发布悄悄补。
     */
    let content = check_content(delivery_root, book)?;
    let referenced = referenced_assets(book);

    let mut assets: Vec<DistAsset> = Vec::new();
    let mut presets_count = 0usize;

    /* 停用机型不在发布清单里（客户端目录也不列它）—— 但它的产物**留在交付目录**，
    [`published_versions`] 只是不登记，不写也不删。 */
    for v in published_versions(book) {
        // 产物名由命名规则算出（机型 id + 版本 id），不再查上游 manifest
        let name = v.mkp_file.clone();
        let rel = format!("{MKP_PRESETS_DIR}/{name}");
        let (sha, size) = cache
            .sha256_and_size(&delivery_root.join(&rel))
            .map_err(|e| {
                AppError::not_found(format!("{} 的产物还没生成", v.name)).with_detail(format!(
                    "{} 不存在（{}）。先在生成视角里生成，再发布",
                    delivery_root.join(&rel).display(),
                    e
                ))
            })?;
        assets.push(DistAsset {
            // 哈希**按发布出去的那份字节算**，不抄上游的 —— 抄了就等于声明
            // 一个我们没验证过的哈希
            sha256: sha,
            size,
            // mkp 条目的 id 用产物名（唯一一处连接键，machine_catalog 的
            // mkpPresetAssetId 指向它）
            id: name.clone(),
            resource_type: "mkp_preset".to_owned(),
            machine_id: v.machine_id.clone(),
            file_name: name,
            // 发布根相对的完整路径（B 类在 `delivery/` 下）—— 与 `catalog.path` 同一基准
            relative_path: format!("delivery/{rel}"),
        });
        presets_count += 1;
    }

    for a in &referenced {
        // 落点与客户端同源；不登记的类跳过（不进交付集合，也不该进 manifest）
        let Some(rel) = crate::runtime::catalog::dest_of_asset(a) else {
            continue;
        };
        /*
         * ★ A 类资产**从载荷根读**（2026-10-04 裁决 C/甲）：它是原地交付的，
         * `delivery/` 里没有它的副本。这里算的 SHA / size 就是"客户端按
         * `baseUrl + assets/…` 取到的那份字节" —— 与 catalog 登记的期望值同源。
         */
        let (sha, size) = cache
            .sha256_and_size(&asset_root.join(&a.path))
            .map_err(|e| {
                AppError::not_found(format!("资产 {} 的文件不在载荷根", a.id))
                    .with_detail(format!("{}：{e}", asset_root.join(&a.path).display()))
            })?;
        let file_name = a.path.rsplit('/').next().unwrap_or(&a.path).to_owned();
        assets.push(DistAsset {
            sha256: sha,
            size,
            id: a.id.clone(),
            resource_type: a.kind.key().to_owned(),
            machine_id: a.machine_id.clone().unwrap_or_default(),
            file_name,
            relative_path: rel,
        });
    }

    // 结构规则表的家（`presets/`）—— 与交付根解耦，不再靠 delivery.parent()
    let presets_root = presets_root_of(delivery_root);

    // **新世界的目录**（两端共用契约）：与客户端 `runtime::Catalog` 同一个类型、
    // 同一个 schema、同一套指纹。工作台发布的是"远端那份"，客户端检查/应用更新
    // 就是对两个 revision 做比较——不再有第二种清单格式。
    // 宽松构建：没有产物的版本合法（交付集合本来就不含它）。产物目录给的就是
    // 交付根里那一格（`mkp/presets/`）——**与客户端落点同形**，不再有一层自己的坐标系。
    let mut new_catalog = crate::runtime::catalog::Catalog::build_from_presets_lenient_with_cache(
        book.presets,
        &delivery_root.join(MKP_PRESETS_DIR),
        Some(cache),
    );

    /*
     * ★ **发布身份在这一刻盖章**（2026-10-28）：`catalogId` + 正式 Tag 进了
     * `new_catalog` 之后，下面每一条核对、以及最后写出来的 catalog.json 都带着它。
     *
     * 与之配套的一条铁律：**它与 manifest / 账本进的是同一笔 commit**（都在
     * `preset-data/production/delivery/` 下，`STAGE_ALLOWLIST` 一次 stage 全收），所以"目录说 43 号、
     * 账本说 42 号"这种半截状态要么根本没提交，要么被 `publish/identity` 闸拦住。
     */
    new_catalog.catalog_id = identity.catalog_id.clone();
    new_catalog.published_at = Some(meta.stamp.clone());
    /* 正式交付面的空间身份由生成/发布规则统一写出（与 catalog_from_artifacts 同口径）。 */
    new_catalog.source_channel = Some("official".to_owned());
    /*
     * **发布索引只追加、不丢历史**：旧条目由真源 `release-index.jsonl` 派生带入，
     * 再由 build_releases_for_publish 追加本代批次。起步前先校验：账本有历史而真源
     * 缺失/为空/损坏 ⇒ 拒绝发布（否则从空起步会永久丢历史）。
     */
    let ledger = super::publish_book::load(delivery_root)?;
    let old_releases = super::release_index_file::load_derived(
        delivery_root,
        ledger.as_ref(),
        super::release_index::E_PUBLISH_INDEX_LOST_002,
        "发布失败：发布索引真源缺失或不完整，拒绝从空索引出发（会永久丢失发布历史）；先运行 presets rebuild-index --check",
    )?;
    new_catalog.asset_releases = old_releases;

    /*
     * **最低客户端版本只有一个来源**：结构规则表（`presets/structure-signatures.toml`）
     * 里对**当前结构签名**的那一条登记。
     *
     * 以前这一格抄的是上游 manifest 的 `compat`；上游删掉之后它就成了一直为空的死字段
     * （没人填、也没人读）。现在它 = `catalog.minClientVersion`，而发布闸 ⑫ 会拦住
     * "签名还没登记"的发布 —— 所以**发出去的这一格不会缺**，也不会是编出来的。
     *
     * 查不到就留空串（不猜）。真出得来这种情况，说明有人绕过了闸 —— 那正是要看见的。
     */
    let rules = crate::runtime::structure::RuleTable::load(&presets_root)?;
    new_catalog.apply_min_client(&rules);
    /* 规则填完后再走旧端兼容投影：与生成器 catalog_from_artifacts 的顺序一致，候选集逐字节稳定。 */
    new_catalog.project_for_delivery();
    /* 正式发布索引：在 revision 快照进 PublishPlan 之前填入，索引进 revision_of，
    写盘的 catalog 与账本记的是同一代。commitSha 用 sourceCommit（发布提交的父提交，即发布开始时 HEAD）。 */
    let old_releases = new_catalog.asset_releases.clone();
    let releases = crate::runtime::asset_release::build_releases_for_publish_with_tag(
        &new_catalog,
        meta.commit_sha.as_deref().unwrap_or_default(),
        &meta.stamp,
        identity.tag.as_deref(),
    );
    /* 发布闸：新追加的 MKP 批次必须使用发布事务分配的 Tag，且不得与任何旧条目同 Tag 异内容。 */
    if releases.len() > old_releases.len() {
        for r in &releases[old_releases.len()..] {
            if r.asset_kind != crate::runtime::catalog::AssetKind::Mkp {
                continue;
            }
            if let Some(tag) = identity.tag.as_deref() {
                if r.tag != tag {
                    return Err(AppError::invalid_argument(format!(
                        "发布批次 Tag 不一致：账本/事务分配 {tag}，目录算出 {}（拒绝写入不同代）",
                        r.tag
                    )));
                }
            }
            if let Some(old) = crate::runtime::asset_release::tag_content_conflict(&old_releases, r)
            {
                return Err(AppError::invalid_argument(format!(
                    "发布身份冲突：Tag {} 已登记过 {} 的不同内容，禁止覆盖（旧 sha {} / 新 sha {}）",
                    r.tag,
                    old.asset_key,
                    &old.sha256[..old.sha256.len().min(12)],
                    &r.sha256[..r.sha256.len().min(12)]
                )));
            }
        }
    }
    /*
     * 资源类发布（没有新预设批次 Tag）不得顺手盖出新的 MKP 批次条目 ——
     * 分类由 release_state 统一派生；这条是交付层的防御性核对。
     */
    if identity.tag.is_none() {
        if let Some(r) = releases.iter().find(|r| {
            r.asset_kind == crate::runtime::catalog::AssetKind::Mkp
                && !old_releases.iter().any(|o| o == *r)
        }) {
            return Err(AppError::internal(format!(
                "无新预设批次 Tag 的发布产生了 MKP 批次条目（{} {}）；参数类变更必须分配新号",
                r.asset_key, r.tag
            )));
        }
    }
    /* 发布定稿收尾：新索引必须完整保留发布前的索引（同身份同 SHA），不得变短。 */
    let mut shrink: Vec<String> = Vec::new();
    for old in old_releases
        .iter()
        .filter(|r| super::release_index::is_kept_release(r))
    {
        match releases
            .iter()
            .find(|r| r.tag == old.tag && r.asset_key == old.asset_key)
        {
            None => shrink.push(format!(
                "丢失 {}",
                super::release_index::identity_label(old)
            )),
            Some(new) if new.sha256 != old.sha256 => shrink.push(format!(
                "{} 的 SHA 被改",
                super::release_index::identity_label(old)
            )),
            Some(_) => {}
        }
        if shrink.len() >= 10 {
            break;
        }
    }
    if !shrink.is_empty() {
        return Err(AppError::invalid_argument(
            "发布定稿后的索引比发布前少了条目或改了 SHA，拒绝写入",
        )
        .with_message_code(super::release_index::E_PUBLISH_INDEX_LOST_003)
        .with_detail(shrink.join("；")));
    }
    /* 真源追加行只含本批新增条目；既有条目必须是派生结果的前缀（纯追加，不改写旧条目）。 */
    if releases.len() < old_releases.len() || releases[..old_releases.len()] != old_releases[..] {
        return Err(AppError::internal(
            "发布索引生成结果改写了既有条目（真源只允许追加）",
        ));
    }
    let added: Vec<_> = releases[old_releases.len()..].to_vec();
    let index_batch = super::release_index::IndexLine {
        schema: super::release_index::INDEX_LINE_SCHEMA,
        kind: if identity.tag.is_some() {
            "params"
        } else {
            "resources"
        }
        .to_owned(),
        tag: identity.tag.clone(),
        published_at: meta.stamp.clone(),
        commit_sha: meta.commit_sha.clone().unwrap_or_default(),
        releases: added,
    };
    new_catalog.set_asset_releases(releases);
    let minimum_client = new_catalog.min_client_version.clone().unwrap_or_default();
    /* manifest 与 catalog 必须逐条对应（单一生成器同一口径）：不再只登记「可达子集」。 */
    let manifest_assets = manifest_assets_from_catalog(&new_catalog);
    let _ = &assets;

    let manifest = serde_json::json!({
        "manifestVersion": 3,
        "channel": meta.channel,
        "updated": meta.stamp,
        "minimumClient": minimum_client,
        "version": meta.version,
        "assets": manifest_assets,
    });

    // **收尾核对**（2026-10-02）：本次发出去的每一份文件，说明书里都登记了、字节也对得上。
    //
    // 这一条把"发布布局 = 客户端落点"从约定变成运行时判据。客户端取文件的地址是
    // `数据源地址 + catalog 的 path`，所以任何一处错位都是"上传成功、用户点了下载却 404"：
    // 复制到别的目录去了、少复制一份、复制错了。跑在这里，而不是等用户在界面里撞上。
    // 顺带把 catalog 的 SHA / 大小也验了：那是下载后校验的期望值，发布时先对一遍真字节。
    //
    // 核对的是**本次发出的集合**（[`deliverable_set`]），不是 catalog 的全部条目：
    // 说明书里登记 15 条资产，但只有**被引用可达的 8 条**进交付（可达性收窄，
    // `PUBLISH-ARCHITECTURE.md` §4.5）—— 客户端也只下载它够得着的那 8 条，
    // 所以"登记得比发得多"是设计，不是漏洞。
    let registered: std::collections::HashMap<&str, &crate::runtime::catalog::CatalogFile> =
        new_catalog
            .files
            .iter()
            .map(|f| (f.path.as_str(), f))
            .collect();
    /*
     * ★ 收尾核对改成**按 `catalog.path` 在发布根下逐条核对**（2026-10-04 裁决 C/甲）。
     *
     * 以前是"拿 delivery 里的文件去说明书里找登记"，那预设了"发布物全在 delivery 里"。
     * 现在 A 类原地住在 `presets/assets/`，所以核对方向必须反过来：
     *
     *   说明书登记的每一条 → `发布根 + catalog.path` 处有没有那份文件、字节对不对
     *
     * 这正是发布闸第 ⑦ 项「登记面 == 实体面」（`PUBLISH-ARCHITECTURE.md` §5.2）——
     * 它在这里就已经跑了一遍，而且是**阻断式**的（对不上就不写 manifest）。
     *
     * 还有一个**反向**的核对（delivery 里有没有多发的）：由 `scan_strays` 用
     * [`delivery_expected_set`] 做，见本函数开头。
     */
    for f in new_catalog.files.iter() {
        if f.kind == crate::runtime::catalog::kind::PRESET {
            continue; // B 类下面单独核（它的 SHA 由生成侧写进目录，见 write_catalog_json）
        }
        let on_disk = catalog_file_on_disk(delivery_root, f);
        let bytes = std::fs::read(&on_disk).map_err(|e| {
            AppError::internal(format!("目录登记了 {}，发布根里却没有这份文件", f.path))
                .with_detail(format!(
                    "客户端会按「数据源地址 + {}」去取 —— 它必须真实存在于发布根（{}）：{e}",
                    f.path,
                    on_disk.display()
                ))
        })?;
        /*
         * 发布侧**必须**有期望值：远端目录是下载校验的权威（随包 bootstrap 目录才不登记）。
         * `None` 出现在这里说明这份 catalog 不是发布侧构建的 —— 那是接线错误，当场报出来，
         * 不能默认通过（默认通过 = 发一份没人能校验的目录出去）。
         */
        let (Some(want_size), Some(want_sha)) = (f.expected_size(), f.expected_sha()) else {
            return Err(AppError::internal(format!(
                "{} 在发布目录里没有登记 SHA / 大小 —— 远端目录必须为下载校验背书",
                f.path
            ))
            .with_detail(
                "只有随包 bootstrap 目录才允许不登记期望值；发布产物必须逐份登记".to_owned(),
            ));
        };
        if bytes.len() as u64 != want_size || sha256_of(&bytes) != want_sha {
            return Err(AppError::internal(format!(
                "{} 的字节与目录登记的不一致（大小或 SHA）",
                f.path
            ))
            .with_detail(
                "目录里的 SHA / 大小是下载后校验的期望值：对不上就是发布出去的字节与说明书说的不是同一份"
                    .to_owned(),
            ));
        }
    }

    /*
     * B 类（MKP 预设产物）单独核：它们落在 `delivery/mkp/presets/`，SHA 由生成侧写进目录。
     * 同样按 `catalog.path` 定位 —— 与 A 类同一条规则，只是根不同（发布根 vs delivery）。
     * 这一支跑完，`manifest` 才会写；任何一条取不到就是"发了一个取不到的 promise"。
     */
    for v in published_versions(book) {
        let rel = format!("{MKP_PRESETS_DIR}/{}", v.mkp_file);
        let catalog_path = format!("delivery/{rel}");
        let on_disk = delivery_root.join(&rel);
        let bytes = std::fs::read(&on_disk).map_err(|e| {
            AppError::internal(format!("产物 {} 不在交付根里", v.mkp_file)).with_detail(format!(
                "{} 不存在：{e}。先在生成视角里生成，再发布",
                on_disk.display()
            ))
        })?;
        let Some(f) = registered.get(catalog_path.as_str()) else {
            return Err(AppError::internal(format!(
                "产物 {rel} 发出来了，但说明书里没有登记 {}",
                catalog_path
            ))
            .with_detail(
                "客户端只认 catalog 的 `files[].path`：漏登记 = 发出去也没人取得到".to_owned(),
            ));
        };
        if let Some(want) = f.expected_sha() {
            if sha256_of(&bytes) != want {
                return Err(AppError::internal(format!(
                    "{} 的字节与目录登记的不一致（SHA）",
                    f.path
                )));
            }
        }
    }

    /*
     * **到此为止，一个字节都还没写** —— 全部核对通过才组装成 [`PublishPlan`]，
     * 由调用方决定落盘（[`PublishPlan::write`]）还是只报给用户看（预演）。
     *
     * 发布时刻已在上面与 manifest 的 `updated` 用**同一个戳**盖进 `new_catalog`
     * （`meta.stamp`）—— 一次发布事件只有一个时间，目录与清单不许各说一个。
     */
    Ok(PublishPlan {
        revision: new_catalog.revision.clone(),
        manifest,
        identity,
        catalog: new_catalog,
        assets_copied: content.assets_checked,
        presets: presets_count,
        files: manifest_assets.len(),
        commit_sha: meta.commit_sha.clone(),
        index_batch,
    })
}

/// 从目录构造 manifest.assets（mkp 产物 + 共享资产），保证 manifest 与 catalog 一一对应。
pub fn manifest_assets_from_catalog(catalog: &crate::runtime::catalog::Catalog) -> Vec<DistAsset> {
    let mut out = Vec::new();
    for f in &catalog.files {
        let id = if f.kind == crate::runtime::catalog::kind::PRESET {
            f.file_name.clone()
        } else {
            catalog
                .assets
                .iter()
                .find(|a| {
                    crate::runtime::catalog::dest_of_asset(a).as_deref() == Some(f.path.as_str())
                })
                .map(|a| a.id.clone())
                .unwrap_or_else(|| f.file_name.clone())
        };
        out.push(DistAsset {
            id,
            resource_type: f.kind.clone(),
            machine_id: f.machine_id.clone(),
            file_name: f.file_name.clone(),
            relative_path: f.path.clone(),
            sha256: f.sha256.clone().unwrap_or_default(),
            size: f.size.unwrap_or(0),
        });
    }
    out
}

/// **单一生成器收尾**：把与当前 catalog 同一代的 `manifest.json`、`source.json` 一次写出。
///
/// 生成（不是发布）不盖新时间、不推进发布身份；发布事务随后会带着戳与身份覆盖这两份。
pub fn write_generated_meta(delivery_root: &Path, book: &Book<'_>) -> Result<(), AppError> {
    let identity = PublishIdentity::inherit_from(delivery_root);
    let catalog = built_catalog(
        delivery_root,
        book,
        published_at_of(delivery_root).as_deref(),
        &identity,
    )?;
    let manifest = serde_json::json!({
        "manifestVersion": 3,
        "channel": "production",
        "updated": serde_json::Value::Null,
        "minimumClient": catalog.min_client_version.clone().unwrap_or_default(),
        "version": "",
        "assets": manifest_assets_from_catalog(&catalog),
    });
    crate::fsx::atomic::atomic_write_json(&delivery_root.join(MANIFEST_FILE), &manifest)?;
    crate::fsx::atomic::atomic_write_json(&delivery_root.join(SOURCE_FILE), &bootstrap_json())?;
    Ok(())
}

/// **普通同步快照的发布索引校验**：生成 / 普通同步不写发布索引 ——
/// 正式版本只由 publish 事务封版、把新批次行追加进 `release-index.jsonl` 并同批写账本。
/// 这里只做只读校验：真源缺失/坏/冲突按 `E_RELEASE_INDEX_LOST_001` 失败；目录
/// `assetReleases` 必须等于由 jsonl 派生的结果。返回 0（从不写入条目）。
pub fn reconcile_asset_releases(delivery_root: &Path) -> Result<usize, AppError> {
    let path = delivery_root.join(NEW_CATALOG_FILE);
    if !path.exists() {
        return Ok(0);
    }
    let bytes = std::fs::read(&path)?;
    let catalog = crate::runtime::Catalog::parse(&bytes)?;
    let ledger = super::publish_book::load(delivery_root)?;
    let derived = super::release_index_file::load_derived(
        delivery_root,
        ledger.as_ref(),
        super::release_index::E_RELEASE_INDEX_LOST_001,
        "发布索引真源缺失或不完整；先运行 presets rebuild-index --check",
    )?;
    let current = super::release_index::canonical_releases(&catalog.asset_releases);
    if let Some(diff) = super::release_index::derived_diff_detail(&derived, &current) {
        return Err(AppError::invalid_argument(
            "目录的 assetReleases 与 release-index.jsonl 派生结果不一致",
        )
        .with_message_code(super::release_index::E_RELEASE_INDEX_LOST_001)
        .with_detail(format!("{diff}；运行 presets generate 重算")));
    }
    Ok(0)
}

/// **只重算 catalog.json**（不动 manifest / source）—— [`publish_into`] 的目录那一半。
///
/// 为什么生成也要它（作者 2026-10-03）：`wb_generate` 直接把新产物写进交付根，
/// 清单要是不跟上，delivery 就处于「文件是新的、目录记的还是旧的」—— 客户端按目录
/// 登记的字节做下载校验，必挂（真机踩了两回：「下载失败：响应比目录登记的大」）。
/// 生成收尾把目录重算一遍，**记录永远与文件同一代**。manifest（版本 / 时间戳 /
/// 渠道，发布台账）仍归发布写 —— 生成不替发布定稿。
///
/// `published_at` 由**调用方给**（clock 不属于交付层，与 `PublishMeta` 同一条规矩）：
/// 发布传 `Some(meta.stamp)`（与 manifest.updated 同一个戳）；**生成 / 预演传旧目录的戳**
/// （[`published_at_of`]）—— 生成不是发布事件，不许盖一个新时间。
///
/// 2026-10-19：客户端**确实消费** `publishedAt`（预设页「时间」列、版本出身反查）。
/// 以前生成每次盖新戳，等于把"生成时刻"冒充成"发布时间"；而且只改时间戳会让
/// 预演永远显示 `catalog.json` 被修改（作者：「我只是浏览了一下」）。改成生成沿用旧戳后，
/// 无改动时字节完全相同、不重写；发布才盖新戳。
///
/// 目录里的资产条目**按源字节算 SHA**（[`Catalog::build_from_presets_lenient`] 的
/// 口径）—— 所以调用方要先把引用资产补进交付根（`write_content`），否则就是
/// 「目录登记了，文件不在」。
///
/// ★ **发布身份（`catalogId` / 正式 Tag）在这里一律沿用盘上那一份**
/// （2026-10-28）：生成重算目录**不是发布事件**，序号与发布线一分不动。
/// 只有 [`publish_into`] 才会带着新的 `PublishIdentity` 覆盖它。
pub fn write_catalog_json(
    delivery_root: &Path,
    book: &Book<'_>,
    published_at: Option<&str>,
) -> Result<usize, AppError> {
    let identity = PublishIdentity::inherit_from(delivery_root);
    let catalog = built_catalog(delivery_root, book, published_at, &identity)?;
    let count = catalog.files.len();
    let text = catalog.to_pretty_json()?;
    crate::fsx::atomic::atomic_write(&delivery_root.join(NEW_CATALOG_FILE), text.as_bytes())?;
    Ok(count)
}

/// 交付目录里那份 `catalog.json` 的**发布时刻**（没有目录 / 读不出来 / 没有这一格 = `None`）。
///
/// 生成与预演拿它**沿用**旧戳：生成不盖新时间，只有发布（`publish_into`）才盖。
pub fn published_at_of(delivery_root: &Path) -> Option<String> {
    let raw = std::fs::read(delivery_root.join(NEW_CATALOG_FILE)).ok()?;
    crate::runtime::catalog::Catalog::parse(&raw)
        .ok()?
        .published_at
}

/// **目录里的发布身份**（`catalogId` + 正式 Tag）。Tag 是唯一身份，没有序号。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishIdentity {
    pub catalog_id: Option<String>,
    pub tag: Option<String>,
}

impl PublishIdentity {
    /// 沿用盘上那一份（生成 / 重算用）：身份从 Tag 账本读，读不出来 = 不知道。
    pub fn inherit_from(delivery_root: &Path) -> Self {
        /* 发布身份只来自发布账本；没有账本 = 还没发布过，不沿用目录里可能残留的旧身份。 */
        let Some(book) = crate::workbench::app::publish_book::load(delivery_root)
            .ok()
            .flatten()
        else {
            return Self {
                catalog_id: None,
                tag: None,
            };
        };
        let catalog_id = std::fs::read(delivery_root.join(NEW_CATALOG_FILE))
            .ok()
            .and_then(|raw| crate::runtime::Catalog::parse(&raw).ok())
            .and_then(|c| c.catalog_id)
            .or(Some(book.catalog_id));
        Self {
            catalog_id,
            tag: book.latest_tag,
        }
    }

    pub fn new_line(catalog_id: impl Into<String>, tag: impl Into<String>) -> Self {
        Self {
            catalog_id: Some(catalog_id.into()),
            tag: Some(tag.into()),
        }
    }

    /// 资源类发布：有发布线身份，但不分配新的预设批次 Tag。
    pub fn new_resource(catalog_id: impl Into<String>) -> Self {
        Self {
            catalog_id: Some(catalog_id.into()),
            tag: None,
        }
    }
}

/// **这一代要写出的目录**（纯函数，不落盘）。
///
/// ★ 写盘（[`write_catalog_json`]）与预演（生成前确认）共用这一处构造 ——
/// 预演拿它的 [`to_pretty_json`](crate::runtime::catalog::Catalog::to_pretty_json)
/// 跟盘上那份比，比的就是真生成会写出的字节。
pub fn built_catalog(
    delivery_root: &Path,
    book: &Book<'_>,
    published_at: Option<&str>,
    identity: &PublishIdentity,
) -> Result<crate::runtime::catalog::Catalog, AppError> {
    built_catalog_with_cache(
        delivery_root,
        book,
        published_at,
        identity,
        &FileHashCache::new(),
    )
}

pub(crate) fn built_catalog_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    published_at: Option<&str>,
    identity: &PublishIdentity,
    cache: &FileHashCache,
) -> Result<crate::runtime::catalog::Catalog, AppError> {
    catalog_from_artifacts_with_cache(
        delivery_root,
        book,
        published_at,
        identity,
        &delivery_root.join(MKP_PRESETS_DIR),
        cache,
    )
}

/// **交付面的自查**（预检的「清单 ↔ 文件」一档）：三件事一起对 ——
/// 自产文件在不在 delivery、**登记的每一条**在发布根下取不取得到且字节对不对、delivery 有没有残留。
///
/// ★ **2026-10-04 起口径改成「登记面 == 实体面」**（裁决 C/甲）：不再"只查交付集合"。
/// 现在**catalog 登记的每一条**都要在 `发布根 + catalog.path` 处真能取到 ——
/// A 类查 `presets/`（原地交付），B 类查 `preset-data/production/delivery/`（渲染产物）。
///
/// 旧的"登记面刻意比交付面宽"那句话作废了：那是"复制进 delivery"时代的说法，
/// 也正是 0.2mm 那 4 份登记了却取不到的根源（`PUBLISH-ARCHITECTURE.md` §3）。
///
/// **只读**；修复动作是「在工作台生成一次」或重跑发布。
pub fn audit_catalog(delivery_root: &Path, book: &Book<'_>) -> Result<(), String> {
    audit_catalog_with_cache(delivery_root, book, &FileHashCache::new())
}

pub(crate) fn audit_catalog_with_cache(
    delivery_root: &Path,
    book: &Book<'_>,
    cache: &FileHashCache,
) -> Result<(), String> {
    let Ok(bytes) = std::fs::read(delivery_root.join(NEW_CATALOG_FILE)) else {
        return Ok(()); // 目录还没立起来（没发布过也没生成过）—— 没什么可对的
    };
    let catalog: crate::runtime::catalog::Catalog = serde_json::from_slice(&bytes)
        .map_err(|e| format!("catalog.json 读不出来（{e}）—— 客户端按它做下载校验，坏了要重算"))?;

    // 自产：content 三份 + catalog.json（生成与发布都会写）—— 只查在不在 delivery 里
    let self_made: std::collections::BTreeSet<&str> = CONTENT_FILES
        .iter()
        .copied()
        .chain([NEW_CATALOG_FILE])
        .collect();
    let publish_only: std::collections::BTreeSet<&str> =
        [MANIFEST_FILE, SOURCE_FILE].into_iter().collect();

    let mut bad: Vec<String> = Vec::new();

    // ① 自产文件（都在 delivery 里）
    for rel in self_made.iter() {
        if !delivery_root.join(rel).exists() {
            bad.push(format!("{rel}（该发的自产文件不在）"));
        }
    }
    // ② **登记的每一条**：按 `发布根 + path` 定位（A 类在 presets/，B 类在 preset-data/production/delivery/）
    //    判据在 `drift_of` —— 生成页的漂移提示与这里同一条，不养第二套
    bad.extend(
        drift_of_with_cache(&catalog, delivery_root, cache)
            .into_iter()
            .map(|(_, m)| m),
    );
    // ③ delivery 残留：`delivery/` 里有、本次发布会发的东西里没有的（delivery 面，不含 A 类）
    for rel in scan_strays(delivery_root, &delivery_expected_set(book)) {
        if publish_only.contains(rel.as_str()) {
            continue; // manifest / source 是发布台账，生成视角下还没写，不算残留
        }
        bad.push(format!("{rel}（交付目录里的残留）"));
    }

    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} 处与目录登记不一致：{}",
            bad.len(),
            bad.join("；")
        ))
    }
}

pub(crate) fn sha256_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::app::build::preset_file_name;
    use crate::workbench::domain::patch::{BuiltRecord, Committed, CommittedVersion};
    use crate::workbench::domain::testkit::{fixture_catalog, Fixture};
    use std::collections::BTreeMap;

    /// 夹具 Committed（与 issues.rs tests 的 committed() 同一份清单）
    fn committed() -> Committed {
        let mut versions = BTreeMap::new();
        for (uid, machine, vid, name) in [
            ("A1/STANDARD", "A1", "STANDARD", "标准版"),
            ("A1/FAST", "A1", "FAST", "高速版"),
            ("A2L/STANDARD", "A2L", "STANDARD", "标准版"),
            ("P1S/LITE", "P1S", "LITE", "精简版"),
        ] {
            versions.insert(
                uid.to_owned(),
                CommittedVersion {
                    machine_id: machine.to_owned(),
                    version_id: vid.to_owned(),
                    name: name.to_owned(),
                    ..Default::default()
                },
            );
        }
        Committed {
            versions,
            catalog: fixture_catalog(),
            ..Default::default()
        }
    }

    /// **引用可达集**：夹具 6 条资产里只有 4 条进交付 ——
    /// a1-extra-image（没人引用）与 p1s-bbs-02-010（没进任何套餐）是刻意的反例。
    /// 少了这条，referenced_assets 实现「永远全量」也能蒙混过去
    #[test]
    fn referenced_assets_is_the_reachable_subset() {
        let f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&f.presets, &c, &d);
        let got = referenced_assets(&book);
        let ids: Vec<&str> = got.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["a1-image", "a1-icon", "p1s-icon", "a1-bbs-04-020"],
            "可达集 = 机型 image/icon + 套餐 assetRefs；登记顺序输出"
        );
    }

    /// **停用判据只认源里的开关**，而且反查不到版本时不许猜成停用。
    ///
    /// 停用 = 不发布、不在客户端显示；产物字节照留在交付目录（作者口径）。
    /// 这条钉住"跳过"的边界：多跳一份就是把该发的东西弄丢，少跳一份就退回旧病。
    #[test]
    fn only_a_disabled_machine_leaves_the_publish_face() {
        let mut f = Fixture::load();
        f.presets
            .catalog
            .machine_mut("A1")
            .expect("夹具里有 A1")
            .enabled = false;
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&f.presets, &c, &d);

        assert!(machine_disabled(&book, "A1"), "源里写了 enabled = false");
        assert!(
            product_disabled(&book, "A1-standard.toml"),
            "产物名要能反查到那台停用机型"
        );
        assert!(!machine_disabled(&book, "P1S"), "没停用的机型不许被牵连");
        assert!(
            !product_disabled(&book, "no-such-version.toml"),
            "反查不到版本 = 不是停用（交给漏登记那条严格判据）"
        );

        /* 两个视图、一件事：盘上该有的仍在（不认 enabled），发布清单登记的不含它 */
        assert!(
            expected_products(&book).contains(&format!("{MKP_PRESETS_DIR}/A1-standard.toml")),
            "停用不删产物：应有集合里仍要有它的产物"
        );
        assert!(
            delivery_expected_set(&book).contains(&format!("{MKP_PRESETS_DIR}/A1-standard.toml")),
            "残留扫描的应有集合也含它 —— 否则「清理残留」会把它删了"
        );
        assert!(
            published_versions(&book)
                .iter()
                .all(|v| v.machine_id != "A1"),
            "发布清单不登记停用机型"
        );
        assert!(
            published_versions(&book)
                .iter()
                .any(|v| v.machine_id == "P1S"),
            "没停用的机型照旧登记"
        );
    }

    /// **「谁该有产物」只有一处算法**：候选集与应有集合逐项相等。
    ///
    /// 这两段以前是复制粘贴的两份代码，注释还自称"同源" —— 判据一旦漂，
    /// 生成写的与残留扫描认为该有的就是两批文件。
    #[test]
    fn candidate_products_match_the_expected_set() {
        let f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&f.presets, &c, &d);
        let dir = tempfile::tempdir().unwrap();
        let got: BTreeSet<String> = candidate_once(dir.path(), &book)
            .unwrap()
            .into_iter()
            .map(|x| x.rel)
            .filter(|rel| rel.starts_with(&format!("{MKP_PRESETS_DIR}/")))
            .collect();
        assert_eq!(
            got,
            expected_products(&book),
            "候选集与应有集合不许各算一套"
        );
    }

    /// 三份 JSON 的形状：字段、关系、连接键（夹具级）
    #[test]
    fn the_three_catalog_jsons_carry_the_relations() {
        let f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&f.presets, &c, &d);

        let cat = machine_catalog_json(&book);
        let machines = cat["machines"].as_array().expect("machines 数组");
        assert_eq!(machines.len(), 3, "夹具 3 台机型（含占位 A2L）");
        let a1 = machines
            .iter()
            .find(|m| m["id"] == "A1")
            .expect("A1 必须在");
        assert_eq!(a1["image"], "a1-image", "机型→资产是 id 引用");
        assert_eq!(a1["defaultBundle"], "A1_default");
        assert_eq!(a1["hasDimensions"], true);
        let versions = a1["versions"].as_array().unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(
            versions[0]["mkpPresetAssetId"], "A1-standard.toml",
            "版本→manifest 资产的连接键 = 产物名（命名规则算出）"
        );
        assert!(
            versions[0].get("presetFile").is_none(),
            "G-2 要删的字段不许写进交付契约"
        );
        let a2l = machines.iter().find(|m| m["id"] == "A2L").unwrap();
        assert_eq!(a2l["hasDimensions"], false, "占位机型有标注");

        let bundles = bundles_json(&book)["bundles"].as_array().unwrap().len();
        assert_eq!(bundles, 1, "夹具一条套餐");

        let idx = assets_index_json(&referenced_assets(&book));
        let assets = idx["assets"].as_array().unwrap();
        assert!(assets.iter().any(|a| a["id"] == "a1-bbs-04-020"));
        assert!(
            assets.iter().all(|a| a.get("sha256").is_none()),
            "sha256/size 是 Task 13.6 的事，这里不给"
        );
    }

    /// **12.6 判据（夹具级）**：write_content 落盘后，引用的每个文件
    /// 都在交付目录里真实存在；缺文件的资产要在发布侧报错而不是静默跳过
    /// ★ A 类资产**不复制进 delivery**（2026-10-04 裁决 C/甲），只做"文件真在"的体检。
    #[test]
    fn write_content_checks_a_class_assets_without_copying_them() {
        let f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&f.presets, &c, &d);

        // 夹具资产根：给可达集里的每条资产造一个假文件（登记了但文件不在
        // 是发布侧要拦的形状，所以可达集之外的 a1-extra-image 故意不造）
        let asset_root = tempfile::tempdir().unwrap();
        for rel in [
            "printers/a1.webp",
            "icons/a1.svg",
            "bbs/A1/process.json",
            "icons/p1s.svg",
        ] {
            let p = asset_root.path().join(rel);
            crate::fsx::atomic::atomic_write(&p, b"payload").unwrap();
        }

        let delivery = tempfile::tempdir().unwrap();
        let out = write_content(delivery.path(), asset_root.path(), &book).expect("落盘");
        assert_eq!(out.content_files, 3);
        // 可达集 4 条（a1-image + a1-icon + p1s-icon + a1-bbs-04-020），但 **image 类
        // 不登记进交付**（就是整机图那一档）—— 所以体检过的是 3 条
        assert_eq!(out.assets_checked, 3);
        // ★ 但它们**一个字节都不该出现在 delivery 里** —— 这就是"唯一源"
        for a in referenced_assets(&book) {
            let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                continue;
            };
            assert!(
                !delivery.path().join(&rel).exists(),
                "A 类资产不许被复制进 delivery：{rel}"
            );
        }

        // 三份 JSON 真的在盘上
        for name in ["machine_catalog.json", "bundles.json", "assets_index.json"] {
            assert!(
                delivery.path().join("content").join(name).is_file(),
                "{name}"
            );
        }
        // 12.6（2026-10-04 改口径）：资产索引里的 `path` 是**发布根相对**的
        // （`assets/…`），文件在**载荷根**里原地 —— 不再有 delivery 副本可查。
        let idx = assets_index_json(&referenced_assets(&book));
        for a in idx["assets"].as_array().unwrap() {
            let rel = a["path"].as_str().unwrap();
            assert!(
                rel.starts_with("assets/"),
                "索引里的落点要以 assets/ 开头（发布根基准）：{rel}"
            );
            let src = asset_root.path().join(rel.trim_start_matches("assets/"));
            assert!(src.is_file(), "索引里的 {} 在载荷根里不存在", a["id"]);
        }

        // 缺文件的资产：发布必须拦下，且要说清是哪一条
        let asset_root2 = tempfile::tempdir().unwrap();
        crate::fsx::atomic::atomic_write(&asset_root2.path().join("printers/a1.webp"), b"payload")
            .unwrap();
        let err = write_content(delivery.path(), asset_root2.path(), &book)
            .expect_err("文件不在必须报错");
        assert!(err.message.contains("文件不在"), "实测：{}", err.message);
    }

    /// **真数据上的交付集**（12.6 的真数据版 + 防空转锚点）。
    ///
    /// 锚点来自真数据的几个数：图标 3（P2S/X1C 借 p1s-icon）、
    /// BBS 5（九条套餐引用的是同 5 条 0.4mm）、**mkPreset 9**（2026-10-03 一版一套，
    /// 套餐 assetRefs 装上了那一版的预设登记 —— 它们没有落点、不进索引与交付）
    /// → 可达集 **20**；三份模型与四份 0.2mm BBS 没被引用，**刻意不进交付**。
    /// 12.6 逐条：索引引用的每个文件都在交付目录真实存在。
    #[test]
    fn the_real_delivery_set_matches_the_real_references() {
        let Some(root) = crate::workbench::paths::presets_root() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let Ok(asset_root) = crate::workbench::paths::assets_root() else {
            eprintln!("没定位到资产根，这条检查未执行（不是通过）");
            return;
        };
        let real = crate::workbench::presets::Presets::load_from(&root).expect("真 presets");
        let c = Committed::default();
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&real, &c, &d);

        // JSON 条数锚点：4 台机型、8 个版本、8 条套餐（一版一套）
        // （2026-11-07：P2S 停用 —— `enabled = false` 的机型连同它的套餐一起退出交付面）
        let cat = machine_catalog_json(&book);
        let machines = cat["machines"].as_array().unwrap();
        assert_eq!(machines.len(), 4, "真数据 4 台机型（P2S 已停用）");
        let versions: usize = machines
            .iter()
            .map(|m| m["versions"].as_array().unwrap().len())
            .sum();
        assert_eq!(versions, 8, "版本总数变了 —— 说清为什么再改判据");
        assert_eq!(
            bundles_json(&book)["bundles"].as_array().unwrap().len(),
            8,
            "一版一套：A1 三版 + A1_MINI 三版 + P1S / X1C 各一（P2S_default 随机型停用）"
        );

        // 可达集 22 = 整机图 5（bundled 档：被机型 image 字段引用，但 dest 为 None ——
        // 不复制、不下载、构建期随包）+ 图标 3 + BBS 5 + mkPreset 9（无落点）；
        // 模型与 0.2mm BBS 刻意不进
        // （2026-10-30：整机图 3 → 5 —— P2S / X1C 也挂上了 image 字段）
        let referenced = referenced_assets(&book);
        assert_eq!(
            referenced.len(),
            19,
            "可达集条数变了 —— 机型引用或套餐 assetRefs 动了，说清为什么\
             （2026-10-03：套餐改一版一套并装上 mkPreset 登记，11 → 20；\
             2026-11-07：P2S 停用 ⇒ 整机图 5→4、BBS 5→4、mkPreset 9→8，22 → 19）"
        );
        assert!(
            referenced.iter().all(|a| a.kind != AssetKind::Model),
            "模型没被任何内容引用，不进交付（PUBLISH-ARCHITECTURE.md §4.5）"
        );
        // 整机图被引用但**不进交付集合**（bundled 档：客户端不下载）；
        // mkPreset 同样无落点 —— 它的产物文件由生成侧按 `mkp/presets/…` 登记，
        // 台账这条只是「哪一版叫什么」的归属，不登记第二份
        for kind in [AssetKind::Image, AssetKind::MkPreset] {
            assert!(
                referenced
                    .iter()
                    .filter(|a| a.kind == kind)
                    .all(|a| crate::runtime::catalog::dest_of_asset(a).is_none()),
                "{kind:?} 类被引用但不进交付集合（无落点）"
            );
        }
        let bbs = referenced
            .iter()
            .filter(|a| a.kind == AssetKind::SlicerProfile)
            .count();
        assert_eq!(
            bbs, 4,
            "BBS 引用去重后 4 条（A1 / A1_MINI 各三份套餐共用一条；P2S 停用后少一条）"
        );

        // 落盘（真资产根 → 临时交付根）：A 类**只体检不复制**（裁决 C/甲），
        // 12.6 逐条核对 + assetRefs join 闭合
        let delivery = tempfile::tempdir().unwrap();
        let out = write_content(delivery.path(), &asset_root, &book).expect("真数据落盘");
        assert_eq!(
            out.assets_checked, 7,
            "有落点的可达资产 7 条（图标 3 + BBS 4），一条不少一条不多"
        );
        let idx = assets_index_json(&referenced);
        for a in idx["assets"].as_array().unwrap() {
            // 索引里的 path 是**发布根相对**（`assets/…`），文件在载荷根；
            // 而 delivery 里**不该有**它的副本 —— 两条都钉住
            let rel = a["path"].as_str().unwrap();
            assert!(
                rel.starts_with("assets/"),
                "索引落点要以 assets/ 开头：{rel}"
            );
            assert!(
                asset_root.join(rel.trim_start_matches("assets/")).is_file(),
                "索引里的 {} 在载荷根里不存在",
                a["id"]
            );
            assert!(
                !delivery.path().join(rel).exists(),
                "A 类资产不许出现在 delivery 里：{rel}"
            );
        }
        let index_ids: Vec<&str> = idx["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        // 只核对**进交付面**的套餐：停用机型的套餐连它引用的资产一起不发了
        for b in book.presets.delivery_bundles() {
            for r in &b.asset_refs {
                let Some(a) = book.presets.assets.get(r) else {
                    panic!("套餐 {} 引用不存在的资产 {r}", b.id);
                };
                if crate::runtime::catalog::dest_of_asset(a).is_none() {
                    // mkPreset（无落点）不在索引里 —— 它的产物条目由生成侧登记，
                    // 索引再有它就是同一个文件两条真相
                    assert!(
                        !index_ids.iter().any(|i| i.eq_ignore_ascii_case(r)),
                        "套餐 {} 引用的 {} 没有落点，不该出现在资产索引里",
                        b.id,
                        r
                    );
                    continue;
                }
                assert!(
                    index_ids.iter().any(|i| i.eq_ignore_ascii_case(r)),
                    "套餐 {} 引用的 {} 不在资产索引里 —— 引用集漏了它",
                    b.id,
                    r
                );
            }
        }
    }

    /// ★ **登记面 == 实体面**（2026-10-04 裁决 C/甲的核心判据）。
    ///
    /// 旧口径是"只查交付集合"（登记面刻意比交付面宽）；现在**每一条登记都要取得到**，
    /// 判据面是 **发布根 + `catalog.path`**：A 类查 `presets/`、B 类查 `preset-data/production/delivery/`。
    #[test]
    fn audit_requires_every_registered_path_to_exist() {
        let mut f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let asset_root = tempfile::tempdir().unwrap();
        for rel in [
            "printers/a1.webp",
            "icons/a1.svg",
            "bbs/A1/process.json",
            "icons/p1s.svg",
        ] {
            crate::fsx::atomic::atomic_write(&asset_root.path().join(rel), b"payload").unwrap();
        }
        f.presets.set_asset_root(asset_root.path());
        let book = Book::new(&f.presets, &c, &d);

        /*
         * 造出**发布根**形状：`<root>/assets/…`（A 类，载荷根原地）+ `<root>/delivery/…`。
         * 新语义下 `audit_catalog` 按「发布根 + catalog.path」核 —— 所以要这样搭。
         */
        let publish_root = tempfile::tempdir().unwrap();
        let delivery = publish_root.path().join("delivery");
        std::fs::create_dir_all(&delivery).unwrap();
        write_content(&delivery, asset_root.path(), &book).expect("三份 JSON");
        for rel in delivery_expected_set(&book)
            .iter()
            .filter(|p| p.starts_with("mkp/presets/"))
        {
            crate::fsx::atomic::atomic_write(
                &delivery.join(rel),
                format!("# preset {rel}").as_bytes(),
            )
            .unwrap();
        }
        write_catalog_json(&delivery, &book, Some("2026-10-06T00:00:00Z")).expect("目录重算");

        // A 类「实体」在发布根里 —— 把载荷根的内容摆过去（它就是原地交付的那份）
        let assets_on_publish_root = publish_root.path().join("assets");
        for a in referenced_assets(&book) {
            let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                continue;
            };
            let dst = publish_root.path().join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(asset_root.path().join(&a.path), &dst).unwrap();
        }
        let _ = assets_on_publish_root;

        // 每一条登记都取得到 → 过
        assert!(
            audit_catalog(&delivery, &book).is_ok(),
            "全齐时该过：{:?}",
            audit_catalog(&delivery, &book)
        );

        // 把发布根里**某一条 A 类资产**删掉 → 必须抓到（这就是 0.2mm 那种形状）
        let victim = referenced_assets(&book)
            .into_iter()
            .find_map(|a| crate::runtime::catalog::dest_of_asset(&a))
            .expect("夹具有一条 A 类资产");
        std::fs::remove_file(publish_root.path().join(&victim)).unwrap();
        let err = audit_catalog(&delivery, &book).unwrap_err();
        assert!(
            err.contains(&victim) && err.contains("取不到"),
            "登记了却取不到必须报出来：{err}"
        );
    }

    /// **漂移的四种原因各报各的**（2026-10-19）：大小不同 / 字节不同 / 取不到 / 没登记期望值。
    ///
    /// 纯字节输入 + 临时目录 —— 不依赖真数据恰好改过哪一份。生成页那句
    /// 「N 份资产字节变了」就是数这个 `drift`。
    #[test]
    fn drift_reports_the_four_reasons() {
        use crate::runtime::catalog::{Catalog, CatalogFile};

        let file = |path: &str, size: Option<u64>, sha: Option<String>| CatalogFile {
            kind: "model".to_owned(),
            file_name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            path: path.to_owned(),
            machine_id: String::new(),
            version_id: String::new(),
            sha256: sha,
            size,
            ..Default::default()
        };
        let catalog = Catalog {
            files: vec![
                file("assets/size.bin", Some(4), Some(sha256_of(b"good"))),
                file("assets/bytes.bin", Some(4), Some(sha256_of(b"same"))),
                file("assets/gone.bin", Some(4), Some(sha256_of(b"gone"))),
                file("assets/noexp.bin", None, None),
            ],
            ..Default::default()
        };

        let root = tempfile::tempdir().unwrap();
        crate::fsx::atomic::atomic_write(&root.path().join("assets/size.bin"), b"toolong").unwrap();
        crate::fsx::atomic::atomic_write(&root.path().join("assets/bytes.bin"), b"diff").unwrap();
        crate::fsx::atomic::atomic_write(&root.path().join("assets/noexp.bin"), b"x").unwrap();

        let got = drift_of(&catalog, &root.path().join("delivery"));
        let reason = |path: &str| {
            got.iter()
                .find(|(d, _)| d.path == path)
                .map(|(d, _)| d.reason)
        };
        assert_eq!(reason("assets/size.bin"), Some(DriftReason::Size));
        assert_eq!(reason("assets/bytes.bin"), Some(DriftReason::Bytes));
        assert_eq!(reason("assets/gone.bin"), Some(DriftReason::Missing));
        assert_eq!(
            reason("assets/noexp.bin"),
            Some(DriftReason::NoExpectation),
            "目录没登记 SHA / 大小本身就该重算"
        );
        assert_eq!(got.len(), 4, "四条各报一条：{:?}", got);
    }

    /// **交付读数三态**（2026-10-19）：产物在且与目录一致 = UpToDate；被改过 = Pending；
    /// 删掉 = Missing；目录里有一条漂了 ⇒ `catalog.json` 也该重算。
    #[test]
    fn delivery_status_classifies_up_to_date_pending_and_missing() {
        let mut f = Fixture::load();
        let mut c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        let asset_root = tempfile::tempdir().unwrap();
        for rel in [
            "printers/a1.webp",
            "icons/a1.svg",
            "bbs/A1/process.json",
            "icons/p1s.svg",
        ] {
            crate::fsx::atomic::atomic_write(&asset_root.path().join(rel), b"payload").unwrap();
        }
        f.presets.set_asset_root(asset_root.path());
        /*
         * 每个可生成版本都记一条「按当前配方生成过」的台账 —— 否则 `build_state`
         * 是 NeverBuilt，产物一律显示「未生成」，字节/渲染那一层就测不到。
         */
        let mut records: Vec<(String, String)> = Vec::new();
        {
            let probe = Book::new(&f.presets, &c, &d);
            for r in probe.build_rows() {
                // 不能用 `buildable`（它只含 stale / neverBuilt）；这里要给**已生成**
                // 的版本也记台账，否则写得进产品、判不出 Built。
                if r.state == BuildState::NoResources {
                    continue;
                }
                let fp = probe
                    .version_layers(&r.uid)
                    .expect("可生成版本取得到层")
                    .fingerprint()
                    .to_owned();
                records.push((r.uid, fp));
            }
        }
        for (uid, fp) in records {
            c.built.insert(
                uid,
                BuiltRecord {
                    stamp: "2026-10-06T00:00:00Z".to_owned(),
                    fingerprint: fp,
                },
            );
        }
        let book = Book::new(&f.presets, &c, &d);

        let publish_root = tempfile::tempdir().unwrap();
        let delivery = publish_root.path().join("delivery");
        std::fs::create_dir_all(&delivery).unwrap();
        write_content(&delivery, asset_root.path(), &book).expect("三份 JSON");
        /*
         * 产物写成**真渲染器**的输出：引入渲染比对之后，假文本 `# preset …` 会被判
         * 「待更新」，初始 UpToDate 就测不到了。
         */
        let mut a1_text = String::new();
        for r in book.build_rows() {
            if r.state == BuildState::NoResources {
                continue;
            }
            let Some(name) = r.mkp_file.clone() else {
                continue;
            };
            let rendered =
                super::super::build::render(&book, &r.uid).expect("可生成版本渲染得出来");
            if r.uid == "A1/STANDARD" {
                a1_text = rendered.text.clone();
            }
            crate::fsx::atomic::atomic_write(
                &delivery.join(format!("mkp/presets/{name}")),
                rendered.text.as_bytes(),
            )
            .unwrap();
        }
        write_catalog_json(&delivery, &book, Some("2026-10-06T00:00:00Z")).expect("目录重算");
        // A 类「实体」摆到发布根（它就是原地交付的那份）
        for a in referenced_assets(&book) {
            let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                continue;
            };
            let dst = publish_root.path().join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(asset_root.path().join(&a.path), &dst).unwrap();
        }

        let state_of = |s: &DeliveryStatus, rel: &str| {
            s.files
                .iter()
                .find(|x| x.rel == rel)
                .map(|x| x.state)
                .unwrap_or_else(|| panic!("交付集合里没有 {rel}"))
        };

        let a1 = preset_file_name("A1", "STANDARD");
        let rel = format!("mkp/presets/{a1}");

        let status = delivery_status(&delivery, &book).expect("交付读数");
        assert!(status.catalog_error.is_none(), "目录读得出来");
        assert!(
            status.drift.is_empty(),
            "全齐时没有漂移：{:?}",
            status.drift
        );
        assert!(status.catalog_modified.is_some(), "目录重算时间读得出");
        assert_eq!(state_of(&status, "catalog.json"), DeliveryState::UpToDate);
        assert_eq!(state_of(&status, CONTENT_FILES[0]), DeliveryState::UpToDate);
        assert_eq!(state_of(&status, MANIFEST_FILE), DeliveryState::Missing);
        assert_eq!(state_of(&status, &rel), DeliveryState::UpToDate);
        assert!(
            status.pending_uids.is_empty(),
            "全齐时没有待更新：{:?}",
            status.pending_uids
        );

        /*
         * **模板变化**（作者 2026-10-19 截图里的 `A1-fast`）：产物少一行注释，
         * 目录也登记这份字节 —— 配方与登记都对得上，只有重新渲染能看出不同。
         * 必须报「待更新」，并且进生成队列。
         */
        let aged = a1_text.replacen("# machine: A1\n", "", 1);
        assert_ne!(aged, a1_text, "模板行要真的删掉一行");
        crate::fsx::atomic::atomic_write(&delivery.join(&rel), aged.as_bytes()).unwrap();
        write_catalog_json(&delivery, &book, Some("2026-10-06T00:00:01Z")).expect("目录重算");
        let status = delivery_status(&delivery, &book).expect("交付读数");
        assert_eq!(
            state_of(&status, &rel),
            DeliveryState::Pending,
            "模板变了必须待更新（不能只信配方指纹）"
        );
        assert!(
            status.pending_uids.iter().any(|u| u == "A1/STANDARD"),
            "生成队列要带上它：{:?}",
            status.pending_uids
        );
        assert_eq!(
            state_of(&status, "catalog.json"),
            DeliveryState::Pending,
            "盘上目录登记的是被改坏产物的哈希，与按当前源重算的目录不同"
        );

        // 写回当前渲染器的那份 → 回到已生成
        crate::fsx::atomic::atomic_write(&delivery.join(&rel), a1_text.as_bytes()).unwrap();
        write_catalog_json(&delivery, &book, Some("2026-10-06T00:00:02Z")).expect("目录重算");
        assert_eq!(
            state_of(&delivery_status(&delivery, &book).expect("交付读数"), &rel),
            DeliveryState::UpToDate
        );

        /* 改一份产物（大小也变）→ 那份 TOML 待更新，漂移指着它。
         * `catalog.json` 的应有字节按**当前源**重算，盘上目录登记的就是这个值 ——
         * 目录本身的内容没有过时，不需要跟着标待更新。待更新的是产物本身。 */
        crate::fsx::atomic::atomic_write(&delivery.join(&rel), b"# changed payload").unwrap();
        let status = delivery_status(&delivery, &book).expect("交付读数");
        assert_eq!(state_of(&status, &rel), DeliveryState::Pending);
        assert_eq!(
            state_of(&status, "catalog.json"),
            DeliveryState::UpToDate,
            "目录登记的是应有字节，不该因为盘上产物被手改就说目录待重算"
        );
        assert!(
            status
                .drift
                .iter()
                .any(|x| x.path == format!("delivery/{rel}") && x.reason == DriftReason::Size),
            "漂移要指着那一份：{:?}",
            status.drift
        );

        // 恢复内容再判：配方这一侧跟上时，字节一致 = 已生成
        crate::fsx::atomic::atomic_write(&delivery.join(&rel), a1_text.as_bytes()).unwrap();
        assert_eq!(
            state_of(&delivery_status(&delivery, &book).expect("交付读数"), &rel),
            DeliveryState::UpToDate
        );

        /* **源改过（盘上那份与现在会算出来的不同）** → 必须显示「待更新」
         * （2026-10-19 作者：`A1/FASTV3.3` 在①卡说待更新、明细里却显示已生成）。
         *
         * 2026-11-01 改判：原来是拿"台账指纹对不上"模拟"配方改过"，现在判据是字节，
         * 所以直接改盘上那份产物 —— 那才是"源改过、产物没跟上"的真实样子。
         * 台账不参与：这条断言在台账**为空**的情况下也必须成立。 */
        let tampered = format!("{a1_text}\n# 手改了一行\n");
        crate::fsx::atomic::atomic_write(&delivery.join(&rel), tampered.as_bytes()).unwrap();
        let status = delivery_status(&delivery, &book).expect("交付读数");
        assert_eq!(
            state_of(&status, &rel),
            DeliveryState::Pending,
            "盘上那份与当前渲染不同，不能显示已生成"
        );
        assert_eq!(
            state_of(&status, "catalog.json"),
            DeliveryState::UpToDate,
            "目录按当前源重算没变，待更新的是产物本身"
        );

        /* **没有生成记录、盘上也没有产物** → 未生成。
         *
         * 注意：判据是"盘上有没有 + 字节对不对"，不是"台账有没有"。下面先把
         * 产物删掉再判 —— 只要盘上那份还在且对得上，台账空着也该是 `UpToDate`。 */
        std::fs::remove_file(delivery.join(&rel)).unwrap();
        let never = committed();
        let never_book = Book::new(&f.presets, &never, &d);
        let status = delivery_status(&delivery, &never_book).expect("交付读数");
        assert_eq!(
            state_of(&status, &rel),
            DeliveryState::Missing,
            "盘上没有产物就是未生成（与台账无关）"
        );
        let status = delivery_status(&delivery, &book).expect("交付读数");
        assert_eq!(state_of(&status, &rel), DeliveryState::Missing);
        assert!(
            status
                .drift
                .iter()
                .any(|x| x.path == format!("delivery/{rel}") && x.reason == DriftReason::Missing),
            "取不到也要说：{:?}",
            status.drift
        );
    }

    /* ---------- 发布（b05 Task 13） ---------- */

    /// **发布全链**（13.4 → 13.8）：残留拦下 → 清理 → 重发 → manifest v3 条目齐、
    /// 哈希与真实文件一致、交付目录里没有清单之外的文件。
    ///
    /// 这是 13.8 的主判据：**manifest 条目数等于交付目录实际文件数**（口径见下），
    /// 每条 sha256 与文件真实哈希一致。少一条都不行 —— manifest 少描述一个文件，
    /// 消费端就少下载一个；多描述一个，客户端就 404 一个
    #[test]
    fn publish_blocks_on_strays_then_manifests_every_delivered_file() {
        let mut f = Fixture::load();
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();
        // 载荷根：夹具默认不带（`Fixture::load` 只写 TOML），这里补上 ——
        // 生产上 `load_presets` 会挂真实载荷根，挂上之后说明书里才会有资产条目
        // （没挂 = 资产全部算"载荷缺失"，目录里只剩预设，发布侧的收尾核对会当场发现）
        let asset_root = tempfile::tempdir().unwrap();
        for rel in [
            "printers/a1.webp",
            "icons/a1.svg",
            "bbs/A1/process.json",
            "icons/p1s.svg",
        ] {
            crate::fsx::atomic::atomic_write(&asset_root.path().join(rel), b"payload").unwrap();
        }
        f.presets.set_asset_root(asset_root.path());
        let book = Book::new(&f.presets, &c, &d);

        // 交付集合（13.1）：content 3 + manifest + catalog.json + source.json +
        // 夹具资产 3 + mkp 产物 3。夹具可达集有 4 条，`a1-image` 是 image 类 ——
        // **不登记进交付**（整机图那条规则）
        // delivery 面（2026-10-04 起**不含 A 类资产** —— 它们原地交付）
        let expected = delivery_expected_set(&book);
        assert_eq!(
            expected.len(),
            17,
            "content 3 + manifest 1 + catalog.json 1 + source.json 1 + **4 份平台清单** \
             + **4 份清单分离签名** + mkp 产物 3 = 17（发布账本已移到 production 根，A 类资产原地交付不进 delivery）"
        );
        assert!(expected.contains("mkp/presets/A1-standard.toml"));
        assert!(
            !expected.iter().any(|p| p.starts_with("assets/")),
            "A 类资产不进 delivery 面：{expected:?}"
        );
        assert!(
            expected.contains(NEW_CATALOG_FILE),
            "新世界目录在交付集合里"
        );
        assert!(
            expected.contains(SOURCE_FILE),
            "Bootstrap（source.json）在交付集合里"
        );

        // ★ 发布根形状：`<publish_root>/delivery`（发布物）+ `<publish_root>/assets`（A 类原地）
        let publish_root = tempfile::tempdir().unwrap();
        let delivery = publish_root.path().join("delivery");
        std::fs::create_dir_all(&delivery).unwrap();
        for a in referenced_assets(&book) {
            let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                continue;
            };
            let dst = publish_root.path().join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(asset_root.path().join(&a.path), &dst).unwrap();
        }
        // 夹具三版的 mkp 产物（wb_generate 的等价物：文件在，内容任意）；
        // 落点就是 `wb_generate` 落的那一格
        for name in ["A1-standard.toml", "A1-fast.toml", "P1S-lite.toml"] {
            crate::fsx::atomic::atomic_write(
                &delivery.join(MKP_PRESETS_DIR).join(name),
                format!("# preset {name}").as_bytes(),
            )
            .unwrap();
        }

        // **残留拦截**（13.4）：放一个不在集合内的文件 → 中止，且不写任何东西
        crate::fsx::atomic::atomic_write(&delivery.join("stale.json"), b"old").unwrap();
        let meta = PublishMeta {
            stamp: "2026-09-24T00:00:00Z".to_owned(),
            channel: "stable".to_owned(),
            version: String::new(),
            identity: Some(PublishIdentity::new_line(
                "support-ease",
                "preset-v0.0.20.0",
            )),
            commit_sha: None,
        };
        let err = publish_into(&delivery, asset_root.path(), &book, &meta)
            .expect_err("有残留必须中止发布");
        assert!(err.message.contains("残留"), "实测：{}", err.message);
        assert!(
            err.detail.unwrap_or_default().contains("stale.json"),
            "要列出残留是哪个文件"
        );
        assert!(!delivery.join("manifest.json").exists(), "不写 manifest");
        assert_eq!(
            std::fs::read(delivery.join("stale.json")).unwrap(),
            b"old",
            "中止发布时一个字节都不该动"
        );

        // **清理残留**（13.5）：进回收站（保留相对路径），不直接删
        let trash = tempfile::tempdir().unwrap();
        let strays = scan_strays(&delivery, &expected);
        assert_eq!(strays, vec!["stale.json"]);
        let moved = clean_strays(&delivery, &strays, trash.path(), "20260924").unwrap();
        assert_eq!(moved, 1);
        assert!(!delivery.join("stale.json").exists());
        assert_eq!(
            std::fs::read(trash.path().join("delivery/20260924/stale.json")).unwrap(),
            b"old",
            "回收站里要能找回原文件"
        );

        // **重发成功**：manifest v3、无 bundles 字段（第二份套餐列表删掉了）、
        // 条目 = mkp 3 + 资产 3（可达 4 条里 image 类不进）
        //
        // 先补 `write_content`：`content/` 是生成的产物，`publish_into` 只核对不补
        // （2026-10-28 plan/commit 拆分后 —— 发布不再私下往交付根里拷东西）
        write_content(&delivery, asset_root.path(), &book).unwrap();
        let out = publish_into(&delivery, asset_root.path(), &book, &meta).expect("发布");
        assert_eq!(out.presets, 3);
        /*
         * `assets_copied` 是**引用可达且登记**的资产条数（体检口径，是否真复制进
         * delivery 是另一回事 —— A 类原地交付）。拆成 plan/commit 之后这个数由
         * `check_content` 给，取的是引用集总数（**4**，含 image 类那条）；
         * 进交付/进 catalog 的仍是 3 条（下面 `files` = 3 预设 + 3 资产）。
         */
        assert_eq!(out.assets_copied, 4);
        assert_eq!(out.files, 6);

        let manifest_text = std::fs::read_to_string(delivery.join("manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest_text).unwrap();
        assert_eq!(manifest["manifestVersion"], 3, "结构变了就升版本");
        assert!(
            manifest.get("bundles").is_none(),
            "套餐的唯一真相在 bundles.json"
        );

        // **新世界目录**：与客户端同 schema、指纹非空、条目 = 有产物的版本；
        // 内容字节的 SHA 与 delivery 里真实字节一致（消费端将来拿它当校验期望值）
        let new_catalog = crate::runtime::Catalog::parse(
            &std::fs::read(delivery.join(NEW_CATALOG_FILE)).expect("catalog.json 该被写出"),
        )
        .expect("发布产出的 catalog.json 必须是合法目录");
        assert_eq!(
            new_catalog.catalog_schema,
            crate::runtime::catalog::CATALOG_SCHEMA
        );
        assert_eq!(new_catalog.revision.len(), 16, "指纹 16 位");
        assert_eq!(
            new_catalog.files.len(),
            6,
            "夹具：3 个有产物的版本 + 3 条有载荷的资产 —— p1s-bbs-02-010 没被引用、\
             夹具载荷根里也没造它的文件，两条 image 类不登记"
        );
        for f in &new_catalog.files {
            /*
             * 按目录登记的 path 去**发布根**取（不是按 file_name 拼，也不在 delivery 里找）——
             * 客户端就是这么取的：数据源地址 + path。A 类在 `<发布根>/assets/`，
             * B 类在 `<发布根>/delivery/mkp/presets/` —— 同一套 path 语义，两个落点。
             */
            let bytes = std::fs::read(publish_root.path().join(&f.path))
                .unwrap_or_else(|e| panic!("目录登记了 {}，发布根上没有：{e}", f.path));
            use sha2::{Digest, Sha256};
            assert_eq!(
                Some(crate::runtime::catalog::hex(&Sha256::digest(&bytes)).as_str()),
                f.expected_sha()
            );
        }

        // **13.8**：manifest 每条 relativePath 的文件存在、sha256 与真实字节一致；
        // 且交付目录里除 manifest/content 外，没有清单之外的文件
        use sha2::{Digest, Sha256};
        let assets = manifest["assets"].as_array().unwrap();
        assert_eq!(assets.len(), 6);
        for a in assets {
            let rel = a["relativePath"].as_str().unwrap();
            // 发布布局的锚点：相对**发布根**（A 类 `assets/…`、B 类 `delivery/mkp/presets/…`）
            assert!(
                rel.starts_with("assets/") || rel.starts_with("delivery/"),
                "交付文件的 relativePath 是发布根相对的：{rel}"
            );
            let p = publish_root.path().join(rel);
            let bytes = std::fs::read(&p).unwrap_or_else(|_| panic!("{} 不在发布根", a["id"]));
            let h = format!("{:x}", Sha256::digest(&bytes));
            assert_eq!(a["sha256"], h, "{} 的哈希与真实字节不符", a["id"]);
            assert_eq!(a["size"], bytes.len() as u64);
        }
        // **发布面 ⊆ 登记面**（第 2 步的核心不变式）：发出去的每一份都能在
        // catalog 里按同一个相对路径找到 —— 找不到就是"发了也没人能取到"
        let catalog_paths: std::collections::BTreeSet<&str> =
            new_catalog.files.iter().map(|f| f.path.as_str()).collect();
        for a in assets {
            let rel = a["relativePath"].as_str().unwrap();
            assert!(
                catalog_paths.contains(rel),
                "交付了 {rel}，但说明书里没有登记它（客户端只认 catalog 的 path）"
            );
        }

        let mut actual: Vec<PathBuf> = Vec::new();
        collect_files(&delivery, &mut actual);
        let mut actual_rel: Vec<String> = actual
            .iter()
            .map(|p| {
                p.strip_prefix(&delivery)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .filter(|rel| {
                rel != MANIFEST_FILE
                    && rel != NEW_CATALOG_FILE
                    && rel != SOURCE_FILE
                    && rel != crate::workbench::app::publish_book::BOOK_FILE
                    && !CONTENT_FILES.contains(&rel.as_str())
            })
            .collect();
        actual_rel.sort();
        /*
         * 只比 **delivery 面**（B 类）：manifest 里的 A 类条目相对发布根是 `assets/…`，
         * 而 delivery 里本来就没有它们 —— 拿整个 manifest 去比会误判。
         */
        let mut listed: Vec<String> = assets
            .iter()
            .map(|a| a["relativePath"].as_str().unwrap().to_owned())
            // B 类的 relativePath 是 `delivery/mkp/presets/…`（发布根相对），
            // 比的是 delivery 面 ⇒ 去掉 `delivery/` 那一段再比
            .filter(|rel| rel.starts_with("delivery/"))
            .map(|rel| rel["delivery/".len()..].to_owned())
            .collect();
        listed.sort();
        assert_eq!(
            actual_rel, listed,
            "交付目录里的文件与 manifest 的 delivery 面条目必须一一对应"
        );
    }

    /// **停用机型：产物留在盘上、但不进发布清单**（2026-11-07 作者口径）。
    ///
    /// 从前这一份会让 `plan_publish` 整笔报错（"产物发出来了，但说明书里没有登记"）——
    /// 定稿清单算不出来，界面就把「更新发布凭据」按灰。这条钉住：算得出来，
    /// 且产物字节一个字节都没动。
    #[test]
    fn a_disabled_machines_product_stays_on_disk_but_out_of_the_manifest() {
        let mut f = Fixture::load();
        f.presets
            .catalog
            .machine_mut("P1S")
            .expect("夹具里有 P1S")
            .enabled = false;
        let c = committed();
        let d = crate::workbench::domain::patch::Draft::default();

        let asset_root = tempfile::tempdir().unwrap();
        for rel in [
            "printers/a1.webp",
            "icons/a1.svg",
            "bbs/A1/process.json",
            "icons/p1s.svg",
        ] {
            crate::fsx::atomic::atomic_write(&asset_root.path().join(rel), b"payload").unwrap();
        }
        f.presets.set_asset_root(asset_root.path());
        let book = Book::new(&f.presets, &c, &d);
        assert!(machine_disabled(&book, "P1S"), "源里的开关要生效");

        let publish_root = tempfile::tempdir().unwrap();
        let delivery = publish_root.path().join("delivery");
        std::fs::create_dir_all(&delivery).unwrap();
        for a in referenced_assets(&book) {
            let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                continue;
            };
            let dst = publish_root.path().join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(asset_root.path().join(&a.path), &dst).unwrap();
        }
        /* 三个产物都照旧生成在盘上（含停用机型的 P1S-lite）—— 停用不删产物 */
        for name in ["A1-standard.toml", "A1-fast.toml", "P1S-lite.toml"] {
            crate::fsx::atomic::atomic_write(
                &delivery.join(MKP_PRESETS_DIR).join(name),
                format!("# preset {name}").as_bytes(),
            )
            .unwrap();
        }
        let before =
            std::fs::read(delivery.join(format!("{MKP_PRESETS_DIR}/P1S-lite.toml"))).unwrap();

        write_content(&delivery, asset_root.path(), &book).unwrap();
        let meta = PublishMeta {
            stamp: "2026-11-07T00:00:00Z".to_owned(),
            channel: "stable".to_owned(),
            version: String::new(),
            identity: Some(PublishIdentity::new_line(
                "support-ease",
                "preset-v0.0.20.0",
            )),
            commit_sha: None,
        };
        let out = publish_into(&delivery, asset_root.path(), &book, &meta)
            .expect("停用机型的产物留在盘上，也不该让发布算不出来");

        assert_eq!(out.presets, 2, "进发布面的只剩两台没停用的");
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(delivery.join(MANIFEST_FILE)).unwrap()).unwrap();
        let listed: Vec<&str> = manifest["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["relativePath"].as_str().unwrap())
            .collect();
        assert!(
            !listed.contains(&"delivery/mkp/presets/P1S-lite.toml"),
            "停用机型不进发布清单：{listed:?}"
        );
        assert!(
            listed.contains(&"delivery/mkp/presets/A1-standard.toml"),
            "没停用的照旧登记"
        );
        assert_eq!(
            std::fs::read(delivery.join(format!("{MKP_PRESETS_DIR}/P1S-lite.toml"))).unwrap(),
            before,
            "产物字节原地不动 —— 停用不是删除"
        );
    }

    /// **真数据上的交付集合**（13.1 的真数据版 + 防空转）：
    /// mkp 产物名 9 个（命名函数逐版算出）、资产 8 条（图标 3 + BBS 5；
    /// 整机图 2026-10-01 剥离台账后不再进交付）—— 集合计数锚点变了就说明清单或套餐变了
    #[test]
    fn the_real_deliverable_set_has_the_expected_shape() {
        let Some(root) = crate::workbench::paths::presets_root() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let real = crate::workbench::presets::Presets::load_from(&root).expect("真 presets");
        let c = Committed {
            catalog: real
                .catalog
                .machines()
                .iter()
                .map(|m| crate::workbench::domain::patch::CatalogMachine {
                    id: m.id.clone(),
                    display: m.display.clone(),
                    icon: m.icon.clone(),
                    default_bundle: m.default_bundle.clone(),
                    has_dimensions: m.has_dimensions,
                    version_ids: m.versions.iter().map(|v| v.id.clone()).collect(),
                })
                .collect(),
            ..Default::default()
        };
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&real, &c, &d);

        let expected = delivery_expected_set(&book);
        // 反空转锚点（2026-10-04 改口径后）：content 3 + manifest 1 + catalog.json 1
        // + source.json 1 + **release.json 1（M6 起软件发布信息也住交付根）**
        // + **publish-tag.json 1（2026-10-28 起发布账本也住交付根）** + mkp 9
        // + **release-preview.json 1（2026-11-05 双通道）**
        // （五台机型全部有套餐）—— **A 类资产不在 delivery 面**
        assert!(
            !expected.is_empty(),
            "交付集合一条都没有 ⇒ 后面的形状检查全是空转"
        );
        assert!(
            expected.contains(crate::runtime::source::RELEASE_FILE),
            "release.json 是交付根的合法住客（M6 软件发布链），不算残留 —— \
             少了它发布闸永远拦着预设发布，「清理残留」还会把客户端更新要用的文件扔进回收站"
        );
        for manifest in SOFTWARE_RELEASE_FILES {
            assert!(
                expected.contains(&format!("{manifest}.sig")),
                "{manifest}.sig 是软件清单的分离签名，与清单同链同批 —— 不算预设残留"
            );
        }
        // **9 份 MKP 产物名单独立锚定**：命名函数逐版算出（wb_generate 将写的名单），
        // 与交付集合必须一致 —— 这是发布集合在真数据下的目标形状
        let mkp_names: std::collections::BTreeSet<String> = real
            .catalog
            .machines()
            .iter()
            .filter(|m| m.has_dimensions)
            .flat_map(|m| {
                m.versions
                    .iter()
                    .map(move |v| preset_file_name(&m.id, &v.id))
            })
            .collect();
        assert!(
            !mkp_names.is_empty(),
            "交付机型的产物名单是空的 ⇒ 命名或机型表有问题"
        );
        // 集合里的 mkp 条目来自**每一版有可产出内容的版本**：名单上的每一份都要在集合里，
        // 不写死具体名字 —— 业务改机型 / 版本 id 时这里跟着走
        for name in &mkp_names {
            assert!(
                expected.contains(&format!("{MKP_PRESETS_DIR}/{name}")),
                "版本 {name} 必须进交付集合"
            );
        }
        assert_eq!(
            expected
                .iter()
                .filter(|p| p.starts_with(&format!("{MKP_PRESETS_DIR}/")))
                .count(),
            mkp_names.len(),
            "集合里的 mkp 条数必须等于名单条数，少一条说明集合在空转"
        );
        assert!(
            !expected.iter().any(|p| p.starts_with("assets/")),
            "★ A 类资产（BBS / 模型 / 图标）不进 delivery 面 —— 原地交付（裁决 C/甲）"
        );

        // 空目录零残留（还没发布过是正常状态，不是错误）
        let delivery = tempfile::tempdir().unwrap();
        assert!(scan_strays(delivery.path(), &expected).is_empty());
    }

    /// **发布布局 = 客户端落点**（第 2 步的核心判据，真数据版）。
    ///
    /// 这条是这一刀要防的那种错：发布侧曾经自己拼一套（`assets/<载荷 path>` +
    /// `presets/mkp/<名字>`），而客户端认的落点是 `mkp/<kind 目录>/…` ——
    /// **URL 拼得上、落点对不上**：上传成功、用户点了下载却 404，
    /// 而且两边各自"看着都对"。所以判据不做字符串锚点，直接对真字节。
    ///
    /// ★ 2026-10-04 裁决 C/甲之后，**"写盘面"这一半改了意思**：
    /// A 类资产**原地交付**（`presets/assets/…` 就是它唯一的实体），`write_content`
    /// 只体检不复制 —— 于是 delivery 里除三份目录 JSON 外**零交付文件**，而"登记面"
    /// 的每一条都在 `发布根 + catalog.path` 处取得到真字节。两半都钉住：
    ///
    /// - delivery 里不该出现任何 A 类副本（复制 = 同一份字节两个真相）；
    /// - 目录登记的每一条，在发布根下真有那份文件、SHA / 大小与登记一致。
    #[test]
    fn the_published_layout_lands_where_the_catalog_says() {
        let Some(root) = crate::workbench::paths::presets_root() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let asset_root = crate::workbench::paths::assets_root().expect("资产载荷根");
        let mut real = crate::workbench::presets::Presets::load_from(&root).expect("真 presets");
        // 两端同一份载荷源：客户端从入库产物的 catalog 里拿的是同一批字节
        real.set_asset_root(&asset_root);

        let c = Committed {
            catalog: real
                .catalog
                .machines()
                .iter()
                .map(|m| crate::workbench::domain::patch::CatalogMachine {
                    id: m.id.clone(),
                    display: m.display.clone(),
                    icon: m.icon.clone(),
                    default_bundle: m.default_bundle.clone(),
                    has_dimensions: m.has_dimensions,
                    version_ids: m.versions.iter().map(|v| v.id.clone()).collect(),
                })
                .collect(),
            ..Default::default()
        };
        let d = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&real, &c, &d);

        let delivery = tempfile::tempdir().unwrap();
        write_content(delivery.path(), &asset_root, &book).expect("资产落盘");

        // 与发布侧同一次构建（产物目录给的是交付根里那一格；这里没跑 wb_generate，
        // 宽松构建会跳过没有产物的版本 —— 资产的登记面不受影响）
        let catalog = crate::runtime::catalog::Catalog::build_from_presets_lenient(
            &real,
            &delivery.path().join(MKP_PRESETS_DIR),
        );

        // 交付根里到底写了些什么（三份目录 JSON 不算交付文件）
        let mut on_disk: Vec<PathBuf> = Vec::new();
        collect_files(delivery.path(), &mut on_disk);
        let mut written: Vec<String> = on_disk
            .iter()
            .map(|p| {
                p.strip_prefix(delivery.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .filter(|rel| !CONTENT_FILES.contains(&rel.as_str()))
            .collect();
        written.sort();

        // ★ **A 类一个字节都不进 delivery**：它原地住在发布根的 `assets/` 下
        // （这里是 `write_content` 之后 —— 它只体检、不复制）
        assert!(
            written.is_empty(),
            "A 类资产原地交付，delivery 里一条副本都不该有：{written:?}"
        );

        /*
         * **发布根** = 资产载荷根的上一级（`presets/assets` 往上一级就是 `presets/`）。
         * A 类原地交付，所以 `发布根 + catalog.path` 正好是载荷根里那份真文件 ——
         * 与客户端 `baseUrl + path` 取的是同一处。
         */
        let publish_root = asset_root
            .parent()
            .expect("资产载荷根必有父目录（发布根 presets/）");
        assert!(
            publish_root.join("assets").is_dir(),
            "发布根下就该有 assets/ 那一层：{}",
            publish_root.display()
        );

        // **本条判据的核心**：目录登记的每一条，在发布根下都取得到，
        // 而且 SHA / 大小与真字节一致 —— 客户端就是按那个路径拼 URL 去取的
        assert!(
            !catalog.files.is_empty(),
            "反空转：目录一条文件都没登记 ⇒ 下面逐条取真字节的检查全是空转"
        );
        for f in &catalog.files {
            let bytes = std::fs::read(publish_root.join(&f.path))
                .unwrap_or_else(|e| panic!("目录登记了 {}，发布根上取不到：{e}", f.path));
            assert_eq!(
                Some(bytes.len() as u64),
                f.expected_size(),
                "{} 的大小",
                f.path
            );
            assert_eq!(
                Some(sha256_of(&bytes).as_str()),
                f.expected_sha(),
                "{} 的 SHA",
                f.path
            );
        }
    }

    /* ---------- 第十七刀：Bootstrap（规范化 / 生成 / 两端形状） ---------- */

    /// **仓库地址** → 默认 `main/preset-data/production/delivery/source.json` 的 raw ——
    /// 用户只表达"我有一个仓库"，ref 与交付路径由系统补（Bootstrap 是内部机制）。
    /// `.git` 只是克隆地址的一种写法，不是产品语义，去掉即可。
    #[test]
    fn repo_urls_get_the_default_delivery_entry() {
        let want = "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/main/preset-data/production/delivery/source.json";
        for input in [
            "https://github.com/MuCoreBenC/MKPSupportEase",
            "https://github.com/MuCoreBenC/MKPSupportEase/",
            "https://github.com/MuCoreBenC/MKPSupportEase.git",
            "  https://github.com/MuCoreBenC/MKPSupportEase.git/  ",
        ] {
            assert_eq!(
                normalize_bootstrap_url(input).unwrap_or_else(|e| panic!("{input} 该被接受：{e}")),
                want,
                "输入：{input}"
            );
        }
    }

    /// **blob 页**按人显式指的转 raw（尊重他的选择，不强行拉回默认路径）；
    /// **raw / 自建源**原样（只收拾空白与尾斜杠）。
    #[test]
    fn blob_urls_turn_into_raw_urls() {
        assert_eq!(
            normalize_bootstrap_url(
                "https://github.com/MuCoreBenC/MKPSupportEase/blob/main/preset-data/production/delivery/source.json"
            )
            .expect("blob 页该转成 raw"),
            "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/main/preset-data/production/delivery/source.json"
        );
        /* 人指了别的路径也照办 —— 不因为"默认是 A"就把显式的 B 改掉 */
        assert_eq!(
            normalize_bootstrap_url("https://github.com/o/r/blob/dev/x/y/source.json")
                .expect("blob 页该转成 raw"),
            "https://raw.githubusercontent.com/o/r/dev/x/y/source.json"
        );
        assert_eq!(
            normalize_bootstrap_url(
                "  https://raw.githubusercontent.com/o/r/main/x/source.json/  "
            )
            .expect("raw 原样（只收拾空白与尾斜杠）"),
            "https://raw.githubusercontent.com/o/r/main/x/source.json"
        );
        assert_eq!(
            normalize_bootstrap_url("http://127.0.0.1:8000/source.json").expect("自建源合法"),
            "http://127.0.0.1:8000/source.json"
        );
    }

    /// **Gitee 是同一座桥**：仓库地址 / `.git` 补默认入口、blob 转 raw、
    /// **raw 与网页同域所以"已经是 raw"要认出来原样吐回**、目录页拒。
    /// 最后一例是入库配置里的真值（`workbench/data-spaces.json` 的 gitee 身份）——
    /// 保存时走一遍规范化必须原样通过，不能被改写。
    #[test]
    fn gitee_urls_follow_the_same_bridge() {
        let want =
            "https://gitee.com/MuCoreBenC/MKPSupportEase/raw/main/preset-data/production/delivery/source.json";
        for input in [
            "https://gitee.com/MuCoreBenC/MKPSupportEase",
            "https://gitee.com/MuCoreBenC/MKPSupportEase/",
            "https://gitee.com/MuCoreBenC/MKPSupportEase.git",
        ] {
            assert_eq!(
                normalize_bootstrap_url(input).unwrap_or_else(|e| panic!("{input} 该被接受：{e}")),
                want,
                "输入：{input}"
            );
        }
        assert_eq!(
            normalize_bootstrap_url(
                "https://gitee.com/MuCoreBenC/MKPSupportEase/blob/dev/x/y/source.json"
            )
            .expect("blob 页该转成 raw"),
            "https://gitee.com/MuCoreBenC/MKPSupportEase/raw/dev/x/y/source.json"
        );
        assert_eq!(
            normalize_bootstrap_url(want).expect("已是 raw 直链，原样"),
            want
        );
        let e = normalize_bootstrap_url("https://gitee.com/o/r/tree/main/presets").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument, "目录页拒");
        let e = normalize_bootstrap_url("https://gitee.com/o").unwrap_err();
        assert_eq!(
            e.code,
            crate::error::ErrorCode::InvalidArgument,
            "单段不是仓库地址"
        );
    }

    /// **目录页 / 非 http(s) / 空** —— 拒（"那不是文件"这件事要说得出）。
    /// `tree/…` 与仓库地址的区别是：前者说不清"要哪个发布入口"，后者有默认入口。
    #[test]
    fn directory_pages_and_non_http_are_refused() {
        for bad in [
            "https://github.com/MuCoreBenC/MKPSupportEase/tree/main/presets",
            "https://github.com/MuCoreBenC/MKPSupportEase/tree/main",
            "https://github.com/MuCoreBenC",
            "https://github.com/MuCoreBenC/MKPSupportEase/blob/main",
            "file:///Users/me/source.json",
            "/Users/me/source.json",
            "   ",
        ] {
            let e = normalize_bootstrap_url(bad).unwrap_err();
            assert_eq!(
                e.code,
                crate::error::ErrorCode::InvalidArgument,
                "拒绝：{bad}"
            );
        }
    }

    /// 生成的 Manifest 是**全相对引用**的寻址规则声明；**交付面禁止绝对 URL**
    /// （双镜像中立，CI 也有负向断言守着）。而且**客户端解析器认得发布侧写的
    /// 这一份**（两端同一形状，一边写一边读，钉住）。
    #[test]
    fn bootstrap_json_is_minimal_and_readable_by_the_client_parser() {
        let v = bootstrap_json();
        assert_eq!(v["sourceSchema"], crate::runtime::resolver::MANIFEST_SCHEMA);
        assert_eq!(v["catalog"], NEW_CATALOG_FILE);
        assert_eq!(v["catalog"], crate::runtime::source::CATALOG_FILE);
        assert_eq!(v["release"], crate::runtime::source::RELEASE_FILE);
        assert_eq!(
            v["releasePreview"],
            crate::runtime::source::RELEASE_PREVIEW_FILE,
            "双通道：预览清单也在寻址声明里（相对引用，不写绝对 URL）"
        );
        assert_eq!(
            v["releaseWindows"],
            crate::runtime::source::RELEASE_WINDOWS_FILE,
            "每平台一份清单：Windows 正式版有自己的声明格"
        );
        assert_eq!(
            v["releaseWindowsPreview"],
            crate::runtime::source::RELEASE_WINDOWS_PREVIEW_FILE
        );
        assert_eq!(v["filesRoot"], "..");
        let text = v.to_string();
        assert!(
            !text.contains("http://") && !text.contains("https://"),
            "交付面禁止绝对 URL（双镜像中立）：{text}"
        );

        let parsed = crate::runtime::source::parse_manifest_at(
            "https://host/x/source.json",
            text.as_bytes(),
        )
        .expect("客户端解析器认得发布侧写的这一份");
        assert_eq!(
            parsed.catalog_url().expect("该推得出"),
            "https://host/x/catalog.json"
        );
        assert_eq!(
            parsed.release_url().expect("声明了就该给"),
            "https://host/x/release.json"
        );
    }
    /// ★ **两本账的差集语义**（`PUBLISH-ARCHITECTURE.md` §4.5；2026-10-05 作者要求把
    /// "为什么"从注释升格为判据）：
    ///
    /// - `catalog.files[]` = 「所有客户端可见资源」的登记面；
    /// - `manifest.assets` = 「本版本完整性 / 下载管理范围」= **引用可达交付子集**；
    /// - 不变式：`manifest ⊆ catalog`，且 **manifest 恰好等于** 交付集合
    ///   （B 类产物全部 + 有落点的可达资产）—— 多一条少一条都红；
    /// - 差集（catalog − manifest）只许由"登记了但当前无引用"的资产构成 ——
    ///   今天是 0.2mm BBS 4 份 + 模型 3 份，**不是漏生成**。
    #[test]
    fn the_manifest_covers_exactly_the_referenced_deliverable_set() {
        let repo = crate::workbench::paths::repo_root();
        let presets_root = repo.join("presets");
        let mut presets =
            crate::presetdata::Presets::load_from(&presets_root).expect("真源读得出来");
        presets.set_asset_root(&repo.join(crate::runtime::catalog::REPO_ASSET_ROOT));
        let c = Committed::default();
        let d = crate::workbench::domain::patch::Draft::default();
        let _book = Book::new(&presets, &c, &d);

        let delivery_root = crate::workbench::paths::delivery_root_at(&presets_root);
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(delivery_root.join(MANIFEST_FILE)).expect("入库的 manifest.json 在"),
        )
        .expect("manifest 该解析得动");
        let catalog: crate::runtime::catalog::Catalog = serde_json::from_slice(
            &std::fs::read(delivery_root.join(NEW_CATALOG_FILE)).expect("入库的 catalog.json 在"),
        )
        .expect("catalog 该解析得动");

        let manifest_entries = manifest["assets"]
            .as_array()
            .expect("manifest.assets 是数组");
        let manifest_paths: std::collections::BTreeSet<String> = manifest_entries
            .iter()
            .map(|a| a["relativePath"].as_str().expect("relativePath").to_owned())
            .collect();
        let catalog_paths: std::collections::BTreeSet<String> =
            catalog.files.iter().map(|f| f.path.clone()).collect();

        /* 单一生成器的规则：manifest 与 catalog 必须逐条对应，SHA / size 也必须同源。 */
        assert_eq!(
            manifest_paths, catalog_paths,
            "manifest 与 catalog 必须逐条对应（少了=漏发，多了=登记了不存在的资源）"
        );
        for f in &catalog.files {
            let m = manifest_entries
                .iter()
                .find(|a| a["relativePath"].as_str() == Some(f.path.as_str()))
                .unwrap_or_else(|| panic!("manifest 缺 {}", f.path));
            assert_eq!(
                m["sha256"].as_str(),
                f.sha256.as_deref(),
                "{} SHA 对齐",
                f.path
            );
            assert_eq!(m["size"].as_u64(), f.size, "{} size 对齐", f.path);
        }
    }

    /// **交付面 catalog 与重建一致**（`RESOURCE-ADDRESSING-ROADMAP.md` §6.2；
    /// CLI 出口 单一生成器 的交付重算与工作台 `write_catalog_json` 同一条构建内核 ——
    /// 这条判据盯"入库的那份没有未经审阅的变化"，与 `embedded_matches_rebuild` 同思路）。
    ///
    /// ★ `publishedAt` **不参与这条比对**（2026-10-06）：它是**事件事实**（这一次发布的
    /// 时刻，发布侧盖的），**不来自源** —— 重建永远算不出它，那不是"不一致"。所以判据把
    /// 入库那份的戳**补回重建结果上**再逐字节比：除了这一格，一个字节都不许差。
    ///
    /// 与随包那份正好相反：`catalog.generated.json` **刻意不带戳**（它要逐字节可复现，
    /// 见 `embedded_matches_rebuild`）。两种目录的差别就是"有没有发生过发布事件"。
    #[test]
    fn delivery_catalog_matches_rebuild() {
        let repo = crate::workbench::paths::repo_root();
        let presets_root = repo.join("presets");
        let mut presets =
            crate::presetdata::Presets::load_from(&presets_root).expect("真源读得出来");
        presets.set_asset_root(&repo.join(crate::runtime::catalog::REPO_ASSET_ROOT));

        let mut rebuilt = crate::runtime::catalog::Catalog::build_from_presets_lenient(
            &presets,
            &repo.join("preset-data/production/delivery/mkp/presets"),
        );
        let rules = crate::runtime::structure::RuleTable::load(&presets_root).expect("规则表在");
        rebuilt.apply_min_client(&rules);

        let committed =
            std::fs::read_to_string(repo.join("preset-data/production/delivery/catalog.json"))
                .expect("入库的交付面 catalog 在（2026-10-05 起入库）");
        /*
         * 戳与**发布身份**都从入库那份里取、补到重建结果上：它们是发布事件的痕迹，
         * 不来自源（2026-10-28 加了 `catalogId` / 正式 Tag 之后同一条道理 ——
         * 重建永远算不出"第几号"，那不算不一致）。
         *
         * ★ 这两格与 `published_at` 一起**不进 `revision_of`**：所以就算这里补错了，
         *   下面的逐字节比会立刻红；而真正的一致性（账本与目录同代）由
         *   `publish_book::inspect` + 发布身份闸管，不靠这条判据。
         */
        let on_disk = crate::runtime::catalog::Catalog::parse(committed.as_bytes())
            .expect("入库的交付面 catalog 读得出来");
        rebuilt.source_channel = Some("official".to_owned());
        /* 交付面还要走同一道旧端兼容投影，否则测的是"未投影的重建"，与入库产物必差。 */
        rebuilt.project_for_delivery();
        /* 只比较**源可推导**的语义内容：事件时间、发布身份、git 快照、生成时刻不进一致性判据
        （这些字段变化不是数据错误，不应冻结动态数据）。 */
        fn semantic(mut c: crate::runtime::catalog::Catalog) -> serde_json::Value {
            c.revision.clear();
            c.published_at = None;
            c.catalog_id = None;
            c.publish_serial = None;
            c.development_revision = None;
            c.asset_releases.clear();
            c.asset_source_snapshots.clear();
            c.source_updated_at = None;
            c.source_updated_commit = None;
            c.generated_at_by_file.clear();
            serde_json::to_value(c).expect("序列化")
        }
        assert_eq!(
            on_disk.source_channel.as_deref(),
            Some("official"),
            "正式交付面必须由生成规则写出 sourceChannel=official"
        );
        assert_eq!(
            semantic(on_disk),
            semantic(rebuilt),
            "交付面 catalog 的源推导内容与重建不一致 —— 重跑单一生成器，不要手改 catalog"
        );
    }

    /* ---------- 候选集 / 受管范围 / 生成事务专项（2026-11-06） ---------- */

    /// 一套能跑完整生成事务的夹具：源、资产、交付根、回收站都在临时目录里。
    struct CandidateEnv {
        dir: tempfile::TempDir,
        presets: crate::workbench::presets::Presets,
        committed: Committed,
        draft: crate::workbench::domain::patch::Draft,
        delivery: PathBuf,
        asset_root: PathBuf,
        trash: PathBuf,
    }

    impl CandidateEnv {
        fn new() -> Self {
            let (dir, mut presets) = Fixture::load().into_parts();
            let asset_root = dir.path().join("assets");
            for rel in [
                "printers/a1.webp",
                "icons/a1.svg",
                "bbs/A1/process.json",
                "icons/p1s.svg",
            ] {
                let p = asset_root.join(rel);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                crate::fsx::atomic::atomic_write(&p, b"payload").unwrap();
            }
            presets.set_asset_root(&asset_root);
            let delivery = dir.path().join("delivery");
            std::fs::create_dir_all(&delivery).unwrap();
            let trash = dir.path().join(".trash");
            Self {
                dir,
                presets,
                committed: committed(),
                draft: crate::workbench::domain::patch::Draft::default(),
                delivery,
                asset_root,
                trash,
            }
        }

        fn book(&self) -> Book<'_> {
            Book::new(&self.presets, &self.committed, &self.draft)
        }

        /// 把源里的机型开关改掉，等价于作者关掉 P2S 启用那一笔。
        fn disable_machine(&mut self, id: &str) {
            let path = self
                .dir
                .path()
                .join("presets")
                .join(format!("machines/{id}.toml"));
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(!text.contains("enabled = false"), "夹具本来是启用的");
            let patched = text.replacen("\n[dimensions]", "\nenabled = false\n\n[dimensions]", 1);
            crate::fsx::atomic::atomic_write(&path, patched.as_bytes()).unwrap();
            self.presets =
                crate::workbench::presets::Presets::load_from(&self.dir.path().join("presets"))
                    .expect("改过的源还读得出来");
            self.presets.set_asset_root(&self.asset_root);
        }
    }

    /// **判据 1**：相同源连算两次，每份候选的相对路径与字节必须完全一致。
    #[test]
    fn candidate_set_is_byte_stable_across_two_runs() {
        let env = CandidateEnv::new();
        let book = env.book();
        let first = candidate_once(&env.delivery, &book).expect("第一次算得出");
        let second = candidate_once(&env.delivery, &book).expect("第二次算得出");
        assert_eq!(first.len(), second.len(), "两次的份数必须相同");
        for (a, b) in first.iter().zip(&second) {
            assert_eq!(a.rel, b.rel, "第 {} 份换了路径", a.rel);
            assert_eq!(a.want, b.want, "{} 两次的字节不同", a.rel);
        }
        assert!(
            candidate_set(&env.delivery, &book).is_ok(),
            "确定性硬闸放行"
        );
    }

    /// 生成候选与发布定稿必须算出同一个 revision：投影前后各算一次会让
    /// 工作台永远报 `catalog.json` 待更新（revision 差一位，其它字节全一样）。
    #[test]
    fn candidate_catalog_revision_matches_publish_finalization() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "baseline",
            None,
            false,
        )
        .expect("首次生成");

        let on_disk = crate::runtime::Catalog::parse(
            &std::fs::read(env.delivery.join(NEW_CATALOG_FILE)).unwrap(),
        )
        .unwrap();
        let meta = PublishMeta {
            stamp: "2026-12-19T00:00:00Z".to_owned(),
            channel: "stable".to_owned(),
            version: String::new(),
            identity: Some(PublishIdentity::new_line(
                "support-ease",
                "preset-v0.0.20.0",
            )),
            commit_sha: Some("c".to_owned()),
        };
        let plan = plan_publish(&env.delivery, &env.asset_root, &env.book(), &meta)
            .expect("发布定稿算得出");
        assert_eq!(
            plan.catalog.revision, on_disk.revision,
            "生成候选与发布定稿必须同一指纹，否则工作台会一直显示 catalog.json 待更新"
        );
    }

    /// 盘上那份带着渲染器已经不写的 `# generated_at:`：内容一样也判**待更新**，
    /// 生成一次清掉之后才回到「一致」。
    ///
    /// 反空转：不清的话 `catalog.json` 是按候选字节登记大小 / 哈希的，
    /// 与盘上那份永久差这一行 —— 检查卡报「清单和文件对不上」，
    /// 而生成报「没有哪一份会变」，两边永远僵住。
    #[test]
    fn a_legacy_generated_at_line_is_rewritten_instead_of_ignored() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "baseline",
            None,
            false,
        )
        .expect("首次生成");

        let a1 = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        let path = env.delivery.join(&a1);
        let body = std::fs::read_to_string(&path).expect("产物该在");
        assert!(
            !body.contains(crate::workbench::GENERATED_AT_PREFIX),
            "候选字节本身不带写盘记录"
        );
        // 复刻 11-05 那批产物的形态：写盘记录插在头注释块末尾
        let legacy = body.replacen(
            '\n',
            &format!(
                "\n{} 2026-11-05T04:17:00+08:00\n",
                crate::workbench::GENERATED_AT_PREFIX
            ),
            2,
        );
        crate::fsx::atomic::atomic_write(&path, legacy.as_bytes()).expect("造一份历史产物");

        let (candidates, diffs) = delivery_diffs(&env.delivery, &env.book()).expect("比较得出");
        let d = diffs
            .iter()
            .find(|d| d.rel == a1)
            .expect("候选里该有这一份");
        assert_eq!(
            d.kind,
            DiffKind::Modified,
            "带旧写盘记录 ⇒ 要重写，不能判「一致」"
        );

        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "cleanup",
            None,
            false,
        )
        .expect("生成一次把它清掉");

        let want = candidates.iter().find(|c| c.rel == a1).expect("候选");
        assert_eq!(
            std::fs::read(&path).expect("重写后该在"),
            want.want,
            "重写后必须逐字节等于候选（旧行 gone）"
        );
        let (_, after) = delivery_diffs(&env.delivery, &env.book()).expect("二轮比较");
        assert_eq!(
            after.iter().find(|d| d.rel == a1).expect("候选").kind,
            DiffKind::Same,
            "清掉之后才允许判一致"
        );
    }

    /// **判据 2**：关掉一台机型的启用后，所有受影响产物（目录数据、目录清单、
    /// 相关 TOML）都识别变化，且不会出现"只更新一部分却显示成功"。
    #[test]
    fn disabling_a_machine_marks_every_affected_product() {
        let mut env = CandidateEnv::new();
        // 先按原源生成一次，落盘成"全一致"的基线
        let first = generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "baseline",
            None,
            false,
        )
        .expect("首次生成");
        assert!(!first.written.is_empty());
        {
            let (_, diffs) = delivery_diffs(&env.delivery, &env.book()).expect("首轮比较");
            let changed: Vec<&str> = diffs
                .iter()
                .filter(|d| d.kind != DiffKind::Same && d.kind != DiffKind::Frozen)
                .map(|d| d.rel.as_str())
                .collect();
            assert!(changed.is_empty(), "生成完就全一致：{changed:?}");
        }

        // 关掉 P1S 启用（等价于作者那笔 `enabled = false`），并改一格配方值 ——
        // 前者影响目录清单，后者影响预设 TOML 与它登记进 catalog 的哈希。
        env.disable_machine("P1S");
        env.draft.values.insert(
            "v:A1/STANDARD:toolhead.offset.x".to_owned(),
            Some(serde_json::json!(-9.5)),
        );
        let (candidates, diffs) =
            delivery_diffs(&env.delivery, &env.book()).expect("源变了还比得出");
        let kind_of = |rel: &str| {
            diffs
                .iter()
                .find(|d| d.rel == rel)
                .unwrap_or_else(|| panic!("候选集里没有 {rel}"))
                .kind
        };
        // 目录清单（catalog.json）按当前源重算，必然与盘上那份不同
        assert_eq!(
            kind_of(NEW_CATALOG_FILE),
            DiffKind::Modified,
            "目录清单要变"
        );
        // 配方改了 ⇒ 那一份预设 TOML 要待更新
        let a1 = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        assert_eq!(kind_of(&a1), DiffKind::Modified, "改过的预设要待更新");
        /* **如实的完整口径**：逐份核一遍 —— 凡是候选字节与盘上不同的，
         * 必须被标成待更新；字节相同的，不许虚报成待更新。
         * 不硬编码"哪一份该变"：源改动影响哪些产物由渲染器说了算。 */
        for c in &candidates {
            let on_disk = std::fs::read(env.delivery.join(&c.rel)).ok();
            let really_changed = on_disk.as_deref() != Some(c.want.as_slice());
            let marked = matches!(kind_of(&c.rel), DiffKind::Modified | DiffKind::Added);
            assert_eq!(
                marked,
                really_changed,
                "{} 的状态必须与逐字节比较一致（盘上 {} B / 候选 {} B）",
                c.rel,
                on_disk.as_ref().map_or(0, Vec::len),
                c.want.len()
            );
        }

        // 整批事务写完后，**全部**候选都回读验证通过、没有残留的待更新项
        let outcome = generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "after-disable",
            None,
            false,
        )
        .expect("源变了也能整批生成");
        assert!(outcome.written.contains(&NEW_CATALOG_FILE.to_owned()));
        assert!(outcome.written.contains(&a1));
        assert!(outcome.verified >= outcome.written.len() + outcome.removed.len());
        for c in &candidates {
            if c.writable {
                assert_eq!(
                    std::fs::read(env.delivery.join(&c.rel)).unwrap(),
                    c.want,
                    "{} 写盘字节必须与候选逐字节一致（不剥任何字段）",
                    c.rel
                );
            }
        }
        for rel in &outcome.removed {
            assert!(!env.delivery.join(rel).exists(), "{rel} 删除后要不在盘上");
        }
        let (_, after) = delivery_diffs(&env.delivery, &env.book()).expect("二轮比较");
        let left: Vec<&str> = after
            .iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    DiffKind::Added | DiffKind::Modified | DiffKind::Removed
                )
            })
            .map(|d| d.rel.as_str())
            .collect();
        assert!(left.is_empty(), "不允许部分成功：{left:?}");
    }

    /// **判据 3**：删除只在生成器独占管理清单内生效。范围外文件与发布定稿文件
    /// 原样留在盘上，受管清单内的孤儿才进回收站，而且不是真删。
    #[test]
    fn deletion_never_touches_files_outside_the_managed_scope() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "seed",
            None,
            false,
        )
        .expect("先落一份全一致");
        // 范围外的用户文件
        crate::fsx::atomic::atomic_write(&env.delivery.join("notes.txt"), b"mine").unwrap();
        crate::fsx::atomic::atomic_write(&env.delivery.join("assets/keep.bin"), b"keep").unwrap();
        // 发布 / 版本交付独占
        crate::fsx::atomic::atomic_write(&env.delivery.join(MANIFEST_FILE), b"publish-owned")
            .unwrap();
        crate::fsx::atomic::atomic_write(
            &env.delivery.join(crate::runtime::source::RELEASE_FILE),
            b"release-owned",
        )
        .unwrap();
        // 受管清单内、当前源不再产出的孤儿
        let orphan = format!("{MKP_PRESETS_DIR}/GONE-standard.toml");
        crate::fsx::atomic::atomic_write(&env.delivery.join(&orphan), b"orphan").unwrap();

        let (_, diffs) = delivery_diffs(&env.delivery, &env.book()).expect("比较得出");
        let kind_of = |rel: &str| diffs.iter().find(|d| d.rel == rel).map(|d| d.kind);
        assert_eq!(kind_of("notes.txt"), Some(DiffKind::Unmanaged));
        assert_eq!(kind_of("assets/keep.bin"), Some(DiffKind::Unmanaged));
        assert_eq!(kind_of(MANIFEST_FILE), Some(DiffKind::Frozen));
        assert_eq!(
            kind_of(crate::runtime::source::RELEASE_FILE),
            Some(DiffKind::Frozen)
        );
        assert_eq!(kind_of(&orphan), Some(DiffKind::Removed));

        let outcome = generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "prune",
            None,
            false,
        )
        .expect("事务成功");
        assert_eq!(outcome.removed, vec![orphan.clone()], "只删这一个");
        assert_eq!(
            std::fs::read(env.delivery.join("notes.txt")).unwrap(),
            b"mine"
        );
        assert_eq!(
            std::fs::read(env.delivery.join("assets/keep.bin")).unwrap(),
            b"keep"
        );
        assert_eq!(
            std::fs::read(env.delivery.join(MANIFEST_FILE)).unwrap(),
            b"publish-owned"
        );
        assert_eq!(
            std::fs::read(env.delivery.join(crate::runtime::source::RELEASE_FILE)).unwrap(),
            b"release-owned"
        );
        assert!(!env.delivery.join(&orphan).exists(), "受管孤儿已移走");
        assert_eq!(
            std::fs::read(env.trash.join(format!("delivery/prune/{orphan}"))).unwrap(),
            b"orphan",
            "进的是回收站，不是真删"
        );
    }

    /// **判据 4**：写盘失败必须整体回滚；回滚不了也明确失败，绝不伪装成功。
    #[test]
    fn a_failed_write_rolls_back_every_file_and_loudly_fails() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "seed",
            None,
            false,
        )
        .expect("先落一份全一致");
        // 改两份产物，让这一轮至少有两处要写；事务开始前的现场就是 hand-edited
        let toml_rel = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        let json_rel = CONTENT_FILES[0].to_owned();
        crate::fsx::atomic::atomic_write(env.delivery.join(&toml_rel).as_path(), b"hand-edited")
            .unwrap();
        crate::fsx::atomic::atomic_write(env.delivery.join(&json_rel).as_path(), b"hand-edited")
            .unwrap();
        // 放一个受管孤儿：本轮还要删一份
        let orphan = format!("{MKP_PRESETS_DIR}/GONE-standard.toml");
        crate::fsx::atomic::atomic_write(&env.delivery.join(&orphan), b"orphan").unwrap();
        // 回收站根是个文件 ⇒ 建回收目录失败。这一步在**所有写入之后**才发生，
        // 正好让「写了几份才失败」的路径走到回滚，而不是在比较阶段就中止。
        let broken_trash = env.dir.path().join("broken-trash");
        crate::fsx::atomic::atomic_write(&broken_trash, b"not a dir").unwrap();

        let err = generate_transaction(
            &env.delivery,
            &broken_trash,
            &env.asset_root,
            &env.book(),
            "failing",
            None,
            false,
        )
        .expect_err("写不进去必须明确失败");
        assert!(
            !err.message.is_empty(),
            "失败要说清是哪一步，不返回空成功：{err:?}"
        );
        // 回滚后，前面两份仍是事务开始前的原字节，孤儿也还在
        assert_eq!(
            std::fs::read(env.delivery.join(&toml_rel)).unwrap(),
            b"hand-edited",
            "写过的 TOML 要还原到事务前"
        );
        assert_eq!(
            std::fs::read(env.delivery.join(&json_rel)).unwrap(),
            b"hand-edited",
            "写过的目录 JSON 要还原到事务前"
        );
        assert_eq!(
            std::fs::read(env.delivery.join(&orphan)).unwrap(),
            b"orphan",
            "没删成的文件要留在盘上"
        );
    }

    /// **判据 5**：旧格式里的 `# generated_at:` 只做比较兼容 —— 历史文件按「内容没变」
    /// 处理（不因为时间戳不同就报内容改了），但**仍要重写一次**把这一行清掉；
    /// 新写出的内容不含这个非确定性字段，回读验证用未剥离字节。
    ///
    /// 「重写」不是形式主义：`catalog.json` 的 size / sha 按候选字节登记，
    /// 留着那一行就永久对不上（见 `a_legacy_generated_at_line_is_rewritten_instead_of_ignored`）。
    #[test]
    fn legacy_timestamp_is_comparison_only_and_new_bytes_are_deterministic() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "seed",
            None,
            false,
        )
        .expect("先落一份全一致");
        let rel = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        let want = std::fs::read(env.delivery.join(&rel)).unwrap();
        // 模拟历史格式：正文前插一行写盘时刻
        let legacy = format!(
            "# generated_at: 2020-01-01T00:00:00+00:00\n{}",
            String::from_utf8(want.clone()).unwrap()
        );
        crate::fsx::atomic::atomic_write(&env.delivery.join(&rel), legacy.as_bytes()).unwrap();
        let (_, diffs) = delivery_diffs(&env.delivery, &env.book()).expect("比较得出");
        // 内容没变，但盘上那份形状过期 ⇒ 判待更新（清理一次），而不是判「一致」留着它
        assert_eq!(
            diffs.iter().find(|d| d.rel == rel).map(|d| d.kind),
            Some(DiffKind::Modified),
            "旧格式时间戳不制造「内容变了」，但那一行要清掉 ⇒ 判待更新"
        );
        // 强制重生成后，写出的是确定性正文，回读验证用未剥离字节
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "normalize",
            None,
            true,
        )
        .expect("整批重生成");
        let got = std::fs::read(env.delivery.join(&rel)).unwrap();
        assert_eq!(got, want, "写盘字节与候选逐字节一致");
        assert!(
            !String::from_utf8(got).unwrap().contains("# generated_at:"),
            "新生成内容不写写盘时刻"
        );
    }

    /// **判据 6**：发布凭据失效是只读诊断 —— 点名差异，不改 manifest 一个字节。
    #[test]
    fn manifest_diagnosis_is_read_only_and_names_the_difference() {
        let env = CandidateEnv::new();
        generate_transaction(
            &env.delivery,
            &env.trash,
            &env.asset_root,
            &env.book(),
            "seed",
            None,
            false,
        )
        .expect("先落一份全一致");
        let rel = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        let full_rel = format!("delivery/{rel}");
        let bytes = std::fs::read(env.delivery.join(&rel)).unwrap();
        let manifest = serde_json::json!({
            "assets": [{
                "relativePath": full_rel,
                "sha256": sha256_of(&bytes),
                "size": bytes.len(),
            }]
        });
        let text = serde_json::to_string_pretty(&manifest).unwrap();
        crate::fsx::atomic::atomic_write(&env.delivery.join(MANIFEST_FILE), text.as_bytes())
            .unwrap();
        assert!(!manifest_diagnosis(&env.delivery).unwrap().0, "起初有效");

        crate::fsx::atomic::atomic_write(&env.delivery.join(&rel), b"changed").unwrap();
        let (stale, reasons) = manifest_diagnosis(&env.delivery).expect("诊断得出");
        assert!(stale, "最终文件变了，凭据必须失效");
        assert!(
            reasons.iter().any(|r| r.contains(&rel)),
            "要点名是哪一条：{reasons:?}"
        );
        assert_eq!(
            std::fs::read(env.delivery.join(MANIFEST_FILE)).unwrap(),
            text.as_bytes(),
            "诊断一个字节都不写"
        );
        assert!(
            delivery_status(&env.delivery, &env.book())
                .expect("读数")
                .manifest_stale
        );
    }

    /// **判据 7**：无法完成比较时明确失败，不静默兜底成"大概一致"。
    #[test]
    fn a_file_that_cannot_be_compared_is_a_hard_failure() {
        let env = CandidateEnv::new();
        // 候选路径上放一个目录：读不出字节，比较无法完成
        let rel = format!("{MKP_PRESETS_DIR}/{}", preset_file_name("A1", "STANDARD"));
        std::fs::create_dir_all(env.delivery.join(&rel)).unwrap();
        assert!(
            delivery_diffs(&env.delivery, &env.book()).is_err(),
            "比较不了就该报错，不能当成已生成"
        );
        assert!(delivery_status(&env.delivery, &env.book()).is_err());
    }

    #[test]
    fn reconcile_never_invents_unpublished_release_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = crate::runtime::asset_release::make_release(
            crate::runtime::catalog::AssetKind::Mkp,
            "A1/FAST",
            "0.0.6.5",
            "preset-v0.0.6.5",
            "old",
            "sha-a",
            "2026-12-18T00:00:00Z",
            Some("0.0.6".to_owned()),
            None,
        );
        let file = crate::runtime::catalog::CatalogFile {
            kind: crate::runtime::catalog::kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("sha-new".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let catalog = crate::runtime::Catalog {
            catalog_schema: crate::runtime::catalog::CATALOG_SCHEMA,
            revision: "r1".to_owned(),
            published_at: Some("2026-12-18T00:00:00Z".to_owned()),
            files: vec![file],
            asset_releases: vec![old.clone()],
            ..Default::default()
        };
        let before = catalog.to_pretty_json().unwrap();
        crate::fsx::atomic::atomic_write(&root.join("catalog.json"), before.as_bytes()).unwrap();
        /* 新真源语义：catalog 的 assetReleases 必须由 release-index.jsonl 派生。 */
        let lines = crate::workbench::app::release_index::seed_index_lines_from_releases(
            std::slice::from_ref(&old),
        );
        crate::workbench::app::release_index_file::write_lines(root, &lines).unwrap();
        assert_eq!(
            super::reconcile_asset_releases(root).unwrap(),
            0,
            "生成/reconcile 不得新增未发布的正式版本条目"
        );
        let after =
            crate::runtime::Catalog::parse(&std::fs::read(root.join("catalog.json")).unwrap())
                .unwrap();
        assert_eq!(after.asset_releases, vec![old]);
    }
}
