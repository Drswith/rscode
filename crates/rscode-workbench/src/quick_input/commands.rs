//! Command Palette picks and session history (commandsQuickAccess.ts).
use rscode_workspace::CommandId;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::OnceLock;

use super::{QuickInputAction, QuickInputItem, RefCommandEntry, ref_command_catalog};
use crate::WorkbenchApp;

// Like CommandsHistory's static LRU, share accepted picks across pickers on the UI thread.
thread_local! {
    static HISTORY: RefCell<Vec<CommandId>> = const { RefCell::new(Vec::new()) };
}

fn history_limit(app: &WorkbenchApp) -> usize {
    app.resolved_settings()
        .effective_value("workbench.commandPalette.history", None)
        .and_then(|n| n.as_u64())
        .unwrap_or(50) as usize
}

pub(super) fn record(app: &WorkbenchApp, id: CommandId) {
    let limit = history_limit(app);
    HISTORY.with_borrow_mut(|recent| {
        recent.retain(|&cmd| cmd != id);
        recent.insert(0, id);
        recent.truncate(limit);
    });
}

pub(super) fn forget(id: CommandId) {
    HISTORY.with_borrow_mut(|recent| recent.retain(|&cmd| cmd != id));
}

fn group_recent(items: &mut [QuickInputItem], recent: &[CommandId]) {
    let mut count = 0;
    for &id in recent {
        if let Some(index) = items[count..]
            .iter()
            .position(|item| item.action == QuickInputAction::RunCommand(id))
        {
            items[count..=count + index].rotate_right(1);
            items[count].inline_group = Some("recently used");
            count += 1;
        }
    }
    if count > 0
        && let Some(next) = items.get_mut(count)
    {
        next.inline_group = Some("other commands");
    }
}

// Built-in extensions use the lowercase commandPalette contribution point, distinct
// from the workbench's CommandPalette menu. A literal false opts a command out of F1.
pub(super) fn hidden_commands() -> &'static HashSet<String> {
    static HIDDEN: OnceLock<HashSet<String>> = OnceLock::new();
    HIDDEN.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct RefMenus {
            menus: Contributions,
        }
        #[derive(serde::Deserialize)]
        struct Contributions {
            #[serde(rename = "ViewTitle")]
            view_title: Vec<Contribution>,
            #[serde(rename = "SCMHistoryTitle")]
            scm_title: Vec<Contribution>,
            #[serde(rename = "commandPalette")]
            palette: Vec<Contribution>,
        }
        #[derive(serde::Deserialize)]
        struct Contribution {
            command_id: Option<String>,
            when: Option<String>,
            group: Option<String>,
        }
        let data: RefMenus = serde_json::from_str(include_str!(
            "../../../../specs/vscode-1.151.1-ref/ref-menus.json"
        ))
        .expect("embedded commandPalette contributions");
        data.menus
            .palette
            .into_iter()
            .filter(|row| row.when.as_deref() == Some("false"))
            // testExplorerActions.ts registers "viewAs" toggles only in the view title.
            .chain(
                data.menus
                    .view_title
                    .into_iter()
                    .filter(|row| row.group.as_deref() == Some("viewAs")),
            )
            // scmHistoryViewPane.ts explicitly sets f1: false for its view-mode actions.
            .chain(
                data.menus
                    .scm_title
                    .into_iter()
                    .filter(|row| row.group.as_deref() == Some("9_viewmode")),
            )
            .filter_map(|row| row.command_id)
            // terminalActions.ts:619. The group title button explicitly opts out of F1.
            .chain(["workbench.action.createTerminalEditorSameGroup".to_owned()])
            .collect()
    })
}

// commandsQuickAccess.ts matches the label or alias, never a mix of fragments from both.
fn matches_qualified(label: &str, query: &str) -> bool {
    let mut words = label.split_whitespace();
    query.split_whitespace().all(|part| {
        words.any(|word| {
            if part.is_ascii() {
                word.get(..part.len()).is_some_and(|s| s.eq_ignore_ascii_case(part))
            } else {
                word.to_lowercase().starts_with(&part.to_lowercase())
            }
        })
    })
}

impl WorkbenchApp {
    // Keep one immutable result per active query. cpui drops it when the picker closes.
    pub(super) fn palette_picks(&self, ui: &mut cpui::Ui<'_>) -> Rc<Vec<QuickInputItem>> {
        HISTORY.with_borrow(|recent| {
            let key = (
                "command-palette",
                &self.quick_input_query,
                self.menu_when_env(),
                self.editor_groups.active_group().is_some_and(|g| g.is_locked),
                self.editor_groups.modal.is_some(),
                self.remote_session().is_active(),
                self.commands.all().len(),
                self.extensions.menu_command_revision,
                self.keymap_revision,
                self.nls().locale(),
                recent.as_slice(),
                history_limit(self),
            );
            ui.local(key, || Rc::new(self.quick_input_items()))
        })
    }

    pub(super) fn command_items(&self, needle_lower: &str) -> Vec<QuickInputItem> {
        // VS Code displays commands as `Category: Title`, so accept `>` queries containing
        // colons (e.g. `>View:` or `>View: Close All`) by treating `:` as a token separator.
        let cmd_query = needle_lower.replace(':', " ");
        let qualified_name = needle_lower
            .split_once(':')
            .filter(|(_, title)| !title.trim().is_empty())
            .map(|(category, title)| (category.trim(), title.split_whitespace().collect::<String>()));
        let qualified = qualified_name.is_some();
        let platform = self.keymap.platform();
        let hidden = hidden_commands();
        let env = self.menu_when_env();
        let enabled = |id| self.editor_groups.lock_command_enabled(id)
            .unwrap_or_else(|| env.command_enabled(id));
        let available = |entry: &'static RefCommandEntry| {
            !hidden.contains(&entry.id)
                // terminalNativeContribution.ts registers NewLocal only for remote windows.
                && (entry.id != "workbench.action.terminal.newLocal" || self.remote_session().is_active())
                && (entry.when.as_deref() != Some("focusedView != ''") || env.view.is_some())
                && enabled(CommandId(&entry.id))
                && self.commands.get(CommandId(&entry.id)).is_none_or(|desc| {
                    desc.category != "Extension" || self.command_enabled(desc.id)
                })
                && !entry.id.contains(".chat.")
                && entry.category.as_deref() != Some("Chat")
        };
        let ref_pick = |entry: &'static RefCommandEntry, label: &str| {
            let hint = entry
                .key_for_platform(platform)
                .and_then(|spec| {
                    rscode_workspace::KeyChord::parse_for_platform(spec, platform).ok()
                })
                .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                .unwrap_or_default();
            QuickInputItem::new(
                label,
                "",
                hint,
                QuickInputAction::RunCommand(CommandId(&entry.id)),
            )
        };
        let mut seen: HashSet<&'static str> = HashSet::new();
        let mut seen_labels: HashSet<String> = HashSet::new();
        let mut items: Vec<QuickInputItem> = self
            .commands
            .search_localized(&cmd_query, self.nls())
            .into_iter()
            .filter(|desc| !crate::menus::is_filtered_internal_command(desc.id.0))
            .filter(|desc| enabled(desc.id) && !hidden.contains(desc.id.0))
            .filter(|desc| desc.category != "Extension" || self.command_enabled(desc.id))
            .filter_map(|desc| {
                let mut label = self.commands.localized_palette_label(desc, self.nls());
                // The tab action and the Command Palette have distinct English titles.
                if desc.id == CommandId::CLOSE_EDITOR_GROUP
                    && self.commands.display_title(desc, self.nls()) == desc.title
                    && let Some(entry) = ref_command_catalog().get(desc.id.0)
                {
                    label = entry.palette_label.clone();
                }
                if let Some((category, name)) = &qualified_name
                    && !matches_qualified(&label, needle_lower)
                    && !matches_qualified(&desc.palette_label(), needle_lower)
                    // Some titles abbreviate the action, e.g. Close Editor / closeActiveEditor.
                    && !(desc.category.eq_ignore_ascii_case(category)
                        && desc.id.0.rsplit('.').next().is_some_and(|id| id.eq_ignore_ascii_case(name)))
                {
                    return None;
                }
                seen.insert(desc.id.0);
                seen_labels.insert(label.to_ascii_lowercase());
                let hint = self
                    .keymap
                    .chord_for(desc.id, env.base)
                    .or_else(|| self.keymap.rule_for(desc.id).map(|r| r.chord))
                    .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                    .unwrap_or_default();
                Some(QuickInputItem::new(label, "", hint, QuickInputAction::RunCommand(desc.id)))
            })
            .collect();

        // Prefer localized workbench descriptors over duplicate catalog entries.
        for entry in ref_command_catalog().entries() {
            let id_str: &'static str = entry.id.as_str();
            if seen.contains(id_str)
                || (!qualified && !entry.matches_query(&cmd_query))
                || !available(entry)
            {
                continue;
            }
            // The bundle dump can contain a menu title without the F1 category.
            let mut label = entry.palette_label.as_str();
            if qualified && !matches_qualified(label, needle_lower) {
                let Some(alias) = crate::keybindings_editor::command_label(id_str)
                    .filter(|alias| matches_qualified(alias, needle_lower))
                else {
                    continue;
                };
                label = alias;
            }
            let label_key = label.to_ascii_lowercase();
            if !seen_labels.insert(label_key) {
                continue;
            }
            seen.insert(id_str);
            items.push(ref_pick(entry, label));
        }
        // filters.ts matchesWords treats a trailing separator as a word boundary.
        if let Some(word) = needle_lower.strip_suffix(':').filter(|w| !w.is_empty()) {
            items.retain(|item| {
                let label = item.label.to_lowercase();
                let QuickInputAction::RunCommand(id) = item.action else {
                    return false;
                };
                if let Some(entry) = ref_command_catalog().get(id.0) {
                    // ViewTitle conditions constrain the toolbar, not the command's F1 entry.
                    match entry.when.as_deref() {
                        Some("multipleEditorGroups") if !env.multiple_editor_groups => return false,
                        Some(when)
                            if !label.starts_with(needle_lower)
                                && !when.starts_with("view == ")
                                && !crate::menus::eval_menu_when(Some(when), &env) =>
                        {
                            return false;
                        }
                        _ => {}
                    }
                }
                label.match_indices(word).any(|(i, _)| {
                    !label[..i].ends_with(char::is_alphanumeric)
                        && label[i + word.len()..]
                            .starts_with(|c: char| c.is_whitespace() || c == ':')
                })
            });
        }
        items.sort_by_cached_key(|item| {
            let label = item.label.to_lowercase();
            // commandsQuickAccess.ts:56,147 puts label/word matches ahead of loose matches.
            let fuzzy = match needle_lower.split_once(':') {
                Some((category, title)) if !title.trim().is_empty() => {
                    label.split_once(':').is_none_or(|(prefix, _)| prefix != category)
                }
                Some(_) => false,
                None => !label.contains(needle_lower),
            };
            (fuzzy, item.label.starts_with("Developer:"), label)
        });
        HISTORY.with_borrow(|recent| {
            group_recent(&mut items, &recent[..recent.len().min(history_limit(self))]);
        });
        // Keep the existing title-only fallback below direct matches and MRU groups.
        if let Some((_, title_part)) = needle_lower.split_once(':') {
            let title_q = title_part.trim();
            if title_q.len() >= 4 {
                for entry in ref_command_catalog().entries() {
                    let id_str: &'static str = entry.id.as_str();
                    if seen.contains(id_str) || !available(entry) {
                        continue;
                    }
                    if entry.title.to_ascii_lowercase().contains(title_q) {
                        items.push(ref_pick(entry, &entry.palette_label).with_inline_group("similar commands"));
                        break;
                    }
                }
            }
        }
        items
    }
}

#[test]
fn catalog_only_entries_are_searchable_but_do_not_enter_history() {
    let mut app = WorkbenchApp::default();
    let id = CommandId("git.openChange");
    app.open_quick_input(super::QuickInputMode::Commands, ">Git: Open Changes".into());
    let pick = app.command_items("git: open changes").into_iter()
        .find(|p| p.action == QuickInputAction::RunCommand(id)).unwrap();
    assert!(!app.command_enabled(id));
    assert!(pick.detail.is_empty());
    app.apply_quick_input_action(pick.action);
    assert_ne!(app.last_command, Some(id));
    HISTORY.with_borrow(|commands| assert!(!commands.contains(&id)));
}

#[test]
fn category_and_complete_command_name_still_find_a_shorter_title() {
    let app = WorkbenchApp::default();
    let picks = app.command_items("view: close active editor");
    let close = QuickInputAction::RunCommand(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(picks.first().map(|p| &p.action), Some(&close));
    assert!(!app.command_items("view: active close editor").iter().any(|p| p.action == close));
}

#[test]
fn task_palette_accepts_the_fourth_word_match() {
    use cpui_test::{Harness, Setup};
    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    h.settle();
    h.type_text("Tasks: Run Task");
    h.settle();
    let picks = h.app.quick_input_items();
    assert_eq!(
        picks.iter().take(4).map(|p| p.label.as_str()).collect::<Vec<_>>(),
        ["Tasks: Rerun All Running Tasks", "Tasks: Restart Running Task",
         "Tasks: Run Build Task", "Tasks: Run Task"]
    );
    for _ in 0..3 {
        h.key(cpui::Key::Down);
    }
    h.key(cpui::Key::Enter);
    h.settle();
    assert_eq!(h.app.quick_input_mode, super::QuickInputMode::TaskPicker);
    forget(CommandId::RUN_TASK);
}

#[test]
fn qualified_query_prefers_the_requested_category() {
    let app = WorkbenchApp::new(Vec::new());
    let picks = app.command_items("terminal: create new terminal");
    assert_eq!(picks[0].action, QuickInputAction::RunCommand(CommandId::TERMINAL_NEW));
    assert!(!matches_qualified("View: Move Activity Bar to Top", "view: move view"));
    assert!(matches_qualified("View: Move Panel Views", "view: move view"));
}

#[test]
fn only_accepted_matching_commands_lead_the_palette() {
    use super::QuickInputMode;
    let mut app = WorkbenchApp::new(Vec::new());
    let open =
        |app: &mut WorkbenchApp| app.open_quick_input(QuickInputMode::Commands, ">View:".into());
    open(&mut app);
    assert!(
        app.quick_input_items()
            .iter()
            .all(|p| p.inline_group.is_none())
    );
    assert!(
        !app.quick_input_items()
            .iter()
            .any(|p| matches!(p.label.as_str(), "View as Tree" | "View as List"))
    );
    let a = CommandId::TOGGLE_SIDEBAR;
    let b = CommandId::TOGGLE_PANEL;
    for id in [a, b, a] {
        open(&mut app);
        app.apply_quick_input_action(QuickInputAction::RunCommand(id));
    }
    open(&mut app);
    let picks = app.quick_input_items();
    assert_eq!(picks[0].action, QuickInputAction::RunCommand(a));
    assert_eq!(picks[1].action, QuickInputAction::RunCommand(b));
    assert_eq!(picks[0].inline_group, Some("recently used"));
    assert_eq!(picks[2].inline_group, Some("other commands"));
    forget(a);
    assert_eq!(
        app.quick_input_items()[0].action,
        QuickInputAction::RunCommand(b)
    );
    app.apply_settings_jsonc(Some(r#"{ "workbench.commandPalette.history": 0 }"#), None)
        .unwrap();
    assert!(
        app.quick_input_items()
            .iter()
            .all(|p| p.inline_group.is_none())
    );
    forget(b);
}

#[test]
fn keyboard_picks_display_recent_groups_in_acceptance_order() {
    use cpui_test::{Harness, Role, Setup};
    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let open = |h: &mut Harness<WorkbenchApp>, query: &str| {
        h.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
        h.settle();
        h.type_text(query);
        h.settle();
    };
    for query in ["View: Toggle Terminal", "View: Toggle Maximized Panel"] {
        open(&mut h, query);
        h.key(cpui::Key::Enter);
        h.settle();
    }
    open(&mut h, "View:");
    let labels = h.all(Role::Label);
    let row = |text: &str| {
        labels
            .iter()
            .find(|e| e.name().is_some_and(|s| s.trim() == text))
            .unwrap_or_else(|| {
                panic!(
                    "missing {text}: {:?}",
                    labels.iter().filter_map(|e| e.name()).collect::<Vec<_>>()
                )
            })
            .rect()
            .y
    };
    assert!(row("recently used") < row("Toggle Terminal"));
    assert!(row("Toggle Maximized Panel") < row("Toggle Terminal"));
    assert!(row("Toggle Terminal") < row("other commands"));
    assert!(row("other commands") < row("Clear Output"));
}
