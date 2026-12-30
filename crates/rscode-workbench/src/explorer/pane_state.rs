//! Explorer `PaneView` accordion identifiers, defaults, and session persistence state.
//!
//! Extracted from `explorer/pane_stack.rs` so each module stays under 600 lines.

use std::collections::BTreeMap;

use cpui::{Response, Ui};

use crate::view_containers::{ViewContainerId, ViewContainerRegistry};
use crate::vsc_ui::{VscMenuBuilder, VscPaneStackState, vsc_dropdown_menu};

/// Canonical panes hosted inside the Explorer Primary Side Bar accordion stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ExplorerPaneId {
    /// Optional list of open editors across groups (hidden by default; toggled in `...` menu).
    OpenEditors = 0,
    /// Workspace folder tree (visible and expanded by default).
    Folders = 1,
    /// Embedded nested `Outline` symbol tree (docked in Explorer unless relocated).
    Outline = 2,
    /// Embedded background `git log --follow` `Timeline` pane (docked in Explorer unless relocated).
    Timeline = 3,
}

impl ExplorerPaneId {
    /// Canonical vertical display order matching VS Code `1.151.1`.
    pub const ALL: [Self; 4] = [
        Self::OpenEditors,
        Self::Folders,
        Self::Outline,
        Self::Timeline,
    ];

    /// Stable persistence key stored in `session.rs`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::OpenEditors => "open_editors",
            Self::Folders => "folders",
            Self::Outline => "outline",
            Self::Timeline => "timeline",
        }
    }

    /// Parses a persisted pane key back into [`ExplorerPaneId`].
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "open_editors" => Some(Self::OpenEditors),
            "folders" => Some(Self::Folders),
            "outline" => Some(Self::Outline),
            "timeline" => Some(Self::Timeline),
            _ => None,
        }
    }

    /// Compile-time upstream [`rscode_workspace::nls::NlsKey`] for this pane.
    #[must_use]
    pub const fn nls_key(self) -> Option<rscode_workspace::nls::NlsKey> {
        use crate::nls::keys as nk;
        match self {
            Self::OpenEditors => Some(nk::EXPLORER_OPEN_EDITORS),
            Self::Folders => None,
            Self::Outline => Some(nk::EXPLORER_OUTLINE),
            Self::Timeline => Some(nk::EXPLORER_TIMELINE),
        }
    }

    /// Menu label shown inside the Explorer header `...` visibility menu.
    #[must_use]
    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::OpenEditors => "Open Editors",
            Self::Folders => "Folders",
            Self::Outline => "Outline",
            Self::Timeline => "Timeline",
        }
    }

    /// Uppercase `22px` accordion header label fallback.
    #[must_use]
    pub const fn header_label(self) -> &'static str {
        match self {
            Self::OpenEditors => "OPEN EDITORS",
            Self::Folders => "FOLDERS",
            Self::Outline => "OUTLINE",
            Self::Timeline => "TIMELINE",
        }
    }

    /// Minimum body height when expanded (logical pixels).
    #[must_use]
    pub const fn min_body_height(self) -> f32 {
        match self {
            Self::OpenEditors => 44.0,
            Self::Folders => 64.0,
            Self::Outline | Self::Timeline => 120.0, // paneview.ts: vertical minimumBodySize
        }
    }

    /// Associated relocatable [`ViewContainerId`], if this pane can be detached from Explorer.
    #[must_use]
    pub const fn view_container_id(self) -> Option<ViewContainerId> {
        match self {
            Self::OpenEditors | Self::Folders => None,
            Self::Outline => Some(ViewContainerId::Outline),
            Self::Timeline => Some(ViewContainerId::Timeline),
        }
    }
}

/// Persisted + runtime state for Explorer's vertical `PaneView` accordion stack.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerPaneState {
    visible: [bool; 4],
    expanded: [bool; 4],
    ratios: [f32; 4],
    /// Reusable stack layout/drag runtime state (zero heap allocations).
    pub stack: VscPaneStackState,
    /// Explorer compact-folder, segment focus, `TypeNavigation`, and filter overlay state.
    pub ux: super::compact::ExplorerUxState,
}

impl Default for ExplorerPaneState {
    fn default() -> Self {
        Self::vscode_defaults()
    }
}

impl ExplorerPaneState {
    /// Canonical VS Code Explorer stack defaults:
    /// `Folders` + `Outline` + `Timeline` visible (`Folders` expanded, `Outline`/`Timeline` collapsed),
    /// `Open Editors` hidden until toggled via the Explorer `...` menu.
    #[must_use]
    pub fn vscode_defaults() -> Self {
        Self {
            visible: [false, true, true, true],
            expanded: [true, true, false, false],
            // splitview.ts onViewChange: initially collapsed panes first open at their minimum.
            ratios: [0.18, 0.56, 0.0, 0.0],
            stack: VscPaneStackState::default(),
            ux: super::compact::ExplorerUxState::new(),
        }
    }

    /// Returns whether `pane` is marked visible inside the Explorer `...` menu.
    #[must_use]
    pub fn is_visible(&self, pane: ExplorerPaneId) -> bool {
        self.visible[pane as usize]
    }

    /// Sets visibility for `pane`.
    pub fn set_visible(&mut self, pane: ExplorerPaneId, visible: bool) {
        self.visible[pane as usize] = visible;
    }

    /// Toggles visibility for `pane`.
    pub fn toggle_visible(&mut self, pane: ExplorerPaneId) {
        let i = pane as usize;
        self.visible[i] = !self.visible[i];
    }

    /// Returns whether `pane` is expanded.
    #[must_use]
    pub fn is_expanded(&self, pane: ExplorerPaneId) -> bool {
        self.expanded[pane as usize]
    }

    /// Sets expansion state for `pane`.
    pub fn set_expanded(&mut self, pane: ExplorerPaneId, expanded: bool) {
        self.expanded[pane as usize] = expanded;
    }

    /// Toggles expansion state for `pane`.
    pub fn toggle_expanded(&mut self, pane: ExplorerPaneId) {
        let i = pane as usize;
        self.expanded[i] = !self.expanded[i];
    }

    /// Returns the proportional height ratio for `pane`.
    #[must_use]
    pub fn ratio(&self, pane: ExplorerPaneId) -> f32 {
        self.ratios[pane as usize]
    }

    /// A zero Outline or Timeline ratio preserves the initial minimum across session restores.
    pub fn set_ratio(&mut self, pane: ExplorerPaneId, ratio: f32) {
        self.ratios[pane as usize] = if matches!(pane, ExplorerPaneId::Outline | ExplorerPaneId::Timeline)
            && ratio == 0.0
        {
            0.0
        } else {
            ratio.clamp(0.05, 10.0)
        };
    }

    /// Returns the visible panes currently docked inside Explorer (zero heap allocation).
    pub fn docked_panes(
        &self,
        outline_in_primary: bool,
        timeline_in_primary: bool,
        out: &mut [ExplorerPaneId; 4],
    ) -> usize {
        let mut count = 0_usize;
        for pane in ExplorerPaneId::ALL {
            if !self.is_visible(pane) {
                continue;
            }
            match pane {
                ExplorerPaneId::Outline if !outline_in_primary => continue,
                ExplorerPaneId::Timeline if !timeline_in_primary => continue,
                _ => {}
            }
            out[count] = pane;
            count += 1;
        }
        count
    }

    /// Finds the rendered visible ordinal for `pane`, if currently docked in Explorer.
    #[must_use]
    pub fn visible_ordinal(
        &self,
        pane: ExplorerPaneId,
        outline_in_primary: bool,
        timeline_in_primary: bool,
    ) -> Option<usize> {
        let mut docked = [ExplorerPaneId::Folders; 4];
        let count = self.docked_panes(outline_in_primary, timeline_in_primary, &mut docked);
        docked[..count].iter().position(|p| *p == pane)
    }

    /// Exports persistence maps (`pane_ratios`, `pane_expanded`, `pane_visible`) for `session.rs`.
    #[must_use]
    pub fn to_session_maps(
        &self,
    ) -> (
        BTreeMap<String, f32>,
        BTreeMap<String, bool>,
        BTreeMap<String, bool>,
    ) {
        let mut ratios = BTreeMap::new();
        let mut expanded = BTreeMap::new();
        let mut visible = BTreeMap::new();
        for pane in ExplorerPaneId::ALL {
            let k = pane.key().to_owned();
            ratios.insert(k.clone(), self.ratio(pane));
            expanded.insert(k.clone(), self.is_expanded(pane));
            visible.insert(k, self.is_visible(pane));
        }
        (ratios, expanded, visible)
    }

    /// Applies persisted maps loaded from `session.rs` (missing keys preserve defaults).
    pub fn apply_session_maps(
        &mut self,
        ratios: &BTreeMap<String, f32>,
        expanded: &BTreeMap<String, bool>,
        visible: &BTreeMap<String, bool>,
    ) {
        for (k, v) in ratios {
            if let Some(id) = ExplorerPaneId::from_key(k) {
                self.set_ratio(id, *v);
            }
        }
        for (k, v) in expanded {
            if let Some(id) = ExplorerPaneId::from_key(k) {
                self.set_expanded(id, *v);
            }
        }
        for (k, v) in visible {
            if let Some(id) = ExplorerPaneId::from_key(k) {
                self.set_visible(id, *v);
            }
        }
    }
}

#[test]
fn initially_collapsed_panes_can_share_and_resize_without_folders() {
    use crate::WorkbenchApp;
    use cpui_test::{Harness, Setup};
    use ExplorerPaneId::{Folders, Outline, Timeline};

    let mut app = WorkbenchApp::default();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.explorer_panes.set_expanded(Folders, false);
    app.explorer_panes.set_expanded(Outline, true);
    app.explorer_panes.set_expanded(Timeline, true);
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts), app);
    h.frame();
    h.frame();
    h.settle();
    let old = h.app.explorer_panes.stack;
    assert_eq!(old.body_rects[1].h, old.body_rects[2].h);
    let sash = old.sash_rects[1].unwrap();
    let from = (sash.x + 40., sash.y + sash.h / 2.);
    h.drag_at(from, (from.0, from.1 - 40.));
    h.settle();
    let resized = h.app.explorer_panes.stack;
    assert!((resized.body_rects[2].h - old.body_rects[2].h - 40.).abs() < 1.);
}

impl crate::WorkbenchApp {
    pub(crate) fn explorer_has_folders(&self) -> bool {
        self.workspace_index.is_some() || !self.multi_root.workspace.roots().is_empty()
    }
}

impl ExplorerPaneState {
    // viewDescriptorService.ts: the pane and container menus share the same preconditions.
    pub(crate) fn visibility_entries(
        &self,
        menu: &mut VscMenuBuilder,
        views: &ViewContainerRegistry,
        has_folders: bool,
        header: Option<ExplorerPaneId>,
    ) -> Vec<(usize, ExplorerPaneId)> {
        use ExplorerPaneId::Folders;
        let docked = ExplorerPaneId::ALL.into_iter().filter(|p| {
            p.view_container_id()
                .is_none_or(|id| views.container_of(&id) == &ViewContainerId::Explorer)
        });
        let single = docked.clone().filter(|&p| self.is_visible(p)).count() <= 1;
        let label = |pane: ExplorerPaneId| {
            if pane == Folders && !has_folders {
                "No Folder Opened"
            } else {
                pane.menu_label()
            }
        };
        let mut routes = Vec::new();
        let mut add = |menu: &mut VscMenuBuilder, pane, hide| {
            let visible = self.is_visible(pane);
            // An older session may have hidden Folders. Allow restoring it once.
            let disabled = visible && (single || (pane == Folders && has_folders));
            let item = if hide {
                menu.item(format!("Hide '{}'", label(pane)))
            } else {
                menu.item(label(pane)).checked(visible)
            };
            let id = item.disabled(disabled).id();
            if !disabled {
                routes.push((id, pane));
            }
        };
        if let Some(pane) = header {
            add(menu, pane, true);
            menu.separator();
        }
        for pane in docked {
            add(menu, pane, false);
        }
        routes
    }
}

/// Renders the Explorer header `...` dropdown with the panes currently docked here.
pub fn render_explorer_header_more_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    panes: &mut ExplorerPaneState,
    views: &ViewContainerRegistry,
    has_folders: bool,
) {
    let mut routes = Vec::new();
    let chosen = vsc_dropdown_menu(ui, trigger, |menu| {
        routes = panes.visibility_entries(menu, views, has_folders, None);
    });
    if let Some(target_id) = chosen {
        for (id, pane) in routes {
            if id == target_id {
                panes.toggle_visible(pane);
                break;
            }
        }
    }
}
