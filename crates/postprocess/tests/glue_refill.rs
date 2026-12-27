//! 涂胶回填不变量：每个 `;MKP_BEGIN paint` 必须配到一笔正 E 回填。
//!
//! 旧实现靠 `Z_HEIGHT` 后 peek 20 行找 `;Rising Nozzle a little` 置位，
//! 切片器在层尾多写几行收尾代码就会把 marker 推出窗口、静默漏发回填。
//! 这里的主用例把切片器 wipe 收尾段从 3 行拉到 40 行，验证行距不再是判据。

mod common;
mod golden_common;

use golden_common as gc;

fn run_pass2_chain(input: &str) -> Vec<String> {
    common::install_tables();
    let content: Vec<String> = gc::split_lines(input);
    let ir_json = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/ir/golden_42274_2.json"),
    )
    .expect("读不到 IR fixture");
    let mut ir_data: postprocess::ir::Ir =
        serde_json::from_str(&ir_json).expect("IR JSON 反序列化失败");
    let toml_machine = ir_data.machine.machine_type.clone();
    let mut progress = |_pct: f64, _msg: String| {};
    let p1 = postprocess::postproc::pass1::first_pass(
        &content,
        &mut ir_data,
        &toml_machine,
        &mut progress,
        &postprocess::diag::CancelToken::new(),
        postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL,
    )
    .expect("first_pass 失败");
    let final_tower_height = p1.stats.max_z_height;
    let mut pass2_stats = Default::default();
    let p2 = postprocess::postproc::pass2::second_pass(
        p1,
        &mut ir_data,
        final_tower_height,
        &toml_machine,
        &mut progress,
        &mut pass2_stats,
        &postprocess::diag::CancelToken::new(),
        postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL,
    )
    .expect("second_pass 失败");
    p2.lines
}

/// 数 `;Prepare for next tower` 之后、`;MKP_BEGIN` 之前那笔正 E 回填。
///
/// 回填由 `mkp_extrude` 派生，值故意不写死：只要认「`G1 E<正数> F<速度>`」这一形。
fn refill_count(lines: &[String]) -> usize {
    let mut count = 0;
    let mut armed = false;
    for l in lines {
        let t = l.trim();
        if t.contains(";Prepare for next tower") {
            armed = true;
            continue;
        }
        if t.starts_with(";MKP_BEGIN") {
            armed = false;
        }
        if !armed || !t.starts_with("G1 E") || t.contains("E-") {
            continue;
        }
        let Some(v) = t.split_whitespace().find_map(|x| x.strip_prefix('E')) else {
            continue;
        };
        if v.parse::<f64>().is_ok_and(|n| n > 0.0) {
            count += 1;
            armed = false;
        }
    }
    count
}

#[test]
fn every_glue_event_gets_a_refill() {
    let lines = run_pass2_chain(&gc::read_golden("42274.2.gcode"));
    let paints = lines
        .iter()
        .filter(|l| l.trim().starts_with(";MKP_BEGIN paint"))
        .count();
    let refills = refill_count(&lines);
    assert!(paints > 0, "golden 应当至少产生一次涂胶");
    assert_eq!(
        refills, paints,
        "每个涂胶事件必须配一笔正 E 回填：paints={paints} refills={refills}"
    );
}

/// 切片器在 `Z_HEIGHT` 与涂胶块之间多写 N 行收尾代码，回填数不变。
///
/// 19 / 20 在旧 peek 窗口内，21 / 22 在窗口外 —— 实测分界就在 21/22 之间，
/// 四个边界都断言，避免以后有人把窗口调宽就以为万事大吉。
#[test]
fn refill_does_not_depend_on_marker_distance() {
    for pad in [0usize, 3, 19, 40] {
        let base = gc::read_golden("42274.2.gcode");
        let mut padded = base.clone();
        if let Some(pos) = padded.find("; Z_HEIGHT:") {
            let end = padded[pos..]
                .find('\n')
                .map(|i| pos + i + 1)
                .unwrap_or(padded.len());
            // 纯注释，不改变任何 G-code 语义。
            let extra = (0..pad).map(|i| format!("; pad {i}\n")).collect::<String>();
            padded.insert_str(end, &extra);
        } else {
            panic!("golden 里找不到 ; Z_HEIGHT:");
        }

        let lines = run_pass2_chain(&padded);
        let paints = lines
            .iter()
            .filter(|l| l.trim().starts_with(";MKP_BEGIN paint"))
            .count();
        let refills = refill_count(&lines);
        assert!(paints > 0, "加 {pad} 行注释后仍应产生涂胶");
        assert_eq!(
            refills, paints,
            "marker 距 Z_HEIGHT 加 {pad} 行后回填必须照发：paints={paints} refills={refills}"
        );
    }
}
