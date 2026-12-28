//! Comprehensive safe unit tests for `rscode-terminal` (ANSI, grid, reflow, IPC, keymap).

#![forbid(unsafe_code)]

use rscode_terminal::{
    FrameDecoder, IpcError, PtyFrame, TermCellFlags, TermColor, TermCursorShape, TermKeyMods,
    TerminalGrid, TerminalKey, TerminalPalette, TerminalSession, TerminalSize, encode_terminal_key,
    xterm_256_color,
};
use rscode_theme::{Rgba8, WorkbenchColors};

fn row_text(session: &TerminalSession, row: u16) -> String {
    let s: String = session
        .visible_row(row)
        .iter()
        .filter(|c| !c.flags.contains(TermCellFlags::WIDE_SPACER))
        .map(|c| c.ch)
        .collect();
    s.trim_end_matches(' ').to_owned()
}

fn display_row_text(session: &TerminalSession, row: u16) -> String {
    let s: String = session
        .display_row(row)
        .iter()
        .filter(|c| !c.flags.contains(TermCellFlags::WIDE_SPACER))
        .map(|c| c.ch)
        .collect();
    s.trim_end_matches(' ').to_owned()
}

#[test]
fn preserves_core_exports_and_defaults() {
    let cell = rscode_terminal::TermCell::blank(Rgba8::rgb(0xCCCCCC), Rgba8::rgb(0x181818));
    assert_eq!(cell.ch, ' ');
    assert_eq!(TerminalSize::default(), TerminalSize { cols: 80, rows: 24 });
}

#[test]
fn sgr_16_256_truecolor_and_live_palette_switch() {
    let dark = TerminalPalette::from_workbench_colors(&WorkbenchColors::dark_modern());
    let light = TerminalPalette::from_workbench_colors(&WorkbenchColors::light_modern());
    let mut session = TerminalSession::headless(1, "test", 40, 6, dark);

    // 1. ANSI 16 fg/bg + bold/italic/underline/inverse + partial resets
    session.feed_output(b"\x1b[1;3;4;7;31;44mA\x1b[22;23;24;27mB\x1b[92;103mC\x1b[0mD");
    let r0 = session.visible_row(0);
    assert_eq!(r0[0].ch, 'A');
    assert_eq!(r0[0].fg, dark.ansi[1]);
    assert_eq!(r0[0].bg, dark.ansi[4]);
    assert_eq!(
        r0[0].flags,
        TermCellFlags::BOLD
            | TermCellFlags::ITALIC
            | TermCellFlags::UNDERLINE
            | TermCellFlags::INVERSE
    );
    assert_eq!(r0[1].ch, 'B');
    assert_eq!(r0[1].flags, TermCellFlags::empty());
    assert_eq!(r0[1].fg, dark.ansi[1]);
    assert_eq!(r0[2].ch, 'C');
    assert_eq!(r0[2].fg, dark.ansi[10]); // bright green
    assert_eq!(r0[2].bg, dark.ansi[11]); // bright yellow
    assert_eq!(r0[3].ch, 'D');
    assert_eq!(r0[3].fg, dark.foreground);
    assert_eq!(r0[3].bg, dark.background);

    // 2. xterm 256-color (cube index 196 = 255,0,0; grayscale index 244 = 128,128,128)
    session.feed_output(b"\x1b[38;5;196;48;5;244mE\x1b[38:5:46mF\x1b[0m");
    let r0 = session.visible_row(0);
    assert_eq!(r0[4].ch, 'E');
    assert_eq!(r0[4].fg, Rgba8::rgb(0xFF0000));
    assert_eq!(r0[4].bg, Rgba8::rgb(0x808080));
    assert_eq!(r0[5].ch, 'F');
    assert_eq!(r0[5].fg, xterm_256_color(46, &dark.ansi));

    // Verify 0..16 delegate to palette.ansi, 16..232 cube, 232..256 ramp
    assert_eq!(xterm_256_color(9, &dark.ansi), dark.ansi[9]);
    assert_eq!(xterm_256_color(16, &dark.ansi), Rgba8::rgb(0x000000));
    assert_eq!(xterm_256_color(231, &dark.ansi), Rgba8::rgb(0xFFFFFF));
    assert_eq!(xterm_256_color(232, &dark.ansi), Rgba8::rgb(0x080808));
    assert_eq!(xterm_256_color(255, &dark.ansi), Rgba8::rgb(0xEEEEEE));

    // 3. TrueColor semicolon + colon (with ITU colorspace subparam) forms
    session.feed_output(b"\x1b[38;2;18;52;86;48;2;171;205;239mG\x1b[38:2::1:2:3mH\x1b[0m");
    let r0 = session.visible_row(0);
    assert_eq!(r0[6].ch, 'G');
    assert_eq!(r0[6].fg, Rgba8::rgb(0x123456));
    assert_eq!(r0[6].bg, Rgba8::rgb(0xABCDEF));
    assert_eq!(r0[7].ch, 'H');
    assert_eq!(r0[7].fg, Rgba8::rgb(0x010203));

    // 4. Instant palette re-coloring updates DefaultFg/DefaultBg/Ansi(0..16) without touching TrueColor/cube
    let rev_before = session.revision();
    session.set_palette(light);
    assert!(session.revision() > rev_before);
    let r0 = session.visible_row(0);
    assert_eq!(r0[0].fg, light.ansi[1]);
    assert_eq!(r0[0].bg, light.ansi[4]);
    assert_eq!(r0[3].fg, light.foreground);
    assert_eq!(r0[3].bg, light.background);
    assert_eq!(r0[4].fg, Rgba8::rgb(0xFF0000)); // cube 196 unchanged
    assert_eq!(r0[6].fg, Rgba8::rgb(0x123456)); // truecolor unchanged
    assert_eq!(r0[6].bg, Rgba8::rgb(0xABCDEF)); // truecolor unchanged

    // Sanity check TermColor helper
    assert!(TermColor::DefaultFg.is_palette_dependent());
    assert!(TermColor::Ansi(5).is_palette_dependent());
    assert!(TermColor::Indexed256(15).is_palette_dependent());
    assert!(!TermColor::Indexed256(16).is_palette_dependent());
    assert!(!TermColor::TrueColor(Rgba8::rgb(0x112233)).is_palette_dependent());
}

#[test]
fn cjk_wide_chars_overwrite_cleanup_and_selection_text() {
    let mut session = TerminalSession::headless(2, "cjk", 10, 4, TerminalPalette::dark_modern());
    session.feed_output("A中B🚀C".as_bytes());

    let r0 = session.visible_row(0);
    assert_eq!(r0[0].ch, 'A');
    assert_eq!(r0[1].ch, '中');
    assert!(r0[1].flags.contains(TermCellFlags::WIDE_CHAR));
    assert_eq!(r0[2].ch, ' ');
    assert!(r0[2].flags.contains(TermCellFlags::WIDE_SPACER));
    assert_eq!(r0[3].ch, 'B');
    assert_eq!(r0[4].ch, '🚀');
    assert!(r0[4].flags.contains(TermCellFlags::WIDE_CHAR));
    assert!(r0[5].flags.contains(TermCellFlags::WIDE_SPACER));
    assert_eq!(r0[6].ch, 'C');

    // selection_text must skip WIDE_SPACER cells
    assert_eq!(session.selection_text((0, 0), (0, 6)), "A中B🚀C");

    // Overwriting leading half of '中' (col 1) must clear trailing spacer at col 2
    session.feed_output(b"\x1b[1;2HX");
    let r0 = session.visible_row(0);
    assert_eq!(r0[1].ch, 'X');
    assert!(!r0[1].flags.contains(TermCellFlags::WIDE_CHAR));
    assert_eq!(r0[2].ch, ' ');
    assert!(!r0[2].flags.contains(TermCellFlags::WIDE_SPACER));

    // Overwriting trailing spacer of '🚀' (col 5) must clear leading char at col 4
    session.feed_output(b"\x1b[1;6HY");
    let r0 = session.visible_row(0);
    assert_eq!(r0[4].ch, ' ');
    assert!(!r0[4].flags.contains(TermCellFlags::WIDE_CHAR));
    assert_eq!(r0[5].ch, 'Y');
    assert!(!r0[5].flags.contains(TermCellFlags::WIDE_SPACER));

    // Wide char at final column (col 9 of width 10) wraps cleanly to next row
    session.feed_output("\x1b[2;10H汉".as_bytes());
    let r1 = session.visible_row(1);
    let r2 = session.visible_row(2);
    assert_eq!(r1[9].ch, ' ');
    assert_eq!(r2[0].ch, '汉');
    assert!(r2[0].flags.contains(TermCellFlags::WIDE_CHAR));
    assert!(r2[1].flags.contains(TermCellFlags::WIDE_SPACER));
}

#[test]
fn cursor_motions_modes_osc_title_and_edit_sequences() {
    let mut session = TerminalSession::headless(3, "init", 20, 6, TerminalPalette::dark_modern());

    // OSC 0 and OSC 2 update sequence_title without overwriting process_title.
    session.feed_output(b"\x1b]0;first-title\x07");
    assert_eq!(session.process_title(), "init");
    assert_eq!(session.title, "init");
    assert_eq!(session.sequence_title(), "first-title");
    session.feed_output(b"\x1b]2;second-title\x1b\\");
    assert_eq!(session.process_title(), "init");
    assert_eq!(session.title, "init");
    assert_eq!(session.sequence_title(), "second-title");

    // DECSCUSR cursor shapes & DEC private modes
    session.feed_output(b"\x1b[5 q");
    assert_eq!(session.cursor_state().shape, TermCursorShape::Beam);
    session.feed_output(b"\x1b[4 q");
    assert_eq!(session.cursor_state().shape, TermCursorShape::Underline);
    session.feed_output(b"\x1b[2 q");
    assert_eq!(session.cursor_state().shape, TermCursorShape::Block);

    session.feed_output(b"\x1b[?25l\x1b[?1h\x1b[?2004h");
    assert!(!session.cursor_state().visible);
    assert!(session.application_cursor_keys());
    assert!(session.bracketed_paste());

    session.feed_output(b"\x1b[?25h\x1b[?1l\x1b[?2004l");
    assert!(session.cursor_state().visible);
    assert!(!session.application_cursor_keys());
    assert!(!session.bracketed_paste());

    // Tab stops (8-col), BS, CR, LF, CUP, save/restore
    session.feed_output(b"a\tb\x08c\r\n");
    assert_eq!(row_text(&session, 0), "a       c");
    session.feed_output(b"\x1b[3;5H\x1b7\x1b[1;1HZ\x1b8W");
    assert_eq!(session.visible_row(0)[0].ch, 'Z');
    assert_eq!(session.visible_row(2)[4].ch, 'W');

    // ICH (@), DCH (P), ECH (X), EL (K)
    session.feed_output(b"\x1b[4;1Habcdef\x1b[4;3H\x1b[2@XY");
    assert_eq!(row_text(&session, 3), "abXYcdef");
    session.feed_output(b"\x1b[4;3H\x1b[2P");
    assert_eq!(row_text(&session, 3), "abcdef");
    session.feed_output(b"\x1b[4;3H\x1b[2X");
    assert_eq!(row_text(&session, 3), "ab  ef");
    session.feed_output(b"\x1b[4;5H\x1b[0K");
    assert_eq!(row_text(&session, 3), "ab");

    // DECSTBM scroll region, SU, SD, IL, DL
    session.clear();
    session.feed_output(b"L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5");
    session.feed_output(b"\x1b[2;4r"); // rows 1..=3 (0-based)
    session.feed_output(b"\x1b[1S"); // scroll region up by 1
    assert_eq!(row_text(&session, 0), "L0");
    assert_eq!(row_text(&session, 1), "L2");
    assert_eq!(row_text(&session, 2), "L3");
    assert_eq!(row_text(&session, 3), "");
    assert_eq!(row_text(&session, 4), "L4");
    session.feed_output(b"\x1b[2;1H\x1b[1LNEW");
    assert_eq!(row_text(&session, 1), "NEW");
    assert_eq!(row_text(&session, 2), "L2");
    session.feed_output(b"\x1b[2;1H\x1b[1M");
    assert_eq!(row_text(&session, 1), "L2");
    assert_eq!(row_text(&session, 2), "L3");

    // ED 3 clears scrollback
    let mut grid = TerminalGrid::new(10, 2, TerminalPalette::dark_modern(), 100);
    grid.feed(b"1\r\n2\r\n3\r\n4");
    assert!(grid.scrollback_len() >= 2);
    grid.feed(b"\x1b[3J");
    assert_eq!(grid.scrollback_len(), 0);
}

#[test]
fn resize_reflows_wrapped_lines_and_tracks_dirty_rows() {
    let mut session = TerminalSession::headless(4, "reflow", 20, 5, TerminalPalette::dark_modern());
    let _ = session.take_dirty_rows();

    session.feed_output(b"HelloWorld123456");
    let dirty = session.take_dirty_rows();
    assert_eq!(dirty, vec![0]);
    assert_eq!(row_text(&session, 0), "HelloWorld123456");
    assert_eq!(session.cursor_state().row, 0);
    assert_eq!(session.cursor_state().col, 16);

    // Shrink width 20 -> 6: wraps across 3 rows (6 + 6 + 4)
    session.resize(6, 5).expect("resize shrink");
    assert_eq!(row_text(&session, 0), "HelloW");
    assert_eq!(row_text(&session, 1), "orld12");
    assert_eq!(row_text(&session, 2), "3456");
    assert_eq!(session.cursor_state().row, 2);
    assert_eq!(session.cursor_state().col, 4);

    // selection_text across soft-wrapped rows joins cleanly without '\n'
    assert_eq!(session.selection_text((0, 0), (2, 3)), "HelloWorld123456");

    // Grow width 6 -> 20: unwraps back into a single row
    session.resize(20, 5).expect("resize grow");
    assert_eq!(row_text(&session, 0), "HelloWorld123456");
    assert_eq!(row_text(&session, 1), "");
    assert_eq!(session.cursor_state().row, 0);
    assert_eq!(session.cursor_state().col, 16);
}

#[test]
fn alternate_screen_saves_and_restores_primary_and_cursor() {
    let mut session = TerminalSession::headless(5, "alt", 20, 4, TerminalPalette::dark_modern());
    session.feed_output(b"PRIMARY-0\r\nPRIMARY-1\x1b[2;6H");
    let saved_cursor = session.cursor_state();
    assert!(!session.is_alt_screen());

    // Enter alt screen (?1049h)
    session.feed_output(b"\x1b[?1049h");
    assert!(session.is_alt_screen());
    assert_eq!(row_text(&session, 0), "");
    session.feed_output(b"ALT-FRAME-LINE");
    assert_eq!(row_text(&session, 0), "ALT-FRAME-LINE");

    // Resize while in alt screen, then exit (?1049l) -> primary restored & resized
    session.resize(24, 5).expect("resize in alt");
    session.feed_output(b"\x1b[?1049l");
    assert!(!session.is_alt_screen());
    assert_eq!(row_text(&session, 0), "PRIMARY-0");
    assert_eq!(row_text(&session, 1), "PRIMARY-1");
    assert_eq!(session.cursor_state().row, saved_cursor.row);
    assert_eq!(session.cursor_state().col, saved_cursor.col);
}

#[test]
fn scrollback_viewport_and_selection_across_history() {
    let mut session = TerminalSession::headless(6, "sb", 12, 3, TerminalPalette::dark_modern());
    session.feed_output(b"row0\r\nrow1\r\nrow2\r\nrow3\r\nrow4");
    assert_eq!(session.scrollback_len(), 2);
    assert_eq!(row_text(&session, 0), "row2");
    assert_eq!(row_text(&session, 2), "row4");

    session.scroll_display(2);
    assert_eq!(session.display_offset(), 2);
    assert_eq!(display_row_text(&session, 0), "row0");
    assert_eq!(display_row_text(&session, 1), "row1");
    assert_eq!(display_row_text(&session, 2), "row2");

    // Selection spans scrollback (-2, -1) into live screen (0)
    assert_eq!(session.selection_text((-2, 0), (0, 3)), "row0\nrow1\nrow2");

    session.scroll_to_bottom();
    assert_eq!(session.display_offset(), 0);
    assert_eq!(display_row_text(&session, 0), "row2");
}

#[test]
fn binary_ipc_frame_roundtrip_and_errors() {
    let frames = vec![
        PtyFrame::Output(b"\x1b[32mhello\x1b[0m".to_vec()),
        PtyFrame::Input(b"ls -la\r".to_vec()),
        PtyFrame::Resize {
            cols: 120,
            rows: 36,
        },
        PtyFrame::Exited { exit_code: 42 },
        PtyFrame::Shutdown,
    ];

    let mut wire = Vec::new();
    for frame in &frames {
        frame.encode(&mut wire);
    }

    // Feed 1 byte at a time to verify streaming partial-frame decoding
    let mut decoder = FrameDecoder::new();
    let mut decoded = Vec::new();
    for byte in wire {
        decoder.push(&[byte]);
        while let Some(frame) = decoder.decode().expect("valid frame") {
            decoded.push(frame);
        }
    }
    assert_eq!(decoded, frames);
    assert_eq!(decoder.buffered_len(), 0);

    // Unknown frame kind error
    let mut bad = FrameDecoder::new();
    bad.push(&[99u8, 0, 0, 0, 0]);
    assert_eq!(bad.decode(), Err(IpcError::UnknownKind(99)));

    // Payload too large error
    let mut huge = FrameDecoder::new();
    huge.push(&[1u8, 0xFF, 0xFF, 0xFF, 0x7F]);
    assert!(matches!(huge.decode(), Err(IpcError::PayloadTooLarge { .. })));

    // Invalid fixed control frame length error
    let mut invalid_resize = FrameDecoder::new();
    invalid_resize.push(&[3u8, 2, 0, 0, 0, 0, 0]);
    assert_eq!(
        invalid_resize.decode(),
        Err(IpcError::InvalidPayloadLength {
            kind: 3,
            expected: 4,
            actual: 2
        })
    );
}

#[test]
fn terminal_key_encoding_covers_navigation_fkeys_and_mods() {
    let none = TermKeyMods::default();
    let shift = TermKeyMods {
        shift: true,
        ..none
    };
    let ctrl = TermKeyMods { ctrl: true, ..none };
    let alt = TermKeyMods { alt: true, ..none };

    assert_eq!(encode_terminal_key(TerminalKey::Up, none, false), b"\x1b[A");
    assert_eq!(encode_terminal_key(TerminalKey::Up, none, true), b"\x1bOA");
    assert_eq!(
        encode_terminal_key(TerminalKey::Down, ctrl, false),
        b"\x1b[1;5B"
    );
    assert_eq!(encode_terminal_key(TerminalKey::Home, none, false), b"\x1b[H");
    assert_eq!(encode_terminal_key(TerminalKey::End, none, true), b"\x1bOF");
    assert_eq!(
        encode_terminal_key(TerminalKey::PageUp, none, false),
        b"\x1b[5~"
    );
    assert_eq!(
        encode_terminal_key(TerminalKey::PageDown, none, false),
        b"\x1b[6~"
    );
    assert_eq!(encode_terminal_key(TerminalKey::Backspace, none, false), b"\x7f");
    assert_eq!(
        encode_terminal_key(TerminalKey::Delete, none, false),
        b"\x1b[3~"
    );
    assert_eq!(encode_terminal_key(TerminalKey::Enter, none, false), b"\r");
    assert_eq!(encode_terminal_key(TerminalKey::Tab, none, false), b"\t");
    assert_eq!(encode_terminal_key(TerminalKey::Tab, shift, false), b"\x1b[Z");
    assert_eq!(encode_terminal_key(TerminalKey::Escape, none, false), b"\x1b");
    assert_eq!(encode_terminal_key(TerminalKey::F(1), none, false), b"\x1bOP");
    assert_eq!(encode_terminal_key(TerminalKey::F(5), none, false), b"\x1b[15~");
    assert_eq!(
        encode_terminal_key(TerminalKey::F(12), none, false),
        b"\x1b[24~"
    );
    assert_eq!(encode_terminal_key(TerminalKey::Char('c'), ctrl, false), b"\x03");
    assert_eq!(
        encode_terminal_key(TerminalKey::Char('x'), alt, false),
        b"\x1bx"
    );
}
