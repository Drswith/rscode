//! Render moved panes with their own actions inside the destination composite.
use std::rc::Rc;

use crate::view_containers::render_view_relocation_menu;
use crate::{ViewContainerId as View, ViewSlot, WorkbenchApp, render_codicon, to_cpui_color};
use cpui::{Style, Ui};

impl WorkbenchApp {
    pub(super) fn render_group(&mut self, ui: &mut Ui<'_>, root: &View, slot: ViewSlot) -> bool {
        let children = &self.view_containers.children;
        let extra = || {
            children.iter().filter_map(|(child, parent)| {
                // Explorer already draws these two panes with the folder tree.
                (parent == root
                    && !matches!(
                        (root, child),
                        (View::Explorer, View::Outline | View::Timeline)
                    ))
                .then_some(child)
            })
        };
        if extra().next().is_none() {
            return false;
        }
        let horizontal = slot == ViewSlot::Panel && self.panel_location.is_horizontal();
        let panes = ui.local(("view-panes", root, children, horizontal), || {
            let mut panes = extra().cloned().collect::<Vec<_>>();
            panes.insert(if horizontal { panes.len() } else { 0 }, root.clone());
            Rc::new(panes)
        });
        let border = to_cpui_color(self.colors.side_bar_border);
        let axis = if horizontal {
            Style::row()
        } else {
            Style::column()
        };
        ui.container(axis.fill().overflow_hidden()).children(|ui| {
            for (i, view) in panes.iter().enumerate() {
                if i != 0 {
                    let line = if horizontal {
                        Style::column().w(1).h_fill()
                    } else {
                        Style::row().h(1).w_fill()
                    };
                    ui.container(line.bg(border));
                }
                let collapsed = self.view_containers.collapsed.contains(view);
                let pane = match (collapsed, horizontal) {
                    (false, _) => Style::column().fill(),
                    (true, false) => Style::column().w_fill().h(26),
                    (true, true) => Style::column().w(26).h_fill(),
                };
                ui.container(pane.overflow_hidden()).children(|ui| {
                    if *view != View::Explorer {
                        let (_, header) = ui
                            .container(Style::row().w_fill().h(26).px(8).gap(4).items_center())
                            .children_with_response(|ui| {
                                let icons = if self.is_dark_theme {
                                    &self.icon_theme_dark
                                } else {
                                    &self.icon_theme_light
                                };
                                let glyph = if collapsed {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                };
                                render_codicon(
                                    ui,
                                    icons,
                                    self.font_kinds,
                                    glyph,
                                    if collapsed { "▸" } else { "▾" },
                                    14.,
                                    to_cpui_color(self.colors.icon_fg),
                                );
                                let title = view.localized_title(&self.nls_catalog);
                                ui.container(Style::row().fill().items_center())
                                    .children(|ui| {
                                        ui.text(title)
                                            .font_semibold()
                                            .text_size(11)
                                            .truncate()
                                            .text_color(to_cpui_color(self.colors.side_bar_fg));
                                    });
                            });
                        if header.clicked() {
                            if collapsed {
                                self.view_containers.collapsed.remove(view);
                            } else {
                                self.view_containers.collapsed.insert(view.clone());
                            }
                        }
                        let action = render_view_relocation_menu(ui, &header, slot);
                        self.apply_view_relocation_action(view, action);
                    }
                    if !collapsed {
                        self.group_actions(ui, view);
                        self.render_single_view(ui, view, slot);
                    }
                });
            }
        });
        true
    }

    fn group_actions(&mut self, ui: &mut Ui<'_>, view: &View) {
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let ctx = self.when_context();
        if *view == View::Problems {
            ui.row()
                .w_fill()
                .px(12)
                .h(28)
                .items_center()
                .overflow_hidden()
                .children(|ui| {
                    crate::problems_panel::render_problems_header_actions(
                        ui,
                        &mut self.diagnostics,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                    );
                });
            return;
        }
        if !matches!(view, View::Search | View::Timeline | View::Outline) {
            return;
        }
        let mut search = None;
        let mut refresh = false;
        ui.container(Style::row().absolute().right(6).top(0).h(26).items_center())
            .children(|ui| match view {
                View::Search => {
                    search = crate::panels_shell::search_actions(
                        ui,
                        &self.search_view,
                        &self.colors,
                        icons,
                        self.font_kinds,
                        &self.keymap,
                        ctx,
                    )
                }
                View::Timeline => {
                    refresh = crate::timeline_view::render_timeline_toolbar(
                        ui,
                        &self.colors,
                        icons,
                        self.font_kinds,
                    )
                }
                View::Outline => crate::outline_view::render_outline_toolbar(
                    ui,
                    &mut self.outline_state,
                    &self.colors,
                    icons,
                    self.font_kinds,
                    &self.keymap,
                    ctx,
                ),
                _ => {}
            });
        if let Some(action) = search {
            self.apply_search_header_action(action);
        }
        if refresh {
            self.refresh_timeline_history();
        }
    }
}
