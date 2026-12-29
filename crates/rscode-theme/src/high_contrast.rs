//! High-contrast defaults from Code - OSS 1.151.1 workbench/common/theme.ts,
//! platform/theme/common/colors/{baseColors,editorColors,menuColors,miscColors}.ts.

use crate::tokens::ExplicitSubpaletteFlags;
use crate::{ModernUiInputs, Rgba8, ThemePackage, WorkbenchColors};

impl ThemePackage {
    /// High contrast is a property of the contributed scheme, independent of its display name.
    #[must_use]
    pub fn is_high_contrast(&self) -> bool {
        self.high_contrast.is_some()
    }

    /// Floating surfaces use the contrast border in HC and the resolved Modern UI card otherwise.
    #[must_use]
    pub fn workbench_card_border(&self) -> Rgba8 {
        if self.is_high_contrast() {
            self.colors.widget_surface.surface_border
        } else {
            self.colors.card_border
        }
    }

    /// Only rows that paint a focus or selection outline can omit the dark selection fill.
    #[must_use]
    pub fn outlined_list_backgrounds(&self) -> (Rgba8, Rgba8) {
        let c = &self.colors;
        if let Some(hc) = &self.high_contrast
            && self.is_dark
        {
            let clear = Rgba8::rgba(0);
            return (
                hc.list_active.unwrap_or(clear),
                hc.list_inactive.unwrap_or(clear),
            );
        }
        (c.list_active_selection_bg, c.list_inactive_selection_bg)
    }

    /// Inactive windows fall back to the active frame when no separate color is available.
    #[must_use]
    pub fn window_border(&self, active: bool) -> Option<Rgba8> {
        if active {
            self.colors.window_active_border
        } else {
            self.colors
                .window_inactive_border
                .or(self.colors.window_active_border)
        }
    }
}

// Keep only the overrides needed to resolve inherited colors again after user customizations.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HighContrast {
    contrast: Option<Rgba8>,
    active_contrast: Option<Rgba8>,
    window_active: Option<Rgba8>,
    window_inactive: Option<Rgba8>,
    surface: Option<Rgba8>,
    scrollbar: Option<Rgba8>,
    scrollbar_hover: Option<Rgba8>,
    scrollbar_active: Option<Rgba8>,
    card: Option<Rgba8>,
    command_border: Option<Rgba8>,
    command_active_border: Option<Rgba8>,
    command_background: Option<Rgba8>,
    command_active_background: Option<Rgba8>,
    list_active: Option<Rgba8>,
    list_inactive: Option<Rgba8>,
    list_hover: Option<Rgba8>,
    title_border: Option<Rgba8>,
    side_border: Option<Rgba8>,
    tab_border: Option<Rgba8>,
    panel_border: Option<Rgba8>,
    status_border: Option<Rgba8>,
    menu_border: Option<Rgba8>,
    separator: Option<Rgba8>,
    shell: Option<Rgba8>,
    tabs: Option<Rgba8>,
    modern_active: Option<Rgba8>,
    modern_editor_active: Option<Rgba8>,
    active: Option<Rgba8>,
    inactive: Option<Rgba8>,
}

impl HighContrast {
    pub fn defaults(scheme: Option<&str>, dark: bool) -> (WorkbenchColors, Option<Self>) {
        let mut c = if dark {
            WorkbenchColors::vs_dark_defaults()
        } else {
            WorkbenchColors::vs_light_defaults()
        };
        let hc = matches!(
            scheme,
            Some("hcDark" | "hc" | "hc-black" | "hcLight" | "hc-light")
        );
        c.editor_bg = Rgba8::rgb(match (dark, hc) {
            (false, _) => 0xffffff,
            (true, false) => 0x1e1e1e,
            (true, true) => 0,
        });
        if !hc {
            c.tab_bar_bg = WorkbenchColors::default_tab_bar_bg(dark);
            return (c, None);
        }
        let fg = Rgba8::rgb(if dark { 0xffffff } else { 0x292929 });
        let bg = c.editor_bg;
        c.foreground = fg;
        c.icon_fg = fg;
        c.editor_fg = fg;
        c.title_bar_bg = bg;
        c.title_bar_fg = fg;
        c.side_bar_bg = bg;
        c.side_bar_fg = fg;
        c.activity_bar_bg = bg;
        c.activity_bar_fg = fg;
        c.activity_bar_inactive_fg = fg;
        c.status_bar_bg = bg;
        c.status_bar_fg = fg;
        c.tab_active_fg = fg;
        c.tab_inactive_fg = fg;
        c.panel_title_active_fg = fg;
        c.panel_title_inactive_fg = fg;
        c.focus_border = Rgba8::rgb(if dark { 0xf38518 } else { 0x006bbd });
        (c, Some(Self::default()))
    }

    pub fn record(&mut self, key: &str, value: Option<Rgba8>) {
        let slot = match key {
            "contrastBorder" => &mut self.contrast,
            "activeContrastBorder" => &mut self.active_contrast,
            "window.activeBorder" => &mut self.window_active,
            "window.inactiveBorder" => &mut self.window_inactive,
            "surface.border" => &mut self.surface,
            "scrollbarSlider.background" => &mut self.scrollbar,
            "scrollbarSlider.hoverBackground" => &mut self.scrollbar_hover,
            "scrollbarSlider.activeBackground" => &mut self.scrollbar_active,
            "modernUI.cardBorder" => &mut self.card,
            "commandCenter.border" => &mut self.command_border,
            "commandCenter.activeBorder" => &mut self.command_active_border,
            "commandCenter.background" => &mut self.command_background,
            "commandCenter.activeBackground" => &mut self.command_active_background,
            "list.activeSelectionBackground" => &mut self.list_active,
            "list.inactiveSelectionBackground" => &mut self.list_inactive,
            "list.hoverBackground" => &mut self.list_hover,
            "titleBar.border" => &mut self.title_border,
            "sideBar.border" => &mut self.side_border,
            "tab.border" => &mut self.tab_border,
            "panel.border" => &mut self.panel_border,
            "statusBar.border" => &mut self.status_border,
            "menu.border" => &mut self.menu_border,
            "menu.separatorBackground" => &mut self.separator,
            "modernUI.shellBackground" => &mut self.shell,
            "editorGroupHeader.tabsBackground" => &mut self.tabs,
            "modernTab.activeBackground" => &mut self.modern_active,
            "modernEditorTab.activeBackground" => &mut self.modern_editor_active,
            "tab.activeBackground" => &mut self.active,
            "tab.inactiveBackground" => &mut self.inactive,
            _ => return,
        };
        *slot = value;
    }

    pub fn resolve(
        &self,
        c: &mut WorkbenchColors,
        modern: &mut ModernUiInputs,
        flags: &mut ExplicitSubpaletteFlags,
    ) {
        let border = self
            .contrast
            .unwrap_or_else(|| Rgba8::rgb(if modern.is_dark { 0x6fc3df } else { 0x0f4a85 }));
        c.window_active_border = Some(self.window_active.unwrap_or(border));
        c.active_contrast_border = self.active_contrast.unwrap_or(c.focus_border);
        c.window_inactive_border = Some(self.window_inactive.unwrap_or(border));
        c.widget_surface.surface_border = self.card.or(self.surface).unwrap_or(border);
        flags.surface_border = true;
        // miscColors.ts:56–66 multiplies the resolved contrastBorder alpha.
        let fade = |factor: f32| border.with_alpha((f32::from(border.a) * factor).round() as u8);
        c.widget_surface.scrollbar_slider_background = self
            .scrollbar
            .unwrap_or_else(|| fade(if modern.is_dark { 0.6 } else { 0.4 }));
        c.widget_surface.scrollbar_slider_hover_background =
            self.scrollbar_hover.unwrap_or_else(|| fade(0.8));
        c.widget_surface.scrollbar_slider_active_background =
            self.scrollbar_active.unwrap_or(border);
        flags.scrollbar_bg = true;
        flags.scrollbar_hover_bg = true;
        flags.scrollbar_active_bg = true;
        c.title_bar_border = self.title_border.unwrap_or(border);
        c.side_bar_border = self.side_border.unwrap_or(border);
        c.tab_border = self.tab_border.unwrap_or(border);
        c.panel_border = self.panel_border.unwrap_or(border);
        c.status_bar_border = self.status_border.unwrap_or(border);
        c.menu.border = self.menu_border.unwrap_or(border);
        c.menu.separator_background = self.separator.unwrap_or(border);
        flags.menu_border = true;
        flags.menu_sep_bg = true;

        let clear = Rgba8::rgba(0);
        let command = &mut c.command_center;
        command.background = self.command_background.unwrap_or(clear);
        command.active_background = self.command_active_background.unwrap_or(clear);
        command.border = self.command_border.unwrap_or(border);
        command.active_border = self.command_active_border.unwrap_or(c.title_bar_fg);
        flags.cmd_bg = true;
        flags.cmd_active_bg = true;
        flags.cmd_border = true;
        flags.cmd_active_border = true;

        // Keep a visible fill for controls with no outline (Open Editors, extension pickers).
        let blue = Rgba8::rgba(0x0f4a851a);
        let (active, inactive) = if modern.is_dark {
            let defaults = WorkbenchColors::vs_dark_defaults();
            (
                defaults.list_active_selection_bg,
                defaults.list_inactive_selection_bg,
            )
        } else {
            (blue, blue)
        };
        c.list_active_selection_bg = self.list_active.unwrap_or(active);
        c.list_inactive_selection_bg = self.list_inactive.unwrap_or(inactive);
        c.list_hover_bg = self.list_hover.unwrap_or(if modern.is_dark {
            Rgba8::rgba(0xffffff1a)
        } else {
            blue
        });

        // Null tab backgrounds reveal the editor group, including when its color is customized.
        c.tab_bar_bg = self.tabs.unwrap_or(c.editor_bg);
        c.tab_inactive_bg = self.inactive.unwrap_or(c.tab_bar_bg);
        c.tab_active_bg = self.active.unwrap_or(c.editor_bg);
        c.connected_tab_active_bg = self
            .modern_editor_active
            .or(self.modern_active)
            .unwrap_or(c.editor_bg);
        modern.shell_bg = self.shell;
    }
}
