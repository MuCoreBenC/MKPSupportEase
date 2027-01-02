//! 塔上擦嘴移动与换笔补料：普通模型换笔（pass2 `handle_prepare_next_tower`）与
//! 中途插入的一次性校准（`calibration.rs`）共用同一份 —— 条数、坐标、伪随机次序、
//! 补料（`mkp_extrude` / `mkp_extrude_spread`）口径完全一致。

use crate::diag::PostprocError;
use crate::gcode::{OffsetMode, format_e, format_float, format_speed, format_z, get_pseudo_random};
use crate::ir::Ir;
use crate::postproc::offset::process_gcode_offset;
use crate::postproc::pass1::{MM_PER_MINUTE, custom_unmount_gcode_has_extrude};
use crate::postproc::path_role::PathFact;
use crate::postproc::tower::{self, TowerBBox};

/// 走到塔上擦嘴起点的定位行：`G1 X20 Y10.19` 叠上塔位偏移（同普通模型换笔块尾那句）。
/// `z_check` 只用于边界检查口径，输出里不带 Z。
pub(crate) fn tower_entry_line(
    ir: &Ir,
    tower_bbox: &TowerBBox,
    z_check: f64,
) -> Result<String, PostprocError> {
    process_gcode_offset(
        "G1 X20 Y10.19",
        PathFact::tower_move(),
        ir.wiping.wiper_x - tower_bbox.min_x,
        ir.wiping.wiper_y - tower_bbox.min_y,
        z_check,
        OffsetMode::Normal,
        ir,
    )
}

fn move_line(ir: &Ir, code: &str, x_off: f64, y_off: f64) -> Result<String, PostprocError> {
    process_gcode_offset(
        code,
        PathFact::tower_move(),
        x_off,
        y_off,
        0.0,
        OffsetMode::Normal,
        ir,
    )
}

/// 擦嘴移动（不含补料）：`WIPE_CENTER` / `WIPE_ALT` / 伪随机位。PLA 9 条、其它 5 条。
/// 伪随机数两次取值（`variable_wipe_code`、末条 `G1 X20 Y1?`）次序与旧实现一致。
pub(crate) fn tower_wipe_moves(
    ir: &Ir,
    x_off: f64,
    y_off: f64,
    rotation: u8,
) -> Result<Vec<String>, PostprocError> {
    fn rotated_code(x: f64, y: f64, rotation: u8) -> String {
        let (rx, ry) = tower::rotate_local_point(x, y, rotation);
        format!("G1 X{} Y{}", format_float(rx), format_float(ry))
    }
    let var_y = format!("2{}", get_pseudo_random())
        .parse::<f64>()
        .unwrap_or(20.0);
    let variable_wipe_code = rotated_code(tower::WIPE_VAR_X, var_y, rotation);
    let center_code = rotated_code(
        tower::WIPE_CENTER_X,
        tower::WIPE_CENTER_Y,
        rotation,
    );
    let alt_code = rotated_code(tower::WIPE_ALT_X, tower::WIPE_ALT_Y, rotation);
    let final_y = format!("1{}", get_pseudo_random())
        .parse::<f64>()
        .unwrap_or(10.0);
    let final_code = rotated_code(tower::WIPE_FINAL_X, final_y, rotation);
    let mut moves: Vec<String> = Vec::new();
    if ir.filament.filament_type == "PLA" {
        moves.push(move_line(ir, &variable_wipe_code, x_off, y_off)?);
        moves.push(move_line(ir, &center_code, x_off, y_off)?);
        moves.push(move_line(ir, &variable_wipe_code, x_off, y_off)?);
        moves.push(move_line(ir, &center_code, x_off, y_off)?);
    }
    moves.push(move_line(ir, &variable_wipe_code, x_off, y_off)?);
    moves.push(move_line(ir, &center_code, x_off, y_off)?);
    moves.push(move_line(ir, &variable_wipe_code, x_off, y_off)?);
    moves.push(move_line(ir, &alt_code, x_off, y_off)?);
    moves.push(move_line(ir, &final_code, x_off, y_off)?);
    Ok(moves)
}

/// 把回填量摊到几条擦料移动上：每条挂一小段 E，余数落在最后一条。
///
/// 相对 E，合计必须精确等于 `total`（差一点就是欠料或多料），所以**按 1e-5 的整数**
/// 分：前 n−1 条各拿商，最后一条收下全部余数。不走浮点减法 ——
/// `5.5 − 4×1.1` 会落成 `1.0999999999999996`，那个数会原样进 G-code。
pub(crate) fn spread_extrude(moves: &mut [String], total: f64) {
    let n = moves.len() as i64;
    if n == 0 || total <= 0.0 {
        return;
    }
    let units = (total * 100_000.0).round() as i64;
    let unit = units / n;
    let mut assigned = 0i64;
    for (i, line) in moves.iter_mut().enumerate() {
        let e = if i as i64 + 1 == n {
            units - assigned
        } else {
            unit
        };
        assigned += e;
        line.push_str(&format!(" E{}", format_e(e as f64 / 100_000.0)));
    }
}

/// 塔上擦嘴段（`;Prepare for next tower` 之后的全部动作，拆成几段给压缩塔插 feature 行）：
/// - `entry`：`G1 F{塔内空走}`、`G1 Z{擦嘴落点}`
/// - `spread_head`：回填摊到移动上时那句 `G1 F{回填速度}`（否则为空）
/// - `moves`：擦嘴移动（`spread` 时已挂上 E）
/// - `refill`：换笔后的单笔补料（`pen_change` 且未摊料时；否则为空）
/// - `exit`：`G1 F{空走速度}` 收尾
pub(crate) struct TowerWipe {
    pub entry: Vec<String>,
    pub spread_head: Vec<String>,
    pub moves: Vec<String>,
    pub refill: Vec<String>,
    pub exit: Vec<String>,
}

impl TowerWipe {
    /// `nominal_tower_height`：擦嘴落在塔的哪一层顶（普通模型 = `ctx.nominal_tower_height`，
    /// 校准件 = 插入点前最后一层塔顶 = `prev_z`）。
    /// `pen_change`：是不是换笔之后（决定要不要补 `mkp_extrude`）。
    pub(crate) fn build(
        ir: &Ir,
        tower_bbox: &TowerBBox,
        nominal_tower_height: f64,
        pen_change: bool,
    ) -> Result<Self, PostprocError> {
        Self::build_rotated(ir, tower_bbox, nominal_tower_height, pen_change, 0)
    }

    pub(crate) fn build_rotated(
        ir: &Ir,
        tower_bbox: &TowerBBox,
        nominal_tower_height: f64,
        pen_change: bool,
        rotation: u8,
    ) -> Result<Self, PostprocError> {
        let x_off = ir.wiping.wiper_x - tower_bbox.min_x;
        let y_off = ir.wiping.wiper_y - tower_bbox.min_y;
        let entry = vec![
            format!(
                "G1 F{}",
                format_speed(ir.tower.travel_speed * MM_PER_MINUTE)
            ),
            format!("G1 Z{}", format_z(nominal_tower_height)),
        ];
        let mut moves = tower_wipe_moves(ir, x_off, y_off, rotation)?;
        /* 回填分摊：把这一笔摊到上面几条擦料移动里，边上边走料，不在原地挤成一团。
         * 模板自带 E、或量不是正数、或没有移动可挂时，退回单行那一档。 */
        let spread = pen_change
            && !custom_unmount_gcode_has_extrude(ir)
            && ir.gcode.mkp_extrude_spread
            && ir.gcode.mkp_extrude > 0.0
            && moves.len() > 1;
        let mut spread_head: Vec<String> = Vec::new();
        if spread {
            spread_head.push(format!(
                "G1 F{}",
                format_speed(ir.gcode.mkp_extrude_speed * MM_PER_MINUTE)
            ));
            spread_extrude(&mut moves, ir.gcode.mkp_extrude);
        }
        let mut refill: Vec<String> = Vec::new();
        if pen_change && !custom_unmount_gcode_has_extrude(ir) && !spread {
            refill.push(format!(
                "G1 E{} F{}",
                format_e(ir.gcode.mkp_extrude),
                format_speed(ir.gcode.mkp_extrude_speed * MM_PER_MINUTE)
            ));
        }
        let exit = vec![format!(
            "G1 F{}",
            format_speed(ir.machine.travel_speed * MM_PER_MINUTE)
        )];
        Ok(Self {
            entry,
            spread_head,
            moves,
            refill,
            exit,
        })
    }

    /// 无擦嘴版本：保留入口速度与下探 Z、出口速度，跳过擦嘴移动与回填分摊；
    /// 换笔后仍需要单笔补料（`mkp_extrude`），除非自定义卸笔 G-code 自己带挤出。
    pub(crate) fn build_without_wipe(
        ir: &Ir,
        tower_bbox: &TowerBBox,
        nominal_tower_height: f64,
        pen_change: bool,
    ) -> Result<Self, PostprocError> {
        let _ = tower_bbox;
        let entry = vec![
            format!(
                "G1 F{}",
                format_speed(ir.tower.travel_speed * MM_PER_MINUTE)
            ),
            format!("G1 Z{}", format_z(nominal_tower_height)),
        ];
        let mut refill: Vec<String> = Vec::new();
        if pen_change && !custom_unmount_gcode_has_extrude(ir) {
            refill.push(format!(
                "G1 E{} F{}",
                format_e(ir.gcode.mkp_extrude),
                format_speed(ir.gcode.mkp_extrude_speed * MM_PER_MINUTE)
            ));
        }
        let exit = vec![format!(
            "G1 F{}",
            format_speed(ir.machine.travel_speed * MM_PER_MINUTE)
        )];
        Ok(Self {
            entry,
            spread_head: Vec::new(),
            moves: Vec::new(),
            refill,
            exit,
        })
    }

    /// 摊平后的完整序列（校准件用：没有压缩塔那种 feature 插入）。
    pub(crate) fn into_lines(self) -> Vec<String> {
        let mut out = self.entry;
        out.extend(self.spread_head);
        out.extend(self.moves);
        out.extend(self.refill);
        out.extend(self.exit);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 分摊：每条挂一段 E，合计精确等于总量 —— 相对 E，差一点就是欠料或多料。
    #[test]
    fn spread_extrude_keeps_the_total_exact() {
        let mut moves: Vec<String> = (0..5).map(|i| format!("G1 X{i} Y{i}")).collect();
        spread_extrude(&mut moves, 6.5);
        assert_eq!(moves.len(), 5, "分摊不许增删移动");
        assert!(
            moves.iter().all(|l| l.ends_with(" E1.3")),
            "6.5 摊 5 条正好每条 1.3，不许带浮点尾巴：{moves:?}"
        );
        let total: f64 = moves
            .iter()
            .map(|l| {
                l.split_whitespace()
                    .find_map(|t| t.strip_prefix('E'))
                    .and_then(|v| v.parse::<f64>().ok())
                    .expect("每条都该带 E")
            })
            .sum();
        assert!((total - 6.5).abs() < 1e-9, "合计必须精确：{total}");
        assert!(
            moves[0].starts_with("G1 X0 Y0 E"),
            "E 挂在原句尾：{}",
            moves[0]
        );
        assert!(
            moves.iter().all(|l| !l.contains("F")),
            "分摊不碰进给，速度跟着擦料移动走"
        );
    }

    /// 量不是正数、或没有移动可挂：一句都不许改（关掉那一档就是这样）。
    #[test]
    fn spread_extrude_leaves_moves_alone_when_nothing_to_spread() {
        let mut moves = vec!["G1 X1 Y1".to_string()];
        spread_extrude(&mut moves, 0.0);
        assert_eq!(moves, vec!["G1 X1 Y1".to_string()]);

        let mut empty: Vec<String> = Vec::new();
        spread_extrude(&mut empty, 6.5);
        assert!(empty.is_empty());
    }

    /// 除不尽时余数全给最后一条：前几条同额，最后一条收尾，合计仍然一分不差。
    #[test]
    fn spread_extrude_gives_the_remainder_to_the_last_move() {
        let mut moves: Vec<String> = (0..3).map(|i| format!("G1 X{i} Y{i}")).collect();
        spread_extrude(&mut moves, 5.5);
        assert_eq!(moves[0], "G1 X0 Y0 E1.83333");
        assert_eq!(moves[1], "G1 X1 Y1 E1.83333");
        assert_eq!(moves[2], "G1 X2 Y2 E1.83334", "余数收在最后一条");
    }
}
