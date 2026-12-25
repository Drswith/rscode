//! Workspace diagnostics store and pure-CPU `PROBLEMS` bottom panel (`M4-AC3`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{CursorIcon, Style, Ui};
use lsp_types::{Diagnostic, DiagnosticSeverity};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, WhenContext};

use crate::menus::ProblemContextAction;
use crate::menus::builders::render_problem_context_menu;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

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

/// Workspace-wide diagnostics index keyed by filesystem path with cached counts and Explorer tint map.
#[derive(Clone, Debug, Default)]
pub struct DiagnosticsStore {
    by_abs_path: HashMap<PathBuf, Vec<Diagnostic>>,
    by_rel_path: HashMap<PathBuf, DiagnosticSeverity>,
    counts: DiagnosticSeverityCounts,
    rows: Vec<ProblemRow>,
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
        self.counts = counts;
        self.error_count_buf.clear();
        self.warning_count_buf.clear();
        use std::fmt::Write;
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
        DiagnosticSeverity::INFORMATION => (
            "info",
            "ⓘ",
            if theme.is_dark {
                Rgba8::rgb(0x3794FF)
            } else {
                Rgba8::rgb(0x1A85FF)
            },
        ),
        _ => (
            "lightbulb",
            "·",
            if theme.is_dark {
                Rgba8::rgb(0x9E9E9E)
            } else {
                Rgba8::rgb(0x6E6E6E)
            },
        ),
    }
}

/// Renders the pure-CPU `PROBLEMS` bottom panel list with context menu support.
#[allow(clippy::too_many_arguments)]
pub fn render_problems_panel(
    ui: &mut Ui<'_>,
    store: &DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> (Option<ProblemJumpTarget>, Option<(usize, ProblemContextAction)>) {
    let fg = to_cpui_color(theme.colors.panel_title_active_fg);
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    if store.rows().is_empty() {
        ui.container(Style::column().fill().px(14).py(8).gap(4))
            .children(|ui| {
                ui.text("No problems have been detected in the workspace.")
                    .text_sm()
                    .text_color(muted);
            });
        return (None, None);
    }

    let mut jump = None;
    let mut ctx_action = None;
    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.column().w_fill().py(4).children(|ui| {
            for (idx, row) in store.rows().iter().enumerate() {
                let (icon_name, fallback, color) = severity_style(row.severity, theme);
                let (_, resp) = ui.key(idx as u64, |ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(22)
                            .px(14)
                            .gap(8)
                            .items_center()
                            .justify_between()
                            .overflow_hidden()
                            .bg(transparent()),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.container(Style::row().w_fill().gap(6).items_center().overflow_hidden())
                            .children(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    icon_name,
                                    fallback,
                                    13.0,
                                    to_cpui_color(color),
                                );
                                ui.text(row.message.as_str())
                                    .text_sm()
                                    .truncate()
                                    .w_fill()
                                    .text_color(fg);
                            });
                        ui.text(format_args!(
                            "{} [{}:{}]",
                            row.display_path, row.line_1, row.col_1
                        ))
                        .text_size(11)
                        .truncate()
                        .text_color(muted);
                    })
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    jump = Some(ProblemJumpTarget {
                        path: row.open_path.clone(),
                        line_0: row.line_0,
                        col_utf16: row.col_utf16,
                    });
                }
                let menu_act = render_problem_context_menu(ui, &resp, keymap, when_ctx, nls);
                if menu_act != ProblemContextAction::None {
                    ctx_action = Some((idx, menu_act));
                }
            }
        });
    });

    (jump, ctx_action)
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
        assert_eq!(store.counts().warnings, 0);
        assert!(store.rows().is_empty());
        assert_eq!(store.highest_severity_for_rel_path(Path::new("src")), None);
    }
}
