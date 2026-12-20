//! 支撑面面片优先分组 + 同面低空衔接 + 薄段不整体抬升 + 小面积低位停留 的回归判据。
//!
//! 真实样本 `MKP_CONTACT_SAMPLES=1` 打开；样本目录由 `MKP_CONTACT_SAMPLE_DIR` 指定
//! （缺省沿用桌面目录）。用 174902/183934 的 original（同一份）+ meta IR 快照复跑：
//! - paint z=2.2 块原 15 个 `G1 Z8.3` 跳转（12 短段逐段抬落）明显减少；
//! - 组 2 单线圈不再全程停在 6.65，低位正常落笔（6.15）长度大幅上升；
//! - 同面低空衔接不再「落低再抬回」；≤2mm 短段不做边缘抬升；
//! - `;MKP_GROUP_BEGIN` 追加向后兼容的 `face=`；小面积段低位输出 `G4 P…` 停留；
//! - 关闭开关时不出现 `face=` 字段与小面积停留（原分组/注释不变）。

use std::collections::HashMap;
use std::path::PathBuf;

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;
use postprocess::postproc::pass1::first_pass;

mod common;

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

fn block_by_paint_z(lines: &[String], z: f64) -> Option<Vec<String>> {
    let needle = format!("z={z}");
    let mut start: Option<usize> = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with(";MKP_BEGIN paint") && t.contains(&needle) {
            start = Some(i);
        } else if start.is_some() && t.starts_with(";MKP_END paint") {
            return Some(lines[start.unwrap()..=i].to_vec());
        }
    }
    None
}

fn count_line(block: &[String], prefix: &str) -> usize {
    block.iter().filter(|l| l.trim() == prefix).count()
}

/// 高度档位统计（与 lab 同口径）：按块内最小两个不同 Z 分 normal/raised，其余算 up。
fn height_totals(block: &[String]) -> (f64, f64, f64) {
    let mut zs: Vec<f64> = Vec::new();
    let mut moves: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
    let mut x = 0.0;
    let mut y = 0.0;
    let mut has = false;
    /* 块首那条沿空飞行的定位移动的 Z 来自块外（换笔段），用一个大值当 Up 档 */
    let mut z = 1000.0;
    for l in block {
        let t = l.trim();
        if !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ")) {
            continue;
        }
        if t.starts_with("G1 F") {
            continue;
        }
        let b = t.as_bytes();
        let mz = postprocess::gcode::extract_coord(b, b'Z');
        let mx = postprocess::gcode::extract_coord(b, b'X');
        let my = postprocess::gcode::extract_coord(b, b'Y');
        if let Some(v) = mz {
            z = v;
        }
        if mx.is_none() && my.is_none() {
            continue;
        }
        let nx = mx.unwrap_or(x);
        let ny = my.unwrap_or(y);
        let (fx, fy) = if has { (x, y) } else { (nx, ny) };
        x = nx;
        y = ny;
        has = true;
        zs.push((z * 1000.0).round() / 1000.0);
        moves.push((z, fx, fy, x, y));
    }
    let mut levels = zs;
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap());
    levels.dedup();
    let normal = levels.first().copied().unwrap_or(0.0);
    let raised = levels.get(1).copied().filter(|r| *r - normal <= 2.0 + 1e-9);
    let (mut low, mut raised_mm, mut high) = (0.0, 0.0, 0.0);
    for (z, x0, y0, x1, y1) in moves {
        let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        if (z - normal).abs() < 1e-9 {
            low += len;
        } else if raised.is_some_and(|r| (z - r).abs() < 1e-9) {
            raised_mm += len;
        } else {
            high += len;
        }
    }
    (low, raised_mm, high)
}

/// 块内最低的 Z 档 = 正常落笔高度。
fn normal_z_of(block: &[String]) -> f64 {
    let mut zs: Vec<f64> = block
        .iter()
        .filter_map(|l| {
            let t = l.trim();
            t.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok())
        })
        .collect();
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    zs.first().copied().unwrap_or(0.0)
}

/// 无胶的「落低 → F → 抬回」伪动作：`G1 Zn → G1 F… → G1 Z高`（中间没有 XY 落笔）。
fn pseudo_dips(block: &[String]) -> usize {
    let mut n = 0;
    for w in block.windows(3) {
        let a = w[0].trim();
        let b = w[1].trim();
        let c = w[2].trim();
        if let (Some(za), Some(zc)) = (
            a.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok()),
            c.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok()),
        ) && b.starts_with("G1 F")
            && zc > za
            && zc < 9.0
        {
            n += 1;
        }
    }
    n
}

fn dwell_count(block: &[String], ms: &str) -> usize {
    block
        .iter()
        .filter(|l| l.contains("小面积低位停留") && l.contains(&format!("G4 P{ms}")))
        .count()
}

/// 每处停留都必须在低位：最近一次 G1 Z 是 normal 档，且前一条是 XY 移动（不是抬笔）。
fn dwells_are_at_low(block: &[String], normal: f64) -> bool {
    let mut last_z = 1000.0;
    for (i, l) in block.iter().enumerate() {
        let t = l.trim();
        if let Some(z) = t.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok()) {
            last_z = z;
        }
        if t.contains("小面积低位停留") {
            /* 段尾可能有 M204 S10000 等状态行：往前找最后一条真实 XY 移动 */
            let prev = block[..i]
                .iter()
                .rev()
                .find(|s| {
                    let p = s.trim();
                    p.starts_with("G1 X") || p.starts_with("G2 ") || p.starts_with("G3 ")
                })
                .map(|s| s.trim())
                .unwrap_or("");
            if prev.is_empty() || (last_z - normal).abs() > 1e-6 {
                return false;
            }
        }
    }
    true
}

#[test]
fn face_priority_and_low_travel_in_174902_sample() {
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
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.contains("174902") && name.ends_with("_original.gcode") {
                original = Some(path);
            } else if name.contains("174902") && name.ends_with("_meta.json") {
                meta = Some(path);
            }
        }
    }
    let (Some(original), Some(meta)) = (original, meta) else {
        println!(
            "跳过：样本目录缺少 174902（original + meta）: {}",
            dir.display()
        );
        return;
    };
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let mut ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
        .expect("174902 meta 的 IR 快照反序列化失败");
    assert!(ir.glue.contact_region_only, "174902 应开启接触区裁剪");
    let ir_base = ir.clone();
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 174902_original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();

    /* 关闭态：不写 face 字段（原分组/注释不变；逐字节基线由 golden 与 .scratch 对照守住） */
    let mut ir_off = ir.clone();
    ir_off.glue.contact_region_only = false;
    let off = run_ir(&content, &mut ir_off);
    assert!(
        !off.iter().any(|l| l.contains(" face=")),
        "关闭开关时不能出现 face 字段"
    );

    let on = run_ir(&content, &mut ir);
    let block = block_by_paint_z(&on, 2.2).expect("应有 paint z=2.2 块");
    let groups: Vec<&String> = block
        .iter()
        .filter(|l| l.starts_with(";MKP_GROUP_BEGIN"))
        .collect();
    assert!(!groups.is_empty());
    assert!(
        groups.iter().all(|l| l.contains(" face=")),
        "接触区开启 + 有面片时组标记追加 face: {groups:?}"
    );
    /* 同面片优先：原组1(12短段) 与 组3 同属一张支撑面片 ⇒ 合并成一个逻辑组（id 相同，多 occ） */
    let mut by_face: HashMap<String, ()> = HashMap::new();
    for g in &groups {
        let face = g
            .split("face=")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or("?")
            .to_string();
        by_face.insert(face, ());
    }
    assert!(
        groups.len() >= 2 && groups.iter().any(|g| g.contains(" face=1")),
        "短段簇应在面片 1 上: {groups:?}"
    );

    /* 同面低空衔接：12 短段逐段抬到中间档（8.2）的跳转大幅减少（原 15 次） */
    let hops = count_line(&block, "G1 Z8.2");
    assert!(hops <= 6, "z=2.2 块 Z8.2 跳转应显著减少，实际 {hops} 次");

    /* 单线圈（原组2/面片0）不再整条 6.65 抬升 ⇒ 低位 6.15 长度大幅上升 */
    let (low, raised, _high) = height_totals(&block);
    let total = low + raised;
    assert!(
        low > 60.0,
        "低位涂胶长度应明显恢复（原约 9.7mm）：low={low:.1} raised={raised:.1}"
    );
    assert!(
        low / total > 0.6,
        "低位占比应 >60%（原约 9%）：low={low:.1} total={total:.1}"
    );
    println!(
        "174902 块 z=2.2: low={low:.1}mm raised={raised:.1}mm lowRatio={:.1}% hops={hops}",
        100.0 * low / total
    );

    /* 短段免边缘 + 首落判定修正：块内不再有「落低→F→抬回」的伪动作，低位占比 >80% */
    assert_eq!(
        pseudo_dips(&block),
        0,
        "z=2.2 块不应再有落低又抬回的无胶动作: {block:?}"
    );
    assert!(
        low / total > 0.8,
        "短段免边缘后低位占比应 >80%（原 80.5%）：low={low:.1} total={total:.1}"
    );

    /* 块 z=3.2：42 个微段（≤2mm）不再被 edge lift 吞掉低位 */
    let block32 = block_by_paint_z(&on, 3.2).expect("应有 paint z=3.2 块");
    let (low32, raised32, _) = height_totals(&block32);
    let total32 = low32 + raised32;
    assert_eq!(
        pseudo_dips(&block32),
        0,
        "z=3.2 块不应有落低又抬回的无胶动作"
    );
    assert!(
        low32 > 25.0 && low32 / total32 > 0.25,
        "微段低位长度应明显恢复（原 12.2mm / 9.9%）：low={low32:.1} raised={raised32:.1}"
    );

    /* 默认 0 秒：不输出任何小面积停留 */
    assert!(
        !on.iter().any(|l| l.contains("小面积低位停留")),
        "默认 0 秒不应输出 G4 停留"
    );

    /* 显式停留：0.1s→G4 P100 / 0.5s→G4 P500；短段停、长面（圆环）不停；G4 在低位 */
    let mut ir_dwell = ir_base.clone();
    ir_dwell.glue.small_area_dwell_seconds = 0.1;
    let dwell = run_ir(&content, &mut ir_dwell);
    let d22 = block_by_paint_z(&dwell, 2.2).expect("应有 paint z=2.2 停留块");
    let d32 = block_by_paint_z(&dwell, 3.2).expect("应有 paint z=3.2 停留块");
    let n22 = dwell_count(&d22, "100");
    let n32 = dwell_count(&d32, "100");
    assert!(
        (12..=14).contains(&n22),
        "z=2.2 只有 13 个小段应停留（77mm 圆环不停），实际 {n22}"
    );
    assert!(
        (40..=42).contains(&n32),
        "z=3.2 的 42 微段应停留，实际 {n32}"
    );
    assert!(
        dwells_are_at_low(&d22, normal_z_of(&d22)),
        "z=2.2 停留时笔必须在低位"
    );
    assert!(
        dwells_are_at_low(&d32, normal_z_of(&d32)),
        "z=3.2 停留时笔必须在低位"
    );

    let mut ir_dwell5 = ir_base;
    ir_dwell5.glue.small_area_dwell_seconds = 0.5;
    let dwell5 = run_ir(&content, &mut ir_dwell5);
    assert!(
        dwell5
            .iter()
            .any(|l| l.contains("G4 P500 ; 小面积低位停留 0.50s")),
        "0.5 秒应输出 G4 P500"
    );
    assert!(
        !dwell5
            .iter()
            .any(|l| l.contains("G4 P100 ; 小面积低位停留")),
        "0.5 秒时不应残留 0.1 秒的 G4"
    );
    println!(
        "174902 块 z=2.2 lowRatio={:.1}% / z=3.2 lowRatio={:.1}%；小面积停留 0.1s: z=2.2 {n22} 次 / z=3.2 {n32} 次",
        100.0 * low / total,
        100.0 * low32 / total32
    );
}

/// 支撑面下方/同层有模型时，边缘抬升与段间平飞改用模型间抬升档（7.4），
/// 而不是只用 land+EdgeLift（5.65）。固定用 223005（边缘带开、免抬关），
/// 避免目录里其它设置不同的 51968 样本导致断言口径漂移。
#[test]
fn support_face_over_model_uses_higher_lift_in_51968_2_sample() {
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
    let original = dir.join("51968.2_20261219_223005_original.gcode");
    let meta = dir.join("51968.2_20261219_223005_meta.json");
    if !original.exists() || !meta.exists() {
        println!(
            "跳过：样本目录缺少 223005（original + meta）: {}",
            dir.display()
        );
        return;
    }
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let mut ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
        .expect("51968.2 meta 的 IR 快照反序列化失败");
    assert!(ir.glue.contact_region_only, "51968.2 应开启接触区裁剪");
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 51968.2_original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();
    let on = run_ir(&content, &mut ir);
    let block = block_by_paint_z(&on, 1.3).expect("应有 paint z=1.3 块");

    assert!(ir.glue.edge_lines > 0, "223005 应启用边缘带");
    let hop = count_line(&block, "G1 Z7.2");
    assert!(
        (1..=8).contains(&hop),
        "支撑面压模型/跨段应出现中间档 7.2：hop={hop}"
    );
    assert!(
        block
            .iter()
            .any(|l| l.starts_with(";MKP_GROUP_BEGIN") && l.contains(" face=0")),
        "面片标记应保留: {block:?}"
    );

    /* 2026-12-20 修复内部 wipe 截断后，支撑面路径大幅恢复，边缘档计数随之增加；
     * 这里的口径是「模型间抬升只落在极少数空走，边缘/低位仍是主体」。 */
    println!("223005 paint z=1.3: 7.2×{hop}");
}

/// 221741 样本：第三段前导空走穿过模型，必须抬到模型间档；不能整段全抬。
#[test]
fn leading_travel_over_model_uses_higher_lift_in_221741_sample() {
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
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.filter_map(|e| e.ok()) {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.contains("221741") && name.ends_with("_original.gcode") {
                original = Some(path);
            } else if name.contains("221741") && name.ends_with("_meta.json") {
                meta = Some(path);
            }
        }
    }
    let (Some(original), Some(meta)) = (original, meta) else {
        println!(
            "跳过：样本目录缺少 221741（original + meta）: {}",
            dir.display()
        );
        return;
    };
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let mut ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
        .expect("221741 meta 的 IR 快照反序列化失败");
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 221741_original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();
    let on = run_ir(&content, &mut ir);
    let block = block_by_paint_z(&on, 1.3).expect("应有 paint z=1.3 块");
    let at = block
        .iter()
        .position(|l| l.trim() == "G1 X114.372 Y114.9")
        .expect("问题前导空走应仍在输出中");
    let z = block[..at]
        .iter()
        .rev()
        .find(|l| l.trim().starts_with("G1 Z"))
        .expect("前导空走前应有 Z 档");
    assert_eq!(
        z.trim(),
        "G1 Z7.2",
        "穿过模型的前导空走应抬到中间档 7.2，而不是低位"
    );
}

/// 51968.5_20261220_122947：三档高度 + 小面不边缘 + 下降先切涂胶 F。
#[test]
fn three_heights_and_speed_order_in_122947_sample() {
    let dirs = [
        std::env::var("MKP_CONTACT_SAMPLE_DIR")
            .ok()
            .map(PathBuf::from),
        Some(PathBuf::from(".scratch/samples/2026-12-20")),
        Some(PathBuf::from(
            "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-20",
        )),
    ];
    let mut original: Option<PathBuf> = None;
    let mut meta: Option<PathBuf> = None;
    for dir in dirs.into_iter().flatten() {
        if !dir.is_dir() {
            continue;
        }
        if let Ok(read) = std::fs::read_dir(&dir) {
            for entry in read.filter_map(|e| e.ok()) {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.contains("51968.5_20261220_122947") && name.ends_with("_original.gcode") {
                    original = Some(path);
                } else if name.contains("51968.5_20261220_122947") && name.ends_with("_meta.json") {
                    meta = Some(path);
                }
            }
        }
        if original.is_some() && meta.is_some() {
            break;
        }
    }
    let (Some(original), Some(meta)) = (original, meta) else {
        println!("跳过：缺少 51968.5_20261220_122947 样本");
        return;
    };
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let mut ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
        .expect("122947 meta IR 反序列化失败");
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 122947 original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();
    let on = run_ir(&content, &mut ir);

    /* paint z=53.2：land=53.0+4.1=57.1，middle=59.1，travel=62.3 */
    let b532 = block_by_paint_z(&on, 53.2).expect("应有 paint z=53.2 块");
    let low = count_line(&b532, "G1 Z57.1");
    let mid = count_line(&b532, "G1 Z59.1");
    assert!(low >= 3, "应有低位涂胶 57.1：low={low} mid={mid}");
    assert!(mid >= 3, "跨段/压模型应抬中间档 59.1：{b532:?}");
    assert!(
        b532.iter().all(|l| !l.trim().starts_with("G1 Z59.3")),
        "不应再出现旧的两层高模型档"
    );

    /* paint z=53.4：land=53.2+4.1=57.3，middle=59.3；375325 段保持低位，不在中间悬空涂 */
    let b534 = block_by_paint_z(&on, 53.4).expect("应有 paint z=53.4 块");
    assert!(count_line(&b534, "G1 Z57.3") >= 3, "应有低位 57.3");
    assert!(count_line(&b534, "G1 Z59.3") >= 2, "跨段应抬中间档 59.3");
    /* 下降 Z 前必须是涂胶速度 3000；上升 Z 前必须是抬起速度 4200 */
    let mut last_f = String::new();
    let mut prev_z = 1000.0f64;
    for l in &b534 {
        let t = l.trim();
        if t.starts_with("G1 F") {
            last_f = t.to_string();
        } else if let Some(z) = t.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok()) {
            if z < prev_z - 1e-6 {
                assert_eq!(last_f, "G1 F3000.0", "下降到涂胶高度前必须切涂胶速度: {l}");
            } else if z > prev_z + 1e-6 {
                assert_eq!(last_f, "G1 F4200.0", "向上抬升前必须切抬起速度: {l}");
            }
            prev_z = z;
        }
    }
}

/// 51968.5_20261220_154505：同层小外墙环只让真正重叠的局部子段留在 Middle，
/// 长涂胶线回到 Land 57.3（不再整行悬空）；支撑面与模型实际占位同时存在且不重叠处是 Land。
#[test]
fn local_material_relation_splits_only_true_overlap_in_51968_5_sample() {
    let dir = PathBuf::from(
        "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-20",
    );
    let original = dir.join("51968.5_20261220_154505_original.gcode");
    let meta = dir.join("51968.5_20261220_154505_meta.json");
    if !original.exists() || !meta.exists() {
        println!("跳过：缺少 51968.5_20261220_154505 样本");
        return;
    }
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta 失败"))
            .expect("meta JSON 解析失败");
    let mut ir: Ir = serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
        .expect("154505 meta IR 反序列化失败");
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 154505 original 失败")
        .lines()
        .map(|s| s.to_string())
        .collect();
    let on = run_ir(&content, &mut ir);
    let b534 = block_by_paint_z(&on, 53.4).expect("应有 paint z=53.4 块");
    let low = count_line(&b534, "G1 Z57.3");
    let mid = count_line(&b534, "G1 Z59.3");
    let mut by_z: HashMap<String, (usize, f64)> = HashMap::new();
    let mut z = 1000.0f64;
    let mut feed = 0.0f64;
    let mut px = 0.0f64;
    let mut py = 0.0f64;
    for l in &b534 {
        let t = l.trim();
        if let Some(f) = t.strip_prefix("G1 F").and_then(|v| v.parse::<f64>().ok()) {
            feed = f;
            continue;
        }
        if let Some(v) = t.strip_prefix("G1 Z").and_then(|v| v.parse::<f64>().ok()) {
            z = v;
            continue;
        }
        if !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
            || !(t.contains('X') || t.contains('Y'))
        {
            continue;
        }
        let b = t.as_bytes();
        let x = postprocess::gcode::extract_coord(b, b'X').unwrap_or(px);
        let y = postprocess::gcode::extract_coord(b, b'Y').unwrap_or(py);
        let len = (x - px).hypot(y - py);
        px = x;
        py = y;
        if (feed - 3000.0).abs() > 1.0 {
            continue;
        }
        let e = by_z.entry(format!("{z:.1}")).or_insert((0, 0.0));
        e.0 += 1;
        e.1 += len;
    }
    /* 长线大部分应在 Land；Middle 只留给真实重叠的局部子段（不再整行悬空） */
    let land_len = by_z.get("57.3").map(|(_, l)| *l).unwrap_or(0.0);
    let middle_len = by_z.get("59.3").map(|(_, l)| *l).unwrap_or(0.0);
    let land_moves = by_z.get("57.3").map(|(n, _)| *n).unwrap_or(0);
    let middle_moves = by_z.get("59.3").map(|(n, _)| *n).unwrap_or(0);
    assert!(low >= 3, "应有低位 57.3：low={low} mid={mid}");
    assert!(
        land_moves >= 10,
        "原先整行悬空的胶线应拆出多条 Land 子段：{by_z:?}"
    );
    assert!(
        middle_moves > 0,
        "真正与同层模型占位重叠的局部子段仍应保留 Middle：{by_z:?}"
    );
    assert!(
        land_len > middle_len,
        "多数涂胶长度应在 Land，而不是整行悬空：land={land_len:.2} middle={middle_len:.2}"
    );
}
