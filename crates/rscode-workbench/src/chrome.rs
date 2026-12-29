//! Title Bar chrome extracted from `chrome.rs` (`activity_bar.rs` owns the Activity Bar).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/titlebar.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/commandCenter.css`

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::editor_groups::EditorGroup;
use crate::menus::builders::{TitleBarContextAction, render_title_bar_context_menu};
use crate::menubar::MenuBarVisibility;
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{LAYOUT_CONTROL_RADIUS, LAYOUT_CONTROL_SIZE, TITLE_BAR_HEIGHT, VscCommandCenter, VscHoverTooltip};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

#[path = "activity_bar.rs"]
mod activity_bar;

impl WorkbenchApp {
    /// Returns the dynamic zero-allocation Command Center capsule label:
    /// workspace folder name, or active tab filename, or `"rscode"` fallback.
    #[must_use]
    pub fn command_center_title(&self) -> &str {
        if let Some(name) = self
            .workspace_index
            .as_ref()
            .and_then(|idx| idx.root().file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return name;
        }
        if let Some(name) = self
            .workspace_paths
            .first()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return name;
        }
        if let Some(tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .filter(|t| !t.title.is_empty())
        {
            return tab.title.as_str();
        }
        "rscode"
    }

    /// Formats `"<active_file> — <workspace>"` into a caller-owned stack buffer (zero heap alloc).
    fn format_command_center_label<'a>(&'a self, buf: &'a mut [u8; 192]) -> &'a str {
        let ws_name = self
            .workspace_index
            .as_ref()
            .and_then(|idx| idx.root().file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.workspace_paths
                    .first()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
            });
        let tab_title = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.title.as_str())
            .filter(|s| !s.is_empty());
        if let (Some(tab), Some(ws)) = (tab_title, ws_name) {
            let sep = " \u{2014} ";
            let total = tab.len() + sep.len() + ws.len();
            if total <= buf.len() {
                let (a, rest) = buf.split_at_mut(tab.len());
                a.copy_from_slice(tab.as_bytes());
                let (b, c) = rest.split_at_mut(sep.len());
                b.copy_from_slice(sep.as_bytes());
                c[..ws.len()].copy_from_slice(ws.as_bytes());
                if let Ok(s) = std::str::from_utf8(&buf[..total]) {
                    return s;
                }
            }
        }
        self.command_center_title()
    }

    pub(crate) fn render_title_bar(&mut self, ui: &mut Ui<'_>) {
        crate::vsc_ui::tooltip::capture_toast(self, ui);
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let hard_borders = metrics.has_hard_chrome_borders();
        let bg = to_cpui_color(self.colors.title_bar_bg);
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let border = to_cpui_color(self.colors.title_bar_border);
        let hover_bg = self.vsc_palette.toolbar_hover_bg;
        let active_bg = if !is_modern && self.is_dark_theme {
            // editorColors.ts: toolbar.activeBackground lightens the dark hover fill by 10%.
            cpui::Color {
                r: (hover_bg.r * 1.1).min(1.0),
                g: (hover_bg.g * 1.1).min(1.0),
                b: (hover_bg.b * 1.1).min(1.0),
                ..hover_bg
            }
        } else {
            self.vsc_palette.toolbar_active_bg
        };
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let insets = ui.title_bar_insets();
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(12.0);
        let (win_w, _) = ui.window_size();
        let row_h = if hard_borders {
            TITLE_BAR_HEIGHT - 1.0
        } else {
            TITLE_BAR_HEIGHT
        };

        let (_, state_anchor) = ui
            .container(Style::row().absolute().left(0.0).top(0.0).size(0.0, 0.0))
            .children_with_response(|_| {});
        let tb_state_id = state_anchor.id();
        let layout_controls_visible = ui.local_mut(tb_state_id, || true, |v| *v);

        let right_content_w = if layout_controls_visible {
            LAYOUT_CONTROL_SIZE * 4.0 + 4.0 * 3.0
        } else {
            0.0
        };
        let right_w = right_content_w + right_pad;
        // titlebarActions.ts:70 and editorActions.ts:1501,1536.
        const NAV: &str = "workbench.navigationControl.enabled";
        // browserTabManagementFeatures.ts:636,1003. "whenOpen" is truthy.
        const BROWSER: &str = "workbench.browser.showInTitleBar";
        const TABS: &str = "workbench.editor.showTabs";
        let nav_key = (NAV, self.settings_revision);
        let browser_key = (BROWSER, self.settings_revision);
        let browser = ui.local(browser_key, || self.resolved_settings()
            .effective_value(BROWSER, None).and_then(|v| v.as_bool()).unwrap_or(true));
        let navigation = ui.local(nav_key, || self.resolved_settings()
            .effective_value(NAV, None).and_then(|v| v.as_bool()).unwrap_or(true));
        let nav_group_w = if navigation { 22.0 + 4.0 + 22.0 + 10.0 } else { 0.0 };
        let center_right_pad = 6.0;
        const CLASSIC_MENUBAR_EST_W: f32 = 400.0;
        let expected_menubar_w = if self.native_menubar_active {
            0.0
        } else {
            match self.menu_bar_visibility {
                MenuBarVisibility::Hidden => 0.0,
                MenuBarVisibility::Toggle if !self.menubar_state.toggle_revealed => 0.0,
                MenuBarVisibility::Compact => 22.0,
                MenuBarVisibility::Classic | MenuBarVisibility::Toggle => {
                    if self.menubar_state.rendered_width > 0.0 {
                        self.menubar_state.rendered_width
                    } else {
                        CLASSIC_MENUBAR_EST_W
                    }
                }
            }
        };
        let left_w = left_pad + expected_menubar_w;
        let desired_capsule_w = VscCommandCenter::desired_width(win_w);
        let side_clearance = (left_w + nav_group_w + 8.0).max(right_w + 8.0);
        let max_capsule_w = (win_w - side_clearance * 2.0).max(0.0);
        let capsule_w = desired_capsule_w.min(max_capsule_w);
        // Center `(←→ + capsule + 6px)` together matching live Electron `ref-dom-boxes.json`
        // (`titlebar_center` `x=363.8, w=552.39`, `command_center` `center_x=666.0`).
        let center_group_w = nav_group_w + capsule_w + center_right_pad;
        let left_spacer = (win_w * 0.5 - center_group_w * 0.5 - left_w).max(0.0);
        let right_spacer = (win_w * 0.5 - center_group_w * 0.5 - right_w).max(0.0);

        let when_ctx = self.when_context();
        // hoverService.ts: restoring the capsule after Quick Input closes does not
        // generate a fresh mouse-over while the pointer remains stationary.
        let pointer = ui.pointer();
        let rearm_hover = ui.local_mut("command-center-dismissed", || None, |covered_at| {
            if self.quick_input_open {
                *covered_at = pointer;
            } else if *covered_at != pointer {
                *covered_at = None;
            }
            covered_at.is_none()
        });
        self.last_command_center_rect = None;
        let mut child_secondary_clicked = false;
        let mut open_keybindings = false;
        let mut toggle_sb_cmd = false;
        let mut toggle_panel_cmd = false;
        let mut toggle_aux_cmd = false;
        let mut toggle_nav = false;
        let mut toggle_browser = false;
        let mut toggle_cc_from_lc = false;
        let mut toggle_lc_from_lc = false;
        // Center capsule vertically at `y=6.5` matching live Electron `ref-dom-boxes.json` (`dy = 0.0`).
        let modern_pt = if is_modern { 1.0 } else { 0.0 };

        let (_, tb_resp) = ui
            .container(Style::column().w_fill().h(TITLE_BAR_HEIGHT).bg(bg))
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(row_h)
                        .pl(left_pad)
                        .pr(right_pad)
                        .pt(modern_pt)
                        .items_center(),
                )
                .drag_window()
                .children(|ui| {
                    // Zone 1 (Left): custom menubar on Win/Linux or when enabled (zero fake brand on macOS).
                    self.render_title_bar_menubar(ui);

                    // commandCenterControl.ts hides the center while a top-aligned picker is open.
                    if self.window_command_center && !self.quick_input_open && capsule_w >= 80.0 {
                        if left_spacer > 0.0 {
                            ui.container(Style::row().w(left_spacer).h(row_h));
                        }

                        let can_back = self.nav_history.can_go_back();
                        let can_fwd = self.nav_history.can_go_forward();
                        let mut label_buf = [0u8; 192];
                        let title = self.format_command_center_label(&mut label_buf);
                        let icons = if self.is_dark_theme {
                            &self.icon_theme_dark
                        } else {
                            &self.icon_theme_light
                        };
                        let mut nav_cmd: Option<CommandId> = None;
                        let mut capsule_clicked = false;
                        let mut capsule_rect: Option<cpui::Rect> = None;
                        ui.row().items_center().children(|ui| {
                            if navigation {
                                ui.row().items_center().gap(4).pr(10).children(|ui| {
                                    for (enabled, icon_name, fallback, tip, cmd) in [
                                        (
                                            can_back,
                                            "arrow-left",
                                            "←",
                                            "Go Back",
                                            CommandId::NAVIGATE_BACK,
                                        ),
                                        (
                                            can_fwd,
                                            "arrow-right",
                                            "→",
                                            "Go Forward",
                                            CommandId::NAVIGATE_FORWARD,
                                        ),
                                    ] {
                                        let icon_color = if enabled { fg } else { muted };
                                        let mut nav_style =
                                            Style::row().size(22, 22).rounded(LAYOUT_CONTROL_RADIUS).center();
                                        if !enabled {
                                            nav_style = nav_style.opacity(0.45);
                                        }
                                        let (_, nav_resp) = ui
                                            .container(nav_style)
                                            .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                                            .active(|s| if enabled { s.bg(active_bg) } else { s })
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    self.font_kinds,
                                                    icon_name,
                                                    fallback,
                                                    14.0,
                                                    icon_color,
                                                );
                                            });
                                        if enabled && nav_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        crate::vsc_ui::action::context(ui, &nav_resp, cmd.0);
                                        if nav_resp.secondary_clicked() {
                                            child_secondary_clicked = true;
                                        }
                                        workbench_tooltip(
                                            ui,
                                            &nav_resp,
                                            tip,
                                            Some(cmd),
                                            Side::Bottom,
                                            &self.keymap,
                                            when_ctx,
                                        );
                                        if crate::vsc_ui::action::button(ui, &nav_resp, "title.navigation", enabled) {
                                            nav_cmd = Some(cmd);
                                        }
                                    }
                                });
                            }

                            // commandCenterControl.ts:_getLabel shows the file only with hidden tabs.
                            let workspace = self.command_center_title();
                            let hide_tabs = ui.local((TABS, self.settings_revision), || self.resolved_settings()
                                .effective_value(TABS, None).is_some_and(|v| v == "none"));
                            let capsule_resp = VscCommandCenter::show_palette(ui, if hide_tabs { title } else { workspace }, capsule_w);
                            capsule_rect = Some(capsule_resp.rect());
                            if capsule_resp.secondary_clicked() {
                                child_secondary_clicked = true;
                            }
                            if crate::vsc_ui::vsc_context_menu(ui, &capsule_resp, |menu| {
                                let _ = menu.item("Configure Keybinding");
                            })
                            .is_some()
                            {
                                open_keybindings = true;
                            }
                            // commandCenterControl.ts getTooltip includes the workspace and full window title.
                            let binding = crate::tooltip::resolve_command_chord(
                                &self.keymap, CommandId("workbench.action.quickOpenWithModes"), when_ctx,
                            );
                            let mut show_search = |label: std::fmt::Arguments<'_>| {
                                if rearm_hover || capsule_resp.clicked() {
                                    VscHoverTooltip::show_command_center(
                                        ui, &capsule_resp, label, self,
                                    );
                                }
                            };
                            if let Some(chord) = binding {
                                let keys = crate::tooltip::DisplayChord::new(chord, self.keymap.platform());
                                show_search(format_args!("Search {workspace} ({keys}) — {title}"));
                            } else {
                                show_search(format_args!("Search {workspace} — {title}"));
                            }
                            if crate::vsc_ui::action::button(ui, &capsule_resp, "title.navigation", true) {
                                capsule_clicked = true;
                            }
                            if center_right_pad > 0.0 {
                                ui.container(Style::row().w(center_right_pad).h(row_h));
                            }
                        });

                        if right_spacer > 0.0 {
                            ui.container(Style::row().w(right_spacer).h(row_h));
                        }

                        self.last_command_center_rect = capsule_rect;

                        if let Some(cmd) = nav_cmd {
                            self.execute_command(cmd);
                        } else if capsule_clicked {
                            self.open_quick_input_from_command_center();
                        }
                    } else {
                        let fill_w = (win_w - left_w - right_w).max(0.0);
                        if fill_w > 0.0 {
                            ui.container(Style::row().w(fill_w).h(row_h));
                        }
                    }

                    // Zone 3 (Right): exact 4 `22x22` upstream `MenuId.LayoutControlMenu` items.
                    if layout_controls_visible {
                        ui.row()
                            .pt(if is_modern { 1.0 } else { 0.0 })
                            .items_center()
                            .gap(4)
                            .children(|ui| {
                            let mut clicked_cmd = None;
                            let sb_right = matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
                            let (l_tip, l_cmd, r_tip, r_cmd) = if sb_right {
                                ("Toggle Secondary Side Bar", CommandId::TOGGLE_AUXILIARY_BAR, "Toggle Primary Side Bar", CommandId::TOGGLE_SIDEBAR)
                            } else {
                                ("Toggle Primary Side Bar", CommandId::TOGGLE_SIDEBAR, "Toggle Secondary Side Bar", CommandId::TOGGLE_AUXILIARY_BAR)
                            };
                            let (l_vis, r_vis) = if sb_right {
                                (self.auxiliary_bar_visible, self.side_bar_visible)
                            } else {
                                (self.side_bar_visible, self.auxiliary_bar_visible)
                            };
                            let l_icon = if l_vis { "layout-sidebar-left" } else { "layout-sidebar-left-off" };
                            let p_icon = if self.panel_visible { "layout-panel" } else { "layout-panel-off" };
                            let r_icon = if r_vis { "layout-sidebar-right" } else { "layout-sidebar-right-off" };
                            let layout_buttons = [
                                ("layout", "⊞", "Customize Layout", CommandId::CUSTOMIZE_LAYOUT),
                                (l_icon, "◧", l_tip, l_cmd),
                                (p_icon, "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                                (r_icon, "◨", r_tip, r_cmd),
                            ];
                            for (icon_name, fallback, tip, cmd) in layout_buttons {
                                let (_, r) = ui
                                    .container(
                                        Style::row()
                                            .size(LAYOUT_CONTROL_SIZE, LAYOUT_CONTROL_SIZE)
                                            .rounded(LAYOUT_CONTROL_RADIUS)
                                            .center(),
                                    )
                                    .hover(|s| s.bg(hover_bg))
                                    .active(|s| s.bg(active_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui,
                                            if self.is_dark_theme {
                                                &self.icon_theme_dark
                                            } else {
                                                &self.icon_theme_light
                                            },
                                            self.font_kinds,
                                            icon_name,
                                            fallback,
                                            15.0,
                                            fg,
                                        );
                                    });
                                if r.secondary_clicked() {
                                    child_secondary_clicked = true;
                                }
                                let lc_act = render_layout_control_context_menu(
                                    ui,
                                    &r,
                                    tip,
                                    layout_controls_visible,
                                    navigation, browser,
                                    self.window_command_center,
                                );
                                match lc_act {
                                    LayoutControlMenuAction::None => {}
                                    LayoutControlMenuAction::ConfigureKeybinding => open_keybindings = true,
                                    LayoutControlMenuAction::CustomizeLayout => clicked_cmd = Some(CommandId::CUSTOMIZE_LAYOUT),
                                    LayoutControlMenuAction::TogglePrimarySideBar => toggle_sb_cmd = true,
                                    LayoutControlMenuAction::TogglePanel => toggle_panel_cmd = true,
                                    LayoutControlMenuAction::ToggleSecondarySideBar => toggle_aux_cmd = true,
                                    LayoutControlMenuAction::ToggleBrowser => toggle_browser = true,
                                    LayoutControlMenuAction::ToggleNavigation => toggle_nav = true,
                                    LayoutControlMenuAction::ToggleCommandCenter => toggle_cc_from_lc = true,
                                    LayoutControlMenuAction::ToggleLayoutControls => toggle_lc_from_lc = true,
                                }
                                let chord = crate::tooltip::resolve_command_chord(&self.keymap, cmd, when_ctx);
                                VscHoverTooltip::show_title_action(
                                    ui, &r, tip,
                                    chord.map(|c| crate::tooltip::DisplayChord::new(c, self.keymap.platform())),
                                    self,
                                );
                                if r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if crate::vsc_ui::action::button(ui, &r, "title.layout", true) {
                                    clicked_cmd = Some(cmd);
                                }
                            }
                            if let Some(cmd) = clicked_cmd {
                                self.execute_command(cmd);
                            }
                        });
                    }
                });

                if hard_borders {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
            });

        let menu_bar_visible = self.menu_bar_visibility != MenuBarVisibility::Hidden;
        let tb_secondary = !child_secondary_clicked
            && ui.input().secondary
            && ui.pointer().is_some_and(|(px, py)| tb_resp.rect().contains(px, py));
        let tb_ctx_action = if !child_secondary_clicked {
            render_title_bar_context_menu(
                ui,
                &tb_resp,
                tb_secondary,
                self.window_command_center,
                navigation,
                layout_controls_visible,
                menu_bar_visible,
                self.nls_catalog.as_ref(),
            )
        } else {
            TitleBarContextAction::None
        };
        if open_keybindings {
            self.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
        }
        if toggle_sb_cmd {
            self.execute_command(CommandId::TOGGLE_SIDEBAR);
        }
        if toggle_panel_cmd {
            self.execute_command(CommandId::TOGGLE_PANEL);
        }
        if toggle_aux_cmd {
            self.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
        }
        if toggle_cc_from_lc {
            self.window_command_center = !self.window_command_center;
        }
        if toggle_lc_from_lc {
            ui.local_mut(tb_state_id, || true, |v| *v = !*v);
        }
        match tb_ctx_action {
            TitleBarContextAction::None => {}
            TitleBarContextAction::ToggleNavigation => toggle_nav = true,
            TitleBarContextAction::ToggleCommandCenter => {
                self.window_command_center = !self.window_command_center;
            }
            TitleBarContextAction::ToggleLayoutControls => {
                ui.local_mut(tb_state_id, || true, |v| *v = !*v);
            }
            TitleBarContextAction::ToggleMenuBar => {
                self.menu_bar_visibility = if menu_bar_visible {
                    MenuBarVisibility::Hidden
                } else {
                    MenuBarVisibility::Classic
                };
            }
        }

        for (toggle, key, visible) in [(toggle_nav, nav_key, navigation), (toggle_browser, browser_key, browser)] {
            if !toggle { continue; }
            ui.local_mut(key, || visible, |v| *v = !visible);
            self.enqueue_setting_mutation(
                crate::settings_editor::SettingsScopeTab::User, None,
                key.0.into(), Some((!visible).into()),
            );
        }

        if (self.menubar_state.rendered_width - expected_menubar_w).abs() > 0.5 {
            ui.request_repaint();
        }
    }
}

enum LayoutControlMenuAction {
    None,
    ConfigureKeybinding,
    CustomizeLayout,
    TogglePrimarySideBar,
    TogglePanel,
    ToggleSecondarySideBar,
    ToggleBrowser,
    ToggleNavigation,
    ToggleCommandCenter,
    ToggleLayoutControls,
}

#[allow(clippy::too_many_arguments)]
fn render_layout_control_context_menu(
    ui: &mut Ui<'_>,
    resp: &cpui::Response,
    tip: &str,
    layout_controls_visible: bool,
    navigation: bool, browser: bool,
    command_center_visible: bool,
) -> LayoutControlMenuAction {
    let mut routes: Vec<(usize, LayoutControlMenuAction)> = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, resp, |menu| {
        routes.push((menu.item("Configure Keybinding").id(), LayoutControlMenuAction::ConfigureKeybinding));
        let label = if tip == "Customize Layout" {
            "Hide 'Customize Layout...'"
        } else {
            "Hide 'Layout Control'"
        };
        routes.push((menu.item(label).id(), LayoutControlMenuAction::ToggleLayoutControls));
        menu.separator();
        routes.push((menu.item("Customize Layout...").checked(true).id(), LayoutControlMenuAction::CustomizeLayout));
        routes.push((menu.item("Toggle Primary Side Bar").checked(true).id(), LayoutControlMenuAction::TogglePrimarySideBar));
        routes.push((menu.item("Toggle Panel").checked(true).id(), LayoutControlMenuAction::TogglePanel));
        routes.push((menu.item("Toggle Secondary Side Bar").checked(true).id(), LayoutControlMenuAction::ToggleSecondarySideBar));
        menu.separator();
        routes.push((menu.item("Command Center").checked(command_center_visible).id(), LayoutControlMenuAction::ToggleCommandCenter));
        if command_center_visible {
            routes.push((menu.item("Navigation Controls").checked(navigation).id(), LayoutControlMenuAction::ToggleNavigation));
        }
        routes.push((menu.item("Layout Controls").checked(layout_controls_visible).id(), LayoutControlMenuAction::ToggleLayoutControls));
        routes.push((menu.item("Integrated Browser").checked(browser).id(), LayoutControlMenuAction::ToggleBrowser));
    });
    chosen
        .and_then(|id| routes.into_iter().find(|(rid, _)| *rid == id).map(|(_, a)| a))
        .unwrap_or(LayoutControlMenuAction::None)
}

#[test]
fn dismissing_quick_open_does_not_rearm_the_stationary_command_center_hover() {
    use cpui_test::{Harness, Role, Setup};
    let mut app = WorkbenchApp::new(Vec::new());
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let at = (640.0, TITLE_BAR_HEIGHT * 0.5);
    h.click_at(at);
    h.settle();
    assert!(h.find(Role::Label, "Go to File").is_some());
    h.key(cpui::Key::Escape);
    h.settle();
    h.advance(std::time::Duration::from_secs(2));
    assert!(crate::vsc_ui::active_tooltip_id().is_none());
    h.move_to((at.0, 400.0));
    h.move_to(at);
    h.advance(std::time::Duration::from_secs(2));
    assert!(crate::vsc_ui::active_tooltip_id().is_some());
}
