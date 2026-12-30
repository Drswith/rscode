//! Side-by-side working-tree actions from diffEditor/features/gutterFeature.ts.
use cpui::{CursorIcon, Rect, Side, Style, Ui};
use rscode_core::DiffHunk;

use super::{
    DIFF_CENTER_STRIP_W, DIFF_OVERVIEW_W, DIFF_PAD_TOP, DiffHeaderAction, DiffTabState,
};
use crate::group_view::GroupRenderCtx;
use crate::vsc_ui::{VscHoverTooltip, VscPalette, action::Toolbar};
use crate::{BufferEntry, render_codicon, to_cpui_color};

// diffEditor/style.css:519–529 gives a 16px glyph 1px vertical and 2px horizontal padding.
const WIDTH: f32 = 20.;
const HEIGHT: f32 = 18.;
const BUTTONS: [(&str, &str, &str, &str); 2] = [
    ("diffEditor.revert", "Revert Block", "arrow-right", "→"),
    ("git.diff.stageHunk", "Stage Block", "plus", "+"),
];

pub(crate) fn render(
    ui: &mut Ui<'_>,
    rect: Rect,
    state: &DiffTabState,
    entry: &BufferEntry,
    ctx: &GroupRenderCtx<'_>,
) -> DiffHeaderAction {
    let left = state.left_width(rect.w - DIFF_OVERVIEW_W);
    if left <= 0.
        || rect.h <= 0.
        || entry.external_conflict.is_some()
        || state.computed_left_version != state.left_version
        || state.computed_right_version != entry.buffer.version()
    {
        return DiffHeaderAction::None;
    }
    let line = ctx
        .lang_settings
        .get(&entry.language)
        .unwrap_or(ctx.default_settings)
        .render
        .line_height
        .max(8.);
    let top = |h: &DiffHunk| DIFF_PAD_TOP + h.first_row as f32 * line - state.scroll_y;
    let height = |h: &DiffHunk| h.old_count.max(h.new_count) as f32 * line;
    let hunks = &state.aligned.hunks;
    let start = hunks.partition_point(|h| top(h) + height(h) <= 0.);
    let hovered = ui.pointer().is_some_and(|(x, y)| {
        Rect::new(rect.x + left, rect.y, DIFF_CENTER_STRIP_W, rect.h).contains(x, y)
    });
    let caret = entry
        .buffer
        .rope()
        .char_to_line(entry.buffer.selections().primary().head) as u32;
    let toolbar =
        Toolbar::new(ui, "diff.hunk", BUTTONS.map(|b| b.0)).with_titles(BUTTONS.map(|b| b.1));
    let size = (0..BUTTONS.len()).filter(|&i| toolbar.visible(i)).count() as f32 * HEIGHT;
    let pal = VscPalette::current();
    let bg = to_cpui_color(ctx.theme.colors.list_inactive_selection_bg);
    let fg = to_cpui_color(ctx.theme.colors.editor_fg);
    let mut action = DiffHeaderAction::None;
    for h in hunks[start..].iter().take_while(|h| top(h) < rect.h) {
        let show = hovered || (h.new_start..h.new_start + h.new_count).contains(&caret);
        let mut y = top(h) + (height(h) - size) / 2.;
        // Keep long blocks' controls inside the viewport without crossing into another block.
        if height(h) > 3. * size && rect.h >= 3. * size {
            y = y
                .clamp(size, rect.h - 2. * size)
                .clamp(top(h) + size, top(h) + height(h) - 2. * size);
        }
        let x = left + (DIFF_CENTER_STRIP_W - 1. - WIDTH) / 2.;
        let style = Style::column()
            .absolute()
            .left(x)
            .top(y)
            .size(WIDTH, size)
            .rounded(4);
        ui.key(
            (
                state.id,
                state.left_version,
                entry.buffer.version(),
                h.index,
            ),
            |ui| {
                ui.container(if show { style.bg(bg) } else { style })
                    .children(|ui| {
                        for (i, (_, title, icon, fallback)) in BUTTONS.into_iter().enumerate() {
                            if !toolbar.visible(i) {
                                continue;
                            }
                            let (_, resp) = ui
                                .container(Style::row().size(WIDTH, HEIGHT).center())
                                .hover(|s| s.bg(pal.toolbar_hover_bg))
                                .active(|s| s.bg(pal.toolbar_active_bg))
                                .children_with_response(|ui| {
                                    if show {
                                        render_codicon(
                                            ui,
                                            ctx.icons,
                                            ctx.font_kinds,
                                            icon,
                                            fallback,
                                            16.,
                                            fg,
                                        );
                                    }
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            VscHoverTooltip::show_attached(
                                ui,
                                &resp,
                                title,
                                None::<&str>,
                                Side::Right,
                            );
                            if toolbar.attach_enabled(ui, &resp, i, show) {
                                action = if i == 0 {
                                    DiffHeaderAction::RevertHunk(h.index)
                                } else {
                                    DiffHeaderAction::StageHunk(h.index)
                                };
                            }
                        }
                    });
            },
        );
    }
    action
}
