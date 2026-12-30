//! VS Code `1.151.1` floating menu primitive built strictly on `ui.overlay` / `ui.container`.
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts` (`.monaco-menu`, `24px` rows, `4px 0`
//!   vertical padding, `1px` full-bleed separator with `5px 0` margin, `.mouse-navigation`)
//! - `$VSCODE_SRC/src/vs/base/browser/ui/menu/menubar.css`
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css` (`92%` fallback menu
//!   backdrop tint in Modern UI; opaque `menu.background` in Classic)

mod builder;
pub(crate) mod dropdown;
pub(crate) mod glass;
mod metrics;
mod outline;
mod render;
mod shadow;
mod state;

use cpui::{CursorIcon, Rect, Response, Ui};
use std::cell::{Cell, RefCell};

use crate::focus_zone::{FocusZone, current_focus_zone};

pub use builder::{MenuItemHandle, VscMenuBuilder, VscMenuEntry, floating_menu_check_gutter_rect};
pub(crate) use metrics::text_width;
pub use render::{VscFloatingMenu, VscFloatingMenuOutput};
pub(crate) use state::record_close_hover_pointer;
pub use state::{
    SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect,
    clear_post_menu_close_hover_pointer, is_context_menu_open, point_in_safe_triangle,
    post_menu_close_hover_pointer, reset_floating_menu_state,
};

use state::{
    FloatingMenuState, MENU_STATE, MenuKey, close_menu_with_hover_refresh, handle_menu_keys,
    open_menu_state, update_submenu_hover_state,
};

// Child handlers run before container handlers in cpui. Mirror stopPropagation
// from platform/actions/browser/toolbar.ts. A parent can explicitly handle a
// descendant's unclaimed right click without competing with a nested action.
thread_local! {
    static CLAIMED: Cell<Option<bool>> = const { Cell::new(None) };
    static DRIVEN: Cell<Option<MenuKey>> = const { Cell::new(None) };
    static PAINT: Cell<MenuPaint> = const { Cell::new(MenuPaint { highlighted: [None; 2], parent: None }) };
    static RENDERED: RefCell<Vec<VscMenuEntry>> = const { RefCell::new(Vec::new()) };
}

/// Indices in the rendered entries, including separators. Logical keyboard
/// focus can persist after a pointer has already cleared the visible highlight.
#[derive(Clone, Copy, Default)]
pub struct MenuPaint {
    /// The highlighted root and child rows.
    pub highlighted: [Option<usize>; 2],
    /// The parent whose children are painted this frame.
    pub parent: Option<usize>,
}

/// Highlights of the current floating menu, without activating any entries.
#[must_use]
pub fn active_menu_paint() -> Option<MenuPaint> {
    active_menu_rect().map(|_| PAINT.get())
}

/// Snapshot the last rendered root menu, excluding labels painted behind the overlay.
pub fn active_menu_entries() -> Vec<VscMenuEntry> {
    if active_menu_rect().is_some() {
        RENDERED.with_borrow(Clone::clone)
    } else {
        Vec::new()
    }
}

/// Focus in the last rendered root menu, counting separators as entries.
#[must_use]
pub fn active_menu_focus_index() -> Option<usize> {
    let index = MENU_STATE.with_borrow(|state| state.last_menu_rect.map(|_| state.focused_idx))?;
    RENDERED.with_borrow(|items| (index < items.len()).then_some(index))
}

pub(crate) fn begin_frame(ui: &mut Ui<'_>) {
    RENDERED.with_borrow_mut(Vec::clear);
    PAINT.set(MenuPaint::default());
    // contextMenuHandler.ts:107–110 dismisses the entire menu tree on blur.
    if !ui.window_focused() {
        reset_floating_menu_state();
    } else if active_menu_rect().is_some() {
        // contextMenuHandler.ts and menu.ts give the overlay keyboard priority.
        MENU_STATE.with_borrow_mut(|s| s.keys = Some(state::menu_keys(ui)));
    }
    DRIVEN.set(None);
    let blocked = !ui.window_focused() || (ui.input().secondary && active_menu_rect().is_some());
    CLAIMED.set(Some(blocked));
}

pub(crate) fn finish_frame(ui: &mut Ui<'_>) {
    // The view or row owning a menu may disappear on the next layout pass.
    let key = MENU_STATE.with(|s| s.borrow().open_key);
    if key.is_some() && key != DRIVEN.get() {
        close_menu_with_hover_refresh(ui);
    } else if key.is_some() {
        // The menu is painted on top even when later siblings set a cursor.
        let pointer = MENU_STATE.with(|s| s.borrow().pointer_cursor);
        ui.set_cursor(if pointer {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        });
    }
    CLAIMED.set(None);
}

fn claim() -> bool {
    match CLAIMED.get() {
        Some(true) => false,
        Some(false) => {
            CLAIMED.set(Some(true));
            true
        }
        None => true,
    }
}

pub(super) fn open_action(ui: &Ui<'_>, target: &Response) -> bool {
    if !claim() {
        return false;
    }
    let key = MenuKey {
        id: target.id(),
        is_dropdown: false,
    };
    let rect = target.rect();
    let at = ui.pointer().unwrap_or((rect.x, rect.bottom()));
    open_menu_state(
        key,
        metrics::mouse_anchor(at),
        inherits_editor_focus(rect, current_focus_zone()),
    );
    true
}

pub(super) fn render_action(
    ui: &mut Ui<'_>,
    id: cpui::Id,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id,
        is_dropdown: false,
    };
    drive_open_menu(
        ui,
        key,
        ui.input().secondary && active_menu_rect().is_none(),
        build,
    )
}

/// Renders a right-click context menu attached to `target`.
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_context_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_context_menu_with_extra_trigger(ui, target, false, build)
}

/// Renders a right-click context menu attached to `target` or an additional secondary-click
/// trigger (used by `TitleBarContext` across blank area, Command Center, and layout controls).
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_context_menu_with_extra_trigger(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_secondary_click: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let text_focus = (target.secondary_clicked() || extra_secondary_click)
        && inherits_editor_focus(target.rect(), current_focus_zone());
    pointer_context_menu(ui, target, extra_secondary_click, text_focus, build)
}

// toolbar.ts:222 prevents secondary actions taking focus from the editor.
// shortcut: identify title controls by their bounds until chrome passes focus explicitly.
fn inherits_editor_focus(r: Rect, zone: FocusZone) -> bool {
    zone == FocusZone::Editor && r.y >= 0.0 && r.h > 0.0 && r.y + r.h <= super::TITLE_BAR_HEIGHT
}

pub(crate) fn pointer_context_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_secondary_click: bool,
    text_focus: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let r = target.rect();
    let anchor = ui.pointer().unwrap_or((r.x, r.y + r.h));
    context_menu_at(ui, target, extra_secondary_click, metrics::mouse_anchor(anchor), text_focus, build)
}

// compositeBarActions.ts:681–688 anchors actions at the bottom center of the item.
pub(crate) fn composite_item_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    item: Rect,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let anchor = metrics::composite_anchor(glass::action_rect(item));
    context_menu_at(ui, target, false, metrics::mouse_anchor(anchor), false, build)
}

// contextview.ts: element anchors use the full rect, mouse anchors reserve 2px clearance.
pub(crate) fn context_menu_at(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_trigger: bool,
    anchor: Rect,
    text_focus: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id: target.id(),
        is_dropdown: false,
    };
    let mut opened_now = false;
    if (target.secondary_clicked() || extra_trigger) && claim() {
        open_menu_state(key, anchor, text_focus);
        opened_now = true;
    }
    drive_open_menu(ui, key, opened_now, build)
}

/// Renders a left-click dropdown menu anchored below `trigger`.
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_dropdown_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_dropdown_menu_impl(ui, trigger, Dropdown::Below, trigger.clicked(), build)
}

// globalCompositeBar.ts:82–83 — place the menu beside the activity bar.
pub(crate) fn side_dropdown_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_dropdown_menu_impl(ui, trigger, Dropdown::Side, trigger.clicked(), build)
}

/// Renders a left-click `<select>` dropdown list anchored below `trigger` using the Monaco list
/// focus fill (`quickInputList.focusBackground`, e.g. `#297AA0` in Dark 2026 / `#0069CC` in Light 2026)
/// matching `$VSCODE_SRC/src/vs/base/browser/ui/selectBox/selectBoxCustom.css`.
pub fn vsc_select_dropdown_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_dropdown_menu_impl(ui, trigger, Dropdown::Select, trigger.clicked(), build)
}

/// dropdown.ts opens on mouse down, with keyboard activation still available.
pub fn vsc_dropdown_menu_on_press(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let input = ui.input();
    let activate = (input.pressed && trigger.pressed()) || (trigger.clicked() && !input.released);
    vsc_dropdown_menu_impl(ui, trigger, Dropdown::Below, activate, build)
}

pub(crate) fn is_dropdown_open(trigger: &Response) -> bool {
    MENU_STATE.with_borrow(|s| s.open_key == Some(MenuKey { id: trigger.id(), is_dropdown: true }))
}

enum Dropdown {
    Below,
    Side,
    Select,
}

fn vsc_dropdown_menu_impl(
    ui: &mut Ui<'_>,
    trigger: &Response,
    placement: Dropdown,
    activate: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id: trigger.id(),
        is_dropdown: true,
    };
    let mut opened_now = false;
    let use_list_focus_bg = matches!(placement, Dropdown::Select);
    let anchor = || match placement {
        Dropdown::Below => dropdown::anchor(trigger.rect()),
        Dropdown::Side | Dropdown::Select => trigger.rect(),
    };
    let keyboard = super::action::keyboard_activated(key.id);
    if (activate || keyboard) && ui.window_focused() {
        let already = MENU_STATE.with(|s| s.borrow().open_key == Some(key));
        if already {
            close_menu_with_hover_refresh(ui);
            return None;
        }
        open_menu_state(key, anchor(), false);
        MENU_STATE.with_borrow_mut(|s| {
            s.horizontal = matches!(placement, Dropdown::Side);
            s.keyboard_nav = keyboard;
            s.prev_pointer = ui.pointer();
        });
        if !use_list_focus_bg && super::VscPalette::current().modern_ui {
            glass::request_dropdown_capture(ui);
        }
        opened_now = true;
    } else {
        MENU_STATE.with_borrow_mut(|state| {
            if state.open_key == Some(key) {
                state.anchor = anchor();
            }
        });
    }
    drive_open_menu_impl(ui, key, opened_now, use_list_focus_bg, build)
}

// menu.ts:1851–1855. Only unhandled keys reach menus behind a Quick Input overlay.
pub(crate) fn track_focus_modality(ui: &Ui<'_>) {
    let input = ui.input();
    if input.pressed {
        state::set_focus_visible_modality(false);
    } else if !input.keys.is_empty() || !input.shortcuts.is_empty() {
        state::set_focus_visible_modality(true);
    }
}

fn drive_open_menu(
    ui: &mut Ui<'_>,
    key: MenuKey,
    opened_now: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    drive_open_menu_impl(ui, key, opened_now, false, build)
}

fn drive_open_menu_impl(
    ui: &mut Ui<'_>,
    key: MenuKey,
    opened_now: bool,
    use_list_focus_bg: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let is_open = MENU_STATE.with(|s| s.borrow().open_key == Some(key));
    if !is_open {
        return None;
    }
    DRIVEN.set(Some(key));
    let mut builder = VscMenuBuilder::new();
    build(&mut builder);
    let entries = builder.into_entries();
    if entries.is_empty() {
        MENU_STATE.with(|s| *s.borrow_mut() = FloatingMenuState::default());
        return None;
    }

    let mut state = MENU_STATE.with(|s| *s.borrow());

    if !opened_now && (ui.input().pressed || ui.input().secondary) {
        let inside = ui.pointer().is_some_and(|(px, py)| {
            state.last_menu_rect.is_some_and(|r| r.contains(px, py))
                || state.last_submenu_rect.is_some_and(|r| r.contains(px, py))
        });
        if !inside {
            close_menu_with_hover_refresh(ui);
            return None;
        }
    }

    let pointer = ui.pointer();
    if opened_now && state.keyboard_nav {
        state.focused_idx = state::first_enabled_index(&entries).unwrap_or(usize::MAX);
    }
    if crate::focus_zone::pointer_action(ui, state.prev_pointer) {
        state.keyboard_nav = false;
    }
    if let Some(early_exit) = handle_menu_keys(ui, &entries, &mut state) {
        close_menu_with_hover_refresh(ui);
        return early_exit;
    }

    let now = ui.elapsed();
    let (out, tel) = VscFloatingMenu::render(ui, &entries, &state, use_list_focus_bg);
    state.pointer_cursor = tel.pointer_cursor;
    state.last_menu_rect = Some(out.menu_rect);
    state.last_submenu_rect = out.submenu_rect;

    if out.activated_id.is_some() || out.should_close {
        close_menu_with_hover_refresh(ui);
        return out.activated_id;
    }

    PAINT.set(MenuPaint {
        highlighted: tel.highlighted,
        parent: out.submenu_rect.and(state.open_submenu_idx),
    });
    if !state.keyboard_nav {
        update_submenu_hover_state(ui, &entries, &mut state, &tel, pointer, now);
    }
    state.prev_pointer = pointer;
    RENDERED.set(entries);
    MENU_STATE.with(|s| *s.borrow_mut() = state);
    None
}

#[test]
fn only_title_controls_inherit_editor_focus() {
    let mut rect = Rect::new(0.0, 0.0, 100.0, super::TITLE_BAR_HEIGHT);
    assert!(inherits_editor_focus(rect, FocusZone::Editor));
    assert!(!inherits_editor_focus(rect, FocusZone::Explorer));
    rect.y += rect.h;
    assert!(!inherits_editor_focus(rect, FocusZone::Editor));
}

#[test]
fn long_menu_reveals_and_hits_last_row_after_resize() {
    use cpui_test::{Harness, Role, Setup};
    #[derive(Default)]
    struct Probe(Option<usize>);
    impl cpui::App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            begin_frame(ui);
            let (_, trigger) = ui
                .container(cpui::Style::row().w(80.).h(30.))
                .children_with_response(|ui| {
                    ui.text("Open");
                });
            if let Some(id) = vsc_context_menu(ui, &trigger, |menu| {
                for idx in 0..20 {
                    if idx == 10 {
                        menu.separator();
                    }
                    menu.item(idx.to_string());
                }
            }) {
                self.0 = Some(id);
            }
            finish_frame(ui);
        }
    }
    reset_floating_menu_state();
    let mut h = Harness::with(
        Setup::new()
            .size(280, 250)
            .fonts(cpui_test::fonts())
            .motion(false),
        Probe::default(),
    );
    h.settle();
    h.secondary_click_at(h.find(Role::Label, "Open").unwrap().center());
    h.settle();
    h.resize(140, 160);
    h.settle();
    let menu = active_menu_rect().unwrap();
    assert!(menu.right() <= 140. && menu.bottom() <= 160.);
    for (key, label) in [(cpui::Key::End, "19"), (cpui::Key::Home, "0")] {
        h.key(key);
        h.settle();
        let (x, y) = h.find(Role::Label, label).unwrap().center();
        assert!(menu.contains(x, y), "{menu:?} {x},{y}");
    }
    h.scroll_at((menu.x + 20., menu.y + 20.), 0., 1000.);
    h.settle();
    let last = h.find(Role::Label, "19").unwrap().center();
    assert!(menu.contains(last.0, last.1), "{menu:?} {last:?}");
    h.click_at(last);
    assert_eq!(h.app.0, Some(19));
}
