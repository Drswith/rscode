//! Floating top-right in-file Find & Replace widget anchored to the active editor group.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/editor/contrib/find/browser/findWidget.css`.

mod replace;

use std::ops::Range;
use std::sync::Arc;

use cpui::{CursorIcon, Key, Place, Rect, Style, Ui};
use rscode_core::{BufferFindOptions, BufferId, TextBuffer};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Events emitted by the floating Find & Replace widget during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindWidgetAction {
    /// No user action this frame.
    None,
    /// Move the editor selection to the match for the newly entered query.
    QueryChanged,
    /// Jump to the previous match.
    PrevMatch,
    /// Jump to the next match.
    NextMatch,
    /// Replace the currently selected match.
    ReplaceCurrent,
    /// Replace every match in the active buffer.
    ReplaceAll,
    /// Restrict search to the current nonempty selections or remove that restriction.
    ToggleScope,
    /// Close the floating widget and return focus to the editor canvas.
    Close,
}

/// State backing the floating `Cmd/Ctrl+F` / `Cmd/Ctrl+H` Find & Replace widget.
#[derive(Clone, Debug, Default)]
pub struct FindWidgetState {
    /// Whether the widget overlay is visible.
    pub open: bool,
    /// Whether the second Replace input row is expanded.
    pub replace_expanded: bool,
    /// Search pattern string.
    pub query: String,
    /// Replacement string.
    pub replace_text: String,
    /// `Aa` match case toggle.
    pub case_sensitive: bool,
    /// `ab` whole word toggle.
    pub whole_word: bool,
    /// `.*` regular expression toggle.
    pub is_regex: bool,
    /// Preserve the casing of each occurrence when replacing.
    pub preserve_case: bool,
    scope: Vec<Range<usize>>,
    has_selection: bool,
    /// Cached sorted char-offset match ranges for the active buffer.
    matches: Arc<Vec<Range<usize>>>,
    /// Currently highlighted match index (`0..matches.len()`).
    pub active_match: usize,
    /// Regex compilation or replace error message shown in the widget.
    pub error: Option<String>,
    /// Requests autofocus on the Find input on the next rendered frame.
    pub focus_find_pending: bool,
    select_query_pending: bool,
    /// Requests autofocus on the Replace input on the next rendered frame.
    pub focus_replace_pending: bool,
    /// Tracks whether either Find/Replace text input currently owns focus.
    pub input_focused: bool,
    /// Whether the editor right-side minimap is enabled (shifts find widget left of minimap).
    pub minimap_enabled: bool,
    /// Active editor monospace font size in logical pixels (`0.0` falls back to `EDITOR_FONT_SIZE`).
    pub editor_font_size: f32,
    last_buffer_id: Option<BufferId>,
    last_buffer_version: u64,
    dirty: bool,
}

thread_local! {
    static HIDDEN_WIDGET: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
    static VIEW_ZONE: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

pub(crate) fn view_zone_height() -> f32 {
    VIEW_ZONE.get()
}

// findWidget.ts _hide removes .visible but leaves the mounted widget in the editor.
// Paint its clipped CSS shadow on the canvas so the hidden controls cannot take input.
pub(crate) fn paint_hidden_shadow(frame: &mut cpui_render::Frame<'_>, rect: Rect, theme: &ThemePackage) {
    if let Some(widget) = HIDDEN_WIDGET.get() {
        let color = to_cpui_color(theme.colors.widget_surface.widget_shadow).alpha(0.14);
        frame.within(rect, |frame| frame.shadow(widget, 8.0, 12.0, 0.0, color, None));
    }
}

impl FindWidgetState {
    pub(crate) fn height(&self) -> f32 {
        if self.replace_expanded { 62.0 } else { 34.0 }
    }

    /// Opens the Find widget (optionally expanding Replace and seeding `initial_query`).
    pub fn open_widget(&mut self, expand_replace: bool, initial_query: Option<String>) {
        self.open = true;
        if expand_replace {
            self.replace_expanded = true;
            self.focus_replace_pending = initial_query.is_some();
        }
        if let Some(q) = initial_query
            && !q.is_empty()
        {
            self.query = q;
        }
        self.focus_find_pending = !self.focus_replace_pending;
        self.select_query_pending = self.focus_find_pending;
        self.dirty = true;
    }

    /// Closes the Find widget and clears input focus tracking.
    pub fn close(&mut self) {
        self.scope.clear();
        self.open = false;
        self.input_focused = false;
        self.focus_find_pending = false;
        self.focus_replace_pending = false;
    }

    /// Marks cached match results stale so the next refresh recomputes them.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns the active [`BufferFindOptions`].
    #[must_use]
    pub const fn options(&self) -> BufferFindOptions {
        BufferFindOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            is_regex: self.is_regex,
        }
    }

    /// Returns cached match ranges shared via `Arc`.
    #[must_use]
    pub fn matches_arc(&self) -> Arc<Vec<Range<usize>>> {
        Arc::clone(&self.matches)
    }

    /// Returns cached match slice.
    #[must_use]
    pub fn matches(&self) -> &[Range<usize>] {
        self.matches.as_slice()
    }

    /// Refreshes cached matches only when query, flags, buffer ID, or buffer version changed.
    pub fn refresh_for_buffer(&mut self, buf: &TextBuffer) {
        self.has_selection = buf.selections().has_selection();
        if self.last_buffer_id != Some(buf.id()) {
            self.scope.clear();
        }
        if !self.dirty
            && self.last_buffer_id == Some(buf.id())
            && self.last_buffer_version == buf.version()
        {
            return;
        }
        self.dirty = false;
        self.last_buffer_id = Some(buf.id());
        self.last_buffer_version = buf.version();

        if self.query.is_empty() {
            self.matches = Arc::new(Vec::new());
            self.active_match = 0;
            self.error = None;
            return;
        }

        match buf.find_all(&self.query, self.options()) {
            Ok(mut found) => {
                if !self.scope.is_empty() {
                    found.retain(|r| self.scope.iter().any(|s| s.start <= r.start && r.end <= s.end));
                }
                if self.active_match >= found.len() {
                    self.active_match = 0;
                }
                self.matches = Arc::new(found);
                self.error = None;
            }
            Err(err) => {
                self.matches = Arc::new(Vec::new());
                self.active_match = 0;
                self.error = Some(err);
            }
        }
    }

    /// Advances to the next match (wrapping around) and returns its char range.
    pub fn step_next(&mut self) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        self.active_match = (self.active_match + 1) % self.matches.len();
        self.matches.get(self.active_match).cloned()
    }

    /// Moves to the previous match (wrapping around) and returns its char range.
    pub fn step_prev(&mut self) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        self.active_match = if self.active_match == 0 {
            self.matches.len() - 1
        } else {
            self.active_match - 1
        };
        self.matches.get(self.active_match).cloned()
    }

    /// Returns the human-readable match count badge (`"No results"` or `"1 of N"`).
    #[must_use]
    pub fn status_label(&self) -> String {
        if let Some(err) = &self.error {
            return err.clone();
        }
        if self.query.is_empty() {
            return "No results".to_owned();
        }
        if self.matches.is_empty() {
            "No results".to_owned()
        } else {
            format!("{} of {}", self.active_match + 1, self.matches.len())
        }
    }

    /// Renders the floating top-right Find & Replace overlay anchored inside `anchor_rect`
    /// and clamped strictly inside `viewport`.
    pub fn render_overlay(
        &mut self,
        ui: &mut Ui<'_>,
        anchor_rect: Rect,
        viewport: Rect,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        font_kinds: WorkbenchFontKinds,
    ) -> FindWidgetAction {
        HIDDEN_WIDGET.set(None);
        if !self.open {
            VIEW_ZONE.set(0.0);
            self.input_focused = false;
            if self.last_buffer_id.is_none() {
                return FindWidgetAction::None;
            }
        }

        let colors = &theme.colors;
        let pal = crate::vsc_ui::VscPalette::current();
        let bg = pal.editor_widget_bg;
        let fg = pal.editor_widget_fg;
        let icon_fg = pal.icon_fg;
        let border = to_cpui_color(colors.widget_border);
        let hover_bg = pal.toolbar_hover_bg;

        let widget_w = 419.0_f32.min((anchor_rect.w - 20.0).max(280.0)).min(viewport.w.max(200.0));
        // `findWidget.css`: 34px single row (collapsed) / 62px with Replace expanded.
        let widget_h = self.height();
        let radius = 8.0;
        // overlayWidgets.ts reserves the minimap plus two scrollbar widths.
        use crate::editor_canvas::{EDITOR_FONT_SIZE, EditorLayout, minimap};
        let mut right_inset = 2.0 * minimap::OVERVIEW_RULER_WIDTH;
        if self.minimap_enabled {
            let font_size = if self.editor_font_size > 0.0 {
                self.editor_font_size
            } else {
                EDITOR_FONT_SIZE
            };
            let cell = ui.font_system().metrics(cpui::Font::mono(font_size)).cell;
            let remaining = anchor_rect.w - EditorLayout::compute(1, cell).gutter_w;
            right_inset += minimap::strip_width(remaining, cell, font_size);
        }
        let raw_x = (anchor_rect.x + anchor_rect.w - widget_w - right_inset).max(anchor_rect.x + 8.0);
        let raw_y = anchor_rect.y + 4.0;
        let (x, y) = crate::layout::clamp_overlay_to_viewport(
            raw_x,
            raw_y,
            widget_w,
            widget_h,
            viewport,
            0.0,
        );

        if !self.open {
            // findWidget.css: translateY(calc(-100% - 10px)).
            HIDDEN_WIDGET.set(Some(Rect::new(x, raw_y - widget_h - 10.0, widget_w, widget_h)));
            return FindWidgetAction::None;
        }
        VIEW_ZONE.set(widget_h);
        let mut action = FindWidgetAction::None;
        let mut any_focused = false;
        let input_w = (widget_w - 203.0).clamp(120.0, 216.0);
        let no_results = self.error.is_some() || (!self.query.is_empty() && self.matches.is_empty());

        let shadow_color = pal.widget_shadow.alpha(0.14);
        // The editor overflow guard clips the shadow at the top of the viewport.
        let top = (y - anchor_rect.y).clamp(0.0, 12.0);
        let left = (x - anchor_rect.x).clamp(0.0, 12.0);
        let widget = Style::column().absolute().left(left).top(top).size(widget_w, widget_h)
            .bg(bg).border(1, border).rounded(radius).shadow(12.0, 0.0, shadow_color);
        ui.overlay(Place::At(x - left, y - top))
            .size(widget_w + left + 12.0, widget_h + top + 12.0)
            .overflow_hidden()
            .children(|ui| ui.container(widget).children(|ui| {
                // findWidget.css .monaco-sash at the left edge of the input.
                ui.container(
                    Style::row().absolute().left(1).top(1).bottom(1).w(2).bg(pal.editor_widget_border),
                );
                // findWidget.css: the toggle inherits the 3px button margin inside the border.
                let (_, toggle_rep) = ui
                    .container(
                        Style::row()
                            .absolute()
                            .left(4.0)
                            .top(1.0)
                            .w(18.0)
                            .h(widget_h - 2.0)
                            .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL)
                            .center(),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui,
                            icons,
                            font_kinds,
                            if self.replace_expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            if self.replace_expanded { "▾" } else { "▸" },
                            16.0,
                            icon_fg,
                        );
                    });
                crate::vsc_ui::action::bind(ui, &toggle_rep, "", "Toggle Replace");
                if toggle_rep.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if crate::vsc_ui::action::button(ui, &toggle_rep, "editor.find", true) {
                    self.replace_expanded = !self.replace_expanded;
                }

                // Inner stacked rows: `margin: 3px 4px 0 26px` (`findWidget.css:14,64`); `+1px` border = `y=12,36,40,64`.
                ui.column()
                    .fill()
                    .pl(27.0)
                    .pr(3.0)
                    .pt(4.0)
                    .pb(2.0)
                    .gap(3.0)
                    .children(|ui| {
                        // Row 1 (`.find-part`): Find input (`216x25`), count (`69x25`), ↑/↓/≡/× (`22x22`).
                        ui.row().w_fill().h(25.0).items_center().children(|ui| {
                            let focus_find = self.focus_find_pending;
                            self.focus_find_pending = false;
                            let find_opts = [
                                crate::vsc_ui::VscInputOptionToggle::codicon(
                                    "case-sensitive",
                                    "Aa",
                                    "Match Case",
                                    self.case_sensitive,
                                ),
                                crate::vsc_ui::VscInputOptionToggle::codicon(
                                    "whole-word",
                                    "ab",
                                    "Match Whole Word",
                                    self.whole_word,
                                ),
                                crate::vsc_ui::VscInputOptionToggle::codicon(
                                    "regex",
                                    ".*",
                                    "Use Regular Expression",
                                    self.is_regex,
                                ),
                            ];
                            let find_out = find_input(
                                ui,
                                &mut self.query,
                                "Find",
                                input_w,
                                25.0,
                                focus_find,
                                &find_opts,
                            );
                            if let Some(opt_idx) = find_out.toggled_option {
                                match opt_idx {
                                    0 => self.case_sensitive = !self.case_sensitive,
                                    1 => self.whole_word = !self.whole_word,
                                    2 => self.is_regex = !self.is_regex,
                                    _ => {}
                                }
                                // findInput.ts restores input focus after pointer toggles.
                                self.focus_find_pending = true;
                                self.dirty = true;
                                action = FindWidgetAction::QueryChanged;
                            }
                            let find_resp = find_out.response;
                            if std::mem::take(&mut self.select_query_pending) && !self.query.is_empty() {
                                ui.select_text(&find_resp, 0..self.query.len());
                            }
                            if find_resp.changed() {
                                action = FindWidgetAction::QueryChanged;
                                self.dirty = true;
                                self.active_match = 0;
                            }
                            if find_resp.focused() {
                                any_focused = true;
                                if ui.take_key(Key::Enter) {
                                    action = if ui.input().shift {
                                        FindWidgetAction::PrevMatch
                                    } else {
                                        FindWidgetAction::NextMatch
                                    };
                                } else if ui.take_key(Key::Escape) {
                                    action = FindWidgetAction::Close;
                                }
                            }

                            ui.container(
                                Style::row()
                                    .w(75.0)
                                    .h(25.0)
                                    .pl(5.0)
                                    .pt(2.0)
                                    .items_center()
                                    .justify_start()
                                    .overflow_hidden(),
                            )
                            .children(|ui| {
                                let color = if no_results {
                                    to_cpui_color(colors.editor_error_fg)
                                } else {
                                    fg
                                };
                                if let Some(err) = &self.error {
                                    ui.text(err.as_str()).text_size(12).truncate().text_color(color);
                                } else if self.query.is_empty() || self.matches.is_empty() {
                                    ui.text("No results").text_size(12).truncate().text_color(color);
                                } else {
                                    ui.text(format_args!(
                                        "{} of {}",
                                        self.active_match + 1,
                                        self.matches.len()
                                    ))
                                    .text_size(12)
                                    .truncate()
                                    .text_color(color);
                                }
                            });

                            ui.row().gap(3.0).items_center().children(|ui| {
                                for (icon, fallback, evt) in [
                                    ("arrow-up", "↑", FindWidgetAction::PrevMatch),
                                    ("arrow-down", "↓", FindWidgetAction::NextMatch),
                                    ("selection", "≡", FindWidgetAction::ToggleScope),
                                    ("close", "×", FindWidgetAction::Close),
                                ] {
                                    let enabled = match evt {
                                        FindWidgetAction::ToggleScope => self.has_selection || !self.scope.is_empty(),
                                        FindWidgetAction::Close => true,
                                        _ => !self.query.is_empty() && !self.matches.is_empty(),
                                    };
                                    let checked = evt == FindWidgetAction::ToggleScope && !self.scope.is_empty();
                                    let (_, r) = ui
                                        .container(Style::row().size(22, 22).rounded(5).center().bg(if checked { pal.input_opt_active_bg } else { crate::transparent() }))
                                        .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                                        .children_with_response(|ui| {
                                            let tint = if !enabled { pal.disabled_fg } else if icon == "selection" { fg } else { icon_fg };
                                            render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, tint);
                                        });
                                    evt.bind(ui, &r);
                                    if enabled && r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if crate::vsc_ui::action::button(ui, &r, "editor.find", enabled) {
                                        action = evt;
                                    }
                                }
                            });
                        });

                        // Row 2 (`.replace-part`): Replace input (`216x25`), Replace, Replace All (`22x22`).
                        if self.replace_expanded {
                            ui.row().w_fill().h(25.0).gap(3.0).items_center().children(|ui| {
                                let focus_rep = self.focus_replace_pending;
                                self.focus_replace_pending = false;
                                let rep_opts = [crate::vsc_ui::VscInputOptionToggle::codicon(
                                    "preserve-case",
                                    "AB",
                                    "Preserve Case",
                                    self.preserve_case,
                                )];
                                let rep_output = find_input(
                                    ui,
                                    &mut self.replace_text,
                                    "Replace",
                                    input_w,
                                    25.0,
                                    focus_rep,
                                    &rep_opts,
                                );
                                if rep_output.toggled_option.is_some() {
                                    self.preserve_case = !self.preserve_case;
                                    self.focus_replace_pending = true;
                                }
                                let rep_resp = rep_output.response;
                                if rep_resp.focused() {
                                    any_focused = true;
                                    if ui.take_key(Key::Enter) {
                                        action = if ui.input().command {
                                            FindWidgetAction::ReplaceAll
                                        } else {
                                            FindWidgetAction::ReplaceCurrent
                                        };
                                    } else if ui.take_key(Key::Escape) {
                                        action = FindWidgetAction::Close;
                                    }
                                }

                                for (icon, fallback, evt) in [
                                    ("replace", "↳", FindWidgetAction::ReplaceCurrent),
                                    ("replace-all", "⇒", FindWidgetAction::ReplaceAll),
                                ] {
                                    let enabled = !self.query.is_empty() && !self.matches.is_empty();
                                    let (_, r) = ui
                                        .container(Style::row().size(22, 22).rounded(5).center())
                                        .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, if enabled { icon_fg } else { pal.disabled_fg });
                                        });
                                    evt.bind(ui, &r);
                                    if enabled && r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if crate::vsc_ui::action::button(ui, &r, "editor.find", enabled) {
                                        action = evt;
                                    }
                                }
                            });
                        }
                    });
            }));

        self.input_focused = any_focused;
        action
    }
}

// findInput.css and findWidget.css put both sets of controls 2px from the right edge.
fn find_input(
    ui: &mut Ui<'_>,
    value: &mut String,
    placeholder: &str,
    width: f32,
    height: f32,
    focus: bool,
    options: &[crate::vsc_ui::VscInputOptionToggle<'_>],
) -> crate::vsc_ui::VscTextInputOutput {
    let mut toggled = None;
    let mut out = crate::vsc_ui::VscTextInput::show_with_trailing_sized(
        ui, value, placeholder, width, height, focus, |ui, _| {
            ui.row().gap(2).pr(2).items_center().children(|ui| {
                for (i, option) in options.iter().enumerate() {
                    if crate::vsc_ui::VscInputOptionToggle::show_descriptor(ui, *option) {
                        toggled = Some(i);
                    }
                }
            });
        },
    );
    out.toggled_option = toggled;
    out
}
