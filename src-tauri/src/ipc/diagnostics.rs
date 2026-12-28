//! **交互记录 + 导出日志**（2026-11-12）。
//!
//! # 为什么值得单独一模块
//!
//! 用户遇到问题时能给的就两样：截图里那句错误（带 `traceId`）与一包日志。这一模块把
//! 第二样做出来：把 `logs/` 下三条流（应用 / 交互 / 后处理）脱敏后打成一个 zip，
//! 再附一份 `summary.txt`（版本、构建指纹、系统、数据根、语言与主题）。
//!
//! # 四条口径
//!
//! 1. **日志 + 最近 3 条后处理记录 + 预设 + 设置**：三条日志流之外，还带上最近
//!    3 条执行记录的三件套（见 [`super::log_reports`]）、当前全部预设工作副本与
//!    `run/app-state.json` —— 开发者要复现问题，光看"发生了什么"不够，还得看
//!    那一次吃了什么、用的哪份参数。不带 3MF（只存了模型名、拿不到文件）。
//! 2. **先脱敏再落包**：家目录 → `~`、IP → `x.x.x.x`（[`crate::obs::redact`]），
//!    日志 / 预设 / 设置都过同一道。预设名与机型名**保留** —— 抹掉等于抹掉线索。
//! 3. **没有日志就如实报错**：`E_LOG_EXPORT_002`，不产一个空包糊弄人。
//! 4. **包越小越好、时间不造假**：Deflate 最高级别；每条目的时间取源文件 mtime。
//!
//! 另有一条 [`open_log_folder`]：只打开 `logs/` 目录本身（不打包、不读日志内容）。
//!
//! # 交互记录走 `ui` 目标
//!
//! `tracing::info!(target: "ui", …)` 只被 `ui.log` 那一层收（见 `obs::tracing`），
//! 不会污染按 `warn` 级别的应用日志。一条事件 = 一行，字段固定，翻日志时可以直接 grep。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use postprocess::diag::messages;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::error::AppError;
use crate::obs::{redact, rotation};

/// 打包失败 / 目标写不进 / 没有可导出日志 / 日志目录建不出来的稳定码。
const CODE_PACK: &str = "E_LOG_EXPORT_001";
const CODE_EMPTY: &str = "E_LOG_EXPORT_002";
const CODE_DEST: &str = "E_LOG_EXPORT_003";
const CODE_DIR: &str = "E_LOG_EXPORT_004";

/// 一条界面动作（前端 `track()` 攒够一批发过来）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEvent {
    pub event: String,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    /// 一次完整用户操作的号（前端生成，显式传给同一次动作打出的多条命令）
    #[serde(default)]
    pub op_id: Option<String>,
    /// 操作类型：`preset.update` / `preset.download` / `preset.use` / `preset.source.switch`
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    /// 触发这个动作的界面对象（`data-debug-id`）
    #[serde(default)]
    pub debug_id: Option<String>,
    /// 阶段名（`op.stage` 行）
    #[serde(default)]
    pub stage: Option<String>,
    /// `ok` / `failed` / `skipped` / `cancelled`
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    /// 白名单字段的 JSON 串，≤512 字
    #[serde(default)]
    pub data: Option<String>,
}

/// 导出清单里的一份。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFileInfo {
    pub name: String,
    /// `app` / `ui` / `hook`
    pub stream: String,
    /// `YYYY-MM-DD`
    pub day: String,
    pub bytes: u64,
}

/// 打开导出框时读一次：包里会有什么。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPlan {
    pub files: Vec<LogFileInfo>,
    pub bytes: u64,
    /// 有日志覆盖的日期范围（`from` / `to`），没有日志时两个都是 `null`
    pub from: Option<String>,
    pub to: Option<String>,
    /// 会一并附带的后处理记录条数（0..=3）
    pub report_count: usize,
}

/// 打完之后回给界面的那笔账。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogExport {
    /// zip 的绝对路径（界面上那颗「打开位置」拿它）
    pub path: String,
    pub files: usize,
    pub bytes: u64,
}

/// 截断（前端已经截过一次，这里是二道闸：命令是外部输入，不能信）。
fn cut(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

/// **记一批界面动作**。
///
/// 单次调用上限 256 条：前端一批最多 64，给到四倍是防"界面卡了一会儿攒了很多"。
/// 再多就截掉 —— 日志不是无底洞，宁可少记也不让一条命令吃掉几 MB 内存。
#[tauri::command]
pub fn log_ui_events(app: AppHandle, events: Vec<UiEvent>) -> Result<(), AppError> {
    for ev in events.iter().take(256) {
        tracing::info!(
            target: "ui",
            page = ev.page.as_deref().unwrap_or("-"),
            op_id = ev.op_id.as_deref().unwrap_or("-"),
            action = ev.action.as_deref().unwrap_or("-"),
            target = ev.target.as_deref().unwrap_or("-"),
            debug_id = ev.debug_id.as_deref().unwrap_or("-"),
            stage = ev.stage.as_deref().unwrap_or("-"),
            result = ev.result.as_deref().unwrap_or("-"),
            reason = ev.reason.as_deref().unwrap_or("-"),
            data = cut(ev.data.as_deref().unwrap_or(""), 512),
            detail = ev.detail.as_deref().unwrap_or(""),
            "{}",
            cut(&ev.event, 48)
        );
    }
    /* 长会话不靠重启收敛：24 小时节流的那一趟顺路带上（见 `obs::rotation`） */
    rotation::maybe_prune_async(&app);
    Ok(())
}

/// 日志目录（`<内部根>/logs`）。
fn log_dir(app: &AppHandle) -> Result<PathBuf, AppError> {
    Ok(crate::fsx::paths::internal_root(app)?.join("logs"))
}

/// 清单：包里会有什么。**不打包、不写盘** —— 打开框时读它。
#[tauri::command]
pub fn log_export_plan(app: AppHandle) -> Result<LogPlan, AppError> {
    crate::ipc::traced("logExportPlan", |_| {
        let files = rotation::list(&log_dir(&app)?);
        let attached = super::log_reports::collect(&app)?;
        Ok(LogPlan {
            bytes: files.iter().map(|f| f.bytes).sum(),
            from: files.first().map(|f| f.day.clone()),
            to: files.last().map(|f| f.day.clone()),
            report_count: attached.report_count(),
            files: files
                .into_iter()
                .map(|f| LogFileInfo {
                    name: f.name,
                    stream: f.stream.to_owned(),
                    day: f.day,
                    bytes: f.bytes,
                })
                .collect(),
        })
    })
}

/// 默认落点：桌面（与备份同一个算法）。
#[tauri::command]
pub fn default_log_dir(app: AppHandle) -> Result<String, AppError> {
    crate::ipc::traced("defaultLogDir", |_| {
        Ok(super::backup::default_export_dir(&app)?
            .display()
            .to_string())
    })
}

/// 导出时刻，按中国时间印（与 `build_fingerprint` 同一个口径，人读得懂）。
fn summary_time() -> String {
    let off = time::UtcOffset::from_hms(8, 0, 0).unwrap_or(time::UtcOffset::UTC);
    let fmt =
        time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second] +08:00");
    time::OffsetDateTime::now_utc()
        .to_offset(off)
        .format(&fmt)
        .unwrap_or_else(|_| "unknown".to_owned())
}

/// 文件名里的时刻（`20261112-201103`）。用 UTC，与日志文件名同一个日期源。
fn file_stamp() -> String {
    let fmt = time::macros::format_description!("[year][month][day]-[hour][minute][second]");
    time::OffsetDateTime::now_utc()
        .format(&fmt)
        .unwrap_or_else(|_| "unknown".to_owned())
}

/// `summary.txt` 的正文。**只写事实**：读不到的格子写"未知"，不猜。
fn summary_text(
    app: &AppHandle,
    files: usize,
    from: Option<&str>,
    to: Option<&str>,
    reports: usize,
    notes: &[String],
) -> String {
    let home = app.path().home_dir().ok().map(|p| p.display().to_string());
    let scrub = |s: String| redact::scrub(&s, home.as_deref());

    let root = crate::fsx::paths::internal_root(app).ok();
    let user = crate::fsx::paths::user_root(app).ok();
    let theme = root
        .as_ref()
        .and_then(|r| crate::runtime::app_state::theme(r).ok().flatten())
        .map(|t| format!("{t:?}"))
        .unwrap_or_else(|| "未知".to_owned());
    let locale = root
        .as_ref()
        .and_then(|r| crate::runtime::app_state::locale(r).ok().flatten())
        .map(|l| format!("{l:?}"))
        .unwrap_or_else(|| "未知".to_owned());

    let mut out = String::new();
    out.push_str("SupportEase 日志导出\n");
    out.push_str(&format!("导出时刻：{}\n", summary_time()));
    out.push_str(&format!(
        "版本：{}\n",
        crate::runtime::structure::APP_VERSION
    ));
    out.push_str(&format!("构建指纹：{}\n", crate::build_fingerprint()));
    out.push_str(&format!(
        "系统：{} {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::consts::FAMILY
    ));
    out.push_str(&format!(
        "数据根：{}\n",
        root.map(|p| scrub(p.display().to_string()))
            .unwrap_or_else(|| "未知".to_owned())
    ));
    out.push_str(&format!(
        "用户根：{}\n",
        user.map(|p| scrub(p.display().to_string()))
            .unwrap_or_else(|| "未知".to_owned())
    ));
    out.push_str(&format!("界面语言：{locale}\n主题：{theme}\n"));
    out.push_str(&format!(
        "日志：{files} 份，{} .. {}\n",
        from.unwrap_or("未知"),
        to.unwrap_or("未知")
    ));
    out.push_str(&format!("后处理记录：{reports} 条\n"));
    for note in notes {
        out.push_str(&format!("  - {note}\n"));
    }
    out
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::io(messages::text("ui.ipc.log.001", &[]))
        .with_detail(e.to_string())
        .with_message_code(CODE_PACK)
}

fn zip_err(e: zip::result::ZipError) -> AppError {
    AppError::io(messages::text("ui.ipc.log.001", &[]))
        .with_detail(e.to_string())
        .with_message_code(CODE_PACK)
}

/// 包里除日志/后处理外还带哪些文件：**当前全部预设工作副本 + 设置真源**。
/// 返回 `包内名 → 盘上源路径`。回收站与 baseline 是历史区，不算"预设文件"，不带。
/// 只列真实存在的文件；目录不存在 = 这一类暂时没有，不是错误。
fn collect_extras(user_root: &Path, internal_root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();

    /* 当前工作副本：local_files 已替我们过 resolve_in 闸（不读用户根外面的东西） */
    for f in crate::runtime::local::local_files(user_root) {
        if f.kind != Some("mkp_preset") {
            continue;
        }
        let from = match crate::fsx::paths::resolve_in(user_root, &f.path) {
            Ok(p) => p,
            Err(_) => continue,
        };
        out.push((
            format!("presets/{}", f.path.trim_start_matches("presets-local/")),
            from,
        ));
    }

    /* 设置真源：没有独立 prefs.json，偏好全在 run/app-state.json */
    let state = internal_root.join("run").join("app-state.json");
    if state.is_file() {
        out.push(("settings/app-state.json".to_owned(), state));
    }
    out
}

/// 文件 mtime → zip 条目的时间字段（本地墙钟，MS-DOS 那套不带时区）。
/// 与 `runtime::backup::zip_time` 同一口径；这条链自己带一份，免得跨模块耦合。
fn zip_time(t: SystemTime) -> Option<zip::DateTime> {
    let local = time::OffsetDateTime::from(t).to_offset(crate::archive::now_local().offset());
    zip::DateTime::from_date_and_time(
        u16::try_from(local.year()).ok()?,
        u8::from(local.month()),
        local.day(),
        local.hour(),
        local.minute(),
        local.second(),
    )
    .ok()
}

/// 一条 zip 条目的选项：压缩方式与时间都由源文件的实际字节决定。
/// 量不到 mtime 就落回默认（1980 —— zip 的"没记时间"哨兵，不编一个假时间）。
fn entry_options(
    path: &Path,
    method: zip::CompressionMethod,
    level: Option<i64>,
) -> zip::write::SimpleFileOptions {
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(level);
    match std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(zip_time)
    {
        Some(when) => opts.last_modified_time(when),
        None => opts,
    }
}

/// 真正打包的那一段（纯函数，判据直接调它 —— 不必造一个 `AppHandle`）。
///
/// 写盘走全仓唯一出口 `fsx::atomic` 的流式那一档；每条日志**逐行脱敏**，
/// 摘要原样写入（它自己就是按脱敏后的路径拼的）。附带三件套流式复制、
/// 用最高级 Deflate；每条目的时间取源文件自己的 mtime。
fn pack_zip(
    zip_path: &Path,
    logs: &Path,
    files: &[rotation::LogFile],
    summary: &str,
    home: Option<&str>,
    attached: &super::log_reports::Attachments,
    extras: &[(String, PathBuf)],
) -> Result<(), AppError> {
    crate::fsx::atomic::atomic_write_stream(zip_path, |file| {
        let mut zip = zip::ZipWriter::new(file);
        /* zip 3.0：level 逐条 entry 传，Deflate 收 0..=9；时间取各自源文件的 mtime */
        let summary_opts = {
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(9));
            match zip_time(SystemTime::now()) {
                Some(when) => opts.last_modified_time(when),
                None => opts,
            }
        };

        zip.start_file("summary.txt", summary_opts)
            .map_err(zip_err)?;
        zip.write_all(summary.as_bytes()).map_err(io_err)?;

        for entry in files {
            let from = logs.join(&entry.name);
            let raw = std::fs::read(&from).map_err(io_err)?;
            let text = String::from_utf8_lossy(&raw);
            let mut body = String::with_capacity(raw.len());
            for line in text.lines() {
                body.push_str(&redact::scrub(line, home));
                body.push('\n');
            }
            let opts = entry_options(&from, zip::CompressionMethod::Deflated, Some(9));
            zip.start_file(format!("logs/{}", entry.name), opts)
                .map_err(zip_err)?;
            zip.write_all(body.as_bytes()).map_err(io_err)?;
        }

        /* 最近几条后处理记录的三件套：原样复制，走流式，不整份进内存 */
        for report in &attached.reports {
            for part in &report.parts {
                let opts = entry_options(&part.src, zip::CompressionMethod::Deflated, Some(9));
                zip.start_file(format!("reports/{}/{}", report.id, part.name), opts)
                    .map_err(zip_err)?;
                let mut src = std::fs::File::open(&part.src).map_err(io_err)?;
                std::io::copy(&mut src, &mut zip).map_err(io_err)?;
            }
        }

        /* 预设工作副本 + 设置真源：逐行过同一道脱敏，家目录不出现在交出去的包里 */
        for (name, from) in extras {
            let raw = std::fs::read(from).map_err(io_err)?;
            let text = String::from_utf8_lossy(&raw);
            let mut body = String::with_capacity(raw.len());
            for line in text.lines() {
                body.push_str(&redact::scrub(line, home));
                body.push('\n');
            }
            let opts = entry_options(from, zip::CompressionMethod::Deflated, Some(9));
            zip.start_file(name, opts).map_err(zip_err)?;
            zip.write_all(body.as_bytes()).map_err(io_err)?;
        }

        zip.finish().map_err(zip_err)?;
        Ok(())
    })
}

/// **打一份日志包**，落在 `dest_dir` 里。
///
/// 逐行脱敏后写进 zip：日志是纯文本，20 MiB 级的东西流式处理，不整包进内存。
#[tauri::command]
pub async fn export_logs(app: AppHandle, dest_dir: String) -> Result<LogExport, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        crate::ipc::traced("exportLogs", |_| {
            let dir = PathBuf::from(dest_dir.trim());
            let shown = dir.display().to_string();
            if dest_dir.trim().is_empty() {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.ipc.log.003",
                    &[("v1", &shown)],
                ))
                .with_message_code(CODE_DEST));
            }
            if !dir.is_dir() {
                return Err(AppError::not_found(messages::text(
                    "ui.ipc.log.003",
                    &[("v1", &shown)],
                ))
                .with_message_code(CODE_DEST));
            }

            let logs = log_dir(&app)?;
            let files = rotation::list(&logs);
            if files.is_empty() {
                return Err(AppError::not_found(messages::text("ui.ipc.log.002", &[]))
                    .with_message_code(CODE_EMPTY));
            }

            let attached = super::log_reports::collect(&app)?;
            let home = app.path().home_dir().ok().map(|p| p.display().to_string());
            let summary = summary_text(
                &app,
                files.len(),
                files.first().map(|f| f.day.as_str()),
                files.last().map(|f| f.day.as_str()),
                attached.report_count(),
                &attached.notes,
            );
            let zip_path = dir.join(format!("MKP-Logs-{}.zip", file_stamp()));
            let extras = collect_extras(
                &crate::fsx::paths::user_root(&app)?,
                &crate::fsx::paths::internal_root(&app)?,
            );

            pack_zip(
                &zip_path,
                &logs,
                &files,
                &summary,
                home.as_deref(),
                &attached,
                &extras,
            )?;

            let bytes = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
            tracing::info!(path = %zip_path.display(), files = files.len(), bytes, "日志包打好了");
            Ok(LogExport {
                path: zip_path.display().to_string(),
                files: files.len(),
                bytes,
            })
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.log.001", &[]))
            .with_detail(e.to_string())
            .with_message_code(CODE_PACK)
    })?
}

/// 在文件管理器里选中那份 zip（导出框那颗「打开位置」）。
///
/// 闸门与备份那条一致：**绝对路径 + `.zip` + 盘上真有**，别的一律拒。
#[tauri::command]
pub async fn reveal_log_export(app: AppHandle, path: String) -> Result<(), AppError> {
    crate::ipc::traced("revealLogExport", |_| {
        let at = PathBuf::from(path.trim());
        let zipped = at
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !at.is_absolute() || !zipped {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.log.004",
                &[],
            )));
        }
        if !at.is_file() {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.log.005",
                &[("v1", &at.display().to_string())],
            )));
        }
        crate::ipc::reveal::reveal_file(&app, &at)
    })
}

/// **打开本机日志目录**（设置页「帮助与诊断」的「打开日志目录」）。
///
/// 目录不在就先建一个空的（与 `open_preset_folder` 同一条先例：打开空目录
/// 比报「找不到」更有用）；只开窗、不读不写日志内容。
#[tauri::command]
pub async fn open_log_folder(app: AppHandle) -> Result<String, AppError> {
    crate::ipc::traced("openLogFolder", |_| {
        let dir = ensure_log_dir(log_dir(&app)?)?;
        super::reveal::open_dir(&app, &dir)?;
        Ok(dir.display().to_string())
    })
}

/// 日志目录不在就建出来：建一个空目录是无害的，它本来就该在。
fn ensure_log_dir(dir: PathBuf) -> Result<PathBuf, AppError> {
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppError::io(messages::text("ui.ipc.log.006", &[]))
                .with_detail(e.to_string())
                .with_message_code(CODE_DIR)
        })?;
    }
    Ok(dir)
}

/// 判据用：清单只列认得出的三种名字，且按日期升序。
#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods)]

    use super::*;

    fn touch(dir: &Path, name: &str, body: &str) {
        std::fs::write(dir.join(name), body).unwrap();
    }

    #[test]
    fn the_plan_lists_only_known_streams_in_date_order() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "ui.log.2026-11-02", "b\n");
        touch(d.path(), "supportease.log.2026-11-01", "a\n");
        touch(d.path(), "notes.txt", "x");
        touch(d.path(), "hook.log.not-a-date", "x");

        let files = rotation::list(d.path());
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["supportease.log.2026-11-01", "ui.log.2026-11-02"]
        );
        assert_eq!(files[0].stream, "app");
        assert_eq!(files[1].stream, "ui");
    }

    #[test]
    fn long_fields_are_cut_not_rejected() {
        assert_eq!(cut("abcdef", 3), "abc…");
        assert_eq!(cut("abc", 3), "abc");
    }

    #[test]
    fn the_log_folder_is_created_when_missing() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("logs");
        assert!(!dir.is_dir());
        assert_eq!(ensure_log_dir(dir.clone()).unwrap(), dir);
        assert!(dir.is_dir());
        /* 已经在的那一份原样返回，不重复建 */
        assert_eq!(ensure_log_dir(dir.clone()).unwrap(), dir);
    }

    #[test]
    fn a_blocked_log_folder_reports_the_dir_code() {
        let d = tempfile::tempdir().unwrap();
        let blocker = d.path().join("logs");
        std::fs::write(&blocker, "not a dir").unwrap();
        let err = ensure_log_dir(blocker).unwrap_err();
        assert!(err.text().contains(CODE_DIR), "{}", err.text());
    }

    /// 包里就两份：`summary.txt` + `logs/<原名>`；日志逐行脱敏，摘要原样带过去。
    #[test]
    fn the_zip_holds_the_summary_and_redacted_logs() {
        let d = tempfile::tempdir().unwrap();
        let logs = d.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        touch(
            &logs,
            "ui.log.2026-11-12",
            "click /Users/wzy/a.toml\npeer 127.0.0.1:8787\n",
        );
        let files = rotation::list(&logs);
        assert_eq!(files.len(), 1);

        let zip_path = d.path().join("MKP-Logs.zip");
        pack_zip(
            &zip_path,
            &logs,
            &files,
            "版本：0.0.11\n",
            Some("/Users/wzy"),
            &crate::ipc::log_reports::Attachments::default(),
            &[],
        )
        .unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_owned())
            .collect();
        assert_eq!(names, vec!["summary.txt", "logs/ui.log.2026-11-12"]);

        let mut body = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("logs/ui.log.2026-11-12").unwrap(),
            &mut body,
        )
        .unwrap();
        assert!(body.contains("click ~/a.toml"), "家目录该变成 ~：{body}");
        assert!(body.contains("peer x.x.x.x:8787"), "IP 该打码：{body}");
        assert!(!body.contains("/Users/wzy"));
    }

    /// 附带内容按 `reports/<id>/…` 进包；每条目的时间是源文件 mtime，不是 1980。
    #[test]
    fn the_zip_holds_attached_reports_with_source_times() {
        let d = tempfile::tempdir().unwrap();
        let logs = d.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        touch(&logs, "ui.log.2026-11-12", "ok\n");
        let files = rotation::list(&logs);

        let src = d.path().join("src.gcode");
        std::fs::write(&src, "; 原件").unwrap();

        /* 把三件套源文件的 mtime 拨到 2024-06-01 12:30:00（本地墙钟） */
        let stamped = time::Date::from_calendar_date(2024, time::Month::June, 1)
            .unwrap()
            .with_time(time::Time::from_hms(12, 30, 0).unwrap())
            .assume_offset(crate::archive::now_local().offset());
        std::fs::File::open(&src)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(SystemTime::from(stamped)))
            .unwrap();

        let mut attached = crate::ipc::log_reports::Attachments::default();
        attached
            .reports
            .push(crate::ipc::log_reports::AttachedReport {
                id: "63288.1_20261011_142431".to_owned(),
                parts: vec![crate::ipc::report::ExportPart {
                    kind: "original",
                    src: src.clone(),
                    name: "original.gcode".to_owned(),
                }],
            });

        /* 附带的预设与设置：家目录该被替换 */
        let preset = d.path().join("custom.toml");
        std::fs::write(&preset, "path = \"/Users/wzy/models/a.3mf\"\n").unwrap();
        let state = d.path().join("app-state.json");
        std::fs::write(&state, "{\"dataRoot\":\"/Users/wzy\"}\n").unwrap();
        let extras = vec![
            ("presets/custom.toml".to_owned(), preset),
            ("settings/app-state.json".to_owned(), state),
        ];

        let zip_path = d.path().join("MKP-Logs.zip");
        pack_zip(
            &zip_path,
            &logs,
            &files,
            "版本：0.0.11\n",
            Some("/Users/wzy"),
            &attached,
            &extras,
        )
        .unwrap();

        let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let names: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().to_owned())
            .collect();
        assert!(names.contains(&"reports/63288.1_20261011_142431/original.gcode".to_owned()));
        assert!(names.contains(&"presets/custom.toml".to_owned()));
        assert!(names.contains(&"settings/app-state.json".to_owned()));

        let mut preset_body = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("presets/custom.toml").unwrap(),
            &mut preset_body,
        )
        .unwrap();
        assert!(
            preset_body.contains("~/models/a.3mf"),
            "预设该脱敏：{preset_body}"
        );
        assert!(!preset_body.contains("/Users/wzy"));

        let entry = zip
            .by_name("reports/63288.1_20261011_142431/original.gcode")
            .unwrap();
        let dt = entry.last_modified().expect("条目该有 mtime");
        assert_eq!((dt.year(), dt.month(), dt.day()), (2024, 6, 1));
        assert_eq!((dt.hour(), dt.minute(), dt.second()), (12, 30, 0));
    }
}
