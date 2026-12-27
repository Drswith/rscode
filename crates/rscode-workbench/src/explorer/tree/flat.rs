use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{Color, CursorIcon, Side, Style, Ui};
use lsp_types::DiagnosticSeverity;
use rscode_syntax::LanguageId;
use rscode_theme::{IconThemeProvider, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{FlatTreeRow, GitFileStatus, KeychordMachine, WhenContext};

use crate::editor_groups::ExplorerNode;
use crate::extensions::ExtensionsState;
use crate::menus::builders::{
    render_explorer_blank_menu, render_explorer_row_menu,
};
use crate::menus::ExplorerBlankAction;
use crate::tooltip::workbench_tooltip_owned;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

use super::{
    ExplorerAction, ExplorerInlineEdit, InlineEditKind, git_status_badge, map_explorer_menu_command,
    render_git_status_decorator, render_inline_input, render_tree_indent_guides,
};

/// Renders the Explorer tree from either real `WorkspaceIndex` rows or fallback seeded nodes.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_tree(
    ui: &mut Ui<'_>,
    rows: Option<&[FlatTreeRow]>,
    seeded_nodes: &[ExplorerNode],
    active_path: Option<&Path>,
    file_diagnostics: &HashMap<PathBuf, DiagnosticSeverity>,
    inline_edit: &mut Option<ExplorerInlineEdit>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let colors = &theme.colors;
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let error_fg = to_cpui_color(colors.editor_error_fg);
    let warning_fg = to_cpui_color(colors.editor_warning_fg);
    let mut action = ExplorerAction::None;

    let (_, blank_resp) = ui
        .container(Style::column().fill())
        .children_with_response(|ui| {
            let modern = crate::vsc_ui::VscPalette::current().modern_ui;
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.column()
            .w_fill()
            .px(if modern { 4 } else { 0 })
            .pt(if modern { 1 } else { 0 })
            .pb(22) // explorerView.ts:587 reserves one row below the last entry.
            .children(|ui| {
            // Optional inline create input pinned at top when creating at workspace root.
            if let Some(edit) = inline_edit.as_mut()
                && edit.kind != InlineEditKind::Rename
                && edit.base_dir.as_os_str().is_empty()
            {
                let sub = render_inline_input(ui, edit, 0);
                if sub != ExplorerAction::None {
                    action = sub;
                }
            }

            if let Some(flat_rows) = rows {
                for row in flat_rows {
                    let is_renaming = inline_edit
                        .as_ref()
                        .is_some_and(|e| e.kind == InlineEditKind::Rename && e.target_rel == row.rel_path);
                    if is_renaming && let Some(edit) = inline_edit.as_mut() {
                        let sub = render_inline_input(ui, edit, row.depth);
                        if sub != ExplorerAction::None {
                            action = sub;
                        }
                        continue;
                    }
                    let row_act = render_single_row(
                        ui,
                        row.node_id,
                        row.depth,
                        row.is_dir,
                        row.is_expanded,
                        &row.name,
                        &row.rel_path,
                        row.git_status,
                        file_diagnostics.get(&row.rel_path).copied(),
                        active_path,
                        fg,
                        muted,
                        hover_bg,
                        list_colors,
                        error_fg,
                        warning_fg,
                        theme,
                        icons,
                        icon_bitmaps,
                        font_kinds,
                        keymap,
                        when_ctx,
                        extensions,
                        nls,
                    );
                    if row_act != ExplorerAction::None {
                        action = row_act;
                    }
                    if row.is_dir
                        && let Some(edit) = inline_edit.as_mut()
                        && edit.kind != InlineEditKind::Rename
                        && edit.base_dir == row.rel_path
                    {
                        let sub = render_inline_input(ui, edit, row.depth + 1);
                        if sub != ExplorerAction::None {
                            action = sub;
                        }
                    }
                }
            } else {
                let mut hidden_below_depth: Option<u16> = None;
                for node in seeded_nodes {
                    if let Some(max_d) = hidden_below_depth {
                        if node.depth > max_d {
                            continue;
                        }
                        hidden_below_depth = None;
                    }
                    if node.is_dir && !node.expanded {
                        hidden_below_depth = Some(node.depth);
                    }
                    let is_renaming = inline_edit
                        .as_ref()
                        .is_some_and(|e| e.kind == InlineEditKind::Rename && e.target_rel == node.rel_path);
                    if is_renaming && let Some(edit) = inline_edit.as_mut() {
                        let sub = render_inline_input(ui, edit, node.depth);
                        if sub != ExplorerAction::None {
                            action = sub;
                        }
                        continue;
                    }
                    let row_act = render_single_row(
                        ui,
                        node.id,
                        node.depth,
                        node.is_dir,
                        node.expanded,
                        &node.name,
                        &node.rel_path,
                        GitFileStatus::Clean,
                        file_diagnostics.get(&node.rel_path).copied(),
                        active_path,
                        fg,
                        muted,
                        hover_bg,
                        list_colors,
                        error_fg,
                        warning_fg,
                        theme,
                        icons,
                        icon_bitmaps,
                        font_kinds,
                        keymap,
                        when_ctx,
                        extensions,
                        nls,
                    );
                    if row_act != ExplorerAction::None {
                        action = row_act;
                    }
                }
            }
        });
    });
    });

    match render_explorer_blank_menu(ui, &blank_resp, keymap, when_ctx, nls) {
        ExplorerBlankAction::None => {}
        ExplorerBlankAction::NewFile => {
            action = ExplorerAction::BeginCreateFile { parent_dir: PathBuf::new() };
        }
        ExplorerBlankAction::NewFolder => {
            action = ExplorerAction::BeginCreateFolder { parent_dir: PathBuf::new() };
        }
        ExplorerBlankAction::RevealInFileManager => {
            action = ExplorerAction::RevealInFileManager { rel_path: PathBuf::new() };
        }
        ExplorerBlankAction::OpenInTerminal => {
            action = ExplorerAction::OpenInTerminal { rel_path: PathBuf::new() };
        }
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_single_row(
    ui: &mut Ui<'_>,
    node_id: u64,
    depth: u16,
    is_dir: bool,
    is_expanded: bool,
    name: &str,
    rel_path: &Path,
    git_status: GitFileStatus,
    diag_severity: Option<DiagnosticSeverity>,
    active_path: Option<&Path>,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    error_fg: Color,
    warning_fg: Color,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let is_selected = !is_dir && active_path == Some(rel_path);
    let row_paint = crate::focus_zone::row_paint_style(
        crate::focus_zone::FocusZone::Explorer,
        is_selected,
        false,
        crate::focus_zone::ContextMenuTarget::ExplorerRow(node_id),
    );
    let (row_bg, row_border) = match row_paint {
        crate::focus_zone::RowPaintStyle::ActiveSelected => {
            (list_colors.active_selection_bg, list_colors.focus_border)
        }
        crate::focus_zone::RowPaintStyle::InactiveSelected => {
            (list_colors.inactive_selection_bg, transparent())
        }
        crate::focus_zone::RowPaintStyle::ContextMenuOutlineOnly => {
            (list_colors.inactive_selection_bg, list_colors.focus_border)
        }
        crate::focus_zone::RowPaintStyle::None => (transparent(), transparent()),
    };
    let badge = git_status_badge(git_status, theme);
    let label_fg = match diag_severity {
        Some(DiagnosticSeverity::ERROR) => error_fg,
        Some(DiagnosticSeverity::WARNING) => warning_fg,
        _ => badge.map_or(fg, |(_, c)| c),
    };

    let (_, row_resp) = ui.key(node_id, |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(22)
                .pl(6.0)
                .pr(if is_dir && badge.is_some() { super::bubble_metrics().1 } else { 12.0 })
                .gap(5)
                .rounded(list_colors.row_radius)
                .border(1, row_border)
                .items_center()
                .justify_between()
                .overflow_hidden()
                .bg(row_bg),
        )
        .hover(|s| {
            if row_paint == crate::focus_zone::RowPaintStyle::None {
                s.bg(hover_bg)
            } else {
                s
            }
        })
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().gap(5).items_center().overflow_hidden())
                .children(|ui| {
                    render_tree_indent_guides(ui, depth, muted, false, None);
                    if is_dir {
                        if !icons.hides_explorer_arrows() {
                            let chevron = if is_expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            };
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                chevron,
                                if is_expanded { "▾" } else { "▸" },
                                14.0,
                                to_cpui_color(theme.colors.icon_fg),
                            );
                        }
                        if let Some(folder_icon) = icons.resolve_folder_icon(name, is_expanded) {
                            render_resolved_icon(ui, folder_icon, font_kinds, icon_bitmaps, 14.0);
                        }
                    } else {
                        let lang = LanguageId::from_path(rel_path);
                        let file_icon = file_icon_for_path(icons, rel_path, lang);
                        render_resolved_icon(ui, file_icon, font_kinds, icon_bitmaps, 15.0);
                    }
                    ui.text(name)
                        .text_sm()
                        .truncate()
                        .w_fill()
                        .text_color(label_fg);
                });
            render_git_status_decorator(ui, is_dir, badge, icons, font_kinds);
        })
    });

    if row_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip_owned(ui, &row_resp, rel_path.display(), None, Side::Right, keymap, when_ctx);

    let mut action = ExplorerAction::None;
    if row_resp.secondary_clicked() {
        crate::focus_zone::lock_context_menu_target(
            crate::focus_zone::FocusZone::Explorer,
            crate::focus_zone::ContextMenuTarget::ExplorerRow(node_id),
        );
    }
    if row_resp.double_clicked() && !is_dir {
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
        action = ExplorerAction::OpenFile {
            rel_path: rel_path.to_path_buf(),
            preview: false,
        };
    } else if row_resp.clicked() {
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
        if is_dir {
            action = ExplorerAction::ToggleDir { node_id };
        } else {
            action = ExplorerAction::OpenFile {
                rel_path: rel_path.to_path_buf(),
                preview: true,
            };
        }
    }

    let _ = nls;
    let cmd = render_explorer_row_menu(
        ui,
        &row_resp,
        is_dir,
        false,
        false,
        keymap,
        when_ctx,
        extensions,
    );
    if let Some(mapped) = map_explorer_menu_command(cmd, rel_path, name, is_dir) {
        action = mapped;
    }

    action
}
