//! Static VS Code setting descriptor catalog with 3-tier honesty gating (`ADR-0004` Decision B).
//!
//! Only [`SettingSupportTier::WiredAndTested`] entries may render interactive controls in the
//! Settings Editor; every Tier A key is exhaustively mapped to a typed accessor in
//! [`super::ResolvedSettings::get_typed_value`].

use serde_json::Value;

/// 3-tier honesty classification preventing fake toggles in the Settings Editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingSupportTier {
    /// Tier A: bound to a strongly-typed `ResolvedSettings` field and runtime-verified.
    WiredAndTested,
    /// Tier B: valid upstream VS Code key preserved losslessly in CST, not yet implemented.
    PlannedUnwired,
    /// Tier C: telemetry, auto-updater, or WebView key permanently ignored by pure-CPU `rscode`.
    IgnoredPureCpu,
}

/// Configuration scope controlling which cascade layers may set a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingScope {
    /// Allowed in `User`, `Workspace`, and multi-root `Folder` (`.vscode/settings.json`).
    UserOrWorkspace,
    /// Allowed in `User` and `Workspace` (`.code-workspace` or single-folder root),
    /// but rejected in multi-root `Folder` `<folder>/.vscode/settings.json`.
    Window,
    /// Security boundary: allowed in `User` only; blocked from `Workspace` and `Folder` settings.
    Application,
    /// Overridable per language via `"[rust]"`, `"[typescript]"`, etc.
    LanguageOverridable,
}

/// Supported JSON value schema shapes for validation and table-driven UI rendering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingValueType {
    /// Boolean flag.
    Bool,
    /// Signed integer with optional inclusive bounds.
    Int {
        /// Optional minimum value.
        min: Option<i64>,
        /// Optional maximum value.
        max: Option<i64>,
    },
    /// Floating-point number with optional inclusive bounds.
    Float {
        /// Optional minimum value.
        min: Option<f64>,
        /// Optional maximum value.
        max: Option<f64>,
    },
    /// Free-form string.
    String,
    /// Fixed enumerated string choices.
    Enum {
        /// Allowed string literals.
        options: &'static [&'static str],
    },
    /// Array of strings.
    StringArray,
    /// JSON object (or structured list such as `editor.rulers` numbers).
    Object,
}

/// Static metadata descriptor for a built-in VS Code setting key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingDescriptor {
    /// Dotted VS Code setting identifier (e.g. `"editor.wordWrap"`).
    pub key: &'static str,
    /// Top-level category heading (e.g. `"Text Editor"`, `"Workbench"`).
    pub category: &'static str,
    /// Short human-readable title.
    pub title: &'static str,
    /// Concise single-line description.
    pub description: &'static str,
    /// 3-tier honesty classification.
    pub tier: SettingSupportTier,
    /// Layer & security scope.
    pub scope: SettingScope,
    /// Value schema for controls and validation.
    pub value_type: SettingValueType,
    /// Canonical JSON representation of the default value.
    pub default_json: &'static str,
    /// Optional search/filter tags (e.g. `&["modernUI", "security"]`).
    pub tags: &'static [&'static str],
}

impl SettingDescriptor {
    /// Row headings follow settingsTreeModels.ts settingKeyToDisplayFormat, independently
    /// of the navigation group. Split the dotted prefix and wordify its camel-case parts.
    #[must_use]
    pub fn display_category(&self) -> String {
        let mut category = String::new();
        if let Some((prefix, _)) = self.key.rsplit_once('.') {
            for part in prefix.split('.') {
                if !category.is_empty() {
                    category.push_str(" › ");
                }
                let mut chars = part.chars();
                if let Some(first) = chars.next() {
                    category.push(first.to_ascii_uppercase());
                }
                for ch in chars {
                    if ch.is_ascii_uppercase() {
                        category.push(' ');
                    }
                    category.push(ch);
                }
            }
        }
        category
    }
}

/// Lightweight property schema imported from `.vsix` `contributes.configuration`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtensionConfigProperty {
    /// Fully-qualified setting key (e.g. `"rust-analyzer.check.command"`).
    pub key: String,
    /// Human-readable description from the extension manifest.
    pub description: String,
    /// JSON Schema primary type (`"boolean"`, `"integer"`, `"number"`, `"string"`, `"array"`, `"object"`).
    pub schema_type: Option<String>,
    /// Default JSON value declared by the extension, if any.
    pub default: Option<Value>,
    /// Enumerated string choices when provided.
    pub enum_options: Vec<String>,
    /// Optional numeric lower bound.
    pub minimum: Option<f64>,
    /// Optional numeric upper bound.
    pub maximum: Option<f64>,
    /// Optional VS Code scope string (`"application"`, `"language-overridable"`, etc.).
    pub scope: Option<String>,
    /// Optional search tags.
    pub tags: Vec<String>,
}

/// Dynamic configuration schema group contributed by an installed `.vsix` extension.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtensionConfigSchema {
    /// Extension identifier (`"<publisher>.<name>"`).
    pub extension_id: String,
    /// Display title for the extension configuration section.
    pub title: String,
    /// Contributed properties belonging to this extension.
    pub properties: Vec<ExtensionConfigProperty>,
}

/// Owned descriptor produced when merging built-in settings with `.vsix` contributions.
#[derive(Clone, Debug, PartialEq)]
pub struct MergedSettingDescriptor {
    /// Dotted setting identifier.
    pub key: String,
    /// Category label (extension title for contributed settings).
    pub category: String,
    /// Short title.
    pub title: String,
    /// Description text.
    pub description: String,
    /// Support tier (`PlannedUnwired` for un-wired declarative `.vsix` settings).
    pub tier: SettingSupportTier,
    /// Security and layer scope.
    pub scope: SettingScope,
    /// Optional default JSON string.
    pub default_json: String,
    /// Optional source extension ID (`None` for built-in descriptors).
    pub source_extension: Option<String>,
    /// Search tags.
    pub tags: Vec<String>,
}

macro_rules! setting {
    ($tier:ident, $scope:ident, $key:literal, $cat:literal, $title:literal, $desc:literal, $ty:expr, $def:expr, [$($tag:literal),* $(,)?]) => {
        SettingDescriptor {
            key: $key,
            category: $cat,
            title: $title,
            description: $desc,
            tier: SettingSupportTier::$tier,
            scope: SettingScope::$scope,
            value_type: $ty,
            default_json: $def,
            tags: &[$($tag),*],
        }
    };
}

const WORD_WRAP_OPTS: &[&str] = &["off", "on", "wordWrapColumn", "bounded"];
const CURSOR_BLINK_OPTS: &[&str] = &["blink", "smooth", "phase", "expand", "solid"];
const CURSOR_STYLE_OPTS: &[&str] = &["line", "block", "underline", "line-thin", "block-outline", "underline-thin"];
const WHITESPACE_OPTS: &[&str] = &["none", "boundary", "selection", "trailing", "all"];
const LINE_NUMBERS_OPTS: &[&str] = &["on", "off", "relative", "interval"];
const AUTO_CLOSE_OPTS: &[&str] = &["always", "languageDefined", "beforeWhitespace", "never"];
const INLAY_OPTS: &[&str] = &["on", "off", "offUnlessPressed", "onUnlessPressed"];
const LINE_HIGHLIGHT_OPTS: &[&str] = &["none", "gutter", "line", "all"];
const AUTO_SAVE_OPTS: &[&str] = &["off", "afterDelay", "onFocusChange", "onWindowChange"];
const EOL_OPTS: &[&str] = &["auto", "\n", "\r\n"];
const HOT_EXIT_OPTS: &[&str] = &["off", "onExit", "onExitAndWindowClose"];
const SHOW_TABS_OPTS: &[&str] = &["multiple", "single", "none"];
const TAB_STYLE_OPTS: &[&str] = &["connected", "pill"];
const ACTIVITY_LOC_OPTS: &[&str] = &["default", "top", "bottom", "hidden"];
const SIDEBAR_LOC_OPTS: &[&str] = &["left", "right"];
const PANEL_LOC_OPTS: &[&str] = &["bottom", "right", "left", "top"];
const PANEL_ALIGN_OPTS: &[&str] = &["center", "justify", "left", "right"];
const STARTUP_OPTS: &[&str] = &["none", "welcomePage", "readme"];
const DENSITY_OPTS: &[&str] = &["default", "compact"];
const MENU_BAR_VISIBILITY_OPTS: &[&str] = &["classic", "compact", "toggle", "hidden"];
const TERM_CURSOR_OPTS: &[&str] = &["block", "line", "underline"];
const TERM_TABS_LOC_OPTS: &[&str] = &["left", "right"];
const SORT_ORDER_OPTS: &[&str] = &["default", "mixed", "filesFirst", "type", "modified"];
const FOLDING_STRAT_OPTS: &[&str] = &["auto", "indentation"];
const BREADCRUMB_PATH_OPTS: &[&str] = &["on", "off", "last"];
const SLIDER_OPTS: &[&str] = &["mouseover", "always"];
const INDENT_GUIDES_OPTS: &[&str] = &["always", "onHover", "none"];
const TELEMETRY_OPTS: &[&str] = &["all", "error", "crash", "off"];
const UPDATE_MODE_OPTS: &[&str] = &["none", "manual", "start", "default"];

const DEFAULT_MONO_FONT_SIZE_STR: &str = if cfg!(target_os = "macos") { "12" } else { "14" };
const DEFAULT_EDITOR_FONT_FAMILY_JSON: &str = if cfg!(target_os = "macos") {
    "\"Menlo, Monaco, 'Courier New', monospace\""
} else if cfg!(target_os = "windows") {
    "\"Consolas, 'Courier New', monospace\""
} else {
    "\"'Droid Sans Mono', monospace\""
};

/// Static catalog of 126 honest VS Code setting descriptors (64 Tier A, 50 Tier B, 12 Tier C).
pub static SETTING_DESCRIPTORS: &[SettingDescriptor] = &[
    // --- Tier A: Text Editor (13) ---
    // editorOptions.ts:2201. Save descriptions follow files.contribution.ts:293,426.
    setting!(WiredAndTested, LanguageOverridable, "editor.fontSize", "Text Editor", "Font Size", "Controls the font size in pixels.", SettingValueType::Int { min: Some(6), max: Some(120) }, DEFAULT_MONO_FONT_SIZE_STR, ["font", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.fontFamily", "Text Editor", "Font Family", "Controls the editor font family list.", SettingValueType::String, DEFAULT_EDITOR_FONT_FAMILY_JSON, ["font", "planned"]),
    setting!(WiredAndTested, UserOrWorkspace, "editor.lineHeight", "Text Editor", "Line Height", "Controls line height (`0` derives from font size).", SettingValueType::Float { min: Some(0.0), max: Some(100.0) }, "0", ["font", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.tabSize", "Text Editor", "Tab Size", "Number of spaces equivalent to one tab.", SettingValueType::Int { min: Some(1), max: Some(16) }, "4", ["indent", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.insertSpaces", "Text Editor", "Insert Spaces", "Insert spaces when pressing Tab.", SettingValueType::Bool, "true", ["indent", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.wordWrap", "Text Editor", "Word Wrap", "Controls how editor lines should wrap.", SettingValueType::Enum { options: WORD_WRAP_OPTS }, "\"off\"", ["wrap", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.wordWrapColumn", "Text Editor", "Word Wrap Column", "Wrap column for `wordWrapColumn` and `bounded` modes.", SettingValueType::Int { min: Some(1), max: Some(1000) }, "80", ["wrap", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.cursorBlinking", "Text Editor", "Cursor Blinking", "Controls cursor animation style (`solid` disables blink).", SettingValueType::Enum { options: CURSOR_BLINK_OPTS }, "\"blink\"", ["cursor", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.cursorStyle", "Text Editor", "Cursor Style", "Controls the visual shape of the editor cursor.", SettingValueType::Enum { options: CURSOR_STYLE_OPTS }, "\"line\"", ["cursor", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.renderWhitespace", "Text Editor", "Render Whitespace", "Controls whitespace glyph rendering.", SettingValueType::Enum { options: WHITESPACE_OPTS }, "\"selection\"", ["whitespace", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.rulers", "Text Editor", "Rulers", "Vertical column ruler positions (integer array).", SettingValueType::Object, "[]", ["ruler", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.formatOnSave", "Text Editor", "Format On Save", "Format a file on save. A formatter must be available and the editor must not be shutting down. When Files: Auto Save is set to afterDelay, the file will only be formatted when saved explicitly.", SettingValueType::Bool, "false", ["format", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.lineNumbers", "Text Editor", "Line Numbers", "Controls display of gutter line numbers.", SettingValueType::Enum { options: LINE_NUMBERS_OPTS }, "\"on\"", ["gutter", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.fontLigatures", "Text Editor", "Font Ligatures", "Enables or disables font ligatures.", SettingValueType::Bool, "false", ["font", "planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.autoClosingBrackets", "Text Editor", "Auto Closing Brackets", "Controls automatic bracket closing behavior.", SettingValueType::Enum { options: AUTO_CLOSE_OPTS }, "\"languageDefined\"", ["brackets", "planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.trimAutoWhitespace", "Text Editor", "Trim Auto Whitespace", "Removes trailing auto-inserted whitespace.", SettingValueType::Bool, "true", ["whitespace", "planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.bracketPairColorization.enabled", "Text Editor", "Bracket Pair Colorization", "Colorizes matching bracket pairs.", SettingValueType::Bool, "true", ["brackets", "planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.quickSuggestions", "Text Editor", "Quick Suggestions", "Shows completion suggestions while typing.", SettingValueType::Bool, "true", ["lsp", "planned"]),
    setting!(WiredAndTested, LanguageOverridable, "editor.inlayHints.enabled", "Text Editor", "Inlay Hints", "Controls LSP inlay hint rendering.", SettingValueType::Enum { options: INLAY_OPTS }, "\"on\"", ["lsp", "m11"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.detectIndentation", "Text Editor", "Detect Indentation", "Infers `tabSize` and `insertSpaces` from file content.", SettingValueType::Bool, "true", ["indent", "planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.renderLineHighlight", "Text Editor", "Render Line Highlight", "Controls current-line highlighting.", SettingValueType::Enum { options: LINE_HIGHLIGHT_OPTS }, "\"line\"", ["highlight", "planned"]),
    setting!(WiredAndTested, Window, "editor.tokenColorCustomizations", "Text Editor", "Token Color Customizations", "Overrides syntax token colors for themes.", SettingValueType::Object, "{}", ["theme", "m12"]),

    // --- Tier A: Files (6) ---
    setting!(WiredAndTested, UserOrWorkspace, "files.autoSave", "Files", "Auto Save", "Controls [auto save](https://code.visualstudio.com/docs/editor/codebasics#_save-auto-save) of editors that have unsaved changes.", SettingValueType::Enum { options: AUTO_SAVE_OPTS }, "\"off\"", ["save", "m11"]),
    setting!(WiredAndTested, UserOrWorkspace, "files.autoSaveDelay", "Files", "Auto Save Delay", "Controls the delay in milliseconds after which an editor with unsaved changes is saved automatically. Only applies when \"Files: Auto Save\" is set to \"afterDelay\".", SettingValueType::Int { min: Some(0), max: Some(600_000) }, "1000", ["save", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "files.trimTrailingWhitespace", "Files", "Trim Trailing Whitespace", "Trims trailing whitespace when saving.", SettingValueType::Bool, "false", ["save", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "files.insertFinalNewline", "Files", "Insert Final Newline", "Ensures a trailing newline when saving.", SettingValueType::Bool, "false", ["save", "m11"]),
    setting!(WiredAndTested, LanguageOverridable, "files.eol", "Files", "End of Line", "Default line ending character sequence.", SettingValueType::Enum { options: EOL_OPTS }, "\"auto\"", ["eol", "m11"]),
    setting!(WiredAndTested, UserOrWorkspace, "files.exclude", "Files", "Files Exclude", "Glob patterns excluded from Explorer and Quick Open.", SettingValueType::Object, "{}", ["exclude", "m11"]),
    setting!(PlannedUnwired, LanguageOverridable, "files.encoding", "Files", "Encoding", "Default character encoding when reading and writing files.", SettingValueType::String, "\"utf8\"", ["encoding", "planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "files.associations", "Files", "Associations", "Maps filename globs to language identifiers.", SettingValueType::Object, "{}", ["language", "planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "files.hotExit", "Files", "Hot Exit", "Preserves unsaved files across application restarts.", SettingValueType::Enum { options: HOT_EXIT_OPTS }, "\"onExit\"", ["session", "planned"]),

    // --- Tier A: Search (5) ---
    setting!(WiredAndTested, UserOrWorkspace, "search.exclude", "Search", "Search Exclude", "Glob patterns excluded from global search results.", SettingValueType::Object, "{}", ["exclude", "m11"]),
    setting!(WiredAndTested, UserOrWorkspace, "search.useIgnoreFiles", "Search", "Use Ignore Files", "Respects `.gitignore` and `.ignore` while searching.", SettingValueType::Bool, "true", ["search", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "search.followSymlinks", "Search", "Follow Symlinks", "Follows symbolic links while searching.", SettingValueType::Bool, "true", ["search", "planned"]),
    setting!(WiredAndTested, UserOrWorkspace, "search.smartCase", "Search", "Smart Case", "Uses case-insensitive search unless query has uppercase.", SettingValueType::Bool, "false", ["search", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "search.showLineNumbers", "Search", "Show Line Numbers", "Shows line numbers in global search results.", SettingValueType::Bool, "false", ["search", "m14", "planned"]),
    setting!(WiredAndTested, UserOrWorkspace, "search.maxResults", "Search", "Max Results", "Maximum number of matches returned by global search.", SettingValueType::Int { min: Some(1), max: Some(1_000_000) }, "20000", ["search", "m11"]),

    // --- Tier A: Workbench (11) ---
    setting!(WiredAndTested, Window, "workbench.colorTheme", "Workbench", "Color Theme", "Active color theme identifier.", SettingValueType::String, "\"Dark 2026\"", ["theme", "m11", "m12"]),
    setting!(PlannedUnwired, Window, "workbench.iconTheme", "Workbench", "Icon Theme", "Active file icon theme identifier.", SettingValueType::String, "\"seti\"", ["theme", "m12", "planned"]),
    setting!(WiredAndTested, Window, "workbench.colorCustomizations", "Workbench", "Color Customizations", "Overrides workbench theme colors (shallow-merged).", SettingValueType::Object, "{}", ["theme", "m12"]),
    setting!(WiredAndTested, Window, "workbench.editor.enablePreview", "Workbench", "Enable Preview Editors", "Single-click opens files in reusable preview tab.", SettingValueType::Bool, "true", ["tabs", "m11"]),
    setting!(WiredAndTested, Window, "workbench.editor.closeEmptyGroups", "Workbench", "Close Empty Groups", "Automatically closes split groups when emptied.", SettingValueType::Bool, "true", ["tabs", "m11"]),
    setting!(WiredAndTested, Window, "workbench.editor.tabActionReserveSpace", "Workbench", "Reserve Tab Action Space", "Reserves trailing space for tab close buttons.", SettingValueType::Bool, "false", ["tabs", "m12"]),
    setting!(PlannedUnwired, Window, "workbench.editor.showTabs", "Workbench", "Show Tabs", "Controls editor tab bar visibility mode.", SettingValueType::Enum { options: SHOW_TABS_OPTS }, "\"multiple\"", ["tabs", "m12", "planned"]),
    setting!(WiredAndTested, Window, "workbench.experimental.modernUI", "Workbench", "Modern UI", "Enables floating rounded card shell styling.", SettingValueType::Bool, "true", ["modernUI", "m12"]),
    setting!(WiredAndTested, Window, "workbench.experimental.enableFrozenViews", "Workbench", "Enable Frozen Views", "Shows experimental Run and Debug, Debug Console, Remote SSH, and extension views.", SettingValueType::Bool, "false", ["frozenViews", "m32"]),
    setting!(WiredAndTested, Window, "workbench.experimental.modernUIEditorTabStyle", "Workbench", "Modern UI Tab Style", "Modern tabs use pills. The legacy `connected` value is an alias.", SettingValueType::Enum { options: TAB_STYLE_OPTS }, "\"pill\"", ["modernUI", "m12"]),
    setting!(WiredAndTested, Window, "workbench.experimental.modernUIUppercaseViewHeaders", "Workbench", "Uppercase View Headers", "Renders sidebar view headers in uppercase.", SettingValueType::Bool, "false", ["modernUI", "m12"]),
    setting!(WiredAndTested, Window, "workbench.activityBar.compact", "Workbench", "Compact Activity Bar", "Uses reduced icon sizing in the activity bar.", SettingValueType::Bool, "false", ["layout", "m12"]),
    setting!(WiredAndTested, Window, "workbench.activityBar.location", "Workbench", "Activity Bar Location", "Controls placement of the activity bar.", SettingValueType::Enum { options: ACTIVITY_LOC_OPTS }, "\"default\"", ["layout", "m13"]),
    setting!(WiredAndTested, Window, "workbench.sideBar.location", "Workbench", "Side Bar Location", "Places primary side bar on left or right.", SettingValueType::Enum { options: SIDEBAR_LOC_OPTS }, "\"left\"", ["layout", "m13"]),
    setting!(WiredAndTested, Window, "workbench.panel.defaultLocation", "Workbench", "Panel Default Location", "Default dock location for the bottom panel.", SettingValueType::Enum { options: PANEL_LOC_OPTS }, "\"bottom\"", ["layout", "m13"]),
    setting!(WiredAndTested, Window, "workbench.panel.alignment", "Workbench", "Panel Alignment", "Controls horizontal alignment of the panel.", SettingValueType::Enum { options: PANEL_ALIGN_OPTS }, "\"center\"", ["layout", "m13"]),
    setting!(WiredAndTested, Window, "workbench.statusBar.visible", "Workbench", "Status Bar Visible", "Controls visibility of the bottom status bar.", SettingValueType::Bool, "true", ["layout", "m11"]),
    setting!(WiredAndTested, Window, "workbench.sizeCustomizations", "Workbench", "Size Customizations", "Custom shell dimension overrides.", SettingValueType::Object, "{}", ["layout", "m12"]),
    setting!(PlannedUnwired, Window, "workbench.startupEditor", "Workbench", "Startup Editor", "Controls which editor opens on empty launch.", SettingValueType::Enum { options: STARTUP_OPTS }, "\"welcomePage\"", ["startup", "planned"]),

    // --- Planned Window (3) ---
    setting!(WiredAndTested, Window, "window.commandCenter", "Window", "Command Center", "Shows centered Command Center capsule in title bar.", SettingValueType::Bool, "true", ["titlebar", "m13"]),
    setting!(WiredAndTested, Window, "window.menuBarVisibility", "Window", "Menu Bar Visibility", "Controls visibility of the top application menu bar (`classic`, `compact`, `toggle`, or `hidden`).", SettingValueType::Enum { options: MENU_BAR_VISIBILITY_OPTS }, "\"classic\"", ["titlebar", "menubar", "m16"]),
    setting!(WiredAndTested, Window, "window.density.layout", "Window", "Density Layout", "Controls workbench density (`default` or `compact`).", SettingValueType::Enum { options: DENSITY_OPTS }, "\"default\"", ["modernUI", "m12"]),
    setting!(PlannedUnwired, Window, "window.zoomLevel", "Window", "Zoom Level", "Adjusts overall UI zoom level.", SettingValueType::Float { min: Some(-8.0), max: Some(9.0) }, "0.0", ["zoom", "m12", "planned"]),

    // --- Tier A: Terminal (8) ---
    setting!(WiredAndTested, Window, "terminal.integrated.fontSize", "Terminal", "Terminal Font Size", "Controls integrated terminal font size in pixels.", SettingValueType::Int { min: Some(6), max: Some(100) }, DEFAULT_MONO_FONT_SIZE_STR, ["terminal", "m11"]),
    setting!(PlannedUnwired, Window, "terminal.integrated.fontFamily", "Terminal", "Terminal Font Family", "Controls integrated terminal font family.", SettingValueType::String, "\"\"", ["terminal", "planned"]),
    setting!(WiredAndTested, Window, "terminal.integrated.lineHeight", "Terminal", "Terminal Line Height", "Controls integrated terminal line height multiplier.", SettingValueType::Float { min: Some(1.0), max: Some(5.0) }, "1.2", ["terminal", "m11"]),
    setting!(WiredAndTested, Window, "terminal.integrated.scrollback", "Terminal", "Terminal Scrollback", "Maximum scrollback lines retained per terminal.", SettingValueType::Int { min: Some(0), max: Some(100_000) }, "10000", ["terminal", "m11"]),
    setting!(WiredAndTested, Window, "terminal.integrated.cursorStyle", "Terminal", "Terminal Cursor Style", "Controls integrated terminal cursor shape.", SettingValueType::Enum { options: TERM_CURSOR_OPTS }, "\"block\"", ["terminal", "m11"]),
    setting!(WiredAndTested, Window, "terminal.integrated.cursorBlinking", "Terminal", "Terminal Cursor Blinking", "Enables 2Hz blinking for the terminal cursor.", SettingValueType::Bool, "false", ["terminal", "m11"]),
    setting!(WiredAndTested, Window, "terminal.integrated.tabs.location", "Terminal", "Terminal Tabs Location", "Places multi-terminal instance list on left or right.", SettingValueType::Enum { options: TERM_TABS_LOC_OPTS }, "\"right\"", ["terminal", "m14"]),
    setting!(WiredAndTested, Application, "terminal.integrated.shell.osx", "Terminal", "macOS Shell Path", "Custom shell executable path on macOS (User only).", SettingValueType::String, "\"\"", ["terminal", "security"]),
    setting!(WiredAndTested, Application, "terminal.integrated.shell.linux", "Terminal", "Linux Shell Path", "Custom shell executable path on Linux (User only).", SettingValueType::String, "\"\"", ["terminal", "security"]),
    setting!(WiredAndTested, Application, "terminal.integrated.shell.windows", "Terminal", "Windows Shell Path", "Custom shell executable path on Windows (User only).", SettingValueType::String, "\"\"", ["terminal", "security"]),
    setting!(PlannedUnwired, Application, "terminal.integrated.profiles.osx", "Terminal", "macOS Terminal Profiles", "Named terminal profiles on macOS (User only).", SettingValueType::Object, "{}", ["terminal", "security", "planned"]),
    setting!(PlannedUnwired, Application, "terminal.integrated.profiles.linux", "Terminal", "Linux Terminal Profiles", "Named terminal profiles on Linux (User only).", SettingValueType::Object, "{}", ["terminal", "security", "planned"]),
    setting!(PlannedUnwired, Application, "terminal.integrated.profiles.windows", "Terminal", "Windows Terminal Profiles", "Named terminal profiles on Windows (User only).", SettingValueType::Object, "{}", ["terminal", "security", "planned"]),

    // --- Tier A: Git (3) ---
    setting!(WiredAndTested, UserOrWorkspace, "git.enabled", "Git", "Git Enabled", "Enables integrated Git source control.", SettingValueType::Bool, "true", ["git", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "git.autofetch", "Git", "Git Autofetch", "Periodically checks remotes for updates.", SettingValueType::Bool, "false", ["git", "planned"]),
    setting!(WiredAndTested, Application, "git.path", "Git", "Git Executable Path", "Absolute path to `git` binary (User only).", SettingValueType::String, "\"\"", ["git", "security"]),
    setting!(PlannedUnwired, UserOrWorkspace, "git.confirmSync", "Git", "Confirm Sync", "Asks for confirmation before syncing commits.", SettingValueType::Bool, "true", ["git", "planned"]),
    setting!(WiredAndTested, UserOrWorkspace, "git.autorefresh", "Git", "Git Autorefresh", "Automatically refreshes SCM status on changes.", SettingValueType::Bool, "true", ["git", "m11"]),

    // --- Tier A: Explorer (2) ---
    setting!(WiredAndTested, UserOrWorkspace, "explorer.confirmDelete", "Explorer", "Confirm Delete", "Prompts before moving deleted files to Trash.", SettingValueType::Bool, "true", ["explorer", "m11"]),
    setting!(PlannedUnwired, UserOrWorkspace, "explorer.confirmDragAndDrop", "Explorer", "Confirm Drag and Drop", "Prompts before moving files via drag and drop.", SettingValueType::Bool, "true", ["explorer", "planned"]),
    setting!(WiredAndTested, UserOrWorkspace, "explorer.compactFolders", "Explorer", "Compact Folders", "Collapses single-child folder chains into one row.", SettingValueType::Bool, "true", ["explorer", "m19"]),
    setting!(PlannedUnwired, UserOrWorkspace, "explorer.openEditors.visible", "Explorer", "Open Editors Visible", "Maximum rows shown in the Open Editors pane.", SettingValueType::Int { min: Some(0), max: Some(50) }, "9", ["explorer", "planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "explorer.sortOrder", "Explorer", "Sort Order", "Controls sorting order of files and folders.", SettingValueType::Enum { options: SORT_ORDER_OPTS }, "\"default\"", ["explorer", "planned"]),

    // --- Tier A: Local History (5) ---
    setting!(WiredAndTested, UserOrWorkspace, "workbench.localHistory.enabled", "Workbench", "Local History Enabled", "Creates local snapshots of files on save for the Timeline pane.", SettingValueType::Bool, "true", ["timeline", "localHistory", "m19"]),
    setting!(WiredAndTested, UserOrWorkspace, "workbench.localHistory.mergeWindow", "Workbench", "Local History Merge Window", "Time window in seconds within which saves coalesce into the latest snapshot.", SettingValueType::Int { min: Some(0), max: Some(3600) }, "10", ["timeline", "localHistory", "m19"]),
    setting!(WiredAndTested, UserOrWorkspace, "workbench.localHistory.maxFileEntries", "Workbench", "Local History Max File Entries", "Maximum number of local history snapshots retained per file.", SettingValueType::Int { min: Some(1), max: Some(1000) }, "50", ["timeline", "localHistory", "m19"]),
    setting!(WiredAndTested, UserOrWorkspace, "workbench.localHistory.maxFileSize", "Workbench", "Local History Max File Size", "Maximum file size in KB eligible for local history snapshots.", SettingValueType::Int { min: Some(1), max: Some(65536) }, "256", ["timeline", "localHistory", "m19"]),
    setting!(WiredAndTested, UserOrWorkspace, "workbench.localHistory.exclude", "Workbench", "Local History Exclude", "Glob patterns excluded from automatic local history snapshots.", SettingValueType::Object, "{\"**/.git/objects/**\":true,\"**/.git/subtree-cache/**\":true,\"**/node_modules/*/**\":true,\"**/.hg/store/**\":true,\"**/target/**\":true}", ["timeline", "localHistory", "exclude", "m19"]),

    // --- Tier A: Problems (2) ---
    setting!(WiredAndTested, UserOrWorkspace, "problems.visibility", "Problems", "Problems Visibility", "Controls visibility of diagnostics in the Problems panel.", SettingValueType::Bool, "true", ["problems", "m11"]),
    setting!(WiredAndTested, UserOrWorkspace, "problems.decorations.enabled", "Problems", "Problem Decorations", "Displays diagnostic badges in Explorer and tabs.", SettingValueType::Bool, "true", ["problems", "m11"]),

    // --- Tier A: LSP (1) ---
    setting!(WiredAndTested, Application, "lsp.servers", "LSP", "Language Server Overrides", "Per-language stdio LSP executable overrides (User only).", SettingValueType::Object, "{}", ["lsp", "security"]),

    // --- Tier B: Planned / Unwired (23) ---
    setting!(WiredAndTested, UserOrWorkspace, "editor.minimap.enabled", "Text Editor", "Minimap Enabled", "Controls whether the minimap is shown.", SettingValueType::Bool, "true", ["minimap", "m24"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.minimap.maxColumn", "Text Editor", "Minimap Max Column", "Maximum width of minimap rendering.", SettingValueType::Int { min: Some(1), max: Some(500) }, "120", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.minimap.showSlider", "Text Editor", "Minimap Slider", "Controls visibility of minimap viewport slider.", SettingValueType::Enum { options: SLIDER_OPTS }, "\"mouseover\"", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.minimap.scale", "Text Editor", "Minimap Scale", "Scale factor for characters rendered in minimap.", SettingValueType::Int { min: Some(1), max: Some(3) }, "1", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.stickyScroll.enabled", "Text Editor", "Sticky Scroll", "Sticky scope headers are planned but not yet wired.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.stickyScroll.maxLineCount", "Text Editor", "Sticky Scroll Max Lines", "Maximum number of sticky header lines.", SettingValueType::Int { min: Some(1), max: Some(20) }, "5", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.smoothScrolling", "Text Editor", "Smooth Scrolling", "Animated scroll interpolation is not yet wired.", SettingValueType::Bool, "false", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.codeLens", "Text Editor", "CodeLens", "Inline CodeLens rows are planned but not yet wired.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.linkedEditing", "Text Editor", "Linked Editing", "Linked HTML/JSX tag editing is planned.", SettingValueType::Bool, "false", ["planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.foldingStrategy", "Text Editor", "Folding Strategy", "Controls auto vs indentation folding strategy.", SettingValueType::Enum { options: FOLDING_STRAT_OPTS }, "\"auto\"", ["planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.folding", "Text Editor", "Code Folding", "Toggle for editor code folding ranges.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "editor.glyphMargin", "Text Editor", "Glyph Margin", "Controls visibility of gutter glyph margin.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.guides.indentation", "Text Editor", "Indentation Guides", "Vertical indentation guide lines are planned.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, LanguageOverridable, "editor.bracketPairColorization.independentColorPoolPerBracketType", "Text Editor", "Independent Bracket Color Pool", "Uses separate color pool per bracket kind.", SettingValueType::Bool, "false", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "breadcrumbs.enabled", "Breadcrumbs", "Breadcrumbs Enabled", "Controls breadcrumb bar visibility.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "breadcrumbs.filePath", "Breadcrumbs", "Breadcrumbs File Path", "Controls path segment rendering in breadcrumbs.", SettingValueType::Enum { options: BREADCRUMB_PATH_OPTS }, "\"on\"", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "diffEditor.renderSideBySide", "Diff Editor", "Side-by-Side Diff", "Controls side-by-side vs inline diff mode.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "diffEditor.ignoreTrimWhitespace", "Diff Editor", "Ignore Trim Whitespace", "Ignores leading/trailing whitespace changes in diff.", SettingValueType::Bool, "true", ["planned"]),
    setting!(PlannedUnwired, UserOrWorkspace, "diffEditor.wordWrap", "Diff Editor", "Diff Word Wrap", "Controls soft wrapping inside diff editors.", SettingValueType::Enum { options: WORD_WRAP_OPTS }, "\"off\"", ["planned"]),
    setting!(PlannedUnwired, Window, "workbench.tree.indent", "Workbench", "Tree Indent", "Indentation in pixels for Explorer tree rows.", SettingValueType::Int { min: Some(4), max: Some(40) }, "8", ["planned"]),
    setting!(PlannedUnwired, Window, "workbench.tree.renderIndentGuides", "Workbench", "Tree Indent Guides", "Indent guides inside tree widgets.", SettingValueType::Enum { options: INDENT_GUIDES_OPTS }, "\"onHover\"", ["planned"]),
    setting!(PlannedUnwired, Window, "workbench.list.smoothScrolling", "Workbench", "List Smooth Scrolling", "Smooth scroll animation inside lists and trees.", SettingValueType::Bool, "false", ["planned"]),
    setting!(PlannedUnwired, Window, "workbench.editor.highlightModifiedTabs", "Workbench", "Highlight Modified Tabs", "Draws accent border above dirty tabs.", SettingValueType::Bool, "false", ["planned"]),
    setting!(PlannedUnwired, Window, "workbench.editor.wrapTabs", "Workbench", "Wrap Tabs", "Wraps overflowing tabs onto multiple rows.", SettingValueType::Bool, "false", ["planned"]),

    // --- Tier C: Ignored Pure-CPU (12) ---
    setting!(IgnoredPureCpu, Application, "telemetry.telemetryLevel", "Telemetry", "Telemetry Level", "Permanently ignored: `rscode` collects zero telemetry.", SettingValueType::Enum { options: TELEMETRY_OPTS }, "\"off\"", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "telemetry.enableCrashReporter", "Telemetry", "Crash Reporter", "Permanently ignored: `rscode` sends no crash reports.", SettingValueType::Bool, "false", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "telemetry.enableTelemetry", "Telemetry", "Enable Telemetry", "Legacy telemetry toggle permanently ignored by `rscode`.", SettingValueType::Bool, "false", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "update.mode", "Update", "Update Mode", "Auto-update service is not used by `rscode`.", SettingValueType::Enum { options: UPDATE_MODE_OPTS }, "\"none\"", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "update.channel", "Update", "Update Channel", "Release channel is ignored by `rscode`.", SettingValueType::String, "\"none\"", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "update.enableWindowsBackgroundUpdates", "Update", "Windows Background Updates", "Permanently ignored by `rscode`.", SettingValueType::Bool, "false", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "settingsSync.ignoredSettings", "Settings Sync", "Ignored Sync Settings", "Cloud Settings Sync is not implemented in pure-CPU `rscode`.", SettingValueType::StringArray, "[]", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "settingsSync.keybindingsPerPlatform", "Settings Sync", "Keybindings Per Platform", "Cloud Settings Sync is permanently ignored.", SettingValueType::Bool, "true", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "webview.experimental.useSeparateProcess", "Webview", "Webview Separate Process", "Permanently ignored: `rscode` has zero system WebViews.", SettingValueType::Bool, "false", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "security.workspace.trust.enabled", "Security", "Workspace Trust", "Handled via strict `Application` scope boundary instead.", SettingValueType::Bool, "true", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "security.workspace.trust.untrustedFiles", "Security", "Untrusted Files", "Handled via strict `Application` scope boundary instead.", SettingValueType::String, "\"open\"", ["ignored"]),
    setting!(IgnoredPureCpu, Application, "extensions.autoUpdate", "Extensions", "Extensions Auto Update", "Permanently ignored: extensions update explicitly.", SettingValueType::Bool, "false", ["ignored"]),
];

/// Looks up a built-in descriptor by exact dotted key.
#[must_use]
pub fn find_descriptor(key: &str) -> Option<&'static SettingDescriptor> {
    SETTING_DESCRIPTORS.iter().find(|d| d.key == key)
}

/// Returns `true` when `key` is locked to `SettingScope::Application` (User layer only).
///
/// Enforces explicit prefixes in addition to static descriptors so unknown shell profile
/// keys cannot bypass the workspace security boundary.
#[must_use]
pub fn is_application_scoped(key: &str) -> bool {
    if find_descriptor(key).is_some_and(|d| d.scope == SettingScope::Application) {
        return true;
    }
    key == "git.path"
        || key == "lsp.servers"
        || key.starts_with("terminal.integrated.shell.")
        || key.starts_with("terminal.integrated.profiles.")
}

/// Returns `true` when `key` is restricted to `SettingScope::Window` (User or Workspace layer;
/// rejected inside multi-root `Folder` `<folder>/.vscode/settings.json`).
#[must_use]
pub fn is_window_scoped(key: &str) -> bool {
    if find_descriptor(key).is_some_and(|d| d.scope == SettingScope::Window) {
        return true;
    }
    key == "editor.tokenColorCustomizations"
        || key.starts_with("window.")
        || key.starts_with("workbench.")
}

/// Returns `(tier_a, tier_b, tier_c)` descriptor counts across [`SETTING_DESCRIPTORS`].
#[must_use]
pub fn tier_counts() -> (usize, usize, usize) {
    let mut a = 0;
    let mut b = 0;
    let mut c = 0;
    for desc in SETTING_DESCRIPTORS {
        match desc.tier {
            SettingSupportTier::WiredAndTested => a += 1,
            SettingSupportTier::PlannedUnwired => b += 1,
            SettingSupportTier::IgnoredPureCpu => c += 1,
        }
    }
    (a, b, c)
}

/// Filters descriptors for the Settings Editor respecting the 3-tier honesty gate.
///
/// - When `query` is empty/whitespace, only [`SettingSupportTier::WiredAndTested`] descriptors
///   are returned (Tier B/C remain hidden during browsing).
/// - When `query` is non-empty, exact or substring matches across Tier B are included with
///   their `PlannedUnwired` tier intact so the UI renders a read-only `Planned` badge instead
///   of an interactive control.
#[must_use]
pub fn search_descriptors(query: &str, include_ignored: bool) -> Vec<&'static SettingDescriptor> {
    let trimmed = query.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return SETTING_DESCRIPTORS
            .iter()
            .filter(|d| d.tier == SettingSupportTier::WiredAndTested)
            .collect();
    }
    SETTING_DESCRIPTORS
        .iter()
        .filter(|d| {
            let tier_allowed = match d.tier {
                SettingSupportTier::WiredAndTested => true,
                SettingSupportTier::PlannedUnwired => {
                    d.key.to_ascii_lowercase().contains(&trimmed)
                }
                SettingSupportTier::IgnoredPureCpu => {
                    include_ignored && d.key.to_ascii_lowercase().contains(&trimmed)
                }
            };
            if !tier_allowed {
                return false;
            }
            d.key.to_ascii_lowercase().contains(&trimmed)
                || d.title.to_ascii_lowercase().contains(&trimmed)
                || d.description.to_ascii_lowercase().contains(&trimmed)
                || d.category.to_ascii_lowercase().contains(&trimmed)
                || d.tags.iter().any(|t| t.to_ascii_lowercase().contains(&trimmed))
        })
        .collect()
}

/// Merges built-in [`SETTING_DESCRIPTORS`] with dynamic `.vsix` `contributes.configuration`
/// schemas. Extension-contributed keys default to [`SettingSupportTier::PlannedUnwired`] so
/// declarative extensions never spawn fake controls, while built-in descriptors always win on
/// key collisions.
#[must_use]
pub fn merge_extension_configs(
    extensions: &[ExtensionConfigSchema],
) -> Vec<MergedSettingDescriptor> {
    let mut out: Vec<MergedSettingDescriptor> = SETTING_DESCRIPTORS
        .iter()
        .map(|d| MergedSettingDescriptor {
            key: d.key.to_owned(),
            category: d.category.to_owned(),
            title: d.title.to_owned(),
            description: d.description.to_owned(),
            tier: d.tier,
            scope: d.scope,
            default_json: d.default_json.to_owned(),
            source_extension: None,
            tags: d.tags.iter().map(|t| (*t).to_owned()).collect(),
        })
        .collect();

    for ext in extensions {
        for prop in &ext.properties {
            if out.iter().any(|existing| existing.key == prop.key) {
                continue;
            }
            let scope = match prop.scope.as_deref() {
                Some("application") | Some("machine") => SettingScope::Application,
                Some("window") => SettingScope::Window,
                Some("language-overridable") => SettingScope::LanguageOverridable,
                _ => SettingScope::UserOrWorkspace,
            };
            let default_json = prop
                .default
                .as_ref()
                .and_then(|v| serde_json::to_string(v).ok())
                .unwrap_or_else(|| "null".to_owned());
            let title = prop
                .key
                .rsplit('.')
                .next()
                .unwrap_or(&prop.key)
                .to_owned();
            out.push(MergedSettingDescriptor {
                key: prop.key.clone(),
                category: ext.title.clone(),
                title,
                description: prop.description.clone(),
                tier: SettingSupportTier::PlannedUnwired,
                scope,
                default_json,
                source_extension: Some(ext.extension_id.clone()),
                tags: prop.tags.clone(),
            });
        }
    }

    out
}
