//! 机型目录：机型 + 品牌 + 禁区。对应 mkppanel 那个「机型目录」页。
//!
//! # 一个机型 = 一个文件
//!
//! `presets/machines/A1.toml` 里有那台机器的全部：元信息、`[dimensions]` 全族、
//! 以及 `[[versions]]` 列表。**「加一个版本」就是往那个文件里加一个 `[[versions]]` 块** ——
//! 这就是之前问「有位置给我加吗」时答不出来的那个位置。
//!
//! # 为什么每个机型都拖着一份 `DocumentMut`
//!
//! 因为往返保真（见模块头）。下面那些 `pub` 字段是**只读视图**，方便界面取数；
//! 真正的真相是 `doc`。写回时输出 `doc.to_string()`，没改过就逐字节等于原文。
//!
//! 反过来做（从只读字段重新序列化）会丢掉两样东西，而且都是静默的：
//! 我没建模的字段（`[dimensions.calibration]` 那十来个标定点在这一轮就没建模），
//! 以及原文的排版。前者是数据损坏，后者让 diff 变成一片红。

use postprocess::diag::messages;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml_edit::DocumentMut;

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;

use super::literal_str;

/// 品牌。`presets/brands.toml` 里的 `[[brands]]`。
///
/// 带 serde：**新世界 catalog 的 definition 直接复用这份类型**（两端共用一份契约，
/// 不另造一套镜像结构）——TOML 解析仍是手写的，serde 只服务 JSON。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Brand {
    pub id: String,
    pub name: String,
    /// 英文显示名（2026-10-27 双语数据）。空 = 回落 `name`
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "nameEn")]
    pub name_en: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
}

/// 一个版本。字段与 mkppanel 版本卡上那几格一一对应。
///
/// **`presetFile` 已退休**（G-2）：产物文件名由命名规则（机型 id + 版本 id 小写）算出，
/// 不让 TOML 指挥程序去找文件（Task 12 清债）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineVersion {
    pub id: String,
    pub name: String,
    /// 英文显示名（2026-10-27 双语数据）。空 = 回落 `name`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    /// 繁體显示名（2026-10-31 多语言数据）。空 = 回落 `name`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_tw: Option<String>,
    /// 日文显示名（2026-10-31 多语言数据）。空 = 回落 `name`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_ja: Option<String>,
    #[serde(default)]
    pub recommended_bundle: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    /// 英文角标。空 = 回落 `tag`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_en: Option<String>,
    /// 繁體角标。空 = 回落 `tag`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_tw: Option<String>,
    /// 日文角标。空 = 回落 `tag`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_ja: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// 英文说明。空 = 回落 `description`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_en: Option<String>,
    /// 繁體说明。空 = 回落 `description`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_tw: Option<String>,
    /// 日文说明。空 = 回落 `description`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_ja: Option<String>,
    /// **模型地址**（http(s) URL）。工作台版本描述区录入，客户端详情卡显示为可点击蓝色链接。
    /// 没写就不出键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_url: Option<String>,
    /// **描述图片**（资产库 assetId 列表）。图片字节仍由 `assets.toml` + `assets/**` 管理，
    /// 这里只存引用；空数组不落键。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub description_images: Vec<String>,
    /// **备注**（客户端副标题用它）。可空；清空 = 删键。
    ///
    /// 2026-10-07 作者定：客户端预设列表的副标题不要路径、改显示这一句 ——
    /// 「默认下载的用工作台写的，用户改了之后更新不覆盖（除非删了重新下载）」。
    /// 它是版本的属性，所以住机型文件、随发布链走。
    ///
    /// ★ `skip_serializing_if`：没写就不出键 —— catalog / 机型文件的形状与加这一格之前
    /// 逐字节相同（`embedded_matches_rebuild` 不用重出）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remark: Option<String>,
    /// **这一版专属的外观图**（资产 id）。**缺 = 回落机型图**（不是"没图"）。
    ///
    /// 2026-10-03（作者定层级：品牌图 / 机型图 / 版本图，版本缺则回落机型）：
    /// 「标准版」与「快拆版」是同一台机器下的两个版本实体，各自可以有各自的图。
    /// 这与 [`Machine::image_variant`] 是两件事 —— 那个是**硬件外观变体**（装了快拆件），
    /// 不与版本混。
    #[serde(default)]
    pub image: Option<String>,
    /// **哪几册译文跟着这份中文一起过期了**（2026-11-14）。
    ///
    /// 与参数注册表那一格（`ParamDef::stale_translations`）同一条口径：中文一改、
    /// 那三册没跟着重写，就把它们登记进来（`nameEn` / `tagJa` / `descriptionTw` 这种）。
    /// 作者的问题原话：「我的一些改了多语言的中文的，怎么让 AI 知道我改了？」——
    /// 界面上看不出「英文还是旧中文的译本」，只能把它写成数据。
    ///
    /// - 登记与摘除都在 [`Machine::set_version_field`] 一处；
    /// - **空数组不落盘**（`skip_serializing_if`），老文件一个字节不变；
    /// - 客户端不读它，给工作台标格与 `npm run translations:todo` 出待办用。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_translations: Vec<String>,
}

impl MachineVersion {
    /// 中文改了、那几册没跟着改 ⇒ 登记为过期（口径同 `ParamDef::mark_translations_stale`）。
    ///
    /// 三条边界都是刻意的：
    /// - 中文**没变** ⇒ 一册都不欠账（点开又关掉不该留痕）；
    /// - 译文**这一笔同时被重写**了 ⇒ 不是欠账（正在补）；
    /// - 那一册本来**就是空的** ⇒ 不登记：空 = 回落中文，那是既定行为，不是待办。
    fn mark_translations_stale(&mut self, before: &MachineVersion) {
        let pairs: [(bool, &Option<String>, &Option<String>, &str); 9] = [
            (
                self.name != before.name,
                &self.name_en,
                &before.name_en,
                "nameEn",
            ),
            (
                self.name != before.name,
                &self.name_tw,
                &before.name_tw,
                "nameTw",
            ),
            (
                self.name != before.name,
                &self.name_ja,
                &before.name_ja,
                "nameJa",
            ),
            (
                self.tag != before.tag,
                &self.tag_en,
                &before.tag_en,
                "tagEn",
            ),
            (
                self.tag != before.tag,
                &self.tag_tw,
                &before.tag_tw,
                "tagTw",
            ),
            (
                self.tag != before.tag,
                &self.tag_ja,
                &before.tag_ja,
                "tagJa",
            ),
            (
                self.description != before.description,
                &self.description_en,
                &before.description_en,
                "descriptionEn",
            ),
            (
                self.description != before.description,
                &self.description_tw,
                &before.description_tw,
                "descriptionTw",
            ),
            (
                self.description != before.description,
                &self.description_ja,
                &before.description_ja,
                "descriptionJa",
            ),
        ];
        for (changed, now, old, key) in pairs {
            if !changed || now != old {
                continue;
            }
            let had = old.as_deref().map(str::trim).is_some_and(|s| !s.is_empty());
            if !had || self.stale_translations.iter().any(|x| x == key) {
                continue;
            }
            self.stale_translations.push(key.to_owned());
        }
    }

    /// 这一册**被重写了** ⇒ 摘掉欠账（不分值有没有变：写过就算补过）。
    fn clear_stale(&mut self, key: &str) {
        self.stale_translations.retain(|x| x != key);
    }
}

/// 一块禁区 —— 一串点围成的多边形
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub points: Vec<(f64, f64)>,
}

/// 可打印区在板轮廓坐标里的位置（mm）。**归 [`Plate`] 所有** ——
/// 机型 `[dimensions].bedSize` 是涂胶 / 运动口径（A1 记的是 260×255），
/// 真可打印区是这里（256×256）。塔地图必须活在可打印区里。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlateFrame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// 一块打印板。**独立于机型的实体**：机型只引用 id（[`Machine::plate_ids`]），
/// 几何住在这里。数据源 = `presets/plates/*.toml`（一板一文件，与 `machines/*.toml` 同构）。
///
/// 坐标是板件自身的毫米：原点在板的**后缘左角**（y 向下指前缘）。`path` 含卡舌与把手，
/// 孔洞子路径靠 evenodd 镂空；`body_path` 是不含卡舌 / 把手的板身。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plate {
    /// 稳定主键（`single-latch-256` / `dual-latch-180`）。机型的 `plateIds` 指向它
    pub id: String,
    /// 给人看的名字（`单卡舌 256`）
    pub name: String,
    /// 板件外轮廓宽（viewBox 宽）
    pub w: f64,
    /// 板件外轮廓深（viewBox 高）
    pub d: f64,
    pub frame: PlateFrame,
    /// 板身路径（不含卡舌 / 把手）
    pub body_path: String,
    /// 完整外轮廓（含卡舌 / 把手）
    pub path: String,
}

/* ---------- 机型尺寸：`[dimensions]` 全族 ----------
 *
 * 这一族字段的读者是客户端预设页（它要画床身、禁区与校准点）与工作台的尺寸页。
 * 字段名与外层契约 `src/api/contract.ts` 的 `MachineDimensions` **一一对应**，
 * 所以序列化时 `camelCase` 一开就直接对得上，中间不需要再翻译一层。
 *
 * 为什么现在才建模：早先只问「有没有 `[dimensions]`」（占位机型整台跳过），
 * 字段本身一直躺在 `doc` 里没丢。这一轮客户端要显示，就得逐格定死 ——
 * 上游那里是 `map[string]any`，叶子名字都不保证，定死后少一格就编译不过。
 */

/// 床身尺寸，mm
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedSize {
    pub width: f64,
    pub depth: f64,
}

/// 喷头可达范围，mm
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementRange {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
    pub max_z: f64,
}

/// 可涂胶范围 + 擦料点的 X 坐标
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueArea {
    pub glue_min_x: f64,
    pub glue_max_x: f64,
    pub glue_min_y: f64,
    pub glue_max_y: f64,
    pub wipe_x: f64,
}

/// 校准时笔尖要走的那几个点
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationPoints {
    pub l_shape_base_x: f64,
    pub l_shape_base_y: f64,
    pub x_line_x: f64,
    pub x_line_y: f64,
    pub x_line_y_end: f64,
    pub y_line_x: f64,
    pub y_line_x_end: f64,
    pub y_line_y: f64,
    pub z_start_x: f64,
    pub z_start_y: f64,
}

/// 机型标记
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineFlags {
    /// G-code 里用来认机型的那行注释
    pub gcode_marker: String,
    pub has_second_fan: bool,
}

/// 一台机型的尺寸。**挂在机型上而不是版本上** —— 换快拆件不会改床身尺寸。
///
/// `Machine::dimensions` 为 `None` = 这台机型还没有 `[dimensions]`（占位机型），
/// 与 [`Machine::has_dimensions`] 同一件事的两种表达：前者只在要显示时用，
/// 后者被工作台的交付可达性判断用了二十来处（保留是为了不让那一片跟着改）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dimensions {
    pub bed_size: BedSize,
    pub movement_range: MovementRange,
    pub glue_area: GlueArea,
    pub calibration: CalibrationPoints,
    /// 边缘留白，mm
    pub edge_zone: f64,
    pub flags: MachineFlags,
}

impl Dimensions {
    /// **这一笔改了哪几个数**（2026-11-02，给写盘日志用）。
    ///
    /// 整张 `[dimensions]` 是一次提交（六组二十来个数），逐格手写对比迟早漏一格 ——
    /// 所以扫全表。
    pub fn summary(&self, before: &Dimensions) -> Vec<crate::logfmt::FieldChange> {
        use crate::logfmt::{note, note_bool};

        let mut out: Vec<crate::logfmt::FieldChange> = Vec::new();
        note(
            &mut out,
            "bedSize.width",
            before.bed_size.width,
            self.bed_size.width,
        );
        note(
            &mut out,
            "bedSize.depth",
            before.bed_size.depth,
            self.bed_size.depth,
        );
        note(&mut out, "edgeZone", before.edge_zone, self.edge_zone);
        let (a, b) = (&before.movement_range, &self.movement_range);
        note(&mut out, "movementRange.minX", a.min_x, b.min_x);
        note(&mut out, "movementRange.maxX", a.max_x, b.max_x);
        note(&mut out, "movementRange.minY", a.min_y, b.min_y);
        note(&mut out, "movementRange.maxY", a.max_y, b.max_y);
        note(&mut out, "movementRange.maxZ", a.max_z, b.max_z);
        let (a, b) = (&before.glue_area, &self.glue_area);
        note(&mut out, "glueArea.glueMinX", a.glue_min_x, b.glue_min_x);
        note(&mut out, "glueArea.glueMaxX", a.glue_max_x, b.glue_max_x);
        note(&mut out, "glueArea.glueMinY", a.glue_min_y, b.glue_min_y);
        note(&mut out, "glueArea.glueMaxY", a.glue_max_y, b.glue_max_y);
        note(&mut out, "glueArea.wipeX", a.wipe_x, b.wipe_x);
        let (a, b) = (&before.calibration, &self.calibration);
        note(
            &mut out,
            "calibration.lShapeBaseX",
            a.l_shape_base_x,
            b.l_shape_base_x,
        );
        note(
            &mut out,
            "calibration.lShapeBaseY",
            a.l_shape_base_y,
            b.l_shape_base_y,
        );
        note(&mut out, "calibration.xLineX", a.x_line_x, b.x_line_x);
        note(&mut out, "calibration.xLineY", a.x_line_y, b.x_line_y);
        note(
            &mut out,
            "calibration.xLineYEnd",
            a.x_line_y_end,
            b.x_line_y_end,
        );
        note(&mut out, "calibration.yLineX", a.y_line_x, b.y_line_x);
        note(
            &mut out,
            "calibration.yLineXEnd",
            a.y_line_x_end,
            b.y_line_x_end,
        );
        note(&mut out, "calibration.yLineY", a.y_line_y, b.y_line_y);
        note(&mut out, "calibration.zStartX", a.z_start_x, b.z_start_x);
        note(&mut out, "calibration.zStartY", a.z_start_y, b.z_start_y);
        note(
            &mut out,
            "flags.gcodeMarker",
            &before.flags.gcode_marker,
            &self.flags.gcode_marker,
        );
        note_bool(
            &mut out,
            "flags.hasSecondFan",
            before.flags.has_second_fan,
            self.flags.has_second_fan,
        );
        out
    }

    /// **剔全零的可选组**（2026-10-03，作者照旧面板移植）。
    ///
    /// `bedSize` 与 `edgeZone` 恒留（前者是这台机器有没有床身的唯一凭据，后者是 0 也
    /// 是个有意义的"不要留白"）；其余四组**全零就整组不写** —— 一屏 `0.0` 会让
    /// 「没配」与「配成全零」分不清，而后者是一种写坏了的现场。
    ///
    /// 旧面板 `stripEmptyGroups` 是同一口径（那是前端做的；这里搬到后端，因为
    /// **写盘口径只能有一份**，前端那颗只是为了少发几个字节），判据在
    /// `removing_all_zero_optional_groups_keeps_only_bed_and_edge`。
    pub fn trimmed(self) -> TrimmedDimensions {
        let movement_zero = [
            self.movement_range.min_x,
            self.movement_range.max_x,
            self.movement_range.min_y,
            self.movement_range.max_y,
            self.movement_range.max_z,
        ]
        .iter()
        .all(|v| *v == 0.0);
        let glue_zero = [
            self.glue_area.glue_min_x,
            self.glue_area.glue_max_x,
            self.glue_area.glue_min_y,
            self.glue_area.glue_max_y,
            self.glue_area.wipe_x,
        ]
        .iter()
        .all(|v| *v == 0.0);
        let cal_zero = [
            self.calibration.l_shape_base_x,
            self.calibration.l_shape_base_y,
            self.calibration.x_line_x,
            self.calibration.x_line_y,
            self.calibration.x_line_y_end,
            self.calibration.y_line_x,
            self.calibration.y_line_x_end,
            self.calibration.y_line_y,
            self.calibration.z_start_x,
            self.calibration.z_start_y,
        ]
        .iter()
        .all(|v| *v == 0.0);
        let flags_zero = self.flags.gcode_marker.trim().is_empty() && !self.flags.has_second_fan;

        TrimmedDimensions {
            bed_size: self.bed_size,
            edge_zone: self.edge_zone,
            movement_range: (!movement_zero).then_some(self.movement_range),
            glue_area: (!glue_zero).then_some(self.glue_area),
            calibration: (!cal_zero).then_some(self.calibration),
            flags: (!flags_zero).then_some(self.flags),
        }
    }

    /// 六格都是**有限数**（拒 NaN / ±Inf）。
    ///
    /// 为什么在数据层拦：`f64` 从 IPC 过来时 JSON 允许 `NaN`（我们这边 `serde_json`
    /// 默认就收），写进 TOML 会变成一个 `nan` 字面量 —— 之后**每一次读都失败**，
    /// 而现场（谁写的）已经没了。
    pub fn check_finite(&self) -> Result<(), AppError> {
        let nums: [(&str, f64); 19] = [
            ("bedSize.width", self.bed_size.width),
            ("bedSize.depth", self.bed_size.depth),
            ("edgeZone", self.edge_zone),
            ("movementRange.minX", self.movement_range.min_x),
            ("movementRange.maxX", self.movement_range.max_x),
            ("movementRange.minY", self.movement_range.min_y),
            ("movementRange.maxY", self.movement_range.max_y),
            ("movementRange.maxZ", self.movement_range.max_z),
            ("glueArea.glueMinX", self.glue_area.glue_min_x),
            ("glueArea.glueMaxX", self.glue_area.glue_max_x),
            ("glueArea.glueMinY", self.glue_area.glue_min_y),
            ("glueArea.glueMaxY", self.glue_area.glue_max_y),
            ("glueArea.wipeX", self.glue_area.wipe_x),
            ("calibration.lShapeBaseX", self.calibration.l_shape_base_x),
            ("calibration.lShapeBaseY", self.calibration.l_shape_base_y),
            ("calibration.xLineX", self.calibration.x_line_x),
            ("calibration.zStartX", self.calibration.z_start_x),
            ("calibration.zStartY", self.calibration.z_start_y),
            ("flags.hasSecondFan", 0.0),
        ];
        for (name, v) in nums {
            if !v.is_finite() {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.presetdata.catalog.227",
                    &[("name", name)],
                )));
            }
        }
        // 写成「是否为正」的白名单而不是 `!(x > 0.0)`：后者在 NaN 上语义绕
        // （clippy 也拦），而这里要的正是"必须是个正数，NaN 不算"
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(self.bed_size.width) || !positive(self.bed_size.depth) {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.228",
                &[],
            )));
        }
        Ok(())
    }
}

/// [`Dimensions::trimmed`] 的产物：可选组是 `Option`，`None` = **这一组是空的**。
///
/// # `None` 不等于"子表不写"（2026-10-03 实测撞出来的）
///
/// 本仓的 `load_dimensions` 是**全有或全无**：`[dimensions]` 在，六个子表就都得在，
/// 缺一个是 `Corrupted`（写坏了的现场要报，不能当成"没配"）。所以"剔掉全零组"
/// 在这里的正确读法是 —— **写一组 0**（`movementRange = { maxX = 0.0, … }`），
/// 而不是把子表从文件里删掉：删掉之后这个文件下次读就报错了。
///
/// 旧面板的 `stripEmptyGroups` 是在 JSON 上做的，那边缺字段是合法的
/// （读出来就是 undefined）。搬到 TOML 这边必须按这边的口径落地。
#[derive(Debug, Clone, PartialEq)]
pub struct TrimmedDimensions {
    pub bed_size: BedSize,
    pub edge_zone: f64,
    /// `None` = 这一组全是 0（写一组零值，不删子表）
    pub movement_range: Option<MovementRange>,
    pub glue_area: Option<GlueArea>,
    pub calibration: Option<CalibrationPoints>,
    /// `None` = 没有 gcode 标记也没有第二风扇（`false` / 空串）
    pub flags: Option<MachineFlags>,
}

impl TrimmedDimensions {
    /// 六组按**固定顺序**写成一个 `[dimensions]` 表。
    ///
    /// 顺序写死（bedSize → movementRange → edgeZone → glueArea → calibration → flags）
    /// 而不是照读进来的顺序：新建的机型没有旧顺序可依，两份文件也没有理由长得不一样。
    ///
    /// 六组**一个不少**（见上面那段）：可选组为 `None` 时写该组的零值。
    pub fn to_table(&self) -> toml_edit::Table {
        let mut t = toml_edit::Table::new();

        let mut bed = toml_edit::Table::new();
        bed["depth"] = toml_edit::value(self.bed_size.depth);
        bed["width"] = toml_edit::value(self.bed_size.width);
        t["bedSize"] = bed.into();

        let m = self.movement_range.clone().unwrap_or(MovementRange {
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
            max_z: 0.0,
        });
        let mut g = toml_edit::Table::new();
        g["maxX"] = toml_edit::value(m.max_x);
        g["maxY"] = toml_edit::value(m.max_y);
        g["maxZ"] = toml_edit::value(m.max_z);
        g["minX"] = toml_edit::value(m.min_x);
        g["minY"] = toml_edit::value(m.min_y);
        t["movementRange"] = g.into();

        t["edgeZone"] = toml_edit::value(self.edge_zone);

        let ga = self.glue_area.clone().unwrap_or(GlueArea {
            glue_min_x: 0.0,
            glue_max_x: 0.0,
            glue_min_y: 0.0,
            glue_max_y: 0.0,
            wipe_x: 0.0,
        });
        let mut s = toml_edit::Table::new();
        s["glueMaxX"] = toml_edit::value(ga.glue_max_x);
        s["glueMaxY"] = toml_edit::value(ga.glue_max_y);
        s["glueMinX"] = toml_edit::value(ga.glue_min_x);
        s["glueMinY"] = toml_edit::value(ga.glue_min_y);
        s["wipeX"] = toml_edit::value(ga.wipe_x);
        t["glueArea"] = s.into();

        let c = self.calibration.clone().unwrap_or(CalibrationPoints {
            l_shape_base_x: 0.0,
            l_shape_base_y: 0.0,
            x_line_x: 0.0,
            x_line_y: 0.0,
            x_line_y_end: 0.0,
            y_line_x: 0.0,
            y_line_x_end: 0.0,
            y_line_y: 0.0,
            z_start_x: 0.0,
            z_start_y: 0.0,
        });
        let mut s = toml_edit::Table::new();
        s["lShapeBaseX"] = toml_edit::value(c.l_shape_base_x);
        s["lShapeBaseY"] = toml_edit::value(c.l_shape_base_y);
        s["xLineX"] = toml_edit::value(c.x_line_x);
        s["xLineY"] = toml_edit::value(c.x_line_y);
        s["xLineYEnd"] = toml_edit::value(c.x_line_y_end);
        s["yLineX"] = toml_edit::value(c.y_line_x);
        s["yLineXEnd"] = toml_edit::value(c.y_line_x_end);
        s["yLineY"] = toml_edit::value(c.y_line_y);
        s["zStartX"] = toml_edit::value(c.z_start_x);
        s["zStartY"] = toml_edit::value(c.z_start_y);
        t["calibration"] = s.into();

        let f = self.flags.clone().unwrap_or(MachineFlags {
            gcode_marker: String::new(),
            has_second_fan: false,
        });
        let mut s = toml_edit::Table::new();
        s["gcodeMarker"] = literal_str(f.gcode_marker.trim());
        s["hasSecondFan"] = toml_edit::value(f.has_second_fan);
        t["flags"] = s.into();

        t
    }
}

/// 版本身上可以改的那几格。
///
/// **用枚举而不是字符串字段名**：字符串会把「改一个不存在的字段」推到运行时，
/// 而且 IPC 边界上一个拼错的名字会静默变成"什么都没改"。枚举让它在反序列化就失败。
///
/// `id` **不在这里** —— 改 ID 等于删一个再加一个（引用会跟着断），风险不同，单独做
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionField {
    Name,
    /// 英文显示名（2026-10-27 双语数据）。可空
    NameEn,
    /// 繁體显示名。可空
    NameTw,
    /// 日文显示名。可空
    NameJa,
    RecommendedBundle,
    Tag,
    /// 英文角标。可空
    TagEn,
    /// 繁體角标。可空
    TagTw,
    /// 日文角标。可空
    TagJa,
    Description,
    /// 英文说明。可空
    DescriptionEn,
    /// 繁體说明。可空
    DescriptionTw,
    /// 日文说明。可空
    DescriptionJa,
    /// **模型地址**（http(s) URL）。可空
    DescriptionUrl,
    /// **描述图片**（资产 id 数组，工作台以 JSON 数组字符串提交）。可空
    DescriptionImages,
    /// **备注**（客户端副标题）。可空
    Remark,
    /// 这一版专属的外观图（资产 id）。空 = 回落机型图 —— 允许清空
    Image,
}

impl VersionField {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::NameEn => "nameEn",
            Self::NameTw => "nameTw",
            Self::NameJa => "nameJa",
            Self::RecommendedBundle => "recommendedBundle",
            Self::Image => "image",
            Self::Tag => "tag",
            Self::TagEn => "tagEn",
            Self::TagTw => "tagTw",
            Self::TagJa => "tagJa",
            Self::Description => "description",
            Self::DescriptionEn => "descriptionEn",
            Self::DescriptionTw => "descriptionTw",
            Self::DescriptionJa => "descriptionJa",
            Self::DescriptionUrl => "descriptionUrl",
            Self::DescriptionImages => "descriptionImages",
            Self::Remark => "remark",
        }
    }

    /// 哪几格**不许清空**。`name` 是给人看的唯一标识，空了之后版本卡上只剩一个 ID
    fn required(self) -> bool {
        matches!(self, Self::Name)
    }
}

/// 机型身上可以改的那几格。`id` 不在这里（它是文件名）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MachineField {
    Display,
    Brand,
    Name,
    Image,
    /// 第二个图位（快拆版外观图）。见 [`Machine::image_variant`]
    ImageVariant,
    Icon,
    /// 启用 / 停用。**唯一的布尔格**：`value` 传 `"false"` 表示停用，
    /// 其余（含 `None` / `""`）都是启用；启用就删键，不在文件里留一行 `true`。
    Enabled,
}

impl MachineField {
    pub fn key(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::Brand => "brand",
            Self::Name => "name",
            Self::Image => "image",
            Self::ImageVariant => "imageVariant",
            Self::Icon => "icon",
            Self::Enabled => "enabled",
        }
    }

    fn required(self) -> bool {
        matches!(self, Self::Display | Self::Brand)
    }
}

/// 品牌身上可以改的那几格。`id` 不在这里（它是身份 —— 改了要连带动机型里的引用，
/// 与机型 id 同一类事，那一刀不在这一片）。
///
/// 2026-10-03（作者：「品牌也要像机型一样能编辑 —— 品牌图、显示名，不管客户端
/// 消不消费都提供」）：品牌从"一个只在机型下拉里出现的字符串"升成一等条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrandField {
    /// 显示名（对着人读的那个：`拓竹 (Bambu Lab)`）
    Name,
    /// 英文显示名（2026-10-27 双语数据）。可空
    NameEn,
    /// 品牌图 = **资产 id**（不是文件名）。清空 = 删键 —— 消费侧回落内置字标
    Logo,
}

impl BrandField {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::NameEn => "nameEn",
            Self::Logo => "logo",
        }
    }

    /// 哪几格**不许清空**：显示名空了之后品牌卡上只剩一个 id
    fn required(self) -> bool {
        matches!(self, Self::Name)
    }
}

/// 一台机型。`pub` 字段是只读视图，写回看 [`Machine::to_toml`]
pub struct Machine {
    pub id: String,
    /// 界面上显示的名字。实测有机型的 `name` 是空串而 `display` 才是人看的
    pub display: String,
    pub name: String,
    pub brand: String,
    pub default_bundle: Option<String>,
    /// 外部别名（`A1C` / `A1F` 这种）。**不许与任何机型 ID 相撞**
    pub external_aliases: Vec<String>,
    pub image: Option<String>,
    /// **第二个图位**：同一台机器「装了快拆件」那张外观图（`a1_mini-variant-image`）。
    /// 客户端在**选到版本这一级**时显示它，缺则回落 `image`。
    ///
    /// 2026-10-03 之前这条关系只活在客户端的 `heroArt.ts` 显式表里 —— 数据侧看不见、
    /// 工作台换不掉，而台账里那张图谁都不引用。第二刀把它收进机型文件：
    /// 「这台机器有两张图」是机型自己的事，不是界面的事。
    pub image_variant: Option<String>,
    pub icon: Option<String>,
    /// **这台机型现在给不给客户端**（2026-10-30 作者：停用的机型客户端不显示、
    /// 后处理也拒绝）。`false` 才在文件里写 `enabled = false` —— **缺键 = 启用**，
    /// 与其它几格"空着 = 没填过"同一口径（启用是常态，不该让每个文件都写一行）。
    ///
    /// 落地点只有两处：`runtime::catalog::collect` 跳过它（机型与它的预设文件都
    /// 不进目录）、`hook` 拒绝（目录里没有这台 ⇒ 这一趟不跑）。**不是删除** ——
    /// 源文件照留，`bundles.toml` / `param_registry.toml` 的引用一个都不用动。
    pub enabled: bool,
    /// 这台机型能用的打印板（`presets/plates/*.toml` 的 id）。空 = 没有板规格
    /// （塔地图那一层不出，画布退回圆角矩形）。**只持引用，不持几何** —— 几何归 [`Plate`]。
    pub plate_ids: Vec<String>,
    /// 默认用哪一块板（塔地图按它选）。`None` = 没指定（有 `plate_ids` 时取第一块兜底由消费侧决定）
    pub default_plate_id: Option<String>,
    /// 机型文件里有没有 `[dimensions]`。**占位机型整台跳过**（工作台的交付可达性用它）
    pub has_dimensions: bool,
    /// `[dimensions]` 的逐格视图。`None` = 这台机型还没有那一节。
    ///
    /// **与 [`Machine::has_dimensions`] 是同一件事**，两处都在 [`load_machines`] 里一次读出
    /// （构造点只有那一个与 `add_machine`），所以不会各说各话。保留布尔那份是因为
    /// 工作台的交付可达性判据用了它二十来处 —— 那一片不该为客户端加一个字段而跟着改。
    pub dimensions: Option<Dimensions>,
    pub versions: Vec<MachineVersion>,
    doc: DocumentMut,
    file: PathBuf,
}

impl std::fmt::Debug for Machine {
    /// 手写：`DocumentMut` 打出来是整个文件，一条日志能糊满屏
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Machine")
            .field("id", &self.id)
            .field("display", &self.display)
            .field("versions", &self.versions.len())
            .field("has_dimensions", &self.has_dimensions)
            .finish()
    }
}

impl Machine {
    /// 写回用的文本。**没改过就逐字节等于读进来那份**
    pub fn to_toml(&self) -> String {
        self.doc.to_string()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// 加一个版本。**只往文件里插一个 `[[versions]]` 块，别处一个字节不动。**
    ///
    /// 这就是「加一个新版本怎么加」那个问题的答案所在：
    /// 一个版本 = 机型文件里的一个 `[[versions]]` 块。
    ///
    /// 五个字段里只要 `id` 与 `name` —— 其余（recommendedBundle / tag / description）
    /// **留空不写**，而不是写成空串：
    /// 空串会在界面上显示成"已经填过但填了个空"，和"还没填"是两件事。
    pub fn add_version(&mut self, id: &str, name: &str) -> Result<(), AppError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.229",
                &[],
            )));
        }
        let id = validate_new_version_id(self, id)?;
        Self::append_version(
            &mut self.doc,
            &self.file,
            &mut self.versions,
            &id,
            name,
            None,
            None,
            None,
        )
    }

    /// **复制已有版本**（b05 Task 14.3 / doc §4.3 第 2–5 步）：新版本除了 `id` 与
    /// `name`，其余各格与模板**逐格相同**（套餐指向、三册译名、角标、说明、备注、版图）——
    /// 「沿用一份，再只改想改的」。
    ///
    /// 两条**刻意不做**：
    /// - **不复制参数源状态** —— 新版本默认「待补」（`hasRecipe` 14.4 呈现它）；
    /// - **不碰参数正文** —— doc 第 5 步「只写版本定义」，参数正文是 14.5 的
    ///   独立动作（`wb_copy_recipe`）。两步分离让每次写都只落一个文件，
    ///   不需要 16.2 的跨文件事务。
    ///
    /// `tag` / `description` 传 `Some` 就是改写模板那两格；传 `None` 沿用。
    pub fn copy_version(
        &mut self,
        template_id: &str,
        new_id: &str,
        name: &str,
        tag: Option<&str>,
        description: Option<&str>,
    ) -> Result<(), AppError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.230",
                &[],
            )));
        }
        let template = self
            .versions
            .iter()
            .find(|v| v.id == template_id)
            .cloned()
            .ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.presetdata.catalog.231",
                    &[("template_id", template_id)],
                ))
            })?;
        let new_id = validate_new_version_id(self, new_id)?;
        Self::append_version(
            &mut self.doc,
            &self.file,
            &mut self.versions,
            &new_id,
            name,
            Some(&template),
            tag,
            description,
        )
    }

    /// 建一个 `[[versions]]` 块并同步内存清单。`add_version` 与 `copy_version` 共用，
    /// 免得两条路分岔（谁忘了同步 `self.versions` 都会让界面上少一行）。
    ///
    /// **`template` 决定这一版带多少格**：`None` = 空壳，除 `id` 与 `name` 外一个键都不写；
    /// `Some` = 其余各格整份沿用。`tag` / `description` 是调用方的改写（`None` = 沿用）。
    #[allow(clippy::too_many_arguments)]
    fn append_version(
        doc: &mut toml_edit::DocumentMut,
        file: &Path,
        versions: &mut Vec<MachineVersion>,
        id: &str,
        name: &str,
        template: Option<&MachineVersion>,
        tag: Option<&str>,
        description: Option<&str>,
    ) -> Result<(), AppError> {
        /// 文本格：**空串 = 没写**（空串会被读成"填过，填了个空"）
        fn put(t: &mut toml_edit::Table, key: &str, v: Option<&str>) {
            if let Some(s) = v.map(str::trim).filter(|s| !s.is_empty()) {
                t[key] = literal_str(s);
            }
        }
        /// 调用方给的覆盖优先；`Some("")` = 明确不要这一格，不是"沿用"。
        fn pick(given: Option<&str>, fallback: Option<&str>) -> Option<String> {
            match given {
                Some(s) => Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_owned),
                None => fallback.map(str::to_owned),
            }
        }

        let mut t = toml_edit::Table::new();
        t["id"] = literal_str(id);
        t["name"] = literal_str(name);
        put(
            &mut t,
            "nameEn",
            template.and_then(|v| v.name_en.as_deref()),
        );
        put(
            &mut t,
            "nameTw",
            template.and_then(|v| v.name_tw.as_deref()),
        );
        put(
            &mut t,
            "nameJa",
            template.and_then(|v| v.name_ja.as_deref()),
        );
        put(
            &mut t,
            "tag",
            tag.or_else(|| template.and_then(|v| v.tag.as_deref())),
        );
        put(&mut t, "tagEn", template.and_then(|v| v.tag_en.as_deref()));
        put(&mut t, "tagTw", template.and_then(|v| v.tag_tw.as_deref()));
        put(&mut t, "tagJa", template.and_then(|v| v.tag_ja.as_deref()));
        put(
            &mut t,
            "description",
            description.or_else(|| template.and_then(|v| v.description.as_deref())),
        );
        put(
            &mut t,
            "descriptionEn",
            template.and_then(|v| v.description_en.as_deref()),
        );
        put(
            &mut t,
            "descriptionTw",
            template.and_then(|v| v.description_tw.as_deref()),
        );
        put(
            &mut t,
            "descriptionJa",
            template.and_then(|v| v.description_ja.as_deref()),
        );
        put(&mut t, "remark", template.and_then(|v| v.remark.as_deref()));
        put(&mut t, "image", template.and_then(|v| v.image.as_deref()));
        put(
            &mut t,
            "recommendedBundle",
            template.and_then(|v| v.recommended_bundle.as_deref()),
        );

        // `versions` 可能整个不存在（一个版本都没有的机型）
        let entry = doc
            .entry("versions")
            .or_insert(toml_edit::Item::ArrayOfTables(
                toml_edit::ArrayOfTables::new(),
            ));
        let arr = entry.as_array_of_tables_mut().ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.232",
                &[("v1", &file.display().to_string())],
            ))
        })?;
        arr.push(t);

        versions.push(match template {
            None => MachineVersion {
                id: id.to_owned(),
                name: name.to_owned(),
                name_en: None,
                name_tw: None,
                name_ja: None,
                recommended_bundle: None,
                tag: None,
                tag_en: None,
                tag_tw: None,
                tag_ja: None,
                description: None,
                description_en: None,
                description_tw: None,
                description_ja: None,
                description_url: None,
                description_images: Vec::new(),
                // 空壳版本：备注空着（副标题回落路径）、不带图（回落机型图）
                remark: None,
                image: None,
                /* 新版本一册都不欠（没有旧译文可言）*/
                stale_translations: Vec::new(),
            },
            Some(v) => MachineVersion {
                id: id.to_owned(),
                name: name.to_owned(),
                tag: pick(tag, v.tag.as_deref()),
                description: pick(description, v.description.as_deref()),
                /* 抄的是译文正文，**不抄欠账**：那些待办说的是模板那一份的旧中文 */
                stale_translations: Vec::new(),
                ..v.clone()
            },
        });
        Ok(())
    }

    /// 删掉一个版本。
    ///
    /// # 这一条的风险和前两条都不同
    ///
    /// 加版本最坏是排版乱、加机型最坏是覆盖文件 —— 都在**这一个文件**里。
    /// 删版本的坏处会**跨文件**：`param_registry.toml` 的 `[params.machineVariants]`
    /// 里可能有 `{机型}:{版本}` 这样的键，删掉版本之后它们就成了指向不存在对象的孤儿。
    /// 那种损坏不会立刻报错，而是很久以后以「某台机器的某个参数莫名其妙不生效」出现。
    ///
    /// 所以**查引用不在这里做** —— 这一层只看得见机型文件。跨文件的那一半在
    /// [`super::Presets::orphans_if_version_removed`]，由调用方在删之前先问、并给人看。
    ///
    /// 「删掉最后一个版本」**允许**：零版本机型是合法的中间状态（刚建出来的机型就是）。
    /// 它在生成那一步会被判为阻断，那一层已有判据 —— 在这里拦住等于把一个可恢复的状态说成非法
    pub fn remove_version(&mut self, id: &str) -> Result<(), AppError> {
        let id = id.trim();
        let at = self
            .versions
            .iter()
            .position(|v| v.id == id)
            .ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.presetdata.catalog.233",
                    &[("v1", &self.id.to_string()), ("id", id)],
                ))
            })?;

        let file = self.file.display().to_string();
        let mem = self.versions.len();
        let arr = self
            .doc
            .get_mut("versions")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
            .ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.234",
                    &[("file", &file.to_string())],
                ))
            })?;
        // 文件里的顺序与 `self.versions` 一致（两者来自同一次解析），所以下标通用。
        // 不在 arr 里按 id 再找一遍是刻意的：两处各查一次就有两个答案的可能
        if at >= arr.len() {
            return Err(AppError::corrupted(messages::text(
                "ui.presetdata.catalog.235",
                &[
                    ("file", &file.to_string()),
                    ("mem", &mem.to_string()),
                    ("v1", &arr.len().to_string()),
                ],
            )));
        }
        arr.remove(at);
        self.versions.remove(at);
        Ok(())
    }

    /// 改一个版本的 id（**主键**）。只动 `[[versions]]` 那一块里的 `id` 一格。
    ///
    /// # 为什么单开一条，不并进 [`Self::set_version_field`]
    ///
    /// 改 id 会**改主键**：`A1:FAST` 这样的键散在参数四张表、资产归属里，保存后
    /// 还要重算产物文件名。改一格值（`name` / `tag`）只影响这个文件一处。
    /// 两件事的风险不同，所以跨文件的编排在
    /// [`super::Presets::rename_version_uid`]，这一层只管机型文件。
    ///
    /// 校验复用 [`validate_new_version_id`] 的三条口径（非空 / 字符集 / 机型内唯一），
    /// 但**要排除自己** —— 直接调它会把「改成同一个 id」判成重名。
    pub fn rename_version(&mut self, old_id: &str, new_id: &str) -> Result<(), AppError> {
        let old_id = old_id.trim();
        let at = self
            .versions
            .iter()
            .position(|v| v.id == old_id)
            .ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.presetdata.catalog.233",
                    &[("v1", &self.id.to_string()), ("id", old_id)],
                ))
            })?;

        let new_id = new_id.trim();
        if new_id.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.263",
                &[],
            )));
        }
        if !new_id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.264",
                &[],
            )));
        }
        if self
            .versions
            .iter()
            .any(|v| v.id == new_id && v.id != old_id)
        {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.265",
                &[("id", new_id)],
            )));
        }
        if new_id == old_id {
            return Ok(());
        }

        let file = self.file.display().to_string();
        let arr = self
            .doc
            .get_mut("versions")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
            .ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.234",
                    &[("file", &file.to_string())],
                ))
            })?;
        // 与 `remove_version` 同一条：文件里的顺序与 `self.versions` 一致，下标通用
        let n = arr.len();
        let t = arr.get_mut(at).ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.235",
                &[
                    ("file", &file.to_string()),
                    ("mem", &self.versions.len().to_string()),
                    ("v1", &n.to_string()),
                ],
            ))
        })?;
        // 引号风格与源文件保持一致（单引号，`literal_str`）
        t["id"] = literal_str(new_id);

        self.versions[at].id = new_id.to_owned();
        Ok(())
    }

    /// 改版本的一格。
    ///
    /// # 「清空」是删键，不是写空串
    ///
    /// 这是本条独有的决定，前两条都没碰到：`tag = ''` 和**没有 `tag` 这一行**
    /// 在界面上是两件事 —— 前者读成「填过，填了个空」，后者是「还没填」。
    /// 所以传 `None`（或空串）时把那个键**整行删掉**。
    ///
    /// 与之对称：`name` / `display` / `brand` 这几格**不许清空**，
    /// 空了之后卡片上只剩一个 ID，人就认不出它是什么了。
    pub fn set_version_field(
        &mut self,
        version: &str,
        field: VersionField,
        value: Option<&str>,
    ) -> Result<(), AppError> {
        let version = version.trim();
        let at = self
            .versions
            .iter()
            .position(|v| v.id == version)
            .ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.presetdata.catalog.236",
                    &[("v1", &self.id.to_string()), ("version", version)],
                ))
            })?;
        let val = value.map(str::trim).filter(|s| !s.is_empty());
        if val.is_none() && field.required() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.237",
                &[(
                    "v1",
                    match field {
                        VersionField::Name => "版本名称",
                        _ => field.key(),
                    },
                )],
            )));
        }
        /* 模型地址只收 http(s)：前端点击后用系统默认浏览器打开，别把任意 scheme 落进源 TOML */
        if field == VersionField::DescriptionUrl {
            if let Some(s) = val {
                if !s.starts_with("http://") && !s.starts_with("https://") {
                    return Err(AppError::invalid_argument(
                        "模型地址只支持 http:// 或 https:// 开头的链接",
                    ));
                }
            }
        }
        /* 描述图片是 assetId 数组：工作台以 JSON 数组字符串提交，先校验形状再写 TOML */
        let image_ids: Vec<String> = if field == VersionField::DescriptionImages {
            match val {
                Some(s) => {
                    let parsed: Vec<String> = serde_json::from_str(s).map_err(|e| {
                        AppError::invalid_argument(format!("描述图片须是资产 id 数组：{e}"))
                    })?;
                    parsed
                        .into_iter()
                        .map(|id| id.trim().to_owned())
                        .filter(|id| !id.is_empty())
                        .collect()
                }
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let after_text = match field {
            VersionField::DescriptionImages => {
                (!image_ids.is_empty()).then(|| image_ids.join(", "))
            }
            _ => val.map(str::to_owned),
        };

        let file = self.file.display().to_string();
        let arr = self
            .doc
            .get_mut("versions")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
            .ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.238",
                    &[("file", &file.to_string())],
                ))
            })?;
        let t = arr.get_mut(at).ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.239",
                &[("file", &file.to_string())],
            ))
        })?;
        if field == VersionField::DescriptionImages {
            if image_ids.is_empty() {
                t.remove(field.key());
            } else {
                let mut images = toml_edit::Array::new();
                for id in &image_ids {
                    images.push(id.as_str());
                }
                t[field.key()] = toml_edit::value(images);
            }
        } else {
            match val {
                Some(s) => t[field.key()] = literal_str(s),
                None => {
                    t.remove(field.key());
                }
            }
        }

        let v = &mut self.versions[at];
        /* 改前那一格（下面马上就被换掉了）—— 日志说的是"从多少变到多少" */
        let was = match field {
            VersionField::Name => Some(v.name.clone()),
            VersionField::NameEn => v.name_en.clone(),
            VersionField::NameTw => v.name_tw.clone(),
            VersionField::NameJa => v.name_ja.clone(),
            VersionField::RecommendedBundle => v.recommended_bundle.clone(),
            VersionField::Tag => v.tag.clone(),
            VersionField::TagEn => v.tag_en.clone(),
            VersionField::TagTw => v.tag_tw.clone(),
            VersionField::TagJa => v.tag_ja.clone(),
            VersionField::Description => v.description.clone(),
            VersionField::DescriptionEn => v.description_en.clone(),
            VersionField::DescriptionTw => v.description_tw.clone(),
            VersionField::DescriptionJa => v.description_ja.clone(),
            VersionField::DescriptionUrl => v.description_url.clone(),
            VersionField::DescriptionImages => {
                (!v.description_images.is_empty()).then(|| v.description_images.join(", "))
            }
            VersionField::Remark => v.remark.clone(),
            VersionField::Image => v.image.clone(),
        };
        let owned = val.map(str::to_owned);
        /* 改之前那一份（译文欠账要拿它比）—— `was` 只抄了那一格，不够 */
        let before = v.clone();
        match field {
            VersionField::Name => v.name = owned.unwrap_or_default(),
            VersionField::NameEn => v.name_en = owned,
            VersionField::NameTw => v.name_tw = owned,
            VersionField::NameJa => v.name_ja = owned,
            VersionField::RecommendedBundle => v.recommended_bundle = owned,
            VersionField::Tag => v.tag = owned,
            VersionField::TagEn => v.tag_en = owned,
            VersionField::TagTw => v.tag_tw = owned,
            VersionField::TagJa => v.tag_ja = owned,
            VersionField::Description => v.description = owned,
            VersionField::DescriptionEn => v.description_en = owned,
            VersionField::DescriptionTw => v.description_tw = owned,
            VersionField::DescriptionJa => v.description_ja = owned,
            VersionField::DescriptionUrl => v.description_url = owned,
            VersionField::DescriptionImages => v.description_images = image_ids,
            VersionField::Remark => v.remark = owned,
            VersionField::Image => v.image = owned,
        }
        /*
         * 译文欠账（2026-11-14）：
         *   写了**某一册译文** ⇒ 那一册不欠了（不管你写的是什么值）；
         *   写了**中文**（名称 / 标签 / 描述）⇒ 另外三册记成过期，除非这一笔同时改了它们。
         * 与参数注册表 `ParamDef::mark_translations_stale` 同一套判据。
         */
        if matches!(
            field,
            VersionField::NameEn
                | VersionField::NameTw
                | VersionField::NameJa
                | VersionField::TagEn
                | VersionField::TagTw
                | VersionField::TagJa
                | VersionField::DescriptionEn
                | VersionField::DescriptionTw
                | VersionField::DescriptionJa
        ) {
            v.clear_stale(field.key());
        } else {
            v.mark_translations_stale(&before);
        }
        /* 欠账表跟着这一格一起写回（空表 = 删键）*/
        if v.stale_translations.is_empty() {
            t.remove("staleTranslations");
        } else {
            let mut arr = toml_edit::Array::new();
            for key in &v.stale_translations {
                arr.push(key.as_str());
            }
            t["staleTranslations"] = toml_edit::value(arr);
        }
        log_field_change(
            "版本信息",
            &format!("{}/{}", self.id, version),
            field.key(),
            was.as_deref(),
            after_text.as_deref(),
        );
        Ok(())
    }

    /// **写整张 `[dimensions]`**（2026-10-03，作者照旧面板移植）。
    ///
    /// 这是"整节替换"而不是"改一格"：六个子表之间有内在关系（床身尺寸决定标定点走得到哪），
    /// 逐格改会让中间态漂在文件上。前端那份草稿改完一次提交。
    ///
    /// 两件事一起做：
    /// - **值面**：`self.dimensions` 换成新的、`has_dimensions` 跟着为真（两处必须同时改 ——
    ///   它们读的是同一件事，见字段注释）；
    /// - **文档面**：`[dimensions]` 整表替换成 [`TrimmedDimensions::to_table`] 那份。
    ///   替换（不是 merge）是故意的：**剔全零组**意味着"这一组从有到没有"，
    ///   merge 只会在旧表上叠键，全零组永远删不掉。
    ///
    /// 机型文件里 `[dimensions]` 之前的注释（`# 这台机器能用的打印板…`）在**上面一层**，
    /// 整表替换动不到它；表内部的注释按"整节替换"的口径走（旧面板同口径）。
    pub fn set_dimensions(&mut self, dims: Dimensions) -> Result<(), AppError> {
        dims.check_finite()?;
        /* 日志要"哪几个数变了"（文件面马上就被整表替换，之后问不到旧值） */
        if let Some(before) = &self.dimensions {
            let fields = dims.summary(before);
            if !fields.is_empty() {
                tracing::info!(
                    machine = %self.id,
                    count = fields.len(),
                    fields = %crate::logfmt::render(&fields),
                    "机型尺寸已改"
                );
            }
        }
        // 文档面：整表替换（先算，`to_table` 借用 `dims`，之后才把它移进值面）
        self.doc["dimensions"] = dims.clone().trimmed().to_table().into();
        // 值面：`dimensions` 与 `has_dimensions` 一起
        self.dimensions = Some(dims);
        self.has_dimensions = true;
        Ok(())
    }

    /// 改机型默认套餐。`None` = 删键（这台没有默认了）。
    ///
    /// **谁引用着旧 id 由调用方管**（`Presets::rename_bundle` 重指后调它）——
    /// 这里只管本文件的值面与文档面一起改（与 [`Self::set_field`] 同一条纪律：
    /// 只改值面的话，下一次 `to_toml` 会把旧值写回去）
    pub fn set_default_bundle(&mut self, id: Option<&str>) -> Result<(), AppError> {
        let val = id.map(str::trim).filter(|s| !s.is_empty());
        match val {
            Some(s) => self.doc["defaultBundle"] = literal_str(s),
            None => {
                self.doc.remove("defaultBundle");
            }
        }
        self.default_bundle = val.map(str::to_owned);
        Ok(())
    }

    /// 改机型自己的一格。`None`/空 = 删键（同 [`Self::set_version_field`]）
    pub fn set_field(&mut self, field: MachineField, value: Option<&str>) -> Result<(), AppError> {
        /*
         * **布尔那一格单独走**（2026-10-30）：它不能套下面"写字符串 / 删键"那条路
         * —— 写成 `enabled = "false"`（字符串）在 TOML 里读回来是 `as_bool() == None`
         * ⇒ 停用永远不生效。而且**启用是缺省**：开的时候删键，不在文件里留 `true`。
         */
        if field == MachineField::Enabled {
            let raw = value.map(str::trim).unwrap_or("");
            let on = !matches!(raw, "false" | "0" | "no" | "off");
            let was = self.enabled;
            if on {
                self.doc.remove("enabled");
            } else {
                self.doc["enabled"] = toml_edit::value(false);
            }
            self.enabled = on;
            if was != on {
                tracing::info!(
                    machine = %self.id,
                    change = %format!("enabled: {was} → {on}"),
                    "机型信息已改"
                );
            }
            return Ok(());
        }
        /* 日志要的是"改前是什么"（下面 `doc` 与值面都已经被写过了） */
        let was = match field {
            MachineField::Display => Some(self.display.clone()),
            MachineField::Brand => Some(self.brand.clone()),
            MachineField::Name => Some(self.name.clone()),
            MachineField::Image => self.image.clone(),
            MachineField::ImageVariant => self.image_variant.clone(),
            MachineField::Icon => self.icon.clone(),
            MachineField::Enabled => None,
        };
        let val = value.map(str::trim).filter(|s| !s.is_empty());
        if val.is_none() && field.required() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.240",
                &[(
                    "v1",
                    match field {
                        MachineField::Display => "显示名",
                        MachineField::Brand => "品牌",
                        _ => field.key(),
                    },
                )],
            )));
        }
        match val {
            Some(s) => self.doc[field.key()] = literal_str(s),
            None => {
                self.doc.remove(field.key());
            }
        }
        let owned = val.map(str::to_owned);
        match field {
            MachineField::Display => self.display = owned.unwrap_or_default(),
            MachineField::Brand => self.brand = owned.unwrap_or_default(),
            MachineField::Name => self.name = owned.unwrap_or_default(),
            MachineField::Image => self.image = owned,
            MachineField::ImageVariant => self.image_variant = owned,
            MachineField::Icon => self.icon = owned,
            // 布尔那一格在本函数开头就写完了（写 `false` / 删键），到不了这里
            MachineField::Enabled => {}
        }
        log_field_change("机型信息", &self.id, field.key(), was.as_deref(), val);
        Ok(())
    }
}

/// 机型 / 版本 / 品牌"改一格"之后那一行日志。
///
/// **只有真变了才打**：界面上很多单元格是"离开输入框就发一次"，内容没动也发 ——
/// 每次都记一行的话，日志里全是 `x → x`，反而盖住真改动。
pub(crate) fn log_field_change(
    what: &str,
    target: &str,
    field: &str,
    before: Option<&str>,
    after: Option<&str>,
) {
    let before = before.unwrap_or("").trim();
    let after = after.unwrap_or("").trim();
    if before == after {
        return;
    }
    let v = |s: &str| {
        if s.is_empty() {
            "(空)".to_owned()
        } else {
            s.to_owned()
        }
    };
    tracing::info!(
        target = %target,
        field = %field,
        change = %format!("{field}: {} → {}", v(before), v(after)),
        "{what}已改"
    );
}

/// 机型目录
#[derive(Debug)]
pub struct Catalog {
    brands: Vec<Brand>,
    /// `brands.toml` 的**文档面**：写品牌那几格时值面与它一起改
    /// （只改值面的话，下次写回会把旧值写回去，而文件里那段解释 logo 的注释也会丢）。
    /// 与机型各自持一份 `doc` 是同一条纪律
    brands_doc: DocumentMut,
    machines: Vec<Machine>,
    /// 机型 ID → 禁区。只有三台机器有
    zones: BTreeMap<String, Vec<Zone>>,
    /// 板 ID → 打印板几何。整目录可以不存在（还没有板规格也是合法状态）
    plates: BTreeMap<String, Plate>,
    /// 数据根。**新建机型要在这里落文件** ——
    /// 从已有机型的路径反推是不行的：一台机型都没有的时候就推不出来了
    root: PathBuf,
}

impl Catalog {
    pub fn load_from(root: &Path) -> Result<Self, AppError> {
        let (brands, brands_doc) = load_brands(&root.join("brands.toml"))?;
        let machines = load_machines(&root.join("machines"))?;
        check_unique_ids(
            &machines
                .iter()
                .map(|m| {
                    (
                        m.id.clone(),
                        m.versions.iter().map(|v| v.id.clone()).collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>(),
        )?;
        let zones = load_zones(&root.join("forbidden_zones"))?;
        let plates = load_plates(&root.join("plates"))?;
        Ok(Self {
            brands,
            brands_doc,
            machines,
            zones,
            plates,
            root: root.to_path_buf(),
        })
    }

    pub fn brands(&self) -> &[Brand] {
        &self.brands
    }

    /// 按 id 找品牌。**大小写不敏感**（与 `Assets::get` / `Bundles::get` 同一口径）——
    /// 品牌 id 不是文件名，`Bambu Lab` 这种带空格大小写的写法是既成事实
    pub fn brand(&self, id: &str) -> Option<&Brand> {
        let want = id.trim();
        self.brands.iter().find(|b| b.id.eq_ignore_ascii_case(want))
    }

    /// 要改它的时候用这个（`Result` 而不是 `Option`，理由同 [`Self::machine_mut`]）
    pub fn brand_mut(&mut self, id: &str) -> Result<&mut Brand, AppError> {
        let want = id.trim().to_owned();
        self.brands
            .iter_mut()
            .find(|b| b.id.eq_ignore_ascii_case(&want))
            .ok_or_else(|| {
                AppError::not_found(messages::text("ui.presetdata.catalog.241", &[("id", id)]))
            })
    }

    /// 改品牌的一格。`None` = 删键（同 [`Machine::set_field`]）。
    ///
    /// **值面与文档面一起改**：只改值面的话下一次 `write_brands()` 会把旧值写回去；
    /// 而 `brands.toml` 里那段解释 `logo` 的注释必须原样留住。
    pub fn set_brand_field(
        &mut self,
        id: &str,
        field: BrandField,
        value: Option<&str>,
    ) -> Result<(), AppError> {
        let val = value.map(str::trim).filter(|s| !s.is_empty());
        if val.is_none() && field.required() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.242",
                &[(
                    "v1",
                    match field {
                        BrandField::Name => "显示名",
                        BrandField::Logo => "品牌图",
                        BrandField::NameEn => field.key(),
                    },
                )],
            )));
        }
        // 文档面：按 id 找到那一段 `[[brands]]`（与值面同一条匹配规则）
        let arr = self
            .brands_doc
            .get_mut("brands")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
            .ok_or_else(|| AppError::corrupted(messages::text("ui.presetdata.catalog.243", &[])))?;
        let t = arr
            .iter_mut()
            .find(|t| {
                t.get("id")
                    .and_then(|i| i.as_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(id.trim()))
            })
            .ok_or_else(|| {
                AppError::corrupted(messages::text("ui.presetdata.catalog.244", &[("id", id)]))
            })?;
        match val {
            Some(s) => t[field.key()] = literal_str(s),
            None => {
                t.remove(field.key());
            }
        }
        // 值面
        let owned = val.map(str::to_owned);
        let b = self.brand_mut(id)?;
        match field {
            BrandField::Name => b.name = owned.unwrap_or_default(),
            BrandField::NameEn => b.name_en = owned,
            BrandField::Logo => b.logo = owned,
        }
        Ok(())
    }

    /// 新建一个品牌 = 往 `brands.toml` 的 `[[brands]]` 里加一段。
    ///
    /// 与 [`Self::add_machine`] 的风险不同：这里**不新建文件**（品牌全住一个
    /// `brands.toml`），所以是"改内存 + 显式写"，不会覆盖任何别的东西。
    /// id 也不查字符集 —— 它不是文件名（真数据里叫 `Bambu Lab`，带空格与大小写），
    /// 只查「非空 + 不撞已有品牌（大小写不敏感）」。
    pub fn add_brand(&mut self, id: &str, name: &str) -> Result<(), AppError> {
        let id = id.trim();
        let name = name.trim();
        if id.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.245",
                &[],
            )));
        }
        if name.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.246",
                &[],
            )));
        }
        if self.brand(id).is_some() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.247",
                &[("id", id)],
            )));
        }
        // 文档面：`brands` 段可能整段不存在（一份空文件 / 新仓库）
        if self
            .brands_doc
            .get("brands")
            .and_then(toml_edit::Item::as_array_of_tables)
            .is_none()
        {
            self.brands_doc["brands"] = toml_edit::ArrayOfTables::new().into();
        }
        let arr = self
            .brands_doc
            .get_mut("brands")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
            .ok_or_else(|| AppError::corrupted(messages::text("ui.presetdata.catalog.248", &[])))?;
        let mut t = toml_edit::Table::new();
        t["id"] = literal_str(id);
        t["name"] = literal_str(name);
        arr.push(t);
        // 值面
        self.brands.push(Brand {
            id: id.to_owned(),
            name: name.to_owned(),
            name_en: None,
            logo: None,
        });
        Ok(())
    }

    /// 把 `brands.toml` 写回（原子写）。**没改过就逐字节等于读进来那份** ——
    /// 文档面只被动过被改的那几格
    pub fn write_brands(&self) -> Result<(), AppError> {
        atomic_write(
            &self.root.join("brands.toml"),
            self.brands_doc.to_string().as_bytes(),
        )
    }

    pub fn machines(&self) -> &[Machine] {
        &self.machines
    }

    /// 按 ID 找机型。**别名不走这里** —— 别名是外部叫法，不是主键
    pub fn machine(&self, id: &str) -> Option<&Machine> {
        self.machines.iter().find(|m| m.id == id)
    }

    /// 要改它的时候用这个。返回 `Result` 而不是 `Option`：
    /// 「机型不存在」在编辑路径上是个要报给人看的错，不是一个可以静默跳过的分支
    pub fn machine_mut(&mut self, id: &str) -> Result<&mut Machine, AppError> {
        self.machines
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or_else(|| {
                AppError::not_found(messages::text("ui.presetdata.catalog.249", &[("id", id)]))
            })
    }

    pub fn zones(&self, machine_id: &str) -> Option<&[Zone]> {
        self.zones.get(machine_id).map(Vec::as_slice)
    }

    /// 全部打印板（按 id 排序）。
    pub fn plates(&self) -> impl Iterator<Item = &Plate> {
        self.plates.values()
    }

    /// 按 id 找板。**机型的 `plateIds` 引用就是在这里解析的**
    pub fn plate(&self, id: &str) -> Option<&Plate> {
        self.plates.get(id)
    }

    /// **写一台机型的禁区**（2026-10-03）。空 = **删掉 `forbidden_zones/<id>.toml`**。
    ///
    /// # 为什么"清空"是删文件而不是写一个空的 `[[zones]]` 数组
    ///
    /// 盘上没有这个文件 = 这台机器没有禁区（真数据里 5 台只有 3 台有文件）。
    /// 空数组留着文件的话，`load_zones` 会把 `<id> → []` 塞进 map，
    /// 「有没有禁区」从此有两种写法（缺键 / 空表），而下游只当第一种是"没有"。
    /// 删掉是最省事的一种真相。
    ///
    /// 目录不存在时**先建目录**（第一次给某台机器画禁区就是这个场景）。
    pub fn set_zones(&mut self, machine_id: &str, zones: Vec<Zone>) -> Result<(), AppError> {
        self.machine(machine_id).ok_or_else(|| {
            AppError::not_found(messages::text(
                "ui.presetdata.catalog.250",
                &[("machine_id", machine_id)],
            ))
        })?;
        let at = self
            .root
            .join("forbidden_zones")
            .join(format!("{machine_id}.toml"));
        if zones.is_empty() {
            match std::fs::remove_file(&at) {
                Ok(()) => {}
                // 本来就没有这个文件 = 已经达到了想要的状态（幂等）
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(AppError::io(messages::text(
                        "ui.presetdata.catalog.251",
                        &[("v1", &at.display().to_string())],
                    ))
                    .with_detail(e.to_string()))
                }
            }
            self.zones.remove(machine_id);
            return Ok(());
        }
        // 旧文本读进来一起走（保住文件里原有的注释），读不到就当新建
        let old = std::fs::read_to_string(&at).ok();
        let doc = zones_doc(old.as_deref(), &zones);
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                AppError::io(messages::text(
                    "ui.presetdata.catalog.252",
                    &[("v1", &dir.display().to_string())],
                ))
                .with_detail(e.to_string())
            })?;
        }
        atomic_write(&at, doc.as_bytes())?;
        self.zones.insert(machine_id.to_owned(), zones);
        Ok(())
    }

    /// 全部 `机型:版本` 键。`param_registry.toml` 的 `machineVariants`
    /// 用的就是这个形状，跨文件校验要拿它比对（见 [`super::Presets::check_cross_consistency`]）
    pub fn machine_keys(&self) -> BTreeSet<String> {
        self.machines
            .iter()
            .flat_map(|m| m.versions.iter().map(move |v| format!("{}:{}", m.id, v.id)))
            .collect()
    }

    /// 把一台机型写回它自己的文件。原子写（同目录临时文件 + rename）——
    /// 半个文件的 TOML 比没有更糟
    pub fn write_machine(&self, id: &str) -> Result<(), AppError> {
        let m = self.machine(id).ok_or_else(|| {
            AppError::not_found(messages::text("ui.presetdata.catalog.253", &[("id", id)]))
        })?;
        atomic_write(m.file(), m.to_toml().as_bytes())
    }

    /// 新建一台机型 = 新建一个 `presets/machines/{ID}.toml`。
    ///
    /// # 这一条的风险和「加版本」完全不同
    ///
    /// 加版本是改一个已有文件，最坏情况是排版被搅乱 —— 难看，但数据还在。
    /// 加机型要**新建文件**，最坏情况是**覆盖掉一个已经存在的机型**，那是不可逆的数据丢失。
    ///
    /// 所以这里不用 `atomic_write`（它的 rename 会覆盖），
    /// 而是先用 `create_new` 原子地占住那个路径：它要么创建成功，要么因为已存在而失败。
    /// 「先 stat 再写」有一个窗口 —— 桌面单用户下几乎撞不上，
    /// 但"几乎不会"和"不可能"在不可逆操作上是两件事。
    ///
    /// # ID 要查两处
    ///
    /// 不只是已有机型的 `id`，还有**所有 `externalAliases`**。
    /// 撞了别名之后「按 ID 找机型」会有两个答案，而那种歧义要到很久以后才会以
    /// 「参数写到了另一台机器上」的形式暴露出来。
    pub fn add_machine(&mut self, id: &str, brand: &str, display: &str) -> Result<(), AppError> {
        let id = id.trim();
        let brand = brand.trim();
        let display = display.trim();
        if id.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.254",
                &[],
            )));
        }
        if display.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.255",
                &[],
            )));
        }
        if brand.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.256",
                &[],
            )));
        }
        // ID 直接变成文件名，所以字符集限死 —— 放宽的话一个带 `/` 或空格的 ID
        // 会在建文件那一步才炸，而那时已经离现场很远
        if !id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.257",
                &[],
            )));
        }
        if self.machine(id).is_some() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.258",
                &[("id", id)],
            )));
        }
        if let Some(owner) = self
            .machines
            .iter()
            .find(|m| m.external_aliases.iter().any(|a| a == id))
        {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.259",
                &[("id", id), ("v1", &owner.id.to_string())],
            )));
        }

        let dir = self.root.join("machines");
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppError::internal(messages::text(
                "ui.presetdata.catalog.260",
                &[("v1", &dir.display().to_string())],
            ))
            .with_detail(e.to_string())
        })?;
        let file = dir.join(format!("{id}.toml"));

        // **原子地占住这个路径。** 已存在就失败，绝不覆盖。
        //
        // `File::create_new` 就是 `OpenOptions::new().write(true).create_new(true).open(..)`
        // （std 的实现即是如此），而后者被 `clippy.toml` 列进了禁列 —— 它是绕开
        // "写盘只经一处"的两条闸门之一。这里要的语义恰好是 `create_new`：
        // **不可能截断已有文件**，那正是禁列允许的那一类
        std::fs::File::create_new(&file).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => AppError::invalid_argument(messages::text(
                "ui.presetdata.catalog.261",
                &[("v1", &file.display().to_string())],
            )),
            _ => AppError::internal(messages::text(
                "ui.presetdata.catalog.262",
                &[("v1", &file.display().to_string())],
            ))
            .with_detail(e.to_string()),
        })?;

        let mut doc = DocumentMut::new();
        doc["id"] = literal_str(id);
        doc["display"] = literal_str(display);
        doc["brand"] = literal_str(brand);
        // 其余字段**一个都不写**：`name` / `defaultBundle` / `externalAliases` /
        // `image` / `imageVariant` / `icon` / `[dimensions]` / `[[versions]]` 都留空。
        // 写成空串或空数组会让界面显示成"填过但填了个空"，和"还没填"是两件事
        atomic_write(&file, doc.to_string().as_bytes())?;

        self.machines.push(Machine {
            id: id.to_owned(),
            display: display.to_owned(),
            name: String::new(),
            brand: brand.to_owned(),
            default_bundle: None,
            external_aliases: Vec::new(),
            image: None,
            image_variant: None,
            icon: None,
            // 新建的机型默认启用（停用是后来显式做的动作）
            enabled: true,
            // 新建机型不带板 —— 板是后来按需挂的（与 has_dimensions: false 同一口径）
            plate_ids: Vec::new(),
            default_plate_id: None,
            has_dimensions: false,
            dimensions: None,
            versions: Vec::new(),
            doc,
            file,
        });
        // 顺序照文件名 —— 与 `load_machines` 的排序保持一致，
        // 否则新建之后的列表顺序和重启之后不一样
        self.machines.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(())
    }
}

fn parse(path: &Path) -> Result<DocumentMut, AppError> {
    let text = super::read(path)?;
    super::parse_text(&text, path)
}

/// 读品牌 + **把文档面一起带回来**（值面与文档面两份，见 [`Catalog::brands_doc`]）
fn load_brands(path: &Path) -> Result<(Vec<Brand>, DocumentMut), AppError> {
    let doc = parse(path)?;
    let Some(arr) = doc.get("brands").and_then(|i| i.as_array_of_tables()) else {
        return Ok((Vec::new(), doc));
    };
    let brands = arr
        .iter()
        .filter_map(|t| {
            Some(Brand {
                id: t.get("id")?.as_str()?.to_owned(),
                name: t
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned(),
                name_en: t
                    .get("nameEn")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty()),
                logo: t
                    .get("logo")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty()),
            })
        })
        .collect();
    Ok((brands, doc))
}

/// 新版本 id 的公共校验（`add_version` 与 `copy_version` 同一条，免得两条路分岔）：
/// 非空、字符集限死（id 会进文件名与产物的键）、机型内唯一。
fn validate_new_version_id(m: &Machine, id: &str) -> Result<String, AppError> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.presetdata.catalog.263",
            &[],
        )));
    }
    // 放宽的话，一个带空格或中文的 ID 会在生成 TOML 那一步才炸，那时离现场很远了
    if !id
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(AppError::invalid_argument(messages::text(
            "ui.presetdata.catalog.264",
            &[],
        )));
    }
    if m.versions.iter().any(|v| v.id == id) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.presetdata.catalog.265",
            &[("id", id)],
        )));
    }
    Ok(id.to_owned())
}

/// 机型与版本的 id 唯一性（b05 Task 11.3）—— **大小写不敏感**。
///
/// 四类 id（机型 / 版本 / 资产 / 套餐）都要过这一条：资产与套餐在各自 load 时查了
/// （Task 8.8 / Task 10），这里补机型与版本这两类。doc §9 的理由：仅大小写不同的
/// 两个 id 在「文件名统一小写」之后会撞成同一个文件，而「按 id 查」的结果取决于
/// 谁排在前面 —— 撞了必须当场报错，不能等到某个平台或某次改名才炸。
///
/// 输入是 `(机型 id, 版本 id 列表)` 的切片而不是 `&[Machine]`：检查的只是 id 集合，
/// 给更小的输入面，测试也能直接喂（Windows 的文件系统大小写不敏感，
/// 仅大小写不同的两份机型文件在夹具里根本写不出来）。
fn check_unique_ids(machines: &[(String, Vec<String>)]) -> Result<(), AppError> {
    let mut seen: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for (id, versions) in machines {
        let lower = id.to_lowercase();
        if let Some(prev) = seen.insert(lower, id.clone()) {
            return Err(AppError::corrupted(messages::text(
                "ui.presetdata.catalog.266",
                &[("prev", &prev.to_string()), ("id", &id.to_string())],
            ))
            .with_detail(
                "id 是主键，且大小写不敏感 —— 撞了的话「按 id 查」的结果取决于谁排在前面，\
                 而文件名统一小写后两者还会撞成同一个文件"
                    .to_owned(),
            ));
        }
        // 版本 id 是**机型内**唯一（11.3）：不同机型有同名版本是合法的（P1S 与 X1C 都有 lite）
        let mut versions_seen: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for v in versions {
            let vl = v.to_lowercase();
            if let Some(prev) = versions_seen.insert(vl, v.clone()) {
                return Err(AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.267",
                    &[
                        ("id", &id.to_string()),
                        ("prev", &prev.to_string()),
                        ("v", &v.to_string()),
                    ],
                ))
                .with_detail(
                    "版本 id 在机型内唯一，且大小写不敏感（doc §9）：\
                     产物文件名统一小写，`Fast` 与 `FAST` 会写成同一个文件"
                        .to_owned(),
                ));
            }
        }
    }
    Ok(())
}

fn load_machines(dir: &Path) -> Result<Vec<Machine>, AppError> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| {
        AppError::not_found(messages::text(
            "ui.presetdata.catalog.268",
            &[("v1", &dir.display().to_string())],
        ))
        .with_detail(e.to_string())
    })?;
    // 收集再排序：`read_dir` 的顺序是文件系统说的，不稳定。
    // 机型顺序会直接进界面，必须是确定的
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    for file in files {
        let doc = parse(&file)?;
        let id = doc
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.269",
                    &[("v1", &file.display().to_string())],
                ))
                .with_detail(::postprocess::diag::messages::text(
                    "ui.presetdata.catalog.why_machine_first_line",
                    &[],
                ))
            })?;
        let s = |k: &str| {
            doc.get(k)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .filter(|v| !v.is_empty())
        };
        let versions = doc
            .get("versions")
            .and_then(|i| i.as_array_of_tables())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| {
                        let g = |k: &str| {
                            t.get(k)
                                .and_then(|v| v.as_str())
                                .map(str::to_owned)
                                .filter(|v| !v.is_empty())
                        };
                        Some(MachineVersion {
                            id: t.get("id")?.as_str()?.to_owned(),
                            name: g("name").unwrap_or_default(),
                            name_en: g("nameEn"),
                            name_tw: g("nameTw"),
                            name_ja: g("nameJa"),
                            recommended_bundle: g("recommendedBundle"),
                            tag: g("tag"),
                            tag_en: g("tagEn"),
                            tag_tw: g("tagTw"),
                            tag_ja: g("tagJa"),
                            description: g("description"),
                            description_en: g("descriptionEn"),
                            description_tw: g("descriptionTw"),
                            description_ja: g("descriptionJa"),
                            description_url: g("descriptionUrl"),
                            description_images: t
                                .get("descriptionImages")
                                .and_then(|v| v.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|v| v.as_str().map(str::to_owned))
                                        .filter(|s| !s.is_empty())
                                        .collect()
                                })
                                .unwrap_or_default(),
                            remark: g("remark"),
                            image: g("image"),
                            /* 译文欠账（2026-11-14）：缺键 = 一册都不欠 */
                            stale_translations: t
                                .get("staleTranslations")
                                .and_then(|v| v.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|v| v.as_str().map(str::to_owned))
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        // 尺寸那一节读一次，两个字段从这里一起出 —— 两处各判一次就会各说各话
        let dimensions = load_dimensions(&doc, &file)?;

        out.push(Machine {
            display: s("display").unwrap_or_else(|| id.clone()),
            name: s("name").unwrap_or_default(),
            brand: s("brand").unwrap_or_default(),
            default_bundle: s("defaultBundle"),
            external_aliases: doc
                .get("externalAliases")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            image: s("image"),
            image_variant: s("imageVariant"),
            icon: s("icon"),
            // 布尔：**缺键或不是布尔 = 启用**（老文件里没有这一行是常态）
            enabled: doc.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
            // 板引用（与 `externalAliases` 同法读字符串数组）。读不出就是空 = 没板
            plate_ids: doc
                .get("plateIds")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            default_plate_id: s("defaultPlateId"),
            has_dimensions: dimensions.is_some(),
            dimensions,
            versions,
            id,
            doc,
            file,
        });
    }
    Ok(out)
}

/// 读一格数字。TOML 里 `10.0` 是 float、`10` 是 integer，**两种写法都要认** ——
/// 上游手写时两种都出现过，只认 float 的话一个 `maxZ = 999` 就会让整台机型读不出来
fn dim_num(t: &toml_edit::Table, k: &str, file: &Path, ctx: &str) -> Result<f64, AppError> {
    let v = t.get(k).ok_or_else(|| {
        AppError::corrupted(messages::text(
            "ui.presetdata.catalog.270",
            &[("v1", &file.display().to_string()), ("ctx", ctx), ("k", k)],
        ))
    })?;
    v.as_float()
        .or_else(|| v.as_integer().map(|i| i as f64))
        .ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.271",
                &[
                    ("v1", &file.display().to_string()),
                    ("ctx", ctx),
                    ("k", k),
                    ("v2", v.to_string().trim()),
                ],
            ))
        })
}

/// 读 `[dimensions]` 全族。**整节缺席是合法的**（占位机型就是这个样子），
/// 但既然那一节在，格子就必须读得出来。
///
/// # 为什么半读不能说成"没配"
///
/// 半张 `[dimensions]` 与整节缺席在界面上长得一样（都是"没有尺寸"），
/// 但前者是**数据写坏了**：那是 edit 出错的现场，静默降级之后就再也查不到了。
/// 与 [`load_zones`] 判 `points` 的口径一致 —— 这里报错，让修的人当场看见是哪个文件哪一格。
fn load_dimensions(doc: &DocumentMut, file: &Path) -> Result<Option<Dimensions>, AppError> {
    let Some(d) = doc.get("dimensions").and_then(|i| i.as_table()) else {
        return Ok(None);
    };
    let sub = |name: &str| -> Result<&toml_edit::Table, AppError> {
        d.get(name).and_then(|i| i.as_table()).ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.272",
                &[("v1", &file.display().to_string()), ("name", name)],
            ))
            .with_detail(
                "[dimensions] 是全有或全无：半张与「这台没配尺寸」在界面上长得一样，\
                     而前者是写坏了 —— 静默降级之后就查不到了"
                    .to_owned(),
            )
        })
    };

    let bed = sub("bedSize")?;
    let mv = sub("movementRange")?;
    let glue = sub("glueArea")?;
    let cal = sub("calibration")?;
    let flags = sub("flags")?;

    Ok(Some(Dimensions {
        bed_size: BedSize {
            width: dim_num(bed, "width", file, "dimensions.bedSize")?,
            depth: dim_num(bed, "depth", file, "dimensions.bedSize")?,
        },
        movement_range: MovementRange {
            min_x: dim_num(mv, "minX", file, "dimensions.movementRange")?,
            max_x: dim_num(mv, "maxX", file, "dimensions.movementRange")?,
            min_y: dim_num(mv, "minY", file, "dimensions.movementRange")?,
            max_y: dim_num(mv, "maxY", file, "dimensions.movementRange")?,
            max_z: dim_num(mv, "maxZ", file, "dimensions.movementRange")?,
        },
        glue_area: GlueArea {
            glue_min_x: dim_num(glue, "glueMinX", file, "dimensions.glueArea")?,
            glue_max_x: dim_num(glue, "glueMaxX", file, "dimensions.glueArea")?,
            glue_min_y: dim_num(glue, "glueMinY", file, "dimensions.glueArea")?,
            glue_max_y: dim_num(glue, "glueMaxY", file, "dimensions.glueArea")?,
            wipe_x: dim_num(glue, "wipeX", file, "dimensions.glueArea")?,
        },
        calibration: CalibrationPoints {
            l_shape_base_x: dim_num(cal, "lShapeBaseX", file, "dimensions.calibration")?,
            l_shape_base_y: dim_num(cal, "lShapeBaseY", file, "dimensions.calibration")?,
            x_line_x: dim_num(cal, "xLineX", file, "dimensions.calibration")?,
            x_line_y: dim_num(cal, "xLineY", file, "dimensions.calibration")?,
            x_line_y_end: dim_num(cal, "xLineYEnd", file, "dimensions.calibration")?,
            y_line_x: dim_num(cal, "yLineX", file, "dimensions.calibration")?,
            y_line_x_end: dim_num(cal, "yLineXEnd", file, "dimensions.calibration")?,
            y_line_y: dim_num(cal, "yLineY", file, "dimensions.calibration")?,
            z_start_x: dim_num(cal, "zStartX", file, "dimensions.calibration")?,
            z_start_y: dim_num(cal, "zStartY", file, "dimensions.calibration")?,
        },
        edge_zone: dim_num(d, "edgeZone", file, "dimensions")?,
        flags: MachineFlags {
            gcode_marker: flags
                .get("gcodeMarker")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .ok_or_else(|| {
                    AppError::corrupted(messages::text(
                        "ui.presetdata.catalog.273",
                        &[("v1", &file.display().to_string())],
                    ))
                })?,
            has_second_fan: flags
                .get("hasSecondFan")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| {
                    AppError::corrupted(messages::text(
                        "ui.presetdata.catalog.274",
                        &[("v1", &file.display().to_string())],
                    ))
                })?,
        },
    }))
}

/// 把禁区写进 `forbidden_zones/<id>.toml` —— **走 toml_edit，不是拼字符串**。
///
/// # 为什么不是"新建文件随便拼"
///
/// 早先这里是拼字符串的（新建文件没有旧排版要保）。但作者定的一条纪律是
/// **整份文件的注释要留住**：真数据那三份禁区文件将来会带人写的说明
/// （"这块是 P1S 的后缘擦嘴区"这种），而拼字符串会把它们全部抹掉。
/// 值面 + 文档面两份走是这一族写命令的统一口径（同 [`Catalog::set_brand_field`]），
/// 禁区没有理由例外。
///
/// 形状与 [`load_zones`] 对齐：`[[zones]]` + 每块一串 `[[zones.points]]`（`x` / `y`）。
/// **点序照调用方给的顺序**（多边形是有环序的，排序会把它翻面）；数字不取整
/// （禁区坐标来自实测，抹掉小数等于改数据）。
///
/// 文件存在就**在旧文档上重写 zones 段**（别处一个字节不动）；不存在就从空文档起。
fn zones_doc(existing: Option<&str>, zones: &[Zone]) -> String {
    let mut doc: DocumentMut = existing
        .and_then(|s| s.parse::<DocumentMut>().ok())
        .unwrap_or_default();
    let mut arr = toml_edit::ArrayOfTables::new();
    for z in zones {
        let mut t = toml_edit::Table::new();
        let mut pts = toml_edit::ArrayOfTables::new();
        for (x, y) in &z.points {
            let mut p = toml_edit::Table::new();
            p["x"] = toml_edit::value(*x);
            p["y"] = toml_edit::value(*y);
            pts.push(p);
        }
        t["points"] = pts.into();
        arr.push(t);
    }
    doc["zones"] = arr.into();
    doc.to_string()
}

fn load_zones(dir: &Path) -> Result<BTreeMap<String, Vec<Zone>>, AppError> {
    let mut out = BTreeMap::new();
    // 禁区目录可以整个不存在 —— 一台有禁区的机器都没有是合法状态
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    for file in files {
        // 文件名就是机型 ID（实测 `P1S.toml` / `P2S.toml` / `X1C.toml`），
        // 文件里面没有 id 字段
        let Some(machine) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let doc = parse(&file)?;
        let zones = doc
            .get("zones")
            .and_then(|i| i.as_array_of_tables())
            .map(|arr| {
                arr.iter()
                    .map(|z| Zone {
                        points: z
                            .get("points")
                            .and_then(|i| i.as_array_of_tables())
                            .map(|pts| {
                                pts.iter()
                                    .filter_map(|p| {
                                        Some((p.get("x")?.as_float()?, p.get("y")?.as_float()?))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.insert(machine.to_owned(), zones);
    }
    Ok(out)
}

/// 读 `plates/` 目录里的打印板。**与 [`load_zones`] 同构**：目录可以整个不存在
/// （还没有板规格是合法状态）。
///
/// 与 `load_zones` 的差别只有一处：**主键取自文件内的 `id` 字段**，不是文件名 ——
/// 板是独立实体，id 是它的稳定身份，将来重命名文件不该改身份。
fn load_plates(dir: &Path) -> Result<BTreeMap<String, Plate>, AppError> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    for file in files {
        let doc = parse(&file)?;
        let id = doc
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.275",
                    &[("v1", &file.display().to_string())],
                ))
                .with_detail(::postprocess::diag::messages::text(
                    "ui.presetdata.catalog.why_plate_first_line",
                    &[],
                ))
            })?;
        let num = |k: &str| -> Result<f64, AppError> {
            doc.get(k)
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .ok_or_else(|| {
                    AppError::corrupted(messages::text(
                        "ui.presetdata.catalog.276",
                        &[("v1", &file.display().to_string()), ("k", k)],
                    ))
                })
        };
        let s = |k: &str| {
            doc.get(k)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .filter(|v| !v.is_empty())
        };
        let frame = doc.get("frame").and_then(|i| i.as_table()).ok_or_else(|| {
            AppError::corrupted(messages::text(
                "ui.presetdata.catalog.277",
                &[("v1", &file.display().to_string())],
            ))
        })?;
        let fnum = |k: &str| -> Result<f64, AppError> {
            frame
                .get(k)
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .ok_or_else(|| {
                    AppError::corrupted(messages::text(
                        "ui.presetdata.catalog.278",
                        &[("v1", &file.display().to_string()), ("k", k)],
                    ))
                })
        };
        let plate = Plate {
            id: id.clone(),
            name: s("name").unwrap_or_else(|| id.clone()),
            w: num("w")?,
            d: num("d")?,
            frame: PlateFrame {
                x: fnum("x")?,
                y: fnum("y")?,
                w: fnum("w")?,
                h: fnum("h")?,
            },
            body_path: s("bodyPath").ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.279",
                    &[("v1", &file.display().to_string())],
                ))
            })?,
            path: s("path").ok_or_else(|| {
                AppError::corrupted(messages::text(
                    "ui.presetdata.catalog.280",
                    &[("v1", &file.display().to_string())],
                ))
            })?,
        };
        if out.insert(id.clone(), plate).is_some() {
            return Err(AppError::corrupted(messages::text(
                "ui.presetdata.catalog.281",
                &[("id", &id.to_string())],
            ))
            .with_detail(::postprocess::diag::messages::text(
                "ui.presetdata.catalog.why_plate_dup",
                &[],
            )));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presetdata::{can_be_literal, one_edit_only};

    fn catalog() -> Option<(PathBuf, Catalog)> {
        let root = crate::presetdata::repo_presets_root()?;
        let c = Catalog::load_from(&root).expect("机型目录读不齐");
        Some((root, c))
    }

    /// **本轮最重要的一条**：读进来不改再写出去，逐字节不变。
    ///
    /// 它是往 `presets/` 写第一个字节之前必须先绿的判据 —— 否则第一次点保存
    /// 就可能把六个机型文件的排版搅乱，而那种损坏在 diff 里是一片红，
    /// 真正改了什么反而看不出来
    #[test]
    fn reading_and_writing_back_changes_nothing() {
        let Some((_root, c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        assert!(
            !c.machines().is_empty(),
            "一个机型都没读到，下面的断言会空转"
        );

        for m in c.machines() {
            let original = std::fs::read_to_string(m.file()).expect("刚读过的文件");
            let round = m.to_toml();
            assert_eq!(
                original,
                round,
                "{} 读进来再写出去变了。\n差异从第 {} 个字节开始",
                m.file().display(),
                original
                    .bytes()
                    .zip(round.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(original.len().min(round.len())),
            );
        }
    }

    /// 反空转：判据必须能抓到真的改动。
    ///
    /// 不验这一条的话，上面那条在「`to_toml` 直接返回原文字符串」这种假实现下也会绿
    #[test]
    fn the_fidelity_judge_would_catch_a_real_edit() {
        let Some((_root, c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let m = c.machine("A1").expect("A1 必须在");
        let mut doc: DocumentMut = m.to_toml().parse().expect("自己写出来的应该能再读回");
        doc["display"] = toml_edit::value("改过了");
        assert_ne!(m.to_toml(), doc.to_string(), "改了一个字段却比不出差异");
        // 而且**只有那一处**变了：保真不是"整体重排后碰巧相等"
        assert!(doc.to_string().contains("改过了"), "改动没落到文本里");
        assert!(
            doc.to_string().contains("externalAliases"),
            "改一个字段把别的字段弄丢了"
        );
    }

    /// 原子写走一遍真磁盘：写到临时目录，读回来和源文件一致
    #[test]
    fn writing_a_machine_back_is_atomic_and_faithful() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (_tmp, c2) = copy_of(&root);
        let before = std::fs::read_to_string(c2.machine("A1").unwrap().file()).unwrap();
        c2.write_machine("A1").expect("写回");
        let after = std::fs::read_to_string(c2.machine("A1").unwrap().file()).unwrap();
        assert_eq!(before, after, "没改任何东西的一次写回改变了文件");
    }

    /// **品牌的写回是"值面 + 文档面"两份一起走的**（2026-10-03，品牌可编辑）：
    /// 没改 -> 逐字节一样；改了一格 -> 落盘、重读得到新值，而**注释一行不少**
    /// （`brands.toml` 里那段解释 logo 的注释是最容易被这类写路径悄悄吃掉的）。
    #[test]
    fn editing_a_brand_keeps_the_file_comments() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c2) = copy_of(&root);
        let file = tmp.path().join("brands.toml");

        // 没改过的一次写回：逐字节一样
        let before = std::fs::read_to_string(&file).unwrap();
        c2.write_brands().expect("写回");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            before,
            "没改任何东西的一次写回改变了 brands.toml"
        );

        // 改显示名与品牌图：落盘、重读得到，注释还在
        let comments_before = before
            .lines()
            .filter(|l| l.trim_start().starts_with('#'))
            .count();
        assert!(comments_before > 0, "真 brands.toml 本来就带注释");
        c2.set_brand_field("Bambu Lab", BrandField::Name, Some("拓竹科技"))
            .expect("改显示名");
        c2.set_brand_field("bambu lab", BrandField::Logo, Some("bambu-lab-logo"))
            .expect("改品牌图（id 匹配大小写不敏感）");
        c2.write_brands().expect("写回");
        let after = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            after
                .lines()
                .filter(|l| l.trim_start().starts_with('#'))
                .count(),
            comments_before,
            "写回吃掉了注释：\n{after}"
        );
        let again = Catalog::load_from(tmp.path()).expect("重读");
        let b = again.brand("Bambu Lab").expect("还在");
        assert_eq!(b.name, "拓竹科技");
        assert_eq!(b.logo.as_deref(), Some("bambu-lab-logo"));

        // 清空品牌图 = 删键（不是写空串）；清空显示名当场拒
        c2.set_brand_field("Bambu Lab", BrandField::Logo, None)
            .expect("清空品牌图");
        c2.write_brands().expect("写回");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("logo ="), "清空要删键：\n{text}");
        assert!(Catalog::load_from(tmp.path())
            .unwrap()
            .brand("Bambu Lab")
            .unwrap()
            .logo
            .is_none());
        let err = c2
            .set_brand_field("Bambu Lab", BrandField::Name, None)
            .expect_err("显示名不许清空");
        assert!(err.message.contains("不能清空"), "实测：{}", err.message);
    }

    /// 新建品牌：加一段 `[[brands]]`、落盘、重读得到；撞名的（**仅大小写不同也算**）
    /// 与空 id / 空显示名一律当场拒
    #[test]
    fn adding_a_brand_appends_and_refuses_collisions() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c2) = copy_of(&root);
        let count_before = c2.brands().len();

        c2.add_brand("  Other Lab  ", "别家 (Other Lab)")
            .expect("新建");
        assert_eq!(c2.brands().len(), count_before + 1);
        assert_eq!(c2.brand("other lab").unwrap().name, "别家 (Other Lab)");
        c2.write_brands().expect("写回");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert!(again.brand("Other Lab").is_some(), "重读得到");
        assert_eq!(
            again
                .brands()
                .iter()
                .filter(|b| b.id.eq_ignore_ascii_case("bambu lab"))
                .count(),
            1,
            "原来那条没被碰"
        );

        let err = c2.add_brand("other LAB", "撞了").expect_err("撞名");
        assert!(err.message.contains("已经有一个"), "实测：{}", err.message);
        let err = c2.add_brand("", "空 id").expect_err("空 id");
        assert!(err.message.contains("不能为空"), "实测：{}", err.message);
        let err = c2.add_brand("X", "  ").expect_err("空显示名");
        assert!(err.message.contains("不能为空"), "实测：{}", err.message);
    }

    /// **写尺寸：六组落盘、注释留住、全零可选组整组不写**（2026-10-03）。
    ///
    /// 三条一起断，因为它们是同一件事的三面：写进去了 / 没把文件搅坏 / 没留一屏 `0.0`。
    #[test]
    fn writing_dimensions_keeps_comments_and_drops_all_zero_groups() {
        let Some((root, c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let a1 = c.machine("A1").expect("A1");
        let base = a1.dimensions.clone().expect("A1 有尺寸");
        let text_before = a1.to_toml();
        // A1 的机型文件里 `[dimensions]` 上面那段注释（板件的说明）——
        // 整表替换不能把它带走
        assert!(
            text_before.contains("# 这台机型能用的打印板") || text_before.contains("# 整机图"),
            "夹具前提：文件里有注释"
        );

        let (tmp, mut c2) = copy_of(&root);
        // ① 只改床身一格：其余五组原样留着（不是"全零组"），注释还在
        let mut next = base.clone();
        next.bed_size.width = 261.5;
        c2.machine_mut("A1").unwrap().set_dimensions(next).unwrap();
        c2.write_machine("A1").expect("写回");
        let text_after = c2.machine("A1").unwrap().to_toml();
        for keep in ["# 这台机型能用的打印板", "# 整机图"] {
            assert!(text_after.contains(keep), "注释被带走了：{keep}");
        }
        let again = Catalog::load_from(tmp.path()).expect("重读");
        let d = again
            .machine("A1")
            .and_then(|m| m.dimensions.clone())
            .expect("重读有尺寸");
        assert_eq!(d.bed_size.width, 261.5, "改的那一格落盘了");
        assert_eq!(d.bed_size.depth, base.bed_size.depth, "没改的那一格没动");
        assert_eq!(d.calibration, base.calibration, "标定点整组原样");
        assert!(again.machine("A1").unwrap().has_dimensions);

        // ② 把可选的四组全写成 0：整组不该出现在文件里（bedSize / edgeZone 恒留）
        let mut zeroed = base.clone();
        zeroed.movement_range = MovementRange {
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
            max_z: 0.0,
        };
        zeroed.glue_area = GlueArea {
            glue_min_x: 0.0,
            glue_max_x: 0.0,
            glue_min_y: 0.0,
            glue_max_y: 0.0,
            wipe_x: 0.0,
        };
        zeroed.calibration = CalibrationPoints {
            l_shape_base_x: 0.0,
            l_shape_base_y: 0.0,
            x_line_x: 0.0,
            x_line_y: 0.0,
            x_line_y_end: 0.0,
            y_line_x: 0.0,
            y_line_x_end: 0.0,
            y_line_y: 0.0,
            z_start_x: 0.0,
            z_start_y: 0.0,
        };
        zeroed.flags = MachineFlags {
            gcode_marker: String::new(),
            has_second_fan: false,
        };
        c2.machine_mut("A1")
            .unwrap()
            .set_dimensions(zeroed.clone())
            .unwrap();
        c2.write_machine("A1").expect("写回");
        let text_zero = c2.machine("A1").unwrap().to_toml();
        // ★ 这里有一条**本仓既有的硬口径**：`load_dimensions` 是「全有或全无」——
        //   缺一个子表就是读坏（`Corrupted`），不是"没配"。所以"剔全零组"**不能**真的
        //   把子表从文件里删掉（删了这份文件下次读就报错）；`TrimmedDimensions` 的
        //   `Option` 只有 `flags` 用得上（`flags` 由零值重建一个空组）。
        //   旧面板的 `stripEmptyGroups` 是在 JSON 上做的（那边缺字段合法），
        //   搬过来必须按 TOML 这边的口径改 —— 这一条是实测撞出来的。
        for kept in [
            "bedSize",
            "movementRange",
            "edgeZone",
            "glueArea",
            "calibration",
            "flags",
        ] {
            assert!(
                text_zero.contains(kept),
                "六组必须齐（全有或全无）：少了 {kept}"
            );
        }
        // 重读读得回来：全零组读出来就是 0（不是"没配"）
        let again2 = Catalog::load_from(tmp.path()).expect("重读：全零组也是完整的一份");
        let d2 = again2.machine("A1").unwrap().dimensions.clone().unwrap();
        assert_eq!(d2.edge_zone, base.edge_zone);
        assert_eq!(d2.bed_size, base.bed_size);
        assert_eq!(
            d2.movement_range, zeroed.movement_range,
            "全零的组读回来还是 0"
        );
        assert_eq!(d2.calibration, zeroed.calibration);
    }

    /// 尺寸的坏输入当场拒：床身宽高必须为正、数字必须有限。
    /// **半张 [dimensions] 是写坏了的现场**，所以宁可拒写也不留下读不回来的文件。
    #[test]
    fn writing_dimensions_refuses_a_zero_bed_and_non_finite_numbers() {
        let Some((root, c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let base = c.machine("A1").unwrap().dimensions.clone().unwrap();
        let (tmp, mut c2) = copy_of(&root);

        let mut flat = base.clone();
        flat.bed_size.width = 0.0;
        let err = c2
            .machine_mut("A1")
            .unwrap()
            .set_dimensions(flat)
            .expect_err("0 宽床身");
        assert!(err.message.contains("大于 0"), "实测：{}", err.message);

        let mut nan = base.clone();
        nan.movement_range.max_z = f64::NAN;
        let err = c2
            .machine_mut("A1")
            .unwrap()
            .set_dimensions(nan)
            .expect_err("NaN");
        assert!(err.message.contains("有限数"), "实测：{}", err.message);

        // 拒了之后盘上一个字节都没动
        let text = std::fs::read_to_string(tmp.path().join("machines").join("A1.toml")).unwrap();
        let original = c.machine("A1").unwrap().to_toml();
        assert_eq!(text, original, "拒写不该碰文件");
    }

    /// **写禁区：点序原样落盘、块数可读回；清空 = 删文件**（2026-10-03）。
    ///
    /// "清空是删文件"这条是本仓新定的口径：留一个空的 `[[zones]]` 会让
    /// 「有没有禁区」多出一种写法（缺键 / 空表），而下游只当缺键是"没有"。
    #[test]
    fn writing_zones_roundtrips_points_and_deleting_is_a_real_delete() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c2) = copy_of(&root);
        // P1S 真数据里就有 2 块（6 点 + 4 点）
        let original = c2.zones("P1S").expect("P1S 有禁区").to_vec();
        assert_eq!(original.len(), 2, "夹具前提：P1S 两块");

        // ① 原样写回：逐点相同（点序是有环序的，排序会把它翻面）
        c2.set_zones("P1S", original.clone()).expect("写");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert_eq!(again.zones("P1S").unwrap(), original.as_slice(), "逐点相同");

        // ② 换一批点（手画的形状）：顺序是调用方给的顺序
        let custom = vec![Zone {
            points: vec![(1.0, 2.0), (30.5, 2.0), (30.5, 9.25)],
        }];
        c2.set_zones("P1S", custom.clone()).expect("写");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert_eq!(again.zones("P1S").unwrap(), custom.as_slice());
        let text =
            std::fs::read_to_string(tmp.path().join("forbidden_zones").join("P1S.toml")).unwrap();
        assert!(
            text.starts_with("[[zones]]\n"),
            "形状与 load_zones 对齐：{text}"
        );

        // ③ 清空 = 文件真的没了 + 内存里也没了
        c2.set_zones("P1S", Vec::new()).expect("清空");
        assert!(
            !tmp.path().join("forbidden_zones").join("P1S.toml").exists(),
            "清空必须把文件删掉"
        );
        assert!(c2.zones("P1S").is_none(), "内存里也去掉");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert!(again.zones("P1S").is_none(), "重读：缺键就是没有");

        // ④ 本来就没有的不算错（幂等 —— 连点两次"清空"）
        c2.set_zones("A1", Vec::new()).expect("本来就没有，也该过");

        // ⑤ 给一台本来没有禁区的机器画一块（目录得自己建）
        c2.set_zones(
            "A1",
            vec![Zone {
                points: vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)],
            }],
        )
        .expect("新画一块");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert_eq!(again.zones("A1").map(<[_]>::len), Some(1));

        // ⑥ 不存在的机型如实拒
        let err = c2.set_zones("NOPE", Vec::new()).expect_err("没这台机器");
        assert!(err.message.contains("没有机型"), "实测：{}", err.message);
    }

    /// **停用是一个布尔格**（2026-10-30）：写 `false` 落成布尔、读回来 `enabled == false`；
    /// 打开就删键（启用是缺省，文件里不留一行 `true`）。
    ///
    /// 这条咬住的是"写成字符串"那个坑：`enabled = "false"` 在 TOML 里 `as_bool()` 是
    /// `None` ⇒ 停用永远不生效，而界面上勾已经去掉了。那种错在真机上表现成
    /// "我明明停用了，客户端还看得见"，最难查。
    #[test]
    fn disabling_a_machine_writes_a_boolean_and_enabling_removes_the_key() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c2) = copy_of(&root);
        let file = tmp.path().join("machines").join("P2S.toml");

        c2.machine_mut("P2S")
            .expect("有 P2S")
            .set_field(MachineField::Enabled, Some("false"))
            .expect("停用");
        c2.write_machine("P2S").expect("写回");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("enabled = false"),
            "落盘的必须是布尔：\n{text}"
        );
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert!(!again.machine("P2S").unwrap().enabled, "读回来是停用");

        // 打开：删键 —— 启用是缺省，不在文件里留一行 `true`
        c2.machine_mut("P2S")
            .unwrap()
            .set_field(MachineField::Enabled, None)
            .expect("启用");
        c2.write_machine("P2S").expect("写回");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("enabled"), "启用不许留一行：\n{text}");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert!(again.machine("P2S").unwrap().enabled);
    }

    /// 移动机型 = 改 `brand` 一格（值面 + 文档面），**归属只有一份**。
    #[test]
    fn moving_a_machine_to_another_brand_rewrites_one_field() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c2) = copy_of(&root);
        c2.add_brand("Other Lab", "别家").expect("建个新品牌");
        let before = c2.machine("A1").unwrap().to_toml();

        c2.machine_mut("A1")
            .unwrap()
            .set_field(MachineField::Brand, Some("Other Lab"))
            .expect("改归属");
        c2.write_machine("A1").expect("写回");
        let again = Catalog::load_from(tmp.path()).expect("重读");
        assert_eq!(again.machine("A1").unwrap().brand, "Other Lab");

        // 除了 brand 那一行，文件其余部分逐字不变（只改一格）
        let after = again.machine("A1").unwrap().to_toml();
        let stripped = |s: &str| {
            s.lines()
                .filter(|l| !l.starts_with("brand"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(stripped(&after), stripped(&before), "只动了 brand 那一行");

        // 品牌侧是**反查**：没有第二份归属要同步
        let under_new = again
            .machines()
            .iter()
            .filter(|m| m.brand == "Other Lab")
            .count();
        assert_eq!(under_new, 1, "只有 A1 挪过去了");
        assert!(again.brand("Bambu Lab").is_some());
    }

    /// 把机型目录复制到临时目录，**在副本上改**，不碰真数据
    fn copy_of(root: &Path) -> (tempfile::TempDir, Catalog) {
        let tmp = tempfile::tempdir().expect("临时目录");
        let dst = tmp.path().join("machines");
        std::fs::create_dir_all(&dst).unwrap();
        for f in std::fs::read_dir(root.join("machines")).unwrap() {
            let p = f.unwrap().path();
            std::fs::copy(&p, dst.join(p.file_name().unwrap())).unwrap();
        }
        std::fs::copy(root.join("brands.toml"), tmp.path().join("brands.toml")).unwrap();
        // 禁区目录**也要拷**（2026-10-03 补）：它是"缺目录 = 一台都没有"的合法状态，
        // 漏拷会让「读得回原来那两块」这类判据拿不到夹具，红在夹具上而不是产品上
        let zones_src = root.join("forbidden_zones");
        if zones_src.is_dir() {
            let zones_dst = tmp.path().join("forbidden_zones");
            std::fs::create_dir_all(&zones_dst).unwrap();
            for f in std::fs::read_dir(&zones_src).unwrap() {
                let p = f.unwrap().path();
                std::fs::copy(&p, zones_dst.join(p.file_name().unwrap())).unwrap();
            }
        }
        let c = Catalog::load_from(tmp.path()).expect("副本也该读得通");
        (tmp, c)
    }

    /* ---------- 唯一性（b05 Task 11.3） ---------- */

    /// **仅大小写不同的 id 必须当场炸**（11.3 / doc §9）。
    ///
    /// 四类 id 里资产与套餐已各有判据，这一条补机型与版本。检查函数收
    /// `(机型 id, 版本 id 列表)` 切片而不是 `&[Machine]`：Windows 的文件系统
    /// 大小写不敏感，仅大小写不同的两份机型文件在夹具里根本写不出来 ——
    /// 输入面收小之后，这个形状才能直接喂进来
    #[test]
    fn case_only_id_collisions_are_refused() {
        // 机型 id 撞（A1 vs a1）
        let err = check_unique_ids(&[("A1".to_owned(), vec![]), ("a1".to_owned(), vec![])])
            .expect_err("撞了必须报错");
        assert!(
            err.message.contains("机型 id 撞了"),
            "实测：{}",
            err.message
        );
        assert!(
            err.message.contains("A1") && err.message.contains("a1"),
            "要说清撞的是哪两个：{}",
            err.message
        );

        // 版本 id 撞（机型内 FAST vs fast）；**不同机型的同名版本是合法的**
        let err = check_unique_ids(&[(
            "A1".to_owned(),
            vec!["STANDARD".to_owned(), "fast".to_owned(), "FAST".to_owned()],
        )])
        .expect_err("机型内撞版本 id 必须报错");
        assert!(
            err.message.contains("版本 id 撞了"),
            "实测：{}",
            err.message
        );

        // P1S 与 X1C 都有 lite —— 机型内唯一就够，跨机型同名不是错
        check_unique_ids(&[
            ("P1S".to_owned(), vec!["LITE".to_owned()]),
            ("X1C".to_owned(), vec!["lite".to_owned()]),
        ])
        .expect("不同机型的同名版本不该报错");
    }

    /// 加载期同一道闸：**从盘上读出来的数据撞 id 也一样拦**（副本上改，不碰真数据）
    #[test]
    fn loading_a_directory_with_case_only_collisions_fails() {
        let tree = crate::presetdata::testdata::minimal_presets_tree();

        // 机型 id 撞：另写一个文件，里面的 id 只差大小写
        let collide = tree.path().join("machines").join("TEST_COLLIDE.toml");
        crate::fsx::atomic::atomic_write(
            &collide,
            format!(
                "id = '{}'\ndisplay = '撞名机'\nbrand = 'Bambu Lab'\n",
                tree.machine.to_lowercase()
            )
            .as_bytes(),
        )
        .unwrap();
        let err = Catalog::load_from(tree.path()).expect_err("撞机型 id 必须整目录拒载");
        assert!(
            err.message.contains("机型 id 撞了"),
            "实测：{}",
            err.message
        );
        std::fs::remove_file(&collide).unwrap();

        // 版本 id 撞：往机型文件尾部 append 一个只差大小写的版本
        let at = tree.machine_file();
        let mut text = std::fs::read_to_string(&at).unwrap();
        text.push_str(&format!(
            "\n[[versions]]\nid = '{}'\nname = '撞名版'\n",
            tree.version_with_assets.to_lowercase()
        ));
        crate::fsx::atomic::atomic_write(&at, text.as_bytes()).unwrap();
        let err = Catalog::load_from(tree.path()).expect_err("机型内撞版本 id 必须整目录拒载");
        assert!(
            err.message.contains("版本 id 撞了"),
            "实测：{}",
            err.message
        );
    }

    /* ---------- 复制版本（b05 Task 14.3） ---------- */

    /// **复制版本只写版本定义**：除 id 与名称外与模板逐格相同（各册译名、角标、
    /// 说明、套餐指向都跟着走）。落盘后从盘上重读核对（副本上改，不碰真数据）
    #[test]
    fn copy_version_writes_the_definition_only() {
        let tree = crate::presetdata::testdata::minimal_presets_tree();
        let mut c = Catalog::load_from(tree.path()).expect("最小树读得通");
        let template = c
            .machine(&tree.machine)
            .expect("机型在")
            .versions
            .iter()
            .find(|v| v.id == tree.version_with_assets)
            .expect("模板版本在")
            .clone();

        c.machine_mut(&tree.machine)
            .unwrap()
            .copy_version(&template.id, "COPYTEST", "复制测试", Some("新标签"), None)
            .expect("复制得出来");
        c.write_machine(&tree.machine).expect("落盘");

        let c2 = Catalog::load_from(tree.path()).expect("重读");
        let m2 = c2.machine(&tree.machine).unwrap();
        let nv = m2
            .versions
            .iter()
            .find(|v| v.id == "COPYTEST")
            .expect("新版本在");
        assert_eq!(nv.name, "复制测试");
        assert_eq!(nv.tag.as_deref(), Some("新标签"), "调用方给的覆盖优先");
        assert_eq!(
            nv.recommended_bundle.as_deref(),
            template.recommended_bundle.as_deref(),
            "版本 → 套餐的关系随复制走"
        );
        assert_eq!(nv.name_tw, template.name_tw, "繁中那一册照抄");
        assert_eq!(nv.name_ja, template.name_ja, "日文那一册照抄");
        assert_eq!(nv.description.as_deref(), template.description.as_deref());
        assert_eq!(nv.description_ja, template.description_ja);
        assert_eq!(nv.image, template.image, "版图照抄");
        assert_eq!(m2.versions.len(), 3, "原有两版一台不少");

        // 反向：重名、非法 id、模板不存在，一个都进不来
        let m = c.machine_mut(&tree.machine).unwrap();
        assert!(m
            .copy_version(&template.id, "COPYTEST", "x", None, None)
            .is_err());
        assert!(m
            .copy_version(&template.id, "bad-id", "x", None, None)
            .is_err());
        assert!(m
            .copy_version("NO_SUCH", "COPYTEST2", "x", None, None)
            .is_err());
    }

    /// 判据的判据。`one_edit_only` 是个会被三种改动共用的工具，
    /// **它自己错了的话，上面那些测试会一起变成空转** ——
    /// 比如实现成"永远返回两个空串"，那么「什么都没删」这类断言就白通过了。
    ///
    /// 四种形状各验一次：纯追加 / 纯删除 / 中间替换 / 完全没变
    #[test]
    fn the_one_edit_judge_reports_the_right_span() {
        // 纯追加（加版本就是这一种）
        let (rm, ins) = one_edit_only("abc\ndef\n", "abc\ndef\nghi\n");
        assert!(rm.is_empty());
        assert_eq!(ins, "ghi\n");

        // 纯删除（删版本会是这一种）—— 前缀断言在这里直接失效，这一条不会
        let (rm, ins) = one_edit_only("abc\ndef\nghi\n", "abc\nghi\n");
        assert_eq!(rm, "def\n");
        assert!(ins.is_empty());

        // 中间替换（改一个字段）
        let (rm, ins) = one_edit_only("a = 1\nb = 2\n", "a = 9\nb = 2\n");
        assert_eq!(rm, "1");
        assert_eq!(ins, "9");

        // 完全没变 —— 两边都空
        let (rm, ins) = one_edit_only("same\n", "same\n");
        assert!(rm.is_empty() && ins.is_empty());

        // 中文不许被劈成半个字（机型名与版本名都是中文）
        let (rm, ins) = one_edit_only("name = '标准版'\n", "name = '快拆版'\n");
        assert!(rm.chars().count() > 0 && ins.chars().count() > 0);
        assert!(rm.contains('标') || rm.contains('准'), "切坏了：{rm:?}");
    }

    /* ---------- 「加一台机型」 ---------- */

    /// **写出来的东西必须能被自己的 loader 读回去。**
    ///
    /// 这是本条独有的风险：加版本是往一个已经合法的文件里插东西，
    /// 而加机型是**从零造一个文件** —— 少写一个必需字段就会造出一个读不回来的垃圾，
    /// 而那种失败在"写入成功"这一层看不出来
    #[test]
    fn a_new_machine_file_can_be_read_back_by_our_own_loader() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        c.add_machine("TEST_X9", "Bambu Lab", "测试机 X9")
            .expect("加得上");

        // **从盘上重读**，走完整的 loader
        let c2 = Catalog::load_from(tmp.path()).expect("重读整个目录");
        let m = c2.machine("TEST_X9").expect("新机型必须读得回来");
        assert_eq!(m.display, "测试机 X9");
        assert_eq!(m.brand, "Bambu Lab");
        // 零版本、无尺寸、无禁区 —— 一台刚建出来的机型就该是这样
        assert!(m.versions.is_empty());
        assert!(!m.has_dimensions);
        assert_eq!(c2.zones("TEST_X9").map_or(0, <[_]>::len), 0);
        // 其余字段留空不写，不是空串
        assert!(m.default_bundle.is_none() && m.image.is_none() && m.icon.is_none());
        assert!(m.external_aliases.is_empty());

        // 原有五台一台没少，而且顺序仍然照文件名（新建之后的顺序要和重启之后一样）
        assert_eq!(c2.machines().len(), 6);
        let ids: Vec<&str> = c2.machines().iter().map(|m| m.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "顺序不是稳定的：{ids:?}");

        // 新建之后**不重读**也能立刻看到（界面依赖这个）
        assert!(c.machine("TEST_X9").is_some());
        assert_eq!(c.machines().len(), 6);
    }

    /// **绝不覆盖已存在的文件。** 这是本条唯一的不可逆风险
    #[test]
    fn adding_a_machine_refuses_to_overwrite_an_existing_file() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        let a1 = tmp.path().join("machines").join("A1.toml");
        let before = std::fs::read_to_string(&a1).unwrap();

        // 走「ID 已存在」这条：先被 `machine()` 查重拦下
        let e = c
            .add_machine("A1", "Bambu Lab", "冒牌 A1")
            .expect_err("该被拒");
        assert!(e.message.contains("A1"));
        assert_eq!(
            std::fs::read_to_string(&a1).unwrap(),
            before,
            "A1.toml 被动了"
        );

        // 再走「文件已存在但内存里没这台机型」这条 —— 那是 `create_new` 兜的底。
        // 手动造出这个状态：盘上有文件，但 Catalog 是在它出现之前加载的
        let ghost = tmp.path().join("machines").join("GHOST.toml");
        atomic_write(&ghost, b"id = 'GHOST'\n").unwrap();
        let e2 = c
            .add_machine("GHOST", "Bambu Lab", "幽灵")
            .expect_err("文件已存在就该拒");
        assert!(
            e2.message.contains("GHOST.toml"),
            "要说出是哪个文件：{}",
            e2.message
        );
        assert_eq!(
            std::fs::read_to_string(&ghost).unwrap(),
            "id = 'GHOST'\n",
            "已存在的文件被覆盖了 —— 这是不可逆的数据丢失"
        );
    }

    /// ID 撞上别名也要拒。用真数据里的 `A1C`（A1 的外部别名）
    #[test]
    fn a_machine_id_that_collides_with_an_alias_is_refused() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        assert!(
            c.machine("A1")
                .unwrap()
                .external_aliases
                .contains(&"A1C".to_owned()),
            "前提变了：A1 不再有 A1C 这个别名，这条测试要重写"
        );

        let e = c
            .add_machine("A1C", "Bambu Lab", "撞别名的")
            .expect_err("该被拒");
        assert!(
            e.message.contains("A1C") && e.message.contains("A1"),
            "{}",
            e.message
        );
        // 文件**一个都没建**
        assert!(!tmp.path().join("machines").join("A1C.toml").exists());
        assert_eq!(c.machines().len(), 5, "被拒的调用改动了状态");
    }

    /// 三条格式拒绝，每条有自己的话
    #[test]
    fn adding_a_machine_refuses_bad_input_with_a_reason() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        let empty = c.add_machine("", "B", "D").expect_err("空 ID");
        let no_display = c.add_machine("OK1", "B", "").expect_err("空显示名");
        let no_brand = c.add_machine("OK2", "", "D").expect_err("空品牌");
        // 带斜杠的 ID 尤其要拦：它会变成文件名
        let slash = c.add_machine("A/B", "B", "D").expect_err("非法字符");

        let msgs = [&empty, &no_display, &no_brand, &slash].map(|e| e.message.clone());
        for (i, a) in msgs.iter().enumerate() {
            assert!(!a.is_empty());
            for b in &msgs[i + 1..] {
                assert_ne!(a, b, "两种错说了同一句话");
            }
        }
        // 一个文件都没建出来
        let n = std::fs::read_dir(tmp.path().join("machines"))
            .unwrap()
            .count();
        assert_eq!(n, 5, "被拒的调用建出了文件");
    }

    /// 引号风格的判据自己也要被验一次。
    ///
    /// 它用的是 `set_repr_unchecked`（**不校验** repr 与值是否一致），
    /// 所以 `can_be_literal` 错一点就会写出非法 TOML 或值被悄悄改掉。
    /// 判据：写出去再读回来，**值必须一模一样**
    #[test]
    fn literal_quoting_never_changes_the_value_it_writes() {
        let cases = [
            "标准版",        // 中文，能用单引号
            "A1 fast",       // 带空格
            "it's local",    // **含单引号 → 必须退回双引号**
            "line1\nline2",  // 含换行 → 退回双引号
            "tab\there",     // 控制字符
            "quote\"inside", // 含双引号，但能用单引号
            "both'and\"",    // 两种都有
        ];
        for c in cases {
            let mut doc = DocumentMut::new();
            doc["k"] = literal_str(c);
            let text = doc.to_string();
            // 写出去的必须是合法 TOML，而且读回来的值一字不差
            let back: DocumentMut = text
                .parse()
                .unwrap_or_else(|e| panic!("写出了非法 TOML：{text:?} / {e}"));
            assert_eq!(
                back["k"].as_str(),
                Some(c),
                "值被表示形式改掉了：写的 {c:?}，读回 {:?}（文本 {text:?}）",
                back["k"].as_str()
            );
            // 能用字面量的就该用字面量 —— 否则这个函数等于没起作用
            if can_be_literal(c) {
                assert!(
                    text.contains(&format!("'{c}'")),
                    "该用单引号却没有：{text:?}"
                );
            }
        }
    }

    /* ---------- 「改一格」 ---------- */

    /// 改一个值 = `one_edit_only` 的**第三种形状**：两边都非空。
    ///
    /// 顺带盯一件前两条没碰到的事：**改完之后引号风格会不会漂**。
    /// 真数据全用单引号（`name = '标准版'`），而 `toml_edit::value()` 默认输出双引号 ——
    /// 如果漂了，这条测试会把实际输出打出来，那是个要正面决定的事，不是"反正能跑"
    #[test]
    fn editing_one_field_replaces_exactly_that_span() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        let before = c.machine("A1").unwrap().to_toml();
        let v0 = c.machine("A1").unwrap().versions[0].id.clone();

        c.machine_mut("A1")
            .unwrap()
            .set_version_field(&v0, VersionField::Name, Some("改过的名字"))
            .expect("改得动");
        c.write_machine("A1").expect("写回");

        let c2 = Catalog::load_from(tmp.path()).expect("重读");
        let m = c2.machine("A1").unwrap();
        assert_eq!(m.versions[0].name, "改过的名字");
        assert_eq!(m.versions[0].id, v0, "改名字不该动 ID");
        assert_eq!(m.versions.len(), 3, "版本数变了");

        // 两边都非空 —— 这就是"替换"的形状
        let (removed, inserted) = one_edit_only(&before, &m.to_toml());
        assert!(!removed.is_empty() && !inserted.is_empty(), "不是替换形状");
        assert!(
            inserted.contains("改过的名字"),
            "新值不在插入段：{inserted:?}"
        );
        // **别的字段一个都不许进这次改动的范围**
        assert!(
            !removed.contains("[[versions]]"),
            "波及了整个块：{removed:?}"
        );

        // **引号风格**：真数据全用单引号。这一条是拿来**测量**的 ——
        // 通过说明 `toml_edit` 跟着原文；失败就打出实际输出，那时要正面决定
        // 是接受风格漂移，还是显式保留原来的表示
        let line = m
            .to_toml()
            .lines()
            .find(|l| l.contains("改过的名字"))
            .expect("改完的那一行")
            .to_owned();
        assert!(
            line.contains('\'') && !line.contains('"'),
            "引号风格漂了（真数据是单引号，写出来是）：{line}"
        );
    }

    /// **改中文 ⇒ 那三册记成「待重写」；重写某一册 ⇒ 那一册销账**（2026-11-14）。
    ///
    /// 作者的原话：「我的一些改了多语言的中文的，怎么让 AI 知道我改了？」——
    /// 这份台账就是那个"知道"：界面上标出来，`npm run translations:todo` 出清单。
    /// 三条边界一起钉住：中文没变不留痕、空着的译册不算欠账、写过就销账。
    #[test]
    fn changing_the_chinese_marks_the_three_translations_stale() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        /* 挑一版三册名字都填过的 —— 空着的不该被记成欠账（空 = 回落中文） */
        let vid = c
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| {
                v.name_en.as_deref().is_some_and(|s| !s.trim().is_empty())
                    && v.name_tw.as_deref().is_some_and(|s| !s.trim().is_empty())
                    && v.name_ja.as_deref().is_some_and(|s| !s.trim().is_empty())
            })
            .map(|v| v.id.clone())
            .expect("A1 该有一版三册名字都填过");

        /* 真数据里这一版可能已经带着欠账（之前改过中文）—— 本条只看这一笔新增了什么 */
        if let Some(v) = c
            .machine_mut("A1")
            .unwrap()
            .versions
            .iter_mut()
            .find(|v| v.id == vid)
        {
            v.stale_translations.clear();
        }

        /* ① 只改中文 → 三册全记上 */
        c.machine_mut("A1")
            .unwrap()
            .set_version_field(&vid, VersionField::Name, Some("改过的名字"))
            .expect("改得动");
        c.write_machine("A1").expect("写回");
        let c2 = Catalog::load_from(tmp.path()).expect("重读");
        let v2 = c2
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == vid)
            .unwrap()
            .clone();
        let mut got = v2.stale_translations.clone();
        got.sort();
        assert_eq!(
            got,
            vec!["nameEn", "nameJa", "nameTw"],
            "改中文该把那三册都记上"
        );
        assert!(
            c2.machine("A1")
                .unwrap()
                .to_toml()
                .contains("staleTranslations"),
            "台账要落进 TOML 才给得到 AI"
        );

        /* ② 重写英文名 → 英语那一册销账，另外两册还欠着 */
        let mut c3 = c2;
        c3.machine_mut("A1")
            .unwrap()
            .set_version_field(&vid, VersionField::NameEn, Some("Renamed"))
            .expect("改得动");
        c3.write_machine("A1").expect("写回");
        let c4 = Catalog::load_from(tmp.path()).expect("重读");
        let v4 = c4
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == vid)
            .unwrap();
        assert!(
            !v4.stale_translations.iter().any(|k| k == "nameEn"),
            "重写过就该销账：{:?}",
            v4.stale_translations
        );
        assert_eq!(v4.stale_translations.len(), 2, "另外两册还欠着");

        /* ③ 中文没变（同一个值再写一遍）→ 一册都不记：把刚才那个新名字原样再写一次 */
        let mut c5 = c4;
        c5.machine_mut("A1")
            .unwrap()
            .set_version_field(&vid, VersionField::Name, Some("改过的名字"))
            .expect("改得动");
        c5.write_machine("A1").expect("写回");
        let c6 = Catalog::load_from(tmp.path()).expect("重读");
        let v6 = c6
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == vid)
            .unwrap();
        assert_eq!(
            v6.stale_translations.len(),
            2,
            "中文一个字没变，不该再往台账里加：{:?}",
            v6.stale_translations
        );
        /* ④ 改中文**不会顺手把已有的欠账洗掉** —— 那两册确实还是旧译文 */
        assert!(
            v6.stale_translations.iter().any(|k| k == "nameTw")
                && v6.stale_translations.iter().any(|k| k == "nameJa"),
            "写过一次名称不该把另外两册的欠账洗掉：{:?}",
            v6.stale_translations
        );
    }

    /// 「清空」是**删键**，不是写空串。
    ///
    /// `tag = ''` 和没有 `tag` 这一行在界面上是两件事：
    /// 前者读成「填过，填了个空」，后者是「还没填」
    #[test]
    fn clearing_an_optional_field_removes_the_key_instead_of_writing_an_empty_string() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        // 找一个本来有 tag 的版本
        let (vid, _) = c
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find_map(|v| v.tag.as_ref().map(|t| (v.id.clone(), t.clone())))
            .expect("A1 至少有一版带 tag");

        c.machine_mut("A1")
            .unwrap()
            .set_version_field(&vid, VersionField::Tag, None)
            .expect("清得掉");
        c.write_machine("A1").expect("写回");

        let c2 = Catalog::load_from(tmp.path()).expect("重读");
        let v = c2
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == vid)
            .unwrap();
        assert!(v.tag.is_none());
        // **文件里那一行整行没了**，而不是变成 tag = ''
        let text = c2.machine("A1").unwrap().to_toml();
        assert!(!text.contains("tag = ''"), "写成了空串：\n{text}");
        assert!(!text.contains("tag = \"\""), "写成了空串：\n{text}");
    }

    /// 必填的那几格不许清空，而且**拒绝之后什么都没动**
    #[test]
    fn required_fields_refuse_to_be_cleared() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (_tmp, mut c) = copy_of(&root);
        let before = c.machine("A1").unwrap().to_toml();
        let v0 = c.machine("A1").unwrap().versions[0].id.clone();
        let m = c.machine_mut("A1").unwrap();

        let e1 = m
            .set_version_field(&v0, VersionField::Name, None)
            .expect_err("版本名称不许清空");
        let e2 = m
            .set_field(MachineField::Display, Some("  "))
            .expect_err("显示名不许清空");
        let e3 = m
            .set_field(MachineField::Brand, None)
            .expect_err("品牌不许清空");
        assert!(e1.message.contains("版本名称"), "{}", e1.message);
        assert!(e2.message.contains("显示名"), "{}", e2.message);
        assert!(e3.message.contains("品牌"), "{}", e3.message);
        // 只有空白的输入也算清空 —— 不能靠"非空串"就放过去
        assert_eq!(m.to_toml(), before, "被拒的调用改动了文本");

        // 可选的那几格**可以**清空 —— 对照组，证明上面拦的是"必填"不是"全部"
        m.set_field(MachineField::Icon, None).expect("图标可以清空");
    }

    /// 描述区的两个新字段：地址只收 http(s)，图片按资产 id 数组落盘、重读与清空
    #[test]
    fn description_url_and_images_round_trip() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        let v0 = c.machine("A1").unwrap().versions[0].id.clone();

        let m = c.machine_mut("A1").unwrap();
        assert!(
            m.set_version_field(
                &v0,
                VersionField::DescriptionUrl,
                Some("ftp://example.com/model")
            )
            .is_err(),
            "非 http(s) 地址不该落盘"
        );
        m.set_version_field(
            &v0,
            VersionField::DescriptionUrl,
            Some("https://example.com/model"),
        )
        .expect("https 地址可写");
        let ids = vec!["a1-image".to_owned(), "a1-icon".to_owned()];
        m.set_version_field(
            &v0,
            VersionField::DescriptionImages,
            Some(&serde_json::to_string(&ids).unwrap()),
        )
        .expect("图片数组可写");
        c.write_machine("A1").expect("写回");

        let mut c2 = Catalog::load_from(tmp.path()).expect("重读");
        let v = c2
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == v0)
            .unwrap();
        assert_eq!(
            v.description_url.as_deref(),
            Some("https://example.com/model")
        );
        assert_eq!(v.description_images, ids);

        let m = c2.machine_mut("A1").unwrap();
        m.set_version_field(&v0, VersionField::DescriptionUrl, None)
            .expect("地址可清空");
        m.set_version_field(&v0, VersionField::DescriptionImages, Some("[]"))
            .expect("图片可清空");
        c2.write_machine("A1").expect("写回");

        let c3 = Catalog::load_from(tmp.path()).expect("再重读");
        let v = c3
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == v0)
            .unwrap();
        assert!(v.description_url.is_none());
        assert!(v.description_images.is_empty());
        let text = c3.machine("A1").unwrap().to_toml();
        assert!(!text.contains("descriptionUrl"), "清空应删键：\n{text}");
        assert!(!text.contains("descriptionImages"), "清空应删键：\n{text}");
    }

    /// 删除的**形状**：`one_edit_only` 的插入段必须为空。
    ///
    /// 这正是「新文本以旧文本为前缀」那条判据换掉的理由 —— 它在这里根本不成立
    #[test]
    fn removing_a_version_deletes_one_block_and_touches_nothing_else() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        let before = c.machine("A1").unwrap().to_toml();
        // 删中间那一个 —— 删末尾那个会让"前缀"判据碰巧也通过，测不出东西
        let victim = c.machine("A1").unwrap().versions[1].id.clone();
        let survivors: Vec<String> = c
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .filter(|v| v.id != victim)
            .map(|v| v.id.clone())
            .collect();

        c.machine_mut("A1")
            .unwrap()
            .remove_version(&victim)
            .expect("删得掉");
        c.write_machine("A1").expect("写回");

        let c2 = Catalog::load_from(tmp.path()).expect("重读");
        let m = c2.machine("A1").unwrap();
        let now: Vec<String> = m.versions.iter().map(|v| v.id.clone()).collect();
        assert_eq!(now, survivors, "剩下的版本或顺序不对");

        let (removed, inserted) = one_edit_only(&before, &m.to_toml());
        assert!(inserted.trim().is_empty(), "删除却插入了东西：{inserted:?}");
        assert!(
            removed.contains(&victim),
            "删掉的那段里没有它的 id：{removed:?}"
        );
        // 别的版本的 id 不许出现在被删掉的那一段里
        for s in &survivors {
            assert!(!removed.contains(s), "把 {s} 一起删掉了");
        }
    }

    /// 删不存在的版本要报错，**而且什么都不动**
    #[test]
    fn removing_a_missing_version_changes_nothing() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (_tmp, mut c) = copy_of(&root);
        let before = c.machine("A1").unwrap().to_toml();
        let n = c.machine("A1").unwrap().versions.len();

        let e = c
            .machine_mut("A1")
            .unwrap()
            .remove_version("NOPE")
            .expect_err("该报错");
        assert!(
            e.message.contains("NOPE") && e.message.contains("A1"),
            "{}",
            e.message
        );
        assert_eq!(c.machine("A1").unwrap().versions.len(), n);
        assert_eq!(c.machine("A1").unwrap().to_toml(), before, "文本被动了");
    }

    /// **允许删到零版本。** 零版本机型是合法的中间状态（刚建出来的就是），
    /// 在这一层拦住等于把一个可恢复的状态说成非法 —— 生成那一步才该拦
    #[test]
    fn removing_the_last_version_is_allowed_and_leaves_a_readable_file() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (tmp, mut c) = copy_of(&root);
        // P1S 实测只有一个版本
        let only = c.machine("P1S").unwrap().versions[0].id.clone();
        assert_eq!(c.machine("P1S").unwrap().versions.len(), 1, "前提变了");

        c.machine_mut("P1S")
            .unwrap()
            .remove_version(&only)
            .expect("该允许");
        c.write_machine("P1S").expect("写回");

        // 关键：**删空之后文件还得读得回来**（不能留下一个坏掉的 TOML）
        let c2 = Catalog::load_from(tmp.path()).expect("删空之后整个目录还要读得通");
        let m = c2.machine("P1S").expect("机型本身还在");
        assert!(m.versions.is_empty());
        assert_eq!(m.display, "P1S", "别的字段被带走了");
    }

    /// 加一个版本 = 往机型文件里插一个 `[[versions]]` 块。
    ///
    /// **三条一起断言**：新版本在、别的版本一个没动、**除了插进去的那一段别处逐字节不变**。
    /// 只断言"新版本在"的话，一个把整个文件重排了的实现也会通过 ——
    /// 而那种实现会让每次保存的 diff 变成一片红
    #[test]
    fn adding_a_version_inserts_one_block_and_touches_nothing_else() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (_tmp, mut c) = copy_of(&root);
        let before = c.machine("A1").unwrap().to_toml();
        let before_ids: Vec<String> = c
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .map(|v| v.id.clone())
            .collect();

        c.machine_mut("A1")
            .unwrap()
            .add_version("TEST_NEW", "本地新版本")
            .expect("加得上");
        c.write_machine("A1").expect("写回");

        // 从盘上重读 —— 断言的是**落盘的结果**，不是内存里的样子
        let c2 = Catalog::load_from(_tmp.path()).expect("重读");
        let m = c2.machine("A1").unwrap();
        assert_eq!(m.versions.len(), before_ids.len() + 1);
        let v = m.versions.last().unwrap();
        assert_eq!(v.id, "TEST_NEW");
        assert_eq!(v.name, "本地新版本");
        // 三个可选字段**留空不写**，不是写成空串
        assert!(v.recommended_bundle.is_none() && v.tag.is_none() && v.description.is_none());

        // 原有版本原封不动
        let now_ids: Vec<String> = m.versions.iter().map(|v| v.id.clone()).collect();
        assert_eq!(
            &now_ids[..before_ids.len()],
            &before_ids[..],
            "原有版本被动了"
        );

        // **只动一处**：什么都没删，插进去的那一段里有新版本的 id 与名字
        let (removed, inserted) = one_edit_only(&before, &m.to_toml());
        assert!(
            removed.trim().is_empty(),
            "加一个版本却删掉了东西：{removed:?}"
        );
        assert!(
            inserted.contains("TEST_NEW"),
            "插入段不含新 id：{inserted:?}"
        );
        assert!(inserted.contains("本地新版本"));
    }

    /// 四条拒绝路径。**每一条都要有自己的话**，不能都回一句「参数不对」
    #[test]
    fn adding_a_version_refuses_bad_input_with_a_reason() {
        let Some((root, _c)) = catalog() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let (_tmp, mut c) = copy_of(&root);
        let m = c.machine_mut("A1").unwrap();

        let empty_id = m.add_version("", "名字").expect_err("空 ID 该被拒");
        let empty_name = m.add_version("OK_ID", "").expect_err("空名字该被拒");
        let bad_chars = m.add_version("有中文", "名字").expect_err("非法字符该被拒");
        let dup = m
            .add_version("STANDARD", "名字")
            .expect_err("重复 ID 该被拒");

        for (what, e) in [
            ("空 ID", &empty_id),
            ("空名字", &empty_name),
            ("非法字符", &bad_chars),
            ("重复", &dup),
        ] {
            assert!(!e.message.is_empty(), "{what} 没给出原因");
        }
        assert!(dup.message.contains("STANDARD"), "重复要点名是哪个 ID");
        assert_ne!(empty_id.message, empty_name.message, "两种错说了同一句话");

        // 一条都没加进去：**拒绝要在改动之前**，不能先加后回滚
        assert_eq!(m.versions.len(), 3, "被拒的调用改动了状态");
        assert!(!m.to_toml().contains("OK_ID"));
    }
}
