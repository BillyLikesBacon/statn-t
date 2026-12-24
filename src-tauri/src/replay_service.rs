use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, NaiveDateTime};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::AppHandle;

use crate::events::{emit_match_report, emit_round_detected, emit_status};
use crate::ipc::EventSink;
use crate::reveal_for_new_replay;
use crate::models::{MatchReport, ReportStatusKind};
use crate::processor_adapter::adapt_match_analysis;
use crate::runtime_config::RuntimeConfig;
use crate::state::AppState;

struct ProcessedReport {
    report: MatchReport,
    order_ms: i64,
}

trait ReplayProcessor: Send + Sync + 'static {
    fn process(
        &self,
        path: &Path,
        config: &RuntimeConfig,
        cancelled: &AtomicBool,
        force_reprocess: bool,
    ) -> Result<Option<ProcessedReport>, String>;
}

struct ProcessorPipeline;

impl ReplayProcessor for ProcessorPipeline {
    fn process(
        &self,
        path: &Path,
        config: &RuntimeConfig,
        cancelled: &AtomicBool,
        force_reprocess: bool,
    ) -> Result<Option<ProcessedReport>, String> {
        let Some(processed) = r6_processor::watcher::process_single_replay_with_options(
            path,
            &config.exporter_path,
            &config.output_dir,
            &config.database_path,
            cancelled,
            force_reprocess,
        )
        .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };

        let order_ms = match_order_ms(&processed.analysis, path);
        let Some(round_id) = processed
            .analysis
            .rounds
            .iter()
            .max_by_key(|round| (round.round_number.unwrap_or_default(), &round.round_id))
            .map(|round| round.round_id.as_str())
        else {
            let message = "Processor analysis contains no reportable rounds.".to_string();
            r6_processor::database::record_replay_status(
                &config.database_path,
                &processed.canonical_path,
                processed.file_size,
                &processed.file_hash,
                "failed",
                Some(&message),
            )
            .map_err(|error| format!("{message} SQLite status update failed: {error}"))?;
            return Err(message);
        };

        let report = adapt_match_analysis(&processed.analysis, round_id).map_err(|error| {
            let message = format!("Could not adapt replay analysis: {error}");
            if let Err(db_error) = r6_processor::database::record_replay_status(
                &config.database_path,
                &processed.canonical_path,
                processed.file_size,
                &processed.file_hash,
                "failed",
                Some(&message),
            ) {
                eprintln!("Could not record adapter failure in SQLite: {db_error}");
            }
            message
        })?;

        Ok(Some(ProcessedReport { report, order_ms }))
    }
}

pub struct ReplayService {
    cancelled: Arc<AtomicBool>,
    watcher: Mutex<Option<RecommendedWatcher>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    sender: mpsc::Sender<ReplayRequest>,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    notified: Arc<Mutex<HashSet<PathBuf>>>,
    log_path: PathBuf,
}

struct ReplayRequest {
    path: PathBuf,
    force_reprocess: bool,
}

impl ReplayService {
    pub fn start(
        config: RuntimeConfig,
        app: AppHandle,
        state: Arc<AppState>,
    ) -> Result<Self, String> {
        Self::start_with_processor(config, Some(app), state, Arc::new(ProcessorPipeline))
    }

    pub fn start_with_sink(
        config: RuntimeConfig,
        app: AppHandle,
        sink: Arc<dyn EventSink>,
        state: Arc<AppState>,
    ) -> Result<Self, String> {
        Self::start_with_processor_and_sink(
            config,
            Some(app),
            Some(sink),
            state,
            Arc::new(ProcessorPipeline),
        )
    }

    pub fn start_headless(
        config: RuntimeConfig,
        state: Arc<AppState>,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self, String> {
        Self::start_with_processor_and_sink(
            config,
            None,
            Some(sink),
            state,
            Arc::new(ProcessorPipeline),
        )
    }

    fn start_with_processor(
        config: RuntimeConfig,
        app: Option<AppHandle>,
        state: Arc<AppState>,
        processor: Arc<dyn ReplayProcessor>,
    ) -> Result<Self, String> {
        Self::start_with_processor_and_sink(config, app, None, state, processor)
    }

    fn start_with_processor_and_sink(
        config: RuntimeConfig,
        app: Option<AppHandle>,
        sink: Option<Arc<dyn EventSink>>,
        state: Arc<AppState>,
        processor: Arc<dyn ReplayProcessor>,
    ) -> Result<Self, String> {
        config.validate()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let in_flight = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let notified = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let (sender, receiver) = mpsc::channel::<ReplayRequest>();
        let log_path = config.output_dir.join("replay-service.log");
        let log_path_callback = log_path.clone();
        let in_flight_callback = Arc::clone(&in_flight);
        let notified_callback = Arc::clone(&notified);
        let sender_callback = sender.clone();
        let app_for_watcher = app.clone();
        let sink_for_watcher = sink.clone();

        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            let event = match result {
                Ok(event) => event,
                Err(error) => {
                    log_event(&log_path_callback, &format!("WATCH ERROR {error}"));
                    eprintln!("Replay watcher notification failed: {error}");
                    return;
                }
            };
            for path in replay_paths_from_event(&event) {
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("replay.rec");
                match enqueue_replay_path(
                    path.clone(),
                    false,
                    &in_flight_callback,
                    &sender_callback,
                ) {
                    Ok(true) => {
                        // The game can touch the file while it is still being
                        // written. Pop up and report the detection only once
                        // per replay file; later writes just queue a retry.
                        let first_detection = notified_callback
                            .lock()
                            .map(|mut notified| notified.insert(path.clone()))
                            .unwrap_or(false);
                        log_event(
                            &log_path_callback,
                            &format!(
                                "{} {file_name}",
                                if first_detection { "DETECTED" } else { "CHANGED" }
                            ),
                        );
                        if first_detection {
                            if let Some(app) = app_for_watcher.as_ref() {
                                reveal_for_new_replay(app);
                            }
                            emit_round_detected(
                                app_for_watcher.as_ref(),
                                sink_for_watcher.as_ref(),
                                &file_name,
                            );
                        }
                    }
                    Ok(false) => {}
                    Err(error) => {
                        log_event(
                            &log_path_callback,
                            &format!("QUEUE ERROR {file_name}: {error}"),
                        );
                        eprintln!("Could not queue replay {file_name}: {error}");
                    }
                }
            }
        })
        .map_err(|error| format!("Could not create replay watcher: {error}"))?;

        watcher
            .watch(&config.replay_dir, RecursiveMode::Recursive)
            .map_err(|error| {
                format!(
                    "Could not watch replay directory {}: {error}",
                    config.replay_dir.display()
                )
            })?;

        let worker_app = app.clone();
        let worker_sink = sink.clone();
        let worker_cancelled = Arc::clone(&cancelled);
        let worker_in_flight = Arc::clone(&in_flight);
        let worker_sender = sender.clone();
        let worker_state = Arc::clone(&state);
        let worker_config = config.clone();
        let worker = thread::Builder::new()
            .name("statsnt-replay-worker".to_string())
            .spawn(move || {
                worker_loop(
                    receiver,
                    worker_cancelled,
                    worker_in_flight,
                    worker_state,
                    worker_config,
                    worker_app,
                    worker_sink,
                    processor,
                    worker_sender,
                );
            })
            .map_err(|error| format!("Could not start replay worker: {error}"))?;

        update_status(
            app.as_ref(),
            sink.as_ref(),
            &state,
            ReportStatusKind::Watching,
            Some("Watching for new replay files.".to_string()),
        );
        log_event(
            &log_path,
            &format!("WATCHING {}", config.replay_dir.display()),
        );

        Ok(Self {
            cancelled,
            watcher: Mutex::new(Some(watcher)),
            worker: Mutex::new(Some(worker)),
            sender,
            in_flight,
            notified,
            log_path,
        })
    }

    pub fn enqueue_manual_replay(&self, path: PathBuf) -> Result<(), String> {
        let path = validate_manual_replay_path(&path)?;
        if self.cancelled.load(Ordering::SeqCst) {
            return Err("Replay processing is shutting down.".to_string());
        }
        match enqueue_replay_path(path.clone(), true, &self.in_flight, &self.sender)? {
            true => {
                if let Ok(mut notified) = self.notified.lock() {
                    notified.insert(path.clone());
                }
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("replay.rec");
                log_event(
                    &self.log_path,
                    &format!("MANUAL QUEUED {file_name} (reprocess enabled)"),
                );
                Ok(())
            }
            false => Err("This replay is already queued or being processed.".to_string()),
        }
    }

    pub fn shutdown(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut watcher) = self.watcher.lock() {
            watcher.take();
        }
        if let Ok(mut worker) = self.worker.lock() {
            if let Some(worker) = worker.take() {
                if let Err(error) = worker.join() {
                    eprintln!("Replay worker exited unexpectedly: {error:?}");
                }
            }
        }
        log_event(&self.log_path, "SHUTDOWN complete");
    }
}

impl Drop for ReplayService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn validate_manual_replay_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_file() || !r6_processor::watcher::is_rec_file(path) {
        return Err("Select an existing .rec replay file.".to_string());
    }
    std::fs::canonicalize(path).map_err(|error| format!("Could not resolve replay path: {error}"))
}

fn worker_loop(
    receiver: mpsc::Receiver<ReplayRequest>,
    cancelled: Arc<AtomicBool>,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    state: Arc<AppState>,
    config: RuntimeConfig,
    app: Option<AppHandle>,
    sink: Option<Arc<dyn EventSink>>,
    processor: Arc<dyn ReplayProcessor>,
    sender: mpsc::Sender<ReplayRequest>,
) {
    while !cancelled.load(Ordering::SeqCst) {
        let request = match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let path = request.path;
        let signature_before = file_signature(&path);
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("replay.rec")
            .to_string();
        update_status(
            app.as_ref(),
            sink.as_ref(),
            &state,
            ReportStatusKind::Processing,
            Some(if request.force_reprocess {
                format!("Loading {file_name} (reprocessing existing data).")
            } else {
                format!("Processing {file_name}.")
            }),
        );
        log_event(
            &config.output_dir.join("replay-service.log"),
            &format!("PROCESSING {file_name}"),
        );

        match processor.process(&path, &config, &cancelled, request.force_reprocess) {
            Ok(Some(processed)) => {
                let incoming_match_id = processed.report.match_id.clone();
                match state.merge_report(processed.report, processed.order_ms) {
                    Ok(Some(report)) => {
                        let mut publish_failed = false;
                        if report.match_id == incoming_match_id {
                            match emit_report(app.as_ref(), sink.as_ref(), &report) {
                                Ok(true) => log_event(
                                    &config.output_dir.join("replay-service.log"),
                                    &format!("REPORT AVAILABLE match={incoming_match_id}"),
                                ),
                                Ok(false) => log_event(
                                    &config.output_dir.join("replay-service.log"),
                                    &format!("REPORT STORED match={incoming_match_id}"),
                                ),
                                Err(error) => {
                                    log_event(
                                        &config.output_dir.join("replay-service.log"),
                                        &format!("PUBLISH FAILED {file_name}: {error}"),
                                    );
                                    update_status(
                                        app.as_ref(),
                                        sink.as_ref(),
                                        &state,
                                        ReportStatusKind::Failed,
                                        Some(error),
                                    );
                                    publish_failed = true;
                                }
                            }
                        } else {
                            log_event(
                                &config.output_dir.join("replay-service.log"),
                                &format!("STORED OLDER MATCH match={incoming_match_id}"),
                            );
                        }
                        if !publish_failed {
                            update_status(
                                app.as_ref(),
                                sink.as_ref(),
                                &state,
                                ReportStatusKind::Available,
                                None,
                            );
                        }
                    }
                    Ok(None) => update_idle_status(app.as_ref(), sink.as_ref(), &state),
                    Err(error) => {
                        log_event(
                            &config.output_dir.join("replay-service.log"),
                            &format!("STATE FAILED {file_name}: {error}"),
                        );
                        eprintln!("Could not store report for {file_name}: {error}");
                        update_status(
                            app.as_ref(),
                            sink.as_ref(),
                            &state,
                            ReportStatusKind::Failed,
                            Some(error),
                        );
                    }
                }
            }
            Ok(None) => {
                log_event(
                    &config.output_dir.join("replay-service.log"),
                    &format!("SKIPPED DUPLICATE {file_name}"),
                );
                update_idle_status(app.as_ref(), sink.as_ref(), &state);
            }
            Err(_error) if cancelled.load(Ordering::SeqCst) => {
                log_event(
                    &config.output_dir.join("replay-service.log"),
                    &format!("CANCELLED {file_name}"),
                );
                update_idle_status(app.as_ref(), sink.as_ref(), &state);
            }
            Err(error) => {
                log_event(
                    &config.output_dir.join("replay-service.log"),
                    &format!("FAILED {file_name}: {error}"),
                );
                update_status(
                    app.as_ref(),
                    sink.as_ref(),
                    &state,
                    ReportStatusKind::Failed,
                    Some(error),
                );
            }
        }

        match in_flight.lock() {
            Ok(mut in_flight) => {
                in_flight.remove(&path);
            }
            Err(error) => eprintln!("Could not clear replay queue entry: {error}"),
        }

        // A write that lands while the exporter is busy can be missed by the
        // filesystem watcher. If the replay changed during processing, queue
        // it again so the report is built from the final file.
        if !cancelled.load(Ordering::SeqCst) && file_signature(&path) != signature_before {
            match enqueue_replay_path(path.clone(), false, &in_flight, &sender) {
                Ok(true) => log_event(
                    &config.output_dir.join("replay-service.log"),
                    &format!("REQUEUED {file_name} (file changed during processing)"),
                ),
                Ok(false) => {}
                Err(error) => eprintln!("Could not requeue changed replay {file_name}: {error}"),
            }
        }
    }
}

fn file_signature(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.len(), metadata.modified().ok()))
}

fn replay_paths_from_event(event: &Event) -> Vec<PathBuf> {
    let relevant = matches!(
        event.kind,
        EventKind::Create(_)
            | EventKind::Modify(notify::event::ModifyKind::Name(_))
            | EventKind::Modify(notify::event::ModifyKind::Data(_))
    );
    if !relevant {
        return Vec::new();
    }
    event
        .paths
        .iter()
        .filter(|path| path.is_file() && r6_processor::watcher::is_rec_file(path))
        .cloned()
        .collect()
}

fn enqueue_replay_path(
    path: PathBuf,
    force_reprocess: bool,
    in_flight: &Mutex<HashSet<PathBuf>>,
    sender: &mpsc::Sender<ReplayRequest>,
) -> Result<bool, String> {
    let inserted = in_flight
        .lock()
        .map_err(|error| format!("Replay watcher queue is unavailable: {error}"))?
        .insert(path.clone());
    if !inserted {
        return Ok(false);
    }
    if sender
        .send(ReplayRequest {
            path: path.clone(),
            force_reprocess,
        })
        .is_err()
    {
        if let Ok(mut in_flight) = in_flight.lock() {
            in_flight.remove(&path);
        }
        return Err("Replay worker stopped before the file could be queued.".to_string());
    }
    Ok(true)
}

fn match_order_ms(analysis: &r6_processor::analysis::MatchAnalysis, replay_path: &Path) -> i64 {
    let recorded_at = analysis
        .raw_json
        .values()
        .filter_map(|value| value.get("datetime").and_then(serde_json::Value::as_str))
        .filter_map(parse_recorded_timestamp)
        .max();
    recorded_at.unwrap_or_else(|| {
        std::fs::metadata(replay_path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(system_time_millis)
            .unwrap_or_default()
    })
}

fn parse_recorded_timestamp(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .map(|timestamp| timestamp.timestamp_millis())
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%d-%H-%M-%S")
                .ok()
                .map(|timestamp| timestamp.and_utc().timestamp_millis())
        })
}

fn system_time_millis(value: SystemTime) -> Option<i64> {
    value
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
}

fn update_idle_status(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    state: &AppState,
) {
    let status = match state.has_report() {
        Ok(true) => ReportStatusKind::Available,
        Ok(false) => ReportStatusKind::Watching,
        Err(error) => {
            eprintln!("Could not inspect report state: {error}");
            ReportStatusKind::Failed
        }
    };
    update_status(app, sink, state, status, None);
}

fn update_status(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    state: &AppState,
    status: ReportStatusKind,
    message: Option<String>,
) {
    match state.set_status(status, message.clone()) {
        Ok(status) => {
            if app.is_some() || sink.is_some() {
                if let Err(error) = emit_status(app, sink, status.status, status.message) {
                    eprintln!("{error}");
                }
            }
        }
        Err(error) => eprintln!("Could not update report status: {error}"),
    }
}

fn emit_report(
    app: Option<&AppHandle>,
    sink: Option<&Arc<dyn EventSink>>,
    report: &MatchReport,
) -> Result<bool, String> {
    if app.is_some() || sink.is_some() {
        emit_match_report(app, sink, report)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn log_event(path: &Path, message: &str) {
    let write_result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(file, "{} {message}", chrono::Utc::now().to_rfc3339())
    })();
    if let Err(error) = write_result {
        eprintln!(
            "Could not write replay service log {}: {error}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind, RenameMode};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn recognizes_new_and_renamed_rec_events_case_insensitively() {
        let root = test_dir();
        let created = root.join("new.REC");
        let renamed = root.join("renamed.rec");
        std::fs::write(&created, b"fixture").expect("created replay");
        std::fs::write(&renamed, b"fixture").expect("renamed replay");
        let create_event =
            Event::new(EventKind::Create(CreateKind::File)).add_path(created.clone());
        let rename_event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(root.join("temporary.tmp"))
            .add_path(renamed.clone());

        let write_event = Event::new(EventKind::Modify(ModifyKind::Data(
            notify::event::DataChange::Any,
        )))
        .add_path(created.clone());

        assert_eq!(replay_paths_from_event(&create_event), vec![created.clone()]);
        assert_eq!(replay_paths_from_event(&rename_event), vec![renamed]);
        assert_eq!(replay_paths_from_event(&write_event), vec![created]);
        remove_test_dir(root);
    }

    #[test]
    fn ignores_existing_files_until_a_filesystem_event_arrives() {
        let root = test_dir();
        let existing = root.join("old.rec");
        std::fs::write(&existing, b"fixture").expect("existing replay");
        let (sender, receiver) = mpsc::channel::<ReplayRequest>();
        let mut seen = HashSet::new();

        assert!(receiver.try_recv().is_err());
        let event = Event::new(EventKind::Create(CreateKind::File)).add_path(existing.clone());
        for path in replay_paths_from_event(&event) {
            if seen.insert(path.clone()) {
                sender
                    .send(ReplayRequest {
                        path,
                        force_reprocess: false,
                    })
                    .expect("event enqueue");
            }
        }
        assert_eq!(receiver.recv().expect("new event").path, existing);
        remove_test_dir(root);
    }

    #[test]
    fn an_in_flight_path_is_enqueued_only_once() {
        let path = PathBuf::from(r"C:\replays\round.rec");
        let in_flight = Mutex::new(HashSet::new());
        let (sender, receiver) = mpsc::channel();
        assert!(
            enqueue_replay_path(path.clone(), true, &in_flight, &sender).expect("first enqueue")
        );
        assert!(
            !enqueue_replay_path(path.clone(), false, &in_flight, &sender)
                .expect("duplicate enqueue")
        );
        let request = receiver.recv().expect("queued once");
        assert_eq!(request.path, path);
        assert!(request.force_reprocess);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn manual_replay_requires_an_existing_rec_file_and_canonicalizes_it() {
        let root = test_dir();
        let replay = root.join("historical.REC");
        let wrong_extension = root.join("not-a-replay.txt");
        std::fs::write(&replay, b"fixture").expect("replay fixture");
        std::fs::write(&wrong_extension, b"fixture").expect("other fixture");

        assert_eq!(
            validate_manual_replay_path(&replay).expect("valid replay"),
            std::fs::canonicalize(&replay).expect("canonical replay")
        );
        assert!(validate_manual_replay_path(&wrong_extension).is_err());
        assert!(validate_manual_replay_path(&root.join("missing.rec")).is_err());
        remove_test_dir(root);
    }

    #[test]
    fn watcher_processes_only_new_and_renamed_files_and_shuts_down() {
        let root = test_dir();
        let replay_dir = root.join("replays");
        std::fs::create_dir_all(&replay_dir).expect("replay directory");
        let existing = replay_dir.join("historical.rec");
        std::fs::write(&existing, b"existing replay").expect("existing replay");
        let config = make_config(&root, &replay_dir);
        let processor = Arc::new(RecordingProcessor::default());
        let state = Arc::new(AppState::new());
        let service = ReplayService::start_with_processor(
            config,
            None,
            Arc::clone(&state),
            processor.clone(),
        )
        .expect("watcher starts");

        std::thread::sleep(Duration::from_millis(250));
        assert!(processor.files.lock().expect("recorded files").is_empty());

        let created = replay_dir.join("created.rec");
        std::fs::write(&created, b"new replay").expect("new replay");
        wait_for_count(&processor.files, 1);

        let temporary = replay_dir.join("upload.tmp");
        let renamed = replay_dir.join("renamed.REC");
        std::fs::write(&temporary, b"renamed replay").expect("temporary replay");
        std::fs::rename(&temporary, &renamed).expect("rename to rec");
        wait_for_count(&processor.files, 2);

        service.shutdown();
        assert_eq!(
            state.status().expect("runtime status").status,
            ReportStatusKind::Watching
        );
        remove_test_dir(root);
    }

    #[test]
    fn worker_processes_replays_sequentially() {
        let root = test_dir();
        let replay_dir = root.join("replays");
        std::fs::create_dir_all(&replay_dir).expect("replay directory");
        let config = make_config(&root, &replay_dir);
        let processor = Arc::new(RecordingProcessor {
            delay: Duration::from_millis(150),
            ..RecordingProcessor::default()
        });
        let service = ReplayService::start_with_processor(
            config,
            None,
            Arc::new(AppState::new()),
            processor.clone(),
        )
        .expect("watcher starts");

        std::fs::write(replay_dir.join("first.rec"), b"one").expect("first replay");
        std::fs::write(replay_dir.join("second.rec"), b"two").expect("second replay");
        wait_for_count(&processor.files, 2);
        service.shutdown();

        assert_eq!(
            processor.maximum_active.load(Ordering::SeqCst),
            1,
            "the single worker must never process two replays at once"
        );
        remove_test_dir(root);
    }

    #[test]
    fn cancellation_restores_available_status_and_preserves_the_last_report() {
        let root = test_dir();
        let replay_dir = root.join("replays");
        std::fs::create_dir_all(&replay_dir).expect("replay directory");
        let config = make_config(&root, &replay_dir);
        let state = Arc::new(AppState::new());
        state
            .merge_report(last_valid_report(), 100)
            .expect("seed last valid report");
        let service = ReplayService::start_with_processor(
            config,
            None,
            Arc::clone(&state),
            Arc::new(CancellationProcessor),
        )
        .expect("watcher starts");

        std::fs::write(replay_dir.join("cancelled.rec"), b"new replay").expect("new replay");
        wait_for_status(&state, ReportStatusKind::Processing);
        service.shutdown();

        assert_eq!(
            state.status().expect("runtime status").status,
            ReportStatusKind::Available
        );
        let report = state.snapshot().expect("last report remains available");
        assert_eq!(report.expect("report remains stored").match_id, "match-1");
        remove_test_dir(root);
    }

    #[test]
    fn a_failed_file_can_be_retried_after_a_later_rename_event() {
        let root = test_dir();
        let replay_dir = root.join("replays");
        std::fs::create_dir_all(&replay_dir).expect("replay directory");
        let config = make_config(&root, &replay_dir);
        let state = Arc::new(AppState::new());
        let processor = Arc::new(RetryProcessor::default());
        let service = ReplayService::start_with_processor(
            config,
            None,
            Arc::clone(&state),
            processor.clone(),
        )
        .expect("watcher starts");

        let replay = replay_dir.join("retry.rec");
        std::fs::write(&replay, b"retry").expect("replay file");
        wait_for_calls(&processor.calls, 1);
        wait_for_status(&state, ReportStatusKind::Failed);

        let temporary = replay_dir.join("retry.tmp");
        std::fs::rename(&replay, &temporary).expect("temporary rename");
        std::fs::rename(&temporary, &replay).expect("retry rename");
        wait_for_calls(&processor.calls, 2);
        wait_for_status(&state, ReportStatusKind::Watching);
        service.shutdown();
        remove_test_dir(root);
    }

    #[test]
    fn a_processed_fixture_report_reaches_runtime_state() {
        let Ok(fixture_path) = std::env::var("R6_PROCESSOR_FIXTURE") else {
            return;
        };
        let fixture_path = PathBuf::from(fixture_path);
        if !fixture_path.is_dir() {
            return;
        }

        let root = test_dir();
        let replay_dir = root.join("replays");
        std::fs::create_dir_all(&replay_dir).expect("replay directory");
        let config = make_config(&root, &replay_dir);
        let state = Arc::new(AppState::new());
        assert!(state.snapshot().expect("initial state").is_none());
        let service = ReplayService::start_with_processor(
            config,
            None,
            Arc::clone(&state),
            Arc::new(FixtureProcessor { fixture_path }),
        )
        .expect("watcher starts");

        std::fs::write(replay_dir.join("fixture-trigger.rec"), b"not a replay")
            .expect("test event trigger");
        let report = wait_for_report(&state);
        assert_eq!(report.data_source, "replay_export");
        assert!(!report.rounds.is_empty());
        assert!(report
            .rounds
            .iter()
            .any(|round| round.id == report.current_round_id));
        service.shutdown();
        remove_test_dir(root);
    }

    fn test_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "statsnt-replay-service-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).expect("temporary directory");
        path
    }

    fn make_config(root: &Path, replay_dir: &Path) -> RuntimeConfig {
        let exporter = root.join("recexport.exe");
        std::fs::write(&exporter, b"test-only placeholder").expect("placeholder exporter");
        let output_dir = root.join("output");
        RuntimeConfig {
            replay_dir: replay_dir.to_path_buf(),
            exporter_path: exporter,
            database_path: output_dir.join("r6_replays.db"),
            output_dir,
        }
    }

    fn wait_for_count(files: &Mutex<Vec<PathBuf>>, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if files.lock().expect("recorded files").len() >= expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for replay watcher"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_calls(calls: &AtomicUsize, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if calls.load(Ordering::SeqCst) >= expected {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for retry");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_status(state: &AppState, expected: ReportStatusKind) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if state.status().expect("runtime status").status == expected {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for status");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_report(state: &AppState) -> MatchReport {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(report) = state.snapshot().expect("runtime state") {
                return report;
            }
            assert!(Instant::now() < deadline, "timed out waiting for report");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn remove_test_dir(path: PathBuf) {
        std::fs::remove_dir_all(path).expect("temporary files removed");
    }

    fn last_valid_report() -> MatchReport {
        MatchReport {
            match_id: "match-1".to_string(),
            map_name: None,
            mode: None,
            game_version: None,
            season: None,
            data_source: "test".to_string(),
            current_round_id: "round-1".to_string(),
            local_player_id: None,
            local_player: None,
            team_names: None,
            player_round_metadata: Vec::new(),
            teams: Vec::new(),
            round_teams: Vec::new(),
            rounds: vec![crate::models::RoundReport {
                id: "round-1".to_string(),
                number: Some(1),
                mode: None,
                preparation_phase_duration: None,
                action_phase_duration: None,
                end_phase_duration: None,
                plant_timestamp: None,
                plant_clock: None,
                health_records: Vec::new(),
                replay_events: Vec::new(),
                kills: Vec::new(),
                actions: Vec::new(),
                blasts: Vec::new(),
                fights: Vec::new(),
                timeline: Vec::new(),
                gadgets: Vec::new(),
            }],
        }
    }

    #[derive(Default)]
    struct RecordingProcessor {
        files: Mutex<Vec<PathBuf>>,
        active: AtomicUsize,
        maximum_active: AtomicUsize,
        delay: Duration,
    }

    impl ReplayProcessor for RecordingProcessor {
        fn process(
            &self,
            path: &Path,
            _config: &RuntimeConfig,
            _cancelled: &AtomicBool,
            _force_reprocess: bool,
        ) -> Result<Option<ProcessedReport>, String> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.maximum_active.fetch_max(active, Ordering::SeqCst);
            std::thread::sleep(self.delay);
            self.files
                .lock()
                .map_err(|error| error.to_string())?
                .push(path.to_path_buf());
            self.active.fetch_sub(1, Ordering::SeqCst);
            Ok(None)
        }
    }

    struct CancellationProcessor;

    impl ReplayProcessor for CancellationProcessor {
        fn process(
            &self,
            _path: &Path,
            _config: &RuntimeConfig,
            cancelled: &AtomicBool,
            _force_reprocess: bool,
        ) -> Result<Option<ProcessedReport>, String> {
            while !cancelled.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err("cancelled".to_string())
        }
    }

    #[derive(Default)]
    struct RetryProcessor {
        calls: AtomicUsize,
    }

    impl ReplayProcessor for RetryProcessor {
        fn process(
            &self,
            _path: &Path,
            _config: &RuntimeConfig,
            _cancelled: &AtomicBool,
            _force_reprocess: bool,
        ) -> Result<Option<ProcessedReport>, String> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Err("fixture processing failure".to_string())
            } else {
                Ok(None)
            }
        }
    }

    struct FixtureProcessor {
        fixture_path: PathBuf,
    }

    impl ReplayProcessor for FixtureProcessor {
        fn process(
            &self,
            path: &Path,
            _config: &RuntimeConfig,
            _cancelled: &AtomicBool,
            _force_reprocess: bool,
        ) -> Result<Option<ProcessedReport>, String> {
            let discovered = r6_processor::discovery::discover_export_files(&self.fixture_path);
            let analysis =
                r6_processor::analysis::analyze_export(&discovered, Vec::new(), Vec::new());
            let round_id = analysis
                .rounds
                .iter()
                .max_by_key(|round| (round.round_number.unwrap_or_default(), &round.round_id))
                .map(|round| round.round_id.as_str())
                .ok_or_else(|| "fixture contains no rounds".to_string())?;
            let report = adapt_match_analysis(&analysis, round_id)?;
            Ok(Some(ProcessedReport {
                report,
                order_ms: match_order_ms(&analysis, path),
            }))
        }
    }
}
