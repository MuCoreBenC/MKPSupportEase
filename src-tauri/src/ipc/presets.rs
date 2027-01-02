//! 正式客户端的预设读命令 —— A41 预设页的真后端。
//!
//! # 数据源是 catalog（第二圈换源后的唯一数据源）
//!
//! 每条命令都从 [`runtime::load_released_catalog_bytes`] 读**释放进内部根的那份**
//! `<appDataDir>/catalog.json`，不是仓库、也不再是铺进数据根的 13 份源 TOML
//! （旧世界 `client/` 已随本次换源退役）。九条命令的 **DTO 一个都没动** ——
//! 变的只是后面喂数的那只手。见 `client::paths` 退役前的 DATA-INVENTORY §3.1 R3/R4/R5。
//!
//! | 命令 | 数据源 |
//! |---|---|
//! | `get_machines` | catalog 机型的完整定义（含尺寸、禁区、品牌显示名） |
//! | `get_version_files` | MKP 那支 = catalog 的文件条目（**带真 size/SHA**）；切片器支 = 套餐 → 资产 |
//! | `get_preset_files` | catalog 资产定义（**只出切片器预设**，见下） |
//! | `get_menu` | 资产定义 + 套餐反查 |
//! | `get_param_meta` | 字段定义（**全部**，含废弃） |
//! | `get_machine_params` | `machineVariants` 的三层取值 |
//! | `get_local_files` | 本轮恒为空集合（见下） |
//! | `get_slicer_copied` | 切片器每个账号目录里**都真有**的那几份（盘就是底账） |
//!
//! `get_local_user_files` 已经**退役**（2026-10-02）：用户自己的文件是**用户线**，
//! 不住 catalog 也不住内部根 —— 它在 `<appDataDir>/user/presets-local/`，
//! 由 [`crate::ipc::local::get_local_preset_files`] / `read_local_preset_text` 那两条读回答。
//! 旧命令恒空、且旧 DTO 里的「用户自己标的适用机型」在新世界里没有来源（没人能标），
//! 留着就是两套口径。
//!
//! # 只出切片器预设，不出机型图
//!
//! catalog 的资产定义里同时登记机型图 / 图标 / 模型，而 A41 那张「云端表」要的是
//! **可下载的预设文件**。把一张 `.webp` 贴成 `mkp_preset` 塞进 MKP 表是错的 ——
//! 所以 [`get_preset_files`] 只出 [`AssetKind::SlicerProfile`]。
//!
//! MKP 产物**不在这张表里**：它是 catalog 文件条目（`kind = mkp_preset`），
//! 由 [`get_version_files`] 提供（预设页的版本节点读的就是它）。
//!
//! # 这几条读为什么是 `async` 的
//!
//! Tauri 把**同步**命令放在主线程上跑、一条一条排队；`async` 的才丢进异步运行时并发跑。
//! 预设页一打开会同时发二十多条读，串行的话总耗时就是各条之和 —— 用户看到的正是
//! "打开先转圈、转完才出来"。这些命令只读缓存里的 catalog，彼此没有共享可变状态。

use postprocess::diag::messages;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;

use crate::error::AppError;
use crate::fsx::paths::internal_root;
use crate::presetdata::registry::{Scope, VariantMode, ZeroSemantics};
use crate::presetdata::resolve::{effective_of, visible_keys_of, Overrides};
use crate::presetdata::{Asset, AssetKind, Dimensions, ShowOp, UiComponent, ValueType};
use crate::runtime;

use super::traced;

/* ---------- 数据源与缓存 ---------- */

/// catalog 的缓存 —— **同一份字节只 parse 一次**。
///
/// # 为什么非有不可
///
/// 预设页一打开会发二十多条读，而每条都要把 catalog（含 74 条字段定义的 definition）
/// 从 JSON 解析一遍、重建索引。二十几条串起来就是好几秒，用户会以为在下载。
/// **这些命令一条网络都不碰**，慢的纯粹是重复解析。
///
/// # 缓存的边界与失效
///
/// 缓存按**字节内容**配对：读盘拿到字节，和缓存里的相等就直接给缓存的解析结果。
/// 目录换新（升级、应用远端更新）后字节变，下一读自动 miss、重新 parse ——
/// **没有失效钩子要调**，构造上就不会出现"换了目录还在用旧定义"。
///
/// 用 Vec 而不是单值是为了测试里能并发拿两个临时根；同一进程里目录只有一个，
/// 这张表事实上最多一条。
static CATALOG_CACHE: Mutex<Vec<(Vec<u8>, Arc<runtime::Catalog>)>> = Mutex::new(Vec::new());

/// 读客户端那一份预设数据：释放进内部根的 catalog。
fn load_presets(app: &AppHandle) -> Result<Arc<runtime::Catalog>, AppError> {
    let root = internal_root(app)?;
    let bytes = runtime::load_released_catalog_bytes(&root)?;
    let mut cache = CATALOG_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, hit)) = cache.iter().find(|(b, _)| *b == bytes) {
        return Ok(Arc::clone(hit));
    }
    let catalog = Arc::new(runtime::Catalog::parse(&bytes)?);
    cache.push((bytes, Arc::clone(&catalog)));
    Ok(catalog)
}

/* ---------- 小工具 ---------- */

/// 写进契约的字符串化口径，与前端 `mockServer/params.ts::toText` 同一条：
/// 空 → `''`，布尔 → `'on'` / `'off'`，数字去掉多余的 `.0`（对齐 JS 的 `String()`）。
fn to_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "on" } else { "off" }.to_owned(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                let f = n.as_f64().unwrap_or_default();
                if f.is_finite() && f.fract() == 0.0 {
                    format!("{}", f as i64)
                } else {
                    format!("{f}")
                }
            }
        }
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// trim 后非空才算有值
fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// 路径的最后一段 —— 界面上显示的文件名
fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}

/// 切片器条目的类型。契约只有三种 `FileKind`，切片器这一档只有 bbs / orca 两个来源。
///
/// **返回 `None` = 这一条不属于切片器档**（今天只有 MKP 预设的台账条目）——
/// 以前这里是 `_ => "bbs_profile"` 兜底，于是 `path` 为空的 MKP 台账条目被贴成
/// `bbs_profile` 混进了切片器表（2026-10-04 修的「presets/ 幽灵行」）。
/// 判定改成显式匹配：认不出就说认不出，不猜。
fn file_kind(a: &Asset) -> Option<&'static str> {
    match a.slicer.as_deref() {
        Some("orca") => Some("orca_profile"),
        Some("bbs") | None => Some("bbs_profile"),
        // MKP 预设与切片器不是一回事：它由 `catalog.files` 的 mkp_preset 条目承载
        Some(_) => None,
    }
}

/// 切片器条目的喷嘴与层高。
///
/// 与 `workbench/app/assets.rs::slicer_axes` 同一条判据（C14 `derive.slicerMetaOf` 的
/// 后端版）：喷嘴是路径里那段 `0.2mm`（去掉 `mm` 后还得是数字，防止把 `mm` 目录误伤），
/// 层高是文件名尾部那串数字（`MKPProcess A1 0.2 0.10.json` → `0.10`）。
fn slicer_axes(path: &str) -> (Option<String>, Option<String>) {
    let numeric = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && s.bytes().any(|b| b.is_ascii_digit())
    };
    let nozzle = path
        .split(['/', '\\'])
        .find_map(|seg| seg.strip_suffix("mm"))
        .filter(|s| numeric(s))
        .map(str::to_owned);
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file
        .rfind('.')
        .filter(|&i| file[i + 1..].eq_ignore_ascii_case("json"))
        .map_or(file, |i| &file[..i]);
    let layer = stem
        .trim_end_matches('.')
        .rsplit_once(' ')
        .map(|(_, tail)| tail.trim())
        .filter(|tail| numeric(tail))
        .map(str::to_owned);
    (nozzle, layer)
}

/// 哪个控件。映射表只此一份，与 `mockServer/params.ts::CONTROL` 同一条
fn control_of(c: UiComponent) -> &'static str {
    match c {
        UiComponent::Number => "number",
        UiComponent::Switch => "switch",
        UiComponent::Segmented => "choice",
        UiComponent::Select => "choice",
        UiComponent::Gcode => "text",
        UiComponent::Text => "text",
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/* ---------- getMachines ---------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionDto {
    pub id: String,
    pub name: String,
    /*
     * **各语言那一册**（2026-10-31）。这里是客户端拿版本名的唯一出口，
     * 少一个字段 = 那种语言永远回落中文 —— 而且**静默**：前端 `multiLang`
     * 拿到 `undefined` 只会当"没译"，不会报错。作者截图里「日文界面仍是中文」
     * 就是这几格漏了（数据、目录、前端选择逻辑全都是好的）。
     *
     * 加一种语言 = 这里 + `MachineVersion` 各加一册，别只加一头。
     * `remark`（备注）**不译**：它是给发布者看的一句话，不是给用户的界面文案。
     */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_tw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_ja: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_tw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_ja: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_tw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_ja: Option<String>,
    /// **模型地址**（http(s) URL）。客户端详情卡描述区显示为蓝色可点链接
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_url: Option<String>,
    /// **描述图片**（资产库 assetId 列表）。空 = 没配图
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub description_images: Vec<String>,
    /// **备注**（客户端预设列表副标题用）。缺 = 没写（界面回落路径）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remark: Option<String>,
    /// 空串 = 这个版本还没配套餐（与契约同一口径）
    pub bundle: String,
    /// **这一版专属的外观图**（资产 id）。空串 = 回落机型图（不是"没图"）
    pub image: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZonePointDto {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForbiddenZoneDto {
    pub points: Vec<ZonePointDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineDto {
    pub id: String,
    pub display: String,
    pub brand: String,
    /// **资产 id**（不是文件名）：机型图。前端去 catalog 的 `assets[]` 里查 `path`
    pub image: String,
    /// 第二个图位（快拆版外观图）。`""` = 没有 —— 前端回落 [`Self::image`]
    pub image_variant: String,
    pub icon: String,
    pub aliases: Vec<String>,
    /// 这台机型能用的打印板 id（去 `getRuntimeCatalog().plates` 里按 id 查）。
    /// 空 = 没有板规格（塔地图那一层不出）。**机型只持引用，不持几何**
    pub plate_ids: Vec<String>,
    /// 默认用哪一块板（塔地图按它选）；`null` = 没指定
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_plate_id: Option<String>,
    pub versions: Vec<VersionDto>,
    /// `null` = 这台机型还没配尺寸。不给空对象也不给 0
    pub dimensions: Option<Dimensions>,
    pub forbidden_zones: Vec<ForbiddenZoneDto>,
}

/// 机型清单。前端预设页的三级树、首页的机型卡片都读它。
///
/// 纯函数（吃 catalog 吐 DTO）：命令层只负责取数据，判据测试直接喂真 catalog。
fn machines_dto(catalog: &runtime::Catalog) -> Vec<MachineDto> {
    catalog
        .machines
        .iter()
        .map(|m| MachineDto {
            id: m.id.clone(),
            display: runtime::Catalog::display_of(m).to_owned(),
            // collect 时已经从 brands 换算成显示名（`拓竹 (Bambu Lab)`），直接用
            brand: m.brand.clone(),
            image: m.image.clone().unwrap_or_default(),
            image_variant: m.image_variant.clone().unwrap_or_default(),
            icon: m.icon.clone().unwrap_or_default(),
            aliases: m.external_aliases.clone(),
            plate_ids: m.plate_ids.clone(),
            default_plate_id: m.default_plate_id.clone(),
            versions: m
                .versions
                .iter()
                .map(|v| VersionDto {
                    id: v.id.clone(),
                    name: v.name.clone(),
                    /* 三册**原样带出去**：空/空白由前端 `multiLang` 回落中文，
                    这里不做"没有就填空串"那种判断 —— 那会把"没译"和"译成空"混在一起 */
                    name_en: v.name_en.clone(),
                    name_tw: v.name_tw.clone(),
                    name_ja: v.name_ja.clone(),
                    tag: v.tag.as_deref().and_then(non_empty),
                    tag_en: v.tag_en.clone(),
                    tag_tw: v.tag_tw.clone(),
                    tag_ja: v.tag_ja.clone(),
                    description: v.description.as_deref().and_then(non_empty),
                    description_en: v.description_en.clone(),
                    description_tw: v.description_tw.clone(),
                    description_ja: v.description_ja.clone(),
                    description_url: v.description_url.clone(),
                    description_images: v.description_images.clone(),
                    remark: v.remark.as_deref().and_then(non_empty),
                    bundle: non_empty(v.recommended_bundle.as_deref().unwrap_or_default())
                        .or_else(|| non_empty(m.default_bundle.as_deref().unwrap_or_default()))
                        .unwrap_or_default(),
                    // 资产 id；空 = 回落机型图（客户端那条链自己回落）
                    image: v.image.clone().unwrap_or_default(),
                })
                .collect(),
            dimensions: m.dimensions.clone(),
            forbidden_zones: m
                .zones
                .iter()
                .map(|z| ForbiddenZoneDto {
                    points: z
                        .points
                        .iter()
                        .map(|(x, y)| ZonePointDto { x: *x, y: *y })
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

#[tauri::command]
pub async fn get_machines(app: AppHandle) -> Result<Vec<MachineDto>, AppError> {
    traced("getMachines", |_| {
        let catalog = load_presets(&app)?;
        Ok(machines_dto(&catalog))
    })
}

/* ---------- getVersionFiles ---------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRefDto {
    pub kind: &'static str,
    pub file_name: String,
    /// 落点（`catalog.path`，唯一路径语义）—— 界面只当标识 / 去重键用。
    ///
    /// **绝对路径那一件事不在这张表里**（2026-10-10）：首页「复制后处理脚本」拼
    /// `--Toml` 用的是 `get_post_process_command` 现给的绝对落点（切片器起钩子时的
    /// 工作目录不是我们的内部根，相对落点在那里找不到文件 —— 2026-10-09 实测，
    /// Bambu 弹 "Error code: 2"）。这份表只回答"该有哪些文件"。
    pub path: String,
    /// MKP 那支带真值（catalog 文件条目对交付产物真字节算的）；切片器资产本轮不给
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionFilesDto {
    pub files: Vec<FileRefDto>,
    /// true = 该有的文件没配齐。界面要说「未配置」，不是「0 个文件」
    pub incomplete: bool,
    pub missing: Vec<String>,
}

/// 「这个机型这个版本要哪些文件」。机型或版本不存在 → `None`（不是出错）
///
/// MKP 那一支**从 catalog 的文件条目出**（路径、大小、SHA 都是登记值）——
/// 不再按命名规则重算：首屏唯一数据源 = catalog（总纲判据 4）。
/// 切片器那一支与旧世界同构：版本 → 套餐 → 资产。
///
/// **纯函数**（吃 catalog 吐 DTO，不碰盘）："这份在不在本机"是另一个问题，
/// 由 `getDownloadedFiles` / `getStaleFiles`（盘上状态）与
/// `get_post_process_command`（命令的绝对落点）各自回答。
fn version_files_dto(
    catalog: &runtime::Catalog,
    machine_id: &str,
    version_id: &str,
) -> Option<VersionFilesDto> {
    let machine = catalog.machine(machine_id)?;
    if !machine.versions.iter().any(|v| v.id == version_id) {
        return None;
    }

    let mut files = Vec::new();
    let mut missing = Vec::new();

    // —— MKP 预设一支：catalog 登记的交付文件。条目缺席 = 交付集合里就没有这份
    match catalog.file_of(machine_id, version_id) {
        // 期望值原样透给界面（随包 bootstrap 目录下是 `None` —— 那一侧不登记 SHA，
        // 界面据此显示"还不知道大小/指纹"，不是显示 0 / 空串）
        Some(f) => files.push(FileRefDto {
            kind: "mkp_preset",
            file_name: f.file_name.clone(),
            path: f.path.clone(),
            size: f.size,
            sha256: f.sha256.clone(),
        }),
        None => missing.push(format!(
            "{machine_id} / {version_id} 在目录里没有登记交付文件"
        )),
    }

    // —— 切片器一支 ——
    let bundle_id = non_empty(
        machine
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .and_then(|v| v.recommended_bundle.as_deref())
            .unwrap_or_default(),
    )
    .or_else(|| non_empty(machine.default_bundle.as_deref().unwrap_or_default()));
    match bundle_id {
        None => missing.push(format!(
            "{machine_id} / {version_id} 没有配 bundle，取不到切片器配置"
        )),
        Some(id) => match catalog.bundle(&id) {
            None => missing.push(format!(
                "{machine_id} / {version_id} 指向的 bundle 不存在：{id}"
            )),
            Some(bundle) => {
                for r in &bundle.asset_refs {
                    let a = match catalog.asset(r) {
                        None => {
                            missing.push(::postprocess::diag::messages::text(
                                "ui.ipc.presets.why_bundle_asset",
                                &[("id", &bundle.id), ("r", r)],
                            ));
                            continue;
                        }
                        Some(a) => a,
                    };
                    /*
                     * 套餐的 `assetRefs` 是**混合**的：它同时引用切片器配置与 MKP 预设。
                     * 切片器表只装切片器文件 —— MKP 那一支由上面的 `catalog.file_of` 出
                     * （带真 path / size / SHA）。认不出类型的（`file_kind` = `None`）
                     * 与 path 为空的**都不进这张表**：进它就是一行主名空、落点写成
                     * `presets/` 的幽灵（2026-10-04）。
                     */
                    let Some(kind) = file_kind(a) else {
                        continue;
                    };
                    let Some(path) = non_empty(&a.path) else {
                        continue;
                    };
                    /*
                     * 落点取**与 `catalog.files[].path` 同一处算法**（发布根基准
                     * `assets/…`，2026-10-04 唯一路径语义）—— 界面上不许再出现
                     * `presets/…` 这第三套写法。拿不到落点（`bundled` 档 / 这类没有落点）
                     * = 这一份不进交付，切片器表里也不该有它。
                     */
                    let Some(dest) = crate::runtime::catalog::dest_of_asset(a) else {
                        continue;
                    };
                    files.push(FileRefDto {
                        kind,
                        file_name: file_name_of(&path),
                        path: dest,
                        size: None,
                        sha256: None,
                    });
                }
            }
        },
    }

    Some(VersionFilesDto {
        incomplete: !missing.is_empty(),
        missing,
        files,
    })
}

#[tauri::command]
pub async fn get_version_files(
    app: AppHandle,
    machine_id: String,
    version_id: String,
) -> Result<Option<VersionFilesDto>, AppError> {
    traced("getVersionFiles", |_| {
        let catalog = load_presets(&app)?;
        Ok(version_files_dto(&catalog, &machine_id, &version_id))
    })
}

/// 统一资产解析的跨端结果。单独下载与套餐下载共用这一条命令，
/// 页面上不再各自比较版本（Spec §5.4）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetResolutionDto {
    pub asset_kind: String,
    pub asset_key: String,
    /// 选中的版本号；无兼容候选时为 `null`
    pub version: Option<String>,
    /// Tag 身份；无候选时为 `null`
    pub tag: Option<String>,
    /// 内容身份：资产 + 发布 + 字节；同路径换发布后不继承旧账
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// 五类发布身份稳定词；无候选时为 `null`
    pub identity: Option<String>,
    /// 资产 Tag 的实际发布时间；开发快照无发布时间 ⇒ `null`，不拿生成时间顶替
    pub published_at: Option<String>,
    pub sha256: Option<String>,
    pub compat: String,
    /// 字段级兼容：`Compatible` / `CapabilityLimited` / `Incompatible` / `Unknown`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_compat: Option<String>,
    /// 字段级判定理由（工作台/诊断用）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_reason: Option<String>,
    /// 当前版本看不到、需要更新客户端才能查看/编辑的能力字段
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_capability: Vec<String>,
    /// 能看到这些能力字段的建议客户端版本
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_suggested_client: Option<String>,
    /// 版本发现层：候选里最新的发布版本（不管是否兼容）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// 兼容性层：当前客户端最后可用的兼容版本（= `version`，显式给出避免前端猜）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_compatible_version: Option<String>,
    /// 最新版的兼容结果（`Compatible` / `OutOfClientRange` / ...）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_compat: Option<String>,
    /// 最新版不可用的原因（人读）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_reason: Option<String>,
    /// 最新版声明的客户端版本范围下界
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_min_client: Option<String>,
    /// 最新版声明的客户端版本范围上界（不含）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_max_client_exclusive: Option<String>,
    /// 最新版声明的目标客户端名单
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub latest_targets: Vec<String>,
    /// 实际命中的预设发布版本
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_release_version: Option<String>,
    /// 从哪个更高版本回落
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_from_version: Option<String>,
    /// 回落原因
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    /// 内容变化类型
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_kind: String,
    /// 当前发布自己的字段清单路径
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_manifest_paths: Vec<String>,
}

/// 解析请求（前端只传资产身份，不传版本）。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRequestDto {
    pub asset_kind: String,
    pub asset_key: String,
}

/// 客户端能力声明（构建侧维护，前端只读传入）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientCapabilitiesDto {
    pub supported_schema_versions: Vec<u32>,
    pub capabilities: Vec<String>,
}

#[tauri::command]
pub fn resolve_asset_versions(
    app: AppHandle,
    requests: Vec<AssetRequestDto>,
    client: ClientCapabilitiesDto,
) -> Result<Vec<AssetResolutionDto>, AppError> {
    use crate::runtime::asset_resolver::{self, AssetRequest, ClientCapabilities, ResolveInput};
    use crate::runtime::catalog::AssetKind;

    traced("resolveAssetVersions", |_| {
        let catalog = load_presets(&app)?;
        /* 切片器只有一条资产线，前端套餐清单不携带它的 assetKey（历史传 'bbs'）。
        按目录里实际登记的 Slicer 资产键纠正，避免"索引通了却永远 NoCandidate"。
        MKP 的 key 由前端给（machineId/versionId），照原样用。 */
        let slicer_key = catalog
            .asset_releases
            .iter()
            .find(|r| r.asset_kind == AssetKind::Slicer)
            .map(|r| r.asset_key.clone());
        let mut seen = std::collections::BTreeSet::new();
        let reqs: Vec<AssetRequest> = requests
            .into_iter()
            .filter_map(|r| {
                let kind = match r.asset_kind.as_str() {
                    "mkp" => AssetKind::Mkp,
                    "slicer" => AssetKind::Slicer,
                    _ => return None,
                };
                let key = if kind == AssetKind::Slicer {
                    slicer_key.clone().unwrap_or(r.asset_key)
                } else {
                    r.asset_key
                };
                /* 重复资产只解析一次 —— 套餐清单里同一资产出现两次不该得到两份 Resolution。 */
                if !seen.insert((r.asset_kind.clone(), key.clone())) {
                    return None;
                }
                Some(AssetRequest {
                    asset_kind: kind,
                    asset_key: key,
                })
            })
            .collect();
        let caps = ClientCapabilities {
            supported_schema_versions: client.supported_schema_versions,
            capabilities: client.capabilities,
            client_version: Some(crate::runtime::structure::APP_VERSION.to_owned()),
        };
        let out = asset_resolver::resolve_assets(&ResolveInput {
            releases: &catalog.asset_releases,
            rules: &catalog.compatibility_rules,
            channel: catalog.source_channel.as_deref(),
            client: &caps,
            requests: &reqs,
            field_manifest: catalog.field_manifest.as_ref(),
        });
        Ok(out
            .into_iter()
            .map(|r| AssetResolutionDto {
                asset_kind: match r.asset_kind {
                    AssetKind::Mkp => "mkp".to_owned(),
                    AssetKind::Slicer => "slicer".to_owned(),
                },
                asset_key: r.asset_key.clone(),
                version: r.chosen.as_ref().map(|c| c.version.clone()),
                tag: r.chosen.as_ref().map(|c| c.tag.clone()),
                content_id: r.chosen.as_ref().map(|c| {
                    crate::runtime::asset_release::content_id(
                        r.asset_kind,
                        &r.asset_key,
                        &c.tag,
                        &c.sha256,
                    )
                }),
                identity: r.identity,
                published_at: r.chosen.as_ref().and_then(|c| {
                    crate::runtime::asset_release::parse_identity(&c.tag)
                        .filter(|id| id.has_published_at())
                        .map(|_| c.published_at.clone())
                }),
                sha256: r.chosen.as_ref().map(|c| c.sha256.clone()),
                compat: format!("{:?}", r.compat),
                field_compat: r.field_verdict.as_ref().map(|v| v.verdict.to_owned()),
                field_reason: r.field_verdict.as_ref().map(|v| v.reason.clone()),
                field_capability: r
                    .field_verdict
                    .as_ref()
                    .map(|v| v.capability_fields.clone())
                    .unwrap_or_default(),
                field_suggested_client: r
                    .field_verdict
                    .as_ref()
                    .and_then(|v| v.suggested_client.clone()),
                latest_version: r.latest_version,
                last_compatible_version: r.chosen.as_ref().map(|c| c.version.clone()),
                latest_compat: r.latest_compat.map(|c| format!("{c:?}")),
                latest_reason: r.latest_reason,
                latest_min_client: r.latest_min_client,
                latest_max_client_exclusive: r.latest_max_client_exclusive,
                latest_targets: r.latest_targets,
                matched_release_version: r.matched_release_version,
                fallback_from_version: r.fallback_from_version,
                fallback_reason: r.fallback_reason,
                content_kind: r.content_kind,
                field_manifest_paths: r
                    .chosen
                    .as_ref()
                    .and_then(|c| c.field_manifest.as_ref())
                    .map(|m| m.fields.iter().map(|f| f.path.clone()).collect())
                    .unwrap_or_default(),
            })
            .collect())
    })
}

/* ---------- getPresetFiles / getMenu ---------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRefDto {
    pub machine: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetFileInfoDto {
    pub id: String,
    pub file_name: String,
    pub path: String,
    pub kind: &'static str,
    pub category: String,
    pub machine_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nozzle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer_height: Option<String>,
    pub in_bundles: Vec<String>,
    pub used_by_versions: Vec<VersionRefDto>,
    pub delivery: &'static str,
    // sizeText / modifiedText / statFrom 一律不给（载荷本体不在这台机器上，编不出来）
}

/// 装了这条资产的套餐 id（大小写不敏感）
fn bundles_of(catalog: &runtime::Catalog, asset_id: &str) -> Vec<String> {
    let want = asset_id.trim().to_lowercase();
    catalog
        .bundles
        .iter()
        .filter(|b| b.asset_refs.iter().any(|r| r.trim().to_lowercase() == want))
        .map(|b| b.id.clone())
        .collect()
}

/// 云端表：catalog 里那些**可下载的预设文件**（只出切片器预设，见文件头）
fn preset_files_dto(catalog: &runtime::Catalog) -> Vec<PresetFileInfoDto> {
    catalog
        .assets
        .iter()
        .filter(|a| a.kind == AssetKind::SlicerProfile)
        .filter_map(|a| {
            /*
             * 落点取**与 `catalog.files[].path` 同一处算法**（发布根基准 `assets/…`）。
             * 拿不到 = 这一份不进交付（`bundled` 档），云端表里也就没有它。
             */
            let path = crate::runtime::catalog::dest_of_asset(a)?;
            let in_bundles = bundles_of(catalog, &a.id);
            let (nozzle, layer_height) = slicer_axes(&a.path);
            Some(PresetFileInfoDto {
                id: a.id.clone(),
                file_name: file_name_of(&a.path),
                path,
                // 上面刚按 `SlicerProfile` 滤过，`file_kind` 不可能给 `None` —— 真给了
                // 说明「切片器类型」与「切片器文件档」这两处口径分岔了，当场炸比静默贴错好
                kind: file_kind(a).expect("SlicerProfile 条目必须能定出切片器 FileKind"),
                category: a.profile.clone().unwrap_or_default(),
                machine_ids: a.machine_id.clone().into_iter().collect(),
                nozzle,
                layer_height,
                delivery: if in_bundles.is_empty() {
                    "optional"
                } else {
                    "default"
                },
                in_bundles,
                // 没有 MKP 资产条目（doc §12.5），所以这一栏恒空
                used_by_versions: Vec::new(),
            })
        })
        .collect()
}

#[tauri::command]
pub async fn get_preset_files(app: AppHandle) -> Result<Vec<PresetFileInfoDto>, AppError> {
    traced("getPresetFiles", |_| {
        let catalog = load_presets(&app)?;
        Ok(preset_files_dto(&catalog))
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuEntryDto {
    pub file_id: String,
    pub visibility: &'static str,
}

/// 菜单：哪些云端文件是分配过的（`bundled`）、哪些是可选的（`optional`）。
/// **没有 `archived`** —— 归档是工作台那边的事，客户端拿到的都是可见的。
///
/// **`bundled` 交付档的资产不进这个菜单**（作者 2026-10-03）：那是「随包不下载」的那一档
/// —— 客户端根本下载不到它（不在 catalog 的 `files[]` 里），菜单里列出来只会让
/// 用户点一个拿不到的东西。它在**工作台的资产库**里照常可见可管。
fn menu_dto(catalog: &runtime::Catalog) -> Vec<MenuEntryDto> {
    catalog
        .assets
        .iter()
        .filter(|a| a.delivery != crate::presetdata::assets::Delivery::Bundled)
        // MKP 预设在菜单里也不出现：它不是一份「下载区文件」—— 它的产物条目由生成侧
        // 登记进 files[]，客户端按那 9 条走（作者 2026-10-03）
        .filter(|a| a.kind != crate::presetdata::AssetKind::MkPreset)
        .map(|a| MenuEntryDto {
            file_id: a.id.clone(),
            visibility: if bundles_of(catalog, &a.id).is_empty() {
                "optional"
            } else {
                "bundled"
            },
        })
        .collect()
}

#[tauri::command]
pub async fn get_menu(app: AppHandle) -> Result<Vec<MenuEntryDto>, AppError> {
    traced("getMenu", |_| {
        let catalog = load_presets(&app)?;
        Ok(menu_dto(&catalog))
    })
}

/* ---------- getParamMeta ---------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowWhenDto {
    pub key: String,
    pub op: ShowOp,
    pub value: String,
}

/// 「这一格的自动值怎么算」—— 注册表 `autoValue` 原样过给界面。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoValueDto {
    pub from: String,
    #[serde(skip_serializing_if = "is_false")]
    pub abs: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub offset: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamMetaDto {
    pub key: String,
    pub toml_key: String,
    pub json_key: String,
    pub config_key: String,
    pub section: String,
    pub section_id: String,
    pub order: f64,
    pub scope: Scope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_mode: Option<VariantMode>,
    pub value_type: ValueType,
    pub ui_component: UiComponent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toml_comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_group: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub deprecated: bool,
    /// 客户端从哪个版本起能查看/编辑这一项；空 = 所有版本
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub requires_client_version: String,
    /// **只在这些机型上**弃用（与 `deprecated` 叠加，空/缺省 = 不按机型弃用）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated_machines: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_filter: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_when: Option<ShowWhenDto>,
    /// 「值为 0 时读作自动」（注册表 `zeroMeansAuto`）。缺省 = 0 就是 0
    #[serde(skip_serializing_if = "is_false")]
    pub zero_means_auto: bool,
    /// 「那个自动值怎么算」（注册表 `autoValue`）。缺省 = 算不出数，只说「自动」
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_value: Option<AutoValueDto>,
    /// 零值语义（注册表 `zeroSemantics`）。缺省 = 未登记，界面照旧显示数字。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero_semantics: Option<String>,
}

/// 全部参数的元信息。**不过滤** —— 界面要能看到废弃的参数为什么不显示
fn param_meta_dto(catalog: &runtime::Catalog) -> Vec<ParamMetaDto> {
    catalog
        .params()
        .iter()
        .map(|p| ParamMetaDto {
            key: p.key.clone(),
            toml_key: p.toml_key.clone(),
            json_key: p.json_key.clone(),
            config_key: p.config_key.clone(),
            section: p.section.clone(),
            section_id: p.layout.section_id.clone(),
            order: p.layout.order,
            scope: p.scope,
            variant_mode: p.variant_mode,
            value_type: p.value_type,
            ui_component: p.ui_component,
            unit: p.unit.as_deref().and_then(non_empty),
            toml_comment: non_empty(&p.toml_comment),
            merge_group: p.merge_group.as_deref().and_then(non_empty),
            pinned: p.pinned,
            deprecated: p.deprecated,
            requires_client_version: p.requires_client_version.clone(),
            deprecated_machines: (!p.deprecated_machines.is_empty())
                .then(|| p.deprecated_machines.clone()),
            machine_filter: (!p.machine_filter.is_empty()).then(|| p.machine_filter.clone()),
            show_when: p.show_when.as_ref().map(|s| ShowWhenDto {
                key: s.key.clone(),
                op: s.op,
                value: to_text(&s.value),
            }),
            zero_means_auto: p.zero_means_auto,
            auto_value: p.auto_value.as_ref().map(|a| AutoValueDto {
                from: a.from.clone(),
                abs: a.abs,
                offset: a.offset,
            }),
            zero_semantics: p
                .zero_semantics
                .map(ZeroSemantics::as_str)
                .map(str::to_owned),
        })
        .collect()
}

#[tauri::command]
pub async fn get_param_meta(app: AppHandle) -> Result<Vec<ParamMetaDto>, AppError> {
    traced("getParamMeta", |_| {
        let catalog = load_presets(&app)?;
        Ok(param_meta_dto(&catalog))
    })
}

/* ---------- getMachineParams ---------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceDto {
    pub value: String,
    pub label: String,
    /// 英文显示名（2026-10-26 双语注册表）。空 = 界面回落 `label`。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_en: String,
    /// 日文显示名。空 = 回落 `label`。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_ja: String,
    /// 繁體显示名。空 = 回落 `label`。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_tw: String,
    /// **选项级弃用**（`Choice.deprecated`）：参数没废、某个选项废了。
    ///
    /// 真上游里就有这一档（`wiping.outer_structure` 的 `sheath` = 护套），不是为界面硬造的。
    /// 界面上它**可点但不可存**（点开能看，写值闸拦下）—— 与字段级弃用"整行改不动"是两回事，
    /// 所以两者不能合成一个布尔。
    #[serde(skip_serializing_if = "is_false")]
    pub deprecated: bool,
    /// **只在这些机型上**弃用（空/缺省 = 不按机型弃用，与 `deprecated` 叠加）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated_machines: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeParamDto {
    pub key: String,
    /// 这个参数在 MKP 预设 TOML 里对应的**字段名**（`offset_x` / `speed_limit`…）。
    ///
    /// 与 [`ParamMetaDto::toml_key`] 是同一个值、同一处出处（`ParamDef.toml_key`），
    /// 两条通道都带上是因为**用的地方不同**：参数页拿 `getMachineParams` 的这份去改值
    /// （字段级 patch 要它），而元信息那条通道服务于别的界面。多带一个字段比让前端
    /// 再从 `ParamMeta` 里 join 一次便宜，也不会产生第二个真相 —— 值是同一份。
    ///
    /// 2026-10-02 起它**一一对应**一个 TOML 字段（`offset = { x, y, z }` 已拆成
    /// `offset_x/y/z`），不再有"多条参数共享一个 tomlKey"那种形状。
    pub toml_key: String,
    pub label: String,
    /// 英文显示名（空 = 界面回落 `label`）。语言由界面挑，后端两份都给 —— 切语言不必重拉。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_en: String,
    /// 日文显示名（空 = 界面回落 `label`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_ja: String,
    /// 繁體显示名（空 = 界面回落 `label`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label_tw: String,
    pub desc: String,
    /// 英文说明（空 = 回落 `desc`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub desc_en: String,
    /// 日文说明（空 = 回落 `desc`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub desc_ja: String,
    /// 繁體说明（空 = 回落 `desc`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub desc_tw: String,
    pub group: String,
    /// 英文分组名（空 = 回落 `group`）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub group_en: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub control: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<ChoiceDto>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// **一律字符串** —— 单位换算与小数位数不该由界面再做一遍
    pub value: String,
    pub origin: &'static str,
    /// **字段级弃用**（`ParamDef.deprecated`）：这一整项在真上游里标了废弃。
    ///
    /// 与 [`ParamMetaDto::deprecated`] **同一个值、同一处出处**（`ParamDef.deprecated`）——
    /// 两条通道都带是因为用的地方不同：参数页拿这份渲染"行名红线 + 已弃用徽章 + 控件改不动"。
    /// 真上游里 7 条（`param_registry.toml`），不是为界面硬造的。
    #[serde(skip_serializing_if = "is_false")]
    pub deprecated: bool,
}

/// 一张配方（某个机型 + 某个版本）的全部参数值。
///
/// `version_id` 为 `None` = 只看机型基底，那时每条都是 `origin: "base"`。
///
/// 三层取值走 [`visible_keys_of`] + [`effective_of`] —— 与工作台（[`Layers`]）同一份
/// 算法，只是数据源从 ParamRegistry 换成了 catalog 的 definition 切片。
/// **不做工作台那套归并/上提**（那是编辑侧为了少写几个键才需要的）。
/// 有效值与工作台一致；只有被上提过的键，来源标签两者不同（工作台说机型、这里说版本），
/// 而前端本来就是按"版本键在不在"判 `origin` 的，所以这里的口径与它一致。
#[tauri::command]
pub async fn get_machine_params(
    app: AppHandle,
    machine_id: String,
    version_id: Option<String>,
) -> Result<Vec<RecipeParamDto>, AppError> {
    traced("getMachineParams", |_| {
        let catalog = load_presets(&app)?;
        machine_params_dto(&catalog, &machine_id, version_id.as_deref())
    })
}

fn machine_params_dto(
    catalog: &runtime::Catalog,
    machine_id: &str,
    version_id: Option<&str>,
) -> Result<Vec<RecipeParamDto>, AppError> {
    let machine = catalog.machine(machine_id).ok_or_else(|| {
        AppError::not_found(messages::text(
            "ui.ipc.presets.116",
            &[("machine_id", machine_id)],
        ))
    })?;
    /*
     * 归属是用户文件自己的属性，版本允许他自己写（见 `runtime::local::owner_of`）。
     * 目录里没有这一版时按机型层取值 —— 自定义版本没有版本层覆盖，但参数表照样要能打开。
     * 机型认不出才是真错误：那只返回空表等于骗人。
     */
    let version = version_id.and_then(|v| {
        machine
            .versions
            .iter()
            .find(|x| x.id.eq_ignore_ascii_case(v))
            .map(|x| x.id.as_str())
    });

    // 两张稀疏表：裸键是机型层，`机型:版本` 是版本层（与 `resolve` 的模型同源）
    let mut base = Overrides::new();
    let mut over = Overrides::new();
    for p in catalog.params() {
        if let Some(v) = p.machine_variants.get(machine_id) {
            base.insert(p.key.clone(), v.clone());
        }
        if let Some(v) =
            version.and_then(|vid| p.machine_variants.get(&format!("{machine_id}:{vid}")))
        {
            over.insert(p.key.clone(), v.clone());
        }
    }

    let mut out = Vec::new();
    for key in visible_keys_of(catalog.params(), machine_id) {
        let Some(p) = catalog.param(key) else {
            continue;
        };
        let Some(eff) = effective_of(p, machine_id, &base, &over) else {
            continue;
        };
        let is_variant = eff.origin == crate::presetdata::resolve::Origin::Version;
        out.push(RecipeParamDto {
            key: p.key.clone(),
            toml_key: p.toml_key.clone(),
            label: p.label.clone(),
            label_en: p.label_en.clone(),
            label_ja: p.label_ja.clone(),
            label_tw: p.label_tw.clone(),
            desc: p.desc.clone(),
            desc_en: p.desc_en.clone(),
            desc_ja: p.desc_ja.clone(),
            desc_tw: p.desc_tw.clone(),
            group: catalog
                .section_meta(&p.layout.section_id)
                .map(|s| s.label.clone())
                .unwrap_or_else(|| p.layout.section_id.clone()),
            group_en: catalog
                .section_meta(&p.layout.section_id)
                .map(|s| s.label_en.clone())
                .unwrap_or_default(),
            unit: p.unit.as_deref().and_then(non_empty),
            control: control_of(p.ui_component),
            choices: (!p.choices.is_empty()).then(|| {
                p.choices
                    .iter()
                    .map(|c| ChoiceDto {
                        value: to_text(&c.value),
                        label: c.label.clone(),
                        label_en: c.label_en.clone(),
                        label_ja: c.label_ja.clone(),
                        label_tw: c.label_tw.clone(),
                        deprecated: c.deprecated,
                        deprecated_machines: (!c.deprecated_machines.is_empty())
                            .then(|| c.deprecated_machines.clone()),
                    })
                    .collect()
            }),
            min: p.min,
            max: p.max,
            step: p.step,
            value: to_text(eff.value),
            origin: if is_variant { "variant" } else { "base" },
            // 字段级弃用：与 [`ParamMetaDto::deprecated`] 同源同值（`ParamDef.deprecated`）
            deprecated: p.deprecated,
        });
    }
    Ok(out)
}

/* ---------- 本机状态 ---------- */

/// 本机已经有的云端文件（asset id）。
///
/// **恒为 `[]`**：切片器资产的载荷不落内部根（内置的随安装包走、前端按 URL 取；
/// 下载的 MKP 预设走 `get_downloaded_files` 那条新世界管道）。空集是"还没下载"，
/// 与"读不出来"是两件事。资产本体登记进交付管道（总纲欠账 #3）之后这一条跟着长。
#[tauri::command]
pub async fn get_local_files(_app: AppHandle) -> Result<Vec<String>, AppError> {
    traced("getLocalFiles", |_| Ok(Vec::new()))
}

/* ---------- 打开两个落点所在的文件夹（2026-10-13） ---------- */

/// 打开**我们自己的落点**（交付区 `assets/bbs/…` 里那一份）所在的文件夹，并选中它。
///
/// 与「本地文件」那条（`ipc::local::reveal_in_folder`）分得很清楚：那一条认
/// `presets-local/`，这一条认**目录登记**（`catalog.files[].path`）——
/// 两条都不接受前端拼路径，只给文件名。
///
/// 盘上还没有这份 → `NOT_FOUND` 原话（先「下载」），**不打开一个空文件夹**。
#[tauri::command]
pub fn reveal_delivered_file(app: AppHandle, file_name: String) -> Result<(), AppError> {
    traced("revealDeliveredFile", |_| {
        let catalog = load_presets(&app)?;
        let Some(file) = catalog.files.iter().find(|f| f.file_name == file_name) else {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.118",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let internal = internal_root(&app)?;
        let target = crate::fsx::paths::resolve_in(&internal, &file.path)?;
        if !target.is_file() {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.119",
                &[("file_name", &file_name.to_string())],
            )));
        }
        super::reveal::reveal_file(&app, &target)
    })
}

/// 打开**切片器目录里那份**所在的文件夹（`copy_to_slicer` 过去的那一份，
/// 落点 `user/<账号>/process/…`）。
///
/// 只认目录里登记过的**切片器配置**文件名 —— 前端照旧拼不出路径来。
///
/// `slicer` 不给 = 这份预设自己那一档；`account` 给了就只看那一个账号目录：文件在就
/// 选中它，不在就把**那个目录本身**打开（「查看放入情况」那个框里，未放入的那一行也要
/// 能点开看看）；两个都不给就取第一个真有这份的目录，一份都没有 → `NOT_FOUND` 原话
/// （先去行上点「放入」）。
#[tauri::command]
pub fn reveal_slicer_file(
    app: AppHandle,
    file_name: String,
    slicer: Option<String>,
    account: Option<String>,
) -> Result<(), AppError> {
    traced("revealSlicerFile", |_| {
        let catalog = load_presets(&app)?;
        let Some(file) = catalog.files.iter().find(|f| f.file_name == file_name) else {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.120",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let Some(own) = slicer_of_kind(&file.kind) else {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.121",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let target_slicer = slicer.as_deref().unwrap_or(own);
        if !matches!(target_slicer, "bambu" | "orca") {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.134",
                &[("slicer", target_slicer)],
            )));
        }
        let dirs = process_dirs_of(target_slicer)
            .ok_or_else(|| AppError::not_found(messages::text("ui.ipc.presets.122", &[])))?;
        let dir = match (slicer.as_deref(), account.as_deref()) {
            /* 点名了切片器却没点名账号：取这个切片器里第一个真有这份的 */
            (Some(_), None) => dirs
                .iter()
                .find(|dir| dir.join(&file.file_name).is_file())
                .cloned()
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.presets.123",
                        &[("file_name", &file_name.to_string())],
                    ))
                })?,
            (_, Some(name)) => dirs
                .iter()
                .find(|dir| account_of(dir) == name)
                .cloned()
                .ok_or_else(|| unknown_account(name))?,
            (None, None) => dirs
                .iter()
                .find(|dir| dir.join(&file.file_name).is_file())
                .cloned()
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.presets.123",
                        &[("file_name", &file_name.to_string())],
                    ))
                })?,
        };
        let target = dir.join(&file.file_name);
        if target.is_file() {
            return super::reveal::reveal_file(&app, &target);
        }
        /* 这一行还没放入：打开那个账号目录本身（框里那颗「打开文件夹」在这个状态也点得动） */
        super::reveal::open_dir(&app, &dir)
    })
}

/* ---------- 切片器目录（放进去才生效） ---------- */

/// 这台机器上**哪个切片器的** `user/` 目录（`…/BambuStudio/user`）。
///
/// # 两档切片器
///
/// - `bambu`：Bambu Studio（正式版优先，没有才退 `BambuStudioBeta`）—— 现在所有工艺预设
///   资产（`bbs_config`）都归它；
/// - `orca`：OrcaSlicer —— 它的用户目录是同一套形状（`user/<账号>/process`），
///   只是字段表是另一套。框里要能让人**自己看着放**，所以这里照样枚举它。
///
/// 平台差异只活在这一段：Windows 在 `%APPDATA%`、macOS 在 `~/Library/Application Support`；
/// 其余平台**不猜目录名**，返回 `None` —— 界面照实说"没找到切片器的配置目录"，
/// 而不是找错地方写一份没人读的文件。
fn user_base_of(slicer: &str) -> Option<PathBuf> {
    let base: PathBuf = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)?
    } else if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        home.join("Library").join("Application Support")
    } else {
        return None;
    };
    let candidates: &[&str] = match slicer {
        "bambu" => &["BambuStudio", "BambuStudioBeta"],
        "orca" => &["OrcaSlicer"],
        _ => return None,
    };
    candidates
        .iter()
        .map(|app| base.join(app).join("user"))
        .find(|dir| dir.is_dir())
}

/// 这份预设**归哪个切片器**（`bbs_config` → `bambu`）。
///
/// 一种资产只进一个切片器：BBS 的工艺预设放进 Orca 的目录里，Orca 的字段表对不上它
/// （与「去工艺页面查看」那条判据同源）。所以「放入」不带参数时只写它自己那一档 ——
/// 想往别的切片器放，得在框里那一行上自己点。
pub(crate) fn slicer_of_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "bbs_config" => Some("bambu"),
        _ => None,
    }
}

/// `user/` 下**真有 `process/`** 的那些账号目录，按账号名排序。
///
/// 一台机器上可以有好几个（数字 uid = 登录过的账号，`default` = 没登录时用的那一套，
/// 还有 BBL 这种）；光有一个不够 —— 切片器读的是**当前登录那个账号**的目录，
/// 只放一份到别的账号里，用户登录后就选不到。这里只读不建。
fn process_dirs_in(user_base: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(user_base) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let process = entry.path().join("process");
            process
                .is_dir()
                .then(|| (entry.file_name().to_string_lossy().into_owned(), process))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, path)| path).collect()
}

/// 放入要写的那组目录：上面那组 + 没有 `default` 时补上的 `user/default/process`。
///
/// `default` 是切片器**没登录时**用的那一套 —— 补上它，用户退掉账号也能选到这份。
/// 它可能还不存在（`user/default` 有、`process/` 没有），写入时由
/// [`crate::fsx::atomic::atomic_write`] 顺手把父目录建出来。
fn copy_targets_in(user_base: &Path, dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = dirs;
    let fallback = user_base.join("default").join("process");
    if !out.iter().any(|dir| dir == &fallback) {
        /* 账号名排序里 `default` 本来就排在数字账号之后，追加在末尾仍是同一个序 */
        out.push(fallback);
    }
    out
}

/// 某个切片器「放入会写到哪里」的那一组目录（`user/` 一层都没有 ⇒ `None`）。
pub(crate) fn process_dirs_of(slicer: &str) -> Option<Vec<PathBuf>> {
    let user_base = user_base_of(slicer)?;
    let dirs = process_dirs_in(&user_base);
    Some(copy_targets_in(&user_base, dirs))
}

/// 一个账号目录叫什么（`…/user/2046724740/process` → `2046724740`）。
fn account_of(dir: &Path) -> String {
    dir.parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 认不出的账号目录名（前端只能给名字，目录由这一侧枚举 —— 不在名单里就是拒）。
fn unknown_account(name: &str) -> AppError {
    AppError::invalid_argument(messages::text("ui.ipc.presets.131", &[("account", name)]))
}

/// 一份预设在**某个切片器的某个账号目录**里的实况
/// （`placed` = 那个目录里现在真有这份文件）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SlicerPlacement {
    /// 哪个切片器：`bambu` / `orca`（与 `src/app/shared/slicer.ts` 的 id 同字）
    pub slicer: &'static str,
    /// 账号目录名：数字 uid / `default` / `BBL` …
    pub account: String,
    /// 那个 `process` 目录的绝对路径（给界面显示，也让「打开文件夹」有落点）
    pub path: String,
    pub placed: bool,
}

/// 「这份放进了哪些账号目录」—— 界面那个框的全部数据。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SlicerPlacements {
    /// 这份预设**自己那个切片器**的账号目录在不在（不在 ⇒ 放都没有地方放）
    pub available: bool,
    /// `available: false` 时那句人话
    pub reason: Option<String>,
    /// **自己那一档排在最前**，本机装了的其他切片器跟在后面
    pub dirs: Vec<SlicerPlacement>,
}

/// 这台机器上装了、而且真有 `user/` 目录的切片器（自己那一档总在第一个）。
fn installed_slicers(own: &'static str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for slicer in [own, "bambu", "orca"] {
        if out.contains(&slicer) || user_base_of(slicer).is_none() {
            continue;
        }
        out.push(slicer);
    }
    out
}

/// 这份预设落在每个账号目录里的实况 —— 「查看放入情况」那个框按它逐行画。
///
/// 列的**不只是它自己那个切片器**：本机装了的另一个切片器（OrcaSlicer）也一并列出，
/// 让用户自己看着放（2026-11-10 作者：「不只是 BBS，到时候 Orca 的也要放入……
/// 让我选择 BBS 还是哪些」）。字段表不同这件事由界面那一侧说清。
///
/// 列的是**放入会写的那些目录**（含还没建出来的 `default/process`）：用户要看到
/// 「还有这一处没放」，所以不存在的那一格也列出来，`placed: false`。
#[tauri::command]
pub fn get_slicer_placements(
    app: AppHandle,
    file_name: String,
) -> Result<SlicerPlacements, AppError> {
    traced("getSlicerPlacements", |_| {
        let catalog = load_presets(&app)?;
        let Some(file) = catalog.files.iter().find(|f| f.file_name == file_name) else {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.120",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let Some(own) = slicer_of_kind(&file.kind) else {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.121",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let own_dirs = process_dirs_of(own);
        let mut dirs: Vec<SlicerPlacement> = Vec::new();
        for slicer in installed_slicers(own) {
            let Some(found) = process_dirs_of(slicer) else {
                continue;
            };
            for dir in found {
                dirs.push(SlicerPlacement {
                    slicer,
                    account: account_of(&dir),
                    path: dir.display().to_string(),
                    placed: dir.join(&file.file_name).is_file(),
                });
            }
        }
        if own_dirs.is_none() {
            return Ok(SlicerPlacements {
                available: false,
                reason: Some(messages::text("ui.ipc.presets.122", &[])),
                dirs,
            });
        }
        Ok(SlicerPlacements {
            available: true,
            reason: None,
            dirs,
        })
    })
}

/// **连同切片器目录里那份一起删掉**（删除确认框里那个勾，2026-11-10 作者）。
///
/// 为什么需要它：我们在下载区删了，切片器那边还留着一份同名 —— 用户看到的就是
/// 「删了还在」（他在 BBS 的工艺列表里还能选到它）。这一手把**本机所有切片器**
/// 每个账号目录里的同名文件删掉，返回删了几份。
///
/// 为什么不是"只删这份预设自己那一档"（2026-11-18 作者：「他并没有真的把我全部删掉」）：
/// 框里能往另一个切片器手动放同一份，`default` 那几个目录也可能只放进去了一部分 ——
/// 只要还剩一处，用户就还是"删了它还在"。勾上的是「切片器里那份一起删」，
/// 不是「BBS 里那份一起删」。
///
/// 不碰的东西：**云端** —— 我们的发布目录只读，BBS 账号里的云端预设也不归本程序删，
/// 这里只删本机盘上那份。
///
/// 幂等：本来就不在（没放过 / 已经删过 / 被外部动过）算 0，不报错。
#[tauri::command]
pub fn remove_slicer_copies(app: AppHandle, file_name: String) -> Result<usize, AppError> {
    traced("removeSlicerCopies", |_| {
        let catalog = load_presets(&app)?;
        /*
         * 目录里已经没有这一条（是用户自己放进来的 / 刚换过代）⇒ 没什么可删。
         * 这里不报错：删除是"目标状态就是不在"，报错只会让一次已经成功的删除看起来失败了。
         */
        let Some(file) = catalog.files.iter().find(|f| f.file_name == file_name) else {
            return Ok(0);
        };
        /* 只有切片器配置会有"放进切片器的那份"；MKP 预设走「启用」，同名文件不是它的 */
        if slicer_of_kind(&file.kind).is_none() {
            return Ok(0);
        }
        let mut removed = 0usize;
        let mut failed: Vec<String> = Vec::new();
        for slicer in ["bambu", "orca"] {
            /* 没装 / 没打开过的那一档没有 user 目录，直接跳过 */
            let Some(dirs) = process_dirs_of(slicer) else {
                continue;
            };
            for dir in dirs {
                match std::fs::remove_file(dir.join(&file.file_name)) {
                    Ok(()) => removed += 1,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => failed.push(format!("{}：{}", account_of(&dir), e)),
                }
            }
        }
        if !failed.is_empty() {
            return Err(AppError::io(messages::text(
                "ui.ipc.presets.135",
                &[("file_name", &file_name.to_string())],
            ))
            .with_detail(failed.join("；")));
        }
        tracing::info!(file = %file_name, removed, "已从切片器目录删掉");
        Ok(removed)
    })
}

/// 已经放进切片器目录的那些（**文件名**，与下载 / 应用 / 读正文同一个取用口径）。
///
/// 盘就是底账：**每一个**账号目录里都真有这份文件才算"已放入" —— 少一处用户换个账号
/// 就选不到，那不算放好。**找不到切片器目录 = 空集**（一份都没放过），与"读失败"是
/// 两回事 —— 这里没有会失败的读。
#[tauri::command]
pub fn get_slicer_copied(app: AppHandle) -> Result<Vec<String>, AppError> {
    traced("getSlicerCopied", |_| {
        let catalog = load_presets(&app)?;
        let mut out: Vec<String> = Vec::new();
        /*
         * 判据只看**这份预设自己那个切片器**的账号目录：别的切片器那一档是可以手动放的
         * （框里那一行），但它不是"这一份的生效条件" —— 拿它一起算，Orca 那边空着就会
         * 永远显「未放入」，再点也还是「未放入」。
         */
        for slicer in ["bambu", "orca"] {
            let Some(dirs) = process_dirs_of(slicer) else {
                continue;
            };
            for file in catalog
                .files
                .iter()
                .filter(|f| slicer_of_kind(&f.kind) == Some(slicer))
            {
                if dirs.iter().all(|dir| dir.join(&file.file_name).is_file()) {
                    out.push(file.file_name.clone());
                }
            }
        }
        Ok(out)
    })
}

/// 「放进切片器」这一次干了什么：`replaced` = 有目标那儿**原来已经有一份同名的**，
/// 这一手把它换成了我们这份（false = 全是新建）；`targets` = 写成功的目录数。
///
/// 提示条按它说话 —— 「替换掉了你别的东西」与「新放了一份」对用户是两件事，
/// 不合并成一句"已放入"；`targets` 用来说清这一手进了几个账号目录。
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyOutcome {
    pub replaced: bool,
    pub targets: usize,
}

/// 把一份切片器配置放进切片器的用户配置目录 —— **切片器的「生效」就是这一手**
/// （MKP 预设的生效是「启用」，两回事）。
///
/// 写的是**那一个切片器的每一个**账号目录（见 [`process_dirs_of`]），登录哪个账号都能
/// 选到它；`slicer` 给了就写指定的那个切片器（框里那一行点名要放 Orca 时走这里），
/// `account` 给了就只写那一个账号目录（框里逐行补）。名字都是这一侧枚举出来的，
/// 认不出来就整次拒绝。
///
/// 几条真实的失败照实抛，不吞：
/// - 这份文件不是切片器配置（MKP 预设走「启用」，别的类型放进去没有意义）；
/// - 本机还没有这份文件的字节（先「下载」）；
/// - 找不到切片器的用户配置目录（没装那个应用 / 没打开过）；
/// - 一个目录都没写成（错里带第一条原因），或只写成了一部分（错里说清几个没成）。
///
/// ★ **目标已有同名就换掉它**（2026-10-13 作者改判：「有相同的就覆盖吧」）——
///   原来是拒的，理由是"那份可能被用户在切片器里改过"。作者口径优先：这一手就是
///   「把切片器里那份换成我们这份」，不再要求先自己去切片器里删。
///
///   覆盖走**原子替换**（[`crate::fsx::atomic::atomic_write`]：同目录临时文件 → rename），
///   切片器正开着也不会读到半个文件；盘上那份与源**一个字节不差**时连动都不动
///   （mtime 也不变）。
#[tauri::command]
pub fn copy_to_slicer(
    app: AppHandle,
    file_name: String,
    slicer: Option<String>,
    account: Option<String>,
) -> Result<CopyOutcome, AppError> {
    traced("copyToSlicer", |_| {
        let catalog = load_presets(&app)?;
        let Some(file) = catalog.files.iter().find(|f| f.file_name == file_name) else {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.125",
                &[("file_name", &file_name.to_string())],
            )));
        };
        if file.kind == "mkp_preset" {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.126",
                &[("file_name", &file_name.to_string())],
            )));
        }
        let Some(own) = slicer_of_kind(&file.kind) else {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.127",
                &[("file_name", &file_name.to_string())],
            )));
        };
        let internal = internal_root(&app)?;
        let source = crate::fsx::paths::resolve_in(&internal, &file.path)?;
        if !source.is_file() {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.presets.128",
                &[("file_name", &file_name.to_string())],
            )));
        }
        /*
         * `slicer` 不给 = 这份预设自己那一档（`bbs_config` → `bambu`），
         * 也就是行上那颗「放入」—— 它只写这一个切片器，不顺手往别人的目录里塞。
         * 框里那一行会点名要放哪一个（可以是本机装了的另一个切片器）。
         */
        let target_slicer = slicer.as_deref().unwrap_or(own);
        if !matches!(target_slicer, "bambu" | "orca") {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.presets.134",
                &[("slicer", target_slicer)],
            )));
        }
        let dirs = process_dirs_of(target_slicer)
            .ok_or_else(|| AppError::not_found(messages::text("ui.ipc.presets.129", &[])))?;
        let wanted: Vec<PathBuf> = match account.as_deref() {
            None => dirs,
            Some(name) => vec![dirs
                .iter()
                .find(|dir| account_of(dir) == name)
                .cloned()
                .ok_or_else(|| unknown_account(name))?],
        };
        let bytes = std::fs::read(&source).map_err(|e| {
            AppError::io(messages::text("ui.ipc.presets.130", &[])).with_detail(e.to_string())
        })?;
        let mut replaced = false;
        let mut written = 0usize;
        let mut failed: Vec<String> = Vec::new();
        for dir in &wanted {
            let target = dir.join(&file.file_name);
            if target.is_file() {
                replaced = true;
            }
            /* 原子替换：同目录临时文件 → rename（切片器正开着也不会读到半个） */
            match crate::fsx::atomic::atomic_write(&target, &bytes) {
                Ok(()) => written += 1,
                Err(e) => failed.push(format!("{}：{}", account_of(dir), e.message)),
            }
        }
        if written == 0 {
            return Err(AppError::io(messages::text("ui.ipc.presets.132", &[]))
                .with_detail(failed.join("；")));
        }
        if !failed.is_empty() {
            return Err(AppError::io(messages::text(
                "ui.ipc.presets.133",
                &[
                    ("failed", &failed.len().to_string()),
                    ("first", &failed[0].to_string()),
                ],
            ))
            .with_detail(failed.join("；")));
        }
        tracing::info!(
            file = %file_name,
            targets = written,
            replaced,
            "已放入切片器目录"
        );
        Ok(CopyOutcome {
            replaced,
            targets: written,
        })
    })
}

/// **跟着换**：本机这一版变了（下载到新版 / 用回旧版）之后，把切片器目录里那份也换掉。
///
/// 判据只看「目标目录里有没有同名文件」（与 [`get_slicer_copied`] 同一套）：
/// **没放入的一个都不建** —— 换版本不该替用户往切片器里塞东西。
/// 返回真正被换掉的目录数；写失败只记日志，不拦调用方（换版本本身已经成功了）。
pub(crate) fn replace_placed_copies(slicer: &str, file_name: &str, bytes: &[u8]) -> usize {
    let Some(dirs) = process_dirs_of(slicer) else {
        return 0;
    };
    let done = replace_placed_in(&dirs, file_name, bytes);
    if done > 0 {
        tracing::info!(file = %file_name, targets = done, "切片器目录已跟着换成这一版");
    }
    done
}

/// **下载完顺便放进切片器**：写进这个切片器的**每个**账号目录，目标已有同名就换掉。
///
/// 与 [`replace_placed_copies`] 的区别只有一个：这个**会新建**缺的那几份。作者 2026-11-18
/// 定的口径是「在套餐里一起下载的，就放入」—— 下到本机却没进切片器，用户还得再点一次，
/// 而那一份副本躺在切片器看不见的地方。
///
/// 写失败**只记日志、不拦调用方**：下载本身已经成功了，用户可以再点「放入」重来
/// （那条路会把失败原样说给用户听）。
pub(crate) fn place_copies(
    slicer: &str,
    file_name: &str,
    bytes: &[u8],
) -> Option<crate::runtime::install::InstallReceipt> {
    let dirs = process_dirs_of(slicer)?;
    let targets: Vec<(String, PathBuf)> = dirs
        .iter()
        .map(|dir| (account_of(dir), dir.clone()))
        .collect();
    let receipt = crate::runtime::install::install_into(&targets, file_name, bytes);
    if receipt.written > 0 {
        tracing::info!(
            file = %file_name,
            targets = receipt.written,
            failed = receipt.failed.len(),
            "下载完已放进切片器"
        );
    }
    Some(receipt)
}

/// [`replace_placed_copies`] 的判据本体：**只换已经存在的那几份，一份都不新建**。
///
/// 目录从外面递进来（真机上由 `process_dirs_of` 枚举），判据因此能被单测钉住。
fn replace_placed_in(dirs: &[PathBuf], file_name: &str, bytes: &[u8]) -> usize {
    let mut done = 0usize;
    for dir in dirs {
        let target = dir.join(file_name);
        if !target.is_file() {
            continue;
        }
        match crate::fsx::atomic::atomic_write(&target, bytes) {
            Ok(()) => done += 1,
            Err(e) => tracing::warn!(
                file = %file_name,
                at = %target.display(),
                "已放入的那份没跟上新版：{}",
                e.message
            ),
        }
    }
    done
}

#[cfg(test)]
mod tests {
    // 判据要造一棵真实形状的目录树 —— 生产代码的写盘走 `fsx::atomic` 那一个洞。
    #![allow(clippy::disallowed_methods)]

    use super::*;

    /// 真仓库的源 + 入库产物 → 真目录。DTO 构建判据的共用输入
    fn catalog() -> runtime::Catalog {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        runtime::Catalog::build_from_repo(&repo).expect("真目录构建不出来")
    }

    /// 账号目录 = `user/` 下每一个**真有 `process/`** 的目录，按账号名排序；
    /// 没有 `process/` 的那个不算一层。
    #[test]
    fn every_account_with_a_process_folder_is_a_target() {
        let root = tempfile::tempdir().unwrap();
        let user = root.path().join("BambuStudio/user");
        std::fs::create_dir_all(user.join("2046724740/process")).unwrap();
        std::fs::create_dir_all(user.join("BBL/process")).unwrap();
        std::fs::create_dir_all(user.join("default/process")).unwrap();
        /* 还没跑过、只有账号目录没有 process/ 的那种 */
        std::fs::create_dir_all(user.join("orphan")).unwrap();

        let dirs = process_dirs_in(&user);
        let names: Vec<String> = dirs.iter().map(|dir| account_of(dir)).collect();
        assert_eq!(names, vec!["2046724740", "BBL", "default"], "{names:?}");

        /* 三个账号目录都有 ⇒ 一个都不补，顺序也不动 */
        assert_eq!(copy_targets_in(&user, dirs.clone()), dirs);
    }

    /// `default`（切片器没登录时用的那一套）没建出来也要算一个目标 —— 它就是要被建出来的
    /// 那一处，否则退掉账号就选不到这份预设。
    #[test]
    fn a_missing_default_is_still_a_target_but_not_an_existing_account() {
        let root = tempfile::tempdir().unwrap();
        let user = root.path().join("BambuStudio/user");
        std::fs::create_dir_all(user.join("2046724740/process")).unwrap();

        let existing = process_dirs_in(&user);
        assert_eq!(existing, vec![user.join("2046724740/process")]);

        let targets = copy_targets_in(&user, existing);
        assert_eq!(
            targets,
            vec![
                user.join("2046724740/process"),
                user.join("default/process"),
            ]
        );
    }

    /// 一个账号目录都没有（`user/` 都没建）⇒ 空集，不编一个地方出来
    #[test]
    fn a_machine_without_a_user_folder_has_no_accounts() {
        let root = tempfile::tempdir().unwrap();
        assert!(process_dirs_in(&root.path().join("nope")).is_empty());
    }

    /// `to_text` 是契约那一栏的唯一口径 —— 布尔要成 `on` / `off`（switch 控件的两个选项），
    /// 整数不能带 `.0`（对齐 JS 的 `String(1)`）
    #[test]
    fn to_text_matches_the_contract() {
        assert_eq!(to_text(&Value::Null), "");
        assert_eq!(to_text(&Value::Bool(true)), "on");
        assert_eq!(to_text(&Value::Bool(false)), "off");
        assert_eq!(to_text(&serde_json::json!(1)), "1");
        assert_eq!(to_text(&serde_json::json!(1.0)), "1");
        assert_eq!(to_text(&serde_json::json!(-0.7)), "-0.7");
        assert_eq!(to_text(&serde_json::json!("标准版")), "标准版");
        assert_eq!(to_text(&serde_json::json!("")), "");
    }

    /// 喷嘴与层高那两格：句点必须是数字，「数字」段不能把 `mm` 目录本身算进去
    #[test]
    fn slicer_axes_reads_nozzle_and_layer() {
        let (n, l) = slicer_axes("bbs/Process/0.4mm/MKPProcess A1 0.4 0.20.json");
        assert_eq!(n.as_deref(), Some("0.4"));
        assert_eq!(l.as_deref(), Some("0.20"));

        // 没有 mm 段、也没有尾部数字：两格都给不出，但**不能编**
        let (n, l) = slicer_axes("bbs/orca/nope.json");
        assert_eq!(n, None);
        assert_eq!(l, None);
    }

    /// **DTO 构建吃的是 catalog（换源判据）。**
    ///
    /// 九条命令的映射层全部从真 catalog 出数：机型、版本文件、参数元信息、配方值。
    /// 任何一条从别的来源出数（TOML、硬编码），这条就失守 ——
    /// 那正是「首屏唯一数据源 = catalog」（总纲判据 4）在 Rust 侧的钉子。
    ///
    /// 注：这条用的是**随包 `catalog()`**，交付文件条目在它上面**不带期望值**
    /// （`size`/`sha256` = `None`，见 `runtime::catalog::CatalogFile`）—— 那是发布侧的事。
    /// 这里只咬"条目出得来、名字与落点对得上"。
    #[test]
    fn dto_builders_read_the_catalog_and_nothing_else() {
        let catalog = catalog();

        // —— 机型清单：4 台（P2S 停用，不进客户端目录），A1 带别名与尺寸，品牌是显示名 ——
        let machines = machines_dto(&catalog);
        assert_eq!(machines.len(), 4);
        assert!(
            machines.iter().all(|m| m.id != "P2S"),
            "P2S 停用 ⇒ 首屏不该出现它"
        );
        let a1 = machines.iter().find(|m| m.id == "A1").expect("A1 必须在");
        assert_eq!(a1.display, "A1");
        assert_eq!(a1.brand, "拓竹 (Bambu Lab)", "品牌要显示名，不是 id");
        assert_eq!(a1.aliases, vec!["A1C", "A1F"]);
        assert!(a1.dimensions.is_some());
        assert!(a1.forbidden_zones.is_empty(), "A1 没有禁区");
        assert_eq!(a1.versions.len(), 3);

        /*
         * ★ **多语言必须活到 IPC 边界**（2026-10-31）。
         *
         * 作者真机截图：日文界面下首页/预设列表仍是中文。数据、目录、前端选择逻辑
         * 全都是通的 —— 断点就在这个 DTO 上：它曾经只有 `name`，`nameJa` 在
         * **序列化那一刻被静默丢掉**（serde 不报错，前端 `multiLang` 只会当"没译"）。
         *
         * 所以这条判据不吃 DTO 的 Rust 字段，而是**看真序列化出来的 JSON** ——
         * 只有 JSON 里有，客户端才拿得到。少一册就会红。
         */
        let json = serde_json::to_value(&a1.versions).expect("DTO 必须能序列化");
        let std_v = json
            .as_array()
            .and_then(|a| a.iter().find(|v| v["id"] == "STANDARD"))
            .expect("A1/STANDARD 必须在");
        for (key, expect) in [
            ("nameEn", "Standard"),
            ("nameTw", "標準版"),
            ("nameJa", "スタンダード版"),
            ("tagEn", "Classic"),
            ("tagTw", "經典"),
            ("tagJa", "クラシック"),
        ] {
            assert_eq!(
                std_v[key].as_str(),
                Some(expect),
                "出站 JSON 里少了 {key} —— 该语言的界面会静默回落中文"
            );
        }
        // 备注**不译**：它不出现在任何语言册里（免得以后有人"顺手也加一册"）
        assert!(
            std_v.get("remarkEn").is_none() && std_v.get("remarkJa").is_none(),
            "备注是给发布者看的，不进多语言册"
        );

        // —— 版本文件：MKP 那支从 catalog 文件条目出，名字与落点对得上 ——
        // 取目录里任意一份：验「按身份查得到同一份」，不点名某个版本 id。
        let sample = catalog
            .files
            .iter()
            .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        let (m, v) = (sample.machine_id.as_str(), sample.version_id.as_str());
        let vf = version_files_dto(&catalog, m, v).unwrap_or_else(|| panic!("{m}/{v} 该有答案"));
        assert!(!vf.incomplete, "{m}/{v} 配齐了：{:?}", vf.missing);
        let mkp = vf
            .files
            .iter()
            .find(|f| f.kind == "mkp_preset")
            .expect("MKP 引用必须在");
        assert_eq!(mkp.file_name, sample.file_name);
        assert_eq!(
            mkp.path, sample.path,
            "落点是发布根基准（B 类在 dist/ 下），也是客户端内部落点"
        );
        // 随包目录不登记期望值：透给界面的就是"还不知道"，不是 0 / 空串
        assert_eq!(mkp.size, None, "随包目录不登记 size");
        assert_eq!(mkp.sha256, None, "随包目录不登记 SHA");
        /*
         * **落点表里没有绝对路径**（2026-10-10）：那张表只答"该有哪些文件"；
         * "这份真在盘上时它的绝对落点是什么"归 `get_post_process_command`
         * （命令判据在 `ipc::mod` 那一组里）。
         */
        // 切片器那支跟着套餐走：这一版自己指的那份套餐里至少一条 BBS
        assert!(
            vf.files.iter().any(|f| f.kind == "bbs_profile"),
            "切片器配置要跟着套餐出来"
        );
        /*
         * **切片器档里不许出现幽灵行**（2026-10-04）：
         * 套餐的 `assetRefs` 是混合的 —— MKP 预设那条的 `path` 是空串。
         * 以前它被 `_ => "bbs_profile"` 兜底贴成切片器文件，落点写成 `presets/`、
         * 主名是空串，在界面上就是一行「presets/」。
         * 判据：切片器那一支每一条都得有真文件名、落点都得是发布根基准的 `assets/…`
         * （与 `catalog.files[].path` 同形 —— 2026-10-04 起界面上只有这一套写法）。
         */
        for f in vf.files.iter().filter(|f| f.kind != "mkp_preset") {
            assert!(!f.file_name.is_empty(), "切片器条目主名不许为空：{f:?}");
            assert_ne!(f.path, "assets/", "切片器条目的落点不许是空的 assets/");
            assert!(
                f.path.starts_with("assets/") && f.path.len() > "assets/".len(),
                "切片器落点要在 assets/ 下指到真文件：{f:?}"
            );
        }
        // 每台机型都与 A1 同形：切片器档一条幽灵都不许有
        for m in machines.iter() {
            for v in &m.versions {
                let Some(vf) = version_files_dto(&catalog, &m.id, &v.id) else {
                    continue;
                };
                assert!(
                    vf.files
                        .iter()
                        .filter(|f| f.kind != "mkp_preset")
                        .all(|f| !f.file_name.is_empty() && f.path != "assets/"),
                    "{}/{} 的切片器档里有幽灵行：{:?}",
                    m.id,
                    v.id,
                    vf.files
                        .iter()
                        .filter(|f| f.file_name.is_empty() || f.path == "assets/")
                        .collect::<Vec<_>>()
                );
            }
        }

        // 不存在的机型/版本 → None（不是出错）
        assert!(version_files_dto(&catalog, "NOPE", "X").is_none());
        assert!(version_files_dto(&catalog, "A1", "NOPE").is_none());

        // —— 云端表：只出切片器预设，15 条资产里图标/模型不进来 ——
        let presets = preset_files_dto(&catalog);
        assert!(!presets.is_empty());
        assert!(presets.iter().all(|p| p.kind != "mkp_preset"));
        assert!(
            presets
                .iter()
                .all(|p| p.kind == "bbs_profile" || p.kind == "orca_profile"),
            "切片器这一档只有 bbs / orca"
        );
        let a1_bbs = presets
            .iter()
            .find(|p| p.id == "a1-bbs-04-020")
            .expect("A1 的 BBS 条目在");
        assert_eq!(a1_bbs.delivery, "default", "被套餐装着的是 default");
        assert!(
            !a1_bbs.in_bundles.is_empty(),
            "被套餐装着的资产该有 in_bundles：{:?}",
            a1_bbs.in_bundles
        );
        // 每条引用都要在目录里存在，且必须归 A1 —— 悬空或串机型都会让菜单落到别处
        for b in &a1_bbs.in_bundles {
            let bundle = catalog
                .bundles
                .iter()
                .find(|x| &x.id == b)
                .unwrap_or_else(|| panic!("in_bundles 里的 {b} 在目录里不存在"));
            assert_eq!(
                bundle.machine_id, "A1",
                "A1 的 BBS 被装进了别家机型的套餐：{b}"
            );
        }
        assert_eq!(a1_bbs.nozzle.as_deref(), Some("0.4"), "喷嘴从路径段读出");

        // —— 菜单：可见性跟着套餐走 ——
        let menu = menu_dto(&catalog);
        let vis = |id: &str| {
            menu.iter()
                .find(|m| m.file_id == id)
                .unwrap_or_else(|| panic!("{id} 不在菜单里"))
                .visibility
        };
        assert_eq!(vis("a1-bbs-04-020"), "bundled");
        assert_eq!(vis("a1-icon"), "optional", "图标不被套餐引用");
        // 整机图在台账里（bundled 档，2026-10-03 回到台账）—— 但**不进客户端菜单**：
        // 客户端下载不到它（不在 files[]），菜单里列出来只会让人点一个拿不到的东西
        assert!(
            catalog.asset("a1-image").is_some(),
            "整机图在 catalog 的资产定义里（bundled 档）"
        );
        assert!(
            !menu.iter().any(|m| m.file_id == "a1-image"),
            "bundled 档不进客户端菜单"
        );

        // —— 参数元信息：与目录参数逐条对应（不硬编码条数）——
        let meta = param_meta_dto(&catalog);
        assert_eq!(
            meta.len(),
            catalog.params().len(),
            "参数元信息必须与目录参数一一对应"
        );
        assert!(!meta.is_empty(), "字段定义不能为空");
        let offset_x = meta
            .iter()
            .find(|p| p.key == "toolhead.offset.x")
            .expect("基础字段在");
        /* 2026-10-02：`offset = { x, y, z }` 内联表拆成三个独立字段后，
        这一条的 tomlKey 是它自己的 `offset_x`（不再与 y/z 共享 `offset`） */
        assert_eq!(offset_x.toml_key, "offset_x");
        assert_eq!(offset_x.value_type, ValueType::Float);
        assert_eq!(offset_x.ui_component, UiComponent::Number);

        // —— 配方值：三层取值的结果与来源层 ——
        let params = machine_params_dto(
            &catalog,
            &sample.machine_id,
            Some(sample.version_id.as_str()),
        )
        .expect("目录里那一份的配方");
        assert!(!params.is_empty());
        let x = params
            .iter()
            .find(|p| p.key == "toolhead.offset.x")
            .expect("偏移 X 在配方里");
        assert_eq!(x.group, "空间偏移", "分组名来自 [[tabs]] 的元数据");
        /*
         * 配方这一条通道也要带 `toml_key`（字段级 patch 用它在草稿 TOML 里定位）——
         * 与 `param_meta_dto` 那份**同值同源**（都是 `ParamDef.toml_key`）。
         * 2026-10-02：`offset = { x, y, z }` 拆开后，它一一对应一个 TOML 字段。
         */
        assert_eq!(x.toml_key, "offset_x");
        assert_eq!(
            x.toml_key, offset_x.toml_key,
            "配方通道与元信息通道的 toml_key 必须是同一个值（不是两份真相）"
        );
        /* 三层取值：找一份**确实在版本层覆盖了 `offset.x`** 的预设再验 ——
        哪一版覆盖了由真数据说了算，不写死版本 id 与那个具体数值。 */
        let (vm, vv) = catalog
            .files
            .iter()
            .filter(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .find_map(|f| {
                let ps = machine_params_dto(&catalog, &f.machine_id, Some(f.version_id.as_str()))
                    .ok()?;
                let p = ps.iter().find(|p| p.key == "toolhead.offset.x")?;
                (p.origin == "variant").then(|| (f.machine_id.clone(), f.version_id.clone()))
            })
            .expect("真数据里该有至少一版在版本层覆盖了 toolhead.offset.x");
        let vparams = machine_params_dto(&catalog, &vm, Some(&vv)).expect("该有配方");
        let vx = vparams
            .iter()
            .find(|p| p.key == "toolhead.offset.x")
            .expect("偏移 X 在配方里");
        assert_eq!(vx.origin, "variant", "{vm}/{vv} 这一版在版本层覆盖了它");
        assert!(!vx.value.is_empty(), "值来自那一层");

        /*
         * 用户自己写的版本不在目录里 ⇒ 按机型层读，不能拿"读不到参数数据"挡住编辑。
         * 判据：与同一台机的机型层逐项同值、同来源层。
         */
        let custom = machine_params_dto(&catalog, &sample.machine_id, Some("MY-OWN-VERSION"))
            .expect("自定义版本照样能打开");
        let base = machine_params_dto(&catalog, &sample.machine_id, None).expect("机型层");
        assert_eq!(custom.len(), base.len());
        for (a, b) in custom.iter().zip(base.iter()) {
            assert_eq!(a.key, b.key);
            assert_eq!(a.value, b.value, "{} 没有版本层覆盖，取机型值", a.key);
            assert_eq!(a.origin, b.origin);
        }

        // 机型不存在的报错要说出是谁
        let err = machine_params_dto(&catalog, "NOPE", None).unwrap_err();
        assert!(err.message.contains("NOPE"));
    }

    /// **「0 = 自动」与「自动值怎么算」都要穿过 definition 通道**。
    ///
    /// 这两格是参数格上的一个补丁（`MKP_extrude = 0` 不能读成"不挤出"），
    /// 少传一格界面就退回 `0.00` 或只剩「自动」两个字 —— 两种都静默，
    /// 没有一处会报错，所以只能在这里钉住。
    #[test]
    fn auto_display_flags_travel_through_definition_channel() {
        let catalog = catalog();
        let meta = param_meta_dto(&catalog);
        let p = meta
            .iter()
            .find(|p| p.key == "toolhead.MKP_extrude")
            .expect("挤出长度必须在");
        assert!(p.zero_means_auto, "0 该读作自动");
        let link = p.auto_value.as_ref().expect("自动值的来源该跟下来");
        assert_eq!(link.from, "toolhead.MKP_retract");
        assert!(link.abs, "回抽是负数，回填量要的是长度");
        assert_eq!(link.offset, 0.5);

        // 没标这两格的字段不许凭空长出它们（缺省 = 0 就是 0）
        let q = meta
            .iter()
            .find(|p| p.key == "toolhead.offset.x")
            .expect("偏移 X 在");
        assert!(!q.zero_means_auto);
        assert!(q.auto_value.is_none());
    }

    /// **弃用标记要真的穿过整条链，但两条通道的语义各自保持不动**（① 的判据）。
    ///
    /// 真上游 `param_registry.toml` 里 8 处：6 字段级 + 2 选项级（`wiping.have_wiping_components`
    /// 的 `disk` = 圆盘擦拭，`wiping.outer_structure` 的 `sheath` = 护套）。
    /// 作者 2026-10-02 的裁决把「显示 ≠ 可编辑 ≠ 会进入新产物」定死为三件分开的事，
    /// 于是这里的期望形状是：
    ///
    /// - **definition 通道**（`ParamMetaDto`）：带 6 条字段级弃用 —— 参数页靠它列字段、
    ///   画红线徽章（「显示」）；
    /// - **配方通道**（`RecipeParamDto`）：**一条字段级弃用都不下发** —— `visible_keys_of`
    ///   的排除语义不许被偷改（不进入新产物）；配方里出现的每一条只能是被排除后剩下的活字段，
    ///   它的 `deprecated` 必须恒为 false（否则就是「悄悄塞回来了」）；
    /// - **选项级**弃用**只能**走配方通道（`ChoiceDto`，因为 `ParamMetaDto` 不带 `choices`）：
    ///   护套那一档必须带着标记下来（「显示」），但它自己所在的那条 `wiping.outer_structure` 仍是活字段。
    #[test]
    fn deprecated_flags_travel_through_definition_channel_only() {
        let catalog = catalog();

        // —— 字段级：definition 通道带 6 条（真注册表口径）——
        let meta = param_meta_dto(&catalog);
        let meta_deprecated: Vec<&str> = meta
            .iter()
            .filter(|p| p.deprecated)
            .map(|p| p.key.as_str())
            .collect();
        assert!(
            !meta_deprecated.is_empty(),
            "真注册表里该有字段级弃用项，否则下面那条反向钉子空转：{meta_deprecated:?}"
        );

        // —— 配方通道：一条字段级弃用都不许有（排除语义没被偷改）——
        let sample = catalog
            .files
            .iter()
            .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        let params = machine_params_dto(
            &catalog,
            &sample.machine_id,
            Some(sample.version_id.as_str()),
        )
        .expect("目录里那一份该有配方");
        let leaked: Vec<&str> = params
            .iter()
            .filter(|p| p.deprecated)
            .map(|p| p.key.as_str())
            .collect();
        assert!(
            leaked.is_empty(),
            "配方通道不许下发字段级弃用（那是 definition 通道的活）：{leaked:?}"
        );
        // 配方里每一条都能在定义表里找到，且凡是定义侧标了弃用的，配方侧绝不出现
        for p in &params {
            if let Some(m) = meta.iter().find(|m| m.key == p.key) {
                assert!(!m.deprecated, "{} 已被定义侧标弃用却出现在配方里", p.key);
                assert!(!p.deprecated, "{} 配方侧也不许带弃用标记", p.key);
            }
        }
        // 反向钉子：定义侧那 6 条，一条都不许出现在配方里
        for key in &meta_deprecated {
            assert!(
                !params.iter().any(|p| p.key == *key),
                "{key} 是弃用字段，不该进配方产物"
            );
        }

        // —— 选项级：真数据 1 处（护套那一档），只能走配方通道 ——
        let outer = params
            .iter()
            .find(|p| p.key == "wiping.outer_structure")
            .expect("擦料外结构在配方里");
        // 它自己是活字段（选项级弃用不是字段级弃用）
        assert!(
            !outer.deprecated,
            "outer_structure 是活字段，弃用的是它的一个选项"
        );
        let choices = outer.choices.as_ref().expect("它是 choice 控件");
        let dep: Vec<&str> = choices
            .iter()
            .filter(|c| c.deprecated)
            .map(|c| c.value.as_str())
            .collect();
        assert_eq!(dep, vec!["sheath"], "选项级弃用只有护套那一档");
        // 其余选项一个都不许被误标（这是「选项级」而不是「参数级」的钉子）
        assert!(choices.iter().filter(|c| c.deprecated).count() < choices.len());
    }

    /// 跟着换：**只换已经放入的那几份**，没放入的不新建（换代不该往切片器里塞东西）
    #[test]
    fn replace_placed_only_touches_copies_that_are_already_there() {
        let root = tempfile::tempdir().unwrap();
        let placed = root.path().join("placed");
        let empty = root.path().join("empty");
        std::fs::create_dir_all(&placed).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(placed.join("A.json"), b"old").unwrap();

        let done = replace_placed_in(&[placed.clone(), empty.clone()], "A.json", b"new");

        assert_eq!(done, 1);
        assert_eq!(std::fs::read(placed.join("A.json")).unwrap(), b"new");
        assert!(
            !empty.join("A.json").exists(),
            "没放入的目录一个文件都不该多出来"
        );
    }

    /// 下载完那一手：**每个账号目录都写**（缺的那几份新建），目标已有同名就换成新的
    #[test]
    fn place_copies_writes_every_account_including_missing_ones() {
        let root = tempfile::tempdir().unwrap();
        let fresh = root.path().join("fresh");
        let old = root.path().join("old");
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("A.json"), b"old").unwrap();

        let targets = vec![
            ("default".to_owned(), fresh.clone()),
            ("BBL".to_owned(), old.clone()),
        ];
        let receipt = crate::runtime::install::install_into(&targets, "A.json", b"new");

        assert_eq!(receipt.written, 2);
        assert!(receipt.replaced, "old 里已有同名那份");
        assert_eq!(std::fs::read(fresh.join("A.json")).unwrap(), b"new");
        assert_eq!(std::fs::read(old.join("A.json")).unwrap(), b"new");
    }

    /// 缓存按字节配对：同一份字节复用解析结果，字节变了自动 miss。
    /// 目录换新（升级/应用远端更新）后没有失效钩子可忘 —— 构造上就不存在那个坑
    #[test]
    fn the_byte_cache_serves_and_invalidates_itself() {
        let shared = Arc::new(runtime::Catalog::default());
        let v1 = b"v1".to_vec();
        CATALOG_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((v1.clone(), Arc::clone(&shared)));

        let hit = CATALOG_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(b, _)| *b == v1)
            .map(|(_, c)| Arc::clone(c));
        assert!(Arc::ptr_eq(&hit.unwrap(), &shared), "同字节命中缓存");

        CATALOG_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let guard = CATALOG_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let miss = guard.iter().find(|(b, _)| *b == v1);
        assert!(miss.is_none(), "字节变了（或被清）就该重新 parse");
    }
}
