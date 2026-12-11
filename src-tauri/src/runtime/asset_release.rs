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
    if [a, b, c, d]
        .iter()
        .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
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

/// 从客户端版本串里取 `major.minor.patch` 基准（去 `-preview.N` 等后缀）。
fn base_of(client: &str) -> String {
    let core = client.split('-').next().unwrap_or(client);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() >= 3 {
        format!("{}.{}.{}", parts[0], parts[1], parts[2])
    } else {
        core.to_owned()
    }
}

/// 计算下一代的系列序号：沿用同基准已有版本的最大第四段 +1，没有则从 0 起。
fn next_series(existing: &[AssetRelease], kind: AssetKind, key: &str, base: &str) -> u64 {
    existing
        .iter()
        .filter(|r| r.asset_kind == kind && r.asset_key == key)
        .filter_map(|r| parse_mkp_version(&r.version))
        .filter(|(b, _)| *b == base)
        .map(|(_, n)| n)
        .max()
        .map_or(0, |n| n + 1)
}

/// 发布定稿时，按 catalog 现有的交付文件与兼容规则构造完整发布索引。
///
/// - MKP：每条 `kind == "mkp_preset"` 的文件一条，版本 `<base>.<series>`，
///   base 取 `min_client_version` 的 major.minor.patch，series 沿用已有索引递增；
///   `commit_sha` 用**父提交**语义（与发布账本一致），Tag 在 commit 后创建。
/// - 切片器：每条可下载的 `bbs_config` 一条，序号从已有 `slicer-vN` 递增。
///
/// 兼容性声明取自目录侧的 `compatibility_rules` 第一条（当前结构代次只有一条），
/// 不另造真值。
pub fn build_releases_for_publish(
    catalog: &super::catalog::Catalog,
    commit_sha: &str,
    published_at: &str,
) -> Vec<AssetRelease> {
    use super::catalog::{AssetKind, CatalogFile};

    let base = catalog
        .min_client_version
        .as_deref()
        .map(base_of)
        .unwrap_or_else(|| "0.0.0".to_owned());
    /* 兼容性必须取**当前目录结构签名**对应的那一条规则，不能取 first()：
    规则表按签名登记多代，first() 会拿 gen1 的声明去标记 gen2 的发布。 */
    let compat = catalog
        .compatibility_rules
        .iter()
        .find(|r| r.signature == catalog.structure_signature)
        .map(|r| super::catalog::Compatibility {
            schema_version: r.schema_version,
            required_capabilities: r.required_capabilities.clone(),
            client_version_hint: catalog.min_client_version.clone(),
        });
    let mut out = catalog.asset_releases.clone();

    let mkp_files: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| f.kind == super::catalog::kind::PRESET)
        .collect();
    for f in mkp_files {
        let key = format!("{}/{}", f.machine_id, f.version_id);
        let series = next_series(&out, AssetKind::Mkp, &key, &base);
        let version = format!("{base}.{series}");
        let tag = tag_of(AssetKind::Mkp, &version);
        if out.iter().any(|r| r.tag == tag) {
            continue;
        }
        out.push(make_release(
            AssetKind::Mkp,
            key,
            version,
            tag,
            commit_sha,
            f.sha256.clone().unwrap_or_default(),
            published_at,
            Some(base.clone()),
            compat.clone(),
        ));
    }

    let slicers: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| f.kind == super::catalog::kind::BBS_CONFIG)
        .collect();
    for f in slicers {
        let key = f.machine_id.clone();
        let next = out
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Slicer && r.asset_key == key)
            .filter_map(|r| parse_slicer_version(&r.version))
            .max()
            .map_or(1, |n| n + 1);
        let version = next.to_string();
        let tag = tag_of(AssetKind::Slicer, &version);
        if out.iter().any(|r| r.tag == tag) {
            continue;
        }
        out.push(make_release(
            AssetKind::Slicer,
            key,
            version,
            tag,
            commit_sha,
            f.sha256.clone().unwrap_or_default(),
            published_at,
            None,
            None,
        ));
    }
    out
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
    fn publish_index_is_built_from_catalog_files() {
        use crate::runtime::catalog::{self, Catalog, CatalogFile, CompatibilityRule};

        let c = Catalog {
            min_client_version: Some("0.0.6-preview.2".to_owned()),
            structure_signature: "2242174c52e8a9b6".to_owned(),
            compatibility_rules: vec![
                CompatibilityRule {
                    /* gen1 放在第一条：若实现取 first()，下面 schema_version 断言会拿到 1 而红。 */
                    signature: "cb1080919d39b2bd".to_owned(),
                    schema_version: 1,
                    required_capabilities: vec![],
                    min_client: "0.0.1".to_owned(),
                    note: String::new(),
                },
                CompatibilityRule {
                    signature: "2242174c52e8a9b6".to_owned(),
                    schema_version: 2,
                    required_capabilities: vec!["preset.flow-ratio".to_owned()],
                    min_client: "0.0.6".to_owned(),
                    note: String::new(),
                },
            ],
            files: vec![
                CatalogFile {
                    kind: catalog::kind::PRESET.to_owned(),
                    file_name: "A1_MINI-fast.toml".to_owned(),
                    path: "delivery/mkp/presets/A1_MINI-fast.toml".to_owned(),
                    machine_id: "A1_MINI".to_owned(),
                    version_id: "fast".to_owned(),
                    sha256: Some("abc".to_owned()),
                    size: Some(10),
                },
                CatalogFile {
                    kind: catalog::kind::BBS_CONFIG.to_owned(),
                    file_name: "core.json".to_owned(),
                    path: "assets/bbs/core.json".to_owned(),
                    machine_id: "core".to_owned(),
                    version_id: String::new(),
                    sha256: Some("def".to_owned()),
                    size: Some(20),
                },
            ],
            ..Default::default()
        };

        let out = build_releases_for_publish(&c, "parent-sha", "2026-12-10T00:00:00Z");
        let mkp = out.iter().find(|r| r.asset_kind == AssetKind::Mkp).unwrap();
        assert_eq!(mkp.version, "0.0.6.0");
        assert_eq!(mkp.tag, "preset-v0.0.6.0");
        assert_eq!(mkp.commit_sha, "parent-sha");
        assert_eq!(mkp.base_client_version.as_deref(), Some("0.0.6"));
        assert_eq!(mkp.compatibility.as_ref().unwrap().schema_version, 2);
        let slicer = out
            .iter()
            .find(|r| r.asset_kind == AssetKind::Slicer)
            .unwrap();
        assert_eq!(slicer.version, "1");
        assert_eq!(slicer.tag, "slicer-v1");
        assert!(slicer.compatibility.is_none());
    }

    #[test]
    fn second_publish_bumps_series_and_revision_tracks_index() {
        use crate::runtime::catalog::{self, Catalog, CatalogFile};

        let f = CatalogFile {
            kind: catalog::kind::PRESET.to_owned(),
            file_name: "A1_MINI-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1_MINI-fast.toml".to_owned(),
            machine_id: "A1_MINI".to_owned(),
            version_id: "fast".to_owned(),
            sha256: Some("abc".to_owned()),
            size: Some(10),
        };
        let mut c = Catalog {
            min_client_version: Some("0.0.6".to_owned()),
            files: vec![f],
            ..Default::default()
        };
        let first = build_releases_for_publish(&c, "sha1", "t1");
        c.asset_releases = first.clone();
        c.files[0].sha256 = Some("new-bytes".to_owned());
        let second = build_releases_for_publish(&c, "sha2", "t2");
        let newer = second.iter().find(|r| r.tag == "preset-v0.0.6.1").unwrap();
        assert_eq!(newer.version, "0.0.6.1", "同基准第二次发布系列序号 +1");
        assert_eq!(newer.sha256, "new-bytes");
        assert!(
            second.iter().any(|r| r.tag == "preset-v0.0.6.0"),
            "旧版本保留在索引里"
        );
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
