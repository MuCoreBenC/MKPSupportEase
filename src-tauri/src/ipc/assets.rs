//! 引导图的读取口：按资产 id 查目录、按 SHA 命中本机缓存，未命中才走网络。
//!
//! 这里只处理 `type = 'guide'` 且进交付面的资产。完整 URL 不写在台账、也不由前端拼：
//! 远端地址只从 [`runtime::resolver::SourceResolver`] 来，网络只走 [`runtime::net`]。
//! 图片字节不进预设下载区、不写来源账、不参与版本判定 —— 它只是一张图。

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use postprocess::diag::messages;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::AppHandle;

use crate::error::AppError;
use crate::fsx::paths::internal_root;
use crate::presetdata::AssetKind;
use crate::runtime::{self, catalog::Catalog};

use super::catalog::DownloadTick;
use super::traced;

static LOADING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn loading() -> &'static Mutex<HashSet<String>> {
    LOADING.get_or_init(|| Mutex::new(HashSet::new()))
}

struct LoadGuard {
    key: String,
}

impl Drop for LoadGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = loading().lock() {
            set.remove(&self.key);
        }
    }
}

fn enter_load(sha: &str) -> Option<LoadGuard> {
    let mut set = loading().lock().ok()?;
    if !set.insert(sha.to_owned()) {
        return None;
    }
    drop(set);
    Some(LoadGuard {
        key: sha.to_owned(),
    })
}

/// 一张引导图当前能显示什么。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetState {
    pub asset_id: String,
    pub file_name: String,
    /// 目录里当前这一版的 SHA（随包老目录可能没有）
    pub sha256: Option<String>,
    /// 当前这一版本机字节（命中缓存才有）
    pub data_url: Option<String>,
    /// 首次加载时铺底的模糊图（目录里没有就是 `null`）
    pub lqip: Option<String>,
    /// 新图取不到时兜底的上一张：sha 与字节都给，界面自己决定要不要显示
    pub stale_sha: Option<String>,
    pub stale_data_url: Option<String>,
    /// 随包老图走本地 `/assets/`；新目录里这一格恒 `null`
    pub bundled_url: Option<String>,
}

fn guide_entry<'a>(
    catalog: &'a Catalog,
    asset_id: &str,
) -> Result<
    (
        &'a crate::presetdata::Asset,
        Option<&'a runtime::catalog::CatalogFile>,
    ),
    AppError,
> {
    let asset = catalog.asset(asset_id).ok_or_else(|| {
        AppError::not_found(messages::text(
            "ui.ipc.assets.not_registered",
            &[("asset_id", asset_id)],
        ))
        .with_message_code("E_ASSET_NOT_REGISTERED_001")
    })?;
    if asset.kind != AssetKind::Guide {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.assets.not_guide",
            &[("asset_id", asset_id)],
        ))
        .with_message_code("E_ASSET_NOT_GUIDE_001"));
    }
    let Some(dest) = runtime::catalog::dest_of_asset(asset) else {
        return Ok((asset, None));
    };
    let file = catalog
        .files
        .iter()
        .find(|f| f.kind == runtime::catalog::kind::GUIDE && f.path == dest);
    Ok((asset, file))
}

fn file_name_of(catalog: &Catalog, asset_id: &str) -> String {
    catalog
        .asset(asset_id)
        .and_then(|a| std::path::Path::new(&a.path).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn state_of(
    root: &std::path::Path,
    catalog: &Catalog,
    asset_id: &str,
) -> Result<AssetState, AppError> {
    let (asset, file) = guide_entry(catalog, asset_id)?;
    let file_name = file_name_of(catalog, asset_id);
    let sha = file.and_then(|f| f.sha256.clone());
    let data_url = sha
        .as_deref()
        .and_then(|s| runtime::asset_cache::get(root, s))
        .map(|bytes| runtime::asset_cache::data_url(&bytes, &file_name));
    let stale_sha = runtime::asset_cache::last_good_sha(root, asset_id);
    let stale_data_url = stale_sha
        .as_deref()
        .and_then(|s| runtime::asset_cache::get(root, s))
        .map(|bytes| runtime::asset_cache::data_url(&bytes, &file_name));
    let bundled_url = if asset.delivery == crate::presetdata::assets::Delivery::Bundled {
        Some(format!("/assets/{}", asset.path))
    } else {
        None
    };
    Ok(AssetState {
        asset_id: asset_id.to_owned(),
        file_name,
        sha256: sha,
        data_url,
        lqip: catalog.asset_lqip.get(asset_id).cloned(),
        stale_sha,
        stale_data_url,
        bundled_url,
    })
}

/// 本机已知状态。**零网络**：命中缓存直接给字节；没命中只给 LQIP。
#[tauri::command]
pub fn get_asset_state(app: AppHandle, asset_id: String) -> Result<AssetState, AppError> {
    traced("getAssetState", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::catalog_for_ui(&root)?;
        state_of(&root, &catalog, &asset_id)
    })
}

/// 取一张引导图：缓存命中直接回；未命中才解析远端地址、取字节、校验、入缓存。
#[tauri::command]
pub async fn load_guide_asset(
    app: AppHandle,
    asset_id: String,
    on_tick: Channel<DownloadTick>,
) -> Result<AssetState, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("loadGuideAsset", |_| {
            let root = internal_root(&app)?;
            let catalog = runtime::catalog_for_ui(&root)?;
            let (_, file) = guide_entry(&catalog, &asset_id)?;
            let file = file.ok_or_else(|| {
                AppError::not_found(messages::text("ui.ipc.assets.no_hash", &[]))
                    .with_message_code("E_ASSET_NO_PAYLOAD_001")
            })?;
            let sha = file.expected_sha().ok_or_else(|| {
                AppError::not_found(messages::text("ui.ipc.assets.no_hash", &[]))
                    .with_message_code("E_ASSET_NO_HASH_001")
            })?;

            if runtime::asset_cache::get(&root, sha).is_some() {
                runtime::asset_cache::mark(&root, &asset_id, sha)?;
                return state_of(&root, &catalog, &asset_id);
            }

            let _guard = enter_load(sha).ok_or_else(|| {
                AppError::invalid_argument(messages::text("ui.ipc.assets.busy", &[]))
                    .with_message_code("E_ASSET_LOAD_BUSY_001")
            })?;

            runtime::online::require(&root)?;
            let resolved = runtime::source::resolve_source(&root)?;
            let url = resolved
                .resolver
                .resolve(runtime::resolver::ResourceRef::Entry(file))?
                .remote_or("这张引导图")?;
            let forward = |tick: &runtime::net::Tick| {
                if let Err(e) = on_tick.send(DownloadTick {
                    stage: tick.stage.as_str().to_owned(),
                    file_name: tick.file_name.clone(),
                    received: tick.received,
                    total: tick.total,
                    message: None,
                }) {
                    tracing::debug!("取图进度送不出去（没人听了？）：{e}");
                }
            };
            let plan = runtime::net::GetPlan {
                file_name: &file.file_name,
                expect_size: file.expected_size(),
                ..runtime::net::GetPlan::new(&file.file_name)
            };
            let bytes = runtime::net::get_bytes(&url, &plan, &forward).map_err(|e| {
                e.with_message_code("E_ASSET_FETCH_001")
                    .with_detail(format!("assetId={asset_id}; sha={sha}"))
            })?;
            runtime::asset_cache::put(&root, sha, &bytes)?;
            runtime::asset_cache::mark(&root, &asset_id, sha)?;
            state_of(&root, &catalog, &asset_id)
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.assets.fetch_failed", &[]))
            .with_detail(e.to_string())
    })?
}
