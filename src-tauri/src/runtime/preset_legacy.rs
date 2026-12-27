//! 旧布局 / 不完整来源识别（只读，不修身份、不搬文件、不排云端认领）。
//!
//! 只回答两件事：
//! - 这份云端下载原件是不是旧布局（路径不符合 `presets-local/<机型>/<版本>/<更新线>/<文件>`）；
//! - 或者来源记录缺少 `asset_key`、自身逻辑键回退为 `local:<pid>`。
//! 复制 / 导入件豁免。

use std::collections::BTreeSet;

use preset::model::SourceProvenance;

use super::catalog::{kind, Catalog, CatalogFile};
use super::download_records::DownloadRecord;
use super::identity::PresetIdentity;
use super::preset_scope::TrackKey;
use super::source_ledger::LocalProvenance;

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
    let identity = identity?;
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
    /*
     * 到这里资产键、更新线与目录布局都已对上。文件尾缺 `asset_key` 但身份
     * `current_version` 已给出同一份资产键时，只是可修复的来源记录缺字段
     * （普通更新 / 下载时补齐），不是旧版来源不完整。
     */
    None
}

fn find_preset_by_ref<'a>(catalog: &'a Catalog, raw: &str) -> Option<&'a CatalogFile> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let hits: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| f.kind == kind::PRESET && (f.file_name == raw || f.path == raw))
        .collect();
    if hits.len() == 1 {
        hits.first().copied()
    } else {
        // 多候选或查不到都不猜
        None
    }
}

fn find_preset_by_asset_key<'a>(catalog: &'a Catalog, key: &str) -> Option<&'a CatalogFile> {
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let hits: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| {
            if f.kind != kind::PRESET {
                return false;
            }
            let want = if f.version_id.is_empty() {
                f.machine_id.as_str()
            } else {
                ""
            };
            if !want.is_empty() {
                return key.eq_ignore_ascii_case(want);
            }
            let full = format!("{}/{}", f.machine_id, f.version_id);
            key.eq_ignore_ascii_case(&full)
        })
        .collect();
    if hits.len() == 1 {
        hits.first().copied()
    } else {
        None
    }
}

fn consider_candidate(catalog: &Catalog, raw: Option<&str>, hits: &mut BTreeSet<String>) {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    if let Some(file) = find_preset_by_ref(catalog, raw) {
        hits.insert(file.file_name.clone());
    }
}

fn consider_asset_key(catalog: &Catalog, raw: Option<&str>, hits: &mut BTreeSet<String>) {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    if let Some(file) = find_preset_by_asset_key(catalog, raw) {
        hits.insert(file.file_name.clone());
    }
}

/// **可信云端映射**：只从已经记录的事实还原云端对应文件。
///
/// 来源依次：下载记录 `cloud_file` / `preset_id`、来源账 `cloud_file`、
/// 身份固定字段 `fixed.cloud_file`、身份当前/上游 `asset_key`、来源记录的
/// 文件路径与资产键。全部没命中，或命中互相矛盾（多个不同文件）⇒ `None`。
/// 不按当前文件名、不按文件头归属、不按 mtime 猜。
pub fn trusted_cloud_file(
    catalog: &Catalog,
    record: Option<&DownloadRecord>,
    provenance: Option<&LocalProvenance>,
    identity: Option<&PresetIdentity>,
    tail: Option<&SourceProvenance>,
) -> Option<String> {
    let mut hits: BTreeSet<String> = BTreeSet::new();

    consider_candidate(
        catalog,
        record.and_then(|r| r.cloud_file.as_deref()),
        &mut hits,
    );
    consider_asset_key(
        catalog,
        record.and_then(|r| r.preset_id.as_deref()),
        &mut hits,
    );
    consider_candidate(
        catalog,
        provenance.and_then(|p| p.cloud_file.as_deref()),
        &mut hits,
    );
    consider_candidate(
        catalog,
        identity.and_then(|i| i.fixed.cloud_file.as_deref()),
        &mut hits,
    );
    consider_asset_key(
        catalog,
        identity
            .and_then(|i| i.current_version.as_ref())
            .and_then(|v| v.asset_key.as_deref()),
        &mut hits,
    );
    consider_asset_key(
        catalog,
        identity
            .and_then(|i| i.upstream.as_ref())
            .and_then(|u| u.asset_key.as_deref()),
        &mut hits,
    );
    if let Some(src) = tail.and_then(|p| p.latest_version().or(p.origin.as_ref())) {
        consider_candidate(catalog, src.file.as_deref(), &mut hits);
        consider_asset_key(catalog, src.asset_key.as_deref(), &mut hits);
    }

    if hits.len() == 1 {
        hits.into_iter().next()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::identity::FixedAttrs;
    use crate::runtime::identity::VersionAttrs;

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
    fn complete_identity_with_sparse_tail_is_not_legacy() {
        let mut id = identity(
            "download",
            "presets-local/A1_MINI/COMPAT/main/A1.toml",
            "local:pid_1",
        );
        id.logical_key = Some("local:pid_1".to_owned());
        let tail = SourceProvenance {
            identity_id: Some("pid_1".to_owned()),
            origin: Some(preset::model::SourceRef {
                kind: Some("download".to_owned()),
                file: Some("delivery/mkp/presets/A1.toml".to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            detect(Some(&id), Some(&tail), &id.path, "A1.toml"),
            None,
            "身份已完整、仅文件尾缺 asset_key 时是可修复元数据，不是旧版来源不完整"
        );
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

    fn catalog_with_presets() -> Catalog {
        let mut c = Catalog::default();
        for (machine, version, file) in [
            ("A1", "STANDARD", "A1-standard.toml"),
            ("A1_MINI", "FAST", "A1_MINI-fast.toml"),
        ] {
            let mut f =
                CatalogFile::new(kind::PRESET, format!("delivery/mkp/presets/{file}"), file);
            f.machine_id = machine.to_owned();
            f.version_id = version.to_owned();
            c.files.push(f);
        }
        c
    }

    #[test]
    fn trusted_cloud_file_resolves_from_records_without_name_guess() {
        let catalog = catalog_with_presets();
        let mut record = DownloadRecord {
            id: "r1".to_owned(),
            kind: crate::runtime::download_records::RecordKind::Transaction,
            at: 1,
            path: "presets-local/A1.toml".to_owned(),
            cloud_file: Some("A1-standard.toml".to_owned()),
            preset_id: None,
            preset_version: None,
            release_tag: None,
            catalog_id: None,
            revision: None,
            published_at: None,
            source_channel: None,
            source_ref: None,
            content_sha256: "sha".to_owned(),
            client_version: None,
            client_build_kind: None,
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        };
        // 记录本身的 cloud_file 可信
        assert_eq!(
            trusted_cloud_file(&catalog, Some(&record), None, None, None).as_deref(),
            Some("A1-standard.toml")
        );
        // 缺 cloud_file 时由记录里的 asset_key 定位
        record.cloud_file = None;
        record.preset_id = Some("A1/STANDARD".to_owned());
        assert_eq!(
            trusted_cloud_file(&catalog, Some(&record), None, None, None).as_deref(),
            Some("A1-standard.toml")
        );
        // 完全没有可信事实：不按文件名/内容猜
        record.preset_id = None;
        assert!(trusted_cloud_file(&catalog, Some(&record), None, None, None).is_none());
    }

    #[test]
    fn conflicting_trusted_sources_are_unresolved() {
        let catalog = catalog_with_presets();
        let mut id = identity("download", "presets-local/A1.toml", "A1_mini/fast");
        id.fixed.cloud_file = Some("A1-standard.toml".to_owned());
        id.current_version.as_mut().unwrap().asset_key = Some("A1_MINI/FAST".to_owned());
        assert!(trusted_cloud_file(&catalog, None, None, Some(&id), None).is_none());
    }
}
