use clap::Parser;
use r6_processor::analysis::analyze_export;
use r6_processor::cli::{Cli, Commands};
use r6_processor::config::AppConfig;
use r6_processor::database::save_to_sqlite;
use r6_processor::discovery::discover_export_files;
use r6_processor::export::export_match;
use r6_processor::exporter::run_recexport;
use r6_processor::logging::init_logging;
use r6_processor::watcher::{compute_file_hash, create_replay_export_dir, run_watcher};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_logging(cli.verbose);
    let cfg = AppConfig::load_or_default(None);

    match cli.command {
        Commands::Process {
            replay_path,
            output,
            exporter,
            force,
            no_images,
            no_database,
        } => {
            let output_root = output.unwrap_or(cfg.default_output_dir.clone());
            let exporter_exe = exporter.unwrap_or(cfg.exporter_path.clone());
            let generate_images = cfg.generate_images && !no_images;
            let use_database = cfg.use_database && !no_database;

            println!("[1/7] Locating replay...");
            if !replay_path.exists() {
                anyhow::bail!("Replay path does not exist: {}", replay_path.display());
            }

            let is_existing_export = replay_path.is_dir()
                && (replay_path.join("all-rounds.xlsx").exists()
                    || replay_path.join("damage.csv").exists()
                    || replay_path.join("kills.csv").exists());

            let (raw_export_dir, exporter_warnings, season_warnings) = if is_existing_export
                && !force
            {
                println!("[2/7] Using existing recexport output directory...");
                (replay_path.clone(), Vec::new(), Vec::new())
            } else {
                println!("[2/7] Running recexport...");
                let replay_hash = if replay_path.is_file() {
                    compute_file_hash(&replay_path)?
                } else {
                    String::new()
                };
                let raw_dir = create_replay_export_dir(&output_root, &replay_path, &replay_hash)?;
                let res = run_recexport(&exporter_exe, &replay_path, &raw_dir)?;
                (res.output_dir, res.warnings, res.season_warnings)
            };

            println!("[3/7] Discovering exported files...");
            let discovered = discover_export_files(&raw_export_dir);

            println!("[4/7] Parsing player and round data...");
            println!("[5/7] Reconstructing combat events...");
            let analysis = analyze_export(&discovered, exporter_warnings, season_warnings);

            println!("[6/7] Generating player CSV files...");
            println!("[7/7] Generating body maps and validation report...");
            let match_dir = export_match(
                &analysis,
                &output_root,
                &replay_path.display().to_string(),
                &exporter_exe.display().to_string(),
                generate_images,
            )?;

            if use_database {
                let db_path = output_root.join("r6_replays.db");
                if let Err(e) = save_to_sqlite(&db_path, &analysis) {
                    log::warn!("SQLite cache write failed: {}", e);
                }
            }

            println!();
            println!("Processing complete.");
            println!("Players: {}", analysis.players.len());
            println!("Rounds: {}", analysis.rounds.len());
            println!("Damage events: {}", analysis.damage_events.len());
            println!("Warnings: {}", analysis.validation.exporter_warnings.len());
            println!("Output: {}", match_dir.display());
        }
        Commands::Validate { match_dir } => {
            let val_path = match_dir.join("validation-report.json");
            if !val_path.exists() {
                anyhow::bail!(
                    "validation-report.json not found in {}",
                    match_dir.display()
                );
            }
            let content = std::fs::read_to_string(&val_path)?;
            println!("{}", content);
        }
        Commands::Inspect { match_dir } => {
            let manifest_path: PathBuf = match_dir.join("export-manifest.json");
            if !manifest_path.exists() {
                anyhow::bail!("export-manifest.json not found in {}", match_dir.display());
            }
            let content = std::fs::read_to_string(&manifest_path)?;
            println!("{}", content);
        }
        Commands::Watch {
            replay_dir,
            exporter,
            output,
        } => {
            let output_root = output.unwrap_or(cfg.default_output_dir.clone());
            let exporter_exe = exporter.unwrap_or(cfg.exporter_path.clone());
            run_watcher(&replay_dir, &exporter_exe, &output_root)?;
        }
    }

    Ok(())
}
