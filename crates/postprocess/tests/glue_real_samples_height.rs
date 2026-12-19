//! 真实样本逐块验收（51968.2 三份：223005 / 223324 / 223613；2026-12-20 对照：001652 / 002008）。
//!
//! 运行：`MKP_HEIGHT_SAMPLES=1 cargo test -p mkpse-postprocess --test glue_real_samples_height -- --nocapture`
//! 样本目录可用 `MKP_HEIGHT_SAMPLE_DIR` / `MKP_HEIGHT_SAMPLE_DIR_1220` 覆盖
//! （缺省 `~/Library/Application Support/SupportEase/user/gcode_history/2026-12-19` 与 `/2026-12-20`）。
//! 缺样本时跳过，不阻塞 CI。
//!
//! 验收口径与 `docs/GLUE-HEIGHT-STATE-MACHINE.md` 的机械性决策表一致：
//! - 圆弧后的 G1 从圆弧真实终点起算，旧产物的两条假斜线消失；
//! - 边缘抬起只受「边缘带开 + 未被支撑免抬抵消」决定；
//! - 压模型判定按真实圆弧采样，不再把边界弧误抬到模型间档；
//! - 段间空驶统一 Hop，空驶结束进入涂胶必须落回该段目标档（不能停在 Hop）；
//! - 关掉边缘带（EdgeLines=0/EdgeLift=0）不再让后续圆弧悬空。

use std::path::{Path, PathBuf};

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;
use postprocess::postproc::pass1::first_pass;

mod common;

fn sample_dir() -> PathBuf {
    std::env::var("MKP_HEIGHT_SAMPLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(
                "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-19",
            )
        })
}

fn sample_dir_1220() -> PathBuf {
    std::env::var("MKP_HEIGHT_SAMPLE_DIR_1220")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(
                "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-20",
            )
        })
}

fn read_case(dir: &Path, stem: &str) -> Option<(Vec<String>, Ir)> {
    let original = dir.join(format!("{stem}_original.gcode"));
    let meta = dir.join(format!("{stem}_meta.json"));
    if !original.is_file() || !meta.is_file() {
        return None;
    }
    let content: Vec<String> = std::fs::read_to_string(&original)
        .ok()?
        .lines()
        .map(|s| s.to_string())
        .collect();
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).ok()?).ok()?;
    let ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone()).ok()?;
    Some((content, ir))
}

fn run_ir(content: &[String], ir: &mut Ir) -> Vec<String> {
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

fn paint_blocks(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let t = l.trim();
        if t.starts_with(";MKP_BEGIN paint") {
            cur = Some(vec![l.clone()]);
            continue;
        }
        if t.starts_with(";MKP_END paint") {
            if let Some(b) = cur.take() {
                out.push(b);
            }
            continue;
        }
        if let Some(b) = cur.as_mut() {
            b.push(l.clone());
        }
    }
    out
}

fn block_by_paint_z(blocks: &[Vec<String>], z: f64) -> Option<&Vec<String>> {
    let needle = format!("z={z}");
    blocks.iter().find(|b| {
        b.first()
            .is_some_and(|l| l.starts_with(";MKP_BEGIN paint") && l.contains(&needle))
    })
}

/// 块内每条会动的 G1/G2/G3 行按其最近一次 `G1 Z` 计数的分布。
fn move_height_hist(block: &[String]) -> std::collections::BTreeMap<String, usize> {
    let mut hist = std::collections::BTreeMap::new();
    let mut cur_z = String::from("?");
    for l in block {
        let t = l.trim();
        if let Some(v) = t.strip_prefix("G1 Z") {
            cur_z = v.to_string();
        } else if (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
            && !t.starts_with("G1 F")
        {
            *hist.entry(cur_z.clone()).or_default() += 1;
        }
    }
    hist
}

fn keys(hist: &std::collections::BTreeMap<String, usize>) -> Vec<&str> {
    hist.keys().map(String::as_str).collect()
}

/// 某条 XY 行实际执行的 Z（最近一次 `G1 Z`）。
fn z_at(block: &[String], needle: &str) -> Option<f64> {
    let mut z = None;
    for l in block {
        let t = l.trim();
        if let Some(v) = t.strip_prefix("G1 Z") {
            if let Ok(v) = v.parse::<f64>() {
                z = Some(v);
            }
        } else if t.contains(needle) {
            return z;
        }
    }
    None
}

fn assert_z(block: &[String], needle: &str, want: f64, what: &str, stem: &str) {
    let got = z_at(block, needle);
    assert!(
        got.is_some_and(|z| (z - want).abs() < 1e-6),
        "{stem}: {what} ({needle}) 应为 Z={want}，实际 {got:?}"
    );
}

#[test]
fn three_51968_2_samples_have_clean_arc_paths_and_expected_heights() {
    if std::env::var("MKP_HEIGHT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let dir = sample_dir();
    let mut checked = 0;

    for stem in [
        "51968.2_20261219_223005",
        "51968.2_20261219_223324",
        "51968.2_20261219_223613",
    ] {
        let Some((content, mut ir)) = read_case(&dir, stem) else {
            println!("跳过：缺少样本 {stem} @ {}", dir.display());
            continue;
        };
        let edge_on = ir.glue.edge_lines > 0 && ir.glue.edge_lift > 0.0;
        let skip_on = ir.glue.edge_skip_enabled == Some(true);
        let edge_active = edge_on && !skip_on;

        let out = run_ir(&content, &mut ir);
        checked += 1;

        /* 1) 圆弧后的 G1 不能再被按旧坐标切成假弦（旧产物里的两条斜线）。 */
        for phantom in ["X119.335 Y108.918", "X119.237 Y109.064"] {
            assert!(
                !out.iter().any(|l| l.contains(phantom)),
                "{stem}: 不应再出现假斜线 {phantom}"
            );
        }

        let blocks = paint_blocks(&out);
        assert_eq!(
            blocks.len(),
            18,
            "{stem}: paint 块数应与 glueLayerCount 一致"
        );

        /* 2) z=1.3：允许的高度只有 land(5.15)/edge(5.65)/Hop(7.4)；
         *    免抬开或边缘带关时不得出现 5.65；Hop 只允许段间空驶，最多 2 条。 */
        let b13 = block_by_paint_z(&blocks, 1.3).expect("应有 paint z=1.3 块");
        let h13 = move_height_hist(b13);
        assert!(
            keys(&h13)
                .iter()
                .all(|k| ["5.15", "5.65", "7.4", "?"].contains(k)),
            "{stem} z=1.3 非法高度: {h13:?}"
        );
        if edge_active {
            assert!(
                h13.get("5.65").copied().unwrap_or(0) > 0,
                "{stem} z=1.3 边缘抬升应生效: {h13:?}"
            );
        } else {
            assert!(
                !h13.contains_key("5.65"),
                "{stem} z=1.3 不应出现边缘抬升: {h13:?}"
            );
        }
        assert!(
            h13.get("7.4").copied().unwrap_or(0) <= 2,
            "{stem} z=1.3 7.4 只应是段间空驶: {h13:?}"
        );

        /* 3) z=1.5：跳转后弧段不能停在 Hop(7.6)；允许 land/edge/Hop，Hop ≤ 2。 */
        let b15 = block_by_paint_z(&blocks, 1.5).expect("应有 paint z=1.5 块");
        let h15 = move_height_hist(b15);
        assert!(
            keys(&h15)
                .iter()
                .all(|k| ["5.35", "5.85", "7.6", "?"].contains(k)),
            "{stem} z=1.5 非法高度: {h15:?}"
        );
        if edge_active {
            assert!(
                h15.get("5.85").copied().unwrap_or(0) > 0,
                "{stem} z=1.5 边缘抬升应生效: {h15:?}"
            );
        } else {
            assert!(
                !h15.contains_key("5.85"),
                "{stem} z=1.5 不应出现边缘抬升: {h15:?}"
            );
        }
        assert!(
            h15.get("7.6").copied().unwrap_or(0) <= 2,
            "{stem} z=1.5 7.6 只应是段间空驶: {h15:?}"
        );

        /* 4) z=1.7：旧弦误判的边界弧不再被顶到 7.8；7.8 只允许段间空驶 ≤ 2。 */
        let b17 = block_by_paint_z(&blocks, 1.7).expect("应有 paint z=1.7 块");
        let h17 = move_height_hist(b17);
        assert!(
            keys(&h17)
                .iter()
                .all(|k| ["5.55", "6.05", "7.8", "?"].contains(k)),
            "{stem} z=1.7 非法高度: {h17:?}"
        );
        if edge_active {
            assert!(
                h17.get("6.05").copied().unwrap_or(0) > 0,
                "{stem} z=1.7 边缘抬升应生效: {h17:?}"
            );
        } else {
            assert!(
                !h17.contains_key("6.05"),
                "{stem} z=1.7 不应出现边缘抬升: {h17:?}"
            );
        }
        assert!(
            h17.get("7.8").copied().unwrap_or(0) <= 2,
            "{stem} z=1.7 7.8 只应是段间空驶: {h17:?}"
        );

        /* 5) z=2.3：涂胶弧按 Land(6.15)，边缘带开启时外沿抬到 Edge(6.65)；
         *    段间空驶统一 Hop(8.4)，三种设置结果一致。 */
        let b23 = block_by_paint_z(&blocks, 2.3).expect("应有 paint z=2.3 块");
        let h23 = move_height_hist(b23);
        let allowed23: &[&str] = if edge_active {
            &["6.15", "6.65", "8.4", "?"]
        } else {
            &["6.15", "8.4", "?"]
        };
        assert!(
            keys(&h23).iter().all(|k| allowed23.contains(k)),
            "{stem} z=2.3 非法高度: {h23:?}"
        );
        if edge_active {
            assert!(
                h23.get("6.65").copied().unwrap_or(0) > 0,
                "{stem} z=2.3 边缘抬升应生效: {h23:?}"
            );
        } else {
            assert!(
                !h23.contains_key("6.65"),
                "{stem} z=2.3 不应出现边缘抬升: {h23:?}"
            );
        }
        assert_eq!(
            h23.get("8.4").copied().unwrap_or(0),
            1,
            "{stem} z=2.3 段间空驶数应一致: {h23:?}"
        );
        assert!(
            h23.get("6.15").copied().unwrap_or(0) >= 20,
            "{stem} z=2.3 绝大多数涂胶移动应落在 Land: {h23:?}"
        );
        assert_z(b23, "G1 X125.91 Y115.051", 8.4, "z=2.3 段间空驶", stem);
        println!("{stem}: 18 块 · z=1.3 {h13:?} · z=1.5 {h15:?} · z=1.7 {h17:?} · z=2.3 {h23:?}");
    }

    assert!(
        checked > 0 || std::env::var("MKP_HEIGHT_SAMPLE_DIR").is_ok(),
        "没有可用样本: {}",
        dir.display()
    );
}

/// 一份 paint 块里真正落在 Land 之上的涂胶行数（按速度区分涂胶与空走）。
fn high_glue_moves(block: &[String]) -> usize {
    let Some(hdr) = block.first() else {
        return 0;
    };
    let Some(zc) = hdr
        .split("z=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<f64>().ok())
    else {
        return 0;
    };
    let land = zc + 3.85;
    let mut z: Option<f64> = None;
    let mut f: Option<f64> = None;
    let mut high = 0;
    for t in block.iter().skip(1) {
        if let Some(v) = t.strip_prefix("G1 Z") {
            z = v.parse().ok();
        } else if let Some(v) = t.strip_prefix("G1 F") {
            f = v.parse().ok();
        } else if (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
            && t.contains('X')
            && t.contains('Y')
            && f.is_some_and(|v| v <= 10000.0)
            && z.is_some_and(|v| v - land > 0.01)
        {
            high += 1;
        }
    }
    high
}

/// 2026-12-20 两份对照（001652 熨烫开 / 002008 熨烫关）：
/// 被转移空走丢掉的熨烫圆弧必须保留，不能再从旧空走点直连到下一条 G1 终点。
/// 注：Overhang wall 纳入模型白名单后，z=1.1 块有 1 条 Support interface 路径
/// 因同层 Overhang wall 触发模型保护（SupportInterface 不休眠），属于预期保护。
#[test]
fn twelve_twenty_samples_keep_ironing_arcs_without_fake_diagonals() {
    if std::env::var("MKP_HEIGHT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let dir = sample_dir_1220();
    let mut checked = 0;
    for stem in ["51968.2_20261220_001652", "51968.2_20261220_002008"] {
        let Some((content, mut ir)) = read_case(&dir, stem) else {
            println!("跳过：缺少样本 {stem} @ {}", dir.display());
            continue;
        };
        let out = run_ir(&content, &mut ir);
        checked += 1;
        let blocks = paint_blocks(&out);
        assert_eq!(blocks.len(), 18, "{stem}: paint 块数应为 18");
        let high: usize = blocks.iter().map(|b| high_glue_moves(b)).sum();
        assert_eq!(
            high, 1,
            "{stem}: 只应有 Overhang wall 触发的那 1 条 Support interface 模型保护行"
        );
        let b11 = block_by_paint_z(&blocks, 1.1).expect("应有 paint z=1.1 块");
        assert_eq!(high_glue_moves(b11), 1);
        assert!(
            b11.iter().any(|l| l.contains("G1 X120.759 Y115.789")),
            "{stem}: 应保留 Overhang wall 旁受保护的 Support interface 行"
        );

        if stem.ends_with("001652") {
            let b27 = block_by_paint_z(&blocks, 2.7).expect("应有 paint z=2.7 块");
            let arc_pos = b27
                .iter()
                .position(|l| l.trim().starts_with("G2 X125.585 Y108.621"))
                .expect("被转移空走丢掉的 G2 熨烫圆弧应恢复输出");
            let g1_pos = b27
                .iter()
                .position(|l| l.trim().starts_with("G1 X125.354 Y108.291"))
                .expect("后续 G1 应保留");
            assert!(
                arc_pos < g1_pos,
                "G2 圆弧必须先于后续 G1 输出: arc={arc_pos} g1={g1_pos}"
            );
            assert!(
                b27[g1_pos - 1].starts_with("G2 X125.585 Y108.621"),
                "G1 前应紧接真实圆弧，而不是从空走点直连: {}",
                b27[g1_pos - 1]
            );
            assert!(
                !b27[g1_pos - 1].starts_with("G1 X126.925 Y115.473"),
                "不得从旧空走点直连新终点"
            );
        }
    }
    assert!(
        checked > 0 || std::env::var("MKP_HEIGHT_SAMPLE_DIR_1220").is_ok(),
        "没有可用样本: {}",
        dir.display()
    );
}

struct GlueStats {
    moves: usize,
    len: f64,
    bbox: Option<(f64, f64, f64, f64)>,
    heights: std::collections::BTreeMap<String, usize>,
}

/// 只统计涂胶移动（速度 ≤ 10000）的数量、弦长、XY 包围盒与高度分布。
fn glue_stats(block: &[String]) -> GlueStats {
    let mut moves = 0usize;
    let mut len = 0.0f64;
    let mut pen: Option<(f64, f64)> = None;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let mut heights = std::collections::BTreeMap::new();
    let mut z: Option<f64> = None;
    let mut f: Option<f64> = None;
    for t in block.iter().skip(1) {
        if let Some(v) = t.strip_prefix("G1 Z") {
            z = v.parse().ok();
        } else if let Some(v) = t.strip_prefix("G1 F") {
            f = v.parse().ok();
        } else if (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
            && t.contains('X')
            && t.contains('Y')
        {
            let mut x = None;
            let mut y = None;
            for tok in t.split_whitespace() {
                if let Some(v) = tok.strip_prefix('X') {
                    x = v.parse::<f64>().ok();
                } else if let Some(v) = tok.strip_prefix('Y') {
                    y = v.parse::<f64>().ok();
                }
            }
            let (Some(x), Some(y)) = (x, y) else { continue };
            if f.is_some_and(|v| v <= 10000.0) {
                moves += 1;
                if let Some(p) = pen {
                    len += ((x - p.0).powi(2) + (y - p.1).powi(2)).sqrt();
                }
                pen = Some((x, y));
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                if let Some(zv) = z {
                    *heights.entry(format!("{zv:.2}")).or_insert(0) += 1;
                }
            } else {
                pen = None;
            }
        }
    }
    GlueStats {
        moves,
        len,
        bbox: (moves > 0).then_some((min_x, max_x, min_y, max_y)),
        heights,
    }
}

/// 013134 目标层：支撑面特征内含 WIPE_START 后仍有大量路径，且上方模型外轮廓是
/// Overhang wall。修复 trim_end_idx 与模型白名单后，z=1.3 块应从仅中心两个小岛
/// 恢复到模型接触区范围内的支撑面（含 SI #1/#2 后半段与外圈）。
#[test]
fn sample_013134_recovers_outer_support_face() {
    if std::env::var("MKP_HEIGHT_SAMPLES").ok().as_deref() != Some("1") {
        return;
    }
    let dir = sample_dir_1220();
    let stem = "51968.2_20261220_013134";
    let Some((content, mut ir)) = read_case(&dir, stem) else {
        println!("跳过：缺少样本 {stem} @ {}", dir.display());
        return;
    };
    let out = run_ir(&content, &mut ir);
    let blocks = paint_blocks(&out);
    assert_eq!(blocks.len(), 18, "{stem}: 应有 18 个 paint 块");
    let b13 = block_by_paint_z(&blocks, 1.3).expect("应有 paint z=1.3 块");
    let stats = glue_stats(b13);
    assert!(
        stats.moves >= 150,
        "z=1.3 涂胶移动应恢复（旧 45 条）: moves={} heights={:?}",
        stats.moves,
        stats.heights
    );
    assert!(
        stats.len >= 35.0,
        "z=1.3 涂胶长度应恢复（旧约 10.4mm）: len={:.2}",
        stats.len
    );
    let (min_x, max_x, min_y, max_y) = stats.bbox.expect("应有涂胶移动");
    assert!(
        min_x <= 113.0 && max_x >= 123.5 && min_y <= 84.7 && max_y >= 99.7,
        "z=1.3 涂胶包围盒应覆盖模型接触区与外圈: ({min_x:.3},{max_x:.3},{min_y:.3},{max_y:.3})"
    );
    let keys: Vec<&str> = stats.heights.keys().map(String::as_str).collect();
    assert!(
        keys.iter().all(|k| ["5.15", "5.65"].contains(k)),
        "z=1.3 涂胶高度应只有 Land/EdgeLift: {:?}",
        stats.heights
    );
    assert!(stats.heights.get("5.65").copied().unwrap_or(0) > 0);
    for needle in ["X123.168 Y", "X112.987 Y", "X113.741 Y96"] {
        assert!(
            b13.iter().any(|l| l.contains(needle)),
            "z=1.3 块应恢复被截断/外圈路径 {needle}"
        );
    }
}
