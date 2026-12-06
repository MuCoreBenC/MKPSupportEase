#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;

use postprocess::pipeline::trace::{
    EVENT_EXTRA_FIELDS, GeometryRef, LineRange, OPERATION_TYPES, SCHEMA_VERSION, TRACE_EVENT_IDS,
    TraceEventExtras, TraceOperation, TraceRecorder,
};

fn temp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "mkpse-trace-events-{}-{}.jsonl",
        std::process::id(),
        tag
    ))
}

#[test]
fn additive_fields_keep_schema_version_and_write_jsonl() {
    let mut rec = TraceRecorder::new("in.gcode", "abc", 10);
    rec.event("wipe", "擦料段删除", 10, 8, BTreeMap::new());
    rec.event_ex(
        "edge_band/edge",
        "边缘带标记",
        10,
        12,
        BTreeMap::new(),
        TraceEventExtras {
            pass: Some(1),
            stage: Some("edge_band".to_string()),
            input_range: Some(LineRange { start: 3, end: 5 }),
            output_range: Some(LineRange { start: 4, end: 6 }),
            layer_indices: vec![2],
            feature_ids: vec!["F-1".to_string()],
            annotation_ids: vec!["A-1".to_string()],
            operations: vec![TraceOperation {
                op_type: "insert".to_string(),
                source_range: Some(LineRange { start: 3, end: 5 }),
                output_range: Some(LineRange { start: 4, end: 6 }),
            }],
            geometry_refs: vec![GeometryRef {
                kind: "edge_move".to_string(),
                id: "F-1".to_string(),
            }],
            reason: Some("edge distance".to_string()),
        },
    );

    let path = temp_path("additive");
    rec.write(&path, "out.gcode", "def", 12).expect("写 trace");
    let text = std::fs::read_to_string(&path).expect("读 trace");
    let _ = std::fs::remove_file(&path);
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSONL 每行可解析"))
        .collect();

    assert_eq!(lines[0]["schema_version"], SCHEMA_VERSION);
    assert_eq!(lines[1]["id"], "wipe");
    for field in EVENT_EXTRA_FIELDS {
        assert!(lines[1].get(*field).is_none(), "旧事件不应写出 {field}");
    }
    assert_eq!(lines[2]["id"], "edge_band/edge");
    assert_eq!(lines[2]["pass"], 1);
    assert_eq!(lines[2]["operations"][0]["type"], OPERATION_TYPES[2]);
    assert_eq!(lines[2]["geometry_refs"][0]["id"], "F-1");
    assert!(TRACE_EVENT_IDS.contains(&"edge_band/edge"));
}
