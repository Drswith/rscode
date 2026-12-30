//! Loads the single canonical [`MenuRegistry`] from `specs/vscode-1.151.1-ref/{ref-menus,ref-commands-and-keys,ref-dom-boxes}.json`
//! (`ADR-0009` Decision B / `#452`).
//!
//! Resolves `title: null` menu entries using `ref-commands-and-keys.json` titles and platform-aware
//! `live_menus` labels, populates [`MenuId::StatusBarItemVisibility`] directly from
//! `StatusBarContext`, and augments dynamic extension/editor menu rows from `ref-dom-boxes.json`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::Value;

use super::registry::{MenuId, MenuItemEntry, MenuRegistry, SubmenuId};

const REF_MENUS_JSON: &str = include_str!("../../../../specs/vscode-1.151.1-ref/ref-menus.json");
const REF_COMMANDS_JSON: &str =
    include_str!("../../../../specs/vscode-1.151.1-ref/ref-commands-and-keys.json");
const REF_DOM_BOXES_JSON: &str =
    include_str!("../../../../specs/vscode-1.151.1-ref/ref-dom-boxes.json");

static GLOBAL_REGISTRY: OnceLock<MenuRegistry> = OnceLock::new();

/// Returns the lazily-initialized global [`MenuRegistry`] backed by `specs/vscode-1.151.1-ref/`.
///
/// Never called during settled frames (floating menus invoke builders only while open).
#[must_use]
pub fn global_menu_registry() -> &'static MenuRegistry {
    GLOBAL_REGISTRY.get_or_init(|| {
        let menus_val: Value =
            serde_json::from_str(REF_MENUS_JSON).expect("embedded ref-menus.json valid");
        let cmds_val: Value =
            serde_json::from_str(REF_COMMANDS_JSON).expect("embedded ref-commands-and-keys.json valid");
        let dom_val: Value =
            serde_json::from_str(REF_DOM_BOXES_JSON).expect("embedded ref-dom-boxes.json valid");
        load_registry_with_fallbacks(&menus_val, &cmds_val, &dom_val)
    })
}

/// Fallback display label for `title: null` entries where neither `ref-menus.json` nor
/// `ref-commands-and-keys.json` provides a title (`#452`).
fn platform_fallback_title(cmd_id: &str) -> Option<&'static str> {
    match cmd_id {
        "revealFileInOS" => Some(if cfg!(target_os = "macos") {
            "Reveal in Finder"
        } else if cfg!(target_os = "windows") {
            "Reveal in File Explorer"
        } else {
            "Open Containing Folder"
        }),
        "workbench.action.terminal.killViewOrEditor"
        | "workbench.action.terminal.killActiveTab" => Some("Kill Terminal"),
        "workbench.action.terminal.splitActiveTab" => Some(crate::nls::keys::CTX_SPLIT_TERMINAL.default_en),
        "workbench.action.terminal.unsplit" => Some("Unsplit Terminal"),
        "workbench.action.terminal.focus" => Some("Focus Terminal"),
        "workbench.action.terminal.sizeToContentWidth" => Some("Toggle Size to Content Width"),
        "workbench.action.terminal.rename" => Some(crate::nls::keys::EXPLORER_RENAME.default_en),
        "workbench.action.terminal.changeColor" => Some("Change Color..."),
        "workbench.action.terminal.changeIcon" => Some("Change Icon..."),
        "workbench.action.terminal.moveToTerminalPanel" => Some("Move into Terminal Panel"),
        "workbench.action.terminal.moveIntoNewWindow" => Some("Move Terminal into New Window"),
        "workbench.action.terminal.moveToEditor" => Some("Move Terminal into Editor Area"),
        "workbench.userDataSync.actions.showConflicts" => Some("Show Sync Conflicts"),
        _ => None,
    }
}

/// Maps a live Electron DOM menu label from `ref-dom-boxes.json` back to its canonical command ID
/// for dynamic menu entries contributed outside `bundle_ast`.
fn live_label_to_command_id(menu_id: MenuId, label: &str) -> Option<&'static str> {
    match (menu_id, label) {
        (MenuId::ExplorerContext, "Open in Integrated Terminal") => Some("openInTerminal"),
        (MenuId::ExplorerContext, "Open Timeline") => Some("filesExplorer.openTimeline"),
        (MenuId::EditorTitleContext, "Copy Path") => Some("copyFilePath"),
        (MenuId::EditorTitleContext, "Copy Relative Path") => Some("copyRelativeFilePath"),
        (MenuId::EditorTitleContext, "Reveal in Finder")
        | (MenuId::EditorTitleContext, "Reveal in File Explorer")
        | (MenuId::EditorTitleContext, "Open Containing Folder") => Some("revealFileInOS"),
        (MenuId::EditorTitleContext, "Reveal in Explorer View") => Some("revealInExplorer"),
        (MenuId::TitleBarContext, "Command Center") => Some("titleBar.toggleCommandCenter"),
        (MenuId::TitleBarContext, "Layout Controls") => Some("titleBar.toggleLayoutControls"),
        (MenuId::TitleBarContext, "Navigation Controls") => Some("titleBar.toggleNavigationControls"),
        (MenuId::EditorContext, "Go to Definition") => Some("editor.action.revealDefinition"),
        (MenuId::EditorContext, "Go to Type Definition") => Some("editor.action.goToTypeDefinition"),
        (MenuId::EditorContext, "Go to Source Definition") => Some("editor.action.sourceDefinition"),
        (MenuId::EditorContext, "Go to Implementations") => Some("editor.action.goToImplementation"),
        (MenuId::EditorContext, "Go to References") => Some("editor.action.goToReferences"),
        (MenuId::EditorContext, "Find All References") => Some("references-view.findReferences"),
        (MenuId::EditorContext, "Find All Implementations") => Some("references-view.findImplementations"),
        (MenuId::EditorContext, "Show Call Hierarchy") => Some("editor.showCallHierarchy"),
        (MenuId::EditorContext, "Rename Symbol") => Some("editor.action.rename"),
        (MenuId::EditorContext, "Change All Occurrences") => Some("editor.action.changeAll"),
        (MenuId::EditorContext, "Quick Fix...") => Some("editor.action.quickFix"),
        (MenuId::EditorContext, "Format Document") => Some("editor.action.formatDocument"),
        (MenuId::EditorContext, "Refactor...") => Some("editor.action.refactor"),
        (MenuId::EditorContext, "Source Action...") => Some("editor.action.sourceAction"),
        (MenuId::EditorContext, "Command Palette...") => Some("workbench.action.showCommands"),
        (MenuId::EditorContext, "Cut") => Some("editor.action.clipboardCutAction"),
        (MenuId::EditorContext, "Copy") => Some("editor.action.clipboardCopyAction"),
        (MenuId::EditorContext, "Paste") => Some("editor.action.clipboardPasteAction"),
        _ => None,
    }
}

/// Builds a [`MenuRegistry`] from `ref-menus.json`, enriching `title: null` rows from
/// `ref-commands-and-keys.json` and augmenting live DOM menu entries from `ref-dom-boxes.json`.
#[must_use]
pub fn load_registry_with_fallbacks(
    menus_val: &Value,
    cmds_val: &Value,
    dom_val: &Value,
) -> MenuRegistry {
    let mut cmd_titles: HashMap<&str, &str> = HashMap::new();
    if let Some(arr) = cmds_val.get("commands").and_then(Value::as_array) {
        for c in arr {
            if let (Some(id), Some(title)) = (
                c.get("id").and_then(Value::as_str),
                c.get("title").and_then(Value::as_str),
            ) && !title.trim().is_empty()
            {
                cmd_titles.insert(id, title);
            }
        }
    }

    let mut reg = MenuRegistry::new();
    let Some(menus) = menus_val.get("menus").and_then(Value::as_object) else {
        return reg;
    };

    let mut seen_cmds: HashSet<(MenuId, String)> = HashSet::new();
    for (menu_name, arr_val) in menus {
        let explorer = menu_name == "explorer/context";
        let tab = menu_name == "editor/title/context";
        let git_menu = match menu_name.as_str() {
            "scm/title" => Some(MenuId::ScmTitle),
            "scm/history/title" => Some(MenuId::ScmHistoryTitle),
            "scm/historyItem/context" => Some(MenuId::ScmHistoryItemContext),
            "scm/historyItemRef/context" => Some(MenuId::ScmHistoryItemRefContext),
            "scm/resourceGroup/context" => Some(MenuId::ScmResourceGroupContext),
            "scm/resourceState/context" => Some(MenuId::ScmResourceContext),
            _ => None,
        };
        let menu_id = if explorer {
            MenuId::ExplorerContext
        } else if tab {
            MenuId::EditorTitleContext
        } else if let Some(id) = git_menu.or_else(|| MenuId::parse(menu_name)) {
            id
        } else {
            continue;
        };
        let Some(arr) = arr_val.as_array() else {
            continue;
        };
        for item in arr {
            if (explorer && item["extension"] != "markdown-language-features" && item["extension"] != "typescript-language-features")
                || (tab && !matches!(item["command_id"].as_str(),
                    Some("typescript.findAllFileReferences" | "markdown.findAllFileReferences")))
                || (git_menu.is_some() && item["extension"] != "git")
            {
                continue;
            }
            let submenu_id = item
                .get("submenu_id")
                .and_then(Value::as_str)
                .and_then(SubmenuId::parse);
            let mut command_id = item
                .get("command_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mut raw_title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            // task.contribution.ts:367 — the AST dump resolves the computed
            // OpenUserTasksAction.ID to an unrelated SCM action in this slot.
            if menu_id == MenuId::GlobalActivity && item["group"] == "2_configuration"
                && item["order"] == 6 && command_id == "workbench.scm.action.setListViewMode"
            {
                command_id = "workbench.action.tasks.openUserTasks".into();
                raw_title = Some("Tasks");
            }
            let title_key = raw_title
                .or_else(|| match submenu_id {
                    Some(SubmenuId::Git(git)) => Some(git.label()),
                    _ => None,
                })
                .or_else(|| platform_fallback_title(&command_id))
                .or_else(|| cmd_titles.get(command_id.as_str()).copied())
                .or_else(|| item.get("nls_key").and_then(Value::as_str))
                .unwrap_or(&command_id)
                .to_owned();
            // In live Electron (`live_menus.EditorContext`), Cut/Copy/Paste sit at `9_cutcopypaste`
            // right above `z_commands`, NOT at `navigation` top.
            let group = if tab {
                // Both language manifests omit the group on editor/title/context.
                String::new()
            } else if menu_id == MenuId::EditorContext
                && matches!(
                    command_id.as_str(),
                    "editor.action.clipboardCutAction"
                        | "editor.action.clipboardCopyAction"
                        | "editor.action.clipboardPasteAction"
                )
            {
                "9_cutcopypaste".to_owned()
            } else if menu_id == MenuId::EditorContext && command_id == "workbench.output.action.clearOutput" {
                // output.contribution.ts:329 leaves this entry ungrouped. Only ViewTitle is navigation.
                String::new()
            } else {
                item.get("group")
                    .and_then(Value::as_str)
                    .unwrap_or("navigation")
                    .to_owned()
            };
            let order = if menu_id == MenuId::TerminalTabContext
                && command_id == "workbench.action.terminal.moveIntoNewWindow"
            {
                3
            } else {
                item.get("order")
                    .and_then(Value::as_f64)
                    .map_or(0, |n| n.round() as i32)
            };
            let mut when_expr = item
                .get("when")
                .and_then(Value::as_str)
                .map(str::to_owned);

            // userDataSync.ts:770–784 checks sync state. Manage disables the entry without a service.
            if menu_id == MenuId::GlobalActivity
                && command_id == "workbench.userDataSync.actions.turnOn"
                && when_expr.as_deref() == Some("sessionsViewPane.filter.showArchived")
            {
                when_expr = None;
            }

            // scmViewPane.ts:1550, computed context not present in the AST dump.
            if menu_id == MenuId::ScmResourceGroupContext && command_id == "workbench.scm.action.collapseAll" {
                when_expr = Some("scmViewMode == tree".into());
            }

            // extensions/markdown-language-features/package.json:777–788. Only Markdown
            // is supported by our language registry among the contributed language IDs.
            if (explorer || tab) && item["extension"] == "markdown-language-features" {
                when_expr = when_expr.map(|expr| expr.replace(
                    "resourceLangId =~ /^(markdown|prompt|instructions|chatagent|skill)$/",
                    "resourceLangId == markdown",
                ));
            }
            if tab && command_id == "typescript.findAllFileReferences" {
                // Use the built-in catalog fallback only for the languages in this declaration.
                when_expr = when_expr.map(|expr| expr.trim_start_matches("tsSupportsFileReferences && ").to_owned());
            }
            // imageCarousel.contribution.ts:162–171 is a computed clause missing in the AST dump.
            if command_id == "workbench.action.openImagesInCarousel" && when_expr.is_none() {
                when_expr = Some(
                    "config.imageCarousel.explorerContextMenu.enabled && (explorerResourceIsFolder || explorerResourceIsMedia)".to_owned(),
                );
            }

            // In live Electron, Explorer `Cut` is hidden on blank/root area.
            if menu_id == MenuId::ExplorerContext
                && command_id == "filesExplorer.cut"
                && when_expr.is_none()
            {
                when_expr = Some("!explorerResourceIsRoot".to_owned());
            }

            if !command_id.is_empty() {
                seen_cmds.insert((menu_id, command_id.clone()));
            }
            reg.register(MenuItemEntry {
                menu_id,
                submenu_id,
                command_id,
                title_key,
                group,
                order,
                when_expr,
            });
        }
    }

    // Derive `StatusBarItemVisibility` directly from `StatusBarContext` `1_live` rows.
    let sb_items: Vec<MenuItemEntry> = reg
        .entries_for(MenuId::StatusBarContext)
        .filter(|e| e.group == "1_live" && !e.command_id.is_empty())
        .cloned()
        .map(|mut e| {
            e.menu_id = MenuId::StatusBarItemVisibility;
            e
        })
        .collect();
    reg.extend(sb_items);

    // Augment dynamic items recorded in `ref-dom-boxes.json` `live_menus`.
    augment_from_live_menus(&mut reg, dom_val, &mut seen_cmds);

    // Include `Quick Fix...` in `EditorContext` gated on diagnostics being present in the active
    // file (matching live Electron `03_07` when clean and preserving `m10_tooltips_and_menus`).
    if seen_cmds.insert((MenuId::EditorContext, "editor.action.quickFix".to_owned())) {
        reg.register(MenuItemEntry {
            menu_id: MenuId::EditorContext,
            submenu_id: None,
            command_id: "editor.action.quickFix".to_owned(),
            title_key: "Quick Fix...".to_owned(),
            group: "1_modification".to_owned(),
            order: 5,
            when_expr: Some("editorHasDiagnostics".to_owned()),
        });
    }

    // Dynamic contributions from themes.contribution.ts:903 and
    // modernUI.contribution.ts:71. Visibility depends on the invoking window.
    for (submenu_id, title, order) in [
        (SubmenuId::ThemesSubMenu, "Themes", 7),
        (SubmenuId::LayoutDensityMenu, "Layout Density", 8),
    ] {
        reg.register(MenuItemEntry {
            menu_id: MenuId::GlobalActivity,
            submenu_id: Some(submenu_id),
            command_id: String::new(),
            title_key: title.into(),
            group: "2_configuration".into(),
            order,
            when_expr: None,
        });
    }

    // fileActions.contribution.ts:693 and editor.contribution.ts:418,521 use
    // computed menu IDs and static action properties missing from the AST export.
    for (menu_id, id, title, group, order) in [
        // quickAccess.contribution.ts:91
        (MenuId::GlobalActivity, "workbench.action.showCommands", "Command Palette...", "1_command", 1),
        (MenuId::EditorTabsBarContext, "workbench.action.files.newUntitledFile", "New Text File", "1_file", 10),
        (MenuId::EditorTabsBarContext, "workbench.action.quickOpen", "Open File...", "1_file", 20),
        (MenuId::EditorTabsBarContext, "workbench.action.configureEditorTabs", "Configure Tabs", "9_configure", 10),
        (MenuId::EditorTitle, "workbench.action.configureEditor", "Configure Editors", "9_configure", 10),
    ] {
        if seen_cmds.insert((menu_id, id.to_owned())) {
            reg.register(MenuItemEntry {
                menu_id,
                submenu_id: None,
                command_id: id.into(),
                title_key: title.into(),
                group: group.into(),
                order,
                when_expr: None,
            });
        }
    }

    // Spread menu arrays in terminalActions.ts:1113–1170 and
    // terminal.history.contribution.ts:117–142 are not expanded in the AST dump.
    for (id, title, group, order) in [
        ("workbench.action.terminal.scrollToPreviousCommand", "Scroll to Previous Command", "navigation", 4),
        ("workbench.action.terminal.scrollToNextCommand", "Scroll to Next Command", "navigation", 5),
        ("workbench.action.terminal.goToRecentDirectory", "Go to Recent Directory...", "shellIntegration", 0),
    ] {
        if seen_cmds.insert((MenuId::ViewTitle, id.to_owned())) {
            reg.register(MenuItemEntry {
                menu_id: MenuId::ViewTitle,
                submenu_id: None,
                command_id: id.into(),
                title_key: title.into(),
                group: group.into(),
                order,
                when_expr: Some("view == 'terminal'".into()),
            });
        }
    }

    // scmViewPane.ts:1127–1133, 1248–1315 and 1419–1450 use a locally constructed MenuId.
    reg.register(MenuItemEntry {
        menu_id: MenuId::ScmTitle, submenu_id: Some(SubmenuId::ScmViewSort),
        command_id: String::new(), title_key: "View & Sort".into(),
        group: "0_view&sort".into(), order: 1,
        when_expr: Some("view == workbench.scm && scmRepositoryCount != 0".into()),
    });
    for (id, title, group) in [
        ("workbench.scm.action.setListViewMode", "View as List", "1_viewmode"),
        ("workbench.scm.action.setTreeViewMode", "View as Tree", "1_viewmode"),
        ("workbench.scm.action.setSortKey.name", "Sort Changes by Name", "2_sort"),
        ("workbench.scm.action.setSortKey.path", "Sort Changes by Path", "2_sort"),
        ("workbench.scm.action.setSortKey.status", "Sort Changes by Status", "2_sort"),
    ] {
        reg.register(MenuItemEntry {
            menu_id: SubmenuId::ScmViewSort.target(), submenu_id: None,
            command_id: id.into(), title_key: title.into(), group: group.into(), order: 0, when_expr: None,
        });
    }

    // ManageExtensionAction.getActionGroups (extensionsActions.ts:1417–1476) composes
    // the management groups before ExtensionContext's copy/configure/recommendations.
    for (command, title, group, order, when) in [
        ("extensions.enableGlobally", "Enable", "0_1_enable", 1, "extensionStatus == installed"),
        ("extensions.enableForWorkspace", "Enable (Workspace)", "0_1_enable", 2, "extensionStatus == installed"),
        ("extensions.disableGlobally", "Disable", "0_2_disable", 1, "extensionStatus == installed"),
        ("extensions.disableForWorkspace", "Disable (Workspace)", "0_2_disable", 2, "extensionStatus == installed"),
        ("workbench.extensions.action.toggleAutoUpdateForExtension", "Auto Update", "0_3_update", 1, "extensionStatus == installed"),
        ("workbench.extensions.action.toggleAutoUpdatesForPublisher", "Auto Update All (From Publisher)", "0_3_update", 2, "extensionStatus == installed"),
        ("workbench.extensions.action.install.anotherVersion", "Install Specific Version...", "0_4_version", 1, "extensionStatus == installed"),
        ("extensions.uninstall", "Uninstall", "0_4_version", 2, "extensionStatus == installed"),
        ("extensions.install", "Install", "0_4_version", 1, "extensionStatus == uninstalled"),
        ("workbench.extensions.action.toggleApplyToAllProfiles", "Apply Extension to all Profiles", "2_configure", 3, "extensionStatus == installed && !isDefaultApplicationScopedExtension && !isBuiltinExtension && !isWorkspaceScopedExtension"),
        ("workbench.extensions.action.addExtensionToWorkspaceRecommendations", "Add to Workspace Recommendations", "3_recommendations", 2, "workbenchState != empty && !isBuiltinExtension && !isExtensionWorkspaceRecommended && !isUserIgnoredRecommendation && extensionSource != resource"),
    ] {
        let menu_id = MenuId::ExtensionContext;
        if seen_cmds.insert((menu_id, command.to_owned())) {
            reg.register(MenuItemEntry {
                menu_id, submenu_id: None, command_id: command.into(), title_key: title.into(),
                group: group.into(), order, when_expr: Some(when.into()),
            });
        }
    }

    // Actions contributed programmatically outside the AST dump.
    for (menu_id, command_id, title_key, group, order) in [
        (MenuId::DebugConsoleContext, "repl.action.find", "Debug Console: Focus Find", "zz_find", 1),
        (MenuId::EditorContext, "workbench.action.showCommands", "Command Palette...", "z_commands", 1),
        (MenuId::ProblemsPanelContext, "problems.action.copy", "Copy", "1_cutcopypaste", 10),
        (MenuId::ProblemsPanelContext, "problems.action.copyMessage", "Copy Message", "1_cutcopypaste", 20),
        (MenuId::ProblemsPanelContext, "editor.action.quickFix", "Quick Fix...", "2_fix", 10),
    ] {
        if seen_cmds.insert((menu_id, command_id.to_owned())) {
            reg.register(MenuItemEntry {
                menu_id,
                submenu_id: None,
                command_id: command_id.to_owned(),
                title_key: title_key.to_owned(),
                group: group.to_owned(),
                order,
                when_expr: None,
            });
        }
    }

    reg
}

fn augment_from_live_menus(
    reg: &mut MenuRegistry,
    dom_val: &Value,
    seen_cmds: &mut HashSet<(MenuId, String)>,
) {
    let Some(live) = dom_val.get("live_menus").and_then(Value::as_object) else {
        return;
    };

    for (live_key, menu_id) in [
        ("ExplorerContext_file", MenuId::ExplorerContext),
        ("ExplorerContext_blank", MenuId::ExplorerContext),
        ("EditorTitleContext", MenuId::EditorTitleContext),
        ("TitleBarContext", MenuId::TitleBarContext),
        ("EditorContext", MenuId::EditorContext),
    ] {
        let Some(items) = live
            .get(live_key)
            .and_then(|v| v.get("items"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        let mut group_idx = 0_usize;
        let mut order = 0_i32;
        for it in items {
            if it.get("kind").and_then(Value::as_str) == Some("separator") {
                group_idx += 1;
                order = 0;
                continue;
            }
            let Some(label) = it.get("label").and_then(Value::as_str) else {
                continue;
            };
            let Some(cmd_id) = live_label_to_command_id(menu_id, label) else {
                continue;
            };
            order += 10;
            if !seen_cmds.insert((menu_id, cmd_id.to_owned())) {
                continue;
            }
            let title = if cmd_id == "revealFileInOS" {
                platform_fallback_title(cmd_id).unwrap_or(label)
            } else {
                label
            };
            let group = match (menu_id, cmd_id) {
                (MenuId::ExplorerContext, "openInTerminal") => "navigation".to_owned(),
                (MenuId::ExplorerContext, "filesExplorer.openTimeline") => "4b_timeline".to_owned(),
                (MenuId::EditorTitleContext, "copyFilePath") => "1_cutcopypaste".to_owned(),
                (MenuId::EditorTitleContext, "copyRelativeFilePath") => "1_cutcopypaste".to_owned(),
                (MenuId::EditorTitleContext, "revealFileInOS") => "2_files".to_owned(),
                (MenuId::EditorTitleContext, "revealInExplorer") => "2_files".to_owned(),
                (MenuId::EditorContext, "editor.action.revealDefinition") => "0_goto".to_owned(),
                (MenuId::EditorContext, "editor.action.goToTypeDefinition") => "0_goto".to_owned(),
                (MenuId::EditorContext, "editor.action.sourceDefinition") => "0_goto".to_owned(),
                (MenuId::EditorContext, "editor.action.goToImplementation") => "0_goto".to_owned(),
                (MenuId::EditorContext, "editor.action.goToReferences") => "0_goto".to_owned(),
                (MenuId::EditorContext, "references-view.findReferences") => "0b_references".to_owned(),
                (MenuId::EditorContext, "references-view.findImplementations") => "0b_references".to_owned(),
                (MenuId::EditorContext, "editor.showCallHierarchy") => "0b_references".to_owned(),
                (MenuId::EditorContext, "editor.action.rename") => "1_modification".to_owned(),
                (MenuId::EditorContext, "editor.action.changeAll") => "1_modification".to_owned(),
                (MenuId::EditorContext, "editor.action.formatDocument") => "1_modification".to_owned(),
                (MenuId::EditorContext, "editor.action.refactor") => "1_modification".to_owned(),
                (MenuId::EditorContext, "editor.action.sourceAction") => "1_modification".to_owned(),
                (MenuId::EditorContext, "editor.action.clipboardCutAction") => "9_cutcopypaste".to_owned(),
                (MenuId::EditorContext, "editor.action.clipboardCopyAction") => "9_cutcopypaste".to_owned(),
                (MenuId::EditorContext, "editor.action.clipboardPasteAction") => "9_cutcopypaste".to_owned(),
                (MenuId::EditorContext, "workbench.action.showCommands") => "z_commands".to_owned(),
                _ => format!("{group_idx}_live"),
            };
            let entry_order = match (menu_id, cmd_id) {
                (MenuId::ExplorerContext, "openInTerminal") => 30,
                (MenuId::EditorTitleContext, "copyFilePath") => 10,
                (MenuId::EditorTitleContext, "copyRelativeFilePath") => 20,
                (MenuId::EditorTitleContext, "revealFileInOS") => 10,
                (MenuId::EditorTitleContext, "revealInExplorer") => 20,
                (MenuId::EditorContext, "editor.action.revealDefinition") => 10,
                (MenuId::EditorContext, "editor.action.goToTypeDefinition") => 20,
                (MenuId::EditorContext, "editor.action.sourceDefinition") => 30,
                (MenuId::EditorContext, "editor.action.goToImplementation") => 40,
                (MenuId::EditorContext, "editor.action.goToReferences") => 50,
                (MenuId::EditorContext, "references-view.findReferences") => 10,
                (MenuId::EditorContext, "references-view.findImplementations") => 20,
                (MenuId::EditorContext, "editor.showCallHierarchy") => 30,
                (MenuId::EditorContext, "editor.action.rename") => 10,
                (MenuId::EditorContext, "editor.action.changeAll") => 20,
                (MenuId::EditorContext, "editor.action.formatDocument") => 30,
                (MenuId::EditorContext, "editor.action.refactor") => 40,
                (MenuId::EditorContext, "editor.action.sourceAction") => 50,
                _ => order,
            };
            // goToCommands.ts:289, rename.ts:367 and formatActions.ts:220 require providers.
            // shortcut: plaintext has no configured providers, use capability flags once available.
            let when_expr = match (menu_id, cmd_id) {
                (MenuId::EditorContext, "editor.action.revealDefinition" | "editor.action.goToTypeDefinition"
                    | "editor.action.sourceDefinition" | "editor.action.goToImplementation"
                    | "editor.action.goToReferences" | "references-view.findReferences"
                    | "references-view.findImplementations" | "editor.showCallHierarchy"
                    | "editor.action.rename" | "editor.action.formatDocument"
                    | "editor.action.sourceAction") => Some("resourceLangId != plaintext".into()),
                _ => None,
            };
            reg.register(MenuItemEntry {
                menu_id,
                submenu_id: None,
                command_id: cmd_id.to_owned(),
                title_key: title.to_owned(),
                group,
                order: entry_order,
                when_expr,
            });
        }
    }
}
