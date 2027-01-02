//! **个人参数排序**：只保存用户主动调整过的相对顺序，不改默认布局与参数值。
//!
//! `<appDataDir>/run/param-layout-personal.json`（schema 2）：
//! - 稀疏覆盖：页签 / 分组 / 参数 key 的已移动顺序与跨组映射；
//! - 未出现的页签、分组、参数永远跟随当前版本的默认顺序；
//! - 默认分组结构升级时提升 schema，旧覆盖按空处理，避免旧顺序遮住新默认；
//! - 文件损坏按空布局处理（下次保存重写），不让弹窗打不开。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use postprocess::diag::messages;
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write_json;

pub const PERSONAL_LAYOUT_SCHEMA: u32 = 2;
const LAYOUT_FILE: &str = "run/param-layout-personal.json";

/// 个人布局覆盖（全部字段可选/可空，只记录动过的项）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersonalParamLayout {
    pub schema: u32,
    pub tab_order: Vec<String>,
    /// tabId → 该页签里被调整过的分组顺序（分组 id）。
    pub section_order: BTreeMap<String, Vec<String>>,
    /// sectionId → 该分组里被调整过的参数 key 顺序。
    pub item_order: BTreeMap<String, Vec<String>>,
    /// paramKey → 目标 sectionId（跨组移动；未列出的项留在默认分组）。
    pub moved_items: BTreeMap<String, String>,
}

impl PersonalParamLayout {
    fn sanitize(mut self) -> Self {
        self.schema = PERSONAL_LAYOUT_SCHEMA;
        dedup_ids(&mut self.tab_order);
        self.section_order.retain(|tab, list| {
            if tab.trim().is_empty() {
                return false;
            }
            dedup_ids(list);
            !list.is_empty()
        });
        self.item_order.retain(|section, list| {
            if section.trim().is_empty() {
                return false;
            }
            dedup_ids(list);
            !list.is_empty()
        });
        self.moved_items
            .retain(|key, section| !key.trim().is_empty() && !section.trim().is_empty());
        self
    }
}

fn dedup_ids(list: &mut Vec<String>) {
    let mut seen = std::collections::BTreeSet::new();
    list.retain_mut(|id| {
        let trimmed = id.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
            return false;
        }
        if id != trimmed {
            *id = trimmed.to_owned();
        }
        true
    });
}

/// 个人布局文件落点（绝对路径）。
pub fn path_of(root: &Path) -> PathBuf {
    root.join(LAYOUT_FILE)
}

/// 读个人布局；缺失 / 损坏都返回默认空覆盖（损坏只 warn，不让弹窗打不开）。
pub fn load(root: &Path) -> PersonalParamLayout {
    let path = path_of(root);
    let Ok(bytes) = std::fs::read(&path) else {
        return PersonalParamLayout::default();
    };
    match serde_json::from_slice::<PersonalParamLayout>(&bytes) {
        Ok(layout) if layout.schema == PERSONAL_LAYOUT_SCHEMA => layout.sanitize(),
        Ok(layout) => {
            tracing::info!(
                found = layout.schema,
                expected = PERSONAL_LAYOUT_SCHEMA,
                "个人参数排序为旧版默认结构，本次按新默认顺序显示"
            );
            PersonalParamLayout::default()
        }
        Err(err) => {
            tracing::warn!(error = %err, "个人参数排序文件损坏，本次按默认顺序处理");
            PersonalParamLayout::default()
        }
    }
}

/// 保存个人布局（清洗空串/重复 ID 后原子写）。
pub fn save(root: &Path, layout: PersonalParamLayout) -> Result<PersonalParamLayout, AppError> {
    let clean = layout.sanitize();
    atomic_write_json(&path_of(root), &clean)?;
    Ok(clean)
}

/// 恢复默认：删掉个人覆盖文件（没有也算成功）。
pub fn reset(root: &Path) -> Result<(), AppError> {
    let path = path_of(root);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::io(postprocess::diag::messages::text(
            "ui.runtime.history.391",
            &[],
        ))
        .with_detail(err.to_string())),
    }
}

/// 把一份「本程序导出的排序 JSON」写进用户挑的目录，返回落点。
///
/// 文件名带时刻（`mkpse-param-order-20270102_153045.json`），不覆盖已有文件；
/// 内容先按个人布局解析并清洗，不是本程序导出的格式（schema 对不上）当场报错。
pub fn export_json(dir: &Path, json: &str) -> Result<PathBuf, AppError> {
    let layout: PersonalParamLayout =
        serde_json::from_str(json.trim()).map_err(|err| {
            let detail = err.to_string();
            AppError::invalid_argument(messages::text("ui.ipc.layout.003", &[("v1", detail.as_str())]))
        })?;
    if layout.schema != PERSONAL_LAYOUT_SCHEMA {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.layout.004",
            &[("v1", &layout.schema.to_string())],
        )));
    }
    let path = dir.join(format!(
        "mkpse-param-order-{}.json",
        crate::archive::file_stamp(crate::archive::now_local())
    ));
    atomic_write_json(&path, &layout.sanitize())?;
    Ok(path)
}

/// 读用户挑的那份排序 JSON，校验后存成本机个人排序，返回生效的那份。
pub fn import_from_file(path: &Path, root: &Path) -> Result<PersonalParamLayout, AppError> {
    let bytes = std::fs::read(path).map_err(|err| {
        let detail = err.to_string();
        AppError::not_found(messages::text("ui.ipc.layout.003", &[("v1", detail.as_str())]))
    })?;
    let layout: PersonalParamLayout =
        serde_json::from_slice(&bytes).map_err(|err| {
            let detail = err.to_string();
            AppError::invalid_argument(messages::text(
                "ui.ipc.layout.003",
                &[("v1", detail.as_str())],
            ))
        })?;
    if layout.schema != PERSONAL_LAYOUT_SCHEMA {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.layout.004",
            &[("v1", &layout.schema.to_string())],
        )));
    }
    save(root, layout)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_is_sparse_and_persistent() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), PersonalParamLayout::default());
        let layout = PersonalParamLayout {
            schema: 99,
            tab_order: vec![
                "offset".into(),
                " wiping ".into(),
                "offset".into(),
                "".into(),
            ],
            section_order: BTreeMap::from([(
                "offset".to_string(),
                vec![
                    "space_offset".into(),
                    "glue_height".into(),
                    "space_offset".into(),
                ],
            )]),
            item_order: BTreeMap::from([(
                "space_offset".to_string(),
                vec!["toolhead.offset.x".into(), "toolhead.speed_limit".into()],
            )]),
            moved_items: BTreeMap::from([(
                "wiping.small_feature_factor".into(),
                "space_offset".into(),
            )]),
        };
        let saved = save(d.path(), layout).unwrap();
        assert_eq!(saved.schema, PERSONAL_LAYOUT_SCHEMA);
        assert_eq!(saved.tab_order, vec!["offset", "wiping"]);
        assert_eq!(
            saved.section_order["offset"],
            vec!["space_offset", "glue_height"]
        );
        assert_eq!(load(d.path()), saved);
        reset(d.path()).unwrap();
        assert_eq!(load(d.path()), PersonalParamLayout::default());
        reset(d.path()).unwrap();
    }

    #[test]
    fn old_schema_is_discarded_after_default_layout_upgrade() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        std::fs::write(
            path_of(d.path()),
            br#"{"schema":1,"tabOrder":["wiping","offset"],"sectionOrder":{},"itemOrder":{},"movedItems":{}}"#,
        )
        .unwrap();
        assert_eq!(load(d.path()), PersonalParamLayout::default());
    }

    #[test]
    fn corrupt_file_falls_back_to_default_and_sanitizes_on_save() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        std::fs::write(path_of(d.path()), b"{bad").unwrap();
        assert_eq!(load(d.path()), PersonalParamLayout::default());
        let saved = save(
            d.path(),
            PersonalParamLayout {
                moved_items: BTreeMap::from([
                    ("".to_string(), "space_offset".to_string()),
                    ("toolhead.offset.x".to_string(), " ".to_string()),
                    ("toolhead.offset.y".to_string(), "space_offset".to_string()),
                ]),
                ..PersonalParamLayout::default()
            },
        )
        .unwrap();
        assert_eq!(saved.moved_items.len(), 1);
        assert_eq!(saved.moved_items["toolhead.offset.y"], "space_offset");
    }

    #[test]
    fn export_writes_a_stamped_copy_and_import_reads_it_back() {
        let d = tempfile::tempdir().unwrap();
        let json = serde_json::to_string(&PersonalParamLayout {
            schema: PERSONAL_LAYOUT_SCHEMA,
            tab_order: vec!["wiping".into(), " offset ".into(), "wiping".into()],
            ..PersonalParamLayout::default()
        })
        .unwrap();
        let path = export_json(d.path(), &json).unwrap();
        assert!(
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("mkpse-param-order-") && n.ends_with(".json")),
            "文件名带时刻：{path:?}"
        );
        /* 导出落盘的是清洗后的那份（重复 / 空白 id 不进文件） */
        let text = std::fs::read_to_string(&path).unwrap();
        let back: PersonalParamLayout = serde_json::from_str(&text).unwrap();
        assert_eq!(back.schema, PERSONAL_LAYOUT_SCHEMA);
        assert_eq!(back.tab_order, vec!["wiping", "offset"]);

        /* 导入：读回并保存为本机覆盖 */
        let root = tempfile::tempdir().unwrap();
        let saved = import_from_file(&path, root.path()).unwrap();
        assert_eq!(load(root.path()), saved);

        /* schema 对不上当场报错，本机覆盖不动 */
        let old_path = d.path().join("old.json");
        std::fs::write(&old_path, r#"{"schema":1,"tabOrder":["wiping"]}"#).unwrap();
        assert!(import_from_file(&old_path, root.path()).is_err());
        assert_eq!(load(root.path()), saved);
    }
}
