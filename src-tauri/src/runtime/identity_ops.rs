//! **不依赖 AppHandle 的身份操作服务**：绑定切换、显式重新绑定、镜像实例复用、
//! 来源切换事务与分支守卫。IPC 命令只做薄适配，测试直接调用这里。

use std::path::Path;

use postprocess::diag::messages;

use crate::error::AppError;

use super::catalog::Catalog;
use super::identity::{
    self, PresetBindingChange, PresetCopySnapshot, PresetFileEvent, PresetIdentity,
    PresetRebindChange, PresetTransaction,
};
use super::local_layout;
use super::preset_binding::{self, BindingOp};
use super::preset_scope::{self, BasedOn, TrackKey, UpdateBinding, UpstreamRef};
use super::preset_update_policy::MetadataRepair;
use super::source_identity::SourceIdentity;

/// 在身份账里按 id / 旧别名 / 路径定位下标。
pub fn index_of_identity(
    store: &[PresetIdentity],
    identity_id: Option<&str>,
    path: Option<&str>,
) -> Option<usize> {
    identity_id
        .and_then(|id| {
            store.iter().position(|x| x.id == id).or_else(|| {
                identity::lookup_id(store, id)
                    .and_then(|resolved| store.iter().position(|x| x.id == resolved))
            })
        })
        .or_else(|| {
            path.and_then(|p| {
                store.iter().position(|x| {
                    identity::resolve_path(std::slice::from_ref(x), p, None, None).is_some()
                })
            })
        })
}

fn client_event_fields() -> (Option<String>, Option<String>, Option<String>) {
    (
        Some(crate::runtime::structure::APP_VERSION.to_owned()),
        Some(
            crate::runtime::client_identity::current()
                .as_str()
                .to_owned(),
        ),
        Some(crate::build_fingerprint()),
    )
}

/// 当前实例的 Git 来源三元组：`(source_ref, platform, repo, git_ref)`。
/// 优先固定来源身份，其次上游引用与更新线；缺项保持 `None`，不拼造。
pub(crate) fn lineage_fields(
    id: &PresetIdentity,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    if let Some(src) = id.fixed.source_identity.as_ref() {
        return (
            Some(src.key()),
            Some(src.platform.clone()),
            Some(src.repo.clone()),
            Some(src.git_ref.clone()),
        );
    }
    if let Some(up) = id.upstream.as_ref() {
        let platform = up.platform.clone();
        let repo = up.repo.clone();
        let git_ref = up.git_ref.clone();
        let source_ref = match (platform.as_deref(), repo.as_deref(), git_ref.as_deref()) {
            (Some(p), Some(r), Some(g)) => Some(format!("{p}#{r}@{g}")),
            _ => None,
        };
        if platform.is_some() || repo.is_some() || git_ref.is_some() {
            return (source_ref, platform, repo, git_ref);
        }
    }
    if let Some(track) = id.track.as_ref() {
        return (None, None, track.repo.clone(), track.git_ref.clone());
    }
    (None, None, None, None)
}

fn upstream_fields(
    up: Option<&UpstreamRef>,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let Some(up) = up else {
        return (None, None, None, None);
    };
    let platform = up.platform.clone();
    let repo = up.repo.clone();
    let git_ref = up.git_ref.clone();
    let source_ref = match (platform.as_deref(), repo.as_deref(), git_ref.as_deref()) {
        (Some(p), Some(r), Some(g)) => Some(format!("{p}#{r}@{g}")),
        _ => None,
    };
    (source_ref, platform, repo, git_ref)
}

fn new_file_event(id: &PresetIdentity, kind: &str, at: u64) -> PresetFileEvent {
    let (client_version, client_build_kind, build_fingerprint) = client_event_fields();
    PresetFileEvent {
        id: identity::new_event_id(),
        kind: kind.to_owned(),
        at,
        client_version,
        client_build_kind,
        build_fingerprint,
        path: Some(id.path.clone()),
        copy: None,
        binding: None,
        rebind: None,
    }
}

/// 复制时的来源快照（母本身份、当时谱系、上游与 Git 来源）。
pub fn copy_snapshot_of(source: &PresetIdentity) -> PresetCopySnapshot {
    let (source_ref, platform, repo, git_ref) = lineage_fields(source);
    PresetCopySnapshot {
        source_identity_id: Some(source.id.clone()),
        source_file_name: Some(source.file_name.clone()),
        source_path: Some(source.path.clone()),
        source_logical_key: source.logical_key.clone(),
        source_based_on: source.based_on.clone(),
        source_upstream: source.upstream.clone(),
        source_track: source.track.clone(),
        source_ref,
        platform,
        repo,
        git_ref,
    }
}

/// 切换绑定三态：只改身份账（`update_binding`），不改 TOML、不丢来源与历史。
pub fn set_update_binding(
    root: &Path,
    user_root: &Path,
    identity_id: Option<&str>,
    path: Option<&str>,
    target: UpdateBinding,
) -> Result<PresetIdentity, AppError> {
    let mut store = identity::load(root).unwrap_or_default();
    let idx = index_of_identity(&store, identity_id, path).ok_or_else(|| {
        AppError::not_found(messages::text(
            "ui.runtime.local.404",
            &[("rel", path.unwrap_or_default())],
        ))
    })?;
    let target_path = store[idx].path.clone();
    if let Ok(text) = super::local::read_text(user_root, &target_path) {
        let tail = super::provenance::parse(&text);
        store[idx].ensure_scope_from_tail(tail.as_ref());
    }
    let current = store[idx].effective_binding();
    let next = preset_binding::apply_operation(current, BindingOp::from_target(target))?;
    if next == UpdateBinding::Following && store[idx].upstream.is_none() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.514",
            &[],
        )));
    }
    let upstream = store[idx].upstream.clone();
    let track = store[idx].track.clone();
    let (source_ref, platform, repo, git_ref) = lineage_fields(&store[idx]);
    store[idx].update_binding = Some(next);
    if current != next {
        let at = identity::now_unix();
        let mut event = new_file_event(&store[idx], "binding", at);
        event.binding = Some(PresetBindingChange {
            from: current,
            to: next,
            reason: None,
            upstream,
            track,
            source_ref,
            platform,
            repo,
            git_ref,
        });
        store[idx].append_event(event);
    }
    identity::save(root, &store)?;
    Ok(store[idx].clone())
}

/// 显式重新绑定到某个上游资产（校验机型 / 版本 / 目录唯一性），成功后进入 Following。
pub fn rebind_upstream(
    root: &Path,
    user_root: &Path,
    identity_id: Option<&str>,
    path: Option<&str>,
    asset_key: &str,
) -> Result<PresetIdentity, AppError> {
    let catalog = crate::runtime::load_released_catalog(root)?;
    let mut store = identity::load(root).unwrap_or_default();
    let idx = index_of_identity(&store, identity_id, path).ok_or_else(|| {
        AppError::not_found(messages::text(
            "ui.runtime.local.404",
            &[("rel", path.unwrap_or_default())],
        ))
    })?;
    let key = asset_key.trim();
    let Some((machine, version)) = key.split_once('/') else {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.516",
            &[("key", key)],
        )));
    };
    let target_path = store[idx].path.clone();
    let text = super::local::read_text(user_root, &target_path)?;
    let own_machine = super::provenance::parse_machine_from_content(&text).unwrap_or_default();
    let own_version = super::provenance::parse_variant_from_content(&text).unwrap_or_default();
    if !own_machine.eq_ignore_ascii_case(machine) || !own_version.eq_ignore_ascii_case(version) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.515",
            &[],
        )));
    }
    let hits: Vec<_> = catalog
        .files
        .iter()
        .filter(|f| {
            f.kind == crate::runtime::catalog::kind::PRESET
                && f.machine_id.eq_ignore_ascii_case(machine)
                && f.version_id.eq_ignore_ascii_case(version)
        })
        .collect();
    if hits.len() != 1 {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.516",
            &[("key", key)],
        )));
    }
    let file = hits[0];
    let cloud = super::source::current_identity(root).ok().flatten();
    let track = TrackKey::of_parts(
        catalog.catalog_id.as_deref(),
        cloud.as_ref().map(|c| c.repo.as_str()),
        cloud.as_ref().map(|c| c.git_ref.as_str()),
    );
    let old_binding = store[idx].effective_binding();
    let old_upstream = store[idx].upstream.clone();
    let old_track = store[idx].track.clone();
    let entry = &mut store[idx];
    let new_upstream = UpstreamRef {
        asset_key: Some(key.to_owned()),
        track: track.as_ref().map(|t| t.key()),
        platform: cloud
            .as_ref()
            .map(|c| c.platform.clone())
            .or_else(|| old_upstream.as_ref().and_then(|u| u.platform.clone())),
        repo: cloud
            .as_ref()
            .map(|c| c.repo.clone())
            .or_else(|| old_upstream.as_ref().and_then(|u| u.repo.clone())),
        git_ref: cloud
            .as_ref()
            .map(|c| c.git_ref.clone())
            .or_else(|| old_upstream.as_ref().and_then(|u| u.git_ref.clone())),
        remote_path: Some(file.path.clone()),
        version_key: old_upstream.as_ref().and_then(|u| u.version_key.clone()),
    };
    entry.upstream = Some(new_upstream.clone());
    entry.track = track.clone();
    if entry.logical_key.is_none() {
        entry.logical_key = Some(if preset_scope::is_derived_origin(&entry.fixed) {
            preset_scope::local_logical_key(&entry.id)
        } else {
            key.to_owned()
        });
    }
    /* 显式重新绑定是唯一允许 Detached → Following 的路径 */
    let next_binding = preset_binding::transition(old_binding, BindingOp::Rebind)
        .unwrap_or(UpdateBinding::Following);
    entry.update_binding = Some(next_binding);
    let (source_ref, platform, repo, git_ref) = upstream_fields(entry.upstream.as_ref());
    let at = identity::now_unix();
    let mut event = new_file_event(entry, "rebind", at);
    event.rebind = Some(PresetRebindChange {
        from_binding: old_binding,
        to_binding: next_binding,
        from_upstream: old_upstream,
        to_upstream: Some(new_upstream),
        from_track: old_track,
        to_track: track,
        source_ref,
        platform,
        repo,
        git_ref,
    });
    entry.append_event(event);
    identity::save(root, &store)?;
    Ok(store[idx].clone())
}

/// 来源切换事务：同一更新线（repo + ref 相同）只换了镜像 platform 时，给该线的
/// Following 实例追加 `switch_source` 事务（不改字节、不改 pid）。
///
/// 不同更新线（分支 / 仓库变化）或同一镜像不记；返回新增事务数。
pub fn record_source_switch(
    root: &Path,
    previous: Option<&SourceIdentity>,
    next: Option<&SourceIdentity>,
) -> Result<usize, AppError> {
    let (Some(old), Some(new)) = (previous, next) else {
        return Ok(0);
    };
    if old.key() == new.key() {
        return Ok(0);
    }
    /* 只记录同仓库同分支的镜像切换；换分支是另一个操作 */
    if !old.repo.eq_ignore_ascii_case(&new.repo) || old.git_ref != new.git_ref {
        return Ok(0);
    }
    let catalog = crate::runtime::load_released_catalog(root).ok();
    let catalog_id = catalog.as_ref().and_then(|c| c.catalog_id.clone());
    let track = TrackKey::of_parts(catalog_id.as_deref(), Some(&new.repo), Some(&new.git_ref));
    let Some(track) = track else {
        return Ok(0);
    };
    let mut store = identity::load(root).unwrap_or_default();
    let now = identity::now_unix();
    let mut changed = 0usize;
    for id in store.iter_mut() {
        if id.effective_binding() != UpdateBinding::Following {
            continue;
        }
        if !local_layout::same_track(id, &track) {
            continue;
        }
        let latest = id.latest_transaction().cloned().unwrap_or_default();
        let tx = PresetTransaction {
            id: identity::new_transaction_id(),
            kind: "switch_source".to_owned(),
            at: now,
            client_version: Some(crate::runtime::structure::APP_VERSION.to_owned()),
            client_build_kind: Some(
                crate::runtime::client_identity::current()
                    .as_str()
                    .to_owned(),
            ),
            build_fingerprint: Some(crate::build_fingerprint()),
            path: Some(id.path.clone()),
            cloud_file: latest
                .cloud_file
                .clone()
                .or_else(|| id.upstream.as_ref().and_then(|u| u.remote_path.clone())),
            source_ref: Some(old.key()),
            catalog_id: track.catalog_id.clone().or(latest.catalog_id.clone()),
            revision: latest.revision.clone(),
            published_at: latest.published_at.clone(),
            before_sha256: None,
            after_sha256: None,
            source_sha256: id
                .current_version
                .as_ref()
                .and_then(|v| v.source_sha256.clone())
                .or(latest.source_sha256.clone()),
            before_release_version: latest.before_release_version.clone(),
            after_release_version: latest.after_release_version.clone(),
            before_release_tag: latest.before_release_tag.clone(),
            after_release_tag: latest.after_release_tag.clone(),
            compatibility_source: latest.compatibility_source.clone(),
            compatibility_contract_hash: latest.compatibility_contract_hash.clone(),
            legacy_record_id: None,
            legacy_kind: None,
            partial: false,
            logical_key: id.logical_key.clone(),
            track: id.track.clone(),
            origin_source: Some(old.key()),
            fetch_source: Some(new.key()),
            update_detail: None,
        };
        if id.append_transaction(tx) {
            changed += 1;
        }
    }
    if changed > 0 {
        identity::save(root, &store)?;
    }
    Ok(changed)
}

/// 复制 / 导入后的身份范围写入（纯内存，供 IPC 与测试共用）：
/// 自身逻辑键 `local:<pid>`、默认 `Detached`、`based_on` 保留来源谱系与母本信息。
pub fn apply_copy_scope(
    id: &mut PresetIdentity,
    mother: Option<&PresetIdentity>,
    tail: Option<&preset::model::SourceProvenance>,
) {
    let upstream = tail.and_then(UpstreamRef::of_source);
    let upstream_key = upstream
        .as_ref()
        .and_then(preset_scope::upstream_logical_key);
    id.logical_key = Some(preset_scope::local_logical_key(&id.id));
    id.update_binding = Some(UpdateBinding::Detached);
    id.based_on = Some(BasedOn {
        logical_key: mother
            .and_then(|m| m.logical_key.clone())
            .or(upstream_key.clone()),
        mother_identity_id: id
            .fixed
            .mother_identity_id
            .clone()
            .or_else(|| mother.map(|m| m.id.clone())),
        mother_path: mother.map(|m| m.path.clone()),
        upstream_asset_key: upstream_key,
        upstream_track: upstream.as_ref().and_then(|u| u.track.clone()),
    });
    if upstream.is_some() {
        id.upstream = upstream;
    }
}

/// 母本被删除后把直接副本的身份绑定落到 `Detached`（永久独立，不跟随云端更新）。
/// 只改身份账，不动文件字节；返回实际改动的身份数。
pub fn detach_paths(root: &Path, paths: &[String]) -> Result<usize, AppError> {
    if paths.is_empty() {
        return Ok(0);
    }
    let mut store = identity::load(root).unwrap_or_default();
    let mut changed = 0usize;
    for path in paths {
        let hit_id = identity::resolve_path(&store, path, None, None).map(|x| x.id.clone());
        let Some(id) = hit_id else {
            continue;
        };
        if let Some(entry) = store.iter_mut().find(|x| x.id == id) {
            let current = entry.effective_binding();
            if current != UpdateBinding::Detached {
                let upstream = entry.upstream.clone();
                let track = entry.track.clone();
                let (source_ref, platform, repo, git_ref) = lineage_fields(entry);
                entry.update_binding = Some(UpdateBinding::Detached);
                let at = identity::now_unix();
                let mut event = new_file_event(entry, "binding", at);
                event.binding = Some(PresetBindingChange {
                    from: current,
                    to: UpdateBinding::Detached,
                    reason: Some("mother_removed".to_owned()),
                    upstream,
                    track,
                    source_ref,
                    platform,
                    repo,
                    git_ref,
                });
                entry.append_event(event);
                changed += 1;
            }
        }
    }
    if changed > 0 {
        identity::save(root, &store)?;
    }
    Ok(changed)
}

/// 按当前目录与源配置查「同一逻辑预设 + 同一更新线」的已有本地实例。
/// 用于下载/跨镜像复用前解析：存在则复用同一 pid/路径，不产生第二份文件。
pub fn find_existing_instance(
    root: &Path,
    user_root: &Path,
    catalog: &Catalog,
    asset_key: &str,
    source_identity: Option<&SourceIdentity>,
) -> Result<Option<PresetIdentity>, AppError> {
    let track = local_layout::current_track(catalog.catalog_id.as_deref(), source_identity);
    let Some(track) = track else {
        return Ok(None);
    };
    let identities = identity::load(root).unwrap_or_default();
    let Some(hit) = local_layout::find_instance(&identities, asset_key, &track) else {
        return Ok(None);
    };
    /* 目标目录/资产唯一性校验；不通过就不复用（由调用方报错 / 走旧逻辑） */
    local_layout::validate_track_target(catalog, hit, asset_key)?;
    if user_root.join(&hit.path).is_file() {
        Ok(Some(hit.clone()))
    } else {
        Ok(None)
    }
}

/// 普通更新时补齐**可安全修复**的管理元数据；只补空、不覆盖，不改路径/绑定。
///
/// 目前从下载记录与身份已有交易里补固定属性（下载记录 id、客户端版本/构建类型、
/// 下载时间、最初下载时间、逻辑键）；缺失的内容由调用方决定是否失败，这里只尽力。
pub fn repair_identity_metadata(
    root: &Path,
    path: &str,
    identities: &mut [PresetIdentity],
) -> Vec<MetadataRepair> {
    let Some(ident) = identities
        .iter_mut()
        .find(|x| x.path == path || x.aliases.paths.iter().any(|p| p == path))
    else {
        return Vec::new();
    };
    let record = super::download_records::latest_for_path(root, path)
        .ok()
        .flatten();
    let mut out = Vec::new();
    let earliest_tx = ident
        .transactions
        .iter()
        .filter(|t| t.kind == "download")
        .min_by_key(|t| t.at)
        .map(|t| {
            (
                t.at,
                t.client_version.clone(),
                t.client_build_kind.clone(),
                t.id.clone(),
            )
        });

    if ident.fixed.download_record_id.is_none() {
        let value = record.as_ref().map(|r| r.id.clone()).or_else(|| {
            ident
                .transactions
                .iter()
                .max_by_key(|t| t.at)
                .map(|t| t.id.clone())
        });
        if let Some(v) = value {
            ident.fixed.download_record_id = Some(v);
            out.push(MetadataRepair::DownloadRecord);
        }
    }
    if ident.fixed.download_client_version.is_none() {
        let value = record
            .as_ref()
            .and_then(|r| r.client_version.clone())
            .or_else(|| earliest_tx.as_ref().and_then(|t| t.1.clone()));
        if let Some(v) = value {
            ident.fixed.download_client_version = Some(v);
            out.push(MetadataRepair::ClientVersion);
        }
    }
    if ident.fixed.download_client_build.is_none() {
        let value = record
            .as_ref()
            .and_then(|r| r.client_build_kind.clone())
            .or_else(|| earliest_tx.as_ref().and_then(|t| t.2.clone()));
        if let Some(v) = value {
            ident.fixed.download_client_build = Some(v);
            out.push(MetadataRepair::ClientBuildKind);
        }
    }
    if ident.fixed.download_at.is_none() {
        let value = record
            .as_ref()
            .map(|r| r.at)
            .or_else(|| earliest_tx.as_ref().map(|t| t.0));
        if let Some(v) = value {
            ident.fixed.download_at = Some(v);
            out.push(MetadataRepair::DownloadTime);
        }
    }
    if ident.fixed.first_downloaded_at.is_none() {
        let value = earliest_tx
            .as_ref()
            .map(|t| t.0)
            .or_else(|| record.as_ref().map(|r| r.at));
        if let Some(v) = value {
            ident.fixed.first_downloaded_at = Some(v);
            out.push(MetadataRepair::DownloadTime);
        }
    }
    if ident.logical_key.is_none() {
        if let Some(key) = ident.upstream.as_ref().and_then(|u| u.asset_key.clone()) {
            ident.logical_key = Some(key);
            out.push(MetadataRepair::LogicalKey);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_scope_is_independent_and_keeps_lineage() {
        let mother = PresetIdentity {
            id: "pid_mother".to_owned(),
            logical_key: Some("A1_MINI/COMPAT_DELBC".to_owned()),
            path: "presets-local/A1.toml".to_owned(),
            ..Default::default()
        };
        let mut copy = PresetIdentity {
            id: "pid_copy".to_owned(),
            fixed: identity::FixedAttrs {
                mother_identity_id: Some("pid_mother".to_owned()),
                origin_kind: Some("copy".to_owned()),
                ..Default::default()
            },
            ..Default::default()
        };
        apply_copy_scope(&mut copy, Some(&mother), None);
        assert_eq!(copy.logical_key.as_deref(), Some("local:pid_copy"));
        assert_eq!(copy.effective_binding(), UpdateBinding::Detached);
        let lineage = copy.based_on.unwrap();
        assert_eq!(lineage.logical_key.as_deref(), Some("A1_MINI/COMPAT_DELBC"));
        assert_eq!(lineage.mother_identity_id.as_deref(), Some("pid_mother"));
    }

    #[test]
    fn detach_paths_sets_detached_binding() {
        let root = tempfile::tempdir().unwrap();
        let store = vec![PresetIdentity {
            id: "pid_copy".to_owned(),
            path: "presets-local/A copy.toml".to_owned(),
            update_binding: Some(UpdateBinding::Following),
            ..Default::default()
        }];
        identity::save(root.path(), &store).unwrap();
        let path = "presets-local/A copy.toml".to_owned();
        assert_eq!(
            detach_paths(root.path(), std::slice::from_ref(&path)).unwrap(),
            1
        );
        let after = identity::load(root.path()).unwrap();
        assert_eq!(after[0].update_binding, Some(UpdateBinding::Detached));
        assert_eq!(after[0].events.len(), 1, "自动独立要记一条绑定事件");
        let change = after[0].events[0]
            .binding
            .as_ref()
            .expect("绑定事件要带状态变化");
        assert_eq!(change.from, UpdateBinding::Following);
        assert_eq!(change.to, UpdateBinding::Detached);
        assert_eq!(change.reason.as_deref(), Some("mother_removed"));
        assert_eq!(detach_paths(root.path(), &[path]).unwrap(), 0);
        assert_eq!(identity::load(root.path()).unwrap()[0].events.len(), 1);
    }

    #[test]
    fn binding_changes_record_from_and_to_events() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = vec![PresetIdentity {
            id: "pid_follow".to_owned(),
            path: "presets-local/A.toml".to_owned(),
            update_binding: Some(UpdateBinding::Following),
            upstream: Some(UpstreamRef {
                asset_key: Some("A1/FAST".to_owned()),
                ..Default::default()
            }),
            fixed: identity::FixedAttrs {
                source_identity: Some(SourceIdentity {
                    platform: "gitee".to_owned(),
                    repo: "mu/mkpsupportease".to_owned(),
                    git_ref: "feat/x".to_owned(),
                }),
                ..Default::default()
            },
            ..Default::default()
        }];
        identity::save(root, &store).unwrap();
        set_update_binding(root, root, Some("pid_follow"), None, UpdateBinding::Paused).unwrap();
        set_update_binding(
            root,
            root,
            Some("pid_follow"),
            None,
            UpdateBinding::Following,
        )
        .unwrap();
        let after = identity::load(root).unwrap();
        let events = &after[0].events;
        assert_eq!(events.len(), 2);
        let paused = events
            .iter()
            .find(|e| {
                e.binding.as_ref().is_some_and(|b| {
                    b.from == UpdateBinding::Following && b.to == UpdateBinding::Paused
                })
            })
            .expect("暂停事件");
        assert_eq!(paused.kind, "binding");
        assert_eq!(
            paused.client_version.as_deref(),
            Some(crate::runtime::structure::APP_VERSION)
        );
        let change = paused.binding.as_ref().unwrap();
        assert_eq!(change.platform.as_deref(), Some("gitee"));
        assert_eq!(change.repo.as_deref(), Some("mu/mkpsupportease"));
        assert_eq!(change.git_ref.as_deref(), Some("feat/x"));
        assert!(events.iter().any(|e| {
            e.binding.as_ref().is_some_and(|b| {
                b.from == UpdateBinding::Paused && b.to == UpdateBinding::Following
            })
        }));
    }

    #[test]
    fn copy_snapshot_carries_source_identity_and_git_lineage() {
        let source = PresetIdentity {
            id: "pid_src".to_owned(),
            path: "presets-local/Source.toml".to_owned(),
            file_name: "Source.toml".to_owned(),
            logical_key: Some("A1_MINI/FAST".to_owned()),
            track: Some(TrackKey {
                catalog_id: Some("support-ease".to_owned()),
                repo: Some("mu/mkpsupportease".to_owned()),
                git_ref: Some("feat/x".to_owned()),
            }),
            fixed: identity::FixedAttrs {
                source_identity: Some(SourceIdentity {
                    platform: "gitee".to_owned(),
                    repo: "mu/mkpsupportease".to_owned(),
                    git_ref: "feat/x".to_owned(),
                }),
                ..Default::default()
            },
            ..Default::default()
        };
        let snap = copy_snapshot_of(&source);
        assert_eq!(snap.source_identity_id.as_deref(), Some("pid_src"));
        assert_eq!(snap.source_file_name.as_deref(), Some("Source.toml"));
        assert_eq!(
            snap.source_ref.as_deref(),
            Some("gitee#mu/mkpsupportease@feat/x")
        );
        assert_eq!(snap.platform.as_deref(), Some("gitee"));
        assert_eq!(snap.repo.as_deref(), Some("mu/mkpsupportease"));
        assert_eq!(snap.git_ref.as_deref(), Some("feat/x"));
    }
}
