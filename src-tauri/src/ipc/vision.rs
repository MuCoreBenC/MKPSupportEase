//! Photos arrive as bytes from a user-selected File. No paths, filesystem
//! capability, preset changes or network calls are needed for this command.
use crate::vision::{self, Frame, Issue, Measurement, Observations};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Analysis<T> {
    Value(T),
    Rejected(Issue),
}

impl<T> From<Result<T, Issue>> for Analysis<T> {
    fn from(result: Result<T, Issue>) -> Self {
        match result {
            Ok(value) => Self::Value(value),
            Err(reason) => Self::Rejected(reason),
        }
    }
}

#[tauri::command]
pub async fn analyze_xy_photo(data: String) -> Analysis<Frame> {
    tauri::async_runtime::spawn_blocking(move || vision::analyze(&data))
        .await
        .unwrap_or(Err(Issue::Image))
        .into()
}

#[tauri::command]
pub async fn analyze_xy_photo_tuned(data: String, level: Option<usize>) -> Analysis<Frame> {
    tauri::async_runtime::spawn_blocking(move || vision::analyze_tuned(&data, level))
        .await
        .unwrap_or(Err(Issue::Image))
        .into()
}

#[tauri::command]
pub fn measure_xy(observations: Observations) -> Analysis<Measurement> {
    vision::measure(observations).into()
}
