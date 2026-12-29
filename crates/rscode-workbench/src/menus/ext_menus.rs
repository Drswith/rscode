//! Dynamic mounting of `.vsix` `contributes.menus` entries filtered by `WhenExpr` (`M10`).

use super::{MenuId, MenuItemEntry, MenuRegistry, MenuWhenEnv};
use rscode_vsix::MenuLocation;
use rscode_workspace::WhenContext;

use crate::extensions::ExtensionsState;
use crate::vsc_ui::VscMenuBuilder;

/// Resolved extension menu entry ready for grouped rendering inside a context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedExtMenuItem {
    /// Target extension command identifier.
    pub command: String,
    /// Display title resolved from `contributes.commands` (or raw command ID fallback).
    pub title: String,
    /// Normalized VS Code group name (e.g. `"navigation"`, `"1_modification"`).
    pub group_name: String,
    /// Sort order parsed from `<group>@<order>`.
    pub order: i32,
}

/// Evaluates an optional extension `when` clause against `ctx`.
///
/// Empty/missing clauses evaluate to `true`. Unsupported external VS Code variables evaluate to
/// `false` instead of failing the menu build.
#[must_use]
pub fn ext_when_matches(raw: Option<&str>, ctx: WhenContext) -> bool {
    super::registry::when_matches(raw, ctx)
}

fn menu_id(location: MenuLocation) -> MenuId {
    match location {
        MenuLocation::EditorContext => MenuId::EditorContext,
        MenuLocation::EditorTitleContext => MenuId::EditorTitleContext,
        MenuLocation::ExplorerContext => MenuId::ExplorerContext,
        MenuLocation::ScmResourceStateContext => MenuId::ScmResourceContext,
    }
}

/// Keep extension entries local to this invocation so disabling a package removes its routes.
pub(super) fn extension_registry(
    extensions: Option<&ExtensionsState>,
    target: MenuId,
) -> MenuRegistry {
    let mut registry = MenuRegistry::new();
    let Some(ext) = extensions else {
        return registry;
    };
    let Some(location) = [
        MenuLocation::EditorContext,
        MenuLocation::EditorTitleContext,
        MenuLocation::ExplorerContext,
        MenuLocation::ScmResourceStateContext,
    ]
    .into_iter()
    .find(|&location| menu_id(location) == target) else {
        return registry;
    };
    for rec in ext.installed.iter().filter(|rec| !rec.disabled) {
        let contributes = &rec.pkg.contributes;
        for item in contributes.menus.items_for(location) {
            let id = item.command.trim();
            if id.is_empty() || item.submenu.is_some() {
                continue;
            }
            let Some(command) = contributes.commands.iter().find(|cmd| cmd.command == id) else {
                continue;
            };
            // A different plugin registering this ID cannot claim another package's menu.
            if let Some(owner) = ext.menu_command_owners.get(id)
                && !owner.eq_ignore_ascii_case(&rec.pkg.id.dir_key())
            {
                continue;
            }
            // menusExtensionPoint.ts: missing groups sort last, missing order defaults to zero.
            let raw = item.group.as_deref().unwrap_or_default().trim();
            let (group, order) = raw.rsplit_once('@').map_or((raw, 0), |(name, n)| {
                (name.trim(), n.trim().parse().unwrap_or(0))
            });
            registry.register(MenuItemEntry {
                menu_id: target,
                submenu_id: None,
                command_id: id.to_owned(),
                title_key: command.display_title(),
                group: group.to_owned(),
                order,
                when_expr: item.when.clone(),
            });
        }
    }
    registry
}

/// Collects, `WhenExpr`-filters, and canonically sorts all enabled extension menu contributions
/// targeting `location`.
#[must_use]
pub fn collect_ext_menu_items(
    extensions: Option<&ExtensionsState>,
    location: MenuLocation,
    ctx: WhenContext,
) -> Vec<ResolvedExtMenuItem> {
    let target = menu_id(location);
    extension_registry(extensions, target)
        .eval_menu_with_env(target, &MenuWhenEnv::from_when_context(ctx))
        .into_iter()
        .filter(|e| e.group != "inline")
        .map(|e| ResolvedExtMenuItem {
            command: e.command_id.clone(),
            title: e.title_key.clone(),
            group_name: e.group.clone(),
            order: e.order,
        })
        .collect()
}

/// Appends dynamically mounted extension menu contributions into a [`VscMenuBuilder`], returning
/// `(item_id, command)` pairs for dispatch.
pub fn append_ext_menu_section(
    menu: &mut VscMenuBuilder,
    extensions: Option<&ExtensionsState>,
    location: MenuLocation,
    ctx: WhenContext,
) -> Vec<(usize, String)> {
    let items = collect_ext_menu_items(extensions, location, ctx);
    let mut mapping = Vec::with_capacity(items.len());
    let mut prev_group: Option<String> = None;
    for item in items {
        if prev_group.as_deref() != Some(item.group_name.as_str()) {
            menu.separator();
            prev_group = Some(item.group_name);
        }
        let enabled =
            extensions.is_some_and(|ext| ext.menu_command_owners.contains_key(&item.command));
        let id = menu.item(item.title).disabled(!enabled).id();
        if enabled {
            mapping.push((id, item.command));
        }
    }
    mapping
}

#[cfg(test)]
mod tests {
    use super::*;
    use rscode_vsix::parse_extension_manifest_jsonc;
    use std::path::PathBuf;

    use crate::extensions::ExtensionRecord;

    fn demo_extension() -> ExtensionsState {
        let mut ext = ExtensionsState::new();
        let pkg = parse_extension_manifest_jsonc(
            r#"{
                "name": "acme-ext",
                "publisher": "acme",
                "version": "1.0.0",
                "contributes": {
                    "commands": [
                        { "command": "acme.z", "title": "Z Item" },
                        { "command": "acme.nav2", "title": "Nav Two" },
                        { "command": "acme.nav1", "title": "Nav One" },
                        { "command": "acme.selOnly", "title": "Selection Only" }
                    ],
                    "menus": {
                        "editor/context": [
                            { "command": "acme.z", "group": "z_commands@1" },
                            { "command": "acme.nav2", "group": "navigation@2" },
                            { "command": "acme.nav1", "group": "navigation@1" },
                            { "command": "acme.selOnly", "when": "editorHasSelection", "group": "1_edit@1" }
                        ]
                    }
                }
            }"#,
            PathBuf::from("/tmp/acme"),
        )
        .unwrap();
        ext.installed.push(ExtensionRecord {
            pkg,
            disabled: false,
            meta_line: "acme.acme-ext · v1.0.0".into(),
            theme_ids: Vec::new(),
            icon_theme_ids: Vec::new(),
        });

        ext
    }

    #[test]
    fn declarative_rows_require_live_owners_and_lose_routes_on_host_changes() {
        use crate::vsc_ui::floating_menu::VscMenuEntry;
        use rscode_ext_host::{ExtensionHostEvent, PureCpuExtensionUiOp};
        let mut ext = demo_extension();
        let render = |ext: &ExtensionsState| {
            let mut menu = VscMenuBuilder::new();
            let routes = append_ext_menu_section(
                &mut menu,
                Some(ext),
                MenuLocation::EditorContext,
                WhenContext::EDITOR_FOCUS,
            );
            (menu.into_entries(), routes)
        };
        let (entries, routes) = render(&ext);
        assert!(routes.is_empty());
        assert!(matches!(
            &entries[0],
            VscMenuEntry::Item { disabled: true, .. }
        ));
        let register = |plugin_id: &str| ExtensionHostEvent::UiOp {
            plugin_id: plugin_id.to_owned(),
            op: PureCpuExtensionUiOp::RegisterCommand {
                id: "acme.nav1".into(),
                title: "Nav One".into(),
            },
        };
        ext.observe_menu_command_event(&register("other.plugin"));
        assert!(render(&ext).1.is_empty());
        let plugin_id = "acme.acme-ext".to_owned();
        for event in [
            ExtensionHostEvent::PluginLoaded {
                plugin_id: plugin_id.clone(),
            },
            ExtensionHostEvent::PluginUnloaded {
                plugin_id: plugin_id.clone(),
            },
            ExtensionHostEvent::PluginQuarantined {
                plugin_id: plugin_id.clone(),
                reason: "trap".into(),
            },
        ] {
            ext.observe_menu_command_event(&register(&plugin_id));
            assert_eq!(render(&ext).1, [(0, "acme.nav1".to_owned())]);
            let revision = ext.menu_command_revision;
            ext.observe_menu_command_event(&register(&plugin_id));
            assert_eq!(ext.menu_command_revision, revision);
            ext.observe_menu_command_event(&event);
            assert_ne!(ext.menu_command_revision, revision);
            assert!(render(&ext).1.is_empty());
        }
        ext.observe_menu_command_event(&register(&plugin_id));
        ext.installed[0].disabled = true;
        assert!(render(&ext).0.is_empty());
    }

    #[test]
    fn filters_by_when_expr_and_sorts_by_group_and_order() {
        let ext = demo_extension();
        let no_sel = collect_ext_menu_items(
            Some(&ext),
            MenuLocation::EditorContext,
            WhenContext::EDITOR_FOCUS,
        );
        assert_eq!(
            no_sel.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["Nav One", "Nav Two", "Z Item"]
        );

        let with_sel = collect_ext_menu_items(
            Some(&ext),
            MenuLocation::EditorContext,
            WhenContext::EDITOR_FOCUS | WhenContext::EDITOR_HAS_SELECTION,
        );
        assert_eq!(
            with_sel
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Nav One", "Nav Two", "Selection Only", "Z Item"]
        );
    }
}
