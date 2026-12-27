//! 校准件擦料塔（走普通模型同款流程）+ 智能降温回温。
//!
//! - 开关 `calibration_tower_wipe_enabled` 开（出厂）：第一层出塔底（Trapezoidal Sheath）、
//!   之后每层出塔片（`;Tower_Layer_Gcode`，止于顶前一层）；切笔回抽按 `MKP_retract` 设置、
//!   收笔后走 `;Prepare for next tower` + 塔上擦嘴移动 + `MKP_extrude` 补料、续打不回顶层最后点。
//! - 开关关：一趟没有塔、也没有塔上擦嘴段；续打还是原来的固定 ±2mm 口径。
//! - 常规校准档（无 insertBeforeZ）不论开关都没有塔。
//! - 降温：总闸是预设 `nozzle_cooling`；开时预估涂胶时长 ≤10s 不降温，>10s 才降；
//!   降了就在预估剩余 ≈10s 处插不阻断的 `M104 S{打印温度}`，续打处 `M109` 阻断兜底。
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
    /* 换笔回抽/补料按用户一套：MKP_retract=-6、25mm/s；补料 6.5（auto=6.5）、25mm/s。 */
    ir.gcode.mkp_retract = -6.0;
    ir.gcode.mkp_retract_speed = 25.0;
    ir.gcode.mkp_extrude = 6.5;
    ir.gcode.mkp_extrude_speed = 25.0;
    ir.gcode.mkp_retract_at = "model".to_string();
    ir.gcode.mkp_extrude_spread = false;
    /* 挂载 / 卸载模板：与真机预设同形（`filter_e_moves` 会把模板里的 E 行滤掉）。 */
    ir.toolhead.custom_mount_gcode = [
        "G92 E0",
        "L801",
        "M204 S10000",
        "G1 X168 F30000",
        "G1 X182 F10000",
        "G1 X168 F30000",
        "G1 F30000",
    ]
    .map(String::from)
    .to_vec();
    ir.toolhead.custom_unmount_gcode = [
        "M106 S[AUTO]",
        "G1 X168 F30000",
        "G1 X189 F10000",
        "G1 X168 F6000",
        "G1 F30000",
        "L802",
        "G92 E0",
        "G1 F30000",
    ]
    .map(String::from)
    .to_vec();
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

fn pos_of(out: &[String], needle: &str) -> usize {
    out.iter()
        .position(|l| l.trim() == needle)
        .unwrap_or_else(|| panic!("找不到 {needle}: {out:?}"))
}

/// 某段区间里 `G1 X… Y…` 走线的数量。
fn xy_moves_between(out: &[String], from: usize, to: usize) -> usize {
    out[from..to]
        .iter()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("G1 ") && t.contains('X') && t.contains('Y') && !t.contains('E')
        })
        .count()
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
    let resume = pos_of(&out, "; Calibration Runtime: resume printing");
    let slices_after_resume = out
        .iter()
        .skip(resume)
        .filter(|l| l.trim() == ";Tower_Layer_Gcode Finished")
        .count();
    assert_eq!(slices_after_resume, 1, "续打后只在 0.6 层出一片塔片");
    // 0.8 层里不应再有塔片
    let top_layer = pos_of(&out, "; Z_HEIGHT: 0.8");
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

/// 带塔：切笔回抽 / 收笔后塔上擦嘴 5 条 + MKP_extrude 补料 / 续打不回上一层最后点。
#[test]
fn ease_calibration_with_tower_follows_normal_model_swap_flow() {
    let ir = fixture_ir();
    let out = run("flow", &calib_content(53.5), ir, Mode::XyPrecise);

    // 切笔回抽按设置（MKP_retract=-6 / 25mm/s → F1500.0），不再写死 E-2.0
    let retract = pos_of(&out, "G1 E-6.0 F1500.0");
    let mount = pos_of(&out, ";Mounting Toolhead");
    assert!(retract < mount, "回抽应在挂笔之前: {out:?}");
    assert!(
        !out.iter().any(|l| l.trim() == "G1 E-2.0 F1800"),
        "带塔时不再用写死的 -2.0: {out:?}"
    );

    // 收笔 → 音乐 → resume → 到塔定位 → Prepare for next tower → M109 兜底 → 擦嘴 5 条 → 补料
    let unmount = pos_of(&out, ";Toolhead Unmounted");
    let resume = pos_of(&out, "; Calibration Runtime: resume printing");
    let prepare = pos_of(&out, ";Prepare for next tower");
    let m109 = pos_of(&out, "M109 S245");
    let z_tower = pos_of(&out, "G1 Z0.4");
    let refill = pos_of(&out, "G1 E6.5 F1500.0");
    assert!(
        unmount < resume
            && resume < prepare
            && prepare < m109
            && m109 < z_tower
            && z_tower < refill,
        "顺序不对: unmount={unmount} resume={resume} prepare={prepare} m109={m109} z={z_tower} refill={refill}"
    );
    assert_eq!(
        xy_moves_between(&out, z_tower, refill),
        5,
        "PETG 擦嘴 5 条移动（塔上那几处）: {out:?}"
    );
    // 续打不再先回上一层最后一点（合成内容最后一点是 60,60），直接去塔
    assert!(
        !out.iter().any(|l| l.trim() == "G1 X60.0 Y60.0"),
        "resume 不应先回 (60,60): {out:?}"
    );
    // 带塔时续打也不再写死补回 E2.0
    assert!(
        !out.iter().any(|l| l.trim() == "G1 E2.0 F1800"),
        "带塔时补料走 MKP_extrude，不再写死 E2.0: {out:?}"
    );
}

/// MKP_retract_at=wait：回抽落在挂载块里第一条带 X 的移动之后（与普通模型同落点）。
#[test]
fn tower_retract_at_wait_lands_inside_mount_block() {
    let mut ir = fixture_ir();
    ir.gcode.mkp_retract_at = "wait".to_string();
    let out = run("wait", &calib_content(53.5), ir, Mode::XyPrecise);
    let mount = pos_of(&out, ";Mounting Toolhead");
    let mounted = pos_of(&out, ";Toolhead Mounted");
    let retract = pos_of(&out, "G1 E-6.0 F1500.0");
    assert!(
        mount < retract && retract < mounted,
        "wait 档回抽应落在挂载块里: {out:?}"
    );
    let first_x = out[mount..retract]
        .iter()
        .position(|l| {
            let t = l.trim();
            t.starts_with("G1") && t.contains('X')
        })
        .expect("挂载块里应有带 X 的移动");
    assert!(
        mount + first_x + 1 == retract,
        "wait 档回抽应紧跟第一条带 X 的移动: {out:?}"
    );
}

/// MKP_extrude_spread：补料摊到 5 条擦嘴移动上（合计 6.5），不再单独挤一笔。
#[test]
fn tower_wipe_spreads_extrude_over_moves_when_enabled() {
    let mut ir = fixture_ir();
    ir.gcode.mkp_extrude_spread = true;
    let out = run("spread", &calib_content(53.5), ir, Mode::XyPrecise);
    let z_tower = pos_of(&out, "G1 Z0.4");
    let exit = out[z_tower..]
        .iter()
        .position(|l| l.trim() == "G1 F9000.0")
        .expect("擦嘴段应以恢复空走速度收尾");
    let wipe_moves = &out[z_tower + 1..z_tower + exit];
    let e_total: f64 = wipe_moves
        .iter()
        .filter_map(|l| {
            l.split_whitespace()
                .find_map(|t| t.strip_prefix('E'))
                .and_then(|v| v.parse::<f64>().ok())
        })
        .sum();
    assert!(
        (e_total - 6.5).abs() < 1e-9,
        "5 条擦嘴移动上的 E 合计应为 6.5，实际 {e_total}: {out:?}"
    );
    assert!(
        !out.iter().any(|l| l.trim() == "G1 E6.5 F1500.0"),
        "spread 开时不应再有单独一笔补料: {out:?}"
    );
}

/// 开关关：EASE 一次性校准不生成塔底、不出塔片，也没有塔上擦嘴段；续打仍走旧口径。
#[test]
fn ease_calibration_skips_tower_when_disabled() {
    let mut ir = fixture_ir();
    ir.prefs.calibration_tower_wipe_enabled = false;
    let out = run("off", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(!has_tower_base(&out), "关闭时不应生成塔底: {out:?}");
    assert_eq!(tower_slices(&out), 0, "关闭时不应生成塔片: {out:?}");
    assert!(
        !out.iter().any(|l| l.trim() == ";Prepare for next tower"),
        "关闭时不应有塔上擦嘴段: {out:?}"
    );
    // 旧口径保留：回到上一层最后点 + 写死补回 2.0
    assert!(
        out.iter().any(|l| l.trim() == "G1 X60.0 Y60.0"),
        "无塔时续打仍回上一层最后点: {out:?}"
    );
    assert!(
        out.iter().any(|l| l.trim() == "G1 E2.0 F1800"),
        "无塔时仍写死补回 2.0: {out:?}"
    );
}

/// 常规校准档（`xy-square-50`，无 `insertBeforeZ`）：开关开着也不生成塔。
#[test]
fn regular_calibration_never_generates_tower() {
    let ir = fixture_ir();
    let out = run("regular", &calib_content(50.5), ir, Mode::XyPrecise);
    assert!(!has_tower_base(&out), "常规校准档不应生成塔底: {out:?}");
    assert_eq!(tower_slices(&out), 0, "常规校准档不应生成塔片: {out:?}");
}

/// 降温：`nozzle_cooling` 总闸开 + 预估时长 >10s → 块头 `M104 S30`，
/// 并在块内（挂笔后、收笔前）插一句不阻断的 `M104 S{打印温度}` 提前回温；
/// 续打处 `M109 S{打印温度}` 阻断兜底保留。
#[test]
fn cooling_cools_and_preheats_when_long_enough() {
    let mut ir = fixture_ir();
    ir.wiping.nozzle_cooling = true;
    /* 50mm/s 笔画：整块预估约 20s（>10s 阈值） */
    ir.toolhead.max_speed = 3000.0;
    let out = run("cool-long", &calib_content(53.5), ir, Mode::XyPrecise);
    let cool = pos_of(&out, "M104 S30");
    let preheat = pos_of(&out, "M104 S245");
    let mount = pos_of(&out, ";Mounting Toolhead");
    let unmount = pos_of(&out, ";Unmounting Toolhead");
    assert!(cool < mount, "块头降温应在挂笔前: {out:?}");
    assert!(
        mount < preheat && preheat < unmount,
        "提前回温应落在涂胶过程中（挂笔后、收笔前）: {out:?}"
    );
    assert!(
        out.iter().any(|l| l.trim() == "M109 S245"),
        "续打处阻断兜底 M109 应保留: {out:?}"
    );
}

/// 降温：`nozzle_cooling` 开但图形面很小（预估 ≤10s）→ 不降温也不插回温。
#[test]
fn cooling_skips_when_estimated_duration_too_short() {
    let mut ir = fixture_ir();
    ir.wiping.nozzle_cooling = true;
    /* 默认 200mm/s 笔画：整块预估约 8s（≤10s 阈值） */
    let out = run("cool-short", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(
        !out.iter().any(|l| l.trim() == "M104 S30"),
        "预估时长太短不该降温: {out:?}"
    );
    assert!(
        !out.iter().any(|l| l.trim() == "M104 S245"),
        "没降温不该提前回温: {out:?}"
    );
    assert!(
        out.iter().any(|l| l.trim() == "M109 S245"),
        "续打处阻断兜底 M109 仍保留: {out:?}"
    );
}

/// 降温：`nozzle_cooling` 关（用户当前预设）→ 哪怕涂胶很长也不降温、不预热。
#[test]
fn cooling_is_gated_by_nozzle_cooling_switch() {
    let mut ir = fixture_ir();
    ir.wiping.nozzle_cooling = false;
    ir.toolhead.max_speed = 3000.0;
    let out = run("cool-off", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(
        !out.iter().any(|l| l.trim() == "M104 S30"),
        "总闸关着不该降温: {out:?}"
    );
    assert!(
        !out.iter().any(|l| l.trim() == "M104 S245"),
        "总闸关着不该预热: {out:?}"
    );
}

/// 提前回温温度用原始喷嘴打印温度（`nozzle_switch_temperature` 是多少就是多少，不写死 245）。
#[test]
fn cooling_preheat_uses_the_original_print_temperature() {
    let mut ir = fixture_ir();
    ir.wiping.nozzle_cooling = true;
    ir.toolhead.max_speed = 3000.0;
    ir.toolhead.nozzle_switch_temperature = 230.0;
    let out = run("cool-temp", &calib_content(53.5), ir, Mode::XyPrecise);
    assert!(
        out.iter().any(|l| l.trim() == "M104 S230"),
        "提前回温应升回原打印温度 230: {out:?}"
    );
    assert!(
        out.iter().any(|l| l.trim() == "M109 S230"),
        "兜底 M109 也应是 230: {out:?}"
    );
    assert!(
        !out.iter()
            .any(|l| l.trim() == "M104 S245" || l.trim() == "M109 S245"),
        "不该出现写死的 245: {out:?}"
    );
}

/// 无塔（开关关）的一次性校准同样跟总闸 / 预估时长走降温回温；
/// 续打仍是旧口径（回位 + 写死补回 2.0）。
#[test]
fn no_tower_cooling_still_follows_switch_and_threshold() {
    // 总闸开 + 预估 >10s：块头降温 + 提前回温
    let mut ir = fixture_ir();
    ir.prefs.calibration_tower_wipe_enabled = false;
    ir.wiping.nozzle_cooling = true;
    ir.toolhead.max_speed = 3000.0;
    let out = run("notower-cool", &calib_content(53.5), ir, Mode::XyPrecise);
    let mount = pos_of(&out, ";Mounting Toolhead");
    let unmount = pos_of(&out, ";Unmounting Toolhead");
    assert!(
        out.iter().any(|l| l.trim() == "M104 S30"),
        "无塔时总闸开且时长够长也要降温: {out:?}"
    );
    let preheat = pos_of(&out, "M104 S245");
    assert!(
        mount < preheat && preheat < unmount,
        "无塔时也要在涂胶过程中提前回温: {out:?}"
    );
    assert!(
        out.iter().any(|l| l.trim() == "G1 E2.0 F1800"),
        "无塔时续打仍是旧口径补回 2.0: {out:?}"
    );

    // 总闸关：不降温
    let mut ir2 = fixture_ir();
    ir2.prefs.calibration_tower_wipe_enabled = false;
    ir2.wiping.nozzle_cooling = false;
    ir2.toolhead.max_speed = 3000.0;
    let out2 = run("notower-nocool", &calib_content(53.5), ir2, Mode::XyPrecise);
    assert!(
        !out2.iter().any(|l| l.trim() == "M104 S30"),
        "无塔时总闸关着不该降温: {out2:?}"
    );
}
