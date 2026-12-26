//! **导出日志时附带的最近几条后处理记录**（2026-12-17）。
//!
//! # 它做什么
//!
//! 开发者拿到一包日志，常要的是"再看一眼那几次后处理到底吃了什么"。这一模块把
//! 最近 [`LIMIT`] 条执行记录的三件套（meta + 两份 G-code）挑出来，交给
//! [`crate::ipc::diagnostics`] 一起打进 zip。只**读**归档树，不写盘。
//!
//! # 三条口径
//!
//! 1. **只带三件套**：不带 3MF —— `_meta.json` 只存模型名不存路径，用户自己切片的那份
//!    根本拿不到；带了也是一堆取巧的文件，不如不带。
//! 2. **三件套原样复制**：不改一个字节，日志那边的脱敏也不套到它们头上。
//! 3. **一份都不在盘上的记录不占名额**：这样的记录没有可交出去的东西。

use tauri::AppHandle;

use crate::error::AppError;

use super::report;

/// 附带几条。作者点名 3 条。
pub(crate) const LIMIT: usize = 3;

/// 一条附带记录：它自己的 id + 真在盘上的三件套。
#[derive(Debug, Clone)]
pub(crate) struct AttachedReport {
    pub(crate) id: String,
    pub(crate) parts: Vec<report::ExportPart>,
}

/// 整批附带内容。`notes` 是给 `summary.txt` 的事实行（哪条记录没带成）。
#[derive(Debug, Clone, Default)]
pub(crate) struct Attachments {
    pub(crate) reports: Vec<AttachedReport>,
    pub(crate) notes: Vec<String>,
}

impl Attachments {
    pub(crate) fn report_count(&self) -> usize {
        self.reports.len()
    }
}

/// 汇总最近 [`LIMIT`] 条记录。**只读**：打开导出框与真正打包各调一次，
/// 两处拿到同一份清单（与日志那边的"框里写几份、包里就几份"同一条纪律）。
pub(crate) fn collect(app: &AppHandle) -> Result<Attachments, AppError> {
    let root = report::history_root(app)?;
    let summaries = report::collect(&root);
    let mut out = Attachments::default();

    for sum in summaries.into_iter().take(LIMIT) {
        let (day_dir, meta_path) = match report::record_paths(&root, &sum.id) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let model_name = report::model_name_of(&meta_path);
        let base = report::export_base(&sum.id, model_name.as_deref());
        let parts = report::parts_of(&day_dir, &sum.id, &base);

        /* 一份文件都不在盘上 ⇒ 不占附带名额，并在摘要里说明 */
        if parts.is_empty() {
            out.notes
                .push(format!("记录 {}：三件套不在盘上，未附带", sum.id));
            continue;
        }
        out.reports.push(AttachedReport { id: sum.id, parts });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods)]

    use super::*;

    #[test]
    fn limit_is_three() {
        assert_eq!(LIMIT, 3);
    }

    #[test]
    fn an_attachment_keeps_only_the_parts_present_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let day = d.path().join("2026-12-17");
        std::fs::create_dir_all(&day).unwrap();
        let id = "63288.1_20261011_142431";
        std::fs::write(
            day.join(format!("{id}_meta.json")),
            r#"{"modelName":"帕姆"}"#,
        )
        .unwrap();
        std::fs::write(day.join(format!("{id}_original.gcode")), "; 原件").unwrap();

        let model_name = report::model_name_of(&day.join(format!("{id}_meta.json")));
        let base = report::export_base(id, model_name.as_deref());
        let parts = report::parts_of(&day, id, &base);
        assert_eq!(parts.len(), 2, "缺的那份不进包");
        assert!(parts.iter().all(|p| p.src.is_file()));
    }
}
