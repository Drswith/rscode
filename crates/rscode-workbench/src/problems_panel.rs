//! Workspace diagnostics store and pure-CPU `PROBLEMS` bottom panel (`M4-AC3`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lsp_types::{Diagnostic, DiagnosticSeverity};
use rscode_theme::{Rgba8, ThemePackage};

#[path = "layout/problems.rs"]
mod render;
pub(crate) use render::render_in_workspace;
pub use render::{render_problems_header_actions, render_problems_panel};

/// Cached workspace-wide counts by diagnostic severity (zero per-frame allocations).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticSeverityCounts {
    /// Total `ERROR` diagnostics across all files.
    pub errors: usize,
    /// Total `WARNING` diagnostics across all files.
    pub warnings: usize,
    /// Total `INFORMATION` diagnostics across all files.
    pub info: usize,
    /// Total `HINT` diagnostics across all files.
    pub hints: usize,
}

// markers.contribution.ts:643–667. The status hover reports the current counts.
impl std::fmt::Display for DiagnosticSeverityCounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut separator = "";
        for (label, n) in [("Errors", self.errors), ("Warnings", self.warnings), ("Infos", self.info)] {
            if n > 0 {
                write!(f, "{separator}{label}: {n}")?;
                separator = ", ";
            }
        }
        if separator.is_empty() {
            f.write_str("No Problems")?;
        }
        Ok(())
    }
}

/// Pre-sorted row displayed in the `PROBLEMS` panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemRow {
    /// Workspace-relative or raw path used to open the file in `WorkbenchApp`.
    pub open_path: PathBuf,
    /// Display string (`src/main.rs`).
    pub display_path: String,
    /// Normalized severity.
    pub severity: DiagnosticSeverity,
    /// Single-line flattened diagnostic message.
    pub message: String,
    /// 0-based line number from LSP.
    pub line_0: u32,
    /// 0-based UTF-16 column from LSP.
    pub col_utf16: u32,
    /// 1-based line label.
    pub line_1: u32,
    /// 1-based column label.
    pub col_1: u32,
}

/// Target location emitted when clicking a row in the `PROBLEMS` panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemJumpTarget {
    /// Workspace-relative or absolute path to open.
    pub path: PathBuf,
    /// 0-based line number.
    pub line_0: u32,
    /// 0-based UTF-16 column.
    pub col_utf16: u32,
}

/// Pre-grouped file header entry for the 2-level collapsible `PROBLEMS` tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemFileGroup {
    /// Display path matching `ProblemRow::display_path` (grouping key).
    pub display_path: String,
    /// Basename rendered prominently on the file header row.
    pub file_name: String,
    /// Muted parent directory path (empty for root-level files).
    pub parent_dir: String,
    /// Pre-formatted diagnostic count badge string (`"3"`).
    pub count_label: String,
    /// Highest severity among diagnostics in this file.
    pub max_severity: DiagnosticSeverity,
    /// Indices into `DiagnosticsStore::rows` belonging to this file (pre-sorted).
    pub row_indices: Vec<usize>,
}

/// Workspace-wide diagnostics index keyed by filesystem path with cached counts,
/// pre-grouped 2-level tree, filter state, and Explorer tint map.
#[derive(Clone, Debug, Default)]
pub struct DiagnosticsStore {
    by_abs_path: HashMap<PathBuf, Vec<Diagnostic>>,
    by_rel_path: HashMap<PathBuf, DiagnosticSeverity>,
    counts: DiagnosticSeverityCounts,
    rows: Vec<ProblemRow>,
    file_groups: Vec<ProblemFileGroup>,
    filter_text: String,
    hidden_severities: [bool; 3],
    active_only: bool,
    hide_excluded: bool,
    table: bool,
    collapsed_files: HashSet<String>,
    revision: u64,
    error_count_buf: String,
    warning_count_buf: String,
}

impl DiagnosticsStore {
    /// Creates an empty diagnostics store.
    #[must_use]
    pub fn new() -> Self {
        let mut store = Self::default();
        store.error_count_buf.push('0');
        store.warning_count_buf.push('0');
        store
    }

    /// Replaces diagnostics for `abs_path` and refreshes cached counts, Explorer map, and sorted rows.
    pub fn set_diagnostics(
        &mut self,
        abs_path: PathBuf,
        workspace_root: Option<&Path>,
        items: Vec<Diagnostic>,
    ) {
        let normalized = normalize_path(&abs_path);
        if items.is_empty() {
            self.by_abs_path.remove(&normalized);
        } else {
            self.by_abs_path.insert(normalized, items);
        }
        self.rebuild_caches(workspace_root);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Monotonic revision bumped whenever diagnostics change (included in editor paint hash).
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Cached total counts across the workspace (O(1), zero alloc).
    #[must_use]
    pub const fn counts(&self) -> DiagnosticSeverityCounts {
        self.counts
    }

    /// Pre-formatted error count string for zero-alloc Status Bar rendering.
    #[must_use]
    pub fn error_count_str(&self) -> &str {
        if self.error_count_buf.is_empty() {
            "0"
        } else {
            &self.error_count_buf
        }
    }

    /// Pre-formatted warning count string for zero-alloc Status Bar rendering.
    #[must_use]
    pub fn warning_count_str(&self) -> &str {
        if self.warning_count_buf.is_empty() {
            "0"
        } else {
            &self.warning_count_buf
        }
    }

    /// Returns pre-sorted problem rows for the `PROBLEMS` panel (O(1), zero alloc).
    #[must_use]
    pub fn rows(&self) -> &[ProblemRow] {
        &self.rows
    }

    /// Returns pre-grouped file entries for the 2-level collapsible `PROBLEMS` tree.
    #[must_use]
    pub fn file_groups(&self) -> &[ProblemFileGroup] {
        &self.file_groups
    }

    /// Returns the active filter string for the `PROBLEMS` panel.
    #[must_use]
    pub fn filter_text(&self) -> &str {
        &self.filter_text
    }

    /// Updates the `PROBLEMS` panel filter query.
    pub fn set_filter_text(&mut self, filter: impl Into<String>) {
        self.filter_text = filter.into();
    }

    /// Returns whether file group `display_path` is collapsed.
    #[must_use]
    pub fn is_file_collapsed(&self, display_path: &str) -> bool {
        self.collapsed_files.contains(display_path)
    }

    /// Toggles collapsed state for file group `display_path`.
    pub fn toggle_file_collapsed(&mut self, display_path: &str) {
        if !self.collapsed_files.remove(display_path) {
            self.collapsed_files.insert(display_path.to_owned());
        }
    }

    /// Collapses every file group in the `PROBLEMS` panel.
    pub fn collapse_all_files(&mut self) {
        for g in &self.file_groups {
            self.collapsed_files.insert(g.display_path.clone());
        }
    }

    /// Expands every file group in the `PROBLEMS` panel.
    pub fn expand_all_files(&mut self) {
        self.collapsed_files.clear();
    }

    /// Returns `true` when `row` matches the current case-insensitive filter query.
    #[must_use]
    pub fn row_matches_filter(&self, row: &ProblemRow) -> bool {
        let q = self.filter_text.trim();
        !self.hidden_severities[usize::from(severity_rank(row.severity).min(2))]
            && (render::matches_filter(&row.message, q)
                || render::matches_filter(&row.display_path, q))
    }

    /// Returns diagnostics for an open buffer given its absolute or relative path.
    #[must_use]
    pub fn diagnostics_for_path(
        &self,
        buffer_path: &Path,
        workspace_root: Option<&Path>,
    ) -> &[Diagnostic] {
        if self.by_abs_path.is_empty() {
            return &[];
        }
        if let Some(items) = self.by_abs_path.get(buffer_path) {
            return items.as_slice();
        }
        if let Some(root) = workspace_root
            && buffer_path.is_relative()
        {
            let joined = normalize_path(&root.join(buffer_path));
            if let Some(items) = self.by_abs_path.get(&joined) {
                return items.as_slice();
            }
        }
        let norm = normalize_path(buffer_path);
        self.by_abs_path
            .get(&norm)
            .map_or(&[], Vec::as_slice)
    }

    /// markersFileDecorations.ts counts errors and warnings on this file only.
    pub(crate) fn file_problem_count(&self, path: &Path) -> usize {
        let Some(key) = path.to_str() else { return 0 };
        let Ok(i) = self.file_groups.binary_search_by(|g| g.display_path.as_str().cmp(key)) else {
            return 0;
        };
        self.file_groups[i].row_indices.iter().filter(|&&row| {
            matches!(self.rows[row].severity, DiagnosticSeverity::ERROR | DiagnosticSeverity::WARNING)
        }).count()
    }

    /// Returns the map from workspace-relative file/directory path to its highest severity diagnostic.
    #[must_use]
    pub fn explorer_severities(&self) -> &HashMap<PathBuf, DiagnosticSeverity> {
        &self.by_rel_path
    }

    /// Returns the highest severity diagnostic recorded for `rel_path`, if any.
    #[must_use]
    pub fn highest_severity_for_rel_path(&self, rel_path: &Path) -> Option<DiagnosticSeverity> {
        self.by_rel_path.get(rel_path).copied()
    }

    fn rebuild_caches(&mut self, workspace_root: Option<&Path>) {
        self.by_rel_path.clear();
        self.rows.clear();
        let mut counts = DiagnosticSeverityCounts::default();

        for (abs_path, items) in &self.by_abs_path {
            let rel_path = make_relative(abs_path, workspace_root);
            let display_path = rel_path.to_string_lossy().into_owned();
            let mut max_sev: Option<DiagnosticSeverity> = None;

            for diag in items {
                let sev = diag.severity.unwrap_or(DiagnosticSeverity::ERROR);
                match sev {
                    DiagnosticSeverity::ERROR => counts.errors += 1,
                    DiagnosticSeverity::WARNING => counts.warnings += 1,
                    DiagnosticSeverity::INFORMATION => counts.info += 1,
                    DiagnosticSeverity::HINT => counts.hints += 1,
                    _ => counts.info += 1,
                }
                max_sev = Some(match max_sev {
                    Some(prev) => higher_severity(prev, sev),
                    None => sev,
                });
                let message = diag.message.replace('\n', " ");
                self.rows.push(ProblemRow {
                    open_path: rel_path.clone(),
                    display_path: display_path.clone(),
                    severity: sev,
                    message,
                    line_0: diag.range.start.line,
                    col_utf16: diag.range.start.character,
                    line_1: diag.range.start.line.saturating_add(1),
                    col_1: diag.range.start.character.saturating_add(1),
                });
            }

            if let Some(sev) = max_sev
                && (sev == DiagnosticSeverity::ERROR || sev == DiagnosticSeverity::WARNING)
            {
                update_severity_entry(&mut self.by_rel_path, rel_path.clone(), sev);
                let mut cur = rel_path.parent();
                while let Some(dir) = cur {
                    if dir.as_os_str().is_empty() {
                        break;
                    }
                    update_severity_entry(&mut self.by_rel_path, dir.to_path_buf(), sev);
                    cur = dir.parent();
                }
            }
        }

        self.rows.sort_by(|a, b| {
            a.display_path
                .cmp(&b.display_path)
                .then_with(|| severity_rank(a.severity).cmp(&severity_rank(b.severity)))
                .then_with(|| a.line_0.cmp(&b.line_0))
                .then_with(|| a.col_utf16.cmp(&b.col_utf16))
        });

        // Pre-group sorted rows by file for the 2-level collapsible tree.
        self.file_groups.clear();
        for (idx, row) in self.rows.iter().enumerate() {
            if let Some(last) = self.file_groups.last_mut()
                && last.display_path == row.display_path
            {
                last.row_indices.push(idx);
                last.max_severity = higher_severity(last.max_severity, row.severity);
                continue;
            }
            let p = Path::new(&row.display_path);
            let file_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&row.display_path)
                .to_owned();
            let parent_dir = p
                .parent()
                .and_then(|d| d.to_str())
                .filter(|d| !d.is_empty())
                .unwrap_or("")
                .to_owned();
            self.file_groups.push(ProblemFileGroup {
                display_path: row.display_path.clone(),
                file_name,
                parent_dir,
                count_label: String::new(),
                max_severity: row.severity,
                row_indices: vec![idx],
            });
        }
        use std::fmt::Write;
        for g in &mut self.file_groups {
            g.count_label.clear();
            let _ = write!(&mut g.count_label, "{}", g.row_indices.len());
        }
        self.collapsed_files
            .retain(|k| self.file_groups.iter().any(|g| &g.display_path == k));

        self.counts = counts;
        self.error_count_buf.clear();
        self.warning_count_buf.clear();
        let _ = write!(&mut self.error_count_buf, "{}", counts.errors);
        let _ = write!(&mut self.warning_count_buf, "{}", counts.warnings);
    }
}

fn update_severity_entry(
    map: &mut HashMap<PathBuf, DiagnosticSeverity>,
    path: PathBuf,
    sev: DiagnosticSeverity,
) {
    map.entry(path)
        .and_modify(|existing| *existing = higher_severity(*existing, sev))
        .or_insert(sev);
}

const fn severity_rank(sev: DiagnosticSeverity) -> u8 {
    match sev {
        DiagnosticSeverity::ERROR => 0,
        DiagnosticSeverity::WARNING => 1,
        DiagnosticSeverity::INFORMATION => 2,
        DiagnosticSeverity::HINT => 3,
        _ => 4,
    }
}

const fn higher_severity(a: DiagnosticSeverity, b: DiagnosticSeverity) -> DiagnosticSeverity {
    if severity_rank(a) <= severity_rank(b) {
        a
    } else {
        b
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

fn make_relative(abs_path: &Path, workspace_root: Option<&Path>) -> PathBuf {
    if let Some(root) = workspace_root {
        if let Ok(rel) = abs_path.strip_prefix(root) {
            return rel.to_path_buf();
        }
        if let Ok(canon_root) = root.canonicalize()
            && let Ok(rel) = abs_path.strip_prefix(canon_root)
        {
            return rel.to_path_buf();
        }
    }
    abs_path.to_path_buf()
}

/// Returns `(codicon_name, fallback_glyph, color)` for a diagnostic severity.
#[must_use]
pub fn severity_style(
    sev: DiagnosticSeverity,
    theme: &ThemePackage,
) -> (&'static str, &'static str, Rgba8) {
    match sev {
        DiagnosticSeverity::ERROR => ("error", "⊗", theme.colors.editor_error_fg),
        DiagnosticSeverity::WARNING => ("warning", "△", theme.colors.editor_warning_fg),
        DiagnosticSeverity::INFORMATION => ("info", "ⓘ", theme.colors.editor_info_fg),
        _ => ("lightbulb", "·", theme.colors.tab_inactive_fg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{Position, Range};

    #[test]
    fn tracks_counts_explorer_propagation_and_clears() {
        let mut store = DiagnosticsStore::new();
        let root = PathBuf::from("/tmp/ws");
        let file = root.join("src/lib.rs");
        store.set_diagnostics(
            file.clone(),
            Some(&root),
            vec![
                Diagnostic {
                    range: Range::new(Position::new(2, 4), Position::new(2, 10)),
                    severity: Some(DiagnosticSeverity::ERROR),
                    message: "cannot find value".into(),
                    ..Default::default()
                },
                Diagnostic {
                    range: Range::new(Position::new(5, 0), Position::new(5, 3)),
                    severity: Some(DiagnosticSeverity::WARNING),
                    message: "unused variable".into(),
                    ..Default::default()
                },
            ],
        );
        assert_eq!(store.counts().errors, 1);
        assert_eq!(store.counts().to_string(), "Errors: 1, Warnings: 1");
        assert_eq!(store.file_problem_count(Path::new("src/lib.rs")), 2);
        assert_eq!(store.file_problem_count(Path::new("src")), 0);
        assert_eq!(store.counts().warnings, 1);
        assert_eq!(store.error_count_str(), "1");
        assert_eq!(store.warning_count_str(), "1");
        assert_eq!(
            store.highest_severity_for_rel_path(Path::new("src/lib.rs")),
            Some(DiagnosticSeverity::ERROR)
        );
        assert_eq!(
            store.highest_severity_for_rel_path(Path::new("src")),
            Some(DiagnosticSeverity::ERROR)
        );

        store.set_diagnostics(file, Some(&root), Vec::new());
        assert_eq!(store.counts().errors, 0);
        assert_eq!(store.counts().to_string(), "No Problems");
        assert_eq!(store.file_problem_count(Path::new("src/lib.rs")), 0);
        assert_eq!(store.counts().warnings, 0);
        assert!(store.rows().is_empty());
        assert_eq!(store.highest_severity_for_rel_path(Path::new("src")), None);
    }
}
