use std::sync::Arc;

use tauri::{AppHandle, Manager, State};

use crate::{
    events::{emit_match_report, emit_round_selected, emit_round_update, emit_status},
    replay_service::ReplayService,
    state::AppState,
};

#[tauri::command]
pub fn frontend_ready(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let status = state.status()?;
    if let Some(report) = state.snapshot()? {
        if !report
            .rounds
            .iter()
            .any(|round| round.id == report.current_round_id)
        {
            return Err("The selected round is missing from the match report.".to_string());
        }
        emit_match_report(Some(&app), None, &report)?;
    }

    emit_status(Some(&app), None, status.status, status.message)
}

#[tauri::command]
pub fn select_round(
    round_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let (report, round) = state.select_round(&round_id)?;
    emit_match_report(Some(&app), None, &report)?;
    emit_round_selected(Some(&app), None, round.id.clone())?;
    emit_round_update(Some(&app), None, &round)?;
    let status = state.status()?;
    emit_status(Some(&app), None, status.status, status.message)
}

#[tauri::command]
pub async fn load_replay(app: AppHandle) -> Result<(), String> {
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Rainbow Six replay", &["rec"])
            .pick_file()
    })
    .await
    .map_err(|error| format!("Replay file picker failed: {error}"))?;

    let Some(path) = path else {
        return Ok(());
    };
    let service = app
        .try_state::<Arc<ReplayService>>()
        .ok_or_else(|| "Replay service is not available.".to_string())?;
    service.enqueue_manual_replay(path)
}
