//! 旧布局 / 不完整来源识别（只读，不修身份、不搬文件、不排云端认领）。
//!
//! 只回答两件事：
//! - 这份云端下载原件是不是旧布局（路径不符合 `presets-local/<机型>/<版本>/<更新线>/<文件>`）；
//! - 或者来源记录缺少 `asset_key`、自身逻辑键回退为 `local:<pid>`。
//! 复制 / 导入件豁免。

use preset::model::SourceProvenance;

use super::identity::PresetIdentity;
use super::preset_scope::TrackKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyReason {
    OldLayout,
    IncompleteSource,
}

impl LegacyReason {
    pub fn as_str(self) -> &'static str {
        match self {
            LegacyReason::OldLayout => "oldLayout",
            LegacyReason::IncompleteSource => "incompleteSource",
        }
    }
}

fn derived_origin(identity: &PresetIdentity, tail: Option<&SourceProvenance>) -> bool {
    if identity.fixed.mother_identity_id.is_some() {
        return true;
    }
    if matches!(
        identity.fixed.origin_kind.as_deref(),
        Some("copy") | Some("duplicate") | Some("import") | Some("builtin")
    ) {
        return true;
    }
    tail.and_then(|p| p.origin.as_ref())
        .and_then(|o| o.kind.as_deref())
        .is_some_and(|k| matches!(k, "copy" | "duplicate" | "import"))
}

/// 返回是否旧版以及原因；复制 / 导入 / 新布局云端原件返回 `None`。
pub fn detect(
    identity: Option<&PresetIdentity>,
    tail: Option<&SourceProvenance>,
    path: &str,
    file_name: &str,
) -> Option<LegacyReason> {
    let Some(identity) = identity else {
        return None;
    };
    if derived_origin(identity, tail) {
        return None;
    }
    let origin_download = identity
        .fixed
        .origin_kind
        .as_deref()
        .map_or(true, |k| k == "download" || k == "builtin")
        && tail
            .and_then(|p| p.origin.as_ref())
            .and_then(|o| o.kind.as_deref())
            .map_or(true, |k| k == "download" || k == "builtin");
    if !origin_download {
        return None;
    }
    let asset_key = identity
        .current_version
        .as_ref()
        .and_then(|v| v.asset_key.clone())
        .or_else(|| identity.upstream.as_ref().and_then(|u| u.asset_key.clone()))
        .or_else(|| {
            tail.and_then(|p| p.latest_version().or(p.origin.as_ref()))
                .and_then(|v| v.asset_key.clone())
        });
    let track = identity.track.clone().or_else(|| {
        tail.and_then(SourceProvenance::latest_version)
            .or_else(|| tail.and_then(|p| p.origin.as_ref()))
            .and_then(TrackKey::of_source)
    });
    let Some(asset_key) = asset_key else {
        return Some(LegacyReason::IncompleteSource);
    };
    let Some((machine, version)) = asset_key.split_once('/') else {
        return Some(LegacyReason::IncompleteSource);
    };
    let Some(git_ref) = track.as_ref().and_then(|t| t.git_ref.as_deref()) else {
        return Some(LegacyReason::IncompleteSource);
    };
    let Some(dir) = super::branch_dir::track_layout_dir(machine, version, git_ref) else {
        return Some(LegacyReason::IncompleteSource);
    };
    let expected = format!("{}/{dir}/{file_name}", crate::fsx::paths::LOCAL_DIR);
    if path != expected {
        return Some(LegacyReason::OldLayout);
    }
    if identity
        .logical_key
        .as_deref()
        .is_some_and(|k| k.starts_with("local:"))
        && tail
            .and_then(|p| p.latest_version().or(p.origin.as_ref()))
            .and_then(|v| v.asset_key.as_deref())
            .is_none()
    {
        return Some(LegacyReason::IncompleteSource);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::identity::FixedAttrs;
    use crate::runtime::identity::{VersionAttrs};

    fn identity(origin: &str, path: &str, logical: &str) -> PresetIdentity {
        PresetIdentity {
            id: "pid_1".to_owned(),
            path: path.to_owned(),
            file_name: "A1.toml".to_owned(),
            fixed: FixedAttrs {
                origin_kind: Some(origin.to_owned()),
                ..Default::default()
            },
            logical_key: Some(logical.to_owned()),
            current_version: Some(VersionAttrs {
                asset_key: Some("A1_MINI/COMPAT".to_owned()),
                ..Default::default()
            }),
            track: TrackKey::of_parts(Some("cat"), Some("o/r"), Some("main")),
            ..Default::default()
        }
    }

    #[test]
    fn old_folder_download_is_legacy_but_copy_is_exempt() {
        let old = identity("download", "presets-local/branch/A1.toml", "A1_MINI/COMPAT");
        assert_eq!(
            detect(Some(&old), None, &old.path, "A1.toml"),
            Some(LegacyReason::OldLayout)
        );
        let new = identity(
            "download",
            "presets-local/A1_MINI/COMPAT/main/A1.toml",
            "A1_MINI/COMPAT",
        );
        assert_eq!(detect(Some(&new), None, &new.path, "A1.toml"), None);
        let copy = identity("copy", "presets-local/branch/A1.toml", "local:pid_1");
        assert_eq!(detect(Some(&copy), None, &copy.path, "A1.toml"), None);
    }

    #[test]
    fn missing_asset_key_for_download_is_incomplete_source() {
        let mut id = identity("download", "presets-local/A1.toml", "local:pid_1");
        id.current_version = None;
        assert_eq!(
            detect(Some(&id), None, &id.path, "A1.toml"),
            Some(LegacyReason::IncompleteSource)
        );
    }
}
