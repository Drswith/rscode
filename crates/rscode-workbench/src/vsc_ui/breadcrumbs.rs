//! Skinless VS Code `1.151.1` editor breadcrumbs strip (`ADR-0006` Hard Lock 3).
//!
//! Renders a `22px` bar (`breadcrumb.background`) with optional Seti file icon, path segments,
//! `16px` `codicon-chevron-right` separators, optional symbol Codicon, and hover
//! brightening to `breadcrumb.focusForeground`.

use cpui::{Color, CursorIcon, FontKind, Response, Style, Ui};

use super::{
    BREADCRUMBS_HEIGHT, VscPalette, active_codicon_font, active_seti_font,
    codicon_glyph,
};

/// Single folder, file, or outline symbol segment inside [`VscBreadcrumbs`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscBreadcrumbSegment<'a> {
    /// Display text for this segment.
    pub label: &'a str,
    /// Optional icon glyph (Seti codepoint for files, Codicon codepoint for symbols).
    pub icon_glyph: Option<char>,
    /// Optional icon color (falls back to segment text color).
    pub icon_color: Option<Color>,
    /// Whether `icon_glyph` comes from the Seti font (otherwise Codicon font).
    pub is_seti_icon: bool,
}

impl<'a> VscBreadcrumbSegment<'a> {
    /// Creates a plain text folder/path segment.
    #[must_use]
    pub const fn path(label: &'a str) -> Self {
        Self {
            label,
            icon_glyph: None,
            icon_color: None,
            is_seti_icon: false,
        }
    }

    /// Creates a file segment with an optional Seti font glyph and color.
    #[must_use]
    pub const fn file(label: &'a str, icon_glyph: Option<char>, icon_color: Option<Color>) -> Self {
        Self {
            label,
            icon_glyph,
            icon_color,
            is_seti_icon: true,
        }
    }

    /// Creates a symbol segment with an optional Codicon glyph and color.
    #[must_use]
    pub const fn symbol(label: &'a str, icon_glyph: Option<char>, icon_color: Option<Color>) -> Self {
        Self {
            label,
            icon_glyph,
            icon_color,
            is_seti_icon: false,
        }
    }
}

/// Output returned by [`VscBreadcrumbs::show`].
#[derive(Clone, Debug)]
pub struct VscBreadcrumbsOutput {
    /// Outer `22px` breadcrumb bar response.
    pub bar_response: Response,
    /// Clicked segment index (`0..segments.len()`), if any.
    pub clicked_index: Option<usize>,
    /// Screen-space item bounds for anchoring the picker.
    pub clicked_rect: cpui::Rect,
}

/// Locked skinless VS Code `22px` breadcrumbs bar.
pub struct VscBreadcrumbs;

impl VscBreadcrumbs {
    /// Renders the `22px` breadcrumb strip with `codicon-chevron-right` separators.
    pub fn show(
        ui: &mut Ui<'_>,
        segments: &[VscBreadcrumbSegment<'_>],
    ) -> VscBreadcrumbsOutput {
        Self::show_selected(ui, segments, None, |_, _, _| {})
    }

    pub(crate) fn show_selected(
        ui: &mut Ui<'_>,
        segments: &[VscBreadcrumbSegment<'_>],
        selected: Option<usize>,
        mut item_hover: impl FnMut(&mut Ui<'_>, &Response, usize),
    ) -> VscBreadcrumbsOutput {
        let pal = VscPalette::current();
        let codicon_font = active_codicon_font();
        let seti_font = active_seti_font();
        let chevron = codicon_glyph("chevron-right");
        let pointer = ui.pointer();
        let mut clicked_index = None;
        let mut clicked_rect = cpui::Rect::default();

        let (_, state_anchor) = ui
            .container(Style::row().absolute().left(0.0).top(0.0).size(0.0, 0.0))
            .children_with_response(|_| {});
        let cache_id = state_anchor.id();
        let mut seg_rects = [cpui::Rect::new(0.0, 0.0, 0.0, 0.0); 16];
        let prev_rects = ui.local_mut(cache_id, || seg_rects, |r| *r);
        let prev_hovered = pointer.and_then(|(px, py)| {
            (0..segments.len().min(prev_rects.len()))
                .find(|&i| prev_rects[i].w > 0.0 && super::pixel_bounds(prev_rects[i]).contains(px, py))
        });

        let (_, bar_response) = ui
            .container(
                Style::row()
                    .w_fill()
                    .h(BREADCRUMBS_HEIGHT)
                    .bg(pal.breadcrumb_bg)
                    .items_center()
                    .overflow_hidden(),
            )
            .children_with_response(|ui| {
                let focus = focus_ink(&pal);
                let mut advance = 0.0_f32;
                for (idx, seg) in segments.iter().enumerate() {
                    // editortitlecontrol.css and breadcrumbsWidget.ts put the separator inside the item.
                    let active = selected == Some(idx);
                    let fg = if active {
                        if pal.breadcrumb_active_sel_fg == pal.breadcrumb_focus_fg {
                            focus
                        } else {
                            pal.breadcrumb_active_sel_fg
                        }
                    } else if prev_hovered == Some(idx) {
                        focus
                    } else {
                        pal.breadcrumb_fg
                    };
                    // editortitlecontrol.css:33–43 and breadcrumbsWidget.css:34–36
                    // put the leading spacer and trailing padding inside the clickable items.
                    let item = Style::row().h(BREADCRUMBS_HEIGHT).items_center()
                        .pl(if idx == 0 { 16 } else { 0 })
                        .pr(if idx + 1 == segments.len() { 8 } else { 0 });
                    let (label_clicked, seg_resp) = ui
                        .container(item)
                        .children_with_response(|ui| {
                            if let Some(glyph) = seg.icon_glyph {
                                // Seti's 150% font occupies the fixed 16px iconLabel.css slot.
                                let (font, size, gap) = if seg.is_seti_icon {
                                    (seti_font, 20, 6)
                                } else {
                                    (codicon_font, 16, 3)
                                };
                                ui.container(Style::row().w(16 + gap).items_center()).children(|ui| {
                                    let ink = seg.icon_color.unwrap_or(fg);
                                    ui.text(glyph).font(font).text_size(size).text_color(
                                        if seg.is_seti_icon { ink } else { super::diagonal_ink(ink) },
                                    );
                                });
                            }
                            // Snap cumulative CSS advances so each separator lands on a device pixel.
                            let start = advance.round();
                            advance += super::floating_menu::text_width(ui, seg.label);
                            let width = advance.round() - start;
                            let slot = Style::column().w(width).h(BREADCRUMBS_HEIGHT).justify_center().items_start();
                            let (_, label) = ui.container(slot).children_with_response(|ui| {
                                let font = super::system_font::system_font();
                                let natural = ui.font_system().measure(font, seg.label).ceil();
                                ui.text(seg.label)
                                    .w(natural)
                                    .font(font.kind)
                                    .letter_spacing(font.letter_spacing)
                                    .text_size(font.size)
                                    .truncate()
                                    .text_color(fg);
                                if active {
                                    // breadcrumbscontrol.css:52–59 uses a text underline. Follow
                                    // cpui's baseline_in and rich.rs underline metrics in the 22px line.
                                    let metrics = ui.font_system().metrics(font);
                                    let baseline = (BREADCRUMBS_HEIGHT + metrics.cap_height) / 2.0;
                                    let y = baseline + (metrics.descent * 0.4).max(1.0);
                                    ui.container(Style::row().absolute().top(y).left(0).right(0).h(1).bg(fg));
                                }
                            });
                            if idx + 1 < segments.len() {
                                if let Some(ch) = chevron && codicon_font != FontKind::Ui {
                                    ui.text(ch).font(codicon_font).text_size(16).text_color(super::diagonal_ink(fg));
                                } else {
                                    ui.text("›").text_size(13).text_color(fg);
                                }
                            }
                            label.clicked()
                        });
                    if selected.is_none() {
                        item_hover(ui, &seg_resp, idx);
                    }
                    if idx < seg_rects.len() {
                        seg_rects[idx] = seg_resp.rect();
                    }
                    let hovered = seg_resp.hovered()
                        || pointer.is_some_and(|(px, py)| super::pixel_bounds(seg_resp.rect()).contains(px, py));
                    if hovered {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if label_clicked || seg_resp.clicked() {
                        clicked_index = Some(idx);
                        clicked_rect = seg_resp.rect();
                    }
                }
            });
        if seg_rects != prev_rects {
            ui.local_mut(cache_id, || seg_rects, |r| *r = seg_rects);
        }

        VscBreadcrumbsOutput {
            bar_response,
            clicked_index,
            clicked_rect,
        }
    }
}

#[test]
fn breadcrumb_hit_area_includes_item_padding_but_not_blank_rail() {
    use std::{cell::Cell, rc::Rc};

    struct Bar(Rc<Cell<Option<usize>>>);
    impl cpui::App for Bar {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let items = [VscBreadcrumbSegment::path("src"), VscBreadcrumbSegment::path("…")];
            if let Some(i) = VscBreadcrumbs::show(ui, &items).clicked_index {
                self.0.set(Some(i));
            }
        }
    }

    let clicked = Rc::new(Cell::new(None));
    let mut h = cpui_test::Harness::new(Bar(clicked.clone()));
    h.settle();
    let labels = h.all(cpui_test::Role::Label);
    let first = labels.iter().find(|e| e.name() == Some("src")).unwrap().rect();
    let last = labels.iter().find(|e| e.name() == Some("…")).unwrap().rect();
    let y = last.y + last.h / 2.0;
    h.click_at((first.x - 8.0, y));
    assert_eq!(clicked.take(), Some(0));
    h.click_at((last.right() + 4.0, y));
    assert_eq!(clicked.take(), Some(1));
    h.click_at((last.right() + 12.0, y));
    assert_eq!(clicked.get(), None);
}

// editorColors.ts:369–383. The inherited palette uses transparent(foreground, 0.8)
// for idle items and an HSL lightness adjustment for focus and selection.
fn focus_ink(pal: &VscPalette) -> Color {
    let fg = pal.description_fg;
    if pal.breadcrumb_focus_fg != fg || pal.breadcrumb_fg != fg.alpha(0.8) {
        return pal.breadcrumb_focus_fg;
    }
    let base = rscode_theme::Rgba8 {
        r: (fg.r * 255.0).round() as u8,
        g: (fg.g * 255.0).round() as u8,
        b: (fg.b * 255.0).round() as u8,
        a: (fg.a * 255.0).round() as u8,
    };
    let (h, s, l) = base.to_hsl();
    crate::to_cpui_color(rscode_theme::Rgba8::from_hsl(h, s, l * if pal.is_dark { 1.1 } else { 0.8 }, base.a))
}
