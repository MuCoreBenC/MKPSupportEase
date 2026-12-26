//! 路径角色：**"这一行是什么"的唯一事实**。
//!
//! 偏移、边界检查、错误 subject、界面要不要画笔尖层，全部从这里的 [`PathFact`] 派生。
//! 调用点只允许声明"来源 + 意图"（[`PathOrigin`] / [`PathHint`]），不许再用
//! `contains('E')`、所在文件名、函数名等隐式条件自己判断。
//!
//! [`OffsetMode`] 回答"怎么算偏移"（数字换算），本模块回答"这是什么行"（业务身份），
//! 两者职责分开；把身份塞进模式会让同一模式下的模型行和涂胶行再次混掉。

use crate::diag::BoundarySubject;
use crate::gcode::OffsetMode;

/// 一行的业务身份。穷举，新增角色必须在这里落一条并补矩阵测试。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineRole {
    /// 原文模型挤出：早检按喷嘴坐标判，逐行入口不再拿笔偏移判它。
    ModelStroke,
    /// 原文模型空走 / 从模型行推算的笔尖定位点：不判边界。
    ModelTravel,
    /// 真正落笔的涂胶笔画（含校准描线、热床预涂胶描线、塔上落笔动作）。
    /// 即使生成器把 E 剥掉了也仍是笔画，必须判边界。
    GlueStroke,
    /// 涂胶块里的回位 / 段间跳转空走：加笔偏移用于定位，但不判边界。
    GlueTravel,
    /// 塔块 / 喷嘴动作：按塔偏移计算，不判模型边界。
    TowerMove,
    /// 机器起手 / 结束段：不是模型也不是涂胶路径。
    MachineMove,
}

/// 这一行从哪来。与角色正交，供上层知道事实的出处。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathOrigin {
    Source,
    Pass1Glue,
    Pass2Tower,
    Calibration,
    BedGlue,
    MachineBlock,
}

/// 调用点声明的意图。分类器据此 + 来源得出 [`LineRole`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathHint {
    /// 这一行真的落笔 / 挤出。
    Stroke,
    /// 回位、段间跳转、纯定位。
    Travel,
    /// 机器动作。
    Machine,
}

/// 路径事实：角色 + 来源。上层只消费它，不重新推断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathFact {
    pub role: LineRole,
    pub origin: PathOrigin,
}

impl PathFact {
    pub const fn new(role: LineRole, origin: PathOrigin) -> Self {
        Self { role, origin }
    }

    pub const fn model_stroke() -> Self {
        Self::new(LineRole::ModelStroke, PathOrigin::Source)
    }

    pub const fn model_travel() -> Self {
        Self::new(LineRole::ModelTravel, PathOrigin::Source)
    }

    pub const fn glue_stroke(origin: PathOrigin) -> Self {
        Self::new(LineRole::GlueStroke, origin)
    }

    pub const fn glue_travel(origin: PathOrigin) -> Self {
        Self::new(LineRole::GlueTravel, origin)
    }

    pub const fn tower_move() -> Self {
        Self::new(LineRole::TowerMove, PathOrigin::Pass2Tower)
    }

    pub const fn machine_move() -> Self {
        Self::new(LineRole::MachineMove, PathOrigin::MachineBlock)
    }

    /// 这一行是否要判边界。**唯一的判据**：角色是落笔涂胶，且模式会写坐标。
    pub const fn checks_boundary(self, mode: OffsetMode) -> bool {
        matches!(self.role, LineRole::GlueStroke)
            && matches!(mode, OffsetMode::Normal | OffsetMode::Calibration)
    }

    /// 越界错误带出去的 subject。**唯一的判据**：同 [`Self::checks_boundary`]，
    /// 这样"带 pen 的那一层"和"真正判了边界的角色"永远是一件事。
    pub const fn boundary_subject(self, mode: OffsetMode) -> Option<BoundarySubject> {
        if self.checks_boundary(mode) {
            Some(BoundarySubject::Glue)
        } else if matches!(self.role, LineRole::ModelStroke) {
            Some(BoundarySubject::Model)
        } else {
            None
        }
    }

    /// 这一行是不是落笔动作。供几何/报告层判断"有没有涂胶路径"时使用。
    pub const fn is_stroke(self) -> bool {
        matches!(self.role, LineRole::ModelStroke | LineRole::GlueStroke)
    }
}

/// 唯一分类器：来源 + 意图 + 行内容 ⇒ 角色。
///
/// E 只用作**原文模型行**的辅助信号（挤出 vs 空走）；涂胶 / 校准 / 热床的行
/// 由调用点声明的意图决定 —— 它们的 E 经常在调用前就被剥掉了。
pub fn classify_path(line: &str, origin: PathOrigin, hint: PathHint) -> PathFact {
    let role = match (origin, hint) {
        (PathOrigin::MachineBlock, _) | (_, PathHint::Machine) => LineRole::MachineMove,
        (PathOrigin::Source, PathHint::Stroke) if crate::gcode::has_e_param(line) => {
            LineRole::ModelStroke
        }
        (PathOrigin::Source, _) => LineRole::ModelTravel,
        (PathOrigin::Pass2Tower, PathHint::Stroke) => LineRole::GlueStroke,
        (PathOrigin::Pass2Tower, _) => LineRole::TowerMove,
        (_, PathHint::Stroke) => LineRole::GlueStroke,
        (_, _) => LineRole::GlueTravel,
    };
    PathFact::new(role, origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_stroke_needs_e_but_travel_does_not() {
        assert_eq!(
            classify_path("G1 X10 Y10 E.05", PathOrigin::Source, PathHint::Stroke).role,
            LineRole::ModelStroke
        );
        assert_eq!(
            classify_path("G1 X10 Y10 F42000", PathOrigin::Source, PathHint::Stroke).role,
            LineRole::ModelTravel
        );
        assert_eq!(
            classify_path("G1 X10 Y10 E.05", PathOrigin::Source, PathHint::Travel).role,
            LineRole::ModelTravel
        );
    }

    #[test]
    fn pen_strokes_keep_their_role_without_e() {
        /* E 在调用前被剥掉是常态：角色由意图决定，不能靠整行 contains('E') */
        for origin in [
            PathOrigin::Pass1Glue,
            PathOrigin::Calibration,
            PathOrigin::BedGlue,
            PathOrigin::Pass2Tower,
        ] {
            assert_eq!(
                classify_path("G1 X10 Y10", origin, PathHint::Stroke).role,
                LineRole::GlueStroke,
                "{origin:?} 的无 E 落笔必须是笔画"
            );
            assert!(
                classify_path("G1 X10 Y10", origin, PathHint::Travel).role != LineRole::GlueStroke,
                "{origin:?} 的空走不能当笔画"
            );
        }
    }

    #[test]
    fn machine_hint_wins_over_origin() {
        for origin in [
            PathOrigin::Source,
            PathOrigin::Pass1Glue,
            PathOrigin::Pass2Tower,
            PathOrigin::Calibration,
            PathOrigin::BedGlue,
            PathOrigin::MachineBlock,
        ] {
            assert_eq!(
                classify_path("G1 X10 Y10 E.05", origin, PathHint::Machine).role,
                LineRole::MachineMove
            );
        }
    }

    #[test]
    fn boundary_and_subject_come_from_the_same_fact() {
        for mode in [
            OffsetMode::Normal,
            OffsetMode::Calibration,
            OffsetMode::Tower,
            OffsetMode::Ironing,
        ] {
            for role in [
                LineRole::ModelStroke,
                LineRole::ModelTravel,
                LineRole::GlueStroke,
                LineRole::GlueTravel,
                LineRole::TowerMove,
                LineRole::MachineMove,
            ] {
                let fact = PathFact::new(role, PathOrigin::Source);
                let checks = fact.checks_boundary(mode);
                let subject = fact.boundary_subject(mode);
                assert_eq!(
                    checks,
                    role == LineRole::GlueStroke
                        && matches!(mode, OffsetMode::Normal | OffsetMode::Calibration),
                    "{role:?} / {mode:?}"
                );
                assert_eq!(
                    subject == Some(BoundarySubject::Glue),
                    checks,
                    "带 pen 的 subject 必须恰好等于判边界的角色：{role:?} / {mode:?}"
                );
            }
        }
    }
}
