//! The CSS pixel containing the leading edge belongs to the next inline box.
//! Snap shared edges after layout, never round each child's advance separately.
use cpui::{Rect, Response, Ui};

pub(crate) fn pixel_bounds(r: Rect) -> Rect {
    let (x, y) = (r.x.floor(), r.y.floor());
    Rect::new(x, y, r.right().floor() - x, r.bottom().floor() - y)
}

/// Clip adjacent spans on the same pixel grid as their parent viewport.
pub(crate) fn visible_bounds(r: Rect, clip: Rect) -> Rect {
    pixel_bounds(r).intersect(pixel_bounds(clip))
}

/// Child ink is built before cpui returns its parent response. Keep the measured
/// box in that widget's scope and invalidate on movement, including disappearance.
pub(crate) fn ink_hover(ui: &mut Ui<'_>, key: impl std::hash::Hash, clip: Option<Rect>) -> bool {
    let r = ui.local_mut(("ink-bounds", key), Rect::default, |r| *r);
    let Some((x, y)) = ui.pointer() else {
        return false;
    };
    clip.map_or_else(|| pixel_bounds(r), |c| visible_bounds(r, c))
        .contains(x, y)
}

pub(crate) fn record_ink(ui: &mut Ui<'_>, key: impl std::hash::Hash, response: &Response) {
    let r = response.rect();
    let previous = ui.local_mut(("ink-bounds", key), Rect::default, |last| {
        std::mem::replace(last, r)
    });
    if previous != r
        && ui.pointer().is_some_and(|(x, y)| {
            pixel_bounds(previous).contains(x, y) != pixel_bounds(r).contains(x, y)
        })
    {
        ui.request_repaint();
    }
}

#[test]
fn partially_visible_children_have_one_owner_per_pixel_and_no_hidden_hits() {
    let clip = Rect::new(10.6, 2.8, 14.1, 6.5);
    let left = visible_bounds(Rect::new(-2.8, -1., 21.6, 20.), clip);
    let right = visible_bounds(Rect::new(18.8, -1., 25., 20.), clip);
    for y in 0..12 {
        for x in 0..40 {
            let point = |r: Rect| r.contains(x as f32, y as f32);
            assert_eq!(
                point(left) as u8 + point(right) as u8,
                point(pixel_bounds(clip)) as u8
            );
        }
    }
    assert_eq!(visible_bounds(Rect::new(24.7, 0., 100., 20.), clip).w, 0.);
}

#[test]
fn fractional_neighbors_partition_pixels_without_gaps_or_double_hits() {
    let row = [0.0, 18.21875, 46.875, 66.0];
    let boxes: Vec<_> = row
        .windows(2)
        .map(|w| pixel_bounds(Rect::new(w[0], 0., w[1] - w[0], 12.)))
        .collect();
    for x in 0..66 {
        assert_eq!(boxes.iter().filter(|b| b.contains(x as f32, 6.)).count(), 1);
    }
    assert!(boxes[1].contains(18., 6.));
    assert!(boxes[2].contains(46., 6.));
    assert!(!boxes[2].contains(66., 6.));
    assert_eq!(pixel_bounds(Rect::new(7.8, 1., 0., 1.)).w, 0.);
}
