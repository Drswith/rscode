//! Integration verification for DRS-311 (`M10 [V2.1]`):
//! (a) Empty-window split -> pure mouse clicks on header `Close Group` and center watermark `Close Group`
//! (b) Deleting the only open file in a split group auto-collapses the empty split (`prune_empty_groups`)
//! (c) Dirty-group `Cmd/Ctrl+K W` opens `Save All & Close` / `Don't Save` / `Cancel` modal (all 3 branches)
//! (d) Group commands (`CLOSE_OTHER_EDITORS`, `CLOSE_SAVED_EDITORS`, `CLOSE_EDITORS_TO_THE_RIGHT`,
//!     `JOIN_ALL_GROUPS`, `MOVE_EDITOR_LEFT_GROUP`, `MOVE_EDITOR_RIGHT_GROUP`, `SPLIT_EDITOR_DOWN`)
//! (e) 2 Hz virtual cursor blink clock (`500 ms` toggle, typing solid-hold, blur pause, terminal
//!     default-solid vs enabled 2 Hz, and zero heap allocations on blink flip).

#![allow(unsafe_code)] // Counting global allocator verifying zero-alloc blink flips.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cpui::Shortcut;
use cpui_test::{Harness, Role, Setup};
use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_workbench::{EditorGroups, EditorTab, SplitAxis, TabKind, WorkbenchApp};
use rscode_workspace::CommandId;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: forwards to `System`, counting allocations only on the current thread when enabled.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING.with(|on| {
            if on.get() {
                ALLOCATIONS.with(|n| n.set(n.get() + 1));
                on.set(false);
                if std::env::var_os("CPUI_ALLOC_TRACE").is_some() {
                    let bt = std::backtrace::Backtrace::force_capture().to_string();
                    let ours: Vec<&str> = bt
                        .lines()
                        .filter(|l| {
                            l.contains("rscode") || l.contains("cpui") || l.contains("m10")
                        })
                        .take(10)
                        .collect();
                    eprintln!("ALLOC\n{}\n---", ours.join("\n"));
                }
                on.set(true);
            }
        });
        // SAFETY: caller upholds `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System` with `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNTING.with(|on| {
            if on.get() {
                ALLOCATIONS.with(|n| n.set(n.get() + 1));
            }
        });
        // SAFETY: caller upholds `GlobalAlloc::realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m10-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_tab(id: u64, name: &str, dirty: bool) -> EditorTab {
    EditorTab {
        id,
        title: name.to_owned(),
        rel_path: PathBuf::from(name),
        language: LanguageId::Rust,
        kind: TabKind::Text,
        is_preview: false,
        is_sticky: false,
        is_dirty: dirty,
        cursor_line: 1,
        cursor_col: 1,
        line_ending: LineEnding::Lf,
        breadcrumbs: vec![name.to_owned()],
    }
}

fn wait_for_workspace_files(app: &mut WorkbenchApp, needle: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app.poll_background_updates();
        if let Some(idx) = &app.workspace_index
            && idx
                .fuzzy_match_files(needle, 10)
                .iter()
                .any(|c| c.rel_path.ends_with(needle))
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for workspace file {needle}");
}

#[test]
fn empty_window_split_closes_via_header_and_watermark_clicks() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    // Clear all tabs so we start in an empty window.
    let single_id = app.editor_groups.active_group_id;
    app.force_close_editor_group(single_id);
    assert_eq!(app.editor_groups.leaf_count(), 1);
    assert!(app.editor_groups.active_group().unwrap().tabs.is_empty());

    let mut harness = Harness::with(setup, app);
    // No `Close Group` button in single-group watermark.
    assert!(harness.find(Role::Label, "Close Group").is_none());
    assert!(harness.app.group_more_button_rect_for_test(single_id).is_none());

    // Split empty window -> 2 empty groups.
    harness.shortcut(Shortcut::command('\\'));
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    harness.frame();

    // (1) Close via center empty-watermark `Close Group` button click (both empty groups show one).
    let close_buttons: Vec<_> = harness
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("Close Group"))
        .collect();
    assert_eq!(
        close_buttons.len(),
        2,
        "each empty split group watermark must render a Close Group button"
    );
    let b = close_buttons[0].node.bounds().expect("button bounds");
    harness.click_at((((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32));
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);

    // Split again and (2) close via top-right tab bar header `Close Group` (`close` codicon) click.
    harness.shortcut(Shortcut::command('\\'));
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    harness.frame();
    let active_id = harness.app.editor_groups.active_group_id;
    let header_close_rect = harness
        .app
        .group_close_button_rect_for_test(active_id)
        .expect("split header must expose Close Group button rect");
    harness.click_at((
        header_close_rect.x + header_close_rect.w * 0.5,
        header_close_rect.y + header_close_rect.h * 0.5,
    ));
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
}

#[test]
fn close_active_editor_prunes_single_tab_split_and_keeps_original_buffer() {
    let mut app = WorkbenchApp::new(Vec::new());
    let original = app.active_buffer_id().expect("initial editor");
    let group = app.editor_groups.active_group_id;
    app.execute_command(CommandId::SPLIT_EDITOR);
    assert_eq!(app.editor_groups.leaf_count(), 2);
    assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 1);
    app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(app.editor_groups.leaf_count(), 1);
    assert_eq!(app.editor_groups.active_group_id, group);
    assert_eq!(app.active_buffer_id(), Some(original));
}

#[test]
fn deleting_only_open_file_in_split_auto_collapses_empty_group() {
    let dir = make_temp_dir("auto-prune");
    fs::write(dir.join("a.rs"), "fn a() {}\n").expect("write a.rs");
    fs::write(dir.join("b.rs"), "fn b() {}\n").expect("write b.rs");

    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    wait_for_workspace_files(&mut app, "b.rs");
    assert!(app.open_file(Path::new("a.rs"), false));
    assert!(app.open_file(Path::new("b.rs"), false));

    // Split right: group 2 gets `b.rs` only; close `b.rs` from group 1 so `b.rs` lives only in group 2.
    app.execute_command(CommandId::SPLIT_EDITOR);
    assert_eq!(app.editor_groups.leaf_count(), 2);
    let ids = app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    let g1 = ids[0];
    let g2 = ids[1];
    app.editor_groups.close_tab_in_group_with_policy(g1, 1, true);
    assert_eq!(app.editor_groups.root.find_group(g1).unwrap().tabs.len(), 1);
    assert_eq!(app.editor_groups.root.find_group(g2).unwrap().tabs.len(), 1);

    // Deleting `b.rs` removes its tab from group 2 and MUST auto-collapse group 2 back to 1 leaf.
    app.close_tabs_for_path(Path::new("b.rs"));
    assert_eq!(app.editor_groups.leaf_count(), 1);
    assert_eq!(app.editor_groups.active_group_id, g1);

    // Also verify `close_empty_groups = false` preserves empty leaves.
    let mut groups = EditorGroups::new(vec![make_tab(1, "x.rs", false)]);
    let g_right = groups.split_active(SplitAxis::Horizontal);
    groups.root.find_group_mut(g_right).unwrap().tabs.clear();
    assert!(!groups.prune_empty_groups(false));
    assert_eq!(groups.leaf_count(), 2);
    assert!(groups.prune_empty_groups(true));
    assert_eq!(groups.leaf_count(), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dirty_group_close_chord_modal_covers_cancel_dont_save_and_save_all() {
    let dir = make_temp_dir("dirty-modal");
    let file_path = dir.join("note.rs");
    fs::write(&file_path, "fn main() {}\n").expect("write note.rs");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    wait_for_workspace_files(&mut app, "note.rs");
    // Confirm a unique dirty working copy. A sibling that keeps it open needs no prompt.
    app.open_memory_buffer("left.txt".into(), "", false);
    app.execute_command(CommandId::SPLIT_EDITOR);
    assert!(app.open_file(Path::new("note.rs"), false));
    assert_eq!(app.editor_groups.leaf_count(), 2);

    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.type_text("// edit");
    assert!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .is_dirty
    );

    // Chord `Cmd/Ctrl+K`, then `W` opens confirmation modal instead of discarding.
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('w'));
    harness.frame();
    assert!(harness.app.pending_close_group.is_some());
    assert!(harness.find(Role::Label, "Cancel").is_some());
    assert!(harness.find(Role::Label, "Don't Save").is_some());
    assert!(harness.find(Role::Label, "Save All & Close").is_some());

    // The visible editor still provides a cursor, but the confirmation owns input.
    let r = harness.app.active_tab_view().unwrap().last_rect;
    let before = harness.app.active_buffer_entry().unwrap().buffer.text();
    let selection = harness.app.active_buffer_entry().unwrap().buffer.selections().clone();
    let body = (r.x + r.w * 0.6, r.y + 16.);
    assert_eq!(harness.move_to(body).cursor, cpui::CursorIcon::Text);
    assert_eq!(harness.move_to((r.x + 2., body.1)).cursor, cpui::CursorIcon::Pointer);
    assert_eq!(harness.move_to((r.x + 28., body.1)).cursor, cpui::CursorIcon::Default);
    harness.scroll_at(body, 40., 40.);
    assert_eq!(harness.app.active_tab_view().unwrap().scroll_x, 0.);
    harness.secondary_click_at(body);
    assert!(rscode_workbench::vsc_ui::floating_menu::active_menu_rect().is_none());
    harness.click_at(body);
    assert_eq!(harness.app.active_buffer_entry().unwrap().buffer.selections(), &selection);
    harness.type_text("must not edit");
    harness.shortcut(Shortcut::command('s'));
    harness.settle();
    assert!(harness.app.pending_close_group.is_some());
    assert_eq!(harness.app.active_buffer_entry().unwrap().buffer.text(), before);
    assert_eq!(fs::read_to_string(&file_path).unwrap(), "fn main() {}\n");

    // Branch 1: Cancel keeps split & dirty tab intact.
    harness.click(Role::Label, "Cancel");
    assert!(harness.app.pending_close_group.is_none());
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    assert!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .is_dirty
    );

    // Branch 2: Don't Save closes split without modifying disk.
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('w'));
    harness.frame();
    harness.click(Role::Label, "Don't Save");
    assert!(harness.app.pending_close_group.is_none());
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    assert_eq!(fs::read_to_string(&file_path).unwrap(), "fn main() {}\n");

    // Branch 3: Save All & Close writes changes to disk and closes the split group.
    harness.app.execute_command(CommandId::SPLIT_EDITOR);
    assert!(harness.app.open_file(Path::new("note.rs"), false));
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    harness.frame();
    harness.type_text("// saved\n");
    assert!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .is_dirty
    );
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('w'));
    harness.frame();
    harness.click(Role::Label, "Save All & Close");
    assert!(harness.app.pending_close_group.is_none());
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    let saved = fs::read_to_string(&file_path).unwrap();
    assert!(saved.contains("// saved"), "expected saved edit, got: {saved}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn group_management_commands_and_k_u_chord() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.editor_groups = EditorGroups::new(vec![
        make_tab(1, "a.rs", false),
        make_tab(2, "b.rs", true),
        make_tab(3, "c.rs", false),
        make_tab(4, "d.rs", false),
    ]);
    app.editor_groups.active_group_mut().unwrap().active_tab = 1; // b.rs (dirty)

    // CLOSE_EDITORS_TO_THE_RIGHT keeps a.rs and b.rs.
    app.execute_command(CommandId::CLOSE_EDITORS_TO_THE_RIGHT);
    let titles: Vec<_> = app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(titles, vec!["a.rs", "b.rs"]);

    // CLOSE_SAVED_EDITORS keeps only dirty b.rs.
    app.execute_command(CommandId::CLOSE_SAVED_EDITORS);
    let titles: Vec<_> = app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(titles, vec!["b.rs"]);

    // Add tabs and test CLOSE_OTHER_EDITORS.
    app.editor_groups
        .active_group_mut()
        .unwrap()
        .tabs
        .push(make_tab(5, "e.rs", false));
    app.editor_groups
        .active_group_mut()
        .unwrap()
        .tabs
        .push(make_tab(6, "f.rs", false));
    app.editor_groups.active_group_mut().unwrap().active_tab = 1; // e.rs
    app.execute_command(CommandId::CLOSE_OTHER_EDITORS);
    assert_eq!(app.pending_close_group.as_ref().unwrap().dirty_titles, ["b.rs"]);
    app.resolve_pending_group_close(rscode_workbench::DirtyGroupCloseAction::Cancel);
    assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 3);
    app.execute_command(CommandId::CLOSE_OTHER_EDITORS);
    app.resolve_pending_group_close(rscode_workbench::DirtyGroupCloseAction::DontSave);
    assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 1);
    assert_eq!(
        app.editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .title,
        "e.rs"
    );

    // SPLIT_EDITOR_DOWN creates a vertical split.
    app.execute_command(CommandId::SPLIT_EDITOR_DOWN);
    assert_eq!(app.editor_groups.leaf_count(), 2);

    // MOVE_EDITOR_LEFT_GROUP moves e.rs into left group (and collapses empty right group).
    app.execute_command(CommandId::MOVE_EDITOR_LEFT_GROUP);
    assert_eq!(app.editor_groups.leaf_count(), 1);

    // Add second tab, MOVE_EDITOR_RIGHT_GROUP splits right with that tab.
    app.editor_groups
        .active_group_mut()
        .unwrap()
        .tabs
        .push(make_tab(7, "g.rs", false));
    app.editor_groups.active_group_mut().unwrap().active_tab = 1;
    app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(app.editor_groups.leaf_count(), 2);

    // JOIN_ALL_GROUPS collapses back into 1 group with both tabs deduplicated.
    app.execute_command(CommandId::JOIN_ALL_GROUPS);
    assert_eq!(app.editor_groups.leaf_count(), 1);
    assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 2);
}

#[test]
fn virtual_cursor_blink_2hz_solid_hold_blur_terminal_and_zero_alloc() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    assert!(app.editor_cursor_blinking(), "editor blinking defaults on");
    assert!(
        !app.terminal_cursor_blinking(),
        "terminal blinking defaults off"
    );
    assert!(app.editor_cursor_blink_visible());
    assert!(app.terminal_cursor_blink_visible());

    app.enable_virtual_cursor_blink_for_test();
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();

    // 499 ms does not toggle yet; +1 ms flips off at exact 500 ms (2 Hz).
    assert!(!harness.app.advance_cursor_blink(Duration::from_millis(499)));
    assert!(harness.app.editor_cursor_blink_visible());
    assert!(harness.app.advance_cursor_blink(Duration::from_millis(1)));
    assert!(!harness.app.editor_cursor_blink_visible());

    // Measure zero allocations across blink flip frames.
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    harness.frame();
    assert!(harness.app.advance_cursor_blink(Duration::from_millis(500)));
    assert!(harness.app.editor_cursor_blink_visible());
    harness.frame();
    COUNTING.with(|on| on.set(false));
    let allocs = ALLOCATIONS.with(Cell::get);
    assert_eq!(allocs, 0, "cursor blink flip frames must allocate 0 bytes");

    // Typing resets 500 ms Solid Hold.
    assert!(!harness.app.advance_cursor_blink(Duration::from_millis(400)));
    harness.type_text("x");
    harness.frame();
    assert!(harness.app.editor_cursor_blink_visible());
    assert!(!harness.app.advance_cursor_blink(Duration::from_millis(400)));
    assert!(harness.app.editor_cursor_blink_visible());
    assert!(harness.app.advance_cursor_blink(Duration::from_millis(100)));
    assert!(!harness.app.editor_cursor_blink_visible());

    // Blur pauses toggling and stops repainting.
    harness.app.set_window_active_for_test(false);
    harness.frame();
    assert!(harness.app.editor_cursor_blink_visible());
    assert!(!harness.app.advance_cursor_blink(Duration::from_millis(500)));
    assert!(harness.app.editor_cursor_blink_visible());
    assert!(!harness.frame().repaint);

    // Terminal defaults solid; enabling blinking makes it toggle at 2 Hz.
    harness.app.set_window_active_for_test(true);
    harness.shortcut(Shortcut::new('`').ctrl()); // focus terminal
    harness.frame();
    assert!(harness.app.terminal_focused);
    assert!(!harness.app.advance_cursor_blink(Duration::from_millis(500)));
    assert!(harness.app.terminal_cursor_blink_visible());

    harness.app.set_terminal_cursor_blinking(true);
    harness.frame();
    assert!(harness.app.advance_cursor_blink(Duration::from_millis(500)));
    assert!(!harness.app.terminal_cursor_blink_visible());
    assert!(harness.app.advance_cursor_blink(Duration::from_millis(500)));
    assert!(harness.app.terminal_cursor_blink_visible());
}
