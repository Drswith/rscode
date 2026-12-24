//! Canonical VS Code keymap, `when`-context evaluator, two-key chord state machine,
//! and `keybindings.json` JSONC override loader.

use bitflags::bitflags;
use rscode_theme::strip_jsonc;
use serde::Deserialize;
use thiserror::Error;

use crate::commands::{CommandId, CommandRegistry};

/// Target operating system keyboard convention (`Cmd` on macOS vs `Ctrl` on Windows/Linux).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    /// Apple macOS (`Cmd` primary modifier, `Option` = `ALT`).
    MacOs,
    /// Windows and Linux (`Ctrl` primary modifier, `Alt` = `ALT`).
    WindowsLinux,
}

impl Platform {
    /// Returns the compile-time host platform.
    #[must_use]
    pub const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::WindowsLinux
        }
    }
}

bitflags! {
    /// Active UI focus and visibility flags evaluated by VS Code `when` clauses.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct WhenContext: u32 {
        /// `editorTextFocus`
        const EDITOR_FOCUS      = 1 << 0;
        /// `terminalFocus`
        const TERMINAL_FOCUS    = 1 << 1;
        /// `explorerFocus` / `filesExplorerFocus`
        const EXPLORER_FOCUS    = 1 << 2;
        /// `inQuickOpen`
        const QUICK_INPUT_OPEN  = 1 << 3;
        /// `findWidgetVisible`
        const FIND_WIDGET_OPEN  = 1 << 4;
        /// `sideBarVisible`
        const SIDEBAR_VISIBLE   = 1 << 5;
        /// `panelVisible`
        const PANEL_VISIBLE     = 1 << 6;
        /// `hasMultiCursor`
        const HAS_MULTI_CURSOR  = 1 << 7;
        /// `suggestWidgetVisible` (V1.1 M4)
        const COMPLETION_OPEN   = 1 << 8;
        /// `inDiffEditor` (V1.2 M5)
        const DIFF_EDITOR_FOCUS = 1 << 9;
        /// `codeActionMenuVisible` (V1.3 M6)
        const CODE_ACTION_OPEN  = 1 << 10;
        /// `inDebugMode` (V1.5 M8)
        const DEBUG_IN_PROGRESS = 1 << 11;
        /// `editorHasSelection` (V2.1 M10)
        const EDITOR_HAS_SELECTION = 1 << 12;
    }
}

impl WhenContext {
    /// Looks up a single named VS Code `when` variable against active flags.
    #[must_use]
    pub fn flag_by_name(self, ident: &str) -> Option<bool> {
        let flag = match ident {
            "true" => return Some(true),
            "false" => return Some(false),
            "editorTextFocus" | "editorFocus" => Self::EDITOR_FOCUS,
            "terminalFocus" => Self::TERMINAL_FOCUS,
            "explorerFocus" | "filesExplorerFocus" => Self::EXPLORER_FOCUS,
            "inQuickOpen" => Self::QUICK_INPUT_OPEN,
            "findWidgetVisible" => Self::FIND_WIDGET_OPEN,
            "sideBarVisible" => Self::SIDEBAR_VISIBLE,
            "panelVisible" => Self::PANEL_VISIBLE,
            "hasMultiCursor" => Self::HAS_MULTI_CURSOR,
            "suggestWidgetVisible" => Self::COMPLETION_OPEN,
            "inDiffEditor" => Self::DIFF_EDITOR_FOCUS,
            "codeActionMenuVisible" => Self::CODE_ACTION_OPEN,
            "inDebugMode" => Self::DEBUG_IN_PROGRESS,
            "editorHasSelection" => Self::EDITOR_HAS_SELECTION,
            _ => return None,
        };
        Some(self.contains(flag))
    }
}

/// Parsed boolean `when` predicate (`!`, `&&`, `||`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhenExpr {
    /// Unconditional binding.
    Always,
    /// Single context flag check.
    Var(WhenContext),
    /// Logical negation (`!expr`).
    Not(Box<Self>),
    /// Logical conjunction (`a && b`).
    And(Vec<Self>),
    /// Logical disjunction (`a || b`).
    Or(Vec<Self>),
}

impl WhenExpr {
    /// Parses a VS Code boolean `when` expression such as `"editorTextFocus && !inQuickOpen"`.
    pub fn parse(raw: &str) -> Result<Self, KeymapError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "true" {
            return Ok(Self::Always);
        }
        let or_parts: Vec<&str> = trimmed.split("||").collect();
        if or_parts.len() > 1 {
            let mut branches = Vec::with_capacity(or_parts.len());
            for part in or_parts {
                branches.push(Self::parse_and(part)?);
            }
            return Ok(Self::Or(branches));
        }
        Self::parse_and(trimmed)
    }

    fn parse_and(raw: &str) -> Result<Self, KeymapError> {
        let and_parts: Vec<&str> = raw.split("&&").collect();
        if and_parts.len() > 1 {
            let mut terms = Vec::with_capacity(and_parts.len());
            for part in and_parts {
                terms.push(Self::parse_atom(part)?);
            }
            return Ok(Self::And(terms));
        }
        Self::parse_atom(raw)
    }

    fn parse_atom(raw: &str) -> Result<Self, KeymapError> {
        let s = raw.trim();
        if let Some(rest) = s.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::parse_atom(rest)?)));
        }
        let flag = match s {
            "true" => return Ok(Self::Always),
            "false" => return Ok(Self::Not(Box::new(Self::Always))),
            "editorTextFocus" | "editorFocus" => WhenContext::EDITOR_FOCUS,
            "terminalFocus" => WhenContext::TERMINAL_FOCUS,
            "explorerFocus" | "filesExplorerFocus" => WhenContext::EXPLORER_FOCUS,
            "inQuickOpen" => WhenContext::QUICK_INPUT_OPEN,
            "findWidgetVisible" => WhenContext::FIND_WIDGET_OPEN,
            "sideBarVisible" => WhenContext::SIDEBAR_VISIBLE,
            "panelVisible" => WhenContext::PANEL_VISIBLE,
            "hasMultiCursor" => WhenContext::HAS_MULTI_CURSOR,
            "suggestWidgetVisible" => WhenContext::COMPLETION_OPEN,
            "inDiffEditor" => WhenContext::DIFF_EDITOR_FOCUS,
            "codeActionMenuVisible" => WhenContext::CODE_ACTION_OPEN,
            "inDebugMode" => WhenContext::DEBUG_IN_PROGRESS,
            "editorHasSelection" => WhenContext::EDITOR_HAS_SELECTION,
            other => return Err(KeymapError::UnknownWhenVariable(other.to_owned())),
        };
        Ok(Self::Var(flag))
    }

    /// Evaluates this predicate against `ctx`.
    #[must_use]
    pub fn matches(&self, ctx: WhenContext) -> bool {
        match self {
            Self::Always => true,
            Self::Var(flag) => ctx.contains(*flag),
            Self::Not(inner) => !inner.matches(ctx),
            Self::And(items) => items.iter().all(|e| e.matches(ctx)),
            Self::Or(items) => items.iter().any(|e| e.matches(ctx)),
        }
    }
}

bitflags! {
    /// Modifier keys held during a key stroke.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct KeyMods: u8 {
        /// macOS Command (`⌘`).
        const CMD   = 1 << 0;
        /// Control (`⌃` / `Ctrl`).
        const CTRL  = 1 << 1;
        /// Option / Alt (`⌥` / `Alt`).
        const ALT   = 1 << 2;
        /// Shift (`⇧` / `Shift`).
        const SHIFT = 1 << 3;
    }
}

impl KeyMods {
    /// Primary platform command modifier (`CMD` on macOS, `CTRL` on Windows/Linux).
    #[must_use]
    pub const fn primary(platform: Platform) -> Self {
        match platform {
            Platform::MacOs => Self::CMD,
            Platform::WindowsLinux => Self::CTRL,
        }
    }
}

/// Logical non-modifier key token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyToken {
    /// Lowercase ASCII / Unicode character key (such as `'p'`, `'\'`, `'/'`, `','`, `` '`' ``).
    Char(char),
    /// Function key `F1`..=`F12`.
    F(u8),
    /// Enter / Return.
    Enter,
    /// Escape.
    Escape,
    /// Tab.
    Tab,
    /// Space.
    Space,
    /// Backspace.
    Backspace,
    /// Forward Delete.
    Delete,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// PageUp.
    PageUp,
    /// PageDown.
    PageDown,
}

/// Single key press (modifiers + base key token).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyStroke {
    /// Active modifier flags.
    pub mods: KeyMods,
    /// Base key token.
    pub key: KeyToken,
}

impl KeyStroke {
    /// Constructs a new `KeyStroke`.
    #[must_use]
    pub const fn new(mods: KeyMods, key: KeyToken) -> Self {
        Self { mods, key }
    }

    /// Parses a single VS Code key stroke string (e.g. `"cmd+shift+p"`, `"ctrl+`"`, `"alt+up"`, `"mod+b"`).
    pub fn parse_for_platform(raw: &str, platform: Platform) -> Result<Self, KeymapError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(KeymapError::InvalidKeyChord(raw.to_owned()));
        }

        // Support `+` (VS Code standard) as delimiter while handling literal `+` key.
        let mut mods = KeyMods::empty();
        let parts: Vec<&str> = trimmed.split('+').collect();
        for &mod_part in &parts[..parts.len() - 1] {
            match mod_part.trim().to_ascii_lowercase().as_str() {
                "cmd" | "command" | "meta" => mods |= KeyMods::CMD,
                "ctrl" | "control" => mods |= KeyMods::CTRL,
                "alt" | "opt" | "option" => mods |= KeyMods::ALT,
                "shift" => mods |= KeyMods::SHIFT,
                "mod" | "cmdorctrl" => mods |= KeyMods::primary(platform),
                _ => return Err(KeymapError::InvalidKeyChord(raw.to_owned())),
            }
        }

        let key_raw = parts[parts.len() - 1].trim().to_ascii_lowercase();
        let key = match key_raw.as_str() {
            "enter" | "return" => KeyToken::Enter,
            "esc" | "escape" => KeyToken::Escape,
            "tab" => KeyToken::Tab,
            "space" => KeyToken::Space,
            "backspace" => KeyToken::Backspace,
            "delete" | "del" => KeyToken::Delete,
            "up" | "up_arrow" => KeyToken::Up,
            "down" | "down_arrow" => KeyToken::Down,
            "left" | "left_arrow" => KeyToken::Left,
            "right" | "right_arrow" => KeyToken::Right,
            "home" => KeyToken::Home,
            "end" => KeyToken::End,
            "pageup" => KeyToken::PageUp,
            "pagedown" => KeyToken::PageDown,
            "backslash" => KeyToken::Char('\\'),
            "slash" => KeyToken::Char('/'),
            "comma" => KeyToken::Char(','),
            "backquote" | "backtick" => KeyToken::Char('`'),
            s if s.starts_with('f') && s.len() <= 3 => {
                if let Ok(n) = s[1..].parse::<u8>()
                    && (1..=12).contains(&n)
                {
                    KeyToken::F(n)
                } else if s.chars().count() == 1 {
                    KeyToken::Char('f')
                } else {
                    return Err(KeymapError::InvalidKeyChord(raw.to_owned()));
                }
            }
            s if s.chars().count() == 1 => KeyToken::Char(s.chars().next().unwrap_or('\0')),
            _ => return Err(KeymapError::InvalidKeyChord(raw.to_owned())),
        };

        Ok(Self { mods, key })
    }

    /// Formats this stroke in VS Code status/palette display notation (e.g. `"Cmd+K"` or `"Ctrl+Shift+P"`).
    #[must_use]
    pub fn display_vscode(self) -> String {
        let mut pieces: Vec<String> = Vec::new();
        if self.mods.contains(KeyMods::CTRL) {
            pieces.push("Ctrl".to_owned());
        }
        if self.mods.contains(KeyMods::ALT) {
            pieces.push("Alt".to_owned());
        }
        if self.mods.contains(KeyMods::SHIFT) {
            pieces.push("Shift".to_owned());
        }
        if self.mods.contains(KeyMods::CMD) {
            pieces.push("Cmd".to_owned());
        }
        let key_str = match self.key {
            KeyToken::Char(c) => c.to_ascii_uppercase().to_string(),
            KeyToken::F(n) => format!("F{n}"),
            KeyToken::Enter => "Enter".to_owned(),
            KeyToken::Escape => "Escape".to_owned(),
            KeyToken::Tab => "Tab".to_owned(),
            KeyToken::Space => "Space".to_owned(),
            KeyToken::Backspace => "Backspace".to_owned(),
            KeyToken::Delete => "Delete".to_owned(),
            KeyToken::Up => "Up".to_owned(),
            KeyToken::Down => "Down".to_owned(),
            KeyToken::Left => "Left".to_owned(),
            KeyToken::Right => "Right".to_owned(),
            KeyToken::Home => "Home".to_owned(),
            KeyToken::End => "End".to_owned(),
            KeyToken::PageUp => "PageUp".to_owned(),
            KeyToken::PageDown => "PageDown".to_owned(),
        };
        pieces.push(key_str);
        pieces.join("+")
    }
}

/// Single-key shortcut or VS Code two-step key chord (such as `Cmd+K Cmd+T` or `Cmd+K Z`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyChord {
    /// Immediate single-stroke shortcut.
    Single(KeyStroke),
    /// Two-stroke chord (`first` followed by `second`).
    TwoStep(KeyStroke, KeyStroke),
}

impl KeyChord {
    /// Parses a VS Code `"key"` specification containing 1 or 2 whitespace-separated strokes.
    pub fn parse_for_platform(raw: &str, platform: Platform) -> Result<Self, KeymapError> {
        let parts: Vec<&str> = raw.split_whitespace().collect();
        match parts.as_slice() {
            [first] => Ok(Self::Single(KeyStroke::parse_for_platform(first, platform)?)),
            [first, second] => Ok(Self::TwoStep(
                KeyStroke::parse_for_platform(first, platform)?,
                KeyStroke::parse_for_platform(second, platform)?,
            )),
            _ => Err(KeymapError::InvalidKeyChord(raw.to_owned())),
        }
    }

    /// Formats the full chord for Command Palette keybinding hints.
    #[must_use]
    pub fn display_vscode(self) -> String {
        match self {
            Self::Single(s) => s.display_vscode(),
            Self::TwoStep(a, b) => format!("{} {}", a.display_vscode(), b.display_vscode()),
        }
    }

    /// Formats the full chord using the display convention for `platform`.
    #[must_use]
    pub fn display_for_platform(self, platform: Platform) -> String {
        let map_stroke = |s: KeyStroke| {
            let mut mods = s.mods;
            if platform == Platform::WindowsLinux && mods.contains(KeyMods::CMD) {
                mods.remove(KeyMods::CMD);
                mods.insert(KeyMods::CTRL);
            }
            KeyStroke::new(mods, s.key).display_vscode()
        };
        match self {
            Self::Single(s) => map_stroke(s),
            Self::TwoStep(a, b) => format!("{} {}", map_stroke(a), map_stroke(b)),
        }
    }
}

/// One resolved binding rule inside the active keymap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingRule {
    /// Trigger key chord.
    pub chord: KeyChord,
    /// Dispatched command identifier.
    pub command: CommandId,
    /// Context guard (`WhenExpr::Always` when unrestricted).
    pub when: WhenExpr,
}

/// Errors produced when parsing `keybindings.json` or `when` expressions.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeymapError {
    /// Malformed key or chord syntax.
    #[error("invalid key chord specification: {0}")]
    InvalidKeyChord(String),
    /// Unrecognized variable in a `when` clause.
    #[error("unknown when-context variable: {0}")]
    UnknownWhenVariable(String),
    /// Unknown command identifier not registered in `CommandRegistry`.
    #[error("unknown command identifier: {0}")]
    UnknownCommand(String),
    /// Invalid JSON/JSONC structure in `keybindings.json`.
    #[error("invalid keybindings JSONC: {0}")]
    InvalidJson(String),
}

/// Result of feeding one `KeyStroke` into `KeychordMachine`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChordOutcome {
    /// Key stroke matched neither a command nor a chord prefix.
    Unmatched,
    /// First stroke of a two-key chord matched; waiting for the second stroke.
    PendingSecondKey {
        /// Human-readable prefix label for Status Bar display (e.g. `"Cmd+K"`).
        prefix_display: String,
    },
    /// Pending two-key chord was explicitly canceled with `Escape`.
    CanceledPending,
    /// Matched a single or two-key binding and resolved its `CommandId`.
    Matched(CommandId),
}

#[derive(Deserialize)]
struct RawKeybindingEntry {
    key: String,
    command: String,
    #[serde(default)]
    when: Option<String>,
}

/// Stateful VS Code keymap and two-key chord dispatcher.
#[derive(Clone, Debug)]
pub struct KeychordMachine {
    platform: Platform,
    rules: Vec<KeybindingRule>,
    pending_prefix: Option<KeyStroke>,
}

impl KeychordMachine {
    /// Builds the canonical VS Code default keymap for `platform` (zero JetBrains bindings).
    #[must_use]
    pub fn vscode_defaults(platform: Platform) -> Self {
        let mut machine = Self {
            platform,
            rules: Vec::new(),
            pending_prefix: None,
        };
        let defaults: &[(&str, CommandId, &str)] = &[
            // Workbench & Navigation
            ("mod+shift+p", CommandId::SHOW_COMMANDS, ""),
            ("f1", CommandId::SHOW_COMMANDS, ""),
            ("mod+p", CommandId::QUICK_OPEN, ""),
            ("mod+b", CommandId::TOGGLE_SIDEBAR, ""),
            ("mod+alt+b", CommandId::TOGGLE_AUXILIARY_BAR, ""),
            ("mod+j", CommandId::TOGGLE_PANEL, ""),
            ("ctrl+`", CommandId::TOGGLE_TERMINAL, ""),
            ("mod+shift+e", CommandId::VIEW_EXPLORER, ""),
            ("mod+shift+f", CommandId::VIEW_SEARCH, ""),
            ("mod+shift+h", CommandId::REPLACE_IN_FILES, ""),
            ("ctrl+shift+`", CommandId::TERMINAL_NEW, ""),
            ("ctrl+shift+g", CommandId::VIEW_SCM, ""),
            ("mod+shift+x", CommandId::VIEW_EXTENSIONS, ""),
            ("mod+shift+d", CommandId::VIEW_DEBUG, ""),
            ("f5", CommandId::DEBUG_START_CONTINUE, ""),
            ("f10", CommandId::DEBUG_STEP_OVER, "inDebugMode"),
            ("f11", CommandId::DEBUG_STEP_INTO, "inDebugMode"),
            ("shift+f11", CommandId::DEBUG_STEP_OUT, "inDebugMode"),
            ("shift+f5", CommandId::DEBUG_STOP, "inDebugMode"),
            ("f9", CommandId::TOGGLE_BREAKPOINT, "editorTextFocus"),
            ("mod+shift+v", CommandId::PREVIEW_MARKDOWN, ""),
            ("mod+\\", CommandId::SPLIT_EDITOR, ""),
            ("mod+w", CommandId::CLOSE_ACTIVE_EDITOR, "!terminalFocus"),
            ("ctrl+g", CommandId::GOTO_LINE, ""),
            ("mod+,", CommandId::OPEN_SETTINGS, ""),
            ("mod+s", CommandId::SAVE, ""),
            ("mod+f", CommandId::FIND_IN_FILE, "editorTextFocus"),
            // Editor muscle-memory differentiators (strictly VS Code, never JetBrains!)
            ("mod+z", CommandId::UNDO, "editorTextFocus"),
            ("ctrl+y", CommandId::REDO, "editorTextFocus"),
            ("mod+shift+z", CommandId::REDO, "editorTextFocus"),
            ("mod+a", CommandId::SELECT_ALL, "editorTextFocus"),
            ("mod+h", CommandId::REPLACE_IN_FILE, "editorTextFocus"),
            (
                "f3",
                CommandId::FIND_NEXT,
                "editorTextFocus || findWidgetVisible",
            ),
            (
                "shift+f3",
                CommandId::FIND_PREV,
                "editorTextFocus || findWidgetVisible",
            ),
            ("mod+d", CommandId::ADD_NEXT_FIND_MATCH, "editorTextFocus"),
            ("alt+up", CommandId::MOVE_LINES_UP, "editorTextFocus"),
            ("alt+down", CommandId::MOVE_LINES_DOWN, "editorTextFocus"),
            ("mod+/", CommandId::COMMENT_LINE, "editorTextFocus"),
            ("f12", CommandId::REVEAL_DEFINITION, "editorTextFocus"),
            ("shift+f12", CommandId::FIND_REFERENCES, "editorTextFocus"),
            ("f2", CommandId::RENAME_SYMBOL, "editorTextFocus"),
            ("ctrl+space", CommandId::TRIGGER_SUGGEST, "editorTextFocus"),
            ("shift+alt+f", CommandId::FORMAT_DOCUMENT, "editorTextFocus"),
            ("mod+.", CommandId::QUICK_FIX, "editorTextFocus"),
            ("mod+t", CommandId::GOTO_WORKSPACE_SYMBOL, ""),
            ("mod+shift+b", CommandId::RUN_BUILD_TASK, ""),
            ("mod+shift+m", CommandId::VIEW_PROBLEMS, ""),
            ("f7", CommandId::DIFF_NEXT_CHANGE, "inDiffEditor"),
            ("shift+f7", CommandId::DIFF_PREV_CHANGE, "inDiffEditor"),
            (
                "mod+enter",
                CommandId::GIT_COMMIT,
                "!editorTextFocus && !terminalFocus && !inQuickOpen",
            ),
            // Two-step chords (`Cmd/Ctrl+K ...`)
            ("mod+k mod+s", CommandId::OPEN_GLOBAL_KEYBINDINGS, ""),
            ("mod+k mod+t", CommandId::SELECT_THEME, ""),
            ("mod+k z", CommandId::TOGGLE_ZEN_MODE, ""),
            ("mod+k v", CommandId::PREVIEW_MARKDOWN_SIDE, ""),
            ("mod+k w", CommandId::CLOSE_EDITOR_GROUP, ""),
            ("mod+k u", CommandId::CLOSE_SAVED_EDITORS, ""),
            (
                "mod+k mod+i",
                CommandId::SHOW_HOVER,
                "editorTextFocus",
            ),
        ];

        for &(chord_str, command, when_str) in defaults {
            let chord = KeyChord::parse_for_platform(chord_str, platform)
                .expect("built-in VS Code default chord must parse");
            let when = WhenExpr::parse(when_str).expect("built-in when clause must parse");
            machine.rules.push(KeybindingRule {
                chord,
                command,
                when,
            });
        }

        // macOS-specific bindings that would collide with Ctrl+G (GOTO_LINE) on Windows/Linux.
        if platform == Platform::MacOs {
            let macos_extras: &[(&str, CommandId, &str)] = &[
                ("mod+alt+f", CommandId::REPLACE_IN_FILE, "editorTextFocus"),
                (
                    "cmd+g",
                    CommandId::FIND_NEXT,
                    "editorTextFocus || findWidgetVisible",
                ),
                (
                    "cmd+shift+g",
                    CommandId::FIND_PREV,
                    "editorTextFocus || findWidgetVisible",
                ),
                ("ctrl+-", CommandId::NAVIGATE_BACK, ""),
                ("ctrl+shift+-", CommandId::NAVIGATE_FORWARD, ""),
            ];
            for &(chord_str, command, when_str) in macos_extras {
                let chord = KeyChord::parse_for_platform(chord_str, platform)
                    .expect("built-in macOS VS Code chord must parse");
                let when = WhenExpr::parse(when_str).expect("built-in when clause must parse");
                machine.rules.push(KeybindingRule {
                    chord,
                    command,
                    when,
                });
            }
        } else {
            let winlinux_extras: &[(&str, CommandId, &str)] = &[
                ("alt+left", CommandId::NAVIGATE_BACK, ""),
                ("alt+right", CommandId::NAVIGATE_FORWARD, ""),
            ];
            for &(chord_str, command, when_str) in winlinux_extras {
                let chord = KeyChord::parse_for_platform(chord_str, platform)
                    .expect("built-in Windows/Linux VS Code chord must parse");
                let when = WhenExpr::parse(when_str).expect("built-in when clause must parse");
                machine.rules.push(KeybindingRule {
                    chord,
                    command,
                    when,
                });
            }
        }
        machine
    }

    /// Returns the target platform convention of this keymap.
    #[must_use]
    pub const fn platform(&self) -> Platform {
        self.platform
    }

    /// Returns the currently pending first chord stroke, if awaiting a second key.
    #[must_use]
    pub const fn pending_prefix(&self) -> Option<KeyStroke> {
        self.pending_prefix
    }

    /// Resets any pending two-key chord state.
    pub fn clear_pending(&mut self) {
        self.pending_prefix = None;
    }

    /// Returns all active rules in precedence order (later rules override earlier rules).
    #[must_use]
    pub fn rules(&self) -> &[KeybindingRule] {
        &self.rules
    }

    /// Returns the highest-precedence shortcut display text bound to `command`.
    #[must_use]
    pub fn display_binding_for(&self, command: CommandId) -> Option<String> {
        self.rules
            .iter()
            .rev()
            .find(|r| r.command == command)
            .map(|r| r.chord.display_vscode())
    }

    /// Returns the highest-precedence [`KeyChord`] bound to `command` whose `when` clause matches
    /// `when_ctx`.
    #[must_use]
    pub fn chord_for(&self, command: CommandId, when_ctx: WhenContext) -> Option<KeyChord> {
        self.rules
            .iter()
            .rev()
            .find(|r| r.command == command && r.when.matches(when_ctx))
            .map(|r| r.chord)
    }

    /// Returns the highest-precedence shortcut display label bound to `command` under `when_ctx`
    /// (falling back to the latest global rule when no context-specific rule matches).
    #[must_use]
    pub fn shortcut_label_for(
        &self,
        command: CommandId,
        when_ctx: WhenContext,
        platform: Platform,
    ) -> Option<String> {
        let chord = self.chord_for(command, when_ctx).or_else(|| {
            self.rules
                .iter()
                .rev()
                .find(|r| r.command == command)
                .map(|r| r.chord)
        })?;
        Some(chord.display_for_platform(platform))
    }

    /// Returns every distinct `KeyStroke` that can start or complete a rule in this keymap.
    #[must_use]
    pub fn candidate_strokes(&self) -> Vec<KeyStroke> {
        let mut out = Vec::new();
        for rule in &self.rules {
            match rule.chord {
                KeyChord::Single(s) => {
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
                KeyChord::TwoStep(a, b) => {
                    if !out.contains(&a) {
                        out.push(a);
                    }
                    if !out.contains(&b) {
                        out.push(b);
                    }
                }
            }
        }
        out
    }

    /// Applies user overrides from a VS Code-compatible `keybindings.json` (JSONC) document.
    ///
    /// Entries whose `"command"` starts with `'-'` remove matching prior bindings, matching
    /// VS Code's exact unbinding semantics; new bindings append at the end and take precedence.
    pub fn apply_keybindings_jsonc(
        &mut self,
        jsonc: &str,
        registry: &CommandRegistry,
    ) -> Result<(), KeymapError> {
        let stripped = strip_jsonc(jsonc);
        let entries: Vec<RawKeybindingEntry> = serde_json::from_str(&stripped)
            .map_err(|e| KeymapError::InvalidJson(e.to_string()))?;

        for entry in entries {
            let chord = KeyChord::parse_for_platform(&entry.key, self.platform)?;
            if let Some(removed_raw) = entry.command.strip_prefix('-') {
                let target_cmd = registry
                    .resolve_id(removed_raw)
                    .ok_or_else(|| KeymapError::UnknownCommand(removed_raw.to_owned()))?;
                self.rules
                    .retain(|rule| !(rule.chord == chord && rule.command == target_cmd));
            } else {
                let cmd = registry
                    .resolve_id(&entry.command)
                    .ok_or(KeymapError::UnknownCommand(entry.command))?;
                let when = match entry.when.as_deref() {
                    Some(w) => WhenExpr::parse(w)?,
                    None => WhenExpr::Always,
                };
                self.rules.push(KeybindingRule {
                    chord,
                    command: cmd,
                    when,
                });
            }
        }
        Ok(())
    }

    /// Feeds a single key stroke under active `ctx`, advancing two-key chord state if applicable.
    pub fn dispatch(&mut self, stroke: KeyStroke, ctx: WhenContext) -> ChordOutcome {
        if let Some(prefix) = self.pending_prefix.take() {
            if stroke.mods.is_empty() && stroke.key == KeyToken::Escape {
                return ChordOutcome::CanceledPending;
            }
            if let Some(rule) = self.rules.iter().rev().find(|rule| {
                rule.chord == KeyChord::TwoStep(prefix, stroke) && rule.when.matches(ctx)
            }) {
                return ChordOutcome::Matched(rule.command);
            }
            return ChordOutcome::Unmatched;
        }

        // Bottom-up precedence: check whether the latest matching rule is a TwoStep prefix or Single stroke.
        for rule in self.rules.iter().rev() {
            if !rule.when.matches(ctx) {
                continue;
            }
            match rule.chord {
                KeyChord::Single(s) if s == stroke => {
                    return ChordOutcome::Matched(rule.command);
                }
                KeyChord::TwoStep(first, _) if first == stroke => {
                    self.pending_prefix = Some(stroke);
                    return ChordOutcome::PendingSecondKey {
                        prefix_display: stroke.display_vscode(),
                    };
                }
                _ => {}
            }
        }

        ChordOutcome::Unmatched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_all_16_core_vscode_shortcuts(platform: Platform, primary: &str) {
        let mut km = KeychordMachine::vscode_defaults(platform);
        let editor_ctx = WhenContext::EDITOR_FOCUS | WhenContext::SIDEBAR_VISIBLE;

        let cases: &[(&str, CommandId)] = &[
            (&format!("{primary}+shift+p"), CommandId::SHOW_COMMANDS),
            ("f1", CommandId::SHOW_COMMANDS),
            (&format!("{primary}+p"), CommandId::QUICK_OPEN),
            (&format!("{primary}+b"), CommandId::TOGGLE_SIDEBAR),
            (&format!("{primary}+j"), CommandId::TOGGLE_PANEL),
            ("ctrl+`", CommandId::TOGGLE_TERMINAL),
            (&format!("{primary}+shift+e"), CommandId::VIEW_EXPLORER),
            (&format!("{primary}+shift+f"), CommandId::VIEW_SEARCH),
            ("ctrl+shift+g", CommandId::VIEW_SCM),
            (&format!("{primary}+shift+x"), CommandId::VIEW_EXTENSIONS),
            (&format!("{primary}+\\"), CommandId::SPLIT_EDITOR),
            (&format!("{primary}+w"), CommandId::CLOSE_ACTIVE_EDITOR),
            (&format!("{primary}+d"), CommandId::ADD_NEXT_FIND_MATCH),
            ("alt+up", CommandId::MOVE_LINES_UP),
            ("alt+down", CommandId::MOVE_LINES_DOWN),
            (&format!("{primary}+/"), CommandId::COMMENT_LINE),
            ("ctrl+g", CommandId::GOTO_LINE),
            (&format!("{primary}+,"), CommandId::OPEN_SETTINGS),
            (&format!("{primary}+s"), CommandId::SAVE),
        ];

        for &(stroke_str, expected_cmd) in cases {
            let stroke = KeyStroke::parse_for_platform(stroke_str, platform).unwrap();
            assert_eq!(
                km.dispatch(stroke, editor_ctx),
                ChordOutcome::Matched(expected_cmd),
                "platform {platform:?} failed on {stroke_str}"
            );
        }

        // Verify two-key chords (`Cmd/Ctrl+K Cmd/Ctrl+S`, `Cmd/Ctrl+K Cmd/Ctrl+T`, `Cmd/Ctrl+K Z`)
        let k_prefix = KeyStroke::parse_for_platform(&format!("{primary}+k"), platform).unwrap();
        let z_key = KeyStroke::parse_for_platform("z", platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(
            km.dispatch(z_key, editor_ctx),
            ChordOutcome::Matched(CommandId::TOGGLE_ZEN_MODE)
        );

        let t_second = KeyStroke::parse_for_platform(&format!("{primary}+t"), platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(
            km.dispatch(t_second, editor_ctx),
            ChordOutcome::Matched(CommandId::SELECT_THEME)
        );

        // Escape cancels pending two-key chord cleanly
        let esc = KeyStroke::parse_for_platform("escape", platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(km.dispatch(esc, editor_ctx), ChordOutcome::CanceledPending);
        assert_eq!(km.pending_prefix(), None);
    }

    #[test]
    fn verifies_all_16_core_shortcuts_on_macos_and_windows_linux() {
        assert_all_16_core_vscode_shortcuts(Platform::MacOs, "cmd");
        assert_all_16_core_vscode_shortcuts(Platform::WindowsLinux, "ctrl");
    }

    #[test]
    fn rejects_jetbrains_conflicting_defaults() {
        let reg = CommandRegistry::with_vscode_defaults();
        // Ensure zero JetBrains duplicate-line / expand-selection / find-action bindings exist.
        assert_eq!(reg.resolve_id("editor.action.copyLinesDownAction"), None);
        assert_eq!(reg.resolve_id("editor.action.smartSelect.expand"), None);

        for (platform, primary) in [
            (Platform::MacOs, "cmd"),
            (Platform::WindowsLinux, "ctrl"),
        ] {
            let mut km = KeychordMachine::vscode_defaults(platform);
            let ctx = WhenContext::EDITOR_FOCUS;

            // Cmd/Ctrl+D MUST be multi-cursor next match, NEVER duplicate line
            let mod_d = KeyStroke::parse_for_platform(&format!("{primary}+d"), platform).unwrap();
            assert_eq!(
                km.dispatch(mod_d, ctx),
                ChordOutcome::Matched(CommandId::ADD_NEXT_FIND_MATCH)
            );

            // Cmd/Ctrl+W MUST close active editor tab (when not in terminal), NEVER expand selection
            let mod_w = KeyStroke::parse_for_platform(&format!("{primary}+w"), platform).unwrap();
            assert_eq!(
                km.dispatch(mod_w, ctx),
                ChordOutcome::Matched(CommandId::CLOSE_ACTIVE_EDITOR)
            );
            // Inside terminal focus, Ctrl+W is NOT hijacked by Close Editor so shell word-erase works!
            assert_eq!(
                km.dispatch(mod_w, WhenContext::TERMINAL_FOCUS),
                ChordOutcome::Unmatched
            );

            // JetBrains Cmd/Ctrl+Shift+A (Find Action) and Shift+Alt+Up must NOT be bound by default
            let mod_shift_a =
                KeyStroke::parse_for_platform(&format!("{primary}+shift+a"), platform).unwrap();
            assert_eq!(km.dispatch(mod_shift_a, ctx), ChordOutcome::Unmatched);
        }
    }

    #[test]
    fn supports_vscode_keybindings_jsonc_overrides_and_unbinding() {
        let reg = CommandRegistry::with_vscode_defaults();
        let mut km = KeychordMachine::vscode_defaults(Platform::MacOs);
        let user_jsonc = r#"[
            // Unbind default Cmd+B sidebar toggle and Cmd+Shift+B build task
            {
                "key": "cmd+b",
                "command": "-workbench.action.toggleSidebarVisibility",
            },
            {
                "key": "cmd+shift+b",
                "command": "-workbench.action.tasks.build",
            },
            /* Rebind sidebar toggle to Cmd+Shift+B when editor has focus */
            {
                "key": "cmd+shift+b",
                "command": "workbench.action.toggleSidebarVisibility",
                "when": "editorTextFocus && !inQuickOpen",
            },
        ]"#;
        km.apply_keybindings_jsonc(user_jsonc, &reg).unwrap();

        let cmd_b = KeyStroke::parse_for_platform("cmd+b", Platform::MacOs).unwrap();
        let cmd_shift_b = KeyStroke::parse_for_platform("cmd+shift+b", Platform::MacOs).unwrap();

        assert_eq!(
            km.dispatch(cmd_b, WhenContext::EDITOR_FOCUS),
            ChordOutcome::Unmatched
        );
        assert_eq!(
            km.dispatch(
                cmd_shift_b,
                WhenContext::EDITOR_FOCUS | WhenContext::QUICK_INPUT_OPEN
            ),
            ChordOutcome::Unmatched
        );
        assert_eq!(
            km.dispatch(cmd_shift_b, WhenContext::EDITOR_FOCUS),
            ChordOutcome::Matched(CommandId::TOGGLE_SIDEBAR)
        );
    }

    #[test]
    fn verifies_m2_editing_find_and_explorer_commands() {
        let reg = CommandRegistry::with_vscode_defaults();
        for raw in [
            "undo",
            "redo",
            "editor.action.startFindReplaceAction",
            "editor.action.nextMatchFindAction",
            "editor.action.previousMatchFindAction",
            "editor.action.selectAll",
            "explorer.newFile",
            "explorer.newFolder",
            "renameFile",
            "moveFileToTrash",
            "copyRelativeFilePath",
        ] {
            assert!(reg.resolve_id(raw).is_some(), "missing M2 command: {raw}");
        }

        let editor = WhenContext::EDITOR_FOCUS;
        let find_open = WhenContext::FIND_WIDGET_OPEN;

        // macOS
        let mut mac = KeychordMachine::vscode_defaults(Platform::MacOs);
        for (chord, expected, ctx) in [
            ("cmd+z", CommandId::UNDO, editor),
            ("cmd+shift+z", CommandId::REDO, editor),
            ("ctrl+y", CommandId::REDO, editor),
            ("cmd+a", CommandId::SELECT_ALL, editor),
            ("cmd+h", CommandId::REPLACE_IN_FILE, editor),
            ("cmd+alt+f", CommandId::REPLACE_IN_FILE, editor),
            ("f3", CommandId::FIND_NEXT, editor),
            ("f3", CommandId::FIND_NEXT, find_open),
            ("cmd+g", CommandId::FIND_NEXT, editor),
            ("cmd+g", CommandId::FIND_NEXT, find_open),
            ("shift+f3", CommandId::FIND_PREV, editor),
            ("cmd+shift+g", CommandId::FIND_PREV, find_open),
            // Ctrl+G remains GOTO_LINE on macOS too!
            ("ctrl+g", CommandId::GOTO_LINE, editor),
        ] {
            let stroke = KeyStroke::parse_for_platform(chord, Platform::MacOs).unwrap();
            assert_eq!(mac.dispatch(stroke, ctx), ChordOutcome::Matched(expected), "macOS {chord}");
        }
        // Without editor or find widget focus, FIND_NEXT must not trigger.
        let f3 = KeyStroke::parse_for_platform("f3", Platform::MacOs).unwrap();
        assert_eq!(mac.dispatch(f3, WhenContext::TERMINAL_FOCUS), ChordOutcome::Unmatched);

        // Windows / Linux
        let mut win = KeychordMachine::vscode_defaults(Platform::WindowsLinux);
        for (chord, expected, ctx) in [
            ("ctrl+z", CommandId::UNDO, editor),
            ("ctrl+shift+z", CommandId::REDO, editor),
            ("ctrl+y", CommandId::REDO, editor),
            ("ctrl+a", CommandId::SELECT_ALL, editor),
            ("ctrl+h", CommandId::REPLACE_IN_FILE, editor),
            ("f3", CommandId::FIND_NEXT, editor),
            ("f3", CommandId::FIND_NEXT, find_open),
            ("shift+f3", CommandId::FIND_PREV, editor),
            ("shift+f3", CommandId::FIND_PREV, find_open),
            // Crucial: Ctrl+G MUST stay GOTO_LINE on Windows/Linux (no collision with FIND_NEXT!).
            ("ctrl+g", CommandId::GOTO_LINE, editor),
        ] {
            let stroke = KeyStroke::parse_for_platform(chord, Platform::WindowsLinux).unwrap();
            assert_eq!(
                win.dispatch(stroke, ctx),
                ChordOutcome::Matched(expected),
                "Windows/Linux {chord}"
            );
        }
    }

    #[test]
    fn verifies_m3_search_replace_and_terminal_commands() {
        let reg = CommandRegistry::with_vscode_defaults();
        for raw in [
            "workbench.action.replaceInFiles",
            "workbench.action.terminal.new",
            "workbench.action.terminal.kill",
            "workbench.action.terminal.clear",
        ] {
            assert!(reg.resolve_id(raw).is_some(), "missing M3 command: {raw}");
        }

        for (platform, primary) in [
            (Platform::MacOs, "cmd"),
            (Platform::WindowsLinux, "ctrl"),
        ] {
            let mut km = KeychordMachine::vscode_defaults(platform);
            let replace_chord =
                KeyStroke::parse_for_platform(&format!("{primary}+shift+h"), platform).unwrap();
            assert_eq!(
                km.dispatch(replace_chord, WhenContext::empty()),
                ChordOutcome::Matched(CommandId::REPLACE_IN_FILES),
                "{platform:?} replaceInFiles"
            );

            let new_term_chord = KeyStroke::parse_for_platform("ctrl+shift+`", platform).unwrap();
            assert_eq!(
                km.dispatch(new_term_chord, WhenContext::empty()),
                ChordOutcome::Matched(CommandId::TERMINAL_NEW),
                "{platform:?} terminal.new"
            );
        }
    }

    #[test]
    fn verifies_m4_lsp_commands_and_keybindings() {
        let reg = CommandRegistry::with_vscode_defaults();
        for raw in [
            "editor.action.triggerSuggest",
            "editor.action.goToReferences",
            "editor.action.showHover",
            "editor.action.formatDocument",
            "workbench.action.navigateBack",
            "workbench.action.navigateForward",
            "workbench.actions.view.problems",
            "editor.action.revealDefinition",
            "editor.action.rename",
        ] {
            assert!(reg.resolve_id(raw).is_some(), "missing M4 command: {raw}");
        }

        let editor = WhenContext::EDITOR_FOCUS;

        for (platform, primary) in [
            (Platform::MacOs, "cmd"),
            (Platform::WindowsLinux, "ctrl"),
        ] {
            let mut km = KeychordMachine::vscode_defaults(platform);
            for (chord, expected, ctx) in [
                ("ctrl+space", CommandId::TRIGGER_SUGGEST, editor),
                ("f12", CommandId::REVEAL_DEFINITION, editor),
                ("shift+f12", CommandId::FIND_REFERENCES, editor),
                ("f2", CommandId::RENAME_SYMBOL, editor),
                ("shift+alt+f", CommandId::FORMAT_DOCUMENT, editor),
                (
                    &format!("{primary}+shift+m"),
                    CommandId::VIEW_PROBLEMS,
                    WhenContext::empty(),
                ),
            ] {
                let stroke = KeyStroke::parse_for_platform(chord, platform).unwrap();
                assert_eq!(
                    km.dispatch(stroke, ctx),
                    ChordOutcome::Matched(expected),
                    "{platform:?} {chord}"
                );
            }

            // Two-key chord: Cmd/Ctrl+K Cmd/Ctrl+I -> SHOW_HOVER
            let k_prefix =
                KeyStroke::parse_for_platform(&format!("{primary}+k"), platform).unwrap();
            let i_second =
                KeyStroke::parse_for_platform(&format!("{primary}+i"), platform).unwrap();
            assert!(matches!(
                km.dispatch(k_prefix, editor),
                ChordOutcome::PendingSecondKey { .. }
            ));
            assert_eq!(
                km.dispatch(i_second, editor),
                ChordOutcome::Matched(CommandId::SHOW_HOVER)
            );

            // Without editor focus, editor-scoped LSP shortcuts do not fire.
            let f12 = KeyStroke::parse_for_platform("f12", platform).unwrap();
            assert_eq!(
                km.dispatch(f12, WhenContext::TERMINAL_FOCUS),
                ChordOutcome::Unmatched
            );
        }

        let mut mac = KeychordMachine::vscode_defaults(Platform::MacOs);
        assert_eq!(
            mac.dispatch(
                KeyStroke::parse_for_platform("ctrl+-", Platform::MacOs).unwrap(),
                WhenContext::empty()
            ),
            ChordOutcome::Matched(CommandId::NAVIGATE_BACK)
        );
        assert_eq!(
            mac.dispatch(
                KeyStroke::parse_for_platform("ctrl+shift+-", Platform::MacOs).unwrap(),
                WhenContext::empty()
            ),
            ChordOutcome::Matched(CommandId::NAVIGATE_FORWARD)
        );

        let mut win = KeychordMachine::vscode_defaults(Platform::WindowsLinux);
        assert_eq!(
            win.dispatch(
                KeyStroke::parse_for_platform("alt+left", Platform::WindowsLinux).unwrap(),
                WhenContext::empty()
            ),
            ChordOutcome::Matched(CommandId::NAVIGATE_BACK)
        );
        assert_eq!(
            win.dispatch(
                KeyStroke::parse_for_platform("alt+right", Platform::WindowsLinux).unwrap(),
                WhenContext::empty()
            ),
            ChordOutcome::Matched(CommandId::NAVIGATE_FORWARD)
        );
    }

    #[test]
    fn verifies_m8_debug_and_markdown_commands_and_keybindings() {
        let reg = CommandRegistry::with_vscode_defaults();
        for raw in [
            "workbench.view.debug",
            "workbench.action.debug.start",
            "workbench.action.debug.stepOver",
            "workbench.action.debug.stepInto",
            "workbench.action.debug.stepOut",
            "workbench.action.debug.stop",
            "editor.debug.action.toggleBreakpoint",
            "markdown.showPreviewToSide",
            "markdown.showPreview",
        ] {
            assert!(reg.resolve_id(raw).is_some(), "missing M8 command: {raw}");
        }

        assert_eq!(
            WhenContext::DEBUG_IN_PROGRESS.flag_by_name("inDebugMode"),
            Some(true)
        );
        assert_eq!(WhenContext::empty().flag_by_name("inDebugMode"), Some(false));

        let debug_ctx = WhenContext::DEBUG_IN_PROGRESS;
        let editor_ctx = WhenContext::EDITOR_FOCUS;

        for (platform, primary) in [
            (Platform::MacOs, "cmd"),
            (Platform::WindowsLinux, "ctrl"),
        ] {
            let mut km = KeychordMachine::vscode_defaults(platform);
            let view_debug = format!("{primary}+shift+d");
            let preview_md = format!("{primary}+shift+v");
            for (chord, expected, ctx) in [
                (view_debug.as_str(), CommandId::VIEW_DEBUG, WhenContext::empty()),
                ("f5", CommandId::DEBUG_START_CONTINUE, WhenContext::empty()),
                ("f10", CommandId::DEBUG_STEP_OVER, debug_ctx),
                ("f11", CommandId::DEBUG_STEP_INTO, debug_ctx),
                ("shift+f11", CommandId::DEBUG_STEP_OUT, debug_ctx),
                ("shift+f5", CommandId::DEBUG_STOP, debug_ctx),
                ("f9", CommandId::TOGGLE_BREAKPOINT, editor_ctx),
                (preview_md.as_str(), CommandId::PREVIEW_MARKDOWN, WhenContext::empty()),
            ] {
                let stroke = KeyStroke::parse_for_platform(chord, platform).unwrap();
                assert_eq!(
                    km.dispatch(stroke, ctx),
                    ChordOutcome::Matched(expected),
                    "{platform:?} {chord}"
                );
            }

            // Stepping & Stop require `inDebugMode`.
            for chord in ["f10", "f11", "shift+f11", "shift+f5"] {
                let stroke = KeyStroke::parse_for_platform(chord, platform).unwrap();
                assert_eq!(
                    km.dispatch(stroke, editor_ctx),
                    ChordOutcome::Unmatched,
                    "{platform:?} {chord} must not fire outside debug mode"
                );
            }

            // F9 requires `editorTextFocus`.
            let f9 = KeyStroke::parse_for_platform("f9", platform).unwrap();
            assert_eq!(km.dispatch(f9, WhenContext::TERMINAL_FOCUS), ChordOutcome::Unmatched);

            // Two-key chord: Cmd/Ctrl+K V -> PREVIEW_MARKDOWN_SIDE
            let k_prefix =
                KeyStroke::parse_for_platform(&format!("{primary}+k"), platform).unwrap();
            let v_second = KeyStroke::parse_for_platform("v", platform).unwrap();
            assert!(matches!(
                km.dispatch(k_prefix, WhenContext::empty()),
                ChordOutcome::PendingSecondKey { .. }
            ));
            assert_eq!(
                km.dispatch(v_second, WhenContext::empty()),
                ChordOutcome::Matched(CommandId::PREVIEW_MARKDOWN_SIDE)
            );

            // Two-key chords: Cmd/Ctrl+K W -> CLOSE_EDITOR_GROUP, Cmd/Ctrl+K U -> CLOSE_SAVED_EDITORS
            for (second_key, expected_cmd) in [
                ("w", CommandId::CLOSE_EDITOR_GROUP),
                ("u", CommandId::CLOSE_SAVED_EDITORS),
            ] {
                let second = KeyStroke::parse_for_platform(second_key, platform).unwrap();
                assert!(matches!(
                    km.dispatch(k_prefix, WhenContext::empty()),
                    ChordOutcome::PendingSecondKey { .. }
                ));
                assert_eq!(
                    km.dispatch(second, WhenContext::empty()),
                    ChordOutcome::Matched(expected_cmd),
                    "{platform:?} {primary}+k {second_key}"
                );
            }
        }
    }

    #[test]
    fn resolves_m10_group_management_commands() {
        let reg = CommandRegistry::with_vscode_defaults();
        for (raw, expected) in [
            ("workbench.action.closeEditorsInGroup", CommandId::CLOSE_EDITOR_GROUP),
            ("workbench.action.closeOtherEditors", CommandId::CLOSE_OTHER_EDITORS),
            ("workbench.action.closeUnmodifiedEditors", CommandId::CLOSE_SAVED_EDITORS),
            ("workbench.action.closeEditorsToTheRight", CommandId::CLOSE_EDITORS_TO_THE_RIGHT),
            ("workbench.action.joinAllGroups", CommandId::JOIN_ALL_GROUPS),
            ("workbench.action.moveEditorToLeftGroup", CommandId::MOVE_EDITOR_LEFT_GROUP),
            ("workbench.action.moveEditorToRightGroup", CommandId::MOVE_EDITOR_RIGHT_GROUP),
            ("workbench.action.splitEditorDown", CommandId::SPLIT_EDITOR_DOWN),
        ] {
            assert_eq!(reg.resolve_id(raw), Some(expected), "missing command {raw}");
        }
    }
}
