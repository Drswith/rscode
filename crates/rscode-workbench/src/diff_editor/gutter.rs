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
    resp: &cpui::Response,
    state: &DiffTabState,
    entry: &BufferEntry,
    ctx: &GroupRenderCtx<'_>,
    events: &mut crate::group_view::GroupEvents,
) -> DiffHeaderAction {
    let rect = resp.rect();
    let width = rect.w - DIFF_OVERVIEW_W;
    let left = state.left_width(width);
    let hovered_left = ui.pointer().filter(|_| resp.hovered() && !resp.secondary_clicked())
        .and_then(|(x, _)| state.sash_at(x - rect.x, width))
        .map(|edge| edge == left);
    let now = ui.elapsed();
    let dragging = resp.pressed() && state.sash_drag.is_some();
    // Track the handle rather than its moving x coordinate during a drag.
    let highlight = ui.local_mut(("diff-sash", resp.id(), state.id), || None, |last| {
        if !dragging && last.map(|(side, _)| side) != hovered_left {
            *last = hovered_left.map(|side| (side, now));
        }
        *last
    });
    if let Some((on_left, since)) = highlight
        && (resp.pressed() || crate::sash::hover_ready(ui, since))
    {
        let accent = to_cpui_color(ctx.theme.colors.widget_surface.sash_hover_border);
        let span = crate::sash::split_hit_range(if on_left { left } else { left + DIFF_CENTER_STRIP_W });
        ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL).pointer_events_none().paint(|p| {
            p.rect(Rect::new(span.start, 0., span.end - span.start, rect.h), accent);
        });
    }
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
    let hint = ui.pointer()
        .filter(|_| resp.hovered() && !resp.secondary_clicked()
            && crate::vsc_ui::floating_menu::active_menu_rect().is_none())
        .and_then(|(x, y)| state.breakpoint_margin(x - rect.x, y - rect.y, entry.buffer.rope(), line));
    if let Some(hit) = hint.filter(|hit| hit.glyph) {
        ui.set_cursor(CursorIcon::Pointer);
        if ui.input().pressed {
            events.diff_breakpoint = Some((state.id, hit.line));
        }
    }
    let points = ctx.debug.breakpoints_for_path(&state.rel_path);
    if points.is_some() || hint.is_some() {
        let color = to_cpui_color(ctx.theme.colors.debug_breakpoint_fg);
        let first = ((state.scroll_y - DIFF_PAD_TOP) / line).floor() as usize;
        let visible = (rect.h / line).ceil() as usize + 1;
        let right = left + DIFF_CENTER_STRIP_W;
        // The 16px debug-hint Codicon has an 8px disc, centred inside the pane border.
        let size = 8.0;
        let inset = ((line - size) * 0.5 + crate::vsc_ui::STROKE_THICKNESS).min(line - size);
        ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL).pointer_events_none().paint(|p| {
            for (i, row) in state.aligned.rows.iter().enumerate().skip(first).take(visible) {
                let Some(n) = row.right_line.map(|n| n + 1) else { continue };
                let set = points.is_some_and(|lines| lines.contains(&n));
                let y = DIFF_PAD_TOP + (i as f32 + 0.5) * line - state.scroll_y;
                for (on_right, x) in [(false, 0.), (true, right)] {
                    if !on_right && row.left_line.is_none() { continue; }
                    if set || hint.is_some_and(|hit| hit.line == n && hit.on_right == on_right) {
                        let dot = Rect::new(x + inset, y - size * 0.5, size, size);
                        p.rounded(dot, size * 0.5, if set { color } else { color.alpha(0.4) });
                    }
                }
            }
        });
    }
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
