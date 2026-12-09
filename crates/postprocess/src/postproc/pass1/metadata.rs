//! G-code 元数据单行提取（对照 gcodebiz/metadata.go 的 FilamentTypeFromLine）。

/// 从 `; filament_type = PLA;PETG` 类注释里取全串，逐槽保留并大写。
/// 兼容 `= PLA` / `=PLA` / `= "PLA"` 写法；不匹配返回空表。
pub(crate) fn filament_types_from_line(line: &str) -> Vec<String> {
    let Some(idx) = line.find("; filament_type") else {
        return Vec::new();
    };
    let mut rest = line[idx + "; filament_type".len()..].trim();
    if !rest.starts_with('=') {
        return Vec::new();
    }
    rest = rest[1..].trim().trim_matches('"');
    rest.split([';', ','])
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filament_type_formats() {
        assert_eq!(
            filament_types_from_line("; filament_type = PLA"),
            vec!["PLA"]
        );
        assert_eq!(filament_types_from_line("; filament_type=PLA"), vec!["PLA"]);
        assert_eq!(
            filament_types_from_line("; filament_type = \"PLA\""),
            vec!["PLA"]
        );
        assert_eq!(
            filament_types_from_line("; filament_type = pla"),
            vec!["PLA"]
        );
        assert!(filament_types_from_line("; other = PLA").is_empty());
        assert!(filament_types_from_line("; filament_type =").is_empty());
    }

    #[test]
    fn keeps_every_slot() {
        assert_eq!(
            filament_types_from_line("; filament_type = PLA;petg;ABS"),
            vec!["PLA", "PETG", "ABS"]
        );
    }
}
