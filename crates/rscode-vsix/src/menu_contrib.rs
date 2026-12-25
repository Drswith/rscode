//! Declarative `contributes.commands` and `contributes.menus` parsing for `.vsix` packages (`M10`).

use serde::{Deserialize, Serialize};

/// Supported VS Code context menu mount points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuLocation {
    /// `editor/context`
    EditorContext,
    /// `explorer/context`
    ExplorerContext,
    /// `editor/title/context`
    EditorTitleContext,
    /// `scm/resourceState/context`
    ScmResourceStateContext,
}

impl MenuLocation {
    /// Returns the canonical VS Code `contributes.menus` key name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EditorContext => "editor/context",
            Self::ExplorerContext => "explorer/context",
            Self::EditorTitleContext => "editor/title/context",
            Self::ScmResourceStateContext => "scm/resourceState/context",
        }
    }
}

/// Command metadata declared under `contributes.commands`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandContribution {
    /// Canonical extension command identifier.
    #[serde(default)]
    pub command: String,
    /// Human-readable command title.
    #[serde(default)]
    pub title: String,
    /// Optional category prefix (e.g. `"Formatter"`).
    #[serde(default)]
    pub category: Option<String>,
}

impl CommandContribution {
    /// Returns `"Category: Title"` when a non-empty category is present, else `"Title"`.
    #[must_use]
    pub fn display_title(&self) -> String {
        let title = self.title.trim();
        let base = if title.is_empty() {
            self.command.as_str()
        } else {
            title
        };
        if let Some(cat) = self.category.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            format!("{cat}: {base}")
        } else {
            base.to_owned()
        }
    }

    /// Substitutes `%key%` NLS placeholders in `title` and `category`.
    pub fn substitute_nls(&mut self, replacer: &impl Fn(&str) -> String) {
        self.title = replacer(&self.title);
        if let Some(cat) = self.category.as_mut() {
            *cat = replacer(cat);
        }
    }
}

/// Submenu definition declared under `contributes.submenus`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmenuContribution {
    /// Submenu identifier referenced by `contributes.menus` entries.
    #[serde(default)]
    pub id: String,
    /// Display label (supports `%key%` placeholders).
    #[serde(default)]
    pub label: String,
    /// Optional Codicon or light/dark icon path object.
    #[serde(default)]
    pub icon: Option<serde_json::Value>,
}

impl SubmenuContribution {
    /// Substitutes `%key%` NLS placeholders in `label`.
    pub fn substitute_nls(&mut self, replacer: &impl Fn(&str) -> String) {
        self.label = replacer(&self.label);
    }
}

/// Single entry inside a `contributes.menus` array.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemContribution {
    /// Command identifier referenced in `contributes.commands` (or built-in command).
    #[serde(default)]
    pub command: String,
    /// Optional submenu identifier referenced in `contributes.submenus`.
    #[serde(default)]
    pub submenu: Option<String>,
    /// Optional VS Code `when` context clause.
    #[serde(default)]
    pub when: Option<String>,
    /// Optional menu group and sort order (e.g. `"navigation@1"`, `"1_modification@2"`).
    #[serde(default)]
    pub group: Option<String>,
    /// Optional alternate command when modifier key is held.
    #[serde(default)]
    pub alt: Option<String>,
}

/// Parsed `contributes.menus` section for supported workbench context menu zones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuContributions {
    /// Items mounted in the editor code canvas context menu.
    #[serde(default, rename = "editor/context")]
    pub editor_context: Vec<MenuItemContribution>,
    /// Items mounted in the Explorer row context menu.
    #[serde(default, rename = "explorer/context")]
    pub explorer_context: Vec<MenuItemContribution>,
    /// Items mounted in the editor tab title context menu.
    #[serde(default, rename = "editor/title/context")]
    pub editor_title_context: Vec<MenuItemContribution>,
    /// Items mounted in the Source Control resource row context menu.
    #[serde(default, rename = "scm/resourceState/context")]
    pub scm_resource_state_context: Vec<MenuItemContribution>,
}

impl MenuContributions {
    /// Returns all menu items declared for `location`.
    #[must_use]
    pub fn items_for(&self, location: MenuLocation) -> &[MenuItemContribution] {
        match location {
            MenuLocation::EditorContext => &self.editor_context,
            MenuLocation::ExplorerContext => &self.explorer_context,
            MenuLocation::EditorTitleContext => &self.editor_title_context,
            MenuLocation::ScmResourceStateContext => &self.scm_resource_state_context,
        }
    }

    /// Returns `true` if no supported context menu locations have contributed entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.editor_context.is_empty()
            && self.explorer_context.is_empty()
            && self.editor_title_context.is_empty()
            && self.scm_resource_state_context.is_empty()
    }
}

/// Splits a VS Code menu `group` spec such as `"1_modification@2"` into `("1_modification", 2)`.
#[must_use]
pub fn parse_menu_group(group: Option<&str>) -> (&str, i32) {
    let Some(raw) = group.map(str::trim).filter(|g| !g.is_empty()) else {
        return ("z_commands", i32::MAX);
    };
    if let Some((name, ord_str)) = raw.rsplit_once('@') {
        let ord = ord_str.trim().parse::<i32>().unwrap_or(i32::MAX);
        let group_name = name.trim();
        (if group_name.is_empty() { "z_commands" } else { group_name }, ord)
    } else {
        (raw, i32::MAX)
    }
}

/// Resolves the display title for `command_id` using `contributes.commands` (falling back to the ID).
#[must_use]
pub fn resolve_command_title(command_id: &str, commands: &[CommandContribution]) -> String {
    commands
        .iter()
        .find(|c| c.command == command_id)
        .map(CommandContribution::display_title)
        .unwrap_or_else(|| command_id.to_owned())
}

/// Resolves the display label for `submenu_id` using `contributes.submenus` (falling back to the ID).
#[must_use]
pub fn resolve_submenu_label(submenu_id: &str, submenus: &[SubmenuContribution]) -> String {
    submenus
        .iter()
        .find(|s| s.id == submenu_id)
        .map(|s| {
            let trimmed = s.label.trim();
            if trimmed.is_empty() {
                s.id.clone()
            } else {
                trimmed.to_owned()
            }
        })
        .unwrap_or_else(|| submenu_id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_extension_manifest_jsonc;
    use std::path::PathBuf;

    #[test]
    fn parses_contributes_commands_and_menus_from_package_json() {
        let jsonc = r#"{
            "name": "demo-menus",
            "publisher": "acme",
            "version": "1.0.0",
            "contributes": {
                "commands": [
                    {
                        "command": "acme.formatCustom",
                        "title": "Format Custom",
                        "category": "Acme"
                    },
                    {
                        "command": "acme.inspectFile",
                        "title": "Inspect File"
                    }
                ],
                "menus": {
                    "editor/context": [
                        { "command": "acme.formatCustom", "when": "editorTextFocus", "group": "1_modification@2" }
                    ],
                    "explorer/context": [
                        { "command": "acme.inspectFile", "group": "navigation@1" }
                    ],
                    "editor/title/context": [
                        { "command": "acme.inspectFile", "group": "navigation" }
                    ],
                    "scm/resourceState/context": [
                        { "command": "acme.formatCustom", "when": "!inQuickOpen", "group": "2_workspace@5" }
                    ]
                }
            }
        }"#;
        let pkg = parse_extension_manifest_jsonc(jsonc, PathBuf::from("/tmp/ext")).unwrap();
        assert_eq!(pkg.contributes.commands.len(), 2);
        assert_eq!(
            resolve_command_title("acme.formatCustom", &pkg.contributes.commands),
            "Acme: Format Custom"
        );
        assert_eq!(
            resolve_command_title("acme.inspectFile", &pkg.contributes.commands),
            "Inspect File"
        );
        assert_eq!(
            resolve_command_title("acme.unknown", &pkg.contributes.commands),
            "acme.unknown"
        );
        assert_eq!(
            pkg.contributes.menus.items_for(MenuLocation::EditorContext).len(),
            1
        );
        assert_eq!(
            pkg.contributes.menus.items_for(MenuLocation::ExplorerContext).len(),
            1
        );
        assert_eq!(
            pkg.contributes.menus.items_for(MenuLocation::EditorTitleContext).len(),
            1
        );
        assert_eq!(
            pkg.contributes.menus.items_for(MenuLocation::ScmResourceStateContext).len(),
            1
        );
        assert_eq!(parse_menu_group(Some("1_modification@2")), ("1_modification", 2));
        assert_eq!(parse_menu_group(Some("navigation")), ("navigation", i32::MAX));
        assert_eq!(parse_menu_group(None), ("z_commands", i32::MAX));
    }
}
