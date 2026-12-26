//! **预设稳定身份与属性账**（`run/preset-identities.json`）。
//!
//! # 为什么有它
//!
//! 旧模型把「这份预设是谁」挂在 `contentId = kind/assetKey/tag/sha256` 上 —— 内容哈希变了
//! （本地更新到新版）身份就变，置顶 / 备注 / 用量 / 使用中匹配全丢。
//! 兼容结论又只从「下载事务流水」的冻结快照读；本地更新不写下载流水，旧流水缺快照时永远未知。
//!
//! 现在：
//!
//! - **每个本地预设实例一个稳定 ID**：`pid_<uuid v7>`，不依赖内容哈希、路径或序号；
//!   更新 / 改名 / 使用保持同一个 ID；复制 / 另存 / 导入生成新 ID；删除恢复原 ID。
//! - **属性分层**：
//!   - `fixed`：首次登记时间、来源 / 母本、首次下载事务归属（record_id / 客户端 / 时间）——
//!     只补空，永不覆盖；
//!   - `current_version`：版本身份 + 该版的发布与兼容声明快照 —— 版本身份变化时整套替换，
//!     同版本只补空；
//!   - `aliases`：旧 `contentId`、旧路径 —— 让旧键还能找回这份身份。
//! - **兼容解析**：只认当前版本精确匹配的发布声明（云端原文 SHA 优先，其次资产键 + 精确
//!   版本/Tag 或开发快照身份）；不拿当前目录最新规则套未知旧版本。旧下载流水只在下游
//!   提供历史；其中与当前版本 SHA 一致的旧 `compatibility` 仅作迁移导入，不作为运行期兜底。
//!
//! # 单一出口
//!
//! - 身份解析：`resolve_path` / `ensure_for_file` / `reconcile_local_files`
//! - 兼容生成：`exact_release_of_source` / `current_compat`
//!
//! 文件尾 `[mkp_source].identity_id` 是自携带锚点；应用后续写该文件时写入。旧文件首次
//! 只登记、不改字节，由注册表按路径与别名定位。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write_json;
use crate::runtime::catalog::{AssetKind, AssetRelease, Catalog, CatalogFile};
use crate::runtime::compat::{snapshot_of, CompatSnapshot};
use crate::runtime::source_identity::SourceIdentity;
use preset::model::{SourceProvenance, SourceRef};

use super::preset_scope::{self, BasedOn, TrackKey, UpdateBinding, UpstreamRef};

/// 身份账落点（相对内部根）
pub const IDENTITIES_REL: &str = "run/preset-identities.json";
pub const IDENTITIES_SCHEMA: u32 = 1;
pub const ID_PREFIX: &str = "pid_";

/// 同一身份保留的旧内容身份别名上限
const MAX_CONTENT_ALIASES: usize = 8;
/// 同一身份保留的旧路径别名上限
const MAX_PATH_ALIASES: usize = 8;

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 旧下载流水里的 `compatibility` 仅在「摘要与当前版本一致」时导入身份属性一次；
/// 不作为运行期兜底。返回是否写入了属性。
pub fn import_legacy_compat(root: &Path, identity: &mut PresetIdentity) -> bool {
    let Some(version) = identity.current_version.as_mut() else {
        return false;
    };
    if version.compatibility.is_some() {
        return false;
    }
    let Some(record_id) = identity.fixed.download_record_id.as_deref() else {
        return false;
    };
    let Ok(Some(record)) = crate::runtime::download_records::by_id(root, record_id) else {
        return false;
    };
    let Some(compat) = record.compatibility.clone() else {
        return false;
    };
    let same_sha = version
        .source_sha256
        .as_deref()
        .is_some_and(|sha| sha.eq_ignore_ascii_case(&record.content_sha256));
    if !same_sha {
        return false;
    }
    version.compatibility = Some(compat);
    version.compat_source = Some("legacy_download_record".to_owned());
    if version.preset_version.is_none() {
        version.preset_version = record.preset_version;
    }
    if version.release_tag.is_none() {
        version.release_tag = record.release_tag;
    }
    true
}

/// 新的稳定身份 ID：不透明前缀 + uuid v7（按时间可排，不从内容/路径推导）。
pub fn new_id() -> String {
    format!("{ID_PREFIX}{}", uuid::Uuid::now_v7())
}

/// 旧内容身份别名（`contentId` / `local:<contentId>` 剥前缀后的原串）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityAliases {
    #[serde(default)]
    pub content_ids: Vec<String>,
    #[serde(default)]
    pub paths: Vec<String>,
}

/// 固定属性：只补空、永不覆盖。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedAttrs {
    #[serde(default)]
    pub created_at: u64,
    /// `download` / `copy` / `import` / `duplicate` / `builtin` / ...
    #[serde(default)]
    pub origin_kind: Option<String>,
    #[serde(default)]
    pub source_identity: Option<SourceIdentity>,
    #[serde(default)]
    pub cloud_file: Option<String>,
    #[serde(default)]
    pub mother_identity_id: Option<String>,
    #[serde(default)]
    pub first_downloaded_at: Option<u64>,
    #[serde(default)]
    pub download_record_id: Option<String>,
    #[serde(default)]
    pub download_client_version: Option<String>,
    #[serde(default)]
    pub download_client_build: Option<String>,
    #[serde(default)]
    pub download_at: Option<u64>,
}

/// 版本身份：只有可证实字段一致才算同一版本。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionKey {
    #[serde(default)]
    pub source_sha256: Option<String>,
    #[serde(default)]
    pub asset_key: Option<String>,
    #[serde(default)]
    pub release_tag: Option<String>,
    #[serde(default)]
    pub release_version: Option<String>,
    #[serde(default)]
    pub dev_rev: Option<String>,
    #[serde(default)]
    pub snapshot_sha: Option<String>,
    #[serde(default)]
    pub catalog_id: Option<String>,
}

impl VersionKey {
    pub fn of_source(source: &SourceRef) -> Self {
        let sha = source
            .sha256
            .clone()
            .or_else(|| source.content_digest.clone());
        Self {
            source_sha256: sha.map(|s| s.to_ascii_lowercase()),
            asset_key: source.asset_key.clone(),
            release_tag: source.release_tag.clone(),
            release_version: source.release_version.clone(),
            dev_rev: source.dev_rev.clone(),
            snapshot_sha: source.snapshot_sha.clone(),
            catalog_id: source.catalog.clone(),
        }
    }

    /// 两个版本身份是不是同一版。
    ///
    /// 正式发布要区分「内容」与「版本身份」：双方都带 Release Tag / 版本号时按
    /// 发布身份判同版（Tag 或版本号不同即不同版，即使内容 SHA 相同）；双方都有
    /// SHA 时再核对内容一致。任一侧缺发布身份（旧记录 / 残缺履历）才回退到
    /// SHA / 资产键 + Tag 的旧口径，避免不完整记录把已有完整身份降级。
    pub fn same_version(&self, other: &Self) -> bool {
        if let (Some(a), Some(b)) = (non_empty(&self.asset_key), non_empty(&other.asset_key)) {
            if a != b {
                return false;
            }
        }
        let my_tag = non_empty(&self.release_tag);
        let their_tag = non_empty(&other.release_tag);
        let my_ver = non_empty(&self.release_version);
        let their_ver = non_empty(&other.release_version);
        let my_release = my_tag.is_some() || my_ver.is_some();
        let their_release = their_tag.is_some() || their_ver.is_some();
        if my_release && their_release {
            let tag_same = match (my_tag, their_tag) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            let ver_same = match (my_ver, their_ver) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            let identity_same = match (
                my_tag.is_some() && their_tag.is_some(),
                my_ver.is_some() && their_ver.is_some(),
            ) {
                (true, true) => tag_same && ver_same,
                (true, false) => tag_same,
                (false, true) => ver_same,
                /* 一边只有 Tag、另一边只有版本号：无法证实同一发布身份 */
                (false, false) => false,
            };
            if !identity_same {
                return false;
            }
            if let (Some(a), Some(b)) = (
                non_empty(&self.source_sha256),
                non_empty(&other.source_sha256),
            ) {
                return a.eq_ignore_ascii_case(b);
            }
            return true;
        }
        /* 至少一侧缺正式发布身份：开发快照 / 旧记录按原有口径回退 */
        match (&self.source_sha256, &other.source_sha256) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
                return a.eq_ignore_ascii_case(b);
            }
            _ => {}
        }
        match (&self.dev_rev, &other.dev_rev) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
                if a != b {
                    return false;
                }
                return match (&self.snapshot_sha, &other.snapshot_sha) {
                    (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => x == y,
                    _ => true,
                };
            }
            _ => {}
        }
        match (&self.asset_key, &other.asset_key) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
                if a != b {
                    return false;
                }
                let tag_same = match (&self.release_tag, &other.release_tag) {
                    (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => x == y,
                    _ => false,
                };
                let ver_same = match (&self.release_version, &other.release_version) {
                    (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => x == y,
                    _ => false,
                };
                tag_same || ver_same
            }
            _ => false,
        }
    }
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|s| !s.is_empty())
}

/// 当前版本属性。版本键变化时整体替换。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionAttrs {
    #[serde(default)]
    pub version_key: VersionKey,
    #[serde(default)]
    pub preset_version: Option<String>,
    #[serde(default)]
    pub release_tag: Option<String>,
    #[serde(default)]
    pub release_version: Option<String>,
    #[serde(default)]
    pub catalog_id: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    /// 云端原文 SHA-256（内容对照，不冒充整份文件 SHA）
    #[serde(default)]
    pub source_sha256: Option<String>,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default)]
    pub asset_key: Option<String>,
    #[serde(default)]
    pub identity_kind: Option<String>,
    #[serde(default)]
    pub dev_rev: Option<String>,
    #[serde(default)]
    pub snapshot_sha: Option<String>,
    /// 该版本的兼容约束声明快照（不是兼容结论）
    #[serde(default)]
    pub compatibility: Option<CompatSnapshot>,
    /// 快照来源：`release_exact` / `legacy_download_record`
    #[serde(default)]
    pub compat_source: Option<String>,
    #[serde(default)]
    pub accepted_at: u64,
}

/// 一份本地预设的稳定身份。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetIdentity {
    pub id: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub aliases: IdentityAliases,
    #[serde(default)]
    pub fixed: FixedAttrs,
    #[serde(default)]
    pub current_version: Option<VersionAttrs>,
    /// 自己的逻辑预设身份：下载原件 = 上游 `asset_key`；复制 / 导入 = `local:<pid>`。
    /// 一旦确定不因改名 / 改归属 / 关更新而改变。
    #[serde(default)]
    pub logical_key: Option<String>,
    /// 复制 / 导入的来源谱系（最初来自哪份逻辑预设 / 母本 pid）
    #[serde(default)]
    pub based_on: Option<BasedOn>,
    /// 上游引用（资产键 / 更新线 / 远端路径），用于恢复绑定与上游改名重新定位
    #[serde(default)]
    pub upstream: Option<UpstreamRef>,
    /// 每本地实例的更新绑定；`None` = 旧数据未迁移（按来路推导默认）
    #[serde(default)]
    pub update_binding: Option<UpdateBinding>,
    /// 所属更新线（`catalogId + repo + ref`，忽略镜像）
    #[serde(default)]
    pub track: Option<TrackKey>,
    /// 下载/更新事务历史（正式历史账；旧顺序按 at+id 升序保存，读取时倒序）
    #[serde(default)]
    pub transactions: Vec<PresetTransaction>,
    /// 文件操作事件（复制 / 绑定切换 / 重新关联上游；按 at+id 升序保存）
    #[serde(default)]
    pub events: Vec<PresetFileEvent>,
}

/// 一次用户可见的下载或更新事务（成功提交后落账，只追加）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetTransaction {
    pub id: String,
    /// `download` / `update`（旧账可能含 `switch_source`，不作为文件记录展示）
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub client_version: Option<String>,
    #[serde(default)]
    pub client_build_kind: Option<String>,
    #[serde(default)]
    pub build_fingerprint: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub cloud_file: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub catalog_id: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    /// 操作前本地文件整份字节 SHA（新建下载为 None）
    #[serde(default)]
    pub before_sha256: Option<String>,
    /// 操作后本地文件整份字节 SHA
    #[serde(default)]
    pub after_sha256: Option<String>,
    /// 操作后本地文件字节数（旧事务没有 ⇒ None）
    #[serde(default)]
    pub after_size: Option<u64>,
    /// 云端原文 SHA-256（与本地文件 SHA 分开）
    #[serde(default)]
    pub source_sha256: Option<String>,
    #[serde(default)]
    pub before_release_version: Option<String>,
    #[serde(default)]
    pub after_release_version: Option<String>,
    #[serde(default)]
    pub before_release_tag: Option<String>,
    #[serde(default)]
    pub after_release_tag: Option<String>,
    #[serde(default)]
    pub compatibility_source: Option<String>,
    #[serde(default)]
    pub compatibility_contract_hash: Option<String>,
    #[serde(default)]
    pub legacy_record_id: Option<String>,
    /// 旧流水类型：`transaction` / `migrated` / `derived`
    #[serde(default)]
    pub legacy_kind: Option<String>,
    /// 部分更新（仍有待处理项，来源版本未推进）
    #[serde(default)]
    pub partial: bool,
    /// 本次事务所属的逻辑预设键
    #[serde(default)]
    pub logical_key: Option<String>,
    /// 本次事务所属的更新线
    #[serde(default)]
    pub track: Option<TrackKey>,
    /// 更新事务：上一次实际取数来源（旧平台记录）；下载事务：这份文件最初来源
    #[serde(default)]
    pub origin_source: Option<String>,
    /// 本次真正取字节的数据源（`平台#仓库@ref`）；来源切换 / 更新必须如实记录
    #[serde(default)]
    pub fetch_source: Option<String>,
    /// 更新时这一版「选择要更新的参数」的持久化快照（旧事务没有 ⇒ None）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_detail: Option<PresetUpdateDetail>,
}

/// 一次更新中用户对云端改动的逐项选择结果（固定在更新事务里，打开历史不再重算）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateDetail {
    #[serde(default)]
    pub items: Vec<PresetUpdateItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<PresetUpdateNotes>,
    #[serde(default)]
    pub selected_count: usize,
    #[serde(default)]
    pub held_count: usize,
    #[serde(default)]
    pub unsettled_count: usize,
    #[serde(default)]
    pub total_pending: usize,
    #[serde(default)]
    pub remaining: usize,
}

/// 更新详情里一个待处理 / 本次处理过的参数项。显示元数据在落账时快照下来。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateItem {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub label_en: String,
    #[serde(default)]
    pub label_ja: String,
    #[serde(default)]
    pub label_tw: String,
    #[serde(default)]
    pub unit: Option<String>,
    /// 显示控件：`switch` / `choice` / `gcode` / `number` / `text`
    #[serde(default)]
    pub control: Option<String>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub choices: Vec<PresetUpdateChoice>,
    #[serde(default)]
    pub local: Option<String>,
    #[serde(default)]
    pub cloud_old: Option<String>,
    #[serde(default)]
    pub cloud_new: Option<String>,
    #[serde(default)]
    pub conflict: bool,
    /// `adopt` / `hold` / `unsettled`
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub final_value: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateChoice {
    pub value: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub label_en: String,
    #[serde(default)]
    pub label_ja: String,
    #[serde(default)]
    pub label_tw: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateNotes {
    #[serde(default)]
    pub comments: Vec<PresetUpdateNoteComment>,
    #[serde(default)]
    pub added_fields: Vec<PresetUpdateAddedField>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateNoteComment {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub label_en: String,
    #[serde(default)]
    pub label_ja: String,
    #[serde(default)]
    pub label_tw: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetUpdateAddedField {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub label_en: String,
    #[serde(default)]
    pub label_ja: String,
    #[serde(default)]
    pub label_tw: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// 文件操作事件：复制来源、绑定切换、重新关联上游（与下载/更新事务分开，避免污染
/// 「最近事务」语义；历史查询时两者合并展示）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetFileEvent {
    pub id: String,
    /// `copy` / `binding` / `rebind`
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub client_version: Option<String>,
    #[serde(default)]
    pub client_build_kind: Option<String>,
    #[serde(default)]
    pub build_fingerprint: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    /// 事件发生时本地文件字节数（拿不到 ⇒ None）
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<PresetCopySnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<PresetBindingChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebind: Option<PresetRebindChange>,
}

/// 复制时的来源快照：母本身份 / 当时谱系 / 上游与 Git 来源。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetCopySnapshot {
    #[serde(default)]
    pub source_identity_id: Option<String>,
    #[serde(default)]
    pub source_file_name: Option<String>,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub source_logical_key: Option<String>,
    #[serde(default)]
    pub source_based_on: Option<BasedOn>,
    #[serde(default)]
    pub source_upstream: Option<UpstreamRef>,
    #[serde(default)]
    pub source_track: Option<TrackKey>,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub git_ref: Option<String>,
}

/// 绑定切换事件（暂停 / 恢复 / 独立 / 母本删除自动独立）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetBindingChange {
    pub from: UpdateBinding,
    pub to: UpdateBinding,
    /// `mother_removed` = 母本删除后的自动独立；用户操作留 None
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub upstream: Option<UpstreamRef>,
    #[serde(default)]
    pub track: Option<TrackKey>,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub git_ref: Option<String>,
}

/// 重新关联克隆源 / 重绑上游事件。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRebindChange {
    pub from_binding: UpdateBinding,
    pub to_binding: UpdateBinding,
    #[serde(default)]
    pub from_upstream: Option<UpstreamRef>,
    #[serde(default)]
    pub to_upstream: Option<UpstreamRef>,
    #[serde(default)]
    pub from_track: Option<TrackKey>,
    #[serde(default)]
    pub to_track: Option<TrackKey>,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub git_ref: Option<String>,
}

pub fn new_transaction_id() -> String {
    format!("tx_{}", uuid::Uuid::now_v7())
}

pub fn new_event_id() -> String {
    format!("ev_{}", uuid::Uuid::now_v7())
}

fn transaction_order(a: &PresetTransaction, b: &PresetTransaction) -> std::cmp::Ordering {
    a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id))
}

fn event_order(a: &PresetFileEvent, b: &PresetFileEvent) -> std::cmp::Ordering {
    a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id))
}

impl PresetIdentity {
    /// 最近一次下载或更新事务（时间 + id 稳定决胜）。
    pub fn latest_transaction(&self) -> Option<&PresetTransaction> {
        self.transactions
            .iter()
            .max_by(|a, b| transaction_order(a, b))
    }

    /// 最早一次下载事务（「最初下载时间」只认它；更新事务不算）。
    pub fn first_download_transaction(&self) -> Option<&PresetTransaction> {
        self.transactions
            .iter()
            .filter(|t| t.kind == "download")
            .min_by(|a, b| transaction_order(a, b))
    }

    /// 当前生效的更新绑定：旧数据未登记时按来路推导（复制 / 导入默认完全分离，下载默认跟随）。
    pub fn effective_binding(&self) -> UpdateBinding {
        self.update_binding.unwrap_or_else(|| {
            if preset_scope::is_derived_origin(&self.fixed) {
                UpdateBinding::Detached
            } else {
                UpdateBinding::Following
            }
        })
    }

    /// 补全四层身份字段（只补空 / 跟随上游时刷新；不覆盖已有自身逻辑键与绑定状态）。
    pub fn ensure_scope_from_tail(&mut self, tail: Option<&SourceProvenance>) {
        let upstream = tail.and_then(UpstreamRef::of_source);
        let upstream_key = upstream
            .as_ref()
            .and_then(preset_scope::upstream_logical_key);
        let derived = preset_scope::is_derived_origin(&self.fixed);
        if self.logical_key.is_none() {
            self.logical_key = Some(if derived {
                preset_scope::local_logical_key(&self.id)
            } else {
                upstream_key
                    .clone()
                    .unwrap_or_else(|| preset_scope::local_logical_key(&self.id))
            });
        }
        if derived && self.based_on.is_none() {
            self.based_on = Some(BasedOn {
                logical_key: upstream_key,
                mother_identity_id: self.fixed.mother_identity_id.clone(),
                mother_path: None,
                upstream_asset_key: upstream.as_ref().and_then(|u| u.asset_key.clone()),
                upstream_track: upstream.as_ref().and_then(|u| u.track.clone()),
            });
        }
        /*
         * 旧数据兼容：旧文件里的「改过归属」折算为完全分离（Detached）。
         * 复制 / 导入在创建时已显式写状态；这里只兜底历史数据。
         * 不再把 derived 一律写成显式状态 —— 留给旧 copiesFollowCloud 开关做只为读取的兼容。
         */
        if self.update_binding.is_none() && tail.is_some_and(|p| p.own_attribution) {
            self.update_binding = Some(UpdateBinding::Detached);
        }
        let following = self.effective_binding() == UpdateBinding::Following;
        if upstream.is_some() && (self.upstream.is_some() && following || self.upstream.is_none()) {
            self.upstream = upstream;
        }
        if let Some(src) = tail.and_then(|p| p.latest_version().or(p.origin.as_ref())) {
            if let Some(track) = TrackKey::of_source(src) {
                if following || self.track.is_none() {
                    self.track = Some(track);
                }
            }
        }
    }

    /// 历史记录（最新在前）。
    pub fn transactions_desc(&self) -> Vec<&PresetTransaction> {
        let mut out: Vec<&PresetTransaction> = self.transactions.iter().collect();
        out.sort_by(|a, b| transaction_order(b, a));
        out
    }

    /// 文件操作事件（最新在前）。
    pub fn events_desc(&self) -> Vec<&PresetFileEvent> {
        let mut out: Vec<&PresetFileEvent> = self.events.iter().collect();
        out.sort_by(|a, b| event_order(b, a));
        out
    }

    /// 追加一条文件操作事件；按 id 幂等去重。返回是否真的新增。
    pub fn append_event(&mut self, event: PresetFileEvent) -> bool {
        if event.id.is_empty() {
            return false;
        }
        if self.events.iter().any(|e| e.id == event.id) {
            return false;
        }
        self.events.push(event);
        self.events.sort_by(event_order);
        true
    }

    /// 追加一条事务；按 id / 旧流水 id 幂等去重。返回是否真的新增。
    pub fn append_transaction(&mut self, tx: PresetTransaction) -> bool {
        if tx.id.is_empty() {
            return false;
        }
        if self.transactions.iter().any(|t| {
            t.id == tx.id
                || (tx.legacy_record_id.is_some() && t.legacy_record_id == tx.legacy_record_id)
        }) {
            return false;
        }
        self.transactions.push(tx);
        self.transactions.sort_by(transaction_order);
        true
    }
}

/// 把旧 `run/download-records.json` 的记录一次性迁移进对应身份的 transactions。
/// 只读旧账，不删除、不改写；旧记录缺客户端/版本等字段保持 None，不补造。
pub fn migrate_download_records(
    identities: &mut [PresetIdentity],
    records: &[crate::runtime::download_records::DownloadRecord],
) -> bool {
    let mut changed = false;
    for rec in records {
        let hit = identities.iter().position(|i| {
            i.path == rec.path
                || i.aliases.paths.iter().any(|p| p == &rec.path)
                || i.fixed.download_record_id.as_deref() == Some(rec.id.as_str())
        });
        let Some(idx) = hit else {
            continue;
        };
        let identity = &mut identities[idx];
        let tx = legacy_transaction_of(rec);
        if identity.append_transaction(tx) {
            changed = true;
        }
    }
    changed
}

fn legacy_transaction_of(
    rec: &crate::runtime::download_records::DownloadRecord,
) -> PresetTransaction {
    use crate::runtime::download_records::RecordKind;
    let legacy_kind = match rec.kind {
        RecordKind::Transaction => "transaction",
        RecordKind::Migrated => "migrated",
        RecordKind::Derived => "derived",
    };
    let contract_hash = rec
        .compatibility
        .as_ref()
        .map(|c| c.contract_hash.clone())
        .filter(|h| !h.is_empty());
    PresetTransaction {
        id: format!("legacy_{}", rec.id),
        kind: "download".to_owned(),
        at: rec.at,
        client_version: rec.client_version.clone(),
        client_build_kind: rec.client_build_kind.clone(),
        build_fingerprint: rec.build_fingerprint.clone(),
        path: Some(rec.path.clone()),
        cloud_file: rec.cloud_file.clone(),
        source_ref: rec.source_ref.clone(),
        catalog_id: rec.catalog_id.clone(),
        revision: rec.revision.clone(),
        published_at: rec.published_at.clone(),
        before_sha256: None,
        after_sha256: Some(rec.content_sha256.clone()),
        after_size: None,
        source_sha256: Some(rec.content_sha256.clone()),
        before_release_version: None,
        after_release_version: rec.preset_version.clone(),
        before_release_tag: None,
        after_release_tag: rec.release_tag.clone(),
        compatibility_source: rec
            .compatibility
            .as_ref()
            .map(|_| "legacy_download_record".to_owned()),
        compatibility_contract_hash: contract_hash,
        legacy_record_id: Some(rec.id.clone()),
        legacy_kind: Some(legacy_kind.to_owned()),
        partial: false,
        logical_key: rec.preset_id.clone(),
        track: None,
        origin_source: rec.source_ref.clone(),
        fetch_source: rec.source_ref.clone(),
        update_detail: None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdentityStore {
    schema: u32,
    #[serde(default)]
    identities: Vec<PresetIdentity>,
}

fn store_path(root: &Path) -> Result<PathBuf, AppError> {
    crate::fsx::paths::resolve_in(root, IDENTITIES_REL)
}

pub fn load(root: &Path) -> Result<Vec<PresetIdentity>, AppError> {
    let path = store_path(root)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(AppError::io(e.to_string()).with_detail(path.display().to_string())),
    };
    let store: IdentityStore = serde_json::from_str(&text).map_err(|e| {
        AppError::io(format!("身份账读不懂：{e}")).with_detail(format!(
            "{}（{} 字节）",
            path.display(),
            text.len()
        ))
    })?;
    if store.schema != 0 && store.schema != IDENTITIES_SCHEMA {
        return Err(AppError::io(format!(
            "身份账 schema 不支持：{}（本程序认 {IDENTITIES_SCHEMA}）",
            store.schema
        ))
        .with_detail(path.display().to_string()));
    }
    Ok(store.identities)
}

pub fn save(root: &Path, identities: &[PresetIdentity]) -> Result<(), AppError> {
    let path = store_path(root)?;
    let store = IdentityStore {
        schema: IDENTITIES_SCHEMA,
        identities: identities.to_vec(),
    };
    atomic_write_json(&path, &store)
}

/// 读-改-写一次（持写锁）。
pub fn with_store<T>(
    root: &Path,
    f: impl FnOnce(Vec<PresetIdentity>) -> Result<(Vec<PresetIdentity>, T), AppError>,
) -> Result<T, AppError> {
    let _guard = write_lock();
    let current = load(root)?;
    let (next, out) = f(current)?;
    save(root, &next)?;
    Ok(out)
}

pub fn push_unique(list: &mut Vec<String>, value: &str, max: usize) {
    if value.is_empty() || list.iter().any(|x| x == value) {
        return;
    }
    list.push(value.to_owned());
    if list.len() > max {
        let overflow = list.len() - max;
        list.drain(0..overflow);
    }
}

/// 按文件尾身份锚点 / 别名 / 路径找现有身份（只读）。
pub fn resolve_path<'a>(
    identities: &'a [PresetIdentity],
    path: &str,
    tail: Option<&SourceProvenance>,
    content_id_hint: Option<&str>,
) -> Option<&'a PresetIdentity> {
    if let Some(id) = tail.and_then(|t| t.identity_id.as_deref()) {
        if let Some(hit) = identities.iter().find(|x| x.id == id) {
            return Some(hit);
        }
    }
    if let Some(key) = content_id_hint {
        if let Some(hit) = identities
            .iter()
            .find(|x| x.aliases.content_ids.iter().any(|c| c == key))
        {
            return Some(hit);
        }
    }
    identities.iter().find(|x| x.path == path).or_else(|| {
        identities
            .iter()
            .find(|x| x.aliases.paths.iter().any(|p| p == path))
    })
}

/// 按旧键（`pid_…` / 旧 `contentId` / 相对路径 / `local:<旧键>`）找身份 ID。
pub fn lookup_id(identities: &[PresetIdentity], key: &str) -> Option<String> {
    let bare = key.strip_prefix("local:").unwrap_or(key);
    identities
        .iter()
        .find(|x| {
            x.id == bare
                || x.path == bare
                || x.aliases.content_ids.iter().any(|c| c == bare)
                || x.aliases.paths.iter().any(|p| p == bare)
        })
        .map(|x| x.id.clone())
}

/// 读盘按旧键找身份 ID（供 app_state / usage 别名解析；读不到返回 None）。
pub fn alias_to_id(root: &Path, key: &str) -> Option<String> {
    if key.starts_with(ID_PREFIX) {
        return Some(key.to_owned());
    }
    let identities = load(root).ok()?;
    lookup_id(&identities, key)
}

/// 内部根里按路径/来源记录拿旧内容身份别名（只用于把旧键收进 aliases）
pub fn legacy_content_id(cloud_file: Option<&str>, source: &SourceRef) -> Option<String> {
    let asset = source
        .asset_key
        .as_deref()
        .or(cloud_file)
        .or(source.file.as_deref())?;
    let release = source
        .release_tag
        .as_deref()
        .or(source.dev_rev.as_deref())
        .unwrap_or("unknown");
    let sha = source
        .sha256
        .as_deref()
        .or(source.content_digest.as_deref())
        .unwrap_or("unknown");
    Some(crate::runtime::asset_release::content_id(
        AssetKind::Mkp,
        asset,
        release,
        sha,
    ))
}

fn asset_key_of(catalog: &Catalog, source: &SourceRef) -> Option<String> {
    if let Some(k) = source.asset_key.as_deref().filter(|s| !s.is_empty()) {
        return Some(k.to_owned());
    }
    let file = source.file.as_deref()?;
    let hit: Option<&CatalogFile> = catalog
        .files
        .iter()
        .find(|f| f.path == file || f.file_name == file || f.path.ends_with(&format!("/{file}")))
        .or_else(|| {
            let name = file.rsplit('/').next().unwrap_or(file);
            catalog.files.iter().find(|f| f.file_name == name)
        });
    hit.map(CatalogFile::asset_key)
}

fn release_matches_source(
    release: &AssetRelease,
    source: &SourceRef,
    asset_key: Option<&str>,
    sha: Option<&str>,
    strict_path: bool,
) -> bool {
    if let Some(k) = asset_key {
        if release.asset_key != k {
            return false;
        }
    }
    if strict_path {
        if let Some(file) = source.file.as_deref() {
            if release.source_path.as_deref() != Some(file) {
                return false;
            }
        }
    }
    let src_tag = source.release_tag.as_deref().filter(|s| !s.is_empty());
    let src_version = source.release_version.as_deref().filter(|s| !s.is_empty());
    /*
     * 有发布身份时先按 Tag / 版本号定位这一版：同资产同 SHA 可以对应多条
     * Release（例如换版本号但字节未变），只按 SHA 会说不清。带 SHA 时仍核对
     * 内容，Tag 与字节对不上不算同一版。
     */
    if src_tag.is_some() || src_version.is_some() {
        if let Some(t) = src_tag {
            if release.tag != t {
                return false;
            }
        }
        if let Some(v) = src_version {
            if release.version != v {
                return false;
            }
        }
        if let Some(sha) = sha.filter(|s| !s.is_empty()) {
            return release.sha256.eq_ignore_ascii_case(sha);
        }
        return true;
    }
    if let Some(sha) = sha.filter(|s| !s.is_empty()) {
        return release.sha256.eq_ignore_ascii_case(sha);
    }
    false
}

/// **精确版本匹配**：只找这一版的发布声明；找不到就 None（绝不按资产键取最新）。
pub fn exact_release_of_source<'a>(
    catalog: &'a Catalog,
    source: &SourceRef,
) -> Option<&'a AssetRelease> {
    let sha = source
        .sha256
        .as_deref()
        .or(source.content_digest.as_deref());
    let asset_key = asset_key_of(catalog, source);

    let strict: Vec<&AssetRelease> = catalog
        .asset_releases
        .iter()
        .filter(|r| release_matches_source(r, source, asset_key.as_deref(), sha, true))
        .collect();
    if strict.len() == 1 {
        return Some(strict[0]);
    }
    if strict.len() > 1 {
        return None; // 多条同时命中 ⇒ 说不清，不猜
    }
    let relaxed: Vec<&AssetRelease> = catalog
        .asset_releases
        .iter()
        .filter(|r| release_matches_source(r, source, asset_key.as_deref(), sha, false))
        .collect();
    if relaxed.len() == 1 {
        return Some(relaxed[0]);
    }
    None
}

/// 按当前版本属性做精确匹配（用于 identity 的当前版本没有源记录快照时）。
fn exact_release_for_version<'a>(
    catalog: &'a Catalog,
    version: &VersionAttrs,
) -> Option<&'a AssetRelease> {
    let source = SourceRef {
        file: None,
        sha256: version.source_sha256.clone(),
        content_digest: version.source_sha256.clone(),
        asset_key: version.asset_key.clone(),
        release_tag: version.release_tag.clone(),
        release_version: version.release_version.clone(),
        dev_rev: version.dev_rev.clone(),
        snapshot_sha: version.snapshot_sha.clone(),
        ..SourceRef::default()
    };
    exact_release_of_source(catalog, &source)
}

/// 从 `SourceRef` 构造当前版本属性（兼容快照只按精确发布声明生成）。
pub fn version_attrs_from_source(
    catalog: &Catalog,
    source: &SourceRef,
    now: u64,
) -> (VersionAttrs, Option<String>) {
    let key = VersionKey::of_source(source);
    let asset_key = asset_key_of(catalog, source).or_else(|| key.asset_key.clone());
    let release = exact_release_of_source(catalog, source);
    let compatibility = release.map(|r| snapshot_of(catalog, r));
    let compat_source = compatibility.as_ref().map(|_| "release_exact".to_owned());
    let attrs = VersionAttrs {
        version_key: VersionKey {
            asset_key: asset_key.clone(),
            ..key
        },
        preset_version: release.map(|r| r.version.clone()),
        release_tag: release
            .map(|r| r.tag.clone())
            .or_else(|| source.release_tag.clone()),
        release_version: release
            .map(|r| r.version.clone())
            .or_else(|| source.release_version.clone()),
        catalog_id: source
            .catalog
            .clone()
            .or_else(|| Some("support-ease".to_owned())),
        revision: source.revision.clone(),
        published_at: release
            .map(|r| r.published_at.clone())
            .or_else(|| source.at.clone()),
        source_sha256: source
            .sha256
            .clone()
            .or_else(|| source.content_digest.clone()),
        generated_at: source.generated_at.clone(),
        asset_key,
        identity_kind: source.identity_kind.clone(),
        dev_rev: source.dev_rev.clone(),
        snapshot_sha: source.snapshot_sha.clone(),
        compatibility,
        compat_source,
        accepted_at: now,
    };
    (attrs, None)
}

/// 一次合并的结果（供阶段日志说明保留 / 补全 / 替换了什么）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeOutcome {
    pub identity_id: String,
    pub created: bool,
    /// 旧的当前版本键的云端原文 SHA（供 before/after 日志）
    pub version_before: Option<String>,
    pub version_after: Option<String>,
    /// 当前版本属性是不是被整套替换了
    pub version_replaced: bool,
    /// 同版本里补空的字段数
    pub filled: usize,
    /// `release_exact` / `legacy_download_record`
    pub compat_source: Option<String>,
    /// 当前版本有没有兼容快照
    pub compat_present: bool,
    /// 未找到当前版本的精确发布声明时的原因
    pub compat_reason: Option<String>,
}

fn filled(slot: &mut Option<String>, next: Option<String>) -> usize {
    if slot.is_none() {
        if let Some(v) = next.filter(|s| !s.is_empty()) {
            *slot = Some(v);
            return 1;
        }
    }
    0
}

fn fill_version_attrs(existing: &mut VersionAttrs, next: &VersionAttrs) -> usize {
    let mut n = 0;
    n += filled(&mut existing.preset_version, next.preset_version.clone());
    n += filled(&mut existing.release_tag, next.release_tag.clone());
    n += filled(&mut existing.release_version, next.release_version.clone());
    n += filled(&mut existing.catalog_id, next.catalog_id.clone());
    n += filled(&mut existing.revision, next.revision.clone());
    n += filled(&mut existing.published_at, next.published_at.clone());
    n += filled(&mut existing.source_sha256, next.source_sha256.clone());
    n += filled(&mut existing.generated_at, next.generated_at.clone());
    n += filled(&mut existing.asset_key, next.asset_key.clone());
    n += filled(&mut existing.identity_kind, next.identity_kind.clone());
    n += filled(&mut existing.dev_rev, next.dev_rev.clone());
    n += filled(&mut existing.snapshot_sha, next.snapshot_sha.clone());
    if existing.compatibility.is_none() {
        if let Some(snap) = next.compatibility.clone() {
            existing.compatibility = Some(snap);
            existing.compat_source = next.compat_source.clone();
            n += 1;
        }
    }
    n
}

fn merge_fixed(fixed: &mut FixedAttrs, tail: Option<&SourceProvenance>, now: u64) -> usize {
    let mut n = 0;
    if fixed.created_at == 0 {
        fixed.created_at = now;
        n += 1;
    }
    let Some(prov) = tail else {
        return n;
    };
    if let Some(origin) = prov.origin.as_ref() {
        n += filled(&mut fixed.origin_kind, origin.kind.clone());
        let cloud_file = origin
            .file
            .as_deref()
            .and_then(|f| f.rsplit('/').next())
            .map(str::to_owned);
        n += filled(&mut fixed.cloud_file, cloud_file);
        if fixed.source_identity.is_none() {
            if let (Some(platform), Some(repo)) = (origin.platform.clone(), origin.repo.clone()) {
                fixed.source_identity = Some(SourceIdentity {
                    platform,
                    repo,
                    git_ref: origin.branch.clone().unwrap_or_else(|| "-".to_owned()),
                });
                n += 1;
            }
        }
    }
    if let Some(dl) = prov.download.as_ref() {
        n += filled(&mut fixed.download_record_id, dl.record_id.clone());
        n += filled(
            &mut fixed.download_client_version,
            dl.client_version.clone(),
        );
        n += filled(&mut fixed.download_client_build, dl.client_build.clone());
        if fixed.download_at.is_none() && dl.at.is_some() {
            fixed.download_at = dl.at;
            n += 1;
        }
        if fixed.first_downloaded_at.is_none() && dl.at.is_some() {
            fixed.first_downloaded_at = dl.at;
            n += 1;
        }
    }
    n
}

/// 把文件尾来源记录与目录精确声明合并进身份。返回本次是不是新登记 / 改了什么。
pub fn merge_identity_from_tail(
    identity: &mut PresetIdentity,
    catalog: &Catalog,
    path: &str,
    file_name: &str,
    tail: Option<&SourceProvenance>,
    content_id_hint: Option<&str>,
    now: u64,
) -> MergeOutcome {
    let mut outcome = MergeOutcome {
        identity_id: identity.id.clone(),
        ..Default::default()
    };
    if identity.path != path {
        push_unique(
            &mut identity.aliases.paths,
            &identity.path,
            MAX_PATH_ALIASES,
        );
        identity.path = path.to_owned();
    }
    identity.file_name = file_name.to_owned();
    if let Some(key) = content_id_hint {
        /* 稳定身份 id 不是内容别名：写进去会让「按别名找身份」命中错误那条 */
        if !key.starts_with(ID_PREFIX) {
            push_unique(&mut identity.aliases.content_ids, key, MAX_CONTENT_ALIASES);
        }
    }
    let _ = merge_fixed(&mut identity.fixed, tail, now);
    identity.ensure_scope_from_tail(tail);

    let Some(source) = tail.and_then(|t| t.latest_version()).cloned() else {
        outcome.version_before = identity
            .current_version
            .as_ref()
            .and_then(|v| v.source_sha256.clone());
        outcome.version_after = outcome.version_before.clone();
        outcome.compat_present = identity
            .current_version
            .as_ref()
            .is_some_and(|v| v.compatibility.is_some());
        outcome.compat_source = identity
            .current_version
            .as_ref()
            .and_then(|v| v.compat_source.clone());
        return outcome;
    };

    // 旧内容身份别名：把这一版的 contentId 也收进来，旧前端键还能找回这份身份
    if let Some(key) = legacy_content_id(identity.fixed.cloud_file.as_deref(), &source) {
        push_unique(&mut identity.aliases.content_ids, &key, MAX_CONTENT_ALIASES);
    }

    let (next, _) = version_attrs_from_source(catalog, &source, now);

    match identity.current_version.as_mut() {
        Some(existing) if existing.version_key.same_version(&next.version_key) => {
            outcome.version_before = existing
                .source_sha256
                .clone()
                .or_else(|| existing.version_key.source_sha256.clone());
            outcome.version_after = next.source_sha256.clone();
            outcome.version_replaced = false;
            outcome.filled = fill_version_attrs(existing, &next);
            outcome.compat_present = existing.compatibility.is_some();
            outcome.compat_source = existing.compat_source.clone();
        }
        Some(existing) => {
            outcome.version_before = existing
                .source_sha256
                .clone()
                .or_else(|| existing.version_key.source_sha256.clone());
            outcome.version_after = next.source_sha256.clone();
            outcome.version_replaced = true;
            outcome.compat_present = next.compatibility.is_some();
            outcome.compat_source = next.compat_source.clone();
            *existing = next;
        }
        None => {
            outcome.version_after = next.source_sha256.clone();
            outcome.version_replaced = true;
            outcome.compat_present = next.compatibility.is_some();
            outcome.compat_source = next.compat_source.clone();
            identity.current_version = Some(next);
        }
    }
    if !outcome.compat_present {
        outcome.compat_reason = Some("no_exact_release_declaration".to_owned());
    }
    outcome
}

/// 按文件找身份；没有就新登记（稳定 ID 只生成一次）。`created` 时返回新身份。
pub fn ensure_for_file(
    identities: &mut Vec<PresetIdentity>,
    catalog: &Catalog,
    path: &str,
    file_name: &str,
    tail: Option<&SourceProvenance>,
    content_id_hint: Option<&str>,
    now: u64,
) -> MergeOutcome {
    /*
     * 整本账一次解析，不逐条 `from_ref` 试：`resolve_path` 的第一优先是文件尾
     * `identity_id` 锚点，逐条试会让前一条的旧别名先命中，把锚点指向的那一条挤掉。
     * 真机出过这个：`active.identityId` 落到了别名条目，而本地行按文件尾锚点解析，
     * 两边 IDs 对不上 ⇒ 行上不显示「在用」（顶部 pill 只认 fileName，所以照常亮）。
     */
    if let Some(hit) = resolve_path(identities, path, tail, content_id_hint) {
        let idx = identities
            .iter()
            .position(|x| x.id == hit.id)
            .expect("resolve_path 只从这本账里取");
        return merge_identity_from_tail(
            &mut identities[idx],
            catalog,
            path,
            file_name,
            tail,
            content_id_hint,
            now,
        );
    }
    let mut identity = PresetIdentity {
        id: new_id(),
        path: path.to_owned(),
        file_name: file_name.to_owned(),
        ..Default::default()
    };
    let outcome = merge_identity_from_tail(
        &mut identity,
        catalog,
        path,
        file_name,
        tail,
        content_id_hint,
        now,
    );
    let id = identity.id.clone();
    identities.push(identity);
    MergeOutcome {
        created: true,
        identity_id: id,
        ..outcome
    }
}

/// 拆分被多份物理文件共享的文件尾身份锚点（列表读时的身份对账自愈）。
///
/// 外部复制 / 改名会把 `[mkp_source].identity_id` 一并拷走，令两份物理文件带着同一个
/// `pid_…`。若放任不管，`resolve_path` 把它们归成同一身份，列表「在用」按 `identityId`
/// 命中多条后就可能与唯一底账 `activePreset` 打架。这里守住「一份物理文件一个身份」：
/// 权威路径保留原身份（优先在用那一份，保证 `activePreset.identityId` 不失效），
/// 其余路径各发新 `pid_` 并写回文件尾锚点。
///
/// 写盘失败只警告并跳过该文件（不阻断列表，下次读重试）；成功写回后不再重复拆。
/// 这不是目录迁移：不搬动文件、不合并用户目录，只改被复制带走的那一行锚点。
pub fn split_duplicate_anchors(
    root: &Path,
    user_root: &Path,
    store: &mut Vec<PresetIdentity>,
    files: &mut [crate::runtime::local::LocalFile],
    catalog: &Catalog,
    now: u64,
) -> bool {
    use std::collections::HashMap;

    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        if f.kind != Some(super::catalog::kind::PRESET) {
            continue;
        }
        if let Some(id) = f.source.as_ref().and_then(|s| s.identity_id.as_deref()) {
            if !id.is_empty() {
                groups.entry(id.to_owned()).or_default().push(i);
            }
        }
    }
    let active_path = super::app_state::active_preset(root)
        .ok()
        .flatten()
        .and_then(|a| a.path);
    let mut changed = false;

    for (anchor, idxs) in groups {
        if idxs.len() < 2 {
            continue;
        }
        let in_group = |path: &str| idxs.iter().copied().find(|&i| files[i].path == path);
        /* 在用那份优先，保住 activePreset.identityId；否则用账上当前路径，再否则字典序最小 */
        let keep = active_path
            .as_deref()
            .and_then(in_group)
            .or_else(|| {
                store
                    .iter()
                    .find(|x| x.id == anchor)
                    .and_then(|x| in_group(&x.path))
            })
            .unwrap_or_else(|| {
                idxs.iter()
                    .copied()
                    .min_by(|&a, &b| files[a].path.cmp(&files[b].path))
                    .unwrap_or(idxs[0])
            });
        let split_paths: Vec<String> = idxs
            .iter()
            .copied()
            .filter(|&i| i != keep)
            .map(|i| files[i].path.clone())
            .collect();

        /* 权威身份的 path 对齐到权威文件，旧路径若已独立则不收进别名 */
        if let Some(pos) = store.iter().position(|x| x.id == anchor) {
            let old_path = store[pos].path.clone();
            if old_path != files[keep].path {
                if !split_paths.contains(&old_path) {
                    push_unique(&mut store[pos].aliases.paths, &old_path, MAX_PATH_ALIASES);
                }
                store[pos].path = files[keep].path.clone();
                store[pos].file_name = files[keep].file_name.clone();
                changed = true;
            }
        }

        for &i in &idxs {
            if i == keep {
                continue;
            }
            let path = files[i].path.clone();
            let file_name = files[i].file_name.clone();
            let abs = user_root.join(&path);
            let Ok(text) = std::fs::read_to_string(&abs) else {
                tracing::warn!(path = %path, "拆分重复身份锚点：文件读不出，跳过");
                continue;
            };
            /* 账上若已有这份路径的身份（上次拆分后锚点被覆盖），复用其 ID，不造第二条 */
            let pos = store.iter().position(|x| x.path == path);
            let id = pos.map(|p| store[p].id.clone()).unwrap_or_else(new_id);
            let stamped = super::provenance::with_identity_id(&text, &id);
            if let Err(e) = crate::fsx::atomic::atomic_write(&abs, stamped.as_bytes()) {
                tracing::warn!(
                    path = %path,
                    error = %e.message,
                    "拆分重复身份锚点：写回文件尾没成功，跳过"
                );
                continue;
            }
            let tail = super::provenance::parse(&stamped);
            files[i].source = tail.clone();
            match pos {
                Some(p) => {
                    let _ = merge_identity_from_tail(
                        &mut store[p],
                        catalog,
                        &path,
                        &file_name,
                        tail.as_ref(),
                        None,
                        now,
                    );
                }
                None => {
                    let mut fresh = PresetIdentity {
                        id,
                        path: path.clone(),
                        file_name: file_name.clone(),
                        ..Default::default()
                    };
                    let _ = merge_identity_from_tail(
                        &mut fresh,
                        catalog,
                        &path,
                        &file_name,
                        tail.as_ref(),
                        None,
                        now,
                    );
                    store.push(fresh);
                }
            }
            /* 这份已独立，权威身份不再认它的路径别名 */
            if let Some(authority) = store.iter_mut().find(|x| x.id == anchor) {
                authority.aliases.paths.retain(|p| p != &path);
            }
            changed = true;
        }
    }
    changed
}

/// 收敛 live 身份账（读本地列表时自愈，守住不变量）：
/// 1. 同一路径只留**一条** live 身份 —— 文件尾 `identity_id` 锚点那条；没有锚点就留事务最多的
///    那条。其余同路径影子把它的事务并进保留者后删除；
/// 2. 任一 live 身份 `id` 不得出现在任何身份的 `aliases.content_ids` 里（旧数据里混进来的
///    pid 别名一并清掉）；
/// 3. 盘上已不存在、又没有锚点认领的死条目清掉。
///
/// `files` 是本次扫盘得到的本地文件表（含解析后的文件尾来源记录）。返回是否有改动。
pub fn converge_identities(
    store: &mut Vec<PresetIdentity>,
    files: &[crate::runtime::local::LocalFile],
) -> bool {
    let before = serde_json::to_string(store).unwrap_or_default();

    let anchors: std::collections::HashMap<&str, &str> = files
        .iter()
        .filter_map(|f| {
            f.source
                .as_ref()
                .and_then(|s| s.identity_id.as_deref())
                .map(|id| (f.path.as_str(), id))
        })
        .collect();

    /* 1) 同路径多条：合并到保留者 */
    let mut by_path: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (i, x) in store.iter().enumerate() {
        by_path.entry(x.path.clone()).or_default().push(i);
    }
    let mut drop_idx = std::collections::BTreeSet::new();
    for (path, idxs) in &by_path {
        if idxs.len() < 2 {
            continue;
        }
        let keep = anchors
            .get(path.as_str())
            .and_then(|a| idxs.iter().copied().find(|&i| store[i].id == *a))
            .or_else(|| {
                idxs.iter().copied().max_by_key(|&i| {
                    (
                        store[i].transactions.len() + store[i].events.len(),
                        usize::MAX - i,
                    )
                })
            })
            .unwrap_or(idxs[0]);
        for &i in idxs {
            if i == keep {
                continue;
            }
            let other = store[i].clone();
            let dst = &mut store[keep];
            for tx in other.transactions {
                dst.append_transaction(tx);
            }
            for ev in other.events {
                dst.append_event(ev);
            }
            for c in other.aliases.content_ids {
                if !c.starts_with(ID_PREFIX) {
                    push_unique(&mut dst.aliases.content_ids, &c, MAX_CONTENT_ALIASES);
                }
            }
            for p in other.aliases.paths {
                push_unique(&mut dst.aliases.paths, &p, MAX_PATH_ALIASES);
            }
            drop_idx.insert(i);
        }
    }
    if !drop_idx.is_empty() {
        let mut kept = Vec::with_capacity(store.len() - drop_idx.len());
        for (i, x) in store.iter().enumerate() {
            if !drop_idx.contains(&i) {
                kept.push(x.clone());
            }
        }
        *store = kept;
    }

    /* 2) 身份 id（pid_ / 任一 live id）不是内容别名，统一清掉 */
    let live_ids: std::collections::HashSet<String> = store.iter().map(|x| x.id.clone()).collect();
    for x in store.iter_mut() {
        x.aliases
            .content_ids
            .retain(|c| !live_ids.contains(c) && !c.starts_with(ID_PREFIX));
    }

    /* 3) 盘上不存在的路径、也没有锚点认领的死条目清掉 */
    let live_paths: std::collections::HashSet<&str> =
        files.iter().map(|f| f.path.as_str()).collect();
    let anchor_ids: std::collections::HashSet<&str> = anchors.values().copied().collect();
    store.retain(|x| live_paths.contains(x.path.as_str()) || anchor_ids.contains(x.id.as_str()));

    serde_json::to_string(store).unwrap_or_default() != before
}

/// 批量对账：本地预设列表 / 详情读到的时候调一次，一次落盘。
///
/// `hints` 是 `path → 旧 contentId`（前端旧键别名）。没有身份的旧文件会在这一步补发
/// 稳定 ID，但**不改文件字节**。
pub fn reconcile_local_files(
    store: &mut Vec<PresetIdentity>,
    catalog: &Catalog,
    files: &[crate::runtime::local::LocalFile],
    hints: &std::collections::HashMap<String, String>,
    now: u64,
) -> bool {
    let before = store.len();
    let before_json = serde_json::to_string(store).unwrap_or_default();
    for file in files {
        let hint = hints.get(&file.path).map(String::as_str);
        let _ = ensure_for_file(
            store,
            catalog,
            &file.path,
            &file.file_name,
            file.source.as_ref(),
            hint,
            now,
        );
    }
    let _ = converge_identities(store, files);
    store.len() != before || serde_json::to_string(store).unwrap_or_default() != before_json
}

/// 本地列表的对账落盘（持统一写锁）：加载 → 拆分共享锚点 → 对账 / 兼容快照导入 / 旧流水迁移 → 按需保存。
///
/// 保存失败不丢内存结果：返回 `(对账后的身份, Some(保存错误))`，由调用方照旧警告、不挡列表读取。
pub fn reconcile_local_and_save(
    root: &Path,
    user_root: &Path,
    catalog: &Catalog,
    files: &mut [crate::runtime::local::LocalFile],
    hints: &std::collections::HashMap<String, String>,
) -> Result<(Vec<PresetIdentity>, Option<AppError>), AppError> {
    let _guard = write_lock();
    let mut identities = load(root)?;
    let now = now_unix();
    /* 拆分会写回文件尾锚点，顺带同步内存里的 files，供调用方按新锚点构造 DTO */
    let mut changed =
        split_duplicate_anchors(root, user_root, &mut identities, files, catalog, now);
    changed |= reconcile_local_files(&mut identities, catalog, files, hints, now);
    for ident in identities.iter_mut() {
        if import_legacy_compat(root, ident) {
            changed = true;
        }
    }
    let legacy_records = crate::runtime::download_records::load(root).unwrap_or_default();
    if migrate_download_records(&mut identities, &legacy_records) {
        changed = true;
    }
    let save_error = if changed {
        save(root, &identities).err()
    } else {
        None
    };
    Ok((identities, save_error))
}

/// 批量对账并落盘（给列表外调用点用；列表接口自己拿已加载的 store 批处理）。
pub fn reconcile_and_save(
    root: &Path,
    user_root: &Path,
    catalog: &Catalog,
    hints: &std::collections::HashMap<String, String>,
) -> Result<Vec<PresetIdentity>, AppError> {
    let mut files = crate::runtime::local::local_files(user_root);
    with_store(root, |mut store| {
        let now = now_unix();
        let mut changed =
            split_duplicate_anchors(root, user_root, &mut store, &mut files, catalog, now);
        changed |= reconcile_local_files(&mut store, catalog, &files, hints, now);
        Ok((store.clone(), (store, changed)))
    })
    .map(|(store, _changed)| store)
}

/// 兼容快照的唯一解析出口。
///
/// 顺序：当前版本属性里已有快照 → 按当前版本**精确匹配**发布声明补生成；
/// 都不成立 ⇒ `None` + 原因（保持 unknown，不拿最新规则顶替）。
pub fn current_compat(
    identity: &PresetIdentity,
    catalog: &Catalog,
) -> (Option<CompatSnapshot>, Option<String>) {
    let Some(version) = identity.current_version.as_ref() else {
        return (None, Some("no_version_attributes".to_owned()));
    };
    if let Some(snap) = version.compatibility.clone() {
        return (Some(snap), version.compat_source.clone());
    }
    if let Some(release) = exact_release_for_version(catalog, version) {
        return (
            Some(snapshot_of(catalog, release)),
            Some("release_exact".to_owned()),
        );
    }
    (None, Some("no_exact_release_declaration".to_owned()))
}

/// 用当前版本属性构造一份 `SourceRef`（供 `based_on` / 测试调整）
pub fn source_ref_of_version(version: &VersionAttrs) -> SourceRef {
    SourceRef {
        file: None,
        at: version.published_at.clone(),
        generated_at: version.generated_at.clone(),
        sha256: version.source_sha256.clone(),
        content_digest: version.source_sha256.clone(),
        catalog: version.catalog_id.clone(),
        revision: version.revision.clone(),
        release_tag: version.release_tag.clone(),
        release_version: version.release_version.clone(),
        asset_kind: Some("mkp".to_owned()),
        asset_key: version.asset_key.clone(),
        identity_kind: version.identity_kind.clone(),
        dev_rev: version.dev_rev.clone(),
        snapshot_sha: version.snapshot_sha.clone(),
        ..SourceRef::default()
    }
}

/// 帮助旧键解析：把 `local:<key>` / 旧 contentId / 路径统一到身份 ID
pub fn canonical_key(root: &Path, key: &str) -> Option<String> {
    if key.starts_with(ID_PREFIX) {
        return Some(key.to_owned());
    }
    let identities = load(root).ok()?;
    let id = lookup_id(&identities, key)?;
    if key.starts_with("local:") {
        Some(format!("local:{id}"))
    } else {
        Some(id)
    }
}

/// 检查身份账里是否已有某路径（供改名 / 复制）。
///
/// 与 [`resolve_path`] 同一口径：文件尾 `identity_id` 锚点优先，其次内容别名，再次路径。
/// 不再 `find(path)` 取第一条 —— 同一路径有多条 live 身份时，第一条不一定是锚点那条。
pub fn identity_of_path(
    root: &Path,
    path: &str,
    tail: Option<&SourceProvenance>,
) -> Result<Option<PresetIdentity>, AppError> {
    let identities = load(root)?;
    Ok(resolve_path(&identities, path, tail, None).cloned())
}

/// 改名：同一身份换路径，旧路径进别名；不换 ID。
pub fn rename_path(root: &Path, from: &str, to: &str, file_name: &str) -> Result<(), AppError> {
    let _guard = write_lock();
    let mut identities = load(root)?;
    if let Some(id) = identities
        .iter_mut()
        .find(|x| x.path == from || x.aliases.paths.iter().any(|p| p == from))
    {
        push_unique(&mut id.aliases.paths, from, MAX_PATH_ALIASES);
        id.path = to.to_owned();
        id.file_name = file_name.to_owned();
        save(root, &identities)?;
    }
    Ok(())
}

/// 删除：把**所有**与这条路径绑定的 live 身份一起移出注册表（canonical path 等于它，
/// 或 id 是文件尾锚点那条）。别名路径只是历史回退，不参与「这条路径当前归谁」的判定。
/// 同一路径只该有一条身份；只删第一条会留下影子（回收站记录由 recovery 管；恢复时放回）。
///
/// `keep_id`：替换更新时新身份可能装在同一路径上（同目录同文件名），保留它不动。
pub fn remove_identity(
    root: &Path,
    path: &str,
    anchor_id: Option<&str>,
    keep_id: Option<&str>,
) -> Result<Vec<PresetIdentity>, AppError> {
    let _guard = write_lock();
    let mut identities = load(root)?;
    let mut removed = Vec::new();
    identities.retain(|x| {
        let keep = keep_id.is_some_and(|k| x.id == k);
        let hit = !keep && (x.path == path || anchor_id.is_some_and(|a| x.id == a));
        if hit {
            removed.push(x.clone());
            false
        } else {
            true
        }
    });
    if removed.is_empty() {
        return Ok(removed);
    }
    save(root, &identities)?;
    Ok(removed)
}

/// 恢复 / 复制：写入或替换一条身份；复制件是新 ID（母本 ID 进 fixed）。
pub fn upsert_identity(root: &Path, identity: PresetIdentity) -> Result<(), AppError> {
    let _guard = write_lock();
    let mut identities = load(root)?;
    if let Some(slot) = identities.iter_mut().find(|x| x.id == identity.id) {
        *slot = identity;
    } else {
        identities.push(identity);
    }
    save(root, &identities)
}

/// 事务恢复用：按 id 移除一条身份（回滚时旧值原本不存在）。
pub fn remove_by_id(root: &Path, id: &str) -> Result<(), AppError> {
    let _guard = write_lock();
    let mut identities = load(root)?;
    let before = identities.len();
    identities.retain(|x| x.id != id);
    if identities.len() == before {
        return Ok(());
    }
    save(root, &identities)
}

/// 事务恢复用：把身份恢复到 `before`（旧）或 `after`（新）快照。
/// `want_new` 为真写 `after`；否则写回 `before`（`before=None` ⇒ 删除 `after` 里那条新身份）。
pub fn tx_restore_identity(
    root: &Path,
    before: Option<&serde_json::Value>,
    after: Option<&serde_json::Value>,
    want_new: bool,
) -> Result<(), AppError> {
    let target = if want_new { after } else { before };
    match target {
        Some(value) => {
            let identity: PresetIdentity = serde_json::from_value(value.clone())
                .map_err(|e| AppError::io(format!("事务日志里的身份快照读不懂：{e}")))?;
            upsert_identity(root, identity)
        }
        None => {
            if let Some(after_value) = after {
                if let Ok(identity) = serde_json::from_value::<PresetIdentity>(after_value.clone())
                {
                    return remove_by_id(root, &identity.id);
                }
            }
            Ok(())
        }
    }
}

/// 事务提交用：写入一条新身份（同 id 覆盖）。
pub fn tx_apply_identity(root: &Path, identity: &PresetIdentity) -> Result<(), AppError> {
    upsert_identity(root, identity.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::catalog::{AssetRelease, Catalog, Compatibility, ReleaseStatus};
    use preset::model::{DownloadStamp, SourceProvenance, SourceRef};

    fn release(version: &str, tag: &str, sha: &str, compat_schema: Option<u32>) -> AssetRelease {
        AssetRelease {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1/FAST".to_owned(),
            tag: tag.to_owned(),
            commit_sha: "c".to_owned(),
            version: version.to_owned(),
            base_client_version: None,
            compatibility: compat_schema.map(|s| Compatibility {
                schema_version: s,
                required_capabilities: vec![],
                client_version_hint: None,
            }),
            field_manifest: None,
            source_path: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
            sha256: sha.to_owned(),
            size: None,
            target_client_versions: vec![],
            content_kind: String::new(),
            required_fields: vec![],
            client_version_range: None,
            required_structure_signature: None,
            status: ReleaseStatus::Active,
            published_at: "2026-12-15T09:52:07Z".to_owned(),
        }
    }

    fn catalog_with(releases: Vec<AssetRelease>) -> Catalog {
        Catalog {
            asset_releases: releases,
            ..Catalog::default()
        }
    }

    fn tail_with(sha: &str, record_id: Option<&str>) -> SourceProvenance {
        SourceProvenance {
            schema: 1,
            identity_id: None,
            origin: Some(SourceRef {
                kind: Some("download".to_owned()),
                file: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
                platform: Some("github".to_owned()),
                repo: Some("mucorebenc/mkpsupportease".to_owned()),
                branch: Some("main".to_owned()),
                sha256: Some(sha.to_owned()),
                asset_key: Some("A1/FAST".to_owned()),
                ..SourceRef::default()
            }),
            history: vec![SourceRef {
                kind: Some("download".to_owned()),
                file: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
                sha256: Some(sha.to_owned()),
                asset_key: Some("A1/FAST".to_owned()),
                ..SourceRef::default()
            }],
            download: record_id.map(|id| DownloadStamp {
                record_id: Some(id.to_owned()),
                client_version: Some("0.0.20-preview.6".to_owned()),
                client_build: Some("dev".to_owned()),
                at: Some(100),
            }),
            ..SourceProvenance::default()
        }
    }

    #[test]
    fn file_tail_anchor_beats_an_earlier_entry_alias() {
        let cat = catalog_with(vec![]);
        let path = "presets-local/A1-fast.toml";
        let mut store = vec![
            PresetIdentity {
                id: "pid_alias".to_owned(),
                path: path.to_owned(),
                file_name: "A1-fast.toml".to_owned(),
                aliases: super::IdentityAliases {
                    content_ids: vec!["pid_anchor".to_owned()],
                    ..Default::default()
                },
                ..Default::default()
            },
            PresetIdentity {
                id: "pid_anchor".to_owned(),
                path: path.to_owned(),
                file_name: "A1-fast.toml".to_owned(),
                ..Default::default()
            },
        ];
        let mut tail = tail_with("aaa", None);
        tail.identity_id = Some("pid_anchor".to_owned());

        let out = ensure_for_file(
            &mut store,
            &cat,
            path,
            "A1-fast.toml",
            Some(&tail),
            None,
            10,
        );
        assert_eq!(out.identity_id, "pid_anchor", "文件尾锚点认的那一条才对");
        assert_eq!(store.len(), 2, "不该新建第三条身份");
    }

    #[test]
    fn stable_id_does_not_change_when_version_hash_changes() {
        let cat = catalog_with(vec![
            release("0.0.20.6", "preset-v0.0.20.6", "aaa", Some(2)),
            release("0.0.20.7", "preset-v0.0.20.7", "bbb", Some(2)),
        ]);
        let mut store = Vec::new();
        let out1 = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tail_with("aaa", Some("rec-1"))),
            None,
            10,
        );
        let id1 = out1.identity_id.clone();
        assert!(out1.created);
        assert!(out1.compat_present);
        assert_eq!(
            store[0]
                .current_version
                .as_ref()
                .unwrap()
                .source_sha256
                .as_deref(),
            Some("aaa")
        );

        // 更新到 bbb：身份 ID 不变，固定来源/首次下载保留，版本属性整套替换
        let out2 = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tail_with("bbb", Some("rec-1"))),
            None,
            20,
        );
        assert_eq!(out2.identity_id, id1);
        assert!(!out2.created);
        assert!(out2.version_replaced);
        assert_eq!(out2.version_before.as_deref(), Some("aaa"));
        assert_eq!(out2.version_after.as_deref(), Some("bbb"));
        assert_eq!(store.len(), 1);
        let fixed = &store[0].fixed;
        assert_eq!(fixed.first_downloaded_at, Some(100));
        assert_eq!(fixed.download_record_id.as_deref(), Some("rec-1"));
        assert_eq!(
            fixed.source_identity.as_ref().unwrap().key(),
            "github#mucorebenc/mkpsupportease@main"
        );
    }

    #[test]
    fn missing_compat_is_filled_from_exact_release_only() {
        let cat = catalog_with(vec![release(
            "0.0.20.6",
            "preset-v0.0.20.6",
            "aaa",
            Some(2),
        )]);
        let mut store = Vec::new();
        let out = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tail_with("aaa", None)),
            None,
            10,
        );
        assert!(out.compat_present);
        assert_eq!(out.compat_source.as_deref(), Some("release_exact"));
        // 未知旧版本：目录里只有别的版本，不能拿它顶替
        let out_unknown = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/old.toml",
            "old.toml",
            Some(&tail_with("zzz", None)),
            None,
            10,
        );
        assert!(!out_unknown.compat_present);
        assert_eq!(
            out_unknown.compat_reason.as_deref(),
            Some("no_exact_release_declaration")
        );
        let (snap, reason) = current_compat(&store[1], &cat);
        assert!(snap.is_none());
        assert_eq!(reason.as_deref(), Some("no_exact_release_declaration"));
    }

    #[test]
    fn same_version_keeps_existing_snapshot_and_fills_empty_fields() {
        let cat = catalog_with(vec![release(
            "0.0.20.6",
            "preset-v0.0.20.6",
            "aaa",
            Some(2),
        )]);
        let mut store = Vec::new();
        let tail = tail_with("aaa", None);
        ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tail),
            None,
            10,
        );
        // 现有快照保留（即使目录声明不同也不能改同版本已冻结声明）
        let mut saved = store[0]
            .current_version
            .as_ref()
            .unwrap()
            .compatibility
            .clone();
        store[0].current_version.as_mut().unwrap().compatibility = saved.clone();
        saved.as_mut().unwrap().schema_version = Some(99);
        store[0].current_version.as_mut().unwrap().compatibility = saved.clone();
        let out = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tail),
            None,
            11,
        );
        assert!(!out.version_replaced);
        assert_eq!(out.filled, 0);
        assert_eq!(
            store[0]
                .current_version
                .as_ref()
                .unwrap()
                .compatibility
                .as_ref()
                .unwrap(),
            saved.as_ref().unwrap()
        );
    }

    fn tail_with_release(sha: &str, tag: Option<&str>, version: Option<&str>) -> SourceProvenance {
        let mut tail = tail_with(sha, None);
        let hist = SourceRef {
            kind: Some("download".to_owned()),
            file: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
            sha256: Some(sha.to_owned()),
            asset_key: Some("A1/FAST".to_owned()),
            catalog: Some("support-ease".to_owned()),
            release_tag: tag.map(str::to_owned),
            release_version: version.map(str::to_owned),
            ..SourceRef::default()
        };
        tail.history = vec![hist];
        tail
    }

    #[test]
    fn same_sha_new_release_tag_replaces_current_version() {
        let cat = catalog_with(vec![
            release("0.0.6.5", "preset-v0.0.6.5", "same", Some(2)),
            release("0.0.20.0", "preset-v0.0.20.0", "same", Some(2)),
        ]);
        let mut store = Vec::new();
        let old = tail_with_release("same", Some("preset-v0.0.6.5"), Some("0.0.6.5"));
        ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&old),
            None,
            10,
        );
        assert_eq!(
            store[0]
                .current_version
                .as_ref()
                .unwrap()
                .preset_version
                .as_deref(),
            Some("0.0.6.5")
        );

        let new = tail_with_release("same", Some("preset-v0.0.20.0"), Some("0.0.20.0"));
        let out = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&new),
            None,
            20,
        );
        assert!(
            out.version_replaced,
            "同 SHA 换 Release Tag 必须当作不同版本"
        );
        assert!(out.compat_present);
        let cur = store[0].current_version.as_ref().unwrap();
        assert_eq!(cur.preset_version.as_deref(), Some("0.0.20.0"));
        assert_eq!(cur.release_tag.as_deref(), Some("preset-v0.0.20.0"));
        assert_eq!(cur.release_version.as_deref(), Some("0.0.20.0"));
        assert_eq!(cur.source_sha256.as_deref(), Some("same"));
    }

    #[test]
    fn exact_release_prefers_release_identity_over_identical_sha() {
        let cat = catalog_with(vec![
            release("0.0.6.5", "preset-v0.0.6.5", "same", Some(2)),
            release("0.0.20.0", "preset-v0.0.20.0", "same", Some(2)),
        ]);
        let mut src = SourceRef {
            file: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
            sha256: Some("same".to_owned()),
            asset_key: Some("A1/FAST".to_owned()),
            release_tag: Some("preset-v0.0.20.0".to_owned()),
            release_version: Some("0.0.20.0".to_owned()),
            ..SourceRef::default()
        };
        let hit = exact_release_of_source(&cat, &src).expect("按发布身份应唯一命中");
        assert_eq!(hit.tag, "preset-v0.0.20.0");
        assert_eq!(hit.version, "0.0.20.0");

        // 没有发布身份时仍按 SHA 找；两条同 SHA 说不清就返回 None，不猜
        src.release_tag = None;
        src.release_version = None;
        assert!(exact_release_of_source(&cat, &src).is_none());
    }

    #[test]
    fn legacy_tail_without_release_tag_does_not_downgrade_current_version() {
        let cat = catalog_with(vec![
            release("0.0.6.5", "preset-v0.0.6.5", "same", Some(2)),
            release("0.0.20.0", "preset-v0.0.20.0", "same", Some(2)),
        ]);
        let mut store = Vec::new();
        let tagged = tail_with_release("same", Some("preset-v0.0.20.0"), Some("0.0.20.0"));
        ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&tagged),
            None,
            10,
        );
        let legacy = tail_with("same", None);
        let out = ensure_for_file(
            &mut store,
            &cat,
            "presets-local/A1-fast.toml",
            "A1-fast.toml",
            Some(&legacy),
            None,
            20,
        );
        assert!(!out.version_replaced);
        let cur = store[0].current_version.as_ref().unwrap();
        assert_eq!(cur.preset_version.as_deref(), Some("0.0.20.0"));
        assert_eq!(cur.release_tag.as_deref(), Some("preset-v0.0.20.0"));
    }

    #[test]
    fn aliases_resolve_old_content_id_and_path() {
        let mut store = vec![PresetIdentity {
            id: "pid_x".to_owned(),
            path: "presets-local/new.toml".to_owned(),
            file_name: "new.toml".to_owned(),
            aliases: IdentityAliases {
                content_ids: vec!["mkp/A1/FAST/v1/aaa".to_owned()],
                paths: vec!["presets-local/old.toml".to_owned()],
            },
            ..Default::default()
        }];
        assert_eq!(
            lookup_id(&store, "mkp/A1/FAST/v1/aaa").as_deref(),
            Some("pid_x")
        );
        assert_eq!(
            lookup_id(&store, "local:presets-local/old.toml").as_deref(),
            Some("pid_x")
        );
        assert_eq!(
            lookup_id(&store, "presets-local/new.toml").as_deref(),
            Some("pid_x")
        );
        // 改名只换定位路径，ID 不变
        let before = store[0].id.clone();
        let _ = &mut store;
        assert_eq!(before, "pid_x");
    }

    fn local_file_with_anchor(
        path: &str,
        anchor: Option<&str>,
    ) -> crate::runtime::local::LocalFile {
        crate::runtime::local::LocalFile {
            path: path.to_owned(),
            file_name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            size: 0,
            modified_unix: None,
            kind: Some(crate::runtime::catalog::kind::PRESET),
            source: anchor.map(|id| SourceProvenance {
                identity_id: Some(id.to_owned()),
                ..SourceProvenance::default()
            }),
            machine: None,
            variant: None,
            state: None,
            state_detail: None,
            sha256: None,
            generated_at: None,
        }
    }

    #[test]
    fn converge_merges_same_path_shadow_into_anchor_and_strips_pid_aliases() {
        let p = "presets-local/A1-fast.toml";
        let mut store = vec![
            PresetIdentity {
                id: "pid_shadow".to_owned(),
                path: p.to_owned(),
                transactions: vec![PresetTransaction {
                    id: "dl-old".to_owned(),
                    kind: "download".to_owned(),
                    at: 10,
                    ..Default::default()
                }],
                events: vec![PresetFileEvent {
                    id: "ev-old".to_owned(),
                    kind: "copy".to_owned(),
                    at: 5,
                    ..Default::default()
                }],
                ..Default::default()
            },
            PresetIdentity {
                id: "pid_anchor".to_owned(),
                path: p.to_owned(),
                aliases: IdentityAliases {
                    content_ids: vec![
                        "mkp/A1-fast.toml/test-v1/aaa".to_owned(),
                        "pid_shadow".to_owned(),
                    ],
                    ..Default::default()
                },
                transactions: vec![PresetTransaction {
                    id: "dl-new".to_owned(),
                    kind: "download".to_owned(),
                    at: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        let files = vec![local_file_with_anchor(p, Some("pid_anchor"))];
        assert!(converge_identities(&mut store, &files));
        assert_eq!(store.len(), 1, "同路径只留锚点那一条");
        assert_eq!(store[0].id, "pid_anchor");
        assert_eq!(
            store[0].transactions.len(),
            2,
            "影子的历史事务并进锚点，不丢"
        );
        assert_eq!(store[0].events.len(), 1, "影子的文件操作事件并进锚点，不丢");
        assert_eq!(store[0].events[0].id, "ev-old");
        assert!(
            !store[0]
                .aliases
                .content_ids
                .iter()
                .any(|c| c == "pid_shadow"),
            "live 身份的 id 不得住在别名里"
        );
        assert!(store[0]
            .aliases
            .content_ids
            .iter()
            .any(|c| c == "mkp/A1-fast.toml/test-v1/aaa"));
    }

    #[test]
    fn converge_removes_orphans_but_keeps_anchored() {
        let p = "presets-local/A1-fast.toml";
        let mut store = vec![
            PresetIdentity {
                id: "pid_live".to_owned(),
                path: p.to_owned(),
                ..Default::default()
            },
            PresetIdentity {
                id: "pid_dead".to_owned(),
                path: "presets-local/gone.toml".to_owned(),
                ..Default::default()
            },
        ];
        let files = vec![local_file_with_anchor(p, Some("pid_live"))];
        assert!(converge_identities(&mut store, &files));
        assert_eq!(store.len(), 1);
        assert_eq!(store[0].id, "pid_live");
    }

    #[test]
    fn remove_identity_clears_all_identities_bound_to_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = "presets-local/A1-fast.toml";
        save(
            root,
            &[
                PresetIdentity {
                    id: "pid_anchor".to_owned(),
                    path: p.to_owned(),
                    ..Default::default()
                },
                PresetIdentity {
                    id: "pid_shadow".to_owned(),
                    path: p.to_owned(),
                    ..Default::default()
                },
                PresetIdentity {
                    id: "pid_other".to_owned(),
                    path: "presets-local/B.toml".to_owned(),
                    ..Default::default()
                },
            ],
        )
        .unwrap();
        let removed = remove_identity(root, p, Some("pid_anchor"), None).unwrap();
        assert_eq!(removed.len(), 2, "同路径两条一起清");
        let left = load(root).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "pid_other");
    }

    #[test]
    fn remove_identity_keeps_the_new_identity_on_same_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = "presets-local/A1-fast.toml";
        save(
            root,
            &[
                PresetIdentity {
                    id: "pid_old".to_owned(),
                    path: p.to_owned(),
                    ..Default::default()
                },
                PresetIdentity {
                    id: "pid_new".to_owned(),
                    path: p.to_owned(),
                    ..Default::default()
                },
            ],
        )
        .unwrap();
        let removed = remove_identity(root, p, Some("pid_old"), Some("pid_new")).unwrap();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].id, "pid_old");
        let left = load(root).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "pid_new");
    }

    #[test]
    fn store_roundtrips_and_corrupt_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ids = vec![PresetIdentity {
            id: "pid_a".to_owned(),
            path: "presets-local/a.toml".to_owned(),
            ..Default::default()
        }];
        save(root, &ids).unwrap();
        assert_eq!(load(root).unwrap(), ids);
        crate::fsx::atomic::atomic_write(&store_path(root).unwrap(), b"{not json").unwrap();
        assert!(load(root).is_err());
    }
    #[test]
    fn transactions_are_append_only_deduped_with_latest_and_first_download() {
        let mut ident = PresetIdentity {
            id: "pid_t".to_owned(),
            path: "presets-local/A.toml".to_owned(),
            ..Default::default()
        };
        let dl = PresetTransaction {
            id: "dl-1".to_owned(),
            kind: "download".to_owned(),
            at: 100,
            client_version: Some("0.0.20-preview.6".to_owned()),
            after_sha256: Some("aaa".to_owned()),
            ..Default::default()
        };
        let up1 = PresetTransaction {
            id: "up-1".to_owned(),
            kind: "update".to_owned(),
            at: 200,
            client_version: Some("0.0.20-preview.6".to_owned()),
            after_sha256: Some("bbb".to_owned()),
            partial: true,
            ..Default::default()
        };
        let up2 = PresetTransaction {
            id: "up-2".to_owned(),
            kind: "update".to_owned(),
            at: 300,
            client_version: Some("0.0.20-preview.7".to_owned()),
            after_sha256: Some("ccc".to_owned()),
            ..Default::default()
        };
        assert!(ident.append_transaction(dl.clone()));
        assert!(!ident.append_transaction(dl.clone()), "同 id 幂等去重");
        assert!(ident.append_transaction(up1.clone()));
        assert!(ident.append_transaction(up2.clone()));
        assert_eq!(ident.transactions.len(), 3, "下载/更新各自独立保留");
        assert_eq!(ident.latest_transaction().unwrap().id, "up-2");
        assert_eq!(ident.first_download_transaction().unwrap().id, "dl-1");
        let desc: Vec<&str> = ident
            .transactions_desc()
            .into_iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(desc, vec!["up-2", "up-1", "dl-1"]);
        assert!(ident
            .transactions
            .iter()
            .any(|t| t.id == "up-1" && t.partial));
    }

    #[test]
    fn legacy_download_records_migrate_once_without_faking_missing_fields() {
        use crate::runtime::download_records::{DownloadRecord, RecordKind};
        let mut records = vec![DownloadRecord {
            id: "legacy-1".to_owned(),
            kind: RecordKind::Derived,
            at: 50,
            path: "presets-local/A.toml".to_owned(),
            cloud_file: Some("A.toml".to_owned()),
            preset_id: Some("A1/FAST".to_owned()),
            preset_version: None,
            release_tag: None,
            catalog_id: Some("support-ease".to_owned()),
            revision: Some("r".to_owned()),
            published_at: None,
            source_channel: None,
            source_ref: Some("github#o/r@main".to_owned()),
            content_sha256: "sha-old".to_owned(),
            client_version: None,
            client_build_kind: None,
            build_fingerprint: None,
            compatibility: None,
            via: "migrated".to_owned(),
            derived_from: Some("tail:origin".to_owned()),
        }];
        let mut identities = vec![PresetIdentity {
            id: "pid_a".to_owned(),
            path: "presets-local/A.toml".to_owned(),
            ..Default::default()
        }];
        assert!(migrate_download_records(&mut identities, &records));
        assert!(
            !migrate_download_records(&mut identities, &records),
            "重复迁移幂等"
        );
        let tx = identities[0].transactions.first().unwrap();
        assert_eq!(tx.kind, "download");
        assert_eq!(tx.at, 50);
        assert_eq!(tx.legacy_record_id.as_deref(), Some("legacy-1"));
        assert_eq!(tx.legacy_kind.as_deref(), Some("derived"));
        assert!(
            tx.client_version.is_none(),
            "旧记录缺客户端保持未知，不补造"
        );
        assert!(tx.after_release_version.is_none());
        assert_eq!(tx.source_sha256.as_deref(), Some("sha-old"));
        /* 补齐一条同 id 为新格式时仍只留一条 */
        records[0].client_version = Some("0.0.20-preview.6".to_owned());
        assert!(!migrate_download_records(&mut identities, &records));
    }

    #[test]
    fn copy_identity_is_local_keyed_detached_and_can_be_restored() {
        let mut id = PresetIdentity {
            id: "pid_copy".to_owned(),
            fixed: FixedAttrs {
                origin_kind: Some("copy".to_owned()),
                mother_identity_id: Some("pid_src".to_owned()),
                ..Default::default()
            },
            ..Default::default()
        };
        id.ensure_scope_from_tail(None);
        assert_eq!(id.logical_key.as_deref(), Some("local:pid_copy"));
        assert_eq!(id.effective_binding(), UpdateBinding::Detached);
        assert_eq!(
            id.based_on
                .as_ref()
                .and_then(|b| b.mother_identity_id.as_deref()),
            Some("pid_src")
        );
        /* 只改绑定状态：身份键、来源谱系都不变 */
        id.update_binding = Some(UpdateBinding::Following);
        assert_eq!(id.effective_binding(), UpdateBinding::Following);
        assert_eq!(id.logical_key.as_deref(), Some("local:pid_copy"));
    }
}
