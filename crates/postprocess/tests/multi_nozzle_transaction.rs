//! 多口径真实样本（0.2 / 0.6）最小回归：验证头部事实与动态模板几何/挤出缩放。
#![allow(clippy::float_cmp)]

use postprocess::postproc::tower;

const HEADER_02: &str = include_str!("fixtures/multi_nozzle/nozzle_02_header.txt");
const HEADER_06: &str = include_str!("fixtures/multi_nozzle/nozzle_06_header.txt");

fn header_value<'a>(header: &'a str, key: &str) -> &'a str {
    let prefix = format!("; {key} =");
    header
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .map(str::trim)
        .unwrap_or_else(|| panic!("header missing {key}"))
}

#[test]
fn real_sample_headers_preserve_nozzle_flow_and_volume_facts() {
    assert_eq!(header_value(HEADER_02, "nozzle_diameter"), "0.2");
    assert_eq!(header_value(HEADER_02, "initial_layer_flow_ratio"), "0.94");
    assert_eq!(header_value(HEADER_02, "filament_flow_ratio"), "0.94");
    assert_eq!(
        header_value(HEADER_02, "filament_max_volumetric_speed"),
        "1"
    );
    assert_eq!(header_value(HEADER_02, "initial_layer_speed"), "16");

    assert_eq!(header_value(HEADER_06, "nozzle_diameter"), "0.6");
    assert_eq!(header_value(HEADER_06, "initial_layer_flow_ratio"), "0.94");
    assert_eq!(header_value(HEADER_06, "filament_flow_ratio"), "0.94");
    assert_eq!(
        header_value(HEADER_06, "filament_max_volumetric_speed"),
        "13"
    );
    assert_eq!(header_value(HEADER_06, "initial_layer_speed"), "35");
    assert_eq!(header_value(HEADER_06, "layer_height"), "0.42");
}

fn extrusion_moves(lines: &[String]) -> Vec<(String, f64)> {
    lines
        .iter()
        .filter_map(|l| {
            let t = l.trim();
            if !t.starts_with("G1 ") || !t.contains(" E") {
                return None;
            }
            let (_, rest) = t.rsplit_once(" E")?;
            let value = rest.split_whitespace().next()?.parse::<f64>().ok()?;
            (value > 0.0).then_some((t.to_string(), value))
        })
        .collect()
}

#[test]
fn template_geometry_and_e_scale_with_nozzle_without_growing_tower_core() {
    let ref04 = tower::get_wiping_gcode_lines();
    let dynamic04 = tower::get_wiping_gcode_lines_for_nozzle(0.4);
    assert_eq!(dynamic04, ref04, "0.4 喷嘴必须继续逐字节使用静态模板");

    let t06 = tower::get_wiping_gcode_lines_for_nozzle(0.6);
    let join06 = t06.join("\n");
    let join04 = ref04.join("\n");
    assert_ne!(join06, join04);
    // 固定 20×20 占位：动态模板坐标不能越界
    for line in &t06 {
        for axis in ['X', 'Y'] {
            if let Some(rest) = line.split(axis).nth(1)
                && let Some(num) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
            {
                assert!(
                    (10.0..=30.0).contains(&num),
                    "模板坐标越出固定塔体范围: {line}"
                );
            }
        }
    }
    // 0.6 / 0.4 = 1.5：内圈坐标间隙扩大（0.588 而不是 0.392）
    let inner_half = 9.79 - 0.392 * 1.5;
    let left = format!("{:.3}", 20.0 - inner_half)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string();
    let top = format!("{:.3}", 20.0 + inner_half)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string();
    assert!(
        join06.contains(&format!("X{left} Y{top}")) || join06.contains(&format!("Y{top}")),
        "0.6 模板应使用缩放后的内圈坐标: {join06}"
    );

    // 正挤出量按喷嘴比例增加（0.6 比 0.4 大 1.5 倍）
    let e04: Vec<f64> = extrusion_moves(&ref04)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    let e06: Vec<f64> = extrusion_moves(&t06).into_iter().map(|(_, e)| e).collect();
    assert_eq!(e04.len(), e06.len(), "模板拓扑段数不变");
    assert!(
        e06.iter().sum::<f64>() > e04.iter().sum::<f64>() * 1.4,
        "0.6 模板总挤出量应按线宽/喷嘴比例放大: 0.4={} 0.6={}",
        e04.iter().sum::<f64>(),
        e06.iter().sum::<f64>()
    );
    // 线宽比例在 E 上近似精确（按相同几何长度）：首条有效内圈 E 约 1.5×
    assert!(
        (e06[0] / e04[0] - 1.5).abs() < 0.02,
        "首条挤出 E 应按 0.6/0.4 缩放: {} vs {}",
        e04[0],
        e06[0]
    );
}
