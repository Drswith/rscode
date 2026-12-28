//! Materialize only applicable commands, retaining the registry's grouping and ordering.
use crate::menus::{MenuId, MenuItemEntry, MenuWhenEnv, global_menu_registry};
use crate::vsc_ui::VscMenuBuilder;

use super::submenu_to_menu_id;
use rscode_workspace::{GitHistoryRef, GitRefKind, KeychordMachine};

/// An unavailable handler is omitted. A disabled handler remains visible without a route.
pub(crate) fn append_commands<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    route: impl Fn(&str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    append_entries(menu, menu_id, env, &[], None, route, routes);
}

pub(crate) fn append_history_commands<T>(
    menu: &mut VscMenuBuilder,
    refs: &[GitHistoryRef],
    env: &MenuWhenEnv,
    route: impl Fn(&str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    append_entries(
        menu,
        MenuId::ScmHistoryItemContext,
        env,
        refs,
        None,
        route,
        routes,
    );
}

pub(super) fn append_entries<T>(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    refs: &[GitHistoryRef],
    keymap: Option<&KeychordMachine>,
    route: impl Fn(&str) -> Option<(T, bool)>,
    routes: &mut Vec<(usize, T)>,
) {
    let append = |builder: &mut VscMenuBuilder,
                  entry: &MenuItemEntry,
                  (action, enabled): (T, bool),
                  routes: &mut Vec<(usize, T)>| {
        let id = if let Some(keys) = keymap {
            crate::menus::vsc_menu_item_for_cmd(
                builder,
                &entry.title_key,
                super::cmd_id_opt(&entry.command_id),
                keys,
                env.base,
                enabled,
            )
        } else {
            builder.item(&entry.title_key).disabled(!enabled).id()
        };
        if enabled {
            routes.push((id, action));
        }
    };
    let registry = global_menu_registry();
    let mut last_group = None;
    let mut entries = registry.eval_menu_with_env(menu_id, env);
    if !refs.is_empty() {
        entries.extend(registry.entries_for(MenuId::ScmHistoryItemRefContext));
        entries.sort_by(|a, b| crate::menus::registry::compare_entries(a, b));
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
            || (menu_id == MenuId::ScmTitle
                && entry.group == "navigation"
                && entry.command_id.starts_with("git."))
        {
            continue;
        }
        if let Some(submenu) = entry.submenu_id.and_then(submenu_to_menu_id) {
            let children: Vec<_> = registry
                .eval_menu_with_env(submenu, env)
                .into_iter()
                .filter_map(|item| route(&item.command_id).map(|action| (item, action)))
                .collect();
            if children.is_empty() {
                continue;
            }
            group(menu, &mut last_group, entry);
            menu.submenu(&entry.title_key, |sub| {
                let mut last = None;
                for (child, action) in children {
                    group(sub, &mut last, child);
                    append(sub, child, action, routes);
                }
            });
        } else if !entry.command_id.is_empty()
            && let Some(action) = route(&entry.command_id)
        {
            group(menu, &mut last_group, entry);
            append(menu, entry, action, routes);
        }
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
        }
    }
}
