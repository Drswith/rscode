//! Candidate list builders for all Unified Quick Access modes (`DRS-320`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::WorkbenchApp;
use crate::editor_groups::EditorGroup;
use crate::quick_input::{
    QuickInputAction, QuickInputItem, QuickInputMode, SYMBOL_CATEGORY_ORDER,
    parse_file_location_query, parse_goto_line, strip_mode_prefix, symbol_category,
};
use crate::view_containers::ViewSlot;

struct RawSymbol {
    name: String,
    kind_codicon: &'static str,
    detail: String,
    line_1: u32,
}

impl WorkbenchApp {
    /// Computes candidate items matching the current Quick Input mode and query.
    #[must_use]
    pub fn quick_input_items(&self) -> Vec<QuickInputItem> {
        let needle = strip_mode_prefix(&self.quick_input_query);
        let needle_lower = needle.to_ascii_lowercase();
        match self.quick_input_mode {
            QuickInputMode::Files => self.quick_input_file_items(),
            QuickInputMode::Commands => {
                // VS Code displays commands as `Category: Title`, so accept `>` queries containing
                // colons (e.g. `>View:` or `>View: Close All`) by treating `:` as a token separator.
                let cmd_query = if needle_lower.contains(':') {
                    needle_lower.replace(':', " ")
                } else {
                    needle_lower.clone()
                };
                let platform = self.keymap.platform();
                let mut seen: HashSet<&'static str> = HashSet::new();
                let mut seen_labels: HashSet<String> = HashSet::new();
                let mut items: Vec<QuickInputItem> = self
                    .commands
                    .search_localized(&cmd_query, self.nls())
                    .into_iter()
                    .filter(|desc| !crate::menus::is_filtered_internal_command(desc.id.0))
                    .map(|desc| {
                        seen.insert(desc.id.0);
                        let label = self.commands.localized_palette_label(desc, self.nls());
                        seen_labels.insert(label.to_ascii_lowercase());
                        let hint = self
                            .keymap
                            .chord_for(desc.id, self.when_context())
                            .or_else(|| self.keymap.rule_for(desc.id).map(|r| r.chord))
                            .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                            .unwrap_or_default();
                        QuickInputItem::new(
                            label,
                            "",
                            hint,
                            QuickInputAction::RunCommand(desc.id),
                        )
                    })
                    .collect();

                // Append validated commands from `specs/vscode-1.151.1-ref/ref-commands-and-keys.json`
                // (100% `View: Toggle *` + core catalog, zero raw `CommandId` string leak in UI rows).
                for entry in crate::quick_input::ref_command_catalog().search(&cmd_query) {
                    let id_str: &'static str = entry.id.as_str();
                    if seen.contains(id_str) || crate::menus::is_filtered_internal_command(id_str) {
                        continue;
                    }
                    let label_key = entry.palette_label.to_ascii_lowercase();
                    if !seen_labels.insert(label_key) {
                        continue;
                    }
                    seen.insert(id_str);
                    let hint = entry
                        .key_for_platform(platform)
                        .and_then(|spec| rscode_workspace::KeyChord::parse_for_platform(spec, platform).ok())
                        .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                        .unwrap_or_default();
                    items.push(QuickInputItem::new(
                        entry.palette_label.clone(),
                        "",
                        hint,
                        QuickInputAction::RunCommand(rscode_workspace::CommandId(id_str)),
                    ));
                }
                // Rank command palette items per VS Code fuzzy scoring tiers, preserving
                // explicit `Category:` colon matching (`>View:` ranks `View: ...` above
                // `View as List` / `View Request as cURL`) and sorting alphabetically per tier.
                if !cmd_query.trim().is_empty() {
                    let raw_q = needle_lower.trim();
                    let q_norm = cmd_query.trim();
                    let has_colon = raw_q.contains(':');
                    items.sort_by(|a, b| {
                        let tier = |lbl: &str| {
                            let l_raw = lbl.to_ascii_lowercase();
                            let l_norm = l_raw.replace(':', " ");
                            if has_colon {
                                if l_raw.starts_with(raw_q) {
                                    0u8
                                } else if l_raw.contains(raw_q) {
                                    1u8
                                } else if l_norm.starts_with(q_norm) {
                                    2u8
                                } else if q_norm.split_whitespace().all(|tok| l_norm.contains(tok)) {
                                    3u8
                                } else {
                                    4u8
                                }
                            } else if l_norm.starts_with(q_norm) {
                                0u8
                            } else if l_norm.contains(q_norm) {
                                1u8
                            } else if q_norm.split_whitespace().all(|tok| l_norm.contains(tok)) {
                                2u8
                            } else {
                                3u8
                            }
                        };
                        tier(&a.label)
                            .cmp(&tier(&b.label))
                            .then_with(|| a.label.to_ascii_lowercase().cmp(&b.label.to_ascii_lowercase()))
                    });
                }
                // Append `"similar commands"` tier when a `Category: Title` query has a
                // strong title-only match in another category (e.g. `>View: Close All` ->
                // `Git: Close All Diff Editors`, matching live Electron `04_03`).
                if needle_lower.contains(':')
                    && let Some((_, title_part)) = needle_lower.split_once(':')
                {
                    let title_q = title_part.trim();
                    if title_q.len() >= 4 {
                        let mut similar_added = 0usize;
                        for entry in crate::quick_input::ref_command_catalog().entries() {
                            if similar_added >= 1 {
                                break;
                            }
                            let id_str: &'static str = entry.id.as_str();
                            if seen.contains(id_str) {
                                continue;
                            }
                            if entry.title.to_ascii_lowercase().contains(title_q) {
                                seen.insert(id_str);
                                similar_added += 1;
                                let hint = entry
                                    .key_for_platform(platform)
                                    .and_then(|spec| {
                                        rscode_workspace::KeyChord::parse_for_platform(spec, platform).ok()
                                    })
                                    .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                                    .unwrap_or_default();
                                items.push(
                                    QuickInputItem::new(
                                        entry.palette_label.clone(),
                                        "",
                                        hint,
                                        QuickInputAction::RunCommand(rscode_workspace::CommandId(id_str)),
                                    )
                                    .with_inline_group("similar commands"),
                                );
                            }
                        }
                    }
                }
                items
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
            QuickInputMode::Terminals => self.quick_input_terminal_items(&needle_lower),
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

    fn quick_input_file_items(&self) -> Vec<QuickInputItem> {
        let parsed = parse_file_location_query(&self.quick_input_query);
        let path_lower = parsed.path_query.to_ascii_lowercase();
        let mut items = Vec::new();

        // Command Center top mode guide rows when opened by clicking the Title Bar capsule
        // (`04_01_quick_input_initial_help`, exact upstream VS Code `1.151.1` order).
        let is_cc_empty =
            self.quick_input_from_command_center && self.quick_input_query.trim().is_empty();
        if is_cc_empty {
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
                "",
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
                    .and_then(|spec| rscode_workspace::KeyChord::parse_for_platform(spec, platform).ok())
                    .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
                    .unwrap_or_default(),
                QuickInputAction::SetQuery("@".to_owned()),
            ));
            items.push(QuickInputItem::new(
                "Start Debugging",
                "debug",
                "",
                QuickInputAction::RunCommand(rscode_workspace::CommandId::VIEW_DEBUG),
            ));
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

        // Pin Recently Opened (MRU) files at the top for empty file queries.
        // When `is_cc_empty` (Command Center initial help, `04_01`), fall back to open tabs in
        // MRU order (active tab first) if `nav_history.recent_files()` is empty.
        let mut seen_mru: HashSet<PathBuf> = HashSet::new();
        if path_lower.is_empty() {
            let mut mru_candidates: Vec<PathBuf> = self.nav_history.recent_files().to_vec();
            if mru_candidates.is_empty()
                && is_cc_empty
                && let Some(group) = self.editor_groups.active_group()
            {
                if let Some(active) = group.active_tab_ref() {
                    mru_candidates.push(active.rel_path.clone());
                }
                for tab in &group.tabs {
                    if !mru_candidates.contains(&tab.rel_path) {
                        mru_candidates.push(tab.rel_path.clone());
                    }
                }
            }
            for (mru_idx, rel) in mru_candidates.iter().enumerate() {
                if let Some((label, lang_name)) = self.describe_known_file(rel) {
                    let lang = rscode_syntax::LanguageId::from_path(rel);
                    seen_mru.insert(rel.clone());
                    let detail = if is_cc_empty {
                        rel.parent()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    } else {
                        rel.to_string_lossy().into_owned()
                    };
                    let item = QuickInputItem::new(
                        label,
                        detail,
                        if is_cc_empty { String::new() } else { lang_name },
                        QuickInputAction::OpenFile(rel.clone()),
                    )
                    .with_file_icon(rel.clone(), lang)
                    .with_plain_hint()
                    .allow_open_to_side();
                    let item = if is_cc_empty {
                        if mru_idx == 0 {
                            item.with_inline_group("recently opened")
                        } else {
                            item
                        }
                    } else {
                        item.with_group("Recently Opened")
                    };
                    items.push(item);
                }
            }
        }

        let location_hint = parsed.line_1.map(|line| {
            parsed.col_1.map_or_else(
                || format!("Ln {line}"),
                |col| format!("Ln {line}, Col {col}"),
            )
        });
        let file_group = (!is_cc_empty && !seen_mru.is_empty()).then_some("Workspace Files");

        if self.multi_root.workspace.roots().len() >= 2 {
            for cand in self.multi_root.workspace.fuzzy_match_files(parsed.path_query, 100) {
                let abs = self
                    .multi_root
                    .workspace
                    .root(cand.root_id)
                    .map(|r| r.root_path.join(&cand.rel_path))
                    .unwrap_or_else(|| cand.rel_path.clone());
                let detail = format!("{} • {}", cand.display_name, cand.rel_path.display());
                let hint = if is_cc_empty && location_hint.is_none() {
                    String::new()
                } else {
                    location_hint
                        .clone()
                        .unwrap_or_else(|| cand.language.display_name().to_owned())
                };
                let action = make_file_action(abs, parsed.line_1, parsed.col_1);
                let mut item = QuickInputItem::new(cand.name, detail, hint, action)
                    .with_file_icon(cand.rel_path.clone(), cand.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                if let Some(g) = file_group {
                    item = item.with_group(g);
                }
                items.push(item);
            }
        } else if let Some(index) = &self.workspace_index {
            for cand in index.fuzzy_match_files(parsed.path_query, 100) {
                if seen_mru.contains(&cand.rel_path) {
                    continue;
                }
                let detail = if is_cc_empty {
                    cand.rel_path
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    cand.rel_path.to_string_lossy().into_owned()
                };
                let hint = if is_cc_empty && location_hint.is_none() {
                    String::new()
                } else {
                    location_hint
                        .clone()
                        .unwrap_or_else(|| cand.language.display_name().to_owned())
                };
                let action = make_file_action(cand.rel_path.clone(), parsed.line_1, parsed.col_1);
                let mut item = QuickInputItem::new(cand.name, detail, hint, action)
                    .with_file_icon(cand.rel_path.clone(), cand.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                if let Some(g) = file_group {
                    item = item.with_group(g);
                }
                items.push(item);
            }
        } else {
            for f in &self.workspace_files {
                let rel_str = f.rel_path.to_string_lossy();
                if seen_mru.contains(&f.rel_path) {
                    continue;
                }
                if !path_lower.is_empty()
                    && !f.name.to_ascii_lowercase().contains(&path_lower)
                    && !rel_str.to_ascii_lowercase().contains(&path_lower)
                {
                    continue;
                }
                let detail = if is_cc_empty {
                    f.rel_path
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    rel_str.into_owned()
                };
                let hint = if is_cc_empty && location_hint.is_none() {
                    String::new()
                } else {
                    location_hint
                        .clone()
                        .unwrap_or_else(|| f.language.display_name().to_owned())
                };
                let action = make_file_action(f.rel_path.clone(), parsed.line_1, parsed.col_1);
                let mut item = QuickInputItem::new(f.name.clone(), detail, hint, action)
                    .with_file_icon(f.rel_path.clone(), f.language)
                    .with_plain_hint()
                    .allow_open_to_side();
                if let Some(g) = file_group {
                    item = item.with_group(g);
                }
                items.push(item);
            }
        }
        items
    }

    fn describe_known_file(&self, rel: &Path) -> Option<(String, String)> {
        if let Some(f) = self.workspace_files.iter().find(|f| f.rel_path == rel) {
            return Some((f.name.clone(), f.language.display_name().to_owned()));
        }
        if let Some(&buf_id) = self.path_to_buffer.get(rel)
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            let name = rel
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_owned();
            return Some((name, entry.language.display_name().to_owned()));
        }
        if let Some(index) = &self.workspace_index {
            let abs = index.root().join(rel);
            if abs.exists() {
                let name = rel
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_owned();
                return Some((name, "File".to_owned()));
            }
        }
        None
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
