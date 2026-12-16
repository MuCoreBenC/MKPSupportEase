//! **更新绑定三态**（Following / Paused / Detached）的转换口径。
//!
//! - Following：跟随上游更新（更新匹配、提示、写入都放行）；
//! - Paused：暂停跟随（保留身份、来源、更新线与全部历史；可直接恢复 Following）；
//! - Detached：完全分离（不参与更新；普通切换不能恢复，只能经显式重新绑定流程）。
//!
//! 本模块只做纯状态转换，不读写盘；落盘与校验在服务层 / IPC 薄适配层。

use postprocess::diag::messages;

use crate::error::AppError;

use super::preset_scope::UpdateBinding;

/// 一次绑定操作：恢复跟随 / 暂停 / 完全分离 / 显式重新绑定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingOp {
    Follow,
    Pause,
    Detach,
    Rebind,
}

impl BindingOp {
    /// 从 IPC / 契约的目标绑定状态解析操作。
    /// - `follow` ⇒ 普通恢复（Paused 可恢复；Detached 需走重绑）
    /// - `pause` ⇒ 暂停
    /// - `detach` ⇒ 完全分离
    /// - `rebind` ⇒ 显式重新绑定流程
    pub fn from_target(target: UpdateBinding) -> Self {
        match target {
            UpdateBinding::Following => BindingOp::Follow,
            UpdateBinding::Paused => BindingOp::Pause,
            UpdateBinding::Detached => BindingOp::Detach,
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            BindingOp::Follow => "follow",
            BindingOp::Pause => "pause",
            BindingOp::Detach => "detach",
            BindingOp::Rebind => "rebind",
        }
    }
}

/// 绑定转换失败的原因（稳定词，供上层映射错误码）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingError {
    /// Detached 只能通过显式重新绑定恢复 Following
    RebindRequired,
}

/// 纯转换：从当前状态执行操作，得到新状态。
pub fn transition(current: UpdateBinding, op: BindingOp) -> Result<UpdateBinding, BindingError> {
    match (current, op) {
        (UpdateBinding::Detached, BindingOp::Follow) => Err(BindingError::RebindRequired),
        (_, BindingOp::Follow) => Ok(UpdateBinding::Following),
        /* 暂停是“不跟随”的较轻状态；已经完全分离则维持 Detached，不降级 */
        (UpdateBinding::Detached, BindingOp::Pause) => Ok(UpdateBinding::Detached),
        (_, BindingOp::Pause) => Ok(UpdateBinding::Paused),
        (_, BindingOp::Detach) => Ok(UpdateBinding::Detached),
        (_, BindingOp::Rebind) => Ok(UpdateBinding::Following),
    }
}

/// 把 IPC 传入的绑定状态字符串解析为枚举（严格，不猜）。
pub fn parse_binding(raw: &str) -> Option<UpdateBinding> {
    match raw.trim() {
        "following" | "follow" => Some(UpdateBinding::Following),
        "paused" | "pause" => Some(UpdateBinding::Paused),
        "detached" | "detach" => Some(UpdateBinding::Detached),
        _ => None,
    }
}

/// 供 IPC 薄适配：把转换错误映射为稳定错误。
pub fn apply_operation(
    current: UpdateBinding,
    op: BindingOp,
) -> Result<UpdateBinding, AppError> {
    transition(current, op)
        .map_err(|_| AppError::invalid_argument(messages::text("ui.runtime.local.519", &[])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn following_and_paused_toggle_freely() {
        assert_eq!(
            transition(UpdateBinding::Following, BindingOp::Pause).unwrap(),
            UpdateBinding::Paused
        );
        assert_eq!(
            transition(UpdateBinding::Paused, BindingOp::Follow).unwrap(),
            UpdateBinding::Following
        );
        assert_eq!(
            transition(UpdateBinding::Following, BindingOp::Detach).unwrap(),
            UpdateBinding::Detached
        );
    }

    #[test]
    fn detached_requires_explicit_rebind_not_plain_follow() {
        assert_eq!(
            transition(UpdateBinding::Detached, BindingOp::Follow),
            Err(BindingError::RebindRequired)
        );
        assert_eq!(
            transition(UpdateBinding::Detached, BindingOp::Rebind).unwrap(),
            UpdateBinding::Following
        );
        assert_eq!(
            transition(UpdateBinding::Detached, BindingOp::Pause).unwrap(),
            UpdateBinding::Detached,
            "对完全分离执行暂停仍是完全分离"
        );
    }

    #[test]
    fn parse_binding_is_strict() {
        assert_eq!(parse_binding("following"), Some(UpdateBinding::Following));
        assert_eq!(parse_binding("paused"), Some(UpdateBinding::Paused));
        assert_eq!(parse_binding("detached"), Some(UpdateBinding::Detached));
        assert_eq!(parse_binding("unknown"), None);
    }
}
