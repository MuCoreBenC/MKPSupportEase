use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use postprocess::pipeline::trace::{
    EVENT_EXTRA_FIELDS, OPERATION_TYPES, SCHEMA_VERSION, TRACE_EVENT_IDS,
};
use postprocess::pipeline::{STEPS, Step};

/**
 * 生成物走「临时文件 + rename」：`File::create_new` 不会截断已有目标，
 * 中途失败最多留一个 `.tmp`，下次覆盖；真值目标要么整份新、要么整份旧。
 */
fn atomic_write(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if tmp.exists() {
        fs::remove_file(&tmp)?;
    }
    let mut file = fs::File::create_new(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("src/app/glueLab/traceTypes.generated.ts"));

    let step_ids: Vec<&str> = STEPS.iter().copied().map(Step::id).collect();
    let text = format!(
        "/*\n * 由 `npm run gen:trace-types` 从 Rust 契约生成，勿手改。\n * 真值源：crates/postprocess/src/pipeline/trace.rs + progress.rs。\n */\n\nexport const TRACE_SCHEMA_VERSION = {schema} as const\n\nexport const TRACE_EVENT_EXTRA_FIELDS = {fields} as const\n\nexport const TRACE_OPERATION_TYPES = {ops} as const\n\nexport const TRACE_EVENT_IDS = {events} as const\n\nexport const PIPELINE_STEP_IDS = {steps} as const\n\nexport type TraceEventExtraField = (typeof TRACE_EVENT_EXTRA_FIELDS)[number]\nexport type TraceOperationType = (typeof TRACE_OPERATION_TYPES)[number]\nexport type TraceEventId = (typeof TRACE_EVENT_IDS)[number]\nexport type PipelineStepId = (typeof PIPELINE_STEP_IDS)[number]\n",
        schema = SCHEMA_VERSION,
        fields = serde_json::to_string(EVENT_EXTRA_FIELDS).expect("字段列表可序列化"),
        ops = serde_json::to_string(OPERATION_TYPES).expect("操作类型可序列化"),
        events = serde_json::to_string(TRACE_EVENT_IDS).expect("事件 ID 可序列化"),
        steps = serde_json::to_string(&step_ids).expect("步骤 ID 可序列化"),
    );

    if check {
        match fs::read_to_string(&path) {
            Ok(disk) if disk == text => ExitCode::SUCCESS,
            Ok(_) => {
                eprintln!("trace 类型生成物与 Rust 契约不一致：{}", path.display());
                ExitCode::FAILURE
            }
            Err(e) => {
                eprintln!("读不到 trace 类型生成物 {}：{}", path.display(), e);
                ExitCode::FAILURE
            }
        }
    } else {
        if let Some(parent) = path.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            eprintln!("建目录失败 {}：{}", parent.display(), e);
            return ExitCode::FAILURE;
        }
        match atomic_write(&path, &text) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("写 trace 类型生成物 {} 失败：{}", path.display(), e);
                ExitCode::FAILURE
            }
        }
    }
}
