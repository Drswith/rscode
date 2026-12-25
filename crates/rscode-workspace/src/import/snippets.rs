//! Incremental read-only import of user snippet files (`snippets/*.json`, `*.code-snippets`).
//!
//! Never overwrites existing locally modified snippet files and rejects symlinks/traversal.

use std::fs;
use std::io;
use std::path::Path;

use crate::import::AssetReport;

/// Incrementally copies user snippet files from `source_dir` into `target_dir`.
///
/// Existing files inside `target_dir` are preserved verbatim and counted as `skipped`.
pub fn import_user_snippets(source_dir: &Path, target_dir: &Path) -> io::Result<AssetReport> {
    let mut report = AssetReport::default();
    if !source_dir.is_dir() {
        return Ok(report);
    }

    let mut entries: Vec<_> = fs::read_dir(source_dir)?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    let mut copied_any = false;
    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // Reject symlinks and subdirectories.
        if !file_type.is_file() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name_str) = file_name.to_str() else {
            continue;
        };
        if !is_safe_snippet_filename(name_str) {
            report.skipped += 1;
            continue;
        }
        let dest_path = target_dir.join(name_str);
        if dest_path.exists() {
            report.skipped += 1;
            report
                .details
                .push(format!("Kept existing snippet {name_str}"));
            continue;
        }
        if !copied_any {
            fs::create_dir_all(target_dir)?;
            copied_any = true;
        }
        fs::copy(entry.path(), &dest_path)?;
        report.imported += 1;
    }

    Ok(report)
}

fn is_safe_snippet_filename(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return false;
    }
    name.ends_with(".json") || name.ends_with(".code-snippets")
}
