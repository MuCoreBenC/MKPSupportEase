//! 错误模型 —— 前端能看懂的那一种错。
//!
//! 一个 command 出错时，前端需要三样东西：**能给人看的话**（message）、**能让代码分支的码**
//! （code）、**能去日志里查的线索**（traceId）。技术细节（io error 的原文、路径、序号）
//! 属于第四样，放 detail，界面默认不展示。
//!
//! 字段名与 `src/api/contract.ts` 的 `AppError` 逐字段对齐，靠本文件末尾那个单元测试钉住 ——
//! serde 的 `camelCase` 与 TS 的接口是两份声明，没有编译器帮忙对照，只能靠测试。

use serde::Serialize;

/// 错误分类。前端按它分支，所以值是稳定契约，不能随手改名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// 要的东西不存在（文件、预设、模型）
    NotFound,
    /// 越界访问：路径穿出数据根、写只读区
    PermissionDenied,
    /// 入参不合法（绝对路径、空 id、数值越界）
    InvalidArgument,
    /// 文件在，但内容读不成合法结构
    Corrupted,
    /// 校验和不符 —— 云端原件与本地副本对不上
    ShaMismatch,
    /// 落盘/读盘失败
    Io,
    /// 这个口子还没接（骨架阶段的常态）
    NotImplemented,
    /// 兜底：没归类的内部错误
    Internal,
    /// 客户端**读不懂**这一代数据：文件没坏、也不是下载失败，是**能力不足**。
    ///
    /// 与 [`Corrupted`] / [`Internal`] 严格分开：那两个说的是"数据/程序出了问题"，
    /// 这一档说的是"这份数据是新结构，当前客户端还不具备读它的能力"——
    /// 用户要做的是**去升级客户端**，而不是"重下一份"或"重试"。
    NotSupported,
    /// 用户中途取消了这一趟（备份 / 恢复的协作式取消）。
    Cancelled,
}

/// 跨 IPC 边界的错误结构。
///
/// `#[serde(rename_all = "camelCase")]` 让 `trace_id` 变成 `traceId`。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: ErrorCode,
    /// 可以直接显示给用户的中文。不要往这里塞 io error 的英文原文
    pub message: String,
    /// 本次调用的 trace id；`-` 表示这条错误还没被 command 包装层盖章
    pub trace_id: String,
    /**
     * **稳定错误码**（`E_*_NNN` / `W_*_NNN`）—— 与 [`ErrorCode`] 那个英文类别不是一个东西。
     *
     * 2026-10-19（作者：「不用错误码吗」）：作者定的"每一条用户能读到的句子都必须有码"
     * 以前只落在后处理/钩子那条链上（`crates/postprocess/messages.toml`），客户端的交付、
     * 读写、更新这些**没有码** —— 用户把错误码贴给 AI 时无码可贴。
     *
     * 码住在**这句话的渲染处**（谁拼句子谁给码），不在这张表里另开一份对照：
     * 同一件事只有一个地方说得清它是什么码。
     *
     * `None` = 这一条还没迁（界面照旧只显示人话）。界面不自己判空，走 [`AppError::text`]。
     */
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_code: Option<String>,
    /// 技术细节，给开发看。界面可以折叠显示
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            trace_id: "-".into(),
            message_code: None,
            detail: None,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::PermissionDenied, message)
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, message)
    }

    pub fn corrupted(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Corrupted, message)
    }

    pub fn sha_mismatch(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ShaMismatch, message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Io, message)
    }

    pub fn not_implemented(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotImplemented, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    /// 读不懂这一代数据（能力不足）。
    ///
    /// ★ message 只写**用户能懂的话**：不许出现结构签名 / 最低客户端版本 / schema 这些词
    /// （作者定的禁区）。技术细节放 [`AppError::with_detail`]。
    pub fn not_supported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotSupported, message)
    }

    /// 用户中途取消（备份 / 恢复）。
    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Cancelled, message)
    }

    /// 附技术细节
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// 盖上**稳定错误码**（`E_*_NNN`）。
    ///
    /// 码住在拼这句话的那一处（见 [`AppError::message_code`] 那段）。
    /// 同一句话只许盖一次 —— 盖两次说明两层在抢同一件事，调用方该把码给到位的那一层。
    pub fn with_message_code(mut self, code: impl Into<String>) -> Self {
        self.message_code = Some(code.into());
        self
    }

    /// **给用户看的那一句** = 人话 + 尾注的码（`（E_DELIVERY_STALE_001）`）。
    ///
    /// 界面直接用它，不再自己拼 —— 拼法只有这一处，于是"有码 / 没码"两种长得一样。
    pub fn text(&self) -> String {
        match &self.message_code {
            None => self.message.clone(),
            Some(code) => format!("{}（{code}）", self.message),
        }
    }

    /// 把 [`AppError::text`] 那句写进 `message` —— **跨 IPC 交给前端的就是它**。
    ///
    /// `messageCode` 一并留着（要单独拿码的人用得上）；`message` 那句从此自己带码，
    /// 于是前端所有 `errorText()` 调用点天然带码，不用逐处记得拼。
    pub fn text_err(self) -> Self {
        let text = self.text();
        Self {
            message: text,
            ..self
        }
    }

    /// 盖 trace id。由 command 包装层统一调用，业务代码不用管
    pub fn with_trace(mut self, trace_id: &str) -> Self {
        self.trace_id = trace_id.to_owned();
        self
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{:?}] {}", self.code, self.message)?;
        if let Some(d) = &self.detail {
            write!(f, " ({d})")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}

/// io 错误一律转成 `IO` + 中文 message，英文原文进 detail。
///
/// `NotFound` 单独分出来：它在业务上多半不是"出错"，而是"没有这一份"，前端要能分支。
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => AppError::not_found(
                ::postprocess::diag::messages::text("ui.error.not_found", &[]),
            )
            .with_detail(e.to_string()),
            std::io::ErrorKind::PermissionDenied => AppError::permission_denied(
                ::postprocess::diag::messages::text("ui.error.permission", &[]),
            )
            .with_detail(e.to_string()),
            _ => AppError::io(::postprocess::diag::messages::text("ui.error.io", &[]))
                .with_detail(e.to_string()),
        }
    }
}

/// 原子写的最后一步（`persist`）失败
impl From<tempfile::PersistError> for AppError {
    fn from(e: tempfile::PersistError) -> Self {
        AppError::io(::postprocess::diag::messages::text("ui.error.persist", &[]))
            .with_detail(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::corrupted(::postprocess::diag::messages::text("ui.error.json", &[]))
            .with_detail(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字段名必须与 src/api/contract.ts 的 `AppError` 一致。
    /// 那边是 `{ code, message, traceId, messageCode?, detail? }`，`code` 是
    /// SCREAMING_SNAKE_CASE 的字符串联合。
    #[test]
    fn serializes_with_contract_field_names() {
        let err = AppError::not_found("没有这一份预设")
            .with_message_code("E_PRESET_READ_001")
            .with_detail("presetIndex[\"x\"] 未命中")
            .with_trace("018f...");
        let v: serde_json::Value = serde_json::to_value(&err).unwrap();

        assert_eq!(v["code"], "NOT_FOUND");
        assert_eq!(v["message"], "没有这一份预设");
        assert_eq!(v["traceId"], "018f...");
        assert_eq!(v["messageCode"], "E_PRESET_READ_001");
        assert_eq!(v["detail"], "presetIndex[\"x\"] 未命中");
        // 只有这五个键，多一个就说明契约漂了
        assert_eq!(v.as_object().unwrap().len(), 5);
    }

    /// detail / messageCode 为空时整个键不出现，前端 `'detail' in err` 才有意义
    #[test]
    fn omits_detail_when_absent() {
        let v = serde_json::to_value(AppError::internal("出错了")).unwrap();
        assert!(v.get("detail").is_none());
        assert!(v.get("messageCode").is_none());
        assert_eq!(v["traceId"], "-");
    }

    /// **码收在句尾**（2026-10-19 作者：「不用错误码吗」）——
    /// 有码与没码两种只差这一截，界面因此只有一种长相。
    #[test]
    fn text_appends_the_code_when_present() {
        let plain = AppError::internal("出了点问题");
        assert_eq!(plain.text(), "出了点问题", "没码就只是一句人话");

        let coded = AppError::sha_mismatch("文件对不上").with_message_code("E_DELIVERY_SHA_001");
        assert_eq!(coded.text(), "文件对不上（E_DELIVERY_SHA_001）");
    }

    #[test]
    fn all_codes_are_screaming_snake_case() {
        let cases = [
            (ErrorCode::NotFound, "NOT_FOUND"),
            (ErrorCode::PermissionDenied, "PERMISSION_DENIED"),
            (ErrorCode::InvalidArgument, "INVALID_ARGUMENT"),
            (ErrorCode::Corrupted, "CORRUPTED"),
            (ErrorCode::ShaMismatch, "SHA_MISMATCH"),
            (ErrorCode::Io, "IO"),
            (ErrorCode::NotImplemented, "NOT_IMPLEMENTED"),
            (ErrorCode::Internal, "INTERNAL"),
            (ErrorCode::NotSupported, "NOT_SUPPORTED"),
            (ErrorCode::Cancelled, "CANCELLED"),
        ];
        for (code, want) in cases {
            assert_eq!(serde_json::to_value(code).unwrap(), want);
        }
    }

    #[test]
    fn io_not_found_maps_to_not_found() {
        let e: AppError = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file").into();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert!(e.detail.is_some(), "英文原文要进 detail");
    }

    /// 「不支持」是**独立的一档**：既不与"内容坏了"（CORRUPTED）同码，
    /// 也不与"内部错误"（INTERNAL）同码 —— 用户要做的事完全不同（去升级 vs 重下 vs 重试）。
    #[test]
    fn not_supported_is_its_own_error_code() {
        let e = AppError::not_supported("此预设需要更新版 SupportEase");
        assert_eq!(e.code, ErrorCode::NotSupported);
        assert_ne!(e.code, ErrorCode::Corrupted);
        assert_ne!(e.code, ErrorCode::Internal);
        assert_ne!(e.code, ErrorCode::NotImplemented);
        assert_eq!(serde_json::to_value(e.code).unwrap(), "NOT_SUPPORTED");
    }
}
