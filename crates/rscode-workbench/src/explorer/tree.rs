//! Explorer virtual tree rendering, Git status decorations, context menu, and inline rename/create.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{Color, CursorIcon, Key, Side, Style, Ui};
use lsp_types::DiagnosticSeverity;
use rscode_syntax::LanguageId;
use rscode_theme::{IconThemeProvider, Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_vsix::MenuLocation;
use rscode_workspace::{CommandId, FlatTreeRow, GitFileStatus, KeychordMachine, WhenContext};

use crate::editor_groups::ExplorerNode;
use crate::extensions::ExtensionsState;
use crate::menus::builders::render_explorer_blank_menu;
use crate::menus::ext_menus::append_ext_menu_section;
use crate::menus::{ExplorerBlankAction, vsc_menu_item_for_cmd};
use crate::vsc_ui::vsc_context_menu;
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

fn git_status_badge(status: GitFileStatus, is_dark: bool) -> Option<(&'static str, Color)> {
    match status {
        GitFileStatus::Clean | GitFileStatus::Ignored => None,
        GitFileStatus::Modified => Some((
            "M",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xE2C08D)
            } else {
                Rgba8::rgb(0x895503)
            }),
        )),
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

fn parent_dir_for_row(rel_path: &Path, is_dir: bool) -> PathBuf {
    if is_dir {
        rel_path.to_path_buf()
    } else {
        rel_path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf)
    }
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
    let selected_bg = to_cpui_color(colors.list_active_selection_bg);
    let error_fg = to_cpui_color(colors.editor_error_fg);
    let warning_fg = to_cpui_color(colors.editor_warning_fg);
    let mut action = ExplorerAction::None;

    let (_, blank_resp) = ui
        .container(Style::column().fill())
        .children_with_response(|ui| {
            ui.scroll().fill().children(|ui| {
        ui.column().w_fill().children(|ui| {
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
                        selected_bg,
                        error_fg,
                        warning_fg,
                        theme.is_dark,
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
                        selected_bg,
                        error_fg,
                        warning_fg,
                        theme.is_dark,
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
    let indent = 10.0 + f32::from(depth) * 14.0;
    let placeholder = match edit.kind {
        InlineEditKind::NewFile => "New file name...",
        InlineEditKind::NewFolder => "New folder name...",
        InlineEditKind::Rename => "Rename...",
    };
    let mut act = ExplorerAction::None;
    ui.container(Style::row().w_fill().h(24).pl(indent).pr(8).items_center())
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
    selected_bg: Color,
    error_fg: Color,
    warning_fg: Color,
    is_dark: bool,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let is_selected = !is_dir && active_path == Some(rel_path);
    let indent = 10.0 + f32::from(depth) * 14.0;
    let badge = git_status_badge(git_status, is_dark);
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
                .pl(if depth == 0 { indent } else { 10.0 })
                .pr(8)
                .gap(5)
                .items_center()
                .justify_between()
                .overflow_hidden()
                .bg(if is_selected {
                    selected_bg
                } else {
                    transparent()
                }),
        )
        .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().gap(5).items_center().overflow_hidden())
                .children(|ui| {
                    for _ in 0..depth {
                        ui.container(Style::row().w(9).h(22).items_center())
                            .children(|ui| {
                                ui.container(Style::row().w(1).h(22).bg(muted.alpha(0.18)))
                                    .children(|_| {});
                            });
                    }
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
            if let Some((letter, color)) = badge {
                ui.text(letter)
                    .text_size(11)
                    .font_semibold()
                    .text_color(color);
            }
        })
    });

    if row_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip_owned(ui, &row_resp, rel_path.display(), None, Side::Right, keymap, when_ctx);

    let mut action = ExplorerAction::None;
    if row_resp.double_clicked() && !is_dir {
        action = ExplorerAction::OpenFile {
            rel_path: rel_path.to_path_buf(),
            preview: false,
        };
    } else if row_resp.clicked() {
        if is_dir {
            action = ExplorerAction::ToggleDir { node_id };
        } else {
            action = ExplorerAction::OpenFile {
                rel_path: rel_path.to_path_buf(),
                preview: true,
            };
        }
    }

    let mut routes: Vec<(usize, ExplorerAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, &row_resp, |menu| {
        if !is_dir {
            routes.push((
                menu.item("Open to the Side").id(),
                ExplorerAction::OpenToSide {
                    rel_path: rel_path.to_path_buf(),
                },
            ));
            menu.separator();
        }
        routes.push((
            vsc_menu_item_for_cmd(menu, "New File...", Some(CommandId::EXPLORER_NEW_FILE), keymap, when_ctx, true),
            ExplorerAction::BeginCreateFile {
                parent_dir: parent_dir_for_row(rel_path, is_dir),
            },
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, "New Folder...", Some(CommandId::EXPLORER_NEW_FOLDER), keymap, when_ctx, true),
            ExplorerAction::BeginCreateFolder {
                parent_dir: parent_dir_for_row(rel_path, is_dir),
            },
        ));
        routes.push((
            menu.item("Reveal in File Manager").id(),
            ExplorerAction::RevealInFileManager {
                rel_path: rel_path.to_path_buf(),
            },
        ));
        routes.push((
            menu.item("Open in Integrated Terminal").id(),
            ExplorerAction::OpenInTerminal {
                rel_path: rel_path.to_path_buf(),
            },
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, nls.lookup_plain(crate::nls::keys::EXPLORER_RENAME), Some(CommandId::RENAME_FILE), keymap, when_ctx, true),
            ExplorerAction::BeginRename {
                rel_path: rel_path.to_path_buf(),
                current_name: name.to_owned(),
            },
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, nls.lookup_plain(crate::nls::keys::EXPLORER_COPY_REL_PATH), Some(CommandId::COPY_RELATIVE_FILE_PATH), keymap, when_ctx, true),
            ExplorerAction::CopyRelativePath {
                rel_path: rel_path.to_path_buf(),
            },
        ));
        menu.separator();
        routes.push((
            menu.item("Move to Trash").danger().id(),
            ExplorerAction::MoveToTrash {
                rel_path: rel_path.to_path_buf(),
            },
        ));
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::ExplorerContext, when_ctx) {
            routes.push((id, ExplorerAction::ExtensionCommand(cmd)));
        }
    });
    if let Some(target_id) = chosen
        && let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == target_id)
    {
        action = act;
    }

    action
}
