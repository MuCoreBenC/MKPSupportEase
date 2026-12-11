//! 构建期唯一数据空间选择（M0）。
//!
//! `production` / `development` / `testing` 是**数据空间名**，不是资产身份，
//! 也不参与兼容规则（见 docs/PRESET-DATA-SPACES-SPEC.md §1.2、§5）。
//! 本模块只暴露构建期选中的空间与源地址，不做任何路由判断。

/// 当前构建使用的数据空间（由 `build.rs::select_data_space()` 注入）。
pub const SPACE: &str = match option_env!("MKPSE_DATA_SPACE") {
    Some(s) => s,
    None => "unconfigured",
};

/// 当前构建选中的 GitHub 源地址（可能是 None：构建时没配 bootstrap）。
pub fn preset_source() -> Option<&'static str> {
    option_env!("MKPSE_PRESET_SOURCE")
}

/// 当前构建选中的 Gitee 源地址。
pub fn gitee_source() -> Option<&'static str> {
    option_env!("MKPSE_PRESET_SOURCE_GITEE")
}

/// 源地址是否指向当前空间（M0 验收用；不参与运行时路由）。
pub fn source_matches_space(url: &str) -> bool {
    let needle = format!("preset-data/{SPACE}/delivery/source.json");
    url.contains(&needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_is_one_of_three() {
        assert!(matches!(SPACE, "production" | "development" | "testing" | "unconfigured"));
    }

    #[test]
    fn source_matcher_checks_space_fragment() {
        assert!(source_matches_space(&format!("https://x/main/preset-data/{SPACE}/delivery/source.json")));
        assert!(!source_matches_space("https://x/main/presets/delivery/source.json"));
    }
}
