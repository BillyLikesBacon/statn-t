use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct DiscoveredFiles {
    pub root: PathBuf,
    pub csv_files: Vec<PathBuf>,
    pub json_files: Vec<PathBuf>,
    pub xlsx_files: Vec<PathBuf>,
    pub other_files: Vec<PathBuf>,
    pub rounds: Vec<String>,
}

pub fn discover_export_files(root: &Path) -> DiscoveredFiles {
    let mut csv_files = Vec::new();
    let mut json_files = Vec::new();
    let mut xlsx_files = Vec::new();
    let mut other_files = Vec::new();
    let mut rounds_set = BTreeSet::new();

    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        if let Some(round_id) = extract_round_id(root, &path) {
            rounds_set.insert(round_id);
        }

        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref()
        {
            Some("csv") => csv_files.push(path),
            Some("json") => json_files.push(path),
            Some("xlsx") => xlsx_files.push(path),
            _ => other_files.push(path),
        }
    }

    csv_files.sort();
    json_files.sort();
    xlsx_files.sort();
    other_files.sort();

    DiscoveredFiles {
        root: root.to_path_buf(),
        csv_files,
        json_files,
        xlsx_files,
        other_files,
        rounds: rounds_set.into_iter().collect(),
    }
}

pub fn extract_round_id(root: &Path, file_path: &Path) -> Option<String> {
    let rel = file_path.strip_prefix(root).ok()?;
    for component in rel.components() {
        let s = component.as_os_str().to_string_lossy();
        if s.starts_with("round-") {
            return Some(s.to_string());
        }
    }
    None
}
