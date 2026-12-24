use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{webview::PageLoadEvent, AppHandle, Manager, RunEvent, WebviewWindow};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Threading::CreateMutexW;

const AUTO_SHOW_DURATION: Duration = Duration::from_secs(30);

mod commands;
pub mod events;
pub mod hotkey;
pub mod ipc;
pub mod models;
pub mod processor_adapter;
pub mod replay_service;
pub mod runtime_config;
pub mod state;

#[derive(Default)]
pub struct OverlayVisibilityState {
    hidden_by_hotkey: AtomicBool,
    auto_hide_generation: AtomicU64,
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn acquire_single_instance() -> bool {
    let name: Vec<u16> = "Local\\StatsNtDamageReportWatcher\0"
        .encode_utf16()
        .collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return true;
    }
    // ERROR_ALREADY_EXISTS means another watcher instance is already running.
    (unsafe { GetLastError() }) != 183
}

fn setup_tray(app: &AppHandle, visibility: Arc<OverlayVisibilityState>) -> Result<(), String> {
    let toggle_item = MenuItem::with_id(app, "toggle", "Show / Hide window", true, None::<&str>)
        .map_err(|error| error.to_string())?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)
        .map_err(|error| error.to_string())?;
    let menu = Menu::with_items(app, &[&toggle_item, &quit_item])
        .map_err(|error| error.to_string())?;
    let icon = Image::from_bytes(include_bytes!("../icons/tray.png"))
        .map_err(|error| error.to_string())?;
    let menu_visibility = Arc::clone(&visibility);
    let tray_visibility = visibility;
    TrayIconBuilder::with_id("statsnt-tray")
        .icon(icon)
        .tooltip("Stats'nt Damage Report")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "toggle" => {
                if let Some(window) = main_window(app) {
                    toggle_overlay(&window, &menu_visibility);
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(window) = main_window(tray.app_handle()) {
                    toggle_overlay(&window, &tray_visibility);
                }
            }
        })
        .build(app)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn hide_overlay(window: &WebviewWindow, visibility: &OverlayVisibilityState) {
    visibility
        .auto_hide_generation
        .fetch_add(1, Ordering::SeqCst);
    visibility.hidden_by_hotkey.store(true, Ordering::SeqCst);
    let _ = window.hide();
}

fn show_overlay(window: &WebviewWindow, visibility: &OverlayVisibilityState) {
    visibility
        .auto_hide_generation
        .fetch_add(1, Ordering::SeqCst);
    visibility.hidden_by_hotkey.store(false, Ordering::SeqCst);
    let _ = window.show();
    let _ = window.set_focus();
}

fn toggle_overlay(window: &WebviewWindow, visibility: &OverlayVisibilityState) {
    match window.is_visible() {
        Ok(true) => hide_overlay(window, visibility),
        _ => show_overlay(window, visibility),
    }
}

pub fn reveal_for_new_replay(app: &AppHandle) {
    let Some(visibility) = app.try_state::<Arc<OverlayVisibilityState>>() else {
        return;
    };
    if !visibility.hidden_by_hotkey.load(Ordering::SeqCst) {
        return;
    }
    let Some(window) = main_window(app) else {
        return;
    };

    let _ = window.show();
    let _ = window.set_focus();

    let generation = visibility
        .auto_hide_generation
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(AUTO_SHOW_DURATION);
        let Some(visibility) = app_handle.try_state::<Arc<OverlayVisibilityState>>() else {
            return;
        };
        if visibility.auto_hide_generation.load(Ordering::SeqCst) != generation
            || !visibility.hidden_by_hotkey.load(Ordering::SeqCst)
        {
            return;
        }
        if let Some(window) = main_window(&app_handle) {
            if window.is_visible().unwrap_or(false) {
                let _ = window.hide();
            }
        }
    });
}

pub fn run() {
    if !acquire_single_instance() {
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--headless") {
        run_headless();
        return;
    }

    let state = Arc::new(state::AppState::new());
    let visibility = Arc::new(OverlayVisibilityState::default());
    let service_slot: Arc<Mutex<Option<Arc<replay_service::ReplayService>>>> =
        Arc::new(Mutex::new(None));
    let sink_slot: Arc<Mutex<Option<Arc<dyn ipc::EventSink>>>> = Arc::new(Mutex::new(None));
    let on_command = pipe_command_handler(
        Arc::clone(&state),
        Arc::clone(&service_slot),
        Arc::clone(&sink_slot),
    );
    let app = tauri::Builder::default()
        .manage(Arc::clone(&state))
        .manage(Arc::clone(&visibility))
        .setup({
            let state = Arc::clone(&state);
            let visibility = Arc::clone(&visibility);
            let service_slot = Arc::clone(&service_slot);
            let sink_slot = Arc::clone(&sink_slot);
            let on_command = Arc::clone(&on_command);
            move |app| {
                let toggle_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyN);
                let widget_hidden = Arc::new(AtomicBool::new(true));
                let hotkey_widget_hidden = Arc::clone(&widget_hidden);
                let hotkey_sink_slot = Arc::clone(&sink_slot);
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new()
                        .with_handler(move |_app, shortcut, event| {
                            if shortcut == &toggle_shortcut
                                && event.state() == ShortcutState::Pressed
                            {
                                let hidden = !hotkey_widget_hidden.load(Ordering::SeqCst);
                                hotkey_widget_hidden.store(hidden, Ordering::SeqCst);
                                if let Some(sink) = hotkey_sink_slot
                                    .lock()
                                    .ok()
                                    .and_then(|slot| slot.clone())
                                {
                                    sink.emit(
                                        "hotkey-toggle",
                                        serde_json::json!({ "hidden": hidden }),
                                    );
                                }
                            }
                        })
                        .build(),
                )?;
                if let Err(error) = app.global_shortcut().register(toggle_shortcut) {
                    eprintln!("Alt+N global shortcut unavailable: {error}");
                }
                let result = (|| {
                    let config_dir = app
                        .path()
                        .app_config_dir()
                        .map_err(|error| format!("Could not resolve app config path: {error}"))?;
                    let app_data_dir = app
                        .path()
                        .app_data_dir()
                        .map_err(|error| format!("Could not resolve app data path: {error}"))?;
                    migrate_legacy_dir(&config_dir);
                    migrate_legacy_dir(&app_data_dir);
                    let config =
                        runtime_config::RuntimeConfig::load_or_create(&config_dir, &app_data_dir)?;
                    let server = Arc::new(
                        ipc::PipeServer::start(ipc::PIPE_NAME, on_command)
                            .map_err(|error| format!("Named pipe server could not start: {error}"))?,
                    );
                    if let Ok(mut slot) = sink_slot.lock() {
                        *slot = Some(Arc::clone(&server) as Arc<dyn ipc::EventSink>);
                    }
                    let service = Arc::new(replay_service::ReplayService::start_with_sink(
                        config,
                        app.handle().clone(),
                        server as Arc<dyn ipc::EventSink>,
                        Arc::clone(&state),
                    )?);
                    if let Ok(mut slot) = service_slot.lock() {
                        *slot = Some(Arc::clone(&service));
                    }
                    if !app.manage(service) {
                        return Err("Replay service was already registered.".to_string());
                    }
                    Ok::<(), String>(())
                })();

                if let Err(error) = result {
                    eprintln!("Replay service could not start: {error}");
                    if let Ok(status) =
                        state.set_status(models::ReportStatusKind::Failed, Some(error.clone()))
                    {
                        if let Err(emit_error) = events::emit_status(
                            Some(app.handle()),
                            None,
                            status.status,
                            status.message,
                        ) {
                            eprintln!("{emit_error}");
                        }
                    }
                }
                if let Some(window) = main_window(app.handle()) {
                    let _ = window.hide();
                }
                if let Err(error) = setup_tray(app.handle(), Arc::clone(&visibility)) {
                    eprintln!("Could not create system tray icon: {error}");
                }
                Ok(())
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::frontend_ready,
            commands::select_round,
            commands::load_replay
        ])
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Finished {
                if let Err(error) =
                    webview.eval("document.documentElement.style.background = 'transparent';")
                {
                    eprintln!("Failed to make the WebView canvas transparent: {error}");
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Stats'nt Tauri overlay");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::Exit) {
            if let Some(service) = app_handle.try_state::<Arc<replay_service::ReplayService>>() {
                service.shutdown();
            }
        }
    });
}

fn run_headless() {
    let state = Arc::new(state::AppState::new());
    let config_dir = default_config_dir();
    let app_data_dir = default_app_data_dir();
    migrate_legacy_dir(&config_dir);
    migrate_legacy_dir(&app_data_dir);
    let config = match runtime_config::RuntimeConfig::load_or_create(&config_dir, &app_data_dir) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("Replay service could not start: {error}");
            std::process::exit(1);
        }
    };

    let service_slot: Arc<Mutex<Option<Arc<replay_service::ReplayService>>>> =
        Arc::new(Mutex::new(None));
    let sink_slot: Arc<Mutex<Option<Arc<dyn ipc::EventSink>>>> = Arc::new(Mutex::new(None));
    let on_command = pipe_command_handler(
        Arc::clone(&state),
        Arc::clone(&service_slot),
        Arc::clone(&sink_slot),
    );

    let server = match ipc::PipeServer::start(ipc::PIPE_NAME, on_command) {
        Ok(server) => Arc::new(server),
        Err(error) => {
            eprintln!("Named pipe server could not start: {error}");
            std::process::exit(1);
        }
    };
    if let Ok(mut slot) = sink_slot.lock() {
        *slot = Some(Arc::clone(&server) as Arc<dyn ipc::EventSink>);
    }

    let service = match replay_service::ReplayService::start_headless(
        config,
        Arc::clone(&state),
        server.clone() as Arc<dyn ipc::EventSink>,
    ) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            eprintln!("Replay service could not start: {error}");
            std::process::exit(1);
        }
    };
    if let Ok(mut slot) = service_slot.lock() {
        *slot = Some(Arc::clone(&service));
    }

    let headless_hidden = Arc::new(AtomicBool::new(true));
    let hotkey_sink: Arc<dyn ipc::EventSink> = server.clone();
    let hotkey_hidden = Arc::clone(&headless_hidden);
    if let Err(error) = hotkey::start_alt_n_toggle(Arc::new(move || {
        let hidden = !hotkey_hidden.load(Ordering::SeqCst);
        hotkey_hidden.store(hidden, Ordering::SeqCst);
        hotkey_sink.emit(
            "hotkey-toggle",
            serde_json::json!({ "hidden": hidden }),
        );
    })) {
        eprintln!("{error}");
    }

    eprintln!(
        "Stats'nt headless engine running on {}. Press Ctrl+C to stop.",
        ipc::PIPE_NAME
    );
    loop {
        std::thread::sleep(Duration::from_secs(3600));
        let _ = &service;
    }
}

fn pipe_command_handler(
    command_state: Arc<state::AppState>,
    command_services: Arc<Mutex<Option<Arc<replay_service::ReplayService>>>>,
    command_sink: Arc<Mutex<Option<Arc<dyn ipc::EventSink>>>>,
) -> Arc<dyn Fn(Value) + Send + Sync + 'static> {
    Arc::new(move |message: Value| {
        let message_type = message.get("type").and_then(Value::as_str).unwrap_or("");
        let sink: Arc<dyn ipc::EventSink> = match command_sink.lock().ok().and_then(|slot| slot.clone()) {
            Some(sink) => sink,
            None => return,
        };
        match message_type {
            "frontend_ready" => {
                if let Ok(Some(report)) = command_state.snapshot() {
                    if let Ok(payload) = serde_json::to_value(report) {
                        sink.emit(events::MATCH_REPORT_EVENT, payload);
                    }
                }
                if let Ok(status) = command_state.status() {
                    if let Ok(payload) = serde_json::to_value(status) {
                        sink.emit(events::REPORT_STATUS_EVENT, payload);
                    }
                }
            }
            "select_round" => {
                let Some(round_id) = message.get("roundId").and_then(Value::as_str) else {
                    return;
                };
                match command_state.select_round(round_id) {
                    Ok((report, round)) => {
                        emit_json(&sink, events::MATCH_REPORT_EVENT, &report);
                        emit_json(
                            &sink,
                            events::ROUND_SELECTED_EVENT,
                            &serde_json::json!({ "roundId": round.id }),
                        );
                        emit_json(&sink, events::ROUND_UPDATED_EVENT, &round);
                        if let Ok(status) = command_state.status() {
                            emit_json(&sink, events::REPORT_STATUS_EVENT, &status);
                        }
                    }
                    Err(error) => {
                        emit_json(
                            &sink,
                            events::REPORT_STATUS_EVENT,
                            &serde_json::json!({ "status": "error", "message": error }),
                        );
                    }
                }
            }
            "load_replay" => {
                let service = command_services.lock().ok().and_then(|slot| slot.clone());
                let Some(service) = service else {
                    return;
                };
                std::thread::spawn(move || {
                    let path = rfd::FileDialog::new()
                        .add_filter("Rainbow Six replay", &["rec"])
                        .pick_file();
                    if let Some(path) = path {
                        if let Err(error) = service.enqueue_manual_replay(path) {
                            eprintln!("Could not load manual replay: {error}");
                        }
                    }
                });
            }
            _ => {}
        }
    })
}

fn emit_json(sink: &Arc<dyn ipc::EventSink>, event: &str, payload: &impl serde::Serialize) {
    if let Ok(value) = serde_json::to_value(payload) {
        sink.emit(event, value);
    }
}

fn migrate_legacy_dir(new_dir: &std::path::Path) {
    let Some(name) = new_dir.file_name().and_then(|value| value.to_str()) else {
        return;
    };
    let legacy_name = match name {
        "statsnt.damage-report" => "cc.statscc.damage-report",
        ".statsnt" => ".statscc",
        ".statsnt-data" => ".statscc-data",
        _ => return,
    };
    let Some(parent) = new_dir.parent() else {
        return;
    };
    let legacy = parent.join(legacy_name);
    if !new_dir.exists() && legacy.is_dir() {
        let _ = std::fs::rename(&legacy, new_dir);
    }
    if new_dir.is_dir() {
        let config_path = new_dir.join("replay-service.json");
        if let Ok(contents) = std::fs::read_to_string(&config_path) {
            let updated = contents.replace(legacy_name, name);
            if updated != contents {
                let _ = std::fs::write(&config_path, updated);
            }
        }
    }
}

fn default_config_dir() -> std::path::PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return std::path::PathBuf::from(appdata).join("statsnt.damage-report");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
        .join(".statsnt")
}

fn default_app_data_dir() -> std::path::PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return std::path::PathBuf::from(appdata).join("statsnt.damage-report");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
        .join(".statsnt-data")
}

#[cfg(test)]
mod tests {
    use super::migrate_legacy_dir;

    #[test]
    fn legacy_data_directory_is_moved_and_config_paths_are_rewritten() {
        let root = std::env::temp_dir().join(format!(
            "statsnt-migrate-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old_dir = root.join("cc.statscc.damage-report");
        let new_dir = root.join("statsnt.damage-report");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::write(
            old_dir.join("replay-service.json"),
            r#"{"output_dir":"C:\Users\x\AppData\Roaming\cc.statscc.damage-report\processed_output"}"#,
        )
        .unwrap();

        migrate_legacy_dir(&new_dir);

        assert!(!old_dir.exists());
        let contents = std::fs::read_to_string(new_dir.join("replay-service.json")).unwrap();
        assert!(contents.contains("statsnt.damage-report"));
        assert!(!contents.contains("cc.statscc"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
