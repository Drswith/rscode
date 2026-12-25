//! Dynamic mounting of `.vsix` `contributes.menus` entries filtered by `WhenExpr` (`M10`).

use cpui::Ui;
use rscode_vsix::{MenuLocation, parse_menu_group, resolve_command_title};
use rscode_workspace::{WhenContext, WhenExpr};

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
    let Some(clause) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    WhenExpr::parse(clause).is_ok_and(|expr| expr.matches(ctx))
}

fn group_rank(group_name: &str) -> u8 {
    if group_name == "navigation" {
        0
    } else if group_name == "z_commands" {
        2
    } else {
        1
    }
}

/// Collects, `WhenExpr`-filters, and canonically sorts all enabled extension menu contributions
/// targeting `location`.
#[must_use]
pub fn collect_ext_menu_items(
    extensions: Option<&ExtensionsState>,
    location: MenuLocation,
    ctx: WhenContext,
) -> Vec<ResolvedExtMenuItem> {
    let Some(ext) = extensions else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for rec in &ext.installed {
        if rec.disabled {
            continue;
        }
        let entries = rec.pkg.contributes.menus.items_for(location);
        if entries.is_empty() {
            continue;
        }
        for entry in entries {
            let cmd = entry.command.trim();
            if cmd.is_empty() || !ext_when_matches(entry.when.as_deref(), ctx) {
                continue;
            }
            let (group_name, order) = parse_menu_group(entry.group.as_deref());
            let title = resolve_command_title(cmd, &rec.pkg.contributes.commands);
            items.push(ResolvedExtMenuItem {
                command: cmd.to_owned(),
                title,
                group_name: group_name.to_owned(),
                order,
            });
        }
    }
    items.sort_by(|a, b| {
        group_rank(&a.group_name)
            .cmp(&group_rank(&b.group_name))
            .then_with(|| a.group_name.cmp(&b.group_name))
            .then_with(|| a.order.cmp(&b.order))
            .then_with(|| a.title.cmp(&b.title))
    });
    items
}

/// Renders dynamically mounted extension menu contributions inside an open `ui.context_menu`
/// body, separating distinct groups with `ui.menu_separator()`.
///
/// Only runs when the context menu is open, ensuring zero steady-frame allocations when closed.
pub fn render_ext_menu_section(
    ui: &mut Ui<'_>,
    extensions: Option<&ExtensionsState>,
    location: MenuLocation,
    ctx: WhenContext,
) -> Option<String> {
    let items = collect_ext_menu_items(extensions, location, ctx);
    if items.is_empty() {
        return None;
    }
    let mut chosen = None;
    let mut prev_group: Option<&str> = None;
    for item in &items {
        if prev_group != Some(item.group_name.as_str()) {
            ui.menu_separator();
            prev_group = Some(item.group_name.as_str());
        }
        if ui.menu_item(item.title.as_str()).clicked() {
            chosen = Some(item.command.clone());
        }
    }
    chosen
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
        let id = menu.item(item.title).id();
        mapping.push((id, item.command));
    }
    mapping
}

#[cfg(test)]
mod tests {
    use super::*;
    use rscode_vsix::parse_extension_manifest_jsonc;
    use std::path::PathBuf;

    use crate::extensions::ExtensionRecord;

    #[test]
    fn filters_by_when_expr_and_sorts_by_group_and_order() {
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
            with_sel.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["Nav One", "Nav Two", "Selection Only", "Z Item"]
        );
    }
}
