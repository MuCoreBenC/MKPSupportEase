//! 无稀疏层压缩塔的**纯规划**：哪些层保留塔片、每层压缩到哪、切成几片。
//!
//! 所有输入都来自 pass1 的行序列与 IR（不读 TOML、不写任何东西）。真实 pass2
//! 只在开关打开且场景适用时消费这里的结果。

use crate::gcode::match_slicer_comment;
use crate::ir::{Ir, num_strip};
use crate::postproc::marks;
use crate::postproc::tower::{self, TowerSlice};

/// 场景门控结论（`None` = 照旧，不压缩）。
#[derive(Debug, Clone, PartialEq)]
pub enum CompactGate {
    Ok,
    Skip(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompactLayer {
    /// 与 pass2 `layer_seq` 一致（第几个 `; Z_HEIGHT:`，从 0 起）。
    pub index: usize,
    /// 本层模型层顶 Z（`; Z_HEIGHT:`）。
    pub top_z: f64,
    /// 本层模型层厚（相邻层顶之差；首层取首层层顶）。
    pub thickness: f64,
    /// 是否有换笔/涂胶事件（保留层）。首层底盘固定保留。
    pub retained: bool,
    /// 压缩塔在本层开始时的塔顶（回塔擦嘴下探到的 Z）。
    pub tower_start_z: f64,
    /// 压缩塔在本层结束后的塔顶。
    pub tower_top_z: f64,
    /// 本层要打印的塔片（按压缩 Z 从 `tower_start_z` 长到 `tower_top_z`）。
    pub slices: Vec<TowerSlice>,
    /// 本层因涂胶估算时长低于阈值而跳过塔片（`wiping.tower_no_sparse_support_skip_tower`）。
    pub short_glue_skip: bool,
}

/// 整份 G-code 的压缩塔调度。
#[derive(Debug, Clone, PartialEq)]
pub struct CompactSchedule {
    pub first_layer_z: f64,
    pub final_top_z: f64,
    pub layers: Vec<CompactLayer>,
    pub retained_layers: usize,
    pub skipped_layers: usize,
    pub has_glue_event: bool,
}

impl CompactSchedule {
    pub fn layer(&self, index: usize) -> Option<&CompactLayer> {
        self.layers.get(index)
    }

    /// 保留层（不含首层底盘）的层顶列表——碰撞检测按它逐层判。
    pub fn retained_after_base(&self) -> impl Iterator<Item = &CompactLayer> {
        self.layers
            .iter()
            .filter(|l| l.index > 0 && l.retained && !l.slices.is_empty())
    }
}

/// 门控：解析头部里会影响「无稀疏层」安全性的那几格。
///
/// 缺失字段按「未开启 / 按层」处理（老 G-code 不一定写全）；从文件头读到
/// `CONFIG_BLOCK_END`（大小写都认）或第一行实体 G-code 为止，不设固定行数上限
/// （新版切片器的配置项更多，字段可能远在第 200 行之后）。返回 `Skip(reason)` 时
/// 调用方应完整走旧路径并把 `reason` 记进 `noSparseTower.skipReason`。
pub fn compact_gate(lines: &[String], ir: &Ir) -> CompactGate {
    if !ir.tower.no_sparse_layers {
        return CompactGate::Skip("switch-off");
    }
    if !ir.tower.use_towers {
        return CompactGate::Skip("no-tower");
    }
    if ir.safety.is_calibration_mode {
        return CompactGate::Skip("calibration");
    }
    let header = HeaderFlags::parse(lines);
    if header.timelapse_type == Some(1) {
        return CompactGate::Skip("timelapse-smooth");
    }
    if header.enable_wrapping_detection == Some(true) {
        return CompactGate::Skip("wrapping-detection");
    }
    if header.print_sequence.as_deref() == Some("by object") {
        return CompactGate::Skip("print-sequence");
    }
    if !has_glue_event(lines, ir) {
        return CompactGate::Skip("no-glue");
    }
    CompactGate::Ok
}

struct HeaderFlags {
    timelapse_type: Option<i64>,
    enable_wrapping_detection: Option<bool>,
    print_sequence: Option<String>,
}

impl HeaderFlags {
    fn parse(lines: &[String]) -> Self {
        let mut out = Self {
            timelapse_type: None,
            enable_wrapping_detection: None,
            print_sequence: None,
        };
        for raw in lines {
            let s = raw.trim();
            if s.is_empty() {
                continue;
            }
            if !s.starts_with(';') {
                break;
            }
            let lower = s.to_ascii_lowercase();
            if lower.contains("config_block_end") || lower.contains("executable_block_start") {
                break;
            }
            if let Some(v) = header_value(s, "timelapse_type") {
                out.timelapse_type = v.parse::<i64>().ok();
            }
            if let Some(v) = header_value(s, "enable_wrapping_detection") {
                out.enable_wrapping_detection = Some(v.trim() == "1");
            }
            if let Some(v) = header_value(s, "print_sequence") {
                out.print_sequence = Some(v.trim().to_ascii_lowercase());
            }
        }
        out
    }
}

fn header_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(';')?.trim_start();
    let rest = rest.strip_prefix(key)?;
    let next = rest.chars().next()?;
    if next != '=' && !next.is_whitespace() {
        return None;
    }
    let rest = rest.trim_start().strip_prefix('=')?;
    Some(rest.trim())
}

/// 这份 G-code 里是否真有换笔 / 涂胶事件（含 pass1 行与底面涂胶表）。
pub fn has_glue_event(lines: &[String], ir: &Ir) -> bool {
    if !ir.state.bottom_glue_entries.is_empty() {
        return true;
    }
    lines.iter().any(|l| {
        let t = l.trim();
        t.contains(crate::gcode::MARKER_RISING_NOZZLE) || marks::paint_z(t).is_some()
    })
}

/// 纯规划入口：只从 pass1 行序列里识别层、事件与压缩塔高。
pub fn plan_compact_schedule(lines: &[String], ir: &Ir) -> CompactSchedule {
    let bounds = crate::postproc::pass2::tower_slice_bounds(ir.machine.nozzle_diameter);
    let skip_threshold = if ir.tower.no_sparse_support_purge
        && ir.tower.no_sparse_support_skip_tower
        && ir.tower.no_sparse_support_skip_tower_seconds > 0.0
    {
        Some(ir.tower.no_sparse_support_skip_tower_seconds)
    } else {
        None
    };
    let mut raw: Vec<RawLayer> = Vec::new();
    let mut current: Option<RawLayer> = None;
    // 涂胶段估算：只统计 `;MKP_BEGIN paint` 到 `;MKP_END paint` 之间的运动时间
    // （长度 / 进给 + G4 等待），按实际喷嘴行进时间而不只看长度。
    let mut in_paint = false;
    let mut cur_xy: Option<(f64, f64)> = None;
    let mut paint_pos: Option<(f64, f64)> = None;
    let mut paint_feed: f64 = 0.0;
    let mut paint_elapsed = 0.0_f64;

    for raw_line in lines {
        let t = raw_line.trim();
        if match_slicer_comment(t, "Z_HEIGHT: ") {
            if let Some(prev) = current.take() {
                raw.push(prev);
            }
            let top = num_strip(t).first().copied().unwrap_or(0.0);
            current = Some(RawLayer {
                top_z: top,
                thickness_comment: None,
                retained: false,
                paint_seconds: 0.0,
                has_support: false,
            });
            in_paint = false;
            continue;
        }
        let Some(layer) = current.as_mut() else {
            continue;
        };
        if (match_slicer_comment(t, "LAYER_HEIGHT:")
            || match_slicer_comment(t, "Current Layer Thickness:"))
            && layer.thickness_comment.is_none()
        {
            layer.thickness_comment = num_strip(t).first().copied();
        }
        if t.contains("; FEATURE: Support") || t.contains(";FEATURE: Support") {
            layer.has_support = true;
        }
        if t.contains(";MKP_BEGIN paint") {
            in_paint = true;
            paint_pos = cur_xy;
            paint_elapsed = 0.0;
        }
        if in_paint {
            let code = t.split(';').next().unwrap_or("").trim();
            if let Some(f) = code
                .split_whitespace()
                .find_map(|tok| tok.strip_prefix('F').and_then(|v| v.parse::<f64>().ok()))
                && f > 0.0
            {
                paint_feed = f;
            }
            if code.starts_with("G4") {
                if let Some(p) = code
                    .split_whitespace()
                    .find_map(|tok| tok.strip_prefix('P').and_then(|v| v.parse::<f64>().ok()))
                {
                    paint_elapsed += p / 1000.0;
                }
                if let Some(s) = code
                    .split_whitespace()
                    .find_map(|tok| tok.strip_prefix('S').and_then(|v| v.parse::<f64>().ok()))
                {
                    // G4 S 是秒；P 是毫秒（Bambu 口径）。两者不会同时出现，保留兜底。
                    if !code.contains('P') {
                        paint_elapsed += s;
                    }
                }
            } else if let Some(m) = crate::postproc::pass1::arc_geom::parse_motion(paint_pos, code)
            {
                if paint_feed > 0.0 {
                    paint_elapsed += m.curve.length() / (paint_feed / 60.0);
                }
                paint_pos = Some(m.to);
                cur_xy = Some(m.to);
            }
            if t.contains(";MKP_END paint") {
                layer.paint_seconds += paint_elapsed;
                in_paint = false;
            }
        }
        // 涂胶段外的运动只用来跟踪当前位置，给下一段涂胶当起点。
        if !t.contains(";MKP_BEGIN paint") {
            let code = t.split(';').next().unwrap_or("").trim();
            if code.starts_with("G0 ")
                || code.starts_with("G1 ")
                || code.starts_with("G2 ")
                || code.starts_with("G3 ")
            {
                let mut x = cur_xy.map(|p| p.0);
                let mut y = cur_xy.map(|p| p.1);
                for tok in code.split_whitespace() {
                    if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
                        x = Some(v);
                    } else if let Some(v) =
                        tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok())
                    {
                        y = Some(v);
                    }
                }
                if let (Some(x), Some(y)) = (x, y) {
                    cur_xy = Some((x, y));
                }
            }
        }
        if t.contains(crate::gcode::MARKER_RISING_NOZZLE)
            || marks::paint_z(t).is_some()
            || t.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER)
        {
            layer.retained = true;
        }
    }
    if let Some(prev) = current.take() {
        raw.push(prev);
    }
    // 底面涂胶条目落在哪一层：`target_z` 与层顶对齐即算该层有换笔/涂胶。
    for entry in &ir.state.bottom_glue_entries {
        if let Some(layer) = raw
            .iter_mut()
            .find(|l| (l.top_z - entry.target_z).abs() <= 1e-3)
        {
            layer.retained = true;
        }
    }

    let last_glue_z = lines
        .iter()
        .filter_map(|l| marks::paint_z(l.trim()))
        .fold(None::<f64>, |m, z| Some(m.map_or(z, |v: f64| v.max(z))));

    let mut out_layers: Vec<CompactLayer> = Vec::with_capacity(raw.len());
    let first_layer_z = raw.first().map_or(0.0, |l| l.top_z);
    let mut prev_top = 0.0f64;
    let mut tower_top = first_layer_z;
    let mut retained_layers = 0usize;
    let mut skipped_layers = 0usize;

    for (i, r) in raw.iter().enumerate() {
        let thickness = if i == 0 {
            r.top_z
        } else {
            let d = r.top_z - prev_top;
            if d > 1e-6 {
                d
            } else {
                r.thickness_comment.unwrap_or(0.0)
            }
        };
        prev_top = r.top_z;
        let in_tower_range = match last_glue_z {
            Some(z) => r.top_z <= z + 1e-3,
            None => true,
        };
        let retained = r.retained && in_tower_range && i > 0;
        // 小面积涂胶不打塔：只跳过该层塔片，不动其它层与全局塔高策略。
        let short_glue_skip = retained
            && r.has_support
            && r.paint_seconds > 0.0
            && skip_threshold.is_some_and(|limit| r.paint_seconds < limit);
        let start = tower_top;
        let mut slices: Vec<TowerSlice> = Vec::new();
        let mut top = start;
        if i == 0 {
            // 首层底盘由 pass2 单独的 CHANGE_LAYER 分支写出，这里只记高度。
            retained_layers += 1;
        } else if retained && !short_glue_skip {
            let target = start + thickness.max(0.0);
            slices = tower::plan::plan_layer(start, target, bounds, true);
            if let Some(last) = slices.last() {
                top = last.z;
            }
            retained_layers += 1;
        } else if in_tower_range {
            skipped_layers += 1;
        }
        out_layers.push(CompactLayer {
            index: i,
            top_z: r.top_z,
            thickness,
            retained: i == 0 || retained,
            tower_start_z: start,
            tower_top_z: top,
            slices,
            short_glue_skip,
        });
        tower_top = top;
    }

    CompactSchedule {
        first_layer_z,
        final_top_z: tower_top,
        layers: out_layers,
        retained_layers,
        skipped_layers,
        has_glue_event: has_glue_event(lines, ir),
    }
}

struct RawLayer {
    top_z: f64,
    thickness_comment: Option<f64>,
    retained: bool,
    /// 本层所有涂胶段（paint 块）估算耗时总和（秒）。
    paint_seconds: f64,
    /// 本层是否有支撑特征（用于判断能不能把擦料台放在支撑上）。
    has_support: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_lines() -> Vec<String> {
        vec![
            "; enable_wrapping_detection = 0".to_string(),
            "; max_z_height: 10".to_string(),
            "; config_block_end".to_string(),
            "; CHANGE_LAYER".to_string(),
            "; Z_HEIGHT: 0.2".to_string(),
            "; LAYER_HEIGHT: 0.2".to_string(),
            "G1 X0 Y0".to_string(),
            "; CHANGE_LAYER".to_string(),
            "; Z_HEIGHT: 0.4".to_string(),
            "; LAYER_HEIGHT: 0.2".to_string(),
        ]
    }

    fn short_glue_lines(feed: f64, x_end: f64, wait_p_ms: i64) -> Vec<String> {
        let mut lines = base_lines();
        lines.extend(
            [
                "; FEATURE: Support body".to_string(),
                "G1 X0 Y0".to_string(),
                ";MKP_BEGIN paint ev=1 z=0.4".to_string(),
                format!("G1 F{feed}"),
                format!("G1 X{x_end} Y0 E0.5"),
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        if wait_p_ms > 0 {
            lines.push(format!("G4 P{wait_p_ms}"));
        }
        lines.extend(
            [
                ";MKP_END paint".to_string(),
                ";Prepare for next tower".to_string(),
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        lines
    }

    fn ir_with_skip(seconds: f64) -> Ir {
        let mut ir = Ir::default();
        ir.tower.use_towers = true;
        ir.tower.no_sparse_layers = true;
        ir.tower.no_sparse_support_purge = true;
        ir.tower.no_sparse_support_skip_tower = true;
        ir.tower.no_sparse_support_skip_tower_seconds = seconds;
        ir.machine.nozzle_diameter = 0.4;
        ir.machine.first_layer_height = 0.2;
        ir
    }

    #[test]
    fn glue_duration_uses_feed_and_waits_not_only_length() {
        // 10mm / (600mm/min = 10mm/s) = 1.0s，再加 0.5s 等待 = 1.5s。
        let lines = short_glue_lines(600.0, 10.0, 500);
        let skip = plan_compact_schedule(&lines, &ir_with_skip(1.6));
        let layer = skip.layer(1).expect("第二层");
        assert!(layer.retained, "有 paint 标记的层仍是保留层");
        assert!(layer.short_glue_skip, "耗时 1.5s < 1.6s 应跳过塔片");
        assert!(layer.slices.is_empty(), "跳过层不应生成塔片");

        let keep = plan_compact_schedule(&lines, &ir_with_skip(1.4));
        let layer = keep.layer(1).expect("第二层");
        assert!(!layer.short_glue_skip, "耗时 1.5s >= 1.4s 不跳过");
        assert!(!layer.slices.is_empty(), "未跳过时应照常生成塔片");
    }

    #[test]
    fn skip_requires_switch_and_support_feature() {
        let lines = short_glue_lines(600.0, 10.0, 0);
        let mut ir = ir_with_skip(5.0);
        ir.tower.no_sparse_support_skip_tower = false;
        let sched = plan_compact_schedule(&lines, &ir);
        assert!(!sched.layer(1).unwrap().short_glue_skip, "开关关着不跳过");

        // 没有支撑特征时不跳过（没有可放擦料台的位置）。
        let mut no_support: Vec<String> = lines
            .into_iter()
            .filter(|l| !l.contains("FEATURE: Support"))
            .collect();
        no_support.retain(|l| !l.contains("Support body"));
        let sched = plan_compact_schedule(&no_support, &ir_with_skip(5.0));
        assert!(!sched.layer(1).unwrap().short_glue_skip);
    }
}
