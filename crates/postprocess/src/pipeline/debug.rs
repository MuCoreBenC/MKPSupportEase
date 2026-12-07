//! 调试模式：只产出「文件头 → 抬 Z 段 → 落笔/收笔动作 → 文件尾」的骨架 G-code。
//!
//! 不预热、不清嘴、不打印模型、不做 Z 归零 —— 目的是把笔装上/收回去，
//! 让人在真机上试位置。回抽与真挤出一律不写；**动作之前补一条 E0.001 的虚拟挤出**
//! （[`crate::gcode::virtual_extrude`]，不论动作来自内置块还是高级模式）——
//! BBS 判「这一盘能不能发打印」靠产物里的挤出点合成路径包围盒，一条挤出都没有会被判成
//! 路径在床外，切片完成那一屏全灰。
//!
//! # 为什么不能删太狠
//!
//! Bambu Studio 打开文件时会校验这几个块。缺了任何一处，文件会被判成不完整、
//! 拒绝显示（作者原话：「如果你去掉了一些东西，它可能就不显示」）：
//!
//! - `; HEADER_BLOCK_START` / `; HEADER_BLOCK_END`（头部注释与参数快照）
//! - `; CONFIG_BLOCK_START` / `; CONFIG_BLOCK_END`
//! - `; EXECUTABLE_BLOCK_START` / `; EXECUTABLE_BLOCK_END`
//! - `M73`（进度）、`M201`–`M205`（运动上限）、`M106`（风扇）
//!
//! 所以头部**整段保留到原版抬 Z 段收尾**，只从中挑走温度指令；尾部同样整段保留。
//! 中间那一大坨（预热、AMS 换料、模型层）才是被丢掉的。

use crate::diag::PostprocError;
use crate::ir::types::{DebugIr, Ir};

/// 加热相关指令：调试不加热，全部剔掉。
///
/// 剔掉之后 BBS 里温度显示为 0，这是预期的 —— 比留着温度让它真去加热安全。
const TEMPERATURE: &[&str] = &["M104", "M140", "M109", "M190"];

fn is_temperature(line: &str) -> bool {
    let t = line.trim_start();
    TEMPERATURE.iter().any(|c| t.starts_with(c))
}

/// 数字按 G-code 习惯输出：整数不带 `.0`。
fn num(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// 原版抬 Z 段（`G380 … G90`）收尾的下一位。找不到就 `None`。
fn z_lift_end(lines: &[String]) -> Option<usize> {
    let first = lines.iter().position(|l| l.trim().starts_with("G380"))?;
    lines[first..]
        .iter()
        .position(|l| l.trim() == "G90")
        .map(|offset| first + offset + 1)
}

/// 文件尾的起点：`; EXECUTABLE_BLOCK_END` 那一行（含）。
fn tail_start(lines: &[String]) -> Option<usize> {
    lines
        .iter()
        .position(|l| l.contains("; EXECUTABLE_BLOCK_END"))
}

/// 一次动作块里的一个位置。
#[derive(Clone, Copy)]
struct At {
    x: f64,
    y: f64,
}

/// 两个位置算不算同一个：不动 Y 时只看 X（Y 压根没写进产物）。
fn same(d: &DebugIr, a: At, b: At) -> bool {
    a.x == b.x && (!d.move_y || a.y == b.y)
}

/// 走到 `p`；已经在那个位置就**不重复写**一条。
///
/// 去重是必须的：两个等待位都跟随驻点位时，每段开头/收尾的移动会与上一条重合，
/// 不去重的话默认那一趟会从 5 条涨到 9 条。
fn push_move(out: &mut Vec<String>, d: &DebugIr, at: &mut Option<At>, p: At, f: &str) {
    if at.is_some_and(|a| same(d, a, p)) {
        return;
    }
    /*
     * 动不动 Y 是**用户勾的那一格**（2026-11-11 作者）：
     *   勾了 → **每一条移动**都带 Y（`G1 X267 Y0 F…`），包括 Y 恰好是 0 的时候；
     *   没勾 → 一条都不带（`G1 X267 F…`）。
     *
     * ★ 不能拿「Y 坐标是不是 0」当判据：作者要的正是「显式把 Y 移到 0」，
     *   0 是一个合法的目标位置，不是「没填」。
     */
    out.push(if d.move_y {
        format!("G1 X{} Y{} F{}", num(p.x), num(p.y), f)
    } else {
        format!("G1 X{} F{}", num(p.x), f)
    });
    *at = Some(p);
}

/// 到位后的等待：`G4 S<n>`（没开或 0 秒不写）。
fn dwell_line(d: &DebugIr) -> Option<String> {
    let sec = d.dwell_sec?;
    (sec > 0.0).then(|| format!("G4 S{}", num(sec)))
}

/// 驻点离可打印区边缘至少留这么多（mm）。
///
/// 虚拟挤出落在驻点外 0.1 mm：驻点贴着边缘时那一小段就落到床外，
/// 整盘又会被切片器判「路径在床外」。留 10 mm 一并躲开边缘与夹爪。
pub const ANCHOR_MARGIN_MM: f64 = 10.0;

/// 驻点 X 必须落在可打印区两端各留 [`ANCHOR_MARGIN_MM`] 的范围内。
///
/// 床框读这一份 G-code 头里的 `; printable_area`（切片器说这一趟床多大）；
/// 读不到退回机型行程。两者都没有才轮到别的层报错 —— 这里不猜。
pub fn check_anchor(content: &[String], ir: &Ir, d: &DebugIr) -> Result<(), PostprocError> {
    let (lo, hi) = match crate::postproc::disk::collision::printable_area_of(content) {
        Some(b) => (b.x_min, b.x_max),
        None => (ir.machine.min_x, ir.machine.max_x),
    };
    let (min, max) = (lo + ANCHOR_MARGIN_MM, hi - ANCHOR_MARGIN_MM);
    if d.wait_x >= min && d.wait_x <= max {
        return Ok(());
    }
    Err(PostprocError::DebugAnchor {
        x: d.wait_x,
        min,
        max,
    })
}

/// 动作前的固定骨架：归零、到驻点、一条撑住 BBS 包围盒的虚拟挤出。
///
/// **与动作从哪来无关**：内置动作块与高级模式的自定义 G-code 都先过它。
/// BBS 建路径包围盒只认非 `erCustom` 的挤出（见 [`crate::gcode::virtual_extrude`]）——
/// 少这一段，产物一条挤出都没有，整盘被判「路径在床外」。
///
/// 位置固定在驻点旁边 0.1 mm：那是用户自己填的合法位，不另挑坐标。
/// `; CHANGE_LAYER` + `; LAYER_HEIGHT` 是 BBS 的保留标记（`GCodeProcessor::ReservedTags`）：
/// 有了它们，这条挤出才算「某一层上的一条路径」，文件也能被拖进切片器打开。
fn skeleton_block(d: &DebugIr) -> Vec<String> {
    /* 到等待位 / 回驻点那一档：开了单独的驻点速度才换，否则与落笔同速 */
    let travel = if d.use_travel_speed {
        num(d.travel_speed)
    } else {
        num(d.speed)
    };
    let wait = At {
        x: d.wait_x,
        y: d.wait_y,
    };
    let at_wait = if d.move_y {
        format!("G0 X{} Y{} F{}", num(wait.x), num(wait.y), travel)
    } else {
        format!("G0 X{} F{}", num(wait.x), travel)
    };

    let mut out = vec![";===== debug actions ==================".to_string()];
    /*
     * 归零 X 和 Y **总是都做**，哪怕动作行里不写 Y。
     *
     * 理由：`G28` 是定基准，不是"移动"。不归 Y 的话，Y 的物理位置是切片前的残留
     * —— 那才是真正不可控的。归完 Y，不写 Y 的移动就停在 Y=0，位置是确定的。
     *
     * Z 不归：由原版 `G380` 段抬到床上方，这里碰了会撞。
     */
    out.push("G28 X".to_string());
    out.push("G28 Y".to_string());
    out.push(at_wait.clone());
    /* `; FEATURE:` 一定要是**非 Custom** 的角色：切片器把 `erCustom` 的挤出从
     * 路径包围盒里整个排除（`LegacyRenderer` / `BuildVolume::all_paths_inside` 的
     * `role != erCustom`），于是包围盒是空的、这一盘按"路径在床外"被禁掉。
     * 调试产物开头那段 `; FEATURE: Custom` 会让它后面所有移动都继承 erCustom，
     * 所以这一行必须写在探针之前。 */
    out.push("; FEATURE: Outer wall".to_string());
    out.push("; CHANGE_LAYER".to_string());
    out.push("; LAYER_HEIGHT: 0.2".to_string());
    let probe_xy = if d.move_y {
        format!("X{} Y{}", num(wait.x + 0.1), num(wait.y))
    } else {
        format!("X{}", num(wait.x + 0.1))
    };
    out.push(crate::gcode::virtual_extrude::line(&probe_xy, &travel));
    out.push("; FEATURE: Custom".to_string());
    out.push(at_wait);
    out
}

/// 动作块：驻点位 →（落笔等待位 → 落笔位 → 落笔等待位 → 驻点位）
/// →（收笔等待位 → 收笔位 → 收笔等待位 → 驻点位）。
///
/// 落笔、收笔各是一趟**从驻点出发、回驻点收**的往返，中间不从一个等待位直接
/// 跨到另一个：两个等待位 X 相同时那一步会被 [`push_move`] 的去重吃掉，
/// 产物里就成了 `261 → 274`，看着像漏了收笔等待位。
///
/// 等待位没填就跟随驻点位，往返的出点与落点重合，去重把多余的两条吃掉，
/// 于是默认那一趟仍是「驻点 → 落笔 → 驻点 → 收笔 → 驻点」这五条。
fn action_block(d: &DebugIr) -> Vec<String> {
    let speed = num(d.speed);
    /* 到等待位 / 回驻点那一档：开了单独的驻点速度才换，否则与落笔同速 */
    let travel = if d.use_travel_speed {
        num(d.travel_speed)
    } else {
        speed.clone()
    };

    let wait = At {
        x: d.wait_x,
        y: d.wait_y,
    };
    /* 两个等待位各自跟随驻点位；落笔 / 收笔位的 Y 再跟随各自那一档等待位 */
    let mount_wait = At {
        x: d.mount_wait_x.unwrap_or(wait.x),
        y: d.mount_wait_y.unwrap_or(wait.y),
    };
    let unmount_wait = At {
        x: d.unmount_wait_x.unwrap_or(wait.x),
        y: d.unmount_wait_y.unwrap_or(wait.y),
    };
    let mount = At {
        x: d.mount_x,
        y: d.mount_y.unwrap_or(mount_wait.y),
    };
    let unmount = At {
        x: d.unmount_x,
        y: d.unmount_y.unwrap_or(unmount_wait.y),
    };

    let mut out: Vec<String> = Vec::new();
    let mut at: Option<At> = None;
    push_move(&mut out, d, &mut at, wait, &travel);
    /* 落笔、收笔各自的「去 → 回」整段按 `repeat` 跑几遍；每段回驻点收口 */
    for _ in 0..d.repeat.max(1) {
        if d.test_mount {
            push_move(&mut out, d, &mut at, mount_wait, &travel);
            push_move(&mut out, d, &mut at, mount, &speed);
            out.extend(dwell_line(d));
            push_move(&mut out, d, &mut at, mount_wait, &travel);
            push_move(&mut out, d, &mut at, wait, &travel);
        }
        if d.test_unmount {
            push_move(&mut out, d, &mut at, unmount_wait, &travel);
            push_move(&mut out, d, &mut at, unmount, &speed);
            out.extend(dwell_line(d));
            push_move(&mut out, d, &mut at, unmount_wait, &travel);
            push_move(&mut out, d, &mut at, wait, &travel);
        }
    }
    /* 收口：回到驻点位（上一段已经停在这里就不重复写） */
    push_move(&mut out, d, &mut at, wait, &travel);

    out.push(";===== debug actions end ==============".to_string());
    out
}

/// 这一段动作哪儿来：高级模式下用户写的那段，否则由字段生成。
///
/// 只返回**动作本身** —— 归零、到驻点、那条虚拟挤出在 [`skeleton_block`] 里，
/// 两条来源都先过它。全空行 / 只有空白 ⇒ 回落到生成那一条，不会产出一段空的动作块。
fn actions_of(d: &DebugIr) -> Vec<String> {
    if let Some(txt) = &d.custom_gcode {
        let lines: Vec<String> = txt
            .lines()
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if !lines.is_empty() {
            return lines;
        }
    }
    action_block(d)
}

/// 拼出调试产物。`lines` 是切片器给的原始 G-code。
pub fn build_debug_gcode(lines: &[String], d: &DebugIr) -> Vec<String> {
    let head_end = z_lift_end(lines).unwrap_or_else(|| {
        /* 认不出抬 Z 段（机型/切片器不同）：退到 EXECUTABLE_BLOCK_START 的后一行，
         * 再不行就只留注释头 —— 仍然不能把模型层带出来。 */
        lines
            .iter()
            .position(|l| l.contains("; EXECUTABLE_BLOCK_START"))
            .map(|i| i + 1)
            .unwrap_or(0)
    });
    let tail = tail_start(lines).unwrap_or(lines.len());

    let mut out: Vec<String> = Vec::with_capacity(head_end + 32);
    for line in &lines[..head_end] {
        if is_temperature(line) {
            continue;
        }
        out.push(line.clone());
    }
    /* 骨架无条件写：动作来自内置块还是高级模式，归零与那条虚拟挤出都要有。 */
    out.extend(skeleton_block(d));
    out.extend(actions_of(d));
    /* 进度推到 100：BBS 的进度条与缩略图都读它，缺了会显示成没打完。 */
    out.push("M73 P100 R0".to_string());
    for line in &lines[tail..] {
        if is_temperature(line) {
            continue;
        }
        out.push(line.clone());
    }
    out
}

/// 只有在 `ir.debug` 有值时才有意义；没有就返回 `None`（正常后处理）。
pub fn debug_params(ir: &Ir) -> Option<&DebugIr> {
    ir.debug.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn params() -> DebugIr {
        DebugIr {
            wait_x: 256.0,
            wait_y: 0.0,
            mount_wait_x: None,
            mount_wait_y: None,
            unmount_wait_x: None,
            unmount_wait_y: None,
            mount_x: 267.0,
            unmount_x: 276.0,
            speed: 10000.0,
            test_mount: true,
            test_unmount: true,
            mount_y: None,
            unmount_y: None,
            repeat: 1,
            dwell_sec: None,
            custom_gcode: None,
            travel_speed: 42000.0,
            use_travel_speed: false,
            move_y: false,
        }
    }

    fn startup() -> Vec<String> {
        lines(&[
            "; HEADER_BLOCK_START",
            "M73 P0 R35",
            "M201 X20000 Y20000",
            "M104 S220",
            "; EXECUTABLE_BLOCK_START",
            /* 真实产物里必然有这一行：BBS 的 start gcode 是 `; FEATURE: Custom` 起头的，
             * 它后面所有移动的挤出角色都是 Custom —— 夹具少了它，闸就测不到那个坑。 */
            "; FEATURE: Custom",
            ";=====avoid end stop =================",
            "G91",
            "G380 S2 Z40 F1200",
            "G380 S3 Z-15 F1200",
            "G90",
            "M109 S220",
            "G1 X100 Y100",
            "; layer 1",
            "G1 X10 Y10 E1.2",
            "; EXECUTABLE_BLOCK_END",
            "M400",
            "M18",
        ])
    }

    /// 头部保留 BBS 需要的那几行，温度与模型层一个都不留。
    #[test]
    fn keeps_bbs_blocks_and_drops_model_and_heat() {
        let out = build_debug_gcode(&startup(), &params());
        let has = |n: &str| out.iter().any(|l| l.contains(n));
        assert!(has("; HEADER_BLOCK_START"));
        assert!(has("; EXECUTABLE_BLOCK_START"));
        assert!(has("; EXECUTABLE_BLOCK_END"));
        assert!(has("M73 P0 R35"));
        assert!(has("M201 X20000"));
        // 温度、模型层必须消失
        assert!(!out.iter().any(|l| l.trim_start().starts_with("M104")));
        assert!(!out.iter().any(|l| l.trim_start().starts_with("M109")));
        assert!(!out.iter().any(|l| l.contains("E1.2")), "{out:?}");
        assert!(!has("layer 1"));
    }

    /// 动作块：驻点 → 落笔位 → 驻点 → 收笔位 → 驻点。
    #[test]
    fn actions_go_wait_mount_wait_unmount_wait() {
        let out = build_debug_gcode(&startup(), &params());
        let seq: Vec<&String> = out
            .iter()
            /* 虚拟挤出那一行也是 `G1 X…`，这里只看动作行（动作行不带 E） */
            .filter(|l| l.starts_with("G1 X") && !l.contains('Y') && !l.contains('E'))
            .collect();
        let want = vec![
            "G1 X256 F10000",
            "G1 X267 F10000",
            "G1 X256 F10000",
            "G1 X276 F10000",
            "G1 X256 F10000",
        ];
        assert_eq!(
            seq.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            want,
            "{out:?}"
        );
    }

    /// 两段各有自己的等待位：落笔那段回 20，收笔那段回 246。
    #[test]
    fn each_action_returns_to_its_own_wait_point() {
        let mut d = params();
        d.wait_x = 20.0;
        d.mount_x = 1.0;
        d.unmount_wait_x = Some(246.0);
        d.unmount_x = 256.0;
        let out = build_debug_gcode(&startup(), &d);
        let seq: Vec<&str> = out
            .iter()
            .filter(|l| l.starts_with("G1 X") && !l.contains('E'))
            .map(|s| s.as_str())
            .collect();
        assert_eq!(
            seq,
            vec![
                "G1 X20 F10000",
                "G1 X1 F10000",
                "G1 X20 F10000",
                "G1 X246 F10000",
                "G1 X256 F10000",
                "G1 X246 F10000",
                "G1 X20 F10000",
            ],
            "{out:?}"
        );
    }

    /// 两个等待位同在一个 X（261）：来回都写出来，中间那趟回驻点不能省。
    ///
    /// 20 → 261 → 266 → 261 → 20 → 261 → 274 → 261 → 20
    #[test]
    fn park_return_survives_equal_wait_points() {
        let mut d = params();
        d.wait_x = 20.0;
        d.mount_wait_x = Some(261.0);
        d.mount_x = 266.0;
        d.unmount_wait_x = Some(261.0);
        d.unmount_x = 274.0;
        let out = build_debug_gcode(&startup(), &d);
        let seq: Vec<&str> = out
            .iter()
            .filter(|l| l.starts_with("G1 X") && !l.contains('E'))
            .map(|s| s.as_str())
            .collect();
        assert_eq!(
            seq,
            vec![
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X266 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X274 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
            ],
            "{out:?}"
        );
    }

    /// 测几遍 = 2：每一遍是两趟独立的往返，遍与遍之间也回驻点。
    #[test]
    fn each_repeat_is_a_round_trip() {
        let mut d = params();
        d.wait_x = 20.0;
        d.mount_wait_x = Some(261.0);
        d.mount_x = 266.0;
        d.unmount_wait_x = Some(261.0);
        d.unmount_x = 274.0;
        d.repeat = 2;
        let out = build_debug_gcode(&startup(), &d);
        let seq: Vec<&str> = out
            .iter()
            .filter(|l| l.starts_with("G1 X") && !l.contains('E'))
            .map(|s| s.as_str())
            .collect();
        assert_eq!(
            seq,
            vec![
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X266 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X274 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X266 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
                "G1 X261 F10000",
                "G1 X274 F10000",
                "G1 X261 F10000",
                "G1 X20 F10000",
            ],
            "{out:?}"
        );
    }

    /// 等待位可以各带一个 Y；落笔 / 收笔位的 Y 没填就跟随各自那一档等待位。
    #[test]
    fn wait_points_carry_their_own_y() {
        let mut d = params();
        d.move_y = true;
        d.wait_x = 20.0;
        d.wait_y = 7.0;
        d.mount_x = 1.0;
        d.unmount_wait_x = Some(246.0);
        d.unmount_wait_y = Some(0.0);
        d.unmount_x = 256.0;
        let out = build_debug_gcode(&startup(), &d);
        let seq: Vec<&str> = out
            .iter()
            .filter(|l| l.starts_with("G1 X") && !l.contains('E'))
            .map(|s| s.as_str())
            .collect();
        assert_eq!(
            seq,
            vec![
                "G1 X20 Y7 F10000",
                "G1 X1 Y7 F10000",
                "G1 X20 Y7 F10000",
                "G1 X246 Y0 F10000",
                "G1 X256 Y0 F10000",
                "G1 X246 Y0 F10000",
                "G1 X20 Y7 F10000",
            ],
            "{out:?}"
        );
    }

    /// 开了等待：落笔位与收笔位各停一次；两遍就是每条动作各停一次。
    #[test]
    fn dwell_is_emitted_after_each_action() {
        let mut d = params();
        d.dwell_sec = Some(3.0);
        let out = build_debug_gcode(&startup(), &d);
        let g4: Vec<&str> = out
            .iter()
            .filter(|l| l.starts_with("G4 S"))
            .map(|s| s.as_str())
            .collect();
        assert_eq!(g4, vec!["G4 S3", "G4 S3"], "{out:?}");

        /* 两遍之间自然也有：每遍落笔、收笔各一次 */
        d.repeat = 2;
        let out = build_debug_gcode(&startup(), &d);
        assert_eq!(
            out.iter().filter(|l| l.starts_with("G4 S")).count(),
            4,
            "两遍 ⇒ 四条等待"
        );
    }

    /// 没开、0 秒：一条 `G4` 都不写。
    #[test]
    fn dwell_off_writes_nothing() {
        let mut d = params();
        d.dwell_sec = Some(0.0);
        let out = build_debug_gcode(&startup(), &d);
        assert!(!out.iter().any(|l| l.starts_with("G4 S")), "{out:?}");
    }

    /// 只勾一个动作时另一个不出现；两个都不勾只走驻点。
    #[test]
    fn action_switches_are_independent() {
        let mut only_mount = params();
        only_mount.test_unmount = false;
        let out = build_debug_gcode(&startup(), &only_mount);
        assert!(!out.iter().any(|l| l == "G1 X276 F10000"));

        let mut none = params();
        none.test_mount = false;
        none.test_unmount = false;
        let out = build_debug_gcode(&startup(), &none);
        assert_eq!(
            out.iter()
                .filter(|l| l.starts_with("G1 X") && !l.contains('E'))
                .count(),
            1
        );
    }

    /// 带 Y 的机型（P1/X1）：驻点走两轴，两个动作之间也回两轴。
    #[test]
    fn move_y_appends_y_to_every_move() {
        let mut d = params();
        d.move_y = true;
        d.wait_y = 7.0;
        let out = build_debug_gcode(&startup(), &d);
        assert!(out.iter().any(|l| l == "G28 Y"));
        /* 驻点、落笔、收笔——**每一条移动**都带 Y */
        assert_eq!(
            out.iter()
                .filter(|l| l.as_str() == "G1 X256 Y7 F10000")
                .count(),
            3
        );
        assert!(out.iter().any(|l| l == "G1 X267 Y7 F10000"));
        assert!(out.iter().any(|l| l == "G1 X276 Y7 F10000"));
    }

    /// Y 是 0 也要显式写出来：0 是合法目标位置，不是「没填」。
    #[test]
    fn move_y_writes_zero_y_too() {
        let mut d = params();
        d.move_y = true;
        d.wait_y = 0.0;
        let out = build_debug_gcode(&startup(), &d);
        assert!(out.iter().any(|l| l == "G1 X256 Y0 F10000"));
        assert!(out.iter().any(|l| l == "G28 Y"));
    }

    /// 收口之后**有且只有一条**虚拟挤出，而且落在可执行块里。
    ///
    /// BBS 只认 `; EXECUTABLE_BLOCK_START` 之后的内容；这条要是跑到块外就等于没写。
    #[test]
    fn carries_exactly_one_virtual_extrusion_inside_the_block() {
        let out = build_debug_gcode(&startup(), &params());
        let hits: Vec<usize> = out
            .iter()
            .enumerate()
            .filter(|(_, l)| crate::gcode::virtual_extrude::is_tagged(l))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(hits.len(), 1, "{out:?}");

        let i = hits[0];
        assert_eq!(
            out[i],
            "G1 X256.1 E0.001 F10000 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility"
        );
        /* 角色换回来，再回驻点：这一条是「假动作」，不该把笔留在 +0.1 上 */
        assert_eq!(out[i + 1], "; FEATURE: Custom");
        assert_eq!(out[i + 2], "G0 X256 F10000");

        let start = out
            .iter()
            .position(|l| l.contains("; EXECUTABLE_BLOCK_START"))
            .expect("可执行块起点");
        let end = out
            .iter()
            .position(|l| l.contains("; EXECUTABLE_BLOCK_END"))
            .expect("可执行块终点");
        assert!(start < i && i < end, "{out:?}");

        /* ★ 这条是 2026-11-12 那个坑的闸：整份产物里必须有一条**切片器认得**的挤出。
         * 只看"有没有 E"不够 —— 角色是 `Custom` 的挤出会被切片器的包围盒整个排除，
         * 于是第一盘之外全被判"路径在床外"。判据见 `postproc::bbs_viewer`。 */
        assert!(
            crate::postproc::bbs_viewer::has_countable_extrude(&out),
            "产物里没有一条切片器认得的挤出（角色是 Custom？），会在切片器里被判路径越界：{out:?}"
        );
    }

    /// 高级模式的动作也过同一段骨架：换角色 + 一条虚拟挤出，而且排在动作之前。
    #[test]
    fn custom_actions_go_through_the_same_skeleton() {
        let mut d = params();
        d.custom_gcode = Some("G1 X30 F10000\nG1 X40 F10000".to_string());
        let out = build_debug_gcode(&startup(), &d);

        assert!(
            crate::postproc::bbs_viewer::has_countable_extrude(&out),
            "高级模式产物里没有切片器认得的挤出：{out:?}"
        );

        let i = out
            .iter()
            .position(|l| crate::gcode::virtual_extrude::is_tagged(l))
            .expect("虚拟挤出");
        let first_custom = out
            .iter()
            .position(|l| l == "G1 X30 F10000")
            .expect("自定义动作第一行");
        assert!(i < first_custom, "先挤出、再动作：{out:?}");
        /* 探针落在驻点旁边，不是原点 */
        assert_eq!(
            out[i],
            "G1 X256.1 E0.001 F10000 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility"
        );
        assert_eq!(out[i + 1], "; FEATURE: Custom");
        assert_eq!(out[i + 2], "G0 X256 F10000");
        /* 自定义动作一行不少，归零也照样做 */
        assert!(out.iter().any(|l| l == "G1 X40 F10000"));
        assert!(out.iter().any(|l| l == "G28 X"));
        assert!(out.iter().any(|l| l == "G28 Y"));
    }

    /// 驻点贴着右边界（A1 mini 的 X180）⇒ 留完边距放不下，报专用码。
    #[test]
    fn anchor_outside_the_margin_is_rejected() {
        let mut ir = Ir::default();
        ir.machine.min_x = 0.0;
        ir.machine.max_x = 180.0;
        let content = lines(&["; printable_area = 0x0,180x0,180x180,0x180"]);
        let mut d = params();
        d.wait_x = 180.0;
        let err = check_anchor(&content, &ir, &d).expect_err("180 贴着右边界");
        assert_eq!(err.code(), "E_CFG_DEBUG_ANCHOR_001");
        let body = err.body();
        assert!(body.contains("180.0"), "{body}");
        assert!(
            body.contains("10.0") && body.contains("170.0"),
            "要报出留过边距的范围：{body}"
        );
    }

    /// 10~170 之内放行；G-code 头没有 `printable_area` 时退回机型行程，同样留边。
    #[test]
    fn anchor_inside_the_margin_passes() {
        let mut ir = Ir::default();
        ir.machine.min_x = 0.0;
        ir.machine.max_x = 180.0;
        let mut d = params();
        d.wait_x = 20.0;
        let content = lines(&["; printable_area = 0x0,180x0,180x180,0x180"]);
        assert!(check_anchor(&content, &ir, &d).is_ok());

        /* `startup()` 没有 printable_area ⇒ 按机型行程算 */
        d.wait_x = 170.0;
        assert!(check_anchor(&startup(), &ir, &d).is_ok());
        d.wait_x = 171.0;
        assert!(check_anchor(&startup(), &ir, &d).is_err());
    }

    /// 进度推到 100，否则 BBS 显示成没打完。
    #[test]
    fn progress_is_pushed_to_done() {
        let out = build_debug_gcode(&startup(), &params());
        assert!(out.iter().any(|l| l == "M73 P100 R0"));
    }

    /// 认不出抬 Z 段时退到 EXECUTABLE_BLOCK_START 之后，不把模型层带出来。
    #[test]
    fn unknown_startup_falls_back_to_executable_start() {
        let content = lines(&[
            "; HEADER_BLOCK_START",
            "; EXECUTABLE_BLOCK_START",
            "G1 X10 Y10 E1.2",
            "; EXECUTABLE_BLOCK_END",
        ]);
        let out = build_debug_gcode(&content, &params());
        assert!(!out.iter().any(|l| l.contains("E1.2")), "{out:?}");
        assert!(out.iter().any(|l| l.contains("debug actions")));
    }
}
