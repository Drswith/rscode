//! Pure 6-axis orthogonal layout configuration types, constants, and `WorkbenchRects`
//! container (`DRS-318`, `ADR-0004` Decision D).

use cpui::Rect;

use crate::sash::{
    DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH, SashAxis, SashId,
};

/// Title bar fixed height in logical pixels (`specs/vscode-1.151.1-ref/ref-dom-boxes.json`).
pub const TITLE_BAR_HEIGHT: f32 = 35.0;
/// Classic Status bar fixed height in logical pixels.
pub const STATUS_BAR_HEIGHT: f32 = 22.0;
/// Modern UI Status bar fixed height in logical pixels (`specs/vscode-1.151.1-ref/ref-dom-boxes.json`).
pub const STATUS_BAR_MODERN_HEIGHT: f32 = 28.0;
/// Modern horizontal Activity Bar height (part.ts:389) when docked `top` or `bottom` inside Primary Side Bar.
pub const ACTIVITY_BAR_ROW_HEIGHT: f32 = crate::vsc_ui::PANEL_HEADER_MODERN_HEIGHT;
/// Default Secondary/Auxiliary Side Bar width in logical pixels (`ref-core-settings.json`).
pub const DEFAULT_AUXILIARY_BAR_WIDTH: f32 = 300.0;
/// Grid width including margins (layout.ts:3994, PANEL_LAST_NON_MAXIMIZED_WIDTH).
pub const DEFAULT_PANEL_WIDTH: f32 = 300.0;
/// Minimum Primary/Auxiliary Side Bar width in logical pixels.
pub const MIN_SIDE_BAR_WIDTH: f32 = 170.0;
/// Maximum Primary/Auxiliary Side Bar width in logical pixels.
pub const MAX_SIDE_BAR_WIDTH: f32 = 520.0;
/// Minimum horizontal Panel height (`bottom` / `top`).
pub const MIN_PANEL_HEIGHT: f32 = 100.0;
/// Maximum horizontal Panel height (`bottom` / `top`).
pub const MAX_PANEL_HEIGHT: f32 = 480.0;
/// Minimum vertical Panel width (`left` / `right`).
pub const MIN_PANEL_WIDTH: f32 = 180.0;
/// Maximum vertical Panel width (`left` / `right`).
pub const MAX_PANEL_WIDTH: f32 = 520.0;
/// Minimum editor area width preserved when clamping sidebars/side panels.
pub const MIN_EDITOR_WIDTH: f32 = 120.0;
/// Minimum editor area height preserved when clamping top/bottom panel.
pub const MIN_EDITOR_HEIGHT: f32 = 100.0;
/// Maximum editor column width when `Centered Layout` is active.
pub const CENTERED_EDITOR_MAX_WIDTH: f32 = 860.0;

/// Axis 1: `workbench.activityBar.location`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ActivityBarLocation {
    /// Vertical strip along the outer edge of the Primary Side Bar.
    #[default]
    Default,
    /// Horizontal strip docked at the top row of the Primary Side Bar.
    Top,
    /// Horizontal strip docked at the bottom row of the Primary Side Bar.
    Bottom,
    /// Activity Bar hidden.
    Hidden,
}

impl ActivityBarLocation {
    /// Parses a setting value (falls back to `Default`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "hidden" => Self::Hidden,
            _ => Self::Default,
        }
    }

    /// Canonical VS Code setting string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Hidden => "hidden",
        }
    }
}

/// Axis 2: `workbench.sideBar.location`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SideBarLocation {
    /// Primary Side Bar on the left; Auxiliary/Secondary Bar on the right.
    #[default]
    Left,
    /// Primary Side Bar on the right; Auxiliary/Secondary Bar on the left.
    Right,
}

impl SideBarLocation {
    /// Parses a setting value (falls back to `Left`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("right") {
            Self::Right
        } else {
            Self::Left
        }
    }

    /// Canonical VS Code setting string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// Axis 3: `workbench.panel.defaultLocation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelLocation {
    /// Panel docked below the editor area.
    #[default]
    Bottom,
    /// Panel docked above the editor area.
    Top,
    /// Panel docked to the left of the editor area.
    Left,
    /// Panel docked to the right of the editor area.
    Right,
}

impl PanelLocation {
    /// Parses a setting value (falls back to `Bottom`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Bottom,
        }
    }

    /// Canonical VS Code setting string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Returns `true` when the panel is horizontal (`Bottom` or `Top`).
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Bottom | Self::Top)
    }
}

/// Axis 4: `workbench.panel.alignment` (strict 4-order sequential slicing for horizontal panels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelAlignment {
    /// Slice left & right sidebars (full height), then slice editor & panel in middle column.
    #[default]
    Center,
    /// Slice panel across full width, then slice left bar, editor, right bar in remaining height.
    Justify,
    /// Slice right bar (full height), slice panel left-to-right-bar, slice left bar & editor.
    Left,
    /// Slice left bar (full height), slice panel left-bar-to-right, slice editor & right bar.
    Right,
}

impl PanelAlignment {
    /// Parses a setting value (falls back to `Center`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "justify" => Self::Justify,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Center,
        }
    }

    /// Canonical VS Code setting string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Justify => "justify",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// Complete 6-axis orthogonal layout input snapshot consumed by
/// [`super::slicing::compute_workbench_rects`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutConfig {
    /// Axis 1: `workbench.activityBar.location`.
    pub activity_bar_location: ActivityBarLocation,
    /// Axis 2: `workbench.sideBar.location`.
    pub side_bar_location: SideBarLocation,
    /// Axis 3: `workbench.panel.defaultLocation`.
    pub panel_location: PanelLocation,
    /// Axis 4: `workbench.panel.alignment`.
    pub panel_alignment: PanelAlignment,
    /// Axis 5a: Primary Side Bar visibility (`Cmd/Ctrl+B`).
    pub side_bar_visible: bool,
    /// Axis 5b: Secondary/Auxiliary Side Bar visibility (`Cmd/Ctrl+Alt+B`).
    pub auxiliary_bar_visible: bool,
    /// Axis 5c: Panel visibility (`Cmd/Ctrl+J`).
    pub panel_visible: bool,
    /// Axis 5d: Status Bar visibility (`workbench.statusBar.visible`).
    pub status_bar_visible: bool,
    /// Axis 5e: Title Bar Command Center visibility (`window.commandCenter`).
    pub command_center_visible: bool,
    /// Axis 6a: Zen Mode focus toggle (`Cmd/Ctrl+K Z`).
    pub zen_mode: bool,
    /// Axis 6b: Centered Layout focus toggle (`workbench.action.toggleCenteredLayout`).
    pub centered_layout: bool,
    /// Preferred Primary Side Bar width.
    pub side_bar_width: f32,
    /// Preferred Secondary/Auxiliary Side Bar width.
    pub auxiliary_bar_width: f32,
    /// Preferred horizontal Panel height (`Bottom` / `Top`).
    pub panel_height: f32,
    /// Preferred vertical Panel width (`Left` / `Right`).
    pub panel_width: f32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            activity_bar_location: ActivityBarLocation::Default,
            side_bar_location: SideBarLocation::Left,
            panel_location: PanelLocation::Bottom,
            panel_alignment: PanelAlignment::Center,
            side_bar_visible: true,
            auxiliary_bar_visible: false,
            panel_visible: false,
            status_bar_visible: true,
            command_center_visible: true,
            zen_mode: false,
            centered_layout: false,
            side_bar_width: DEFAULT_SIDE_BAR_WIDTH,
            auxiliary_bar_width: DEFAULT_AUXILIARY_BAR_WIDTH,
            panel_height: DEFAULT_PANEL_HEIGHT,
            panel_width: DEFAULT_PANEL_WIDTH,
        }
    }
}

impl LayoutConfig {
    /// Returns `true` when the layout matches the legacy single-direction Classic chrome order
    /// (so `ui.resizable` preserves byte-identical historical M1–M5 & M12 Classic snapshots).
    #[must_use]
    pub const fn is_default_classic_axes(&self) -> bool {
        matches!(self.activity_bar_location, ActivityBarLocation::Default)
            && matches!(self.side_bar_location, SideBarLocation::Left)
            && matches!(self.panel_location, PanelLocation::Bottom)
            && matches!(self.panel_alignment, PanelAlignment::Center)
            && !self.auxiliary_bar_visible
            && !self.centered_layout
    }
}

/// Interactive seam descriptor emitted alongside computed zone rects for `WorkbenchSash`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SashSlot {
    /// Neighboring toolbar that reaches the seam, outside the visual gutter.
    pub(crate) toolbar: Option<Rect>,
    /// Which pane size this sash controls.
    pub id: SashId,
    /// Orientation of the seam divider.
    pub axis: SashAxis,
    /// Left coordinate of the visual seam gap in window coordinates.
    pub x: f32,
    /// Top coordinate of the visual seam gap in window coordinates.
    pub y: f32,
    /// Length of the seam along its cross axis (`h` for vertical, `w` for horizontal).
    pub length: f32,
    /// Visual spacing thickness (`panels.spacing`, may be `0.0`).
    pub gap: f32,
    /// Whether positive pointer delta shrinks the controlled pane.
    pub invert: bool,
    /// Minimum allowed pane size.
    pub min: f32,
    /// Maximum allowed pane size.
    pub max: f32,
    /// Default pane size restored on double-click.
    pub default_size: f32,
}

/// Exact non-overlapping rectangle partition for every workbench zone and gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkbenchRects {
    /// Full window logical bounds.
    pub bounds: Rect,
    /// Zone 1: Title Bar (hidden in Zen Mode).
    pub title_bar_rect: Option<Rect>,
    /// Zone 6: Status Bar (hidden in Zen Mode or when `status_bar_visible == false`).
    pub status_bar_rect: Option<Rect>,
    /// Zone 2: Activity Bar (outer vertical strip in `Default`, or top/bottom row of Primary Side Bar).
    pub activity_bar_rect: Option<Rect>,
    /// Outer card rectangle containing Primary Side Bar (plus embedded `Top`/`Bottom` Activity Bar).
    pub primary_outer_rect: Option<Rect>,
    /// Zone 3: Primary Side Bar content rectangle (excluding embedded `Top`/`Bottom` Activity Bar).
    pub side_bar_rect: Option<Rect>,
    /// Opposite-edge Secondary/Auxiliary Side Bar rectangle (hook for `DRS-319`).
    pub secondary_side_bar_rect: Option<Rect>,
    /// Zone 5: Panel rectangle (`Bottom`, `Top`, `Left`, or `Right`).
    pub panel_rect: Option<Rect>,
    /// Zone 4: Outer Editor Group card rectangle.
    pub editor_rect: Rect,
    /// Effective Editor Group content rectangle (narrowed symmetrically under `Centered Layout`).
    pub editor_content_rect: Rect,
    /// Left symmetric gutter when `Centered Layout` narrows the editor column.
    pub centered_gutter_left: Option<Rect>,
    /// Right symmetric gutter when `Centered Layout` narrows the editor column.
    pub centered_gutter_right: Option<Rect>,
    /// Interactive sash controlling Primary Side Bar width.
    pub primary_sash: Option<SashSlot>,
    /// Interactive sash controlling Secondary/Auxiliary Side Bar width.
    pub auxiliary_sash: Option<SashSlot>,
    /// Interactive sash controlling Panel height or width.
    pub panel_sash: Option<SashSlot>,
    /// Fixed-size zero-allocation list of all inter-card gap and outer padding rectangles.
    pub gap_rects: [Option<Rect>; 8],
    pub(crate) gap_count: usize,
    /// Effective inter-card spacing gap used for this frame.
    pub gap: f32,
}

impl Default for WorkbenchRects {
    fn default() -> Self {
        super::slicing::compute_workbench_rects(
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            LayoutConfig::default(),
            crate::shell_metrics::ShellMetrics::default(),
        )
    }
}

#[test]
fn glass_uses_only_visible_sidebar_surfaces() {
    let mut layout = WorkbenchRects {
        side_bar_rect: Some(Rect::new(4., 36., 300., 704.)),
        secondary_side_bar_rect: Some(Rect::new(800., 36., 220., 704.)),
        ..WorkbenchRects::default()
    };
    assert!(layout.sidebar_contains(250., 100.));
    assert!(layout.sidebar_contains(810., 100.));
    assert!(!layout.sidebar_contains(500., 100.));
    assert!(!layout.sidebar_contains(810., 20.));
    layout.secondary_side_bar_rect = None;
    assert!(!layout.sidebar_contains(810., 100.));
}

impl WorkbenchRects {
    pub(crate) fn sidebars(&self) -> [Option<Rect>; 2] {
        [self.side_bar_rect, self.secondary_side_bar_rect]
    }

    pub(crate) fn sidebar_contains(&self, x: f32, y: f32) -> bool {
        self.sidebars()
            .into_iter()
            .flatten()
            .any(|r| r.contains(x, y))
    }

    /// Returns the 7 core visible zone rects (disjoint pairwise by construction).
    #[must_use]
    pub const fn visible_zone_rects(&self) -> [Option<Rect>; 7] {
        [
            self.title_bar_rect,
            self.status_bar_rect,
            self.activity_bar_rect,
            self.side_bar_rect,
            self.secondary_side_bar_rect,
            self.panel_rect,
            Some(self.editor_content_rect),
        ]
    }

    /// Returns all active spacing/outer-padding spacer rects (for exact area conservation tests).
    #[must_use]
    pub fn active_gap_rects(&self) -> &[Option<Rect>] {
        &self.gap_rects[..self.gap_count]
    }

    /// Returns the safe viewport bounds for clamping floating overlays (Quick Input,
    /// Completion, Hover, Code Actions, Rename, Find), derived dynamically from actual
    /// title/status bar rects rather than hardcoded `36.0` / `26.0` constants.
    #[must_use]
    pub fn overlay_bounds(&self) -> Rect {
        let top = self
            .title_bar_rect
            .map_or(self.bounds.y + 4.0, |r| r.y + r.h + 4.0);
        let bottom = self
            .status_bar_rect
            .map_or(self.bounds.y + self.bounds.h - 4.0, |r| r.y - 4.0);
        let left = self.bounds.x + 8.0;
        let right = (self.bounds.x + self.bounds.w - 8.0).max(left);
        Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
    }

    pub(crate) fn push_gap(&mut self, rect: Rect) {
        if rect.w > 0.0 && rect.h > 0.0 && self.gap_count < self.gap_rects.len() {
            self.gap_rects[self.gap_count] = Some(rect);
            self.gap_count += 1;
        }
    }
}
