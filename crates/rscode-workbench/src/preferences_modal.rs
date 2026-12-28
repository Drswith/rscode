//! Centered floating modal shell for `Settings` and `Keyboard Shortcuts` matching live
//! `Code - OSS 1.151.1` (`ADR-0009` Rev 3 / `DRS-352`).
//!
//! Measured directly from live Electron `1.151.1` (`1280×800`):
//! - Modal card rect: `(128, 94, 1024, 612)` (`8px` radius, `1px` border).
//! - Backdrop scrim: `#000000` at `50%` alpha across all 3 modes.
//! - `35px` header bar: left icon + bold `13px` title; right `[Open JSON | Dock to Editor | Maximize | ×]`.
//! - Clicking outside the modal, clicking `×`, or pressing `Escape` closes the modal
//!   (when `Define Keybinding` recorder is active, the first `Escape` cancels recording).

use cpui::{CursorIcon, Key, Place, Rect, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::keybindings_editor::KeybindingsEditorAction;
use crate::settings_editor::{SettingsEditorAction, SettingsScopeTab};
use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

/// Header height of the floating Preferences modal (`32px` inner + `1px` outer border alignment
/// per `$VSCODE_SRC/.../modalEditorPart.css:89`, placing divider at exact `y=127` at `1280×800`).
pub const PREFERENCES_MODAL_HEADER_H: f32 = 33.0;
/// Default floating modal width at `1280×800`.
pub const PREFERENCES_MODAL_DEFAULT_W: f32 = 1024.0;
/// Default floating modal height at `1280×800`.
pub const PREFERENCES_MODAL_DEFAULT_H: f32 = 612.0;

/// Computes the exact modal rectangle for `(win_w, win_h)` matching live VS Code `1.151.1`.
#[must_use]
pub fn preferences_modal_rect(win_w: f32, win_h: f32, maximized: bool) -> Rect {
    if maximized {
        let pad = 16.0_f32;
        return Rect::new(
            pad,
            pad,
            (win_w - pad * 2.0).max(320.0),
            (win_h - pad * 2.0).max(240.0),
        );
    }
    let w = PREFERENCES_MODAL_DEFAULT_W.min((win_w - 32.0).max(320.0));
    let h = PREFERENCES_MODAL_DEFAULT_H.min((win_h - 32.0).max(240.0));
    let x = ((win_w - w) * 0.5).round();
    let y = ((win_h - h) * 0.5).round();
    Rect::new(x, y, w, h)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModalHeaderAction {
    None,
    OpenJson,
    DockToEditor,
    ToggleMaximize,
    Close,
}

impl WorkbenchApp {
    /// Returns `true` when either the floating `Settings` or `Keyboard Shortcuts` modal is open.
    #[must_use]
    pub fn preferences_modal_open(&self) -> bool {
        self.settings_editor.modal_open || self.keybindings_editor.modal_open
    }

    /// Closes any open floating Preferences modal.
    pub fn close_preferences_modal(&mut self) {
        crate::vsc_ui::reset_select_dropdown_state();
        self.settings_editor.modal_open = false;
        self.keybindings_editor.modal_open = false;
        self.keybindings_editor.recording = None;
    }

    /// Renders the centered floating `Settings` or `Keyboard Shortcuts` modal overlay (`1.151.1`).
    pub(crate) fn render_preferences_modal(&mut self, ui: &mut Ui<'_>, win_w: f32, win_h: f32) {
        let is_settings = self.settings_editor.modal_open;
        let is_keybindings = !is_settings && self.keybindings_editor.modal_open;
        if !is_settings && !is_keybindings {
            return;
        }

        // Highest-priority Escape handling:
        // - If `Define Keybinding` recorder is active inside the Keybindings modal, let the
        //   recorder consume the first Escape so the modal itself stays open!
        if !(is_keybindings && self.keybindings_editor.recording.is_some())
            && ui.take_key(Key::Escape)
        {
            if is_settings && crate::vsc_ui::select::dismiss_dropdown() {
                ui.request_repaint();
            } else {
                self.close_preferences_modal();
                return;
            }
        }

        let maximized = if is_settings {
            self.settings_editor.modal_maximized
        } else {
            self.keybindings_editor.modal_maximized
        };
        let rect = preferences_modal_rect(win_w, win_h, maximized);
        let surfaces = &self.colors.widget_surface;
        let shadow = to_cpui_color(surfaces.widget_shadow);
        let depth = !self.is_dark_theme && self.resolved_settings()
            .effective_value("workbench.shadows", None).and_then(|v| v.as_bool()).unwrap_or(true);
        let backdrop = shadow.alpha(0.50);
        // editorBorder.css:75 overrides modalEditorPart.css on floating Modern panels.
        let modal_border = to_cpui_color(if crate::vsc_ui::VscPalette::current().modern_ui {
            self.colors.card_border
        } else {
            surfaces.editor_widget_border
        });
        let header_border = to_cpui_color(self.colors.title_bar_border);
        let header_bg = to_cpui_color(self.colors.title_bar_bg);
        let body_bg = to_cpui_color(self.colors.editor_bg);
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let when_ctx = self.when_context();

        let (_, backdrop_resp) = ui.key("prefs-modal-backdrop", |ui| {
            ui.overlay(Place::At(0.0, 0.0))
                .size(win_w, win_h)
                .children_with_response(|ui| {
                    // `cpui::overlay` insets Place::At(0,0) by 4px on top/left; bleed (-4,-4)
                    // so the 50% scrim covers the full 1280×800 viewport (`modalEditorPart.css:17`).
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(-4.0)
                            .top(-4.0)
                            .size(win_w + 4.0, win_h + 4.0)
                            .bg(backdrop),
                    )
                    .children(|_| {});
                    // modalEditorPart.css casts the shadow outside the clipped card.
                    ui.container(
                        Style::row().absolute().left(rect.x - 4.0).top(rect.y - 4.0)
                            .size(rect.w, rect.h).rounded(8).shadow(20, 0, shadow.alpha(0.15)),
                    );
                })
        });

        let mut header_act = ModalHeaderAction::None;
        let mut settings_act = SettingsEditorAction::None;
        let mut kb_act = KeybindingsEditorAction::None;
        let icon_name = if is_settings { "settings" } else { "record-keys" };
        let icon_fallback = if is_settings { "⚙" } else { "⌨" };
        let title = if is_settings {
            "Settings"
        } else {
            "Keyboard Shortcuts"
        };
        let open_json_tip = if is_settings {
            "Open Settings (JSON)"
        } else {
            "Open Keyboard Shortcuts (JSON)"
        };
        let open_json_cmd = if is_settings {
            CommandId::OPEN_SETTINGS_JSON
        } else {
            CommandId::OPEN_KEYBINDINGS_JSON
        };

        let (_, card_resp) = ui.key("prefs-modal-card", |ui| {
            ui.overlay(Place::At(rect.x, rect.y))
                .size(rect.w, rect.h)
                .bg(body_bg)
                .border(1, modal_border)
                .rounded(8)
                .overflow_hidden()
                .children_with_response(|ui| {
                    // 32px modal header bar (`modalEditorPart.css:89-93`).
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(PREFERENCES_MODAL_HEADER_H)
                            .pl(10)
                            .pr(8)
                            .bg(header_bg)
                            .items_center()
                            .justify_between(),
                    )
                    .children(|ui| {
                        let icons = if self.is_dark_theme {
                            &self.icon_theme_dark
                        } else {
                            &self.icon_theme_light
                        };
                        ui.row().gap(6).items_center().children(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                self.font_kinds,
                                icon_name,
                                icon_fallback,
                                14.0,
                                muted,
                            );
                            ui.text(title)
                                .text_size(12)
                                .font_semibold()
                                .text_color(fg);
                        });
                        ui.row().gap(4).items_center().children(|ui| {
                            let (_, json_r) = ui
                                .container(Style::row().size(24, 24).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        "go-to-file",
                                        "↗",
                                        14.0,
                                        muted,
                                    );
                                });
                            if json_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            workbench_tooltip(
                                ui,
                                &json_r,
                                open_json_tip,
                                Some(open_json_cmd),
                                Side::Bottom,
                                &self.keymap,
                                when_ctx,
                            );
                            if json_r.clicked() {
                                header_act = ModalHeaderAction::OpenJson;
                            }

                            ui.container(Style::row().w(1).h(16).bg(modal_border))
                                .children(|_| {});

                            let (_, dock_r) = ui
                                .container(Style::row().size(24, 24).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        "link-external",
                                        "⧉",
                                        13.0,
                                        muted,
                                    );
                                });
                            if dock_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            workbench_tooltip(
                                ui,
                                &dock_r,
                                "Dock to Editor",
                                None,
                                Side::Bottom,
                                &self.keymap,
                                when_ctx,
                            );
                            if dock_r.clicked() {
                                header_act = ModalHeaderAction::DockToEditor;
                            }

                            let max_icon = if maximized {
                                "screen-normal"
                            } else {
                                "screen-full"
                            };
                            let (_, max_r) = ui
                                .container(Style::row().size(24, 24).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        max_icon,
                                        "□",
                                        13.0,
                                        muted,
                                    );
                                });
                            if max_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            workbench_tooltip(
                                ui,
                                &max_r,
                                if maximized { "Restore" } else { "Maximize" },
                                None,
                                Side::Bottom,
                                &self.keymap,
                                when_ctx,
                            );
                            if max_r.clicked() {
                                header_act = ModalHeaderAction::ToggleMaximize;
                            }

                            let (_, close_r) = ui
                                .container(Style::row().size(24, 24).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        "close",
                                        "×",
                                        14.0,
                                        muted,
                                    );
                                });
                            if close_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            workbench_tooltip(
                                ui,
                                &close_r,
                                "Close",
                                None,
                                Side::Bottom,
                                &self.keymap,
                                when_ctx,
                            );
                            if close_r.clicked() {
                                header_act = ModalHeaderAction::Close;
                            }
                        });
                    });

                    // 1px bottom border under the 32px modal header bar (`titleBar.border`).
                    ui.container(Style::row().w_fill().h(1).bg(header_border))
                        .children(|_| {});

                    // Body region (zero-alloc on settled frames — borrow theme & nls without cloning).
                    if is_settings {
                        self.sync_settings_editor_for_render();
                    } else {
                        self.sync_keybindings_editor_for_render();
                    }
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    let theme_pkg = &self.active_theme;
                    let nls = self.nls_catalog.as_ref();
                    ui.container(Style::column().fill().px(1).pb(1).overflow_hidden())
                        .children(|ui| {
                            if is_settings {
                                settings_act = crate::settings_editor::render::render_settings_editor(
                                    ui,
                                    &mut self.settings_editor,
                                    theme_pkg,
                                    nls,
                                    icons,
                                    self.font_kinds,
                                    &self.keymap,
                                    when_ctx,
                                );
                            } else {
                                kb_act = crate::keybindings_editor::render::render_keybindings_editor(
                                    ui,
                                    &mut self.keybindings_editor,
                                    &self.keymap,
                                    &self.commands,
                                    theme_pkg,
                                    nls,
                                    icons,
                                    self.font_kinds,
                                );
                            }
                        });
                    if depth {
                        modal_depth(ui, rect, shadow, self.side_bar_location, self.panel_location);
                    }
                })
        });

        match header_act {
            ModalHeaderAction::OpenJson => {
                self.close_preferences_modal();
                if is_settings {
                    let _ = self.open_settings_json(SettingsScopeTab::User);
                } else {
                    self.execute_command(CommandId::OPEN_KEYBINDINGS_JSON);
                }
            }
            ModalHeaderAction::DockToEditor => {
                if is_settings {
                    self.dock_settings_editor_to_tab();
                } else {
                    self.dock_keybindings_editor_to_tab();
                }
            }
            ModalHeaderAction::ToggleMaximize => {
                if is_settings {
                    self.settings_editor.modal_maximized = !self.settings_editor.modal_maximized;
                } else {
                    self.keybindings_editor.modal_maximized =
                        !self.keybindings_editor.modal_maximized;
                }
            }
            ModalHeaderAction::Close => self.close_preferences_modal(),
            ModalHeaderAction::None => {
                if settings_act != SettingsEditorAction::None {
                    self.apply_settings_editor_action(settings_act);
                }
                if kb_act != KeybindingsEditorAction::None {
                    self.apply_keybindings_editor_action(kb_act);
                }
                if backdrop_resp.clicked() && !card_resp.clicked() {
                    self.close_preferences_modal();
                }
            }
        }
    }
}

// editorgroupview.css:14–57 applies to light modal editors too. In Modern,
// shadows.css:31–32 only clears the variable-based edges.
fn modal_depth(ui: &mut Ui<'_>, rect: Rect, color: cpui::Color,
    sidebar: crate::layout::SideBarLocation, panel: crate::layout::PanelLocation,
) {
    use crate::layout::{PanelLocation, SideBarLocation};
    let modern = crate::vsc_ui::VscPalette::current().modern_ui;
    let mut edges = [if modern { 0 } else { 5 }, 4, 0, 5];
    if panel == PanelLocation::Right || (panel == PanelLocation::Bottom && sidebar == SideBarLocation::Right) {
        edges.swap(0, 1);
        edges[1] = 5;
    }
    if panel != PanelLocation::Bottom {
        edges[3] = 0;
        if panel == PanelLocation::Top && !modern { edges[2] = 4; }
    }
    let (w, h) = (rect.w - 2., rect.h - 2.);
    for (edge, percent) in edges.into_iter().enumerate().filter(|(_, a)| *a != 0) {
        let rgb = [color.r, color.g, color.b].map(|v| (v * 255.).round() as u8);
        let image = ui.local(("editor-depth", edge, percent, rgb), || {
            let mut pixels = Vec::new();
            for alpha in depth_profile(percent) {
                pixels.extend_from_slice(&rgb);
                pixels.push(alpha);
            }
            let n = (pixels.len() / 4) as u32;
            if edge % 2 == 0 {
                pixels.as_mut_slice().as_chunks_mut::<4>().0.reverse();
            }
            let (x, y) = if edge < 2 { (n, 1) } else { (1, n) };
            cpui::Bitmap::from_rgba(x, y, pixels)
        });
        if let Some(image) = image {
            let (iw, ih) = image.size();
            let (width, height) = if edge < 2 { (iw as f32, h) } else { (w, ih as f32) };
            let x = if edge == 1 { w - width } else { 0. };
            let y = if edge == 3 { h - height } else { 0. };
            ui.container(Style::row().absolute().left(x + 1.).top(y + 1.))
                .children(|ui| { ui.image(&image).size(width, height); });
        }
    }
}

// CSS inset, 5px offset, -4px spread, 10px blur. Integrate a Gaussian
// from the interior out to the padding edge, truncating at three sigma.
fn depth_profile(percent: u8) -> [u8; 16] {
    let sigma = 10.0 / 2.0;
    let kernel = |x: i32| (-0.5 * (x as f32 / sigma).powi(2)).exp();
    let total: f32 = (-15..=15).map(kernel).sum();
    let mut sum = 0.;
    std::array::from_fn(|i| {
        sum += kernel(15 - i as i32);
        (255. * f32::from(percent) / 100. * sum / total).round() as u8
    })
}

#[test]
fn modal_depth_falls_off_towards_content() {
    let weak = depth_profile(4);
    let strong = depth_profile(5);
    assert!(strong.is_sorted());
    assert_eq!(strong[0], 0);
    assert!(strong.last() > weak.last());
}
