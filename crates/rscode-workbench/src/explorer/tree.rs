//! Explorer virtual tree rendering, Git status decorations, context menu, and inline rename/create.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/files/browser/explorerViewlet.ts`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{Color, CursorIcon, Key, Side, Style, Ui};
use lsp_types::DiagnosticSeverity;
use rscode_syntax::LanguageId;
use rscode_theme::{IconThemeProvider, Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{FlatTreeRow, GitFileStatus, KeychordMachine, WhenContext};

use crate::editor_groups::ExplorerNode;
use crate::extensions::ExtensionsState;
use crate::menus::builders::{
    ExplorerMenuCommand, render_explorer_blank_menu, render_explorer_row_menu,
};
use crate::menus::ExplorerBlankAction;
use crate::tooltip::workbench_tooltip_owned;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

/// Inline text-input operation active inside the Explorer sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineEditKind {
    /// Creating a new file inside `base_dir`.
    NewFile,
    /// Creating a new folder inside `base_dir`.
    NewFolder,
    /// Renaming an existing entry `target_rel`.
    Rename,
}

/// Active inline Explorer creation or rename input state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerInlineEdit {
    /// Operation mode.
    pub kind: InlineEditKind,
    /// Parent directory relative path for `NewFile` / `NewFolder`.
    pub base_dir: PathBuf,
    /// Existing relative path for `Rename`.
    pub target_rel: PathBuf,
    /// Current inline input value.
    pub input: String,
    /// Whether the inline input should request focus next frame.
    pub autofocus_pending: bool,
    /// Whether the inline input currently holds focus.
    pub focused: bool,
}

/// Action emitted from Explorer row clicks, context menus, or inline inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerAction {
    /// No action this frame.
    None,
    /// Expand or collapse a directory node.
    ToggleDir {
        /// Optional node ID (used by both `WorkspaceIndex` and seeded nodes).
        node_id: u64,
    },
    /// Open a file (single-click preview or double-click pinned).
    OpenFile {
        /// Workspace-relative file path.
        rel_path: PathBuf,
        /// `true` for italic preview tab; `false` for pinned tab.
        preview: bool,
    },
    /// Begin inline `New File...` inside `parent_dir`.
    BeginCreateFile {
        /// Workspace-relative parent directory.
        parent_dir: PathBuf,
    },
    /// Begin inline `New Folder...` inside `parent_dir`.
    BeginCreateFolder {
        /// Workspace-relative parent directory.
        parent_dir: PathBuf,
    },
    /// Begin inline `Rename...` for `rel_path`.
    BeginRename {
        /// Workspace-relative target path.
        rel_path: PathBuf,
        /// Current basename.
        current_name: String,
    },
    /// Copy workspace-relative path to clipboard.
    CopyRelativePath {
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Move file or directory to OS trash.
    MoveToTrash {
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Open file in a horizontal split group to the side.
    OpenToSide {
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Reveal file or directory location.
    RevealInFileManager {
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Open Integrated Terminal targeting file/directory location.
    OpenInTerminal {
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Invoke an extension command mounted via `contributes.menus` (`explorer/context`).
    ExtensionCommand(String),
    /// Commit the active inline input.
    SubmitInline,
    /// Cancel the active inline input.
    CancelInline,
}

pub(super) fn git_status_badge(status: GitFileStatus, theme: &ThemePackage) -> Option<(&'static str, Color)> {
    let is_dark = theme.is_dark;
    match status {
        GitFileStatus::Clean | GitFileStatus::Ignored => None,
        GitFileStatus::Modified => Some(("M", to_cpui_color(theme.colors.git_modified_fg))),
        GitFileStatus::Untracked => Some((
            "U",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x73C991)
            } else {
                Rgba8::rgb(0x007100)
            }),
        )),
        GitFileStatus::Added => Some((
            "A",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x81B88B)
            } else {
                Rgba8::rgb(0x587C0C)
            }),
        )),
        GitFileStatus::Deleted => Some((
            "D",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xC74E39)
            } else {
                Rgba8::rgb(0xAD0707)
            }),
        )),
        GitFileStatus::Renamed => Some((
            "R",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x73C991)
            } else {
                Rgba8::rgb(0x007100)
            }),
        )),
        GitFileStatus::Conflicted => Some((
            "!",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xE4676B)
            } else {
                Rgba8::rgb(0xAD0707)
            }),
        )),
    }
}

/// Renders `codicon-circle-small-filled` dot for modified folders, or letter badges
/// (`M`/`U`/`A`/`D`/`R`/`!`) strictly for file rows (matching VS Code `1.151.1` `fw_01`).
pub(super) fn render_git_status_decorator(
    ui: &mut Ui<'_>,
    is_dir: bool,
    badge: Option<(&'static str, Color)>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let Some((letter, color)) = badge else {
        return;
    };
    if is_dir {
        render_codicon(ui, icons, font_kinds, "circle-small-filled", "●", 16.0, color.alpha(0.55));
    } else {
        ui.text(letter)
            .text_size(11)
            .font_semibold()
            .text_color(color);
    }
}

/// Renders consistent `1px` vertical tree indent guide lines centered beneath expanded chevrons.
/// Matches `tree.css:35` (`opacity: 0` when tree is unhovered).
pub(super) fn render_tree_indent_guides(ui: &mut Ui<'_>, depth: u16, guide_color: Color, visible: bool) {
    let step_w = 8.0;
    let guide_x = 6.0;
    for _ in 0..depth {
        ui.container(Style::row().w(step_w).h(22).items_center())
            .children(|ui| {
                if visible {
                    ui.container(Style::row().absolute().left(guide_x).top(0.0).w(1).h(22).bg(guide_color))
                        .children(|_| {});
                }
            });
    }
}

fn parent_dir_for_row(rel_path: &Path, is_dir: bool) -> PathBuf {
    if is_dir {
        rel_path.to_path_buf()
    } else {
        rel_path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf)
    }
}

/// Compact/UX-aware Explorer tree renderer supporting `explorer.compactFolders` segments,
/// per-segment hover underline, `Left`/`Right`/`Home`/`End` focus ring, segment-scoped context
/// menus, `list.filterMatchBackground` span highlights, and collapsed-folder match count badges.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_tree_compact(
    ui: &mut Ui<'_>,
    rows: &[rscode_workspace::CompactTreeRow],
    ux: &mut crate::explorer::compact::ExplorerUxState,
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
    // Compensate for the lower coverage of small light-on-dark label strokes.
    let fg = if theme.is_dark && theme.label.contains("2026") {
        to_cpui_color(colors.side_bar_fg).mix(Color::hex(0xFFFFFF), 0.075)
    } else {
        to_cpui_color(colors.side_bar_fg)
    };
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let focus_border = list_colors.focus_border;
    let error_fg = to_cpui_color(colors.editor_error_fg);
    let warning_fg = to_cpui_color(colors.editor_warning_fg);
    let match_bg = crate::explorer::compact::filter_match_bg(theme.is_dark);
    let filter_q = if ux.filter.open {
        ux.filter.query.trim().to_owned()
    } else {
        String::new()
    };
    let mut action = ExplorerAction::None;
    let mut next_hovered_seg: Option<(u64, usize)> = None;

    let modern_tree = crate::vsc_ui::VscPalette::current().modern_ui;
    // listColors.ts: tree.indentGuidesStroke remains visible for the active branch.
    let guide_color = Color::hex(if theme.is_dark { 0x585858 } else { 0xA9A9A9 });
    let show_indent_guides = ui.pointer().is_some_and(|(px, _)| (48.0..=348.0).contains(&px));
    let (_, blank_resp) = ui
        .container(Style::column().fill())
        .children_with_response(|ui| {
            let modern = crate::vsc_ui::VscPalette::current().modern_ui;
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                ui.column()
                    .w_fill()
                    .px(if modern { 5 } else { 0 })
                    .pt(if modern { 1 } else { 0 })
                    .children(|ui| {
                    if let Some(edit) = inline_edit.as_mut()
                        && edit.kind != InlineEditKind::Rename
                        && edit.base_dir.as_os_str().is_empty()
                    {
                        let sub = render_inline_input(ui, edit, 0);
                        if sub != ExplorerAction::None {
                            action = sub;
                        }
                    }

                    for (row_idx, row) in rows.iter().enumerate() {
                        let is_renaming = inline_edit.as_ref().is_some_and(|e| {
                            e.kind == InlineEditKind::Rename
                                && (e.target_rel == row.rel_path
                                    || row.segments.iter().any(|s| s.rel_path == e.target_rel))
                        });
                        if is_renaming && let Some(edit) = inline_edit.as_mut() {
                            let sub = render_inline_input(ui, edit, row.depth);
                            if sub != ExplorerAction::None {
                                action = sub;
                            }
                            continue;
                        }
                        let is_row_focused = ux.focused_row_idx == Some(row_idx)
                            || ux.focused_node_id == Some(row.node_id);
                        let has_other_focus =
                            ux.focused_node_id.is_some_and(|fid| fid != row.node_id);
                        let is_selected = !row.is_dir
                            && !has_other_focus
                            && active_path == Some(row.rel_path.as_path());
                        let row_paint = if ux.filter.open
                            && (is_row_focused || is_selected)
                            && crate::focus_zone::context_menu_target().is_none()
                        {
                            crate::focus_zone::RowPaintStyle::InactiveSelected
                        } else {
                            crate::focus_zone::row_paint_style(
                                crate::focus_zone::FocusZone::Explorer,
                                is_selected,
                                is_row_focused,
                                crate::focus_zone::ContextMenuTarget::ExplorerRow(row.node_id),
                            )
                        };
                        let (row_bg, row_border) = match row_paint {
                            crate::focus_zone::RowPaintStyle::ActiveSelected => (
                                list_colors.active_selection_bg,
                                if is_row_focused && !theme.is_dark && theme.label.contains("2026") {
                                    // 2026-light.json inherits list.focusAndSelectionOutline from light_modern.json.
                                    Color::hex(0x005FB8)
                                } else if is_row_focused {
                                    list_colors.focus_border
                                } else {
                                    transparent()
                                },
                            ),
                            crate::focus_zone::RowPaintStyle::InactiveSelected => {
                                (list_colors.inactive_selection_bg, transparent())
                            }
                            crate::focus_zone::RowPaintStyle::ContextMenuOutlineOnly => {
                                (transparent(), list_colors.focus_border)
                            }
                            crate::focus_zone::RowPaintStyle::None => (transparent(), transparent()),
                        };
                        let badge = git_status_badge(row.git_status, theme);
                        let label_fg = if is_selected && modern_tree && theme.is_dark && badge.is_none() && !file_diagnostics.contains_key(&row.rel_path) {
                            Color::hex(0xEDEDED)
                        } else if row_paint == crate::focus_zone::RowPaintStyle::ActiveSelected
                            && !modern_tree
                            && theme.is_dark
                        {
                            Color::hex(0xFFFFFF)
                        } else {
                            match file_diagnostics.get(&row.rel_path).copied() {
                                Some(DiagnosticSeverity::ERROR) => error_fg,
                                Some(DiagnosticSeverity::WARNING) => warning_fg,
                                _ => badge.map_or(fg, |(_, c)| c),
                            }
                        };
                        let match_badge = if row.is_dir && !row.is_expanded && !filter_q.is_empty() {
                            ux.cached_match_badges.get(&row.rel_path).copied()
                        } else {
                            None
                        };
                        let mut seg_outcome = crate::explorer::compact::CompactLabelOutcome {
                            clicked_segment: None,
                            hovered_segment: None,
                        };
                        let (_, row_resp) = ui.key(row.node_id, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .pl(10.0)
                                    .pr(12.0)
                                    .gap(5)
                                    .rounded(list_colors.row_radius)
                                    .border(if row_border.a == 0.0 { 0 } else { 1 }, row_border)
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
                                ui.container(
                                    Style::row().w_fill().gap(0).items_center().overflow_hidden(),
                                )
                                .children(|ui| {
                                    let active_branch = active_path.is_some_and(|p| p.parent() == row.rel_path.parent());
                                    render_tree_indent_guides(ui, row.depth, guide_color, show_indent_guides || active_branch);
                                    if row.is_dir {
                                        if !icons.hides_explorer_arrows() {
                                            ui.container(Style::row().w(1));
                                            render_codicon(
                                                ui,
                                                icons,
                                                font_kinds,
                                                if row.is_expanded {
                                                    "chevron-down"
                                                } else {
                                                    "chevron-right"
                                                },
                                                if row.is_expanded { "▾" } else { "▸" },
                                                16.0,
                                                if modern_tree { muted } else { fg },
                                            );
                                        }
                                        ui.container(Style::row().w(3));
                                        let folder_name = row
                                            .segments
                                            .last()
                                            .map_or(row.name.as_str(), |s| s.name.as_str());
                                        if let Some(fi) =
                                            icons.resolve_folder_icon(folder_name, row.is_expanded)
                                        {
                                            render_resolved_icon(
                                                ui,
                                                fi,
                                                font_kinds,
                                                icon_bitmaps,
                                                14.0,
                                            );
                                        }
                                    } else {
                                        let lang = LanguageId::from_path(&row.rel_path);
                                        let fi = file_icon_for_path(icons, &row.rel_path, lang);
                                        render_resolved_icon(ui, fi, font_kinds, icon_bitmaps, 18.0);
                                    }

                                    if row.is_dir && row.segments.len() > 1 {
                                        let focused_seg = is_row_focused
                                            .then_some(ux.focused_segment_idx.min(row.segments.len() - 1));
                                        let hovered_seg = ux
                                            .hovered_segment
                                            .and_then(|(nid, idx)| (nid == row.node_id).then_some(idx));
                                        seg_outcome =
                                            crate::explorer::compact::render_compact_dir_segments(
                                                ui,
                                                row,
                                                focused_seg,
                                                hovered_seg,
                                                &filter_q,
                                                label_fg,
                                                muted,
                                                focus_border,
                                                match_bg,
                                            );
                                    } else if !filter_q.is_empty() {
                                        crate::explorer::compact::render_highlighted_label(
                                            ui, &row.name, &filter_q, label_fg, match_bg, false,
                                        );
                                    } else {
                                        ui.text(row.name.as_str())
                                            .text_size(13.25)
                                            .truncate()
                                            .text_color(label_fg);
                                    }
                                    if let Some(cnt) = match_badge {
                                        ui.container(
                                            Style::row()
                                                .min_w(16)
                                                .h(16)
                                                .px(5)
                                                .rounded(8)
                                                .bg(to_cpui_color(
                                                    colors.widget_surface.badge_background,
                                                ))
                                                .center(),
                                        )
                                        .children(|ui| {
                                            ui.text(format!("{cnt}"))
                                                .text_size(10)
                                                .font_semibold()
                                                .text_color(to_cpui_color(
                                                    colors.widget_surface.badge_foreground,
                                                ));
                                        });
                                    }
                                });
                                if match_badge.is_none() {
                                    render_git_status_decorator(
                                        ui,
                                        row.is_dir,
                                        badge,
                                        icons,
                                        font_kinds,
                                    );
                                }
                            })
                        });

                        if let Some(seg_idx) = seg_outcome.hovered_segment {
                            next_hovered_seg = Some((row.node_id, seg_idx));
                        }
                        if row_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        let target_seg = if row.is_dir && row.segments.len() > 1 {
                            seg_outcome
                                .clicked_segment
                                .or(seg_outcome.hovered_segment)
                                .and_then(|i| row.segments.get(i))
                                .or_else(|| ux.target_segment(row))
                        } else {
                            None
                        };
                        let menu_rel = target_seg.map_or(row.rel_path.as_path(), |s| s.rel_path.as_path());
                        let menu_name = target_seg.map_or(row.name.as_str(), |s| s.name.as_str());
                        workbench_tooltip_owned(
                            ui,
                            &row_resp,
                            menu_rel.display(),
                            None,
                            Side::Right,
                            keymap,
                            when_ctx,
                        );

                        if row_resp.secondary_clicked() {
                            crate::focus_zone::lock_context_menu_target(
                                crate::focus_zone::FocusZone::Explorer,
                                crate::focus_zone::ContextMenuTarget::ExplorerRow(row.node_id),
                            );
                        }
                        if row_resp.double_clicked() && !row.is_dir {
                            ux.focused_row_idx = Some(row_idx);
                            ux.focused_node_id = Some(row.node_id);
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                            action = ExplorerAction::OpenFile {
                                rel_path: row.rel_path.clone(),
                                preview: false,
                            };
                        } else if let Some(seg_idx) = seg_outcome.clicked_segment {
                            ux.focused_row_idx = Some(row_idx);
                            ux.focused_node_id = Some(row.node_id);
                            ux.focused_segment_idx = seg_idx;
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                            action = ExplorerAction::ToggleDir {
                                node_id: row.segments[seg_idx].node_id,
                            };
                        } else if row_resp.clicked() {
                            ux.focused_row_idx = Some(row_idx);
                            ux.focused_node_id = Some(row.node_id);
                            ux.focused_segment_idx = row.segments.len().saturating_sub(1);
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                            if row.is_dir {
                                action = ExplorerAction::ToggleDir {
                                    node_id: row.node_id,
                                };
                            } else {
                                action = ExplorerAction::OpenFile {
                                    rel_path: row.rel_path.clone(),
                                    preview: true,
                                };
                            }
                        }

                        let cmd = render_explorer_row_menu(
                            ui,
                            &row_resp,
                            row.is_dir,
                            false,
                            false,
                            keymap,
                            when_ctx,
                            extensions,
                        );
                        if let Some(mapped) = map_explorer_menu_command(cmd, menu_rel, menu_name, row.is_dir) {
                            action = mapped;
                        }

                        if row.is_dir
                            && let Some(edit) = inline_edit.as_mut()
                            && edit.kind != InlineEditKind::Rename
                            && (edit.base_dir == row.rel_path
                                || row.segments.iter().any(|s| s.rel_path == edit.base_dir))
                        {
                            let sub = render_inline_input(ui, edit, row.depth + 1);
                            if sub != ExplorerAction::None {
                                action = sub;
                            }
                        }
                    }
                });
            });
        });

    ux.hovered_segment = next_hovered_seg;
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

fn render_inline_input(
    ui: &mut Ui<'_>,
    edit: &mut ExplorerInlineEdit,
    depth: u16,
) -> ExplorerAction {
    let indent = 6.0 + f32::from(depth) * 14.0;
    let placeholder = match edit.kind {
        InlineEditKind::NewFile => "New file name...",
        InlineEditKind::NewFolder => "New folder name...",
        InlineEditKind::Rename => "Rename...",
    };
    let mut act = ExplorerAction::None;
    ui.container(Style::row().w_fill().h(24).pl(indent).pr(4).items_center())
        .children(|ui| {
            let autofocus = edit.autofocus_pending;
            edit.autofocus_pending = false;
            let resp = crate::vsc_ui::VscTextInput::show_sized(
                ui,
                &mut edit.input,
                placeholder,
                0.0,
                22.0,
                autofocus,
            )
            .response;
            edit.focused = resp.focused();
            if resp.focused() {
                if ui.take_key(Key::Enter) {
                    act = ExplorerAction::SubmitInline;
                } else if ui.take_key(Key::Escape) {
                    act = ExplorerAction::CancelInline;
                }
            }
        });
    act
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
            (transparent(), list_colors.focus_border)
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
                .pr(12.0)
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
                    render_tree_indent_guides(ui, depth, muted.alpha(0.24), false);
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
                                muted,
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

fn map_explorer_menu_command(
    cmd: ExplorerMenuCommand,
    rel_path: &Path,
    name: &str,
    is_dir: bool,
) -> Option<ExplorerAction> {
    match cmd {
        ExplorerMenuCommand::None => None,
        ExplorerMenuCommand::ExtensionCommand(id) => Some(ExplorerAction::ExtensionCommand(id)),
        ExplorerMenuCommand::Command(id) => match id.as_str() {
            "explorer.openToSide" => Some(ExplorerAction::OpenToSide {
                rel_path: rel_path.to_path_buf(),
            }),
            "explorer.newFile" => Some(ExplorerAction::BeginCreateFile {
                parent_dir: parent_dir_for_row(rel_path, is_dir),
            }),
            "explorer.newFolder" => Some(ExplorerAction::BeginCreateFolder {
                parent_dir: parent_dir_for_row(rel_path, is_dir),
            }),
            "revealFileInOS" => Some(ExplorerAction::RevealInFileManager {
                rel_path: rel_path.to_path_buf(),
            }),
            "openInTerminal" => Some(ExplorerAction::OpenInTerminal {
                rel_path: rel_path.to_path_buf(),
            }),
            "renameFile" => Some(ExplorerAction::BeginRename {
                rel_path: rel_path.to_path_buf(),
                current_name: name.to_owned(),
            }),
            "copyRelativeFilePath" => Some(ExplorerAction::CopyRelativePath {
                rel_path: rel_path.to_path_buf(),
            }),
            "moveFileToTrash" | "deleteFile" => Some(ExplorerAction::MoveToTrash {
                rel_path: rel_path.to_path_buf(),
            }),
            _ => None,
        },
    }
}
