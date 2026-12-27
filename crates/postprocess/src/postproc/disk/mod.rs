//! 碰撞检测 + 校准几何（对照 internal/disk 的 collision.go / generator.go /
//! generator_new.go）。
//!
//! wipe.go（圆盘擦拭）+ sdk.go 的段拆分已随 Task 12 pass2 落地（见 wipe.rs）。
//! generator_new.go 的两个 *New 变体（XY / ZOffset 的 BBox 动态定位）已于
//! 2026-09-08 移植，字节级参考见 tests/reference/calibration/*.new.*。
//! 刻意不移植（登记于提交信息）：
//! - connection.go——GUI 装配层。

pub mod calibration;
pub mod collision;
pub mod wipe;

pub use calibration::{
    BBox, BlockOrnaments, CALIBRATION_SAFE_LIFT_MAX_MM, CALIBRATION_SAFE_LIFT_MIN_MM,
    CentroidResult, generate_calibration_gcode_with_centroid,
    generate_calibration_gcode_with_centroid_rec,
};
pub use collision::{
    AdjustmentTarget, BoundaryPiece, CollisionFacts, CollisionResult, CollisionType,
    ModelFootprint, ModelMapFacts, MoveAttempt, TowerAsk, TowerAskOutcome,
    auto_tower_position_for_facts, detect_tower_collision, model_footprint, model_map_facts,
    model_map_from_footprint, model_pieces_beyond,
};

/// processor.ComputeBBox（对照 bbox_compute.go / model_z_map.go:59）：
/// 绝对定位模式下挤出移动（G1 带 E）的 2D 包围盒；找不到有效坐标报错。
pub fn compute_bbox(lines: &[String]) -> Result<BBox, crate::diag::PostprocError> {
    compute_bbox_range(lines, 0..lines.len())
}

/// 只在一段行区间里算包围盒 —— 口径与 [`compute_bbox`] 完全一致，只是范围受限。
pub fn compute_bbox_range(
    lines: &[String],
    range: std::ops::Range<usize>,
) -> Result<BBox, crate::diag::PostprocError> {
    bbox_impl(lines, range, false)
}

/// 模型包围盒：与 [`compute_bbox`] 同口径，但**排除 `FEATURE: Support*`（支撑材料）的挤出**。
///
/// 校准件量外形、定图案基准用它而不是整盘挤出盒：支撑是切片器按参数生成的（换参数、换版本
/// 都可能改变它的外扩），模型本身不变；校准图案要跟着模型走，就不能被支撑的漂移带偏。
/// 没有支撑特征的 G-code（旧校准板）结果与 [`compute_bbox`] 逐值相同。
pub fn compute_model_bbox(lines: &[String]) -> Result<BBox, crate::diag::PostprocError> {
    compute_model_bbox_range(lines, 0..lines.len())
}

/// 区间版 [`compute_model_bbox`]；口径与它完全一致。
pub fn compute_model_bbox_range(
    lines: &[String],
    range: std::ops::Range<usize>,
) -> Result<BBox, crate::diag::PostprocError> {
    bbox_impl(lines, range, true)
}

fn bbox_impl(
    lines: &[String],
    range: std::ops::Range<usize>,
    exclude_support: bool,
) -> Result<BBox, crate::diag::PostprocError> {
    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;
    let mut found = false;
    let mut relative_mode = false;
    let mut in_support = false;
    for line in &lines[range] {
        let trimmed = line.trim();
        if exclude_support {
            if crate::gcode::is_support_material_feature(trimmed) {
                in_support = true;
                continue;
            }
            if crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE:") {
                in_support = false;
            }
            if in_support {
                continue;
            }
        }
        if trimmed == "G90" {
            relative_mode = false;
            continue;
        }
        if trimmed == "G91" {
            relative_mode = true;
            continue;
        }
        if !line.starts_with("G1 ") {
            continue;
        }
        if relative_mode {
            continue;
        }
        if crate::gcode::extract_coord(line.as_bytes(), b'E').is_none() {
            continue;
        }
        if let Some(x) = crate::gcode::extract_coord(line.as_bytes(), b'X') {
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
            found = true;
        }
        if let Some(y) = crate::gcode::extract_coord(line.as_bytes(), b'Y') {
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
            found = true;
        }
    }
    if !found || min_x > max_x {
        return Err(crate::diag::PostprocError::Processing {
            message: "无法从GCode中计算模型边界框：未找到有效的挤出坐标".to_string(),
        });
    }
    Ok(BBox {
        x_min: min_x,
        x_max: max_x,
        y_min: min_y,
        y_max: max_y,
    })
}

/// processor.ComputeExtrusionCentroid：按 ΔE 加权的挤出质心。
pub fn compute_extrusion_centroid(
    lines: &[String],
) -> Result<(f64, f64), crate::diag::PostprocError> {
    compute_extrusion_centroid_range(lines, 0..lines.len())
}

/// 只在一段行区间里算挤出质心 —— 与 [`compute_extrusion_centroid`] 同一口径。
pub fn compute_extrusion_centroid_range(
    lines: &[String],
    range: std::ops::Range<usize>,
) -> Result<(f64, f64), crate::diag::PostprocError> {
    centroid_impl(lines, range, false)
}

/// 模型质心：与 [`compute_extrusion_centroid`] 同口径，但排除 `FEATURE: Support*` 的挤出。
///
/// 与 [`compute_model_bbox`] 配套：形变/旋转判据拿的是"模型相对模型盒中心"的偏置，
/// 混进支撑（支撑偏左/偏大）会把方向判反，误报「模型被转了 180°」。
pub fn compute_model_extrusion_centroid(
    lines: &[String],
) -> Result<(f64, f64), crate::diag::PostprocError> {
    centroid_impl(lines, 0..lines.len(), true)
}

fn centroid_impl(
    lines: &[String],
    range: std::ops::Range<usize>,
    exclude_support: bool,
) -> Result<(f64, f64), crate::diag::PostprocError> {
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    let mut sum_e = 0.0;
    let mut current_e = 0.0;
    let mut current_x = 0.0;
    let mut current_y = 0.0;
    let mut has_e = false;
    let mut has_x = false;
    let mut has_y = false;
    let mut relative_mode = false;
    let mut in_support = false;

    for line in &lines[range] {
        let trimmed = line.trim();
        if exclude_support {
            if crate::gcode::is_support_material_feature(trimmed) {
                in_support = true;
                continue;
            }
            if crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE:") {
                in_support = false;
            }
            if in_support {
                continue;
            }
        }
        if trimmed == "G90" {
            relative_mode = false;
            continue;
        }
        if trimmed == "G91" {
            relative_mode = true;
            continue;
        }
        if !line.starts_with("G1 ") {
            continue;
        }
        if relative_mode {
            continue;
        }
        let Some(e_val) = crate::gcode::extract_coord(line.as_bytes(), b'E') else {
            continue;
        };
        if let Some(x) = crate::gcode::extract_coord(line.as_bytes(), b'X') {
            current_x = x;
            has_x = true;
        }
        if let Some(y) = crate::gcode::extract_coord(line.as_bytes(), b'Y') {
            current_y = y;
            has_y = true;
        }
        if has_e && has_x && has_y {
            let delta_e = e_val - current_e;
            if delta_e > 0.0 {
                sum_x += current_x * delta_e;
                sum_y += current_y * delta_e;
                sum_e += delta_e;
            }
        }
        current_e = e_val;
        has_e = true;
    }

    if sum_e <= 0.0 {
        return Err(crate::diag::PostprocError::Processing {
            message: "无法从GCode中计算挤出质心：未找到有效的挤出点".to_string(),
        });
    }
    Ok((sum_x / sum_e, sum_y / sum_e))
}

/// 一盘中按对象分段后的一块（`; start printing object, unique label id: N` 起、
/// `; stop printing object` 止）。同一个 label 出现多段时合并成一块。
#[derive(Debug, Clone, PartialEq)]
pub struct PlateSegment {
    pub label: String,
    pub bbox: BBox,
    pub centroid: CentroidResult,
}

/// 按对象标签分段，逐块算包围盒与挤出质心。
///
/// 只统计绝对定位下带 `E` 的 `G1`（与 [`compute_bbox`] 同一条规矩）。
/// 没有分段标记 ⇒ 返回空，调用方退回整盘口径。
/// 缺 `stop` 的那一段整个丢掉：宁可少一块，也不把两段算成一块。
pub fn segment_objects(lines: &[String]) -> Vec<PlateSegment> {
    struct Acc {
        label: String,
        closed: bool,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        sum_x: f64,
        sum_y: f64,
        sum_e: f64,
        found: bool,
    }

    let mut accs: Vec<Acc> = Vec::new();
    let mut active: Option<usize> = None;
    let mut relative_mode = false;
    /* 质心按 ΔE 加权：E 是整条流连续的，跨段不能重置 —— 所以这一遍就顺带算完。 */
    let mut current_e = 0.0;
    let mut has_e = false;
    let mut current_x = 0.0;
    let mut current_y = 0.0;
    let mut has_x = false;
    let mut has_y = false;

    for line in lines {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("; start printing object") {
            let label = rest.rsplit(':').next().map(str::trim).unwrap_or_default();
            if label.is_empty() {
                active = None;
                continue;
            }
            let idx = match accs.iter().position(|a| a.label == label) {
                Some(i) => i,
                None => {
                    accs.push(Acc {
                        label: label.to_string(),
                        closed: false,
                        min_x: f64::MAX,
                        min_y: f64::MAX,
                        max_x: f64::MIN,
                        max_y: f64::MIN,
                        sum_x: 0.0,
                        sum_y: 0.0,
                        sum_e: 0.0,
                        found: false,
                    });
                    accs.len() - 1
                }
            };
            active = Some(idx);
            continue;
        }
        if trimmed.starts_with("; stop printing object") {
            if let Some(i) = active.take() {
                accs[i].closed = true;
            }
            continue;
        }
        if trimmed == "G90" {
            relative_mode = false;
            continue;
        }
        if trimmed == "G91" {
            relative_mode = true;
            continue;
        }
        if !line.starts_with("G1 ") || relative_mode {
            continue;
        }
        let Some(e_val) = crate::gcode::extract_coord(line.as_bytes(), b'E') else {
            continue;
        };
        let x = crate::gcode::extract_coord(line.as_bytes(), b'X');
        let y = crate::gcode::extract_coord(line.as_bytes(), b'Y');
        if let Some(v) = x {
            current_x = v;
            has_x = true;
        }
        if let Some(v) = y {
            current_y = v;
            has_y = true;
        }
        if let Some(i) = active {
            let a = &mut accs[i];
            if let Some(v) = x {
                a.min_x = a.min_x.min(v);
                a.max_x = a.max_x.max(v);
                a.found = true;
            }
            if let Some(v) = y {
                a.min_y = a.min_y.min(v);
                a.max_y = a.max_y.max(v);
                a.found = true;
            }
            if has_e && has_x && has_y {
                let delta_e = e_val - current_e;
                if delta_e > 0.0 {
                    a.sum_x += current_x * delta_e;
                    a.sum_y += current_y * delta_e;
                    a.sum_e += delta_e;
                }
            }
        }
        current_e = e_val;
        has_e = true;
    }

    accs.into_iter()
        .filter(|a| a.closed && a.found)
        .map(|a| PlateSegment {
            label: a.label,
            bbox: BBox {
                x_min: a.min_x,
                x_max: a.max_x,
                y_min: a.min_y,
                y_max: a.max_y,
            },
            centroid: if a.sum_e > 0.0 {
                CentroidResult {
                    centroid_x: a.sum_x / a.sum_e,
                    centroid_y: a.sum_y / a.sum_e,
                    valid: true,
                }
            } else {
                CentroidResult::default()
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> String {
        s.to_string()
    }

    /// 模型盒/模型质心排除 `FEATURE: Support*` 的挤出；没有支撑特征时与整盘口径同值。
    #[test]
    fn model_bbox_and_centroid_exclude_support_features() {
        let lines: Vec<String> = vec![
            l("G90"),
            l("; FEATURE: Support interface"),
            l("G1 X10.0 Y10.0 E0.5"),
            l("G1 X20.0 Y10.0 E0.8"),
            l("; FEATURE: Outer wall"),
            l("G1 X100.0 Y50.0 E1.2"),
            l("G1 X120.0 Y60.0 E1.6"),
        ];
        let all = compute_bbox(&lines).unwrap();
        assert_eq!(
            (all.x_min, all.x_max, all.y_min, all.y_max),
            (10.0, 120.0, 10.0, 60.0)
        );
        let model = compute_model_bbox(&lines).unwrap();
        assert_eq!(
            (model.x_min, model.x_max, model.y_min, model.y_max),
            (100.0, 120.0, 50.0, 60.0)
        );
        let c_all = compute_extrusion_centroid(&lines).unwrap();
        let c_model = compute_model_extrusion_centroid(&lines).unwrap();
        assert!((c_model.0 - c_all.0).abs() > 1e-6, "模型质心应排除支撑");

        /* 没有支撑特征 ⇒ 同值（旧校准板不受影响） */
        let plain: Vec<String> = vec![
            l("G90"),
            l("; FEATURE: Outer wall"),
            l("G1 X100.0 Y50.0 E0.5"),
            l("G1 X120.0 Y60.0 E0.8"),
        ];
        assert_eq!(
            compute_model_bbox(&plain).unwrap(),
            compute_bbox(&plain).unwrap()
        );
        assert_eq!(
            compute_model_extrusion_centroid(&plain).unwrap(),
            compute_extrusion_centroid(&plain).unwrap()
        );
    }
}
