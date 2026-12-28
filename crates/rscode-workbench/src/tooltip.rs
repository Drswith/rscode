//! Dynamic-keymap warm Hover Tooltips backed by `cpui 0.4.3` native tooltips (`M10`).
//!
//! Uses the workbench hover delay and a 500 ms warm window within each bar.
//! Shortcut badges are resolved dynamically from
//! [`KeychordMachine`] with zero hardcoded shortcut strings and zero steady-frame heap allocations.

use std::fmt::{self, Display, Write as _};

use cpui::{Key, KeyCode, Mods, Response, Shortcut, Side, Ui};
use rscode_workspace::{CommandId, KeyChord, KeyMods, KeyStroke, KeyToken, KeychordMachine, Platform, WhenContext};

/// Converts an `rscode_workspace::KeyStroke` to a `cpui::Shortcut` for native menu items and `ui.kbd`.
#[must_use]
pub fn key_stroke_to_cpui_shortcut(stroke: KeyStroke) -> Option<Shortcut> {
    let key = match stroke.key {
        KeyToken::Char(ch) => KeyCode::Char(ch),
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
        KeyToken::F(12) => KeyCode::Named(Key::F12),
        KeyToken::F(_) => return None,
    };
    Some(Shortcut {
        mods: Mods {
            cmd: stroke.mods.contains(KeyMods::CMD),
            ctrl: stroke.mods.contains(KeyMods::CTRL),
            alt: stroke.mods.contains(KeyMods::ALT),
            shift: stroke.mods.contains(KeyMods::SHIFT),
        },
        key,
    })
}

/// Resolves the highest-precedence [`KeyChord`] bound to `command` under `when_ctx`, falling back
/// to the latest global rule when no context-specific rule matches (e.g. while hovering toolbar
/// buttons outside editor focus).
#[must_use]
pub fn resolve_command_chord(
    keymap: &KeychordMachine,
    command: CommandId,
    when_ctx: WhenContext,
) -> Option<KeyChord> {
    keymap.chord_for(command, when_ctx).or_else(|| {
        keymap
            .rules()
            .iter()
            .rev()
            .find(|r| r.command == command)
            .map(|r| r.chord)
    })
}

/// Zero-allocation `Display` wrapper formatting any [`KeyChord`] using native platform symbols
/// (`⌘K ⌘S` on macOS, `Ctrl+K Ctrl+S` on Windows/Linux).
#[derive(Clone, Copy, Debug)]
pub struct DisplayChord {
    chord: KeyChord,
    platform: Platform,
}

impl DisplayChord {
    /// Creates a display wrapper for `chord` under `platform`.
    #[must_use]
    pub const fn new(chord: KeyChord, platform: Platform) -> Self {
        Self { chord, platform }
    }
}

impl Display for DisplayChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.chord {
            KeyChord::Single(s) => fmt_stroke(f, s, self.platform),
            KeyChord::TwoStep(a, b) => {
                fmt_stroke(f, a, self.platform)?;
                f.write_char(' ')?;
                fmt_stroke(f, b, self.platform)
            }
        }
    }
}

fn fmt_stroke(f: &mut fmt::Formatter<'_>, stroke: KeyStroke, platform: Platform) -> fmt::Result {
    if platform == Platform::MacOs {
        if stroke.mods.contains(KeyMods::CTRL) {
            f.write_str("⌃")?;
        }
        if stroke.mods.contains(KeyMods::ALT) {
            f.write_str("⌥")?;
        }
        if stroke.mods.contains(KeyMods::SHIFT) {
            f.write_str("⇧")?;
        }
        if stroke.mods.contains(KeyMods::CMD) {
            f.write_str("⌘")?;
        }
    } else {
        if stroke.mods.contains(KeyMods::CMD) {
            f.write_str("Cmd+")?;
        }
        if stroke.mods.contains(KeyMods::CTRL) {
            f.write_str("Ctrl+")?;
        }
        if stroke.mods.contains(KeyMods::ALT) {
            f.write_str("Alt+")?;
        }
        if stroke.mods.contains(KeyMods::SHIFT) {
            f.write_str("Shift+")?;
        }
    }
    match stroke.key {
        KeyToken::Char(c) => f.write_char(c.to_ascii_uppercase()),
        KeyToken::F(n) => write!(f, "F{n}"),
        KeyToken::Enter => f.write_str(if platform == Platform::MacOs { "↩" } else { "Enter" }),
        KeyToken::Escape => f.write_str(if platform == Platform::MacOs { "⎋" } else { "Esc" }),
        KeyToken::Tab => f.write_str(if platform == Platform::MacOs { "⇥" } else { "Tab" }),
        KeyToken::Space => f.write_str("Space"),
        KeyToken::Backspace => f.write_str(if platform == Platform::MacOs { "⌫" } else { "Backspace" }),
        KeyToken::Delete => f.write_str(if platform == Platform::MacOs { "⌦" } else { "Delete" }),
        KeyToken::Up => f.write_str(if platform == Platform::MacOs { "↑" } else { "Up" }),
        KeyToken::Down => f.write_str(if platform == Platform::MacOs { "↓" } else { "Down" }),
        KeyToken::Left => f.write_str(if platform == Platform::MacOs { "←" } else { "Left" }),
        KeyToken::Right => f.write_str(if platform == Platform::MacOs { "→" } else { "Right" }),
        KeyToken::Home => f.write_str(if platform == Platform::MacOs { "↖" } else { "Home" }),
        KeyToken::End => f.write_str(if platform == Platform::MacOs { "↘" } else { "End" }),
        KeyToken::PageUp => f.write_str(if platform == Platform::MacOs { "⇞" } else { "PageUp" }),
        KeyToken::PageDown => f.write_str(if platform == Platform::MacOs { "⇟" } else { "PageDown" }),
    }
}

/// Attaches a warm native hover tooltip with an optional dynamically resolved keybinding badge.
///
/// Zero heap allocations occur while unhovered: `cpui`'s `.children(...)` closure only runs when
/// the tooltip is visible.
pub fn workbench_tooltip(
    ui: &mut Ui<'_>,
    resp: &Response,
    label: &str,
    cmd: Option<CommandId>,
    side: Side,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) {
    workbench_tooltip_owned(ui, resp, label, cmd, side, keymap, when_ctx);
}

/// Attaches a warm native hover tooltip for dynamic/borrowed text (such as a tab's full relative
/// path, a truncated Explorer filename, or an extension status bar tooltip).
///
/// Zero heap allocations occur while unhovered.
pub fn workbench_tooltip_owned(
    ui: &mut Ui<'_>,
    resp: &Response,
    label: impl Display,
    cmd: Option<CommandId>,
    side: Side,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) {
    let chord = cmd.and_then(|c| resolve_command_chord(keymap, c, when_ctx));
    let platform = keymap.platform();
    let shortcut = chord.map(|ch| DisplayChord::new(ch, platform));
    let r = resp.rect();
    // Isolate compact panel toolbar buttons (e.g. terminal `+`, split, kill, max, close) from
    // panel tabs without modifying sibling-owned `layout/panel.rs` or `terminal_panel/tree.rs`.
    let is_panel_action = crate::vsc_ui::tooltip::current_hover_group()
        == Some(crate::vsc_ui::HoverGroup::PanelTabs)
        && (cmd == Some(CommandId::TOGGLE_PANEL)
            || (r.w > 0.0 && r.w <= 30.0 && r.h <= 26.0));
    if is_panel_action {
        let _ = crate::vsc_ui::tooltip::with_hover_group(
            crate::vsc_ui::HoverGroup::PanelActions,
            || crate::vsc_ui::VscHoverTooltip::show_attached(ui, resp, label, shortcut, side),
        );
    } else {
        let _ = crate::vsc_ui::VscHoverTooltip::show_attached(ui, resp, label, shortcut, side);
    }
}

/// Formats a command's active binding into a `String` using the platform convention.
#[must_use]
pub fn format_command_shortcut(
    keymap: &KeychordMachine,
    command: CommandId,
    when_ctx: WhenContext,
) -> Option<String> {
    let chord = resolve_command_chord(keymap, command, when_ctx)?;
    let mut out = String::new();
    let _ = write!(&mut out, "{}", DisplayChord::new(chord, keymap.platform()));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_title_actions_wait_for_the_managed_hover_delay() {
        use crate::WorkbenchApp;
        use cpui_test::{Harness, Setup};
        use std::time::Duration;

        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        app.native_menubar_active = true;
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
        h.settle();
        h.move_to((1205.0, crate::vsc_ui::TITLE_BAR_HEIGHT * 0.5));
        h.advance(Duration::from_millis(750));
        assert!(crate::vsc_ui::active_tooltip_id().is_none());
        h.advance(Duration::from_millis(800));
        assert!(crate::vsc_ui::active_tooltip_id().is_some());
    }

    #[test]
    fn resolves_single_and_two_step_chords_without_hardcoding() {
        let km_mac = KeychordMachine::vscode_defaults(Platform::MacOs);
        let ctx = WhenContext::EDITOR_FOCUS;
        let b = resolve_command_chord(&km_mac, CommandId::TOGGLE_SIDEBAR, ctx).unwrap();
        assert_eq!(DisplayChord::new(b, Platform::MacOs).to_string(), "⌘B");
        assert!(
            key_stroke_to_cpui_shortcut(match b {
                KeyChord::Single(s) => s,
                KeyChord::TwoStep(..) => panic!("expected single stroke"),
            })
            .unwrap()
            .mods
            .cmd
        );

        let theme = resolve_command_chord(&km_mac, CommandId::SELECT_THEME, ctx).unwrap();
        assert_eq!(
            DisplayChord::new(theme, Platform::MacOs).to_string(),
            "⌘K ⌘T"
        );

        let km_win = KeychordMachine::vscode_defaults(Platform::WindowsLinux);
        let b_win = resolve_command_chord(&km_win, CommandId::TOGGLE_SIDEBAR, ctx).unwrap();
        assert_eq!(
            DisplayChord::new(b_win, Platform::WindowsLinux).to_string(),
            "Ctrl+B"
        );
    }
}
