//! 新数据世界的读口：客户端的运行时 catalog 与下载管道的命令面。
//!
//! 读走 [`runtime::load_released_catalog`]：只读**释放进数据根的那一份**
//! （`<appDataDir>/catalog.json`）——铁律 4：运行时只认自己的运行时数据。
//!
//! 三条读命令**首屏零网络**（铁律 2）；联网的只有十问 #7 那两件事：
//! **下载**（拿文件）与**检查更新**（拿清单），两条都要用户点了才做，且都走
//! [`runtime::net`]，共用同一个 Source trait —— 管道不知道网络存在。
//!
//! # 远端在哪
//!
//! **地址不在这一层写死，也不写在 catalog 里**：`presets/` 是内容源，换 Gitee、
//! 换成自己的 CDN 是部署的事，不该为此重发一次说明书。地址来自
//! [`runtime::source`]（AppState 的 presetSource 格，或构建期注入的默认值），
//! 不知道就**诚实报没配**——不猜一个 URL、不假装下载成功。

use postprocess::diag::messages;

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::AppHandle;

use crate::error::AppError;
use crate::fsx::paths::internal_root;
use crate::runtime;
use crate::runtime::delivery::Source;

use super::{traced, traced_op};

/*
 * 下载命令的进程级在途账（M7-A）：键是**实际物理落点**
 * （`physical_lock_key`：canonicalize + 分隔符统一 + 仅 Windows 折叠大小写）。
 * 同一物理落点同时只跑一笔事务，不论从哪个入口进来；不同落点可并发。
 * 多目标事务一次性占全部锁（排序防死锁，RAII 全有全无）。
 */
static DOWNLOADS_IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn downloads_in_flight() -> &'static Mutex<HashSet<String>> {
    DOWNLOADS_IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

/** 按目录文件的种类生成交付事务项：存储策略只由 catalog.kind 决定。 */
fn tx_item_for_file(
    file: &runtime::catalog::CatalogFile,
    bytes: Vec<u8>,
) -> runtime::download_tx::TxItem {
    match runtime::catalog::storage_policy(&file.kind) {
        runtime::catalog::StoragePolicy::Content => runtime::download_tx::TxItem::content(
            file.path.clone(),
            None,
            bytes.clone(),
            bytes,
            None,
            false,
        ),
        runtime::catalog::StoragePolicy::Delivery => {
            runtime::download_tx::TxItem::delivery(file.path.clone(), bytes)
        }
    }
}

/// 目录换代后顺带把 OTA 档表那一份取回来（`calibration_table` kind）。
///
/// 钩子进程不联网（切片器一调就跑完就退），所以 OTA 档表只能在界面进程目录换代时
/// 预先拉进内容库并记进索引；之后钩子启动走 [`crate::runtime::calib_table::resolve`]
/// 从历史匹配池按实测外形挑档。取回成功后把这一份登记进历史索引（最近 3 份），
/// 被顶替的旧份字节留在内容库受历史索引引用保护，旧 3MF 仍能匹配到。
/// 失败只记警告、不阻断换代 —— 那时回落历史 / 出厂份。
fn fetch_calibration_table_ota(root: &Path, catalog: &runtime::Catalog) {
    let Some(file) = catalog
        .files
        .iter()
        .find(|f| f.kind == runtime::catalog::kind::CALIBRATION_TABLE)
    else {
        return;
    };
    let resolver = match runtime::source::resolve_source(root) {
        Ok(r) => r.resolver,
        Err(e) => {
            tracing::warn!(error = %e, "云端校准档表取回失败：解析不到数据源，用本地历史/内置档表");
            return;
        }
    };
    let bytes = match runtime::net::RemoteSource::no_progress(resolver).fetch(file) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "云端校准档表取回失败：拉取字节失败，用本地历史/内置档表");
            return;
        }
    };
    if let Err(e) = runtime::delivery::validate_bytes(root, file, &bytes)
        .and_then(|_| runtime::format_check::validate_downloaded(file, &bytes))
    {
        tracing::warn!(error = %e, "云端校准档表取回失败：校验没过，用本地历史/内置档表");
        return;
    }
    let sha = runtime::download_tx::hex_sha256(&bytes);
    if let Err(e) = runtime::download_tx::execute_transaction(
        root,
        root,
        "single",
        vec![tx_item_for_file(file, bytes)],
    ) {
        tracing::warn!(error = %e, "云端校准档表取回失败：落盘失败，用本地历史/内置档表");
        return;
    }
    /* 落盘成功 ⇒ 登记历史索引（去重、保留最近 3 份）；坏索引不影响本次生效 */
    if let Err(e) = runtime::calib_table::record_history(
        root,
        runtime::calib_table::HistoryEntry {
            sha256: sha.clone(),
            date_label: runtime::calib_table::now_date_label(),
            schema_version: None,
        },
    ) {
        tracing::warn!(error = %e, sha256 = %sha, "云端校准档表已落盘，但本地历史登记失败");
    } else {
        tracing::info!(sha256 = %sha, "云端校准档表已取回并记入本地历史");
    }
}

/// 在途占位。同一键已有任务在跑 ⇒ `None`，调用方据此拒绝这一下。
/// guard 生命周期结束即注销（成功 / 失败 / panic 都释放）。
pub(super) struct DownloadGuard {
    key: String,
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = downloads_in_flight().lock() {
            set.remove(&self.key);
        }
    }
}

/// 下载前的统一兼容闸：三个下载入口共用。索引就绪即严格模式，只放行
/// 解析器选出的兼容版本；索引未就绪时回退（老目录照常工作）。
/// 返回该文件的 AssetRelease（含实际版本/Tag），供来源记录追溯。
/// 报错里点名是哪一类：`MKP 预设` / `切片器配置`，词从文案表来，内核不拼中文。
/// 只放类型词不放文件名 —— 通知卡一行装不下整条长文件名；是哪一份由行 / 通知上下文说。
fn file_kind_label(file: &runtime::catalog::CatalogFile) -> String {
    match file.kind.as_str() {
        runtime::catalog::kind::PRESET => messages::text("ui.ipc.catalog.kind.mkp", &[]),
        runtime::catalog::kind::BBS_CONFIG => messages::text("ui.ipc.catalog.kind.slicer", &[]),
        _ => file.kind.clone(),
    }
}

pub(crate) fn gate_catalog_file(
    catalog: &runtime::Catalog,
    file: &runtime::catalog::CatalogFile,
) -> Result<Option<runtime::catalog::AssetRelease>, AppError> {
    /* 报错要说清是哪一类没下成（MKP 预设还是切片器配置），不能只说「这份预设」 */
    let label = file_kind_label(file);
    let name = label.as_str();
    /* catalog 级兼容闸先于任何取字节：这一代目录本构建读不了就不下载。 */
    if runtime::asset_resolver::gate_catalog(catalog).is_err() {
        return Err(AppError::not_supported(messages::text(
            "ui.ipc.catalog.incompatible",
            &[("name", name)],
        ))
        .with_message_code("E_CATALOG_INCOMPATIBLE_001"));
    }
    /*
     * 发布索引只管**版本资产**（MKP 预设 / 切片器预设）。存储策略与版本类型
     * 都由 catalog.kind 的唯一映射决定：固定资产没有 assetReleases 条目，
     * 不能因为没有发布索引就被判成「本客户端不支持」。固定件只过目录兼容闸，
     * 字节真值由 catalog.files 的 sha256/size 在下载链里单独校验。
     */
    let Some(asset_kind) = runtime::catalog::release_kind(&file.kind) else {
        return Ok(None);
    };
    if asset_kind == runtime::catalog::AssetKind::Slicer {
        /* 切片器每份配置按独立文件键查发布；旧日期历史用 SHA 落到对应文件。
         * 不再走按 machine_id 的合并解析，避免同机型 0.2/0.4 两份配置互相顶替。 */
        if !catalog
            .asset_releases
            .iter()
            .any(|r| r.asset_kind == runtime::catalog::AssetKind::Slicer)
        {
            return Ok(None);
        }
        let Some(release) = runtime::asset_resolver::release_of_file(catalog, file) else {
            return Err(AppError::not_supported(messages::text(
                "ui.ipc.catalog.releaseUnavailable",
                &[("name", name)],
            ))
            .with_message_code("E_CATALOG_RELEASE_UNAVAILABLE_001"));
        };
        let expected = release
            .source_path
            .as_ref()
            .map(|_| release.sha256.clone())
            .unwrap_or_else(|| file.sha256.clone().unwrap_or_default());
        if release.sha256 != expected {
            return Err(AppError::not_supported(messages::text(
                "ui.ipc.catalog.releaseMismatch",
                &[("name", name)],
            ))
            .with_message_code("E_CATALOG_RELEASE_MISMATCH_001"));
        }
        return Ok(Some(release));
    }
    let asset_key = file.asset_key();
    match runtime::asset_resolver::gate_download_resolution(catalog, asset_kind, &asset_key) {
        Ok(resolution) => {
            let release = resolution.chosen.clone().expect("gate checked chosen");
            /* 解析器选出的兼容版本必须与请求的文件一致；不一致说明页面拿到了旧目标，
            拒绝并让前端重拉解析结果（不静默下另一个文件）。 */
            /* 当前 catalog.files 指最新版本；回落到旧候选时，字节身份按候选自己的记录。 */
            let expected = release
                .source_path
                .as_ref()
                .map(|_| release.sha256.clone())
                .unwrap_or_else(|| file.sha256.clone().unwrap_or_default());
            if release.sha256 != expected {
                return Err(AppError::not_supported(messages::text(
                    "ui.ipc.catalog.releaseMismatch",
                    &[("name", name)],
                ))
                .with_message_code("E_CATALOG_RELEASE_MISMATCH_001"));
            }
            if release.source_path.is_some() {
                tracing::info!(
                    asset_key = %asset_key,
                    matched_release = %release.version,
                    fallback_from = %resolution.fallback_from_version.as_deref().unwrap_or("none"),
                    "下载使用最后兼容发布"
                );
            }
            Ok(Some(release))
        }
        Err(runtime::asset_resolver::GateError::IndexNotReady) => Ok(None),
        Err(runtime::asset_resolver::GateError::NotSupported { compat, .. }) => {
            use runtime::asset_resolver::CompatResult;
            let cloud_data_problem = matches!(
                compat,
                CompatResult::InvalidDeclaration
                    | CompatResult::InvalidContent
                    | CompatResult::NoCandidate
            );
            let (key, code) = if cloud_data_problem {
                (
                    "ui.ipc.catalog.releaseUnavailable",
                    "E_CATALOG_RELEASE_UNAVAILABLE_001",
                )
            } else {
                ("ui.ipc.catalog.incompatible", "E_CATALOG_INCOMPATIBLE_001")
            };
            Err(
                AppError::not_supported(messages::text(key, &[("name", name)]))
                    .with_message_code(code),
            )
        }
    }
}

/// 一次下载对应的流水条目（纯构造，不写盘）。
///
/// 客户端身份取**下载这一刻**的进程身份；兼容快照取这次命中的发布条目。
/// 记下来之后，客户端升级、换源、重新下载都不改写它。
#[allow(clippy::too_many_arguments)]
fn download_record_for(
    catalog: &runtime::catalog::Catalog,
    file: &runtime::catalog::CatalogFile,
    release: Option<&runtime::catalog::AssetRelease>,
    rel: &str,
    identity: Option<&runtime::source_identity::SourceIdentity>,
    published_at: Option<&str>,
    content_sha: &str,
    via: &str,
) -> runtime::download_records::DownloadRecord {
    use runtime::download_records::{DownloadRecord, RecordKind};
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let preset_id = file.asset_key();
    DownloadRecord {
        id: runtime::download_records::new_id(RecordKind::Transaction, rel, content_sha),
        kind: RecordKind::Transaction,
        at,
        path: rel.to_owned(),
        cloud_file: Some(file.file_name.clone()),
        preset_id: Some(preset_id),
        preset_version: release.map(|r| r.version.clone()),
        release_tag: release.map(|r| r.tag.clone()),
        catalog_id: catalog.catalog_id.clone(),
        revision: Some(catalog.revision.clone()),
        published_at: published_at.map(str::to_owned),
        source_channel: catalog.source_channel.clone(),
        source_ref: identity.map(|i| i.key()),
        content_sha256: content_sha.to_owned(),
        client_version: Some(crate::runtime::structure::APP_VERSION.to_owned()),
        client_build_kind: Some(
            crate::runtime::client_identity::current()
                .as_str()
                .to_owned(),
        ),
        build_fingerprint: Some(crate::build_fingerprint()),
        /*
         * 兼容声明快照归稳定身份的当前版本属性（`runtime::identity`），
         * 新下载流水不再写这一格；旧流水里的字段只作反序列化兼容。
         */
        compatibility: None,
        via: via.to_owned(),
        derived_from: None,
    }
}

/// 文件尾的下载事务块：与流水同 id、同时间、同身份。
fn download_stamp_of(
    record: &runtime::download_records::DownloadRecord,
) -> preset::model::DownloadStamp {
    preset::model::DownloadStamp {
        record_id: Some(record.id.clone()),
        client_version: record.client_version.clone(),
        client_build: record.client_build_kind.clone(),
        at: Some(record.at),
    }
}

/// 历史预设版本强制下载：按调用方点名的发布取字节。
///
/// 传了 `release_version` 且命中就**直接返回这一版**，不跑兼容闸（也不看
/// `targetClientVersions`）—— 历史弹窗要能强制下载不兼容版本做实测。
/// 没点名 / 找不到才退回当前目录的常规解析。
fn release_for_history(
    catalog: &runtime::catalog::Catalog,
    current_file: &runtime::catalog::CatalogFile,
    asset_key: &str,
    release_version: Option<&str>,
) -> Result<Option<runtime::catalog::AssetRelease>, AppError> {
    if let Some(v) = release_version {
        let kind = runtime::catalog::release_kind(&current_file.kind);
        if let Some(hit) = catalog.asset_releases.iter().find(|r| {
            if r.version != v {
                return false;
            }
            if kind == Some(runtime::catalog::AssetKind::Slicer) {
                /* 切片器日期修订号全局唯一；旧历史键是 machine_id、新键是 fileName。 */
                r.asset_kind == runtime::catalog::AssetKind::Slicer
            } else {
                r.asset_key == asset_key
            }
        }) {
            return Ok(Some(hit.clone()));
        }
    }
    /* 目录兼容闸 / 发布索引校验失败必须如实报错：以前 `.ok().flatten()` 把错误吞成
     * `None`，下游就会写出一份缺 assetKey / releaseTag 的残缺来源记录。 */
    gate_catalog_file(catalog, current_file)
}

/// **目录就绪**：当前 released catalog 必须是当前源这一支、且有发布线 / 发布时刻 / 发布索引。
///
/// - 盘上目录已签好且就是当前源释放的 ⇒ 直接复用（不联网）；
/// - 换了分支 / 换了源 / 盘上还是随包空身份目录 ⇒ 先从当前源取一次目录并原子释放。
fn ensure_catalog_ready(root: &Path, app: &AppHandle) -> Result<runtime::Catalog, AppError> {
    let catalog = runtime::load_released_catalog(root)?;
    let signed = runtime::release::catalog_is_signed(&catalog);
    let current_key = runtime::source::current_identity(root)?.map(|i| i.key());
    let marker = runtime::release::released_catalog_source(root);
    /* 来源记录缺失 / 不一致都不能证明盘上目录就是当前源这一支的 ⇒ 先刷新一次。 */
    let same_source = matches!((&marker, &current_key), (Some(m), Some(k)) if m == k);
    if signed && same_source {
        return Ok(catalog);
    }
    runtime::online::require(root)?;
    let resolved = runtime::source::resolve_source(root)?;
    let catalog_url = resolved.catalog_url()?;
    let key = current_key
        .or_else(|| runtime::source_identity::parse_identity(&catalog_url).map(|id| id.key()));
    let Some(key) = key else {
        return Err(AppError::not_implemented(messages::text(
            "ui.runtime.source.452",
            &[],
        )));
    };
    let bytes = runtime::net::get_catalog(&catalog_url)?;
    runtime::release::release_catalog_bytes(root, &bytes, &key)?;
    let catalog = runtime::load_released_catalog(root)?;
    fetch_calibration_table_ota(root, &catalog);
    crate::ipc::notify_preset_catalog(app);
    Ok(catalog)
}

/// 事务方式的云端取回提交：构造 TxItem 并走统一事务引擎（单资产）。
#[allow(clippy::too_many_arguments)]
fn commit_fetch_via_tx(
    internal_root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    file: &runtime::catalog::CatalogFile,
    rel: &str,
    old_sha: Option<String>,
    cloud_text: &str,
    identity: Option<&runtime::source_identity::SourceIdentity>,
    line: Option<&runtime::local::CatalogLine>,
    release: Option<&runtime::catalog::AssetRelease>,
    stamp: &runtime::source_ledger::CatalogStamp<'_>,
    source_sha: Option<&str>,
    record: &runtime::download_records::DownloadRecord,
) -> Result<runtime::download_tx::TxOutcome, AppError> {
    let mut user_bytes = runtime::local::render_cloud_as_new(
        cloud_text,
        identity,
        line,
        release,
        file,
        Some(download_stamp_of(record)),
    );
    /*
     * 稳定身份：新下载生成新 ID；把 ID 写进文件尾锚点，身份属性（固定来源、当前版本、
     * 精确兼容声明）随同一笔下载事务一起提交 / 回滚。
     */
    let tail = runtime::provenance::parse(&user_bytes);
    let mut store = runtime::identity::load(internal_root)?;
    let before_version = runtime::identity::resolve_path(&store, rel, tail.as_ref(), None)
        .and_then(|x| x.current_version.clone());
    let merge = runtime::identity::ensure_for_file(
        &mut store,
        catalog,
        rel,
        &file.file_name,
        tail.as_ref(),
        None,
        runtime::identity::now_unix(),
    );
    user_bytes = runtime::provenance::with_identity_id(&user_bytes, &merge.identity_id);
    let mut new_identity = store
        .into_iter()
        .find(|x| x.id == merge.identity_id)
        .ok_or_else(|| AppError::internal("身份合并后找不到写入的身份".to_owned()))?;
    /* 每次成功下载落一条 download 事务：与文件/索引/来源账同一笔事务提交/回滚；
     * 旧 download-records.json 停写，仅作历史迁移来源。 */
    let after_sha = runtime::download_tx::hex_sha256(user_bytes.as_bytes());
    let cur = new_identity.current_version.as_ref();
    let tx = runtime::identity::PresetTransaction {
        id: record.id.clone(),
        kind: "download".to_owned(),
        at: record.at,
        client_version: record.client_version.clone(),
        client_build_kind: record.client_build_kind.clone(),
        build_fingerprint: record.build_fingerprint.clone(),
        path: Some(rel.to_owned()),
        cloud_file: record.cloud_file.clone(),
        source_ref: record
            .source_ref
            .clone()
            .or_else(|| identity.map(|i| i.key())),
        catalog_id: record.catalog_id.clone(),
        revision: record.revision.clone(),
        published_at: record.published_at.clone(),
        before_sha256: old_sha.clone(),
        after_sha256: Some(after_sha.clone()),
        after_size: Some(user_bytes.len() as u64),
        source_sha256: Some(record.content_sha256.clone()),
        before_release_version: before_version
            .as_ref()
            .and_then(|v| v.release_version.clone()),
        after_release_version: cur
            .and_then(|v| v.release_version.clone())
            .or_else(|| release.map(|r| r.version.clone())),
        before_release_tag: before_version.as_ref().and_then(|v| v.release_tag.clone()),
        after_release_tag: cur
            .and_then(|v| v.release_tag.clone())
            .or_else(|| release.map(|r| r.tag.clone())),
        compatibility_source: cur.and_then(|v| v.compat_source.clone()),
        compatibility_contract_hash: cur
            .and_then(|v| v.compatibility.as_ref())
            .map(|c| c.contract_hash.clone()),
        legacy_record_id: None,
        legacy_kind: None,
        partial: false,
        logical_key: new_identity.logical_key.clone(),
        track: new_identity.track.clone(),
        origin_source: record
            .source_ref
            .clone()
            .or_else(|| identity.map(|i| i.key())),
        fetch_source: identity.map(|i| i.key()),
        update_detail: None,
    };
    new_identity.append_transaction(tx);
    let ledger = runtime::source_ledger::make_download_entry(
        rel,
        identity,
        &file.file_name,
        stamp,
        source_sha,
    );
    runtime::download_tx::execute_transaction(
        internal_root,
        user_root,
        "single",
        vec![runtime::download_tx::TxItem::content(
            rel.to_owned(),
            old_sha,
            cloud_text.as_bytes().to_vec(),
            user_bytes.into_bytes(),
            Some(ledger),
            true,
        )
        .with_identity(new_identity)],
    )
}

/// 幂等支：只刷新来源账，不写用户文件（wroteTarget=false，恢复绝不删既有文件）。
#[allow(clippy::too_many_arguments)]
fn commit_ledger_only_via_tx(
    internal_root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    rel: &str,
    current_bytes: Vec<u8>,
    current_sha: String,
    identity: Option<&runtime::source_identity::SourceIdentity>,
    cloud_file: &str,
    stamp: &runtime::source_ledger::CatalogStamp<'_>,
    source_sha: Option<&str>,
    _record: &runtime::download_records::DownloadRecord,
    ctx: Option<&runtime::release_context::ReleaseContext>,
) -> Result<runtime::download_tx::TxOutcome, AppError> {
    let current_text = String::from_utf8_lossy(&current_bytes).into_owned();
    /* 幂等支也可能碰上来源记录缺字段的旧下载件：有完整上下文就顺手补齐尾部。 */
    let repaired = ctx.and_then(|c| c.repair_tail(&current_text));
    let (bytes_to_write, write_user_file) = match repaired {
        Some(text) => (text.into_bytes(), true),
        None => (current_bytes, false),
    };
    let tail_text = String::from_utf8_lossy(&bytes_to_write).into_owned();
    let tail = runtime::provenance::parse(&tail_text);
    let mut store = runtime::identity::load(internal_root)?;
    let merge = runtime::identity::ensure_for_file(
        &mut store,
        catalog,
        rel,
        rel.rsplit('/').next().unwrap_or(rel),
        tail.as_ref(),
        None,
        runtime::identity::now_unix(),
    );
    let new_identity = store
        .into_iter()
        .find(|x| x.id == merge.identity_id)
        .ok_or_else(|| AppError::internal("身份合并后找不到写入的身份".to_owned()))?;
    let ledger =
        runtime::source_ledger::make_download_entry(rel, identity, cloud_file, stamp, source_sha);
    runtime::download_tx::execute_transaction(
        internal_root,
        user_root,
        "single",
        vec![runtime::download_tx::TxItem::content(
            rel.to_owned(),
            Some(current_sha.clone()),
            bytes_to_write.clone(),
            bytes_to_write,
            Some(ledger),
            write_user_file,
        )
        .with_identity(new_identity)],
    )
}

/// **旧版预设替换更新**：先取字节并校验，再由原子替换服务「移入回收站并更新」。
#[tauri::command]
pub async fn replace_legacy_preset(
    app: AppHandle,
    path: String,
    cloud_file: Option<String>,
) -> Result<runtime::preset_replace::ReplaceLegacyResult, AppError> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        traced("replaceLegacyPreset", |_| {
            let root = internal_root(&handle)?;
            let user = crate::fsx::paths::user_root(&handle)?;
            let catalog = ensure_catalog_ready(&root, &handle)?;
            let old_text = runtime::local::read_text(&user, &path)?;
            let tail = runtime::provenance::parse(&old_text);
            let provenance = runtime::source_ledger::provenance_of(&root, &path);
            let record = runtime::download_records::latest_for_path(&root, &path)
                .ok()
                .flatten();
            /* 与列表认领共用同一可信映射口径；调用方给的 cloudFile 只作展示回传，不越权定目标。 */
            let _ = cloud_file;
            let identities = runtime::identity::load(&root).unwrap_or_default();
            let file_path_name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            let content = preset::probe_preset_compat(old_text.as_bytes());
            let assessment = runtime::preset_update_policy::assess_local_update(
                &runtime::preset_update_policy::LocalUpdateFacts {
                    identities: &identities,
                    path: &path,
                    file_name: &file_path_name,
                    tail: tail.as_ref(),
                    content_id_hint: None,
                    content: &content,
                    catalog: &catalog,
                    record: record.as_ref(),
                    provenance: provenance.as_ref(),
                    repairs: Vec::new(),
                },
            );
            let file_name = assessment.cloud_file.ok_or_else(|| {
                AppError::invalid_argument(messages::text("ui.runtime.replace.604", &[]))
            })?;
            match assessment.decision.decision {
                runtime::preset_update_policy::UpdateDecision::ReplaceLegacy => {}
                runtime::preset_update_policy::UpdateDecision::CannotLocate => {
                    return Err(AppError::invalid_argument(messages::text(
                        "ui.runtime.replace.604",
                        &[],
                    )))
                }
                runtime::preset_update_policy::UpdateDecision::NormalUpdate => {
                    return Err(AppError::invalid_argument(messages::text(
                        "ui.runtime.replace.605",
                        &[],
                    )))
                }
            }
            let file = catalog
                .files
                .iter()
                .find(|f| f.kind == runtime::catalog::kind::PRESET && f.file_name == file_name)
                .cloned()
                .ok_or_else(|| {
                    AppError::not_found(messages::text("ui.runtime.replace.601", &[]))
                })?;
            /* 目标新路径已有同资产同更新线的有效新版：只清理旧副本，不联网取字节。 */
            if let Some(result) = runtime::preset_replace::try_reuse_existing_new(
                &root, &user, &path, &catalog, &file,
            )? {
                super::notify_app_state(&handle);
                return Ok(result);
            }
            let _release = gate_catalog_file(&catalog, &file)?;
            runtime::online::require(&root)?;
            deliver_cloud_bytes(&root, &file)?;
            let cloud_text = runtime::delivery::cloud_text(&root, &file)?;
            let result = runtime::preset_replace::replace_with_cloud_text(
                &root,
                &user,
                &path,
                &catalog,
                &file,
                &cloud_text,
            )?;
            super::notify_app_state(&handle);
            Ok(result)
        })
    })
    .await
    .map_err(|e| {
        AppError::internal(messages::text("ui.runtime.replace.603", &[])).with_detail(e.to_string())
    })?
}

#[cfg(test)]
mod m7_fault_tests {
    use super::*;

    #[test]
    fn idempotent_branch_never_deletes_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let user = dir.path();
        let rel = "presets-local/A1-existing.toml";
        let abs = crate::fsx::paths::resolve_in(user, rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        let bytes = "user content".as_bytes();
        crate::fsx::atomic::atomic_write(&abs, bytes).unwrap();
        let sha = runtime::download_tx::hex_sha256(bytes);

        /* 模拟幂等支：wroteTarget=false，走事务只刷新账。 */
        let stamp = runtime::source_ledger::CatalogStamp {
            catalog_id: None,
            release_tag: None,
            release_version: None,
            source_channel: None,
            client_version: None,
            build_fingerprint: None,
            matched_release_version: None,
            fallback_from_version: None,
            fallback_reason: None,
            revision: "r",
            published_at: None,
        };
        let record = runtime::download_records::DownloadRecord {
            id: runtime::download_records::new_id(
                runtime::download_records::RecordKind::Transaction,
                rel,
                &sha,
            ),
            kind: runtime::download_records::RecordKind::Transaction,
            at: 1,
            path: rel.to_owned(),
            cloud_file: Some("A1.toml".to_owned()),
            preset_id: None,
            preset_version: None,
            release_tag: None,
            catalog_id: None,
            revision: None,
            published_at: None,
            source_channel: None,
            source_ref: None,
            content_sha256: sha.clone(),
            client_version: None,
            client_build_kind: None,
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        };
        let catalog = runtime::catalog::Catalog::default();
        commit_ledger_only_via_tx(
            root,
            user,
            &catalog,
            rel,
            bytes.to_vec(),
            sha,
            None,
            "A1.toml",
            &stamp,
            None,
            &record,
            None,
        )
        .unwrap();
        assert!(abs.is_file(), "幂等支事务完成后既有文件必须还在");
        assert_eq!(std::fs::read(&abs).unwrap(), bytes, "文件内容不变");

        /* 再模拟崩溃恢复：也不许删。 */
        let logs = runtime::download_tx::pending(root).unwrap();
        assert!(logs.is_empty(), "事务完成后日志应已清理");
    }
}

/// 一次性占用多个**实际物理落点**的锁（M7-A）。
///
/// 键由 `paths::physical_lock_key(root, rel)` 生成：跨 root 的符号链接同落点 ⇒ 同键。
/// 先算全部 key → 排序去重 → 在同一把锁内检查并占用；任一失败返回 None，
/// 已占的 guard 由 Drop 自动释放（全有全无）。排序保证不同顺序的请求不死锁。
pub(super) fn enter_path_guards(
    targets: &[(&std::path::Path, &str)],
) -> Option<Vec<DownloadGuard>> {
    let mut keys: Vec<String> = targets
        .iter()
        .map(|(root, rel)| crate::fsx::paths::physical_lock_key(root, rel).ok())
        .collect::<Option<Vec<_>>>()?;
    keys.sort();
    keys.dedup();
    let mut set = downloads_in_flight().lock().ok()?;
    /* 先整体检查，再整体插入 —— 不在中途释放锁，避免另一线程插队。 */
    if keys.iter().any(|k| set.contains(k)) {
        return None;
    }
    for k in &keys {
        set.insert(k.clone());
    }
    drop(set);
    Some(keys.into_iter().map(|key| DownloadGuard { key }).collect())
}

/// 界面读的那份目录：② 为准 + **随包那份只兜底**（补 ② 里没有的 bundled 资产条目）。
///
/// ★ 走 [`runtime::catalog_for_ui`] 而不是直接 [`runtime::load_released_catalog`]：
///   随包资产的字节在程序里，② 比程序旧时不该让界面"找不到那张图"
///   （2026-10-16 实测的丢图就是这么来的，见那个函数的注释）。盘上一个字节都不动。
#[tauri::command]
pub async fn get_runtime_catalog(app: AppHandle) -> Result<runtime::Catalog, AppError> {
    traced("getRuntimeCatalog", |_| {
        let root = internal_root(&app)?;
        runtime::catalog_for_ui(&root)
    })
}

/* ---------- 数据源的设置（重装 / 换 Gitee / 换自建 CDN 的入口） ---------- */

/// 给界面的一个**内置源**选项（作者 2026-10-05 拍"两个云端源 + 收起的自定义"）。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinSourceDto {
    /// `github` / `gitee` —— **id 是契约**（盘上 / 界面 / 前端都认它）
    pub id: String,
    /// 给用户看的那一句
    pub label: String,
    /// 这个源的 Bootstrap 地址
    pub address: String,
}

/// 给界面的当前数据源
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetSourceDto {
    /// 用户选了哪一个：`github` / `gitee` / `custom`
    pub mode: String,
    /// 给用户看的模式名
    pub label: String,
    /// **当前生效的入口地址**（内置 = 构建期注入的那个；自定义 = 用户填的根）。
    /// 空串 = 选了自定义但没填地址（界面据此把输入框摆出来并报错，**不悄悄用别的源**）
    pub address: String,
    /// `true` = 用户自己填的（`custom`）
    pub from_user: bool,
    /// **两个内置源**（没注入的那个不出现）。界面摆两个固定单选就靠它 ——
    /// 用户没有输错地址的机会，这是防错的第一道
    pub builtin: Vec<BuiltinSourceDto>,
    /// 出厂默认是哪一个（0.0.7 起 `gitee`）：界面上「恢复默认」那一句要说得清它是什么
    pub default_mode: String,
    /// 出厂默认那个源的地址
    pub builtin_default: Option<String>,
    /// **规范化后的源身份**（`github#owner/repo@main` 那种，2026-10-27）。
    ///
    /// 只给界面**显示**用（云端详情里"这个云端是哪个源"那一行）；判据不从这里拿 ——
    /// 判定那条链在 `runtime::local::based_on`，它自己问同一处 [`identity_of`]。
    /// 认不出（没配源 / 地址解析不了）就是 `null`，不编。
    pub identity: Option<String>,
    /// 更新分支（与下载镜像分开）；`null` = 用镜像地址自带的分支
    pub branch: Option<String>,
}

/// 生效值的装配：按盘上选中的模式 → 界面那一格。
/// **只写这一处**（get / set / clear 共用）—— 各写一遍迟早有一份忘带新字段
fn source_dto(root: &Path) -> Result<Option<PresetSourceDto>, AppError> {
    let entry = runtime::source::current_entry(root)?;
    let mode = runtime::source::current_mode(root)?;
    let builtin: Vec<BuiltinSourceDto> = runtime::source::builtin_sources()
        .into_iter()
        .map(|(m, address)| BuiltinSourceDto {
            id: mode_wire(m),
            label: m.label().to_owned(),
            address,
        })
        .collect();
    let (address, from_user) = match entry {
        Some(runtime::source::SourceEntry::Custom { url, .. }) => (url, true),
        Some(runtime::source::SourceEntry::Bootstrap { url }) => (url, false),
        // 选了自定义却没地址：地址给空串（界面把输入框摆出来并报错），
        // **不静默回落到内置源** —— 那会让界面显示"自定义"、实际连着别的地方。
        None => (String::new(), true),
    };
    let identity = runtime::source::current_identity(root)?.map(|id| id.key());
    Ok(Some(PresetSourceDto {
        mode: mode_wire(mode),
        label: mode.label().to_owned(),
        address,
        from_user,
        builtin,
        default_mode: mode_wire(runtime::source::DEFAULT_MODE),
        builtin_default: runtime::source::builtin_default(),
        identity,
        branch: runtime::app_state::preset_source(root)?.and_then(|s| s.branch),
    }))
}

/// Rust 枚举 → 线上字符串。**id 是契约**，所以只写这一处。
fn mode_wire(mode: runtime::source::SourceMode) -> String {
    match mode {
        runtime::source::SourceMode::Gitee => "gitee".to_owned(),
        runtime::source::SourceMode::Github => "github".to_owned(),
        runtime::source::SourceMode::Custom => "custom".to_owned(),
    }
}

/// 当前数据源。`null` = 一个都没配（既没有设置文件，也没有出厂默认值）—
/// **装配那一步由用户完成**，程序不替他猜
#[tauri::command]
pub async fn get_preset_source(app: AppHandle) -> Result<Option<PresetSourceDto>, AppError> {
    traced("getPresetSource", |_| {
        let root = internal_root(&app)?;
        source_dto(&root)
    })
}

/// 换数据源：**先探一次，通了才落盘**（作者 2026-10-05：用户容易输错地址）。
///
/// - 内置两个源：地址是程序自带的，**不联网不探**（否则每次切源都要等一次网络）；
/// - 自定义：解析入口 + 取一次 catalog —— **取不到 / 解析不了就整次拒绝**，
///   刚写的那份**撤掉**（不留半份状态；错地址留在设置里比"没配"更难查）。
#[tauri::command]
pub async fn set_preset_source(
    app: AppHandle,
    mode: String,
    custom_url: Option<String>,
    op_id: Option<String>,
) -> Result<PresetSourceDto, AppError> {
    let root = internal_root(&app)?;
    /* 镜像切换保留用户选定的更新分支：镜像与分支是两个维度 */
    let prev_branch = runtime::app_state::preset_source(&root)?.and_then(|s| s.branch);
    let mode = runtime::source::SourceMode::parse(mode.trim()).ok_or_else(|| {
        AppError::invalid_argument(messages::text(
            "ui.ipc.catalog.052",
            &[("mode", &mode.to_string())],
        ))
    })?;
    let target = mode_wire(mode);
    if mode == runtime::source::SourceMode::Custom {
        let raw = custom_url.unwrap_or_default();
        let mode_after = target.clone();
        let task = tauri::async_runtime::spawn_blocking(move || {
            traced_op(
                "setPresetSource",
                op_id,
                "preset.source.switch",
                target,
                |_, op| {
                    let mode_before = source_dto(&root).ok().flatten().map(|s| s.mode);
                    op.stage(
                        "before_state",
                        Some(serde_json::json!({ "modeBefore": mode_before })),
                    );
                    // ★ 先探（交付根 / source.json / 仓库·分支页都认），**通了才落盘** ——
                    //   错地址留在设置里比"没配"更难查（0.0.2 的教训）。
                    // ★ 探通的那一份**一起存下来**：他贴的是分支页时，实际读的是
                    //   `preset-data/production/delivery/source.json` —— 只存"分支页 + 形状"就等于让
                    //   重启后再推一遍（2026-10-18 那份分支数据读不到，就是推不回来）。
                    let probed = match runtime::source::probe_custom(&raw) {
                        Ok(p) => p,
                        Err(e) => {
                            op.fail_with("source_probed", &e);
                            return Err(e);
                        }
                    };
                    op.stage("source_probed", None);
                    let mut source = runtime::source::make_source(mode, Some(&raw), probed.shape)?
                        .with_resolved(&probed.bootstrap_url)?;
                    source.branch = prev_branch.clone();
                    if let Err(e) = runtime::app_state::set_preset_source(&root, source) {
                        op.fail_with("source_saved", &e);
                        return Err(e);
                    }
                    op.stage(
                        "source_saved",
                        Some(serde_json::json!({ "modeAfter": mode_after.as_str() })),
                    );
                    let dto = source_dto(&root)?.ok_or_else(|| {
                        AppError::internal(messages::text("ui.ipc.catalog.053", &[]))
                    })?;
                    op.stage(
                        "result_after",
                        Some(serde_json::json!({ "mode": dto.mode.as_str() })),
                    );
                    Ok(dto)
                },
            )
        });
        let dto = task.await.map_err(|e| {
            AppError::internal(messages::text("ui.ipc.catalog.054", &[])).with_detail(e.to_string())
        })?;
        super::notify_app_state(&app);
        super::notify_preset_catalog(&app);
        return dto;
    }
    traced_op(
        "setPresetSource",
        op_id,
        "preset.source.switch",
        target,
        |_, op| {
            let mode_before = source_dto(&root).ok().flatten().map(|s| s.mode);
            op.stage(
                "before_state",
                Some(serde_json::json!({ "modeBefore": mode_before })),
            );
            op.skip("source_probed", "builtin_source_not_probed");
            let mut source =
                runtime::source::make_source(mode, None, runtime::source::CustomShape::Unset)?;
            source.branch = prev_branch.clone();
            if let Err(e) = runtime::app_state::set_preset_source(&root, source) {
                op.fail_with("source_saved", &e);
                return Err(e);
            }
            op.stage(
                "source_saved",
                Some(serde_json::json!({ "modeAfter": mode_wire(mode) })),
            );
            super::notify_app_state(&app);
            super::notify_preset_catalog(&app);
            let dto = source_dto(&root)?
                .ok_or_else(|| AppError::internal(messages::text("ui.ipc.catalog.055", &[])))?;
            op.stage(
                "result_after",
                Some(serde_json::json!({ "mode": dto.mode.as_str() })),
            );
            Ok(dto)
        },
    )
}

/// 撤掉用户覆盖：删掉设置文件（幂等），返回删除之后生效的值（有内置给内置，没有就是 `null`）。
///
/// 「回到内置默认」只有这一条路 —— 空地址不许写盘（见 `runtime::source::save_source`），
/// 原来的出口是"用户手删文件"；设置页把那件事变成一次显式动作
/// （2026-10-02「同步」页退役时，从"填地址"这一格旁边分出来的）
#[tauri::command]
pub async fn clear_preset_source(app: AppHandle) -> Result<Option<PresetSourceDto>, AppError> {
    traced("clearPresetSource", |_| {
        let root = internal_root(&app)?;
        runtime::app_state::clear_preset_source(&root)?;
        super::notify_app_state(&app);
        source_dto(&root)
    })
}

/// 切换「更新分支」（与下载镜像分开）：只改数据源设置里的 ref，不动预设文件。
#[tauri::command]
pub async fn set_preset_branch(
    app: AppHandle,
    branch: Option<String>,
) -> Result<PresetSourceDto, AppError> {
    traced("setPresetBranch", |_| {
        let root = internal_root(&app)?;
        let cleaned = branch
            .map(|b| b.trim().to_owned())
            .filter(|b| !b.is_empty());
        if let Some(b) = &cleaned {
            if b.contains("..") || b.contains('\\') || b.chars().any(char::is_whitespace) {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.ipc.catalog.518",
                    &[],
                )));
            }
        }
        let mut source = match runtime::app_state::preset_source(&root)? {
            Some(s) => s,
            None => runtime::source::make_source(
                runtime::source::DEFAULT_MODE,
                None,
                runtime::source::CustomShape::Unset,
            )?,
        };
        source.branch = cleaned;
        let expected = runtime::source::SourceMode::parse(source.mode.wire())
            .unwrap_or(runtime::source::DEFAULT_MODE);
        debug_assert_eq!(expected, source.mode);
        /*
         * 先把新分支的目录解析出来并原子释放，成功之后才保存分支设置。
         * 任何一步失败都停在旧源：不允许出现"设置指向新分支、盘上还是旧目录"的半切换。
         */
        runtime::online::require(&root)?;
        let resolved = runtime::source::resolve_source_for(&root, &source)?;
        let catalog_url = resolved.catalog_url()?;
        let key = runtime::source::identity_of_source(&source)
            .map(|id| id.key())
            .or_else(|| runtime::source_identity::parse_identity(&catalog_url).map(|id| id.key()))
            .ok_or_else(|| {
                AppError::not_implemented(messages::text("ui.runtime.source.452", &[]))
            })?;
        let bytes = runtime::net::get_catalog(&catalog_url)?;
        runtime::release::release_catalog_bytes(&root, &bytes, &key)?;
        runtime::app_state::set_preset_source(&root, source)?;
        super::notify_app_state(&app);
        super::notify_preset_catalog(&app);
        source_dto(&root)?
            .ok_or_else(|| AppError::internal(messages::text("ui.ipc.catalog.053", &[])))
    })
}

/// 列出当前数据源远端仓库的分支（设置页「更新分支」下拉用）。
#[tauri::command]
pub async fn list_preset_branches(app: AppHandle) -> Result<Vec<String>, AppError> {
    traced("listPresetBranches", |_| {
        let root = internal_root(&app)?;
        runtime::online::require(&root)?;
        runtime::source::list_remote_branches(&root)
    })
}

/*
 * 「远端在哪」的解析（原来那个 `remote_base`）搬进了 `runtime::source`：
 * 第十七刀起入口有两种（手动根 / 内置 Bootstrap），解析要读 `source.json` ——
 * 那是 source 模块的知识，不是这一层的。所有联网动作（下载 / 检查更新 / 应用更新）
 * 都从 `runtime::source::resolve_source(&root)?` 出发，拿 `base_url` 或 `catalog_url`。
 */

/// 一次下载的水位（走 Channel 送回调用方那条 IPC —— 一次调用一路流式事件，
/// 不是全局广播：将来的"任务中心"要的是另一件事，等它真来了再说）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTick {
    /// [`runtime::net::Stage`] 的那个词
    pub stage: String,
    pub file_name: String,
    pub received: u64,
    /// 服务端没给长度时是 `null` —— 界面就别说百分比
    pub total: Option<u64>,
    /// 只用在 `failed` 上：失败的原因。**来自后端，界面不造句**
    pub message: Option<String>,
}

/** 文本读取口只服务内容型资产；固定资产不猜编码。 */
fn ensure_text_asset(file: &runtime::catalog::CatalogFile) -> Result<(), AppError> {
    if runtime::catalog::storage_policy(&file.kind) != runtime::catalog::StoragePolicy::Content {
        return Err(AppError::invalid_argument(format!(
            "资产 {} 不是文本交付件",
            file.kind
        )));
    }
    Ok(())
}

/// 读一份**已经下载**的交付文件的正文（前端不碰文件系统，所以要有这一条）。
///
/// **只认 catalog 登记过的落点**：入参是文件名，落点由目录给（`resolve_in` 再过一道防穿越）。
/// 于是"能不能读"只有一个答案来源——目录说有这份、盘上也在，才读得出来。
///
/// 这一刀只服务**文本类**资源（BBS 配置就是 JSON）：字节不是 UTF-8 就如实报错，
/// 不猜编码、不做半截解码。图片 / 模型那一类将来要么走 asset 协议、要么另加一条口子。
#[tauri::command]
pub async fn read_downloaded_text(app: AppHandle, file_name: String) -> Result<String, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("readDownloadedText", |_| {
            let root = internal_root(&app)?;
            let catalog = runtime::load_released_catalog(&root)?;
            let file = catalog
                .files
                .iter()
                .find(|f| f.file_name == file_name)
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.catalog.056",
                        &[("file_name", &file_name.to_string())],
                    ))
                })?;

            /* 文本口只服务内容型资产；固定资产不猜编码，也不把 UTF-8 失败当坏件。 */
            ensure_text_asset(file)?;

            /* 内容型资产的正文在内容仓库里（索引 → SHA） */
            let bytes = runtime::delivery::stored_bytes(&root, file).ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.ipc.catalog.057",
                    &[("file_name", &file_name.to_string())],
                ))
            })?;
            String::from_utf8(bytes).map_err(|_| {
                AppError::corrupted(messages::text(
                    "ui.ipc.catalog.058",
                    &[("file_name", &file_name.to_string())],
                ))
            })
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.059", &[])).with_detail(e.to_string())
    })?
}

/// **下载完顺便放进切片器**：这一份是切片器配置的话，写进它自己那个切片器的每个账号目录
/// （目标已有同名就换掉）。
///
/// 下载与「放入」在界面上本来是两步；作者 2026-11-18 定了口径：「在套餐里一起下载的，
/// 就放入」—— 下到本机却没进切片器，用户还得再点一次，而那份副本躺在切片器看不见的地方。
/// 写盘那一段在 [`crate::ipc::presets::place_copies`]，这里只负责把字节取出来。
fn place_after_download(
    root: &Path,
    file: &runtime::catalog::CatalogFile,
) -> Option<runtime::install::InstallReceipt> {
    let slicer = crate::ipc::presets::slicer_of_kind(&file.kind)?;
    let bytes = runtime::delivery::stored_bytes(root, file)?;
    crate::ipc::presets::place_copies(slicer, &file.file_name, &bytes)
}

/// **跟着换**：这一份本机换版之后（用回归档那一版），把切片器目录里那份也换掉。
///
/// 与「放入」是两件事：这一手**不会新建**任何文件，只看目标目录里有没有同名的那一份 ——
/// 换版本不该替用户往切片器里塞东西。判据在
/// [`crate::ipc::presets::replace_placed_copies`]，这里只负责把字节取出来。
fn sync_placed_copy(root: &Path, file: &runtime::catalog::CatalogFile) {
    let Some(slicer) = crate::ipc::presets::slicer_of_kind(&file.kind) else {
        return;
    };
    let Some(bytes) = runtime::delivery::stored_bytes(root, file) else {
        return;
    };
    crate::ipc::presets::replace_placed_copies(slicer, &file.file_name, &bytes);
}

/// 把 catalog 里登记的一份文件从数据源拉进**它自己的落点**。
///
/// 落点 = `catalog.path`（唯一路径语义）—— 没有固定的"下载区根"，目录按需建。
/// 文件在哪 = [地址](remote_base) + catalog 记的相对位置，地址在 catalog 之外
/// ——换源不用重发说明书。字节对不上 SHA 就整个拒绝——落点上不会出现坏文件。
///
/// 网络与磁盘都是阻塞 IO，丢进线程池：命令体跑在异步运行时上，直接阻塞会把整个运行时堵住。
#[tauri::command]
pub async fn download_runtime_file(
    app: AppHandle,
    file_name: String,
    on_tick: Channel<DownloadTick>,
    place: Option<bool>,
    op_id: Option<String>,
) -> Result<runtime::download::DownloadReceipt, AppError> {
    /* `place: false` = 这一次只要文件，别往切片器目录里塞（界面「下载不放入」）。
    缺省 / None = 老口径：切片器配置下完就放进每个账号目录。 */
    let place = place.unwrap_or(true);
    let task = tauri::async_runtime::spawn_blocking(move || {
        let target = file_name.clone();
        traced_op(
            "downloadRuntimeFile",
            op_id,
            "preset.download",
            target,
            |_, op| {
                let root = internal_root(&app)?;
                /* 联网功能关着 ⇒ 一个字节都不出网（见 runtime::online） */
                runtime::online::require(&root)?;
                let catalog = ensure_catalog_ready(&root, &app)?;
                /* 事务开始时固定身份：取字节与发回执用同一份快照 */
                let context = runtime::download::context_of(&root, &catalog)?;
                let file = catalog
                    .files
                    .iter()
                    .find(|f| f.file_name == file_name)
                    .ok_or_else(|| {
                        AppError::not_found(messages::text(
                            "ui.ipc.catalog.060",
                            &[("file_name", &file_name.to_string())],
                        ))
                    })?;

                /* 统一下载闸：索引就绪即严格模式，只放行解析器选出的兼容版本 */
                gate_catalog_file(&catalog, file).inspect_err(|e| {
                    op.fail_with("compat_gate", e);
                })?;
                op.stage("compat_gate", None);

                /* 实际物理落点锁：与套餐/云端取回共用同一把管理器（M7-A）。 */
                let _guards =
                    enter_path_guards(&[(&root, file.path.as_str())]).ok_or_else(|| {
                        AppError::invalid_argument(messages::text(
                            "ui.ipc.catalog.081",
                            &[("file_name", &file_name.to_string())],
                        ))
                        .with_message_code("E_CATALOG_DOWNLOAD_BUSY_001")
                    })?;

                // 目录给了期望大小就用它当水位总量；没给（随包 bootstrap 目录）就照实
                // 不报百分比 —— `total: None` 在界面上是"不知道还有多少"，不是 0
                let expected = file.expected_size();
                let forward = |tick: &runtime::net::Tick| {
                    send_tick(
                        &on_tick,
                        tick.stage,
                        &tick.file_name,
                        tick.received,
                        tick.total,
                        None,
                    );
                };
                let resolved = runtime::source::resolve_source(&root)?;
                let remote = runtime::net::RemoteSource::new(resolved.resolver.clone(), &forward);
                /* M7-A：单资产下载也走统一事务引擎（与套餐同一套提交/回滚/恢复）。 */
                let outcome: Result<runtime::download_tx::TxOutcome, AppError> = (|| {
                    let bytes = remote.fetch(file).inspect_err(|e| {
                        op.fail_with("cloud_fetched", e);
                    })?;
                    let sha = runtime::download_tx::hex_sha256(&bytes);
                    op.stage(
                        "cloud_fetched",
                        Some(serde_json::json!({ "shaAfter": sha })),
                    );
                    runtime::delivery::validate_bytes(&root, file, &bytes).inspect_err(|e| {
                        op.fail_with("bytes_validated", e);
                    })?;
                    op.stage(
                        "bytes_validated",
                        Some(serde_json::json!({ "count": bytes.len() })),
                    );
                    runtime::format_check::validate_downloaded(file, &bytes).inspect_err(|e| {
                        op.fail_with("format_validated", e);
                    })?;
                    op.stage("format_validated", None);
                    match runtime::download_tx::execute_transaction(
                        &root,
                        &root,
                        "single",
                        vec![tx_item_for_file(file, bytes)],
                    ) {
                        Ok(tx) => {
                            op.stage("download_tx", None);
                            Ok(tx)
                        }
                        Err(e) => {
                            op.fail_with("download_tx", &e);
                            Err(e)
                        }
                    }
                })(
                );

                match &outcome {
                    Ok(_) => send_tick(
                        &on_tick,
                        runtime::net::Stage::Done,
                        &file_name,
                        expected.unwrap_or(0),
                        expected,
                        None,
                    ),
                    Err(e) => {
                        tracing::info!(
                            "{}",
                            runtime::download::download_log_line(file, None, None)
                        );
                        send_tick(
                            &on_tick,
                            runtime::net::Stage::Failed,
                            &file_name,
                            0,
                            expected,
                            Some(e.message.clone()),
                        )
                    }
                }

                let tx = outcome?;
                /* 回执来自事务写后读回结果，不重新猜文件路径 */
                let target = tx
                    .target(&file.path)
                    .ok_or_else(|| AppError::internal("事务结果缺目标".to_owned()))?;
                let receipt = runtime::download::receipt_from_tx(file, &context, target)?;
                op.stage(
                    "receipt_built",
                    Some(serde_json::json!({
                        "indexed": receipt.indexed,
                        "recordIdAfter": receipt.record_id.clone(),
                        "shaAfter": receipt.sha256.as_str(),
                    })),
                );
                tracing::info!(
                    "{}",
                    runtime::download::download_log_line(file, Some(&tx), Some(&receipt))
                );
                /* 下完就能在切片器里选到它（`place: false` 这一次不写）——
                 * 这是另一个事务，结果单独带在回执里，不合并成一句"下载成功" */
                let placed = if place {
                    match place_after_download(&root, file) {
                        Some(p) => {
                            op.stage(
                                "slicer_place",
                                Some(serde_json::json!({
                                    "count": p.written,
                                    "verified": p.ok(),
                                })),
                            );
                            Some(p)
                        }
                        None => {
                            op.skip("slicer_place", "no_slicer_target");
                            None
                        }
                    }
                } else {
                    op.skip("slicer_place", "place_disabled");
                    None
                };
                Ok(runtime::download::DownloadReceipt { placed, ..receipt })
            },
        )
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.061", &[])).with_detail(e.to_string())
    })?
}

/// 本地那一份是不是就是目录登记的当前云端版。
///
/// 判据是**文件尾的来源记录里那一版的 sha256**，不比用户改过的正文 —— 用户改过的值
/// 必然与云端不同，拿正文比会得出"永远不是当前版"。读不出来（没有来源记录 / 坏档）⇒ false。
fn local_is_current_version(target: &Path, expected_sha: Option<&str>) -> bool {
    let Some(expected) = expected_sha else {
        return false;
    };
    let Ok(text) = fs::read_to_string(target) else {
        return false;
    };
    runtime::provenance::parse(&text)
        .and_then(|p| p.latest_version().and_then(|v| v.sha256.clone()))
        .is_some_and(|sha| sha == expected)
}

/// 一份目录文件的**云端下载链接**（用户「复制链接」复制的就是它）。
///
/// 寻址走唯一出口 [`runtime::resolver::SourceResolver`]（`ResourceRef::Entry`）——
/// 与下载管道算的是**同一个地址**，"复制到的链接"与"下载时取的地址"不可能分叉。
/// 没配数据源 / Manifest 没声明文件根时**照实报错**，不拼一个猜出来的 URL 给用户。
#[tauri::command]
pub async fn get_file_url(app: AppHandle, file_name: String) -> Result<String, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("getFileUrl", |_| {
            let root = internal_root(&app)?;
            let catalog = runtime::load_released_catalog(&root)?;
            let file = catalog
                .files
                .iter()
                .find(|f| f.file_name == file_name)
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.catalog.062",
                        &[("file_name", &file_name.to_string())],
                    ))
                })?;
            let resolved = runtime::source::resolve_source(&root)?;
            resolved
                .resolver
                .resolve(runtime::resolver::ResourceRef::Entry(file))
                .and_then(|addr| addr.remote_or("这份文件"))
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.063", &[])).with_detail(e.to_string())
    })?
}

/// 多份下载里某一份的结局。**来自 [`runtime::delivery::FileOutcome`]**，
/// 消息原样给界面——评语不由单页造句
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadOutcomeDto {
    pub file_name: String,
    pub ok: bool,
    pub message: String,
    /// 成功那一份的回执（身份 / 摘要 / 有没有校验）；失败 ⇒ `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<runtime::download::DownloadReceipt>,
}

/// 一次取多份：**并发在 Rust 侧**（上层 = 界面，不该自己发明并发与汇总口径）。
///
/// 返回结果按**请求顺序**，所以界面有一张稳定的列表；水位按完成顺序流式回来，
/// 所以界面能同时表现出"在动"。失败的那几份单独列出原因，成功的不受影响。
#[tauri::command]
pub async fn download_runtime_files(
    app: AppHandle,
    file_names: Vec<String>,
    on_tick: Channel<DownloadTick>,
    place: Option<bool>,
) -> Result<Vec<DownloadOutcomeDto>, AppError> {
    /* 与单份同一条口径：`place: false` = 只要文件，不往切片器目录里塞 */
    let place = place.unwrap_or(true);
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("downloadRuntimeFiles", |_| {
            let root = internal_root(&app)?;
            /* 联网功能关着 ⇒ 一个字节都不出网（见 runtime::online） */
            runtime::online::require(&root)?;
            let catalog = ensure_catalog_ready(&root, &app)?;
            /* 一批共用同一份身份快照：中途换源不影响这一批 */
            let context = runtime::download::context_of(&root, &catalog)?;

            // 先对一遍清单：**目录里没有的那份是调用方的错**，整次拒绝 ——
            // 否则会变成"看起来下了七份，其中两份其实没人听说过"
            let mut wanted = Vec::with_capacity(file_names.len());
            for name in &file_names {
                let file = catalog
                    .files
                    .iter()
                    .find(|f| f.file_name == *name)
                    .ok_or_else(|| {
                        AppError::not_found(messages::text(
                            "ui.ipc.catalog.064",
                            &[("name", &name.to_string())],
                        ))
                    })?;
                /* 统一下载闸：索引就绪即严格模式，任一不兼容整批拒绝（不留半批下载） */
                gate_catalog_file(&catalog, file)?;
                wanted.push(file.clone());
            }
            /* 批量一次性占用全部物理落点（排序在 enter_path_guards 内，防死锁）。 */
            let targets: Vec<(&std::path::Path, &str)> = wanted
                .iter()
                .map(|f| (root.as_path(), f.path.as_str()))
                .collect();
            let _guards = enter_path_guards(&targets).ok_or_else(|| {
                AppError::invalid_argument(messages::text(
                    "ui.ipc.catalog.081",
                    &[("file_name", &format!("批量 {} 份", wanted.len()))],
                ))
                .with_message_code("E_CATALOG_DOWNLOAD_BUSY_001")
            })?;

            let forward = |tick: &runtime::net::Tick| {
                send_tick(
                    &on_tick,
                    tick.stage,
                    &tick.file_name,
                    tick.received,
                    tick.total,
                    None,
                );
            };
            let resolved = runtime::source::resolve_source(&root)?;
            let remote = runtime::net::RemoteSource::new(resolved.resolver.clone(), &forward);

            let report = |outcome: &runtime::delivery::FileOutcome| {
                // 期望大小是 `Option`（随包 bootstrap 目录不登记它）：拿不到就报
                // "不知道总量"，不是报 0（`total: None` 界面上是另一句话）
                let size = wanted
                    .iter()
                    .find(|f| f.file_name == outcome.file_name)
                    .and_then(|f| f.expected_size());
                let stage = if outcome.ok {
                    runtime::net::Stage::Done
                } else {
                    runtime::net::Stage::Failed
                };
                send_tick(
                    &on_tick,
                    stage,
                    &outcome.file_name,
                    size.unwrap_or(0),
                    size,
                    if outcome.ok {
                        None
                    } else {
                        Some(outcome.message.clone())
                    },
                );
            };

            /* M7-A 整批事务：先把全部字节取回并校验（SHA/size/格式），
            全部通过才一次性提交。任一份失败 ⇒ 整批不提交，不留半批。 */
            let mut items: Vec<runtime::download_tx::TxItem> = Vec::new();
            let mut first_error: Option<AppError> = None;
            for f in &wanted {
                match remote.fetch(f) {
                    Ok(bytes) => {
                        if let Err(e) = runtime::delivery::validate_bytes(&root, f, &bytes)
                            .and_then(|_| runtime::format_check::validate_downloaded(f, &bytes))
                        {
                            if first_error.is_none() {
                                first_error = Some(e);
                            }
                            report(&runtime::delivery::FileOutcome {
                                file_name: f.file_name.clone(),
                                ok: false,
                                message: messages::text("ui.download.verify_failed", &[]),
                            });
                            continue;
                        }
                        report(&runtime::delivery::FileOutcome {
                            file_name: f.file_name.clone(),
                            ok: true,
                            message: String::new(),
                        });
                        items.push(tx_item_for_file(f, bytes));
                    }
                    Err(e) => {
                        if first_error.is_none() {
                            first_error = Some(e);
                        }
                        report(&runtime::delivery::FileOutcome {
                            file_name: f.file_name.clone(),
                            ok: false,
                            message: messages::text("ui.download.failed", &[]),
                        });
                    }
                }
            }
            if let Some(e) = first_error {
                return Err(e);
            }
            let tx = runtime::download_tx::execute_transaction(&root, &root, "bundle", items)?;
            Ok(wanted
                .iter()
                .filter_map(|f| {
                    /* 整批事务成功才走到这里：回执只认事务的写后验证结果。 */
                    let Some(target) = tx.target(&f.path) else {
                        tracing::warn!(file = %f.file_name, "事务结果缺目标");
                        return None;
                    };
                    let Ok(mut receipt) = runtime::download::receipt_from_tx(f, &context, target)
                    else {
                        tracing::warn!(file = %f.file_name, "下载成功但回执读不回来");
                        return None;
                    };
                    if place {
                        receipt.placed = place_after_download(&root, f);
                    }
                    tracing::info!(
                        "{}",
                        runtime::download::download_log_line(f, Some(&tx), Some(&receipt))
                    );
                    Some(DownloadOutcomeDto {
                        file_name: f.file_name.clone(),
                        ok: true,
                        message: String::new(),
                        receipt: Some(receipt),
                    })
                })
                .collect())
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.065", &[])).with_detail(e.to_string())
    })?
}

/// 「取回云端预设」的结果：这次取回没有 / 落成本地这份没有 / 我那份在哪
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchCloudDto {
    /// 这次是不是真的从数据源取了一份回来（`false` = 本机已有当前版，一次网络都没发）
    pub fetched: bool,
    /// 这次是不是**新落了一份我自己的**（`false` = 我那份本来就在，一个字节都没动）
    pub created: bool,
    /// 本地那份的文件名（= 云端那个文件名，两份同名是设计：它就是这一份预设）
    pub file_name: String,
    /// 本地那份的落点（相对用户根：`presets-local/…`）—— 调用方要拿它去「使用」
    pub path: String,
    /* ------------------------------------------------------------------ *
     * 撞名（2026-10-10）：本机已经有一份同名的 —— 默认**不动它**，把"谁占了
     * 这个名字"与"同意导入会改成什么名字"交给界面问用户；用户同意后的那次调用
     * 走 `rename_if_taken`，这两格重新变回 `null`。
     * ------------------------------------------------------------------ */
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_name: Option<String>,
    /// 这次下载的回执：三段身份 + 实际字节摘要 + 有没有校验 + 索引记没记上
    pub receipt: runtime::download::DownloadReceipt,
    /// 取回内容的内容身份；本地状态账用它隔离，不用 path/fileName
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
}

/// **一个没被占的名字**：`<原名>-2<后缀>`、`<原名>-3<后缀>`……（2026-10-10 撞名复试采用）。
///
/// 后缀保持原样（后缀决定它是哪一类文件）；名字空间是 `presets-local/`
/// 内一圈一圈往后找一个没人占的。上限之后照原名返回 —— 那时由写盘那一层的
/// "落点已存在"闸去说话，不在这一层编故事。
fn occupied_by_own_attribution(target: &Path) -> bool {
    runtime::local::source_of_file(target).is_some_and(|p| p.own_attribution)
}

fn untaken_name(user_root: &Path, subdir: Option<&str>, wanted: &str) -> String {
    let path = std::path::Path::new(wanted);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| wanted.to_owned());
    let with = |n: u32| match path.extension() {
        Some(ext) => format!("{stem}-{n}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{n}"),
    };
    for n in 2..=999u32 {
        let candidate = with(n);
        /* 撞名只在**同一个分支文件夹**里算：别的分支有同名文件不关这一支的事 */
        let rel = match subdir {
            Some(dir) => format!("{}/{dir}/{candidate}", crate::fsx::paths::LOCAL_DIR),
            None => format!("{}/{candidate}", crate::fsx::paths::LOCAL_DIR),
        };
        let taken = crate::fsx::paths::resolve_in(user_root, &rel)
            .map(|p| p.exists())
            .unwrap_or(true);
        if !taken {
            return candidate;
        }
    }
    wanted.to_owned()
}

/// **把云端这一份预设取到本机** —— 资源库云端表那两个动作（「下载」/「更新」）共用的那一条。
///
/// # 它做的两件事（都幂等）
///
/// ```text
///   ① 云端当前版的字节  没有（或盘上那份与目录对不上）→ 取回（同一条下载管道，旧份进 archive）
///   ② 本地工作副本      presets-local/<原名>.toml 还没有 → 落一份（云端原文 + 来源记录那三行）
///                      已经在了 → **一个字节都不动**（我改过的东西不许被云端原件顶掉）
/// ```
///
/// # 它**不**做的事
///
/// **不碰「当前使用」**（2026-10-09 改判）。下载 / 更新是"把交付预设取到我机器上"，
/// 使用是"把哪一份设为生效" —— 两件事分在两个表上：云端表只有下载 / 更新，
/// 本地表那几行才有「使用」。偷偷替用户换掉正在用的那份，是这一轮要根治的毛病之一。
///
/// # 用户世界里的"一份"
///
/// 云端原件留在下载区（`<catalog.path>`），它是**内部数据** —— 隐藏 baseline 的来源、
/// 也是"云端当前版"的唯一可信字节。用户看到的、能改的从始至终是 `presets-local/` 里那一份。
#[tauri::command]
pub async fn fetch_cloud_preset(
    app: AppHandle,
    file_name: String,
    rename_if_taken: Option<bool>,
    release_version: Option<String>,
    op_id: Option<String>,
) -> Result<FetchCloudDto, AppError> {
    /* 句柄先留一份给自己：广播在任务之外发（阻塞任务里那把会被 move 进去） */
    let app_handle = app.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        let target = file_name.clone();
        traced_op(
            "fetchCloudPreset",
            op_id,
            "preset.fetch",
            target,
            |_, op| {
                let root = internal_root(&app_handle)?;
                let user = crate::fsx::paths::user_root(&app_handle)?;
                let catalog = ensure_catalog_ready(&root, &app_handle)?;
                /* 索引与当前目录对一次：共享 SHA 直接认、目录里已经没有的 path 退出索引 */
                if let Err(e) = runtime::delivery_index::sync(&root, &catalog) {
                    tracing::warn!("目录索引没对上当前目录（不影响下载）：{e}");
                }
                let current_file = catalog
                    .files
                    .iter()
                    .find(|f| f.file_name == file_name)
                    .ok_or_else(|| {
                        AppError::not_found(messages::text(
                            "ui.ipc.catalog.066",
                            &[("file_name", &file_name.to_string())],
                        ))
                    })?;
                /* 历史版本强制下载：按调用方指定的 release 取字节；不兼容只警告，不在这里拦。 */
                let asset_key = current_file.asset_key();
                let release = release_for_history(
                    &catalog,
                    current_file,
                    &asset_key,
                    release_version.as_deref(),
                )?;
                let mut file = current_file.clone();
                if let Some(r) = release.as_ref() {
                    if let Some(path) = r.source_path.as_ref() {
                        file.path = path.clone();
                        file.sha256 = Some(r.sha256.clone());
                        file.size = r.size.or(file.size);
                    }
                }
                op.stage(
                    "cloud_resolved",
                    Some(serde_json::json!({
                        "fileName": file.file_name.as_str(),
                        "shaAfter": file.sha256.as_deref(),
                        "release": release.as_ref().map(|r| r.version.as_str()),
                    })),
                );

                /* 提前算出所有可能落点，在第一次写盘前一次性占锁（M7-A）。
                identity 计算无副作用，可安全提前；后面复用这三格，不重复算。 */
                let identity = runtime::source::current_identity(&root)?;
                let branch_dir = identity
                    .as_ref()
                    .map(|id| runtime::branch_dir::folder_for(&root, id))
                    .transpose()?
                    .flatten();
                /* 新布局：presets-local/<机型>/<版本>/<更新线>/<文件>；缺身份片段回落旧分支目录 */
                let layout_dir = identity.as_ref().and_then(|id| {
                    runtime::branch_dir::track_layout_dir(
                        &file.machine_id,
                        &file.version_id,
                        &id.git_ref,
                    )
                });
                let dir_here = layout_dir.or(branch_dir.clone());
                /* 跨镜像复用：同一逻辑预设 + 同一更新线已有本地实例时复用它的 pid 与路径，
                 * 不因镜像不同另落第二份文件（目标目录/资产唯一性校验在服务里做）。 */
                let existing = runtime::identity_ops::find_existing_instance(
                    &root,
                    &user,
                    &catalog,
                    &asset_key,
                    identity.as_ref(),
                )?;
                let rel = match &existing {
                    Some(hit) => hit.path.clone(),
                    None => match &dir_here {
                        Some(dir) => {
                            format!("{}/{dir}/{}", crate::fsx::paths::LOCAL_DIR, file.file_name)
                        }
                        None => format!("{}/{}", crate::fsx::paths::LOCAL_DIR, file.file_name),
                    },
                };
                let existing_dir = existing.as_ref().and_then(|hit| {
                    hit.path
                        .strip_prefix(&format!("{}/", crate::fsx::paths::LOCAL_DIR))
                        .and_then(|rest| rest.rsplit_once('/'))
                        .map(|(dir, _)| dir.to_owned())
                });
                let rename_dir = existing_dir.or(dir_here);
                let rename_rel = match &rename_dir {
                    Some(dir) => format!(
                        "{}/{dir}/{}",
                        crate::fsx::paths::LOCAL_DIR,
                        untaken_name(&user, rename_dir.as_deref(), &file.file_name)
                    ),
                    None => format!(
                        "{}/{}",
                        crate::fsx::paths::LOCAL_DIR,
                        untaken_name(&user, None, &file.file_name)
                    ),
                };
                let _guards = enter_path_guards(&[
                    (&root, file.path.as_str()),
                    (&user, rel.as_str()),
                    (&user, rename_rel.as_str()),
                ])
                .ok_or_else(|| {
                    AppError::invalid_argument(messages::text(
                        "ui.ipc.catalog.082",
                        &[("file_name", &file_name.to_string())],
                    ))
                    .with_message_code("E_CATALOG_FETCH_BUSY_001")
                })?;

                /* 目标落点提前算：复用交付区缓存只在本地预设缺失时才允许。 */
                let target = crate::fsx::paths::resolve_in(&user, &rel)?;
                let created = !target.is_file();
                /*
                 * 本地预设已被删（移入回收站 / 清空）后重新取回：交付区若还留有与
                 * 目录登记 SHA / 大小一致的有效副本，直接复用其内容重新落本地文件；
                 * 缓存缺失或对不上才真实联网取云端版（失败直接报错，不降级成旧内容）。
                 */
                let reused_cache = delivery_cache_is_usable(&root, &file);
                if reused_cache {
                    tracing::info!(
                        file = %file.file_name,
                        sha = file.sha256.as_deref().unwrap_or("-"),
                        created,
                        "复用交付区有效副本"
                    );
                } else {
                    runtime::online::require(&root)?;
                    if let Err(e) = deliver_cloud_bytes(&root, &file) {
                        op.fail_with("cloud_fetched", &e);
                        return Err(e);
                    }
                }
                op.stage(
                    "cloud_fetched",
                    Some(serde_json::json!({ "shaAfter": file.sha256.as_deref() })),
                );
                /*
                 * 这一代目录自报的发布身份（`catalogId` + 正式 Tag）。老目录没有 ⇒
                 * `None` ⇒ 来源记录不写那两行 ⇒ 判定走 `Unverified`。**不猜**成官方线。
                 */
                let historical_release = release.as_ref().filter(|r| {
                    r.source_path
                        .as_deref()
                        .is_some_and(|p| p != current_file.path.as_str())
                });
                let mut line = runtime::local::CatalogLine::of(&catalog);
                /* 目录按文件名记的是**当前版**的生成时刻，历史字节没有它 —— 不许冒充。 */
                if historical_release.is_none() {
                    if let (Some(line), Some(at)) = (
                        line.as_mut(),
                        catalog.generated_at_by_file.get(&file.file_name),
                    ) {
                        line.generated_at = Some(at.clone());
                    }
                }
                /*
                 * 「这份是从哪下载的」：这次操作选的源就是答案 —— 字节是刚刚从它取的。
                 * 目录四格（id / 序号 / revision / 发布时间）与云端原文 SHA 一起定格：
                 * 云端后来换代，这一格一个字都不改（= 界面的「本地版本时间」）。
                 */
                /* 历史版本认它自己那一条发布的时刻，不拿当前目录最新发布顶替。 */
                let tag_published_at = historical_release
                    .map(|r| r.published_at.clone())
                    .or_else(|| catalog.latest_release_published_at());
                let build_fingerprint = crate::build_fingerprint();
                let stamp = runtime::source_ledger::CatalogStamp {
                    catalog_id: catalog.catalog_id.as_deref(),
                    release_tag: release.as_ref().map(|r| r.tag.as_str()),
                    release_version: release.as_ref().map(|r| r.version.as_str()),
                    source_channel: catalog.source_channel.as_deref(),
                    client_version: Some(crate::runtime::structure::APP_VERSION),
                    build_fingerprint: Some(&build_fingerprint),
                    matched_release_version: release.as_ref().map(|r| r.version.as_str()),
                    fallback_from_version: None,
                    fallback_reason: None,
                    revision: &catalog.revision,
                    published_at: tag_published_at.as_deref(),
                };
                let source_sha = file.expected_sha();
                /* 写入前校验发布上下文完整：缺任何必填字段都明确阻断，不写残缺来源记录。 */
                let release_ctx = runtime::release_context::ReleaseContext::resolve(
                    &catalog,
                    line.as_ref(),
                    release.as_ref(),
                    &file,
                    identity.as_ref(),
                    None,
                    "",
                );
                let missing = release_ctx.missing_fields();
                if !missing.is_empty() {
                    return Err(AppError::not_supported(messages::text(
                        "ui.ipc.catalog.catalogNotReady",
                        &[],
                    ))
                    .with_message_code("E_CATALOG_NOT_READY_001")
                    .with_detail(format!("缺少发布上下文字段：{missing:?}")));
                }
                /*
                 * 事务开始时固定身份：后面写文件尾记录、落分支目录、发回执都用这一份，
                 * 不再各读一次盘（当年就是各读一次、两处的根还不一样）。
                 */
                let context = runtime::download::DownloadContext {
                    source: identity.clone(),
                    release: catalog.catalog_id.as_ref().map(|id| {
                        runtime::download::ReleaseIdentity {
                            catalog_id: id.clone(),
                            published_at: tag_published_at.clone(),
                        }
                    }),
                    catalog_revision: catalog.revision.clone(),
                };
                /* branch_dir / rel / target / created 已在占锁前算好，这里直接复用 */
                /*
                 * 目标被「用户改过归属」的那份占着：绝不能覆盖。直接走下面那条
                 * 「撞名另存」分支落一份新的，连问框都不弹 —— 改过的那份是用户自己的文件。
                 */
                let occupied_by_own = !created && occupied_by_own_attribution(&target);
                let (file_name_here, path_here, taken_by, suggested_name, tx) = if created {
                    let text = runtime::delivery::cloud_text(&root, &file)?;
                    let record = download_record_for(
                        &catalog,
                        &file,
                        release.as_ref(),
                        &rel,
                        identity.as_ref(),
                        tag_published_at.as_deref(),
                        &runtime::download_tx::hex_sha256(text.as_bytes()),
                        "preset",
                    );
                    let tx = commit_fetch_via_tx(
                        &root,
                        &user,
                        &catalog,
                        &file,
                        &rel,
                        None,
                        &text,
                        identity.as_ref(),
                        line.as_ref(),
                        release.as_ref(),
                        &stamp,
                        source_sha,
                        &record,
                    )?;
                    op.stage(
                        "local_file_committed",
                        Some(serde_json::json!({
                            "fileName": file.file_name.as_str(),
                            "shaAfter": file.sha256.as_deref(),
                            "changed": true,
                        })),
                    );
                    op.stage("download_tx", None);
                    op.stage("download_record_updated", None);
                    let _ = runtime::baseline::refresh_origin_copy(&root, &user, &rel);
                    (file.file_name.clone(), rel, None, None, Some(tx))
                } else if rename_if_taken == Some(true) || occupied_by_own {
                    /*
                     * 用户点了"导入"，或目标被改过归属的那份占着：自动改一个**没被占的**
                     * 名字落一份新的。原来那份一个字节不动 —— 两份内容并存是用户要的。
                     */
                    let name = untaken_name(&user, rename_dir.as_deref(), &file.file_name);
                    let text = runtime::delivery::cloud_text(&root, &file)?;
                    let dir = crate::fsx::paths::LOCAL_DIR;
                    let rel = match &rename_dir {
                        Some(sub) => format!("{dir}/{sub}/{name}"),
                        None => format!("{dir}/{name}"),
                    };
                    let record = download_record_for(
                        &catalog,
                        &file,
                        release.as_ref(),
                        &rel,
                        identity.as_ref(),
                        tag_published_at.as_deref(),
                        &runtime::download_tx::hex_sha256(text.as_bytes()),
                        "preset",
                    );
                    let tx = commit_fetch_via_tx(
                        &root,
                        &user,
                        &catalog,
                        &file,
                        &rel,
                        None,
                        &text,
                        identity.as_ref(),
                        line.as_ref(),
                        release.as_ref(),
                        &stamp,
                        source_sha,
                        &record,
                    )?;
                    op.stage(
                        "local_file_committed",
                        Some(serde_json::json!({
                            "fileName": name.as_str(),
                            "shaAfter": file.sha256.as_deref(),
                            "changed": true,
                        })),
                    );
                    op.stage("download_tx", None);
                    op.stage("download_record_updated", None);
                    let _ = runtime::baseline::refresh_origin_copy(&root, &user, &rel);
                    (name, rel, None, None, Some(tx))
                } else if local_is_current_version(&target, source_sha) {
                    /*
                     * 本地已存在，而且那份的来源记录就指着云端当前版 —— 这次重复取回
                     * 已经把云端字节刷新过（`deliver_cloud_bytes` 在上面跑过了），不必再
                     * 落第二份、也不弹撞名问框。幂等落在"不生成第二份本地文件"这一层，
                     * 显式下载真实联网那条口径不变。
                     *
                     * 来路账照记：界面认云端行靠账上这一条（`getLocalPresetIndex`），
                     * 缺了它就会"本地已是最新、云端仍给下载"。`record_download` 按 path 覆盖，
                     * 已有的那一条会被刷新而不是再添一份。
                     */
                    /* 幂等支：本事务**不写用户文件**，只刷新来源账。
                    old_sha == new_sha == 当前文件真实 SHA，wroteTarget=false ⇒
                    崩溃恢复绝不会删掉这个本来就在的文件（M7-A 幂等支误删 bug 修复）。 */
                    let current_bytes =
                        std::fs::read(&target).map_err(|e| AppError::io(e.to_string()))?;
                    let current_sha = runtime::download_tx::hex_sha256(&current_bytes);
                    let record = download_record_for(
                        &catalog,
                        &file,
                        release.as_ref(),
                        &rel,
                        identity.as_ref(),
                        tag_published_at.as_deref(),
                        source_sha.unwrap_or_default(),
                        "preset",
                    );
                    let repair_ctx = runtime::release_context::ReleaseContext::resolve(
                        &catalog,
                        line.as_ref(),
                        release.as_ref(),
                        &file,
                        identity.as_ref(),
                        Some(download_stamp_of(&record)),
                        "",
                    );
                    let tx = commit_ledger_only_via_tx(
                        &root,
                        &user,
                        &catalog,
                        &rel,
                        current_bytes,
                        current_sha,
                        identity.as_ref(),
                        &file.file_name,
                        &stamp,
                        source_sha,
                        &record,
                        Some(&repair_ctx),
                    )?;
                    op.skip("local_file_committed", "local_already_current");
                    op.stage("download_tx", None);
                    op.stage("download_record_updated", None);
                    (file.file_name.clone(), rel, None, None, Some(tx))
                } else {
                    /* 默认：不动它 —— 把"谁占了 + 会改成什么"交给界面问 */
                    op.skip("local_file_committed", "taken_by_existing");
                    op.skip("download_tx", "taken_by_existing");
                    op.skip("download_record_updated", "taken_by_existing");
                    (
                        file.file_name.clone(),
                        rel.clone(),
                        Some(rel),
                        Some(untaken_name(&user, rename_dir.as_deref(), &file.file_name)),
                        None,
                    )
                };
                let content_id = release.as_ref().map(|r| {
                    runtime::asset_release::content_id(
                        runtime::catalog::AssetKind::Mkp,
                        &asset_key,
                        &r.tag,
                        source_sha.unwrap_or(&r.sha256),
                    )
                });
                let receipt = match &tx {
                    Some(tx) => {
                        let target = tx.target(&path_here).ok_or_else(|| {
                            AppError::internal("云端取回事务结果缺目标".to_owned())
                        })?;
                        runtime::download::receipt_from_tx(&file, &context, target)?
                    }
                    /* 没写盘就没有新事务结果；照实从当前盘上状态回执，indexed=false。 */
                    None => runtime::download::receipt_of(&root, &file, &context, false)?,
                };
                op.stage(
                    "result_after",
                    Some(serde_json::json!({
                        "fileName": file_name_here.as_str(),
                        "indexed": receipt.indexed,
                        "recordIdAfter": receipt.record_id.clone(),
                        "shaAfter": receipt.sha256.as_str(),
                        "changed": created,
                    })),
                );
                tracing::info!(
                    "{}",
                    runtime::download::download_log_line(&file, tx.as_ref(), Some(&receipt))
                );
                Ok(FetchCloudDto {
                    fetched: true,
                    created,
                    file_name: file_name_here,
                    path: path_here,
                    taken_by,
                    suggested_name,
                    receipt,
                    content_id,
                })
            },
        )
    });
    let dto = task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.067", &[])).with_detail(e.to_string())
    })??;
    /*
     * **一条广播都不发**：这条命令一个应用状态都不碰（不设当前使用、不碰草稿）——
     * 变的只有盘上的字节。前端的「投递面」那一格由调用方在成功后自行广播
     * （`deliveryState.ts::deliveryMutated()`，见 `usePresetData.fetchCloud`）。
     */
    Ok(dto)
}

/// **显式下载**：向选定的云端源请求当前文件，校验通过后落进内容仓库。
///
/// 没有"盘上已有就跳过"的捷径（2026-10-29 作者口径：下载就是下载）。
/// 网络失败 / SHA 不符 / 大小不符都直接报错，不降级到本机旧内容。
pub(crate) fn deliver_cloud_bytes(
    root: &Path,
    file: &runtime::catalog::CatalogFile,
) -> Result<(), AppError> {
    let resolved = runtime::source::resolve_source(root)?;
    /* 这条路不问进度（用户点的是"下载"）——水位没人听，打个空拍就行 */
    let forward = |_tick: &runtime::net::Tick| {};
    let remote = runtime::net::RemoteSource::new(resolved.resolver.clone(), &forward);
    runtime::delivery::deliver(root, file, &remote)?;
    Ok(())
}

/// 交付区里已有**与目录登记逐字节一致**的有效副本时可复用其内容（文件已落、SHA / 大小都对）。
/// 只在本地预设缺失、需要重新落一份时用；缓存不完整或摘要不对就返回 `false` 走网络。
fn delivery_cache_is_usable(root: &Path, file: &runtime::catalog::CatalogFile) -> bool {
    let Some(expected) = file.expected_sha() else {
        return false;
    };
    let Some(entry) = runtime::delivery_index::entry(root, &file.path) else {
        return false;
    };
    if !entry.sha256.eq_ignore_ascii_case(expected) {
        return false;
    }
    let Some(bytes) = runtime::content::read_bytes(root, &entry.sha256) else {
        return false;
    };
    if !runtime::download_tx::hex_sha256(&bytes).eq_ignore_ascii_case(expected) {
        return false;
    }
    if file.size.is_some_and(|size| bytes.len() as u64 != size) {
        return false;
    }
    true
}

/// 水位发货。**Channel 关了（调用方已经不再听）不是错误** —— 记一行 debug 就够，
/// 不能因为没人听而把整次下载判失败
fn send_tick(
    on_tick: &Channel<DownloadTick>,
    stage: runtime::net::Stage,
    file_name: &str,
    received: u64,
    total: Option<u64>,
    message: Option<String>,
) {
    if let Err(e) = on_tick.send(DownloadTick {
        stage: stage.as_str().to_owned(),
        file_name: file_name.to_owned(),
        received,
        total,
        message,
    }) {
        tracing::debug!("下载进度送不出去（没人听了？）：{e}");
    }
}

/// 下载区 / 交付区里的一份（盘当底账），给界面的形状。
///
/// 时间**全部来自事件**（`preset_events` 账 + 版本身份反查），mtime 不再上界面：
///
/// - `downloaded_unix` / `replaced_unix` —— 这份字节是「下载」进来的还是「替换」上去的
///   （两个事件至多一个在；都没有 = 认不出出身的字节，不记账不猜，界面照实「未知」）；
/// - `published_at` —— 这份字节属于哪一代目录、那一代什么时候发布的（反查版本链；
///   链建立之前的版本查不到 = `null`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnDiskFileDto {
    pub file_name: String,
    pub downloaded_unix: Option<u64>,
    pub replaced_unix: Option<u64>,
    pub published_at: Option<String>,
    /// 盘上这份的指纹（「下载」那一格读它，答的是"我手上是哪一版"）
    pub sha256: String,
    /// 盘上那份文件的 mtime（「本地修改时间」那一格；读不到 = `null`，不编）
    pub local_modified_unix: Option<u64>,
}

/// 已经下载到下载区的文件（盘就是底账：文件在且 SHA 对得上才算数），带它的事件时间
#[tauri::command]
pub async fn get_downloaded_files(app: AppHandle) -> Result<Vec<OnDiskFileDto>, AppError> {
    traced("getDownloadedFiles", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        Ok(runtime::delivery::downloaded_entries(&root, &catalog)
            .into_iter()
            .map(|e| OnDiskFileDto {
                file_name: e.file_name,
                downloaded_unix: e.downloaded_unix,
                replaced_unix: e.replaced_unix,
                published_at: e.published_at,
                sha256: e.sha256,
                local_modified_unix: e.local_modified_unix,
            })
            .collect())
    })
}

/// 有更新的文件（盘上在、字节与目录不一样），带它的事件时间。
/// "更新"就是对这些再跑一遍下载——旧份自动归档，没有单独的更新代码路径
#[tauri::command]
pub async fn get_stale_files(app: AppHandle) -> Result<Vec<OnDiskFileDto>, AppError> {
    traced("getStaleFiles", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        Ok(runtime::delivery::stale_entries(&root, &catalog)
            .into_iter()
            .map(|e| OnDiskFileDto {
                file_name: e.file_name,
                downloaded_unix: e.downloaded_unix,
                replaced_unix: e.replaced_unix,
                published_at: e.published_at,
                sha256: e.sha256,
                local_modified_unix: e.local_modified_unix,
            })
            .collect())
    })
}

/// 盘上这一份**认得出是哪一版吗**（第三圈第 6 层：SHA 报警）。
///
/// `getStaleFiles` 只回答"盘上的字节与目录不一致"，而那可能是三件不同的事 ——
/// 这一条把那三件分开，并且**只列有事的**（没下载 / 与目录一致的两种不出现）：
///
///   `old`        = 认得出它是云端的某一版旧版（归档里有它字节，或被归档的旧目录登记过）
///   `tampered`   = 目录、归档、旧目录都对不上 —— 这台机器上查不出它属于哪一版
///
/// **它与"云端有更新"是两件事**：后者是 [`check_remote_update`]（比目录指纹），
/// 与本机这一份的字节无关。别把两者混成一句「需更新」—— 用户因此既不知道自己的
/// 文件是不是被改过，也不知道该不该等更新。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryTrustDto {
    pub file_name: String,
    pub verdict: String,
    /// `old` 且归档区里有它字节时给（`archive/delivery/mkp/presets/A1-fast.toml`）—— 界面据此
    /// 把那一版旧正文读出来给人对。被旧目录登记、归档里没字节的那种是 `null`
    pub archived_path: Option<String>,
}

#[tauri::command]
pub async fn get_delivery_trust(app: AppHandle) -> Result<Vec<DeliveryTrustDto>, AppError> {
    traced("getDeliveryTrust", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        Ok(runtime::delivery::trust_entries(&root, &catalog)
            .into_iter()
            .map(|e| DeliveryTrustDto {
                file_name: e.file_name,
                verdict: match e.trust {
                    runtime::delivery::FileTrust::OldVersion => "old",
                    // Absent / Current 在 `trust_entries` 里就滤掉了，到不了这里
                    _ => "tampered",
                }
                .to_owned(),
                archived_path: e.archived_path,
            })
            .collect())
    })
}

/// 归档区里的一份旧版本（给界面看的形状）。
///
/// 两个时间**各是各，永不互相顶替**（2026-10-06 预设事件时间模型）：
///
/// - `published_at` = 这一版**在云端发布**的时刻（`ReleasePublished`，反查版本出身）；
/// - `replaced_unix` = 被换下来的时刻（`DeliveryReplaced.at`，事件账）。
///
/// 以前只有一个 mtime 顶在唯一的时间位上 —— 用户看到的就是"我动它的时刻"，
/// 不是"这一版发布的时候"。现在两个都给，查不到的照实 `null`（不拿"现在"顶）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedFileDto {
    /// 相对内部根的路径（`archive/delivery/mkp/presets/A1-fast.toml`）—— 读正文时把它交回来
    pub path: String,
    pub file_name: String,
    pub size: u64,
    /// 这份旧字节的指纹 —— 事件账（`DeliveryReplaced.old_sha256`）与版本出身的对号键
    pub sha256: String,
    /// 这一版在云端发布过的时刻（RFC3339）。**链建立之前的版本查不到 = `null`**
    /// —— 界面照实「未知（早于版本记忆）」
    pub published_at: Option<String>,
    /// 被换下来的时刻（UTC epoch 秒）= `DeliveryReplaced.at`。账前档案建账时已补记；
    /// `null` = 账上没有（建账时读不动它），照实「未知」
    pub replaced_unix: Option<u64>,
    /// 认得出是谁的旧版本就给；**认不出照实留空**（目录里已经没有这一份了：换源 / 下线）
    pub machine_id: Option<String>,
    pub version_id: Option<String>,
    pub kind: Option<String>,
}

/// 归档区里有什么（云端文件换版本时，被换下来的那一份）。
///
/// 归档**不是用户修改历史**：它是云端版本生命周期的一部分 —— 换版本时旧份进
/// `archive/`（保留最早一份，不覆盖、不删）。用户改出来的东西是**另一条线**
/// （另存成另一份文件），永远不回写云端原件。
///
/// 这条读只回答"盘上躺着哪些旧版本、认得出是谁的"：**不提供删除、不提供恢复**
/// （那是归档管理的活，这一层不做）。
#[tauri::command]
pub async fn get_archived_files(app: AppHandle) -> Result<Vec<ArchivedFileDto>, AppError> {
    traced("getArchivedFiles", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        let prefix = format!("{}/", runtime::paths::ARCHIVE_DIR);
        /* 事件账读一次（读不到/坏档 = 空表，替换时间照实「未知」） */
        let events = runtime::delivery::load_events(&root, &catalog);
        Ok(runtime::delivery::archived_files(&root)
            .into_iter()
            .map(|a| {
                /* 认人靠"同位"：`archive/delivery/mkp/presets/x.toml` ↔ 目录里的
                `delivery/mkp/presets/x.toml`（同形，新字节）。**不解析文件名**去猜机型
                版本 —— 名字规则将来会变，而"归档这份与目录里哪一份同位"
                是一个不需要额外知识的事实 */
                let rel = a.path.strip_prefix(&prefix);
                let known = rel.and_then(|rel| catalog.files.iter().find(|f| f.path == rel));
                let machine_id = known.map(|f| f.machine_id.clone());
                let version_id = known.map(|f| f.version_id.clone());
                let kind = known.map(|f| f.kind.clone());
                /* 两个时间各查各的，互不顶替：
                 * - 替换时间 = 事件账里（同位路径 + 这份旧字节指纹）那条 `DeliveryReplaced.at`；
                 * - 云端发布 = 版本身份反查（这一版登记在哪代目录、那代何时发布） */
                let replaced_unix = rel.and_then(|rel| {
                    runtime::preset_events::replaced_at_of(&events, rel, &a.sha256)
                });
                let published_at = if a.sha256.is_empty() {
                    None
                } else {
                    runtime::delivery::generation_of_sha(&root, &a.sha256)
                        .and_then(|g| g.published_at)
                };
                ArchivedFileDto {
                    path: a.path,
                    file_name: a.file_name,
                    size: a.size,
                    sha256: a.sha256,
                    published_at,
                    replaced_unix,
                    machine_id,
                    version_id,
                    kind,
                }
            })
            .collect())
    })
}

/// 读归档区里某一份旧版本的正文（旧版 TOML）。
///
/// **只认归档区**：入参是 [`get_archived_files`] 给的那个相对路径，这里再核一次前缀
/// 并过防穿越 —— 归档区之外的东西这条读一概不碰（下载区有它自己那条读）。
/// 只服务文本类资源：不是 UTF-8 就如实报错，不猜编码。
#[tauri::command]
pub async fn read_archived_text(app: AppHandle, path: String) -> Result<String, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("readArchivedText", |_| {
            let root = internal_root(&app)?;
            let rel = path.trim_start_matches('/').to_owned();
            let prefix = format!("{}/", runtime::paths::ARCHIVE_DIR);
            if !rel.starts_with(&prefix) {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.ipc.catalog.068",
                    &[("prefix", &prefix.to_string()), ("rel", &rel.to_string())],
                )));
            }
            let original = &rel[prefix.len()..];
            let catalog = runtime::load_released_catalog(&root)?;
            let file_name = original.rsplit('/').next().unwrap_or(original);
            let file = catalog
                .files
                .iter()
                .find(|f| f.path == original || f.file_name == file_name)
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.catalog.069",
                        &[("rel", &rel.to_string())],
                    ))
                })?;
            ensure_text_asset(file)?;
            let archive = crate::fsx::paths::resolve_in(&root, &rel)?;
            let bytes = std::fs::read(&archive).map_err(|_| {
                AppError::not_found(messages::text(
                    "ui.ipc.catalog.069",
                    &[("rel", &rel.to_string())],
                ))
            })?;
            String::from_utf8(bytes).map_err(|_| {
                AppError::corrupted(messages::text(
                    "ui.ipc.catalog.070",
                    &[("rel", &rel.to_string())],
                ))
            })
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.071", &[])).with_detail(e.to_string())
    })?
}

/* ---------- 删除（作者裁决 2026-10-06：一切皆可删） ---------- */

/// **删除本机那份交付预设文件**（作者裁决 2026-10-06：一切皆可删）。
///
/// 删了它回到「未下载」，随时可以从云端重新下载（字节有目录 SHA 锚定，零数据损失）。
/// 删之前把属于这一份的**状态**一并清掉：使用中指针（云端线认文件名）撤下、
/// 没保存的草稿一并丢弃 —— 界面确认框讲清这一步。事件账与归档**不动**（历史事实）。
#[tauri::command]
pub async fn delete_delivery_file(app: AppHandle, file_name: String) -> Result<(), AppError> {
    traced("deleteDeliveryFile", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        let active = runtime::app_state::active_preset(&root)?;
        let draft = runtime::app_state::draft(&root)?;
        let mut state_cleared = false;
        if active.as_ref().is_some_and(|a| {
            a.origin == runtime::state::ActiveOrigin::Preset && a.file_name == file_name
        }) {
            runtime::app_state::clear_active_preset(&root)?;
            state_cleared = true;
        }
        if draft
            .as_ref()
            .is_some_and(|d| d.subject() == runtime::state::DraftSubject::preset(&file_name))
        {
            runtime::app_state::clear_draft(&root)?;
            state_cleared = true;
        }
        runtime::delivery::delete_downloaded(&root, &catalog, &file_name)?;
        /* 备注覆盖跟着删（「删了重新下载就回到工作台的备注」；删账失败不拦删除） */
        if let Some(user_root) = crate::fsx::paths::user_root(&app).ok().as_deref() {
            if let Some(f) = catalog.files.iter().find(|f| f.file_name == file_name) {
                let _ = runtime::remarks::remove(user_root, &f.path);
            }
        }
        if state_cleared {
            super::notify_app_state(&app);
        }
        Ok(())
    })
}

/// **删除归档区里的一份旧版本**（作者裁决 2026-10-06：允许删，代价讲清 ——
/// 云端只有最新版，这一版删了就找不回）。版本链与事件账**不动**
/// （历史事实，不是这份文件的附属）。
#[tauri::command]
pub async fn delete_archived_file(app: AppHandle, path: String) -> Result<(), AppError> {
    traced("deleteArchivedFile", |_| {
        let root = internal_root(&app)?;
        runtime::delivery::delete_archived(&root, &path)
    })
}

/// **用回这一版**（旧版本抽屉里那颗按钮）：把归档那份旧字节重新变成"本机这一版"。
///
/// 只动本机：目录登记、版本链、事件账一个都不碰 —— 于是换回来之后这一份会被认成
/// 「旧版本」（`FileTrust::OldVersion`），界面上照实显示、点「下载」就能换回当前版。
/// 已经放入切片器的那份跟着换（与下载新版同一条规矩：只换已放入的）。
#[tauri::command]
pub async fn restore_archived_file(app: AppHandle, path: String) -> Result<(), AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("restoreArchivedFile", |_| {
            let root = internal_root(&app)?;
            let catalog = runtime::load_released_catalog(&root)?;
            runtime::delivery::restore_archived(&root, &catalog, &path)?;
            let rel = path
                .strip_prefix(&format!("{}/", runtime::paths::ARCHIVE_DIR))
                .unwrap_or(&path);
            if let Some(file) = catalog.files.iter().find(|f| f.path == rel) {
                sync_placed_copy(&root, file);
            }
            Ok(())
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.513", &[])).with_detail(e.to_string())
    })?
}

/* ---------- 使用中指针（第一圈 ⑤：用户状态的第一个真数据） ---------- */

/// 给界面的使用中状态：指针 + 认得出的机型/版本 + 文件是否还是当时那份
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePresetDto {
    /// 这一份住在哪条线上（`cloud` / `local`）—— 云端线与用户线**都能成为使用中**
    pub origin: runtime::state::ActiveOrigin,
    pub file_name: String,
    /// 用户线的落点（相对用户根）；云端线是 `null`（落点由目录给）
    pub path: Option<String>,
    /// 内容身份；旧指针没有 ⇒ 前端按 path/fileName 兼容判定（保留过渡）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// 稳定身份 ID（不随内容哈希变化）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_id: Option<String>,
    pub sha256: String,
    /// 用户线读文件头写的归属（自己写的算数）；认不出才回落来源记录，都没有就是空串
    pub machine_id: String,
    pub version_id: String,
    /// 盘上的文件还是不是应用时刻的那份。
    ///
    /// 两条线上它的意思不一样：云端线正常恒 true（`mkp/` 是只读区）；用户线**用户自己
    /// 又改了那份**时是 false —— 那是正常事（那份是他的），不是"这份配置坏了"。
    pub intact: bool,
}

fn active_dto(
    internal_root: &Path,
    user_root: &Path,
    catalog: &runtime::Catalog,
    state: runtime::state::ActivePreset,
) -> ActivePresetDto {
    use runtime::state::ActiveOrigin;
    let (machine_id, version_id) = match state.origin {
        ActiveOrigin::Preset => {
            let listed = catalog
                .files
                .iter()
                .find(|f| f.file_name == state.file_name);
            (
                listed.map(|f| f.machine_id.clone()).unwrap_or_default(),
                listed.map(|f| f.version_id.clone()).unwrap_or_default(),
            )
        }
        ActiveOrigin::Local => {
            /*
             * 用户那份的归属由**它自己的文件头**说了算（`# machine:` / `# variant:`）：
             * 用户改成 `test`，首页就得跟着变 `test`。只有头里没写全才回落来源记录。
             * 派生与预设表、本地副本寻址共用 `runtime::local::owner_of_path` 一处。
             */
            let (machine, version) = state
                .path
                .as_deref()
                .map(|rel| runtime::local::owner_of_path(catalog, user_root, rel))
                .unwrap_or((None, None));
            (machine.unwrap_or_default(), version.unwrap_or_default())
        }
    };
    ActivePresetDto {
        origin: state.origin,
        path: state.path.clone(),
        content_id: state.content_id.clone(),
        identity_id: state.identity_id.clone(),
        intact: runtime::state::active_matches_disk(internal_root, user_root, catalog, &state),
        file_name: state.file_name,
        sha256: state.sha256,
        machine_id,
        version_id,
    }
}

/// 当前使用的是哪一份。`null` = 还没用任何一份（合法状态，不是错误）
#[tauri::command]
pub async fn get_active_preset(app: AppHandle) -> Result<Option<ActivePresetDto>, AppError> {
    traced("getActivePreset", |_| {
        let root = internal_root(&app)?;
        let user = crate::fsx::paths::user_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        match runtime::app_state::active_preset(&root)? {
            None => Ok(None),
            Some(state) => Ok(Some(active_dto(&root, &user, &catalog, state))),
        }
    })
}

/// 被动巡检：当前在用的这份预设，本客户端还读得懂吗。
///
/// 不依赖用户点任何按钮 —— 启动与目录变更后由前端主动调用。判据只有一处：
/// `crates/preset::read` 的解析（未知键 = 这份预设比本程序新）。解析成功即支持；
/// 失败即不支持，界面据此立起"去设置页检查更新"的提示。
#[tauri::command]
pub fn check_active_preset_support(app: AppHandle) -> Result<bool, AppError> {
    traced("checkActivePresetSupport", |_| {
        let root = match internal_root(&app) {
            Ok(r) => r,
            Err(_) => return Ok(true), // 读不到数据根不是"不兼容"，别误报
        };
        let state = match runtime::app_state::active_preset(&root) {
            Ok(Some(s)) => s,
            _ => return Ok(true), // 没有在用预设 = 没有不兼容问题
        };
        Ok(match state.origin {
            runtime::state::ActiveOrigin::Preset => {
                let catalog = match runtime::load_released_catalog(&root) {
                    Ok(c) => c,
                    Err(_) => return Ok(true),
                };
                match catalog
                    .files
                    .iter()
                    .find(|f| f.file_name == state.file_name)
                {
                    Some(file) => match runtime::delivery::stored_bytes(&root, file) {
                        Some(bytes) => preset::read::read_preset_from_bytes(
                            String::from_utf8_lossy(&bytes).into_owned(),
                        )
                        .is_ok(),
                        None => true,
                    },
                    None => true,
                }
            }
            runtime::state::ActiveOrigin::Local => {
                let path = match state.path.as_deref() {
                    Some(p) => p,
                    None => return Ok(true),
                };
                match std::fs::read(path) {
                    Ok(bytes) => preset::read::read_preset_from_bytes(
                        String::from_utf8_lossy(&bytes).into_owned(),
                    )
                    .is_ok(),
                    Err(_) => true,
                }
            }
        })
    })
}

/// 「使用这一份」。**两条线共用这一个入口**（作者 2026-10-02 定的第七层）：
/// 交付预设文件与用户自己那份都是真的 Preset，**"只读"是文件归属的属性，
/// 不是"能不能被使用"的属性** —— 所以这里只有"按来源定位 + 各自的可信度判定"，
/// 没有两套 Preset 模型、也没有第二个写指针的口。
///
/// 全局唯一：产品规则定死了同一时刻只能有一份处于已应用状态，构造上就是"一个文件"。
///
/// 两条线各自的**入口闸**（都在盘上真的读一遍，不靠界面拦）：
///
/// ```text
/// cloud  目录里有这一份 + 盘上字节与目录登记逐字节一致（没下载 / 被改过 / 是旧版本 —— 都不许应用）
/// local      落点必须在 `presets-local/` 那一格里 + 盘上真有 + 能读成一份 TOML
///           （第九层的**文件级**检查；**不看 SHA** —— 用户自己改过是正常事，
///           能不能用看"现在还能不能读"，见 `runtime::local::read_preset_text`）
/// ```
#[tauri::command]
pub async fn apply_active_preset(
    app: AppHandle,
    file_name: String,
    origin: Option<runtime::state::ActiveOrigin>,
    path: Option<String>,
    content_id: Option<String>,
    op_id: Option<String>,
) -> Result<ActivePresetDto, AppError> {
    let dto = traced_op(
        "applyActivePreset",
        op_id,
        "preset.use",
        file_name.clone(),
        |_, op| {
            use runtime::state::ActiveOrigin;
            let root = internal_root(&app)?;
            let user = crate::fsx::paths::user_root(&app)?;
            let catalog = runtime::load_released_catalog(&root)?;

            let active_before = runtime::app_state::active_preset(&root)
                .ok()
                .flatten()
                .map(|p| p.file_name);
            op.stage(
                "before_state",
                Some(serde_json::json!({ "fileName": active_before })),
            );

            /*
             * ★ 这里**不记学习账**（2026-10-17 晚改口径）：作者的原话是「不是使用就增加，
             *   是后处理才加」—— 计数点在钩子那一趟（`hook.rs` 载入 IR 之后）。
             *   "应用了一份"只是把它设成当前预设，不等于拿它跑过后处理。
             *
             * 校验与落指针都在 `runtime::apply`（应用事务）里，这一层只做参数转换。
             */
            let target = match origin.unwrap_or_default() {
                ActiveOrigin::Preset => runtime::apply::ApplyTarget::Preset {
                    file_name: &file_name,
                },
                ActiveOrigin::Local => {
                    let rel = path.as_deref().ok_or_else(|| {
                        AppError::invalid_argument(messages::text("ui.ipc.catalog.075", &[]))
                    })?;
                    runtime::apply::ApplyTarget::Local {
                        file_name: &file_name,
                        rel,
                        content_id: content_id.as_deref(),
                    }
                }
            };
            let receipt = match runtime::apply::apply(&root, &user, &catalog, target) {
                Ok(r) => r,
                Err(e) => {
                    op.fail_with("preset_applied", &e);
                    return Err(e);
                }
            };
            op.stage(
                "preset_applied",
                Some(serde_json::json!({
                    "fileName": receipt.active.file_name.as_str(),
                    "shaAfter": receipt.active.sha256.as_str(),
                    "verified": receipt.verified,
                })),
            );

            let dto = active_dto(&root, &user, &catalog, receipt.active);
            op.stage(
                "result_after",
                Some(serde_json::json!({ "fileName": dto.file_name.as_str() })),
            );
            Ok(dto)
        },
    )?;
    /* AppState 的写命令成功 → 广播（docs/APP-STATE.md §3.5），订阅者据此刷新 */
    super::notify_app_state(&app);
    Ok(dto)
}

/// 撤销使用。幂等：本来就没在用也不报错
#[tauri::command]
pub async fn clear_active_preset(app: AppHandle) -> Result<(), AppError> {
    traced("clearActivePreset", |_| {
        let root = internal_root(&app)?;
        runtime::app_state::clear_active_preset(&root)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/* ---------- 检查 / 应用更新（两端共用契约的消费者侧） ---------- */

/// 给界面的更新检查结果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteUpdateDto {
    pub up_to_date: bool,
    pub local_revision: String,
    pub remote_revision: String,
    /// 本构建读不读得懂这一代远端目录（能力优先、版本兜底，见 `runtime::structure::can_read`）。
    /// ★ 与 `upToDate` 回答的是两件不同的事（"有没有更新" vs "读不读得懂"）。
    pub readable: bool,
}

/// 对远端目录检查更新：**清单从数据源来**（`<base>/catalog.json`），与文件本体同一个
/// 地址概念——不会出现"清单在这个源、文件在另一个源"的错位。比较逻辑见 [`runtime::update`]。
#[tauri::command]
pub async fn check_remote_update(app: AppHandle) -> Result<RemoteUpdateDto, AppError> {
    /* 「自动检查软件更新」挂在**成功**之后（A 方案）：拉目录本来就要联网，顺路多问一句
     * release.json。放在独立的阻塞任务里，不拖慢这次目录检查；失败/离线一律静默。
     * 不进启动 / 首屏路径（铁律 2）。见 runtime::update_check 的模块头。 */
    let notify_app = app.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("checkRemoteUpdate", |_| {
            let root = internal_root(&app)?;
            /* 联网功能关着 ⇒ 连目录都不问（见 runtime::online） */
            runtime::online::require(&root)?;
            let resolved = runtime::source::resolve_source(&root)?;
            let catalog_url = resolved.catalog_url()?;
            let bytes = runtime::net::get_catalog(&catalog_url)?;
            let remote = runtime::Catalog::parse(&bytes)?;
            let local = runtime::load_released_catalog(&root)?;
            let r = runtime::update::check(&local, &remote);
            Ok(RemoteUpdateDto {
                up_to_date: r.up_to_date,
                local_revision: r.local_revision,
                remote_revision: r.remote_revision,
                readable: r.readable,
            })
        })
    });
    let out: Result<RemoteUpdateDto, AppError> = task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.077", &[])).with_detail(e.to_string())
    })?;
    if out.is_ok() {
        let usage_app = notify_app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            runtime::update_check::maybe_check_after_catalog(&notify_app);
        });
        /* 匿名使用统计：一天最多报一次「今天用过」（见 runtime::usage_ping 的模块头）。
        与上面那趟同一个触发点 —— 拉目录本来就要联网，顺路；失败静默，不进启动路径。 */
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(root) = internal_root(&usage_app) {
                runtime::usage_ping::maybe_ping(&root);
            }
        });
    }
    out
}

/// 应用远端目录：旧目录归档（release 管道）、新目录生效。之后 Stale 文件照常出现在
/// 「有更新」里，用既有的下载管道拉新——更新没有第三条路径。
///
/// ★ **读不懂就不采用**：远端这一代结构本构建读不了时（[`runtime::structure::can_read`] 为假），
/// 这里返回 [`AppError::not_supported`]，**在 `release_bytes` 之前就退出** —— 不落盘、不归档、
/// 本机目录零改动。"不下载不使用"的落点就在这里（作者定的产品规则 B/C）。
#[tauri::command]
pub async fn apply_remote_update(app: AppHandle) -> Result<String, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("applyRemoteUpdate", |_| {
            let root = internal_root(&app)?;
            /* 联网功能关着 ⇒ 不换目录（见 runtime::online） */
            runtime::online::require(&root)?;
            let resolved = runtime::source::resolve_source(&root)?;
            let catalog_url = resolved.catalog_url()?;
            let bytes = runtime::net::get_catalog(&catalog_url)?;
            let remote = runtime::Catalog::parse(&bytes)?;

            /* 先判定再落盘：读不懂就整次拒绝，盘上那份目录一个字节都不动。
            message 只写用户能懂的话 —— 结构签名 / 最低版本这些词不许出现在这里（禁区） */
            if runtime::asset_resolver::gate_catalog(&remote).is_err() {
                return Err(AppError::not_supported(messages::text(
                    "ui.ipc.catalog.incompatible",
                    &[],
                ))
                .with_message_code("E_CATALOG_INCOMPATIBLE_001")
                .with_detail(format!(
                    "远端目录结构签名 {} 本构建读不了（minClient={:?}）",
                    remote.structure_signature, remote.min_client_version
                )));
            }

            /* ★ 换代顺序（规则③，2026-10-29）：**先入库 → 再换目录 → 最后换索引 / 清理**。
             *
             * 换目录会把旧交付面归档、并把目录里没有的 path 从索引里删掉。若某一版只在
             * `archive/` 里躺着、`content/` 里没有，换完就再没有"它曾经是哪一版"的记录。
             * 这里先把它补进内容仓库；补不进去就**停在旧目录**（宁可不换，也不让旧版丢）。 */
            let before = runtime::delivery_index::load(&root);
            runtime::content::ensure_referenced(&root, &before).map_err(|e| {
                AppError::io(messages::text("ui.runtime.content.508", &[]))
                    .with_detail(e.to_string())
            })?;

            let source_key = runtime::source::current_identity(&root)?
                .map(|id| id.key())
                .or_else(|| {
                    runtime::source_identity::parse_identity(&catalog_url).map(|id| id.key())
                })
                .unwrap_or_else(|| catalog_url.clone());
            let report = runtime::release::release_catalog_bytes(&root, &bytes, &source_key)?;

            /* 换代后顺带把 OTA 校准档表取回内容库；失败只警告、回落出厂份，不阻断换代。 */
            if let Ok(catalog) = runtime::load_released_catalog(&root) {
                fetch_calibration_table_ota(&root, &catalog);
            }

            /* 索引按新目录收口 / 来源记录已在 release_catalog_bytes 完成，随后按引用清理内容仓库。 */
            match runtime::content::gc(&root) {
                Ok(0) => {}
                Ok(n) => tracing::info!(removed = n, "换代后清理了没人引用的云端原文"),
                Err(e) => tracing::warn!("清理内容仓库失败：{e}"),
            }

            /* 目录换代广播：首页 / 校准页的 runtime catalog 与「打开模型」缓存对照实时重读 */
            crate::ipc::notify_preset_catalog(&app);
            Ok(report.summary())
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.catalog.079", &[])).with_detail(e.to_string())
    })?
}

/* ---------- 软件更新（`release.json`）—— 与预设数据**两条链** ---------- */

/// 当前客户端版本号（构建期 `CARGO_PKG_VERSION`，唯一真值）。
///
/// 设置页「软件更新」块要显示"当前版本 → 最新版本"，这是它拿"当前版本"的唯口子 ——
/// 版本号**不许在前端再写一遍**（那是第二处真值）。
#[tauri::command]
pub async fn get_app_version() -> Result<String, AppError> {
    Ok(runtime::structure::APP_VERSION.to_owned())
}

/// 当前客户端的运行身份：版本号 + 构建类型 + 构建指纹。
///
/// 版本号答「哪一版」，构建类型答「怎么装的」（`dev` / `installed` / `portable`），
/// 指纹答「哪次编译」。三格都由构建期写入，**不从安装路径或调试文件推断** ——
/// 绿色版与安装版曾靠 exe 旁边有没有 `app-data` 区分，那个判据只服务数据根选择。
#[tauri::command]
pub fn get_client_identity() -> Result<crate::runtime::client_identity::ClientIdentity, AppError> {
    Ok(crate::runtime::client_identity::describe())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_gate_admits_presets_and_rejects_fixed_assets() {
        let mut file = runtime::catalog::CatalogFile::new(
            runtime::catalog::kind::PRESET,
            "delivery/mkp/presets/A1.toml",
            "A1.toml",
        );
        assert!(ensure_text_asset(&file).is_ok());
        file.kind = runtime::catalog::kind::BBS_CONFIG.to_owned();
        assert!(ensure_text_asset(&file).is_ok());
        for kind in [
            runtime::catalog::kind::MODEL,
            runtime::catalog::kind::ICON,
            runtime::catalog::kind::GUIDE,
        ] {
            file.kind = kind.to_owned();
            let err = ensure_text_asset(&file).unwrap_err();
            assert!(err.message.contains("不是文本交付件"), "{err:?}");
        }
    }

    #[test]
    fn incompatible_catalog_is_refused_before_download() {
        let catalog = runtime::Catalog {
            structure_signature: "unknown-signature".to_owned(),
            ..runtime::Catalog::default()
        };
        let file = runtime::catalog::CatalogFile {
            kind: runtime::catalog::kind::PRESET.to_owned(),
            file_name: "A1.toml".to_owned(),
            path: "delivery/mkp/presets/A1.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "fast".to_owned(),
            sha256: None,
            size: None,
            ..Default::default()
        };
        let err = gate_catalog_file(&catalog, &file).unwrap_err();
        assert_eq!(
            err.message_code.as_deref(),
            Some("E_CATALOG_INCOMPATIBLE_001")
        );
    }

    #[test]
    fn release_sha_mismatch_blames_the_cloud_record_not_the_client() {
        let catalog = runtime::Catalog {
            structure_signature: String::new(),
            asset_releases: vec![runtime::catalog::AssetRelease {
                asset_kind: runtime::catalog::AssetKind::Mkp,
                asset_key: "A1/FAST".to_owned(),
                tag: "preset-v0.0.20.8".to_owned(),
                commit_sha: "abc".to_owned(),
                version: "0.0.20.8".to_owned(),
                sha256: "abc".to_owned(),
                published_at: "2026-12-14T00:00:00Z".to_owned(),
                status: runtime::catalog::ReleaseStatus::Active,
                base_client_version: None,
                compatibility: Some(runtime::catalog::Compatibility {
                    schema_version: 1,
                    required_capabilities: vec![],
                    client_version_hint: None,
                }),
                field_manifest: None,
                source_path: None,
                size: None,
                target_client_versions: vec![],
                content_kind: String::new(),
                required_fields: vec![],
                client_version_range: None,
                required_structure_signature: None,
            }],
            ..Default::default()
        };
        let file = runtime::catalog::CatalogFile {
            kind: runtime::catalog::kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("def".to_owned()),
            ..Default::default()
        };
        let err = gate_catalog_file(&catalog, &file).unwrap_err();
        assert_eq!(
            err.message_code.as_deref(),
            Some("E_CATALOG_RELEASE_MISMATCH_001")
        );
        assert!(!err.message.contains("不支持当前客户端"));
    }

    #[test]
    fn invalid_cloud_release_blames_the_cloud_data_not_the_client() {
        let catalog = runtime::Catalog {
            structure_signature: String::new(),
            asset_releases: vec![runtime::catalog::AssetRelease {
                asset_kind: runtime::catalog::AssetKind::Mkp,
                asset_key: "A1/FAST".to_owned(),
                tag: "preset-v0.0.20.8".to_owned(),
                commit_sha: "abc".to_owned(),
                version: "0.0.20.8".to_owned(),
                sha256: "abc".to_owned(),
                published_at: "2026-12-14T00:00:00Z".to_owned(),
                status: runtime::catalog::ReleaseStatus::Active,
                base_client_version: None,
                compatibility: None,
                field_manifest: None,
                source_path: None,
                size: None,
                target_client_versions: vec![],
                content_kind: String::new(),
                required_fields: vec![],
                client_version_range: None,
                required_structure_signature: None,
            }],
            ..Default::default()
        };
        let file = runtime::catalog::CatalogFile {
            kind: runtime::catalog::kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some("abc".to_owned()),
            ..Default::default()
        };
        let err = gate_catalog_file(&catalog, &file).unwrap_err();
        assert_eq!(
            err.message_code.as_deref(),
            Some("E_CATALOG_RELEASE_UNAVAILABLE_001")
        );
        assert!(!err.message.contains("不支持当前客户端"));
        /* 报错点名对象：MKP 预设 / 切片器配置不能混；只放类型词，不放长文件名 */
        assert!(err.message.contains("MKP 预设"), "{}", err.message);
        assert!(!err.message.contains("A1-fast.toml"), "{}", err.message);
        assert!(
            err.message.len() < 40,
            "报错太长，通知卡装不下：{}",
            err.message
        );
    }

    #[test]
    fn fixed_assets_skip_the_release_index_gate() {
        let catalog = runtime::Catalog {
            structure_signature: String::new(),
            asset_releases: vec![runtime::catalog::AssetRelease {
                asset_kind: runtime::catalog::AssetKind::Mkp,
                asset_key: "A1/FAST".to_owned(),
                tag: "preset-v0.0.20.8".to_owned(),
                commit_sha: "abc".to_owned(),
                version: "0.0.20.8".to_owned(),
                sha256: "abc".to_owned(),
                published_at: "2026-12-14T00:00:00Z".to_owned(),
                status: runtime::catalog::ReleaseStatus::Active,
                base_client_version: None,
                compatibility: None,
                field_manifest: None,
                source_path: None,
                size: None,
                target_client_versions: vec![],
                content_kind: String::new(),
                required_fields: vec![],
                client_version_range: None,
                required_structure_signature: None,
            }],
            ..Default::default()
        };
        for kind in [
            runtime::catalog::kind::MODEL,
            runtime::catalog::kind::ICON,
            runtime::catalog::kind::GUIDE,
        ] {
            let file = runtime::catalog::CatalogFile {
                kind: kind.to_owned(),
                file_name: format!("fixed-{kind}"),
                path: format!("assets/{kind}/fixed"),
                sha256: Some("abc".to_owned()),
                size: Some(3),
                ..Default::default()
            };
            assert!(
                gate_catalog_file(&catalog, &file).is_ok(),
                "{kind} 不该被发布索引拦住"
            );
        }
    }

    #[test]
    fn physical_lock_key_is_exclusive_by_actual_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        /* 同一物理落点：不同"入口语义"也必须互斥（锁键只看落点） */
        let first = enter_path_guards(&[(root, "delivery/A1.toml")]).expect("第一次占位成功");
        assert!(
            enter_path_guards(&[(root, "delivery/A1.toml")]).is_none(),
            "同落点在途必须挡住"
        );
        /* 不同物理落点可并发 */
        assert!(enter_path_guards(&[(root, "delivery/B1.toml")]).is_some());
        /* `.` 规范化后是同一落点 ⇒ 同一把锁 */
        assert!(enter_path_guards(&[(root, "delivery/./A1.toml")]).is_none());
        drop(first);
        assert!(
            enter_path_guards(&[(root, "delivery/A1.toml")]).is_some(),
            "释放后可再进"
        );
    }

    #[test]
    fn multi_target_lock_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let held = enter_path_guards(&[(root, "delivery/b.toml")]).unwrap();
        /* 批量里含被占的 b ⇒ 整批 None，且 a 不留残留 */
        assert!(
            enter_path_guards(&[(root, "delivery/a.toml"), (root, "delivery/b.toml"),]).is_none()
        );
        assert!(
            enter_path_guards(&[(root, "delivery/a.toml")]).is_some(),
            "a 未被半占"
        );
        drop(held);
    }

    #[test]
    fn symlinked_roots_same_physical_dir_share_the_lock() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let dir = tempfile::tempdir().unwrap();
            let real = dir.path().join("real");
            let link = dir.path().join("link");
            std::fs::create_dir_all(&real).unwrap();
            symlink(&real, &link).unwrap();
            /* 两个不同 root 经符号链接指向同一真实目录 ⇒ 物理落点同键 */
            let first = enter_path_guards(&[(&real, "A1.toml")]).unwrap();
            assert!(
                enter_path_guards(&[(&link, "A1.toml")]).is_none(),
                "符号链接同落点必须互斥"
            );
            drop(first);
        }
    }

    #[test]
    fn multi_target_order_does_not_deadlock() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        /* 两个线程以相反顺序请求，排序占锁下都能拿到（无死锁） */
        let h1 = {
            let root = root.to_path_buf();
            std::thread::spawn(move || {
                enter_path_guards(&[
                    (root.as_path(), "delivery/x.toml"),
                    (root.as_path(), "delivery/y.toml"),
                ])
                .is_some()
            })
        };
        let h2 = {
            let root = root.to_path_buf();
            std::thread::spawn(move || {
                enter_path_guards(&[
                    (root.as_path(), "delivery/y.toml"),
                    (root.as_path(), "delivery/x.toml"),
                ])
                .is_some()
            })
        };
        /* 关键是不死锁（两个线程都能 join 返回），并发下其中一个短暂冲突返回 None 是正确行为 */
        let a = h1.join().unwrap();
        let b = h2.join().unwrap();
        assert!(a || b, "至少一方应拿到锁");
    }

    #[test]
    fn a_file_with_own_attribution_forces_a_rename_on_download() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("A1.toml");
        let body = "# machine: test\n# variant: test\n[toolhead]\noffset_x = -1\n";
        crate::fsx::atomic::atomic_write(&target, body.as_bytes()).unwrap();
        assert!(
            !occupied_by_own_attribution(&target),
            "没改过归属的同名文件走原来的撞名问框"
        );

        let marked = preset::provenance::mark_own_attribution(body, Some("A1_MINI"), Some("FAST"));
        crate::fsx::atomic::atomic_write(&target, marked.as_bytes()).unwrap();
        assert!(
            occupied_by_own_attribution(&target),
            "改过归属的同名文件必须直接走另存，不许覆盖"
        );
    }

    #[test]
    fn local_is_current_version_reads_the_source_record_not_the_body() {
        let dir = std::env::temp_dir().join(format!(
            "mkpse-idempotent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("A1.toml");
        let sha = "abc123";
        let text = format!(
            "# A1\n[x]\ny = 1\n\n[mkp_source]\nschema = 1\n\
             [[mkp_source.history]]\nkind = \"download\"\nsha256 = \"{sha}\"\n"
        );
        crate::fsx::atomic::atomic_write(&target, text.as_bytes()).unwrap();

        assert!(local_is_current_version(&target, Some(sha)));
        assert!(!local_is_current_version(&target, Some("other")));
        assert!(!local_is_current_version(&target, None));
        /* 没有来源记录的普通文件不算当前版 */
        let plain = dir.join("plain.toml");
        crate::fsx::atomic::atomic_write(&plain, b"[x]\ny = 1\n").unwrap();
        assert!(!local_is_current_version(&plain, Some(sha)));
        /* 文件不存在也不算 */
        assert!(!local_is_current_version(
            &dir.join("missing.toml"),
            Some(sha)
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    /// development-only release 不自带范围：下载仍冻结目录规则派生的完整快照。
    #[test]
    fn development_release_freezes_catalog_rule_snapshot() {
        use runtime::catalog::{
            AssetKind, CatalogFile, Compatibility, CompatibilityRule, ReleaseStatus,
        };
        use runtime::download_records::{declaration_hash, DeclaredFrom};

        let rule = CompatibilityRule {
            signature: "dev-sig".to_owned(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: vec![],
            min_client: "0.0.6".to_owned(),
            max_client_exclusive: Some("0.0.21".to_owned()),
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        };
        let catalog = runtime::Catalog {
            structure_signature: "dev-sig".to_owned(),
            compatibility_rules: vec![rule],
            ..Default::default()
        };
        let release = runtime::catalog::AssetRelease {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI/FAST261111".to_owned(),
            tag: "dev-preset-v0.0.20.6".to_owned(),
            commit_sha: "dev-rev-abc".to_owned(),
            version: "0.0.20.6".to_owned(),
            sha256: "sha".to_owned(),
            published_at: "2026-12-15T08:53:43.423Z".to_owned(),
            status: ReleaseStatus::Active,
            base_client_version: Some("0.0.20".to_owned()),
            compatibility: Some(Compatibility {
                schema_version: 2,
                required_capabilities: vec![],
                client_version_hint: Some("0.0.20".to_owned()),
            }),
            field_manifest: None,
            source_path: Some("delivery/mkp/presets/A1_MINI-fast261111.toml".to_owned()),
            size: None,
            target_client_versions: vec![],
            content_kind: "unchanged".to_owned(),
            required_fields: vec![],
            client_version_range: None,
            required_structure_signature: None,
        };
        let mut file = CatalogFile::new(
            runtime::catalog::kind::PRESET,
            "delivery/mkp/presets/A1_MINI-fast261111.toml",
            "A1_MINI-fast261111.toml",
        );
        file.machine_id = "A1_MINI".to_owned();
        file.version_id = "FAST261111".to_owned();

        let record = download_record_for(
            &catalog,
            &file,
            Some(&release),
            "presets-local/feat/A1_MINI-fast261111.toml",
            None,
            Some(&release.published_at),
            "sha",
            "preset",
        );
        /* 新下载流水不再冻结兼容快照：快照归身份当前版本属性（精确发布声明） */
        assert!(record.compatibility.is_none());
        let snap = runtime::compat::snapshot_of(&catalog, &release);
        assert_eq!(snap.declared_from, DeclaredFrom::CatalogRule);
        assert_eq!(snap.schema_version, Some(2));
        assert_eq!(snap.min_client.as_deref(), Some("0.0.6"));
        assert_eq!(snap.max_client_exclusive.as_deref(), Some("0.0.21"));
        assert_eq!(snap.signature.as_deref(), Some("dev-sig"));
        assert!(!snap.contract_hash.is_empty());
        assert_eq!(snap.contract_hash, declaration_hash(&snap));
    }
}

#[cfg(test)]
mod history_force_tests {
    use super::*;
    use runtime::catalog::AssetKind;

    /// 历史弹窗强制下载：点名旧版时直接按版本选发布，不跑兼容闸。
    /// `targetClientVersions` 不含当前客户端也照样选中（界面只是把它标红）。
    #[test]
    fn history_force_download_selects_a_release_outside_the_client_range() {
        let file = runtime::catalog::CatalogFile {
            kind: "mkp_preset".to_owned(),
            file_name: "A1-standard.toml".to_owned(),
            path: "delivery/mkp/presets/A1-standard.toml".to_owned(),
            remote_path: None,
            remote_root: None,
            machine_id: "A1".to_owned(),
            version_id: "STANDARD".to_owned(),
            sha256: Some("current".to_owned()),
            size: None,
        };
        let mut old = runtime::asset_release::make_release(
            AssetKind::Mkp,
            "A1/STANDARD",
            "0.0.20.7",
            "test-preset-v0.0.20.7",
            "c",
            "old-sha",
            "2026-12-14T14:31:00Z",
            None,
            None,
        );
        old.target_client_versions = vec!["0.0.20-preview.6".to_owned()];
        old.source_path = Some("delivery/mkp/presets/history/v7/A1-standard.toml".to_owned());

        let mut current = runtime::asset_release::make_release(
            AssetKind::Mkp,
            "A1/STANDARD",
            "0.0.20.8",
            "test-preset-v0.0.20.8",
            "c",
            "current-sha",
            "2026-12-14T14:32:00Z",
            None,
            None,
        );
        current.target_client_versions = vec!["0.0.20-preview.8".to_owned()];

        let catalog = runtime::Catalog {
            asset_releases: vec![old.clone(), current],
            files: vec![file.clone()],
            ..Default::default()
        };

        /* 当前客户端是 preview.8：旧版声明不含它，强制下载仍选中旧版 */
        let picked = release_for_history(&catalog, &file, "A1/STANDARD", Some("0.0.20.7"))
            .unwrap()
            .expect("历史版本要能按版本号点名取回");
        assert_eq!(picked.version, "0.0.20.7");
        assert_eq!(
            picked.target_client_versions,
            vec!["0.0.20-preview.6".to_owned()],
            "不兼容只标红，不在下载路径上拦"
        );
        assert_eq!(
            picked.source_path.as_deref(),
            Some("delivery/mkp/presets/history/v7/A1-standard.toml")
        );
        /* 点名的版本不存在 ⇒ 不猜一个旧版 */
        assert!(
            release_for_history(&catalog, &file, "A1/STANDARD", Some("9.9.9"))
                .ok()
                .flatten()
                .is_none()
        );
    }
}

#[cfg(test)]
mod delivery_cache_tests {
    use super::delivery_cache_is_usable;
    use crate::runtime::catalog::{kind, CatalogFile};
    use crate::runtime::{content, delivery_index};

    fn file(sha: &str, size: u64) -> CatalogFile {
        CatalogFile {
            kind: kind::PRESET.to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: "FAST".to_owned(),
            sha256: Some(sha.to_owned()),
            size: Some(size),
            ..Default::default()
        }
    }

    #[test]
    fn reusable_only_when_delivery_index_and_content_match_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let text = "[toolhead]\noffset_x = 1.0\n";
        let sha = crate::runtime::download_tx::hex_sha256(text.as_bytes());
        content::ensure(root, &sha, text.as_bytes()).unwrap();
        delivery_index::record_content(
            root,
            kind::PRESET,
            "delivery/mkp/presets/A1-fast.toml",
            &sha,
            Some(text.len() as u64),
        )
        .unwrap();
        let good = file(&sha, text.len() as u64);
        assert!(delivery_cache_is_usable(root, &good));

        /* 目录期望值变了（缓存不是当前版）或大小对不上 ⇒ 不复用，走网络 */
        assert!(!delivery_cache_is_usable(
            root,
            &file("other", text.len() as u64)
        ));
        assert!(!delivery_cache_is_usable(
            root,
            &file(&sha, text.len() as u64 + 1)
        ));

        /* 内容文件丢失 ⇒ 不复用 */
        std::fs::remove_file(content::content_path(root, &sha)).unwrap();
        assert!(!delivery_cache_is_usable(root, &good));
    }
}

#[cfg(test)]
mod download_state_regression_tests {
    use super::*;
    use crate::runtime::catalog::{kind, AssetKind, Catalog, CatalogFile, ReleaseStatus};
    use crate::runtime::identity;

    #[test]
    fn fresh_download_writes_complete_tail_and_derives_current_state() {
        let body = "[toolhead]\noffset_x = 1.0\n";
        let sha = runtime::download_tx::hex_sha256(body.as_bytes());
        let catalog = Catalog {
            catalog_schema: runtime::catalog::CATALOG_SCHEMA,
            revision: "rev-branch".to_owned(),
            catalog_id: Some("support-ease".to_owned()),
            published_at: Some("2026-12-18T00:00:00Z".to_owned()),
            source_channel: Some("official".to_owned()),
            files: vec![CatalogFile {
                kind: kind::PRESET.to_owned(),
                file_name: "A1-fast.toml".to_owned(),
                path: "delivery/mkp/presets/A1-fast.toml".to_owned(),
                machine_id: "A1".to_owned(),
                version_id: "FAST".to_owned(),
                sha256: Some(sha.clone()),
                size: Some(body.len() as u64),
                ..Default::default()
            }],
            asset_releases: vec![runtime::catalog::AssetRelease {
                asset_kind: AssetKind::Mkp,
                asset_key: "A1/FAST".to_owned(),
                tag: "preset-v0.0.20.8".to_owned(),
                commit_sha: "commit".to_owned(),
                version: "0.0.20.8".to_owned(),
                sha256: sha.clone(),
                published_at: "2026-12-18T00:00:00Z".to_owned(),
                status: ReleaseStatus::Active,
                compatibility: None,
                base_client_version: None,
                field_manifest: None,
                source_path: None,
                size: None,
                target_client_versions: vec![],
                content_kind: String::new(),
                required_fields: vec![],
                client_version_range: None,
                required_structure_signature: None,
            }],
            ..Default::default()
        };
        let file = &catalog.files[0];
        let release = &catalog.asset_releases[0];
        let source = runtime::source_identity::SourceIdentity {
            platform: "github".to_owned(),
            repo: "o/r".to_owned(),
            git_ref: "main".to_owned(),
        };
        let line = runtime::local::CatalogLine::of(&catalog).unwrap();
        let stamp = runtime::source_ledger::CatalogStamp {
            catalog_id: catalog.catalog_id.as_deref(),
            release_tag: Some(release.tag.as_str()),
            release_version: Some(release.version.as_str()),
            source_channel: catalog.source_channel.as_deref(),
            client_version: Some(runtime::structure::APP_VERSION),
            build_fingerprint: None,
            matched_release_version: Some(release.version.as_str()),
            fallback_from_version: None,
            fallback_reason: None,
            revision: &catalog.revision,
            published_at: Some(release.published_at.as_str()),
        };
        let record = download_record_for(
            &catalog,
            file,
            Some(release),
            "presets-local/A1/FAST/main/A1-fast.toml",
            Some(&source),
            Some(&release.published_at),
            &sha,
            "preset",
        );
        let ctx = runtime::release_context::ReleaseContext::resolve(
            &catalog,
            Some(&line),
            Some(release),
            file,
            Some(&source),
            Some(download_stamp_of(&record)),
            body,
        );
        let _ = stamp;
        assert!(ctx.is_complete(), "{:?}", ctx.missing_fields());
        let rendered = ctx.render(body, &file.path);
        let tail = runtime::provenance::parse(&rendered).unwrap();
        let version = tail.latest_version().unwrap();
        assert_eq!(version.asset_key.as_deref(), Some("A1/FAST"));
        assert_eq!(version.release_tag.as_deref(), Some("preset-v0.0.20.8"));
        assert_eq!(version.release_version.as_deref(), Some("0.0.20.8"));
        assert_eq!(version.catalog.as_deref(), Some("support-ease"));
        assert!(version.asset_kind.is_some());
        assert!(version.content_digest.is_some());

        let layout = runtime::branch_dir::track_layout_dir("A1", "FAST", "main").unwrap();
        let rel = format!("{}/{layout}/A1-fast.toml", crate::fsx::paths::LOCAL_DIR);
        let mut store = Vec::new();
        identity::ensure_for_file(
            &mut store,
            &catalog,
            &rel,
            "A1-fast.toml",
            Some(&tail),
            None,
            1,
        );
        assert_eq!(
            runtime::preset_legacy::detect(store.first(), Some(&tail), &rel, "A1-fast.toml"),
            None,
            "刚下载的完整件不能判成旧版来源不完整"
        );
        let content = preset::PresetCompat::Compatible;
        let state =
            runtime::preset_state::derive_preset_state(&runtime::preset_state::PresetStateInput {
                identities: &store,
                path: &rel,
                file_name: "A1-fast.toml",
                tail: Some(&tail),
                content_id_hint: None,
                content: &content,
                catalog: &catalog,
                cloud: Some(&source),
                space: crate::runtime::data_space::SPACE,
                record: None,
                provenance: None,
                repairs: vec![],
                copies_follow: false,
            });
        assert_eq!(
            state.status,
            runtime::preset_state::PresetStatus::Current,
            "刚下载后应立即是当前版本"
        );
        assert_eq!(
            state.primary_action,
            runtime::preset_state::PresetAction::None
        );
        assert_eq!(state.local_version.as_deref(), Some("0.0.20.8"));
        assert!(!state.legacy);
    }
}
