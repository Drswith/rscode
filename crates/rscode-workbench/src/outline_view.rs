//! Pure-CPU `Outline` and `Preview` sidebar views rendered inside any host `ViewSlot` (`DRS-319`).

use std::collections::HashMap;
use std::path::Path;

use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::editor_groups::EditorGroup;
use crate::preview::markdown::render_markdown_preview;
use crate::{WorkbenchApp, WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Lightweight borrowed or copied outline entry shown inside the `Outline` view.
struct OutlineRow<'a> {
    name: &'a str,
    kind_codicon: &'static str,
    line_1: u32,
}

/// Renders the pure-CPU `Outline` view for the active editor buffer using live
/// `tree-sitter` `SyntaxSnapshot::symbols` with fallback to seeded `WorkspaceFileEntry::symbols`.
///
/// Returns the 1-based target line if the user clicked a symbol row.
pub(crate) fn render_outline_view(app: &WorkbenchApp, ui: &mut Ui<'_>) -> Option<u32> {
    let fg = to_cpui_color(app.colors.side_bar_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(app.colors.list_hover_bg);
    let accent = to_cpui_color(app.colors.activity_bar_active_border);
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };

    let active_tab = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref);

    let Some(tab) = active_tab else {
        ui.container(Style::column().fill().p(12)).children(|ui| {
            ui.text("No active editor.")
                .text_sm()
                .text_color(muted);
        });
        return None;
    };

    let rel_path: &Path = tab.rel_path.as_path();
    let cursor_line_1 = tab.cursor_line;

    // Prefer live `tree-sitter` snapshot symbols; fall back to seeded outline symbols.
    let mut rows: Vec<OutlineRow<'_>> = Vec::new();
    if let Some(entry) = app.active_buffer_entry()
        && !entry.syntax.symbols.is_empty()
    {
        rows.reserve(entry.syntax.symbols.len());
        for sym in &entry.syntax.symbols {
            rows.push(OutlineRow {
                name: sym.name.as_str(),
                kind_codicon: sym.kind_codicon,
                line_1: sym.line_range.start().saturating_add(1),
            });
        }
    } else if let Some(file) = app.workspace_files.iter().find(|f| f.rel_path == rel_path) {
        rows.reserve(file.symbols.len());
        for sym in &file.symbols {
            rows.push(OutlineRow {
                name: sym.name.as_str(),
                kind_codicon: sym.kind_codicon,
                line_1: sym.line.max(1),
            });
        }
    }

    if rows.is_empty() {
        ui.container(Style::column().fill().p(12).gap(4)).children(|ui| {
            ui.text(tab.title.as_str())
                .text_sm()
                .font_semibold()
                .text_color(fg);
            ui.text("No symbols found in the active document.")
                .text_sm()
                .text_color(muted);
        });
        return None;
    }

    let mut jumped_line: Option<u32> = None;
    ui.scroll().fill().children(|ui| {
        ui.container(Style::column().w_fill().py(4)).children(|ui| {
            for row in &rows {
                let is_near_cursor = row.line_1 == cursor_line_1;
                let row_bg = if is_near_cursor {
                    to_cpui_color(app.colors.list_active_selection_bg)
                } else {
                    crate::transparent()
                };
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .h(22)
                            .px(10)
                            .gap(6)
                            .items_center()
                            .justify_between()
                            .bg(row_bg),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.row().gap(6).items_center().overflow_hidden().children(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                app.font_kinds,
                                row.kind_codicon,
                                "•",
                                13.0,
                                accent,
                            );
                            ui.text(row.name)
                                .text_size(12)
                                .truncate()
                                .text_color(fg);
                        });
                        ui.text(format_args!(":{}", row.line_1))
                            .text_size(11)
                            .text_color(muted);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    jumped_line = Some(row.line_1);
                }
            }
        });
    });
    jumped_line
}

/// Renders the pure-CPU `Preview` view inside a sidebar slot (shows the active cached
/// Markdown document when available, or a concise hint otherwise).
pub(crate) fn render_preview_sidebar_view(
    app: &WorkbenchApp,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let fg = to_cpui_color(app.colors.side_bar_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);

    let active_rel = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map(|t| t.rel_path.as_path());

    if let Some(rel) = active_rel
        && let Some(doc) = app.preview.markdown_doc(rel)
    {
        ui.scroll().fill().px(8).py(6).children(|ui| {
            let empty_images = HashMap::new();
            let _ = render_markdown_preview(ui, doc, &empty_images, None, theme);
        });
        return;
    }

    ui.container(Style::column().fill().p(12).gap(6)).children(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            render_codicon(ui, icons, font_kinds, "open-preview", "◫", 14.0, muted);
            ui.text("Preview")
                .text_sm()
                .font_semibold()
                .text_color(fg);
        });
        ui.text("Open a Markdown file to view its pure-CPU live preview here.")
            .text_sm()
            .text_color(muted);
    });
}

impl WorkbenchApp {
    /// Returns `true` when the active document exposes live `tree-sitter` or seeded Outline symbols.
    #[must_use]
    pub fn active_buffer_symbols_for_test(&self) -> bool {
        if self
            .active_buffer_entry()
            .is_some_and(|e| !e.syntax.symbols.is_empty())
        {
            return true;
        }
        let Some(rel) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path())
        else {
            return false;
        };
        self.workspace_files
            .iter()
            .find(|f| f.rel_path == rel)
            .is_some_and(|f| !f.symbols.is_empty())
    }
}
