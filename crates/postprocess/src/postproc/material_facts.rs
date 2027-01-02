//! G-code 里的耗材事实：每槽材料、实际用槽、主体槽、界面槽与生效材料。
//!
//! 一次解析、多处消费：开场表、归档、报告回放读同一份结果；内核的材料分支
//! 只读 `effective_material`。槽号对外一律 1 起（`T0` 在这里换成 1）。

use serde::{Deserialize, Serialize};

/// 一个实际用到的槽。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialSlotFact {
    /// 1 起的槽号。
    pub slot: usize,
    /// 大写材料类型，如 `PLA` / `PETG`。
    pub material_type: String,
    /// 切片器耗材预设名，如 `Bambu PETG Basic @BBL A1M`。
    pub profile_name: String,
}

/// 耗材提醒档位。多槽是琥珀，筏层界面槽与主体槽不同升红。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaterialNotice {
    None,
    Mixed,
    RaftMismatch,
}

impl MaterialNotice {
    pub fn is_danger(self) -> bool {
        self == Self::RaftMismatch
    }

    pub fn is_warning(self) -> bool {
        matches!(self, Self::Mixed | Self::RaftMismatch)
    }
}

/// 一份 G-code 的耗材事实。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialFacts {
    /// 实际用到的槽，按槽号升序。
    pub slots: Vec<MaterialSlotFact>,
    /// 主体槽（实际用槽里排除界面槽后的第一个）。
    pub body_slot: Option<usize>,
    /// 支撑/筏层界面槽；`0` 表示切片器没指定，不算有效槽。
    pub interface_slot: Option<usize>,
    /// 内核分支应使用的材料；缺事实时为空串。
    pub effective_material: String,
    /// 提醒档位。
    pub notice: MaterialNotice,
}

impl MaterialFacts {
    /// 开启「仅涂模型接触区域」时，支撑/筏层界面选哪一槽都不影响涂胶判定，耗材提醒清零；
    /// 槽位与界面事实原样保留给开场表 / 报告。
    pub fn clear_material_notice(&mut self, contact_region_only: bool) {
        if contact_region_only {
            self.notice = MaterialNotice::None;
        }
    }
}

impl Default for MaterialFacts {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            body_slot: None,
            interface_slot: None,
            effective_material: String::new(),
            notice: MaterialNotice::None,
        }
    }
}

/// 解析 `; filament_type = PLA;PETG;…` 的全串，保留槽序并大写。
pub fn parse_filament_types(line: &str) -> Vec<String> {
    crate::postproc::pass1::metadata::filament_types_from_line(line)
}

/// 读头部注释里 `; filament: 1,2,6,8` 这类槽号列表。
fn parse_filament_slots(line: &str) -> Vec<usize> {
    let Some(rest) = line
        .strip_prefix("; filament:")
        .or_else(|| line.strip_prefix(";filament:"))
    else {
        return Vec::new();
    };
    parse_numbers(rest)
}

/// 读一行里的 `support_interface_filament = N`。
fn parse_interface_slot(line: &str) -> Option<usize> {
    let rest = line_value_after(line, "support_interface_filament")?;
    parse_numbers(rest).into_iter().next().filter(|n| *n > 0)
}

/// 正文 `T0` / `T3` 这类换料指令；只认行首，模板里的 `T[next_extruder]` 不算。
fn parse_tool_slots<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut out = Vec::new();
    for line in lines {
        let s = line.trim();
        let Some(rest) = s.strip_prefix('T') else {
            continue;
        };
        let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            continue;
        }
        let tail = &rest[digits..];
        if !tail.is_empty() && tail.as_bytes()[0].is_ascii_digit() {
            continue;
        }
        if let Ok(n) = rest[..digits].parse::<usize>() {
            out.push(n + 1);
        }
    }
    out
}

/// 从 G-code 全文读耗材事实。头部只扫到 `config_block_end`，正文只认 `T` 指令。
pub fn read_material_facts(content: &str) -> MaterialFacts {
    read_material_facts_lines(content.lines())
}

/// 按行迭代版：钩子手里已经有 `Vec<String>` 时用这一支，不再拼一份全文。
pub fn read_material_facts_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> MaterialFacts {
    let mut types = Vec::new();
    let mut profiles = Vec::new();
    let mut header_slots = Vec::new();
    let mut interface_slot = None;
    let all: Vec<&str> = lines.into_iter().collect();

    for raw in &all {
        let s = raw.trim();
        if s.starts_with("; config_block_end") {
            break;
        }
        if !s.starts_with(';') {
            continue;
        }
        if types.is_empty() {
            types = parse_filament_types(s);
        }
        if profiles.is_empty()
            && let Some(rest) = line_value_after(s, "filament_settings_id")
        {
            profiles = split_header_list(rest);
        }
        if header_slots.is_empty() {
            header_slots = parse_filament_slots(s);
        }
        if interface_slot.is_none() {
            interface_slot = parse_interface_slot(s);
        }
    }

    let tool_slots = parse_tool_slots(all.iter().copied());
    let mut used = if !header_slots.is_empty() {
        header_slots
    } else {
        tool_slots
    };
    used.retain(|n| *n > 0);
    used.sort_unstable();
    used.dedup();

    let slots = used
        .into_iter()
        .map(|slot| MaterialSlotFact {
            material_type: types.get(slot - 1).cloned().unwrap_or_default(),
            profile_name: profiles.get(slot - 1).cloned().unwrap_or_default(),
            slot,
        })
        .collect::<Vec<_>>();

    let body_slot = slots
        .iter()
        .map(|s| s.slot)
        .find(|slot| Some(*slot) != interface_slot);
    let effective_slot = body_slot
        .or(interface_slot)
        .or_else(|| slots.first().map(|s| s.slot));
    let effective_material = effective_slot
        .and_then(|slot| slots.iter().find(|s| s.slot == slot))
        .map(|s| s.material_type.clone())
        .unwrap_or_default();

    let notice = if interface_slot.is_some() && body_slot.is_some() && interface_slot != body_slot {
        MaterialNotice::RaftMismatch
    } else if slots.len() > 1 {
        MaterialNotice::Mixed
    } else {
        MaterialNotice::None
    };

    MaterialFacts {
        slots,
        body_slot,
        interface_slot,
        effective_material,
        notice,
    }
}

/// 取 `; <key> = value` 或 `; <key> =value` 的值；只认注释行里的键。
fn line_value_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let s = line.trim();
    let body = s.strip_prefix(';')?.trim_start();
    let rest = body.strip_prefix(key)?;
    let rest = rest.trim_start();
    rest.strip_prefix('=').map(|v| v.trim().trim_matches('"'))
}

/// 拆切片器的分号列表，逐项去引号与空白。
fn split_header_list(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(|s| s.trim().trim_matches('"').trim().to_string())
        .collect()
}

/// 取一串正数；`1,2,6,8` 与 `8` 都认。
fn parse_numbers(value: &str) -> Vec<usize> {
    value
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|s| if s.is_empty() { None } else { s.parse().ok() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "\
; HEADER_BLOCK_START
; filament: 1,2,6,8
; filament_type = PLA;PLA;TPU;PLA;PLA;PETG;PLA;PETG
; filament_settings_id = \"Bambu PLA Matte\";\"Generic PLA\";\"Bambu TPU\";\"PLA Sparkle\";\"PLA Glow\";\"PETG Basic\";\"PLA Fast\";\"PETG Basic\"
; support_interface_filament = 8
; HEADER_BLOCK_END
; CONFIG_BLOCK_START
T0
T1
T5
T7
; CONFIG_BLOCK_END
";

    #[test]
    fn mixed_slots_keep_every_material() {
        let f = read_material_facts(MIXED);
        assert_eq!(f.slots.len(), 4);
        assert_eq!(
            f.slots[0],
            MaterialSlotFact {
                slot: 1,
                material_type: "PLA".into(),
                profile_name: "Bambu PLA Matte".into(),
            }
        );
        assert_eq!(f.slots[3].material_type, "PETG");
        assert_eq!(f.body_slot, Some(1));
        assert_eq!(f.interface_slot, Some(8));
        assert_eq!(f.effective_material, "PLA");
        assert_eq!(f.notice, MaterialNotice::RaftMismatch);
        assert!(f.notice.is_danger());
    }

    #[test]
    fn single_used_slot_uses_its_own_material() {
        let gcode = "\
; filament: 8
; filament_type = PLA;PLA;TPU;PLA;PLA;PETG;PLA;PETG
; support_interface_filament = 8
; config_block_end
";
        let f = read_material_facts(gcode);
        assert_eq!(f.slots.len(), 1);
        assert_eq!(f.slots[0].slot, 8);
        assert_eq!(f.effective_material, "PETG");
        assert_eq!(f.notice, MaterialNotice::None);
    }

    #[test]
    fn mixed_without_raft_mismatch_is_amber() {
        let gcode = "\
; filament: 1,6
; filament_type = PLA;PLA;TPU;PLA;PLA;PETG;PLA;PETG
; support_interface_filament = 0
; config_block_end
T0
T5
";
        let f = read_material_facts(gcode);
        assert_eq!(f.notice, MaterialNotice::Mixed);
        assert!(f.notice.is_warning());
        assert!(!f.notice.is_danger());
        assert_eq!(f.effective_material, "PLA");
    }

    #[test]
    fn tool_slots_are_fallback_when_header_list_is_absent() {
        let gcode = "; filament_type = PLA;PETG\n; config_block_end\nT1\nT1\nT0\n";
        let f = read_material_facts(gcode);
        assert_eq!(f.slots.len(), 2);
        assert_eq!(f.slots[0].slot, 1);
        assert_eq!(f.slots[1].material_type, "PETG");
        assert_eq!(f.notice, MaterialNotice::Mixed);
    }

    #[test]
    fn wire_names_are_camel_case_for_the_client() {
        let f = read_material_facts(
            "; filament: 1,8\n; filament_type = PLA;PETG\n; support_interface_filament = 8\n; config_block_end\n",
        );
        let json = serde_json::to_value(&f).unwrap();
        assert!(json.get("bodySlot").is_some());
        assert!(json.get("interfaceSlot").is_some());
        assert!(json.get("effectiveMaterial").is_some());
        assert!(json["slots"][0].get("materialType").is_some());
        assert!(json["slots"][0].get("profileName").is_some());
    }

    #[test]
    fn unknown_facts_do_not_warn() {
        let f = read_material_facts("; BambuStudio 02.09.02.65\n; config_block_end\nG1 X1\n");
        assert_eq!(f, MaterialFacts::default());
    }

    #[test]
    fn contact_region_only_clears_the_notice_but_keeps_slots() {
        let mut f = read_material_facts(MIXED);
        assert_eq!(f.notice, MaterialNotice::RaftMismatch);
        f.clear_material_notice(true);
        assert_eq!(f.notice, MaterialNotice::None);
        assert_eq!(f.slots.len(), 4);
        assert_eq!(f.interface_slot, Some(8));
        assert_eq!(f.body_slot, Some(1));

        let mut mixed = read_material_facts(
            "; filament: 1,2\n; filament_type = PETG;PETG\n; support_interface_filament = 0\n; config_block_end\n",
        );
        assert_eq!(mixed.notice, MaterialNotice::Mixed);
        mixed.clear_material_notice(false);
        assert_eq!(mixed.notice, MaterialNotice::Mixed);
    }
}
