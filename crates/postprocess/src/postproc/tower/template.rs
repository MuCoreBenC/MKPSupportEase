//! 塔片模板：十字模板（默认）与切片器式矩形填充模板。
//!
//! 十字模板对照旧实现：0.4 喷嘴零度旋转继续逐字节使用内嵌静态模板；
//! 其它喷嘴按同一拓扑（两条嵌套方形回路 + 四条辐条）缩放回路间距、线宽
//! 对应的 E 与坐标；随机起点通过把整套坐标绕中心 (20, 20) 旋转 90° 的整数倍
//! 实现，不对 G-code 文本做替换。
//!
//! 切片器式模板见 `slicer_layer`：外圈加直线填充，无十字、无塔上擦嘴。

use super::slicer_layer;

const TOWER_LAYER_GCODE: &str = include_str!("../../../templates/tower_layer.gcode");

/// 模板的参数基准喷嘴（0.4）。其它喷嘴按比例缩放几何间距与挤出量。
pub(super) const TEMPLATE_REF_NOZZLE: f64 = 0.4;
pub(super) const TEMPLATE_CENTER: f64 = 20.0;
pub(super) const TEMPLATE_OUTER_HALF: f64 = 9.79;
pub(super) const TEMPLATE_SPOKE_HALF: f64 = 9.81;
pub(super) const TEMPLATE_REF_GAP: f64 = 0.392;
/// 模板内圈/外圈/辐条在基准喷嘴下的单位长度 E（mm 耗材 / mm 路径）。
pub(super) const REF_INNER_E_PER_MM: f64 = 0.60441 / 18.796;
const REF_OUTER_E_PER_MM: f64 = 0.58322 / 19.58;
const REF_SPOKE_E_PER_MM: f64 = 0.25658 / 9.81;

/// 塔片样式（`wiping.tower_style`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TowerStyle {
    Cross,
    Slicer,
}

impl TowerStyle {
    /// IR 里的样式字面量：空串 / 非法值按默认的十字模板处理。
    pub fn from_ir(raw: &str) -> Self {
        if raw == "slicer" {
            Self::Slicer
        } else {
            Self::Cross
        }
    }
}

/// 模板行语义锚点：换笔后首片的 `;MoreExtrusion` 只落在十字模板的这些行上。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemplateAnchor {
    #[default]
    None,
    /// 穿过中心的 `G1 X20 Y20 E...`（旋转后仍在中心）。
    MoreExtrudeCenter,
    /// 辐条端点的挤出线（旋转后坐标随模板一起转）。
    MoreExtrudeSpoke,
}

/// 一行塔片模板：文本 + 语义锚点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerLine {
    pub text: String,
    pub anchor: TemplateAnchor,
}

fn split_template(s: &str) -> Vec<String> {
    let mut result: Vec<String> = s.split('\n').map(|l| l.to_string()).collect();
    if let Some(last) = result.last()
        && last.is_empty()
    {
        result.pop();
    }
    result
}

/// `GetWipingGcodeLines`：pass2 的塔层模板行（0.4 基准静态模板）。
pub fn get_wiping_gcode_lines() -> Vec<String> {
    split_template(TOWER_LAYER_GCODE)
}

pub(super) fn coord(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn e_val(v: f64) -> String {
    format!("{v:.5}")
}

fn scaled_template(nozzle: f64) -> Vec<String> {
    let scale = (nozzle / TEMPLATE_REF_NOZZLE).clamp(0.25, 4.0);
    let gap = TEMPLATE_REF_GAP * scale;
    let inner_half = (TEMPLATE_OUTER_HALF - gap).max(1.0);
    let inner_right = TEMPLATE_CENTER + inner_half;
    let inner_left = TEMPLATE_CENTER - inner_half;
    let inner_top = TEMPLATE_CENTER + inner_half;
    let inner_bottom = TEMPLATE_CENTER - inner_half;
    let outer_right = TEMPLATE_CENTER + TEMPLATE_OUTER_HALF;
    let outer_left = TEMPLATE_CENTER - TEMPLATE_OUTER_HALF;
    let spoke_top = TEMPLATE_CENTER + TEMPLATE_SPOKE_HALF;
    let spoke_bottom = TEMPLATE_CENTER - TEMPLATE_SPOKE_HALF;
    let inner_side = 2.0 * inner_half;
    let outer_side = 2.0 * TEMPLATE_OUTER_HALF;

    let e_inner = inner_side * REF_INNER_E_PER_MM * scale;
    let e_outer = outer_side * REF_OUTER_E_PER_MM * scale;
    let e_outer_last = (outer_side - 0.06) * REF_OUTER_E_PER_MM * scale;
    let e_spoke = TEMPLATE_SPOKE_HALF * REF_SPOKE_E_PER_MM * scale;

    vec![
        ";Tower_Layer_Gcode".into(),
        "EXTRUDER_REFILL".into(),
        format!("G1 X20 Y{}", coord(spoke_bottom)),
        "NOZZLE_HEIGHT_ADJUST".into(),
        "G1 F9600".into(),
        format!("G1 X20 Y20 E{}", e_val(e_spoke)),
        "G1 F9600C".into(),
        format!("G1 X{} Y20 E{}", coord(spoke_top), e_val(e_spoke)),
        "G1 E-.21 F5400".into(),
        ";WIPE_START".into(),
        "G1 F9600".into(),
        format!("G1 X{} Y20 E-.09", coord(spoke_top - 1.0)),
        ";WIPE_END".into(),
        "G1 X23.71 Y25.679 F30000".into(),
        format!("G1 X20 Y{}", coord(spoke_top)),
        "G1 E.3 F5400".into(),
        "G1 F9600".into(),
        format!("G1 X20 Y20 E{}", e_val(e_spoke)),
        "G1 F9600C".into(),
        format!(
            "G1 X{} Y20 E{}",
            coord(TEMPLATE_CENTER - TEMPLATE_SPOKE_HALF),
            e_val(e_spoke)
        ),
        "G1 E-.21 F5400".into(),
        ";WIPE_START".into(),
        "G1 F9600".into(),
        format!(
            "G1 X{} Y20 E-.09",
            coord(TEMPLATE_CENTER - TEMPLATE_SPOKE_HALF + 1.0)
        ),
        ";WIPE_END".into(),
        "G1 X17.943 Y23.556 F30000".into(),
        format!(
            "G1 X{} Y{}",
            coord(outer_right + 0.01),
            coord(outer_right + 0.01)
        ),
        format!("G1 X{} Y{}", coord(inner_right), coord(inner_top)),
        "G1 E.3 F5400".into(),
        "G1 F9600".into(),
        ";START_HERE".into(),
        format!(
            "G1 X{} Y{} E{}",
            coord(inner_left),
            coord(inner_top),
            e_val(e_inner)
        ),
        "G1 F9600C".into(),
        format!(
            "G1 X{} Y{} E{}",
            coord(inner_left),
            coord(inner_bottom),
            e_val(e_inner)
        ),
        format!(
            "G1 X{} Y{} E{}",
            coord(inner_right),
            coord(inner_bottom),
            e_val(e_inner)
        ),
        format!(
            "G1 X{} Y{} E{}",
            coord(inner_right),
            coord(inner_top - 0.06),
            e_val((inner_side - 0.06) * REF_INNER_E_PER_MM * scale)
        ),
        format!("G1 X{} Y{}", coord(outer_right), coord(outer_right)),
        "G1 F9600".into(),
        format!(
            "G1 X{} Y{} E{}",
            coord(outer_left),
            coord(outer_right),
            e_val(e_outer)
        ),
        "G1 F9600C".into(),
        format!(
            "G1 X{} Y{} E{}",
            coord(outer_left),
            coord(outer_left),
            e_val(e_outer)
        ),
        format!(
            "G1 X{} Y{} E{}",
            coord(outer_right),
            coord(outer_left),
            e_val(e_outer)
        ),
        format!(
            "G1 X{} Y{} E{}",
            coord(outer_right),
            coord(outer_right - 0.06),
            e_val(e_outer_last)
        ),
        ";END_HERE".into(),
        "G92 E0".into(),
        "G1 E-.21 F5400".into(),
        ";WIPE_START".into(),
        "G1 F9600".into(),
        format!(
            "G1 X{} Y{} E-.1",
            coord(outer_right - 0.99),
            coord(outer_right - 0.028)
        ),
        ";WIPE_END".into(),
        "G1 F9600".into(),
        format!(
            "G1 X{} Y{} E.05",
            coord(outer_right - 0.09),
            coord(outer_right - 0.028)
        ),
        "EXTRUDER_RETRACT".into(),
        "G1 X28.7 Y29.76".into(),
        "TOWER_ZP_ST".into(),
        ";Tower_Layer_Gcode Finished".into(),
    ]
}

/// 按喷嘴直径取塔层模板：0.4 喷嘴沿用静态嵌入模板，其它口径按比例生成同拓扑模板。
pub fn get_wiping_gcode_lines_for_nozzle(nozzle_diameter: f64) -> Vec<String> {
    if !nozzle_diameter.is_finite()
        || nozzle_diameter <= 0.0
        || (nozzle_diameter - TEMPLATE_REF_NOZZLE).abs() < 1e-9
    {
        return get_wiping_gcode_lines();
    }
    scaled_template(nozzle_diameter)
}

/// 绕过 `(20, 20)` 旋转局部坐标（0/90/180/270°）。
pub(crate) fn rotate_local_point(x: f64, y: f64, rotation: u8) -> (f64, f64) {
    let dx = x - TEMPLATE_CENTER;
    let dy = y - TEMPLATE_CENTER;
    match rotation % 4 {
        1 => (TEMPLATE_CENTER - dy, TEMPLATE_CENTER + dx),
        2 => (TEMPLATE_CENTER - dx, TEMPLATE_CENTER - dy),
        3 => (TEMPLATE_CENTER + dy, TEMPLATE_CENTER - dx),
        _ => (x, y),
    }
}

/// 十字塔按旋转档的落笔/起笔点（模板第一条入口 `G1 X20 Y10.19` 旋转后）。
pub fn cross_entry_point(rotation: u8) -> (f64, f64) {
    rotate_local_point(
        super::constants::TOWER_LAYER_ENTRY_X,
        super::constants::TOWER_LAYER_ENTRY_Y,
        rotation,
    )
}

fn rotate_point(x: f64, y: f64, rotation: u8) -> (f64, f64) {
    rotate_local_point(x, y, rotation)
}

/// 把一行带 X/Y 的 G1 坐标绕 (20, 20) 旋转 90°×rotation，其余 token 与注释原样保留。
fn rotate_line(line: &str, rotation: u8) -> String {
    if !line.starts_with("G1 ") && !line.starts_with("G0 ") {
        return line.to_string();
    }
    let (code, suffix) = match line.find(';') {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    };
    let mut x: Option<f64> = None;
    let mut y: Option<f64> = None;
    for tok in code.split_whitespace() {
        if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
            x = Some(v);
        }
        if let Some(v) = tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok()) {
            y = Some(v);
        }
    }
    let (Some(x), Some(y)) = (x, y) else {
        return line.to_string();
    };
    let (nx, ny) = rotate_point(x, y, rotation);
    let mut parts: Vec<String> = Vec::new();
    for tok in code.split_whitespace() {
        if tok.starts_with('X') {
            parts.push(format!("X{}", coord(nx)));
        } else if tok.starts_with('Y') {
            parts.push(format!("Y{}", coord(ny)));
        } else {
            parts.push(tok.to_string());
        }
    }
    format!("{}{}", parts.join(" "), suffix)
}

fn anchor_of(line: &str) -> TemplateAnchor {
    if line.starts_with("G1 X20 Y20 E") {
        TemplateAnchor::MoreExtrudeCenter
    } else if line.starts_with("G1 X29.81 Y20 E") || line.starts_with("G1 X10.19 Y20 E") {
        TemplateAnchor::MoreExtrudeSpoke
    } else {
        TemplateAnchor::None
    }
}

fn cross_layer_lines(nozzle: f64, rotation: u8) -> Vec<LayerLine> {
    let base = get_wiping_gcode_lines_for_nozzle(nozzle);
    let rot = rotation % 4;
    base.into_iter()
        .map(|line| {
            let anchor = anchor_of(&line);
            let text = if rot == 0 {
                line
            } else {
                rotate_line(&line, rot)
            };
            LayerLine { text, anchor }
        })
        .collect()
}

/// 按样式、喷嘴直径与旋转档取出一份塔片模板行。
///
/// - `TowerStyle::Cross`：`rotation` 为 90° 的整数倍（0 = 原样从南侧起笔）。
/// - `TowerStyle::Slicer`：默认单材料密打模板（兼容旧调用；pass2 用
///   [`slicer_layer_lines`] 按层类型/材料块/起笔档取模板）。
pub fn layer_lines(style: TowerStyle, nozzle_diameter: f64, rotation: u8) -> Vec<LayerLine> {
    match style {
        TowerStyle::Cross => cross_layer_lines(nozzle_diameter, rotation),
        TowerStyle::Slicer => slicer_layer::generate(nozzle_diameter, true, 0, 1, rotation),
    }
}

/// 切片器式塔片：按层类型（稀疏/密打）、材料块与起笔轮换档生成。
pub fn slicer_layer_lines(
    nozzle_diameter: f64,
    dense: bool,
    block_index: usize,
    block_count: usize,
    rotation: u8,
) -> Vec<LayerLine> {
    slicer_layer::generate(nozzle_diameter, dense, block_index, block_count, rotation)
}

/// 新接口：一次生成该层所有材料块的闭合矩形 + 填充。
pub fn slicer_layer_plan(
    nozzle_diameter: f64,
    block_count: usize,
    rotation: u8,
    block_styles: &[slicer_layer::BlockFillStyle],
) -> Vec<LayerLine> {
    slicer_layer::generate_plan(nozzle_diameter, block_count, rotation, block_styles)
}

/// 按块子集生成：只输出 `enabled[i] == true` 的块，分带坐标仍按 `block_count`。
pub fn slicer_layer_plan_subset(
    nozzle_diameter: f64,
    block_count: usize,
    rotation: u8,
    block_styles: &[slicer_layer::BlockFillStyle],
    enabled: &[bool],
) -> Vec<LayerLine> {
    slicer_layer::generate_plan_subset(
        nozzle_diameter,
        block_count,
        rotation,
        block_styles,
        enabled,
    )
}

/// 新接口：整塔外墙 4 边（给墙/斜肋固定耗材段单独发射）。
pub fn slicer_wall_lines(nozzle_diameter: f64, rotation: u8) -> Vec<LayerLine> {
    slicer_layer::generate_wall(nozzle_diameter, rotation)
}

/// 切片器式塔片起笔角（模板局部坐标）：给收笔后落点与进出塔使用。
pub fn slicer_entry_point(rotation: u8) -> (f64, f64) {
    slicer_layer::entry_point(rotation)
}

pub use slicer_layer::BlockFillStyle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ref_nozzle_matches_embedded_template_byte_for_byte() {
        assert_eq!(
            get_wiping_gcode_lines_for_nozzle(0.4),
            get_wiping_gcode_lines()
        );
        assert_eq!(
            get_wiping_gcode_lines_for_nozzle(0.0),
            get_wiping_gcode_lines()
        );
    }

    #[test]
    fn bigger_nozzle_uses_wider_loop_gap_and_e() {
        let lines = get_wiping_gcode_lines_for_nozzle(0.6);
        let joined = lines.join("\n");
        assert!(joined.contains("EXTRUDER_REFILL"));
        assert!(joined.contains("TOWER_ZP_ST"));
        // 内圈与外圈的差值 = 0.392 × (0.6/0.4) = 0.588；内半宽 9.202。
        let scale = 1.5;
        let inner_half = TEMPLATE_OUTER_HALF - TEMPLATE_REF_GAP * scale;
        let inner_right = TEMPLATE_CENTER + inner_half;
        let inner_left = TEMPLATE_CENTER - inner_half;
        let inner_top = TEMPLATE_CENTER + inner_half;
        let inner_side = 2.0 * inner_half;
        let e_inner = inner_side * REF_INNER_E_PER_MM * scale;
        assert!(
            joined.contains(&format!(
                "G1 X{} Y{} E{}",
                coord(inner_left),
                coord(inner_top),
                e_val(e_inner)
            )),
            "0.6 模板应使用按喷嘴缩放后的内圈坐标与 E"
        );
        assert!(
            joined.contains(&format!("G1 X{} Y{}", coord(inner_right), coord(inner_top))),
            "预备移动应落在缩放后的内圈右上角"
        );
        let e_outer = 2.0 * TEMPLATE_OUTER_HALF * REF_OUTER_E_PER_MM * scale;
        assert!(joined.contains(&format!("E{}", e_val(e_outer))));
        assert_ne!(joined, get_wiping_gcode_lines().join("\n"));
        // 0.2 喷嘴窄于 0.4：线距收窄，但仍在固定塔体占位内
        let small = get_wiping_gcode_lines_for_nozzle(0.2).join("\n");
        assert_ne!(small, joined);
        assert!(small.contains(&format!(
            "X{} Y{}",
            coord(20.0 - (TEMPLATE_OUTER_HALF - TEMPLATE_REF_GAP * 0.5)),
            coord(20.0 - (TEMPLATE_OUTER_HALF - TEMPLATE_REF_GAP * 0.5))
        )));
    }

    #[test]
    fn zero_rotation_keeps_embedded_template_lines() {
        let lines = layer_lines(TowerStyle::Cross, 0.4, 0);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        let embedded = get_wiping_gcode_lines();
        assert_eq!(
            texts,
            embedded.iter().map(String::as_str).collect::<Vec<_>>()
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.anchor == TemplateAnchor::MoreExtrudeCenter)
                .count(),
            2
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.anchor == TemplateAnchor::MoreExtrudeSpoke)
                .count(),
            2
        );
    }

    #[test]
    fn quarter_rotation_moves_start_from_south_to_east() {
        let south = layer_lines(TowerStyle::Cross, 0.4, 0);
        let east = layer_lines(TowerStyle::Cross, 0.4, 1);
        assert_eq!(south[2].text, "G1 X20 Y10.19");
        assert_eq!(east[2].text, "G1 X29.81 Y20");
        let north = layer_lines(TowerStyle::Cross, 0.4, 2);
        assert_eq!(north[2].text, "G1 X20 Y29.81");
        let west = layer_lines(TowerStyle::Cross, 0.4, 3);
        assert_eq!(west[2].text, "G1 X10.19 Y20");
        // 锚点随旋转一起转：东侧辐条在 90° 后落到北侧。
        assert!(east.iter().any(|l| {
            l.anchor == TemplateAnchor::MoreExtrudeSpoke && l.text == "G1 X20 Y29.81 E.25658"
        }));
        assert_eq!(
            east.iter()
                .filter(|l| l.anchor == TemplateAnchor::MoreExtrudeCenter)
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            vec!["G1 X20 Y20 E.25658", "G1 X20 Y20 E.25658"]
        );
    }

    #[test]
    fn slicer_style_has_perimeter_and_fill_without_cross() {
        let lines = layer_lines(TowerStyle::Slicer, 0.4, 0);
        let joined = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains(";Tower_Layer_Gcode"));
        assert!(joined.contains(";Tower_Layer_Gcode Finished"));
        assert!(!joined.contains(";START_HERE"));
        assert!(!joined.contains(";WIPE_START"));
        assert!(!joined.contains("G1 X20 Y10.19"));
        assert!(lines.iter().all(|l| l.anchor == TemplateAnchor::None));
        // 外圈四条边 + 直线填充，线数远多于空模板。
        let extruding = lines
            .iter()
            .filter(|l| l.text.starts_with("G1 ") && l.text.contains('E'))
            .count();
        assert!(extruding > 20, "应有外圈与多行填充：{extruding}");
        // 换喷嘴后填充线距与 E 跟着缩放。
        let thin = layer_lines(TowerStyle::Slicer, 0.2, 0);
        assert_ne!(thin.len(), lines.len());
    }

    #[test]
    fn slicer_sparse_layer_is_vertical_grid_and_rotates_start() {
        let sparse = slicer_layer_lines(0.4, false, 0, 1, 0);
        let extrusions = sparse
            .iter()
            .filter(|l| l.text.starts_with("G1 ") && l.text.contains('E') && !l.text.contains("E-"))
            .count();
        assert_eq!(extrusions, 7, "外圈 4 条 + 3 条竖直稀疏线");
        assert_eq!(sparse[1].text, "G1 X10.21 Y10.21");
        for (rot, expected) in [
            (0u8, "G1 X10.21 Y10.21"),
            (1, "G1 X29.79 Y10.21"),
            (2, "G1 X29.79 Y29.79"),
            (3, "G1 X10.21 Y29.79"),
        ] {
            let lines = slicer_layer_lines(0.4, false, 0, 1, rot);
            assert_eq!(lines[1].text, expected, "起笔角按层号 mod 4 轮换");
        }
        // BBS：竖线 x 在外墙左右各内缩 2*线宽，y 贴外墙上下边；3 条线在 17.58mm 跨度均分。
        let xs: Vec<&str> = sparse
            .iter()
            .filter(|l| l.text.starts_with("G1 X") && l.text.contains('E') && !l.text.contains("E-"))
            .skip(4)
            .map(|l| {
                l.text
                    .split_whitespace()
                    .find(|t| t.starts_with('X'))
                    .unwrap()
            })
            .collect();
        assert_eq!(xs, vec!["X11.71", "X20", "X28.29"]);
        assert!(sparse.iter().any(|l| l.text == "G1 X20 Y29.29"));
        assert!(sparse
            .iter()
            .any(|l| l.text == "G1 X20 Y10.71 E.59746"));
        assert!(!sparse.iter().any(|l| l.text.contains("TOWER_ZP_ST")));
    }

    #[test]
    fn slicer_material_blocks_are_disjoint() {
        let fill_range = |lines: &[LayerLine]| -> (f64, f64) {
            let mut ys: Vec<f64> = lines
                .iter()
                .filter(|l| {
                    l.text.starts_with("G1 ") && l.text.contains('E') && !l.text.contains("E-")
                })
                .skip(4)
                .filter_map(|l| {
                    l.text
                        .split_whitespace()
                        .find_map(|tok| tok.strip_prefix('Y').and_then(|v| v.parse::<f64>().ok()))
                })
                .collect();
            ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
            (ys[0], *ys.last().unwrap())
        };
        let lower = slicer_layer_lines(0.4, true, 0, 2, 0);
        let upper = slicer_layer_lines(0.4, true, 1, 2, 0);
        let (lower_min, lower_max) = fill_range(&lower);
        let (upper_min, upper_max) = fill_range(&upper);
        assert!(lower_min < lower_max && upper_min < upper_max);
        assert!(
            lower_max + 0.8 < upper_min,
            "不同材料块之间必须留不粘连间隔：lower_max={lower_max}, upper_min={upper_min}"
        );
    }
}
