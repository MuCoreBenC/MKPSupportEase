//! 资产发布索引与 Tag 身份。
//!
//! 正式身份由 Git Tag 承担（`preset-v*` / `slicer-v*`），目录里的
//! [`crate::runtime::catalog::AssetRelease`] 只是客户端可读的索引副本。
//! 本模块负责：Tag 命名/解析、版本排序、索引增删（撤回不动 Tag）。

use std::cmp::Ordering;

use super::catalog::{AssetKind, AssetRelease, Compatibility, ReleaseStatus};

/// 软件 Tag 前缀。预设 Tag 绝不能与它混淆。
pub const APP_TAG_PREFIX: &str = "v";
/// MKP 预设 Tag 前缀
pub const MKP_TAG_PREFIX: &str = "preset-v";
/// 切片器预设 Tag 前缀
pub const SLICER_TAG_PREFIX: &str = "slicer-v";

/// 由资产与版本生成正式 Tag 名。
pub fn tag_of(kind: AssetKind, version: &str) -> String {
    let prefix = match kind {
        AssetKind::Mkp => MKP_TAG_PREFIX,
        AssetKind::Slicer => SLICER_TAG_PREFIX,
    };
    format!("{prefix}{version}")
}

/// 校验 Tag 是否为合法预设 Tag（且不是软件 Tag）。
pub fn is_preset_tag(tag: &str) -> bool {
    tag.starts_with(MKP_TAG_PREFIX) || tag.starts_with(SLICER_TAG_PREFIX)
}

/// 解析 MKP 版本 `0.19.1.8` → (基准 `0.19.1`, 系列序号 `8`)。
/// 第四段是预设发布序号，不是 SemVer 的补丁位。
pub fn parse_mkp_version(version: &str) -> Option<(&str, u64)> {
    let mut parts = version.split('.');
    let a = parts.next()?;
    let b = parts.next()?;
    let c = parts.next()?;
    let d = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if [a, b, c, d].iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let serial = d.parse::<u64>().ok()?;
    Some((&version[..a.len() + b.len() + c.len() + 2], serial))
}

/// 切片器版本 `3` → 序号。
pub fn parse_slicer_version(version: &str) -> Option<u64> {
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    version.parse().ok()
}

/// 同一资产内的版本先后：基准版本按 SemVer 数值比较，再比系列序号。
/// 只用于从兼容候选里挑最新，不参与"谁更新客户端"的判定。
pub fn compare_version(kind: AssetKind, a: &str, b: &str) -> Ordering {
    match kind {
        AssetKind::Slicer => match (parse_slicer_version(a), parse_slicer_version(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.cmp(b),
        },
        AssetKind::Mkp => match (parse_mkp_version(a), parse_mkp_version(b)) {
            (Some((ba, sa)), Some((bb, sb))) => {
                let segs = |s: &str| {
                    s.split('.')
                        .map(|p| p.parse::<u64>().unwrap_or(0))
                        .collect::<Vec<_>>()
                };
                segs(ba).cmp(&segs(bb)).then_with(|| sa.cmp(&sb))
            }
            _ => a.cmp(b),
        },
    }
}

/// 在候选里选最新的 active 版本（不判兼容；兼容过滤由 `resolver` 先做）。
pub fn newest_active<'a>(
    releases: &'a [AssetRelease],
    kind: AssetKind,
    asset_key: &str,
    channel_filter: impl Fn(&AssetRelease) -> bool,
) -> Option<&'a AssetRelease> {
    releases
        .iter()
        .filter(|r| {
            r.asset_kind == kind
                && r.asset_key == asset_key
                && r.status == ReleaseStatus::Active
                && channel_filter(r)
        })
        .max_by(|a, b| compare_version(kind, &a.version, &b.version))
}

/// 构造一条发布索引条目。发布事务生成 Tag 后调用它写进目录。
#[allow(clippy::too_many_arguments)]
pub fn make_release(
    kind: AssetKind,
    asset_key: impl Into<String>,
    version: impl Into<String>,
    tag: impl Into<String>,
    commit_sha: impl Into<String>,
    sha256: impl Into<String>,
    published_at: impl Into<String>,
    base_client_version: Option<String>,
    compatibility: Option<Compatibility>,
) -> AssetRelease {
    AssetRelease {
        asset_kind: kind,
        asset_key: asset_key.into(),
        tag: tag.into(),
        commit_sha: commit_sha.into(),
        version: version.into(),
        base_client_version,
        compatibility,
        sha256: sha256.into(),
        status: ReleaseStatus::Active,
        published_at: published_at.into(),
    }
}

/// 把一条发布索引标为撤回。Tag 保留，只改索引状态。
pub fn withdraw(releases: &mut [AssetRelease], tag: &str) -> bool {
    if let Some(r) = releases.iter_mut().find(|r| r.tag == tag) {
        r.status = ReleaseStatus::Withdrawn;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names_are_separate_from_app_tags() {
        assert_eq!(tag_of(AssetKind::Mkp, "0.19.1.8"), "preset-v0.19.1.8");
        assert_eq!(tag_of(AssetKind::Slicer, "3"), "slicer-v3");
        assert!(is_preset_tag("preset-v0.19.1.0"));
        assert!(is_preset_tag("slicer-v2"));
        assert!(!is_preset_tag("v0.19.1"));
    }

    #[test]
    fn mkp_version_parses_series_and_base() {
        assert_eq!(parse_mkp_version("0.19.1.8"), Some(("0.19.1", 8)));
        assert_eq!(parse_mkp_version("0.21.1.0"), Some(("0.21.1", 0)));
        assert_eq!(parse_mkp_version("0.19.1"), None);
        assert_eq!(parse_mkp_version("0.19.1.x"), None);
    }

    #[test]
    fn newest_prefers_higher_base_then_series() {
        let mkp = |v: &str| {
            make_release(
                AssetKind::Mkp,
                "A1",
                v,
                tag_of(AssetKind::Mkp, v),
                "sha",
                "digest",
                "2026-01-01T00:00:00Z",
                parse_mkp_version(v).map(|(b, _)| b.to_owned()),
                None,
            )
        };
        let releases = vec![mkp("0.19.1.8"), mkp("0.21.1.0"), mkp("0.19.1.3")];
        let newest = newest_active(&releases, AssetKind::Mkp, "A1", |_| true).unwrap();
        assert_eq!(newest.version, "0.21.1.0");
    }

    #[test]
    fn withdrawals_are_hidden_but_kept() {
        let mut releases = vec![make_release(
            AssetKind::Slicer,
            "core",
            "3",
            "slicer-v3",
            "sha",
            "digest",
            "2026-01-01T00:00:00Z",
            None,
            None,
        )];
        assert!(withdraw(&mut releases, "slicer-v3"));
        assert_eq!(releases[0].status, ReleaseStatus::Withdrawn);
        assert!(newest_active(&releases, AssetKind::Slicer, "core", |_| true).is_none());
    }
}
