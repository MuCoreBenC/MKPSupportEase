//! 从归档的**处理后 G-code** 提取校准空驶描线（2026-12-25）。
//!
//! 作者：「希望能把当时那个校准的线条也渲染出来，那个线条空驶，就是那 20 格那种、
//! 或者 11 格、或者 XY 的……希望根据 gcode 那个真实一些」。
//!
//! 校准块是后处理插进产物的**无 E 的 `G1` 空驶描线**（见
//! `crates/postprocess/src/postproc/disk/calibration.rs`），只存在于归档的 `<基名>.gcode`，
//! 不在 `_original.gcode`，也不进 `modelMap.modelRaster`（那个只吃带 E 的挤出）。
//! 因此这里直接读归档产物，按与 `pipeline::zclamp` 同一套块头锚点认出校准区间，
//! 维护模态 `X/Y/Z`，把贴板面（低 Z）的连续 XY 移动还原成线段，交给报告页叠加到
//! 同一块热床俯视图上 —— 画的是当时真正跑过的那一盘，不是按档表参数重算的示意。
//!
//! 判据：块内所有 Z 值排序找**最大相邻间隙**，低簇 = 落笔描线高度，高簇 = 抬笔 / 安全高度。
//! 最大间隙 ≥ 1.5mm 时取间隙中点当阈值，于是 11 格 / 20 格 / XY 各档都不必写死高度。

use std::path::Path;

/// 一条校准描线：`[x1, y1, x2, y2]`（机器坐标 mm，喷嘴位置）。
pub type Stroke = [f32; 4];

/// 单条记录最多收多少条线段（防异常大文件把详情撑爆；20 格 × 65 行 ≈ 1300 条）。
const MAX_STROKES: usize = 8000;
/// 低簇与高簇之间至少隔这么远才认作「抬笔」（mm）。
const MIN_LIFT_GAP: f32 = 1.5;
/// 低于 0.01mm 的位移不是一条线（防重复点 / 浮点噪声）。
const MIN_MOVE_MM: f32 = 0.01;

/// 与 `crates/postprocess/src/pipeline/zclamp.rs` 同一套三个校准块头锚点。
fn is_calib_start(line: &str) -> bool {
    matches!(
        line,
        "; XY Offset Calibration" | "; ZOffset Calibration" | "; LShape Repetition Calibration"
    )
}

/// 块尾抬高行 `G1 X100 Y100 Z100`（`disk/calibration::TAIL_RAISE_LINE`），
/// 或中途插后的续打行。
fn is_calib_end(raw: &str, code: &str) -> bool {
    raw.starts_with("; Calibration Runtime: resume printing")
        || raw.starts_with(";Toolhead Unmounted")
        || code.eq_ignore_ascii_case("G1 X100 Y100 Z100")
}

/// 读归档产物 `<基名>.gcode` 并提取校准描线；文件不存在 / 读不到 ⇒ `None`。
pub fn from_gcode_file(path: &Path) -> Option<Vec<Stroke>> {
    let text = std::fs::read_to_string(path).ok()?;
    extract(&text)
}

#[derive(Clone, Copy)]
struct Event {
    x: f32,
    y: f32,
    z: f32,
    /// 带 E 的行（块头虚拟挤出 / 回抽）：更新模态，但不算描线，且把连续线段断开。
    has_e: bool,
}

/// 解析 `G1` 行里出现的轴值（模态：没写的轴沿用上一次的值）。
fn axis_value(token: &str) -> Option<f32> {
    let rest = token.get(1..)?;
    let digits = rest.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != '-');
    if digits.is_empty() || digits == "-" || digits == "." {
        return None;
    }
    digits.parse::<f32>().ok()
}

/// 纯解析：从处理后 G-code 里提取所有校准描线；没有校准块 ⇒ `None`。
pub fn extract(text: &str) -> Option<Vec<Stroke>> {
    let mut events: Vec<Event> = Vec::new();
    let mut zs: Vec<f32> = Vec::new();
    let mut in_calib = false;
    let mut x: Option<f32> = None;
    let mut y: Option<f32> = None;
    let mut z: Option<f32> = None;
    let mut block_count = 0usize;

    for raw in text.lines() {
        let trimmed = raw.trim();
        let code = trimmed.split(';').next().unwrap_or("").trim();
        if !in_calib {
            if is_calib_start(trimmed) {
                in_calib = true;
                block_count += 1;
            }
            continue;
        }
        if is_calib_end(trimmed, code) {
            in_calib = false;
            continue;
        }
        let mut tokens = code.split_whitespace();
        let Some(cmd) = tokens.next() else {
            continue;
        };
        if !cmd.eq_ignore_ascii_case("G1") && !cmd.eq_ignore_ascii_case("G0") {
            continue;
        }
        let mut nx = None;
        let mut ny = None;
        let mut nz = None;
        let mut has_e = false;
        for tok in tokens {
            let Some(v) = axis_value(tok) else {
                continue;
            };
            match tok.as_bytes()[0].to_ascii_uppercase() {
                b'X' => nx = Some(v),
                b'Y' => ny = Some(v),
                b'Z' => nz = Some(v),
                b'E' => has_e = true,
                _ => {}
            }
        }
        if let Some(v) = nx {
            x = Some(v);
        }
        if let Some(v) = ny {
            y = Some(v);
        }
        if let Some(v) = nz {
            z = Some(v);
            zs.push(v);
        }
        if nx.is_some() || ny.is_some() {
            if let (Some(x), Some(y), Some(z)) = (x, y, z) {
                events.push(Event { x, y, z, has_e });
            }
        }
    }

    if block_count == 0 || events.is_empty() {
        return None;
    }
    let threshold = lift_threshold(&mut zs)?;
    let mut out: Vec<Stroke> = Vec::new();
    let mut prev: Option<(f32, f32)> = None;
    for ev in events {
        if ev.has_e {
            prev = None;
            continue;
        }
        if ev.z < threshold {
            if let Some((px, py)) = prev {
                if (ev.x - px).abs() > MIN_MOVE_MM || (ev.y - py).abs() > MIN_MOVE_MM {
                    out.push([px, py, ev.x, ev.y]);
                    if out.len() >= MAX_STROKES {
                        break;
                    }
                }
            }
        }
        prev = Some((ev.x, ev.y));
    }
    (!out.is_empty()).then_some(out)
}

/// 找 Z 值的最大相邻间隙：低簇上界与高簇下界的中点即「落笔 / 抬笔」分界。
/// 间隙不够宽（例如没有抬笔动作）⇒ 认不出高低两簇，返回 `None`。
fn lift_threshold(zs: &mut Vec<f32>) -> Option<f32> {
    zs.sort_by(f32::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    if zs.len() < 2 {
        return None;
    }
    let mut best = 0usize;
    let mut gap = 0.0f32;
    for i in 0..zs.len() - 1 {
        let g = zs[i + 1] - zs[i];
        if g > gap {
            gap = g;
            best = i;
        }
    }
    ((zs[best + 1] - zs[best]) >= MIN_LIFT_GAP).then_some((zs[best] + zs[best + 1]) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xy_calibration_draws_are_extracted_from_gcode() {
        let gcode = "\
; XY Offset Calibration
G1 Z10.2 F1200
G1 X100 Y100 F3000
G1 X100.1 Y100 Z10.2 E0.001 F3000 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility
G1 Z3.2
G1 F9000.0
G1 X86.523 Y65.83
G1 Z3.2
G1 F300
G1 X96.523 Y65.83 Z0.2
G4 P3000
G1 Z3.2
G1 X100 Y100 Z100
";
        let strokes = extract(gcode).expect("要提得出校准描线");
        assert_eq!(strokes.len(), 1);
        assert!((strokes[0][0] - 86.523).abs() < 1e-3);
        assert!((strokes[0][1] - 65.83).abs() < 1e-3);
        assert!((strokes[0][2] - 96.523).abs() < 1e-3);
        assert!((strokes[0][3] - 65.83).abs() < 1e-3);
    }

    #[test]
    fn zoffset_11_squares_serpentine_is_extracted() {
        let mut gcode = String::from(
            "; ZOffset Calibration\nG1 Z10.2\nG1 X100 Y100\nG1 X100.1 Y100 Z10.2 E0.001\n",
        );
        gcode.push_str("G1 X43.084 Y105.456\nG1 Z0.9\n");
        for x in ["43.617", "44.150", "43.617"] {
            gcode.push_str(&format!("G1 X{x} Y105.456\n"));
        }
        gcode.push_str("G1 Z6.0\nG1 X100 Y100 Z100\n");
        let strokes = extract(&gcode).expect("要提得出蛇形描线");
        assert_eq!(strokes.len(), 3);
        assert!((strokes[0][0] - 43.084).abs() < 1e-3);
        assert!((strokes[2][2] - 43.617).abs() < 1e-3);
    }

    #[test]
    fn no_calibration_block_returns_none() {
        let gcode = "G1 X10 Y10 Z0.2 E1\nG1 X20 Y20 Z0.2 E1\n";
        assert!(extract(gcode).is_none());
    }

    /// 拿内核真实产出的参考 G-code 验一遍：XY 11 格 / ZOffset 11 格 / L 形重复性。
    #[test]
    fn real_reference_gcodes_yield_strokes() {
        let cases = [
            (
                include_str!("../../../crates/postprocess/tests/reference/calibration/Precise.new.expected.gcode"),
                20,
            ),
            (
                include_str!("../../../crates/postprocess/tests/reference/calibration/ZOffset.new.expected.gcode"),
                100,
            ),
            (
                include_str!("../../../crates/postprocess/tests/reference/calibration/Repetition.expected.gcode"),
                4,
            ),
        ];
        for (gcode, min) in cases {
            let strokes = extract(gcode).expect("参考 G-code 要提得出校准描线");
            assert!(
                strokes.len() >= min,
                "只提到 {} 条（期望 ≥ {min}）",
                strokes.len()
            );
            assert!(strokes
                .iter()
                .all(|s| s.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 256.0)));
        }
    }
}
