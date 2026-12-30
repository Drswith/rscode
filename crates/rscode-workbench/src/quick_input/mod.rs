//! Floating Unified Quick Access overlay routing, prefix parsing, peek scroll, and actions (`DRS-320`).

mod commands;

pub(crate) fn preload_commands() {
    let _ = ref_command_catalog();
    let _ = commands::hidden_commands();
}

pub mod customize_layout;
mod files;
mod goto_line;
pub(crate) mod glass;
pub mod highlight;
mod keys;
mod parse;
pub mod providers;
pub mod ref_commands;
mod render;
mod scrollbar;
mod terminal_icons;

pub use customize_layout::CustomizeLayoutAction;
pub use highlight::{MatchMask, compute_match_mask};
pub use ref_commands::{RefCommandCatalog, RefCommandEntry, ref_command_catalog};
pub use render::quick_input_group_header_color;

pub use parse::{
    ParsedFileQuery, mode_for_query, parse_file_location_query, parse_goto_line,
    strip_mode_prefix, symbol_category,
};
pub(crate) use parse::SYMBOL_CATEGORY_ORDER;

use std::path::{Path, PathBuf};

use crate::editor_groups::EditorGroup;
use crate::view_containers::ViewContainerId;
use crate::{ActivityView, WorkbenchApp};
use rscode_workspace::CommandId;

/// Active Quick Input mode selected by shortcut, Command Center guide, or typed prefix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuickInputMode {
    /// File Quick Open (no prefix, `Cmd/Ctrl+P`), with MRU & compound `path:line:col` support.
    #[default]
    Files,
    /// Choose the editor for one resource without opening it on highlight.
    EditorPicker,
    /// Choose a workspace folder to remove.
    RemoveRootFolder,
    /// Command Palette (`>` prefix, `Cmd/Ctrl+Shift+P` / `F1`).
    Commands,
    /// Document Symbol Outline (`@` prefix).
    Symbols,
    /// Categorized Document Symbol Outline with live Peek Scroll (`@:` prefix).
    CategorizedSymbols,
    /// Go to Line/Column (`:` prefix, `Ctrl+G`).
    GotoLine,
    /// Workspace Symbol Search (`#` prefix, `Cmd/Ctrl+T`, V1.3 M6).
    WorkspaceSymbols,
    /// Quick Open Help listing all prefixes (`?` prefix).
    Help,
    /// Focus/open any docked view container (`view ` prefix).
    Views,
    /// Choose a visible view, then a new entry or an existing container.
    MoveView,
    /// Select where the chosen view should be moved.
    MoveViewDestination,
    /// Switch to or create an integrated terminal session (`term ` prefix).
    Terminals,
    /// Choose an ANSI color for the session that opened the picker.
    TerminalColor(u64),
    /// Choose a Codicon for the session that opened the picker.
    TerminalIcon(u64),
    /// Run a workspace or detected task (`task ` prefix).
    Tasks,
    /// Filter or jump to installed extensions (`ext ` prefix).
    Extensions,
    /// Workspace Task Picker (`workbench.action.tasks.runTask`, V1.3 M6).
    TaskPicker,
    /// Offline `.vsix` file path prompt (`workbench.extensions.action.installVSIX`, V1.4 M7).
    InstallVsixPath,
    /// Color Theme live-preview picker (`Cmd/Ctrl+K Cmd/Ctrl+T`).
    ThemePicker,
    /// Display language picker (`workbench.action.configureLocale`, `ADR-0007`).
    ConfigureLocale,
    /// `Local History: Find Entry to Restore` picker (`ADR-0007` Decision D / `DRS-339`).
    LocalHistoryPicker,
    /// Multi-select external editor import wizard (`ADR-0007` Decision C / `DRS-338`).
    SettingsImport,
    /// Settings actions for the current user profile.
    Profiles,
    /// Snippet actions available from Manage.
    Snippets,
    /// Centered scrollable `Customize Layout...` QuickInput (`ADR-0005` Decision C).
    CustomizeLayout,
    /// Status Bar Remote window actions picker.
    RemotePicker,
    /// Status Bar Git branch checkout/create picker.
    BranchPicker,
    /// Status Bar indentation mode & conversion picker.
    IndentationPicker,
    /// Status Bar encoding picker.
    EncodingPicker,
    /// Status Bar EOL (`LF` / `CRLF`) picker.
    EolPicker,
    /// Status Bar syntax language mode picker.
    LanguagePicker,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EditorPicker {
    pub(crate) root: Option<PathBuf>,
    pub(crate) path: PathBuf,
    pub(crate) group: u64,
}

/// Action yielded when selecting a candidate row inside Quick Input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickInputAction {
    /// Open or focus a workspace file by relative path, keeping it open by default.
    OpenFile(PathBuf),
    /// A workspace-local ID and the path shown when the picker opened.
    RemoveRootFolder(rscode_workspace::RootId, PathBuf),
    /// Choose text editing or the resource's built-in preview.
    ChooseEditor {
        /// True for Markdown or SVG preview.
        preview: bool,
    },
    /// Open a workspace file into an adjacent split editor group.
    OpenFileSide(PathBuf),
    /// Open a file and jump to a 0-based `(line_0, col_utf16)` location.
    OpenLocation {
        /// Workspace-relative or absolute path to open.
        path: PathBuf,
        /// 0-based line number.
        line_0: u32,
        /// 0-based UTF-16 column.
        col_utf16: u32,
    },
    /// Open a file into an adjacent split editor group and jump to a 0-based location.
    OpenLocationSide {
        /// Workspace-relative or absolute path to open.
        path: PathBuf,
        /// 0-based line number.
        line_0: u32,
        /// 0-based UTF-16 column.
        col_utf16: u32,
    },
    /// Replace the Quick Input query with a prefix (or clear Command Center guide) without closing.
    SetQuery(String),
    /// Dispatch a registered workbench command ID.
    RunCommand(CommandId),
    /// Dispatch a snippet action from Manage.
    Snippet(crate::menus::ManageGearAction),
    /// Task index and generation of the list shown when this row was selected.
    RunTask(usize, u64),
    /// An informational row that leaves the picker open on acceptance.
    Instruction,
    /// Jump to a 1-based line (and optional 1-based column) in the active tab.
    GotoLine {
        /// Target 1-based line number.
        line: u32,
        /// Optional target 1-based column number.
        col: Option<u32>,
    },
    /// Focus or reveal a workbench view container across Primary/Secondary Side Bar or Panel.
    FocusView(ViewContainerId),
    /// Choose which view to relocate.
    MoveView(ViewContainerId),
    /// Give the selected view its own entry in this slot.
    NewViewEntry(crate::ViewSlot),
    /// Place the selected view alongside the existing container's views.
    DockView(ViewContainerId),
    /// Switch to an existing integrated terminal session by index.
    SelectTerminal(usize),
    /// Set the selected session's ANSI color or reset it.
    TerminalColor(u64, Option<usize>),
    /// Set the selected session's Codicon or reset it.
    TerminalIcon(u64, Option<&'static str>),
    /// Spawn and focus a new integrated terminal session.
    NewTerminal,
    /// Focus the Extensions sidebar filtered to the selected extension.
    FocusExtension(String),
    /// Commit the chosen theme ID and persist `settings.json`.
    SelectTheme(String),
    /// Activate or install a display language from `Configure Display Language`.
    SelectLocale {
        /// Normalized locale tag (e.g. `"en"`, `"zh-cn"`).
        locale: String,
        /// Optional Open VSX extension ID (for `MS-CEINTL.vscode-language-pack-*`).
        extension_id: Option<String>,
        /// Whether the language pack is already installed locally.
        installed: bool,
    },
    /// Action inside the external editor import wizard (`DRS-338`).
    SettingsImport(crate::settings_import::SettingsImportAction),
    /// Install an offline `.vsix` package from the given local path.
    InstallVsix(PathBuf),
    /// Toggle a setting/axis inside `Customize Layout...` (keeps Quick Input open).
    CustomizeLayout(CustomizeLayoutAction),
    /// Close remote picker placeholder action.
    CloseRemoteOrNoop,
    /// Checkout an existing local Git branch.
    CheckoutBranch(String),
    /// Create and checkout a new Git branch.
    CreateBranch(String),
    /// Override active buffer indentation (`insert_spaces`, `tab_size`).
    SetIndentation {
        /// Insert spaces (`true`) or tabs (`false`).
        insert_spaces: bool,
        /// Tab width in columns.
        tab_size: u32,
    },
    /// Convert leading whitespace in the active buffer.
    ConvertIndentation {
        /// Convert to spaces (`true`) or tabs (`false`).
        to_spaces: bool,
    },
    /// Override active buffer character encoding by WHATWG label.
    SetEncoding(&'static str),
    /// Update active buffer line-ending sequence.
    SetLineEnding(rscode_core::LineEnding),
    /// Override active buffer syntax language mode.
    SetLanguage(rscode_syntax::LanguageId),
    /// Restore a `Local History` snapshot entry by newest-first index.
    RestoreLocalHistory(usize),
}

impl QuickInputAction {
    /// Converts a file/location action into its `Open to the Side` split variant.
    #[must_use]
    pub fn into_open_to_side(self) -> Self {
        match self {
            Self::OpenFile(path) => Self::OpenFileSide(path),
            Self::OpenLocation {
                path,
                line_0,
                col_utf16,
            } => Self::OpenLocationSide {
                path,
                line_0,
                col_utf16,
            },
            other => other,
        }
    }
}

/// One rendered row in the floating Quick Input dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickInputItem {
    /// Primary display label.
    pub label: String,
    /// Secondary path/category/description text.
    pub detail: String,
    /// Optional right-aligned hint (such as formatted keybinding or plain text description).
    pub hint: String,
    /// When `true`, renders `hint` as plain muted text rather than beveled 3D keycaps.
    pub hint_is_plain_text: bool,
    /// Optional section header shown above the first consecutive row in a group.
    pub group: Option<&'static str>,
    /// Optional inline right-aligned separator label (with `1px` top border divider on the first
    /// row of a new section), matching `quickInput.css` `.quick-input-list-separator`.
    pub inline_group: Option<&'static str>,
    /// Optional leading Codicon icon name rendered before `label` (e.g. `"layout-panel"`).
    pub icon: Option<&'static str>,
    /// Optional file icon resolved via Seti/file-icon theme `(rel_path, language)`.
    pub file_icon: Option<(PathBuf, rscode_syntax::LanguageId)>,
    /// When `true`, renders an inline `✓` checkmark immediately after `label`.
    pub checked: bool,
    /// When `true`, renders the per-row `Open to the Side` (`split-horizontal`) action icon.
    pub supports_open_to_side: bool,
    /// Associated execution payload.
    pub action: QuickInputAction,
}

impl QuickInputItem {
    /// Creates a standard ungrouped Quick Input item without the side-split button.
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        detail: impl Into<String>,
        hint: impl Into<String>,
        action: QuickInputAction,
    ) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            hint: hint.into(),
            hint_is_plain_text: false,
            group: None,
            inline_group: None,
            icon: None,
            file_icon: None,
            checked: false,
            supports_open_to_side: false,
            action,
        }
    }

    /// Marks `hint` as plain right-aligned text instead of beveled 3D keycaps.
    #[must_use]
    pub fn with_plain_hint(mut self) -> Self {
        self.hint_is_plain_text = true;
        self
    }

    /// Attaches a Seti/theme file icon for file Quick Open rows.
    #[must_use]
    pub fn with_file_icon(mut self, path: PathBuf, language: rscode_syntax::LanguageId) -> Self {
        self.file_icon = Some((path, language));
        self
    }

    /// Attaches a section group header label to this row.
    #[must_use]
    pub fn with_group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    /// Attaches an inline right-aligned section separator label (`quickInput.css`
    /// `.quick-input-list-separator` + `1px` top border on group transitions).
    #[must_use]
    pub fn with_inline_group(mut self, group: &'static str) -> Self {
        self.inline_group = Some(group);
        self
    }

    /// Attaches a leading Codicon icon name rendered before the row label.
    #[must_use]
    pub fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Marks this row with an inline checkmark immediately following the label.
    #[must_use]
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Marks this row as supporting `Open to the Side` (`Cmd/Ctrl+Enter` + split icon).
    #[must_use]
    pub fn allow_open_to_side(mut self) -> Self {
        self.supports_open_to_side = true;
        self
    }
}

/// Saved editor scroll/cursor position restored when cancelling a line preview with `Escape`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymbolPeekState {
    /// Tab ID whose viewport was peek-scrolled.
    pub tab_id: u64,
    /// Original vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// Original 1-based cursor line.
    pub cursor_line: u32,
    /// Original 1-based cursor column.
    pub cursor_col: u32,
}

impl WorkbenchApp {
    /// Opens Quick Input in the specified mode with initial query text.
    pub fn open_quick_input(&mut self, mode: QuickInputMode, query: String) {
        self.view_containers.moving_view = None;
        self.explorer_panes.ux.compare_picker = None;
        if mode != QuickInputMode::EditorPicker {
            self.explorer_panes.ux.editor_picker = None;
        }
        self.multi_root.removal_choices.clear();
        if mode == QuickInputMode::RemoveRootFolder {
            self.multi_root.removal_choices.extend(self.multi_root.workspace.roots().iter()
                .map(|r| (r.id, r.root_path.clone(), r.display_name.clone())));
        }
        self.quick_input_open = true;
        render::reset_quick_input_hover();
        self.quick_input_mode = mode;
        self.quick_input_query = query;
        self.quick_input_selected = 0;
        self.quick_input_from_command_center = false;
        self.finish_peek(true);
        if matches!(mode, QuickInputMode::CategorizedSymbols | QuickInputMode::GotoLine) {
            self.peek_selected_line();
        } else if mode == QuickInputMode::ConfigureLocale {
            self.open_configure_locale_picker();
        } else if mode == QuickInputMode::BranchPicker {
            let root = self.workspace_index.as_ref().map(|i| i.root());
            self.branch_picker.open(root, self.make_wake_cb());
        }
    }

    /// Opens Quick Input from the Title Bar Command Center capsule, showing top mode guides.
    pub fn open_quick_input_from_command_center(&mut self) {
        self.open_quick_input(QuickInputMode::Files, String::new());
        self.quick_input_from_command_center = true;
    }

    /// Closes Quick Input, reverting uncommitted Theme Picker previews or a line preview.
    pub fn close_quick_input(&mut self, revert_preview: bool) {
        self.view_containers.moving_view = None;
        self.explorer_panes.ux.compare_picker = None;
        self.finish_peek(revert_preview);
        if revert_preview && self.quick_input_mode == QuickInputMode::ThemePicker {
            self.revert_theme_preview();
        } else if !revert_preview {
            crate::vsc_ui::action::blur();
        }
        self.explorer_panes.ux.editor_picker = None;
        self.multi_root.removal_choices.clear();
        self.quick_input_open = false;
        self.quick_input_query.clear();
        self.quick_input_selected = 0;
        self.quick_input_mode = QuickInputMode::Files;
        self.quick_input_from_command_center = false;
        self.focus_editor_pending = true;
    }

    /// Opens a location into an adjacent horizontal split editor group and jumps to `(line_0, col_utf16)`.
    pub fn open_location_to_side(&mut self, path: &Path, line_0: u32, col_utf16: u32) {
        if let Some(cur) = self.current_nav_location() {
            self.nav_history.record_jump(cur);
        }
        if let Some(split_id) = self.split_for_side_editor() {
            self.jump_to_location_in_group(path, line_0, col_utf16, Some(split_id));
        }
    }

    fn peek_scroll_to_line(&mut self, line_1: u32, col: Option<u32>) {
        use crate::editor_canvas as canvas;

        let Some((tab_id, buf_id, cursor_line, cursor_col)) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .and_then(|t| {
                self.path_to_buffer
                    .get(&t.rel_path)
                    .map(|&b| (t.id, b, t.cursor_line, t.cursor_col))
            })
        else {
            return;
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return;
        };
        let opts = &self.lang_editor_settings.get(&entry.language)
            .unwrap_or(&self.default_editor_settings).render;
        let line_h = opts.line_height.max(1.0);
        let max_line = entry.buffer.line_count().saturating_sub(1);
        let target_0 = line_1.saturating_sub(1).min(max_line);
        let view = self.tab_views.entry(tab_id).or_default();
        if self.quick_input_peek.is_none() {
            self.quick_input_peek = Some(SymbolPeekState {
                tab_id,
                scroll_y: view.scroll_y,
                cursor_line,
                cursor_col,
            });
        }
        let viewport_h = view.last_rect.h.max(line_h * 4.0);
        if self.quick_input_mode == QuickInputMode::GotoLine {
            let buf = &entry.buffer;
            let hidden = canvas::hidden_ranges_from_folds(&entry.syntax.folds, &view.folded_lines);
            let layout = canvas::EditorLayout::compute_with_metrics(
                buf.line_count(), self.last_cell_width, line_h, opts.line_numbers,
            );
            let index = buf.char_index_at_visual_col(
                target_0, col.unwrap_or(1).saturating_sub(1), canvas::EDITOR_TAB_WIDTH,
            );
            let (line, row, _) = layout.navigation_position(buf, index, &hidden, view.last_rect.w, opts);
            view.preview_line = Some(line + 1);
            view.scroll_y = ((row as f32 + 0.5) * line_h - viewport_h * 0.5).max(0.);
        } else {
            view.preview_line = None;
            let target_y = (target_0 as f32 * line_h - line_h * 2.0).max(0.0);
            let max_scroll = ((entry.buffer.line_count() as f32 * line_h) - viewport_h * 0.5).max(0.0);
            view.scroll_y = target_y.min(max_scroll);
        }
    }

    fn finish_peek(&mut self, restore: bool) {
        let Some(peek) = self.quick_input_peek.take() else {
            return;
        };
        if let Some(view) = self.tab_views.get_mut(&peek.tab_id) {
            view.preview_line = None;
            if restore {
                view.scroll_y = peek.scroll_y;
            }
        }
    }

    fn peek_selected_line(&mut self) {
        self.preview_line_item(&self.quick_input_items());
    }

    fn preview_line_item(&mut self, items: &[QuickInputItem]) {
        if let Some(item) = items.get(self.quick_input_selected)
            && let QuickInputAction::GotoLine { line, col } = item.action
        {
            self.peek_scroll_to_line(line, col);
        } else {
            self.finish_peek(true);
        }
    }

    pub(crate) fn apply_quick_input_action(&mut self, action: QuickInputAction) {
        if self.accept_compare_pick(&action) {
            return;
        }
        if let QuickInputAction::CustomizeLayout(layout_act) = action {
            customize_layout::apply_customize_layout_action(self, layout_act);
            return;
        }
        if let QuickInputAction::SettingsImport(import_act) = action {
            crate::settings_import::apply_settings_import_action(self, import_act);
            return;
        }
        if crate::status_bar::pickers::apply_status_bar_picker_action(self, &action) {
            return;
        }
        match action {
            QuickInputAction::RemoveRootFolder(id, path) => {
                self.close_quick_input(false);
                if self.multi_root.workspace.root(id).is_some_and(|r| r.root_path == path) {
                    if self.multi_root.workspace.roots().len() == 1 {
                        self.remove_last_workspace_folder(id);
                    } else {
                        self.remove_root_folder(id);
                    }
                }
            }
            QuickInputAction::ChooseEditor { preview } => {
                let target = self.explorer_panes.ux.editor_picker.take();
                self.close_quick_input(false);
                if let Some(target) = target {
                    self.accept_editor_picker(target, preview);
                }
            }
            QuickInputAction::OpenFile(path) => {
                self.close_quick_input(false);
                let preview = self
                    .resolved_settings()
                    .effective_value("workbench.editor.enablePreviewFromQuickOpen", None)
                    .is_some_and(|v| v.as_bool() == Some(true));
                self.open_file(&path, preview);
            }
            QuickInputAction::OpenFileSide(path) => {
                self.close_quick_input(false);
                self.open_file_to_side(&path);
                if let Some(tab) = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                {
                    self.tab_views.entry(tab.id).or_default();
                }
            }
            QuickInputAction::OpenLocation {
                path,
                line_0,
                col_utf16,
            } => {
                self.close_quick_input(false);
                self.jump_to_location(&path, line_0, col_utf16, true);
            }
            QuickInputAction::OpenLocationSide {
                path,
                line_0,
                col_utf16,
            } => {
                self.close_quick_input(false);
                self.open_location_to_side(&path, line_0, col_utf16);
            }
            QuickInputAction::SetQuery(next_query) => {
                self.finish_peek(true);
                self.quick_input_from_command_center = false;
                self.quick_input_query = next_query;
                self.quick_input_mode =
                    mode_for_query(QuickInputMode::Files, &self.quick_input_query);
                self.quick_input_selected = 0;
                if matches!(self.quick_input_mode, QuickInputMode::CategorizedSymbols | QuickInputMode::GotoLine) {
                    self.peek_selected_line();
                } else if self.quick_input_mode == QuickInputMode::WorkspaceSymbols {
                    let needle = strip_mode_prefix(&self.quick_input_query).to_owned();
                    self.request_workspace_symbols_live(&needle);
                }
            }
            QuickInputAction::RunTask(idx, generation) => {
                if self.tasks_ui.task_generation == generation
                    && let Some(task) = self.tasks_ui.tasks.get(idx).cloned()
                    && let Some(root) = self.task_root().map(Path::to_owned)
                    && self.tasks_ui.picker_root.as_ref() == Some(&root)
                {
                    self.close_quick_input(false);
                    self.run_task_definition(&task, &root);
                }
            }
            QuickInputAction::Snippet(action) => {
                self.close_quick_input(false);
                self.apply_manage_gear_action(action);
            }
            QuickInputAction::RunCommand(cmd) => {
                let enabled = self.command_enabled(cmd);
                if self.quick_input_mode == QuickInputMode::Commands && enabled {
                    commands::record(self, cmd);
                }
                self.close_quick_input(false);
                if enabled {
                    self.execute_command(cmd);
                } else {
                    self.lsp_status_message = Some("Command unavailable in this context".into());
                }
            }
            QuickInputAction::Instruction => {}
            QuickInputAction::GotoLine { line, col } => {
                let origin = self.current_nav_location();
                let should_push = origin.as_ref().is_some_and(|o| o.line_1 != line);
                self.close_quick_input(false);
                if should_push && let Some(cur) = origin {
                    self.nav_history.record_jump(cur);
                }
                self.goto_line_in_active_tab(line, col);
            }
            QuickInputAction::MoveView(view) => {
                self.open_quick_input(QuickInputMode::MoveViewDestination, String::new());
                self.view_containers.moving_view = Some(view);
            }
            QuickInputAction::NewViewEntry(slot) => {
                let moving = self.view_containers.moving_view.take();
                self.close_quick_input(false);
                if let Some(view) = moving {
                    self.detach_view_to_slot(view, slot);
                }
            }
            QuickInputAction::DockView(container) => {
                let moving = self.view_containers.moving_view.take();
                self.close_quick_input(false);
                if let Some(view) = moving {
                    self.dock_view_in(view, container);
                }
            }
            QuickInputAction::FocusView(id) => {
                self.close_quick_input(false);
                if matches!(id, ViewContainerId::Outline | ViewContainerId::Timeline)
                    && let Some(command) = id.focus_command()
                {
                    self.execute_command(command);
                    return;
                }
                self.reveal_view_slot(&id);
                if let Some(av) = id.to_activity_view()
                    && self.view_containers.slot_of(&id)
                        == crate::view_containers::ViewSlot::PrimarySideBar
                {
                    self.activity_view = av;
                }
                if let Some(pt) = id.to_panel_tab()
                    && self.view_containers.slot_of(&id) == crate::view_containers::ViewSlot::Panel
                {
                    self.panel_tab = pt;
                    self.terminal_focused = pt == crate::PanelTab::Terminal;
                    if pt == crate::PanelTab::Terminal {
                        self.ensure_terminal_for_panel();
                        self.focus_panel_terminal();
                        self.focus_terminal_pending = true;
                    }
                }
            }
            QuickInputAction::SelectTerminal(idx) => {
                self.close_quick_input(false);
                self.select_terminal(idx);
            }
            QuickInputAction::TerminalColor(..) | QuickInputAction::TerminalIcon(..) => {
                self.apply_terminal_appearance(action);
            }
            QuickInputAction::NewTerminal => {
                self.close_quick_input(false);
                self.execute_command(CommandId::TERMINAL_NEW);
            }
            QuickInputAction::FocusExtension(query) => {
                self.close_quick_input(false);
                self.activity_view = ActivityView::Extensions;
                self.extensions.invalidate_query();
                self.extensions.search_query = query;
                self.reveal_view_slot(&ViewContainerId::Extensions);
                self.extensions.focus_search_pending = true;
            }
            QuickInputAction::SelectTheme(theme_id) => {
                self.commit_theme(&theme_id);
                self.close_quick_input(false);
            }
            QuickInputAction::SelectLocale {
                locale,
                extension_id,
                installed,
            } => {
                self.close_quick_input(false);
                self.select_display_locale(&locale, extension_id.as_deref(), installed);
            }
            QuickInputAction::RestoreLocalHistory(idx) => {
                self.close_quick_input(false);
                self.timeline_state
                    .local_history()
                    .spawn_load(idx, false, true, self.make_wake_cb());
            }
            QuickInputAction::InstallVsix(path) => {
                self.close_quick_input(false);
                if !path.as_os_str().is_empty() {
                    self.queue_install_vsix_from_path(path);
                }
            }
            QuickInputAction::CustomizeLayout(_)
            | QuickInputAction::SettingsImport(_)
            | QuickInputAction::CloseRemoteOrNoop
            | QuickInputAction::CheckoutBranch(_)
            | QuickInputAction::CreateBranch(_)
            | QuickInputAction::SetIndentation { .. }
            | QuickInputAction::ConvertIndentation { .. }
            | QuickInputAction::SetEncoding(_)
            | QuickInputAction::SetLineEnding(_)
            | QuickInputAction::SetLanguage(_) => {}
        }
    }
}
