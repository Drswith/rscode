//! Zero-allocation VS Code `when` expression evaluator for `ref-menus.json` entries (`ADR-0009` Decision B).
//!
//! Supports `!`, `&&`, `||`, parentheses `(...)`, `==`, `!=`, string/bool literals, and dotted
//! context keys (e.g. `He.writable`, `config.workbench.editor.enablePreview`, `pi.tabsSingularSelection`).
//!
//! All Copilot/Chat/internal debug keys (`re.enabled`, `randomOneOf`, `mcpGroupHeader`, `inlineChat*`,
//! `keydown`, `sessionsViewPane.*`, etc.) strictly evaluate to `false` in pure-CPU `rscode`.

use std::cell::Cell;

use rscode_workspace::WhenContext;

thread_local! {
    static FRAME_ENV: Cell<Option<MenuWhenEnv>> = const { Cell::new(None) };
}

/// Bind only for this window's render pass, including nested offscreen renders.
pub(crate) fn enter_menu_context(env: MenuWhenEnv) -> impl Drop {
    struct Restore(Option<MenuWhenEnv>, std::marker::PhantomData<*const ()>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FRAME_ENV.set(self.0);
        }
    }
    Restore(FRAME_ENV.replace(Some(env)), std::marker::PhantomData)
}

/// Context snapshot evaluated against `ref-menus.json` `when` expressions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MenuWhenEnv {
    /// Base workbench focus/visibility flags.
    pub base: WhenContext,
    /// `true` on macOS (`Reveal in Finder`).
    pub is_macos: bool,
    /// Explorer target row is a directory (or blank workspace root area).
    pub explorer_is_folder: bool,
    /// Explorer target row is a workspace root folder (or blank workspace root area).
    pub explorer_is_root: bool,
    /// Explorer target row is backed by a resource path.
    pub explorer_has_resource: bool,
    /// A file has previously been marked via `Select for Compare`.
    pub explorer_selected_for_compare: bool,
    /// Language and media type of the clicked Explorer resource.
    pub explorer_language: Option<rscode_syntax::LanguageId>,
    /// File extension accepted by the Images Preview contribution.
    pub explorer_media: bool,
    /// A loaded TypeScript command provider can resolve file references.
    pub ts_file_references: bool,
    /// Images Preview context menu setting.
    pub explorer_carousel_enabled: bool,
    /// Explorer target supports moving to OS trash.
    pub explorer_moveable_to_trash: bool,
    /// Explorer target has alternate editor IDs (`Open With...`).
    pub explorer_has_open_with: bool,
    /// Resource belongs to a local filesystem scheme.
    pub is_filesystem_resource: bool,
    /// Multiple items are selected in a list (`Compare Selected`).
    pub list_double_selection: bool,
    /// Editor tab strip is visible.
    pub editor_tabs_visible: bool,
    /// Multiple editor groups are visible.
    pub multiple_editor_groups: bool,
    /// Active editor tab is a preview tab (`Keep Open`).
    pub editor_is_preview: bool,
    /// VS Code's `activeEditorIsPinned` is the sticky state, independent of preview.
    pub editor_is_pinned: bool,
    /// Editor tab has unsaved changes.
    pub editor_is_dirty: bool,
    /// Active editor tab cannot be closed.
    pub editor_cannot_close: bool,
    /// Preview editors are enabled (`config.workbench.editor.enablePreview`).
    pub editor_enable_preview: bool,
    /// Default split orientation is vertical (`Split Down` vs `Split Right`).
    pub split_vertically: bool,
    /// Active editor is a side-by-side / diff editor (`Join in Group`).
    pub side_by_side_active: bool,
    /// Active editor supports `Split in Group`.
    pub can_split_in_group: bool,
    /// Breadcrumbs are available for the active editor.
    pub breadcrumbs_possible: bool,
    /// The active editor's breadcrumb strip is visible.
    pub breadcrumbs_visible: bool,
    /// Breadcrumbs currently include at least one symbol segment.
    pub breadcrumbs_has_symbols: bool,
    /// Multiple editor tabs are selected in the group.
    pub multiple_editors_selected: bool,
    /// Active editor has alternate editor IDs (`Reopen Editor With...`).
    pub editor_has_available_ids: bool,
    /// Active editor document is writable.
    pub editor_writable: bool,
    /// Active editor document is read-only.
    pub editor_read_only: bool,
    /// Active editor holds text focus.
    pub editor_text_focus: bool,
    /// Active editor file has one or more diagnostics (`Quick Fix...` visibility).
    pub editor_has_diagnostics: bool,
    /// Terminal tab context refers to a single selected tab.
    pub terminal_tabs_singular: bool,
    /// Focused terminal tab is part of a split terminal group.
    pub split_terminal_tab_focused: bool,
    /// Active terminal runs a task.
    pub task_terminal_active: bool,
    /// Window is fullscreen.
    pub is_fullscreen: bool,
    /// Multi-root workspace mode is active.
    pub is_multi_root_workspace: bool,
    /// Source Control resource row is in the Staged group.
    pub scm_resource_staged: bool,
    /// Active view ID used by ViewTitle contributions.
    pub view: Option<&'static str>,
    /// Panel has keyboard focus, independently of visibility.
    pub panel_focus: bool,
    /// Invoking search result is a match (true) or file (false).
    pub search_match: Option<bool>,
    /// Replace controls are expanded in Search.
    pub search_replace: bool,
    /// Number of open terminal groups (a split counts as one).
    pub terminal_group_count: usize,
    /// Number of roots in the current window.
    pub workspace_folder_count: usize,
    /// Editor implementation for the active tab, if any.
    pub active_editor: Option<&'static str>,
    /// An active text buffer is available for editor commands.
    pub editor_buffer: bool,
    /// Empty selections copy the entire line in the active editor.
    pub empty_selection_clipboard: bool,
    /// Another tab is open in the active group.
    pub multiple_tabs: bool,
    /// The group has a tab after the active tab.
    pub tabs_to_right: bool,
    /// An adjacent editor group exists to the left.
    pub left_group: bool,
    /// An adjacent editor group exists to the right.
    pub right_group: bool,
    /// Navigation history has a previous location.
    pub can_navigate_back: bool,
    /// Navigation history has a next location.
    pub can_navigate_forward: bool,
    /// The debug adapter is paused.
    pub debug_stopped: bool,
    /// Panel alignment permits maximizing.
    pub can_maximize_panel: bool,
    /// Git worker is attached.
    pub git_available: bool,
    /// Current history reference tracks a remote branch.
    pub scm_has_remote: bool,
    /// SCM resource tree mode for group and view actions.
    pub scm_tree: bool,
    /// Number of repositories in the current SCM view.
    pub scm_repository_count: usize,
    /// The extension status of the row under the pointer.
    pub extension_status: Option<&'static str>,
}

impl MenuWhenEnv {
    pub(crate) fn for_context_menu() -> Self {
        FRAME_ENV.get().unwrap_or_else(|| Self::for_workbench(WhenContext::empty()))
    }

    pub(crate) fn has_frame_context() -> bool { FRAME_ENV.get().is_some() }

    /// Builds a default pure-CPU environment derived from `base` and host OS.
    #[must_use]
    pub fn from_when_context(base: WhenContext) -> Self {
        let Some(mut env) = FRAME_ENV.get() else {
            return Self::for_workbench(base);
        };
        env.base = base;
        env.editor_is_pinned = base.contains(WhenContext::ACTIVE_EDITOR_IS_PINNED);
        env.editor_text_focus = base.contains(WhenContext::EDITOR_FOCUS);
        env.editor_read_only = base.contains(WhenContext::EDITOR_READONLY);
        env.editor_writable = env.editor_buffer && !env.editor_read_only;
        env
    }

    pub(crate) fn for_workbench(base: WhenContext) -> Self {
        let ro = base.contains(WhenContext::EDITOR_READONLY);
        Self {
            base,
            is_macos: cfg!(target_os = "macos"),
            explorer_has_resource: true,
            explorer_carousel_enabled: true,
            explorer_moveable_to_trash: true,
            explorer_has_open_with: true,
            is_filesystem_resource: true,
            editor_tabs_visible: true,
            editor_is_pinned: base.contains(WhenContext::ACTIVE_EDITOR_IS_PINNED),
            editor_enable_preview: true,
            side_by_side_active: base.contains(WhenContext::DIFF_EDITOR_FOCUS),
            can_split_in_group: true,
            editor_has_available_ids: true,
            editor_writable: !ro,
            editor_read_only: ro,
            editor_text_focus: base.contains(WhenContext::EDITOR_FOCUS),
            terminal_tabs_singular: true,
            panel_focus: base.contains(WhenContext::TERMINAL_FOCUS),
            workspace_folder_count: 1,
            terminal_group_count: 1,
            active_editor: base.contains(WhenContext::EDITOR_FOCUS).then_some("workbench.editors.files.textFileEditor"),
            ..Self::default()
        }
    }

    /// Scope contribution visibility to the invoking view.
    #[must_use]
    pub fn with_view(mut self, view: &'static str) -> Self {
        self.view = Some(view);
        self
    }

    /// Scope Search contributions to the row under the pointer.
    #[must_use]
    pub fn for_search_row(mut self, is_match: bool, replace: bool) -> Self {
        self.base.insert(WhenContext::SEARCH_VIEWLET_VISIBLE);
        self.search_match = Some(is_match);
        self.search_replace = replace;
        self
    }

    /// Configures this environment for a Source Control row context menu.
    #[must_use]
    pub fn for_scm_row(mut self, staged: bool) -> Self {
        self.scm_resource_staged = staged;
        self
    }

    /// Configures this environment for an Explorer context menu target.
    #[must_use]
    pub fn for_explorer(
        mut self,
        is_folder: bool,
        is_root: bool,
        selected_for_compare: bool,
    ) -> Self {
        self.explorer_language = None;
        self.explorer_is_folder = is_folder;
        self.explorer_is_root = is_root;
        self.explorer_has_resource = !is_root || is_folder;
        self.explorer_selected_for_compare |= selected_for_compare;
        self.explorer_moveable_to_trash = !is_root;
        self.explorer_has_open_with = !is_folder && self.explorer_has_resource;
        self.is_filesystem_resource = self.explorer_has_resource;
        self
    }

    /// Configures this environment for an Editor context menu with diagnostic availability.
    #[must_use]
    pub fn with_diagnostics(mut self, has_diagnostics: bool) -> Self {
        self.editor_has_diagnostics = has_diagnostics;
        self
    }

    /// Configures this environment for an Editor tab context menu (`EditorTitleContext`).
    #[must_use]
    pub fn for_editor_tab(mut self, is_preview: bool, is_sticky: bool, is_diff: bool) -> Self {
        self.base.set(WhenContext::ACTIVE_EDITOR_IS_PINNED, is_sticky);
        self.editor_is_preview = is_preview;
        self.editor_is_pinned = is_sticky;
        self.side_by_side_active = is_diff;
        self.can_split_in_group = !is_diff;
        self
    }

    /// Resolves a string-valued key for `==` / `!=` comparisons.
    fn lookup_str(&self, key: &str) -> Option<&'static str> {
        match key {
            "view" => self.view,
            "config.terminal.integrated.tabs.showActiveTerminal" => Some("singleTerminalOrNarrow"),
            "scmProvider" => Some("git"),
            "scmViewMode" => Some(if self.scm_tree { "tree" } else { "list" }),
            "extensionStatus" => self.extension_status,
            "scmResourceGroup" => Some(if self.scm_resource_staged { "index" } else { "workingTree" }),
            "config.git.untrackedChanges" => Some("mixed"),
            "remoteName" => Some(""),
            "resourceLangId" => self.explorer_language.map(|lang| lang.vscode_id()),
            "resourceScheme" => self.is_filesystem_resource.then_some("file"),
            "watchItemType" if self.view == Some("workbench.debug.watchesView") => Some("expression"),
            "breakpointItemType" if self.view == Some("workbench.debug.breakPointsView") => Some("breakpoint"),
            "workbenchState" => Some(if self.is_multi_root_workspace {
                "workspace"
            } else if self.workspace_folder_count == 0 {
                "empty"
            } else {
                "folder"
            }),
            "workbenchMode" => Some("standard"),
            "config.workbench.editor.enablePreview" => {
                Some(if self.editor_enable_preview { "true" } else { "false" })
            }
            "config.inlineChat.askInChat" => Some("false"),
            "activeEditor" => self.active_editor,
            "debugState" if self.debug_stopped => Some("stopped"),
            "debugState" if self.base.contains(WhenContext::DEBUG_IN_PROGRESS) => Some("running"),
            "debugState" => Some("inactive"),
            "updateState" => Some("idle"),
            _ => None,
        }
    }

    /// Resolves a boolean context key against `self`.
    /// Unknown keys (including Copilot/Chat/internal keys) strictly return `false`.
    #[must_use]
    pub fn lookup_bool(&self, key: &str) -> bool {
        if let Some(v) = self.base.flag_by_name(key) {
            return v;
        }
        match key {
            "canNavigateBack" => self.can_navigate_back,
            "canNavigateForward" => self.can_navigate_forward,
            "activeEditorGroupEmpty" => self.active_editor.is_none(),
            "activeEditorGroupLast" => !self.right_group,
            "panelFocus" => self.panel_focus,
            "inOutput" => self.view == Some("workbench.panel.output"),
            "watchExpressionsExist" => self.view == Some("workbench.debug.watchesView"),
            "breakpointsExist" => self.view == Some("workbench.debug.breakPointsView"),
            // Menu declarations use the symbolic names, keybinding rules use the live keys.
            "sn.ReplaceActiveKey" | "replaceActive" => self.search_replace,
            "sn.MatchFocusKey" | "matchFocus" => self.search_match == Some(true),
            "sn.FileFocusKey" | "sn.FileMatchOrFolderMatchWithResourceFocusKey"
            | "fileMatchFocus" | "fileMatchOrFolderMatchWithResourceFocus" => self.search_match == Some(false),
            "sn.HasSearchResults" | "sn.FileMatchOrMatchFocusKey" | "sn.IsEditableItemKey"
            | "fileMatchOrMatchFocus" | "isEditableItem" => self.search_match.is_some(),
            "isMac" => self.is_macos,
            "isWeb" => false,
            "isLinux" => cfg!(target_os = "linux"),
            "isWindows" => cfg!(windows),
            "shellExecutionSupported" | "processExecutionSupported" => true,
            "pi.processSupported" => self.base.contains(WhenContext::TERMINAL_PROCESS_SUPPORTED) || self.terminal_tabs_singular,
            "config.terminal.integrated.tabs.enabled" => true,
            "pi.shouldShowViewInlineActions" => self.view == Some("terminal") && self.terminal_tabs_singular,
            "scmCurrentHistoryItemRefHasRemote" => self.scm_has_remote,
            "config.git.showInlineOpenFileAction" | "config.git.openDiffOnClick" => true,
            "explorerResourceIsFolder" => self.explorer_is_folder,
            "explorerResourceIsMedia" => self.explorer_media,
            "tsSupportsFileReferences" => self.ts_file_references,
            "config.imageCarousel.explorerContextMenu.enabled" => self.explorer_carousel_enabled,
            "explorerResourceIsRoot" => self.explorer_is_root,
            "resourceSet" => self.explorer_has_resource,
            "resourceSelectedForCompare" => self.explorer_selected_for_compare,
            "explorerResourceMoveableToTrash" => self.explorer_moveable_to_trash,
            "explorerResourceAvailableEditorIds" => self.explorer_has_open_with,
            "isFileSystemResource" => self.is_filesystem_resource,
            "listDoubleSelection" => self.list_double_selection,
            "enterMultiRootWorkspaceSupport" => self.explorer_is_root,
            "editorTabsVisible" => self.editor_tabs_visible,
            "editorPartMultipleEditorGroups" => self.multiple_editor_groups,
            "isInDiffEditor" | "textCompareEditorActive" => self.side_by_side_active,
            "editorHasDiagnostics" => self.editor_has_diagnostics,
            "activeEditorIsNotPreview" => self.active_editor.is_some() && !self.editor_is_preview,
            "activeEditorIsDirty" => self.editor_is_dirty,
            "activeEditorCannotClose" => self.editor_cannot_close,
            "activeEditorAvailableEditorIds" => self.editor_has_available_ids,
            "config.workbench.editor.enablePreview" => self.editor_enable_preview,
            "splitEditorsVertically" => self.split_vertically,
            "sideBySideEditorActive" => self.side_by_side_active,
            "activeEditorCanSplitInGroup" => self.can_split_in_group,
            "breadcrumbsPossible" => self.breadcrumbs_possible,
            "breadcrumbsVisible" => self.breadcrumbs_visible,
            "breadcrumbsHasSymbols" => self.breadcrumbs_has_symbols,
            "multipleEditorsSelectedInGroup" => self.multiple_editors_selected,
            "twoEditorsSelectedInGroup" => false,
            "SelectedEditorsInGroupFileOrUntitledResourceContextKey" => false,
            "He.writable" => self.editor_writable,
            "He.readOnly" => self.editor_read_only,
            "He.editorTextFocus" | "He.focus" => self.editor_text_focus,
            "He.hasNonEmptySelection" => self.base.contains(WhenContext::EDITOR_HAS_SELECTION),
            "He.inCompositeEditor" | "He.hasDocumentFormattingProvider" | "He.editorSimpleInput" => {
                false
            }
            "pi.tabsSingularSelection" => self.terminal_tabs_singular,
            "pi.splitTerminalTabFocused" => self.split_terminal_tab_focused,
            "taskTerminalActive" => self.task_terminal_active,
            "isFullscreen" => self.is_fullscreen,
            "scmResourceStaged" => self.scm_resource_staged,
            // Explicitly blocked Chat/Copilot/internal keys
            "re.enabled"
            | "re.inChatSession"
            | "re.speechToTextConfigured"
            | "re.Setup.hidden"
            | "re.Setup.disabledInWorkspace"
            | "randomOneOf"
            | "mcpGroupHeader"
            | "keydown"
            | "hasProfiles"
            | "hasConflicts"
            | "hasSpeechProvider"
            | "sessionsViewPane.filter.showArchived"
            | "notebookEditorFocused"
            | "jumpToCursorSupported"
            | "disassembleRequestSupported"
            | "languageSupportsDisassembleRequest" => false,
            _ => false,
        }
    }
}

/// Returns `true` for Copilot / Chat / agent-debug commands that should never appear in pure-CPU `rscode`.
#[must_use]
pub fn is_filtered_internal_command(command_id: &str) -> bool {
    command_id.starts_with("workbench.action.chat.")
        || command_id.starts_with("inlineChat.")
        || command_id.starts_with("chat.internal.")
        || command_id.starts_with("agent-debug-log")
        || command_id == "workbench.action.editorDictation.start"
        || command_id == "workbench.action.terminal.startVoice"
        || command_id == "explorer.download"
        || command_id == "explorer.upload"
}

/// Evaluates an optional VS Code `when` expression string against `env`.
/// Empty/missing expressions evaluate to `true`.
#[must_use]
pub fn eval_menu_when(raw: Option<&str>, env: &MenuWhenEnv) -> bool {
    let Some(clause) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let mut parser = Parser { src: clause, pos: 0, env };
    let matched = parser.parse_or();
    parser.skip_ws();
    matched && parser.pos == clause.len()
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    env: &'a MenuWhenEnv,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        let bytes = self.src.as_bytes();
        while self.pos < bytes.len() && bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn consume_str(&mut self, token: &str) -> bool {
        self.skip_ws();
        if self.src[self.pos..].starts_with(token) {
            self.pos += token.len();
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> bool {
        let mut lhs = self.parse_and();
        while self.consume_str("||") {
            let rhs = self.parse_and();
            lhs = lhs || rhs;
        }
        lhs
    }

    fn parse_and(&mut self) -> bool {
        let mut lhs = self.parse_not();
        while self.consume_str("&&") {
            let rhs = self.parse_not();
            lhs = lhs && rhs;
        }
        lhs
    }

    fn parse_not(&mut self) -> bool {
        self.skip_ws();
        if self.src[self.pos..].starts_with('!') && !self.src[self.pos..].starts_with("!=") {
            self.pos += 1;
            return !self.parse_not();
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> bool {
        self.skip_ws();
        if self.consume_str("(") {
            let val = self.parse_or();
            let _ = self.consume_str(")");
            return val;
        }
        let ident = self.read_token();
        if ident.is_empty() {
            return false;
        }
        self.skip_ws();
        if self.consume_str("==") {
            let rhs = self.read_value();
            return self.compare_eq(ident, rhs);
        }
        if self.consume_str("!=") {
            let rhs = self.read_value();
            return !self.compare_eq(ident, rhs);
        }
        self.env.lookup_bool(ident)
    }

    fn compare_eq(&self, key: &str, rhs: &str) -> bool {
        if key == "scmRepositoryCount" {
            return rhs.parse() == Ok(self.env.scm_repository_count);
        }
        if key == "terminalGroupCount" {
            return rhs.parse() == Ok(self.env.terminal_group_count);
        }
        if key == "workspaceFolderCount" {
            return rhs.parse() == Ok(self.env.workspace_folder_count);
        }
        if let Some(actual) = self.env.lookup_str(key) {
            return actual == rhs;
        }
        match rhs {
            "true" => self.env.lookup_bool(key),
            "false" => !self.env.lookup_bool(key),
            _ => false,
        }
    }

    fn read_value(&mut self) -> &'a str {
        self.skip_ws();
        let bytes = self.src.as_bytes();
        if self.pos < bytes.len() && (bytes[self.pos] == b'\'' || bytes[self.pos] == b'"') {
            let quote = bytes[self.pos];
            self.pos += 1;
            let start = self.pos;
            while self.pos < bytes.len() && bytes[self.pos] != quote {
                self.pos += 1;
            }
            let val = &self.src[start..self.pos];
            if self.pos < bytes.len() {
                self.pos += 1;
            }
            return val;
        }
        self.read_token()
    }

    fn read_token(&mut self) -> &'a str {
        self.skip_ws();
        let start = self.pos;
        let bytes = self.src.as_bytes();
        while self.pos < bytes.len() {
            let b = bytes[self.pos];
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        &self.src[start..self.pos]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_context_is_nested_and_preserves_caller_focus_and_row() {
        let base = WhenContext::EDITOR_FOCUS;
        let default = MenuWhenEnv::from_when_context(base);
        let mut outer = default;
        outer.multiple_editor_groups = true;
        outer.editor_buffer = true;
        let scope = enter_menu_context(outer);
        {
            let _nested = enter_menu_context(default);
            assert!(!MenuWhenEnv::from_when_context(base).multiple_editor_groups);
        }
        let row = MenuWhenEnv::from_when_context(WhenContext::EXPLORER_FOCUS)
            .for_explorer(true, false, true);
        assert!(row.multiple_editor_groups && row.explorer_is_folder && row.explorer_selected_for_compare);
        assert!(!row.editor_text_focus);
        assert!(row.lookup_bool("explorerFocus"));
        drop(scope);
        assert_eq!(MenuWhenEnv::from_when_context(base), default);
    }

    #[test]
    fn evaluates_explorer_file_vs_folder_and_blocks_chat_keys() {
        let base = WhenContext::EXPLORER_FOCUS;
        let file_env = MenuWhenEnv::from_when_context(base).for_explorer(false, false, false);
        let folder_env = MenuWhenEnv::from_when_context(base).for_explorer(true, false, false);
        let root_env = MenuWhenEnv::from_when_context(base).for_explorer(true, true, false);

        assert!(!eval_menu_when(Some("explorerResourceIsFolder"), &file_env));
        assert!(eval_menu_when(Some("explorerResourceIsFolder"), &folder_env));
        assert!(eval_menu_when(Some("explorerResourceIsFolder"), &root_env));

        assert!(eval_menu_when(
            Some("!explorerResourceIsFolder && resourceSet && !listDoubleSelection"),
            &file_env
        ));
        assert!(!eval_menu_when(
            Some("!explorerResourceIsFolder && resourceSet && !listDoubleSelection"),
            &folder_env
        ));
        assert!(eval_menu_when(Some("!explorerResourceIsRoot"), &file_env));
        assert!(!eval_menu_when(Some("!explorerResourceIsRoot"), &root_env));

        // Chat / Copilot / internal debug keys must stay strictly false.
        assert!(!eval_menu_when(
            Some("re.enabled && !explorerResourceIsFolder && (resourceScheme == 'file' || resourceScheme == 'vscode-remote')"),
            &file_env
        ));
        assert!(!eval_menu_when(Some("randomOneOf"), &file_env));
        assert!(!eval_menu_when(Some("mcpGroupHeader"), &file_env));
        assert!(!eval_menu_when(Some("workbenchMode != 'agents' && re.enabled"), &file_env));
    }

    #[test]
    fn evaluates_parentheses_and_equality() {
        let env = MenuWhenEnv::from_when_context(WhenContext::EDITOR_FOCUS);
        assert!(eval_menu_when(
            Some("(resourceScheme == 'file' || resourceScheme == 'vscode-remote') && He.writable"),
            &env
        ));
        assert!(eval_menu_when(
            Some("config.workbench.editor.enablePreview == true"),
            &env
        ));
        assert!(!eval_menu_when(Some("resourceScheme != 'file'"), &env));
    }
}
