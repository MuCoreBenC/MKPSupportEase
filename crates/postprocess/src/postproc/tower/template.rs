//! 塔层模板（对照 embed_templates.go，Go:embed 的 include_str! 等价）。
//!
//! 0.4 喷嘴继续逐字节使用静态模板（既有黄金不动）；其它口径按同一拓扑
//! （两条嵌套方形回路 + 四条辐条）缩放回路间距、线宽对应的 E 与坐标，
//! 保持塔体 20×20 占位不膨胀，避免 0.6/0.8 喷嘴沿 0.4 的 0.39mm 线距重复压料。

const TOWER_LAYER_GCODE: &str = include_str!("../../../templates/tower_layer.gcode");

/// 模板的参数基准喷嘴（0.4）。其它喷嘴按比例缩放几何间距与挤出量。
const TEMPLATE_REF_NOZZLE: f64 = 0.4;
const TEMPLATE_CENTER: f64 = 20.0;
const TEMPLATE_OUTER_HALF: f64 = 9.79;
const TEMPLATE_SPOKE_HALF: f64 = 9.81;
const TEMPLATE_REF_GAP: f64 = 0.392;
/// 模板内圈/外圈/辐条在基准喷嘴下的单位长度 E（mm 耗材 / mm 路径）。
const REF_INNER_E_PER_MM: f64 = 0.60441 / 18.796;
const REF_OUTER_E_PER_MM: f64 = 0.58322 / 19.58;
const REF_SPOKE_E_PER_MM: f64 = 0.25658 / 9.81;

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

fn coord(v: f64) -> String {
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
}
