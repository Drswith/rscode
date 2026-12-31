//! Global workbench [`FocusZone`] & 3-state list focus/blur/`ContextMenuTarget` state machine
//! (`ADR-0008` Decision C / `DRS-343`).
//!
//! Zero heap allocations on settled frames: stores copyable state in a thread-local `Cell`
//! (matching `vsc_ui/floating_menu`, `vsc_ui/tooltip`, and `vsc_ui/palette`).

use std::cell::Cell;

use cpui::{Color, Style, Ui};
use rscode_theme::ThemePackage;

use crate::WorkbenchApp;
use crate::vsc_ui::{VscPalette, rgba_to_color};

/// Active keyboard focus zone across the workbench shell and list views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusZone {
    /// Primary Side Bar Explorer tree or `Open Editors`.
    Explorer,
    /// Outline and Timeline can retain focus independently of the file tree.
    Outline,
    /// Timeline list in its current view container.
    Timeline,
    /// Primary Side Bar Search results tree.
    Search,
    /// Primary Side Bar Source Control changes list.
    Scm,
    /// Keyboard Shortcuts editor table.
    Keybindings,
    /// Main Editor group canvas.
    #[default]
    Editor,
    /// Bottom/Side Panel (Problems, Output, Debug Console, Terminal).
    Panel,
    /// Floating Quick Input overlay.
    QuickInput,
}

impl FocusZone {
    pub(crate) fn pane_view(self) -> Option<crate::ViewContainerId> {
        match self {
            Self::Outline => Some(crate::ViewContainerId::Outline),
            Self::Timeline => Some(crate::ViewContainerId::Timeline),
            _ => None,
        }
    }
}

/// Stable identifier of a list/tree row locked while its context menu remains open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuTarget {
    /// Row in Explorer tree (`node_id`).
    ExplorerRow(u64),
    /// Row in Source Control view (`row_key`).
    ScmRow(u64),
    /// Row in Keyboard Shortcuts editor (`row_index`).
    KeybindingsRow(usize),
    /// Row in Search results view (`row_key`).
    SearchRow(u64),
    /// Row in Explorer `Open Editors` pane (`tab_id`).
    OpenEditorRow(u64),
}

/// Visual selection/focus rendering state for a tree or list row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowVisualState {
    /// Row is neither selected nor focused.
    None,
    /// Row is active-selected/focused while its owning list holds [`FocusZone`], or is locked
    /// as the active [`ContextMenuTarget`]: paints `list.activeSelectionBackground` + `1px` `focusBorder`.
    ActiveFocused,
    /// Row is selected/focused while focus lives elsewhere (e.g. Editor or Panel):
    /// paints `list.inactiveSelectionBackground` with **no** `focusBorder`.
    InactiveBlurred,
}

/// Single-ring row paint style distinguishing an **unselected** right-click context menu target
/// (outline-only `1px` `focusBorder`, zero blue fill) from active/inactive selections (`ADR-0009` Decision B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPaintStyle {
    /// Row is neither selected nor focused.
    None,
    /// Active selected/focused row: `list.activeSelectionBackground` fill + `1px` `focusBorder`.
    ActiveSelected,
    /// Blurred selected row (or previously selected row while another row's context menu is open):
    /// `list.inactiveSelectionBackground` gray fill, **no** `focusBorder`.
    InactiveSelected,
    /// Unselected right-click context menu target: **transparent fill** + `1px` `focusBorder` outline ONLY.
    ContextMenuOutlineOnly,
}

/// Theme-exact list selection, focus border, and QuickInput match highlight colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListFocusColors {
    /// `--vscode-list-activeSelectionBackground`
    pub active_selection_bg: Color,
    /// `--vscode-list-inactiveSelectionBackground`
    pub inactive_selection_bg: Color,
    /// Unfocused selection outline from `activeContrastBorder`.
    pub selection_outline: Color,
    /// `--vscode-focusBorder`
    pub focus_border: Color,
    /// `--vscode-list-highlightForeground`
    pub highlight_fg: Color,
    /// `--vscode-quickInputList-focusHighlightForeground`
    pub focus_highlight_fg: Color,
    /// Row corner radius (`4px` Modern UI, `0px` Classic).
    pub row_radius: f32,
}

impl ListFocusColors {
    // listWidget.ts uses a dotted selection outline distinct from the solid focus ring.
    pub(crate) fn selection_border(self, style: Style) -> Style {
        if self.selection_outline.a > 0.0 {
            style.border(1, self.selection_outline).border_dotted()
        } else {
            style
        }
    }

    pub(crate) fn row(self, visual: RowVisualState, base: Style) -> Style {
        match visual {
            RowVisualState::ActiveFocused => base.border(1, self.focus_border).bg(self.active_selection_bg),
            RowVisualState::InactiveBlurred => self.selection_border(base).bg(self.inactive_selection_bg),
            RowVisualState::None => base.bg(crate::transparent()),
        }
    }
}

/// Resolves exact VS Code `1.151.1` list focus/blur and match highlight tokens directly from the
/// active [`ThemePackage`] and shell mode (`modern_ui`).
#[must_use]
pub fn resolve_list_focus_colors(theme: &ThemePackage, modern_ui: bool) -> ListFocusColors {
    let colors = &theme.colors;
    let (active, inactive) = theme.outlined_list_backgrounds();
    ListFocusColors {
        active_selection_bg: rgba_to_color(active),
        inactive_selection_bg: rgba_to_color(inactive),
        selection_outline: rgba_to_color(colors.active_contrast_border),
        focus_border: rgba_to_color(colors.list_focus_outline),
        highlight_fg: rgba_to_color(colors.list_highlight_fg),
        focus_highlight_fg: rgba_to_color(colors.quick_input_focus_highlight_fg),
        row_radius: if modern_ui { 4.0 } else { 0.0 },
    }
}

/// Convenience helper resolving [`ListFocusColors`] using the active thread-local [`VscPalette`].
#[inline]
#[must_use]
pub fn list_focus_colors_for_theme(theme: &ThemePackage) -> ListFocusColors {
    resolve_list_focus_colors(theme, VscPalette::current().modern_ui)
}

#[test]
fn high_contrast_selection_stays_visible_without_a_second_focus_ring() {
    let theme = rscode_theme::ThemeLoader::load_from_jsonc(
        "custom",
        r##"{"type":"hcDark","colors":{"activeContrastBorder":"#12fefe"}}"##,
    ).unwrap();
    let list = resolve_list_focus_colors(&theme, true);
    let blurred = list.row(RowVisualState::InactiveBlurred, Style::row());
    assert_eq!(list.inactive_selection_bg.a, 0.);
    assert_eq!(blurred.border, Some((1., rgba_to_color(rscode_theme::Rgba8::rgb(0x12fefe)))));
    assert_eq!(blurred.border_style, cpui::BorderStyle::Dotted);
    let active = list.row(RowVisualState::ActiveFocused, Style::row());
    assert_eq!(active.border_style, cpui::BorderStyle::Solid);
    assert_eq!(active.border, Some((1., list.focus_border)));
    let plain = resolve_list_focus_colors(&ThemePackage::dark_modern(), true);
    assert_eq!(plain.row(RowVisualState::InactiveBlurred, Style::row()).border, None);
}

#[derive(Clone, Copy, Debug)]
struct FocusZoneState {
    active_zone: FocusZone,
    open_editors: bool,
    context_menu_target: Option<ContextMenuTarget>,
    context_menu_set_this_frame: bool,
    zone_claimed_this_frame: bool,
}

impl Default for FocusZoneState {
    fn default() -> Self {
        Self {
            active_zone: FocusZone::Editor,
            open_editors: false,
            context_menu_target: None,
            context_menu_set_this_frame: false,
            zone_claimed_this_frame: false,
        }
    }
}

thread_local! {
    static FOCUS_STATE: Cell<FocusZoneState> = Cell::new(FocusZoneState::default());
}

/// Returns the currently active [`FocusZone`].
#[inline]
#[must_use]
pub fn current_focus_zone() -> FocusZone {
    FOCUS_STATE.with(|c| c.get().active_zone)
}

/// Sets the active [`FocusZone`] directly (without affecting the per-frame claim flag).
#[inline]
pub fn set_focus_zone(zone: FocusZone) {
    FOCUS_STATE.with(|c| {
        let mut st = c.get();
        st.active_zone = zone;
        c.set(st);
    });
}

/// Claims `zone` for the current frame (called on row click, keyboard move, or list interaction)
/// so post-frame pointer fallback does not immediately overwrite it.
#[inline]
pub fn claim_zone(zone: FocusZone) {
    claim_list(zone, false);
}

// FilesExplorerFocusCondition excludes Open Editors even though both lists share one zone.
pub(crate) fn file_tree_focused() -> bool {
    FOCUS_STATE.with(|c| c.get().active_zone == FocusZone::Explorer && !c.get().open_editors)
}

pub(crate) fn claim_open_editors() {
    claim_list(FocusZone::Explorer, true);
}

fn claim_list(zone: FocusZone, open_editors: bool) {
    FOCUS_STATE.with(|c| {
        let mut st = c.get();
        st.active_zone = zone;
        st.open_editors = open_editors;
        st.zone_claimed_this_frame = true;
        c.set(st);
    });
}

/// Returns the row locked as the open [`ContextMenuTarget`], if any.
#[inline]
#[must_use]
pub fn context_menu_target() -> Option<ContextMenuTarget> {
    FOCUS_STATE.with(|c| c.get().context_menu_target)
}

/// Locks `target` with `1px` `focusBorder` and switches [`FocusZone`] to `zone` while the row's
/// context menu remains open.
#[inline]
pub fn lock_context_menu_target(zone: FocusZone, target: ContextMenuTarget) {
    FOCUS_STATE.with(|c| {
        let mut st = c.get();
        st.active_zone = zone;
        st.zone_claimed_this_frame = true;
        st.open_editors = matches!(target, ContextMenuTarget::OpenEditorRow(_));
        st.context_menu_target = Some(target);
        st.context_menu_set_this_frame = true;
        c.set(st);
    });
}

/// Clears any locked [`ContextMenuTarget`].
#[inline]
pub fn clear_context_menu_target() {
    FOCUS_STATE.with(|c| {
        let mut st = c.get();
        st.context_menu_target = None;
        st.context_menu_set_this_frame = false;
        c.set(st);
    });
}

/// Resets the global focus zone state machine (for deterministic headless tests).
#[inline]
pub fn reset_focus_zone_state() {
    FOCUS_STATE.with(|c| c.set(FocusZoneState::default()));
}

/// Computes the 3-state visual appearance for a list/tree row.
#[inline]
#[must_use]
pub fn row_visual_state(
    zone: FocusZone,
    is_selected: bool,
    is_focused: bool,
    target: ContextMenuTarget,
) -> RowVisualState {
    let st = FOCUS_STATE.with(Cell::get);
    if st.context_menu_target == Some(target) {
        return RowVisualState::ActiveFocused;
    }
    if !is_selected && !is_focused {
        return RowVisualState::None;
    }
    if st.active_zone == zone {
        RowVisualState::ActiveFocused
    } else {
        RowVisualState::InactiveBlurred
    }
}

fn target_belongs_to_zone(target: ContextMenuTarget, zone: FocusZone) -> bool {
    matches!(
        (target, zone),
        (
            ContextMenuTarget::ExplorerRow(_) | ContextMenuTarget::OpenEditorRow(_),
            FocusZone::Explorer
        ) | (ContextMenuTarget::ScmRow(_), FocusZone::Scm)
            | (ContextMenuTarget::KeybindingsRow(_), FocusZone::Keybindings)
            | (ContextMenuTarget::SearchRow(_), FocusZone::Search)
    )
}

/// Computes the single-ring paint style for an Explorer/tree row (`ADR-0009` Decision B).
///
/// When `context_menu_target` locks an **unselected** row, returns
/// [`RowPaintStyle::ContextMenuOutlineOnly`] (ONLY a `1px` `focusBorder` outline, NO blue fill)
/// and simultaneously downgrades any other selected/focused row in the same zone to
/// [`RowPaintStyle::InactiveSelected`] gray — zero "double blue row".
#[inline]
#[must_use]
pub fn row_paint_style(
    zone: FocusZone,
    is_selected: bool,
    is_focused: bool,
    target: ContextMenuTarget,
) -> RowPaintStyle {
    let st = FOCUS_STATE.with(Cell::get);
    if let Some(locked) = st.context_menu_target {
        if locked == target {
            return if is_selected {
                RowPaintStyle::ActiveSelected
            } else {
                RowPaintStyle::ContextMenuOutlineOnly
            };
        }
        if target_belongs_to_zone(locked, zone) && (is_selected || is_focused) {
            return RowPaintStyle::InactiveSelected;
        }
    }
    if !is_selected && !is_focused {
        return RowPaintStyle::None;
    }
    if st.active_zone == zone {
        RowPaintStyle::ActiveSelected
    } else {
        RowPaintStyle::InactiveSelected
    }
}

/// Post-frame focus transition & cursor blink sync called once per `WorkbenchApp::ui()`.
///
/// - Releases [`ContextMenuTarget`] once no `VscFloatingMenu` overlay is open.
/// - Transitions [`FocusZone`] to `Panel`, `Editor`, or `QuickInput` when a click lands there
///   and no sidebar/list row claimed focus this frame.
/// - Syncs `cursor_blink` focus state with zero heap allocations.
pub(crate) fn sync_post_frame(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    crate::vsc_ui::select::finish_frame(ui);
    let menu_open = crate::vsc_ui::floating_menu::active_menu_rect().is_some();
    let pressed = ui.input().pressed;
    let pointer = ui.pointer();
    let rects = app.last_layout;
    let quick_input_open = app.quick_input_open;
    let on_keybindings_tab = app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .is_some_and(|t| t.kind == crate::editor_groups::TabKind::KeybindingsEditor);

    FOCUS_STATE.with(|c| {
        let mut st = c.get();
        if !menu_open && !st.context_menu_set_this_frame {
            st.context_menu_target = None;
        }
        if quick_input_open {
            st.active_zone = FocusZone::QuickInput;
        } else if st.active_zone == FocusZone::QuickInput {
            st.active_zone = ui.local("picker-focus", PickerFocus::default).zone;
        }
        if !quick_input_open
            && !st.zone_claimed_this_frame
            && pressed
            && !menu_open
            && let Some((px, py)) = pointer
        {
            if app.panel_visible && rects.panel_rect.is_some_and(|r| r.contains(px, py)) {
                st.active_zone = FocusZone::Panel;
            } else if rects.editor_content_rect.contains(px, py) {
                st.active_zone = if on_keybindings_tab {
                    FocusZone::Keybindings
                } else {
                    FocusZone::Editor
                };
            }
        }
        if let Some(view) = st.active_zone.pane_view() {
            if app.terminal_focused || app.focus_terminal_pending {
                st.active_zone = FocusZone::Panel;
            } else if app.zen_mode || !app.view_visible(&view)
                || app.editor_focused || app.focus_editor_pending || app.diff_focused || app.focus_diff_pending
            {
                st.active_zone = FocusZone::Editor;
            }
        }
        st.zone_claimed_this_frame = false;
        st.context_menu_set_this_frame = false;
        c.set(st);
    });

    if !std::mem::take(&mut app.multi_root.rendered_root_tree)
        || current_focus_zone() != FocusZone::Explorer
        || !ui.window_focused()
        || app.editor_focused
        || app.terminal_focused
    {
        app.multi_root.focused_root = None;
    }

    ui.local_mut("picker-focus", PickerFocus::default, |focus| {
        if !quick_input_open {
            *focus = PickerFocus {
                zone: current_focus_zone(),
                input: INPUT.get(),
                terminal: app.terminal_focused,
                toolbar: crate::vsc_ui::action::keyboard_focus().is_some(),
            };
        }
    });
    app.cursor_blink
        .sync_focus(app.editor_focused, app.terminal_focused);
}

// menu.ts, selectBoxCustom.ts and quickInputList.ts only switch back on mouse activity.
pub(crate) fn pointer_action(ui: &Ui<'_>, previous: Option<(f32, f32)>) -> bool {
    let input = ui.input();
    input.pressed
        || input.secondary
        || input.scroll != 0.
        || ui.pointer().is_some_and(|p| Some(p) != previous)
}

pub(crate) fn take_list_key(ui: &mut Ui<'_>, edges: bool) -> Option<cpui::Key> {
    use cpui::Key;
    let mut key = None;
    for k in [
        Key::Escape,
        Key::Down,
        Key::Up,
        Key::PageDown,
        Key::PageUp,
        Key::Enter,
        Key::Home,
        Key::End,
    ] {
        if !edges && matches!(k, Key::Home | Key::End) {
            continue;
        }
        if ui.take_key(k) {
            key.get_or_insert(k);
        }
    }
    key
}

pub(crate) fn list_index(
    key: cpui::Key,
    index: usize,
    len: usize,
    page: usize,
    wrap: bool,
) -> usize {
    use cpui::Key;
    let last = len.saturating_sub(1);
    match key {
        Key::Down if wrap && index == last => 0,
        Key::Up if wrap && index == 0 => last,
        Key::Down => (index + 1).min(last),
        Key::Up => index.saturating_sub(1),
        Key::PageDown => (index + page).min(last),
        Key::PageUp => index.saturating_sub(page),
        Key::Home => 0,
        Key::End => last,
        _ => index,
    }
}

#[derive(Clone, Copy, Default)]
struct PickerFocus {
    zone: FocusZone,
    input: Option<cpui::Id>,
    terminal: bool,
    toolbar: bool,
}

thread_local! {
    // Only bridge nested widgets during the current frame. Persistent state belongs to the window.
    static INPUT: Cell<Option<cpui::Id>> = const { Cell::new(None) };
    static RESTORE: Cell<Option<cpui::Id>> = const { Cell::new(None) };
}

pub(crate) fn begin_picker_focus() {
    INPUT.set(None);
    RESTORE.set(None);
}

pub(crate) fn remember_input(ui: &mut Ui<'_>, response: &cpui::Response) {
    if RESTORE.get() == Some(response.id()) {
        ui.focus(response);
        RESTORE.set(None);
    }
    if response.focused() {
        // Quick Input borrows focus until Escape. Other inputs take it from the toolbar.
        if crate::vsc_ui::tooltip::current_hover_group() != Some(crate::vsc_ui::HoverGroup::QuickInput) {
            crate::vsc_ui::action::blur();
        }
        INPUT.set(Some(response.id()));
    }
}

pub(crate) fn return_picker_focus(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let focus = ui.local("picker-focus", PickerFocus::default);
    set_focus_zone(focus.zone);
    app.focus_editor_pending = false;
    if !focus.toolbar {
        RESTORE.set(focus.input);
        app.focus_terminal_pending = focus.terminal;
        app.focus_editor_pending =
            focus.input.is_none() && !focus.terminal && focus.zone == FocusZone::Editor;
    }
}
