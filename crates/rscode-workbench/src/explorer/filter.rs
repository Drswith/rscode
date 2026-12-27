//! Reusable tree/list `TypeNavigation` (`800ms` reset) and Explorer `Cmd/Ctrl+Alt+F` (`F3`)
//! inline filter overlay (`Highlight` | `Filter` dual mode + `Escape` state restore)
//! (`ADR-0007` Decision D / `DRS-339`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{CursorIcon, Key, KeyCode, Style, Ui};
use rscode_theme::{VsCodeIconTheme, WorkbenchColors};

use crate::vsc_ui::VscTextInput;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Idle interval after which typed `TypeNavigation` prefix buffer resets automatically.
pub const TYPE_NAV_RESET: Duration = Duration::from_millis(800);

/// Mode controlling how the Explorer inline filter overlay displays matching nodes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeFilterMode {
    /// Keep tree structure intact, highlight matching substrings, and show match count badges on
    /// collapsed folders.
    #[default]
    Highlight,
    /// Auto-expand ancestors and display only nodes on matching paths.
    Filter,
}

impl TreeFilterMode {
    /// Toggles between `Highlight` and `Filter`.
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Highlight => Self::Filter,
            Self::Filter => Self::Highlight,
        }
    }

    /// Short pill label rendered in the filter overlay.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Highlight => "Highlight",
            Self::Filter => "Filter",
        }
    }
}

/// Reusable prefix jump state for focused trees and tables (Explorer & Keyboard Shortcuts).
#[derive(Clone, Debug, Default)]
pub struct TypeNavState {
    buffer: String,
    last_key_at: Option<Instant>,
}

impl PartialEq for TypeNavState {
    fn eq(&self, other: &Self) -> bool {
        self.buffer == other.buffer
    }
}

impl Eq for TypeNavState {}

impl TypeNavState {
    /// Creates an empty `TypeNavState`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current active prefix buffer (empty when cleared).
    #[must_use]
    pub fn buffer(&self) -> &str {
        &self.buffer
    }

    /// Clears the prefix buffer immediately.
    pub fn clear(&mut self) {
        self.buffer.clear();
        self.last_key_at = None;
    }

    /// Appends `ch` at timestamp `now`, resetting the buffer if more than `800ms` elapsed.
    /// Returns the active lowercase prefix to match against row labels.
    pub fn push_char_at(&mut self, ch: char, now: Instant) -> &str {
        if let Some(prev) = self.last_key_at
            && now.duration_since(prev) > TYPE_NAV_RESET
        {
            self.buffer.clear();
        }
        self.last_key_at = Some(now);
        for lc in ch.to_lowercase() {
            self.buffer.push(lc);
        }
        &self.buffer
    }

    /// Polls printable unmodified character keys from `ui`, updating the buffer and returning
    /// `Some(prefix)` when a jump should occur.
    pub fn poll_ui(&mut self, ui: &mut Ui<'_>, now: Instant) -> Option<String> {
        let mut pushed = false;
        let shortcuts = ui.input().shortcuts.clone();
        for sc in shortcuts {
            if sc.mods.cmd || sc.mods.ctrl || sc.mods.alt {
                continue;
            }
            if let KeyCode::Char(c) = sc.key
                && !c.is_control()
                && !c.is_whitespace()
            {
                let _ = self.push_char_at(c, now);
                pushed = true;
            }
        }
        if !pushed {
            for ch in ui.input().text.chars() {
                if !ch.is_control() && !(ch == ' ' && self.buffer.is_empty()) {
                    let _ = self.push_char_at(ch, now);
                    pushed = true;
                }
            }
        }
        pushed.then(|| self.buffer.clone())
    }
}

/// Finds the first row whose label starts with `prefix` (case-insensitive), falling back to a
/// substring match when no prefix match exists.
#[must_use]
pub fn find_type_nav_match<'a>(
    labels: impl IntoIterator<Item = &'a str> + Clone,
    prefix: &str,
) -> Option<usize> {
    let needle = prefix.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let mut contains_fallback = None;
    for (idx, label) in labels.into_iter().enumerate() {
        let lower = label.to_ascii_lowercase();
        if lower.starts_with(&needle) {
            return Some(idx);
        }
        if contains_fallback.is_none() && lower.contains(&needle) {
            contains_fallback = Some(idx);
        }
    }
    contains_fallback
}

/// Finds the byte range `(start, end)` of the first case-insensitive match of `query` in `text`.
#[must_use]
pub fn match_highlight_span(text: &str, query: &str) -> Option<(usize, usize)> {
    let needle = query.trim();
    if needle.is_empty() {
        return None;
    }
    let start = text
        .as_bytes()
        .windows(needle.len())
        .position(|part| part.eq_ignore_ascii_case(needle.as_bytes()))?;
    let end = start + needle.len();
    if text.is_char_boundary(start) && text.is_char_boundary(end) {
        Some((start, end))
    } else {
        None
    }
}

/// Returns `true` if `Cmd/Ctrl+Alt+F` or `F3` was pressed this frame.
#[must_use]
pub fn filter_shortcut_pressed(ui: &Ui<'_>) -> bool {
    if ui.key_pressed(Key::F3) {
        return true;
    }
    ui.input().shortcuts.iter().any(|s| {
        matches!(s.key, KeyCode::Char('f' | 'F'))
            && s.mods.alt
            && (s.mods.cmd || s.mods.ctrl)
            && !s.mods.shift
    })
}

/// State for the compact inline Explorer filter overlay (`Cmd/Ctrl+Alt+F` / `F3`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeFilterState {
    /// Whether the inline filter overlay is visible.
    pub open: bool,
    /// Current filter query string.
    pub query: String,
    /// Active display mode (`Highlight` vs `Filter`).
    pub mode: TreeFilterMode,
    /// Saved expanded paths captured when opening the overlay (restored on `Escape`).
    pub saved_expanded: Option<Vec<PathBuf>>,
    /// Saved vertical scroll position captured when opening the overlay (restored on `Escape`).
    pub saved_scroll_y: Option<f32>,
    /// One-shot autofocus request for the filter input box.
    pub autofocus_pending: bool,
}

impl TreeFilterState {
    /// Opens the filter overlay, snapshotting prior expansion & scroll state for `Escape` restore.
    pub fn open_overlay(&mut self, expanded_snapshot: Vec<PathBuf>, scroll_y: f32) {
        if !self.open {
            self.saved_expanded = Some(expanded_snapshot);
            self.saved_scroll_y = Some(scroll_y);
        }
        self.open = true;
        self.autofocus_pending = true;
    }

    /// Closes the filter overlay and returns `(saved_expanded, saved_scroll_y)` to restore.
    pub fn close_and_restore(&mut self) -> (Option<Vec<PathBuf>>, Option<f32>) {
        self.open = false;
        self.query.clear();
        self.autofocus_pending = false;
        (self.saved_expanded.take(), self.saved_scroll_y.take())
    }
}

/// Action emitted by rendering the inline filter overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOverlayAction {
    /// No action.
    None,
    /// Close overlay and restore prior expansion/scroll state.
    CloseAndRestore,
    /// Toggle between `Highlight` and `Filter`.
    ToggleMode,
}

/// Renders the compact inline `VscTextInput` filter overlay in the Explorer top-right.
pub fn render_tree_filter_overlay(
    ui: &mut Ui<'_>,
    filter: &mut TreeFilterState,
    match_count: usize,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> FilterOverlayAction {
    if !filter.open {
        return FilterOverlayAction::None;
    }
    let pal = crate::vsc_ui::VscPalette::current();
    let bg = pal.editor_widget_bg;
    let border = to_cpui_color(colors.widget_border);
    let fg = to_cpui_color(colors.side_bar_fg);
    let icon_fg = to_cpui_color(colors.icon_fg);
    let accent = pal.input_opt_active_border;
    let hover_bg = to_cpui_color(colors.list_hover_bg);

    let mut action = FilterOverlayAction::None;
    // Upstream `tree.css:76-119`: top-right `.monaco-tree-type-filter` pill (`188x31`, bottom `4px` radius).
    ui.container(
        Style::row()
            .w_fill()
            .pl(6.0)
            .pr(if pal.modern_ui { 11 } else { 9 })
            // The Modern pane already reserves the top card stroke.
            .h(if pal.modern_ui { 29 } else { 30 })
            .justify_end(),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w(188.0)
                .h(31.0)
                .p(4.0)
                .gap(4.0)
                .rounded_b(4.0)
                .items_center()
                .bg(bg)
                .border(1, border)
                // abstractTree.ts: 0 0 8px 2px listFilterWidget.shadow.
                .box_shadow(cpui::BoxShadow::new(8, pal.widget_shadow).spread(2)),
        )
        .children(|ui| {
            let autofocus = filter.autofocus_pending;
            filter.autofocus_pending = false;
            let is_filter = filter.mode == TreeFilterMode::Filter;
            // The tree routes typing to its overlay even when native input focus is lost.
            let out = VscTextInput::show_inner(
                ui,
                &mut filter.query,
                "Filter",
                0.0,
                23.0,
                autofocus,
                Some(crate::vsc_ui::text_input::focused_input_border(&pal)),
                &[],
                |ui, _| {
                    // findInput.css: controls are inset 2px from the input edge.
                    ui.row().pr(2).gap(2).items_center().children(|ui| {
                        let (_, mode_resp) = ui
                            .container(
                                Style::row()
                                    .size(20, 20)
                                    .rounded(3)
                                    .center()
                                    .bg(if is_filter {
                                        pal.input_opt_active_bg
                                    } else {
                                        crate::transparent()
                                    })
                                    .border(
                                        1,
                                        if is_filter {
                                            accent
                                        } else {
                                            crate::transparent()
                                        },
                                    ),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "list-filter", "≡", 16.0, fg);
                            });
                        if mode_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if mode_resp.clicked() {
                            action = FilterOverlayAction::ToggleMode;
                        }
                        ui.container(
                            Style::row()
                                .size(20, 20)
                                .rounded(3)
                                .bg(pal.input_opt_active_bg)
                                .border(1, accent) // toggle.ts:236 checked option
                                .center(),
                        )
                        .children(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                "search-fuzzy",
                                "⌕",
                                16.0,
                                pal.input_opt_active_fg,
                            );
                        });
                    });
                },
            );
            if autofocus {
                ui.focus(&out.response);
            }
            if !out.response.focused() {
                if !ui.input().command {
                    for ch in ui.input().text.chars() {
                        if !ch.is_control() {
                            filter.query.push(ch);
                        }
                    }
                }
            } else if ui.take_key(Key::Escape) {
                action = FilterOverlayAction::CloseAndRestore;
            }

            let (_, close_resp) = ui
                .container(Style::row().size(20, 20).rounded(3).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "close", "×", 16.0, icon_fg);
                });
            if close_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if close_resp.clicked() {
                action = FilterOverlayAction::CloseAndRestore;
            }
            let _ = match_count;
        });
    });
    action
}
