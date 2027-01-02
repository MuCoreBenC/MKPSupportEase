//! 从来源仓库 `crates/ir/src/build.rs`（1,186 行）里**只摘两个函数**。
//!
//! **没搬的是什么**：那 1,186 行里约 1,130 行是 `TomlConfig → Ir` 的映射
//! （`build()` 从 :44 到 :354，加 `new_default_ir()` 等辅助）。它的唯一输入类型是
//! `mkp_preset::TomlConfig` —— 本项目**不要预设文件**，所以那段连同整个 `preset` crate
//! 一起消失。配置从此直接反序列化成 [`crate::ir::Ir`]（spec doc.md §4 方案 C）。
//!
//! **搬进来的两个是 postproc 对 ir 的全部函数依赖**（实测 grep：postproc 只用
//! `Ir` 类型 + 这两个函数，共 3 样）：
//! - [`fill_defaults`]（来源 build.rs:359-382，24 行）
//! - [`num_strip`]（来源 build.rs:915-944，30 行）
//!
//! 两个函数的**函数体逐字未改**。改的只有文档注释里的行号引用。

use crate::ir::Ir;

/// `FillDefaults`（Go build.go:526）：`build()` 刻意**不含** FillDefaults ——
/// 它要在 G-code 元数据提取之后同一时机调用（保持与既有口径 `ConfigToParams` 的等价边界）。
///
/// 本项目里没有 `build()` 了，所以这条时序约束变成：**配置反序列化之后、pass1 之前**
/// 由 pipeline 的 config 步调用一次。调用点还有一个在
/// `postproc::calibration::insert_calibration_gcode` 首行（来源仓库同样如此）。
///
/// 一共 8 条规则，逐条核对过：6 个「== 0.0 才填」的零值兜底、1 个 tree_support 强制、
/// 1 个**无条件**覆写 `filament.slicer`。最后那条不是兜底 —— 它无论原值是什么都会被冲掉。
pub fn fill_defaults(ir: &mut Ir) {
    if ir.machine.travel_speed == 0.0 {
        ir.machine.travel_speed = 150.0;
    }
    if ir.machine.nozzle_diameter == 0.0 {
        ir.machine.nozzle_diameter = 0.4;
    }
    if ir.machine.first_layer_height == 0.0 {
        ir.machine.first_layer_height = 0.2;
    }
    if ir.machine.typical_layer_height == 0.0 {
        ir.machine.typical_layer_height = 0.2;
    }
    if ir.machine.retract_length == 0.0 {
        ir.machine.retract_length = 0.4;
    }
    if ir.machine.wall_print_speed == 0.0 {
        ir.machine.wall_print_speed = 60.0;
    }
    if ir.machine.tree_support && ir.wiping.support_extrusion_multiplier != 1.27 {
        ir.wiping.support_extrusion_multiplier = 1.27;
    }
    /* 擦料塔挤出倍率是本轮接上的（此前声明了没人读）。它乘在层高折算之上，
    所以 0 会把整座塔的料乘成 0 —— 0 在这里只有「没配」一种含义，按 1.0 处理。
    注册表下界是 0.1，真正想调小写 0.1 就行。 */
    if ir.wiping.tower_extrude_ratio <= 0.0 {
        ir.wiping.tower_extrude_ratio = 1.0;
    }
    /* 离塔回抽速度：0 = 没配，按 80mm/s（= 原来的 F4800）处理。 */
    if ir.tower.leave_wipe_speed <= 0.0 {
        ir.tower.leave_wipe_speed = 80.0;
    }
    /* 回抽 / 回填的两格（2026-11-13）：0 = 没配，用默认 25 mm/s（原来那句硬编码 F1500）。
     * 位置空串同理按 `model` 处理；认不出的值由 `build` 在更早一步报错，这里不兜底。 */
    if ir.gcode.mkp_retract_speed <= 0.0 {
        ir.gcode.mkp_retract_speed = crate::ir::types::DEFAULT_E_SPEED_MM_PER_S;
    }
    if ir.gcode.mkp_extrude_speed <= 0.0 {
        ir.gcode.mkp_extrude_speed = crate::ir::types::DEFAULT_E_SPEED_MM_PER_S;
    }
    if ir.gcode.mkp_retract_at.is_empty() {
        ir.gcode.mkp_retract_at = "model".to_string();
    }
    if ir.tower.tower_style.is_empty() {
        ir.tower.tower_style = "cross".to_string();
    }
    /* 无稀疏层小阳台/擦料线新参数：0 的速度/宽度/线距/倍率只可能是「没配」，
     * 按各自默认值处理；长度与回抽量的 0 是合法取值，不在这里改。 */
    if ir.tower.no_sparse_support_balcony_speed <= 0.0 {
        ir.tower.no_sparse_support_balcony_speed = 30.0;
    }
    if ir.tower.no_sparse_support_wipe_speed <= 0.0 {
        ir.tower.no_sparse_support_wipe_speed = 30.0;
    }
    if ir.tower.no_sparse_support_wipe_shape.is_empty() {
        ir.tower.no_sparse_support_wipe_shape = "i".to_string();
    }
    if ir.tower.no_sparse_support_wipe_width <= 0.0 {
        ir.tower.no_sparse_support_wipe_width = 1.6;
    }
    if ir.tower.no_sparse_support_line_spacing <= 0.0 {
        ir.tower.no_sparse_support_line_spacing = 0.38;
    }
    if ir.tower.no_sparse_support_extrude_scale <= 0.0 {
        ir.tower.no_sparse_support_extrude_scale = 1.0;
    }
    if ir.tower.no_sparse_support_skip_retract_mode.is_empty() {
        ir.tower.no_sparse_support_skip_retract_mode = "follow".to_string();
    }
    // 旧 IR 可能存了正数回抽量；统一成负值语义（0 仍为不回抽）。
    if ir.tower.no_sparse_support_skip_retract > 0.0 {
        ir.tower.no_sparse_support_skip_retract = -ir.tower.no_sparse_support_skip_retract;
    }
    ir.filament.slicer = "BambuStudio".to_string();
}

/// NumStrip：从字符串提取全部数字（可负、可小数；孤立 `-` / `.` 不算）。
///
/// pub 的理由（来源仓库原话）：原口径 `ir.NumStrip` 是导出符号，pass1 的元数据扫描直接
/// 调它（`pass1.go:215` 等 12 处）。本项目里消费方是 `postproc::pass1` 与 `postproc::pass2`。
pub fn num_strip(line: &str) -> Vec<f64> {
    let mut result = Vec::with_capacity(8);
    let mut buf = String::with_capacity(64);
    let mut has_dot = false;
    fn flush(buf: &mut String, has_dot: &mut bool, out: &mut Vec<f64>) {
        if !buf.is_empty()
            && buf.as_str() != "-"
            && buf.as_str() != "."
            && let Ok(v) = buf.parse::<f64>()
        {
            out.push(v);
        }
        buf.clear();
        *has_dot = false;
    }
    for c in line.bytes() {
        if c == b'-' && buf.is_empty() {
            buf.push('-');
        } else if c.is_ascii_digit() {
            buf.push(c as char);
        } else if c == b'.' && !has_dot && !buf.is_empty() {
            buf.push('.');
            has_dot = true;
        } else {
            flush(&mut buf, &mut has_dot, &mut result);
        }
    }
    flush(&mut buf, &mut has_dot, &mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 6 条零值兜底：**只在原值为 0.0 时**生效，非零值不许被冲掉。
    ///
    /// 为什么这条判据值得存在（而其余搬家代码不逐个加测）：这两个函数是**手工从 1,186 行里
    /// 摘出来的**，摘漏一条 `if` 或把 `==` 抄成 `!=` 不会有任何编译错误，而 G1/G2 用的
    /// fixture 里这些字段全是非零值 ⇒ 字节判据**盖不住零值分支**。
    #[test]
    fn zero_valued_machine_fields_get_defaults() {
        let mut ir = Ir::default();
        fill_defaults(&mut ir);
        assert_eq!(ir.machine.travel_speed, 150.0);
        assert_eq!(ir.machine.nozzle_diameter, 0.4);
        assert_eq!(ir.machine.first_layer_height, 0.2);
        assert_eq!(ir.machine.typical_layer_height, 0.2);
        assert_eq!(ir.machine.retract_length, 0.4);
        assert_eq!(ir.machine.wall_print_speed, 60.0);
    }

    /// 擦料塔挤出倍率：0 只可能是「没配」，按 1.0 处理 —— 它乘在层高折算之上，
    /// 留在 0 会把整座塔的料乘成 0。
    #[test]
    fn zero_tower_extrude_ratio_falls_back_to_one() {
        let mut ir = Ir::default();
        fill_defaults(&mut ir);
        assert_eq!(ir.wiping.tower_extrude_ratio, 1.0);

        let mut ir = Ir::default();
        ir.wiping.tower_extrude_ratio = 0.9;
        fill_defaults(&mut ir);
        assert_eq!(ir.wiping.tower_extrude_ratio, 0.9, "非零值不许被冲掉");
    }

    /// 反向：非零值必须原样保留（证明上面那条不是「无条件写死」）。
    #[test]
    fn nonzero_machine_fields_are_preserved() {
        let mut ir = Ir::default();
        ir.machine.travel_speed = 111.0;
        ir.machine.nozzle_diameter = 0.6;
        ir.machine.first_layer_height = 0.3;
        ir.machine.typical_layer_height = 0.15;
        ir.machine.retract_length = 0.8;
        ir.machine.wall_print_speed = 42.0;
        fill_defaults(&mut ir);
        assert_eq!(ir.machine.travel_speed, 111.0);
        assert_eq!(ir.machine.nozzle_diameter, 0.6);
        assert_eq!(ir.machine.first_layer_height, 0.3);
        assert_eq!(ir.machine.typical_layer_height, 0.15);
        assert_eq!(ir.machine.retract_length, 0.8);
        assert_eq!(ir.machine.wall_print_speed, 42.0);
    }

    /// 第 7 条：tree_support 为真时**强制** 1.27，用户填的值会被冲掉。
    #[test]
    fn tree_support_forces_support_extrusion_multiplier() {
        let mut ir = Ir::default();
        ir.machine.tree_support = true;
        ir.wiping.support_extrusion_multiplier = 1.0;
        fill_defaults(&mut ir);
        assert_eq!(ir.wiping.support_extrusion_multiplier, 1.27);
    }

    /// 第 7 条的反向：tree_support 为假时不碰这个字段。
    #[test]
    fn without_tree_support_multiplier_is_untouched() {
        let mut ir = Ir::default();
        ir.machine.tree_support = false;
        ir.wiping.support_extrusion_multiplier = 1.0;
        fill_defaults(&mut ir);
        assert_eq!(ir.wiping.support_extrusion_multiplier, 1.0);
    }

    /// 第 8 条：`slicer` 是**无条件**覆写，不是兜底 —— 这个区别写在这里，
    /// 因为它是唯一一条「用户在配置里填了也没用」的规则。
    #[test]
    fn slicer_is_overwritten_unconditionally() {
        let mut ir = Ir::default();
        ir.filament.slicer = "OrcaSlicer".to_string();
        fill_defaults(&mut ir);
        assert_eq!(ir.filament.slicer, "BambuStudio");
    }

    /// `num_strip`：负数、小数、孤立 `-` / `.` 不算。
    #[test]
    fn num_strip_extracts_signed_and_fractional_numbers() {
        assert_eq!(num_strip("G1 X12.5 Y-3 E0.04"), vec![1.0, 12.5, -3.0, 0.04]);
    }

    /// `num_strip`：没有数字就给空向量，不 panic。
    #[test]
    fn num_strip_on_bare_punctuation_is_empty() {
        assert_eq!(num_strip("- . -. ;"), Vec::<f64>::new());
    }
}
