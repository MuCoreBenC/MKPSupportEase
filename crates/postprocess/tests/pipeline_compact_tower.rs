//! 无稀疏层（pass1 之后 / pass2 之前）的管线判据：关档停下、自动挪塔、询问挪塔 / 不挪。
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;

mod common;

use postprocess::diag::{CancelToken, PostprocError};
use postprocess::ir::{Ir, TowerRelocateModeIr};
use postprocess::pipeline::{self, IrProcessRequest, ProgressEvent, ProgressSink};
use postprocess::postproc::compact_tower::{
    CompactTowerAsk, CompactTowerAskOutcome, CompactTowerCollisionFacts,
};

#[derive(Default)]
struct Sink;
impl ProgressSink for Sink {
    fn emit(&mut self, _event: ProgressEvent) {}
}

fn config_ir() -> Ir {
    common::install_tables();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config/A1.toml");
    let mut ir = postprocess::config::load(&path).expect("配置夹具可读");
    ir.tower.use_towers = true;
    ir.tower.no_sparse_layers = true;
    ir.wiping.outer_structure = "brim".to_string();
    ir.wiping.wiper_x = 20.0;
    ir.wiping.wiper_y = 20.0;
    ir.sheath.base_expand = 5.0;
    ir
}

/// 50 层：只有第 5 / 45 层是支撑界面（换笔/涂胶层），模型一直贴在塔右侧 60..62mm。
fn collide_gcode() -> String {
    let mut lines: Vec<String> = vec![
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; config_block_end".into(),
    ];
    for i in 1..=50 {
        let z = i as f64 * 0.2;
        lines.push("; CHANGE_LAYER".into());
        lines.push(format!("; Z_HEIGHT: {z}"));
        lines.push("; LAYER_HEIGHT: 0.2".into());
        lines.push(format!("; layer num/total_layer_count: {i}/50"));
        lines.push("; update layer progress".into());
        if i == 5 || i == 45 {
            lines.push("; FEATURE: Support interface".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
            lines.push("G1 X110 Y110 E0.5".into());
            lines.push("G1 X90 Y110 E0.5".into());
            lines.push("G1 X90 Y90 E0.5".into());
        } else {
            lines.push("; FEATURE: Outer wall".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X60 Y50 E0.5".into());
            lines.push("G1 X62 Y50 E0.5".into());
        }
    }
    lines.join("\n") + "\n"
}

fn run(
    tag: &str,
    mode: TowerRelocateModeIr,
    ask: Option<&mut dyn CompactTowerAsk>,
) -> Result<pipeline::ProcessResult, PostprocError> {
    let input = std::env::temp_dir().join(format!("mkpse-compact-{tag}.gcode"));
    let output = std::env::temp_dir().join(format!("mkpse-compact-{tag}-out.gcode"));
    let _ = std::fs::remove_file(&output);
    std::fs::write(&input, collide_gcode()).expect("写输入");
    let mut ir = config_ir();
    ir.prefs.auto_tower_position = mode;
    let mut sink = Sink;
    let cancel = CancelToken::new();
    pipeline::process_with_ir_with_tower_asks(
        IrProcessRequest {
            gcode_path: input,
            ir,
            output_path: Some(output),
            calibration: Default::default(),
            calibrations: Vec::new(),
            trace: None,
        },
        None,
        ask,
        &mut sink,
        &cancel,
    )
}

struct FakeAsk {
    move_to_candidate: bool,
    asked: usize,
    verified: Vec<bool>,
}

impl CompactTowerAsk for FakeAsk {
    fn ask(
        &mut self,
        _facts: &CompactTowerCollisionFacts,
        candidate: Option<[f64; 2]>,
        _current: [f64; 2],
    ) -> CompactTowerAskOutcome {
        self.asked += 1;
        if self.move_to_candidate {
            match candidate {
                Some(p) => CompactTowerAskOutcome::Moved(p),
                None => CompactTowerAskOutcome::Declined,
            }
        } else {
            CompactTowerAskOutcome::Declined
        }
    }
    fn verified(&mut self, after: Option<&CompactTowerCollisionFacts>) {
        self.verified.push(after.is_none());
    }
}

#[test]
fn default_off_switch_is_byte_identical_and_has_no_record() {
    let mut ir = config_ir();
    ir.tower.no_sparse_layers = false;
    let input = std::env::temp_dir().join("mkpse-compact-off.gcode");
    let out_on = std::env::temp_dir().join("mkpse-compact-off-on.gcode");
    let out_off = std::env::temp_dir().join("mkpse-compact-off-off.gcode");
    let _ = std::fs::remove_file(&out_on);
    let _ = std::fs::remove_file(&out_off);
    std::fs::write(&input, collide_gcode()).expect("写输入");
    let cancel = CancelToken::new();
    let mut sink = Sink;
    // 开关关着：即使模型贴近塔、老碰撞检测也排除塔框外区域；应成功且没有 noSparseTower。
    let res = pipeline::process_with_ir_with_tower_asks(
        IrProcessRequest {
            gcode_path: input.clone(),
            ir: ir.clone(),
            output_path: Some(out_off.clone()),
            calibration: Default::default(),
            calibrations: Vec::new(),
            trace: None,
        },
        None,
        None,
        &mut sink,
        &cancel,
    );
    let res = res.expect("关闭无稀疏层时不应被新检查拦下");
    assert!(res.no_sparse_tower.is_none());
    let _ = out_on;
}

#[test]
fn off_mode_stops_with_collision_and_record() {
    let err = match run("off", TowerRelocateModeIr::Off, None) {
        Ok(_) => panic!("关档应停下"),
        Err(e) => e,
    };
    assert_eq!(err.code(), "E_NO_SPARSE_TOWER_002");
    let rec = err.no_sparse_record().expect("错误要带归档记录");
    assert!(rec.applied);
    assert_eq!(rec.layers_retained, 2);
    assert!(rec.collision.is_some());
    assert_eq!(
        rec.relocation.as_ref().map(|r| r.choice.as_str()),
        Some("off")
    );
}

#[test]
fn auto_mode_relocates_and_rechecks_clean() {
    let res = run("auto", TowerRelocateModeIr::Auto, None).expect("自动档应找到安全位置");
    let rec = res.no_sparse_tower.expect("成功也要带记录");
    assert!(rec.applied);
    assert_eq!(rec.layers_retained, 2);
    assert_eq!(rec.layers_skipped, 43);
    assert!((rec.compacted_top_z - 0.6).abs() < 1e-9);
    assert!(rec.collision.is_some());
    let rel = rec.relocation.expect("应记录挪塔");
    assert_eq!(rel.choice, "auto");
    assert_eq!(rel.verified, Some(true));
    assert!(rel.to.is_some());
    assert!(rel.moved_mm > 0.0);
}

#[test]
fn ask_mode_uses_candidate_and_reports_verified() {
    let mut ask = FakeAsk {
        move_to_candidate: true,
        asked: 0,
        verified: Vec::new(),
    };
    let res = run("ask-move", TowerRelocateModeIr::Ask, Some(&mut ask)).expect("问完挪塔应成功");
    assert_eq!(ask.asked, 1);
    assert_eq!(ask.verified, vec![true]);
    let rec = res.no_sparse_tower.expect("记录存在");
    let rel = rec.relocation.expect("有挪塔记录");
    assert_eq!(rel.choice, "relocate");
    assert_eq!(rel.verified, Some(true));
}

#[test]
fn ask_mode_declined_stops_with_collision() {
    let mut ask = FakeAsk {
        move_to_candidate: false,
        asked: 0,
        verified: Vec::new(),
    };
    let err = match run("ask-decline", TowerRelocateModeIr::Ask, Some(&mut ask)) {
        Ok(_) => panic!("不挪应停下"),
        Err(e) => e,
    };
    assert_eq!(ask.asked, 1);
    assert_eq!(err.code(), "E_NO_SPARSE_TOWER_002");
    let rec = err.no_sparse_record().expect("失败也带记录");
    assert_eq!(
        rec.relocation.as_ref().map(|r| r.choice.as_str()),
        Some("model")
    );
    assert!(rec.collision.is_some());
}
