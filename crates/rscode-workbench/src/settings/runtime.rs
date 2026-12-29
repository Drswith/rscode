//! Runtime resolution of `ResolvedSettings` into strongly-typed per-language editor/diff,
//! terminal, auto-save, save-transform, and workbench configurations (`DRS-314`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use rscode_core::BufferId;
use rscode_syntax::LanguageId;
use rscode_terminal::TermCursorShape;
use rscode_workspace::{ResolvedSettings, TypedSettingValue};

use crate::editor_canvas::{
    CursorStyleMode, EDITOR_FONT_SIZE, EDITOR_LINE_HEIGHT, EditorRenderOptions, LineNumbersMode,
    RenderWhitespaceMode, WordWrapMode,
};

/// Platform default monospace font size matching `Code - OSS 1.151.1`
/// (`fontInfo.ts:239` `EDITOR_FONT_DEFAULTS.fontSize` and `terminalConfiguration.ts:44`
/// `defaultTerminalFontSize`: `12px` on macOS, `14px` on Windows/Linux).
pub const PLATFORM_DEFAULT_MONO_FONT_SIZE: f32 = rscode_workspace::DEFAULT_MONO_FONT_SIZE as f32;

/// Line ending normalization policy (`files.eol`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EolMode {
    /// Preserve existing line endings (`"auto"`).
    #[default]
    Auto,
    /// Normalize all line endings to `\n`.
    Lf,
    /// Normalize all line endings to `\r\n`.
    CrLf,
}

/// Auto-closing bracket behavior (`editor.autoClosingBrackets`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoClosingMode {
    /// Always auto-close brackets (`"always"`).
    Always,
    /// Respect language defaults (`"languageDefined"`).
    #[default]
    LanguageDefined,
    /// Never auto-close brackets (`"never"`).
    Never,
}

/// Fully resolved per-buffer editor & diff settings derived from `ResolvedSettings`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveEditorSettings {
    /// Rendering options consumed directly by `editor_canvas` & `diff_editor`.
    pub render: EditorRenderOptions,
    /// Monospace font family (`editor.fontFamily`).
    pub font_family: String,
    /// Insert spaces instead of tabs (`editor.insertSpaces`).
    pub insert_spaces: bool,
    /// Detect indentation from file contents (`editor.detectIndentation`).
    pub detect_indentation: bool,
    /// Whether cursor blinks at 2 Hz (`editor.cursorBlinking != "solid"`).
    pub cursor_blinking: bool,
    /// Auto-closing bracket behavior (`editor.autoClosingBrackets`).
    pub auto_closing_brackets: AutoClosingMode,
    /// Trim auto-inserted whitespace on empty lines (`editor.trimAutoWhitespace`).
    pub trim_auto_whitespace: bool,
    /// Enable quick completion popups (`editor.quickSuggestions`).
    pub quick_suggestions: bool,
    /// Copy or cut the whole line at a collapsed caret.
    pub empty_selection_clipboard: bool,
    /// Show inline inlay hints (`editor.inlayHints.enabled`).
    pub inlay_hints_enabled: bool,
    /// Run LSP formatting before completing save (`editor.formatOnSave`).
    pub format_on_save: bool,
    /// Trim trailing whitespace on save (`files.trimTrailingWhitespace`).
    pub trim_trailing_whitespace: bool,
    /// Ensure a final newline on save (`files.insertFinalNewline`).
    pub insert_final_newline: bool,
    /// Target line ending on save (`files.eol`).
    pub eol: EolMode,
}

impl Default for EffectiveEditorSettings {
    fn default() -> Self {
        Self {
            render: EditorRenderOptions::default(),
            font_family: rscode_workspace::DEFAULT_EDITOR_FONT_FAMILY.to_owned(),
            insert_spaces: true,
            detect_indentation: true,
            cursor_blinking: true,
            auto_closing_brackets: AutoClosingMode::LanguageDefined,
            trim_auto_whitespace: true,
            quick_suggestions: true,
            empty_selection_clipboard: true,
            inlay_hints_enabled: true,
            format_on_save: false,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            eol: EolMode::Auto,
        }
    }
}

impl EffectiveEditorSettings {
    /// Resolves effective settings for `lang_id` from a `ResolvedSettings` snapshot.
    #[must_use]
    pub fn from_resolved(settings: &ResolvedSettings, lang_id: Option<&str>) -> Self {
        let font_size = if settings.layer_source("editor.fontSize", lang_id)
            == rscode_workspace::SettingsLayer::Default
        {
            PLATFORM_DEFAULT_MONO_FONT_SIZE
        } else {
            settings.editor_font_size(lang_id).clamp(6, 120) as f32
        };
        let line_height = resolve_line_height(font_size, settings.editor_line_height() as f32);
        let tab_width = settings.editor_tab_size(lang_id).clamp(1, 16) as u32;
        let line_numbers = match settings.editor_line_numbers(lang_id).trim() {
            "off" => LineNumbersMode::Off,
            "relative" => LineNumbersMode::Relative,
            _ => LineNumbersMode::On,
        };
        let render_whitespace = match settings.editor_render_whitespace(lang_id).trim() {
            "none" => RenderWhitespaceMode::None,
            "all" => RenderWhitespaceMode::All,
            "boundary" => RenderWhitespaceMode::Boundary,
            "trailing" => RenderWhitespaceMode::Trailing,
            _ => RenderWhitespaceMode::Selection,
        };
        let cursor_style = parse_cursor_style(&settings.editor_cursor_style(lang_id));
        let cursor_blinking = settings.editor_cursor_blinking(lang_id).trim() != "solid";
        let word_wrap_col = settings.editor_word_wrap_column(lang_id).clamp(10, 500) as u32;
        let word_wrap = WordWrapMode::from_settings(&settings.editor_word_wrap(lang_id), word_wrap_col);
        let font_ligatures = match settings.get_typed_value("editor.fontLigatures", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => false,
        };
        let render_line_highlight = match settings.get_typed_value("editor.renderLineHighlight", lang_id) {
            Some(TypedSettingValue::String(s)) => s.trim() != "none",
            _ => true,
        };
        let bracket_pair_colorization =
            match settings.get_typed_value("editor.bracketPairColorization.enabled", lang_id) {
                Some(TypedSettingValue::Bool(b)) => b,
                _ => true,
            };
        let rulers = match settings.effective_value("editor.rulers", lang_id) {
            Some(serde_json::Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                .filter(|&c| c > 0)
                .collect(),
            _ => Vec::new(),
        };
        let auto_closing_brackets =
            match settings.get_typed_value("editor.autoClosingBrackets", lang_id) {
                Some(TypedSettingValue::String(s)) => match s.trim() {
                    "always" => AutoClosingMode::Always,
                    "never" => AutoClosingMode::Never,
                    _ => AutoClosingMode::LanguageDefined,
                },
                _ => AutoClosingMode::LanguageDefined,
            };
        let trim_auto_whitespace = match settings.get_typed_value("editor.trimAutoWhitespace", lang_id) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let quick_suggestions = match settings.get_typed_value("editor.quickSuggestions", lang_id) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let inlay_hints_enabled = match settings.get_typed_value("editor.inlayHints.enabled", lang_id) {
            Some(TypedSettingValue::String(s)) => s.trim() != "off",
            _ => true,
        };
        let detect_indentation = match settings.get_typed_value("editor.detectIndentation", lang_id) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let trim_trailing_whitespace =
            match settings.get_typed_value("files.trimTrailingWhitespace", lang_id) {
                Some(TypedSettingValue::Bool(b)) => b,
                _ => false,
            };
        let insert_final_newline = match settings.get_typed_value("files.insertFinalNewline", lang_id) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => false,
        };
        let minimap_enabled = match settings.get_typed_value("editor.minimap.enabled", lang_id) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let eol = match settings.get_typed_value("files.eol", lang_id) {
            Some(TypedSettingValue::String(s)) => match s.as_str() {
                "\n" => EolMode::Lf,
                "\r\n" => EolMode::CrLf,
                _ => EolMode::Auto,
            },
            _ => EolMode::Auto,
        };

        Self {
            render: EditorRenderOptions {
                font_size,
                line_height,
                tab_width,
                line_numbers,
                font_ligatures,
                render_whitespace,
                render_line_highlight,
                rulers,
                bracket_pair_colorization,
                cursor_style,
                word_wrap,
                minimap_enabled,
            },
            font_family: settings.editor_font_family(),
            insert_spaces: settings.editor_insert_spaces(lang_id),
            detect_indentation,
            cursor_blinking,
            auto_closing_brackets,
            trim_auto_whitespace,
            quick_suggestions,
            empty_selection_clipboard: settings
                .effective_value("editor.emptySelectionClipboard", lang_id)
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            inlay_hints_enabled,
            format_on_save: settings.editor_format_on_save(lang_id),
            trim_trailing_whitespace,
            insert_final_newline,
            eol,
        }
    }

    /// Hashes rendering-relevant fields for zero-allocation `custom_area` revision checks.
    pub fn hash_render_options(&self, hasher: &mut impl Hasher) {
        let r = &self.render;
        r.font_size.to_bits().hash(hasher);
        r.line_height.to_bits().hash(hasher);
        r.tab_width.hash(hasher);
        (r.line_numbers as u8).hash(hasher);
        r.font_ligatures.hash(hasher);
        (r.render_whitespace as u8).hash(hasher);
        r.render_line_highlight.hash(hasher);
        r.rulers.hash(hasher);
        r.bracket_pair_colorization.hash(hasher);
        (r.cursor_style as u8).hash(hasher);
        r.minimap_enabled.hash(hasher);
        match r.word_wrap {
            WordWrapMode::Off => 0_u8.hash(hasher),
            WordWrapMode::Viewport => 1_u8.hash(hasher),
            WordWrapMode::Column(c) => {
                2_u8.hash(hasher);
                c.hash(hasher);
            }
        }
        self.inlay_hints_enabled.hash(hasher);
    }
}

/// Placement of the multi-terminal vertical instance tree (`terminal.integrated.tabs.location`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TerminalTabsLocation {
    /// Right side of the terminal canvas (VS Code default).
    #[default]
    Right,
    /// Left side of the terminal canvas.
    Left,
}

impl TerminalTabsLocation {
    /// Parses `"left"` or `"right"` (defaults to `Right`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("left") {
            Self::Left
        } else {
            Self::Right
        }
    }
}

/// Fully resolved integrated terminal settings derived from `ResolvedSettings`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveTerminalSettings {
    /// Monospace font size in logical pixels (`terminal.integrated.fontSize`).
    pub font_size: f32,
    /// Line height in logical pixels (`terminal.integrated.lineHeight` multiplier * fontSize).
    pub line_height: f32,
    /// Scrollback line limit (`terminal.integrated.scrollback`).
    pub scrollback: usize,
    /// Whether the terminal cursor blinks at 2 Hz (`terminal.integrated.cursorBlinking`).
    pub cursor_blinking: bool,
    /// Terminal cursor shape (`terminal.integrated.cursorStyle`).
    pub cursor_style: TermCursorShape,
    /// Whether the terminal instance tree is enabled.
    pub tabs_enabled: bool,
    /// Multi-terminal vertical instance tree placement (`terminal.integrated.tabs.location`).
    pub tabs_location: TerminalTabsLocation,
    /// Title template for terminal panel headers & tabs (`terminal.integrated.tabs.title`).
    pub tabs_title: String,
    /// Separator used when expanding `${separator}` in terminal title templates (`terminal.integrated.tabs.separator`).
    pub tabs_separator: String,
    /// Application-scoped platform shell override (`terminal.integrated.shell.*`).
    pub shell_override: Option<String>,
}

impl Default for EffectiveTerminalSettings {
    fn default() -> Self {
        Self {
            // terminalConfiguration.ts:44 defaults to 12px on macOS (14px xterm line box), 14px elsewhere.
            font_size: PLATFORM_DEFAULT_MONO_FONT_SIZE,
            line_height: if cfg!(target_os = "macos") {
                14.0
            } else {
                (PLATFORM_DEFAULT_MONO_FONT_SIZE * 1.2).round()
            },
            scrollback: 10_000,
            cursor_blinking: false,
            cursor_style: TermCursorShape::Block,
            tabs_enabled: true,
            tabs_location: TerminalTabsLocation::Right,
            tabs_title: "${process}".to_owned(),
            tabs_separator: " - ".to_owned(),
            shell_override: None,
        }
    }
}

impl EffectiveTerminalSettings {
    /// Resolves terminal settings from a `ResolvedSettings` snapshot.
    #[must_use]
    pub fn from_resolved(settings: &ResolvedSettings) -> Self {
        let font_size = if settings.layer_source("terminal.integrated.fontSize", None)
            == rscode_workspace::SettingsLayer::Default
        {
            Self::default().font_size
        } else {
            settings.terminal_font_size().clamp(6, 100) as f32
        };
        let mult = match settings.get_typed_value("terminal.integrated.lineHeight", None) {
            Some(TypedSettingValue::Float(v)) => v.clamp(1.0, 5.0) as f32,
            _ => 1.2,
        };
        let line_height = if (font_size - PLATFORM_DEFAULT_MONO_FONT_SIZE).abs() < 0.01
            && (mult - 1.2).abs() < 0.01
        {
            Self::default().line_height
        } else if (font_size - 13.0).abs() < 0.01 && (mult - 1.2).abs() < 0.01 {
            18.0
        } else {
            (font_size * mult).round().max(font_size)
        };
        let scrollback = match settings.get_typed_value("terminal.integrated.scrollback", None) {
            Some(TypedSettingValue::Int(n)) => n.clamp(100, 100_000) as usize,
            _ => 10_000,
        };
        let cursor_style = match settings.get_typed_value("terminal.integrated.cursorStyle", None) {
            Some(TypedSettingValue::String(s)) => match s.trim() {
                "line" => TermCursorShape::Beam,
                "underline" => TermCursorShape::Underline,
                _ => TermCursorShape::Block,
            },
            _ => TermCursorShape::Block,
        };
        let shell_key = if cfg!(target_os = "macos") {
            "terminal.integrated.shell.osx"
        } else if cfg!(target_os = "windows") {
            "terminal.integrated.shell.windows"
        } else {
            "terminal.integrated.shell.linux"
        };
        let shell_override = match settings.get_typed_value(shell_key, None) {
            Some(TypedSettingValue::String(s)) if !s.trim().is_empty() => Some(s),
            _ => None,
        };
        let tabs_title = settings
            .effective_value("terminal.integrated.tabs.title", None)
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| "${process}".to_owned());
        let tabs_separator = settings
            .effective_value("terminal.integrated.tabs.separator", None)
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| " - ".to_owned());
        Self {
            font_size,
            line_height,
            scrollback,
            cursor_blinking: settings.terminal_cursor_blinking(),
            cursor_style,
            tabs_enabled: settings.effective_value("terminal.integrated.tabs.enabled", None)
                .and_then(|v| v.as_bool()).unwrap_or(true),
            tabs_location: TerminalTabsLocation::parse(&settings.terminal_tabs_location()),
            tabs_title,
            tabs_separator,
            shell_override,
        }
    }
}

/// Auto-save policy (`files.autoSave` + `files.autoSaveDelay`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoSaveMode {
    /// Manual save only (`"off"`).
    #[default]
    Off,
    /// Automatically save dirty buffers after a quiet delay (`"afterDelay"`).
    AfterDelay(Duration),
    /// Save when switching tabs or losing editor focus (`"onFocusChange"`).
    OnFocusChange,
    /// Save when the workbench window loses focus (`"onWindowChange"`).
    OnWindowChange,
}

impl AutoSaveMode {
    /// Parses `files.autoSave` and `files.autoSaveDelay` from [`ResolvedSettings`].
    #[must_use]
    pub fn from_resolved(settings: &ResolvedSettings) -> Self {
        let delay_ms = settings.files_auto_save_delay().clamp(50, 600_000) as u64;
        match settings.files_auto_save().trim() {
            "afterDelay" => Self::AfterDelay(Duration::from_millis(delay_ms)),
            "onFocusChange" => Self::OnFocusChange,
            "onWindowChange" => Self::OnWindowChange,
            _ => Self::Off,
        }
    }
}

/// Non-blocking auto-save deadline tracker with zero allocations during idle frames.
#[derive(Clone, Debug, Default)]
pub struct AutoSaveTracker {
    mode: AutoSaveMode,
    pending_deadlines: HashMap<BufferId, Instant>,
}

impl AutoSaveTracker {
    /// Updates the active auto-save policy (clears stale deadlines when switching away from `AfterDelay`).
    pub fn set_mode(&mut self, mode: AutoSaveMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        if !matches!(mode, AutoSaveMode::AfterDelay(_)) {
            self.pending_deadlines.clear();
        }
    }

    /// Returns the active [`AutoSaveMode`].
    #[must_use]
    pub fn mode(&self) -> AutoSaveMode {
        self.mode
    }

    /// Records a buffer edit at `now` for `afterDelay` scheduling.
    pub fn on_buffer_edited(&mut self, buf_id: BufferId, now: Instant) {
        if let AutoSaveMode::AfterDelay(delay) = self.mode {
            self.pending_deadlines.insert(buf_id, now + delay);
        }
    }

    /// Clears any pending auto-save timer for `buf_id` (e.g. after explicit save or close).
    pub fn clear_buffer(&mut self, buf_id: BufferId) {
        self.pending_deadlines.remove(&buf_id);
    }

    /// Drains all buffers whose `afterDelay` deadline has elapsed as of `now`.
    pub fn drain_due(&mut self, now: Instant, out: &mut Vec<BufferId>) {
        if self.pending_deadlines.is_empty() {
            return;
        }
        let AutoSaveMode::AfterDelay(_) = self.mode else {
            self.pending_deadlines.clear();
            return;
        };
        out.clear();
        self.pending_deadlines.retain(|&buf_id, deadline| {
            if now >= *deadline {
                out.push(buf_id);
                false
            } else {
                true
            }
        });
    }
}

/// Applies `files.trimTrailingWhitespace`, `files.insertFinalNewline`, and `files.eol`
/// transformations before persisting a buffer to disk.
#[must_use]
pub fn apply_save_transforms(
    input: &str,
    trim_trailing_whitespace: bool,
    insert_final_newline: bool,
    eol: EolMode,
) -> String {
    let mut out = if trim_trailing_whitespace {
        let mut buf = String::with_capacity(input.len());
        for chunk in input.split_inclusive('\n') {
            if let Some(without_lf) = chunk.strip_suffix('\n') {
                if let Some(without_crlf) = without_lf.strip_suffix('\r') {
                    buf.push_str(without_crlf.trim_end_matches([' ', '\t']));
                    buf.push_str("\r\n");
                } else {
                    buf.push_str(without_lf.trim_end_matches([' ', '\t']));
                    buf.push('\n');
                }
            } else {
                buf.push_str(chunk.trim_end_matches([' ', '\t']));
            }
        }
        buf
    } else {
        input.to_owned()
    };

    match eol {
        EolMode::Auto => {}
        EolMode::Lf => {
            if out.contains("\r\n") {
                out = out.replace("\r\n", "\n");
            }
        }
        EolMode::CrLf => {
            let mut normalized = String::with_capacity(out.len() + 16);
            let bytes = out.as_bytes();
            for (i, ch) in out.char_indices() {
                if ch == '\n' && (i == 0 || bytes[i - 1] != b'\r') {
                    normalized.push('\r');
                }
                normalized.push(ch);
            }
            out = normalized;
        }
    }

    if insert_final_newline && !out.is_empty() && !out.ends_with('\n') {
        let ending = match eol {
            EolMode::CrLf => "\r\n",
            EolMode::Lf => "\n",
            EolMode::Auto => {
                if out.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                }
            }
        };
        out.push_str(ending);
    }

    out
}

/// Maps a `rscode_syntax::LanguageId` to its VS Code `"[lang]"` settings key.
#[must_use]
pub const fn language_id_to_setting_key(lang: LanguageId) -> &'static str {
    match lang {
        LanguageId::Rust => "rust",
        LanguageId::TypeScript => "typescript",
        LanguageId::Tsx => "typescriptreact",
        LanguageId::JavaScript => "javascript",
        LanguageId::Python => "python",
        LanguageId::Toml => "toml",
        LanguageId::Json => "json",
        LanguageId::Markdown => "markdown",
        LanguageId::Bash => "shellscript",
        LanguageId::Css => "css",
        LanguageId::Html => "html",
        LanguageId::PlainText => "plaintext",
    }
}

/// Computes effective pixel line height from `editor.fontSize` and `editor.lineHeight`.
/// `0` auto-derives from font size (returns `EDITOR_LINE_HEIGHT` at `EDITOR_FONT_SIZE`).
#[must_use]
pub fn resolve_line_height(font_size: f32, configured: f32) -> f32 {
    if configured <= 0.0 {
        if (font_size - EDITOR_FONT_SIZE).abs() < 0.01 {
            EDITOR_LINE_HEIGHT
        } else {
            (font_size * 1.54).round().max(font_size + 4.0)
        }
    } else if configured < 8.0 {
        (font_size * configured).round().max(font_size)
    } else {
        configured.max(font_size)
    }
}

fn parse_cursor_style(raw: &str) -> CursorStyleMode {
    match raw.trim() {
        "block" => CursorStyleMode::Block,
        "underline" => CursorStyleMode::Underline,
        _ => CursorStyleMode::Line,
    }
}
