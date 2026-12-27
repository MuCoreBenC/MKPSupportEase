//! **预设更新决策**：普通更新 / 移入回收站替换 / 无法定位对应新版。
//!
//! 这是唯一机械出口。任何列表、菜单、点击更新的路径都只读本模块的结论，
//! 不各自比较字段、参数值、路径或来源记录，避免后续维护者猜规则。
//!
//! # 规则优先级（自上而下）
//!
//! 1. **内容结构不兼容**：当前客户端无法继续按契约使用这份 TOML —— 字段类型不匹配、
//!    `# machine:` 头缺失、语法损坏、schema_version 不支持。普通更新走 `toml_edit` 逐键
//!    读写，未知字段（用户扩展 / 新版可选字段 / 旧段名）原样保留，不构成替换原因。
//! 2. **旧目录布局**：路径不是当前分层布局。即使内容结构兼容，也需要通过
//!    「移入回收站并更新」换到新目录、新身份。
//! 3. **来源不完整**：缺少资产键/更新线等关键映射，但通过可信记录仍能定位云端目标时，
//!    走替换；定位不到就走「无法定位」，不按文件名猜测。
//! 4. **可修复管理元数据**：下载时间、最近事务、客户端版本/构建类型、来源账备注、
//!    缺失基线镜像、可由可信记录恢复的别名等，不构成替换原因，在普通更新时补齐。
//!
//! 用户是否修改过参数、备注、历史只影响替换框的附加提醒，不参与本模块的触发判定。
//! 字段数量差异、正常参数值差异同样不参与替换判定。

use serde::{Deserialize, Serialize};

use preset::model::SourceProvenance;
use preset::PresetCompat;

use super::catalog::Catalog;
use super::download_records::DownloadRecord;
use super::identity::{self, PresetIdentity};
use super::preset_legacy::{self, LegacyReason};
use super::source_ledger::LocalProvenance;

/// 三档更新决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateDecision {
    /// 内容兼容、布局/来源正常：走既有参数同步更新，并顺手修复可修复管理元数据。
    NormalUpdate,
    /// 需要用户确认「移入回收站并更新」。
    ReplaceLegacy,
    /// 需要替换但无法可信地确定云端对应文件：明确提示，不盲目替换。
    CannotLocate,
}

/// 触发替换处理的原因（按重要程度排序）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateReason {
    /// 内容结构不兼容（当前客户端读不动这份 TOML 结构）
    ContentIncompatible {
        /// 稳定分类名：unknownKey / missingRequired / typeMismatch / missingMachine /
        /// syntax / unsupportedSchema
        compat: String,
        /// 出问题的键或 schema 版本，可空
        detail: Option<String>,
    },
    /// 旧目录布局（不是新分层路径）
    OldLayout,
    /// 来源映射不完整（缺资产键/更新线等关键关联）
    IncompleteSource,
}

/// 可在普通更新中安全补全的管理元数据；不触发替换。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MetadataRepair {
    DownloadTime,
    ClientVersion,
    ClientBuildKind,
    DownloadRecord,
    PresetVersion,
    CompatibilitySnapshot,
    SourceLedgerNote,
    BaselineMirror,
    IdentityAlias,
    LogicalKey,
    Upstream,
    /// 文件尾来源记录缺字段（身份已完整时的可修复缺项）
    SourceRecord,
}

impl MetadataRepair {
    /// 统一顺序，保证同一份输入产出稳定结果。
    pub const ORDER: &'static [MetadataRepair] = &[
        MetadataRepair::DownloadRecord,
        MetadataRepair::DownloadTime,
        MetadataRepair::ClientVersion,
        MetadataRepair::ClientBuildKind,
        MetadataRepair::PresetVersion,
        MetadataRepair::CompatibilitySnapshot,
        MetadataRepair::SourceLedgerNote,
        MetadataRepair::BaselineMirror,
        MetadataRepair::IdentityAlias,
        MetadataRepair::LogicalKey,
        MetadataRepair::Upstream,
        MetadataRepair::SourceRecord,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            MetadataRepair::DownloadTime => "downloadTime",
            MetadataRepair::ClientVersion => "clientVersion",
            MetadataRepair::ClientBuildKind => "clientBuildKind",
            MetadataRepair::DownloadRecord => "downloadRecord",
            MetadataRepair::PresetVersion => "presetVersion",
            MetadataRepair::CompatibilitySnapshot => "compatibilitySnapshot",
            MetadataRepair::SourceLedgerNote => "sourceLedgerNote",
            MetadataRepair::BaselineMirror => "baselineMirror",
            MetadataRepair::IdentityAlias => "identityAlias",
            MetadataRepair::LogicalKey => "logicalKey",
            MetadataRepair::Upstream => "upstream",
            MetadataRepair::SourceRecord => "sourceRecord",
        }
    }
}

/// 决策输入：只接受已经读取/探测好的事实，本函数不做 I/O、不联网。
#[derive(Debug, Clone)]
pub struct UpdatePolicyInput<'a> {
    /// 本地预设 TOML 的内容结构探针结果。
    pub content: &'a PresetCompat,
    /// 只读旧布局 / 不完整来源识别结果。
    pub legacy: Option<LegacyReason>,
    /// 可信来源解析出的云端对应文件名；`None` = 无法定位。
    pub cloud_target: Option<&'a str>,
    /// 检测到的可修复管理元数据（调用方按同一口径收集）。
    pub repairs: Vec<MetadataRepair>,
}

/// 机械判定结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePolicyDecision {
    pub decision: UpdateDecision,
    pub reasons: Vec<UpdateReason>,
    pub repairs: Vec<MetadataRepair>,
    /// 云端对应文件名（可信映射得到时返回，供替换/提示使用）
    pub cloud_file: Option<String>,
}

fn content_reason(compat: &PresetCompat) -> Option<UpdateReason> {
    match compat {
        PresetCompat::Compatible => None,
        // 未知键（用户扩展字段 / 新版可选字段 / 旧段名）由 toml_edit 保真读写原样保留，
        // 不改变任何已有字段的解释，不构成替换原因，按普通更新处理。
        PresetCompat::UnknownKey { .. } => None,
        PresetCompat::MissingRequired { key } => Some(UpdateReason::ContentIncompatible {
            compat: compat.kind().to_owned(),
            detail: Some(key.clone()),
        }),
        PresetCompat::TypeMismatch { key } => Some(UpdateReason::ContentIncompatible {
            compat: compat.kind().to_owned(),
            detail: (!key.is_empty()).then(|| key.clone()),
        }),
        PresetCompat::MissingMachine => Some(UpdateReason::ContentIncompatible {
            compat: compat.kind().to_owned(),
            detail: None,
        }),
        PresetCompat::Syntax => Some(UpdateReason::ContentIncompatible {
            compat: compat.kind().to_owned(),
            detail: None,
        }),
        PresetCompat::UnsupportedSchema { version } => Some(UpdateReason::ContentIncompatible {
            compat: compat.kind().to_owned(),
            detail: Some(version.to_string()),
        }),
    }
}

fn normalize_cloud_target(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 收集替换原因：内容结构不兼容优先，其后是旧布局、来源不完整。
pub fn collect_reasons(content: &PresetCompat, legacy: Option<LegacyReason>) -> Vec<UpdateReason> {
    let mut out = Vec::new();
    if let Some(reason) = content_reason(content) {
        out.push(reason);
    }
    match legacy {
        Some(LegacyReason::OldLayout) => out.push(UpdateReason::OldLayout),
        Some(LegacyReason::IncompleteSource) => out.push(UpdateReason::IncompleteSource),
        None => {}
    }
    out
}

/// 按规则优先级给出唯一结论。
pub fn decide(input: &UpdatePolicyInput<'_>) -> UpdatePolicyDecision {
    let reasons = collect_reasons(input.content, input.legacy);
    let cloud_file = normalize_cloud_target(input.cloud_target);
    let mut repairs = input.repairs.clone();
    repairs.sort_by_key(|r| {
        MetadataRepair::ORDER
            .iter()
            .position(|x| x == r)
            .unwrap_or(usize::MAX)
    });
    repairs.dedup();

    if reasons.is_empty() {
        return UpdatePolicyDecision {
            decision: UpdateDecision::NormalUpdate,
            reasons,
            repairs,
            cloud_file,
        };
    }
    if cloud_file.is_some() {
        return UpdatePolicyDecision {
            decision: UpdateDecision::ReplaceLegacy,
            reasons,
            repairs,
            cloud_file,
        };
    }
    UpdatePolicyDecision {
        decision: UpdateDecision::CannotLocate,
        reasons,
        repairs,
        cloud_file: None,
    }
}

/// 本地一份预设的更新决策输入：全部是调用方已经读到的事实，这里不做 I/O。
pub struct LocalUpdateFacts<'a> {
    pub identities: &'a [PresetIdentity],
    pub path: &'a str,
    pub file_name: &'a str,
    /// 文件尾 `[mkp_source]`；身份锚点与旧布局识别都只认它。
    pub tail: Option<&'a SourceProvenance>,
    pub content_id_hint: Option<&'a str>,
    pub content: &'a PresetCompat,
    pub catalog: &'a Catalog,
    pub record: Option<&'a DownloadRecord>,
    pub provenance: Option<&'a LocalProvenance>,
    pub repairs: Vec<MetadataRepair>,
}

/// 列表与「移入回收站并更新」命令共用的评估结果，避免两处各自拼输入后结论相反。
pub struct LocalUpdateAssessment {
    pub decision: UpdatePolicyDecision,
    pub legacy: Option<LegacyReason>,
    pub cloud_file: Option<String>,
}

/// 统一身份解析、旧布局识别、可信云端映射与机械决策的唯一入口。
pub fn assess_local_update(facts: &LocalUpdateFacts<'_>) -> LocalUpdateAssessment {
    let identity = identity::resolve_path(
        facts.identities,
        facts.path,
        facts.tail,
        facts.content_id_hint,
    );
    let legacy = preset_legacy::detect(identity, facts.tail, facts.path, facts.file_name);
    let cloud_file = preset_legacy::trusted_cloud_file(
        facts.catalog,
        facts.record,
        facts.provenance,
        identity,
        facts.tail,
    );
    let decision = decide(&UpdatePolicyInput {
        content: facts.content,
        legacy,
        cloud_target: cloud_file.as_deref(),
        repairs: facts.repairs.clone(),
    });
    LocalUpdateAssessment {
        decision,
        legacy,
        cloud_file,
    }
}

/// 把「溯源视图 `missing` 列表」和两个显式事实映射成管理元数据修复清单。
///
/// 只用于普通更新（`NormalUpdate`）时补齐，不代表内容结构不兼容。
pub fn repairs_from_facts(
    missing: &[String],
    baseline_missing: bool,
    ledger_missing: bool,
) -> Vec<MetadataRepair> {
    let mut out = Vec::new();
    for item in missing {
        let mapped = match item.as_str() {
            "downloadRecord" => Some(MetadataRepair::DownloadRecord),
            "downloadTime" => Some(MetadataRepair::DownloadTime),
            "clientVersion" => Some(MetadataRepair::ClientVersion),
            "clientBuildKind" => Some(MetadataRepair::ClientBuildKind),
            "presetVersion" => Some(MetadataRepair::PresetVersion),
            "compatibilitySnapshot" => Some(MetadataRepair::CompatibilitySnapshot),
            _ => None,
        };
        if let Some(m) = mapped {
            out.push(m);
        }
    }
    if ledger_missing {
        out.push(MetadataRepair::SourceLedgerNote);
    }
    if baseline_missing {
        out.push(MetadataRepair::BaselineMirror);
    }
    out.sort_by_key(|r| {
        MetadataRepair::ORDER
            .iter()
            .position(|x| x == r)
            .unwrap_or(usize::MAX)
    });
    out.dedup();
    out
}

/// 是否因为内容结构本身不兼容而需要处理（与旧目录布局区分开，供 UI/文案使用）。
pub fn has_content_incompatibility(reasons: &[UpdateReason]) -> bool {
    reasons
        .iter()
        .any(|r| matches!(r, UpdateReason::ContentIncompatible { .. }))
}

/// 是否属于旧目录/旧来源处理（管理结构触发，而非内容结构触发）。
pub fn has_legacy_management_reason(reasons: &[UpdateReason]) -> bool {
    reasons
        .iter()
        .any(|r| matches!(r, UpdateReason::OldLayout | UpdateReason::IncompleteSource))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> PresetCompat {
        PresetCompat::Compatible
    }

    #[test]
    fn serialized_reason_shapes_are_machine_readable() {
        assert_eq!(
            serde_json::to_string(&UpdateReason::OldLayout).unwrap(),
            r#"{"kind":"oldLayout"}"#
        );
        let detailed = serde_json::to_value(UpdateReason::ContentIncompatible {
            compat: "unknownKey".to_owned(),
            detail: Some("k".to_owned()),
        })
        .unwrap();
        assert_eq!(detailed["kind"], "contentIncompatible");
        assert_eq!(detailed["compat"], "unknownKey");
        assert_eq!(detailed["detail"], "k");
    }

    #[test]
    fn compatible_new_layout_is_normal_update_with_no_reasons() {
        let content = ok();
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: None,
            cloud_target: Some("A1_MINI-standard.toml"),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::NormalUpdate);
        assert!(d.reasons.is_empty());
        assert_eq!(d.cloud_file.as_deref(), Some("A1_MINI-standard.toml"));
    }

    #[test]
    fn compatible_with_repairable_metadata_stays_normal_update() {
        let content = ok();
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: None,
            cloud_target: Some("A1_MINI-standard.toml"),
            repairs: vec![MetadataRepair::BaselineMirror, MetadataRepair::DownloadTime],
        });
        assert_eq!(d.decision, UpdateDecision::NormalUpdate);
        assert!(d.reasons.is_empty());
        assert_eq!(
            d.repairs,
            vec![MetadataRepair::DownloadTime, MetadataRepair::BaselineMirror]
        );
    }

    #[test]
    fn old_layout_replaces_even_when_content_is_compatible() {
        let content = ok();
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: Some(LegacyReason::OldLayout),
            cloud_target: Some("A1-standard.toml"),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::ReplaceLegacy);
        assert_eq!(d.reasons, vec![UpdateReason::OldLayout]);
        assert!(!has_content_incompatibility(&d.reasons));
        assert!(has_legacy_management_reason(&d.reasons));
    }

    #[test]
    fn incomplete_source_replaces_when_cloud_target_is_known() {
        let content = ok();
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: Some(LegacyReason::IncompleteSource),
            cloud_target: Some("A1-standard.toml"),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::ReplaceLegacy);
        assert_eq!(d.reasons, vec![UpdateReason::IncompleteSource]);
    }

    #[test]
    fn incompatible_content_replaces_and_records_detail() {
        let content = PresetCompat::TypeMismatch {
            key: "toolhead.speed_limit".to_owned(),
        };
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: None,
            cloud_target: Some("A1-standard.toml"),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::ReplaceLegacy);
        assert_eq!(
            d.reasons,
            vec![UpdateReason::ContentIncompatible {
                compat: "typeMismatch".to_owned(),
                detail: Some("toolhead.speed_limit".to_owned()),
            }]
        );
        assert!(has_content_incompatibility(&d.reasons));
    }

    #[test]
    fn unknown_key_stays_normal_update_and_is_preserved() {
        // 用户扩展字段 / 新版可选字段 / 旧段名都报 UnknownKey：原样保留，不替换。
        for key in ["legacy_knob", "my_custom_setting", "compat_probe"] {
            let content = PresetCompat::UnknownKey {
                key: key.to_owned(),
            };
            let d = decide(&UpdatePolicyInput {
                content: &content,
                legacy: None,
                cloud_target: Some("A1-standard.toml"),
                repairs: vec![],
            });
            assert_eq!(
                d.decision,
                UpdateDecision::NormalUpdate,
                "未知键 {key} 不该触发替换"
            );
            assert!(d.reasons.is_empty(), "未知键 {key} 不该产生替换原因");
            assert!(!has_content_incompatibility(&d.reasons));
        }
    }

    #[test]
    fn content_reason_outranks_layout_reason() {
        let content = PresetCompat::TypeMismatch {
            key: "toolhead.speed_limit".to_owned(),
        };
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: Some(LegacyReason::OldLayout),
            cloud_target: Some("A1-standard.toml"),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::ReplaceLegacy);
        assert_eq!(d.reasons.len(), 2);
        assert!(matches!(
            d.reasons[0],
            UpdateReason::ContentIncompatible { .. }
        ));
        assert_eq!(d.reasons[1], UpdateReason::OldLayout);
    }

    #[test]
    fn cannot_locate_when_replacement_is_needed_but_target_unknown() {
        let content = ok();
        for legacy in [
            Some(LegacyReason::OldLayout),
            Some(LegacyReason::IncompleteSource),
        ] {
            let d = decide(&UpdatePolicyInput {
                content: &content,
                legacy,
                cloud_target: None,
                repairs: vec![],
            });
            assert_eq!(d.decision, UpdateDecision::CannotLocate);
            assert!(d.cloud_file.is_none());
        }
        let bad = PresetCompat::MissingMachine;
        let d = decide(&UpdatePolicyInput {
            content: &bad,
            legacy: None,
            cloud_target: Some("   "),
            repairs: vec![],
        });
        assert_eq!(d.decision, UpdateDecision::CannotLocate);
        assert_eq!(d.reasons.len(), 1);
    }

    #[test]
    fn missing_machine_syntax_and_unsupported_schema_are_content_reasons() {
        for content in [
            PresetCompat::MissingMachine,
            PresetCompat::Syntax,
            PresetCompat::UnsupportedSchema { version: 9 },
        ] {
            assert!(content_reason(&content).is_some());
        }
        assert!(content_reason(&PresetCompat::Compatible).is_none());
        assert!(
            content_reason(&PresetCompat::UnknownKey {
                key: "future_knob".to_owned(),
            })
            .is_none(),
            "未知键不是内容结构不兼容"
        );
    }

    #[test]
    fn repair_order_is_stable_and_deduplicated() {
        let content = ok();
        let d = decide(&UpdatePolicyInput {
            content: &content,
            legacy: None,
            cloud_target: None,
            repairs: vec![
                MetadataRepair::Upstream,
                MetadataRepair::DownloadTime,
                MetadataRepair::Upstream,
            ],
        });
        assert_eq!(
            d.repairs,
            vec![MetadataRepair::DownloadTime, MetadataRepair::Upstream]
        );
    }

    #[test]
    fn missing_facts_map_to_repairable_metadata_only() {
        let missing = vec![
            "compatibilitySnapshot".to_owned(),
            "downloadRecord".to_owned(),
            "downloadTime".to_owned(),
            "unknownThing".to_owned(),
        ];
        let got = repairs_from_facts(&missing, true, true);
        assert_eq!(
            got,
            vec![
                MetadataRepair::DownloadRecord,
                MetadataRepair::DownloadTime,
                MetadataRepair::CompatibilitySnapshot,
                MetadataRepair::SourceLedgerNote,
                MetadataRepair::BaselineMirror,
            ]
        );
        assert!(!got.contains(&MetadataRepair::LogicalKey));
    }

    #[test]
    fn shared_assessment_follows_file_tail_identity_anchor() {
        let path = "presets-local/A1/x.toml";
        let mut duplicate = PresetIdentity {
            id: "pid_dup".to_owned(),
            path: path.to_owned(),
            file_name: "x.toml".to_owned(),
            ..Default::default()
        };
        duplicate.fixed.origin_kind = Some("duplicate".to_owned());
        let mut download = PresetIdentity {
            id: "pid_dl".to_owned(),
            path: path.to_owned(),
            file_name: "x.toml".to_owned(),
            ..Default::default()
        };
        download.fixed.origin_kind = Some("download".to_owned());
        let tail = SourceProvenance {
            identity_id: Some("pid_dl".to_owned()),
            ..Default::default()
        };
        let catalog = Catalog::parse(br#"{"catalogSchema":1,"revision":"r","files":[]}"#).unwrap();
        let content = ok();
        let got = assess_local_update(&LocalUpdateFacts {
            identities: &[duplicate, download],
            path,
            file_name: "x.toml",
            tail: Some(&tail),
            content_id_hint: None,
            content: &content,
            catalog: &catalog,
            record: None,
            provenance: None,
            repairs: vec![],
        });
        assert_eq!(got.legacy, Some(LegacyReason::IncompleteSource));
    }
}
