//! **本地实例解析服务**：按 `logical_key + update track` 找已有实例、校验镜像/分支与资产唯一性、
//! 计算分层目标路径，并提供「当前分支守卫」。
//!
//! 口径：
//! - 同一逻辑预设 + 同一更新线（忽略镜像 platform）共用一个本地实例（pid + 路径）；
//! - 不同更新线（分支 / 仓库 / 发布线）是独立实例，跨分支读写/更新必须被拒绝；
//! - 目录只是分配结果，身份始终从身份账推导，不靠目录名反猜。

use std::path::Path;

use postprocess::diag::messages;

use crate::error::AppError;

use super::catalog::Catalog;
use super::identity::PresetIdentity;
use super::preset_scope::TrackKey;
use super::source_identity::SourceIdentity;

/// 实例解析结果：是否有已有实例可复用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInstance {
    pub identity_id: String,
    pub path: String,
    pub file_name: String,
    pub logical_key: String,
    pub track: String,
}

/// 当前源身份对应的更新线（`catalogId + repo + ref`，忽略镜像 platform）。
pub fn current_track(
    catalog_id: Option<&str>,
    identity: Option<&SourceIdentity>,
) -> Option<TrackKey> {
    let id = identity?;
    TrackKey::of_parts(
        catalog_id,
        Some(id.repo.as_str()),
        Some(id.git_ref.as_str()),
    )
}

/// 按 `logical_key + track` 在身份账里查已有实例（忽略 platform；只认路径仍在的实例由调用方确认）。
pub fn find_instance<'a>(
    identities: &'a [PresetIdentity],
    logical_key: &str,
    track: &TrackKey,
) -> Option<&'a PresetIdentity> {
    let wanted = track.key();
    identities.iter().find(|i| {
        i.logical_key.as_deref() == Some(logical_key)
            && i.track.as_ref().map(TrackKey::key).as_deref() == Some(wanted.as_str())
    })
}

/// 目标文件的规范落点：`presets-local/<machine>/<version>/<track-folder>/<file>`
/// 缺身份片段返回 `None`（由调用方回落旧布局 / 跳过迁移）。
pub fn target_rel_for_asset(
    machine_id: &str,
    version_id: &str,
    track: &TrackKey,
    file_name: &str,
) -> Option<String> {
    let git_ref = track.git_ref.as_deref()?;
    let dir = super::branch_dir::track_layout_dir(machine_id, version_id, git_ref)?;
    Some(format!(
        "{}/{dir}/{}",
        crate::fsx::paths::LOCAL_DIR,
        file_name
    ))
}

/// 目标目录/资产唯一性校验：catalogId / repo / ref 与期望一致，且该资产在目录里唯一存在。
pub fn validate_track_target(
    catalog: &Catalog,
    identity: &PresetIdentity,
    asset_key: &str,
) -> Result<(), AppError> {
    if let Some(expected) = identity.track.as_ref() {
        if let Some(cat_id) = expected.catalog_id.as_deref() {
            if catalog.catalog_id.as_deref() != Some(cat_id) {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.runtime.local.523",
                    &[],
                )));
            }
        }
    }
    let mut hits = 0usize;
    for f in &catalog.files {
        if f.kind != crate::runtime::catalog::kind::PRESET {
            continue;
        }
        let key = if f.version_id.is_empty() {
            f.machine_id.clone()
        } else {
            format!("{}/{}", f.machine_id, f.version_id)
        };
        if key.eq_ignore_ascii_case(asset_key) {
            hits += 1;
        }
    }
    if hits != 1 {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.523",
            &[],
        )));
    }
    Ok(())
}

/// 当前分支守卫：实例属于某条更新线时，必须与当前激活源的更新线（repo + ref）一致；
/// 缺一侧（本地导入 / 无源配置）不拦。跨分支操作必须显式走别的入口。
pub fn ensure_current_branch(root: &Path, identity: &PresetIdentity) -> Result<(), AppError> {
    let Some(own) = identity.track.as_ref() else {
        return Ok(());
    };
    let cloud = super::source::current_identity(root).ok().flatten();
    let Some(cloud) = cloud.as_ref() else {
        return Ok(());
    };
    let cloud_track = TrackKey::of_parts(
        own.catalog_id.as_deref(),
        Some(cloud.repo.as_str()),
        Some(cloud.git_ref.as_str()),
    );
    let Some(cloud_track) = cloud_track else {
        return Ok(());
    };
    let same = match (own.repo.as_deref(), own.git_ref.as_deref()) {
        (Some(a), Some(b)) => {
            a.eq_ignore_ascii_case(cloud_track.repo.as_deref().unwrap_or(""))
                && b == cloud_track.git_ref.as_deref().unwrap_or("")
        }
        _ => true,
    };
    if same {
        Ok(())
    } else {
        Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.522",
            &[],
        )))
    }
}

/// 这份实例的更新线是否与给定更新线一致（忽略 platform / 只比 catalogId+repo+ref）。
pub fn same_track(identity: &PresetIdentity, track: &TrackKey) -> bool {
    identity.track.as_ref().map(TrackKey::key).as_deref() == Some(track.key().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(id: &str, logical: &str, repo: &str, git_ref: &str) -> PresetIdentity {
        PresetIdentity {
            id: id.to_owned(),
            path: format!("presets-local/{id}.toml"),
            file_name: format!("{id}.toml"),
            logical_key: Some(logical.to_owned()),
            track: TrackKey::of_parts(Some("cat"), Some(repo), Some(git_ref)),
            ..Default::default()
        }
    }

    #[test]
    fn same_logical_and_track_resolves_existing_instance_ignoring_mirror() {
        let list = vec![
            identity("pid_a", "A1_MINI/COMPAT_DELBC", "o/r", "develop"),
            identity("pid_b", "A1_MINI/COMPAT_DELBC", "o/r", "main"),
            identity("pid_c", "A1_MINI/FAST", "o/r", "develop"),
        ];
        let track = TrackKey::of_parts(Some("cat"), Some("O/R"), Some("develop")).unwrap();
        let hit = find_instance(&list, "A1_MINI/COMPAT_DELBC", &track).unwrap();
        assert_eq!(hit.id, "pid_a", "平台不进更新线，同线同逻辑复用 pid_a");
        let main_track = TrackKey::of_parts(Some("cat"), Some("o/r"), Some("main")).unwrap();
        assert_eq!(
            find_instance(&list, "A1_MINI/COMPAT_DELBC", &main_track)
                .unwrap()
                .id,
            "pid_b",
            "不同分支是独立实例"
        );
        assert!(find_instance(&list, "A1_MINI/OTHER", &track).is_none());
    }

    #[test]
    fn layout_target_uses_machine_version_track_only() {
        let track = TrackKey::of_parts(Some("cat"), Some("o/r"), Some("develop")).unwrap();
        assert_eq!(
            target_rel_for_asset("A1_MINI", "COMPAT_DELBC", &track, "A1.toml").as_deref(),
            Some("presets-local/A1_MINI/COMPAT_DELBC/develop/A1.toml")
        );
    }
}
