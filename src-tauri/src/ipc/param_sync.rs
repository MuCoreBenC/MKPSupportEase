//! **逐参数「云端更新」的两条命令**：读三方账 / 把采用·保持的决定落下去。
//!
//! # 它兑现的产品规则
//!
//! 用户世界里只有**一份自己的预设**（`presets-local/…`）；云端那一版默认值住在
//! 隐藏 baseline 里（[`crate::runtime::baseline`]，用户看不见它）。于是：
//!
//! ```text
//! 读（get_preset_param_sync）    我这份文件 / 云端旧值（baseline） / 云端当前值（目录那一版）
//! 写（apply_preset_param_decisions）
//!     采用(adopt)  把我那份文件里这一项写成云端新值 + 水位推到当前版
//!     保持(hold)   我那份文件这一项还是我原来的值   + 水位推到当前版
//! ```
//!
//! # 写 = **以云端当前版为底重写这一份**（2026-10-20）
//!
//! 「处理云端更新」这件事要带走的不止是那几项值：**云端新版改过的注释、
//! 换过的时间戳、新增的字段**都要跟着进来，否则"注释级变更"会永远挂着
//! 「有新版」（来源记录摘要比的是全文）。所以写那一趟的形状是：
//!
//! ```text
//!   骨架 = 云端当前版正文（注释 / 时间戳 / 新字段都在里面）
//!   值    采用(adopt) → 云端新值；其余 → **我这份文件里现在写着的值**（一个不许被顶掉）
//!   来源记录  换成云端当前版：based_on / based_on_sha256 / based_on_release_time
//!         （后者写的是目录 `publishedAt`，不是文件头；新产物没有 `# release_time`）
//! ```
//!
//! 于是 **0 项也是一次真写**（"自动应用 0 项"）：值一个不动，注释 / 时间戳 /
//! 新字段 / 来源记录跟着新版走 —— 点「更新」之后「有新版」自然消失。
//!
//! 「水位」= [`crate::runtime::app_state`] 里的逐参数决定账。它是
//! 「这一项我处理到哪一版了」的唯一记录 —— 云端连着发几版也不需要在本地存历史
//! （比对的是「我处理到的那一版 → 当前版」，见 [`crate::runtime::param_sync`]）。
//!
//! # 边界（与 [`super::preset_params`] 同一条）
//!
//! - **只认 `presets-local/`**（[`crate::runtime::local`] 的前缀 + 防穿越两道闸）：
//!   baseline 与云端当前版**永远不被写**；
//! - **结构保真**：采用走 [`crate::presetdata::params::apply_param_edits`] ——
//!   注释 / 键序 / 多行字面量 / 行尾一个字节不动；任何一项失败**整批不落**；
//! - **不碰草稿、不碰使用中指针**：这一层只管"这一项写什么"与"水位推到哪一版"。
//!
//! # 云端当前版的字节：只在本机找，除非明确要求取回来
//!
//! `fetch_missing` 是调用方给的开关：只有用户**明确要取回云端字节**（点「更新」/
//! 「选择要更新的参数」）才传 `true`；打开一份预设、列表页那种一屏几十行的读一律
//! `false` —— 铁律是**启动零网络**，读命令不许偷偷发请求。
//! 跨分支闸也只认 `true`：只读三方账不拦，真正取字节 / 落决定才拦。

use postprocess::diag::messages;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::AppHandle;

use crate::error::AppError;
use crate::fsx::paths::{internal_root, user_root};
use crate::ipc::traced_op;
use crate::obs::op::OpTrace;
use crate::presetdata::params as param_alg;
use crate::presetdata::patch::FieldEdit;
use crate::presetdata::registry::{ParamDef, UiComponent};
use crate::runtime;
use crate::runtime::app_state::{ParamDecision, ParamDecisionKind, ParamOrigin};
use crate::runtime::catalog::{hex, Catalog, CatalogFile};
use crate::runtime::identity::{
    PresetUpdateAddedField, PresetUpdateChoice, PresetUpdateDetail, PresetUpdateItem,
    PresetUpdateNoteComment, PresetUpdateNotes,
};
use crate::runtime::param_sync::{self, SyncInput};
use preset::model::{SourceProvenance, SourceRef};

/// 一个参数上的四方账（前端那一份形状；`None` = 这一格没有值，不是空串）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSyncEntryDto {
    pub key: String,
    /// 我这份文件里现在写着的值
    pub local: Option<String>,
    /// 云端旧值（我上次处理到的那一版）
    pub baseline_old: Option<String>,
    /// 云端当前最新值
    pub cloud_new: Option<String>,
    /// 云端改过这一项、而我还没处理
    pub pending: bool,
    /// 云端改了它、**我也改过它**，两边的值还不一样 —— 更新时必须让用户选
    pub conflict: bool,
    /// 我已经对当前云端版处理过这一项：`adopt` / `hold`
    pub decided: Option<&'static str>,
    /// **上次云端值**（2026-10-31 的滚动记录）：界面那个「上次云端」用它，
    /// 不被采用/保持推进。`None` = 还没记过（旧档 / 从没改过）⇒ 界面退回 `baselineOld`。
    pub origin: Option<String>,
}

/// 「说明与字段」变化里的一条注释改动。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSyncCommentDto {
    pub key: String,
    pub before: String,
    pub after: String,
}

/// 「说明与字段」这一类变化：注释改动 + 新增字段（无变化时整个字段为 `None`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetParamSyncNotesDto {
    pub comments: Vec<ParamSyncCommentDto>,
    pub added_fields: Vec<String>,
}

/// 一份用户预设的「云端更新」总账。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetParamSyncDto {
    /// 相对用户根的路径（`presets-local/A1-fast.toml`）
    pub path: String,
    pub file_name: String,
    /// 这份预设自己的归属（文件头 `# machine:` / `# variant:` 归一化后的；认不出是 `null`）
    pub machine_id: Option<String>,
    pub version_id: Option<String>,
    /// 云端那一份的文件名（`A1-fast.toml`）。认不出 ⇒ `null`（那就比不出云端更新）
    pub cloud_file_name: Option<String>,
    /// 云端当前版的正文摘要（**界面不显示**，它只是"是哪一版"的身份）
    pub current_sha256: Option<String>,
    /// 「我这份当初基于的那一版」发布时刻：来源记录里有就用（用户接受某一版时写的是
    /// 目录 `publishedAt`），否则取来路账（下载那一刻定格）。都没有 ⇒ `None`。
    pub based_on_release_time: Option<String>,
    /// 「我这份当初基于的那一版」预设版本号（`0.0.20.7`）：来源记录履历最后一条的
    /// `release_version`。没记 / 旧记录 ⇒ `None`（不拿时间或客户端版本顶）。
    pub based_on_release_version: Option<String>,
    /// 「云端当前这一版」的发布时刻 = 当前目录的 `catalog.publishedAt`。
    /// 认不出云端文件 ⇒ `None`。
    pub current_release_time: Option<String>,
    /// 「云端当前这一版」的预设版本号（目录 asset release 的 `version`，如 `0.0.20.8`）。
    /// 认不出云端文件 / 没有发布条目 ⇒ `None`。
    pub current_release_version: Option<String>,
    /// 云端当前版的字节**在本机可用**（读得到就能逐项比）
    pub cloud_ready: bool,
    /// 用户改过机型 / 版本 ⇒ 永久脱离：不给逐项采用入口，也不比较
    pub own_attribution: bool,
    /// 云端换版了：当前版与我这份来源记录里那一版不是同一份
    pub version_advanced: bool,
    /// 待处理条数（= `entries` 里 `pending` 的个数）
    pub pending_count: usize,
    pub entries: Vec<ParamSyncEntryDto>,
    /// 「说明与字段」的变化明细（注释改动 / 新增字段）；没有或算不出时 `None`
    pub notes: Option<PresetParamSyncNotesDto>,
}

/// 前端在「去选择」时看到的这一项快照：落盘后本地值/冲突可能已随草稿变掉，
/// 历史详情要展示的是用户做决定那一刻的本地值与冲突分组。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamDecisionSnapshotDto {
    #[serde(default)]
    pub local: Option<String>,
    #[serde(default)]
    pub conflict: bool,
}

/// 一条要落下去的决定。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamDecisionDto {
    pub param_key: String,
    /// `adopt` = 采用云端新值；`hold` = 保持本地值
    pub kind: String,
    /// 可选：决定作出前的本地值与冲突标记（旧调用方不传则退回后端当前账）
    #[serde(default)]
    pub snapshot: Option<ParamDecisionSnapshotDto>,
}

/// 某一份用户预设现在是什么情况：逐项三方账 + 待处理条数。
///
/// ★ `null`（2026-10-20）：**这一份不认云端** —— 它是复制出来的那一份，而开关
/// 「复制出来的也跟着云端更新」关着（出厂档）。界面据此**整段「云端更新」都不画**
/// （不是"零项待处理"：那会让用户以为云端这一版没动过任何一项）。
/// 判据与身份账本那一道闸同源（出处账 + 同一格开关），两处不许各说一套。
#[tauri::command]
pub async fn get_preset_param_sync(
    app: AppHandle,
    path: String,
    fetch_missing: Option<bool>,
    content_id: Option<String>,
    op_id: Option<String>,
) -> Result<Option<PresetParamSyncDto>, AppError> {
    let handle = app.clone();
    let fetch = fetch_missing.unwrap_or(false);
    let target = file_name_of(&path);
    tauri::async_runtime::spawn_blocking(move || {
        traced_op(
            "getPresetParamSync",
            op_id,
            "preset.update",
            target,
            |_, op| {
                let root = internal_root(&handle)?;
                let user = user_root(&handle)?;
                /* 后端更新绑定只放行 Following：Paused / Detached 都不给整本账 */
                let identities = runtime::identity::load(&root).unwrap_or_default();
                let binding = runtime::identity::resolve_path(&identities, &path, None, None)
                    .map(|i| i.effective_binding());
                match binding {
                    Some(runtime::preset_scope::UpdateBinding::Paused) => {
                        op.skip("param_sync_read", "update_binding_paused");
                        return Ok(None);
                    }
                    Some(runtime::preset_scope::UpdateBinding::Detached) => {
                        op.skip("param_sync_read", "update_binding_detached");
                        return Ok(None);
                    }
                    _ => {}
                }
                /* 拷贝件不认云端（无身份旧数据兼容闸）⇒ 整本账都不给它 */
                if binding.is_none()
                    && !runtime::app_state::copies_follow_cloud(&root)?
                    && runtime::source_ledger::copy_paths(&root).contains(&path)
                {
                    op.skip("param_sync_read", "copy_not_following_cloud");
                    return Ok(None);
                }
                let out = sync_at_with_content(&root, &user, &path, fetch, content_id.as_deref())?;
                op.stage(
                    "param_sync_read",
                    Some(serde_json::json!({
                        "cloudReady": out.cloud_ready,
                        "pending": out.pending_count,
                        "shaAfter": out.current_sha256,
                        "version": out.version_id,
                    })),
                );
                Ok(Some(out))
            },
        )
    })
    .await
    .map_err(|e| {
        AppError::internal(messages::text("ui.ipc.param_sync.106", &[])).with_detail(e.to_string())
    })?
}

/// 把一批决定落下去（采用 / 保持），回来的是**落完之后的**那一份总账。
///
/// 采用要动文件，所以云端当前版必须在本机 —— 不在就如实报错（让界面先去取回来），
/// 不许"记一个水位、值却没写"（那会让这一项永远从待处理里消失，用户以为处理过了）。
#[tauri::command]
pub async fn apply_preset_param_decisions(
    app: AppHandle,
    path: String,
    decisions: Vec<ParamDecisionDto>,
    content_id: Option<String>,
    op_id: Option<String>,
) -> Result<PresetParamSyncDto, AppError> {
    let handle = app.clone();
    let target = file_name_of(&path);
    tauri::async_runtime::spawn_blocking(move || {
        traced_op(
            "applyPresetParamDecisions",
            op_id,
            "preset.update",
            target,
            |_, op| {
                let root = internal_root(&handle)?;
                let user = user_root(&handle)?;
                let out = apply_at_with_content(
                    &root,
                    &user,
                    &path,
                    &decisions,
                    content_id.as_deref(),
                    op,
                )?;
                /* 状态账（决定）改了 → 广播（docs/APP-STATE.md §3.5） */
                super::notify_app_state(&handle);
                Ok(out)
            },
        )
    })
    .await
    .map_err(|e| {
        AppError::internal(messages::text("ui.ipc.param_sync.107", &[])).with_detail(e.to_string())
    })?
}

/// `target` 只写文件名：路径里可能带家目录（导出脱敏之外也不往交互日志塞长路径）
fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/* ---------- 读 ---------- */

/// 读一份用户预设的三方账。`fetch` = 允许为了拿到云端当前版的字节发一次网络请求。
///
/// 两个根由调用方给（不是从 `AppHandle` 现取）：于是这一条**端到端可判**——
/// 摆一个临时目录（catalog + 基准 + 我那份文件）就能把三方账与落决定都跑一遍，
/// 不必起一个真应用。
fn sync_at(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    fetch: bool,
) -> Result<PresetParamSyncDto, AppError> {
    sync_at_with_content(root, user, path, fetch, None)
}

/// 跨分支闸（2026-12-18）：判据只有 `runtime::local::based_on` 的 `Elsewhere` ——
/// 与列表徽章「不同分支，不比较」同一个出口，不再自比一份 track。
///
/// 只在**真正要读写云端**时过闸：`getPresetParamSync(fetch=true)` 取字节前、
/// `applyPresetParamDecisions` 落决定前。`fetch=false` 的只读三方账照常放行 ——
/// 打开参数页不等于去找更新，也不等于要改文件。
fn reject_if_elsewhere(
    root: &std::path::Path,
    catalog: &Catalog,
    source: Option<&SourceProvenance>,
) -> Result<(), AppError> {
    let cloud = runtime::source::current_identity(root).ok().flatten();
    let judge = runtime::local::Judge {
        catalog,
        cloud: cloud.as_ref(),
        space: crate::runtime::data_space::SPACE,
    };
    let verdict = runtime::local::based_on(&judge, source);
    if verdict.based_on == runtime::local::BasedOn::Elsewhere {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.522",
            &[],
        )));
    }
    Ok(())
}

fn sync_at_with_content(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    fetch: bool,
    content_id: Option<&str>,
) -> Result<PresetParamSyncDto, AppError> {
    let catalog = runtime::load_released_catalog(root)?;
    let text = runtime::local::read_text(user, path)?;
    let source = runtime::provenance::parse(&text);
    /* 取云端字节前才过跨分支闸；只读这一条不拦 */
    if fetch {
        reject_if_elsewhere(root, &catalog, source.as_ref())?;
    }
    /*
     * 改过归属的那一份永久脱离云端：这里不取云端字节、不逐项比较，
     * 只把当前归属照实交给界面（详情右上角自己说「已改归属，不比较」）。
     */
    if source.as_ref().is_some_and(|p| p.own_attribution) {
        let (owner_machine, owner_version) = owner_of(&catalog, &text, source.as_ref());
        return Ok(PresetParamSyncDto {
            path: path.to_owned(),
            file_name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            machine_id: owner_machine,
            version_id: owner_version,
            cloud_file_name: None,
            current_sha256: None,
            based_on_release_time: None,
            based_on_release_version: None,
            current_release_time: None,
            current_release_version: None,
            cloud_ready: false,
            own_attribution: true,
            version_advanced: false,
            pending_count: 0,
            entries: Vec::new(),
            notes: None,
        });
    }
    /*
     * 「我这份当初基于哪一版」的发布时刻 —— **只认文件尾部的来源记录**
     * （2026-11-04 作者裁定：详情页一律以尾部记录为准，不再用 `run/` 的账顶）：
     *   · 记录里履历最后一条的 `at` ⇒ 用它（接受 / 下载那一刻目录的 `publishedAt`）；
     *   · 没有记录（手工拖进来的 / 老副本）⇒ `None`，界面照实说未知。
     * 不许拿文件头的 `generated_at`（写盘时刻）顶。
     */
    let latest = source.as_ref().and_then(|p| p.latest_version());
    let based_on_release_time = latest.and_then(|v| v.at.clone());
    let based_on_release_version = latest.and_then(|v| v.release_version.clone());
    let based_on_sha256 = latest
        .and_then(|v| v.sha256.as_deref())
        .map(str::to_ascii_lowercase);
    let based_on_sha256 = based_on_sha256.as_deref();

    let file_name = path.rsplit('/').next().unwrap_or(path).to_owned();
    let cloud = cloud_file_of(&catalog, &text, source.as_ref());

    let (owner_machine, owner_version) = owner_of(&catalog, &text, source.as_ref());

    /* 云端当前版的正文 + 它的身份摘要（拿不到就是 None：界面照实说"还没取回来"） */
    let (cloud_text, current_sha256) = match cloud {
        Some(f) => {
            let text = cloud_text_for(root, f, fetch)?;
            let sha = match f.expected_sha() {
                Some(want) => Some(want.to_ascii_lowercase()),
                None => text.as_deref().map(|t| hex(&Sha256::digest(t.as_bytes()))),
            };
            (text, sha)
        }
        None => (None, None),
    };
    /*
     * 「云端当前这一版」的发布时刻（2026-11-04 接上）：目录代的 `publishedAt` 才是
     * 发布事件真值。文件头的 `# release_time` 只是配方自己的标记，新产物已不再写它，
     * 不许拿它冒充。认不出云端文件（`cloud == None`）⇒ 未知。
     */
    let current_release_time = if cloud.is_some() {
        catalog.published_at.clone()
    } else {
        None
    };

    let defs = &catalog.registry.params;
    let decisions = decisions_of(root, path, content_id)?;

    /* 要比的那几版：当前版（可能刚取回来）+ 逐项水位 / 来源记录指的那些 */
    let mut by_sha: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    /* 同几版的原文留着 —— 「说明与字段」那一类变化要拿 baseline 原文与云端当前版原文比 */
    let mut text_by_sha: BTreeMap<String, String> = BTreeMap::new();
    if let (Some(sha), Some(text)) = (current_sha256.as_deref(), cloud_text.as_deref()) {
        by_sha.insert(sha.to_owned(), param_alg::read_param_values(text, defs)?);
        text_by_sha.insert(sha.to_owned(), text.to_owned());
    }
    for sha in param_sync::needed_shas(defs, &decisions, based_on_sha256) {
        if by_sha.contains_key(&sha) {
            continue;
        }
        if let Some(text) = runtime::content::read(root, &sha)? {
            by_sha.insert(sha.clone(), param_alg::read_param_values(&text, defs)?);
            text_by_sha.insert(sha, text);
        }
    }

    let local = param_alg::read_param_values(&text, defs)?;
    /* 「上次云端值」的滚动记录（没记过 = 空表，界面退回旧口径） */
    let origins = runtime::app_state::param_origins(root, path)?;
    let (entries, pending_count) = param_sync::diff(&SyncInput {
        defs,
        local: &local,
        decisions: &decisions,
        based_on_sha256,
        current_sha256: current_sha256.as_deref(),
        by_sha: &by_sha,
        origins: &origins,
    });

    /*
     * 「说明与字段」的那一类变化：用**上次处理到的那一版原文 → 云端当前版原文**比。
     * 基准与逐项参数比用的是同一个（based_on_sha256）；两份原文缺一或内容一样就给 `None`
     * （界面退回一句总说明），不编。
     */
    let notes = match (based_on_sha256, cloud_text.as_deref()) {
        (Some(base_sha), Some(now_text)) => text_by_sha
            .get(base_sha)
            .filter(|base| base.as_str() != now_text)
            .map(|base| param_alg::diff_notes(base, now_text, defs))
            .filter(|d| !d.is_empty())
            .map(|d| PresetParamSyncNotesDto {
                comments: d
                    .comments
                    .into_iter()
                    .map(|c| ParamSyncCommentDto {
                        key: c.key,
                        before: c.before,
                        after: c.after,
                    })
                    .collect(),
                added_fields: d.added_fields,
            }),
        _ => None,
    };

    let cloud_release = cloud.and_then(|f| runtime::asset_resolver::release_of_file(&catalog, f));
    let version_advanced = version_identity_advanced(
        source.as_ref(),
        cloud_release.as_ref(),
        catalog.development_revision.as_deref(),
        based_on_sha256,
        current_sha256.as_deref(),
    );

    Ok(PresetParamSyncDto {
        path: path.to_owned(),
        file_name,
        machine_id: owner_machine,
        version_id: owner_version,
        cloud_file_name: cloud.map(|f| f.file_name.clone()),
        version_advanced,
        current_sha256,
        based_on_release_time,
        based_on_release_version,
        current_release_time,
        current_release_version: cloud_release.as_ref().map(|r| r.version.clone()),
        cloud_ready: cloud_text.is_some(),
        own_attribution: false,
        pending_count,
        entries: entries
            .into_iter()
            .map(|e| {
                /* 冲突也是这一项的四方账算出来的 —— 先比完再挪值（同源、同一处口径） */
                let conflict = e.is_conflict();
                ParamSyncEntryDto {
                    key: e.key,
                    local: e.local,
                    baseline_old: e.cloud_old,
                    cloud_new: e.cloud_new,
                    pending: e.pending,
                    conflict,
                    decided: e.decided.map(kind_text),
                    origin: e.origin,
                }
            })
            .collect(),
        notes,
    })
}

/// 这一份的逐参数决定账。路径先过用户线那两道闸 —— 状态账的键也必须是这一格里的。
fn decisions_of(
    root: &std::path::Path,
    path: &str,
    content_id: Option<&str>,
) -> Result<BTreeMap<String, ParamDecision>, AppError> {
    runtime::local::check_local_prefix(path)?;
    let primary = content_id.unwrap_or(path);
    let key = runtime::identity::alias_to_id(root, primary).unwrap_or_else(|| primary.to_owned());
    let direct = runtime::app_state::param_decisions(root, &key)?;
    if !direct.is_empty() || key == primary {
        return Ok(direct);
    }
    /* 旧账兼容：旧 contentId / 路径 作键读得到，写入统一用稳定身份 */
    let by_primary = runtime::app_state::param_decisions(root, primary)?;
    if !by_primary.is_empty() {
        return Ok(by_primary);
    }
    let by_path = runtime::app_state::param_decisions(root, path)?;
    if !by_path.is_empty() {
        return Ok(by_path);
    }
    Ok(direct)
}

/// 云端那一份预设是谁：来源记录里的 `based_on` 优先（那是**当初**的来源），
/// 认不出就退回这份文件自己的归属（`# machine:` / `# variant:`）。
fn cloud_file_of<'a>(
    catalog: &'a Catalog,
    text: &str,
    source: Option<&SourceProvenance>,
) -> Option<&'a CatalogFile> {
    if let Some(based_on) = source_file_path(source) {
        let name = based_on.rsplit('/').next().unwrap_or(based_on);
        let hits: Vec<_> = catalog
            .files
            .iter()
            .filter(|f| f.kind == runtime::catalog::kind::PRESET && f.file_name == name)
            .collect();
        if hits.len() == 1 {
            return Some(hits[0]);
        }
        /* 多候选不猜：交给归属回退；仍不唯一就返回 None */
        if hits.len() > 1 {
            return None;
        }
        let asset_key = source
            .and_then(|p| p.latest_version())
            .and_then(|v| v.asset_key.as_deref());
        match runtime::local::resolve_cloud_file(catalog, based_on, asset_key) {
            Ok(Some(f)) if f.kind == runtime::catalog::kind::PRESET => return Some(f),
            _ => {}
        }
    }
    let (machine, version) = owner_of(catalog, text, source);
    let machine = machine?;
    let hits: Vec<_> = catalog
        .files
        .iter()
        .filter(|f| {
            f.kind == runtime::catalog::kind::PRESET
                && f.machine_id.eq_ignore_ascii_case(&machine)
                && version
                    .as_deref()
                    .map_or(true, |v| f.version_id.eq_ignore_ascii_case(v))
        })
        .collect();
    if hits.len() == 1 {
        Some(hits[0])
    } else {
        None
    }
}

/// 这份文件自己的归属：`# machine:` / `# variant:` 两行，对着目录**大小写无关**归一化成
/// 目录里的 id；头里没有 / 认不出就回落到来源记录里那份来源的归属。认不出就是 `(None, None)`。
fn owner_of(
    catalog: &Catalog,
    text: &str,
    source: Option<&SourceProvenance>,
) -> (Option<String>, Option<String>) {
    let machine_raw = runtime::provenance::parse_machine_from_content(text);
    let version_raw = runtime::provenance::parse_variant_from_content(text);
    let by_machine = machine_raw.as_deref().and_then(|m| {
        catalog
            .machines
            .iter()
            .find(|x| x.id.eq_ignore_ascii_case(m))
    });
    if let Some(m) = by_machine {
        let version = version_raw.as_deref().and_then(|v| {
            m.versions
                .iter()
                .find(|x| x.id.eq_ignore_ascii_case(v))
                .map(|x| x.id.clone())
        });
        return (Some(m.id.clone()), version);
    }
    /* 头里认不出 → 回落到来源记录里那份（与用户线列表同一套口径） */
    let found = source_file_path(source)
        .and_then(|b| b.rsplit('/').next())
        .and_then(|name| catalog.files.iter().find(|f| f.file_name == name));
    match found {
        Some(f) => (Some(f.machine_id.clone()), Some(f.version_id.clone())),
        None => (None, None),
    }
}

/// 云端这一版相对本地来源记录是不是「换版」。
///
/// Release Tag / 版本号是版本身份，SHA 只判内容：同资产同 SHA 也可以是一个新
/// Release（例如只换了版本号）。任一方缺发布身份时回退原有 SHA 比较；开发快照
/// 按 `dev_rev` 比较，缺则同样回退 SHA。
fn version_identity_advanced(
    source: Option<&SourceProvenance>,
    cloud_release: Option<&runtime::catalog::AssetRelease>,
    cloud_dev_rev: Option<&str>,
    based_on_sha256: Option<&str>,
    current_sha256: Option<&str>,
) -> bool {
    let latest = source.and_then(|p| p.latest_version());
    let origin = source.and_then(|p| p.origin.as_ref());
    let src_tag = latest
        .and_then(|v| v.release_tag.as_deref())
        .or_else(|| origin.and_then(|o| o.release_tag.as_deref()))
        .filter(|s| !s.is_empty());
    let src_version = latest
        .and_then(|v| v.release_version.as_deref())
        .or_else(|| origin.and_then(|o| o.release_version.as_deref()))
        .filter(|s| !s.is_empty());
    let src_dev = latest
        .and_then(|v| v.dev_rev.as_deref())
        .or_else(|| origin.and_then(|o| o.dev_rev.as_deref()))
        .filter(|s| !s.is_empty());
    let src_sha = latest
        .and_then(|v| v.sha256.as_deref().or(v.content_digest.as_deref()))
        .or_else(|| origin.and_then(|o| o.sha256.as_deref().or(o.content_digest.as_deref())))
        .or(based_on_sha256.filter(|s| !s.is_empty()))
        .filter(|s| !s.is_empty());
    let cloud_tag = cloud_release
        .map(|r| r.tag.as_str())
        .filter(|s| !s.is_empty());
    let cloud_version = cloud_release
        .map(|r| r.version.as_str())
        .filter(|s| !s.is_empty());
    let cloud_dev = cloud_dev_rev.filter(|s| !s.is_empty());
    let sha_differs = match (src_sha, current_sha256.filter(|s| !s.is_empty())) {
        (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
        _ => false,
    };

    let src_release = src_tag.is_some() || src_version.is_some();
    let cloud_release_id = cloud_tag.is_some() || cloud_version.is_some();
    if src_release && cloud_release_id {
        let mut compared = false;
        let mut differs = false;
        if let (Some(a), Some(b)) = (src_tag, cloud_tag) {
            compared = true;
            if a != b {
                differs = true;
            }
        }
        if let (Some(a), Some(b)) = (src_version, cloud_version) {
            compared = true;
            if a != b {
                differs = true;
            }
        }
        if compared {
            return differs || sha_differs;
        }
    }
    if let (Some(a), Some(b)) = (src_dev, cloud_dev) {
        if a != b {
            return true;
        }
        return sha_differs;
    }
    sha_differs
}

fn non_empty_str(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|s| !s.is_empty())
}

/// 两条记录是不是**同一版云端**（判「这一版已经接受过」，避免重复记履历）。
///
/// 比的是版本身份：正式发布优先按 Release Tag / 版本号 + 发布线 + 原文摘要
/// （修订与构建类型不是版本身份，不因它们重记）；开发快照与缺发布身份的旧记录
/// 保持原有逐字段比较。**不比时间** —— `at` 只做展示，不是身份（AGENTS.md §6）。
fn same_version(a: &SourceRef, b: &SourceRef) -> bool {
    fn same_opt(x: Option<&String>, y: Option<&String>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
            (None, None) => true,
            // 一边有记录、一边没有 ⇒ 说不清是不是同一版。
            // 宁可按「没接受过」多记一条 —— 多记是照实，少记是篡改履历。
            _ => false,
        }
    }
    fn sha_of(s: &SourceRef) -> Option<&String> {
        if non_empty_str(&s.sha256).is_some() {
            s.sha256.as_ref()
        } else {
            s.content_digest.as_ref()
        }
    }
    let a_tag = non_empty_str(&a.release_tag);
    let b_tag = non_empty_str(&b.release_tag);
    let a_ver = non_empty_str(&a.release_version);
    let b_ver = non_empty_str(&b.release_version);
    if (a_tag.is_some() || a_ver.is_some()) && (b_tag.is_some() || b_ver.is_some()) {
        let release_same = match ((a_tag, b_tag), (a_ver, b_ver)) {
            ((Some(x), Some(y)), (Some(p), Some(q))) => {
                x.eq_ignore_ascii_case(y) && p.eq_ignore_ascii_case(q)
            }
            ((Some(x), Some(y)), _) => x.eq_ignore_ascii_case(y),
            (_, (Some(x), Some(y))) => x.eq_ignore_ascii_case(y),
            _ => false,
        };
        return release_same
            && same_opt(a.catalog.as_ref(), b.catalog.as_ref())
            && same_opt(sha_of(a), sha_of(b));
    }
    same_opt(a.release_tag.as_ref(), b.release_tag.as_ref())
        && same_opt(a.catalog.as_ref(), b.catalog.as_ref())
        && same_opt(a.revision.as_ref(), b.revision.as_ref())
        && same_opt(a.sha256.as_ref(), b.sha256.as_ref())
        /* 开发快照没有正式 Tag/序号：完整 SHA 才是版本身份，必须一起比。 */
        && same_opt(a.dev_rev.as_ref(), b.dev_rev.as_ref())
        && same_opt(a.snapshot_sha.as_ref(), b.snapshot_sha.as_ref())
        && same_opt(a.identity_kind.as_ref(), b.identity_kind.as_ref())
}

/// 来源记录里「我从哪个云端文件来的」（履历最后一条优先，其次 `origin`）。
fn source_file_path(source: Option<&SourceProvenance>) -> Option<&str> {
    let source = source?;
    source
        .latest_version()
        .and_then(|v| v.file.as_deref())
        .or_else(|| source.origin.as_ref().and_then(|o| o.file.as_deref()))
}

/// 云端当前版的正文，**只在本机找**（除非 `fetch` 明确要求取回）。
///
/// 找法有先后，两个落点都信得过：
///   ① 盘上那份（`<appDataDir>/<catalog.path>`，下载区，字节与目录登记对得上才算）；
///   ② 基准区里那一份（`baseline/<sha>.toml`，下载管道落的）。
///
/// 都没有 ⇒ `Ok(None)`：**这不是错误**（还没取回云端新版），界面照实说。
fn cloud_text_for(
    root: &std::path::Path,
    file: &CatalogFile,
    fetch: bool,
) -> Result<Option<String>, AppError> {
    if let Some(text) = local_cloud_text(root, file) {
        return Ok(Some(text));
    }
    if !fetch {
        return Ok(None);
    }
    /*
     * 取不回来**不算这条命令失败**：离线 / 源不通都是常态，用户要的仍然是他那份参数。
     * 表现成 `cloudReady: false` + `versionAdvanced: true`（界面说"云端有新版本，
     * 还没取回来"）—— 比整页报错有用得多。
     */
    /*
     * 同一份文件正在下载时不再发一次取回（在途登记与 download_runtime_file / fetch_cloud_preset
     * 共用）。占不到不是错误 —— 这一路本来就允许"没取回来"，照旧比不了即可。
     */
    let Some(_guards) = super::catalog::enter_path_guards(&[(root, file.path.as_str())]) else {
        return Ok(None);
    };
    if let Err(e) = super::catalog::deliver_cloud_bytes(root, file) {
        tracing::warn!(file = %file.file_name, detail = %e.message, "云端当前版没取回来（照旧比不了）");
        return Ok(None);
    }
    Ok(local_cloud_text(root, file))
}

/// 本机的云端当前版正文。
///
/// 预设：`content/<目录登记 SHA>`（内容仓库；同内容被别的 path 下过也能用），
/// 再退回索引里"手上这一版"（只有它等于目录登记值时才可用）。
/// 其余：旧路径读盘（字节与目录登记对不上 ⇒ `None`）。
fn local_cloud_text(root: &std::path::Path, file: &CatalogFile) -> Option<String> {
    if runtime::catalog::storage_policy(&file.kind) == runtime::catalog::StoragePolicy::Content {
        let want = file.expected_sha();
        if let Some(w) = want {
            if let Ok(Some(text)) = runtime::content::read(root, w) {
                return Some(text);
            }
        }
        let entry = runtime::delivery_index::entry(root, &file.path)?;
        let text = runtime::content::read(root, &entry.sha256).ok().flatten()?;
        return match want {
            Some(w) if !entry.sha256.eq_ignore_ascii_case(w) => None,
            _ => Some(text),
        };
    }
    let bytes = std::fs::read(root.join(&file.path)).ok()?;
    let sha = hex(&Sha256::digest(&bytes));
    if let Some(want) = file.expected_sha() {
        if !want.eq_ignore_ascii_case(&sha) {
            return None;
        }
    }
    String::from_utf8(bytes).ok()
}

/* ---------- 写 ---------- */

/// **滚动「上次云端值」**：整份对齐到新云端之后，把每一格换成**被换下来的那一版**的值。
///
/// 与 [`ParamOrigin`] 的两条规则配套（作者 2026-10-31 定的）：
///
/// ```text
/// 下载 A → 改成 B（记 A）→ 下载 C：上次云端仍是 A（这一项云端没改过）
///                        → 下载 D：上次云端滚成 C
/// ```
///
/// 判据 = 这一项的「旧云端值」与「新云端值」不同。相同就**不动** —— 那是"云端这一项
/// 没改"，用户手改时记下的 A 必须留着；不同才滚，且滚的是**旧的那一侧**（不是我改的值）。
/// 拿不到旧值 ⇒ 跳过这一项（不编一个）。
fn roll_origins(
    root: &std::path::Path,
    path: &str,
    before: &PresetParamSyncDto,
    before_based_on: Option<&str>,
    cloud_new: &BTreeMap<String, String>,
) -> Result<(), AppError> {
    let mut entries: Vec<(String, ParamOrigin)> = Vec::new();
    for e in &before.entries {
        let Some(old) = e.baseline_old.as_deref() else {
            continue;
        };
        let Some(new) = cloud_new.get(&e.key) else {
            continue;
        };
        if old == new {
            continue;
        }
        entries.push((
            e.key.clone(),
            ParamOrigin {
                sha256: before_based_on.map(str::to_owned),
                value: old.to_owned(),
            },
        ));
    }
    runtime::app_state::record_param_origins(root, path, &entries)
}

/// 落一批决定：**以云端当前版为底重写这一份**（注释 / 时间戳 / 新字段跟着新版走），
/// 采用的那几项写成云端新值、其余**保持我这份现在写着的值**，来源记录换成当前版。
///
/// `decisions` 为空 = 「应用 0 项」：值一个不动，骨架与来源记录照样推进 —— 于是云端
/// 只改了注释 / 时间戳那种换版也会被消化掉，「有新版」不再一直挂着。
/// 这一批决定之后**还剩几项没表态**。
///
/// 判据只有一条：这一项在这次交上来的决定里**有没有** —— `adopt` 与 `hold` 都算表态
/// （保持原值也是一个决定），只有"什么都没交"才是没表态。
///
/// 它决定来源记录推不推进：归零 ⇒ 追加一条履历（行上不再挂「有新版本」）。
fn remaining_after(
    entries: &[ParamSyncEntryDto],
    decided: &BTreeMap<&str, ParamDecisionKind>,
) -> usize {
    entries
        .iter()
        .filter(|e| e.pending && !decided.contains_key(e.key.as_str()))
        .count()
}

/// 草稿跟随提交的载荷：档位在写盘前判定完，这里只带"提交时写哪份草稿"。
struct DraftFollow {
    subject: runtime::state::DraftSubject,
    /// 写盘后来源文件的新指纹 —— 与 `begin_preset_edit` 同一口径（用户线全文 SHA），
    /// 这样下次对账认得出这次是客户端自己更新的，不算外部改。
    source_sha256: String,
}

/// 写盘前的草稿判定：只有 `Clean` 才给跟随载荷；没草稿 / 改的是别份 ⇒ `None`。
/// `Changed` / `Unverifiable` ⇒ 零写入、如实拒绝。
fn draft_follow_for(
    root: &std::path::Path,
    user: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    path: &str,
    next_text: &str,
    draft: Option<&runtime::state::PresetDraft>,
) -> Result<Option<DraftFollow>, AppError> {
    let Some(d) = draft else { return Ok(None) };
    if d.origin != runtime::state::ActiveOrigin::Local || d.path.as_deref() != Some(path) {
        return Ok(None);
    }
    let (state, _) = super::local::draft_edit_state(root, user, catalog, d);
    if state.blocks_update() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.param_sync.113",
            &[],
        )));
    }
    Ok(Some(DraftFollow {
        subject: d.subject(),
        source_sha256: runtime::provenance::sha256_hex(next_text),
    }))
}

#[cfg(test)]
fn apply_at(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    decisions: &[ParamDecisionDto],
) -> Result<PresetParamSyncDto, AppError> {
    let op = OpTrace::new(None, "preset.update", file_name_of(path));
    apply_at_with_content(root, user, path, decisions, None, &op)
}

/// 供端到端回归测试直接调用核心同步/更新逻辑（无 AppHandle、无网络）。
#[cfg(test)]
pub(crate) fn sync_for_e2e(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
) -> Result<PresetParamSyncDto, AppError> {
    sync_at(root, user, path, false)
}

/// 同上，但**明确取云端字节**（`fetch=true`）—— 跨分支闸在这一支拦。
#[cfg(test)]
pub(crate) fn sync_fetch_for_e2e(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
) -> Result<PresetParamSyncDto, AppError> {
    sync_at(root, user, path, true)
}

/// 供端到端回归测试直接调用核心更新写入逻辑（决定列表 + 实际取数来源如实落账）。
#[cfg(test)]
pub(crate) fn apply_for_e2e(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    decisions: &[ParamDecisionDto],
) -> Result<PresetParamSyncDto, AppError> {
    apply_at(root, user, path, decisions)
}

fn apply_control_of(def: Option<&ParamDef>) -> Option<String> {
    let def = def?;
    let text = match def.ui_component {
        UiComponent::Switch => "switch",
        UiComponent::Segmented | UiComponent::Select => "choice",
        UiComponent::Gcode => "gcode",
        UiComponent::Number => "number",
        UiComponent::Text => "text",
    };
    Some(text.to_owned())
}

fn json_value_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn update_labels(def: Option<&ParamDef>, key: &str) -> (String, String, String, String) {
    match def {
        Some(d) => {
            let base = if d.label.trim().is_empty() {
                key.to_owned()
            } else {
                d.label.clone()
            };
            (
                base,
                d.label_en.clone(),
                d.label_ja.clone(),
                d.label_tw.clone(),
            )
        }
        None => (key.to_owned(), String::new(), String::new(), String::new()),
    }
}

/// 把当次「选择要更新的参数」的结果固定成更新事务里的快照：
/// 既包含本次表态（采用 / 保持）的项，也包含仍待处理（未表态）的项。
fn build_update_detail(
    before: &PresetParamSyncDto,
    catalog: &Catalog,
    kinds: &BTreeMap<&str, ParamDecisionKind>,
    decisions: &[ParamDecisionDto],
    remaining: usize,
    cloud: &BTreeMap<String, String>,
) -> PresetUpdateDetail {
    let snapshots: BTreeMap<&str, &ParamDecisionSnapshotDto> = decisions
        .iter()
        .filter_map(|d| d.snapshot.as_ref().map(|s| (d.param_key.as_str(), s)))
        .collect();
    let mut items = Vec::new();
    let mut selected_count = 0usize;
    let mut held_count = 0usize;
    let mut unsettled_count = 0usize;
    let mut total_pending = 0usize;
    for entry in &before.entries {
        let decided = kinds.get(entry.key.as_str()).copied();
        if entry.pending {
            total_pending += 1;
        }
        if !entry.pending && decided.is_none() {
            continue;
        }
        let decision = match decided {
            Some(ParamDecisionKind::Adopt) => "adopt",
            Some(ParamDecisionKind::Hold) => "hold",
            None if entry.pending => "unsettled",
            None => continue,
        };
        match decision {
            "adopt" => selected_count += 1,
            "hold" => held_count += 1,
            _ => unsettled_count += 1,
        }
        let def = catalog.param(&entry.key);
        let (label, label_en, label_ja, label_tw) = update_labels(def, &entry.key);
        let snap = snapshots.get(entry.key.as_str()).copied();
        let local_for_snapshot = snap
            .map(|s| s.local.clone())
            .unwrap_or_else(|| entry.local.clone());
        let conflict_for_snapshot = snap.map(|s| s.conflict).unwrap_or(entry.conflict);
        let final_value = match decision {
            "adopt" => entry.cloud_new.clone(),
            _ => local_for_snapshot.clone(),
        };
        items.push(PresetUpdateItem {
            key: entry.key.clone(),
            label,
            label_en,
            label_ja,
            label_tw,
            unit: def
                .and_then(|d| d.unit.clone())
                .filter(|u| !u.trim().is_empty()),
            control: apply_control_of(def),
            step: def.and_then(|d| d.step),
            choices: def
                .map(|d| {
                    d.choices
                        .iter()
                        .map(|c| PresetUpdateChoice {
                            value: json_value_text(&c.value),
                            label: c.label.clone(),
                            label_en: c.label_en.clone(),
                            label_ja: c.label_ja.clone(),
                            label_tw: c.label_tw.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            local: local_for_snapshot,
            cloud_old: entry.origin.clone().or_else(|| entry.baseline_old.clone()),
            cloud_new: entry.cloud_new.clone(),
            conflict: conflict_for_snapshot,
            decision: decision.to_owned(),
            final_value,
        });
    }
    let notes = before.notes.as_ref().map(|n| PresetUpdateNotes {
        comments: n
            .comments
            .iter()
            .map(|c| {
                let (label, label_en, label_ja, label_tw) =
                    update_labels(catalog.param(&c.key), &c.key);
                PresetUpdateNoteComment {
                    key: c.key.clone(),
                    label,
                    label_en,
                    label_ja,
                    label_tw,
                    before: c.before.clone(),
                    after: c.after.clone(),
                }
            })
            .collect(),
        added_fields: n
            .added_fields
            .iter()
            .map(|key| {
                let (label, label_en, label_ja, label_tw) = update_labels(catalog.param(key), key);
                PresetUpdateAddedField {
                    key: key.clone(),
                    label,
                    label_en,
                    label_ja,
                    label_tw,
                    value: cloud.get(key).cloned(),
                }
            })
            .collect(),
    });
    PresetUpdateDetail {
        items,
        notes,
        selected_count,
        held_count,
        unsettled_count,
        total_pending,
        remaining,
    }
}

fn apply_at_with_content(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    decisions: &[ParamDecisionDto],
    content_id: Option<&str>,
    op: &OpTrace,
) -> Result<PresetParamSyncDto, AppError> {
    runtime::local::check_local_prefix(path)?;
    /* 后端绑定闸：Paused / Detached 的实例都不许落云端更新（前端隐藏之外的第二道保险） */
    let guard_store = runtime::identity::load(root).unwrap_or_default();
    match runtime::identity::resolve_path(&guard_store, path, None, None)
        .map(|i| i.effective_binding())
    {
        Some(runtime::preset_scope::UpdateBinding::Paused) => {
            return Err(AppError::invalid_argument(messages::text(
                "ui.runtime.local.520",
                &[],
            )));
        }
        Some(runtime::preset_scope::UpdateBinding::Detached) => {
            return Err(AppError::invalid_argument(messages::text(
                "ui.runtime.local.517",
                &[],
            )));
        }
        _ => {}
    }

    /* 落决定 = 写云端更新：与取字节同一道跨分支闸，判据只从 based_on 派生 */
    let guard_catalog = runtime::load_released_catalog(root)?;
    let guard_text = runtime::local::read_text(user, path)?;
    let guard_source = runtime::provenance::parse(&guard_text);
    reject_if_elsewhere(root, &guard_catalog, guard_source.as_ref())?;

    /* 先读一份总账：采用需要"云端新值"，水位需要"云端当前版是谁" —— 两者都在里面 */
    let before = sync_at_with_content(root, user, path, false, content_id)?;
    if before.own_attribution {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.param_sync.114",
            &[],
        )));
    }
    let Some(current_sha) = before.current_sha256.clone() else {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.param_sync.108",
            &[],
        )));
    };

    /* 骨架要用云端当前版正文：拿不到就如实报错（不许"记了水位、文件却没跟上新版"） */
    let Some((cloud_text, cloud_path)) = current_cloud_at(root, user, path)? else {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.param_sync.109",
            &[],
        )));
    };
    op.stage(
        "cloud_resolved",
        Some(serde_json::json!({
            "shaAfter": current_sha.as_str(),
            "fileName": file_name_of(&cloud_path),
        })),
    );
    let catalog = runtime::load_released_catalog(root)?;
    let defs = &catalog.registry.params;
    let local_text = runtime::local::read_text(user, path)?;
    /* 滚动要用「应用前的来源版本」：那一版就是这一趟即将被换下来的"上次云端" */
    let before_based_on = runtime::provenance::parse(&local_text)
        .and_then(|p| p.latest_version().and_then(|v| v.sha256.clone()));
    let local = param_alg::read_param_values(&local_text, defs)?;
    let cloud = param_alg::read_param_values(&cloud_text, defs)?;

    /* 这一批决定：key → 怎么处理。同一项给两次以后一次为准（界面不会这么发） */
    let mut kinds: BTreeMap<&str, ParamDecisionKind> = BTreeMap::new();
    for d in decisions {
        let kind = match d.kind.as_str() {
            "adopt" => ParamDecisionKind::Adopt,
            "hold" => ParamDecisionKind::Hold,
            other => {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.ipc.param_sync.110",
                    &[("other", other)],
                )))
            }
        };
        if kind == ParamDecisionKind::Adopt {
            let entry = before
                .entries
                .iter()
                .find(|e| e.key == d.param_key)
                .ok_or_else(|| {
                    AppError::invalid_argument(messages::text(
                        "ui.ipc.param_sync.111",
                        &[("v1", &d.param_key.to_string())],
                    ))
                })?;
            if entry.cloud_new.is_none() {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.ipc.param_sync.112",
                    &[("v1", &d.param_key.to_string())],
                )));
            }
        }
        kinds.insert(d.param_key.as_str(), kind);
    }
    op.stage(
        "decisions_validated",
        Some(serde_json::json!({ "count": decisions.len() })),
    );

    /*
     * 骨架上的值：采用 ⇒ 云端新值（= 骨架本来就写着它，不用改）；
     * 其余（保持 / 没决定）⇒ **我这份现在写着的值**（云端不许顶掉它）。
     * 我这份里没有、云端有的（云端新增的字段）⇒ 跟着骨架进来。
     */
    let mut edits: Vec<FieldEdit> = Vec::new();
    for def in defs {
        let key = def.key.as_str();
        let want = match kinds.get(key) {
            Some(ParamDecisionKind::Adopt) => cloud.get(key),
            Some(ParamDecisionKind::Hold) | None => local.get(key),
        };
        let Some(want) = want else { continue };
        /*
         * 保真写口只改**已存在的键**：云端新版里没有这一项（云端把它删了）就跳过去，
         * 不凭空造一个 —— 那种字段随新版走。
         */
        if !cloud.contains_key(key) || cloud.get(key) == Some(want) {
            continue;
        }
        edits.push(FieldEdit::new(key.to_owned(), want.clone()));
    }
    let skeleton = param_alg::apply_param_edits(&cloud_text, defs, &edits)?;
    op.stage(
        "skeleton_merged",
        Some(serde_json::json!({ "count": edits.len() })),
    );

    /*
     * 来源记录推不推到云端当前版，看**这一批之后还有没有落下的待处理项**：
     *   都处理了（含"一项都没有"）⇒ 出处换成当前版 —— 「有新版」就此收场；
     *   还剩几项没表态        ⇒ 出处照旧 —— 那几项仍然挂在那儿，不该被这一趟悄悄抹掉。
     *
     * ★ **这里是唯一"用户明确接受当前版本"的动作**（2026-10-28）。所以只有这一支
     *   才写发布线与序号：`based_on_catalog` / `based_on_serial` 取**当前目录**的
     *   身份，等于说"我这份已经对齐到第 N 号发布了"。
     *
     *   反过来，`remaining > 0`（部分更新）时来源记录原样保留 —— 序号也**不前进**，
     *   于是它仍然显示「有新版」。那是对的：这一趟确实没接受完。
     */
    let remaining = remaining_after(&before.entries, &kinds);
    /* 更新后账上要写"对应哪一版"——先用云端文件名，别等 cloud_path 被 move 走 */
    let cloud_file = cloud_path
        .rsplit('/')
        .next()
        .unwrap_or(&cloud_path)
        .to_owned();
    /* 这一趟接受的发布身份：履历、身份、事务都写同一份，别只给事务用。 */
    let target_release = runtime::asset_resolver::release_of_cloud_file(&catalog, &cloud_file);
    // 来源记录身份：新履历写实际取字节的来源（见下），旧履历保持原样。
    let previous = runtime::provenance::parse(&local_text);
    let identity_of_prev = previous
        .as_ref()
        .and_then(|p| p.latest_version().cloned())
        .unwrap_or_default();
    /* 诊断快照：只读，读失败不影响更新本身 */
    let facts_before =
        runtime::situation::local_facts_of(root, path, Some(&local_text), previous.as_ref()).ok();
    op.stage(
        "before_state",
        Some(serde_json::json!({
            "shaBefore": runtime::download_tx::hex_sha256(local_text.as_bytes()),
            "versionBefore": before_based_on.as_deref(),
            "recordIdBefore": facts_before.as_ref().and_then(|f| f.record_id.clone()),
            "compat": facts_before.as_ref().map(|f| f.compatibility.is_some()),
        })),
    );
    let fetch_identity = runtime::source::current_identity(root).ok().flatten();
    let mut next = if remaining == 0 {
        /* 整份接受这一版：追加一条履历（**旧条目一个字不改**） */
        let dev_rev = catalog.development_revision.as_deref().and_then(|r| {
            let sha = r.strip_prefix("dev-rev-").unwrap_or(r);
            crate::runtime::asset_release::is_full_sha(sha).then(|| r.to_owned())
        });
        let is_dev = dev_rev.is_some();
        let cloud_asset_key = catalog
            .files
            .iter()
            .find(|f| f.file_name == cloud_file)
            .map(|f| f.asset_key())
            .filter(|k| !k.is_empty());
        let asset_key = target_release
            .as_ref()
            .map(|r| r.asset_key.clone())
            .or(cloud_asset_key);
        let identity_kind = if is_dev {
            Some("mkp-dev".to_owned())
        } else {
            target_release.as_ref().map(|r| {
                match crate::runtime::asset_release::parse_identity(&r.tag) {
                    Some(id) => id.kind().to_owned(),
                    None => "mkp-formal".to_owned(),
                }
            })
        };
        let version = SourceRef {
            file: Some(cloud_path),
            /* 新履历写**实际取字节的来源**（当前镜像）；旧履历保持原样 */
            platform: fetch_identity
                .as_ref()
                .map(|i| i.platform.clone())
                .or(identity_of_prev.platform),
            repo: fetch_identity
                .as_ref()
                .map(|i| i.repo.clone())
                .or(identity_of_prev.repo),
            branch: fetch_identity
                .as_ref()
                .map(|i| i.git_ref.clone())
                .or(identity_of_prev.branch),
            /* 开发快照没有正式 Tag 发布时间：at 留空，不拿 catalog.publishedAt 顶。
            正式目录维持"来源版本时间 = 目录发布时刻"的原口径。 */
            at: if is_dev {
                None
            } else {
                catalog.published_at.clone()
            },
            sha256: Some(current_sha.clone()),
            content_digest: Some(current_sha.clone()),
            catalog: catalog.catalog_id.clone(),
            revision: Some(catalog.revision.clone()),
            /* 正式发布写清这一版的 Tag / 版本号 / 资产身份：同字节换版本号时
            based_on 与身份合并都靠它们推进版本，不能只看 SHA。 */
            release_tag: if is_dev {
                None
            } else {
                target_release.as_ref().map(|r| r.tag.clone())
            },
            release_version: if is_dev {
                None
            } else {
                target_release.as_ref().map(|r| r.version.clone())
            },
            asset_kind: if is_dev {
                None
            } else {
                target_release.as_ref().map(|_| "mkp".to_owned())
            },
            asset_key: asset_key.filter(|_| !is_dev),
            identity_kind,
            dev_rev: dev_rev.clone(),
            snapshot_sha: dev_rev.and_then(|r| {
                r.strip_prefix("dev-rev-")
                    .filter(|s| crate::runtime::asset_release::is_full_sha(s))
                    .map(str::to_owned)
            }),
            ..SourceRef::default()
        };
        /*
         * ★ **同一个云端版本重复合并不重复记**（2026-11-04）。
         *
         * 履历记的是"我接受过云端哪些版本"，不是"我点了几次合并"。用户把同一版
         * 合并两遍（或先合并、又翻了翻再点一次），履历不该长两条一模一样的。
         * 判据用**版本身份**（发布线 + 序号 + 修订 + 摘要），**不看时间** ——
         * 时间是展示，不是身份（AGENTS.md §6）。
         */
        let already_accepted = previous
            .as_ref()
            .and_then(|p| p.latest_version())
            .is_some_and(|last| same_version(last, &version));
        if already_accepted {
            tracing::info!(
                serial = None::<u64>,
                "这一版已经接受过：履历不重复记，旧条目原样保留"
            );
            runtime::provenance::rewrite_keeping_provenance(&skeleton, previous.as_ref())
        } else {
            /*
             * ★ **旧记录先并回骨架，再追加这一条**（2026-11-13 真机 bug）。
             *
             * `skeleton` 是**云端正文**：里面没有 `[mkp_source]`。直接
             * `record_version(&skeleton, …)` 会让 `append_version` parse 成空，
             * 于是**新建一份只剩这一条的记录** —— 原来的 `origin`（从哪来、哪个分支）
             * 与旧履历一起被抹掉，界面看起来就是"更新完直接变成最新，旧版没了"。
             *
             * 顺序不能反：先 `rewrite_keeping_provenance` 把旧记录贴回去，再 append。
             */
            let with_old =
                runtime::provenance::rewrite_keeping_provenance(&skeleton, previous.as_ref());
            runtime::provenance::record_version(&with_old, version)
        }
    } else {
        tracing::info!(
            remaining,
            serial = None::<u64>,
            "部分更新：来源记录原样保留（序号不前进，仍会显示有新版）"
        );
        runtime::provenance::rewrite_keeping_provenance(&skeleton, previous.as_ref())
    };
    op.stage(
        "provenance_prepared",
        Some(serde_json::json!({
            "count": remaining,
            "fileName": cloud_file.as_str(),
            "shaAfter": current_sha.as_str(),
        })),
    );
    /*
     * 稳定身份 + 版本属性合并：版本变化整套替换、同版本只补空；兼容快照按当前版本的
     * 精确发布声明生成。`identityId` 写进文件尾，后续读写不再依赖旧下载流水的快照。
     */
    let file_name = file_name_of(path);
    let next_tail = runtime::provenance::parse(&next);
    let mut identities = runtime::identity::load(root).unwrap_or_default();
    let merge = runtime::identity::ensure_for_file(
        &mut identities,
        &catalog,
        path,
        &file_name,
        next_tail.as_ref(),
        content_id,
        runtime::identity::now_unix(),
    );
    next = runtime::provenance::with_identity_id(&next, &merge.identity_id);
    /*
     * 每次成功更新都追加一条 update 事务（与文件/身份/来源账/草稿/决定账同一笔
     * utxn 原子提交；滚盘失败一起回滚，绝不留下孤立的成功事务）。
     */
    let tx_id = runtime::identity::new_transaction_id();
    let tx_at = runtime::identity::now_unix();
    let before_ver = previous
        .as_ref()
        .and_then(|p| p.latest_version())
        .cloned()
        .unwrap_or_default();
    let update_detail =
        build_update_detail(&before, &catalog, &kinds, decisions, remaining, &cloud);
    if let Some(ident) = identities.iter_mut().find(|x| x.id == merge.identity_id) {
        let cur = ident.current_version.as_ref();
        let source_ref = ident
            .fixed
            .source_identity
            .as_ref()
            .map(|s| s.key())
            .or_else(|| {
                if before_ver.platform.is_some()
                    && before_ver.repo.is_some()
                    && before_ver.branch.is_some()
                {
                    Some(format!(
                        "{}#{}@{}",
                        before_ver.platform.as_deref().unwrap_or("-"),
                        before_ver.repo.as_deref().unwrap_or("-"),
                        before_ver.branch.as_deref().unwrap_or("-")
                    ))
                } else {
                    None
                }
            });
        let previous_source = ident
            .transactions
            .iter()
            .filter(|t| t.kind == "download" || t.kind == "update")
            .max_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)))
            .and_then(|t| t.fetch_source.clone().or_else(|| t.source_ref.clone()))
            .or_else(|| source_ref.clone());
        let tx = runtime::identity::PresetTransaction {
            id: tx_id.clone(),
            kind: "update".to_owned(),
            at: tx_at,
            client_version: Some(runtime::structure::APP_VERSION.to_owned()),
            client_build_kind: Some(runtime::client_identity::current().as_str().to_owned()),
            build_fingerprint: Some(crate::build_fingerprint()),
            path: Some(path.to_owned()),
            cloud_file: Some(cloud_file.clone()),
            source_ref: source_ref.clone(),
            catalog_id: catalog.catalog_id.clone(),
            revision: Some(catalog.revision.clone()),
            published_at: catalog.published_at.clone(),
            before_sha256: Some(runtime::download_tx::hex_sha256(local_text.as_bytes())),
            after_sha256: Some(runtime::download_tx::hex_sha256(next.as_bytes())),
            after_size: Some(next.len() as u64),
            source_sha256: Some(current_sha.clone()),
            before_release_version: before_ver.release_version.clone(),
            after_release_version: target_release
                .as_ref()
                .map(|r| r.version.clone())
                .or_else(|| cur.and_then(|v| v.release_version.clone())),
            before_release_tag: before_ver.release_tag.clone(),
            after_release_tag: target_release
                .as_ref()
                .map(|r| r.tag.clone())
                .or_else(|| cur.and_then(|v| v.release_tag.clone())),
            compatibility_source: cur.and_then(|v| v.compat_source.clone()),
            compatibility_contract_hash: cur
                .and_then(|v| v.compatibility.as_ref())
                .map(|c| c.contract_hash.clone()),
            legacy_record_id: None,
            legacy_kind: None,
            partial: remaining > 0,
            logical_key: ident.logical_key.clone(),
            track: ident.track.clone(),
            origin_source: previous_source,
            fetch_source: fetch_identity.as_ref().map(|i| i.key()),
            update_detail: Some(update_detail),
        };
        ident.append_transaction(tx);
    }
    op.stage(
        "identity_resolved",
        Some(serde_json::json!({
            "identityId": merge.identity_id.as_str(),
            "changed": merge.created,
            "versionBefore": merge.version_before,
            "versionAfter": merge.version_after,
        })),
    );
    op.stage(
        "attrs_merged",
        Some(serde_json::json!({
            "identityId": merge.identity_id.as_str(),
            "filled": merge.filled,
            "replaced": merge.version_replaced,
        })),
    );
    if merge.compat_present {
        op.stage(
            "compat_snapshot",
            Some(serde_json::json!({
                "identityId": merge.identity_id.as_str(),
                "compat": true,
                "source": merge.compat_source,
                "shaAfter": merge.version_after.as_deref(),
            })),
        );
    } else {
        op.skip(
            "compat_snapshot",
            merge
                .compat_reason
                .as_deref()
                .unwrap_or("no_exact_release_declaration"),
        );
    }

    /*
     * **草稿事务的判定半边**（写盘前，纯读）：改没改只认参数值
     * （[`runtime::state::DraftEditState`]，与界面底栏同一口径）。
     * 文件被别处换过、草稿正文陈旧但值没改 ⇒ `Clean`，写盘后跟随换成新正文；
     * 值真改了 / 读不出来源 ⇒ 零写入、如实拒绝，先去参数页保存 / 放弃。
     */
    let draft_follow = draft_follow_for(
        root,
        user,
        &catalog,
        path,
        &next,
        runtime::app_state::draft(root)?.as_ref(),
    )?;
    op.stage(
        "draft_checked",
        Some(serde_json::json!({ "changed": draft_follow.is_some() })),
    );

    /*
     * 用户文件、身份账、来源账、草稿/决定账、原文镜像同一条原子事务：
     * 任何一步失败全部回到写前状态，不留下"文件是新的、身份/属性还是旧的"。
     */
    let file_abs = crate::fsx::paths::resolve_in(user, path)?;
    let identity_abs = crate::fsx::paths::resolve_in(root, runtime::identity::IDENTITIES_REL)?;
    let provenance_abs = crate::fsx::paths::resolve_in(root, "run/provenance.json")?;
    let app_state_abs = crate::fsx::paths::resolve_in(root, "run/app-state.json")?;
    let baseline_abs = crate::runtime::baseline::origin_path(root, path)?;
    let tx_paths = vec![
        file_abs,
        identity_abs,
        provenance_abs,
        app_state_abs,
        baseline_abs,
    ];
    crate::runtime::utxn::atomically("preset_update", &tx_paths, || {
        /*
         * 算出来与原文一样就**不写盘**：一次空操作不该刷新 mtime
         * （与 [`super::preset_params::save_preset_params`] 同一条规矩）。
         */
        if next != local_text {
            if let Err(e) = runtime::local::write_text(user, path, &next) {
                op.fail_with("file_written", &e);
                return Err(e);
            }
            op.stage(
                "file_written",
                Some(serde_json::json!({
                    "shaAfter": runtime::download_tx::hex_sha256(next.as_bytes()),
                    "changed": true,
                })),
            );
            /*
             * 事务提交第二半：草稿跟随换成新正文。失败就把这一份文件退回写之前的正文 ——
             * 不许留下"文件是新的、草稿还是旧的"这种半笔状态（界面又要靠重启才能自洽）。
             */
            if let Some(follow) = draft_follow {
                if let Err(e) = runtime::app_state::set_draft(
                    root,
                    &follow.subject,
                    &follow.source_sha256,
                    &runtime::provenance::strip_for_compare(&next),
                ) {
                    let _ = runtime::local::write_text(user, path, &local_text);
                    op.fail_with("draft_followed", &e);
                    return Err(e);
                }
                op.stage("draft_followed", Some(serde_json::json!({ "count": 1 })));
            } else {
                op.skip("draft_followed", "no_following_draft");
            }
            /*
             * ★ 原文镜像：只有"这次合并的结果与云端当前版逐字节一致"（逐项全部采用）
             *   才刷新。保留了任何自定义值的混合体**不是**默认 —— 恢复默认值仍回到
             *   上一次真正用上的那一版（见 `runtime::baseline` 模块头）。
             *   比较剥掉来源段：落盘文件带着新的 `[mkp_source]`，云端原文没有。
             */
            if runtime::provenance::strip_for_compare(&next)
                == runtime::provenance::strip_for_compare(&cloud_text)
            {
                match runtime::baseline::refresh_origin_copy(root, user, path) {
                    Ok(()) => op.stage("origin_baseline", None),
                    Err(e) => op.fail_with("origin_baseline", &e),
                }
            } else {
                op.skip("origin_baseline", "content_not_identical_to_cloud");
            }
            /*
             * **「上次云端值」滚动**：这一趟把这份对齐到了新云端，被换下来的那一版
             * 就成为新的「上次云端」。记不上不影响更新本身（附加信息，与出处账同口径）。
             */
            match roll_origins(root, path, &before, before_based_on.as_deref(), &cloud) {
                Ok(()) => op.stage("origins_rolled", None),
                Err(e) => {
                    op.fail_with("origins_rolled", &e);
                    tracing::warn!(error = %e, "「上次云端值」没滚上，界面会退回旧口径");
                }
            }
            /*
             * 来路账跟着前进：剩下的待处理项为 0 ⇒ 这份已经对齐到当前云端版，
             * 「本地版本时间」要指向**这一版**的发布时刻（不是当初下载那一版）。
             * 身份 / 母本原样保留；没有账时不硬填当前源（那可能是别的分支取的字节）。
             */
            if remaining == 0 {
                /* Tag 来自这份文件自己的资产记录，不取 catalog 第一条。 */
                let release = runtime::asset_resolver::release_of_cloud_file(&catalog, &cloud_file);
                let stamp = runtime::source_ledger::CatalogStamp {
                    release_tag: release.as_ref().map(|r| r.tag.as_str()),
                    release_version: release.as_ref().map(|r| r.version.as_str()),
                    source_channel: catalog.source_channel.as_deref(),
                    catalog_id: catalog.catalog_id.as_deref(),
                    revision: &catalog.revision,
                    published_at: catalog.published_at.as_deref(),

                    client_version: None,
                    build_fingerprint: None,
                    matched_release_version: None,
                    fallback_from_version: None,
                    fallback_reason: None,
                };
                let version = release.as_ref().map(|r| r.version.clone());
                let ledger = runtime::source_ledger::record_baseline(
                    root,
                    path,
                    None,
                    &cloud_file,
                    &stamp,
                    Some(&current_sha),
                );
                match ledger {
                    Ok(_) => op.stage(
                        "source_ledger_updated",
                        Some(serde_json::json!({
                            "version": version,
                            "shaAfter": current_sha.as_str(),
                        })),
                    ),
                    Err(e) => op.fail_with("source_ledger_updated", &e),
                }
            } else {
                op.skip("source_ledger_updated", "remaining_pending_items");
            }
        } else {
            op.skip("file_written", "content_identical");
            op.skip("draft_followed", "content_identical");
            op.skip("origin_baseline", "content_identical");
            op.skip("origins_rolled", "content_identical");
            op.skip("source_ledger_updated", "content_identical");
        }

        let record: Vec<(String, ParamDecision)> = kinds
            .iter()
            .map(|(key, kind)| {
                (
                    (*key).to_owned(),
                    ParamDecision {
                        sha256: current_sha.clone(),
                        kind: *kind,
                    },
                )
            })
            .collect();
        if !record.is_empty() {
            /*
             * **可审计**：这一趟表了哪几项态，日志里查得到。
             *
             * 只记 `key:kind`，不记值 —— 值在文件里，日志只回答"这一趟表了什么态"。
             * `remaining` 一起记：它是"还剩几项没表态"，也是"为什么还挂着有新版"的答案。
             */
            let decided: Vec<String> = record
                .iter()
                .map(|(key, d)| format!("{key}:{}", kind_text(d.kind)))
                .collect();
            let joined = decided.join(",");
            let decision_key = runtime::identity::alias_to_id(root, content_id.unwrap_or(path))
                .unwrap_or_else(|| merge.identity_id.clone());
            if let Err(e) = runtime::app_state::record_param_decisions(root, &decision_key, &record)
            {
                op.fail_with("param_decisions_recorded", &e);
                tracing::warn!(
                    path = %path,
                    decisions = %joined,
                    error = %e,
                    "云端更新表态没落上"
                );
                return Err(e);
            }
            op.stage(
                "param_decisions_recorded",
                Some(serde_json::json!({ "count": record.len() })),
            );
            tracing::info!(
                path = %path,
                serial = None::<u64>,
                cloud_sha = %current_sha,
                remaining,
                decisions = %joined,
                "云端更新表态已落"
            );
        } else {
            op.skip("param_decisions_recorded", "no_decisions");
        }

        let repairs = runtime::identity_ops::repair_identity_metadata(root, path, &mut identities);
        if !repairs.is_empty() {
            op.stage(
                "metadata_repaired",
                Some(serde_json::json!({
                    "count": repairs.len(),
                    "fields": repairs.iter().map(|r| r.as_str()).collect::<Vec<_>>(),
                })),
            );
        }
        runtime::identity::save(root, &identities)?;
        Ok(())
    })?;
    op.stage(
        "identity_written",
        Some(serde_json::json!({
            "identityId": merge.identity_id.as_str(),
            "filled": merge.filled,
            "replaced": merge.version_replaced,
        })),
    );
    op.stage(
        "transaction_recorded",
        Some(serde_json::json!({
            "recordId": tx_id.as_str(),
            "kind": "update",
            "version": current_sha.as_str(),
            "changed": next != local_text,
            "remaining": remaining,
        })),
    );

    let after = sync_at(root, user, path, false)?;
    let final_text = if next != local_text {
        next.as_str()
    } else {
        local_text.as_str()
    };
    let final_tail = runtime::provenance::parse(final_text);
    let facts_after =
        runtime::situation::local_facts_of(root, path, Some(final_text), final_tail.as_ref()).ok();
    op.stage(
        "result_after",
        Some(serde_json::json!({
            "identityId": merge.identity_id.as_str(),
            "shaAfter": runtime::download_tx::hex_sha256(final_text.as_bytes()),
            "recordIdAfter": facts_after.as_ref().and_then(|f| f.record_id.clone()),
            "compat": facts_after.as_ref().map(|f| f.compatibility.is_some()),
            "source": facts_after.as_ref().and_then(|_| merge.compat_source.clone()),
            "pending": after.pending_count,
            "cloudReady": after.cloud_ready,
        })),
    );
    Ok(after)
}

/// 云端当前版的正文 + 它在目录里的路径（来源记录那行 `based_on` 写它）。
///
/// 只在本机找（与 [`sync_at`] 同一条：读命令不发网络）。
fn current_cloud_at(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
) -> Result<Option<(String, String)>, AppError> {
    let catalog = runtime::load_released_catalog(root)?;
    let text = runtime::local::read_text(user, path)?;
    let lineage = runtime::provenance::parse(&text);
    let Some(file) = cloud_file_of(&catalog, &text, lineage.as_ref()) else {
        return Ok(None);
    };
    let cloud_path = file.path.clone();
    Ok(cloud_text_for(root, file, false)?.map(|t| (t, cloud_path)))
}

fn kind_text(kind: ParamDecisionKind) -> &'static str {
    match kind {
        ParamDecisionKind::Adopt => "adopt",
        ParamDecisionKind::Hold => "hold",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presetdata::registry::{ParamDef, ParamRegistry};
    use crate::runtime::catalog::Catalog;

    fn repo_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("src-tauri 上面就是仓库根")
            .to_path_buf()
    }

    fn catalog() -> Catalog {
        Catalog::build_from_repo(&repo_root()).expect("真目录构建不出来")
    }

    /// 带上摘要的目录：随包那一份**故意不登记 sha**（见 `CatalogFile`），
    /// 而"云端当前版是谁"这件事在逐参数更新里必须知道 —— 所以判据里现算一遍写进去。
    fn catalog_with_shas() -> Catalog {
        let mut catalog = catalog();
        for f in catalog.files.iter_mut() {
            if f.kind != runtime::catalog::kind::PRESET {
                continue;
            }
            let Ok(bytes) = std::fs::read(repo_root().join("preset-data/production").join(&f.path))
            else {
                continue;
            };
            f.sha256 = Some(crate::runtime::catalog::hex(&Sha256::digest(&bytes)));
            f.size = Some(bytes.len() as u64);
        }
        catalog
    }

    fn defs() -> Vec<ParamDef> {
        ParamRegistry::load_from(&repo_root().join("presets"))
            .expect("读字段定义")
            .params()
            .to_vec()
    }

    /// 交付目录里的一份预设：`(文件名, 正文)`。
    ///
    /// 按目录索取的**第一份**，不点名 —— 业务改版本 id、改产物文件名时这里跟着走。
    /// 判据要的是「逐参数同步对一份真实交付预设算得对」，不是「它叫某个固定名字」。
    fn a_delivery_preset(c: &Catalog) -> (String, String) {
        let f = c
            .files
            .iter()
            .find(|f| f.kind == runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        let text =
            std::fs::read_to_string(repo_root().join("preset-data/production").join(&f.path))
                .expect("读交付预设");
        (f.file_name.clone(), text)
    }

    /// 归属归一化：头里写小写 `fast`，目录里是 `FAST` —— 大小写无关地对上
    #[test]
    fn owner_normalizes_case_against_the_catalog() {
        let c = catalog();
        let text = "# machine: a1\n# variant: standard\n[toolhead]\noffset_x = -1\n";
        let (m, v) = owner_of(&c, text, None);
        assert_eq!(m.as_deref(), Some("A1"));
        assert_eq!(v.as_deref(), Some("STANDARD"));
    }

    /// 头里认不出就回落到**来源记录**里那份的归属（不猜）
    #[test]
    fn owner_falls_back_to_the_source_record() {
        let c = catalog();
        let (name, _) = a_delivery_preset(&c);
        let f = c
            .files
            .iter()
            .find(|f| f.file_name == name)
            .expect("目录里有这份");
        let body = "[toolhead]\noffset_x = -1\n";
        let text = runtime::provenance::commit_text(body, &format!("delivery/mkp/presets/{name}"));
        let source = runtime::provenance::parse(&text);
        let (m, v) = owner_of(&c, &text, source.as_ref());
        assert_eq!(
            m.as_deref(),
            Some(f.machine_id.as_str()),
            "归属要按来源记录归到目录里登记的那台机型"
        );
        assert_eq!(
            v.as_deref(),
            Some(f.version_id.as_str()),
            "版本要与目录登记的一致"
        );
    }

    /// 云端那一份按**来源记录里那一份**认（不该被这份自己的归属带偏）
    #[test]
    fn the_official_file_comes_from_the_source_record() {
        let c = catalog();
        let (source_name, _) = a_delivery_preset(&c);
        // 文件头写**另一份**的身份，来源记录写 source_name —— 两者不同才验得出优先级
        let other = c
            .files
            .iter()
            .find(|f| f.kind == runtime::catalog::kind::PRESET && f.file_name != source_name)
            .expect("交付目录里不该只有一份预设");
        let body = format!(
            "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
            other.machine_id, other.version_id
        );
        let text =
            runtime::provenance::commit_text(&body, &format!("delivery/mkp/presets/{source_name}"));
        let source = runtime::provenance::parse(&text);
        let f = cloud_file_of(&c, &text, source.as_ref()).expect("该认出来源那一份");
        assert_eq!(
            f.file_name, source_name,
            "来源记录优先于这份自己的归属 —— 认错了会拿错对照版本"
        );
    }

    /// 没有来源记录：退回这份自己的归属 —— 于是导入的云端原件也认得自己对应哪一版
    #[test]
    fn without_a_source_record_the_owner_decides() {
        let c = catalog();
        let (name, _) = a_delivery_preset(&c);
        let f = c
            .files
            .iter()
            .find(|f| f.file_name == name)
            .expect("目录里有这份");
        let text = format!(
            "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -1\n",
            f.machine_id, f.version_id
        );
        let got = cloud_file_of(&c, &text, None).expect("该按归属认出来");
        assert_eq!(
            got.file_name, name,
            "没有来源记录时按文件头归属认，认得回同一份"
        );
    }

    /// 一份真目录 + 一份真预设正文：三方账算得出来，且「我改过的那一项」没被云端顶掉
    #[test]
    fn a_sync_report_finds_the_changed_param() {
        let defs = defs();
        let (_, cloud) = a_delivery_preset(&catalog());

        let mut new_values = param_alg::read_param_values(&cloud, &defs).unwrap();
        let key = "toolhead.offset.x";
        let old_value = new_values.get(key).cloned().expect("这一项该有值");
        /* 云端改了一项（模拟新版），本地那份写的是自己的值 */
        let changed = format!("{old_value}9");
        new_values.insert(key.to_owned(), changed.clone());

        let mut old_map = BTreeMap::new();
        old_map.insert(key.to_owned(), old_value);
        let mut by_sha = BTreeMap::new();
        by_sha.insert("old".to_owned(), old_map);
        by_sha.insert("new".to_owned(), new_values);
        let mut local = BTreeMap::new();
        local.insert(key.to_owned(), "7.5".to_owned());

        let (entries, pending) = param_sync::diff(&SyncInput {
            defs: &defs,
            local: &local,
            decisions: &BTreeMap::new(),
            based_on_sha256: Some("old"),
            current_sha256: Some("new"),
            by_sha: &by_sha,
            origins: &BTreeMap::new(),
        });

        assert_eq!(pending, 1, "只有那一项该进待处理");
        let e = entries.iter().find(|e| e.key == key).unwrap();
        assert!(e.pending);
        assert_eq!(e.local.as_deref(), Some("7.5"), "本地值不许被顶掉");
        assert_eq!(e.cloud_new.as_deref(), Some(changed.as_str()));
    }

    #[test]
    fn an_owned_attribution_file_is_not_compared_with_the_cloud() {
        let w = World::new();
        let marked =
            preset::provenance::mark_own_attribution(&w.local_text(), Some("A1"), Some("FAST"));
        runtime::local::write_text(&w.user, LOCAL, &marked).unwrap();

        let report = w.sync();
        assert!(report.own_attribution);
        assert_eq!(report.pending_count, 0);
        assert!(report.entries.is_empty());
        assert!(!report.cloud_ready);
        assert!(
            apply_at(&w.root, &w.user, LOCAL, &[]).is_err(),
            "脱离后连直接调「采用」也要拒"
        );
    }

    /* ---------- 「上次云端值」的滚动（2026-10-31） ---------- */

    /// 摆一条只用来测滚动的总账：这一项旧云端 `old`、新云端 `new`、记录 `origin`。
    fn sync_book(old: &str, new: &str, origin: Option<&str>) -> PresetParamSyncDto {
        PresetParamSyncDto {
            path: "presets-local/A1.toml".to_owned(),
            file_name: "A1.toml".to_owned(),
            machine_id: None,
            version_id: None,
            cloud_file_name: None,
            based_on_release_time: None,
            based_on_release_version: None,
            current_release_time: None,
            current_release_version: None,
            current_sha256: Some("sha-b".to_owned()),
            cloud_ready: true,
            own_attribution: false,
            version_advanced: true,
            pending_count: 1,
            entries: vec![ParamSyncEntryDto {
                key: "toolhead.offset.x".to_owned(),
                local: Some("-2".to_owned()),
                baseline_old: Some(old.to_owned()),
                cloud_new: Some(new.to_owned()),
                pending: true,
                conflict: true,
                decided: None,
                origin: origin.map(str::to_owned),
            }],
            notes: None,
        }
    }

    /// 云端把这一项改了 ⇒ 记录滚成**被换下来的那一版**（不是"我改的值"）
    #[test]
    fn rolling_takes_the_version_being_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let mut cloud = BTreeMap::new();
        cloud.insert("toolhead.offset.x".to_owned(), "-0.9".to_owned());

        roll_origins(
            tmp.path(),
            "presets-local/A1.toml",
            &sync_book("-0.5", "-0.9", Some("-1")),
            Some("sha-a"),
            &cloud,
        )
        .unwrap();

        let got =
            crate::runtime::app_state::param_origins(tmp.path(), "presets-local/A1.toml").unwrap();
        assert_eq!(
            got["toolhead.offset.x"].value, "-0.5",
            "滚的是旧云端那一侧，不是用户改的值，也不是新值"
        );
        assert_eq!(
            got["toolhead.offset.x"].sha256.as_deref(),
            Some("sha-a"),
            "摘要跟着记下来（排查用）"
        );
    }

    /// 这一项云端**没改** ⇒ 一个字不写（用户手改时记下的那版必须留着）
    #[test]
    fn rolling_leaves_unchanged_params_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let mut cloud = BTreeMap::new();
        cloud.insert("toolhead.offset.x".to_owned(), "-0.9".to_owned());

        roll_origins(
            tmp.path(),
            "presets-local/A1.toml",
            &sync_book("-0.9", "-0.9", Some("-1")),
            Some("sha-a"),
            &cloud,
        )
        .unwrap();

        let got =
            crate::runtime::app_state::param_origins(tmp.path(), "presets-local/A1.toml").unwrap();
        assert!(
            got.is_empty(),
            "没有差异就不该动记录（它还是用户改值那一刻记下的 -1）"
        );
    }

    /* ---------- 端到端：摆一个真世界，走一遍场景 A–E ---------- */

    /// 「我改的那一项」—— 用它当整条链上的那一个参数
    const KEY: &str = "toolhead.offset.x";
    /// 演示用的用户文件名
    const LOCAL: &str = "presets-local/本地 A1.toml";

    /// 一个摆得出来的世界：真目录（真注册表 + 9 份交付件的清单）+ 基准区 + 本地那份。
    ///
    /// 云端"当前版"和"我这份当初基于的那一版"都从**仓库里那份真交付件**派生
    /// （后者用同一个保真写口改一项）—— 不是手编两段 TOML。
    struct World {
        /// 名字带下划线是因为它**只用来占住这个临时目录**（删了就没了）
        _dir: tempfile::TempDir,
        root: std::path::PathBuf,
        user: std::path::PathBuf,
        /// 云端当前版的正文与摘要
        current_text: String,
        current_sha: String,
        /// 我这份当初基于的那一版（= 云端当前版改过 `KEY` 的那一份）
        based_text: String,
        /// 云端那一份在目录里的身份。按目录取第一份填进来，**不写死名字** ——
        /// 业务改版本 id 时这些跟着走，断言只比对「同一次取到的三者」。
        cloud_name: String,
        cloud_machine: String,
        cloud_version: String,
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().to_path_buf();
            let user = root.join("user");
            std::fs::create_dir_all(user.join("presets-local")).unwrap();

            let defs = defs();
            /* 这一份目录代表"云端发布出来的那一版"，所以带上发布时刻 ——
            「云端当前版」那一格读的就是它（2026-11-04 起）。 */
            let mut catalog = catalog_with_shas();
            catalog.published_at = Some("2026-11-01T00:00:00Z".to_owned());
            crate::fsx::atomic::atomic_write(
                &root.join("catalog.json"),
                catalog.to_pretty_json().unwrap().as_bytes(),
            )
            .unwrap();
            let (cloud_name, current_text) = a_delivery_preset(&catalog);
            let cloud_label = format!("delivery/mkp/presets/{cloud_name}");
            let entry = catalog
                .files
                .iter()
                .find(|f| f.file_name == cloud_name)
                .unwrap_or_else(|| panic!("目录里该登记着 {cloud_name}"));
            let cloud_machine = entry.machine_id.clone();
            let cloud_version = entry.version_id.clone();
            let current_sha = entry
                .expected_sha()
                .unwrap_or_else(|| panic!("目录里该登记着 {cloud_name} 的摘要"))
                .to_owned();
            runtime::content::ensure(&root, &current_sha, current_text.as_bytes()).unwrap();

            /* 我这份当初基于的那一版：云端当前版把这一项改成别的（同一个保真写口） */
            let based_text =
                param_alg::apply_param_edits(&current_text, &defs, &[FieldEdit::new(KEY, "-2")])
                    .unwrap();
            let based_sha = runtime::provenance::sha256_hex(&based_text);
            runtime::content::ensure(&root, &based_sha, based_text.as_bytes()).unwrap();

            /*
             * ★ 我那份的来源身份**完整**（平台 / 仓库 / 分支 / 发布线 / 序号 / 版本时间 /
             * 摘要）：真实下载会在那一刻把这些写进文件尾部。只写一半时判定必然
             * 走「说不清」—— 那正是这条判据要覆盖的另一档（见缺失身份那条测试）。
             */
            /* 当前生效源身份（测试环境可能注入了默认构建源）；来源记录与它对齐，
             * 这样分支守卫（实例更新线 = 当前分支）在测试里也成立。 */
            let identity = runtime::source::current_identity(&root)
                .ok()
                .flatten()
                .unwrap_or_else(|| crate::runtime::source_identity::SourceIdentity {
                    platform: "github".to_owned(),
                    repo: "mucoreben/mkpsupportease".to_owned(),
                    git_ref: "main".to_owned(),
                });
            let version = preset::model::SourceRef {
                file: Some(cloud_label.clone()),
                platform: Some(identity.platform.clone()),
                repo: Some(identity.repo.clone()),
                branch: Some(identity.git_ref.clone()),
                at: Some("2026-10-31T00:00:00Z".to_owned()),
                sha256: Some(based_sha.clone()),
                catalog: Some("support-ease".to_owned()),
                revision: Some("rev-1".to_owned()),
                ..preset::model::SourceRef::default()
            };
            let copy = runtime::provenance::copy_from_cloud(
                &based_text,
                preset::model::SourceRef {
                    kind: Some("download".to_owned()),
                    ..version.clone()
                },
                version,
            );
            /* 我那份 = 基于那一版 + 我自己把它改成 -5（场景 B：改过的值不许被顶掉） */
            let local =
                param_alg::apply_param_edits(&copy, &defs, &[FieldEdit::new(KEY, "-5")]).unwrap();
            crate::fsx::atomic::atomic_write(&user.join(LOCAL), local.as_bytes()).unwrap();

            /* 真实下载会在 `run/provenance.json` 记一笔「下载那一刻目录的 publishedAt」。
            测试也走这本真账 —— 「基于哪一版」不能只靠文件头（新产物没有 release_time）。 */
            std::fs::create_dir_all(root.join("run")).unwrap();
            let stamp = crate::runtime::source_ledger::CatalogStamp {
                release_tag: Some("preset-v0.0.1.7"),
                release_version: Some("0.0.1.7"),
                source_channel: None,
                catalog_id: Some("support-ease"),
                revision: "rev-1",
                published_at: Some("2026-10-31T00:00:00Z"),

                client_version: None,
                build_fingerprint: None,
                matched_release_version: None,
                fallback_from_version: None,
                fallback_reason: None,
            };
            crate::runtime::source_ledger::record_download(
                &root,
                LOCAL,
                Some(&identity),
                &cloud_name,
                &stamp,
                Some(based_sha.as_str()),
            )
            .unwrap();

            Self {
                _dir: dir,
                root,
                user,
                current_text,
                current_sha,
                based_text,
                cloud_name,
                cloud_machine,
                cloud_version,
            }
        }

        fn sync(&self) -> PresetParamSyncDto {
            sync_at(&self.root, &self.user, LOCAL, false).unwrap()
        }

        fn at(&self, key: &str) -> ParamSyncEntryDto {
            self.sync()
                .entries
                .into_iter()
                .find(|e| e.key == key)
                .expect("这一项该在结果里")
        }

        fn local_text(&self) -> String {
            runtime::local::read_text(&self.user, LOCAL).unwrap()
        }

        /// 摆一份"下载那一刻"的默认（等价于真实下载落盘后的 `refresh_origin_copy`）
        fn install_baseline(&self, text: &str) {
            let p = crate::runtime::baseline::origin_path(&self.root, LOCAL).unwrap();
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            crate::fsx::atomic::atomic_write(&p, text.as_bytes()).unwrap();
        }

        fn baseline(&self) -> Option<String> {
            crate::runtime::baseline::read_origin_copy(&self.root, LOCAL).unwrap()
        }

        /// 云端当前版里某一项的值。
        ///
        /// 正文取自"目录里第一份预设"，值随那一份走 —— 断言比这个，不写死具体数字。
        fn cloud_value(&self, key: &str) -> String {
            param_alg::read_param_values(&self.current_text, &defs())
                .expect("云端正文该读得出来")
                .get(key)
                .unwrap_or_else(|| panic!("云端正文里该有 {key}"))
                .clone()
        }

        fn decide(&self, key: &str, kind: &str) -> PresetParamSyncDto {
            apply_at(
                &self.root,
                &self.user,
                LOCAL,
                &[ParamDecisionDto {
                    param_key: key.to_owned(),
                    kind: kind.to_owned(),
                    snapshot: None,
                }],
            )
            .unwrap()
        }

        /// 云端再发一版：把 `KEY` 改成 `next`，并把目录里的摘要推进过去
        fn publish(&self, next: &str) {
            let defs = defs();
            let text = param_alg::apply_param_edits(
                &self.current_text,
                &defs,
                &[FieldEdit::new(KEY, next)],
            )
            .unwrap();
            self.publish_text(text);
        }

        /// 云端发一版**任意正文**（注释级变更那种：值一项都没动，摘要照样变）
        fn publish_text(&self, text: String) {
            let sha = runtime::provenance::sha256_hex(&text);
            runtime::content::ensure(&self.root, &sha, text.as_bytes()).unwrap();
            let mut catalog = catalog_with_shas();
            /* 模拟一次**发布**：发布事件会盖 `publishedAt`（生成不会）。
            来源记录里"基于哪一版"现在读的就是它（2026-11-01 起不再读文件头那个渲染时刻）。 */
            catalog.published_at = Some("2026-11-02T00:00:00Z".to_owned());
            for f in catalog.files.iter_mut() {
                if f.file_name == self.cloud_name {
                    f.sha256 = Some(sha.clone());
                    f.size = Some(text.len() as u64);
                }
            }
            crate::fsx::atomic::atomic_write(
                &self.root.join("catalog.json"),
                catalog.to_pretty_json().unwrap().as_bytes(),
            )
            .unwrap();
        }
    }

    /// 场景 A/B：云端改过的那一项进待处理；**我改过的值（-5）一个字没动**
    #[test]
    fn scenario_a_and_b_an_update_shows_up_without_touching_my_value() {
        let w = World::new();
        let report = w.sync();
        assert_eq!(report.pending_count, 1, "只有云端改过的那一项：{report:?}");
        assert!(report.version_advanced, "云端换版了");
        assert_eq!(
            report.cloud_file_name.as_deref(),
            Some(w.cloud_name.as_str())
        );
        assert_eq!(
            report.machine_id.as_deref(),
            Some(w.cloud_machine.as_str()),
            "机型要认回目录里登记的那台"
        );
        assert_eq!(
            report.version_id.as_deref(),
            Some(w.cloud_version.as_str()),
            "版本要认回目录里登记的那一版"
        );
        assert_eq!(
            report.based_on_release_time.as_deref(),
            Some("2026-10-31T00:00:00Z"),
            "「基于哪一版」取来路账里下载那一刻的目录发布时刻（不是写盘记录）"
        );
        assert_eq!(
            report.current_release_time.as_deref(),
            Some("2026-11-01T00:00:00Z"),
            "「云端当前版」取当前目录的 publishedAt —— 与「基于哪一版」是两个版本各自的时间"
        );

        let e = w.at(KEY);
        assert!(e.pending);
        assert_eq!(e.local.as_deref(), Some("-5"), "本地值不许被顶掉");
        assert_eq!(
            e.baseline_old.as_deref(),
            Some("-2"),
            "云端旧值 = 我处理到的那一版"
        );
        assert_eq!(
            e.cloud_new.as_deref(),
            Some(w.cloud_value(KEY).as_str()),
            "云端新值 = 目录里那一份正文的原值"
        );
        assert_eq!(e.decided, None, "还没处理过");
    }

    /// 场景 D：采用 = 文件里那一项写成云端新值 + 水位推到当前版；之后不再挂着
    #[test]
    fn scenario_d_adopting_writes_the_new_value_and_retires_the_flag() {
        let w = World::new();
        let after = w.decide(KEY, "adopt");
        assert_eq!(after.pending_count, 0, "处理过就不该再挂着");

        let cloud_new = w.cloud_value(KEY);
        let e = after.entries.iter().find(|e| e.key == KEY).unwrap();
        assert_eq!(e.decided, Some("adopt"));
        assert_eq!(
            e.local.as_deref(),
            Some(cloud_new.as_str()),
            "文件里那一项该是云端新值"
        );

        /* 文件真的被改了，而且**只改了那一行**（保真：注释 / 别的行一个字不动） */
        let text = w.local_text();
        assert!(
            text.contains(&format!("offset_x = {cloud_new}")),
            "\n{text}"
        );
        let edited = text
            .lines()
            .find(|l| l.trim_start().starts_with("offset_x ="))
            .expect("offset_x 那一行还在");
        assert!(edited.contains('#'), "行尾注释要留着：{edited}");
        assert_eq!(
            param_alg::read_param_values(&text, &defs()).unwrap()[KEY],
            cloud_new
        );
    }

    /// **全部采用** ⇒ 合并结果与云端当前版逐字节一致，默认跟着换成新版
    #[test]
    fn adopting_everything_refreshes_the_baseline() {
        let w = World::new();
        w.install_baseline(&w.based_text);

        w.decide(KEY, "adopt");

        let after = w.baseline().expect("全采用之后该有默认");
        assert_eq!(
            runtime::provenance::strip_for_compare(&after),
            runtime::provenance::strip_for_compare(&w.current_text),
            "全采用：默认换成云端当前版"
        );
        assert_ne!(after, w.based_text, "不再是下载时那一版");
    }

    /// ★ **整份接受不会把来源身份与旧履历抹掉**（2026-11-13 真机 bug）。
    ///
    /// `skeleton` 是云端正文、里面没有 `[mkp_source]`；曾经直接 `record_version(&skeleton)`，
    /// `append_version` parse 成空 ⇒ 新建一份只剩最新的记录，`origin` 与旧条目一起消失。
    #[test]
    fn adopting_keeps_the_origin_and_the_old_history() {
        let w = World::new();
        w.install_baseline(&w.based_text);
        let before = runtime::provenance::parse(&w.local_text()).expect("起始那份有来源记录");
        assert!(!before.history.is_empty(), "起始就该有一条履历");

        w.decide(KEY, "adopt");

        let after = runtime::provenance::parse(&w.local_text()).expect("更新后仍有来源记录");
        assert!(after.origin.is_some(), "origin（从哪来 / 哪个分支）不许丢");
        assert!(
            after.history.len() > before.history.len(),
            "新的一条是追加，不是覆盖：{:?}",
            after.history
        );
        assert_eq!(
            after.history.first().map(|v| v.release_tag.clone()),
            before.history.first().map(|v| v.release_tag.clone()),
            "旧条目原样保留"
        );
        assert!(
            !after.own_attribution,
            "采用云端新版不该凭空给用户改归属的标记"
        );
    }

    /// **保留我的值** ⇒ 合出来的是混合体，不算默认；默认仍是上一次真正用上的那版
    #[test]
    fn holding_my_value_does_not_refresh_the_baseline() {
        let w = World::new();
        w.install_baseline(&w.based_text);

        w.decide(KEY, "hold");

        assert_eq!(
            w.baseline().as_deref(),
            Some(w.based_text.as_str()),
            "没采用就不算默认 —— 恢复默认值仍回到下载时那一版"
        );
        assert_ne!(
            runtime::provenance::strip_for_compare(&w.local_text()),
            runtime::provenance::strip_for_compare(&w.current_text),
            "文件确实不是云端原文（保留了 -5）"
        );
    }

    /// 场景 C：保持 = **这一项还是我原来的值** + 水位推到当前版；之后同一版不再待处理
    ///
    /// （2026-10-20：写那一趟改成「以云端当前版为底重写」，所以文件不再是"一个字节都不动" ——
    /// 动的只有注释 / 时间戳 / 新字段 / 来源记录，**值**必须还是我原来那个。）
    #[test]
    fn scenario_c_holding_keeps_my_value() {
        let w = World::new();
        let after = w.decide(KEY, "hold");

        assert_eq!(after.pending_count, 0);
        assert_eq!(
            after.entries.iter().find(|e| e.key == KEY).unwrap().decided,
            Some("hold")
        );
        assert_eq!(
            param_alg::read_param_values(&w.local_text(), &defs()).unwrap()[KEY],
            "-5",
            "保持 = 这一项还是我原来的值"
        );
    }

    /// **勾一项就只算一项**：三选一之后剩下两项仍在待处理里。
    ///
    /// 云端这一版改了三项，用户只采用其中一项 ⇒ 待处理还剩两项、来源记录不推进、
    /// 仍然「有新版」—— 界面可以再打开、再选一次。面板只交勾选项，没勾的不进 decisions。
    #[test]
    fn adopting_one_of_three_leaves_the_other_two_pending() {
        let w = World::new();
        /* 云端发一版：三项都动（x 是场景里那一项，y / z 只是凑出"三选一"） */
        let defs = defs();
        let text = param_alg::apply_param_edits(
            &w.current_text,
            &defs,
            &[
                FieldEdit::new(KEY, "1.5"),
                FieldEdit::new("toolhead.offset.y", "30.5"),
                FieldEdit::new("toolhead.offset.z", "5.5"),
            ],
        )
        .unwrap();
        w.publish_text(text);

        let before = w.sync();
        assert_eq!(before.pending_count, 3, "三项都该挂着：{before:?}");

        /* 界面上「勾一项」交回来的就这一条（未勾的不进 decisions） */
        let after = w.decide(KEY, "adopt");
        assert_eq!(after.pending_count, 2, "没勾的两项继续待处理");
        assert!(after.version_advanced, "没接受完就不许说已对齐到云端当前版");
        for key in ["toolhead.offset.y", "toolhead.offset.z"] {
            let e = after
                .entries
                .iter()
                .find(|e| e.key == key)
                .expect("该在结果里");
            assert!(e.pending, "{key} 该继续待处理");
            assert_eq!(e.decided, None, "{key} 没表态过");
        }
        /* 采用了的那一项真写进去了 */
        assert_eq!(
            param_alg::read_param_values(&w.local_text(), &defs).unwrap()[KEY],
            "1.5"
        );

        /* 更新事务把本次选择结果固定下来（旧记录没有这一格，新记录必须有） */
        let store = runtime::identity::load(&w.root).unwrap();
        let ident = store
            .iter()
            .find(|i| {
                runtime::identity::resolve_path(std::slice::from_ref(i), LOCAL, None, None)
                    .is_some()
            })
            .expect("更新后该有身份记录");
        let tx = ident.latest_transaction().expect("部分更新也要落事务");
        assert!(tx.partial);
        let detail = tx.update_detail.as_ref().expect("事务要带选择快照");
        assert_eq!(detail.selected_count, 1);
        assert_eq!(detail.unsettled_count, 2);
        assert_eq!(detail.total_pending, 3);
        assert_eq!(detail.remaining, 2);
        let adopted = detail.items.iter().find(|it| it.key == KEY).unwrap();
        assert_eq!(adopted.decision, "adopt");
        assert_eq!(adopted.final_value.as_deref(), Some("1.5"));
        let untouched = detail
            .items
            .iter()
            .find(|it| it.key == "toolhead.offset.y")
            .expect("未表态项也要列出来");
        assert_eq!(untouched.decision, "unsettled");
        assert_eq!(untouched.final_value, untouched.local);
    }

    /// **应用 0 项**（云端只改了注释 / 时间戳）：新注释与新的来源记录进来、
    /// 我的值一个都不动 —— 「有新版」就此收场
    #[test]
    fn applying_zero_items_digests_a_comment_only_release() {
        let w = World::new();
        /* 先把那一项处理掉（保持我的值）—— 于是"云端换版"只剩注释那点差别 */
        assert_eq!(w.decide(KEY, "hold").pending_count, 0);
        /* 值一项都没有变，只多了一行注释 —— 摘要照样变（来源记录比的是全文） */
        w.publish_text(format!("# 这一版只改了注释\n{}", w.current_text));

        let before_history = runtime::provenance::parse(&w.local_text())
            .expect("来源记录还在")
            .history
            .len();
        let before = w.sync();
        assert_eq!(before.pending_count, 0, "值一项都没动：{before:?}");
        assert!(before.version_advanced, "摘要变了 ⇒ 云端换版了");

        let after = apply_at(&w.root, &w.user, LOCAL, &[]).unwrap();
        assert!(
            !after.version_advanced,
            "应用 0 项之后不再挂着「有新版」：{after:?}"
        );
        assert_eq!(after.pending_count, 0);

        let local = w.local_text();
        assert!(
            local.contains("# 这一版只改了注释"),
            "新注释进来了\n{local}"
        );
        assert_eq!(
            param_alg::read_param_values(&local, &defs()).unwrap()[KEY],
            "-5",
            "我的值一个都没被顶掉"
        );
        let source = runtime::provenance::parse(&local).expect("来源记录还在");
        assert_eq!(
            source
                .latest_version()
                .and_then(|v| v.sha256.as_deref())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            after.current_sha256.as_deref(),
            "来源版本推到云端当前版 —— 这就是「有新版」消失的根据"
        );
        assert_eq!(
            source.history.len(),
            before_history + 1,
            "接整版 = **追加**一条（旧条目原样保留；2026-11-13 之前被覆盖成 1 条）"
        );
        let store = runtime::identity::load(&w.root).unwrap();
        let ident = store
            .iter()
            .find(|i| {
                runtime::identity::resolve_path(std::slice::from_ref(i), LOCAL, None, None)
                    .is_some()
            })
            .expect("应用本版后该有身份记录");
        let tx = ident.latest_transaction().expect("零项应用也落事务");
        let detail = tx.update_detail.as_ref().expect("零项应用也要带选择快照");
        assert_eq!(detail.total_pending, 0);
        assert_eq!(detail.selected_count, 0);
        assert!(detail.items.is_empty());
    }

    /// **「说明与字段」的变化**：云端改了行尾注释、新增了一个字段 ⇒ 同步账里读得到明细
    #[test]
    fn notes_carry_comment_changes_and_added_fields() {
        let w = World::new();
        let edited = w
            .current_text
            .replacen(" # 笔尖偏移", " # 笔尖偏移（新版）", 1)
            .replacen(
                "[toolhead]\n",
                "[toolhead]\ncloud_only_field = 1 # 云端新字段\n",
                1,
            );
        assert_ne!(edited, w.current_text, "夹具必须真的改到正文");
        w.publish_text(edited);

        let sync = w.sync();
        let notes = sync.notes.expect("这一版有说明/字段变化，该给明细");
        assert!(
            notes.comments.iter().any(|c| c.after.contains("新版")),
            "注释改动要列出来：{notes:?}"
        );
        assert!(
            notes
                .added_fields
                .iter()
                .any(|k| k == "toolhead.cloud_only_field"),
            "云端新增字段要列出来：{notes:?}"
        );
    }

    /// **云端新增的字段**跟着新版进来（本地那份里本来没有它）
    #[test]
    fn a_brand_new_cloud_field_comes_in_with_the_new_version() {
        let w = World::new();
        let defs = defs();
        /* 我这份里本来没有这一项（先删掉），云端新版里有它 */
        let local = w.local_text();
        let without = remove_line(&local, "offset_y");
        crate::fsx::atomic::atomic_write(&w.user.join(LOCAL), without.as_bytes()).unwrap();
        assert!(
            !param_alg::read_param_values(&w.local_text(), &defs)
                .unwrap()
                .contains_key(K2),
            "这一项现在不在我这份里"
        );

        let after = apply_at(&w.root, &w.user, LOCAL, &[]).unwrap();
        let values = param_alg::read_param_values(&w.local_text(), &defs).unwrap();
        assert_eq!(
            values.get(K2).map(String::as_str),
            after
                .entries
                .iter()
                .find(|e| e.key == K2)
                .and_then(|e| e.cloud_new.as_deref()),
            "云端新增的字段照云端的值进来"
        );
    }

    /** 另一项参数（"云端新增字段"那条要用） */
    const K2: &str = "toolhead.offset.y";

    /// 删掉含这个片段的那一行（摆"我这份里没有这一项"用）
    fn remove_line(text: &str, needle: &str) -> String {
        text.lines()
            .filter(|l| !l.contains(needle))
            .map(|l| format!("{l}\n"))
            .collect()
    }

    /// 场景 C（续）/ E：云端又发一版 —— 旧值取「我处理到的那一版」，本地值还是我保持的那个
    #[test]
    fn scenario_e_the_next_release_compares_against_my_watermark() {
        let w = World::new();
        assert_eq!(w.decide(KEY, "hold").pending_count, 0, "先处理掉这一版");

        /* 云端再改一次这一项 */
        w.publish("-9");

        let report = w.sync();
        assert_eq!(report.pending_count, 1, "云端又改了这一项");
        let held = w.cloud_value(KEY);
        let e = report.entries.iter().find(|e| e.key == KEY).unwrap();
        assert!(e.pending);
        assert_eq!(
            e.baseline_old.as_deref(),
            Some(held.as_str()),
            "旧值 = 上次处理到的那一版（不是我最初来源记录里那一版）"
        );
        assert_eq!(e.cloud_new.as_deref(), Some("-9"));
        assert_eq!(
            e.local.as_deref(),
            Some("-5"),
            "本地值还是我保持下的那个（= 我那份文件里写着的）"
        );
    }

    /// 水位是**逐项**的：同一份里一项处理过、另一项没处理，两边各自算各自的
    #[test]
    fn the_watermark_is_per_param() {
        let w = World::new();
        let defs = defs();
        /* 云端再改第二项：于是这一份上有两项待处理 */
        let next = param_alg::apply_param_edits(
            &w.current_text,
            &defs,
            &[FieldEdit::new("toolhead.offset.y", "19")],
        )
        .unwrap();
        let sha = runtime::provenance::sha256_hex(&next);
        runtime::content::ensure(&w.root, &sha, next.as_bytes()).unwrap();
        let mut catalog = catalog_with_shas();
        for f in catalog.files.iter_mut() {
            if f.file_name == w.cloud_name {
                f.sha256 = Some(sha.clone());
            }
        }
        crate::fsx::atomic::atomic_write(
            &w.root.join("catalog.json"),
            catalog.to_pretty_json().unwrap().as_bytes(),
        )
        .unwrap();

        let report = w.sync();
        assert_eq!(report.pending_count, 2, "两项都改了：{report:?}");

        /* 只处理掉第一项 */
        let after = w.decide(KEY, "adopt");
        assert_eq!(after.pending_count, 1, "第二项还等着");
        let second = after
            .entries
            .iter()
            .find(|e| e.key == "toolhead.offset.y")
            .unwrap();
        assert!(second.pending);
        assert_eq!(second.decided, None, "它没被处理过");
        let y_old = w.cloud_value("toolhead.offset.y");
        assert_eq!(
            second.baseline_old.as_deref(),
            Some(y_old.as_str()),
            "它的旧值仍取来源记录里那一版（没被第一项的水位带跑）"
        );
    }

    /// 来源记录里那份**不在目录里**时退回这份自己的归属 —— 仍然认得出对应哪一版云端。
    ///
    /// 这条测试只抹掉「来源指向哪一份」，所以能断言的只有**认得出云端那一份**。
    ///
    /// 为什么这里 `pending_count == 0`：逐项旧值取自基线那一版的正文
    /// （`based_on_sha256` 指向的那一版）。在这条夹具里来源记录被换成了一个
    /// 只有文件名、没有摘要的写法，基线就取不到 ⇒ 每一项都「比不出来」，
    /// 少了的是**基线**，不是归属。**不许**为了让这条变绿去拿写盘时间 / 目录时间补基线。
    #[test]
    fn a_missing_source_file_falls_back_to_the_own_attribution() {
        let w = World::new();
        let text = runtime::provenance::commit_text(&w.based_text, "mkp/presets/不存在的预设.toml");
        crate::fsx::atomic::atomic_write(&w.user.join(LOCAL), text.as_bytes()).unwrap();

        let report = w.sync();
        assert_eq!(
            report.cloud_file_name.as_deref(),
            Some(w.cloud_name.as_str()),
            "来源那一份不在目录里 ⇒ 退回归属，仍然认得出云端对应哪一份"
        );
        assert!(
            report.cloud_ready,
            "云端当前版的正文在本机（目录里登记的那一份）"
        );
        assert_eq!(
            report.pending_count, 0,
            "没有基线那一版 ⇒ 比不出来就不报（不猜旧值）"
        );
    }

    /// 连归属都认不出（头里的机型不在目录里、也没有来源记录）⇒ 一项都不报，也不报错
    #[test]
    fn a_preset_that_maps_to_no_official_file_is_not_an_error() {
        let w = World::new();
        let text = w
            .based_text
            .replace("# machine: A1", "# machine: 不存在的机型");
        crate::fsx::atomic::atomic_write(&w.user.join(LOCAL), text.as_bytes()).unwrap();

        let report = w.sync();
        assert_eq!(report.pending_count, 0);
        assert!(report.cloud_file_name.is_none());
        assert!(!report.cloud_ready);
    }

    /// 采用一个**云端新版还没取回来**的项：如实报错，不许"记了水位、值却没写"
    #[test]
    fn adopting_before_the_official_bytes_are_here_is_an_error() {
        let w = World::new();
        /* 把云端当前版的基准抽掉（模拟"这一版还没取回来"） */
        std::fs::remove_file(runtime::content::content_path(&w.root, &w.current_sha)).unwrap();
        let report = w.sync();
        assert!(!report.cloud_ready);
        assert_eq!(report.pending_count, 0, "拿不到新值就不许报待处理");

        let err = apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: KEY.to_owned(),
                kind: "adopt".to_owned(),
                snapshot: None,
            }],
        )
        .unwrap_err();
        assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
        assert!(
            runtime::app_state::param_decisions(&w.root, LOCAL)
                .unwrap()
                .is_empty(),
            "一项水位都不许留下"
        );
    }

    /// 认不出的处理方式 / 不存在的参数：都拒绝（不让界面写出第三种决定来）
    #[test]
    fn an_unknown_decision_or_param_is_refused() {
        let w = World::new();
        let bad_kind = apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: KEY.to_owned(),
                kind: "随便".to_owned(),
                snapshot: None,
            }],
        )
        .unwrap_err();
        assert_eq!(bad_kind.code, crate::error::ErrorCode::InvalidArgument);

        let bad_key = apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: "没有.这个参数".to_owned(),
                kind: "adopt".to_owned(),
                snapshot: None,
            }],
        )
        .unwrap_err();
        assert_eq!(bad_key.code, crate::error::ErrorCode::InvalidArgument);
    }

    /// **打开过参数页留下的干净草稿要跟着重写走**（2026-10-20 实测那条）：
    /// 这一趟把文件换成云端骨架之后，草稿也该是新正文 —— 否则列表亮"未保存"、
    /// 再点保存还会把云端带进来的注释改回去。
    #[test]
    fn a_clean_draft_follows_the_rewrite() {
        let w = World::new();
        let clean = runtime::provenance::strip_for_compare(&w.local_text());
        let subject = runtime::state::DraftSubject::local("本地 A1.toml", LOCAL);
        runtime::app_state::set_draft(&w.root, &subject, "旧水位", &clean).unwrap();

        /* 真采用一项才写盘 —— 0 项且不推进来源时文件一个字节不动，谈不上"跟随" */
        apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: KEY.to_owned(),
                kind: "adopt".to_owned(),
                snapshot: None,
            }],
        )
        .unwrap();

        let after = runtime::app_state::draft(&w.root)
            .unwrap()
            .expect("草稿该还在");
        assert_ne!(after.text, clean, "草稿正文要跟着新文件走");
        assert_eq!(
            after.text,
            runtime::provenance::strip_for_compare(&w.local_text()),
            "草稿正文要跟着新文件走"
        );
    }

    /// **全不勾 = 全保持原值**：值一个都不改，但这一版算处理完 ——
    /// 履历推进到云端这一版，`based_on` 从 `outdated` 回到 `current`。
    ///
    /// 这一条钉的是"点了应用却没结束"那个 bug：只交勾上的项，剩下的算没表态，
    /// 来源记录不推进，行上永远挂「有新版本」。
    #[test]
    fn holding_everything_settles_the_update() {
        let w = World::new();

        let sync = sync_at(&w.root, &w.user, LOCAL, false).unwrap();
        let pending: Vec<ParamSyncEntryDto> =
            sync.entries.iter().filter(|e| e.pending).cloned().collect();
        assert!(!pending.is_empty(), "夹具该有一项待处理");

        let decisions: Vec<ParamDecisionDto> = pending
            .iter()
            .map(|e| ParamDecisionDto {
                param_key: e.key.clone(),
                kind: "hold".to_owned(),
                snapshot: None,
            })
            .collect();
        apply_at(&w.root, &w.user, LOCAL, &decisions).unwrap();

        /* 即使一项都没选，选择结果也固定在更新事务里 */
        let store = runtime::identity::load(&w.root).unwrap();
        let ident = store
            .iter()
            .find(|i| {
                runtime::identity::resolve_path(std::slice::from_ref(i), LOCAL, None, None)
                    .is_some()
            })
            .expect("更新后该有身份记录");
        let tx = ident.latest_transaction().expect("更新事务");
        let detail = tx.update_detail.as_ref().expect("全保持也要带选择快照");
        assert_eq!(detail.selected_count, 0);
        assert_eq!(detail.held_count, pending.len());
        assert_eq!(detail.unsettled_count, 0);
        assert!(detail.items.iter().all(|it| it.decision == "hold"));
        let held = detail
            .items
            .iter()
            .find(|it| it.key == KEY)
            .expect("保持项");
        assert_eq!(held.final_value.as_deref(), Some("-5"));
        assert_eq!(held.local.as_deref(), Some("-5"));

        /* 处理完就不该再有待处理项（这一版结清） */
        let after = sync_at(&w.root, &w.user, LOCAL, false).unwrap();
        assert!(
            after.entries.iter().all(|e| !e.pending),
            "全交 hold 之后这一版应当结清"
        );

        /* 值仍是本地那个（-5），云端那个没顶上来 */
        let text = w.local_text();
        assert!(text.contains("-5"), "保持原值：本地值不许被云端顶掉");

        /* 履历推进到云端这一版（摘要对得上），"有新版本"的根就此断掉 */
        let source = runtime::provenance::parse(&text);
        let latest = source
            .as_ref()
            .and_then(|p| p.latest_version())
            .expect("处理完这一版要追加履历");
        assert_eq!(
            latest.sha256.as_deref().map(str::to_ascii_lowercase),
            Some(w.current_sha.to_ascii_lowercase()),
            "履历记的必须是云端这一版"
        );

        /* 判定不再说「有新版本」（夹具目录没有 正式 Tag，细致档位由别的用例覆盖） */
        let catalog = runtime::load_released_catalog(&w.root).unwrap();
        let judge = runtime::local::Judge {
            catalog: &catalog,
            cloud: None,
            space: crate::runtime::data_space::SPACE,
        };
        let v = runtime::local::based_on(&judge, source.as_ref());
        assert_ne!(
            v.based_on,
            runtime::local::BasedOn::Outdated,
            "处理完这一版就不该再报有新版本"
        );
    }

    /// **前端快照保住"决定前的本地值"**：真实保存顺序是先把草稿写回盘（采用的值已经
    /// 进文件），再调应用决定；没有快照时快照里的 local 会变成云端新值、冲突也被抹平。
    #[test]
    fn snapshot_keeps_local_before_and_conflict_when_draft_already_committed() {
        let w = World::new();
        let before = sync_at(&w.root, &w.user, LOCAL, false).unwrap();
        let entry = before.entries.iter().find(|e| e.key == KEY).unwrap();
        let original_local = entry.local.clone().expect("本地值");
        let cloud_new = entry.cloud_new.clone().expect("云端新值");
        assert_ne!(original_local, cloud_new, "夹具必须是冲突/改动项");

        /* 模拟前端保存：先把采用的云端新值写进文件，再把决定交给后端 */
        let drafted = param_alg::apply_param_edits(
            &w.local_text(),
            &defs(),
            &[FieldEdit::new(KEY, &cloud_new)],
        )
        .unwrap();
        runtime::local::write_text(&w.user, LOCAL, &drafted).unwrap();

        apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: KEY.to_owned(),
                kind: "adopt".to_owned(),
                snapshot: Some(ParamDecisionSnapshotDto {
                    local: Some(original_local.clone()),
                    conflict: true,
                }),
            }],
        )
        .unwrap();

        let store = runtime::identity::load(&w.root).unwrap();
        let ident = store
            .iter()
            .find(|i| {
                runtime::identity::resolve_path(std::slice::from_ref(i), LOCAL, None, None)
                    .is_some()
            })
            .expect("身份记录");
        let tx = ident.latest_transaction().expect("更新事务");
        let detail = tx.update_detail.as_ref().expect("选择快照");
        let item = detail.items.iter().find(|it| it.key == KEY).unwrap();
        assert_eq!(item.decision, "adopt");
        assert_eq!(item.local.as_deref(), Some(original_local.as_str()));
        assert!(item.conflict, "冲突分组按决定前快照保留");
        assert_eq!(item.final_value.as_deref(), Some(cloud_new.as_str()));
        assert_eq!(detail.selected_count, 1);
    }

    /// **真改过值的草稿不许被踩**：这一趟如实拒绝，文件一个字节不动 ——
    /// 悄悄换掉就成了"用户的字 + 云端新版"揉出来的中间态。
    #[test]
    fn a_changed_draft_blocks_the_rewrite() {
        let w = World::new();
        let before = w.local_text();
        let clean = runtime::provenance::strip_for_compare(&before);
        let changed =
            param_alg::apply_param_edits(&clean, &defs(), &[FieldEdit::new(KEY, "-9")]).unwrap();
        let subject = runtime::state::DraftSubject::local("本地 A1.toml", LOCAL);
        runtime::app_state::set_draft(&w.root, &subject, "旧水位", &changed).unwrap();

        let err = apply_at(&w.root, &w.user, LOCAL, &[]).unwrap_err();
        assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
        assert_eq!(w.local_text(), before, "文件不许被换掉");
        assert_eq!(
            runtime::app_state::draft(&w.root).unwrap().unwrap().text,
            changed,
            "草稿也不许被动"
        );
    }

    /// **只差注释 / 字节的草稿不算改过** —— 这正是"弹窗说没有改动、却被拦住更新"的形状。
    /// 这一档要跟随重写，不能拿字节差异当未保存。
    #[test]
    fn a_byte_stale_draft_follows_the_rewrite() {
        let w = World::new();
        let before_file = w.local_text();
        let mut stale = runtime::provenance::strip_for_compare(&before_file);
        stale.push_str("\n# 用户自己敲的一行注释\n");
        let subject = runtime::state::DraftSubject::local("本地 A1.toml", LOCAL);
        runtime::app_state::set_draft(&w.root, &subject, "旧水位", &stale).unwrap();

        /* 真采用一项：这一趟会写盘，草稿才谈得上"跟随" */
        apply_at(
            &w.root,
            &w.user,
            LOCAL,
            &[ParamDecisionDto {
                param_key: KEY.to_owned(),
                kind: "adopt".to_owned(),
                snapshot: None,
            }],
        )
        .unwrap();
        assert_ne!(w.local_text(), before_file, "这一趟该真写盘");

        let after = runtime::app_state::draft(&w.root)
            .unwrap()
            .expect("草稿该还在");
        assert_eq!(
            after.text,
            runtime::provenance::strip_for_compare(&w.local_text()),
            "值没改的草稿要跟随新正文，不再拦更新"
        );
    }

    #[test]
    fn same_version_uses_release_identity_when_both_sides_have_tag() {
        let a = SourceRef {
            release_tag: Some("preset-v0.0.20.0".to_owned()),
            release_version: Some("0.0.20.0".to_owned()),
            catalog: Some("support-ease".to_owned()),
            revision: Some("rev-1".to_owned()),
            sha256: Some("same".to_owned()),
            identity_kind: Some("mkp-formal".to_owned()),
            ..SourceRef::default()
        };
        let b = SourceRef {
            revision: Some("rev-2".to_owned()),
            identity_kind: None,
            ..a.clone()
        };
        assert!(
            same_version(&a, &b),
            "同一 Release 不因修订/构建类型不同重记"
        );
        let old = SourceRef {
            release_tag: Some("preset-v0.0.6.5".to_owned()),
            release_version: Some("0.0.6.5".to_owned()),
            ..a.clone()
        };
        assert!(
            !same_version(&a, &old),
            "同 SHA 不同 Release Tag 是两个版本"
        );
    }

    #[test]
    fn version_identity_advanced_sees_new_tag_with_same_sha() {
        let tail = SourceProvenance {
            origin: Some(SourceRef {
                release_tag: Some("preset-v0.0.6.5".to_owned()),
                release_version: Some("0.0.6.5".to_owned()),
                sha256: Some("same".to_owned()),
                ..SourceRef::default()
            }),
            history: vec![SourceRef {
                sha256: Some("same".to_owned()),
                ..SourceRef::default()
            }],
            ..SourceProvenance::default()
        };
        let cloud = crate::runtime::catalog::AssetRelease {
            asset_kind: crate::runtime::catalog::AssetKind::Mkp,
            asset_key: "A1/FAST".to_owned(),
            tag: "preset-v0.0.20.0".to_owned(),
            commit_sha: "c".to_owned(),
            version: "0.0.20.0".to_owned(),
            base_client_version: None,
            compatibility: None,
            field_manifest: None,
            source_path: None,
            sha256: "same".to_owned(),
            size: None,
            target_client_versions: vec![],
            content_kind: String::new(),
            required_fields: vec![],
            client_version_range: None,
            required_structure_signature: None,
            status: crate::runtime::catalog::ReleaseStatus::Active,
            published_at: "2026-12-19T03:47:31Z".to_owned(),
        };
        assert!(
            version_identity_advanced(Some(&tail), Some(&cloud), None, Some("same"), Some("same"),),
            "脏履历缺 Tag 时回退到 origin 的旧 Tag，仍要认出云端换版"
        );
    }

    #[test]
    fn same_sha_new_release_advances_identity_history_and_settles_update() {
        let w = World::new();
        let key = format!("{}/{}", w.cloud_machine, w.cloud_version);
        let cloud_label = format!("delivery/mkp/presets/{}", w.cloud_name);
        let old_tag = "preset-v0.0.6.5";
        let new_tag = "preset-v0.0.20.0";
        let old_version = "0.0.6.5";
        let new_version = "0.0.20.0";

        let identity = runtime::source::current_identity(&w.root)
            .ok()
            .flatten()
            .unwrap_or_else(|| crate::runtime::source_identity::SourceIdentity {
                platform: "github".to_owned(),
                repo: "mucoreben/mkpsupportease".to_owned(),
                git_ref: "main".to_owned(),
            });
        let old_ref = SourceRef {
            file: Some(cloud_label.clone()),
            platform: Some(identity.platform.clone()),
            repo: Some(identity.repo.clone()),
            branch: Some(identity.git_ref.clone()),
            at: Some("2026-12-18T13:37:02Z".to_owned()),
            sha256: Some(w.current_sha.clone()),
            catalog: Some("support-ease".to_owned()),
            revision: Some("rev-old".to_owned()),
            release_tag: Some(old_tag.to_owned()),
            release_version: Some(old_version.to_owned()),
            asset_kind: Some("mkp".to_owned()),
            asset_key: Some(key.clone()),
            identity_kind: Some("mkp-formal".to_owned()),
            content_digest: Some(w.current_sha.clone()),
            ..SourceRef::default()
        };
        let local_text = runtime::provenance::copy_from_cloud(
            &w.current_text,
            SourceRef {
                kind: Some("download".to_owned()),
                ..old_ref.clone()
            },
            old_ref.clone(),
        );
        crate::fsx::atomic::atomic_write(&w.user.join(LOCAL), local_text.as_bytes()).unwrap();

        let mut cat = catalog_with_shas();
        cat.catalog_id = Some("support-ease".to_owned());
        cat.published_at = Some("2026-12-19T04:36:11Z".to_owned());
        for f in cat.files.iter_mut() {
            if f.file_name == w.cloud_name {
                f.sha256 = Some(w.current_sha.clone());
                f.size = Some(w.current_text.len() as u64);
            }
        }
        cat.asset_releases.retain(|r| r.asset_key != key);
        for (ver, tag, at) in [
            (old_version, old_tag, "2026-12-18T13:37:02Z"),
            (new_version, new_tag, "2026-12-19T03:47:31Z"),
        ] {
            cat.asset_releases
                .push(crate::runtime::catalog::AssetRelease {
                    asset_kind: crate::runtime::catalog::AssetKind::Mkp,
                    asset_key: key.clone(),
                    tag: tag.to_owned(),
                    commit_sha: "c".to_owned(),
                    version: ver.to_owned(),
                    base_client_version: None,
                    compatibility: Some(crate::runtime::catalog::Compatibility {
                        schema_version: 2,
                        required_capabilities: vec![],
                        client_version_hint: None,
                    }),
                    field_manifest: None,
                    source_path: Some(cloud_label.clone()),
                    sha256: w.current_sha.clone(),
                    size: Some(w.current_text.len() as u64),
                    target_client_versions: vec![],
                    content_kind: String::new(),
                    required_fields: vec![],
                    client_version_range: None,
                    required_structure_signature: None,
                    status: crate::runtime::catalog::ReleaseStatus::Active,
                    published_at: at.to_owned(),
                });
        }
        crate::fsx::atomic::atomic_write(
            &w.root.join("catalog.json"),
            cat.to_pretty_json().unwrap().as_bytes(),
        )
        .unwrap();

        let old_tail = runtime::provenance::parse(&local_text);
        let mut store = runtime::identity::load(&w.root).unwrap_or_default();
        runtime::identity::ensure_for_file(
            &mut store,
            &cat,
            LOCAL,
            "本地 A1.toml",
            old_tail.as_ref(),
            None,
            100,
        );
        runtime::identity::save(&w.root, &store).unwrap();

        let before = w.sync();
        assert_eq!(before.pending_count, 0, "同字节没有待处理参数：{before:?}");
        assert!(
            before.version_advanced,
            "同 SHA 换 Release Tag 在参数页也要认作换版"
        );

        let before_body = runtime::provenance::strip_for_compare(&w.local_text());
        let before_history = runtime::provenance::parse(&w.local_text())
            .expect("来源记录还在")
            .history
            .len();
        let _ = apply_at(&w.root, &w.user, LOCAL, &[]).unwrap();

        let after = w.sync();
        assert_eq!(after.pending_count, 0);
        assert!(!after.version_advanced, "来源履历推进后不再挂换版");

        let after_text = w.local_text();
        assert_eq!(
            runtime::provenance::strip_for_compare(&after_text),
            before_body,
            "正文内容一个字不改"
        );
        let after_tail = runtime::provenance::parse(&after_text).expect("来源记录还在");
        assert_eq!(
            after_tail.history.len(),
            before_history + 1,
            "追加一条带完整新版本身份的履历"
        );
        let latest = after_tail.latest_version().expect("最新一条履历");
        assert_eq!(latest.release_tag.as_deref(), Some(new_tag));
        assert_eq!(latest.release_version.as_deref(), Some(new_version));
        assert_eq!(latest.sha256.as_deref(), Some(w.current_sha.as_str()));
        assert_eq!(latest.asset_key.as_deref(), Some(key.as_str()));

        let identities = runtime::identity::load(&w.root).unwrap();
        let ident = identities
            .iter()
            .find(|i| i.path == LOCAL)
            .expect("身份还在");
        let cur = ident.current_version.as_ref().expect("当前版本属性");
        assert_eq!(cur.preset_version.as_deref(), Some(new_version));
        assert_eq!(cur.release_tag.as_deref(), Some(new_tag));
        assert_eq!(cur.release_version.as_deref(), Some(new_version));
        assert_eq!(cur.source_sha256.as_deref(), Some(w.current_sha.as_str()));
        assert!(
            cur.compatibility.is_some(),
            "新 Release 的兼容声明要被精确取到"
        );
        let tx = ident.latest_transaction().expect("更新事务");
        assert_eq!(tx.kind, "update");
        assert_eq!(tx.after_release_version.as_deref(), Some(new_version));
        assert_eq!(tx.after_release_tag.as_deref(), Some(new_tag));

        let verdict = runtime::local::based_on(
            &runtime::local::Judge {
                catalog: &cat,
                cloud: None,
                space: crate::runtime::data_space::SPACE,
            },
            Some(&after_tail),
        );
        assert_eq!(
            verdict.based_on,
            runtime::local::BasedOn::Current,
            "更新后状态必须是已是最新"
        );

        let history_after_first = after_tail.history.len();
        let body_after_first = runtime::provenance::strip_for_compare(&after_text);
        let _ = apply_at(&w.root, &w.user, LOCAL, &[]).unwrap();
        let again = runtime::provenance::parse(&w.local_text()).expect("来源记录还在");
        assert_eq!(
            again.history.len(),
            history_after_first,
            "同一版再次应用不重复追加履历"
        );
        assert_eq!(
            runtime::provenance::strip_for_compare(&w.local_text()),
            body_after_first
        );
    }

    #[test]
    fn successful_update_appends_update_transaction_with_current_client() {
        let w = World::new();
        w.publish("1.5");
        let before_text = w.local_text();
        let before_sha = runtime::download_tx::hex_sha256(before_text.as_bytes());
        let _ = w.decide(KEY, "adopt");
        let identities = runtime::identity::load(&w.root).unwrap();
        let ident = identities
            .iter()
            .find(|i| i.path == LOCAL)
            .expect("更新后身份应存在");
        let tx = ident.latest_transaction().expect("成功更新应追加事务");
        assert_eq!(tx.kind, "update");
        assert!(!tx.id.starts_with("legacy_"));
        assert_eq!(
            tx.client_version.as_deref(),
            Some(runtime::structure::APP_VERSION),
            "更新事务必须记录当前客户端版本"
        );
        assert_eq!(
            tx.client_build_kind.as_deref(),
            Some(runtime::client_identity::current().as_str())
        );
        assert_eq!(tx.before_sha256.as_deref(), Some(before_sha.as_str()));
        let after_text = w.local_text();
        assert_eq!(
            tx.after_sha256.as_deref(),
            Some(runtime::download_tx::hex_sha256(after_text.as_bytes()).as_str())
        );
        let after_sync = w.sync();
        assert_eq!(
            tx.source_sha256.as_deref(),
            after_sync.current_sha256.as_deref()
        );
        assert!(!tx.partial);
        assert_ne!(
            ident.first_download_transaction().map(|t| t.id.as_str()),
            Some(tx.id.as_str()),
            "update 不是首次下载"
        );
    }
}
