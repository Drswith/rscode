//! Unified cross-platform Application Menu Bar (`ADR-0005` Decision D, `DRS-326`).
//!
//! Defines the exact Vanilla `Code - OSS 1.151.1` 8 top-level menus (`File`, `Edit`, `Selection`,
//! `View`, `Go`, `Run`, `Terminal`, `Help`) with live `WhenContext` checked/disabled state,
//! `KeychordMachine` shortcut formatting, `.vsix` `contributes.menus` injection hook, custom
//! Title Bar rendering (`window.menuBarVisibility`), and wire IDs for the macOS native `NSMenu`
//! bridge.

mod builders;
mod keyboard;
mod model;
mod render;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use cpui::{Rect, Ui};
use rscode_core::EditCommand;
use rscode_workspace::CommandId;

use crate::editor_canvas::WordWrapMode;
use crate::settings::runtime::AutoSaveMode;
use crate::{PanelTab, QuickInputMode, WorkbenchApp};

pub use model::{
    MENUBAR_TOP_LEVEL_MENUS, MenuKeyEquivalent, MenubarExtContribution, MenubarItem, MenubarModel,
    MenubarSnapshotContext, TopLevelMenu, TopLevelMenuId,
};

/// Controls custom in-window Title Bar menu bar visibility (`window.menuBarVisibility`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MenuBarVisibility {
    /// Persistent horizontal 8-menu bar inside the Title Bar.
    #[default]
    Classic,
    /// Single `≡` (`codicon-menu`) hamburger icon opening the 8 menus as submenus.
    Compact,
    /// Hidden until revealed via `Alt` / `F10` / `Alt+<mnemonic>`.
    Toggle,
    /// Completely suppressed inside the Title Bar.
    Hidden,
}

impl MenuBarVisibility {
    /// Parses the `window.menuBarVisibility` setting string (falling back to [`Self::Classic`]).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Self::Compact,
            "toggle" => Self::Toggle,
            "hidden" => Self::Hidden,
            _ => Self::Classic,
        }
    }

    /// Returns the canonical VS Code setting string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Compact => "compact",
            Self::Toggle => "toggle",
            Self::Hidden => "hidden",
        }
    }
}

/// Typed action dispatched from either the custom Title Bar menu or native macOS `NSMenu`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenubarAction {
    /// Execute a canonical VS Code [`CommandId`].
    Command(CommandId),
    /// Toggle bottom Status Bar visibility.
    ToggleStatusBar,
    /// Toggle `editor.wordWrap` between `Off` and `Viewport`.
    ToggleWordWrap,
    /// Toggle `files.autoSave` between `Off` and `AfterDelay(1000ms)`.
    ToggleAutoSave,
    /// Switch `window.menuBarVisibility` mode.
    SetMenuBarVisibility(MenuBarVisibility),
    /// Show and focus a specific bottom panel tab.
    OpenPanelTab(PanelTab),
    /// Open Document Symbol Outline (`@` prefix).
    OpenSymbolsInEditor,
    /// Open File Icon Theme selector.
    FileIconTheme,
    /// Cut active editor selection.
    EditCut,
    /// Copy active editor selection.
    EditCopy,
    /// Paste clipboard text into active editor.
    EditPaste,
    /// Show concise About `rscode` notice in the status bar.
    ShowAbout,
    /// Open an injected `.vsix` extension command.
    ExtensionCommand(String),
}

impl MenubarAction {
    /// Encodes this action into a stable wire ID string for native `NSMenuItem.representedObject`.
    #[must_use]
    pub fn to_wire_id(&self) -> String {
        match self {
            Self::Command(cmd) => format!("cmd:{}", cmd.0),
            Self::ToggleStatusBar => "toggle:statusBar".to_owned(),
            Self::ToggleWordWrap => "toggle:wordWrap".to_owned(),
            Self::ToggleAutoSave => "toggle:autoSave".to_owned(),
            Self::SetMenuBarVisibility(vis) => format!("vis:{}", vis.as_str()),
            Self::OpenPanelTab(PanelTab::Problems) => "panel:problems".to_owned(),
            Self::OpenPanelTab(PanelTab::Output) => "panel:output".to_owned(),
            Self::OpenPanelTab(PanelTab::DebugConsole) => "panel:debugConsole".to_owned(),
            Self::OpenPanelTab(PanelTab::Terminal) => "panel:terminal".to_owned(),
            Self::OpenSymbolsInEditor => "quick:symbolsInEditor".to_owned(),
            Self::FileIconTheme => "quick:fileIconTheme".to_owned(),
            Self::EditCut => "edit:cut".to_owned(),
            Self::EditCopy => "edit:copy".to_owned(),
            Self::EditPaste => "edit:paste".to_owned(),
            Self::ShowAbout => "help:about".to_owned(),
            Self::ExtensionCommand(id) => format!("ext:{id}"),
        }
    }

    /// Decodes a wire ID string received from native `NSMenuItem.representedObject`.
    #[must_use]
    pub fn from_wire_id(raw: &str, commands: &rscode_workspace::CommandRegistry) -> Option<Self> {
        if let Some(id) = raw.strip_prefix("cmd:") {
            return commands.resolve_id(id).map(Self::Command);
        }
        if let Some(vis) = raw.strip_prefix("vis:") {
            return Some(Self::SetMenuBarVisibility(MenuBarVisibility::parse(vis)));
        }
        if let Some(ext) = raw.strip_prefix("ext:") {
            return (!ext.is_empty()).then(|| Self::ExtensionCommand(ext.to_owned()));
        }
        match raw {
            "toggle:statusBar" => Some(Self::ToggleStatusBar),
            "toggle:wordWrap" => Some(Self::ToggleWordWrap),
            "toggle:autoSave" => Some(Self::ToggleAutoSave),
            "panel:problems" => Some(Self::OpenPanelTab(PanelTab::Problems)),
            "panel:output" => Some(Self::OpenPanelTab(PanelTab::Output)),
            "panel:debugConsole" => Some(Self::OpenPanelTab(PanelTab::DebugConsole)),
            "panel:terminal" => Some(Self::OpenPanelTab(PanelTab::Terminal)),
            "quick:symbolsInEditor" => Some(Self::OpenSymbolsInEditor),
            "quick:fileIconTheme" => Some(Self::FileIconTheme),
            "edit:cut" => Some(Self::EditCut),
            "edit:copy" => Some(Self::EditCopy),
            "edit:paste" => Some(Self::EditPaste),
            "help:about" => Some(Self::ShowAbout),
            _ => None,
        }
    }
}

/// Interactive state machine for the custom Title Bar horizontal & compact menu bars.
#[derive(Clone, Debug)]
pub struct MenubarState {
    /// Currently open top-level menu index (`0..8`) in `classic` or revealed `toggle` mode.
    pub open_menu_idx: Option<usize>,
    /// Keyboard-focused top-level menu index (`0..8`) when revealed/focused without dropdown open.
    pub focused_top_idx: Option<usize>,
    /// Keyboard-focused row index inside the currently open top-level dropdown.
    pub dropdown_focused_idx: usize,
    /// Open 2nd-level submenu index inside the active dropdown.
    pub open_submenu_idx: Option<usize>,
    /// Keyboard-focused row index inside the active 2nd-level submenu.
    pub submenu_focused_idx: usize,
    /// Whether keyboard navigation is currently inside the 2nd-level submenu.
    pub in_submenu: bool,
    /// Whether the `compact` mode hamburger menu is open.
    pub compact_menu_open: bool,
    /// Focused top-level menu index inside the `compact` hamburger menu.
    pub compact_focused_idx: usize,
    /// Open submenu index inside the `compact` hamburger menu.
    pub compact_open_submenu_idx: Option<usize>,
    /// Focused child index inside the `compact` submenu.
    pub compact_submenu_focused_idx: usize,
    /// Whether keyboard navigation is inside a `compact` submenu.
    pub compact_in_submenu: bool,
    /// Whether `toggle` mode is temporarily revealed via `Alt` / `F10` / `Alt+<mnemonic>`.
    pub toggle_revealed: bool,
    /// Cached bounding rects for the 8 top-level menu labels (for hover-switching & tests).
    pub last_top_rects: [Rect; 8],
    /// Cached bounding rect for the `compact` hamburger trigger button.
    pub last_compact_rect: Option<Rect>,
    /// Cached bounding rect for the open root dropdown overlay.
    pub last_dropdown_rect: Option<Rect>,
    /// Cached bounding rect for the open 2nd-level submenu overlay.
    pub last_submenu_rect: Option<Rect>,
    /// Previous pointer position used so hover-switch only fires on real pointer movement.
    pub last_pointer: Option<(f32, f32)>,
    /// Whether any custom Title Bar menu chrome rendered on the most recent frame.
    pub rendered_visible: bool,
    /// Mode rendered on the most recent frame (`None` when suppressed or hidden).
    pub rendered_mode: Option<MenuBarVisibility>,
    /// Measured horizontal width of the custom menubar rendered on the last frame (`0.0` when hidden).
    pub rendered_width: f32,
    /// Optional extension contributions registered through the menubar injection hook.
    pub ext_contributions: Vec<MenubarExtContribution>,
}

impl Default for MenubarState {
    fn default() -> Self {
        // Load platform fonts during workbench setup, before the first UI pass.
        #[cfg(target_os = "macos")]
        crate::vsc_ui::floating_menu::preload_system_font();
        Self {
            open_menu_idx: None,
            focused_top_idx: None,
            dropdown_focused_idx: 0,
            open_submenu_idx: None,
            submenu_focused_idx: 0,
            in_submenu: false,
            compact_menu_open: false,
            compact_focused_idx: 0,
            compact_open_submenu_idx: None,
            compact_submenu_focused_idx: 0,
            compact_in_submenu: false,
            toggle_revealed: false,
            last_top_rects: [Rect::default(); 8],
            last_compact_rect: None,
            last_dropdown_rect: None,
            last_submenu_rect: None,
            last_pointer: None,
            rendered_visible: false,
            rendered_mode: None,
            rendered_width: 0.0,
            ext_contributions: Vec::new(),
        }
    }
}

impl MenubarState {
    /// Reveals the menu bar in `toggle` mode and focuses top-level item `0` (`File`).
    pub fn trigger_alt_reveal(&mut self) {
        self.toggle_revealed = true;
        self.focused_top_idx = Some(0);
        self.open_menu_idx = None;
        self.open_submenu_idx = None;
        self.in_submenu = false;
    }

    /// Returns `true` when any dropdown or hamburger menu is currently open.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open_menu_idx.is_some() || self.compact_menu_open
    }

    /// Returns `true` when the menu bar owns keyboard focus (open or `focused_top_idx` set).
    #[must_use]
    pub const fn has_focus(&self) -> bool {
        self.is_open() || self.focused_top_idx.is_some()
    }

    /// Closes all open dropdowns and submenus, optionally hiding a revealed `toggle` bar.
    pub fn close_all(&mut self, hide_toggle: bool) {
        self.open_menu_idx = None;
        self.focused_top_idx = None;
        self.dropdown_focused_idx = 0;
        self.open_submenu_idx = None;
        self.submenu_focused_idx = 0;
        self.in_submenu = false;
        self.compact_menu_open = false;
        self.compact_focused_idx = 0;
        self.compact_open_submenu_idx = None;
        self.compact_submenu_focused_idx = 0;
        self.compact_in_submenu = false;
        self.last_dropdown_rect = None;
        self.last_submenu_rect = None;
        if hide_toggle {
            self.toggle_revealed = false;
        }
    }
}

impl WorkbenchApp {
    /// Builds a live declarative [`MenubarModel`] synced with `WhenContext`, `Keymap`, and state.
    #[must_use]
    pub fn build_menubar_model(&self) -> MenubarModel {
        let when_ctx = self.when_context();
        let word_wrap_on = !matches!(
            self.active_editor_settings().render.word_wrap,
            WordWrapMode::Off
        );
        let auto_save_on = !matches!(self.auto_save_mode(), AutoSaveMode::Off);
        let has_active_editor = self.active_buffer_entry().is_some();
        let has_selection = when_ctx.contains(rscode_workspace::WhenContext::EDITOR_HAS_SELECTION);
        let has_workspace = self.workspace_index.is_some() || !self.workspace_paths.is_empty();
        let leaf_count = self.editor_groups.leaf_count();

        let snap = MenubarSnapshotContext {
            nls: self.nls(),
            when_ctx,
            keymap: &self.keymap,
            side_bar_visible: self.side_bar_visible,
            auxiliary_bar_visible: self.auxiliary_bar_visible,
            panel_visible: self.panel_visible,
            status_bar_visible: self.status_bar_visible,
            zen_mode: self.zen_mode,
            centered_layout: self.centered_layout,
            panel_tab: self.panel_tab,
            menu_bar_visibility: self.menu_bar_visibility,
            word_wrap_on,
            auto_save_on,
            multi_root_enabled: true,
            has_active_editor,
            has_selection,
            has_workspace,
            leaf_count,
            recent_items: &[],
            extensions: Some(&self.extensions),
        };
        let mut model = MenubarModel::build(&snap);
        if !self.menubar_state.ext_contributions.is_empty() {
            model.inject_extension_items(&self.menubar_state.ext_contributions, when_ctx);
        }
        model
    }

    /// Decodes a wire ID received from native `NSMenu` using this workbench's command registry.
    #[must_use]
    pub fn decode_menubar_wire_id(&self, raw: &str) -> Option<MenubarAction> {
        MenubarAction::from_wire_id(raw, &self.commands)
    }

    /// Computes a lightweight allocation-free fingerprint so native `NSMenu` only rebuilds on change.
    #[must_use]
    pub fn menubar_state_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.when_context().bits().hash(&mut h);
        self.keymap.platform().hash(&mut h);
        self.keymap.rules().len().hash(&mut h);
        self.side_bar_visible.hash(&mut h);
        self.auxiliary_bar_visible.hash(&mut h);
        self.panel_visible.hash(&mut h);
        self.status_bar_visible.hash(&mut h);
        self.zen_mode.hash(&mut h);
        self.centered_layout.hash(&mut h);
        (self.panel_tab as u8).hash(&mut h);
        self.menu_bar_visibility.hash(&mut h);
        self.editor_groups.leaf_count().hash(&mut h);
        self.workspace_index.is_some().hash(&mut h);
        self.workspace_paths.len().hash(&mut h);
        self.active_buffer_entry().is_some().hash(&mut h);
        (self.active_editor_settings().render.word_wrap != WordWrapMode::Off).hash(&mut h);
        (!matches!(self.auto_save_mode(), AutoSaveMode::Off)).hash(&mut h);
        self.extensions.installed.len().hash(&mut h);
        self.menubar_state.ext_contributions.len().hash(&mut h);
        self.nls_catalog.locale().hash(&mut h);
        self.nls_catalog.entry_count().hash(&mut h);
        h.finish()
    }

    /// Executes a [`MenubarAction`] dispatched by either custom Title Bar UI or native `NSMenu`.
    pub fn execute_menubar_action(&mut self, ui: Option<&mut Ui<'_>>, action: MenubarAction) {
        match action {
            MenubarAction::Command(cmd) => self.execute_command(cmd),
            MenubarAction::ToggleStatusBar => {
                self.status_bar_visible = !self.status_bar_visible;
            }
            MenubarAction::ToggleWordWrap => self.toggle_word_wrap_command(),
            MenubarAction::ToggleAutoSave => self.toggle_auto_save_command(),
            MenubarAction::SetMenuBarVisibility(vis) => {
                self.menu_bar_visibility = vis;
                self.menubar_state.close_all(true);
            }
            MenubarAction::OpenPanelTab(tab) => {
                self.apply_chrome_context_action(
                    crate::menus::ChromeContextAction::SelectPanelTab(tab),
                );
            }
            MenubarAction::OpenSymbolsInEditor => {
                self.open_quick_input(QuickInputMode::Symbols, "@".to_owned());
            }
            MenubarAction::FileIconTheme => {
                self.open_quick_input(QuickInputMode::Commands, ">Icon Theme".to_owned());
            }
            MenubarAction::EditCut => {
                if let Some(text) = self.selected_text_in_active_buffer() {
                    if let Some(ui) = ui {
                        ui.copy_text(&text);
                    }
                    self.clipboard_mirror = Some(text);
                    let _ = self.apply_editor_command(EditCommand::Backspace);
                }
            }
            MenubarAction::EditCopy => {
                if let Some(text) = self.selected_text_in_active_buffer() {
                    if let Some(ui) = ui {
                        ui.copy_text(&text);
                    }
                    self.clipboard_mirror = Some(text);
                }
            }
            MenubarAction::EditPaste => {
                let clip = ui
                    .as_deref()
                    .and_then(Ui::clipboard_text)
                    .or_else(|| self.clipboard_mirror.clone());
                if let Some(text) = clip
                    && !text.is_empty()
                {
                    let _ = self.apply_editor_command(EditCommand::InsertText(text));
                }
            }
            MenubarAction::ShowAbout => {
                self.lsp_status_message = Some(format!(
                    "rscode {} (Pure-CPU, Apache-2.0)",
                    env!("CARGO_PKG_VERSION")
                ));
            }
            MenubarAction::ExtensionCommand(cmd) => self.invoke_extension_command(&cmd),
        }
    }

    /// Toggles `editor.wordWrap` in memory across default and cached per-language settings.
    pub fn toggle_word_wrap_command(&mut self) {
        let next = match self.default_editor_settings.render.word_wrap {
            WordWrapMode::Off => WordWrapMode::Viewport,
            WordWrapMode::Viewport | WordWrapMode::Column(_) => WordWrapMode::Off,
        };
        self.default_editor_settings.render.word_wrap = next;
        for eff in self.lang_editor_settings.values_mut() {
            eff.render.word_wrap = next;
        }
    }

    /// Toggles `files.autoSave` between `Off` and `AfterDelay(1000ms)` in memory.
    pub fn toggle_auto_save_command(&mut self) {
        let next = match self.auto_save_mode() {
            AutoSaveMode::Off => AutoSaveMode::AfterDelay(Duration::from_millis(1000)),
            _ => AutoSaveMode::Off,
        };
        self.auto_save.set_mode(next);
    }
}
