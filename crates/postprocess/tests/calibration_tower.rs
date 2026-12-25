//! 校准件擦料塔：多合一中途插入的一次性校准（EASE 档）按普通模型生成真实擦料塔。
//!
//! 开关 `calibration_tower_wipe_enabled` 开（出厂）：第一层出塔底（Trapezoidal Sheath）、
//! 之后每层出塔片（`;Tower_Layer_Gcode`）；关：一趟没有塔；常规校准档（无 insertBeforeZ）
//! 不论开关都没有塔。
//!
//! 输入是合成的最小校准形状：一层层 `; CHANGE_LAYER` / `; Z_HEIGHT`，挤出包围盒
//! 53.5 × 53.5 命中 `xy-ease`（`insertBeforeZ = 0.4`、`Mode::XyPrecise`）；
//! 50.5 × 50.5 命中 `xy-square-50`（常规校准档，无 insertBeforeZ）。
//! 合成输入写临时文件是正当的（与 `tests/pipeline_tower_ask.rs` 同一条豁免）。
#![allow(clippy::disallowed_methods)]

mod common;

use std::path::PathBuf;

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::pipeline::{self, IrProcessRequest, ProgressEvent, ProgressSink};
use postprocess::postproc::calibration::Mode;

fn fixture_ir() -> Ir {
    common::install_tables();
    let json = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/ir/golden_42274_2.json"),
    )
    .expect("读不到 IR fixture");
    let mut ir: Ir = serde_json::from_str(&json).expect("IR 反序列化失败");
    ir.safety.z_calibration = "new".to_string();
    ir.safety.xy_calibration = "new".to_string();
    ir.safety.calibration_execution_mode = "print_then_calibrate".to_string();
    ir.toolhead.nozzle_switch_temperature = 245.0;
    ir.machine.first_layer_height = 0.2;
    ir.machine.typical_layer_height = 0.2;
    ir.wiping.wiper_x = 20.0;
    ir.wiping.wiper_y = 20.0;
    ir.wiping.outer_structure = "rib".to_string();
    ir.wiping.tower_print_speed = 60.0;
    ir.tower.sheath_speed = 60.0;
    ir.tower.rib_speed_mode = "custom".to_string();
    ir.tower.rib_speed_value = 60.0;
    ir
}

/// 四层 0.2/0.4/0.6/0.8 的合成校准形状：外框 `side` × `side`（左下角 60,60）。
///
/// E 用绝对累加值（每步 +1）：质心判据按 ΔE 加权 —— 每步等权，质心才会落在外框附近
/// 且不触发「旋转 90°/180°」误判；每层第一笔带 `Z` 字面量，层高读得到。
fn calib_content(side: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut e = 0.0f64;
    let x1 = 60.0 + side;
    let y1 = 60.0 + side;
    for i in 1..=4 {
        let z = 0.2 * i as f64;
        out.push("; CHANGE_LAYER".to_string());
        out.push(format!("; Z_HEIGHT: {z:.1}"));
        out.push(format!("; layer num/total_layer_count: {i}/4"));
        out.push("; update layer progress".to_string());
        out.push(format!("M73 L{i}"));
        out.push("; FEATURE: Outer wall".to_string());
        let mut step = |out: &mut Vec<String>, x: f64, y: f64, z: Option<f64>| {
            e += 1.0;
            match z {
                Some(zv) => out.push(format!("G1 X{x:.1} Y{y:.1} Z{zv:.1} E{e:.1}")),
                None => out.push(format!("G1 X{x:.1} Y{y:.1} E{e:.1}")),
            }
        };
        step(&mut out, 60.0, 60.0, Some(z));
        step(&mut out, x1, 60.0, None);
        step(&mut out, x1, y1, None);
        step(&mut out, 60.0, y1, None);
        step(&mut out, 60.0, 60.0, None);
    }
    out.push("; filament end gcode".to_string());
    out.push("M104 S0".to_string());
    out
}

struct Sink;
impl ProgressSink for Sink {
    fn emit(&mut self, _event: ProgressEvent) {}
}

fn write_input(tag: &str, content: &[String]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mkpse-pp-calib-tower-{tag}.gcode"));
    std::fs::write(&path, content.join("\n") + "\n").expect("写临时输入");
    path
}

fn run(tag: &str, content: &[String], ir: Ir, calibration: Mode) -> Vec<String> {
    let path = write_input(tag, content);
    let mut sink = Sink;
    let cancel = CancelToken::new();
    pipeline::process_with_ir(
        IrProcessRequest {
            gcode_path: path.clone(),
            ir,
            output_path: None,
            calibration,
            calibrations: Vec::new(),
            trace: None,
        },
        &mut sink,
        &cancel,
    )
    .unwrap_or_else(|e| panic!("管线跑失败: {e}"));
    std::fs::read_to_string(&path)
        .expect("读产物失败")
        .lines()
        .map(|l| l.to_string())
        .collect()
}

fn tower_slices(out: &[String]) -> usize {
    out.iter()
        .filter(|l| l.trim() == ";Tower_Layer_Gcode Finished")
        .count()
}

fn has_tower_base(out: &[String]) -> bool {
    out.iter()
        .any(|l| l.contains("; === Trapezoidal Sheath Start ==="))
}

/// 开关默认开：EASE 一次性校准（中途插入档）按普通模型从第一层起生成真实塔；
/// 塔打到顶前一层（0.6）即止，最顶层（0.8）不再出片。
#[test]
fn ease_calibration_generates_real_tower_when_enabled() {
    let ir = fixture_ir(); // 默认 `calibration_tower_wipe_enabled = true`
    let out = run("on", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(has_tower_base(&out), "塔底应在第一层生成: {out:?}");
    assert_eq!(
        tower_slices(&out),
        2,
        "只在 0.4/0.6 两层出塔片（最顶层 0.8 不打）: {out:?}"
    );
    // 校准块仍在 0.4 层之后、0.6 层之前；续打之后 0.6 层照样有塔片跟着出
    let resume = out
        .iter()
        .position(|l| l == "; Calibration Runtime: resume printing")
        .expect("应有续打恢复行");
    let slices_after_resume = out
        .iter()
        .skip(resume)
        .filter(|l| l.trim() == ";Tower_Layer_Gcode Finished")
        .count();
    assert_eq!(slices_after_resume, 1, "续打后只在 0.6 层出一片塔片");
    // 0.8 层里不应再有塔片
    let top_layer = out
        .iter()
        .position(|l| l.trim() == "; Z_HEIGHT: 0.8")
        .expect("应有 0.8 层");
    assert!(
        !out.iter()
            .skip(top_layer)
            .any(|l| l.trim() == ";Tower_Layer_Gcode Finished"),
        "最顶层 0.8 不应出塔片: {out:?}"
    );
    // 不再有上一版的小螺旋擦嘴段
    assert!(
        !out.iter()
            .any(|l| l.contains("tower wipe") || l.contains("Mini Spiral")),
        "不应再出现四象限小螺旋擦嘴段"
    );
}

/// 开关关：EASE 一次性校准不生成塔底、不出塔片。
#[test]
fn ease_calibration_skips_tower_when_disabled() {
    let mut ir = fixture_ir();
    ir.prefs.calibration_tower_wipe_enabled = false;
    let out = run("off", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(!has_tower_base(&out), "关闭时不应生成塔底: {out:?}");
    assert_eq!(tower_slices(&out), 0, "关闭时不应生成塔片: {out:?}");
}

/// 常规校准档（`xy-square-50`，无 `insertBeforeZ`）：开关开着也不生成塔。
#[test]
fn regular_calibration_never_generates_tower() {
    let ir = fixture_ir();
    let out = run("regular", &calib_content(50.5), ir, Mode::XyPrecise);
    assert!(!has_tower_base(&out), "常规校准档不应生成塔底: {out:?}");
    assert_eq!(tower_slices(&out), 0, "常规校准档不应生成塔片: {out:?}");
}
