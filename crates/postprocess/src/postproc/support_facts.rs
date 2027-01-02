//! G-code 头里的支撑设置事实：顶部接触面层数 / 顶部 Z 距离 / 顶部接触面线距 / 支撑开关。
//!
//! 逐行扫到 `; config_block_end` 为止，每格只认第一次出现；头部缺字段记 `None`，不兜底也不提示。
//! 开启「仅涂模型接触区域」时顶部接触面层数 ≤1 升红、2 层琥珀；顶部 Z 距离与顶部接触面线距两种模式都要求 0。
//! 支撑没开（`enable_support = 0`）时全部不报。

use serde::{Deserialize, Serialize};

/// 支撑设置提醒档位：`Danger` 只给「开启仅涂模型接触区域且顶部接触面层数 ≤1」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupportSettingsNotice {
    #[default]
    None,
    Warn,
    Danger,
}

impl SupportSettingsNotice {
    pub fn is_warning(self) -> bool {
        self != Self::None
    }

    pub fn is_danger(self) -> bool {
        self == Self::Danger
    }
}

/// 一条命中的支撑设置问题。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupportIssue {
    /// 顶部接触面层数 ≤1（0 或 1 层）——红档。
    TopLayersDanger,
    /// 顶部接触面层数 = 2 层——琥珀档。
    TopLayersWarn,
    TopZDistance,
    InterfaceSpacing,
}

impl SupportIssue {
    pub fn is_danger(self) -> bool {
        self == Self::TopLayersDanger
    }
}

/// 一份 G-code 头里的支撑设置事实。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportSettingsFacts {
    /// `; enable_support = 0/1`；`None` = 头里没写。
    pub supports_enabled: Option<bool>,
    /// `; support_interface_top_layers = N`（顶部接触面层数）。
    pub interface_top_layers: Option<i64>,
    /// `; support_top_z_distance = V`（顶部 Z 距离，mm）。
    pub top_z_distance: Option<f64>,
    /// `; support_interface_spacing = V`（顶部接触面线距，mm）。
    pub interface_spacing: Option<f64>,
    /// 预设是否开启了「仅涂模型接触区域」（决定顶部接触面层数的建议方向）。
    #[serde(default)]
    pub contact_region_only: bool,
    /// 提醒档位；[`read_support_settings`] 读出来时恒为 `None`，由调用方按 [`notice_of`] 写入。
    pub notice: SupportSettingsNotice,
}

/// 认输入头那几行。逐行扫到 `; config_block_end` 为止（后面的正文不再当头部看）。
pub fn read_support_settings(content: &str) -> SupportSettingsFacts {
    let mut out = SupportSettingsFacts::default();
    for raw in content.lines() {
        let s = raw.trim();
        if s.starts_with("; config_block_end") {
            break;
        }
        if !s.starts_with(';') {
            continue;
        }
        if out.supports_enabled.is_none()
            && let Some(v) = value_after(s, "enable_support")
        {
            out.supports_enabled = parse_bool(v);
        }
        if out.interface_top_layers.is_none()
            && let Some(v) = value_after(s, "support_interface_top_layers")
        {
            out.interface_top_layers = parse_i64(v);
        }
        if out.top_z_distance.is_none()
            && let Some(v) = value_after(s, "support_top_z_distance")
        {
            out.top_z_distance = parse_f64(v);
        }
        if out.interface_spacing.is_none()
            && let Some(v) = value_after(s, "support_interface_spacing")
        {
            out.interface_spacing = parse_f64(v);
        }
    }
    out
}

/// 按「仅涂模型接触区域」开关列出命中的问题（顺序固定：层数 → Z 距离 → 线距）。
pub fn support_issues(
    facts: &SupportSettingsFacts,
    contact_region_only: bool,
) -> Vec<SupportIssue> {
    if facts.supports_enabled == Some(false) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if contact_region_only
        && let Some(layers) = facts.interface_top_layers
    {
        if layers <= 1 {
            out.push(SupportIssue::TopLayersDanger);
        } else if layers <= 2 {
            out.push(SupportIssue::TopLayersWarn);
        }
    }
    if facts.top_z_distance.is_some_and(|v| v != 0.0) {
        out.push(SupportIssue::TopZDistance);
    }
    if facts.interface_spacing.is_some_and(|v| v != 0.0) {
        out.push(SupportIssue::InterfaceSpacing);
    }
    out
}

/// 问题清单 → 档位：有一条危险就是 `Danger`，否则非空即 `Warn`。
pub fn notice_of(issues: &[SupportIssue]) -> SupportSettingsNotice {
    if issues.iter().any(|i| i.is_danger()) {
        SupportSettingsNotice::Danger
    } else if !issues.is_empty() {
        SupportSettingsNotice::Warn
    } else {
        SupportSettingsNotice::None
    }
}

/// 取 `; <key> = value` 或 `; <key> =value` 的值；只认注释行里的键，键后面必须紧跟 `=`。
fn value_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let body = line.trim().strip_prefix(';')?.trim_start();
    let rest = body.strip_prefix(key)?.trim_start();
    rest.strip_prefix('=').map(|v| v.trim())
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_i64(value: &str) -> Option<i64> {
    let t = value.trim();
    if let Ok(v) = t.parse::<i64>() {
        return Some(v);
    }
    t.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.trunc() as i64)
}

fn parse_f64(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "\
; CONFIG_BLOCK_START
; enable_support = 1
; support_interface_spacing = 0.5
; support_interface_top_layers = 2
; support_top_z_distance = 0.2
; config_block_end
; support_interface_top_layers = 9
";

    #[test]
    fn reads_the_four_header_cells() {
        let f = read_support_settings(HEAD);
        assert_eq!(f.supports_enabled, Some(true));
        assert_eq!(f.interface_top_layers, Some(2));
        assert_eq!(f.top_z_distance, Some(0.2));
        assert_eq!(f.interface_spacing, Some(0.5));
        assert_eq!(f.notice, SupportSettingsNotice::None);
    }

    #[test]
    fn stops_at_config_block_end() {
        let f = read_support_settings(
            "; support_interface_top_layers = 3\n; config_block_end\n; support_top_z_distance = 9.9\n",
        );
        assert_eq!(f.interface_top_layers, Some(3));
        assert_eq!(f.top_z_distance, None);
    }

    #[test]
    fn missing_fields_are_none_and_never_prompt() {
        let f = read_support_settings("; BambuStudio 02.09.02.65\nG1 X0\n");
        assert_eq!(f, SupportSettingsFacts::default());
        assert!(support_issues(&f, true).is_empty());
        assert_eq!(notice_of(&[]), SupportSettingsNotice::None);
    }

    #[test]
    fn disabled_supports_never_prompt() {
        let f = read_support_settings(
            "; enable_support = 0\n; support_interface_top_layers = 1\n; support_top_z_distance = 0.2\n",
        );
        assert_eq!(f.supports_enabled, Some(false));
        assert!(support_issues(&f, true).is_empty());
        assert_eq!(notice_of(&[]), SupportSettingsNotice::None);
    }

    #[test]
    fn top_layers_zero_or_one_is_danger_only_when_contact_region_is_on() {
        for layers in [0, 1] {
            let f = read_support_settings(&format!(
                "; enable_support = 1\n; support_interface_top_layers = {layers}\n"
            ));
            let on = support_issues(&f, true);
            assert_eq!(on, vec![SupportIssue::TopLayersDanger]);
            assert_eq!(notice_of(&on), SupportSettingsNotice::Danger);
            assert!(notice_of(&on).is_danger());
            assert!(support_issues(&f, false).is_empty());
        }
    }

    #[test]
    fn top_layers_two_is_warn_three_or_more_is_clean() {
        let f = read_support_settings("; enable_support = 1\n; support_interface_top_layers = 2\n");
        let issues = support_issues(&f, true);
        assert_eq!(issues, vec![SupportIssue::TopLayersWarn]);
        assert_eq!(notice_of(&issues), SupportSettingsNotice::Warn);
        assert!(!notice_of(&issues).is_danger());
        for layers in [3, 4] {
            let f = read_support_settings(&format!(
                "; enable_support = 1\n; support_interface_top_layers = {layers}\n"
            ));
            assert!(support_issues(&f, true).is_empty());
        }
    }

    #[test]
    fn z_distance_and_spacing_prompt_in_both_modes() {
        let f = read_support_settings(
            "; enable_support = 1\n; support_top_z_distance = 0.2\n; support_interface_spacing = 0.5\n",
        );
        for contact in [true, false] {
            let issues = support_issues(&f, contact);
            assert_eq!(
                issues,
                vec![SupportIssue::TopZDistance, SupportIssue::InterfaceSpacing]
            );
            assert_eq!(notice_of(&issues), SupportSettingsNotice::Warn);
        }
        let ok = read_support_settings(
            "; enable_support = 1\n; support_top_z_distance = 0\n; support_interface_spacing = 0\n",
        );
        assert!(support_issues(&ok, true).is_empty());
    }

    #[test]
    fn danger_wins_when_several_issues_hit() {
        let f = read_support_settings(
            "; enable_support = 1\n; support_interface_top_layers = 1\n; support_top_z_distance = 0.2\n",
        );
        let issues = support_issues(&f, true);
        assert_eq!(
            issues,
            vec![SupportIssue::TopLayersDanger, SupportIssue::TopZDistance]
        );
        assert_eq!(notice_of(&issues), SupportSettingsNotice::Danger);
    }

    #[test]
    fn wire_names_are_camel_case_for_the_client() {
        let mut f = read_support_settings(
            "; enable_support = 1\n; support_interface_top_layers = 1\n; support_top_z_distance = 0\n; support_interface_spacing = 0\n",
        );
        f.contact_region_only = true;
        f.notice = SupportSettingsNotice::Danger;
        let json = serde_json::to_value(&f).unwrap();
        assert_eq!(json["supportsEnabled"], true);
        assert_eq!(json["interfaceTopLayers"], 1);
        assert_eq!(json["topZDistance"], 0.0);
        assert_eq!(json["interfaceSpacing"], 0.0);
        assert_eq!(json["contactRegionOnly"], true);
        assert_eq!(json["notice"], "Danger");
    }

    #[test]
    fn first_occurrence_wins() {
        let f = read_support_settings(
            "; support_interface_top_layers = 3\n; support_interface_top_layers = 1\n",
        );
        assert_eq!(f.interface_top_layers, Some(3));
    }
}
