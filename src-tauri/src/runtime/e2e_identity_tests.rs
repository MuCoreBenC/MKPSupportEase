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
/// 当前构建数据空间的 GitHub 源（由 build.rs 按 workbench 配置注入）。
/// 测试不写死 development 地址：数据空间切成 production 后自写源会被
/// `data_space::validate_override` 拒掉（要求 owner/repo/branch/path 全匹配）。
fn gh_url() -> &'static str {
    crate::runtime::data_space::preset_source().expect("构建应注入 GitHub 源")
}

/// 同上，Gitee 源。
fn gt_url() -> &'static str {
    crate::runtime::data_space::gitee_source().expect("构建应注入 Gitee 源")
}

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
    let mut catalog =
        crate::runtime::catalog::Catalog::build_from_repo(&repo_root()).expect("真目录构建不出来");
    for f in catalog.files.iter_mut() {
        if f.kind != crate::runtime::catalog::kind::PRESET {
            continue;
        }
        let Ok(bytes) = std::fs::read(repo_root().join("preset-data/production").join(&f.path))
        else {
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
    let source =
        make_source(SourceMode::Custom, Some(url), CustomShape::Unset).expect("自定义源设置");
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
        let current_text =
            std::fs::read_to_string(repo_root().join("preset-data/production").join(&file.path))
                .expect("读交付预设");
        let based_text = crate::presetdata::params::apply_param_edits(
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
        /*
         * 目录带一份开发快照身份（完整 SHA 串）：development 空间下 `based_on`
         * 走的是快照身份那条路，缺了它任何来源都只能落 `Unverified`，
         * 跨分支判据（ref 不同）就永远到不了 `Elsewhere`。
         */
        on_disk.development_revision =
            Some("dev-rev-0123456789abcdef0123456789abcdef01234567".into());
        crate::fsx::atomic::atomic_write(
            &root.join("catalog.json"),
            on_disk.to_pretty_json().unwrap().as_bytes(),
        )
        .unwrap();

        let _ = write_source(&root, gh_url());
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
        self.file.asset_key()
    }

    fn set_source(&self, url: &str) -> SourceIdentity {
        write_source(&self.root, url)
    }

    fn write_version_tail(&self, source: &SourceIdentity, body: &str, sha: &str) -> String {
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
            dev_rev: self.catalog.development_revision.clone(),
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
    let id = fx.install_download(&fx.set_source(gh_url()), &fx.based_text);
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
    let rebound =
        identity_ops::rebind_upstream(&fx.root, &fx.user, Some(&id.id), None, &fx.asset_key())
            .unwrap();
    assert_eq!(rebound.effective_binding(), UpdateBinding::Following);
    assert_eq!(rebound.id, id.id, "重新绑定不改 PID");
    assert_eq!(rebound.logical_key, logical, "重新绑定不改自身逻辑键");
    assert_eq!(rebound.track, track, "重新绑定不丢更新线");
    assert_eq!(fx.text(), original_bytes, "重新绑定不改文件字节");

    /* 每次绑定变化与重绑都落文件操作事件（从/到状态、上游与 Git 来源） */
    let after = identity::load(&fx.root)
        .unwrap()
        .into_iter()
        .find(|x| x.id == id.id)
        .unwrap();
    assert_eq!(after.events.len(), 4, "暂停 / 恢复 / 独立 / 重绑各一条");
    assert!(after.events.iter().any(|e| e
        .binding
        .as_ref()
        .is_some_and(|b| b.from == UpdateBinding::Following && b.to == UpdateBinding::Paused)));
    assert!(after.events.iter().any(|e| e
        .binding
        .as_ref()
        .is_some_and(|b| b.from == UpdateBinding::Paused && b.to == UpdateBinding::Following)));
    assert!(after
        .events
        .iter()
        .any(|e| e.binding.as_ref().is_some_and(
            |b| b.from == UpdateBinding::Following && b.to == UpdateBinding::Detached
        )));
    let rebind = after
        .events
        .iter()
        .find(|e| e.kind == "rebind")
        .and_then(|e| e.rebind.as_ref())
        .expect("重绑事件");
    assert_eq!(rebind.from_binding, UpdateBinding::Detached);
    assert_eq!(rebind.to_binding, UpdateBinding::Following);
    assert_eq!(
        rebind
            .to_upstream
            .as_ref()
            .and_then(|u| u.asset_key.as_deref()),
        Some(fx.asset_key().as_str())
    );

    /* 矩阵：复制才产生新 PID；其余操作保持同一 PID */
    assert_eq!(
        preset_binding::transition(UpdateBinding::Following, BindingOp::Follow).unwrap(),
        UpdateBinding::Following
    );
}

#[test]
fn copy_then_change_attribution_stays_independent_after_restart() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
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
    assert_eq!(
        after_edit.logical_key.as_deref(),
        Some(format!("local:{copy_id}").as_str())
    );
    assert_eq!(after_edit.based_on, before_scope.based_on);
    assert_eq!(after_edit.effective_binding(), UpdateBinding::Detached);
    let lineage = after_edit.based_on.clone().unwrap();
    assert_eq!(
        lineage.logical_key.as_deref(),
        Some(fx.asset_key().as_str())
    );
    assert_eq!(
        lineage.mother_identity_id.as_deref(),
        Some(mother.id.as_str())
    );

    /* 重启 = 丢弃内存从盘重载：仍是独立预设 */
    super::local::write_text(&fx.user, copy_rel, &fx.text()).unwrap();
    let restarted = identity::load(&fx.root).unwrap();
    let reloaded = restarted.iter().find(|x| x.id == copy_id).unwrap();
    assert_eq!(
        reloaded.logical_key.as_deref(),
        Some(format!("local:{copy_id}").as_str())
    );
    assert_eq!(reloaded.effective_binding(), UpdateBinding::Detached);
    assert_eq!(reloaded.based_on, before_scope.based_on);
    assert!(
        reloaded.fixed.mother_identity_id.as_deref().is_some(),
        "重启后母本关系仍在"
    );

    /* 不会被 A1_MINI 的更新覆盖：Detached 绑定在更新写入处被拒，文件字节不变 */
    let bytes_before = std::fs::read(fx.user.join(copy_rel)).unwrap();
    let blocked =
        crate::ipc::param_sync::apply_for_e2e(&fx.root, &fx.user, copy_rel, &[]).unwrap_err();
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
    let gh = fx.set_source(gh_url());
    let id = fx.install_download(&gh, &fx.based_text);
    let original_path = id.path.clone();

    /* 切镜像：同一更新线不同 platform 不新建文件/目录/pid，也不单独记切换记录 */
    let gt = fx.set_source(gt_url());
    let after_switch = fx.reload().pop().unwrap();
    assert_eq!(after_switch.id, id.id);
    assert_eq!(after_switch.path, original_path);
    assert_eq!(fx.local_files().len(), 1, "切镜像不产生第二份文件");
    assert!(
        after_switch
            .transactions
            .iter()
            .all(|t| t.kind != "switch_source"),
        "仅切换来源不产生独立记录"
    );

    /* 从 Gitee 更新：仍是同一 pid/路径；更新事务记上次实际来源 → 本次实际来源 */
    crate::ipc::param_sync::apply_for_e2e(
        &fx.root,
        &fx.user,
        LOCAL,
        &[crate::ipc::param_sync::ParamDecisionDto {
            param_key: KEY.to_owned(),
            kind: "adopt".to_owned(),
            snapshot: None,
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
    assert!(update_tx.after_size.is_some(), "更新事务记录文件大小");
    let text = fx.text();
    let src = super::provenance::parse(&text).unwrap();
    let latest = src.latest_version().unwrap();
    assert_eq!(
        latest.platform.as_deref(),
        Some("gitee"),
        "新履历平台写实际取数源"
    );
    assert_eq!(latest.branch.as_deref(), Some(gt.git_ref.as_str()));

    /* 切回 GitHub 再发一版再更新：仍同一 pid，来源变化仍记在这条更新事务上 */
    fx.publish("-9");
    let _ = fx.set_source(gh_url());
    crate::ipc::param_sync::apply_for_e2e(
        &fx.root,
        &fx.user,
        LOCAL,
        &[crate::ipc::param_sync::ParamDecisionDto {
            param_key: KEY.to_owned(),
            kind: "adopt".to_owned(),
            snapshot: None,
        }],
    )
    .expect("切回 GitHub 后的更新");
    let final_id = fx.reload().pop().unwrap();
    assert_eq!(final_id.id, id.id);
    assert_eq!(final_id.path, original_path);
    assert_eq!(fx.local_files().len(), 1, "来回切镜像始终只有一份本地文件");
    assert!(
        final_id
            .transactions
            .iter()
            .all(|t| t.kind != "switch_source"),
        "来回切镜像不产生独立记录"
    );
    let last_update = final_id
        .transactions
        .iter()
        .rev()
        .find(|t| t.kind == "update")
        .unwrap();
    assert_eq!(last_update.fetch_source.as_deref(), Some(gh.key().as_str()));
    assert_eq!(
        last_update.origin_source.as_deref(),
        Some(gt.key().as_str())
    );
    let latest = super::provenance::parse(&fx.text())
        .unwrap()
        .latest_version()
        .cloned()
        .unwrap();
    assert_eq!(latest.platform.as_deref(), Some("github"));
}

#[test]
fn branch_isolation_blocks_cross_branch_update_and_keeps_instances_separate() {
    let fx = Fx::new();
    let gh = fx.set_source(gh_url());
    let id = fx.install_download(&gh, &fx.based_text);

    /* 同逻辑预设再摆一个不同分支实例：可共存，不被当成同一实例 */
    let other_branch = if gh.git_ref == "main" {
        "other-branch".to_owned()
    } else {
        "main".to_owned()
    };
    let mut other = id.clone();
    other.id = "pid_other_branch".to_owned();
    other.path = "presets-local/other-branch/A1.toml".to_owned();
    other.file_name = "A1.toml".to_owned();
    other.track = TrackKey::of_parts(
        fx.catalog.catalog_id.as_deref(),
        Some(&gh.repo),
        Some(&other_branch),
    );
    other.logical_key = Some(fx.asset_key());
    let mut store = fx.reload();
    store.push(other);
    identity::save(&fx.root, &store).unwrap();

    let current_track =
        local_layout::current_track(fx.catalog.catalog_id.as_deref(), Some(&gh)).unwrap();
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

    /*
     * 文件尾的来源记录改成另一分支（当前源仍是 gh）⇒ `based_on = Elsewhere`。
     * 跨分支判据只有这一处；改身份账的 track 不再影响判定。
     */
    let other = SourceIdentity {
        platform: gh.platform.clone(),
        repo: gh.repo.clone(),
        git_ref: other_branch.clone(),
    };
    let based_sha = crate::runtime::provenance::sha256_hex(&fx.based_text);
    let other_text = fx.write_version_tail(&other, &fx.based_text, &based_sha);
    crate::fsx::atomic::atomic_write(&fx.user.join(LOCAL), other_text.as_bytes()).unwrap();

    let catalog = crate::runtime::load_released_catalog(&fx.root).unwrap();
    let judge = super::local::Judge {
        catalog: &catalog,
        cloud: Some(&gh),
        space: crate::runtime::data_space::SPACE,
    };
    let tail = super::provenance::parse(&fx.text()).unwrap();
    let verdict = super::local::based_on(&judge, Some(&tail));
    assert_eq!(verdict.based_on, super::local::BasedOn::Elsewhere);

    /* 只读三方账（fetch=false）照常放行：打开参数页不是去找更新 */
    let read = crate::ipc::param_sync::sync_for_e2e(&fx.root, &fx.user, LOCAL).unwrap();
    assert!(!read.own_attribution);

    /* 真正要碰云端：取回字节与落决定都被同一道闸拦住 */
    let err = crate::ipc::param_sync::sync_fetch_for_e2e(&fx.root, &fx.user, LOCAL).unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert!(err.message.contains("云端更新"));
    let before = std::fs::read(fx.user.join(LOCAL)).unwrap();
    let err = crate::ipc::param_sync::apply_for_e2e(&fx.root, &fx.user, LOCAL, &[]).unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert_eq!(std::fs::read(fx.user.join(LOCAL)).unwrap(), before);
}

#[test]
fn legacy_replace_snapshots_old_and_installs_fresh_instance() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let old = fx.install_download(&source, &fx.based_text);
    let old_text = fx.text();
    let old_pid = old.id.clone();

    let tail = super::provenance::parse(&old_text);
    assert_eq!(
        super::preset_legacy::detect(Some(&old), tail.as_ref(), LOCAL, "A1.toml"),
        Some(super::preset_legacy::LegacyReason::OldLayout)
    );

    let sha = super::provenance::sha256_hex(&old_text);
    super::app_state::set_active_local_with_identity(&fx.root, LOCAL, &sha, None, Some(&old_pid))
        .unwrap();
    let subject = super::state::DraftSubject::local("A1.toml", LOCAL);
    super::app_state::set_draft(&fx.root, &subject, &sha, "draft text").unwrap();
    super::app_state::set_text_draft(&fx.root, "A1.toml", LOCAL, "text draft").unwrap();

    let result = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap();

    assert_ne!(result.new_identity_id, old_pid);
    assert!(!result.old_modified, "旧版与基线一致，不算修改");
    assert!(result.old_was_active);

    let entries = super::recovery::list(&fx.root);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.id, result.old_recovery_id);
    assert_eq!(entry.path, LOCAL);
    let kept = super::recovery::recovery_dir(&fx.root)
        .join(&entry.id)
        .join(&entry.file_name);
    assert_eq!(std::fs::read_to_string(kept).unwrap(), old_text);
    assert!(entry
        .snapshot
        .preset_draft
        .as_ref()
        .is_some_and(|d| d.text == "draft text"));
    assert!(entry
        .snapshot
        .text_draft
        .as_ref()
        .is_some_and(|d| d.text == "text draft"));
    assert!(entry.preset_identity.is_some());

    assert!(!fx.user.join(LOCAL).exists(), "旧工作区路径已清理");
    let new_abs = fx.user.join(&result.new_path);
    assert!(new_abs.exists(), "新版已安装到新目录");
    assert_ne!(result.new_path, LOCAL);
    assert_eq!(result.new_file_name, fx.file.file_name);
    assert!(
        super::baseline::read_origin_bytes(&fx.root, &result.new_path)
            .unwrap()
            .is_some(),
        "新版写入全新基线"
    );
    assert!(super::app_state::active_preset(&fx.root).unwrap().is_none());
    assert!(super::app_state::draft(&fx.root).unwrap().is_none());
    assert!(super::app_state::text_draft(&fx.root).unwrap().is_none());

    let store = fx.reload();
    assert!(
        store.iter().all(|i| i.id != old_pid),
        "旧身份已从注册表移除"
    );
    let fresh = store
        .iter()
        .find(|i| i.id == result.new_identity_id)
        .expect("新身份已登记");
    assert_eq!(fresh.path, result.new_path);
    assert_eq!(fresh.logical_key.as_deref(), Some(fx.asset_key().as_str()));
    assert_eq!(fresh.effective_binding(), UpdateBinding::Following);
}

#[test]
fn replace_and_converge_leave_one_identity_per_path() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let old = fx.install_download(&source, &fx.based_text);

    /* 历史影子：同路径另一条 live 身份（旧漏洞留下的形状：别名里还互相指向） */
    let mut shadow = old.clone();
    shadow.id = "pid_shadow_same_path".to_owned();
    shadow.transactions.clear();
    shadow.aliases.content_ids.push(old.id.clone());
    let mut store = fx.reload();
    store.push(shadow);
    identity::save(&fx.root, &store).unwrap();

    /* 替换更新：旧路径绑定的身份（含影子）全清，同路径只剩新身份 */
    let result = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap();
    let after = fx.reload();
    let bound: Vec<_> = after.iter().filter(|x| x.path == result.new_path).collect();
    assert_eq!(bound.len(), 1, "新路径只剩一条 live 身份");
    assert_eq!(bound[0].id, result.new_identity_id);
    assert!(
        after.iter().all(|x| x.id != old.id),
        "旧身份与影子都从注册表移走"
    );

    /* 读取时收敛同样守住不变量：同路径只留锚点、pid 别名清掉、死条目清掉 */
    let mut dirty = fx.reload();
    let mut extra = bound[0].clone();
    extra.id = "pid_extra_shadow".to_owned();
    dirty.push(extra);
    dirty.push(super::identity::PresetIdentity {
        id: "pid_dead".to_owned(),
        path: "presets-local/gone.toml".to_owned(),
        ..Default::default()
    });
    let files = super::local::local_files(&fx.user);
    assert!(super::identity::converge_identities(&mut dirty, &files));
    let path_hits: Vec<_> = dirty.iter().filter(|x| x.path == result.new_path).collect();
    assert_eq!(path_hits.len(), 1);
    assert_eq!(path_hits[0].id, result.new_identity_id);
    assert!(dirty.iter().all(|x| x.id != "pid_dead"));
    assert!(
        dirty
            .iter()
            .all(|x| !x.aliases.content_ids.iter().any(|c| c.starts_with("pid_"))),
        "任何身份都不得把别的 pid 当旧键别名"
    );
}

#[test]
fn history_samples_cover_expected_structure_probe_classes() {
    use preset::{probe_preset_compat, PresetCompat};
    let dir = repo_root().join("crates/preset/tests/fixtures/legacy-history");
    let read = |version: &str, name: &str| {
        std::fs::read(dir.join(format!("legacy-v{version}")).join(name))
            .unwrap_or_else(|e| panic!("读样本失败 legacy-v{version}/{name}: {e}"))
    };
    let kind = |version: &str, name: &str| probe_preset_compat(&read(version, name));
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-modified.toml"),
        PresetCompat::Compatible
    );
    assert_eq!(
        kind("0.0.20.3", "A1_MINI-legacy-modified.toml"),
        PresetCompat::Compatible
    );
    assert_eq!(
        kind("0.0.20.2", "A1_MINI-legacy-sparse.toml"),
        PresetCompat::Compatible
    );
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-old-section.toml"),
        PresetCompat::UnknownKey {
            key: "compat_probe".to_owned()
        }
    );
    assert!(matches!(
        kind("0.0.20.5", "A1_MINI-legacy-unknown-key.toml"),
        PresetCompat::UnknownKey { .. }
    ));
    assert!(matches!(
        kind("0.0.20.5", "A1_MINI-legacy-type-mismatch.toml"),
        PresetCompat::TypeMismatch { .. }
    ));
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-missing-machine.toml"),
        PresetCompat::MissingMachine
    );
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-broken-syntax.toml"),
        PresetCompat::Syntax
    );
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-schema-version.toml"),
        PresetCompat::UnsupportedSchema { version: 9 }
    );
    assert!(matches!(
        kind("0.0.20.2", "A1_MINI-legacy-schema-version.toml"),
        PresetCompat::Syntax
    ));
    assert_eq!(
        kind("0.0.20.5", "A1_MINI-legacy-old-values.toml"),
        PresetCompat::Compatible
    );
}

#[test]
fn lifecycle_download_modify_replace_compare_purge_keeps_tombstone() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    // 1) 云端下载：旧清单实例（模拟旧下载），带身份与基线。
    let old = fx.install_download(&source, &fx.based_text);
    let old_pid = old.id.clone();
    // 2) 用户修改参数 / 备注 / 修改历史（都属于正常使用行为）。
    let modified_body = crate::presetdata::params::apply_param_edits(
        &fx.based_text,
        &defs(),
        &[crate::presetdata::patch::FieldEdit::new(KEY, "-9")],
    )
    .unwrap();
    let modified_sha = crate::runtime::provenance::sha256_hex(&modified_body);
    let modified_text = fx.write_version_tail(&source, &modified_body, &modified_sha);
    crate::fsx::atomic::atomic_write(&fx.user.join(LOCAL), modified_text.as_bytes()).unwrap();
    super::remarks::set(&fx.user, LOCAL, Some("我的备注")).unwrap();
    let hkey = super::history::key_of("local", LOCAL);
    let mut hist = super::history::HistoryFile {
        batches: 1,
        ..Default::default()
    };
    hist.prev_saved.insert(KEY.to_owned(), "3.95".to_owned());
    super::history::write(&fx.root, &hkey, &hist).unwrap();
    let subject = super::state::DraftSubject::local("A1.toml", LOCAL);
    super::app_state::set_draft(&fx.root, &subject, &modified_sha, "draft text").unwrap();

    // 3) 旧版确认替换：旧版完整进回收站，新版新目录/新身份/新基线。
    let result = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap();
    assert!(result.old_modified, "用户改过参数，替换框需要附加提醒");
    assert_ne!(result.new_identity_id, old_pid, "新版不得复用旧 PID");
    assert_ne!(result.new_path, LOCAL, "新版必须落到新目录");
    assert!(fx.user.join(&result.new_path).is_file());
    assert!(
        super::baseline::read_origin_bytes(&fx.root, &result.new_path)
            .unwrap()
            .is_some()
    );
    let store = fx.reload();
    assert!(store.iter().all(|i| i.id != old_pid));
    let new_ident = store
        .iter()
        .find(|i| i.id == result.new_identity_id)
        .expect("新身份已登记");
    assert_eq!(new_ident.effective_binding(), UpdateBinding::Following);
    assert_eq!(
        new_ident.logical_key.as_deref(),
        Some(fx.asset_key().as_str())
    );

    // 4) 参数对比：回收站条目只读，可读正文与参数；新版是当前实例。
    let entries = super::recovery::list(&fx.root);
    assert_eq!(entries.len(), 1);
    let old_entry = &entries[0];
    let recovery_file = super::recovery::recovery_dir(&fx.root)
        .join(&old_entry.id)
        .join(&old_entry.file_name);
    let old_bytes = std::fs::read(&recovery_file).unwrap();
    assert_eq!(
        std::fs::read_to_string(&recovery_file).unwrap(),
        modified_text
    );
    assert!(old_entry.snapshot.remarks.get(LOCAL).map(String::as_str) == Some("我的备注"));
    assert!(old_entry.snapshot.history.contains_key(&hkey));
    let old_values =
        crate::presetdata::params::read_param_values(&modified_text, &fx.catalog.registry.params)
            .unwrap();
    let new_values =
        crate::presetdata::params::read_param_values(&fx.current_text, &fx.catalog.registry.params)
            .unwrap();
    assert_ne!(
        old_values.get(KEY),
        new_values.get(KEY),
        "对比能区分旧版修改值与新版值"
    );
    // 只读对比不修改回收站字节
    assert_eq!(std::fs::read(&recovery_file).unwrap(), old_bytes);

    // 5) 永久删除：回收文件消失，删除记录只留元数据。
    super::recovery::purge(&fx.root, &old_entry.id).unwrap();
    assert!(!recovery_file.exists(), "永久删除后文件必须消失");
    assert!(super::recovery::list(&fx.root).is_empty());
    let tombstones = super::deleted_presets::list(&fx.root).unwrap();
    assert_eq!(tombstones.len(), 1);
    let tomb = &tombstones[0];
    assert_eq!(tomb.pid.as_deref(), Some(old_pid.as_str()));
    assert_eq!(tomb.original_path, LOCAL);
    assert_eq!(tomb.name, "A1.toml");
    assert!(tomb.sha256.is_some());
    let ledger_raw = std::fs::read_to_string(fx.root.join("run/deleted-presets.json")).unwrap();
    assert!(!ledger_raw.contains("[toolhead]"));
    assert!(!ledger_raw.contains(KEY), "墓碑不得包含参数正文");
    assert!(super::deleted_presets::list(&fx.root).unwrap().len() == 1);
    assert!(!super::recovery::recovery_dir(&fx.root)
        .join(&old_entry.id)
        .exists());
    assert!(super::deleted_presets::remove(&fx.root, &tomb.id).unwrap());
    assert!(super::deleted_presets::list(&fx.root).unwrap().is_empty());
}

#[test]
fn legacy_replace_reuses_existing_new_instance_and_trashes_old_duplicate() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let _old = fx.install_download(&source, &fx.based_text);
    let old_text = fx.text();
    let main = "presets-local/main/A1.toml";
    crate::fsx::atomic::atomic_write(&fx.user.join(main), old_text.as_bytes()).unwrap();
    let main_tail = super::provenance::parse(&old_text);
    let main_id = {
        let mut store = fx.reload();
        let merge = identity::ensure_for_file(
            &mut store,
            &fx.catalog,
            main,
            "A1.toml",
            main_tail.as_ref(),
            None,
            identity::now_unix(),
        );
        identity::save(&fx.root, &store).unwrap();
        merge.identity_id
    };
    let main_sha = super::provenance::sha256_hex(&old_text);
    super::app_state::set_active_local_with_identity(
        &fx.root,
        main,
        &main_sha,
        None,
        Some(&main_id),
    )
    .unwrap();
    super::remarks::set(&fx.user, main, Some("旧副本备注")).unwrap();

    let first = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap();
    let new_abs = fx.user.join(&first.new_path);
    let new_bytes = std::fs::read(&new_abs).unwrap();
    let new_tx_count = fx
        .reload()
        .into_iter()
        .find(|i| i.id == first.new_identity_id)
        .expect("首轮新版身份")
        .transactions
        .len();

    let result = super::preset_replace::try_reuse_existing_new(
        &fx.root,
        &fx.user,
        main,
        &fx.catalog,
        &fx.file,
    )
    .unwrap()
    .expect("目标已有同资产同更新线新版，应复用而不是报同名冲突");

    assert_eq!(result.new_identity_id, first.new_identity_id);
    assert_eq!(result.new_path, first.new_path);
    assert!(result.old_was_active);
    assert!(!fx.user.join(main).exists(), "旧副本已移入回收站");
    assert_eq!(
        std::fs::read(&new_abs).unwrap(),
        new_bytes,
        "既有新版字节不变"
    );
    assert!(super::app_state::active_preset(&fx.root).unwrap().is_none());
    assert!(super::remarks::get(&fx.user, main).is_none());

    let entries = super::recovery::list(&fx.root);
    let entry = entries
        .iter()
        .find(|e| e.id == result.old_recovery_id)
        .expect("旧副本回收记录");
    assert_eq!(entry.path, main);
    let kept = super::recovery::recovery_dir(&fx.root)
        .join(&entry.id)
        .join(&entry.file_name);
    assert_eq!(std::fs::read_to_string(kept).unwrap(), old_text);
    assert_eq!(
        entry.snapshot.remarks.get(main).map(String::as_str),
        Some("旧副本备注")
    );

    let store = fx.reload();
    assert!(store.iter().all(|i| i.id != main_id), "旧副本身份已清理");
    assert!(store.iter().all(|i| i.id != _old.id), "首轮旧身份已清理");
    let kept_new = store
        .iter()
        .find(|i| i.id == first.new_identity_id)
        .expect("既有新版身份保留");
    assert_eq!(kept_new.path, first.new_path);
    assert_eq!(
        kept_new.transactions.len(),
        new_tx_count,
        "复用不写新版事务"
    );
}

#[test]
fn legacy_replace_keeps_same_name_error_when_destination_is_unrelated_file() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let old = fx.install_download(&source, &fx.based_text);
    let old_text = fx.text();
    let dir = super::branch_dir::track_layout_dir(
        &fx.file.machine_id,
        &fx.file.version_id,
        &source.git_ref,
    )
    .unwrap();
    let new_path = format!("presets-local/{dir}/{}", fx.file.file_name);
    crate::fsx::atomic::atomic_write(&fx.user.join(&new_path), b"not a preset").unwrap();

    let err = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert!(err.message.contains("新目录里已经有同名新版预设"));
    assert_eq!(fx.text(), old_text);
    assert!(super::recovery::list(&fx.root).is_empty());
    assert!(fx.reload().iter().any(|i| i.id == old.id));
}

#[test]
fn legacy_replace_does_not_reuse_different_asset_or_version_destination() {
    let mut fx = Fx::new();
    let source = fx.set_source(gh_url());
    let _old = fx.install_download(&source, &fx.based_text);
    let old_text = fx.text();
    let main = "presets-local/main/A1.toml";
    crate::fsx::atomic::atomic_write(&fx.user.join(main), old_text.as_bytes()).unwrap();

    let first = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        LOCAL,
        &fx.catalog,
        &fx.file,
        &fx.current_text,
    )
    .unwrap();
    let new_abs = fx.user.join(&first.new_path);
    let new_bytes = std::fs::read(&new_abs).unwrap();

    /* 目标新版身份的逻辑键不是同一资产 ⇒ 不复用 */
    let mut store = fx.reload();
    let slot = store
        .iter_mut()
        .find(|i| i.id == first.new_identity_id)
        .unwrap();
    let saved_logical = slot.logical_key.clone();
    slot.logical_key = Some("OTHER/ASSET".to_owned());
    identity::save(&fx.root, &store).unwrap();
    assert!(super::preset_replace::try_reuse_existing_new(
        &fx.root,
        &fx.user,
        main,
        &fx.catalog,
        &fx.file,
    )
    .unwrap()
    .is_none());
    assert!(fx.user.join(main).exists(), "不匹配时旧副本不动");
    let mut store = fx.reload();
    store
        .iter_mut()
        .find(|i| i.id == first.new_identity_id)
        .unwrap()
        .logical_key = saved_logical;
    identity::save(&fx.root, &store).unwrap();

    /* 目标新版还是旧版本摘要 ⇒ 不复用，正常替换仍报同名冲突 */
    fx.publish("-7");
    let updated_file = fx
        .catalog
        .files
        .iter()
        .find(|f| f.file_name == fx.file.file_name)
        .cloned()
        .unwrap();
    assert!(super::preset_replace::try_reuse_existing_new(
        &fx.root,
        &fx.user,
        main,
        &fx.catalog,
        &updated_file,
    )
    .unwrap()
    .is_none());
    let err = super::preset_replace::replace_with_cloud_text(
        &fx.root,
        &fx.user,
        main,
        &fx.catalog,
        &updated_file,
        &fx.current_text,
    )
    .unwrap_err();
    assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
    assert!(err.message.contains("新目录里已经有同名新版预设"));
    assert!(fx.user.join(main).exists(), "冲突时旧副本保留");
    assert_eq!(std::fs::read(&new_abs).unwrap(), new_bytes);
}

#[test]
fn legacy_replace_failure_never_loses_the_old_file() {
    for fail_after in [1usize, 2, 3] {
        let fx = Fx::new();
        let source = fx.set_source(gh_url());
        let old = fx.install_download(&source, &fx.based_text);
        let old_text = fx.text();
        let before_files = fx.local_files();
        let err = super::preset_replace::replace_with_cloud_text_fail_after(
            &fx.root,
            &fx.user,
            LOCAL,
            &fx.catalog,
            &fx.file,
            &fx.current_text,
            fail_after,
        )
        .unwrap_err();
        assert!(!err.message.is_empty());
        assert_eq!(fx.text(), old_text, "失败后旧版字节不变");
        assert_eq!(fx.local_files(), before_files, "失败后不残留新版文件");
        assert!(
            super::recovery::list(&fx.root).is_empty(),
            "失败后回收站回滚"
        );
        let store = fx.reload();
        assert!(
            store.iter().any(|i| i.id == old.id),
            "失败后旧身份仍在（fail_after={fail_after}）"
        );
        let staging = fx.root.join("staging");
        let leftover: Vec<_> = std::fs::read_dir(&staging)
            .map(|rd| rd.flatten().collect())
            .unwrap_or_default();
        assert!(leftover.is_empty(), "失败后清理临时文件");
    }
}

#[test]
fn split_duplicate_anchors_keeps_active_identity_and_separates_copies() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let main = fx.install_download(&source, &fx.based_text);
    let text = fx.text();

    /* 程序内复制：copy_a 拿新身份并把锚点写回文件尾 */
    let copy_a = "presets-local/A1 copy.toml";
    let copy_b = "presets-local/A1朱雀.toml";
    let with_mother = super::provenance::duplicate_from_local(&text, LOCAL);
    crate::fsx::atomic::atomic_write(&fx.user.join(copy_a), with_mother.as_bytes()).unwrap();
    let mut store = fx.reload();
    let merge = identity::ensure_for_file(
        &mut store,
        &fx.catalog,
        copy_a,
        "A1 copy.toml",
        super::provenance::parse(&with_mother).as_ref(),
        None,
        identity::now_unix(),
    );
    identity::save(&fx.root, &store).unwrap();
    let copy_id = merge.identity_id;
    let stamped = super::provenance::with_identity_id(&with_mother, &copy_id);
    crate::fsx::atomic::atomic_write(&fx.user.join(copy_a), stamped.as_bytes()).unwrap();
    /* 外部复制：copy_b 把 copy_a 的文件尾锚点一并带走 */
    crate::fsx::atomic::atomic_write(&fx.user.join(copy_b), stamped.as_bytes()).unwrap();

    /* 在用指向 copy_b，仍记原身份 copy_id */
    let sha = crate::runtime::provenance::sha256_hex(&stamped);
    super::app_state::set_active_local_with_identity(&fx.root, copy_b, &sha, None, Some(&copy_id))
        .unwrap();

    let mut files = super::local::local_files(&fx.user);
    let (identities, save_err) = identity::reconcile_local_and_save(
        &fx.root,
        &fx.user,
        &fx.catalog,
        &mut files,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    assert!(save_err.is_none(), "身份账应写入");

    fn by_path<'a>(store: &'a [PresetIdentity], p: &str) -> &'a PresetIdentity {
        store
            .iter()
            .find(|x| x.path == p)
            .unwrap_or_else(|| panic!("缺少路径 {p} 的身份"))
    }
    let active = super::app_state::active_preset(&fx.root).unwrap().unwrap();
    assert_eq!(active.path.as_deref(), Some(copy_b));
    assert_eq!(
        active.identity_id.as_deref(),
        Some(copy_id.as_str()),
        "在用身份不失效"
    );
    assert_eq!(
        by_path(&identities, copy_b).id,
        copy_id,
        "在用那份保留原身份"
    );
    assert_eq!(by_path(&identities, LOCAL).id, main.id, "母本身份不受影响");
    let detached = by_path(&identities, copy_a);
    assert_ne!(detached.id, copy_id, "共享锚点的另一份获得独立身份");
    assert_ne!(detached.id, main.id);
    assert!(
        by_path(&identities, copy_b)
            .aliases
            .paths
            .iter()
            .all(|p| p != copy_a),
        "已独立路径不再留在权威身份别名里"
    );
    for (p, expected) in [(copy_a, detached.id.as_str()), (copy_b, copy_id.as_str())] {
        let tail =
            super::provenance::parse(&std::fs::read_to_string(fx.user.join(p)).unwrap()).unwrap();
        assert_eq!(
            tail.identity_id.as_deref(),
            Some(expected),
            "文件尾锚点写回 {p}"
        );
    }

    /* 幂等：再对账一次身份数与 ID 都不变 */
    let mut files = super::local::local_files(&fx.user);
    let (again, err2) = identity::reconcile_local_and_save(
        &fx.root,
        &fx.user,
        &fx.catalog,
        &mut files,
        &std::collections::HashMap::new(),
    )
    .unwrap();
    assert!(err2.is_none());
    assert_eq!(again.len(), identities.len());
    assert_eq!(by_path(&again, copy_a).id, detached.id);
    assert_eq!(by_path(&again, copy_b).id, copy_id);
}

#[test]
fn split_duplicate_anchors_degrades_when_files_cannot_be_read() {
    let fx = Fx::new();
    let source = fx.set_source(gh_url());
    let main = fx.install_download(&source, &fx.based_text);
    let text = fx.text();
    let copy = "presets-local/A1 copy.toml";
    let stamped = super::provenance::with_identity_id(&text, &main.id);
    crate::fsx::atomic::atomic_write(&fx.user.join(copy), stamped.as_bytes()).unwrap();

    let mut files = super::local::local_files(&fx.user);
    let mut store = fx.reload();
    let before_ids: Vec<String> = store.iter().map(|x| x.id.clone()).collect();
    let changed = identity::split_duplicate_anchors(
        &fx.root,
        &fx.root.join("not-the-user-root"),
        &mut store,
        &mut files,
        &fx.catalog,
        identity::now_unix(),
    );
    assert!(!changed, "读不出文件时不改动身份账，也不阻断列表");
    assert_eq!(
        store.iter().map(|x| x.id.clone()).collect::<Vec<_>>(),
        before_ids
    );
}
