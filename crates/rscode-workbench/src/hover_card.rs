//! Pure-CPU LSP Hover Card, References list, and inline Rename overlay (`M4-AC4`).
//!
//! Renders `PureCpuHoverBlock` paragraphs, syntax-highlighted Tree-sitter code fences,
//! and horizontal dividers natively via `cpui` — zero WebView dependency.

use std::path::PathBuf;
use std::time::Instant;

use cpui::{CursorIcon, Key, Place, Rect, Style, Ui};
use rscode_core::BufferId;
use rscode_lsp::{LspRequestId, PureCpuHoverBlock, StyledTextRun};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Pure-CPU Hover card overlay state.
#[derive(Clone, Debug, Default)]
pub struct HoverCardState {
    /// Whether the hover card is visible.
    pub open: bool,
    /// Pending hover request ID.
    pub pending_req_id: Option<LspRequestId>,
    /// Pre-parsed pure-CPU hover blocks.
    pub blocks: Vec<PureCpuHoverBlock>,
    /// Window-space anchor point `(x, y)` where the card appears.
    pub anchor_window_pos: (f32, f32),
    /// Line height at the hover anchor.
    pub anchor_line_h: f32,
    /// Char index queried for the current hover session.
    pub char_idx: Option<usize>,
    /// Last pointer hover tracking `(char_idx, started_at)` for dwell triggering.
    pub dwell_target: Option<(usize, Instant)>,
    /// A dismissed hover stays closed until the pointer enters a new target.
    pub(crate) dwell_dismissed: bool,
}

impl HoverCardState {
    /// Records an outgoing hover request at `(x, y)` for `char_idx`.
    pub fn begin_request(
        &mut self,
        req_id: LspRequestId,
        char_idx: usize,
        anchor_window_pos: (f32, f32),
        anchor_line_h: f32,
    ) {
        self.pending_req_id = Some(req_id);
        self.char_idx = Some(char_idx);
        self.anchor_window_pos = anchor_window_pos;
        self.anchor_line_h = anchor_line_h;
    }

    /// Populates blocks if `req_id` matches the active pending hover request.
    pub fn set_blocks(&mut self, req_id: LspRequestId, blocks: Vec<PureCpuHoverBlock>) {
        if self.pending_req_id != Some(req_id) {
            return;
        }
        self.pending_req_id = None;
        if blocks.is_empty() {
            self.open = false;
            self.blocks.clear();
            return;
        }
        self.blocks = blocks;
        self.open = true;
    }

    /// Dismisses the hover card.
    pub fn close(&mut self) {
        self.open = false;
        self.pending_req_id = None;
        self.blocks.clear();
        self.char_idx = None;
        self.dwell_dismissed = self.dwell_target.is_some();
    }
}

/// Resolved location entry shown in the `Shift+F12` References popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedReferenceItem {
    /// Absolute or workspace-relative path to open.
    pub path: PathBuf,
    /// Workspace-relative display path.
    pub display_path: String,
    /// 0-based line number from LSP.
    pub line_0: u32,
    /// 0-based UTF-16 column from LSP.
    pub col_utf16: u32,
    /// 1-based line label.
    pub line_1: u32,
    /// 1-based column label.
    pub col_1: u32,
    /// Optional preview snippet of the line.
    pub preview: String,
}

/// Action emitted by the References popup overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferencesPopupAction {
    /// No user interaction this frame.
    None,
    /// Jump to the selected reference entry.
    Jump(usize),
    /// Dismiss the popup.
    Close,
}

/// State backing the `Shift+F12` Find References popup.
#[derive(Clone, Debug, Default)]
pub struct ReferencesPopupState {
    /// Whether the popup is visible.
    pub open: bool,
    /// Pending `textDocument/references` request ID.
    pub pending_req_id: Option<LspRequestId>,
    /// Label describing the queried symbol.
    pub title: String,
    /// Resolved reference locations.
    pub items: Vec<ResolvedReferenceItem>,
    /// Selected row index.
    pub selected: usize,
}

impl ReferencesPopupState {
    /// Closes and clears the references popup.
    pub fn close(&mut self) {
        self.open = false;
        self.pending_req_id = None;
        self.title.clear();
        self.items.clear();
        self.selected = 0;
    }

    /// Moves selection down one row.
    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
    }

    /// Moves selection up one row.
    pub fn select_prev(&mut self) {
        if !self.items.is_empty() {
            let len = self.items.len();
            self.selected = (self.selected + len - 1) % len;
        }
    }
}

/// Action emitted by the inline `F2` Rename overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenamePopupAction {
    /// No user action this frame.
    None,
    /// Submit rename request with the entered name.
    Submit,
    /// Cancel rename without sending a request.
    Cancel,
}

/// State backing the inline `F2` Rename symbol input overlay.
#[derive(Clone, Debug, Default)]
pub struct RenamePopupState {
    /// Whether the inline rename input is visible.
    pub open: bool,
    /// Pending `textDocument/rename` request ID.
    pub pending_req_id: Option<LspRequestId>,
    /// Target buffer ID when opened.
    pub buffer_id: Option<BufferId>,
    /// LSP position where rename was initiated.
    pub position: Option<lsp_types::Position>,
    /// Current editable new symbol name.
    pub input: String,
    /// One-shot autofocus request for the input widget.
    pub autofocus_pending: bool,
    /// Tracks whether the rename input currently owns focus.
    pub focused: bool,
    /// Window-space anchor point `(x, y)` of the caret.
    pub anchor_window_pos: (f32, f32),
    /// Anchor line height.
    pub anchor_line_h: f32,
}

impl RenamePopupState {
    /// Opens the inline rename input pre-populated with `current_name`.
    pub fn open_at(
        &mut self,
        buffer_id: BufferId,
        position: lsp_types::Position,
        current_name: String,
        anchor_window_pos: (f32, f32),
        anchor_line_h: f32,
    ) {
        self.open = true;
        self.pending_req_id = None;
        self.buffer_id = Some(buffer_id);
        self.position = Some(position);
        self.input = current_name;
        self.autofocus_pending = true;
        self.focused = true;
        self.anchor_window_pos = anchor_window_pos;
        self.anchor_line_h = anchor_line_h;
    }

    /// Closes the inline rename input.
    pub fn close(&mut self) {
        self.open = false;
        self.buffer_id = None;
        self.position = None;
        self.input.clear();
        self.autofocus_pending = false;
        self.focused = false;
    }
}

/// Renders the pure-CPU Hover Card overlay displaying styled paragraphs and highlighted code fences.
pub fn render_hover_card(
    ui: &mut Ui<'_>,
    state: &HoverCardState,
    viewport: Rect,
    theme: &ThemePackage,
) {
    if !state.open || state.blocks.is_empty() {
        return;
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let fg = to_cpui_color(colors.quick_input_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let code_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x1A1A1A)
    } else {
        Rgba8::rgb(0xF3F3F3)
    });
    let inline_code_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xFFFFFF1C)
    } else {
        Rgba8::rgba(0x00000014)
    });

    let card_w = 480.0_f32.min((viewport.w - 8.0).max(240.0));
    let est_h = estimate_hover_height(&state.blocks).min((viewport.h - 20.0).max(120.0));

    let (x, y) = crate::layout::anchor_overlay_near_caret(
        state.anchor_window_pos,
        state.anchor_line_h,
        (card_w, est_h),
        true,
        viewport,
        4.0,
    );

    ui.overlay(Place::At(x, y))
        .size(card_w, est_h)
        .bg(bg)
        .border(1, border)
        .rounded(4)
        .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .p(8)
        .gap(6)
        .children(|ui| {
            for block in &state.blocks {
                match block {
                    PureCpuHoverBlock::Rule => {
                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                    }
                    PureCpuHoverBlock::Paragraph(runs) => {
                        render_paragraph_runs(ui, runs, fg, inline_code_bg);
                    }
                    PureCpuHoverBlock::CodeFence {
                        lines, highlights, ..
                    } => {
                        let fence_h = lines.len().max(1) as f32 * 18.0 + 12.0;
                        ui.container(
                            Style::column()
                                .w_fill()
                                .h(fence_h)
                                .bg(code_bg)
                                .border(1, border)
                                .rounded(3)
                                .px(8)
                                .py(6)
                                .gap(0)
                                .overflow_hidden(),
                        )
                        .children(|ui| {
                            for (line_idx, line) in lines.iter().enumerate() {
                                let spans = highlights
                                    .get(line_idx)
                                    .map_or(&[][..], Vec::as_slice);
                                render_highlighted_hover_line(ui, line, spans, theme, fg);
                            }
                        });
                    }
                }
            }
        });
}

fn estimate_hover_height(blocks: &[PureCpuHoverBlock]) -> f32 {
    let mut h = 16.0_f32;
    let gap = 6.0_f32;
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            h += gap;
        }
        match block {
            PureCpuHoverBlock::Rule => h += 1.0,
            PureCpuHoverBlock::Paragraph(_) => h += 20.0,
            PureCpuHoverBlock::CodeFence { lines, .. } => {
                h += lines.len().max(1) as f32 * 18.0 + 12.0;
            }
        }
    }
    h
}

fn render_paragraph_runs(
    ui: &mut Ui<'_>,
    runs: &[StyledTextRun],
    default_fg: cpui::Color,
    inline_code_bg: cpui::Color,
) {
    ui.row()
        .w_fill()
        .h(20)
        .gap(0)
        .items_center()
        .overflow_hidden()
        .children(|ui| {
            for run in runs {
                if run.code {
                    ui.container(
                        Style::row()
                            .h(18)
                            .bg(inline_code_bg)
                            .rounded(2)
                            .px(3)
                            .items_center(),
                    )
                    .children(|ui| {
                        ui.text(run.text.as_str())
                            .mono()
                            .text_size(12)
                            .text_color(default_fg);
                    });
                } else {
                    let mut text = ui.text(run.text.as_str()).text_size(12).text_color(default_fg);
                    if run.bold {
                        text = text.font_semibold();
                    }
                    let _ = text;
                }
            }
        });
}

fn render_highlighted_hover_line(
    ui: &mut Ui<'_>,
    line: &str,
    spans: &[rscode_syntax::HighlightSpan],
    theme: &ThemePackage,
    default_fg: cpui::Color,
) {
    if line.is_empty() {
        ui.container(Style::row().w_fill().h(18).items_center())
            .children(|ui| {
                ui.text(" ").mono().text_size(12).text_color(default_fg);
            });
        return;
    }
    if spans.is_empty() {
        ui.container(Style::row().w_fill().h(18).items_center().overflow_hidden())
            .children(|ui| {
                ui.text(line)
                    .mono()
                    .text_size(12)
                    .truncate()
                    .w_fill()
                    .text_color(default_fg);
            });
        return;
    }
    let len = line.len();
    let mut cursor = 0_usize;
    ui.row()
        .w_fill()
        .h(18)
        .gap(0)
        .items_center()
        .overflow_hidden()
        .children(|ui| {
            for span in spans {
                let s = span.byte_range.start.min(len);
                let e = span.byte_range.end.min(len);
                if s >= e || !line.is_char_boundary(s) || !line.is_char_boundary(e) {
                    continue;
                }
                if s > cursor && line.is_char_boundary(cursor) {
                    ui.text(&line[cursor..s])
                        .mono()
                        .text_size(12)
                        .text_color(default_fg);
                }
                let st = theme.style_for(span.style_id);
                let color = st.fg.map_or(default_fg, to_cpui_color);
                let mut t = ui.text(&line[s..e]).mono().text_size(12).text_color(color);
                if st.bold {
                    t = t.font_semibold();
                }
                let _ = t;
                cursor = e;
            }
            if cursor < len && line.is_char_boundary(cursor) {
                ui.text(&line[cursor..len])
                    .mono()
                    .text_size(12)
                    .text_color(default_fg);
            }
        });
}

/// Renders the `Shift+F12` Find References floating popup overlay.
pub fn render_references_popup(
    ui: &mut Ui<'_>,
    state: &mut ReferencesPopupState,
    viewport: Rect,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ReferencesPopupAction {
    if !state.open {
        return ReferencesPopupAction::None;
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let fg = to_cpui_color(colors.quick_input_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let sel_bg = to_cpui_color(colors.quick_input_list_focus_bg);
    let sel_fg = to_cpui_color(colors.quick_input_list_focus_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);

    let popup_w = 560.0_f32.min((viewport.w - 24.0).max(280.0));
    let rows = state.items.len().clamp(1, 10);
    let popup_h = 30.0 + rows as f32 * 24.0 + 8.0;
    let (x, y) = crate::layout::clamp_overlay_to_viewport(
        viewport.x + (viewport.w - popup_w) * 0.5,
        viewport.y + 28.0,
        popup_w,
        popup_h,
        viewport,
        0.0,
    );
    let mut action = ReferencesPopupAction::None;

    ui.overlay(Place::At(x, y))
        .size(popup_w, popup_h)
        .bg(bg)
        .border(1, border)
        .rounded(6)
        .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .p(6)
        .gap(4)
        .children(|ui| {
            ui.row()
                .w_fill()
                .h(22)
                .px(6)
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.text(format_args!(
                        "References ({}) — {}",
                        state.items.len(),
                        state.title
                    ))
                    .text_size(11)
                    .font_semibold()
                    .truncate()
                    .w_fill()
                    .text_color(fg);
                    let (_, close_resp) = ui
                        .container(Style::row().size(20, 20).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "close", "×", 12.0, muted);
                        });
                    if close_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if close_resp.clicked() {
                        action = ReferencesPopupAction::Close;
                    }
                });

            if state.items.is_empty() {
                ui.container(Style::row().w_fill().h(24).px(8).items_center())
                    .children(|ui| {
                        ui.text("No references found.").text_sm().text_color(muted);
                    });
            } else {
                crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                    ui.column().w_fill().children(|ui| {
                        for (idx, item) in state.items.iter().enumerate() {
                            let is_sel = idx == state.selected;
                            let row_fg = if is_sel { sel_fg } else { fg };
                            let meta_fg = if is_sel { sel_fg.alpha(0.8) } else { muted };
                            let (_, resp) = ui.key(idx as u64, |ui| {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h(24)
                                        .px(8)
                                        .gap(8)
                                        .items_center()
                                        .justify_between()
                                        .overflow_hidden()
                                        .bg(if is_sel { sel_bg } else { transparent() }),
                                )
                                .hover(|s| if is_sel { s } else { s.bg(hover_bg) })
                                .children_with_response(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .gap(6)
                                            .items_center()
                                            .overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            "references",
                                            "↳",
                                            12.0,
                                            meta_fg,
                                        );
                                        ui.text(format_args!(
                                            "{}:{}:{}",
                                            item.display_path, item.line_1, item.col_1
                                        ))
                                        .text_size(12)
                                        .text_color(row_fg);
                                        if !item.preview.is_empty() {
                                            ui.text(item.preview.as_str())
                                                .mono()
                                                .text_size(11)
                                                .truncate()
                                                .w_fill()
                                                .text_color(meta_fg);
                                        }
                                    });
                                })
                            });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                state.selected = idx;
                                action = ReferencesPopupAction::Jump(idx);
                            }
                        }
                    });
                });
            }
        });

    action
}

/// Renders the inline `F2` Rename Symbol input overlay anchored near the caret.
pub fn render_rename_popup(
    ui: &mut Ui<'_>,
    state: &mut RenamePopupState,
    viewport: Rect,
    theme: &ThemePackage,
) -> RenamePopupAction {
    if !state.open {
        state.focused = false;
        return RenamePopupAction::None;
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let border = to_cpui_color(colors.focus_border);
    let muted = to_cpui_color(colors.tab_inactive_fg);

    let w = 260.0_f32.min((viewport.w - 8.0).max(180.0));
    let h = 48.0_f32;
    let (x, y) = crate::layout::anchor_overlay_near_caret(
        state.anchor_window_pos,
        state.anchor_line_h,
        (w, h),
        false,
        viewport,
        2.0,
    );

    let mut action = RenamePopupAction::None;
    ui.overlay(Place::At(x, y))
        .size(w, h)
        .bg(bg)
        .border(1, border)
        .rounded(4)
        .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .px(8)
        .py(6)
        .gap(2)
        .children(|ui| {
            let autofocus = state.autofocus_pending;
            state.autofocus_pending = false;
            let resp = crate::vsc_ui::VscTextInput::show(
                ui,
                &mut state.input,
                "New symbol name",
                0.0,
                autofocus,
            )
            .response;
            state.focused = resp.focused();
            if resp.focused() {
                if ui.take_key(Key::Enter) {
                    action = RenamePopupAction::Submit;
                } else if ui.take_key(Key::Escape) {
                    action = RenamePopupAction::Cancel;
                }
            }
            ui.text("Enter to Rename, Escape to Cancel")
                .text_size(10)
                .text_color(muted);
        });

    action
}
