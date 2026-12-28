//! GlobalActivity contributions and their supported local actions.
use super::{chrome::activity_bar_menu, for_each_grouped, pick_route};
use crate::menus::{ChromeContextAction, MenuId, MenuWhenEnv, SubmenuId, vsc_menu_item_for_cmd};
use crate::nls::keys as nk;
use crate::vsc_ui::{VscMenuBuilder, floating_menu::side_dropdown_menu, vsc_context_menu};
use crate::{CustomizeLayoutAction, QuickInputMode, ShellMode, WorkbenchApp};
use cpui::{Response, Ui};
use rscode_workspace::{
    CommandId, KeychordMachine, WhenContext, import::ImportSelection, nls::NlsCatalog,
};
use std::cell::Cell;

thread_local! {
    static MODE: Cell<ShellMode> = const { Cell::new(ShellMode::ModernDefault) };
}

pub(crate) fn snapshot_manage_mode(mode: ShellMode) {
    MODE.set(mode);
}

/// Action emitted by Zone 8: Activity Bar bottom-left Manage Gear menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageGearAction {
    /// Right-click customization of the activity bar.
    Activity(ChromeContextAction),
    /// No action chosen.
    None,
    /// Open Command Palette.
    CommandPalette,
    /// Open Settings entry.
    Settings,
    /// Open Keyboard Shortcuts entry.
    KeyboardShortcuts,
    /// Open Extensions view.
    Extensions,
    /// Open Color Theme picker.
    ColorTheme,
    /// Import selected settings from an external editor profile.
    ImportProfile,
    /// Edit user configuration.
    SettingsJson,
    /// Start import with only snippets selected.
    ImportSnippets,
    /// Browse snippet contributions on Open VSX.
    SnippetExtensions,
    /// Configure workspace tasks or browse task commands.
    Tasks,
    /// Switch the current Modern UI density.
    Compact(bool),
    /// Browse file icon themes on Open VSX.
    FileIconTheme,
}

impl WorkbenchApp {
    /// Applies an action emitted by the Manage Gear menu.
    pub fn apply_manage_gear_action(&mut self, action: ManageGearAction) {
        match action {
            ManageGearAction::None => {}
            ManageGearAction::Activity(action) => self.apply_chrome_context_action(action),
            ManageGearAction::CommandPalette => self.execute_command(CommandId::SHOW_COMMANDS),
            ManageGearAction::Settings => {
                self.execute_command(CommandId::OPEN_SETTINGS);
            }
            ManageGearAction::KeyboardShortcuts => {
                self.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
            }
            ManageGearAction::Extensions => self.execute_command(CommandId::VIEW_EXTENSIONS),
            ManageGearAction::ColorTheme => self.execute_command(CommandId::SELECT_THEME),
            ManageGearAction::SettingsJson => self.execute_command(CommandId::OPEN_SETTINGS_JSON),
            ManageGearAction::ImportProfile => {
                self.execute_command(CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR)
            }
            ManageGearAction::ImportSnippets => {
                self.open_settings_import_wizard();
                self.settings_import.selection = ImportSelection {
                    settings: false,
                    keybindings: false,
                    snippets: true,
                    extensions: false,
                    recents_and_layout: false,
                };
            }
            ManageGearAction::FileIconTheme | ManageGearAction::SnippetExtensions => {
                let query = if action == ManageGearAction::FileIconTheme {
                    "icon theme"
                } else {
                    "snippets"
                };
                self.focus_extensions_view();
                self.extensions.search_query = query.into();
                self.trigger_extensions_search(query);
            }
            ManageGearAction::Tasks => {
                let file = std::path::Path::new(".vscode/tasks.json");
                let exists = self.workspace_index.as_ref().map_or_else(
                    || {
                        self.workspace_files
                            .iter()
                            .any(|entry| entry.rel_path == file)
                    },
                    |index| {
                        index
                            .children(std::path::Path::new(".vscode"))
                            .any(|(_, path, dir)| !dir && path == file)
                    },
                );
                if exists {
                    // Keep filesystem access out of the menu callback.
                    self.open_quick_input(QuickInputMode::Files, ".vscode/tasks.json".into());
                } else {
                    self.open_quick_input(QuickInputMode::Commands, ">task".into());
                }
            }
            ManageGearAction::Compact(compact) => {
                let density = if compact {
                    CustomizeLayoutAction::DensityCompact
                } else {
                    CustomizeLayoutAction::DensityDefault
                };
                crate::quick_input::customize_layout::apply_customize_layout_action(self, density);
            }
        }
    }
}

fn build_manage(
    menu: &mut VscMenuBuilder,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
    mode: ShellMode,
    routes: &mut Vec<(usize, ManageGearAction)>,
) {
    use ManageGearAction as Action;
    let t = |key| nls.lookup_plain(key);
    let env = MenuWhenEnv::from_when_context(ctx);
    let command = |m: &mut VscMenuBuilder, label: &str, cmd| {
        vsc_menu_item_for_cmd(m, label, Some(cmd), keymap, ctx, true)
    };
    for_each_grouped(
        menu,
        MenuId::GlobalActivity,
        &env,
        |m, id, title, submenu| match (id, submenu) {
            ("workbench.action.showCommands", _) => routes.push((
                command(m, t(nk::MI_COMMAND_PALETTE), CommandId::SHOW_COMMANDS),
                Action::CommandPalette,
            )),
            ("workbench.profiles.actions.manageProfiles", _) => m.submenu(title, |sub| {
                routes.push((
                    command(
                        sub,
                        "Import Settings from Another Editor...",
                        CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR,
                    ),
                    Action::ImportProfile,
                ));
                routes.push((
                    command(sub, t(nk::MI_SETTINGS_JSON), CommandId::OPEN_SETTINGS_JSON),
                    Action::SettingsJson,
                ));
            }),
            ("workbench.action.openSettings", _) => routes.push((
                command(m, t(nk::MI_SETTINGS), CommandId::OPEN_SETTINGS),
                Action::Settings,
            )),
            ("workbench.view.extensions", _) => routes.push((
                command(m, t(nk::VIEW_EXTENSIONS), CommandId::VIEW_EXTENSIONS),
                Action::Extensions,
            )),
            ("workbench.action.openGlobalKeybindings", _) => routes.push((
                command(m, t(nk::MI_KEYBINDINGS), CommandId::OPEN_GLOBAL_KEYBINDINGS),
                Action::KeyboardShortcuts,
            )),
            ("workbench.action.openSnippets", _) => m.submenu("Snippets", |sub| {
                routes.push((sub.item("Import Snippets...").id(), Action::ImportSnippets));
                routes.push((
                    sub.item("Find Snippet Extensions...").id(),
                    Action::SnippetExtensions,
                ));
            }),
            ("workbench.action.tasks.openUserTasks", _) => {
                routes.push((m.item(title).id(), Action::Tasks))
            }
            (_, Some(SubmenuId::ThemesSubMenu)) => m.submenu(title, |sub| {
                routes.push((
                    command(sub, t(nk::MI_COLOR_THEME), CommandId::SELECT_THEME),
                    Action::ColorTheme,
                ));
                routes.push((sub.item(t(nk::MI_ICON_THEME)).id(), Action::FileIconTheme));
            }),
            (_, Some(SubmenuId::LayoutDensityMenu)) if mode != ShellMode::Classic => {
                m.submenu(title, |sub| {
                    let compact = mode == ShellMode::ModernCompact;
                    routes.push((
                        sub.item("Default").checked(!compact).id(),
                        Action::Compact(false),
                    ));
                    routes.push((
                        sub.item(t(nk::MI_MENUBAR_COMPACT)).checked(compact).id(),
                        Action::Compact(true),
                    ));
                })
            }
            _ => {}
        },
    );
}

/// Left-click opens GlobalActivity. Secondary click customizes its host activity bar.
pub fn render_manage_gear_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ManageGearAction {
    let mut routes = Vec::new();
    let chosen = side_dropdown_menu(ui, resp, |m| {
        build_manage(m, keymap, ctx, nls, MODE.get(), &mut routes)
    });
    if let Some(action) = pick_route(chosen, routes) {
        return action;
    }
    let mut activity = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| activity_bar_menu(menu, nls, &mut activity));
    pick_route(chosen, activity).map_or(ManageGearAction::None, ManageGearAction::Activity)
}

#[test]
fn manage_order_and_density_follow_the_invoking_window() {
    use crate::vsc_ui::VscMenuEntry::{Item, Separator, Submenu};
    let app = WorkbenchApp::new(Vec::new());
    for mode in [
        ShellMode::ModernDefault,
        ShellMode::ModernCompact,
        ShellMode::Classic,
    ] {
        let mut menu = VscMenuBuilder::new();
        let mut routes = Vec::new();
        build_manage(
            &mut menu,
            &app.keymap,
            WhenContext::empty(),
            &app.nls_catalog,
            mode,
            &mut routes,
        );
        let entries = menu.into_entries();
        let names: Vec<_> = entries
            .iter()
            .map(|entry| match entry {
                Item { label, .. } | Submenu { label, .. } => label.as_str(),
                Separator => "|",
            })
            .collect();
        let expected = [
            "Command Palette...",
            "|",
            "Profiles",
            "Settings",
            "Extensions",
            "Keyboard Shortcuts",
            "Snippets",
            "Tasks",
            "Themes",
            "Layout Density",
        ];
        let count = if mode == ShellMode::Classic { 9 } else { 10 };
        assert_eq!(names, &expected[..count]);
        if mode != ShellMode::Classic {
            let Some(Submenu { children, .. }) = entries.last() else {
                panic!("missing density")
            };
            let compact = mode == ShellMode::ModernCompact;
            assert_eq!(children.len(), 2);
            for (entry, is_compact) in children.iter().zip([false, true]) {
                let Item { id, checked, .. } = entry else {
                    panic!("expected density choice")
                };
                assert_eq!(*checked, compact == is_compact);
                assert!(routes.contains(&(*id, ManageGearAction::Compact(is_compact))));
            }
        }
    }
}
