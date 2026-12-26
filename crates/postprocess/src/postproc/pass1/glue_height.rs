//! **涂胶高度档与显式状态机**。
//!
//! 涂胶落笔档三档 + 换笔安全高度：
//! 1. 涂胶高度 `Land`：层顶 + 工具头 Z 偏移（不再叠加额外“涂胶 Z 微调”下压）；
//! 2. 边缘抬笔 `Edge`：涂胶高度 + 边缘抬笔高度（`glue_edge_lift`），只用于边缘带里该抬的段；
//! 3. 中间抬升 `Middle`：涂胶高度 + `glue_inter_model_lift_height`，
//!    供压模型涂胶、段间/跨模型空驶共用；
//! 4. 安全平飞 `Travel`：收笔/换笔/装笔使用的计算高度，状态机里只作为 `Travel/Hop` 之外的
//!    换笔安全高度，不参与涂胶目标选择。
//!
//! 分层：
//! 1. [`decide_target`]：纯函数。只看这一条移动的几何事实与开关，输出唯一目标档；
//! 2. [`PenController`]：显式状态机。只负责「从当前状态到目标状态要不要发一次 Z」。
//!
//! 优先级：真实压模型（非熨烫来源）> 边缘带（未被支撑免抬抵消）> 正常落笔。

use super::path_source::PathSource;

/// 涂胶目标档：低位、边缘抬笔、中间抬升（安全高度属于笔的 Travel 状态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GlueTarget {
    Land,
    Edge,
    Middle,
}

impl GlueTarget {
    /// 诊断 JSON / `;SupportEase` 注释里的稳定短名。
    pub(crate) fn label(self) -> &'static str {
        match self {
            GlueTarget::Land => "Land",
            GlueTarget::Edge => "Edge",
            GlueTarget::Middle => "Middle",
        }
    }
}

/// 决定目标档所需参数（与 IR 解耦，测试可直接构造）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HeightParams {
    /// 边缘带是否启用：`edge_lines > 0` 且有效高度 `edge_lift > 0`。
    pub edge_band_enabled: bool,
    /// 是否存在接触索引（仅接触区涂胶开启时为真）；关闭时没有压模型事实。
    pub model_lift_enabled: bool,
}

/// 一条路径移动的几何事实。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct MoveFacts {
    /// 是否是带非负 E 的涂胶移动（G1/G2/G3；Support ironing 的 E0 也算）。
    pub is_glue: bool,
    /// 几何上是否落在涂胶面边缘带内（未扣支撑免抬）。
    pub on_edge: bool,
    /// 下方支撑覆盖是否足够（含余量）→ 应免去边缘抬升。
    pub under_support_ok: bool,
    /// 胶线是否真正压着模型（收紧口径：实际重叠，不退让到旁边模型墙）。
    pub glue_over_model: bool,
    /// 空驶/跨越是否经过模型（较宽口径：同层、下层、旁边模型都算）。
    pub travel_over_model: bool,
    /// 这一条移动的路径来源；仅 `SupportIroning` 免除压模型抬升。
    pub source: PathSource,
}

/// **纯函数**：由几何事实与参数给出唯一目标档。
pub(crate) fn decide_target(facts: &MoveFacts, params: &HeightParams) -> GlueTarget {
    if !facts.is_glue {
        return GlueTarget::Land;
    }
    if params.model_lift_enabled && facts.glue_over_model && !facts.source.exempt_from_model_lift()
    {
        return GlueTarget::Middle;
    }
    if params.edge_band_enabled && facts.on_edge && !facts.under_support_ok {
        return GlueTarget::Edge;
    }
    GlueTarget::Land
}

/// 各档对应的喷嘴 Z（已含笔偏移，单位与 G-code 一致）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GlueHeights {
    /// 涂胶高度 = 支撑面层顶 + 工具头 Z 偏移。
    pub land_z: f64,
    /// 边缘抬笔 = 涂胶高度 + 边缘抬笔高度（`edge_lift`）。
    pub edge_z: f64,
    /// 中间抬升 = 涂胶高度 + `inter_model_lift_height`（与 Hop 数值相同，状态独立）。
    pub middle_z: f64,
    /// 换笔/装笔/收笔安全高度（现有计算，不参与涂胶目标选择）。
    pub travel_z: f64,
}

impl GlueHeights {
    pub(crate) fn target_z(&self, target: GlueTarget) -> f64 {
        match target {
            GlueTarget::Land => self.land_z,
            GlueTarget::Edge => self.edge_z,
            GlueTarget::Middle => self.middle_z,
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

    pub(crate) fn current_z(&self) -> f64 {
        self.z
    }

    /// 只在笔不在空驶高度时抬到 `Hop`（= `Middle`）；已经在 `Hop` 或 `Travel` 就不动。
    pub(crate) fn lift_for_travel(&mut self) -> Option<f64> {
        match self.state {
            PenState::Hop | PenState::Travel => None,
            PenState::Landed(_) => {
                self.state = PenState::Hop;
                if (self.z - self.heights.middle_z).abs() > Z_EPS {
                    self.z = self.heights.middle_z;
                    Some(self.heights.middle_z)
                } else {
                    None
                }
            }
        }
    }

    /// 强制进入段间空驶档 `Hop`（同高度也从其它状态改记为 Hop）。
    pub(crate) fn go_hop(&mut self) -> Option<f64> {
        self.state = PenState::Hop;
        if (self.z - self.heights.middle_z).abs() > Z_EPS {
            self.z = self.heights.middle_z;
            Some(self.heights.middle_z)
        } else {
            None
        }
    }

    /// **进入涂胶**：无条件切到 `Landed(target)`。
    ///
    /// 即使当前是 `Hop` 且数值相同，也把状态改为 `Landed(Middle)` 并返回
    /// `entered_from_travel = true`，调用方据此恢复涂胶速度；不允许沿用 Hop 状态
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
            model_lift_enabled: model,
        }
    }

    fn facts(on_edge: bool, under_ok: bool, glue_over_model: bool) -> MoveFacts {
        MoveFacts {
            is_glue: true,
            on_edge,
            under_support_ok: under_ok,
            glue_over_model,
            travel_over_model: false,
            source: PathSource::Other,
        }
    }

    fn heights() -> GlueHeights {
        GlueHeights {
            land_z: 5.55,
            edge_z: 6.55,
            middle_z: 7.55,
            travel_z: 11.55,
        }
    }

    #[test]
    fn decision_table_is_mechanical() {
        let p = params(true, true);
        let cases = [
            (false, false, false, GlueTarget::Land),
            (false, false, true, GlueTarget::Middle),
            (true, false, false, GlueTarget::Edge),
            (true, false, true, GlueTarget::Middle),
            (true, true, false, GlueTarget::Land),
            (true, true, true, GlueTarget::Middle),
            (false, true, false, GlueTarget::Land),
            (false, true, true, GlueTarget::Middle),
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
    fn edge_target_uses_independent_edge_z() {
        let h = heights();
        assert_eq!(h.target_z(GlueTarget::Land), h.land_z);
        assert_eq!(h.target_z(GlueTarget::Edge), h.edge_z);
        assert_eq!(h.target_z(GlueTarget::Middle), h.middle_z);
        let mut pen = PenController::new(PenState::Landed(GlueTarget::Land), h.land_z, h);
        let up = pen.reach(GlueTarget::Edge);
        assert_eq!(up.z, Some(h.edge_z), "边缘档抬到独立高度");
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::Edge));
        assert_eq!(
            pen.lift_for_travel(),
            Some(h.middle_z),
            "离开边缘档进 Hop 仍回中间抬升高度"
        );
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
                GlueTarget::Middle,
                "非熨烫来源仍须保留压模型保护: {source:?}"
            );
        }

        let mut ironing = facts(false, false, true);
        ironing.source = PathSource::SupportIroning;
        assert_eq!(
            decide_target(&ironing, &p),
            GlueTarget::Land,
            "Support ironing 来源免除压模型档"
        );

        /* 熨烫豁免只针对压模型，不能顺带取消边缘抬升/支撑免抬。 */
        let mut ironing_edge = facts(true, false, true);
        ironing_edge.source = PathSource::SupportIroning;
        assert_eq!(
            decide_target(&ironing_edge, &p),
            GlueTarget::Edge,
            "熨烫贴边仍按边缘带到 Edge"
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
                GlueTarget::Middle,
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
            "边缘带关闭只取消边缘抬升"
        );
        assert_eq!(
            decide_target(&facts(false, false, true), &p),
            GlueTarget::Middle,
            "边缘带关闭不能关闭模型压模型抬升"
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
            GlueTarget::Edge,
            "边缘带 target 为独立 Edge 档"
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
        assert_eq!(pen.go_hop(), Some(h.middle_z));
        assert_eq!(pen.state(), PenState::Hop);

        /* Hop 与 Middle 数值相同：仍必须按状态切换并恢复涂胶速度 */
        let r = pen.reach(GlueTarget::Middle);
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::Middle));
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
        let mut pen = PenController::new(PenState::Landed(GlueTarget::Middle), h.middle_z, h);
        assert_eq!(
            pen.lift_for_travel(),
            None,
            "已在 Middle（Hop 同高）不重复抬"
        );
        assert_eq!(pen.state(), PenState::Hop);
        let r = pen.reach(GlueTarget::Middle);
        assert_eq!(r.z, None);
        assert_eq!(pen.state(), PenState::Landed(GlueTarget::Middle));
        assert_eq!(
            pen.lift_for_travel(),
            None,
            "离开 Middle 涂胶回 Hop 数值相同、不重复发 Z"
        );
    }
}
