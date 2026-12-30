//! Candidate list builders for all Unified Quick Access modes (`DRS-320`).

use std::path::PathBuf;

use crate::WorkbenchApp;
use crate::editor_groups::EditorGroup;
use crate::quick_input::{
    QuickInputAction, QuickInputItem, QuickInputMode, SYMBOL_CATEGORY_ORDER,
    parse_goto_line, strip_mode_prefix, symbol_category,
};
use crate::view_containers::{ViewContainerId as View, ViewSlot};

const MOVE_SLOTS: [(ViewSlot, &str); 3] = [
    (ViewSlot::PrimarySideBar, "Side Bar"),
    (ViewSlot::Panel, "Panel"),
    (ViewSlot::SecondarySideBar, "Secondary Side Bar"),
];

struct RawSymbol {
    name: String,
    kind_codicon: &'static str,
    detail: String,
    line_1: u32,
}

impl WorkbenchApp {
    pub(super) fn cached_quick_input_items(
        &self,
        ui: &mut cpui::Ui<'_>,
    ) -> Option<std::rc::Rc<Vec<QuickInputItem>>> {
        use std::rc::Rc;

        Some(match self.quick_input_mode {
            QuickInputMode::Commands => self.palette_picks(ui),
            QuickInputMode::TerminalColor(id) | QuickInputMode::TerminalIcon(id) => {
                let icon = matches!(self.quick_input_mode, QuickInputMode::TerminalIcon(_));
                ui.local(("terminal-appearance", id, icon, &self.quick_input_query), || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::MoveView | QuickInputMode::MoveViewDestination => {
                use crate::explorer::ExplorerPaneId as Pane;
                let registry = &self.view_containers;
                let visible = [Pane::Folders, Pane::Outline, Pane::Timeline]
                    .map(|pane| self.explorer_panes.is_visible(pane));
                let key = ("move-view", &self.quick_input_query, &registry.moving_view,
                    (&registry.primary, &registry.panel, &registry.secondary, &registry.children),
                    visible, registry.panel_bar.unpinned, self.problems_visibility, self.nls().locale());
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::Tasks | QuickInputMode::TaskPicker => {
                let tasks = &self.tasks_ui;
                let key = ("task-picker", tasks.task_generation, tasks.tasks.len(), &self.quick_input_query);
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::Profiles | QuickInputMode::Snippets => {
                let key = ("manage-actions", self.quick_input_mode == QuickInputMode::Snippets,
                    &self.quick_input_query, self.nls().locale());
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::RemoveRootFolder => {
                let key = ("remove-root", &self.multi_root.removal_choices, &self.quick_input_query);
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::EditorPicker => {
                let key = ("editor-picker", &self.explorer_panes.ux.editor_picker, &self.quick_input_query);
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::CustomizeLayout => super::customize_layout::cached_items(self, ui),
            QuickInputMode::IndentationPicker => {
                let key = ("indentation", crate::status_bar::active_buffer_indentation(self));
                ui.local(key, || Rc::new(self.quick_input_items()))
            }
            QuickInputMode::Files
                if (self.quick_input_from_command_center || self.explorer_panes.ux.compare_picker.is_some())
                    && self.quick_input_query.is_empty() =>
            {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let recent = self.nav_history.recent_files();
                // files.rs falls back to the active group when history is empty.
                let mut tabs = DefaultHasher::new();
                if recent.is_empty() && let Some(group) = self.editor_groups.active_group() {
                    group.active_tab.hash(&mut tabs);
                    for tab in &group.tabs {
                        tab.rel_path.hash(&mut tabs);
                    }
                }
                let key = (
                    "quick-open-guide",
                    self.quick_input_from_command_center,
                    recent,
                    tabs.finish(),
                    self.keymap_revision,
                    self.when_context().bits(),
                );
                ui.local(key, || Rc::new(self.quick_input_file_items()))
            }
            _ => return None,
        })
    }

    /// Computes candidate items matching the current Quick Input mode and query.
    #[must_use]
    pub fn quick_input_items(&self) -> Vec<QuickInputItem> {
        let needle = strip_mode_prefix(&self.quick_input_query);
        let needle_lower = needle.to_ascii_lowercase();
        match self.quick_input_mode {
            QuickInputMode::Files => self.quick_input_file_items(),
            QuickInputMode::EditorPicker => self.editor_picker_items(&self.quick_input_query),
            QuickInputMode::RemoveRootFolder => {
                let query = self.quick_input_query.trim().to_lowercase();
                self.multi_root.removal_choices.iter().filter_map(|(id, path, name)| {
                    let detail = path.to_string_lossy();
                    (name.to_lowercase().contains(&query) || detail.to_lowercase().contains(&query))
                        .then(|| QuickInputItem::new(name, detail, "",
                            QuickInputAction::RemoveRootFolder(*id, path.clone())).with_icon("folder"))
                }).collect()
            }
            QuickInputMode::Commands => self.command_items(&needle_lower),
            QuickInputMode::Snippets => self.snippet_action_items(),
            QuickInputMode::Profiles => {
                use rscode_workspace::CommandId;
                let query = self.quick_input_query.trim().to_lowercase();
                [
                    CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR,
                    CommandId::OPEN_SETTINGS_JSON,
                ]
                .into_iter()
                .filter_map(|id| {
                    let label = self
                        .commands
                        .display_title(self.commands.get(id)?, self.nls());
                    label.to_lowercase().contains(&query).then(|| {
                        QuickInputItem::new(label, "", "", QuickInputAction::RunCommand(id))
                            .with_group("Default (Current Profile)")
                    })
                })
                .collect()
            }
            QuickInputMode::Symbols => self.quick_input_symbol_items(&needle_lower, false),
            QuickInputMode::CategorizedSymbols => {
                self.quick_input_symbol_items(&needle_lower, true)
            }
            QuickInputMode::GotoLine => {
                if let Some((line, col)) = parse_goto_line(&self.quick_input_query) {
                    let hint = col.map_or_else(
                        || format!("Line {line}"),
                        |c| format!("Line {line}, Column {c}"),
                    );
                    vec![QuickInputItem::new(
                        format!("Go to {hint}"),
                        "Move cursor in active editor",
                        "Enter",
                        QuickInputAction::GotoLine { line, col },
                    )]
                } else {
                    vec![QuickInputItem::new(
                        "Type a line number (e.g. 15 or 15:8)",
                        "Go to Line/Column",
                        ":",
                        QuickInputAction::GotoLine { line: 1, col: None },
                    )
                    .with_plain_hint()]
                }
            }
            QuickInputMode::Help => quick_input_help_items(&needle_lower, self.nls()),
            QuickInputMode::Views => self.quick_input_view_items(&needle_lower),
            QuickInputMode::MoveView | QuickInputMode::MoveViewDestination => {
                self.move_view_items(&self.quick_input_query.trim().to_lowercase())
            }
            QuickInputMode::Terminals => self.quick_input_terminal_items(&needle_lower),
            QuickInputMode::TerminalColor(id) => self.terminal_color_items(id),
            QuickInputMode::TerminalIcon(id) => super::terminal_icons::items(id, &self.quick_input_query),
            QuickInputMode::Tasks | QuickInputMode::TaskPicker => {
                self.m6_quick_input_items(QuickInputMode::TaskPicker, needle)
            }
            QuickInputMode::Extensions => self.quick_input_extension_items(&needle_lower),
            QuickInputMode::WorkspaceSymbols => {
                self.m6_quick_input_items(QuickInputMode::WorkspaceSymbols, needle)
            }
            QuickInputMode::InstallVsixPath => {
                let path = self.quick_input_query.trim();
                if path.is_empty() {
                    vec![QuickInputItem::new(
                        "Enter path to a local .vsix package...",
                        "Extensions: Install from VSIX (zero JS, pure declarative)",
                        "Enter",
                        QuickInputAction::InstallVsix(PathBuf::new()),
                    )]
                } else {
                    vec![QuickInputItem::new(
                        format!("Install from VSIX: {path}"),
                        "Unpack declaratively & hot-reload without restarting",
                        "Enter",
                        QuickInputAction::InstallVsix(PathBuf::from(path)),
                    )]
                }
            }
            QuickInputMode::ThemePicker => self
                .theme_registry
                .all()
                .iter()
                .filter(|t| {
                    needle_lower.is_empty()
                        || t.label.to_ascii_lowercase().contains(&needle_lower)
                        || t.id.to_ascii_lowercase().contains(&needle_lower)
                })
                .map(|t| {
                    let hint = if t.id == self.committed_theme_id {
                        "Current"
                    } else if t.is_dark {
                        "Dark"
                    } else {
                        "Light"
                    };
                    QuickInputItem::new(
                        t.label.clone(),
                        t.id.clone(),
                        hint,
                        QuickInputAction::SelectTheme(t.id.clone()),
                    )
                    .with_plain_hint()
                })
                .collect(),
            QuickInputMode::CustomizeLayout => {
                crate::quick_input::customize_layout::customize_layout_items(self)
            }
            QuickInputMode::ConfigureLocale => {
                crate::nls::picker::configure_locale_items(self, &needle_lower)
            }
            QuickInputMode::LocalHistoryPicker => {
                crate::local_history_ui::local_history_picker_items(self, &needle_lower)
            }
            QuickInputMode::SettingsImport => {
                crate::settings_import::picker::settings_import_items(self)
            }
            mode @ (QuickInputMode::RemotePicker
            | QuickInputMode::BranchPicker
            | QuickInputMode::IndentationPicker
            | QuickInputMode::EncodingPicker
            | QuickInputMode::EolPicker
            | QuickInputMode::LanguagePicker) => {
                crate::status_bar::pickers::status_bar_picker_items(self, mode, &needle_lower)
            }
        }
    }

    fn quick_input_symbol_items(
        &self,
        needle_lower: &str,
        categorized: bool,
    ) -> Vec<QuickInputItem> {
        let mut raw = self.collect_active_symbols(needle_lower);
        if !categorized {
            return raw
                .into_iter()
                .map(|s| {
                    QuickInputItem::new(
                        s.name,
                        s.detail,
                        format!("Ln {}", s.line_1),
                        QuickInputAction::GotoLine {
                            line: s.line_1,
                            col: Some(1),
                        },
                    )
                    .with_icon(s.kind_codicon)
                    .with_plain_hint()
                })
                .collect();
        }
        raw.sort_by_key(|s| {
            let cat = symbol_category(s.kind_codicon);
            let rank = SYMBOL_CATEGORY_ORDER
                .iter()
                .position(|&c| c == cat)
                .unwrap_or(SYMBOL_CATEGORY_ORDER.len());
            (rank, s.line_1)
        });
        raw.into_iter()
            .map(|s| {
                let cat = symbol_category(s.kind_codicon);
                QuickInputItem::new(
                    s.name,
                    s.detail,
                    format!("Ln {}", s.line_1),
                    QuickInputAction::GotoLine {
                        line: s.line_1,
                        col: Some(1),
                    },
                )
                .with_icon(s.kind_codicon)
                .with_plain_hint()
                .with_group(cat)
            })
            .collect()
    }

    fn collect_active_symbols(&self, needle_lower: &str) -> Vec<RawSymbol> {
        let active_tab = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref);
        if let Some(entry) = self.active_buffer_entry()
            && !entry.syntax.symbols.is_empty()
        {
            let file_name = active_tab
                .map(|t| t.title.clone())
                .unwrap_or_else(|| "buffer".to_owned());
            return entry
                .syntax
                .symbols
                .iter()
                .filter(|s| {
                    needle_lower.is_empty() || s.name.to_ascii_lowercase().contains(needle_lower)
                })
                .map(|s| RawSymbol {
                    name: s.name.clone(),
                    kind_codicon: s.kind_codicon,
                    detail: file_name.clone(),
                    line_1: s.line_range.start() + 1,
                })
                .collect();
        }
        let active_path = active_tab.map(|t| t.rel_path.as_path());
        let file = active_path
            .and_then(|p| self.workspace_files.iter().find(|f| f.rel_path == p))
            .or_else(|| self.workspace_files.first());
        file.map(|f| {
            f.symbols
                .iter()
                .filter(|s| {
                    needle_lower.is_empty() || s.name.to_ascii_lowercase().contains(needle_lower)
                })
                .map(|s| RawSymbol {
                    name: s.name.clone(),
                    kind_codicon: s.kind_codicon,
                    detail: f.name.clone(),
                    line_1: s.line,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    // layoutActions.ts: Move View groups visible views by container, destinations by slot.
    fn move_view_items(&self, query: &str) -> Vec<QuickInputItem> {
        use crate::explorer::ExplorerPaneId as Pane;
        let registry = &self.view_containers;
        let mut items = Vec::new();
        let source = registry.moving_view.as_ref().map(|view| registry.container_of(view));
        if let Some(container) = source {
            let current = registry.slot_of(container);
            let solo = !registry.has_children(container);
            for (slot, label) in [
                (ViewSlot::Panel, "New Panel Entry"),
                (ViewSlot::PrimarySideBar, "New Side Bar Entry"),
                (ViewSlot::SecondarySideBar, "New Secondary Side Bar Entry"),
            ] {
                if !(solo && slot == current) && label.to_lowercase().contains(query) {
                    items.push(QuickInputItem::new(label, "", "", QuickInputAction::NewViewEntry(slot)));
                }
            }
        }
        for (slot, group) in MOVE_SLOTS {
            let views = registry.views_in(slot);
            for container in views {
                if !registry.is_container(container)
                    || matches!(container, View::Extensions | View::Preview)
                    || source == Some(container)
                    || (slot == ViewSlot::Panel && container.to_panel_tab()
                        .is_some_and(|tab| registry.panel_bar.unpinned[tab as usize]))
                    || (container == &View::Problems && !self.problems_visibility)
                {
                    continue;
                }
                let title = container.localized_title(self.nls());
                if source.is_some() {
                    if title.to_lowercase().contains(query) {
                        items.push(QuickInputItem::new(title, "", "", QuickInputAction::DockView(container.clone()))
                            .with_inline_group(group));
                    }
                    continue;
                }
                let mut first = true;
                for view in views.iter().filter(|id| registry.container_of(id) == container) {
                    let visible = match view {
                        View::Explorer => self.explorer_panes.is_visible(Pane::Folders),
                        View::Outline if container == &View::Explorer => self.explorer_panes.is_visible(Pane::Outline),
                        View::Timeline if container == &View::Explorer => self.explorer_panes.is_visible(Pane::Timeline),
                        View::RunAndDebug | View::Extensions | View::Preview => false,
                        _ => true,
                    };
                    let name = Self::move_view_label(view, self.nls());
                    if visible && name.to_lowercase().contains(query) {
                        let hint = if first { format!("{group} / {title}") } else { String::new() };
                        first = false;
                        items.push(QuickInputItem::new(name, "", hint, QuickInputAction::MoveView(view.clone()))
                            .with_plain_hint());
                    }
                }
            }
        }
        items
    }

    pub(super) fn move_view_label<'a>(view: &'a View, nls: &'a rscode_workspace::nls::NlsCatalog) -> &'a str {
        match view {
            View::Explorer => "Folders",
            View::SourceControl => "Changes",
            _ => view.localized_title(nls),
        }
    }

    fn quick_input_view_items(&self, needle_lower: &str) -> Vec<QuickInputItem> {
        let mut items = Vec::new();
        for (slot, list) in [
            (ViewSlot::PrimarySideBar, &self.view_containers.primary),
            (ViewSlot::SecondarySideBar, &self.view_containers.secondary),
            (ViewSlot::Panel, &self.view_containers.panel),
        ] {
            for id in list {
                let title = id.title();
                if !needle_lower.is_empty()
                    && !title.to_ascii_lowercase().contains(needle_lower)
                    && !slot.label().to_ascii_lowercase().contains(needle_lower)
                {
                    continue;
                }
                let hint = id
                    .focus_command()
                    .and_then(|cmd| self.keymap.display_binding_for(cmd))
                    .unwrap_or_else(|| "Focus".to_owned());
                items.push(QuickInputItem::new(
                    title,
                    slot.label(),
                    hint,
                    QuickInputAction::FocusView(id.clone()),
                ));
            }
        }
        items
    }

    fn quick_input_terminal_items(&self, needle_lower: &str) -> Vec<QuickInputItem> {
        let mut items = Vec::new();
        for (idx, sess) in self.terminals.iter().enumerate() {
            if !needle_lower.is_empty() && !sess.title.to_ascii_lowercase().contains(needle_lower) {
                continue;
            }
            let hint = if idx == self.active_terminal_idx {
                "Active"
            } else {
                "Switch"
            };
            items.push(
                QuickInputItem::new(
                    sess.title.clone(),
                    format!("{}x{}", sess.cols, sess.rows),
                    hint,
                    QuickInputAction::SelectTerminal(idx),
                )
                .with_plain_hint()
                .with_group("Terminals"),
            );
        }
        if needle_lower.is_empty() || "create new terminal".contains(needle_lower) {
            items.push(
                QuickInputItem::new(
                    "Create New Terminal",
                    "Spawn a new integrated terminal session",
                    "New",
                    QuickInputAction::NewTerminal,
                )
                .with_plain_hint()
                .with_group("Actions"),
            );
        }
        items
    }

    fn quick_input_extension_items(&self, needle_lower: &str) -> Vec<QuickInputItem> {
        self.extensions
            .installed
            .iter()
            .filter(|rec| {
                let id_str = rec.pkg.id.to_string().to_ascii_lowercase();
                let name = if rec.pkg.display_name.trim().is_empty() {
                    rec.pkg.id.name.to_ascii_lowercase()
                } else {
                    rec.pkg.display_name.to_ascii_lowercase()
                };
                needle_lower.is_empty()
                    || id_str.contains(needle_lower)
                    || name.contains(needle_lower)
                    || rec.meta_line.to_ascii_lowercase().contains(needle_lower)
            })
            .map(|rec| {
                let label = if rec.pkg.display_name.trim().is_empty() {
                    rec.pkg.id.name.clone()
                } else {
                    rec.pkg.display_name.clone()
                };
                let hint = if rec.disabled { "Disabled" } else { "Installed" };
                let filter_key = rec.pkg.id.to_string();
                QuickInputItem::new(
                    label,
                    rec.meta_line.clone(),
                    hint,
                    QuickInputAction::FocusExtension(filter_key),
                )
                .with_plain_hint()
            })
            .collect()
    }
}

fn quick_input_help_items(
    needle_lower: &str,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> Vec<QuickInputItem> {
    use crate::nls::keys as nk;
    let entries: [(&str, &str, &str); 9] = [
        (">", nls.lookup_plain(nk::QA_COMMANDS), "Show and Run Commands"),
        ("@", nls.lookup_plain(nk::MI_GOTO_EDITOR_SYMBOL), "Go to Symbol in Editor"),
        ("@:", nls.lookup_plain(nk::QA_SYMBOL_BY_CAT), "Go to Symbol by Category (live Peek Scroll)"),
        ("#", nls.lookup_plain(nk::MI_GOTO_WORKSPACE_SYMBOL), "Go to Symbol in Workspace"),
        (":", nls.lookup_plain(nk::MI_GOTO_LINE), "Go to Line/Column"),
        ("view ", nls.lookup_plain(nk::QA_OPEN_VIEW), "Open View"),
        ("term ", nls.lookup_plain(nk::QA_TERMINALS), "Switch to or Create Terminal"),
        ("task ", nls.lookup_plain(nk::MI_RUN_TASK), "Run Task"),
        ("ext ", nls.lookup_plain(nk::VIEW_EXTENSIONS), "Manage Installed Extensions"),
    ];
    entries
        .iter()
        .filter(|(prefix, desc, en)| {
            needle_lower.is_empty()
                || prefix.to_ascii_lowercase().contains(needle_lower)
                || desc.to_lowercase().contains(needle_lower)
                || en.to_ascii_lowercase().contains(needle_lower)
        })
        .map(|&(prefix, desc, _en)| {
            QuickInputItem::new(
                prefix.trim_end(),
                desc,
                "Switch",
                QuickInputAction::SetQuery(prefix.to_owned()),
            )
            .with_plain_hint()
            .with_group("Available Prefixes")
        })
        .collect()
}
