//! **无稀疏层压缩塔**（`wiping.tower_no_sparse_layers`）—— 独立于原版碰撞检测。
//!
//! 三个子模块：
//!
//! - [`schedule`]：只根据 pass1 输出规划「哪些层保留塔片 / 每层压缩塔顶」，纯函数；
//! - [`clearance`]：从 G-code 头部读工具头净空参数、按层扫描模型几何并判定碰撞；
//! - [`relocate`]：按新净空规则找最近的另一处塔位（只读，不动 IR）。
//!
//! 开关关闭时本模块的产出一律不参与 pass2 的输出；原版 `disk::collision` 一字不动。

pub mod clearance;
pub mod relocate;
pub mod schedule;

pub use clearance::{
    ClearanceState, CompactClearanceParams, CompactCollisionDetail, CompactLayerSample,
    CompactOffender, CompactRelocationGrid, CompactTowerCollisionFacts, CompactTowerGeometry,
    build_clearance_state, evaluate_collision, parse_header_clearance, tower_geometry,
};
pub use relocate::find_safe_position;
pub use schedule::{CompactGate, CompactLayer, CompactSchedule, plan_compact_schedule};

use serde::{Deserialize, Serialize};

/// 无稀疏层碰撞时问人的窄接口（与原版 [`crate::postproc::disk::TowerAsk`] 平行，互不替代）。
pub trait CompactTowerAsk {
    /// 问一次。`candidate` 为 `None` = 板上找不到安全位置。
    fn ask(
        &mut self,
        facts: &CompactTowerCollisionFacts,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
    ) -> CompactTowerAskOutcome;

    /// 复检回告：`after = None` 干净；`Some(facts)` 挪完仍撞。
    fn verified(&mut self, _after: Option<&CompactTowerCollisionFacts>) {}
}

/// 那一问的答复（四值，不许把取消/失败压成 None）。
#[derive(Debug, Clone, PartialEq)]
pub enum CompactTowerAskOutcome {
    Moved([f64; 2]),
    Declined,
    TimedOut,
    Cancelled,
    Failed { message: String },
}

/// 无稀疏层这一趟的归档记录（`_meta.json` 顶层 `noSparseTower`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerRecord {
    /// 开关是否开着。
    pub enabled: bool,
    /// 这一趟是否真的执行了压缩调度。
    pub applied: bool,
    /// `applied == false` 的原因（稳定串，界面按它取文案）。
    pub skip_reason: Option<String>,
    pub layers_total: usize,
    pub layers_retained: usize,
    pub layers_skipped: usize,
    pub first_layer_z: f64,
    pub compacted_top_z: f64,
    /// 保留层的压缩高度采样（按层序升序，封顶).
    pub layers: Vec<CompactLayerSample>,
    /// 碰撞事实（`None` = 没撞）。
    pub collision: Option<CompactTowerCollisionFacts>,
    /// 撞了之后怎么处理的（`None` = 没撞）。
    pub relocation: Option<CompactTowerRelocation>,
}

/// 无稀疏层碰撞的挪塔记录。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerRelocation {
    /// `auto` / `relocate` / `model` / `timeout` / `unavailable` / `off`
    pub choice: String,
    pub from: [f64; 2],
    pub to: Option<[f64; 2]>,
    pub moved_mm: f64,
    pub verified: Option<bool>,
    pub before: Option<CompactTowerCollisionFacts>,
}
