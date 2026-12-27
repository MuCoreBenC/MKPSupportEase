//! 涂胶路径的行级来源（2026-12-20）。
//!
//! 熨烫路径由切片器在支撑面上生成，已满足自身避让；只有回退到支撑面 /
//! 支撑体兜底的路径才继续参与「压模型」抬升判定。来源必须按**行**携带，
//! 不能按层或按模型组统一豁免（同一层的熨烫与支撑面路径会按模型混在一起）。

use crate::gcode::{MARKER_MICRO_LIFT, MARKER_ZJUMP_INTERNAL, MARKER_ZJUMP_START};

/// 一行涂胶路径的来源。默认 `Other` 按「不豁免」处理（安全默认）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PathSource {
    /// 标记、空走、插入的跳转行，或没有来源信息的测试夹具。
    #[default]
    Other,
    /// `Support ironing` / `Ironing` 捕获的熨烫路径。
    SupportIroning,
    /// `Support interface` 捕获的支撑面路径。
    SupportInterface,
    /// `iface_fallback` 捕获的兜底路径。
    Fallback,
}

impl PathSource {
    /// 只有熨烫来源免除 `over_model` 压模型判断；其他来源一律保持原判定。
    pub(crate) fn exempt_from_model_lift(self) -> bool {
        matches!(self, PathSource::SupportIroning)
    }

    /// 稳定短名（诊断 JSON / 注释用）。
    pub(crate) fn label(self) -> &'static str {
        match self {
            PathSource::Other => "Other",
            PathSource::SupportIroning => "SupportIroning",
            PathSource::SupportInterface => "SupportInterface",
            PathSource::Fallback => "Fallback",
        }
    }
}

/// 整段同源路径的来源向量：标记行（跳转 / 微抬）统一 `Other`，其余用 `src`。
pub(crate) fn uniform_sources(lines: &[String], src: PathSource) -> Vec<PathSource> {
    lines
        .iter()
        .map(|line| {
            let t = line.trim();
            if t.contains(MARKER_ZJUMP_START)
                || t.contains(MARKER_ZJUMP_INTERNAL)
                || t.contains(MARKER_MICRO_LIFT)
            {
                PathSource::Other
            } else {
                src
            }
        })
        .collect()
}
