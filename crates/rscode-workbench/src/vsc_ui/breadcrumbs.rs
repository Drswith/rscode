//! Skinless VS Code `1.151.1` editor breadcrumbs strip (`ADR-0006` Hard Lock 3).
//!
//! Renders a `22px` bar (`breadcrumb.background`) with optional Seti file icon, path segments,
//! `12px`/`13px` `codicon-chevron-right` separators, optional symbol Codicon, and hover
//! brightening to `breadcrumb.focusForeground`.

use cpui::{Color, CursorIcon, FontKind, Response, Style, Ui};

use super::{
    BREADCRUMBS_HEIGHT, CORNER_RADIUS_SMALL, VscPalette, active_codicon_font, active_seti_font,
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
}

/// Locked skinless VS Code `22px` breadcrumbs bar.
pub struct VscBreadcrumbs;

impl VscBreadcrumbs {
    /// Renders the `22px` breadcrumb strip with `codicon-chevron-right` separators.
    pub fn show(
        ui: &mut Ui<'_>,
        segments: &[VscBreadcrumbSegment<'_>],
    ) -> VscBreadcrumbsOutput {
        let pal = VscPalette::current();
        let codicon_font = active_codicon_font();
        let seti_font = active_seti_font();
        let chevron = codicon_glyph("chevron-right");
        let pointer = ui.pointer();
        let mut clicked_index = None;

        let (_, state_anchor) = ui
            .container(Style::row().absolute().left(0.0).top(0.0).size(0.0, 0.0))
            .children_with_response(|_| {});
        let cache_id = state_anchor.id();
        let mut seg_rects = [cpui::Rect::new(0.0, 0.0, 0.0, 0.0); 16];
        let prev_rects = ui.local_mut(cache_id, || seg_rects, |r| *r);
        let prev_hovered = pointer.and_then(|(px, py)| {
            (0..segments.len().min(prev_rects.len()))
                .find(|&i| prev_rects[i].w > 0.0 && prev_rects[i].contains(px, py))
        });

        let (_, bar_response) = ui
            .container(
                Style::row()
                    .w_fill()
                    .h(BREADCRUMBS_HEIGHT)
                    .pl(13.0)
                    .pr(10.0)
                    .gap(1.0)
                    .bg(pal.breadcrumb_bg)
                    .items_center()
                    .overflow_hidden(),
            )
            .children_with_response(|ui| {
                for (idx, seg) in segments.iter().enumerate() {
                    if idx > 0 {
                        let chev_fg = if prev_hovered.is_some_and(|h| idx == h + 1) {
                            pal.breadcrumb_focus_fg
                        } else {
                            pal.breadcrumb_fg
                        };
                        if let Some(ch) = chevron
                            && codicon_font != FontKind::Ui
                        {
                            ui.text(ch)
                                .font(codicon_font)
                                .text_size(12.0)
                                .text_color(chev_fg);
                        } else {
                            ui.text("›")
                                .text_size(13.0)
                                .text_color(chev_fg);
                        }
                    }

                    let base_fg = if prev_hovered == Some(idx) {
                        pal.breadcrumb_focus_fg
                    } else {
                        pal.breadcrumb_fg
                    };

                    let (_, seg_resp) = ui
                        .container(
                            Style::row()
                                .h(BREADCRUMBS_HEIGHT - 2.0)
                                .px(3.0)
                                .gap(3.0)
                                .rounded(CORNER_RADIUS_SMALL)
                                .items_center(),
                        )
                        .hover(|s| s.bg(pal.toolbar_hover_bg))
                        .children_with_response(|ui| {
                            if let Some(glyph) = seg.icon_glyph {
                                let icon_font = if seg.is_seti_icon {
                                    seti_font
                                } else {
                                    codicon_font
                                };
                                let icon_sz = if seg.is_seti_icon { 14.0 } else { 13.0 };
                                let color = seg.icon_color.unwrap_or(base_fg);
                                if icon_font != FontKind::Ui {
                                    ui.text(glyph).font(icon_font).text_size(icon_sz).text_color(color);
                                } else {
                                    ui.text(glyph).text_size(12.0).text_color(color);
                                }
                            }
                            ui.text(seg.label)
                                .text_size(12.0)
                                .text_color(base_fg);
                        });
                    if idx < seg_rects.len() {
                        seg_rects[idx] = seg_resp.rect();
                    }
                    let hovered = seg_resp.hovered()
                        || pointer.is_some_and(|(px, py)| seg_resp.rect().contains(px, py));
                    if hovered {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if seg_resp.clicked() {
                        clicked_index = Some(idx);
                    }
                }
            });
        if seg_rects != prev_rects {
            ui.local_mut(cache_id, || seg_rects, |r| *r = seg_rects);
        }

        VscBreadcrumbsOutput {
            bar_response,
            clicked_index,
        }
    }
}
