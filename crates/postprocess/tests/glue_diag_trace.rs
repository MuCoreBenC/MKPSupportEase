//! 涂胶高度诊断与 `;SupportEase` 注释（2026-12-20）：
//! - 采集关闭时输出逐字节不变；
//! - 打开后只多 `;SupportEase` 注释行，剔除注释与关闭态逐字节一致；
//! - 诊断 JSON 记录块/移动/局部判定/输出行号，输出行号确实指到那条移动。

mod common;

use postprocess::diag::CancelToken;
use postprocess::ir::Ir;
use postprocess::pipeline::{self, IrProcessRequest, NoProgress};
use postprocess::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;
use postprocess::postproc::pass1::first_pass;
use postprocess::postproc::pass1::glue_trace::{self, TraceOptions, failure_doc, map_output_lines};

fn base_ir() -> Ir {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ir/golden_42274_2.json");
    let json = std::fs::read_to_string(&path).expect("读不到 golden IR fixture");
    serde_json::from_str(&json).expect("IR JSON 反序列化失败")
}

fn golden_content() -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/42274.2.gcode");
    std::fs::read_to_string(&path)
        .expect("读不到 golden G-code")
        .lines()
        .map(str::to_string)
        .collect()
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

fn is_diag_comment(line: &str) -> bool {
    line.trim_start().starts_with(";SupportEase ")
}

#[test]
fn trace_comments_are_additive_and_diag_maps_to_output_lines() {
    let content = golden_content();
    let mut ir_base = base_ir();
    let baseline = run(&content, &mut ir_base);
    assert!(
        baseline.iter().any(|l| l.contains(";MKP_BEGIN paint")),
        "golden 输入应至少产生一个涂胶块"
    );

    let options = TraceOptions {
        record_id: "42274.2_test".into(),
        kernel_version: "0.0.20-preview.7".into(),
        kernel_commit: "abcdef1".into(),
        kernel_snapshot_id: "snap-test".into(),
        param_snapshot_id: Some("param-test".into()),
        embed_diag: true,
    };
    let mut ir_tr = base_ir();
    let contact_on = ir_tr.glue.contact_region_only;
    common::install_tables();
    let toml_machine = ir_tr.machine.machine_type.clone();
    let mut progress = |_pct: f64, _msg: String| {};
    let guard = glue_trace::start_capture(options.clone(), &content);
    let traced = first_pass(
        &content,
        &mut ir_tr,
        &toml_machine,
        &mut progress,
        &CancelToken::new(),
        DEFAULT_CANCEL_CHECK_INTERVAL,
    )
    .expect("first_pass 失败")
    .lines;
    let mut doc = glue_trace::finish_capture("test-sha").expect("应有诊断文档");
    drop(guard);
    map_output_lines(&mut doc, &traced);

    assert_eq!(doc.record_id, "42274.2_test");
    assert_eq!(doc.kernel.snapshot_id, "snap-test");
    assert_eq!(doc.input_sha256, "test-sha");
    assert!(!doc.blocks.is_empty(), "应记录涂胶块");
    assert!(doc.totals.moves > 0, "应记录涂胶移动");
    for b in &doc.blocks {
        for m in &b.moves {
            assert_eq!(m.output_lines.len(), 1, "每条移动应映射到最终输出行: {m:?}");
            let line_no = m.output_lines[0] as usize;
            let text = traced[line_no - 1].trim();
            assert!(
                (text.starts_with("G1 ") || text.starts_with("G2 ") || text.starts_with("G3 "))
                    && (text.contains('X') || text.contains('Y')),
                "输出行号应指向移动行，实际 {line_no}: {text}"
            );
            if contact_on {
                assert!(
                    !m.local_runs.is_empty(),
                    "接触区开启时每条涂胶移动应有局部判定: {m:?}"
                );
            }
        }
    }

    assert!(
        traced.iter().any(|l| l.starts_with(";SupportEase block=")),
        "块前应写 block 注释"
    );
    assert!(
        traced.iter().any(|l| l.starts_with(";SupportEase move=")),
        "涂胶移动前应写 move 注释"
    );
    /* 剔除诊断注释后与关闭态逐字节一致 */
    let stripped: Vec<String> = traced
        .iter()
        .filter(|l| !is_diag_comment(l))
        .cloned()
        .collect();
    assert_eq!(
        stripped, baseline,
        "诊断注释必须是纯增量，不改变任何 G-code 行"
    );

    /* 失败出口最小文档 */
    let fail = failure_doc(&options, "", "failed", Some("boom"));
    assert_eq!(fail.schema_version, 1);
    assert_eq!(fail.status, "failed");
    assert!(fail.blocks.is_empty());
}

#[test]
fn pipeline_embeds_header_and_returns_diag_without_changing_gcode_bytes() {
    common::install_tables();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config = root.join("tests/fixtures/config/A1.toml");
    let golden_input = root.join("tests/golden/42274.2.gcode");
    let baseline = std::fs::read_to_string(root.join("tests/golden/42274.2.e2e-A1.config.gcode"))
        .expect("读基线");

    let dir = tempfile::tempdir().expect("临时目录");
    let work = dir.path().join("input.gcode");
    std::fs::copy(&golden_input, &work).expect("复制输入");
    let raw = std::fs::read_to_string(&work).expect("读输入");
    let ir = pipeline::resolve_ir(&config, &[], Some(&raw)).expect("配置 → IR");
    let options = TraceOptions {
        record_id: "pipe_test".into(),
        kernel_version: "0.0.20-preview.7".into(),
        kernel_commit: "abcdef1".into(),
        kernel_snapshot_id: "snap-test".into(),
        param_snapshot_id: Some("param-test".into()),
        embed_diag: true,
    };
    postprocess::gcode::reset_pseudo_random();
    let cancel = CancelToken::new();
    let mut sink = NoProgress;
    let done = pipeline::process_with_ir_with_tower_ask(
        IrProcessRequest {
            gcode_path: work.clone(),
            ir,
            output_path: None,
            calibration: Default::default(),
            calibrations: Vec::new(),
            trace: Some(options),
        },
        None,
        &mut sink,
        &cancel,
    )
    .expect("带诊断管线应成功");
    let out = std::fs::read_to_string(&work).expect("读产物");
    let lines: Vec<&str> = out.lines().collect();
    assert!(
        lines
            .iter()
            .take(4)
            .any(|l| l.starts_with(";SupportEase kernel=")),
        "文件头应内嵌内核身份注释: {:?}",
        &lines[..4.min(lines.len())]
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(";SupportEase record=pipe_test"))
    );
    let doc = done.glue_diag.as_ref().expect("应返回诊断文档");
    assert_eq!(doc.record_id, "pipe_test");
    assert!(!doc.blocks.is_empty());
    let stripped: String = lines
        .iter()
        .filter(|l| !is_diag_comment(l))
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_eq!(stripped, baseline, "剔除诊断注释后应与基线整链逐字节一致");
}
