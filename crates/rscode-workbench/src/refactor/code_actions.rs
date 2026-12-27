//! Pure-CPU CodeAction Quick Fix (`Cmd/Ctrl+.`) floating menu (`M6-AC2`).

use std::time::Instant;

use cpui::{CursorIcon, Key, Place, Rect, Style, Ui};
use cpui_render::{Font, Frame};
use lsp_types::CodeActionOrCommand;
use rscode_core::BufferId;
use rscode_lsp::LspRequestId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

const MAX_VISIBLE_ACTIONS: usize = 10;
const ROW_HEIGHT: f32 = 24.0;

/// User interaction emitted by the floating Quick Fix menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeActionMenuAction {
    /// No user interaction this frame.
    None,
    /// Execute/apply the action at index `idx`.
    Apply(usize),
    /// Dismiss the menu without modifying code.
    Close,
}

/// Normalized code action entry displayed in the Quick Fix menu.
#[derive(Clone, Debug)]
pub struct CodeActionEntry {
    /// Display title shown in the menu.
    pub title: String,
    /// Optional kind badge (e.g. `"quickfix"`, `"refactor"`).
    pub kind: Option<String>,
    /// Whether the server flagged this action as preferred.
    pub is_preferred: bool,
    /// Original LSP payload.
    pub raw: CodeActionOrCommand,
}

/// State backing the floating `Cmd/Ctrl+.` Quick Fix menu.
#[derive(Clone, Debug, Default)]
pub struct CodeActionMenuState {
    /// Whether the Quick Fix menu is currently visible (`WhenContext::CODE_ACTION_OPEN`).
    pub open: bool,
    /// Pending `textDocument/codeAction` request identifier.
    pub pending_req_id: Option<LspRequestId>,
    /// Buffer targeted by the active quick fix session.
    pub buffer_id: Option<BufferId>,
    /// Timestamp when the request was issued (for `< 25 ms` warm latency tracking).
    pub requested_at: Option<Instant>,
    /// Last measured request-to-display latency in milliseconds.
    pub last_latency_ms: Option<f64>,
    /// Resolved code action candidates.
    pub entries: Vec<CodeActionEntry>,
    /// Currently highlighted row index.
    pub selected: usize,
    /// Window-space anchor `(x, y)` of the caret.
    pub anchor_window_pos: (f32, f32),
    /// Caret line height.
    pub anchor_line_h: f32,
}

impl CodeActionMenuState {
    /// Marks a new `textDocument/codeAction` request as in flight.
    pub fn begin_request(
        &mut self,
        req_id: LspRequestId,
        buffer_id: BufferId,
        anchor_window_pos: (f32, f32),
        anchor_line_h: f32,
    ) {
        self.pending_req_id = Some(req_id);
        self.buffer_id = Some(buffer_id);
        self.requested_at = Some(Instant::now());
        self.anchor_window_pos = anchor_window_pos;
        self.anchor_line_h = anchor_line_h;
    }

    /// Populates the menu with resolved LSP actions and records warm latency.
    pub fn set_actions(&mut self, req_id: LspRequestId, actions: Vec<CodeActionOrCommand>) {
        if self.pending_req_id != Some(req_id) {
            return;
        }
        self.pending_req_id = None;
        self.last_latency_ms = self
            .requested_at
            .take()
            .map(|t| t.elapsed().as_secs_f64() * 1000.0);

        if actions.is_empty() {
            self.close();
            return;
        }

        let mut entries: Vec<CodeActionEntry> = actions
            .into_iter()
            .map(|raw| match &raw {
                CodeActionOrCommand::CodeAction(ca) => CodeActionEntry {
                    title: ca.title.clone(),
                    kind: ca.kind.as_ref().map(|k| k.as_str().to_owned()),
                    is_preferred: ca.is_preferred.unwrap_or(false),
                    raw,
                },
                CodeActionOrCommand::Command(cmd) => CodeActionEntry {
                    title: cmd.title.clone(),
                    kind: Some("command".to_owned()),
                    is_preferred: false,
                    raw,
                },
            })
            .collect();
        // Sort preferred quick fixes to the top.
        entries.sort_by_key(|e| !e.is_preferred);
        self.entries = entries;
        self.selected = 0;
        self.open = true;
    }

    /// Moves selection down one row.
    pub fn select_next(&mut self) {
        if !self.entries.is_empty() {
            self.selected = (self.selected + 1) % self.entries.len();
        }
    }

    /// Moves selection up one row.
    pub fn select_prev(&mut self) {
        if !self.entries.is_empty() {
            let len = self.entries.len();
            self.selected = (self.selected + len - 1) % len;
        }
    }

    /// Closes the menu and clears transient state.
    pub fn close(&mut self) {
        self.open = false;
        self.pending_req_id = None;
        self.buffer_id = None;
        self.requested_at = None;
        self.entries.clear();
        self.selected = 0;
    }
}

/// Extracts an LSP [`lsp_types::WorkspaceEdit`] from a [`CodeActionOrCommand`], if present.
#[must_use]
pub fn extract_workspace_edit(raw: &CodeActionOrCommand) -> Option<&lsp_types::WorkspaceEdit> {
    match raw {
        CodeActionOrCommand::CodeAction(ca) => ca.edit.as_ref(),
        CodeActionOrCommand::Command(_) => None,
    }
}

/// Renders the floating Quick Fix menu anchored near the caret and clamped inside `viewport`.
pub fn render_code_action_menu(
    ui: &mut Ui<'_>,
    state: &mut CodeActionMenuState,
    viewport: Rect,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> CodeActionMenuAction {
    if !state.open || state.entries.is_empty() {
        return CodeActionMenuAction::None;
    }

    if ui.take_key(Key::Escape) {
        return CodeActionMenuAction::Close;
    }
    if ui.take_key(Key::Down) {
        state.select_next();
    }
    if ui.take_key(Key::Up) {
        state.select_prev();
    }
    if ui.take_key(Key::Enter) {
        return CodeActionMenuAction::Apply(state.selected);
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let fg = to_cpui_color(colors.quick_input_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let sel_bg = to_cpui_color(colors.quick_input_list_focus_bg);
    let sel_fg = to_cpui_color(colors.quick_input_list_focus_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let bulb_color = to_cpui_color(theme.colors.light_bulb_fg);

    let visible = state.entries.len().min(MAX_VISIBLE_ACTIONS);
    let popup_w = 380.0_f32.min((viewport.w - 8.0).max(220.0));
    let popup_h = visible as f32 * ROW_HEIGHT + 6.0;

    let (x, y) = crate::layout::anchor_overlay_near_caret(
        state.anchor_window_pos,
        state.anchor_line_h,
        (popup_w, popup_h),
        false,
        viewport,
        2.0,
    );

    let mut action = CodeActionMenuAction::None;
    ui.overlay(Place::At(x, y))
        .size(popup_w, popup_h)
        .bg(bg)
        .border(1, border)
        .rounded(4)
        .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .py(3)
        .children(|ui| {
            for (idx, entry) in state.entries.iter().take(MAX_VISIBLE_ACTIONS).enumerate() {
                let is_sel = idx == state.selected;
                let row_fg = if is_sel { sel_fg } else { fg };
                let row_muted = if is_sel { sel_fg.alpha(0.8) } else { muted };
                let (_, resp) = ui.key(idx as u64, |ui| {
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
                                    if entry.is_preferred {
                                        "lightbulb-autofix"
                                    } else {
                                        "light-bulb"
                                    },
                                    "💡",
                                    13.0,
                                    if is_sel { sel_fg } else { bulb_color },
                                );
                                ui.text(entry.title.as_str())
                                    .text_size(12)
                                    .truncate()
                                    .w_fill()
                                    .text_color(row_fg);
                            });
                        if let Some(kind) = &entry.kind {
                            ui.text(kind.as_str())
                                .text_size(10)
                                .truncate()
                                .text_color(row_muted);
                        }
                    })
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    state.selected = idx;
                    action = CodeActionMenuAction::Apply(idx);
                }
            }
        });

    action
}

/// Draws a subtle gutter lightbulb glyph on `active_line` when diagnostics exist on that line.
#[allow(clippy::too_many_arguments)]
pub fn paint_gutter_lightbulb(
    frame: &mut Frame<'_>,
    rect: Rect,
    line_count: u32,
    active_line: u32,
    visible_lines: &[(u32, u32)],
    scroll_y: f32,
    cell_w: f32,
    theme: &ThemePackage,
) {
    let Some(&(display_row, _)) = visible_lines.iter().find(|&&(_, l)| l == active_line) else {
        return;
    };
    let Some(bulb) = crate::vsc_ui::codicon_glyph("light-bulb") else { return };
    let font = Font::new(crate::vsc_ui::active_codicon_font(), 16.0);
    let metrics = frame.metrics(font);
    let layout = crate::editor_canvas::EditorLayout::compute(line_count.max(1), cell_w);
    let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
    if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
        return;
    }
    let baseline = row_y + ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).round();
    let bulb_fg = to_cpui_color(theme.colors.light_bulb_fg);
    let gutter_clip = Rect::new(rect.x, rect.y, layout.gutter_w.min(rect.w), rect.h);
    let x = rect.x + layout.diff_bar_x + crate::editor_canvas::GUTTER_DIFF_W + 1.0;
    frame.within(rect, |frame| {
        frame.cell_char(font, (x, baseline), font.size, 1, bulb, bulb_fg, gutter_clip);
    });
}
