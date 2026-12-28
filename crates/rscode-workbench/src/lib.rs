//! Pure-CPU VS Code Workbench shell (`cpui = "=0.4.3"`), `Frame::cell_*` code editor,
//! Explorer virtual tree, Find/Replace widget, and keychord bridge.

#![forbid(unsafe_code)]


mod app;
mod model;
pub mod chrome;
pub mod completion_popup;
pub mod cursor_blink;
pub mod debug;
pub mod diff_editor;
pub mod editor_canvas;
pub mod editor_groups;
mod editor_input;
pub mod explorer;
pub mod ext_ui;
pub mod extensions;
pub mod find_widget;
pub mod focus_zone;
pub mod group_modal;
pub mod group_view;
pub mod hover_card;
pub mod keybindings_editor;
pub mod layout;
pub mod menubar;
pub mod nls;
pub mod settings_import;
pub mod status_bar;
pub mod menus;
pub mod multi_root;
pub mod nav_history;
pub mod notifications;
pub mod outline_view;
mod panels_shell;
pub mod preferences_modal;
pub mod preview;
pub mod problems_panel;
pub mod quick_input;
pub mod local_history_ui;
pub mod refactor;
pub mod remote;
pub mod scm_view;
pub mod search_view;
pub mod sash;
pub mod session;
pub mod settings;
pub mod settings_editor;
pub use settings::runtime as settings_runtime;
pub mod shell_metrics;
pub mod terminal_panel;
pub mod timeline_view;
pub mod tooltip;
pub mod view_containers;
mod view_host;
pub mod vsc_ui;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cpui::{App, AppControl, Bitmap, Color, FontKind, Key, KeyCode, Mods, Options, Rect, Shortcut, Theme, Ui, Waker, Window};
use cpui_desktop::SingleInstance;
use cpui_render::{Color as RenderColor, Frame, Path as RenderPath};
pub use completion_popup::{CompletionItemEntry, CompletionPopupAction, CompletionPopupState};
pub use cursor_blink::{CURSOR_BLINK_INTERVAL, CURSOR_SOLID_HOLD, CursorBlinkState};
pub use diff_editor::{DIFF_CENTER_STRIP_W, DIFF_LINE_HEIGHT, DiffHeaderAction, DiffRenderOptions, DiffSource, DiffTabState, InlineDiffRow, InlineRowKind};
pub use editor_canvas::{CursorStyleMode, EDITOR_FONT_SIZE, EDITOR_LINE_HEIGHT, EDITOR_TAB_WIDTH, EditorHitTarget, EditorLayout, EditorPaintSnapshot, EditorRenderOptions, LineNumbersMode, RenderWhitespaceMode, WordWrapMode};
pub use settings::runtime::{AutoClosingMode, AutoSaveMode, AutoSaveTracker, EffectiveEditorSettings, EffectiveTerminalSettings, EolMode, PLATFORM_DEFAULT_MONO_FONT_SIZE, apply_save_transforms, language_id_to_setting_key, resolve_line_height};
pub use editor_groups::{EditorGroup, EditorGroupNode, EditorGroups, EditorTab, ExplorerNode, OutlineSymbol, PreviewSpan, PreviewTokenKind, SplitAxis, TabKind, WorkspaceFileEntry};
pub use ext_ui::{ExtensionCommandEntry, ExtensionMarkdownCard, ExtensionQuickPick, ExtensionStatusBarItem, ExtensionTreeView, ExtensionUiState};
pub use remote::{RemoteConnectionState, RemoteEvent, RemoteFileEntry, RemoteGrepHit, RemoteQuickOpenHit, RemoteRequest, RemoteSessionState, RemoteSshClient, RemoteSshTarget, RemoteTransport, build_ssh_command_args, parse_remote_ssh_uri, shell_single_quote};
pub use extensions::{
    ExtensionRecord, ExtensionsAction, ExtensionsState, HotReloadState, HotReloadSummary,
    MarketplaceRow, MountedPackageAssets,
};
pub use explorer::{
    ExplorerAction, ExplorerInlineEdit, ExplorerPaneId, ExplorerPaneState, ExplorerRowGeom,
    InlineEditKind, begin_explorer_geom_capture, take_explorer_geom_capture,
};
pub use outline_view::{OutlineSortMode, OutlineViewState};
pub use timeline_view::{TimelineCommit, TimelineViewState};
pub use find_widget::{FindWidgetAction, FindWidgetState};
pub use group_modal::{DirtyGroupCloseAction, PendingGroupClose};
pub use debug::{
    DebugConsoleAction, DebugOutputKind, DebugOutputLine, DebugSessionStatus, DebugSidebarAction,
    DebugState,
};
pub use preview::{
    CachedMarkdownDoc, MdBlock, MdRun, PreviewImageEntry, PreviewState, SvgDimensions,
    SvgPreviewAction, SvgPreviewAsset,
};
use session::{
    activity_view_from_str, is_editor_override_shortcut, is_terminal_passthrough_shortcut,
    is_text_editing_shortcut, panel_tab_from_str,
};
use terminal_panel::{DEFAULT_TERMINAL_TABS_WIDTH, seed_headless_terminal};
pub use hover_card::{
    HoverCardState, ReferencesPopupAction, ReferencesPopupState, RenamePopupAction,
    RenamePopupState, ResolvedReferenceItem,
};
pub use problems_panel::{
    DiagnosticSeverityCounts, DiagnosticsStore, ProblemJumpTarget, ProblemRow,
};
pub use nav_history::{NavHistory, NavLocation};
pub use quick_input::{
    ParsedFileQuery, QuickInputAction, QuickInputItem, QuickInputMode, SymbolPeekState,
};
pub use refactor::{
    CachedInlayHint, CodeActionEntry, CodeActionMenuAction, CodeActionMenuState, InlayHintStore,
    PathInstallResult, RenameFilePreview, RenameLineDiff, RenamePreviewAction, RenamePreviewState,
    RenameRollbackBatch, RenameRollbackEntry, TaskOutputEntry, TasksUiState,
    WorkspaceSymbolEntry, WorkspaceSymbolHit, WorkspaceSymbolIndex,
};
pub use layout::{ActivityBarLocation, CENTERED_EDITOR_MAX_WIDTH, DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_WIDTH, LayoutConfig, PanelAlignment, PanelLocation, SashSlot, SideBarLocation, WorkbenchRects, compute_workbench_rects};
pub use menubar::{MenuBarVisibility, MenubarAction, MenubarExtContribution, MenubarItem, MenubarModel, MenubarState, TopLevelMenu, TopLevelMenuId};
pub use quick_input::CustomizeLayoutAction;
pub use view_containers::{ViewContainerId, ViewContainerRegistry, ViewDragState, ViewRelocationAction, ViewSlot};
pub use sash::{DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH, SashAxis, SashDragState, SashId, SashOutcome, SashStyle};
pub use shell_metrics::{ACTIVITY_BAR_WIDTH, COMPACT_ACTIVITY_BAR_WIDTH, DEFAULT_CARD_RADIUS, DEFAULT_CARD_SPACING, EditorTabStyle, ShellMetrics, ShellMode};
pub use scm_view::{
    ScmAction, ScmGraphGeom, ScmViewState, begin_scm_graph_geom_capture,
    take_scm_graph_geom_capture,
};
pub use search_view::{SearchViewAction, SearchViewState};
pub use session::{CliTarget, SessionGroupNode, SessionSplitAxis, SessionTab, WorkspaceSession, default_session_path, load_session, parse_cli_target, save_session};
use session::{read_git_branch, relativize_display_path, relativize_path};
pub use settings::{LspServerOverride, WorkbenchSettings};
pub use terminal_panel::{
    MAX_SPLIT_TERMINAL_PANES, TERMINAL_CANVAS_TAG, TERMINAL_CANVAS_TAG_BASE,
    TERMINAL_CANVAS_TAG_END, TERMINAL_FONT_SIZE, TERMINAL_LINE_HEIGHT, TerminalPaintSnapshot,
    TerminalPanelAction, TerminalSelection, TerminalSplitGroup, TerminalSplitState,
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
use rscode_terminal::{TerminalPalette, TerminalSession, TerminalSize};
use rscode_theme::{
    CODICON_FONT_FAMILY, IconThemeProvider, ResolvedFileIcon, Rgba8,
    SETI_FONT_FAMILY, SvgIconCache, ThemePackage, ThemeRegistry, VsCodeIconTheme,
    WorkbenchColors,
};
use rscode_workspace::{
    ChordOutcome, CommandId, CommandRegistry, GitScmWorker, KeyMods, KeyStroke, KeyToken,
    KeychordMachine, Platform, WhenContext, WorkspaceIndex,
    read_head_blob, read_index_blob, resolve_git_dir,
};

/// Base `custom_area` tag for pure-CPU Diff editor viewports (disjoint from editor & terminal tags).
pub const DIFF_CANVAS_TAG_BASE: u32 = 0x4000_0000;

/// Actions emitted by the non-blocking external disk conflict banner inside an editor pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConflictBannerAction {
    CompareDiff,
    OverwriteSave,
    ReloadFromDisk,
}

/// Per-frame paint snapshot for a Diff editor viewport.
#[derive(Clone, Copy, Debug)]
struct DiffPaintSnapshot {
    diff_id: u64,
}

pub use model::{ActivityView, BufferEntry, PanelTab, TabViewState, WorkbenchFontKinds, cpui_theme_from_workbench, to_cpui_color, to_cpui_shortcut, to_render_color};
pub(crate) use model::{
    file_icon_for_path, render_codicon, render_resolved_icon, render_resolved_icon_slot,
    transparent,
};
use model::{empty_syntax_snapshot, ts_edit_to_input_edit};

pub(crate) use editor_canvas::hash_editor_revision;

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
    /// Current active theme palette (`Dark 2026` by default).
    pub colors: WorkbenchColors,
    /// Lossless copyable palette derived directly from `colors` for `vsc_ui` primitives.
    pub vsc_palette: vsc_ui::VscPalette,
    /// Copyable 3-state Modern UI shell geometry (`ModernDefault` by default).
    shell_metrics: ShellMetrics,
    shell_preferences: shell_metrics::ShellPreferences,
    /// Copyable zero-alloc drag state for `WorkbenchSash` dividers.
    sash_drag: SashDragState,
    /// ID of the tab currently hovered by the pointer (for `tabActionReserveSpace = false`).
    hovered_tab: Option<u64>,
    /// Whether the active theme has a dark base (`true`) or light base (`false`).
    pub is_dark_theme: bool,
    /// Active Activity Bar viewlet.
    pub activity_view: ActivityView,
    /// Primary Side Bar visibility (`Cmd/Ctrl+B`).
    pub side_bar_visible: bool,
    /// Primary Side Bar width in logical pixels (clamped `170..=520`).
    pub side_bar_width: f32,
    /// Primary Side Bar horizontal placement (`workbench.sideBar.location`).
    pub side_bar_location: SideBarLocation,
    /// Activity Bar placement (`workbench.activityBar.location`).
    pub activity_bar_location: ActivityBarLocation,
    /// Secondary/Auxiliary Side Bar visibility (`Cmd/Ctrl+Alt+B`, hook for `DRS-319`).
    pub auxiliary_bar_visible: bool,
    /// Secondary/Auxiliary Side Bar width in logical pixels (clamped `170..=520`).
    pub auxiliary_bar_width: f32,
    /// Panel docking edge (`workbench.panel.defaultLocation`).
    pub panel_location: PanelLocation,
    /// Panel horizontal alignment (`workbench.panel.alignment`).
    pub panel_alignment: PanelAlignment,
    /// Bottom/Top Panel visibility (`Cmd/Ctrl+J` / `` Ctrl+` ``).
    pub panel_visible: bool,
    /// Status Bar visibility (toggled via Zone 7 context menu).
    pub status_bar_visible: bool,
    /// Command Center capsule visibility (`window.commandCenter`).
    pub window_command_center: bool,
    /// Custom Title Bar application menu bar visibility (`window.menuBarVisibility`).
    pub menu_bar_visibility: MenuBarVisibility,
    /// Set `true` by the macOS desktop shell once native `NSMenu` installs (suppresses Title Bar text menus).
    pub native_menubar_active: bool,
    /// Interactive state for the custom horizontal / compact application menu bar.
    pub menubar_state: MenubarState,
    /// Horizontal Panel height in logical pixels (clamped `100..=480`).
    pub panel_height: f32,
    /// Fresh workspace only. Zero waits for the first actual viewport, None preserves user sizing.
    initial_panel_viewport: Option<f32>,
    /// Vertical side Panel width in logical pixels (clamped `180..=520`).
    pub panel_width: f32,
    /// Active tab inside the Bottom Panel.
    pub panel_tab: PanelTab,
    /// Zen Mode active flag (`Cmd/Ctrl+K Z`).
    pub zen_mode: bool,
    /// Centered Layout active flag (`workbench.action.toggleCenteredLayout`).
    pub centered_layout: bool,
    /// Exact zone rectangles captured from the most recent layout pass (dynamic overlay anchor).
    pub last_layout: WorkbenchRects,
    /// Rendered Command Center capsule rect captured on the most recent frame.
    pub last_command_center_rect: Option<Rect>,
    /// Floating Quick Input / Command Palette open flag (`Cmd/Ctrl+P` / `Cmd/Ctrl+Shift+P`).
    pub quick_input_open: bool,
    /// Active Quick Input mode (`Files`, `Commands`, `Symbols`, `GotoLine`, `ThemePicker`).
    pub quick_input_mode: QuickInputMode,
    /// Quick Input query text.
    pub quick_input_query: String,
    /// Highlighted candidate index inside the Quick Input list.
    pub quick_input_selected: usize,
    /// Whether Quick Input was opened from the Title Bar Command Center capsule.
    pub quick_input_from_command_center: bool,
    /// Saved viewport scroll state while peeking symbols in `@:` mode.
    pub quick_input_peek: Option<SymbolPeekState>,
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
    /// Multi-root workspace state (`ADR-0005` Decision G, `DRS-330`).
    pub multi_root: multi_root::MultiRootUiState,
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
    pending_part_focus: Option<CommandId>,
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
    /// Whether the Bottom Panel is maximized to fill the editor height.
    terminal_panel_maximized: bool,
    /// Current width of the vertical multi-terminal instance tree list.
    terminal_tabs_width: f32,
    /// Split parent-child relationships `(parent_session_id, child_session_id)`.
    terminal_split_pairs: Vec<(u64, u64)>,
    terminal_split: TerminalSplitState,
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
    /// Last `cpui::Theme` pushed via `ui.set_theme(...)` (skips redundant updates on steady frames).
    synced_cpui_theme: Option<Theme>,
    /// Buffered clipboard text mirrored inside `WorkbenchApp` for seamless headless copy/cut/paste.
    clipboard_mirror: Option<String>,
    /// A copied whole line or the individual fragments of a multicursor copy.
    copied_parts: Vec<String>,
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
    /// Global Notifications Center, Status Bar bell & floating Toast stack (`DRS-327`).
    pub notifications: notifications::NotificationsStore,
    /// Cursor-following pure-CPU completion popup state (`M4-AC2`).
    completion_popup: CompletionPopupState,
    /// Pure-CPU Hover Card overlay state (`M4-AC4`).
    hover_card: HoverCardState,
    /// `Shift+F12` Find References popup state (`M4-AC4`).
    references_popup: ReferencesPopupState,
    /// Inline `F2` Rename Symbol input state (`M4-AC4`).
    rename_popup: RenamePopupState,
    /// Multi-file `F2` Rename Preview modal and atomic rollback stack (`M6-AC1`).
    rename_preview: RenamePreviewState,
    /// Floating `Cmd/Ctrl+.` CodeAction Quick Fix menu (`M6-AC2`).
    code_action_menu: CodeActionMenuState,
    /// Pure-CPU inlay hints store (`M6-AC3`).
    inlay_hints: InlayHintStore,
    /// Fast workspace symbol fuzzy index (`M6-AC3`).
    workspace_symbols: WorkspaceSymbolIndex,
    /// Tasks runner and `OUTPUT` panel state (`M6-AC4`).
    tasks_ui: TasksUiState,
    /// Tracks whether the most recent edit was an applied multi-file rename batch.
    last_edit_was_rename_batch: bool,
    /// Pending `textDocument/prepareRename` request ID.
    pending_prepare_rename_req_id: Option<LspRequestId>,
    /// Initial seed text placed in `rename_popup.input` (guards user edits against late `prepareRename`).
    rename_prepare_seed: String,
    /// Pending `workspace/symbol` request ID.
    pending_workspace_symbols_req_id: Option<LspRequestId>,
    /// Most recent macOS/CLI `PATH` symlink installation result.
    last_path_install_result: Option<PathInstallResult>,
    /// Pending `textDocument/definition` request ID.
    pending_def_req_id: Option<LspRequestId>,
    /// Formatting request IDs issued by `editor.formatOnSave` (auto-saved when applied).
    pending_format_on_save_reqs: HashSet<LspRequestId>,
    /// Bounded navigation back/forward history stack and MRU file tracker (`DRS-320`).
    pub nav_history: NavHistory,
    /// Last warm completion round-trip latency in milliseconds.
    last_completion_latency_ms: Option<f64>,
    /// Reusable scratch `cpui_render::Path` for wavy diagnostic squiggles (zero steady alloc).
    editor_squiggle_path: RenderPath,
    /// Cached `format_on_save` re-entry guard preventing save -> format -> save loops.
    saving_after_format: bool,
    /// Immutable zero-allocation NLS catalog (`ADR-0007` Decision A).
    nls_catalog: Arc<rscode_workspace::nls::NlsCatalog>,
    /// Grouped off-thread locale runtime (argv.json path, worker, installed cache).
    locale_rt: nls::LocaleRuntime,
    /// Off-thread external editor import wizard & once-only welcome toast state (`DRS-338`).
    pub settings_import: settings_import::SettingsImportState,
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
    /// Open VSX & offline `.vsix` extensions subsystem state (`M7`, `DRS-304`).
    pub extensions: ExtensionsState,
    /// Zero-WebView pure-CPU Markdown & SVG preview subsystem (`M8-AC1`).
    pub preview: PreviewState,
    /// Run & Debug (DAP) subsystem (`M8-AC3`).
    pub debug: DebugState,
    /// Pure-CPU semantic extension UI state (`M9-AC3`, zero WebView).
    ext_ui: ExtensionUiState,
    /// Background remote SSH session state (`M9-AC4`).
    remote: RemoteSessionState,
    /// Automatically collapse emptied split editor groups (default `true`).
    pub close_empty_groups: bool,
    /// Pending confirmation modal state when closing a group with dirty tabs.
    pub pending_close_group: Option<PendingGroupClose>,
    /// Group ID whose header `More Actions` (`...`) menu is currently open.
    pub group_more_menu_open: Option<u64>,
    /// Cached per-group header `Close Group` button rects (zero steady-frame alloc).
    group_close_rects: Vec<(u64, Rect)>,
    /// Cached per-group header `More Actions` button rects (zero steady-frame alloc).
    group_more_rects: Vec<(u64, Rect)>,
    /// 2 Hz zero-idle-spin cursor blink state machine for editor and terminal viewports.
    cursor_blink: CursorBlinkState,
    /// Immutable 4-layer resolved settings snapshot (`DRS-313`/`DRS-314`).
    resolved_settings: rscode_workspace::ResolvedSettings,
    /// Monotonic revision bumped whenever `resolved_settings` changes.
    settings_revision: u64,
    /// Cached default effective editor settings (zero steady-frame allocations).
    default_editor_settings: EffectiveEditorSettings,
    /// Cached per-`LanguageId` effective editor settings (zero steady-frame allocations).
    lang_editor_settings: HashMap<LanguageId, EffectiveEditorSettings>,
    /// Cached effective integrated terminal settings.
    terminal_settings: EffectiveTerminalSettings,
    /// Non-blocking `files.autoSave` deadline state machine.
    auto_save: AutoSaveTracker,
    /// Reusable scratch vec draining due auto-save buffer IDs (zero steady-frame allocations).
    auto_save_due_buf: Vec<BufferId>,
    /// Off-thread `settings.json` watcher (zero disk I/O inside `ui()`).
    settings_watcher: Option<rscode_workspace::SettingsWatcher>,
    /// Whether `workbench.editor.enablePreview` permits single-click preview tabs.
    pub workbench_enable_preview: bool,
    /// Whether `explorer.confirmDelete` requires confirmation before deleting.
    pub explorer_confirm_delete: bool,
    /// Whether `git.enabled` activates integrated Git SCM.
    pub git_enabled: bool,
    /// Whether `git.autorefresh` refreshes SCM status automatically.
    pub git_autorefresh: bool,
    /// Custom `git` executable path from `Application`-scoped `git.path`.
    git_program: Option<PathBuf>,
    /// Off-thread worker for UI-initiated settings CST writes, imports & blur auto-save.
    settings_io_worker: Option<settings_editor::io_worker::SettingsIoWorker>,
    /// `true` while executing inside `App::ui()` so commands avoid synchronous disk I/O.
    in_ui_frame: bool,
    /// Whether `problems.visibility` displays the Problems panel tab/status badge.
    pub problems_visibility: bool,
    /// Whether `problems.decorations.enabled` tints Explorer entries and draws editor squiggles.
    pub problems_decorations_enabled: bool,
    /// Pre-allocated empty map returned when `problems.decorations.enabled == false`.
    empty_diagnostics_map: HashMap<PathBuf, lsp_types::DiagnosticSeverity>,
    /// Tracks last window focus state for `files.autoSave = "onWindowChange"`.
    prev_window_focused: bool,
    /// Optional pending Explorer delete target awaiting confirmation when `explorer.confirmDelete = true`.
    pub pending_explorer_delete: Option<PathBuf>,
    /// Table-driven zero-zombie-switch `Settings Editor` tab state (`DRS-315`).
    pub settings_editor: settings_editor::SettingsEditorState,
    /// Virtualized `Keyboard Shortcuts` editor state (`DRS-321`).
    pub keybindings_editor: keybindings_editor::KeybindingsEditorState,
    /// Injectable `keybindings.json` path (sibling of `settings_path` when configured).
    keybindings_path: Option<PathBuf>,
    /// Last loaded raw `keybindings.json` JSONC document for 3-layer rebuilds.
    user_keybindings_jsonc: Option<String>,
    /// Monotonic revision bumped on every `rebuild_keymap()` call.
    keymap_revision: u64,
    /// Off-thread `keybindings.json` watcher (drop-before-join `Drop`).
    keybindings_watcher: Option<rscode_workspace::KeybindingsWatcher>,
    /// Off-thread worker for UI-initiated `keybindings.json` CST writes & imports.
    keybindings_io_worker: Option<keybindings_editor::KeybindingsIoWorker>,
    /// Unified cross-pane view container registry (`DRS-319`).
    pub view_containers: ViewContainerRegistry,
    /// Active drag state for header/tab cross-pane view relocation (`DRS-319`).
    pub view_drag: ViewDragState,
    /// Whether Quick Input is vertically centered instead of top-centered (`Customize Layout`).
    pub quick_input_centered: bool,
    /// Last rendered Quick Input bounding rect (when open).
    last_quick_input_rect: Option<Rect>,
    /// Off-thread Git branch picker cache and bounded event channel (`DRS-325`).
    pub(crate) branch_picker: status_bar::BranchPickerState,
    /// Explorer `PaneView` accordion visibility, expansion, and height ratios (`DRS-328`).
    pub explorer_panes: ExplorerPaneState,
    /// Enhanced nested `Outline` view state and zero-alloc row cache (`DRS-328`).
    pub outline_state: OutlineViewState,
    /// Background `git log --follow` `Timeline` pane state (`DRS-328`).
    pub timeline_state: TimelineViewState,
}

#[cfg(test)]
mod polish_tests;
