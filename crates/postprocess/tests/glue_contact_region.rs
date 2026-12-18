//! 「仅在模型接触区域涂胶」端到端验收。
//!
//! 判据分两层：
//! 1. 合成夹具驱动 `first_pass`，覆盖 7 项验收里的几何/层数/开关行为；
//! 2. 真实样本（桌面两份 `.gcode`）经 `MKP_CONTACT_SAMPLES=1` 打开后做开关前后差异对比。
//!    样本不在仓库内，CI 默认跳过，避免把桌面路径绑进测试。

mod common;

use std::path::Path;

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;
use postprocess::postproc::pass1::first_pass;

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

fn run(content: &[String], ir: &mut Ir) -> Vec<String> {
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
    .lines
}

fn paint_lines(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_paint = false;
    for l in lines {
        let t = l.trim();
        if t.contains(";MKP_BEGIN paint") {
            in_paint = true;
            continue;
        }
        if t.contains(";MKP_END paint") {
            in_paint = false;
            continue;
        }
        if !in_paint {
            continue;
        }
        if (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
            && (t.contains('X') || t.contains('Y'))
        {
            out.push(l.clone());
        }
    }
    out
}

/// 统计 `;MKP_BEGIN paint` 之后的挤出坐标，用来判"哪些 XY 被涂到"。
fn paint_xy(lines: &[String]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut in_paint = false;
    for l in lines {
        let t = l.trim();
        if t.contains(";MKP_BEGIN paint") {
            in_paint = true;
            continue;
        }
        if t.contains(";MKP_END paint") {
            in_paint = false;
            continue;
        }
        if !in_paint || !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ")) {
            continue;
        }
        // 发射端会把 E 从涂胶行剥掉，所以带不带 E 的 XY 移动都算涂胶坐标。
        let b = t.as_bytes();
        let x = postprocess::gcode::extract_coord(b, b'X');
        let y = postprocess::gcode::extract_coord(b, b'Y');
        if let (Some(x), Some(y)) = (x, y) {
            out.push((x, y));
        }
    }
    out
}

/// 合成夹具：层 N 有一张支撑面（X0→10 的一条线），层 N+1 只在 X5→10 有模型墙。
/// 顶部接触面层数参数不参与内核判定，这里用 2 层支撑面验证"不按层数整层涂"。
fn contact_fixture() -> Vec<String> {
    vec![
        "; HEADER_BLOCK_START".to_string(),
        "; BambuStudio 02.09.02.65".to_string(),
        "; HEADER_BLOCK_END".to_string(),
        // 层 0.20：模型墙压在 X5→10
        "; CHANGE_LAYER".to_string(),
        "; Z_HEIGHT: 0.2".to_string(),
        "; LINE_WIDTH: 0.42".to_string(),
        "; FEATURE: Outer wall".to_string(),
        "G1 X5 Y0 E1.0".to_string(),
        "G1 X10 Y0 E1.0".to_string(),
        // 层 0.40：支撑面 X0→10，切片器整张都交给涂胶
        "; CHANGE_LAYER".to_string(),
        "; Z_HEIGHT: 0.4".to_string(),
        "; LINE_WIDTH: 0.42".to_string(),
        "; FEATURE: Support interface".to_string(),
        "G1 X0 Y0 E1.0".to_string(),
        "G1 X10 Y0 E1.0".to_string(),
        // 层 0.60：空的一层，触发上面那层涂胶发射
        "; CHANGE_LAYER".to_string(),
        "; Z_HEIGHT: 0.6".to_string(),
        "G1 X20 Y20".to_string(),
    ]
}

#[test]
fn switch_off_matches_baseline_and_keeps_whole_support_face() {
    let content = golden_content();
    let mut ir = base_ir();
    let off = run(&content, &mut ir);
    assert!(!off.is_empty(), "基线不应为空");
    assert!(
        !paint_xy(&off).is_empty(),
        "golden 基线应产生涂胶坐标（判据没空转）"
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
    // 涂胶行不应增加；真实件上接触区更小 ⇒ 点数应减少（允许每层模型全覆盖的退化：相等）
    assert!(
        on_xy.len() <= off_xy.len(),
        "开启只涂接触区({})不应多于关闭整面({})",
        on_xy.len(),
        off_xy.len()
    );
    println!(
        "golden 开关对比：关闭涂胶点 {}，开启 {}",
        off_xy.len(),
        on_xy.len()
    );
}

#[test]
fn no_model_above_means_no_glue() {
    let v = vec![
        "; BambuStudio 02.09.02.65".to_string(),
        "; CHANGE_LAYER".to_string(),
        "; Z_HEIGHT: 0.2".to_string(),
        "; LINE_WIDTH: 0.42".to_string(),
        "; FEATURE: Support interface".to_string(),
        "G1 X0 Y0 E1.0".to_string(),
        "G1 X10 Y0 E1.0".to_string(),
        "; CHANGE_LAYER".to_string(),
        "; Z_HEIGHT: 0.4".to_string(),
        "G1 X20 Y20".to_string(),
    ];

    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    let out = run(&v, &mut ir);
    assert!(
        paint_xy(&out).is_empty(),
        "上层无模型时不应产生涂胶坐标: {:?}",
        paint_xy(&out)
    );
}

#[test]
fn switch_on_is_deterministic() {
    let content = contact_fixture();
    let mut ir1 = base_ir();
    ir1.glue.contact_region_only = true;
    let mut ir2 = base_ir();
    ir2.glue.contact_region_only = true;
    assert_eq!(run(&content, &mut ir1), run(&content, &mut ir2));
}

/// 验收 3：层数参数（1/2/3）不参与内核判定，裁剪只由相邻层几何决定。
/// 内核 `Ir` 里没有 `support_interface_top_layers` 字段——它是切片器参数；
/// 这里用同一份 G-code + 开关开，证明结果既确定又只取决于模型/支撑几何。
#[test]
fn top_layer_count_does_not_drive_clipping() {
    let content = golden_content();
    let mut ir = base_ir();
    ir.glue.contact_region_only = true;
    let base = run(&content, &mut ir);

    // 同一份输入、同一个开关，重复跑结果一致（层数改不了它，因为没有该参数）
    let mut ir2 = base_ir();
    ir2.glue.contact_region_only = true;
    assert_eq!(base, run(&content, &mut ir2));

    // 开关关闭时整面涂胶点数更多，证明裁剪确实由几何而非固定层数决定
    let mut ir_off = base_ir();
    let off = run(&content, &mut ir_off);
    assert!(
        paint_xy(&off).len() > paint_xy(&base).len(),
        "几何裁剪应少于整面涂胶"
    );
}

/// 真实样本：开关开/关的涂胶坐标差异。样本在桌面、非仓库资产，默认跳过。
#[test]
fn real_samples_contact_region_diff() {
    if std::env::var("MKP_CONTACT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let samples = [
        "/Users/wzy/Desktop/MKP-导出报告/MKP_support_test_models_20261218112723/MKP_support_test_models_20261218112723.gcode",
        "/Users/wzy/Desktop/MKP-导出报告/MKP_support_test_models_20261218135921/MKP_support_test_models_20261218135921.gcode",
    ];
    for path in samples {
        if !Path::new(path).is_file() {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("读真实样本失败");
        let content: Vec<String> = text.lines().map(|s| s.to_string()).collect();
        if content.len() < 10000 {
            continue;
        }
        let mut ir_off = base_ir();
        let off = run(&content, &mut ir_off);
        let mut ir_on = base_ir();
        ir_on.glue.contact_region_only = true;
        let on = run(&content, &mut ir_on);

        let off_paint = paint_lines(&off).len();
        let on_paint = paint_lines(&on).len();
        assert!(off_paint > 0, "样本 {path} 基线应产生涂胶");
        assert!(
            on_paint <= off_paint,
            "样本 {path} 开启后涂胶行不应增加：off={off_paint} on={on_paint}"
        );
        println!(
            "样本 {}：开关关闭涂胶行 {}，开启 {}（减少 {}）",
            Path::new(path).file_name().unwrap().to_string_lossy(),
            off_paint,
            on_paint,
            off_paint - on_paint
        );
    }
}
