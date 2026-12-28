//! write 步的三个收尾 Hooks（对照 gcodesvc 的 startup_common.go /
//! begin_stage_retract*.go / bed_glue.go 的调用面）。
//!
//! 偏好默认值与既有口径 preferences/service.go:165-180 逐字一致：
//! `SkipVibrationCalibration=true / BeginStageRetractEnabled=true /
//! BeginStageRetractZLiftMm=20 / BedGlueEnabled=false / GlueBottomEnabled=false`。
//! Phase 1 CLI 无 preferences 通道， hooks 恒按默认值执行。
//!
//! bed_glue.go（607 行生成器）默认关且无任何字节参考 —— 刻意未移植本体，
//! 钩子点保留为 no-op（登记于 HONEST-BOUNDARIES）。

use crate::gcode::postprocess::{is_motion_command, parse_g_code};
use crate::gcode::{
    MARKER_FILAMENT_END, MARKER_PULL_BACK_AMS, command_has_s, format_python_float, format_z,
    has_e_param,
};
use crate::ir::Ir;
use crate::pipeline::origin::OutLines;
use crate::postproc::disk::calibration::calibration_safe_z;

/// `applySkipVibrationCalibration`（startup_common.go:218）：删除 M970*/M974 行。
///
/// TODO（2026-10-18 作者）：这个开关目前只在 **A1 / A1 mini** 上验证过 —— 只有
/// 这两家机器的切片器会往 G-code 里写 M970/M974 震动补偿校准序列。别的机型
/// （P1/X1 系列）用的命令集不一样，还没逐台核对：开关勾了之后该删什么、有没有
/// 对应的检测序列，以后适配一轮（逐机型实测产物，别只按命令名猜）。
pub fn apply_skip_vibration_calibration(lines: Vec<String>, skip: bool) -> Vec<String> {
    apply_skip_vibration_calibration_tracked(OutLines::from_slicer(lines), skip).into_lines()
}

/// 带来源的 [`apply_skip_vibration_calibration`]：只删行，来源随保留行一起留下。
pub(crate) fn apply_skip_vibration_calibration_tracked(mut out: OutLines, skip: bool) -> OutLines {
    if !skip {
        return out;
    }
    out.retain(|line, _| {
        let trimmed = line.trim();
        let code_part = code_before_comment(trimmed);
        if code_part.is_empty() {
            return true;
        }
        match code_part.split_whitespace().next() {
            // 大小写不敏感比较（原实现每行一次 `to_uppercase` 堆分配）
            Some(cmd) => !(starts_with_ascii_ci(cmd, "m970") || cmd.eq_ignore_ascii_case("M974")),
            None => true,
        }
    });
    out
}

/// 删掉收尾段里的「把料退回 AMS」（`; pull back filament to AMS` 起、`M621 S255` 止）。
///
/// 这一段是「切料 → 挤出 → 回抽」，整段要在热态喷嘴下才走得完。校准件为了不让喷嘴
/// 滴料，在这之前已经把目标温度压到 30 °C，留着它机器会卡在加热等待上 —— 所以
/// `suppress == true`（出厂档）时整段不写；关掉这一档就按切片器原样退。
///
/// A1 系列保留这一段时，在它前面补一条 `G1 Y0 F10000`：先沿前沿走，再去 X181
/// 切料位，不从 Y180 斜穿已打印的模型。删段时不留这条空动作。
///
/// 起点与终点任一处认不出来就原样返回：只删掉 `M620 S255` 或 `T255` 会把收尾改坏。
pub fn apply_ams_end_unload(lines: Vec<String>, suppress: bool, machine_type: &str) -> Vec<String> {
    apply_ams_end_unload_tracked(OutLines::from_slicer(lines), suppress, machine_type).into_lines()
}

/// 带来源的 [`apply_ams_end_unload`]：删段连同来源一起删；保留时补的 `G1 Y0` 标生成行。
pub(crate) fn apply_ams_end_unload_tracked(
    mut out: OutLines,
    suppress: bool,
    machine_type: &str,
) -> OutLines {
    let Some(start) = out.lines().iter().position(|l| is_ams_unload_start(l)) else {
        return out;
    };
    let Some(end) = out.lines()[start..]
        .iter()
        .position(|l| command_has_s(l, "M621", "255"))
        .map(|i| start + i)
    else {
        return out;
    };
    if suppress {
        out.delete_range(start..end + 1);
    } else if is_front_edge_retract(machine_type) {
        out.insert_generated(start, "G1 Y0 F10000".to_string());
    }
    out
}

/// 收尾兜底：**先把 Z 抬起来**，最后再把笔送回笔架。
///
/// 两件事分开落，因为锚点不同：
///
/// 1. **抬 Z**：切片器收尾只发 `G1 Z{max_layer_z + 0.4}`（0.4 mm 高的校准件就是 Z0.8），
///    紧接着就横移到左边、再横穿到 X181 切料位。低矮模型挂着笔走这一段会贴板面刮，
///    所以**仅当这个 Z 低于 [`calibration_safe_z`]** 时，才在它后面补一次到安全高度。
///    高模型已经在层顶上方，固定安全高度反而成了下潜，这一句就不写。
/// 2. **收笔**：放到切片器「回安全位」那句之前 —— 那时打印、退料、校准都做完了，
///    Z 已经在高处；A1 系列先沿 Y0 到前沿，再去笔架，原版随后回 X-13 Y180。
///
/// 收笔块复用开头那一块的机型表（[`custom_begin_stage_retract_gcode`]），只去掉
/// **归零**（`G28` / `G29`）、Z 偏置（`M290`）、抬 Z（`G380`）与相对模式切换（`G91`）。
///
/// 两处锚点各自认不出来就各自跳过；都不认就原样返回。
pub fn apply_end_stage_retract(lines: Vec<String>, ir_data: &Ir, enabled: bool) -> Vec<String> {
    apply_end_stage_retract_tracked(OutLines::from_slicer(lines), ir_data, enabled).into_lines()
}

/// 带来源的 [`apply_end_stage_retract`]：收笔块标生成行；低模型补的那句抬 Z 登记
/// `TailRaise`（闸 B 的锚点）。
pub(crate) fn apply_end_stage_retract_tracked(
    mut out: OutLines,
    ir_data: &Ir,
    enabled: bool,
) -> OutLines {
    if !enabled {
        return out;
    }
    let machine = retract_machine_type(ir_data);
    let Some(mut block) = build_end_stage_retract_block(machine) else {
        tracing::warn!(machine, "机型没有收笔位数据，跳过收尾收笔块");
        return out;
    };
    /* A1 的收笔块在 Y0 结束，原版下一句是斜着回 X-13 Y180 —— 会横穿模型。
     * 复用那句的 X，先在 Y0 上走到同一 X，原版就只剩 Y 移动。 */
    if is_front_edge_retract(machine)
        && let Some((_, safe_x)) = end_stage_safe_pos(out.lines())
    {
        let end_marker = block.len() - 1;
        block.insert(end_marker, format!("G1 X{safe_x} F10000"));
    }

    /* ② 先插收笔（靠后），再插抬 Z（靠前）—— 这样抬 Z 的行号不会被收笔顶走。 */
    if let Some(idx) = end_stage_retract_anchor(out.lines()) {
        out.splice_generated(idx, block);
    } else {
        tracing::warn!("收尾找不到插入锚点，跳过收笔块");
    }
    if let Some(idx) = end_stage_lift_anchor(out.lines()) {
        let safe_z = calibration_safe_z(ir_data);
        if pure_z_lift_z(&out.lines()[idx]).is_some_and(|current_z| current_z < safe_z) {
            let lift = format!("G1 Z{} F1200", format_z(safe_z));
            out.insert_tail_raise(idx + 1, lift, safe_z);
        }
    }
    out
}

/// 收笔认机型：G-code 自报的优先（配置写 A1、切出来的是 A1 mini，
/// 收笔位就得用 A1 mini 那套），认不出来才退回预设机型。
pub(crate) fn retract_machine_type(ir_data: &Ir) -> &str {
    let gcode = ir_data.machine.gcode_machine_type.as_str();
    if !gcode.is_empty() && gcode != "UNKNOWN" {
        gcode
    } else {
        ir_data.machine.machine_type.as_str()
    }
}

/// A1 系列收笔位在右端，走前沿 Y0；P1/X1/P2S 那张表是另一套动作，不套这个口径。
fn is_front_edge_retract(machine_type: &str) -> bool {
    matches!(machine_type, "A1" | "A1_MINI")
}

/// 块体：与开头同一张表，剔掉归零、Z 偏置、抬 Z 与相对模式。
fn build_end_stage_retract_block(machine_type: &str) -> Option<Vec<String>> {
    let table = custom_begin_stage_retract_gcode(machine_type)?;
    let body: Vec<String> = table
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| {
            let upper = l.to_ascii_uppercase();
            !["G28", "G29", "M290", "G380", "G91"]
                .iter()
                .any(|p| upper.starts_with(p))
        })
        .collect();
    if body.is_empty() {
        return None;
    }
    let mut block = vec![
        ";===== end stage retract ===================".to_string(),
        "G90".to_string(),
    ];
    if is_front_edge_retract(machine_type) {
        /* 收笔位在右端：先沿前沿 Y0 过去，别在 Y180 上横穿整块床面。 */
        block.push("G1 Y0 F10000".to_string());
    }
    block.extend(body);
    block.push("M400 ; wait for toolhead retract motion to finish".to_string());
    block.push(";===== end stage retract end ===============".to_string());
    Some(block)
}

/// 收尾「回安全位」那一句（`G1 X… Y180 …`）的行号与 X，X 从原版复用，不写死。
fn end_stage_safe_pos(lines: &[String]) -> Option<(usize, f64)> {
    let (idx, line) = lines.iter().enumerate().rfind(|(_, line)| {
        let (code, params) = parse_g_code(line);
        is_motion_command(&code)
            && params.contains_key("X")
            && params.get("Y").is_some_and(|y| (*y - 180.0).abs() < 1.0)
    })?;
    let (_, params) = parse_g_code(line);
    Some((idx, *params.get("X")?))
}

/// 收笔的锚点：切片器「回安全位」那一句（`G1 X… Y180 …`）前面的 `G90` 之前。
///
/// 这样收笔先走完 Y0 → 笔架 → X20 → 沿 Y0 到安全位 X，原版再执行
/// `G90 / G1 X-13 Y180`（只剩 Y 移动，不斜穿模型）。若插在 `M18` 之前（原口径），
/// 这一段会先在 Y180 上横穿整块床面。
/// 认不出安全位时退回**最后一条** `M18`：A1 起始段里也有一条 `M18`，取第一条
/// 会把收笔插到开打之前。
fn end_stage_retract_anchor(lines: &[String]) -> Option<usize> {
    let fallback = || lines.iter().rposition(|l| is_motor_off_line(l));
    let Some((safe_pos, _)) = end_stage_safe_pos(lines) else {
        return fallback();
    };
    lines[..safe_pos]
        .iter()
        .rposition(|line| code_before_comment(line.trim()).eq_ignore_ascii_case("G90"))
        .or_else(fallback)
}

/// 关电机那一行（`M18 X Y Z`）。`M17 S` 是**给电机上电**，别认错。
fn is_motor_off_line(line: &str) -> bool {
    let code = code_before_comment(line.trim());
    code.split_whitespace()
        .next()
        .is_some_and(|t| t.eq_ignore_ascii_case("M18"))
}

/// 抬 Z 的锚点：切片器收尾那**第一处纯 Z 抬升**的行号。
///
/// 从 `MACHINE_END_GCODE_START`（没有就 `; filament end gcode`）往后找：收尾段一开头
/// 就是 `G1 Z{max_layer_z + 0.4}`，紧接着就是横移，插在它后面才能保证任何横移都在
/// 高位上走。只认带 `Z`、不带 `X`/`Y` 的行 —— 带 XY 的那是斜着走。
pub(crate) fn end_stage_lift_anchor(lines: &[String]) -> Option<usize> {
    let start = lines
        .iter()
        .position(|l| l.contains("MACHINE_END_GCODE_START"))
        .or_else(|| {
            lines
                .iter()
                .position(|l| l.contains(MARKER_FILAMENT_END) && !l.contains('='))
        })?;
    lines[start..]
        .iter()
        .position(|l| is_pure_z_lift(l))
        .map(|i| start + i)
}

pub(crate) fn is_pure_z_lift(line: &str) -> bool {
    let code = code_before_comment(line.trim());
    let upper = code.to_ascii_uppercase();
    if !upper.starts_with("G1 ") {
        return false;
    }
    let mut has_z = false;
    for token in upper.split_whitespace().skip(1) {
        if token.starts_with('X') || token.starts_with('Y') {
            return false;
        }
        if token.starts_with('Z') {
            has_z = true;
        }
    }
    has_z
}

/// 收尾锚点那一句的 Z 值；与 [`end_stage_lift_anchor`] 同一口径。
pub(crate) fn pure_z_lift_z(line: &str) -> Option<f64> {
    if !is_pure_z_lift(line) {
        return None;
    }
    crate::gcode::postprocess::parse_g_code(line)
        .1
        .get("Z")
        .copied()
}

/// 退料段的起点：注释头优先，模板里没有注释头时退回第一条 `M620 S255`。
///
/// `=` 是排除文件头那一格 `; machine_end_gcode = …`（它在注释里同样写着这句标记）。
fn is_ams_unload_start(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.contains(MARKER_PULL_BACK_AMS) && !trimmed.contains('=') {
        return true;
    }
    command_has_s(line, "M620", "255")
}

fn code_before_comment(trimmed: &str) -> &str {
    match trimmed.find(';') {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    }
}

/// ASCII 大小写不敏感的前缀判断（`prefix` 必须小写）。
fn starts_with_ascii_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// P1S / X1C / P2S 共用收笔 G-code（`begin_stage_retract_custom.go:8`，从 p1mkp 样本提取）。
/// 收笔位在右后角：`G1 X250 Y216` → `X256` → `Y215` → `Y200` → `X250`。
/// P2S 还没有实物可验，先按 P1/X1 这一份走。
const BEGIN_STAGE_RETRACT_P1X1: &[&str] = &[
    "M290 X40 Y40 Z2.6666666",
    "G90",
    "G28 X Y",
    "G1 F10000",
    "G1 X250 Y216",
    "G1 X256",
    "G1 Y215",
    "G1 F6000",
    "G1 Y200",
    "G1 F12000",
    "G1 X250",
    "G91",
];

/// A1 mini 收笔 G-code：只动 X。`X191` 是右端收笔位（超出 180 行程，
/// 靠固件对收笔位的豁免），`X20` 退回喷嘴待命位。
///
/// X、Y 一起归零 —— 只归 X 时 Y 位置未知，走到收笔位会撞。
const BEGIN_STAGE_RETRACT_A1_MINI: &[&str] =
    &["G28 X Y", "G1 X191 F10000", "G1 X20 F10000", "G1 F5000"];

/// A1 收笔 G-code：同 A1 mini，收笔位在 `X276`（行程 256，`273` 实测差一点碰不到）。
const BEGIN_STAGE_RETRACT_A1: &[&str] = &["G28 X Y", "G1 X276 F10000", "G1 X20 F10000", "G1 F5000"];

fn custom_begin_stage_retract_gcode(machine_type: &str) -> Option<&'static [&'static str]> {
    match machine_type {
        "P1S" | "X1C" | "P2S" => Some(BEGIN_STAGE_RETRACT_P1X1),
        "A1_MINI" => Some(BEGIN_STAGE_RETRACT_A1_MINI),
        "A1" => Some(BEGIN_STAGE_RETRACT_A1),
        _ => None,
    }
}

/// `filterUnmountGcodeLines`（startup_common.go:253，pass1 规则复用）。
fn filter_unmount_gcode_lines(unmount_lines: &[&str], fan_speed: f64) -> Vec<String> {
    let mut result = Vec::with_capacity(unmount_lines.len());
    for ul in unmount_lines {
        let ul = ul.trim();
        if ul.is_empty() || ul.contains(";Wipe") || ul.contains(";Brush") {
            continue;
        }
        if ul.contains("M106 S[AUTO]") {
            result.push(format!("M106 S{}", format_python_float(fan_speed)));
            continue;
        }
        if ul.contains("M106 P1 S[AUTO]") {
            result.push(format!("M106 P1 S{}", format_python_float(fan_speed)));
            continue;
        }
        if has_e_param(ul) {
            continue;
        }
        result.push(ul.to_string());
    }
    result
}

/// 收笔块自己抬 Z 的合法区间（mm，**相对抬升**）。
///
/// 原厂口径（`startup_common.go:366`）：越界**不夹取，而是回落到下限** ——
/// 所以这里只提供区间，判据仍在 [`build_begin_stage_retract_block`] 里写"回落下限"。
/// 客户端那一份量程（`runtime::app_state::BEGIN_STAGE_RETRACT_Z_LIFT_*`）必须与这两个数
/// 一致，由 `runtime::postproc_prefs` 的测试咬住。
pub const BEGIN_STAGE_RETRACT_Z_LIFT_MIN_MM: i64 = 5;
pub const BEGIN_STAGE_RETRACT_Z_LIFT_MAX_MM: i64 = 30;

/// 收笔块本体。
///
/// `lift_mm` 是块首额外再抬的 Z（已回落到量程内）。用带堵转保护的 `G380 S2`
/// 而不是 `G1 Z`：`G1` 是无条件行走，Z 已经在行程顶端时照样往前送，步进电机
/// 会丢步「哒哒哒」；`G380` 碰顶就停。
fn build_begin_stage_retract_block(
    unmount_lines: &[&str],
    fan_speed: f64,
    lift_mm: i64,
) -> Vec<String> {
    if unmount_lines.is_empty() {
        return Vec::new();
    }
    let filtered = filter_unmount_gcode_lines(unmount_lines, fan_speed);
    if filtered.is_empty() {
        return Vec::new();
    }
    let mut block = vec![";===== begin stage retract =================".to_string()];
    block.extend([
        "G91".to_string(),
        format!("G380 S2 Z{lift_mm} F1200"),
        "G90".to_string(),
    ]);
    block.extend(filtered);
    block.push(";===== begin stage retract end =============".to_string());
    block
}

/// 量程回落：越界回落到下限，不夹取（原厂口径）。
fn clamp_lift(lift_mm: i64) -> i64 {
    if (BEGIN_STAGE_RETRACT_Z_LIFT_MIN_MM..=BEGIN_STAGE_RETRACT_Z_LIFT_MAX_MM).contains(&lift_mm) {
        lift_mm
    } else {
        BEGIN_STAGE_RETRACT_Z_LIFT_MIN_MM
    }
}

/// 抬 Z 段落的结束位置（插在这个下标之前 = 紧跟那条 `G90`）。
///
/// 原版起始段里 `G380 S2 Z40` / `G380 S3 Z-15` / `G90` 这一段负责把 Z 抬到床上方
/// 并校准，收尾是一条 `G90`。A1 在 `avoid end stop` 段，P1S 在 `reset machine status` 段。
fn z_lift_end_anchor(lines: &[String]) -> Option<usize> {
    let first = lines.iter().position(|l| l.trim().starts_with("G380"))?;
    lines[first..]
        .iter()
        .position(|l| l.trim() == "G90")
        .map(|offset| first + offset + 1)
}

/// 收笔块插入。
///
/// 插入点紧跟原版抬 Z 段落（`G380 … G90`）—— 那里 Z 已经在床上方、XY 归零动作
/// 由块内自带。找不到这段时退回 `; FEATURE: Custom` 之前。
pub fn apply_begin_stage_retract(
    lines: Vec<String>,
    ir_data: &Ir,
    enabled: bool,
    z_lift_mm: i64,
) -> Vec<String> {
    apply_begin_stage_retract_tracked(OutLines::from_slicer(lines), ir_data, enabled, z_lift_mm)
        .into_lines()
}

/// 带来源的 [`apply_begin_stage_retract`]：插入的收笔块标生成行。
pub(crate) fn apply_begin_stage_retract_tracked(
    mut out: OutLines,
    ir_data: &Ir,
    enabled: bool,
    z_lift_mm: i64,
) -> OutLines {
    if !enabled {
        return out;
    }
    /* 机型优先认 **G-code 自报的那一个**（`GcodeMachineType`）：两份可以不一样
     * （A1 配置切 A1 mini 出来的件），而收笔位是按物理行程定的 —— A1 mini 在
     * X191、A1 在 X276，认错就是撞机。
     *
     * 只有 G-code 里认不出来（空 / `UNKNOWN`）时才退回预设机型。认出来了但这个
     * 机型没有收笔位数据，就跳过并记日志，不拿另一个机型的位置顶替。 */
    let gcode_machine = ir_data.machine.gcode_machine_type.as_str();
    let preset_machine = ir_data.machine.machine_type.as_str();
    let detected = !gcode_machine.is_empty() && gcode_machine != "UNKNOWN";
    let unmount_lines = if detected {
        match custom_begin_stage_retract_gcode(gcode_machine) {
            Some(lines) => lines,
            None => {
                tracing::warn!(
                    machine = gcode_machine,
                    "G-code 机型没有收笔位数据，跳过收笔块"
                );
                return out;
            }
        }
    } else {
        match custom_begin_stage_retract_gcode(preset_machine) {
            Some(lines) => lines,
            None => {
                tracing::warn!(
                    machine = preset_machine,
                    "预设机型没有收笔位数据，跳过收笔块"
                );
                return out;
            }
        }
    };
    let insert_idx = z_lift_end_anchor(out.lines()).unwrap_or_else(|| {
        out.lines()
            .iter()
            .position(|l| l.contains("; FEATURE: Custom"))
            .unwrap_or(0)
    });
    let block = build_begin_stage_retract_block(
        unmount_lines,
        ir_data.wiping.fan_speed,
        clamp_lift(z_lift_mm),
    );
    if block.is_empty() {
        return out;
    }
    out.splice_generated(insert_idx, block);
    out
}

/* `apply_pre_print_bed_glue` 那个**空壳已删**（2026-10-17）：它一直"钩子点保留、
本体未移植"，于是设置页那一档勾了也没有任何效果。真实现现在在
[`super::bed_glue::apply_bed_glue`]，由 `pipeline/mod.rs` 的写步调用。 */

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// 原版起始段里抬 Z 的那一小截（`G380 … G1 Z5 … G90`）。
    fn z_lift_fixture() -> Vec<String> {
        lines(&[
            "; HEADER",
            "G91",
            "G380 S2 Z30 F1200",
            "G1 Z5 F1200",
            "G90",
            "M204 S6000",
        ])
    }

    fn ir_of(preset: &str, gcode: &str) -> Ir {
        let mut ir = Ir::default();
        ir.machine.machine_type = preset.to_string();
        ir.machine.gcode_machine_type = gcode.to_string();
        ir.wiping.fan_speed = 255.0;
        ir
    }

    /// 收尾那一盘的真实形态：切片器只抬到 Z0.8 就横移，切料也在低处。
    fn end_fixture() -> Vec<String> {
        lines(&[
            "; MACHINE_END_GCODE_START",
            "G90",
            "G1 Z0.8 F900 ; lower z a little",
            "G1 X0 Y89.531 F18000 ; move to safe pos",
            "M140 S0",
            "; pull back filament to AMS",
            "M620 S255",
            "G1 X181 F12000",
            "M621 S255",
            "M104 S0",
            "G1 Z180 F600",
            "M400 S1",
            "M18 X Y Z",
        ])
    }

    /// 抬 Z 要在任何横移之前；收笔块要落在关电机之前。
    #[test]
    fn end_stage_retract_lifts_first_and_docks_before_motor_off() {
        let ir = ir_of("A1", "A1");
        let out = apply_end_stage_retract(end_fixture(), &ir, true);

        let z08 = out
            .iter()
            .position(|l| l.contains("G1 Z0.8 F900"))
            .expect("切片器抬 Z 没了");
        let lift = out
            .iter()
            .position(|l| l.starts_with("G1 Z") && l.ends_with("F1200"))
            .expect("没有补抬 Z");
        let travel = out
            .iter()
            .position(|l| l.contains("G1 X0 Y89.531"))
            .expect("横移没了");
        assert!(lift > z08 && lift < travel, "抬 Z 要在横移之前: {out:?}");

        let block_start = out
            .iter()
            .position(|l| l.contains("end stage retract =="))
            .expect("没插收笔块");
        let motor_off = out
            .iter()
            .position(|l| l.trim() == "M18 X Y Z")
            .expect("关电机没了");
        let wipe = out
            .iter()
            .position(|l| l.contains("M621 S255"))
            .expect("退料段没了");
        assert!(block_start > wipe, "收笔要在退料之后: {out:?}");
        assert!(block_start < motor_off, "收笔要在关电机之前: {out:?}");
        assert!(
            out.iter().any(|l| l == "G1 X276 F10000"),
            "要用 A1 的收笔位: {out:?}"
        );
        for banned in ["G28", "M290", "G380", "G91"] {
            assert!(
                !out.iter().any(|l| l.starts_with(banned)),
                "{banned} 不该进块: {out:?}"
            );
        }
    }

    /// 高模型已经在层顶上方：固定校准安全高度会变成下潜，这一句不许补。
    #[test]
    fn end_stage_retract_does_not_lower_a_tall_model() {
        let ir = ir_of("A1_MINI", "A1_MINI");
        let mut content = end_fixture();
        let anchor = content
            .iter()
            .position(|l| l.contains("G1 Z0.8 F900"))
            .expect("低层锚点要在");
        content[anchor] = "G1 Z141.4 F900 ; lower z a little".to_string();
        let out = apply_end_stage_retract(content, &ir, true);

        assert!(
            !out.iter()
                .any(|l| l.starts_with("G1 Z") && l.ends_with("F1200")),
            "高模型不该再补固定安全高度的 Z: {out:?}"
        );
        assert!(
            out.iter().any(|l| l.contains("G1 Z141.4 F900")),
            "切片器自己的抬 Z 必须留着: {out:?}"
        );
    }

    /// 关掉就一个字节都不动。
    #[test]
    fn end_stage_retract_off_leaves_the_tail_alone() {
        let ir = ir_of("A1", "A1");
        let content = end_fixture();
        assert_eq!(
            apply_end_stage_retract(content.clone(), &ir, false),
            content
        );
    }

    /// 认不出关电机那一行 ⇒ 不插收笔（宁可不动，也不往未知位置塞动作）。
    #[test]
    fn end_stage_retract_needs_the_motor_off_line() {
        let ir = ir_of("A1", "A1");
        let content = lines(&[
            "; MACHINE_END_GCODE_START",
            "G1 Z0.8 F900",
            "G1 X0 Y89.531 F18000",
        ]);
        let out = apply_end_stage_retract(content, &ir, true);
        assert!(
            !out.iter().any(|l| l.contains("end stage retract ==")),
            "没有关电机行就不该插收笔: {out:?}"
        );
        /* 抬 Z 仍然有效：它只依赖收尾段开头那处抬升。 */
        assert!(
            out.iter()
                .any(|l| l.starts_with("G1 Z") && l.ends_with("F1200")),
            "抬 Z 仍要补: {out:?}"
        );
    }

    /// 机型表里没有这一台就整块跳过：拿另一个机型的收笔位顶替会撞机。
    #[test]
    fn end_stage_retract_skips_unknown_machine() {
        let ir = ir_of("UNKNOWN_MACHINE", "UNKNOWN_MACHINE");
        let content = end_fixture();
        assert_eq!(apply_end_stage_retract(content.clone(), &ir, true), content);
    }

    /// 起始段里也有一条 `M18`（A1 让用户手动挪工具头）：收笔必须落在**最后**那条之前。
    #[test]
    fn end_stage_retract_uses_the_last_motor_off() {
        let ir = ir_of("A1", "A1");
        let content = lines(&[
            "M18 ; startup: 让用户手动挪工具头",
            "; MACHINE_END_GCODE_START",
            "G1 Z0.8 F900",
            "G1 X0 Y89.531 F18000",
            "M104 S0",
            "M18 X Y Z",
        ]);
        let out = apply_end_stage_retract(content, &ir, true);
        let block = out
            .iter()
            .position(|l| l.contains("end stage retract =="))
            .expect("没插块");
        assert!(block > 2, "不能插到起始段那条 M18 后面: {out:?}");
        let last_motor = out
            .iter()
            .rposition(|l| l.trim().starts_with("M18"))
            .expect("没有 M18");
        assert!(block < last_motor, "收笔要在最后一条 M18 之前: {out:?}");
    }

    /// A1 系列：收笔先沿 Y0 走到前沿，且整块在原版回 X-13 Y180 之前。
    #[test]
    fn end_stage_retract_docks_before_returning_to_safe_pos() {
        let ir = ir_of("A1_MINI", "A1_MINI");
        let content = lines(&[
            "; MACHINE_END_GCODE_START",
            "G1 Z0.8 F900",
            "G1 X0 Y89.531 F18000",
            "M621 S255",
            "M104 S0",
            "G1 Z180 F600",
            "M400 P100",
            "G90",
            "G1 X-13 Y180 F3600",
            "G91",
            "G1 Z-1 F600",
            "G90",
            "M18 X Y Z",
        ]);
        let out = apply_end_stage_retract(content, &ir, true);

        let block = out
            .iter()
            .position(|l| l.contains("end stage retract =="))
            .expect("没插块");
        let y0 = out
            .iter()
            .position(|l| l == "G1 Y0 F10000")
            .expect("A1 mini 必须先走前沿");
        let dock = out
            .iter()
            .position(|l| l == "G1 X191 F10000")
            .expect("没去笔架");
        let front_x = out
            .iter()
            .position(|l| l == "G1 X-13 F10000")
            .unwrap_or_else(|| panic!("要在 Y0 上先走到原版安全位的 X: {out:?}"));
        let safe_pos = out
            .iter()
            .position(|l| l == "G1 X-13 Y180 F3600")
            .expect("原版回安全位那句丢了");
        assert!(y0 < dock, "先 Y0 再去笔架: {out:?}");
        assert!(dock < front_x, "回到前沿后再复用原版 X: {out:?}");
        assert!(front_x < safe_pos, "原版那句只剩 Y 移动: {out:?}");
        assert!(block < safe_pos, "收笔要在原版回安全位之前: {out:?}");
    }

    /// 收笔位认 **G-code 机型**：配置写 A1、切出来的是 A1 mini，就必须用 X191。
    #[test]
    fn retract_prefers_gcode_machine_over_preset() {
        let out = apply_begin_stage_retract(z_lift_fixture(), &ir_of("A1", "A1_MINI"), true, 20);
        assert!(
            out.iter().any(|l| l == "G1 X191 F10000"),
            "应为 A1 mini 的收笔位"
        );
        assert!(
            !out.iter().any(|l| l == "G1 X276 F10000"),
            "不许用 A1 的收笔位"
        );
        // 反向同理
        let out = apply_begin_stage_retract(z_lift_fixture(), &ir_of("A1_MINI", "A1"), true, 20);
        assert!(out.iter().any(|l| l == "G1 X276 F10000"));
        assert!(!out.iter().any(|l| l == "G1 X191 F10000"));
    }

    /// G-code 里认不出机型（空 / UNKNOWN）才退回预设机型。
    #[test]
    fn retract_falls_back_to_preset_machine() {
        for unknown in ["", "UNKNOWN"] {
            let out =
                apply_begin_stage_retract(z_lift_fixture(), &ir_of("A1_MINI", unknown), true, 20);
            assert!(
                out.iter().any(|l| l == "G1 X191 F10000"),
                "gcode={unknown:?} 时应退回预设 A1_MINI"
            );
        }
    }

    /// 认出来了但这个机型没有收笔位数据 ⇒ 跳过，不拿别的机型位置顶替。
    #[test]
    fn retract_detected_machine_without_data_skips() {
        let out = apply_begin_stage_retract(z_lift_fixture(), &ir_of("A1_MINI", "H2D"), true, 20);
        assert!(!out.iter().any(|l| l.contains("begin stage retract")));
        assert_eq!(out, z_lift_fixture());
    }

    /// P2S 还没有实物，先按 P1/X1 那一份走。
    #[test]
    fn retract_p2s_shares_the_p1x1_sequence() {
        let out = apply_begin_stage_retract(z_lift_fixture(), &ir_of("P2S", "P2S"), true, 10);
        assert!(out.iter().any(|l| l == "G1 X256"), "{out:?}");
        assert!(out.iter().any(|l| l == "G28 X Y"));
    }

    #[test]
    fn skip_vibration_removes_m970_m974() {
        let out = apply_skip_vibration_calibration(
            lines(&["M970 S1", "M974 X1", "M104 S220", "G1 X1 ; M970 in comment"]),
            true,
        );
        assert_eq!(out, lines(&["M104 S220", "G1 X1 ; M970 in comment"]));
        // skip=false 原样
        let out = apply_skip_vibration_calibration(lines(&["M970 S1"]), false);
        assert_eq!(out, lines(&["M970 S1"]));
    }

    /// 退料段整段删掉：`T255` 与切料位移动一起走，不留下孤立的卸料指令。
    #[test]
    fn ams_end_unload_removes_the_whole_segment() {
        let content = lines(&[
            "M140 S0",
            "; pull back filament to AMS",
            "M620 S255",
            "G1 X181 F12000",
            "T255",
            "G1 X0 F18000",
            "M621 S255",
            "M104 S0",
        ]);
        assert_eq!(
            apply_ams_end_unload(content, true, "P1S"),
            lines(&["M140 S0", "M104 S0"])
        );
    }

    /// 不屏蔽时一个字节都不动。
    #[test]
    fn ams_end_unload_keeps_everything_when_not_suppressed() {
        let content = lines(&[
            "; pull back filament to AMS",
            "M620 S255",
            "T255",
            "M621 S255",
        ]);
        assert_eq!(apply_ams_end_unload(content.clone(), false, "P1S"), content);
    }

    /// A1 保留退料段时先走前沿，再去 X181 切料位；删段时不留这条空动作。
    #[test]
    fn ams_end_unload_walks_the_front_edge_on_a1() {
        let content = lines(&[
            "M140 S0",
            "; pull back filament to AMS",
            "M620 S255",
            "G1 X181 F12000",
            "M621 S255",
            "M104 S0",
        ]);
        let kept = apply_ams_end_unload(content.clone(), false, "A1_MINI");
        let y0 = kept
            .iter()
            .position(|l| l == "G1 Y0 F10000")
            .expect("A1 mini 去切料位前要先到前沿");
        let unload = kept
            .iter()
            .position(|l| l.contains("pull back filament to AMS"))
            .unwrap();
        assert!(y0 < unload, "Y0 要在退料段之前: {kept:?}");
        assert_eq!(
            apply_ams_end_unload(content, true, "A1_MINI"),
            lines(&["M140 S0", "M104 S0"]),
            "删段时不该留下孤零零的 Y0"
        );
    }

    /// 认不出终点就不删：宁可留着，也不能只删半段把收尾改坏。
    #[test]
    fn ams_end_unload_leaves_the_tail_alone_without_end_marker() {
        let content = lines(&[
            "; pull back filament to AMS",
            "M620 S255",
            "T255",
            "M104 S0",
        ]);
        assert_eq!(apply_ams_end_unload(content.clone(), true, "P1S"), content);
    }

    /// 文件头那一格 `; machine_end_gcode = …` 里也写着同一句标记，不能当起点。
    #[test]
    fn ams_end_unload_ignores_the_header_metadata_line() {
        let content = lines(&[
            "; machine_end_gcode = ;pull back filament to AMS\\nM620 S255\\nM621 S255",
            "M104 S0",
        ]);
        assert_eq!(apply_ams_end_unload(content.clone(), true, "P1S"), content);
    }

    /// 块紧跟原版抬 Z 段（`G380 … G90`）之后，不等到预热与放音。
    #[test]
    fn retract_block_follows_the_z_lift_segment() {
        let content = lines(&[
            "; HEADER",
            "M18",
            ";=====avoid end stop =================",
            "G91",
            "G380 S2 Z40 F1200",
            "G380 S3 Z-15 F1200",
            "G90",
            ";===== reset machine status =================",
            "M204 S6000",
        ]);
        let out = apply_begin_stage_retract(content, &ir_of("A1", "A1"), true, 30);
        let pos = |needle: &str| out.iter().position(|l| l.contains(needle)).unwrap();
        let start = pos("begin stage retract ====");
        assert_eq!(out[start - 1], "G90", "必须紧跟抬 Z 段的收尾：{out:?}");
        assert!(start < pos("M204 S6000"));
    }

    /// 没有 `G380` 段落时退回 `; FEATURE: Custom` 之前。
    #[test]
    fn retract_falls_back_to_before_custom() {
        let content = lines(&["; HEADER", "M73 P0 R35", "; FEATURE: Custom", "G392 S0"]);
        let out = apply_begin_stage_retract(content, &ir_of("A1", "A1"), true, 30);
        let pos = |needle: &str| out.iter().position(|l| l.contains(needle)).unwrap();
        let start = pos("begin stage retract ====");
        assert_eq!(out[start - 1], "M73 P0 R35");
        assert!(start < pos("; FEATURE: Custom"));
    }

    /// A1 系列块：先按设置值抬一截，再 X、Y 一起归零。
    #[test]
    fn retract_lifts_then_homes_both_axes() {
        for machine in ["A1", "A1_MINI"] {
            let out =
                apply_begin_stage_retract(z_lift_fixture(), &ir_of(machine, machine), true, 5);
            let start = out
                .iter()
                .position(|l| l.contains("begin stage retract ===="))
                .unwrap();
            let end = out
                .iter()
                .position(|l| l.contains("begin stage retract end"))
                .unwrap();
            let block = &out[start..end];
            // 相对抬升用带堵转保护的 G380，不用 G1 Z（硬走）/ G28 Z（压床）
            assert!(
                block.iter().any(|l| l == "G380 S2 Z5 F1200"),
                "{machine}: {block:?}"
            );
            assert!(!block.iter().any(|l| l.starts_with("G1 Z")), "{machine}");
            assert!(!block.iter().any(|l| l.starts_with("G28 Z")), "{machine}");
            assert!(block.iter().any(|l| l == "G28 X Y"), "{machine}: {block:?}");
            // 抬升在归零之前
            let lift = block.iter().position(|l| l.starts_with("G380")).unwrap();
            let home = block.iter().position(|l| l == "G28 X Y").unwrap();
            assert!(lift < home, "{machine}");
        }
    }

    /// 开关关着 ⇒ 整块不插入，逐行原样返回。
    #[test]
    fn begin_stage_retract_disabled_inserts_nothing() {
        let content = z_lift_fixture();
        let out =
            apply_begin_stage_retract(content.clone(), &ir_of("A1_MINI", "A1_MINI"), false, 10);
        assert_eq!(out, content);
        assert!(!out.iter().any(|l| l.contains("begin stage retract")));
    }

    /// 起始段结构完全不认识时也照样插块（收笔是必须动作），插在文件头。
    #[test]
    fn retract_inserts_even_on_unknown_startup() {
        let content = lines(&["; HEADER", "G1 X1"]);
        let out = apply_begin_stage_retract(content, &ir_of("A1_MINI", "A1_MINI"), true, 30);
        assert!(out.iter().any(|l| l == "G1 X191 F10000"), "{out:?}");
        assert!(out.iter().any(|l| l == "G28 X Y"));
    }

    #[test]
    fn retract_unknown_machine_skips() {
        let mut ir = Ir::default();
        ir.machine.machine_type = "H2D".to_string();
        let content = lines(&["; FEATURE: Custom"]);
        let out = apply_begin_stage_retract(content, &ir, true, 20);
        assert_eq!(out.len(), 1);
    }
}
