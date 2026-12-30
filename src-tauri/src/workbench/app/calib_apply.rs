//! 「校准路径」正式应用与历史：草稿 → 正式内置配置 → OTA 资产副本。
//!
//! # 三层边界（2026-12-25 定）
//!
//! | 层 | 文件 | 谁写 | 约束 |
//! |---|---|---|---|
//! | ① 草稿 | `presets/calib-strokes.toml` | 工作台「校准路径」页（[`super::calib_strokes`]） | 随便改、可保存/放弃；后处理不读它 |
//! | ② 正式配置 | `presets/calibration_models.toml` | **只有本模块的「应用为正式配置」事务** | 候选必须过内核档表解析校验；确认前零写入 |
//! | ③ OTA 资产 | `presets/assets/calibration/calibration_models.toml` | 随正式配置**同字节同步** | 不允许独立编辑；两份必须逐字节一致 |
//!
//! 应用台账 `presets/calibration_models.history.toml` 是 append-only 的**轻量元数据**
//! （时间 / 来源草稿哈希 / 正式前后哈希 / OTA 哈希 / 变更摘要），不囤积每一版的完整坐标；
//! 旧版本的完整内容由 **git** 保存，历史回看按记录的正式 SHA 去 git 里找对应提交/工作区内容。
//!
//! # 为什么预演与确认分开
//!
//! 沿用工作台「先生成预览 → 看差异 → 确认才写」的同一套口径（见 `GenerateDiffModal`）：
//! - `wb_calib_apply_preview` **只读、零写入**；
//! - `wb_calib_apply_confirm` 重新读盘、重新校验候选，核对预演时的草稿 SHA 与正式 SHA
//!   （乐观锁：这中间任何一边变了就拒绝并要求重新预演），通过后才把正式配置、OTA 副本、
//!   台账三份一起写进 real / shadow / base 三处根，任一文件写失败整批回滚。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use toml_edit::{value as toml_value, DocumentMut};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;
use crate::ipc::traced;

use postprocess::postproc::calib_models::{RectGlue, RingGrid, RingOrder, RingStart};

use super::calib_strokes::{
    CalibBoardDoc, CalibStroke, CalibStrokesDoc, RectGlueDoc, RingGridDoc, ZGlueDoc, ZGlueRowDoc,
};
use super::{with_ctx, with_ctx_mut, Ctx};

pub const FORMAL_FILE: &str = "calibration_models.toml";
pub const OTA_FILE: &str = "assets/calibration/calibration_models.toml";
pub const HISTORY_FILE: &str = "calibration_models.history.toml";
const DRAFT_FILE: &str = super::calib_strokes::CALIB_STROKES_FILE;

/// 线条盘（EASE）对应的后处理档位。
pub const PROFILE_ID: &str = "xy-ease";
/// 圆环盘（wPlane.005）对应的后处理档位。
/// 涂胶形态由 `ringGrid` 决定：`radius` 外圈半径 + `fillGap` 内部填充间距
/// （`fillGap > 0` 先画外圈再向内螺线填到圆心成实心胶点；`0` 只画外圈），后处理与工作台共用同一轨迹算法。
pub const RING_PROFILE_ID: &str = "xy-ring";
/// 第 7 盘（独立 X 校准，矩形涂胶）对应的后处理档位。
pub const RECT_PROFILE_ID: &str = "xoffset-rect";
/// 多合一资产第 4 盘（新 3MF 盘名已改为 `校准模型-Precise EASE.stl`）。
pub const EASE_BOARD_KEY: &str = "calibration-combined::校准模型-Precise EASE.stl";
/// 多合一资产第 5 盘（新 9×9 圆环 XY 校准板）。
pub const RING_BOARD_KEY: &str = "calibration-combined::校准模型-wPlane.005.stl";
/// 多合一资产第 7 盘（与第 5 盘同名 `校准模型-wPlane.005.stl`，按盘号 `#p7` 区分）。
pub const RECT_BOARD_KEY: &str = "calibration-combined::校准模型-wPlane.005.stl#p7";
/// Z 涂胶盘的稳定键按「资产 + 盘序 `#pN`」命名，与 3MF 盘名字符串解耦：
/// 作者重存 3MF 改盘名（v6_plate → 校准模型-粗略校准）后键不变，草稿 / 档位 / 应用不断链。
/// 与前端 `CalibPathPage.tsx` 的 `boardDocKey` 对 zglue 的口径逐字一致。
/// 4 盘多合一第 1 盘（旧式 Z 涂胶，datumX/datumY + squareSpacing/squareCount）。
/// 2026-12-30 实测切片挤出盒 119.511×15.272，命中 `zoffset-ext`（119.58×15.272）而非 `zoffset`（119.58×13.063）。
pub const Z_LEGACY_BOARD_KEY: &str = "calibration-combined::#p1";
pub const Z_LEGACY_PROFILE_ID: &str = "zoffset-ext";
/// 4 盘多合一第 3 盘（新式 [models.glue] Z 涂胶）。
pub const Z_EASE2_BOARD_KEY: &str = "calibration-combined::#p3";
pub const Z_EASE2_PROFILE_ID: &str = "zoffset-ease2";
/// 4 盘多合一第 4 盘（粗略校准板）。
pub const Z_COARSE_BOARD_KEY: &str = "calibration-combined::#p4";
pub const Z_COARSE_PROFILE_ID: &str = "v6-rough";

/// 盘参与后处理的四种配置形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardKind {
    /// 逐条线清单 + 多趟偏移（`xy-ease`）。
    Strokes,
    /// 圆环阵列（`xy-ring`）。
    RingGrid,
    /// 矩形涂胶（`xoffset-rect`，独立 X 校准）。
    RectGlue,
    /// Z 偏移涂胶格子（`zoffset` / `zoffset-ease2` / `v6-rough`）。
    ZGlue,
}

impl BoardKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BoardKind::Strokes => "strokes",
            BoardKind::RingGrid => "ringGrid",
            BoardKind::RectGlue => "rectGlue",
            BoardKind::ZGlue => "zGlue",
        }
    }
}

/// 盘 → 后处理档位的映射（唯一一份）。
#[derive(Debug, Clone, Copy)]
pub struct BoardMapping {
    pub board_key: &'static str,
    pub profile_id: &'static str,
    pub kind: BoardKind,
}

pub const BOARD_MAPPINGS: [BoardMapping; 6] = [
    BoardMapping {
        board_key: EASE_BOARD_KEY,
        profile_id: PROFILE_ID,
        kind: BoardKind::Strokes,
    },
    BoardMapping {
        board_key: RING_BOARD_KEY,
        profile_id: RING_PROFILE_ID,
        kind: BoardKind::RingGrid,
    },
    BoardMapping {
        board_key: RECT_BOARD_KEY,
        profile_id: RECT_PROFILE_ID,
        kind: BoardKind::RectGlue,
    },
    BoardMapping {
        board_key: Z_LEGACY_BOARD_KEY,
        profile_id: Z_LEGACY_PROFILE_ID,
        kind: BoardKind::ZGlue,
    },
    BoardMapping {
        board_key: Z_EASE2_BOARD_KEY,
        profile_id: Z_EASE2_PROFILE_ID,
        kind: BoardKind::ZGlue,
    },
    BoardMapping {
        board_key: Z_COARSE_BOARD_KEY,
        profile_id: Z_COARSE_PROFILE_ID,
        kind: BoardKind::ZGlue,
    },
];

pub fn mapping_for(board_key: &str) -> Option<BoardMapping> {
    BOARD_MAPPINGS
        .iter()
        .copied()
        .find(|m| m.board_key == board_key)
}

const FORMAL_DISPLAY: &str = "presets/calibration_models.toml";
const OTA_DISPLAY: &str = "presets/assets/calibration/calibration_models.toml";
const HISTORY_DISPLAY: &str = "presets/calibration_models.history.toml";
const DRAFT_DISPLAY: &str = "presets/calib-strokes.toml";
const LEDGER_HEADER: &str =
    "# 校准档表正式应用台账（append-only；只记元数据与变更摘要，完整版本见 git）\n\n";

pub const E_CALIB_APPLY_MAP_001: &str = "E_CALIB_APPLY_MAP_001";
pub const E_CALIB_APPLY_FORMAL_001: &str = "E_CALIB_APPLY_FORMAL_001";
pub const E_CALIB_APPLY_DRAFT_001: &str = "E_CALIB_APPLY_DRAFT_001";
pub const E_CALIB_APPLY_INVALID_001: &str = "E_CALIB_APPLY_INVALID_001";
pub const E_CALIB_APPLY_STALE_001: &str = "E_CALIB_APPLY_STALE_001";
pub const E_CALIB_APPLY_NO_CHANGE_001: &str = "E_CALIB_APPLY_NO_CHANGE_001";
pub const E_CALIB_HISTORY_001: &str = "E_CALIB_HISTORY_001";

/* ---------------- DTO ---------------- */

/// 正式档表里被后处理消费的走法字段（与草稿 `opt` 的映射子集）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WalkFields {
    pub round_trip: bool,
    pub right_angle: bool,
    pub no_dwell: bool,
    pub lift_z: f64,
    pub stroke_offsets: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StrokeChange {
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<CalibStroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<CalibStroke>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WalkChange {
    pub key: String,
    pub before: String,
    pub after: String,
}

/// 圆环阵列参数差异（key 用 TOML/camelCase 字段名）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RingGridChange {
    pub key: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplySource {
    pub draft_path: String,
    pub draft_sha256: String,
    pub asset_id: String,
    pub plate: String,
    pub profile_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplyTarget {
    pub formal_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_sha256: Option<String>,
    pub sha256: String,
    pub ota_path: String,
    pub ota_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRecord {
    pub applied_at: String,
    pub source: ApplySource,
    pub target: ApplyTarget,
    pub stroke_count: usize,
    pub changed_stroke_count: usize,
    #[serde(default)]
    pub changes: Vec<StrokeChange>,
    #[serde(default)]
    pub walk_changes: Vec<WalkChange>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub ring_changes: Vec<RingGridChange>,
    #[serde(default)]
    pub rect_changes: Vec<RingGridChange>,
    #[serde(default)]
    pub z_changes: Vec<RingGridChange>,
}

fn ledger_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedgerDoc {
    #[serde(default = "ledger_version")]
    schema_version: u32,
    #[serde(default)]
    applies: Vec<ApplyRecord>,
}

impl Default for LedgerDoc {
    fn default() -> Self {
        Self {
            schema_version: ledger_version(),
            applies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibRuntimeInfo {
    /// `bundled` = 随包内置快照；`ota` = 已下载的云端档表
    pub source: String,
    pub sha256: String,
    /// 当前后处理会读取的档表是否等于当前正式配置
    pub matches_formal: bool,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibDeliveredInfo {
    pub catalog_path: String,
    pub expected_sha256: Option<String>,
    pub matches_formal: bool,
}

/// 单个映射盘的草稿/正式状态（EASE 线条盘与圆环盘各一条）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibBoardState {
    pub board_key: String,
    pub profile_id: String,
    pub kind: String,
    pub draft_exists: bool,
    pub draft_stroke_count: usize,
    pub draft_ring_exists: bool,
    pub draft_differs_from_formal: bool,
    pub draft_changed_stroke_count: usize,
    pub draft_walk_differs: bool,
    pub draft_changed_ring_count: usize,
    pub draft_rect_exists: bool,
    pub draft_changed_rect_count: usize,
    pub draft_z_exists: bool,
    pub draft_changed_z_count: usize,
    pub can_apply: bool,
    pub formal_valid: bool,
    pub formal_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibState {
    pub formal_path: String,
    pub formal_exists: bool,
    pub formal_sha256: Option<String>,
    pub formal_valid: bool,
    pub formal_error: Option<String>,
    pub formal_stroke_count: usize,
    pub formal_matches_ota: bool,
    pub ota_path: String,
    pub ota_exists: bool,
    pub ota_sha256: Option<String>,
    pub draft_path: String,
    pub draft_exists: bool,
    pub draft_sha256: Option<String>,
    pub draft_error: Option<String>,
    pub draft_ease1_exists: bool,
    pub draft_stroke_count: usize,
    /// 草稿里的 ease1 线条/走法是否与当前正式配置不同（允许不同 = 有未应用改动）
    pub draft_differs_from_formal: bool,
    pub draft_changed_stroke_count: usize,
    pub draft_walk_differs: bool,
    pub mapped_board_key: String,
    pub profile_id: String,
    /// 全部可应用盘（XY 线条 / 圆环 / 矩形 / Z 涂胶各盘）的状态
    pub boards: Vec<CalibBoardState>,
    /// 正式档表里各 Z 涂胶盘的当前格子参数（按 board_key 索引）
    pub z_glue_by_board: HashMap<String, ZGlueDoc>,
    pub runtime: CalibRuntimeInfo,
    pub delivered: CalibDeliveredInfo,
    pub history_count: usize,
    pub can_apply: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibApplyPreview {
    pub board_key: String,
    pub profile_id: String,
    pub kind: String,
    pub draft_path: String,
    pub draft_sha256: String,
    pub formal_path: String,
    pub formal_sha256: String,
    pub ota_path: String,
    pub ota_sha256: Option<String>,
    pub candidate_formal_sha256: Option<String>,
    pub candidate_ota_sha256: Option<String>,
    pub stroke_count_before: usize,
    pub stroke_count_after: usize,
    pub current_strokes: Vec<CalibStroke>,
    pub next_strokes: Vec<CalibStroke>,
    pub current_ring_grid: Option<RingGridDoc>,
    pub next_ring_grid: Option<RingGridDoc>,
    pub current_rect_glue: Option<RectGlueDoc>,
    pub next_rect_glue: Option<RectGlueDoc>,
    #[serde(default)]
    pub current_z_glue: Option<ZGlueDoc>,
    #[serde(default)]
    pub next_z_glue: Option<ZGlueDoc>,
    pub current_walk: WalkFields,
    pub next_walk: WalkFields,
    pub changes: Vec<StrokeChange>,
    pub walk_changes: Vec<WalkChange>,
    pub ring_changes: Vec<RingGridChange>,
    pub rect_changes: Vec<RingGridChange>,
    #[serde(default)]
    pub z_changes: Vec<RingGridChange>,
    pub changed_stroke_count: usize,
    pub valid: bool,
    pub validation_error: Option<String>,
    pub unchanged: bool,
    pub formal_matches_ota: bool,
    pub runtime: CalibRuntimeInfo,
    pub runtime_matches_candidate: bool,
    pub delivered: CalibDeliveredInfo,
    pub delivered_matches_candidate: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibApplyResult {
    pub record_index: usize,
    pub applied_at: String,
    pub draft_sha256: String,
    pub previous_formal_sha256: Option<String>,
    pub formal_sha256: String,
    pub ota_sha256: String,
    pub kind: String,
    pub changes: Vec<StrokeChange>,
    pub walk_changes: Vec<WalkChange>,
    pub ring_changes: Vec<RingGridChange>,
    #[serde(default)]
    pub rect_changes: Vec<RingGridChange>,
    #[serde(default)]
    pub z_changes: Vec<RingGridChange>,
    pub warnings: Vec<String>,
    pub state: CalibState,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibHistoryEntry {
    /// 在台账 `applies` 里的原始下标（载入版本 / 取内容用）
    pub index: usize,
    pub is_current: bool,
    pub in_git: bool,
    pub git_commit: Option<String>,
    pub record: ApplyRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibHistoryView {
    pub formal_path: String,
    pub current_formal_sha256: Option<String>,
    pub entries: Vec<CalibHistoryEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibHistoryVersion {
    pub index: usize,
    pub formal_sha256: String,
    /// 在 git 或当前工作区里找到了这一版的正式档表内容
    pub found: bool,
    /// git 提交历史里存在这份字节
    pub in_git: bool,
    /// 内容来自当前工作区的正式档表
    pub from_working_tree: bool,
    pub git_commit: Option<String>,
    pub profile_id: String,
    pub kind: String,
    pub strokes: Vec<CalibStroke>,
    pub ring_grid: Option<RingGridDoc>,
    #[serde(default)]
    pub rect_glue: Option<RectGlueDoc>,
    #[serde(default)]
    pub z_glue: Option<ZGlueDoc>,
    pub walk: Option<WalkFields>,
    pub note: Option<String>,
}

/* ---------------- 基础工具 ---------------- */

/// 一次应用事务涉及的三处根（真仓库 / 影子树 / 基准快照）。
struct ApplyEnv<'a> {
    real: &'a Path,
    shadow: &'a Path,
    base: Option<&'a Path>,
}

fn with_env<T>(
    ctx: &Ctx,
    f: impl FnOnce(&ApplyEnv<'_>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let base = crate::workbench::domain::txn::base_root(&ctx.store.root);
    let env = ApplyEnv {
        real: &ctx.real_root,
        shadow: &ctx.shadow_root,
        base: Some(&base),
    };
    f(&env)
}

fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn short_sha(s: &str) -> String {
    s.chars().take(7).collect()
}

fn read_opt(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::io(format!("读不到 {}：{e}", path.display()))),
    }
}

#[derive(Debug, Clone)]
struct RawFile {
    exists: bool,
    bytes: Option<Vec<u8>>,
    sha256: Option<String>,
    text: Option<String>,
}

fn read_raw(path: &Path) -> Result<RawFile, AppError> {
    let bytes = read_opt(path)?;
    let sha256 = bytes.as_deref().map(sha_hex);
    let text = match &bytes {
        Some(b) => Some(String::from_utf8(b.clone()).map_err(|e| {
            AppError::corrupted(format!("{} 不是 UTF-8 文本：{e}", path.display()))
        })?),
        None => None,
    };
    Ok(RawFile {
        exists: bytes.is_some(),
        bytes,
        sha256,
        text,
    })
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("建不了 {}：{e}", parent.display())))?;
    }
    atomic_write(path, bytes)
        .map_err(|e| AppError::io(format!("写不进 {}：{}", path.display(), e.message)))
}

fn mapped_board_key_err(key: &str) -> AppError {
    let supported = BOARD_MAPPINGS
        .iter()
        .map(|m| format!("{} → {}", m.board_key, m.profile_id))
        .collect::<Vec<_>>()
        .join("；");
    AppError::invalid_argument(format!(
        "这块盘（{key}）不参与后处理，不能应用为正式配置：可应用的是 {supported}"
    ))
    .with_message_code(E_CALIB_APPLY_MAP_001)
}

fn split_board_key(key: &str) -> (String, String) {
    match key.split_once("::") {
        Some((a, b)) => (a.to_owned(), b.to_owned()),
        None => (key.to_owned(), String::new()),
    }
}

/* ---------------- 档表解析 / 候选构造 ---------------- */

#[derive(Debug, Clone)]
struct ProfileSnapshot {
    strokes: Vec<CalibStroke>,
    ring_grid: Option<RingGridDoc>,
    rect_glue: Option<RectGlueDoc>,
    z_glue: Option<ZGlueDoc>,
    walk: WalkFields,
    #[allow(dead_code)]
    datum_x: f64,
    #[allow(dead_code)]
    datum_y: f64,
}

fn ring_grid_doc_from_model(rg: &RingGrid) -> RingGridDoc {
    RingGridDoc {
        center_x: rg.center_x,
        center_y: rg.center_y,
        columns: rg.columns,
        rows: rg.rows,
        spacing: rg.spacing,
        radius: rg.radius,
        fill_gap: rg.fill_gap,
        offset_step_x: rg.offset_step_x,
        offset_step_y: rg.offset_step_y,
        segments: rg.segments,
        order: match rg.order {
            RingOrder::Shortest => "shortest",
            RingOrder::Row => "row",
            RingOrder::Col => "col",
        }
        .to_owned(),
        start: match rg.start {
            RingStart::Center => "center",
            RingStart::First => "first",
        }
        .to_owned(),
    }
}

fn rect_glue_doc_from_model(rg: &RectGlue) -> RectGlueDoc {
    RectGlueDoc {
        rect_w: rg.rect_w,
        rect_h: rg.rect_h,
        count: rg.count,
        center_x: rg.center_x,
        center_y: rg.center_y,
        pitch: rg.pitch,
        offset_step: rg.offset_step,
        reserve_right: rg.reserve_right,
        loop_inset: rg.loop_inset,
        fill_inset: rg.fill_inset,
        fill_step: rg.fill_step,
    }
}

fn parse_profile_text(text: &str, profile_id: &str) -> Result<ProfileSnapshot, String> {
    let profiles =
        postprocess::postproc::calib_models::parse(text, "presets/calibration_models.toml")?;
    let profile = profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| format!("档表里没有 id = '{profile_id}' 这一档"))?;
    let pattern = profile
        .pattern
        .as_ref()
        .ok_or_else(|| format!("档 '{profile_id}' 缺 [models.pattern]"))?;
    Ok(ProfileSnapshot {
        strokes: pattern
            .strokes
            .iter()
            .map(|s| CalibStroke {
                x1: s.x1,
                y1: s.y1,
                x2: s.x2,
                y2: s.y2,
            })
            .collect(),
        ring_grid: pattern.ring_grid.as_ref().map(ring_grid_doc_from_model),
        rect_glue: pattern.rect_glue.as_ref().map(rect_glue_doc_from_model),
        z_glue: None,
        walk: WalkFields {
            round_trip: pattern.round_trip,
            right_angle: pattern.plunge_right_angle,
            no_dwell: profile.no_dwell,
            lift_z: pattern.lift_z,
            stroke_offsets: pattern.stroke_offsets.clone(),
        },
        datum_x: pattern.datum_x,
        datum_y: pattern.datum_y,
    })
}

/// Z 涂胶档的格子参数：新式直接读 `[models.glue]`，旧式折算成单排 `datumX/datumY` 布局。
/// 旧式档的 `offsets` 由内核公式派生（只读，不随草稿写回档表），工作台与后处理同源。
fn z_glue_from_profile(p: &postprocess::postproc::calib_models::ModelProfile) -> ZGlueDoc {
    if let Some(g) = &p.glue {
        return ZGlueDoc {
            square_w: g.square_w,
            square_h: g.square_h,
            shift_x: g.shift_x,
            shift_y: g.shift_y,
            rows: g
                .rows
                .iter()
                .map(|r| ZGlueRowDoc {
                    x: r.x,
                    y: r.y,
                    spacing: r.spacing,
                    count: r.count,
                    offsets: r.offsets.clone(),
                })
                .collect(),
            legacy: false,
            mesh_datum_x: p.mesh_datum_x,
            mesh_datum_y: p.mesh_datum_y,
        };
    }
    ZGlueDoc {
        square_w: 9.166,
        square_h: 9.166,
        shift_x: p.datum_x,
        shift_y: p.datum_y,
        rows: vec![ZGlueRowDoc {
            x: 0.0,
            y: 0.0,
            spacing: p.square_spacing,
            count: p.square_count,
            offsets: super::calib_strokes::legacy_z_offsets(p.square_count),
        }],
        legacy: true,
        mesh_datum_x: p.mesh_datum_x,
        mesh_datum_y: p.mesh_datum_y,
    }
}

/// Z 涂胶档没有 `[models.pattern]`，单走这一条解析（其余字段按空走法填）。
fn parse_z_profile_text(text: &str, profile_id: &str) -> Result<ProfileSnapshot, String> {
    let profiles =
        postprocess::postproc::calib_models::parse(text, "presets/calibration_models.toml")?;
    let profile = profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| format!("档表里没有 id = '{profile_id}' 这一档"))?;
    let z = z_glue_from_profile(profile);
    super::calib_strokes::check_z_glue(profile_id, &z).map_err(|e| e.message)?;
    Ok(ProfileSnapshot {
        strokes: Vec::new(),
        ring_grid: None,
        rect_glue: None,
        z_glue: Some(z),
        walk: WalkFields {
            round_trip: true,
            right_angle: true,
            no_dwell: profile.no_dwell,
            lift_z: 3.0,
            stroke_offsets: Vec::new(),
        },
        datum_x: profile.datum_x,
        datum_y: profile.datum_y,
    })
}

fn parse_draft(raw: &RawFile) -> Result<Option<CalibStrokesDoc>, String> {
    let Some(text) = &raw.text else {
        return Ok(None);
    };
    toml_edit::de::from_str::<CalibStrokesDoc>(text)
        .map(Some)
        .map_err(|e| format!("草稿解析失败：{e}"))
}

fn draft_walk(doc: &CalibStrokesDoc) -> WalkFields {
    WalkFields {
        round_trip: doc.opt.round_trip,
        right_angle: doc.opt.right_angle,
        no_dwell: doc.opt.no_dwell,
        lift_z: doc.opt.lift_z,
        stroke_offsets: doc.opt.stroke_offsets.clone(),
    }
}

fn draft_board<'a>(doc: &'a CalibStrokesDoc, board_key: &str) -> Option<&'a CalibBoardDoc> {
    doc.boards.iter().find(|b| b.key == board_key)
}

fn fmt_toml_f64(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_owned();
    }
    if v.is_infinite() {
        return if v.is_sign_positive() {
            "inf".to_owned()
        } else {
            "-inf".to_owned()
        };
    }
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

/// 在正式档表原文上只改目标档的走法字段与图案配置（线条盘改 `strokes` / 圆环盘改 `ringGrid`），
/// 其它档位、注释与排版保持不变。
fn build_candidate_text(
    formal_text: &str,
    mapping: BoardMapping,
    strokes: &[CalibStroke],
    ring_grid: Option<&RingGridDoc>,
    rect_glue: Option<&RectGlueDoc>,
    z_glue: Option<&ZGlueDoc>,
    walk: &WalkFields,
) -> Result<String, AppError> {
    let profile_id = mapping.profile_id;
    let mut doc: DocumentMut = formal_text.parse().map_err(|e| {
        AppError::corrupted(format!("正式档表解析失败：{e}"))
            .with_message_code(E_CALIB_APPLY_FORMAL_001)
    })?;
    let models = doc
        .get_mut("models")
        .and_then(|i| i.as_array_of_tables_mut())
        .ok_or_else(|| {
            AppError::corrupted("正式档表里没有 [[models]] 列表")
                .with_message_code(E_CALIB_APPLY_FORMAL_001)
        })?;
    let table = models
        .iter_mut()
        .find(|t| {
            t.get("id")
                .and_then(|i| i.as_value())
                .and_then(|v| v.as_str())
                == Some(profile_id)
        })
        .ok_or_else(|| {
            AppError::not_found(format!("正式档表里找不到档 '{profile_id}'"))
                .with_message_code(E_CALIB_APPLY_FORMAL_001)
        })?;

    /* Z 涂胶档没有 [models.pattern]，只有顶层 datum / [models.glue]，走独立分支 */
    if mapping.kind == BoardKind::ZGlue {
        let zg = z_glue.ok_or_else(|| {
            AppError::invalid_argument("Z 涂胶盘缺少 zGlue 参数")
                .with_message_code(E_CALIB_APPLY_INVALID_001)
        })?;
        super::calib_strokes::check_z_glue(profile_id, zg)?;
        if zg.legacy {
            let row = zg.rows.first().ok_or_else(|| {
                AppError::invalid_argument("Z 涂胶盘缺少排参数")
                    .with_message_code(E_CALIB_APPLY_INVALID_001)
            })?;
            table["datumX"] = toml_value(zg.shift_x + row.x);
            table["datumY"] = toml_value(zg.shift_y + row.y);
            table["squareSpacing"] = toml_value(row.spacing);
            table["squareCount"] = toml_value(row.count as i64);
        } else {
            let glue = table
                .get_mut("glue")
                .and_then(|i| i.as_table_mut())
                .ok_or_else(|| {
                    AppError::corrupted(format!("档 '{profile_id}' 缺 [models.glue]"))
                        .with_message_code(E_CALIB_APPLY_FORMAL_001)
                })?;
            glue["squareW"] = toml_value(zg.square_w);
            glue["squareH"] = toml_value(zg.square_h);
            glue["shiftX"] = toml_value(zg.shift_x);
            glue["shiftY"] = toml_value(zg.shift_y);
            let body = zg
                .rows
                .iter()
                .map(|r| {
                    let offs = r
                        .offsets
                        .iter()
                        .map(|v| fmt_toml_f64(*v))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!(
                        "    {{ x = {}, y = {}, spacing = {}, count = {}, offsets = [{offs}] }},\n",
                        fmt_toml_f64(r.x),
                        fmt_toml_f64(r.y),
                        fmt_toml_f64(r.spacing),
                        r.count,
                    )
                })
                .collect::<String>();
            let snippet = format!("rows = [\n{body}]\n");
            let mini: DocumentMut = snippet
                .parse()
                .map_err(|e| AppError::invalid_argument(format!("涂胶排写法不合法：{e}")))?;
            let arr = mini
                .get("rows")
                .cloned()
                .ok_or_else(|| AppError::internal("构造涂胶排失败：缺 rows 键"))?;
            glue["rows"] = arr;
        }
        return Ok(doc.to_string());
    }

    table["noDwell"] = toml_value(walk.no_dwell);
    let pattern = table
        .get_mut("pattern")
        .and_then(|i| i.as_table_mut())
        .ok_or_else(|| {
            AppError::corrupted(format!("档 '{profile_id}' 缺 [models.pattern]"))
                .with_message_code(E_CALIB_APPLY_FORMAL_001)
        })?;
    pattern["plungeRightAngle"] = toml_value(walk.right_angle);
    pattern["liftZ"] = toml_value(walk.lift_z);
    match mapping.kind {
        BoardKind::Strokes => {
            super::calib_strokes::check_stroke_offsets(&walk.stroke_offsets)?;
            pattern["roundTrip"] = toml_value(walk.round_trip);
            let offset_body = walk
                .stroke_offsets
                .iter()
                .map(|v| fmt_toml_f64(*v))
                .collect::<Vec<_>>()
                .join(", ");
            let off_snippet = format!("strokeOffsets = [{offset_body}]\n");
            let off_mini: DocumentMut = off_snippet
                .parse()
                .map_err(|e| AppError::invalid_argument(format!("偏移趟次写法不合法：{e}")))?;
            let off_arr = off_mini
                .get("strokeOffsets")
                .cloned()
                .ok_or_else(|| AppError::internal("构造偏移趟次失败：缺 strokeOffsets 键"))?;
            pattern["strokeOffsets"] = off_arr;

            let mut body = String::new();
            for s in strokes {
                body.push_str(&format!(
                    "    {{ x1 = {}, y1 = {}, x2 = {}, y2 = {} }},\n",
                    fmt_toml_f64(s.x1),
                    fmt_toml_f64(s.y1),
                    fmt_toml_f64(s.x2),
                    fmt_toml_f64(s.y2),
                ));
            }
            /* 解析一段独立的数组声明再取值：保留 toml_edit 的原始排版（每条一行） */
            let snippet = format!("strokes = [\n{body}]\n");
            let mini: DocumentMut = snippet
                .parse()
                .map_err(|e| AppError::invalid_argument(format!("线条清单写法不合法：{e}")))?;
            let arr = mini
                .get("strokes")
                .cloned()
                .ok_or_else(|| AppError::internal("构造线条清单失败：缺 strokes 键"))?;
            pattern["strokes"] = arr;
        }
        BoardKind::RingGrid => {
            let rg = ring_grid.ok_or_else(|| {
                AppError::invalid_argument("圆环盘缺少 ringGrid 参数")
                    .with_message_code(E_CALIB_APPLY_INVALID_001)
            })?;
            super::calib_strokes::check_ring_grid(profile_id, rg)?;
            let rg_table = pattern
                .get_mut("ringGrid")
                .and_then(|i| i.as_table_mut())
                .ok_or_else(|| {
                    AppError::corrupted(format!("档 '{profile_id}' 缺 [models.pattern.ringGrid]"))
                        .with_message_code(E_CALIB_APPLY_FORMAL_001)
                })?;
            rg_table["centerX"] = toml_value(rg.center_x);
            rg_table["centerY"] = toml_value(rg.center_y);
            rg_table["columns"] = toml_value(rg.columns as i64);
            rg_table["rows"] = toml_value(rg.rows as i64);
            rg_table["spacing"] = toml_value(rg.spacing);
            rg_table["radius"] = toml_value(rg.radius);
            rg_table["fillGap"] = toml_value(rg.fill_gap);
            rg_table["offsetStepX"] = toml_value(rg.offset_step_x);
            rg_table["offsetStepY"] = toml_value(rg.offset_step_y);
            rg_table["segments"] = toml_value(rg.segments as i64);
            rg_table["order"] = toml_value(rg.order.as_str());
            rg_table["start"] = toml_value(rg.start.as_str());
        }
        BoardKind::RectGlue => {
            let rgl = rect_glue.ok_or_else(|| {
                AppError::invalid_argument("矩形涂胶盘缺少 rectGlue 参数")
                    .with_message_code(E_CALIB_APPLY_INVALID_001)
            })?;
            super::calib_strokes::check_rect_glue(profile_id, rgl)?;
            let rg_table = pattern
                .get_mut("rectGlue")
                .and_then(|i| i.as_table_mut())
                .ok_or_else(|| {
                    AppError::corrupted(format!("档 '{profile_id}' 缺 [models.pattern.rectGlue]"))
                        .with_message_code(E_CALIB_APPLY_FORMAL_001)
                })?;
            rg_table["rectW"] = toml_value(rgl.rect_w);
            rg_table["rectH"] = toml_value(rgl.rect_h);
            rg_table["count"] = toml_value(rgl.count as i64);
            rg_table["centerX"] = toml_value(rgl.center_x);
            rg_table["centerY"] = toml_value(rgl.center_y);
            rg_table["pitch"] = toml_value(rgl.pitch);
            rg_table["offsetStep"] = toml_value(rgl.offset_step);
            rg_table["reserveRight"] = toml_value(rgl.reserve_right);
            rg_table["loopInset"] = toml_value(rgl.loop_inset);
            rg_table["fillInset"] = toml_value(rgl.fill_inset);
            rg_table["fillStep"] = toml_value(rgl.fill_step);
        }
        BoardKind::ZGlue => unreachable!("ZGlue 已在前面返回"),
    }
    Ok(doc.to_string())
}

fn same_stroke(a: &CalibStroke, b: &CalibStroke) -> bool {
    (a.x1 - b.x1).abs() < 1e-9
        && (a.y1 - b.y1).abs() < 1e-9
        && (a.x2 - b.x2).abs() < 1e-9
        && (a.y2 - b.y2).abs() < 1e-9
}

fn stroke_changes(before: &[CalibStroke], after: &[CalibStroke]) -> Vec<StrokeChange> {
    let n = before.len().max(after.len());
    let mut out = Vec::new();
    for i in 0..n {
        let b = before.get(i);
        let a = after.get(i);
        let same = match (b, a) {
            (Some(x), Some(y)) => same_stroke(x, y),
            (None, None) => true,
            _ => false,
        };
        if !same {
            out.push(StrokeChange {
                index: i,
                before: b.cloned(),
                after: a.cloned(),
            });
        }
    }
    out
}

fn fmt_offsets(v: &[f64]) -> String {
    let inner = v
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

fn walk_changes(before: &WalkFields, after: &WalkFields) -> Vec<WalkChange> {
    let mut out = Vec::new();
    if before.stroke_offsets != after.stroke_offsets {
        out.push(WalkChange {
            key: "strokeOffsets".to_owned(),
            before: fmt_offsets(&before.stroke_offsets),
            after: fmt_offsets(&after.stroke_offsets),
        });
    }
    if before.round_trip != after.round_trip {
        out.push(WalkChange {
            key: "roundTrip".to_owned(),
            before: before.round_trip.to_string(),
            after: after.round_trip.to_string(),
        });
    }
    if before.right_angle != after.right_angle {
        out.push(WalkChange {
            key: "plungeRightAngle".to_owned(),
            before: before.right_angle.to_string(),
            after: after.right_angle.to_string(),
        });
    }
    if (before.lift_z - after.lift_z).abs() >= 1e-9 {
        out.push(WalkChange {
            key: "liftZ".to_owned(),
            before: before.lift_z.to_string(),
            after: after.lift_z.to_string(),
        });
    }
    if before.no_dwell != after.no_dwell {
        out.push(WalkChange {
            key: "noDwell".to_owned(),
            before: before.no_dwell.to_string(),
            after: after.no_dwell.to_string(),
        });
    }
    out
}

/// 按盘类型比较走法：圆环盘不比较 `strokeOffsets` / `roundTrip`（与圆环无关）。
fn walk_changes_for(kind: BoardKind, before: &WalkFields, after: &WalkFields) -> Vec<WalkChange> {
    match kind {
        BoardKind::ZGlue => Vec::new(),
        BoardKind::Strokes => walk_changes(before, after),
        BoardKind::RingGrid | BoardKind::RectGlue => {
            let mut b = before.clone();
            let mut a = after.clone();
            b.stroke_offsets.clear();
            a.stroke_offsets.clear();
            b.round_trip = false;
            a.round_trip = false;
            walk_changes(&b, &a)
        }
    }
}

fn ring_summary(rg: &RingGridDoc) -> String {
    format!(
        "{}x{} spacing={} radius={} fillGap={} step=({}, {}) segments={} order={} start={}",
        rg.columns,
        rg.rows,
        fmt_toml_f64(rg.spacing),
        fmt_toml_f64(rg.radius),
        fmt_toml_f64(rg.fill_gap),
        fmt_toml_f64(rg.offset_step_x),
        fmt_toml_f64(rg.offset_step_y),
        rg.segments,
        rg.order,
        rg.start
    )
}

fn ring_grid_changes(
    before: Option<&RingGridDoc>,
    after: Option<&RingGridDoc>,
) -> Vec<RingGridChange> {
    match (before, after) {
        (None, None) => Vec::new(),
        (Some(b), Some(a)) => {
            let mut out = Vec::new();
            let mut push = |key: &str, bv: String, av: String| {
                if bv != av {
                    out.push(RingGridChange {
                        key: key.to_owned(),
                        before: bv,
                        after: av,
                    });
                }
            };
            push(
                "centerX",
                fmt_toml_f64(b.center_x),
                fmt_toml_f64(a.center_x),
            );
            push(
                "centerY",
                fmt_toml_f64(b.center_y),
                fmt_toml_f64(a.center_y),
            );
            push("columns", b.columns.to_string(), a.columns.to_string());
            push("rows", b.rows.to_string(), a.rows.to_string());
            push("spacing", fmt_toml_f64(b.spacing), fmt_toml_f64(a.spacing));
            push("radius", fmt_toml_f64(b.radius), fmt_toml_f64(a.radius));
            push(
                "fillGap",
                fmt_toml_f64(b.fill_gap),
                fmt_toml_f64(a.fill_gap),
            );
            push(
                "offsetStepX",
                fmt_toml_f64(b.offset_step_x),
                fmt_toml_f64(a.offset_step_x),
            );
            push(
                "offsetStepY",
                fmt_toml_f64(b.offset_step_y),
                fmt_toml_f64(a.offset_step_y),
            );
            push("segments", b.segments.to_string(), a.segments.to_string());
            push("order", b.order.clone(), a.order.clone());
            push("start", b.start.clone(), a.start.clone());
            out
        }
        _ => vec![RingGridChange {
            key: "ringGrid".to_owned(),
            before: before
                .map(ring_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
            after: after
                .map(ring_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
        }],
    }
}

fn rect_glue_summary(rg: &RectGlueDoc) -> String {
    format!(
        "{}个 rect={}x{} 中间=({}, {}) pitch={} offsetStep={} reserveRight={} loopInset={} fillInset={} fillStep={}",
        rg.count,
        fmt_toml_f64(rg.rect_w),
        fmt_toml_f64(rg.rect_h),
        fmt_toml_f64(rg.center_x),
        fmt_toml_f64(rg.center_y),
        fmt_toml_f64(rg.pitch),
        fmt_toml_f64(rg.offset_step),
        rg.reserve_right,
        fmt_toml_f64(rg.loop_inset),
        fmt_toml_f64(rg.fill_inset),
        fmt_toml_f64(rg.fill_step)
    )
}

fn rect_glue_changes(
    before: Option<&RectGlueDoc>,
    after: Option<&RectGlueDoc>,
) -> Vec<RingGridChange> {
    match (before, after) {
        (None, None) => Vec::new(),
        (Some(b), Some(a)) => {
            let mut out = Vec::new();
            let mut push = |key: &str, bv: String, av: String| {
                if bv != av {
                    out.push(RingGridChange {
                        key: key.to_owned(),
                        before: bv,
                        after: av,
                    });
                }
            };
            push("rectW", fmt_toml_f64(b.rect_w), fmt_toml_f64(a.rect_w));
            push("rectH", fmt_toml_f64(b.rect_h), fmt_toml_f64(a.rect_h));
            push("count", b.count.to_string(), a.count.to_string());
            push(
                "centerX",
                fmt_toml_f64(b.center_x),
                fmt_toml_f64(a.center_x),
            );
            push(
                "centerY",
                fmt_toml_f64(b.center_y),
                fmt_toml_f64(a.center_y),
            );
            push("pitch", fmt_toml_f64(b.pitch), fmt_toml_f64(a.pitch));
            push(
                "offsetStep",
                fmt_toml_f64(b.offset_step),
                fmt_toml_f64(a.offset_step),
            );
            push(
                "reserveRight",
                b.reserve_right.to_string(),
                a.reserve_right.to_string(),
            );
            push(
                "loopInset",
                fmt_toml_f64(b.loop_inset),
                fmt_toml_f64(a.loop_inset),
            );
            push(
                "fillInset",
                fmt_toml_f64(b.fill_inset),
                fmt_toml_f64(a.fill_inset),
            );
            push(
                "fillStep",
                fmt_toml_f64(b.fill_step),
                fmt_toml_f64(a.fill_step),
            );
            out
        }
        _ => vec![RingGridChange {
            key: "rectGlue".to_owned(),
            before: before
                .map(rect_glue_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
            after: after
                .map(rect_glue_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
        }],
    }
}

fn z_glue_summary(zg: &ZGlueDoc) -> String {
    format!(
        "{}x{} shift=({}, {}) rows={}",
        fmt_toml_f64(zg.square_w),
        fmt_toml_f64(zg.square_h),
        fmt_toml_f64(zg.shift_x),
        fmt_toml_f64(zg.shift_y),
        zg.rows.len()
    )
}

fn z_glue_changes(before: Option<&ZGlueDoc>, after: Option<&ZGlueDoc>) -> Vec<RingGridChange> {
    match (before, after) {
        (None, None) => Vec::new(),
        (Some(b), Some(a)) => {
            let mut out = Vec::new();
            let mut push = |key: &str, bv: String, av: String| {
                if bv != av {
                    out.push(RingGridChange {
                        key: key.to_owned(),
                        before: bv,
                        after: av,
                    });
                }
            };
            push(
                "squareW",
                fmt_toml_f64(b.square_w),
                fmt_toml_f64(a.square_w),
            );
            push(
                "squareH",
                fmt_toml_f64(b.square_h),
                fmt_toml_f64(a.square_h),
            );
            push("shiftX", fmt_toml_f64(b.shift_x), fmt_toml_f64(a.shift_x));
            push("shiftY", fmt_toml_f64(b.shift_y), fmt_toml_f64(a.shift_y));
            push("rows", b.rows.len().to_string(), a.rows.len().to_string());
            for i in 0..b.rows.len().min(a.rows.len()) {
                let rb = &b.rows[i];
                let ra = &a.rows[i];
                let p = format!("rows[{i}].");
                push(&format!("{p}x"), fmt_toml_f64(rb.x), fmt_toml_f64(ra.x));
                push(&format!("{p}y"), fmt_toml_f64(rb.y), fmt_toml_f64(ra.y));
                push(
                    &format!("{p}spacing"),
                    fmt_toml_f64(rb.spacing),
                    fmt_toml_f64(ra.spacing),
                );
                push(
                    &format!("{p}count"),
                    rb.count.to_string(),
                    ra.count.to_string(),
                );
                push(
                    &format!("{p}offsets"),
                    fmt_offsets(&rb.offsets),
                    fmt_offsets(&ra.offsets),
                );
            }
            out
        }
        _ => vec![RingGridChange {
            key: "zGlue".to_owned(),
            before: before
                .map(z_glue_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
            after: after
                .map(z_glue_summary)
                .unwrap_or_else(|| "（无）".to_owned()),
        }],
    }
}

/* ---------------- 台账 ---------------- */

fn ledger_path(real: &Path) -> PathBuf {
    real.join(HISTORY_FILE)
}

fn read_ledger_at(real: &Path) -> Result<LedgerDoc, AppError> {
    let Some(bytes) = read_opt(&ledger_path(real))? else {
        return Ok(LedgerDoc::default());
    };
    let text = String::from_utf8(bytes).map_err(|e| {
        AppError::corrupted(format!("{HISTORY_DISPLAY} 不是 UTF-8 文本：{e}"))
            .with_message_code(E_CALIB_HISTORY_001)
    })?;
    let doc = toml_edit::de::from_str::<LedgerDoc>(&text).map_err(|e| {
        AppError::corrupted(format!("{HISTORY_DISPLAY} 解析失败：{e}"))
            .with_message_code(E_CALIB_HISTORY_001)
    })?;
    if doc.schema_version > ledger_version() {
        return Err(AppError::not_supported(format!(
            "{HISTORY_DISPLAY} 的 versions 更新，这个版本读不了"
        ))
        .with_message_code(E_CALIB_HISTORY_001));
    }
    Ok(doc)
}

fn render_ledger(ledger: &LedgerDoc) -> Result<String, AppError> {
    let body = toml_edit::ser::to_string_pretty(ledger)
        .map_err(|e| AppError::internal(format!("应用台账序列化失败：{e}")))?;
    Ok(format!("{LEDGER_HEADER}{body}"))
}

/* ---------------- 运行时 / 交付一致性信息 ---------------- */

fn runtime_info(formal_sha: Option<&str>) -> CalibRuntimeInfo {
    let root = crate::fsx::paths::internal_root_existing();
    let eff = crate::runtime::calib_table::effective_table(root.as_deref());
    CalibRuntimeInfo {
        source: eff.source.to_owned(),
        sha256: eff.sha256.clone(),
        matches_formal: formal_sha.is_some_and(|s| s.eq_ignore_ascii_case(&eff.sha256)),
        fallback_reason: eff.fallback_reason,
    }
}

fn delivered_info(real: &Path, formal_sha: Option<&str>) -> CalibDeliveredInfo {
    let repo = real.parent().unwrap_or(real);
    let rel = format!("{}/catalog.json", crate::workbench::paths::DELIVERY_DIR_REL);
    let expected = std::fs::read(repo.join(&rel))
        .ok()
        .and_then(|bytes| crate::runtime::Catalog::parse(&bytes).ok())
        .and_then(|cat| {
            cat.files
                .into_iter()
                .find(|f| f.kind == crate::runtime::catalog::kind::CALIBRATION_TABLE)
        })
        .and_then(|f| f.expected_sha().map(str::to_owned));
    let matches_formal = match (&expected, formal_sha) {
        (Some(e), Some(f)) => e.eq_ignore_ascii_case(f),
        _ => false,
    };
    CalibDeliveredInfo {
        catalog_path: rel,
        expected_sha256: expected,
        matches_formal,
    }
}

fn build_warnings(
    formal_sha: Option<&str>,
    target_sha: Option<&str>,
    formal_matches_ota: bool,
    ota_exists: bool,
    runtime: &CalibRuntimeInfo,
    delivered: &CalibDeliveredInfo,
) -> Vec<String> {
    let mut out = Vec::new();
    let Some(fs) = formal_sha else {
        return out;
    };
    if !formal_matches_ota {
        out.push(if ota_exists {
            "正式档表与 OTA 资产副本当前不一致（两份必须逐字节一致）；应用为正式配置后会把两份一起改写成同一份。"
                .to_owned()
        } else {
            "OTA 资产副本还没同步到正式档表；应用为正式配置后会一起写出同字节的副本。".to_owned()
        });
    }
    let Some(target) = target_sha else {
        return out;
    };
    let target_is_formal = target.eq_ignore_ascii_case(fs);
    if !runtime.sha256.eq_ignore_ascii_case(target) {
        out.push(format!(
            "后处理当前会读取的校准档表（{} · {}…）还不是{}：需要重新生成交付并让客户端取到新 OTA（开发时可用 dev:noneota 或重编），否则后处理仍按旧线条落点。",
            runtime.source,
            short_sha(&runtime.sha256),
            if target_is_formal {
                "这份正式配置"
            } else {
                "刚应用的版本"
            }
        ));
    }
    if !delivered
        .expected_sha256
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case(target))
    {
        out.push(
            "交付目录里的校准档表条目还没刷新到这份内容：重新生成交付后客户端才能取到新档表。"
                .to_owned(),
        );
    }
    out
}

/* ---------------- 状态 ---------------- */

fn board_state_for(
    mapping: BoardMapping,
    formal: &Result<ProfileSnapshot, String>,
    draft_doc: Option<&CalibStrokesDoc>,
    draft_walk_fields: Option<&WalkFields>,
    draft_exists: bool,
) -> CalibBoardState {
    let board = draft_doc.and_then(|d| draft_board(d, mapping.board_key));
    let (formal_valid, formal_error) = match formal {
        Ok(_) => (true, None),
        Err(e) => (false, Some(e.clone())),
    };
    let draft_stroke_count = board.map(|b| b.strokes.len()).unwrap_or(0);
    let draft_ring_exists = board.and_then(|b| b.ring_grid.as_ref()).is_some();
    let draft_rect_exists = board.and_then(|b| b.rect_glue.as_ref()).is_some();
    let draft_z_exists = board.and_then(|b| b.z_glue.as_ref()).is_some();
    let mut differs = false;
    let mut changed_strokes = 0usize;
    let mut walk_differs = false;
    let mut changed_ring = 0usize;
    let mut changed_rect = 0usize;
    let mut changed_z = 0usize;
    if let (Some(b), Some(dw), Ok(fs)) = (board, draft_walk_fields, formal) {
        match mapping.kind {
            BoardKind::Strokes => {
                let ch = stroke_changes(&fs.strokes, &b.strokes);
                let wc = walk_changes_for(mapping.kind, &fs.walk, dw);
                changed_strokes = ch.len();
                walk_differs = !wc.is_empty();
                differs = !ch.is_empty() || walk_differs;
            }
            BoardKind::RingGrid => {
                let ch = ring_grid_changes(fs.ring_grid.as_ref(), b.ring_grid.as_ref());
                let wc = walk_changes_for(mapping.kind, &fs.walk, dw);
                changed_ring = ch.len();
                walk_differs = !wc.is_empty();
                differs = !ch.is_empty() || walk_differs;
            }
            BoardKind::RectGlue => {
                let ch = rect_glue_changes(fs.rect_glue.as_ref(), b.rect_glue.as_ref());
                let wc = walk_changes_for(mapping.kind, &fs.walk, dw);
                changed_rect = ch.len();
                walk_differs = !wc.is_empty();
                differs = !ch.is_empty() || walk_differs;
            }
            BoardKind::ZGlue => {
                changed_z = z_glue_changes(fs.z_glue.as_ref(), b.z_glue.as_ref()).len();
                differs = changed_z > 0;
            }
        }
    } else if board.is_some() {
        differs = true;
    }
    let board_ready = match mapping.kind {
        BoardKind::Strokes => board.is_some(),
        BoardKind::RingGrid => draft_ring_exists,
        BoardKind::RectGlue => draft_rect_exists,
        BoardKind::ZGlue => draft_z_exists,
    };
    CalibBoardState {
        board_key: mapping.board_key.to_owned(),
        profile_id: mapping.profile_id.to_owned(),
        kind: mapping.kind.as_str().to_owned(),
        draft_exists: draft_exists && board.is_some(),
        draft_stroke_count,
        draft_ring_exists,
        draft_differs_from_formal: differs,
        draft_changed_stroke_count: changed_strokes,
        draft_walk_differs: walk_differs,
        draft_changed_ring_count: changed_ring,
        draft_rect_exists,
        draft_changed_rect_count: changed_rect,
        draft_z_exists,
        draft_changed_z_count: changed_z,
        can_apply: draft_exists && board_ready && formal_valid,
        formal_valid,
        formal_error,
    }
}

fn state_at(env: &ApplyEnv<'_>) -> Result<CalibState, AppError> {
    let formal = read_raw(&env.real.join(FORMAL_FILE))?;
    let ota = read_raw(&env.real.join(OTA_FILE))?;
    let draft = read_raw(&env.real.join(DRAFT_FILE))?;

    let formal_snaps: Vec<Result<ProfileSnapshot, String>> = BOARD_MAPPINGS
        .iter()
        .map(|m| match &formal.text {
            Some(text) if m.kind == BoardKind::ZGlue => parse_z_profile_text(text, m.profile_id),
            Some(text) => parse_profile_text(text, m.profile_id),
            None => Err("正式档表不存在".to_owned()),
        })
        .collect();
    let formal_ease = &formal_snaps[0];
    let (formal_valid, formal_error, formal_strokes) = match formal_ease {
        Ok(x) => (true, None, Some(x.strokes.clone())),
        Err(e) => (false, Some(e.clone()), None),
    };

    let (draft_error, draft_doc) = match parse_draft(&draft) {
        Ok(d) => (None, d),
        Err(e) => (Some(e), None),
    };
    let draft_walk_fields = draft_doc.as_ref().map(draft_walk);
    let mut z_glue_by_board = HashMap::new();
    let boards = BOARD_MAPPINGS
        .iter()
        .zip(formal_snaps.iter())
        .map(|(m, snap)| {
            if let Ok(s) = snap {
                if let Some(z) = &s.z_glue {
                    z_glue_by_board.insert(m.board_key.to_owned(), z.clone());
                }
            }
            board_state_for(
                *m,
                snap,
                draft_doc.as_ref(),
                draft_walk_fields.as_ref(),
                draft.exists,
            )
        })
        .collect::<Vec<_>>();
    let ease_can_apply = boards[0].can_apply;
    let ease_differs = boards[0].draft_differs_from_formal;
    let ease_changed_strokes = boards[0].draft_changed_stroke_count;
    let ease_walk_differs = boards[0].draft_walk_differs;
    let draft_board = draft_doc
        .as_ref()
        .and_then(|d| draft_board(d, EASE_BOARD_KEY));
    let draft_strokes = draft_board.map(|b| b.strokes.clone());
    let draft_ease1_exists = draft_board.is_some();

    let formal_matches_ota =
        formal.bytes.is_some() && ota.bytes.is_some() && formal.bytes == ota.bytes;
    let formal_sha = formal.sha256.clone();
    let runtime = runtime_info(formal_sha.as_deref());
    let delivered = delivered_info(env.real, formal_sha.as_deref());
    let warnings = build_warnings(
        formal_sha.as_deref(),
        formal_sha.as_deref(),
        formal_matches_ota,
        ota.exists,
        &runtime,
        &delivered,
    );
    let history_count = read_ledger_at(env.real)
        .map(|l| l.applies.len())
        .unwrap_or(0);

    Ok(CalibState {
        formal_path: FORMAL_DISPLAY.to_owned(),
        formal_exists: formal.exists,
        formal_sha256: formal_sha,
        formal_valid,
        formal_error,
        formal_stroke_count: formal_strokes.as_ref().map(|s| s.len()).unwrap_or(0),
        formal_matches_ota,
        ota_path: OTA_DISPLAY.to_owned(),
        ota_exists: ota.exists,
        ota_sha256: ota.sha256.clone(),
        draft_path: DRAFT_DISPLAY.to_owned(),
        draft_exists: draft.exists,
        draft_sha256: draft.sha256.clone(),
        draft_error,
        draft_ease1_exists,
        draft_stroke_count: draft_strokes.as_ref().map(|s| s.len()).unwrap_or(0),
        draft_differs_from_formal: ease_differs,
        draft_changed_stroke_count: ease_changed_strokes,
        draft_walk_differs: ease_walk_differs,
        mapped_board_key: EASE_BOARD_KEY.to_owned(),
        profile_id: PROFILE_ID.to_owned(),
        boards,
        z_glue_by_board,
        runtime,
        delivered,
        history_count,
        can_apply: ease_can_apply,
        warnings,
    })
}

/* ---------------- 预演 ---------------- */

#[derive(Debug, Clone)]
struct Prepared {
    mapping: BoardMapping,
    formal_sha256: String,
    formal_matches_ota: bool,
    ota_exists: bool,
    ota_sha256: Option<String>,
    draft_sha256: String,
    current_strokes: Vec<CalibStroke>,
    current_ring_grid: Option<RingGridDoc>,
    current_rect_glue: Option<RectGlueDoc>,
    current_z_glue: Option<ZGlueDoc>,
    current_walk: WalkFields,
    next_strokes: Vec<CalibStroke>,
    next_ring_grid: Option<RingGridDoc>,
    next_rect_glue: Option<RectGlueDoc>,
    next_z_glue: Option<ZGlueDoc>,
    next_walk: WalkFields,
    candidate_text: Option<String>,
    candidate_sha256: Option<String>,
    valid: bool,
    validation_error: Option<String>,
    changes: Vec<StrokeChange>,
    walk_changes: Vec<WalkChange>,
    ring_changes: Vec<RingGridChange>,
    rect_changes: Vec<RingGridChange>,
    z_changes: Vec<RingGridChange>,
    unchanged: bool,
}

fn prepare_at(env: &ApplyEnv<'_>, board_key: &str) -> Result<Prepared, AppError> {
    let mapping = mapping_for(board_key).ok_or_else(|| mapped_board_key_err(board_key))?;
    let formal = read_raw(&env.real.join(FORMAL_FILE))?;
    let Some(formal_text) = formal.text.clone() else {
        return Err(
            AppError::not_found(format!("读不到正式档表 {FORMAL_DISPLAY}"))
                .with_message_code(E_CALIB_APPLY_FORMAL_001),
        );
    };
    let formal_sha256 = formal.sha256.clone().unwrap_or_default();
    let parse_current = if mapping.kind == BoardKind::ZGlue {
        parse_z_profile_text
    } else {
        parse_profile_text
    };
    let current = parse_current(&formal_text, mapping.profile_id).map_err(|e| {
        AppError::corrupted(format!("正式档表校验不过：{e}"))
            .with_message_code(E_CALIB_APPLY_FORMAL_001)
    })?;

    let draft = read_raw(&env.real.join(DRAFT_FILE))?;
    let Some(draft_sha256) = draft.sha256.clone() else {
        return Err(AppError::not_found(
            "草稿 presets/calib-strokes.toml 不存在，先在「校准路径」页保存草稿",
        )
        .with_message_code(E_CALIB_APPLY_DRAFT_001));
    };
    let doc = parse_draft(&draft)
        .map_err(|e| AppError::corrupted(e).with_message_code(E_CALIB_APPLY_DRAFT_001))?
        .ok_or_else(|| {
            AppError::not_found("草稿不存在").with_message_code(E_CALIB_APPLY_DRAFT_001)
        })?;
    let board = draft_board(&doc, board_key).ok_or_else(|| {
        AppError::invalid_argument(format!(
            "草稿里没有这块盘（{board_key}）：先在工作台保存草稿"
        ))
        .with_message_code(E_CALIB_APPLY_DRAFT_001)
    })?;
    let (next_strokes, next_ring_grid, next_rect_glue, next_z_glue) = match mapping.kind {
        BoardKind::Strokes => (board.strokes.clone(), None, None, None),
        BoardKind::RingGrid => {
            let rg = board.ring_grid.clone().ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "草稿里没有这块盘（{board_key}）的 ringGrid：先在工作台保存草稿"
                ))
                .with_message_code(E_CALIB_APPLY_DRAFT_001)
            })?;
            (Vec::new(), Some(rg), None, None)
        }
        BoardKind::RectGlue => {
            let rgl = board.rect_glue.clone().ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "草稿里没有这块盘（{board_key}）的 rectGlue：先在工作台保存草稿"
                ))
                .with_message_code(E_CALIB_APPLY_DRAFT_001)
            })?;
            (Vec::new(), None, Some(rgl), None)
        }
        BoardKind::ZGlue => {
            let zg = board.z_glue.clone().ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "草稿里没有这块盘（{board_key}）的 zGlue：先在工作台保存草稿"
                ))
                .with_message_code(E_CALIB_APPLY_DRAFT_001)
            })?;
            (Vec::new(), None, None, Some(zg))
        }
    };
    let next_walk = draft_walk(&doc);
    let changes = match mapping.kind {
        BoardKind::Strokes => stroke_changes(&current.strokes, &next_strokes),
        BoardKind::RingGrid | BoardKind::RectGlue | BoardKind::ZGlue => Vec::new(),
    };
    let ring_changes = match mapping.kind {
        BoardKind::RingGrid => {
            ring_grid_changes(current.ring_grid.as_ref(), next_ring_grid.as_ref())
        }
        BoardKind::Strokes | BoardKind::RectGlue | BoardKind::ZGlue => Vec::new(),
    };
    let rect_changes = match mapping.kind {
        BoardKind::RectGlue => {
            rect_glue_changes(current.rect_glue.as_ref(), next_rect_glue.as_ref())
        }
        BoardKind::Strokes | BoardKind::RingGrid | BoardKind::ZGlue => Vec::new(),
    };
    let z_changes = match mapping.kind {
        BoardKind::ZGlue => z_glue_changes(current.z_glue.as_ref(), next_z_glue.as_ref()),
        BoardKind::Strokes | BoardKind::RingGrid | BoardKind::RectGlue => Vec::new(),
    };
    let walk_changes = walk_changes_for(mapping.kind, &current.walk, &next_walk);

    let (candidate_text, candidate_sha256, valid, validation_error) = match build_candidate_text(
        &formal_text,
        mapping,
        &next_strokes,
        next_ring_grid.as_ref(),
        next_rect_glue.as_ref(),
        next_z_glue.as_ref(),
        &next_walk,
    ) {
        Ok(text) => {
            let sha = sha_hex(text.as_bytes());
            match parse_current(&text, mapping.profile_id) {
                Ok(_) => (Some(text), Some(sha), true, None),
                Err(e) => (
                    Some(text),
                    Some(sha),
                    false,
                    Some(format!("候选正式档表校验不过：{e}")),
                ),
            }
        }
        Err(e) => (None, None, false, Some(e.message)),
    };

    let ota = read_raw(&env.real.join(OTA_FILE))?;
    let formal_matches_ota =
        formal.bytes.is_some() && ota.bytes.is_some() && formal.bytes == ota.bytes;
    let unchanged = match (&candidate_text, &formal.text, &ota.text) {
        (Some(c), Some(f), Some(o)) => c == f && c == o,
        _ => false,
    };
    Ok(Prepared {
        mapping,
        formal_sha256,
        formal_matches_ota,
        ota_exists: ota.exists,
        ota_sha256: ota.sha256,
        draft_sha256,
        current_strokes: current.strokes,
        current_ring_grid: current.ring_grid,
        current_rect_glue: current.rect_glue,
        current_z_glue: current.z_glue,
        current_walk: current.walk,
        next_strokes,
        next_ring_grid,
        next_rect_glue,
        next_z_glue,
        next_walk,
        candidate_text,
        candidate_sha256,
        valid,
        validation_error,
        changes,
        walk_changes,
        ring_changes,
        rect_changes,
        z_changes,
        unchanged,
    })
}

fn preview_at(env: &ApplyEnv<'_>, board_key: &str) -> Result<CalibApplyPreview, AppError> {
    let p = prepare_at(env, board_key)?;
    let runtime = runtime_info(Some(&p.formal_sha256));
    let delivered = delivered_info(env.real, Some(&p.formal_sha256));
    let runtime_matches_candidate = p
        .candidate_sha256
        .as_deref()
        .is_some_and(|c| runtime.sha256.eq_ignore_ascii_case(c));
    let delivered_matches_candidate = p.candidate_sha256.as_deref().is_some_and(|c| {
        delivered
            .expected_sha256
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(c))
    });
    let warnings = build_warnings(
        Some(&p.formal_sha256),
        p.candidate_sha256.as_deref(),
        p.formal_matches_ota,
        p.ota_exists,
        &runtime,
        &delivered,
    );
    let stroke_count_before = p.current_strokes.len();
    let stroke_count_after = p.next_strokes.len();
    let changed_stroke_count = p.changes.len();
    Ok(CalibApplyPreview {
        board_key: board_key.to_owned(),
        profile_id: p.mapping.profile_id.to_owned(),
        kind: p.mapping.kind.as_str().to_owned(),
        draft_path: DRAFT_DISPLAY.to_owned(),
        draft_sha256: p.draft_sha256,
        formal_path: FORMAL_DISPLAY.to_owned(),
        formal_sha256: p.formal_sha256,
        ota_path: OTA_DISPLAY.to_owned(),
        ota_sha256: p.ota_sha256,
        candidate_formal_sha256: p.candidate_sha256.clone(),
        candidate_ota_sha256: p.candidate_sha256,
        stroke_count_before,
        stroke_count_after,
        current_strokes: p.current_strokes,
        next_strokes: p.next_strokes,
        current_ring_grid: p.current_ring_grid,
        next_ring_grid: p.next_ring_grid,
        current_rect_glue: p.current_rect_glue,
        next_rect_glue: p.next_rect_glue,
        current_z_glue: p.current_z_glue,
        next_z_glue: p.next_z_glue,
        current_walk: p.current_walk,
        next_walk: p.next_walk,
        changes: p.changes,
        walk_changes: p.walk_changes,
        ring_changes: p.ring_changes,
        rect_changes: p.rect_changes,
        z_changes: p.z_changes,
        changed_stroke_count,
        valid: p.valid,
        validation_error: p.validation_error,
        unchanged: p.unchanged,
        formal_matches_ota: p.formal_matches_ota,
        runtime,
        runtime_matches_candidate,
        delivered,
        delivered_matches_candidate,
        warnings,
    })
}

/* ---------------- 确认写入 ---------------- */

fn write_transaction(env: &ApplyEnv<'_>, writes: &[(&str, &[u8])]) -> Result<(), AppError> {
    let mut plan: Vec<(PathBuf, &[u8])> = Vec::new();
    for (rel, bytes) in writes {
        plan.push((env.real.join(rel), *bytes));
        plan.push((env.shadow.join(rel), *bytes));
        if let Some(base) = env.base {
            let target = base.join(rel);
            if target.parent().is_some_and(Path::exists) {
                plan.push((target, *bytes));
            }
        }
    }
    let before: Vec<(PathBuf, Option<Vec<u8>>)> = plan
        .iter()
        .map(|(p, _)| (p.clone(), std::fs::read(p).ok()))
        .collect();
    for (path, bytes) in &plan {
        if let Err(e) = write_bytes(path, bytes) {
            let mut rollback_failed = Vec::new();
            for (p, old) in before.iter().rev() {
                let res = match old {
                    Some(b) => atomic_write(p, b).map_err(|err| err.message),
                    None => match std::fs::remove_file(p) {
                        Ok(()) => Ok(()),
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(err) => Err(err.to_string()),
                    },
                };
                if let Err(msg) = res {
                    rollback_failed.push(format!("{}: {msg}", p.display()));
                }
            }
            if !rollback_failed.is_empty() {
                return Err(e.with_detail(format!("回滚也失败：{}", rollback_failed.join("；"))));
            }
            return Err(e);
        }
    }
    Ok(())
}

fn confirm_at(
    env: &ApplyEnv<'_>,
    board_key: &str,
    expected_draft: &str,
    expected_formal: &str,
) -> Result<CalibApplyResult, AppError> {
    let p = prepare_at(env, board_key)?;
    if !p.draft_sha256.eq_ignore_ascii_case(expected_draft) {
        return Err(
            AppError::sha_mismatch("草稿在预演之后变了：请重新预演并确认")
                .with_message_code(E_CALIB_APPLY_STALE_001),
        );
    }
    if !p.formal_sha256.eq_ignore_ascii_case(expected_formal) {
        return Err(
            AppError::sha_mismatch("正式配置在预演之后变了：请重新预演并确认")
                .with_message_code(E_CALIB_APPLY_STALE_001),
        );
    }
    if !p.valid {
        let msg = p
            .validation_error
            .clone()
            .unwrap_or_else(|| "候选正式档表校验不过".to_owned());
        return Err(AppError::invalid_argument(msg).with_message_code(E_CALIB_APPLY_INVALID_001));
    }
    if p.unchanged {
        return Err(
            AppError::invalid_argument("草稿与当前正式配置一致，没有需要应用的改动")
                .with_message_code(E_CALIB_APPLY_NO_CHANGE_001),
        );
    }
    let candidate = p.candidate_text.clone().ok_or_else(|| {
        AppError::internal("候选正式档表没有生成").with_message_code(E_CALIB_APPLY_INVALID_001)
    })?;
    let candidate_sha = p.candidate_sha256.clone().ok_or_else(|| {
        AppError::internal("候选正式档表没有哈希").with_message_code(E_CALIB_APPLY_INVALID_001)
    })?;

    let mut ledger = read_ledger_at(env.real)?;
    let (asset_id, plate) = split_board_key(board_key);
    let applied_at = crate::runtime::calib_table::now_date_label();
    let record = ApplyRecord {
        applied_at: applied_at.clone(),
        source: ApplySource {
            draft_path: DRAFT_DISPLAY.to_owned(),
            draft_sha256: p.draft_sha256.clone(),
            asset_id,
            plate,
            profile_id: p.mapping.profile_id.to_owned(),
        },
        target: ApplyTarget {
            formal_path: FORMAL_DISPLAY.to_owned(),
            previous_sha256: Some(p.formal_sha256.clone()),
            sha256: candidate_sha.clone(),
            ota_path: OTA_DISPLAY.to_owned(),
            ota_sha256: candidate_sha.clone(),
        },
        stroke_count: p.next_strokes.len(),
        changed_stroke_count: p.changes.len(),
        changes: p.changes.clone(),
        walk_changes: p.walk_changes.clone(),
        kind: p.mapping.kind.as_str().to_owned(),
        ring_changes: p.ring_changes.clone(),
        rect_changes: p.rect_changes.clone(),
        z_changes: p.z_changes.clone(),
    };
    ledger.applies.push(record);
    let ledger_bytes = render_ledger(&ledger)?;

    write_transaction(
        env,
        &[
            (FORMAL_FILE, candidate.as_bytes()),
            (OTA_FILE, candidate.as_bytes()),
            (HISTORY_FILE, ledger_bytes.as_bytes()),
        ],
    )?;

    let record_index = ledger.applies.len() - 1;
    let state = state_at(env)?;
    Ok(CalibApplyResult {
        record_index,
        applied_at,
        draft_sha256: p.draft_sha256,
        previous_formal_sha256: Some(p.formal_sha256),
        formal_sha256: candidate_sha.clone(),
        ota_sha256: candidate_sha,
        kind: p.mapping.kind.as_str().to_owned(),
        changes: p.changes,
        walk_changes: p.walk_changes,
        ring_changes: p.ring_changes,
        rect_changes: p.rect_changes,
        z_changes: p.z_changes,
        warnings: state.warnings.clone(),
        state,
    })
}

/* ---------------- git 历史 ---------------- */

fn git_context(real: &Path) -> Option<(super::git::Git, String)> {
    let repo = real.parent()?;
    let dir = real.file_name()?.to_string_lossy();
    Some((super::git::Git::open(repo), format!("{dir}/{FORMAL_FILE}")))
}

/// 正式档表在 git 提交历史里出现过的「内容 SHA → 命中提交（短 SHA）」。
fn git_sha_map(real: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some((git, rel)) = git_context(real) else {
        return map;
    };
    let Ok(commits) = git.commits_touching(&rel, 500) else {
        return map;
    };
    for commit in commits {
        if let Ok(Some(text)) = git.file_at(&commit, &rel) {
            let sha = sha_hex(text.as_bytes());
            map.entry(sha).or_insert_with(|| short_sha(&commit));
        }
    }
    map
}

fn history_at(env: &ApplyEnv<'_>) -> Result<CalibHistoryView, AppError> {
    let formal = read_raw(&env.real.join(FORMAL_FILE))?;
    let current_formal_sha256 = formal.sha256.clone();
    let ledger = read_ledger_at(env.real)?;
    let git_map = git_sha_map(env.real);
    let mut entries: Vec<CalibHistoryEntry> = ledger
        .applies
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let sha = record.target.sha256.as_str();
            CalibHistoryEntry {
                index,
                is_current: current_formal_sha256
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(sha)),
                in_git: git_map.contains_key(sha),
                git_commit: git_map.get(sha).cloned(),
                record: record.clone(),
            }
        })
        .collect();
    entries.reverse(); // 最新在前
    Ok(CalibHistoryView {
        formal_path: FORMAL_DISPLAY.to_owned(),
        current_formal_sha256,
        entries,
    })
}

fn history_version_at(env: &ApplyEnv<'_>, index: usize) -> Result<CalibHistoryVersion, AppError> {
    let ledger = read_ledger_at(env.real)?;
    let record = ledger.applies.get(index).ok_or_else(|| {
        AppError::not_found(format!("应用台账里没有第 {index} 条记录"))
            .with_message_code(E_CALIB_HISTORY_001)
    })?;
    let sha = record.target.sha256.clone();
    let formal = read_raw(&env.real.join(FORMAL_FILE))?;

    let mut from_working_tree = false;
    let mut text_res: Option<String> = None;
    if formal
        .sha256
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case(&sha))
    {
        text_res = formal.text.clone();
        from_working_tree = text_res.is_some();
    }

    let mut in_git = false;
    let mut git_commit = None;
    if let Some((git, rel)) = git_context(env.real) {
        if let Ok(commits) = git.commits_touching(&rel, 500) {
            for commit in commits {
                if let Ok(Some(text)) = git.file_at(&commit, &rel) {
                    if sha_hex(text.as_bytes()).eq_ignore_ascii_case(&sha) {
                        in_git = true;
                        git_commit = Some(short_sha(&commit));
                        if text_res.is_none() {
                            text_res = Some(text);
                        }
                        break;
                    }
                }
            }
        }
    }

    let profile_id = if record.source.profile_id.trim().is_empty() {
        PROFILE_ID.to_owned()
    } else {
        record.source.profile_id.clone()
    };
    let kind = BOARD_MAPPINGS
        .iter()
        .find(|m| m.profile_id == profile_id)
        .map(|m| m.kind.as_str().to_owned())
        .unwrap_or_else(|| {
            if record.kind.is_empty() {
                BoardKind::Strokes.as_str().to_owned()
            } else {
                record.kind.clone()
            }
        });

    match text_res {
        Some(text) => {
            let parse_one = if kind == BoardKind::ZGlue.as_str() {
                parse_z_profile_text
            } else {
                parse_profile_text
            };
            let snap = parse_one(&text, &profile_id).map_err(|e| {
                AppError::corrupted(format!("这一版的正式档表解析失败：{e}"))
                    .with_message_code(E_CALIB_HISTORY_001)
            })?;
            let note = if !in_git {
                Some("这一版还没进 git（当前工作区里能读到）；提交后会进入版本历史。".to_owned())
            } else if from_working_tree {
                Some("这一版就是当前正式配置。".to_owned())
            } else {
                None
            };
            Ok(CalibHistoryVersion {
                index,
                formal_sha256: sha,
                found: true,
                in_git,
                from_working_tree,
                git_commit,
                profile_id,
                kind,
                strokes: snap.strokes,
                ring_grid: snap.ring_grid,
                rect_glue: snap.rect_glue,
                z_glue: snap.z_glue,
                walk: Some(snap.walk),
                note,
            })
        }
        None => Ok(CalibHistoryVersion {
            index,
            formal_sha256: sha,
            found: false,
            in_git: false,
            from_working_tree: false,
            git_commit: None,
            profile_id,
            kind,
            strokes: Vec::new(),
            ring_grid: None,
            rect_glue: None,
            z_glue: None,
            walk: None,
            note: Some("这一版在 git 历史里找不到（可能尚未提交过），无法回看或载入".to_owned()),
        }),
    }
}

/* ---------------- IPC 命令 ---------------- */

/// 当前校准档表状态（只读、零写入）：草稿 / 正式配置 / OTA 副本 / 运行时 / 交付目录。
#[tauri::command(async)]
pub fn wb_calib_state() -> Result<CalibState, AppError> {
    traced("wb_calib_state", |_| {
        with_ctx(|ctx| with_env(ctx, state_at))
    })
}

/// 「应用为正式配置」预演（只读、零写入）：校验候选 + 结构化差异 + 前后哈希 + 一致性提醒。
#[tauri::command(async)]
pub fn wb_calib_apply_preview(board_key: String) -> Result<CalibApplyPreview, AppError> {
    traced("wb_calib_apply_preview", move |_| {
        with_ctx(|ctx| with_env(ctx, |env| preview_at(env, &board_key)))
    })
}

/// 确认应用到正式配置：乐观锁（草稿 SHA + 正式 SHA）→ 写入正式配置 / OTA 副本 / 台账。
///
/// 只允许映射表里的盘（`xy-ease` / `xy-ring`）；校验不通过、无变化或预演后源变了都拒绝且零写入。
#[tauri::command(async)]
pub fn wb_calib_apply_confirm(
    board_key: String,
    draft_sha256: String,
    formal_sha256: String,
) -> Result<CalibApplyResult, AppError> {
    traced("wb_calib_apply_confirm", move |_| {
        with_ctx_mut(|ctx| {
            with_env(ctx, |env| {
                confirm_at(env, &board_key, &draft_sha256, &formal_sha256)
            })
        })
    })
}

/// 应用台账列表（只读）：标明是否当前正式配置、是否已进 git。
#[tauri::command(async)]
pub fn wb_calib_apply_history() -> Result<CalibHistoryView, AppError> {
    traced("wb_calib_apply_history", |_| {
        with_ctx(|ctx| with_env(ctx, history_at))
    })
}

/// 取某一条应用记录的正式配置内容（按记录的 SHA 先看工作区、再查 git 历史）。
#[tauri::command(async)]
pub fn wb_calib_history_version(index: usize) -> Result<CalibHistoryVersion, AppError> {
    traced("wb_calib_history_version", move |_| {
        with_ctx(|ctx| with_env(ctx, |env| history_version_at(env, index)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_formal() -> String {
        r#"# 测试档表
[[models]]
id = 'zoffset'
mode = ['ZOffset']
footprintW = 119.58
footprintH = 13.063
datumX = -0.271
datumY = 3.255
squareSpacing = 11.0
squareCount = 11

[models.centroid]
dxSign = 1
dySign = 0
minRatio = 0.01
square = false

[[models]]
id = 'zoffset-ext'
mode = ['ZOffset']
footprintW = 119.58
footprintH = 15.272
datumX = -0.271
datumY = 4.255
squareSpacing = 11.0
squareCount = 11
meshDatumX = 8.32
meshDatumY = 21.65

[models.centroid]
dxSign = 1
dySign = 0
minRatio = 0.01
square = false

[[models]]
id = 'xy-ease'
mode = ['Precise', 'Rough']
footprintW = 53.5
footprintH = 53.5
insertBeforeZ = 0.4
noDwell = true

[models.pattern]
plungeRightAngle = true
roundTrip = true
liftZ = 3.0
datumX = -4.795
datumY = -5.43
strokes = [
    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },
    { x1 = 20.7, y1 = 10.0, x2 = 20.7, y2 = 20.5 },
]

[models.centroid]
dxSign = -1
dySign = -1
minRatio = 0.02
square = true

[[models]]
id = 'xy-ring'
mode = ['Precise', 'Rough']
footprintW = 54.5
footprintH = 54.5
insertBeforeZ = 0.4
noDwell = true

[models.pattern]
plungeRightAngle = true
liftZ = 3.0
datumX = -0.25
datumY = -0.25

[models.pattern.ringGrid]
centerX = 27.5
centerY = 27.5
columns = 9
rows = 9
spacing = 5.0
radius = 1.5
fillGap = 0.4
offsetStepX = 0.2
offsetStepY = 0.2
segments = 24
order = 'shortest'
start = 'center'

[models.centroid]
dxSign = 0
dySign = 0
minRatio = 0.0
square = true

[[models]]
id = 'xoffset-rect'
mode = ['XOffset']
footprintW = 150.85
footprintH = 26.412
tolerance = 0.5
insertBeforeZ = 0.4
noDwell = true

[models.pattern]
plungeRightAngle = true
liftZ = 3.0
datumX = 2.675
datumY = -0.3246

[models.pattern.rectGlue]
rectW = 10.679
rectH = 21.674
count = 9
centerX = 71.75
centerY = 13.5306
pitch = 15.0
offsetStep = 0.2
reserveRight = false
loopInset = 0.457
fillInset = 0.846
fillStep = 0.656

[models.centroid]
dxSign = 0
dySign = 0
minRatio = 0.0
square = false
"#
        .to_owned()
    }

    fn sample_strokes() -> Vec<CalibStroke> {
        vec![
            CalibStroke {
                x1: 10.0,
                y1: 13.1,
                x2: 19.0,
                y2: 13.1,
            },
            CalibStroke {
                x1: 20.7,
                y1: 10.0,
                x2: 20.7,
                y2: 20.5,
            },
        ]
    }

    fn sample_walk() -> WalkFields {
        WalkFields {
            round_trip: false,
            right_angle: true,
            no_dwell: true,
            lift_z: 3.5,
            stroke_offsets: vec![],
        }
    }

    #[test]
    fn candidate_text_rewrites_only_xy_ease_and_keeps_comments() {
        let candidate = build_candidate_text(
            &sample_formal(),
            BOARD_MAPPINGS[0],
            &sample_strokes(),
            None,
            None,
            None,
            &sample_walk(),
        )
        .unwrap();
        let snap = parse_profile_text(&candidate, PROFILE_ID).expect("候选档表应通过内核校验");
        assert_eq!(snap.strokes.len(), 2);
        assert_eq!(snap.strokes[0].y1, 13.1);
        assert!(!snap.walk.round_trip);
        assert_eq!(snap.walk.lift_z, 3.5);
        assert!(snap.walk.stroke_offsets.is_empty());
        assert_eq!(snap.datum_x, -4.795, "不动的字段保持原值");
        assert!(candidate.contains("# 测试档表"), "注释保留");
        assert!(candidate.contains("id = 'zoffset'"), "其它档位保留");
        assert!(candidate.contains("{ x1 = 10.0, y1 = 13.1, x2 = 19.0, y2 = 13.1 },"));
    }

    #[test]
    fn candidate_text_rejects_invalid_walk_or_zero_length_strokes() {
        let bad_walk = WalkFields {
            lift_z: 0.0,
            ..sample_walk()
        };
        let text = build_candidate_text(
            &sample_formal(),
            BOARD_MAPPINGS[0],
            &sample_strokes(),
            None,
            None,
            None,
            &bad_walk,
        )
        .unwrap();
        let err = parse_profile_text(&text, PROFILE_ID).expect_err("liftZ=0 应校验失败");
        assert!(err.contains("liftZ"), "{err}");

        let zero = vec![CalibStroke {
            x1: 10.0,
            y1: 12.9,
            x2: 10.0,
            y2: 12.9,
        }];
        let text = build_candidate_text(
            &sample_formal(),
            BOARD_MAPPINGS[0],
            &zero,
            None,
            None,
            None,
            &sample_walk(),
        )
        .unwrap();
        let err = parse_profile_text(&text, PROFILE_ID).expect_err("起终点重合应校验失败");
        assert!(err.contains("起终点重合"), "{err}");
    }

    #[test]
    fn diff_lists_changed_added_and_removed_strokes() {
        let before = vec![
            CalibStroke {
                x1: 10.0,
                y1: 12.9,
                x2: 19.0,
                y2: 12.9,
            },
            CalibStroke {
                x1: 20.7,
                y1: 10.0,
                x2: 20.7,
                y2: 20.5,
            },
        ];
        let after = vec![
            CalibStroke {
                x1: 10.0,
                y1: 12.9,
                x2: 19.0,
                y2: 12.9,
            },
            CalibStroke {
                x1: 20.7,
                y1: 10.0,
                x2: 20.7,
                y2: 21.0,
            },
            CalibStroke {
                x1: 24.9,
                y1: 10.0,
                x2: 24.9,
                y2: 21.0,
            },
        ];
        let ch = stroke_changes(&before, &after);
        assert_eq!(ch.len(), 2, "{ch:?}");
        assert_eq!(ch[0].index, 1);
        assert_eq!(ch[0].after.as_ref().unwrap().y2, 21.0);
        assert_eq!(ch[1].index, 2);
        assert!(ch[1].before.is_none());
        assert!(ch[1].after.is_some());

        let wc = walk_changes(
            &WalkFields {
                round_trip: true,
                right_angle: true,
                no_dwell: true,
                lift_z: 3.0,
                stroke_offsets: vec![],
            },
            &sample_walk(),
        );
        assert_eq!(
            wc.iter().map(|w| w.key.as_str()).collect::<Vec<_>>(),
            vec!["roundTrip", "liftZ"]
        );
    }

    #[test]
    fn stroke_offsets_flow_through_candidate_and_diff() {
        let offsets = vec![-0.075, -0.025, 0.025, 0.075];
        let walk = WalkFields {
            stroke_offsets: offsets.clone(),
            ..sample_walk()
        };
        let candidate = build_candidate_text(
            &sample_formal(),
            BOARD_MAPPINGS[0],
            &sample_strokes(),
            None,
            None,
            None,
            &walk,
        )
        .unwrap();
        let snap = parse_profile_text(&candidate, PROFILE_ID).expect("候选应通过内核校验");
        assert_eq!(snap.walk.stroke_offsets, offsets);
        assert!(candidate.contains("strokeOffsets = [-0.075, -0.025, 0.025, 0.075]"));

        let wc = walk_changes(&sample_walk(), &walk);
        assert_eq!(wc.len(), 1);
        assert_eq!(wc[0].key, "strokeOffsets");
        assert_eq!(wc[0].before, "[]");
        assert_eq!(wc[0].after, "[-0.075, -0.025, 0.025, 0.075]");
    }

    #[test]
    fn ledger_roundtrip_keeps_metadata_and_diff() {
        let mut ledger = LedgerDoc::default();
        ledger.applies.push(ApplyRecord {
            applied_at: "2026-12-25 14:00:00".to_owned(),
            source: ApplySource {
                draft_path: DRAFT_DISPLAY.to_owned(),
                draft_sha256: "a".repeat(64),
                asset_id: "calibration-combined".to_owned(),
                plate: "校准模型-Precise EASE.stl".to_owned(),
                profile_id: PROFILE_ID.to_owned(),
            },
            target: ApplyTarget {
                formal_path: FORMAL_DISPLAY.to_owned(),
                previous_sha256: Some("b".repeat(64)),
                sha256: "c".repeat(64),
                ota_path: OTA_DISPLAY.to_owned(),
                ota_sha256: "c".repeat(64),
            },
            stroke_count: 2,
            changed_stroke_count: 1,
            changes: vec![StrokeChange {
                index: 0,
                before: Some(CalibStroke {
                    x1: 10.0,
                    y1: 12.9,
                    x2: 19.0,
                    y2: 12.9,
                }),
                after: Some(CalibStroke {
                    x1: 10.0,
                    y1: 13.1,
                    x2: 19.0,
                    y2: 13.1,
                }),
            }],
            walk_changes: vec![WalkChange {
                key: "liftZ".to_owned(),
                before: "3.0".to_owned(),
                after: "3.5".to_owned(),
            }],
            kind: "strokes".to_owned(),
            ring_changes: Vec::new(),
            rect_changes: Vec::new(),
            z_changes: Vec::new(),
        });
        ledger.applies.push(ApplyRecord {
            applied_at: "2026-12-25 14:05:00".to_owned(),
            source: ApplySource {
                draft_path: DRAFT_DISPLAY.to_owned(),
                draft_sha256: "d".repeat(64),
                asset_id: "calibration-combined".to_owned(),
                plate: "校准模型-Precise EASE.stl".to_owned(),
                profile_id: PROFILE_ID.to_owned(),
            },
            target: ApplyTarget {
                formal_path: FORMAL_DISPLAY.to_owned(),
                previous_sha256: Some("c".repeat(64)),
                sha256: "e".repeat(64),
                ota_path: OTA_DISPLAY.to_owned(),
                ota_sha256: "e".repeat(64),
            },
            stroke_count: 2,
            changed_stroke_count: 0,
            changes: Vec::new(),
            walk_changes: Vec::new(),
            kind: "strokes".to_owned(),
            ring_changes: Vec::new(),
            rect_changes: Vec::new(),
            z_changes: Vec::new(),
        });
        let text = render_ledger(&ledger).expect("台账序列化");
        let back: LedgerDoc = toml_edit::de::from_str(&text).expect("台账反序列化");
        assert_eq!(back.schema_version, 1);
        assert_eq!(back.applies.len(), 2);
        assert_eq!(back.applies[0].source.draft_sha256, "a".repeat(64));
        assert_eq!(back.applies[0].changes.len(), 1);
        assert_eq!(back.applies[1].target.sha256, "e".repeat(64));
        assert_eq!(
            back.applies[1].target.previous_sha256.as_deref(),
            Some("c".repeat(64).as_str())
        );
    }

    #[test]
    fn unmapped_board_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let env = ApplyEnv {
            real: dir.path(),
            shadow: dir.path(),
            base: None,
        };
        let err = prepare_at(&env, "precise-calibration::Precise.stl").expect_err("非映射盘应拒绝");
        assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
        assert!(err.message.contains("不参与后处理"));
    }

    fn write_fixture(dir: &Path) -> ApplyEnv<'static> {
        let _ = write_bytes(&dir.join(FORMAL_FILE), sample_formal().as_bytes());
        // draft：另一份文件夹结构，使用同一份正式配置的 strokes 但移动一条
        let mut doc: CalibStrokesDoc =
            toml_edit::de::from_str(include_str!("../../../../presets/calib-strokes.toml"))
                .unwrap();
        let board = doc
            .boards
            .iter_mut()
            .find(|b| b.key == EASE_BOARD_KEY)
            .unwrap();
        board.strokes = vec![
            CalibStroke {
                x1: 10.0,
                y1: 13.1,
                x2: 19.0,
                y2: 13.1,
            },
            CalibStroke {
                x1: 20.7,
                y1: 10.0,
                x2: 20.7,
                y2: 20.5,
            },
        ];
        let ring_board = doc
            .boards
            .iter_mut()
            .find(|b| b.key == RING_BOARD_KEY)
            .unwrap();
        ring_board.ring_grid.as_mut().unwrap().radius = 2.5;
        doc.boards.push(CalibBoardDoc {
            key: RECT_BOARD_KEY.to_owned(),
            strokes: Vec::new(),
            ring_grid: None,
            rect_glue: Some(RectGlueDoc {
                rect_w: 11.0,
                rect_h: 21.674,
                count: 9,
                center_x: 71.75,
                center_y: 13.5306,
                pitch: 15.0,
                offset_step: 0.2,
                reserve_right: false,
                loop_inset: 0.457,
                fill_inset: 0.846,
                fill_step: 0.656,
            }),
            z_glue: None,
        });
        doc.boards.push(CalibBoardDoc {
            key: Z_LEGACY_BOARD_KEY.to_owned(),
            strokes: Vec::new(),
            ring_grid: None,
            rect_glue: None,
            z_glue: Some(ZGlueDoc {
                square_w: 9.166,
                square_h: 9.166,
                shift_x: 0.229,
                shift_y: 4.255,
                rows: vec![ZGlueRowDoc {
                    x: 0.0,
                    y: 0.0,
                    spacing: 11.0,
                    count: 11,
                    offsets: crate::workbench::app::calib_strokes::legacy_z_offsets(11),
                }],
                legacy: true,
                mesh_datum_x: 8.32,
                mesh_datum_y: 21.65,
            }),
        });
        let body = toml_edit::ser::to_string_pretty(&doc).unwrap();
        let _ = write_bytes(&dir.join(DRAFT_FILE), body.as_bytes());
        let _ = write_bytes(&dir.join(OTA_FILE), sample_formal().as_bytes());
        let leaked: &'static Path = Box::leak(dir.to_path_buf().into_boxed_path());
        ApplyEnv {
            real: leaked,
            shadow: leaked,
            base: None,
        }
    }

    #[test]
    fn preview_is_read_only_and_confirm_writes_formal_ota_and_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        let formal_before = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();
        let ota_before = std::fs::read(dir.path().join(OTA_FILE)).unwrap();

        let preview = preview_at(&env, EASE_BOARD_KEY).expect("预演");
        assert!(preview.valid, "{:?}", preview.validation_error);
        assert!(!preview.unchanged);
        assert_eq!(preview.changes.len(), 1);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before,
            "预演一个字节都不写"
        );
        assert_eq!(
            std::fs::read(dir.path().join(OTA_FILE)).unwrap(),
            ota_before,
            "预演不碰 OTA 副本"
        );
        assert!(!dir.path().join(HISTORY_FILE).exists(), "预演不建台账");

        // 乐观锁：草稿 SHA 不对 → 拒绝且零写入
        let stale = confirm_at(&env, EASE_BOARD_KEY, "0000", &preview.formal_sha256)
            .expect_err("草稿变了应拒绝");
        assert_eq!(stale.code, crate::error::ErrorCode::ShaMismatch);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before
        );

        let result = confirm_at(
            &env,
            EASE_BOARD_KEY,
            &preview.draft_sha256,
            &preview.formal_sha256,
        )
        .expect("确认应用");
        let formal_after = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();
        let ota_after = std::fs::read(dir.path().join(OTA_FILE)).unwrap();
        assert_eq!(formal_after, ota_after, "正式配置与 OTA 副本必须逐字节一致");
        assert_eq!(sha_hex(&formal_after), result.formal_sha256);
        assert!(dir.path().join(HISTORY_FILE).exists(), "台账落盘");
        let ledger = read_ledger_at(dir.path()).unwrap();
        assert_eq!(ledger.applies.len(), 1);
        assert_eq!(ledger.applies[0].source.draft_sha256, preview.draft_sha256);
        assert_eq!(
            ledger.applies[0].target.previous_sha256.as_deref(),
            Some(preview.formal_sha256.as_str())
        );
        assert_eq!(ledger.applies[0].changes.len(), 1);

        // 同内容再应用 → 无变化拒绝
        let err = confirm_at(
            &env,
            EASE_BOARD_KEY,
            &preview.draft_sha256,
            &result.formal_sha256,
        )
        .expect_err("无变化应拒绝");
        assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
        assert!(err.message.contains("没有需要应用的改动"));
    }

    #[test]
    fn invalid_draft_never_reaches_formal_or_ota() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        // 把草稿里的 liftZ 改成 0（候选档表校验不过）
        let draft_path = dir.path().join(DRAFT_FILE);
        let text = std::fs::read_to_string(&draft_path).unwrap();
        let mut doc: CalibStrokesDoc = toml_edit::de::from_str(&text).unwrap();
        doc.opt.lift_z = 0.0;
        let body = toml_edit::ser::to_string_pretty(&doc).unwrap();
        crate::fsx::atomic::atomic_write(&draft_path, body.as_bytes()).unwrap();
        let formal_before = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();
        let ota_before = std::fs::read(dir.path().join(OTA_FILE)).unwrap();

        let preview = preview_at(&env, EASE_BOARD_KEY).expect("预演仍返回校验结果");
        assert!(!preview.valid);
        assert!(preview
            .validation_error
            .as_deref()
            .unwrap()
            .contains("liftZ"));
        let err = confirm_at(
            &env,
            EASE_BOARD_KEY,
            &preview.draft_sha256,
            &preview.formal_sha256,
        )
        .expect_err("候选校验不过必须拒绝");
        assert_eq!(err.code, crate::error::ErrorCode::InvalidArgument);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before
        );
        assert_eq!(
            std::fs::read(dir.path().join(OTA_FILE)).unwrap(),
            ota_before
        );
        assert!(!dir.path().join(HISTORY_FILE).exists());
    }

    #[test]
    fn state_reports_draft_vs_formal_and_ota_consistency() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        let state = state_at(&env).expect("状态");
        assert!(state.formal_valid, "{:?}", state.formal_error);
        assert!(state.formal_matches_ota);
        assert!(state.draft_ease1_exists);
        assert_eq!(state.draft_changed_stroke_count, 1);
        assert!(state.draft_differs_from_formal);
        assert!(state.can_apply);

        // 正式配置改了 OTA 没跟上 → 状态如实报不一致
        crate::fsx::atomic::atomic_write(&dir.path().join(OTA_FILE), b"dummy").unwrap();
        let state = state_at(&env).expect("状态");
        assert!(!state.formal_matches_ota);
        assert!(state
            .warnings
            .iter()
            .any(|w| w.contains("OTA 资产副本当前不一致")));
    }

    #[test]
    fn ring_board_preview_and_confirm_rewrites_ring_grid_only() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        let formal_before = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();

        let preview = preview_at(&env, RING_BOARD_KEY).expect("圆环盘预演");
        assert_eq!(preview.profile_id, RING_PROFILE_ID);
        assert_eq!(preview.kind, "ringGrid");
        assert!(preview.valid, "{:?}", preview.validation_error);
        assert!(!preview.unchanged);
        assert_eq!(preview.changes.len(), 0);
        assert_eq!(preview.ring_changes.len(), 1, "{:?}", preview.ring_changes);
        assert_eq!(preview.ring_changes[0].key, "radius");
        assert_eq!(preview.ring_changes[0].before, "1.5");
        assert_eq!(preview.ring_changes[0].after, "2.5");
        assert_eq!(preview.current_ring_grid.as_ref().unwrap().radius, 1.5);
        assert_eq!(preview.next_ring_grid.as_ref().unwrap().radius, 2.5);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before,
            "预演一个字节都不写"
        );
        assert!(!dir.path().join(HISTORY_FILE).exists(), "预演不建台账");

        let result = confirm_at(
            &env,
            RING_BOARD_KEY,
            &preview.draft_sha256,
            &preview.formal_sha256,
        )
        .expect("确认应用圆环盘");
        assert_eq!(result.kind, "ringGrid");
        assert_eq!(result.ring_changes.len(), 1);
        let formal_after = std::fs::read_to_string(dir.path().join(FORMAL_FILE)).unwrap();
        assert!(formal_after.contains("radius = 2.5"), "{formal_after}");
        assert!(formal_after.contains("id = 'xy-ease'"), "其它档位保留");
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            std::fs::read(dir.path().join(OTA_FILE)).unwrap(),
            "正式配置与 OTA 副本必须逐字节一致"
        );
        let ledger = read_ledger_at(dir.path()).unwrap();
        assert_eq!(ledger.applies.len(), 1);
        assert_eq!(ledger.applies[0].kind, "ringGrid");
        assert_eq!(ledger.applies[0].source.profile_id, RING_PROFILE_ID);
        assert_eq!(ledger.applies[0].ring_changes.len(), 1);

        // 历史版本能解析圆环档
        let ver = history_version_at(&env, 0).expect("历史版本");
        assert!(ver.found);
        assert_eq!(ver.profile_id, RING_PROFILE_ID);
        assert_eq!(ver.kind, "ringGrid");
        assert_eq!(ver.ring_grid.as_ref().unwrap().radius, 2.5);

        // 同内容再应用 → 无变化拒绝
        let err = confirm_at(
            &env,
            RING_BOARD_KEY,
            &preview.draft_sha256,
            &result.formal_sha256,
        )
        .expect_err("无变化应拒绝");
        assert!(err.message.contains("没有需要应用的改动"), "{err:?}");
    }

    /// 第 7 盘矩形涂胶：预演只读、确认只改 `[models.pattern.rectGlue]`，正式/OTA 同字节，
    /// 台账与历史版本能读回 rectGlue。
    #[test]
    fn rect_board_preview_and_confirm_rewrites_rect_glue_only() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        let formal_before = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();

        let preview = preview_at(&env, RECT_BOARD_KEY).expect("矩形盘预演");
        assert_eq!(preview.profile_id, RECT_PROFILE_ID);
        assert_eq!(preview.kind, "rectGlue");
        assert!(preview.valid, "{:?}", preview.validation_error);
        assert!(!preview.unchanged);
        assert!(preview.changes.is_empty());
        assert_eq!(preview.rect_changes.len(), 1, "{:?}", preview.rect_changes);
        assert_eq!(preview.rect_changes[0].key, "rectW");
        assert_eq!(preview.rect_changes[0].before, "10.679");
        assert_eq!(preview.rect_changes[0].after, "11.0");
        assert_eq!(preview.current_rect_glue.as_ref().unwrap().rect_w, 10.679);
        assert_eq!(preview.next_rect_glue.as_ref().unwrap().rect_w, 11.0);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before,
            "预演一个字节都不写"
        );

        let result = confirm_at(
            &env,
            RECT_BOARD_KEY,
            &preview.draft_sha256,
            &preview.formal_sha256,
        )
        .expect("确认应用矩形盘");
        assert_eq!(result.kind, "rectGlue");
        assert_eq!(result.rect_changes.len(), 1);
        let formal_after = std::fs::read_to_string(dir.path().join(FORMAL_FILE)).unwrap();
        assert!(formal_after.contains("rectW = 11.0"), "{formal_after}");
        assert!(formal_after.contains("rectH = 21.674"), "{formal_after}");
        assert!(
            formal_after.contains("id = 'xy-ease'"),
            "其它档位保留: {formal_after}"
        );
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            std::fs::read(dir.path().join(OTA_FILE)).unwrap(),
            "正式配置与 OTA 副本必须逐字节一致"
        );
        let ledger = read_ledger_at(dir.path()).unwrap();
        assert_eq!(ledger.applies.len(), 1);
        assert_eq!(ledger.applies[0].kind, "rectGlue");
        assert_eq!(ledger.applies[0].source.profile_id, RECT_PROFILE_ID);
        assert_eq!(ledger.applies[0].rect_changes.len(), 1);

        let ver = history_version_at(&env, 0).expect("历史版本");
        assert!(ver.found);
        assert_eq!(ver.profile_id, RECT_PROFILE_ID);
        assert_eq!(ver.kind, "rectGlue");
        assert_eq!(ver.rect_glue.as_ref().unwrap().rect_w, 11.0);

        let err = confirm_at(
            &env,
            RECT_BOARD_KEY,
            &preview.draft_sha256,
            &result.formal_sha256,
        )
        .expect_err("无变化应拒绝");
        assert!(err.message.contains("没有需要应用的改动"), "{err:?}");
    }

    /// Z 涂胶盘（旧式 datum 档）：预演只读、确认只改 datumX，正式/OTA 同字节。
    #[test]
    fn z_glue_board_preview_and_confirm_rewrites_datum_only() {
        let dir = tempfile::tempdir().unwrap();
        let env = write_fixture(dir.path());
        let formal_before = std::fs::read(dir.path().join(FORMAL_FILE)).unwrap();

        let preview = preview_at(&env, Z_LEGACY_BOARD_KEY).expect("Z 盘预演");
        assert_eq!(preview.kind, "zGlue");
        assert!(preview.valid, "{:?}", preview.validation_error);
        assert_eq!(preview.z_changes.len(), 1, "{:?}", preview.z_changes);
        assert_eq!(preview.z_changes[0].key, "shiftX");
        assert_eq!(preview.current_z_glue.as_ref().unwrap().shift_x, -0.271);
        assert_eq!(preview.next_z_glue.as_ref().unwrap().shift_x, 0.229);
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            formal_before,
            "预演一个字节都不写"
        );

        let result = confirm_at(
            &env,
            Z_LEGACY_BOARD_KEY,
            &preview.draft_sha256,
            &preview.formal_sha256,
        )
        .expect("确认应用 Z 盘");
        assert_eq!(result.kind, "zGlue");
        assert_eq!(result.z_changes.len(), 1);
        let after = std::fs::read_to_string(dir.path().join(FORMAL_FILE)).unwrap();
        assert!(after.contains("datumX = 0.229"), "{after}");
        assert!(after.contains("datumY = 4.255"), "{after}");
        /* meshDatumX/Y 是显示换算量，写回档表时保持原值不动 */
        assert!(after.contains("meshDatumX = 8.32"), "{after}");
        assert!(after.contains("meshDatumY = 21.65"), "{after}");
        assert_eq!(
            std::fs::read(dir.path().join(FORMAL_FILE)).unwrap(),
            std::fs::read(dir.path().join(OTA_FILE)).unwrap(),
            "正式配置与 OTA 副本必须逐字节一致"
        );
    }
}
