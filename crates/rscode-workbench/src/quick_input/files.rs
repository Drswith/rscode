//! Quick Open mode guides, recent files and workspace matches.
use std::path::{Path, PathBuf};

use super::{QuickInputAction, QuickInputItem, parse_file_location_query};
use crate::WorkbenchApp;

// anythingQuickAccess.ts: apply the workspace search limit before building picker rows.
const MAX_FILE_RESULTS: usize = 512;

impl WorkbenchApp {
    pub(super) fn quick_input_file_items(&self) -> Vec<QuickInputItem> {
        let parsed = parse_file_location_query(&self.quick_input_query);
        let mut items = Vec::new();

        // The command center adds the quick access mode guide before file history.
        let history_only = parsed.path_query.is_empty();
        if history_only && self.quick_input_from_command_center {
            let platform = self.keymap.platform();
            let key_for = |cmd: rscode_workspace::CommandId| -> String {
                self.keymap
                    .chord_for(cmd, self.when_context())
                    .or_else(|| self.keymap.rule_for(cmd).map(|r| r.chord))
                    .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                    .unwrap_or_default()
            };
            items.push(QuickInputItem::new(
                "Go to File",
                "",
                key_for(rscode_workspace::CommandId::QUICK_OPEN),
                QuickInputAction::SetQuery(String::new()),
            ));
            let show_cmd_hint = if platform == rscode_workspace::Platform::MacOs {
                self.keymap
                    .rules()
                    .iter()
                    .filter(|r| r.command == rscode_workspace::CommandId::SHOW_COMMANDS)
                    .map(|r| crate::tooltip::DisplayChord::new(r.chord, platform).to_string())
                    .find(|s| s.contains('⌘'))
                    .unwrap_or_else(|| key_for(rscode_workspace::CommandId::SHOW_COMMANDS))
            } else {
                key_for(rscode_workspace::CommandId::SHOW_COMMANDS)
            };
            items.push(QuickInputItem::new(
                "Show and Run Commands",
                ">",
                show_cmd_hint,
                QuickInputAction::SetQuery(">".to_owned()),
            ));
            items.push(QuickInputItem::new(
                "Search for Text",
                "%",
                "",
                QuickInputAction::RunCommand(rscode_workspace::CommandId::VIEW_SEARCH),
            ));
            items.push(QuickInputItem::new(
                "Go to Symbol in Editor",
                "@",
                crate::quick_input::ref_command_catalog()
                    .get("workbench.action.gotoSymbol")
                    .and_then(|e| e.key_for_platform(platform))
                    .and_then(|spec| {
                        rscode_workspace::KeyChord::parse_for_platform(spec, platform).ok()
                    })
                    .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                    .unwrap_or_default(),
                QuickInputAction::SetQuery("@".to_owned()),
            ));
            if self.command_enabled(rscode_workspace::CommandId::VIEW_DEBUG) {
                items.push(QuickInputItem::new(
                    "Start Debugging",
                    "debug",
                    "",
                    QuickInputAction::RunCommand(rscode_workspace::CommandId::VIEW_DEBUG),
                ));
            }
            items.push(QuickInputItem::new(
                "Run Task",
                "task",
                "",
                QuickInputAction::SetQuery("task ".to_owned()),
            ));
            items.push(QuickInputItem::new(
                "More",
                "?",
                "",
                QuickInputAction::SetQuery("?".to_owned()),
            ));
        }

        // anythingQuickAccess.ts: an empty query only lists editor history.
        if history_only {
            let mut recent = self.nav_history.recent_files().to_vec();
            if recent.is_empty() && let Some(group) = self.editor_groups.active_group() {
                for tab in group.active_tab_ref().into_iter().chain(&group.tabs) {
                    if tab.kind == crate::TabKind::Text && !recent.contains(&tab.rel_path) {
                        recent.push(tab.rel_path.clone());
                    }
                }
            }
            let first = items.len();
            for rel in recent {
                let Some(label) = self.known_file_name(&rel) else { continue };
                let detail = rel.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let lang = rscode_syntax::LanguageId::from_path(&rel);
                let item = QuickInputItem::new(label, detail, "", QuickInputAction::OpenFile(rel.clone()))
                    .with_file_icon(rel, lang)
                    .with_plain_hint()
                    .allow_open_to_side();
                items.push(if items.len() == first {
                    item.with_inline_group("recently opened")
                } else {
                    item
                });
            }
            return items;
        }

        let location_hint = parsed.line_1.map(|line| {
            parsed.col_1.map_or_else(
                || format!("Ln {line}"),
                |col| format!("Ln {line}, Col {col}"),
            )
        });

        if self.multi_root.workspace.roots().len() >= 2 {
            for cand in self
                .multi_root
                .workspace
                .fuzzy_match_files(parsed.path_query, MAX_FILE_RESULTS)
            {
                let abs = self
                    .multi_root
                    .workspace
                    .root(cand.root_id)
                    .map(|r| r.root_path.join(&cand.rel_path))
                    .unwrap_or_else(|| cand.rel_path.clone());
                let detail = format!("{} • {}", cand.display_name, cand.rel_path.display());
                let hint = location_hint
                    .clone()
                    .unwrap_or_else(|| cand.language.display_name().to_owned());
                let action = make_file_action(abs, parsed.line_1, parsed.col_1);
                let item = QuickInputItem::new(cand.name, detail, hint, action)
                    .with_file_icon(cand.rel_path.clone(), cand.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                items.push(item);
            }
        } else if let Some(index) = &self.workspace_index {
            for cand in index.fuzzy_match_files(parsed.path_query, MAX_FILE_RESULTS) {
                let detail = cand.rel_path.to_string_lossy().into_owned();
                let hint = location_hint
                    .clone()
                    .unwrap_or_else(|| cand.language.display_name().to_owned());
                let action = make_file_action(cand.rel_path.clone(), parsed.line_1, parsed.col_1);
                let item = QuickInputItem::new(cand.name, detail, hint, action)
                    .with_file_icon(cand.rel_path.clone(), cand.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                items.push(item);
            }
        } else {
            let path_lower = parsed.path_query.to_ascii_lowercase();
            for f in &self.workspace_files {
                let rel_str = f.rel_path.to_string_lossy();
                if !f.name.to_ascii_lowercase().contains(&path_lower)
                    && !rel_str.to_ascii_lowercase().contains(&path_lower)
                {
                    continue;
                }
                let detail = rel_str.into_owned();
                let hint = location_hint
                    .clone()
                    .unwrap_or_else(|| f.language.display_name().to_owned());
                let action = make_file_action(f.rel_path.clone(), parsed.line_1, parsed.col_1);
                let item = QuickInputItem::new(f.name.clone(), detail, hint, action)
                    .with_file_icon(f.rel_path.clone(), f.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                items.push(item);
            }
        }
        items
    }

    fn known_file_name(&self, rel: &Path) -> Option<String> {
        if let Some(f) = self.workspace_files.iter().find(|f| f.rel_path == rel) {
            return Some(f.name.clone());
        }
        // Navigation history already holds a workspace-relative path. Never stat it in ui().
        if self.workspace_index.is_some()
            || self.path_to_buffer.get(rel).is_some_and(|id| self.buffers.contains_key(id))
        {
            return Some(rel.file_name()?.to_string_lossy().into_owned());
        }
        None
    }
}

fn make_file_action(path: PathBuf, line_1: Option<u32>, col_1: Option<u32>) -> QuickInputAction {
    if let Some(line) = line_1 {
        QuickInputAction::OpenLocation {
            path,
            line_0: line.saturating_sub(1),
            col_utf16: col_1.unwrap_or(1).saturating_sub(1),
        }
    } else {
        QuickInputAction::OpenFile(path)
    }
}

#[test]
fn quick_open_preview_requires_both_settings_and_reuses_only_the_preview() {
    for enable in [true, false] {
        let mut app = WorkbenchApp::default();
        let settings = format!(
            r#"{{"workbench.editor.enablePreview":{enable},"workbench.editor.enablePreviewFromQuickOpen":true}}"#
        );
        app.apply_settings_jsonc(Some(&settings), None).unwrap();
        let action = QuickInputAction::OpenFile("README.md".into());
        app.apply_quick_input_action(action.clone());
        let group = app.editor_groups.active_group().unwrap();
        let tab = group.active_tab_ref().unwrap();
        assert_eq!(tab.title, "README.md");
        assert_eq!(tab.is_preview, enable);
        assert_eq!(group.tabs.iter().any(|t| t.title == "workbench.ts"), !enable);
        app.apply_quick_input_action(action.into_open_to_side());
        assert_eq!(app.editor_groups.leaf_count(), 2);
        let side = app.editor_groups.active_group().unwrap().active_tab_ref().unwrap();
        assert_eq!(side.title, "README.md");
    }
}

#[test]
fn empty_quick_open_skips_terminal_tabs_and_unvisited_files() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.editor_groups = crate::EditorGroups::new(Vec::new());
    app.workspace_index = Some(rscode_workspace::WorkspaceIndex::from_relative_paths(
        "workspace".into(),
        vec!["unvisited.rs".into()],
    ));
    app.execute_command(rscode_workspace::CommandId("workbench.action.createTerminalEditor"));
    assert!(app.terminal_editor_id().is_some());
    assert!(app.nav_history.recent_files().is_empty());
    assert!(app.quick_input_file_items().is_empty());
    app.quick_input_query = "  ".into();
    assert!(app.quick_input_file_items().is_empty());
}

#[test]
fn quick_open_workspace_results_reach_the_last_match_within_the_limit() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.quick_input_query = "entry-".into();
    for (count, expected) in [(120, 120), (513, 512)] {
        let paths = (0..count).map(|i| PathBuf::from(format!("entry-{i:03}.rs"))).collect();
        app.workspace_index = Some(rscode_workspace::WorkspaceIndex::from_relative_paths("workspace".into(), paths));
        let items = app.quick_input_file_items();
        assert_eq!(items.len(), expected);
        assert_eq!(items[expected - 1].label, format!("entry-{:03}.rs", expected - 1));
    }
}
