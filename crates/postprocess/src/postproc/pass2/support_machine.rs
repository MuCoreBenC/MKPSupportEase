//! 支撑小阳台 / 离塔擦料线的**行流模态状态机**。
//!
//! 背景：G-code 是模态的（XY/Z、M82/M83、当前 E、回抽状态、当前 feature、以及
//! 「上一特征结束 → 下一特征接近段」的过渡）。旧实现在已写出文本尾部倒扫行、
//! 插一块自洽宏再「回旧位置 → 降 Z → 恢复挤出 → G92 还原」，会残留多余动作。
//!
//! 这里改成单遍扫描 pass2 已完成坐标变换的最终行序列：
//! - [`rewrite_step_tours`] 维护 [`ModalState`]，把接近段缓冲成语义 token；只有在
//!   `; FEATURE: Support` / `Support body` 且当前层有台阶计划时，才把过渡改写成
//!   「回抽一次 → 抬安全 Z → 逐个台阶 → 直接到原支撑接近点 → 原降 Z/恢复挤出」，
//!   不再回旧位置，也不写多余 G92。
//! - [`inject_leave_wipes`] 在同一套模态上，在 `;Leaving Wiping Tower` 之后插入
//!   参数化的单条回擦线（起点在支撑内），相对 E / 绝对 E 分别维护。

#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;

use crate::gcode::{format_e_value, format_float, format_speed, format_z, math_round};

use super::support_wipe::{BalconyStep, WipeSegment, arm_offset, z_key};

/// 写入新动作时使用的速度 / 安全高度口径。
#[derive(Debug, Clone, Copy)]
pub(super) struct Style {
    /// 空走进给（mm/min）。
    pub travel_f: f64,
    /// 小阳台 / 回擦线挤出进给（mm/min）。
    pub print_f: f64,
    /// 安全 Z 相对当前层高的抬升余量（mm）。
    pub safe_z_offset: f64,
}

/// E 坐标模式。Bambu Studio 输出是 M83（相对）；状态机同时维护 M82（绝对）的坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EMode {
    Rel,
    Abs,
}

#[derive(Debug, Clone)]
struct ModalState {
    x: f64,
    y: f64,
    z: f64,
    e_mode: EMode,
    /// 逻辑 E 坐标：M82 下用于生成绝对 E 与必要时 G92 还原；M83 下仅做参考累计。
    e_abs: f64,
    /// 最近一次纯 E 回抽的量与原文/速度，供没有标准接近段的合成输入 fallback。
    last_retract_amt: f64,
    last_retract_raw: Option<String>,
    last_unretract_amt: f64,
    last_unretract_raw: Option<String>,
    retract_f: String,
    /// 纯 E 回抽状态：>0 表示当前处于回抽状态（仅纯 E 运动累计，XY 擦料行走不混入）。
    retract_balance: f64,
}

impl ModalState {
    fn new() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            e_mode: EMode::Rel,
            e_abs: 0.0,
            last_retract_amt: 0.0,
            last_retract_raw: None,
            last_unretract_amt: 0.0,
            last_unretract_raw: None,
            retract_f: "F1800".to_string(),
            retract_balance: 0.0,
        }
    }

    fn observe(&mut self, line: &str) {
        let code = code_of(line);
        if code.is_empty() {
            return;
        }
        let mut words = code.split_whitespace();
        let Some(cmd) = words.next() else {
            return;
        };
        if cmd == "M82" {
            self.e_mode = EMode::Abs;
            return;
        }
        if cmd == "M83" {
            self.e_mode = EMode::Rel;
            return;
        }
        if cmd == "G92" {
            if let Some(e) = axis_value(code, 'E') {
                self.e_abs = e;
            }
            return;
        }
        if !matches!(cmd, "G0" | "G1" | "G2" | "G3") {
            return;
        }
        let x = axis_value(code, 'X');
        let y = axis_value(code, 'Y');
        let z = axis_value(code, 'Z');
        let e = axis_value(code, 'E');
        let has_xy = x.is_some() || y.is_some();
        if let Some(v) = x {
            self.x = v;
        }
        if let Some(v) = y {
            self.y = v;
        }
        if let Some(v) = z {
            self.z = v;
        }
        if let Some(ev) = e {
            let delta = match self.e_mode {
                EMode::Rel => ev,
                EMode::Abs => ev - self.e_abs,
            };
            match self.e_mode {
                EMode::Rel => self.e_abs += ev,
                EMode::Abs => self.e_abs = ev,
            }
            if !has_xy && z.is_none() {
                // 纯 E：管理回抽状态与最近回抽/恢复原文。
                if delta < -1e-9 {
                    let amt = -delta;
                    self.retract_balance += amt;
                    self.last_retract_amt = amt;
                    self.last_retract_raw = Some(code.to_string());
                    if let Some(f) = f_token(code) {
                        self.retract_f = f.to_string();
                    }
                } else if delta > 1e-9 {
                    self.retract_balance = (self.retract_balance - delta).max(0.0);
                    self.last_unretract_amt = delta;
                    self.last_unretract_raw = Some(code.to_string());
                    if let Some(f) = f_token(code) {
                        self.retract_f = f.to_string();
                    }
                }
            } else if has_xy && delta > 1e-9 {
                // 正常挤出把回抽状态清零；XY+负 E 的擦料回抽不当作纯回抽。
                self.retract_balance = 0.0;
            }
        }
    }
}

fn code_of(line: &str) -> &str {
    line.split(';').next().unwrap_or("").trim()
}

fn axis_value(code: &str, axis: char) -> Option<f64> {
    code.split_whitespace().find_map(|tok| {
        tok.strip_prefix(axis)
            .and_then(|rest| rest.parse::<f64>().ok())
    })
}

fn f_token(code: &str) -> Option<&str> {
    code.split_whitespace().find(|tok| tok.starts_with('F'))
}

fn z_height_of(line: &str) -> Option<f64> {
    let t = line.trim();
    for prefix in ["; Z_HEIGHT:", ";Z_HEIGHT:"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return rest.split_whitespace().next()?.parse::<f64>().ok();
        }
    }
    None
}

fn is_support_feature(line: &str) -> bool {
    let rest = line
        .trim()
        .strip_prefix("; FEATURE:")
        .or_else(|| line.trim().strip_prefix(";FEATURE:"));
    rest.is_some_and(|rest| matches!(rest.trim(), "Support" | "Support body"))
}

fn is_any_feature(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("; FEATURE:") || t.starts_with(";FEATURE:")
}

/// 支撑特征前过渡段里的语义行。
#[derive(Debug, Clone)]
enum ApproachToken {
    /// 纯 E 行（回抽/恢复挤出）。
    PureE { raw: String, e_value: f64 },
    /// M204 / G17 等无运动前缀。
    Prefix(String),
    /// 纯 Z 或 G3 Z 抬升/降 Z。
    ZMove { raw: String, z: f64 },
    /// 不带 E 的 XY 空走（可能带 Z）。
    Travel {
        raw: String,
        x: f64,
        y: f64,
        z: Option<f64>,
    },
}

fn classify_approach_line(line: &str) -> Option<ApproachToken> {
    let raw = line.trim();
    if raw.is_empty() || raw.contains(';') {
        return None;
    }
    let code = raw;
    if code.starts_with("M204 ") || code == "G17" {
        return Some(ApproachToken::Prefix(raw.to_string()));
    }
    let mut words = code.split_whitespace();
    let cmd = words.next()?;
    if !matches!(cmd, "G0" | "G1" | "G2" | "G3") {
        return None;
    }
    let x = axis_value(code, 'X');
    let y = axis_value(code, 'Y');
    let z = axis_value(code, 'Z');
    let e = axis_value(code, 'E');
    if x.is_none() && y.is_none() {
        if z.is_some() && e.is_none() {
            // G1 Z / G3 Z（G3 Z... P1 的固件抬升宏也归到这里，仅取目标 Z）。
            return Some(ApproachToken::ZMove {
                raw: raw.to_string(),
                z: z.unwrap_or(0.0),
            });
        }
        if e.is_some() && z.is_none() {
            return Some(ApproachToken::PureE {
                raw: raw.to_string(),
                e_value: e.unwrap_or(0.0),
            });
        }
        return None;
    }
    if e.is_none() && x.is_some() && y.is_some() {
        return Some(ApproachToken::Travel {
            raw: raw.to_string(),
            x: x.unwrap_or(0.0),
            y: y.unwrap_or(0.0),
            z,
        });
    }
    None
}

/// 接近段解析结果：描述「回抽 / 前缀 / 抬升 / 目标点 / 降 Z / 恢复挤出」。
struct Semantics {
    prefix: Vec<String>,
    retract_raw: Option<String>,
    unretract_raw: Option<String>,
    retract_amt: f64,
    unretract_amt: f64,
    lift_z: Option<f64>,
    travel: Option<[f64; 2]>,
    drop_raw: Option<String>,
    original_e_delta: f64,
}

fn parse_semantics(tokens: &[ApproachToken], modal: &ModalState, layer_z: f64) -> Semantics {
    let mut sem = Semantics {
        prefix: Vec::new(),
        retract_raw: None,
        unretract_raw: None,
        retract_amt: 0.0,
        unretract_amt: 0.0,
        lift_z: None,
        travel: None,
        drop_raw: None,
        original_e_delta: 0.0,
    };
    let mut e_abs = modal.e_abs;
    for token in tokens {
        match token {
            ApproachToken::Prefix(line) => sem.prefix.push(line.clone()),
            ApproachToken::ZMove { raw, z } => {
                if *z > layer_z + 1e-6 {
                    sem.lift_z = Some(sem.lift_z.map_or(*z, |old| old.max(*z)));
                } else {
                    sem.drop_raw = Some(raw.clone());
                }
            }
            ApproachToken::Travel { x, y, z, .. } => {
                sem.travel = Some([*x, *y]);
                if let Some(z) = z {
                    if *z > layer_z + 1e-6 {
                        sem.lift_z = Some(sem.lift_z.map_or(*z, |old| old.max(*z)));
                    }
                }
            }
            ApproachToken::PureE { raw, e_value } => {
                let delta = match modal.e_mode {
                    EMode::Rel => *e_value,
                    EMode::Abs => *e_value - e_abs,
                };
                match modal.e_mode {
                    EMode::Rel => e_abs += *e_value,
                    EMode::Abs => e_abs = *e_value,
                }
                sem.original_e_delta += delta;
                if delta < -1e-9 && sem.retract_raw.is_none() {
                    sem.retract_amt = -delta;
                    sem.retract_raw = Some(raw.clone());
                } else if delta > 1e-9 && sem.unretract_raw.is_none() {
                    sem.unretract_amt = delta;
                    sem.unretract_raw = Some(raw.clone());
                }
            }
        }
    }
    sem
}

struct Emitter {
    lines: Vec<String>,
    modal: ModalState,
}

impl Emitter {
    fn new() -> Self {
        Self {
            lines: Vec::new(),
            modal: ModalState::new(),
        }
    }

    fn emit(&mut self, line: impl Into<String>) {
        let line = line.into();
        self.modal.observe(&line);
        self.lines.push(line);
    }
}

fn flush_pending(out: &mut Emitter, pending: &mut Vec<ApproachToken>) {
    for token in pending.drain(..) {
        let raw = match token {
            ApproachToken::PureE { raw, .. } => raw,
            ApproachToken::Prefix(raw) => raw,
            ApproachToken::ZMove { raw, .. } => raw,
            ApproachToken::Travel { raw, .. } => raw,
        };
        out.emit(raw);
    }
}

fn emit_retract(out: &mut Emitter, amt: f64, raw: Option<&str>, speed: &str) {
    if amt <= 1e-9 {
        return;
    }
    match out.modal.e_mode {
        EMode::Rel => {
            let line = raw
                .map(str::to_string)
                .unwrap_or_else(|| format!("G1 E-{} {}", format_e_value(amt), speed));
            out.emit(line);
        }
        EMode::Abs => {
            let new_e = out.modal.e_abs - amt;
            out.emit(format!("G1 E{} {}", format_e_value(new_e), speed));
        }
    }
}

fn emit_unretract(out: &mut Emitter, amt: f64, raw: Option<&str>, speed: &str) {
    if amt <= 1e-9 {
        return;
    }
    match out.modal.e_mode {
        EMode::Rel => {
            let line = raw
                .map(str::to_string)
                .unwrap_or_else(|| format!("G1 E{} {}", format_e_value(amt), speed));
            out.emit(line);
        }
        EMode::Abs => {
            let new_e = out.modal.e_abs + amt;
            out.emit(format!("G1 E{} {}", format_e_value(new_e), speed));
        }
    }
}

fn emit_extrude(out: &mut Emitter, x: f64, y: f64, delta_e: f64, print_speed: &str) {
    let e_val = match out.modal.e_mode {
        EMode::Rel => delta_e,
        EMode::Abs => out.modal.e_abs + delta_e,
    };
    out.emit(format!(
        "G1 X{} Y{} E{} F{}",
        format_float(x),
        format_float(y),
        format_e_value(e_val),
        print_speed
    ));
}

fn step_subpaths(step: &BalconyStep) -> Vec<Vec<[f64; 2]>> {
    let p = step.point;
    let n = step.normal;
    let t = step.tangent;
    let at = |dist: f64, side: f64| -> [f64; 2] {
        [
            p[0] + n[0] * dist + t[0] * side,
            p[1] + n[1] * dist + t[1] * side,
        ]
    };
    let arms = step.line_count.max(1);
    let mut subpaths: Vec<Vec<[f64; 2]>> = Vec::new();
    if arms == 1 {
        subpaths.push(vec![at(-step.inside, 0.0), at(step.reach, 0.0)]);
    } else {
        let left = arm_offset(0, arms);
        let right = arm_offset(arms - 1, arms);
        subpaths.push(vec![
            at(-step.inside, left),
            at(step.reach, left),
            at(step.reach, right),
            at(-step.inside, right),
        ]);
        for j in 1..arms - 1 {
            let off = arm_offset(j, arms);
            subpaths.push(vec![at(-step.inside, off), at(step.reach, off)]);
        }
    }
    subpaths
}

fn emit_step_tour(
    out: &mut Emitter,
    steps: &[BalconyStep],
    safe_z: f64,
    pair_amt: f64,
    retract_raw: Option<&str>,
    unretract_raw: Option<&str>,
    retract_speed: &str,
    style: &Style,
) {
    let travel_s = format_speed(style.travel_f);
    let print_s = format_speed(style.print_f);
    for (idx, step) in steps.iter().enumerate() {
        let subpaths = step_subpaths(step);
        let Some(first) = subpaths.first().and_then(|sp| sp.first()) else {
            continue;
        };
        out.emit(";Support balcony step");
        out.emit(format!(
            ";MKP: balcony step {}/{} z={} arms={} inside={} reach={}",
            idx + 1,
            steps.len(),
            format_z(step.layer_z),
            step.line_count,
            format_float(step.inside),
            format_float(step.reach)
        ));
        out.emit("; FEATURE: Support body");
        out.emit(format!(
            "G1 X{} Y{} F{}",
            format_float(first[0]),
            format_float(first[1]),
            travel_s
        ));
        out.emit(format!("G1 Z{} F{}", format_z(step.layer_z), travel_s));
        emit_unretract(out, pair_amt, unretract_raw, retract_speed);
        for (si, sub) in subpaths.iter().enumerate() {
            if si > 0 {
                let Some(start) = sub.first() else {
                    continue;
                };
                // 内侧臂起点在支撑体内部，同层短空走过去。
                out.emit(format!(
                    "G1 X{} Y{} F{}",
                    format_float(start[0]),
                    format_float(start[1]),
                    travel_s
                ));
            }
            for pair in sub.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                let e = math_round(step.flow_per_mm * len, 5);
                emit_extrude(out, b[0], b[1], e, &print_s);
            }
        }
        emit_retract(out, pair_amt, retract_raw, retract_speed);
        out.emit(format!("G1 Z{} F{}", format_z(safe_z), travel_s));
    }
}

fn rewrite_tour_transition(
    out: &mut Emitter,
    pending: &mut Vec<ApproachToken>,
    steps: &[BalconyStep],
    layer_z: f64,
    style: &Style,
) {
    let original_xy = [out.modal.x, out.modal.y];
    let start_e_abs = out.modal.e_abs;
    let e_mode = out.modal.e_mode;
    let sem = parse_semantics(pending, &out.modal, layer_z);
    let target = sem.travel.unwrap_or(original_xy);
    let pair_amt = if sem.retract_amt > 0.0 {
        sem.retract_amt
    } else if sem.unretract_amt > 0.0 {
        sem.unretract_amt
    } else {
        crate::postproc::tower::TOWER_FINAL_RETRACT
    };
    // 只有原文档位与本次来回量一致时才沿用原行，避免两边 E 不配平。
    let retract_raw = sem
        .retract_raw
        .as_deref()
        .filter(|_| (sem.retract_amt - pair_amt).abs() < 1e-6);
    let unretract_raw = sem
        .unretract_raw
        .as_deref()
        .filter(|_| (sem.unretract_amt - pair_amt).abs() < 1e-6);
    let retract_speed = retract_raw
        .and_then(|r| f_token(code_of(r)))
        .unwrap_or("F1800");
    let safe_z = (layer_z + style.safe_z_offset).max(sem.lift_z.unwrap_or(layer_z));
    let travel_s = format_speed(style.travel_f);

    // 1) 只回抽一次（沿用原接近段回抽量/原文），再写 M204/G17 前缀并抬到安全 Z。
    emit_retract(out, pair_amt, retract_raw, retract_speed);
    for line in &sem.prefix {
        out.emit(line.clone());
    }
    out.emit(format!("G1 Z{} F{}", format_z(safe_z), travel_s));

    // 2) 依次访问本层所有台阶目标。
    emit_step_tour(
        out,
        steps,
        safe_z,
        pair_amt,
        retract_raw,
        unretract_raw,
        retract_speed,
        style,
    );

    // 3) 直接去原 Support 接近段的落点，不再回上一特征位置。
    out.emit(format!(
        "G1 X{} Y{} F{}",
        format_float(target[0]),
        format_float(target[1]),
        travel_s
    ));
    if let Some(drop_raw) = sem.drop_raw {
        out.emit(drop_raw);
    } else {
        out.emit(format!("G1 Z{} F{}", format_z(layer_z), travel_s));
    }
    emit_unretract(out, pair_amt, unretract_raw, retract_speed);
    if e_mode == EMode::Abs {
        // 绝对 E：把逻辑 E 坐标还原成原接近段结束时应有的值，保护后续原行。
        let expected = start_e_abs + sem.original_e_delta;
        out.emit(format!("G92 E{}", format_e_value(expected)));
    }
    pending.clear();
}

fn rewrite_step_tours(
    lines: Vec<String>,
    mut steps: HashMap<i64, Vec<BalconyStep>>,
    style: &Style,
) -> Vec<String> {
    let mut out = Emitter::new();
    let mut pending: Vec<ApproachToken> = Vec::new();
    let mut current_layer_z: Option<f64> = None;

    for line in lines {
        if let Some(z) = z_height_of(&line) {
            flush_pending(&mut out, &mut pending);
            out.emit(line);
            current_layer_z = Some(z);
            continue;
        }
        if is_support_feature(&line) {
            let take_steps = current_layer_z
                .and_then(|z| steps.remove(&z_key(z)))
                .filter(|s| !s.is_empty());
            if let (Some(z), Some(steps_here)) = (current_layer_z, take_steps) {
                rewrite_tour_transition(&mut out, &mut pending, &steps_here, z, style);
            } else {
                flush_pending(&mut out, &mut pending);
            }
            out.emit(line);
            continue;
        }
        if is_any_feature(&line) {
            flush_pending(&mut out, &mut pending);
            out.emit(line);
            continue;
        }
        if let Some(token) = classify_approach_line(&line) {
            pending.push(token);
            continue;
        }
        flush_pending(&mut out, &mut pending);
        out.emit(line);
    }
    flush_pending(&mut out, &mut pending);
    out.lines
}

fn emit_wipe(out: &mut Emitter, seg: &WipeSegment, style: &Style) {
    let layer_z = seg.layer_z;
    let safe_z = (layer_z + style.safe_z_offset).max(out.modal.z);
    let e_mode = out.modal.e_mode;
    let saved_e = out.modal.e_abs;
    let travel_s = format_speed(style.travel_f);
    let print_s = format_speed(style.print_f);
    // 用当前纯 E 回抽余额作为往返配平量：余额>0 表示喷嘴已回抽，直接去起点；
    // 否则先回抽一次再移动，打印前恢复同一数额，打完再回抽同一数额（净 E=0）。
    let pair_amt = if out.modal.retract_balance > 1e-9 {
        out.modal.retract_balance
    } else if out.modal.last_retract_amt > 1e-9 {
        out.modal.last_retract_amt
    } else {
        crate::postproc::tower::TOWER_FINAL_RETRACT
    };
    let retract_speed = out.modal.retract_f.clone();
    let retract_raw = out
        .modal
        .last_retract_raw
        .clone()
        .filter(|_| (out.modal.last_retract_amt - pair_amt).abs() < 1e-6);
    let unretract_raw = out
        .modal
        .last_unretract_raw
        .clone()
        .filter(|_| (out.modal.last_unretract_amt - pair_amt).abs() < 1e-6);
    if out.modal.retract_balance <= 1e-9 {
        emit_retract(out, pair_amt, retract_raw.as_deref(), &retract_speed);
    }

    out.emit(";Support purge landing");
    out.emit("; FEATURE: Support body");
    out.emit(format!(
        ";MKP: leave wipe purge_e={} start=({},{}) end=({},{})",
        format_float(seg.purge_e),
        format_float(seg.start[0]),
        format_float(seg.start[1]),
        format_float(seg.end[0]),
        format_float(seg.end[1])
    ));
    out.emit(format!(
        "G1 X{} Y{} Z{} F{}",
        format_float(seg.start[0]),
        format_float(seg.start[1]),
        format_z(safe_z),
        travel_s
    ));
    out.emit(format!("G1 Z{} F{}", format_z(layer_z), travel_s));
    emit_unretract(out, pair_amt, unretract_raw.as_deref(), &retract_speed);
    // 起点在支撑内、终点在墙外，规划器已把 inside+length 折成 purge_e。
    emit_extrude(out, seg.end[0], seg.end[1], seg.purge_e, &print_s);
    emit_retract(out, pair_amt, retract_raw.as_deref(), &retract_speed);
    out.emit(format!(
        "G1 X{} Y{} F{}",
        format_float(seg.start[0]),
        format_float(seg.start[1]),
        travel_s
    ));
    out.emit(format!("G1 Z{} F{}", format_z(safe_z), travel_s));
    if e_mode == EMode::Abs {
        out.emit(format!("G92 E{}", format_e_value(saved_e)));
    }
}

fn inject_leave_wipes(
    lines: Vec<String>,
    mut wipes: HashMap<i64, WipeSegment>,
    style: &Style,
) -> Vec<String> {
    let mut out = Emitter::new();
    let mut current_layer_z: Option<f64> = None;
    for line in lines {
        let trimmed = line.trim().to_string();
        if let Some(z) = z_height_of(&trimmed) {
            current_layer_z = Some(z);
        }
        let leaving = trimmed.contains(";Leaving Wiping Tower");
        out.emit(line);
        if leaving
            && let Some(z) = current_layer_z
            && let Some(seg) = wipes.remove(&z_key(z))
        {
            emit_wipe(&mut out, &seg, style);
        }
    }
    out.lines
}

/// 对 pass2 最终行序列做一遍模态状态机重写：先插入/重写台阶过渡，再插入离塔单线。
pub(super) fn rewrite(
    lines: Vec<String>,
    steps: HashMap<i64, Vec<BalconyStep>>,
    wipes: HashMap<i64, WipeSegment>,
    style: &Style,
) -> Vec<String> {
    let lines = rewrite_step_tours(lines, steps, style);
    inject_leave_wipes(lines, wipes, style)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> Style {
        Style {
            travel_f: 42000.0,
            print_f: 4800.0,
            safe_z_offset: 0.7,
        }
    }

    fn step(point: [f64; 2], layer_z: f64) -> BalconyStep {
        BalconyStep {
            layer_z,
            point,
            normal: [1.0, 0.0],
            tangent: [0.0, 1.0],
            line_count: 1,
            reach: 0.55,
            inside: 0.3,
            flow_per_mm: 0.03,
        }
    }

    fn support_approach(feature: &str) -> Vec<String> {
        vec![
            "; Z_HEIGHT: 0.4".to_string(),
            "G1 Z0.4".to_string(),
            "G1 X100 Y100 E1.0 F1200".to_string(),
            "G1 E-.4 F1800".to_string(),
            "M204 S10000".to_string(),
            "G17".to_string(),
            "G3 Z0.8 I.1 J.1 P1 F42000".to_string(),
            "G1 X120 Y120 Z0.8".to_string(),
            "G1 Z0.4".to_string(),
            "G1 E.4 F1800".to_string(),
            feature.to_string(),
            "G1 F9000".to_string(),
            "G1 X120.1 Y120.1 E.02 F1200".to_string(),
        ]
    }

    #[test]
    fn rewrites_support_approach_without_return_or_g92() {
        let mut input = vec!["M83".to_string()];
        input.extend(support_approach("; FEATURE: Support"));
        let mut steps = HashMap::new();
        steps.insert(z_key(0.4), vec![step([110.0, 110.0], 0.4)]);
        let out = rewrite(input, steps, HashMap::new(), &style());
        let joined = out.join("\n");
        assert!(out.iter().any(|l| l == ";Support balcony step"));
        assert!(
            out.iter().any(|l| l.starts_with(";MKP: balcony step 1/1")),
            "应有清晰阶段注释：{joined}"
        );
        assert!(
            !out.iter().any(|l| l == "G1 X100.0 Y100.0 F42000.0"),
            "不应空跑回上一特征终点：{joined}"
        );
        assert!(
            !out.iter().any(|l| l.starts_with("G92 E")),
            "相对 E 不应写多余 G92：{joined}"
        );
        let step_at = out
            .iter()
            .position(|l| l == ";Support balcony step")
            .unwrap();
        let feature_at = out.iter().position(|l| l == "; FEATURE: Support").unwrap();
        assert!(step_at < feature_at);
        assert_eq!(out[step_at - 4], "G1 E-.4 F1800");
        assert_eq!(out[step_at - 3], "M204 S10000");
        assert_eq!(out[step_at - 2], "G17");
        assert_eq!(out[step_at - 1], "G1 Z1.1 F42000.0");
        let arrival_at = out
            .iter()
            .position(|l| l == "G1 X120.0 Y120.0 F42000.0")
            .expect("最后应直接到原支撑接近点");
        assert!(arrival_at > step_at);
        assert_eq!(out[arrival_at + 1], "G1 Z0.4");
        assert_eq!(out[arrival_at + 2], "G1 E.4 F1800");
        assert_eq!(out[arrival_at + 3], "; FEATURE: Support");
        assert!(out.iter().any(|l| l == "G1 X109.7 Y110.0 F42000.0"));
        assert!(out.iter().any(|l| l.starts_with("G1 X110.55 Y110.0 E")));
    }

    #[test]
    fn non_support_feature_buffer_is_flushed_verbatim() {
        let mut input = vec!["M83".to_string()];
        input.extend(support_approach("; FEATURE: Inner wall"));
        let mut steps = HashMap::new();
        steps.insert(z_key(0.4), vec![step([110.0, 110.0], 0.4)]);
        let out = rewrite(input.clone(), steps, HashMap::new(), &style());
        assert_eq!(out, input);
    }

    #[test]
    fn fallback_without_approach_still_prints_before_support() {
        let input = vec![
            "M83".to_string(),
            "; Z_HEIGHT: 0.4".to_string(),
            "G1 Z0.4".to_string(),
            "G1 X100 Y100 E1.0 F1200".to_string(),
            "; FEATURE: Support".to_string(),
            "G1 X101 Y101 E.02 F1200".to_string(),
        ];
        let mut steps = HashMap::new();
        steps.insert(z_key(0.4), vec![step([110.0, 110.0], 0.4)]);
        let out = rewrite(input, steps, HashMap::new(), &style());
        let step_at = out
            .iter()
            .position(|l| l == ";Support balcony step")
            .unwrap();
        let feature_at = out.iter().position(|l| l == "; FEATURE: Support").unwrap();
        assert!(step_at < feature_at);
        assert!(out.iter().any(|l| l == "G1 X100.0 Y100.0 F42000.0"));
        assert!(!out.iter().any(|l| l.starts_with("G92 E")));
    }

    #[test]
    fn multiple_steps_same_layer_share_one_tour() {
        let mut input = vec!["M83".to_string()];
        input.extend(support_approach("; FEATURE: Support body"));
        let mut steps = HashMap::new();
        steps.insert(
            z_key(0.4),
            vec![step([110.0, 110.0], 0.4), step([112.0, 112.0], 0.4)],
        );
        let out = rewrite(input, steps, HashMap::new(), &style());
        assert_eq!(
            out.iter().filter(|l| *l == ";Support balcony step").count(),
            2
        );
        assert_eq!(
            out.iter()
                .filter(|l| *l == "G1 X120.0 Y120.0 F42000.0")
                .count(),
            1,
            "同层多个台阶共用一个到达点"
        );
        assert!(out.iter().any(|l| l.starts_with(";MKP: balcony step 2/2")));
    }

    #[test]
    fn absolute_e_restores_logical_coordinate() {
        let input = vec![
            "M82".to_string(),
            "; Z_HEIGHT: 0.4".to_string(),
            "G1 Z0.4".to_string(),
            "G1 X100 Y100 E5.0 F1200".to_string(),
            "G1 E4.6 F1800".to_string(),
            "M204 S10000".to_string(),
            "G17".to_string(),
            "G3 Z0.8 I.1 J.1 P1 F42000".to_string(),
            "G1 X120 Y120 Z0.8".to_string(),
            "G1 Z0.4".to_string(),
            "G1 E5.0 F1800".to_string(),
            "; FEATURE: Support".to_string(),
        ];
        let mut steps = HashMap::new();
        steps.insert(z_key(0.4), vec![step([110.0, 110.0], 0.4)]);
        let out = rewrite(input, steps, HashMap::new(), &style());
        assert!(
            out.iter().any(|l| l.starts_with("G92 E")),
            "绝对 E 必须还原逻辑坐标：{}",
            out.join("\n")
        );
        assert!(!out.iter().any(|l| l == "G92 E0"));
    }

    #[test]
    fn leave_wipe_uses_inward_start_and_no_g92_in_relative_mode() {
        let input = vec![
            "M83".to_string(),
            "; Z_HEIGHT: 0.8".to_string(),
            "G1 Z0.8".to_string(),
            "G1 X100 Y100 E1.0 F1200".to_string(),
            "G1 E-.02 F1800".to_string(),
            "G1 X44.547 Y44.547 Z1.5 ;Leaving Wiping Tower ;MKP_STAGE: LeaveTower".to_string(),
            "; LAYER_HEIGHT: 0.2".to_string(),
        ];
        let mut wipes = HashMap::new();
        wipes.insert(
            z_key(0.8),
            WipeSegment {
                start: [90.3, 92.4],
                end: [88.0, 92.4],
                layer_z: 0.8,
                purge_e: 0.0338,
            },
        );
        let style = Style {
            travel_f: 9000.0,
            print_f: 12000.0,
            safe_z_offset: 0.7,
        };
        let out = rewrite(input, HashMap::new(), wipes, &style);
        let join = out.join("\n");
        let at = out
            .iter()
            .position(|l| l == ";Support purge landing")
            .expect("应插入离塔擦料线");
        assert_eq!(out[at + 1], "; FEATURE: Support body");
        assert!(out[at + 2].starts_with(";MKP: leave wipe"));
        assert_eq!(out[at + 3], "G1 X90.3 Y92.4 Z1.5 F9000.0");
        assert_eq!(out[at + 4], "G1 Z0.8 F9000.0");
        assert_eq!(out[at + 5], "G1 E.02 F1800");
        assert_eq!(out[at + 6], "G1 X88.0 Y92.4 E.0338 F12000.0");
        assert_eq!(out[at + 7], "G1 E-.02 F1800");
        assert_eq!(out[at + 8], "G1 X90.3 Y92.4 F9000.0");
        assert_eq!(out[at + 9], "G1 Z1.5 F9000.0");
        assert!(
            !out.iter().any(|l| l.starts_with("G92 E")),
            "相对 E 不应写 G92：{join}"
        );
    }
}
