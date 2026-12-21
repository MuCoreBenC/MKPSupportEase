//! 资产发布索引与 Tag 身份。
//!
//! 身份由五类发布标识承担：MKP 正式 `preset-v*`、MKP 开发 `dev-rev-<完整 SHA>`、
//! MKP 测试 `test-preset-v*`、切片器正式 `slicer-YYYYMMDD`、切片器测试
//! `test-slicer-YYYYMMDD`。目录里的 [`crate::runtime::catalog::AssetRelease`]
//! 只是客户端可读的索引副本。本模块负责：Tag 命名/解析、身份判定、版本排序、
//! 索引增删（撤回不动 Tag）。

use std::cmp::Ordering;

use super::catalog::{AssetKind, AssetRelease, Compatibility, ReleaseStatus};

/// 软件 Tag 前缀。预设 Tag 绝不能与它混淆。
pub const APP_TAG_PREFIX: &str = "v";
/// MKP 预设正式 Tag 前缀
pub const MKP_TAG_PREFIX: &str = "preset-v";
/// MKP 预设测试 Tag 前缀
pub const TEST_MKP_TAG_PREFIX: &str = "test-preset-v";
/// 切片器预设正式 Tag 前缀
pub const SLICER_TAG_PREFIX: &str = "slicer-";
/// 切片器预设测试 Tag 前缀
pub const TEST_SLICER_TAG_PREFIX: &str = "test-slicer-";
/// 开发快照身份前缀；后面必须跟完整 commit SHA。
pub const DEV_REV_PREFIX: &str = "dev-rev-";

/// 发布身份。五类严格隔离，禁止在调用处用字符串前缀自行判断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseIdentity {
    MkpFormal {
        tag: String,
        version: String,
    },
    MkpDev {
        tag: String,
        commit_sha: String,
    },
    MkpTest {
        tag: String,
        version: String,
    },
    SlicerFormal {
        tag: String,
        date: String,
        revision: Option<u32>,
    },
    SlicerTest {
        tag: String,
        date: String,
        revision: Option<u32>,
    },
}

impl ReleaseIdentity {
    /// 稳定类型词，写进来源记录与 DTO。
    pub fn kind(&self) -> &'static str {
        match self {
            Self::MkpFormal { .. } => "mkp-formal",
            Self::MkpDev { .. } => "mkp-dev",
            Self::MkpTest { .. } => "mkp-test",
            Self::SlicerFormal { .. } => "slicer-formal",
            Self::SlicerTest { .. } => "slicer-test",
        }
    }

    /// 完整身份字符串（正式/测试为 Tag，开发为 `dev-rev-<完整 SHA>`）。
    pub fn tag(&self) -> &str {
        match self {
            Self::MkpFormal { tag, .. }
            | Self::MkpDev { tag, .. }
            | Self::MkpTest { tag, .. }
            | Self::SlicerFormal { tag, .. }
            | Self::SlicerTest { tag, .. } => tag,
        }
    }

    /// 排序/展示用版本号。开发快照取短 SHA。
    pub fn version(&self) -> String {
        match self {
            Self::MkpFormal { version, .. } | Self::MkpTest { version, .. } => version.clone(),
            Self::MkpDev { commit_sha, .. } => short_sha(commit_sha),
            Self::SlicerFormal { date, revision, .. } | Self::SlicerTest { date, revision, .. } => {
                match revision {
                    Some(n) => format!("{date}.{n}"),
                    None => date.clone(),
                }
            }
        }
    }

    /// 是否有实际发布时间。开发快照没有发布 Tag，发布时间不适用。
    pub fn has_published_at(&self) -> bool {
        !matches!(self, Self::MkpDev { .. })
    }
}

/// 完整 commit SHA 的展示形式（仅前 7 位，用于 UI）。
pub fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// 跨资产种类比较版本串：语义版本优先于旧日期版本；旧日期之间按日期/修订号。
/// 用于历史列表与目录 Tag 取最新。
pub fn compare_versions_any(a: &str, b: &str) -> Ordering {
    if let Some(ord) = compare_semantic(a, b) {
        return ord;
    }
    match (
        parse_mkp_version(a).is_some(),
        parse_mkp_version(b).is_some(),
    ) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => match (parse_slicer_version(a), parse_slicer_version(b)) {
            (Some((da, ra)), Some((db, rb))) => da
                .cmp(&db)
                .then_with(|| ra.unwrap_or(1).cmp(&rb.unwrap_or(1))),
            _ => a.cmp(b),
        },
    }
}

/// 由资产与版本生成正式 Tag 名。
pub fn tag_of(kind: AssetKind, version: &str) -> String {
    match kind {
        AssetKind::Mkp => format!("{MKP_TAG_PREFIX}{version}"),
        /* 切片器正式身份始终是日期版本 `slicer-YYYYMMDD[.N]`；不生成语义版本。 */
        AssetKind::Slicer => format!("{SLICER_TAG_PREFIX}{version}"),
    }
}

/// 由开发快照的完整 commit SHA 生成身份。
pub fn dev_rev_tag(commit_sha: &str) -> String {
    format!("{DEV_REV_PREFIX}{commit_sha}")
}

/// 一份预设资产的**内容身份**。
///
/// `path` / `fileName` 只是落点；同一路径换发布、换字节后不该继承旧账。
/// contentId 故意做成不透明字符串，前端只保存与比较，不解析语义。
pub fn content_id(
    kind: crate::runtime::catalog::AssetKind,
    asset_key: &str,
    tag: &str,
    sha256: &str,
) -> String {
    let kind = match kind {
        crate::runtime::catalog::AssetKind::Mkp => "mkp",
        crate::runtime::catalog::AssetKind::Slicer => "slicer",
    };
    format!("{kind}/{asset_key}/{tag}/{sha256}")
}

/// 校验 Tag 是否为合法预设 Tag（含测试变体，排除开发快照与软件 Tag）。
/// 严格走解析，不用前缀宽松匹配：`slicer-v2` 不是合法新身份。
pub fn is_preset_tag(tag: &str) -> bool {
    matches!(
        parse_identity(tag),
        Some(
            ReleaseIdentity::MkpFormal { .. }
                | ReleaseIdentity::MkpTest { .. }
                | ReleaseIdentity::SlicerFormal { .. }
                | ReleaseIdentity::SlicerTest { .. }
        )
    )
}

/// 解析任意身份字符串（Tag 或开发快照 ID），严格隔离五类。
pub fn parse_identity(raw: &str) -> Option<ReleaseIdentity> {
    if let Some(sha) = raw.strip_prefix(DEV_REV_PREFIX) {
        if is_full_sha(sha) {
            return Some(ReleaseIdentity::MkpDev {
                tag: raw.to_owned(),
                commit_sha: sha.to_owned(),
            });
        }
        return None;
    }
    if let Some(v) = raw.strip_prefix(TEST_MKP_TAG_PREFIX) {
        if parse_mkp_version(v).is_some() {
            return Some(ReleaseIdentity::MkpTest {
                tag: raw.to_owned(),
                version: v.to_owned(),
            });
        }
        return None;
    }
    if let Some(v) = raw.strip_prefix(MKP_TAG_PREFIX) {
        if parse_mkp_version(v).is_some() {
            return Some(ReleaseIdentity::MkpFormal {
                tag: raw.to_owned(),
                version: v.to_owned(),
            });
        }
        return None;
    }
    if let Some(v) = raw.strip_prefix(TEST_SLICER_TAG_PREFIX) {
        let (date, rev) = parse_slicer_version(v)?;
        return Some(ReleaseIdentity::SlicerTest {
            tag: raw.to_owned(),
            date,
            revision: rev,
        });
    }
    if let Some(v) = raw.strip_prefix(SLICER_TAG_PREFIX) {
        let (date, rev) = parse_slicer_version(v)?;
        return Some(ReleaseIdentity::SlicerFormal {
            tag: raw.to_owned(),
            date,
            revision: rev,
        });
    }
    None
}

/// 完整 commit SHA：40 或 64 位十六进制。短 SHA 只用于展示，不通过校验。
pub fn is_full_sha(sha: &str) -> bool {
    (sha.len() == 40 || sha.len() == 64) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 解析 MKP 版本 `0.19.1.8` → (基准 `0.19.1`, 系列序号 `8`)。
/// 第四段是预设发布序号，不是 SemVer 的补丁位。
///
/// 只认四段：三段是旧式 Tag，不在版本语义里；需要按末段比大小的地方由调用方
/// 自己退到 `tail_num`（见 `local.rs` 的 `forward`），不污染这里。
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

/// 切片器版本 `20261211` 或 `20261211.2` →（日期 `YYYYMMDD`，同日修订号）。
/// 日期是发布身份，修订号只在同日内容确实变化时追加。
pub fn parse_slicer_version(version: &str) -> Option<(String, Option<u32>)> {
    let (date, rev) = match version.split_once('.') {
        Some((d, r)) => {
            if r.is_empty() || !r.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (d, Some(r.parse::<u32>().ok()?))
        }
        None => (version, None),
    };
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let month: u32 = date[4..6].parse().ok()?;
    let day: u32 = date[6..8].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((date.to_owned(), rev))
}

/// 从发布时间戳取 `YYYYMMDD`。取不到就不编造身份。
pub fn date_of_published_at(published_at: &str) -> Option<String> {
    let date = published_at.get(..10)?;
    if date.len() != 10
        || date.as_bytes()[4] != b'-'
        || date.as_bytes()[7] != b'-'
        || !date[..4].bytes().all(|b| b.is_ascii_digit())
        || !date[5..7].bytes().all(|b| b.is_ascii_digit())
        || !date[8..10].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(format!("{}{}{}", &date[..4], &date[5..7], &date[8..10]))
}

fn compare_semantic(a: &str, b: &str) -> Option<Ordering> {
    let (ba, sa) = parse_mkp_version(a)?;
    let (bb, sb) = parse_mkp_version(b)?;
    let segs = |s: &str| {
        s.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    Some(segs(ba).cmp(&segs(bb)).then_with(|| sa.cmp(&sb)))
}

/// 版本先后：语义版本 `0.0.20.x` / 旧 `0.0.6.x` 按 SemVer + 第四段序号；
/// 切片器旧日期版本（`20261218[.N]`）保留自己的顺序，但新语义版本排在其前。
pub fn compare_version(kind: AssetKind, a: &str, b: &str) -> Ordering {
    match kind {
        AssetKind::Slicer => match (parse_slicer_version(a), parse_slicer_version(b)) {
            (Some((da, ra)), Some((db, rb))) => da
                .cmp(&db)
                .then_with(|| ra.unwrap_or(1).cmp(&rb.unwrap_or(1))),
            _ => a.cmp(b),
        },
        AssetKind::Mkp => compare_semantic(a, b).unwrap_or_else(|| a.cmp(b)),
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
        field_manifest: None,
        source_path: None,
        size: None,
        target_client_versions: Vec::new(),
        content_kind: String::new(),
        required_fields: Vec::new(),
        status: ReleaseStatus::Active,
        published_at: published_at.into(),
        client_version_range: None,
        required_structure_signature: None,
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

/// **新版本体系的发布基准**：当前客户端版本的 `major.minor.patch`（如 `0.0.20`）。
/// 与 `catalog.minClientVersion`（结构兼容下限）彻底分开。
pub fn current_release_base() -> String {
    base_of(super::structure::APP_VERSION)
}

/// MKP 下一代的系列序号：**只统计 MKP 资产**在同基准内的最大第四段 +1。
/// 切片器不参与这个计数，MKP 与切片器彻底独立。
fn next_series_for_base(existing: &[AssetRelease], base: &str) -> u64 {
    existing
        .iter()
        .filter(|r| r.asset_kind == AssetKind::Mkp)
        .filter_map(|r| parse_mkp_version(&r.version))
        .filter(|(b, _)| *b == base)
        .map(|(_, n)| n)
        .max()
        .map_or(0, |n| n + 1)
}

/// 切片器同一天的下一个修订号：首条无后缀，第二条起 `.2`、`.3`。
/// 独立于 MKP 系列；跳过无法解析的非日期旧条目，不让它们把整个计数弄坏。
fn next_slicer_revision(existing: &[AssetRelease], date: &str) -> Option<u32> {
    let mut max_rev: Option<u32> = None;
    for r in existing
        .iter()
        .filter(|r| r.asset_kind == AssetKind::Slicer)
    {
        let Some((d, rev)) = parse_slicer_version(&r.version) else {
            continue;
        };
        if d == date {
            max_rev = Some(max_rev.map_or(1, |m: u32| m.max(rev.unwrap_or(1))));
        }
    }
    Some(max_rev.map_or(1, |n| n + 1))
}

/// 切片器内容去重：跨客户端版本基准/跨历史按内容 SHA 比较。
/// - 新条目按独立文件键（fileName）匹配；
/// - 旧的日期历史条目按机型键 `machine_id` + 相同 SHA 匹配，避免内容未变化时误造新版本。
fn slicer_has_same_content(
    existing: &[AssetRelease],
    file: &super::catalog::CatalogFile,
    key: &str,
    sha: &str,
) -> bool {
    if sha.is_empty() {
        return false;
    }
    existing.iter().any(|r| {
        r.asset_kind == AssetKind::Slicer
            && r.status != ReleaseStatus::Invalid
            && r.sha256 == sha
            && (r.asset_key == key || r.asset_key == file.machine_id)
    })
}

/// 取某资产在当前基准/系列里的内容去重检查：旧 `0.0.6.x` 与旧日期 Tag 不参与，
/// 这样新系列首次发布会为全部资产建立 `0.0.20.0` 基线（内容相同也不跳过）。
fn has_same_content_in_base_series(
    existing: &[AssetRelease],
    kind: AssetKind,
    key: &str,
    sha: &str,
    base: &str,
) -> bool {
    if sha.is_empty() {
        return false;
    }
    existing.iter().any(|r| {
        r.asset_kind == kind
            && r.asset_key == key
            && r.status != ReleaseStatus::Invalid
            && r.sha256 == sha
            && parse_mkp_version(&r.version).is_some_and(|(b, _)| b == base)
    })
}

/// **下一行级发布 Tag**：在当前客户端基准系列内，从已有 Tag 的最大第四段 +1；
/// 旧系列 Tag（如 `preset-v0.0.1.0` / `preset-v0.0.6.5`）不参与递增。
pub fn next_line_tag<'a>(existing_tags: impl IntoIterator<Item = &'a str>) -> String {
    let base = current_release_base();
    let mut max: Option<u64> = None;
    for tag in existing_tags {
        let core = tag.strip_prefix(MKP_TAG_PREFIX).unwrap_or(tag);
        if let Some((b, n)) = parse_mkp_version(core) {
            if b == base {
                max = Some(max.map_or(n, |m| m.max(n)));
            }
        }
    }
    let n = max.map_or(0, |m| m + 1);
    tag_of(AssetKind::Mkp, &format!("{base}.{n}"))
}

/// **本轮是否有 MKP 预设内容变化** —— 发布分类（参数类 / 资源类）的唯一机械判据。
///
/// 判据：`catalog.files` 里有任一 `mkp_preset` 文件的 sha 在当前基准系列的
/// `assetReleases` 中没出现过 ⇒ 参数类（要分配新 `preset-v{base}.{n}`）；
/// 否则只动了引导图 / 教程 / 资产 / 切片器配置等 ⇒ 资源类（不占预设批次号）。
pub fn mkp_content_changed(catalog: &super::catalog::Catalog) -> bool {
    !changed_mkp_files(catalog).is_empty()
}

/// 本轮需要盖新批次条目的 MKP 预设：`(assetKey, sha256)`（按目录里的文件顺序）。
pub fn changed_mkp_files(catalog: &super::catalog::Catalog) -> Vec<(String, String)> {
    let base = current_release_base();
    catalog
        .files
        .iter()
        .filter(|f| f.kind == super::catalog::kind::PRESET)
        .filter_map(|f| {
            let key = f.asset_key();
            let sha = f.sha256.clone().unwrap_or_default();
            if has_same_content_in_base_series(
                &catalog.asset_releases,
                AssetKind::Mkp,
                &key,
                &sha,
                &base,
            ) {
                return None;
            }
            Some((key, sha))
        })
        .collect()
}

/// 当前目录在下一轮发布中会用的 **MKP 批次版本**（供发布闸 / 发布事务定同一号）：
/// - 只有 MKP 内容需要生成新批次条目 ⇒ 返回下一个 `0.0.20.N`；
/// - MKP 没有内容变化（包括只改切片器）⇒ 返回当前基准系列已有的最新 MKP 版本（没有则 `None`）。
///
/// 切片器日期版本完全独立，不参与这里的批次版本决策。
pub fn next_batch_version(catalog: &super::catalog::Catalog) -> Option<String> {
    let base = current_release_base();
    if mkp_content_changed(catalog) {
        return Some(format!(
            "{base}.{}",
            next_series_for_base(&catalog.asset_releases, &base)
        ));
    }
    catalog
        .asset_releases
        .iter()
        .filter(|r| r.asset_kind == AssetKind::Mkp)
        .filter_map(|r| parse_mkp_version(&r.version))
        .filter(|(b, _)| *b == base)
        .map(|(_, n)| n)
        .max()
        .map(|n| format!("{base}.{n}"))
}

/// 同 Tag 不同内容的冲突检查。发布闸用它拒绝覆盖已发布身份。
pub fn tag_content_conflict<'a>(
    existing: &'a [AssetRelease],
    proposed: &AssetRelease,
) -> Option<&'a AssetRelease> {
    /* 新版本体系里同一批次多个资产共享同一个批次 Tag（`preset-v0.0.20.N`）：
     * 冲突只在「同一资产、同一 Tag、内容不同」时成立。 */
    existing.iter().find(|r| {
        r.tag == proposed.tag
            && r.asset_kind == proposed.asset_kind
            && r.asset_key == proposed.asset_key
            && r.sha256 != proposed.sha256
    })
}

/// 发布定稿时，按 catalog 现有的交付文件与兼容规则构造完整发布索引。
///
/// - **旧条目全部保留**（历史资产不删除/不覆盖，只移除未投入使用的 `slicer-v*` 试验条目）。
/// - **MKP**：基准 = [`current_release_base`]（当前客户端版本 core，如 `0.0.20`）；
///   同基准内按内容 SHA 去重，变化时只递增 MKP 自己的 `<base>.<series>`，Tag = `preset-v<version>`。
/// - **切片器**：完全独立；按自身文件（独立 `asset_key`）内容 SHA 与全部历史比较（跨客户端版本基准），
///   只有 SHA 变化时才生成 `slicer-YYYYMMDD[.N]` 日期版本；不跟随 MKP / APP_VERSION 递增，
///   同一天多次变化使用独立递增修订号 `.2`、`.3`。
///
/// 兼容性声明取自目录侧与当前结构签名对应的规则，不另造真值。
pub fn build_releases_for_publish(
    catalog: &super::catalog::Catalog,
    commit_sha: &str,
    published_at: &str,
) -> Vec<AssetRelease> {
    build_releases_for_publish_with_tag(catalog, commit_sha, published_at, None)
}

/// 与 [`build_releases_for_publish`] 同口径，但允许传入发布事务**已分配的批次 Tag**。
///
/// 发布链必须用它：`assigned_tag` 来自账本+目录统一规划（例如账本已到 `.2`、目录只到
/// `.1`，本次发布是 `.3`），catalog 的 `assetReleases` 必须使用同一个号，不能自己按
/// 目录 max+1 再算一遍（那样会落后 `号` 甚至覆盖旧批次）。
/// - 只接受严格大于现有 MKP 系列最大值的 `assigned_tag`；否则自动回退到当前 catalog
///   的下一个系列（永不覆盖、永不回退）。
pub fn build_releases_for_publish_with_tag(
    catalog: &super::catalog::Catalog,
    commit_sha: &str,
    published_at: &str,
    assigned_tag: Option<&str>,
) -> Vec<AssetRelease> {
    use super::catalog::{AssetKind, CatalogFile};

    let base = current_release_base();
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
    /* 清掉当前功能分支未投入使用、已被推翻的切片器语义版本试验记录；旧日期历史原样保留。 */
    out.retain(|r| !(r.asset_kind == AssetKind::Slicer && r.tag.starts_with("slicer-v")));

    let slicer_files: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| f.kind == super::catalog::kind::BBS_CONFIG)
        .collect();

    let changed_mkp = changed_mkp_files(catalog);
    if !changed_mkp.is_empty() {
        /* 优先用发布事务已分配的 Tag；但它必须严格大于现有系列最大值（防覆盖/防回退）。 */
        let max_series = next_series_for_base(&out, &base).saturating_sub(1);
        let assigned_version = assigned_tag
            .and_then(|t| t.strip_prefix(MKP_TAG_PREFIX))
            .filter(|v| parse_mkp_version(v).is_some_and(|(b, n)| b == base && n > max_series));
        let (version, tag) = match assigned_version {
            Some(v) => (v.to_owned(), tag_of(AssetKind::Mkp, v)),
            None => {
                let series = next_series_for_base(&out, &base);
                let version = format!("{base}.{series}");
                let tag = tag_of(AssetKind::Mkp, &version);
                (version, tag)
            }
        };
        for (key, sha) in changed_mkp {
            out.push(make_release(
                AssetKind::Mkp,
                key,
                version.clone(),
                tag.clone(),
                commit_sha,
                sha,
                published_at,
                Some(base.clone()),
                compat.clone(),
            ));
        }
    }

    let changed_slicer: Vec<(String, String)> = slicer_files
        .iter()
        .filter_map(|f| {
            let key = f.asset_key();
            let sha = f.sha256.clone().unwrap_or_default();
            if slicer_has_same_content(&out, f, &key, &sha) {
                return None;
            }
            Some((key, sha))
        })
        .collect();
    if !changed_slicer.is_empty() {
        let Some(date) = date_of_published_at(published_at) else {
            /* 发布时间不可解析 ⇒ 不编造日期身份，也不拿 mtime 顶替。 */
            return out;
        };
        for (key, sha) in changed_slicer {
            let Some(rev) = next_slicer_revision(&out, &date) else {
                continue;
            };
            let version = match rev {
                1 => date.clone(),
                n => format!("{date}.{n}"),
            };
            out.push(make_release(
                AssetKind::Slicer,
                key,
                version.clone(),
                tag_of(AssetKind::Slicer, &version),
                commit_sha,
                sha,
                published_at,
                None,
                None,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names_are_separate_from_app_tags() {
        assert_eq!(tag_of(AssetKind::Mkp, "0.19.1.8"), "preset-v0.19.1.8");
        assert_eq!(tag_of(AssetKind::Slicer, "20261211"), "slicer-20261211");
        assert!(is_preset_tag("preset-v0.19.1.0"));
        assert!(is_preset_tag("slicer-20261211"));
        assert!(is_preset_tag("test-slicer-20261211"));
        assert!(!is_preset_tag("slicer-v0.0.20.0"));
        assert!(!is_preset_tag("slicer-v2"));
        assert!(!is_preset_tag("v0.19.1"));
    }

    #[test]
    fn identity_parses_five_kinds_without_mixing() {
        let sha = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        let dev = parse_identity(&dev_rev_tag(sha)).unwrap();
        assert_eq!(
            dev,
            ReleaseIdentity::MkpDev {
                tag: format!("dev-rev-{sha}"),
                commit_sha: sha.to_owned(),
            }
        );
        assert_eq!(dev.version(), "a1b2c3d");
        assert!(!dev.has_published_at());
        assert_eq!(
            parse_identity("preset-v0.0.20.1"),
            Some(ReleaseIdentity::MkpFormal {
                tag: "preset-v0.0.20.1".into(),
                version: "0.0.20.1".into(),
            })
        );
        assert_eq!(
            parse_identity("test-preset-v0.0.20.1").unwrap().kind(),
            "mkp-test"
        );
        assert_eq!(
            parse_identity("slicer-20261211.2"),
            Some(ReleaseIdentity::SlicerFormal {
                tag: "slicer-20261211.2".into(),
                date: "20261211".into(),
                revision: Some(2),
            })
        );
        assert!(
            parse_identity("slicer-v0.0.20.0").is_none(),
            "切片器不再接受语义版本身份"
        );
        assert_eq!(
            parse_identity("test-slicer-20261211").unwrap().kind(),
            "slicer-test"
        );
        assert!(
            parse_identity("dev-rev-abc123").is_none(),
            "短 SHA 不是合法身份"
        );
        assert!(parse_identity("slicer-v3").is_none());
        assert!(parse_identity("v0.0.20").is_none());
    }

    #[test]
    fn slicer_date_and_revision_parse_and_sort() {
        assert_eq!(
            parse_slicer_version("20261211"),
            Some(("20261211".to_owned(), None))
        );
        assert_eq!(
            parse_slicer_version("20261211.2"),
            Some(("20261211".to_owned(), Some(2)))
        );
        assert!(parse_slicer_version("3").is_none());
        assert!(parse_slicer_version("20261301").is_none());
        assert!(parse_slicer_version("20261211.x").is_none());
        assert_eq!(
            compare_version(AssetKind::Slicer, "20261211", "20261211.2"),
            Ordering::Less
        );
        assert_eq!(
            compare_version(AssetKind::Slicer, "20261210.9", "20261211"),
            Ordering::Less
        );
        assert_eq!(
            date_of_published_at("2026-12-11T08:00:00Z").as_deref(),
            Some("20261211")
        );
        assert_eq!(date_of_published_at("t1"), None);
    }

    #[test]
    fn same_tag_different_content_is_rejected() {
        let existing = vec![make_release(
            AssetKind::Mkp,
            "A1/fast",
            "0.0.20.1",
            "preset-v0.0.20.1",
            "sha1",
            "digest-a",
            "2026-12-11T00:00:00Z",
            None,
            None,
        )];
        let mut proposed = existing[0].clone();
        proposed.sha256 = "digest-b".into();
        assert!(tag_content_conflict(&existing, &proposed).is_some());
        assert!(tag_content_conflict(&existing, &existing[0]).is_none());

        /* 同批次不同资产共享批次 Tag 是合法的；同一资产才按冲突判 */
        let mut sibling = existing[0].clone();
        sibling.asset_key = "A1/mini".into();
        sibling.sha256 = "digest-c".into();
        assert!(tag_content_conflict(&existing, &sibling).is_none());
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
                    baseline_fields: Vec::new(),
                    min_client: "0.0.1".to_owned(),
                    max_client_exclusive: None,
                    preview_min_client: None,
                    preview_max_client_exclusive: None,
                    note: String::new(),
                },
                CompatibilityRule {
                    signature: "2242174c52e8a9b6".to_owned(),
                    schema_version: 2,
                    required_capabilities: vec!["preset.flow-ratio".to_owned()],
                    baseline_fields: Vec::new(),
                    min_client: "0.0.6".to_owned(),
                    max_client_exclusive: Some("0.0.21".to_owned()),
                    preview_min_client: None,
                    preview_max_client_exclusive: None,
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
                    ..Default::default()
                },
                CatalogFile {
                    kind: catalog::kind::BBS_CONFIG.to_owned(),
                    file_name: "core.json".to_owned(),
                    path: "assets/bbs/core.json".to_owned(),
                    machine_id: "core".to_owned(),
                    version_id: String::new(),
                    sha256: Some("def".to_owned()),
                    size: Some(20),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let base = current_release_base();
        let out = build_releases_for_publish(&c, "parent-sha", "2026-12-10T00:00:00Z");
        let mkp = out.iter().find(|r| r.asset_kind == AssetKind::Mkp).unwrap();
        assert_eq!(mkp.version, format!("{base}.0"));
        assert_eq!(mkp.tag, format!("preset-v{base}.0"));
        assert_eq!(mkp.commit_sha, "parent-sha");
        assert_eq!(mkp.base_client_version.as_deref(), Some(base.as_str()));
        assert_eq!(mkp.compatibility.as_ref().unwrap().schema_version, 2);
        let slicer = out
            .iter()
            .find(|r| r.asset_kind == AssetKind::Slicer)
            .unwrap();
        assert_eq!(slicer.version, "20261210");
        assert_eq!(slicer.tag, "slicer-20261210");
        assert_eq!(slicer.asset_key, "core.json");
        assert!(slicer.compatibility.is_none());
        assert_eq!(
            out.iter()
                .filter(|r| r.asset_kind == AssetKind::Mkp)
                .count(),
            1
        );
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
            ..Default::default()
        };
        let mut c = Catalog {
            min_client_version: Some("0.0.6".to_owned()),
            files: vec![f],
            ..Default::default()
        };
        let base = current_release_base();
        let first = build_releases_for_publish(&c, "sha1", "t1");
        c.asset_releases = first.clone();
        c.files[0].sha256 = Some("new-bytes".to_owned());
        let second = build_releases_for_publish(&c, "sha2", "t2");
        let newer = second
            .iter()
            .find(|r| r.tag == format!("preset-v{base}.1"))
            .unwrap();
        assert_eq!(
            newer.version,
            format!("{base}.1"),
            "同基准第二次发布系列序号 +1"
        );
        assert_eq!(newer.sha256, "new-bytes");
        assert!(
            second.iter().any(|r| r.tag == format!("preset-v{base}.0")),
            "旧版本保留在索引里"
        );
    }

    #[test]
    fn slicer_uses_date_version_and_revision_not_batch() {
        use crate::runtime::catalog::{self, Catalog, CatalogFile};

        let f = CatalogFile {
            kind: catalog::kind::BBS_CONFIG.to_owned(),
            file_name: "core.json".to_owned(),
            path: "assets/bbs/core.json".to_owned(),
            machine_id: "core".to_owned(),
            version_id: String::new(),
            sha256: Some("digest-a".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let mut c = Catalog {
            files: vec![f],
            ..Default::default()
        };
        let first = build_releases_for_publish(&c, "sha1", "2026-12-11T08:00:00Z");
        assert_eq!(first[0].version, "20261211");
        assert_eq!(first[0].tag, "slicer-20261211");
        assert_eq!(first[0].asset_key, "core.json");

        c.asset_releases = first.clone();
        let again = build_releases_for_publish(&c, "sha2", "2026-12-11T09:00:00Z");
        assert_eq!(again.len(), 1, "同内容重复发布不新建身份");

        c.asset_releases = again;
        c.files[0].sha256 = Some("digest-b".to_owned());
        let changed = build_releases_for_publish(&c, "sha3", "2026-12-11T10:00:00Z");
        assert_eq!(changed.len(), 2);
        assert_eq!(changed[1].version, "20261211.2");
        assert_eq!(changed[1].tag, "slicer-20261211.2");
        assert!(changed[1].tag.starts_with("slicer-2"));
        assert!(!changed.iter().any(|r| r.tag.starts_with("slicer-v")));
    }

    #[test]
    fn new_series_keeps_old_releases_and_only_mkp_gets_baseline() {
        use crate::runtime::catalog::{self, Catalog, CatalogFile};

        let mkp_file = CatalogFile {
            kind: catalog::kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("same-mkp-sha".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let slicer_file = CatalogFile {
            kind: catalog::kind::BBS_CONFIG.to_owned(),
            file_name: "core.json".to_owned(),
            path: "assets/bbs/core.json".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: String::new(),
            sha256: Some("same-slicer-sha".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let old_mkp = make_release(
            AssetKind::Mkp,
            "A1/FAST",
            "0.0.6.5",
            "preset-v0.0.6.5",
            "old",
            "same-mkp-sha",
            "2026-12-18T00:00:00Z",
            Some("0.0.6".to_owned()),
            None,
        );
        let old_slicer = make_release(
            AssetKind::Slicer,
            "A1",
            "20261218",
            "slicer-20261218",
            "old",
            "same-slicer-sha",
            "2026-12-18T00:00:00Z",
            None,
            None,
        );
        let c = Catalog {
            asset_releases: vec![old_mkp.clone(), old_slicer.clone()],
            files: vec![mkp_file, slicer_file],
            ..Default::default()
        };
        let base = current_release_base();
        let out = build_releases_for_publish(&c, "new", "2026-12-19T00:00:00Z");
        assert!(out.contains(&old_mkp), "旧 0.0.6.x 条目原样保留");
        assert!(out.contains(&old_slicer), "旧日期切片器条目原样保留");
        let mkp = out
            .iter()
            .find(|r| r.asset_kind == AssetKind::Mkp && r.version == format!("{base}.0"))
            .expect("新系列 MKP 基线");
        assert_eq!(mkp.tag, format!("preset-v{base}.0"));
        assert_eq!(
            out.iter()
                .filter(|r| r.asset_kind == AssetKind::Slicer)
                .count(),
            1,
            "切片器内容未变，客户端版本升级也不产生新切片器版本"
        );
        assert_eq!(out.len(), 3, "旧 2 条 + MKP 新基线 1 条");

        assert_eq!(
            compare_version(AssetKind::Mkp, &format!("{base}.0"), "0.0.6.5"),
            Ordering::Greater
        );
        assert!(is_preset_tag("slicer-20261218"));
        assert!(!is_preset_tag("slicer-v0.0.20.0"));
    }

    fn slicer_file(name: &str, machine: &str, sha: &str) -> crate::runtime::catalog::CatalogFile {
        crate::runtime::catalog::CatalogFile {
            kind: crate::runtime::catalog::kind::BBS_CONFIG.to_owned(),
            file_name: name.to_owned(),
            path: format!("assets/bbs/{name}"),
            machine_id: machine.to_owned(),
            version_id: String::new(),
            sha256: Some(sha.to_owned()),
            size: Some(10),
            ..Default::default()
        }
    }

    #[test]
    fn mkp_change_does_not_touch_slicer() {
        use crate::runtime::catalog::{kind, Catalog, CatalogFile};
        let mkp_file = CatalogFile {
            kind: kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("m-a".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let base = current_release_base();
        let mut c = Catalog {
            files: vec![mkp_file, slicer_file("A1-0.2.json", "A1", "s-a")],
            ..Default::default()
        };
        c.asset_releases = build_releases_for_publish(&c, "c1", "2026-12-19T00:00:00Z");
        let slicer_before: Vec<_> = c
            .asset_releases
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Slicer)
            .cloned()
            .collect();
        c.files[0].sha256 = Some("m-b".to_owned());
        let out = build_releases_for_publish(&c, "c2", "2026-12-20T00:00:00Z");
        let slicer_after: Vec<_> = out
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Slicer)
            .cloned()
            .collect();
        assert_eq!(slicer_after, slicer_before, "只改 MKP 时切片器版本不变");
        assert!(out
            .iter()
            .any(|r| r.asset_kind == AssetKind::Mkp && r.version == format!("{base}.1")));
    }

    #[test]
    fn slicer_change_does_not_touch_mkp() {
        use crate::runtime::catalog::{kind, Catalog, CatalogFile};
        let mkp_file = CatalogFile {
            kind: kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("m-a".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let mut c = Catalog {
            files: vec![mkp_file, slicer_file("A1-0.2.json", "A1", "s-a")],
            ..Default::default()
        };
        c.asset_releases = build_releases_for_publish(&c, "c1", "2026-12-19T00:00:00Z");
        let mkp_before: Vec<_> = c
            .asset_releases
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Mkp)
            .cloned()
            .collect();
        c.files[1].sha256 = Some("s-b".to_owned());
        let out = build_releases_for_publish(&c, "c2", "2026-12-20T00:00:00Z");
        let mkp_after: Vec<_> = out
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Mkp)
            .cloned()
            .collect();
        assert_eq!(mkp_after, mkp_before, "只改切片器时 MKP 版本不变");
        assert!(out.iter().any(|r| r.asset_kind == AssetKind::Slicer
            && r.version == "20261220"
            && r.tag == "slicer-20261220"));
    }

    #[test]
    fn slicer_configs_have_independent_identity_and_same_day_revisions() {
        use crate::runtime::catalog::Catalog;
        let mut c = Catalog {
            files: vec![
                slicer_file("A1-0.2.json", "A1", "s-a2"),
                slicer_file("A1-0.4.json", "A1", "s-a4"),
            ],
            ..Default::default()
        };
        let out = build_releases_for_publish(&c, "c1", "2026-12-19T08:00:00Z");
        let slicers: Vec<_> = out
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Slicer)
            .collect();
        assert_eq!(slicers.len(), 2, "同一机型的两份配置各自独立");
        assert_eq!(slicers[0].asset_key, "A1-0.2.json");
        assert_eq!(slicers[1].asset_key, "A1-0.4.json");
        assert_eq!(slicers[0].version, "20261219");
        assert_eq!(slicers[1].version, "20261219.2");
        assert_ne!(slicers[0].tag, slicers[1].tag);

        /* 同一天只改第一份配置：只新增一条，切片器独立递增修订号 */
        c.asset_releases = out;
        c.files[0].sha256 = Some("s-a2-new".to_owned());
        let changed = build_releases_for_publish(&c, "c2", "2026-12-19T09:00:00Z");
        let slicers2: Vec<_> = changed
            .iter()
            .filter(|r| r.asset_kind == AssetKind::Slicer)
            .collect();
        assert_eq!(slicers2.len(), 3);
        assert_eq!(slicers2[2].asset_key, "A1-0.2.json");
        assert_eq!(slicers2[2].version, "20261219.3");
        assert_eq!(slicers2[1].sha256, "s-a4");
    }

    #[test]
    fn cleanup_removes_unpublished_slicer_semantic_records_only() {
        use crate::runtime::catalog::Catalog;
        let old = make_release(
            AssetKind::Slicer,
            "A1",
            "20261218.2",
            "slicer-20261218.2",
            "old",
            "s-a2",
            "2026-12-18T00:00:00Z",
            None,
            None,
        );
        let experimental = make_release(
            AssetKind::Slicer,
            "A1-0.2.json",
            "0.0.20.0",
            "slicer-v0.0.20.0",
            "new",
            "s-a2",
            "2026-12-19T00:00:00Z",
            None,
            None,
        );
        let c = Catalog {
            files: vec![slicer_file("A1-0.2.json", "A1", "s-a2")],
            asset_releases: vec![old.clone(), experimental],
            ..Default::default()
        };
        let out = build_releases_for_publish(&c, "c", "2026-12-19T00:00:00Z");
        assert!(out.contains(&old), "旧日期历史保留");
        assert!(!out.iter().any(|r| r.tag == "slicer-v0.0.20.0"));
        assert_eq!(
            out.iter()
                .filter(|r| r.asset_kind == AssetKind::Slicer)
                .count(),
            1,
            "内容未变不新增切片器版本"
        );
    }

    #[test]
    fn withdrawals_are_hidden_but_kept() {
        let mut releases = vec![make_release(
            AssetKind::Slicer,
            "core",
            "20261211",
            "slicer-20261211",
            "sha",
            "digest",
            "2026-01-01T00:00:00Z",
            None,
            None,
        )];
        assert!(withdraw(&mut releases, "slicer-20261211"));
        assert_eq!(releases[0].status, ReleaseStatus::Withdrawn);
        assert!(newest_active(&releases, AssetKind::Slicer, "core", |_| true).is_none());
    }

    #[test]
    fn content_id_separates_release_and_bytes() {
        let a = content_id(
            AssetKind::Mkp,
            "A1_MINI/COMPAT_ADD",
            "test-preset-v0.0.20.7",
            "sha-a",
        );
        let same = content_id(
            AssetKind::Mkp,
            "A1_MINI/COMPAT_ADD",
            "test-preset-v0.0.20.7",
            "sha-a",
        );
        let other_release = content_id(
            AssetKind::Mkp,
            "A1_MINI/COMPAT_ADD",
            "test-preset-v0.0.20.8",
            "sha-a",
        );
        let other_bytes = content_id(
            AssetKind::Mkp,
            "A1_MINI/COMPAT_ADD",
            "test-preset-v0.0.20.7",
            "sha-b",
        );
        assert_eq!(a, same);
        assert_ne!(a, other_release);
        assert_ne!(a, other_bytes);
    }

    /* 版本比较矩阵：四种形状各走一遍，方向必须稳定。 */
    #[test]
    fn version_matrix() {
        use super::super::catalog::AssetKind::Mkp;
        let gt = |a: &str, b: &str| compare_version(Mkp, a, b) == std::cmp::Ordering::Greater;

        /* 1. 同 base，序号递增 */
        assert!(gt("0.0.20.8", "0.0.20.7"));
        /* 2. 跨 base，末段归零 —— 旧实现只比末段会算成"没前进" */
        assert!(gt("0.0.21.0", "0.0.20.9"));
        /* 3. 预发布与正式：base 段相同，第四段决定先后 */
        assert!(gt("0.0.20.1", "0.0.20.0"));
        assert!(!gt("0.0.20.0", "0.0.20.1"));
        /* 4. 同版本不同 Tag：版本相同，Tag 身份由调用方判"不同发布" */
        assert_eq!(
            compare_version(Mkp, "0.0.20.8", "0.0.20.8"),
            std::cmp::Ordering::Equal
        );
        /* 5. 三段旧式 Tag 没有版本语义：不在这里猜，判定层用末段回退 */
        assert_eq!(parse_mkp_version("0.0.42"), None);
        assert_eq!(parse_mkp_version("0.0.20"), None);
        /* 认不出的形状没有版本语义：调用方必须自己判"同一 Tag / 不同 Tag"，不靠这里 */
        assert_eq!(
            compare_version(Mkp, "0.0.20.8", "0.0.20.8"),
            std::cmp::Ordering::Equal
        );
    }

    #[test]
    fn assigned_tag_is_used_and_never_moves_backwards() {
        use crate::runtime::catalog::{kind, Catalog, CatalogFile};
        let base = current_release_base();
        let file = CatalogFile {
            kind: kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("m-new".to_owned()),
            size: Some(10),
            ..Default::default()
        };
        let mut c = Catalog {
            files: vec![file],
            ..Default::default()
        };
        c.asset_releases = vec![make_release(
            AssetKind::Mkp,
            "A1/FAST",
            format!("{base}.0"),
            tag_of(AssetKind::Mkp, &format!("{base}.0")),
            "c0",
            "m-old",
            "t0",
            Some(base.clone()),
            None,
        )];
        let assigned = format!("preset-v{base}.3");
        let out = build_releases_for_publish_with_tag(&c, "c1", "t1", Some(&assigned));
        let new_rel = out
            .iter()
            .find(|r| r.asset_kind == AssetKind::Mkp && r.sha256 == "m-new")
            .expect("应追加新内容条目");
        assert_eq!(new_rel.tag, assigned, "发布事务分配的 Tag 必须原样写进目录");
        assert_eq!(new_rel.version, format!("{base}.3"));

        /* 传入旧号（等于现有 max）必须被拒绝并自动往后推进，不能覆盖旧批次 */
        let stale = format!("preset-v{base}.0");
        let out2 = build_releases_for_publish_with_tag(&c, "c1", "t1", Some(&stale));
        let new_rel2 = out2
            .iter()
            .find(|r| r.asset_kind == AssetKind::Mkp && r.sha256 == "m-new")
            .expect("应追加新内容条目");
        assert_eq!(new_rel2.version, format!("{base}.1"));
        assert_ne!(new_rel2.tag, stale);
    }
}
