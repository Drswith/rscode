use rscode_terminal::{TermCellFlags, TerminalPalette, TerminalSession};

fn detached(palette: TerminalPalette) -> TerminalSession {
    let t = TerminalSession::headless(1, "Task A", 80, 8, palette);
    assert!(t.child_pid().is_none());
    t
}
fn selection(t: &TerminalSession) -> String {
    t.selection_text((0, 0), (i32::from(t.rows) - 1, t.cols - 1))
        .trim_end()
        .to_string()
}

#[test]
fn results_message_ansi_style_crosses_line_and_resets() {
    let message = "a \x1b[31mred\x1b[1m bold\nnext\x1b[0m plain \x1b[1;32mx\x1b]8;;link\x07y";
    let palette = TerminalPalette::dark_modern();
    let mut t = detached(palette);
    // Terminal linefeeds preserve the column. A text message starts each
    // new line in column zero, so send CRLF for its one hard line break.
    t.feed_output(message.replace('\n', "\r\n").as_bytes());
    assert_eq!(selection(&t), "a red bold\nnext plain xy");
    for (row, range, bold) in [(0, 2..10, 5..10), (1, 0..4, 0..4)] {
        for (i, c) in t.visible_row(row)[..11].iter().enumerate() {
            assert_eq!(
                c.fg,
                if range.contains(&i) {
                    palette.ansi[1]
                } else {
                    palette.foreground
                }
            );
            assert_eq!(c.flags.contains(TermCellFlags::BOLD), bold.contains(&i));
        }
    }
}
