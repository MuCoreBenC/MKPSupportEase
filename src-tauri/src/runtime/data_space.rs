//! 构建期唯一数据空间选择 + 运行时源覆盖校验（M0）。
//!
//! `production` / `development` / `testing` 是**数据空间名**，不是资产身份，
//! 也不参与兼容规则（见 docs/PRESET-DATA-SPACES-SPEC.md §1.2、§5）。
//! 本模块暴露构建期选中的空间、源地址，并对运行时覆盖做**失败关闭**校验：
//! 覆盖 URL 必须解析为 owner/repo/branch/path 四段并与当前空间的 GitHub
//! 或 Gitee 身份完全一致，否则拒绝（不回退 bootstrap、不回退内置源）。

/// 当前构建使用的数据空间（由 `build.rs::select_data_space()` 注入）。
pub const SPACE: &str = match option_env!("MKPSE_DATA_SPACE") {
    Some(s) => s,
    None => "unconfigured",
};

/// 当前构建选中的 GitHub 源地址。
pub fn preset_source() -> Option<&'static str> {
    option_env!("MKPSE_PRESET_SOURCE")
}

/// 当前构建选中的 Gitee 源地址。
pub fn gitee_source() -> Option<&'static str> {
    option_env!("MKPSE_PRESET_SOURCE_GITEE")
}

/// build.rs 刻入的两份身份：`gh_owner|gh_repo|gh_branch|gh_path,gt_...`。
const SPACE_IDS: Option<&str> = option_env!("MKPSE_SPACE_IDS");

fn expected_ids() -> Vec<(String, String, String, String)> {
    let Some(raw) = SPACE_IDS else { return vec![] };
    raw.split(',')
        .filter_map(|part| {
            let v: Vec<&str> = part.split('|').collect();
            if v.len() == 4 && v.iter().all(|s| !s.is_empty()) {
                Some((
                    v[0].to_owned(),
                    v[1].to_owned(),
                    v[2].to_owned(),
                    v[3].to_owned(),
                ))
            } else {
                None
            }
        })
        .collect()
}

/// 把 raw URL 解析为四段身份。分支可含 `/`，用 path 后缀反推。
fn parse_url(url: &str) -> Option<(String, String, String, String)> {
    let url = url.trim_end_matches('/');
    let at = url.find("preset-data/")?;
    let path = &url[at..];
    if !path.ends_with("/delivery/source.json") {
        return None;
    }
    let suffix = format!("/{path}");
    if let Some(v) = url.strip_prefix("https://raw.githubusercontent.com/") {
        /* github: <owner>/<repo>/<branch>/<path> */
        let mut it = v.splitn(3, '/');
        let owner = it.next()?;
        let repo = it.next()?;
        let tail = it.next()?;
        if !tail.ends_with(&suffix) {
            return None;
        }
        let branch = &tail[..tail.len() - suffix.len()];
        if branch.is_empty() {
            return None;
        }
        Some((owner.into(), repo.into(), branch.into(), path.into()))
    } else if let Some(v) = url.strip_prefix("https://gitee.com/") {
        /* gitee: <owner>/<repo>/raw/<branch>/<path> —— branch 可含 '/'，先切 /raw/ */
        let (head, tail) = v.split_once("/raw/")?;
        let mut owners = head.split('/');
        let owner = owners.next()?;
        let repo = owners.next()?;
        if owners.next().is_some() {
            return None;
        }
        if !tail.ends_with(&suffix) {
            return None;
        }
        let branch = &tail[..tail.len() - suffix.len()];
        if branch.is_empty() {
            return None;
        }
        Some((owner.into(), repo.into(), branch.into(), path.into()))
    } else {
        None
    }
}

/// 运行时覆盖校验（失败关闭）：URL 必须完全匹配当前空间 GitHub 或 Gitee 身份之一。
/// 无法解析 / 仓库不符 / 分支不符 / 路径不符 / 构建未注入身份 ⇒ 全部拒绝。
pub fn validate_override(url: &str) -> Result<(), String> {
    let parsed = parse_url(url)
        .ok_or_else(|| format!("源 URL 无法解析为 owner/repo/branch/path 四段身份: {url}"))?;
    let ids = expected_ids();
    if ids.is_empty() {
        return Err("构建未注入数据空间身份（MKPSE_SPACE_IDS），拒绝源覆盖".into());
    }
    if ids.iter().any(|id| id == &parsed) {
        Ok(())
    } else {
        Err(format!(
            "源 URL 与当前数据空间 {SPACE} 不符（需 owner/repo/branch/path 全匹配）: {url}"
        ))
    }
}

/// 源地址是否指向当前空间（M0 验收用；不参与路由，只看路径片段）。
pub fn source_matches_space(url: &str) -> bool {
    let needle = format!("preset-data/{SPACE}/delivery/source.json");
    url.contains(&needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_is_one_of_three() {
        assert!(matches!(
            SPACE,
            "production" | "development" | "testing" | "unconfigured"
        ));
    }

    #[test]
    fn source_matcher_checks_space_fragment() {
        assert!(source_matches_space(&format!(
            "https://x/main/preset-data/{SPACE}/delivery/source.json"
        )));
        assert!(!source_matches_space(
            "https://x/main/presets/delivery/source.json"
        ));
    }

    #[test]
    fn parses_github_branch_with_slash() {
        let id = parse_url("https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/feat/preset-versioning-rework/preset-data/development/delivery/source.json").unwrap();
        assert_eq!(id.2, "feat/preset-versioning-rework");
        assert_eq!(id.3, "preset-data/development/delivery/source.json");
    }

    #[test]
    fn parses_gitee_raw_shape() {
        let id = parse_url("https://gitee.com/MuCoreBenC/MKPSupportEase/raw/testing/preset-data/testing/delivery/source.json").unwrap();
        assert_eq!(id.2, "testing");
    }

    #[test]
    fn unparsable_url_is_rejected() {
        assert!(parse_url("http://127.0.0.1:8787/").is_none());
        assert!(parse_url("https://example.com/foo/preset-data/x/delivery/source.json").is_none());
        assert!(validate_override("http://127.0.0.1:8787/").is_err());
    }

    #[test]
    fn override_validation_uses_same_four_part_identity() {
        /* 当前构建空间的身份由 build.rs 刻入；取内置源之一做"正确 URL"样本。 */
        let builtin = [preset_source(), gitee_source()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        if builtin.is_empty() {
            return; // 构建未注入身份时，validate_override 必然拒绝（上面已测）
        }
        for url in builtin {
            assert!(
                validate_override(url).is_ok(),
                "内置源应通过自身空间校验: {url}"
            );
            let id = parse_url(url).expect("内置源必须可解析");
            let bad_owner = format!(
                "https://raw.githubusercontent.com/evil/{}/{}/{}",
                id.1, id.2, id.3
            );
            assert!(validate_override(&bad_owner).is_err(), "错 owner 必须拒绝");
            let bad_path = format!("https://raw.githubusercontent.com/{}/{}/main/preset-data/production/delivery/source.json",
                id.0, id.1);
            if id.2 != "main" || id.3 != "preset-data/production/delivery/source.json" {
                assert!(validate_override(&bad_path).is_err(), "错分支/路径必须拒绝");
            }
        }
    }
}
