//! 后处理执行归档 —— 「原文件 + 输出文件 + 执行记录」三件套。
//!
//! # 账落在哪
//!
//! ```text
//! <用户根>/gcode_history/<YYYY-MM-DD>/<名>_<YYYYMMDD_HHMMSS>_original.gcode
//! <用户根>/gcode_history/<YYYY-MM-DD>/<名>_<YYYYMMDD_HHMMSS>.gcode
//! <用户根>/gcode_history/<YYYY-MM-DD>/<名>_<YYYYMMDD_HHMMSS>_meta.json
//! ```
//!
//! 目录形状照成熟版（`mkpsupporte` 的 `prepareBackupBasePath`）：日期子目录 +
//! `<原名去扩展名、去前导点>_<时刻>` 前缀。前导点必须去 —— Bambu Studio 的缓存
//! 文件名以 `.` 开头（`.63288.1.gcode`），带点开头在 macOS 上不可见。
//!
//! # 三条硬规矩
//!
//! 1. **原件先备份**（[`begin`]）：本程序是原地覆盖（`.part` + rename），这一笔
//!    落在覆盖之前 —— 没有它，成功之后原件就没了。
//! 2. **失败与取消也留记录**：都走同一个 [`write_meta`]，差别只在 `error` /
//!    `cancelled` 字段；报告页把它们照进列表（`ok = false`），不许瞒。
//! 3. **归档失败不拖垮后处理**：产物优先。调用方（`hook::run`）把这里的每个错误
//!    降级成一条警告，不改变退出码。
//!
//! # 与报告页的契约
//!
//! `_meta.json` 的字段口径与 [`crate::ipc::report`] 的读口、`PageReport.tsx` 的
//! 消费面**逐键对齐**（`startedAt` / `elapsedMs` / `pipeline[]{id,message,elapsedMs}` /
//! `detail.stats` / `detail.printTime` …）。改字段名等于撕一份已经在用的契约 ——
//! 前端那一屏显示什么，这份文件里就得有什么。

use postprocess::diag::messages;

use std::path::{Path, PathBuf};

use postprocess::pipeline::Step;
use sha2::Digest;
use time::OffsetDateTime;

use crate::error::AppError;

/// 一次归档的落点（原件 / 产物 / 执行记录 + 内核源码快照 + 诊断记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePaths {
    /// 处理前的原文件副本（[`begin`] 写）。
    pub original: PathBuf,
    /// 处理后的输出副本（[`archive_output`] 写）。
    pub output: PathBuf,
    /// 执行记录（[`write_meta`] 写）。
    pub meta: PathBuf,
    /// 编译期内核源码快照（[`crate::kernel_snapshot::write_to`] 写）。
    pub kernel_src: PathBuf,
    /// 涂胶高度判定诊断记录（JSON；成功 / 失败都写）。
    pub diag: PathBuf,
}

/// 归档根：`<用户根>/gcode_history`。`None` = 这台机器上没有数据根
/// （与 `internal_root_headless` 同一套判据、同一条降级路）。
pub fn history_root() -> Option<PathBuf> {
    Some(crate::fsx::paths::user_root_headless()?.join(crate::fsx::paths::GCODE_HISTORY_DIR))
}

/// 现在的本地时间；解析不到时区就回落 UTC —— 归档不该因为时区解析失败而停。
pub fn now_local() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// 日期目录名（`YYYY-MM-DD`；成熟版是 `2006-01-02`，同一个形状）。
pub fn day_dir(now: OffsetDateTime) -> String {
    let fmt = time::macros::format_description!("[year]-[month]-[day]");
    now.format(fmt).unwrap_or_default()
}

/// 文件名时刻（`YYYYMMDD_HHMMSS`；成熟版是 `20060102_150405`）。
pub fn file_stamp(now: OffsetDateTime) -> String {
    let fmt = time::macros::format_description!("[year][month][day]_[hour][minute][second]");
    now.format(fmt).unwrap_or_default()
}

/// 人看的时刻（`YYYY-MM-DD HH:MM:SS`）—— `startedAt`/`finishedAt` 用它，
/// 报告页的行首时间就是它（字典序 = 时间序，报告页排序依赖这一点）。
pub fn display_stamp(now: OffsetDateTime) -> String {
    let fmt = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    now.format(fmt).unwrap_or_default()
}

/// 同一份 G-code 多次切片的**短尾号**（4 位大写字母/数字，36^4 ≈ 168 万种）。
///
/// 同一个模型反复切片时切片器临时文件名相同（如 `.51968.14.gcode`），报告列表与
/// 后处理窗口都会重名、无法对照日志/归档。用本次开始时刻的纳秒做一次混合散列，
/// 取 4 位 base36；同一趟的 Hello / 归档记录 / 报告摘要都用同一个值。
pub fn run_tag_at(now: OffsetDateTime) -> String {
    const ALPHABET: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut x = now.unix_timestamp_nanos() as u64;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    let mut v = x % 1_679_616; // 36^4
    let mut out = [b'0'; 4];
    for slot in out.iter_mut().rev() {
        *slot = ALPHABET[(v % 36) as usize];
        v /= 36;
    }
    out.iter().map(|&b| b as char).collect()
}

/// 给输入文件名加短尾号：`.51968.14.gcode` → `.51968.14-7K2Q.gcode`。
///
/// 尾号加在扩展名之前（不改扩展名，仍是合法的 `.gcode` 显示名）；原临时文件路径不动。
pub fn display_gcode_name(input: &Path, tag: &str) -> String {
    let name = input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.is_empty() || tag.is_empty() {
        return name;
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{}-{}{}", &name[..dot], tag, &name[dot..]),
        _ => format!("{name}-{tag}"),
    }
}

/// 三件套的公共前缀（**纯函数**，判据直接咬它）：
/// `<history_root>/<YYYY-MM-DD>/<剔点原名>_<YYYYMMDD_HHMMSS>`。
pub fn base_path(history_root: &Path, input: &Path, now: OffsetDateTime) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem.trim_start_matches('.');
    history_root
        .join(day_dir(now))
        .join(format!("{stem}_{}", file_stamp(now)))
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut s = base.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// 一条记录的文件名后缀 —— 字面量**只许有这一处**（[`begin`] 拼它，
/// 自动清理 [`crate::retention`] 按它把散文件归回同一条记录）。
pub const ORIGINAL_SUFFIX: &str = "_original.gcode";
/// 见 [`ORIGINAL_SUFFIX`]。判据顺序有讲究：`_original.gcode` 也以 `.gcode` 结尾，
/// 所以要**先长的后短的**（[`record_base`]）。
pub const OUTPUT_SUFFIX: &str = ".gcode";
/// 见 [`ORIGINAL_SUFFIX`]。内核源码快照（确定性 gzip）。
pub const KERNEL_SRC_SUFFIX: &str = "_kernel-src.tar.gz";
/// 见 [`ORIGINAL_SUFFIX`]。涂胶高度判定诊断记录（JSON）。
pub const DIAG_SUFFIX: &str = "_diag.json";
/// 见 [`ORIGINAL_SUFFIX`]。
pub const META_SUFFIX: &str = "_meta.json";

/// 记录里任意一个文件名 → 这条记录的公共前缀（基名）。不是记录文件 ⇒ `None`。
///
/// 自动清理拿它把同一条记录的几个文件**归回一组**（删就整条删）——
/// 与 [`base_path`] 拼出来的是同一份后缀，不是第二处自拼的字符串。
pub fn record_base(file_name: &str) -> Option<&str> {
    for suffix in [
        ORIGINAL_SUFFIX,
        KERNEL_SRC_SUFFIX,
        DIAG_SUFFIX,
        META_SUFFIX,
        OUTPUT_SUFFIX,
    ] {
        if let Some(base) = file_name.strip_suffix(suffix) {
            return Some(base);
        }
    }
    None
}

/// 处理前：建齐目录并把**原件**写进归档。
///
/// 吃调用方已经读进内存的原文，不再读一次盘 —— 钩子读输入文件是管线第 1 步，
/// 原文在手上，再 `read` 一遍纯属浪费。
pub fn begin(
    history_root: &Path,
    input: &Path,
    raw: &str,
    now: OffsetDateTime,
) -> Result<ArchivePaths, AppError> {
    let base = base_path(history_root, input, now);
    let paths = ArchivePaths {
        original: with_suffix(&base, ORIGINAL_SUFFIX),
        output: with_suffix(&base, OUTPUT_SUFFIX),
        meta: with_suffix(&base, META_SUFFIX),
        kernel_src: with_suffix(&base, KERNEL_SRC_SUFFIX),
        diag: with_suffix(&base, DIAG_SUFFIX),
    };
    if let Some(dir) = paths.original.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            AppError::io(messages::text(
                "ui.archive.001",
                &[("v1", &dir.display().to_string())],
            ))
            .with_detail(e.to_string())
        })?;
    }
    crate::fsx::atomic::atomic_write(&paths.original, raw.as_bytes())?;
    Ok(paths)
}

/// 成功后：把输出文件复制进归档。
///
/// 这里是 `fs::copy` 而不是"原子写"：源文件本身就是刚刚由内核原子落盘的那一份，
/// 复制过程再被打断，最多留下一个半截的 `archived .gcode` —— 而它旁边就是原件与
/// 记录，用户的信息一个字都没丢（关键的原子性在原件那一笔上）。
pub fn archive_output(paths: &ArchivePaths, output: &Path) -> Result<(), AppError> {
    std::fs::copy(output, &paths.output).map_err(|e| {
        AppError::io(messages::text(
            "ui.archive.002",
            &[("v1", &paths.output.display().to_string())],
        ))
        .with_detail(e.to_string())
    })?;
    Ok(())
}

/// 写执行记录（成功 / 失败 / 取消都走它）。
pub fn write_meta(paths: &ArchivePaths, meta: &Meta) -> Result<(), AppError> {
    crate::fsx::atomic::atomic_write_json(&paths.meta, meta)
}

/// 写涂胶高度判定诊断记录（成功 / 失败 / 取消都走它）。
pub fn write_diagnostics(paths: &ArchivePaths, json: &str) -> Result<(), AppError> {
    crate::fsx::atomic::atomic_write(&paths.diag, json.as_bytes())
}

/// 参数快照标识：预设 TOML 原文的 SHA-256（与 G-code 文件头里那格同源）。
///
/// 只认原文内容，不读当前盘上预设；同一次处理里钩子在进管线前算一次、
/// 归档写 `detail.snapshot.presetSha256` 时再算一次，两边输入是同一份文本。
pub fn preset_text_sha256(text: &str) -> String {
    let mut h = sha2::Sha256::new();
    h.update(text.as_bytes());
    format!("{:x}", h.finalize())
}

impl ParamSnapshot {
    /// 给参数快照补上预设原文标识（`presetSha256`）。
    pub fn with_preset_sha256(mut self, text: Option<&str>) -> Self {
        self.preset_sha256 = text.map(preset_text_sha256);
        self
    }
}

/// **最近一次处理用的是哪个切片器进程**（2026-10-20）—— 引导层认"我刚才切的那一份"
/// 的取数口（见 [`Meta::slicer_pid`]）。
///
/// # 怎么找"最近"
///
/// - 日期目录名是 `YYYY-MM-DD`，**字典序 = 时间序** ⇒ 倒着排即可；
/// - 同一天里按文件名倒序（名字尾巴是 `YYYYMMDD_HHMMSS`，同样是字典序）；
/// - ★ **只认 `accept` 认下的 pid**：进程号会失效（切片器重启 / 关掉），
///   旧记录里那个号可能已经不属于任何切片器了 —— 判"它还是不是切片器"是**调用方**
///   的事（那半在 `crate::ax`），这里只负责按时间倒序把它递过去。
///   ⇒ 于是"最近那条记录的号已经死了"时会自然落到**上一条还活着**的记录上。
///
/// # 代价
///
/// 只翻最近 [`SCAN_LIMIT`] 份记录（再多就没有意义了：越旧越不可能还在跑），
/// 每份只读一个 JSON 的 `slicer_pid` 一格。
pub fn latest_slicer_pid(history_root: &Path, accept: impl Fn(i32) -> bool) -> Option<i32> {
    let mut days: Vec<_> = std::fs::read_dir(history_root)
        .ok()?
        .flatten()
        .filter(|d| d.path().is_dir())
        .map(|d| d.file_name().to_string_lossy().into_owned())
        .collect();
    days.sort_unstable();
    days.reverse();

    let mut seen = 0usize;
    for day in days {
        let mut metas: Vec<_> = std::fs::read_dir(history_root.join(&day))
            .ok()?
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().ends_with(META_SUFFIX))
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        metas.sort_unstable();
        metas.reverse();
        for name in metas {
            if seen >= SCAN_LIMIT {
                return None;
            }
            seen += 1;
            let text = std::fs::read_to_string(history_root.join(&day).join(&name)).ok()?;
            let pid = serde_json::from_str::<serde_json::Value>(&text)
                .ok()?
                .get("slicerPid")
                .and_then(|v| v.as_i64())
                .and_then(|v| i32::try_from(v).ok());
            if let Some(pid) = pid.filter(|p| accept(*p)) {
                return Some(pid);
            }
        }
    }
    None
}

/// 认"最近那份"时最多翻几条记录（见 [`latest_slicer_pid`]）。
const SCAN_LIMIT: usize = 30;

/// 一份文件的事实（`detail.inputFile` / `detail.outputFile`）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileFact {
    pub path: String,
    pub size_bytes: u64,
    /// 行数：只有输入有（输出文件的行数没有现成来源，不新算一遍）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<u64>,
    pub sha256: String,
}

/// 调用现场（exe + argv）—— 报告页「调用」那一行显示的东西，
/// 也是排查「这份是谁跑的」的唯一线索。
#[derive(Debug, Clone, serde::Serialize)]
pub struct Invocation {
    pub exe: String,
    pub args: Vec<String>,
}

/// 当前进程的调用现场。
pub fn invocation() -> Invocation {
    Invocation {
        exe: std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        args: std::env::args().skip(1).collect(),
    }
}

/// 管线步骤内部的子阶段耗时（当前 pass1 提供：`contact-index` / `main-scan` /
/// `glue-prepare` / `glue-emit`）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepPhaseFact {
    pub id: &'static str,
    pub elapsed_ms: u64,
}

/// 一条管线步骤的账。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStep {
    /// 稳定步骤 id（`input` / `pass1` / …；中文显示名只住 UI）。
    pub id: &'static str,
    pub message: String,
    pub elapsed_ms: u64,
    pub status: PipelineStatus,
    /// 步内子阶段耗时（新增可选键；旧记录没有 ⇒ 空数组不进 JSON）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<StepPhaseFact>,
    /// 这一步自报的多行事实（照旧版 `pipeline[].detail` 的形状：`\n` 分行，
    /// 报告页在步骤名下铺小字）。没有素材的步不写这个键。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// 同样的几行事实，**按字典键 + 参数**存（2026-10-26）。
    ///
    /// 记录里不该存某一刻的句子：同一份 `_meta.json` 现在既能给中文界面读，也能给英文界面读。
    /// `detail` 留着只为老记录（那时只存了句子），新记录一律 `detail_lines`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail_lines: Option<Vec<StepLine>>,
}

/// 步骤明细里的一行：一个键 + 它的参数。渲染在界面（`tr(key, args)`）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StepLine {
    pub key: &'static str,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub args: std::collections::BTreeMap<String, String>,
}

/// 步骤状态：成功跑完 / 在这一步失败 / 在这一步被取消。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PipelineStatus {
    Complete,
    Error,
    Cancelled,
}

impl PipelineStep {
    /// 由内核的逐步耗时（[`postprocess::pipeline::StepTiming`]）构账。
    pub fn from_timing(
        t: &postprocess::pipeline::StepTiming,
        status: PipelineStatus,
        detail: Option<String>,
        detail_lines: Option<Vec<StepLine>>,
    ) -> Self {
        Self {
            id: t.step.id(),
            message: t.message.clone(),
            elapsed_ms: t.elapsed_ms,
            status,
            phases: t
                .phases
                .iter()
                .map(|p| StepPhaseFact {
                    id: p.id,
                    elapsed_ms: p.elapsed_ms,
                })
                .collect(),
            detail,
            detail_lines,
        }
    }
}

/// 打印时间估算的三种状态（写进记录的 `printTimeStatus`）。
///
/// 打印时间是**纯报告数据**（内核零读取），所以可以延后到常驻进程去算：
/// 钩子先落一条 `computing` 就退出，算完再由那一侧补成 `ready`。
pub const PRINT_TIME_COMPUTING: &str = "computing";
pub const PRINT_TIME_READY: &str = "ready";
pub const PRINT_TIME_FAILED: &str = "failed";

/// 涂胶组（`detail.glue`）—— 键名照旧版 `_meta.json` 的 `detail` 同名搬
/// （`glueTotalLength` / `penOffsetX` …），报告页按这些键取值。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueFacts {
    pub glue_total_length: f64,
    pub glue_pen_switches: i64,
    pub glue_pass_count: i64,
    /// mm/s（= 内核 `toolhead.max_speed` ÷ 60，全仓唯一的逆换算点）。
    pub glue_speed: f64,
    pub pen_offset_x: f64,
    pub pen_offset_y: f64,
    pub pen_offset_z: f64,
    pub glue_z_lift_height: f64,
    pub glue_z_lift_height_first_layers: f64,
    pub glue_inter_model_lift_height: f64,
    pub glue_z_offset: f64,
    pub prime_trigger_layers: i64,
    pub prime_total_length: f64,
}

/// 熨烫组（`detail.ironing`）—— **判据的事后事实**，不参与任何判定（2026-11-15）。
///
/// 为什么要有：作者实测一张看着远超「熨烫挤出上限」的熨烫面没被删掉，把上限改成 0.10
/// 才消失。追查的结论是 —— 判据原先按切片器打的**一小块**（一对
/// `M1031 S1 … IRONING_EXTRUSIONS_END`）各自合计，而一张面会被切成几十块，谁都没超。
/// 现在判据把相邻的块**连成一整段（一张面）**再合计，这一组记的就是那个整段。
///
/// ★ 口径与别组一致：**只加不改**。老记录没有这一格 ⇒ 前端整组不摆；
/// `max_e_sum` / `min_coverage` 为 `None` 落 `null`（"没有面" / "没有配对"），
/// 与"0"是两件事。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IroningFacts {
    /// 见到几段连续熨烫（= 几张面；任何模式都记）。
    pub blocks: u32,
    /// 被判掉、没进产物的段数。
    pub removed: u32,
    /// 所有段里最大的挤出合计（mm，耗材长度）；一段都没有 ⇒ `null`。
    pub max_e_sum: Option<f64>,
    /// 这一层最终用熨烫路径的层数（含与支撑面按区域混合）。
    pub layers_ironing: u32,
    /// 这一层整层用支撑面路径的层数。
    pub layers_moisture: u32,
    /// 这一层回退到支撑体（`iface_fallback`）的层数。
    pub layers_fallback: u32,
    /// 参与过配对的覆盖率里最小的那个（%）；一次都没配对 ⇒ `null`。
    pub min_coverage: Option<f64>,
}

/// 擦料塔组（`detail.tower`）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TowerFacts {
    pub tower_layers: i64,
    pub tower_height: f64,
    pub tower_extrude_ratio: f64,
    pub tower_z_lift: f64,
    pub tower_safe_z_offset: f64,
    pub tower_travel_speed: f64,
    pub fast_tower_mode: String,
    /// **切片器自己的擦料塔**（2026-11-04）。
    ///
    /// 报告页「擦料塔」这一组原来只讲 MKP 那份；用户开了 Bambu 的 prime tower 之后
    /// 界面上连开关都看不到。这一段随组出门，前端分两小节摊开
    /// （MKP 擦料塔 / 切片软件擦料塔）。
    ///
    /// 老记录没有这一格 ⇒ 前端按「未知」降级，不假装它是「关」。
    pub slicer_tower: Option<SlicerTowerFacts>,
}

/// 切片器擦料塔（`detail.tower.slicerTower`）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlicerTowerFacts {
    /// 头部 `; enable_prime_tower`。
    pub enabled: bool,
    pub layers: i64,
    pub height: f64,
    pub filament_grams: f64,
    /// 俯视包围盒；没塔块走线时为 `null`。
    pub bbox: Option<SlicerTowerBBox>,
}

/// 俯视矩形（mm）。前端拿它画那个绿框，**不套** MKP 塔的固定形状。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlicerTowerBBox {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

/// 切片工艺组（`detail.slicer`）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlicerFacts {
    pub slicer_version: String,
    pub machine_preset_name: String,
    pub process_preset_name: String,
    pub filament_type: String,
    /// 耗材事实（每槽材料 / 实际用槽 / 界面槽 / 提醒档位），报告回放与开场表同源。
    pub material_facts: postprocess::postproc::material_facts::MaterialFacts,
    pub nozzle_diameter: f64,
    /// **层高**（2026-11-04）：原来这一格只在 `snapshot.ir` 里（回放那条链去解
    /// PascalCase 才拿得到），失败那趟没有快照 ⇒ 回放屏一直是「—」。
    /// 现在随切片组一起写 —— 它本来就是"切片那一刻的工艺参数"，与预报名/耗材同一类。
    pub layer_height: f64,
    pub slicer_ironing_enabled: bool,
    pub ironing_mode: String,
    pub ironing_threshold: f64,
    pub tree_support: bool,
    pub use_disk_wipe: bool,
}

/// **这一趟的参数快照**（2026-10-21，作者：「做那种快照机制 —— 我当时切片的时候的 TOML
/// 和 IR 识别到的这种，对照一下看有没有错误的」）。
///
/// 为什么必须落在记录里、而不是"回头读当前预设"：用户切完往往会接着改预设
/// （真机就是这样把擦料塔从 20 改到 101 的）。"当时用的是哪一份、程序认成了什么"
/// 过了那一刻就再也查不到了。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSnapshot {
    /// 切片那一刻**预设 TOML 里读到的全量参数**（注册表 key → 控件看得懂的字符串）。
    /// 顺序天然稳定（`BTreeMap`），于是两份记录可以逐行 diff。
    pub params: std::collections::BTreeMap<String, String>,
    /// **IR 终态原样**（内核 `Ir` 的 JSON）—— "程序实际认成了什么"。
    ///
    /// 不逐项映射到注册表 key：那需要一张 70 多项的对照表，写一份就多一份会漂的东西；
    /// 报告页把这份 JSON 摆成可折叠的原文，排查时直接比对即可。
    pub ir: serde_json::Value,
    /// **这一份预设里读不出来的参数**（中文名）—— 相对它最初的原文镜像比的。
    ///
    /// 空 = 一项不缺。非空时报告页要说清"这一盘有 N 项用了默认值"（2026-10-21 作者：
    /// 「报告页面能看到这些对应的错误」）—— 缺项不报错，但结果一定不是用户想的那样。
    #[serde(default)]
    pub missing: Vec<String>,
    /// 预设原文 SHA-256（参数快照标识；与输出 G-code 文件头 `paramSnapshot=` 同一格）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_sha256: Option<String>,
}

/// 文件事实 + 统计 + 打印时间（报告页详情区的那几块）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub input_file: FileFact,
    /// 失败 / 取消时没有输出，这一项缺键（前端 `??` 兜底显示 "—"）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<FileFact>,
    /// 切片统计（`ProcessStats` 原样序列化：`towerHeight` / `glueLayerCount` /
    /// `totalLayerNumber` / `maxZHeight` / `originalPrintTime` …）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<serde_json::Value>,
    /// 打印时间估算（`printtime::Result` 原样序列化）。延后时先为 `None`，
    /// 由 [`complete_meta`] 补全。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_time: Option<serde_json::Value>,
    /// 打印时间估算的状态。**不延后时不写这个键**（老记录形态不变）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_time_status: Option<String>,
    /// 估算出的打印秒数（与旧版 `_meta.json` 的 `detail.estimatedPrintSeconds` 同名）——
    /// 报告页拿它与切片器原话比「多了多久」。延后估算时先缺键，[`complete_meta`] 补。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_print_seconds: Option<f64>,
    /// 涂胶组（`detail.glue`）。失败 / 取消没有 IR 终态 ⇒ 不写这一格
    /// （页面口径：后端没给就不摆，不编占位值）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glue: Option<GlueFacts>,
    /// 熨烫组（`detail.ironing`）：判据的事后事实。与 `glue` 同一条 ——
    /// 失败 / 取消没有 pass1 统计 ⇒ 整组不写。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ironing: Option<IroningFacts>,
    /// 擦料塔组（`detail.tower`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tower: Option<TowerFacts>,
    /// 切片工艺组（`detail.slicer`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slicer: Option<SlicerFacts>,
    /// 校准件身份证据链（`detail.calibration`，2026-10-18）。
    ///
    /// **只加不改**：旧记录读到 `null` ⇒ 前端整块不摆（与 `slicer` / `tower` / `relocation`
    /// 同一套习惯）。普通模型那一趟恒为 `null`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibration: Option<CalibrationFacts>,
    /// 本次后处理的 10 条动作事实（`detail.actions`）。旧记录 / 失败记录缺键 ⇒ 前端 10 行全 `—`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<postprocess::pipeline::PostprocActions>,
    /// **参数快照**（`detail.snapshot`，2026-10-21）：预设 TOML 读到的全量参数 + IR 终态。
    ///
    /// 只加不改：旧记录没有这个键 ⇒ 报告页整组不摆（不编）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ParamSnapshot>,
    /// **调试模式那一趟**（`detail.debug`，2026-11-11）。
    ///
    /// 只加不改：普通那一趟恒为 `null`，前端整块不摆。有它时报告页多一组，
    /// 写明「本次是调试模式」以及用了哪几个位置与速度。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<DebugFacts>,
}

/// 调试那一趟的参数（见 [`Detail::debug`]）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugFacts {
    pub wait_x: f64,
    pub wait_y: f64,
    /// 落笔等待位 X。`null` = 跟随驻点位。
    ///
    /// ★ **不加** `skip_serializing_if`：新记录一定写这个键（跟随时是 `null`），
    ///   旧记录根本没有这个键 —— 写回要靠"有没有这个键"分出「跟随」与「没记」，
    ///   两者混成一个值就会把 P 系列的 246 当成 20。
    pub mount_wait_x: Option<f64>,
    /// 收笔等待位 X。`null` = 跟随驻点位（同上）。
    pub unmount_wait_x: Option<f64>,
    pub mount_x: f64,
    pub unmount_x: f64,
    pub speed: f64,
    pub test_mount: bool,
    pub test_unmount: bool,
}

/// **校准件这一趟的证据链**（2026-10-18）。
///
/// 作者原话：「每次处理拿到了什么、从哪里拿到、怎么判断、最终用了什么，都留下记录。
/// 以后出现识别错误、模型版本不对、参数不匹配，都能回头查清楚。」
///
/// 所以这一组回答五件事，**成功与失败都写**：
///
/// | 问题 | 字段 |
/// | --- | --- |
/// | 原始模型是哪个文件、还在不在 | [`ModelOrigin`] |
/// | 3MF 说的是什么 | `identity_3mf` |
/// | 怎么判的 | `verdict` + `note` |
/// | 实测多大、命中哪一档、容差多少 | `measured` / `profile_id` / `tolerance` / `footprint` |
/// | 最终采用什么身份 | `mode` |
///
/// 形状注意：`identity_3mf` 存的是**原值**（可能是旧写法
/// `ZOffset Calibration`），不做归一 —— 排查时要看的就是"它当时到底写了什么"。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationFacts {
    /// 原始模型路径与存在性（值来自切片器临时目录的 `origin.txt`）。
    #[serde(flatten)]
    pub origin: postprocess::gcode::ModelOrigin,
    /// 3MF `MKPSE:Calibration` 的原值；读不到 = `null`。
    pub identity_3mf: Option<String>,
    /// `from_3mf`（3MF 里有身份）/ `absent`（没有、或读不到，原因见 `note`）。
    ///
    /// **只有这两种**：G-code 那一路来源已整条删除（2026-10-18），不再有
    /// `only_gcode` / `conflict` 这些格里解释得通、实际却永远出现不了的值。
    pub verdict: String,
    /// 读不到的原因（人可读、一条）。不是错误，只是解释。
    pub note: Option<String>,
    /// 实测挤出包围盒 `[xMin, xMax, yMin, yMax]`（mm）；经典分支拿不到 = `null`。
    pub measured: Option<[f64; 4]>,
    /// 命中的档 id（`calibration_models.toml` 的 `[[models]] id`）。
    pub profile_id: Option<String>,
    /// 该档的尺寸容差（mm）。
    pub tolerance: Option<f64>,
    /// 该档声明的标称外形 `[宽, 高]`。
    pub footprint: Option<[f64; 2]>,
    /// 最终采用的校准身份（`ZOffset` / `Precise` / `Rough` / `Repetition`；无 = `null`）。
    ///
    /// 多块盘时按 `+` 拼起来（`ZOffset+Precise`）—— 旧消费方按字符串读，不必改；
    /// 逐块细节在 [`Self::plates`]。
    pub mode: Option<String>,
    /// 多块盘时逐块的认档结果（顺序即执行顺序）；单块盘只有一项，旧记录是 `null`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plates: Option<Vec<CalibrationPlateFacts>>,
}

/// 一块校准板的认档结果（[`CalibrationFacts::plates`] 的一项）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationPlateFacts {
    /// 这一块用的身份（`ZOffset` / `Precise` / `Rough` / `Repetition`）。
    pub mode: String,
    /// 这一块自己的实测包围盒 `[xMin, xMax, yMin, yMax]`。
    pub measured: Option<[f64; 4]>,
    pub profile_id: Option<String>,
    pub tolerance: Option<f64>,
    pub footprint: Option<[f64; 2]>,
}

/// **挪塔这件事的记录**（2026-10-18）。
///
/// 报告页 / 执行记录照着它回答四件事：**用户当时选了什么**、塔从哪挪到哪、
/// 挪了多少毫米、挪完复检过没过。作者原话：「我需要你把塔移动的记录进报告里面，
/// 就是怎么移动，多少距离，用户选择自动移动吗？还是选了自己去移动模型停止了」。
///
/// 只有真的走到那一问时才落；别的记录 `null`（旧记录读到 `null` ⇒ 整块不摆）。
///
/// ★ `Deserialize` 是给**通道**用的（2026-11-04）：结算消息 [`crate::hook_ipc::FinishedPayload`]
///   也带这一份，而那条消息两头都要能读（判据 `every_message_survives_the_wire`）。
///   字段是**同一份**，不是给界面另造一个同形的影子结构。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelocationRecord {
    /// 用户选了什么：`relocate`（自动挪塔）/ `model`（自己挪模型）/ `timeout`（没答）/ `unavailable`（板上没位）
    pub choice: String,
    /// 塔左下角，挪之前（mm，**不取整**）
    pub from: [f64; 2],
    /// 塔左下角，挪之后；没挪 = `null`
    pub to: Option<[f64; 2]>,
    /// 直线位移（mm）；没挪 = `null`
    pub moved_mm: Option<f64>,
    /// 挪之前的冲突点数
    pub before_conflict_count: i64,
    /// 挪完复检的冲突点数（没挪 = `null`）
    pub after_conflict_count: Option<i64>,
    /// 挪完复检过没过（`null` = 没挪，谈不上复检）
    pub verified: Option<bool>,
    /// 这一趟用的塔高（mm）—— 斜肋塔的底座随它变大，记下来免得下次复盘时对不上
    pub tower_height_mm: f64,
    /// **挪之前那一份碰撞事实**（2026-10-18）：报告页拿它 + `to` 画"现在 / 挪后"两幅
    /// 俯视图（作者：「成功挪塔的也可以显示，画出来碰撞位置，就是把后处理的那两个板子
    /// 也做进报告页面」）。成功那趟 `Meta.collision` 是 `null`（撞了就走不到成功出口），
    /// 所以事实必须跟着记录走，不能只靠 `collision` 那一格。
    pub before: Option<postprocess::postproc::disk::collision::CollisionFacts>,
}

/// **写这一份记录的内核**：哪一版、哪个提交、哪次编译 —— 写盘那一刻定格。
///
/// 后处理内核与客户端是**同一次编译**（`crates/postprocess` 静态链进同一个 exe），
/// 所以"内核版本"就是 `APP_VERSION`、"编译时刻"就是主程序 exe 的 mtime。
///
/// ★ **必须写进记录，不许读的时候现算**：用户装了新版之后，当前 exe 的 mtime
///   会冒充旧记录的内核时刻 —— 那是在撒谎。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelStamp {
    /// `Cargo.toml` 的版本号（唯一真值，`0.0.19-preview.2` 这种）
    pub version: String,
    /// 构建时那个提交（带 `-dirty` = 编的时候工作区有未提交改动）
    pub commit: String,
    /// 主程序 exe 的 mtime（`YYYY-MM-DD HH:MM:SS +08:00`；读不到是 `unknown`）
    pub built_at: String,
}

impl KernelStamp {
    /// 这一刻跑着的那个内核。
    pub fn current() -> Self {
        Self {
            version: crate::runtime::structure::APP_VERSION.to_owned(),
            commit: crate::GIT_COMMIT.to_owned(),
            built_at: crate::exe_modified_local(),
        }
    }
}

/// **内核源码快照记录**（`_meta.json` 顶层 `kernelSnapshot`，2026-12-20）。
///
/// 只加不改：旧记录没有这一格 ⇒ 读到 `None` ⇒ 报告页/复现工具按"没有快照"处理。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelSnapshotRecord {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

impl KernelSnapshotRecord {
    /// 由编译期快照身份 + 记录目录里的文件名组装。
    pub fn from_current(file: Option<String>) -> Self {
        let info = crate::kernel_snapshot::KernelSnapshotInfo::current();
        Self {
            available: info.available,
            id: info.id,
            sha256: info.sha256,
            file,
            size_bytes: info.size_bytes,
            file_count: info.file_count,
            commit: info.commit,
            dirty: info.dirty,
            diff_sha256: info.diff_sha256,
            version: info.version,
            build_kind: info.build_kind,
            unavailable_reason: info.unavailable_reason,
        }
    }

    pub fn unavailable(reason: String) -> Self {
        Self {
            available: false,
            id: None,
            sha256: None,
            file: None,
            size_bytes: None,
            file_count: None,
            commit: None,
            dirty: None,
            diff_sha256: None,
            version: None,
            build_kind: None,
            unavailable_reason: Some(reason),
        }
    }
}

/// **涂胶高度诊断记录**（`_meta.json` 顶层 `diagnostics`，2026-12-20）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsRecord {
    pub schema_version: u32,
    /// `ok` / `failed` / `unavailable`
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moves: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 一份执行记录（`_meta.json`）。
/// 一次无进度等待（看门狗早警 / 收尾汇总用）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressStallFact {
    pub step: String,
    pub waited_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f32>,
}

/// 本次处理的进度间隔统计（新增可选键；旧记录没有）。
///
/// 用于事后优化：`longestGapMs` 是全过程中相邻两条真实进度事件之间最长的空窗，
/// `stalls` 是达到 2 分钟早警阈值时留下的现场（步骤 / 当时比例 / 已等待时长）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressTimingRecord {
    pub events: u64,
    pub longest_gap_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longest_gap_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longest_gap_fraction: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stalls: Vec<ProgressStallFact>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    /// schema 版本：与原口径（`mkp-ssr` 的 `history.rs`）同口径的 v2。
    pub schema_version: u32,
    pub started_at: String,
    pub finished_at: String,
    pub elapsed_ms: u64,
    pub preset_name: String,
    pub machine_type: String,
    pub preset_path: String,
    pub gcode_path: String,
    /// **报告/窗口里显示的 G-code 名**：原名末尾加 4 位短尾号（`.51968.14-7K2Q.gcode`）。
    /// 旧记录没有这一格 ⇒ 读口退回 `gcodePath` 的文件名（原样不改）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcode_display_name: Option<String>,
    /// **3MF 模型名**（`帕姆.3mf` → `帕姆`）—— 钩子在 G-code 还在切片器临时目录里时
    /// 从旁边的 `origin.txt` / 同名 zip / `_temp_1.config` 取（三级兜底，见
    /// `postprocess::gcode::model_name`），过了那一刻就永远拿不到了。
    ///
    /// 与 `error` 同一档：**落 `null` 而不是缺键** —— 这一格是报告页的契约（列表行与
    /// 「结论 → 文件」都读它），"没有名字"与"老记录里没有这个键"是两件事。
    pub model_name: Option<String>,
    /// **这一趟是**哪个切片器进程**拉起来的**（2026-10-20）—— 钩子模式下父进程就是
    /// 那一趟切片的 Bambu Studio（见 [`crate::parent`]）。
    ///
    /// 为什么要记它：BBS 会**多开**，而"改完参数要回哪一份去重新切片"只有它答得准 ——
    /// "窗口排在最前那份"会挑错（用户可能切着 A 份、手上点着 B 份）。
    /// 引导层读最近一条记录的这一格 ⇒ 认出"最后处理用的是哪个 BBS"。
    ///
    /// ★ **只加不改**：旧记录没有这个键 ⇒ 读到 `null` ⇒ 引导退回"最前那份"，
    /// 与 `collision` / `relocation` 同一套习惯。**拿不到就落 `null`，不编数**。
    pub slicer_pid: Option<i32>,
    /// **写这一份产物的是哪一次编译**（`档位 · 提交 · 编译于 …`，与启动日志同一串）。
    ///
    /// 回答的是「这份文件是不是新代码处理的」—— 以前只能靠启动日志按时间反推，
    /// 而日志会被轮转、会被同名进程搞混。落进记录之后，任意一份产物自己就能答。
    ///
    /// **只加不改**：旧记录没有这个键 ⇒ 读到 `null`。
    pub build: Option<String>,
    /// **写这一份记录的内核**（[`KernelStamp`]，2026-12-06）：版本 / 提交 / 编译时刻。
    ///
    /// 与上一格 `build` 同一次编译、两种说法：`build` 是与启动日志同一串的调试指纹
    /// （带档位），这一格是给人看的三格结构化事实；报告页标题下显示的是它。
    /// **只加不改**：旧记录没有这个键 ⇒ 读口退回从 `build` 拆出提交与编译时刻。
    pub kernel: Option<KernelStamp>,
    pub invocation: Invocation,
    /// 写记录**那一刻**渲好的句子（这一趟的语言）。
    ///
    /// 它不再是真值：真值是下面的 `warning_refs`。留着这一格是因为①旧版本读得懂、
    /// ②人肉打开 `_meta.json` 时一眼能读；报告页只在拿不到指代时才退回它。
    pub warnings: Vec<String>,
    /// 每条警告的**指代**（键 + 参数，2026-11-09）。
    ///
    /// 与 `errorKey` 同一条口径：**存事实不存句子** —— 记录要活过语言切换。
    /// 新记录一律写（没警告就是空数组）；旧记录没有这一格 ⇒ `null` ⇒ 读口退回
    /// "拿那句原文去表里反查键"（见 `ipc::report::localized_warnings_in`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning_refs: Option<Vec<postprocess::diag::messages::MessageRef>>,
    /// 成功 ⇒ `None`（落 `null`，不是缺键：报告页按"有没有 error"判 `ok`）。
    pub error: Option<String>,
    /// 那句"为什么没成"的**字典键**（2026-10-27）。有了它，报告页就能按当前语言
    /// 重说一遍 —— 记录里不再只剩某一刻的那一句。老记录没有这一格。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_key: Option<String>,
    /// 上面那条的占位符值（原始事实，不是词）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_args: Option<std::collections::BTreeMap<String, String>>,
    pub cancelled: bool,
    pub pipeline: Vec<PipelineStep>,
    /**
     * **碰撞那一趟的额外一格**（2026-10-18；只有 `E_GCODE_COLLISION_001` 会写）。
     *
     * 报告页拿它回答"撞在哪、往哪挪多少"（建议那句的码与正文也在里面），并画一张
     * 俯视图。别的失败 / 成功记录一律 `null` —— 于是"有没有这两块"是数据说了算。
     *
     * 键是**新增**的（旧记录没有 ⇒ 读到 `null` ⇒ 整组不摆），不碰任何旧键。
     */
    pub collision: Option<postprocess::postproc::disk::collision::CollisionFacts>,
    /// **挪塔记录**（2026-10-18）：走到了那一问才有，别的一律 `null`。
    pub relocation: Option<RelocationRecord>,
    /// **无稀疏层擦料塔记录**（顶层 `noSparseTower`）：开关关着 / 没走这条路 ⇒ 不写这个键。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_sparse_tower: Option<postprocess::postproc::compact_tower::CompactTowerRecord>,
    /// **模型俯视几何**（2026-10-27）：报告页擦料塔那一栏的俯视图拿它画"模型在板上
    /// 占哪一块"—— 与碰撞那一屏同一套画法、同一个来源（内核 `model_map_facts`）。
    ///
    /// 为什么单独一格：成功那趟 `collision` 恒为 `null`，而作者要看的正是成功那趟。
    /// 也是**新增键**：旧记录读到 `null` ⇒ 那幅图退回"从头算一遍"（见 `ipc::report`）。
    pub model_map: Option<postprocess::postproc::disk::collision::ModelMapFacts>,
    /**
     * **越界那一趟的俯视几何**（2026-11-19）：只有 `E_GCODE_BOUNDARY_00x` 会写。
     *
     * 报告页拿它画"超出范围的那一块"：`pieces` 是每块模型的轮廓（**喷嘴坐标**，
     * 与切片器所见一致），`pen` 是笔尖偏移（另画一层），`limit` 是判据用的允许范围
     * （与消息里那句「允许范围」同一份，**笔尖坐标**）—— 凸出 `limit − pen` 的那部分
     * 在图上标红。
     *
     * 为什么不复用 `modelMap`：那一格按板**裁掉了越界点**（它画的是"模型在板上占哪块"），
     * 而要画的恰恰是被裁掉的那一部分。别的失败 / 成功记录一律 `null`。
     */
    pub boundary: Option<BoundaryRecord>,
    /// 本次处理的内核源码快照（2026-12-20；旧记录没有此键）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kernel_snapshot: Option<KernelSnapshotRecord>,
    /// 本次处理的涂胶高度判定诊断（2026-12-20；旧记录没有此键）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<DiagnosticsRecord>,
    /// 进度事件间隔 / 长等待摘要（2026-12-20；旧记录没有此键）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_timing: Option<ProgressTimingRecord>,
    pub detail: Detail,
}

/// 越界俯视图里塔的真实形状（与报告页 `TowerCoreSvg` 同一份输入）。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryTower {
    pub outer_structure: String,
    pub body_mm: f64,
    pub rib_width: f64,
    pub rib_extra_length: f64,
    pub rib_fillet_wall: bool,
    pub sheath_base_expand: f64,
}

/// 越界那一趟的几何（见 [`Meta::boundary`]）。
///
/// **两套坐标系，别混**：
/// - `pieces[].polygon / bbox` 是**喷嘴坐标**（切片器里看到的位置）；
/// - `limit` 是判据用的允许范围；
/// - `pen` 有值才代表这一趟判的是涂胶路径（笔尖坐标）—— 界面用 `piece + pen`
///   画笔尖那一层、用 `limit − pen` 染红；没有涂胶路径时它是 `null`，两样都不画。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryRecord {
    /// 判据用的允许范围（mm）：`_001` 是机型打印范围，`_002` 是涂胶范围。
    pub limit: postprocess::postproc::disk::collision::Box4,
    /// 笔尖相对喷嘴的偏移（mm）：`[x_offset, y_offset]`；没有涂胶路径时为 `None`。
    pub pen: Option<[f64; 2]>,
    /// 内核真正判超界的那一点（判据坐标系）；界面只标它所在的那一块。
    pub offender: Option<[f64; 2]>,
    /// 擦料塔的判据框（机器坐标）；有塔就给，界图一起画出来。
    pub tower_bbox: Option<postprocess::postproc::disk::collision::Box4>,
    /// 塔的真实形状：前端直接拿它画 `TowerCoreSvg`，不再另画一个红矩形。
    pub tower_shape: Option<BoundaryTower>,
    /// **每块模型**一条：轮廓（凸包，**喷嘴坐标**）+ 框 + 把这块挪进范围的位移。
    ///
    /// 分块的理由（2026-11-19 作者）：多个模型要各自一个箭头，不是整盘一个框。
    pub pieces: Vec<postprocess::postproc::disk::collision::BoundaryPiece>,
}

impl Meta {
    pub const SCHEMA_VERSION: u32 = 2;
}

/// 组装「三组分包（glue / tower / slicer）+ 每步细节」要的全部素材 ——
/// **都是这条链上已经在手的事实**（内核搬出来的 IR 终态 / 统计 / 头部事实，
/// 加上调用方手上的行数与路径）。这里只做搬运与文案，不新算任何值。
pub struct ReportFacts<'a> {
    /// 预设文件名（`job.toml` 的最后一段；拿不到就是空串）。
    pub preset_name: &'a str,
    pub input_lines: u64,
    pub input_bytes: u64,
    pub input_sha256: &'a str,
    /// 输出文件大小（盘上 stat 一次；stat 不到就是 `None` —— 文案少一行，不编数）。
    pub output_bytes: Option<u64>,
    /// 是不是原地覆盖（输出写回输入那一份）。
    pub in_place: bool,
    /// IR 终态（内核 `DetailFacts.ir`）。
    pub ir: &'a postprocess::ir::Ir,
    /// pass1 统计（`ProcessStats`）。
    ///
    /// **`None` = 这一趟没跑到 pass1**（失败 / 取消那一条，2026-11-04）：那些统计
    /// 本来就还没算出来 —— 靠它的两行（层索引 / 涂胶遍数）与整组 `glue`/`tower`
    /// 一律不写，**不拿默认值凑数**。
    pub stats: Option<&'a postprocess::postproc::pass1::ProcessStats>,
    /// pass2 口径的塔高（内核 `Stats.tower_height`）。
    pub tower_height: f64,
    /// 切片软件那一格（**两条出口各算一次、由调用方递进来**）：
    /// 成功 = pass1 认出来的那串；失败 = 头部自报的那串 / 预设里那个名字。
    /// 与开场那张表（`hook::facts_from`）同一条优先链，回放屏才能和当时看到的一致。
    pub slicer_version: String,
    /// 层高（同上：头部自报的优先，其次预设 IR 里那一格）。
    pub layer_height: f64,
    /// **喷嘴直径**（2026-11-04）：与切片软件 / 层高完全同构 —— 也由调用方从开场
    /// 那张表（`hook::facts_from`）递进来。
    ///
    /// ★ 为什么不能读 `ir.machine.nozzle_diameter`：真机那个 0.40mm 来自输入头
    ///   `; nozzle_diameter = 0.4`，是 pass1 才认进 IR 的（见
    ///   `pass1::adopt_nozzle_and_layer_height`）。**失败那趟根本没跑到 pass1**，
    ///   手里是"进管线之前"那份 IR，喷嘴多半还是 0 ⇒ 回放屏 `PETG · —`
    ///   （作者 2026-11-04 截图：「怎么那个喷嘴的尺寸还是没有啊」）。
    ///   开场表本来就是"头部自报优先、其次预设 IR"，把它的结果搬过来即可，
    ///   不新造第二条判据。
    pub nozzle_diameter: f64,
    /// 这一份的耗材事实，成功 / 失败两条归档路径都带（与开场表同一份）。
    pub material_facts: postprocess::postproc::material_facts::MaterialFacts,
    /// 输入头部刮出来的 5 个事实（内核 `HeaderFacts`）。
    pub header: &'a postprocess::pipeline::HeaderFacts,
    /// 校准模式串（非校准模式是空串）。
    pub calibration_mode: &'a str,
    /// **切片那一刻预设 TOML 里的全量参数**（注册表 key → 值）。
    ///
    /// 由调用方读文本 + 注册表算好交进来（archive 只搬运，不碰 catalog）——
    /// 拿不到（读不出文本 / 注册表缺失 / 失败路径）就是 `None` ⇒ 快照整组不摆。
    pub preset_params: Option<&'a std::collections::BTreeMap<String, String>>,
    /// 这一份预设里**读不出来的参数**（中文名，相对最初的原文镜像比；空 = 一项不缺）。
    pub preset_missing: &'a [String],
    /// 第 7 步认档的回执（实测尺寸 / 命中档 / 容差），一块一条。非校准件为空。
    pub calibration_receipt: &'a [postprocess::postproc::calibration::CalibrationReceipt],
    /// **这一趟挪过塔的记录**（2026-11-04）—— 「避让检查」那一组据此多一行
    /// 「已挪塔 X/Y → X/Y（多少 mm）」。
    ///
    /// ★ 与 [`Meta::relocation`] **同一份**（调用方递进来的就是它），不另算：
    ///   作者要的是「挪过就记一次」，两处各写一份判据迟早有一处漏。
    pub relocation: Option<&'a RelocationRecord>,
}

/// 涂胶速度（mm/s）：内核里 `toolhead.max_speed` 是 mm/min（= SpeedLimit × 60），
/// 旧版 `glueSpeed` 是 mm/s —— 除回来，不新造数。
///
/// ★ **全仓唯一的换算点**：归档这份（[`ReportFacts::glue`]）与钩子一开场报的
/// `FactsPayload.glue_speed` 都走这里（两处各写一遍迟早会对不上）。
pub fn glue_speed_of(ir: &postprocess::ir::Ir) -> f64 {
    ir.toolhead.max_speed / 60.0
}

impl ReportFacts<'_> {
    /// **参数快照**（2026-10-21）：预设 TOML 那一份 + IR 终态那一份。
    ///
    /// 缺任何一半都不摆 —— 只有 IR 没有 TOML 就谈不上"对照"，
    /// 而 IR 又序列化不了（不该发生）时给个空对象也不如不给。
    pub fn snapshot(&self) -> Option<ParamSnapshot> {
        let params = self.preset_params?.clone();
        let ir = serde_json::to_value(self.ir).ok()?;
        Some(ParamSnapshot {
            params,
            ir,
            missing: self.preset_missing.to_vec(),
            preset_sha256: None,
        })
    }

    /// 涂胶组。
    ///
    /// `stats` 由调用方递进来（**不读 `self.stats`**）：这一组要的是 pass1 扫出来的
    /// 涂胶总长 / 换笔次数，失败那趟根本没有 —— 那种记录压根不该调用这个函数，
    /// 用参数逼调用方先拿到真数，比在组里塞一排 `unwrap_or(0)` 老实。
    pub fn glue(&self, stats: &postprocess::postproc::pass1::ProcessStats) -> GlueFacts {
        let ir = self.ir;
        GlueFacts {
            glue_total_length: stats.glue_total_length,
            // 旧版 `gluePenSwitches` ← `GlueCutterChanges`（换笔 = 切刀次数）。
            glue_pen_switches: stats.glue_cutter_changes,
            glue_pass_count: ir.glue.pass_count,
            glue_speed: glue_speed_of(ir),
            pen_offset_x: ir.toolhead.x_offset,
            pen_offset_y: ir.toolhead.y_offset,
            pen_offset_z: ir.toolhead.z_offset,
            glue_z_lift_height: ir.glue.z_lift_height,
            glue_z_lift_height_first_layers: ir.glue.z_lift_height_first_layers,
            glue_inter_model_lift_height: ir.glue.inter_model_lift_height,
            glue_z_offset: ir.glue.z_offset,
            prime_trigger_layers: ir.prime.trigger_layers,
            prime_total_length: stats.prime_total_length,
        }
    }

    /// 熨烫组（判据的事后事实）。
    ///
    /// `stats` 与 [`Self::glue`] 同一个理由由调用方递进来：失败那趟没有 pass1 统计，
    /// 那种记录压根不该调用这个函数。
    pub fn ironing(&self, stats: &postprocess::postproc::pass1::ProcessStats) -> IroningFacts {
        let f = &stats.ironing;
        IroningFacts {
            blocks: f.blocks,
            removed: f.removed,
            max_e_sum: f.max_e_sum,
            layers_ironing: f.layers_ironing,
            layers_moisture: f.layers_moisture,
            layers_fallback: f.layers_fallback,
            min_coverage: f.min_coverage,
        }
    }

    /// 擦料塔组。
    pub fn tower(&self) -> TowerFacts {
        let ir = self.ir;
        TowerFacts {
            // 塔层数只认 IR 终态：pass2 每写一层塔 +1（`ir.tower.layer_count`），
            // 与旧版 `detail.towerLayers ← irData.Tower.LayerCount` 同一个来源。
            tower_layers: ir.tower.layer_count,
            tower_height: self.tower_height,
            tower_extrude_ratio: ir.tower.extrude_ratio,
            tower_z_lift: ir.tower.safe_z_offset,
            tower_safe_z_offset: ir.tower.safe_z_offset,
            tower_travel_speed: ir.tower.travel_speed,
            fast_tower_mode: ir.tower.fast_mode.clone(),
            slicer_tower: Some(SlicerTowerFacts {
                enabled: self.header.slicer_tower.enabled,
                layers: self.header.slicer_tower.layers,
                height: self.header.slicer_tower.height,
                filament_grams: self.header.slicer_tower.filament_grams,
                bbox: self.header.slicer_tower.bbox.map(|b| SlicerTowerBBox {
                    min_x: b.min_x,
                    max_x: b.max_x,
                    min_y: b.min_y,
                    max_y: b.max_y,
                }),
            }),
        }
    }

    /// 切片工艺组。
    ///
    /// ★ 这一组**失败那趟也写**（2026-11-04 作者：「像这些信息，就算是失败的，也能显示
    ///   出来呀，因为你读取进去了，知道了呀」）：耗材 / 喷嘴 / 层高 / 切片软件 / 熨烫 /
    ///   支撑类型全是**开跑之前**就读到的（预设 + 输入头部），撞停在那之前一步也不影响。
    ///   真正要等跑完的（涂胶总长、塔层数、打印时间）不在这一组里。
    pub fn slicer(&self) -> SlicerFacts {
        let ir = self.ir;
        SlicerFacts {
            slicer_version: self.slicer_version.clone(),
            machine_preset_name: self.header.machine_preset_name.clone(),
            process_preset_name: self.header.process_preset_name.clone(),
            filament_type: ir.filament.filament_type.clone(),
            material_facts: self.material_facts.clone(),
            nozzle_diameter: self.nozzle_diameter,
            layer_height: self.layer_height,
            slicer_ironing_enabled: self.header.slicer_ironing_enabled,
            ironing_mode: ir.ironing.mode.clone(),
            ironing_threshold: ir.ironing.e_sum_threshold,
            tree_support: ir.machine.tree_support,
            use_disk_wipe: self.use_disk_wipe(),
        }
    }

    /// 这一盘是不是圆盘擦拭（旧版 `detail.useDiskWipe` 的判据）。
    fn use_disk_wipe(&self) -> bool {
        self.ir.wiping.mode == postprocess::ir::WIPING_MODE_DISK
    }

    /// 一条步骤的多行事实，**每行一个字典键 + 参数**（2026-10-26）。
    ///
    /// 记录里存事实，不存句子：同一份 `_meta.json` 中文界面、英文界面各读各的。
    /// 老记录只有 `detail`（当年那句中文），界面那边回落。
    ///
    /// 参数值是**原始事实**（`disk` / `true` / `0.70`），不是任何语言里的词 ——
    /// 词的映射在界面上（`PageReport` 的 `argText`）。
    ///
    /// 没有素材的步返回 `None`（键直接不写）：
    /// - `calib-check`：包围盒 / 质心是管线局部量、没出过门，不编；
    /// - `printtime`：只有一段耗时，报告页的「打印」组已经摆了它的结果。
    pub fn step_detail_lines(&self, step: Step) -> Option<Vec<StepLine>> {
        let line = |key: &'static str, args: &[(&str, &str)]| StepLine {
            key,
            args: args
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        };
        let plain = |key: &'static str| StepLine {
            key,
            args: std::collections::BTreeMap::new(),
        };
        match step {
            Step::Input => Some(vec![
                line(
                    "report.line.readLines",
                    &[("lines", &self.input_lines.to_string())],
                ),
                line(
                    "report.line.fileSize",
                    &[("size", &format!("{:.2}", mib(self.input_bytes)))],
                ),
                line(
                    "report.line.sha",
                    &[(
                        "sha",
                        &self.input_sha256.chars().take(8).collect::<String>(),
                    )],
                ),
            ]),
            Step::Config => (!self.preset_name.is_empty())
                .then(|| vec![line("report.line.preset", &[("name", self.preset_name)])]),
            Step::MachineDetect => Some(vec![
                line(
                    "report.line.gcodeMachine",
                    &[("name", non_empty(&self.ir.machine.gcode_machine_type))],
                ),
                line(
                    "report.line.presetMachine",
                    &[("name", &self.ir.machine.machine_type)],
                ),
                line(
                    "report.line.bed",
                    &[
                        (
                            "w",
                            &format!("{:.0}", self.ir.machine.max_x - self.ir.machine.min_x),
                        ),
                        (
                            "h",
                            &format!("{:.0}", self.ir.machine.max_y - self.ir.machine.min_y),
                        ),
                    ],
                ),
                line(
                    "report.line.zones",
                    &[("count", &self.ir.machine.forbidden_zones.len().to_string())],
                ),
            ]),
            Step::Parse => Some(vec![
                line(
                    "report.line.machine",
                    &[("name", non_empty(&self.ir.machine.gcode_machine_type))],
                ),
                line(
                    "report.line.filament",
                    &[("name", &self.ir.filament.filament_type)],
                ),
                line("report.line.slicer", &[("name", &self.ir.filament.slicer)]),
            ]),
            Step::Support => Some(vec![
                plain(if self.ir.machine.tree_support {
                    "report.line.supportTree"
                } else {
                    "report.line.supportNormal"
                }),
                plain(match self.ir.ironing.mode.as_str() {
                    "off" => "report.line.ironingOff",
                    "on" => "report.line.ironingOn",
                    _ => "report.line.ironingAuto",
                }),
                line(
                    "report.line.ironingThreshold",
                    &[("pct", &format!("{:.1}", self.ir.ironing.coverage_threshold))],
                ),
            ]),
            Step::Collision => {
                let mut lines: Vec<StepLine> = Vec::new();
                // 只有非校准模式这一步真跑碰撞检测（`need_collision_check`）；
                // 过到这儿就是没碰撞 —— 校准模式没跑过，不许写这句结论。
                if self.calibration_mode.is_empty() {
                    lines.push(plain("report.line.collisionOk"));
                    /*
                     * **这一趟挪过塔就单独说一行**（2026-11-04 作者：「管线里面也得记录一次
                     * 移动了的呀」）。
                     *
                     * ★ 为什么单独一行而不是把数字塞进 `collisionOk`：那一句是"**现在**没撞"
                     *   （结论），这一句是"**怎么**才没撞"（过程）。合成一句的话，用户没法
                     *   一眼看出"我这趟是不是被自动挪过"——那正是他要的信息。
                     * ★ 与下面 `towerPos` 不矛盾：那里写的是**终态坐标**，这里是"从哪到哪"。
                     */
                    if let Some(rec) = self.relocation {
                        if let Some(to) = rec.to {
                            lines.push(line(
                                "report.line.towerMoved",
                                &[
                                    ("fromX", &format!("{:.1}", rec.from[0])),
                                    ("fromY", &format!("{:.1}", rec.from[1])),
                                    ("toX", &format!("{:.1}", to[0])),
                                    ("toY", &format!("{:.1}", to[1])),
                                    ("moved", &format!("{:.1}", rec.moved_mm.unwrap_or(0.0))),
                                ],
                            ));
                            lines.push(match rec.verified {
                                Some(true) => plain("report.line.towerMovedOk"),
                                Some(false) => line(
                                    "report.line.towerMovedStill",
                                    &[("n", &rec.after_conflict_count.unwrap_or(0).to_string())],
                                ),
                                None => plain("report.line.towerMovedUnchecked"),
                            });
                        }
                    }
                    lines.push(plain("report.line.inRange"));
                }
                lines.push(line(
                    "report.line.towerType",
                    &[(
                        "type",
                        if self.use_disk_wipe() {
                            "disk"
                        } else {
                            "tower"
                        },
                    )],
                ));
                lines.push(line(
                    "report.line.towerPos",
                    &[
                        ("x", &format!("{:.1}", self.ir.wiping.wiper_x)),
                        ("y", &format!("{:.1}", self.ir.wiping.wiper_y)),
                    ],
                ));
                Some(lines)
            }
            Step::CalibCheck => {
                /* 这一步原来恒为 `None`（只跑 dry-run、什么事实都不留）。现在把认档结果
                摆出来：**成功那趟也写** —— 否则"为什么这次用了加长版的基准"没法解释。
                只写事实，不写结论（结论在 `detail.calibration` 那一组里）。 */
                let r = self.calibration_receipt.first()?;
                let mut lines = Vec::new();
                if let Some(b) = r.measured {
                    lines.push(line(
                        "report.line.calibBox",
                        &[
                            ("w", &format!("{:.4}", b.x_max - b.x_min)),
                            ("h", &format!("{:.4}", b.y_max - b.y_min)),
                            ("x0", &format!("{:.4}", b.x_min)),
                            ("x1", &format!("{:.4}", b.x_max)),
                            ("y0", &format!("{:.4}", b.y_min)),
                            ("y1", &format!("{:.4}", b.y_max)),
                        ],
                    ));
                }
                match (&r.profile_id, r.footprint, r.tolerance) {
                    (Some(id), Some((w, h)), Some(tol)) => lines.push(line(
                        "report.line.calibHitSpec",
                        &[
                            ("id", &id.to_string()),
                            ("w", &w.to_string()),
                            ("h", &h.to_string()),
                            ("tol", &tol.to_string()),
                        ],
                    )),
                    (Some(id), _, _) => lines.push(line("report.line.calibHit", &[("id", id)])),
                    _ => lines.push(plain("report.line.calibClassic")),
                }
                Some(lines)
            }
            Step::Pass1 => {
                /* 没跑到 pass1（失败 / 取消那一条）⇒ 这一组事实根本还不存在 ——
                一行都不写，别拿 0 凑（`stats` 的 `None` 就是"没算"这件事本身） */
                let stats = self.stats?;
                let mut lines = vec![
                    line(
                        "report.line.layersIndexed",
                        &[("count", &stats.total_layer_number.to_string())],
                    ),
                    line(
                        "report.line.passes",
                        &[("count", &self.ir.glue.pass_count.to_string())],
                    ),
                ];
                lines.push(if self.ir.toolhead.first_pen_revitalization_flag {
                    line(
                        "report.line.primeOn",
                        &[
                            ("perModel", yes_no_raw(self.ir.prime.per_model)),
                            ("everyLayer", yes_no_raw(self.ir.prime.every_layer)),
                        ],
                    )
                } else {
                    plain("report.line.primeOff")
                });
                Some(lines)
            }
            Step::Pass2 => {
                /* 同 pass1：塔层数 / 塔高是 pass2 写出来的终态，这一轮没跑到就没有 */
                self.stats?;
                Some(vec![
                    line(
                        "report.line.towerLayers",
                        &[("count", &self.ir.tower.layer_count.to_string())],
                    ),
                    line(
                        "report.line.towerHeight",
                        &[("v", &format!("{:.2}", self.tower_height))],
                    ),
                    line(
                        "report.line.towerType",
                        &[(
                            "type",
                            if self.use_disk_wipe() {
                                "disk"
                            } else {
                                "tower"
                            },
                        )],
                    ),
                    line(
                        "report.line.lift",
                        &[("v", &format!("{:.1}", self.ir.tower.safe_z_offset))],
                    ),
                    line(
                        "report.line.rib",
                        &[("on", yes_no_raw(self.ir.wiping.outer_structure == "rib"))],
                    ),
                    line(
                        "report.line.disc",
                        &[("on", yes_no_raw(self.use_disk_wipe()))],
                    ),
                    plain("report.line.writeDone"),
                ])
            }
            Step::Calibration => {
                let mut lines = vec![line(
                    "report.line.calibMode",
                    &[("v", self.calibration_mode)],
                )];
                match self.ir.safety.calibration_execution_mode.as_str() {
                    "direct_calibrate" => lines.push(plain("report.line.execDirect")),
                    "print_then_calibrate" => lines.push(plain("report.line.execPrintThen")),
                    _ => {}
                }
                lines.push(plain("report.line.calibInserted"));
                Some(lines)
            }
            /* 没写出文件（失败 / 取消那一条）⇒ 这一行不写：`in_place` 是 false、
            `output_bytes` 是 `None`，照原先那样硬写会说成"新建了一个 0 MB 文件" */
            Step::Write => Some(vec![line(
                "report.line.write",
                &[
                    ("how", if self.in_place { "inPlace" } else { "newFile" }),
                    ("size", &format!("{:.2}", mib(self.output_bytes?))),
                ],
            )]),
            Step::PrintTime => None,
        }
    }
}

/// 字节 → MB（÷ 1024²，与前端 `mb()` 同一个数）。
fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1024.0 / 1024.0
}

/// 原始布尔（记录里不存"是/否"这种词，词的映射在界面）。
fn yes_no_raw(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

/// 是 / 否（旧版 `BoolToCN`）。
#[allow(dead_code)]
fn yes_no(v: bool) -> &'static str {
    if v {
        "是"
    } else {
        "否"
    }
}

/// 空串兜底：机型认不出时内核写 `UNKNOWN`，但空串也要有个说法 —— 文案不留空。
fn non_empty(s: &str) -> &str {
    if s.is_empty() {
        "UNKNOWN"
    } else {
        s
    }
}

/// 读一份文件的 sha256（输入 / 输出的事实）。
pub fn sha256_of(path: &Path) -> Result<String, AppError> {
    let mut file = std::fs::File::open(path).map_err(|e| {
        AppError::io(messages::text(
            "ui.archive.003",
            &[("v1", &path.display().to_string())],
        ))
        .with_detail(e.to_string())
    })?;
    let mut hasher = sha2::Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|e| {
        AppError::io(messages::text(
            "ui.archive.004",
            &[("v1", &path.display().to_string())],
        ))
        .with_detail(e.to_string())
    })?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// 组装一份文件事实（大小从盘上取，行数与 sha 由调用方给 —— 它们已经在手上）。
///
/// ★ **只适用于"盘上那份就是要写的那份"**（即输出文件）。输入文件**不能**用它 ——
/// 见 [`input_file_fact`]。
pub fn file_fact(path: &Path, lines: Option<u64>, sha256: String) -> Result<FileFact, AppError> {
    let size_bytes = std::fs::metadata(path)
        .map_err(|e| {
            AppError::io(messages::text(
                "ui.archive.005",
                &[("v1", &path.display().to_string())],
            ))
            .with_detail(e.to_string())
        })?
        .len();
    Ok(FileFact {
        path: path.display().to_string(),
        size_bytes,
        lines,
        sha256,
    })
}

/// 组装**输入侧**的文件事实：大小**必须由调用方给**（原文字节数），不从盘上读。
///
/// 为什么不能 [`file_fact`] 那样从盘上取：本程序是**原地覆盖**，`_meta.json` 在写盘
/// **之后**才组装 —— 那一刻 `job.gcode` 里已经是**输出**了，从盘上量出来的会是
/// 输出的大小（实测踩过：输入被记成 26,877,295 = 输出大小，而真实输入是 23.76 MB）。
pub fn input_file_fact(
    path: &Path,
    size_bytes: u64,
    lines: Option<u64>,
    sha256: String,
) -> FileFact {
    FileFact {
        path: path.display().to_string(),
        size_bytes,
        lines,
        sha256,
    }
}

/// 按记录 id 找 `<日期>/<id>_meta.json`（id 全树唯一，文件名即 id）。
///
/// 目录约定与报告页读口（`ipc::report`）同一套 —— 这一份也给"补全"那一侧用。
pub fn find_meta(history_root: &Path, id: &str) -> Option<PathBuf> {
    let days = std::fs::read_dir(history_root).ok()?;
    for day in days.flatten() {
        if !day.path().is_dir() {
            continue;
        }
        let candidate = day.path().join(format!("{id}_meta.json"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// 补全一条记录：**读-改-写，原子落盘**（走唯一的写盘出口）。
///
/// 补全的两样东西都是"报告用途"、且都要读/复制一份 26MB 级的输出 ——
/// 钩子把它们交给常驻进程，自己写完记录就退。
///
/// 只动 `detail.outputFile` / `detail.printTime` 与顶层 `printTimeStatus`
/// 这三个键 —— 其余字段原样保留（先读后写，不重建整份记录）。
pub fn complete_meta(
    meta_path: &Path,
    output_file: Option<FileFact>,
    print_time: Option<serde_json::Value>,
) -> Result<(), AppError> {
    let text = std::fs::read_to_string(meta_path).map_err(|e| {
        AppError::io(messages::text("ui.archive.006", &[])).with_detail(e.to_string())
    })?;
    let mut meta: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        AppError::corrupted(messages::text("ui.archive.007", &[])).with_detail(e.to_string())
    })?;
    {
        let Some(obj) = meta.as_object_mut() else {
            return Err(AppError::corrupted(messages::text("ui.archive.008", &[])));
        };
        let detail = obj.entry("detail").or_insert_with(|| serde_json::json!({}));
        if let Some(of) = output_file {
            detail["outputFile"] = serde_json::to_value(of).map_err(|e| {
                AppError::io(messages::text("ui.archive.009", &[])).with_detail(e.to_string())
            })?;
        }
        if let Some(pt) = print_time {
            // 估算秒数与 printTime 同批落：`detail.estimatedPrintSeconds` 是旧版同名的
            // 单列数字（报告页拿它算「比切片器预估多了多久」）。
            if let Some(total) = pt.get("totalSeconds").and_then(|v| v.as_f64()) {
                detail["estimatedPrintSeconds"] = serde_json::json!(total);
            }
            detail["printTime"] = pt;
        }
        obj.insert(
            "printTimeStatus".to_string(),
            serde_json::json!(PRINT_TIME_READY),
        );
    }
    crate::fsx::atomic::atomic_write_json(meta_path, &meta)
}

/// 估算失败（或文件已经不在）时把状态标成 `failed` —— **不许留着 `computing`**，
/// 否则报告页会一直显示"正在估算"。
pub fn mark_print_time_failed(meta_path: &Path) -> Result<(), AppError> {
    let text = std::fs::read_to_string(meta_path).map_err(|e| {
        AppError::io(messages::text("ui.archive.010", &[])).with_detail(e.to_string())
    })?;
    let mut meta: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        AppError::corrupted(messages::text("ui.archive.011", &[])).with_detail(e.to_string())
    })?;
    if let Some(obj) = meta.as_object_mut() {
        obj.insert(
            "printTimeStatus".to_string(),
            serde_json::json!(PRINT_TIME_FAILED),
        );
    }
    crate::fsx::atomic::atomic_write_json(meta_path, &meta)
}

#[cfg(test)]
mod tests {
    // 判据要造真实文件（原件、输出体、`_meta.json`）—— 生产代码的写盘一律走
    // `fsx::atomic` 那一个洞，这里的 `std::fs::write` 只活在测试里。
    #![allow(clippy::disallowed_methods)]

    use super::*;
    use time::macros::datetime;

    /// 延后的打印时间：`computing` → 补全成 `ready`，且**其余字段一字不动**。
    #[test]
    fn deferred_print_time_is_completed_in_place() {
        let d = tempfile::tempdir().unwrap();
        let input = d.path().join("in.gcode");
        std::fs::write(&input, "G1 X1\n").unwrap();
        let paths = begin(
            d.path(),
            &input,
            "G1 X1\n",
            datetime!(2026-10-10 1:00:00 +8),
        )
        .unwrap();

        let meta = serde_json::json!({
            "startedAt": "2026-10-10 01:00:00",
            "elapsedMs": 1234,
            "detail": {
                "inputFile": {"path": "x", "sizeBytes": 6, "sha256": "s"},
                "stats": {"glueLayerCount": 7},
            },
            "printTimeStatus": "computing",
        });
        std::fs::write(&paths.meta, serde_json::to_string(&meta).unwrap()).unwrap();

        let pt = serde_json::json!({"totalSeconds": 17046.8, "segments": 708937});
        complete_meta(&paths.meta, None, Some(pt)).expect("补全打印时间");

        let back: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.meta).unwrap()).unwrap();
        assert_eq!(back["printTimeStatus"], "ready");
        assert_eq!(back["detail"]["printTime"]["segments"], 708937);
        // 估算秒数与 printTime 同批补上（旧版同名的单列数字，报告页拿它比对）
        assert_eq!(back["detail"]["estimatedPrintSeconds"], 17046.8);
        // 其余字段必须原样保留（读-改-写，不重建整份记录）
        assert_eq!(back["elapsedMs"], 1234);
        assert_eq!(back["detail"]["stats"]["glueLayerCount"], 7);
        assert_eq!(back["detail"]["inputFile"]["sizeBytes"], 6);
    }

    /// 估算失败**不许**留着 `computing` —— 否则报告页永远显示"正在估算"。
    #[test]
    fn failed_estimation_is_marked_not_left_computing() {
        let d = tempfile::tempdir().unwrap();
        let input = d.path().join("in.gcode");
        std::fs::write(&input, "G1 X1\n").unwrap();
        let paths = begin(
            d.path(),
            &input,
            "G1 X1\n",
            datetime!(2026-10-10 1:00:00 +8),
        )
        .unwrap();
        std::fs::write(
            &paths.meta,
            r#"{"elapsedMs":1,"printTimeStatus":"computing"}"#,
        )
        .unwrap();

        mark_print_time_failed(&paths.meta).expect("标失败");
        let back: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.meta).unwrap()).unwrap();
        assert_eq!(back["printTimeStatus"], "failed");
        assert_eq!(back["elapsedMs"], 1);
    }

    /// 输入侧的大小必须来自调用方（原文），**不是**盘上的现文件。
    /// 回归：曾经因为原地覆盖，把输入大小记成了输出大小。
    #[test]
    fn input_file_size_comes_from_the_caller_not_the_disk() {
        let d = tempfile::tempdir().unwrap();
        let input = d.path().join("in.gcode");
        std::fs::write(&input, "G1 X1\n").unwrap();

        // 模拟"原地覆盖"：同一个路径上的内容被换成了更长的一份
        std::fs::write(&input, "G1 X1\nG1 X2\nG1 X3\n").unwrap();
        let fact = input_file_fact(&input, 6, Some(1), "sha".into());

        assert_eq!(fact.size_bytes, 6, "大小必须是调用方给的原文字节数");
        assert_eq!(fact.lines, Some(1));
        assert_eq!(fact.path, input.display().to_string());
        // 对照：从盘上取会拿到"覆盖后"的 18 字节 —— 这正是 bug 的形态
        assert_eq!(
            file_fact(&input, None, String::new()).unwrap().size_bytes,
            18,
            "file_fact 读的是盘上的现文件（输出侧才该这么做）"
        );
    }

    /// 命名规则：**前导点必须去掉**（Bambu Studio 的缓存文件名以 `.` 开头，
    /// 带点在 macOS 上不可见），目录用日期、前缀带时刻。
    #[test]
    fn base_path_strips_leading_dot_and_uses_day_dir() {
        let root = Path::new("/tmp/hist");
        let now = datetime!(2026-10-09 22:08:51 +8);
        let base = base_path(root, Path::new("C:/tmp/Metadata/.63288.1.gcode"), now);
        assert_eq!(
            base,
            root.join("2026-10-09").join("63288.1_20261009_220851"),
            "目录 = 日期，文件名 = 剔点原名 + 下划线 + 时刻"
        );
    }

    /// 三件套的落点：原文件 / 输出 / 记录，都挂在同一个前缀上。
    #[test]
    fn begin_writes_original_and_returns_three_paths() {
        let d = tempfile::tempdir().unwrap();
        let now = datetime!(2026-10-09 22:08:51 +8);
        let paths = begin(
            d.path(),
            Path::new("/tmp/input/.63288.1.gcode"),
            "G1 X1\n",
            now,
        )
        .expect("归档原件");

        assert!(paths
            .original
            .ends_with("63288.1_20261009_220851_original.gcode"));
        assert!(paths.output.ends_with("63288.1_20261009_220851.gcode"));
        assert!(paths.meta.ends_with("63288.1_20261009_220851_meta.json"));
        assert!(paths
            .kernel_src
            .ends_with("63288.1_20261009_220851_kernel-src.tar.gz"));
        assert!(paths.diag.ends_with("63288.1_20261009_220851_diag.json"));
        assert_eq!(
            std::fs::read_to_string(&paths.original).unwrap(),
            "G1 X1\n",
            "原件内容 = 交给它的原文，一个字节不差"
        );
    }

    /// **归组口径**：三件套里任意一个文件名都能还原到同一条记录的基名
    /// （自动清理按它把散文件归回一组，删就整条删）；不是三件套的东西不认。
    #[test]
    fn record_base_groups_the_trio_and_rejects_outsiders() {
        let base = "63288.1_20261009_220851";
        for name in [
            format!("{base}_original.gcode"),
            format!("{base}.gcode"),
            format!("{base}_meta.json"),
            format!("{base}_kernel-src.tar.gz"),
            format!("{base}_diag.json"),
        ] {
            assert_eq!(record_base(&name), Some(base), "{name} 归不回同一条记录");
        }
        /* 名前缀自己带 `_original` 的原件：剥的必须是**最后那个后缀**，前缀原样留着 */
        assert_eq!(
            record_base("x_original_20261009_220851_original.gcode"),
            Some("x_original_20261009_220851")
        );
        /* 不是三件套的东西（临时文件 / 用户塞进来的）不认 —— 清理一个都不碰 */
        assert_eq!(record_base("notes.txt"), None);
        assert_eq!(record_base("readme"), None);
        assert_eq!(record_base(""), None);
    }

    /// 造一份「成功记录」的报告素材（判据共用）：IR 只填被读到的那些字段。
    struct Sample {
        ir: postprocess::ir::Ir,
        stats: postprocess::postproc::pass1::ProcessStats,
        header: postprocess::pipeline::HeaderFacts,
        preset_name: String,
        sha: String,
        /// 挪塔记录（`None` = 这一趟没挪过 —— 大部分判据用这个）
        relocation: Option<RelocationRecord>,
    }

    impl Sample {
        fn facts(&self) -> ReportFacts<'_> {
            ReportFacts {
                preset_name: &self.preset_name,
                input_lines: 909_465,
                input_bytes: 23_758_782,
                input_sha256: &self.sha,
                output_bytes: Some(24_000_000),
                in_place: true,
                ir: &self.ir,
                stats: Some(&self.stats),
                tower_height: 6.46,
                slicer_version: self.stats.slicer_version.clone(),
                layer_height: 0.2,
                /* 与 hook 那条"头部自报优先"同值：这份夹具的 IR 里是 0.4 */
                nozzle_diameter: self.ir.machine.nozzle_diameter,
                material_facts: postprocess::postproc::material_facts::MaterialFacts::default(),
                header: &self.header,
                calibration_mode: "",
                calibration_receipt: &[],
                /* 判据不摆快照（要摆的那条专门测，见 `snapshot_carries_toml_and_ir`） */
                preset_params: None,
                preset_missing: &[],
                /* 没挪过塔 ⇒ 明细里不多那一行（要测的那条见 `pipeline_lists_the_move`） */
                relocation: self.relocation.as_ref(),
            }
        }
    }

    fn sample() -> Sample {
        let mut ir = postprocess::ir::Ir::default();
        ir.toolhead.max_speed = 5400.0; // = 90 mm/s × 60
        ir.glue.pass_count = 1;
        ir.glue.z_lift_height = 5.0;
        ir.glue.z_lift_height_first_layers = 6.0;
        ir.glue.inter_model_lift_height = 2.0;
        ir.glue.z_offset = -0.05;
        ir.prime.trigger_layers = 30;
        ir.tower.layer_count = 536;
        ir.tower.extrude_ratio = 1.0;
        ir.tower.safe_z_offset = 0.6;
        ir.tower.travel_speed = 200.0;
        ir.tower.fast_mode = "fast".into();
        ir.wiping.mode = postprocess::ir::WIPING_MODE_DISK.into();
        ir.wiping.wiper_x = 20.0;
        ir.wiping.wiper_y = 20.0;
        ir.ironing.mode = "auto".into();
        ir.ironing.e_sum_threshold = 7.9;
        ir.ironing.coverage_threshold = 20.0;
        ir.machine.nozzle_diameter = 0.4;
        ir.machine.gcode_machine_type = "A1Mini".into();
        ir.machine.machine_type = "A1_MINI".into();
        ir.machine.max_x = 180.0;
        ir.machine.max_y = 180.0;
        ir.filament.filament_type = "PETG".into();
        ir.filament.slicer = "BambuStudio".into();

        let stats = postprocess::postproc::pass1::ProcessStats {
            glue_total_length: 344.836_999_999_999_76,
            glue_cutter_changes: 1,
            prime_total_length: 35.449,
            slicer_version: "BambuStudio 02.06.01.55".into(),
            total_layer_number: 539,
            ..Default::default()
        };

        Sample {
            ir,
            stats,
            header: postprocess::pipeline::HeaderFacts {
                machine_preset_name: "Bambu Lab A1 mini 0.4 nozzle".into(),
                process_preset_name: "0.20mm Standard @BBL A1M".into(),
                slicer_ironing_enabled: false,
                three_mf_file_name: ".65112.2_.gcode.3mf".into(),
                model_name: Some("帕姆".into()),
                slicer_tower: postprocess::postproc::prime_tower::scan(&[]),
            },
            preset_name: "A1MF.toml".into(),
            sha: "dea417626c060af54c11e3613468153148046c81a57f358ea86d63805aacd771".into(),
            relocation: None,
        }
    }

    /// **挪过塔的那一趟，「避让检查」里要记一次**（2026-11-04 作者：「管线里面也得记录
    /// 一次移动了的呀」）。
    ///
    /// 三件事一起钉：① 那一行在；② 四个坐标与"挪了多少"都在参数里（报告页直接照它渲染，
    /// 少一个就出来 `{fromX}` 这种裸花括号）；③ 紧跟一句复检结论 —— 作者要的是"挪了"，
    /// 但读者还要知道"挪完到底行不行"。
    #[test]
    fn pipeline_lists_the_move() {
        let mut s = sample();
        s.relocation = Some(RelocationRecord {
            choice: "relocate".to_owned(),
            from: [174.0, 113.0],
            to: Some([190.1, 116.4]),
            moved_mm: Some(16.4),
            before_conflict_count: 13907,
            after_conflict_count: Some(0),
            verified: Some(true),
            tower_height_mm: 62.4,
            before: None,
        });
        let facts = s.facts();
        let lines = facts.step_detail_lines(Step::Collision).unwrap();

        let moved = lines
            .iter()
            .find(|l| l.key == "report.line.towerMoved")
            .expect("挪过塔就必须有这一行");
        for (k, want) in [
            ("fromX", "174.0"),
            ("fromY", "113.0"),
            ("toX", "190.1"),
            ("toY", "116.4"),
            ("moved", "16.4"),
        ] {
            assert_eq!(
                moved.args.get(k).map(String::as_str),
                Some(want),
                "{k} 没带上"
            );
        }

        /* 复检过 ⇒ 紧跟一句"没问题"（不复检 / 仍撞是另外两句，见上面那三支） */
        assert!(
            lines.iter().any(|l| l.key == "report.line.towerMovedOk"),
            "复检干净时要跟一句"
        );
        /* 「无碰撞」那句仍在（结论与过程分开说，谁也不替谁） */
        assert!(lines.iter().any(|l| l.key == "report.line.collisionOk"));
    }

    /// 三组分包（`detail.glue/tower/slicer`）的键名照旧版 `_meta.json` **逐字搬** ——
    /// 报告页按这些键取值，改一个键等于撕一处契约。
    #[test]
    fn glue_tower_slicer_keys_match_the_old_meta() {
        let s = sample();
        let facts = s.facts();

        let glue = serde_json::to_value(facts.glue(&s.stats)).unwrap();
        for key in [
            "glueTotalLength",
            "gluePenSwitches",
            "gluePassCount",
            "glueSpeed",
            "penOffsetX",
            "penOffsetY",
            "penOffsetZ",
            "glueZLiftHeight",
            "glueZLiftHeightFirstLayers",
            "glueInterModelLiftHeight",
            "glueZOffset",
            "primeTriggerLayers",
            "primeTotalLength",
        ] {
            assert!(glue.get(key).is_some(), "涂胶组缺键：{key}");
        }
        assert_eq!(glue["glueSpeed"], 90.0, "mm/min ÷ 60 回旧版的 mm/s");
        assert_eq!(glue["glueZOffset"], -0.05);
        assert_eq!(glue["gluePenSwitches"], 1, "换笔 ← GlueCutterChanges");

        let tower = serde_json::to_value(facts.tower()).unwrap();
        for key in [
            "towerLayers",
            "towerHeight",
            "towerExtrudeRatio",
            "towerZLift",
            "towerSafeZOffset",
            "towerTravelSpeed",
            "fastTowerMode",
        ] {
            assert!(tower.get(key).is_some(), "擦料塔组缺键：{key}");
        }
        assert_eq!(tower["towerLayers"], 536, "塔层数认 IR 终态");
        assert_eq!(tower["towerHeight"], 6.46);
        // 2026-11-04 新增：切片器自己那份擦料塔（报告页按它拆第二小节、画绿框）
        let st = tower.get("slicerTower").expect("擦料塔组缺键：slicerTower");
        for key in ["enabled", "layers", "height", "filamentGrams", "bbox"] {
            assert!(st.get(key).is_some(), "切片器擦料塔缺键：{key}");
        }

        let slicer = serde_json::to_value(facts.slicer()).unwrap();
        for key in [
            "slicerVersion",
            "machinePresetName",
            "processPresetName",
            "filamentType",
            "nozzleDiameter",
            "slicerIroningEnabled",
            "ironingMode",
            "ironingThreshold",
            "treeSupport",
            "useDiskWipe",
        ] {
            assert!(slicer.get(key).is_some(), "切片工艺组缺键：{key}");
        }
        assert_eq!(slicer["machinePresetName"], "Bambu Lab A1 mini 0.4 nozzle");
        assert_eq!(slicer["useDiskWipe"], true);
    }

    /// 每步细节：有素材的步写多行事实；没有素材的（calib-check / printtime）不写键。
    #[test]
    fn step_details_carry_the_facts_the_report_shows() {
        let s = sample();
        let facts = s.facts();

        /* 明细现在是「键 + 原始事实」，不是句子（2026-10-26）——
        断言也从比中文改成**比键与事实**：换了字典也不会红，漏了行才会红。 */
        let keys = |step: Step| {
            facts
                .step_detail_lines(step)
                .unwrap()
                .iter()
                .map(|l| l.key)
                .collect::<Vec<_>>()
        };

        let input = facts.step_detail_lines(Step::Input).unwrap();
        assert_eq!(
            input[0].args.get("lines").map(String::as_str),
            Some("909465"),
            "行数要原样给出来"
        );
        assert_eq!(
            input[2].args.get("sha").map(String::as_str),
            Some("dea41762")
        );

        let collision = keys(Step::Collision);
        assert!(collision.contains(&"report.line.collisionOk"));
        assert!(collision.contains(&"report.line.towerPos"));
        /* 没挪过塔（`relocation: None`）⇒ **不许**多那一行（旧记录行为一字不差） */
        assert!(!collision.contains(&"report.line.towerMoved"));

        let pass2 = keys(Step::Pass2);
        assert!(pass2.contains(&"report.line.towerLayers"));
        let rib = facts
            .step_detail_lines(Step::Pass2)
            .unwrap()
            .into_iter()
            .find(|l| l.key == "report.line.rib")
            .unwrap();
        assert_eq!(rib.args.get("on").map(String::as_str), Some("false"));

        let write = facts.step_detail_lines(Step::Write).unwrap();
        assert_eq!(
            write[0].args.get("how").map(String::as_str),
            Some("inPlace")
        );

        // 没有素材的步：键直接不写（页面口径：没给就不摆）。
        // `CalibCheck` 在**非校准件**那一趟没有回执 ⇒ 整格不写（校准件那趟见
        // `calib_check_step_reports_the_profile_it_used`）。
        assert!(facts.step_detail_lines(Step::CalibCheck).is_none());
        assert!(facts.step_detail_lines(Step::PrintTime).is_none());
    }

    /// 第 7 步认档**成功那趟也要留事实**（2026-10-18 补的证据链）：
    /// 原来这一步恒为 `None`，于是"为什么这次用了加长版的基准"没法解释。
    #[test]
    fn calib_check_step_reports_the_profile_it_used() {
        use postprocess::postproc::calibration::CalibrationReceipt;
        use postprocess::postproc::disk::BBox;

        let s = sample();
        let mut facts = s.facts();
        let receipt = CalibrationReceipt {
            measured: Some(BBox {
                x_min: 67.921,
                x_max: 187.4321,
                y_min: 121.408,
                y_max: 137.471,
            }),
            profile_id: Some("zoffset-ext".to_string()),
            tolerance: Some(0.5),
            footprint: Some((119.58, 16.063)),
        };
        facts.calibration_receipt = std::slice::from_ref(&receipt);

        let lines = facts.step_detail_lines(Step::CalibCheck).unwrap();
        let box_line = lines
            .iter()
            .find(|l| l.key == "report.line.calibBox")
            .expect("实测包围盒那一行要在");
        assert_eq!(box_line.args.get("w").map(String::as_str), Some("119.5111"));
        assert_eq!(box_line.args.get("h").map(String::as_str), Some("16.0630"));
        let hit = lines
            .iter()
            .find(|l| l.key == "report.line.calibHitSpec")
            .expect("命中档位那一行要在");
        assert_eq!(hit.args.get("id").map(String::as_str), Some("zoffset-ext"));
        assert_eq!(hit.args.get("tol").map(String::as_str), Some("0.5"));
    }

    /// ★★ **最近一次处理用的是哪个切片器**（2026-10-20）：按时间倒序挑，且只认
    /// `accept` 认下的号 —— 切片器重启后旧号就废了，那时该落到**上一条还活着**的记录。
    #[test]
    fn latest_slicer_pid_picks_the_newest_live_one() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("2026-10-19")).unwrap();
        std::fs::create_dir_all(d.path().join("2026-10-20")).unwrap();
        let write = |day: &str, name: &str, pid: Option<i32>| {
            let pid = pid.map(|p| p.to_string()).unwrap_or("null".to_owned());
            std::fs::write(
                d.path().join(day).join(name),
                format!(r#"{{"schemaVersion":2,"startedAt":"","slicerPid":{pid}}}"#),
            )
            .unwrap();
        };
        write("2026-10-19", "a_20261019_100000_meta.json", Some(111));
        write("2026-10-20", "b_20261020_090000_meta.json", Some(222));
        /* 最新的一条（同一天里名字最大） */
        write("2026-10-20", "c_20261020_093000_meta.json", Some(333));

        /* 全都认 ⇒ 拿最新的 333 */
        assert_eq!(latest_slicer_pid(d.path(), |_| true), Some(333));
        /* 最新那条号已经"不是切片器了" ⇒ 落到上一条还活着的 222 */
        assert_eq!(latest_slicer_pid(d.path(), |p| p != 333), Some(222));
        /* 一条都不认 ⇒ None（不是随便挑一个） */
        assert_eq!(latest_slicer_pid(d.path(), |_| false), None);
    }

    /// **旧记录没有 `slicerPid` 这个键**（只加不改那一档）⇒ 读到 `null`，
    /// 跳过它继续往前找，而不是报错、也不是编一个号。
    #[test]
    fn records_without_the_key_are_skipped_not_faked() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("2026-10-20")).unwrap();
        std::fs::write(
            d.path()
                .join("2026-10-20")
                .join("new_20261020_093000_meta.json"),
            r#"{"schemaVersion":2,"startedAt":""}"#,
        )
        .unwrap();
        std::fs::write(
            d.path()
                .join("2026-10-20")
                .join("old_20261020_090000_meta.json"),
            r#"{"schemaVersion":2,"startedAt":"","slicerPid":777}"#,
        )
        .unwrap();
        assert_eq!(latest_slicer_pid(d.path(), |_| true), Some(777));
    }

    /// 校准模式没跑过碰撞检测（`need_collision_check`）—— 细节**不许**写"无碰撞"，
    /// 那是编的结论；类型与位置两行照写。
    #[test]
    fn calibration_mode_collision_detail_does_not_claim_a_check() {
        let s = sample();
        let mut facts = s.facts();
        facts.calibration_mode = "ZOffset";
        let lines = facts.step_detail_lines(Step::Collision).unwrap();
        assert!(
            lines.iter().all(|l| l.key != "report.line.collisionOk"),
            "校准模式没跑过碰撞检测，不许写那句结论"
        );
        let t = lines
            .iter()
            .find(|l| l.key == "report.line.towerType")
            .expect("类型那一行照写");
        assert_eq!(t.args.get("type").map(String::as_str), Some("disk"));
    }

    /// **参数快照**（2026-10-21）：预设 TOML 那一份 + IR 终态那一份，缺一不摆。
    #[test]
    fn snapshot_carries_toml_and_ir() {
        let s = sample();
        let mut params = std::collections::BTreeMap::new();
        params.insert("wiping.wiper_x".to_owned(), "101".to_owned());
        let mut facts = s.facts();
        facts.preset_params = Some(&params);

        let snap = facts.snapshot().expect("有 TOML 就应有快照");
        assert_eq!(
            snap.params.get("wiping.wiper_x").map(String::as_str),
            Some("101")
        );
        assert!(
            snap.ir.get("Wiping").is_some(),
            "IR 终态要原样带上（键是 PascalCase）：{:?}",
            snap.ir
        );

        /* 没有 TOML ⇒ 不摆：只有 IR 谈不上"对照" */
        assert!(s.facts().snapshot().is_none());
    }

    /// `_meta.json` 的键**咬住**报告页读口与前端消费面（camelCase）。
    /// 改键名等于撕契约 —— 这条判据就是拦这个的。
    #[test]
    fn meta_json_keeps_the_keys_the_report_page_reads() {
        let s = sample();
        let facts = s.facts();
        let meta = Meta {
            schema_version: Meta::SCHEMA_VERSION,
            started_at: "2026-10-09 22:08:51".into(),
            finished_at: "2026-10-09 22:08:53".into(),
            elapsed_ms: 2530,
            preset_name: "A1-fastv3.3.toml".into(),
            machine_type: "A1".into(),
            preset_path: "/p/A1-fastv3.3.toml".into(),
            gcode_path: "/tmp/.63288.1.gcode".into(),
            gcode_display_name: None,
            model_name: Some("帕姆".into()),
            slicer_pid: Some(4242),
            build: Some("client · abc1234 · 编译于 2026-11-08 11:10:23 +08:00".into()),
            kernel: Some(KernelStamp {
                version: "0.0.19-preview.2".into(),
                commit: "abc1234".into(),
                built_at: "2026-11-08 11:10:23 +08:00".into(),
            }),
            invocation: Invocation {
                exe: "SupportEase.exe".into(),
                args: vec!["--Gcode".into()],
            },
            warnings: vec!["这一盘没有支撑".into()],
            warning_refs: Some(vec![postprocess::diag::messages::MessageRef::new(
                "postproc.scarf_joint_seam",
                &[],
            )]),
            error: None,
            error_key: None,
            error_args: None,
            cancelled: false,
            pipeline: vec![PipelineStep {
                id: "input",
                message: "正在读取文件...".into(),
                elapsed_ms: 96,
                status: PipelineStatus::Complete,
                phases: Vec::new(),
                detail: Some("读取 909465 行".into()),
                detail_lines: Some(vec![StepLine {
                    key: "report.line.readLines",
                    args: [("lines".to_owned(), "909465".to_owned())]
                        .into_iter()
                        .collect(),
                }]),
            }],
            /* 成功记录没有碰撞事实 */
            collision: None,
            /* 模型俯视几何（2026-10-27）：成功那趟也有 —— 报告页擦料塔那一栏就画它 */
            model_map: Some(postprocess::postproc::disk::collision::ModelMapFacts {
                printable: postprocess::postproc::disk::collision::Box4 {
                    x_min: 0.0,
                    x_max: 180.0,
                    y_min: 0.0,
                    y_max: 180.0,
                },
                model_boxes: Vec::new(),
                model_polygons: Vec::new(),
                model_outlines: Vec::new(),
                model_raster: None,
                forbidden_zones: Vec::new(),
            }),
            relocation: None,
            no_sparse_tower: None,
            /* 成功记录没有越界几何 */
            boundary: None,
            kernel_snapshot: None,
            diagnostics: None,
            progress_timing: None,
            detail: Detail {
                actions: None,
                debug: None,
                input_file: FileFact {
                    path: "/tmp/.63288.1.gcode".into(),
                    size_bytes: 23_758_782,
                    lines: Some(909_465),
                    sha256: "abc".into(),
                },
                output_file: None,
                stats: Some(serde_json::json!({ "glueLayerCount": 124 })),
                print_time: None,
                print_time_status: None,
                estimated_print_seconds: Some(2530.5),
                glue: Some(facts.glue(&s.stats)),
                ironing: Some(facts.ironing(&s.stats)),
                tower: Some(facts.tower()),
                slicer: Some(facts.slicer()),
                calibration: None,
                snapshot: None,
            },
        };
        let v = serde_json::to_value(&meta).unwrap();
        for key in [
            "schemaVersion",
            "startedAt",
            "finishedAt",
            "elapsedMs",
            "presetName",
            "machineType",
            "presetPath",
            "gcodePath",
            "modelName",
            "build",
            "kernel",
            "invocation",
            "warnings",
            "warningRefs",
            "error",
            "cancelled",
            "pipeline",
            "detail",
        ] {
            assert!(v.get(key).is_some(), "缺键：{key}");
        }
        assert_eq!(
            v["build"], "client · abc1234 · 编译于 2026-11-08 11:10:23 +08:00",
            "构建指纹原样进记录（\"明明修了还在\"时看这一格）"
        );
        assert_eq!(
            v["kernel"]["version"], "0.0.19-preview.2",
            "内核版本进记录（报告页标题下那一行读它）"
        );
        assert_eq!(v["kernel"]["commit"], "abc1234");
        assert_eq!(v["kernel"]["builtAt"], "2026-11-08 11:10:23 +08:00");
        assert_eq!(v["pipeline"][0]["id"], "input");
        assert_eq!(v["pipeline"][0]["elapsedMs"], 96);
        assert_eq!(v["pipeline"][0]["status"], "complete");
        assert_eq!(v["pipeline"][0]["detail"], "读取 909465 行");
        assert!(v["error"].is_null(), "成功记录落 null，不是缺键");
        assert_eq!(v["modelName"], "帕姆", "3MF 模型名要进顶层（报告页读它）");
        assert_eq!(v["detail"]["inputFile"]["lines"], 909_465);
        assert_eq!(v["detail"]["inputFile"]["sizeBytes"], 23_758_782);
        assert_eq!(v["detail"]["estimatedPrintSeconds"], 2530.5);
        assert!(
            v["detail"]["glue"]["glueTotalLength"].is_number(),
            "三组分包落进 detail"
        );
        assert!(v["detail"]["tower"]["towerLayers"].is_number());
        assert!(v["detail"]["slicer"]["nozzleDiameter"].is_number());
    }

    #[test]
    fn pipeline_phases_and_progress_timing_serialize_as_optional_additions() {
        let step = PipelineStep {
            id: "pass1",
            message: "第一遍扫描: 99%".into(),
            elapsed_ms: 3074,
            status: PipelineStatus::Complete,
            phases: vec![
                StepPhaseFact {
                    id: "contact-index",
                    elapsed_ms: 646,
                },
                StepPhaseFact {
                    id: "glue-emit",
                    elapsed_ms: 119,
                },
            ],
            detail: None,
            detail_lines: None,
        };
        let v = serde_json::to_value(&step).unwrap();
        assert_eq!(v["phases"][0]["id"], "contact-index");
        assert_eq!(v["phases"][0]["elapsedMs"], 646);
        /* 没有子阶段的步骤不写空数组（旧记录形态不变） */
        let old = PipelineStep {
            phases: Vec::new(),
            ..step
        };
        let ov = serde_json::to_value(&old).unwrap();
        assert!(ov.get("phases").is_none());

        let timing = ProgressTimingRecord {
            events: 3,
            longest_gap_ms: 120_000,
            longest_gap_step: Some("pass1".into()),
            longest_gap_fraction: Some(0.16),
            stalls: vec![ProgressStallFact {
                step: "pass1".into(),
                waited_ms: 120_000,
                fraction: Some(0.16),
            }],
        };
        let tv = serde_json::to_value(&timing).unwrap();
        assert_eq!(tv["longestGapMs"], 120_000);
        assert_eq!(tv["longestGapStep"], "pass1");
        assert_eq!(tv["stalls"][0]["waitedMs"], 120_000);
    }

    /// **内核三格是这一刻跑着的那一个**：版本取 `Cargo.toml` 唯一真值，
    /// 编译时刻取主程序 exe 的 mtime（不是 build.rs 那一刻），提交取构建期刻的。
    ///
    /// 这条拦的是"把版本手抄一份"与"读不到时间就编一个"两种退化。
    #[test]
    fn the_kernel_stamp_is_this_build_not_a_guess() {
        let k = KernelStamp::current();
        assert_eq!(
            k.version,
            crate::runtime::structure::APP_VERSION,
            "内核版本必须与 CARGO_PKG_VERSION 同源"
        );
        assert_eq!(k.commit, crate::GIT_COMMIT);
        assert_ne!(
            k.built_at, "unknown",
            "读不到 exe mtime：检查 fingerprint 换算"
        );
        assert!(
            k.built_at.ends_with("+08:00"),
            "编译时刻是带偏移的中国时间，实际 `{}`",
            k.built_at
        );
    }

    /// 熨烫组按**契约键名**落盘 —— 前端 `ReportIroningFacts` 读的就是这几个名字。
    #[test]
    fn ironing_facts_serialize_with_the_contract_keys() {
        let v = serde_json::to_value(IroningFacts {
            blocks: 68,
            removed: 0,
            max_e_sum: Some(0.34),
            layers_ironing: 12,
            layers_moisture: 3,
            layers_fallback: 1,
            min_coverage: Some(8.5),
        })
        .unwrap();
        assert_eq!(v["blocks"], 68);
        assert_eq!(v["removed"], 0);
        assert_eq!(v["maxESum"], 0.34);
        assert_eq!(v["layersIroning"], 12);
        assert_eq!(v["layersMoisture"], 3);
        assert_eq!(v["layersFallback"], 1);
        assert_eq!(v["minCoverage"], 8.5);
        /* 「一块熨烫都没有」落 null，不是 0 —— 与「这一块是 0」分开 */
        let empty = serde_json::to_value(IroningFacts {
            blocks: 0,
            removed: 0,
            max_e_sum: None,
            layers_ironing: 0,
            layers_moisture: 0,
            layers_fallback: 0,
            min_coverage: None,
        })
        .unwrap();
        assert!(empty["maxESum"].is_null());
        assert!(empty["minCoverage"].is_null());
    }

    /// 时刻格式化：三个口径（日期目录 / 文件名 / 人看）互不串味。
    #[test]
    fn stamps_are_stable() {
        let now = datetime!(2026-10-09 22:08:51 +8);
        assert_eq!(day_dir(now), "2026-10-09");
        assert_eq!(file_stamp(now), "20261009_220851");
        assert_eq!(display_stamp(now), "2026-10-09 22:08:51");
    }

    /// 显示名短尾号：4 位大写字母/数字；同一模型两次切片尾号不同；加在扩展名前。
    #[test]
    fn display_gcode_name_gets_a_short_unique_tag() {
        let a = datetime!(2026-12-21 12:58:51 +8);
        let b = a + time::Duration::milliseconds(137);
        let ta = run_tag_at(a);
        let tb = run_tag_at(b);
        assert_eq!(ta.len(), 4);
        assert!(ta
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        assert_ne!(ta, tb, "相邻两次切片的尾号必须不同");

        assert_eq!(
            display_gcode_name(Path::new("/tmp/.51968.14.gcode"), "7K2Q"),
            ".51968.14-7K2Q.gcode"
        );
        assert_eq!(
            display_gcode_name(Path::new("plain.gcode"), "A0BC"),
            "plain-A0BC.gcode"
        );
        assert_eq!(display_gcode_name(Path::new("noext"), "A0BC"), "noext-A0BC");
        assert_eq!(display_gcode_name(Path::new(""), "A0BC"), "");
    }

    /// 记录写盘后能被读回来（原子写的闭环）。
    #[test]
    fn write_meta_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let now = datetime!(2026-10-09 22:08:51 +8);
        let paths = begin(d.path(), Path::new("/tmp/x.gcode"), "G1\n", now).unwrap();
        let meta = Meta {
            schema_version: Meta::SCHEMA_VERSION,
            started_at: display_stamp(now),
            finished_at: display_stamp(now),
            elapsed_ms: 1,
            preset_name: String::new(),
            machine_type: String::new(),
            preset_path: String::new(),
            gcode_path: "/tmp/x.gcode".into(),
            gcode_display_name: None,
            // 三级兜底都没拿到 ⇒ 落 null（**不是缺键**：报告页读口按同一把尺子取它）
            model_name: None,
            slicer_pid: Some(99),
            // 旧记录没有这一格 ⇒ 落 null（报告页读口按同一把尺子取它）
            build: None,
            // 同上：旧记录没有内核三格，读口退回从 `build` 拆
            kernel: None,
            invocation: invocation(),
            warnings: Vec::new(),
            /* 旧记录那一档：没有指代这一格 ⇒ 落 `null`（读口退回按原文反查键） */
            warning_refs: None,
            error: Some("E_GCODE_BOUNDARY_001: 越界".into()),
            error_key: None,
            error_args: None,
            cancelled: false,
            pipeline: Vec::new(),
            /* 越界失败不是碰撞 —— 那一格必须是 null（判据里钉住键名即可） */
            collision: None,
            /* 越界失败这一份不画图（这一格同样是 `null`：不编几何） */
            model_map: None,
            /* 这一段钉的是"旧记录"那一档：越界几何那一格是后来才有的 ⇒ `null` */
            boundary: None,
            relocation: None,
            no_sparse_tower: None,
            kernel_snapshot: None,
            diagnostics: None,
            progress_timing: None,
            detail: Detail {
                actions: None,
                debug: None,
                input_file: FileFact {
                    path: "/tmp/x.gcode".into(),
                    size_bytes: 3,
                    lines: Some(1),
                    sha256: "z".into(),
                },
                output_file: None,
                stats: None,
                print_time: None,
                print_time_status: None,
                estimated_print_seconds: None,
                glue: None,
                ironing: None,
                tower: None,
                slicer: None,
                calibration: None,
                snapshot: None,
            },
        };
        write_meta(&paths, &meta).expect("写记录");
        let back: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.meta).unwrap()).unwrap();
        assert_eq!(back["elapsedMs"], 1);
        assert_eq!(back["error"], "E_GCODE_BOUNDARY_001: 越界");
        assert!(
            back["modelName"].is_null(),
            "没拿到模型名 ⇒ 落 null（不是缺键），报告页那一格退回只显示 gcode 名"
        );
        assert!(
            back["detail"].get("outputFile").is_none(),
            "失败记录没有输出件"
        );
        // 失败记录连三组分包一起缺键（没有 IR 终态 ⇒ 整组不摆，不是摆一排空）
        assert!(back["detail"].get("glue").is_none());
        assert!(back["detail"].get("tower").is_none());
        assert!(back["detail"].get("slicer").is_none());
    }
}
