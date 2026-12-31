//! Declarative Vanilla `Code - OSS 1.151.1` 8-menu model (`ADR-0005` Decision D, `DRS-326`).
//!
//! No third-party "Chat/对话" top-level menu is emitted. Live checked state, disabled state, and
//! formatted shortcut captions derive strictly from [`WhenContext`] and [`KeychordMachine`].

use rscode_workspace::nls::{NlsCatalog, NlsKey};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::extensions::ExtensionsState;
use crate::menus::ext_menus::ext_when_matches;
use crate::nls::keys as nk;
use crate::vsc_ui::VscMenuEntry;
use crate::PanelTab;

use super::builders::{
    build_edit_menu, build_file_menu, build_go_menu, build_help_menu, build_run_menu,
    build_selection_menu, build_terminal_menu, build_view_menu,
};
use super::{MenuBarVisibility, MenubarAction};

/// Canonical 8 top-level menus matching Vanilla `Code - OSS 1.151.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TopLevelMenuId {
    /// `File`
    File = 0,
    /// `Edit`
    Edit = 1,
    /// `Selection`
    Selection = 2,
    /// `View`
    View = 3,
    /// `Go`
    Go = 4,
    /// `Run`
    Run = 5,
    /// `Terminal`
    Terminal = 6,
    /// `Help`
    Help = 7,
}

/// Static ordered table of the 8 Vanilla `Code - OSS 1.151.1` top-level menus.
pub const MENUBAR_TOP_LEVEL_MENUS: [TopLevelMenuId; 8] = [
    TopLevelMenuId::File,
    TopLevelMenuId::Edit,
    TopLevelMenuId::Selection,
    TopLevelMenuId::View,
    TopLevelMenuId::Go,
    TopLevelMenuId::Run,
    TopLevelMenuId::Terminal,
    TopLevelMenuId::Help,
];

pub(super) fn visible_menus(frozen_enabled: bool) -> impl Iterator<Item = TopLevelMenuId> {
    MENUBAR_TOP_LEVEL_MENUS.into_iter().filter(move |id| frozen_enabled || *id != TopLevelMenuId::Run)
}

impl crate::WorkbenchApp {
    pub(super) fn visible_menus(&self) -> impl Iterator<Item = TopLevelMenuId> + use<> {
        visible_menus(self.resolved_settings().workbench_enable_frozen_views())
    }
}

impl TopLevelMenuId {
    /// Returns the compile-time upstream [`NlsKey`] for this top-level menu.
    #[must_use]
    pub const fn nls_key(self) -> NlsKey {
        match self {
            Self::File => nk::MENU_FILE,
            Self::Edit => nk::MENU_EDIT,
            Self::Selection => nk::MENU_SELECTION,
            Self::View => nk::MENU_VIEW,
            Self::Go => nk::MENU_GO,
            Self::Run => nk::MENU_RUN,
            Self::Terminal => nk::MENU_TERMINAL,
            Self::Help => nk::MENU_HELP,
        }
    }

    /// Returns the exact English label shown in the Title Bar / native menu bar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::Selection => "Selection",
            Self::View => "View",
            Self::Go => "Go",
            Self::Run => "Run",
            Self::Terminal => "Terminal",
            Self::Help => "Help",
        }
    }

    /// Returns the lowercase mnemonic letter for `Alt+<key>` activation.
    #[must_use]
    pub const fn mnemonic(self) -> char {
        match self {
            Self::File => 'f',
            Self::Edit => 'e',
            Self::Selection => 's',
            Self::View => 'v',
            Self::Go => 'g',
            Self::Run => 'r',
            Self::Terminal => 't',
            Self::Help => 'h',
        }
    }

    /// Resolves a top-level menu index from its lowercase mnemonic letter.
    #[must_use]
    pub fn index_from_mnemonic(ch: char) -> Option<usize> {
        let lower = ch.to_ascii_lowercase();
        MENUBAR_TOP_LEVEL_MENUS
            .iter()
            .position(|m| m.mnemonic() == lower)
    }
}

/// Declarative entry injected via the `.vsix` `contributes.menus` menubar hook.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MenubarExtContribution {
    /// Target top-level menu.
    pub menu: TopLevelMenuId,
    /// Display title shown in the menu.
    pub label: String,
    /// Extension command identifier.
    pub command: String,
    /// Optional VS Code `when` context clause.
    pub when: Option<String>,
}

/// Platform-agnostic key equivalent descriptor for native `NSMenuItem` shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuKeyEquivalent {
    /// Single-character or AppKit function-key string.
    pub key: String,
    /// Shift modifier held.
    pub shift: bool,
    /// Control modifier held.
    pub ctrl: bool,
    /// Alt / Option modifier held.
    pub alt: bool,
    /// Command modifier held.
    pub cmd: bool,
}

/// Single entry inside a [`TopLevelMenu`] or nested submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenubarItem {
    /// Actionable menu command item.
    Action {
        /// Display label.
        label: String,
        /// Action emitted when activated.
        action: MenubarAction,
        /// Optional backing [`CommandId`].
        command: Option<CommandId>,
        /// Live formatted shortcut caption resolved from [`KeychordMachine`].
        shortcut: Option<String>,
        /// Single-step key equivalent for native `NSMenuItem` bindings.
        key_equivalent: Option<MenuKeyEquivalent>,
        /// Whether the checkmark indicator is active.
        checked: bool,
        /// Whether the item is disabled under the current [`WhenContext`].
        disabled: bool,
        /// Whether the item uses danger tint.
        danger: bool,
    },
    /// Horizontal divider rule.
    Separator,
    /// Nested submenu.
    Submenu {
        /// Stable language-independent submenu identifier (e.g. `Some("preferences")`).
        submenu_id: Option<&'static str>,
        /// Submenu title.
        label: String,
        /// Whether the submenu trigger is disabled.
        disabled: bool,
        /// Nested entries.
        items: Vec<MenubarItem>,
    },
}

/// Localized labels for macOS native Application & Window menus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppMenuLabels {
    /// `About RSCode`
    pub about: String,
    /// `Preferences`
    pub preferences: String,
    /// `Services`
    pub services: String,
    /// `Hide RSCode`
    pub hide: String,
    /// `Hide Others`
    pub hide_others: String,
    /// `Show All`
    pub show_all: String,
    /// `Quit RSCode`
    pub quit: String,
    /// `Window`
    pub window: String,
    /// `Minimize`
    pub minimize: String,
    /// `Zoom`
    pub zoom: String,
    /// `Bring All to Front`
    pub bring_to_front: String,
}

impl AppMenuLabels {
    /// Builds localized macOS App/Window menu labels from `catalog` using upstream `{0}` templates.
    #[must_use]
    pub fn from_catalog(catalog: &NlsCatalog) -> Self {
        Self {
            about: catalog.format_args(nk::MAC_ABOUT, &[MenubarModel::APP_NAME]),
            preferences: catalog.lookup_plain(nk::MI_PREFERENCES).to_owned(),
            services: catalog.lookup_plain(nk::MAC_SERVICES).to_owned(),
            hide: catalog.format_args(nk::MAC_HIDE, &[MenubarModel::APP_NAME]),
            hide_others: catalog.lookup_plain(nk::MAC_HIDE_OTHERS).to_owned(),
            show_all: catalog.lookup_plain(nk::MAC_SHOW_ALL).to_owned(),
            quit: catalog.format_args(nk::MAC_QUIT, &[MenubarModel::APP_NAME]),
            window: catalog.lookup_plain(nk::MAC_WINDOW).to_owned(),
            minimize: catalog.lookup_plain(nk::MAC_MINIMIZE).to_owned(),
            zoom: catalog.lookup_plain(nk::MAC_ZOOM).to_owned(),
            bring_to_front: catalog.lookup_plain(nk::MAC_BRING_TO_FRONT).to_owned(),
        }
    }
}

/// One top-level menu inside [`MenubarModel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopLevelMenu {
    /// Canonical menu identifier.
    pub id: TopLevelMenuId,
    /// Localized top-level title (`"File"` / `"文件"`, ...).
    pub label: String,
    /// Ordered entries.
    pub items: Vec<MenubarItem>,
}

/// Live workbench snapshot borrowed while constructing a [`MenubarModel`].
pub struct MenubarSnapshotContext<'a> {
    /// Active [`NlsCatalog`] supplying all localized menu labels.
    pub nls: &'a NlsCatalog,
    /// Active [`WhenContext`] flags.
    pub when_ctx: WhenContext,
    /// Live [`KeychordMachine`] supplying all shortcut labels and key equivalents.
    pub keymap: &'a KeychordMachine,
    /// Primary Side Bar visibility.
    pub side_bar_visible: bool,
    /// Secondary/Auxiliary Side Bar visibility.
    pub auxiliary_bar_visible: bool,
    /// Bottom/Side Panel visibility.
    pub panel_visible: bool,
    /// Status Bar visibility.
    pub status_bar_visible: bool,
    /// Zen Mode state.
    pub zen_mode: bool,
    /// Centered Layout state.
    pub centered_layout: bool,
    /// Active bottom panel tab.
    pub panel_tab: PanelTab,
    /// Active `window.menuBarVisibility` mode.
    pub menu_bar_visibility: MenuBarVisibility,
    /// Whether `editor.wordWrap` is enabled.
    pub word_wrap_on: bool,
    /// Whether `files.autoSave` is enabled.
    pub auto_save_on: bool,
    /// Whether multi-root `.code-workspace` commands are enabled (DRS-329/330 gate).
    pub multi_root_enabled: bool,
    /// Whether an active editor buffer is open.
    pub has_active_editor: bool,
    /// Whether the active editor has a non-empty selection.
    pub has_selection: bool,
    /// Whether a workspace directory is currently open.
    pub has_workspace: bool,
    /// Number of open editor group leaves.
    pub leaf_count: usize,
    /// Optional recent workspace/file labels for `File > Open Recent`.
    pub recent_items: &'a [String],
    /// Optional installed `.vsix` extensions state for menu injection.
    pub extensions: Option<&'a ExtensionsState>,
}

/// Complete declarative application menu bar snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenubarModel {
    /// Visible top-level menus in canonical `Code - OSS 1.151.1` order.
    pub menus: Vec<TopLevelMenu>,
    /// Localized macOS Application & Window menu labels.
    pub app_menu_labels: AppMenuLabels,
}

impl MenubarModel {
    /// Matches the application bundle's display name, independent of the CLI executable.
    pub const APP_NAME: &'static str = "RSCode";

    /// Builds the visible menu model from a live [`MenubarSnapshotContext`].
    #[must_use]
    pub fn build(ctx: &MenubarSnapshotContext<'_>) -> Self {
        let menus = visible_menus(ctx.when_ctx.contains(WhenContext::FROZEN_VIEWS_ENABLED))
            .map(|id| TopLevelMenu {
                id,
                label: ctx.nls.lookup_plain(id.nls_key()).to_owned(),
                items: match id {
                    TopLevelMenuId::File => build_file_menu(ctx),
                    TopLevelMenuId::Edit => build_edit_menu(ctx),
                    TopLevelMenuId::Selection => build_selection_menu(ctx),
                    TopLevelMenuId::View => build_view_menu(ctx),
                    TopLevelMenuId::Go => build_go_menu(ctx),
                    TopLevelMenuId::Run => build_run_menu(ctx),
                    TopLevelMenuId::Terminal => build_terminal_menu(ctx),
                    TopLevelMenuId::Help => build_help_menu(ctx),
                },
            })
            .collect();
        let _ = ctx.extensions;
        Self {
            menus,
            app_menu_labels: AppMenuLabels::from_catalog(ctx.nls),
        }
    }

    /// Injects `WhenExpr`-filtered `.vsix` extension items into their target top-level menus.
    pub fn inject_extension_items(&mut self, items: &[MenubarExtContribution], ctx: WhenContext) {
        for contrib in items {
            if contrib.command.trim().is_empty() || !ext_when_matches(contrib.when.as_deref(), ctx) {
                continue;
            }
            if let Some(menu) = self.menus.iter_mut().find(|m| m.id == contrib.menu) {
                let already_has_ext_sep = menu.items.iter().any(|i| {
                    matches!(i, MenubarItem::Action { action: MenubarAction::ExtensionCommand(_), .. })
                });
                if !already_has_ext_sep && !menu.items.is_empty() {
                    menu.items.push(MenubarItem::Separator);
                }
                menu.items.push(MenubarItem::Action {
                    label: contrib.label.clone(),
                    action: MenubarAction::ExtensionCommand(contrib.command.clone()),
                    command: None,
                    shortcut: None,
                    key_equivalent: None,
                    checked: false,
                    disabled: false,
                    danger: false,
                });
            }
        }
    }

    /// Converts a single top-level menu into [`VscMenuEntry`] rows plus `(id, action)` routing.
    #[must_use]
    pub fn to_vsc_entries(&self, menu_idx: usize) -> (Vec<VscMenuEntry>, Vec<(usize, MenubarAction)>) {
        let mut routes = Vec::new();
        let mut next_id = 0_usize;
        let entries = self
            .menus
            .get(menu_idx)
            .map(|m| convert_items(&m.items, &mut next_id, &mut routes))
            .unwrap_or_default();
        (entries, routes)
    }

    /// Converts all visible top-level menus into submenus for `compact` hamburger presentation.
    #[must_use]
    pub fn to_compact_vsc_entries(&self) -> (Vec<VscMenuEntry>, Vec<(usize, MenubarAction)>) {
        let mut routes = Vec::new();
        let mut next_id = 0_usize;
        let entries = self
            .menus
            .iter()
            .map(|m| VscMenuEntry::Submenu {
                label: m.label.to_owned(),
                disabled: false,
                children: convert_items(&m.items, &mut next_id, &mut routes),
            })
            .collect();
        (entries, routes)
    }
}

fn convert_items(
    items: &[MenubarItem],
    next_id: &mut usize,
    routes: &mut Vec<(usize, MenubarAction)>,
) -> Vec<VscMenuEntry> {
    items
        .iter()
        .map(|item| match item {
            MenubarItem::Separator => VscMenuEntry::Separator,
            MenubarItem::Action {
                label,
                action,
                shortcut,
                checked,
                disabled,
                danger,
                ..
            } => {
                let id = *next_id;
                *next_id += 1;
                routes.push((id, action.clone()));
                VscMenuEntry::Item {
                    id,
                    label: label.clone(),
                    shortcut: shortcut.clone(),
                    checked: *checked,
                    disabled: *disabled,
                    danger: *danger,
                }
            }
            MenubarItem::Submenu {
                label,
                disabled,
                items,
                ..
            } => VscMenuEntry::Submenu {
                label: label.clone(),
                disabled: *disabled,
                children: convert_items(items, next_id, routes),
            },
        })
        .collect()
}
