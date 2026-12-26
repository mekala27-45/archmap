use crate::model::{Language, Refusal, ScanConfig, SourceFile};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct ScanResult {
    pub files: Vec<SourceFile>,
    pub go_module: Option<String>,
    pub skipped_dirs: usize,
}

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "vendor",
    "dist",
    "build",
    "out",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    "coverage",
    ".next",
    ".nuxt",
    "Pods",
    ".idea",
    ".vscode",
];

fn ignored(path: &str, config: &ScanConfig) -> bool {
    config
        .ignore
        .iter()
        .any(|pattern| path.contains(pattern.as_str()))
}

/// Validate an in-memory file list. Used by the demo, the evaluation
/// gates, and tests so they exercise the same refusal rules as a
/// directory scan.
pub fn from_files(
    inputs: Vec<(String, String)>,
    go_module: Option<String>,
    config: &ScanConfig,
) -> Result<ScanResult, Refusal> {
    config.validate()?;
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for (path, text) in inputs {
        let normalized = path.replace('\\', "/");
        if normalized.starts_with('/') || normalized.split('/').any(|part| part == "..") {
            problems.push(format!("path escapes the scan root: {path}"));
            continue;
        }
        if !seen.insert(normalized.clone()) {
            problems.push(format!("duplicate file path: {normalized}"));
            continue;
        }
        if ignored(&normalized, config) {
            continue;
        }
        if Language::from_path(&normalized).is_none() {
            continue;
        }
        if text.len() > config.max_file_bytes {
            problems.push(format!(
                "file exceeds {} bytes: {normalized}",
                config.max_file_bytes
            ));
            continue;
        }
        if text.contains('\0') {
            problems.push(format!("binary content in source file: {normalized}"));
            continue;
        }
        if let Some(file) = SourceFile::new(&normalized, &text) {
            files.push(file);
        }
    }
    if files.len() > config.max_files {
        problems.push(format!(
            "scan found {} source files, over the limit of {}",
            files.len(),
            config.max_files
        ));
    }
    if files.is_empty() && problems.is_empty() {
        problems.push(
            "no Rust, Go, Python, or TypeScript source files found".to_string(),
        );
    }
    if !problems.is_empty() {
        return Err(Refusal { problems });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ScanResult {
        files,
        go_module,
        skipped_dirs: 0,
    })
}

/// Walk a directory tree in sorted order. Symlinked directories are
/// not followed, so a link cycle cannot loop the scan. Unreadable,
/// oversized, binary, or non UTF-8 source files refuse the whole
/// scan with every problem listed, because a partial graph would
/// report coupling numbers that look exact and are not.
pub fn scan_dir(root: &Path, config: &ScanConfig) -> Result<ScanResult, Refusal> {
    config.validate()?;
    let mut problems = Vec::new();
    if !root.exists() {
        return Err(Refusal {
            problems: vec![format!("scan root does not exist: {}", root.display())],
        });
    }
    if !root.is_dir() {
        return Err(Refusal {
            problems: vec![format!("scan root is not a directory: {}", root.display())],
        });
    }

    let mut collected: Vec<PathBuf> = Vec::new();
    let mut skipped_dirs = 0usize;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    let mut go_module: Option<String> = None;

    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                problems.push(format!("cannot read directory {}: {err}", dir.display()));
                continue;
            }
        };
        let mut paths: Vec<PathBuf> = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(err) => problems.push(format!("cannot read entry in {}: {err}", dir.display())),
            }
        }
        paths.sort();
        for path in paths {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(err) => {
                    problems.push(format!("cannot stat {relative}: {err}"));
                    continue;
                }
            };
            if metadata.file_type().is_symlink() {
                if metadata.is_dir() {
                    skipped_dirs += 1;
                }
                continue;
            }
            if metadata.is_dir() {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if SKIP_DIRS.contains(&name.as_str()) || ignored(&relative, config) {
                    skipped_dirs += 1;
                    continue;
                }
                stack.push(path);
                continue;
            }
            if relative == "go.mod" {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    for line in text.lines() {
                        let trimmed = line.trim();
                        if let Some(rest) = trimmed.strip_prefix("module ") {
                            go_module = Some(rest.trim().trim_matches('"').to_string());
                        }
                    }
                }
                continue;
            }
            if Language::from_path(&relative).is_some() && !ignored(&relative, config) {
                collected.push(path);
            }
        }
    }

    collected.sort();
    if collected.len() > config.max_files {
        problems.push(format!(
            "scan found {} source files, over the limit of {}",
            collected.len(),
            config.max_files
        ));
    }

    let mut inputs: Vec<(String, String)> = Vec::new();
    for path in &collected {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        match std::fs::metadata(path) {
            Ok(metadata) if metadata.len() as usize > config.max_file_bytes => {
                problems.push(format!(
                    "file exceeds {} bytes: {relative}",
                    config.max_file_bytes
                ));
                continue;
            }
            Ok(_) => {}
            Err(err) => {
                problems.push(format!("cannot stat {relative}: {err}"));
                continue;
            }
        }
        match std::fs::read(path) {
            Ok(bytes) => {
                if bytes.contains(&0) {
                    problems.push(format!("binary content in source file: {relative}"));
                    continue;
                }
                match String::from_utf8(bytes) {
                    Ok(text) => inputs.push((relative, text)),
                    Err(_) => {
                        problems.push(format!("source file is not valid UTF-8: {relative}"));
                    }
                }
            }
            Err(err) => problems.push(format!("cannot read {relative}: {err}")),
        }
    }

    if !problems.is_empty() {
        return Err(Refusal { problems });
    }
    let mut result = from_files(inputs, go_module, config)?;
    result.skipped_dirs = skipped_dirs;
    Ok(result)
}
