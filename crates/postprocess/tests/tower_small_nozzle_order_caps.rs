//! 0.2 喷嘴塔速度封顶 + 首层塔层头顺序回归。
//!
//! 判据：
//! 1. 首层塔（sheath / rib）必须落在第一层 `; CHANGE_LAYER` → `; Z_HEIGHT` →
//!    `; LAYER_HEIGHT` 之后、首层模型移动之前；
//! 2. 输入头 `filament_max_volumetric_speed = 1`、`initial_layer_speed = 16` 时，
//!    首层塔进给被压到 `F960.0`，后续塔层模板速度按实际片高与模板体积流量封顶；
//! 3. 速度封顶只改 `G1 F...` 进给行：坐标、E 值、Z 与路径顺序与不封顶版本逐行一致。

#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mkpse-pp")
}

fn config_a1() -> PathBuf {
    repo_root().join("tests/fixtures/config/A1.toml")
}

fn fixture_gcode() -> String {
    std::fs::read_to_string(repo_root().join("tests/golden/42274.2.gcode"))
        .expect("读不到 42274.2.gcode")
}

/// 在输入头里改指定字段；其余行保持原样。
fn patch_header(input: &str, nozzle: &str, max_vol: &str, first_speed: &str) -> String {
    let mut out = Vec::new();
    let mut seen_nozzle = false;
    let mut seen_vol = false;
    let mut seen_speed = false;
    for line in input.lines() {
        let t = line.trim();
        if t.starts_with("; nozzle_diameter =") {
            out.push(format!("; nozzle_diameter = {nozzle}"));
            seen_nozzle = true;
        } else if t.starts_with("; filament_max_volumetric_speed =") {
            out.push(format!("; filament_max_volumetric_speed = {max_vol}"));
            seen_vol = true;
        } else if t.starts_with("; initial_layer_speed =") {
            out.push(format!("; initial_layer_speed = {first_speed}"));
            seen_speed = true;
        } else {
            out.push(line.to_string());
        }
    }
    assert!(seen_nozzle && seen_vol && seen_speed, "输入头字段缺失");
    let mut text = out.join("\n");
    text.push('\n');
    text
}

fn run_cli(input: &std::path::Path, tag: &str) -> String {
    let out = std::env::temp_dir().join(format!("mkpse-pp-tower-caps-{tag}.gcode"));
    let _ = std::fs::remove_file(&out);
    let result = Command::new(bin())
        .arg("run")
        .arg(input)
        .arg("-c")
        .arg(config_a1())
        .arg("-o")
        .arg(&out)
        .output()
        .expect("mkpse-pp 必须能启动");
    assert_eq!(
        result.status.code(),
        Some(0),
        "CLI 失败；stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::read_to_string(&out).expect("读不到输出")
}

/// 在输入头里替换切片器两项流量比（缺失/零时不启用，这里只测显式值）。
fn patch_flow_lines(input: &str, initial_layer_flow: &str, filament_flow: &str) -> String {
    let mut out = Vec::new();
    let mut seen_initial = false;
    let mut seen_filament = false;
    for line in input.lines() {
        let t = line.trim();
        if t.starts_with("; initial_layer_flow_ratio =") {
            out.push(format!("; initial_layer_flow_ratio = {initial_layer_flow}"));
            seen_initial = true;
        } else if t.starts_with("; filament_flow_ratio =") {
            out.push(format!("; filament_flow_ratio = {filament_flow}"));
            seen_filament = true;
        } else {
            out.push(line.to_string());
        }
    }
    assert!(seen_initial && seen_filament, "输入头缺流量比字段");
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// 首层塔块里所有带 X/Y 的正挤出 E 值（不含回抽/回填的 `G1 E0.4`）。
fn positive_extrusion_e(block: &str) -> Vec<f64> {
    block
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            if !t.starts_with("G1 ") || !(t.contains('X') || t.contains('Y')) {
                return None;
            }
            let (_, rest) = t.split_once(" E")?;
            let value = rest.split_whitespace().next()?.parse::<f64>().ok()?;
            (value > 0.0).then_some(value)
        })
        .collect()
}

fn find(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("输出里找不到 `{needle}`"))
}

/// 首层塔块（从 Sheath Start 到 Diagonal Rib End，含头部注释）。
fn first_layer_tower(text: &str) -> &str {
    let start = find(text, "; === Trapezoidal Sheath Start ===");
    let end = find(text, "; === Diagonal Rib End ===") + "; === Diagonal Rib End ===".len();
    &text[start..end]
}

/// 第一个塔层模板块（从 `;Tower_Layer_Gcode` 到 `Finished`）。
fn first_template_block(text: &str) -> &str {
    let start = find(text, ";Tower_Layer_Gcode");
    let end = find(&text[start..], ";Tower_Layer_Gcode Finished") + start;
    &text[start..=end + ";Tower_Layer_Gcode Finished".len()]
}

/// 去掉 `G1 F...` 行（速度裁掉只允许动这些行；坐标/E/Z/F5400 等保持原样）。
fn without_feed_lines(block: &str) -> Vec<&str> {
    block
        .lines()
        .filter(|l| !l.trim_start().starts_with("G1 F"))
        .collect()
}

/// 打印速度在 `M204 S500` 后的第一条 `G1 F...`（不是更早的空走 `M204 S6000`）。
fn print_feed_after(block: &str, marker: &str) -> f64 {
    let start = find(block, marker);
    block[start..]
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("M204 S500"))
        .skip(1)
        .find_map(|l| {
            let t = l.trim();
            t.strip_prefix("G1 F").and_then(|v| v.parse::<f64>().ok())
        })
        .unwrap_or_else(|| panic!("`{marker}` 的 M204 S500 后找不到 G1 F"))
}

#[test]
fn first_layer_tower_follows_layer_header_and_keeps_path_when_speeds_capped() {
    let capped_in = std::env::temp_dir().join("mkpse-pp-tower-caps-in.gcode");
    let plain_in = std::env::temp_dir().join("mkpse-pp-tower-plain-in.gcode");
    std::fs::write(&capped_in, patch_header(&fixture_gcode(), "0.2", "1", "16"))
        .expect("写 capped 输入失败");
    std::fs::write(&plain_in, patch_header(&fixture_gcode(), "0.2", "0", "0"))
        .expect("写 plain 输入失败");

    let capped = run_cli(&capped_in, "capped");
    let plain = run_cli(&plain_in, "plain");

    // 1) 首层塔必须在层头注释之后、模型首层移动之前。
    let ch = find(&capped, "; CHANGE_LAYER");
    let zh = find(&capped, "; Z_HEIGHT: 0.2");
    let lh = find(&capped, "; LAYER_HEIGHT: 0.2");
    let sheath = find(&capped, "; === Trapezoidal Sheath Start ===");
    let rib = find(&capped, "; === Diagonal Rib Start ===");
    assert!(
        ch < zh && zh < lh && lh < sheath && sheath < rib,
        "层头/塔块顺序错：CHANGE_LAYER={ch} Z_HEIGHT={zh} LAYER_HEIGHT={lh} sheath={sheath} rib={rib}"
    );
    assert!(
        capped[..sheath].contains("; LAYER_HEIGHT: 0.2"),
        "首层塔前必须已有层高注释"
    );
    assert!(
        capped[..sheath].contains("; Current Layer Thickness:0.2"),
        "首层塔前必须已有层厚注释"
    );
    let layer_num = find(&capped, "; layer num/total_layer_count: 1/");
    assert!(
        rib < layer_num,
        "首层塔必须在首层模型移动/层号标记之前（rib={rib}, layer_num={layer_num}）"
    );

    // 2) 首层速度封顶：护套、斜肋都压到 16 mm/s = F960。
    let tower = first_layer_tower(&capped);
    assert_eq!(
        print_feed_after(tower, "; === Trapezoidal Sheath Start ==="),
        960.0,
        "首层护套应受 initial_layer_speed=16 限制"
    );
    assert_eq!(
        print_feed_after(tower, "; === Diagonal Rib Start ==="),
        960.0,
        "首层斜肋应受 initial_layer_speed=16 限制"
    );
    let plain_tower = first_layer_tower(&plain);
    assert_eq!(
        print_feed_after(plain_tower, "; === Trapezoidal Sheath Start ==="),
        2400.0,
        "无首层速度/体积限制时应保持原速"
    );
    assert_eq!(
        print_feed_after(plain_tower, "; === Diagonal Rib Start ==="),
        3000.0,
        "无限制时斜肋首层保持原速"
    );

    // 3) 后续塔层模板：按模板体积流量上限封顶，且不修改几何/E。
    let capped_tpl = first_template_block(&capped);
    let plain_tpl = first_template_block(&plain);
    let tpl_marker = find(&capped, ";Tower_Layer_Gcode");
    let slice_h: f64 = capped[..tpl_marker]
        .lines()
        .rev()
        .find_map(|l| {
            l.trim()
                .strip_prefix("; LAYER_HEIGHT: ")
                .and_then(|v| v.parse::<f64>().ok())
        })
        .expect("模板块头缺 LAYER_HEIGHT");
    // 0.2 喷嘴模板按喷嘴比例 0.2/0.4 缩小 E（线距更密），体积上限随之放大 2 倍。
    let nozzle_scale = 0.2 / 0.4;
    let expected_cap =
        60.0 / (0.03216 * nozzle_scale * (slice_h / 0.2) * std::f64::consts::PI * 0.875 * 0.875);
    let max_f = capped_tpl
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("G1 F")
                .and_then(|v| v.parse::<f64>().ok())
        })
        .fold(0.0f64, f64::max);
    assert!(
        max_f <= expected_cap + 1e-6,
        "模板速度应被体积流量封顶：max_f={max_f} cap={expected_cap}"
    );
    assert!(
        max_f > expected_cap * 0.9,
        "模板速度应贴近上限而不是误压到极低：max_f={max_f} cap={expected_cap}"
    );
    let plain_max_f = plain_tpl
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("G1 F")
                .and_then(|v| v.parse::<f64>().ok())
        })
        .fold(0.0f64, f64::max);
    assert!(
        max_f < plain_max_f,
        "capped 模板速度应小于无限制原速：{max_f} vs {plain_max_f}"
    );

    // 4) 速度封顶只许改 `G1 F...` 行；塔的 X/Y/Z/E/注释序列逐行一致。
    assert_eq!(
        without_feed_lines(tower),
        without_feed_lines(plain_tower),
        "首层塔几何、E 与顺序不应因速度封顶改变"
    );
    assert_eq!(
        without_feed_lines(capped_tpl),
        without_feed_lines(plain_tpl),
        "模板层几何、E 与顺序不应因速度封顶改变"
    );

    let _ = std::fs::remove_file(&capped_in);
    let _ = std::fs::remove_file(&plain_in);
}

#[test]
fn first_layer_tower_still_emits_without_layer_height_comment() {
    let input = fixture_gcode();
    let mut removed = false;
    let mut seen_first_z = false;
    let mut lines = Vec::new();
    for line in input.lines() {
        let t = line.trim();
        if t.starts_with("; Z_HEIGHT:") && !seen_first_z {
            seen_first_z = true;
        } else if seen_first_z && !removed && t.starts_with("; LAYER_HEIGHT:") {
            removed = true;
            continue;
        }
        lines.push(line.to_string());
    }
    assert!(removed, "输入里应当有首层 LAYER_HEIGHT 行可删");
    let mut text = lines.join("\n");
    text.push('\n');
    let input_path = std::env::temp_dir().join("mkpse-pp-tower-no-lh-in.gcode");
    std::fs::write(&input_path, text).expect("写临时输入失败");
    let out = run_cli(&input_path, "no-lh");
    let zh = find(&out, "; Z_HEIGHT: 0.2");
    let sheath = find(&out, "; === Trapezoidal Sheath Start ===");
    assert!(
        sheath > zh,
        "缺 LAYER_HEIGHT 时首层塔仍须在 Z_HEIGHT 之后发射（zh={zh}, sheath={sheath}）"
    );
    let first_g1 = out[zh..].find("G1 ").map(|i| zh + i).expect("首层应有移动");
    assert!(
        zh < sheath && sheath < first_g1,
        "无 LAYER_HEIGHT 的兜底只在首条移动前补发（zh={zh}, sheath={sheath}, first_g1={first_g1}）"
    );
    assert!(
        out.contains("; LAYER_HEIGHT: 0.2"),
        "塔自身头部仍应带 LAYER_HEIGHT 兜底元数据"
    );
    let _ = std::fs::remove_file(&input_path);
}

#[test]
fn first_layer_tower_flow_follows_slicer_flow_ratios_and_caps_speed() {
    let base_input = patch_header(&fixture_gcode(), "0.2", "0", "0");
    let base_in = std::env::temp_dir().join("mkpse-pp-flow-base-in.gcode");
    let initial_half_in = std::env::temp_dir().join("mkpse-pp-flow-initial-half-in.gcode");
    let filament_half_in = std::env::temp_dir().join("mkpse-pp-flow-filament-half-in.gcode");
    std::fs::write(&base_in, &base_input).expect("写基准输入失败");
    std::fs::write(
        &initial_half_in,
        patch_flow_lines(&base_input, "0.5", "0.94"),
    )
    .expect("写首层流量比输入失败");
    std::fs::write(
        &filament_half_in,
        patch_flow_lines(&base_input, "1.0", "0.47"),
    )
    .expect("写耗材流量比输入失败");

    let base = run_cli(&base_in, "flow-base");
    let initial_half = run_cli(&initial_half_in, "flow-initial-half");
    let filament_half = run_cli(&filament_half_in, "flow-filament-half");
    let base_e = positive_extrusion_e(first_layer_tower(&base));
    let initial_half_e = positive_extrusion_e(first_layer_tower(&initial_half));
    let filament_half_e = positive_extrusion_e(first_layer_tower(&filament_half));
    assert!(!base_e.is_empty(), "首层塔必须有挤出移动");
    assert_eq!(base_e.len(), initial_half_e.len());
    assert_eq!(base_e.len(), filament_half_e.len());
    for (i, (&b, &i_e)) in base_e.iter().zip(&initial_half_e).enumerate() {
        assert!(
            (i_e * 2.0 - b).abs() <= 1e-4,
            "切片器首层流量比 1.0→0.5 时第 {i} 条 E 应减半：{b} → {i_e}"
        );
    }
    for (i, (&b, &f_e)) in base_e.iter().zip(&filament_half_e).enumerate() {
        assert!(
            (f_e * 2.0 - b).abs() <= 1e-4,
            "耗材流量比 0.94→0.47 时第 {i} 条 E 应减半：{b} → {f_e}"
        );
    }

    // 效果还须驱动体积流量速度上限：流量大时速度上限更低。
    let cap_input = patch_header(&fixture_gcode(), "0.2", "1", "200");
    let high_flow_in = std::env::temp_dir().join("mkpse-pp-flow-cap-high-in.gcode");
    let low_flow_in = std::env::temp_dir().join("mkpse-pp-flow-cap-low-in.gcode");
    std::fs::write(&high_flow_in, patch_flow_lines(&cap_input, "1.0", "0.94"))
        .expect("写高流量输入失败");
    std::fs::write(&low_flow_in, patch_flow_lines(&cap_input, "0.5", "0.94"))
        .expect("写低流量输入失败");
    let high_flow = run_cli(&high_flow_in, "flow-cap-high");
    let low_flow = run_cli(&low_flow_in, "flow-cap-low");
    let high_rib = print_feed_after(
        first_layer_tower(&high_flow),
        "; === Diagonal Rib Start ===",
    );
    let low_rib = print_feed_after(first_layer_tower(&low_flow), "; === Diagonal Rib Start ===");
    assert!(
        high_rib < low_rib,
        "首层流量比改小后，斜肋体积流量速度上限应放宽：high={high_rib} low={low_rib}"
    );
    assert!(
        high_rib < 3000.0,
        "高流量时斜肋应被体积上限压到配置 3000 以下：{high_rib}"
    );
    assert!(
        (low_rib - 3000.0).abs() < 1e-6,
        "低流量时斜肋应回到原配置 F3000：{low_rib}"
    );

    for p in [
        &base_in,
        &initial_half_in,
        &filament_half_in,
        &high_flow_in,
        &low_flow_in,
    ] {
        let _ = std::fs::remove_file(p);
    }
}
