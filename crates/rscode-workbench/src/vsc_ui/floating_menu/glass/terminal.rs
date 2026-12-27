//! Project the visible xterm cells through the same blur as the editor.
use super::{STROKE_THICKNESS, sample_span};
use cpui::{Font, Ui};
use rscode_terminal::TermCellFlags;
use rscode_theme::Rgba8;

use crate::{
    WorkbenchApp,
    terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y},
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
        .metrics(Font::ui(super::super::metrics::FONT_SIZE))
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
        let title = ui.font_system().measure(Font::ui(12.), &session.title);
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
    if app.terminals.len() > 1 {
        // terminal.css:425–429, 484–490.
        let left = if app.terminal_settings.tabs_location
            == crate::settings::runtime::TerminalTabsLocation::Left
        {
            panel.x
        } else {
            panel.right() - app.terminal_tabs_width
        };
        let mut y =
            panel.y + app.shell_metrics.panel_header_height() + STROKE_THICKNESS + 22.0 * 0.5;
        for (idx, session) in app.terminals.iter().enumerate() {
            if y >= panel.bottom() {
                break;
            }
            // listWidget.ts:980–985 leaves the inactive selection under the menu.
            if idx == app.active_terminal_idx {
                sample_span(left, left + app.terminal_tabs_width, |x, span| {
                    add(x, y, span * 22.0, c.list_inactive_selection_bg, c.panel_bg);
                });
            }
            let width = 16.0 + super::super::text_width(ui, &session.title);
            add(
                left + 10.0 + width * 0.5,
                y,
                width * body * 0.5,
                c.editor_fg,
                c.panel_bg,
            );
            y += 22.0;
        }
    }
    for slot in 0..app.last_terminal_pane_count() {
        let Some(snap) = app.terminal_pane_snapshot(slot) else {
            continue;
        };
        let Some(session) = app.terminals.get(snap.session_index) else {
            continue;
        };
        // terminalConfigurationService.ts and terminal_panel/paint.rs:141–149.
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
