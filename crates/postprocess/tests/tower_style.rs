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
        if i == 2 || i == 4 || i == 6 || i == 8 {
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

fn run(tag: &str, mut ir: Ir) -> Vec<String> {
    let input = std::env::temp_dir().join(format!("mkpse-tower-style-{tag}.gcode"));
    let output = std::env::temp_dir().join(format!("mkpse-tower-style-{tag}-out.gcode"));
    let _ = std::fs::remove_file(&output);
    std::fs::write(&input, synth_gcode()).expect("写输入");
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
    result.unwrap_or_else(|e| panic!("管线跑失败: {e}"));
    read_lines(&output)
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

#[test]
fn slicer_tower_has_no_cross_and_no_tower_wipe() {
    let mut ir = config_ir();
    ir.tower.tower_style = "slicer".to_string();
    let lines = run("slicer", ir);
    let blocks = tower_blocks(&lines);
    assert!(!blocks.is_empty(), "切片器式应产出塔片");
    assert!(
        lines.iter().all(|l| !l.contains(";START_HERE")),
        "切片器式不应出现十字起笔标记"
    );
    for b in &blocks {
        let joined = b.join("\n");
        assert!(!joined.contains(";WIPE_START"), "塔片内不应有擦嘴标记");
        assert!(!joined.contains(";END_HERE"));
        let extrudes = b
            .iter()
            .filter(|l| {
                let t = l.trim();
                t.starts_with("G1 ") && t.contains('E') && !t.contains("E-")
            })
            .count();
        assert!(extrudes > 20, "应有外圈与多行直线填充：{extrudes}");
    }
    let windows = prepare_windows(&lines);
    assert!(!windows.is_empty());
    for w in &windows {
        assert!(!has_xy_move(w), "切片器式不应有塔上擦嘴移动：{w:?}");
        assert!(has_positive_e_line(w), "换笔补料必须保留：{w:?}");
    }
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
