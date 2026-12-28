//! 两层数据根 + 防穿越。
//!
//! **为什么分两层**：程序自己管的东西（云端原件、归档、索引、日志、运行状态）放内部根；
//! 用户自己要看要拷的东西（预设副本、导出、报告）放**用户根**。
//!
//! ★ **两个根都住 `appDataDir`（作者 2026-10-05 拍：用户根从 `~/Documents/SupportEase`
//! 搬进程序自己的文件夹）**。两个理由，都是真机踩出来的：
//! 1. macOS 的 `~/Documents` 受 TCC 保护 —— 程序第一次进去会弹「要访问你的文稿文件夹」，
//!    而这个程序**根本不需要用户的 Documents**（2026-10-05：用户点开预设页就被问了一次）；
//! 2. 开了「桌面与文档」iCloud 同步后，Documents 里的文件会被驱逐成占位 stub ——
//!    读出来内容不对，会把 Preset 的 SHA 失效判定变成误报。
//!
//! 用户根住在 `<appDataDir>/user`：它**仍然是独立的一层**（路径语义、防穿越都不变），
//! 只是**落点**从系统目录换成程序目录。用户想拿自己的预设，去「在 Finder 中显示」。
//!
//! **防穿越**：所有相对路径都必须经过 [`resolve_in`]。拒绝绝对路径、拒绝 `..`、拼完还要再确认
//! 结果仍在根内（符号链接能绕过前两条，所以第三条是必须的）。

use postprocess::diag::messages;

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use tauri::{AppHandle, Manager};

use crate::error::AppError;

/* ---------- 工作台工作区（2026-11-02 作者裁定，独立于数据根） ---------- */

/// 工作台的工作区根。**它不跟数据根走** —— 见 [`workspace_root`]。
static WORKSPACE_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// 由 Tauri 的 `setup` 注入一次（`<appDataDir>/workbench/workspace`）。
///
/// # 为什么单独一格，而不是从数据根派生
///
/// 开发模式下**数据根就是仓库**（`workbench/`），草稿于是长期住在仓库里
/// （`.draft/presets`）。作者 2026-11-02 的原话：「不应该在仓库里留一份长期存在的
/// `.draft/presets`」—— AI 和自己都会被两份 TOML 搞混，分不清哪份是正式预设。
///
/// 所以工作区固定落应用数据目录：**仓库里只有正式预设**，草稿是本机状态。
/// 没注入时（`cargo test` / CLI）退回各调用方自己给的兜底路径 —— 测试因此
/// 仍然用临时目录，一个字节都不用改。
pub fn set_workspace_root(root: PathBuf) {
    let _ = WORKSPACE_ROOT.set(root);
}

/// 注入了没有（`None` = 不在 Tauri 里跑，调用方退回自己的兜底）
pub fn workspace_root() -> Option<&'static Path> {
    WORKSPACE_ROOT.get().map(PathBuf::as_path)
}

/// 内部根下首次启动就建齐的子目录
///
/// `index/` 2026-10-08 退役：它唯一住过的东西是 `offsets.json`（校准偏移的孤岛，
/// 只写不读）—— 校准值改随**用户工作副本**走之后这个目录没有消费者了。
/// 盘上遗留的空目录不清理（用户自己删）。
const INTERNAL_DIRS: [&str; 6] = ["cloud", "archive", "logs", "run", "content", "recovery"];
/// **用户自己的预设**住的那个子目录。`pub`：用户线那两条读（`runtime::local`）要认它，
/// 字面量只许有这一处
pub const LOCAL_DIR: &str = "presets-local";

/// 下载事务日志目录（应用内部控制状态，**不进** `INTERNAL_DIRS`，不随备份恢复）。
/// 由事务引擎按需 create_dir_all，通用 ensure_dirs 不碰它（见 docs/m7a-transaction-design.md）。
pub const DOWNLOAD_TX_DIR: &str = "run/download-tx";

/// 事务日志与 staging 的绝对路径（都经 resolve_in 做防穿越校验）。
pub fn download_tx_dir(internal_root: &std::path::Path) -> Result<std::path::PathBuf, AppError> {
    resolve_in(internal_root, DOWNLOAD_TX_DIR)
}
pub fn download_tx_log(
    internal_root: &std::path::Path,
    txid: &str,
) -> Result<std::path::PathBuf, AppError> {
    resolve_in(internal_root, &format!("{DOWNLOAD_TX_DIR}/{txid}.json"))
}
pub fn download_tx_stage(
    internal_root: &std::path::Path,
    txid: &str,
    idx: usize,
) -> Result<std::path::PathBuf, AppError> {
    resolve_in(
        internal_root,
        &format!("{DOWNLOAD_TX_DIR}/{txid}-{idx}.stage"),
    )
}

/// 后处理执行归档的那棵树：`<用户根>/gcode_history`。
///
/// 目录形状照成熟版（`mkpsupporte` 的 `gcode_history`）：
/// `<日期>/<名>_<时刻>{_original.gcode, .gcode, _meta.json}` 三件套。
/// 落点住在**本应用自己的用户根**（`appDataDir/user`）—— 不碰 `~/Documents`
/// （理由见模块头）。`pub`：归档（`crate::archive`）与报告页读口
/// （`crate::ipc::report`）都要认它，字面量只许有这一处。
pub const GCODE_HISTORY_DIR: &str = "gcode_history";

/// **导出**的兜底落点：`<用户根>/exports`。
///
/// ★ 2026-11-04 改判：导出默认落到**桌面**的 `MKP-导出报告/`（见
/// [`crate::ipc::report::DESKTOP_EXPORT_DIR`]）—— 作者：「要不然我清理的时候，
/// 一下就把它清理掉了」。用户根会跟着「清理数据」整批删，而导出的报告是他要留的。
///
/// 这一格因此只剩一个职责：**问不到桌面时**（无桌面环境 / `HOME` 都没有）的兜底，
/// 以及老版本留在 `<用户根>/exports` 下的那批文件**照样按原路径可读**。目录首启动
/// 仍旧建齐（不留一个"老路径突然不存在"的坑）。
pub const EXPORTS_DIR: &str = "exports";

/// 用户根下首次启动就建齐的子目录
const USER_DIRS: [&str; 4] = [EXPORTS_DIR, "reports", LOCAL_DIR, GCODE_HISTORY_DIR];

/// 用户根在**应用数据目录**下的那一个子目录（`<appDataDir>/user`）。
///
/// ★ 它与内部根**并排**，不在内部根里再套一层 `user/…` 之外的东西 ——
/// 两个根都是 `appDataDir` 的一级子树，谁也不会误把对方的文件当自己的。
pub const USER_ROOT_DIR: &str = "user";

/// 应用标识符 —— **与 `tauri.conf.json` 里那个 `identifier` 必须一字不差**
/// （判据 `the_identifier_matches_tauri_conf` 钉着；改配置不改这里，那条判据立刻红）。
///
/// 为什么要有这个常量：**钩子进程不是 Tauri 应用**（它没有 `AppHandle`，只有"干活 + 退出码"），
/// 而它要算内部根来读端点文件、写执行记录 —— 只能靠这个 + 平台规则自己算。
/// 在运行时解析 `tauri.conf.json` 也是一条路，但那样"两处会漂"就没有东西拦着。
pub const APP_IDENTIFIER: &str = "SupportEase";

/// 数据根的环境变量开关（整个盖掉算出来的那个）—— 探针与判据用，**界面的两条入口也认它**，
/// 这样"钩子"与"界面"在同一棵树上看同一份端点文件。
pub const DATA_ROOT_ENV: &str = "MKP_SUPPORT_EASE_DATA";

/// 绿色版（zip 解压即用）的数据目录名 —— 就在可执行文件旁边。
///
/// 它与 `src-tauri/tauri.portable.conf.json` 里的
/// `app.appDirectoriesOverride = "./app-data"` **必须是同一个名字**
/// （判据 `the_portable_override_matches_the_headless_rule` 钉着）。
const PORTABLE_ROOT_DIR: &str = "app-data";

/// 绿色版的数据根：**exe 旁边的 `app-data`**（没有就是 `None`）。
///
/// 界面那一侧不用这个函数 —— 那条路是 Tauri 自己按 `appDirectoriesOverride` 算的，
/// 相对路径的基准正是"可执行文件所在目录"。钩子这一侧没有 `AppHandle`，只能把同一条
/// 规则再走一遍。
///
/// ★ 为什么非认不可（2026-11-18 真机）：两套根的时候，界面把端点写在
/// `<解压目录>\app-data\run\hook.port`，钩子却去读 `%APPDATA%\SupportEase\run\hook.port`
/// —— 拿到的是上一次安装版留下的旧端口，连上去没人听。校准件那一问于是**永远问不到人**，
/// 按"不替用户决定"停下（`W_CALIB_MODE_001`，Bambu 只显示 `Error code: 1`）；
/// 执行记录与日志也跟着写错了树（绿色版的报告页里看不见）。
///
/// 判据只有一条：exe 同级真的有一个 `app-data` 目录。安装版不会误判（安装目录里没有它，
/// 数据在 `%APPDATA%\SupportEase`），开发构建也不会（`target/release/` 里没有）。
fn portable_root_near(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?.join(PORTABLE_ROOT_DIR);
    dir.is_dir().then_some(dir)
}

/// 当前进程是不是绿色版（exe 旁边有 `app-data`）。设置页把它摆在版本号旁边，
/// 让人一眼分清自己跑的是解压即用的那份还是装到本机的那份。
/// 判据与 [`portable_root_near`] 同一条，不在界面另立一套。
pub fn is_portable_install() -> bool {
    std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(portable_root_near)
        .is_some()
}

/// 钩子进程那侧的内部根（没有 `AppHandle` 时用）。
///
/// 平台规则与 Tauri 的 `app_data_dir()` 对齐（Windows `%APPDATA%\<标识符>`、
/// macOS `~/Library/Application Support/<标识符>`、Linux `$XDG_DATA_HOME/<标识符>`），
/// **外加绿色版那一档**（见 [`portable_root_near`]）：exe 旁边有 `app-data` 就用它。
///
/// 算不出来 / 建不出来 ⇒ `None`：钩子那侧**没有界面也不影响干活**，只是这次没人看进度。
fn internal_root_headless_path() -> Option<PathBuf> {
    if let Some(over) = std::env::var_os(DATA_ROOT_ENV) {
        return Some(PathBuf::from(over));
    }
    /* 绿色版：与界面的 `appDirectoriesOverride` 走同一个根（端点 / 日志 / 归档都在这里） */
    if let Some(root) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(portable_root_near)
    {
        return Some(root);
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else {
        /* 两个都没有 ⇒ `None`：不许退成相对路径 —— 那会把数据根落到**当前目录**
        （`unwrap_or_default()` 的空串正好是这么算的），下一层 `ensure_dirs` 还会
        真的在那里建目录。 */
        match std::env::var_os("XDG_DATA_HOME") {
            Some(v) => PathBuf::from(v),
            None => PathBuf::from(std::env::var_os("HOME")?).join(".local/share"),
        }
    };
    Some(base.join(APP_IDENTIFIER))
}

pub fn internal_root_headless() -> Option<PathBuf> {
    let root = internal_root_headless_path()?;
    ensure_dirs(&root, &INTERNAL_DIRS).ok()?;
    Some(root)
}

/// **只读探测**内部根：与 [`internal_root_headless`] 同一套解析，但**不建目录、不落盘**。
///
/// 给工作台的状态查询 / 预演用 —— 它们口头上保证「一个字节都不写」，不该顺手建目录。
/// 目录还不存在时返回 `None`（调用方按「拿不到本机数据目录」降级）。
pub fn internal_root_existing() -> Option<PathBuf> {
    internal_root_headless_path().filter(|root| root.is_dir())
}

pub fn internal_root(app: &AppHandle) -> Result<PathBuf, AppError> {
    /* 探针开关：整个盖掉数据根（钩子那侧认同一个变量 —— 见 `internal_root_headless`） */
    if let Some(over) = std::env::var_os(DATA_ROOT_ENV) {
        let root = PathBuf::from(over);
        ensure_dirs(&root, &INTERNAL_DIRS)?;
        return Ok(root);
    }
    let root = app.path().app_data_dir().map_err(|e| {
        AppError::io(messages::text("ui.fsx.paths.021", &[])).with_detail(e.to_string())
    })?;
    ensure_dirs(&root, &INTERNAL_DIRS)?;
    Ok(root)
}

/// 用户根：`<appDataDir>/user`。
///
/// ★ **不碰 `~/Documents`** —— 那个目录在 macOS 上受 TCC 保护（一进去就弹「要访问你的
/// 文稿文件夹」），而这里放的是程序替用户存的文件，不是用户自己摆在文稿里的东西。
pub fn user_root(app: &AppHandle) -> Result<PathBuf, AppError> {
    let root = internal_root(app)?.join(USER_ROOT_DIR);
    ensure_dirs(&root, &USER_DIRS)?;
    adopt_legacy_local_dir(&root);
    Ok(root)
}

/// 冷启时把**上一代本地预设目录**里用户真有的文件接回来（`presets-mine/` → `presets-local/`）。
///
/// - 放在这里是因为**它保证新目录已经建好**（上面那行 `ensure_dirs`），而且它是
///   用户根的唯一入口 —— 任何用到用户文件的命令都得先过这儿（[`user_root_headless`]
///   那条路也走同一个函数）。
/// - **幂等**：跑完源文件就不在了，第二遍什么也不做；没有"迁移完成"标记这类第二处状态。
/// - **一次进程只跑一遍**（`OnceLock`）：同一进程里反复调 `user_root` 不该反复扫盘；
///   应用重启后再扫一遍是安全的（那时扫的是空目录）。
/// - **失败不拦路**：搬不动 / 撞名都只记日志 —— 用户根照样可用，界面照旧能开。
fn adopt_legacy_local_dir(root: &Path) {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        for one in crate::runtime::local::adopt_legacy_dir(root) {
            match one.outcome {
                crate::runtime::local::LegacyOutcome::Moved => tracing::info!(
                    file = %one.file_name,
                    to = %one.path,
                    "旧目录里的本地预设接回来了（presets-mine → presets-local）"
                ),
                crate::runtime::local::LegacyOutcome::Conflict => tracing::warn!(
                    file = %one.file_name,
                    at = %one.path,
                    "新目录里已经有同名的一份，旧目录那份没动（不覆盖）"
                ),
                crate::runtime::local::LegacyOutcome::Failed(detail) => tracing::warn!(
                    file = %one.file_name,
                    at = %one.path,
                    detail = %detail,
                    "旧目录里的本地预设没搬成，原文件留着"
                ),
            }
        }
    });
}

/// 用户根（**钩子进程**那条路：没有 `AppHandle`，只有平台规则 + 环境变量覆盖）。
///
/// 与 [`user_root`] 同一个落点、同一套子目录；算不出来 / 建不出来 ⇒ `None` ——
/// 与 [`internal_root_headless`] 同一个理由：归档不该让后处理跑不起来
/// （调用方把 `None` 降级成一条警告，见 `crate::archive` 的接入点）。
pub fn user_root_headless() -> Option<PathBuf> {
    let root = internal_root_headless()?.join(USER_ROOT_DIR);
    ensure_dirs(&root, &USER_DIRS).ok()?;
    adopt_legacy_local_dir(&root);
    Some(root)
}

fn ensure_dirs(root: &Path, subs: &[&str]) -> Result<(), AppError> {
    for sub in subs {
        std::fs::create_dir_all(root.join(sub)).map_err(|e| {
            AppError::io(messages::text(
                "ui.fsx.paths.022",
                &[("v1", &root.join(sub).display().to_string())],
            ))
            .with_detail(e.to_string())
        })?;
    }
    Ok(())
}

/// 纯函数版本的解析，便于单测（不需要 AppHandle）。
///
/// 三道判据，缺一道都能被绕过：
/// 1. 拒绝绝对路径 —— `/etc/passwd` 直接过掉拼接；
/// 2. 拒绝 `..` 与其他非普通分量 —— `a/../../x`；
/// 3. 拼完之后**用规范化后的真实路径**再确认仍在根内 —— 符号链接指向根外时前两条都看不出来。
pub fn resolve_in(root: &Path, rel: &str) -> Result<PathBuf, AppError> {
    check_relative(rel)?;

    let joined = root.join(Path::new(rel));

    /* 第三道：比真实路径。
    只有存在的那部分能 canonicalize，所以拿"最深的已存在祖先"来比 ——
    目标文件还不存在（第一次写）是正常情况，不能因此判越界。 */
    let anchor = deepest_existing(&joined);
    let real_anchor = anchor.canonicalize().map_err(|e| {
        AppError::io(messages::text("ui.fsx.paths.023", &[])).with_detail(e.to_string())
    })?;
    let real_root = root.canonicalize().map_err(|e| {
        AppError::io(messages::text("ui.fsx.paths.024", &[])).with_detail(e.to_string())
    })?;

    if !real_anchor.starts_with(&real_root) {
        return Err(
            AppError::permission_denied(messages::text("ui.fsx.paths.025", &[])).with_detail(
                ::postprocess::diag::messages::text(
                    "ui.fsx.paths.why_resolved",
                    &[
                        ("a", &joined.display().to_string()),
                        ("b", &real_anchor.display().to_string()),
                    ],
                ),
            ),
        );
    }

    Ok(joined)
}

/// 前两道闸，**不需要根**：非空、非绝对、无 `..` 与其他非普通分量。
///
/// [`resolve_in`] 在它之上再加第三道（比真实路径）。单独拎出来是给"加载期校验"
/// 用的场合：那时还没有数据根（比如客户端这一轮只释放定义、不释放资产文件本体），
/// 而"路径不能是 `../x`"这条判据与根在不在无关。
pub fn check_relative(rel: &str) -> Result<(), AppError> {
    let rel_path = Path::new(rel);

    if rel.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.fsx.paths.026",
            &[],
        )));
    }

    if rel_path.is_absolute() {
        return Err(
            AppError::permission_denied(messages::text("ui.fsx.paths.027", &[])).with_detail(
                ::postprocess::diag::messages::text("ui.fsx.paths.why_absolute", &[("rel", rel)]),
            ),
        );
    }

    for c in rel_path.components() {
        match c {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir => {
                return Err(
                    AppError::permission_denied(messages::text("ui.fsx.paths.028", &[]))
                        .with_detail(::postprocess::diag::messages::text(
                            "ui.fsx.paths.why_dotdot",
                            &[("rel", rel)],
                        )),
                )
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(
                    AppError::permission_denied(messages::text("ui.fsx.paths.029", &[]))
                        .with_detail(::postprocess::diag::messages::text(
                            "ui.fsx.paths.why_root",
                            &[("rel", rel)],
                        )),
                )
            }
        }
    }

    Ok(())
}

/// 下载锁用的**实际物理落点 key**（M7-A）。
///
/// 先走 resolve_in 三道安全闸，再把"已存在祖先 canonicalize + 剩余分量"拼成物理路径：
/// 两个不同 root 经符号链接指向同一真实目录时，canonicalize 后落到同一路径 ⇒ 同一把锁。
/// 分隔符统一为 `/`；仅在 Windows 折叠大小写（Unix 大小写敏感，绝不折叠）。
pub fn physical_lock_key(root: &Path, rel: &str) -> Result<String, AppError> {
    let joined = resolve_in(root, rel)?;
    let anchor = deepest_existing(&joined);
    let real = anchor.canonicalize().map_err(|e| {
        AppError::io(messages::text("ui.fsx.paths.023", &[])).with_detail(e.to_string())
    })?;
    /* 剩余分量 = joined 中 anchor 之后的部分 */
    let suffix: Vec<_> = joined
        .strip_prefix(&anchor)
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let mut key = real.to_string_lossy().replace('\\', "/");
    for part in suffix {
        key.push('/');
        key.push_str(&part);
    }
    #[cfg(windows)]
    let key = key.to_ascii_lowercase();
    Ok(key)
}

/// 从 path 往上找第一个真实存在的祖先
fn deepest_existing(path: &Path) -> PathBuf {
    let mut cur = path;
    loop {
        if cur.exists() {
            return cur.to_path_buf();
        }
        match cur.parent() {
            Some(p) => cur = p,
            None => return cur.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// **绿色版的数据根就是 exe 旁边的 `app-data`**（2026-11-18 真机：钩子读错了树，
    /// 校准件那一问永远问不到人）。这里咬住"有没有那个目录"这唯一一条判据。
    #[test]
    fn a_portable_build_is_recognised_by_the_app_data_dir_next_to_the_exe() {
        let d = root();
        let exe = d.path().join("SupportEase.exe");
        assert_eq!(portable_root_near(&exe), None, "没有 app-data 就不是绿色版");

        std::fs::create_dir_all(d.path().join("app-data")).unwrap();
        assert_eq!(
            portable_root_near(&exe),
            Some(d.path().join("app-data")),
            "exe 旁边有 app-data 就必须认它（界面用的是同一个根）"
        );

        /* 只有文件、没有目录不算（同名文件不是数据根） */
        let e2 = root();
        crate::fsx::atomic::atomic_write(&e2.path().join("app-data"), b"x").unwrap();
        assert_eq!(portable_root_near(&e2.path().join("SupportEase.exe")), None);
    }

    /// 名字**不许漂**：界面那份配置里写的就是 `./app-data`，改一边不改另一边 =
    /// 又回到"两个根"，而那种坏法在界面上只是"校准件那一问没反应"。
    #[test]
    fn the_portable_override_matches_the_headless_rule() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.portable.conf.json")).unwrap();
        assert_eq!(
            conf["app"]["appDirectoriesOverride"], "./app-data",
            "tauri.portable.conf.json 里的覆盖目录必须是 ./{PORTABLE_ROOT_DIR}"
        );
        assert_eq!(PORTABLE_ROOT_DIR, "app-data");
    }

    #[test]
    fn accepts_plain_relative_path() {
        let d = root();
        let p = resolve_in(d.path(), "run/app-state.json").unwrap();
        assert!(p.starts_with(d.path()));
        assert!(p.ends_with("run/app-state.json"));
    }

    /// [`APP_IDENTIFIER`] 与 `tauri.conf.json` 里的 `identifier` **不许漂**。
    ///
    /// 两边算的是同一棵树（`<appDataDir>/…`）：钩子进程靠常量自己算，界面那侧靠 Tauri 的
    /// `app_data_dir()`。漂了的表现是"钩子把端点文件写到一棵树上、界面在另一棵树上等"，
    /// 而那种失配**没有别的判据能咬住**（两边各自都对）。
    #[test]
    fn the_identifier_matches_tauri_conf() {
        let conf = include_str!("../../tauri.conf.json");
        let parsed: serde_json::Value =
            serde_json::from_str(conf).expect("tauri.conf.json 该是 JSON");
        let declared = parsed["identifier"]
            .as_str()
            .expect("tauri.conf.json 里该有 identifier");
        assert_eq!(
            declared, APP_IDENTIFIER,
            "两处标识符不许漂：配置里是 {declared}，常量是 {APP_IDENTIFIER}"
        );
    }

    /// 钩子那侧的内部根：探针开关（[`DATA_ROOT_ENV`]）能整个盖掉它，且四个子目录建齐
    #[test]
    fn the_headless_root_can_be_overridden() {
        let d = root();
        /*
         * 环境变量是进程级的：设完要**按回原值**，不能一删了事。
         *
         * 别的模块的用例（`hook` 那组）也靠它做隔离 —— 删掉等于把人家那份一起抹了，
         * 那边就跑到别处的根上去了（实测产物 561363 → 43702）。
         */
        let prev = std::env::var_os(DATA_ROOT_ENV);
        unsafe { std::env::set_var(DATA_ROOT_ENV, d.path()) };
        let got = internal_root_headless().expect("给了开关就该算得出根");
        match prev {
            Some(v) => unsafe { std::env::set_var(DATA_ROOT_ENV, v) },
            None => unsafe { std::env::remove_var(DATA_ROOT_ENV) },
        }
        assert_eq!(got, d.path());
        for sub in INTERNAL_DIRS {
            assert!(d.path().join(sub).is_dir(), "{sub} 该建出来");
        }
    }

    #[test]
    fn rejects_parent_dir_escape() {
        let d = root();
        let e = resolve_in(d.path(), "../../etc/passwd").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::PermissionDenied);
    }

    #[test]
    fn rejects_absolute_path() {
        let d = root();
        let e = resolve_in(d.path(), "/etc/passwd").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::PermissionDenied);
    }

    #[test]
    fn rejects_empty_path() {
        let d = root();
        let e = resolve_in(d.path(), "").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
    }

    /// 符号链接：前两道判据都看不出来，只有"比真实路径"这一道拦得住
    #[cfg(unix)]
    #[test]
    fn rejects_symlink_pointing_outside() {
        let d = root();
        let outside = root();
        std::os::unix::fs::symlink(outside.path(), d.path().join("escape")).unwrap();

        let e = resolve_in(d.path(), "escape/secret.txt").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::PermissionDenied);
    }

    /// ★ **用户根不许碰 `~/Documents`**（作者 2026-10-05 拍）。
    ///
    /// 真机代价很具体：macOS 上第一次进 Documents 会弹「要访问你的文稿文件夹」，
    /// 而这个程序根本不需要用户的文稿目录 —— 用户点开预设页就被问了一次。
    /// 这条是**源码扫描**：把系统的那个文档目录 API 写回来，它当场报红。
    ///
    /// ★ 扫**调用**（带左括号）而不是名字：只扫名字的话，这条注释自己就会把它撞红。
    #[test]
    fn the_user_root_never_touches_documents() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/fsx/paths.rs"))
            .expect("读得到本文件");
        // 拼出来再比：**直接写那个名字的话，这一行自己就在被扫的文本里**（自撞）。
        let needle = format!("document{}(", "_dir");
        assert!(
            !src.contains(&needle),
            "用户根不许用系统的文档目录 —— 一碰它就要弹系统授权框"
        );
        assert!(
            src.contains("USER_ROOT_DIR"),
            "用户根应该落在 appDataDir 下一个具名子目录里"
        );
    }

    /// 目标文件还不存在是正常情况（第一次写），不能判成越界
    #[test]
    fn allows_not_yet_existing_file() {
        let d = root();
        assert!(resolve_in(d.path(), "a/b/c/new.json").is_ok());
    }
}
