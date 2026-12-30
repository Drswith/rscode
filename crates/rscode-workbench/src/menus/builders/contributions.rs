//! Materialize only applicable commands, retaining the registry's grouping and ordering.
use crate::menus::{MenuId, MenuItemEntry, MenuWhenEnv, global_menu_registry};
use crate::vsc_ui::VscMenuBuilder;

use crate::extensions::ExtensionsState;
use crate::menus::{
    MenuRegistry, SubmenuId, ext_menus::extension_registry, registry::compare_entries,
};
use rscode_workspace::{CommandId, GitHistoryRef, GitRefKind, KeychordMachine};

/// Project a shared registry (e.g. EditorContext) onto the commands owned by a surface.
pub(crate) fn append_commands<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    route: impl Fn(&'static str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    append_entries(menu, menu_id, env, &[], None, route, routes);
}

/// A complete menu owns every visible declaration. Missing handlers leave disabled
/// items in their original groups, without assigning an executable fallback.
pub(crate) fn append_declared_commands<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    route: impl Fn(&'static str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    append_complete(menu, menu_id, env, &[], route, routes);
}

fn append_complete<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    refs: &[GitHistoryRef],
    route: impl Fn(&'static str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    CommandMenu {
        registry: global_menu_registry(),
        env,
        keymap: None,
        route: &|id| check_action(env, menu_id, id, route(id)),
        complete: true,
        routes,
        path: Vec::new(),
    }
    .append(menu, menu_id, refs);
}

pub(crate) fn append_history_commands<T>(
    menu: &mut VscMenuBuilder,
    refs: &[GitHistoryRef],
    env: &MenuWhenEnv,
    route: impl Fn(&'static str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    append_complete(
        menu,
        MenuId::ScmHistoryItemContext,
        env,
        refs,
        route,
        routes,
    );
}

pub(crate) fn append_entries<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    refs: &[GitHistoryRef],
    keymap: Option<&KeychordMachine>,
    route: impl Fn(&'static str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    let mut renderer = CommandMenu {
        complete: false,
        registry: global_menu_registry(),
        env,
        keymap,
        route: &|id| check_action(env, menu_id, id, route(id)),
        routes,
        path: Vec::new(),
    };
    renderer.append(menu, menu_id, refs);
}

fn check_action<T>(
    env: &MenuWhenEnv,
    menu_id: MenuId,
    id: &'static str,
    route: Option<(T, bool)>,
) -> Option<(T, bool)> {
    // Explorer row enablement belongs to its clicked resource.
    let check_window = MenuWhenEnv::has_frame_context() && menu_id != MenuId::ExplorerContext;
    route.map(|(action, enabled)| {
        (
            action,
            enabled && (!check_window || env.command_enabled(CommandId(id))),
        )
    })
}

struct CommandMenu<'a, 'reg, T> {
    complete: bool,
    registry: &'reg MenuRegistry,
    env: &'a MenuWhenEnv,
    keymap: Option<&'a KeychordMachine>,
    route: &'a dyn Fn(&'reg str) -> Option<(T, bool)>,
    routes: &'a mut Vec<(usize, T)>,
    path: Vec<MenuId>,
}

impl<'reg, T> CommandMenu<'_, 'reg, T> {
    fn append(&mut self, menu: &mut VscMenuBuilder, menu_id: MenuId, refs: &[GitHistoryRef]) {
        self.path.push(menu_id);
        let env = self.env;
        let keymap = self.keymap;

        let append = |builder: &mut VscMenuBuilder,
                      entry: &MenuItemEntry,
                      (action, enabled): (T, bool),
                      routes: &mut Vec<(usize, T)>| {
            let id = if let (Some(keys), Some(cmd)) = (keymap, super::cmd_id_opt(&entry.command_id)) {
                crate::menus::vsc_menu_item_for_cmd(
                    builder,
                    &entry.title_key,
                    Some(cmd),
                    keys,
                    env.base,
                    enabled,
                )
            } else {
                let mut item = builder.item(&entry.title_key).disabled(!enabled);
                if let Some(keys) = keymap
                    && let Some(label) = crate::keybindings_editor::menu_shortcut(&entry.command_id, keys, env)
                {
                    item = item.shortcut(label);
                }
                item.id()
            };
            if enabled {
                routes.push((id, action));
            }
        };
        let registry = self.registry;
        let mut last_group = None;
        let mut entries = registry.eval_menu_with_env(menu_id, env);
        if !refs.is_empty() {
            entries.extend(registry.entries_for(MenuId::ScmHistoryItemRefContext));
            entries.sort_by(|a, b| compare_entries(a, b));
        }
        for entry in entries {
            // scmHistoryViewPane.ts:2369–2418 builds one submenu per matching ref action.
            if entry.menu_id == MenuId::ScmHistoryItemRefContext {
                let mut matches = refs
                    .iter()
                    .filter(|r| match entry.command_id.as_str() {
                        "git.graph.checkout" => true,
                        "git.graph.deleteBranch" => r.kind != GitRefKind::Tag && r.name != "HEAD",
                        "git.graph.deleteTag" => r.kind == GitRefKind::Tag,
                        _ => false,
                    })
                    .peekable();
                if matches.peek().is_some() {
                    group(menu, &mut last_group, entry);
                    menu.submenu(&entry.title_key, |sub| {
                        for r in matches {
                            // The graph has no ref-specific checkout or deletion handler.
                            sub.item(&r.name).disabled(true);
                        }
                    });
                }
                continue;
            }
            if entry.group == "inline"
                // ViewTitle shares declarations across views. Unscoped rows from
                // the static dump have no known owner, navigation is already inline.
                || (self.complete && menu_id == MenuId::ViewTitle
                    && (entry.group == "navigation" || entry.when_expr.is_none()))
                || (menu_id == MenuId::ScmTitle
                    && entry.group == "navigation"
                    && (self.complete || entry.command_id.starts_with("git.")))
            {
                continue;
            }
            if let Some(submenu) = entry.submenu_id {
                let target = submenu.target();
                if !self.path.contains(&target) {
                    group(menu, &mut last_group, entry);
                    menu.submenu(&entry.title_key, |sub| self.append(sub, target, &[]));
                }
            } else if let Some(action) = (self.route)(&entry.command_id) {
                group(menu, &mut last_group, entry);
                append(menu, entry, action, self.routes);
            } else if self.complete && !entry.command_id.is_empty() && !entry.title_key.is_empty() {
                group(menu, &mut last_group, entry);
                menu.item(&entry.title_key).disabled(true);
            }
        }
        self.path.pop();
    }
}

/// Merge before dispatch so that extension commands keep their group among built-ins.
pub(super) fn for_each_with_extensions(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    extensions: Option<&ExtensionsState>,
    mut render: impl FnMut(&mut VscMenuBuilder, &str, &str, Option<SubmenuId>, bool),
) {
    let dynamic = extension_registry(extensions, menu_id);
    let mut entries: Vec<_> = global_menu_registry()
        .visible_entries(menu_id, env)
        .filter_map(|item| {
            let builtin = menu_id == MenuId::EditorTitleContext && matches!(
                item.command_id.as_str(),
                "typescript.findAllFileReferences" | "markdown.findAllFileReferences"
            );
            // An installed contribution owns its own visibility, ordering and handler.
            if builtin && dynamic.entries_for(menu_id).any(|e| e.command_id == item.command_id) {
                return None;
            }
            // Without an installed contribution, use the catalog's normal dispatch and feedback.
            Some((item, false))
        })
        .chain(
            dynamic
                .visible_entries(menu_id, env)
                .map(|item| (item, true)),
        )
        .filter(|(entry, _)| entry.group != "inline")
        // Dynamic submenu providers can supply children even without static registrations.
        .filter(|(entry, _)| entry.submenu_id.is_some() || !entry.command_id.is_empty())
        .collect();
    entries.sort_by(|(a, _), (b, _)| compare_entries(a, b));
    let mut last = None;
    for (entry, extension) in entries {
        group(menu, &mut last, entry);
        if extension
            && !extensions
                .is_some_and(|ext| ext.menu_command_owners.contains_key(&entry.command_id))
        {
            menu.item(&entry.title_key).disabled(true);
            continue;
        }
        render(
            menu,
            &entry.command_id,
            &entry.title_key,
            entry.submenu_id,
            extension,
        );
    }
}

fn group<'a>(menu: &mut VscMenuBuilder, last: &mut Option<&'a str>, entry: &'a MenuItemEntry) {
    if last
        .replace(&entry.group)
        .is_some_and(|prev| prev != entry.group)
    {
        menu.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vsc_ui::floating_menu::VscMenuEntry::{Item, Separator, Submenu};

    #[test]
    fn submenu_recursion_skips_back_edges_and_empty_groups_but_reuses_children() {
        let registry = crate::menus::load_registry_with_fallbacks(
            &serde_json::json!({
                "menus": {
                    "MenubarMainMenu": [
                        {"submenu_id":"MenubarViewMenu", "title":"View", "group":"1"},
                        {"submenu_id":"MenubarHelpMenu", "title":"Empty", "group":"2"},
                        {"submenu_id":"MenubarAppearanceMenu", "title":"Appearance", "group":"3"}
                    ],
                    "MenubarViewMenu": [
                        {"submenu_id":"MenubarAppearanceMenu", "title":"Appearance"}
                    ],
                    "MenubarHelpMenu": [
                        {"command_id":"no.handler"},
                        {"command_id":"hidden", "when":"editorHasSelection"}
                    ],
                    "MenubarAppearanceMenu": [
                        {"submenu_id":"MenubarAppearanceMenu", "title":"Self", "group":"1"},
                        {"command_id":"run", "title":"Action", "group":"2"}
                    ]
                }
            }),
            &serde_json::Value::Null,
            &serde_json::Value::Null,
        );
        let mut menu = VscMenuBuilder::new();
        let mut routes = Vec::new();
        CommandMenu {
            complete: false,
            registry: &registry,
            env: &MenuWhenEnv::default(),
            keymap: None,
            route: &|id| (id != "no.handler").then_some((id, true)),
            routes: &mut routes,
            path: Vec::new(),
        }
        .append(&mut menu, MenuId::MenubarMainMenu, &[]);
        let entries = menu.into_entries();
        let [
            Submenu {
                children: first, ..
            },
            Separator,
            Submenu {
                children: second, ..
            },
        ] = &entries[..]
        else {
            panic!("{entries:?}")
        };
        let [Submenu { children, .. }] = &first[..] else {
            panic!("{first:?}")
        };
        assert!(matches!(&children[..], [Item { id: 0, .. }]));
        assert!(matches!(&second[..], [Item { id: 1, .. }]));
        assert_eq!(routes, [(0, "run"), (1, "run")]);
    }

    #[test]
    fn extension_entries_share_builtin_groups_without_inheriting_builtin_routes() {
        let mut ext = ExtensionsState::new();
        let pkg = rscode_vsix::parse_extension_manifest_jsonc(
            r#"{
            "name":"mixed", "publisher":"test", "version":"1.0.0",
            "contributes":{
                "commands":[{"command":"ext.middle", "title":"A middle command"}],
                "menus":{"editor/context":[
                    {"command":"ext.middle", "group":"9_cutcopypaste@2"},
                    {"command":"missing", "group":"navigation"},
                    {"command":"ext.middle", "group":"inline"}
                ]}
            }
        }"#,
            "/tmp/mixed".into(),
        )
        .unwrap();
        ext.installed.push(crate::extensions::ExtensionRecord {
            pkg,
            disabled: false,
            meta_line: String::new(),
            theme_ids: vec![],
            icon_theme_ids: vec![],
        });
        ext.observe_menu_command_event(&rscode_ext_host::ExtensionHostEvent::UiOp {
            plugin_id: "test.mixed".into(),
            op: rscode_ext_host::PureCpuExtensionUiOp::RegisterCommand {
                id: "ext.middle".into(),
                title: "Middle".into(),
            },
        });
        let mut menu = VscMenuBuilder::new();
        for_each_with_extensions(
            &mut menu,
            MenuId::EditorContext,
            &MenuWhenEnv::from_when_context(rscode_workspace::WhenContext::EDITOR_FOCUS),
            Some(&ext),
            |menu, command, _, _, extension| {
                if extension
                    || matches!(
                        command,
                        "editor.action.clipboardCutAction" | "editor.action.clipboardCopyAction"
                    )
                {
                    menu.item(command);
                }
            },
        );
        let entries = menu.into_entries();
        assert!(
            matches!(&entries[..], [Item {label: a,..}, Item {label: b,..}, Item {label:c,..}]
            if a.ends_with("CutAction") && b == "ext.middle" && c.ends_with("CopyAction")),
            "{entries:?}"
        );
    }

    #[test]
    fn nested_commands_require_both_provider_and_window_enablement() {
        for available in [false, true] {
            let env = MenuWhenEnv {
                git_available: available,
                ..MenuWhenEnv::default()
            };
            let _context = crate::menus::when_eval::enter_menu_context(env);
            let mut menu = VscMenuBuilder::new();
            let mut routes = Vec::new();
            append_commands(
                &mut menu,
                MenuId::ScmTitle,
                &env,
                |id| match id {
                    "git.stageAll" => Some((id, true)),
                    "git.unstageAll" => Some((id, false)),
                    _ => None,
                },
                &mut routes,
            );
            let entries = menu.into_entries();
            let [Submenu { children, .. }] = &entries[..] else {
                panic!("{entries:?}")
            };
            assert!(
                matches!(&children[..], [Item{disabled,..}, Item{disabled:true,..}] if *disabled != available)
            );
            assert_eq!(routes.len(), usize::from(available));
        }
    }

    #[test]
    fn git_overflow_omits_empty_groups_and_routes_only_enabled_children() {
        let mut menu = VscMenuBuilder::new();
        let mut routes = Vec::new();
        append_commands(
            &mut menu,
            MenuId::ScmTitle,
            &MenuWhenEnv::default(),
            |id| match id {
                "git.refresh" => Some(("toolbar", true)),
                "git.stageAll" => Some(("stage", true)),
                "git.unstageAll" => Some(("unstage", false)),
                "git.showOutput" => Some(("output", true)),
                _ => None,
            },
            &mut routes,
        );
        let entries = menu.into_entries();
        let [
            Submenu {
                label, children, ..
            },
            Separator,
            Item { id, .. },
        ] = &entries[..]
        else {
            panic!("{entries:?}")
        };
        assert_eq!(label, "Changes");
        let [Item { id: stage, .. }, Item { disabled: true, .. }] = &children[..] else {
            panic!("{children:?}")
        };
        assert_eq!(routes, [(*stage, "stage"), (*id, "output")]);
    }

    #[test]
    fn graph_reference_actions_match_branch_and_tag_kinds() {
        for (kind, expected) in [
            (GitRefKind::Tag, "Delete Tag"),
            (GitRefKind::LocalBranch, "Delete Branch"),
        ] {
            let mut menu = VscMenuBuilder::new();
            let reference = GitHistoryRef {
                kind,
                name: "test".into(),
                color_idx: 0,
            };
            let mut routes = vec![];
            append_history_commands(
                &mut menu,
                &[reference],
                &MenuWhenEnv::default(),
                |id| (id == "workbench.scm.action.graph.viewChanges").then_some(((), true)),
                &mut routes,
            );
            let entries = menu.into_entries();
            let groups: Vec<_> = entries
                .iter()
                .filter_map(|item| match item {
                    Submenu {
                        label, children, ..
                    } => {
                        assert!(
                            matches!(&children[..], [Item{label,disabled:true,..}] if label=="test")
                        );
                        Some(label.as_str())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(groups, ["Checkout", expected]);
            assert_eq!(routes.len(), 1);
        }
    }

    #[test]
    fn declared_menus_keep_handlerless_commands_without_assigning_actions() {
        for (menu_id, view) in [
            (MenuId::ScmHistoryItemContext, "workbench.scm.history"),
            (MenuId::ScmTitle, "workbench.scm"),
            (MenuId::DebugConsoleContext, "workbench.panel.repl.view"),
        ] {
            let mut env = MenuWhenEnv::default().with_view(view);
            env.scm_repository_count = 1;
            let mut menu = VscMenuBuilder::new();
            let mut routes: Vec<(usize, ())> = vec![];
            append_declared_commands(&mut menu, menu_id, &env, |_| None, &mut routes);
            let entries = menu.into_entries();
            assert!(routes.is_empty());
            let expected = global_menu_registry().eval_menu_with_env(menu_id, &env);
            let visible: Vec<_> = entries
                .iter()
                .filter_map(|entry| match entry {
                    Item {
                        label, disabled, ..
                    } => {
                        assert!(*disabled);
                        Some(label.as_str())
                    }
                    _ => None,
                })
                .collect();
            let labels: Vec<_> = expected
                .iter()
                .filter(|e| {
                    e.group != "inline"
                        && !e.command_id.is_empty()
                        && !(menu_id == MenuId::ScmTitle && e.group == "navigation")
                })
                .map(|e| e.title_key.as_str())
                .collect();
            assert!(!labels.is_empty());
            assert_eq!(visible, labels);
            if menu_id == MenuId::ScmTitle {
                assert!(entries.iter().any(|e|matches!(e, Submenu{label,children,..} if label=="View & Sort" && children.len()==6)));
            }
        }
    }

    #[test]
    fn resource_state_menus_keep_inline_actions_out_of_context_groups() {
        for staged in [true, false] {
            let mut menu = VscMenuBuilder::new();
            let mut routes = vec![];
            append_commands(
                &mut menu,
                MenuId::ScmResourceContext,
                &MenuWhenEnv::default().for_scm_row(staged),
                |id| Some((id.to_owned(), true)),
                &mut routes,
            );
            let ids: Vec<_> = routes.iter().map(|(_, id)| id.as_str()).collect();
            assert_eq!(ids.iter().filter(|&&id| id == "git.openFile").count(), 1);
            assert_eq!(ids.contains(&"git.unstage"), staged);
            assert_eq!(ids.contains(&"git.stage"), !staged);
            assert_eq!(ids.contains(&"git.clean"), !staged);
            assert!(!ids.contains(&"git.openFile2"));
            for_each_with_extensions(
                &mut menu,
                MenuId::ScmResourceContext,
                &MenuWhenEnv::default().for_scm_row(staged),
                None,
                |_, id, _, submenu, _| {
                    assert!(submenu.is_some() || !id.is_empty());
                },
            );
        }
    }
}
