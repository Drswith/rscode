//! Global Notifications Center, Status Bar Bell & Floating Progress Toast Stack
//! (`DRS-327`, `ADR-0005` Decision E).

mod action_hover;
pub mod bridge;
pub mod center;
pub mod store;
pub mod toasts;

use cpui::{Color, CursorIcon, Side, Ui};
use rscode_theme::VsCodeIconTheme;
use rscode_workspace::{CommandDescriptor, CommandId, CommandRegistry, KeychordMachine, WhenContext};

pub use bridge::extract_file_links;
pub use store::{
    MAX_VISIBLE_TOASTS, NotificationItem, NotificationLayoutRects, NotificationsStore,
};
pub use toasts::{
    INDETERMINATE_TICK_INTERVAL, NotificationUiActions, TOAST_INSET_PX, TOAST_STACK_GAP_PX,
};

use std::path::PathBuf;
use rscode_lsp::LspServerId;

/// Monotonic identifier for a notification entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotificationId(pub u64);

/// Visual severity of a notification card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationSeverity {
    /// Informational message (blue `info` icon).
    Info,
    /// Warning message (yellow `warning` icon).
    Warning,
    /// Error message (red `error` icon; always pops toast even in DND).
    Error,
}

impl NotificationSeverity {
    /// Codicon glyph identifier.
    #[must_use]
    pub const fn icon_name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    /// Unicode fallback glyph when the codicon font lacks an entry.
    #[must_use]
    pub const fn fallback_glyph(self) -> &'static str {
        match self {
            Self::Info => "ℹ",
            Self::Warning => "△",
            Self::Error => "⊗",
        }
    }
}

/// Originating subsystem shown in the card's `Source: <label>` footer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationSource {
    /// Language server instance (e.g. `"rust-analyzer"`, `"vtsls"`).
    Lsp(String),
    /// Source Control / Git subprocess worker.
    Git,
    /// Workspace task runner (`tasks.json` / Cargo / Make).
    Tasks,
    /// Sandboxed extension or `.vsix` manager.
    Extension(String),
    /// Internal workbench subsystem.
    System(String),
}

impl NotificationSource {
    /// Human-readable source label.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Lsp(name) | Self::Extension(name) | Self::System(name) => name.as_str(),
            Self::Git => "Git",
            Self::Tasks => "Tasks",
        }
    }

    /// Pre-formatted `"Source: <label>"` footer string.
    #[must_use]
    pub fn footer(&self) -> String {
        format!("Source: {}", self.label())
    }
}

/// Pure-CPU progress bar state attached to a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationProgress {
    /// No progress bar.
    None,
    /// Determinate percentage clamped to `0..=100`.
    Determinate(u8),
    /// Indeterminate streaming bar (event-gated repaint while visible & focused).
    Indeterminate,
}

/// Action dispatched when a notification button is clicked.
#[derive(Clone, Debug)]
pub enum NotificationActionKind {
    /// Sends a JSON-RPC response for an LSP `window/showMessageRequest`.
    LspMessageResponse {
        /// Owning server ID.
        server_id: LspServerId,
        /// Original JSON-RPC request ID.
        rpc_id: serde_json::Value,
        /// Selected `MessageActionItem` payload.
        action_item: Option<lsp_types::MessageActionItem>,
    },
    /// Executes a workbench command.
    Command(CommandId),
    /// Navigates to a file location in the editor.
    OpenLocation {
        /// Workspace-relative or absolute path.
        path: PathBuf,
        /// 1-based line number.
        line_1: u32,
        /// 1-based column number.
        col_1: u32,
    },
    /// Generic named callback identifier (useful for extensions/tests).
    Custom(String),
}

/// Action button rendered in a notification footer.
#[derive(Clone, Debug)]
pub struct NotificationAction {
    /// Button caption.
    pub label: String,
    /// Primary buttons use the theme accent background.
    pub is_primary: bool,
    /// Dispatch payload.
    pub kind: NotificationActionKind,
}

/// Clickable file/line link embedded in a notification body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationLink {
    /// Display caption (e.g. `"src/main.rs:12:5"`).
    pub label: String,
    /// Target file path.
    pub path: PathBuf,
    /// 1-based line number.
    pub line_1: u32,
    /// 1-based column number.
    pub col_1: u32,
}

use crate::tooltip::workbench_tooltip_owned;
use crate::{WorkbenchApp, WorkbenchFontKinds, render_codicon};

/// Canonical VS Code command: `notifications.showList`.
pub const CMD_SHOW_LIST: CommandId = CommandId("notifications.showList");
/// Canonical VS Code command: `notifications.clearAll`.
pub const CMD_CLEAR_ALL: CommandId = CommandId("notifications.clearAll");
/// Canonical VS Code command: `notifications.toggleDoNotDisturbMode`.
pub const CMD_TOGGLE_DND: CommandId = CommandId("notifications.toggleDoNotDisturbMode");

/// Registers the three canonical Notifications commands into `registry`.
pub fn register_commands(registry: &mut CommandRegistry) {
    registry.register(CommandDescriptor {
        id: CMD_SHOW_LIST,
        category: "Notifications",
        title: "Show Notifications",
    });
    registry.register(CommandDescriptor {
        id: CMD_CLEAR_ALL,
        category: "Notifications",
        title: "Clear All Notifications",
    });
    registry.register(CommandDescriptor {
        id: CMD_TOGGLE_DND,
        category: "Notifications",
        title: "Toggle Do Not Disturb Mode",
    });
}

/// Renders the rightmost Status Bar bell entry (`bell` / `bell-dot` / `bell-slash` / `bell-slash-dot`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_bell_item(
    store: &mut NotificationsStore,
    ui: &mut Ui<'_>,
    item_h: f32,
    is_modern: bool,
    hover_bg: Color,
    fg: Color,
    hover_fg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> bool {
    store.ensure_tooltip_fresh();
    let icon_name = store.bell_icon_name();
    let fallback = if store.do_not_disturb { "🔕" } else { "🔔" };
    // statusbarpart.css:134 and Modern statusBar.css:92 override both end margins.
    let inset = if is_modern { 6 } else { 8 };
    let mut style = cpui::Style::row().h(item_h).px(inset).items_center();
    if is_modern { style = style.rounded(crate::vsc_ui::STATUS_BAR_ITEM_RADIUS); }
    let key = 0x5b00_00ff_u64;
    let last_rect = ui.local_mut(key, || cpui::Rect::new(0.0, 0.0, 0.0, 0.0), |r| *r);
    let hovered = ui
        .input()
        .pointer
        .is_some_and(|(px, py)| last_rect.w > 0.0 && last_rect.contains(px, py));
    let item_fg = if hovered { hover_fg } else { fg };
    let (_, bell_resp) = ui.container(style).hover(|s| s.bg(hover_bg))
        .active(crate::status_bar::pressed_item)
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, icon_name, fallback, 16.0, item_fg);
        });
    let rect = bell_resp.rect();
    if rect.w > 0.0 && rect != last_rect {
        ui.local_mut(key, || rect, |r| *r = rect);
    }
    store.rects.bell_rect = Some(rect);
    if bell_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip_owned(
        ui,
        &bell_resp,
        store.bell_tooltip(),
        None,
        Side::Top,
        keymap,
        when_ctx,
    );
    crate::vsc_ui::action::button(ui, &bell_resp, "status", true)
}

impl WorkbenchApp {
    /// Dispatches Notifications commands; returns `true` if `id` was handled.
    pub(crate) fn execute_notification_command(&mut self, id: CommandId) -> bool {
        match id {
            CMD_SHOW_LIST => {
                self.notifications.open_center();
                true
            }
            CMD_CLEAR_ALL => {
                self.clear_all_notifications();
                true
            }
            CMD_TOGGLE_DND => {
                self.notifications.toggle_dnd();
                true
            }
            _ => false,
        }
    }

    /// Renders floating Toast cards or the scrollable `NOTIFICATIONS` Center popover.
    ///
    /// Performs zero allocations and schedules zero timers when idle.
    pub(crate) fn render_notifications_overlay(&mut self, ui: &mut Ui<'_>, win_w: f32, win_h: f32) {
        // Clear toast/center rects while preserving `bell_rect` just written by `render_status_bar`.
        let bell_rect = self.notifications.rects.bell_rect;
        self.notifications.clear_frame_rects();
        self.notifications.rects.bell_rect = bell_rect;

        let has_toasts = self.notifications.has_visible_toasts();
        if !self.notifications.center_open && !has_toasts {
            self.notifications.last_indeterminate_tick = None;
            return;
        }

        // Event-gated wakeup strictly while an indeterminate progress item is visible & focused.
        toasts::drive_indeterminate_progress(&mut self.notifications, ui);

        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let mut actions = NotificationUiActions::default();

        if self.notifications.center_open {
            center::render_notifications_center(
                ui,
                &mut self.notifications,
                self.nls_catalog.as_ref(),
                win_w,
                win_h,
                &self.active_theme,
                icons,
                self.font_kinds,
                &mut actions,
            );
        } else {
            toasts::render_toast_stack(
                ui,
                &mut self.notifications,
                win_w,
                win_h,
                &self.active_theme,
                icons,
                self.font_kinds,
                &mut actions,
            );
        }

        if let Some((id, action_idx)) = actions.action_clicked {
            self.dispatch_notification_action(id, action_idx);
        }
        if let Some((path, line_1, col_1)) = actions.link_clicked {
            self.jump_to_location(
                &path,
                line_1.saturating_sub(1),
                col_1.saturating_sub(1),
                true,
            );
        }
        if let Some(id) = actions.collapse_id {
            self.notifications.collapse_toast(id);
        }
        if let Some(id) = actions.dismiss_id {
            self.dismiss_notification(id);
        }
        if actions.toggle_dnd {
            self.notifications.toggle_dnd();
        }
        if actions.clear_all {
            self.clear_all_notifications();
        }
        if actions.close_center {
            self.notifications.close_center();
        }
    }
}
