//! **应用本体这一层**（2026-10-17）：打开预设目录、清理数据、卸载。
//!
//! 三条命令里前两条只扔不建：
//!   · [`open_preset_folder`] 只是把 Finder / 资源管理器喊出来（一个字节都不读）
//!   · [`clear_app_data`] 删的是**用户数据**（`AppData` 那一整棵树），程序本体留着
//!   · [`uninstall`] 删的是**程序本体**，默认**一个字节的数据都不碰**
//!     （`clean_data` 明确点名时才连数据一起删）
//!
//! 为什么单开一个模块：`ipc/prefs.rs` 管的是"用户点出来的一档偏好"，
//! `ipc/catalog.rs` 管"数据从哪儿来"；这几条既不是偏好也不是数据源 ——
//! 它们是**进程与安装包自己**的事。混进去会让"这条命令要不要联网/碰文件"这个问题
//! 又得靠通读代码来回答。
//!
//! # 为什么清理 / 卸载之后都要 `exit`（2026-11-01）
//!
//! 删的那棵树里有 `run/app-state.json`（使用中指针、主题、偏好全在里面）。
//! 进程要是继续活着，界面上那个"当前状态"仍是删之前的那一份，
//! 下一次任何写（换主题、挪窗口）就会把刚清掉的文件原样写回去 ——
//! 用户看到"清了个寂寞"。所以**清完就退**：重新打开才是一张白纸。

use postprocess::diag::messages;

use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::error::AppError;

use super::traced;

/// 打开**用户预设目录**（`<appDataDir>/presets-local`）并把窗口喊出来。
///
/// 「预设位置」那一行的行为就是这个 —— 作者的原话：「预设位置其实也就是打开位置而已，
/// 打开我们那个程序那些文件的位置」。
///
/// ★ 目录不在就先建出来：新建的机器上这个目录可能还没被创建过，
///   报"找不到"只会让用户以为坏了；建一个空目录是**无害**的（它本来就该在）。
/// ★ 与 `ipc::local::reveal_in_folder` 分工不同：那一条认**某一份文件**
///   （还要过用户根的两道闸），这一条只认**那个目录本身** —— 不接受任何由前端拼的路径。
#[tauri::command]
pub async fn open_preset_folder(app: AppHandle) -> Result<String, AppError> {
    traced("openPresetFolder", |_| {
        let dir = preset_folder(&app)?;
        super::reveal::open_dir(&app, &dir)?;
        Ok(dir.display().to_string())
    })
}

/// 用户预设目录 `<appDataDir>/presets-local`（`presets-local/` 那一格）。
fn preset_folder(app: &AppHandle) -> Result<PathBuf, AppError> {
    let user_root = crate::fsx::paths::user_root(app)?;
    let dir = user_root.join(crate::fsx::paths::LOCAL_DIR);
    if !dir.is_dir() {
        /* 建一个空目录：它是"你那些预设该放这儿"的落点，不存在时建成空的无害 */
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppError::io(messages::text("ui.ipc.app.030", &[])).with_detail(e.to_string())
        })?;
    }
    Ok(dir)
}

/// 数据根的只读占用统计（清理确认框用）：路径 + 整棵树当前占多少字节。
///
/// 界面拿它显示「数据根：… · 占用 …」，用户看得见清掉能腾出多少空间再决定。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataUsage {
    pub root: String,
    pub bytes: u64,
}

/// 递归数一棵树的实际文件字节（不跟符号链接；读不进去的条目跳过，不为一个坏项失败）。
fn dir_bytes(path: &Path) -> u64 {
    fn walk(dir: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        let mut sum: u64 = 0;
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                sum = sum.saturating_add(walk(&entry.path()));
            } else if ft.is_file() {
                if let Ok(meta) = entry.metadata() {
                    sum = sum.saturating_add(meta.len());
                }
            }
        }
        sum
    }
    walk(path)
}

#[tauri::command]
pub fn get_data_usage(app: AppHandle) -> Result<DataUsage, AppError> {
    traced("getDataUsage", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        Ok(DataUsage {
            bytes: dir_bytes(&root),
            root: root.display().to_string(),
        })
    })
}

/// **清理整个软件的数据**（2026-11-01，作者：「还有一个清理数据的，就是只清理不卸载」）：
/// 把 `AppData` 那一整棵树删掉（预设、云端原文、归档、回收站、执行记录、备份账、
/// 状态文件、日志），**程序本体留着**，然后退出。
///
/// # 为什么连根目录一起删
///
/// 那棵树里没有一个是"程序本体"：`user/presets-local`（用户预设）、`content`（云端原文）、
/// `recovery`（回收站）、`run`（使用中指针 + 偏好 + 历史）、`gcode_history`（执行归档）、
/// `catalog.json`（目录副本）。留着其中任何一样，"清理"就是不彻底 —— 用户重开发现
/// 使用中指针还指着一份已经不存在的预设，比清空更难解释。
///
/// # 与「清理执行记录」的分工（2026-12-20）
///
/// 「清理数据」框的默认清理是「清理执行记录」（只删 `user/gcode_history`，程序不退）；
/// 这一条是框里的二级入口「清理整个软件的数据」，删整棵树并退出。
///
/// # 与「卸载」的分工
///
/// 卸载删程序本体、默认不碰数据；这一条删数据、不碰本体。两条都**清完就退**。
///
/// # 失败
///
/// 原样报错带码（`E_SYS_CLEAR_DATA_001`）—— 删了一半比完全不删更难查，
/// 所以不静默、也不假装成功。
#[tauri::command]
pub async fn clear_app_data(app: AppHandle) -> Result<(), AppError> {
    traced("clearAppData", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        remove_data_root(&root)?;
        app.exit(0);
        Ok(())
    })
}

/// 删掉数据根（内部根 + 它下面那棵 `user/`）。
///
/// ★ Windows 上日志文件正被本进程开着，`remove_dir_all` 会失败 ⇒ 交给一个 detach 的
///   `cmd`：等两秒（那时我们已经 `exit`）、再删。与卸载那条同一个手法。
fn remove_data_root(root: &Path) -> Result<(), AppError> {
    #[cfg(target_os = "windows")]
    {
        use crate::quiet::Quiet as _;

        std::process::Command::new("cmd")
            .args([
                "/c",
                "timeout",
                "/t",
                "2",
                "/nobreak",
                ">nul",
                "&",
                "rmdir",
                "/s",
                "/q",
                &root.display().to_string(),
            ])
            /* 别在用户眼前开一扇黑框（`cmd` 是控制台程序，见 `crate::quiet`） */
            .quiet()
            .spawn()
            .map_err(|e| {
                AppError::io(messages::text("ui.ipc.app.038", &[]))
                    .with_detail(format!("E_SYS_CLEAR_DATA_001 {e}"))
            })?;
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        /* 不在就先建一个空的：删"一棵不存在的树"不该报错，但也不能什么都不做 —
        让调用方看到同一个落点确实空着 */
        if !root.exists() {
            return Ok(());
        }
        std::fs::remove_dir_all(root).map_err(|e| {
            AppError::io(messages::text("ui.ipc.app.038", &[]))
                .with_detail(format!("E_SYS_CLEAR_DATA_001 {}：{e}", root.display()))
        })
    }
}

/// **卸载应用**：删程序本体，然后退出。
///
/// # 它到底做什么
///
/// - macOS：把 `.app` 包整个删掉（`current_exe` 往上找到 `.app` 那一层），然后退出。
///   正在运行的包被删掉之后系统会留着那些进程，直到它们自己退出 —— 所以我们
///   **先删再退**：删完这一下进程就没了，Dock 上那个图标也没了。
/// - Windows：起一个 detach 的 `cmd`，等我们退出之后再删（正在运行的 exe 删不掉）。
/// - 其他平台：如实报"没做"，**不假装卸掉了**。
///
/// # 用户数据怎么办（2026-11-01 改口）
///
/// `clean_data` 不点名时**一个不碰**（`AppData` 那几棵树原样留着，重装回来还在）；
/// 点名了就先清数据再删本体 —— 界面上那颗开关说的就是这一句，
/// 两条路必须与界面上那几个字一致，否则用户重装回来会发现东西没了 / 还在。
///
/// # 失败
///
/// 原样报错，带错误码（`E_SYS_UNINSTALL_001`）—— 这是不可逆动作，
/// 静默失败会让用户以为已经卸了、结果下次切片器还在调它。
#[tauri::command]
pub async fn uninstall(app: AppHandle, clean_data: bool) -> Result<(), AppError> {
    traced("uninstall", |_| {
        let exe = std::env::current_exe().map_err(|e| {
            AppError::io(messages::text("ui.ipc.app.032", &[])).with_detail(e.to_string())
        })?;

        /* 删了数据还要接着删本体：数据那一步失败就整次停下（不假装卸干净了） */
        if clean_data {
            let root = crate::fsx::paths::internal_root(&app)?;
            remove_data_root(&root)?;
        }

        #[cfg(target_os = "macos")]
        {
            let bundle = macos_app_bundle(&exe)?;
            std::fs::remove_dir_all(&bundle).map_err(|e| {
                /* detail 里带上错误码：卸载是不可逆动作，用户报问题时一个码就能定位 */
                AppError::io(messages::text("ui.ipc.app.033", &[]))
                    .with_detail(format!("E_SYS_UNINSTALL_001 {}：{e}", bundle.display()))
            })?;
            /* 删完就走：进程留着会让 Dock 上留一个空图标 */
            app.exit(0);
            Ok(())
        }

        #[cfg(target_os = "windows")]
        {
            use crate::quiet::Quiet as _;

            /* 正在跑的 exe 删不掉 ⇒ 交给一个 detach 的 cmd：等两秒、删目录、删自己 */
            let dir = exe
                .parent()
                .ok_or_else(|| AppError::io(messages::text("ui.ipc.app.034", &[])))?
                .to_path_buf();
            std::process::Command::new("cmd")
                .args([
                    "/c",
                    "timeout",
                    "/t",
                    "2",
                    "/nobreak",
                    ">nul",
                    "&",
                    "rmdir",
                    "/s",
                    "/q",
                    &dir.display().to_string(),
                ])
                /* 别开黑框（见 `crate::quiet`） */
                .quiet()
                .spawn()
                .map_err(|e| {
                    AppError::io(messages::text("ui.ipc.app.035", &[]))
                        .with_detail(format!("E_SYS_UNINSTALL_001 {e}"))
                })?;
            app.exit(0);
            Ok(())
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = exe;
            Err(
                AppError::io(messages::text("ui.ipc.app.036", &[])).with_detail(
                    ::postprocess::diag::messages::text("ui.ipc.app.why_uninstall_platform", &[]),
                ),
            )
        }
    })
}

/// 从 `…/Foo.app/Contents/MacOS/foo` 往上找到 `…/Foo.app`。
///
/// 找不到就报错 —— **绝不**拿 `current_exe` 自己当目标删（那是"把可执行文件删了
/// 但包装还留着"的半吊子状态，比不删更糟）。
#[cfg(target_os = "macos")]
fn macos_app_bundle(exe: &Path) -> Result<PathBuf, AppError> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            AppError::io(messages::text("ui.ipc.app.037", &[]))
                .with_detail(format!("E_SYS_UNINSTALL_001 {}", exe.display()))
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods)]

    use super::*;

    /// 占用统计把嵌套文件都算进去；不存在的目录算 0（不是错误）。
    #[test]
    fn dir_bytes_counts_nested_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a/b")).unwrap();
        std::fs::write(d.path().join("top.bin"), vec![b'x'; 10]).unwrap();
        std::fs::write(d.path().join("a/b/deep.bin"), vec![b'y'; 20]).unwrap();
        assert_eq!(dir_bytes(d.path()), 30);
        assert_eq!(dir_bytes(&d.path().join("missing")), 0);
    }
}
