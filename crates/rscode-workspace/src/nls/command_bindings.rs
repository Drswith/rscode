//! Upstream `Code - OSS 1.151.1` `(module_path, nls_key)` bindings for default [`CommandRegistry`]
//! commands (`ADR-0007` Decision B / `DRS-337`).

use crate::commands::{CommandId, CommandRegistry};
use crate::nls::NlsKey;

const CAT_VIEW: NlsKey = NlsKey::new(
    "vs/workbench/browser/parts/titlebar/menubar.contribution",
    "mView",
    "View",
);
const CAT_FILE: NlsKey = NlsKey::new(
    "vs/workbench/contrib/files/browser/files.contribution",
    "filesConfigurationTitle",
    "File",
);
const CAT_EDIT: NlsKey = NlsKey::new(
    "vs/workbench/browser/parts/titlebar/menubar.contribution",
    "mEdit",
    "Edit",
);
const CAT_SELECTION: NlsKey = NlsKey::new(
    "vs/workbench/browser/parts/titlebar/menubar.contribution",
    "mSelection",
    "Selection",
);
const CAT_GO: NlsKey = NlsKey::new(
    "vs/workbench/browser/parts/titlebar/menubar.contribution",
    "mGoto",
    "Go",
);
const CAT_PREFERENCES: NlsKey = NlsKey::new(
    "vs/workbench/contrib/preferences/browser/preferences.contribution",
    "preferences",
    "Preferences",
);
const CAT_EDITOR: NlsKey = NlsKey::new(
    "vs/workbench/browser/parts/editor/contentPart",
    "contentPart",
    "Editor",
);
const CAT_SEARCH: NlsKey = NlsKey::new(
    "vs/workbench/contrib/search/browser/search.contribution",
    "search",
    "Search",
);
const CAT_TERMINAL: NlsKey = NlsKey::new(
    "vs/workbench/contrib/terminal/browser/terminal.contribution",
    "terminal",
    "Terminal",
);
const CAT_TASKS: NlsKey = NlsKey::new(
    "vs/workbench/contrib/tasks/browser/abstractTaskService",
    "tasks",
    "Tasks",
);
const CAT_DEBUG: NlsKey = NlsKey::new(
    "vs/workbench/contrib/debug/browser/debug.contribution",
    "debugCategory",
    "Debug",
);
const CAT_EXTENSIONS: NlsKey = NlsKey::new(
    "vs/workbench/contrib/extensions/browser/extensions.contribution",
    "extensions",
    "Extensions",
);
const CAT_WORKSPACES: NlsKey = NlsKey::new(
    "vs/workbench/browser/actions/workspaceActions",
    "workspaces",
    "Workspaces",
);
const CAT_SCM: NlsKey = NlsKey::new(
    "vs/workbench/contrib/scm/browser/activity",
    "status.scm",
    "Git",
);
const CAT_LOCAL_HISTORY: NlsKey = NlsKey::new(
    "vs/workbench/contrib/localHistory/browser/localHistoryCommands",
    "localHistory.category",
    "Local History",
);

const fn k(module: &'static str, key: &'static str, default_en: &'static str) -> Option<NlsKey> {
    Some(NlsKey::new(module, key, default_en))
}

const DEFAULT_COMMAND_NLS: &[(CommandId, Option<NlsKey>, Option<NlsKey>)] = &[
    (CommandId::SHOW_COMMANDS, Some(CAT_VIEW), k("vs/workbench/contrib/quickaccess/browser/commandsQuickAccess", "showTriggerActions", "Show All Commands")),
    (CommandId::QUICK_OPEN, Some(CAT_GO), k("vs/workbench/contrib/files/browser/fileActions.contribution", "miGotoFile", "Go to File...")),
    (CommandId::TOGGLE_SIDEBAR, Some(CAT_VIEW), k("vs/workbench/browser/actions/layoutActions", "toggleSidebar", "Toggle Primary Side Bar Visibility")),
    (CommandId::TOGGLE_AUXILIARY_BAR, Some(CAT_VIEW), k("vs/workbench/browser/parts/auxiliarybar/auxiliaryBarActions", "toggleSecondarySideBar", "Toggle Secondary Side Bar Visibility")),
    (CommandId::TOGGLE_PANEL, Some(CAT_VIEW), k("vs/workbench/browser/parts/panel/panelActions", "togglePanel", "Toggle Panel")),
    (CommandId::TOGGLE_TERMINAL, Some(CAT_VIEW), k("vs/workbench/contrib/terminal/browser/terminal.contribution", "terminal", "Toggle Terminal")),
    (CommandId::VIEW_EXPLORER, Some(CAT_VIEW), k("vs/workbench/contrib/files/browser/explorerViewlet", "explore", "Show Explorer")),
    (CommandId::VIEW_SEARCH, Some(CAT_VIEW), k("vs/workbench/contrib/search/browser/search.contribution", "search", "Show Search")),
    (CommandId::VIEW_SCM, Some(CAT_VIEW), k("vs/workbench/contrib/scm/browser/scm.contribution", "miViewSCM", "Show Source Control")),
    (CommandId::VIEW_DEBUG, Some(CAT_VIEW), k("vs/workbench/contrib/debug/browser/debug.contribution", "run and debug", "Show Run and Debug")),
    (CommandId::VIEW_EXTENSIONS, Some(CAT_VIEW), k("vs/workbench/contrib/extensions/browser/extensions.contribution", "extensions", "Show Extensions")),
    (CommandId::TOGGLE_OUTPUT, Some(CAT_VIEW), k("vs/workbench/contrib/output/browser/output.contribution", "miToggleOutput", "Toggle Output")),
    (CommandId::VIEW_PROBLEMS, Some(CAT_VIEW), k("vs/workbench/contrib/markers/browser/markers.contribution", "miMarker", "Show Problems")),
    (CommandId::SPLIT_EDITOR, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "splitEditorRight", "Split Editor Right")),
    (CommandId::SPLIT_EDITOR_DOWN, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "miSplitEditorDownWithoutMnemonic", "Split Editor Down")),
    (CommandId::KEEP_EDITOR, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "keepEditor", "Keep Editor")),
    (CommandId::PIN_EDITOR, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "pinEditor", "Pin Editor")),
    (CommandId::UNPIN_EDITOR, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "unpinEditor", "Unpin Editor")),
    (CommandId::CLOSE_ACTIVE_EDITOR, Some(CAT_VIEW), k("vs/workbench/contrib/files/browser/fileActions.contribution", "miCloseEditor", "Close Editor")),
    (CommandId::CLOSE_EDITOR_GROUP, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "closeEditorGroup", "Close Editor Group")),
    (CommandId::CLOSE_ALL_EDITORS, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "closeAllEditors", "Close All Editors")),
    (CommandId::CLOSE_ALL_GROUPS, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "closeAllGroups", "Close All Editor Groups")),
    (CommandId::CLOSE_OTHER_EDITORS, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editorActions", "closeOthers", "Close Other Editors")),
    (CommandId::CLOSE_SAVED_EDITORS, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "closeSavedEditors", "Close Saved Editors in Group")),
    (CommandId::CLOSE_EDITORS_TO_THE_RIGHT, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editor.contribution", "closeRightEditors", "Close Editors to the Right in Group")),
    (CommandId::JOIN_ALL_GROUPS, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editorActions", "joinAllGroups", "Join All Editor Groups")),
    (CommandId::MOVE_EDITOR_LEFT_GROUP, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editorActions", "moveEditorToLeftGroup", "Move Editor into Left Group")),
    (CommandId::MOVE_EDITOR_RIGHT_GROUP, Some(CAT_VIEW), k("vs/workbench/browser/parts/editor/editorActions", "moveEditorToRightGroup", "Move Editor into Right Group")),
    (CommandId::CUSTOMIZE_LAYOUT, Some(CAT_VIEW), k("vs/workbench/browser/actions/layoutActions", "customizeLayout", "Customize Layout...")),
    (CommandId::RESET_VIEW_LOCATIONS, Some(CAT_VIEW), k("vs/workbench/browser/actions/layoutActions", "resetViewLocations", "Reset View Locations")),
    (CommandId::CENTERED_LAYOUT, Some(CAT_VIEW), k("vs/workbench/browser/actions/layoutActions", "toggleCenteredLayout", "Toggle Centered Layout")),
    (CommandId::TOGGLE_ZEN_MODE, Some(CAT_VIEW), k("vs/workbench/browser/workbench.zenMode.contribution", "toggleZenMode", "Toggle Zen Mode")),
    (CommandId::TOGGLE_INLAY_HINTS, Some(CAT_VIEW), k("vs/editor/contrib/inlayHints/browser/inlayHintsActions", "toggleInlayHints", "Toggle Inlay Hints")),
    (CommandId::ADD_NEXT_FIND_MATCH, Some(CAT_SELECTION), k("vs/editor/contrib/multicursor/browser/multicursor", "miAddSelectionToNextFindMatch", "Add Selection To Next Find Match")),
    (CommandId::SELECT_ALL, Some(CAT_SELECTION), k("vs/editor/browser/editorExtensions", "selectAll", "Select All")),
    (CommandId::MOVE_LINES_UP, Some(CAT_EDITOR), k("vs/editor/contrib/linesOperations/browser/linesOperations", "lines.moveUp", "Move Line Up")),
    (CommandId::MOVE_LINES_DOWN, Some(CAT_EDITOR), k("vs/editor/contrib/linesOperations/browser/linesOperations", "lines.moveDown", "Move Line Down")),
    (CommandId::COMMENT_LINE, Some(CAT_EDITOR), k("vs/editor/contrib/comment/browser/comment", "miToggleLineComment", "Toggle Line Comment")),
    (CommandId::GOTO_LINE, Some(CAT_GO), k("vs/workbench/contrib/quickaccess/browser/quickAccess.contribution", "miGotoLine", "Go to Line/Column...")),
    (CommandId::OPEN_SETTINGS, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "openSettings2", "Open Settings")),
    (CommandId::OPEN_SETTINGS_JSON, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "openUserSettingsJson", "Open User Settings (JSON)")),
    (CommandId::OPEN_WORKSPACE_SETTINGS_JSON, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "openWorkspaceSettings", "Open Workspace Settings (JSON)")),
    (CommandId::CONFIGURE_LOCALE, Some(CAT_PREFERENCES), k("vs/workbench/contrib/localization/common/localizationsActions", "configureLocale", "Configure Display Language")),
    (CommandId::LOCAL_HISTORY_FIND_ENTRY, Some(CAT_LOCAL_HISTORY), k("vs/workbench/contrib/localHistory/browser/localHistoryCommands", "localHistory.restoreViaPicker", "Find Entry to Restore")),
    (CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "importFromExternalEditor", "Import from VS Code, Cursor or VSCodium…")),
    (CommandId::OPEN_GLOBAL_KEYBINDINGS, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "openGlobalKeybindings", "Open Keyboard Shortcuts")),
    (CommandId::OPEN_KEYBINDINGS_JSON, Some(CAT_PREFERENCES), k("vs/workbench/contrib/preferences/browser/preferences.contribution", "openGlobalKeybindingsFile", "Open Keyboard Shortcuts (JSON)")),
    (CommandId::SELECT_THEME, Some(CAT_PREFERENCES), k("vs/workbench/contrib/themes/browser/themes.contribution", "selectTheme.label", "Color Theme")),
    (CommandId::SAVE, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions.contribution", "miSave", "Save")),
    (CommandId::EXPLORER_NEW_FILE, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions", "newFile", "New File...")),
    (CommandId::EXPLORER_NEW_FOLDER, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions", "newFolder", "New Folder...")),
    (CommandId::RENAME_FILE, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions", "rename", "Rename")),
    (CommandId::MOVE_FILE_TO_TRASH, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions", "deleteButtonLabelTrash", "Move to Trash")),
    (CommandId::COPY_RELATIVE_FILE_PATH, Some(CAT_FILE), k("vs/workbench/contrib/files/browser/fileActions.contribution", "copyRelativePath", "Copy Relative Path")),
    (CommandId::UNDO, Some(CAT_EDIT), k("vs/editor/browser/editorExtensions", "undo", "Undo")),
    (CommandId::REDO, Some(CAT_EDIT), k("vs/editor/browser/editorExtensions", "redo", "Redo")),
    (CommandId::FIND_IN_FILE, Some(CAT_EDITOR), k("vs/editor/contrib/find/browser/findController", "miFind", "Find")),
    (CommandId::REPLACE_IN_FILE, Some(CAT_EDIT), k("vs/editor/contrib/find/browser/findController", "miReplace", "Replace")),
    (CommandId::FIND_NEXT, Some(CAT_EDITOR), k("vs/editor/contrib/find/browser/findController", "findNextMatchAction", "Find Next")),
    (CommandId::FIND_PREV, Some(CAT_EDITOR), k("vs/editor/contrib/find/browser/findController", "findPreviousMatchAction", "Find Previous")),
    (CommandId::REPLACE_IN_FILES, Some(CAT_SEARCH), k("vs/workbench/contrib/search/browser/searchActionsNav", "replaceInFiles", "Replace in Files")),
    (CommandId::REVEAL_DEFINITION, Some(CAT_GO), k("vs/editor/contrib/gotoSymbol/browser/goToCommands", "miGotoDefinition", "Go to Definition")),
    (CommandId::FIND_REFERENCES, Some(CAT_GO), k("vs/editor/contrib/gotoSymbol/browser/goToCommands", "goToReferences.label", "Go to References")),
    (CommandId::RENAME_SYMBOL, Some(CAT_EDITOR), k("vs/editor/contrib/rename/browser/rename", "rename.label", "Rename Symbol")),
    (CommandId::SHOW_HOVER, Some(CAT_EDITOR), k("vs/editor/contrib/hover/browser/hoverActions", "showOrFocusHover", "Show Hover")),
    (CommandId::FORMAT_DOCUMENT, Some(CAT_EDITOR), k("vs/workbench/contrib/format/browser/formatActionsNone", "formatDocument.label.multiple", "Format Document")),
    (CommandId::NAVIGATE_BACK, Some(CAT_GO), k("vs/workbench/browser/parts/editor/editorActions", "miBack", "Back")),
    (CommandId::NAVIGATE_FORWARD, Some(CAT_GO), k("vs/workbench/browser/parts/editor/editorActions", "miForward", "Forward")),
    (CommandId::GOTO_WORKSPACE_SYMBOL, Some(CAT_GO), k("vs/workbench/contrib/search/browser/searchActionsSymbol", "miGotoSymbolInWorkspace", "Go to Symbol in Workspace...")),
    (CommandId::TERMINAL_NEW, Some(CAT_TERMINAL), k("vs/workbench/contrib/terminal/browser/terminalMenus", "miNewTerminal", "Create New Terminal")),
    (CommandId::TERMINAL_SPLIT, Some(CAT_TERMINAL), k("vs/workbench/contrib/terminal/browser/terminalMenus", "miSplitTerminal", "Split Terminal")),
    (CommandId::TERMINAL_CLEAR, Some(CAT_TERMINAL), k("vs/workbench/contrib/terminal/browser/terminalActions", "workbench.action.terminal.clear", "Clear")),
    (CommandId::TERMINAL_KILL, Some(CAT_TERMINAL), k("vs/workbench/contrib/terminal/browser/terminalActions", "workbench.action.terminal.kill", "Kill the Active Terminal Instance")),
    (CommandId::RUN_TASK, Some(CAT_TASKS), k("vs/workbench/contrib/tasks/browser/task.contribution", "miRunTask", "Run Task")),
    (CommandId::RUN_BUILD_TASK, Some(CAT_TASKS), k("vs/workbench/contrib/tasks/browser/task.contribution", "BuildAction.label", "Run Build Task")),
    (CommandId::DEBUG_START_CONTINUE, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debug.contribution", "miStartDebugging", "Start Debugging")),
    (CommandId::DEBUG_STOP, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debug.contribution", "miStopDebugging", "Stop")),
    (CommandId::DEBUG_STEP_OVER, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debug.contribution", "miStepOver", "Step Over")),
    (CommandId::DEBUG_STEP_INTO, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debug.contribution", "miStepInto", "Step Into")),
    (CommandId::DEBUG_STEP_OUT, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debug.contribution", "miStepOut", "Step Out")),
    (CommandId::TOGGLE_BREAKPOINT, Some(CAT_DEBUG), k("vs/workbench/contrib/debug/browser/debugEditorActions", "miToggleBreakpoint", "Toggle Breakpoint")),
    (CommandId::DIFF_NEXT_CHANGE, None, k("vs/workbench/browser/parts/editor/diffEditorCommands", "compare.nextChange", "Go to Next Change")),
    (CommandId::DIFF_PREV_CHANGE, None, k("vs/workbench/browser/parts/editor/diffEditorCommands", "compare.previousChange", "Go to Previous Change")),
    (CommandId::DIFF_TOGGLE_INLINE, None, k("vs/editor/browser/widget/diffEditor/commands", "toggleUseInlineViewWhenSpaceIsLimited", "Toggle Inline View")),
    (CommandId::ADD_ROOT_FOLDER, Some(CAT_FILE), k("vs/workbench/browser/actions/workspaceActions", "miAddFolderToWorkspace", "Add Folder to Workspace...")),
    (CommandId::REMOVE_ROOT_FOLDER, Some(CAT_WORKSPACES), k("vs/workbench/browser/actions/workspaceActions", "globalRemoveFolderFromWorkspace", "Remove Folder from Workspace")),
    (CommandId::OPEN_WORKSPACE, Some(CAT_FILE), k("vs/workbench/browser/actions/workspaceActions", "openWorkspaceAction", "Open Workspace from File...")),
    (CommandId::SAVE_WORKSPACE_AS, Some(CAT_FILE), k("vs/workbench/browser/actions/workspaceActions", "saveWorkspaceAsAction", "Save Workspace As...")),
    (CommandId::OPEN_WORKSPACE_CONFIG_FILE, Some(CAT_WORKSPACES), k("vs/workbench/browser/actions/workspaceActions", "openWorkspaceConfigFile", "Open Workspace Configuration File")),
    (CommandId::GIT_COMMIT, Some(CAT_SCM), k("vs/workbench/contrib/scm/browser/scm.contribution", "commit", "Commit")),
    (CommandId::GIT_STAGE_ALL, Some(CAT_SCM), k("vs/workbench/contrib/scm/browser/scm.contribution", "stageAll", "Stage All Changes")),
    (CommandId::GIT_UNSTAGE_ALL, Some(CAT_SCM), k("vs/workbench/contrib/scm/browser/scm.contribution", "unstageAll", "Unstage All Changes")),
    (CommandId::GIT_REFRESH, Some(CAT_SCM), k("vs/workbench/contrib/scm/browser/scmHistoryViewPane", "refreshGraph", "Refresh")),
    (CommandId::INSTALL_FROM_VSIX, Some(CAT_EXTENSIONS), k("vs/workbench/contrib/extensions/browser/extensions.contribution", "InstallFromVSIX", "Install from VSIX...")),
    (CommandId::TRIGGER_SUGGEST, Some(CAT_EDITOR), k("vs/editor/contrib/suggest/browser/suggestController", "suggest.trigger.label", "Trigger Suggest")),
    (CommandId::QUICK_FIX, Some(CAT_EDITOR), k("vs/editor/contrib/codeAction/browser/codeActionCommands", "quickfix.trigger.label", "Quick Fix...")),
];

/// Registers default upstream `(category, title)` NLS bindings onto `registry`.
pub(crate) fn install_default_command_nls_bindings(registry: &mut CommandRegistry) {
    for &(id, cat, title) in DEFAULT_COMMAND_NLS {
        registry.bind_nls(id, cat, title);
    }
}
