//! hoverService.ts: one delayed target per window. Only a visible hover can
//! hand off to a sibling. An unmounted target never leaves a timer behind.
use super::{TOOLTIP_DELAY, TOOLTIP_WARM_WINDOW, VscHoverTooltip};
use crate::vsc_ui::{action, floating_menu, select};
use InternalHoverGroup as Group;
use cpui::{Id, Key, Rect, Response, Ui};
use std::{
    cell::{Cell, RefCell},
    fmt::{Display, Write},
    hash::{DefaultHasher, Hash, Hasher},
    time::Duration,
};

// hoverWidget.ts CompositeMouseTracker debounces mouseout, not clicks or scrolls.
const MOUSE_OUT_DELAY: Duration = Duration::from_millis(200);

/// Independent workbench hover bar groups (`hoverService.ts:153`).
/// Instant handoffs apply only within the same group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverGroup {
    /// Title Bar actions, Command Center, and layout controls.
    TitleBar,
    /// Primary Activity Bar icons and bottom Accounts/Manage buttons.
    ActivityBar,
    /// Primary/Secondary Side Bar headers and pane action toolbars.
    SidebarHeader,
    /// Explorer tree file and directory rows.
    ExplorerTree,
    /// scmHistoryViewPane.ts: history rows share an independent warm window.
    ScmHistory,
    /// Result rows inside the Search view.
    SearchResults,
    /// Editor group tabs and tab title bar controls.
    EditorTabs,
    /// File path segments in the breadcrumb strip.
    Breadcrumbs,
    /// Bottom Panel tab strip (`Problems`, `Output`, `Terminal`, plus enabled experimental views).
    PanelTabs,
    /// Bottom Panel header action buttons (terminal `+`, split, kill, maximize, close).
    PanelActions,
    /// Bottom Status Bar left and right items.
    StatusBar,
    /// Content hosted below the panel header, including relocated views.
    PanelBody,
    /// Command palette and quick picks.
    QuickInput,
    /// Settings and keyboard shortcuts.
    Preferences,
    /// Notification center and toasts.
    Notifications,
    /// Extension quick pick.
    ExtensionPick,
    /// Extension markdown cards.
    ExtensionMarkdown,
    /// Untitled workspace confirmation.
    WorkspaceClose,
    /// Dirty editor group confirmation.
    GroupClose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InternalHoverGroup {
    Group(HoverGroup),
    Local(Id),
}

#[derive(Clone, Copy, Debug, Default)]
struct HoverScope {
    delay: Option<Duration>,
    group: Option<HoverGroup>,
}

struct HoverScopeGuard {
    prev: HoverScope,
}

impl Drop for HoverScopeGuard {
    fn drop(&mut self) {
        HOVER_SCOPE.with(|s| s.set(self.prev));
    }
}

/// Runs `f` with the ambient workbench hover delay (`workbench.hover.delay`).
pub(crate) fn with_hover_delay<R>(delay: Duration, f: impl FnOnce() -> R) -> R {
    let prev = HOVER_SCOPE.with(|s| {
        let old = s.get();
        s.set(HoverScope {
            delay: Some(delay),
            ..old
        });
        old
    });
    let _guard = HoverScopeGuard { prev };
    sync_focus();
    f()
}

/// Runs `f` with the active per-bar [`HoverGroup`] so warm handoffs stay isolated to that bar.
pub fn with_hover_group<R>(group: HoverGroup, f: impl FnOnce() -> R) -> R {
    let _guard = enter_hover_group(group);
    f()
}

pub(crate) fn enter_hover_group(group: HoverGroup) -> impl Drop {
    let prev = HOVER_SCOPE.with(|s| {
        let old = s.get();
        s.set(HoverScope {
            group: Some(group),
            ..old
        });
        old
    });
    HoverScopeGuard { prev }
}

pub(crate) fn current_hover_delay() -> Duration {
    HOVER_SCOPE.with(|s| s.get().delay.unwrap_or(TOOLTIP_DELAY))
}

pub(crate) fn current_hover_group() -> Option<HoverGroup> {
    HOVER_SCOPE.with(|s| s.get().group)
}

pub(super) fn current_internal_group(ui: &mut Ui<'_>, anchor: &Response) -> InternalHoverGroup {
    if let Some(group) = current_hover_group() {
        return InternalHoverGroup::Group(group);
    }
    // cpui locals belong to the parent container. Only siblings share a standalone warm window.
    InternalHoverGroup::Local(ui.local_mut("hover-group", || anchor.id(), |id| *id))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    id: Id,
    group: Group,
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    Pending(Target, Duration),
    Visible(Target, bool),
    Leaving(Target, Duration),
    Warm(Group, Duration),
}

impl Phase {
    fn target(self) -> Option<Target> {
        match self {
            Self::Pending(t, _) | Self::Visible(t, _) | Self::Leaving(t, _) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Label {
    target: Target,
    key: Option<u64>,
    card: Rect,
    anchor: Rect,
}

#[derive(Clone, Copy, Default)]
struct Controller {
    phase: Phase,
    label: Option<Label>,
    suppressed: Option<(Id, Rect, u64)>,
    seen: bool,
    pointer: Option<(f32, f32)>,
    anchor_pointer: Option<(f32, f32)>,
    over_anchor: bool,
    over_card: bool,
    menu_open: bool,
    pointer_dismissed: bool,
    dismissed_focus: Option<Id>,
    focus: Option<Id>,
}

thread_local! {
    static HOVER_SCOPE: Cell<HoverScope> = Cell::new(HoverScope::default());
    static STATE: Cell<Controller> = Cell::new(Controller::default());
    static ANCHORS: RefCell<Vec<Rect>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn reset() {
    STATE.set(Controller::default());
    HOVER_SCOPE.set(HoverScope::default());
}

/// Returns the visible tooltip's anchor.
#[must_use]
pub fn active_tooltip_id() -> Option<Id> {
    match STATE.get().phase {
        Phase::Visible(t, _) | Phase::Leaving(t, _) => Some(t.id),
        _ => None,
    }
}

/// Returns whether Alt has pinned the current tooltip.
#[must_use]
pub fn is_tooltip_alt_locked() -> bool {
    matches!(STATE.get().phase, Phase::Visible(_, true))
}

// Snapshot key events before editor and menu handlers take them. Escape
// dismisses the hover without consuming the owning widget's key event.
pub(crate) fn begin_frame(ui: &mut Ui<'_>) {
    let mut state = ui.local("workbench-hover", Controller::default);
    state.seen = false;
    state.input(ui);
    // Check the last layout before painting so a later sibling can take over
    // without drawing the old card underneath it for one frame.
    let mut anchors = ui.local_mut("hover-anchors", Vec::<Rect>::new, std::mem::take);
    // The card blocks anchors underneath it, without extending its mouseout timer.
    state.over_card = state.label.is_some_and(|label| {
        state.pointer.is_some_and(|(x, y)| label.card.contains(x, y))
            && match state.phase {
                Phase::Visible(..) => true,
                Phase::Leaving(_, left) => ui.elapsed().saturating_sub(left) < MOUSE_OUT_DELAY,
                _ => false,
            }
    });
    state.over_anchor = !state.over_card && state
        .pointer
        .is_some_and(|(x, y)| anchors.iter().any(|r| r.contains(x, y)));
    if let Some((_, bounds, _)) = state.suppressed {
        if state.pointer.is_some_and(|(x, y)| bounds.contains(x, y)) {
            state.over_anchor = false;
        } else {
            state.suppressed = None;
        }
    }
    anchors.clear();
    ANCHORS.set(anchors);
    STATE.set(state);
}

pub(crate) fn anchor_pointer() -> Option<(f32, f32)> {
    STATE.get().anchor_pointer
}

fn label_id(text: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    text.hash(&mut hash);
    hash.finish()
}

impl VscHoverTooltip {
    pub(in crate::vsc_ui) fn remember_card(text: Option<&str>, card: Rect, anchor: Rect) {
        let mut state = STATE.get();
        if let Phase::Visible(target, _) = state.phase {
            state.label = Some(Label {
                target,
                key: text.map(label_id),
                card,
                anchor,
            });
            STATE.set(state);
        }
    }

    pub(in crate::vsc_ui) fn leaving_label() -> Option<(Rect, Rect)> {
        let state = STATE.get();
        let label = state.label?;
        matches!(state.phase, Phase::Leaving(..)).then_some((label.card, label.anchor))
    }
}

/// Returns the visible card and its anchor in window coordinates.
#[must_use]
pub fn hover_card_rect() -> Option<(Rect, Rect)> {
    let label = STATE.get().label?;
    (active_tooltip_id() == Some(label.target.id)).then_some((label.card, label.anchor))
}

fn sync_focus() {
    let mut state = STATE.get();
    state.focus = action::keyboard_focus();
    if state.focus != state.dismissed_focus {
        state.dismissed_focus = None;
    }
    STATE.set(state);
}

pub(crate) fn end_frame(ui: &mut Ui<'_>) {
    let mut state = STATE.get();
    if !state.seen && state.phase.target().is_some() {
        state.phase = Phase::Idle;
    }
    // cpui hit-tests the previous layout. Retain the identity through the frame
    // that removes the card, until the newly exposed anchor can be visited.
    if let Some(label) = state.label {
        let exposed = matches!(state.phase, Phase::Warm(..))
            && state.pointer.is_some_and(|(x, y)| label.card.contains(x, y));
        if !exposed && !matches!(state.phase, Phase::Visible(t, _) | Phase::Leaving(t, _) if t == label.target) {
            state.label = None;
        }
    }
    STATE.set(state);
    if state.over_card && state.label.is_some() {
        ui.set_cursor(cpui::CursorIcon::Default);
    }
    ui.local_mut("workbench-hover", Controller::default, |c| *c = state);
    ui.local_mut("hover-anchors", Vec::new, |a| *a = ANCHORS.take());
}

impl Controller {
    fn dismiss(&mut self) {
        self.phase = Phase::Idle;
        self.label = None;
        self.suppressed = None;
        self.pointer_dismissed = true;
        self.dismissed_focus = self.focus;
    }

    fn input(&mut self, ui: &Ui<'_>) {
        let menu_open = floating_menu::active_menu_rect().is_some();
        if self.pointer != ui.pointer() || (self.menu_open && !menu_open) {
            if matches!(self.phase, Phase::Warm(..)) {
                self.label = None;
            }
            self.pointer = ui.pointer();
            self.pointer_dismissed = false;
            self.dismissed_focus = self.focus;
        }
        self.menu_open = menu_open;
        let i = ui.input();
        // QuickInputHoverDelegate keeps the picker hint while filtering.
        let typing =
            !i.keys.is_empty() || !i.text.is_empty() || i.shortcuts.iter().any(|s| !s.mods.alt);
        let quick = self
            .phase
            .target()
            .is_some_and(|t| t.group == Group::Group(HoverGroup::QuickInput));
        if !ui.window_focused()
            || i.pressed
            || i.down
            || i.released
            || i.secondary
            || i.middle_pressed
            || i.middle_down
            || i.middle_released
            || i.cancel
            || i.scroll != 0.
            || i.scroll_x != 0.
            || i.keys.contains(&Key::Escape)
            || (typing && !quick)
            || menu_open
        {
            self.dismiss();
        }
    }

    // hover.ts:81–94 and hoverService.ts:283–286 use the displayed content as identity.
    // The previous card owns its mouseout timer even when the new label is in another bar.
    fn duplicate(
        &mut self,
        ui: &mut Ui<'_>,
        target: Target,
        rect: Rect,
        delay: Duration,
        label: &dyn Display,
    ) -> bool {
        let matches = |key| {
            let mut text = super::StackBuf::<1024>::new();
            write!(text, "{label}").is_ok() && label_id(text.as_str()) == key
        };
        if let Some((id, _, key)) = self.suppressed {
            if id == target.id && matches(key) {
                return true;
            }
            self.suppressed = None;
        }
        let Some(old) = self.label else { return false };
        let Some(key) = old.key else { return false };
        if old.target == target || self.pointer.is_none() {
            return false;
        }
        let now = ui.elapsed();
        let left = match self.phase {
            Phase::Visible(_, false) => now,
            Phase::Warm(_, left) | Phase::Leaving(_, left) => left,
            _ => return false,
        };
        let remaining = MOUSE_OUT_DELAY.saturating_sub(now.saturating_sub(left));
        // Revealing the same content under a departing card continues its dwell.
        if self.pointer.is_some_and(|(x, y)| old.card.contains(x, y)) {
            if matches(key) {
                self.phase = Phase::Pending(target, left);
            }
            return false;
        }
        if delay >= remaining || !matches(key) {
            return false;
        }
        self.suppressed = Some((target.id, rect, key));
        self.over_anchor = false;
        if matches!(self.phase, Phase::Warm(..)) {
            // The old anchor was visited first. Paint the matching text in its original place.
            self.seen = true;
            ui.request_repaint_after(remaining);
        }
        self.phase = Phase::Leaving(old.target, left);
        true
    }

    fn update(&mut self, ui: &mut Ui<'_>, target: Target, hovered: bool, delay: Duration) -> bool {
        let now = ui.elapsed();
        let managed = HOVER_SCOPE.get().delay.is_some();
        let alt = ui.input().shortcuts.iter().any(|s| s.mods.alt);
        if let Phase::Visible(t, locked) = self.phase
            && (locked || alt)
        {
            self.phase = Phase::Visible(t, true);
            self.seen |= t == target;
            return t == target;
        }

        if !hovered {
            self.phase = match self.phase {
                Phase::Pending(t, _) if t == target => Phase::Idle,
                Phase::Visible(t, _) | Phase::Leaving(t, _) if t == target => {
                    let left = match self.phase {
                        Phase::Leaving(_, left) => left,
                        _ => now,
                    };
                    let remaining = MOUSE_OUT_DELAY.saturating_sub(now.saturating_sub(left));
                    if managed && !self.over_anchor && !remaining.is_zero() {
                        self.seen = true;
                        self.phase = Phase::Leaving(t, left);
                        ui.request_repaint_after(remaining);
                        return true;
                    }
                    Phase::Warm(t.group, left)
                }
                phase => phase,
            };
            return false;
        }

        self.seen = true;
        // hover.ts: WorkbenchHoverDelegate.timeLimit expires with the mouseout grace period.
        let warm_window = if managed {
            MOUSE_OUT_DELAY
        } else {
            TOOLTIP_WARM_WINDOW
        };
        let warm = match self.phase {
            Phase::Visible(t, _) => t.group == target.group,
            Phase::Warm(group, left) | Phase::Leaving(Target { group, .. }, left) => {
                group == target.group && now.saturating_sub(left) < warm_window
            }
            _ => false,
        };
        if warm {
            // hoverService.ts resolves the pointer when opening the card.
            // Re-entering during mouseout grace keeps the existing card.
            if self.phase.target() != Some(target) {
                self.anchor_pointer = self.pointer;
            }
            self.phase = Phase::Visible(target, alt);
            return true;
        }
        let since = match self.phase {
            Phase::Pending(t, since) if t == target => since,
            _ => now,
        };
        let remaining = delay.saturating_sub(now.saturating_sub(since));
        if remaining.is_zero() {
            self.anchor_pointer = self.pointer;
            self.phase = Phase::Visible(target, alt);
            return true;
        }
        self.phase = Phase::Pending(target, since);
        ui.request_repaint_after(remaining);
        false
    }
}

impl VscHoverTooltip {
    /// A newly revealed surface can receive a stationary pointer after its opener was clicked.
    pub(crate) fn enter_surface(ui: &Ui<'_>, bounds: Rect) {
        if ui.window_focused()
            && ui.input().released
            && ui.pointer().is_some_and(|(x, y)| bounds.contains(x, y))
        {
            let mut state = STATE.get();
            state.pointer_dismissed = false;
            STATE.set(state);
        }
    }

    pub(crate) fn dismiss_empty_tree(_ui: &Ui<'_>) {
        let mut state = STATE.get();
        if state
            .phase
            .target()
            .is_some_and(|t| t.group == Group::Group(HoverGroup::ExplorerTree))
        {
            state.dismiss();
            STATE.set(state);
        }
    }

    pub(super) fn should_show(
        ui: &mut Ui<'_>,
        anchor: &Response,
        delay: Duration,
        group: Group,
        bounds: Option<Rect>,
    ) -> bool {
        Self::submit(ui, anchor, delay, group, bounds, None)
    }

    pub(in crate::vsc_ui) fn should_show_label(
        ui: &mut Ui<'_>,
        anchor: &Response,
        delay: Duration,
        group: Option<HoverGroup>,
        label: &dyn Display,
    ) -> bool {
        let group = group.map_or_else(|| current_internal_group(ui, anchor), Group::Group);
        Self::submit(ui, anchor, delay, group, None, Some(label))
    }

    fn submit(
        ui: &mut Ui<'_>,
        anchor: &Response,
        delay: Duration,
        group: Group,
        bounds: Option<Rect>,
        label: Option<&dyn Display>,
    ) -> bool {
        let mut state = STATE.get();
        if HOVER_SCOPE.get().delay.is_none() {
            state.input(ui);
        } else {
            ANCHORS.with_borrow_mut(|a| a.push(bounds.unwrap_or_else(|| anchor.rect())));
            if state.seen {
                // Nested anchors submit their children first.
                return false;
            }
        }
        if anchor.clicked()
            || floating_menu::active_menu_rect().is_some()
            || select::dropdown_open()
        {
            state.dismiss();
            STATE.set(state);
            return false;
        }
        let id = anchor.id();
        let hovered = match state.focus.filter(|_| state.dismissed_focus.is_none()) {
            Some(focus) => focus == id,
            None => {
                !state.pointer_dismissed && !state.over_card
                    && bounds.map_or_else(
                        || anchor.hovered(),
                        |r| ui.pointer().is_some_and(|(x, y)| r.contains(x, y)),
                    )
            }
        };
        let target = Target { id, group };
        if hovered
            && anchor.hovered()
            && HOVER_SCOPE.get().delay.is_some()
            && let Some(label) = label
            && state.duplicate(ui, target, anchor.rect(), delay, label)
        {
            STATE.set(state);
            return state.seen;
        }
        let show = state.update(ui, target, hovered, delay);
        STATE.set(state);
        show
    }
}
