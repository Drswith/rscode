//! Enhanced pure-CPU nested `Outline` view (`ADR-0005` Decision F, `DRS-328`).
//!
//! Fuses hierarchical LSP `documentSymbol` data with `tree-sitter` breadcrumbs (and seeded
//! outline fallback), supporting nested collapse/expand, `Follow Cursor`, `Filter on Type`,
//! and 3-way sorting (`Position` | `Name` | `Category`) with zero steady-frame allocations.

pub mod render;
pub mod sort;
pub mod tree;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use cpui::{Style, Ui};
use lsp_types::DocumentSymbol;

pub use render::render_outline_toolbar;
pub(crate) use render::render_preview_sidebar_view;
pub use sort::{OutlineSortMode, filter_outline_nodes, sort_outline_nodes, symbol_category_rank};
pub use tree::{
    OutlineDisplayRow, OutlineNode, find_follow_cursor_row, flatten_outline_tree,
    fuse_outline_sources, nodes_from_lsp, nodes_from_seeded, nodes_from_syntax,
};

use crate::WorkbenchApp;
use crate::editor_groups::EditorGroup;

/// User interaction emitted by rendering the `Outline` view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineViewAction {
    /// No action this frame.
    None,
    /// Jump the active editor cursor to a 1-based line number.
    JumpToLine(u32),
    /// Toggle collapse/expand state of a parent symbol node ID.
    ToggleCollapse(u64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct OutlineCacheKey {
    tab_id: u64,
    syntax_version: u64,
    lsp_rev: u64,
    sort_mode: u8,
    filter_rev: u64,
    collapse_rev: u64,
    symbol_count: usize,
}

/// Stateful controller & zero-alloc display cache for the `Outline` view.
#[derive(Clone, Debug)]
pub struct OutlineViewState {
    /// Auto-highlight and scroll to the symbol containing the active cursor.
    pub follow_cursor: bool,
    /// Whether the inline `Filter on Type` input box is visible.
    pub filter_visible: bool,
    /// Active case-insensitive substring filter query.
    pub filter_query: String,
    /// Current sorting mode (`Position` default | `Name` | `Category`).
    pub sort_mode: OutlineSortMode,
    /// Collapsed parent symbol node IDs.
    pub collapsed: HashSet<u64>,
    /// Optional hierarchical LSP `documentSymbol` snapshots keyed by workspace-relative path.
    lsp_symbols: HashMap<PathBuf, Vec<DocumentSymbol>>,
    lsp_rev: u64,
    filter_rev: u64,
    collapse_rev: u64,
    cache_key: OutlineCacheKey,
    cached_rows: Vec<OutlineDisplayRow>,
    last_scroll_row: Option<usize>,
}

impl Default for OutlineViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl OutlineViewState {
    /// Creates a new `OutlineViewState` with `Follow Cursor` enabled and `Position` sorting.
    #[must_use]
    pub fn new() -> Self {
        Self {
            follow_cursor: true,
            filter_visible: false,
            filter_query: String::new(),
            sort_mode: OutlineSortMode::Position,
            collapsed: HashSet::new(),
            lsp_symbols: HashMap::new(),
            lsp_rev: 0,
            filter_rev: 0,
            collapse_rev: 0,
            cache_key: OutlineCacheKey::default(),
            cached_rows: Vec::new(),
            last_scroll_row: None,
        }
    }

    /// Supplies hierarchical LSP `textDocument/documentSymbol` results for `rel_path`.
    pub fn set_lsp_symbols(&mut self, rel_path: PathBuf, symbols: Vec<DocumentSymbol>) {
        self.lsp_symbols.insert(rel_path, symbols);
        self.lsp_rev = self.lsp_rev.wrapping_add(1);
    }

    /// Clears LSP symbols for `rel_path` (falling back cleanly to `tree-sitter` symbols).
    pub fn clear_lsp_symbols(&mut self, rel_path: &Path) {
        if self.lsp_symbols.remove(rel_path).is_some() {
            self.lsp_rev = self.lsp_rev.wrapping_add(1);
        }
    }

    /// Sets the active sorting mode (`Position` | `Name` | `Category`).
    pub fn set_sort_mode(&mut self, mode: OutlineSortMode) {
        if self.sort_mode != mode {
            self.sort_mode = mode;
        }
    }

    /// Sets the active filter string and invalidates the flattened row cache.
    pub fn set_filter_query(&mut self, query: impl Into<String>) {
        let next = query.into();
        if self.filter_query != next {
            self.filter_query = next;
            self.filter_rev = self.filter_rev.wrapping_add(1);
        }
    }

    /// Bumps the filter revision after in-place mutation of `filter_query`.
    pub fn bump_filter_rev(&mut self) {
        self.filter_rev = self.filter_rev.wrapping_add(1);
    }

    /// Toggles collapsed state for parent symbol `id`.
    pub fn toggle_collapsed(&mut self, id: u64) {
        if !self.collapsed.remove(&id) {
            self.collapsed.insert(id);
        }
        self.collapse_rev = self.collapse_rev.wrapping_add(1);
    }

    /// Collapses every expandable node currently cached.
    pub fn collapse_all(&mut self) {
        for row in &self.cached_rows {
            if row.has_children {
                self.collapsed.insert(row.id);
            }
        }
        self.collapse_rev = self.collapse_rev.wrapping_add(1);
    }

    /// Expands all collapsed nodes.
    pub fn expand_all(&mut self) {
        if !self.collapsed.is_empty() {
            self.collapsed.clear();
            self.collapse_rev = self.collapse_rev.wrapping_add(1);
        }
    }

    /// Returns cached flattened display rows without allocating on steady frames.
    #[must_use]
    pub fn cached_rows(&self) -> &[OutlineDisplayRow] {
        &self.cached_rows
    }

    /// Returns the last row index targeted by `Follow Cursor`, if any.
    #[must_use]
    pub fn last_followed_row(&self) -> Option<usize> {
        self.last_scroll_row
    }

    /// Refreshes `cached_rows` only when inputs change (zero allocations on steady frames).
    #[allow(clippy::too_many_arguments)]
    pub fn sync_cache(
        &mut self,
        tab_id: u64,
        rel_path: &Path,
        syntax_version: u64,
        syntax_symbols: &[rscode_syntax::SymbolBreadcrumb],
        seeded_symbols: &[crate::editor_groups::OutlineSymbol],
    ) {
        let lsp = self.lsp_symbols.get(rel_path).map(Vec::as_slice);
        let symbol_count = lsp.map_or(0, <[DocumentSymbol]>::len)
            + syntax_symbols.len()
            + seeded_symbols.len();
        let next_key = OutlineCacheKey {
            tab_id,
            syntax_version,
            lsp_rev: self.lsp_rev,
            sort_mode: self.sort_mode as u8,
            filter_rev: self.filter_rev,
            collapse_rev: self.collapse_rev,
            symbol_count,
        };
        if self.cache_key == next_key {
            return;
        }
        let fused = fuse_outline_sources(lsp, syntax_symbols, seeded_symbols);
        let mut filtered = filter_outline_nodes(&fused, &self.filter_query);
        sort_outline_nodes(&mut filtered, self.sort_mode);
        let force_expand = !self.filter_query.trim().is_empty();
        flatten_outline_tree(
            &filtered,
            &self.collapsed,
            force_expand,
            &mut self.cached_rows,
        );
        self.cache_key = next_key;
    }
}

/// Renders the enhanced `Outline` body inside the Explorer accordion pane (toolbar lives in header).
pub(crate) fn render_outline_pane(app: &mut WorkbenchApp, ui: &mut Ui<'_>) -> Option<u32> {
    let Some(tab) = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
    else {
        let muted = crate::to_cpui_color(app.colors.tab_inactive_fg);
        ui.container(Style::column().fill().p(12)).children(|ui| {
            ui.text("No active editor.").text_sm().text_color(muted);
        });
        return None;
    };

    let tab_id = tab.id;
    let rel_path = tab.rel_path.as_path();
    let cursor_line_1 = tab.cursor_line;
    let title = tab.title.as_str();

    let (syntax_ver, syntax_syms) = app
        .path_to_buffer
        .get(rel_path)
        .and_then(|id| app.buffers.get(id))
        .map(|e| (e.syntax.version, e.syntax.symbols.as_slice()))
        .unwrap_or((0, &[]));
    let seeded_syms = app
        .workspace_files
        .iter()
        .find(|f| f.rel_path == rel_path)
        .map(|f| f.symbols.as_slice())
        .unwrap_or(&[]);

    app.outline_state
        .sync_cache(tab_id, rel_path, syntax_ver, syntax_syms, seeded_syms);

    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    let (action, filter_changed) = render::render_outline_rows(
        ui,
        &app.outline_state.cached_rows,
        title,
        cursor_line_1,
        app.outline_state.follow_cursor,
        app.outline_state.filter_visible,
        &mut app.outline_state.filter_query,
        &app.colors,
        icons,
        app.font_kinds,
        &mut app.outline_state.last_scroll_row,
    );
    if filter_changed {
        app.outline_state.bump_filter_rev();
        app.outline_state
            .sync_cache(tab_id, rel_path, syntax_ver, syntax_syms, seeded_syms);
    }
    match action {
        OutlineViewAction::None => None,
        OutlineViewAction::JumpToLine(line) => Some(line),
        OutlineViewAction::ToggleCollapse(id) => {
            app.outline_state.toggle_collapsed(id);
            None
        }
    }
}

/// Renders the standalone `Outline` view (with its own inline toolbar) inside any host
/// `ViewSlot` such as `Secondary Side Bar` or `Panel`.
pub(crate) fn render_outline_view(app: &mut WorkbenchApp, ui: &mut Ui<'_>) -> Option<u32> {
    let when_ctx = app.when_context();
    let mut jumped = None;
    ui.container(Style::column().fill().overflow_hidden())
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(22)
                    .px(8)
                    .items_center()
                    .justify_between(),
            )
            .children(|ui| {
                ui.text("OUTLINE")
                    .text_size(11)
                    .font_semibold()
                    .text_color(crate::to_cpui_color(app.colors.tab_inactive_fg));
                let icons = if app.is_dark_theme {
                    &app.icon_theme_dark
                } else {
                    &app.icon_theme_light
                };
                ui.row().gap(2).items_center().children(|ui| {
                    render_outline_toolbar(
                        ui,
                        &mut app.outline_state,
                        &app.colors,
                        icons,
                        app.font_kinds,
                        &app.keymap,
                        when_ctx,
                    );
                });
            });
            jumped = render_outline_pane(app, ui);
        });
    jumped
}

impl WorkbenchApp {
    /// Returns `true` when the active document exposes live `tree-sitter`, LSP, or seeded Outline symbols.
    #[must_use]
    pub fn active_buffer_symbols_for_test(&self) -> bool {
        if let Some(rel) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path())
            && self
                .outline_state
                .lsp_symbols
                .get(rel)
                .is_some_and(|v| !v.is_empty())
        {
            return true;
        }
        if self
            .active_buffer_entry()
            .is_some_and(|e| !e.syntax.symbols.is_empty())
        {
            return true;
        }
        let Some(rel) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path())
        else {
            return false;
        };
        self.workspace_files
            .iter()
            .find(|f| f.rel_path == rel)
            .is_some_and(|f| !f.symbols.is_empty())
    }
}
