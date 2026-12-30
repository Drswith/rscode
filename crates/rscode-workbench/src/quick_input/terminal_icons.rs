//! terminalIconPicker.ts reuses the profile IconPicker. Its search is contiguous,
//! one result per glyph, and uses a 300px WorkbenchIconSelectBox (not a list).
use cpui::{CursorIcon, Key, Place, Rect, Side, Style, Ui};

use super::{QuickInputAction, QuickInputItem, glass, keys::PickerKey};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{VscPalette, VscScrollArea, VscTextInput};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

pub(super) fn items(id: u64, query: &str) -> Vec<QuickInputItem> {
    let query = query.to_ascii_lowercase();
    // WorkbenchIconSelectBox searches each term but always selects the canonical id.
    include_str!("terminal_icons/search.tsv")
        .lines()
        .filter_map(|row| row.split_once('\t'))
        .filter(|(name, terms)| {
            name.contains(&query) || terms.split('\t').any(|t| t.contains(&query))
        })
        .map(|(name, _)| {
            QuickInputItem::new(name, "", "", QuickInputAction::TerminalIcon(id, Some(name)))
                .with_icon(name)
        })
        .collect()
}

// iconSelectBox.ts:99,139–145,337–363.
const CELL: f32 = 36.;
const MARGIN: f32 = 15.;
const SCROLL_HEIGHT: f32 = 300. - 40.;
// iconSelectBox.ts:144 creates a bare InputBox. On macOS its 15px line,
// inputBox.css's 4px vertical padding, and two 1px borders total 25px.
const SEARCH_HEIGHT: f32 = 15. + 2. * (4. + 1.);

impl WorkbenchApp {
    pub(super) fn render_terminal_icon_picker(&mut self, ui: &mut Ui<'_>, id: u64) {
        let (win_w, win_h) = ui.window_size();
        let inner = (win_w * 0.62).min(600.);
        let width = inner + 2.;
        let grid = (inner - MARGIN * 2.).max(CELL);
        let columns = (grid / CELL).floor() as usize;
        let spacing = (grid / columns as f32).floor() - CELL;
        let inset = ((grid % columns as f32) * 0.5).floor();
        let pal = VscPalette::current();
        let title_h = 13. * 1.4 + 6. + if pal.modern_ui { 2. } else { 0. };
        let height = (2. + title_h + 30. + SEARCH_HEIGHT + SCROLL_HEIGHT).min(win_h - 8.);
        let x = ((win_w - inner) * 0.5).round();
        let y = if self.quick_input_centered {
            ((win_h - height) * 0.5).max(8.)
        } else {
            6.
        };
        let items = self
            .cached_quick_input_items(ui)
            .expect("cached terminal icons");
        let last = items.len().saturating_sub(1);
        let old = self.quick_input_selected;
        let mut key = ui
            .local_mut("quick-input-key", PickerKey::default, std::mem::take)
            .key;
        let focus = &mut self.terminal_split.icon_grid_focused;
        if *focus && ui.window_focused() && key.is_none() {
            key = [Key::Left, Key::Right, Key::Home, Key::End, Key::Space]
                .into_iter()
                .find(|&k| ui.take_key(k));
        }
        let mut picked = None;
        self.quick_input_selected = match key {
            Some(Key::Down) if !*focus => {
                *focus = !items.is_empty();
                old
            }
            Some(Key::Up) if old < columns => {
                *focus = false;
                old
            }
            Some(Key::Down) => old + columns,
            Some(Key::Up) => old.saturating_sub(columns),
            Some(Key::Right) => old + 1,
            Some(Key::Left) => old.saturating_sub(1),
            Some(Key::Home) => 0,
            Some(Key::End) => last,
            Some(Key::Enter | Key::Space) => {
                picked = items.get(old).map(|i| i.action.clone());
                old
            }
            _ => old,
        }
        .min(last);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let when_ctx = self.when_context();
        let bg = to_cpui_color(self.colors.quick_input_bg);
        let title_bg = to_cpui_color(self.colors.quick_input_title_bg);
        let border = to_cpui_color(self.colors.widget_border);
        let reveal = old != self.quick_input_selected || self.last_quick_input_rect.is_none();
        let (_, overlay) = ui
            .overlay(Place::At(x, y))
            .size(width, height)
            .rounded(8)
            .shadow(20, 0, pal.widget_shadow.alpha(0.15))
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .absolute()
                        .inset(0)
                        .bg(bg)
                        .border(1, border)
                        .rounded(8),
                );
                ui.container(Style::column().fill().p(1).rounded(8).overflow_hidden())
                    .children(|ui| {
                        if pal.modern_ui {
                            glass::paint(self, ui, Rect::new(x + 1., y + 1., inner, height - 2.));
                        }
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(title_h)
                                .center()
                                .rounded_t(8)
                                .bg(title_bg),
                        )
                        .children(|ui| {
                            ui.text("Change icon").text_size(13).text_color(fg);
                        });
                        ui.container(Style::column().fill().px(MARGIN).py(10).gap(10))
                            .children(|ui| {
                                let icons = if self.is_dark_theme {
                                    &self.icon_theme_dark
                                } else {
                                    &self.icon_theme_light
                                };
                                let input = ui
                                    .container(Style::row().w_fill().gap(4).items_center())
                                    .children(|ui| {
                                        let field = VscTextInput::show_sized(
                                            ui,
                                            &mut self.quick_input_query,
                                            "Search icons",
                                            0.,
                                            SEARCH_HEIGHT,
                                            true,
                                        );
                                        let (_, reset) = ui
                                            .container(
                                                Style::row().size(22, 22).center().rounded(4),
                                            )
                                            .hover(|s| s.bg(pal.toolbar_hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    self.font_kinds,
                                                    "discard",
                                                    "↺",
                                                    16.,
                                                    fg,
                                                );
                                            });
                                        if reset.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        workbench_tooltip(
                                            ui,
                                            &reset,
                                            "Reset to Default",
                                            None,
                                            Side::Bottom,
                                            &self.keymap,
                                            when_ctx,
                                        );
                                        if reset.clicked() {
                                            picked = Some(QuickInputAction::TerminalIcon(id, None));
                                        }
                                        field.response
                                    });
                                if input.changed() || input.clicked() {
                                    self.terminal_split.icon_grid_focused = false;
                                    self.quick_input_selected = 0;
                                }
                                VscScrollArea::new().fill().children(ui, |ui| {
                                    ui.column().w_fill().pl(inset).gap(0).children(|ui| {
                                        for (row, cells) in items.chunks(columns).enumerate() {
                                            ui.row().w_fill().gap(spacing).children(|ui| {
                                                for (col, item) in cells.iter().enumerate() {
                                                    let name = item.icon.unwrap();
                                                    let active = row * columns + col
                                                        == self.quick_input_selected;
                                                    let mut cell = Style::row()
                                                        .size(CELL, CELL)
                                                        .center()
                                                        .rounded(5);
                                                    if active {
                                                        cell = cell.bg(to_cpui_color(
                                                            self.colors.list_inactive_selection_bg,
                                                        ));
                                                        if self.terminal_split.icon_grid_focused {
                                                            cell = cell.border(1, pal.focus_border);
                                                        }
                                                    }
                                                    let (_, resp) = ui
                                                        .container(cell)
                                                        .hover(|s| {
                                                            if active {
                                                                s
                                                            } else {
                                                                s.bg(pal.toolbar_hover_bg)
                                                            }
                                                        })
                                                        .children_with_response(|ui| {
                                                            render_codicon(
                                                                ui,
                                                                icons,
                                                                self.font_kinds,
                                                                name,
                                                                "",
                                                                16.,
                                                                fg,
                                                            );
                                                        });
                                                    if active && (reveal || input.changed()) {
                                                        ui.scroll_into_view(&resp);
                                                    }
                                                    if resp.hovered() {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                        workbench_tooltip(
                                                            ui,
                                                            &resp,
                                                            name,
                                                            None,
                                                            Side::Bottom,
                                                            &self.keymap,
                                                            when_ctx,
                                                        );
                                                    }
                                                    if resp.clicked() && !input.changed() {
                                                        picked = Some(item.action.clone());
                                                    }
                                                }
                                            });
                                        }
                                    });
                                });
                            });
                    });
            });
        self.last_quick_input_rect = Some(overlay.rect());
        if let Some(action) = picked {
            self.apply_quick_input_action(action);
        }
    }
}

#[test]
fn search_matches_metadata_and_aliases_once_per_glyph() {
    let icons = |query| {
        items(1, query)
            .into_iter()
            .filter_map(|i| i.icon)
            .collect::<Vec<_>>()
    };
    assert_eq!(icons("PREFERENCES"), ["gear", "settings-gear", "settings"]);
    assert_eq!(icons("repo-create"), ["add"]);
    assert_eq!(icons("launch or deploy"), ["rocket"]);
    assert!(icons("add plus").is_empty());
}
