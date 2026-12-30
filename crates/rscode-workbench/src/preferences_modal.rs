//! Centered floating modal shell for `Settings` and `Keyboard Shortcuts` matching live
//! `Code - OSS 1.151.1` (`ADR-0009` Rev 3 / `DRS-352`).
//!
//! Measured directly from live Electron `1.151.1` (`1280×800`):
//! - Modal card rect: `(128, 94, 1024, 612)` (`8px` radius, `1px` border).
//! - Backdrop scrim: `#000000` at `50%` alpha across all 3 modes.
//! - `35px` header bar: left icon + bold `13px` title; right `[Open JSON | Dock to Editor | Maximize | ×]`.
//! - Clicking outside the modal, clicking `×`, or pressing `Escape` closes the modal
//!   together with its `Define Keybinding` recorder.

mod json;

use cpui::{Key, Place, Rect, Side, Style, Ui};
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
    // modalEditorPart.ts centers in the window but sizes against the space below the title.
    let top = crate::vsc_ui::TITLE_BAR_HEIGHT.min(win_h);
    let available = win_h - top;
    let (w, h) = if maximized {
        ((win_w - 16.).max(0.), (available - top.max(16.)).max(0.))
    } else {
        ((win_w * 0.8).min(1400.), (available * 0.8).min(900.))
    };
    Rect::new((win_w - w) * 0.5, ((win_h - h) * 0.5).max(top), w, h)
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
    /// Returns `true` for the preferences lists and their floating JSON editor.
    #[must_use]
    pub fn preferences_modal_open(&self) -> bool {
        self.editor_groups.modal.is_some()
            || self.settings_editor.modal_open
            || self.keybindings_editor.modal_open
    }

    /// Closes any open floating Preferences modal.
    pub fn close_preferences_modal(&mut self) {
        self.cancel_preferences_json_request();
        if self.editor_groups.modal.is_some() {
            self.close_modal_json();
            return;
        }
        self.release_list_json();
        crate::vsc_ui::reset_select_dropdown_state();
        self.settings_editor.modal_open = false;
        self.keybindings_editor.close_modal();
    }

    /// Renders the centered floating `Settings` or `Keyboard Shortcuts` modal overlay (`1.151.1`).
    pub(crate) fn render_preferences_modal(&mut self, ui: &mut Ui<'_>, win_w: f32, win_h: f32) {
        if !self.preferences_modal_open() {
            return;
        }
        let is_json = self.editor_groups.modal.is_some();
        let is_settings = !is_json && self.settings_editor.modal_open;
        let is_keybindings = !is_json && !is_settings;

        // modalEditorPart.ts captures Escape before the Define Keybinding recorder.
        if self.pending_close_group.is_none()
            && crate::vsc_ui::floating_menu::active_menu_rect().is_none()
            && !(is_keybindings && self.keybindings_editor.editing_when.is_some())
            && ui.take_key(Key::Escape)
        {
            if is_json && crate::group_view::breadcrumb_picker::dismiss() {
                self.focus_editor_pending = true;
                ui.request_repaint();
            } else if is_settings && crate::vsc_ui::select::dismiss_dropdown() {
                ui.request_repaint();
            } else {
                self.close_preferences_modal();
                if self.editor_groups.modal.is_none() {
                    return;
                }
            }
        }

        let maximized = if is_json {
            self.settings_editor.json_maximized
        } else if is_settings {
            self.settings_editor.modal_maximized
        } else {
            self.keybindings_editor.modal_maximized
        };
        let rect = preferences_modal_rect(win_w, win_h, maximized);
        let surfaces = &self.colors.widget_surface;
        let shadow = to_cpui_color(surfaces.widget_shadow);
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
        let open_json_tip = if is_settings {
            "Open Settings (JSON)"
        } else {
            "Open Keyboard Shortcuts (JSON)"
        };
        let open_json_cmd = if is_settings {
            CommandId("settings.switchToJSON")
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
                            .pr(8 + 1) // cpui paints the modal border inside its layout box.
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
                        let tab = self.editor_groups.modal.as_ref().and_then(|g| g.active_tab_ref());
                        let title = match tab {
                            Some(tab) => tab.title.as_str(),
                            None if is_settings => "Settings",
                            None => "Keyboard Shortcuts",
                        };
                        // modalEditorPart.css gives the title one of two equal 1fr tracks.
                        let (_, title_response) = ui.container(
                            Style::row().w((rect.w - 18.0) * 0.5).h(PREFERENCES_MODAL_HEADER_H)
                                .gap(6).items_center().overflow_hidden(),
                        ).children_with_response(|ui| {
                            if let Some(tab) = tab {
                                let icon = crate::file_icon_for_path(icons, &tab.rel_path, tab.language);
                                crate::render_resolved_icon(ui, icon, self.font_kinds, &self.icon_bitmaps, 16.);
                            } else {
                                render_codicon(ui, icons, self.font_kinds, icon_name, icon_fallback, 14., muted);
                            }
                            ui.text(title)
                                .text_size(12)
                                .font_semibold()
                                .text_color(fg);
                        });
                        crate::vsc_ui::action::bind(ui, &title_response, "", title);
                        ui.row().gap(4).items_center().children(|ui| {
                            let max_icon = if maximized { "screen-normal" } else { "screen-full" };
                            let max_tip = if maximized { "Restore Modal Editor" } else { "Maximize Modal Editor" };
                            // Both ModalEditorTitle toolbars use NoHide and expose Configure Keybinding.
                            for (icon, fallback, size, tip, cmd, action) in [
                                ("go-to-file", "↗", 14., open_json_tip, open_json_cmd, ModalHeaderAction::OpenJson),
                                ("link-external", "⧉", 13., "Open Modal Editor in Main Window", CommandId("workbench.action.moveModalEditorToMain"), ModalHeaderAction::DockToEditor),
                                (max_icon, "□", 13., max_tip, CommandId("workbench.action.toggleModalEditorMaximized"), ModalHeaderAction::ToggleMaximize),
                                ("close", "×", 14., "Close Modal Editor", CommandId("workbench.action.closeModalEditor"), ModalHeaderAction::Close),
                            ] {
                                if is_json && action == ModalHeaderAction::OpenJson {
                                    continue;
                                }
                                if !is_json && action == ModalHeaderAction::DockToEditor {
                                    ui.container(Style::row().w(1).h(16).bg(modal_border)).children(|_| {});
                                }
                                let button = crate::vsc_ui::VscIconButton::show(ui, hover_bg, |ui, _| {
                                    render_codicon(ui, icons, self.font_kinds, icon, fallback, size, muted);
                                });
                                if action == ModalHeaderAction::Close {
                                    // The modal host captures Escape directly, before the keymap.
                                    crate::vsc_ui::VscHoverTooltip::show_attached(ui, &button, tip, Some("Escape"), Side::Bottom);
                                } else {
                                    workbench_tooltip(ui, &button, tip, Some(cmd), Side::Bottom, &self.keymap, when_ctx);
                                }
                                crate::vsc_ui::action::context(ui, &button, cmd.0);
                                if crate::vsc_ui::action::button(ui, &button, "preferences.title", true) {
                                    header_act = action;
                                }
                            }
                        });
                    });

                    // 1px bottom border under the 32px modal header bar (`titleBar.border`).
                    ui.container(Style::row().w_fill().h(1).bg(header_border))
                        .children(|_| {});

                    // Body region (zero-alloc on settled frames — borrow theme & nls without cloning).
                    let body = Style::column().fill().px(1).overflow_hidden();
                    if is_json {
                        ui.container(body).children(|ui| self.render_modal_json(ui));
                        return;
                    }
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
                    ui.container(body)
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
                })
        });

        match header_act {
            ModalHeaderAction::OpenJson => {
                if is_settings {
                    self.open_settings_json_async(SettingsScopeTab::User);
                } else {
                    self.open_keybindings_json_command();
                }
            }
            ModalHeaderAction::DockToEditor => {
                if is_json {
                    self.dock_modal_json();
                } else if is_settings {
                    self.dock_settings_editor_to_tab();
                } else {
                    self.dock_keybindings_editor_to_tab();
                }
            }
            ModalHeaderAction::ToggleMaximize => {
                if is_json {
                    self.settings_editor.json_maximized = !maximized;
                } else if is_settings {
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
