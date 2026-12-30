//! 「校准路径」页的草稿后端：读写 `presets/calib-strokes.toml`。
//!
//! 这份文件是工作台「校准路径」页的**可再编辑草稿**（按盘存线条 + 走法参数），
//! 随仓库走、**不进 `presets/assets/**`、不登记资产库、不触发预设交付链**。
//! 与标注源稿同一条定位；与教程页同一条写盘路线：真源 / 影子树 / 基准三处同字节原子写，
//! 之后别的页保存时事务差集不会把这份重新盖回旧内容。
//!
//! 这一页不参与参数草稿 / 结构事务栈：页头「保存改动」由 `CalibPathPage` 自己登记
//! （`usePageActions`），一次保存 = 整份文档替换；文件不存在不是错误（返回空盘表 + 默认参数）。
//!
//! ★ 2026-12-25：这里**只管草稿层**。草稿要变成后处理真正读取的正式配置，必须另走
//! [`super::calib_apply`] 的「应用为正式配置」事务（校验 → 差异 → 确认），本模块任何写都
//! 不碰 `presets/calibration_models.toml` 与 OTA 副本。

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;
use crate::ipc::traced;

use super::{with_ctx, with_ctx_mut, Ctx};

pub const CALIB_STROKES_FILE: &str = "calib-strokes.toml";

/// 每条标准线默认派生的 4 条平行胶线垂直偏移（mm，间距 0.05，关于原线对称）。
/// 与后处理 `postproc/calib_models.rs` 的 `MAX_STROKE_OFFSETS` 校验口径配套。
pub const DEFAULT_STROKE_OFFSETS: [f64; 4] = [-0.075, -0.025, 0.025, 0.075];

const HEADER: &str = "# 校准路径草稿（工作台「校准路径」页保存；按盘存线条与走法参数，不进交付链）\n# 坐标 STL 原始 mm（相对模型左下角）\n\n";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalibStroke {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

fn default_ring_offset_step() -> f64 {
    0.2
}

fn default_ring_segments() -> usize {
    24
}

fn default_ring_fill_gap() -> f64 {
    0.4
}

fn default_ring_order() -> String {
    "shortest".to_owned()
}

fn default_ring_start() -> String {
    "center".to_owned()
}

/// 圆环阵列草稿/正式配置参数（与后处理 `calib_models::RingGrid` 同名字段）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RingGridDoc {
    pub center_x: f64,
    pub center_y: f64,
    pub columns: usize,
    pub rows: usize,
    pub spacing: f64,
    pub radius: f64,
    /// 内部填充间距（mm）：0 = 只画外圈；>0 = 从外圈向内连续螺线填到圆心。
    #[serde(default = "default_ring_fill_gap")]
    pub fill_gap: f64,
    #[serde(default = "default_ring_offset_step")]
    pub offset_step_x: f64,
    #[serde(default = "default_ring_offset_step")]
    pub offset_step_y: f64,
    #[serde(default = "default_ring_segments")]
    pub segments: usize,
    #[serde(default = "default_ring_order")]
    pub order: String,
    #[serde(default = "default_ring_start")]
    pub start: String,
}

/// 矩形涂胶参数（第 7 盘 xrect 用）：坐标为 3MF 网格归零后的模型局部 mm。
///
/// **中间矩形为基准**：`centerX/centerY` 是中间那颗矩形的中心（默认模型中心
/// 71.75 / 13.5306，正好对齐中间垫块），改步距不会挪动它；左右按
/// `(i − 中心下标) × (pitch + offsetStep)` 对称展开，`pitch = 15` 是垫块中心距，
/// `offsetStep` 是每列相对垫块的偏移步距（默认 0.2，可设 2/1/0.5/0.2）。
/// `rectW/rectH` 就是给定路径外框（10.679×21.674，不额外放大/不按线宽补偿）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RectGlueDoc {
    pub rect_w: f64,
    pub rect_h: f64,
    pub count: usize,
    pub center_x: f64,
    pub center_y: f64,
    /// 基准间距（模型垫块中心距 mm）。
    pub pitch: f64,
    /// 每列相对垫块中心的偏移步距（mm）：相邻矩形中心距 = pitch + offsetStep。
    pub offset_step: f64,
    /// 最右槽位先预留（占位但不生成涂胶路径；0.2 精度为 true）。
    #[serde(default)]
    pub reserve_right: bool,
    /// 内圈相对外圈的单边内缩。
    pub loop_inset: f64,
    /// 45° 之字填充区域相对外圈的单边内缩。
    pub fill_inset: f64,
    /// 填充线相邻间距（沿边界步进）。
    pub fill_step: f64,
}

/// Z 涂胶的一排小方格（与后处理 `calib_models::GlueRow` 同义）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ZGlueRowDoc {
    pub x: f64,
    pub y: f64,
    pub spacing: f64,
    pub count: usize,
    pub offsets: Vec<f64>,
}

/// 旧式 Z 档每格高度偏移：与 `postproc::disk::calibration::generate_z_offset_calibration_new`
/// 的 `z_accumulate = 0.5` 起步、每格 -= 0.1 逐位一致（11 格即 +0.5 … -0.5，依次往下压）。
/// 派生与校验共用这一份，杜绝工作台草稿里出现全 0 的假偏移序列。
pub(crate) fn legacy_z_offsets(count: usize) -> Vec<f64> {
    (0..count)
        .map(|i| (5_i64 - i as i64) as f64 / 10.0)
        .collect()
}

/// Z 偏移涂胶格子参数（与后处理 `calib_models::GlueConfig` 同名字段）。
///
/// 旧式档（无 `[models.glue]`）也折算成同一形状：一排、`offsets` 由 [`legacy_z_offsets`]
/// 派生（只读，不写回档表），写回时只改 `datumX/datumY/squareSpacing/squareCount`（`legacy = true`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ZGlueDoc {
    pub square_w: f64,
    pub square_h: f64,
    pub shift_x: f64,
    pub shift_y: f64,
    pub rows: Vec<ZGlueRowDoc>,
    #[serde(default)]
    pub legacy: bool,
    /// 3MF 网格最小角 → 挤出包围盒左下角（Δ），只用于工作台显示换算，不写回档表。
    #[serde(default)]
    pub mesh_datum_x: f64,
    #[serde(default)]
    pub mesh_datum_y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibBoardDoc {
    /// 盘的稳定标识（旧盘 `assetId::plate.name`；同名第 7 盘带 `#p7` 后缀）
    pub key: String,
    /// 直线清单（EASE1 等线条盘用；圆环盘 / 矩形盘为空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<CalibStroke>,
    /// 圆环阵列（wPlane.005 圆环盘用；线条盘为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_grid: Option<RingGridDoc>,
    /// 矩形涂胶（第 7 盘 xrect 用；其它盘为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect_glue: Option<RectGlueDoc>,
    /// Z 涂胶格子（Z / Z EASE / 粗略校准板用；其它盘为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_glue: Option<ZGlueDoc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibWalkOptDoc {
    pub round_trip: bool,
    pub right_angle: bool,
    pub no_dwell: bool,
    pub show_path: bool,
    pub stroke_speed: f64,
    pub travel_speed: f64,
    pub first_layer: f64,
    pub stroke_z: f64,
    pub lift_z: f64,
    pub dwell: f64,
    pub order: String,
    /// 相对每条标准线的垂直偏移列表（mm），有序；空 = 回退 `roundTrip` 单线来回。
    #[serde(default)]
    pub stroke_offsets: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibStrokesDoc {
    pub opt: CalibWalkOptDoc,
    pub boards: Vec<CalibBoardDoc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibStrokesView {
    pub path: String,
    pub doc: CalibStrokesDoc,
}

fn default_opt() -> CalibWalkOptDoc {
    CalibWalkOptDoc {
        round_trip: true,
        right_angle: true,
        no_dwell: true,
        show_path: true,
        stroke_speed: 0.0,
        travel_speed: 150.0,
        first_layer: 0.2,
        stroke_z: 0.0,
        lift_z: 3.0,
        dwell: 3.0,
        order: "seq".to_owned(),
        stroke_offsets: DEFAULT_STROKE_OFFSETS.to_vec(),
    }
}

fn empty_doc() -> CalibStrokesDoc {
    CalibStrokesDoc {
        opt: default_opt(),
        boards: Vec::new(),
    }
}

fn view_of(doc: CalibStrokesDoc) -> CalibStrokesView {
    CalibStrokesView {
        path: format!("presets/{CALIB_STROKES_FILE}"),
        doc,
    }
}

fn read_doc(root: &Path) -> Result<CalibStrokesDoc, AppError> {
    let path = root.join(CALIB_STROKES_FILE);
    if !path.is_file() {
        return Ok(empty_doc());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| AppError::io(format!("读不进 {}：{e}", path.display())))?;
    toml_edit::de::from_str(&text)
        .map_err(|e| AppError::corrupted(format!("{} 形状不对：{e}", path.display())))
}

/// 与后处理 `validate_xy_pattern` 同一口径：有限数、趟数上限。
pub(crate) fn check_stroke_offsets(v: &[f64]) -> Result<(), AppError> {
    const MAX: usize = 16;
    if v.len() > MAX {
        return Err(AppError::invalid_argument(format!(
            "strokeOffsets 最多 {MAX} 趟，收到 {}",
            v.len()
        )));
    }
    for (i, o) in v.iter().enumerate() {
        if !o.is_finite() {
            return Err(AppError::invalid_argument(format!(
                "strokeOffsets[{i}] 必须是有限数，收到 {o}"
            )));
        }
    }
    Ok(())
}

pub(crate) fn check_ring_grid(key: &str, rg: &RingGridDoc) -> Result<(), AppError> {
    if !(rg.center_x.is_finite() && rg.center_y.is_finite()) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.centerX/centerY 必须是有限数，收到 {}, {}",
            rg.center_x, rg.center_y
        )));
    }
    if rg.columns == 0 || rg.rows == 0 || rg.columns > 64 || rg.rows > 64 {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.columns/rows 必须在 1..=64，收到 {}, {}",
            rg.columns, rg.rows
        )));
    }
    if !(rg.spacing.is_finite() && rg.spacing > 0.0) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.spacing 必须是正数，收到 {}",
            rg.spacing
        )));
    }
    if !(rg.radius.is_finite() && rg.radius > 0.0) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.radius 必须是正数，收到 {}",
            rg.radius
        )));
    }
    if !(rg.offset_step_x.is_finite() && rg.offset_step_y.is_finite()) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.offsetStepX/offsetStepY 必须是有限数，收到 {}, {}",
            rg.offset_step_x, rg.offset_step_y
        )));
    }
    if !(3..=256).contains(&rg.segments) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.segments 必须在 3..=256，收到 {}",
            rg.segments
        )));
    }
    if !matches!(rg.order.as_str(), "shortest" | "row" | "col") {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.order 只能是 shortest / row / col，收到 {}",
            rg.order
        )));
    }
    if !matches!(rg.start.as_str(), "center" | "first") {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.start 只能是 center / first，收到 {}",
            rg.start
        )));
    }
    if !(rg.fill_gap.is_finite() && rg.fill_gap >= 0.0 && rg.fill_gap <= 50.0) {
        return Err(AppError::invalid_argument(format!(
            "盘 {key} 的 ringGrid.fillGap 必须在 0..=50（0 = 只画外圈），收到 {}",
            rg.fill_gap
        )));
    }
    Ok(())
}

/// 校验矩形涂胶参数：有限数、正尺寸、数量与内缩不越界。
pub(crate) fn check_rect_glue(key: &str, rg: &RectGlueDoc) -> Result<(), AppError> {
    let err = |field: &str, detail: String| -> AppError {
        AppError::invalid_argument(format!("盘 {key} 的 rectGlue.{field} {detail}"))
    };
    if !(rg.rect_w.is_finite() && rg.rect_w > 0.0) {
        return Err(err("rectW", format!("必须是正数，收到 {}", rg.rect_w)));
    }
    if !(rg.rect_h.is_finite() && rg.rect_h > 0.0) {
        return Err(err("rectH", format!("必须是正数，收到 {}", rg.rect_h)));
    }
    if rg.count == 0 || rg.count > 64 {
        return Err(err("count", format!("必须在 1..=64，收到 {}", rg.count)));
    }
    if !(rg.center_x.is_finite() && rg.center_y.is_finite()) {
        return Err(err(
            "centerX/centerY",
            format!("必须是有限数，收到 {}, {}", rg.center_x, rg.center_y),
        ));
    }
    if !(rg.pitch.is_finite() && rg.pitch > 0.0) {
        return Err(err("pitch", format!("必须是正数，收到 {}", rg.pitch)));
    }
    if !(rg.offset_step.is_finite() && rg.offset_step >= 0.0 && rg.offset_step < 10.0) {
        return Err(err(
            "offsetStep",
            format!("必须在 0..10 之间，收到 {}", rg.offset_step),
        ));
    }
    let half_min = rg.rect_w.min(rg.rect_h) / 2.0;
    if !(rg.loop_inset.is_finite() && rg.loop_inset >= 0.0 && rg.loop_inset < half_min) {
        return Err(err(
            "loopInset",
            format!("必须在 0..{half_min} 之间，收到 {}", rg.loop_inset),
        ));
    }
    if !(rg.fill_inset.is_finite() && rg.fill_inset >= 0.0 && rg.fill_inset < half_min) {
        return Err(err(
            "fillInset",
            format!("必须在 0..{half_min} 之间，收到 {}", rg.fill_inset),
        ));
    }
    if !(rg.fill_step.is_finite() && rg.fill_step > 0.0) {
        return Err(err(
            "fillStep",
            format!("必须是正数，收到 {}", rg.fill_step),
        ));
    }
    Ok(())
}

/// 校验 Z 涂胶格子参数：有限数、正尺寸、排数与每排格数/偏移长度配套。
pub(crate) fn check_z_glue(key: &str, zg: &ZGlueDoc) -> Result<(), AppError> {
    let err = |field: &str, detail: String| -> AppError {
        AppError::invalid_argument(format!("盘 {key} 的 zGlue.{field} {detail}"))
    };
    if !(zg.square_w.is_finite() && zg.square_w > 0.0) {
        return Err(err("squareW", format!("必须是正数，收到 {}", zg.square_w)));
    }
    if !(zg.square_h.is_finite() && zg.square_h > 0.0) {
        return Err(err("squareH", format!("必须是正数，收到 {}", zg.square_h)));
    }
    if !(zg.shift_x.is_finite() && zg.shift_y.is_finite()) {
        return Err(err(
            "shiftX/shiftY",
            format!("必须是有限数，收到 {}, {}", zg.shift_x, zg.shift_y),
        ));
    }
    if !(zg.mesh_datum_x.is_finite() && zg.mesh_datum_y.is_finite()) {
        return Err(err(
            "meshDatumX/meshDatumY",
            format!(
                "必须是有限数，收到 {}, {}",
                zg.mesh_datum_x, zg.mesh_datum_y
            ),
        ));
    }
    if zg.rows.is_empty() || zg.rows.len() > 16 {
        return Err(err(
            "rows",
            format!("必须在 1..=16，收到 {}", zg.rows.len()),
        ));
    }
    for (i, row) in zg.rows.iter().enumerate() {
        if !(row.x.is_finite() && row.y.is_finite() && row.spacing.is_finite()) {
            return Err(err(
                &format!("rows[{i}]"),
                "坐标或间距不是有限数".to_owned(),
            ));
        }
        if row.spacing <= 0.0 {
            return Err(err(&format!("rows[{i}].spacing"), "必须是正数".to_owned()));
        }
        if row.count == 0 || row.count > 64 {
            return Err(err(
                &format!("rows[{i}].count"),
                format!("必须在 1..=64，收到 {}", row.count),
            ));
        }
        if row.offsets.len() != row.count {
            return Err(err(
                &format!("rows[{i}].offsets"),
                format!(
                    "长度必须等于 count（{}），收到 {}",
                    row.count,
                    row.offsets.len()
                ),
            ));
        }
        if !row.offsets.iter().all(|v| v.is_finite()) {
            return Err(err(&format!("rows[{i}].offsets"), "含非有限数".to_owned()));
        }
        /* 旧式档偏移序列由内核公式派生、不写回档表：草稿必须与之逐格一致，防写回全 0 假偏移 */
        if zg.legacy {
            let want = legacy_z_offsets(row.count);
            if row
                .offsets
                .iter()
                .zip(want.iter())
                .any(|(a, b)| (a - b).abs() > 1e-6)
            {
                return Err(err(
                    &format!("rows[{i}].offsets"),
                    format!("旧式档偏移须为 0.5 起步每格 -0.1 的派生序列 {want:?}"),
                ));
            }
        }
    }
    if zg.legacy && zg.rows.len() != 1 {
        return Err(err("rows", "旧式档只能有一排".to_owned()));
    }
    Ok(())
}

fn check_doc(doc: &CalibStrokesDoc) -> Result<(), AppError> {
    if !matches!(doc.opt.order.as_str(), "seq" | "hfirst" | "vfirst") {
        return Err(AppError::invalid_argument(format!(
            "线序只能是 seq / hfirst / vfirst，收到 {}",
            doc.opt.order
        )));
    }
    check_stroke_offsets(&doc.opt.stroke_offsets)?;
    let mut seen = std::collections::HashSet::new();
    for b in &doc.boards {
        if b.key.trim().is_empty() {
            return Err(AppError::invalid_argument("盘标识不能为空".to_owned()));
        }
        if !seen.insert(b.key.as_str()) {
            return Err(AppError::invalid_argument(format!("盘标识重复：{}", b.key)));
        }
        for s in &b.strokes {
            if ![s.x1, s.y1, s.x2, s.y2].iter().all(|v| v.is_finite()) {
                return Err(AppError::invalid_argument(format!(
                    "盘 {} 的线条坐标不是有限数",
                    b.key
                )));
            }
        }
        if let Some(rg) = &b.ring_grid {
            check_ring_grid(&b.key, rg)?;
        }
        if let Some(rg) = &b.rect_glue {
            check_rect_glue(&b.key, rg)?;
        }
        if let Some(zg) = &b.z_glue {
            check_z_glue(&b.key, zg)?;
        }
    }
    Ok(())
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("建不了 {}：{e}", parent.display())))?;
    }
    atomic_write(path, bytes)
        .map_err(|e| AppError::io(format!("写不进 {}：{}", path.display(), e.message)))
}

fn write_in(ctx: &mut Ctx, doc: CalibStrokesDoc) -> Result<CalibStrokesView, AppError> {
    check_doc(&doc)?;
    let body = toml_edit::ser::to_string_pretty(&doc)
        .map_err(|e| AppError::internal(format!("校准路径草稿序列化失败：{e}")))?;
    let bytes = format!("{HEADER}{body}").into_bytes();

    write_bytes(&ctx.real_root.join(CALIB_STROKES_FILE), &bytes)?;
    write_bytes(&ctx.shadow_root.join(CALIB_STROKES_FILE), &bytes)?;
    let base = crate::workbench::domain::txn::base_root(&ctx.store.root).join(CALIB_STROKES_FILE);
    if base.parent().is_some_and(Path::exists) {
        write_bytes(&base, &bytes)?;
    }
    Ok(view_of(doc))
}

/// 读整份校准路径草稿（文件不存在是合法状态，不是错误）
#[tauri::command(async)]
pub fn wb_calib_strokes_read() -> Result<CalibStrokesView, AppError> {
    traced("wb_calib_strokes_read", |_| {
        with_ctx(|ctx| Ok(view_of(read_doc(&ctx.real_root)?)))
    })
}

/// 整份替换：校验不通过一个字节都不写
#[tauri::command(async)]
pub fn wb_calib_strokes_write(doc: CalibStrokesDoc) -> Result<CalibStrokesView, AppError> {
    traced("wb_calib_strokes_write", move |_| {
        with_ctx_mut(|ctx| write_in(ctx, doc))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CalibStrokesDoc {
        CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![CalibBoardDoc {
                key: "calibration-combined::校准模型-Precise EASE".to_owned(),
                strokes: vec![CalibStroke {
                    x1: 7.55,
                    y1: 13.93,
                    x2: 18.25,
                    y2: 13.93,
                }],
                ring_grid: None,
                rect_glue: None,
                z_glue: None,
            }],
        }
    }

    #[test]
    fn toml_roundtrip() {
        let doc = sample();
        let body = toml_edit::ser::to_string_pretty(&doc).expect("序列化");
        let text = format!("{HEADER}{body}");
        let back: CalibStrokesDoc = toml_edit::de::from_str(&text).expect("反序列化");
        assert_eq!(stamp(&doc), stamp(&back));
        check_doc(&back).expect("校验");
    }

    fn stamp(d: &CalibStrokesDoc) -> String {
        format!(
            "{:?}",
            (d.opt.order.as_str(), &d.boards, &d.opt.stroke_offsets)
        )
    }

    #[test]
    fn legacy_z_offsets_match_kernel_and_check() {
        let want = vec![0.5, 0.4, 0.3, 0.2, 0.1, 0.0, -0.1, -0.2, -0.3, -0.4, -0.5];
        assert_eq!(legacy_z_offsets(11), want, "与内核 z_accumulate 逐位一致");

        let mut doc = sample();
        doc.boards[0].z_glue = Some(ZGlueDoc {
            square_w: 9.166,
            square_h: 9.166,
            shift_x: -0.271,
            shift_y: 3.255,
            rows: vec![ZGlueRowDoc {
                x: 0.0,
                y: 0.0,
                spacing: 11.0,
                count: 11,
                offsets: want.clone(),
            }],
            legacy: true,
            mesh_datum_x: 8.32,
            mesh_datum_y: 21.65,
        });
        check_doc(&doc).expect("派生序列应通过校验");

        let mut zero = doc.clone();
        zero.boards[0].z_glue.as_mut().unwrap().rows[0].offsets = vec![0.0; 11];
        assert!(check_doc(&zero).is_err(), "旧式档全 0 假偏移应被拒");
    }

    #[test]
    fn stroke_offsets_roundtrip_and_check() {
        let mut doc = sample();
        doc.opt.stroke_offsets = DEFAULT_STROKE_OFFSETS.to_vec();
        let body = toml_edit::ser::to_string_pretty(&doc).expect("序列化");
        let text = format!("{HEADER}{body}");
        let back: CalibStrokesDoc = toml_edit::de::from_str(&text).expect("反序列化");
        assert_eq!(stamp(&doc), stamp(&back));
        check_doc(&back).expect("校验");

        /* 旧草稿不写 strokeOffsets ⇒ 空列表（回退 roundTrip） */
        let old = text.replace(
            "strokeOffsets = [\n    -0.075,\n    -0.025,\n    0.025,\n    0.075,\n]\n",
            "",
        );
        assert_ne!(old, text, "应从序列化文本中移除 strokeOffsets");
        let old_doc: CalibStrokesDoc = toml_edit::de::from_str(&old).expect("旧草稿应能读");
        assert!(old_doc.opt.stroke_offsets.is_empty());
        check_doc(&old_doc).expect("校验");

        /* 非有限 / 超过上限 ⇒ 硬错 */
        let mut bad = sample();
        bad.opt.stroke_offsets = vec![f64::NAN];
        assert!(check_doc(&bad).is_err());
        let mut too_many = sample();
        too_many.opt.stroke_offsets = vec![0.0; 17];
        assert!(check_doc(&too_many).is_err());
    }

    /// **草稿保存永远不碰正式配置与 OTA 副本**：草稿层允许随便试错，
    /// 正式档表只能经 `calib_apply` 的「应用为正式配置」事务改写。
    #[test]
    fn draft_write_never_touches_formal_or_ota() {
        use crate::workbench::domain::testkit::Fixture;
        use crate::workbench::store::Store;

        let store_dir = tempfile::tempdir().unwrap();
        let store = Store::at(store_dir.path());
        store.bootstrap().unwrap();
        let (_fx_dir, presets) = Fixture::load().into_parts();
        let root = presets.root().to_path_buf();
        let formal_before = b"# formal must not move\n".to_vec();
        let ota_before = b"# ota must not move\n".to_vec();
        crate::fsx::atomic::atomic_write(&root.join("calibration_models.toml"), &formal_before)
            .unwrap();
        crate::fsx::atomic::atomic_write(
            &root.join("assets/calibration/calibration_models.toml"),
            &ota_before,
        )
        .unwrap();

        let mut ctx = Ctx::with(presets, store).unwrap();
        let doc = CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![CalibBoardDoc {
                key: "calibration-combined::校准模型-Precise EASE.stl".to_owned(),
                strokes: vec![CalibStroke {
                    x1: 10.0,
                    y1: 12.9,
                    x2: 19.0,
                    y2: 12.9,
                }],
                ring_grid: None,
                rect_glue: None,
                z_glue: None,
            }],
        };
        write_in(&mut ctx, doc).unwrap();
        assert!(root.join(CALIB_STROKES_FILE).is_file(), "草稿文件应写出来");
        assert_eq!(
            std::fs::read(root.join("calibration_models.toml")).unwrap(),
            formal_before,
            "保存草稿不许改正式配置"
        );
        assert_eq!(
            std::fs::read(root.join("assets/calibration/calibration_models.toml")).unwrap(),
            ota_before,
            "保存草稿不许改 OTA 副本"
        );
    }

    #[test]
    fn ring_grid_roundtrip_and_check() {
        let rg = RingGridDoc {
            center_x: 27.5,
            center_y: 27.5,
            columns: 9,
            rows: 9,
            spacing: 5.0,
            radius: 1.5,
            fill_gap: 0.4,
            offset_step_x: 0.2,
            offset_step_y: 0.2,
            segments: 24,
            order: "shortest".to_owned(),
            start: "center".to_owned(),
        };
        let doc = CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![
                sample().boards.remove(0),
                CalibBoardDoc {
                    key: "calibration-combined::校准模型-wPlane.005.stl".to_owned(),
                    strokes: Vec::new(),
                    ring_grid: Some(rg.clone()),
                    rect_glue: None,
                    z_glue: None,
                },
            ],
        };
        check_doc(&doc).expect("合法草稿");
        let body = toml_edit::ser::to_string_pretty(&doc).expect("序列化");
        let text = format!("{HEADER}{body}");
        assert!(
            text.contains("[boards.ringGrid]"),
            "TOML 应写出 ringGrid 子表:\n{text}"
        );
        let back: CalibStrokesDoc = toml_edit::de::from_str(&text).expect("反序列化");
        assert_eq!(back.boards.len(), 2);
        assert!(back.boards[0].ring_grid.is_none());
        assert_eq!(back.boards[1].ring_grid.as_ref(), Some(&rg));

        /* 非法值硬错并带字段名 */
        for (bad, key) in [
            (
                RingGridDoc {
                    columns: 0,
                    ..rg.clone()
                },
                "columns",
            ),
            (
                RingGridDoc {
                    radius: 0.0,
                    ..rg.clone()
                },
                "radius",
            ),
            (
                RingGridDoc {
                    spacing: -1.0,
                    ..rg.clone()
                },
                "spacing",
            ),
            (
                RingGridDoc {
                    segments: 2,
                    ..rg.clone()
                },
                "segments",
            ),
            (
                RingGridDoc {
                    order: "nope".to_owned(),
                    ..rg.clone()
                },
                "order",
            ),
            (
                RingGridDoc {
                    start: "nope".to_owned(),
                    ..rg.clone()
                },
                "start",
            ),
            (
                RingGridDoc {
                    fill_gap: -0.1,
                    ..rg.clone()
                },
                "fillGap",
            ),
        ] {
            let err = check_ring_grid("k", &bad).expect_err(&format!("{key} 非法应报错"));
            assert!(err.message.contains(key), "{err:?}");
        }
    }

    /// 矩形涂胶草稿（第 7 盘 xrect）：字段残缺/越界硬错，旧草稿不写 rectGlue 仍可读。
    #[test]
    fn rect_glue_roundtrip_and_check() {
        let rg = RectGlueDoc {
            rect_w: 10.679,
            rect_h: 21.674,
            count: 9,
            center_x: 71.75,
            center_y: 13.5306,
            pitch: 15.0,
            offset_step: 0.2,
            reserve_right: false,
            loop_inset: 0.457,
            fill_inset: 0.846,
            fill_step: 0.656,
        };
        let doc = CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![CalibBoardDoc {
                key: "calibration-combined::校准模型-wPlane.005.stl#p7".to_owned(),
                strokes: Vec::new(),
                ring_grid: None,
                rect_glue: Some(rg.clone()),
                z_glue: None,
            }],
        };
        check_doc(&doc).expect("合法矩形涂胶草稿");
        let body = toml_edit::ser::to_string_pretty(&doc).expect("序列化");
        let text = format!("{HEADER}{body}");
        assert!(
            text.contains("[boards.rectGlue]"),
            "TOML 应写出 rectGlue 子表:\n{text}"
        );
        let back: CalibStrokesDoc = toml_edit::de::from_str(&text).expect("反序列化");
        assert_eq!(back.boards[0].rect_glue.as_ref(), Some(&rg));
        assert!(back.boards[0].ring_grid.is_none());

        /* 旧草稿（没有 rectGlue 字段）照常解析 */
        let block = text
            .lines()
            .skip_while(|l| *l != "[boards.rectGlue]")
            .collect::<Vec<_>>()
            .join("\n");
        let old = text.replace(&format!("\n{block}"), "");
        assert_ne!(old, text);
        let old_doc: CalibStrokesDoc = toml_edit::de::from_str(&old).expect("旧草稿应能读");
        assert!(old_doc.boards[0].rect_glue.is_none());
        check_doc(&old_doc).expect("旧草稿校验");

        for (bad, key) in [
            (
                RectGlueDoc {
                    rect_w: 0.0,
                    ..rg.clone()
                },
                "rectW",
            ),
            (
                RectGlueDoc {
                    count: 0,
                    ..rg.clone()
                },
                "count",
            ),
            (
                RectGlueDoc {
                    pitch: -1.0,
                    ..rg.clone()
                },
                "pitch",
            ),
            (
                RectGlueDoc {
                    offset_step: -0.1,
                    ..rg.clone()
                },
                "offsetStep",
            ),
            (
                RectGlueDoc {
                    center_x: f64::NAN,
                    ..rg.clone()
                },
                "centerX",
            ),
            (
                RectGlueDoc {
                    loop_inset: 10.0,
                    ..rg.clone()
                },
                "loopInset",
            ),
            (
                RectGlueDoc {
                    fill_inset: f64::NAN,
                    ..rg.clone()
                },
                "fillInset",
            ),
            (
                RectGlueDoc {
                    fill_step: 0.0,
                    ..rg.clone()
                },
                "fillStep",
            ),
        ] {
            let err = check_rect_glue("k", &bad).expect_err(&format!("{key} 非法应报错"));
            assert!(err.message.contains(key), "{err:?}");
        }
    }
}
