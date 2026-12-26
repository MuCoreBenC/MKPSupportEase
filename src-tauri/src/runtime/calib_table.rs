//! 校准档表的**历史匹配池**（2026-12-24）。
//!
//! # 两份来源 + 历史池，按实测外形联动
//!
//! - **出厂份**：`EMBEDDED_CALIBRATION_MODELS`（`include_str!` 编译期钉进二进制）——
//!   基线，永远可用，随客户端版本走。
//! - **OTA 份**：catalog 里 `kind = calibration_table` 的一条 `CatalogFile`，走内容寻址
//!   下载 + sha256 校验。云端**始终只发最新一份**；改档表参数只需更新这份并重算目录。
//! - **历史池**：客户端把历次取回的 OTA 档表累积保留最近 **3 份**（见 [`MAX_HISTORY`]），
//!   连同出厂份一起构成候选池。云端下发新档表时，之前已缓存的旧档表转入历史、不丢弃。
//!
//! 钩子启动时调 [`resolve`] 一次，把池里**每份档表的完整 `[[models]]` 合并成一个候选列表**，
//! 并给每个档位注入 [`TableTag`]（运行时来源标签，`#[serde(skip)]` 不进 TOML）。认档时
//! [`calib_models::find_profile`] 按实测外形挑出唯一命中的那一档 —— **它来自哪一份档表，
//! 来源标签就随它带出**。一趟后处理只用这命中一档（单一一份档表）的参数，绝不把两份档表
//! 的字段混起来；候选列表按新→旧排列，`find_profile` 用严格小于比较，同分时最新优先。
//!
//! # 安全与回落
//!
//! - 每份 OTA 档表逐关校验：catalog 期望 sha256、内容库实算 sha256、UTF-8、
//!   `calib_models::parse`（含 `schemaVersion` 版本门控）。任一关失败只跳过**这一份**，
//!   其余历史档表与出厂份仍可用 —— 坏档不会拖垮整池。
//! - 历史索引坏损按空池处理；出厂份永远在（编译期钉死，必合法）。
//! - 历史档表的字节受 [`history_shas`] 保护，不被 `content::gc` 误删。
//! - 生效来源、命中档表、sha256 与回落原因存进进程级 [`facts`]（归档写结论与日志读它）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use postprocess::postproc::calib_models::{self, ModelProfile, TableTag};

use super::catalog::{self, kind};

/// 调试开关（仅 debug 构建生效）：`npm run tauri dev:noneota` 由 `tauri-dev.mjs` 注入。
/// 钩子是切片器拉起的子进程，不继承那个 shell 的环境变量，所以界面启动时把开关落进
/// 数据根的标记文件，钩子读同一份标记（数据与界面/钩子共享根）。发布构建里这段不存在。
#[cfg(debug_assertions)]
pub const NO_OTA_ENV: &str = "MKPSE_NO_OTA_CALIB";

/// 标记文件路径：`<internal_root>/run/no-ota-calib`。仅 debug 构建存在。
#[cfg(debug_assertions)]
pub fn no_ota_marker(root: &Path) -> PathBuf {
    root.join("run").join("no-ota-calib")
}

/// 写入标记：内容是 `pid=<写它的界面进程 PID>`，供钩子判断这个 noneota 会话是否还活着。
#[cfg(debug_assertions)]
pub fn write_no_ota_marker(root: &Path) -> Result<(), String> {
    let marker = no_ota_marker(root);
    let body = format!("pid={}", std::process::id());
    crate::fsx::atomic::atomic_write(&marker, body.as_bytes())
        .map_err(|e| format!("写禁用 OTA 档表标记 {} 失败：{e}", marker.display()))
}

/// 标记是否仍有效：内容是 `pid=<n>` 且该进程还活着才算数。
/// noneota 进程退出（含崩溃 / 被杀）后 PID 不在 ⇒ 标记自动失效，钩子回落 OTA，
/// 不再需要手动删残留文件。旧格式（如裸 `1`）读不出 PID ⇒ 一律按失效处理。
#[cfg(debug_assertions)]
pub fn no_ota_marker_live(root: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(no_ota_marker(root)) else {
        return false;
    };
    let Some(pid) = text
        .trim()
        .strip_prefix("pid=")
        .and_then(|s| s.parse::<u32>().ok())
    else {
        return false;
    };
    pid_alive(pid)
}

/// 进程还活着吗。只用于 debug 的 noneota 标记自愈，两个平台都用已在依赖树里的系统 crate。
#[cfg(all(debug_assertions, windows))]
fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: OpenProcess 以查询权限打开，拿到句柄后读退出码并关闭；失败即视为不在。
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0 && code as i32 == STILL_ACTIVE;
        CloseHandle(handle);
        ok
    }
}

#[cfg(all(debug_assertions, unix))]
fn pid_alive(pid: u32) -> bool {
    // SAFETY: kill(pid, 0) 只探测进程是否存在，不发送任何信号。
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// 历史池最多保留几份 OTA 档表（不含出厂份）。
pub const MAX_HISTORY: usize = 3;
/// 历史索引在内部根下的相对路径（`run/` 下，与运行状态同处）。
const HISTORY_REL: &str = "run/calib-table-history.json";

/// 档表生效来源：`"bundled"` = 出厂份，`"ota"` = OTA 份。
pub mod source {
    pub const BUNDLED: &str = "bundled";
    pub const OTA: &str = "ota";
    /// 运行时标签里的三档来源。
    pub const TAG_BUNDLED: &str = "bundled";
    pub const TAG_OTA_LATEST: &str = "ota-latest";
    pub const TAG_OTA_HISTORY: &str = "ota-history";
}

/// 历史索引里的一条 OTA 档表记录。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    /// 内容库里这份档表的 sha256。
    pub sha256: String,
    /// 取回日期时间标签（`YYYY-MM-DD HH:MM:SS`，本地时间）。
    pub date_label: String,
    /// 档表里的 `schemaVersion`（可选，仅用于台账展示）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
}

/// 历史索引文件体。
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryIndex {
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

/// 一次裁决的事实（写进日志与报告结论）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationTableFacts {
    /// 生效来源：`bundled` / `ota`（池里是否有可用的 OTA 档表）。
    pub source: &'static str,
    /// 最新那份 OTA 档表的 sha256（或出厂份的 sha256）。
    pub sha256: String,
    /// 最新 OTA 档表没能用上时的原因；纯出厂态记「目录尚无 OTA 档表」。
    pub fallback_reason: Option<String>,
    /// 候选池里可用的档表份数（含出厂份），供日志/报告排查。
    pub pool_count: usize,
    /// 本次真正命中的那份档表来源（钩子认档后回填；初始 `None`）。
    pub matched: Option<MatchedTable>,
}

/// 命中的那份档表（随 `PlateMatch.table_tag` 带出）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedTable {
    /// `bundled` / `ota-latest` / `ota-history`。
    pub source: &'static str,
    pub sha256: String,
    /// 取回日期时间标签；随包内置份为 `None`。
    pub date_label: Option<String>,
    /// 命中的是不是最新云端档表（`false` ⇒ 后处理模态框提示校准件较旧）。
    pub is_latest: bool,
}

static FACTS: OnceLock<CalibrationTableFacts> = OnceLock::new();

/// 记录本次进程裁决出的档表事实（只装一次，与 `machine_dims::install` 同生命周期）。
pub fn record(facts: CalibrationTableFacts) {
    let _ = FACTS.set(facts);
}

/// 本次进程裁决出的档表事实（认档前）。
pub fn facts() -> Option<&'static CalibrationTableFacts> {
    FACTS.get()
}

/// 归档 / 日志用的完整事实：在 [`facts`] 基础上把认档后回填的 `matched` 带上。
pub fn calibration_table_facts() -> Option<CalibrationTableFacts> {
    let mut f = facts()?.clone();
    f.matched = matched().cloned();
    Some(f)
}

/// 认档后回填「命中的是哪份档表」（覆盖 `facts` 的 `matched` 字段，只写一次）。
///
/// `OnceLock` 不可变，这里用独立的 `OnceLock<MatchedTable>` 存命中结果，
/// 读报告/提示时两者合并看。
static MATCHED: OnceLock<MatchedTable> = OnceLock::new();

pub fn record_matched(m: MatchedTable) {
    let _ = MATCHED.set(m);
}

pub fn matched() -> Option<&'static MatchedTable> {
    MATCHED.get()
}

/// 从认档命中的 [`TableTag`] 构造「命中档表」事实。
///
/// `is_latest` 判据：
/// - 命中 `ota-latest` ⇒ 最新；
/// - 命中 `ota-history` ⇒ 旧件（提示重新从云端获取新 3MF）；
/// - 命中 `bundled` 且池里**没有**可用 OTA 最新份 ⇒ 纯出厂态，不算旧件；
/// - 命中 `bundled` 但池里**有** OTA 最新份 ⇒ 这次 3MF 是出厂旧件，算旧件。
pub fn matched_of(tag: &TableTag) -> MatchedTable {
    let facts = facts();
    let has_ota_latest = facts.is_some_and(|f| f.source == source::OTA);
    MatchedTable {
        source: tag.source,
        sha256: tag.sha256.clone(),
        date_label: tag.date_label.clone(),
        is_latest: is_latest_tag(tag.source, has_ota_latest),
    }
}

/// 纯判据：命中的档表是不是「最新」（决定后处理模态框是否提示旧件）。
pub fn is_latest_tag(tag_source: &str, has_ota_latest: bool) -> bool {
    match tag_source {
        source::TAG_OTA_LATEST => true,
        source::TAG_OTA_HISTORY => false,
        _ => !has_ota_latest,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    catalog::hex(&Sha256::digest(bytes))
}

/// 当前本地日期时间标签，与归档 `display_stamp` 同一口径。
pub fn now_date_label() -> String {
    crate::archive::display_stamp(
        time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc()),
    )
}

fn history_path(root: &Path) -> PathBuf {
    root.join(HISTORY_REL)
}

/// 读历史索引；坏损 / 不存在 ⇒ 空池（不崩启动）。
pub fn load_history(root: &Path) -> Vec<HistoryEntry> {
    let Ok(text) = std::fs::read_to_string(history_path(root)) else {
        return Vec::new();
    };
    let Ok(idx) = serde_json::from_str::<HistoryIndex>(&text) else {
        tracing::warn!("校准档表历史索引解析失败，按空历史处理");
        return Vec::new();
    };
    idx.entries
        .into_iter()
        .filter(|e| e.sha256.len() == 64 && e.sha256.chars().all(|c| c.is_ascii_hexdigit()))
        .take(MAX_HISTORY)
        .collect()
}

/// 历史索引里所有 sha256（供 `content::gc` 保护，避免历史档表字节被回收）。
pub fn history_shas(root: &Path) -> HashSet<String> {
    load_history(root)
        .into_iter()
        .map(|e| e.sha256.to_ascii_lowercase())
        .collect()
}

/// 登记一份刚取回的 OTA 档表到历史索引：按 sha 去重、新→旧保留最近 [`MAX_HISTORY`] 份。
///
/// 返回是否成功写盘。每次整份读-改-写 + 原子替换；坏索引按空池重来。
pub fn record_history(root: &Path, entry: HistoryEntry) -> Result<(), String> {
    let mut entries = load_history(root);
    entries.retain(|e| !e.sha256.eq_ignore_ascii_case(&entry.sha256));
    entries.insert(0, entry);
    entries.truncate(MAX_HISTORY);
    let idx = HistoryIndex { entries };
    crate::fsx::atomic::atomic_write_json(&history_path(root), &idx)
        .map_err(|e| format!("写校准档表历史索引失败：{e}"))
}

/// 把一份 OTA 档表的字节校验并解析成完整 `Vec<ModelProfile>`。
fn parse_ota_bytes(
    bytes: &[u8],
    want_sha: &str,
    label: &str,
) -> Result<(Vec<ModelProfile>, String), String> {
    let got = sha256_hex(bytes);
    if !got.eq_ignore_ascii_case(want_sha) {
        return Err(format!(
            "{label} sha256 不符（期望 {}，实际 {}）",
            want_sha, got
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("{label} 不是 UTF-8：{e}"))?;
    let profiles =
        calib_models::parse(text, label).map_err(|e| format!("{label} 校验没过：{e}"))?;
    Ok((profiles, got))
}

/// 从 catalog 当前指向的 OTA 档表条目取期望 sha256。
fn latest_ota_expect(root: &Path) -> Result<(String, String), String> {
    let cat = super::load_released_catalog(root)
        .map_err(|e| format!("读不到已发布目录：{}", e.message))?;
    let file = cat
        .files
        .iter()
        .find(|f| f.kind == kind::CALIBRATION_TABLE)
        .ok_or_else(|| "目录里没有云端校准档表条目".to_string())?;
    let sha = file
        .expected_sha()
        .ok_or_else(|| "云端校准档表条目没有 sha256 期望值".to_string())?
        .to_owned();
    Ok((sha, file.path.clone()))
}

/// 给一份档表的每个档位打上来源标签。
fn tag_profiles(mut profiles: Vec<ModelProfile>, tag: &TableTag) -> Vec<ModelProfile> {
    for p in &mut profiles {
        p.table_tag = Some(tag.clone());
    }
    profiles
}

/// 构建候选池：返回**合并后的完整候选列表**（新→旧、出厂垫底）及来源事实。
///
/// 每份档表整份解析、整份打标签；认档时挑出的那一档天然只属于单一一份档表。
/// `root = None` 或目录无 OTA 档表 ⇒ 池里只有出厂份。
pub fn resolve(root: Option<&Path>, embedded: &str) -> (Vec<ModelProfile>, CalibrationTableFacts) {
    let embedded_sha = sha256_hex(embedded.as_bytes());
    let bundled = || {
        calib_models::parse(embedded, "随包校准档表")
            .expect("出厂份校准档表必须合法 —— 这是编译期钉死的那一份")
    };

    let mut pool: Vec<ModelProfile> = Vec::new();
    let mut order = 0usize;
    let mut latest_sha: Option<String> = None;
    let fallback_reason: Option<String>;

    if let Some(root) = root {
        let history = load_history(root);
        let date_of = |sha: &str| -> Option<String> {
            history
                .iter()
                .find(|e| e.sha256.eq_ignore_ascii_case(sha))
                .map(|e| e.date_label.clone())
        };

        /* 1) 当前 OTA 最新份（catalog 指向的那一份） */
        let latest: Result<(Vec<ModelProfile>, String, String), String> = (|| {
            let (want, path) = latest_ota_expect(root)?;
            /* 内容库按期望 sha 直接取字节（SHA 即地址，取回后 parse_ota_bytes 再核一次） */
            let bytes = super::content::read_bytes(root, &want)
                .ok_or_else(|| "云端校准档表还没下载或本地缓存缺失".to_string())?;
            let (ps, sha) = parse_ota_bytes(&bytes, &want, "云端校准档表")?;
            Ok((ps, sha, path))
        })();

        let latest_sha_here = match latest {
            Ok((profiles, sha, path)) => {
                let tag = TableTag {
                    source: source::TAG_OTA_LATEST,
                    sha256: sha.clone(),
                    date_label: date_of(&sha),
                    order,
                };
                order += 1;
                tracing::info!(source = tag.source, sha256 = %sha, path = %path, "校准档表候选池：云端最新份");
                pool.extend(tag_profiles(profiles, &tag));
                latest_sha = Some(sha.clone());
                fallback_reason = None;
                Some(sha)
            }
            Err(reason) => {
                fallback_reason = Some(reason.clone());
                tracing::warn!(reason = %reason, "云端最新档表没能用上，用本地历史/内置份");
                None
            }
        };

        /* 2) 历史 OTA 份（按索引新→旧，跳过已在最新份用过的同一个 sha） */
        for entry in &history {
            if latest_sha_here
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(&entry.sha256))
            {
                continue;
            }
            let Some(bytes) = super::content::read_bytes(root, &entry.sha256) else {
                tracing::warn!(sha256 = %entry.sha256, "历史校准档表字节缺失，跳过");
                continue;
            };
            match parse_ota_bytes(&bytes, &entry.sha256, "历史校准档表") {
                Ok((profiles, sha)) => {
                    let tag = TableTag {
                        source: source::TAG_OTA_HISTORY,
                        sha256: sha.clone(),
                        date_label: Some(entry.date_label.clone()),
                        order,
                    };
                    order += 1;
                    tracing::info!(source = tag.source, sha256 = %sha, date = %entry.date_label, "校准档表候选池：历史份");
                    pool.extend(tag_profiles(profiles, &tag));
                }
                Err(reason) => {
                    tracing::warn!(sha256 = %entry.sha256, reason = %reason, "历史校准档表校验失败，跳过");
                }
            }
        }
    } else {
        fallback_reason = Some("拿不到本机数据目录".to_string());
    }

    /* 3) 出厂份垫底（永远在，且必合法） */
    let tag = TableTag {
        source: source::TAG_BUNDLED,
        sha256: embedded_sha.clone(),
        date_label: None,
        order,
    };
    pool.extend(tag_profiles(bundled(), &tag));

    let facts = CalibrationTableFacts {
        source: if latest_sha.is_some() {
            source::OTA
        } else {
            source::BUNDLED
        },
        sha256: latest_sha.unwrap_or(embedded_sha),
        fallback_reason,
        pool_count: 1 + order, /* order 已含「OTA 最新 + 历史」成功份数 */
        matched: None,
    };
    (pool, facts)
}

/// **这一趟后处理会实际读取哪一份校准档表**（只读查询，给工作台状态/应用确认提示用）。
///
/// 与 [`resolve`] 同一套判据（OTA 最新份逐关校验通过就整份用它，否则随包份），
/// 但**只读、不写盘**：不触发 `ensure_released`，也不重新装表。工作台据此回答
/// 「正式配置改了之后，运行时是否已经用上新档表」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveTable {
    /// `bundled` / `ota`
    pub source: &'static str,
    pub sha256: String,
    /// 没能用上 OTA 时的原因（纯出厂态也有，便于提示）
    pub fallback_reason: Option<String>,
}

/// 只读读当前已发布目录里的 OTA 档表期望 sha（不补写盘上空位）。
fn latest_ota_expect_readonly(root: &Path) -> Result<(String, String), String> {
    let path = super::paths::catalog_file(root);
    let bytes = std::fs::read(&path).map_err(|e| format!("读不到已发布目录：{e}"))?;
    let cat =
        super::Catalog::parse(&bytes).map_err(|e| format!("读不到已发布目录：{}", e.message))?;
    let file = cat
        .files
        .iter()
        .find(|f| f.kind == kind::CALIBRATION_TABLE)
        .ok_or_else(|| "目录里没有云端校准档表条目".to_string())?;
    let sha = file
        .expected_sha()
        .ok_or_else(|| "云端校准档表条目没有 sha256 期望值".to_string())?
        .to_owned();
    Ok((sha, file.path.clone()))
}

/// 只读查询「下一次后处理会读取的档表来源与 SHA」。
///
/// `root` 与 `resolve` 同口径（本机内部根，`<appDataDir>`）。与 `resolve` 的差别只在于
/// 失败不写盘（不补目录、不写内容库），因此可以在工作台的读命令里反复调用。
pub fn effective_table(root: Option<&Path>) -> EffectiveTable {
    let bundled_sha = sha256_hex(super::EMBEDDED_CALIBRATION_MODELS.as_bytes());
    let bundled = |reason: Option<String>| EffectiveTable {
        source: source::BUNDLED,
        sha256: bundled_sha.clone(),
        fallback_reason: reason,
    };
    /* 调试开关与钩子同源：`dev:noneota` 标记活着时钩子读随包份。 */
    #[cfg(debug_assertions)]
    let root = root.filter(|r| {
        std::env::var(NO_OTA_ENV).ok().as_deref() != Some("1") && !no_ota_marker_live(r)
    });
    let Some(root) = root else {
        return bundled(Some("拿不到本机数据目录".to_string()));
    };
    let latest = (|| -> Result<String, String> {
        let (want, _path) = latest_ota_expect_readonly(root)?;
        let bytes = super::content::read_bytes(root, &want)
            .ok_or_else(|| "云端校准档表还没下载或本地缓存缺失".to_string())?;
        let (_profiles, sha) = parse_ota_bytes(&bytes, &want, "云端校准档表")?;
        Ok(sha)
    })();
    match latest {
        Ok(sha) => EffectiveTable {
            source: source::OTA,
            sha256: sha,
            fallback_reason: None,
        },
        Err(reason) => bundled(Some(reason)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::content;

    fn embedded_raw() -> &'static str {
        "[[models]]\nid = 'z'\nmode = ['ZOffset']\nfootprintW = 10.0\nfootprintH = 2.0\ndatumX = 0.1\ndatumY = 0.1\nsquareSpacing = 1.0\nsquareCount = 1\n\n[models.centroid]\ndxSign = 1\ndySign = 0\nminRatio = 0.01\nsquare = false\n"
    }

    fn ota_raw(h: f64) -> String {
        format!(
            "[[models]]\nid = 'ease2'\nmode = ['ZOffset']\nfootprintW = 115.6\nfootprintH = {h}\ndatumX = 0.1\ndatumY = 0.1\nsquareSpacing = 1.0\nsquareCount = 1\n\n[models.centroid]\ndxSign = 1\ndySign = 0\nminRatio = 0.01\nsquare = false\n"
        )
    }

    fn put_ota(root: &Path, bytes: &[u8]) {
        let sha = sha256_hex(bytes);
        content::ensure(root, &sha, bytes).unwrap();
        let file = catalog::CatalogFile {
            kind: kind::CALIBRATION_TABLE.to_owned(),
            path: "assets/calibration/calibration_models.toml".to_owned(),
            file_name: "calibration_models.toml".to_owned(),
            sha256: Some(sha.clone()),
            size: Some(bytes.len() as u64),
            ..Default::default()
        };
        crate::runtime::delivery_index::record_content(
            root,
            kind::CALIBRATION_TABLE,
            &file.path,
            &sha,
            Some(bytes.len() as u64),
        )
        .unwrap();
        let cat = catalog::Catalog {
            catalog_schema: catalog::CATALOG_SCHEMA,
            files: vec![file],
            ..Default::default()
        };
        let path = crate::runtime::paths::catalog_file(root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::fsx::atomic::atomic_write(&path, cat.to_pretty_json().unwrap().as_bytes()).unwrap();
    }

    #[test]
    fn ota_valid_wins_whole_table() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), ota_raw(25.5).as_bytes());
        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(
            facts.source,
            source::OTA,
            "reason={:?}",
            facts.fallback_reason
        );
        assert_eq!(facts.fallback_reason, None);
        assert_eq!(facts.sha256, sha256_hex(ota_raw(25.5).as_bytes()));
        assert_eq!(facts.pool_count, 2);
        let ota = pool.iter().find(|p| p.id == "ease2").unwrap();
        assert_eq!(
            ota.table_tag.as_ref().unwrap().source,
            source::TAG_OTA_LATEST
        );
        let bundled = pool.iter().find(|p| p.id == "z").unwrap();
        assert_eq!(
            bundled.table_tag.as_ref().unwrap().source,
            source::TAG_BUNDLED
        );
    }

    /// 只读查询「下一次后处理会用的档表」：与 `resolve` 同一判据，不补盘、不写盘。
    #[test]
    fn effective_table_matches_resolve_without_writing() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), ota_raw(25.5).as_bytes());
        let (_, facts) = resolve(Some(root.path()), embedded_raw());
        let eff = effective_table(Some(root.path()));
        assert_eq!(eff.source, facts.source);
        assert_eq!(eff.sha256, facts.sha256);
        assert_eq!(eff.fallback_reason, None);

        /* 目录都没有 ⇒ 回退出厂份，且不能顺手补出 catalog.json */
        let empty = tempfile::tempdir().unwrap();
        let fallback = effective_table(Some(empty.path()));
        assert_eq!(fallback.source, source::BUNDLED);
        assert_eq!(
            fallback.sha256,
            sha256_hex(super::super::EMBEDDED_CALIBRATION_MODELS.as_bytes()),
            "回退份就是随包那份"
        );
        assert!(fallback.fallback_reason.is_some());
        assert!(
            !crate::runtime::paths::catalog_file(empty.path()).exists(),
            "只读查询不该写盘补目录"
        );
    }

    #[test]
    fn bad_sha_falls_back_to_bundled_whole_table() {
        let root = tempfile::tempdir().unwrap();
        let raw = ota_raw(25.5);
        put_ota(root.path(), raw.as_bytes());
        let sha = sha256_hex(raw.as_bytes());
        let p = content::content_path(root.path(), &sha);
        crate::fsx::atomic::atomic_write(&p, b"tampered").unwrap();
        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        let reason = facts.fallback_reason.as_deref().unwrap();
        assert!(
            reason.contains("sha256") || reason.contains("本地缓存"),
            "{reason}"
        );
        assert_eq!(pool.len(), 1);
        assert_eq!(pool[0].id, "z");
    }

    #[test]
    fn invalid_ota_falls_back_to_bundled() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), b"not a valid calibration table");
        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        assert!(facts.fallback_reason.is_some());
        assert_eq!(pool[0].id, "z");
    }

    #[test]
    fn no_root_or_no_ota_entry_falls_back_to_bundled() {
        let root = tempfile::tempdir().unwrap();
        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        assert_eq!(pool[0].id, "z");
        let (_, facts) = resolve(None, embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
    }

    #[test]
    fn history_pool_keeps_last_three_and_matches_by_footprint() {
        let root = tempfile::tempdir().unwrap();
        /* 连续取回 4 版 OTA 档表（外形高度递增），历史只留最近 3 份 */
        for h in [23.5, 24.5, 25.5, 26.5] {
            let raw = ota_raw(h);
            put_ota(root.path(), raw.as_bytes());
            record_history(
                root.path(),
                HistoryEntry {
                    sha256: sha256_hex(raw.as_bytes()),
                    date_label: format!("2026-12-24 0{}:00:00", h as usize - 20),
                    schema_version: Some(1),
                },
            )
            .unwrap();
        }
        let hist = load_history(root.path());
        assert_eq!(hist.len(), MAX_HISTORY, "只留最近 3 份");
        assert_eq!(history_shas(root.path()).len(), MAX_HISTORY);

        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::OTA);
        assert_eq!(facts.pool_count, 1 + MAX_HISTORY, "3 份 OTA + 出厂份");
        /* 当前 OTA 最新 26.5 → ota-latest；历史 25.5/24.5 → ota-history；23.5 被淘汰 */
        let by_h: Vec<(&str, String)> = pool
            .iter()
            .map(|p| {
                (
                    p.table_tag.as_ref().unwrap().source,
                    p.footprint_h.to_string(),
                )
            })
            .collect();
        assert_eq!(
            by_h,
            vec![
                (source::TAG_OTA_LATEST, "26.5".to_string()),
                (source::TAG_OTA_HISTORY, "25.5".to_string()),
                (source::TAG_OTA_HISTORY, "24.5".to_string()),
                (source::TAG_BUNDLED, "2".to_string()),
            ]
        );
        /* 按实测外形认档：旧 3MF（高 25.5）命中历史份并带出来源 */
        let hit = calib_models::find_profile_by_size(&pool, 115.6, 25.5).unwrap();
        let tag = hit.table_tag.as_ref().unwrap();
        assert_eq!(tag.source, source::TAG_OTA_HISTORY);
        assert_eq!(tag.date_label.as_deref(), Some("2026-12-24 05:00:00"));
        /* 新 3MF（高 26.5）命中最新份 */
        let hit_new = calib_models::find_profile_by_size(&pool, 115.6, 26.5).unwrap();
        assert_eq!(
            hit_new.table_tag.as_ref().unwrap().source,
            source::TAG_OTA_LATEST
        );
    }

    #[test]
    fn is_latest_tag_drives_old_plate_notice() {
        assert!(is_latest_tag(source::TAG_OTA_LATEST, true));
        assert!(!is_latest_tag(source::TAG_OTA_HISTORY, true));
        /* 纯出厂态（没有 OTA）：出厂份不算旧件 */
        assert!(is_latest_tag(source::TAG_BUNDLED, false));
        /* 池里有 OTA 最新份、却命中出厂份 ⇒ 旧件 */
        assert!(!is_latest_tag(source::TAG_BUNDLED, true));
    }

    #[test]
    fn corrupted_history_index_falls_back_to_empty_history() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("run")).unwrap();
        crate::fsx::atomic::atomic_write(&history_path(root.path()), b"{not json").unwrap();
        assert!(load_history(root.path()).is_empty());
        let (pool, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        assert_eq!(pool.len(), 1);
    }
}
