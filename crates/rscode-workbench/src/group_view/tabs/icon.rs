use cpui::{Color, Style, Ui};
use rscode_workspace::GitFileStatus;

use super::{EditorTab, GroupRenderCtx, TabKind};
use crate::{file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color};

pub(super) fn git_status(ctx: &GroupRenderCtx<'_>, tab: &EditorTab) -> GitFileStatus {
    if matches!(tab.kind, TabKind::Terminal { .. }) {
        return GitFileStatus::Clean;
    }
    ctx.workspace_index
        .map_or(GitFileStatus::Clean, |ix| ix.git_status_for(&tab.rel_path))
}

pub(super) fn render(
    ui: &mut Ui<'_>,
    ctx: &GroupRenderCtx<'_>,
    tab: &EditorTab,
    ink: Color,
    size: f32,
) {
    if let TabKind::Terminal { session_id } = tab.kind {
        let state = ctx.terminal.state;
        let glyph = state.terminal_icon(session_id).unwrap_or("terminal");
        let color = state
            .terminal_color(session_id)
            .and_then(|index| ctx.theme.colors.terminal_ansi.get(index))
            .map_or(ink, |&rgb| to_cpui_color(rgb));
        ui.container(Style::row().w(size).center()).children(|ui| {
            render_codicon(ui, ctx.icons, ctx.font_kinds, glyph, ">_", 16.0, color);
        });
    } else {
        let icon = file_icon_for_path(ctx.icons, &tab.rel_path, tab.language);
        render_resolved_icon(ui, icon, ctx.font_kinds, ctx.icon_bitmaps, size);
    }
}
