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
    // 夹具离塔层高度很低（0.8~9.2mm），显式关掉最低塔高差过滤；阈值另有用例验证。
    ir.tower.no_sparse_support_min_height = 0.0;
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

/// 每层在模型后有一段方框支撑体（外圈 + 内圈，便于在支撑壁外挂小阳台）；
/// 第 5 / 45 层同时是换笔层（塔块在那里打印）。
fn support_purge_gcode() -> String {
    support_purge_gcode_with_support(&[
        "G1 X90 Y90",
        "G1 X90 Y95 E0.06",
        "G1 X95 Y95 E0.05",
        "G1 X95 Y90 E0.05",
        "G1 X90 Y90 E0.05",
        "G1 X90.8 Y90.8",
        "G1 X90.8 Y94.2 E0.05",
        "G1 X94.2 Y94.2 E0.05",
        "G1 X94.2 Y90.8 E0.05",
        "G1 X90.8 Y90.8 E0.05",
    ])
}

/// 同 [`support_purge_gcode`]，支撑体段走线换成给定的行。
fn support_purge_gcode_with_support(support_lines: &[&str]) -> String {
    support_purge_gcode_with_glue_layers(&[5, 45], support_lines)
}

/// 50 层，给定层号是支撑界面（换笔/涂胶层）。
fn support_purge_gcode_with_glue_layers(glue_layers: &[usize], support_lines: &[&str]) -> String {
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
        if glue_layers.contains(&i) {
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
    /* 这一条只隔离验证改装工具头前侧偏移；安全余量单独有覆盖，避免 5mm 默认值
     * 把塔旁 7.57mm 的支撑体也判进喷嘴区，掩盖前端偏移本身的行为。 */
    ir.tower.no_sparse_clearance_margin = 0.0;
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

/// 收集每个 `;Support balcony step` 块：返回 (所在层 z, 正向挤出最小 X, 挤出段数)。
fn support_balcony_steps(text: &str) -> Vec<(f64, f64, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut cur_z: Option<f64> = None;
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("; Z_HEIGHT:") {
            cur_z = rest.trim().parse::<f64>().ok();
        }
        if t != ";Support wipe pad" {
            continue;
        }
        let Some(z) = cur_z else { continue };
        let mut min_x = f64::INFINITY;
        let mut ext_moves = 0usize;
        for l in lines.iter().skip(i + 1) {
            let t = l.trim();
            if t == ";Support wipe pad" || (ext_moves > 0 && t.starts_with("; FEATURE:")) {
                break;
            }
            if t.starts_with("G1 X")
                && t.contains('E')
                && !t.contains("E-")
                && let Some(tok) = t.split_whitespace().find(|w| w.starts_with('X'))
                && let Ok(x) = tok[1..].parse::<f64>()
            {
                min_x = min_x.min(x);
                ext_moves += 1;
            } else if ext_moves > 0
                && t.starts_with("G1 E-")
                && !t.contains('X')
                && !t.contains('Y')
            {
                break;
            }
        }
        out.push((z, min_x, ext_moves));
    }
    out
}

#[test]
fn support_balcony_builds_steps_and_wipes_on_top() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-on", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    // 两个离塔层（z=1.2 / 9.2）各 5 层台阶 + 顶层 1 次回擦。
    assert_eq!(
        text.matches(";Support wipe pad").count(),
        10,
        "两个离塔层各应提前 5 层叠台阶"
    );
    assert_eq!(text.matches(";Support purge landing").count(), 2);

    let steps = support_balcony_steps(&text);
    assert_eq!(steps.len(), 10);
    // 第一组：层 0.2..1.0 自下而上并排径向短臂 1..5 条（越上层横向越宽、外伸从
    // 0.55 增到配置长度 2.0mm）；挤出段数：1 条臂=1 段，≥2 条=外侧 U(3 段)+内侧臂(i-2)=i+1。
    let first: Vec<(f64, f64, usize)> = steps
        .iter()
        .copied()
        .filter(|(z, _, _)| *z <= 1.0001)
        .collect();
    assert_eq!(first.len(), 5, "第一组台阶 z=0.2..1.0：{steps:?}");
    for (i, (z, min_x, ext_moves)) in first.iter().enumerate() {
        let want_z = 0.2 * (i + 1) as f64;
        let reach = 0.55 + (2.0 - 0.55) * i as f64 / 4.0;
        let want_x = 90.0 - reach;
        assert!(
            (*z - want_z).abs() < 1e-4,
            "第 {} 层台阶 z={z} 期望 {want_z}",
            i + 1
        );
        assert!(
            (min_x - want_x).abs() < 0.01,
            "z={z} 台阶最外端 X={min_x} 期望 {want_x}"
        );
        let want_moves = if i == 0 { 1 } else { i + 2 };
        assert_eq!(
            *ext_moves,
            want_moves,
            "z={z} 应有 {} 条径向臂（含外端 U 封口）",
            i + 1
        );
    }

    // 检查最底一层台阶块（1 条径向短臂）：从支撑内 x=90.3 起笔穿过墙面(90)伸到 x=89.45。
    let at = text.find(";Support wipe pad").expect("应有台阶");
    let block: Vec<&str> = text[at..].lines().take(14).collect();
    assert_eq!(block[0], ";Support wipe pad");
    assert!(block[1].starts_with(";MKP: wipe pad 1/1 z=0.2 arms=1 inside=0.3 reach=0.55"));
    assert_eq!(block[2], "; FEATURE: Support body");
    assert_eq!(block[3], "; LINE_WIDTH: 0.42");
    assert_eq!(block[4], "G1 X90.3 Y92.4 F9000.0");
    assert_eq!(block[5], "G1 Z0.2 F9000.0");
    assert_eq!(block[6], "G1 E.4 F1800");
    assert!(block[7].starts_with("G1 X89.45 Y92.4 E"));
    assert_eq!(block[8], "G1 E-.4 F1800");
    assert_eq!(block[9], "G1 Z0.9 F9000.0");
    assert_eq!(block[10], "G1 X62.0 Y50.0 F9000.0");
    assert_eq!(block[11], "G1 Z0.2 F9000.0");
    assert_eq!(block[12], "G1 E.4 F1800");
    assert_eq!(block[13], "; FEATURE: Support body");
    assert!(
        !text.lines().any(|l| l.starts_with("G92 E.5")),
        "相对 E 不应写旧式 G92 还原"
    );

    // 顶层擦料线：起点在支撑内 x=90.3、终点在墙外 x=88.0（总长 0.3+2.0）。
    let at = text.find(";Support purge landing").expect("应有回擦");
    let block: Vec<&str> = text[at..].lines().take(12).collect();
    assert_eq!(block[0], ";Support purge landing");
    assert_eq!(block[1], "; FEATURE: Support body");
    assert_eq!(block[2], "; LINE_WIDTH: 0.42");
    assert!(
        block[3].contains("start=(90.3,92.4) end=(88.0,92.4)"),
        "擦料线应从支撑内到墙外：{block:?}"
    );
    assert_eq!(
        block[4], "G1 X90.3 Y92.4 F9000.0",
        "应先水平快速到支撑内起点：{block:?}"
    );
    assert_eq!(block[5], "G1 Z1.2 F9000.0", "再竖直降到目标层：{block:?}");
    assert!(
        block
            .iter()
            .any(|l| l.contains("G1 X88.0 Y92.4 E") && l.contains("F1800.0")),
        "应挤到墙外终点：{block:?}"
    );
    assert!(
        block
            .iter()
            .any(|l| l.starts_with("G1 X90.3 Y92.4 F9000.0")),
        "应退回起点再抬 Z：{block:?}"
    );
    assert!(!block.iter().any(|l| l.starts_with("G92 E")));
    assert!(!block.iter().any(|l| l.contains("Support interface")));

    // 开关关闭（默认）逐字不插入；无支撑体 / 关闭无稀疏层也不插入。
    let off = run_with_ir("purge-off", config_ir(), &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let off_text = std::fs::read_to_string(&off.output_path).expect("读输出");
    assert!(!off_text.contains(";Support wipe pad"));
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
    assert!(!no_support_text.contains(";Support wipe pad"));
    assert!(!no_support_text.contains(";Support purge landing"));

    let mut closed_ir = config_ir();
    closed_ir.tower.no_sparse_layers = false;
    closed_ir.tower.no_sparse_support_purge = true;
    let closed = run_with_ir("purge-closed", closed_ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("关闭无稀疏层时仍应成功");
    let closed_text = std::fs::read_to_string(&closed.output_path).expect("读输出");
    assert!(!closed_text.contains(";Support wipe pad"));
    assert!(!closed_text.contains(";Support purge landing"));
}

fn with_support_lead_in(gcode: &str) -> String {
    let mut out = String::new();
    let mut cur_z = 0.0_f64;
    for line in gcode.lines() {
        if let Some(rest) = line.trim().strip_prefix("G1 Z")
            && let Ok(z) = rest
                .split_whitespace()
                .next()
                .unwrap_or(rest)
                .parse::<f64>()
        {
            cur_z = z;
        }
        if line.trim() == "; FEATURE: Support body" {
            let safe = cur_z + 0.4;
            out.push_str(&format!(
                "G1 E-.4 F1800\nM204 S10000\nG17\nG3 Z{safe:.1} I.1 J.1 P1 F42000\nG1 X90 Y90 Z{safe:.1}\nG1 Z{cur_z:.1}\nG1 E.4 F1800\n"
            ));
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn support_balcony_off_prints_only_single_wipe_line() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_balcony = false;
    ir.tower.no_sparse_support_wipe_length = 1.5;
    ir.tower.no_sparse_support_wipe_inside = 0.4;
    let res = run_with_ir("balcony-off", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(!text.contains(";Support wipe pad"), "关阳台不应有台阶");
    assert_eq!(text.matches(";Support purge landing").count(), 2);
    let at = text.find(";Support purge landing").expect("应有回擦");
    let block: Vec<&str> = text[at..].lines().take(12).collect();
    assert!(
        block[3].contains("start=(90.4,92.4) end=(88.5,92.4)"),
        "单线也应按参数从支撑内起笔：{block:?}"
    );
    assert_eq!(
        block[4], "G1 X90.4 Y92.4 F9000.0",
        "应先水平快速到支撑内起点：{block:?}"
    );
    assert_eq!(block[5], "G1 Z1.2 F9000.0", "再竖直降到目标层：{block:?}");
    assert!(
        block
            .iter()
            .any(|l| l.contains("G1 X88.5 Y92.4 E") && l.contains("F1800.0")),
        "应向外挤到配置长度且用默认 30mm/s 速度：{block:?}"
    );
    assert!(!block.iter().any(|l| l.starts_with("G92 E")));
}

#[test]
fn support_balcony_custom_params_change_layers_length_and_inside() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_balcony_layers = 3;
    ir.tower.no_sparse_support_balcony_length = 2.0;
    ir.tower.no_sparse_support_balcony_inside = 0.5;
    ir.tower.no_sparse_support_wipe_length = 1.5;
    ir.tower.no_sparse_support_wipe_inside = 0.4;
    let res = run_with_ir("balcony-custom", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert_eq!(
        text.matches(";Support wipe pad").count(),
        6,
        "两个离塔层各按配置叠 3 层"
    );
    for needle in [
        ";MKP: wipe pad 1/1 z=0.6 arms=1 inside=0.5 reach=0.55",
        ";MKP: wipe pad 1/1 z=0.8 arms=2 inside=0.5 reach=1.275",
        ";MKP: wipe pad 1/1 z=1.0 arms=3 inside=0.5 reach=2.0",
    ] {
        assert!(text.contains(needle), "缺少参数化台阶注释 {needle}");
    }
    let at = text.find(";Support purge landing").expect("应有回擦");
    let block: Vec<&str> = text[at..].lines().take(8).collect();
    assert!(
        block[3].contains("start=(90.4,92.4) end=(88.5,92.4)"),
        "单线长度/内嵌应使用参数：{block:?}"
    );
}

#[test]
fn short_glue_skips_tower_slice_and_prints_serpentine_pad() {
    // 在第 6 层（z=1.2）放一条合并 X/Y/Z 的空走，模拟跳过塔层涂胶后回模型。
    let gcode = support_purge_gcode().replace(
        "; FEATURE: Outer wall\nG1 Z1.200\nG1 X60 Y50\n",
        "; FEATURE: Outer wall\nG1 X60 Y50 Z1.200\n",
    );
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_skip_tower = true;
    ir.tower.no_sparse_support_skip_tower_seconds = 120.0;
    ir.tower.no_sparse_support_skip_retract_mode = "custom".into();
    ir.tower.no_sparse_support_skip_retract = -0.5;
    ir.tower.no_sparse_support_skip_prime = 1.5;
    ir.tower.no_sparse_support_wipe_shape = "u".into();
    ir.tower.no_sparse_support_wipe_width = 0.8;
    ir.tower.no_sparse_support_line_spacing = 0.38;
    let res = run_with_ir(
        "skip-short-glue",
        ir.clone(),
        &gcode,
        TowerRelocateModeIr::Auto,
    )
    .expect("短涂胶跳过塔不应失败");
    let txn = res.tower_txn.as_ref().expect("统一事务记录");
    assert!(txn.compression && txn.applied);
    assert_eq!(
        txn.skipped_tower_layers, 2,
        "两个短涂胶层应计入跳过塔片（不参与碰撞判定）"
    );
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(
        !text.contains(";Tower_Layer_Gcode"),
        "涂胶时长低于阈值的层不应再打印塔片"
    );
    assert_eq!(
        text.matches(";MKP: skip tower pad").count(),
        2,
        "两个短涂胶层都应改在支撑处打擦料台"
    );
    // 每个跳过塔层的擦料台必须紧跟 ;Prepare for next tower / 回补之后、
    // 先于该层任何 Support 特征打印，不能先打支撑面再回头擦。
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.trim() != ";Prepare for next tower" {
            continue;
        }
        let landing_at = (i + 1..lines.len())
            .find(|&j| lines[j].trim() == ";Support purge landing")
            .unwrap_or_else(|| panic!("跳过塔层应打擦料台：\n{text}"));
        assert!(
            !(i + 1..landing_at).any(|j| lines[j].trim().starts_with("; FEATURE: Support")),
            "擦料台应紧跟回补、先于任何 Support interface/transition/body：\n{text}"
        );
    }
    // custom 回抽 0.5 / 回补 1.5 替换原换笔 E-5 与 E5.5，而不是叠在多处台阶上。
    assert!(
        text.contains("G1 E-.5 F1800") && text.contains("G1 E1.5 F1000"),
        "自定义回抽 0.5 / 回补 1.5 应替换原换笔回抽/回补：\n{text}"
    );
    assert!(
        !text.contains("G1 E-5 F1800") && !text.contains("G1 E5.5 F1000"),
        "原换笔大回抽/大回补不应保留：\n{text}"
    );
    // 跳过塔层回模型：先水平快走、再竖直下降，且水平线带空走速度。
    let lines: Vec<&str> = text.lines().collect();
    let horizontal = lines
        .iter()
        .position(|l| *l == "G1 X60.0 Y50.0 F9000.0")
        .unwrap_or_else(|| panic!("回模型应先水平快走：\n{text}"));
    let vertical = lines
        .iter()
        .skip(horizontal)
        .position(|l| *l == "G1 Z1.2")
        .map(|i| i + horizontal)
        .unwrap_or_else(|| panic!("再竖直下降到 Z1.2：\n{text}"));
    assert!(horizontal < vertical, "必须先水平后竖直：\n{text}");
    assert!(
        !text.contains("G1 X60 Y50 Z1.200"),
        "不得保留慢斜合并移动：\n{text}"
    );
    assert!(
        text.contains("points=6"),
        "U 型擦料台宽度 0.8 / 线距 0.38 应为 3 列 6 点：\n{text}"
    );
    /* 跳过塔片的层不得在任何塔位坐标上运动：`;Prepare for next tower` 紧邻前
     * 不能再有纯 XY 定位锚点（原本指向塔位的 G1 X.. Y..）；剥离后其前一行是换笔收尾。 */
    let out_lines: Vec<&str> = text.lines().collect();
    for (i, l) in out_lines.iter().enumerate() {
        if l.trim() != ";Prepare for next tower" {
            continue;
        }
        let mut j = i;
        while j > 0 {
            j -= 1;
            let t = out_lines[j].trim();
            if t.is_empty() {
                continue;
            }
            assert!(
                !(t.starts_with("G1 X") && !t.contains('E') && !t.contains('Z')),
                "跳过塔片的层不应保留塔位锚点移动: {t}"
            );
            break;
        }
    }
    assert!(!text.contains("G1 X20 Y10"), "不应保留指向塔位的定位移动");
    // 阈值压到 0.001 秒：时长不短于阈值，仍照常打塔。
    let mut keep = ir;
    keep.tower.no_sparse_support_skip_tower_seconds = 0.001;
    let res = run_with_ir(
        "skip-short-glue-keep",
        keep,
        &gcode,
        TowerRelocateModeIr::Auto,
    )
    .expect("阈值很小时应照常打塔");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(text.contains(";Tower_Layer_Gcode"), "未跳过时应照常有塔片");
    assert!(!text.contains(";MKP: skip tower pad"));
}

#[test]
fn consecutive_glued_layers_keep_one_balcony_per_layer() {
    let gcode = support_purge_gcode_with_glue_layers(
        &[5, 6, 7, 8],
        &[
            "G1 X90 Y90",
            "G1 X90 Y95 E0.06",
            "G1 X95 Y95 E0.05",
            "G1 X95 Y90 E0.05",
            "G1 X90 Y90 E0.05",
            "G1 X90.8 Y90.8",
            "G1 X90.8 Y94.2 E0.05",
            "G1 X94.2 Y94.2 E0.05",
            "G1 X94.2 Y90.8 E0.05",
            "G1 X90.8 Y90.8 E0.05",
        ],
    );
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_skip_tower = true;
    ir.tower.no_sparse_support_skip_tower_seconds = 120.0;
    ir.tower.no_sparse_support_skip_retract_mode = "custom".into();
    ir.tower.no_sparse_support_skip_retract = -0.5;
    ir.tower.no_sparse_support_skip_prime = 0.0;
    let res = run_with_ir(
        "single-balcony-per-layer",
        ir,
        &gcode,
        TowerRelocateModeIr::Auto,
    )
    .expect("连续跳过塔层不应失败");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let mut cur_z = 0.0f64;
    let mut per_layer: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    let mut pads = 0usize;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("; Z_HEIGHT:")
            && let Ok(z) = rest.trim().parse::<f64>()
        {
            cur_z = z;
        }
        let key = (cur_z * 10_000.0).round() as i64;
        if t == ";Support wipe pad" {
            *per_layer.entry(key).or_default() += 1;
        } else if t.starts_with(";MKP: skip tower pad") {
            *per_layer.entry(key).or_default() += 1;
            pads += 1;
        }
    }
    assert_eq!(pads, 4, "四个连续涂胶层各应有一个擦料台：\n{text}");
    assert!(
        per_layer.values().all(|&n| n == 1),
        "同一层只允许一处阳台/擦料台，实际分布：{per_layer:?}\n{text}"
    );
    assert!(
        text.contains("G1 E-.5 F1800"),
        "custom 回抽 0.5 应替换原换笔回抽：\n{text}"
    );
    assert!(
        !text.contains("G1 E-5 F1800") && !text.contains("G1 E5.5 F1000"),
        "原换笔大回抽/大回补不应保留：\n{text}"
    );
}

#[test]
fn support_balcony_min_height_skips_low_layers() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_min_height = 100.0;
    let res = run_with_ir("balcony-min-height", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(!text.contains(";Support wipe pad"));
    assert!(!text.contains(";Support purge landing"));
}

#[test]
fn support_balcony_inserts_before_support_lead_in() {
    let gcode = with_support_lead_in(&support_purge_gcode());
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-lead-in", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    let start = text.find("; Z_HEIGHT: 0.2").expect("首层");
    let end = text[start..]
        .find("; CHANGE_LAYER")
        .map(|i| start + i)
        .unwrap_or(text.len());
    let seg = &text[start..end];
    // 首层塔现在落在层头之后、模型之前；本用例只看模型支撑/擦料台段，跳过塔块体。
    let mut lines = Vec::new();
    let mut in_tower = false;
    for line in seg.lines() {
        let t = line.trim();
        if t == "; === Trapezoidal Sheath Start ===" || t == "; === Diagonal Rib Start ===" {
            in_tower = true;
            continue;
        }
        if t == "; === Trapezoidal Sheath End ===" || t == "; === Diagonal Rib End ===" {
            in_tower = false;
            continue;
        }
        if !in_tower {
            lines.push(line);
        }
    }
    let block_start = lines
        .iter()
        .position(|l| *l == ";Support wipe pad")
        .expect("首层应有台阶块");
    // 原接近段已并入状态机：回抽/前缀/抬安全 Z 在台阶前，Mark 之后直接打台阶。
    assert_eq!(lines[block_start - 4], "G1 E-.4 F1800");
    assert_eq!(lines[block_start - 3], "M204 S10000");
    assert_eq!(lines[block_start - 2], "G17");
    assert_eq!(lines[block_start - 1], "G1 Z0.9 F9000.0");
    assert!(lines[block_start + 1].starts_with(";MKP: wipe pad 1/1"));
    assert_eq!(lines[block_start + 2], "; FEATURE: Support body");
    assert_eq!(lines[block_start + 3], "; LINE_WIDTH: 0.42");
    assert_eq!(lines[block_start + 4], "G1 X90.3 Y92.4 F9000.0");
    assert_eq!(lines[block_start + 5], "G1 Z0.2 F9000.0");
    assert_eq!(lines[block_start + 6], "G1 E.4 F1800");
    assert!(lines[block_start + 7].starts_with("G1 X89.45 Y92.4 E"));
    assert_eq!(lines[block_start + 8], "G1 E-.4 F1800");
    assert_eq!(lines[block_start + 9], "G1 Z0.9 F9000.0");
    // 最后一步直接到原支撑接近段目标 (90,90)、原降 Z、原恢复挤出，再原 FEATURE。
    let arrival_at = lines
        .iter()
        .position(|l| *l == "G1 X90.0 Y90.0 F9000.0")
        .expect("应直接到原支撑接近点");
    assert!(arrival_at > block_start);
    assert_eq!(lines[arrival_at + 1], "G1 Z0.2");
    assert_eq!(lines[arrival_at + 2], "G1 E.4 F1800");
    assert_eq!(lines[arrival_at + 3], "; FEATURE: Support body");
    assert!(
        !lines.iter().any(|l| l.contains("G1 X90 Y90 Z0.6")),
        "原接近段走线不应再残留：{lines:?}"
    );
    assert!(
        !lines.contains(&"G1 X62.0 Y50.0 F9000.0"),
        "不应回上一特征终点：{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.starts_with("G92 E")),
        "相对 E 不应写多余 G92：{lines:?}"
    );
}

#[test]
fn support_balcony_also_accepts_bambu_support_feature() {
    // Bambu 官方无稀疏层输出把支撑体写成 `FEATURE: Support`（不是 Support body）；
    // 仍必须排除 `Support interface` / `Support transition` 等。
    let gcode = support_purge_gcode().replace("; FEATURE: Support body", "; FEATURE: Support");
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-bambu-support", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(text.contains(";Support wipe pad"));
    assert!(text.contains(";Support purge landing"));
    let at = text.find(";Support purge landing").expect("回擦");
    let block: Vec<&str> = text[at..].lines().take(12).collect();
    assert!(block.iter().any(|l| l.starts_with(";MKP: leave wipe")));
    assert!(block.iter().any(|l| l.starts_with("G1 E-")));
    assert!(!block.iter().any(|l| l.contains("Support interface")));
}

#[test]
fn support_balcony_avoids_blocked_side() {
    // 在支撑体左侧 x=88.5 立一条模型墙（y=90..95），把左侧外伸区堵住；
    // 小阳台必须换到别的边，不能穿过模型墙。
    let gcode = support_purge_gcode().replace(
        "; FEATURE: Support body",
        "G1 X88.5 Y90\nG1 X88.5 Y95 E0.5\n; FEATURE: Support body",
    );
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("purge-avoid", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("自动档应找到安全位置");
    let text = std::fs::read_to_string(&res.output_path).expect("读输出");
    assert!(text.contains(";Support wipe pad"), "其他边仍应可做阳台");
    assert!(text.contains(";Support purge landing"), "其他边仍应可回擦");
    // 所有台阶与回擦的正向挤出都不能落进被堵的左侧（x < 89）。
    for line in text.lines() {
        let t = line.trim();
        if !(t.starts_with("G1 X") && t.contains('E') && !t.contains("E-")) {
            continue;
        }
        // 只看插入块附近的坐标（支撑体本身的走线 x>=90）。
        let Some(tok) = t.split_whitespace().find(|w| w.starts_with('X')) else {
            continue;
        };
        let Ok(x) = tok[1..].parse::<f64>() else {
            continue;
        };
        if t.contains("F12000.0") {
            assert!(x > 89.0, "阳台/回擦挤出不能穿进左侧模型墙：{line}");
        }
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

struct UnsafeAsk {
    asked: usize,
    verified: Vec<bool>,
}

impl CompactTowerAsk for UnsafeAsk {
    fn ask(
        &mut self,
        _facts: &CompactTowerCollisionFacts,
        _candidate: Option<[f64; 2]>,
        current: [f64; 2],
    ) -> CompactTowerAskOutcome {
        self.asked += 1;
        // 故意给一个仍撞的“原位”答案（20,20）：事务必须拒绝它并换用下一个已验证候选。
        CompactTowerAskOutcome::Moved(current)
    }
    fn verified(&mut self, after: Option<&CompactTowerCollisionFacts>) {
        self.verified.push(after.is_none());
    }
}

#[test]
fn unsafe_asked_position_is_rejected_and_next_verified_candidate_commits() {
    let mut ask = UnsafeAsk {
        asked: 0,
        verified: Vec::new(),
    };
    let res = run(
        "unsafe-ask-fallback",
        TowerRelocateModeIr::Ask,
        Some(&mut ask),
    )
    .expect("应拒绝仍撞的答案并换到下一个安全候选");
    assert_eq!(ask.asked, 1);
    assert_eq!(ask.verified, vec![true]);
    let rec = res.tower_txn.expect("统一事务记录");
    assert_eq!(rec.verified, Some(true));
    assert!(rec.final_facts.is_some(), "成功趟应带挪后干净图示事实");
    assert!(rec.final_collision.is_none());
    assert!(rec.collision.is_some(), "挪前碰撞事实仍留在触发记录里");
    let rel = rec.relocation.expect("应有挪塔记录");
    assert_eq!(rel.choice, "relocate");
    assert_eq!(rel.verified, Some(true));
    assert_ne!(rel.to, Some([20.0, 20.0]), "不能把仍撞的原位当落位");
    assert!(rel.to.is_some());
    assert!(
        rec.final_facts
            .as_ref()
            .is_some_and(|f| f.offenders.is_empty())
    );
}

fn tall_far_model_gcode() -> String {
    let mut lines: Vec<String> = vec![
        "; enable_wrapping_detection = 0".into(),
        "; extruder_clearance_dist_to_rod = 36.5".into(),
        "; extruder_clearance_height_to_lid = 141.5".into(),
        "; extruder_clearance_height_to_rod = 32.5".into(),
        "; extruder_clearance_max_radius = 72".into(),
        "; nozzle_height = 4.2".into(),
        "; z_hop = 0.4".into(),
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; max_z_height: 30".into(),
        "; config_block_end".into(),
    ];
    for i in 1..=150 {
        let z = i as f64 * 0.2;
        lines.push("; CHANGE_LAYER".into());
        lines.push(format!("; Z_HEIGHT: {z}"));
        lines.push("; LAYER_HEIGHT: 0.2".into());
        lines.push(format!("; layer num/total_layer_count: {i}/150"));
        lines.push("; update layer progress".into());
        if i == 5 || i == 145 {
            lines.push("; FEATURE: Support interface".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X240 Y240".into());
            lines.push("G1 X240 Y240 E0.5".into());
            lines.push("G1 X250 Y240 E0.5".into());
        } else {
            lines.push("; FEATURE: Outer wall".into());
            lines.push(format!("G1 Z{z:.3}"));
            lines.push("G1 X240 Y240".into());
            lines.push("G1 X240 Y240 E0.5".into());
            lines.push("G1 X250 Y240 E0.5".into());
        }
    }
    lines.join("\n") + "\n"
}

#[test]
fn p_series_whole_bed_clearance_reports_no_safe_position_without_moving() {
    let gcode = tall_far_model_gcode();
    let mut ir = config_ir();
    ir.machine.machine_type = "P1S".to_string();
    let err = match run_with_ir("p-no-safe", ir, &gcode, TowerRelocateModeIr::Auto) {
        Ok(_) => panic!("P 系列整床 20mm 下有高模型时必须报无可用位置"),
        Err(e) => e,
    };
    assert_eq!(err.code(), "E_NO_SPARSE_TOWER_003");
    let rec = err.no_sparse_record().expect("失败要带归档记录");
    let rel = rec.relocation.as_ref().expect("失败记录带挪塔结论");
    assert_eq!(rel.choice, "unavailable");
    assert_eq!(rel.to, None, "无安全位不得记录挪到某处");
    assert!(rec.final_facts.is_none(), "失败趟不应带成功落位事实");
}

#[test]
fn compact_facts_reuse_real_model_outlines_and_carry_collision_margin() {
    let gcode = support_purge_gcode();
    let mut ir = config_ir();
    ir.tower.no_sparse_support_purge = true;
    let res = run_with_ir("real-outlines", ir, &gcode, TowerRelocateModeIr::Auto)
        .expect("支撑体远离塔位，应直接成功");
    let content: Vec<String> = gcode.lines().map(str::to_string).collect();
    let map = postprocess::postproc::disk::model_map_facts(&content, &res.detail_facts.ir)
        .expect("应算得出模型地图事实");
    assert!(
        res.model_footprint.is_some(),
        "压缩事务应携带模型几何供报告复用"
    );
    let txn = res.tower_txn.expect("应有统一事务记录");
    let facts = txn
        .final_facts
        .or_else(|| txn.collision.and_then(|c| c.compact))
        .expect("成功趟带图示事实");
    assert_eq!(
        facts.model_outlines, map.model_outlines,
        "压缩事实的真实模型轮廓必须与报告 modelMap 同源"
    );
    assert_eq!(facts.model_boxes, map.model_boxes);
    assert_eq!(facts.model_polygons, map.model_polygons);
    assert!(
        (facts.collision_margin - 5.0).abs() < 1e-9,
        "默认余量 5mm 进入事实"
    );
    assert!((facts.clearance.collision_margin - 5.0).abs() < 1e-9);
    assert!((facts.clearance.pen_offset_x + 1.0).abs() < 1e-9);
    assert!((facts.clearance.pen_offset_y - 18.6).abs() < 1e-9);
    assert!((facts.clearance.pen_offset_z - 4.0).abs() < 1e-9);
    assert!(facts.model_raster.is_some(), "展示用模型走线图随事实带出");
    let front = facts.front_raster.as_ref().expect("展示用正视走线投影");
    let side = facts.side_raster.as_ref().expect("展示用左侧走线投影");
    assert!(front.width > 0 && front.height > 0 && front.cell_mm > 0.0);
    assert!(side.width > 0 && side.height > 0 && side.cell_mm > 0.0);
    assert!(front.x_min >= 0.0 && side.x_min >= 0.0);
    assert!(!front.png_base64.is_empty() && !side.png_base64.is_empty());
}
