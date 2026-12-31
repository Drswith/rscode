//! Unified `ViewContainerId` registry and cross-pane relocation context menu (`DRS-319`).

use cpui::{Response, Ui};
use rscode_workspace::CommandId;
use serde::{Deserialize, Serialize};

use crate::{ActivityView, PanelTab};

mod grouping;
mod relocation;

pub(crate) const FOCUS_OUTLINE: CommandId = CommandId("outline.focus");
pub(crate) const FOCUS_TIMELINE: CommandId = CommandId("timeline.focus");

/// Host workbench slot capable of docking any [`ViewContainerId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewSlot {
    /// Primary Side Bar (follows `workbench.sideBar.location`).
    PrimarySideBar,
    /// Mirror-side Secondary/Auxiliary Side Bar (strictly opposite `workbench.sideBar.location`).
    SecondarySideBar,
    /// Panel area (`workbench.panel.defaultLocation`).
    Panel,
}

impl ViewSlot {
    /// Human-readable label shown in relocation context menus.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrimarySideBar => "Primary Side Bar",
            Self::SecondarySideBar => "Secondary Side Bar",
            Self::Panel => "Panel",
        }
    }
}

/// Stable identifier decoupling built-in views and M9 extension `TreeView`s from host slots.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum ViewContainerId {
    /// File Explorer viewlet.
    Explorer,
    /// Global project search & replace viewlet.
    Search,
    /// Git Source Control viewlet.
    SourceControl,
    /// Run and Debug viewlet.
    RunAndDebug,
    /// Extensions marketplace / VSIX viewlet.
    Extensions,
    /// Document Outline symbol view (`tree-sitter` / LSP / seeded symbols).
    Outline,
    /// Git file history Timeline view (`git log --follow`).
    Timeline,
    /// Diagnostics Problems view.
    Problems,
    /// Output / Tasks log view.
    Output,
    /// Debug Console REPL view.
    DebugConsole,
    /// Integrated pure-CPU Terminal view.
    Terminal,
    /// Live pure-CPU Markdown Preview view.
    Preview,
    /// M9 extension-contributed `TreeView` identified by view ID.
    ExtensionTree(String),
}

impl ViewContainerId {
    /// Views hidden by the default `workbench.experimental.enableFrozenViews = false` setting.
    #[must_use]
    pub const fn is_frozen(&self) -> bool {
        matches!(self, Self::RunAndDebug | Self::DebugConsole | Self::ExtensionTree(_))
    }

    /// Canonical default slot restored by `Reset View Locations`.
    #[must_use]
    pub fn default_slot(&self) -> ViewSlot {
        match self {
            Self::Explorer | Self::Search | Self::SourceControl | Self::RunAndDebug
            | Self::Extensions | Self::Outline | Self::Timeline | Self::ExtensionTree(_) => ViewSlot::PrimarySideBar,
            Self::Problems | Self::Output | Self::DebugConsole | Self::Terminal => ViewSlot::Panel,
            Self::Preview => ViewSlot::SecondarySideBar,
        }
    }

    // paneCompositeBar.ts offers moves on the composite icon or tab, not its title.
    pub(crate) fn composite_location_entries(
        &self,
        menu: &mut crate::vsc_ui::VscMenuBuilder,
        current: ViewSlot,
        mut route: impl FnMut(usize, ViewRelocationAction),
    ) {
        menu.submenu("Move To", |sub| {
            for (target, label) in [
                (ViewSlot::PrimarySideBar, "Primary Side Bar"),
                (ViewSlot::SecondarySideBar, "Secondary Side Bar"),
                (ViewSlot::Panel, "Panel"),
            ] {
                if target != current {
                    route(sub.item(label).id(), ViewRelocationAction::MoveTo(target));
                }
            }
        });
        if let Some((id, action)) = self.reset_location_entry(menu, current) {
            route(id, action);
        }
    }

    pub(crate) fn reset_location_entry(
        &self,
        menu: &mut crate::vsc_ui::VscMenuBuilder,
        current: ViewSlot,
    ) -> Option<(usize, ViewRelocationAction)> {
        let home = self.default_slot();
        (current != home).then(|| (menu.item("Reset Location").id(), ViewRelocationAction::MoveTo(home)))
    }

    /// Compile-time upstream [`rscode_workspace::nls::NlsKey`] for this view container.
    #[must_use]
    pub const fn nls_key(&self) -> Option<rscode_workspace::nls::NlsKey> {
        use crate::nls::keys as nk;
        match self {
            Self::Explorer => Some(nk::VIEW_EXPLORER),
            Self::Search => Some(nk::VIEW_SEARCH),
            Self::SourceControl => Some(nk::VIEW_SCM),
            Self::RunAndDebug => Some(nk::VIEW_DEBUG),
            Self::Extensions => Some(nk::VIEW_EXTENSIONS),
            Self::Outline => Some(nk::EXPLORER_OUTLINE),
            Self::Timeline => Some(nk::EXPLORER_TIMELINE),
            Self::Problems => Some(nk::PANEL_PROBLEMS),
            Self::Output => Some(nk::PANEL_OUTPUT),
            Self::DebugConsole => Some(nk::PANEL_DEBUG_CONSOLE),
            Self::Terminal => Some(nk::PANEL_TERMINAL),
            Self::Preview | Self::ExtensionTree(_) => None,
        }
    }

    /// Zero-allocation localized title borrowed from `catalog` (English fallback when `en`).
    #[must_use]
    pub fn localized_title<'a>(&'a self, catalog: &'a rscode_workspace::nls::NlsCatalog) -> &'a str {
        if !catalog.is_empty()
            && let Some(key) = self.nls_key()
        {
            return catalog.lookup_plain(key);
        }
        self.title()
    }

    /// Sentence-case title shown in headers and tabs.
    #[must_use]
    pub fn title(&self) -> &str {
        match self { Self::ExtensionTree(id) => id.as_str(), _ => self.tooltip_label() }
    }

    /// Uppercase Classic-mode header label.
    #[must_use]
    pub fn title_upper(&self) -> &str {
        match self {
            Self::Explorer => "EXPLORER", Self::Search => "SEARCH",
            Self::SourceControl => "SOURCE CONTROL", Self::RunAndDebug => "RUN AND DEBUG",
            Self::Extensions => "EXTENSIONS", Self::Outline => "OUTLINE",
            Self::Timeline => "TIMELINE",
            Self::Problems => "PROBLEMS", Self::Output => "OUTPUT",
            Self::DebugConsole => "DEBUG CONSOLE", Self::Terminal => "TERMINAL",
            Self::Preview => "PREVIEW", Self::ExtensionTree(id) => id.as_str(),
        }
    }

    /// Codicon glyph name associated with this view container.
    #[must_use]
    pub const fn codicon(&self) -> &'static str {
        match self {
            Self::Explorer => "files", Self::Search => "search",
            Self::SourceControl => "source-control", Self::RunAndDebug => "debug-alt",
            Self::Extensions => "extensions", Self::Outline | Self::ExtensionTree(_) => "list-tree",
            Self::Timeline => "history",
            Self::Problems => "error", Self::Output => "output",
            Self::DebugConsole => "debug-console", Self::Terminal => "terminal",
            Self::Preview => "open-preview",
        }
    }

    /// Unicode fallback glyph when Codicon font is unavailable.
    #[must_use]
    pub const fn fallback_glyph(&self) -> &'static str {
        match self {
            Self::Explorer => "E", Self::Search => "S", Self::SourceControl => "G",
            Self::RunAndDebug => "D", Self::Extensions => "X", Self::Outline => "O",
            Self::Timeline => "◷",
            Self::Problems => "!", Self::Output => "≡", Self::DebugConsole => ">",
            Self::Terminal => "$", Self::Preview => "◫", Self::ExtensionTree(_) => "T",
        }
    }

    /// Static tooltip label (`&'static str`, zero-alloc for `workbench_tooltip`).
    #[must_use]
    pub const fn tooltip_label(&self) -> &'static str {
        match self {
            Self::Explorer => "Explorer",
            Self::Search => "Search",
            Self::SourceControl => "Source Control",
            Self::RunAndDebug => "Run and Debug",
            Self::Extensions => "Extensions",
            Self::Outline => "Outline",
            Self::Timeline => "Timeline",
            Self::Problems => "Problems",
            Self::Output => "Output",
            Self::DebugConsole => "Debug Console",
            Self::Terminal => "Terminal",
            Self::Preview => "Preview",
            Self::ExtensionTree(_) => "Extension View",
        }
    }

    /// Optional canonical `CommandId` bound to focusing this view container.
    #[must_use]
    pub const fn focus_command(&self) -> Option<CommandId> {
        match self {
            Self::Explorer => Some(CommandId::VIEW_EXPLORER),
            Self::Search => Some(CommandId::VIEW_SEARCH),
            Self::SourceControl => Some(CommandId::VIEW_SCM),
            Self::RunAndDebug => Some(CommandId::VIEW_DEBUG),
            Self::Extensions => Some(CommandId::VIEW_EXTENSIONS),
            Self::Problems => Some(CommandId::VIEW_PROBLEMS),
            Self::Output => Some(CommandId::TOGGLE_OUTPUT),
            Self::Terminal => Some(CommandId::TOGGLE_TERMINAL),
            Self::Outline => Some(FOCUS_OUTLINE),
            Self::Timeline => Some(FOCUS_TIMELINE),
            Self::DebugConsole
            | Self::Preview
            | Self::ExtensionTree(_) => None,
        }
    }

    /// Maps a built-in primary viewlet to [`ActivityView`].
    #[must_use]
    pub const fn to_activity_view(&self) -> Option<ActivityView> {
        match self {
            Self::Explorer => Some(ActivityView::Explorer),
            Self::Search => Some(ActivityView::Search),
            Self::SourceControl => Some(ActivityView::SourceControl),
            Self::RunAndDebug => Some(ActivityView::Debug),
            Self::Extensions => Some(ActivityView::Extensions),
            _ => None,
        }
    }

    /// Converts an [`ActivityView`] to its [`ViewContainerId`].
    #[must_use]
    pub const fn from_activity_view(view: ActivityView) -> Self {
        match view {
            ActivityView::Explorer => Self::Explorer,
            ActivityView::Search => Self::Search,
            ActivityView::SourceControl => Self::SourceControl,
            ActivityView::Debug => Self::RunAndDebug,
            ActivityView::Extensions => Self::Extensions,
        }
    }

    /// Maps a built-in panel view to [`PanelTab`].
    #[must_use]
    pub const fn to_panel_tab(&self) -> Option<PanelTab> {
        match self {
            Self::Problems => Some(PanelTab::Problems),
            Self::Output => Some(PanelTab::Output),
            Self::DebugConsole => Some(PanelTab::DebugConsole),
            Self::Terminal => Some(PanelTab::Terminal),
            _ => None,
        }
    }

    /// Converts a [`PanelTab`] to its [`ViewContainerId`].
    #[must_use]
    pub const fn from_panel_tab(tab: PanelTab) -> Self {
        match tab {
            PanelTab::Problems => Self::Problems,
            PanelTab::Output => Self::Output,
            PanelTab::DebugConsole => Self::DebugConsole,
            PanelTab::Terminal => Self::Terminal,
        }
    }

    /// Returns `true` for the 5 core Activity Bar viewlets (keeps default snapshots exact).
    #[must_use]
    pub const fn is_core_activity_bar_view(&self) -> bool {
        matches!(self, Self::Explorer | Self::Search | Self::SourceControl | Self::RunAndDebug | Self::Extensions)
    }

    /// Returns `true` when this view renders as an Activity Bar icon in `PrimarySideBar`.
    #[must_use]
    pub fn show_in_activity_bar(&self) -> bool {
        self.is_core_activity_bar_view()
            || !matches!(self, Self::Outline | Self::Timeline | Self::ExtensionTree(_))
    }
}

/// Serializable registry mapping every [`ViewContainerId`] to a host [`ViewSlot`] and order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewContainerRegistry {
    /// Ordered view containers docked inside Primary Side Bar.
    pub primary: Vec<ViewContainerId>,
    /// Ordered view containers docked inside Secondary/Auxiliary Side Bar.
    pub secondary: Vec<ViewContainerId>,
    /// Ordered view containers docked inside Panel.
    pub panel: Vec<ViewContainerId>,
    /// Currently active view inside Primary Side Bar.
    pub active_primary: ViewContainerId,
    /// Currently active view inside Secondary Side Bar (if non-empty).
    pub active_secondary: Option<ViewContainerId>,
    /// Currently active view inside Panel.
    pub active_panel: ViewContainerId,
    #[serde(default = "grouping::explorer_children")]
    pub(crate) children: Vec<(ViewContainerId, ViewContainerId)>,
    #[serde(skip)]
    pub(crate) moving_view: Option<ViewContainerId>,
    #[serde(skip)]
    pub(crate) collapsed: std::collections::HashSet<ViewContainerId>,
    /// Last synced legacy `ActivityView` (detects direct field writes like `app.activity_view = ...`).
    #[serde(skip)]
    last_synced_activity: Option<ActivityView>,
    /// Last synced legacy `PanelTab` (detects direct field writes like `app.panel_tab = ...`).
    #[serde(skip)]
    last_synced_panel: Option<PanelTab>,
    #[serde(skip)]
    pub(crate) panel_bar: PanelBar,
    #[serde(skip)]
    pub(crate) accounts_hidden: bool,
    #[serde(skip)]
    pub(crate) hidden_activity_badges: std::collections::HashSet<ViewContainerId>,
}

/// Per-window composite bar state. A focused unpinned view stays visible until switched away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PanelBar {
    pub(crate) unpinned: [bool; 4],
    pub(crate) icons: bool,
    pub(crate) badge_hidden: [bool; 4],
}

impl Default for ViewContainerRegistry {
    fn default() -> Self {
        Self::vscode_defaults()
    }
}

impl ViewContainerRegistry {
    /// Constructs the canonical default slot assignments matching untouched M1–M12 snapshots.
    #[must_use]
    pub fn vscode_defaults() -> Self {
        Self {
            primary: vec![
                ViewContainerId::Explorer,
                ViewContainerId::Search,
                ViewContainerId::SourceControl,
                ViewContainerId::Extensions,
                ViewContainerId::Outline,
                ViewContainerId::Timeline,
            ],
            secondary: vec![ViewContainerId::Preview],
            panel: vec![
                ViewContainerId::Problems,
                ViewContainerId::Output,
                ViewContainerId::Terminal,
            ],
            active_primary: ViewContainerId::Explorer,
            active_secondary: Some(ViewContainerId::Preview),
            active_panel: ViewContainerId::Terminal,
            children: grouping::explorer_children(),
            moving_view: None,
            collapsed: Default::default(),
            last_synced_activity: Some(ActivityView::Explorer),
            last_synced_panel: Some(PanelTab::Terminal),
            panel_bar: PanelBar::default(),
            accounts_hidden: false,
            hidden_activity_badges: Default::default(),
        }
    }

    /// Returns the slot currently owning `id` (falls back to `id.default_slot()`).
    #[must_use]
    pub fn slot_of(&self, id: &ViewContainerId) -> ViewSlot {
        if self.primary.contains(id) {
            ViewSlot::PrimarySideBar
        } else if self.secondary.contains(id) {
            ViewSlot::SecondarySideBar
        } else if self.panel.contains(id) {
            ViewSlot::Panel
        } else {
            id.default_slot()
        }
    }

    /// Returns the ordered slice of views currently docked in `slot`.
    #[must_use]
    pub fn views_in(&self, slot: ViewSlot) -> &[ViewContainerId] {
        match slot {
            ViewSlot::PrimarySideBar => &self.primary,
            ViewSlot::SecondarySideBar => &self.secondary,
            ViewSlot::Panel => &self.panel,
        }
    }

    /// Returns the active view currently displayed inside `slot`.
    #[must_use]
    pub fn active_view(&self, slot: ViewSlot) -> Option<&ViewContainerId> {
        match slot {
            ViewSlot::PrimarySideBar => self
                .primary
                .contains(&self.active_primary)
                .then_some(&self.active_primary)
                .or_else(|| self.primary.first()),
            ViewSlot::SecondarySideBar => self
                .active_secondary
                .as_ref()
                .filter(|id| self.secondary.contains(id))
                .or_else(|| self.secondary.first()),
            ViewSlot::Panel => self
                .panel
                .contains(&self.active_panel)
                .then_some(&self.active_panel)
                .or_else(|| self.panel.first()),
        }.map(|id| self.container_of(id))
    }

    /// Activates `id` inside whichever slot currently owns it.
    pub fn set_active(&mut self, id: &ViewContainerId) {
        let slot = self.slot_of(id);
        if !self.views_in(slot).contains(id) {
            return;
        }
        let owner = self.container_of(id).clone();
        match slot {
            ViewSlot::PrimarySideBar => self.active_primary = owner,
            ViewSlot::SecondarySideBar => self.active_secondary = Some(owner),
            ViewSlot::Panel => self.active_panel = owner,
        }
    }

    /// Reorders `id` within its owning slot to `target_index` (clamped).
    pub fn reorder_in_slot(&mut self, id: &ViewContainerId, target_index: usize) {
        let list = match self.slot_of(id) {
            ViewSlot::PrimarySideBar => &mut self.primary,
            ViewSlot::SecondarySideBar => &mut self.secondary,
            ViewSlot::Panel => &mut self.panel,
        };
        let Some(pos) = list.iter().position(|v| v == id) else {
            return;
        };
        let item = list.remove(pos);
        list.insert(target_index.min(list.len()), item);
    }

    /// Registers newly loaded M9 extension `TreeView` IDs in their default slot if absent.
    pub fn sync_extension_trees(&mut self, tree_ids: &[String]) {
        for raw in tree_ids {
            let id = ViewContainerId::ExtensionTree(raw.clone());
            if !self.primary.contains(&id)
                && !self.secondary.contains(&id)
                && !self.panel.contains(&id)
            {
                self.primary.push(id);
            }
        }
    }

    /// Adds the experimental built-ins at their canonical positions when explicitly enabled.
    pub fn enable_frozen_views(&mut self) {
        let debug = ViewContainerId::RunAndDebug;
        if !self.primary.contains(&debug) && !self.secondary.contains(&debug) && !self.panel.contains(&debug) {
            let at = self.primary.iter().position(|id| *id == ViewContainerId::Extensions).unwrap_or(self.primary.len());
            self.primary.insert(at, debug);
        }
        let console = ViewContainerId::DebugConsole;
        if !self.primary.contains(&console) && !self.secondary.contains(&console) && !self.panel.contains(&console) {
            let at = self.panel.iter().position(|id| *id == ViewContainerId::Terminal).unwrap_or(self.panel.len());
            self.panel.insert(at, console);
        }
    }

    /// Restores canonical default slots, ordering, and active views.
    pub fn reset_defaults(&mut self) {
        *self = Self::vscode_defaults();
    }

    /// Syncs direct mutations to legacy `activity_view` / `panel_tab` fields into the registry.
    pub fn sync_from_legacy_fields(&mut self, av: ActivityView, pt: PanelTab) {
        if self.last_synced_activity != Some(av) {
            self.set_active(&ViewContainerId::from_activity_view(av));
            self.last_synced_activity = Some(av);
        }
        if self.last_synced_panel != Some(pt) {
            self.set_active(&ViewContainerId::from_panel_tab(pt));
            self.last_synced_panel = Some(pt);
        }
    }

    /// Marks the current legacy fields as already synchronized with this registry.
    pub fn mark_legacy_synced(&mut self, av: ActivityView, pt: PanelTab) {
        self.last_synced_activity = Some(av);
        self.last_synced_panel = Some(pt);
    }

    /// Ensures all built-in views are present without duplication after loading a session.
    pub fn ensure_builtins_present(&mut self) {
        for builtin in [
            ViewContainerId::Explorer, ViewContainerId::Search, ViewContainerId::SourceControl,
            ViewContainerId::Extensions, ViewContainerId::Outline,
            ViewContainerId::Timeline,
            ViewContainerId::Problems, ViewContainerId::Output,
            ViewContainerId::Terminal, ViewContainerId::Preview,
        ] {
            if !self.primary.contains(&builtin) && !self.secondary.contains(&builtin) && !self.panel.contains(&builtin) {
                match builtin.default_slot() {
                    ViewSlot::PrimarySideBar => self.primary.push(builtin),
                    ViewSlot::SecondarySideBar => self.secondary.push(builtin),
                    ViewSlot::Panel => self.panel.push(builtin),
                }
            }
        }
        self.normalize_groups();
        if !self.primary.contains(&self.active_primary) && let Some(first) = self.primary.first() {
            self.active_primary = first.clone();
        }
        if self.active_secondary.as_ref().is_none_or(|id| !self.secondary.contains(id)) {
            self.active_secondary = self.secondary.first().cloned();
        }
        if !self.panel.contains(&self.active_panel) && let Some(first) = self.panel.first() {
            self.active_panel = first.clone();
        }
    }
}

impl crate::WorkbenchApp {
    pub(crate) fn view_container_visible(&self, id: &ViewContainerId) -> bool {
        !id.is_frozen() || self.resolved_settings().workbench_enable_frozen_views()
    }
}

/// Action emitted by a view container relocation context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewRelocationAction {
    /// No menu selection made.
    None,
    /// Move the target view into `slot`.
    MoveTo(ViewSlot),
    /// Restore all views to canonical default locations.
    ResetLocations,
}

/// Zero-allocation drag state tracking an in-flight header/tab relocation drag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewDragState {
    /// View currently being dragged, if any.
    pub dragging: Option<ViewContainerId>,
    /// Pointer position where press started.
    pub start_pos: (f32, f32),
    /// Whether the pointer has moved beyond the drag threshold (`8px`).
    pub active: bool,
}

/// Renders the right-click relocation context menu attached to a view header, tab, or Activity Bar item.
pub(crate) fn render_view_relocation_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    current_slot: ViewSlot,
) -> ViewRelocationAction {
    let mut routes: Vec<(usize, ViewRelocationAction)> = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, resp, |menu| {
        relocation_entries(menu, current_slot, &mut routes);
    });
    if let Some(target_id) = chosen
        && let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == target_id)
    {
        act
    } else {
        ViewRelocationAction::None
    }
}

pub(crate) fn relocation_entries(menu: &mut crate::vsc_ui::VscMenuBuilder, current_slot: ViewSlot,
    routes: &mut Vec<(usize, ViewRelocationAction)>,
) {
        for (target, label) in [
            (ViewSlot::PrimarySideBar, "Move View to Primary Side Bar"),
            (
                ViewSlot::SecondarySideBar,
                "Move View to Secondary Side Bar",
            ),
            (ViewSlot::Panel, "Move View to Panel"),
        ] {
            let id = menu.item(label).disabled(current_slot == target).id();
            routes.push((id, ViewRelocationAction::MoveTo(target)));
        }
        menu.separator();
        routes.push((
            menu.item("Reset View Locations").id(),
            ViewRelocationAction::ResetLocations,
        ));
}
