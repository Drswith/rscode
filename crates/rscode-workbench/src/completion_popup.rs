//! Pure-CPU cursor-following LSP completion popup (`M4-AC2`).

use std::time::Instant;

use cpui::{CursorIcon, Place, Style, Ui};
use lsp_types::{CompletionItem, CompletionItemKind};
use rscode_core::BufferId;
use rscode_lsp::LspRequestId;
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

const MAX_VISIBLE_ITEMS: usize = 10;
const ROW_HEIGHT: f32 = 22.0;

/// Action emitted by the completion popup overlay during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionPopupAction {
    /// No user interaction this frame.
    None,
    /// Accept the item at `original_index` inside [`CompletionPopupState::items`].
    Accept(usize),
    /// Dismiss the popup without applying any edit.
    Close,
}

/// Pre-indexed completion candidate backed by the original LSP [`CompletionItem`].
#[derive(Clone, Debug)]
pub struct CompletionItemEntry {
    /// Original LSP completion payload (including `text_edit` and `additional_text_edits`).
    pub item: CompletionItem,
    /// Lowercase text matched against the fuzzy filter query.
    pub filter_lower: String,
    /// Resolved Codicon glyph name mapped from `item.kind`.
    pub icon_name: &'static str,
    /// Accent color for the kind icon.
    pub icon_color: Rgba8,
}

/// State backing the floating `Ctrl+Space` / trigger-character completion widget.
#[derive(Clone, Debug, Default)]
pub struct CompletionPopupState {
    /// Whether the popup is currently visible.
    pub open: bool,
    /// In-flight completion request awaiting a response from `LspSupervisor`.
    pub pending_req_id: Option<LspRequestId>,
    /// Buffer that owns the active completion session.
    pub buffer_id: Option<BufferId>,
    /// Char index where completion was triggered (used to compute the typed prefix filter).
    pub trigger_char_idx: usize,
    /// Timestamp when the current request was sent (for warm-latency telemetry).
    pub requested_at: Option<Instant>,
    /// All items returned by the server for the current session.
    pub items: Vec<CompletionItemEntry>,
    /// Indices into `items` matching `filter`, ordered by fuzzy match score.
    pub filtered_indices: Vec<usize>,
    /// Active fuzzy prefix filter text typed after `trigger_char_idx`.
    pub filter: String,
    /// Selected row index inside `filtered_indices`.
    pub selected: usize,
    /// First visible row inside `filtered_indices`.
    pub scroll_offset: usize,
    /// Window-space anchor point `(x, y)` of the caret where the popup attaches.
    pub anchor_window_pos: (f32, f32),
    /// Caret line height at the anchor point.
    pub anchor_line_h: f32,
}

impl CompletionPopupState {
    /// Marks a new completion request as in flight for `buffer_id`.
    pub fn begin_request(
        &mut self,
        req_id: LspRequestId,
        buffer_id: BufferId,
        trigger_char_idx: usize,
        anchor_window_pos: (f32, f32),
        anchor_line_h: f32,
    ) {
        self.pending_req_id = Some(req_id);
        self.buffer_id = Some(buffer_id);
        self.trigger_char_idx = trigger_char_idx;
        self.requested_at = Some(Instant::now());
        self.anchor_window_pos = anchor_window_pos;
        self.anchor_line_h = anchor_line_h;
    }

    /// Populates the popup with resolved LSP items and returns elapsed request latency (ms).
    pub fn set_items(
        &mut self,
        req_id: LspRequestId,
        items: Vec<CompletionItem>,
        current_filter: String,
        is_dark: bool,
    ) -> Option<f64> {
        if self.pending_req_id != Some(req_id) {
            return None;
        }
        self.pending_req_id = None;
        let latency_ms = self
            .requested_at
            .take()
            .map(|t| t.elapsed().as_secs_f64() * 1000.0);

        if items.is_empty() {
            self.close();
            return latency_ms;
        }

        self.items = items
            .into_iter()
            .map(|item| {
                let raw_filter = item
                    .filter_text
                    .as_deref()
                    .unwrap_or(item.label.as_str());
                let (icon_name, icon_color) = completion_kind_codicon(item.kind, is_dark);
                CompletionItemEntry {
                    filter_lower: raw_filter.to_ascii_lowercase(),
                    item,
                    icon_name,
                    icon_color,
                }
            })
            .collect();
        self.filter = current_filter;
        self.recompute_filter();
        self.open = !self.filtered_indices.is_empty();
        latency_ms
    }

    /// Updates the fuzzy prefix filter and closes the popup if no candidates match.
    pub fn update_filter(&mut self, filter: String) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.recompute_filter();
        if self.filtered_indices.is_empty() {
            self.open = false;
        }
    }

    /// Moves selection down one row (wrapping around).
    pub fn select_next(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.filtered_indices.len();
        self.ensure_selected_visible();
    }

    /// Moves selection up one row (wrapping around).
    pub fn select_prev(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let len = self.filtered_indices.len();
        self.selected = (self.selected + len - 1) % len;
        self.ensure_selected_visible();
    }

    /// Returns the original index into `items` for the currently selected filtered row.
    #[must_use]
    pub fn selected_item_index(&self) -> Option<usize> {
        self.filtered_indices.get(self.selected).copied()
    }

    /// Closes the popup and clears transient session state.
    pub fn close(&mut self) {
        self.open = false;
        self.pending_req_id = None;
        self.buffer_id = None;
        self.requested_at = None;
        self.items.clear();
        self.filtered_indices.clear();
        self.filter.clear();
        self.selected = 0;
        self.scroll_offset = 0;
    }

    fn recompute_filter(&mut self) {
        let needle = self.filter.to_ascii_lowercase();
        if needle.is_empty() {
            self.filtered_indices = (0..self.items.len()).collect();
        } else {
            let mut scored: Vec<(i32, usize)> = self
                .items
                .iter()
                .enumerate()
                .filter_map(|(idx, entry)| {
                    fuzzy_prefix_score(&entry.filter_lower, &needle).map(|score| (score, idx))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            self.filtered_indices = scored.into_iter().map(|(_, idx)| idx).collect();
        }
        self.selected = 0;
        self.scroll_offset = 0;
    }

    fn ensure_selected_visible(&mut self) {
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if self.selected >= self.scroll_offset + MAX_VISIBLE_ITEMS {
            self.scroll_offset = self.selected + 1 - MAX_VISIBLE_ITEMS;
        }
    }
}

/// Fast VS Code-like fuzzy prefix score returning `None` if `needle` is not a subsequence.
#[must_use]
pub fn fuzzy_prefix_score(haystack_lower: &str, needle_lower: &str) -> Option<i32> {
    if needle_lower.is_empty() {
        return Some(0);
    }
    if haystack_lower == needle_lower {
        return Some(1000);
    }
    if haystack_lower.starts_with(needle_lower) {
        return Some(800 - (haystack_lower.len() as i32));
    }
    let mut score = 0_i32;
    let mut prev_match: Option<usize> = None;
    let mut chars = haystack_lower.char_indices();
    for nc in needle_lower.chars() {
        let mut found = None;
        for (idx, hc) in chars.by_ref() {
            if hc == nc {
                found = Some(idx);
                break;
            }
        }
        let idx = found?;
        if let Some(prev) = prev_match {
            if idx == prev + 1 {
                score += 12;
            } else {
                score += 2;
            }
        } else if idx == 0 {
            score += 20;
        } else {
            score += 5;
        }
        prev_match = Some(idx);
    }
    Some(score - (haystack_lower.len() as i32).min(40))
}

/// Maps an LSP [`CompletionItemKind`] to a Codicon name and VS Code symbol color.
#[must_use]
pub fn completion_kind_codicon(
    kind: Option<CompletionItemKind>,
    is_dark: bool,
) -> (&'static str, Rgba8) {
    let blue = if is_dark {
        Rgba8::rgb(0x75BEFF)
    } else {
        Rgba8::rgb(0x007ACC)
    };
    let purple = if is_dark {
        Rgba8::rgb(0xB180D7)
    } else {
        Rgba8::rgb(0x652D90)
    };
    let orange = if is_dark {
        Rgba8::rgb(0xEE9D28)
    } else {
        Rgba8::rgb(0xD67E00)
    };
    let green = if is_dark {
        Rgba8::rgb(0x89D185)
    } else {
        Rgba8::rgb(0x388A34)
    };
    let muted = if is_dark {
        Rgba8::rgb(0xCCCCCC)
    } else {
        Rgba8::rgb(0x424242)
    };

    match kind {
        Some(CompletionItemKind::METHOD | CompletionItemKind::FUNCTION | CompletionItemKind::CONSTRUCTOR) => {
            ("symbol-method", purple)
        }
        Some(CompletionItemKind::FIELD | CompletionItemKind::PROPERTY) => ("symbol-field", blue),
        Some(CompletionItemKind::VARIABLE) => ("symbol-variable", blue),
        Some(CompletionItemKind::CLASS) => ("symbol-class", orange),
        Some(CompletionItemKind::INTERFACE) => ("symbol-interface", blue),
        Some(CompletionItemKind::STRUCT) => ("symbol-structure", orange),
        Some(CompletionItemKind::MODULE) => ("symbol-namespace", muted),
        Some(CompletionItemKind::ENUM) => ("symbol-enum", orange),
        Some(CompletionItemKind::ENUM_MEMBER) => ("symbol-enum-member", blue),
        Some(CompletionItemKind::KEYWORD) => ("symbol-keyword", muted),
        Some(CompletionItemKind::CONSTANT) => ("symbol-constant", blue),
        Some(CompletionItemKind::SNIPPET) => ("symbol-snippet", green),
        Some(CompletionItemKind::TYPE_PARAMETER) => ("symbol-type-parameter", blue),
        Some(CompletionItemKind::TEXT) => ("symbol-text", muted),
        Some(CompletionItemKind::FILE) => ("file", muted),
        Some(CompletionItemKind::FOLDER) => ("folder", muted),
        _ => ("symbol-misc", muted),
    }
}

/// Renders the cursor-following pure-CPU completion popup overlay.
pub fn render_completion_popup(
    ui: &mut Ui<'_>,
    state: &mut CompletionPopupState,
    window_size: (f32, f32),
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> CompletionPopupAction {
    if !state.open || state.filtered_indices.is_empty() {
        return CompletionPopupAction::None;
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let fg = to_cpui_color(colors.quick_input_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let sel_bg = to_cpui_color(colors.quick_input_list_focus_bg);
    let sel_fg = to_cpui_color(colors.quick_input_list_focus_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);

    let total = state.filtered_indices.len();
    let visible_count = total.min(MAX_VISIBLE_ITEMS);
    let popup_w = 340.0_f32.min((window_size.0 - 24.0).max(200.0));
    let popup_h = visible_count as f32 * ROW_HEIGHT + 4.0;

    let mut x = state.anchor_window_pos.0;
    let mut y = state.anchor_window_pos.1 + state.anchor_line_h + 2.0;
    if x + popup_w > window_size.0 - 8.0 {
        x = (window_size.0 - popup_w - 8.0).max(8.0);
    }
    if y + popup_h > window_size.1 - 26.0 {
        let above = state.anchor_window_pos.1 - popup_h - 2.0;
        if above >= 36.0 {
            y = above;
        }
    }
    x = x.max(8.0);
    y = y.max(36.0);

    let start = state
        .scroll_offset
        .min(total.saturating_sub(visible_count));
    let end = (start + visible_count).min(total);
    let mut action = CompletionPopupAction::None;

    ui.overlay(Place::At(x, y))
        .size(popup_w, popup_h)
        .bg(bg)
        .border(1, border)
        .rounded(4)
        .shadow_md()
        .py(2)
        .children(|ui| {
            for view_idx in start..end {
                let orig_idx = state.filtered_indices[view_idx];
                let entry = &state.items[orig_idx];
                let is_sel = view_idx == state.selected;
                let row_fg = if is_sel { sel_fg } else { fg };
                let row_detail_fg = if is_sel { sel_fg.alpha(0.8) } else { muted };
                let detail = entry
                    .item
                    .detail
                    .as_deref()
                    .unwrap_or_default();

                let (_, resp) = ui.key(orig_idx as u64, |ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(ROW_HEIGHT)
                            .px(8)
                            .gap(6)
                            .items_center()
                            .justify_between()
                            .overflow_hidden()
                            .bg(if is_sel { sel_bg } else { transparent() }),
                    )
                    .hover(|s| if is_sel { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        ui.container(Style::row().w_fill().gap(6).items_center().overflow_hidden())
                            .children(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    entry.icon_name,
                                    "•",
                                    14.0,
                                    if is_sel {
                                        sel_fg
                                    } else {
                                        to_cpui_color(entry.icon_color)
                                    },
                                );
                                ui.text(entry.item.label.as_str())
                                    .mono()
                                    .text_size(12)
                                    .truncate()
                                    .w_fill()
                                    .text_color(row_fg);
                            });
                        if !detail.is_empty() {
                            ui.text(detail)
                                .text_size(11)
                                .truncate()
                                .text_color(row_detail_fg);
                        }
                    })
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    state.selected = view_idx;
                    action = CompletionPopupAction::Accept(orig_idx);
                }
            }
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_prefix_filter_ranks_exact_and_prefix_first() {
        let mut popup = CompletionPopupState::default();
        let items = vec![
            CompletionItem {
                label: "my_foo_bar".into(),
                kind: Some(CompletionItemKind::FUNCTION),
                ..Default::default()
            },
            CompletionItem {
                label: "println".into(),
                kind: Some(CompletionItemKind::FUNCTION),
                ..Default::default()
            },
            CompletionItem {
                label: "print_line".into(),
                kind: Some(CompletionItemKind::METHOD),
                ..Default::default()
            },
        ];
        popup.begin_request(LspRequestId(1), BufferId(1), 0, (100.0, 100.0), 20.0);
        let _ = popup.set_items(LspRequestId(1), items, "pri".into(), true);
        assert!(popup.open);
        assert_eq!(popup.filtered_indices.len(), 2);
        let top = &popup.items[popup.selected_item_index().unwrap()].item.label;
        assert!(top.starts_with("print"));
    }
}
