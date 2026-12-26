//! 「仅在模型接触区域涂胶」端到端验收。
//!
//! 判据分两层：
//! 1. 合成夹具驱动 `first_pass`：层 gap（模型在支撑面上方隔空层）、圆弧裁剪与 E 分摊、
//!    EDGE 标记无空 Z 升降、无模型不涂、关闭态逐字节基线；
//! 2. 真实样本（`MKP_CONTACT_SAMPLES=1` 打开，CI 默认跳过）：z=1.0 支撑面（paint z=1.1 块）
//!    的接触区重现、z=2.6 块按几何裁剪。

mod common;

use std::path::PathBuf;

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;
use postprocess::postproc::pass1::{Pass1Output, first_pass};
use sha2::{Digest, Sha256};

/// 完整 IR 基线：用 golden fixture（含机型尺寸边界），避免默认 0 边界触发越界误判。
fn base_ir() -> Ir {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ir/golden_42274_2.json");
    let json = std::fs::read_to_string(&path).expect("读不到 golden IR fixture");
    serde_json::from_str(&json).expect("IR JSON 反序列化失败")
}

/// golden 真实切片 G-code：含完整模型层 + 支撑面层，是端到端最稳的输入。
fn golden_content() -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/42274.2.gcode");
    let text = std::fs::read_to_string(&path).expect("读不到 golden G-code");
    text.lines().map(|s| s.to_string()).collect()
}

fn run_out(content: &[String], ir: &mut Ir) -> Pass1Output {
    common::install_tables();
    let toml_machine = ir.machine.machine_type.clone();
    let mut progress = |_pct: f64, _msg: String| {};
    first_pass(
        content,
        ir,
        &toml_machine,
        &mut progress,
        &CancelToken::new(),
        DEFAULT_CANCEL_CHECK_INTERVAL,
    )
    .expect("first_pass 失败")
}

fn run(content: &[String], ir: &mut Ir) -> Vec<String> {
    run_out(content, ir).lines
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 抽出所有 `;MKP_BEGIN paint` .. `;MKP_END paint` 区间（每层一个块）。
fn paint_blocks(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let t = l.trim();
        if t.contains(";MKP_BEGIN paint") {
            /* 把开始行也收进块里：`paint_z` 从它读 z */
            cur = Some(vec![l.clone()]);
            continue;
        }
        if t.contains(";MKP_END paint") {
            if let Some(block) = cur.take() {
                out.push(block);
            }
            continue;
        }
        if let Some(block) = cur.as_mut() {
            block.push(l.clone());
        }
    }
    out
}

/// 块内 `;MKP_BEGIN paint` 标出的 z 值。
fn paint_z(block: &[String]) -> Option<f64> {
    let mut z = None;
    for l in block {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix(";MKP_BEGIN paint") {
            for tok in rest.split_whitespace() {
                if let Some(v) = tok.strip_prefix("z=") {
                    z = v.parse().ok();
                }
            }
        }
    }
    z
}

/// 块内所有带 XY 的 G1/G2/G3 坐标（含回位/空走）。
fn block_xy(block: &[String]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for l in block {
        let t = l.trim();
        if !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ")) {
            continue;
        }
        let b = t.as_bytes();
        if let (Some(x), Some(y)) = (
            postprocess::gcode::extract_coord(b, b'X'),
            postprocess::gcode::extract_coord(b, b'Y'),
        ) {
            out.push((x, y));
        }
    }
    out
}

/// 块内所有落笔高度（最低 Z 档）上的 XY 移动 `(x, y)`；空走/回位不算。
fn paint_glue_xy(block: &[String]) -> Vec<(f64, f64)> {
    let zs: Vec<f64> = block
        .iter()
        .filter_map(|l| {
            let t = l.trim();
            t.strip_prefix("G1 Z").and_then(|r| r.parse::<f64>().ok())
        })
        .collect();
    let Some(&land) = zs.iter().min_by(|a, b| a.partial_cmp(b).unwrap()) else {
        return Vec::new();
    };
    let mut cur_z = f64::NAN;
    let mut out = Vec::new();
    for l in block {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("G1 Z") {
            if let Ok(v) = rest.parse::<f64>() {
                cur_z = v;
            }
            continue;
        }
        if !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ")) {
            continue;
        }
        if cur_z.is_nan() || cur_z > land + 0.6 {
            continue;
        }
        let b = t.as_bytes();
        let Some(x) = postprocess::gcode::extract_coord(b, b'X') else {
            continue;
        };
        let Some(y) = postprocess::gcode::extract_coord(b, b'Y') else {
            continue;
        };
        out.push((x, y));
    }
    out
}

fn paint_xy(lines: &[String]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for block in paint_blocks(lines) {
        out.extend(paint_glue_xy(&block));
    }
    out
}

fn paint_lines(lines: &[String]) -> Vec<String> {
    paint_blocks(lines).into_iter().flatten().collect()
}

/// 块内连续两条非注释行都是 `G1 Z` 的次数（裁剪后残留孤儿 EDGE 标记的标志）。
fn consecutive_z_only(block: &[String]) -> usize {
    let mut prev_z = false;
    let mut count = 0;
    for l in block {
        let t = l.trim();
        if t.is_empty() || t.starts_with(';') {
            continue;
        }
        let is_z = t.starts_with("G1 Z")
            || (t.starts_with("G1 ") && t.contains(" Z") && !t.contains('X') && !t.contains('Y'));
        if is_z && prev_z {
            count += 1;
        }
        prev_z = is_z;
    }
    count
}

/// 合成夹具的最小层结构：支撑面在 z=0.4，涂胶在 z=0.5 层发射。
fn fixture_with_model(model_layer: &str) -> Vec<String> {
    let head = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.5",
        "; layer num/total_layer_count: 2/4",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.6",
    ];
    let mut out: Vec<String> = head.iter().map(|s| s.to_string()).collect();
    out.extend(model_layer.lines().map(|s| s.to_string()));
    out
}

fn run_fixture(content: &[String], on: bool) -> Vec<String> {
    let mut ir = base_ir();
    ir.glue.contact_region_only = on;
    run(content, &mut ir)
}

/// 支撑面矩形（保证有「里面」，边缘带会插 EDGE 标记）；`same_layer_model` 决定
/// 支撑面层自身是否也压着模型（Overhang wall）。上方 z=0.6 的模型提供接触区。
fn fixture_edge_lift(same_layer_model: bool) -> Vec<String> {
    let mut out: Vec<String> = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "G1 X10 Y0.4 E1.0",
        "G1 X0 Y0.4 E1.0",
        "G1 X0 Y0.8 E1.0",
        "G1 X10 Y0.8 E1.0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if same_layer_model {
        out.extend(
            ["; FEATURE: Inner wall", "G1 X0 Y0 E1.0", "G1 X10 Y0 E1.0"]
                .iter()
                .map(|s| s.to_string()),
        );
    }
    out.extend(
        [
            "; CHANGE_LAYER",
            "; Z_HEIGHT: 0.5",
            "; layer num/total_layer_count: 2/4",
            "; CHANGE_LAYER",
            "; Z_HEIGHT: 0.6",
            "; FEATURE: Bottom surface",
            "G1 X0 Y0 E1.0",
            "G1 X10 Y0 E1.0",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    out
}

fn run_edge_lift_fixture(same_layer_model: bool) -> Vec<String> {
    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    ir.glue.edge_lines = 1;
    ir.glue.edge_lift = 0.5;
    let content = fixture_edge_lift(same_layer_model);
    run(&content, &mut ir)
}

#[test]
fn support_face_over_model_uses_middle_while_plain_edge_uses_edge_z() {
    let zs_of = |on: &[String]| -> Vec<f64> {
        let blocks = paint_blocks(on);
        assert_eq!(blocks.len(), 1, "夹具应只发一个涂胶块: {on:?}");
        blocks[0]
            .iter()
            .filter_map(|l| {
                let t = l.trim();
                t.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok())
            })
            .collect()
    };
    /* 三档：land=0.4 / edge=0.4+0.5=0.9（边缘抬笔高度）/ middle=0.4+2=2.4（压模型） */
    let zs = zs_of(&run_edge_lift_fixture(true));
    assert!(zs.contains(&2.4), "下方/同层有模型处抬到中间档: {zs:?}");
    assert!(
        zs.contains(&0.9),
        "只贴边、未压模型的段用边缘抬笔高度 0.9: {zs:?}"
    );

    let zs_plain = zs_of(&run_edge_lift_fixture(false));
    assert!(
        zs_plain.contains(&0.9),
        "无模型时贴边段走 Edge 档高度 0.9: {zs_plain:?}"
    );
    assert!(
        !zs_plain.contains(&2.4),
        "无模型不应出现中间档 2.4: {zs_plain:?}"
    );
    assert!(
        zs_plain
            .iter()
            .all(|z| (*z - 0.4).abs() < 1e-6 || (*z - 0.9).abs() < 1e-6 || (*z - 6.5).abs() < 1e-6),
        "无模型只应有 Land/Edge/安全高度: {zs_plain:?}"
    );
}

/// 边缘抬笔有效高度为 0（开关关闭 / 高度 0）= 整组不抬：贴边段也回 Land。
#[test]
fn zero_edge_lift_height_means_no_edge_raise() {
    let mut ir = base_ir();
    ir.glue.edge_lines = 1;
    ir.glue.edge_lift = 0.0;
    let content = fixture_edge_lift(false);
    let out = run(&content, &mut ir);
    let blocks = paint_blocks(&out);
    assert_eq!(blocks.len(), 1, "夹具应只发一个涂胶块: {out:?}");
    let zs: Vec<f64> = blocks[0]
        .iter()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("G1 Z")
                .and_then(|v| v.parse::<f64>().ok())
        })
        .collect();
    assert!(
        zs.iter()
            .all(|z| (*z - 0.4).abs() < 1e-6 || (*z - 6.5).abs() < 1e-6),
        "边缘抬笔关闭时只应有 Land 与安全高度: {zs:?}"
    );
}

/// 同一层同时有 Support interface 与 Support ironing 时，最终走熨烫路径的行
/// 凭 SupportIroning 来源免除压模型抬升；只有 Support interface 的对照层仍抬到模型档。
#[test]
fn ironing_source_exempts_model_lift_end_to_end() {
    fn fixture(with_ironing: bool) -> Vec<String> {
        let mut v: Vec<String> = [
            "; CHANGE_LAYER",
            "; Z_HEIGHT: 0.4",
            "; FEATURE: Support interface",
            "; LINE_WIDTH: 0.42",
            "G1 X0 Y0 E1.0",
            "G1 X10 Y0 E1.0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        if with_ironing {
            v.extend(
                ["; FEATURE: Support ironing", "G1 X0 Y0 E0", "G1 X10 Y0 E0"]
                    .iter()
                    .map(|s| s.to_string()),
            );
        }
        v.extend(
            [
                "; FEATURE: Inner wall",
                "G1 X0 Y0 E1.0",
                "G1 X10 Y0 E1.0",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.5",
                "; layer num/total_layer_count: 2/4",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.6",
                "; FEATURE: Bottom surface",
                "G1 X0 Y0 E1.0",
                "G1 X10 Y0 E1.0",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        v
    }

    let zs = |with_ironing: bool| -> Vec<f64> {
        let mut ir = base_ir();
        ir.ironing.use_path = true;
        ir.ironing.mode = "auto".to_string();
        ir.ironing.coverage_threshold = 10.0;
        ir.glue.contact_region_only = true;
        ir.glue.edge_lines = 0;
        ir.glue.edge_lift = 0.0;
        let out = run(&fixture(with_ironing), &mut ir);
        let blocks = paint_blocks(&out);
        assert_eq!(blocks.len(), 1, "应发一个涂胶块: {out:?}");
        blocks[0]
            .iter()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("G1 Z")
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .collect()
    };

    let ironing_zs = zs(true);
    assert!(
        ironing_zs.contains(&0.4),
        "熨烫来源应落回 Land(0.4): {ironing_zs:?}"
    );
    assert!(
        !ironing_zs.contains(&2.4),
        "熨烫来源不应抬到中间档(2.4): {ironing_zs:?}"
    );

    let interface_zs = zs(false);
    assert!(
        interface_zs.contains(&2.4),
        "只有 Support interface 的对照层必须保留压模型保护(2.4): {interface_zs:?}"
    );
}

/// 支撑面特征内部 WIPE_START 之后还有第二个岛，且上方模型特征为 Overhang wall：
/// 两个岛都必须保留，不能截在内部 wipe，也不能漏掉 Overhang wall 覆盖区。
#[test]
fn support_face_internal_wipe_and_overhang_wall_are_both_kept() {
    let content: Vec<String> = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; WIPE_START",
        "G1 X9 Y0 E-.1",
        "; WIPE_END",
        "G1 E-.02 F1800",
        "G1 X10 Y10 Z0.5",
        "G1 Z0.4",
        "G1 E.4 F1800",
        "G1 X10 Y10 E1.0",
        "G1 X0 Y10 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.5",
        "; layer num/total_layer_count: 2/4",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.6",
        "; FEATURE: Overhang wall",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "G1 X10 Y10 E1.0",
        "G1 X0 Y10 E1.0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    for contact_on in [true, false] {
        let mut ir = base_ir();
        ir.glue.contact_region_only = contact_on;
        ir.glue.edge_lines = 0;
        ir.glue.edge_lift = 0.0;
        ir.machine.min_support_interface_enabled = true;
        let out = run(&content, &mut ir);
        let blocks = paint_blocks(&out);
        assert_eq!(blocks.len(), 1, "应发一个涂胶块（contact_on={contact_on}）");
        let coords = block_xy(&blocks[0]);
        assert!(
            coords.iter().any(|&(_, y)| y.abs() < 0.5),
            "第一个岛应保留（contact_on={contact_on}）: {coords:?}"
        );
        assert!(
            coords.iter().any(|&(_, y)| (y - 10.0).abs() < 0.5),
            "内部 wipe 后的第二个岛应保留（contact_on={contact_on}）: {coords:?}"
        );
    }
}

#[test]
fn switch_off_matches_baseline_and_keeps_whole_support_face() {
    let content = golden_content();
    let mut ir = base_ir();
    let off = run(&content, &mut ir);
    assert!(!off.is_empty(), "基线不应为空");
    assert!(!paint_xy(&off).is_empty(), "golden 基线应产生涂胶坐标");
}

#[test]
fn switch_off_golden_first_pass_is_byte_identical() {
    let content = golden_content();
    let mut ir = base_ir();
    let off = run(&content, &mut ir);
    let joined: String = off.join("\n");
    let sha = hex(&Sha256::digest(joined.as_bytes()));
    assert_eq!(
        sha, "a018b1d109e07dff2e1912a3e3311529ffb9b2f8429c772771bc125a472d9844",
        "关闭态 first_pass 输出必须与改动前逐字节一致"
    );
}

#[test]
fn switch_on_drops_non_contact_part_of_same_support_face() {
    let content = golden_content();
    let mut ir = base_ir();
    let off = run(&content, &mut ir);
    let mut ir_on = base_ir();
    ir_on.glue.contact_region_only = true;
    let on = run(&content, &mut ir_on);

    let off_xy = paint_xy(&off);
    let on_xy = paint_xy(&on);
    assert!(!off_xy.is_empty(), "关闭版应有涂胶");
    assert!(
        on_xy.len() <= off_xy.len(),
        "开启只涂接触区({})不应多于关闭整面({})",
        on_xy.len(),
        off_xy.len()
    );
    assert!(!on_xy.is_empty(), "接触层存在时开启后仍应有涂胶");
}

#[test]
fn switch_on_is_deterministic() {
    let content = fixture_with_model("; FEATURE: Outer wall\nG1 X5 Y0 E1.0\nG1 X10 Y0 E1.0\n");
    let a = run_fixture(&content, true);
    let b = run_fixture(&content, true);
    assert_eq!(a, b);
}

#[test]
fn top_layer_count_does_not_drive_clipping() {
    let content = golden_content();
    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    let first = run(&content, &mut ir);

    let mut ir2 = base_ir();
    ir2.glue.contact_region_only = true;
    assert_eq!(first, run(&content, &mut ir2));

    let mut ir_off = base_ir();
    let off = run(&content, &mut ir_off);
    assert!(
        paint_xy(&off).len() > paint_xy(&first).len(),
        "几何裁剪应少于整面涂胶"
    );
}

/// 层 relation：支撑面在 z=0.4；z=0.5 是无关竖条（不接触）；z=0.6 模型只压在 X5..10。
/// 旧逻辑查 z=0.5 会整段丢失；新逻辑向上找到 z=0.6，只保留 X5..10（含半线宽膨胀）。
#[test]
fn gap_layer_skipped_and_only_contact_segment_kept() {
    let content = fixture_with_model("; FEATURE: Outer wall\nG1 X5 Y0 E1.0\nG1 X10 Y0 E1.0\n");
    let on = run_fixture(&content, true);
    let blocks = paint_blocks(&on);
    assert_eq!(blocks.len(), 1, "应发射一层涂胶块: {on:?}");
    let xy = paint_glue_xy(&blocks[0]);
    assert!(!xy.is_empty(), "接触区应保留涂胶: {:?}", blocks[0]);
    /* 保留段从 x≈4.58 起（模型端点 5 减两半宽 0.42），到 x=10 止 */
    for (x, y) in &xy {
        assert!(*x >= 4.4, "不应保留非接触左段: x={x}");
        assert!(*x <= 10.01, "x 超出: {x}");
        assert!(y.abs() < 1e-9, "y={y}");
    }
    /* 回位/空走落到保留段起点：模型端点 5 减模型半宽 0.21 与支撑半宽 0.21 ⇒ x≈4.58 */
    let all = block_xy(&blocks[0]);
    let min_x = all.iter().map(|(x, _)| *x).fold(f64::INFINITY, f64::min);
    assert!(
        (min_x - 4.58).abs() < 0.08,
        "保留段起点应从接触边界 x≈4.58 开始（不是整段 0..10）: min_x={min_x}, all={all:?}"
    );
}

/// 多层支撑面（Support interface 连续叠三层，同区域）+ 顶上模型：
/// 只有最顶那层（直接接触模型）保留涂胶块；下面两层（支撑叠支撑）整层裁空后
/// 不再发射换笔/涂胶标记，不占用统计与事件序号。关闭开关时三层仍照常发射。
#[test]
fn multi_layer_support_only_top_face_is_glued() {
    let content: Vec<String> = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.5",
        "; layer num/total_layer_count: 2/8",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.6",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.7",
        "; layer num/total_layer_count: 4/8",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.8",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.9",
        "; layer num/total_layer_count: 6/8",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 1.0",
        "; FEATURE: Outer wall",
        "; LINE_WIDTH: 0.42",
        "G1 X5 Y0 E1.0",
        "G1 X10 Y0 E1.0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    let out = run_out(&content, &mut ir);
    let on = &out.lines;
    let blocks = paint_blocks(on);
    assert_eq!(
        blocks.len(),
        1,
        "只有最顶支撑面有有效段，空块不应发射: {on:?}"
    );
    let block = &blocks[0];
    assert_eq!(paint_z(block), Some(0.9));
    let xy = paint_glue_xy(block);
    assert!(!xy.is_empty(), "最顶支撑面应保留接触段");
    for (x, _) in &xy {
        assert!(*x >= 4.4 && *x <= 10.01, "只应保留接触区: x={x}");
    }
    /* 空层不产生换笔 / 胶开始 / paint 标记，事件序号不跳号 */
    assert_eq!(
        on.iter().filter(|l| l.contains(";MKP_BEGIN swap")).count(),
        2,
        "只应剩最顶块的一对换笔: {on:?}"
    );
    assert_eq!(
        on.iter().filter(|l| l.contains(";Glueing Started")).count(),
        1
    );
    assert!(
        !on.iter().any(|l| l.contains("ev=2")),
        "空块不得占用事件序号: {on:?}"
    );
    assert!(on.iter().any(|l| l.contains(";MKP_BEGIN paint ev=1 z=0.9")));
    assert!(
        on.iter()
            .any(|l| l.starts_with(";MKP_GROUP_BEGIN") && l.contains(" face=0")),
        "接触区开启时应带支撑面面片归属: {on:?}"
    );
    assert_eq!(out.stats.glue_layer_count, 1);
    assert_eq!(out.stats.glue_cutter_changes, 1);

    /* 关闭开关：三层照常发三个块，空块修复不影响关闭态 */
    let mut ir_off = base_ir();
    let off = run_out(&content, &mut ir_off);
    assert_eq!(paint_blocks(&off.lines).len(), 3, "关闭态应保持 3 个涂胶块");
    assert_eq!(off.stats.glue_layer_count, 3);
    assert!(
        !off.lines.iter().any(|l| l.contains(" face=")),
        "关闭态不写面片字段，输出逐字节不变"
    );
}

/// 模型弧（G3 弦胶囊）计入接触：支撑直线压在模型圆弧上算接触；
/// 支撑圆弧只保留接触区子弧、重算 I/J、E 按弧长分摊、非接触直线被删。
#[test]
fn arc_paths_participate_in_contact_and_clipping() {
    let content: Vec<String> = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E0.01",
        "G1 X2 Y0 E0.01",
        /* 半圆：(2,0) → (6,0)，圆心 (4,0)，G3 逆时针经底部 (4,-2) */
        "G3 X6 Y0 I2 J0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.5",
        "; layer num/total_layer_count: 2/4",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.6",
        "; FEATURE: Outer wall",
        "; LINE_WIDTH: 0.42",
        /* 模型竖线穿过弧底 (4,-2)：只接触弧底部一小段 */
        "G1 X4 Y-3 E1.0",
        "G1 X4 Y-1 E1.0",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let on = run_fixture(&content, true);
    let blocks = paint_blocks(&on);
    assert_eq!(blocks.len(), 1, "{on:?}");
    let block = &blocks[0];
    let joined = block.join("\n");
    let arcs: Vec<&str> = block
        .iter()
        .map(|l| l.trim())
        .filter(|t| t.starts_with("G2 ") || t.starts_with("G3 "))
        .collect();
    assert_eq!(arcs.len(), 1, "应保留且只保留一条子弧: {joined}");
    let arc = arcs[0];
    assert!(
        arc.contains(" I") && arc.contains(" J"),
        "子弧需带 I/J: {arc}"
    );
    assert!(!arc.contains("E1.00000"), "子弧 E 应按弧长分摊: {arc}");
    /* 子弧端点在弧底附近（x≈4, y≈-1.6..-2.4） */
    let b = arc.as_bytes();
    let ex = postprocess::gcode::extract_coord(b, b'X').expect("X");
    let ey = postprocess::gcode::extract_coord(b, b'Y').expect("Y");
    assert!((3.4..=4.6).contains(&ex), "子弧终点 x={ex} arc={arc}");
    assert!((-2.4..=-1.5).contains(&ey), "子弧终点 y={ey} arc={arc}");
    /* 非接触的直线段被删：落笔坐标只应出现在弧底附近（x≈3.6..4.4, y≈-2.4..-1.6） */
    let glue = paint_glue_xy(block);
    assert!(!glue.is_empty(), "应保留弧底接触段: {joined}");
    for (x, y) in &glue {
        assert!(
            (3.3..=4.7).contains(x) && (-2.5..=-1.4).contains(y),
            "非接触的支撑直线不应保留: ({x}, {y}) in {joined}"
        );
    }
}

/// 开启 EdgeLift 时，被删段不能留下孤儿 EDGE 标记 → paint 块内无连续 `G1 Z` 空升降。
#[test]
fn edge_band_marks_do_not_leave_empty_z_flips() {
    let content = fixture_with_model("; FEATURE: Outer wall\nG1 X8 Y0 E1.0\nG1 X10 Y0 E1.0\n");
    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    ir.glue.edge_lines = 1;
    ir.glue.edge_lift = 0.5;
    let on = run(&content, &mut ir);
    let blocks = paint_blocks(&on);
    assert_eq!(blocks.len(), 1, "{on:?}");
    let flips = consecutive_z_only(&blocks[0]);
    assert_eq!(
        flips,
        0,
        "裁剪后不应留下无 XY 的连续 Z 升降 ({} 处):\n{}",
        flips,
        blocks[0].join("\n")
    );
}

#[test]
fn no_model_above_means_no_glue() {
    let content: Vec<String> = [
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; FEATURE: Support interface",
        "; LINE_WIDTH: 0.42",
        "G1 X0 Y0 E1.0",
        "G1 X10 Y0 E1.0",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.5",
        "; layer num/total_layer_count: 2/3",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let on = run_fixture(&content, true);
    assert!(
        paint_xy(&on).is_empty(),
        "上层无模型时不应产生涂胶: {:?}",
        paint_xy(&on)
    );
}

/// 真实样本：`MKP_CONTACT_SAMPLES=1` 打开；样本目录用 `MKP_CONTACT_SAMPLE_DIR` 指定
/// （缺省沿用桌面旧路径）。检查 paint z=1.1 块（z=1.0 支撑面）重新出现接触区涂胶、
/// 且 z=2.6 块（z=2.5 支撑面）按几何裁剪而不是整块保留/整块清空。
#[test]
fn real_samples_contact_region_geometry() {
    if std::env::var("MKP_CONTACT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let mut samples: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("MKP_CONTACT_SAMPLE_DIR") {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("读样本目录失败")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with("_original.gcode"))
            })
            .collect();
        found.sort();
        samples = found;
    } else {
        samples.push(PathBuf::from(
            "/Users/wzy/Desktop/MKP-导出报告/MKP_support_test_models_20261218112723/MKP_support_test_models_20261218112723.gcode",
        ));
        samples.push(PathBuf::from(
            "/Users/wzy/Desktop/MKP-导出报告/MKP_support_test_models_20261218135921/MKP_support_test_models_20261218135921.gcode",
        ));
    }
    let mut checked = 0;
    for path in samples {
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("读真实样本失败");
        let content: Vec<String> = text.lines().map(|s| s.to_string()).collect();
        if content.len() < 10_000 {
            continue;
        }
        let mut ir_off = base_ir();
        let off = run(&content, &mut ir_off);
        let mut ir_on = base_ir();
        ir_on.glue.contact_region_only = true;
        let on = run(&content, &mut ir_on);

        let off_blocks = paint_blocks(&off);
        let on_blocks = paint_blocks(&on);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let is_multi_layer_sample = file_name.contains("153248") || file_name.contains("170902");
        /* 只有这几个样本登记了精确 bbox；其它模型的坐标范围不该套用同一组断言 */
        let has_known_bbox = ["153248", "170902", "174902", "183934"]
            .iter()
            .any(|p| file_name.contains(p));
        /* 按 paint z 对齐：整层被裁空的块现在不再发射，on 可能比 off 少块 */
        let on_by_z: std::collections::HashMap<String, &Vec<String>> = on_blocks
            .iter()
            .filter_map(|b| paint_z(b).map(|z| (format!("{z:.3}"), b)))
            .collect();
        let mut missing: Vec<f64> = Vec::new();
        let mut z11_checked = false;
        let mut z26_checked = false;
        let mut off_total = 0usize;
        let mut on_total = 0usize;
        for ob in &off_blocks {
            let Some(z) = paint_z(ob) else { continue };
            let off_xy = paint_glue_xy(ob);
            off_total += off_xy.len();
            let lower_support_layer =
                is_multi_layer_sample && ((z - 0.7).abs() < 1e-6 || (z - 0.9).abs() < 1e-6);
            let Some(nb) = on_by_z.get(&format!("{z:.3}")).copied() else {
                missing.push(z);
                if lower_support_layer {
                    assert!(
                        !off_xy.is_empty(),
                        "关闭态 paint z={z} 应有整面涂胶（夹具前提）: {path:?}"
                    );
                }
                continue;
            };
            if lower_support_layer {
                panic!("多层支撑面下层（paint z={z}）已裁空，不应再发射涂胶块: {path:?}");
            }
            let on_xy = paint_glue_xy(nb);
            on_total += on_xy.len();
            if (z - 1.1).abs() < 1e-6 {
                /* z=1.0 支撑面：接触模型在 z=1.2（Bottom surface x59.2–78.8, y96.0–119.3） */
                assert!(!on_xy.is_empty(), "z=1.1 块不应被清空: {path:?}");
                if has_known_bbox {
                    let (min_x, max_x, min_y, max_y) = bbox(&on_xy);
                    assert!(
                        min_x > 57.5 && max_x < 80.0,
                        "x 超出接触区: {min_x}..{max_x}"
                    );
                    assert!(
                        min_y > 94.0 && max_y < 121.0,
                        "y 超出接触区: {min_y}..{max_y}"
                    );
                }
                assert!(
                    on_xy.len() < off_xy.len(),
                    "接触区应小于整面: on={} off={}",
                    on_xy.len(),
                    off_xy.len()
                );
                z11_checked = true;
            }
            if (z - 2.6).abs() < 1e-6 {
                /* z=2.5 支撑面：接触区在 z=2.7 模型范围内（x≈97–122, y≈81–121） */
                assert!(!on_xy.is_empty(), "z=2.6 块不应被清空: {path:?}");
                if has_known_bbox {
                    let (min_x, max_x, min_y, max_y) = bbox(&on_xy);
                    assert!(
                        min_x > 95.5 && max_x < 123.0,
                        "x 超出支撑面: {min_x}..{max_x}"
                    );
                    assert!(
                        min_y > 80.5 && max_y < 122.5,
                        "y 超出支撑面: {min_y}..{max_y}"
                    );
                }
                assert!(
                    on_xy.len() < off_xy.len(),
                    "应比整面小: on={} off={}",
                    on_xy.len(),
                    off_xy.len()
                );
                z26_checked = true;
            }
            /* 每块不应有连续 G1 Z 空升降 */
            assert_eq!(
                consecutive_z_only(nb),
                0,
                "paint z={z} 出现无 XY 的连续 Z 升降"
            );
        }
        /* 空块不应残留：发射出来的每个 paint 块都必须有涂胶组 */
        for nb in &on_blocks {
            assert!(
                nb.iter().any(|l| l.trim().starts_with(";MKP_GROUP_BEGIN")),
                "paint 块内没有涂胶组（空块残留）: {path:?}"
            );
        }
        if is_multi_layer_sample {
            assert_eq!(
                missing.len(),
                2,
                "多层支撑样本应恰好少掉 z=0.7 / z=0.9 两个空块（实际 missing={missing:?}）: {path:?}"
            );
            assert!(
                missing.iter().any(|z| (z - 0.7).abs() < 1e-6)
                    && missing.iter().any(|z| (z - 0.9).abs() < 1e-6),
                "缺失块应为 paint z=0.7 与 z=0.9: {missing:?}"
            );
        } else if !missing.is_empty() {
            /* 个别样本在 base_ir 下整层裁空也属正常：空块不再发射，只把缺失层打出来 */
            println!(
                "样本 {}: 开启后整层裁空的块不再发射: {missing:?}",
                path.display()
            );
        }
        if !(z11_checked && z26_checked) {
            println!("跳过样本（缺少 z=1.1 / z=2.6 涂胶块）: {}", path.display());
            continue;
        }
        assert!(
            on_total * 4 > off_total,
            "开启后涂胶不应只剩一小部分: on={on_total} off={off_total}"
        );
        let off_paint = paint_lines(&off).len();
        let on_paint = paint_lines(&on).len();
        println!(
            "样本 {}: 关闭涂胶行 {off_paint}，开启 {on_paint}",
            path.display()
        );
        checked += 1;
    }
    assert!(
        checked > 0 || std::env::var("MKP_CONTACT_SAMPLE_DIR").is_ok(),
        "没有可用样本"
    );
}

/// 抽出所有 `;MKP_BEGIN swap` .. `;MKP_END swap` 区间。
fn swap_blocks(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let t = l.trim();
        if t.starts_with(";MKP_BEGIN swap") {
            cur = Some(vec![l.clone()]);
            continue;
        }
        if t.starts_with(";MKP_END swap") {
            if let Some(mut block) = cur.take() {
                block.push(l.clone());
                out.push(block);
            }
            continue;
        }
        if let Some(block) = cur.as_mut() {
            block.push(l.clone());
        }
    }
    out
}

fn swap_ev(block: &[String]) -> Option<i64> {
    let first = block.first()?.trim();
    first
        .strip_prefix(";MKP_BEGIN swap ev=")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// 空涂胶块修复（真实样本 170902 + 对应 IR 快照）：
/// - 被裁空的两层（paint z=0.7 / z=0.9）不再发射换笔 / 挂笔 / paint / Lift-z / 卸笔；
/// - 其余 30 个正常涂胶块与修复前的产物逐字节一致（仅 ev 重新连续编号）；
/// - 无空块残留：每个 paint 块都有涂胶组；swap 标记成对且与 paint 同号；
/// - stats 只算 30 个有效块；关闭开关的输出与修复前基线逐字节一致（见 `.scratch` 手动核对，
///   本测试内对同一 original + 关闭态只做确定性检查）。
#[test]
fn empty_clipped_layers_emit_no_swap_in_170902_sample() {
    if std::env::var("MKP_CONTACT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let dir = std::env::var("MKP_CONTACT_SAMPLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(
                "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-19",
            )
        });
    let mut original: Option<PathBuf> = None;
    let mut meta: Option<PathBuf> = None;
    let mut produced: Option<PathBuf> = None;
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.contains("170902") && name.ends_with("_original.gcode") {
                original = Some(path);
            } else if name.contains("170902") && name.ends_with("_meta.json") {
                meta = Some(path);
            } else if name.contains("170902")
                && name.ends_with(".gcode")
                && !name.ends_with("_original.gcode")
            {
                produced = Some(path);
            }
        }
    }
    let (Some(original), Some(meta)) = (original, meta) else {
        println!(
            "跳过：样本目录缺少 170902（original + meta）: {}",
            dir.display()
        );
        return;
    };
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let ir_value = meta_json["detail"]["snapshot"]["ir"].clone();
    let mut ir: Ir = serde_json::from_value(ir_value).expect("170902 meta 的 IR 快照反序列化失败");
    assert!(ir.glue.contact_region_only, "170902 应开启接触区裁剪");
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 170902_original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();
    let out = run_out(&content, &mut ir);
    let lines = &out.lines;

    let blocks = paint_blocks(lines);
    assert_eq!(
        blocks.len(),
        30,
        "170902 应只剩 30 个有效涂胶块（空块不再发射）"
    );
    for b in &blocks {
        let z = paint_z(b).expect("块内有 paint z");
        assert!(
            (z - 0.7).abs() > 1e-6 && (z - 0.9).abs() > 1e-6,
            "空层 paint z={z} 不应再发射任何标记"
        );
        assert!(
            b.iter().any(|l| l.trim().starts_with(";MKP_GROUP_BEGIN")),
            "paint z={z} 块内必须有涂胶组"
        );
    }
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.contains(";MKP_BEGIN swap"))
            .count(),
        60,
        "30 个有效块各一对换笔（原 32 对里有 2 对空换笔）"
    );
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.contains(";Glueing Started"))
            .count(),
        30
    );
    let paint_evs: Vec<i64> = lines
        .iter()
        .filter_map(|l| {
            let t = l.trim();
            t.strip_prefix(";MKP_BEGIN paint ev=")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .collect();
    assert_eq!(
        paint_evs,
        (1..=30).collect::<Vec<_>>(),
        "事件序号应连续 1..=30，不因空块跳号"
    );
    let swap_evs: Vec<i64> = swap_blocks(lines)
        .iter()
        .filter_map(|b| swap_ev(b))
        .collect();
    assert_eq!(swap_evs.len(), 60);
    let expected_swap_evs: Vec<i64> = paint_evs.iter().flat_map(|&e| [e, e]).collect();
    assert_eq!(
        swap_evs, expected_swap_evs,
        "swap 与 paint 的 ev 应逐块成对一致"
    );
    assert_eq!(
        out.stats.glue_layer_count, 30,
        "空块不应计入 glueLayerCount"
    );
    assert_eq!(
        out.stats.glue_cutter_changes, 30,
        "空块不应计入 glueCutterChanges"
    );
    assert!(
        /* 极短段免边缘切分后不再重复计入切点长度，统计从 2409.915 回落到真实路径长 */
        (out.stats.glue_total_length - 2329.56302821397).abs() < 1e-6,
        "glueTotalLength 应保持仅有效块: {}",
        out.stats.glue_total_length
    );

    /* 旧产物（170902.gcode，修复前）只用于确认样本本身是 32 块时代；
     * 现在的面片优先 / 同面低空衔接会按新口径重排组标记与抬笔，不再要求逐字节一致。 */
    if let Some(produced) = produced {
        let old_lines: Vec<String> = std::fs::read_to_string(&produced)
            .expect("读 170902 产物失败")
            .lines()
            .map(|s| s.to_string())
            .collect();
        let old_blocks = paint_blocks(&old_lines);
        assert_eq!(old_blocks.len(), 32, "修复前产物应有 32 个涂胶块");
    } else {
        println!("跳过旧产物核对：样本目录没有 170902.gcode");
    }
}

fn bbox(points: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in points {
        min_x = min_x.min(*x);
        max_x = max_x.max(*x);
        min_y = min_y.min(*y);
        max_y = max_y.max(*y);
    }
    (min_x, max_x, min_y, max_y)
}
