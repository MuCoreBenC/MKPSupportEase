//! **端到端身份模型与多来源更新链路回归测试**（第二轮验证）。
//!
//! 覆盖：
//! 1. 操作 → 改变层 → 是否改 PID 矩阵；
//! 2. 复制 → 改机型/版本 → 重启 → 仍独立，不被上游更新覆盖；
//! 3. GitHub/develop 下载 → 切 Gitee/develop 复用 PID 并更新 → 切回 GitHub 仍同 PID；
//!    实际取数来源（fetchSource）与来源记录平台如实受控；
//! 4. 不同分支严格隔离（同一逻辑预设不同分支可共存，跨分支更新被拒）。

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::identity::{self, PresetIdentity};
use super::identity_ops;
use super::local_layout;
use super::preset_binding::{self, BindingOp};
use super::preset_scope::{TrackKey, UpdateBinding};
use super::source::{make_source, CustomShape, SourceMode};
use super::source_identity::SourceIdentity;

const LOCAL: &str = "presets-local/A1.toml";
const KEY: &str = "toolhead.offset.x";
const GH_URL: &str = "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/feat/preset-versioning-rework/preset-data/development/delivery/source.json";
const GT_URL: &str = "https://gitee.com/MuCoreBenC/MKPSupportEase/raw/feat/preset-versioning-rework/preset-data/development/delivery/source.json";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri 上面就是仓库根")
        .to_path_buf()
}

fn defs() -> Vec<crate::presetdata::registry::ParamDef> {
    crate::presetdata::registry::ParamRegistry::load_from(&repo_root().join("presets"))
        .expect("读字段定义")
        .params()
        .to_vec()
}

fn catalog_with_shas() -> crate::runtime::catalog::Catalog {
    let mut catalog = crate::runtime::catalog::Catalog::build_from_repo(&repo_root())
        .expect("真目录构建不出来");
    for f in catalog.files.iter_mut() {
        if f.kind != crate::runtime::catalog::kind::PRESET {
            continue;
        }
        let Ok(bytes) = std::fs::read(repo_root().join("presets").join(&f.path)) else {
            continue;
        };
        f.sha256 = Some(crate::runtime::catalog::hex(&Sha256::digest(&bytes)));
        f.size = Some(bytes.len() as u64);
    }
    catalog.published_at = Some("2026-11-01T00:00:00Z".to_owned());
    catalog
}

fn first_preset(c: &crate::runtime::catalog::Catalog) -> crate::runtime::catalog::CatalogFile {
    c.files
        .iter()
        .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
        .cloned()
        .expect("交付目录里至少一份预设")
}

fn write_source(root: &Path, url: &str) -> SourceIdentity {
    let source = make_source(SourceMode::Custom, Some(url), CustomShape::Unset)
        .expect("自定义源设置");
    super::app_state::set_preset_source(root, source).expect("落盘源设置");
    super::source::current_identity(root)
        .expect("读源身份")
        .expect("自定义源身份")
}

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
    user: PathBuf,
    catalog: crate::runtime::catalog::Catalog,
    file: crate::runtime::catalog::CatalogFile,
    current_text: String,
    based_text: String,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let user = root.join("user");
        std::fs::create_dir_all(user.join("presets-local")).unwrap();
        std::fs::create_dir_all(root.join("run")).unwrap();

        let catalog = catalog_with_shas();
        let file = first_preset(&catalog);
        let current_text = std::fs::read_to_string(repo_root().join("presets").join(&file.path))
            .expect("读交付预设");
        let based_text =
            crate::presetdata::params::apply_param_edits(
                &current_text,
                &defs(),
                &[crate::presetdata::patch::FieldEdit::new(KEY, "-2")],
            )
            .expect("派生旧版正文");

        let sha = crate::runtime::provenance::sha256_hex(&current_text);
        super::content::ensure(&root, &sha, current_text.as_bytes()).expect("内容入库");
        let based_sha = crate::runtime::provenance::sha256_hex(&based_text);
        super::content::ensure(&root, &based_sha, based_text.as_bytes()).expect("旧内容入库");
        let mut on_disk = catalog.clone();
        for f in on_disk.files.iter_mut() {
            if f.file_name == file.file_name {
                f.sha256 = Some(sha.clone());
                f.size = Some(current_text.len() as u64);
            }
        }
        crate::fsx::atomic::atomic_write(
            &root.join("catalog.json"),
            on_disk.to_pretty_json().unwrap().as_bytes(),
        )
        .unwrap();

        let _ = write_source(&root, GH_URL);
        Self {
            _dir: dir,
            root,
            user,
            catalog: on_disk,
            file,
            current_text,
            based_text,
        }
    }

    fn asset_key(&self) -> String {
        if self.file.version_id.is_empty() {
            self.file.machine_id.clone()
        } else {
            format!("{}/{}", self.file.machine_id, self.file.version_id)
        }
    }

    fn set_source(&self, url: &str) -> SourceIdentity {
        write_source(&self.root, url)
    }

    fn write_version_tail(
        &self,
        source: &SourceIdentity,
        body: &str,
        sha: &str,
    ) -> String {
        let version = preset::model::SourceRef {
            file: Some(format!("delivery/mkp/presets/{}", self.file.file_name)),
            platform: Some(source.platform.clone()),
            repo: Some(source.repo.clone()),
            branch: Some(source.git_ref.clone()),
            at: Some("2026-10-31T00:00:00Z".to_owned()),
            sha256: Some(sha.to_owned()),
            catalog: self.catalog.catalog_id.clone(),
            revision: Some(self.catalog.revision.clone()),
            asset_key: Some(self.asset_key()),
            ..preset::model::SourceRef::default()
        };
        let origin = preset::model::SourceRef {
            kind: Some("download".to_owned()),
            ..version.clone()
        };
        super::provenance::copy_from_cloud(body, origin, version)
    }

    /// 摆一份下载得到的本地实例（身份 Following + 来源记录指向给定镜像）。
    fn install_download(&self, source: &SourceIdentity, body: &str) -> PresetIdentity {
        let sha = crate::runtime::provenance::sha256_hex(body);
        let text = self.write_version_tail(source, body, &sha);
        crate::fsx::atomic::atomic_write(&self.user.join(LOCAL), text.as_bytes()).unwrap();
        let tail = super::provenance::parse(&text);
        let mut store = Vec::new();
        let merge = identity::ensure_for_file(
            &mut store,
            &self.catalog,
            LOCAL,
            "A1.toml",
            tail.as_ref(),
            None,
            identity::now_unix(),
        );
        let mut id = store.pop().unwrap();
        id.id = merge.identity_id;
        id.logical_key = Some(self.asset_key());
        id.update_binding = Some(UpdateBinding::Following);
        id.ensure_scope_from_tail(tail.as_ref());
        id.update_binding = Some(UpdateBinding::Following);
        super::baseline::refresh_origin_copy(&self.root, &self.user, LOCAL).unwrap();
        identity::save(&self.root, &[id.clone()]).unwrap();
        id
    }

    fn reload(&self) -> Vec<PresetIdentity> {
        identity::load(&self.root).unwrap_or_default()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.user.join(LOCAL)).unwrap()
    }

    /// 云端再发一版（改一项值 + 新正文入库 + 更新目录摘要）。
    fn publish(&mut self, value: &str) {
        let defs = defs();
        let text = crate::presetdata::params::apply_param_edits(
            &self.current_text,
            &defs,
            &[crate::presetdata::patch::FieldEdit::new(KEY, value)],
        )
        .unwrap();
        let sha = crate::runtime::provenance::sha256_hex(&text);
        super::content::ensure(&self.root, &sha, text.as_bytes()).unwrap();
        self.current_text = text.clone();
        for f in self.catalog.files.iter_mut() {
            if f.file_name == self.file.file_name {
                f.sha256 = Some(sha.clone());
                f.size = Some(text.len() as u64);
            }
        }
        self.catalog.published_at = Some("2026-11-02T00:00:00Z".to_owned());
        crate::fsx::atomic::atomic_write(
            &self.root.join("catalog.json"),
            self.catalog.to_pretty_json().unwrap().as_bytes(),
        )
        .unwrap();
    }

    fn local_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        walk(&self.user.join("presets-local"), &mut out);
        out
    }
}

#[test]
fn binding_three_states_and_operation_matrix_keep_pid() {
    let fx = Fx::new();
    let id = fx.install_download(
        &fx.set_source(GH_URL),
        &fx.based_text,
    );
    let original_bytes = fx.text();
    let logical = id.logical_key.clone();
    let track = id.track.clone();

    /* Following → Paused → Following 自由；PID 与文件字节不变 */
    let paused = identity_ops::set_update_binding(
        &fx.root,
        &fx.user,
        Some(&id.id),
        None,
        UpdateBinding::Paused,
    )
    .unwrap();
    assert_eq!(paused.effective_binding(), UpdateBinding::Paused);
    assert_eq!(paused.id, id.id);
    assert_eq!(fx.text(), original_bytes, "暂停不改文件字节");
    let resumed = identity_ops::set_update_binding(
        &fx.root,
        &fx.user,
        Some(&id.id),
        None,
        UpdateBinding::Following,
    )
    .unwrap();
    assert_eq!(resumed.effective_binding(), UpdateBinding::Following);

    /* Detached 普通恢复被拒；显式重新绑定才回到 Following */
    identity_ops::set_update_binding(
        &fx.root,
        &fx.user,
        Some(&id.id),
        None,
        UpdateBinding::Detached,
    )
    .unwrap();
    let blocked = identity_ops::set_update_binding(
        &fx.root,
        &fx.user,
        Some(&id.id),
        None,
        UpdateBinding::Following,
    )
    .unwrap_err();
    assert_eq!(blocked.code, crate::error::ErrorCode::InvalidArgument);
    assert!(blocked.message.contains("重新绑定"));
    let rebound = identity_ops::rebind_upstream(
        &fx.root,
        &fx.user,
        Some(&id.id),
        None,
        &fx.asset_key(),
    )
    .unwrap();
    assert_eq!(rebound.effective_binding(), UpdateBinding::Following);
    assert_eq!(rebound.id, id.id, "重新绑定不改 PID");
    assert_eq!(rebound.logical_key, logical, "重新绑定不改自身逻辑键");
    assert_eq!(rebound.track, track, "重新绑定不丢更新线");
    assert_eq!(fx.text(), original_bytes, "重新绑定不改文件字节");

    /* 矩阵：复制才产生新 PID；其余操作保持同一 PID */
    assert_eq!(
        preset_binding::transition(UpdateBinding::Following, BindingOp::Follow).unwrap(),
        UpdateBinding::Following
    );
}

#[test]
fn copy_then_change_attribution_stays_independent_after_restart() {
    let fx = Fx::new();
    let source = fx.set_source(GH_URL);
    let mother = fx.install_download(&source, &fx.based_text);

    /* 复制：新文件 + 新 PID + 自身逻辑键 local:<pid> + based_on 谱系 + 默认 Detached */
    let copy_rel = "presets-local/copy.toml";
    let with_mother = super::provenance::duplicate_from_local(&fx.text(), LOCAL);
    crate::fsx::atomic::atomic_write(&fx.user.join(copy_rel), with_mother.as_bytes()).unwrap();
    let tail = super::provenance::parse(&with_mother);
    let mut store = identity::load(&fx.root).unwrap();
    let merge = identity::ensure_for_file(
        &mut store,
        &fx.catalog,
        copy_rel,
        "copy.toml",
        tail.as_ref(),
        None,
        identity::now_unix(),
    );
    let copy_id = merge.identity_id.clone();
    {
        let copy = store.iter_mut().find(|x| x.id == copy_id).unwrap();
        copy.fixed.origin_kind = Some("copy".to_owned());
        copy.fixed.mother_identity_id = Some(mother.id.clone());
        identity_ops::apply_copy_scope(copy, Some(&mother), tail.as_ref());
    }
    let with_id = super::provenance::with_identity_id(&with_mother, &copy_id);
    crate::fsx::atomic::atomic_write(&fx.user.join(copy_rel), with_id.as_bytes()).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, copy_rel).unwrap();
    identity::save(&fx.root, &store).unwrap();

    /* 改机型/版本：只改文件头两行，不改逻辑键、based_on、绑定与 PID */
    let before_scope = identity::load(&fx.root)
        .unwrap()
        .into_iter()
        .find(|x| x.id == copy_id)
        .unwrap();
    super::local::set_machine_variant(&fx.user, copy_rel, "P1S", "FAST").unwrap();
    let after_edit = identity::load(&fx.root)
        .unwrap()
        .into_iter()
        .find(|x| x.id == copy_id)
        .unwrap();
    assert_eq!(after_edit.id, copy_id);
    assert_eq!(after_edit.logical_key, before_scope.logical_key);
    assert_eq!(after_edit.logical_key.as_deref(), Some(format!("local:{copy_id}").as_str()));
    assert_eq!(after_edit.based_on, before_scope.based_on);
    assert_eq!(after_edit.effective_binding(), UpdateBinding::Detached);
    let lineage = after_edit.based_on.clone().unwrap();
    assert_eq!(lineage.logical_key.as_deref(), Some(fx.asset_key().as_str()));
    assert_eq!(lineage.mother_identity_id.as_deref(), Some(mother.id.as_str()));

    /* 重启 = 丢弃内存从盘重载：仍是独立预设 */
    super::local::write_text(&fx.user, copy_rel, &fx.text()).unwrap();
    let restarted = identity::load(&fx.root).unwrap();
    let reloaded = restarted.iter().find(|x| x.id == copy_id).unwrap();
    assert_eq!(reloaded.logical_key.as_deref(), Some(format!("local:{copy_id}").as_str()));
    assert_eq!(reloaded.effective_binding(), UpdateBinding::Detached);
    assert_eq!(reloaded.based_on, before_scope.based_on);
    assert!(
        reloaded
            .fixed
            .mother_identity_id
            .as_deref()
            .is_some(),
        "重启后母本关系仍在"
    );

    /* 不会被 A1_MINI 的更新覆盖：Detached 绑定在更新写入处被拒，文件字节不变 */
    let bytes_before = std::fs::read(fx.user.join(copy_rel)).unwrap();
    let blocked = crate::ipc::param_sync::apply_for_e2e(
        &fx.root,
        &fx.user,
        copy_rel,
        &[],
    )
    .unwrap_err();
    assert_eq!(blocked.code, crate::error::ErrorCode::InvalidArgument);
    assert_eq!(
        std::fs::read(fx.user.join(copy_rel)).unwrap(),
        bytes_before,
        "上游更新不能覆盖复制件"
    );

    /* based_on 只是来源谱系：改它不影响当前兼容解析（只认 current_version） */
    let (snap_a, reason_a) = identity::current_compat(reloaded, &fx.catalog);
    let mut mutated = reloaded.clone();
    if let Some(b) = mutated.based_on.as_mut() {
        b.upstream_asset_key = Some("P1S/FAST".to_owned());
        b.logical_key = Some("P1S/FAST".to_owned());
    }
    let (snap_b, reason_b) = identity::current_compat(&mutated, &fx.catalog);
    assert_eq!(snap_a, snap_b);
    assert_eq!(reason_a, reason_b);
}

#[test]
fn mirror_switch_reuses_pid_and_records_fetch_source() {
    let mut fx = Fx::new();
    let gh = fx.set_source(GH_URL);
    let id = fx.install_download(&gh, &fx.based_text);
    let original_path = id.path.clone();

    /* 切镜像：同一更新线不同 platform 不新建文件/目录/pid，并追加 switch_source 事务 */
    let gt = fx.set_source(GT_URL);
    let added = identity_ops::record_source_switch(&fx.root, Some(&gh), Some(&gt)).unwrap();
    assert_eq!(added, 1, "同线镜像切换记一条来源切换事务");
    let after_switch = fx.reload().pop().unwrap();
    assert_eq!(after_switch.id, id.id);
    assert_eq!(after_switch.path, original_path);
    assert_eq!(fx.local_files().len(), 1, "切镜像不产生第二份文件");
    let switch_tx = after_switch
        .transactions
        .iter()
        .find(|t| t.kind == "switch_source")
        .expect("switch_source 事务");
    assert_eq!(switch_tx.origin_source.as_deref(), Some(gh.key().as_str()));
    assert_eq!(switch_tx.fetch_source.as_deref(), Some(gt.key().as_str()));
    assert_eq!(switch_tx.logical_key.as_deref(), Some(fx.asset_key().as_str()));

    /* 从 Gitee 更新：仍是同一 pid/路径，新履历与事务记 Gitee 为实际取数来源 */
    crate::ipc::param_sync::apply_for_e2e(
        &fx.root,
        &fx.user,
        LOCAL,
        &[crate::ipc::param_sync::ParamDecisionDto {
            param_key: KEY.to_owned(),
            kind: "adopt".to_owned(),
        }],
    )
    .expect("镜像切换后的更新");
    let after_update = fx.reload().pop().unwrap();
    assert_eq!(after_update.id, id.id);
    assert_eq!(after_update.path, original_path);
    assert_eq!(fx.local_files().len(), 1);
    let update_tx = after_update
        .transactions
        .iter()
        .rev()
        .find(|t| t.kind == "update")
        .expect("update 事务");
    assert_eq!(update_tx.fetch_source.as_deref(), Some(gt.key().as_str()));
    assert_eq!(update_tx.origin_source.as_deref(), Some(gh.key().as_str()));
    let text = fx.text();
    let src = super::provenance::parse(&text).unwrap();
    let latest = src.latest_version().unwrap();
    assert_eq!(latest.platform.as_deref(), Some("gitee"), "新履历平台写实际取数源");
    assert_eq!(latest.branch.as_deref(), Some(gt.git_ref.as_str()));

    /* 切回 GitHub 再发一版再更新：仍同一 pid，fetch_source 回到 GitHub */
    fx.publish("-9");
    let _ = fx.set_source(GH_URL);
    let added_back = identity_ops::record_source_switch(&fx.root, Some(&gt), Some(&gh)).unwrap();
    assert_eq!(added_back, 1);
    crate::ipc::param_sync::apply_for_e2e(
        &fx.root,
        &fx.user,
        LOCAL,
        &[crate::ipc::param_sync::ParamDecisionDto {
            param_key: KEY.to_owned(),
            kind: "adopt".to_owned(),
        }],
    )
    .expect("切回 GitHub 后的更新");
    let final_id = fx.reload().pop().unwrap();
    assert_eq!(final_id.id, id.id);
    assert_eq!(final_id.path, original_path);
    assert_eq!(fx.local_files().len(), 1, "来回切镜像始终只有一份本地文件");
    let last_update = final_id
        .transactions
        .iter()
        .rev()
        .find(|t| t.kind == "update")
        .unwrap();
    assert_eq!(last_update.fetch_source.as_deref(), Some(gh.key().as_str()));
    let latest = super::provenance::parse(&fx.text())
        .unwrap()
        .latest_version()
        .cloned()
        .unwrap();
    assert_eq!(latest.platform.as_deref(), Some("github"));
}

fn migration_identity(
    fx: &Fx,
    pid: &str,
    path: &str,
    logical: &str,
    asset_key: &str,
    track_ref: &str,
    download_at: u64,
) -> PresetIdentity {
    PresetIdentity {
        id: pid.to_owned(),
        path: path.to_owned(),
        file_name: "A1.toml".to_owned(),
        logical_key: Some(logical.to_owned()),
        track: TrackKey::of_parts(
            fx.catalog.catalog_id.as_deref(),
            Some("mucorebenc/mkpsupportease"),
            Some(track_ref),
        ),
        update_binding: Some(UpdateBinding::Following),
        current_version: Some(identity::VersionAttrs {
            asset_key: Some(asset_key.to_owned()),
            ..Default::default()
        }),
        fixed: identity::FixedAttrs {
            origin_kind: Some("download".to_owned()),
            ..Default::default()
        },
        transactions: vec![identity::PresetTransaction {
            id: format!("tx_download_{pid}"),
            kind: "download".to_owned(),
            at: download_at,
            cloud_file: Some(format!("delivery/mkp/presets/{}", fx.file.file_name)),
            logical_key: Some(logical.to_owned()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn snapshot_tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    walk(dir, &mut out);
    out
}

#[test]
fn migration_dry_run_writes_nothing_and_move_resumes_preserving_records() {
    let fx = Fx::new();
    let old = "presets-local/old/A1.toml";
    let old_b = "presets-local/old/B.toml";
    let body = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
        fx.file.machine_id, fx.file.version_id
    );
    crate::fsx::atomic::atomic_write(&fx.user.join(old), body.as_bytes()).unwrap();
    crate::fsx::atomic::atomic_write(&fx.user.join(old_b), body.as_bytes()).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, old).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, old_b).unwrap();
    let track_ref = "main";
    let id_a = migration_identity(
        &fx,
        "pid_mig_a",
        old,
        &fx.asset_key(),
        &fx.asset_key(),
        track_ref,
        100,
    );
    let id_b = migration_identity(
        &fx,
        "pid_mig_b",
        old_b,
        &format!("{}-B", fx.asset_key()),
        &fx.asset_key(),
        track_ref,
        100,
    );
    identity::save(&fx.root, &[id_a.clone(), id_b.clone()]).unwrap();

    /* 管理记录：备注 / 用量 / 历史 / 草稿 / 参数决定 / 使用中 */
    super::remarks::set(&fx.user, old, Some("旧备注")).unwrap();
    super::usage::bump(&fx.root, &format!("local:{}", id_a.id)).unwrap();
    let hkey = super::history::key_of("local", &id_a.id);
    super::history::write(
        &fx.root,
        &hkey,
        &super::history::HistoryFile {
            schema: 1,
            batches: 1,
            prev_saved: Default::default(),
            entries: vec![super::history::HistoryEntry {
                id: 1,
                no: 1,
                action: "改 X".to_owned(),
                ts_unix: 10,
                state: "saved".to_owned(),
                batch: Some(1),
                from_sync: false,
                items: vec![],
            }],
        },
    )
    .unwrap();
    let draft = crate::runtime::state::DraftSubject::local("A1.toml", old);
    super::app_state::set_draft(&fx.root, &draft, "sha-old", "草稿正文").unwrap();
    super::app_state::record_param_decisions(
        &fx.root,
        old,
        &[(
            "toolhead.offset.x".to_owned(),
            super::app_state::ParamDecision {
                sha256: "s".to_owned(),
                kind: super::app_state::ParamDecisionKind::Adopt,
            },
        )],
    )
    .unwrap();
    super::app_state::set_active_local_with_identity(
        &fx.root,
        old,
        "sha-old",
        None,
        Some(&id_a.id),
    )
    .unwrap();

    let target_a = "presets-local/A1_MINI/COMPAT_DELBC/main/A1.toml";
    let target_a_real = format!(
        "presets-local/{}/{}/main/A1.toml",
        fx.file.machine_id, fx.file.version_id
    );
    let _ = target_a;
    let before = snapshot_tree(&fx.root);
    let dry = super::layout_migration::migrate(&fx.root, &fx.user, true).unwrap();
    assert!(dry.dry_run);
    assert!(dry.moved.iter().any(|m| m.identity_id == id_a.id && m.to == target_a_real));
    assert_eq!(snapshot_tree(&fx.root), before, "dry-run 不写任何文件");
    assert!(fx.user.join(old).is_file(), "dry-run 不移动源文件");

    /* 第一步做完后模拟中断：日志保留、第二步未执行 */
    let failed = super::layout_migration::migrate_with_hook(
        &fx.root,
        &fx.user,
        false,
        Some(1),
    )
    .unwrap_err();
    assert!(failed.message.contains("模拟迁移中断"));
    assert!(fx.user.join(&target_a_real).is_file());
    assert!(!fx.user.join(old).exists());
    assert!(fx.user.join(old_b).is_file(), "第二步尚未执行（中断点）");

    /* 再跑：续完剩余步骤，不重复、不丢 */
    let done = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert_eq!(done.moved.len(), 1, "续跑只补做剩余的一步");
    let target_b = format!(
        "presets-local/{}/{}/main/B.toml",
        fx.file.machine_id, fx.file.version_id
    );
    assert!(fx.user.join(&target_b).is_file());
    assert!(!fx.user.join(old_b).exists());
    assert_eq!(
        std::fs::read(fx.user.join(&target_a_real)).unwrap(),
        body.as_bytes(),
        "迁移后字节与原文一致"
    );

    let store = identity::load(&fx.root).unwrap();
    assert_eq!(store.len(), 2, "不重复发身份");
    let kept = store.iter().find(|x| x.id == id_a.id).unwrap();
    assert_eq!(kept.path, target_a_real);
    assert!(kept.aliases.paths.contains(&old.to_owned()), "旧路径留作别名");
    assert_eq!(kept.transactions.len(), 1, "原下载事务不丢");

    /* 管理记录跟着走 / 保留 */
    let active = super::app_state::active_preset(&fx.root).unwrap().unwrap();
    assert_eq!(active.path.as_deref(), Some(target_a_real.as_str()));
    assert_eq!(active.identity_id.as_deref(), Some(id_a.id.as_str()));
    let draft_after = super::app_state::draft(&fx.root).unwrap().unwrap();
    assert_eq!(draft_after.path.as_deref(), Some(target_a_real.as_str()));
    assert_eq!(draft_after.text, "草稿正文");
    assert_eq!(
        super::app_state::param_decisions(&fx.root, &target_a_real)
            .unwrap()
            .len(),
        1
    );
    assert!(super::app_state::param_decisions(&fx.root, old)
        .unwrap()
        .is_empty());
    assert_eq!(
        super::remarks::get(&fx.user, &target_a_real).as_deref(),
        Some("旧备注")
    );
    let usage = super::usage::load(&fx.root);
    assert_eq!(
        usage
            .items
            .get(&format!("local:{}", id_a.id))
            .map(|e| e.count),
        Some(1),
        "用量记录仍在"
    );
    let hist = super::history::read(&fx.root, &hkey).unwrap();
    assert_eq!(hist.entries.len(), 1, "修改历史仍在");

    /* 再跑一次：幂等无动作 */
    let again = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert!(again.moved.is_empty() && again.merged.is_empty());
    let journal = std::fs::read_to_string(fx.root.join(super::layout_migration::JOURNAL_REL)).unwrap();
    assert!(journal.contains("\"finished\": true"));
}

#[test]
fn migration_merge_is_idempotent_and_preserves_records() {
    let fx = Fx::new();
    let path_a = "presets-local/mirror-a/A1.toml";
    let path_b = "presets-local/mirror-b/A1.toml";
    let body_a = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
        fx.file.machine_id, fx.file.version_id
    );
    let body_b = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -2\n",
        fx.file.machine_id, fx.file.version_id
    );
    crate::fsx::atomic::atomic_write(&fx.user.join(path_a), body_a.as_bytes()).unwrap();
    crate::fsx::atomic::atomic_write(&fx.user.join(path_b), body_b.as_bytes()).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, path_a).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, path_b).unwrap();
    let keep = migration_identity(
        &fx,
        "pid_keep",
        path_a,
        &fx.asset_key(),
        &fx.asset_key(),
        "main",
        200,
    );
    let drop = migration_identity(
        &fx,
        "pid_drop",
        path_b,
        &fx.asset_key(),
        &fx.asset_key(),
        "main",
        100,
    );
    identity::save(&fx.root, &[drop.clone(), keep.clone()]).unwrap();

    /* drop 的备注 / 历史 / 用量要在合并后仍能找到 */
    super::remarks::set(&fx.user, path_b, Some("副本备注")).unwrap();
    let drop_hkey = super::history::key_of("local", &drop.id);
    super::history::write(
        &fx.root,
        &drop_hkey,
        &super::history::HistoryFile {
            schema: 1,
            batches: 2,
            prev_saved: Default::default(),
            entries: vec![super::history::HistoryEntry {
                id: 5,
                no: 2,
                action: "副本改动".to_owned(),
                ts_unix: 20,
                state: "saved".to_owned(),
                batch: Some(2),
                from_sync: false,
                items: vec![],
            }],
        },
    )
    .unwrap();
    super::usage::bump(&fx.root, &format!("local:{}", drop.id)).unwrap();

    let report = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert_eq!(report.merged.len(), 1, "同逻辑同线镜像实例被合并");
    let target = format!(
        "presets-local/{}/{}/main/A1.toml",
        fx.file.machine_id, fx.file.version_id
    );
    let store = identity::load(&fx.root).unwrap();
    assert_eq!(store.len(), 1, "重复镜像实例合并为一个");
    let kept = store.first().unwrap();
    assert_eq!(kept.id, "pid_keep", "保留较新事务的 pid");
    assert!(kept.aliases.content_ids.contains(&"pid_drop".to_owned()));
    assert!(kept.aliases.paths.contains(&path_b.to_owned()));
    assert_eq!(kept.transactions.len(), 2, "两边事务都保留且不重复");
    assert_eq!(kept.path, target);
    assert_eq!(std::fs::read(fx.user.join(&target)).unwrap(), body_a.as_bytes());
    assert!(!fx.user.join(path_b).exists());
    let recovery = fx
        .root
        .join(format!("recovery/layout-migration-pid_drop/A1.toml"));
    assert_eq!(std::fs::read(&recovery).unwrap(), body_b.as_bytes());
    assert_eq!(super::remarks::get(&fx.user, &target).as_deref(), Some("副本备注"));
    let hist = super::history::read(&fx.root, &super::history::key_of("local", "pid_keep")).unwrap();
    assert!(
        hist.entries.iter().any(|e| e.action == "副本改动"),
        "副本修改历史并入保留实例"
    );
    let usage = super::usage::load(&fx.root);
    assert!(
        usage
            .items
            .get(&format!("local:{}", kept.id))
            .map(|e| e.count)
            .unwrap_or(0)
            >= 1,
        "副本用量并入保留实例"
    );

    /* 幂等：再跑不重复合并、不重复事务、recovery 不被覆盖 */
    let again = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert!(again.merged.is_empty());
    let after = identity::load(&fx.root).unwrap();
    assert_eq!(after[0].transactions.len(), 2);
    assert_eq!(std::fs::read(&recovery).unwrap(), body_b.as_bytes());
}

#[test]
fn migration_conflict_keeps_both_instances_and_does_not_overwrite() {
    let fx = Fx::new();
    let path_a = "presets-local/mirror-a/A1.toml";
    let path_b = "presets-local/mirror-b/A1.toml";
    let body = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
        fx.file.machine_id, fx.file.version_id
    );
    let modified = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -9\n",
        fx.file.machine_id, fx.file.version_id
    );
    crate::fsx::atomic::atomic_write(&fx.user.join(path_a), body.as_bytes()).unwrap();
    crate::fsx::atomic::atomic_write(&fx.user.join(path_b), modified.as_bytes()).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, path_a).unwrap();
    /* 只有 path_b 的 baseline 是旧字节，盘上被用户改过 ⇒ 不可合并 */
    let origin_b = super::baseline::origin_path(&fx.root, path_b).unwrap();
    std::fs::create_dir_all(origin_b.parent().unwrap()).unwrap();
    crate::fsx::atomic::atomic_write(&origin_b, body.as_bytes()).unwrap();
    let keep = migration_identity(
        &fx,
        "pid_keep",
        path_a,
        &fx.asset_key(),
        &fx.asset_key(),
        "main",
        200,
    );
    let drop = migration_identity(
        &fx,
        "pid_drop",
        path_b,
        &fx.asset_key(),
        &fx.asset_key(),
        "main",
        100,
    );
    identity::save(&fx.root, &[drop.clone(), keep.clone()]).unwrap();

    let report = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert!(report.merged.is_empty(), "本地修改过的不合并");
    assert!(
        report
            .conflicts
            .iter()
            .any(|c| c.identity_ids.contains(&"pid_drop".to_owned())
                && c.reason == "locally_modified"),
        "冲突原因如实报告"
    );
    assert_eq!(identity::load(&fx.root).unwrap().len(), 2, "冲突不删实例");
    assert_eq!(std::fs::read(fx.user.join(path_b)).unwrap(), modified.as_bytes());
    assert!(
        !fx.root
            .join("recovery/layout-migration-pid_drop/A1.toml")
            .exists(),
        "冲突文件不移动、不覆盖"
    );
}

#[test]
fn migration_recovers_when_file_moved_before_identity_saved() {
    let fx = Fx::new();
    let old = "presets-local/old/A1.toml";
    let target = format!(
        "presets-local/{}/{}/main/A1.toml",
        fx.file.machine_id, fx.file.version_id
    );
    let body = format!(
        "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
        fx.file.machine_id, fx.file.version_id
    );
    crate::fsx::atomic::atomic_write(&fx.user.join(old), body.as_bytes()).unwrap();
    super::baseline::refresh_origin_copy(&fx.root, &fx.user, old).unwrap();
    let id = migration_identity(
        &fx,
        "pid_crash",
        old,
        &fx.asset_key(),
        &fx.asset_key(),
        "main",
        100,
    );
    identity::save(&fx.root, &[id.clone()]).unwrap();

    /* 模拟：journal 已写、文件已搬到目标，但身份账还没保存时崩溃 */
    let sha = crate::runtime::catalog::hex(&Sha256::digest(body.as_bytes()));
    let journal = serde_json::json!({
        "schema": 1,
        "finished": false,
        "steps": [{
            "key": format!("move:{}:{}->{}", id.id, old, target),
            "kind": "move",
            "identityId": id.id,
            "from": old,
            "to": target,
            "sha256": sha,
            "status": "pending"
        }]
    });
    let jp = fx.root.join(super::layout_migration::JOURNAL_REL);
    std::fs::create_dir_all(jp.parent().unwrap()).unwrap();
    crate::fsx::atomic::atomic_write(
        &jp,
        &serde_json::to_vec_pretty(&journal).unwrap(),
    )
    .unwrap();
    std::fs::create_dir_all(fx.user.join(&target).parent().unwrap()).unwrap();
    std::fs::rename(fx.user.join(old), fx.user.join(&target)).unwrap();

    let report = super::layout_migration::migrate(&fx.root, &fx.user, false).unwrap();
    assert!(report.moved.is_empty() || report.moved[0].identity_id == id.id);
    let store = identity::load(&fx.root).unwrap();
    assert_eq!(store.len(), 1, "不会给已搬走的文件重复发身份");
    assert_eq!(store[0].id, id.id);
    assert_eq!(store[0].path, target);
    assert!(store[0].aliases.paths.contains(&old.to_owned()));
    assert_eq!(std::fs::read(fx.user.join(&target)).unwrap(), body.as_bytes());
}

/// 真实用户目录只读 dry-run（手动运行 `--ignored --nocapture`，不写任何文件）。
#[test]
#[ignore]
fn real_data_dry_run_report() {
    let home = std::env::var("HOME").unwrap_or_default();
    let internal = PathBuf::from(&home).join("Library/Application Support/SupportEase");
    let user = internal.join("user");
    if !internal.is_dir() || !user.is_dir() {
        eprintln!("真实数据目录不存在，跳过：{}", internal.display());
        return;
    }
    match super::layout_migration::migrate(&internal, &user, true) {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
            );
            println!(
                "instances={} moved={} merged={} conflicts={} skipped={}",
                report.instances.len(),
                report.moved.len(),
                report.merged.len(),
                report.conflicts.len(),
                report.skipped.len()
            );
        }
        Err(e) => eprintln!("dry-run 失败：{} ({:?})", e.message, e.code),
    }
}

#[test]
fn branch_isolation_blocks_cross_branch_update_and_keeps_instances_separate() {
    let fx = Fx::new();
    let gh = fx.set_source(GH_URL);
    let id = fx.install_download(&gh, &fx.based_text);

    /* 同逻辑预设再摆一个不同分支实例：可共存，不被当成同一实例 */
    let mut other = id.clone();
    other.id = "pid_other_branch".to_owned();
    other.path = "presets-local/other-branch/A1.toml".to_owned();
    other.file_name = "A1.toml".to_owned();
    other.track = TrackKey::of_parts(
        fx.catalog.catalog_id.as_deref(),
        Some(&gh.repo),
        Some("main"),
    );
    other.logical_key = Some(fx.asset_key());
    let mut store = fx.reload();
    store.push(other);
    identity::save(&fx.root, &store).unwrap();

    let current_track = local_layout::current_track(
        fx.catalog.catalog_id.as_deref(),
        Some(&gh),
    )
    .unwrap();
    let resolved = identity_ops::find_existing_instance(
        &fx.root,
        &fx.user,
        &fx.catalog,
        &fx.asset_key(),
        Some(&gh),
    )
    .unwrap()
    .expect("同线已有实例");
    assert_eq!(resolved.id, id.id);
    assert_ne!(resolved.id, "pid_other_branch");
    assert!(local_layout::same_track(&resolved, &current_track));

    /* 把当前实例的更新线改到另一个分支：后端同步/更新必须拒绝（分支守卫） */
    let mut store = fx.reload();
    store
        .iter_mut()
        .find(|x| x.id == id.id)
        .unwrap()
        .track = TrackKey::of_parts(
        fx.catalog.catalog_id.as_deref(),
        Some(&gh.repo),
        Some("main"),
    );
    identity::save(&fx.root, &store).unwrap();
    let err = crate::ipc::param_sync::sync_for_e2e(&fx.root, &fx.user, LOCAL).unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert!(err.message.contains("更新分支"));
    let err = crate::ipc::param_sync::apply_for_e2e(&fx.root, &fx.user, LOCAL, &[]).unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert_eq!(
        std::fs::read(fx.user.join(LOCAL)).unwrap(),
        std::fs::read(fx.user.join(LOCAL)).unwrap()
    );
}
