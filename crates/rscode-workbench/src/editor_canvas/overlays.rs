//! Monaco's editor-only transient decorations, sampled during layout and painted with live metrics.
use std::{cell::RefCell, ops::Range, sync::Arc, time::Duration};

use cpui::{Motion, Rect, Ui};
use cpui_render::{Font, Frame};
use rscode_core::TextBuffer;
use rscode_syntax::{LanguageId, SyntaxSnapshot};
use rscode_theme::ThemePackage;

use super::{EditorLayout, EditorPaintSnapshot, minimap::OVERVIEW_RULER_WIDTH};
use crate::{to_cpui_color, vsc_ui};

#[derive(Clone, Default)]
pub(crate) struct Overlays {
    pub(crate) decorations: Option<Arc<super::decorations::Decorations>>,
    pub(crate) opacity: f32,
    pub(crate) bulb: bool,
    pub(crate) covered: bool,
    pub(crate) find_mounted: bool,
}

thread_local! {
    // Reuse the current frame's group list across the separate UI and canvas paint passes.
    static GROUPS: RefCell<Vec<(u64, Overlays)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn snapshot(group: u64) -> Overlays {
    GROUPS.with_borrow(|items| {
        items
            .iter()
            .find(|(id, _)| *id == group)
            .map_or_else(Overlays::default, |v| v.1.clone())
    })
}

#[derive(Default)]
struct Activity {
    scroll: Option<(f32, f32)>,
    split_width: Option<f32>,
    hide_at: Duration,
    find_open: bool,
    find_mounted: bool,
    cursor: Option<(u64, usize)>,
    ready_at: Duration,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn update(
    ui: &mut Ui<'_>,
    first: bool,
    group: u64,
    tab: u64,
    view: Option<&crate::TabViewState>,
    entry: &crate::BufferEntry,
    settings: &crate::EffectiveEditorSettings,
    theme: &ThemePackage,
    focused: bool,
    find_open: bool,
    modal: bool,
    covered: bool,
    split: bool,
) -> Overlays {
    let now = ui.elapsed();
    let hovered = view.is_some_and(|v| super::minimap::pointer_in(v.last_rect));
    let scroll = view.map(|v| (v.scroll_x, v.scroll_y));
    let cursor = (
        entry.buffer.version(),
        entry.buffer.selections().primary().head,
    );
    let ts = matches!(entry.language, LanguageId::TypeScript | LanguageId::Tsx);
    let (hide_at, ready_at, find_mounted) = ui.local_mut(("editor-decorations", tab), Activity::default, |s| {
        // scrollable.ts: splitting an editor changes its scroll dimensions even at offset zero.
        let width = view.map(|v| v.last_rect.w).filter(|&w| split && w > 0.0);
        let resized = width.is_some() && width != s.split_width;
        s.split_width = width;
        if modal || (s.find_open && !find_open) {
            s.hide_at = now;
        } else if resized || (s.scroll.is_some() && s.scroll != scroll) || (find_open && !s.find_open) {
            s.hide_at = now + vsc_ui::SCROLLBAR_HIDE_DELAY;
        }
        s.scroll = scroll;
        s.find_open = find_open;
        s.find_mounted |= find_open;
        if s.cursor != Some(cursor) {
            s.cursor = Some(cursor);
            s.ready_at = now + Duration::from_millis(250); // codeActionModel.ts CodeActionOracle
        }
        (s.hide_at, s.ready_at, s.find_mounted)
    });
    if !hovered && hide_at > now {
        ui.request_repaint_after(hide_at - now);
    }
    if ts && focused && ready_at > now {
        ui.request_repaint_after(ready_at - now);
    }
    // A transient menu covers the thumb without cancelling the resize timer.
    let visible = !covered && (hovered || now < hide_at);
    // scrollbars.css transitions, respecting reduced motion.
    let opacity = ui.animate_with(
        ("editor-scrollbar", tab),
        f32::from(visible),
        Motion::new(if visible { 0.1 } else { 0.8 }).linear(),
    );
    let state = Overlays {
        decorations: super::decorations::load(ui, settings, theme),
        opacity,
        covered,
        find_mounted,
        bulb: ts && focused && now >= ready_at,
    };
    GROUPS.with_borrow_mut(|items| {
        if first {
            items.clear();
        }
        items.push((group, state.clone()));
    });
    state
}

const HORIZONTAL_TRACK_HEIGHT: f32 = 12.0;

// Pointer motion over editor text does not change either scrollbar's paint.
pub(crate) fn on_scrollbar_track(canvas: Rect, x: f32, y: f32) -> bool {
    canvas.contains(x, y)
        && (x >= canvas.right() - OVERVIEW_RULER_WIDTH || y >= canvas.bottom() - HORIZONTAL_TRACK_HEIGHT)
}

#[test]
fn scrollbar_hover_is_local_to_the_editor_tracks() {
    let canvas = Rect::new(100., 20., 300., 200.);
    assert!(!on_scrollbar_track(canvas, 200., 80.));
    assert!(!on_scrollbar_track(canvas, 450., 219.));
    assert!(on_scrollbar_track(canvas, 399., 80.));
    assert!(on_scrollbar_track(canvas, 200., 219.));
}

// viewLayout.ts:330 adds scrollBeyondLastColumn and the vertical scrollbar.
// scrollbarState.ts:125 subtracts the opposite scrollbar only from the track.
fn horizontal_thumb(code: Rect, columns: u32, cell: f32, scroll: f32) -> Option<Rect> {
    let extent = ((columns as f32 + 4.0) * cell + OVERVIEW_RULER_WIDTH).floor();
    let track = code.w - OVERVIEW_RULER_WIDTH;
    if extent <= code.w || track <= 0.0 || code.h < HORIZONTAL_TRACK_HEIGHT {
        return None;
    }
    let width = (code.w * track / extent).floor().max(vsc_ui::SCROLLBAR_MIN_THUMB_HEIGHT).min(track);
    let x = (track - width) * (scroll / (extent - code.w)).clamp(0.0, 1.0);
    Some(Rect::new(code.x + x.round(), code.bottom() - HORIZONTAL_TRACK_HEIGHT, width, HORIZONTAL_TRACK_HEIGHT))
}

#[test]
fn horizontal_thumb_respects_the_overview_ruler() {
    let code = Rect::new(70.0, 10.0, 400.0, 300.0);
    assert!(horizontal_thumb(code, 40, 8.0, 0.0).is_none());
    let end = horizontal_thumb(code, 60, 8.0, 500.0).unwrap();
    assert_eq!(end.x + end.w, code.x + code.w - OVERVIEW_RULER_WIDTH);
    assert_eq!(end.y + end.h, code.y + code.h);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_scrollbar(
    frame: &mut Frame<'_>,
    rect: Rect,
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    line_height: f32,
    snap: &EditorPaintSnapshot,
    theme: &ThemePackage,
    opacity: f32,
    (code, columns, cell): (Rect, u32, f32),
) {
    if rect.w < OVERVIEW_RULER_WIDTH || rect.h <= 0.0 {
        return;
    }
    // viewLayout.ts scrollBeyondLastLine and scrollbarState.ts _computeValues.
    // findWidget.ts _showViewZone adds a zone above the first row and scrolls past it.
    let zone = if snap.is_group_active && snap.find_matches.is_some() {
        crate::find_widget::view_zone_height()
    } else {
        0.0
    };
    // scrollDecoration.ts and scrollDecoration.css: inset 0 6px 6px -6px when scrolled.
    let modern = vsc_ui::VscPalette::current().modern_ui;
    if snap.scroll_y + zone > 0.0 && !modern && theme.is_dark {
        let shadow = to_cpui_color(theme.colors.widget_surface.scrollbar_shadow);
        // Discrete Gaussian half-kernel, sigma = CSS blur radius / 2.
        let weights =
            std::array::from_fn::<_, 9, _>(|i| (-0.5 * ((i + 1) as f32 / 3.0).powi(2)).exp());
        let mut tail = weights.iter().sum::<f32>();
        let norm = 1.0 + tail * 2.0;
        for (i, weight) in weights.into_iter().take(6).enumerate() {
            frame.rect_clipped(
                Rect::new(
                    rect.x,
                    rect.y + i as f32,
                    rect.w - OVERVIEW_RULER_WIDTH,
                    1.0,
                ),
                0.0,
                shadow.alpha(shadow.a * tail / norm),
                rect,
            );
            tail -= weight;
        }
    }
    let rows = super::total_display_rows(buf.line_count(), hidden_ranges);
    let travel = rows.saturating_sub(1) as f32 * line_height + zone;
    // decorationsOverviewRuler.ts:99,585–628. The cursor lane survives thumb fade.
    if rect.h >= 2.0 {
        let ratio = rect.h / (rect.h + travel);
        let color = to_cpui_color(theme.colors.editor_cursor_fg);
        let mut bottom = 0.0_f32;
        for sel in buf.selections().as_slice() {
            let line = buf.char_to_point(sel.head).line;
            let Some(row) = super::folds::buffer_line_to_display_row(line, hidden_ranges) else {
                continue;
            };
            let center = ((zone + row as f32 * line_height) * ratio).floor().clamp(1.0, rect.h - 1.0);
            let top = bottom.max(center - 1.0);
            if top < center + 1.0 {
                frame.rect(
                    Rect::new(rect.x + rect.w - OVERVIEW_RULER_WIDTH + 1.0, rect.y + top,
                        OVERVIEW_RULER_WIDTH - 1.0, center + 1.0 - top),
                    color.alpha(color.a * 0.7),
                );
                bottom = center + 1.0;
            }
        }
    }
    if opacity == 0.0 {
        return;
    }
    let surface = &theme.colors.widget_surface;
    let paint = |frame: &mut Frame<'_>, thumb| {
        let color = to_cpui_color(if super::minimap::pointer_in(thumb) {
            surface.scrollbar_slider_hover_background
        } else {
            surface.scrollbar_slider_background
        });
        let radius = if modern { vsc_ui::CORNER_RADIUS_SMALL } else { 0.0 };
        frame.rounded(thumb, radius, color.alpha(color.a * opacity));
    };
    if let Some(thumb) = horizontal_thumb(code, columns, cell, snap.scroll_x) {
        paint(frame, thumb);
    }
    if rows <= 1 {
        return;
    }
    let h = (rect.h * rect.h / (rect.h + travel))
        .floor()
        .clamp(vsc_ui::SCROLLBAR_MIN_THUMB_HEIGHT.min(rect.h), rect.h);
    let y = ((rect.h - h) * ((snap.scroll_y + zone) / travel).clamp(0.0, 1.0)).round();
    let thumb = Rect::new(
        rect.x + rect.w - OVERVIEW_RULER_WIDTH,
        rect.y + y,
        OVERVIEW_RULER_WIDTH,
        h,
    );
    paint(frame, thumb);
}

// shortcut: The canvas has no CodeActionSet. Infer TS declaration refactors from the
// current syntax snapshot until the language server publishes automatic action availability.
fn action_line(syntax: &SyntaxSnapshot, buf: &TextBuffer, line: u32) -> bool {
    if syntax.version != buf.version()
        || buf.selections().as_slice().len() != 1
        || !buf.selections().primary().is_caret()
    {
        return false;
    }
    // codeActionModel.ts OnCode requires non-whitespace on at least one side.
    let head = buf.selections().primary().head;
    if [head.checked_sub(1), Some(head)]
        .into_iter()
        .flatten()
        .all(|i| buf.rope().get_char(i).is_none_or(char::is_whitespace))
    {
        return false;
    }
    let symbols = &syntax.symbols;
    let start = symbols.partition_point(|s| *s.line_range.start() < line);
    symbols[start..]
        .iter()
        .take_while(|s| *s.line_range.start() == line)
        .any(|s| {
            matches!(
                s.kind_codicon,
                "symbol-interface" | "symbol-class" | "symbol-function"
            )
        })
}

// lightBulbWidget.ts uses the indent when it exceeds 22px, otherwise a free adjacent line.
fn bulb_slot(buf: &TextBuffer, line: u32, cell: f32, tab_width: u32) -> Option<(u32, f32)> {
    let chars = |row: u32| buf.rope().line(row as usize).chars();
    let mut indent = 0;
    for c in chars(line).take_while(|c| matches!(c, ' ' | '\t')) {
        indent += super::char_cell_width(c, indent, tab_width);
        if indent as f32 * cell > 22.0 {
            return Some((line, 0.0));
        }
    }
    for row in [
        line.checked_sub(1),
        (line + 1 < buf.line_count()).then_some(line + 1),
    ]
    .into_iter()
    .flatten()
    {
        let mut it = chars(row);
        if it.next().is_none_or(char::is_whitespace) {
            return Some((row, 0.0));
        }
        if it.all(char::is_whitespace) {
            return Some((row, cell));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_bulb(
    frame: &mut Frame<'_>,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    theme: &ThemePackage,
    line: u32,
    layout: &EditorLayout,
    tab_width: u32,
    origin: (f32, f32),
    clip: Rect,
    visible: &[(u32, u32)],
) {
    if !action_line(syntax, buf, line) {
        return;
    }
    let Some((row, dx)) = bulb_slot(buf, line, layout.cell_w, tab_width) else {
        return;
    };
    let Some(&(display, _)) = visible.iter().find(|&&(_, l)| l == row) else {
        return;
    };
    let Some(icon) = vsc_ui::codicon_glyph("light-bulb") else {
        return;
    };
    let font = Font::new(vsc_ui::active_codicon_font(), 16.0);
    let m = frame.metrics(font);
    let y = origin.1
        + display as f32 * layout.line_h
        + ((font.size + m.ascent - m.descent) * 0.5).round();
    frame.cell_char(
        font,
        (origin.0 + dx, y),
        font.size,
        1,
        icon,
        to_cpui_color(theme.colors.light_bulb_fg),
        clip,
    );
}

#[test]
fn bulb_uses_indentation_or_an_unoccupied_neighbor() {
    let buf = TextBuffer::from_bytes_auto_detect(
        rscode_core::BufferId(1),
        None,
        b"interface Example {\n  id: string;\n}\nexport class A {}\n    method() {}",
    );
    assert_eq!(bulb_slot(&buf, 0, 8.0, 4), Some((1, 0.0)));
    assert_eq!(bulb_slot(&buf, 3, 8.0, 4), Some((2, 8.0)));
    assert_eq!(bulb_slot(&buf, 4, 8.0, 4), Some((4, 0.0)));
}

#[test]
fn declaration_bulb_requires_current_syntax_and_a_caret_on_code() {
    use rscode_core::{BufferId, Selection, SelectionSet};
    let id = BufferId(1);
    let mut buf = TextBuffer::from_str(id, "const value = 1;\n    function transform() {}");
    let syntax = rscode_syntax::SyntaxEngine::new().parse_full(
        id, buf.version(), LanguageId::TypeScript, buf.rope(),
    );
    assert!(!action_line(&syntax, &buf, 0));
    let start = buf.rope().line_to_char(1);
    buf.set_selections(SelectionSet::single(Selection::caret(start)));
    assert!(!action_line(&syntax, &buf, 1));
    buf.set_selections(SelectionSet::single(Selection::caret(start + 4)));
    assert!(action_line(&syntax, &buf, 1));
    buf.set_selections(SelectionSet::single(Selection::range(start, start + 4)));
    assert!(!action_line(&syntax, &buf, 1));
}

pub(crate) fn find_revision(ui: &mut cpui::Ui<'_>, matches: &Arc<Vec<Range<usize>>>) -> u64 {
    ui.local_mut("editor-find-ranges", FindRevision::default, |cache| cache.update(matches))
}

// Equal counts can highlight different ranges. Hash each immutable result once.
#[derive(Default)]
struct FindRevision {
    last: std::sync::Weak<Vec<Range<usize>>>,
    digest: u64,
}

impl FindRevision {
    fn update(&mut self, matches: &Arc<Vec<Range<usize>>>) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        if self.last.as_ptr() != Arc::as_ptr(matches) {
            let mut hash = DefaultHasher::new();
            matches.hash(&mut hash);
            self.digest = hash.finish();
            self.last = Arc::downgrade(matches);
        }
        self.digest
    }
}

#[test]
fn find_revision_tracks_positions_even_when_the_count_is_unchanged() {
    let mut revision = FindRevision::default();
    let matches = Arc::new(vec![1..3, 5..7]);
    let first = revision.update(&matches);
    assert_eq!(first, revision.update(&matches));
    assert_eq!(first, revision.update(&Arc::new(vec![1..3, 5..7])));
    assert_ne!(first, revision.update(&Arc::new(vec![1..3, 6..8])));
}
