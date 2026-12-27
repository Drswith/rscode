//! Sample the last laid-out SCM groups for the menu backdrop.
use std::cell::Cell;

use cpui::{Rect, Ui};
use rscode_theme::Rgba8;

use crate::{ActivityView, WorkbenchApp};

thread_local! {
    static FIRST_ROWS: Cell<[Option<Rect>; 2]> = const { Cell::new([None; 2]) };
}

pub(crate) fn begin_frame() {
    FIRST_ROWS.set([None; 2]);
}

pub(crate) fn record_row(staged: bool, rect: Rect) {
    let mut groups = FIRST_ROWS.get();
    groups[usize::from(staged)].get_or_insert(rect);
    FIRST_ROWS.set(groups);
}

pub(super) fn sample(
    app: &WorkbenchApp,
    ui: &Ui<'_>,
    body: f32,
    mut add: impl FnMut(f32, f32, f32, Rgba8, Rgba8),
) {
    let state = app.scm_view();
    if app.activity_view != ActivityView::SourceControl || state.is_multi_repo() {
        return;
    }
    let (Some(snap), Some(sidebar)) = (state.snapshot(), app.last_layout.side_bar_rect) else {
        return;
    };
    let c = &app.colors;
    for (first, files) in FIRST_ROWS
        .get()
        .into_iter()
        .zip([&snap.working_tree, &snap.staged])
    {
        let Some(row) = first.filter(|r| r.h > 0.) else {
            continue;
        };
        let start = ((sidebar.y - row.y) / row.h).floor().max(0.) as usize;
        for (idx, file) in files.iter().enumerate().skip(start) {
            let y = row.y + (idx as f32 + 0.5) * row.h;
            if y >= sidebar.bottom() {
                break;
            }
            let path = &file.rel_path;
            let depth = if state.view_as_tree {
                path.components().count().saturating_sub(1)
            } else {
                0
            };
            // tree.css twistie and iconlabel.css:17–21,110–112.
            let left = row.x + 18. + depth as f32 * 8.;
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            let mut right = left + 16. + 6. + super::super::text_width(ui, name);
            if !state.view_as_tree
                && let Some(dir) = path
                    .parent()
                    .and_then(|p| p.to_str())
                    .filter(|s| !s.is_empty())
            {
                right += (0.5 * super::super::metrics::FONT_SIZE
                    + super::super::text_width(ui, dir))
                    * 0.9;
            }
            super::sample_span(left, right.min(row.right()), |x, span| {
                add(x, y, span * body * 0.5, c.side_bar_fg, c.side_bar_bg);
            });
        }
    }
}
