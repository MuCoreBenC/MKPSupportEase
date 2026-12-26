//! **旧版预设原子替换服务**（无 AppHandle）。
//!
//! 顺序：暂存并校验新版字节 → 旧版完整快照进回收站 → 事务安装新版（新目录 / 新 PID /
//! 新身份 / 新基线）→ 清理旧工作区账目。任何前置失败回滚旧版与临时文件。

use std::collections::BTreeSet;
use std::path::Path;

use serde::Serialize;
use sha2::{Digest, Sha256};

use postprocess::diag::messages;

use crate::error::AppError;

use super::catalog::{AssetKind, Catalog, CatalogFile};
use super::identity::{self, PresetIdentity, PresetTransaction};
use super::preset_scope::UpdateBinding;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceLegacyResult {
    pub old_recovery_id: String,
    pub old_modified: bool,
    pub old_was_active: bool,
    pub new_identity_id: String,
    pub new_path: String,
    pub new_file_name: String,
    pub new_layout: bool,
}

fn hex_of(bytes: &[u8]) -> String {
    super::catalog::hex(&Sha256::digest(bytes))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn content_id_of(
    provenance: Option<&super::source_ledger::LocalProvenance>,
    path: &str,
) -> Option<String> {
    provenance.map(|p| {
        let release = p
            .release_tag
            .as_deref()
            .or(p.dev_rev.as_deref())
            .unwrap_or("unknown");
        let sha = p
            .source_sha256
            .as_deref()
            .or(p.content_digest.as_deref())
            .unwrap_or("unknown");
        let asset = p.cloud_file.as_deref().unwrap_or(path);
        super::asset_release::content_id(AssetKind::Mkp, asset, release, sha)
    })
}

fn cleanup_staging(staging: &Path) {
    let _ = std::fs::remove_file(staging);
    if let Some(parent) = staging.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

fn rollback_old(root: &Path, user_root: &Path, recovery_id: &str) -> Result<(), AppError> {
    super::recovery::restore(root, user_root, recovery_id).map(|_| ())
}

struct LegacyContext {
    old_text: String,
    old_identity: Option<PresetIdentity>,
    source: super::source_identity::SourceIdentity,
    new_path: String,
}

/// 旧版文件路径、来源与目标新目录的共同解析（替换与复用已有新版共用同一套口径）。
fn legacy_context(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    file: &CatalogFile,
) -> Result<LegacyContext, AppError> {
    super::local::check_local_prefix(old_path)?;
    let old_text = super::local::read_text(user_root, old_path)?;
    let old_tail = super::provenance::parse(&old_text);
    let old_identity = identity::identity_of_path(root, old_path, old_tail.as_ref())
        .ok()
        .flatten();
    let source = super::source::current_identity(root)
        .ok()
        .flatten()
        .or_else(|| {
            old_identity
                .as_ref()
                .and_then(|i| i.fixed.source_identity.clone())
        });
    let Some(source) = source else {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.replace.601",
            &[],
        )));
    };
    let Some(track_dir) =
        super::branch_dir::track_layout_dir(&file.machine_id, &file.version_id, &source.git_ref)
    else {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.replace.601",
            &[],
        )));
    };
    let new_path = format!(
        "{}/{track_dir}/{}",
        crate::fsx::paths::LOCAL_DIR,
        file.file_name
    );
    Ok(LegacyContext {
        old_text,
        old_identity,
        source,
        new_path,
    })
}

fn old_is_modified(root: &Path, old_path: &str, old_text: &str) -> Result<bool, AppError> {
    match super::baseline::read_origin_bytes(root, old_path)? {
        Some(base) => match String::from_utf8(base) {
            Ok(base_text) => Ok(super::provenance::strip_for_compare(&base_text)
                != super::provenance::strip_for_compare(old_text)),
            Err(_) => Ok(true),
        },
        None => Ok(true),
    }
}

fn old_is_active(root: &Path, old_path: &str) -> Result<bool, AppError> {
    let active = super::app_state::active_preset(root)?;
    Ok(active.as_ref().is_some_and(|a| {
        a.origin == super::state::ActiveOrigin::Local && a.path.as_deref() == Some(old_path)
    }))
}

/// 目标新路径上已经存在的有效新版实例：必须落在新分层布局、同资产、同更新线、
/// 版本摘要与目录声明一致，且是下载原件（不是复制 / 导入 / 派生件）。
fn existing_new_identity(
    root: &Path,
    user_root: &Path,
    new_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
    source: &super::source_identity::SourceIdentity,
) -> Option<PresetIdentity> {
    let abs = crate::fsx::paths::resolve_in(user_root, new_path).ok()?;
    if !abs.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&abs).ok()?;
    let tail = super::provenance::parse(&text);
    if let Some(kind) = tail
        .as_ref()
        .and_then(|t| t.origin.as_ref())
        .and_then(|o| o.kind.as_deref())
    {
        if !matches!(kind, "download" | "builtin") {
            return None;
        }
    }
    let identities = identity::load(root).ok()?;
    let ident = identity::resolve_path(&identities, new_path, tail.as_ref(), None)?;
    if ident.path != new_path {
        return None;
    }
    if let Some(anchor) = tail.as_ref().and_then(|t| t.identity_id.as_deref()) {
        if anchor != ident.id {
            return None;
        }
    }
    if ident.fixed.mother_identity_id.is_some() {
        return None;
    }
    if !matches!(
        ident.fixed.origin_kind.as_deref(),
        None | Some("download") | Some("builtin")
    ) {
        return None;
    }
    let asset_key = file.asset_key();
    if ident.logical_key.as_deref() != Some(asset_key.as_str()) {
        return None;
    }
    let expected_track =
        super::local_layout::current_track(catalog.catalog_id.as_deref(), Some(source))?;
    let expected_key = expected_track.key();
    let track_ok = ident
        .track
        .as_ref()
        .map(super::preset_scope::TrackKey::key)
        .is_some_and(|k| k == expected_key)
        || ident
            .upstream
            .as_ref()
            .and_then(|u| u.track.as_deref())
            .is_some_and(|k| k == expected_key)
        || tail
            .as_ref()
            .and_then(|t| t.latest_version().or(t.origin.as_ref()))
            .and_then(super::preset_scope::TrackKey::of_source)
            .map(|t| t.key())
            .is_some_and(|k| k == expected_key);
    if !track_ok {
        return None;
    }
    if let Some(expected_sha) = file.expected_sha() {
        let version_sha = ident
            .current_version
            .as_ref()
            .and_then(|v| v.source_sha256.as_deref())
            .or_else(|| {
                tail.as_ref()
                    .and_then(|t| t.latest_version())
                    .and_then(|v| v.sha256.as_deref())
            });
        if !version_sha.is_some_and(|s| s.eq_ignore_ascii_case(expected_sha)) {
            return None;
        }
    }
    Some(ident.clone())
}

struct OldCleanup<'a> {
    old_path: &'a str,
    old_id: Option<&'a str>,
    old_was_active: bool,
    new_path: &'a str,
    new_id: &'a str,
    snapshot: &'a super::recovery::RecoverySnapshot,
}

/// 旧版已经完整进回收站之后，清理旧工作区账目（尽力而为，不动新版）。
fn cleanup_old_records(root: &Path, user_root: &Path, c: &OldCleanup<'_>) {
    let _ = identity::remove_identity(root, c.old_path, c.old_id, Some(c.new_id));
    if c.old_path != c.new_path {
        let _ = super::source_ledger::remove(root, c.old_path).map(|detached| {
            if !detached.is_empty() {
                let _ = super::identity_ops::detach_paths(root, &detached);
            }
        });
    }
    let mut decision_keys: BTreeSet<&String> = BTreeSet::new();
    decision_keys.extend(c.snapshot.param_decisions.keys());
    decision_keys.extend(c.snapshot.param_origins.keys());
    for key in decision_keys {
        let _ = super::app_state::forget_param_decisions(root, key);
    }
    for key in c.snapshot.remarks.keys() {
        let _ = super::remarks::remove(user_root, key);
    }
    for key in c.snapshot.history.keys() {
        let _ = super::history::clear(root, key);
    }
    if let Some(draft) = &c.snapshot.preset_draft {
        if draft.path.as_deref() == Some(c.old_path) {
            let _ = super::app_state::clear_draft(root);
        }
    }
    if c.snapshot.text_draft.is_some() {
        let _ = super::app_state::clear_text_draft(root);
    }
    if c.old_was_active {
        /* 旧版原本在用：只清掉指向旧版的 active 指针，不擅自把新版设为使用中 */
        let _ = super::app_state::clear_active_preset(root);
    }
}

/// 目标新路径上已有同资产同更新线的有效新版时：只把被点击的旧副本移入回收站并清理旧账目，
/// 复用既有新版（不动它的目录、身份、基线与事务）。
fn finish_reuse(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    ctx: &LegacyContext,
    existing: &PresetIdentity,
    new_file_name: &str,
) -> Result<ReplaceLegacyResult, AppError> {
    let old_modified = old_is_modified(root, old_path, &ctx.old_text)?;
    let old_was_active = old_is_active(root, old_path)?;
    let old_provenance = super::source_ledger::provenance_of(root, old_path);
    let old_content_id = content_id_of(old_provenance.as_ref(), old_path);
    let snapshot = super::recovery::snapshot_of(
        root,
        user_root,
        old_path,
        old_content_id.as_deref(),
        ctx.old_identity.as_ref(),
    );
    let entry = super::recovery::create_with_snapshot(
        root,
        user_root,
        old_path,
        old_provenance,
        snapshot.clone(),
    )?;
    if let Some(ident) = &ctx.old_identity {
        let _ = super::recovery::attach_identity(root, &entry.id, ident);
    }
    let old_id = ctx.old_identity.as_ref().map(|i| i.id.as_str());
    cleanup_old_records(
        root,
        user_root,
        &OldCleanup {
            old_path,
            old_id,
            old_was_active,
            new_path: &ctx.new_path,
            new_id: &existing.id,
            snapshot: &snapshot,
        },
    );
    tracing::info!(
        old_path = %old_path,
        new_path = %ctx.new_path,
        "重建来源：新版已在目标目录，旧副本移入回收站并复用现有新版"
    );
    Ok(ReplaceLegacyResult {
        old_recovery_id: entry.id,
        old_modified,
        old_was_active,
        new_identity_id: existing.id.clone(),
        new_path: ctx.new_path.clone(),
        new_file_name: new_file_name.to_owned(),
        new_layout: true,
    })
}

fn reuse_if_available(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
    ctx: &LegacyContext,
) -> Result<Option<ReplaceLegacyResult>, AppError> {
    if ctx.new_path == old_path {
        return Ok(None);
    }
    let Some(existing) =
        existing_new_identity(root, user_root, &ctx.new_path, catalog, file, &ctx.source)
    else {
        return Ok(None);
    };
    finish_reuse(root, user_root, old_path, ctx, &existing, &file.file_name).map(Some)
}

/// 先尝试「目标新路径已有同资产同更新线的有效新版」的复用路径（不做联网取字节）；
/// 未命中返回 `None`，由调用方沿用正常替换流程。
pub fn try_reuse_existing_new(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
) -> Result<Option<ReplaceLegacyResult>, AppError> {
    let ctx = legacy_context(root, user_root, old_path, file)?;
    reuse_if_available(root, user_root, old_path, catalog, file, &ctx)
}

fn remove_installed_new(root: &Path, user_root: &Path, rel: &str, new_id: &str) {
    let _ = identity::remove_by_id(root, new_id);
    let _ = super::source_ledger::remove(root, rel).map(|detached| {
        if !detached.is_empty() {
            let _ = super::identity_ops::detach_paths(root, &detached);
        }
    });
    if let Ok(p) = crate::fsx::paths::resolve_in(user_root, rel) {
        let _ = std::fs::remove_file(p);
    }
    let _ = super::baseline::remove_origin_copy(root, rel);
}

/// 用给定云端正文替换旧版预设（测试直接注入；生产 IPC 先取字节再调用）。
pub fn replace_with_cloud_text(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
    cloud_text: &str,
) -> Result<ReplaceLegacyResult, AppError> {
    replace_impl(root, user_root, old_path, catalog, file, cloud_text, None)
}

#[cfg(test)]
pub fn replace_with_cloud_text_fail_after(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
    cloud_text: &str,
    fail_after: usize,
) -> Result<ReplaceLegacyResult, AppError> {
    replace_impl(
        root,
        user_root,
        old_path,
        catalog,
        file,
        cloud_text,
        Some(fail_after),
    )
}

fn replace_impl(
    root: &Path,
    user_root: &Path,
    old_path: &str,
    catalog: &Catalog,
    file: &CatalogFile,
    cloud_text: &str,
    fail_after: Option<usize>,
) -> Result<ReplaceLegacyResult, AppError> {
    let ctx = legacy_context(root, user_root, old_path, file)?;
    if let Some(result) = reuse_if_available(root, user_root, old_path, catalog, file, &ctx)? {
        return Ok(result);
    }
    let LegacyContext {
        old_text,
        old_identity,
        source,
        new_path,
    } = ctx;
    let old_id = old_identity.as_ref().map(|i| i.id.clone());
    if new_path != old_path && user_root.join(&new_path).exists() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.replace.602",
            &[],
        )));
    }

    /* 兼容与目录校验：有发布索引时按同一套规则验证，索引未就绪保持可下。 */
    let release = match super::asset_resolver::gate_download_resolution(
        catalog,
        AssetKind::Mkp,
        &format!("{}/{}", file.machine_id, file.version_id),
    ) {
        Ok(res) => res.chosen,
        Err(super::asset_resolver::GateError::IndexNotReady) => {
            super::asset_resolver::release_of_cloud_file(catalog, &file.file_name)
        }
        Err(super::asset_resolver::GateError::NotSupported { .. }) => {
            return Err(AppError::not_supported(messages::text(
                "ui.ipc.catalog.incompatible",
                &[],
            )))
        }
    };
    if let Some(expected) = file.expected_sha() {
        let got = hex_of(cloud_text.as_bytes());
        if !got.eq_ignore_ascii_case(expected) {
            return Err(AppError::invalid_argument(messages::text(
                "ui.runtime.replace.603",
                &[],
            )));
        }
    }

    let old_modified = old_is_modified(root, old_path, &old_text)?;
    let old_was_active = old_is_active(root, old_path)?;

    let now = identity::now_unix();
    let stamp = now_secs();
    let download_record_id = format!("dl_{}", uuid::Uuid::now_v7());
    let line = {
        let mut l = super::local::CatalogLine::of(catalog);
        if let (Some(line), Some(at)) = (
            l.as_mut(),
            catalog.generated_at_by_file.get(&file.file_name),
        ) {
            line.generated_at = Some(at.clone());
        }
        l
    };
    let download_stamp = preset::model::DownloadStamp {
        record_id: Some(download_record_id),
        client_version: Some(super::structure::APP_VERSION.to_owned()),
        client_build: Some(super::client_identity::current().as_str().to_owned()),
        at: Some(stamp),
    };
    let release_ctx = super::release_context::ReleaseContext::resolve(
        catalog,
        line.as_ref(),
        release.as_ref(),
        file,
        Some(&source),
        Some(download_stamp.clone()),
        cloud_text,
    );
    if !catalog.asset_tags().is_empty() && !release_ctx.is_complete() {
        return Err(
            AppError::not_supported(messages::text("ui.ipc.catalog.catalogNotReady", &[]))
                .with_message_code("E_CATALOG_NOT_READY_001")
                .with_detail(format!(
                    "缺少发布上下文字段：{:?}",
                    release_ctx.missing_fields()
                )),
        );
    }
    let rendered = release_ctx.render(cloud_text, &file.path);
    let tail = super::provenance::parse(&rendered);
    let new_id = identity::new_id();
    let mut new_identity = PresetIdentity {
        id: new_id.clone(),
        path: new_path.clone(),
        file_name: file.file_name.clone(),
        ..Default::default()
    };
    identity::merge_identity_from_tail(
        &mut new_identity,
        catalog,
        &new_path,
        &file.file_name,
        tail.as_ref(),
        None,
        now,
    );
    let asset_key = file.asset_key();
    new_identity.logical_key = Some(asset_key.clone());
    new_identity.update_binding = Some(UpdateBinding::Following);
    if new_identity.fixed.origin_kind.is_none() {
        new_identity.fixed.origin_kind = Some("download".to_owned());
    }
    if new_identity.fixed.source_identity.is_none() {
        new_identity.fixed.source_identity = Some(source.clone());
    }
    let user_bytes = super::provenance::with_identity_id(&rendered, &new_id);
    let after_sha = hex_of(user_bytes.as_bytes());
    let source_sha = file
        .expected_sha()
        .map(str::to_owned)
        .unwrap_or_else(|| hex_of(cloud_text.as_bytes()));
    let cur = new_identity.current_version.as_ref();
    let fetch_key = source.key();
    let tx = PresetTransaction {
        id: format!("tx_{}", uuid::Uuid::now_v7()),
        kind: "download".to_owned(),
        at: stamp,
        client_version: Some(super::structure::APP_VERSION.to_owned()),
        client_build_kind: Some(super::client_identity::current().as_str().to_owned()),
        build_fingerprint: Some(crate::build_fingerprint()),
        path: Some(new_path.clone()),
        cloud_file: Some(file.file_name.clone()),
        source_ref: Some(fetch_key.clone()),
        catalog_id: catalog.catalog_id.clone(),
        revision: Some(catalog.revision.clone()),
        published_at: release
            .as_ref()
            .map(|r| r.published_at.clone())
            .or_else(|| catalog.published_at.clone()),
        before_sha256: None,
        after_sha256: Some(after_sha.clone()),
        after_size: Some(user_bytes.len() as u64),
        source_sha256: Some(source_sha.clone()),
        before_release_version: None,
        after_release_version: new_identity
            .current_version
            .as_ref()
            .and_then(|v| v.release_version.clone())
            .or_else(|| release.as_ref().map(|r| r.version.clone())),
        before_release_tag: None,
        after_release_tag: new_identity
            .current_version
            .as_ref()
            .and_then(|v| v.release_tag.clone())
            .or_else(|| release.as_ref().map(|r| r.tag.clone())),
        compatibility_source: cur.and_then(|v| v.compat_source.clone()),
        compatibility_contract_hash: cur
            .and_then(|v| v.compatibility.as_ref())
            .map(|c| c.contract_hash.clone()),
        legacy_record_id: None,
        legacy_kind: None,
        partial: false,
        logical_key: new_identity.logical_key.clone(),
        track: new_identity.track.clone(),
        origin_source: Some(fetch_key.clone()),
        fetch_source: Some(fetch_key.clone()),
        update_detail: None,
    };
    new_identity.append_transaction(tx);

    let build_fingerprint = crate::build_fingerprint();
    let catalog_stamp = super::source_ledger::CatalogStamp {
        catalog_id: catalog.catalog_id.as_deref(),
        release_tag: release.as_ref().map(|r| r.tag.as_str()),
        release_version: release.as_ref().map(|r| r.version.as_str()),
        source_channel: catalog.source_channel.as_deref(),
        client_version: Some(super::structure::APP_VERSION),
        build_fingerprint: Some(&build_fingerprint),
        matched_release_version: release.as_ref().map(|r| r.version.as_str()),
        fallback_from_version: None,
        fallback_reason: None,
        revision: &catalog.revision,
        published_at: release
            .as_ref()
            .map(|r| r.published_at.as_str())
            .or(catalog.published_at.as_deref()),
    };
    let ledger = super::source_ledger::make_download_entry(
        &new_path,
        Some(&source),
        &file.file_name,
        &catalog_stamp,
        Some(source_sha.as_str()),
    );

    /* ① 暂存新版并校验；此时旧版完全未动。 */
    let staging_dir = root.join("staging");
    std::fs::create_dir_all(&staging_dir).map_err(|e| AppError::io(e.to_string()))?;
    let staging = staging_dir.join(format!("replace-{new_id}.toml"));
    crate::fsx::atomic::atomic_write(&staging, user_bytes.as_bytes())?;
    if std::fs::read(&staging).ok().as_deref() != Some(user_bytes.as_bytes()) {
        cleanup_staging(&staging);
        return Err(AppError::io(messages::text("ui.runtime.replace.603", &[])));
    }
    if fail_after == Some(1) {
        cleanup_staging(&staging);
        return Err(AppError::internal("模拟替换中断：暂存后".to_owned()));
    }

    /* ② 旧版完整快照进回收站（失败则旧版原样保留）。 */
    let old_provenance = super::source_ledger::provenance_of(root, old_path);
    let old_content_id = content_id_of(old_provenance.as_ref(), old_path);
    let snapshot = super::recovery::snapshot_of(
        root,
        user_root,
        old_path,
        old_content_id.as_deref(),
        old_identity.as_ref(),
    );
    let entry = match super::recovery::create_with_snapshot(
        root,
        user_root,
        old_path,
        old_provenance,
        snapshot.clone(),
    ) {
        Ok(e) => e,
        Err(e) => {
            cleanup_staging(&staging);
            return Err(e);
        }
    };
    if let Some(ident) = &old_identity {
        let _ = super::recovery::attach_identity(root, &entry.id, ident);
    }
    if fail_after == Some(2) {
        let _ = rollback_old(root, user_root, &entry.id);
        cleanup_staging(&staging);
        return Err(AppError::internal(
            "模拟替换中断：旧版进回收站后".to_owned(),
        ));
    }

    /* ③ 事务安装新版（新目录 / 新 PID / 新身份 / 新来源账）。 */
    let item = super::download_tx::TxItem::content(
        new_path.clone(),
        None,
        cloud_text.as_bytes().to_vec(),
        user_bytes.clone().into_bytes(),
        Some(ledger),
        true,
    )
    .with_identity(new_identity.clone());
    let installed =
        super::download_tx::execute_transaction(root, user_root, "replace_legacy", vec![item]);
    let baseline_result = installed
        .as_ref()
        .map_err(|e| e.clone())
        .and_then(|_| super::baseline::refresh_origin_copy(root, user_root, &new_path));
    if let Err(e) = baseline_result {
        remove_installed_new(root, user_root, &new_path, &new_id);
        let _ = rollback_old(root, user_root, &entry.id);
        cleanup_staging(&staging);
        return Err(e);
    }
    if fail_after == Some(3) {
        remove_installed_new(root, user_root, &new_path, &new_id);
        let _ = rollback_old(root, user_root, &entry.id);
        cleanup_staging(&staging);
        return Err(AppError::internal("模拟替换中断：新版安装后".to_owned()));
    }

    /* ④ 清理旧工作区账目（旧版已完整在回收站；此步尽力而为，不丢失任何一方）。 */
    cleanup_old_records(
        root,
        user_root,
        &OldCleanup {
            old_path,
            old_id: old_id.as_deref(),
            old_was_active,
            new_path: &new_path,
            new_id: &new_id,
            snapshot: &snapshot,
        },
    );
    cleanup_staging(&staging);
    Ok(ReplaceLegacyResult {
        old_recovery_id: entry.id,
        old_modified,
        old_was_active,
        new_identity_id: new_id,
        new_path,
        new_file_name: file.file_name.clone(),
        new_layout: true,
    })
}
