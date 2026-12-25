//! Canonical VS Code Command IDs and central `CommandRegistry`.

use std::collections::HashMap;

use crate::nls::{NlsCatalog, NlsKey};

/// Canonical VS Code command identifier (e.g. `CommandId("workbench.action.quickOpen")`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(pub &'static str);

impl CommandId {
    /// `workbench.action.showCommands` (`Cmd/Ctrl+Shift+P` / `F1`)
    pub const SHOW_COMMANDS: Self = Self("workbench.action.showCommands");
    /// `workbench.action.quickOpen` (`Cmd/Ctrl+P`)
    pub const QUICK_OPEN: Self = Self("workbench.action.quickOpen");
    /// `workbench.action.toggleSidebarVisibility` (`Cmd/Ctrl+B`)
    pub const TOGGLE_SIDEBAR: Self = Self("workbench.action.toggleSidebarVisibility");
    /// `workbench.action.togglePanel` (`Cmd/Ctrl+J`)
    pub const TOGGLE_PANEL: Self = Self("workbench.action.togglePanel");
    /// `workbench.action.terminal.toggleTerminal` (`` Ctrl+` ``)
    pub const TOGGLE_TERMINAL: Self = Self("workbench.action.terminal.toggleTerminal");
    /// `workbench.view.explorer` (`Cmd/Ctrl+Shift+E`)
    pub const VIEW_EXPLORER: Self = Self("workbench.view.explorer");
    /// `workbench.view.search` (`Cmd/Ctrl+Shift+F`)
    pub const VIEW_SEARCH: Self = Self("workbench.view.search");
    /// `workbench.view.scm` (`Ctrl+Shift+G`)
    pub const VIEW_SCM: Self = Self("workbench.view.scm");
    /// `workbench.action.splitEditor` (`Cmd/Ctrl+\`)
    pub const SPLIT_EDITOR: Self = Self("workbench.action.splitEditor");
    /// `workbench.action.closeActiveEditor` (`Cmd/Ctrl+W`)
    pub const CLOSE_ACTIVE_EDITOR: Self = Self("workbench.action.closeActiveEditor");
    /// `editor.action.addSelectionToNextFindMatch` (`Cmd/Ctrl+D`)
    pub const ADD_NEXT_FIND_MATCH: Self = Self("editor.action.addSelectionToNextFindMatch");
    /// `editor.action.moveLinesUpAction` (`Option/Alt+Up`)
    pub const MOVE_LINES_UP: Self = Self("editor.action.moveLinesUpAction");
    /// `editor.action.moveLinesDownAction` (`Option/Alt+Down`)
    pub const MOVE_LINES_DOWN: Self = Self("editor.action.moveLinesDownAction");
    /// `editor.action.commentLine` (`Cmd/Ctrl+/`)
    pub const COMMENT_LINE: Self = Self("editor.action.commentLine");
    /// `workbench.action.gotoLine` (`Ctrl+G`)
    pub const GOTO_LINE: Self = Self("workbench.action.gotoLine");
    /// `workbench.action.openSettings` (`Cmd/Ctrl+,`)
    pub const OPEN_SETTINGS: Self = Self("workbench.action.openSettings");
    /// `workbench.action.openSettingsJson` (`M11`)
    pub const OPEN_SETTINGS_JSON: Self = Self("workbench.action.openSettingsJson");
    /// `workbench.action.openWorkspaceSettingsJson` (`M11`)
    pub const OPEN_WORKSPACE_SETTINGS_JSON: Self =
        Self("workbench.action.openWorkspaceSettingsJson");
    /// `workbench.action.importVsCodeSettings` (`M11`)
    pub const IMPORT_VSCODE_SETTINGS: Self = Self("workbench.action.importVsCodeSettings");
    /// `workbench.action.importSettingsFromExternalEditor` (`M19`, `DRS-338`)
    pub const IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR: Self =
        Self("workbench.action.importSettingsFromExternalEditor");
    /// `workbench.action.files.save` (`Cmd/Ctrl+S`)
    pub const SAVE: Self = Self("workbench.action.files.save");
    /// `actions.find` (`Cmd/Ctrl+F`)
    pub const FIND_IN_FILE: Self = Self("actions.find");
    /// `workbench.action.openGlobalKeybindings` (`Cmd/Ctrl+K Cmd/Ctrl+S`)
    pub const OPEN_GLOBAL_KEYBINDINGS: Self = Self("workbench.action.openGlobalKeybindings");
    /// Alias matching `ADR-0004` Decision F (`workbench.action.openGlobalKeybindings`).
    pub const OPEN_KEYBINDINGS: Self = Self::OPEN_GLOBAL_KEYBINDINGS;
    /// `workbench.action.openGlobalKeybindingsFile` (`M14`)
    pub const OPEN_KEYBINDINGS_JSON: Self = Self("workbench.action.openGlobalKeybindingsFile");
    /// `workbench.action.importVsCodeKeybindings` (`M14`)
    pub const IMPORT_VSCODE_KEYBINDINGS: Self = Self("workbench.action.importVsCodeKeybindings");
    /// `workbench.action.selectTheme` (`Cmd/Ctrl+K Cmd/Ctrl+T`)
    pub const SELECT_THEME: Self = Self("workbench.action.selectTheme");
    /// `workbench.action.toggleZenMode` (`Cmd/Ctrl+K Z`)
    pub const TOGGLE_ZEN_MODE: Self = Self("workbench.action.toggleZenMode");
    /// `editor.action.revealDefinition` (`F12`, V1.1 M4)
    pub const REVEAL_DEFINITION: Self = Self("editor.action.revealDefinition");
    /// `editor.action.rename` (`F2`, V1.1 M4)
    pub const RENAME_SYMBOL: Self = Self("editor.action.rename");
    /// `undo` (`Cmd/Ctrl+Z`)
    pub const UNDO: Self = Self("undo");
    /// `redo` (`Cmd/Ctrl+Shift+Z` / `Ctrl+Y`)
    pub const REDO: Self = Self("redo");
    /// `editor.action.startFindReplaceAction` (`Cmd/Ctrl+H`, macOS `Cmd+Option+F`)
    pub const REPLACE_IN_FILE: Self = Self("editor.action.startFindReplaceAction");
    /// `editor.action.nextMatchFindAction` (`F3`, macOS `Cmd+G`)
    pub const FIND_NEXT: Self = Self("editor.action.nextMatchFindAction");
    /// `editor.action.previousMatchFindAction` (`Shift+F3`, macOS `Cmd+Shift+G`)
    pub const FIND_PREV: Self = Self("editor.action.previousMatchFindAction");
    /// `editor.action.selectAll` (`Cmd/Ctrl+A`)
    pub const SELECT_ALL: Self = Self("editor.action.selectAll");
    /// `explorer.newFile`
    pub const EXPLORER_NEW_FILE: Self = Self("explorer.newFile");
    /// `explorer.newFolder`
    pub const EXPLORER_NEW_FOLDER: Self = Self("explorer.newFolder");
    /// `renameFile`
    pub const RENAME_FILE: Self = Self("renameFile");
    /// `moveFileToTrash`
    pub const MOVE_FILE_TO_TRASH: Self = Self("moveFileToTrash");
    /// `copyRelativeFilePath`
    pub const COPY_RELATIVE_FILE_PATH: Self = Self("copyRelativeFilePath");
    /// `workbench.action.replaceInFiles` (`Cmd/Ctrl+Shift+H`)
    pub const REPLACE_IN_FILES: Self = Self("workbench.action.replaceInFiles");
    /// `workbench.action.terminal.new` (`` Ctrl+Shift+` ``)
    pub const TERMINAL_NEW: Self = Self("workbench.action.terminal.new");
    /// `workbench.action.terminal.split` (`Cmd+\` on macOS / `Ctrl+Shift+5` on Win/Linux)
    pub const TERMINAL_SPLIT: Self = Self("workbench.action.terminal.split");
    /// `workbench.action.terminal.kill`
    pub const TERMINAL_KILL: Self = Self("workbench.action.terminal.kill");
    /// `workbench.action.terminal.clear`
    pub const TERMINAL_CLEAR: Self = Self("workbench.action.terminal.clear");
    /// `editor.action.triggerSuggest` (`Ctrl+Space`, V1.1 M4)
    pub const TRIGGER_SUGGEST: Self = Self("editor.action.triggerSuggest");
    /// `editor.action.goToReferences` (`Shift+F12`, V1.1 M4)
    pub const FIND_REFERENCES: Self = Self("editor.action.goToReferences");
    /// `editor.action.showHover` (`Cmd/Ctrl+K Cmd/Ctrl+I`, V1.1 M4)
    pub const SHOW_HOVER: Self = Self("editor.action.showHover");
    /// `editor.action.formatDocument` (`Shift+Option/Alt+F`, V1.1 M4)
    pub const FORMAT_DOCUMENT: Self = Self("editor.action.formatDocument");
    /// `workbench.action.navigateBack` (`Ctrl+-` on macOS, `Alt+Left` on Windows/Linux, V1.1 M4)
    pub const NAVIGATE_BACK: Self = Self("workbench.action.navigateBack");
    /// `workbench.action.navigateForward` (`Ctrl+Shift+-` on macOS, `Alt+Right` on Windows/Linux, V1.1 M4)
    pub const NAVIGATE_FORWARD: Self = Self("workbench.action.navigateForward");
    /// `workbench.actions.view.problems` (`Cmd/Ctrl+Shift+M`, V1.1 M4)
    pub const VIEW_PROBLEMS: Self = Self("workbench.actions.view.problems");
    /// `workbench.action.compareEditor.nextChange` (`F7`, V1.2 M5)
    pub const DIFF_NEXT_CHANGE: Self = Self("workbench.action.compareEditor.nextChange");
    /// `workbench.action.compareEditor.previousChange` (`Shift+F7`, V1.2 M5)
    pub const DIFF_PREV_CHANGE: Self = Self("workbench.action.compareEditor.previousChange");
    /// `workbench.action.compareEditor.toggleInline` (V1.2 M5)
    pub const DIFF_TOGGLE_INLINE: Self = Self("workbench.action.compareEditor.toggleInline");
    /// `git.commit` (`Cmd/Ctrl+Enter`, V1.2 M5)
    pub const GIT_COMMIT: Self = Self("git.commit");
    /// `git.stageAll` (V1.2 M5)
    pub const GIT_STAGE_ALL: Self = Self("git.stageAll");
    /// `git.unstageAll` (V1.2 M5)
    pub const GIT_UNSTAGE_ALL: Self = Self("git.unstageAll");
    /// `git.refresh` (V1.2 M5)
    pub const GIT_REFRESH: Self = Self("git.refresh");
    /// `editor.action.quickFix` (`Cmd/Ctrl+.`, V1.3 M6)
    pub const QUICK_FIX: Self = Self("editor.action.quickFix");
    /// `workbench.action.showAllSymbols` (`Cmd/Ctrl+T`, V1.3 M6)
    pub const GOTO_WORKSPACE_SYMBOL: Self = Self("workbench.action.showAllSymbols");
    /// `workbench.action.tasks.build` (`Cmd/Ctrl+Shift+B`, V1.3 M6)
    pub const RUN_BUILD_TASK: Self = Self("workbench.action.tasks.build");
    /// `workbench.action.tasks.runTask` (V1.3 M6)
    pub const RUN_TASK: Self = Self("workbench.action.tasks.runTask");
    /// `editor.action.toggleInlayHints` (V1.3 M6)
    pub const TOGGLE_INLAY_HINTS: Self = Self("editor.action.toggleInlayHints");
    /// `workbench.action.installCommandLine` (V1.3 M6 macOS PATH helper)
    pub const INSTALL_PATH_COMMAND: Self = Self("workbench.action.installCommandLine");
    /// `workbench.view.extensions` (`Cmd/Ctrl+Shift+X`, V1.4 M7)
    pub const VIEW_EXTENSIONS: Self = Self("workbench.view.extensions");
    /// `workbench.extensions.action.installVSIX` (V1.4 M7)
    pub const INSTALL_FROM_VSIX: Self = Self("workbench.extensions.action.installVSIX");
    /// `workbench.view.debug` (`Cmd/Ctrl+Shift+D`, V1.5 M8)
    pub const VIEW_DEBUG: Self = Self("workbench.view.debug");
    /// `workbench.action.debug.start` (`F5`, V1.5 M8)
    pub const DEBUG_START_CONTINUE: Self = Self("workbench.action.debug.start");
    /// `workbench.action.debug.stepOver` (`F10`, V1.5 M8)
    pub const DEBUG_STEP_OVER: Self = Self("workbench.action.debug.stepOver");
    /// `workbench.action.debug.stepInto` (`F11`, V1.5 M8)
    pub const DEBUG_STEP_INTO: Self = Self("workbench.action.debug.stepInto");
    /// `workbench.action.debug.stepOut` (`Shift+F11`, V1.5 M8)
    pub const DEBUG_STEP_OUT: Self = Self("workbench.action.debug.stepOut");
    /// `workbench.action.debug.stop` (`Shift+F5`, V1.5 M8)
    pub const DEBUG_STOP: Self = Self("workbench.action.debug.stop");
    /// `editor.debug.action.toggleBreakpoint` (`F9`, V1.5 M8)
    pub const TOGGLE_BREAKPOINT: Self = Self("editor.debug.action.toggleBreakpoint");
    /// `markdown.showPreviewToSide` (`Cmd/Ctrl+K V`, V1.5 M8)
    pub const PREVIEW_MARKDOWN_SIDE: Self = Self("markdown.showPreviewToSide");
    /// `markdown.showPreview` (`Cmd/Ctrl+Shift+V`, V1.5 M8)
    pub const PREVIEW_MARKDOWN: Self = Self("markdown.showPreview");
    /// `workbench.action.closeEditorsInGroup` (`Cmd/Ctrl+K W`, V2.1 M10)
    pub const CLOSE_EDITOR_GROUP: Self = Self("workbench.action.closeEditorsInGroup");
    /// `workbench.action.closeAllEditors` (`Cmd/Ctrl+K Cmd/Ctrl+W`, V3.1 M20)
    pub const CLOSE_ALL_EDITORS: Self = Self("workbench.action.closeAllEditors");
    /// `workbench.action.closeAllGroups` (`Cmd/Ctrl+K Shift+Cmd/Ctrl+W`, V3.1 M20)
    pub const CLOSE_ALL_GROUPS: Self = Self("workbench.action.closeAllGroups");
    /// `workbench.action.closeOtherEditors` (V2.1 M10)
    pub const CLOSE_OTHER_EDITORS: Self = Self("workbench.action.closeOtherEditors");
    /// `workbench.action.closeUnmodifiedEditors` (`Cmd/Ctrl+K U`, V2.1 M10)
    pub const CLOSE_SAVED_EDITORS: Self = Self("workbench.action.closeUnmodifiedEditors");
    /// `workbench.action.closeEditorsToTheRight` (V2.1 M10)
    pub const CLOSE_EDITORS_TO_THE_RIGHT: Self = Self("workbench.action.closeEditorsToTheRight");
    /// `workbench.action.joinAllGroups` (V2.1 M10)
    pub const JOIN_ALL_GROUPS: Self = Self("workbench.action.joinAllGroups");
    /// `workbench.action.moveEditorToLeftGroup` (V2.1 M10)
    pub const MOVE_EDITOR_LEFT_GROUP: Self = Self("workbench.action.moveEditorToLeftGroup");
    /// `workbench.action.moveEditorToRightGroup` (V2.1 M10)
    pub const MOVE_EDITOR_RIGHT_GROUP: Self = Self("workbench.action.moveEditorToRightGroup");
    /// `workbench.action.splitEditorDown` (V2.1 M10)
    pub const SPLIT_EDITOR_DOWN: Self = Self("workbench.action.splitEditorDown");
    /// `workbench.action.toggleAuxiliaryBar` (`Cmd/Ctrl+Alt+B`, V2.4 M13)
    pub const TOGGLE_AUXILIARY_BAR: Self = Self("workbench.action.toggleAuxiliaryBar");
    /// `workbench.action.customizeLayout` (V2.4 M13)
    pub const CUSTOMIZE_LAYOUT: Self = Self("workbench.action.customizeLayout");
    /// `workbench.action.resetViewLocations` (V2.4 M13)
    pub const RESET_VIEW_LOCATIONS: Self = Self("workbench.action.resetViewLocations");
    /// `workbench.action.toggleCenteredLayout` (V2.4 M13)
    pub const CENTERED_LAYOUT: Self = Self("workbench.action.toggleCenteredLayout");
    /// `workbench.action.addRootFolder` (V2.8 M17)
    pub const ADD_ROOT_FOLDER: Self = Self("workbench.action.addRootFolder");
    /// `workbench.action.removeRootFolder` (V2.8 M17)
    pub const REMOVE_ROOT_FOLDER: Self = Self("workbench.action.removeRootFolder");
    /// `workbench.action.openWorkspace` (V2.8 M17)
    pub const OPEN_WORKSPACE: Self = Self("workbench.action.openWorkspace");
    /// `workbench.action.saveWorkspaceAs` (V2.8 M17)
    pub const SAVE_WORKSPACE_AS: Self = Self("workbench.action.saveWorkspaceAs");
    /// `workbench.action.openWorkspaceConfigFile` (V2.8 M17)
    pub const OPEN_WORKSPACE_CONFIG_FILE: Self = Self("workbench.action.openWorkspaceConfigFile");
    /// `workbench.action.configureLocale` (V3.0 M19 / `ADR-0007`)
    pub const CONFIGURE_LOCALE: Self = Self("workbench.action.configureLocale");
    /// `workbench.action.localHistory.findEntryToRestore` (V3.0 M19 / `ADR-0007`)
    pub const LOCAL_HISTORY_FIND_ENTRY: Self =
        Self("workbench.action.localHistory.findEntryToRestore");
}

/// Metadata entry displayed in the Command Palette (`>` mode).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDescriptor {
    /// Canonical VS Code command identifier.
    pub id: CommandId,
    /// Category prefix shown in Command Palette (e.g. `"View"`, `"File"`, `"Selection"`).
    pub category: &'static str,
    /// Human-readable command title.
    pub title: &'static str,
}

impl CommandDescriptor {
    /// Formats `"Category: Title"` as rendered in VS Code's Command Palette.
    #[must_use]
    pub fn palette_label(&self) -> String {
        format!("{}: {}", self.category, self.title)
    }
}

/// Central registry of all executable Workbench and Editor commands.
#[derive(Clone, Debug)]
pub struct CommandRegistry {
    ordered: Vec<CommandDescriptor>,
    by_raw_id: HashMap<&'static str, usize>,
    nls_bindings: HashMap<&'static str, (Option<NlsKey>, Option<NlsKey>)>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::with_vscode_defaults()
    }
}

impl CommandRegistry {
    /// Creates an empty command registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            ordered: Vec::new(),
            by_raw_id: HashMap::new(),
            nls_bindings: HashMap::new(),
        }
    }

    /// Creates a registry populated with all canonical V1 VS Code commands.
    #[must_use]
    pub fn with_vscode_defaults() -> Self {
        let mut reg = Self::new();
        for desc in [
            CommandDescriptor {
                id: CommandId::SHOW_COMMANDS,
                category: "View",
                title: "Show All Commands",
            },
            CommandDescriptor {
                id: CommandId::QUICK_OPEN,
                category: "Go",
                title: "Go to File...",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_SIDEBAR,
                category: "View",
                title: "Toggle Primary Side Bar Visibility",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_PANEL,
                category: "View",
                title: "Toggle Panel",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_TERMINAL,
                category: "View",
                title: "Toggle Terminal",
            },
            CommandDescriptor {
                id: CommandId::VIEW_EXPLORER,
                category: "View",
                title: "Show Explorer",
            },
            CommandDescriptor {
                id: CommandId::VIEW_SEARCH,
                category: "View",
                title: "Show Search",
            },
            CommandDescriptor {
                id: CommandId::VIEW_SCM,
                category: "View",
                title: "Show Source Control",
            },
            CommandDescriptor {
                id: CommandId::SPLIT_EDITOR,
                category: "View",
                title: "Split Editor Right",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_ACTIVE_EDITOR,
                category: "View",
                title: "Close Editor",
            },
            CommandDescriptor {
                id: CommandId::ADD_NEXT_FIND_MATCH,
                category: "Selection",
                title: "Add Selection To Next Find Match",
            },
            CommandDescriptor {
                id: CommandId::MOVE_LINES_UP,
                category: "Editor",
                title: "Move Line Up",
            },
            CommandDescriptor {
                id: CommandId::MOVE_LINES_DOWN,
                category: "Editor",
                title: "Move Line Down",
            },
            CommandDescriptor {
                id: CommandId::COMMENT_LINE,
                category: "Editor",
                title: "Toggle Line Comment",
            },
            CommandDescriptor {
                id: CommandId::GOTO_LINE,
                category: "Go",
                title: "Go to Line/Column...",
            },
            CommandDescriptor {
                id: CommandId::OPEN_SETTINGS,
                category: "Preferences",
                title: "Open Settings",
            },
            CommandDescriptor {
                id: CommandId::OPEN_SETTINGS_JSON,
                category: "Preferences",
                title: "Open User Settings (JSON)",
            },
            CommandDescriptor {
                id: CommandId::OPEN_WORKSPACE_SETTINGS_JSON,
                category: "Preferences",
                title: "Open Workspace Settings (JSON)",
            },
            CommandDescriptor {
                id: CommandId::IMPORT_VSCODE_SETTINGS,
                category: "Preferences",
                title: "Import Settings from VS Code",
            },
            CommandDescriptor {
                id: CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR,
                category: "Preferences",
                title: "Import from VS Code, Cursor or VSCodium…",
            },
            CommandDescriptor {
                id: CommandId::SAVE,
                category: "File",
                title: "Save",
            },
            CommandDescriptor {
                id: CommandId::FIND_IN_FILE,
                category: "Editor",
                title: "Find",
            },
            CommandDescriptor {
                id: CommandId::OPEN_GLOBAL_KEYBINDINGS,
                category: "Preferences",
                title: "Open Keyboard Shortcuts",
            },
            CommandDescriptor {
                id: CommandId::OPEN_KEYBINDINGS_JSON,
                category: "Preferences",
                title: "Open Keyboard Shortcuts (JSON)",
            },
            CommandDescriptor {
                id: CommandId::IMPORT_VSCODE_KEYBINDINGS,
                category: "Preferences",
                title: "Import Keybindings from VS Code",
            },
            CommandDescriptor {
                id: CommandId::SELECT_THEME,
                category: "Preferences",
                title: "Color Theme",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_ZEN_MODE,
                category: "View",
                title: "Toggle Zen Mode",
            },
            CommandDescriptor {
                id: CommandId::REVEAL_DEFINITION,
                category: "Go",
                title: "Go to Definition",
            },
            CommandDescriptor {
                id: CommandId::RENAME_SYMBOL,
                category: "Editor",
                title: "Rename Symbol",
            },
            CommandDescriptor {
                id: CommandId::UNDO,
                category: "Edit",
                title: "Undo",
            },
            CommandDescriptor {
                id: CommandId::REDO,
                category: "Edit",
                title: "Redo",
            },
            CommandDescriptor {
                id: CommandId::REPLACE_IN_FILE,
                category: "Edit",
                title: "Replace",
            },
            CommandDescriptor {
                id: CommandId::FIND_NEXT,
                category: "Editor",
                title: "Find Next",
            },
            CommandDescriptor {
                id: CommandId::FIND_PREV,
                category: "Editor",
                title: "Find Previous",
            },
            CommandDescriptor {
                id: CommandId::SELECT_ALL,
                category: "Selection",
                title: "Select All",
            },
            CommandDescriptor {
                id: CommandId::EXPLORER_NEW_FILE,
                category: "File",
                title: "New File...",
            },
            CommandDescriptor {
                id: CommandId::EXPLORER_NEW_FOLDER,
                category: "File",
                title: "New Folder...",
            },
            CommandDescriptor {
                id: CommandId::RENAME_FILE,
                category: "File",
                title: "Rename",
            },
            CommandDescriptor {
                id: CommandId::MOVE_FILE_TO_TRASH,
                category: "File",
                title: "Move to Trash",
            },
            CommandDescriptor {
                id: CommandId::COPY_RELATIVE_FILE_PATH,
                category: "File",
                title: "Copy Relative Path",
            },
            CommandDescriptor {
                id: CommandId::REPLACE_IN_FILES,
                category: "Search",
                title: "Replace in Files",
            },
            CommandDescriptor {
                id: CommandId::TERMINAL_NEW,
                category: "Terminal",
                title: "Create New Terminal",
            },
            CommandDescriptor {
                id: CommandId::TERMINAL_SPLIT,
                category: "Terminal",
                title: "Split Terminal",
            },
            CommandDescriptor {
                id: CommandId::TERMINAL_KILL,
                category: "Terminal",
                title: "Kill the Active Terminal Instance",
            },
            CommandDescriptor {
                id: CommandId::TERMINAL_CLEAR,
                category: "Terminal",
                title: "Clear",
            },
            CommandDescriptor {
                id: CommandId::TRIGGER_SUGGEST,
                category: "Editor",
                title: "Trigger Suggest",
            },
            CommandDescriptor {
                id: CommandId::FIND_REFERENCES,
                category: "Go",
                title: "Go to References",
            },
            CommandDescriptor {
                id: CommandId::SHOW_HOVER,
                category: "Editor",
                title: "Show Hover",
            },
            CommandDescriptor {
                id: CommandId::FORMAT_DOCUMENT,
                category: "Editor",
                title: "Format Document",
            },
            CommandDescriptor {
                id: CommandId::NAVIGATE_BACK,
                category: "Go",
                title: "Back",
            },
            CommandDescriptor {
                id: CommandId::NAVIGATE_FORWARD,
                category: "Go",
                title: "Forward",
            },
            CommandDescriptor {
                id: CommandId::VIEW_PROBLEMS,
                category: "View",
                title: "Show Problems",
            },
            CommandDescriptor {
                id: CommandId::DIFF_NEXT_CHANGE,
                category: "Compare",
                title: "Go to Next Change",
            },
            CommandDescriptor {
                id: CommandId::DIFF_PREV_CHANGE,
                category: "Compare",
                title: "Go to Previous Change",
            },
            CommandDescriptor {
                id: CommandId::DIFF_TOGGLE_INLINE,
                category: "Compare",
                title: "Toggle Inline View",
            },
            CommandDescriptor {
                id: CommandId::GIT_COMMIT,
                category: "Git",
                title: "Commit",
            },
            CommandDescriptor {
                id: CommandId::GIT_STAGE_ALL,
                category: "Git",
                title: "Stage All Changes",
            },
            CommandDescriptor {
                id: CommandId::GIT_UNSTAGE_ALL,
                category: "Git",
                title: "Unstage All Changes",
            },
            CommandDescriptor {
                id: CommandId::GIT_REFRESH,
                category: "Git",
                title: "Refresh",
            },
            CommandDescriptor {
                id: CommandId::QUICK_FIX,
                category: "Editor",
                title: "Quick Fix...",
            },
            CommandDescriptor {
                id: CommandId::GOTO_WORKSPACE_SYMBOL,
                category: "Go",
                title: "Go to Symbol in Workspace...",
            },
            CommandDescriptor {
                id: CommandId::RUN_BUILD_TASK,
                category: "Tasks",
                title: "Run Build Task",
            },
            CommandDescriptor {
                id: CommandId::RUN_TASK,
                category: "Tasks",
                title: "Run Task",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_INLAY_HINTS,
                category: "View",
                title: "Toggle Inlay Hints",
            },
            CommandDescriptor {
                id: CommandId::INSTALL_PATH_COMMAND,
                category: "Shell Command",
                title: "Install 'rscode' command in PATH",
            },
            CommandDescriptor {
                id: CommandId::VIEW_EXTENSIONS,
                category: "View",
                title: "Show Extensions",
            },
            CommandDescriptor {
                id: CommandId::INSTALL_FROM_VSIX,
                category: "Extensions",
                title: "Install from VSIX...",
            },
            CommandDescriptor {
                id: CommandId::VIEW_DEBUG,
                category: "View",
                title: "Show Run and Debug",
            },
            CommandDescriptor {
                id: CommandId::DEBUG_START_CONTINUE,
                category: "Debug",
                title: "Start Debugging",
            },
            CommandDescriptor {
                id: CommandId::DEBUG_STEP_OVER,
                category: "Debug",
                title: "Step Over",
            },
            CommandDescriptor {
                id: CommandId::DEBUG_STEP_INTO,
                category: "Debug",
                title: "Step Into",
            },
            CommandDescriptor {
                id: CommandId::DEBUG_STEP_OUT,
                category: "Debug",
                title: "Step Out",
            },
            CommandDescriptor {
                id: CommandId::DEBUG_STOP,
                category: "Debug",
                title: "Stop",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_BREAKPOINT,
                category: "Debug",
                title: "Toggle Breakpoint",
            },
            CommandDescriptor {
                id: CommandId::PREVIEW_MARKDOWN_SIDE,
                category: "Markdown",
                title: "Open Preview to the Side",
            },
            CommandDescriptor {
                id: CommandId::PREVIEW_MARKDOWN,
                category: "Markdown",
                title: "Open Preview",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_ALL_GROUPS,
                category: "View",
                title: "Close All Editor Groups",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_ALL_EDITORS,
                category: "View",
                title: "Close All Editors",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_EDITOR_GROUP,
                category: "View",
                title: "Close Editor Group",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_OTHER_EDITORS,
                category: "View",
                title: "Close Other Editors",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_SAVED_EDITORS,
                category: "View",
                title: "Close Saved Editors in Group",
            },
            CommandDescriptor {
                id: CommandId::CLOSE_EDITORS_TO_THE_RIGHT,
                category: "View",
                title: "Close Editors to the Right in Group",
            },
            CommandDescriptor {
                id: CommandId::JOIN_ALL_GROUPS,
                category: "View",
                title: "Join All Editor Groups",
            },
            CommandDescriptor {
                id: CommandId::MOVE_EDITOR_LEFT_GROUP,
                category: "View",
                title: "Move Editor into Left Group",
            },
            CommandDescriptor {
                id: CommandId::MOVE_EDITOR_RIGHT_GROUP,
                category: "View",
                title: "Move Editor into Right Group",
            },
            CommandDescriptor {
                id: CommandId::SPLIT_EDITOR_DOWN,
                category: "View",
                title: "Split Editor Down",
            },
            CommandDescriptor {
                id: CommandId::TOGGLE_AUXILIARY_BAR,
                category: "View",
                title: "Toggle Secondary Side Bar Visibility",
            },
            CommandDescriptor {
                id: CommandId::CUSTOMIZE_LAYOUT,
                category: "View",
                title: "Customize Layout...",
            },
            CommandDescriptor {
                id: CommandId::RESET_VIEW_LOCATIONS,
                category: "View",
                title: "Reset View Locations",
            },
            CommandDescriptor {
                id: CommandId::CENTERED_LAYOUT,
                category: "View",
                title: "Toggle Centered Layout",
            },
            CommandDescriptor {
                id: CommandId::ADD_ROOT_FOLDER,
                category: "File",
                title: "Add Folder to Workspace...",
            },
            CommandDescriptor {
                id: CommandId::REMOVE_ROOT_FOLDER,
                category: "Workspaces",
                title: "Remove Folder from Workspace",
            },
            CommandDescriptor {
                id: CommandId::OPEN_WORKSPACE,
                category: "File",
                title: "Open Workspace from File...",
            },
            CommandDescriptor {
                id: CommandId::SAVE_WORKSPACE_AS,
                category: "File",
                title: "Save Workspace As...",
            },
            CommandDescriptor {
                id: CommandId::OPEN_WORKSPACE_CONFIG_FILE,
                category: "Workspaces",
                title: "Open Workspace Configuration File",
            },
            CommandDescriptor {
                id: CommandId::CONFIGURE_LOCALE,
                category: "Preferences",
                title: "Configure Display Language",
            },
            CommandDescriptor {
                id: CommandId::LOCAL_HISTORY_FIND_ENTRY,
                category: "Local History",
                title: "Find Entry to Restore",
            },
        ] {
            reg.register(desc);
        }
        reg.install_default_nls_bindings();
        reg
    }

    /// Binds optional upstream `(category, title)` [`NlsKey`] descriptors for `id`.
    pub fn bind_nls(
        &mut self,
        id: CommandId,
        category_key: Option<NlsKey>,
        title_key: Option<NlsKey>,
    ) {
        self.nls_bindings.insert(id.0, (category_key, title_key));
    }

    /// Returns the registered `(category_key, title_key)` pair for `id`, if bound.
    #[must_use]
    pub fn nls_binding(&self, id: CommandId) -> Option<(Option<NlsKey>, Option<NlsKey>)> {
        self.nls_bindings.get(id.0).copied()
    }

    /// Returns the localized display category for `desc` (zero-alloc borrow from `catalog`).
    #[must_use]
    pub fn display_category<'a>(
        &self,
        desc: &'a CommandDescriptor,
        catalog: &'a NlsCatalog,
    ) -> &'a str {
        if let Some((Some(key), _)) = self.nls_bindings.get(desc.id.0) {
            catalog.lookup_plain(*key)
        } else {
            desc.category
        }
    }

    /// Returns the localized display title for `desc` (zero-alloc borrow from `catalog`).
    #[must_use]
    pub fn display_title<'a>(
        &self,
        desc: &'a CommandDescriptor,
        catalog: &'a NlsCatalog,
    ) -> &'a str {
        if let Some((_, Some(key))) = self.nls_bindings.get(desc.id.0) {
            catalog.lookup_plain(*key)
        } else {
            desc.title
        }
    }

    /// Formats the localized `"Category: Title"` label for Command Palette rows.
    #[must_use]
    pub fn localized_palette_label(
        &self,
        desc: &CommandDescriptor,
        catalog: &NlsCatalog,
    ) -> String {
        let cat = self.display_category(desc, catalog);
        let title = self.display_title(desc, catalog);
        format!("{cat}: {title}")
    }

    fn install_default_nls_bindings(&mut self) {
        crate::nls::command_bindings::install_default_command_nls_bindings(self);
    }

    /// Registers or updates a command descriptor.
    pub fn register(&mut self, descriptor: CommandDescriptor) {
        if let Some(&idx) = self.by_raw_id.get(descriptor.id.0) {
            self.ordered[idx] = descriptor;
        } else {
            let idx = self.ordered.len();
            self.by_raw_id.insert(descriptor.id.0, idx);
            self.ordered.push(descriptor);
        }
    }

    /// Resolves a static `CommandId` from a dynamic string (such as `keybindings.json`).
    #[must_use]
    pub fn resolve_id(&self, raw: &str) -> Option<CommandId> {
        let &idx = self.by_raw_id.get(raw)?;
        Some(self.ordered[idx].id)
    }

    /// Looks up a command's descriptor.
    #[must_use]
    pub fn get(&self, id: CommandId) -> Option<&CommandDescriptor> {
        let &idx = self.by_raw_id.get(id.0)?;
        self.ordered.get(idx)
    }

    /// Returns all registered commands in registration order.
    #[must_use]
    pub fn all(&self) -> &[CommandDescriptor] {
        &self.ordered
    }

    /// Filters commands by case-insensitive query tokens for Command Palette (`>` mode).
    #[must_use]
    pub fn search<'a>(&'a self, query: &str) -> Vec<&'a CommandDescriptor> {
        self.search_localized(query, &NlsCatalog::english())
    }

    /// Bilingual Command Palette search matching both original English `(category, title, id)`
    /// AND localized `(display_category, display_title)` from `catalog`.
    #[must_use]
    pub fn search_localized<'a>(
        &'a self,
        query: &str,
        catalog: &NlsCatalog,
    ) -> Vec<&'a CommandDescriptor> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.ordered.iter().collect();
        }
        let tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.ordered
            .iter()
            .filter(|desc| {
                let loc_cat = self.display_category(desc, catalog).to_lowercase();
                let loc_title = self.display_title(desc, catalog).to_lowercase();
                let hay = format!(
                    "{} {} {} {} {}",
                    desc.category.to_ascii_lowercase(),
                    desc.title.to_ascii_lowercase(),
                    loc_cat,
                    loc_title,
                    desc.id.0.to_ascii_lowercase()
                );
                tokens.iter().all(|tok| hay.contains(tok))
            })
            .collect()
    }
}
