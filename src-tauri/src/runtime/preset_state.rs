//! **预设统一状态机**（`preset_state`）：一份本地预设的状态、主动作、原因与展示事实。
//!
//! 版本关系、更新决策、旧布局识别、本地版本归一化都在这里一次算完；
//! IPC DTO、前端列表 / 详情 / 菜单 / 参数页只消费这一份派生结果。

use serde::{Deserialize, Serialize};

use preset::model::SourceProvenance;
use preset::PresetCompat;

use super::catalog::Catalog;
use super::download_records::DownloadRecord;
use super::identity::{self, PresetIdentity};
use super::local::{self, BasedOn, Judge};
use super::preset_scope::UpdateBinding;
use super::preset_update_policy::{
    self, LocalUpdateFacts, MetadataRepair, UpdateDecision, UpdateReason,
};
use super::source_identity::SourceIdentity;
use super::source_ledger::LocalProvenance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresetStatus {
    NotDownloaded,
    Current,
    Outdated,
    Unchanged,
    CloudOlder,
    Elsewhere,
    Unverified,
    OwnAttribution,
    Paused,
    Detached,
    ReplaceLegacy,
    CannotLocate,
    Inconsistent,
}

impl PresetStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PresetStatus::NotDownloaded => "notDownloaded",
            PresetStatus::Current => "current",
            PresetStatus::Outdated => "outdated",
            PresetStatus::Unchanged => "unchanged",
            PresetStatus::CloudOlder => "cloudOlder",
            PresetStatus::Elsewhere => "elsewhere",
            PresetStatus::Unverified => "unverified",
            PresetStatus::OwnAttribution => "ownAttribution",
            PresetStatus::Paused => "paused",
            PresetStatus::Detached => "detached",
            PresetStatus::ReplaceLegacy => "replaceLegacy",
            PresetStatus::CannotLocate => "cannotLocate",
            PresetStatus::Inconsistent => "inconsistent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresetAction {
    None,
    Download,
    Update,
    Rebuild,
}

impl PresetAction {
    pub fn as_str(self) -> &'static str {
        match self {
            PresetAction::None => "none",
            PresetAction::Download => "download",
            PresetAction::Update => "update",
            PresetAction::Rebuild => "rebuild",
        }
    }
}

/// 唯一派生的预设状态视图（跨 IPC 的稳定字段）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetStateView {
    pub status: PresetStatus,
    pub primary_action: PresetAction,
    /// 稳定原因码（内容不兼容 / 旧布局 / 来源不完整 / 版本关系说不清的原因等）
    pub reasons: Vec<String>,
    /// 版本关系（`current` / `outdated` / ...）；没有远端关系时为 `None`
    pub version_relation: Option<String>,
    pub local_version: Option<String>,
    pub source_version: Option<String>,
    pub source_identity: Option<String>,
    pub cloud_source: Option<String>,
    pub catalog_revision: Option<String>,
    pub release_tag: Option<String>,
    pub release_version: Option<String>,
    pub unverified_reason: Option<String>,
    pub compatibility: Option<String>,
    pub metadata_repairs: Vec<MetadataRepair>,
    pub legacy: bool,
    pub cloud_file: Option<String>,
}

pub struct PresetStateInput<'a> {
    pub identities: &'a [PresetIdentity],
    pub path: &'a str,
    pub file_name: &'a str,
    pub tail: Option<&'a SourceProvenance>,
    pub content_id_hint: Option<&'a str>,
    pub content: &'a PresetCompat,
    pub catalog: &'a Catalog,
    pub cloud: Option<&'a SourceIdentity>,
    pub space: &'static str,
    pub record: Option<&'a DownloadRecord>,
    pub provenance: Option<&'a LocalProvenance>,
    pub repairs: Vec<MetadataRepair>,
    pub copies_follow: bool,
}

fn reason_code(reason: &UpdateReason) -> String {
    match reason {
        UpdateReason::ContentIncompatible { compat, .. } => {
            format!("contentIncompatible:{compat}")
        }
        UpdateReason::OldLayout => "oldLayout".to_owned(),
        UpdateReason::IncompleteSource => "incompleteSource".to_owned(),
    }
}

/// 身份完整但文件尾缺字段时，补一条可修复项（不判旧版）。
fn tail_needs_repair(identity: Option<&PresetIdentity>, tail: Option<&SourceProvenance>) -> bool {
    let Some(identity) = identity else {
        return false;
    };
    let Some(version) = identity.current_version.as_ref() else {
        return false;
    };
    let has_identity_key = version.asset_key.as_deref().is_some_and(|s| !s.is_empty());
    if !has_identity_key {
        return false;
    }
    let tail_version = tail.and_then(|p| p.latest_version().or(p.origin.as_ref()));
    tail_version
        .and_then(|v| v.asset_key.as_deref())
        .map_or(true, str::is_empty)
        || tail_version
            .and_then(|v| v.release_tag.as_deref())
            .map_or(true, str::is_empty)
        || tail_version
            .and_then(|v| v.release_version.as_deref())
            .map_or(true, str::is_empty)
}

/// 唯一状态派生入口。输入只读、不做 I/O。
pub fn derive_preset_state(input: &PresetStateInput<'_>) -> PresetStateView {
    let identity = identity::resolve_path(
        input.identities,
        input.path,
        input.tail,
        input.content_id_hint,
    );
    let verdict = local::based_on(
        &Judge {
            catalog: input.catalog,
            cloud: input.cloud,
            space: input.space,
        },
        input.tail,
    );
    let assessment = preset_update_policy::assess_local_update(&LocalUpdateFacts {
        identities: input.identities,
        path: input.path,
        file_name: input.file_name,
        tail: input.tail,
        content_id_hint: input.content_id_hint,
        content: input.content,
        catalog: input.catalog,
        record: input.record,
        provenance: input.provenance,
        repairs: input.repairs.clone(),
    });
    let policy = &assessment.decision;
    let mut repairs = policy.repairs.clone();
    if tail_needs_repair(identity, input.tail) {
        repairs.push(MetadataRepair::SourceRecord);
        repairs.sort_by_key(|r| {
            MetadataRepair::ORDER
                .iter()
                .position(|x| x == r)
                .unwrap_or(usize::MAX)
        });
        repairs.dedup();
    }

    /* 本地版本权威顺序：身份当前版本 → 完整文件尾 → 判定事实。 */
    let local_version = identity
        .and_then(|i| i.current_version.as_ref())
        .and_then(|v| {
            v.preset_version
                .clone()
                .or_else(|| v.release_version.clone())
        })
        .or_else(|| {
            input
                .tail
                .and_then(|p| p.latest_version())
                .and_then(|v| v.release_version.clone())
        })
        .or_else(|| verdict.facts.source_release_version.clone());
    let source_version = identity
        .and_then(|i| i.current_version.as_ref())
        .and_then(|v| v.release_version.clone())
        .or_else(|| verdict.facts.source_release_version.clone());
    let release_tag = identity
        .and_then(|i| i.current_version.as_ref())
        .and_then(|v| v.release_tag.clone())
        .or_else(|| {
            input
                .tail
                .and_then(|p| p.latest_version().or(p.origin.as_ref()))
                .and_then(|v| v.release_tag.clone())
        });
    let release_version = identity
        .and_then(|i| i.current_version.as_ref())
        .and_then(|v| v.release_version.clone())
        .or_else(|| {
            input
                .tail
                .and_then(|p| p.latest_version().or(p.origin.as_ref()))
                .and_then(|v| v.release_version.clone())
        });

    let binding = identity.map(|i| i.effective_binding());
    let lineage_detached = input.provenance.is_some_and(|p| p.lineage_detached);
    let detached = lineage_detached
        || match binding {
            Some(UpdateBinding::Detached) => true,
            Some(UpdateBinding::Paused) | Some(UpdateBinding::Following) => false,
            None => {
                !input.copies_follow
                    && (input
                        .tail
                        .and_then(|p| p.origin.as_ref())
                        .and_then(|o| o.kind.as_deref())
                        .is_some_and(|k| matches!(k, "copy" | "duplicate" | "import"))
                        || identity
                            .and_then(|i| i.fixed.origin_kind.as_deref())
                            .is_some_and(|k| matches!(k, "copy" | "duplicate" | "import")))
            }
        };
    let paused = binding == Some(UpdateBinding::Paused);
    let own_attribution = verdict.facts.own_attribution;
    let decision = policy.decision;

    let status = if own_attribution {
        PresetStatus::OwnAttribution
    } else if paused {
        PresetStatus::Paused
    } else if detached {
        PresetStatus::Detached
    } else if decision == UpdateDecision::ReplaceLegacy {
        PresetStatus::ReplaceLegacy
    } else if decision == UpdateDecision::CannotLocate {
        PresetStatus::CannotLocate
    } else {
        match verdict.based_on {
            BasedOn::OwnAttribution => PresetStatus::OwnAttribution,
            BasedOn::Current => PresetStatus::Current,
            BasedOn::Outdated => PresetStatus::Outdated,
            BasedOn::Newer => PresetStatus::CloudOlder,
            BasedOn::Elsewhere => PresetStatus::Elsewhere,
            BasedOn::Unchanged => PresetStatus::Unchanged,
            BasedOn::Unverified => PresetStatus::Unverified,
            BasedOn::Inconsistent => PresetStatus::Inconsistent,
        }
    };

    let primary_action = match status {
        PresetStatus::Current
        | PresetStatus::OwnAttribution
        | PresetStatus::Paused
        | PresetStatus::Detached
        | PresetStatus::CloudOlder
        | PresetStatus::Elsewhere
        | PresetStatus::Unverified
        | PresetStatus::CannotLocate
        | PresetStatus::Inconsistent => PresetAction::None,
        PresetStatus::Outdated | PresetStatus::Unchanged => PresetAction::Update,
        PresetStatus::ReplaceLegacy => PresetAction::Rebuild,
        PresetStatus::NotDownloaded => PresetAction::Download,
    };

    let mut reasons: Vec<String> = policy.reasons.iter().map(reason_code).collect();
    if status == PresetStatus::Unverified {
        if let Some(r) = verdict.facts.unverified_reason {
            reasons.push(r.to_owned());
        }
    }

    PresetStateView {
        status,
        primary_action,
        reasons,
        version_relation: Some(verdict.based_on.as_str().to_owned()),
        local_version,
        source_version,
        source_identity: verdict.facts.source_ref.clone(),
        cloud_source: verdict.facts.cloud_source.clone(),
        catalog_revision: Some(input.catalog.revision.clone()),
        release_tag,
        release_version,
        unverified_reason: verdict.facts.unverified_reason.map(str::to_owned),
        compatibility: Some(input.content.kind().to_owned()),
        metadata_repairs: repairs,
        legacy: assessment.legacy.is_some(),
        cloud_file: assessment.cloud_file,
    }
}

/// 未下载的云端行：只有下载动作。
pub fn not_downloaded_state(
    release_version: Option<String>,
    release_tag: Option<String>,
) -> PresetStateView {
    PresetStateView {
        status: PresetStatus::NotDownloaded,
        primary_action: PresetAction::Download,
        reasons: Vec::new(),
        version_relation: None,
        local_version: None,
        source_version: release_version.clone(),
        source_identity: None,
        cloud_source: None,
        catalog_revision: None,
        release_tag,
        release_version,
        unverified_reason: None,
        compatibility: None,
        metadata_repairs: Vec::new(),
        legacy: false,
        cloud_file: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::catalog::Catalog;
    use crate::runtime::identity::VersionAttrs;
    use preset::PresetCompat;

    fn catalog() -> Catalog {
        Catalog::parse(
            br#"{"catalogSchema":1,"revision":"r1","catalogId":"support-ease","publishedAt":"2026-12-18T00:00:00Z","files":[{"kind":"mkp_preset","fileName":"A1.toml","path":"delivery/mkp/presets/A1.toml","machineId":"A1","versionId":"STANDARD","sha256":"abc"}]}"#,
        )
        .unwrap()
    }

    fn identity(asset_key: &str, preset_version: &str) -> PresetIdentity {
        PresetIdentity {
            id: "pid_1".to_owned(),
            path: "presets-local/A1/STANDARD/main/A1.toml".to_owned(),
            file_name: "A1.toml".to_owned(),
            logical_key: Some(asset_key.to_owned()),
            fixed: crate::runtime::identity::FixedAttrs {
                origin_kind: Some("download".to_owned()),
                ..Default::default()
            },
            track: crate::runtime::preset_scope::TrackKey::of_parts(
                Some("support-ease"),
                Some("o/r"),
                Some("main"),
            ),
            current_version: Some(VersionAttrs {
                asset_key: Some(asset_key.to_owned()),
                preset_version: Some(preset_version.to_owned()),
                release_version: Some(preset_version.to_owned()),
                release_tag: Some(format!("preset-v{preset_version}")),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn complete_identity_with_sparse_tail_is_repair_not_rebuild() {
        let cat = catalog();
        let ident = identity("A1/STANDARD", "0.0.20.8");
        let tail = SourceProvenance {
            identity_id: Some("pid_1".to_owned()),
            origin: Some(preset::model::SourceRef {
                kind: Some("download".to_owned()),
                file: Some("delivery/mkp/presets/A1.toml".to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let content = PresetCompat::Compatible;
        let state = derive_preset_state(&PresetStateInput {
            identities: &[ident],
            path: "presets-local/A1/STANDARD/main/A1.toml",
            file_name: "A1.toml",
            tail: Some(&tail),
            content_id_hint: None,
            content: &content,
            catalog: &cat,
            cloud: None,
            space: "production",
            record: None,
            provenance: None,
            repairs: vec![],
            copies_follow: false,
        });
        assert_ne!(state.status, PresetStatus::ReplaceLegacy);
        assert!(!state.legacy);
        assert_eq!(state.local_version.as_deref(), Some("0.0.20.8"));
        assert!(state
            .metadata_repairs
            .contains(&MetadataRepair::SourceRecord));
        assert_ne!(state.primary_action, PresetAction::Rebuild);
    }

    #[test]
    fn old_layout_still_requires_rebuild() {
        let cat = catalog();
        let mut ident = identity("A1/STANDARD", "0.0.20.8");
        ident.path = "presets-local/branch/A1.toml".to_owned();
        let content = PresetCompat::Compatible;
        let state = derive_preset_state(&PresetStateInput {
            identities: &[ident],
            path: "presets-local/branch/A1.toml",
            file_name: "A1.toml",
            tail: None,
            content_id_hint: None,
            content: &content,
            catalog: &cat,
            cloud: None,
            space: "production",
            record: None,
            provenance: None,
            repairs: vec![],
            copies_follow: false,
        });
        assert!(state.legacy);
        assert_eq!(state.status, PresetStatus::ReplaceLegacy);
        assert_eq!(state.primary_action, PresetAction::Rebuild);
    }

    /// 母本删除后的副本（lineage_detached）：按独立本地预设派生，不被旧 copiesFollow 开关拉回跟随
    #[test]
    fn detached_lineage_forces_detached_state() {
        let cat = catalog();
        let path = "presets-local/A1/STANDARD/main/A1.toml";
        let mut ident = identity("A1/STANDARD", "0.0.20.8");
        ident.update_binding = Some(UpdateBinding::Following);
        let content = PresetCompat::Compatible;
        let stamp = crate::runtime::source_ledger::CatalogStamp {
            catalog_id: Some("support-ease"),
            release_tag: Some("preset-v0.0.20.8"),
            release_version: Some("0.0.20.8"),
            source_channel: Some("official"),
            client_version: None,
            build_fingerprint: None,
            matched_release_version: None,
            fallback_from_version: None,
            fallback_reason: None,
            revision: "r1",
            published_at: None,
        };
        let mut provenance =
            crate::runtime::source_ledger::make_download_entry(path, None, "A1.toml", &stamp, None);
        provenance.lineage_detached = true;
        let state = derive_preset_state(&PresetStateInput {
            identities: &[ident],
            path,
            file_name: "A1.toml",
            tail: None,
            content_id_hint: None,
            content: &content,
            catalog: &cat,
            cloud: None,
            space: "production",
            record: None,
            provenance: Some(&provenance),
            repairs: vec![],
            copies_follow: true,
        });
        assert_eq!(state.status, PresetStatus::Detached);
        assert_eq!(state.primary_action, PresetAction::None);
    }
}
