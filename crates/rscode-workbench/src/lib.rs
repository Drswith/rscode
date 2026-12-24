//! Pure-CPU VS Code Workbench shell (`cpui = "=0.4.3"`) and keychord bridge.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use cpui::{App, Color, Key, KeyCode, Mods, Options, Shortcut, Style, Ui};
use cpui_render::Color as RenderColor;
use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_terminal::TerminalSize;
use rscode_theme::{Rgba8, WorkbenchColors};
use rscode_workspace::{
    ChordOutcome, CommandId, CommandRegistry, KeyMods, KeyStroke, KeyToken, KeychordMachine,
    Platform, WhenContext,
};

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

/// Converts an `Rgba8` theme token into a `cpui::Color`.
#[must_use]
pub fn to_cpui_color(c: Rgba8) -> Color {
    Color::hex(c.to_rgb_u32()).alpha(c.alpha_f32())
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

/// Converts an `Rgba8` theme token into a low-level `cpui_render::Color` (`0xAARRGGBB`) for `Frame::cell_*` canvas drawing.
#[must_use]
pub fn to_render_color(c: Rgba8) -> RenderColor {
    to_cpui_color(c)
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
    /// Current active theme palette (`Dark Modern` by default).
    pub colors: WorkbenchColors,
    /// Whether `Dark Modern` (`true`) or `Light Modern` (`false`) is active.
    pub is_dark_theme: bool,
    /// Active Activity Bar viewlet.
    pub activity_view: ActivityView,
    /// Primary Side Bar visibility (`Cmd/Ctrl+B`).
    pub side_bar_visible: bool,
    /// Bottom Panel visibility (`Cmd/Ctrl+J` / `` Ctrl+` ``).
    pub panel_visible: bool,
    /// Zen Mode active flag (`Cmd/Ctrl+K Z`).
    pub zen_mode: bool,
    /// Floating Quick Input / Command Palette open flag (`Cmd/Ctrl+P` / `Cmd/Ctrl+Shift+P`).
    pub quick_input_open: bool,
    /// Quick Input query text.
    pub quick_input_query: String,
    /// Number of horizontal editor splits (`Cmd/Ctrl+\`).
    pub editor_group_count: usize,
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
}

impl Default for WorkbenchApp {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl WorkbenchApp {
    /// Creates a new pure-CPU `WorkbenchApp` with host-platform VS Code defaults.
    #[must_use]
    pub fn new(workspace_paths: Vec<PathBuf>) -> Self {
        Self::with_platform(workspace_paths, Platform::host())
    }

    /// Creates a `WorkbenchApp` targeting a specific `Platform` keymap convention.
    #[must_use]
    pub fn with_platform(workspace_paths: Vec<PathBuf>, platform: Platform) -> Self {
        let commands = CommandRegistry::with_vscode_defaults();
        let keymap = KeychordMachine::vscode_defaults(platform);
        let candidates = keymap
            .candidate_strokes()
            .into_iter()
            .map(|s| (s, to_cpui_shortcut(s)))
            .collect();

        Self {
            workspace_paths,
            commands,
            keymap,
            candidates,
            colors: WorkbenchColors::dark_modern(),
            is_dark_theme: true,
            activity_view: ActivityView::Explorer,
            side_bar_visible: true,
            panel_visible: false,
            zen_mode: false,
            quick_input_open: false,
            quick_input_query: String::new(),
            editor_group_count: 1,
            terminal_size: TerminalSize::default(),
            active_line_ending: LineEnding::Lf,
            active_language: LanguageId::Rust,
            terminal_focused: false,
            pending_chord_banner: None,
            last_command: None,
        }
    }

    /// Builds default window `Options` configured for pure-CPU desktop presentation.
    #[must_use]
    pub fn window_options() -> Options {
        Options::new("rscode").size(1280, 800).min_size(640, 420).centered()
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

    /// Executes a resolved `CommandId` against workbench state.
    pub fn execute_command(&mut self, id: CommandId) {
        self.last_command = Some(id);
        match id {
            CommandId::SHOW_COMMANDS => {
                self.quick_input_open = true;
                self.quick_input_query = ">".to_owned();
            }
            CommandId::QUICK_OPEN => {
                self.quick_input_open = true;
                self.quick_input_query.clear();
            }
            CommandId::GOTO_LINE => {
                self.quick_input_open = true;
                self.quick_input_query = ":".to_owned();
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
                    self.terminal_focused = true;
                } else if !self.terminal_focused {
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
                self.editor_group_count += 1;
            }
            CommandId::CLOSE_ACTIVE_EDITOR => {
                if self.editor_group_count > 1 {
                    self.editor_group_count -= 1;
                }
            }
            CommandId::TOGGLE_ZEN_MODE => {
                self.zen_mode = !self.zen_mode;
            }
            CommandId::SELECT_THEME => {
                self.is_dark_theme = !self.is_dark_theme;
                self.colors = if self.is_dark_theme {
                    WorkbenchColors::dark_modern()
                } else {
                    WorkbenchColors::light_modern()
                };
            }
            _ => {}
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
                self.quick_input_open = false;
                self.quick_input_query.clear();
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
}

impl App for WorkbenchApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll_shortcuts(ui);

        let bg = to_cpui_color(self.colors.editor_bg);
        let chrome_bg = to_cpui_color(self.colors.side_bar_bg);

        ui.container(Style::column().fill().bg(bg)).children(|ui| {
            // M0 Workbench foundation frame (expanded into full 6-zone interactive widgets in M1 DRS-293).
            ui.container(Style::row().w_fill().h(32).px(12).bg(chrome_bg))
                .children(|ui| {
                    ui.text("rscode");
                    if self.quick_input_open {
                        ui.text(format!("Quick Input [{}]", self.quick_input_query));
                    }
                });

            ui.container(Style::row().fill()).children(|ui| {
                if self.side_bar_visible && !self.zen_mode {
                    ui.container(Style::column().w(240).h_fill().p(8).bg(chrome_bg))
                        .children(|ui| {
                            ui.text(format!("SideBar: {:?}", self.activity_view));
                        });
                }

                ui.container(Style::column().fill().p(12)).children(|ui| {
                    ui.text(format!("Editor Groups: {}", self.editor_group_count));
                    if self.panel_visible && !self.zen_mode {
                        ui.container(Style::column().w_fill().h(180).p(8).bg(chrome_bg))
                            .children(|ui| {
                                ui.text(format!("Integrated Terminal Panel ({}x{})", self.terminal_size.cols, self.terminal_size.rows));
                            });
                    }
                });
            });

            if !self.zen_mode {
                ui.container(Style::row().w_fill().h(22).px(10).bg(chrome_bg))
                    .children(|ui| {
                        if let Some(banner) = &self.pending_chord_banner {
                            ui.text(banner.as_str());
                        } else if let Some(cmd) = self.last_command {
                            ui.text(format!("Ready · Last: {}", cmd.0));
                        } else {
                            ui.text("Ready · Pure CPU");
                        }
                    });
            }
        });
    }
}
