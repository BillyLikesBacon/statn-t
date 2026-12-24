use crate::analysis::{analyze_export, MatchAnalysis};
use crate::database::{is_replay_processed, record_replay_status, save_to_sqlite};
use crate::discovery::discover_export_files;
use crate::export::export_match;
use crate::exporter::{run_recexport, run_recexport_with_cancel};
use chrono::Local;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

fn ts() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

pub fn is_rec_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("rec"))
        .unwrap_or(false)
}

pub fn compute_file_hash(path: &Path) -> std::io::Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn file_signature(path: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    std::fs::metadata(path)
        .ok()
        .map(|meta| (meta.len(), meta.modified().ok()))
}

pub fn wait_for_file_ready(path: &Path) -> anyhow::Result<(u64, String)> {
    let never_cancelled = AtomicBool::new(false);
    wait_for_file_ready_with_cancel(path, &never_cancelled)
}

pub fn wait_for_file_ready_with_cancel(
    path: &Path,
    cancelled: &AtomicBool,
) -> anyhow::Result<(u64, String)> {
    // The game writes a fresh .rec file when a round ends. Processing must
    // wait until the file stops growing, otherwise larger rounds (round two
    // and later) can be exported half-written.
    let deadline = Instant::now() + Duration::from_secs(90);
    let stable_window = Duration::from_millis(1500);
    let mut last_signature = None;
    let mut stable_since: Option<Instant> = None;

    loop {
        if cancelled.load(Ordering::SeqCst) {
            anyhow::bail!("Replay processing cancelled while waiting for the replay file.");
        }
        match file_signature(path) {
            Some(signature) if signature.0 > 0 => {
                if last_signature == Some(signature) {
                    let stable = *stable_since.get_or_insert_with(Instant::now);
                    if stable.elapsed() >= stable_window && File::open(path).is_ok() {
                        let hash = compute_file_hash(path)?;
                        if file_signature(path) == Some(signature) {
                            return Ok((signature.0, hash));
                        }
                        last_signature = file_signature(path);
                        stable_since = None;
                    }
                } else {
                    last_signature = Some(signature);
                    stable_since = None;
                }
            }
            _ => {
                last_signature = None;
                stable_since = None;
            }
        }

        if Instant::now() >= deadline {
            anyhow::bail!("File did not stabilize in time: {}", path.display());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn process_single_replay(
    rec_path: &Path,
    exporter_exe: &Path,
    output_root: &Path,
    db_path: &Path,
) -> anyhow::Result<()> {
    let canon = std::fs::canonicalize(rec_path)
        .unwrap_or_else(|_| rec_path.to_path_buf())
        .display()
        .to_string();

    let (file_size, file_hash) = wait_for_file_ready(rec_path)?;

    if is_replay_processed(db_path, &canon, file_size, &file_hash).unwrap_or(false) {
        return Ok(());
    }

    let fname = rec_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("replay.rec");
    println!("[{}] PROCESSING {}", ts(), fname);

    let raw_dir = create_replay_export_dir(output_root, rec_path, &file_hash)?;

    match run_recexport(exporter_exe, rec_path, &raw_dir) {
        Ok(res) => {
            let discovered = discover_export_files(&res.output_dir);
            let analysis = analyze_export(&discovered, res.warnings, res.season_warnings);
            let match_dir = export_match(
                &analysis,
                output_root,
                &canon,
                &exporter_exe.display().to_string(),
                true,
            )?;
            let _ = save_to_sqlite(db_path, &analysis);
            let _ = record_replay_status(db_path, &canon, file_size, &file_hash, "success", None);

            // Notify overlay of latest processed match & round
            let latest_round = analysis
                .rounds
                .last()
                .map(|r| r.round_id.as_str())
                .unwrap_or("round-01");
            let latest_json = serde_json::json!({
                "match_id": analysis.match_id,
                "match_dir": match_dir.display().to_string(),
                "round_id": latest_round,
                "updated_at": chrono::Utc::now().to_rfc3339(),
            });
            let _ = std::fs::write(
                output_root.join("latest_processed.json"),
                serde_json::to_string_pretty(&latest_json).unwrap_or_default(),
            );

            println!("[{}] SUCCESS {}", ts(), fname);
            Ok(())
        }
        Err(e) => {
            let msg = e.to_string();
            let _ =
                record_replay_status(db_path, &canon, file_size, &file_hash, "failed", Some(&msg));
            println!("[{}] FAILED {} ({})", ts(), fname, msg);
            Err(e.into())
        }
    }
}

pub struct ProcessedReplay {
    pub analysis: MatchAnalysis,
    pub canonical_path: String,
    pub file_size: u64,
    pub file_hash: String,
    pub match_dir: PathBuf,
}

pub fn process_single_replay_with_cancel(
    rec_path: &Path,
    exporter_exe: &Path,
    output_root: &Path,
    db_path: &Path,
    cancelled: &AtomicBool,
) -> anyhow::Result<Option<ProcessedReplay>> {
    process_single_replay_with_options(
        rec_path,
        exporter_exe,
        output_root,
        db_path,
        cancelled,
        false,
    )
}

pub fn process_single_replay_with_options(
    rec_path: &Path,
    exporter_exe: &Path,
    output_root: &Path,
    db_path: &Path,
    cancelled: &AtomicBool,
    force_reprocess: bool,
) -> anyhow::Result<Option<ProcessedReplay>> {
    let canonical_path = std::fs::canonicalize(rec_path)
        .unwrap_or_else(|_| rec_path.to_path_buf())
        .display()
        .to_string();
    let (file_size, file_hash) = wait_for_file_ready_with_cancel(rec_path, cancelled)?;

    if cancelled.load(Ordering::SeqCst) {
        anyhow::bail!("Replay processing cancelled during application shutdown.");
    }
    if !force_reprocess && is_replay_processed(db_path, &canonical_path, file_size, &file_hash)? {
        return Ok(None);
    }

    let file_name = rec_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("replay.rec");
    println!("[{}] PROCESSING {}", ts(), file_name);

    let raw_dir = create_replay_export_dir(output_root, rec_path, &file_hash)?;

    let processing_result = (|| {
        let export = run_recexport_with_cancel(exporter_exe, rec_path, &raw_dir, cancelled)?;
        let discovered = discover_export_files(&export.output_dir);
        let analysis = analyze_export(&discovered, export.warnings, export.season_warnings);
        let match_dir = export_match(
            &analysis,
            output_root,
            &canonical_path,
            &exporter_exe.display().to_string(),
            true,
        )?;
        save_to_sqlite(db_path, &analysis)?;
        Ok::<_, anyhow::Error>((analysis, match_dir))
    })();

    let (analysis, match_dir) = match processing_result {
        Ok(result) => result,
        Err(error) => {
            if !cancelled.load(Ordering::SeqCst) {
                record_replay_status(
                    db_path,
                    &canonical_path,
                    file_size,
                    &file_hash,
                    "failed",
                    Some(&error.to_string()),
                )?;
                eprintln!("[{}] FAILED {} ({})", ts(), file_name, error);
            }
            return Err(error);
        }
    };

    record_replay_status(
        db_path,
        &canonical_path,
        file_size,
        &file_hash,
        "success",
        None,
    )?;

    let latest_round = analysis
        .rounds
        .iter()
        .max_by_key(|round| (round.round_number.unwrap_or_default(), &round.round_id))
        .map(|round| round.round_id.as_str())
        .unwrap_or("round-01");
    let latest_json = serde_json::json!({
        "match_id": analysis.match_id,
        "match_dir": match_dir.display().to_string(),
        "round_id": latest_round,
        "updated_at": chrono::Utc::now().to_rfc3339(),
    });
    if let Err(error) = std::fs::write(
        output_root.join("latest_processed.json"),
        serde_json::to_string_pretty(&latest_json)?,
    ) {
        eprintln!(
            "[{}] WARNING Could not update latest_processed.json: {}",
            ts(),
            error
        );
    }

    println!("[{}] SUCCESS {}", ts(), file_name);
    Ok(Some(ProcessedReplay {
        analysis,
        canonical_path,
        file_size,
        file_hash,
        match_dir,
    }))
}

pub fn create_replay_export_dir(
    output_root: &Path,
    replay_path: &Path,
    file_hash: &str,
) -> anyhow::Result<PathBuf> {
    let raw_root = output_root.join("_raw_export");
    std::fs::create_dir_all(&raw_root)?;

    let canonical_path = std::fs::canonicalize(replay_path)
        .unwrap_or_else(|_| replay_path.to_path_buf())
        .to_string_lossy()
        .to_lowercase();
    let path_hash = format!("{:x}", Sha256::digest(canonical_path.as_bytes()));
    let file_stem = replay_path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("replay");
    let stem: String = file_stem
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    let stem = stem.trim_matches('-');
    let stem = if stem.is_empty() { "replay" } else { stem };
    let file_hash = file_hash
        .get(..12)
        .filter(|hash| !hash.is_empty())
        .unwrap_or("unknown");
    let base_name = format!("{stem}-{}-{file_hash}", &path_hash[..12]);

    let mut attempt = 0u64;
    loop {
        let directory_name = if attempt == 0 {
            base_name.clone()
        } else {
            format!("{base_name}-{attempt}")
        };
        let export_dir = raw_root.join(directory_name);
        match std::fs::create_dir(&export_dir) {
            Ok(()) => return Ok(export_dir),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt = attempt.checked_add(1).ok_or_else(|| {
                    anyhow::anyhow!("Could not find an unused replay export directory.")
                })?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub fn run_watcher(
    replay_dir: &Path,
    exporter_exe: &Path,
    output_root: &Path,
) -> anyhow::Result<()> {
    if !replay_dir.is_dir() {
        anyhow::bail!("Replay directory does not exist: {}", replay_dir.display());
    }
    if !exporter_exe.exists() {
        anyhow::bail!("Exporter executable not found: {}", exporter_exe.display());
    }
    std::fs::create_dir_all(output_root)?;
    let db_path = output_root.join("r6_replays.db");

    let running = Arc::new(AtomicBool::new(true));
    let r_ctrlc = running.clone();
    ctrlc::set_handler(move || {
        r_ctrlc.store(false, Ordering::SeqCst);
    })?;

    println!(
        "[{}] WATCHER Started monitoring {}. Waiting for new replays...",
        ts(),
        replay_dir.display()
    );

    let (tx, rx) = mpsc::channel::<PathBuf>();
    let in_flight: Arc<Mutex<HashSet<PathBuf>>> = Arc::new(Mutex::new(HashSet::new()));

    // 1. Single sequential worker thread
    let exporter_clone = exporter_exe.to_path_buf();
    let output_clone = output_root.to_path_buf();
    let db_clone = db_path.clone();
    let in_flight_worker = in_flight.clone();
    let running_worker = running.clone();

    let worker = std::thread::spawn(move || {
        while running_worker.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(path) => {
                    let _ = process_single_replay(&path, &exporter_clone, &output_clone, &db_clone);
                    in_flight_worker.lock().unwrap().remove(&path);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    // 3. Filesystem watcher
    let tx_fs = tx.clone();
    let in_flight_fs = in_flight.clone();
    let mut watcher: RecommendedWatcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                let is_relevant = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(notify::event::ModifyKind::Name(_))
                );
                if !is_relevant {
                    return;
                }
                for p in event.paths {
                    if p.is_file() && is_rec_file(&p) {
                        if in_flight_fs.lock().unwrap().insert(p.clone()) {
                            let fname = p
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("replay.rec");
                            println!("[{}] DETECTED {}", ts(), fname);
                            let _ = tx_fs.send(p);
                        }
                    }
                }
            }
        })?;

    watcher.watch(replay_dir, RecursiveMode::Recursive)?;

    // Run the overlay window on the main thread; shuts down when closed or Ctrl+C is pressed.
    let overlay_res = crate::overlay::ui::run_overlay_window(output_root, running.clone());
    running.store(false, Ordering::SeqCst);

    println!("[{}] WATCHER Shutting down cleanly...", ts());
    drop(watcher);
    drop(tx);
    let _ = worker.join();

    if let Err(e) = overlay_res {
        eprintln!("[{}] ERROR Failed to launch overlay window: {}", ts(), e);
        anyhow::bail!("Overlay window error: {}", e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn separate_replays_get_distinct_empty_export_directories() {
        let root = std::env::temp_dir().join(format!(
            "r6-watcher-export-dir-test-{}-{}",
            std::process::id(),
            NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let first_replay = root.join("first").join("match.rec");
        let second_replay = root.join("second").join("match.rec");
        std::fs::create_dir_all(first_replay.parent().unwrap()).expect("first replay folder");
        std::fs::create_dir_all(second_replay.parent().unwrap()).expect("second replay folder");
        std::fs::write(&first_replay, b"same replay bytes").expect("first replay");
        std::fs::write(&second_replay, b"same replay bytes").expect("second replay");

        let first_hash = compute_file_hash(&first_replay).expect("first replay hash");
        let second_hash = compute_file_hash(&second_replay).expect("second replay hash");
        let output_root = root.join("output");
        let first_export = create_replay_export_dir(&output_root, &first_replay, &first_hash)
            .expect("first export directory");
        let second_export = create_replay_export_dir(&output_root, &second_replay, &second_hash)
            .expect("second export directory");

        assert_ne!(first_export, second_export);
        assert!(std::fs::read_dir(&first_export)
            .expect("first export folder")
            .next()
            .is_none());
        assert!(std::fs::read_dir(&second_export)
            .expect("second export folder")
            .next()
            .is_none());

        let retained_export = first_export.join("damage.csv");
        std::fs::write(&retained_export, b"failed export retained").expect("retained export");
        let retry_export = create_replay_export_dir(&output_root, &first_replay, &first_hash)
            .expect("retry gets a new export directory");

        assert_ne!(first_export, retry_export);
        assert!(retained_export.exists());
        assert!(std::fs::read_dir(&retry_export)
            .expect("retry export folder")
            .next()
            .is_none());
        std::fs::remove_dir_all(root).expect("temporary replay exports removed");
    }
}
