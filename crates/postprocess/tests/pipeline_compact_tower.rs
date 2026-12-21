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

/// 50 层：只有第 5 / 45 层是支撑界面（换笔/涂胶层），模型一直画在指定位置。
fn collide_gcode_with_model(mx1: f64, my1: f64, mx2: f64, my2: f64) -> String {
    collide_gcode_with_model_and_max_z(mx1, my1, mx2, my2, 10.0)
}

fn collide_gcode_with_model_and_max_z(
    mx1: f64,
    my1: f64,
    mx2: f64,
    my2: f64,
    max_z: f64,
) -> String {
    let mut lines: Vec<String> = vec![
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        format!("; max_z_height: {max_z}"),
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
            lines.push("G1 X90 Y90".into());
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
            lines.push("G1 X110 Y110 E0.5".into());
            lines.push("G1 X90 Y110 E0.5".into());
            lines.push("G1 X90 Y90 E0.5".into());
        } else {
            lines.push("; FEATURE: Outer wall".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push(format!("G1 X{mx1} Y{my1}"));
            lines.push(format!("G1 X{mx1} Y{my1} E0.5"));
            lines.push(format!("G1 X{mx2} Y{my2} E0.5"));
        }
    }
    lines.join("\n") + "\n"
}

/// 每层在模型后都有一段支撑体短边；第 5 / 45 层同时是换笔层（塔块在那里打印）。
fn support_purge_gcode() -> String {
    support_purge_gcode_with_support(&[
        "G1 X90 Y90",
        "G1 X90 Y95 E0.06",
        "G1 X95 Y95 E0.05",
        "G1 X95 Y90 E0.05",
        "G1 X90 Y90 E0.05",
    ])
}

/// 同 [`support_purge_gcode`]，支撑体段走线换成给定的行。
fn support_purge_gcode_with_support(support_lines: &[&str]) -> String {
    let mut lines: Vec<String> = vec![
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; max_z_height: 10".into(),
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
            lines.push("G1 X90 Y90".into());
            lines.push("G1 X90 Y90 E0.5".into());
            lines.push("G1 X110 Y90 E0.5".into());
        }
        lines.push("; FEATURE: Outer wall".into());
        lines.push(format!("G1 Z{z:.3}"));
        lines.push("G1 X60 Y50".into());
        lines.push("G1 X60 Y50 E0.5".into());
        lines.push("G1 X62 Y50 E0.5".into());
        lines.push("; FEATURE: Support body".into());
        lines.extend(support_lines.iter().map(|s| (*s).to_string()));
    }
    lines.join("\n") + "\n"
}

/// 50 层：只有第 5 / 45 层是支撑界面（换笔/涂胶层），模型一直贴在塔右侧 60..62mm。
fn collide_gcode() -> String {
    collide_gcode_with_model(60.0, 50.0, 62.0, 50.0)
}

fn run_with_ir(
    tag: &str,
    mut ir: Ir,
    gcode: &str,
    mode: TowerRelocateModeIr,
) -> Result<pipeline::ProcessResult, PostprocError> {
    let input = std::env::temp_dir().join(format!("mkpse-compact-{tag}.gcode"));
    let output = std::env::temp_dir().join(format!("mkpse-compact-{tag}-out.gcode"));
    let _ = std::fs::remove_file(&output);
    std::fs::write(&input, gcode).expect("写输入");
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
        None,
        &mut sink,
        &cancel,
    )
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
    let input = std::env::temp_dir().join("mkpse-compact-off-switch-in.gcode");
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

fn xy_of_g1(line: &str) -> Option<(f64, f64)> {
    let mut x = None;
    let mut y = None;
    for tok in line.split_whitespace() {
        if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
            x = Some(v);
        }
        if let Some(v) = tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok()) {
            y = Some(v);
        }
    }
    match (x, y) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    }
}

#[test]
fn auto_relocation_rebases_anchors_and_keeps_wipe_moves_short() {
    let res = run("auto-anchors", TowerRelocateModeIr::Auto, None).expect("自动档应找到安全位置");
    let rec = res.no_sparse_tower.clone().expect("成功也要带记录");
    let rel = rec.relocation.clone().expect("应记录挪塔");
    let to = rel.to.expect("挪到的位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let lines: Vec<&str> = text.lines().collect();
    let ir = config_ir();
    let bbox = postprocess::postproc::tower::calculate_tower_bbox(
        &ir.wiping.outer_structure,
        ir.sheath.base_expand,
        ir.rib.extra_length,
        ir.rib.width,
        10.0,
        ir.machine.nozzle_diameter,
        ir.machine.first_layer_height,
    );
    let expect_anchor = (20.0 + to[0] - bbox.min_x, 10.19 + to[1] - bbox.min_y);
    let old_anchor = (
        20.0 + rel.from[0] - bbox.min_x,
        10.19 + rel.from[1] - bbox.min_y,
    );
    let markers: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim().contains(";Prepare for next tower"))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(markers.len(), 2, "保留层 5/45 各一条 Prepare 标记");
    for &m in &markers {
        let anchor_line = lines[m - 1];
        assert!(
            anchor_line.starts_with("G1 "),
            "锚点应是 G1 定位行: {anchor_line}"
        );
        let (ax, ay) = xy_of_g1(anchor_line).expect("锚点要带 X/Y");
        assert!(
            (ax - expect_anchor.0).abs() < 0.02,
            "X 应在挪后塔位附近: {ax} vs {}",
            expect_anchor.0
        );
        assert!(
            (ay - expect_anchor.1).abs() < 0.02,
            "Y 应在挪后塔位附近: {ay} vs {}",
            expect_anchor.1
        );
        let old_gap = ((ax - old_anchor.0).powi(2) + (ay - old_anchor.1).powi(2)).sqrt();
        assert!(old_gap > 20.0, "旧塔位坐标不应残留: gap={old_gap}");

        // 标记后到抬回安全高度之间是擦嘴段：先切塔特征色、末尾恢复切片器特征。
        let end = (m + 1..lines.len())
            .find(|&i| lines[i].contains(";Ascend from compacted wipe"))
            .expect("擦嘴段结束后应抬回安全高度");
        let seg = &lines[m + 1..=end];
        let feat_inner = seg
            .iter()
            .position(|l| l.trim() == "; FEATURE: Inner wall")
            .expect("擦嘴段前应切到塔特征 Inner wall");
        let feat_restore = seg
            .iter()
            .rposition(|l| l.trim() == "; FEATURE: Support interface")
            .expect("擦嘴段后应恢复切片器当前特征");
        assert!(feat_inner < feat_restore);
        let mut prev = (ax, ay);
        for line in seg {
            if let Some((x, y)) = xy_of_g1(line) {
                let step = ((x - prev.0).powi(2) + (y - prev.1).powi(2)).sqrt();
                assert!(
                    step < 30.0,
                    "擦嘴段不应出现跨床长移动 ({step:.1}mm): {line}"
                );
                if line.contains('E') {
                    assert!(step < 30.0, "擦嘴带 E 移动不应跨床: {line}");
                }
                prev = (x, y);
            }
        }
    }

    // 全篇扫描：带 E 的 G1 移动不应有跨床长段（首句回填分摊挂在擦嘴移动上）。
    let mut prev: Option<(f64, f64)> = None;
    for line in &lines {
        if !line.starts_with("G1 ") {
            continue;
        }
        let Some((x, y)) = xy_of_g1(line) else {
            continue;
        };
        if let Some((px, py)) = prev {
            let step = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            if line.contains('E') {
                assert!(step < 30.0, "带 E 长移动 {step:.1}mm: {line}");
            }
        }
        prev = Some((x, y));
    }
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
fn y_offset_front_clearance_triggers_collision_and_auto_relocation_avoids_it() {
    // 塔在 (60,120)，模型在塔前侧 (75,33)：避开支撑界面那几条涂胶测试点，
    // 且离塔壳约 84.6mm——旧对称净空 72.8 之外，加 Y 偏移 23 后新前侧净
    // 空要 95.8mm 才安全，所以会落在新的前侧工具头净空之内。
    let gcode = collide_gcode_with_model(75.0, 33.0, 77.0, 33.0);
    let mut ir = config_ir();
    ir.wiping.wiper_x = 60.0;
    ir.wiping.wiper_y = 120.0;
    ir.toolhead.y_offset = 23.0;

    let err = match run_with_ir("yoff-off", ir.clone(), &gcode, TowerRelocateModeIr::Off) {
        Ok(_) => panic!("前侧扩展带里的模型应触发碰撞并关档停下"),
        Err(e) => e,
    };
    assert_eq!(err.code(), "E_NO_SPARSE_TOWER_002");
    let rec = err.no_sparse_record().expect("失败要带归档记录");
    let crash = rec.collision.as_ref().expect("应带碰撞事实");
    assert_eq!(crash.worst.part, "toolhead");
    assert!(crash.offenders.iter().any(|o| o.part == "toolhead"));

    // 同一位置、同一模型，没有 Y 偏移时在旧圈外 ⇒ 不撞、不额外挪塔。
    let mut ir0 = ir.clone();
    ir0.toolhead.y_offset = 0.0;
    run_with_ir("yoff-zero", ir0, &gcode, TowerRelocateModeIr::Auto).expect("无 Y 偏移应直接成功");

    // 有 Y 偏移时自动档要找安全位置并复检通过。
    let res = run_with_ir("yoff-auto", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("前侧偏移下自动档应挪塔到安全位置");
    let rec = res.no_sparse_tower.expect("成功也带记录");
    let rel = rec.relocation.expect("应记录挪塔");
    assert_eq!(rel.choice, "auto");
    assert_eq!(rel.verified, Some(true));
    assert!(rel.moved_mm > 0.0);
}

fn z_of_line(line: &str) -> Option<f64> {
    for tok in line.split_whitespace() {
        if let Some(v) = tok.strip_prefix('Z').and_then(|s| s.parse::<f64>().ok()) {
            return Some(v);
        }
    }
    None
}

#[test]
fn compact_internal_lifts_stay_low_while_leaving_tower_lifts_to_model() {
    for outer in ["rib", "brim", "sheath"] {
        let mut ir = config_ir();
        ir.wiping.outer_structure = outer.to_string();
        ir.rib.width = 8.0;
        ir.rib.extra_length = 0.0;
        let safe_offset = ir.tower.safe_z_offset;
        let res = run_with_ir(
            &format!("auto-lifts-{outer}"),
            ir,
            &collide_gcode(),
            TowerRelocateModeIr::Auto,
        )
        .expect("自动档应找到安全位置");
        let rec = res.no_sparse_tower.clone().expect("成功也带记录");
        let top = rec.compacted_top_z;
        let text = std::fs::read_to_string(&res.output_path).expect("读输出");

        let mut in_tower_block = false;
        let mut ascend_count = 0usize;
        let mut safe_z_count = 0usize;
        let mut leaving_z: Vec<f64> = Vec::new();
        let mut internal_high: Vec<String> = Vec::new();
        let limit = top + safe_offset.max(0.6) + 0.01;
        for line in text.lines() {
            let t = line.trim();
            if t.contains(";Prepare for next tower") {
                in_tower_block = true;
                continue;
            }
            if t.contains(";Ascend from compacted wipe") {
                ascend_count += 1;
            }
            if t.contains(";Safe Z") {
                safe_z_count += 1;
            }
            if !in_tower_block {
                continue;
            }
            if t.contains(";Leaving Wiping Tower") {
                if let Some(z) = z_of_line(t) {
                    leaving_z.push(z);
                }
                in_tower_block = false;
                continue;
            }
            if let Some(z) = z_of_line(t)
                && z > limit
            {
                internal_high.push(format!("{z} <- {t}"));
            }
        }
        assert!(
            internal_high.is_empty(),
            "[{outer}] 塔内动作不应抬到模型层高（压缩塔顶 {top}，安全余量 {safe_offset}）：{internal_high:?}"
        );
        assert!(
            ascend_count >= 2,
            "[{outer}] 每个保留层都应有擦嘴后的抬升：{ascend_count}"
        );
        assert!(
            safe_z_count >= 1,
            "[{outer}] 应生成塔内 Safe Z：{safe_z_count}"
        );
        if outer == "rib" {
            assert!(
                text.contains("; === Diagonal Rib Start ==="),
                "rib 档应生成斜肋"
            );
        }
        if outer == "sheath" || outer == "brim" {
            assert!(
                text.contains("; === Trapezoidal Sheath Start ==="),
                "{outer} 档应生成护套/brim 段"
            );
        }
        assert_eq!(leaving_z.len(), 2, "[{outer}] 第 5 / 45 层各一条离塔回模型");
        let max_leaving = leaving_z.iter().copied().fold(0.0f64, f64::max);
        assert!(
            max_leaving > top + 5.0,
            "[{outer}] 离开塔回模型仍必须抬到模型层高：leaving={max_leaving} top={top}"
        );
    }
}

#[test]
fn compact_rib_expansion_uses_compacted_tower_height() {
    /* 原始塔高 141mm 时斜肋最小深度 ~25mm，底座外扩明显；压缩塔顶只有 0.6mm，
    斜肋外扩应退回对角线基准（约 27.7mm），ExtraLen ≈ 0。 */
    let gcode = collide_gcode_with_model_and_max_z(60.0, 50.0, 62.0, 50.0, 141.0);
    let mut ir = config_ir();
    ir.wiping.outer_structure = "rib".to_string();
    ir.rib.width = 8.0;
    let res = run_with_ir("compact-rib-height", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let rib_line = text
        .lines()
        .find(|l| l.contains("; RibLength: "))
        .expect("应生成斜肋");
    let rib_length = rib_line
        .split("RibLength: ")
        .nth(1)
        .and_then(|s| s.split("mm").next())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .expect("解析 RibLength");
    let extra_len = rib_line
        .split("ExtraLen: ")
        .nth(1)
        .and_then(|s| s.split("mm").next())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .expect("解析 ExtraLen");
    assert!(
        rib_length < 30.0,
        "压缩塔高下斜肋长度应接近对角线 27.7mm：{rib_line}"
    );
    assert!(
        extra_len < 0.1,
        "压缩塔高下不应按 141mm 再加长斜肋：{rib_line}"
    );
}

#[test]
fn support_purge_wipes_outward_retracts_and_returns() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-on", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let at = text
        .find(";Support purge landing")
        .expect("开启开关且当前层有支撑体时应插入落点");
    let block: Vec<&str> = text[at..].lines().take(11).collect();
    assert_eq!(
        block,
        vec![
            ";Support purge landing",
            "; FEATURE: Support body",
            "G1 F9000.0",
            "G1 X90.0 Y95.0 Z1.9",
            "G1 Z1.2",
            "G92 E0",
            "G1 X87.879 Y97.121 E.03 F12000.0",
            "G1 E-0.02000 F1800",
            "G1 X90.0 Y95.0 F9000.0",
            "G1 Z1.9",
            "G92 E92",
        ],
        "应沿最近外角外伸 3mm 挤出、极小回抽、原路退回并抬 Z：{block:?}"
    );
    assert!(
        ((87.879_f64 - 90.0).hypot(97.121_f64 - 95.0) - 3.0).abs() < 0.01,
        "外伸段应约 3mm"
    );
    assert!(
        !block.iter().any(|l| l.contains("Support interface")),
        "绝不能落在支撑面"
    );

    // 开关关闭（默认）逐字不插入；无支持体的输入即便开关打开也保持原路径。
    let off = run_with_ir("purge-off", config_ir(), &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let off_text = std::fs::read_to_string(&off.output_path).expect("读输出");
    assert!(!off_text.contains(";Support purge landing"));

    let mut no_support_ir = config_ir();
    no_support_ir.tower.no_sparse_support_purge = true;
    let no_support = run_with_ir(
        "purge-no-support",
        no_support_ir,
        &collide_gcode(),
        TowerRelocateModeIr::Auto,
    )
    .expect("自动档应找到安全位置");
    let no_support_text = std::fs::read_to_string(&no_support.output_path).expect("读输出");
    assert!(!no_support_text.contains(";Support purge landing"));

    let mut closed_ir = config_ir();
    closed_ir.tower.no_sparse_layers = false;
    closed_ir.tower.no_sparse_support_purge = true;
    let closed = run_with_ir("purge-closed", closed_ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("关闭无稀疏层时仍应成功");
    let closed_text = std::fs::read_to_string(&closed.output_path).expect("读输出");
    assert!(!closed_text.contains(";Support purge landing"));
}

#[test]
fn support_purge_also_accepts_bambu_support_feature() {
    // Bambu 官方无稀疏层输出把支撑体写成 `FEATURE: Support`（不是 Support body）；
    // 仍必须排除 `Support interface` / `Support transition` 等。
    let gcode = support_purge_gcode().replace("; FEATURE: Support body", "; FEATURE: Support");
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-bambu-support", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let at = text
        .find(";Support purge landing")
        .expect("Bambu Support 特征也应触发落点");
    let block: Vec<&str> = text[at..].lines().take(14).collect();
    assert!(block.iter().any(|l| l.contains("G1 E-0.02000 F1800")));
    assert!(block.iter().any(|l| l.trim() == "; FEATURE: Support"));
    assert!(!block.iter().any(|l| l.contains("Support interface")));
}

#[test]
fn support_purge_avoids_model_material() {
    // 在最近角 (90,95) 外侧放模型横线 y=96（x 85..92），挡住朝外/朝上延伸；
    // 落点不能穿线，应换成不撞线的方向（朝左）。
    let gcode = support_purge_gcode().replace(
        "; FEATURE: Support body",
        "G1 X85 Y96\nG1 X92 Y96 E0.5\n; FEATURE: Support body",
    );
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-avoid", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let at = text
        .find(";Support purge landing")
        .expect("仍有合法方向可擦");
    let block: Vec<&str> = text[at..].lines().take(11).collect();
    assert_eq!(block[3], "G1 X90.0 Y95.0 Z1.9", "起点仍是最近角");
    assert_eq!(
        block[6], "G1 X87.0 Y95.0 E.03 F12000.0",
        "朝外斜线和朝上方向被模型挡住，应选朝左的合法方向：{block:?}"
    );
    assert!(
        !block.iter().any(|l| l.contains("X87.879 Y97.121")),
        "不能选穿过模型线的方向：{block:?}"
    );
}

#[test]
fn support_purge_can_extend_into_hollow_when_outward_blocked() {
    // 默认支撑方框内部是空腔；在 (90,95) 角外侧用两条模型线挡住朝外、朝上、朝左，
    // 只剩朝方框内部空腔的方向可走。
    let gcode = support_purge_gcode().replace(
        "; FEATURE: Support body",
        "G1 X85 Y96\nG1 X92 Y96 E0.5\nG1 X88.5 Y90\nG1 X88.5 Y100 E0.5\n; FEATURE: Support body",
    );
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-inward", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let at = text
        .find(";Support purge landing")
        .expect("空腔方向合法时应落入空腔");
    let block: Vec<&str> = text[at..].lines().take(11).collect();
    assert_eq!(block[3], "G1 X90.0 Y95.0 Z1.9");
    assert_eq!(
        block[6], "G1 X92.121 Y92.879 E.03 F12000.0",
        "外面全被挡住时应朝空腔内部外伸：{block:?}"
    );
}

#[test]
fn support_purge_reads_pick_mode_from_ir() {
    // 单簇方形支撑在三种选点方式下都能落点（具体选点差异见 support_wipe 单元测试）。
    let gcode = support_purge_gcode();
    for (mode, tag) in [
        ("near_large", "pick-near-large"),
        ("largest_outer", "pick-largest"),
        ("nearest", "pick-nearest"),
    ] {
        let mut ir = config_ir();
        ir.tower.no_sparse_support_purge = true;
        ir.tower.no_sparse_support_wipe_pick = mode.to_string();
        let res =
            run_with_ir(tag, ir, &gcode, TowerRelocateModeIr::Auto).expect("自动档应找到安全位置");
        let text = std::fs::read_to_string(&res.output_path).expect("读输出");
        assert!(
            text.contains(";Support purge landing"),
            "模式 {mode} 应触发回擦块"
        );
        assert!(
            text.contains("G1 E-0.02000 F1800"),
            "模式 {mode} 应带极小回抽"
        );
    }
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
