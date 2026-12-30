//! Explorer workspace header hover 4-button toolbar (`ADR-0008` Decision C / `DRS-343`):
//! `new-file`, `new-folder`, `refresh`, `collapse-all`.

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_theme::{VsCodeIconTheme, WorkbenchColors};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::VscPalette;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Action emitted by the Explorer `Folders` workspace header hover toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplorerHeaderToolbarAction {
    /// No button clicked this frame.
    None,
    /// `codicon-new-file`: start inline file creation at workspace root.
    NewFile,
    /// `codicon-new-folder`: start inline folder creation at workspace root.
    NewFolder,
    /// `codicon-refresh`: rescan workspace directory tree and refresh SCM.
    Refresh,
    /// `codicon-collapse-all`: collapse all expanded directories in Explorer.
    CollapseAll,
}

/// Renders the 4 Explorer root header action icons (`new-file`, `new-folder`, `refresh`,
/// `collapse-all`) with hover fill, `MouseDown` pressed fill (`toolbar.activeBackground`), and
/// warm `1px` `VscHoverTooltip`. Zero heap allocations on steady frames.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_header_toolbar(
    ui: &mut Ui<'_>,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> ExplorerHeaderToolbarAction {
    let pal = VscPalette::current();
    let fg = to_cpui_color(colors.icon_fg);
    let hover_bg = pal.toolbar_hover_bg;
    let active_bg = pal.toolbar_active_bg;
    let mut act = ExplorerHeaderToolbarAction::None;

    let specs: [(&str, &str, &str, CommandId, ExplorerHeaderToolbarAction); 4] = [
        (
            "new-file",
            "+",
            "New File...",
            CommandId::EXPLORER_NEW_FILE,
            ExplorerHeaderToolbarAction::NewFile,
        ),
        (
            "new-folder",
            "⊕",
            "New Folder...",
            CommandId::EXPLORER_NEW_FOLDER,
            ExplorerHeaderToolbarAction::NewFolder,
        ),
        (
            "refresh",
            "↻",
            "Refresh Explorer",
            CommandId("workbench.files.action.refreshFilesExplorer"),
            ExplorerHeaderToolbarAction::Refresh,
        ),
        (
            "collapse-all",
            "⊟",
            "Collapse Folders in Explorer",
            CommandId("workbench.files.action.collapseExplorerFolders"),
            ExplorerHeaderToolbarAction::CollapseAll,
        ),
    ];

    let toolbar = crate::vsc_ui::action::Toolbar::new(
        ui, "explorer.title", specs.map(|(_, _, _, cmd, _)| cmd.0),
    )
    .with_titles(specs.map(|s| s.2))
    .with_overflow();

    let right_pad = if pal.modern_ui {
        if pal.is_dark { 0.0 } else { 2.0 }
    } else {
        4.0
    };
    let top_pad = if pal.modern_ui && !pal.is_dark {
        1.0
    } else {
        0.0
    };
    ui.row().pr(right_pad).pt(top_pad).gap(4.0).items_center().children(|ui| {
        let button = |ui: &mut Ui<'_>, idx: usize, icon: &str, fallback: &str, tip: &str, cmd| {
            let pressed_now = ui.input().pressed || ui.input().down;
            let (_, btn_r) = ui.key(910_000 + idx as u64, |ui| {
                ui.container(
                    Style::row()
                        .size(20.0, 20.0)
                        .rounded(4.0)
                        .center()
                        .bg(transparent()),
                )
                .hover(|s| s.bg(if pressed_now { active_bg } else { hover_bg }))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, fg);
                })
            });
            if btn_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(ui, &btn_r, tip, cmd, Side::Bottom, keymap, when_ctx);
            btn_r
        };
        let mut hidden = false;
        for (idx, (icon, fallback, tip, cmd, emit)) in specs.into_iter().enumerate() {
            if !toolbar.visible(idx) {
                hidden = true;
                continue;
            }
            let resp = button(ui, idx, icon, fallback, tip, Some(cmd));
            if toolbar.attach(ui, &resp, idx) {
                act = emit;
            }
        }
        if hidden {
            let more = button(ui, specs.len(), "ellipsis", "⋯", "More Actions...", None);
            if let Some(command) = toolbar.hidden_menu(ui, &more)
                && let Some((.., emit)) = specs.into_iter().find(|(_, _, _, cmd, _)| cmd.0 == command)
            {
                act = emit;
            }
        }
    });

    act
}
