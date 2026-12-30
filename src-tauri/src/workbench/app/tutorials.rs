//! 「图片教程」页的后端：读写 `presets/tutorials.toml`。
//!
//! 与标注源稿同一条写盘路线：**直接写进仓库真源**（`real_root`），同时把
//! 影子树与基准快照里的同一份文件一起对齐 —— 两侧始终是同一份字节，
//! 之后别的页保存时事务差集不会把这份重新盖回旧内容。
//!
//! 这一页不参与参数草稿 / 结构事务栈：页头「保存改动」由 `TutorialsPage` 自己登记
//! （`usePageActions`），一次保存 = 整份条目替换，先校验形状与资产引用再落盘。

use serde::Serialize;
use std::path::Path;

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;
use crate::ipc::traced;
use crate::presetdata::tutorials::{header_of, render_toml, DEFAULT_HEADER, TUTORIALS_FILE};
use crate::presetdata::Tutorial;

use super::{with_ctx, with_ctx_mut, Ctx};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TutorialsView {
    /// 相对仓库根的源文件路径（给界面显示与 toast 用）
    pub path: String,
    pub tutorials: Vec<Tutorial>,
}

fn view_of(ctx: &Ctx) -> TutorialsView {
    TutorialsView {
        path: format!("presets/{TUTORIALS_FILE}"),
        tutorials: ctx.presets.tutorials.items().to_vec(),
    }
}

/// 写入：校验 → 保留头部注释序列化 → 真源 / 影子 / 基准三处同字节原子写。
fn write_in(ctx: &mut Ctx, items: Vec<Tutorial>) -> Result<TutorialsView, AppError> {
    crate::presetdata::tutorials::check_shape(&items)?;
    crate::presetdata::tutorials::check_assets(&items, &ctx.presets.assets)?;
    let header = std::fs::read_to_string(ctx.real_root.join(TUTORIALS_FILE))
        .map(|t| header_of(&t))
        .unwrap_or_else(|_| DEFAULT_HEADER.to_owned());
    let text = render_toml(&items, &header)?;
    let bytes = text.as_bytes();

    let real = ctx.real_root.join(TUTORIALS_FILE);
    write_bytes(&real, bytes)?;
    let shadow = ctx.shadow_root.join(TUTORIALS_FILE);
    write_bytes(&shadow, bytes)?;
    let base = crate::workbench::domain::txn::base_root(&ctx.store.root).join(TUTORIALS_FILE);
    if base.parent().is_some_and(Path::exists) {
        write_bytes(&base, bytes)?;
    }

    ctx.reload_presets()?;
    Ok(view_of(ctx))
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("建不了 {}：{e}", parent.display())))?;
    }
    atomic_write(path, bytes)
        .map_err(|e| AppError::io(format!("写不进 {}：{}", path.display(), e.message)))
}

/// 读整份教程（当前仓库里的那一份）
#[tauri::command(async)]
pub fn wb_tutorials_read() -> Result<TutorialsView, AppError> {
    traced("wb_tutorials_read", |_| with_ctx(|ctx| Ok(view_of(ctx))))
}

/// 整份替换：校验不通过一个字节都不写
#[tauri::command(async)]
pub fn wb_tutorials_write(tutorials: Vec<Tutorial>) -> Result<TutorialsView, AppError> {
    traced("wb_tutorials_write", move |_| {
        with_ctx_mut(|ctx| write_in(ctx, tutorials))
    })
}
