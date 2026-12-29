//! Project the visible xterm cells through the same blur as the editor.
use super::super::metrics::text_width;
use super::{STROKE_THICKNESS, sample_span};
use cpui::{Font, Ui};
use rscode_terminal::TermCellFlags;
use rscode_theme::Rgba8;

use crate::{
    WorkbenchApp,
    terminal_panel::{
        MAX_TERMINAL_TABS_WIDTH, MIN_TERMINAL_TABS_WIDTH, TERMINAL_PAD_X, TERMINAL_PAD_Y,
    },
};

pub(super) fn sample(
    app: &WorkbenchApp,
    ui: &Ui<'_>,
    mut add: impl FnMut(f32, f32, f32, Rgba8, Rgba8),
) {
    if app.view_containers.active_panel != crate::view_containers::ViewContainerId::Terminal {
        return;
    }
    let Some(panel) = app.last_layout.panel_rect else {
        return;
    };
    let c = &app.colors;
    let body = ui
        .font_system()
        .metrics(crate::vsc_ui::system_font::system_font())
        .x_height;
    // part.css, padding.css and dropdown.css. Walk the action bar from the trailing inset.
    let mid = panel.y + STROKE_THICKNESS + app.shell_metrics.panel_header_height() / 2.;
    let mut right = panel.right() - STROKE_THICKNESS - 4.;
    // Close, maximize, separator, more, trash, split, dropdown and new terminal.
    for (width, icon, gap) in [
        (22., 16., 4.),
        (22., 16., 4.),
        (9., 1., 4.),
        (22., 16., 4.),
        (22., 16., 4.),
        (22., 16., 4.),
        (16., 12., 0.),
        (19., 16., 4.),
    ] {
        let x = right - width / 2.;
        if x < panel.x {
            break;
        }
        add(x, mid, icon * body * 0.5, c.icon_fg, c.connected_tabs_bg);
        right -= width + gap;
    }
    if let [session] = app.terminals.as_slice() {
        let title = ui
            .font_system()
            .measure(Font::new(app.font_kinds.system, 11.), &session.title);
        let width = (16. + 4. + title + 3.).min(160.);
        sample_span((right - width).max(panel.x), right, |x, span| {
            add(
                x,
                mid,
                span * body * 0.5,
                c.panel_title_active_fg,
                c.connected_tabs_bg,
            );
        });
    }
    if app.terminal_tabs_visible() {
        // terminal.css:305–309, modernUI/padding.css:42–46,71–75 and tabs.css:1225–1228.
        let width = app
            .terminal_tabs_width
            .clamp(MIN_TERMINAL_TABS_WIDTH, MAX_TERMINAL_TABS_WIDTH);
        let inset = if app.shell_metrics.mode == crate::ShellMode::ModernCompact {
            2.
        } else {
            4.
        };
        let on_left = app.terminal_settings.tabs_location
            == crate::settings::runtime::TerminalTabsLocation::Left;
        let left = if on_left {
            panel.x + STROKE_THICKNESS
        } else {
            panel.right() - STROKE_THICKNESS - width
        };
        let start = left + inset;
        let end = left + width - inset;
        // terminalTabsList.ts:58,345–387. Split siblings appear together, in pane order.
        const ROW: f32 = 22.;
        const PADDING: f32 = 8.;
        const ICON: f32 = 16.;
        let space = text_width(ui, " ");
        let mut y =
            panel.y + app.shell_metrics.panel_header_height() + STROKE_THICKNESS + 4. + ROW / 2.;
        let sessions = app
            .terminal_split_groups()
            .iter()
            .flat_map(|g| &g.session_ids)
            .filter_map(|id| app.terminals.iter().position(|s| s.id == *id));
        for idx in sessions {
            if y >= panel.bottom() {
                break;
            }
            let session = &app.terminals[idx];
            // listWidget.ts:980–985 leaves the inactive selection under the menu.
            let selected = idx == app.active_terminal_idx;
            let (fg, bg) = if selected {
                (
                    c.list_inactive_selection_fg,
                    c.list_inactive_selection_bg.composite_over(c.panel_bg),
                )
            } else {
                (c.foreground, c.panel_bg)
            };
            if selected {
                sample_span(start, end, |x, span| {
                    add(x, y, span * ROW, c.list_inactive_selection_bg, c.panel_bg);
                });
            }
            let mut x = start + PADDING;
            if let Some(cue) = app.terminal_split.connector_for_session(session.id) {
                let cue_width = text_width(ui, cue);
                add(
                    x + cue_width / 2.,
                    y,
                    cue_width * body * 0.5,
                    c.icon_fg,
                    c.panel_bg,
                );
                x += cue_width + space;
            }
            add(
                x + ICON / 2.,
                y,
                ICON * body * 0.5,
                if selected { fg } else { c.icon_fg },
                bg,
            );
            x += ICON + space;
            let right = (x + text_width(ui, &session.title)).min(end - PADDING);
            sample_span(x, right, |x, span| {
                add(x, y, span * body * 0.5, fg, bg);
            });
            y += ROW;
        }
    }
    for slot in 0..app.last_terminal_pane_count() {
        let Some(snap) = app.terminal_pane_snapshot(slot) else {
            continue;
        };
        let Some(session) = app.terminals.get(snap.session_index) else {
            continue;
        };
        // terminal.css:185–189. The divider precedes the pane, outside its xterm gutter.
        if slot > 0
            && let Some(raw) = app.terminal_split.pane_snapshots[slot]
        {
            let pane = raw.last_rect;
            sample_span(pane.y, pane.bottom(), |y, span| {
                add(
                    pane.x - STROKE_THICKNESS / 2.,
                    y,
                    span * STROKE_THICKNESS,
                    c.panel_border,
                    c.panel_bg,
                );
            });
        }
        // terminalConfigurationService.ts:245–250 and terminal_panel/paint.rs:199–207.
        let rect = snap.last_rect;
        let metrics = ui
            .font_system()
            .metrics(Font::mono(snap.font_size.clamp(6., 100.)));
        let scale = ui.scale_factor();
        let width = ((metrics.cell * scale).floor() / scale).max(4.);
        let height = snap.line_height.max(8.);
        for row in 0..session.rows {
            let y = rect.y + TERMINAL_PAD_Y + (f32::from(row) + 0.5) * height;
            if y >= rect.bottom() {
                break;
            }
            for (col, cell) in session.display_row(row).iter().enumerate() {
                if cell.ch.is_whitespace()
                    || cell.ch == '\0'
                    || cell.flags.contains(TermCellFlags::WIDE_SPACER)
                {
                    continue;
                }
                let span = if cell.flags.contains(TermCellFlags::WIDE_CHAR) {
                    2. * width
                } else {
                    width
                };
                let x = rect.x + TERMINAL_PAD_X + col as f32 * width + span / 2.;
                if x >= rect.right() {
                    break;
                }
                add(x, y, span * metrics.x_height * 0.5, cell.fg, cell.bg);
            }
        }
    }
}
