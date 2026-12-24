//! Pure-CPU VS Code Workbench shell (`cpui = "=0.4.3"`), `Frame::cell_*` code editor,
//! Explorer virtual tree, Find/Replace widget, and keychord bridge.

#![forbid(unsafe_code)]

pub mod completion_popup;
pub mod diff_editor;
pub mod editor_canvas;
pub mod editor_groups;
pub mod explorer;
pub mod find_widget;
pub mod hover_card;
pub mod problems_panel;
pub mod quick_input;
pub mod scm_view;
pub mod search_view;
pub mod session;
pub mod settings;
pub mod terminal_panel;

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cpui::{
    App, AppControl, Bitmap, Color, CursorIcon, FontKind, FontSet, FontSpec, FontStack, Key,
    KeyCode, Mods, Options, Place, Rect, Shortcut, Sizing, Style, Theme, Ui, Waker, Window,
};
use cpui_desktop::SingleInstance;
use cpui_render::{Color as RenderColor, Frame, Path as RenderPath};
pub use completion_popup::{CompletionItemEntry, CompletionPopupAction, CompletionPopupState};
pub use diff_editor::{
    DIFF_CENTER_STRIP_W, DIFF_LINE_HEIGHT, DiffHeaderAction, DiffSource, DiffTabState,
    InlineDiffRow, InlineRowKind,
};
pub use editor_canvas::{
    EDITOR_FONT_SIZE, EDITOR_LINE_HEIGHT, EDITOR_TAB_WIDTH, EditorHitTarget, EditorLayout,
    EditorPaintSnapshot,
};
pub use editor_groups::{
    EditorGroup, EditorGroupNode, EditorGroups, EditorTab, ExplorerNode, OutlineSymbol,
    PreviewSpan, PreviewTokenKind, SplitAxis, TabKind, WorkspaceFileEntry,
};
pub use explorer::{ExplorerAction, ExplorerInlineEdit, InlineEditKind};
pub use find_widget::{FindWidgetAction, FindWidgetState};
pub use hover_card::{
    HoverCardState, ReferencesPopupAction, ReferencesPopupState, RenamePopupAction,
    RenamePopupState, ResolvedReferenceItem,
};
pub use problems_panel::{
    DiagnosticSeverityCounts, DiagnosticsStore, ProblemJumpTarget, ProblemRow,
};
pub use quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};
pub use scm_view::{ScmAction, ScmViewState};
pub use search_view::{SearchViewAction, SearchViewState};
pub use session::{
    CliTarget, SessionGroupNode, SessionSplitAxis, SessionTab, WorkspaceSession,
    default_session_path, load_session, parse_cli_target, save_session,
};
pub use settings::{LspServerOverride, WorkbenchSettings};
pub use terminal_panel::{
    TERMINAL_CANVAS_TAG, TERMINAL_FONT_SIZE, TERMINAL_LINE_HEIGHT, TerminalPaintSnapshot,
    TerminalPanelAction, TerminalSelection,
};
use ropey::Rope;
use rscode_core::{
    BufferId, CursorMotion, EditCommand, EditDelta, ExternalChangeAction, LineDiffMark, LineEnding,
    Selection, SelectionSet, TextBuffer, build_hunk_patch,
};
use rscode_lsp::{
    LspEvent, LspRequestId, LspSupervisor, PositionEncoding, apply_lsp_text_edits,
    char_idx_to_lsp_position, lsp_position_to_char_idx, uri_to_path,
};
use rscode_syntax::{
    LanguageId, SyntaxEngine, SyntaxRequest, SyntaxSnapshot, SyntaxWorker, input_edit_from_points,
};
use rscode_terminal::{TermKeyMods, TerminalPalette, TerminalSession, TerminalSize};
use rscode_theme::{
    CODICON_FONT_FAMILY, CODICON_TTF_BYTES, IconThemeProvider, ResolvedFileIcon, Rgba8,
    SETI_FONT_FAMILY, SETI_TTF_BYTES, SvgIconCache, ThemePackage, ThemeRegistry, VsCodeIconTheme,
    WorkbenchColors,
};
use rscode_workspace::{
    ChordOutcome, CommandId, CommandRegistry, GitScmWorker, KeyMods, KeyStroke, KeyToken,
    KeychordMachine, Platform, WhenContext, WorkspaceIndex, apply_project_batch_replace,
    read_head_blob, read_index_blob, resolve_git_dir,
};

/// Base `custom_area` tag for pure-CPU Diff editor viewports (disjoint from editor & terminal tags).
pub const DIFF_CANVAS_TAG_BASE: u32 = 0x4000_0000;

/// Actions emitted by the non-blocking external disk conflict banner inside an editor pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConflictBannerAction {
    CompareDiff,
    OverwriteSave,
    ReloadFromDisk,
}

/// Per-frame paint snapshot for a Diff editor viewport.
#[derive(Clone, Copy, Debug)]
struct DiffPaintSnapshot {
    diff_id: u64,
}

/// Custom `FontKind` slots registered for embedded Codicon and Seti icon fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkbenchFontKinds {
    /// Font kind rendering `codicon.ttf` glyphs.
    pub codicon: FontKind,
    /// Font kind rendering `seti.ttf` glyphs.
    pub seti: FontKind,
}

impl Default for WorkbenchFontKinds {
    fn default() -> Self {
        Self {
            codicon: FontKind::Custom(0),
            seti: FontKind::Custom(1),
        }
    }
}

/// Active primary sidebar viewlet aligned with VS Code Activity Bar items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivityView {
    /// File Explorer (`Cmd/Ctrl+Shift+E`).
    #[default]
    Explorer,
    /// Global Project Search (`Cmd/Ctrl+Shift+F`).
    Search,
    /// Git Source Control (`Ctrl+Shift+G`).
    SourceControl,
}

/// Active bottom panel tab aligned with VS Code panel tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    /// Diagnostics problems view.
    Problems,
    /// Log output view.
    Output,
    /// Integrated pure-CPU terminal view.
    #[default]
    Terminal,
}

/// Open document record pairing a `TextBuffer` with its latest background `SyntaxSnapshot`.
pub struct BufferEntry {
    /// Headless rope-backed editable buffer.
    pub buffer: TextBuffer,
    /// Resolved language grammar identifier.
    pub language: LanguageId,
    /// Latest immutable Tree-sitter snapshot for highlighting, folds, and symbols.
    pub syntax: Arc<SyntaxSnapshot>,
    /// Cached gutter line-diff marks against the buffer's saved baseline.
    pub gutter_diff: Vec<(u32, LineDiffMark)>,
    /// Buffer version at which `gutter_diff` was last computed.
    gutter_diff_version: u64,
    /// Whether `gutter_diff` was computed while dirty.
    gutter_diff_was_dirty: bool,
    /// Cached breadcrumbs key `(syntax_version, cursor_line_0based)`.
    breadcrumbs_cache_key: Option<(u64, u32)>,
    /// Cached breadcrumbs matching `breadcrumbs_cache_key`.
    breadcrumbs_cache: Vec<String>,
    /// Pending external on-disk modification conflict (`(disk_bytes, disk_mtime)`).
    external_conflict: Option<(Vec<u8>, Option<std::time::SystemTime>)>,
}

impl BufferEntry {
    fn new(buffer: TextBuffer, language: LanguageId, syntax: Arc<SyntaxSnapshot>) -> Self {
        let ver = buffer.version();
        let dirty = buffer.is_dirty();
        Self {
            buffer,
            language,
            syntax,
            gutter_diff: Vec::new(),
            gutter_diff_version: ver,
            gutter_diff_was_dirty: dirty,
            breadcrumbs_cache_key: None,
            breadcrumbs_cache: Vec::new(),
            external_conflict: None,
        }
    }

    fn cached_breadcrumbs(&mut self, rel_path: &Path, cursor_line_0based: u32) -> &[String] {
        let key = (self.syntax.version, cursor_line_0based);
        if self.breadcrumbs_cache_key != Some(key) {
            self.breadcrumbs_cache =
                build_breadcrumbs_for_path(rel_path, &self.syntax, cursor_line_0based);
            self.breadcrumbs_cache_key = Some(key);
        }
        &self.breadcrumbs_cache
    }

    fn refresh_gutter_diff(&mut self) {
        let dirty = self.buffer.is_dirty();
        let ver = self.buffer.version();
        if !dirty {
            if self.gutter_diff_was_dirty || !self.gutter_diff.is_empty() {
                self.gutter_diff.clear();
            }
            self.gutter_diff_version = ver;
            self.gutter_diff_was_dirty = false;
            return;
        }
        if self.gutter_diff_was_dirty && self.gutter_diff_version == ver {
            return;
        }
        self.gutter_diff = self.buffer.compute_gutter_diff();
        self.gutter_diff_version = ver;
        self.gutter_diff_was_dirty = true;
    }
}

/// Per-tab viewport state kept out of `EditorTab` so `EditorTab` stays `Eq`.
#[derive(Clone, Debug, Default)]
pub struct TabViewState {
    /// Horizontal scroll offset in logical pixels.
    pub scroll_x: f32,
    /// Vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// Zero-based start lines of currently collapsed fold ranges.
    pub folded_lines: BTreeSet<u32>,
    /// Drag selection anchor while primary mouse button is held.
    pub drag_anchor: Option<usize>,
    /// Cached previous-frame canvas rect in window coordinates.
    pub last_rect: Rect,
}

/// Converts an `Rgba8` theme token into a `cpui::Color`.
#[must_use]
pub fn to_cpui_color(c: Rgba8) -> Color {
    Color::hex(c.to_rgb_u32()).alpha(c.alpha_f32())
}

/// Converts an `Rgba8` theme token into a low-level `cpui_render::Color` (`0xAARRGGBB`).
#[must_use]
pub fn to_render_color(c: Rgba8) -> RenderColor {
    to_cpui_color(c)
}

pub(crate) fn transparent() -> Color {
    Color::hex(0x000000).alpha(0.0)
}

/// Maps `WorkbenchColors` directly into a `cpui::Theme` with `motion: 0.0` for zero-flicker
/// single-frame theme switching.
#[must_use]
pub fn cpui_theme_from_workbench(colors: &WorkbenchColors, is_dark: bool) -> Theme {
    let base = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let accent = to_cpui_color(colors.activity_bar_active_border);
    let bg = to_cpui_color(colors.editor_bg);
    let surface = to_cpui_color(colors.side_bar_bg);
    let fg = to_cpui_color(colors.editor_fg);
    let muted_fg = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let hover = to_cpui_color(colors.list_hover_bg);
    let sel = to_cpui_color(colors.quick_input_list_focus_bg);

    Theme {
        background: bg,
        foreground: fg,
        surface,
        muted: hover,
        muted_foreground: muted_fg,
        border,
        border_strong: to_cpui_color(colors.focus_border),
        accent,
        accent_hover: accent,
        accent_active: accent,
        accent_foreground: Color::hex(0xFFFFFF),
        secondary: hover,
        secondary_foreground: fg,
        selection: sel,
        ring: to_cpui_color(colors.focus_border).alpha(0.4),
        tooltip: to_cpui_color(colors.quick_input_bg),
        tooltip_foreground: to_cpui_color(colors.quick_input_fg),
        motion: 0.0,
        ..base
    }
}

/// Converts a platform-neutral `KeyStroke` into a `cpui::Shortcut`.
#[must_use]
pub fn to_cpui_shortcut(stroke: KeyStroke) -> Shortcut {
    let key_code = match stroke.key {
        KeyToken::Char(c) => KeyCode::Char(c),
        KeyToken::F(1) => KeyCode::Named(Key::F1),
        KeyToken::F(2) => KeyCode::Named(Key::F2),
        KeyToken::F(3) => KeyCode::Named(Key::F3),
        KeyToken::F(4) => KeyCode::Named(Key::F4),
        KeyToken::F(5) => KeyCode::Named(Key::F5),
        KeyToken::F(6) => KeyCode::Named(Key::F6),
        KeyToken::F(7) => KeyCode::Named(Key::F7),
        KeyToken::F(8) => KeyCode::Named(Key::F8),
        KeyToken::F(9) => KeyCode::Named(Key::F9),
        KeyToken::F(10) => KeyCode::Named(Key::F10),
        KeyToken::F(11) => KeyCode::Named(Key::F11),
        KeyToken::F(_) => KeyCode::Named(Key::F12),
        KeyToken::Enter => KeyCode::Named(Key::Enter),
        KeyToken::Escape => KeyCode::Named(Key::Escape),
        KeyToken::Tab => KeyCode::Named(Key::Tab),
        KeyToken::Space => KeyCode::Named(Key::Space),
        KeyToken::Backspace => KeyCode::Named(Key::Backspace),
        KeyToken::Delete => KeyCode::Named(Key::Delete),
        KeyToken::Up => KeyCode::Named(Key::Up),
        KeyToken::Down => KeyCode::Named(Key::Down),
        KeyToken::Left => KeyCode::Named(Key::Left),
        KeyToken::Right => KeyCode::Named(Key::Right),
        KeyToken::Home => KeyCode::Named(Key::Home),
        KeyToken::End => KeyCode::Named(Key::End),
        KeyToken::PageUp => KeyCode::Named(Key::PageUp),
        KeyToken::PageDown => KeyCode::Named(Key::PageDown),
    };
    let mut mods = Mods::default();
    mods.cmd = stroke.mods.contains(KeyMods::CMD);
    mods.ctrl = stroke.mods.contains(KeyMods::CTRL);
    mods.alt = stroke.mods.contains(KeyMods::ALT);
    mods.shift = stroke.mods.contains(KeyMods::SHIFT);
    Shortcut {
        mods,
        key: key_code,
    }
}

pub(crate) fn render_codicon(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    name: &str,
    fallback: &str,
    size: f32,
    color: Color,
) {
    if let Some(ch) = icons.codicon_char(name) {
        ui.text(ch)
            .font(font_kinds.codicon)
            .text_size(size)
            .text_color(color);
    } else {
        ui.text(fallback).text_size(size).text_color(color);
    }
}

pub(crate) fn render_resolved_icon(
    ui: &mut Ui<'_>,
    icon: ResolvedFileIcon,
    font_kinds: WorkbenchFontKinds,
    bitmaps: &HashMap<u32, Bitmap>,
    size: f32,
) {
    match icon {
        ResolvedFileIcon::FontGlyph {
            font_family,
            codepoint,
            color,
        } => {
            let kind = if font_family == SETI_FONT_FAMILY {
                font_kinds.seti
            } else if font_family == CODICON_FONT_FAMILY {
                font_kinds.codicon
            } else {
                FontKind::Ui
            };
            let glyph_size = if font_family == SETI_FONT_FAMILY {
                size + 2.0
            } else {
                size
            };
            ui.text(codepoint)
                .font(kind)
                .text_size(glyph_size)
                .text_color(to_cpui_color(color));
        }
        ResolvedFileIcon::CpuBitmap {
            cache_key,
            width,
            height,
        } => {
            if let Some(bmp) = bitmaps.get(&cache_key) {
                ui.image(bmp).size(f32::from(width), f32::from(height));
            }
        }
    }
}

pub(crate) fn file_icon_for_path(
    icons: &VsCodeIconTheme,
    rel_path: &Path,
    lang: LanguageId,
) -> ResolvedFileIcon {
    let name = rel_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let ext = rel_path.extension().and_then(|e| e.to_str());
    icons.resolve_file_icon(name, ext, lang)
}

fn comment_prefix_for_language(lang: LanguageId) -> &'static str {
    match lang {
        LanguageId::Python | LanguageId::Toml | LanguageId::Bash => "# ",
        LanguageId::Css => "/* ",
        LanguageId::Html | LanguageId::Markdown => "<!-- ",
        LanguageId::PlainText => "",
        LanguageId::Rust
        | LanguageId::TypeScript
        | LanguageId::Tsx
        | LanguageId::JavaScript
        | LanguageId::Json => "// ",
    }
}

fn empty_syntax_snapshot(buffer_id: BufferId, version: u64, language: LanguageId) -> SyntaxSnapshot {
    SyntaxSnapshot {
        buffer_id,
        version,
        language,
        line_highlights: Vec::new(),
        folds: Vec::new(),
        symbols: Vec::new(),
    }
}

fn build_breadcrumbs_for_path(
    rel_path: &Path,
    syntax: &SyntaxSnapshot,
    cursor_line_0based: u32,
) -> Vec<String> {
    let mut crumbs: Vec<String> = rel_path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .collect();
    // `syntax.symbols` is sorted by ascending start line (DFS pre-order).
    // Limit the backward scan from the cursor start boundary so 100k-symbol files stay O(log N).
    let upper = syntax
        .symbols
        .partition_point(|s| *s.line_range.start() <= cursor_line_0based);
    let lower = upper.saturating_sub(256);
    if let Some(sym) = syntax.symbols[lower..upper]
        .iter()
        .filter(|s| s.line_range.contains(&cursor_line_0based))
        .min_by_key(|s| s.line_range.end().saturating_sub(*s.line_range.start()))
    {
        crumbs.push(sym.name.clone());
    }
    crumbs
}

fn ts_edit_to_input_edit(delta: &rscode_core::TreeSitterEditDelta) -> rscode_syntax::InputEdit {
    input_edit_from_points(
        delta.start_byte,
        delta.old_end_byte,
        delta.new_end_byte,
        delta.start_point,
        delta.old_end_point,
        delta.new_end_point,
    )
}

#[allow(clippy::too_many_arguments)]
fn hash_editor_revision(
    entry: &BufferEntry,
    is_group_active: bool,
    is_editor_focused: bool,
    scroll_x: f32,
    scroll_y: f32,
    preedit: &str,
    preedit_cursor: Option<(usize, usize)>,
    find_matches_len: Option<usize>,
    active_find_match: usize,
    folded: &BTreeSet<u32>,
    diagnostics_revision: u64,
    theme_id: &str,
    rect_w: f32,
    rect_h: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    entry.buffer.id().hash(&mut hasher);
    entry.buffer.version().hash(&mut hasher);
    entry.syntax.version.hash(&mut hasher);
    entry.syntax.line_highlights.len().hash(&mut hasher);
    diagnostics_revision.hash(&mut hasher);
    entry.syntax.folds.len().hash(&mut hasher);
    for sel in entry.buffer.selections().as_slice() {
        sel.anchor.hash(&mut hasher);
        sel.head.hash(&mut hasher);
    }
    scroll_x.to_bits().hash(&mut hasher);
    scroll_y.to_bits().hash(&mut hasher);
    is_group_active.hash(&mut hasher);
    is_editor_focused.hash(&mut hasher);
    preedit.hash(&mut hasher);
    preedit_cursor.hash(&mut hasher);
    if let Some(len) = find_matches_len {
        len.hash(&mut hasher);
        active_find_match.hash(&mut hasher);
    }
    for f in folded {
        f.hash(&mut hasher);
    }
    theme_id.hash(&mut hasher);
    rect_w.to_bits().hash(&mut hasher);
    rect_h.to_bits().hash(&mut hasher);
    hasher.finish()
}

fn hash_terminal_revision(
    session: &TerminalSession,
    focused: bool,
    selection: Option<((i32, u16), (i32, u16))>,
    theme_id: &str,
    rect_w: f32,
    rect_h: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    session.id.hash(&mut hasher);
    session.revision().hash(&mut hasher);
    session.display_offset().hash(&mut hasher);
    session.cols.hash(&mut hasher);
    session.rows.hash(&mut hasher);
    focused.hash(&mut hasher);
    selection.hash(&mut hasher);
    theme_id.hash(&mut hasher);
    rect_w.to_bits().hash(&mut hasher);
    rect_h.to_bits().hash(&mut hasher);
    hasher.finish()
}

fn activity_view_to_str(v: ActivityView) -> &'static str {
    match v {
        ActivityView::Explorer => "explorer",
        ActivityView::Search => "search",
        ActivityView::SourceControl => "scm",
    }
}

fn activity_view_from_str(s: &str) -> ActivityView {
    match s {
        "search" => ActivityView::Search,
        "scm" => ActivityView::SourceControl,
        _ => ActivityView::Explorer,
    }
}

fn panel_tab_to_str(t: PanelTab) -> &'static str {
    match t {
        PanelTab::Problems => "problems",
        PanelTab::Output => "output",
        PanelTab::Terminal => "terminal",
    }
}

fn panel_tab_from_str(s: &str) -> PanelTab {
    match s {
        "problems" => PanelTab::Problems,
        "output" => PanelTab::Output,
        _ => PanelTab::Terminal,
    }
}

fn seed_headless_terminal(id: u64, palette: TerminalPalette) -> TerminalSession {
    let mut sess = TerminalSession::headless(id, "shell", 80, 24, palette);
    sess.feed_output(b"rscode pure-CPU shell ready \xe2\x80\x94 zero GPU context.\r\n$ ");
    sess
}

fn snapshot_group_node(
    node: &EditorGroupNode,
    active_group_id: u64,
    leaf_counter: &mut usize,
    active_leaf_index: &mut usize,
) -> SessionGroupNode {
    match node {
        EditorGroupNode::Leaf(group) => {
            if group.id == active_group_id {
                *active_leaf_index = *leaf_counter;
            }
            *leaf_counter += 1;
            let tabs = group
                .tabs
                .iter()
                .map(|t| SessionTab {
                    rel_path: t.rel_path.clone(),
                    is_preview: t.is_preview,
                    cursor_line: t.cursor_line,
                    cursor_col: t.cursor_col,
                })
                .collect();
            SessionGroupNode::Leaf {
                tabs,
                active_tab: group.active_tab,
            }
        }
        EditorGroupNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let s_axis = match axis {
                SplitAxis::Horizontal => SessionSplitAxis::Horizontal,
                SplitAxis::Vertical => SessionSplitAxis::Vertical,
            };
            let first = Box::new(snapshot_group_node(
                first,
                active_group_id,
                leaf_counter,
                active_leaf_index,
            ));
            let second = Box::new(snapshot_group_node(
                second,
                active_group_id,
                leaf_counter,
                active_leaf_index,
            ));
            SessionGroupNode::Split {
                axis: s_axis,
                ratio: *ratio,
                first,
                second,
            }
        }
    }
}

/// Top-level pure-CPU VS Code Workbench application state.
pub struct WorkbenchApp {
    /// Opened workspace paths passed via CLI or single-instance activation.
    pub workspace_paths: Vec<PathBuf>,
    /// Central VS Code command registry.
    pub commands: CommandRegistry,
    /// Stateful VS Code keymap and two-key chord machine.
    pub keymap: KeychordMachine,
    /// Cached candidate `(KeyStroke, Shortcut)` pairs polled each input frame.
    candidates: Vec<(KeyStroke, Shortcut)>,
    /// Loaded built-in and optional user theme registry.
    theme_registry: ThemeRegistry,
    /// Active fully merged `ThemePackage` (including `O(1)` `syntax_table`).
    active_theme: ThemePackage,
    /// Embedded Codicon + Seti icon theme for dark appearance (loaded once at startup).
    icon_theme_dark: VsCodeIconTheme,
    /// Embedded Codicon + Seti icon theme for light appearance (loaded once at startup).
    icon_theme_light: VsCodeIconTheme,
    /// Cached CPU-rasterized SVG icon bitmaps keyed by `ResolvedFileIcon::CpuBitmap::cache_key`.
    icon_bitmaps: HashMap<u32, Bitmap>,
    /// Registered custom font slots for Codicon and Seti TTF stacks.
    font_kinds: WorkbenchFontKinds,
    /// Injectable `settings.json` path (`None` disables filesystem writes in headless tests).
    settings_path: Option<PathBuf>,
    /// Injectable `session.jsonc` path (`None` disables session persistence in unit tests).
    session_path: Option<PathBuf>,
    /// Latest known logical window dimensions persisted in `WorkspaceSession`.
    pub window_size: (u32, u32),
    /// Optional single-instance IPC handle forwarded by secondary CLI invocations.
    single_instance: Option<SingleInstance>,
    /// Whether `shared_waker` has been populated (avoids locking every steady frame).
    waker_installed: bool,
    /// Committed theme ID (restored if Theme Picker is canceled with `Escape`).
    pub committed_theme_id: String,
    /// Currently previewed/active theme ID.
    pub active_theme_id: String,
    /// Current active theme palette (`Dark Modern` by default).
    pub colors: WorkbenchColors,
    /// Whether the active theme has a dark base (`true`) or light base (`false`).
    pub is_dark_theme: bool,
    /// Active Activity Bar viewlet.
    pub activity_view: ActivityView,
    /// Primary Side Bar visibility (`Cmd/Ctrl+B`).
    pub side_bar_visible: bool,
    /// Primary Side Bar width in logical pixels (clamped `170..=520`).
    pub side_bar_width: f32,
    /// Bottom Panel visibility (`Cmd/Ctrl+J` / `` Ctrl+` ``).
    pub panel_visible: bool,
    /// Bottom Panel height in logical pixels (clamped `100..=480`).
    pub panel_height: f32,
    /// Active tab inside the Bottom Panel.
    pub panel_tab: PanelTab,
    /// Zen Mode active flag (`Cmd/Ctrl+K Z`).
    pub zen_mode: bool,
    /// Floating Quick Input / Command Palette open flag (`Cmd/Ctrl+P` / `Cmd/Ctrl+Shift+P`).
    pub quick_input_open: bool,
    /// Active Quick Input mode (`Files`, `Commands`, `Symbols`, `GotoLine`, `ThemePicker`).
    pub quick_input_mode: QuickInputMode,
    /// Quick Input query text.
    pub quick_input_query: String,
    /// Highlighted candidate index inside the Quick Input list.
    pub quick_input_selected: usize,
    /// Floating top-right Find & Replace widget state (`Cmd/Ctrl+F` / `Cmd/Ctrl+H`).
    pub find_widget: FindWidgetState,
    /// Recursive split editor group tree.
    pub editor_groups: EditorGroups,
    /// Leaf editor group count synced with `editor_groups.leaf_count()`.
    pub editor_group_count: usize,
    /// Seeded workspace file descriptors used when no disk workspace directory is opened.
    pub workspace_files: Vec<WorkspaceFileEntry>,
    /// Seeded Explorer tree nodes used when no disk workspace directory is opened.
    pub explorer_nodes: Vec<ExplorerNode>,
    /// Live disk workspace index (present when `workspace_paths` contains an existing directory).
    pub workspace_index: Option<WorkspaceIndex>,
    /// Cached Git branch name (or 7-char detached SHA) read once when a workspace opens.
    git_branch: Option<String>,
    /// Active inline creation/rename editor in the Explorer sidebar.
    pub explorer_inline: Option<ExplorerInlineEdit>,
    /// Last relative path copied via Explorer context menu (for clipboard test verification).
    pub last_copied_rel_path: Option<String>,
    /// Open document buffers keyed by `BufferId`.
    buffers: HashMap<BufferId, BufferEntry>,
    /// Lookup table mapping workspace-relative paths to open `BufferId`s.
    path_to_buffer: HashMap<PathBuf, BufferId>,
    /// Next monotonic `BufferId`.
    next_buffer_id: u64,
    /// Per-tab viewport state (scroll offsets, collapsed folds, drag anchor).
    tab_views: HashMap<u64, TabViewState>,
    /// Per-group paint snapshots keyed by `custom_area` tag (`group.id as u32`).
    paint_snapshots: HashMap<u32, EditorPaintSnapshot>,
    /// Background Tree-sitter worker (spawned lazily when first `Waker` arrives).
    syntax_worker: Option<SyntaxWorker>,
    /// Buffers already seeded with `ParseFull` in `syntax_worker`.
    worker_seeded_buffers: HashSet<BufferId>,
    /// Shared wake callback installed from `App::update` or `Ui::waker`.
    shared_waker: Arc<Mutex<Option<Waker>>>,
    /// Cached monospace cell width from the latest `App::paint` pass.
    last_cell_width: f32,
    /// Most recent IME caret rect in window coordinates (`resp.rect() + local_caret`).
    last_ime_window_rect: Option<Rect>,
    /// Whether the active editor canvas currently owns keyboard focus.
    editor_focused: bool,
    /// One-shot flag requesting focus on the active editor canvas on the next frame.
    focus_editor_pending: bool,
    /// Search viewlet filter input text (kept for backward compatibility; synced with `search_view.query`).
    pub search_query: String,
    /// Global streaming project search & replace sidebar state (`Cmd/Ctrl+Shift+F`).
    pub search_view: SearchViewState,
    /// Default terminal grid geometry for the integrated terminal panel.
    pub terminal_size: TerminalSize,
    /// Whether live OS PTY shells should spawn on demand (false in deterministic M1/M2 tests).
    live_pty_enabled: bool,
    /// Open integrated terminal sessions (headless or live PTY).
    terminals: Vec<TerminalSession>,
    /// Index of the active session inside `terminals`.
    active_terminal_idx: usize,
    /// Monotonic terminal session ID counter.
    next_terminal_id: u64,
    /// Active mouse cell selection inside the terminal grid.
    terminal_selection: Option<TerminalSelection>,
    /// Cached paint snapshot for `TERMINAL_CANVAS_TAG`.
    terminal_paint_snapshot: Option<TerminalPaintSnapshot>,
    /// Cached monospace cell width from the latest terminal paint pass.
    terminal_cell_width: f32,
    /// Reusable scratch buffer for batched ASCII terminal runs (zero steady-frame alloc).
    terminal_ascii_buf: String,
    /// One-shot flag requesting keyboard focus on the terminal canvas next frame.
    focus_terminal_pending: bool,
    /// Cached reusable editor canvas responses vec (zero steady-frame alloc).
    canvas_responses: Vec<(u64, u64, cpui::Response)>,
    /// Reusable visible-line scratch buffer for `paint_editor_viewport_with_buf`.
    editor_visible_lines_buf: Vec<(u32, u32)>,
    /// Reusable hidden-fold-ranges scratch buffer for `paint_editor_viewport_with_buf`.
    editor_hidden_ranges_buf: Vec<(u32, u32)>,
    /// Shared empty fold set avoiding stack construction each frame.
    empty_folds: BTreeSet<u32>,
    /// Cached `(tab_id, syntax_version, cursor_line_0)` key skipping redundant breadcrumb clones.
    last_synced_breadcrumbs_key: Option<(u64, u64, u32)>,
    /// Active buffer line-ending mode displayed in the Status Bar.
    pub active_line_ending: LineEnding,
    /// Active buffer language identifier displayed in the Status Bar.
    pub active_language: LanguageId,
    /// Whether the integrated terminal currently owns keyboard focus.
    pub terminal_focused: bool,
    /// Pending two-key chord prompt displayed in the Status Bar.
    pub pending_chord_banner: Option<String>,
    /// Most recently executed `CommandId` (for status telemetry and headless tests).
    pub last_command: Option<CommandId>,
    /// Last persistence or file-operation error surfaced to telemetry/UI.
    pub last_settings_error: Option<String>,
    /// Cached flag requesting `ui.set_theme(...)` on the next render frame.
    theme_dirty: bool,
    /// Buffered clipboard text mirrored inside `WorkbenchApp` for seamless headless copy/cut/paste.
    clipboard_mirror: Option<String>,
    /// True when the keychord engine consumed this frame's keystroke (suppresses stray IME text).
    chord_consumed_text_this_frame: bool,
    /// Loaded persistent settings (`colorTheme`, `editor.formatOnSave`, `lsp.servers`).
    settings: WorkbenchSettings,
    /// Optional headless stdio LSP supervisor (lazily attached for disk workspaces or injected in tests).
    lsp_supervisor: Option<LspSupervisor>,
    /// Latest LSP status message surfaced in the Status Bar when non-empty.
    lsp_status_message: Option<String>,
    /// Workspace-wide LSP diagnostics store with cached counts and Explorer tinting.
    diagnostics: DiagnosticsStore,
    /// Cursor-following pure-CPU completion popup state (`M4-AC2`).
    completion_popup: CompletionPopupState,
    /// Pure-CPU Hover Card overlay state (`M4-AC4`).
    hover_card: HoverCardState,
    /// `Shift+F12` Find References popup state (`M4-AC4`).
    references_popup: ReferencesPopupState,
    /// Inline `F2` Rename Symbol input state (`M4-AC4`).
    rename_popup: RenamePopupState,
    /// Pending `textDocument/definition` request ID.
    pending_def_req_id: Option<LspRequestId>,
    /// Formatting request IDs issued by `editor.formatOnSave` (auto-saved when applied).
    pending_format_on_save_reqs: HashSet<LspRequestId>,
    /// Navigation back stack for `F12` / `Cmd+Click` / `Ctrl+-`.
    nav_back_stack: Vec<NavLocation>,
    /// Navigation forward stack for `Ctrl+Shift+-`.
    nav_forward_stack: Vec<NavLocation>,
    /// Last warm completion round-trip latency in milliseconds.
    last_completion_latency_ms: Option<f64>,
    /// Reusable scratch `cpui_render::Path` for wavy diagnostic squiggles (zero steady alloc).
    editor_squiggle_path: RenderPath,
    /// Cached `format_on_save` re-entry guard preventing save -> format -> save loops.
    saving_after_format: bool,
    /// Active editor window-space rect from the most recent frame (for overlay clamping).
    last_editor_win_size: (f32, f32),
    /// Tracks previous panel visibility so hiding the panel restores focus to the moved editor canvas.
    prev_panel_visible: bool,
    /// Source Control sidebar viewlet state (`M5-AC3`).
    scm_view: ScmViewState,
    /// Background headless Git SCM worker (attached when a disk workspace sits inside a Git repo).
    git_scm_worker: Option<GitScmWorker>,
    /// Open Diff editor tab states keyed by `TabKind::Diff { diff_id }` (`M5-AC4`).
    diff_tabs: HashMap<u64, DiffTabState>,
    /// Next monotonic diff tab identifier.
    next_diff_id: u64,
    /// Per-frame Diff editor paint snapshots keyed by `DIFF_CANVAS_TAG_BASE + group_id`.
    diff_paint_snapshots: HashMap<u32, DiffPaintSnapshot>,
    /// Reusable scratch `cpui_render::Path` for center Bezier diff ribbons (zero steady alloc).
    diff_bezier_path: RenderPath,
    /// Reusable diff canvas response scratch vec (zero steady alloc).
    diff_canvas_responses: Vec<(u64, u64, u64, cpui::Response)>,
    /// Reusable diff header actions scratch vec (zero steady alloc).
    diff_header_actions: Vec<(u64, DiffHeaderAction)>,
    /// Reusable external disk conflict banner actions scratch vec (zero steady alloc).
    conflict_banner_actions: Vec<(BufferId, ConflictBannerAction)>,
    /// Reusable scratch buffer draining externally modified relative paths from `WorkspaceIndex`.
    modified_paths_scratch: Vec<PathBuf>,
    /// Whether an active Diff editor canvas owns keyboard focus.
    diff_focused: bool,
    /// One-shot flag requesting focus on the active Diff editor canvas next frame.
    focus_diff_pending: bool,
    /// Paths awaiting forced disk reload / tab cleanup once the confirming `ConfirmDiscard` SCM snapshot arrives.
    pending_discard_reload: HashSet<PathBuf>,
}

/// Saved jump location pushed onto the `NAVIGATE_BACK` / `NAVIGATE_FORWARD` stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NavLocation {
    path: PathBuf,
    line_1: u32,
    col_1: u32,
}

impl Default for WorkbenchApp {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl WorkbenchApp {
    /// Registers embedded `codicon.ttf` and `seti.ttf` stacks into `fonts` and returns their kinds.
    pub fn configure_fonts(fonts: &mut FontSet) -> WorkbenchFontKinds {
        let codicon = fonts.add(FontStack::proportional(vec![FontSpec::Bytes(
            CODICON_TTF_BYTES,
        )]));
        let seti = fonts.add(FontStack::proportional(vec![FontSpec::Bytes(
            SETI_TTF_BYTES,
        )]));
        WorkbenchFontKinds { codicon, seti }
    }

    /// Returns a `FontSet` pre-populated with embedded Codicon and Seti fonts for desktop launch.
    #[must_use]
    pub fn desktop_fonts() -> FontSet {
        let mut fonts = FontSet::default();
        let _ = Self::configure_fonts(&mut fonts);
        fonts
    }

    /// Creates a new pure-CPU `WorkbenchApp` with host-platform VS Code defaults (deterministic headless terminal).
    #[must_use]
    pub fn new(workspace_paths: Vec<PathBuf>) -> Self {
        Self::with_options(workspace_paths, Platform::host(), None, None, false)
    }

    /// Creates a desktop `WorkbenchApp` with live PTY spawning, optional session restore, and single-instance handle.
    #[must_use]
    pub fn new_desktop(
        workspace_paths: Vec<PathBuf>,
        single_instance: Option<SingleInstance>,
    ) -> Self {
        let settings_path = settings::default_settings_path();
        let session_path = session::default_session_path();
        let mut app = Self::with_options(
            workspace_paths,
            Platform::host(),
            settings_path,
            session_path,
            true,
        );
        app.single_instance = single_instance;
        app
    }

    /// Creates a `WorkbenchApp` restoring and saving JSONC session state at `session_path`.
    #[must_use]
    pub fn with_session_path(workspace_paths: Vec<PathBuf>, session_path: PathBuf) -> Self {
        Self::with_options(workspace_paths, Platform::host(), None, Some(session_path), false)
    }

    /// Creates a `WorkbenchApp` loading and persisting settings to `settings_path`.
    #[must_use]
    pub fn with_settings_path(workspace_paths: Vec<PathBuf>, settings_path: PathBuf) -> Self {
        Self::with_options(workspace_paths, Platform::host(), Some(settings_path), None, false)
    }

    /// Creates a `WorkbenchApp` targeting a specific `Platform` keymap convention.
    #[must_use]
    pub fn with_platform(workspace_paths: Vec<PathBuf>, platform: Platform) -> Self {
        Self::with_options(workspace_paths, platform, None, None, false)
    }

    /// Creates a `WorkbenchApp` with explicit `Platform` and optional injectable `settings_path`.
    #[must_use]
    pub fn with_platform_and_settings(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
    ) -> Self {
        Self::with_options(workspace_paths, platform, settings_path, None, false)
    }

    /// Creates a `WorkbenchApp` with full control over settings, session path, and live PTY mode.
    #[must_use]
    pub fn with_options(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
        session_path: Option<PathBuf>,
        live_pty_enabled: bool,
    ) -> Self {
        let loaded_session = session_path.as_deref().and_then(session::load_session);

        // Parse CLI targets into workspace directories and file[:line[:col]] opens.
        let cli_cwd = if live_pty_enabled {
            std::env::current_dir().ok()
        } else {
            None
        };
        let mut cli_dirs: Vec<PathBuf> = Vec::new();
        let mut cli_files: Vec<CliTarget> = Vec::new();
        for raw in &workspace_paths {
            let target = parse_cli_target(raw, cli_cwd.as_deref());
            if target.path.is_dir() {
                cli_dirs.push(target.path);
            } else {
                cli_files.push(target);
            }
        }
        let effective_paths = if !cli_dirs.is_empty() {
            cli_dirs
        } else if let Some(sess) = &loaded_session
            && !sess.workspace_paths.is_empty()
            && sess.workspace_paths.iter().any(|p| p.is_dir())
        {
            sess.workspace_paths.clone()
        } else {
            workspace_paths.clone()
        };

        let commands = CommandRegistry::with_vscode_defaults();
        let keymap = KeychordMachine::vscode_defaults(platform);
        let candidates = keymap
            .candidate_strokes()
            .into_iter()
            .map(|s| (s, to_cpui_shortcut(s)))
            .collect();

        let theme_registry = ThemeRegistry::with_builtins();
        let loaded_settings = settings_path
            .as_deref()
            .map(settings::load_settings)
            .unwrap_or_default();
        let initial_theme_id = settings_path
            .as_deref()
            .map(|_| loaded_settings.color_theme.clone())
            .or_else(|| loaded_session.as_ref().map(|s| s.color_theme.clone()))
            .filter(|id| theme_registry.get(id).is_some())
            .unwrap_or_else(|| "dark-modern".to_owned());

        let active_theme = theme_registry
            .get(&initial_theme_id)
            .cloned()
            .unwrap_or_else(ThemePackage::dark_modern);
        let icon_theme_dark = VsCodeIconTheme::builtin_for_appearance(true);
        let icon_theme_light = VsCodeIconTheme::builtin_for_appearance(false);

        let shared_waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let workspace_index = effective_paths
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .and_then(|root| {
                let wake_slot = Arc::clone(&shared_waker);
                WorkspaceIndex::open(
                    root,
                    Box::new(move || {
                        if let Ok(guard) = wake_slot.lock()
                            && let Some(w) = guard.as_ref()
                        {
                            w.wake();
                        }
                    }),
                )
                .ok()
            });

        let git_branch = workspace_index
            .as_ref()
            .and_then(|index| read_git_branch(index.root()));

        let seed_demo_workspace = workspace_index.is_none() && !live_pty_enabled;
        let workspace_files = if seed_demo_workspace {
            editor_groups::seeded_workspace_files()
        } else {
            Vec::new()
        };
        let explorer_nodes = if seed_demo_workspace {
            editor_groups::seeded_explorer_nodes()
        } else {
            Vec::new()
        };

        let mut buffers: HashMap<BufferId, BufferEntry> = HashMap::new();
        let mut path_to_buffer: HashMap<PathBuf, BufferId> = HashMap::new();
        let mut next_buffer_id = 1_u64;
        let mut initial_tabs: Vec<EditorTab> = Vec::new();
        let mut tab_views: HashMap<u64, TabViewState> = HashMap::new();

        if seed_demo_workspace {
            // Seed M1 showcase buffers with initial synchronous Tree-sitter snapshots so
            // syntax colors, breadcrumbs, symbols, and all existing M1 tests work seamlessly.
            let mut engine = SyntaxEngine::new();
            for entry in &workspace_files {
                let id = BufferId(next_buffer_id);
                next_buffer_id += 1;
                let source = editor_groups::seeded_file_text(entry);
                let mut buf = TextBuffer::from_str(id, &source);
                buf.set_path(Some(entry.rel_path.clone()));
                buf.set_line_ending(entry.line_ending);
                let snap = engine.parse_full(id, buf.version(), entry.language, buf.rope());
                path_to_buffer.insert(entry.rel_path.clone(), id);
                buffers.insert(id, BufferEntry::new(buf, entry.language, snap));
            }

            // Default initial cursor for lib.rs matches M1 showcase (line 15, col 8).
            if let Some(&lib_id) = path_to_buffer.get(&workspace_files[0].rel_path)
                && let Some(entry) = buffers.get_mut(&lib_id)
            {
                let char_idx = entry.buffer.char_index_at_visual_col(14, 7, EDITOR_TAB_WIDTH);
                entry
                    .buffer
                    .set_selections(SelectionSet::single(Selection::caret(char_idx)));
            }

            initial_tabs = vec![
                EditorTab {
                    id: 1,
                    title: "lib.rs".to_owned(),
                    rel_path: workspace_files[0].rel_path.clone(),
                    language: LanguageId::Rust,
                    kind: TabKind::Text,
                    is_preview: false,
                    is_dirty: false,
                    cursor_line: 15,
                    cursor_col: 8,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[0].breadcrumbs.clone(),
                },
                EditorTab {
                    id: 2,
                    title: "editor_groups.rs".to_owned(),
                    rel_path: workspace_files[1].rel_path.clone(),
                    language: LanguageId::Rust,
                    kind: TabKind::Text,
                    is_preview: false,
                    is_dirty: true,
                    cursor_line: 1,
                    cursor_col: 1,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[1].breadcrumbs.clone(),
                },
                EditorTab {
                    id: 3,
                    title: "workbench.ts".to_owned(),
                    rel_path: workspace_files[2].rel_path.clone(),
                    language: LanguageId::TypeScript,
                    kind: TabKind::Text,
                    is_preview: true,
                    is_dirty: false,
                    cursor_line: 1,
                    cursor_col: 1,
                    line_ending: LineEnding::Lf,
                    breadcrumbs: workspace_files[2].breadcrumbs.clone(),
                },
            ];
            for tab in &initial_tabs {
                tab_views.insert(tab.id, TabViewState::default());
            }
        }

        let editor_groups = EditorGroups::new(initial_tabs);
        let editor_group_count = editor_groups.leaf_count();

        let term_palette = TerminalPalette::from_workbench_colors(&active_theme.colors);
        let (terminals, next_terminal_id) = if live_pty_enabled {
            (Vec::new(), 1_u64)
        } else {
            (vec![seed_headless_terminal(1, term_palette)], 2_u64)
        };

        let (
            window_size,
            side_bar_visible,
            side_bar_width,
            activity_view,
            panel_visible,
            panel_height,
            panel_tab,
            zen_mode,
        ) = if let Some(sess) = &loaded_session {
            (
                (sess.window_size.0.max(640), sess.window_size.1.max(420)),
                sess.side_bar_visible,
                sess.side_bar_width.clamp(170.0, 520.0),
                activity_view_from_str(&sess.activity_view),
                sess.panel_visible,
                sess.panel_height.clamp(100.0, 480.0),
                panel_tab_from_str(&sess.panel_tab),
                sess.zen_mode,
            )
        } else {
            (
                (1280, 800),
                true,
                260.0,
                ActivityView::Explorer,
                false,
                240.0,
                PanelTab::Terminal,
                false,
            )
        };

        let mut app = Self {
            workspace_paths: effective_paths,
            commands,
            keymap,
            candidates,
            committed_theme_id: active_theme.id.clone(),
            active_theme_id: active_theme.id.clone(),
            colors: active_theme.colors.clone(),
            is_dark_theme: active_theme.is_dark,
            active_theme,
            theme_registry,
            icon_theme_dark,
            icon_theme_light,
            icon_bitmaps: HashMap::new(),
            font_kinds: WorkbenchFontKinds::default(),
            settings_path,
            session_path,
            window_size,
            single_instance: None,
            waker_installed: false,
            activity_view,
            side_bar_visible,
            side_bar_width,
            panel_visible,
            panel_height,
            panel_tab,
            zen_mode,
            quick_input_open: false,
            quick_input_mode: QuickInputMode::Files,
            quick_input_query: String::new(),
            quick_input_selected: 0,
            find_widget: FindWidgetState::default(),
            editor_groups,
            editor_group_count,
            workspace_files,
            explorer_nodes,
            workspace_index,
            git_branch,
            explorer_inline: None,
            last_copied_rel_path: None,
            buffers,
            path_to_buffer,
            next_buffer_id,
            tab_views,
            paint_snapshots: HashMap::new(),
            syntax_worker: None,
            worker_seeded_buffers: HashSet::new(),
            shared_waker,
            last_cell_width: 7.8,
            last_ime_window_rect: None,
            editor_focused: false,
            focus_editor_pending: true,
            search_query: String::new(),
            search_view: SearchViewState::default(),
            terminal_size: TerminalSize::default(),
            live_pty_enabled,
            terminals,
            active_terminal_idx: 0,
            next_terminal_id,
            terminal_selection: None,
            terminal_paint_snapshot: None,
            terminal_cell_width: 7.8,
            terminal_ascii_buf: String::with_capacity(256),
            focus_terminal_pending: false,
            canvas_responses: Vec::with_capacity(8),
            editor_visible_lines_buf: Vec::with_capacity(64),
            editor_hidden_ranges_buf: Vec::with_capacity(16),
            empty_folds: BTreeSet::new(),
            last_synced_breadcrumbs_key: None,
            active_line_ending: LineEnding::Lf,
            active_language: LanguageId::Rust,
            terminal_focused: false,
            pending_chord_banner: None,
            last_command: None,
            last_settings_error: None,
            theme_dirty: true,
            clipboard_mirror: None,
            chord_consumed_text_this_frame: false,
            settings: loaded_settings,
            lsp_supervisor: None,
            lsp_status_message: None,
            diagnostics: DiagnosticsStore::new(),
            completion_popup: CompletionPopupState::default(),
            hover_card: HoverCardState::default(),
            references_popup: ReferencesPopupState::default(),
            rename_popup: RenamePopupState::default(),
            pending_def_req_id: None,
            pending_format_on_save_reqs: HashSet::new(),
            nav_back_stack: Vec::new(),
            nav_forward_stack: Vec::new(),
            last_completion_latency_ms: None,
            editor_squiggle_path: RenderPath::new(),
            saving_after_format: false,
            last_editor_win_size: (1280.0, 800.0),
            prev_panel_visible: panel_visible,
            scm_view: ScmViewState::default(),
            git_scm_worker: None,
            diff_tabs: HashMap::new(),
            next_diff_id: 1,
            diff_paint_snapshots: HashMap::new(),
            diff_bezier_path: RenderPath::new(),
            diff_canvas_responses: Vec::with_capacity(4),
            diff_header_actions: Vec::with_capacity(4),
            conflict_banner_actions: Vec::with_capacity(4),
            modified_paths_scratch: Vec::with_capacity(8),
            diff_focused: false,
            focus_diff_pending: false,
            pending_discard_reload: HashSet::new(),
        };

        // Restore session split tree / tabs / cursors if a saved session was loaded.
        if let Some(sess) = loaded_session {
            app.restore_session_groups(&sess.editor_groups, sess.active_group_index);
        }

        // Open any positional CLI files (`<file[:line[:col]]>`) passed on launch.
        for target in cli_files {
            app.open_cli_target(&target);
        }

        app
    }

    /// Enables live OS PTY shell spawning for this workbench instance (used in desktop & E2E tests).
    pub fn enable_live_pty(&mut self) {
        self.live_pty_enabled = true;
        // Replace the deterministic seeded headless placeholder when switching to live mode.
        if self.terminals.len() == 1 && self.terminals[0].child_pid().is_none() {
            self.terminals.clear();
            self.active_terminal_idx = 0;
        }
    }

    /// Attaches a `SingleInstance` handle drained inside `App::update()`.
    pub fn attach_single_instance(&mut self, instance: SingleInstance) {
        self.single_instance = Some(instance);
    }

    /// Drains any pending `SingleInstance` CLI activations, opens their targets relative to
    /// `activation.cwd()`, and returns the collected activation tokens for window focusing.
    pub fn poll_single_instance(&mut self) -> Vec<Option<String>> {
        let Some(instance) = self.single_instance.take() else {
            return Vec::new();
        };
        let activations: Vec<_> = instance.activations().collect();
        self.single_instance = Some(instance);
        let mut tokens = Vec::with_capacity(activations.len());
        for activation in activations {
            self.open_cli_targets(activation.args(), Some(activation.cwd()));
            tokens.push(activation.activation_token().map(ToOwned::to_owned));
        }
        tokens
    }

    /// Returns all currently open terminal sessions.
    #[must_use]
    pub fn terminals(&self) -> &[TerminalSession] {
        &self.terminals
    }

    /// Returns the active terminal session, if any.
    #[must_use]
    pub fn active_terminal(&self) -> Option<&TerminalSession> {
        self.terminals.get(self.active_terminal_idx)
    }

    /// Returns a mutable reference to the active terminal session, if any.
    pub fn active_terminal_mut(&mut self) -> Option<&mut TerminalSession> {
        self.terminals.get_mut(self.active_terminal_idx)
    }

    /// Creates a new wake callback connected to `shared_waker`.
    fn make_wake_cb(&self) -> Box<dyn Fn() + Send + Sync> {
        let wake_slot = Arc::clone(&self.shared_waker);
        Box::new(move || {
            if let Ok(guard) = wake_slot.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        })
    }

    /// Spawns a new terminal session (live OS PTY when `live_pty_enabled`, headless otherwise).
    pub fn new_terminal(&mut self) {
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let palette = TerminalPalette::from_workbench_colors(&self.colors);
        let sess = if self.live_pty_enabled {
            let cwd = self
                .workspace_index
                .as_ref()
                .map(|i| i.root().to_path_buf())
                .or_else(|| self.workspace_paths.iter().find(|p| p.is_dir()).cloned())
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            let opts = rscode_terminal::TerminalSpawnOptions {
                id,
                title: None,
                shell: None,
                args: Vec::new(),
                cols: self.terminal_size.cols,
                rows: self.terminal_size.rows,
                palette,
                scrollback_limit: rscode_terminal::DEFAULT_SCROLLBACK_LIMIT,
                wake: self.make_wake_cb(),
            };
            match TerminalSession::spawn_with_options(&cwd, opts) {
                Ok(s) => s,
                Err(err) => {
                    self.last_settings_error = Some(format!("failed to spawn PTY: {err}"));
                    seed_headless_terminal(id, palette)
                }
            }
        } else {
            seed_headless_terminal(id, palette)
        };
        self.terminals.push(sess);
        self.active_terminal_idx = self.terminals.len() - 1;
        self.terminal_selection = None;
        self.panel_visible = true;
        self.panel_tab = PanelTab::Terminal;
        self.terminal_focused = true;
        self.focus_terminal_pending = true;
    }

    /// Kills and removes the currently active terminal session.
    pub fn kill_active_terminal(&mut self) {
        if self.terminals.is_empty() {
            return;
        }
        let mut removed = self.terminals.remove(self.active_terminal_idx);
        removed.shutdown();
        self.terminal_selection = None;
        if self.terminals.is_empty() {
            self.active_terminal_idx = 0;
            self.terminal_focused = false;
        } else if self.active_terminal_idx >= self.terminals.len() {
            self.active_terminal_idx = self.terminals.len() - 1;
        }
    }

    /// Clears the screen and scrollback history of the active terminal session.
    pub fn clear_active_terminal(&mut self) {
        if let Some(sess) = self.terminals.get_mut(self.active_terminal_idx) {
            sess.clear();
        }
        self.terminal_selection = None;
    }

    fn ensure_terminal_for_panel(&mut self) {
        if self.panel_visible && self.panel_tab == PanelTab::Terminal && self.terminals.is_empty() {
            self.new_terminal();
        }
    }

    /// Captures a serializable [`WorkspaceSession`] snapshot of current layout, theme, tabs, and cursors.
    #[must_use]
    pub fn snapshot_session(&self) -> WorkspaceSession {
        let mut leaf_counter = 0_usize;
        let mut active_leaf_index = 0_usize;
        let editor_groups = snapshot_group_node(
            &self.editor_groups.root,
            self.editor_groups.active_group_id,
            &mut leaf_counter,
            &mut active_leaf_index,
        );
        WorkspaceSession {
            window_size: self.window_size,
            color_theme: self.committed_theme_id.clone(),
            side_bar_visible: self.side_bar_visible,
            side_bar_width: self.side_bar_width,
            activity_view: activity_view_to_str(self.activity_view).to_owned(),
            panel_visible: self.panel_visible,
            panel_height: self.panel_height,
            panel_tab: panel_tab_to_str(self.panel_tab).to_owned(),
            zen_mode: self.zen_mode,
            workspace_paths: self.workspace_paths.clone(),
            editor_groups,
            active_group_index: active_leaf_index,
        }
    }

    /// Atomically persists the current workbench session to `session_path` (if configured).
    pub fn save_session_now(&self) -> io::Result<()> {
        let Some(path) = self.session_path.as_deref() else {
            return Ok(());
        };
        session::save_session(path, &self.snapshot_session())
    }

    fn restore_session_groups(&mut self, node: &SessionGroupNode, active_group_index: usize) {
        let mut next_group_id = 1_u64;
        let mut leaves: Vec<(u64, Vec<SessionTab>, usize)> = Vec::new();
        let mut next_tab_id = 1_u64;
        let restored = self.build_group_node_from_session(
            node,
            &mut next_group_id,
            &mut next_tab_id,
            &mut leaves,
        );
        if leaves.is_empty() {
            return;
        }
        let has_any_tab = leaves.iter().any(|(_, tabs, _)| !tabs.is_empty());
        if !has_any_tab {
            return;
        }
        let target_active = leaves
            .get(active_group_index)
            .or_else(|| leaves.first())
            .map_or(1, |(gid, _, _)| *gid);
        self.editor_groups = EditorGroups {
            root: restored,
            active_group_id: target_active,
            next_group_id,
            next_tab_id,
        };
        self.editor_group_count = self.editor_groups.leaf_count();

        // Apply saved cursor line:col for each restored tab's open buffer.
        for (_, tabs, _) in leaves {
            for st in tabs {
                let rel = self.normalize_to_workspace_rel(&st.rel_path);
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    let line_0 = st.cursor_line.saturating_sub(1);
                    let col_0 = st.cursor_col.saturating_sub(1);
                    let max_line = entry.buffer.line_count().saturating_sub(1);
                    let char_idx = entry.buffer.char_index_at_visual_col(
                        line_0.min(max_line),
                        col_0,
                        EDITOR_TAB_WIDTH,
                    );
                    entry
                        .buffer
                        .set_selections(SelectionSet::single(Selection::caret(char_idx)));
                }
            }
        }
        self.sync_active_metadata();
    }

    fn normalize_to_workspace_rel(&self, path: &Path) -> PathBuf {
        if let Some(index) = &self.workspace_index
            && path.is_absolute()
            && let Ok(rel) = path.strip_prefix(index.root())
        {
            return rel.to_path_buf();
        }
        path.to_path_buf()
    }

    fn build_group_node_from_session(
        &mut self,
        node: &SessionGroupNode,
        next_group_id: &mut u64,
        next_tab_id: &mut u64,
        leaves: &mut Vec<(u64, Vec<SessionTab>, usize)>,
    ) -> EditorGroupNode {
        match node {
            SessionGroupNode::Leaf { tabs, active_tab } => {
                let gid = *next_group_id;
                *next_group_id += 1;
                let mut built_tabs = Vec::new();
                for st in tabs {
                    let rel = self.normalize_to_workspace_rel(&st.rel_path);
                    let Some(buf_id) = self.load_buffer_if_needed(&rel) else {
                        continue;
                    };
                    let Some(entry) = self.buffers.get(&buf_id) else {
                        continue;
                    };
                    let title = rel
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("untitled")
                        .to_owned();
                    let tab_id = *next_tab_id;
                    *next_tab_id += 1;
                    let crumbs = build_breadcrumbs_for_path(
                        &rel,
                        &entry.syntax,
                        st.cursor_line.saturating_sub(1),
                    );
                    built_tabs.push(EditorTab {
                        id: tab_id,
                        title,
                        rel_path: rel,
                        language: entry.language,
                        kind: TabKind::Text,
                        is_preview: st.is_preview,
                        is_dirty: entry.buffer.is_dirty(),
                        cursor_line: st.cursor_line.max(1),
                        cursor_col: st.cursor_col.max(1),
                        line_ending: entry.buffer.line_ending(),
                        breadcrumbs: crumbs,
                    });
                    self.tab_views.entry(tab_id).or_default();
                }
                let active_idx = if built_tabs.is_empty() {
                    0
                } else {
                    (*active_tab).min(built_tabs.len() - 1)
                };
                leaves.push((gid, tabs.clone(), active_idx));
                EditorGroupNode::Leaf(EditorGroup {
                    id: gid,
                    tabs: built_tabs,
                    active_tab: active_idx,
                })
            }
            SessionGroupNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let e_axis = match axis {
                    SessionSplitAxis::Horizontal => SplitAxis::Horizontal,
                    SessionSplitAxis::Vertical => SplitAxis::Vertical,
                };
                let first_node = Box::new(self.build_group_node_from_session(
                    first,
                    next_group_id,
                    next_tab_id,
                    leaves,
                ));
                let second_node = Box::new(self.build_group_node_from_session(
                    second,
                    next_group_id,
                    next_tab_id,
                    leaves,
                ));
                EditorGroupNode::Split {
                    axis: e_axis,
                    ratio: ratio.clamp(0.15, 0.85),
                    first: first_node,
                    second: second_node,
                }
            }
        }
    }

    /// Opens a single parsed CLI target (directory switches/opens workspace; file opens and jumps to `:line:col`).
    pub fn open_cli_target(&mut self, target: &CliTarget) {
        if target.path.is_dir() {
            let root = target.path.clone();
            if let Ok(index) = WorkspaceIndex::open(root.clone(), self.make_wake_cb()) {
                self.git_branch = read_git_branch(index.root());
                self.workspace_index = Some(index);
                self.workspace_paths = vec![root];
                self.search_view.cancel_job();
                self.search_view.results.clear();
                self.git_scm_worker = None;
                self.scm_view.clear_snapshot();
                self.maybe_start_git_scm_worker();
            }
            return;
        }
        let open_path = if let Some(index) = &self.workspace_index
            && let Ok(rel) = target.path.strip_prefix(index.root())
        {
            rel.to_path_buf()
        } else if target.path.is_absolute() && self.workspace_index.is_none() {
            if let Some(parent) = target.path.parent()
                && parent.is_dir()
                && let Ok(index) = WorkspaceIndex::open(parent.to_path_buf(), self.make_wake_cb())
            {
                let rel = target
                    .path
                    .strip_prefix(parent)
                    .unwrap_or(&target.path)
                    .to_path_buf();
                self.git_branch = read_git_branch(index.root());
                self.workspace_index = Some(index);
                self.workspace_paths = vec![parent.to_path_buf()];
                self.git_scm_worker = None;
                self.scm_view.clear_snapshot();
                self.maybe_start_git_scm_worker();
                rel
            } else {
                target.path.clone()
            }
        } else {
            target.path.clone()
        };
        if self.open_file(&open_path, false)
            && let Some(line) = target.line
        {
            self.goto_line_in_active_tab(line, target.col);
        }
    }

    /// Resolves and opens raw CLI argument strings relative to `cwd`.
    pub fn open_cli_targets(&mut self, raw_args: &[OsString], cwd: Option<&Path>) {
        for arg in raw_args {
            let target = parse_cli_target(Path::new(arg), cwd);
            self.open_cli_target(&target);
        }
    }

    /// Starts or restarts a global streaming project search (`Cmd/Ctrl+Shift+F`).
    pub fn start_project_search(&mut self) {
        self.search_view.cancel_job();
        self.search_view.results.clear();
        self.search_view.error = None;
        self.search_view.status_message = None;
        self.search_query.clone_from(&self.search_view.query);

        if self.search_view.query.is_empty() {
            return;
        }
        let query = self.search_view.build_query();
        if let Some(index) = &self.workspace_index {
            match index.spawn_project_search(query, self.make_wake_cb()) {
                Ok(handle) => self.search_view.set_active_job(handle),
                Err(err) => self.search_view.error = Some(err.to_string()),
            }
        } else {
            // In-memory fallback for seeded M1/M2 demo workspace.
            let sources: Vec<(PathBuf, String)> = self
                .workspace_files
                .iter()
                .map(|f| {
                    let text = if let Some(&buf_id) = self.path_to_buffer.get(&f.rel_path)
                        && let Some(entry) = self.buffers.get(&buf_id)
                    {
                        entry.buffer.rope().to_string()
                    } else {
                        editor_groups::seeded_file_text(f)
                    };
                    (f.rel_path.clone(), text)
                })
                .collect();
            match search_view::search_in_memory_sources(&query, &sources) {
                Ok(matches) => self.search_view.results.ingest(matches),
                Err(err) => self.search_view.error = Some(err),
            }
        }
    }

    /// Executes atomic cross-file batch replace over current undismissed search results.
    ///
    /// Returns the total number of replacements applied.
    pub fn execute_project_replace_all(&mut self) -> usize {
        self.search_view.cancel_job();
        if self.search_view.query.is_empty() || self.search_view.results.total_matches() == 0 {
            return 0;
        }
        let query = self.search_view.build_query();
        let replacement = self.search_view.replace_text.clone();
        if let Some(index) = &self.workspace_index {
            let root = index.root().to_path_buf();
            match apply_project_batch_replace(
                &root,
                self.search_view.results.groups(),
                &query,
                &replacement,
            ) {
                Ok(report) => {
                    // Reload any open clean buffers modified on disk and trigger ParseFull + diff refresh.
                    for rel_path in &report.modified_paths {
                        if let Some(&buf_id) = self.path_to_buffer.get(rel_path) {
                            let abs = root.join(rel_path);
                            let is_clean = self
                                .buffers
                                .get(&buf_id)
                                .is_some_and(|e| !e.buffer.is_dirty());
                            if is_clean && let Ok(bytes) = fs::read(&abs) {
                                let new_buf =
                                    TextBuffer::from_bytes_auto_detect(buf_id, Some(abs), &bytes);
                                let new_ver = new_buf.version();
                                let new_rope = new_buf.rope().clone();
                                let lang = self.buffers[&buf_id].language;
                                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                                    entry.buffer = new_buf;
                                    entry.syntax = Arc::new(empty_syntax_snapshot(
                                        buf_id, new_ver, lang,
                                    ));
                                    entry.refresh_gutter_diff();
                                }
                                if let Some(worker) = &self.syntax_worker {
                                    worker.send(SyntaxRequest::ParseFull {
                                        buffer_id: buf_id,
                                        version: new_ver,
                                        language: lang,
                                        rope: new_rope,
                                    });
                                }
                            }
                        }
                    }
                    self.search_view.results.clear();
                    self.search_view.error = None;
                    self.search_view.status_message = Some(format!(
                        "Replaced {} occurrences across {} files",
                        report.replacements_applied, report.files_modified
                    ));
                    self.find_widget.mark_dirty();
                    self.sync_active_metadata();
                    report.replacements_applied
                }
                Err(err) => {
                    self.search_view.error = Some(err.to_string());
                    0
                }
            }
        } else {
            // In-memory batch replace fallback.
            let opts = rscode_core::BufferFindOptions {
                case_sensitive: self.search_view.case_sensitive,
                whole_word: self.search_view.whole_word,
                is_regex: self.search_view.is_regex,
            };
            let mut total = 0_usize;
            let mut files = 0_usize;
            let rel_paths: Vec<PathBuf> = self
                .search_view
                .results
                .groups()
                .iter()
                .map(|g| g.rel_path.clone())
                .collect();
            for rel in rel_paths {
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(Ok((count, delta))) = self
                        .buffers
                        .get_mut(&buf_id)
                        .map(|e| e.buffer.replace_all(&query.pattern, &replacement, opts))
                    && count > 0
                {
                    total += count;
                    files += 1;
                    self.submit_syntax_delta(buf_id, &delta);
                }
            }
            self.search_view.results.clear();
            self.search_view.status_message = Some(format!(
                "Replaced {total} occurrences across {files} files"
            ));
            self.find_widget.mark_dirty();
            self.sync_active_metadata();
            total
        }
    }

    fn ensure_workers(&mut self, waker: Waker) {
        if !self.waker_installed {
            if let Ok(mut guard) = self.shared_waker.lock() {
                *guard = Some(waker.clone());
            }
            self.waker_installed = true;
            if let Some(instance) = &self.single_instance {
                instance.wake_with(waker);
            }
        }
        if self.syntax_worker.is_none() {
            self.syntax_worker = Some(SyntaxWorker::spawn(self.make_wake_cb()));
            // Seed ParseFull into the worker for all currently open buffers so subsequent
            // incremental edits always hit a valid parse tree.
            for (&buf_id, entry) in &self.buffers {
                if let Some(worker) = &self.syntax_worker {
                    worker.send(SyntaxRequest::ParseFull {
                        buffer_id: buf_id,
                        version: entry.buffer.version(),
                        language: entry.language,
                        rope: entry.buffer.rope().clone(),
                    });
                    self.worker_seeded_buffers.insert(buf_id);
                }
            }
        }
        if self.lsp_supervisor.is_none()
            && let Some(index) = &self.workspace_index
        {
            let root = index.root().to_path_buf();
            let specs = self.settings.build_lsp_specs();
            let sup = LspSupervisor::with_specs(root, specs, self.make_wake_cb());
            for entry in self.buffers.values() {
                if entry.buffer.path().is_some_and(Path::is_absolute) {
                    sup.notify_did_open(&entry.buffer, entry.language);
                }
            }
            self.lsp_supervisor = Some(sup);
        }
        if self.git_scm_worker.is_none() {
            self.maybe_start_git_scm_worker();
        }
    }

    fn maybe_start_git_scm_worker(&mut self) {
        if self.git_scm_worker.is_some() {
            return;
        }
        let Some(root) = self.workspace_index.as_ref().map(|i| i.root().to_path_buf()) else {
            return;
        };
        if resolve_git_dir(&root).is_none() {
            return;
        }
        if let Ok(worker) = GitScmWorker::open(root, self.make_wake_cb()) {
            self.git_scm_worker = Some(worker);
        }
    }

    /// Attaches a custom [`GitScmWorker`] (e.g. for deterministic integration tests).
    pub fn attach_git_scm_worker(&mut self, worker: GitScmWorker) {
        self.git_scm_worker = Some(worker);
    }

    /// Triggers an asynchronous Git SCM snapshot refresh, if a worker is attached.
    pub fn refresh_git_scm(&mut self) {
        if self.git_scm_worker.is_none() {
            self.maybe_start_git_scm_worker();
        }
        if let Some(worker) = &self.git_scm_worker {
            worker.refresh();
        }
    }

    /// Returns a reference to the Source Control sidebar state.
    #[must_use]
    pub fn scm_view(&self) -> &ScmViewState {
        &self.scm_view
    }

    /// Returns a mutable reference to the Source Control sidebar state.
    pub fn scm_view_mut(&mut self) -> &mut ScmViewState {
        &mut self.scm_view
    }

    /// Returns the active [`DiffTabState`] if the active tab is a Diff editor.
    #[must_use]
    pub fn active_diff_tab(&self) -> Option<&DiffTabState> {
        let TabKind::Diff { diff_id } = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?
            .kind
        else {
            return None;
        };
        self.diff_tabs.get(&diff_id)
    }

    /// Returns a mutable reference to the active [`DiffTabState`] if the active tab is a Diff editor.
    pub fn active_diff_tab_mut(&mut self) -> Option<&mut DiffTabState> {
        let TabKind::Diff { diff_id } = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?
            .kind
        else {
            return None;
        };
        self.diff_tabs.get_mut(&diff_id)
    }

    /// Returns `true` if `buf_id` currently has an unresolved external on-disk modification conflict.
    #[must_use]
    pub fn buffer_external_conflict(&self, buf_id: BufferId) -> bool {
        self.buffers
            .get(&buf_id)
            .is_some_and(|e| e.external_conflict.is_some())
    }

    /// Opens (or refreshes) a pure-CPU Diff editor tab for `rel_path`.
    ///
    /// - When `staged == false`: compares Git Index (falling back to `HEAD` when absent/untracked)
    ///   against the live editable working-tree buffer so multi-hunk `Stage Hunk`/`Revert Hunk`
    ///   always produce valid `git apply --unidiff-zero` patches.
    /// - When `staged == true`: compares `HEAD` (left read-only) vs Git index blob (right read-only).
    pub fn open_diff_tab(&mut self, rel_path: &Path, staged: bool, preview: bool) -> Option<u64> {
        let root = self.workspace_index.as_ref()?.root().to_path_buf();

        let (source, left_title, right_title, left_bytes, right_override, live_right_rope, live_right_ver) =
            if staged {
                let head_bytes = read_head_blob(&root, rel_path).unwrap_or_default();
                let idx_bytes = read_index_blob(&root, rel_path).unwrap_or_default();
                let idx_text = String::from_utf8_lossy(&idx_bytes).replace("\r\n", "\n");
                (
                    DiffSource::Staged,
                    "HEAD".to_owned(),
                    "Index".to_owned(),
                    head_bytes,
                    Some(Rope::from_str(&idx_text)),
                    None,
                    1,
                )
            } else {
                // Use the staged index blob as baseline so Working Tree hunk patches match what
                // `git apply --cached` expects; fall back to HEAD when untracked/missing from index.
                let base_bytes = read_index_blob(&root, rel_path)
                    .or_else(|_| read_head_blob(&root, rel_path))
                    .unwrap_or_default();
                // Ensure the file is loaded as a live editable buffer so right-pane typing works.
                let abs = root.join(rel_path);
                if !self.path_to_buffer.contains_key(rel_path) && abs.is_file() {
                    let _ = self.open_buffer_from_disk(rel_path);
                }
                let (r_rope, r_ver) = self
                    .path_to_buffer
                    .get(rel_path)
                    .and_then(|id| self.buffers.get(id))
                    .map(|e| (e.buffer.rope().clone(), e.buffer.version()))
                    .unwrap_or_else(|| (Rope::new(), 1));
                (
                    DiffSource::WorkingTree,
                    "Index".to_owned(),
                    "Working Tree".to_owned(),
                    base_bytes,
                    None,
                    Some(r_rope),
                    r_ver,
                )
            };

        let left_text = String::from_utf8_lossy(&left_bytes).replace("\r\n", "\n");
        let left_rope = Rope::from_str(&left_text);

        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let mut state = DiffTabState::new(
            diff_id,
            rel_path.to_path_buf(),
            source,
            left_title.clone(),
            right_title.clone(),
            left_rope,
            right_override,
            live_right_rope.as_ref(),
        );
        state.recompute_if_needed(live_right_rope.as_ref(), live_right_ver);
        self.diff_tabs.insert(diff_id, state);

        let file_name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("diff");
        let title = if staged {
            format!("{file_name} (Index)")
        } else {
            format!("{file_name} (Working Tree)")
        };
        let lang = LanguageId::from_path(rel_path);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path: rel_path.to_path_buf(),
            language: lang,
            kind: TabKind::Diff { diff_id },
            is_preview: preview,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![
                rel_path.to_string_lossy().into_owned(),
                format!("{left_title} ↔ {right_title}"),
            ],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, preview);
        }
        self.prune_unreferenced_diff_tabs();
        self.terminal_focused = false;
        self.editor_focused = false;
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }

    /// Loads a disk file into `self.buffers` without replacing the active editor tab.
    fn open_buffer_from_disk(&mut self, rel_path: &Path) -> Option<BufferId> {
        let root = self.workspace_index.as_ref()?.root().to_path_buf();
        let abs = root.join(rel_path);
        let bytes = fs::read(&abs).ok()?;
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let lang = LanguageId::from_path(rel_path);
        let buf = TextBuffer::from_bytes_auto_detect(id, Some(abs), &bytes);
        let ver = buf.version();
        let rope = buf.rope().clone();
        let snap = Arc::new(empty_syntax_snapshot(id, ver, lang));
        self.path_to_buffer.insert(rel_path.to_path_buf(), id);
        self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
        if let Some(worker) = &self.syntax_worker {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: id,
                version: ver,
                language: lang,
                rope,
            });
            self.worker_seeded_buffers.insert(id);
        }
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&id)
        {
            sup.notify_did_open(&entry.buffer, entry.language);
        }
        Some(id)
    }

    /// Opens a dual-pane Diff tab comparing an in-memory dirty buffer against its modified disk bytes.
    pub fn open_external_conflict_diff(&mut self, buf_id: BufferId) -> Option<u64> {
        let (rel_path, mem_rope, disk_bytes) = {
            let entry = self.buffers.get(&buf_id)?;
            let (disk_bytes, _) = entry.external_conflict.clone()?;
            let rel = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone())?;
            (rel, entry.buffer.rope().clone(), disk_bytes)
        };
        let disk_text = String::from_utf8_lossy(&disk_bytes).replace("\r\n", "\n");
        let disk_rope = Rope::from_str(&disk_text);

        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let state = DiffTabState::new(
            diff_id,
            rel_path.clone(),
            DiffSource::ExternalConflict,
            "Memory".to_owned(),
            "Disk".to_owned(),
            mem_rope,
            Some(disk_rope),
            None,
        );
        self.diff_tabs.insert(diff_id, state);

        let file_name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let lang = LanguageId::from_path(&rel_path);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: format!("{file_name} (Memory ↔ Disk)"),
            rel_path,
            language: lang,
            kind: TabKind::Diff { diff_id },
            is_preview: true,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![file_name, "Memory ↔ Disk".to_owned()],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, true);
        }
        self.prune_unreferenced_diff_tabs();
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }

    fn collect_referenced_diff_ids(node: &EditorGroupNode, out: &mut HashSet<u64>) {
        match node {
            EditorGroupNode::Leaf(group) => {
                for tab in &group.tabs {
                    if let TabKind::Diff { diff_id } = tab.kind {
                        out.insert(diff_id);
                    }
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::collect_referenced_diff_ids(first, out);
                Self::collect_referenced_diff_ids(second, out);
            }
        }
    }

    fn prune_unreferenced_diff_tabs(&mut self) {
        if self.diff_tabs.is_empty() {
            return;
        }
        let mut live = HashSet::new();
        Self::collect_referenced_diff_ids(&self.editor_groups.root, &mut live);
        self.diff_tabs.retain(|id, _| live.contains(id));
    }

    /// Resolves an external disk conflict by reloading the on-disk bytes into memory.
    pub fn resolve_external_conflict_reload(&mut self, buf_id: BufferId) -> bool {
        let disk_bytes = self
            .buffers
            .get_mut(&buf_id)
            .and_then(|e| e.external_conflict.take().map(|(b, _)| b));
        let Some(bytes) = disk_bytes else {
            return false;
        };
        let (new_ver, new_rope, lang) = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            entry.buffer.accept_external_disk_bytes(&bytes);
            entry.refresh_gutter_diff();
            let ver = entry.buffer.version();
            let rope = entry.buffer.rope().clone();
            let lang = entry.language;
            entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, lang));
            (ver, rope, lang)
        };
        if let Some(worker) = &self.syntax_worker {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: buf_id,
                version: new_ver,
                language: lang,
                rope: new_rope,
            });
        }
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_open(&entry.buffer, entry.language);
        }
        if let Some(rel) = self
            .path_to_buffer
            .iter()
            .find(|(_, id)| **id == buf_id)
            .map(|(p, _)| p.clone())
        {
            self.set_dirty_for_path(&rel, false);
        }
        self.find_widget.mark_dirty();
        self.sync_active_metadata();
        true
    }

    /// Resolves an external disk conflict by saving the in-memory buffer over the file on disk.
    pub fn resolve_external_conflict_overwrite(&mut self, buf_id: BufferId) -> bool {
        if let Some(entry) = self.buffers.get_mut(&buf_id) {
            entry.external_conflict = None;
        }
        self.save_buffer_by_id(buf_id)
    }

    /// Reconciles an externally modified workspace-relative file against any open buffer.
    pub fn reconcile_external_disk_path(&mut self, rel_path: &Path) -> Option<ExternalChangeAction> {
        let &buf_id = self.path_to_buffer.get(rel_path)?;
        let abs = if let Some(index) = &self.workspace_index {
            index.root().join(rel_path)
        } else {
            self.buffers.get(&buf_id)?.buffer.path()?.to_path_buf()
        };
        let disk_bytes = fs::read(&abs).ok()?;
        let disk_mtime = fs::metadata(&abs).ok().and_then(|m| m.modified().ok());
        let outcome = self
            .buffers
            .get_mut(&buf_id)?
            .buffer
            .reconcile_external_disk_change(disk_bytes, disk_mtime);
        match &outcome {
            Some(ExternalChangeAction::SilentReloaded) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = None;
                    entry.refresh_gutter_diff();
                    let ver = entry.buffer.version();
                    let lang = entry.language;
                    let rope = entry.buffer.rope().clone();
                    entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, lang));
                    if let Some(worker) = &self.syntax_worker {
                        worker.send(SyntaxRequest::ParseFull {
                            buffer_id: buf_id,
                            version: ver,
                            language: lang,
                            rope,
                        });
                    }
                    if let Some(sup) = &self.lsp_supervisor {
                        sup.notify_did_open(&entry.buffer, entry.language);
                    }
                }
                self.set_dirty_for_path(rel_path, false);
                self.find_widget.mark_dirty();
                self.sync_active_metadata();
            }
            Some(ExternalChangeAction::ConflictDetected {
                disk_bytes,
                disk_mtime,
            }) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = Some((disk_bytes.clone(), *disk_mtime));
                }
            }
            None => {}
        }
        outcome
    }

    /// Executes a [`ScmAction`] emitted by the Source Control sidebar.
    pub fn apply_scm_action(&mut self, action: ScmAction) {
        match action {
            ScmAction::None => {}
            ScmAction::Commit => self.execute_command(CommandId::GIT_COMMIT),
            ScmAction::Refresh => self.execute_command(CommandId::GIT_REFRESH),
            ScmAction::StageAll => self.execute_command(CommandId::GIT_STAGE_ALL),
            ScmAction::UnstageAll => self.execute_command(CommandId::GIT_UNSTAGE_ALL),
            ScmAction::StageFile(rel) => {
                if let Some(worker) = &self.git_scm_worker {
                    worker.stage_file(rel);
                }
            }
            ScmAction::UnstageFile(rel) => {
                if let Some(worker) = &self.git_scm_worker {
                    worker.unstage_file(rel);
                }
            }
            ScmAction::RequestDiscard(rel) => {
                self.scm_view.request_discard(rel);
            }
            ScmAction::ConfirmDiscard(rel) => {
                self.scm_view.cancel_discard();
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    entry.external_conflict = None;
                }
                self.pending_discard_reload.insert(rel.clone());
                if let Some(worker) = &self.git_scm_worker {
                    worker.discard_changes(rel);
                }
            }
            ScmAction::CancelDiscard => {
                self.scm_view.cancel_discard();
            }
            ScmAction::OpenDiff { rel_path, staged } => {
                let _ = self.open_diff_tab(&rel_path, staged, true);
            }
        }
    }

    /// Applies a [`DiffHeaderAction`] for `diff_id`.
    pub fn apply_diff_header_action(&mut self, diff_id: u64, action: DiffHeaderAction) {
        match action {
            DiffHeaderAction::None => {}
            DiffHeaderAction::ToggleInline => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    state.toggle_inline();
                }
            }
            DiffHeaderAction::PrevHunk => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.prev_change();
                }
            }
            DiffHeaderAction::NextHunk => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.next_change();
                }
            }
            DiffHeaderAction::StageHunk(hunk_idx) => {
                if let Some(buf_id) = self.save_dirty_working_tree_diff_buffer(diff_id) {
                    let _ = buf_id;
                }
                let patch = self.build_patch_for_diff(diff_id, hunk_idx);
                if let (Some(worker), Some(patch)) = (&self.git_scm_worker, patch) {
                    worker.stage_hunk_patch(patch);
                }
            }
            DiffHeaderAction::RevertHunk(hunk_idx) => {
                if let Some(rel) = self.save_dirty_working_tree_diff_buffer(diff_id) {
                    self.pending_discard_reload.insert(rel);
                } else if let Some(state) = self.diff_tabs.get(&diff_id)
                    && state.source == DiffSource::WorkingTree
                {
                    self.pending_discard_reload.insert(state.rel_path.clone());
                }
                let patch = self.build_patch_for_diff(diff_id, hunk_idx);
                if let (Some(worker), Some(patch)) = (&self.git_scm_worker, patch) {
                    worker.revert_hunk_patch(patch);
                }
            }
        }
    }

    /// Saves the backing buffer of a dirty `WorkingTree` diff tab before running `git apply`
    /// so disk bytes match the patch lines computed from memory.
    fn save_dirty_working_tree_diff_buffer(&mut self, diff_id: u64) -> Option<PathBuf> {
        let (rel_path, is_wt) = self
            .diff_tabs
            .get(&diff_id)
            .map(|s| (s.rel_path.clone(), s.source == DiffSource::WorkingTree))?;
        if !is_wt {
            return None;
        }
        let &buf_id = self.path_to_buffer.get(&rel_path)?;
        let is_dirty = self
            .buffers
            .get(&buf_id)
            .is_some_and(|e| e.buffer.is_dirty());
        if is_dirty {
            let _ = self.save_buffer_by_id(buf_id);
        }
        Some(rel_path)
    }

    fn reload_git_diff_baselines(&mut self) {
        let Some(root) = self.workspace_index.as_ref().map(|i| i.root().to_path_buf()) else {
            return;
        };
        let keys: Vec<u64> = self.diff_tabs.keys().copied().collect();
        for diff_id in keys {
            let Some((rel_path, source)) = self
                .diff_tabs
                .get(&diff_id)
                .map(|s| (s.rel_path.clone(), s.source))
            else {
                continue;
            };
            match source {
                DiffSource::WorkingTree => {
                    let base_bytes = read_index_blob(&root, &rel_path)
                        .or_else(|_| read_head_blob(&root, &rel_path))
                        .unwrap_or_default();
                    let base_text = String::from_utf8_lossy(&base_bytes).replace("\r\n", "\n");
                    let new_left = Rope::from_str(&base_text);
                    if let Some(state) = self.diff_tabs.get_mut(&diff_id)
                        && state.left_rope != new_left
                    {
                        state.set_left_rope(new_left);
                    }
                }
                DiffSource::Staged => {
                    let head_bytes = read_head_blob(&root, &rel_path).unwrap_or_default();
                    let idx_bytes = read_index_blob(&root, &rel_path).unwrap_or_default();
                    let head_text = String::from_utf8_lossy(&head_bytes).replace("\r\n", "\n");
                    let idx_text = String::from_utf8_lossy(&idx_bytes).replace("\r\n", "\n");
                    let new_left = Rope::from_str(&head_text);
                    let new_right = Rope::from_str(&idx_text);
                    if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                        if state.left_rope != new_left {
                            state.set_left_rope(new_left);
                        }
                        if state.right_rope_override.as_ref() != Some(&new_right) {
                            state.set_right_override(new_right);
                        }
                    }
                }
                DiffSource::ExternalConflict => {}
            }
        }
    }

    fn build_patch_for_diff(&self, diff_id: u64, hunk_idx: u32) -> Option<String> {
        let state = self.diff_tabs.get(&diff_id)?;
        let right_rope = if let Some(over) = &state.right_rope_override {
            over
        } else {
            let buf_id = self.path_to_buffer.get(&state.rel_path)?;
            self.buffers.get(buf_id)?.buffer.rope()
        };
        build_hunk_patch(&state.rel_path, &state.left_rope, right_rope, hunk_idx)
    }

    fn refresh_open_diff_tabs(&mut self) {
        for state in self.diff_tabs.values_mut() {
            if state.source == DiffSource::WorkingTree {
                let live = self
                    .path_to_buffer
                    .get(&state.rel_path)
                    .and_then(|id| self.buffers.get(id));
                if let Some(entry) = live {
                    state.recompute_if_needed(Some(entry.buffer.rope()), entry.buffer.version());
                } else {
                    state.recompute_if_needed(None, 0);
                }
            } else {
                state.recompute_if_needed(None, state.right_override_version);
            }
        }
    }

    /// Inserts a seeded deterministic 10,000-line Diff tab (for pure-CPU benchmarks/tests).
    #[doc(hidden)]
    pub fn open_synthetic_diff_tab_for_test(
        &mut self,
        title: &str,
        left_text: &str,
        right_text: &str,
    ) -> u64 {
        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let left_rope = Rope::from_str(left_text);
        let right_rope = Rope::from_str(right_text);
        let state = DiffTabState::new(
            diff_id,
            PathBuf::from(title),
            DiffSource::Staged,
            "HEAD".to_owned(),
            "Index".to_owned(),
            left_rope,
            Some(right_rope),
            None,
        );
        self.diff_tabs.insert(diff_id, state);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: title.to_owned(),
            rel_path: PathBuf::from(title),
            language: LanguageId::Rust,
            kind: TabKind::Diff { diff_id },
            is_preview: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![title.to_owned(), "HEAD ↔ Index".to_owned()],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, false);
        }
        self.diff_focused = true;
        self.focus_diff_pending = true;
        diff_id
    }

    /// Attaches a custom [`LspSupervisor`] (e.g., backed by a mock server in integration tests),
    /// replacing any previous instance and sending `didOpen` for currently open buffers.
    pub fn attach_lsp_supervisor(&mut self, supervisor: LspSupervisor) {
        for entry in self.buffers.values() {
            if entry.buffer.path().is_some_and(Path::is_absolute) {
                supervisor.notify_did_open(&entry.buffer, entry.language);
            }
        }
        self.lsp_supervisor = Some(supervisor);
    }

    /// Returns a reference to the attached [`LspSupervisor`], if any.
    #[must_use]
    pub fn lsp_supervisor(&self) -> Option<&LspSupervisor> {
        self.lsp_supervisor.as_ref()
    }

    /// Returns a reference to the workspace [`DiagnosticsStore`].
    #[must_use]
    pub fn diagnostics(&self) -> &DiagnosticsStore {
        &self.diagnostics
    }

    /// Returns loaded [`WorkbenchSettings`].
    #[must_use]
    pub fn settings(&self) -> &WorkbenchSettings {
        &self.settings
    }

    /// Enables or disables `editor.formatOnSave` at runtime.
    pub fn set_format_on_save(&mut self, enabled: bool) {
        self.settings.format_on_save = enabled;
    }

    /// Returns the last warm completion request round-trip latency in milliseconds.
    #[must_use]
    pub fn last_completion_latency_ms(&self) -> Option<f64> {
        self.last_completion_latency_ms
    }

    /// Returns the current [`CompletionPopupState`].
    #[must_use]
    pub fn completion_popup(&self) -> &CompletionPopupState {
        &self.completion_popup
    }

    /// Returns the current [`HoverCardState`].
    #[must_use]
    pub fn hover_card(&self) -> &HoverCardState {
        &self.hover_card
    }

    /// Returns the current [`ReferencesPopupState`].
    #[must_use]
    pub fn references_popup(&self) -> &ReferencesPopupState {
        &self.references_popup
    }

    /// Returns the current [`RenamePopupState`].
    #[must_use]
    pub fn rename_popup(&self) -> &RenamePopupState {
        &self.rename_popup
    }

    /// Returns the depth of the navigation back stack (`F12` / `Ctrl+-`).
    #[must_use]
    pub fn nav_back_len(&self) -> usize {
        self.nav_back_stack.len()
    }

    /// Returns the depth of the navigation forward stack (`Ctrl+Shift+-`).
    #[must_use]
    pub fn nav_forward_len(&self) -> usize {
        self.nav_forward_stack.len()
    }

    /// Returns a mutable reference to [`DiagnosticsStore`] (for deterministic snapshot/UI tests).
    #[doc(hidden)]
    pub fn diagnostics_mut_for_test(&mut self) -> &mut DiagnosticsStore {
        &mut self.diagnostics
    }

    /// Returns a mutable reference to [`CompletionPopupState`] (for deterministic snapshot tests).
    #[doc(hidden)]
    pub fn completion_popup_mut_for_test(&mut self) -> &mut CompletionPopupState {
        &mut self.completion_popup
    }

    /// Returns a mutable reference to [`HoverCardState`] (for deterministic snapshot tests).
    #[doc(hidden)]
    pub fn hover_card_mut_for_test(&mut self) -> &mut HoverCardState {
        &mut self.hover_card
    }

    /// Updates the completion popup fuzzy filter directly (for headless integration tests).
    #[doc(hidden)]
    pub fn type_filter_for_test(&mut self, filter: &str) {
        self.completion_popup.update_filter(filter.to_owned());
    }

    /// Sets the inline rename popup input text directly (for headless integration tests).
    #[doc(hidden)]
    pub fn set_rename_input_for_test(&mut self, text: &str) {
        self.rename_popup.input = text.to_owned();
    }

    /// Returns the current LSP status bar message, if any.
    #[must_use]
    pub fn lsp_status_message(&self) -> Option<&str> {
        self.lsp_status_message.as_deref()
    }

    /// Non-blocking drain of background `SyntaxWorker` snapshots, `WorkspaceIndex` events,
    /// active `SearchJobHandle` matches, live PTY terminal output, and `LspEvent`s.
    pub fn poll_background_updates(&mut self) {
        if let Some(worker) = &self.syntax_worker {
            for snap in worker.drain_snapshots() {
                if let Some(entry) = self.buffers.get_mut(&snap.buffer_id)
                    && snap.version >= entry.syntax.version
                {
                    entry.syntax = snap;
                }
            }
        }
        if let Some(index) = &mut self.workspace_index {
            self.modified_paths_scratch.clear();
            let _ = index.poll_updates_with_paths(&mut self.modified_paths_scratch);
            if !self.modified_paths_scratch.is_empty() {
                let paths = std::mem::take(&mut self.modified_paths_scratch);
                for rel in &paths {
                    let _ = self.reconcile_external_disk_path(rel);
                }
                self.modified_paths_scratch = paths;
                self.modified_paths_scratch.clear();
                self.refresh_git_scm();
            }
        }
        let mut scm_updated = false;
        if let Some(worker) = &mut self.git_scm_worker {
            if let Some(snap) = worker.poll_snapshot() {
                self.git_branch = snap.branch.clone();
                self.scm_view.set_snapshot(snap);
                scm_updated = true;
            }
            if let Some(err) = worker.poll_error() {
                self.scm_view.error_message = Some(err.to_string());
                self.scm_view.status_message = None;
            }
        }
        if scm_updated {
            let status_map = self.scm_view.explorer_git_statuses();
            if let Some(index) = &mut self.workspace_index {
                let _ = index.set_git_statuses(status_map);
            }
            // Apply pending discard/revert reloads deterministically once Git finishes mutating disk.
            if !self.pending_discard_reload.is_empty() {
                let pending: Vec<PathBuf> = self.pending_discard_reload.drain().collect();
                let root_opt = self.workspace_index.as_ref().map(|i| i.root().to_path_buf());
                for rel in pending {
                    if let Some(root) = &root_opt {
                        let abs = root.join(&rel);
                        if abs.is_file() {
                            if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                                && let Ok(disk_bytes) = fs::read(&abs)
                            {
                                let (new_ver, new_rope, lang) = {
                                    let entry = self.buffers.get_mut(&buf_id).expect("buffer exists");
                                    entry.external_conflict = None;
                                    entry.buffer.accept_external_disk_bytes(&disk_bytes);
                                    entry.refresh_gutter_diff();
                                    let ver = entry.buffer.version();
                                    let rope = entry.buffer.rope().clone();
                                    let lang = entry.language;
                                    entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, lang));
                                    (ver, rope, lang)
                                };
                                if let Some(worker) = &self.syntax_worker {
                                    worker.send(SyntaxRequest::ParseFull {
                                        buffer_id: buf_id,
                                        version: new_ver,
                                        language: lang,
                                        rope: new_rope,
                                    });
                                }
                                if let Some(sup) = &self.lsp_supervisor
                                    && let Some(entry) = self.buffers.get(&buf_id)
                                {
                                    sup.notify_did_open(&entry.buffer, entry.language);
                                }
                                self.set_dirty_for_path(&rel, false);
                            }
                        } else {
                            // Untracked file was removed on discard.
                            self.close_tabs_for_path(&rel);
                        }
                    }
                }
            }
            // Reconcile any open WorkingTree diff buffers from disk and reload Git baselines.
            let wt_rels: Vec<PathBuf> = self
                .diff_tabs
                .values()
                .filter(|s| s.source == DiffSource::WorkingTree)
                .map(|s| s.rel_path.clone())
                .collect();
            for rel in wt_rels {
                let _ = self.reconcile_external_disk_path(&rel);
            }
            self.reload_git_diff_baselines();
        }
        self.refresh_open_diff_tabs();
        let _ = self.search_view.poll_job();
        for sess in &mut self.terminals {
            let _ = sess.drain_pty_output();
        }
        self.drain_lsp_events();
        self.sync_active_metadata();
    }

    fn drain_lsp_events(&mut self) {
        let events = match &self.lsp_supervisor {
            Some(sup) => sup.drain_events(),
            None => return,
        };
        if events.is_empty() {
            return;
        }
        for event in events {
            self.handle_lsp_event(event);
        }
    }

    fn handle_lsp_event(&mut self, event: LspEvent) {
        match event {
            LspEvent::ServerStateChanged {
                language,
                ready,
                message,
                ..
            } => {
                if ready {
                    self.lsp_status_message = Some(format!("LSP: {} ready", language.display_name()));
                } else if let Some(msg) = message {
                    self.lsp_status_message = Some(format!("LSP {}: {msg}", language.display_name()));
                } else {
                    self.lsp_status_message = None;
                }
            }
            LspEvent::DiagnosticsPublished { path, items, .. } => {
                let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                self.diagnostics.set_diagnostics(path, root, items);
            }
            LspEvent::CompletionResolved { req_id, items } => {
                let filter = self.completion_filter_from_active_buffer();
                if let Some(latency_ms) =
                    self.completion_popup
                        .set_items(req_id, items, filter, self.is_dark_theme)
                {
                    self.last_completion_latency_ms = Some(latency_ms);
                }
            }
            LspEvent::HoverResolved { req_id, blocks } => {
                self.hover_card.set_blocks(req_id, blocks);
            }
            LspEvent::LocationResolved { req_id, locations } => {
                if self.pending_def_req_id == Some(req_id) {
                    self.pending_def_req_id = None;
                    if let Some(loc) = locations.into_iter().next()
                        && let Some(path) = uri_to_path(&loc.uri)
                    {
                        self.jump_to_location(
                            &path,
                            loc.range.start.line,
                            loc.range.start.character,
                            true,
                        );
                    }
                } else if self.references_popup.pending_req_id == Some(req_id) {
                    self.references_popup.pending_req_id = None;
                    let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                    let mut items = Vec::with_capacity(locations.len());
                    for loc in locations {
                        let Some(path) = uri_to_path(&loc.uri) else {
                            continue;
                        };
                        let display_path = relativize_display_path(&path, root);
                        let preview = self.read_line_preview(&path, loc.range.start.line);
                        items.push(ResolvedReferenceItem {
                            path,
                            display_path,
                            line_0: loc.range.start.line,
                            col_utf16: loc.range.start.character,
                            line_1: loc.range.start.line.saturating_add(1),
                            col_1: loc.range.start.character.saturating_add(1),
                            preview,
                        });
                    }
                    self.references_popup.items = items;
                    self.references_popup.selected = 0;
                    self.references_popup.open = true;
                }
            }
            LspEvent::FormattingEdits {
                req_id,
                buffer_id,
                version,
                edits,
            } => {
                let is_format_on_save = self.pending_format_on_save_reqs.remove(&req_id);
                let version_matches = self
                    .buffers
                    .get(&buffer_id)
                    .is_some_and(|e| e.buffer.version() == version);
                if !version_matches {
                    return;
                }
                if !edits.is_empty() {
                    let _ = self.apply_lsp_edits_to_buffer(buffer_id, &edits);
                }
                if is_format_on_save && !edits.is_empty() {
                    self.saving_after_format = true;
                    let _ = self.save_buffer_by_id(buffer_id);
                    self.saving_after_format = false;
                }
            }
            LspEvent::WorkspaceEditApplied { req_id, edit, .. } => {
                if req_id.is_some() && self.rename_popup.pending_req_id == req_id {
                    self.rename_popup.pending_req_id = None;
                }
                self.apply_workspace_edit(&edit);
            }
        }
    }

    fn submit_syntax_delta(&mut self, buffer_id: BufferId, delta: &EditDelta) {
        if !delta.changed {
            return;
        }
        let Some(entry) = self.buffers.get(&buffer_id) else {
            return;
        };
        let Some(worker) = &self.syntax_worker else {
            return;
        };
        if !self.worker_seeded_buffers.contains(&buffer_id) || delta.ts_edits.is_empty() {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id,
                version: delta.version,
                language: entry.language,
                rope: entry.buffer.rope().clone(),
            });
            self.worker_seeded_buffers.insert(buffer_id);
            return;
        }
        let edits: Vec<rscode_syntax::InputEdit> =
            delta.ts_edits.iter().map(ts_edit_to_input_edit).collect();
        if edits.len() == 1 {
            worker.send(SyntaxRequest::ParseIncremental {
                buffer_id,
                version: delta.version,
                rope: entry.buffer.rope().clone(),
                edit: edits[0],
            });
        } else {
            worker.send(SyntaxRequest::ParseIncrementalBatch {
                buffer_id,
                version: delta.version,
                rope: entry.buffer.rope().clone(),
                edits,
            });
        }
    }

    /// Sets the registered `WorkbenchFontKinds` returned by `configure_fonts`.
    pub fn set_font_kinds(&mut self, kinds: WorkbenchFontKinds) {
        self.font_kinds = kinds;
    }

    /// Imports pre-rasterized SVG icons from an `SvgIconCache` into cached `cpui::Bitmap` handles.
    pub fn cache_svg_bitmaps(&mut self, cache: &SvgIconCache, keys: impl IntoIterator<Item = u32>) {
        for key in keys {
            if let Some(bmp) = cache.get(key)
                && let Some(cpui_bmp) =
                    Bitmap::from_rgba(u32::from(bmp.width), u32::from(bmp.height), bmp.rgba.clone())
            {
                self.icon_bitmaps.insert(key, cpui_bmp);
            }
        }
    }

    /// Builds default window `Options` configured for pure-CPU desktop presentation and icon fonts.
    #[must_use]
    pub fn window_options() -> Options {
        Self::window_options_for_size(1280, 800)
    }

    /// Builds window `Options` sized from a saved session's `(width, height)`.
    #[must_use]
    pub fn window_options_for_size(width: u32, height: u32) -> Options {
        Options::new("rscode")
            .size(width.max(640), height.max(420))
            .min_size(640, 420)
            .integrated_title_bar(cfg!(target_os = "macos"))
            .fonts(Self::desktop_fonts())
            .centered()
    }

    /// Returns the most recently reported IME caret rectangle in window coordinates.
    #[must_use]
    pub const fn last_ime_window_rect(&self) -> Option<Rect> {
        self.last_ime_window_rect
    }

    /// Returns a reference to the open `BufferEntry` backing the active tab, if any.
    #[must_use]
    pub fn active_buffer_entry(&self) -> Option<&BufferEntry> {
        let path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| &t.rel_path)?;
        let id = self.path_to_buffer.get(path)?;
        self.buffers.get(id)
    }

    /// Returns a mutable reference to the open `BufferEntry` backing the active tab, if any.
    pub fn active_buffer_entry_mut(&mut self) -> Option<&mut BufferEntry> {
        let path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.clone())?;
        let id = *self.path_to_buffer.get(&path)?;
        self.buffers.get_mut(&id)
    }

    /// Returns the active buffer's `BufferId`, if any.
    #[must_use]
    pub fn active_buffer_id(&self) -> Option<BufferId> {
        let path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| &t.rel_path)?;
        self.path_to_buffer.get(path).copied()
    }

    /// Returns the active tab's `TabViewState`, if any.
    #[must_use]
    pub fn active_tab_view(&self) -> Option<&TabViewState> {
        let tab_id = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.id)?;
        self.tab_views.get(&tab_id)
    }

    /// Returns a mutable reference to the active tab's `TabViewState`.
    pub fn active_tab_view_mut(&mut self) -> Option<&mut TabViewState> {
        let tab_id = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.id)?;
        Some(self.tab_views.entry(tab_id).or_default())
    }

    /// Computes the current `WhenContext` bitflags from live workbench state.
    #[must_use]
    pub fn when_context(&self) -> WhenContext {
        let mut ctx = WhenContext::empty();
        let explorer_editing = self.explorer_inline.as_ref().is_some_and(|e| e.focused);
        if self.quick_input_open {
            ctx |= WhenContext::QUICK_INPUT_OPEN;
        } else if self.find_widget.open && self.find_widget.input_focused {
            ctx |= WhenContext::FIND_WIDGET_OPEN;
        } else if explorer_editing {
            ctx |= WhenContext::EXPLORER_FOCUS;
        } else if self.terminal_focused && self.panel_visible {
            ctx |= WhenContext::TERMINAL_FOCUS;
        } else if let Some(diff) = self.active_diff_tab()
            && !self.scm_view.commit_input_focused
            && !self.search_view.input_focused
        {
            ctx |= WhenContext::DIFF_EDITOR_FOCUS;
            if diff.source == DiffSource::WorkingTree {
                ctx |= WhenContext::EDITOR_FOCUS;
            }
        } else {
            ctx |= WhenContext::EDITOR_FOCUS;
        }
        if self.find_widget.open {
            ctx |= WhenContext::FIND_WIDGET_OPEN;
        }
        if self.completion_popup.open {
            ctx |= WhenContext::COMPLETION_OPEN;
        }
        if self.side_bar_visible && !self.zen_mode {
            ctx |= WhenContext::SIDEBAR_VISIBLE;
        }
        if self.panel_visible && !self.zen_mode {
            ctx |= WhenContext::PANEL_VISIBLE;
        }
        if self
            .active_buffer_entry()
            .is_some_and(|e| e.buffer.selections().is_multi())
        {
            ctx |= WhenContext::HAS_MULTI_CURSOR;
        }
        ctx
    }

    /// Returns the loaded `ThemeRegistry`.
    #[must_use]
    pub fn theme_registry(&self) -> &ThemeRegistry {
        &self.theme_registry
    }

    /// Returns the active resolved `ThemePackage`.
    #[must_use]
    pub fn active_theme(&self) -> &ThemePackage {
        &self.active_theme
    }

    /// Returns the active `VsCodeIconTheme` for the current appearance.
    #[must_use]
    pub fn icon_theme(&self) -> &VsCodeIconTheme {
        if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        }
    }

    /// Live-previews a theme by ID across all 6 workbench zones without writing to disk.
    pub fn preview_theme(&mut self, theme_id: &str) -> bool {
        let Some(pkg) = self.theme_registry.get(theme_id).cloned() else {
            return false;
        };
        if self.active_theme_id != pkg.id || self.is_dark_theme != pkg.is_dark {
            self.active_theme_id = pkg.id.clone();
            self.colors = pkg.colors.clone();
            self.is_dark_theme = pkg.is_dark;
            self.active_theme = pkg;
            self.theme_dirty = true;
            let term_palette = TerminalPalette::from_workbench_colors(&self.colors);
            for sess in &mut self.terminals {
                sess.set_palette(term_palette);
            }
        }
        true
    }

    /// Commits a theme by ID and persists `settings.json` when a settings path is configured.
    pub fn commit_theme(&mut self, theme_id: &str) -> bool {
        if !self.preview_theme(theme_id) {
            return false;
        }
        self.committed_theme_id = theme_id.to_owned();
        if let Some(path) = self.settings_path.as_deref() {
            self.settings.color_theme = self.committed_theme_id.clone();
            match settings::save_settings(path, &self.settings) {
                Ok(()) => self.last_settings_error = None,
                Err(err) => self.last_settings_error = Some(err.to_string()),
            }
        }
        true
    }

    /// Reverts the active preview back to `committed_theme_id`.
    pub fn revert_theme_preview(&mut self) {
        let committed = self.committed_theme_id.clone();
        self.preview_theme(&committed);
    }

    /// Opens an in-memory buffer at `rel_path` (used for virtual buffers and benchmarks).
    pub fn open_memory_buffer(&mut self, rel_path: PathBuf, text: &str, preview: bool) -> BufferId {
        let lang = LanguageId::from_path(&rel_path);
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let mut buf = TextBuffer::from_str(id, text);
        buf.set_path(Some(rel_path.clone()));
        let mut engine = SyntaxEngine::new();
        let snap = if text.len() <= 512 * 1024 {
            engine.parse_full(id, buf.version(), lang, buf.rope())
        } else {
            Arc::new(empty_syntax_snapshot(id, buf.version(), lang))
        };
        let ver = buf.version();
        let line_ending = buf.line_ending();
        let crumbs = build_breadcrumbs_for_path(&rel_path, &snap, 0);
        let title = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();

        self.path_to_buffer.insert(rel_path.clone(), id);
        self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
        if let Some(worker) = &self.syntax_worker
            && let Some(entry) = self.buffers.get(&id)
        {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: id,
                version: ver,
                language: lang,
                rope: entry.buffer.rope().clone(),
            });
            self.worker_seeded_buffers.insert(id);
        }

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path,
            language: lang,
            kind: TabKind::Text,
            is_preview: preview,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending,
            breadcrumbs: crumbs,
        };
        self.tab_views.insert(tab_id, TabViewState::default());
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, preview);
        }
        self.find_widget.mark_dirty();
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        id
    }

    fn load_buffer_if_needed(&mut self, rel_path: &Path) -> Option<BufferId> {
        if let Some(&id) = self.path_to_buffer.get(rel_path) {
            return Some(id);
        }
        if let Some(index) = &self.workspace_index {
            let abs = index.root().join(rel_path);
            let bytes = match fs::read(&abs) {
                Ok(b) => b,
                Err(err) => {
                    self.last_settings_error = Some(format!("failed to read {}: {err}", abs.display()));
                    return None;
                }
            };
            let id = BufferId(self.next_buffer_id);
            self.next_buffer_id += 1;
            let buf = TextBuffer::from_bytes_auto_detect(id, Some(abs), &bytes);
            let lang = LanguageId::from_path(rel_path);
            let ver = buf.version();
            let snap = Arc::new(empty_syntax_snapshot(id, ver, lang));
            if let Some(worker) = &self.syntax_worker {
                worker.send(SyntaxRequest::ParseFull {
                    buffer_id: id,
                    version: ver,
                    language: lang,
                    rope: buf.rope().clone(),
                });
                self.worker_seeded_buffers.insert(id);
            }
            if let Some(sup) = &self.lsp_supervisor {
                sup.notify_did_open(&buf, lang);
            }
            self.path_to_buffer.insert(rel_path.to_path_buf(), id);
            self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
            return Some(id);
        }
        // Fallback for seeded M1 mode.
        let file = self
            .workspace_files
            .iter()
            .find(|f| f.rel_path == rel_path)?;
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let source = editor_groups::seeded_file_text(file);
        let mut buf = TextBuffer::from_str(id, &source);
        buf.set_path(Some(file.rel_path.clone()));
        buf.set_line_ending(file.line_ending);
        let ver = buf.version();
        let snap = Arc::new(empty_syntax_snapshot(id, ver, file.language));
        self.path_to_buffer.insert(rel_path.to_path_buf(), id);
        self.buffers.insert(id, BufferEntry::new(buf, file.language, snap));
        Some(id)
    }

    /// Opens a workspace file in the active editor group (`preview = true` for single-click).
    pub fn open_file(&mut self, rel_path: &Path, preview: bool) -> bool {
        let Some(buf_id) = self.load_buffer_if_needed(rel_path) else {
            return false;
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return false;
        };
        let title = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();
        let (line_1, col_1) = entry.buffer.primary_cursor_line_col_1based(EDITOR_TAB_WIDTH);
        let line_ending = entry.buffer.line_ending();
        let is_dirty = entry.buffer.is_dirty();
        let lang = entry.language;
        let crumbs = build_breadcrumbs_for_path(rel_path, &entry.syntax, line_1.saturating_sub(1));

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path: rel_path.to_path_buf(),
            language: lang,
            kind: TabKind::Text,
            is_preview: preview,
            is_dirty,
            cursor_line: line_1,
            cursor_col: col_1,
            line_ending,
            breadcrumbs: crumbs,
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, preview);
        }
        self.find_widget.mark_dirty();
        self.terminal_focused = false;
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        true
    }

    /// Moves the active tab's primary cursor to a 1-based `(line, col)` coordinate and scrolls into view.
    pub fn goto_line_in_active_tab(&mut self, line: u32, col: Option<u32>) {
        let line_0 = line.saturating_sub(1);
        let col_0 = col.unwrap_or(1).saturating_sub(1);
        if let Some(entry) = self.active_buffer_entry_mut() {
            let max_line = entry.buffer.line_count().saturating_sub(1);
            let clamped = line_0.min(max_line);
            let char_idx = entry
                .buffer
                .char_index_at_visual_col(clamped, col_0, EDITOR_TAB_WIDTH);
            entry
                .buffer
                .set_selections(SelectionSet::single(Selection::caret(char_idx)));
        }
        if let Some(tab) = self
            .editor_groups
            .active_group_mut()
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.cursor_line = line.max(1);
            if let Some(c) = col {
                tab.cursor_col = c.max(1);
            }
        }
        self.scroll_primary_caret_into_view();
        self.sync_active_metadata();
    }

    fn scroll_primary_caret_into_view(&mut self) {
        let Some((tab_id, buf_id)) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .and_then(|t| self.path_to_buffer.get(&t.rel_path).map(|&id| (t.id, id)))
        else {
            return;
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return;
        };
        let view = self.tab_views.entry(tab_id).or_default();
        let rect = view.last_rect;
        if rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let layout = EditorLayout::compute(entry.buffer.line_count(), self.last_cell_width);
        let hidden = editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &view.folded_lines);
        let caret = editor_canvas::compute_ime_caret_local_rect(
            &entry.buffer,
            &layout,
            &hidden,
            view.scroll_x,
            view.scroll_y,
            "",
            None,
        );
        let margin_y = layout.line_h;
        if caret.y < margin_y {
            view.scroll_y = (view.scroll_y + caret.y - margin_y).max(0.0);
        } else if caret.y + caret.h > rect.h - margin_y {
            view.scroll_y = (view.scroll_y + (caret.y + caret.h) - (rect.h - margin_y)).max(0.0);
        }
        let min_x = layout.code_origin_x;
        let max_x = rect.w - 24.0;
        if caret.x < min_x {
            view.scroll_x = (view.scroll_x + caret.x - min_x).max(0.0);
        } else if caret.x > max_x {
            view.scroll_x = (view.scroll_x + caret.x - max_x).max(0.0);
        }
    }

    fn sync_active_metadata(&mut self) {
        self.editor_group_count = self.editor_groups.leaf_count();
        let Some(active_group_id) = self.editor_groups.active_group().map(|g| g.id) else {
            return;
        };
        let Some((tab_id, buf_id)) = self
            .editor_groups
            .root
            .find_group(active_group_id)
            .and_then(EditorGroup::active_tab_ref)
            .and_then(|t| self.path_to_buffer.get(&t.rel_path).map(|&id| (t.id, id)))
        else {
            return;
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return;
        };
        entry.refresh_gutter_diff();
        let (line_1, col_1) = entry.buffer.primary_cursor_line_col_1based(EDITOR_TAB_WIDTH);
        let is_dirty = entry.buffer.is_dirty();
        let ending = entry.buffer.line_ending();
        let lang = entry.language;
        let line_0 = line_1.saturating_sub(1);
        let crumbs_key = (tab_id, entry.syntax.version, line_0);
        let need_crumbs = self.last_synced_breadcrumbs_key != Some(crumbs_key);

        let updated_crumbs = if need_crumbs {
            let rel_path = self
                .editor_groups
                .root
                .find_group(active_group_id)
                .and_then(EditorGroup::active_tab_ref)
                .map(|t| t.rel_path.clone());
            rel_path.map(|rp| {
                let entry = self.buffers.get_mut(&buf_id).expect("buffer exists");
                entry.cached_breadcrumbs(&rp, line_0).to_vec()
            })
        } else {
            None
        };

        let entry_version = self.buffers.get(&buf_id).map_or(0, |e| e.buffer.version());
        self.active_language = lang;
        self.active_line_ending = ending;

        if let Some(tab) = self
            .editor_groups
            .root
            .find_group_mut(active_group_id)
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.cursor_line = line_1;
            tab.cursor_col = col_1;
            tab.line_ending = ending;
            tab.language = lang;
            let is_diff = matches!(tab.kind, TabKind::Diff { .. });
            let is_writable_diff = match tab.kind {
                TabKind::Diff { diff_id } => self
                    .diff_tabs
                    .get(&diff_id)
                    .is_some_and(|d| d.source == DiffSource::WorkingTree),
                TabKind::Text => true,
            };
            if !is_diff && let Some(crumbs) = updated_crumbs {
                tab.breadcrumbs = crumbs;
                self.last_synced_breadcrumbs_key = Some(crumbs_key);
            }
            if is_writable_diff {
                if is_dirty {
                    tab.mark_dirty();
                } else if tab.is_dirty && entry_version > 0 && self.workspace_index.is_some() {
                    tab.is_dirty = false;
                }
            }
        }
    }

    fn apply_editor_command(&mut self, cmd: EditCommand) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let delta = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            entry.buffer.apply_edit(cmd)
        };
        if delta.changed {
            if let Some(sup) = &self.lsp_supervisor
                && let Some(entry) = self.buffers.get(&buf_id)
            {
                sup.notify_did_change(&entry.buffer, &delta);
            }
            self.submit_syntax_delta(buf_id, &delta);
            self.find_widget.mark_dirty();
            self.pin_and_mark_active_tab_dirty();
            self.scroll_primary_caret_into_view();
            self.sync_active_metadata();
        }
        delta.changed
    }

    fn pin_and_mark_active_tab_dirty(&mut self) {
        if let Some(tab) = self
            .editor_groups
            .active_group_mut()
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.mark_dirty();
        }
    }

    /// Saves the active buffer atomically to disk, emits `didSave`, and triggers formatting when
    /// `editor.formatOnSave` is enabled.
    pub fn save_active_buffer(&mut self) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let saved = self.save_buffer_by_id(buf_id);
        if saved
            && let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_save(&entry.buffer);
            if self.settings.format_on_save
                && !self.saving_after_format
                && let Some(req_id) = sup.request_formatting(buf_id, EDITOR_TAB_WIDTH, true)
            {
                self.pending_format_on_save_reqs.insert(req_id);
            }
        }
        saved
    }

    fn save_buffer_by_id(&mut self, buf_id: BufferId) -> bool {
        let save_res = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            if entry.buffer.path().is_some_and(Path::is_absolute) {
                entry.buffer.save_atomic(None)
            } else if let Some(index) = &self.workspace_index
                && let Some(rel) = entry.buffer.path().map(Path::to_path_buf)
            {
                let abs = index.root().join(rel);
                entry.buffer.save_atomic(Some(&abs))
            } else {
                entry.buffer.mark_saved();
                Ok(())
            }
        };
        match save_res {
            Ok(()) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = None;
                    entry.refresh_gutter_diff();
                }
                let saved_rel = self
                    .path_to_buffer
                    .iter()
                    .find(|(_, id)| **id == buf_id)
                    .map(|(p, _)| p.clone());
                if let Some(rel) = saved_rel {
                    self.set_dirty_for_path(&rel, false);
                }
                self.last_settings_error = None;
                self.refresh_git_scm();
                self.sync_active_metadata();
                true
            }
            Err(err) => {
                self.last_settings_error = Some(err.to_string());
                false
            }
        }
    }

    fn set_dirty_for_path(&mut self, rel_path: &Path, is_dirty: bool) {
        Self::set_dirty_for_path_in_node(
            &mut self.editor_groups.root,
            &self.diff_tabs,
            rel_path,
            is_dirty,
        );
    }

    fn set_dirty_for_path_in_node(
        node: &mut EditorGroupNode,
        diff_tabs: &HashMap<u64, DiffTabState>,
        rel_path: &Path,
        is_dirty: bool,
    ) {
        match node {
            EditorGroupNode::Leaf(group) => {
                for tab in &mut group.tabs {
                    if tab.rel_path == rel_path {
                        let writable = match tab.kind {
                            TabKind::Text => true,
                            TabKind::Diff { diff_id } => diff_tabs
                                .get(&diff_id)
                                .is_some_and(|d| d.source == DiffSource::WorkingTree),
                        };
                        if !writable {
                            continue;
                        }
                        if is_dirty {
                            tab.mark_dirty();
                        } else {
                            tab.is_dirty = false;
                        }
                    }
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::set_dirty_for_path_in_node(first, diff_tabs, rel_path, is_dirty);
                Self::set_dirty_for_path_in_node(second, diff_tabs, rel_path, is_dirty);
            }
        }
    }

    fn undo_active_buffer(&mut self) {
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        let Some(delta) = self.buffers.get_mut(&buf_id).and_then(|e| e.buffer.undo()) else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_change(&entry.buffer, &delta);
        }
        self.submit_syntax_delta(buf_id, &delta);
        self.find_widget.mark_dirty();
        let still_dirty = self
            .buffers
            .get(&buf_id)
            .is_some_and(|e| e.buffer.is_dirty());
        if let Some(tab) = self
            .editor_groups
            .active_group_mut()
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.is_dirty = still_dirty;
        }
        self.scroll_primary_caret_into_view();
        self.refresh_open_diff_tabs();
        self.sync_active_metadata();
    }

    fn redo_active_buffer(&mut self) {
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        let Some(delta) = self.buffers.get_mut(&buf_id).and_then(|e| e.buffer.redo()) else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_change(&entry.buffer, &delta);
        }
        self.submit_syntax_delta(buf_id, &delta);
        self.find_widget.mark_dirty();
        let still_dirty = self
            .buffers
            .get(&buf_id)
            .is_some_and(|e| e.buffer.is_dirty());
        if let Some(tab) = self
            .editor_groups
            .active_group_mut()
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.is_dirty = still_dirty;
        }
        self.scroll_primary_caret_into_view();
        self.refresh_open_diff_tabs();
        self.sync_active_metadata();
    }

    fn selected_text_in_active_buffer(&self) -> Option<String> {
        let entry = self.active_buffer_entry()?;
        let sels = entry.buffer.selections().as_slice();
        let mut parts = Vec::new();
        for s in sels {
            if !s.is_caret() {
                parts.push(entry.buffer.rope().slice(s.start()..s.end()).to_string());
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    }

    fn open_find_widget(&mut self, expand_replace: bool) {
        let seed = self
            .active_buffer_entry()
            .and_then(|e| {
                let p = e.buffer.selections().primary();
                (!p.is_caret()).then(|| e.buffer.rope().slice(p.start()..p.end()).to_string())
            })
            .filter(|s| !s.contains('\n'));
        self.find_widget.open_widget(expand_replace, seed);
        if let Some(buf_id) = self.active_buffer_id()
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            self.find_widget.refresh_for_buffer(&entry.buffer);
        }
    }

    fn jump_to_find_match(&mut self, range: Range<usize>) {
        if let Some(entry) = self.active_buffer_entry_mut() {
            entry
                .buffer
                .set_selections(SelectionSet::single(Selection::range(
                    range.start,
                    range.end,
                )));
        }
        self.scroll_primary_caret_into_view();
        self.sync_active_metadata();
    }

    fn apply_find_action(&mut self, action: FindWidgetAction) {
        match action {
            FindWidgetAction::None => {}
            FindWidgetAction::Close => {
                self.find_widget.close();
                self.focus_editor_pending = true;
            }
            FindWidgetAction::NextMatch => {
                if let Some(buf_id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                }
                if let Some(range) = self.find_widget.step_next() {
                    self.jump_to_find_match(range);
                }
            }
            FindWidgetAction::PrevMatch => {
                if let Some(buf_id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                }
                if let Some(range) = self.find_widget.step_prev() {
                    self.jump_to_find_match(range);
                }
            }
            FindWidgetAction::ReplaceCurrent => {
                let Some(buf_id) = self.active_buffer_id() else {
                    return;
                };
                if let Some(entry) = self.buffers.get(&buf_id) {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                }
                let Some(range) = self
                    .find_widget
                    .matches()
                    .get(self.find_widget.active_match)
                    .cloned()
                else {
                    return;
                };
                let query = self.find_widget.query.clone();
                let replacement = self.find_widget.replace_text.clone();
                let opts = self.find_widget.options();
                let res = self
                    .buffers
                    .get_mut(&buf_id)
                    .map(|e| e.buffer.replace_match(range, &query, &replacement, opts));
                if let Some(Ok(delta)) = res {
                    self.submit_syntax_delta(buf_id, &delta);
                    self.find_widget.mark_dirty();
                    self.pin_and_mark_active_tab_dirty();
                    self.sync_active_metadata();
                    if let Some(entry) = self.buffers.get(&buf_id) {
                        self.find_widget.refresh_for_buffer(&entry.buffer);
                    }
                } else if let Some(Err(err)) = res {
                    self.find_widget.error = Some(err);
                }
            }
            FindWidgetAction::ReplaceAll => {
                let Some(buf_id) = self.active_buffer_id() else {
                    return;
                };
                let query = self.find_widget.query.clone();
                let replacement = self.find_widget.replace_text.clone();
                let opts = self.find_widget.options();
                let res = self
                    .buffers
                    .get_mut(&buf_id)
                    .map(|e| e.buffer.replace_all(&query, &replacement, opts));
                if let Some(Ok((count, delta))) = res {
                    if count > 0 {
                        self.submit_syntax_delta(buf_id, &delta);
                        self.find_widget.mark_dirty();
                        self.pin_and_mark_active_tab_dirty();
                        self.sync_active_metadata();
                        if let Some(entry) = self.buffers.get(&buf_id) {
                            self.find_widget.refresh_for_buffer(&entry.buffer);
                        }
                    }
                } else if let Some(Err(err)) = res {
                    self.find_widget.error = Some(err);
                }
            }
        }
    }

    fn apply_explorer_action(&mut self, action: ExplorerAction, ui: &mut Ui<'_>) {
        match action {
            ExplorerAction::None => {}
            ExplorerAction::ToggleDir { node_id } => {
                if let Some(index) = &mut self.workspace_index {
                    index.toggle_dir(node_id);
                } else if let Some(node) = self.explorer_nodes.iter_mut().find(|n| n.id == node_id)
                {
                    node.expanded = !node.expanded;
                }
            }
            ExplorerAction::OpenFile { rel_path, preview } => {
                self.open_file(&rel_path, preview);
            }
            ExplorerAction::BeginCreateFile { parent_dir } => {
                if let Some(index) = &mut self.workspace_index {
                    index.expand_ancestors(&parent_dir);
                }
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFile,
                    base_dir: parent_dir,
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::BeginCreateFolder { parent_dir } => {
                if let Some(index) = &mut self.workspace_index {
                    index.expand_ancestors(&parent_dir);
                }
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFolder,
                    base_dir: parent_dir,
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::BeginRename {
                rel_path,
                current_name,
            } => {
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::Rename,
                    base_dir: rel_path.parent().map_or_else(PathBuf::new, Path::to_path_buf),
                    target_rel: rel_path,
                    input: current_name,
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::CopyRelativePath { rel_path } => {
                let text = rel_path.to_string_lossy().into_owned();
                ui.copy_text(&text);
                self.clipboard_mirror = Some(text.clone());
                self.last_copied_rel_path = Some(text);
            }
            ExplorerAction::MoveToTrash { rel_path } => {
                if let Some(index) = &mut self.workspace_index {
                    match index.move_to_trash(&rel_path) {
                        Ok(()) => {
                            self.close_tabs_for_path(&rel_path);
                            self.last_settings_error = None;
                            self.refresh_git_scm();
                        }
                        Err(err) => {
                            self.last_settings_error = Some(err.to_string());
                        }
                    }
                } else {
                    self.explorer_nodes.retain(|n| n.rel_path != rel_path);
                    self.close_tabs_for_path(&rel_path);
                }
            }
            ExplorerAction::CancelInline => {
                self.explorer_inline = None;
                self.focus_editor_pending = true;
            }
            ExplorerAction::SubmitInline => {
                self.commit_explorer_inline();
            }
        }
    }

    fn commit_explorer_inline(&mut self) {
        let Some(edit) = self.explorer_inline.take() else {
            return;
        };
        let name = edit.input.trim();
        if name.is_empty() {
            return;
        }
        let Some(index) = &mut self.workspace_index else {
            return;
        };
        match edit.kind {
            InlineEditKind::NewFile => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                match index.create_file(&new_rel) {
                    Ok(_) => {
                        let _ = self.open_file(&new_rel, false);
                        self.refresh_git_scm();
                    }
                    Err(err) => self.last_settings_error = Some(err.to_string()),
                }
            }
            InlineEditKind::NewFolder => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                if let Err(err) = index.create_dir(&new_rel) {
                    self.last_settings_error = Some(err.to_string());
                } else {
                    self.refresh_git_scm();
                }
            }
            InlineEditKind::Rename => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                let old_rel = edit.target_rel;
                if new_rel == old_rel {
                    return;
                }
                match index.rename_entry(&old_rel, &new_rel) {
                    Ok(_) => {
                        let abs_new = self
                            .workspace_index
                            .as_ref()
                            .map(|i| i.root().join(&new_rel));
                        self.rename_open_tabs(&old_rel, &new_rel, abs_new);
                        self.refresh_git_scm();
                    }
                    Err(err) => self.last_settings_error = Some(err.to_string()),
                }
            }
        }
    }

    fn close_tabs_for_path(&mut self, rel_path: &Path) {
        if let Some(buf_id) = self.path_to_buffer.remove(rel_path) {
            if let Some(sup) = &self.lsp_supervisor {
                sup.notify_did_close(buf_id);
            }
            self.buffers.remove(&buf_id);
            self.worker_seeded_buffers.remove(&buf_id);
            if let Some(worker) = &self.syntax_worker {
                worker.send(SyntaxRequest::CloseBuffer { buffer_id: buf_id });
            }
        }
        Self::close_matching_tabs_in_node(&mut self.editor_groups.root, rel_path);
        self.prune_unreferenced_diff_tabs();
        self.sync_active_metadata();
    }

    fn path_is_open_in_node(node: &EditorGroupNode, rel_path: &Path) -> bool {
        match node {
            EditorGroupNode::Leaf(group) => group.tabs.iter().any(|t| t.rel_path == rel_path),
            EditorGroupNode::Split { first, second, .. } => {
                Self::path_is_open_in_node(first, rel_path)
                    || Self::path_is_open_in_node(second, rel_path)
            }
        }
    }

    fn close_buffer_if_unreferenced(&mut self, rel_path: &Path) {
        if Self::path_is_open_in_node(&self.editor_groups.root, rel_path) {
            return;
        }
        if let Some(buf_id) = self.path_to_buffer.remove(rel_path) {
            if let Some(sup) = &self.lsp_supervisor {
                sup.notify_did_close(buf_id);
            }
            self.buffers.remove(&buf_id);
            self.worker_seeded_buffers.remove(&buf_id);
            if let Some(worker) = &self.syntax_worker {
                worker.send(SyntaxRequest::CloseBuffer { buffer_id: buf_id });
            }
            if self.completion_popup.buffer_id == Some(buf_id) {
                self.completion_popup.close();
            }
        }
    }

    fn close_matching_tabs_in_node(node: &mut EditorGroupNode, rel_path: &Path) {
        match node {
            EditorGroupNode::Leaf(group) => {
                group.tabs.retain(|t| t.rel_path != rel_path);
                if group.active_tab >= group.tabs.len() {
                    group.active_tab = group.tabs.len().saturating_sub(1);
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::close_matching_tabs_in_node(first, rel_path);
                Self::close_matching_tabs_in_node(second, rel_path);
            }
        }
    }

    fn rename_open_tabs(&mut self, old_rel: &Path, new_rel: &Path, abs_new: Option<PathBuf>) {
        if let Some(buf_id) = self.path_to_buffer.remove(old_rel) {
            self.path_to_buffer.insert(new_rel.to_path_buf(), buf_id);
            if let Some(entry) = self.buffers.get_mut(&buf_id) {
                entry.buffer.set_path(abs_new);
                entry.language = LanguageId::from_path(new_rel);
            }
        }
        let new_title = new_rel
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();
        Self::rename_tabs_in_node(&mut self.editor_groups.root, old_rel, new_rel, &new_title);
        self.sync_active_metadata();
    }

    fn rename_tabs_in_node(
        node: &mut EditorGroupNode,
        old_rel: &Path,
        new_rel: &Path,
        new_title: &str,
    ) {
        match node {
            EditorGroupNode::Leaf(group) => {
                for tab in &mut group.tabs {
                    if tab.rel_path == old_rel {
                        tab.rel_path = new_rel.to_path_buf();
                        tab.title = new_title.to_owned();
                        tab.language = LanguageId::from_path(new_rel);
                    }
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::rename_tabs_in_node(first, old_rel, new_rel, new_title);
                Self::rename_tabs_in_node(second, old_rel, new_rel, new_title);
            }
        }
    }

    /// Opens Quick Input in the specified mode with initial query text.
    pub fn open_quick_input(&mut self, mode: QuickInputMode, query: String) {
        self.quick_input_open = true;
        self.quick_input_mode = mode;
        self.quick_input_query = query;
        self.quick_input_selected = 0;
    }

    /// Closes Quick Input, reverting any uncommitted Theme Picker live preview.
    pub fn close_quick_input(&mut self, revert_theme: bool) {
        if revert_theme && self.quick_input_mode == QuickInputMode::ThemePicker {
            self.revert_theme_preview();
        }
        self.quick_input_open = false;
        self.quick_input_query.clear();
        self.quick_input_selected = 0;
        self.quick_input_mode = QuickInputMode::Files;
        self.focus_editor_pending = true;
    }

    /// Executes a resolved `CommandId` against workbench state.
    pub fn execute_command(&mut self, id: CommandId) {
        self.last_command = Some(id);
        match id {
            CommandId::SHOW_COMMANDS => {
                self.open_quick_input(QuickInputMode::Commands, ">".to_owned());
            }
            CommandId::QUICK_OPEN => {
                self.open_quick_input(QuickInputMode::Files, String::new());
            }
            CommandId::GOTO_LINE => {
                self.open_quick_input(QuickInputMode::GotoLine, ":".to_owned());
            }
            CommandId::TOGGLE_SIDEBAR => {
                self.side_bar_visible = !self.side_bar_visible;
            }
            CommandId::TOGGLE_PANEL => {
                self.panel_visible = !self.panel_visible;
                if self.panel_visible {
                    if self.live_pty_enabled && self.panel_tab == PanelTab::Terminal {
                        self.ensure_terminal_for_panel();
                        self.terminal_focused = true;
                        self.focus_terminal_pending = true;
                    }
                } else {
                    self.terminal_focused = false;
                }
            }
            CommandId::TOGGLE_TERMINAL => {
                if !self.panel_visible {
                    self.panel_visible = true;
                    self.panel_tab = PanelTab::Terminal;
                    self.ensure_terminal_for_panel();
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                } else if self.panel_tab != PanelTab::Terminal || !self.terminal_focused {
                    self.panel_tab = PanelTab::Terminal;
                    self.ensure_terminal_for_panel();
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                } else {
                    self.panel_visible = false;
                    self.terminal_focused = false;
                }
            }
            CommandId::TERMINAL_NEW => {
                self.new_terminal();
            }
            CommandId::TERMINAL_KILL => {
                self.kill_active_terminal();
            }
            CommandId::TERMINAL_CLEAR => {
                self.clear_active_terminal();
            }
            CommandId::VIEW_EXPLORER => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
            }
            CommandId::VIEW_SEARCH => {
                self.activity_view = ActivityView::Search;
                self.side_bar_visible = true;
                self.search_view.focus_query_pending = true;
                self.terminal_focused = false;
            }
            CommandId::REPLACE_IN_FILES => {
                self.activity_view = ActivityView::Search;
                self.side_bar_visible = true;
                self.search_view.replace_expanded = true;
                self.search_view.focus_query_pending = self.search_view.query.is_empty();
                self.search_view.focus_replace_pending = !self.search_view.query.is_empty();
                self.terminal_focused = false;
            }
            CommandId::VIEW_SCM => {
                self.activity_view = ActivityView::SourceControl;
                self.side_bar_visible = true;
                self.scm_view.focus_commit_pending = true;
                self.terminal_focused = false;
                self.refresh_git_scm();
            }
            CommandId::DIFF_NEXT_CHANGE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    let _ = state.next_change();
                }
            }
            CommandId::DIFF_PREV_CHANGE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    let _ = state.prev_change();
                }
            }
            CommandId::DIFF_TOGGLE_INLINE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    state.toggle_inline();
                }
            }
            CommandId::GIT_COMMIT => {
                let msg = self.scm_view.commit_message.trim().to_owned();
                if msg.is_empty() {
                    self.scm_view.error_message =
                        Some("Commit message must not be empty".to_owned());
                    self.scm_view.status_message = None;
                } else if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.commit(self.scm_view.commit_message.clone());
                    self.scm_view.commit_message.clear();
                    self.scm_view.status_message = Some("Commit submitted...".to_owned());
                } else {
                    self.scm_view.error_message = Some("No Git repository open".to_owned());
                }
            }
            CommandId::GIT_STAGE_ALL => {
                if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.stage_all();
                }
            }
            CommandId::GIT_UNSTAGE_ALL => {
                if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.unstage_all();
                }
            }
            CommandId::GIT_REFRESH => {
                self.refresh_git_scm();
            }
            CommandId::SPLIT_EDITOR => {
                self.editor_groups.split_active(SplitAxis::Horizontal);
                if let Some(tab) = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                {
                    self.tab_views.entry(tab.id).or_default();
                }
                self.focus_editor_pending = true;
                self.sync_active_metadata();
            }
            CommandId::CLOSE_ACTIVE_EDITOR => {
                let closing_path = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                    .map(|t| t.rel_path.clone());
                self.editor_groups.close_active_tab_or_group();
                self.prune_unreferenced_diff_tabs();
                if let Some(rel) = closing_path {
                    self.close_buffer_if_unreferenced(&rel);
                }
                self.sync_active_metadata();
            }
            CommandId::TOGGLE_ZEN_MODE => {
                self.zen_mode = !self.zen_mode;
            }
            CommandId::SELECT_THEME => {
                self.open_quick_input(QuickInputMode::ThemePicker, String::new());
                let all = self.theme_registry.all();
                let alt_idx = all
                    .iter()
                    .position(|t| t.id != self.committed_theme_id)
                    .unwrap_or(0);
                self.quick_input_selected = alt_idx;
                if let Some(target) = all.get(alt_idx) {
                    let preview_id = target.id.clone();
                    self.preview_theme(&preview_id);
                }
            }
            CommandId::SAVE => {
                let _ = self.save_active_buffer();
            }
            CommandId::UNDO => {
                self.undo_active_buffer();
            }
            CommandId::REDO => {
                self.redo_active_buffer();
            }
            CommandId::SELECT_ALL => {
                if let Some(entry) = self.active_buffer_entry_mut() {
                    entry.buffer.select_all();
                }
                self.sync_active_metadata();
            }
            CommandId::ADD_NEXT_FIND_MATCH => {
                if let Some(entry) = self.active_buffer_entry_mut()
                    && entry.buffer.add_next_match_selection()
                {
                    self.scroll_primary_caret_into_view();
                    self.sync_active_metadata();
                }
            }
            CommandId::MOVE_LINES_UP => {
                let _ = self.apply_editor_command(EditCommand::MoveLinesUp);
            }
            CommandId::MOVE_LINES_DOWN => {
                let _ = self.apply_editor_command(EditCommand::MoveLinesDown);
            }
            CommandId::COMMENT_LINE => {
                let prefix = comment_prefix_for_language(self.active_language);
                let _ = self.apply_editor_command(EditCommand::ToggleLineComment { prefix });
            }
            CommandId::FIND_IN_FILE => {
                self.open_find_widget(false);
            }
            CommandId::REPLACE_IN_FILE => {
                self.open_find_widget(true);
            }
            CommandId::FIND_NEXT => {
                if !self.find_widget.open {
                    self.open_find_widget(false);
                } else {
                    self.apply_find_action(FindWidgetAction::NextMatch);
                }
            }
            CommandId::FIND_PREV => {
                if !self.find_widget.open {
                    self.open_find_widget(false);
                } else {
                    self.apply_find_action(FindWidgetAction::PrevMatch);
                }
            }
            CommandId::EXPLORER_NEW_FILE => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFile,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            CommandId::EXPLORER_NEW_FOLDER => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFolder,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            CommandId::COPY_RELATIVE_FILE_PATH => {
                if let Some(tab) = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                {
                    let rel = tab.rel_path.to_string_lossy().into_owned();
                    self.clipboard_mirror = Some(rel.clone());
                    self.last_copied_rel_path = Some(rel);
                }
            }
            CommandId::TRIGGER_SUGGEST => {
                self.trigger_completion();
            }
            CommandId::SHOW_HOVER => {
                self.trigger_hover();
            }
            CommandId::REVEAL_DEFINITION => {
                self.trigger_definition();
            }
            CommandId::FIND_REFERENCES => {
                self.trigger_references();
            }
            CommandId::RENAME_SYMBOL => {
                self.trigger_rename();
            }
            CommandId::FORMAT_DOCUMENT => {
                self.trigger_format_document();
            }
            CommandId::VIEW_PROBLEMS => {
                self.panel_visible = true;
                self.panel_tab = PanelTab::Problems;
                self.terminal_focused = false;
            }
            CommandId::NAVIGATE_BACK => {
                self.navigate_back();
            }
            CommandId::NAVIGATE_FORWARD => {
                self.navigate_forward();
            }
            _ => {}
        }
    }

    /// Triggers an LSP completion request at the active editor caret (`Ctrl+Space` or `.` / `::`).
    pub fn trigger_completion(&mut self) {
        let Some((buf_id, pos, char_idx, lang)) = self.active_lsp_cursor() else {
            return;
        };
        // Scan backward across identifier chars so mid-word `Ctrl+Space` filters and replaces the prefix.
        let trigger_char_idx = self.buffers.get(&buf_id).map_or(char_idx, |entry| {
            let rope = entry.buffer.rope();
            let mut idx = char_idx.min(rope.len_chars());
            while idx > 0 {
                let ch = rope.char(idx - 1);
                if ch.is_alphanumeric() || ch == '_' {
                    idx -= 1;
                } else {
                    break;
                }
            }
            idx
        });
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        let req_id = match &self.lsp_supervisor {
            Some(sup) => {
                let _ = lang;
                sup.request_completion(buf_id, pos)
            }
            None => return,
        };
        if let Some(req_id) = req_id {
            self.completion_popup.begin_request(
                req_id,
                buf_id,
                trigger_char_idx,
                (win_x, win_y),
                line_h,
            );
        }
    }

    /// Accepts the completion candidate at `original_index` and applies its edits (including `additional_text_edits`).
    pub fn accept_completion_item(&mut self, original_index: usize) -> bool {
        let Some(buf_id) = self.completion_popup.buffer_id else {
            self.completion_popup.close();
            return false;
        };
        let Some(entry) = self.completion_popup.items.get(original_index) else {
            self.completion_popup.close();
            return false;
        };
        let item = entry.item.clone();
        let trigger_char_idx = self.completion_popup.trigger_char_idx;
        self.completion_popup.close();

        let (encoding, caret_char_idx) = {
            let Some(buf_entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(buf_entry.language));
            (enc, buf_entry.buffer.selections().primary().head)
        };

        let mut edits: Vec<lsp_types::TextEdit> = Vec::new();
        if let Some(additional) = item.additional_text_edits {
            edits.extend(additional);
        }
        if let Some(text_edit) = item.text_edit {
            match text_edit {
                lsp_types::CompletionTextEdit::Edit(e) => edits.push(e),
                lsp_types::CompletionTextEdit::InsertAndReplace(ir) => {
                    edits.push(lsp_types::TextEdit {
                        range: ir.insert,
                        new_text: ir.new_text,
                    });
                }
            }
        } else {
            let new_text = item.insert_text.unwrap_or(item.label);
            let Some(buf_entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let replace_start = trigger_char_idx.min(caret_char_idx);
            let start_pos = char_idx_to_lsp_position(buf_entry.buffer.rope(), replace_start, encoding);
            let end_pos = char_idx_to_lsp_position(buf_entry.buffer.rope(), caret_char_idx, encoding);
            edits.push(lsp_types::TextEdit {
                range: lsp_types::Range::new(start_pos, end_pos),
                new_text,
            });
        }

        self.apply_lsp_edits_to_buffer(buf_id, &edits)
    }

    /// Triggers a pure-CPU LSP hover request at the active editor caret (`Cmd/Ctrl+K Cmd/Ctrl+I`).
    pub fn trigger_hover(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_hover(buf_id, pos)
        {
            self.hover_card
                .begin_request(req_id, char_idx, (win_x, win_y), line_h);
        }
    }

    /// Triggers LSP go-to-definition at the active editor caret (`F12` or `Cmd/Ctrl+Click`).
    pub fn trigger_definition(&mut self) {
        let Some((buf_id, pos, _, _)) = self.active_lsp_cursor() else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_definition(buf_id, pos)
        {
            self.pending_def_req_id = Some(req_id);
        }
    }

    /// Triggers LSP find-references at the active editor caret (`Shift+F12`).
    pub fn trigger_references(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let symbol = self
            .buffers
            .get(&buf_id)
            .map(|e| {
                let wr = e.buffer.word_range_at(char_idx);
                e.buffer.rope().slice(wr.start..wr.end).to_string()
            })
            .unwrap_or_default();
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_references(buf_id, pos, true)
        {
            self.references_popup.pending_req_id = Some(req_id);
            self.references_popup.title = symbol;
        }
    }

    /// Opens the inline `F2` rename popup seeded with the identifier under the active caret.
    pub fn trigger_rename(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let current_name = self
            .buffers
            .get(&buf_id)
            .map(|e| {
                let wr = e.buffer.word_range_at(char_idx);
                e.buffer.rope().slice(wr.start..wr.end).to_string()
            })
            .unwrap_or_default();
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        self.rename_popup
            .open_at(buf_id, pos, current_name, (win_x, win_y), line_h);
    }

    /// Submits the active inline rename input as a `textDocument/rename` request.
    pub fn submit_rename(&mut self) {
        let new_name = self.rename_popup.input.trim().to_owned();
        let (Some(buf_id), Some(pos)) = (self.rename_popup.buffer_id, self.rename_popup.position)
        else {
            self.rename_popup.close();
            return;
        };
        self.rename_popup.close();
        if new_name.is_empty() {
            return;
        }
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_rename(buf_id, pos, new_name)
        {
            self.rename_popup.pending_req_id = Some(req_id);
        }
        self.focus_editor_pending = true;
    }

    /// Triggers LSP whole-document formatting for the active buffer (`Shift+Alt+F`).
    pub fn trigger_format_document(&mut self) {
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor {
            let _ = sup.request_formatting(buf_id, EDITOR_TAB_WIDTH, true);
        }
    }

    /// Navigates backward along the `F12` / `Cmd+Click` jump stack (`Ctrl+-` / `Alt+Left`).
    pub fn navigate_back(&mut self) {
        let Some(target) = self.nav_back_stack.pop() else {
            return;
        };
        if let Some(cur) = self.current_nav_location() {
            self.nav_forward_stack.push(cur);
        }
        if self.open_file(&target.path, false) {
            self.goto_line_in_active_tab(target.line_1, Some(target.col_1));
        }
    }

    /// Navigates forward along the jump stack (`Ctrl+Shift+-` / `Alt+Right`).
    pub fn navigate_forward(&mut self) {
        let Some(target) = self.nav_forward_stack.pop() else {
            return;
        };
        if let Some(cur) = self.current_nav_location() {
            self.nav_back_stack.push(cur);
        }
        if self.open_file(&target.path, false) {
            self.goto_line_in_active_tab(target.line_1, Some(target.col_1));
        }
    }

    fn current_nav_location(&self) -> Option<NavLocation> {
        let tab = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?;
        Some(NavLocation {
            path: tab.rel_path.clone(),
            line_1: tab.cursor_line,
            col_1: tab.cursor_col,
        })
    }

    fn active_lsp_cursor(&self) -> Option<(BufferId, lsp_types::Position, usize, LanguageId)> {
        let buf_id = self.active_buffer_id()?;
        let entry = self.buffers.get(&buf_id)?;
        let char_idx = entry.buffer.selections().primary().head;
        let enc = self
            .lsp_supervisor
            .as_ref()
            .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
        let pos = char_idx_to_lsp_position(entry.buffer.rope(), char_idx, enc);
        Some((buf_id, pos, char_idx, entry.language))
    }

    fn caret_window_pos_for_active(&self) -> (f32, f32, f32) {
        let Some(tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
        else {
            return (360.0, 120.0, EDITOR_LINE_HEIGHT);
        };
        let Some(&buf_id) = self.path_to_buffer.get(&tab.rel_path) else {
            return (360.0, 120.0, EDITOR_LINE_HEIGHT);
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return (360.0, 120.0, EDITOR_LINE_HEIGHT);
        };
        let view = self.tab_views.get(&tab.id);
        let (scroll_x, scroll_y, rect) =
            view.map_or((0.0, 0.0, Rect::default()), |v| (v.scroll_x, v.scroll_y, v.last_rect));
        let layout = EditorLayout::compute(entry.buffer.line_count(), self.last_cell_width);
        let hidden = view
            .map(|v| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &v.folded_lines))
            .unwrap_or_default();
        let local = editor_canvas::compute_ime_caret_local_rect(
            &entry.buffer,
            &layout,
            &hidden,
            scroll_x,
            scroll_y,
            "",
            None,
        );
        (rect.x + local.x, rect.y + local.y, local.h)
    }

    fn completion_filter_from_active_buffer(&self) -> String {
        let Some(buf_id) = self.completion_popup.buffer_id else {
            return String::new();
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return String::new();
        };
        let head = entry.buffer.selections().primary().head;
        let start = self.completion_popup.trigger_char_idx.min(head);
        let slice = entry.buffer.rope().slice(start..head);
        slice.to_string()
    }

    fn apply_lsp_edits_to_buffer(
        &mut self,
        buf_id: BufferId,
        edits: &[lsp_types::TextEdit],
    ) -> bool {
        let Some(delta) = ({
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
            apply_lsp_text_edits(&mut entry.buffer, edits, enc)
        }) else {
            return false;
        };
        if delta.changed {
            if let Some(sup) = &self.lsp_supervisor
                && let Some(entry) = self.buffers.get(&buf_id)
            {
                sup.notify_did_change(&entry.buffer, &delta);
            }
            self.submit_syntax_delta(buf_id, &delta);
            self.find_widget.mark_dirty();
            let rel_opt = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone());
            if let Some(rel) = rel_opt {
                self.set_dirty_for_path(&rel, true);
            }
            self.scroll_primary_caret_into_view();
            self.sync_active_metadata();
        }
        delta.changed
    }

    fn apply_workspace_edit(&mut self, edit: &lsp_types::WorkspaceEdit) {
        let mut grouped: Vec<(lsp_types::Uri, Vec<lsp_types::TextEdit>)> = Vec::new();
        // Per LSP 3.17, prefer `documentChanges` over `changes` when both are provided.
        if let Some(doc_changes) = &edit.document_changes {
            match doc_changes {
                lsp_types::DocumentChanges::Edits(list) => {
                    for doc_edit in list {
                        let edits = doc_edit
                            .edits
                            .iter()
                            .map(|e| match e {
                                lsp_types::OneOf::Left(te) => te.clone(),
                                lsp_types::OneOf::Right(ate) => ate.text_edit.clone(),
                            })
                            .collect();
                        grouped.push((doc_edit.text_document.uri.clone(), edits));
                    }
                }
                lsp_types::DocumentChanges::Operations(ops) => {
                    for op in ops {
                        if let lsp_types::DocumentChangeOperation::Edit(doc_edit) = op {
                            let edits = doc_edit
                                .edits
                                .iter()
                                .map(|e| match e {
                                    lsp_types::OneOf::Left(te) => te.clone(),
                                    lsp_types::OneOf::Right(ate) => ate.text_edit.clone(),
                                })
                                .collect();
                            grouped.push((doc_edit.text_document.uri.clone(), edits));
                        }
                    }
                }
            }
        } else if let Some(changes) = &edit.changes {
            for (uri, edits) in changes {
                grouped.push((uri.clone(), edits.clone()));
            }
        }

        let canon_root = self
            .workspace_index
            .as_ref()
            .and_then(|i| i.root().canonicalize().ok());
        for (uri, edits) in grouped {
            if edits.is_empty() {
                continue;
            }
            let Some(abs_path) = uri_to_path(&uri) else {
                continue;
            };
            // Canonicalize target to resolve `..` segments and symlinks before checking workspace boundary.
            let Ok(canon_target) = abs_path.canonicalize() else {
                continue;
            };
            let rel_path = match &canon_root {
                Some(root) => match canon_target.strip_prefix(root) {
                    Ok(rel) => rel.to_path_buf(),
                    Err(_) => continue,
                },
                None => continue,
            };
            if let Some(&buf_id) = self.path_to_buffer.get(&rel_path) {
                let _ = self.apply_lsp_edits_to_buffer(buf_id, &edits);
            } else if let Ok(bytes) = fs::read(&canon_target) {
                let lang = LanguageId::from_path(&canon_target);
                let enc = self
                    .lsp_supervisor
                    .as_ref()
                    .map_or(PositionEncoding::Utf16, |s| s.position_encoding(lang));
                let mut temp = TextBuffer::from_bytes_auto_detect(
                    BufferId(u64::MAX),
                    Some(canon_target.clone()),
                    &bytes,
                );
                if let Some(delta) = apply_lsp_text_edits(&mut temp, &edits, enc)
                    && delta.changed
                {
                    let _ = temp.save_atomic(Some(&canon_target));
                }
            }
        }
    }

    fn jump_to_location(
        &mut self,
        path: &Path,
        line_0: u32,
        col_utf16: u32,
        push_history: bool,
    ) {
        if push_history
            && let Some(cur) = self.current_nav_location()
        {
            self.nav_back_stack.push(cur);
            self.nav_forward_stack.clear();
        }
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let rel = relativize_path(path, root);
        if !self.open_file(&rel, false) {
            return;
        }
        let col_1 = if let Some(entry) = self.active_buffer_entry() {
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
            let pos = lsp_types::Position::new(line_0, col_utf16);
            let char_idx = lsp_position_to_char_idx(entry.buffer.rope(), pos, enc);
            let (_, vis_col) = editor_canvas::visual_cell_col_of_char(
                &entry.buffer,
                char_idx,
                EDITOR_TAB_WIDTH,
            );
            vis_col + 1
        } else {
            col_utf16 + 1
        };
        self.goto_line_in_active_tab(line_0 + 1, Some(col_1));
    }

    fn read_line_preview(&self, path: &Path, line_0: u32) -> String {
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let rel = relativize_path(path, root);
        if let Some(&buf_id) = self.path_to_buffer.get(&rel)
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            if (line_0 as usize) < entry.buffer.line_count() as usize {
                return entry
                    .buffer
                    .line_cow_without_newline(line_0)
                    .trim()
                    .to_owned();
            }
            return String::new();
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|s| s.lines().nth(line_0 as usize).map(|l| l.trim().to_owned()))
            .unwrap_or_default()
    }

    /// Computes candidate items matching the current Quick Input mode and query.
    #[must_use]
    pub fn quick_input_items(&self) -> Vec<QuickInputItem> {
        let needle = quick_input::strip_mode_prefix(&self.quick_input_query);
        let needle_lower = needle.to_ascii_lowercase();
        match self.quick_input_mode {
            QuickInputMode::Files => {
                if let Some(index) = &self.workspace_index {
                    index
                        .fuzzy_match_files(needle, 100)
                        .into_iter()
                        .map(|cand| QuickInputItem {
                            label: cand.name,
                            detail: cand.rel_path.to_string_lossy().into_owned(),
                            hint: cand.language.display_name().to_owned(),
                            action: QuickInputAction::OpenFile(cand.rel_path),
                        })
                        .collect()
                } else {
                    self.workspace_files
                        .iter()
                        .filter(|f| {
                            needle_lower.is_empty()
                                || f.name.to_ascii_lowercase().contains(&needle_lower)
                                || f.rel_path
                                    .to_string_lossy()
                                    .to_ascii_lowercase()
                                    .contains(&needle_lower)
                        })
                        .map(|f| QuickInputItem {
                            label: f.name.clone(),
                            detail: f.rel_path.to_string_lossy().into_owned(),
                            hint: f.language.display_name().to_owned(),
                            action: QuickInputAction::OpenFile(f.rel_path.clone()),
                        })
                        .collect()
                }
            }
            QuickInputMode::Commands => self
                .commands
                .search(&needle_lower)
                .into_iter()
                .map(|desc| QuickInputItem {
                    label: desc.palette_label(),
                    detail: desc.id.0.to_owned(),
                    hint: self.keymap.display_binding_for(desc.id).unwrap_or_default(),
                    action: QuickInputAction::RunCommand(desc.id),
                })
                .collect(),
            QuickInputMode::Symbols => {
                let active_tab = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref);
                if let Some(entry) = self.active_buffer_entry()
                    && !entry.syntax.symbols.is_empty()
                {
                    let file_name = active_tab
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| "buffer".to_owned());
                    return entry
                        .syntax
                        .symbols
                        .iter()
                        .filter(|s| {
                            needle_lower.is_empty()
                                || s.name.to_ascii_lowercase().contains(&needle_lower)
                        })
                        .map(|s| QuickInputItem {
                            label: s.name.clone(),
                            detail: file_name.clone(),
                            hint: format!("Ln {}", s.line_range.start() + 1),
                            action: QuickInputAction::GotoLine {
                                line: s.line_range.start() + 1,
                                col: Some(1),
                            },
                        })
                        .collect();
                }
                let active_path = active_tab.map(|t| t.rel_path.as_path());
                let file = active_path
                    .and_then(|p| self.workspace_files.iter().find(|f| f.rel_path == p))
                    .or_else(|| self.workspace_files.first());
                file.map(|f| {
                    f.symbols
                        .iter()
                        .filter(|s| {
                            needle_lower.is_empty()
                                || s.name.to_ascii_lowercase().contains(&needle_lower)
                        })
                        .map(|s| QuickInputItem {
                            label: s.name.clone(),
                            detail: f.name.clone(),
                            hint: format!("Ln {}", s.line),
                            action: QuickInputAction::GotoLine {
                                line: s.line,
                                col: Some(1),
                            },
                        })
                        .collect()
                })
                .unwrap_or_default()
            }
            QuickInputMode::GotoLine => {
                if let Some((line, col)) = quick_input::parse_goto_line(&self.quick_input_query) {
                    let hint = col.map_or_else(
                        || format!("Line {line}"),
                        |c| format!("Line {line}, Column {c}"),
                    );
                    vec![QuickInputItem {
                        label: format!("Go to {hint}"),
                        detail: "Move cursor in active editor".to_owned(),
                        hint: "Enter".to_owned(),
                        action: QuickInputAction::GotoLine { line, col },
                    }]
                } else {
                    vec![QuickInputItem {
                        label: "Type a line number (e.g. 15 or 15:8)".to_owned(),
                        detail: "Go to Line/Column".to_owned(),
                        hint: ":".to_owned(),
                        action: QuickInputAction::GotoLine { line: 1, col: None },
                    }]
                }
            }
            QuickInputMode::ThemePicker => self
                .theme_registry
                .all()
                .iter()
                .filter(|t| {
                    needle_lower.is_empty()
                        || t.label.to_ascii_lowercase().contains(&needle_lower)
                        || t.id.to_ascii_lowercase().contains(&needle_lower)
                })
                .map(|t| {
                    let hint = if t.id == self.committed_theme_id {
                        "Current".to_owned()
                    } else if t.is_dark {
                        "Dark".to_owned()
                    } else {
                        "Light".to_owned()
                    };
                    QuickInputItem {
                        label: t.label.clone(),
                        detail: t.id.clone(),
                        hint,
                        action: QuickInputAction::SelectTheme(t.id.clone()),
                    }
                })
                .collect(),
        }
    }

    fn apply_quick_input_action(&mut self, action: QuickInputAction) {
        match action {
            QuickInputAction::OpenFile(path) => {
                self.close_quick_input(false);
                self.open_file(&path, true);
            }
            QuickInputAction::RunCommand(cmd) => {
                self.close_quick_input(false);
                self.execute_command(cmd);
            }
            QuickInputAction::GotoLine { line, col } => {
                self.close_quick_input(false);
                self.goto_line_in_active_tab(line, col);
            }
            QuickInputAction::SelectTheme(theme_id) => {
                self.commit_theme(&theme_id);
                self.close_quick_input(false);
            }
        }
    }

    fn poll_quick_input_keys(&mut self, ui: &mut Ui<'_>) {
        if !self.quick_input_open {
            return;
        }
        if ui.take_key(Key::Escape) {
            self.close_quick_input(true);
            return;
        }
        let items = self.quick_input_items();
        if ui.take_key(Key::Down) && !items.is_empty() {
            self.quick_input_selected = (self.quick_input_selected + 1) % items.len();
            if self.quick_input_mode == QuickInputMode::ThemePicker
                && let QuickInputAction::SelectTheme(ref id) =
                    items[self.quick_input_selected].action
            {
                let target = id.clone();
                self.preview_theme(&target);
            }
        }
        if ui.take_key(Key::Up) && !items.is_empty() {
            self.quick_input_selected = if self.quick_input_selected == 0 {
                items.len() - 1
            } else {
                self.quick_input_selected - 1
            };
            if self.quick_input_mode == QuickInputMode::ThemePicker
                && let QuickInputAction::SelectTheme(ref id) =
                    items[self.quick_input_selected].action
            {
                let target = id.clone();
                self.preview_theme(&target);
            }
        }
        if ui.take_key(Key::Enter)
            && let Some(item) = items.get(self.quick_input_selected).cloned()
        {
            self.apply_quick_input_action(item.action);
        }
    }

    fn text_input_owns_focus(&self) -> bool {
        self.quick_input_open
            || (self.rename_popup.open && self.rename_popup.focused)
            || (self.find_widget.open && self.find_widget.input_focused)
            || (self.side_bar_visible
                && self.activity_view == ActivityView::Search
                && self.search_view.input_focused)
            || (self.side_bar_visible
                && self.activity_view == ActivityView::SourceControl
                && self.scm_view.commit_input_focused)
            || self.explorer_inline.as_ref().is_some_and(|e| e.focused)
    }

    fn poll_shortcuts(&mut self, ui: &Ui<'_>) {
        let ctx = self.when_context();

        if ui.key_pressed(Key::Escape) {
            if self.keymap.pending_prefix().is_some() {
                let esc = KeyStroke::new(KeyMods::empty(), KeyToken::Escape);
                let _ = self.keymap.dispatch(esc, ctx);
                self.pending_chord_banner = None;
                return;
            }
            if self.quick_input_open {
                self.close_quick_input(true);
                return;
            }
            if self.rename_popup.open {
                self.rename_popup.close();
                self.focus_editor_pending = true;
                return;
            }
            if self.completion_popup.open {
                self.completion_popup.close();
                return;
            }
            if self.references_popup.open {
                self.references_popup.close();
                return;
            }
            if self.hover_card.open {
                self.hover_card.close();
                return;
            }
            if self.explorer_inline.is_some() {
                self.explorer_inline = None;
                self.focus_editor_pending = true;
                return;
            }
            if self
                .active_buffer_entry()
                .is_some_and(|e| e.buffer.selections().is_multi())
            {
                if let Some(entry) = self.active_buffer_entry_mut() {
                    let mut sels = entry.buffer.selections().clone();
                    sels.collapse_to_primary();
                    entry.buffer.set_selections(sels);
                }
                self.sync_active_metadata();
                return;
            }
            if self.find_widget.open {
                self.find_widget.close();
                self.focus_editor_pending = true;
                return;
            }
        }

        // Do not swallow Cmd/Ctrl+C/X/V/Z/A/Shift+Z/Y when a text_input owns focus.
        self.chord_consumed_text_this_frame = false;
        let input_focused = self.text_input_owns_focus();
        let term_focused = self.terminal_focused && self.panel_visible;
        let chord_pending = self.keymap.pending_prefix().is_some();
        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
            if (input_focused || term_focused) && !chord_pending && is_text_editing_shortcut(stroke)
            {
                continue;
            }
            if term_focused && !chord_pending && is_terminal_passthrough_shortcut(stroke) {
                continue;
            }
            let pressed = ui.shortcut_pressed(shortcut)
                || (chord_pending && ui.input().shortcuts.contains(&shortcut))
                || (!input_focused
                    && !term_focused
                    && is_editor_override_shortcut(stroke)
                    && ui.input().shortcuts.contains(&shortcut));
            if pressed {
                pressed_stroke = Some(stroke);
                break;
            }
        }

        if let Some(stroke) = pressed_stroke {
            match self.keymap.dispatch(stroke, ctx) {
                ChordOutcome::Matched(cmd) => {
                    self.chord_consumed_text_this_frame = true;
                    self.pending_chord_banner = None;
                    self.execute_command(cmd);
                }
                ChordOutcome::PendingSecondKey { prefix_display } => {
                    self.chord_consumed_text_this_frame = true;
                    self.pending_chord_banner = Some(format!(
                        "({prefix_display}) was pressed. Waiting for second key of chord..."
                    ));
                }
                ChordOutcome::CanceledPending | ChordOutcome::Unmatched => {
                    self.pending_chord_banner = None;
                }
            }
        }
    }

    fn poll_shortcuts_while_quick_input_open(&mut self, ui: &Ui<'_>) {
        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
            if is_text_editing_shortcut(stroke) {
                continue;
            }
            if ui.shortcut_pressed(shortcut) {
                pressed_stroke = Some(stroke);
                break;
            }
        }
        if let Some(stroke) = pressed_stroke {
            match self.keymap.dispatch(stroke, self.when_context()) {
                ChordOutcome::Matched(cmd) => {
                    self.pending_chord_banner = None;
                    self.execute_command(cmd);
                }
                ChordOutcome::PendingSecondKey { prefix_display } => {
                    self.pending_chord_banner = Some(format!(
                        "({prefix_display}) was pressed. Waiting for second key of chord..."
                    ));
                }
                ChordOutcome::CanceledPending | ChordOutcome::Unmatched => {
                    self.pending_chord_banner = None;
                }
            }
        }
    }

    fn handle_diff_right_pane_typing(&mut self, ui: &mut Ui<'_>, buf_id: BufferId) {
        if self.chord_consumed_text_this_frame {
            self.chord_consumed_text_this_frame = false;
            return;
        }
        let mut changed = false;
        let mut delta_opt = None;
        if let Some(entry) = self.buffers.get_mut(&buf_id) {
            let text_in = ui.input().text.clone();
            if !text_in.is_empty() && !ui.input().command {
                let delta = entry.buffer.apply_edit(EditCommand::InsertText(text_in));
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Enter) {
                let delta = entry.buffer.apply_edit(EditCommand::InsertNewline);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Backspace) {
                let delta = entry.buffer.apply_edit(EditCommand::Backspace);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Delete) {
                let delta = entry.buffer.apply_edit(EditCommand::DeleteForward);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            let shift = ui.input().shift;
            if ui.take_key(Key::Left) {
                entry.buffer.move_cursors(CursorMotion::Left, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Right) {
                entry.buffer.move_cursors(CursorMotion::Right, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Up) {
                entry.buffer.move_cursors(CursorMotion::Up, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Down) {
                entry.buffer.move_cursors(CursorMotion::Down, shift, EDITOR_TAB_WIDTH);
            }
        }
        if changed {
            if let Some(delta) = delta_opt {
                if let Some(sup) = &self.lsp_supervisor
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    sup.notify_did_change(&entry.buffer, &delta);
                }
                self.submit_syntax_delta(buf_id, &delta);
            }
            let rel = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone());
            if let Some(rel) = rel {
                self.set_dirty_for_path(&rel, true);
            }
            self.refresh_open_diff_tabs();
        }
    }

    fn handle_editor_input(
        &mut self,
        ui: &mut Ui<'_>,
        group_id: u64,
        tab_id: u64,
        resp: &cpui::Response,
    ) -> (String, Option<Range<usize>>) {
        let mut preedit = String::new();
        let mut preedit_cursor = None;

        let is_active_group = group_id == self.editor_groups.active_group_id;
        let rect = resp.rect();
        if let Some(view) = self.tab_views.get_mut(&tab_id) {
            view.last_rect = rect;
        }

        // Mouse wheel scrolling (tracks hover inside this pane).
        if resp.hovered() && (ui.input().scroll != 0.0 || ui.input().scroll_x != 0.0) {
            let line_count = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .and_then(|t| self.path_to_buffer.get(&t.rel_path))
                .and_then(|id| self.buffers.get(id))
                .map_or(1, |e| e.buffer.line_count());
            let max_scroll_y = ((line_count as f32 * EDITOR_LINE_HEIGHT) - rect.h * 0.5).max(0.0);
            if let Some(view) = self.tab_views.get_mut(&tab_id) {
                view.scroll_y = (view.scroll_y + ui.input().scroll).clamp(0.0, max_scroll_y);
                view.scroll_x = (view.scroll_x + ui.input().scroll_x).max(0.0);
            }
        }

        // Mouse pointer hit-testing: fold click, caret, Alt+Click, Shift+Click, drag, double/triple click.
        let pointer = ui.pointer();
        if let Some((px, py)) = pointer
            && rect.contains(px, py)
        {
            let local_x = px - rect.x;
            let local_y = py - rect.y;
            let rel_path = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .map(|t| t.rel_path.clone());
            if let Some(path) = rel_path
                && let Some(&buf_id) = self.path_to_buffer.get(&path)
            {
                let (scroll_x, scroll_y) = self
                    .tab_views
                    .get(&tab_id)
                    .map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let hit = {
                    let entry = &self.buffers[&buf_id];
                    let folded = self
                        .tab_views
                        .get(&tab_id)
                        .map(|v| &v.folded_lines);
                    let hidden = folded
                        .map(|f| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, f))
                        .unwrap_or_default();
                    let layout =
                        EditorLayout::compute(entry.buffer.line_count(), self.last_cell_width);
                    editor_canvas::hit_test_editor_point(
                        &entry.buffer,
                        &layout,
                        &entry.syntax.folds,
                        &hidden,
                        scroll_x,
                        scroll_y,
                        local_x,
                        local_y,
                    )
                };

                if resp.hovered() {
                    if matches!(hit, EditorHitTarget::FoldChevron { .. }) {
                        ui.set_cursor(CursorIcon::Pointer);
                        self.hover_card.dwell_target = None;
                    } else {
                        ui.set_cursor(CursorIcon::Text);
                        // Pointer hover dwell (M4-AC4): only active when an LSP supervisor is attached.
                        if self.lsp_supervisor.is_some()
                            && !self.text_input_owns_focus()
                            && !self.completion_popup.open
                            && !self.references_popup.open
                            && !self.rename_popup.open
                            && !ui.input().down
                            && let EditorHitTarget::Text { char_idx } = hit
                        {
                            let word_info = self.buffers.get(&buf_id).and_then(|entry| {
                                let wr = entry.buffer.word_range_at(char_idx);
                                if wr.start >= wr.end {
                                    return None;
                                }
                                let enc = self
                                    .lsp_supervisor
                                    .as_ref()
                                    .map_or(PositionEncoding::Utf16, |s| {
                                        s.position_encoding(entry.language)
                                    });
                                let pos = char_idx_to_lsp_position(
                                    entry.buffer.rope(),
                                    wr.start,
                                    enc,
                                );
                                Some((wr.start, pos))
                            });
                            if let Some((word_start, hover_pos)) = word_info {
                                let now = std::time::Instant::now();
                                let should_fire = match self.hover_card.dwell_target {
                                    Some((prev_start, started_at))
                                        if prev_start == word_start =>
                                    {
                                        now.duration_since(started_at)
                                            >= std::time::Duration::from_millis(320)
                                            && self.hover_card.char_idx != Some(word_start)
                                    }
                                    _ => {
                                        self.hover_card.dwell_target = Some((word_start, now));
                                        false
                                    }
                                };
                                if should_fire
                                    && let Some(sup) = &self.lsp_supervisor
                                    && let Some(req_id) = sup.request_hover(buf_id, hover_pos)
                                {
                                    self.hover_card.begin_request(
                                        req_id,
                                        word_start,
                                        (px, py),
                                        EDITOR_LINE_HEIGHT,
                                    );
                                }
                            } else {
                                self.hover_card.dwell_target = None;
                            }
                        }
                    }
                } else if self.lsp_supervisor.is_some() {
                    self.hover_card.dwell_target = None;
                }

                if ui.input().pressed && resp.hovered() {
                    self.editor_groups.focus_group(group_id);
                    self.terminal_focused = false;
                    match hit {
                        EditorHitTarget::FoldChevron { line } => {
                            let view = self.tab_views.entry(tab_id).or_default();
                            if !view.folded_lines.remove(&line) {
                                view.folded_lines.insert(line);
                            }
                        }
                        EditorHitTarget::Text { char_idx } => {
                            let alt_held = ui
                                .input()
                                .shortcuts
                                .iter()
                                .any(|s| s.mods.alt);
                            let mod_held = ui.input().command
                                || ui.input().shortcuts.iter().any(|s| {
                                    if cfg!(target_os = "macos") {
                                        s.mods.cmd
                                    } else {
                                        s.mods.ctrl
                                    }
                                });
                            let shift_held = ui.input().shift;
                            if let Some(entry) = self.buffers.get_mut(&buf_id) {
                                if alt_held {
                                    let mut sels = entry.buffer.selections().clone();
                                    sels.push_and_make_primary(Selection::caret(char_idx));
                                    entry.buffer.set_selections(sels);
                                } else if shift_held {
                                    let anchor = entry.buffer.selections().primary().anchor;
                                    entry.buffer.set_selections(SelectionSet::single(
                                        Selection::range(anchor, char_idx),
                                    ));
                                } else {
                                    entry
                                        .buffer
                                        .set_selections(SelectionSet::single(Selection::caret(
                                            char_idx,
                                        )));
                                }
                            }
                            self.tab_views.entry(tab_id).or_default().drag_anchor = Some(char_idx);
                            self.sync_active_metadata();
                            if mod_held && !alt_held && !shift_held && self.lsp_supervisor.is_some() {
                                self.trigger_definition();
                            }
                        }
                    }
                } else if resp.clicked() {
                    let clicks = resp.clicks();
                    if let EditorHitTarget::Text { char_idx } = hit
                        && let Some(entry) = self.buffers.get_mut(&buf_id)
                    {
                        if clicks >= 3 {
                            let pt = entry.buffer.char_to_point(char_idx);
                            let r = entry.buffer.line_range_at(pt.line);
                            entry
                                .buffer
                                .set_selections(SelectionSet::single(Selection::range(
                                    r.start, r.end,
                                )));
                            self.sync_active_metadata();
                        } else if clicks == 2 {
                            let r = entry.buffer.word_range_at(char_idx);
                            entry
                                .buffer
                                .set_selections(SelectionSet::single(Selection::range(
                                    r.start, r.end,
                                )));
                            self.sync_active_metadata();
                        }
                    }
                } else if ui.input().down
                    && let Some(anchor) = self.tab_views.get(&tab_id).and_then(|v| v.drag_anchor)
                    && let EditorHitTarget::Text { char_idx } = hit
                    && char_idx != anchor
                {
                    if let Some(entry) = self.buffers.get_mut(&buf_id) {
                        entry
                            .buffer
                            .set_selections(SelectionSet::single(Selection::range(
                                anchor, char_idx,
                            )));
                    }
                    self.sync_active_metadata();
                }

                if ui.input().released
                    && let Some(view) = self.tab_views.get_mut(&tab_id)
                {
                    view.drag_anchor = None;
                }
            }
        }

        // Only process keyboard / IME for the focused active editor pane when no modal text_input owns focus.
        if !is_active_group {
            return (preedit, preedit_cursor);
        }

        if let Some(ime) = ui.ime_on(resp) {
            self.editor_focused = true;
            preedit = ime.preedit().to_owned();
            preedit_cursor = ime.preedit_cursor();
            let committed = ime.text().to_owned();
            let pasted = ime.pasted();

            if !self.text_input_owns_focus() && !self.chord_consumed_text_this_frame {
                if !committed.is_empty() {
                    let is_dot = committed == ".";
                    let is_colon = committed == ":";
                    let _ = self.apply_editor_command(EditCommand::InsertText(committed.clone()));
                    if self.lsp_supervisor.is_some() {
                        let is_double_colon = is_colon
                            && self.active_buffer_entry().is_some_and(|e| {
                                let head = e.buffer.selections().primary().head;
                                if head < 2 {
                                    return false;
                                }
                                let prev = e.buffer.rope().slice(head - 2..head);
                                prev.chars().collect::<String>() == "::"
                            });
                        if is_dot || is_double_colon {
                            self.trigger_completion();
                        } else if self.completion_popup.open {
                            let filter = self.completion_filter_from_active_buffer();
                            self.completion_popup.update_filter(filter);
                        }
                    }
                    self.hover_card.close();
                } else if pasted
                    && let Some(clip) = ui
                        .clipboard_text()
                        .or_else(|| self.clipboard_mirror.clone())
                    && !clip.is_empty()
                {
                    let _ = self.apply_editor_command(EditCommand::InsertText(clip));
                }
            }

            // Compute and publish native IME caret rect in local coordinates.
            if let Some(entry) = self.active_buffer_entry() {
                let view = self.tab_views.get(&tab_id);
                let (scroll_x, scroll_y) =
                    view.map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let hidden = view
                    .map(|v| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &v.folded_lines))
                    .unwrap_or_default();
                let layout = EditorLayout::compute(entry.buffer.line_count(), self.last_cell_width);
                let local_caret = editor_canvas::compute_ime_caret_local_rect(
                    &entry.buffer,
                    &layout,
                    &hidden,
                    scroll_x,
                    scroll_y,
                    &preedit,
                    preedit_cursor.clone(),
                );
                ui.set_ime_caret(resp, local_caret);
                self.last_ime_window_rect = Some(Rect::new(
                    rect.x + local_caret.x,
                    rect.y + local_caret.y,
                    local_caret.w,
                    local_caret.h,
                ));
            }
        }

        if resp.focused() && !self.text_input_owns_focus() {
            self.editor_focused = true;
            // Handle Clipboard Copy/Cut shortcuts (`Cmd/Ctrl+C`, `Cmd/Ctrl+X`).
            let shortcuts = ui.input().shortcuts.clone();
            for s in &shortcuts {
                let is_mod = if cfg!(target_os = "macos") {
                    s.mods.cmd
                } else {
                    s.mods.ctrl
                };
                if is_mod && !s.mods.alt && !s.mods.shift {
                    if s.key == KeyCode::Char('c') {
                        if let Some(text) = self.selected_text_in_active_buffer() {
                            ui.copy_text(&text);
                            self.clipboard_mirror = Some(text);
                        }
                    } else if s.key == KeyCode::Char('x')
                        && let Some(text) = self.selected_text_in_active_buffer()
                    {
                        ui.copy_text(&text);
                        self.clipboard_mirror = Some(text);
                        let _ = self.apply_editor_command(EditCommand::Backspace);
                    }
                }
            }

            // Handle editing and cursor navigation keys.
            let shift_held = ui.input().shift;
            let alt_held = shortcuts.iter().any(|s| s.mods.alt);
            let cmd_held = shortcuts.iter().any(|s| {
                if cfg!(target_os = "macos") {
                    s.mods.cmd
                } else {
                    s.mods.ctrl
                }
            });

            if self.completion_popup.open {
                if ui.key_pressed_on(resp, Key::Down) {
                    self.completion_popup.select_next();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Up) {
                    self.completion_popup.select_prev();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Enter) || ui.key_pressed_on(resp, Key::Tab) {
                    if let Some(orig_idx) = self.completion_popup.selected_item_index() {
                        let _ = self.accept_completion_item(orig_idx);
                    } else {
                        self.completion_popup.close();
                    }
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Escape) {
                    self.completion_popup.close();
                    return (preedit, preedit_cursor);
                }
            } else if self.references_popup.open {
                if ui.key_pressed_on(resp, Key::Down) {
                    self.references_popup.select_next();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Up) {
                    self.references_popup.select_prev();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Enter) {
                    let idx = self.references_popup.selected;
                    if let Some(item) = self.references_popup.items.get(idx).cloned() {
                        self.references_popup.close();
                        self.jump_to_location(&item.path, item.line_0, item.col_utf16, true);
                    }
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Escape) {
                    self.references_popup.close();
                    return (preedit, preedit_cursor);
                }
            }

            if ui.key_pressed_on(resp, Key::Enter) {
                let _ = self.apply_editor_command(EditCommand::InsertNewline);
            }
            if ui.key_pressed_on(resp, Key::Backspace) {
                let _ = self.apply_editor_command(EditCommand::Backspace);
                if self.completion_popup.open {
                    let head = self
                        .active_buffer_entry()
                        .map_or(0, |e| e.buffer.selections().primary().head);
                    if head < self.completion_popup.trigger_char_idx {
                        self.completion_popup.close();
                    } else {
                        let filter = self.completion_filter_from_active_buffer();
                        self.completion_popup.update_filter(filter);
                    }
                }
            }
            if ui.key_pressed_on(resp, Key::Delete) {
                let _ = self.apply_editor_command(EditCommand::DeleteForward);
            }
            if ui.key_pressed_on(resp, Key::Tab) {
                if shift_held {
                    let _ = self.apply_editor_command(EditCommand::Outdent {
                        spaces: EDITOR_TAB_WIDTH as u8,
                    });
                } else {
                    let _ = self.apply_editor_command(EditCommand::Indent {
                        spaces: EDITOR_TAB_WIDTH as u8,
                    });
                }
            }

            let mut motion = None;
            if ui.key_pressed_on(resp, Key::Left) {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::LineHome
                } else if alt_held || (cmd_held && !cfg!(target_os = "macos")) {
                    CursorMotion::WordLeft
                } else {
                    CursorMotion::Left
                });
            } else if ui.key_pressed_on(resp, Key::Right) {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::LineEnd
                } else if alt_held || (cmd_held && !cfg!(target_os = "macos")) {
                    CursorMotion::WordRight
                } else {
                    CursorMotion::Right
                });
            } else if ui.key_pressed_on(resp, Key::Up) && !alt_held {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::DocumentStart
                } else {
                    CursorMotion::Up
                });
            } else if ui.key_pressed_on(resp, Key::Down) && !alt_held {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::DocumentEnd
                } else {
                    CursorMotion::Down
                });
            } else if ui.key_pressed_on(resp, Key::Home) {
                motion = Some(if cmd_held {
                    CursorMotion::DocumentStart
                } else {
                    CursorMotion::LineHome
                });
            } else if ui.key_pressed_on(resp, Key::End) {
                motion = Some(if cmd_held {
                    CursorMotion::DocumentEnd
                } else {
                    CursorMotion::LineEnd
                });
            } else if ui.key_pressed_on(resp, Key::PageUp) {
                let rows = (rect.h / EDITOR_LINE_HEIGHT).floor().max(1.0) as u32;
                motion = Some(CursorMotion::PageUp(rows));
            } else if ui.key_pressed_on(resp, Key::PageDown) {
                let rows = (rect.h / EDITOR_LINE_HEIGHT).floor().max(1.0) as u32;
                motion = Some(CursorMotion::PageDown(rows));
            }

            if let Some(m) = motion {
                if let Some(entry) = self.active_buffer_entry_mut() {
                    entry.buffer.move_cursors(m, shift_held, EDITOR_TAB_WIDTH);
                }
                self.scroll_primary_caret_into_view();
                self.sync_active_metadata();
            }

            if ui.key_pressed_on(resp, Key::Escape) {
                if self.hover_card.open {
                    self.hover_card.close();
                } else if self
                    .active_buffer_entry()
                    .is_some_and(|e| e.buffer.selections().is_multi())
                {
                    if let Some(entry) = self.active_buffer_entry_mut() {
                        let mut sels = entry.buffer.selections().clone();
                        sels.collapse_to_primary();
                        entry.buffer.set_selections(sels);
                    }
                    self.sync_active_metadata();
                } else if self.find_widget.open {
                    self.find_widget.close();
                }
            }
        }

        (preedit, preedit_cursor)
    }

    fn render_title_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.title_bar_bg);
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let border = to_cpui_color(self.colors.title_bar_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let capsule_bg = to_cpui_color(self.colors.editor_bg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let insets = ui.title_bar_insets();
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(10.0);

        ui.container(Style::column().w_fill().h(32).bg(bg))
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(31)
                        .pl(left_pad)
                        .pr(right_pad)
                        .items_center()
                        .justify_between(),
                )
                .drag_window()
                .children(|ui| {
                    ui.row().items_center().gap(6).children(|ui| {
                        render_codicon(
                            ui,
                            if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            },
                            self.font_kinds,
                            "code",
                            "<>",
                            14.0,
                            to_cpui_color(self.colors.activity_bar_active_border),
                        );
                        ui.text("rscode").text_sm().font_semibold().text_color(fg);
                    });

                    let (_, capsule_resp) = ui
                        .container(
                            Style::row()
                                .w(380)
                                .h(22)
                                .px(10)
                                .gap(6)
                                .items_center()
                                .justify_center()
                                .bg(capsule_bg)
                                .border(1, border)
                                .rounded(5),
                        )
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(
                                ui,
                                if self.is_dark_theme {
                                    &self.icon_theme_dark
                                } else {
                                    &self.icon_theme_light
                                },
                                self.font_kinds,
                                "search",
                                "Q",
                                12.0,
                                muted,
                            );
                            ui.text("Search rscode  (Cmd+P)")
                                .text_sm()
                                .text_color(muted);
                        });
                    if capsule_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if capsule_resp.clicked() {
                        self.execute_command(CommandId::QUICK_OPEN);
                    }

                    ui.row().items_center().gap(6).children(|ui| {
                        let mut clicked_cmd = None;
                        for (icon_name, fallback, tip, cmd) in [
                            (
                                "layout-sidebar-left",
                                "◧",
                                "Toggle Side Bar",
                                CommandId::TOGGLE_SIDEBAR,
                            ),
                            (
                                "split-horizontal",
                                "◫",
                                "Split Editor Right",
                                CommandId::SPLIT_EDITOR,
                            ),
                            ("layout-panel", "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                        ] {
                            let (_, r) = ui
                                .container(Style::row().size(24, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        if self.is_dark_theme {
                                            &self.icon_theme_dark
                                        } else {
                                            &self.icon_theme_light
                                        },
                                        self.font_kinds,
                                        icon_name,
                                        fallback,
                                        15.0,
                                        fg,
                                    );
                                    let _ = tip;
                                });
                            if r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() {
                                clicked_cmd = Some(cmd);
                            }
                        }
                        if let Some(cmd) = clicked_cmd {
                            self.execute_command(cmd);
                        }
                    });
                });

                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
            });
    }

    fn render_activity_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.activity_bar_bg);
        let active_fg = to_cpui_color(self.colors.activity_bar_fg);
        let inactive_fg = to_cpui_color(self.colors.activity_bar_inactive_fg);
        let active_border = to_cpui_color(self.colors.activity_bar_active_border);
        let border = to_cpui_color(self.colors.side_bar_border);

        ui.container(Style::row().w(48).h_fill().bg(bg))
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w(47)
                        .h_fill()
                        .py(4)
                        .justify_between()
                        .items_center(),
                )
                .children(|ui| {
                    ui.column().w_fill().gap(2).items_center().children(|ui| {
                        for (view, codicon_name, fallback, tip) in [
                            (ActivityView::Explorer, "files", "E", "Explorer"),
                            (ActivityView::Search, "search", "S", "Search"),
                            (
                                ActivityView::SourceControl,
                                "source-control",
                                "G",
                                "Source Control",
                            ),
                        ] {
                            let is_active = self.side_bar_visible && self.activity_view == view;
                            let (_, resp) = ui
                                .container(Style::row().w(47).h(48).items_center())
                                .children_with_response(|ui| {
                                    ui.container(Style::row().w(2).h(48).bg(if is_active {
                                        active_border
                                    } else {
                                        transparent()
                                    }))
                                    .children(|_| {});
                                    ui.container(Style::row().w(45).h(48).center()).children(
                                        |ui| {
                                            let icons = if self.is_dark_theme {
                                                &self.icon_theme_dark
                                            } else {
                                                &self.icon_theme_light
                                            };
                                            let icon_color = if is_active {
                                                active_fg
                                            } else {
                                                inactive_fg
                                            };
                                            if view == ActivityView::SourceControl
                                                && let Some(badge) =
                                                    self.scm_view.uncommitted_badge_str()
                                            {
                                                ui.stack().size(32, 32).children(|ui| {
                                                    ui.container(Style::row().size(32, 32).center())
                                                        .children(|ui| {
                                                            render_codicon(
                                                                ui,
                                                                icons,
                                                                self.font_kinds,
                                                                codicon_name,
                                                                fallback,
                                                                24.0,
                                                                icon_color,
                                                            );
                                                        });
                                                    ui.container(
                                                        Style::row()
                                                            .size(32, 32)
                                                            .items_end()
                                                            .justify_end(),
                                                    )
                                                    .children(|ui| {
                                                        ui.container(
                                                            Style::row()
                                                                .min_w(15)
                                                                .h(15)
                                                                .px(3)
                                                                .rounded(8)
                                                                .bg(active_border)
                                                                .center(),
                                                        )
                                                        .children(|ui| {
                                                            ui.text(badge)
                                                                .text_size(9)
                                                                .font_semibold()
                                                                .text_color(Color::hex(0xFFFFFF));
                                                        });
                                                    });
                                                });
                                            } else {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    self.font_kinds,
                                                    codicon_name,
                                                    fallback,
                                                    24.0,
                                                    icon_color,
                                                );
                                            }
                                            let _ = tip;
                                        },
                                    );
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                if self.activity_view == view {
                                    self.side_bar_visible = !self.side_bar_visible;
                                } else {
                                    self.activity_view = view;
                                    self.side_bar_visible = true;
                                }
                                if self.side_bar_visible && self.activity_view == ActivityView::Search
                                {
                                    self.search_view.focus_query_pending = true;
                                    self.terminal_focused = false;
                                }
                            }
                        }
                    });

                    let (_, gear_resp) = ui
                        .container(Style::row().w(47).h(44).center())
                        .children_with_response(|ui| {
                            render_codicon(
                                ui,
                                if self.is_dark_theme {
                                    &self.icon_theme_dark
                                } else {
                                    &self.icon_theme_light
                                },
                                self.font_kinds,
                                "settings-gear",
                                "⚙",
                                22.0,
                                inactive_fg,
                            );
                        });
                    if gear_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if gear_resp.clicked() {
                        self.execute_command(CommandId::SELECT_THEME);
                    }
                });

                ui.container(Style::row().w(1).h_fill().bg(border))
                    .children(|_| {});
            });
    }

    fn handle_terminal_input(&mut self, ui: &mut Ui<'_>, resp: &cpui::Response) {
        let rect = resp.rect();
        if self.terminals.is_empty() {
            return;
        }
        let idx = self.active_terminal_idx.min(self.terminals.len() - 1);

        // Dynamic resize when live PTY is attached and canvas rect changed.
        if rect.w >= 16.0 && rect.h >= 16.0 && self.terminals[idx].child_pid().is_some() {
            let (cols, rows) =
                terminal_panel::compute_terminal_grid_size(rect, self.terminal_cell_width);
            if cols != self.terminals[idx].cols || rows != self.terminals[idx].rows {
                let _ = self.terminals[idx].resize(cols, rows);
                self.terminal_size = TerminalSize { cols, rows };
            }
        }

        // Mouse wheel scrolls display history.
        if resp.hovered() && ui.input().scroll != 0.0 {
            let lines = (ui.input().scroll / TERMINAL_LINE_HEIGHT).round() as i32;
            let delta = if lines == 0 {
                if ui.input().scroll > 0.0 { -1 } else { 1 }
            } else {
                -lines
            };
            self.terminals[idx].scroll_display(delta);
        }

        // Mouse click/drag cell selection.
        if let Some((px, py)) = ui.pointer()
            && rect.contains(px, py)
        {
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Text);
            }
            let cell = terminal_panel::hit_test_terminal_cell(
                &self.terminals[idx],
                px - rect.x,
                py - rect.y,
                self.terminal_cell_width,
            );
            if ui.input().pressed && resp.hovered() {
                self.terminal_focused = true;
                self.terminal_selection = Some(TerminalSelection {
                    start: cell,
                    end: cell,
                    dragging: true,
                });
            } else if ui.input().down
                && let Some(sel) = self.terminal_selection.as_mut()
                && sel.dragging
            {
                sel.end = cell;
            }
        }
        if ui.input().released
            && let Some(sel) = self.terminal_selection.as_mut()
        {
            sel.dragging = false;
            if !sel.is_non_empty() {
                self.terminal_selection = None;
            }
        }

        if self.focus_terminal_pending && !self.text_input_owns_focus() {
            ui.focus(resp);
            self.focus_terminal_pending = false;
        }

        if !(resp.focused() || self.terminal_focused)
            || self.text_input_owns_focus()
            || self.chord_consumed_text_this_frame
        {
            return;
        }

        let app_cursor = self.terminals[idx].application_cursor_keys();
        let bracketed = self.terminals[idx].bracketed_paste();

        // Handle Ctrl/Cmd+C (copy non-empty selection or SIGINT `\x03`) and paste.
        let mut copy_text: Option<String> = None;
        let mut paste_requested = false;
        let mut ctrl_bytes: Vec<u8> = Vec::new();
        for s in &ui.input().shortcuts {
            let is_cmd_or_ctrl = if cfg!(target_os = "macos") {
                s.mods.cmd
            } else {
                s.mods.ctrl
            };
            if is_cmd_or_ctrl && !s.mods.alt && !s.mods.shift {
                if s.key == KeyCode::Char('c') {
                    if let Some(sel) = self.terminal_selection
                        && sel.is_non_empty()
                    {
                        let (st, en) = sel.normalized();
                        copy_text = Some(self.terminals[idx].selection_text(st, en));
                        continue;
                    }
                    if !cfg!(target_os = "macos") {
                        ctrl_bytes.push(0x03);
                        continue;
                    }
                } else if s.key == KeyCode::Char('v') {
                    paste_requested = true;
                    continue;
                }
            }
            if s.mods.ctrl && !s.mods.cmd && !s.mods.alt {
                if let KeyCode::Char('c') = s.key
                    && !s.mods.shift
                {
                    if let Some(sel) = self.terminal_selection
                        && sel.is_non_empty()
                        && !cfg!(target_os = "macos")
                    {
                        let (st, en) = sel.normalized();
                        copy_text = Some(self.terminals[idx].selection_text(st, en));
                    } else {
                        ctrl_bytes.push(0x03);
                    }
                } else if let Some(bytes) =
                    terminal_panel::encode_ctrl_shortcut(s.key, s.mods.shift, s.mods.alt, app_cursor)
                {
                    ctrl_bytes.extend_from_slice(&bytes);
                }
            }
        }
        if let Some(text) = copy_text {
            ui.copy_text(&text);
            self.clipboard_mirror = Some(text);
        }
        if !ctrl_bytes.is_empty() {
            let _ = self.terminals[idx].write_input(&ctrl_bytes);
            self.terminals[idx].scroll_to_bottom();
        }

        // Committed IME/typed text & paste.
        if let Some(ime) = ui.ime_on(resp) {
            let committed = ime.text();
            if !self.chord_consumed_text_this_frame && !committed.is_empty() {
                let _ = self.terminals[idx].write_input(committed.as_bytes());
                self.terminals[idx].scroll_to_bottom();
            } else if ime.pasted() {
                paste_requested = true;
            }
        }
        if paste_requested
            && let Some(clip) = ui
                .clipboard_text()
                .or_else(|| self.clipboard_mirror.clone())
            && !clip.is_empty()
        {
            if bracketed {
                let _ = self.terminals[idx].write_input(b"\x1b[200~");
                let _ = self.terminals[idx].write_input(clip.as_bytes());
                let _ = self.terminals[idx].write_input(b"\x1b[201~");
            } else {
                let _ = self.terminals[idx].write_input(clip.as_bytes());
            }
            self.terminals[idx].scroll_to_bottom();
        }

        // Navigation, editing, and function keys via `encode_terminal_key`.
        let mods = TermKeyMods {
            shift: ui.input().shift,
            alt: ui.input().shortcuts.iter().any(|s| s.mods.alt),
            ctrl: ui.input().shortcuts.iter().any(|s| s.mods.ctrl),
        };
        for key in [
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Backspace,
            Key::Delete,
            Key::Enter,
            Key::Tab,
            Key::Escape,
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
            Key::F9,
            Key::F10,
            Key::F11,
            Key::F12,
        ] {
            if ui.key_pressed_on(resp, key)
                && let Some(bytes) = terminal_panel::encode_cpui_terminal_key(key, mods, app_cursor)
            {
                let _ = self.terminals[idx].write_input(&bytes);
                self.terminals[idx].scroll_to_bottom();
            }
        }
    }

    fn render_side_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.side_bar_bg);
        let _fg = to_cpui_color(self.colors.side_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let active_path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path());

        let header = match self.activity_view {
            ActivityView::Explorer => "EXPLORER",
            ActivityView::Search => "SEARCH",
            ActivityView::SourceControl => "SOURCE CONTROL",
        };

        let mut explorer_action = ExplorerAction::None;
        let mut search_action = SearchViewAction::None;
        let mut scm_action = ScmAction::None;

        ui.container(Style::row().fill().bg(bg)).children(|ui| {
            ui.container(Style::column().fill().overflow_hidden())
                .children(|ui| {
                    ui.container(Style::row().w_fill().h(35).px(12).items_center())
                        .children(|ui| {
                            ui.text(header)
                                .text_size(11)
                                .font_semibold()
                                .text_color(muted);
                        });

                    match self.activity_view {
                        ActivityView::Explorer => {
                            let rows = self
                                .workspace_index
                                .as_ref()
                                .map(WorkspaceIndex::visible_tree_rows);
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            explorer_action = explorer::render_explorer_tree(
                                ui,
                                rows,
                                &self.explorer_nodes,
                                active_path,
                                self.diagnostics.explorer_severities(),
                                &mut self.explorer_inline,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                            );
                        }
                        ActivityView::Search => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            search_action = self.search_view.render(
                                ui,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                            );
                        }
                        ActivityView::SourceControl => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            scm_action = self.scm_view.render(
                                ui,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                            );
                        }
                    }
                });

            ui.container(Style::row().w(1).h_fill().bg(border))
                .children(|_| {});
        });

        if explorer_action != ExplorerAction::None {
            self.apply_explorer_action(explorer_action, ui);
        }
        if scm_action != ScmAction::None {
            self.apply_scm_action(scm_action);
        }
        match search_action {
            SearchViewAction::None => {}
            SearchViewAction::QueryChanged => self.start_project_search(),
            SearchViewAction::ReplaceAll => {
                let _ = self.execute_project_replace_all();
            }
            SearchViewAction::ToggleFile { rel_path } => {
                self.search_view.results.toggle_file_collapsed(&rel_path);
            }
            SearchViewAction::DismissFile { rel_path } => {
                self.search_view.results.dismiss_file(&rel_path);
            }
            SearchViewAction::DismissMatch { rel_path, match_id } => {
                self.search_view.results.dismiss_match(&rel_path, match_id);
            }
            SearchViewAction::OpenMatch {
                rel_path,
                line,
                byte_col,
                ..
            } => {
                if self.open_file(&rel_path, false) {
                    let col_1 = self
                        .active_buffer_entry()
                        .map(|e| {
                            let line_str = e.buffer.line_cow_without_newline(line);
                            let safe = byte_col.min(line_str.len());
                            let prefix = line_str
                                .get(..safe)
                                .unwrap_or_else(|| line_str.as_ref());
                            prefix.chars().count() as u32 + 1
                        })
                        .unwrap_or(byte_col as u32 + 1);
                    self.goto_line_in_active_tab(line + 1, Some(col_1));
                }
            }
        }
    }

    fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.panel_bg);
        let active_fg = to_cpui_color(self.colors.panel_title_active_fg);
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let border = to_cpui_color(self.colors.panel_border);
        let accent = to_cpui_color(self.colors.panel_title_active_border);

        let mut term_action = TerminalPanelAction::None;
        let mut term_canvas_resp: Option<cpui::Response> = None;
        let mut problem_jump: Option<ProblemJumpTarget> = None;

        ui.container(Style::column().fill().bg(bg)).children(|ui| {
            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});
            ui.container(
                Style::row()
                    .w_fill()
                    .h(34)
                    .px(12)
                    .items_center()
                    .justify_between(),
            )
            .children(|ui| {
                ui.row().h_fill().gap(18).items_center().children(|ui| {
                    for (tab, label) in [
                        (PanelTab::Problems, "PROBLEMS"),
                        (PanelTab::Output, "OUTPUT"),
                        (PanelTab::Terminal, "TERMINAL"),
                    ] {
                        let active = self.panel_tab == tab;
                        let (_, resp) = ui
                            .container(Style::column().h_fill().justify_between().items_center())
                            .children_with_response(|ui| {
                                ui.container(Style::row().h(1)).children(|_| {});
                                ui.text(label)
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(if active { active_fg } else { inactive_fg });
                                ui.container(Style::row().w(56).h(2).bg(if active {
                                    accent
                                } else {
                                    transparent()
                                }))
                                .children(|_| {});
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            self.panel_tab = tab;
                            self.terminal_focused = tab == PanelTab::Terminal;
                            if tab == PanelTab::Terminal {
                                self.ensure_terminal_for_panel();
                                self.focus_terminal_pending = true;
                            }
                        }
                    }
                });

                let (_, close_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(to_cpui_color(self.colors.list_hover_bg)))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui,
                            if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            },
                            self.font_kinds,
                            "close",
                            "×",
                            14.0,
                            inactive_fg,
                        );
                    });
                if close_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if close_resp.clicked() {
                    self.panel_visible = false;
                    self.terminal_focused = false;
                }
            });

            match self.panel_tab {
                PanelTab::Terminal => {
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    term_action = terminal_panel::render_terminal_header(
                        ui,
                        &self.terminals,
                        self.active_terminal_idx,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                    );
                    if let Some(sess) = self.terminals.get(self.active_terminal_idx) {
                        let sel_norm = self
                            .terminal_selection
                            .filter(|s| s.is_non_empty())
                            .map(TerminalSelection::normalized);
                        let last_rect = self
                            .terminal_paint_snapshot
                            .map_or(Rect::default(), |s| s.last_rect);
                        let rev = hash_terminal_revision(
                            sess,
                            self.terminal_focused,
                            sel_norm,
                            &self.active_theme_id,
                            last_rect.w,
                            last_rect.h,
                        );
                        let resp = ui
                            .custom_area(TERMINAL_CANVAS_TAG, Sizing::FILL, Sizing::FILL)
                            .opaque()
                            .revision(rev)
                            .ime()
                            .track_pointer()
                            .response();
                        term_canvas_resp = Some(resp);
                    } else {
                        ui.container(Style::column().fill().center()).children(|ui| {
                            ui.text("No active terminal. Click + to open a shell.")
                                .text_sm()
                                .text_color(inactive_fg);
                        });
                    }
                }
                PanelTab::Problems => {
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    problem_jump = problems_panel::render_problems_panel(
                        ui,
                        &self.diagnostics,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                    );
                }
                PanelTab::Output => {
                    ui.container(Style::column().fill().px(14).py(8).gap(4))
                        .children(|ui| {
                            ui.text(format_args!(
                                "[workbench] Theme active: {} ({} syntax slots).",
                                self.active_theme.label,
                                self.active_theme.syntax_table.len()
                            ))
                            .mono()
                            .text_sm()
                            .text_color(inactive_fg);
                        });
                }
            }
        });

        if let Some(target) = problem_jump {
            self.jump_to_location(&target.path, target.line_0, target.col_utf16, true);
        }

        match term_action {
            TerminalPanelAction::None => {}
            TerminalPanelAction::SelectSession(idx) => {
                if idx < self.terminals.len() {
                    self.active_terminal_idx = idx;
                    self.terminal_selection = None;
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                }
            }
            TerminalPanelAction::NewTerminal => self.new_terminal(),
            TerminalPanelAction::ClearTerminal => self.clear_active_terminal(),
            TerminalPanelAction::KillActive => self.kill_active_terminal(),
        }

        if let Some(resp) = term_canvas_resp {
            self.handle_terminal_input(ui, &resp);
            if !self.terminals.is_empty() {
                let idx = self.active_terminal_idx.min(self.terminals.len() - 1);
                let sel_norm = self
                    .terminal_selection
                    .filter(|s| s.is_non_empty())
                    .map(TerminalSelection::normalized);
                self.terminal_paint_snapshot = Some(TerminalPaintSnapshot {
                    session_index: idx,
                    palette: TerminalPalette::from_workbench_colors(&self.colors),
                    focused: self.terminal_focused && resp.focused(),
                    selection: sel_norm,
                    selection_bg: to_cpui_color(self.colors.editor_selection_bg),
                    last_rect: resp.rect(),
                });
            } else {
                self.terminal_paint_snapshot = None;
            }
        } else {
            self.terminal_paint_snapshot = None;
        }
    }

    fn render_status_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.status_bar_bg);
        let fg = to_cpui_color(self.colors.status_bar_fg);
        let border = to_cpui_color(self.colors.status_bar_border);
        let (cursor_line, cursor_col, ending, lang) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map_or(
                (1, 1, self.active_line_ending, self.active_language),
                |tab| (tab.cursor_line, tab.cursor_col, tab.line_ending, tab.language),
            );
        let ending_str = match ending {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        };
        let sel_count = self
            .active_buffer_entry()
            .map_or(1, |e| e.buffer.selections().as_slice().len());
        let encoding_name = self
            .active_buffer_entry()
            .map_or("UTF-8", |e| e.buffer.encoding().name());

        ui.container(Style::column().w_fill().h(22).bg(bg))
            .children(|ui| {
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(21)
                        .px(10)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.row().gap(12).items_center().children(|ui| {
                        let branch_label = self
                            .scm_view
                            .status_branch_label()
                            .or_else(|| {
                                if self.workspace_index.is_some() {
                                    self.git_branch.as_deref()
                                } else {
                                    Some("main")
                                }
                            });
                        if let Some(branch) = branch_label {
                            ui.row().gap(4).items_center().children(|ui| {
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "git-branch",
                                    "⎇",
                                    12.0,
                                    fg,
                                );
                                ui.text(branch).text_size(11).text_color(fg);
                            });
                        }
                        let (_, diag_resp) = ui
                            .container(Style::row().gap(4).items_center())
                            .hover(|s| s.bg(to_cpui_color(self.colors.list_hover_bg)))
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "error",
                                    "⊗",
                                    12.0,
                                    fg,
                                );
                                ui.text(self.diagnostics.error_count_str())
                                    .text_size(11)
                                    .text_color(fg);
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "warning",
                                    "△",
                                    12.0,
                                    fg,
                                );
                                ui.text(self.diagnostics.warning_count_str())
                                    .text_size(11)
                                    .text_color(fg);
                            });
                        if diag_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if diag_resp.clicked() {
                            self.execute_command(CommandId::VIEW_PROBLEMS);
                        }
                        if let Some(banner) = &self.pending_chord_banner {
                            ui.text(banner.as_str()).text_size(11).text_color(fg);
                        } else if let Some(status) = &self.lsp_status_message {
                            ui.text(status.as_str()).text_size(11).text_color(fg);
                        } else if let Some(cmd) = self.last_command {
                            ui.text(format_args!("Ready · Last: {}", cmd.0))
                                .text_size(11)
                                .text_color(fg);
                        } else {
                            ui.text("Ready · Pure CPU").text_size(11).text_color(fg);
                        }
                    });

                    ui.row().gap(12).items_center().children(|ui| {
                        if sel_count > 1 {
                            ui.text(format_args!(
                                "Ln {cursor_line}, Col {cursor_col} ({sel_count} selected)"
                            ))
                            .text_size(11)
                            .text_color(fg);
                        } else {
                            ui.text(format_args!("Ln {cursor_line}, Col {cursor_col}"))
                                .text_size(11)
                                .text_color(fg);
                        }
                        ui.text("Spaces: 4").text_size(11).text_color(fg);
                        ui.text(encoding_name).text_size(11).text_color(fg);
                        ui.text(ending_str).text_size(11).text_color(fg);
                        ui.text(lang.display_name()).text_size(11).text_color(fg);
                    });
                });
            });
    }

    fn render_quick_input(&mut self, ui: &mut Ui<'_>) {
        if !self.quick_input_open {
            return;
        }
        let bg = to_cpui_color(self.colors.quick_input_bg);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let focus_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let focus_fg = to_cpui_color(self.colors.quick_input_list_focus_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);

        let (win_w, _) = ui.window_size();
        let modal_w = 600.0_f32.min((win_w - 40.0).max(320.0));
        let modal_x = ((win_w - modal_w) * 0.5).max(8.0);

        let items = self.quick_input_items();
        if self.quick_input_selected >= items.len() {
            self.quick_input_selected = 0;
        }

        let placeholder = match self.quick_input_mode {
            QuickInputMode::Files => "Search files by name (type > commands, @ symbols, : line)",
            QuickInputMode::Commands => "Type a command...",
            QuickInputMode::Symbols => "Search symbols in active file...",
            QuickInputMode::GotoLine => "Type line number (e.g. :15 or :15:8)",
            QuickInputMode::ThemePicker => "Select Color Theme (Up/Down preview, Enter save)",
        };

        let mut clicked_action: Option<QuickInputAction> = None;

        let list_h = (items.len() as f32 * 28.0).clamp(28.0, 280.0);
        let modal_h = list_h + 56.0;
        ui.overlay(Place::At(modal_x, 36.0))
            .size(modal_w, modal_h)
            .bg(bg)
            .border(1, border)
            .rounded(6)
            .shadow_lg()
            .p(8)
            .gap(6)
            .children(|ui| {
                self.poll_quick_input_keys(ui);
                if !self.quick_input_open {
                    return;
                }
                let input_resp = ui
                    .text_input(&mut self.quick_input_query)
                    .placeholder(placeholder)
                    .w_fill()
                    .autofocus()
                    .response();
                if input_resp.changed() {
                    let next_mode =
                        quick_input::mode_for_query(self.quick_input_mode, &self.quick_input_query);
                    self.quick_input_mode = next_mode;
                    self.quick_input_selected = 0;
                }

                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            for (idx, item) in items.iter().enumerate() {
                                let is_selected = idx == self.quick_input_selected;
                                let row_fg = if is_selected { focus_fg } else { fg };
                                let row_muted = if is_selected { focus_fg } else { muted };
                                let (_, resp) = ui.key(idx, |ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(26)
                                            .px(8)
                                            .gap(12)
                                            .rounded(4)
                                            .items_center()
                                            .justify_between()
                                            .overflow_hidden()
                                            .bg(if is_selected {
                                                focus_bg
                                            } else {
                                                transparent()
                                            }),
                                    )
                                    .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                                    .children_with_response(|ui| {
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .gap(8)
                                                .items_center()
                                                .overflow_hidden(),
                                        )
                                        .children(|ui| {
                                            ui.text(&item.label)
                                                .text_sm()
                                                .truncate()
                                                .text_color(row_fg);
                                            if !item.detail.is_empty() {
                                                ui.text(&item.detail)
                                                    .text_size(11)
                                                    .truncate()
                                                    .w_fill()
                                                    .text_color(row_muted);
                                            }
                                        });
                                        if !item.hint.is_empty() {
                                            ui.text(&item.hint)
                                                .text_size(11)
                                                .truncate()
                                                .text_color(row_muted);
                                        }
                                    })
                                });
                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if resp.clicked() {
                                    clicked_action = Some(item.action.clone());
                                }
                            }
                        });
                    });
            });

        if let Some(action) = clicked_action {
            self.apply_quick_input_action(action);
        }
    }

    fn render_editor_and_panel_zones(
        &mut self,
        ui: &mut Ui<'_>,
        editor_w: f32,
        group_area_h: f32,
    ) {
        self.paint_snapshots.clear();
        self.diff_paint_snapshots.clear();
        let mut events = GroupEvents::new();
        let mut canvas_responses = std::mem::take(&mut self.canvas_responses);
        canvas_responses.clear();
        let mut diff_canvas_responses = std::mem::take(&mut self.diff_canvas_responses);
        diff_canvas_responses.clear();
        let mut diff_header_actions = std::mem::take(&mut self.diff_header_actions);
        diff_header_actions.clear();
        let mut conflict_banner_actions = std::mem::take(&mut self.conflict_banner_actions);
        conflict_banner_actions.clear();
        let active_group_id = self.editor_groups.active_group_id;

        if self.find_widget.open
            && let Some(buf_id) = self.active_buffer_id()
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            self.find_widget.refresh_for_buffer(&entry.buffer);
        }
        let find_matches = self
            .find_widget
            .open
            .then(|| self.find_widget.matches_arc());
        let active_find_match = self.find_widget.active_match;

        let ctx = GroupRenderCtx {
            active_group_id,
            theme: &self.active_theme,
            icons: if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            },
            icon_bitmaps: &self.icon_bitmaps,
            font_kinds: self.font_kinds,
            buffers: &self.buffers,
            path_to_buffer: &self.path_to_buffer,
            tab_views: &self.tab_views,
            diff_tabs: &self.diff_tabs,
            empty_folds: &self.empty_folds,
            diagnostics_revision: self.diagnostics.revision(),
            find_matches: find_matches.as_ref(),
            active_find_match,
            focus_editor_pending: self.focus_editor_pending,
            editor_focused: self.editor_focused,
            focus_diff_pending: self.focus_diff_pending,
            diff_focused: self.diff_focused,
        };

        if self.panel_visible && !self.zen_mode {
            let mut height = self.panel_height;
            ui.resizable(&mut height)
                .vertical()
                .size_second()
                .min(100)
                .max(480)
                .first(|ui| {
                    render_group_node(
                        ui,
                        &mut self.editor_groups.root,
                        &ctx,
                        editor_w,
                        group_area_h,
                        &mut events,
                        &mut canvas_responses,
                        &mut diff_canvas_responses,
                        &mut diff_header_actions,
                        &mut conflict_banner_actions,
                    );
                })
                .second(|ui| {
                    self.render_panel(ui);
                });
            self.panel_height = height;
        } else {
            render_group_node(
                ui,
                &mut self.editor_groups.root,
                &ctx,
                editor_w,
                group_area_h,
                &mut events,
                &mut canvas_responses,
                &mut diff_canvas_responses,
                &mut diff_header_actions,
                &mut conflict_banner_actions,
            );
        }

        // Handle group/tab events.
        if let Some(id) = events.focus_group {
            self.editor_groups.focus_group(id);
            self.terminal_focused = false;
            self.focus_editor_pending = true;
            self.sync_active_metadata();
        }
        if let Some((group_id, idx)) = events.select_tab {
            self.editor_groups.focus_group(group_id);
            if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                && idx < group.tabs.len()
            {
                group.active_tab = idx;
            }
            self.terminal_focused = false;
            self.focus_editor_pending = true;
            self.find_widget.mark_dirty();
            self.sync_active_metadata();
        }
        if let Some((group_id, idx)) = events.pin_tab {
            self.editor_groups.focus_group(group_id);
            if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                && let Some(tab) = group.tabs.get_mut(idx)
            {
                tab.pin();
            }
        }
        if let Some((group_id, idx)) = events.close_tab {
            let closing_path = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(|g| g.tabs.get(idx))
                .map(|t| t.rel_path.clone());
            self.editor_groups.close_tab_in_group(group_id, idx);
            self.prune_unreferenced_diff_tabs();
            if let Some(rel) = closing_path {
                self.close_buffer_if_unreferenced(&rel);
            }
            self.sync_active_metadata();
        }
        if let Some(group_id) = events.split_group {
            self.editor_groups.focus_group(group_id);
            self.execute_command(CommandId::SPLIT_EDITOR);
        }

        // Restoring focus if panel visibility changed moved the editor canvas widget ID.
        if self.panel_visible != self.prev_panel_visible {
            self.prev_panel_visible = self.panel_visible;
            if !self.terminal_focused && !self.text_input_owns_focus() {
                self.focus_editor_pending = true;
            }
        }

        // Focus active editor canvas when requested (and no modal text_input or terminal wants focus).
        if self.focus_editor_pending
            && !self.text_input_owns_focus()
            && !self.terminal_focused
            && let Some((_, _, resp)) = canvas_responses
                .iter()
                .find(|(gid, _, _)| *gid == self.editor_groups.active_group_id)
        {
            ui.focus(resp);
            self.focus_editor_pending = false;
        }

        // Process editor input and populate `paint_snapshots` keyed by `tag = group_id as u32`.
        self.editor_focused = false;
        let mut active_anchor_rect = Rect::new(
            if self.zen_mode {
                0.0
            } else {
                48.0 + if self.side_bar_visible {
                    self.side_bar_width
                } else {
                    0.0
                }
            },
            if self.zen_mode { 0.0 } else { 89.0 },
            editor_w,
            group_area_h,
        );

        for (group_id, tab_id, resp) in canvas_responses.drain(..) {
            let (preedit, preedit_cursor) = self.handle_editor_input(ui, group_id, tab_id, &resp);
            let rect = resp.rect();
            if group_id == self.editor_groups.active_group_id {
                active_anchor_rect = rect;
            }
            let buf_id_opt = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .and_then(|t| self.path_to_buffer.get(&t.rel_path).copied());
            if let Some(buf_id) = buf_id_opt {
                let (scroll_x, scroll_y) = self
                    .tab_views
                    .get(&tab_id)
                    .map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let snap = EditorPaintSnapshot {
                    buffer_id: buf_id,
                    tab_id,
                    group_id,
                    is_group_active: group_id == self.editor_groups.active_group_id,
                    is_editor_focused: resp.focused(),
                    scroll_x,
                    scroll_y,
                    preedit,
                    preedit_cursor,
                    find_matches: if self.find_widget.open {
                        Some(self.find_widget.matches_arc())
                    } else {
                        None
                    },
                    active_find_match: self.find_widget.active_match,
                    last_rect: rect,
                };
                self.paint_snapshots.insert(group_id as u32, snap);
            }
        }
        self.canvas_responses = canvas_responses;

        // Apply Diff header toolbar actions and external disk conflict banner actions.
        for (diff_id, act) in diff_header_actions.drain(..) {
            self.apply_diff_header_action(diff_id, act);
        }
        self.diff_header_actions = diff_header_actions;

        for (buf_id, act) in conflict_banner_actions.drain(..) {
            match act {
                ConflictBannerAction::CompareDiff => {
                    let _ = self.open_external_conflict_diff(buf_id);
                }
                ConflictBannerAction::OverwriteSave => {
                    let _ = self.resolve_external_conflict_overwrite(buf_id);
                }
                ConflictBannerAction::ReloadFromDisk => {
                    let _ = self.resolve_external_conflict_reload(buf_id);
                }
            }
        }
        self.conflict_banner_actions = conflict_banner_actions;

        // Focus active Diff canvas when requested.
        if self.focus_diff_pending
            && !self.text_input_owns_focus()
            && !self.terminal_focused
            && let Some((_, _, _, resp)) = diff_canvas_responses
                .iter()
                .find(|(gid, _, _, _)| *gid == self.editor_groups.active_group_id)
        {
            ui.focus(resp);
            self.focus_diff_pending = false;
        }

        // Process Diff editor input and populate `diff_paint_snapshots`.
        self.diff_focused = false;
        for (group_id, _tab_id, diff_id, resp) in diff_canvas_responses.drain(..) {
            let rect = resp.rect();
            let focused = resp.focused();
            if focused {
                self.diff_focused = true;
            }
            if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                state.last_rect = rect;
                state.focused = focused;
                if resp.hovered() && (ui.input().scroll != 0.0 || ui.input().scroll_x != 0.0) {
                    let max_scroll_y = ((state.total_rows() as f32 * DIFF_LINE_HEIGHT)
                        - rect.h * 0.5)
                        .max(0.0);
                    state.scroll_y = (state.scroll_y + ui.input().scroll).clamp(0.0, max_scroll_y);
                    state.scroll_x = (state.scroll_x + ui.input().scroll_x).max(0.0);
                }
            }
            if resp.clicked() {
                self.editor_groups.focus_group(group_id);
                self.terminal_focused = false;
                self.editor_focused = false;
                self.diff_focused = true;
                ui.focus(&resp);
                if let Some((px, py)) = ui.pointer()
                    && let Some(state) = self.diff_tabs.get(&diff_id)
                    && state.source == DiffSource::WorkingTree
                    && let Some(&buf_id) = self.path_to_buffer.get(&state.rel_path)
                    && let Some(entry) = self.buffers.get(&buf_id)
                    && let Some(char_idx) =
                        state.hit_test_right_pane(px - rect.x, py - rect.y, &entry.buffer)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    entry
                        .buffer
                        .set_selections(SelectionSet::single(Selection::caret(char_idx)));
                }
            }
            if focused {
                let target_rel = self
                    .diff_tabs
                    .get(&diff_id)
                    .filter(|s| s.source == DiffSource::WorkingTree)
                    .map(|s| s.rel_path.clone());
                if let Some(rel) = target_rel
                    && let Some(&buf_id) = self.path_to_buffer.get(&rel)
                {
                    self.handle_diff_right_pane_typing(ui, buf_id);
                }
            }
            let tag = DIFF_CANVAS_TAG_BASE + group_id as u32;
            self.diff_paint_snapshots
                .insert(tag, DiffPaintSnapshot { diff_id });
        }
        self.diff_canvas_responses = diff_canvas_responses;

        // Render floating Find & Replace widget over top-right of active editor pane.
        let find_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            self.find_widget.render_overlay(
                ui,
                active_anchor_rect,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        if find_action != FindWidgetAction::None {
            self.apply_find_action(find_action);
        }

        // Render pure-CPU LSP overlays (completion popup, hover card, references, rename).
        let win_size = ui.window_size();
        self.last_editor_win_size = win_size;
        let comp_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            completion_popup::render_completion_popup(
                ui,
                &mut self.completion_popup,
                win_size,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match comp_action {
            CompletionPopupAction::None => {}
            CompletionPopupAction::Accept(orig_idx) => {
                let _ = self.accept_completion_item(orig_idx);
            }
            CompletionPopupAction::Close => self.completion_popup.close(),
        }

        hover_card::render_hover_card(ui, &self.hover_card, win_size, &self.active_theme);

        let refs_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            hover_card::render_references_popup(
                ui,
                &mut self.references_popup,
                win_size,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match refs_action {
            ReferencesPopupAction::None => {}
            ReferencesPopupAction::Jump(idx) => {
                if let Some(item) = self.references_popup.items.get(idx).cloned() {
                    self.references_popup.close();
                    self.jump_to_location(&item.path, item.line_0, item.col_utf16, true);
                }
            }
            ReferencesPopupAction::Close => self.references_popup.close(),
        }

        let rename_action = hover_card::render_rename_popup(
            ui,
            &mut self.rename_popup,
            win_size,
            &self.active_theme,
        );
        match rename_action {
            RenamePopupAction::None => {}
            RenamePopupAction::Submit => self.submit_rename(),
            RenamePopupAction::Cancel => {
                self.rename_popup.close();
                self.focus_editor_pending = true;
            }
        }
    }
}

fn is_text_editing_shortcut(stroke: KeyStroke) -> bool {
    let mod_primary = stroke.mods.contains(KeyMods::CMD) || stroke.mods.contains(KeyMods::CTRL);
    if !mod_primary {
        return false;
    }
    matches!(
        stroke.key,
        KeyToken::Char('c' | 'x' | 'v' | 'z' | 'y' | 'a')
    )
}

fn is_editor_override_shortcut(stroke: KeyStroke) -> bool {
    let mod_primary = stroke.mods.contains(KeyMods::CMD) || stroke.mods.contains(KeyMods::CTRL);
    (mod_primary
        && matches!(
            stroke.key,
            KeyToken::Char('s' | 'd' | 'f' | 'h' | 'g' | '/' | 'z' | 'y' | 'a')
        ))
        || (stroke.mods.contains(KeyMods::ALT) && matches!(stroke.key, KeyToken::Up | KeyToken::Down))
}

fn is_terminal_passthrough_shortcut(stroke: KeyStroke) -> bool {
    stroke.mods.contains(KeyMods::CTRL)
        && !stroke.mods.contains(KeyMods::CMD)
        && matches!(stroke.key, KeyToken::Char('d' | 'l' | 'z' | 'r' | 'u' | 'w'))
}

struct GroupEvents {
    focus_group: Option<u64>,
    select_tab: Option<(u64, usize)>,
    pin_tab: Option<(u64, usize)>,
    close_tab: Option<(u64, usize)>,
    split_group: Option<u64>,
}

impl GroupEvents {
    fn new() -> Self {
        Self {
            focus_group: None,
            select_tab: None,
            pin_tab: None,
            close_tab: None,
            split_group: None,
        }
    }
}

struct GroupRenderCtx<'a> {
    active_group_id: u64,
    theme: &'a ThemePackage,
    icons: &'a VsCodeIconTheme,
    icon_bitmaps: &'a HashMap<u32, Bitmap>,
    font_kinds: WorkbenchFontKinds,
    buffers: &'a HashMap<BufferId, BufferEntry>,
    path_to_buffer: &'a HashMap<PathBuf, BufferId>,
    tab_views: &'a HashMap<u64, TabViewState>,
    diff_tabs: &'a HashMap<u64, DiffTabState>,
    empty_folds: &'a BTreeSet<u32>,
    diagnostics_revision: u64,
    find_matches: Option<&'a Arc<Vec<Range<usize>>>>,
    active_find_match: usize,
    focus_editor_pending: bool,
    editor_focused: bool,
    focus_diff_pending: bool,
    diff_focused: bool,
}

#[allow(clippy::too_many_arguments)]
fn render_group_node(
    ui: &mut Ui<'_>,
    node: &mut EditorGroupNode,
    ctx: &GroupRenderCtx<'_>,
    avail_w: f32,
    avail_h: f32,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
) {
    match node {
        EditorGroupNode::Leaf(group) => {
            render_leaf_group(
                ui,
                group,
                ctx,
                events,
                canvas_responses,
                diff_canvas_responses,
                diff_header_actions,
                conflict_banner_actions,
            );
        }
        EditorGroupNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let total = match axis {
                SplitAxis::Horizontal => avail_w.max(200.0),
                SplitAxis::Vertical => avail_h.max(160.0),
            };
            let first_leaves = first.leaf_count().max(1) as f32;
            let second_leaves = second.leaf_count().max(1) as f32;
            let min_per_leaf = match axis {
                SplitAxis::Horizontal => 80.0_f32,
                SplitAxis::Vertical => 60.0_f32,
            };
            let unit_min = min_per_leaf.min(total / (first_leaves + second_leaves));
            let min_px = first_leaves * unit_min;
            let max_px = (total - second_leaves * unit_min).max(min_px);
            let mut first_px = (*ratio * total).clamp(min_px, max_px);
            let second_px = (total - first_px).max(second_leaves * unit_min);

            let (first_w, first_h, second_w, second_h) = match axis {
                SplitAxis::Horizontal => (first_px, avail_h, second_px, avail_h),
                SplitAxis::Vertical => (avail_w, first_px, avail_w, second_px),
            };

            let mut split = ui.resizable(&mut first_px).min(min_px).max(max_px);
            if *axis == SplitAxis::Vertical {
                split = split.vertical();
            }
            split
                .first(|ui| {
                    render_group_node(
                        ui,
                        first,
                        ctx,
                        first_w,
                        first_h,
                        events,
                        canvas_responses,
                        diff_canvas_responses,
                        diff_header_actions,
                        conflict_banner_actions,
                    );
                })
                .second(|ui| {
                    render_group_node(
                        ui,
                        second,
                        ctx,
                        second_w,
                        second_h,
                        events,
                        canvas_responses,
                        diff_canvas_responses,
                        diff_header_actions,
                        conflict_banner_actions,
                    );
                });

            let lo = (min_px / total).clamp(0.05, 0.95);
            let hi = (max_px / total).clamp(lo, 0.95);
            *ratio = (first_px / total).clamp(lo, hi);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_leaf_group(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
) {
    let colors = &ctx.theme.colors;
    let is_group_active = group.id == ctx.active_group_id;
    let tab_bar_bg = to_cpui_color(colors.tab_bar_bg);
    let tab_active_bg = to_cpui_color(colors.tab_active_bg);
    let tab_active_fg = to_cpui_color(colors.tab_active_fg);
    let tab_inactive_bg = to_cpui_color(colors.tab_inactive_bg);
    let tab_inactive_fg = to_cpui_color(colors.tab_inactive_fg);
    let border_top = to_cpui_color(colors.tab_active_border_top);
    let border = to_cpui_color(colors.tab_border);
    let editor_bg = to_cpui_color(colors.editor_bg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);

    ui.key(group.id, |ui| {
        let (_, group_resp) = ui
            .container(Style::column().fill().bg(editor_bg).overflow_hidden())
            .children_with_response(|ui| {
                // 35px Tab Bar
                ui.container(Style::column().w_fill().h(35).bg(tab_bar_bg).overflow_hidden())
                    .children(|ui| {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(34)
                                .items_center()
                                .justify_between()
                                .overflow_hidden(),
                        )
                        .children(|ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(34)
                                    .items_center()
                                    .overflow_hidden(),
                            )
                            .children(|ui| {
                                for (idx, tab) in group.tabs.iter().enumerate() {
                                    let is_active = idx == group.active_tab;
                                    let (_, tab_resp) = ui.key(tab.id, |ui| {
                                        ui.container(Style::column().h(34).bg(if is_active {
                                            tab_active_bg
                                        } else {
                                            tab_inactive_bg
                                        }))
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().w_fill().h(2).bg(
                                                if is_active && is_group_active {
                                                    border_top
                                                } else {
                                                    transparent()
                                                },
                                            ))
                                            .children(|_| {});

                                            ui.container(
                                                Style::row()
                                                    .h(32)
                                                    .px(10)
                                                    .gap(6)
                                                    .items_center(),
                                            )
                                            .children(|ui| {
                                                let icon = file_icon_for_path(
                                                    ctx.icons,
                                                    &tab.rel_path,
                                                    tab.language,
                                                );
                                                render_resolved_icon(
                                                    ui,
                                                    icon,
                                                    ctx.font_kinds,
                                                    ctx.icon_bitmaps,
                                                    15.0,
                                                );
                                                let title_el = ui
                                                    .text(&tab.title)
                                                    .text_sm()
                                                    .text_color(if is_active {
                                                        tab_active_fg
                                                    } else {
                                                        tab_inactive_fg
                                                    });
                                                if tab.is_preview {
                                                    let _ = title_el.italic();
                                                } else {
                                                    let _ = title_el.not_italic();
                                                }
                                                let (_, close_r) = ui
                                                    .container(
                                                        Style::row()
                                                            .size(18, 18)
                                                            .rounded(4)
                                                            .center(),
                                                    )
                                                    .hover(|s| s.bg(hover_bg))
                                                    .children_with_response(|ui| {
                                                        if tab.is_dirty {
                                                            render_codicon(
                                                                ui,
                                                                ctx.icons,
                                                                ctx.font_kinds,
                                                                "circle-filled",
                                                                "●",
                                                                10.0,
                                                                if is_active {
                                                                    tab_active_fg
                                                                } else {
                                                                    tab_inactive_fg
                                                                },
                                                            );
                                                        } else {
                                                            render_codicon(
                                                                ui,
                                                                ctx.icons,
                                                                ctx.font_kinds,
                                                                "close",
                                                                "×",
                                                                13.0,
                                                                tab_inactive_fg,
                                                            );
                                                        }
                                                    });
                                                if close_r.clicked() {
                                                    events.close_tab = Some((group.id, idx));
                                                }
                                            });
                                        })
                                    });
                                    if tab_resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if tab_resp.double_clicked() {
                                        events.pin_tab = Some((group.id, idx));
                                    } else if tab_resp.clicked() {
                                        events.select_tab = Some((group.id, idx));
                                    }
                                    ui.container(Style::row().w(1).h(34).bg(border))
                                        .children(|_| {});
                                }
                            });

                            ui.row().pr(6).items_center().children(|ui| {
                                let (_, split_r) = ui
                                    .container(Style::row().size(24, 22).rounded(4).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui,
                                            ctx.icons,
                                            ctx.font_kinds,
                                            "split-horizontal",
                                            "◫",
                                            15.0,
                                            tab_inactive_fg,
                                        );
                                    });
                                if split_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if split_r.clicked() {
                                    events.split_group = Some(group.id);
                                }
                            });
                        });

                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                    });

                // 22px Breadcrumbs Bar
                ui.container(Style::column().w_fill().h(22).bg(editor_bg).overflow_hidden())
                    .children(|ui| {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(21)
                                .px(12)
                                .items_center()
                                .overflow_hidden(),
                        )
                            .children(|ui| {
                                if let Some(tab) = group.active_tab_ref() {
                                    let len = tab.breadcrumbs.len();
                                    ui.breadcrumb().children(|path| {
                                        for (i, seg) in tab.breadcrumbs.iter().enumerate() {
                                            if i + 1 == len {
                                                path.current(seg);
                                            } else {
                                                path.item(seg);
                                            }
                                        }
                                    });
                                } else {
                                    ui.text("No open editor")
                                        .text_size(11)
                                        .truncate()
                                        .w_fill()
                                        .text_color(tab_inactive_fg);
                                }
                            });
                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                    });

                // Pure-CPU Diff Viewport OR Frame::cell_* Editor Viewport
                if let Some(tab) = group.active_tab_ref()
                    && let TabKind::Diff { diff_id } = tab.kind
                    && let Some(diff_state) = ctx.diff_tabs.get(&diff_id)
                {
                    let h_act = diff_editor::render_diff_header(
                        ui,
                        diff_state,
                        ctx.theme,
                        ctx.icons,
                        ctx.font_kinds,
                    );
                    if h_act != DiffHeaderAction::None {
                        diff_header_actions.push((diff_id, h_act));
                    }
                    let (right_ver, right_caret_head) = ctx
                        .path_to_buffer
                        .get(&diff_state.rel_path)
                        .and_then(|id| ctx.buffers.get(id))
                        .map_or((0, 0), |e| {
                            (e.buffer.version(), e.buffer.selections().primary().head)
                        });
                    let mut h = DefaultHasher::new();
                    diff_state.id.hash(&mut h);
                    diff_state.left_version.hash(&mut h);
                    diff_state.right_override_version.hash(&mut h);
                    right_ver.hash(&mut h);
                    right_caret_head.hash(&mut h);
                    diff_state.inline_mode.hash(&mut h);
                    diff_state.active_hunk.hash(&mut h);
                    diff_state.aligned.rows.len().hash(&mut h);
                    diff_state.scroll_x.to_bits().hash(&mut h);
                    diff_state.scroll_y.to_bits().hash(&mut h);
                    (ctx.diff_focused || ctx.focus_diff_pending).hash(&mut h);
                    ctx.theme.id.hash(&mut h);
                    diff_state.last_rect.w.to_bits().hash(&mut h);
                    diff_state.last_rect.h.to_bits().hash(&mut h);
                    let rev = h.finish();
                    let resp = ui
                        .custom_area(
                            DIFF_CANVAS_TAG_BASE + group.id as u32,
                            Sizing::FILL,
                            Sizing::FILL,
                        )
                        .opaque()
                        .revision(rev)
                        .track_pointer()
                        .response();
                    diff_canvas_responses.push((group.id, tab.id, diff_id, resp));
                } else if let Some(tab) = group.active_tab_ref()
                    && let Some(&buf_id) = ctx.path_to_buffer.get(&tab.rel_path)
                    && let Some(entry) = ctx.buffers.get(&buf_id)
                {
                    // Non-blocking external disk conflict banner (M5-AC4)
                    if entry.external_conflict.is_some() {
                        let warn_fg = to_cpui_color(ctx.theme.colors.editor_warning_fg);
                        let fg = to_cpui_color(ctx.theme.colors.editor_fg);
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(30)
                                .px(12)
                                .gap(8)
                                .items_center()
                                .justify_between()
                                .bg(warn_fg.alpha(0.16))
                                .border(1, warn_fg.alpha(0.45)),
                        )
                        .children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                render_codicon(
                                    ui,
                                    ctx.icons,
                                    ctx.font_kinds,
                                    "warning",
                                    "⚠",
                                    13.0,
                                    warn_fg,
                                );
                                ui.text("File changed on disk.")
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(fg);
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                if ui.button("Compare Diff").ghost().small().clicked() {
                                    conflict_banner_actions
                                        .push((buf_id, ConflictBannerAction::CompareDiff));
                                }
                                if ui.button("Overwrite (Save)").ghost().small().clicked() {
                                    conflict_banner_actions
                                        .push((buf_id, ConflictBannerAction::OverwriteSave));
                                }
                                if ui.button("Reload from Disk").ghost().small().clicked() {
                                    conflict_banner_actions
                                        .push((buf_id, ConflictBannerAction::ReloadFromDisk));
                                }
                            });
                        });
                    }

                    let view = ctx.tab_views.get(&tab.id);
                    let (scroll_x, scroll_y, last_rect) = view.map_or(
                        (0.0, 0.0, Rect::default()),
                        |v| (v.scroll_x, v.scroll_y, v.last_rect),
                    );
                    let folded = view.map_or(ctx.empty_folds, |v| &v.folded_lines);
                    let input_preedit = ui.input().preedit.as_str();
                    let input_preedit_cursor = ui.input().preedit_cursor.filter(|&(s, e)| {
                        s <= e
                            && input_preedit.is_char_boundary(s)
                            && input_preedit.is_char_boundary(e)
                    });
                    let rev = hash_editor_revision(
                        entry,
                        is_group_active,
                        ctx.editor_focused || ctx.focus_editor_pending,
                        scroll_x,
                        scroll_y,
                        input_preedit,
                        input_preedit_cursor,
                        ctx.find_matches.map(|m| m.len()),
                        ctx.active_find_match,
                        folded,
                        ctx.diagnostics_revision,
                        &ctx.theme.id,
                        last_rect.w,
                        last_rect.h,
                    );
                    let resp = ui
                        .custom_area(group.id as u32, Sizing::FILL, Sizing::FILL)
                        .opaque()
                        .revision(rev)
                        .ime()
                        .track_pointer()
                        .response();
                    canvas_responses.push((group.id, tab.id, resp));
                } else {
                    ui.container(Style::column().fill().center().overflow_hidden())
                        .children(|ui| {
                            ui.text("rscode")
                                .text_size(24)
                                .font_semibold()
                                .truncate()
                                .text_color(tab_inactive_fg);
                            ui.text("Press Cmd+P to open a file")
                                .text_sm()
                                .truncate()
                                .text_color(tab_inactive_fg);
                        });
                }
            });

        if group_resp.clicked() {
            events.focus_group = Some(group.id);
        }
    });
}

impl App for WorkbenchApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
            return;
        }
        self.ensure_workers(app.waker());
        if let Some(instance) = &self.single_instance {
            instance.wake_with(app.waker());
        }
        for token in self.poll_single_instance() {
            app.focus_window_with_token(Window::MAIN, token.as_deref());
        }
        self.poll_background_updates();
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        let _ = self.save_session_now();
        true
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.ensure_workers(ui.waker());
        self.poll_background_updates();

        let (win_w, win_h) = ui.window_size();
        if win_w >= 100.0 && win_h >= 100.0 {
            self.window_size = (win_w.round() as u32, win_h.round() as u32);
        }

        if self.theme_dirty {
            ui.set_theme(cpui_theme_from_workbench(&self.colors, self.is_dark_theme));
            self.theme_dirty = false;
        }

        if !self.quick_input_open {
            self.poll_shortcuts(ui);
        } else {
            self.poll_shortcuts_while_quick_input_open(ui);
        }

        let editor_bg = to_cpui_color(self.colors.editor_bg);
        let top_h = if self.zen_mode { 0.0 } else { 32.0 };
        let bot_h = if self.zen_mode { 0.0 } else { 22.0 };
        let mid_h = (win_h - top_h - bot_h).max(160.0);
        let activity_w = if self.zen_mode { 0.0 } else { 48.0 };
        let sidebar_w = if self.side_bar_visible && !self.zen_mode {
            self.side_bar_width.clamp(170.0, 520.0)
        } else {
            0.0
        };
        let editor_w = (win_w - activity_w - sidebar_w).max(200.0);
        let panel_h = if self.panel_visible && !self.zen_mode {
            self.panel_height.clamp(100.0, 480.0)
        } else {
            0.0
        };
        let group_area_h = (mid_h - panel_h).max(120.0);

        ui.container(Style::column().fill().bg(editor_bg))
            .children(|ui| {
                // Zone 1: Title Bar (32px, hidden in Zen Mode)
                if !self.zen_mode {
                    self.render_title_bar(ui);
                }

                // Middle row: Zone 2 + Zone 3 + Zone 4/5
                ui.container(Style::row().fill()).children(|ui| {
                    // Zone 2: Activity Bar (48px fixed, hidden in Zen Mode)
                    if !self.zen_mode {
                        self.render_activity_bar(ui);
                    }

                    // Zone 3: Primary Side Bar + Zone 4/5 Editor/Panel column
                    if self.side_bar_visible && !self.zen_mode {
                        let mut width = self.side_bar_width;
                        ui.resizable(&mut width)
                            .min(170)
                            .max(520)
                            .first(|ui| {
                                self.render_side_bar(ui);
                            })
                            .second(|ui| {
                                self.render_editor_and_panel_zones(ui, editor_w, group_area_h);
                            });
                        self.side_bar_width = width;
                    } else {
                        self.render_editor_and_panel_zones(ui, editor_w, group_area_h);
                    }
                });

                // Zone 6: Status Bar (22px fixed, hidden in Zen Mode)
                if !self.zen_mode {
                    self.render_status_bar(ui);
                }
            });

        // Floating Quick Input overlay (top-centered 600px wide, y = 36)
        self.render_quick_input(ui);
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == TERMINAL_CANVAS_TAG {
            if let Some(snap) = self.terminal_paint_snapshot
                && let Some(sess) = self.terminals.get(snap.session_index)
            {
                let cell_w = terminal_panel::paint_terminal_viewport(
                    frame,
                    rect,
                    sess,
                    snap.palette,
                    snap.focused,
                    snap.selection,
                    snap.selection_bg,
                    &mut self.terminal_ascii_buf,
                );
                self.terminal_cell_width = cell_w;
            }
            return;
        }
        if tag >= DIFF_CANVAS_TAG_BASE {
            let Some(snap) = self.diff_paint_snapshots.get(&tag) else {
                return;
            };
            let Some(diff_state) = self.diff_tabs.get_mut(&snap.diff_id) else {
                return;
            };
            let live_right = self
                .path_to_buffer
                .get(&diff_state.rel_path)
                .and_then(|id| self.buffers.get(id))
                .map(|e| &e.buffer);
            let cell_w = diff_editor::paint_diff_viewport(
                frame,
                rect,
                diff_state,
                live_right,
                &self.active_theme,
                &mut self.diff_bezier_path,
            );
            diff_state.last_cell_width = cell_w;
            return;
        }
        let Some(snap) = self.paint_snapshots.get(&tag) else {
            return;
        };
        let Some(entry) = self.buffers.get(&snap.buffer_id) else {
            return;
        };
        let folded = self
            .tab_views
            .get(&snap.tab_id)
            .map_or(&self.empty_folds, |v| &v.folded_lines);

        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let diagnostics = entry
            .buffer
            .path()
            .map_or(&[][..], |p| self.diagnostics.diagnostics_for_path(p, root));
        let diag_encoding = self
            .lsp_supervisor
            .as_ref()
            .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));

        let cell_w = editor_canvas::paint_editor_viewport_with_buf(
            frame,
            rect,
            &entry.buffer,
            &entry.syntax,
            &entry.gutter_diff,
            diagnostics,
            diag_encoding,
            folded,
            &self.active_theme,
            snap,
            &mut self.editor_visible_lines_buf,
            &mut self.editor_hidden_ranges_buf,
            &mut self.editor_squiggle_path,
        );
        self.last_cell_width = cell_w;
    }
}

fn relativize_path(abs_path: &Path, workspace_root: Option<&Path>) -> PathBuf {
    if let Some(root) = workspace_root {
        if let Ok(rel) = abs_path.strip_prefix(root) {
            return rel.to_path_buf();
        }
        if let Ok(canon_root) = root.canonicalize() {
            if let Ok(canon_abs) = abs_path.canonicalize()
                && let Ok(rel) = canon_abs.strip_prefix(&canon_root)
            {
                return rel.to_path_buf();
            }
            if let Ok(rel) = abs_path.strip_prefix(&canon_root) {
                return rel.to_path_buf();
            }
        }
    }
    abs_path.to_path_buf()
}

fn relativize_display_path(abs_path: &Path, workspace_root: Option<&Path>) -> String {
    relativize_path(abs_path, workspace_root)
        .to_string_lossy()
        .into_owned()
}

/// Reads the current Git branch name or detached HEAD short SHA once when a workspace opens.
fn read_git_branch(root: &Path) -> Option<String> {
    let git_entry = root.join(".git");
    let head_path = if git_entry.is_dir() {
        git_entry.join("HEAD")
    } else if git_entry.is_file() {
        let content = fs::read_to_string(&git_entry).ok()?;
        let gitdir = content.trim().strip_prefix("gitdir:")?.trim();
        let dir = Path::new(gitdir);
        let resolved = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            root.join(dir)
        };
        resolved.join("HEAD")
    } else {
        return None;
    };
    let head = fs::read_to_string(head_path).ok()?;
    let trimmed = head.trim();
    if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(branch.to_owned())
    } else if let Some(rest) = trimmed.strip_prefix("ref: ") {
        rest.rsplit('/').next().map(ToOwned::to_owned)
    } else if trimmed.len() >= 7 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed[..7].to_owned())
    } else {
        None
    }
}

#[cfg(test)]
mod polish_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_tmp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rscode-polish-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_git_branch_from_dir_gitdir_detached_and_non_git() {
        let repo = make_tmp_dir("branch");
        assert_eq!(read_git_branch(&repo), None);

        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feat/polish\n").unwrap();
        assert_eq!(read_git_branch(&repo).as_deref(), Some("feat/polish"));

        fs::write(
            repo.join(".git/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(read_git_branch(&repo).as_deref(), Some("0123456"));

        let wt = make_tmp_dir("worktree");
        let real_gitdir = wt.join("real_gitdir");
        fs::create_dir_all(&real_gitdir).unwrap();
        fs::write(real_gitdir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(wt.join(".git"), "gitdir: real_gitdir\n").unwrap();
        assert_eq!(read_git_branch(&wt).as_deref(), Some("main"));

        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&wt);
    }

    #[test]
    fn desktop_empty_launch_starts_with_clean_welcome_state() {
        let app = WorkbenchApp::with_options(Vec::new(), Platform::host(), None, None, true);
        assert!(app.workspace_files.is_empty());
        assert!(app.explorer_nodes.is_empty());
        assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 0);
    }

    #[test]
    fn five_way_horizontal_split_keeps_all_leaves_and_positive_bounds() {
        let mut app = WorkbenchApp::new(Vec::new());
        for _ in 0..4 {
            app.execute_command(CommandId::SPLIT_EDITOR);
        }
        assert_eq!(app.editor_groups.leaf_count(), 5);
        assert_eq!(app.editor_group_count, 5);
    }
}
