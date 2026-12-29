use super::{
    isolated,
    scm::{labels, tree},
};

#[test]
#[ignore = "explicit difference suite"]
fn scm_tree_group_guide_at_twenty_pixels() {
    isolated(|root| {
        let mut h = tree(root, &["src/a.ts", "c.ts"]);
        let list = labels(&h);
        let row = list.iter().find(|(s, _)| s == "a.ts").unwrap().1;
        let x = h.app.last_layout.side_bar_rect.unwrap().x as usize + 4 + 16;
        h.move_to(super::support::center(row));
        h.frame();
        h.settle();
        let frame = h.snapshot();
        let middle = (row.y + row.h / 2.) as usize;
        let stroke = (middle - 5..middle + 5).all(|y| {
            let i = y * frame.width as usize + x;
            frame.pixels[i] != frame.pixels[i - 1] && frame.pixels[i] != frame.pixels[i + 1]
        });
        assert!(
            stroke,
            "[RK-6810] changes tree lacks the vertical group guide at pane inset 4 plus 16 pixels"
        );
    });
}
