//! 后处理过程 trace（v1）。
//!
//! 产物是**结果**，这份 sidecar 记的是**过程**：12 步编排的阶段快照、pass1 内部
//! 的擦料/标记/合并/边缘带/发射事件，以及每阶段可下钻的行级 hunk。
//!
//! 为什么是 JSONL：一份 29MB 的件有上百万行，整份快照会炸；逐行 JSON 让 lab
//! 可以边读边画，也让旧版本读到未知记录时直接跳过。
//!
//! trace 只是诊断：写失败只 warn，绝不让后处理失败。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

pub const SCHEMA_VERSION: u32 = 1;
const HUNK_LIMIT: usize = 48;
const SEARCH_WINDOW: usize = 160;
const CONTEXT: usize = 3;

/// additive 事件字段的 wire 名；TS 生成物从这里来，不许另写一份。
pub const EVENT_EXTRA_FIELDS: &[&str] = &[
    "pass",
    "stage",
    "input_range",
    "output_range",
    "layer_indices",
    "feature_ids",
    "annotation_ids",
    "operations",
    "geometry_refs",
    "reason",
];

/// Pass 2 操作类型的 wire 值；TS 侧的类型从这份常量生成。
pub const OPERATION_TYPES: &[&str] = &["keep", "delete", "insert", "replace"];

/// lab / 报告共用的稳定事件 ID（不含步骤 ID；步骤 ID 从 `progress::STEPS` 取）。
pub const TRACE_EVENT_IDS: &[&str] = &[
    "delete_wipe/wipe",
    "delete_wipe/marks",
    "edge_band/edge",
    "glue_block/groups",
    "glue_block/emit",
    "model_iface/merge",
    "pass2/insert_bottom_glue",
    "pass2/insert_disk_wipe",
];

/// 1 基、闭区间。
#[derive(Debug, Clone, Serialize)]
pub struct LineRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceOperation {
    #[serde(rename = "type")]
    pub op_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_range: Option<LineRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_range: Option<LineRange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GeometryRef {
    pub kind: String,
    pub id: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TraceEventExtras {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pass: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_range: Option<LineRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_range: Option<LineRange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layer_indices: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub feature_ids: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub annotation_ids: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<TraceOperation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub geometry_refs: Vec<GeometryRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceHeader {
    pub kind: &'static str,
    pub schema_version: u32,
    pub input_name: String,
    pub input_sha256: String,
    pub input_lines: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceHunk {
    /// 1 基行号
    pub before_start: usize,
    pub before_end: usize,
    pub after_start: usize,
    pub after_end: usize,
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceLayer {
    /// `; CHANGE_LAYER` 从 0 数的层号；输入头部还没有层切换时是 0
    pub layer_index: usize,
    pub after_start: usize,
    pub after_end: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceRecord {
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    pub order: usize,
    pub before_lines: usize,
    pub after_lines: usize,
    /// 阶段内**采样**到的新增 / 删除行数，不是全量精确值
    pub added: usize,
    pub removed: usize,
    pub hunks: Vec<TraceHunk>,
    pub layers: Vec<TraceLayer>,
    pub meta: BTreeMap<String, Value>,
    #[serde(flatten)]
    pub extras: TraceEventExtras,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceSummary {
    pub kind: &'static str,
    pub schema_version: u32,
    pub output_name: String,
    pub output_sha256: String,
    pub output_lines: usize,
    pub records: usize,
}

pub trait TraceSink {
    fn record(&mut self, record: TraceRecord);
}

thread_local! {
    /// 一次 `run` 的活动 trace。pass1/pass2 不需要改签名就能记事件。
    static ACTIVE: RefCell<Option<TraceRecorder>> = const { RefCell::new(None) };
}

pub fn begin(input_name: impl Into<String>, input_sha256: impl Into<String>, input_lines: usize) {
    ACTIVE.with(|slot| {
        *slot.borrow_mut() = Some(TraceRecorder::new(input_name, input_sha256, input_lines));
    });
}

pub fn stage(
    id: &str,
    name: &str,
    before: &[String],
    after: &[String],
    meta: BTreeMap<String, Value>,
) {
    stage_ex(id, name, before, after, meta, TraceEventExtras::default());
}

pub fn stage_ex(
    id: &str,
    name: &str,
    before: &[String],
    after: &[String],
    meta: BTreeMap<String, Value>,
    extras: TraceEventExtras,
) {
    ACTIVE.with(|slot| {
        if let Some(recorder) = slot.borrow_mut().as_mut() {
            recorder.stage_ex(id, name, before, after, meta, extras);
        }
    });
}

pub fn event(
    id: &str,
    name: &str,
    before_lines: usize,
    after_lines: usize,
    meta: BTreeMap<String, Value>,
) {
    event_ex(
        id,
        name,
        before_lines,
        after_lines,
        meta,
        TraceEventExtras::default(),
    );
}

pub fn event_ex(
    id: &str,
    name: &str,
    before_lines: usize,
    after_lines: usize,
    meta: BTreeMap<String, Value>,
    extras: TraceEventExtras,
) {
    ACTIVE.with(|slot| {
        if let Some(recorder) = slot.borrow_mut().as_mut() {
            recorder.event_ex(id, name, before_lines, after_lines, meta, extras);
        }
    });
}

/// 取走并落盘。没有 begin 时返回 None（直接调用 pass1/pass2 的测试路径）。
pub fn finish(
    path: &Path,
    output_name: impl Into<String>,
    output_sha256: impl Into<String>,
    output_lines: usize,
) -> std::io::Result<bool> {
    let taken = ACTIVE.with(|slot| slot.borrow_mut().take());
    match taken {
        Some(recorder) => {
            recorder.write(path, output_name, output_sha256, output_lines)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// 测试与直接调用 pass1/pass2 时的空实现。
#[derive(Debug, Default)]
pub struct NoopTrace;

impl TraceSink for NoopTrace {
    fn record(&mut self, _: TraceRecord) {}
}

#[derive(Debug)]
pub struct TraceRecorder {
    header: TraceHeader,
    records: Vec<TraceRecord>,
}

impl TraceRecorder {
    pub fn new(
        input_name: impl Into<String>,
        input_sha256: impl Into<String>,
        input_lines: usize,
    ) -> Self {
        Self {
            header: TraceHeader {
                kind: "header",
                schema_version: SCHEMA_VERSION,
                input_name: input_name.into(),
                input_sha256: input_sha256.into(),
                input_lines,
            },
            records: Vec::new(),
        }
    }

    /// 阶段快照：记录 before/after 行数和有界的行级 hunk。
    pub fn stage(
        &mut self,
        id: &str,
        name: &str,
        before: &[String],
        after: &[String],
        meta: BTreeMap<String, Value>,
    ) {
        self.stage_ex(id, name, before, after, meta, TraceEventExtras::default());
    }

    pub fn stage_ex(
        &mut self,
        id: &str,
        name: &str,
        before: &[String],
        after: &[String],
        meta: BTreeMap<String, Value>,
        extras: TraceEventExtras,
    ) {
        let hunks = hunks_of(before, after);
        let layers = hunks
            .iter()
            .map(|h| {
                let idx = layer_index_at(after, h.after_start);
                TraceLayer {
                    layer_index: idx,
                    after_start: h.after_start,
                    after_end: h.after_end,
                }
            })
            .collect();
        let added = hunks.iter().map(|h| h.after.len()).sum();
        let removed = hunks.iter().map(|h| h.before.len()).sum();
        self.push(TraceRecord {
            kind: "record",
            id: id.to_string(),
            name: name.to_string(),
            order: 0,
            before_lines: before.len(),
            after_lines: after.len(),
            added,
            removed,
            hunks,
            layers,
            meta,
            extras,
        });
    }

    /// pass1 内部事件：只给范围和计数，不复制整份路径。
    pub fn event(
        &mut self,
        id: &str,
        name: &str,
        before_lines: usize,
        after_lines: usize,
        meta: BTreeMap<String, Value>,
    ) {
        self.event_ex(
            id,
            name,
            before_lines,
            after_lines,
            meta,
            TraceEventExtras::default(),
        );
    }

    pub fn event_ex(
        &mut self,
        id: &str,
        name: &str,
        before_lines: usize,
        after_lines: usize,
        meta: BTreeMap<String, Value>,
        extras: TraceEventExtras,
    ) {
        self.push(TraceRecord {
            kind: "record",
            id: id.to_string(),
            name: name.to_string(),
            order: 0,
            before_lines,
            after_lines,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
            layers: Vec::new(),
            meta,
            extras,
        });
    }

    fn push(&mut self, mut record: TraceRecord) {
        record.order = self.records.len();
        self.records.push(record);
    }

    /// 写 sidecar。失败只返回 Err，由调用方降级成 warn。
    #[allow(clippy::disallowed_methods)]
    pub fn write(
        &self,
        path: &Path,
        output_name: impl Into<String>,
        output_sha256: impl Into<String>,
        output_lines: usize,
    ) -> std::io::Result<()> {
        let mut text = String::new();
        append_json_line(&mut text, &self.header)?;
        for record in &self.records {
            append_json_line(&mut text, record)?;
        }
        append_json_line(
            &mut text,
            &TraceSummary {
                kind: "summary",
                schema_version: SCHEMA_VERSION,
                output_name: output_name.into(),
                output_sha256: output_sha256.into(),
                output_lines,
                records: self.records.len(),
            },
        )?;
        std::fs::write(path, text)
    }
}

impl TraceSink for TraceRecorder {
    fn record(&mut self, record: TraceRecord) {
        self.push(record);
    }
}

fn append_json_line<T: Serialize>(text: &mut String, value: &T) -> std::io::Result<()> {
    let line = serde_json::to_string(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    text.push_str(&line);
    text.push('\n');
    Ok(())
}

/// `<输出名>_trace.jsonl`：与产物同目录，文件名一一对应。
pub fn trace_path_for(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    output.with_file_name(format!("{stem}_trace.jsonl"))
}

pub fn meta_pairs(
    pairs: impl IntoIterator<Item = (&'static str, Value)>,
) -> BTreeMap<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// 有界的行级 diff：只取前 [`HUNK_LIMIT`] 处变化，每处带 [`CONTEXT`] 行上下文。
///
/// 后处理以插入为主，因此先按相等行找落点；大段插入/删除只记范围和上下文，不把
/// 整份 1.2M 行的中间段塞进 trace。
fn hunks_of(before: &[String], after: &[String]) -> Vec<TraceHunk> {
    let mut out = Vec::new();
    let mut bi = 0usize;
    let mut ai = 0usize;

    while bi < before.len() && ai < after.len() && out.len() < HUNK_LIMIT {
        if before[bi] == after[ai] {
            bi += 1;
            ai += 1;
            continue;
        }

        /* 优先认「after 多插入了一段」：在 after 里找下一条与 before 当前行相等的行 */
        let mut inserted_end = None;
        for (j, line) in after
            .iter()
            .enumerate()
            .take((ai + SEARCH_WINDOW).min(after.len()))
            .skip(ai + 1)
        {
            if line == &before[bi] {
                inserted_end = Some(j);
                break;
            }
        }
        if let Some(end) = inserted_end {
            out.push(hunk(before, after, bi, bi, ai, end, true));
            ai = end;
            continue;
        }

        /* 再认「before 删掉了一段」 */
        let mut removed_end = None;
        for (j, line) in before
            .iter()
            .enumerate()
            .take((bi + SEARCH_WINDOW).min(before.len()))
            .skip(bi + 1)
        {
            if line == &after[ai] {
                removed_end = Some(j);
                break;
            }
        }
        if let Some(end) = removed_end {
            out.push(hunk(before, after, bi, end, ai, ai, true));
            bi = end;
            continue;
        }

        /* 改了一行：两边各走一行 */
        out.push(hunk(before, after, bi, bi + 1, ai, ai + 1, false));
        bi += 1;
        ai += 1;
    }

    /* 尾部多出来的整段：记一处带上下文的 hunk */
    if out.len() < HUNK_LIMIT && (bi < before.len() || ai < after.len()) {
        out.push(hunk(before, after, bi, before.len(), ai, after.len(), true));
    }
    out
}

fn hunk(
    before: &[String],
    after: &[String],
    before_start: usize,
    before_end: usize,
    after_start: usize,
    after_end: usize,
    truncated: bool,
) -> TraceHunk {
    let b0 = before_start.saturating_sub(CONTEXT);
    let b1 = (before_end + CONTEXT).min(before.len());
    let a0 = after_start.saturating_sub(CONTEXT);
    let a1 = (after_end + CONTEXT).min(after.len());
    TraceHunk {
        before_start: before_start + 1,
        before_end: before_end.max(before_start).max(1),
        after_start: after_start + 1,
        after_end: after_end.max(after_start).max(1),
        before: before[b0..b1].to_vec(),
        after: after[a0..a1].to_vec(),
        truncated,
    }
}

fn layer_index_at(lines: &[String], one_based_line: usize) -> usize {
    let upto = one_based_line.min(lines.len());
    lines[..upto]
        .iter()
        .filter(|l| l.trim() == "; CHANGE_LAYER")
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn trace_path_follows_output_stem() {
        assert_eq!(
            trace_path_for(Path::new("/tmp/a/b/part.gcode")),
            PathBuf::from("/tmp/a/b/part_trace.jsonl")
        );
    }

    #[test]
    fn hunks_capture_an_inserted_block() {
        let before = lines(&["a", "b", "c"]);
        let after = lines(&["a", "X", "Y", "b", "c"]);
        let h = hunks_of(&before, &after);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].after_start, 2);
        assert_eq!(h[0].after_end, 3);
        assert_eq!(h[0].after, vec!["a", "X", "Y", "b", "c"]);
    }

    #[test]
    fn recorder_assigns_order_and_writes_jsonl() {
        let mut rec = TraceRecorder::new("in.gcode", "abc", 3);
        rec.stage(
            "scan",
            "扫描",
            &lines(&["a", "b"]),
            &lines(&["a", "b", "c"]),
            std::collections::BTreeMap::new(),
        );
        assert_eq!(rec.records[0].order, 0);
        let path =
            std::env::temp_dir().join(format!("mkpse-trace-test-{}.jsonl", std::process::id()));
        rec.write(&path, "out.gcode", "def", 3).expect("写 trace");
        let text = std::fs::read_to_string(&path).expect("读 trace");
        let _ = std::fs::remove_file(&path);
        assert_eq!(text.lines().count(), 3);
        assert!(text.contains("\"schema_version\":1"));
        assert!(text.contains("\"id\":\"scan\""));
    }

    #[test]
    fn old_event_does_not_emit_extra_fields() {
        let mut rec = TraceRecorder::new("in.gcode", "abc", 3);
        rec.event("wipe", "擦料段删除", 3, 2, BTreeMap::new());
        let value = serde_json::to_value(&rec.records[0]).expect("记录可序列化");
        for field in EVENT_EXTRA_FIELDS {
            assert!(value.get(*field).is_none(), "旧事件不应写出 {field}");
        }
    }

    #[test]
    fn event_ex_serializes_additive_fields() {
        let mut rec = TraceRecorder::new("in.gcode", "abc", 3);
        rec.event_ex(
            "edge_band/edge",
            "边缘带",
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
                annotation_ids: vec!["A-128".to_string()],
                operations: vec![TraceOperation {
                    op_type: "insert".to_string(),
                    source_range: Some(LineRange { start: 3, end: 5 }),
                    output_range: Some(LineRange { start: 4, end: 6 }),
                }],
                geometry_refs: vec![GeometryRef {
                    kind: "feature".to_string(),
                    id: "F-1".to_string(),
                }],
                reason: Some("edge distance".to_string()),
            },
        );
        let value = serde_json::to_value(&rec.records[0]).expect("记录可序列化");
        assert_eq!(value["pass"], 1);
        assert_eq!(value["stage"], "edge_band");
        assert_eq!(value["input_range"]["start"], 3);
        assert_eq!(value["operations"][0]["type"], "insert");
        assert_eq!(value["geometry_refs"][0]["id"], "F-1");
    }
}
