//! 「校准路径」页的草稿后端：读写 `presets/calib-strokes.toml`。
//!
//! 这份文件是工作台「校准路径」页的**可再编辑草稿**（按盘存线条 + 走法参数），
//! 随仓库走、**不进 `presets/assets/**`、不登记资产库、不触发预设交付链**。
//! 与标注源稿同一条定位；与教程页同一条写盘路线：真源 / 影子树 / 基准三处同字节原子写，
//! 之后别的页保存时事务差集不会把这份重新盖回旧内容。
//!
//! 这一页不参与参数草稿 / 结构事务栈：页头「保存改动」由 `CalibPathPage` 自己登记
//! （`usePageActions`），一次保存 = 整份文档替换；文件不存在不是错误（返回空盘表 + 默认参数）。
//!
//! ★ 2026-12-25：这里**只管草稿层**。草稿要变成后处理真正读取的正式配置，必须另走
//! [`super::calib_apply`] 的「应用为正式配置」事务（校验 → 差异 → 确认），本模块任何写都
//! 不碰 `presets/calibration_models.toml` 与 OTA 副本。

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;
use crate::ipc::traced;

use super::{with_ctx, with_ctx_mut, Ctx};

pub const CALIB_STROKES_FILE: &str = "calib-strokes.toml";

const HEADER: &str = "# 校准路径草稿（工作台「校准路径」页保存；按盘存线条与走法参数，不进交付链）\n# 坐标 STL 原始 mm（相对模型左下角）\n\n";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalibStroke {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibBoardDoc {
    /// 盘的稳定标识（`assetId::plate.name`）
    pub key: String,
    pub strokes: Vec<CalibStroke>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibWalkOptDoc {
    pub round_trip: bool,
    pub right_angle: bool,
    pub no_dwell: bool,
    pub show_path: bool,
    pub stroke_speed: f64,
    pub travel_speed: f64,
    pub first_layer: f64,
    pub stroke_z: f64,
    pub lift_z: f64,
    pub dwell: f64,
    pub order: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibStrokesDoc {
    pub opt: CalibWalkOptDoc,
    pub boards: Vec<CalibBoardDoc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibStrokesView {
    pub path: String,
    pub doc: CalibStrokesDoc,
}

fn default_opt() -> CalibWalkOptDoc {
    CalibWalkOptDoc {
        round_trip: true,
        right_angle: true,
        no_dwell: true,
        show_path: true,
        stroke_speed: 0.0,
        travel_speed: 150.0,
        first_layer: 0.2,
        stroke_z: 0.0,
        lift_z: 3.0,
        dwell: 3.0,
        order: "seq".to_owned(),
    }
}

fn empty_doc() -> CalibStrokesDoc {
    CalibStrokesDoc {
        opt: default_opt(),
        boards: Vec::new(),
    }
}

fn view_of(doc: CalibStrokesDoc) -> CalibStrokesView {
    CalibStrokesView {
        path: format!("presets/{CALIB_STROKES_FILE}"),
        doc,
    }
}

fn read_doc(root: &Path) -> Result<CalibStrokesDoc, AppError> {
    let path = root.join(CALIB_STROKES_FILE);
    if !path.is_file() {
        return Ok(empty_doc());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| AppError::io(format!("读不进 {}：{e}", path.display())))?;
    toml_edit::de::from_str(&text)
        .map_err(|e| AppError::corrupted(format!("{} 形状不对：{e}", path.display())))
}

fn check_doc(doc: &CalibStrokesDoc) -> Result<(), AppError> {
    if !matches!(doc.opt.order.as_str(), "seq" | "hfirst" | "vfirst") {
        return Err(AppError::invalid_argument(format!(
            "线序只能是 seq / hfirst / vfirst，收到 {}",
            doc.opt.order
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for b in &doc.boards {
        if b.key.trim().is_empty() {
            return Err(AppError::invalid_argument("盘标识不能为空".to_owned()));
        }
        if !seen.insert(b.key.as_str()) {
            return Err(AppError::invalid_argument(format!("盘标识重复：{}", b.key)));
        }
        for s in &b.strokes {
            if ![s.x1, s.y1, s.x2, s.y2].iter().all(|v| v.is_finite()) {
                return Err(AppError::invalid_argument(format!(
                    "盘 {} 的线条坐标不是有限数",
                    b.key
                )));
            }
        }
    }
    Ok(())
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("建不了 {}：{e}", parent.display())))?;
    }
    atomic_write(path, bytes)
        .map_err(|e| AppError::io(format!("写不进 {}：{}", path.display(), e.message)))
}

fn write_in(ctx: &mut Ctx, doc: CalibStrokesDoc) -> Result<CalibStrokesView, AppError> {
    check_doc(&doc)?;
    let body = toml_edit::ser::to_string_pretty(&doc)
        .map_err(|e| AppError::internal(format!("校准路径草稿序列化失败：{e}")))?;
    let bytes = format!("{HEADER}{body}").into_bytes();

    write_bytes(&ctx.real_root.join(CALIB_STROKES_FILE), &bytes)?;
    write_bytes(&ctx.shadow_root.join(CALIB_STROKES_FILE), &bytes)?;
    let base = crate::workbench::domain::txn::base_root(&ctx.store.root).join(CALIB_STROKES_FILE);
    if base.parent().is_some_and(Path::exists) {
        write_bytes(&base, &bytes)?;
    }
    Ok(view_of(doc))
}

/// 读整份校准路径草稿（文件不存在是合法状态，不是错误）
#[tauri::command(async)]
pub fn wb_calib_strokes_read() -> Result<CalibStrokesView, AppError> {
    traced("wb_calib_strokes_read", |_| {
        with_ctx(|ctx| Ok(view_of(read_doc(&ctx.real_root)?)))
    })
}

/// 整份替换：校验不通过一个字节都不写
#[tauri::command]
pub fn wb_calib_strokes_write(doc: CalibStrokesDoc) -> Result<CalibStrokesView, AppError> {
    traced("wb_calib_strokes_write", move |_| {
        with_ctx_mut(|ctx| write_in(ctx, doc))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CalibStrokesDoc {
        CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![CalibBoardDoc {
                key: "calibration-combined::校准模型-Precise EASE1".to_owned(),
                strokes: vec![CalibStroke {
                    x1: 7.55,
                    y1: 13.93,
                    x2: 18.25,
                    y2: 13.93,
                }],
            }],
        }
    }

    #[test]
    fn toml_roundtrip() {
        let doc = sample();
        let body = toml_edit::ser::to_string_pretty(&doc).expect("序列化");
        let text = format!("{HEADER}{body}");
        let back: CalibStrokesDoc = toml_edit::de::from_str(&text).expect("反序列化");
        assert_eq!(stamp(&doc), stamp(&back));
        check_doc(&back).expect("校验");
    }

    fn stamp(d: &CalibStrokesDoc) -> String {
        format!("{:?}", (d.opt.order.as_str(), &d.boards))
    }

    /// **草稿保存永远不碰正式配置与 OTA 副本**：草稿层允许随便试错，
    /// 正式档表只能经 `calib_apply` 的「应用为正式配置」事务改写。
    #[test]
    fn draft_write_never_touches_formal_or_ota() {
        use crate::workbench::domain::testkit::Fixture;
        use crate::workbench::store::Store;

        let store_dir = tempfile::tempdir().unwrap();
        let store = Store::at(store_dir.path());
        store.bootstrap().unwrap();
        let (_fx_dir, presets) = Fixture::load().into_parts();
        let root = presets.root().to_path_buf();
        let formal_before = b"# formal must not move\n".to_vec();
        let ota_before = b"# ota must not move\n".to_vec();
        crate::fsx::atomic::atomic_write(&root.join("calibration_models.toml"), &formal_before)
            .unwrap();
        crate::fsx::atomic::atomic_write(
            &root.join("assets/calibration/calibration_models.toml"),
            &ota_before,
        )
        .unwrap();

        let mut ctx = Ctx::with(presets, store).unwrap();
        let doc = CalibStrokesDoc {
            opt: default_opt(),
            boards: vec![CalibBoardDoc {
                key: "calibration-combined::校准模型-Precise EASE1.stl".to_owned(),
                strokes: vec![CalibStroke {
                    x1: 10.0,
                    y1: 12.9,
                    x2: 19.0,
                    y2: 12.9,
                }],
            }],
        };
        write_in(&mut ctx, doc).unwrap();
        assert!(root.join(CALIB_STROKES_FILE).is_file(), "草稿文件应写出来");
        assert_eq!(
            std::fs::read(root.join("calibration_models.toml")).unwrap(),
            formal_before,
            "保存草稿不许改正式配置"
        );
        assert_eq!(
            std::fs::read(root.join("assets/calibration/calibration_models.toml")).unwrap(),
            ota_before,
            "保存草稿不许改 OTA 副本"
        );
    }
}
