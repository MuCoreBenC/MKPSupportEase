//! 擦料塔的 Z 连续性：**片与片首尾相接、不超过一片的上限、涂胶层必须齐平**。
//!
//! 三条判据各自的来历：
//!
//! 1. **片高 = 与上一片的真实 Z 差**。旧实现按「名义层高」自己往上记账，Z 却打在
//!    模型层顶上，于是相邻两片之间留下 0.1~0.26mm 的空气缝（实测一份 323 层的样件：
//!    141 对里有 31 对悬空、整根塔累计 5.38mm 空隙），预览里看就是一摞互不相连的薄环。
//! 2. **单片不超过 0.7×喷嘴**。超过就不是「一片」了，打出来是虚的、层间会裂。
//! 3. **涂胶层必须齐平**。塔只服务「落笔 → 涂胶 → 收笔 → 打塔」这一串，喷嘴得在
//!    同一个高度上把这一串走完；差一点就多一次 Z 往返，料也抹在塔的侧壁上。
//!
//! 不再要求「每一层都有一片」：快速档会把没有涂胶的几层合成一片（`plan_converge`），
//! 中间那些片的 Z 本来就落在两层之间 —— 拿「预览层表多几行」换「塔片更粗、收口更准」。
//!
//! 反空转：抽掉中间一整层（模型 Z 一次跳 0.4），台阶必须被拆开、不许一整片打满，
//! 也不许报塔层高告警。没有它的话，上面几条在「压根没出片」的输入上也会绿。

use std::path::PathBuf;
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mkpse-pp")
}

fn golden_input() -> PathBuf {
    repo_root().join("tests/golden/42274.2.gcode")
}

fn config_a1() -> PathBuf {
    repo_root().join("tests/fixtures/config/A1.toml")
}

/// 跑一次 `run`，返回（产物文本，stdout+stderr）。
fn run(input: &std::path::Path, tag: &str) -> (String, String) {
    let out_path = std::env::temp_dir().join(format!("mkpse-pp-tower-{tag}.gcode"));
    let _ = std::fs::remove_file(&out_path);
    let out: Output = Command::new(bin())
        .arg("run")
        .arg(input)
        .arg("-c")
        .arg(config_a1())
        .arg("-o")
        .arg(&out_path)
        .output()
        .expect("CLI 二进制必须能起来");
    assert_eq!(
        out.status.code(),
        Some(0),
        "run 应当成功；stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&out_path).expect("输出文件应当存在");
    // 统计（含「警告 N 条」）走 stderr；两股都收，判据才看得到。
    let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&out.stderr));
    (text, said)
}

/// 一层塔片：本层 Z、片头声明的层高、塔自己落笔的 Z。
#[derive(Debug)]
struct Slice {
    layer_z: f64,
    declared_lh: f64,
    tower_z: f64,
}

/// 从成品里按顺序取出每一层与其塔片。
///
/// 片高写在**块头**（`;Tower_Layer_Gcode` 之前那一条 `; LAYER_HEIGHT:`），
/// 不是块内 —— 块内第一条已经是模板自己的 `G92 E0`。
fn tower_slices(gcode: &str) -> Vec<Slice> {
    let mut out = Vec::new();
    let mut layer_z: Option<f64> = None;
    let mut pending_lh: Option<f64> = None;
    let mut inside = false;
    let mut tower_z = None;

    for line in gcode.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("; Z_HEIGHT:") {
            layer_z = rest.trim().parse::<f64>().ok();
            continue;
        }
        if trimmed == ";Tower_Layer_Gcode" {
            inside = true;
            tower_z = None;
            continue;
        }
        if trimmed == ";Tower_Layer_Gcode Finished" {
            inside = false;
            out.push(Slice {
                layer_z: layer_z.expect("塔片必须在某一层之内"),
                declared_lh: pending_lh.expect("塔片头必须写层高"),
                tower_z: tower_z.expect("塔片必须写 `;Tower Z`"),
            });
            continue;
        }
        if inside {
            if trimmed.contains(";Tower Z") {
                tower_z = trimmed
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .find_map(|tok| tok.strip_prefix('Z'))
                    .and_then(|v| v.parse::<f64>().ok());
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("; LAYER_HEIGHT:") {
            pending_lh = rest.trim().parse::<f64>().ok();
        }
    }
    out
}

/// 模型层的 Z 序列（`; Z_HEIGHT:` 那一列）。
fn layer_zs(gcode: &str) -> Vec<f64> {
    gcode
        .lines()
        .filter_map(|l| l.trim().strip_prefix("; Z_HEIGHT:"))
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .collect()
}

/// 塔片层高上限：0.7 × 喷嘴。fixture 是 A1（0.4 喷嘴）⇒ 0.28。
const MAX_LH: f64 = 0.28;

/// 全部涂胶层的层顶（`;MKP_BEGIN paint … z=<层顶>`，升序去重）。
fn glue_tops(gcode: &str) -> Vec<f64> {
    let mut v: Vec<f64> = gcode
        .lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix(";MKP_BEGIN paint ")?;
            rest.split_whitespace()
                .find_map(|tok| tok.strip_prefix("z="))
                .and_then(|v| v.parse::<f64>().ok())
        })
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup_by(|a, b| (*a - *b).abs() <= 1e-3);
    v
}

/// 最后一次涂胶所在层的层顶。
fn last_glue_z(gcode: &str) -> f64 {
    glue_tops(gcode).last().copied().unwrap_or(0.0)
}

#[test]
fn slices_touch_and_glue_layers_land_on_top() {
    let (gcode, stdout) = run(&golden_input(), "same");
    let layers = layer_zs(&gcode);
    let slices = tower_slices(&gcode);
    let glue_top = last_glue_z(&gcode);
    let glues = glue_tops(&gcode);

    assert!(layers.len() > 10, "样本层数太少，判据没有意义");
    assert!(glue_top > 0.0, "样本里应当有涂胶事件");
    assert!(!slices.is_empty(), "样本里应当出塔片");

    // ① 片高 = 与上一片的真实 Z 差，且不超过一片的上限。
    for pair in slices.windows(2) {
        let dz = pair[1].tower_z - pair[0].tower_z;
        assert!(
            dz > 0.0,
            "塔片 Z 必须往前走：{} → {}",
            pair[0].tower_z,
            pair[1].tower_z
        );
        assert!(
            dz <= MAX_LH + 1e-6,
            "两片之间隔了 {dz}mm，超过 0.7×喷嘴（{MAX_LH}）—— 这就是「空出来」的那种缝"
        );
        assert!(
            (pair[1].declared_lh - dz).abs() <= 1e-3,
            "Z={} 那一片声明 {:.4}mm，实际与上一片差 {:.4}mm",
            pair[1].tower_z,
            pair[1].declared_lh,
            dz
        );
    }

    // ② 塔片不越过本层层顶。
    for s in &slices {
        assert!(
            s.tower_z <= s.layer_z + 0.01,
            "塔片打在 Z={}，高过本层层顶 {}",
            s.tower_z,
            s.layer_z
        );
    }

    // ③ 每个涂胶层的最后一片必须正好落在那层顶。
    for g in &glues {
        let in_layer: Vec<&Slice> = slices
            .iter()
            .filter(|s| (s.layer_z - g).abs() <= 1e-3)
            .collect();
        if in_layer.is_empty() {
            // 首层底盘那一层不出 `;Tower_Layer_Gcode`，允许没有。
            continue;
        }
        let last = in_layer.last().expect("非空");
        assert!(
            (last.tower_z - g).abs() <= 1e-3,
            "涂胶层顶 {g} 的塔最后一片落在 {}，没有齐平",
            last.tower_z
        );
    }

    // ④ 塔停到最后涂胶层为止，最后一片就是那一层顶。
    for s in &slices {
        assert!(
            s.layer_z <= glue_top + 1e-3,
            "最后涂胶层 {glue_top} 之后不该再有塔片，却在层 {} 出了一片",
            s.layer_z
        );
    }
    let last = slices.last().expect("至少要有塔片");
    assert!(
        (last.tower_z - glue_top).abs() <= 1e-3,
        "塔顶应停在最后涂胶层顶 {glue_top}，实际 {}",
        last.tower_z
    );

    // ⑤ 合片真的生效：塔片数明显少于覆盖到的层数。
    let covered = layers.iter().filter(|z| **z <= glue_top + 1e-3).count();
    assert!(
        slices.len() < covered,
        "快速档应当合片：覆盖 {covered} 层却出了 {} 片",
        slices.len()
    );

    assert!(
        stdout.contains("警告 0 条"),
        "这一份不该有警告；stdout:\n{stdout}"
    );
}

/// 抽掉中间几层造出台阶（可变层高 / 多模型合并后就是这种不规则 Z 差）。
///
/// 期望：台阶被**拆开**，不许一整片打满（那会把塔片拉虚、层间留缝），也不许报
/// 塔层高告警；拆出来的片仍然首尾相接、不越过层顶。
#[test]
#[allow(clippy::disallowed_methods)] // 写一份改过的输入到临时目录：判据只跑一次，不碰仓库
fn a_thick_gap_is_bridged_by_extra_slices() {
    let cases: [(&[&str], f64); 2] = [
        (&["; Z_HEIGHT: 1.3"], 0.4),
        (&["; Z_HEIGHT: 1.3", "; Z_HEIGHT: 1.5"], 0.6),
    ];
    for (removed, gap) in cases {
        let (gcode, stdout) =
            run_on_layers_removed(removed, &format!("gap{}", (gap * 10.0) as i32));
        assert!(
            stdout.contains("警告 0 条"),
            "{gap} 的台阶应当靠拆片解决，不该报塔层高告警；stdout:\n{stdout}"
        );

        let slices = tower_slices(&gcode);
        for pair in slices.windows(2) {
            let dz = pair[1].tower_z - pair[0].tower_z;
            assert!(dz > 0.0, "{gap} 台阶里塔片 Z 没往前走");
            assert!(
                dz <= MAX_LH + 1e-6,
                "{gap} 台阶里两片之间是 {dz}mm，超上限 {MAX_LH}"
            );
            assert!(
                (pair[1].declared_lh - dz).abs() <= 1e-3,
                "第 {} 片声明 {:.4}mm 与实际步距 {dz:.4}mm 不一致",
                pair[1].tower_z,
                pair[1].declared_lh
            );
        }
        // 台阶跨过去之后塔还得继续往上长（不是卡在台阶那里）。
        let to = 1.1 + gap;
        assert!(
            slices.last().is_some_and(|s| s.tower_z >= to - 1e-6),
            "{gap} 台阶之后塔没有再长：最高只到 {:?}",
            slices.last().map(|s| s.tower_z)
        );
    }
}

/// 把指定的 `; Z_HEIGHT: …` 那一整层抽掉，写成临时输入再跑一遍。
#[allow(clippy::disallowed_methods)]
fn run_on_layers_removed(marks: &[&str], tag: &str) -> (String, String) {
    let raw = std::fs::read_to_string(golden_input()).expect("输入 fixture 应当存在");
    let lines: Vec<&str> = raw.split_inclusive('\n').collect();

    // 每命中一层就把它整块（`; Z_HEIGHT` 到下一层的 `; Z_HEIGHT` 之前）划掉。
    let mut drop = vec![false; lines.len()];
    for mark in marks {
        let start = lines
            .iter()
            .position(|l| l.trim() == *mark)
            .unwrap_or_else(|| panic!("样本里应当有一层 {mark}"));
        let end = lines[start + 1..]
            .iter()
            .position(|l| l.trim().starts_with("; Z_HEIGHT:"))
            .map(|i| start + 1 + i)
            .expect("抽掉的那一层后面还得有下一层");
        for slot in drop.iter_mut().take(end).skip(start) {
            *slot = true;
        }
    }

    let mut patched = String::with_capacity(raw.len());
    for (i, line) in lines.iter().enumerate() {
        if !drop[i] {
            patched.push_str(line);
        }
    }

    // 名字不能与 `run()` 的产出撞（那个以 tag 命名）：撞了就会把自己删掉。
    let input = std::env::temp_dir().join(format!("mkpse-pp-tower-{tag}-in.gcode"));
    std::fs::write(&input, patched).expect("写临时输入");
    run(&input, tag)
}
