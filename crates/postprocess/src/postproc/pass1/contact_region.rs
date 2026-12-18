//! **仅在模型接触区域涂胶**：把涂胶候选段裁剪到"上层模型压下来的地方"。
//!
//! # 判据
//!
//! 涂胶写在层 N+1 的开头，涂的是层 N 的支撑面。切片器把整张支撑面都交给涂胶，
//! 但只有被 N+1 层模型挤出压住的那部分才真正需要胶。这里按相邻层的 XY 几何判定：
//!
//! ```text
//! 接触区 = 上层模型挤出胶囊 ∩ 下层支撑挤出路径
//! ```
//!
//! 挤出线本身有线宽：**中心线不相交但挤出面积重叠也算接触**。所以每条挤出 =
//! 中心线 + 半线宽（胶囊），判据是「支撑中心线采样点到模型中心线的距离 ≤ 两半线宽之和」，
//! 不是字符串匹配、也不是只比中心线。
//!
//! # 为什么预扫描
//!
//! 涂胶块写在层开头，此刻 N+1 层的模型挤出还没被扫描到。所以必须在主扫描之前
//! 独立遍历一次全文，按层建好挤出索引，裁剪时直接查表。
//!
//! # 输出
//!
//! 只删改带 E 的 `G1` 挤出段：整段接触则原样保留，部分接触则按参数区间切开、按长度
//! 分摊 E；非接触区插 [`MARKER_ZJUMP_START`]，让现有 `emit_glue_block` 的段间抬笔/
//! 回位机制跳过。涂胶指令、换笔、Z/E 计算一律不动。
//!
//! 开关关闭时 [`clip_iface`] 不调用；上层无可信模型挤出时整段不涂（用户口径：
//! 没有模型接触的支撑面不涂胶）。

use std::collections::HashMap;

use crate::gcode::{MARKER_ZJUMP_START, extract_coord, format_float, has_slicer_comment_prefix};

use super::ZKey;

/// 采样步长（mm）。与 `edge_band` 同一量级，足够抓住接触区边界。
const SAMPLE_MM: f64 = 0.1;
/// 单段采样上限，防止一条超长移动把内存吃爆。
const MAX_SAMPLES: usize = 4000;
/// 二分精修次数。
const BISECT_STEPS: usize = 20;
/// 参数区间的容差：小于它的首尾 gap 视为贴边（整段保留）。
const EPS_T: f64 = 1e-6;

/// 一条带线宽的挤出段（胶囊）。端点为中心线，半径为半线宽。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Capsule {
    from: (f64, f64),
    to: (f64, f64),
    half_width: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl Capsule {
    fn new(from: (f64, f64), to: (f64, f64), half_width: f64) -> Self {
        Self {
            from,
            to,
            half_width,
            min_x: from.0.min(to.0),
            max_x: from.0.max(to.0),
            min_y: from.1.min(to.1),
            max_y: from.1.max(to.1),
        }
    }
}

/// 一层的挤出事实：模型胶囊（判定用）+ 支撑线宽（膨胀半径用）。
pub(crate) struct ExtrusionLayer {
    pub(crate) model: Vec<Capsule>,
    support_half_width: f64,
}

/// 预扫描一层层挤出，建按层索引。仅在开关开启时调用。
pub(crate) fn build_index(
    content: &[String],
    nozzle_diameter: f64,
) -> HashMap<ZKey, ExtrusionLayer> {
    let default_half = nozzle_diameter * 1.1 / 2.0;
    let mut layers: HashMap<ZKey, ExtrusionLayer> = HashMap::new();
    let mut support_widths: HashMap<ZKey, (f64, usize)> = HashMap::new();
    let mut z = 0.0f64;
    let mut line_width = nozzle_diameter * 1.1;
    let mut in_support = false;
    /* feature 注释只出现在段首，挤出行本身不带它 —— 必须记住当前段的类型 */
    let mut in_model = false;
    let mut pen: Option<(f64, f64)> = None;

    for line in content {
        let t = line.trim();
        if has_slicer_comment_prefix(t, "Z_HEIGHT: ") {
            if let Some(n) = parse_num(t) {
                z = n;
                pen = None;
            }
            continue;
        }
        if has_slicer_comment_prefix(t, "LINE_WIDTH: ") {
            if let Some(n) = parse_num(t) {
                if n > 0.0 {
                    line_width = n;
                }
            }
            continue;
        }
        if has_slicer_comment_prefix(t, "FEATURE: ") {
            in_support = crate::gcode::is_support_material_feature(t);
            in_model = is_model_feature(t);
            continue;
        }
        if !t.starts_with("G1 ") || t.starts_with("G1 F") {
            continue;
        }
        let bytes = t.as_bytes();
        let x = extract_coord(bytes, b'X');
        let y = extract_coord(bytes, b'Y');
        let e = extract_e(t);
        let Some((from, to)) = step_pen(pen, x, y) else {
            continue;
        };
        pen = Some(to);
        if !e.is_some_and(|v| v > 0.0) {
            continue;
        }
        if in_support {
            let ent = support_widths.entry(ZKey(z)).or_insert((0.0, 0));
            ent.0 += line_width;
            ent.1 += 1;
        } else if in_model {
            layers
                .entry(ZKey(z))
                .or_insert_with(|| ExtrusionLayer {
                    model: Vec::new(),
                    support_half_width: default_half,
                })
                .model
                .push(Capsule::new(from, to, line_width / 2.0));
        }
    }

    for (key, (sum, count)) in support_widths {
        if count > 0 {
            layers
                .entry(key)
                .or_insert_with(|| ExtrusionLayer {
                    model: Vec::new(),
                    support_half_width: default_half,
                })
                .support_half_width = (sum / count as f64) / 2.0;
        }
    }
    layers
}

/// 模型挤出特征白名单。支撑/熨烫/塔/裙边都不算"压在支撑面上的模型"。
fn is_model_feature(line: &str) -> bool {
    if crate::gcode::is_support_material_feature(line) || crate::gcode::is_ironing_feature(line) {
        return false;
    }
    const MODEL_FEATURES: &[&str] = &[
        "Outer wall",
        "Inner wall",
        "Internal solid infill",
        "Internal infill",
        "Sparse infill",
        "Top surface",
        "Bottom surface",
        "Bridge",
        "Bridge infill",
    ];
    MODEL_FEATURES
        .iter()
        .any(|f| has_slicer_comment_prefix(line, &format!("FEATURE: {f}")))
}

/// 裁剪涂胶候选段。`model_layer` 为上层（N+1）的挤出索引；缺失即无接触区。
pub(crate) fn clip_iface(
    iface: &[String],
    model_layer: Option<&ExtrusionLayer>,
    nozzle_diameter: f64,
) -> Vec<String> {
    let Some(layer) = model_layer else {
        return Vec::new();
    };
    let support_half = layer.support_half_width.max(nozzle_diameter / 2.0);
    let mut out = Vec::with_capacity(iface.len());
    let mut pen: Option<(f64, f64)> = None;
    /* 上一行是落着笔的接触挤出：下一段若从 t=0 接着，可不抬笔直接续画 */
    let mut open = false;

    for line in iface {
        let t = line.trim();
        if !t.starts_with("G1 ") {
            if t.contains(MARKER_ZJUMP_START) {
                open = false;
            }
            out.push(line.clone());
            continue;
        }
        let bytes = t.as_bytes();
        let x = extract_coord(bytes, b'X');
        let y = extract_coord(bytes, b'Y');
        let e = extract_e(t);
        if x.is_none() && y.is_none() {
            out.push(line.clone());
            continue;
        }
        let Some((from, to)) = step_pen(pen, x, y) else {
            out.push(line.clone());
            continue;
        };
        pen = Some(to);
        let Some(e) = e.filter(|v| *v > 0.0) else {
            /* 空走原样留下：它推进笔位，但不涂胶 */
            out.push(line.clone());
            continue;
        };

        let ranges = contact_intervals(from, to, layer, support_half);
        if ranges.len() == 1 && ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T {
            out.push(line.clone());
            continue;
        }
        for &(t0, t1) in &ranges {
            let start = lerp(from, to, t0);
            let end = lerp(from, to, t1);
            let e_part = e * (t1 - t0);
            if open && t0 <= EPS_T {
                out.push(g1_move(end, e_part));
            } else {
                out.push(MARKER_ZJUMP_START.to_string());
                out.push(travel_move(start));
                out.push(g1_move(end, e_part));
            }
            open = t1 >= 1.0 - EPS_T;
        }
        if ranges.is_empty() {
            open = false;
        }
    }
    out
}

/// 一条挤出段上落在接触区的参数区间列表（已按 t 升序、互不重叠）。
fn contact_intervals(
    from: (f64, f64),
    to: (f64, f64),
    layer: &ExtrusionLayer,
    support_half: f64,
) -> Vec<(f64, f64)> {
    let len = dist(from, to);
    if len <= 1e-9 {
        return if touches_model(from, layer, support_half) {
            vec![(0.0, 1.0)]
        } else {
            Vec::new()
        };
    }
    let steps = ((len / SAMPLE_MM).ceil() as usize).clamp(1, MAX_SAMPLES);
    let mut ranges = Vec::new();
    let mut prev = touches_model(from, layer, support_half);
    let mut start = 0.0;
    for k in 1..=steps {
        let t = k as f64 / steps as f64;
        let cur = touches_model(lerp(from, to, t), layer, support_half);
        if cur != prev {
            let lo = (k - 1) as f64 / steps as f64;
            let cross = bisect(from, to, lo, t, prev, layer, support_half);
            if prev {
                ranges.push((start, cross));
            }
            start = cross;
            prev = cur;
        }
    }
    if prev {
        ranges.push((start, 1.0));
    }
    ranges
}

/// 采样点是否落在任一模型胶囊内（含支撑半宽的膨胀）。
fn touches_model(p: (f64, f64), layer: &ExtrusionLayer, support_half: f64) -> bool {
    layer.model.iter().any(|m| {
        if p.0 < m.min_x - support_half
            || p.0 > m.max_x + support_half
            || p.1 < m.min_y - support_half
            || p.1 > m.max_y + support_half
        {
            return false;
        }
        point_seg_dist(p, m.from, m.to) <= m.half_width + support_half
    })
}

#[allow(clippy::too_many_arguments)]
fn bisect(
    a: (f64, f64),
    b: (f64, f64),
    t0: f64,
    t1: f64,
    was_inside: bool,
    layer: &ExtrusionLayer,
    support_half: f64,
) -> f64 {
    let (mut lo, mut hi) = (t0, t1);
    for _ in 0..BISECT_STEPS {
        let mid = (lo + hi) / 2.0;
        if touches_model(lerp(a, b, mid), layer, support_half) == was_inside {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

fn step_pen(
    pen: Option<(f64, f64)>,
    x: Option<f64>,
    y: Option<f64>,
) -> Option<((f64, f64), (f64, f64))> {
    if x.is_none() && y.is_none() {
        return None;
    }
    let to = (
        x.or_else(|| pen.map(|p| p.0)).unwrap_or(0.0),
        y.or_else(|| pen.map(|p| p.1)).unwrap_or(0.0),
    );
    let from = pen.unwrap_or(to);
    Some((from, to))
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn lerp(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn point_seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    if len2 < 1e-12 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * vx, a.1 + t * vy))
}

fn travel_move(p: (f64, f64)) -> String {
    format!("G1 X{} Y{}", format_float(p.0), format_float(p.1))
}

fn g1_move(p: (f64, f64), e: f64) -> String {
    format!("G1 X{} Y{} E{:.5}", format_float(p.0), format_float(p.1), e)
}

/// 取 `G1` 行里的 E 值（`E.01111` 省前导零的写法一并认），与 `edge_band::extract_e` 同口径。
fn extract_e(line: &str) -> Option<f64> {
    let idx = line.find(" E")?;
    let rest = &line[idx + 2..];
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    num.parse().ok()
}

/// 从 `; XXX: 0.42` 里取第一个数（含 `.` 开头的小数写法）。
fn parse_num(line: &str) -> Option<f64> {
    let s: String = line
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+'))
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(model: Vec<Capsule>, support_half: f64) -> ExtrusionLayer {
        ExtrusionLayer {
            model,
            support_half_width: support_half,
        }
    }

    #[test]
    fn centerlines_apart_but_extrusion_areas_overlap() {
        /* 两条平行线相隔 0.30mm；各自半宽 0.21mm ⇒ 中心线不相交但胶囊重叠 */
        let m = Capsule::new((0.0, 0.15), (10.0, 0.15), 0.21);
        let l = layer(vec![m], 0.21);
        let ranges = contact_intervals((0.0, 0.0), (10.0, 0.0), &l, 0.21);
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T);
    }

    #[test]
    fn far_apart_means_no_contact() {
        let m = Capsule::new((0.0, 3.0), (10.0, 3.0), 0.21);
        let l = layer(vec![m], 0.21);
        assert!(contact_intervals((0.0, 0.0), (10.0, 0.0), &l, 0.21).is_empty());
    }

    #[test]
    fn partial_overlap_yields_one_interval() {
        /* 模型只压住支撑段右半：x ∈ [5,10] */
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m], 0.21);
        let ranges = contact_intervals((0.0, 0.0), (10.0, 0.0), &l, 0.21);
        assert_eq!(ranges.len(), 1);
        /* 模型端点 x=5、两半宽合计 0.42 ⇒ 接触从 x≈4.58 起，归一化 t≈0.458 */
        assert!(ranges[0].0 > 0.45 && ranges[0].0 < 0.5, "{ranges:?}");
        assert!(ranges[0].1 >= 1.0 - EPS_T, "{ranges:?}");
    }

    #[test]
    fn two_separate_model_regions_yield_two_intervals() {
        let m1 = Capsule::new((0.0, 0.0), (2.0, 0.0), 0.21);
        let m2 = Capsule::new((8.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m1, m2], 0.21);
        let ranges = contact_intervals((0.0, 0.0), (10.0, 0.0), &l, 0.21);
        assert_eq!(ranges.len(), 2, "{ranges:?}");
    }

    #[test]
    fn clip_splits_partial_line_and_marks_gap() {
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m], 0.21);
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, Some(&l), 0.4);
        assert!(out.iter().any(|s| s.contains(MARKER_ZJUMP_START)));
        assert!(out.iter().any(|s| s.contains("E0.5")));
    }

    #[test]
    fn clip_all_contact_keeps_line_byte_identical() {
        let m = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m], 0.21);
        let iface = vec!["G1 X10 Y0 E1.00000".to_string()];
        let out = clip_iface(&iface, Some(&l), 0.4);
        assert_eq!(out, iface);
    }

    #[test]
    fn clip_no_model_layer_drops_all_strokes() {
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, None, 0.4);
        assert!(!out.iter().any(|s| s.contains(" E")));
    }

    #[test]
    fn parse_num_reads_leading_dot() {
        assert_eq!(parse_num("; LINE_WIDTH: .42"), Some(0.42));
        assert_eq!(parse_num("; Z_HEIGHT: 0.76"), Some(0.76));
    }
}
