//! 擦料塔样式的定向判据：十字 / 切片器式、十字随机起点、塔上擦嘴开关。
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

use postprocess::diag::{CancelToken, PostprocError};
use postprocess::ir::{Ir, TowerRelocateModeIr};
use postprocess::pipeline::{self, IrProcessRequest, ProgressEvent, ProgressSink};

mod common;

struct Sink;
impl ProgressSink for Sink {
    fn emit(&mut self, _event: ProgressEvent) {}
}

fn config_ir() -> Ir {
    common::install_tables();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config/A1.toml");
    let mut ir = postprocess::config::load(&path).expect("配置夹具可读");
    ir.tower.use_towers = true;
    ir.tower.fast_mode = "follow".to_string();
    ir.tower.no_sparse_layers = false;
    ir.wiping.outer_structure = "brim".to_string();
    ir.wiping.wiper_x = 20.0;
    ir.wiping.wiper_y = 20.0;
    // 让换笔补料走塔上擦嘴块（不藏在自定义卸笔 G-code 里），才能验证开关关闭后仍保留补料。
    ir.toolhead.custom_unmount_gcode = vec!["G1 F30000".to_string()];
    ir
}

/// 10 层合成 G-code：第 2/4/6/8 层为支撑界面（触发换笔/涂胶与塔片），
/// 模型放在 90..110 一带，远离 20×20 塔位。
fn synth_gcode() -> String {
    let mut lines: Vec<String> = vec![
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; max_z_height: 2.0".into(),
        "; config_block_end".into(),
    ];
    for i in 1..=10 {
        let z = i as f64 * 0.2;
        lines.push("; CHANGE_LAYER".into());
        lines.push(format!("; Z_HEIGHT: {z}"));
        lines.push("; LAYER_HEIGHT: 0.2".into());
        lines.push(format!("; layer num/total_layer_count: {i}/10"));
        lines.push("; update layer progress".into());
        if i == 2 || i == 8 {
            lines.push("; FEATURE: Support interface".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X90 Y90".into());
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
            lines.push("G1 X110 Y110 E0.5".into());
            lines.push("G1 X90 Y110 E0.5".into());
            lines.push("G1 X90 Y90 E0.5".into());
        }
        lines.push("; FEATURE: Outer wall".into());
        lines.push(format!("G1 Z{z:.3}"));
        lines.push("G1 X100 Y50".into());
        lines.push("G1 X100 Y50 E0.5".into());
        lines.push("G1 X110 Y50 E0.5".into());
    }
    lines.join("\n") + "\n"
}

fn run_with_gcode(tag: &str, mut ir: Ir, gcode: &str) -> (Vec<String>, pipeline::ProcessResult) {
    let input = std::env::temp_dir().join(format!("mkpse-tower-style-{tag}.gcode"));
    let output = std::env::temp_dir().join(format!("mkpse-tower-style-{tag}-out.gcode"));
    let _ = std::fs::remove_file(&output);
    std::fs::write(&input, gcode).expect("写输入");
    ir.prefs.auto_tower_position = TowerRelocateModeIr::Off;
    let mut sink = Sink;
    let cancel = CancelToken::new();
    let result: Result<pipeline::ProcessResult, PostprocError> = pipeline::process_with_ir(
        IrProcessRequest {
            gcode_path: input,
            ir,
            output_path: Some(output.clone()),
            calibration: Default::default(),
            calibrations: Vec::new(),
            trace: None,
        },
        &mut sink,
        &cancel,
    );
    let result = result.unwrap_or_else(|e| panic!("管线跑失败: {e}"));
    (read_lines(&output), result)
}

fn run(tag: &str, ir: Ir) -> Vec<String> {
    run_with_gcode(tag, ir, &synth_gcode()).0
}

/// 多材料合成输入：`materials` 驱动头部 `filament_type`，每层给出当前 T 槽。
fn synth_multimaterial_gcode(
    materials: &[&str],
    glue_layers: &[usize],
    layer_tools: &[usize],
) -> String {
    let slot_list = (1..=materials.len())
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let mut lines: Vec<String> = vec![
        format!("; filament: {slot_list}"),
        format!("; filament_type = {}", materials.join(";")),
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; max_z_height: 2.0".into(),
        "; config_block_end".into(),
    ];
    for (idx, &slot) in layer_tools.iter().enumerate() {
        let i = idx + 1;
        let z = i as f64 * 0.2;
        lines.push("; CHANGE_LAYER".into());
        lines.push(format!("; Z_HEIGHT: {z}"));
        lines.push("; LAYER_HEIGHT: 0.2".into());
        lines.push(format!(
            "; layer num/total_layer_count: {i}/{}",
            layer_tools.len()
        ));
        lines.push(format!("T{slot}"));
        lines.push("; update layer progress".into());
        if glue_layers.contains(&i) {
            lines.push("; FEATURE: Support interface".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X90 Y90".into());
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
            lines.push("G1 X110 Y110 E0.5".into());
            lines.push("G1 X90 Y110 E0.5".into());
            lines.push("G1 X90 Y90 E0.5".into());
        }
        lines.push("; FEATURE: Outer wall".into());
        lines.push(format!("G1 Z{z:.3}"));
        lines.push("G1 X100 Y50".into());
        lines.push("G1 X100 Y50 E0.5".into());
        lines.push("G1 X110 Y50 E0.5".into());
    }
    lines.join("\n") + "\n"
}

fn read_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .expect("读产物失败")
        .lines()
        .map(|l| l.to_string())
        .collect()
}

/// 每个 `;Prepare for next tower` 之后、下一层注释之前的窗口。
fn prepare_windows(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let t = l.trim();
        if t.contains(";Prepare for next tower") {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            cur = Some(Vec::new());
            continue;
        }
        if let Some(w) = cur.as_mut() {
            if t.starts_with("; layer num") || t == ";Tower_Layer_Gcode" {
                out.push(cur.take().unwrap());
            } else {
                w.push(l.clone());
            }
        }
    }
    if let Some(w) = cur {
        out.push(w);
    }
    out
}

fn layer_window(lines: &[String], layer_num: usize) -> Vec<String> {
    let needle = format!("layer num/total_layer_count: {layer_num}/");
    let Some(start) = lines.iter().position(|l| l.contains(&needle)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for l in &lines[start + 1..] {
        if l.contains("; CHANGE_LAYER") {
            break;
        }
        out.push(l.clone());
    }
    out
}

fn tower_blocks(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let t = l.trim();
        if t == ";Tower_Layer_Gcode" {
            cur = Some(Vec::new());
            continue;
        }
        if t == ";Tower_Layer_Gcode Finished" {
            if let Some(b) = cur.take() {
                out.push(b);
            }
            continue;
        }
        if let Some(b) = cur.as_mut() {
            b.push(l.clone());
        }
    }
    out
}

fn first_xy_after_block_start(block: &[String]) -> Option<String> {
    block
        .iter()
        .find(|l| {
            let t = l.trim();
            t.starts_with("G1 X") && t.contains(" Y")
        })
        .cloned()
}

fn has_xy_move(window: &[String]) -> bool {
    window.iter().any(|l| {
        let t = l.trim();
        t.starts_with("G1 ") && t.contains(" X") && t.contains(" Y")
    })
}

fn has_positive_e_line(window: &[String]) -> bool {
    window.iter().any(|l| {
        let t = l.trim();
        t.starts_with("G1 E")
            && t.split_whitespace()
                .find_map(|tok| tok.strip_prefix('E'))
                .and_then(|v| v.parse::<f64>().ok())
                .is_some_and(|v| v > 0.0)
    })
}

#[test]
fn default_cross_tower_stays_cross_with_tower_wipe() {
    let lines = run("default", config_ir());
    let blocks = tower_blocks(&lines);
    assert!(!blocks.is_empty(), "默认应产出塔片");
    assert!(
        lines.iter().any(|l| l.contains(";START_HERE")),
        "默认应仍是十字模板"
    );
    let windows = prepare_windows(&lines);
    assert!(!windows.is_empty(), "应有回塔窗口");
    assert!(
        windows.iter().all(|w| has_xy_move(w)),
        "默认回塔窗口应有塔上擦嘴移动"
    );
    assert!(windows.iter().all(|w| has_positive_e_line(w)));
}

#[test]
fn cross_tower_wipe_switch_off_skips_moves_but_keeps_refill() {
    let mut ir = config_ir();
    ir.tower.tower_wipe_disabled = true;
    let lines = run("cross-nowipe", ir);
    assert!(lines.iter().any(|l| l.contains(";START_HERE")));
    let windows = prepare_windows(&lines);
    assert!(!windows.is_empty());
    for w in &windows {
        assert!(!has_xy_move(w), "关闭塔上擦嘴后不应有 XY 擦嘴移动：{w:?}");
        assert!(has_positive_e_line(w), "换笔补料必须保留：{w:?}");
    }
}

/// 带 XY 的正挤出条数（排除单独的 `G1 E...` 补料行）。
fn xy_extrude_count(block: &[String]) -> usize {
    block
        .iter()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("G1 ") && t.contains('X') && t.contains('Y') && t.contains('E') && !t.contains("E-")
        })
        .count()
}

fn entry_line(block: &[String]) -> Option<String> {
    block
        .iter()
        .find(|l| {
            let t = l.trim();
            t.starts_with("G1 X") && t.contains(" Y") && !t.contains(" E") && !t.contains(" Z")
        })
        .cloned()
}

/// 外圈之后的填充挤出点（跳过外圈四条边的前 4 个挤出终点）。
fn fill_points(block: &[String]) -> Vec<(f64, f64)> {
    let mut x = None;
    let mut y = None;
    let mut all = Vec::new();
    for l in block {
        let t = l.trim();
        if !t.starts_with("G1 ") {
            continue;
        }
        let mut nx = None;
        let mut ny = None;
        let mut ne = None;
        for tok in t.split_whitespace() {
            if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
                nx = Some(v);
            } else if let Some(v) = tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok()) {
                ny = Some(v);
            } else if let Some(v) = tok.strip_prefix('E').and_then(|s| s.parse::<f64>().ok()) {
                ne = Some(v);
            }
        }
        let has_xy = nx.is_some() || ny.is_some();
        if nx.is_some() {
            x = nx;
        }
        if ny.is_some() {
            y = ny;
        }
        if has_xy && ne.is_some_and(|e| e > 0.0) {
            if let (Some(px), Some(py)) = (x, y) {
                all.push((px, py));
            }
        }
    }
    if all.len() > 4 {
        all[4..].to_vec()
    } else {
        Vec::new()
    }
}

#[test]
fn slicer_tower_is_sparse_off_swap_and_dense_on_swap() {
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let lines = run("slicer", ir);
    let blocks = tower_blocks(&lines);
    assert!(!blocks.is_empty(), "切片器式应产出塔片");
    assert!(
        lines.iter().all(|l| !l.contains(";START_HERE")),
        "切片器式不应出现十字起笔标记"
    );
    let mut sparse_blocks = 0usize;
    let mut dense_blocks = 0usize;
    let mut entries = std::collections::BTreeSet::new();
    for b in &blocks {
        let joined = b.join("\n");
        assert!(!joined.contains(";WIPE_START"), "塔片内不应有擦嘴标记");
        assert!(!joined.contains(";END_HERE"));
        let extrudes = xy_extrude_count(b);
        if extrudes == 4 {
            // 单独的整塔外墙段（固定墙耗材组）：只含 4 条外圈边。
            continue;
        }
        let pts = fill_points(b);
        let xs: std::collections::BTreeSet<i64> = pts
            .iter()
            .map(|(x, _)| (x * 1000.0).round() as i64)
            .collect();
        if extrudes <= 12 {
            sparse_blocks += 1;
            assert_eq!(pts.len(), 3, "普通稀疏块应是矩形边界 + 3 条竖直稀疏线");
            assert_eq!(xs.len(), 3, "稀疏线应是 3 列竖直方向");
        } else {
            dense_blocks += 1;
            assert!(extrudes > 20 && pts.len() > 20, "换笔层应 U/W 密打");
            let fs: Vec<i64> = b
                .iter()
                .filter_map(|l| {
                    l.trim()
                        .strip_prefix("G1 F")
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v.round() as i64)
                })
                .collect();
            assert!(
                fs.windows(5).any(|w| w == [3960, 4500, 5496, 10500, 10550]),
                "换笔密打层应按 BBS 曲线提速：{fs:?}"
            );
        }
        if let Some(entry) = entry_line(b) {
            entries.insert(entry);
        }
    }
    assert!(sparse_blocks >= 2, "普通层应为稀疏竖格：{sparse_blocks}");
    assert!(dense_blocks >= 2, "换笔前/当层应 U/W 密打：{dense_blocks}");
    assert_eq!(
        entries.len(),
        4,
        "每层起笔点应按 mod 4 轮换四角：{entries:?}"
    );
    let windows = prepare_windows(&lines);
    assert!(!windows.is_empty());
    for w in &windows {
        let xy_count = w
            .iter()
            .filter(|l| {
                let t = l.trim();
                t.starts_with("G1 ") && t.contains('X') && t.contains('Y') && !t.contains('E')
            })
            .count();
        assert_eq!(
            xy_count, 1,
            "切片器式回塔只应有一次到起笔点的定位移动（不是擦嘴）：{w:?}"
        );
        assert!(has_xy_move(w), "切片器式应直接落到塔片起笔点：{w:?}");
        assert!(has_positive_e_line(w), "换笔补料必须保留：{w:?}");
    }
    assert!(
        lines.iter().all(|l| l.trim() != "TOWER_ZP_ST"),
        "切片器式不应输出裸 TOWER_ZP_ST"
    );
}

fn parse_tokens(line: &str) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let mut x = None;
    let mut y = None;
    let mut z = None;
    let mut e = None;
    for tok in line.split_whitespace() {
        if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
            x = Some(v);
        } else if let Some(v) = tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok()) {
            y = Some(v);
        } else if let Some(v) = tok.strip_prefix('Z').and_then(|s| s.parse::<f64>().ok()) {
            z = Some(v);
        } else if let Some(v) = tok.strip_prefix('E').and_then(|s| s.parse::<f64>().ok()) {
            e = Some(v);
        }
    }
    (x, y, z, e)
}

#[test]
fn slicer_bbs_u_shape_z_lift_landing_and_speed_ramp() {
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let lines = run("slicer-bbs", ir.clone());
    assert!(lines.iter().all(|l| l.trim() != "TOWER_ZP_ST"));

    // 每个塔片前必须先单独抬 Z（不能 XY+Z 合并）；离塔也先单独抬 Z，再水平空驶。
    let mut starts = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.trim() == ";Tower_Layer_Gcode" {
            starts.push(i);
            if lines[i.saturating_sub(3)..i]
                .iter()
                .any(|p| p.trim() == ";Tower_Layer_Gcode Finished")
            {
                // 同一连续塔段内（未用块后紧跟外墙）不要求再次抬 Z。
                continue;
            }
            let mut found_lift = false;
            let mut found_combined = false;
            for p in lines[i.saturating_sub(10)..i].iter() {
                let t = p.trim();
                if t.starts_with("G1 ") {
                    let (x, y, z, _) = parse_tokens(t);
                    if z.is_some() && x.is_none() && y.is_none() {
                        found_lift = true;
                    }
                    if z.is_some() && (x.is_some() || y.is_some()) {
                        found_combined = true;
                    }
                }
            }
            assert!(found_lift, "进塔前应先单独抬 Z：line {i}");
            assert!(!found_combined, "进塔前不应有 XY+Z 合并空驶：line {i}");
        }
    }
    assert!(!starts.is_empty());
    for (i, l) in lines.iter().enumerate() {
        if l.contains(";Leaving Wiping Tower") {
            let (_, _, z, _) = parse_tokens(l);
            assert!(z.is_none(), "离塔横移不应带 Z（先前应先抬 Z）：{l}");
            let prev = lines[i - 1].trim();
            let (x, y, pz, _) = parse_tokens(prev);
            assert!(
                pz.is_some() && x.is_none() && y.is_none(),
                "离塔前一行应是单独抬 Z：{prev}"
            );
        }
    }

    // 普通层是稀疏竖格（同一 PETG 墙耗材打），密打层是连续 U/W 蛇形。
    let blocks = tower_blocks(&lines);
    let mut sparse_seen = 0;
    let mut dense_seen = 0;
    for b in &blocks {
        let ex = xy_extrude_count(b);
        if ex == 4 {
            // 单独的整塔外墙段（4 条外圈边）。
            continue;
        }
        let pts = fill_points(b);
        assert!(!pts.is_empty());
        let mut outer = Vec::new();
        let mut x = None;
        let mut y = None;
        for l in b {
            let t = l.trim();
            if !t.starts_with("G1 ") {
                continue;
            }
            let (nx, ny, _, ne) = parse_tokens(t);
            if nx.is_some() {
                x = nx;
            }
            if ny.is_some() {
                y = ny;
            }
            if nx.is_some() && ny.is_some() && ne.is_some_and(|e| e > 0.0) {
                outer.push((x.unwrap(), y.unwrap()));
                if outer.len() == 4 {
                    break;
                }
            }
        }
        assert_eq!(outer.len(), 4);
        let min_x = outer.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let max_x = outer.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let min_y = outer.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let max_y = outer.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        if ex <= 12 {
            sparse_seen += 1;
            assert_eq!(pts.len(), 3, "普通稀疏块应是边框 + 3 条竖直竖格");
            let xs: std::collections::BTreeSet<i64> = pts
                .iter()
                .map(|(px, _)| (px * 1000.0).round() as i64)
                .collect();
            assert_eq!(xs.len(), 3, "稀疏竖格应是 3 列");
            let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
            assert!(
                ys.iter().any(|v| (v - min_y).abs() < 1e-3)
                    && ys.iter().any(|v| (v - max_y).abs() < 1e-3),
                "稀疏竖格应贴块上下边"
            );
        } else {
            dense_seen += 1;
            assert!(ex > 20 && pts.len() > 20, "密打层应 U/W 蛇形");
            assert!(
                pts.iter()
                    .all(|(px, _)| (px - min_x).abs() < 1e-3 || (px - max_x).abs() < 1e-3),
                "U/W 蛇形每行/连接应贴块左右边"
            );
            let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
            assert!(
                ys.iter().any(|v| (v - min_y).abs() < 1e-3)
                    && ys.iter().any(|v| (v - max_y).abs() < 1e-3),
                "U/W 行应覆盖块上下边"
            );
            let fs: Vec<i64> = b
                .iter()
                .filter_map(|l| {
                    l.trim()
                        .strip_prefix("G1 F")
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v.round() as i64)
                })
                .collect();
            assert!(
                fs.windows(5).any(|w| w == [3960, 4500, 5496, 10500, 10550]),
                "换笔密打层应按 BBS 曲线提速：{fs:?}"
            );
            assert!(fs.iter().filter(|v| **v == 10550).count() >= 10);
            assert!(!fs.contains(&2100), "默认开启提速后不应继续 35mm/s：{fs:?}");
        }
    }
    assert!(sparse_seen >= 2 && dense_seen >= 2);

    // 收笔后落点 = 下一片塔片真实起笔点。
    let mut prep_count = 0;
    for (i, l) in lines.iter().enumerate() {
        if !l.contains(";Prepare for next tower") {
            continue;
        }
        prep_count += 1;
        let window_xy = lines[i + 1..]
            .iter()
            .take_while(|w| {
                let t = w.trim();
                !t.starts_with("; layer num") && t != ";Tower_Layer_Gcode"
            })
            .find_map(|w| {
                let t = w.trim();
                if t.starts_with("G1 ") && t.contains('X') && t.contains('Y') && !t.contains('E') {
                    Some(parse_tokens(t))
                } else {
                    None
                }
            });
        let entry = lines[i + 1..]
            .iter()
            .skip_while(|w| w.trim() != ";Tower_Layer_Gcode")
            .nth(1)
            .and_then(|w| {
                let t = w.trim();
                if t.starts_with("G1 ") && t.contains('X') && t.contains('Y') && !t.contains('E') {
                    Some(parse_tokens(t))
                } else {
                    None
                }
            });
        let wxy = window_xy.unwrap();
        let e = entry.unwrap();
        let (wx, wy) = (wxy.0.unwrap(), wxy.1.unwrap());
        let (ex, ey) = (e.0.unwrap(), e.1.unwrap());
        assert!(
            (wx - ex).abs() < 1e-3 && (wy - ey).abs() < 1e-3,
            "收笔后落点应为下一片起笔点：window=({wx},{wy}) entry=({ex},{ey})"
        );
    }
    assert!(prep_count > 0);

    // 开关关闭：密打层回退旧的 35mm/s（F2100）慢速。
    let mut ir_off = ir;
    ir_off.tower.tower_speed_ramp = false;
    let lines_off = run("slicer-bbs-noramp", ir_off);
    let dense_off = tower_blocks(&lines_off)
        .into_iter()
        .find(|b| xy_extrude_count(b) > 20)
        .expect("应有密打块");
    let fs_off: Vec<i64> = dense_off
        .iter()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("G1 F")
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| v.round() as i64)
        })
        .collect();
    assert!(fs_off.contains(&2100), "关闭提速应恢复 35mm/s：{fs_off:?}");
    assert!(!fs_off.contains(&10550), "关闭提速不应出现提速值：{fs_off:?}");
}

#[test]
fn slicer_tower_multi_material_blocks_do_not_touch() {
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let gcode = synth_multimaterial_gcode(&["PETG", "PLA"], &[2, 4], &[0, 1, 0, 1, 0]);
    let (lines, res) = run_with_gcode("slicer-mm2", ir, &gcode);
    assert!(
        !res.warnings
            .iter()
            .any(|w| w.key == "postproc.tower_material_overflow")
    );
    let blocks = tower_blocks(&lines);
    let block_groups: Vec<&Vec<String>> = blocks
        .iter()
        .filter(|b| xy_extrude_count(b) > 4)
        .collect();
    assert!(!block_groups.is_empty(), "应有块组塔片");
    let fills: Vec<Vec<(f64, f64)>> = block_groups
        .iter()
        .map(|b| fill_points(b))
        .filter(|p| !p.is_empty())
        .collect();
    assert!(fills.len() >= 2, "每层应完整产出块填充");
    let mut ys: Vec<f64> = fills
        .iter()
        .flatten()
        .map(|(_, y)| (*y * 1000.0).round() / 1000.0)
        .collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut gap = 0.0f64;
    let mut boundary = 0.0f64;
    for pair in ys.windows(2) {
        let d = pair[1] - pair[0];
        if d > gap {
            gap = d;
            boundary = (pair[0] + pair[1]) / 2.0;
        }
    }
    assert!(gap > 0.8, "两种材料块之间应有不粘连间隔：gap={gap}");
    let mut lower_seen = 0;
    let mut upper_seen = 0;
    for block in &fills {
        let all_lower = block.iter().all(|(_, y)| *y < boundary);
        let all_upper = block.iter().all(|(_, y)| *y > boundary);
        assert!(
            all_lower || all_upper,
            "活跃块与未用块应各自保持在自己的矩形分带内，不跨分隔区：{block:?}"
        );
        assert!(
            !block.iter().any(|(_, y)| (*y - boundary).abs() < 0.1),
            "分隔区间不应有填充点：{block:?}"
        );
        if all_lower {
            lower_seen += 1;
        } else {
            upper_seen += 1;
        }
    }
    assert!(lower_seen > 0 && upper_seen > 0, "南北两个块都应存在");
}

#[test]
fn slicer_tower_three_materials_warns_needs_enlarging() {
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let gcode = synth_multimaterial_gcode(&["PETG", "PLA", "ABS"], &[2, 4], &[0, 1, 2, 0, 1]);
    let (lines, res) = run_with_gcode("slicer-mm3", ir, &gcode);
    assert!(
        res.warnings
            .iter()
            .any(|w| w.key == "postproc.tower_material_overflow"),
        "三种材料应在模态框提示需要放大：{:?}",
        res.warnings
    );
    assert!(!tower_blocks(&lines).is_empty(), "警告后仍应正常产出塔片");
}

#[test]
fn slicer_solid_contact_prep_and_wall_schedule() {
    // 两层材料：前 4 层只有 PETG，第 5 层才开始出现 PLA；
    // 按 BBS 规则，PLA 块应从第 1 层就提前 Solid 实心铺垫，第 5 层 Contact 慢速 20mm/s。
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let gcode = synth_multimaterial_gcode(&["PETG", "PLA"], &[2, 4, 6], &[0, 0, 0, 0, 1, 1]);
    let (lines, _) = run_with_gcode("slicer-prep", ir, &gcode);
    // L2：活跃 PETG 块 + 未用 PLA 块（距首次启用 L5 3 层，提前 Solid 铺垫）。
    let l2_win = layer_window(&lines, 2);
    let l2_groups: Vec<Vec<String>> = tower_blocks(&l2_win)
        .into_iter()
        .filter(|b| xy_extrude_count(b) > 4)
        .collect();
    assert!(l2_groups.len() >= 2, "L2 应有活跃块与未用块两组：{}", l2_groups.len());
    let mut l2_fill_groups = 0;
    for g in &l2_groups {
        let pts = fill_points(g);
        if pts.is_empty() {
            continue;
        }
        l2_fill_groups += 1;
        assert!(xy_extrude_count(g) > 20, "提前 Solid/活跃 U-W 都不应是稀疏直线");
    }
    assert!(l2_fill_groups >= 2, "L2 活跃块与 4 层内将启用的未用块都应填充");
    // L5 首次切换 PLA：活跃 PLA 接触层 20mm/s；PETG 停止使用后只留稀疏竖格（3 条）。
    let l5_win = layer_window(&lines, 5);
    let l5_groups: Vec<Vec<String>> = tower_blocks(&l5_win)
        .into_iter()
        .filter(|b| xy_extrude_count(b) > 4)
        .collect();
    let has_slow = l5_groups.iter().any(|g| {
        g.iter().any(|l| l.trim() == "G1 F1200")
    });
    assert!(has_slow, "L5 类别切换层应走 20mm/s 接触层慢速");
    let has_sparse_placeholder = l5_groups.iter().any(|g| {
        let pts = fill_points(g);
        let ex = xy_extrude_count(g);
        ex <= 8 && pts.len() == 3
    });
    assert!(
        has_sparse_placeholder,
        "不再使用的 PETG 块应只保留矩形边界+3 条竖直稀疏格线"
    );
    // 活跃 PLA 密层会提前把下一层的 PLA 块也打了（无 ;Tower Z 标记，仍是上半块），
    // 这样下一层不会退回用 PETG 去填 PLA 块。
    let preprinted_next_layer = l5_groups
        .iter()
        .filter(|g| {
            let joined = g.join("\n");
            xy_extrude_count(g) > 20
                && !joined.contains(";Tower Z")
                && fill_points(g).iter().all(|(_, y)| *y > 37.0)
        })
        .count();
    assert!(
        preprinted_next_layer >= 1,
        "PLA 密层应提前打印下一层 PLA 块，避免逐层交替 PLA/PETG"
    );

    // 长间隔：PLA 到 L9 才首次启用。L2 距启用 7 层 → Sparse 竖格；L5 距启用 4 层 → Solid 提前铺。
    let mut ir2 = config_ir();
    ir2.tower.tower_style = "slicer".to_string();
    let long_gcode = synth_multimaterial_gcode(
        &["PETG", "PLA"],
        &[2, 4, 6, 8, 10],
        &[0, 0, 0, 0, 0, 0, 0, 0, 1, 1],
    );
    let (long_lines, _) = run_with_gcode("slicer-long-prep", ir2, &long_gcode);
    let l2_win = layer_window(&long_lines, 2);
    let l2_inactive_sparse = tower_blocks(&l2_win)
        .into_iter()
        .filter(|b| xy_extrude_count(b) > 4)
        .any(|g| {
            let pts = fill_points(&g);
            let ex = xy_extrude_count(&g);
            ex <= 8 && pts.len() == 3
        });
    assert!(
        l2_inactive_sparse,
        "距启用超过 4 层的未用块必须只打矩形边界+竖直格线，不能提前填充"
    );
    let l5_win = layer_window(&long_lines, 5);
    let l5_prep_solid = tower_blocks(&l5_win)
        .into_iter()
        .filter(|b| xy_extrude_count(b) > 4)
        .filter(|g| {
            let pts = fill_points(g);
            !pts.is_empty()
        })
        .count();
    assert!(
        l5_prep_solid >= 2,
        "距启用 4 层内应开始提前 Solid 填充（L5 应有活跃块+PLA 预铺块）"
    );

    // 多工具同层：层开始是 PLA(T1)，层内后段才有 PETG(T0 墙耗材)；
    // 外墙/斜肋必须延迟到 T0 段之后、下一层 CHANGE_LAYER 之前发射。
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let wall_gcode = synth_wall_schedule_gcode();
    let (wall_lines, _) = run_with_gcode("slicer-wall-sched", ir, &wall_gcode);
    let layer2_start = wall_lines
        .iter()
        .position(|l| l.contains("layer num/total_layer_count: 2/"))
        .expect("层 2");
    let layer3_start = wall_lines
        .iter()
        .position(|l| l.contains("layer num/total_layer_count: 3/"))
        .expect("层 3");
    let late_t0 = wall_lines[layer2_start..layer3_start]
        .iter()
        .rposition(|l| l.trim() == "T0")
        .map(|i| layer2_start + i)
        .expect("层 2 内应有后段 T0");
    let wall_after = wall_lines[late_t0..layer3_start]
        .iter()
        .position(|l| {
            let t = l.trim();
            t == ";Tower_Layer_Gcode"
        })
        .map(|i| late_t0 + i);
    assert!(
        wall_after.is_some(),
        "墙段应等到层内 T0(PETG 墙耗材) 活跃之后再发射：{:#?}",
        &wall_lines[layer2_start..layer3_start]
    );
    let change_layer = wall_lines[layer2_start..layer3_start]
        .iter()
        .position(|l| l.contains("; CHANGE_LAYER"))
        .map(|i| layer2_start + i)
        .unwrap_or(layer3_start);
    // 层 2 的墙块（只含 4 边外圈）应在 T0 之后、换层之前。
    let has_wall_block_between = {
        let mut cur: Vec<String> = Vec::new();
        let mut found = false;
        for l in &wall_lines[late_t0..change_layer] {
            let t = l.trim();
            if t == ";Tower_Layer_Gcode" {
                cur.clear();
            } else if t == ";Tower_Layer_Gcode Finished" {
                if xy_extrude_count(&cur) == 4 {
                    found = true;
                }
                cur.clear();
            } else if !cur.is_empty() || t.starts_with("G1 ") {
                if t == ";Tower_Layer_Gcode" {
                    cur.clear();
                } else {
                    cur.push(l.clone());
                }
            }
        }
        found
    };
    assert!(
        has_wall_block_between,
        "墙段应延迟到层内墙耗材 T0 段后发射"
    );
}

/// 层 1 T0；层 2 先 T1(PLA) 再后段 T0(PETG 墙耗材)；层 3/4 交替。
fn synth_wall_schedule_gcode() -> String {
    let mut lines: Vec<String> = vec![
        "; filament: 1,2".into(),
        "; filament_type = PETG;PLA".into(),
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; max_z_height: 2.0".into(),
        "; config_block_end".into(),
    ];
    let seq = [0usize, 1, 0, 1];
    for (idx, slot) in seq.iter().enumerate() {
        let i = idx + 1;
        let z = i as f64 * 0.2;
        lines.push("; CHANGE_LAYER".into());
        lines.push(format!("; Z_HEIGHT: {z}"));
        lines.push("; LAYER_HEIGHT: 0.2".into());
        lines.push(format!("; layer num/total_layer_count: {i}/{}", seq.len()));
        lines.push(format!("T{slot}"));
        lines.push("; update layer progress".into());
        if i == 2 {
            lines.push("; FEATURE: Support interface".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X90 Y90".into());
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
            lines.push("G1 X110 Y110 E0.5".into());
            lines.push("G1 X90 Y110 E0.5".into());
        }
        lines.push("; FEATURE: Outer wall".into());
        lines.push(format!("G1 Z{z:.3}"));
        lines.push("G1 X100 Y50".into());
        lines.push("G1 X100 Y50 E0.5".into());
        lines.push("G1 X110 Y50 E0.5".into());
        if i == 2 {
            // 同层后段切到墙耗材 PETG（白色）。
            lines.push("T0".into());
        }
    }
    lines.join("\n") + "\n"
}

#[test]
fn cross_random_start_is_deterministic_and_varies_sides() {
    let mut ir = config_ir();
    ir.tower.cross_random_start = true;
    let first = run("random-a", ir.clone());
    let second = run("random-b", ir);
    let blocks_a = tower_blocks(&first);
    let blocks_b = tower_blocks(&second);
    assert_eq!(blocks_a, blocks_b, "同一输入两次生成应完全一致");
    assert!(blocks_a.len() >= 2, "应有多片塔片");
    let entries: std::collections::BTreeSet<String> = blocks_a
        .iter()
        .filter_map(|b| first_xy_after_block_start(b))
        .collect();
    assert!(
        entries.len() >= 2,
        "随机起点应在四向间变化，而不是固定南侧：{entries:?}"
    );
    // 回塔落点不再固定南中：按塔自身四向，落点取下一片打印点（塔片起笔臂）的
    // 相邻两侧之一并交替随机，既不相等于打印点也不在正对面。
    let mut pts = Vec::new();
    for b in &blocks_a {
        for l in b {
            let t = l.trim();
            if t.starts_with("G1 ") {
                let (x, y, _, _) = parse_tokens(t);
                if let (Some(x), Some(y)) = (x, y) {
                    pts.push((x, y));
                }
            }
        }
    }
    let center_x = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min)
        + pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max))
        / 2.0;
    let center_y = (pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min)
        + pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max))
        / 2.0;
    let arm_rotation = |x: f64, y: f64| -> Option<u8> {
        let dx = x - center_x;
        let dy = y - center_y;
        if dx.abs() < 1.0 && dy.abs() < 1.0 {
            return None;
        }
        if dx.abs() > dy.abs() {
            Some(if dx > 0.0 { 1 } else { 3 })
        } else {
            Some(if dy > 0.0 { 2 } else { 0 })
        }
    };
    let mut landings: Vec<(f64, f64)> = Vec::new();
    let mut pairs = 0usize;
    for (i, l) in first.iter().enumerate() {
        if !l.contains(";Prepare for next tower") {
            continue;
        }
        let landing = first[i + 1..]
            .iter()
            .take_while(|w| w.trim() != ";Tower_Layer_Gcode")
            .find_map(|w| {
                let t = w.trim();
                if t.starts_with("G1 ") && t.contains('X') && t.contains('Y')
                    && !t.contains('E') && !t.contains('Z')
                {
                    let (x, y, _, _) = parse_tokens(t);
                    Some((x.unwrap(), y.unwrap()))
                } else {
                    None
                }
            });
        let entry = first[i + 1..]
            .iter()
            .skip_while(|w| w.trim() != ";Tower_Layer_Gcode")
            .skip(1)
            .find_map(|w| {
                let t = w.trim();
                if t.starts_with("G1 ") && t.contains('X') && t.contains('Y')
                    && !t.contains('E') && !t.contains('Z')
                {
                    let (x, y, _, _) = parse_tokens(t);
                    Some((x.unwrap(), y.unwrap()))
                } else {
                    None
                }
            });
        let (lx, ly) = landing.expect("Prepare 后应有落笔定位");
        let (ex, ey) = entry.expect("下一片塔片应有起笔定位");
        let lrot = arm_rotation(lx, ly).expect("落点应位于塔的一条臂上");
        let erot = arm_rotation(ex, ey).expect("打印点应位于塔的一条臂上");
        let delta = (lrot + 4 - erot) % 4;
        assert!(
            delta == 1 || delta == 3,
            "落点应位于打印点相邻侧（不相等于/不相对）：landing_rot={lrot} print_rot={erot} landing=({lx},{ly}) entry=({ex},{ey})"
        );
        assert!(
            (lx - ex).abs() > 1.0 || (ly - ey).abs() > 1.0,
            "落点不应与打印点重合：landing=({lx},{ly}) entry=({ex},{ey})"
        );
        landings.push((lx, ly));
        pairs += 1;
    }
    assert!(pairs >= 2, "应有多次回塔落笔配对");
    let unique: std::collections::BTreeSet<(i64, i64)> = landings
        .iter()
        .map(|(x, y)| ((x * 1000.0).round() as i64, (y * 1000.0).round() as i64))
        .collect();
    assert!(unique.len() >= 2, "相邻两侧应交替随机落笔：{landings:?}");
}

#[test]
fn legacy_ir_defaults_to_cross_and_tower_wipe_on() {
    let ir = config_ir();
    assert_eq!(ir.tower.tower_style, "cross");
    assert!(!ir.tower.cross_random_start);
    assert!(!ir.tower.tower_wipe_disabled);
    let lines = run("legacy-default", ir);
    assert!(lines.iter().any(|l| l.contains(";START_HERE")));
    let windows = prepare_windows(&lines);
    assert!(windows.iter().all(|w| has_xy_move(w)));
}
