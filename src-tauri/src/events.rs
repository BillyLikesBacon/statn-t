use std::sync::Arc;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::ipc::EventSink;
use crate::models::{MatchReport, ReportStatus, ReportStatusKind, RoundReport, RoundSelection};

pub const MATCH_REPORT_EVENT: &str = "match-report";
pub const ROUND_SELECTED_EVENT: &str = "round-selected";
pub const ROUND_UPDATED_EVENT: &str = "round-updated";
pub const REPORT_STATUS_EVENT: &str = "report-state";
pub const ROUND_DETECTED_EVENT: &str = "round-detected";

pub fn emit_match_report(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    report: &MatchReport,
) -> Result<(), String> {
    publish(
        app,
        sink,
        MATCH_REPORT_EVENT,
        serde_json::to_value(report)
            .map_err(|error| format!("Could not serialize match report: {error}"))?,
    )
}

pub fn emit_round_selected(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    round_id: String,
) -> Result<(), String> {
    publish(
        app,
        sink,
        ROUND_SELECTED_EVENT,
        serde_json::to_value(RoundSelection { round_id })
            .map_err(|error| format!("Could not serialize round selection: {error}"))?,
    )
}

pub fn emit_round_update(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    round: &RoundReport,
) -> Result<(), String> {
    publish(
        app,
        sink,
        ROUND_UPDATED_EVENT,
        serde_json::to_value(round)
            .map_err(|error| format!("Could not serialize round update: {error}"))?,
    )
}

pub fn emit_status(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    status: ReportStatusKind,
    message: Option<String>,
) -> Result<(), String> {
    publish(
        app,
        sink,
        REPORT_STATUS_EVENT,
        serde_json::to_value(ReportStatus { status, message })
            .map_err(|error| format!("Could not serialize report status: {error}"))?,
    )
}

pub fn emit_round_detected(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    file_name: &str,
) {
    let _ = publish(
        app,
        sink,
        ROUND_DETECTED_EVENT,
        json!({ "file": file_name }),
    );
}

fn publish(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    event: &str,
    payload: Value,
) -> Result<(), String> {
    if let Some(app) = app {
        app.emit(event, payload.clone())
            .map_err(|error| format!("Could not send {event} to the frontend: {error}"))?;
    }
    if let Some(sink) = sink {
        sink.emit(event, payload);
    }
    Ok(())
}
