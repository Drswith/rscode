//! Central data-driven `MenuRegistry` aligned with upstream VS Code `actions.ts` (`ADR-0009` Decision 0).
//!
//! Provides a single canonical table mapping `(MenuId, Option<SubmenuId>, command_id, title_key,
//! group, order, when_expr)` for every workbench context menu and menubar location, plus contract
//! test helpers validating against `specs/vscode-1.151.1-ref/ref-menus.json`.

use rscode_workspace::WhenContext;
use super::when_eval::{MenuWhenEnv, eval_menu_when, is_filtered_internal_command};
use serde_json::Value;

/// Submenu IDs and fallback labels from extensions/git/package{,.nls}.json.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GitMenu {
    /// Commit.
    Commit,
    /// Changes.
    Changes,
    /// Pull, Push.
    PullPush,
    /// Branch.
    Branch,
    /// Remote.
    Remotes,
    /// Stash.
    Stash,
    /// Tags.
    Tags,
    /// Worktrees.
    Worktrees,
}

impl GitMenu {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Commit => "Commit",
            Self::Changes => "Changes",
            Self::PullPush => "Pull, Push",
            Self::Branch => "Branch",
            Self::Remotes => "Remote",
            Self::Stash => "Stash",
            Self::Tags => "Tags",
            Self::Worktrees => "Worktrees",
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Commit => "git.commit",
            Self::Changes => "git.changes",
            Self::PullPush => "git.pullpush",
            Self::Branch => "git.branch",
            Self::Remotes => "git.remotes",
            Self::Stash => "git.stash",
            Self::Tags => "git.tags",
            Self::Worktrees => "git.worktrees",
        }
    }
}

/// Canonical VS Code `MenuId` locations aligned with `specs/vscode-1.151.1-ref/ref-menus.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MenuId {
    /// Child bucket referenced by a registered submenu header.
    Submenu(SubmenuId),
    /// Built-in Git contribution target.
    Git(GitMenu),
    /// Command Palette (`F1` / `Cmd+Shift+P`).
    CommandPalette,
    /// Explorer tree item context menu (blank, folder, or file differentiated by `when_expr`).
    ExplorerContext,
    /// Open Editors list item context menu.
    OpenEditorsContext,
    /// Editor code canvas context menu.
    EditorContext,
    /// Editor tab and group header context menu.
    EditorTitleContext,
    /// Context menu of the unused editor tab strip.
    EditorTabsBarContext,
    /// Editor group title action bar.
    EditorTitle,
    /// Title Bar right-click context menu.
    TitleBarContext,
    /// Status Bar right-click context menu.
    StatusBarContext,
    /// Activity Bar right-click context menu.
    ActivityBarContext,
    /// Bottom Panel title bar context menu.
    PanelTitleContext,
    /// Problems panel row context menu.
    ProblemsPanelContext,
    /// Integrated Terminal viewport context menu.
    TerminalInstanceContext,
    /// Integrated Terminal tab list context menu.
    TerminalTabContext,
    /// Upstream `TerminalNewDropdownContext` menu.
    TerminalNewDropdownContext,
    /// Upstream `TerminalTabEmptyAreaContext` menu.
    TerminalTabEmptyAreaContext,
    /// Breakpoint entries in the debug view.
    DebugBreakpointsContext,
    /// Watch expressions in the debug view.
    DebugWatchContext,
    /// Upstream `DebugConsoleContext` menu.
    DebugConsoleContext,
    /// Upstream `ViewTitle` menu.
    ViewTitle,
    /// Upstream `ViewContainerTitle` menu.
    ViewContainerTitle,
    /// Upstream `ViewContainerTitleContext` menu.
    ViewContainerTitleContext,
    /// Upstream `SCMHistoryItemContext` menu.
    ScmHistoryItemContext,
    /// Git actions scoped to a branch or tag on a history item.
    ScmHistoryItemRefContext,
    /// Upstream `SCMHistoryItemChangeContext` menu.
    ScmHistoryItemChangeContext,
    /// Upstream `SCMHistoryTitle` menu.
    ScmHistoryTitle,
    /// Upstream `SCMResourceGroupContext` menu.
    ScmResourceGroupContext,
    /// Upstream `SearchContext` menu.
    SearchContext,
    /// Upstream `SearchActionMenu` menu.
    SearchActionMenu,
    /// Source Control resource row context menu.
    ScmResourceContext,
    /// Source Control title bar action menu.
    ScmTitle,
    /// Top-level native / custom Menu Bar root.
    MenubarMainMenu,
    /// Activity Bar Manage Gear global menu.
    GlobalActivity,
    /// `Split & Move >` submenu inside `EditorTitleContext`.
    EditorSplitMoveSubmenu,
    /// Extension item context menu.
    ExtensionContext,
    /// Per-item visibility toggle entries derived from `StatusBarContext` (`ADR-0009` Decision B).
    StatusBarItemVisibility,
}

impl MenuId {
    /// All canonical `MenuId` variants in deterministic order.
    pub const ALL: &'static [Self] = &[
        Self::Git(GitMenu::Commit),
        Self::Git(GitMenu::Changes),
        Self::Git(GitMenu::PullPush),
        Self::Git(GitMenu::Branch),
        Self::Git(GitMenu::Remotes),
        Self::Git(GitMenu::Stash),
        Self::Git(GitMenu::Tags),
        Self::Git(GitMenu::Worktrees),
        Self::CommandPalette,
        Self::ExplorerContext,
        Self::OpenEditorsContext,
        Self::EditorContext,
        Self::EditorTitleContext,
        Self::EditorTitle,
        Self::EditorTabsBarContext,
        Self::TitleBarContext,
        Self::StatusBarContext,
        Self::ActivityBarContext,
        Self::PanelTitleContext,
        Self::ProblemsPanelContext,
        Self::TerminalInstanceContext,
        Self::TerminalTabContext,
        Self::TerminalNewDropdownContext,
        Self::TerminalTabEmptyAreaContext,
        Self::DebugBreakpointsContext,
        Self::DebugWatchContext,
        Self::DebugConsoleContext,
        Self::ViewTitle,
        Self::ViewContainerTitle,
        Self::ViewContainerTitleContext,
        Self::ScmHistoryItemContext,
        Self::ScmHistoryItemRefContext,
        Self::ScmHistoryItemChangeContext,
        Self::ScmHistoryTitle,
        Self::ScmResourceGroupContext,
        Self::SearchContext,
        Self::SearchActionMenu,
        Self::ScmResourceContext,
        Self::ScmTitle,
        Self::MenubarMainMenu,
        Self::GlobalActivity,
        Self::EditorSplitMoveSubmenu,
        Self::ExtensionContext,
        Self::StatusBarItemVisibility,
        Self::Submenu(SubmenuId::EditorContextPeek),
        Self::Submenu(SubmenuId::DiffEditorViewSubmenu),
        Self::Submenu(SubmenuId::EditorRenderWhitespaceSubmenu),
        Self::Submenu(SubmenuId::MenubarNewBreakpointMenu),
        Self::Submenu(SubmenuId::MenubarRecentMenu),
        Self::Submenu(SubmenuId::MenubarShare),
        Self::Submenu(SubmenuId::MenubarSwitchEditorMenu),
        Self::Submenu(SubmenuId::MenubarSwitchGroupMenu),
        Self::Submenu(SubmenuId::ExplorerContextShare),
        Self::Submenu(SubmenuId::EditorTitleContextShare),
        Self::Submenu(SubmenuId::ScmResourceContextShare),
        Self::Submenu(SubmenuId::ScmViewSort),
        Self::Submenu(SubmenuId::MenubarFileMenu),
        Self::Submenu(SubmenuId::MenubarEditMenu),
        Self::Submenu(SubmenuId::MenubarSelectionMenu),
        Self::Submenu(SubmenuId::MenubarViewMenu),
        Self::Submenu(SubmenuId::MenubarGoMenu),
        Self::Submenu(SubmenuId::MenubarDebugMenu),
        Self::Submenu(SubmenuId::MenubarTerminalMenu),
        Self::Submenu(SubmenuId::MenubarHelpMenu),
        Self::Submenu(SubmenuId::MenubarAppearanceMenu),
        Self::Submenu(SubmenuId::MenubarLayoutMenu),
        Self::Submenu(SubmenuId::MenubarPreferencesMenu),
        Self::Submenu(SubmenuId::ThemesSubMenu),
        Self::Submenu(SubmenuId::LayoutDensityMenu),
        Self::Submenu(SubmenuId::PanelPositionMenu),
        Self::Submenu(SubmenuId::PanelAlignmentMenu),
        Self::Submenu(SubmenuId::ActivityBarPositionMenu),
        Self::Submenu(SubmenuId::ActivityBarSizeMenu),
    ];

    /// Upstream VS Code identifier string matching keys in `ref-menus.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Submenu(id) => id.as_str(),
            Self::Git(menu) => menu.as_str(),
            Self::CommandPalette => "CommandPalette",
            Self::ExplorerContext => "ExplorerContext",
            Self::OpenEditorsContext => "OpenEditorsContext",
            Self::EditorContext => "EditorContext",
            Self::EditorTitleContext => "EditorTitleContext",
            Self::EditorTitle => "EditorTitle",
            Self::EditorTabsBarContext => "EditorTabsBarContext",
            Self::TitleBarContext => "TitleBarContext",
            Self::StatusBarContext => "StatusBarContext",
            Self::ActivityBarContext => "ActivityBarContext",
            Self::PanelTitleContext => "PanelTitleContext",
            Self::ProblemsPanelContext => "ProblemsPanelContext",
            Self::TerminalInstanceContext => "TerminalInstanceContext",
            Self::TerminalTabContext => "TerminalTabContext",
            Self::TerminalNewDropdownContext => "TerminalNewDropdownContext",
            Self::TerminalTabEmptyAreaContext => "TerminalTabEmptyAreaContext",
            Self::DebugBreakpointsContext => "DebugBreakpointsContext",
            Self::DebugWatchContext => "DebugWatchContext",
            Self::DebugConsoleContext => "DebugConsoleContext",
            Self::ViewTitle => "ViewTitle",
            Self::ViewContainerTitle => "ViewContainerTitle",
            Self::ViewContainerTitleContext => "ViewContainerTitleContext",
            Self::ScmHistoryItemContext => "SCMHistoryItemContext",
            Self::ScmHistoryItemRefContext => "SCMHistoryItemRefContext",
            Self::ScmHistoryItemChangeContext => "SCMHistoryItemChangeContext",
            Self::ScmHistoryTitle => "SCMHistoryTitle",
            Self::ScmResourceGroupContext => "SCMResourceGroupContext",
            Self::SearchContext => "SearchContext",
            Self::SearchActionMenu => "SearchActionMenu",
            Self::ScmResourceContext => "SCMResourceContext",
            Self::ScmTitle => "SCMTitle",
            Self::MenubarMainMenu => "MenubarMainMenu",
            Self::GlobalActivity => "GlobalActivity",
            Self::EditorSplitMoveSubmenu => "EditorSplitMoveSubmenu",
            Self::ExtensionContext => "ExtensionContext",
            Self::StatusBarItemVisibility => "StatusBarItemVisibility",
        }
    }

    /// Parses an upstream VS Code `MenuId` identifier string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|id| id.as_str() == raw)
    }
}

/// Canonical VS Code `SubmenuId` identifiers referenced by [`MenuItemEntry::submenu_id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SubmenuId {
    /// `EditorContextPeek` from the Code - OSS menu registry.
    EditorContextPeek,
    /// `DiffEditorViewSubmenu` from the Code - OSS menu registry.
    DiffEditorViewSubmenu,
    /// `EditorRenderWhitespaceSubmenu` from the Code - OSS menu registry.
    EditorRenderWhitespaceSubmenu,
    /// `MenubarNewBreakpointMenu` from the Code - OSS menu registry.
    MenubarNewBreakpointMenu,
    /// `MenubarRecentMenu` from the Code - OSS menu registry.
    MenubarRecentMenu,
    /// `MenubarShare` from the Code - OSS menu registry.
    MenubarShare,
    /// `MenubarSwitchEditorMenu` from the Code - OSS menu registry.
    MenubarSwitchEditorMenu,
    /// `MenubarSwitchGroupMenu` from the Code - OSS menu registry.
    MenubarSwitchGroupMenu,
    /// Built-in Git contribution target.
    Git(GitMenu),
    /// `Split & Move >` inside `EditorTitleContext`.
    EditorSplitMoveSubmenu,
    /// `Share >` inside `ExplorerContext`.
    ExplorerContextShare,
    /// `Share >` inside `EditorTitleContext`.
    EditorTitleContextShare,
    /// `Share >` inside `SCMResourceContext`.
    ScmResourceContextShare,
    /// View and sort options for the current source control provider.
    ScmViewSort,
    /// `File` top-level menubar submenu.
    MenubarFileMenu,
    /// `Edit` top-level menubar submenu.
    MenubarEditMenu,
    /// `Selection` top-level menubar submenu.
    MenubarSelectionMenu,
    /// `View` top-level menubar submenu.
    MenubarViewMenu,
    /// `Go` top-level menubar submenu.
    MenubarGoMenu,
    /// `Run` / `Debug` top-level menubar submenu.
    MenubarDebugMenu,
    /// `Terminal` top-level menubar submenu.
    MenubarTerminalMenu,
    /// `Help` top-level menubar submenu.
    MenubarHelpMenu,
    /// `Appearance` submenu under `View`.
    MenubarAppearanceMenu,
    /// `Editor Layout` submenu under `View`.
    MenubarLayoutMenu,
    /// `Preferences` / `Themes` submenu.
    MenubarPreferencesMenu,
    /// Manage > Themes.
    ThemesSubMenu,
    /// Manage > Layout Density (Modern UI).
    LayoutDensityMenu,
    /// `Panel Position` submenu.
    PanelPositionMenu,
    /// `Panel Alignment` submenu.
    PanelAlignmentMenu,
    /// Activity bar density submenu.
    ActivityBarSizeMenu,
    /// `Activity Bar Position` submenu.
    ActivityBarPositionMenu,
}

impl SubmenuId {
    /// Bucket addressed by this submenu, including the two legacy typed targets.
    #[must_use]
    pub const fn target(self) -> MenuId {
        match self {
            Self::Git(git) => MenuId::Git(git),
            Self::EditorSplitMoveSubmenu => MenuId::EditorSplitMoveSubmenu,
            _ => MenuId::Submenu(self),
        }
    }

    /// All canonical `SubmenuId` variants.
    pub const ALL: &'static [Self] = &[
        Self::Git(GitMenu::Commit),
        Self::Git(GitMenu::Changes),
        Self::Git(GitMenu::PullPush),
        Self::Git(GitMenu::Branch),
        Self::Git(GitMenu::Remotes),
        Self::Git(GitMenu::Stash),
        Self::Git(GitMenu::Tags),
        Self::Git(GitMenu::Worktrees),
        Self::EditorContextPeek,
        Self::DiffEditorViewSubmenu,
        Self::EditorRenderWhitespaceSubmenu,
        Self::MenubarNewBreakpointMenu,
        Self::MenubarRecentMenu,
        Self::MenubarShare,
        Self::MenubarSwitchEditorMenu,
        Self::MenubarSwitchGroupMenu,
        Self::EditorSplitMoveSubmenu,
        Self::ExplorerContextShare,
        Self::EditorTitleContextShare,
        Self::ScmResourceContextShare,
        Self::ScmViewSort,
        Self::MenubarFileMenu,
        Self::MenubarEditMenu,
        Self::MenubarSelectionMenu,
        Self::MenubarViewMenu,
        Self::MenubarGoMenu,
        Self::MenubarDebugMenu,
        Self::MenubarTerminalMenu,
        Self::MenubarHelpMenu,
        Self::MenubarAppearanceMenu,
        Self::MenubarLayoutMenu,
        Self::MenubarPreferencesMenu,
        Self::ThemesSubMenu,
        Self::LayoutDensityMenu,
        Self::PanelPositionMenu,
        Self::PanelAlignmentMenu,
        Self::ActivityBarPositionMenu,
        Self::ActivityBarSizeMenu,
    ];

    /// Upstream VS Code identifier string matching `submenu_id` in `ref-menus.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Git(menu) => menu.as_str(),
            Self::EditorSplitMoveSubmenu => "EditorSplitMoveSubmenu",
            Self::EditorContextPeek => "EditorContextPeek",
            Self::DiffEditorViewSubmenu => "DiffEditorViewSubmenu",
            Self::EditorRenderWhitespaceSubmenu => "EditorRenderWhitespaceSubmenu",
            Self::MenubarNewBreakpointMenu => "MenubarNewBreakpointMenu",
            Self::MenubarRecentMenu => "MenubarRecentMenu",
            Self::MenubarShare => "MenubarShare",
            Self::MenubarSwitchEditorMenu => "MenubarSwitchEditorMenu",
            Self::MenubarSwitchGroupMenu => "MenubarSwitchGroupMenu",
            Self::ExplorerContextShare => "ExplorerContextShare",
            Self::EditorTitleContextShare => "EditorTitleContextShare",
            Self::ScmResourceContextShare => "SCMResourceContextShare",
            Self::ScmViewSort => "SCMViewSort",
            Self::MenubarFileMenu => "MenubarFileMenu",
            Self::MenubarEditMenu => "MenubarEditMenu",
            Self::MenubarSelectionMenu => "MenubarSelectionMenu",
            Self::MenubarViewMenu => "MenubarViewMenu",
            Self::MenubarGoMenu => "MenubarGoMenu",
            Self::MenubarDebugMenu => "MenubarDebugMenu",
            Self::MenubarTerminalMenu => "MenubarTerminalMenu",
            Self::MenubarHelpMenu => "MenubarHelpMenu",
            Self::MenubarAppearanceMenu => "MenubarAppearanceMenu",
            Self::MenubarLayoutMenu => "MenubarLayoutMenu",
            Self::MenubarPreferencesMenu => "MenubarPreferencesMenu",
            Self::ThemesSubMenu => "ThemesSubMenu",
            Self::LayoutDensityMenu => "LayoutDensityMenu",
            Self::PanelPositionMenu => "PanelPositionMenu",
            Self::PanelAlignmentMenu => "PanelAlignmentMenu",
            Self::ActivityBarPositionMenu => "ActivityBarPositionMenu",
            Self::ActivityBarSizeMenu => "ActivityBarContext.activity.bar.size",
        }
    }

    /// Parses an upstream VS Code `SubmenuId` identifier string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ActivityBarContext.activity.bar.position" => Some(Self::ActivityBarPositionMenu),
            "PanelTitleContext.panel.position" => Some(Self::PanelPositionMenu),
            "PanelTitleContext.align.panel" => Some(Self::PanelAlignmentMenu),
            _ => Self::ALL.iter().copied().find(|id| id.as_str() == raw),
        }
    }
}

/// Single declarative menu row aligned with upstream VS Code `IMenuItem` / `ISubmenuItem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItemEntry {
    /// Target menu surface.
    pub menu_id: MenuId,
    /// Optional submenu target (when `Some`, clicking/hovering expands a nested menu).
    pub submenu_id: Option<SubmenuId>,
    /// Target command ID (empty for pure submenu headers).
    pub command_id: String,
    /// NLS localization key or fallback readable label key.
    pub title_key: String,
    /// Canonical VS Code group name (e.g. `"navigation"`, `"1_modification"`, `"9_cutcopypaste"`).
    pub group: String,
    /// Sort order within `group`.
    pub order: i32,
    /// Optional VS Code `when` context expression string.
    pub when_expr: Option<String>,
}

/// Central single-table menu registry (`actions.ts` equivalent).
#[derive(Clone, Debug, Default)]
pub struct MenuRegistry {
    entries: Vec<MenuItemEntry>,
}

impl MenuRegistry {
    /// Creates an empty [`MenuRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one entry to the registry table.
    pub fn register(&mut self, entry: MenuItemEntry) {
        if entry.submenu_id.is_some() || !entry.command_id.trim().is_empty() {
            self.entries.push(entry);
        }
    }

    /// Appends multiple entries to the registry table.
    pub fn extend(&mut self, items: impl IntoIterator<Item = MenuItemEntry>) {
        for item in items {
            self.register(item);
        }
    }

    /// Total number of registered entries across all menus.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no entries have been registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates over all raw entries targeting `menu_id` in registration order.
    pub fn entries_for(&self, menu_id: MenuId) -> impl Iterator<Item = &MenuItemEntry> {
        self.entries.iter().filter(move |e| e.menu_id == menu_id)
    }

    /// Evaluates `menu_id` against `ctx`, returning matching entries canonically sorted by
    /// VS Code group rank, group, order, and title.
    #[must_use]
    pub fn eval_menu(&self, menu_id: MenuId, ctx: WhenContext) -> Vec<&MenuItemEntry> {
        self.eval_menu_with_env(menu_id, &MenuWhenEnv::from_when_context(ctx))
    }

    /// Evaluates `menu_id` against `ctx` and partitions sorted entries into separator-delimited
    /// groups sharing the same `group` name.
    #[must_use]
    pub fn eval_menu_grouped(&self, menu_id: MenuId, ctx: WhenContext) -> Vec<Vec<&MenuItemEntry>> {
        let flat = self.eval_menu(menu_id, ctx);
        group_sorted_entries(flat)
    }

    /// Evaluates `menu_id` against the rich [`crate::menus::when_eval::MenuWhenEnv`], filtering
    /// out internal/Chat/Copilot commands and canonically sorting by group and order.
    #[must_use]
    pub fn eval_menu_with_env(
        &self,
        menu_id: MenuId,
        env: &crate::menus::when_eval::MenuWhenEnv,
    ) -> Vec<&MenuItemEntry> {
        let mut out: Vec<_> = self.visible_entries(menu_id, env).collect();
        out.sort_by(|a, b| compare_entries(a, b));
        out
    }

    pub(super) fn visible_entries<'a>(
        &'a self,
        menu_id: MenuId,
        env: &MenuWhenEnv,
    ) -> impl Iterator<Item = &'a MenuItemEntry> {
        self.entries_for(menu_id).filter(move |e| {
            !is_filtered_internal_command(&e.command_id)
                && !(menu_id == MenuId::EditorTitleContext
                    && e.command_id.starts_with("workbench.action.terminal."))
                && eval_menu_when(e.when_expr.as_deref(), env)
        })
    }

    /// Evaluates `menu_id` against `env` and partitions matching entries into separator-delimited
    /// groups sharing the same `group` name.
    #[must_use]
    pub fn eval_menu_grouped_with_env(
        &self,
        menu_id: MenuId,
        env: &crate::menus::when_eval::MenuWhenEnv,
    ) -> Vec<Vec<&MenuItemEntry>> {
        let flat = self.eval_menu_with_env(menu_id, env);
        group_sorted_entries(flat)
    }
}

fn group_sorted_entries(flat: Vec<&MenuItemEntry>) -> Vec<Vec<&MenuItemEntry>> {
    let mut groups: Vec<Vec<&MenuItemEntry>> = Vec::new();
    for entry in flat {
        let start_new = groups
            .last()
            .and_then(|g| g.last())
            .is_none_or(|prev| prev.group != entry.group);
        if start_new {
            groups.push(vec![entry]);
        } else if let Some(last) = groups.last_mut() {
            last.push(entry);
        }
    }
    groups
}

/// Evaluates an optional `when` clause against `ctx`.
/// Empty/missing clauses evaluate to `true`; unparseable expressions evaluate to `false`.
#[must_use]
pub fn when_matches(raw: Option<&str>, ctx: WhenContext) -> bool {
    eval_menu_when(raw, &MenuWhenEnv::from_when_context(ctx))
}

// platform/actions/common/menuService.ts:349–396. Stable ties retain registry order.
pub(super) fn compare_entries(a: &MenuItemEntry, b: &MenuItemEntry) -> std::cmp::Ordering {
    group_rank(&a.group)
        .cmp(&group_rank(&b.group))
        .then_with(|| a.group.cmp(&b.group))
        .then_with(|| a.order.cmp(&b.order))
        .then_with(|| a.title_key.cmp(&b.title_key))
}

fn group_rank(group: &str) -> u8 {
    if group == "navigation" {
        0
    } else if group.is_empty() {
        2
    } else {
        1
    }
}

/// Contract-test helper summarizing validated invariants of `specs/vscode-1.151.1-ref/ref-menus.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefMenuContractReport {
    /// Upstream VS Code version recorded in `ref-menus.json`.
    pub vscode_version: String,
    /// Total distinct `MenuId` buckets present in `menus`.
    pub total_menu_ids: usize,
    /// Total menu item entries across all buckets.
    pub total_entries: usize,
    /// Entries whose `command_id`/`submenu_id` came from a minified JS object spread (`...e`).
    pub unresolved_dynamic_entries: usize,
    /// Canonical `MenuId` names confirmed present in `menus`.
    pub present_canonical_menus: Vec<&'static str>,
}

fn is_suspicious_minified_command_id(id: &str) -> bool {
    if matches!(id, "cut" | "copy" | "paste" | "undo" | "redo" | "noop") {
        return false;
    }
    if id.contains('.') || id.contains(':') || id.contains('_') {
        return false;
    }
    id.len() <= 4
}

fn has_js_ast_when_artifact(when: &str) -> bool {
    when.contains(".toNegated(")
        || when.contains(".negate(")
        || when.contains("A.and(")
        || when.contains("A.or(")
        || when.contains("A.not(")
        || when.contains("A.equals(")
        || when.contains("A.notEquals(")
        || when.contains("A.has(")
        || when.contains("A.in(")
        || when.contains(".isEqualTo(")
        || when.contains(".notEqualsTo(")
}

/// Parses and validates `specs/vscode-1.151.1-ref/ref-menus.json` schema and entry invariants.
pub fn validate_ref_menus_json(val: &Value) -> Result<RefMenuContractReport, String> {
    let schema = val
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| "missing numeric schema_version".to_owned())?;
    if schema != 1 {
        return Err(format!("expected schema_version 1, got {schema}"));
    }
    let vscode_version = val
        .get("vscode_version")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing vscode_version".to_owned())?
        .to_owned();
    let source = val
        .get("source")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing source field".to_owned())?;
    if !matches!(source, "bundle_ast" | "live_dom") {
        return Err(format!("unexpected source `{source}`"));
    }
    let menus = val
        .get("menus")
        .and_then(Value::as_object)
        .ok_or_else(|| "missing menus object".to_owned())?;

    let mut total_entries = 0usize;
    let mut unresolved_dynamic_entries = 0usize;
    for (menu_name, arr_val) in menus {
        let arr = arr_val
            .as_array()
            .ok_or_else(|| format!("menu `{menu_name}` must be an array"))?;
        for (idx, item) in arr.iter().enumerate() {
            if item.get("group").and_then(Value::as_str).is_none() {
                return Err(format!("{menu_name}[{idx}]: missing string group"));
            }
            if !item.get("order").is_some_and(Value::is_number) {
                return Err(format!("{menu_name}[{idx}]: missing numeric order"));
            }
            let cmd_opt = item.get("command_id").and_then(Value::as_str).filter(|s| !s.is_empty());
            let sub_opt = item.get("submenu_id").and_then(Value::as_str).filter(|s| !s.is_empty());
            if let Some(cmd) = cmd_opt
                && is_suspicious_minified_command_id(cmd)
            {
                return Err(format!(
                    "{menu_name}[{idx}]: minified command_id `{cmd}` leaked into ref-menus.json"
                ));
            }
            if let Some(when_str) = item.get("when").and_then(Value::as_str)
                && has_js_ast_when_artifact(when_str)
            {
                return Err(format!(
                    "{menu_name}[{idx}]: unserialized JS AST `when` expression `{when_str}`"
                ));
            }
            if cmd_opt.is_none() && sub_opt.is_none() {
                unresolved_dynamic_entries += 1;
            }
            let item_src = item.get("source").and_then(Value::as_str).unwrap_or("");
            if !matches!(item_src, "bundle_ast" | "builtin_extension" | "live_dom") {
                return Err(format!("{menu_name}[{idx}]: invalid item source `{item_src}`"));
            }
            total_entries += 1;
        }
    }

    let present_canonical_menus = MenuId::ALL
        .iter()
        .filter(|id| menus.contains_key(id.as_str()))
        .map(|id| id.as_str())
        .collect();

    Ok(RefMenuContractReport {
        vscode_version,
        total_menu_ids: menus.len(),
        total_entries,
        unresolved_dynamic_entries,
        present_canonical_menus,
    })
}

/// Loads mapped canonical [`MenuItemEntry`] items from a parsed `ref-menus.json` document.
#[must_use]
pub fn load_registry_from_ref_menus(val: &Value) -> MenuRegistry {
    let mut reg = MenuRegistry::new();
    let Some(menus) = val.get("menus").and_then(Value::as_object) else {
        return reg;
    };
    for (menu_name, arr_val) in menus {
        let Some(menu_id) = MenuId::parse(menu_name) else {
            continue;
        };
        let Some(arr) = arr_val.as_array() else {
            continue;
        };
        for item in arr {
            let submenu_id = item
                .get("submenu_id")
                .and_then(Value::as_str)
                .and_then(SubmenuId::parse);
            let command_id = item
                .get("command_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let title_key = item
                .get("nls_key")
                .and_then(Value::as_str)
                .or_else(|| item.get("title").and_then(Value::as_str))
                .unwrap_or(&command_id)
                .to_owned();
            let group = item
                .get("group")
                .and_then(Value::as_str)
                .unwrap_or("navigation")
                .to_owned();
            let order = item
                .get("order")
                .and_then(Value::as_f64)
                .map_or(0, |n| n.round() as i32);
            let when_expr = item
                .get("when")
                .and_then(Value::as_str)
                .map(str::to_owned);
            reg.register(MenuItemEntry {
                menu_id,
                submenu_id,
                command_id,
                title_key,
                group,
                order,
                when_expr,
            });
        }
    }
    reg
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ref_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../specs/vscode-1.151.1-ref")
    }

    fn load_ref_json(name: &str) -> Value {
        let path = ref_dir().join(name);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("missing ref dump `{}`: {e}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("invalid JSON `{}`: {e}", path.display()))
    }

    #[test]
    fn submenu_target_roundtrips_through_both_loaders() {
        for id in SubmenuId::ALL {
            assert_eq!(MenuId::parse(id.as_str()), Some(id.target()));
            assert_eq!(SubmenuId::parse(id.as_str()), Some(*id));
        }
        let raw = serde_json::json!({"menus": {
            "PanelTitleContext": [{"submenu_id": "PanelTitleContext.align.panel", "title":"Align"}],
            "PanelAlignmentMenu": [{"command_id": "align.left", "title":"Left"}]
        }});
        for registry in [
            load_registry_from_ref_menus(&raw),
            crate::menus::load_registry_with_fallbacks(&raw, &Value::Null, &Value::Null),
        ] {
            let sub = registry.entries_for(MenuId::PanelTitleContext).next().unwrap().submenu_id.unwrap();
            assert_eq!(registry.entries_for(sub.target()).next().unwrap().command_id, "align.left");
        }
    }

    #[test]
    fn eval_menu_filters_when_expr_and_groups_canonically() {
        let mut reg = MenuRegistry::new();
        reg.extend([
            MenuItemEntry {
                menu_id: MenuId::ExplorerContext,
                submenu_id: None,
                command_id: "deleteFile".into(),
                title_key: "delete".into(),
                group: "7_modification".into(),
                order: 10,
                when_expr: None,
            },
            MenuItemEntry {
                menu_id: MenuId::ExplorerContext,
                submenu_id: None,
                command_id: "explorer.newFile".into(),
                title_key: "newFile".into(),
                group: "navigation".into(),
                order: 4,
                when_expr: Some("explorerResourceIsFolder".into()),
            },
            MenuItemEntry {
                menu_id: MenuId::ExplorerContext,
                submenu_id: None,
                command_id: "copyFilePath".into(),
                title_key: "copyPath".into(),
                group: "6_copypath".into(),
                order: 1,
                when_expr: None,
            },
            MenuItemEntry {
                menu_id: MenuId::ExplorerContext,
                submenu_id: None,
                command_id: "zLast".into(),
                title_key: "z".into(),
                group: "z_commands".into(),
                order: 1,
                when_expr: None,
            },
            MenuItemEntry {
                menu_id: MenuId::EditorTitleContext,
                submenu_id: Some(SubmenuId::EditorSplitMoveSubmenu),
                command_id: String::new(),
                title_key: "splitAndMove".into(),
                group: "5_split".into(),
                order: 15,
                when_expr: None,
            },
        ]);

        let file_ctx = WhenContext::EXPLORER_FOCUS;
        let file_groups = reg.eval_menu_grouped(MenuId::ExplorerContext, file_ctx);
        assert_eq!(file_groups.len(), 3);
        assert_eq!(file_groups[0][0].command_id, "copyFilePath");
        assert_eq!(file_groups[1][0].command_id, "deleteFile");
        assert_eq!(file_groups[2][0].command_id, "zLast");

        let tab_items = reg.eval_menu(MenuId::EditorTitleContext, WhenContext::EDITOR_FOCUS);
        assert_eq!(tab_items.len(), 1);
        assert_eq!(tab_items[0].submenu_id, Some(SubmenuId::EditorSplitMoveSubmenu));
    }

    #[test]
    fn ref_menus_contract_matches_schema_and_loads_registry() {
        let val = load_ref_json("ref-menus.json");
        let report = validate_ref_menus_json(&val).expect("ref-menus.json contract valid");
        assert_eq!(report.vscode_version, "1.151.1");
        assert!(report.total_menu_ids >= 100, "expected >= 100 MenuIds, got {}", report.total_menu_ids);
        assert!(report.total_entries >= 500, "expected >= 500 menu entries, got {}", report.total_entries);
        assert_eq!(
            report.unresolved_dynamic_entries, 0,
            "ref-menus.json must contain zero unresolved empty entries"
        );
        for required in [
            "ExplorerContext",
            "EditorTitleContext",
            "EditorSplitMoveSubmenu",
            "EditorContext",
            "TitleBarContext",
            "StatusBarContext",
            "ActivityBarContext",
            "PanelTitleContext",
            "PanelTitle",
            "TerminalInstanceContext",
            "TerminalTabContext",
            "SCMResourceContext",
            "SCMTitle",
            "MenubarMainMenu",
        ] {
            assert!(
                val["menus"].get(required).and_then(Value::as_array).is_some_and(|a| !a.is_empty()),
                "ref-menus.json missing non-empty `{required}`"
            );
        }

        let reg = load_registry_from_ref_menus(&val);
        assert!(reg.len() > 100, "loaded registry should contain canonical menu entries");
        assert!(
            reg.entries_for(MenuId::EditorTitleContext)
                .any(|e| e.submenu_id == Some(SubmenuId::EditorSplitMoveSubmenu)),
            "EditorTitleContext must include EditorSplitMoveSubmenu"
        );
    }

    #[test]
    fn ref_commands_and_core_settings_contracts_are_valid() {
        let cmds = load_ref_json("ref-commands-and-keys.json");
        assert_eq!(cmds["vscode_version"].as_str(), Some("1.151.1"));
        let cmd_arr = cmds["commands"].as_array().expect("commands array");
        assert!(cmd_arr.len() >= 1000, "expected >= 1000 commands, got {}", cmd_arr.len());
        let kb_arr = cmds["keybinding_rules"].as_array().expect("keybinding_rules array");
        assert!(kb_arr.len() >= 500, "expected >= 500 keybinding rules, got {}", kb_arr.len());

        for required_cmd in [
            "workbench.action.terminal.toggleTerminal",
            "workbench.action.terminal.split",
            "workbench.action.openGlobalKeybindings",
            "workbench.action.openSettings",
            "editor.action.clipboardCopyAction",
            "selectForCompare",
            "copyFilePath",
            "workbench.action.showCommands",
            "workbench.action.quickOpen",
            "workbench.action.togglePanel",
        ] {
            let found = cmd_arr
                .iter()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(required_cmd))
                .unwrap_or_else(|| panic!("ref-commands-and-keys.json missing `{required_cmd}`"));
            assert!(
                found.get("title").and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty()),
                "core command `{required_cmd}` must have a non-empty title"
            );
        }

        let settings = load_ref_json("ref-core-settings.json");
        assert_eq!(settings["vscode_version"].as_str(), Some("1.151.1"));
        assert_eq!(
            settings["layout_defaults"]["sideBarWidth"].as_u64(),
            Some(300),
            "upstream VS Code 1.151.1 default sideBarWidth must be 300"
        );
        assert!(
            settings["settings"].as_array().is_some_and(|a| a.len() >= 500),
            "expected >= 500 settings in ref-core-settings.json"
        );
    }
}
