//! High-contrast defaults from Code - OSS 1.151.1 workbench/common/theme.ts,
//! platform/theme/common/colors/{baseColors,editorColors,menuColors}.ts.

use crate::{ModernUiInputs, Rgba8, ThemePackage, WorkbenchColors};

impl ThemePackage {
    /// High contrast is a property of the contributed scheme, independent of its display name.
    #[must_use]
    pub fn is_high_contrast(&self) -> bool {
        self.high_contrast.is_some()
    }
}

// Keep only the overrides needed to resolve inherited colors again after user customizations.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HighContrast {
    contrast: Option<Rgba8>,
    title_border: Option<Rgba8>,
    side_border: Option<Rgba8>,
    tab_border: Option<Rgba8>,
    panel_border: Option<Rgba8>,
    status_border: Option<Rgba8>,
    menu_border: Option<Rgba8>,
    separator: Option<Rgba8>,
    shell: Option<Rgba8>,
    tabs: Option<Rgba8>,
    connected: Option<Rgba8>,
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
            "titleBar.border" => &mut self.title_border,
            "sideBar.border" => &mut self.side_border,
            "tab.border" => &mut self.tab_border,
            "panel.border" => &mut self.panel_border,
            "statusBar.border" => &mut self.status_border,
            "menu.border" => &mut self.menu_border,
            "menu.separatorBackground" => &mut self.separator,
            "modernUI.shellBackground" => &mut self.shell,
            "editorGroupHeader.tabsBackground" => &mut self.tabs,
            "editorGroupHeader.connectedTabsBackground" => &mut self.connected,
            "modernTab.activeBackground" => &mut self.modern_active,
            "modernEditorTab.activeBackground" => &mut self.modern_editor_active,
            "tab.activeBackground" => &mut self.active,
            "tab.inactiveBackground" => &mut self.inactive,
            _ => return,
        };
        *slot = value;
    }

    pub fn resolve(&self, c: &mut WorkbenchColors, modern: &mut ModernUiInputs) {
        let border = self
            .contrast
            .unwrap_or_else(|| Rgba8::rgb(if modern.is_dark { 0x6fc3df } else { 0x0f4a85 }));
        c.title_bar_border = self.title_border.unwrap_or(border);
        c.side_bar_border = self.side_border.unwrap_or(border);
        c.tab_border = self.tab_border.unwrap_or(border);
        c.panel_border = self.panel_border.unwrap_or(border);
        c.status_bar_border = self.status_border.unwrap_or(border);
        c.menu.border = self.menu_border.unwrap_or(border);
        c.menu.separator_background = self.separator.unwrap_or(border);

        // Null tab backgrounds reveal the editor group, including when its color is customized.
        c.tab_bar_bg = self.tabs.unwrap_or(c.editor_bg);
        c.tab_inactive_bg = self.inactive.unwrap_or(c.tab_bar_bg);
        c.tab_active_bg = self.active.unwrap_or(c.editor_bg);
        c.connected_tab_active_bg = self
            .modern_editor_active
            .or(self.modern_active)
            .unwrap_or(c.editor_bg);
        modern.connected_tabs_bg = Some(self.connected.unwrap_or(c.tab_bar_bg));
        modern.shell_bg = self.shell;
    }
}
