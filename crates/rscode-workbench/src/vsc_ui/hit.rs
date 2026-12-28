//! The CSS pixel containing the leading edge belongs to the next inline box.
//! Snap shared edges after layout, never round each child's advance separately.
use cpui::Rect;

pub(crate) fn pixel_bounds(r: Rect) -> Rect {
    let (x, y) = (r.x.floor(), r.y.floor());
    Rect::new(x, y, r.right().floor() - x, r.bottom().floor() - y)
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
