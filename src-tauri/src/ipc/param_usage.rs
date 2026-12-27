//! 本机参数使用统计的读命令：只读 `run/preset-history`，不上传、不写入预设。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::AppError;
use crate::runtime::param_usage;
use crate::runtime::Catalog;

/// 一条参数使用统计（`known=false` 的旧 key 保留原始历史，但界面不参与排序）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamUsageEntryDto {
    pub key: String,
    pub label: String,
    pub tab: String,
    pub tab_id: String,
    pub section: String,
    pub section_id: String,
    pub known: bool,
    pub batches: u32,
    pub raw_changes: u32,
    pub first_ts: i64,
    pub last_ts: i64,
    pub last_from: String,
    pub last_to: String,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamUsageStatsDto {
    pub window_days: u32,
    pub generated_at: i64,
    pub files: u32,
    pub ignored_files: u32,
    pub total_entries: u64,
    pub params: Vec<ParamUsageEntryDto>,
}

struct ParamMeta {
    label: String,
    tab_id: String,
    tab_label: String,
    section_id: String,
    section_label: String,
    unit: Option<String>,
}

fn current_meta(catalog: &Catalog) -> HashMap<String, ParamMeta> {
    let reg = &catalog.registry;
    let labels: HashMap<&str, &str> = reg
        .params
        .iter()
        .map(|p| (p.key.as_str(), p.label.as_str()))
        .collect();
    let units: HashMap<&str, Option<String>> = reg
        .params
        .iter()
        .map(|p| (p.key.as_str(), p.unit.clone()))
        .collect();
    let mut tab_labels: HashMap<&str, &str> = HashMap::new();
    let mut section_labels: HashMap<(&str, &str), &str> = HashMap::new();
    for tab in &reg.tabs {
        tab_labels.insert(tab.id.as_str(), tab.label.as_str());
        for section in &tab.sections {
            section_labels.insert(
                (tab.id.as_str(), section.id.as_str()),
                section.label.as_str(),
            );
        }
    }
    let mut out = HashMap::new();
    for tab in &reg.layout {
        let tab_label = tab_labels.get(tab.id.as_str()).copied().unwrap_or(&tab.id);
        for section in &tab.sections {
            let section_label = section_labels
                .get(&(tab.id.as_str(), section.id.as_str()))
                .copied()
                .unwrap_or(&section.id);
            for item in &section.items {
                let key = item.param_key.as_str();
                let label = labels.get(key).copied().unwrap_or(key);
                out.insert(
                    item.param_key.clone(),
                    ParamMeta {
                        label: label.to_owned(),
                        tab_id: tab.id.clone(),
                        tab_label: tab_label.to_owned(),
                        section_id: section.id.clone(),
                        section_label: section_label.to_owned(),
                        unit: units.get(key).cloned().flatten(),
                    },
                );
            }
        }
    }
    out
}

#[tauri::command]
pub fn get_param_usage_stats(
    app: AppHandle,
    window_days: u32,
) -> Result<ParamUsageStatsDto, AppError> {
    crate::ipc::traced("getParamUsageStats", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        let report = param_usage::stats(&root, window_days);
        let meta = crate::runtime::load_released_catalog(&root)
            .ok()
            .map(|catalog| current_meta(&catalog))
            .unwrap_or_default();
        let params = report
            .params
            .into_iter()
            .map(|entry| {
                let mut dto = ParamUsageEntryDto {
                    key: entry.key,
                    label: entry.label,
                    tab: entry.tab,
                    tab_id: String::new(),
                    section: entry.section,
                    section_id: String::new(),
                    known: false,
                    batches: entry.batches,
                    raw_changes: entry.raw_changes,
                    first_ts: entry.first_ts,
                    last_ts: entry.last_ts,
                    last_from: entry.last_from,
                    last_to: entry.last_to,
                    unit: entry.unit,
                };
                if let Some(meta) = meta.get(&dto.key) {
                    dto.known = true;
                    dto.label = meta.label.clone();
                    dto.tab = meta.tab_label.clone();
                    dto.tab_id = meta.tab_id.clone();
                    dto.section = meta.section_label.clone();
                    dto.section_id = meta.section_id.clone();
                    dto.unit = meta.unit.clone();
                }
                dto
            })
            .collect();
        Ok(ParamUsageStatsDto {
            window_days: report.window_days,
            generated_at: report.generated_at,
            files: report.files,
            ignored_files: report.ignored_files,
            total_entries: report.total_entries,
            params,
        })
    })
}
