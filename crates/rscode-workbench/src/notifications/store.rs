//! Global Notifications state store (`DRS-327`, `ADR-0005` Decision E).
//!
//! Pre-formats footer strings and bell tooltips on mutation so steady frames
//! perform zero heap allocations.

use std::fmt::Write as _;
use std::time::Instant;

use cpui::Rect;
use rscode_lsp::LspServerId;

pub use super::{
    NotificationAction, NotificationActionKind, NotificationId, NotificationLink,
    NotificationProgress, NotificationSeverity, NotificationSource,
};

/// Single notification entry retained in [`NotificationsStore`].
#[derive(Clone, Debug)]
pub struct NotificationItem {
    /// Stable monotonic ID.
    pub id: NotificationId,
    /// Visual severity level.
    pub severity: NotificationSeverity,
    /// Main wrapping message body.
    pub message: String,
    /// Originating subsystem.
    pub source: NotificationSource,
    /// Pre-formatted `"Source: <label>"` footer (zero steady-frame alloc).
    pub source_footer: String,
    /// Optional progress bar state.
    pub progress: NotificationProgress,
    /// Optional key used to correlate `$/progress` updates.
    pub progress_key: Option<String>,
    /// Optional detail subtitle updated by `$/progress` reports.
    pub progress_message: Option<String>,
    /// Footer action buttons.
    pub actions: Vec<NotificationAction>,
    /// Clickable file/line links parsed from the message.
    pub links: Vec<NotificationLink>,
    /// Whether this entry contributes to the bell unread badge.
    pub unread: bool,
    /// Whether this entry is currently eligible to show in the floating Toast stack.
    pub toast_visible: bool,
    /// Urgent entries bypass Do Not Disturb suppression (errors and explicit user requests).
    pub urgent: bool,
    /// Pending LSP `window/showMessageRequest` to answer with `null` if dismissed/cleared.
    pub lsp_pending_request: Option<(LspServerId, serde_json::Value)>,
}

/// Maximum number of floating Toast cards shown simultaneously above the Status Bar.
pub const MAX_VISIBLE_TOASTS: usize = 3;

/// Cached bounding boxes from the latest render frame (used by hit-testing & tests).
#[derive(Clone, Debug, Default)]
pub struct NotificationLayoutRects {
    /// Status bar bell button rect.
    pub bell_rect: Option<Rect>,
    /// Open `NOTIFICATIONS` Center popover rect.
    pub center_rect: Option<Rect>,
    /// Floating Toast card rects `(id, rect)` ordered bottom-to-top.
    pub toast_rects: Vec<(NotificationId, Rect)>,
    /// Action button rects `(id, action_index, rect)`.
    pub action_rects: Vec<(NotificationId, usize, Rect)>,
    /// Collapse `∨` button rects `(id, rect)`.
    pub collapse_rects: Vec<(NotificationId, Rect)>,
    /// Dismiss `×` button rects `(id, rect)`.
    pub dismiss_rects: Vec<(NotificationId, Rect)>,
    /// Clear All button rect inside Center header.
    pub clear_all_rect: Option<Rect>,
    /// DND toggle button rect inside Center header.
    pub center_dnd_rect: Option<Rect>,
    /// Center header collapse chevron rect.
    pub center_collapse_rect: Option<Rect>,
}

/// Shared placement of the notification center and toast stack for this window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NotificationPosition {
    /// Above the right end of the status bar.
    #[default]
    BottomRight,
    /// Above the left end of the status bar.
    BottomLeft,
    /// Below the title bar.
    TopRight,
}

impl NotificationPosition {
    pub(super) fn x(self, width:f32, card:f32, inset:f32) -> f32 {
        if self == Self::BottomLeft { inset } else { (width-card-inset).max(inset) }
    }

    pub(super) fn top(self, inset:f32) -> Option<f32> {
        (self == Self::TopRight).then_some(crate::vsc_ui::TITLE_BAR_HEIGHT + inset)
    }
}

/// Central store for Notifications Center history, floating Toasts, and Do Not Disturb state.
pub struct NotificationsStore {
    /// All retained notifications, oldest first.
    pub items: Vec<NotificationItem>,
    /// Whether the scrollable `NOTIFICATIONS` Center popover is open.
    pub center_open: bool,
    /// Whether Do Not Disturb mode suppresses non-urgent Info/Warning Toasts.
    pub do_not_disturb: bool,
    /// Placement shared by all notification surfaces in this workbench.
    pub position: NotificationPosition,
    pub(super) muted_sources: Vec<NotificationSource>,
    /// Monotonic tick driving indeterminate progress animation (only while visible & focused).
    pub indeterminate_tick: u32,
    /// Timestamp of the last indeterminate progress tick.
    pub last_indeterminate_tick: Option<Instant>,
    /// Last action dispatched `(id, action_label)`.
    pub last_action_event: Option<(NotificationId, String)>,
    /// Latest rendered layout rectangles (cleared in place each frame).
    pub rects: NotificationLayoutRects,
    next_id: u64,
    cached_unread: usize,
    cached_bell_tooltip: String,
    dirty_tooltip: bool,
}

impl Default for NotificationsStore {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationsStore {
    /// Creates an empty store with zero heap allocations.
    #[must_use]
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            center_open: false,
            do_not_disturb: false,
            position: NotificationPosition::default(),
            muted_sources: Vec::new(),
            indeterminate_tick: 0,
            last_indeterminate_tick: None,
            last_action_event: None,
            rects: NotificationLayoutRects::default(),
            next_id: 1,
            cached_unread: 0,
            cached_bell_tooltip: String::new(),
            dirty_tooltip: true,
        }
    }

    /// Returns the cached unread notification count.
    #[must_use]
    pub const fn unread_count(&self) -> usize {
        self.cached_unread
    }

    /// Returns `true` if there is at least one unread notification.
    #[must_use]
    pub const fn has_unread(&self) -> bool {
        self.cached_unread > 0
    }

    /// Returns the Status Bar bell codicon name for the current unread/DND state.
    #[must_use]
    pub const fn bell_icon_name(&self) -> &'static str {
        match (self.do_not_disturb, self.cached_unread > 0) {
            (false, false) => "bell",
            (false, true) => "bell-dot",
            (true, false) => "bell-slash",
            (true, true) => "bell-slash-dot",
        }
    }

    /// Returns the cached Status Bar bell tooltip text (zero heap allocation).
    #[must_use]
    pub fn bell_tooltip(&self) -> &str {
        if self.cached_bell_tooltip.is_empty() {
            if self.do_not_disturb {
                "Do Not Disturb - No Notifications"
            } else {
                "No Notifications"
            }
        } else {
            self.cached_bell_tooltip.as_str()
        }
    }

    /// Pushes a new notification, honoring Do Not Disturb suppression rules.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        severity: NotificationSeverity,
        message: String,
        source: NotificationSource,
        progress: NotificationProgress,
        actions: Vec<NotificationAction>,
        links: Vec<NotificationLink>,
        urgent: bool,
        lsp_pending_request: Option<(LspServerId, serde_json::Value)>,
    ) -> NotificationId {
        let id = NotificationId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        let suppressed_by_dnd =
            (self.do_not_disturb || self.muted_sources.contains(&source)) && severity != NotificationSeverity::Error && !urgent;
        let toast_visible = !self.center_open && !suppressed_by_dnd;
        let source_footer = source.footer();
        self.items.push(NotificationItem {
            id,
            severity,
            message,
            source,
            source_footer,
            progress,
            progress_key: None,
            progress_message: None,
            actions,
            links,
            unread: true,
            toast_visible,
            urgent,
            lsp_pending_request,
        });
        self.recompute_unread();
        id
    }

    /// Inserts or updates a keyed progress notification (`$/progress`).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_progress(
        &mut self,
        key: String,
        severity: NotificationSeverity,
        source: NotificationSource,
        title: String,
        detail: Option<String>,
        percentage: Option<u32>,
        urgent: bool,
    ) -> NotificationId {
        let progress = match percentage {
            Some(p) => NotificationProgress::Determinate(p.min(100) as u8),
            None => NotificationProgress::Indeterminate,
        };
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|n| n.progress_key.as_deref() == Some(key.as_str()))
        {
            if let Some(msg) = detail {
                existing.progress_message = Some(msg);
            }
            if !title.is_empty() {
                existing.message = title;
            }
            existing.progress = progress;
            return existing.id;
        }
        let suppressed_by_dnd =
            (self.do_not_disturb || self.muted_sources.contains(&source)) && severity != NotificationSeverity::Error && !urgent;
        let toast_visible = !self.center_open && !suppressed_by_dnd;
        let id = NotificationId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        let source_footer = source.footer();
        self.items.push(NotificationItem {
            id,
            severity,
            message: title,
            source,
            source_footer,
            progress,
            progress_key: Some(key),
            progress_message: detail,
            actions: Vec::new(),
            links: Vec::new(),
            unread: true,
            toast_visible,
            urgent,
            lsp_pending_request: None,
        });
        self.recompute_unread();
        id
    }

    /// Completes a keyed progress notification, clearing its bar and hiding its toast.
    pub fn finish_progress(&mut self, key: &str, message: Option<String>) -> bool {
        let Some(existing) = self
            .items
            .iter_mut()
            .find(|n| n.progress_key.as_deref() == Some(key))
        else {
            return false;
        };
        existing.progress = NotificationProgress::None;
        existing.progress_key = None;
        if let Some(msg) = message {
            existing.progress_message = Some(msg);
        }
        existing.toast_visible = false;
        existing.unread = false;
        self.recompute_unread();
        true
    }

    /// Collapses a floating toast into the Center while keeping it unread (`bell-dot`).
    pub fn collapse_toast(&mut self, id: NotificationId) {
        if let Some(item) = self.items.iter_mut().find(|n| n.id == id) {
            item.toast_visible = false;
            item.unread = true;
        }
        self.recompute_unread();
    }

    /// Dismisses a notification permanently and returns any pending LSP request to cancel.
    pub fn dismiss(&mut self, id: NotificationId) -> Option<(LspServerId, serde_json::Value)> {
        let pos = self.items.iter().position(|n| n.id == id)?;
        let removed = self.items.remove(pos);
        self.recompute_unread();
        removed.lsp_pending_request
    }

    /// Clears all notifications and returns any pending LSP requests to answer with `null`.
    pub fn clear_all(&mut self) -> Vec<(LspServerId, serde_json::Value)> {
        let mut pending = Vec::new();
        for item in self.items.drain(..) {
            if let Some(req) = item.lsp_pending_request {
                pending.push(req);
            }
        }
        self.last_indeterminate_tick = None;
        self.recompute_unread();
        pending
    }

    /// Toggles Do Not Disturb mode.
    pub fn toggle_dnd(&mut self) {
        self.do_not_disturb = !self.do_not_disturb;
        self.refresh_tooltip_cache();
    }

    /// Opens the `NOTIFICATIONS` Center popover.
    pub fn open_center(&mut self) {
        self.center_open = true;
    }

    /// Closes the `NOTIFICATIONS` Center popover.
    pub fn close_center(&mut self) {
        self.center_open = false;
    }

    /// Closes the `NOTIFICATIONS` Center popover if it is currently open, returning `true` when consumed.
    pub fn close_center_if_open(&mut self) -> bool {
        if self.center_open {
            self.center_open = false;
            true
        } else {
            false
        }
    }

    /// Toggles the `NOTIFICATIONS` Center popover.
    pub fn toggle_center(&mut self) {
        self.center_open = !self.center_open;
    }

    /// Returns `true` when any floating toast is currently visible (and Center is closed).
    #[must_use]
    pub fn has_visible_toasts(&self) -> bool {
        !self.center_open && self.items.iter().any(|n| n.toast_visible)
    }

    /// Returns `true` when an indeterminate progress bar is currently rendered on screen.
    #[must_use]
    pub fn has_visible_indeterminate_progress(&self) -> bool {
        if self.center_open {
            return self
                .items
                .iter()
                .any(|n| n.progress == NotificationProgress::Indeterminate);
        }
        self.items
            .iter()
            .rev()
            .filter(|n| n.toast_visible)
            .take(MAX_VISIBLE_TOASTS)
            .any(|n| n.progress == NotificationProgress::Indeterminate)
    }

    /// Clears cached per-frame rects without deallocating backing storage.
    pub fn clear_frame_rects(&mut self) {
        self.rects.bell_rect = None;
        self.rects.center_rect = None;
        self.rects.toast_rects.clear();
        self.rects.action_rects.clear();
        self.rects.collapse_rects.clear();
        self.rects.dismiss_rects.clear();
        self.rects.clear_all_rect = None;
        self.rects.center_dnd_rect = None;
        self.rects.center_collapse_rect = None;
    }

    /// Refreshes the cached tooltip string only when unread count or DND changed.
    pub fn ensure_tooltip_fresh(&mut self) {
        if self.dirty_tooltip {
            self.refresh_tooltip_cache();
        }
    }

    fn recompute_unread(&mut self) {
        self.cached_unread = self.items.iter().filter(|n| n.unread).count();
        self.dirty_tooltip = true;
        self.refresh_tooltip_cache();
    }

    fn refresh_tooltip_cache(&mut self) {
        self.cached_bell_tooltip.clear();
        let n = self.cached_unread;
        if self.do_not_disturb {
            if n == 0 {
                self.cached_bell_tooltip
                    .push_str("Do Not Disturb - No Notifications");
            } else {
                let _ = write!(&mut self.cached_bell_tooltip, "Do Not Disturb - {n} New Notifications");
            }
        } else if n == 0 {
            self.cached_bell_tooltip.push_str("No Notifications");
        } else {
            let _ = write!(&mut self.cached_bell_tooltip, "{n} New Notifications");
        }
        self.dirty_tooltip = false;
    }
}
