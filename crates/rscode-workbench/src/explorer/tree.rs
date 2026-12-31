//! Explorer virtual tree rendering, Git status decorations, context menu, and inline rename/create.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/files/browser/explorerViewlet.ts`.

mod compact;
mod flat;

use crate::explorer::row::ROW_HEIGHT;
pub(crate) use compact::render_with_resources;
pub use flat::render_explorer_tree;

use std::path::{Path, PathBuf};

use cpui::{Color, Key, Rect, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{IconThemeProvider, Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::GitFileStatus;

use crate::menus::builders::ExplorerMenuCommand;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon_slot,
    to_cpui_color,
};

/// Fixed horizontal width of an Explorer twistie or file/folder icon column (matches `tree.css`
/// `16px` icon + `4px` right pad and existing `fw_01` Seti baseline).
pub(super) const EXPLORER_ICON_SLOT_W: f32 = 20.0;

/// Recorded Explorer row icon/label layout geometry for deterministic alignment tests.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerRowGeom {
    pub name: String,
    pub depth: u16,
    pub is_dir: bool,
    pub icon_rect: Option<Rect>,
    pub slot_rect: Rect,
}

std::thread_local! {
    static EXPLORER_GEOM_CAPTURE: std::cell::RefCell<Option<Vec<ExplorerRowGeom>>> =
        const { std::cell::RefCell::new(None) };
}

/// Enables deterministic Explorer row icon/label rect capture for the current thread.
#[doc(hidden)]
pub fn begin_explorer_geom_capture() {
    EXPLORER_GEOM_CAPTURE.with(|c| {
        *c.borrow_mut() = Some(Vec::new());
    });
}

/// Stops Explorer row geometry capture and returns the collected rows.
#[doc(hidden)]
pub fn take_explorer_geom_capture() -> Vec<ExplorerRowGeom> {
    EXPLORER_GEOM_CAPTURE.with(|c| c.borrow_mut().take().unwrap_or_default())
}

#[inline]
pub(super) fn record_explorer_geom(
    name: &str,
    depth: u16,
    is_dir: bool,
    icon_rect: Option<Rect>,
    slot_rect: Rect,
) {
    // Zero-cost / zero-alloc when capture is inactive.
    EXPLORER_GEOM_CAPTURE.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut()
            && let Some(vec) = guard.as_mut()
        {
            vec.push(ExplorerRowGeom {
                name: name.to_owned(),
                depth,
                is_dir,
                icon_rect,
                slot_rect,
            });
        }
    });
}

/// Renders the fixed-width twistie and/or file/folder icon prefix for one Explorer row so that:
/// - At any given `depth`, ALL file icon containers share identical `center_x` (`0.0px` diff).
/// - At any given `depth`, ALL folder + file labels share identical `label_x` (`0.0px` diff).
///
/// Supports Seti (no folder icons), themes with folder icons, and `hidesExplorerArrows`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_explorer_row_prefix(
    hit: &mut super::row::RowInteraction,
    ui: &mut Ui<'_>,
    is_dir: bool,
    is_expanded: bool,
    folder_name: &str,
    rel_path: &Path,
    icon_fg: Color,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    icon_size: f32,
) -> (Option<Rect>, Rect) {
    let arrows = !icons.hides_explorer_arrows();
    let folders = icons.has_folder_icons();
    let slot = Style::row().size(EXPLORER_ICON_SLOT_W, ROW_HEIGHT).pr(4).center();
    if arrows && (is_dir || folders) {
        // Classic chevrons sit one pixel farther right within the same column.
        let modern = crate::vsc_ui::VscPalette::current().modern_ui;
        let (_, twistie) = ui
            .container(slot.pl(if modern { 0 } else { 1 }))
            .children_with_response(|ui| {
                if is_dir {
                    render_codicon(
                        ui, icons, font_kinds,
                        if is_expanded { "chevron-down" } else { "chevron-right" },
                        if is_expanded { "▾" } else { "▸" },
                        16.0,
                        if is_expanded { crate::vsc_ui::diagonal_ink(icon_fg) } else { icon_fg },
                    );
                }
            });
        let rect = hit.twistie(twistie);
        if !folders {
            return (None, rect);
        }
    }
    let icon = if is_dir {
        icons.resolve_folder_icon(folder_name, is_expanded)
    } else {
        Some(file_icon_for_path(icons, rel_path, LanguageId::from_path(rel_path)))
    };
    if let Some(icon) = icon {
        let rect = render_resolved_icon_slot(
            ui, icon, font_kinds, icon_bitmaps, icon_size, slot,
        );
        let rect = hit.decoration(rect);
        (Some(rect), rect)
    } else {
        let (_, spacer) = ui.container(slot).children_with_response(|_| {});
        (None, hit.decoration(spacer))
    }
}

// style.css:12,59 and tree.css:57-60 — inherit the workbench face, clip overflow.
pub(super) fn render_name(ui: &mut Ui<'_>, name: &str, fg: Color) {
    let font = crate::layout::sidebar_font(ui, fg);
    ui.text(name)
        .font(font.kind)
        .font_weight(font.weight)
        .letter_spacing(font.letter_spacing)
        .text_size(font.size)
        .truncate()
        .text_color(fg);
}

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
    /// Choose an editor for this file.
    OpenWith(PathBuf),
    /// Select the first input or complete a file comparison.
    Compare(PathBuf, bool),
    /// Copy or cut a resource for later pasting.
    Clipboard(PathBuf, bool),
    /// Paste into the selected folder.
    Paste(PathBuf),
    /// Open the timeline for the clicked resource.
    Timeline(PathBuf, bool),
    /// Preview supported media in this folder or beside this file.
    PreviewImages(PathBuf, bool),
    /// Pick another workspace folder.
    AddFolder,
    /// Confirm removal of the selected workspace folder.
    RemoveFolder,
    /// Focus the active folder's settings.
    FolderSettings,
    /// Copy the absolute resource path without querying the filesystem.
    CopyPath {
        /// Path below the clicked workspace.
        rel_path: PathBuf,
    },
    /// Scope search to the directory that was right clicked.
    FindInFolder {
        /// Directory relative to the workspace.
        rel_path: PathBuf,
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

pub(crate) fn git_status_badge(status: GitFileStatus, theme: &ThemePackage) -> Option<(&'static str, Color)> {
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

// fontRamp.css:202-206 overrides decorationsService.ts:121 and iconlabel.css:152.
pub(super) fn decoration_margin(is_dir: bool) -> f32 {
    if crate::vsc_ui::VscPalette::current().modern_ui {
        8.0
    } else if is_dir {
        14.0
    } else {
        16.0
    }
}

/// Renders the bubbled badge from decorationsService.ts:121 for modified folders, or letter badges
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
        let size = if crate::vsc_ui::VscPalette::current().modern_ui { 11.0 } else { 14.0 };
        render_codicon(ui, icons, font_kinds, "circle-filled", "●", size, color.alpha(0.55));
    } else {
        // iconlabel.css:147-154 inherits the workbench face at semibold.
        ui.text(letter)
            .font(font_kinds.system)
            .text_size(11)
            .font_semibold()
            .text_color(color.alpha(color.a * 0.75));
    }
}

/// Renders consistent `1px` vertical tree indent guide lines centered beneath expanded chevrons.
/// Only the active branch remains visible when the pointer leaves the tree.
pub(super) fn render_tree_indent_guides(
    ui: &mut Ui<'_>, depth: u16, guide_color: Color, hovered: bool, active_depth: Option<u16>,
) {
    let step_w = 8.0;
    let guide_x = 16.0 - 10.0; // tree.css left minus row padding.
    for level in 0..depth {
        let active = Some(level) == active_depth;
        ui.container(Style::row().w(step_w).h(ROW_HEIGHT).items_center())
            .children(|ui| {
                if active || hovered {
                    // listColors.ts derives tree.inactiveIndentGuidesStroke at 40% opacity.
                    let color = if active { guide_color } else { guide_color.alpha(guide_color.a * 0.4) };
                    ui.container(Style::row().absolute().left(guide_x).top(0.0).w(1).h(ROW_HEIGHT).bg(color))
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

pub(super) fn render_inline_input(
    ui: &mut Ui<'_>,
    edit: &mut ExplorerInlineEdit,
    depth: u16,
) -> ExplorerAction {
    render_name_input(ui, edit, depth, false)
}

fn render_name_input(ui: &mut Ui<'_>, edit: &mut ExplorerInlineEdit, depth: u16, is_dir: bool) -> ExplorerAction {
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
            if autofocus && edit.kind == InlineEditKind::Rename {
                // explorerViewer.ts:1068 selects the filename up to its last non-leading dot.
                let end = edit.input.rfind('.').filter(|&dot| !is_dir && dot > 0).unwrap_or(edit.input.len());
                ui.select_text(&resp, 0..end);
            }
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

fn blank_action(action: crate::menus::ExplorerBlankAction) -> Option<ExplorerAction> {
    root_action(action, Path::new(""))
}

pub(super) fn root_action(action: crate::menus::ExplorerBlankAction, path: &Path) -> Option<ExplorerAction> {
    use crate::menus::ExplorerBlankAction as Blank;
    let id = match action {
        Blank::None => return None,
        Blank::NewFile => "explorer.newFile",
        Blank::NewFolder => "explorer.newFolder",
        Blank::OpenInTerminal => "openInTerminal",
        Blank::RevealInFileManager => "revealFileInOS",
        Blank::Command(ref id) => id,
    };
    Some(row_command(id)?(path, "", true))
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
        ExplorerMenuCommand::Command(id) => row_command(&id).map(|make| make(rel_path, name, is_dir)),
    }
}

// A single table supplies both menu availability and dispatch. Delaying path ownership until
// activation keeps the clicked row independent of keyboard selection and avoids filesystem I/O.
type RowCommand = fn(&Path, &str, bool) -> ExplorerAction;

pub(crate) fn row_command(id: &str) -> Option<RowCommand> {
    Some(match id {
        "explorer.openWith" => |p, _, _| ExplorerAction::OpenWith(p.into()),
        "selectForCompare" => |p, _, _| ExplorerAction::Compare(p.into(), false),
        "compareFiles" => |p, _, _| ExplorerAction::Compare(p.into(), true),
        "filesExplorer.cut" => |p, _, _| ExplorerAction::Clipboard(p.into(), true),
        "filesExplorer.copy" => |p, _, _| ExplorerAction::Clipboard(p.into(), false),
        "filesExplorer.paste" => |p, _, _| ExplorerAction::Paste(p.into()),
        "workbench.action.openImagesInCarousel" => |p, _, dir| ExplorerAction::PreviewImages(p.into(), dir),
        "files.openTimeline" | "filesExplorer.openTimeline" => |p, _, dir| ExplorerAction::Timeline(p.into(), dir),
        "addRootFolder" => |_, _, _| ExplorerAction::AddFolder,
        "removeRootFolder" => |_, _, _| ExplorerAction::RemoveFolder,
        "_workbench.action.openFolderSettings" => |_, _, _| ExplorerAction::FolderSettings,
        "explorer.openToSide" => |p, _, _| ExplorerAction::OpenToSide { rel_path: p.into() },
        "explorer.newFile" => |p, _, dir| ExplorerAction::BeginCreateFile {
            parent_dir: parent_dir_for_row(p, dir),
        },
        "explorer.newFolder" => |p, _, dir| ExplorerAction::BeginCreateFolder {
            parent_dir: parent_dir_for_row(p, dir),
        },
        "revealFileInOS" => |p, _, _| ExplorerAction::RevealInFileManager { rel_path: p.into() },
        "openInTerminal" => |p, _, _| ExplorerAction::OpenInTerminal { rel_path: p.into() },
        "renameFile" => |p, name, _| ExplorerAction::BeginRename {
            rel_path: p.into(),
            current_name: name.into(),
        },
        "copyRelativeFilePath" => |p, _, _| ExplorerAction::CopyRelativePath { rel_path: p.into() },
        "copyFilePath" => |p, _, _| ExplorerAction::CopyPath { rel_path: p.into() },
        "filesExplorer.findInFolder" => |p, _, dir| ExplorerAction::FindInFolder {
            rel_path: parent_dir_for_row(p, dir),
        },
        "moveFileToTrash" | "deleteFile" => |p, _, _| ExplorerAction::MoveToTrash { rel_path: p.into() },
        _ => return None,
    })
}

#[test]
fn row_routes_retain_the_clicked_path_and_require_a_handler() {
    let path = Path::new("src/file.rs");
    let route = row_command("filesExplorer.findInFolder").unwrap();
    assert!(matches!(route(path, "file.rs", false), ExplorerAction::FindInFolder { rel_path } if rel_path == Path::new("src")));
    assert!(row_command("unknown.provider.action").is_none());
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
    file_diagnostics: &std::collections::HashMap<PathBuf, lsp_types::DiagnosticSeverity>,
    inline_edit: &mut Option<ExplorerInlineEdit>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &rscode_workspace::KeychordMachine,
    when_ctx: rscode_workspace::WhenContext,
    extensions: Option<&crate::extensions::ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    render_with_resources(
        ui, rows, ux, active_path, file_diagnostics, inline_edit, theme, icons, icon_bitmaps,
        font_kinds, keymap, when_ctx, extensions, nls, None, None,
    )
}
