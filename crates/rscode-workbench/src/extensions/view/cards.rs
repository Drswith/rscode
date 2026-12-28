//! Installed and Open VSX rows (extension.css and extensionsWidgets.css).

use cpui::{Bitmap, CursorIcon, Style, Ui};
use rscode_theme::VsCodeIconTheme;
use rscode_vsix::ExtensionId;

use crate::explorer::row::{RowInteraction, row_menu};
use crate::menus::MenuId;
use crate::extensions::{ExtensionRecord, ExtensionsAction, LIST_ICON_SIZE, MarketplaceRow};
use crate::vsc_ui::{VscButton, VscPalette, vsc_dropdown_menu};
use crate::{WorkbenchFontKinds, render_codicon};

/// Exact upstream `EXTENSION_LIST_ELEMENT_HEIGHT` from `extensionsList.ts`.
const EXTENSION_LIST_ROW_HEIGHT: f32 = 72.0;
/// Exact upstream `.extension-icon .icon` right margin from `extensionsWidgets.css`.
const EXTENSION_ICON_MARGIN_RIGHT: f32 = 16.0;
/// Exact upstream `.icon-container` width (`36px` icon + `16px` margin-right).
const EXTENSION_ICON_CONTAINER_WIDTH: f32 = LIST_ICON_SIZE as f32 + EXTENSION_ICON_MARGIN_RIGHT;

/// Renders one `72px` `.extension-list-item` card matching `extension.css` & `extensionsWidgets.css`.
#[allow(clippy::too_many_arguments)]
fn render_card_shell<F: FnOnce(&mut Ui<'_>, &mut RowInteraction)>(
    ui: &mut Ui<'_>,
    icon_bmp: Option<&Bitmap>,
    disabled: bool,
    title: &str,
    title_fg: cpui::Color,
    description: &str,
    desc_fg: cpui::Color,
    publisher: &str,
    muted: cpui::Color,
    hover_bg: cpui::Color,
    badge: Option<(&str, cpui::Color, cpui::Color)>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    id: impl std::fmt::Display,
    trailing: F,
) -> bool {
    let mut hit = RowInteraction::default();
    let (_, row) = ui.container(
        Style::row()
            .w_fill()
            .h(EXTENSION_LIST_ROW_HEIGHT)
            .pl(16.0)
            .overflow_hidden()
            .items_center(),
    )
    .hover(|s| s.bg(hover_bg))
    .children_with_response(|ui| {
        // `.icon-container` (`52×72` with `36×36` `rounded(2)` icon and `16px` margin-right).
        let (_, icon_resp) = ui
            .container(
                Style::row()
                    .w(EXTENSION_ICON_CONTAINER_WIDTH)
                    .min_w(EXTENSION_ICON_CONTAINER_WIDTH)
                    .h(EXTENSION_LIST_ROW_HEIGHT)
                    .items_center(),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(LIST_ICON_SIZE as f32, LIST_ICON_SIZE as f32)
                        .rounded(2.0)
                        .overflow_hidden()
                        .center(),
                )
                .children(|ui| {
                    if let Some(bmp) = icon_bmp {
                        ui.image(bmp)
                            .size(LIST_ICON_SIZE as f32, LIST_ICON_SIZE as f32)
                            .alt(title);
                    } else {
                        render_codicon(
                            ui,
                            icons,
                            font_kinds,
                            "extensions",
                            "X",
                            LIST_ICON_SIZE as f32,
                            muted,
                        );
                    }
                });
            });
        hit.decoration(icon_resp);

        // `.details`: flex column centered vertically (`header-container`, `description`, `footer`).
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .h(EXTENSION_LIST_ROW_HEIGHT)
                .justify_center()
                .overflow_hidden(),
        )
        .children(|ui| {
            let (_, body_resp) = ui
                .container(Style::column().w_fill().min_w(0.0))
                .children_with_response(|ui| {
                    // `.header-container`: height 20px, padding-right 10px.
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(20.0)
                            .pr(10.0)
                            .gap(4.0)
                            .items_center()
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.text(title)
                            .text_size(13)
                            .font_semibold()
                            .truncate()
                            .text_color(if disabled { muted } else { title_fg });
                        if let Some((btxt, bbg, bfg)) = badge {
                            ui.container(
                                Style::row()
                                    .px(4.0)
                                    .h(14.0)
                                    .rounded(3.0)
                                    .bg(bbg)
                                    .center(),
                            )
                            .children(|ui| {
                                ui.text(btxt).text_size(9).text_color(bfg);
                            });
                        }
                    });

            // `.description.ellipsis`: padding-right 8px, descriptionForeground.
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .pr(8.0)
                    .items_center()
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.text(description)
                    .text_size(13)
                    .truncate()
                    .w_fill()
                    .text_color(if disabled { muted } else { desc_fg });
            });
        });
        hit.decoration(body_resp);

        // `.footer`: height 24px, padding-top 2px, padding-right 6px (2px + 4px actionbar margin).
        ui.container(
            Style::row()
                .w_fill()
                .h(24.0)
                .pt(2.0)
                .pr(6.0)
                .items_center()
                .justify_between()
                .overflow_hidden(),
        )
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .gap(3.0)
                        .items_center()
                        .overflow_hidden(),
                )
                .children(|ui| {
                    ui.text(publisher)
                        .text_size(11)
                        .font_semibold()
                        .truncate()
                        .text_color(if disabled { muted } else { desc_fg });
                });
                trailing(ui, &mut hit);
            });
        });
    });
    let target = hit.target(row);
    if !hit.on_action {
        crate::vsc_ui::VscHoverTooltip::show_attached(
            ui,
            &row,
            format_args!("{title} · {publisher} — {description}"),
            None::<&str>,
            cpui::Side::Right,
        );
    }
    if row.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    match row_menu(ui, &target, MenuId::ExtensionContext, |cmd| {
        matches!(
            cmd,
            "workbench.extensions.action.copyExtension"
                | "workbench.extensions.action.copyExtensionId"
        )
    }) {
        Some("workbench.extensions.action.copyExtension") => {
            ui.copy_text(format_args!("{title} ({id})"))
        }
        Some("workbench.extensions.action.copyExtensionId") => ui.copy_text(id),
        _ => {}
    }
    target.clicked()
}

/// `72px` card for an installed extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_installed_card(
    ui: &mut Ui<'_>,
    rec: &ExtensionRecord,
    icon_bmp: Option<&Bitmap>,
    description: &str,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    desc_fg: cpui::Color,
    muted: cpui::Color,
    gear_fg: cpui::Color,
    badge_bg: cpui::Color,
    badge_fg: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let badge = rec
        .pkg
        .has_ignored_js_entrypoint
        .then_some(("JS ignored", badge_bg, badge_fg));
    let open = render_card_shell(
        ui,
        icon_bmp,
        rec.disabled,
        rec.pkg.display_name.as_str(),
        fg,
        description,
        desc_fg,
        rec.pkg.id.publisher.as_str(),
        muted,
        hover_bg,
        badge,
        icons,
        font_kinds,
        &rec.pkg.id,
        |ui, hit| {
            let (_, gear_r) = ui
                .container(Style::row().size(22.0, 22.0).rounded(4.0).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "settings-gear", "⚙", 16.0, gear_fg);
                });
            hit.action(ui, &gear_r, "Manage");
            if gear_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            let mut id_enable = 0_usize;
            let mut id_disable = 0_usize;
            let mut id_uninstall = 0_usize;
            let mut id_copy = 0_usize;
            let mut id_copy_id = 0_usize;
            let chosen = vsc_dropdown_menu(ui, &gear_r, |menu| {
                // Match live Electron `1.151.1` Extensions manage menu (`fw_21`);
                // unimplemented actions stay honestly `.disabled(true)`.
                id_enable = menu.item("Enable").disabled(!rec.disabled).id();
                menu.item("Enable (Workspace)").disabled(true);
                menu.separator();
                id_disable = menu.item("Disable").disabled(rec.disabled).id();
                menu.item("Disable (Workspace)").disabled(true);
                menu.separator();
                menu.item("Auto Update").disabled(true);
                menu.item("Auto Update All (From Publisher)").checked(true).disabled(true);
                menu.separator();
                menu.item("Install Specific Version...").disabled(true);
                id_uninstall = menu.item("Uninstall").danger().id();
                menu.separator();
                id_copy = menu.item("Copy").id();
                id_copy_id = menu.item("Copy Extension ID").id();
                menu.separator();
                menu.item("Apply Extension to all Profiles").disabled(true);
                menu.separator();
                menu.item("Add to Workspace Recommendations").disabled(true);
            });
            if let Some(id) = chosen {
                if id == id_enable && rec.disabled {
                    action = ExtensionsAction::SetDisabled {
                        id: rec.pkg.id.clone(),
                        disabled: false,
                    };
                } else if id == id_disable && !rec.disabled {
                    action = ExtensionsAction::SetDisabled {
                        id: rec.pkg.id.clone(),
                        disabled: true,
                    };
                } else if id == id_uninstall {
                    action = ExtensionsAction::Uninstall(rec.pkg.id.clone());
                } else if id == id_copy {
                    ui.copy_text(format!("{} ({})", rec.pkg.display_name, rec.pkg.id));
                } else if id == id_copy_id {
                    ui.copy_text(rec.pkg.id.to_string());
                }
            }
        },
    );
    if open && action == ExtensionsAction::None {
        action = ExtensionsAction::OpenDetail {
            id: rec.pkg.id.clone(),
            display_name: rec.pkg.display_name.clone(),
            version: rec.pkg.version.clone(),
            description: description.to_owned(),
        };
    }
    action
}

/// `72px` card for a marketplace extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_marketplace_card(
    ui: &mut Ui<'_>,
    row: &MarketplaceRow,
    icon_bmp: Option<&Bitmap>,
    installed: bool,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    desc_fg: cpui::Color,
    muted: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let summary = if row.description.is_empty() {
        row.meta_line.as_str()
    } else {
        row.description.as_str()
    };
    let open = render_card_shell(
        ui,
        icon_bmp,
        false,
        row.title.as_str(),
        fg,
        summary,
        desc_fg,
        row.namespace.as_str(),
        muted,
        hover_bg,
        None,
        icons,
        font_kinds,
        &row.dir_key,
        |ui, hit| {
            if installed {
                ui.text("Installed").text_size(11).text_color(muted);
            } else {
                let pal = VscPalette::current();
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .px(7.0)
                            .h(18.0)
                            .rounded(4.0)
                            .bg(pal.btn_bg)
                            .center(),
                    )
                    .hover(|s| s.bg(pal.btn_hover_bg))
                    .children_with_response(|ui| {
                        ui.text("Install").text_size(11).text_color(pal.btn_fg);
                    });
                hit.action(ui, &resp, "Install");
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if VscButton::clicked_inside(ui, &resp, true) {
                    action = ExtensionsAction::InstallMarketplace {
                        id: ExtensionId::new(&row.namespace, &row.name),
                        version: row.version.clone(),
                    };
                }
            }
        },
    );
    if open && action == ExtensionsAction::None {
        action = ExtensionsAction::OpenDetail {
            id: ExtensionId::new(&row.namespace, &row.name),
            display_name: row.title.clone(),
            version: row.version.clone(),
            description: row.description.clone(),
        };
    }
    action
}
