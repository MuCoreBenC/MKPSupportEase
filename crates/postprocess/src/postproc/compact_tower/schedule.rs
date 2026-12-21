//! 无稀疏层压缩塔的**纯规划**：哪些层保留塔片、每层压缩到哪、切成几片。
//!
//! 所有输入都来自 pass1 的行序列与 IR（不读 TOML、不写任何东西）。真实 pass2
//! 只在开关打开且场景适用时消费这里的结果。

use crate::gcode::{markers, match_slicer_comment};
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
    let mut raw: Vec<RawLayer> = Vec::new();
    let mut current: Option<RawLayer> = None;
    let mut in_glue_block = false;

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
            });
            in_glue_block = false;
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
        if t.contains(markers::MARKER_PRE_GLUE) {
            in_glue_block = true;
        }
        if t.contains(crate::gcode::MARKER_RISING_NOZZLE)
            || marks::paint_z(t).is_some()
            || t.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER)
        {
            layer.retained = true;
        }
        if t.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER) {
            in_glue_block = false;
        }
        let _ = in_glue_block;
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
        let start = tower_top;
        let mut slices: Vec<TowerSlice> = Vec::new();
        let mut top = start;
        if i == 0 {
            // 首层底盘由 pass2 单独的 CHANGE_LAYER 分支写出，这里只记高度。
            retained_layers += 1;
        } else if retained {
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
}
