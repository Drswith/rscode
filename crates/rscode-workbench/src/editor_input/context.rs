//! EditorLineNumberMenu and editor contextmenu.ts share a canvas, but not selection rules.
use cpui::{Response, Ui};
use rscode_core::{BufferId, Selection, SelectionSet, TextBuffer};

use crate::WorkbenchApp;
use crate::editor_canvas::{EditorHitTarget, EditorLayout};
use crate::vsc_ui::floating_menu;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Text(usize),
    Gutter { line: u32, select: bool },
    Empty,
}

impl Target {
    // mouseTarget.ts:309,695. Context menus use the model position even below the last row.
    pub(super) fn at(
        hit: EditorHitTarget,
        buf: &TextBuffer,
        layout: &EditorLayout,
        x: f32,
    ) -> Self {
        let EditorHitTarget::Text { char_idx } = hit else {
            return Self::Empty;
        };
        if x < layout.line_num_right_x {
            Self::Gutter {
                line: buf.char_to_point(char_idx).line,
                select: x >= layout.line_h,
            }
        } else if x >= layout.code_origin_x {
            Self::Text(char_idx)
        } else {
            Self::Empty
        }
    }
}

impl WorkbenchApp {
    // viewController.ts:228. A line drag includes its newline, unlike a context selection.
    fn whole_line(buf: &TextBuffer, line: u32) -> Selection {
        let line = line as usize;
        Selection::range(
            buf.rope().line_to_char(line),
            buf.rope().line_to_char(line + 1),
        )
    }

    pub(super) fn start_line_drag(&mut self, ui: &Ui<'_>, tab: u64, buffer: BufferId, line: u32) {
        let Some(entry) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let buf = &mut entry.buffer;
        let range = Self::whole_line(buf, line);
        let anchor = if ui.input().shift {
            Selection::caret(buf.selections().primary().anchor)
        } else {
            range
        };
        self.tab_views.entry(tab).or_default().line_drag = Some(anchor);
        let next = extend(anchor, range);
        if ui.input().shortcuts.iter().any(|s| s.mods.alt) {
            let mut selections = buf.selections().clone();
            selections.push_and_make_primary(next);
            buf.set_selections(selections);
        } else {
            buf.set_selections(SelectionSet::single(next));
        }
        self.sync_active_metadata();
    }

    pub(super) fn extend_line_drag(
        &mut self,
        buffer: BufferId,
        hit: EditorHitTarget,
        anchor: Selection,
    ) {
        let Some(entry) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let buf = &mut entry.buffer;
        let line = match hit {
            EditorHitTarget::Text { char_idx } => buf.char_to_point(char_idx).line,
            EditorHitTarget::FoldChevron { line } => line,
        };
        let next = extend(anchor, Self::whole_line(buf, line));
        let selections = buf.selections();
        let primary = selections.primary();
        if primary != next {
            let updated = if selections.is_multi() {
                let mut ranges = selections.as_slice().to_vec();
                let i = ranges
                    .iter()
                    .position(|s| *s == primary)
                    .expect("primary selection");
                ranges[i] = next;
                SelectionSet::from_selections(ranges, i)
            } else {
                SelectionSet::single(next)
            };
            buf.set_selections(updated);
            self.sync_active_metadata();
        }
    }

    pub(super) fn prepare_canvas_menu(
        &mut self,
        ui: &mut Ui<'_>,
        resp: &Response,
        group: u64,
        tab: u64,
        buffer: BufferId,
        target: Target,
    ) {
        ui.local_mut(
            ("canvas-menu", resp.id(), tab),
            || target,
            |saved| *saved = target,
        );
        if matches!(target, Target::Empty) {
            return;
        }
        ui.focus(resp);
        self.editor_groups.focus_group(group);
        self.terminal_focused = false;
        let Some(entry) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let buf = &mut entry.buffer;
        let selection = match target {
            Target::Text(pos) => Selection::caret(pos),
            Target::Gutter { line, select: true } => {
                let range = buf.line_range_at(line);
                Selection::range(range.start, range.end)
            }
            _ => return,
        };
        // Line numbers preserve intersecting nonempty selections. A glyph never selects text.
        let keep = buf.selections().as_slice().iter().any(|s| match target {
            Target::Text(pos) => (s.start()..=s.end()).contains(&pos),
            _ => !s.is_caret() && s.start() <= selection.end() && s.end() >= selection.start(),
        });
        if !keep {
            buf.set_selections(SelectionSet::single(selection));
        }
        self.sync_active_metadata();
    }

    /// Keep the opening row while the pointer moves over the menu or another group.
    pub(crate) fn margin_menu(
        &mut self,
        ui: &mut Ui<'_>,
        resp: &Response,
        group: u64,
        tab: u64,
    ) -> bool {
        if !resp.secondary_clicked() && !floating_menu::is_context_menu_open(resp.id()) {
            return false;
        }
        match ui.local(("canvas-menu", resp.id(), tab), || Target::Empty) {
            Target::Text(_) => return false,
            Target::Empty => {}
            Target::Gutter { line, .. } => {
                if let Some(editor) = self
                    .editor_groups
                    .find_group(group)
                    .and_then(|g| g.active_tab_ref())
                    && self.breakpoint_menu(ui, resp, &editor.rel_path, line + 1)
                {
                    self.toggle_breakpoint_at(&editor.rel_path.clone(), line + 1);
                }
            }
        }
        true
    }
}

fn extend(anchor: Selection, row: Selection) -> Selection {
    if row.head <= anchor.anchor {
        Selection::range(anchor.head, row.anchor)
    } else {
        Selection::range(anchor.anchor, row.head)
    }
}
