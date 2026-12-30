//! Verified upstream `Code - OSS 1.151.1` `(module_path, nls_key)` descriptors for all workbench
//! UI zones (`ADR-0007` Decision B / `DRS-337`).
//!
//! All steady-frame `ui()` renders borrow `&str` via [`crate::WorkbenchApp::tr`], ensuring zero
//! heap allocations in both `en` and localized sessions.

use rscode_workspace::nls::NlsKey;

// ---------------------------------------------------------------------------
// Top-level 8 Menubar menus (`vs/workbench/browser/parts/titlebar/menubar.contribution`)
// ---------------------------------------------------------------------------

/// `File` top-level menu.
pub const MENU_FILE: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mFile", "File");
/// `Edit` top-level menu.
pub const MENU_EDIT: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mEdit", "Edit");
/// `Selection` top-level menu.
pub const MENU_SELECTION: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mSelection", "Selection");
/// `View` top-level menu.
pub const MENU_VIEW: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mView", "View");
/// `Go` top-level menu.
pub const MENU_GO: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mGoto", "Go");
/// `Run` top-level menu.
pub const MENU_RUN: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "run", "Run");
/// `Terminal` top-level menu.
pub const MENU_TERMINAL: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mTerminal", "Terminal");
/// `Help` top-level menu.
pub const MENU_HELP: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/menubar.contribution", "mHelp", "Help");

// ---------------------------------------------------------------------------
// Menubar items & submenus
// ---------------------------------------------------------------------------

/// `New File...`
pub const MI_NEW_FILE: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions", "newFile", "New File...");
/// `New Folder...`
pub const MI_NEW_FOLDER: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions", "newFolder", "New Folder...");
/// `Open File`
pub const MI_OPEN_FILE: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "miOpen", "Open File");
/// `Open Workspace from File...`
pub const MI_OPEN_WORKSPACE: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "openWorkspaceAction", "Open Workspace from File...");
/// `Open Recent`
pub const MI_OPEN_RECENT: NlsKey = NlsKey::new("vs/workbench/browser/actions/windowActions", "miOpenRecent", "Open Recent");
/// `No Recent Workspaces`
pub const MI_NO_RECENT: NlsKey = NlsKey::new("vs/workbench/contrib/welcomeGettingStarted/browser/gettingStarted", "noRecents", "No Recent Workspaces");
/// `Add Folder to Workspace...`
pub const MI_ADD_FOLDER: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "miAddFolderToWorkspace", "Add Folder to Workspace...");
/// `Remove Folder from Workspace`
pub const MI_REMOVE_FOLDER: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "globalRemoveFolderFromWorkspace", "Remove Folder from Workspace");
/// `Save Workspace As...`
pub const MI_SAVE_WORKSPACE_AS: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "saveWorkspaceAsAction", "Save Workspace As...");
/// `Open Workspace Configuration File`
pub const MI_OPEN_WORKSPACE_CONFIG: NlsKey = NlsKey::new("vs/workbench/browser/actions/workspaceActions", "openWorkspaceConfigFile", "Open Workspace Configuration File");
/// `Save`
pub const MI_SAVE: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "miSave", "Save");
/// `Auto Save`
pub const MI_AUTO_SAVE: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "miAutoSave", "Auto Save");
/// `Preferences`
pub const MI_PREFERENCES: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "miPreferences", "Preferences");
/// `Settings`
pub const MI_SETTINGS: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/preferences.contribution", "miOpenSettings", "Settings");
/// `Open User Settings (JSON)`
pub const MI_SETTINGS_JSON: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/preferences.contribution", "openUserSettingsJson", "Open User Settings (JSON)");
/// `Open Workspace Settings (JSON)`
pub const MI_WORKSPACE_SETTINGS_JSON: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/preferences.contribution", "openWorkspaceSettings", "Open Workspace Settings (JSON)");
/// `Keyboard Shortcuts`
pub const MI_KEYBINDINGS: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/preferences.contribution", "openGlobalKeybindings", "Keyboard Shortcuts");
/// `Open Keyboard Shortcuts (JSON)`
pub const MI_KEYBINDINGS_JSON: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/preferences.contribution", "openGlobalKeybindingsFile", "Open Keyboard Shortcuts (JSON)");
/// `Color Theme`
pub const MI_COLOR_THEME: NlsKey = NlsKey::new("vs/workbench/contrib/themes/browser/themes.contribution", "selectTheme.label", "Color Theme");
/// `File Icon Theme`
pub const MI_ICON_THEME: NlsKey = NlsKey::new("vs/workbench/contrib/themes/browser/themes.contribution", "selectIconTheme.label", "File Icon Theme");
/// `Configure Display Language`
pub const MI_CONFIGURE_LOCALE: NlsKey = NlsKey::new("vs/workbench/contrib/localization/common/localizationsActions", "configureLocale", "Configure Display Language");
/// `Close Editor`
pub const MI_CLOSE_EDITOR: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "miCloseEditor", "Close Editor");

/// `Undo`
pub const MI_UNDO: NlsKey = NlsKey::new("vs/editor/browser/editorExtensions", "miUndo", "Undo");
/// `Redo`
pub const MI_REDO: NlsKey = NlsKey::new("vs/editor/browser/editorExtensions", "miRedo", "Redo");
/// `Cut`
pub const MI_CUT: NlsKey = NlsKey::new("vs/editor/contrib/clipboard/browser/clipboard", "miCut", "Cut");
/// `Copy`
pub const MI_COPY: NlsKey = NlsKey::new("vs/editor/contrib/clipboard/browser/clipboard", "miCopy", "Copy");
/// `Paste`
pub const MI_PASTE: NlsKey = NlsKey::new("vs/editor/contrib/clipboard/browser/clipboard", "miPaste", "Paste");
/// `Find`
pub const MI_FIND: NlsKey = NlsKey::new("vs/editor/contrib/find/browser/findController", "miFind", "Find");
/// `Replace`
pub const MI_REPLACE: NlsKey = NlsKey::new("vs/editor/contrib/find/browser/findController", "miReplace", "Replace");
/// `Find in Files`
pub const MI_FIND_IN_FILES: NlsKey = NlsKey::new("vs/workbench/contrib/search/browser/searchActionsFind", "miFindInFiles", "Find in Files");
/// `Replace in Files`
pub const MI_REPLACE_IN_FILES: NlsKey = NlsKey::new("vs/workbench/contrib/search/browser/searchActionsNav", "replaceInFiles", "Replace in Files");
/// `Toggle Line Comment`
pub const MI_COMMENT_LINE: NlsKey = NlsKey::new("vs/editor/contrib/comment/browser/comment", "miToggleLineComment", "Toggle Line Comment");

/// `Select All`
pub const MI_SELECT_ALL: NlsKey = NlsKey::new("vs/editor/browser/editorExtensions", "miSelectAll", "Select All");
/// `Move Line Up`
pub const MI_MOVE_LINE_UP: NlsKey = NlsKey::new("vs/editor/contrib/linesOperations/browser/linesOperations", "miMoveLinesUp", "Move Line Up");
/// `Move Line Down`
pub const MI_MOVE_LINE_DOWN: NlsKey = NlsKey::new("vs/editor/contrib/linesOperations/browser/linesOperations", "miMoveLinesDown", "Move Line Down");
/// `Add Next Occurrence`
pub const MI_ADD_NEXT_MATCH: NlsKey = NlsKey::new("vs/editor/contrib/multicursor/browser/multicursor", "miAddSelectionToNextFindMatch", "Add Next Occurrence");

/// `Command Palette...`
pub const MI_COMMAND_PALETTE: NlsKey = NlsKey::new("vs/workbench/contrib/quickaccess/browser/quickAccess.contribution", "miCommandPalette", "Command Palette...");
/// `Appearance`
pub const MI_APPEARANCE: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "miAppearance", "Appearance");
/// `Editor Layout`
pub const MI_EDITOR_LAYOUT: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "miEditorLayout", "Editor Layout");
/// `Zen Mode`
pub const MI_ZEN_MODE: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "zenMode", "Zen Mode");
/// `Centered Layout`
pub const MI_CENTERED_LAYOUT: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "miToggleCenteredLayout", "Centered Layout");
/// `Menu Bar`
pub const MI_MENU_BAR: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "miMenuBar", "Menu Bar");
/// `Classic`
pub const MI_MENUBAR_CLASSIC: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "menuBarClassic", "Classic");
/// `Compact`
pub const MI_MENUBAR_COMPACT: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "layoutDensityCompact", "Compact");
/// `Toggle`
pub const MI_MENUBAR_TOGGLE: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "menuBarToggle", "Toggle");
/// `Hidden`
pub const MI_MENUBAR_HIDDEN: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "menuBarHidden", "Hidden");
/// `Primary Side Bar`
pub const MI_PRIMARY_SIDE_BAR: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "sideBar", "Primary Side Bar");
/// `Secondary Side Bar`
pub const MI_SECONDARY_SIDE_BAR: NlsKey = NlsKey::new("vs/workbench/browser/parts/auxiliarybar/auxiliaryBarActions", "toggleSecondarySideBar", "Secondary Side Bar");
/// `Status Bar`
pub const MI_STATUS_BAR: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "miStatusbar", "Status Bar");
/// `Panel`
pub const MI_PANEL: NlsKey = NlsKey::new("vs/workbench/browser/parts/panel/panelActions", "miTogglePanelMnemonic", "Panel");
/// `Customize Layout...`
pub const MI_CUSTOMIZE_LAYOUT: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "customizeLayout", "Customize Layout...");
/// `Split Down`
pub const MI_SPLIT_DOWN: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "miSplitEditorDown", "Split Down");
/// `Split Right`
pub const MI_SPLIT_RIGHT: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "miSplitEditorRight", "Split Right");
/// `Join All Groups`
pub const MI_JOIN_ALL_GROUPS: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "joinAllGroups", "Join All Groups");
/// `Close Editor Group`
pub const MI_CLOSE_EDITOR_GROUP: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "closeEditorGroup", "Close Editor Group");
/// `Move Editor into Left Group`
pub const MI_MOVE_LEFT_GROUP: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "moveEditorToLeftGroup", "Move Editor into Left Group");
/// `Move Editor into Right Group`
pub const MI_MOVE_RIGHT_GROUP: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "moveEditorToRightGroup", "Move Editor into Right Group");
/// `Word Wrap`
pub const MI_WORD_WRAP: NlsKey = NlsKey::new("vs/workbench/contrib/codeEditor/browser/toggleWordWrap", "toggle.wordwrap", "Word Wrap");

/// `Back`
pub const MI_BACK: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "miBack", "Back");
/// `Forward`
pub const MI_FORWARD: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "miForward", "Forward");
/// `Go to File...`
pub const MI_GOTO_FILE: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "miGotoFile", "Go to File...");
/// `Go to Symbol in Workspace...`
pub const MI_GOTO_WORKSPACE_SYMBOL: NlsKey = NlsKey::new("vs/workbench/contrib/search/browser/searchActionsSymbol", "miGotoSymbolInWorkspace", "Go to Symbol in Workspace...");
/// `Go to Symbol in Editor...`
pub const MI_GOTO_EDITOR_SYMBOL: NlsKey = NlsKey::new("vs/workbench/contrib/codeEditor/browser/quickaccess/gotoSymbolQuickAccess", "gotoSymbol", "Go to Symbol in Editor...");
/// `Go to Definition`
pub const MI_GOTO_DEFINITION: NlsKey = NlsKey::new("vs/editor/contrib/gotoSymbol/browser/goToCommands", "miGotoDefinition", "Go to Definition");
/// `Go to References`
pub const MI_GOTO_REFERENCES: NlsKey = NlsKey::new("vs/editor/contrib/gotoSymbol/browser/goToCommands", "goToReferences.label", "Find All References");
/// `Go to Line/Column...`
pub const MI_GOTO_LINE: NlsKey = NlsKey::new("vs/workbench/contrib/quickaccess/browser/quickAccess.contribution", "miGotoLine", "Go to Line/Column...");

/// `Start Debugging`
pub const MI_START_DEBUG: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "miStartDebugging", "Start Debugging");
/// `Stop Debugging`
pub const MI_STOP_DEBUG: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "miStopDebugging", "Stop Debugging");
/// `Step Over`
pub const MI_STEP_OVER: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "miStepOver", "Step Over");
/// `Step Into`
pub const MI_STEP_INTO: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "miStepInto", "Step Into");
/// `Step Out`
pub const MI_STEP_OUT: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "miStepOut", "Step Out");
/// `Toggle Breakpoint`
pub const MI_TOGGLE_BREAKPOINT: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debugEditorActions", "miToggleBreakpoint", "Toggle Breakpoint");

/// `New Terminal`
pub const MI_NEW_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/browser/terminalMenus", "miNewTerminal", "New Terminal");
/// `Split Terminal`
pub const MI_SPLIT_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/browser/terminalMenus", "miSplitTerminal", "Split Terminal");
/// `Run Task...`
pub const MI_RUN_TASK: NlsKey = NlsKey::new("vs/workbench/contrib/tasks/browser/task.contribution", "miRunTask", "Run Task...");
/// `Run Build Task...`
pub const MI_RUN_BUILD_TASK: NlsKey = NlsKey::new("vs/workbench/contrib/tasks/browser/task.contribution", "miBuildTask", "Run Build Task...");
/// `Clear`
pub const MI_CLEAR_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/browser/terminalActions", "workbench.action.terminal.clear", "Clear");
/// `Kill Active Terminal`
pub const MI_KILL_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/browser/terminalActions", "workbench.action.terminal.kill", "Kill Active Terminal");

/// `Show All Commands`
pub const MI_SHOW_ALL_COMMANDS: NlsKey = NlsKey::new("vs/workbench/contrib/quickaccess/browser/commandsQuickAccess", "showTriggerActions", "Show All Commands");
/// `Keyboard Shortcuts Reference`
pub const MI_KEYBINDINGS_REF: NlsKey = NlsKey::new("vs/workbench/browser/actions/helpActions", "miKeyboardShortcuts", "Keyboard Shortcuts Reference");
/// `About`
pub const MI_ABOUT: NlsKey = NlsKey::new("vs/workbench/browser/actions/windowActions", "miAbout", "About");

// macOS App / Window menus (`vs/platform/menubar/electron-main/menubar`)
/// `Window`
pub const MAC_WINDOW: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mWindow", "Window");
/// `Services`
pub const MAC_SERVICES: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mServices", "Services");
/// `Minimize`
pub const MAC_MINIMIZE: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mMinimize", "Minimize");
/// `Zoom`
pub const MAC_ZOOM: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mZoom", "Zoom");
/// `Bring All to Front`
pub const MAC_BRING_TO_FRONT: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mBringToFront", "Bring All to Front");
/// `Hide Others`
pub const MAC_HIDE_OTHERS: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mHideOthers", "Hide Others");
/// `Show All`
pub const MAC_SHOW_ALL: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mShowAll", "Show All");
/// `About {0}` (macOS App Menu)
pub const MAC_ABOUT: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mAbout", "About {0}");
/// `Hide {0}` (macOS App Menu)
pub const MAC_HIDE: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "mHide", "Hide {0}");
/// `Quit {0}` (macOS App Menu)
pub const MAC_QUIT: NlsKey = NlsKey::new("vs/platform/menubar/electron-main/menubar", "miQuit", "Quit {0}");

// Context menus (`menus/builders.rs`)
/// `Close`
pub const CTX_CLOSE: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "close", "Close");
/// `Close Others`
pub const CTX_CLOSE_OTHERS: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorActions", "closeOthers", "Close Others");
/// `Close to the Right`
pub const CTX_CLOSE_RIGHT: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "closeRightEditors", "Close to the Right");
/// `Close Saved`
pub const CTX_CLOSE_SAVED: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "closeSavedEditors", "Close Saved");
/// `Copy Message`
pub const CTX_COPY_MESSAGE: NlsKey = NlsKey::new("vs/workbench/contrib/markers/browser/markers.contribution", "copyMessage", "Copy Message");
/// `Reveal in File Manager`
pub const CTX_REVEAL_IN_OS: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "revealFileInOS", "Reveal in File Manager");
/// `Open in Integrated Terminal`
pub const CTX_OPEN_IN_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/scm/browser/scm.contribution", "open in integrated terminal", "Open in Integrated Terminal");
/// `Previous Change`
pub const CTX_PREV_CHANGE: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "navigate.prev.label", "Previous Change");
/// `Next Change`
pub const CTX_NEXT_CHANGE: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editor.contribution", "navigate.next.label", "Next Change");
/// `Toggle Inline View`
pub const CTX_TOGGLE_INLINE: NlsKey = NlsKey::new("vs/editor/browser/widget/diffEditor/commands", "toggleUseInlineViewWhenSpaceIsLimited", "Toggle Inline View");
/// `Quick Fix...`
pub const CTX_QUICK_FIX: NlsKey = NlsKey::new("vs/editor/contrib/codeAction/browser/codeActionCommands", "quickfix.trigger.label", "Quick Fix...");
/// `Format Document`
pub const CTX_FORMAT_DOC: NlsKey = NlsKey::new("vs/workbench/contrib/format/browser/formatActionsNone", "formatDocument.label.multiple", "Format Document");
/// `Rename Symbol`
pub const CTX_RENAME_SYMBOL: NlsKey = NlsKey::new("vs/editor/contrib/rename/browser/rename", "rename.label", "Rename Symbol");
/// `Split Terminal` (context menu)
pub const CTX_SPLIT_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/common/terminalStrings", "splitTerminal", "Split Terminal");
/// `Kill Terminal` (context menu)
pub const CTX_KILL_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/common/terminalStrings", "killTerminal", "Kill Terminal");

// Quick Access `?` Help descriptions
/// `Show and Run Commands`
pub const QA_COMMANDS: NlsKey = NlsKey::new("vs/workbench/contrib/quickaccess/browser/quickAccess.contribution", "commandsQuickAccess", "Show and Run Commands");
/// `Go to Symbol by Category`
pub const QA_SYMBOL_BY_CAT: NlsKey = NlsKey::new("vs/workbench/contrib/codeEditor/browser/quickaccess/gotoSymbolQuickAccess", "gotoSymbolByCategoryQuickAccess", "Go to Symbol by Category (live Peek Scroll)");
/// `Open View`
pub const QA_OPEN_VIEW: NlsKey = NlsKey::new("vs/workbench/contrib/quickaccess/browser/quickAccess.contribution", "viewQuickAccess", "Open View");
/// `Switch to or Create Terminal`
pub const QA_TERMINALS: NlsKey = NlsKey::new("vs/workbench/contrib/terminalContrib/quickAccess/browser/terminal.quickAccess.contribution", "tasksQuickAccessHelp", "Switch to or Create Terminal");

// ---------------------------------------------------------------------------
// Activity Bar & Side Bar View Headers
// ---------------------------------------------------------------------------

/// `Explorer`
pub const VIEW_EXPLORER: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/explorerViewlet", "explore", "Explorer");
/// `Search`
pub const VIEW_SEARCH: NlsKey = NlsKey::new("vs/workbench/contrib/search/browser/search.contribution", "search", "Search");
/// `Source Control`
pub const VIEW_SCM: NlsKey = NlsKey::new("vs/workbench/contrib/scm/browser/activity", "status.scm", "Source Control");
/// `Run and Debug`
pub const VIEW_DEBUG: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "run and debug", "Run and Debug");
/// `Extensions`
pub const VIEW_EXTENSIONS: NlsKey = NlsKey::new("vs/workbench/contrib/extensions/browser/extensions.contribution", "extensions", "Extensions");
/// `Manage`
pub const ACTIVITY_MANAGE: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/titlebarActions", "manage", "Manage");
/// `Command Center` (Title Bar context menu)
pub const TITLE_COMMAND_CENTER: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/titlebarPart", "commandCenter", "Command Center");
/// `Layout Controls` (Title Bar context menu)
pub const TITLE_LAYOUT_CONTROLS: NlsKey = NlsKey::new("vs/workbench/browser/parts/titlebar/titlebarPart", "layoutControls", "Layout Controls");

// Explorer PaneView accordion
/// `Open Editors`
pub const EXPLORER_OPEN_EDITORS: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/views/openEditorsView", "openEditors", "Open Editors");
/// `Outline`
pub const EXPLORER_OUTLINE: NlsKey = NlsKey::new("vs/workbench/contrib/outline/browser/outline.contribution", "name", "Outline");
/// `Timeline`
pub const EXPLORER_TIMELINE: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "timeline", "Timeline");
/// `Rename...`
pub const EXPLORER_RENAME: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions", "rename", "Rename...");
/// `Copy Relative Path`
pub const EXPLORER_COPY_REL_PATH: NlsKey = NlsKey::new("vs/workbench/contrib/files/browser/fileActions.contribution", "copyRelativePath", "Copy Relative Path");

// Run & Debug panes
/// Run view in the simple debug layout.
pub const DEBUG_RUN: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/welcomeView", "run", "Run");
/// `Variables`
pub const DEBUG_VARIABLES: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "variables", "Variables");
/// `Watch`
pub const DEBUG_WATCH: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "watch", "Watch");
/// `Call Stack`
pub const DEBUG_CALL_STACK: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "callStack", "Call Stack");
/// `Breakpoints`
pub const DEBUG_BREAKPOINTS: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "breakpoints", "Breakpoints");

// Bottom Panel tabs
/// `Problems`
pub const PANEL_PROBLEMS: NlsKey = NlsKey::new("vs/workbench/contrib/markers/browser/markers.contribution", "miMarker", "Problems");
/// `Output`
pub const PANEL_OUTPUT: NlsKey = NlsKey::new("vs/workbench/contrib/output/browser/output.contribution", "output", "Output");
/// `Debug Console`
pub const PANEL_DEBUG_CONSOLE: NlsKey = NlsKey::new("vs/workbench/contrib/debug/browser/debug.contribution", "debugPanel", "Debug Console");
/// `Terminal`
pub const PANEL_TERMINAL: NlsKey = NlsKey::new("vs/workbench/contrib/terminal/browser/terminal.contribution", "terminal", "Terminal");

// ---------------------------------------------------------------------------
// Settings Editor categories & labels
// ---------------------------------------------------------------------------

/// `Commonly Used`
pub const SETTINGS_COMMONLY_USED: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "commonlyUsed", "Commonly Used");
/// `Text Editor`
pub const SETTINGS_TEXT_EDITOR: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "textEditor", "Text Editor");
/// `Workbench`
pub const SETTINGS_WORKBENCH: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "workbench", "Workbench");
/// `Window`
pub const SETTINGS_WINDOW: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "window", "Window");
/// `Features`
pub const SETTINGS_FEATURES: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "features", "Features");
/// `Application`
pub const SETTINGS_APPLICATION: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "application", "Application");
/// `Security`
pub const SETTINGS_SECURITY: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsLayout", "security", "Security");
/// `Extensions`
pub const SETTINGS_EXTENSIONS: NlsKey = NlsKey::new("vs/workbench/contrib/extensions/browser/extensions.contribution", "extensions", "Extensions");
/// `Search settings`
pub const SETTINGS_SEARCH_PLACEHOLDER: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/settingsEditor2", "SearchSettings.AriaLabel", "Search settings");

// ---------------------------------------------------------------------------
// Keybindings Editor headers & placeholders
// ---------------------------------------------------------------------------

/// `Command`
pub const KB_COL_COMMAND: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "command", "Command");
/// `Keybinding`
pub const KB_COL_KEYBINDING: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "keybinding", "Keybinding");
/// `When`
pub const KB_COL_WHEN: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "when", "When");
/// `Source`
pub const KB_COL_SOURCE: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "source", "Source");
/// `Type to search in keybindings`
pub const KB_SEARCH_PLACEHOLDER: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "SearchKeybindings.FullTextSearchPlaceholder", "Type to search in keybindings");
/// `Recording Keys. Press Escape to exit`
pub const KB_RECORD_PLACEHOLDER: NlsKey = NlsKey::new("vs/workbench/contrib/preferences/browser/keybindingsEditor", "SearchKeybindings.KeybindingsSearchPlaceholder", "Recording Keys. Press Escape to exit");

// ---------------------------------------------------------------------------
// Notifications Center & Toasts
// ---------------------------------------------------------------------------

/// `Notifications`
pub const NOTIF_TITLE: NlsKey = NlsKey::new("vs/workbench/browser/parts/notifications/notificationsCenter", "notifications", "Notifications");
/// `No New Notifications`
pub const NOTIF_EMPTY: NlsKey = NlsKey::new("vs/workbench/browser/parts/notifications/notificationsCenter", "notificationsEmpty", "No New Notifications");
/// `Clear All Notifications`
pub const NOTIF_CLEAR_ALL: NlsKey = NlsKey::new("vs/workbench/browser/parts/notifications/notificationsCommands", "clearAllNotifications", "Clear All Notifications");
/// `Enable Do Not Disturb Mode`
pub const NOTIF_DND_ON: NlsKey = NlsKey::new("vs/workbench/browser/parts/notifications/notificationsCenter", "turnOnNotifications", "Enable Do Not Disturb Mode");
/// `Disable Do Not Disturb Mode`
pub const NOTIF_DND_OFF: NlsKey = NlsKey::new("vs/workbench/browser/parts/notifications/notificationsCenter", "turnOffNotifications", "Disable Do Not Disturb Mode");

// ---------------------------------------------------------------------------
// Status Bar tooltips
// ---------------------------------------------------------------------------

/// `Editor Indentation`
pub const SB_INDENTATION: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorStatus", "status.editor.indentation", "Select Indentation");
/// `Editor Encoding`
pub const SB_ENCODING: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorStatus", "status.editor.encoding", "Select Encoding");
/// `Editor End of Line`
pub const SB_EOL: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorStatus", "status.editor.eol", "Select End of Line Sequence");
/// `Editor Language`
pub const SB_LANGUAGE: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorStatus", "status.editor.mode", "Select Language Mode");
/// `Editor Selection`
pub const SB_SELECTION: NlsKey = NlsKey::new("vs/workbench/browser/parts/editor/editorStatus", "status.editor.selection", "Go to Line/Column");

// ---------------------------------------------------------------------------
// Customize Layout & Locale Picker
// ---------------------------------------------------------------------------

/// `Customize Layout`
pub const CUSTOMIZE_LAYOUT_TITLE: NlsKey = NlsKey::new("vs/workbench/browser/actions/layoutActions", "customizeLayoutQuickPickTitle", "Customize Layout");
/// `Select Display Language`
pub const LOCALE_PICKER_TITLE: NlsKey = NlsKey::new("vs/workbench/contrib/localization/common/localizationsActions", "chooseLocale", "Select Display Language");
/// `Peek` (editor context menu)
pub const CTX_PEEK: NlsKey = NlsKey::new("vs/editor/contrib/gotoSymbol/browser/goToCommands", "peek.submenu", "Peek");
/// `Peek Definition` (editor context menu)
pub const CTX_PEEK_DEFINITION: NlsKey = NlsKey::new("vs/editor/contrib/gotoSymbol/browser/goToCommands", "actions.previewDecl.label", "Peek Definition");
/// `Peek References` (editor context menu)
pub const CTX_PEEK_REFERENCES: NlsKey = NlsKey::new("vs/editor/contrib/gotoSymbol/browser/goToCommands", "references.action.label", "Peek References");
