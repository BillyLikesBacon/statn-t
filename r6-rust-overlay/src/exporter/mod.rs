use crate::errors::ProcessorError;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static NEXT_CAPTURE_DIRECTORY: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct ExporterResult {
    pub command_args: Vec<String>,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub warnings: Vec<String>,
    pub season_warnings: Vec<String>,
    pub output_dir: PathBuf,
}

pub fn run_recexport(
    executable: &Path,
    replay_path: &Path,
    output_dir: &Path,
) -> Result<ExporterResult, ProcessorError> {
    if !executable.exists() {
        return Err(ProcessorError::ExporterNotFound(
            executable.display().to_string(),
        ));
    }
    if !replay_path.exists() {
        return Err(ProcessorError::InvalidReplayPath(
            replay_path.display().to_string(),
        ));
    }

    ensure_empty_output_dir(output_dir)?;

    let args = vec![
        "-with-identity".to_string(),
        "-o".to_string(),
        output_dir.display().to_string(),
        replay_path.display().to_string(),
    ];

    let mut command = Command::new(executable);
    command
        .arg("-with-identity")
        .arg("-o")
        .arg(output_dir)
        .arg(replay_path);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let output = command.output()?;

    build_result(
        executable,
        output_dir,
        args,
        output.status.success(),
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

pub fn run_recexport_with_cancel(
    executable: &Path,
    replay_path: &Path,
    output_dir: &Path,
    cancelled: &AtomicBool,
) -> Result<ExporterResult, ProcessorError> {
    run_recexport_with_cancel_using(
        executable,
        replay_path,
        output_dir,
        cancelled,
        |executable, replay_path, output_dir, stdout, stderr| {
            let mut command = Command::new(executable);
            command
                .arg("-with-identity")
                .arg("-o")
                .arg(output_dir)
                .arg(replay_path)
                .stdin(Stdio::null())
                .stdout(stdout)
                .stderr(stderr);
            #[cfg(windows)]
            command.creation_flags(CREATE_NO_WINDOW);
            command.spawn()
        },
    )
}

fn run_recexport_with_cancel_using(
    executable: &Path,
    replay_path: &Path,
    output_dir: &Path,
    cancelled: &AtomicBool,
    spawn: impl FnOnce(&Path, &Path, &Path, Stdio, Stdio) -> std::io::Result<std::process::Child>,
) -> Result<ExporterResult, ProcessorError> {
    if !executable.exists() {
        return Err(ProcessorError::ExporterNotFound(
            executable.display().to_string(),
        ));
    }
    if !replay_path.exists() {
        return Err(ProcessorError::InvalidReplayPath(
            replay_path.display().to_string(),
        ));
    }

    ensure_empty_output_dir(output_dir)?;
    let args = vec![
        "-with-identity".to_string(),
        "-o".to_string(),
        output_dir.display().to_string(),
        replay_path.display().to_string(),
    ];
    let capture_files = CaptureFiles::new()?;
    let stdout_file = std::fs::File::create(&capture_files.stdout_path)?;
    let stderr_file = std::fs::File::create(&capture_files.stderr_path)?;
    let mut child = spawn(
        executable,
        replay_path,
        output_dir,
        Stdio::from(stdout_file),
        Stdio::from(stderr_file),
    )?;

    let started = Instant::now();
    let timeout = Duration::from_secs(15 * 60);
    let mut termination_reason = None;
    let status = loop {
        if cancelled.load(Ordering::SeqCst) {
            termination_reason = Some("Exporter cancelled during application shutdown.");
            let _ = child.kill();
            break child.wait()?;
        }
        if started.elapsed() >= timeout {
            termination_reason = Some("Exporter exceeded the 15 minute time limit.");
            let _ = child.kill();
            break child.wait()?;
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(100));
    };

    let stdout = String::from_utf8_lossy(&std::fs::read(&capture_files.stdout_path)?).to_string();
    let stderr = String::from_utf8_lossy(&std::fs::read(&capture_files.stderr_path)?).to_string();
    let result = build_result(
        executable,
        output_dir,
        args,
        status.success(),
        status.code(),
        stdout,
        stderr,
    );

    if let Some(reason) = termination_reason {
        return Err(ProcessorError::ExporterFailed {
            code: status.code(),
            stderr: format!(
                "{reason}\n{}",
                result
                    .err()
                    .map(|error| error.to_string())
                    .unwrap_or_default()
            ),
        });
    }
    result
}

struct CaptureFiles {
    directory: PathBuf,
    stdout_path: PathBuf,
    stderr_path: PathBuf,
}

impl CaptureFiles {
    fn new() -> std::io::Result<Self> {
        let temp_dir = std::env::temp_dir();
        let sequence = NEXT_CAPTURE_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let mut attempt = 0u64;
        loop {
            let directory = temp_dir.join(format!(
                "r6-recexport-capture-{}-{sequence}-{attempt}",
                std::process::id()
            ));
            match std::fs::create_dir(&directory) {
                Ok(()) => {
                    return Ok(Self {
                        stdout_path: directory.join("exporter.stdout.tmp"),
                        stderr_path: directory.join("exporter.stderr.tmp"),
                        directory,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    attempt = attempt.checked_add(1).ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            "Could not allocate a unique exporter capture directory.",
                        )
                    })?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for CaptureFiles {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.directory) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "Could not remove exporter capture directory {}: {error}",
                    self.directory.display()
                );
            }
        }
    }
}

fn build_result(
    executable: &Path,
    output_dir: &Path,
    args: Vec<String>,
    success: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
) -> Result<ExporterResult, ProcessorError> {
    let log_content = format!(
        "Command: {} {}\nExit code: {:?}\n\n--- STDOUT ---\n{}\n\n--- STDERR ---\n{}\n",
        executable.display(),
        args.join(" "),
        exit_code,
        stdout,
        stderr
    );
    let _ = std::fs::write(output_dir.join("exporter.log"), log_content);

    if !success {
        return Err(ProcessorError::ExporterFailed {
            code: exit_code,
            stderr: if stderr.is_empty() { stdout } else { stderr },
        });
    }

    let has_any_export = std::fs::read_dir(output_dir)?
        .filter_map(|entry| entry.ok())
        .any(|entry| entry.file_name().to_string_lossy() != "exporter.log");
    if !has_any_export {
        return Err(ProcessorError::MissingExporterOutput(
            output_dir.display().to_string(),
        ));
    }

    let mut warnings = Vec::new();
    let mut season_warnings = Vec::new();
    for line in stdout.lines().chain(stderr.lines()) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if lower.contains("not the measured season")
            || lower.contains("season") && lower.contains("probable")
        {
            season_warnings.push(trimmed.to_string());
            warnings.push(trimmed.to_string());
        } else if lower.contains("warn") {
            warnings.push(trimmed.to_string());
        }
    }

    Ok(ExporterResult {
        command_args: args,
        exit_code,
        stdout,
        stderr,
        warnings,
        season_warnings,
        output_dir: output_dir.to_path_buf(),
    })
}

fn ensure_empty_output_dir(output_dir: &Path) -> Result<(), ProcessorError> {
    std::fs::create_dir_all(output_dir)?;
    let mut entries = std::fs::read_dir(output_dir)?;
    if let Some(entry) = entries.next() {
        entry?;
        return Err(ProcessorError::OutputDirectoryNotEmpty(
            output_dir.display().to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn refuses_to_run_exporter_into_a_nonempty_directory() {
        let output_dir = std::env::temp_dir().join(format!(
            "r6-exporter-output-test-{}-{}",
            std::process::id(),
            NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&output_dir).expect("output directory");
        std::fs::write(output_dir.join("previous.csv"), b"prior export").expect("prior export");

        assert!(matches!(
            ensure_empty_output_dir(&output_dir),
            Err(ProcessorError::OutputDirectoryNotEmpty(_))
        ));
        std::fs::remove_dir_all(output_dir).expect("temporary output removed");
    }

    #[cfg(windows)]
    #[test]
    fn cancellable_exporter_starts_with_an_empty_output_directory() {
        let root = std::env::temp_dir().join(format!(
            "r6-exporter-empty-at-spawn-test-{}-{}",
            std::process::id(),
            NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("test directory");
        let replay_path = root.join("replay.rec");
        let output_dir = root.join("export");
        std::fs::write(&replay_path, b"fixture replay").expect("replay fixture");
        let executable = PathBuf::from(
            std::env::var_os("WINDIR").expect("Windows directory should be available"),
        )
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let cancellation = AtomicBool::new(false);

        let result = run_recexport_with_cancel_using(
            &executable,
            &replay_path,
            &output_dir,
            &cancellation,
            |executable, _replay_path, output_dir, stdout, stderr| {
                assert!(
                    std::fs::read_dir(output_dir)
                        .expect("export directory at spawn")
                        .next()
                        .is_none(),
                    "exporter output directory must be empty when the child is spawned"
                );
                let exported_file = output_dir.join("fixture.csv");
                let literal_path = exported_file.to_string_lossy().replace('\'', "''");
                let command =
                    format!("[System.IO.File]::WriteAllText('{literal_path}', 'fixture')");
                Command::new(executable)
                    .arg("-NoProfile")
                    .arg("-NonInteractive")
                    .arg("-Command")
                    .arg(command)
                    .stdin(Stdio::null())
                    .stdout(stdout)
                    .stderr(stderr)
                    .spawn()
            },
        )
        .expect("fake exporter succeeds");

        assert_eq!(result.exit_code, Some(0));
        assert!(output_dir.join("fixture.csv").exists());
        std::fs::remove_dir_all(root).expect("test files removed");
    }
}
