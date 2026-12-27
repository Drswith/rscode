//! workbench/common/theme.ts:928–963. Resolve inheritance after customization overlays.

use super::{Rgba8, WorkbenchColors};

/// Explicit notification colors. Missing entries inherit the current widget or editor token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NotificationTokens {
    /// `notifications.background`
    pub bg: Option<Rgba8>,
    /// `notifications.foreground`
    pub fg: Option<Rgba8>,
    /// `notifications.border`
    pub border: Option<Rgba8>,
    /// `notificationCenter.border`
    pub center_border: Option<Rgba8>,
    /// `notificationToast.border`
    pub toast_border: Option<Rgba8>,
    /// `notificationCenterHeader.background`
    pub header_bg: Option<Rgba8>,
    /// `notificationCenterHeader.foreground`
    pub header_fg: Option<Rgba8>,
    /// `notificationLink.foreground`
    pub link_fg: Option<Rgba8>,
    /// `notificationsInfoIcon.foreground`
    pub info: Option<Rgba8>,
    /// `notificationsWarningIcon.foreground`
    pub warning: Option<Rgba8>,
    /// `notificationsErrorIcon.foreground`
    pub error: Option<Rgba8>,
}

impl NotificationTokens {
    pub(super) const EMPTY: Self = Self {
        bg: None,
        fg: None,
        border: None,
        center_border: None,
        toast_border: None,
        header_bg: None,
        header_fg: None,
        link_fg: None,
        info: None,
        warning: None,
        error: None,
    };
}

impl WorkbenchColors {
    /// Background shared by notification toasts and the center.
    pub fn notification_bg(&self) -> Rgba8 {
        self.notifications.bg.unwrap_or(self.widget_surface.editor_widget_background)
    }

    /// Text color shared by notification toasts and the center.
    pub fn notification_fg(&self) -> Rgba8 {
        self.notifications.fg.unwrap_or(self.widget_surface.editor_widget_foreground)
    }

    /// The header inherits the notification surface with scaled HSL lightness (color.ts:453).
    pub fn notification_header_bg(&self, dark: bool) -> Rgba8 {
        self.notifications.header_bg.unwrap_or_else(|| {
            let bg = self.notification_bg();
            let (h, s, l) = bg.to_hsl();
            Rgba8::from_hsl(h, s, (l * if dark { 1.3 } else { 0.95 }).min(1.0), bg.a)
        })
    }
}
