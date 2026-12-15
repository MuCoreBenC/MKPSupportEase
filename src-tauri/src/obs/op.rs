//! 一次用户操作的阶段记录（写进 `ui.log`，与前端 `src/app/log/op.ts` 同一套字段）。
//!
//! # 两个号
//!
//! - `op_id`：一次完整用户动作的身份（前端生成，显式传给这条动作打出的多条命令）
//! - `trace_id`：单条 IPC 命令的身份（`ipc` 包装层生成，报错时露给用户）
//!
//! 阶段行是 `target: "ui"`、消息 `op.stage`：平铺字段 `op_id / action / target / stage /
//! result / reason / data`，一条一行。`data` 只放白名单键（SHA / 版本 / 记录号 / 结论 /
//! 计数），不记参数值与正文，截断到 [`MAX_DATA`]。
//!
//! # 没有 `op_id` 时
//!
//! `OpTrace::new(None, …)` 之后每个 `stage / skip / fail` 都是空操作 —— 老调用点、测试
//! 与单条命令不传 `opId` 时不产生任何日志、行为不变。
//!
//! # 每个阶段恰好一条
//!
//! 同一个 `stage` 名字在一次 `OpTrace` 里只落第一条（重复调用忽略）。各流程把自己的
//! 阶段表写在调用处（见 `ipc::param_sync`、`ipc::catalog`）；没走到的分支用
//! [`OpTrace::skip`] 写明原因 —— 日志里缺了某阶段才不等于「函数没执行」。

use std::collections::HashSet;
use std::sync::Mutex;

use serde_json::Value;

use crate::error::AppError;

/// `data` 只收这些键（与前端 `src/app/log/op.ts` 的 `DATA_KEYS` 保持一致）
const DATA_KEYS: &[&str] = &[
    "sha",
    "shaBefore",
    "shaAfter",
    "version",
    "versionBefore",
    "versionAfter",
    "recordId",
    "recordIdBefore",
    "recordIdAfter",
    "compat",
    "schema",
    "client",
    "source",
    "sourceBefore",
    "sourceAfter",
    "mode",
    "modeBefore",
    "modeAfter",
    "count",
    "pending",
    "remaining",
    "cloudReady",
    "indexed",
    "verified",
    "changed",
    "written",
    "release",
    "path",
    "fileName",
    "kind",
    "result",
    "identityId",
    "filled",
    "replaced",
    "compatSnapshot",
];

/// `data` 序列化后的上限（与 `ui.log` 单条 detail 同量级）
const MAX_DATA: usize = 512;
const MAX_FIELD: usize = 128;

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.replace(['\n', '\r'], " ");
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out.replace(['\n', '\r'], " ")
}

/// 只留白名单键；空对象 ⇒ `None`；超长截断加省略号
fn pack_data(value: Option<Value>) -> Option<String> {
    let Value::Object(map) = value? else {
        return None;
    };
    let mut kept = serde_json::Map::new();
    for key in DATA_KEYS {
        if let Some(v) = map.get(*key) {
            kept.insert((*key).to_owned(), v.clone());
        }
    }
    if kept.is_empty() {
        return None;
    }
    let text = serde_json::to_string(&Value::Object(kept)).ok()?;
    Some(cut(&text, MAX_DATA))
}

/// 一次操作的阶段记录器。`op_id` 缺省时全部空操作。
#[derive(Debug)]
pub struct OpTrace {
    op_id: Option<String>,
    action: &'static str,
    target: String,
    seen: Mutex<HashSet<String>>,
}

impl OpTrace {
    pub fn new(op_id: Option<String>, action: &'static str, target: impl Into<String>) -> Self {
        let op_id = op_id.filter(|id| !id.trim().is_empty());
        Self {
            op_id,
            action,
            target: target.into(),
            seen: Mutex::new(HashSet::new()),
        }
    }

    pub fn op_id(&self) -> Option<&str> {
        self.op_id.as_deref()
    }

    /// 走到的阶段（成功）
    pub fn stage(&self, stage: &str, data: Option<Value>) {
        self.emit(stage, "ok", None, data);
    }

    /// 没走到的分支：写清原因
    pub fn skip(&self, stage: &str, reason: &str) {
        self.emit(stage, "skipped", Some(reason), None);
    }

    /// 没走到的分支（带数据）
    pub fn skip_with(&self, stage: &str, reason: &str, data: Option<Value>) {
        self.emit(stage, "skipped", Some(reason), data);
    }

    /// 失败阶段（原因码由调用方给）
    pub fn fail(&self, stage: &str, reason: &str) {
        self.emit(stage, "failed", Some(reason), None);
    }

    /// 失败阶段：原因取 `AppError` 的稳定码（没有就取错误类别的 Debug）
    pub fn fail_with(&self, stage: &str, err: &AppError) {
        let reason = err
            .message_code
            .clone()
            .unwrap_or_else(|| format!("{:?}", err.code));
        self.emit(stage, "failed", Some(&reason), None);
    }

    fn emit(&self, stage: &str, result: &str, reason: Option<&str>, data: Option<Value>) {
        let Some(op_id) = self.op_id.as_deref() else {
            return;
        };
        let first = match self.seen.lock() {
            Ok(mut seen) => seen.insert(stage.to_owned()),
            Err(_) => true,
        };
        if !first {
            return;
        }
        let data_text = pack_data(data);
        tracing::info!(
            target: "ui",
            op_id = %cut(op_id, 64),
            action = %self.action,
            target = %cut(&self.target, MAX_FIELD),
            stage = %cut(stage, 64),
            result = %cut(result, 32),
            reason = %reason.map(|r| cut(r, MAX_FIELD)).unwrap_or_else(|| "-".to_owned()),
            data = %data_text.as_deref().unwrap_or(""),
            "op.stage"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn data_only_keeps_whitelisted_keys() {
        let packed = pack_data(Some(json!({
            "shaAfter": "abc",
            "pending": 2,
            "secretParam": "value=1"
        })))
        .expect("whitelisted keys should survive");
        let parsed: Value = serde_json::from_str(&packed).unwrap();
        assert_eq!(parsed, json!({"shaAfter": "abc", "pending": 2}));
    }

    #[test]
    fn data_is_truncated_to_limit() {
        let long = "x".repeat(2000);
        let packed = pack_data(Some(json!({ "sha": long }))).expect("should pack");
        assert!(packed.chars().count() <= MAX_DATA + 1);
        assert!(packed.ends_with('…'));
    }

    #[test]
    fn missing_op_id_is_a_no_op() {
        let op = OpTrace::new(None, "preset.update", "A1.toml");
        assert_eq!(op.op_id(), None);
        op.stage("sync_read", Some(json!({"pending": 0})));
        op.skip("params_modal", "no_pending_changes");
        op.fail("command", "E_TEST_001");
    }
}
