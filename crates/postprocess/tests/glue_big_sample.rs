//! 51968.7 大样本（38MB / 147 万行 / 32 万圆弧）回归：
//! - pass1 接触区预扫描必须汇报进度（不再卡在 16%）；
//! - pass1 子阶段耗时落进 `StepTiming.phases`；
//! - 加空间索引后输出与样本归档结果（剔除 `;SupportEase` 诊断注释）逐字节一致。
//!
//! 样本不在本机时跳过（写死仓库外路径只用于作者机器验收，不进 CI 判据）。

mod common;

use std::path::PathBuf;

use postprocess::diag::CancelToken;
use postprocess::pipeline::{self, IrProcessRequest, NoProgress};
use postprocess::postproc::pass1::first_pass;
use postprocess::postproc::pass1::glue_trace::TraceOptions;

fn sample_dir() -> PathBuf {
    PathBuf::from(
        "/Users/wzy/Library/Application Support/SupportEase/user/gcode_history/2026-12-20",
    )
}

#[test]
fn big_sample_pass1_reports_contact_index_progress_and_keeps_output_identical() {
    let dir = sample_dir();
    let original = dir.join("51968.7_20261220_191308_original.gcode");
    let meta = dir.join("51968.7_20261220_191308_meta.json");
    let archived_output = dir.join("51968.7_20261220_191308.gcode");
    if !original.exists() || !meta.exists() || !archived_output.exists() {
        println!("跳过：缺少 51968.7_20261220_191308 样本");
        return;
    }
    let meta_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta).expect("读 meta"))
            .expect("meta 是 JSON");
    let ir: postprocess::ir::Ir =
        serde_json::from_value(meta_json["detail"]["snapshot"]["ir"].clone())
            .expect("meta IR 反序列化");

    /* 1) first_pass 单独测：进度必须覆盖预扫描 + 主扫描，并留下子阶段耗时 */
    let content: Vec<String> = std::fs::read_to_string(&original)
        .expect("读 original")
        .lines()
        .map(str::to_string)
        .collect();
    common::install_tables();
    let mut ir_p1 = ir.clone();
    let machine = ir_p1.machine.machine_type.clone();
    let mut events: Vec<(f64, String)> = Vec::new();
    let mut progress = |pct: f64, msg: String| events.push((pct, msg));
    let started = std::time::Instant::now();
    let p1 = first_pass(
        &content,
        &mut ir_p1,
        &machine,
        &mut progress,
        &CancelToken::new(),
        std::time::Duration::from_millis(100),
    )
    .expect("first_pass 成功");
    let p1_elapsed = started.elapsed();
    println!(
        "51968.7 first_pass: {:.2}s phases={:?}",
        p1_elapsed.as_secs_f64(),
        p1.phase_timings
    );
    assert!(
        events.iter().any(|(_, msg)| msg.contains("接触区索引")),
        "预扫描必须发出进度事件: {:?}",
        events.iter().take(5).collect::<Vec<_>>()
    );
    assert!(
        events.iter().all(|(p, _)| (0.0..=100.0).contains(p)),
        "进度百分比必须落在 0..100"
    );
    assert!(events.windows(2).all(|w| w[0].0 <= w[1].0), "进度不得倒退");
    assert!(
        p1.phase_timings.iter().any(|p| p.id == "contact-index"),
        "应记录 contact-index 子阶段: {:?}",
        p1.phase_timings
    );
    assert!(
        p1.phase_timings.iter().any(|p| p.id == "main-scan"),
        "应记录 main-scan 子阶段: {:?}",
        p1.phase_timings
    );

    /* 2) 整链输出对照：剔除归档产物里的 `;SupportEase` 注释后必须逐字节相同 */
    let dir_tmp = tempfile::tempdir().expect("临时目录");
    let work = dir_tmp.path().join("input.gcode");
    std::fs::copy(&original, &work).expect("复制输入");
    common::install_tables();
    postprocess::gcode::reset_pseudo_random();
    let cancel = CancelToken::new();
    let mut sink = NoProgress;
    let mut ir_pipeline = ir;
    let _ = &mut ir_pipeline;
    let done = pipeline::process_with_ir_with_tower_ask(
        IrProcessRequest {
            calibrations: Vec::new(),
            gcode_path: work.clone(),
            ir: ir_pipeline,
            output_path: None,
            calibration: Default::default(),
            trace: Some(TraceOptions {
                record_id: "test".into(),
                kernel_version: "test".into(),
                kernel_commit: "test".into(),
                kernel_snapshot_id: "test".into(),
                param_snapshot_id: None,
                embed_diag: false,
            }),
        },
        None,
        &mut sink,
        &cancel,
    )
    .expect("整链成功");
    println!(
        "51968.7 pipeline: total={:.2}s step_timings={:?}",
        done.step_timings
            .iter()
            .map(|t| t.elapsed_ms as f64)
            .sum::<f64>()
            / 1000.0,
        done.step_timings
            .iter()
            .map(|t| (t.step.id(), t.elapsed_ms, t.phases.clone()))
            .collect::<Vec<_>>()
    );
    let new_out = std::fs::read_to_string(&work).expect("读产物");
    let old_out = std::fs::read_to_string(&archived_output).expect("读归档产物");
    let stripped_old: String = old_out
        .lines()
        .filter(|l| !l.trim_start().starts_with(";SupportEase "))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    /*
     * 归档产物是钩子跑的（宿主偏好里的下降/抬起速度覆盖不在 meta 的 IR 快照里），
     * 所以只忽略 M204/G1 F 这类**纯速度行**；几何路径、Z 档、胶线裁剪与分组必须逐行一致。
     */
    let geometry_sig = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| {
                let t = l.trim();
                !t.starts_with("M204 ") && !t.starts_with("G1 F")
            })
            .map(str::to_string)
            .collect()
    };
    let new_sig = geometry_sig(&new_out);
    let old_sig = geometry_sig(&stripped_old);
    if new_sig != old_sig {
        let at = new_sig
            .iter()
            .zip(old_sig.iter())
            .position(|(a, b)| a != b)
            .unwrap_or(new_sig.len().min(old_sig.len()));
        eprintln!(
            "geometry diff at {} (new {} lines, old {} lines): new={:?} old={:?}",
            at + 1,
            new_sig.len(),
            old_sig.len(),
            new_sig.get(at),
            old_sig.get(at)
        );
    }
    assert_eq!(
        new_sig, old_sig,
        "优化后几何输出应与样本归档（剔除诊断注释与纯速度行）逐字节一致"
    );
}
