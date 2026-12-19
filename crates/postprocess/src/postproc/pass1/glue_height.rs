//! **涂胶高度决策与显式状态机**（2026-12-19）。
//!
//! 把涂胶落笔高度从「前一段留下的状态 + 文本标记 + Z 数值比较」里拆出来，分两层：
//!
//! 1. [`decide_target`]：纯函数。只读这一条移动的几何事实与高度参数，输出绝对目标档；
//!    不看笔当前高度、不看前一条路径、不看标记历史。同一事实必得同一结果。
//! 2. [`PenController`]：显式状态机。只负责「从当前状态到目标状态要不要发一次 Z」，
//!    不参与决定目标。空驶只进入 `Hop`（或块首的 `Travel`），进入涂胶必须 [`reach`] 到
//!    决策层给出的目标档；即使 `Hop` 与 `ModelLift` 数值相同，状态也必须切换。
//!
//! # 高度优先级（机械性口径）
//!
//! | 几何状态 | 支撑免抬 | 结果 |
//! | --- | --- | --- |
//! | 压着模型 | 关闭 / 开启 | [`GlueTarget::ModelLift`] |
//! | 支撑边缘 | 关闭 | [`GlueTarget::EdgeLift`] |
//! | 支撑边缘 | 开启且余量足够 | [`GlueTarget::Land`] |
//! | 普通支撑 / 其余 | 任意 | [`GlueTarget::Land`] |
//!
//! 支撑免抬只抵消边缘抬升，不参与模型判定的否决；边缘带关闭（条数或抬起高度 ≤ 0）
//! 只关闭边缘档，也不关闭模型档。

use super::path_source::PathSource;

/// 落笔高度的三档目标（`Travel` 只属于笔的状态，不是涂胶目标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GlueTarget {
    Land,
    EdgeLift,
    ModelLift,
}

/// 决定目标档所需的高度参数（与 IR 解耦，测试可直接构造）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HeightParams {
    /// 边缘带是否启用：`edge_lines > 0 && edge_lift > 0`。
    pub edge_band_enabled: bool,
    /// 边缘抬起高度（mm）。
    pub edge_lift: f64,
    /// 模型间净空（mm）。
    pub inter_model_lift_height: f64,
    /// 是否存在接触索引（仅接触区涂胶开启时为真）；关闭时没有压模型事实。
    pub model_lift_enabled: bool,
}

/// 一条路径移动的几何事实。只放「这段路在哪里」的事实，不含高度或历史状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct MoveFacts {
    /// 是否是带非负 E 的涂胶移动（G1/G2/G3；Support ironing 的 E0 也算）。
    pub is_glue: bool,
    /// 几何上是否落在涂胶面边缘带内（未扣支撑免抬）。
    pub on_edge: bool,
    /// 下方支撑覆盖是否足够（含余量）→ 应免去边缘抬升。
    pub under_support_ok: bool,
    /// 是否压着模型（支撑面层自身或向下第一个有材料层的模型，同层模型优先）。
    pub over_model: bool,
    /// 这一条移动的路径来源；仅 `SupportIroning` 免除 `over_model` 压模型判断。
    pub source: PathSource,
}

/// **纯函数**：由几何事实与参数给出唯一目标档。
///
/// 优先级固定：压模型 > 边缘带（未被支撑免抬抵消）> 正常落笔。
pub(crate) fn decide_target(facts: &MoveFacts, params: &HeightParams) -> GlueTarget {
    if !facts.is_glue {
        return GlueTarget::Land;
    }
    if params.model_lift_enabled && facts.over_model && !facts.source.exempt_from_model_lift() {
        return GlueTarget::ModelLift;
    }
    if params.edge_band_enabled && facts.on_edge && !facts.under_support_ok {
        return GlueTarget::EdgeLift;
    }
    GlueTarget::Land
}

/// 各档对应的喷嘴 Z（已含笔偏移，单位与 G-code 一致）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GlueHeights {
    pub land_z: f64,
    pub edge_z: f64,
    pub model_z: f64,
    /// 段间空驶/跳转档。数值上当前与 `model_z` 相同（共用模型间净空），但状态独立。
    pub hop_z: f64,
    /// 换笔/收笔平飞档。
    pub travel_z: f64,
}

impl GlueHeights {
    pub(crate) fn target_z(&self, target: GlueTarget) -> f64 {
        match target {
            GlueTarget::Land => self.land_z,
            GlueTarget::EdgeLift => self.edge_z,
            GlueTarget::ModelLift => self.model_z,
        }
    }
}

/// 笔的显式状态。`Landed` 只表达「正停在哪一个目标档上」，不代表数值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PenState {
    Travel,
    Hop,
    Landed(GlueTarget),
}

/// 一次 [`PenController::reach`] 的结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ReachResult {
    /// 需要发出的 `G1 Z{值}`；数值没变（但状态可能变了）时为 `None`。
    pub z: Option<f64>,
    /// 进入前笔是否在 Travel/Hop（是 ⇒ 调用方需要恢复涂胶速度 F）。
    pub entered_from_travel: bool,
    pub target: GlueTarget,
}

/// 笔的状态机。只维护「当前状态 + 当前 Z + 各档数值」，不持有决策规则。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PenController {
    state: PenState,
    z: f64,
    heights: GlueHeights,
}

const Z_EPS: f64 = 1e-9;

impl PenController {
    pub(crate) fn new(state: PenState, z: f64, heights: GlueHeights) -> Self {
        Self { state, z, heights }
    }

    pub(crate) fn state(&self) -> PenState {
        self.state
    }

    /// 只在笔不在空驶高度时抬到 `Hop`；已经在 `Hop` 或 `Travel` 就不动。
    pub(crate) fn lift_for_travel(&mut self) -> Option<f64> {
        match self.state {
            PenState::Hop | PenState::Travel => None,
            PenState::Landed(_) => {
                self.state = PenState::Hop;
                if (self.z - self.heights.hop_z).abs() > Z_EPS {
                    self.z = self.heights.hop_z;
                    Some(self.heights.hop_z)
                } else {
                    None
                }
            }
        }
    }

    /// 强制进入段间空驶档 `Hop`（同高度也从 Trans 态改记为 Hop）。
    pub(crate) fn go_hop(&mut self) -> Option<f64> {
        self.state = PenState::Hop;
        if (self.z - self.heights.hop_z).abs() > Z_EPS {
            self.z = self.heights.hop_z;
            Some(self.heights.hop_z)
        } else {
            None
        }
    }

    /// **进入涂胶**：无条件切到 `Landed(target)`。
    ///
    /// 即使当前是 `Hop` 且 `hop_z == model_z`（数值相同），也把状态改为 `Landed(ModelLift)`
    /// 并返回 `entered_from_travel = true`，调用方据此恢复涂胶速度；不允许沿用 Hop 状态
    /// 让后续圆弧继续悬空。
    pub(crate) fn reach(&mut self, target: GlueTarget) -> ReachResult {
        let entered_from_travel = !matches!(self.state, PenState::Landed(_));
        self.state = PenState::Landed(target);
        let target_z = self.heights.target_z(target);
        let z = if (self.z - target_z).abs() > Z_EPS {
            self.z = target_z;
            Some(target_z)
        } else {
            None
        };
        ReachResult {
            z,
            entered_from_travel,
            target,
        }
    }

    /// 直接记录当前状态与 Z（用于块首按已知换笔高度初始化，或插入外部 Z 指令后同步）。
    pub(crate) fn force(&mut self, state: PenState, z: f64) {
        self.state = state;
        self.z = z;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(edge: bool, model: bool) -> HeightParams {
        HeightParams {
            edge_band_enabled: edge,
            edge_lift: 0.5,
            inter_model_lift_height: 2.0,
            model_lift_enabled: model,
        }
    }

    fn facts(on_edge: bool, under_ok: bool, over_model: bool) -> MoveFacts {
        MoveFacts {
            is_glue: true,
            on_edge,
            under_support_ok: under_ok,
            over_model,
            source: PathSource::Other,
        }
    }

    fn heights() -> GlueHeights {
        GlueHeights {
            land_z: 5.55,
            edge_z: 6.05,
            model_z: 7.8,
            hop_z: 7.8,
            travel_z: 11.8,
        }
    }

    #[test]
    fn decision_table_is_mechanical() {
        let p = params(true, true);
        let cases = [
            (false, false, false, GlueTarget::Land),
            (false, false, true, GlueTarget::ModelLift),
            (true, false, false, GlueTarget::EdgeLift),
            (true, false, true, GlueTarget::ModelLift),
            (true, true, false, GlueTarget::Land),
            (true, true, true, GlueTarget::ModelLift),
            (false, true, false, GlueTarget::Land),
            (false, true, true, GlueTarget::ModelLift),
        ];
        for (edge, under_ok, model, want) in cases {
            let got = decide_target(&facts(edge, under_ok, model), &p);
            assert_eq!(
                got, want,
                "edge={edge} under_ok={under_ok} over_model={model}"
            );
        }
    }

    #[test]
    fn ironing_source_skips_model_lift_but_keeps_edge_rules() {
        let p = params(true, true);
        for source in [
            PathSource::SupportInterface,
            PathSource::Fallback,
            PathSource::Other,
        ] {
            let mut f = facts(false, false, true);
            f.source = source;
            assert_eq!(
                decide_target(&f, &p),
                GlueTarget::ModelLift,
                "非熨烫来源仍须保留压模型保护: {source:?}"
            );
        }

        let mut ironing = facts(false, false, true);
        ironing.source = PathSource::SupportIroning;
        assert_eq!(
            decide_target(&ironing, &p),
            GlueTarget::Land,
            "Support ironing 来源免除 over_model 压模型档"
        );

        /* 熨烫豁免只针对 over_model，不能顺带取消边缘抬升/支撑免抬。 */
        let mut ironing_edge = facts(true, false, true);
        ironing_edge.source = PathSource::SupportIroning;
        assert_eq!(
            decide_target(&ironing_edge, &p),
            GlueTarget::EdgeLift,
            "熨烫贴边仍按 EdgeLift"
        );

        let mut ironing_edge_skipped = facts(true, true, true);
        ironing_edge_skipped.source = PathSource::SupportIroning;
        assert_eq!(
            decide_target(&ironing_edge_skipped, &p),
            GlueTarget::Land,
            "熨烫贴边 + 支撑免抬仍回 Land"
        );

        /* 接触区关闭（无模型档）时所有来源都按原规则。 */
        let p_off = params(true, false);
        let mut support_interface = facts(false, false, true);
        support_interface.source = PathSource::SupportInterface;
        assert_eq!(decide_target(&support_interface, &p_off), GlueTarget::Land);
    }

    #[test]
    fn support_skip_only_cancels_edge_never_model() {
        let p = params(true, true);
        for under_ok in [false, true] {
            assert_eq!(
                decide_target(&facts(true, under_ok, true), &p),
                GlueTarget::ModelLift,
                "压模型不能被支撑免抬取消 (under_ok={under_ok})"
            );
        }
    }

    #[test]
    fn edge_disabled_does_not_disable_model() {
        let p = params(false, true);
        assert_eq!(
            decide_target(&facts(true, false, false), &p),
            GlueTarget::Land,
            "边缘带关闭只取消 EdgeLift"
        );
        assert_eq!(
            decide_target(&facts(false, false, true), &p),
            GlueTarget::ModelLift,
            "边缘带关闭不能关闭 ModelLift"
        );
    }

    #[test]
    fn contact_off_has_no_model_facts() {
        let p = params(true, false);
        assert_eq!(
            decide_target(&facts(false, false, true), &p),
            GlueTarget::Land,
            "没有接触索引时不存在模型档"
        );
        assert_eq!(
            decide_target(&facts(true, false, false), &p),
            GlueTarget::EdgeLift
        );
    }

    #[test]
    fn non_glue_moves_are_always_land_target() {
        let mut f = facts(true, false, true);
        f.is_glue = false;
        assert_eq!(
            decide_target(&f, &params(true, true)),
            GlueTarget::Land,
            "空走/非涂胶行不由 decide_target 决定目标档"
        );
    }

    #[test]
    fn reach_from_hop_restores_target_even_when_numeric_equal() {
        let h = heights();
        let mut pen = PenController::new(PenState::Travel, h.travel_z, h);
        assert_eq!(pen.go_hop(), Some(h.hop_z));
        assert_eq!(pen.state(), PenState::Hop);

        /* Hop 与 ModelLift 数值相同：仍必须按状态切换并恢复涂胶速度 */
        let r = pen.reach(GlueTarget::ModelLift);
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::ModelLift));
        assert_eq!(r.z, None, "数值相同不必重复发 Z");
        assert!(r.entered_from_travel, "必须告知调用方恢复涂胶速度 F");

        /* 再落回 Land 必须发 Z */
        let down = pen.reach(GlueTarget::Land);
        assert_eq!(down.z, Some(h.land_z));
        assert!(!down.entered_from_travel);
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::Land));
    }

    #[test]
    fn travel_and_glue_heights_are_independent() {
        let h = heights();
        let mut pen = PenController::new(PenState::Landed(GlueTarget::EdgeLift), h.edge_z, h);
        assert_eq!(pen.lift_for_travel(), Some(h.hop_z));
        assert_eq!(pen.state(), PenState::Hop);
        assert_eq!(pen.lift_for_travel(), None, "已经在 Hop 不重复抬");
        let r = pen.reach(GlueTarget::EdgeLift);
        assert_eq!(r.z, Some(h.edge_z), "空驶结束必须落回目标档");
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::EdgeLift));
        assert_eq!(
            pen.lift_for_travel(),
            Some(h.hop_z),
            "离开涂胶去空驶要回 Hop"
        );
    }
}
