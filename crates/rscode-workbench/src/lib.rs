//! Pure-CPU VS Code Workbench shell (`cpui = "=0.4.3"`) and keychord bridge.

#![forbid(unsafe_code)]

pub mod editor_groups;
pub mod quick_input;
pub mod settings;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{
    App, Bitmap, Color, CursorIcon, FontKind, FontSet, FontSpec, FontStack, Key, KeyCode, Mods,
    Options, Place, Shortcut, Style, Theme, Ui,
};
use cpui_render::Color as RenderColor;
pub use editor_groups::{
    EditorGroup, EditorGroupNode, EditorGroups, EditorTab, ExplorerNode, OutlineSymbol,
    PreviewSpan, PreviewTokenKind, SplitAxis, WorkspaceFileEntry,
};
pub use quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};
use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_terminal::TerminalSize;
use rscode_theme::{
    CODICON_FONT_FAMILY, CODICON_TTF_BYTES, HighlightStyle, IconThemeProvider, ResolvedFileIcon,
    Rgba8, SETI_FONT_FAMILY, SETI_TTF_BYTES, SvgIconCache, SyntaxCapture, ThemePackage,
    ThemeRegistry, VsCodeIconTheme, WorkbenchColors,
};
use rscode_workspace::{
    ChordOutcome, CommandId, CommandRegistry, KeyMods, KeyStroke, KeyToken, KeychordMachine,
    Platform, WhenContext,
};
pub use settings::WorkbenchSettings;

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

fn transparent() -> Color {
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

fn syntax_capture_for(kind: PreviewTokenKind) -> SyntaxCapture {
    match kind {
        PreviewTokenKind::Plain => SyntaxCapture::Default,
        PreviewTokenKind::Comment => SyntaxCapture::Comment,
        PreviewTokenKind::Keyword => SyntaxCapture::Keyword,
        PreviewTokenKind::String => SyntaxCapture::String,
        PreviewTokenKind::Number => SyntaxCapture::Number,
        PreviewTokenKind::Function => SyntaxCapture::Function,
        PreviewTokenKind::Type => SyntaxCapture::Type,
    }
}

fn render_codicon(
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

fn render_resolved_icon(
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

fn file_icon_for_path(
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
    /// Recursive split editor group tree.
    pub editor_groups: EditorGroups,
    /// Leaf editor group count synced with `editor_groups.leaf_count()`.
    pub editor_group_count: usize,
    /// Seeded workspace file descriptors for Explorer, Quick Input, and code preview.
    pub workspace_files: Vec<WorkspaceFileEntry>,
    /// Seeded Explorer tree nodes.
    pub explorer_nodes: Vec<ExplorerNode>,
    /// Search viewlet filter input text.
    pub search_query: String,
    /// Default terminal grid geometry for the integrated terminal panel.
    pub terminal_size: TerminalSize,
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
    /// Last persistence error surfaced if writing `settings.json` fails.
    pub last_settings_error: Option<String>,
    /// Cached flag requesting `ui.set_theme(...)` on the next render frame.
    theme_dirty: bool,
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

    /// Creates a new pure-CPU `WorkbenchApp` with host-platform VS Code defaults.
    #[must_use]
    pub fn new(workspace_paths: Vec<PathBuf>) -> Self {
        Self::with_platform_and_settings(workspace_paths, Platform::host(), None)
    }

    /// Creates a `WorkbenchApp` loading and persisting settings to `settings_path`.
    #[must_use]
    pub fn with_settings_path(workspace_paths: Vec<PathBuf>, settings_path: PathBuf) -> Self {
        Self::with_platform_and_settings(workspace_paths, Platform::host(), Some(settings_path))
    }

    /// Creates a `WorkbenchApp` targeting a specific `Platform` keymap convention.
    #[must_use]
    pub fn with_platform(workspace_paths: Vec<PathBuf>, platform: Platform) -> Self {
        Self::with_platform_and_settings(workspace_paths, platform, None)
    }

    /// Creates a `WorkbenchApp` with explicit `Platform` and optional injectable `settings_path`.
    #[must_use]
    pub fn with_platform_and_settings(
        workspace_paths: Vec<PathBuf>,
        platform: Platform,
        settings_path: Option<PathBuf>,
    ) -> Self {
        let commands = CommandRegistry::with_vscode_defaults();
        let keymap = KeychordMachine::vscode_defaults(platform);
        let candidates = keymap
            .candidate_strokes()
            .into_iter()
            .map(|s| (s, to_cpui_shortcut(s)))
            .collect();

        let theme_registry = ThemeRegistry::with_builtins();
        let initial_theme_id = settings_path
            .as_deref()
            .map(settings::load_settings)
            .map(|s| s.color_theme)
            .filter(|id| theme_registry.get(id).is_some())
            .unwrap_or_else(|| "dark-modern".to_owned());

        let active_theme = theme_registry
            .get(&initial_theme_id)
            .cloned()
            .unwrap_or_else(ThemePackage::dark_modern);
        let icon_theme_dark = VsCodeIconTheme::builtin_for_appearance(true);
        let icon_theme_light = VsCodeIconTheme::builtin_for_appearance(false);

        let workspace_files = editor_groups::seeded_workspace_files();
        let explorer_nodes = editor_groups::seeded_explorer_nodes();

        // Seed 3 showcase tabs: pinned active `lib.rs`, dirty `editor_groups.rs`, and italic preview `workbench.ts`.
        let initial_tabs = vec![
            EditorTab {
                id: 1,
                title: "lib.rs".to_owned(),
                rel_path: workspace_files[0].rel_path.clone(),
                language: LanguageId::Rust,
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
                is_preview: true,
                is_dirty: false,
                cursor_line: 1,
                cursor_col: 1,
                line_ending: LineEnding::Lf,
                breadcrumbs: workspace_files[2].breadcrumbs.clone(),
            },
        ];
        let editor_groups = EditorGroups::new(initial_tabs);
        let editor_group_count = editor_groups.leaf_count();

        Self {
            workspace_paths,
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
            activity_view: ActivityView::Explorer,
            side_bar_visible: true,
            side_bar_width: 260.0,
            panel_visible: false,
            panel_height: 240.0,
            panel_tab: PanelTab::Terminal,
            zen_mode: false,
            quick_input_open: false,
            quick_input_mode: QuickInputMode::Files,
            quick_input_query: String::new(),
            quick_input_selected: 0,
            editor_groups,
            editor_group_count,
            workspace_files,
            explorer_nodes,
            search_query: String::new(),
            terminal_size: TerminalSize::default(),
            active_line_ending: LineEnding::Lf,
            active_language: LanguageId::Rust,
            terminal_focused: false,
            pending_chord_banner: None,
            last_command: None,
            last_settings_error: None,
            theme_dirty: true,
        }
    }

    /// Sets the registered `WorkbenchFontKinds` returned by `configure_fonts`.
    pub fn set_font_kinds(&mut self, kinds: WorkbenchFontKinds) {
        self.font_kinds = kinds;
    }

    /// Imports pre-rasterized SVG icons from an `SvgIconCache` into cached `cpui::Bitmap` handles.
    ///
    /// Call at startup or icon-theme reload time — never inside `App::ui()`.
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
        Options::new("rscode")
            .size(1280, 800)
            .min_size(640, 420)
            .integrated_title_bar(cfg!(target_os = "macos"))
            .fonts(Self::desktop_fonts())
            .centered()
    }

    /// Computes the current `WhenContext` bitflags from live workbench state.
    #[must_use]
    pub fn when_context(&self) -> WhenContext {
        let mut ctx = WhenContext::empty();
        if self.quick_input_open {
            ctx |= WhenContext::QUICK_INPUT_OPEN;
        } else if self.terminal_focused && self.panel_visible {
            ctx |= WhenContext::TERMINAL_FOCUS;
        } else {
            ctx |= WhenContext::EDITOR_FOCUS;
        }
        if self.side_bar_visible && !self.zen_mode {
            ctx |= WhenContext::SIDEBAR_VISIBLE;
        }
        if self.panel_visible && !self.zen_mode {
            ctx |= WhenContext::PANEL_VISIBLE;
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
            let payload = WorkbenchSettings {
                color_theme: self.committed_theme_id.clone(),
            };
            match settings::save_settings(path, &payload) {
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

    /// Opens a workspace file in the active editor group (`preview = true` for single-click).
    pub fn open_file(&mut self, rel_path: &Path, preview: bool) -> bool {
        let Some(file) = self
            .workspace_files
            .iter()
            .find(|f| f.rel_path == rel_path)
            .cloned()
        else {
            return false;
        };
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: file.name,
            rel_path: file.rel_path,
            language: file.language,
            is_preview: preview,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: file.line_ending,
            breadcrumbs: file.breadcrumbs,
        };
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, preview);
        }
        self.sync_active_metadata();
        true
    }

    /// Moves the active tab's cursor to a 1-based `(line, col)` coordinate.
    pub fn goto_line_in_active_tab(&mut self, line: u32, col: Option<u32>) {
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
        self.sync_active_metadata();
    }

    fn sync_active_metadata(&mut self) {
        self.editor_group_count = self.editor_groups.leaf_count();
        if let Some(tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
        {
            self.active_language = tab.language;
            self.active_line_ending = tab.line_ending;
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
                if !self.panel_visible {
                    self.terminal_focused = false;
                }
            }
            CommandId::TOGGLE_TERMINAL => {
                if !self.panel_visible {
                    self.panel_visible = true;
                    self.panel_tab = PanelTab::Terminal;
                    self.terminal_focused = true;
                } else if self.panel_tab != PanelTab::Terminal || !self.terminal_focused {
                    self.panel_tab = PanelTab::Terminal;
                    self.terminal_focused = true;
                } else {
                    self.panel_visible = false;
                    self.terminal_focused = false;
                }
            }
            CommandId::VIEW_EXPLORER => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
            }
            CommandId::VIEW_SEARCH => {
                self.activity_view = ActivityView::Search;
                self.side_bar_visible = true;
            }
            CommandId::VIEW_SCM => {
                self.activity_view = ActivityView::SourceControl;
                self.side_bar_visible = true;
            }
            CommandId::SPLIT_EDITOR => {
                self.editor_groups.split_active(SplitAxis::Horizontal);
                self.sync_active_metadata();
            }
            CommandId::CLOSE_ACTIVE_EDITOR => {
                self.editor_groups.close_active_tab_or_group();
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
            _ => {}
        }
    }

    /// Computes candidate items matching the current Quick Input mode and query.
    #[must_use]
    pub fn quick_input_items(&self) -> Vec<QuickInputItem> {
        let needle = quick_input::strip_mode_prefix(&self.quick_input_query).to_ascii_lowercase();
        match self.quick_input_mode {
            QuickInputMode::Files => self
                .workspace_files
                .iter()
                .filter(|f| {
                    needle.is_empty()
                        || f.name.to_ascii_lowercase().contains(&needle)
                        || f.rel_path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&needle)
                })
                .map(|f| QuickInputItem {
                    label: f.name.clone(),
                    detail: f.rel_path.to_string_lossy().into_owned(),
                    hint: f.language.display_name().to_owned(),
                    action: QuickInputAction::OpenFile(f.rel_path.clone()),
                })
                .collect(),
            QuickInputMode::Commands => self
                .commands
                .search(&needle)
                .into_iter()
                .map(|desc| QuickInputItem {
                    label: desc.palette_label(),
                    detail: desc.id.0.to_owned(),
                    hint: self.keymap.display_binding_for(desc.id).unwrap_or_default(),
                    action: QuickInputAction::RunCommand(desc.id),
                })
                .collect(),
            QuickInputMode::Symbols => {
                let active_path = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                    .map(|t| t.rel_path.as_path());
                let file = active_path
                    .and_then(|p| self.workspace_files.iter().find(|f| f.rel_path == p))
                    .or_else(|| self.workspace_files.first());
                file.map(|f| {
                    f.symbols
                        .iter()
                        .filter(|s| {
                            needle.is_empty() || s.name.to_ascii_lowercase().contains(&needle)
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
                    needle.is_empty()
                        || t.label.to_ascii_lowercase().contains(&needle)
                        || t.id.to_ascii_lowercase().contains(&needle)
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
        }

        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
            if ui.shortcut_pressed(shortcut) {
                pressed_stroke = Some(stroke);
                break;
            }
        }

        if let Some(stroke) = pressed_stroke {
            match self.keymap.dispatch(stroke, ctx) {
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
                            if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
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
                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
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
                                        if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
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
                                            render_codicon(
                                                ui,
                                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                                self.font_kinds,
                                                codicon_name,
                                                fallback,
                                                24.0,
                                                if is_active { active_fg } else { inactive_fg },
                                            );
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
                            }
                        }
                    });

                    let (_, gear_resp) = ui
                        .container(Style::row().w(47).h(44).center())
                        .children_with_response(|ui| {
                            render_codicon(
                                ui,
                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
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

    fn render_side_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.side_bar_bg);
        let fg = to_cpui_color(self.colors.side_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let selected_bg = to_cpui_color(self.colors.list_active_selection_bg);
        let active_path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.clone());

        let header = match self.activity_view {
            ActivityView::Explorer => "EXPLORER",
            ActivityView::Search => "SEARCH",
            ActivityView::SourceControl => "SOURCE CONTROL",
        };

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
                            let mut toggle_dir: Option<u64> = None;
                            let mut open_req: Option<(PathBuf, bool)> = None;
                            let mut hidden_below_depth: Option<u16> = None;

                            ui.scroll().fill().children(|ui| {
                                ui.column().w_fill().children(|ui| {
                                    for node in &self.explorer_nodes {
                                        if let Some(max_d) = hidden_below_depth {
                                            if node.depth > max_d {
                                                continue;
                                            }
                                            hidden_below_depth = None;
                                        }
                                        if node.is_dir && !node.expanded {
                                            hidden_below_depth = Some(node.depth);
                                        }
                                        let is_selected = !node.is_dir
                                            && active_path.as_deref()
                                                == Some(node.rel_path.as_path());
                                        let indent = 10.0 + f32::from(node.depth) * 14.0;
                                        let (_, row_resp) = ui.key(node.id, |ui| {
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .h(22)
                                                    .pl(indent)
                                                    .pr(8)
                                                    .gap(6)
                                                    .items_center()
                                                    .bg(if is_selected {
                                                        selected_bg
                                                    } else {
                                                        transparent()
                                                    }),
                                            )
                                            .hover(|s| {
                                                if is_selected {
                                                    s
                                                } else {
                                                    s.bg(hover_bg)
                                                }
                                            })
                                            .children_with_response(|ui| {
                                                if node.is_dir {
                                                    let chevron = if node.expanded {
                                                        "chevron-down"
                                                    } else {
                                                        "chevron-right"
                                                    };
                                                    render_codicon(
                                                        ui,
                                                        if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                                        self.font_kinds,
                                                        chevron,
                                                        if node.expanded { "▾" } else { "▸" },
                                                        14.0,
                                                        muted,
                                                    );
                                                    let folder_icon = self
                                                        .icon_theme()
                                                        .resolve_folder_icon(
                                                            &node.name,
                                                            node.expanded,
                                                        );
                                                    render_resolved_icon(
                                                        ui,
                                                        folder_icon,
                                                        self.font_kinds,
                                                        &self.icon_bitmaps,
                                                        14.0,
                                                    );
                                                } else {
                                                    let lang =
                                                        LanguageId::from_path(&node.rel_path);
                                                    let file_icon = file_icon_for_path(
                                                        if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                                        &node.rel_path,
                                                        lang,
                                                    );
                                                    render_resolved_icon(
                                                        ui,
                                                        file_icon,
                                                        self.font_kinds,
                                                        &self.icon_bitmaps,
                                                        15.0,
                                                    );
                                                }
                                                ui.text(&node.name)
                                                    .text_sm()
                                                    .truncate()
                                                    .text_color(fg);
                                            })
                                        });
                                        if row_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if row_resp.double_clicked() && !node.is_dir {
                                            open_req = Some((node.rel_path.clone(), false));
                                        } else if row_resp.clicked() {
                                            if node.is_dir {
                                                toggle_dir = Some(node.id);
                                            } else {
                                                open_req = Some((node.rel_path.clone(), true));
                                            }
                                        }
                                    }
                                });
                            });

                            if let Some(id) = toggle_dir
                                && let Some(node) =
                                    self.explorer_nodes.iter_mut().find(|n| n.id == id)
                            {
                                node.expanded = !node.expanded;
                            }
                            if let Some((path, preview)) = open_req {
                                self.open_file(&path, preview);
                            }
                        }
                        ActivityView::Search => {
                            ui.column().w_fill().px(10).gap(8).children(|ui| {
                                ui.text_input(&mut self.search_query)
                                    .placeholder("Search workspace...")
                                    .w_fill()
                                    .small();
                                let needle = self.search_query.to_ascii_lowercase();
                                let mut open_path = None;
                                for f in &self.workspace_files {
                                    if !needle.is_empty()
                                        && !f.name.to_ascii_lowercase().contains(&needle)
                                    {
                                        continue;
                                    }
                                    if ui.button(&f.name).ghost().small().w_fill().clicked() {
                                        open_path = Some(f.rel_path.clone());
                                    }
                                }
                                if let Some(path) = open_path {
                                    self.open_file(&path, true);
                                }
                            });
                        }
                        ActivityView::SourceControl => {
                            ui.column().w_fill().px(12).gap(6).children(|ui| {
                                ui.text("Changes (1)")
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(fg);
                                ui.text("M  editor_groups.rs")
                                    .text_sm()
                                    .text_color(to_cpui_color(self.colors.editor_warning_fg));
                            });
                        }
                    }
                });

            ui.container(Style::row().w(1).h_fill().bg(border))
                .children(|_| {});
        });
    }

    fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.panel_bg);
        let fg = to_cpui_color(self.colors.editor_fg);
        let active_fg = to_cpui_color(self.colors.panel_title_active_fg);
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let border = to_cpui_color(self.colors.panel_border);
        let accent = to_cpui_color(self.colors.panel_title_active_border);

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
                        }
                    }
                });

                let (_, close_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(to_cpui_color(self.colors.list_hover_bg)))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui,
                            if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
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

            ui.container(Style::column().fill().px(14).py(8).gap(4))
                .children(|ui| match self.panel_tab {
                    PanelTab::Terminal => {
                        ui.text(format!(
                            "Integrated Terminal Panel ({}x{})",
                            self.terminal_size.cols, self.terminal_size.rows
                        ))
                        .mono()
                        .text_sm()
                        .text_color(fg);
                        ui.text("rscode pure-CPU shell ready — zero GPU context.")
                            .mono()
                            .text_sm()
                            .text_color(inactive_fg);
                    }
                    PanelTab::Problems => {
                        ui.text("No problems have been detected in the workspace.")
                            .text_sm()
                            .text_color(inactive_fg);
                    }
                    PanelTab::Output => {
                        ui.text(format!(
                            "[workbench] Theme active: {} ({} syntax slots).",
                            self.active_theme.label,
                            self.active_theme.syntax_table.len()
                        ))
                        .mono()
                        .text_sm()
                        .text_color(inactive_fg);
                    }
                });
        });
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
                        ui.row().gap(4).items_center().children(|ui| {
                            render_codicon(
                                ui,
                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                self.font_kinds,
                                "git-branch",
                                "⎇",
                                12.0,
                                fg,
                            );
                            ui.text("main").text_size(11).text_color(fg);
                        });
                        ui.row().gap(4).items_center().children(|ui| {
                            render_codicon(
                                ui,
                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                self.font_kinds,
                                "error",
                                "⊗",
                                12.0,
                                fg,
                            );
                            ui.text("0").text_size(11).text_color(fg);
                            render_codicon(
                                ui,
                                if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light },
                                self.font_kinds,
                                "warning",
                                "△",
                                12.0,
                                fg,
                            );
                            ui.text("0").text_size(11).text_color(fg);
                        });
                        if let Some(banner) = &self.pending_chord_banner {
                            ui.text(banner.as_str()).text_size(11).text_color(fg);
                        } else if let Some(cmd) = self.last_command {
                            ui.text(format!("Ready · Last: {}", cmd.0))
                                .text_size(11)
                                .text_color(fg);
                        } else {
                            ui.text("Ready · Pure CPU").text_size(11).text_color(fg);
                        }
                    });

                    ui.row().gap(12).items_center().children(|ui| {
                        ui.text(format!("Ln {cursor_line}, Col {cursor_col}"))
                            .text_size(11)
                            .text_color(fg);
                        ui.text("Spaces: 4").text_size(11).text_color(fg);
                        ui.text("UTF-8").text_size(11).text_color(fg);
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
                                            .rounded(4)
                                            .items_center()
                                            .justify_between()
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
                                            ui.text(&item.label).text_sm().text_color(row_fg);
                                            if !item.detail.is_empty() {
                                                ui.text(&item.detail)
                                                    .text_size(11)
                                                    .truncate()
                                                    .text_color(row_muted);
                                            }
                                        });
                                        if !item.hint.is_empty() {
                                            ui.text(&item.hint).text_size(11).text_color(row_muted);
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

    fn poll_shortcuts_while_quick_input_open(&mut self, ui: &Ui<'_>) {
        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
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

    fn render_editor_and_panel_zones(
        &mut self,
        ui: &mut Ui<'_>,
        editor_w: f32,
        group_area_h: f32,
    ) {
        let mut events = GroupEvents::new();
        let ctx = GroupRenderCtx {
            active_group_id: self.editor_groups.active_group_id,
            theme: &self.active_theme,
            icons: if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            },
            icon_bitmaps: &self.icon_bitmaps,
            font_kinds: self.font_kinds,
            workspace_files: &self.workspace_files,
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
            );
        }

        if let Some(id) = events.focus_group {
            self.editor_groups.focus_group(id);
            self.sync_active_metadata();
        }
        if let Some((group_id, idx)) = events.select_tab {
            self.editor_groups.focus_group(group_id);
            if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                && idx < group.tabs.len()
            {
                group.active_tab = idx;
            }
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
            self.editor_groups.close_tab_in_group(group_id, idx);
            self.sync_active_metadata();
        }
        if let Some(group_id) = events.split_group {
            self.editor_groups.focus_group(group_id);
            self.execute_command(CommandId::SPLIT_EDITOR);
        }
    }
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
    workspace_files: &'a [WorkspaceFileEntry],
}

fn render_group_node(
    ui: &mut Ui<'_>,
    node: &mut EditorGroupNode,
    ctx: &GroupRenderCtx<'_>,
    avail_w: f32,
    avail_h: f32,
    events: &mut GroupEvents,
) {
    match node {
        EditorGroupNode::Leaf(group) => {
            render_leaf_group(ui, group, ctx, events);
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
            let min_px = 100.0_f32.min(total * 0.35);
            let max_px = (total - min_px).max(min_px);
            let mut first_px = (*ratio * total).clamp(min_px, max_px);
            let second_px = (total - first_px).max(min_px);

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
                    render_group_node(ui, first, ctx, first_w, first_h, events);
                })
                .second(|ui| {
                    render_group_node(ui, second, ctx, second_w, second_h, events);
                });

            *ratio = (first_px / total).clamp(0.15, 0.85);
        }
    }
}

fn render_leaf_group(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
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
    let editor_fg = to_cpui_color(colors.editor_fg);
    let gutter_fg = to_cpui_color(colors.editor_line_number_fg);
    let gutter_active_fg = to_cpui_color(colors.editor_line_number_active_fg);
    let line_hi = to_cpui_color(colors.editor_line_highlight_bg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);

    ui.key(group.id, |ui| {
        let (_, group_resp) = ui
            .container(Style::column().fill().bg(editor_bg))
            .children_with_response(|ui| {
                // 35px Tab Bar
                ui.container(Style::column().w_fill().h(35).bg(tab_bar_bg))
                    .children(|ui| {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(34)
                                .items_center()
                                .justify_between(),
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
                ui.container(Style::column().w_fill().h(22).bg(editor_bg))
                    .children(|ui| {
                        ui.container(Style::row().w_fill().h(21).px(12).items_center())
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
                                        .text_color(tab_inactive_fg);
                                }
                            });
                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                    });

                // Pure-CPU Editor Viewport tinted via O(1) ThemePackage::syntax_table
                ui.scroll()
                    .fill()
                    .overflow_hidden()
                    .bg(editor_bg)
                    .children(|ui| {
                        if let Some(tab) = group.active_tab_ref() {
                            let file_lines = ctx
                                .workspace_files
                                .iter()
                                .find(|f| f.rel_path == tab.rel_path)
                                .map(|f| f.lines.as_slice())
                                .unwrap_or(&[]);

                            ui.column().w_fill().py(6).children(|ui| {
                                for (line_idx, spans) in file_lines.iter().enumerate() {
                                    let line_no = (line_idx + 1) as u32;
                                    let is_cur_line = line_no == tab.cursor_line;
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(20)
                                            .px(10)
                                            .gap(14)
                                            .items_center()
                                            .overflow_hidden()
                                            .bg(if is_cur_line {
                                                line_hi
                                            } else {
                                                transparent()
                                            }),
                                    )
                                    .children(|ui| {
                                        ui.container(Style::row().w(34).justify_end()).children(
                                            |ui| {
                                                ui.text(format!("{line_no}"))
                                                    .mono()
                                                    .text_sm()
                                                    .tabular_nums(true)
                                                    .text_color(if is_cur_line {
                                                        gutter_active_fg
                                                    } else {
                                                        gutter_fg
                                                    });
                                            },
                                        );

                                        ui.rich_text::<()>(|t| {
                                            if spans.is_empty() {
                                                t.text(" ").mono();
                                            } else {
                                                for seg in spans {
                                                    let capture = syntax_capture_for(seg.kind);
                                                    let style: HighlightStyle =
                                                        ctx.theme.style_for(capture.style_id());
                                                    let color =
                                                        style.fg.map_or(editor_fg, to_cpui_color);
                                                    let run =
                                                        t.text(&seg.text).mono().text_color(color);
                                                    let run = if style.italic {
                                                        run.italic()
                                                    } else {
                                                        run
                                                    };
                                                    if style.bold {
                                                        let _ = run.font_bold();
                                                    }
                                                }
                                            }
                                        })
                                        .truncate();
                                    });
                                }
                            });
                        } else {
                            ui.container(Style::column().fill().center()).children(|ui| {
                                ui.text("rscode")
                                    .text_size(24)
                                    .font_semibold()
                                    .text_color(tab_inactive_fg);
                                ui.text("Press Cmd+P to open a file")
                                    .text_sm()
                                    .text_color(tab_inactive_fg);
                            });
                        }
                    });
            });

        if group_resp.clicked() {
            events.focus_group = Some(group.id);
        }
    });
}

impl App for WorkbenchApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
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
        let (win_w, win_h) = ui.window_size();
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
}
