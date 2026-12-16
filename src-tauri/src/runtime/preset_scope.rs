//! **预设的四层身份口径**：逻辑预设 / 更新线 / 数据源镜像 / 本地实例。
//!
//! - 逻辑预设（`logical_key`）：下载原件暂用上游 `asset_key = machineId/versionId`；
//!   复制 / 导入件生成自己的 `local:<pid>`，上游身份另存在 `based_on` / `upstream`，
//!   不继续冒充原预设；
//! - 更新线（[`TrackKey`]）：`catalogId + repository + ref`，**忽略 platform** ——
//!   GitHub / Gitee 同分支是同一更新线的不同镜像；
//! - 数据源镜像：仍是 [`super::source_identity::SourceIdentity`]（含 platform）；
//! - 本地实例：`pid_` + 路径 + 字节摘要。
//!
//! 本模块只做纯数据与口径推导，不读写盘；身份账（[`super::identity`]）是持久化落点。

use serde::{Deserialize, Serialize};

use preset::model::{SourceProvenance, SourceRef};

/// 每本地实例的更新绑定：只控制「是否跟随上游更新」，不控制身份存不存在。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum UpdateBinding {
    /// 跟随上游更新：参与更新匹配、提示与更新操作
    #[default]
    Following,
    /// 暂停跟随：保留上游身份、来源记录与全部识别数据，只不检查不提示不更新；可直接恢复
    Paused,
    /// 完全分离：不再接受上游更新；普通开关不能恢复，只能经显式重新绑定
    Detached,
}

impl UpdateBinding {
    pub fn as_str(self) -> &'static str {
        match self {
            UpdateBinding::Following => "following",
            UpdateBinding::Paused => "paused",
            UpdateBinding::Detached => "detached",
        }
    }

    /// 是否处于「可参与上游更新」的唯一状态。
    pub fn follows(self) -> bool {
        matches!(self, UpdateBinding::Following)
    }
}

/// 更新线键：`catalogId + repository + gitRef`，**不含 platform**（镜像共享）。
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackKey {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
}

impl TrackKey {
    pub fn of_parts(
        catalog_id: Option<&str>,
        repo: Option<&str>,
        git_ref: Option<&str>,
    ) -> Option<Self> {
        let clean = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase())
        };
        let repo = clean(repo)?;
        let git_ref = git_ref
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)?;
        Some(TrackKey {
            catalog_id: catalog_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            repo: Some(repo),
            git_ref: Some(git_ref),
        })
    }

    pub fn of_source(source: &SourceRef) -> Option<Self> {
        Self::of_parts(
            source.catalog.as_deref(),
            source.repo.as_deref(),
            source.branch.as_deref(),
        )
    }

    /// 可比较的稳定键（`catalog|repo|ref`；缺项写 `-`，不猜）。
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.catalog_id.as_deref().unwrap_or("-"),
            self.repo.as_deref().unwrap_or("-"),
            self.git_ref.as_deref().unwrap_or("-")
        )
    }
}

/// 来源谱系：这份预设最初从哪一份复制 / 导入而来。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BasedOn {
    /// 母本的逻辑键（复制自云端预设时是它的 `asset_key`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_key: Option<String>,
    /// 母本的本地实例 ID（`pid_`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mother_identity_id: Option<String>,
    /// 母本相对用户根路径（改名后可能失效，只作展示）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mother_path: Option<String>,
    /// 最初来源的上游资产键
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_asset_key: Option<String>,
    /// 最初来源的更新线键
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_track: Option<String>,
}

/// 上游引用：保留用于恢复更新绑定与上游改名重新定位。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_key: Option<String>,
    /// 更新线键（`TrackKey::key()`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    /// 来源记录里的云端路径（`delivery/mkp/presets/...`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_path: Option<String>,
    /// 份版本键标识（`dev-rev-*` 或 release tag / version，尽力记录）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_key: Option<String>,
}

impl UpstreamRef {
    /// 从文件尾来源记录推导上游引用（来自最新履历；没有履历退回 origin）。
    pub fn of_source(source: &SourceProvenance) -> Option<Self> {
        let version = source.latest_version().or(source.origin.as_ref())?;
        let asset_key = version
            .asset_key
            .clone()
            .or_else(|| source.origin.as_ref().and_then(|o| o.asset_key.clone()));
        let track = TrackKey::of_source(version).map(|t| t.key());
        let version_key = version
            .dev_rev
            .clone()
            .or_else(|| version.release_tag.clone())
            .or_else(|| version.release_version.clone())
            .or_else(|| version.sha256.clone());
        if asset_key.is_none()
            && track.is_none()
            && version.platform.is_none()
            && version.file.is_none()
        {
            return None;
        }
        Some(UpstreamRef {
            asset_key,
            track,
            platform: version.platform.clone(),
            repo: version.repo.clone(),
            git_ref: version.branch.clone(),
            remote_path: version.file.clone(),
            version_key,
        })
    }
}

/// 本地实例自带 `pid` 的逻辑键（`local:<pid>`）：复制 / 导入 / 无上游资产键的文件。
pub fn local_logical_key(identity_id: &str) -> String {
    format!("local:{identity_id}")
}

/// 下载原件是否使用上游资产键作为自己的逻辑键。
pub fn upstream_logical_key(upstream: &UpstreamRef) -> Option<String> {
    upstream
        .asset_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 是否属于「独立派生」来路（复制 / 导入 / 有母本）——
/// 这类实例的自身逻辑身份不能继续用上游 asset_key。
pub fn is_derived_origin(fixed: &super::identity::FixedAttrs) -> bool {
    if fixed.mother_identity_id.is_some() {
        return true;
    }
    matches!(
        fixed.origin_kind.as_deref(),
        Some("copy") | Some("duplicate") | Some("import") | Some("builtin")
    )
}

/// 由尾记录 / 来路推导一份身份的默认逻辑键、上游引用与基于关系。
pub fn derive_scope(
    identity_id: &str,
    fixed: &super::identity::FixedAttrs,
    tail: Option<&SourceProvenance>,
    mother: Option<&super::identity::PresetIdentity>,
) -> (String, Option<UpstreamRef>, Option<BasedOn>) {
    let upstream = tail.and_then(UpstreamRef::of_source);
    let upstream_key = upstream.as_ref().and_then(upstream_logical_key);
    if is_derived_origin(fixed) {
        let based_on = BasedOn {
            logical_key: mother
                .and_then(|m| m.logical_key.clone())
                .or_else(|| upstream_key.clone()),
            mother_identity_id: fixed.mother_identity_id.clone(),
            mother_path: mother.map(|m| m.path.clone()),
            upstream_asset_key: upstream_key.clone(),
            upstream_track: upstream.as_ref().and_then(|u| u.track.clone()),
        };
        return (
            local_logical_key(identity_id),
            upstream,
            Some(based_on),
        );
    }
    let key = upstream_key
        .clone()
        .unwrap_or_else(|| local_logical_key(identity_id));
    (key, upstream, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_ignores_platform_and_uses_catalog_repo_ref() {
        let mut a = SourceRef::default();
        a.platform = Some("gitee".to_owned());
        a.repo = Some("mucorebenc/mkpsupportease".to_owned());
        a.branch = Some("feat/x".to_owned());
        a.catalog = Some("support-ease".to_owned());
        let mut b = a.clone();
        b.platform = Some("github".to_owned());
        assert_eq!(
            TrackKey::of_source(&a).unwrap().key(),
            TrackKey::of_source(&b).unwrap().key(),
            "镜像不进入更新线键"
        );
    }

    #[test]
    fn local_logical_key_is_distinct_from_upstream_asset_key() {
        assert_eq!(local_logical_key("pid_1"), "local:pid_1");
        assert_ne!(local_logical_key("pid_1"), "A1_MINI/COMPAT_DELBC");
    }

    #[test]
    fn derived_origin_gets_own_logical_key_and_based_on_lineage() {
        let fixed = crate::runtime::identity::FixedAttrs {
            origin_kind: Some("copy".to_owned()),
            mother_identity_id: Some("pid_src".to_owned()),
            ..Default::default()
        };
        let (key, upstream, based) = derive_scope("pid_copy", &fixed, None, None);
        assert_eq!(key, "local:pid_copy");
        assert!(upstream.is_none());
        let b = based.expect("复制件保留基于关系");
        assert_eq!(b.mother_identity_id.as_deref(), Some("pid_src"));
    }
}
