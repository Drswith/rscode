//! Explorer default `PaneView` vertical accordion stack (`ADR-0005` Decision F, `DRS-328`):
//! `Open Editors` (optional, hidden by default) + `Folders` + `Outline` + `Timeline`.

use std::collections::BTreeMap;

use cpui::{Response, Style, Ui};
use rscode_workspace::WorkspaceIndex;

use super::multi_root::render_multi_root_explorer_tree;
use super::open_editors::render_open_editors_pane;
use super::toolbar::{ExplorerHeaderToolbarAction, render_explorer_header_toolbar};
use super::tree::{ExplorerAction, render_explorer_tree, render_explorer_tree_compact};
use crate::editor_groups::EditorGroup;
use crate::outline_view::{self, render_outline_toolbar};
use crate::timeline_view::{self, render_timeline_toolbar};
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
use crate::vsc_ui::{
    PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack, VscPaneStackState,
    vsc_dropdown_menu,
};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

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
            Self::Outline => 64.0,
            Self::Timeline => 64.0,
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
            ratios: [0.18, 0.56, 0.24, 0.20],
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

    /// Sets the proportional height ratio for `pane` (clamped positive).
    pub fn set_ratio(&mut self, pane: ExplorerPaneId, ratio: f32) {
        self.ratios[pane as usize] = ratio.clamp(0.05, 10.0);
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

/// Renders the Explorer header `...` dropdown menu toggling visibility of all 4 panes.
pub fn render_explorer_header_more_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    panes: &mut ExplorerPaneState,
) {
    let mut routes = [(0_usize, ExplorerPaneId::Folders); 4];
    let chosen = vsc_dropdown_menu(ui, trigger, |menu| {
        for (i, pane) in ExplorerPaneId::ALL.into_iter().enumerate() {
            let id = menu
                .item(pane.menu_label())
                .checked(panes.is_visible(pane))
                .id();
            routes[i] = (id, pane);
        }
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

/// Renders Explorer's vertical `PaneView` accordion stack with zero steady-frame allocations.
pub(crate) fn render_explorer_pane_stack(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let outline_in_primary =
        app.view_containers.slot_of(&ViewContainerId::Outline) == ViewSlot::PrimarySideBar;
    let timeline_in_primary =
        app.view_containers.slot_of(&ViewContainerId::Timeline) == ViewSlot::PrimarySideBar;

    let mut docked = [ExplorerPaneId::Folders; 4];
    let count = app
        .explorer_panes
        .docked_panes(outline_in_primary, timeline_in_primary, &mut docked);

    if count == 0 {
        let muted = to_cpui_color(app.colors.tab_inactive_fg);
        ui.container(Style::column().fill().p(12)).children(|ui| {
            ui.text("No Explorer panes visible. Use ... to show panes.")
                .text_sm()
                .text_color(muted);
        });
        return;
    }

    // Copy workspace / folder title onto a stack buffer (zero steady-frame heap allocations).
    let mut title_buf = [0u8; 64];
    let folders_title = app.write_explorer_workspace_header(&mut title_buf);

    let mut descriptors = [PaneDescriptor {
        key: "",
        title: "",
        expanded: false,
        ratio: 0.25,
        min_body_h: 44.0,
    }; 4];
    let is_modern = app.shell_metrics.is_modern();
    let nls = std::sync::Arc::clone(&app.nls_catalog);
    for (i, &pane) in docked[..count].iter().enumerate() {
        let title = if pane == ExplorerPaneId::Folders {
            folders_title
        } else if !nls.is_empty()
            && let Some(key) = pane.nls_key()
        {
            nls.lookup_plain(key)
        } else if is_modern {
            pane.menu_label()
        } else {
            pane.header_label()
        };
        descriptors[i] = PaneDescriptor {
            key: pane.key(),
            title,
            expanded: app.explorer_panes.is_expanded(pane),
            ratio: app.explorer_panes.ratio(pane),
            min_body_h: pane.min_body_height(),
        };
    }

    let colors = PaneStackColors {
        header_bg: to_cpui_color(app.colors.side_bar_bg),
        header_fg: to_cpui_color(app.colors.side_bar_fg),
        header_border: to_cpui_color(app.colors.side_bar_border),
        // `paneview.css` defines no background tint on `.pane-header:hover`.
        header_hover_bg: to_cpui_color(app.colors.side_bar_bg),
        chevron_fg: to_cpui_color(app.colors.tab_inactive_fg),
        sash_hover_border: to_cpui_color(app.colors.focus_border),
        show_header_border: true,
    };

    let mut stack_state = app.explorer_panes.stack;
    let mut pending_reloc: Option<(ViewContainerId, ViewRelocationAction)> = None;
    let mut pending_outline_jump: Option<u32> = None;
    let mut pending_explorer_act = ExplorerAction::None;
    let mut pending_toolbar_act = ExplorerHeaderToolbarAction::None;
    let mut pending_timeline_refresh = false;
    let when_ctx = app.when_context();

    let event = VscPaneStack::show(
        ui,
        app,
        &mut stack_state,
        &descriptors[..count],
        colors,
        |app, ui, expanded, color| {
            let icons = if app.is_dark_theme {
                &app.icon_theme_dark
            } else {
                &app.icon_theme_light
            };
            let chev = if expanded {
                "chevron-down"
            } else {
                "chevron-right"
            };
            let fallback = if expanded { "▾" } else { "▸" };
            render_codicon(ui, icons, app.font_kinds, chev, fallback, 12.0, color);
        },
        |app, ui, idx, hovered| {
            let icons = if app.is_dark_theme {
                &app.icon_theme_dark
            } else {
                &app.icon_theme_light
            };
            match docked[idx] {
                ExplorerPaneId::Folders => {
                    let ptr_in_folders = ui.pointer().is_some_and(|(px, py)| {
                        app.explorer_panes.stack.header_rects[idx].contains(px, py)
                            || app.explorer_panes.stack.body_rects[idx].contains(px, py)
                    });
                    let explorer_focused = crate::focus_zone::current_focus_zone()
                        == crate::focus_zone::FocusZone::Explorer;
                    if hovered || ptr_in_folders || explorer_focused {
                        let act = render_explorer_header_toolbar(
                            ui,
                            &app.colors,
                            icons,
                            app.font_kinds,
                            &app.keymap,
                            when_ctx,
                        );
                        if act != ExplorerHeaderToolbarAction::None {
                            pending_toolbar_act = act;
                        }
                    }
                }
                ExplorerPaneId::Outline
                    if hovered
                        || app.explorer_panes.is_expanded(ExplorerPaneId::Outline)
                        || app.outline_state.filter_visible =>
                {
                    render_outline_toolbar(
                        ui,
                        &mut app.outline_state,
                        &app.colors,
                        icons,
                        app.font_kinds,
                        &app.keymap,
                        when_ctx,
                    );
                }
                ExplorerPaneId::Timeline
                    if hovered
                        && app.explorer_panes.is_expanded(ExplorerPaneId::Timeline)
                        && render_timeline_toolbar(ui, &app.colors, icons, app.font_kinds) =>
                {
                    pending_timeline_refresh = true;
                }
                _ => {}
            }
        },
        |app, ui, idx, hdr_resp| {
            if let Some(vc_id) = docked[idx].view_container_id() {
                if let Some(target) = crate::view_host::track_view_drag_free(
                    &mut app.view_drag,
                    &app.last_layout,
                    ui,
                    &vc_id,
                    hdr_resp,
                    ViewSlot::PrimarySideBar,
                ) {
                    pending_reloc = Some((vc_id.clone(), ViewRelocationAction::MoveTo(target)));
                }
                let act = render_view_relocation_menu(ui, hdr_resp, ViewSlot::PrimarySideBar);
                if act != ViewRelocationAction::None {
                    pending_reloc = Some((vc_id, act));
                }
            }
        },
        |app, ui, idx, _body_h| match docked[idx] {
            ExplorerPaneId::OpenEditors => {
                render_open_editors_pane(app, ui);
            }
            ExplorerPaneId::Folders => {
                if app.multi_root.workspace.roots().len() >= 2 {
                    render_multi_root_explorer_tree(app, ui);
                } else {
                    pending_explorer_act = render_single_root_folders_pane(app, ui, when_ctx, nls.as_ref());
                }
            }
            ExplorerPaneId::Outline => {
                if let Some(line_1) = outline_view::render_outline_pane(app, ui) {
                    pending_outline_jump = Some(line_1);
                }
            }
            ExplorerPaneId::Timeline => {
                timeline_view::render_timeline_pane(app, ui);
            }
        },
    );

    app.explorer_panes.stack = stack_state;

    match event {
        PaneStackEvent::None => {}
        PaneStackEvent::ToggleExpanded(idx) => {
            if pending_toolbar_act == ExplorerHeaderToolbarAction::None && idx < count {
                app.explorer_panes.toggle_expanded(docked[idx]);
            }
        }
        PaneStackEvent::ResizedPair {
            upper,
            lower,
            upper_ratio,
            lower_ratio,
        } => {
            if upper < count && lower < count {
                app.explorer_panes.set_ratio(docked[upper], upper_ratio);
                app.explorer_panes.set_ratio(docked[lower], lower_ratio);
            }
        }
    }

    if pending_toolbar_act != ExplorerHeaderToolbarAction::None {
        app.apply_explorer_header_toolbar_action(pending_toolbar_act);
    }
    if pending_explorer_act != ExplorerAction::None {
        app.apply_explorer_action(pending_explorer_act, ui);
    }
    if let Some(line_1) = pending_outline_jump {
        app.goto_line_in_active_tab(line_1, Some(1));
    }
    if pending_timeline_refresh {
        app.refresh_timeline_history();
    }
    if let Some((vc_id, reloc)) = pending_reloc {
        app.apply_view_relocation_action(&vc_id, reloc);
    }
}

fn render_single_root_folders_pane(
    app: &mut WorkbenchApp,
    ui: &mut Ui<'_>,
    when_ctx: rscode_workspace::WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    if super::filter::filter_shortcut_pressed(ui) {
        let expanded = app
            .workspace_index
            .as_ref()
            .map(WorkspaceIndex::expanded_paths)
            .unwrap_or_default();
        app.explorer_panes
            .ux
            .filter
            .open_overlay(expanded, app.explorer_panes.ux.scroll_y);
    }
    if let Some(index) = app.workspace_index.as_ref() {
        app.explorer_panes.ux.sync_filter_cache(index);
    }
    let match_count = app.explorer_panes.ux.cached_filtered_rows.len();
    let overlay_act = super::filter::render_tree_filter_overlay(
        ui,
        &mut app.explorer_panes.ux.filter,
        match_count,
        &app.colors,
        icons,
        app.font_kinds,
    );
    match overlay_act {
        super::filter::FilterOverlayAction::None => {}
        super::filter::FilterOverlayAction::ToggleMode => {
            app.explorer_panes.ux.filter.mode = app.explorer_panes.ux.filter.mode.toggle();
        }
        super::filter::FilterOverlayAction::CloseAndRestore => {
            let (saved_exp, saved_scroll) = app.explorer_panes.ux.filter.close_and_restore();
            app.explorer_panes.ux.invalidate_filter_cache();
            if let (Some(paths), Some(index)) = (saved_exp, app.workspace_index.as_mut()) {
                index.set_expanded_paths(paths);
            }
            if let Some(sy) = saved_scroll {
                app.explorer_panes.ux.scroll_y = sy;
            }
        }
    }

    let active_path = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map(|t| t.rel_path.as_path());
    let diag_map = if app.problems_decorations_enabled {
        app.diagnostics.explorer_severities()
    } else {
        &app.empty_diagnostics_map
    };

    if let Some(index) = app.workspace_index.as_ref() {
        let use_filtered = app.explorer_panes.ux.filter.open
            && app.explorer_panes.ux.filter.mode == super::filter::TreeFilterMode::Filter
            && !app.explorer_panes.ux.filter.query.trim().is_empty();
        if !app.explorer_panes.ux.compact_folders && !use_filtered {
            app.explorer_panes
                .ux
                .ensure_uncollapsed_cache(index.visible_tree_rows());
        }
        let mut owned_cached = Vec::new();
        let using_filtered_buf = use_filtered;
        let using_uncollapsed_buf = !use_filtered && !app.explorer_panes.ux.compact_folders;
        if using_filtered_buf {
            owned_cached = std::mem::take(&mut app.explorer_panes.ux.cached_filtered_rows);
        } else if using_uncollapsed_buf {
            owned_cached = std::mem::take(&mut app.explorer_panes.ux.cached_flat_uncollapsed);
        }
        let rows: &[rscode_workspace::CompactTreeRow] = if using_filtered_buf || using_uncollapsed_buf {
            &owned_cached
        } else {
            index.compact_tree_rows()
        };
        if app.explorer_inline.is_none() && !app.explorer_panes.ux.filter.open {
            app.explorer_panes.ux.poll_segment_keys(ui, rows);
            if app.explorer_panes.ux.focused_row_idx.is_some()
                && let Some(prefix) = app
                    .explorer_panes
                    .ux
                    .type_nav
                    .poll_ui(ui, std::time::Instant::now())
                && let Some(hit) = super::filter::find_type_nav_match(
                    rows.iter().map(|r| r.name.as_str()),
                    &prefix,
                )
            {
                app.explorer_panes.ux.focused_row_idx = Some(hit);
                app.explorer_panes.ux.focused_node_id = Some(rows[hit].node_id);
                app.explorer_panes.ux.focused_segment_idx =
                    rows[hit].segments.len().saturating_sub(1);
                crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
            }
        }
        let act = render_explorer_tree_compact(
            ui,
            rows,
            &mut app.explorer_panes.ux,
            active_path,
            diag_map,
            &mut app.explorer_inline,
            &app.active_theme,
            icons,
            &app.icon_bitmaps,
            app.font_kinds,
            &app.keymap,
            when_ctx,
            Some(&app.extensions),
            nls,
        );
        if using_filtered_buf {
            app.explorer_panes.ux.cached_filtered_rows = owned_cached;
        } else if using_uncollapsed_buf {
            app.explorer_panes.ux.cached_flat_uncollapsed = owned_cached;
        }
        return act;
    }

    render_explorer_tree(
        ui,
        None,
        &app.explorer_nodes,
        active_path,
        diag_map,
        &mut app.explorer_inline,
        &app.active_theme,
        icons,
        &app.icon_bitmaps,
        app.font_kinds,
        &app.keymap,
        when_ctx,
        Some(&app.extensions),
        nls,
    )
}
