//! Canonical VS Code Command IDs and central `CommandRegistry`.

mod registry;

pub use registry::{CommandDescriptor, CommandId, CommandRegistry};

impl CommandRegistry {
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
                id: CommandId::TOGGLE_OUTPUT,
                category: "View",
                title: "Toggle Output",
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
                id: CommandId::KEEP_EDITOR,
                category: "View",
                title: "Keep Editor",
            },
            CommandDescriptor {
                id: CommandId::PIN_EDITOR,
                category: "View",
                title: "Pin Editor",
            },
            CommandDescriptor {
                id: CommandId::UNPIN_EDITOR,
                category: "View",
                title: "Unpin Editor",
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
}
