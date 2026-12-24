use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "r6-processor",
    version = "1.0.0",
    about = "Rainbow Six Siege replay data processor built around recexport.exe"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,

    #[arg(long, global = true, help = "Enable verbose logging")]
    pub verbose: bool,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Process a replay file/directory or an existing recexport output directory
    Process {
        /// Path to .rec replay file, replay directory, or existing recexport output directory
        replay_path: PathBuf,

        /// Output directory for processed datasets
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Path to recexport.exe
        #[arg(long)]
        exporter: Option<PathBuf>,

        /// Force re-running recexport.exe even if raw export already exists
        #[arg(long)]
        force: bool,

        /// Skip PNG body-map generation
        #[arg(long)]
        no_images: bool,

        /// Skip SQLite database caching
        #[arg(long)]
        no_database: bool,
    },

    /// Validate an already-processed match output directory
    Validate {
        /// Path to processed match directory
        match_dir: PathBuf,
    },

    /// Inspect summary information of a processed match output directory
    Inspect {
        /// Path to processed match directory
        match_dir: PathBuf,
    },

    /// Watch a MatchReplay directory and automatically process completed .rec files
    Watch {
        /// Path to Rainbow Six Siege MatchReplay directory
        #[arg(long)]
        replay_dir: PathBuf,

        /// Path to recexport.exe
        #[arg(long)]
        exporter: Option<PathBuf>,

        /// Output directory for processed datasets
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}
