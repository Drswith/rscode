//! Core keystroke, chord, platform, source, and error types for the VS Code keymap engine.

use bitflags::bitflags;
use thiserror::Error;

use super::when::WhenExpr;
use crate::commands::CommandId;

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

/// Layer provenance in the 3-layer keymap stack (`System -> Extension -> User`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeybindingSource {
    /// Built-in VS Code default keybinding.
    #[default]
    System,
    /// Contributed by an installed `.vsix` extension (`contributes.keybindings`).
    Extension,
    /// Overridden or added by User `keybindings.json`.
    User,
}

impl KeybindingSource {
    /// Display label rendered in the Keyboard Shortcuts Editor `Source` column.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Extension => "Extension",
            Self::User => "User",
        }
    }
}

/// Declarative keybinding entry supplied by an installed `.vsix` extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionKeybindingSpec {
    /// Extension identifier (e.g. `"publisher.ext-name"`).
    pub extension_id: String,
    /// Command identifier (`"myExt.run"` or built-in ID).
    pub command: String,
    /// Cross-platform key chord string.
    pub key: String,
    /// Optional macOS key chord override.
    pub mac: Option<String>,
    /// Optional Linux key chord override.
    pub linux: Option<String>,
    /// Optional Windows key chord override.
    pub win: Option<String>,
    /// Optional `when` context clause.
    pub when: Option<String>,
}

impl ExtensionKeybindingSpec {
    /// Resolves the effective key chord string for `platform`.
    #[must_use]
    pub fn key_for_platform(&self, platform: Platform) -> &str {
        match platform {
            Platform::MacOs => self.mac.as_deref().unwrap_or(&self.key),
            Platform::WindowsLinux => {
                if cfg!(target_os = "windows") {
                    self.win.as_deref().or(self.linux.as_deref()).unwrap_or(&self.key)
                } else {
                    self.linux.as_deref().or(self.win.as_deref()).unwrap_or(&self.key)
                }
            }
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

    /// Formats this stroke in lowercase VS Code JSONC `"key"` notation (e.g. `"cmd+shift+p"`).
    #[must_use]
    pub fn to_jsonc_spec(self) -> String {
        let mut pieces: Vec<String> = Vec::new();
        if self.mods.contains(KeyMods::CTRL) {
            pieces.push("ctrl".to_owned());
        }
        if self.mods.contains(KeyMods::ALT) {
            pieces.push("alt".to_owned());
        }
        if self.mods.contains(KeyMods::SHIFT) {
            pieces.push("shift".to_owned());
        }
        if self.mods.contains(KeyMods::CMD) {
            pieces.push("cmd".to_owned());
        }
        let key_str = match self.key {
            KeyToken::Char(c) => c.to_ascii_lowercase().to_string(),
            KeyToken::F(n) => format!("f{n}"),
            KeyToken::Enter => "enter".to_owned(),
            KeyToken::Escape => "escape".to_owned(),
            KeyToken::Tab => "tab".to_owned(),
            KeyToken::Space => "space".to_owned(),
            KeyToken::Backspace => "backspace".to_owned(),
            KeyToken::Delete => "delete".to_owned(),
            KeyToken::Up => "up".to_owned(),
            KeyToken::Down => "down".to_owned(),
            KeyToken::Left => "left".to_owned(),
            KeyToken::Right => "right".to_owned(),
            KeyToken::Home => "home".to_owned(),
            KeyToken::End => "end".to_owned(),
            KeyToken::PageUp => "pageup".to_owned(),
            KeyToken::PageDown => "pagedown".to_owned(),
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

    /// Formats the full chord in lowercase VS Code JSONC `"key"` notation.
    #[must_use]
    pub fn to_jsonc_spec(self) -> String {
        match self {
            Self::Single(s) => s.to_jsonc_spec(),
            Self::TwoStep(a, b) => format!("{} {}", a.to_jsonc_spec(), b.to_jsonc_spec()),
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
    /// Original `when` clause text (empty for unconditional rules).
    pub raw_when: String,
    /// Provenance layer (`System`, `Extension`, or `User`).
    pub source: KeybindingSource,
    /// Contributing extension ID when `source == KeybindingSource::Extension`.
    pub extension_id: Option<String>,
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
