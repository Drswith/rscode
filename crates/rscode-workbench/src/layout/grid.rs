use super::{LayoutConfig, Rect, WorkbenchRects, compute_workbench_rects};
use crate::{ShellMetrics, ShellMode};

// Only geometry drives grid slicing. Each part still processes input on every frame.
#[derive(PartialEq)]
struct Inputs {
    bounds: Rect,
    config: LayoutConfig,
    mode: ShellMode,
    spacing: f32,
    activity_width: f32,
    maximized: bool,
}

#[derive(Default)]
pub(super) struct Grid {
    inputs: Option<Inputs>,
    rects: WorkbenchRects,
    pub(super) primary_card: Option<Rect>,
    #[cfg(test)]
    layouts: usize,
}

impl Grid {
    pub(super) fn resolve(
        &mut self,
        bounds: Rect,
        config: LayoutConfig,
        metrics: ShellMetrics,
        maximized: bool,
    ) -> WorkbenchRects {
        // The command center is internal to the fixed-height title bar.
        let inputs = Inputs {
            bounds,
            config: LayoutConfig {
                command_center_visible: false,
                ..config
            },
            mode: metrics.mode,
            spacing: metrics.spacing,
            activity_width: metrics.activity_bar_width(),
            maximized: maximized && !config.zen_mode,
        };
        if self.inputs.as_ref() != Some(&inputs) {
            let rects = if inputs.maximized {
                maximized_secondary(bounds, config, metrics)
            } else {
                compute_workbench_rects(bounds, config, metrics)
            };
            // gridview.ts:935 and paneCompositePart.ts:686 keep floating insets
            // when a horizontal maximize leaves the full-height sidebar in place.
            // Reordering columns can still change its outer gutter at equal width.
            let card_key = |r: &WorkbenchRects, c: LayoutConfig| {
                (
                    r.primary_outer_rect,
                    r.gap,
                    c.side_bar_location,
                    c.activity_bar_location,
                    c.panel_location,
                    c.panel_alignment,
                    r.secondary_side_bar_rect.is_some(),
                    r.panel_rect.is_some(),
                )
            };
            if self
                .inputs
                .as_ref()
                .is_none_or(|last| card_key(&self.rects, last.config) != card_key(&rects, config))
            {
                self.primary_card = rects.primary_card_rect();
            }
            self.rects = rects;
            self.inputs = Some(inputs);
            #[cfg(test)]
            {
                self.layouts += 1;
            }
        }
        self.rects
    }
}

// layout.ts setAuxiliaryBarMaximized hides sibling grid leaves without losing their sizes.
fn maximized_secondary(
    bounds: Rect,
    mut config: LayoutConfig,
    metrics: crate::ShellMetrics,
) -> WorkbenchRects {
    config.panel_visible = false;
    config.side_bar_visible = false;
    config.auxiliary_bar_visible = false;
    config.centered_layout = false;
    let mut layout = compute_workbench_rects(bounds, config, metrics);
    layout.secondary_side_bar_rect = Some(layout.editor_rect);
    layout.editor_rect = Rect::default();
    layout.editor_content_rect = Rect::default();
    layout
}

#[test]
fn only_grid_changes_reslice_the_workbench() {
    let mut grid = Grid::default();
    let bounds = Rect::new(0., 0., 1280., 800.);
    let mut config = LayoutConfig::default();
    let mut metrics = ShellMetrics::default();
    let first = grid.resolve(bounds, config, metrics, false);
    config.command_center_visible = !config.command_center_visible;
    metrics.tab_action_reserve_space = !metrics.tab_action_reserve_space;
    assert_eq!(grid.resolve(bounds, config, metrics, false), first);
    assert_eq!(grid.layouts, 1);

    config.panel_visible = !config.panel_visible;
    let panel = grid.resolve(bounds, config, metrics, false);
    assert_ne!(panel.editor_rect, first.editor_rect);
    assert_eq!(panel.title_bar_rect, first.title_bar_rect);
    assert_eq!(panel.status_bar_rect, first.status_bar_rect);
    metrics.activity_bar_compact = true;
    let compact = grid.resolve(bounds, config, metrics, false);
    assert_ne!(compact.activity_bar_rect, panel.activity_bar_rect);
    let wider = Rect::new(0., 0., 1400., 800.);
    let resized = grid.resolve(wider, config, metrics, false);
    assert_eq!(resized, compute_workbench_rects(wider, config, metrics));
    assert_eq!(
        grid.resolve(wider, config, metrics, true).editor_rect,
        Rect::default()
    );
    assert_eq!(grid.resolve(wider, config, metrics, false), resized);
    assert_eq!(grid.layouts, 6);
}
