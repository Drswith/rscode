use super::{Desktop, arguments, barrier, isolated, prepare, start, support::caret, wait_for};
use rscode_workspace::CommandId;
use serde_json::json;
use std::{path::Path, time::Duration};

const SOURCE: &str = "function f(a) {\n  let b = a + 1;\n  return b;\n}\n";
fn paused(root: &Path, pair: bool) -> Desktop {
    let mut values = vec![json!({"name":"a","value":"1","variablesReference":0})];
    if pair {
        values.push(json!({"name":"b","value":"2","variablesReference":0}));
    }
    let mut h = prepare(
        root,
        SOURCE,
        &json!({
            "frame":{"id":9,"line":3,"column":4},
            "scopes":[{"name":"Local","variablesReference":4,"expensive":false}],
            "variables":{"4":values}
        }),
    );
    h.app.set_editor_cursor_blinking(false);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"debug.inlineValues":"on","editor.minimap.enabled":false}"#),
            None,
        )
        .unwrap();
    start(&mut h);
    wait_for(&mut h, |a| {
        a.debug_state().variables_by_ref.contains_key(&4)
    });
    assert_eq!(arguments(root, "scopes")[0]["frameId"], 9);
    assert_eq!(arguments(root, "variables")[0]["variablesReference"], 4);
    let actual = &h.app.debug_state().variables_by_ref[&4];
    assert_eq!(actual.len(), values.len());
    for (v, expected) in actual.iter().zip(&values) {
        assert_eq!(v.name, expected["name"]);
        assert_eq!(v.value, expected["value"]);
    }
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), SOURCE);
    h
}

fn end(h: &mut Desktop, row: usize) -> cpui::Rect {
    let len = SOURCE.lines().nth(row).unwrap().len();
    h.app
        .goto_line_in_active_tab(row as u32 + 1, Some(len as u32 + 1));
    h.frame();
    h.settle();
    let r = caret(h);
    assert!(
        h.app
            .active_tab_view()
            .unwrap()
            .last_rect
            .contains(r.x, r.y)
    );
    r
}

// Compare within each scanline to ignore whole-row background highlights.
// Require both positive ink over the original source and an empty control
// after the closing brace. The test does not infer text from its pixel count.
fn painted(h: &mut Desktop, row: usize) -> bool {
    let r = end(h, row);
    let img = h.snapshot();
    let ink = |start: f32, width: usize| {
        let left = start.round() as usize;
        (r.y.round() as usize..r.bottom().round() as usize)
            .filter(|&y| {
                let offset = y * img.width as usize + left;
                let slice = &img.pixels[offset..offset + width];
                slice.windows(2).any(|pair| pair[0] != pair[1])
            })
            .count()
            >= 4
    };
    assert!(ink(r.x - 12., 11), "no visible source before row {row} end");
    ink(r.x + 5., 102)
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_inline_values_after_locals_and_continue() {
    isolated(|root| {
        let mut h = paused(root, true);
        let before = [0, 1, 2, 3].map(|line| painted(&mut h, line));
        assert!(!before[3]);
        h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
        barrier(&mut h);
        assert_eq!(arguments(root, "continue")[0]["threadId"], 1);
        h.advance(Duration::from_millis(110));
        let after = [0, 1, 2].map(|line| painted(&mut h, line));
        assert!(
            before == [true, true, true, false] && after == [false; 3],
            "[RK-8230] no three inline values on the source rows naming a and b followed by removal on continue"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_inline_hover_shows_the_two_locals() {
    isolated(|root| {
        let mut h = paused(root, true);
        let r = end(&mut h, 1);
        h.move_to((r.x + 8., r.y + r.h / 2.));
        h.advance(Duration::from_secs(2));
        h.settle();
        barrier(&mut h);
        let hover = h.app.hover_card();
        assert!(
            hover.open
                && hover.blocks.iter().any(|part| matches!(part,
            rscode_lsp::PureCpuHoverBlock::CodeFence{lines,..} if lines==&["b = 2,","a = 1"])),
            "[RK-8231] hovering the second line end did not show a code block with b = 2 followed by a = 1"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_move_editor_clears_its_inline_values() {
    isolated(|root| {
        let mut h = paused(root, false);
        h.app
            .open_memory_buffer("other.txt".into(), "unrelated", false);
        assert!(h.app.open_file(Path::new("a.js"), false));
        h.settle();
        let before = painted(&mut h, 0);
        let old = h.app.editor_groups.active_group_id;
        let id = h.app.active_buffer_id().unwrap();
        h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
        h.advance(Duration::from_millis(110));
        h.settle();
        assert_ne!(h.app.editor_groups.active_group_id, old);
        assert_eq!(h.app.active_buffer_id(), Some(id));
        let after = painted(&mut h, 0);
        assert!(
            before && !after,
            "[RK-8232] the paused inline value should be present before moving the file and absent after"
        );
    });
}
