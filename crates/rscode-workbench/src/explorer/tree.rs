//! Explorer virtual tree rendering, Git status decorations, context menu, and inline rename/create.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/files/browser/explorerViewlet.ts`.

mod compact;
mod flat;

pub use compact::render_explorer_tree_compact;
pub use flat::render_explorer_tree;

use std::path::{Path, PathBuf};

use cpui::{Color, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::GitFileStatus;

use crate::menus::builders::ExplorerMenuCommand;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

// style.css:200-215, workbench.contribution.ts:764-774. At macOS 1x SF Regular,
// fit CoreText contrast to cpui grayscale across complete Explorer label boxes
// (sum(actual * reference) / sum(actual²), measured relative to the surface).
fn label_contrast(ink: Color, surface: Color) -> Color {
    let channel = |fg: f32, bg: f32| (bg - (bg - fg) * 1.035).clamp(0.0, 1.0);
    Color {
        r: channel(ink.r, surface.r),
        g: channel(ink.g, surface.g),
        b: channel(ink.b, surface.b),
        ..ink
    }
}

#[test]
fn label_contrast_preserves_opacity_and_surface() {
    let theme = rscode_theme::WorkbenchColors::light_modern();
    let bg = to_cpui_color(theme.side_bar_bg);
    let ink = to_cpui_color(theme.side_bar_fg).alpha(0.5);
    let adjusted = label_contrast(ink, bg);
    assert_eq!(adjusted.a, ink.a);
    assert!(adjusted.r < ink.r && adjusted.r >= 0.0);
    assert_eq!(label_contrast(bg, bg), bg);
}

// style.css:12,59 and tree.css:57-60 — inherit the workbench face, clip overflow.
pub(super) fn render_name(ui: &mut Ui<'_>, name: &str, fg: Color) {
    let font = crate::layout::sidebar_font(ui, fg);
    let fg = if cfg!(target_os = "macos") && ui.scale_factor() == 1.0
        && font.kind != cpui::FontKind::Ui && font.weight == cpui::FontWeight::NORMAL
    {
        label_contrast(fg, crate::vsc_ui::VscPalette::current().surface_bg)
    } else {
        fg
    };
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
        ui.container(Style::row().w(step_w).h(22).items_center())
            .children(|ui| {
                if active || hovered {
                    // listColors.ts derives tree.inactiveIndentGuidesStroke at 40% opacity.
                    let color = if active { guide_color } else { guide_color.alpha(guide_color.a * 0.4) };
                    ui.container(Style::row().absolute().left(guide_x).top(0.0).w(1).h(22).bg(color))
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
