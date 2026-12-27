//! Workspace diagnostics store and pure-CPU `PROBLEMS` bottom panel (`M4-AC3`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use cpui::{CursorIcon, Style, Ui};
use lsp_types::{Diagnostic, DiagnosticSeverity};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, WhenContext};

use crate::menus::ProblemContextAction;
use crate::menus::builders::render_problem_context_menu;
use crate::vsc_ui::{VscBadge, VscBadgeTone, VscTextInput};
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
        if q.is_empty() {
            return true;
        }
        let q_lower = q.to_ascii_lowercase();
        row.message.to_ascii_lowercase().contains(&q_lower)
            || row.display_path.to_ascii_lowercase().contains(&q_lower)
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

/// Renders the inline `PROBLEMS` filter input and Collapse/Expand All controls inside the
/// top Panel header row (`08_06_bottom_panel_problems_and_output_toolbar.png`, `markersViewActions.css`).
pub fn render_problems_header_actions(
    ui: &mut Ui<'_>,
    store: &mut DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let icon_fg = if theme.is_dark && theme.id.contains("modern") {
        to_cpui_color(theme.colors.panel_title_active_fg)
    } else {
        to_cpui_color(theme.colors.panel_title_inactive_fg)
    };
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let has_groups = !store.file_groups.is_empty();
    let all_collapsed = has_groups && store.collapsed_files.len() >= store.file_groups.len();
    let mut collapse_all_clicked = false;
    let mut expand_all_clicked = false;

    ui.row().gap(4).items_center().children(|ui| {
        // views.css gives the light theme an extra pixel of filter height.
        let height = if theme.is_dark { 24.0 } else { 25.0 };
        ui.container(Style::row().w(200).h(24).items_center()).children(|ui| {
            let _ = VscTextInput::show_panel_filter(
                ui,
                &mut store.filter_text,
                "Filter (e.g. text, **/*.ts, !**/n...",
                height,
                to_cpui_color(theme.colors.panel_input_border),
            );
            // Trailing `codicon-filter` inside input box (`08_06` live Electron `x=1138, y=484`).
            ui.container(
                Style::row()
                    .absolute()
                    .right(0.0)
                    .top(2.0)
                    .size(20.0, 20.0)
                    .center(),
            )
            .children(|ui| {
                render_codicon(ui, icons, font_kinds, "filter", "⏷", 16.0, icon_fg);
            });
        });
        if !store.filter_text.trim().is_empty() {
            let q_lower = store.filter_text.trim().to_ascii_lowercase();
            let matched = store
                .rows
                .iter()
                .filter(|r| {
                    r.message.to_ascii_lowercase().contains(&q_lower)
                        || r.display_path.to_ascii_lowercase().contains(&q_lower)
                })
                .count();
            let mut buf = [0u8; 20];
            let txt = fmt_usize(matched, &mut buf);
            let _ = VscBadge::new(txt).tone(VscBadgeTone::Neutral).show(ui);
        }
        let (icon, fallback) = if all_collapsed {
            ("expand-all", "⊞")
        } else {
            ("collapse-all", "⊟")
        };
        let (_, btn_resp) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, icon_fg);
            });
        if btn_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if btn_resp.clicked() && has_groups {
            if all_collapsed {
                expand_all_clicked = true;
            } else {
                collapse_all_clicked = true;
            }
        }
        let (_, tbl_resp) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "list-flat", "☰", 16.0, icon_fg);
            });
        if tbl_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
    });

    if collapse_all_clicked {
        store.collapse_all_files();
    } else if expand_all_clicked {
        store.expand_all_files();
    }
}

/// Renders the pure-CPU `PROBLEMS` bottom panel body (filter & toolbar live inline in the
/// top Panel header per `markersViewActions.css` / live Electron `08_06`).
#[allow(clippy::too_many_arguments)]
pub fn render_problems_panel(
    ui: &mut Ui<'_>,
    store: &mut DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> (Option<ProblemJumpTarget>, Option<(usize, ProblemContextAction)>) {
    let fg = to_cpui_color(theme.colors.panel_title_active_fg);
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let border = to_cpui_color(theme.colors.focus_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let mut jump = None;
    let mut ctx_action = None;
    let mut toggle_group: Option<String> = None;

    ui.container(Style::column().fill().overflow_hidden()).children(|ui| {
        if store.rows.is_empty() {
            ui.container(Style::column().fill().border(1, border).pl(20).pr(10).pt(2).pb(6))
                .children(|ui| {
                    ui.text("No problems have been detected in the workspace.")
                        .text_size(13)
                        .text_color(to_cpui_color(theme.colors.side_bar_fg));
                });
            return;
        }
        ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

        let q_trim = store.filter_text.trim();
        let q_lower = if q_trim.is_empty() {
            None
        } else {
            Some(q_trim.to_ascii_lowercase())
        };
        let mut any_visible = false;

        crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
            ui.column().w_fill().py(4).children(|ui| {
                for (g_idx, group) in store.file_groups.iter().enumerate() {
                    let group_match = q_lower.as_ref().is_none_or(|q| {
                        group.display_path.to_ascii_lowercase().contains(q)
                            || group.row_indices.iter().any(|&ri| {
                                store.rows[ri].message.to_ascii_lowercase().contains(q)
                            })
                    });
                    if !group_match {
                        continue;
                    }
                    any_visible = true;
                    let collapsed = store.collapsed_files.contains(&group.display_path);
                    let (sev_icon, sev_fallback, sev_color) =
                        severity_style(group.max_severity, theme);
                    let file_key = 0x5000_0000_u64 + g_idx as u64;

                    // Level 1: collapsible file header row with count VscBadge.
                    let (hdr_resp, _) = ui.key(file_key, |ui| {
                        ui.container(Style::row().w_fill().px(4))
                            .children_with_response(|ui| {
                                let (_, resp) = ui
                                    .container(
                                        Style::row()
                                            .w_fill()
                                            .h(22)
                                            .px(8)
                                            .gap(6)
                                            .rounded(4)
                                            .items_center()
                                            .justify_between()
                                            .overflow_hidden()
                                            .bg(transparent()),
                                    )
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        ui.container(
                                            Style::row().fill().gap(5).items_center().overflow_hidden(),
                                        )
                                        .children(|ui| {
                                            render_codicon(
                                                ui,
                                                icons,
                                                font_kinds,
                                                if collapsed {
                                                    "chevron-right"
                                                } else {
                                                    "chevron-down"
                                                },
                                                if collapsed { "▸" } else { "▾" },
                                                12.0,
                                                muted,
                                            );
                                            render_codicon(
                                                ui,
                                                icons,
                                                font_kinds,
                                                sev_icon,
                                                sev_fallback,
                                                13.0,
                                                to_cpui_color(sev_color),
                                            );
                                            ui.text(group.file_name.as_str())
                                                .text_sm()
                                                .font_medium()
                                                .text_color(fg);
                                            if !group.parent_dir.is_empty() {
                                                ui.text(group.parent_dir.as_str())
                                                    .text_size(11)
                                                    .truncate()
                                                    .text_color(muted);
                                            }
                                        });
                                        let _ = VscBadge::new(group.count_label.as_str())
                                            .tone(VscBadgeTone::Neutral)
                                            .show(ui);
                                    });
                                resp
                            })
                    });
                    if hdr_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if hdr_resp.clicked() {
                        toggle_group = Some(group.display_path.clone());
                    }

                    if collapsed {
                        continue;
                    }

                    // Level 2: indented diagnostic rows.
                    for &idx in &group.row_indices {
                        let row = &store.rows[idx];
                        if let Some(q) = &q_lower
                            && !row.message.to_ascii_lowercase().contains(q)
                            && !group.display_path.to_ascii_lowercase().contains(q)
                        {
                            continue;
                        }
                        let (icon_name, fallback, color) = severity_style(row.severity, theme);
                        let (resp, _) = ui.key(idx as u64, |ui| {
                            ui.container(Style::row().w_fill().px(4))
                                .children_with_response(|ui| {
                                    let (_, resp) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .h(22)
                                                .pl(28)
                                                .pr(12)
                                                .gap(8)
                                                .rounded(4)
                                                .items_center()
                                                .justify_between()
                                                .overflow_hidden()
                                                .bg(transparent()),
                                        )
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            ui.container(
                                                Style::row().fill().gap(6).items_center().overflow_hidden(),
                                            )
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
                                            ui.text(format_args!("[{}, {}]", row.line_1, row.col_1))
                                                .text_size(11)
                                                .text_color(muted);
                                        });
                                    resp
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
                        let menu_act =
                            render_problem_context_menu(ui, &resp, keymap, when_ctx, nls);
                        if menu_act != ProblemContextAction::None {
                            ctx_action = Some((idx, menu_act));
                        }
                    }
                }
                if !any_visible {
                    ui.container(Style::column().w_fill().px(14).py(8)).children(|ui| {
                        ui.text("No results found with provided filter criteria.")
                            .text_sm()
                            .text_color(muted);
                    });
                }
            });
        });
    });

    if let Some(path) = toggle_group {
        store.toggle_file_collapsed(&path);
    }

    (jump, ctx_action)
}

fn fmt_usize(mut val: usize, buf: &mut [u8; 20]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut i = buf.len();
    while val > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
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
