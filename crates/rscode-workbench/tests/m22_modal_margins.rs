//! M22 Wave 1C (`DRS-355`) integration tests:
//! - (a) `1px` vertical divider with `4px` clearance in floating modal `35px` header between
//!   `Open JSON` and `Dock to Editor`, plus `1px` bottom border below the header.
//! - (b) `Settings` search input spans `>= 940px` inside the `1024px` modal (`24px` margins,
//!   no inline `Import VS Code` button), TOC active pill is horizontally inset from
//!   `modal_rect.x`, single-line `Category: Title` headers, and dirty-only `[Apply]`.
//! - (c) `Keyboard Shortcuts` rows leave `>= 20px` clean `editor_bg` margin inside both
//!   `modal_rect.x + 2` and `modal_rect.x + modal_rect.w - 12` (`26px` margins, `rounded(4)`
//!   inset rows, `24px` row height).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::Snapshot;
use cpui_test::{Harness, Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_workbench::keybindings_editor::render::ROW_HEIGHT as KB_ROW_HEIGHT;
use rscode_workbench::preferences_modal::{
    PREFERENCES_MODAL_HEADER_H, preferences_modal_rect,
};
use rscode_workbench::settings_editor::RowWidgetState;
use rscode_workbench::{WorkbenchApp, WorkbenchFontKinds};
use rscode_workspace::{CommandId, Platform};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn snap_px(snap: &Snapshot, x: u32, y: u32) -> u32 {
    let cx = x.min(snap.width.saturating_sub(1));
    let cy = y.min(snap.height.saturating_sub(1));
    snap.pixels[(cy * snap.width + cx) as usize] & 0x00FF_FFFF
}

fn color_dist(a: u32, b: u32) -> i32 {
    let ar = ((a >> 16) & 0xFF) as i32;
    let ag = ((a >> 8) & 0xFF) as i32;
    let ab = (a & 0xFF) as i32;
    let br = ((b >> 16) & 0xFF) as i32;
    let bg = ((b >> 8) & 0xFF) as i32;
    let bb = (b & 0xFF) as i32;
    (ar - br).abs() + (ag - bg).abs() + (ab - bb).abs()
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-m22-w1c-{label}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn new_modern_dark_app(label: &str) -> (PathBuf, WorkbenchApp, WorkbenchFontKinds, Setup) {
    let dir = temp_dir(label);
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");

    let (setup, kinds) = make_setup(1280, 800);
    let mut app =
        WorkbenchApp::with_platform_and_settings(vec![ws], Platform::host(), Some(settings_path));
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    (dir, app, kinds, setup)
}

#[test]
fn modal_title_context_configures_the_clicked_action_without_activating_it() {
    use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;

    for settings in [true, false] {
        let (dir, app, _, setup) = new_modern_dark_app("header-context");
        let mut h = Harness::with(setup, app);
        let mut header = preferences_modal_rect(1280., 800., false);
        header.h = PREFERENCES_MODAL_HEADER_H;
        let (open, json) = if settings {
            (CommandId::OPEN_SETTINGS, "settings.switchToJSON")
        } else {
            (CommandId::OPEN_GLOBAL_KEYBINDINGS, CommandId::OPEN_KEYBINDINGS_JSON.0)
        };
        for (name, command) in [
            ("go-to-file", json),
            ("link-external", "workbench.action.moveModalEditorToMain"),
            ("screen-full", "workbench.action.toggleModalEditorMaximized"),
            ("close", "workbench.action.closeModalEditor"),
        ] {
            h.app.execute_command(open);
            h.settle();
            let icon = h.app.icon_theme().codicon_char(name).unwrap().to_string();
            let point = h.all(Role::Label).into_iter()
                .find(|e| e.name() == Some(icon.as_str()) && header.contains(e.center().0, e.center().1))
                .expect("header button").center();
            h.secondary_click_at(point);
            h.settle();
            assert!(h.find(Role::Label, "Configure Keybinding").is_some(), "{command}");
            h.key(cpui::Key::Escape);
            h.settle();
            assert!(active_menu_rect().is_none());
            assert_eq!(h.app.settings_editor.modal_open, settings);
            assert_eq!(h.app.keybindings_editor.modal_open, !settings);
            h.secondary_click_at(point);
            h.settle();
            h.click(Role::Label, "Configure Keybinding");
            h.settle();
            assert!(h.app.keybindings_editor.modal_open);
            assert_eq!(h.app.keybindings_editor.query, command);
            assert!(h.app.keybindings_editor.rows.iter().any(|r| r.command.0 == command), "{command}");
            h.key(cpui::Key::Escape);
            h.settle();
            assert!(!h.app.preferences_modal_open());
        }
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
fn modal_header_has_vertical_divider_and_bottom_border() {
    for is_settings in [true, false] {
        let label = if is_settings {
            "header-settings"
        } else {
            "header-kb"
        };
        let (dir, mut app, _kinds, setup) = new_modern_dark_app(label);
        if is_settings {
            app.execute_command(CommandId::OPEN_SETTINGS);
        } else {
            app.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
        }
        let mut h = Harness::with(setup, app);
        h.settle();

        let rect = preferences_modal_rect(1280.0, 800.0, false);
        let img = h.snapshot();
        // Dark 2026: header_bg = #191A1B, modal_border = #242526, editor_bg = #121314.
        let header_bg = snap_px(img, (rect.x + 200.0) as u32, (rect.y + 18.0) as u32);
        let editor_bg = 0x121314_u32;

        // Locate `go-to-file` (60052) icon in header bar.
        let go_to_file = char::from_u32(60052).expect("go-to-file").to_string();
        let json_icon = h
            .all(Role::Label)
            .into_iter()
            .find(|el| {
                let r = el.rect();
                el.name() == Some(go_to_file.as_str())
                    && r.y >= rect.y
                    && r.y < rect.y + PREFERENCES_MODAL_HEADER_H
                    && r.x > rect.x + rect.w * 0.5
            })
            .expect("Open JSON header icon");
        let jr = json_icon.rect();
        assert!(
            jr.y >= rect.y && jr.y < rect.y + PREFERENCES_MODAL_HEADER_H,
            "Open JSON icon must sit inside 35px modal header, got {jr:?}"
        );

        // Scan rightward from Open JSON button edge to find the 1px × 16px vertical divider.
        let scan_start = (jr.x + jr.w + 4.0).round() as u32;
        let scan_end = (scan_start + 24).min((rect.x + rect.w - 40.0) as u32);
        let mid_y = (rect.y + PREFERENCES_MODAL_HEADER_H * 0.5).round() as u32;
        let mut divider_xs = Vec::new();
        for x in scan_start..scan_end {
            let px = snap_px(img, x, mid_y);
            if color_dist(px, header_bg) > 15 {
                divider_xs.push(x);
            }
        }
        assert!(
            !divider_xs.is_empty(),
            "{label}: expected 1px vertical divider between Open JSON and Dock to Editor in x={scan_start}..{scan_end}, y={mid_y}, header_bg=#{header_bg:06X}"
        );
        let div_x = divider_xs[0];
        // Verify it is a clean 1px vertical line (at least 12px tall) with >= 3px clear gap on both sides.
        let mut tall_hits = 0_u32;
        for dy in -7_i32..=7_i32 {
            let y = (mid_y as i32 + dy) as u32;
            if color_dist(snap_px(img, div_x, y), header_bg) > 15 {
                tall_hits += 1;
            }
        }
        assert!(
            tall_hits >= 14,
            "{label}: expected ~16px tall vertical divider at x={div_x}, got {tall_hits}px"
        );
        assert!(
            color_dist(snap_px(img, div_x - 1, mid_y), header_bg) <= 4
                && color_dist(snap_px(img, div_x + 1, mid_y), header_bg) <= 4,
            "{label}: expected 1px wide vertical divider at x={div_x}"
        );
        for offset in 1_u32..=4 {
            assert!(
                color_dist(snap_px(img, div_x - offset, mid_y), header_bg) <= 4,
                "{label}: expected 4px clearance left of divider at x={}",
                div_x - offset
            );
            assert!(
                color_dist(snap_px(img, div_x + offset, mid_y), header_bg) <= 4,
                "{label}: expected 4px clearance right of divider at x={}",
                div_x + offset
            );
        }

        // Verify 1px bottom border under the 35px modal header bar.
        let border_y_start = (rect.y + PREFERENCES_MODAL_HEADER_H).round() as u32;
        let probe_x = (rect.x + rect.w * 0.5).round() as u32;
        let mut found_bottom_border = false;
        for y in border_y_start..=(border_y_start + 3) {
            let px = snap_px(img, probe_x, y);
            if color_dist(px, header_bg) > 15 && color_dist(px, editor_bg) > 15 {
                found_bottom_border = true;
                break;
            }
        }
        assert!(
            found_bottom_border,
            "{label}: expected 1px bottom border under 35px header around y={border_y_start}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn settings_modal_full_width_search_inset_toc_and_dirty_only_apply() {
    let (dir, mut app, _kinds, setup) = new_modern_dark_app("settings-layout");
    app.execute_command(CommandId::OPEN_SETTINGS);
    let mut h = Harness::with(setup, app);
    h.settle();

    let rect = preferences_modal_rect(1280.0, 800.0, false);

    // Inline `Import VS Code` button must be removed so search spans full width.
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|el| el.name() != Some("Import VS Code")),
        "inline `Import VS Code` button must not squeeze Settings search bar"
    );

    // Search input must span >= 940px inside the 1024px modal (`24px` margins).
    let search_input = h
        .all(Role::TextInput)
        .into_iter()
        .find(|el| {
            let r = el.rect();
            r.y >= rect.y && r.y < rect.y + 100.0
        })
        .expect("Settings search input");
    let sr = search_input.rect();
    assert!(
        sr.w >= 940.0,
        "expected Settings search input width >= 940px inside 1024px modal, got {sr:?}"
    );

    // Left TOC active pill (`Commonly Used`) must be horizontally inset from `modal_rect.x`.
    let commonly_used = h
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some("Commonly Used") && el.rect().x < rect.x + 200.0)
        .expect("Commonly Used TOC label");
    let toc_y = commonly_used.center().1.round() as u32;
    let img = h.snapshot();
    let editor_bg = snap_px(img, (rect.x + 4.0) as u32, (rect.y + 200.0) as u32);
    for x in ((rect.x + 2.0) as u32)..=((rect.x + 12.0) as u32) {
        let px = snap_px(img, x, toc_y);
        assert!(
            color_dist(px, editor_bg) <= 4,
            "TOC active highlight must not touch modal left edge: x={x}, y={toc_y}, px=#{px:06X}, bg=#{editor_bg:06X}"
        );
    }

    // Dirty-only `[Apply]`: zero Apply buttons when all drafts match saved values.
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|el| el.name() != Some("Apply")),
        "Settings rows must not render [Apply] when draft equals saved value"
    );

    // Make one Int row dirty and verify [Apply] appears immediately.
    let int_idx = h
        .app
        .settings_editor
        .rows
        .iter()
        .position(|r| matches!(r.widget, RowWidgetState::Int { .. }))
        .expect("at least one Int setting row");
    let original_draft = match &mut h.app.settings_editor.rows[int_idx].widget {
        RowWidgetState::Int { draft, .. } => {
            let orig = draft.clone();
            *draft = "99".to_owned();
            orig
        }
        _ => unreachable!(),
    };
    h.settle();
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|el| el.name() == Some("Apply")),
        "expected [Apply] button to appear once a scalar draft differs from saved value"
    );

    // Restoring draft hides [Apply] again.
    if let RowWidgetState::Int { draft, .. } = &mut h.app.settings_editor.rows[int_idx].widget {
        *draft = original_draft;
    }
    h.settle();
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|el| el.name() != Some("Apply")),
        "expected [Apply] button to disappear when draft matches saved value again"
    );

    // Single-line `Category: Title` header check (no stacked `Text Editor · editor.fontSize` meta line).
    // settingsTree.ts:1029 includes the separator in the category span.
    let labels = h.all(Role::Label);
    let category = labels.iter().find(|el| el.name() == Some("Editor: "))
        .expect("expected Settings row category with separator");
    let title = labels.iter().find(|el| el.name() == Some("Font Size"))
        .expect("expected Font Size setting label");
    let category_rect = category.rect();
    assert_eq!(category.center().1, title.center().1, "category and title must share a line");
    assert!(category_rect.x + category_rect.w <= title.rect().x);
    assert!(
        category_rect.h >= 10.0,
        "Settings `Category: Title` header must not collapse vertically (got h={})",
        category_rect.h
    );
    let img = h.snapshot();
    let editor_bg = 0x121314_u32;
    let y0 = category_rect.y.max(0.0) as u32;
    let y1 = (category_rect.y + category_rect.h).min(img.height as f32 - 1.0) as u32;
    let x0 = (category_rect.x - 100.0).max(0.0) as u32;
    let x1 = (category_rect.x + 160.0).min(img.width as f32 - 1.0) as u32;
    let mut ink_pixels = 0usize;
    for y in y0..=y1 {
        for x in x0..=x1 {
            if color_dist(snap_px(img, x, y), editor_bg) > 40 {
                ink_pixels += 1;
            }
        }
    }
    assert!(
        ink_pixels >= 20,
        "Settings `Category: Title` header must render visible text ink pixels (found {ink_pixels} in x={x0}..={x1}, y={y0}..={y1})"
    );
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|el| !el.name().is_some_and(|s| s.contains(" · editor."))),
        "legacy stacked `Category · editor.*` meta label must be replaced by single-line `Category: Title`"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keybindings_modal_rows_have_26px_inset_margins() {
    assert_eq!(KB_ROW_HEIGHT, 24.0, "Keyboard Shortcuts row height must be 24px");

    let (dir, mut app, _kinds, setup) = new_modern_dark_app("kb-margins");
    app.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
    let mut h = Harness::with(setup, app);
    h.settle();

    let rect = preferences_modal_rect(1280.0, 800.0, false);
    assert!(
        !h.app.keybindings_editor.rows.is_empty(),
        "expected populated keybindings rows"
    );
    let first_title = h.app.keybindings_editor.rows[0].title.clone();
    let row_el = h
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some(first_title.as_str()))
        .expect("first keybinding row label");
    let row_y = row_el.center().1.round() as u32;

    // Click row 0 so the active selection fill is rendered clearly inside the inset band.
    h.click_at((rect.x + 200.0, row_el.center().1));
    h.settle();

    let img = h.snapshot();
    let editor_bg = 0x121314_u32;

    // Left clean margin: >= 20px inside `modal_rect.x + 2`.
    let left_start = (rect.x + 2.0) as u32;
    let left_end = (rect.x + 22.0) as u32;
    for x in left_start..=left_end {
        let px = snap_px(img, x, row_y);
        assert!(
            color_dist(px, editor_bg) <= 4,
            "expected clean editor_bg left margin at x={x}, y={row_y}, got #{px:06X} (bg=#{editor_bg:06X})"
        );
    }

    // Right clean margin: >= 20px inside `modal_rect.x + modal_rect.w - 12`.
    let right_end = (rect.x + rect.w - 12.0) as u32;
    let right_start = (rect.x + rect.w - 22.0) as u32;
    for x in right_start..=right_end {
        let px = snap_px(img, x, row_y);
        assert!(
            color_dist(px, editor_bg) <= 4,
            "expected clean editor_bg right margin at x={x}, y={row_y}, got #{px:06X} (bg=#{editor_bg:06X})"
        );
    }

    // Inside the 26px inset band, selected row highlight MUST be visible.
    let mut found_highlight = false;
    for x in ((rect.x + 28.0) as u32)..=((rect.x + 48.0) as u32) {
        if color_dist(snap_px(img, x, row_y), editor_bg) > 12 {
            found_highlight = true;
            break;
        }
    }
    assert!(
        found_highlight,
        "expected rounded inset selection highlight inside 26px margins at y={row_y}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn modal_tracks_container_width_and_space_below_the_title_bar() {
    for (w, h, maximized, expected) in [
        (1280., 800., false, [128., 94., 1024., 612.]),
        (1024., 768., false, [102.4, 90.8, 819.2, 586.4]),
        (2000., 1400., false, [300., 250., 1400., 900.]),
        (1024., 768., true, [8., 35., 1008., 698.]),
    ] {
        let r = preferences_modal_rect(w, h, maximized);
        for (actual, want) in [r.x, r.y, r.w, r.h].into_iter().zip(expected) {
            assert!((actual - want).abs() < 0.01, "{r:?} expected {expected:?}");
        }
    }
}

#[test]
fn modal_json_close_cancel_and_save_keep_the_main_split_intact() {
    use rscode_workbench::DirtyGroupCloseAction::SaveAllAndClose;

    let (dir, mut app, _, setup) = new_modern_dark_app("json-close");
    let main = app.open_memory_buffer("main.txt".into(), "unchanged", false);
    app.execute_command(CommandId::SPLIT_EDITOR);
    let mut h = Harness::with(setup, app);
    h.settle();
    let grid = h.app.snapshot_session();
    let active = h.app.editor_groups.active_group_id;
    assert_eq!(h.app.editor_groups.leaf_count(), 2);

    h.app.execute_command(CommandId::OPEN_KEYBINDINGS_JSON);
    h.settle();
    let file = dir.join("user/keybindings.json");
    let original = fs::read_to_string(&file).unwrap();
    let json = h.app.active_buffer_id().unwrap();
    assert_ne!(json, main);
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    h.type_text("/* draft */");
    h.settle();
    let draft = format!("/* draft */{original}");
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft.clone(), true)));
    assert_eq!(h.app.snapshot_session().editor_groups, grid.editor_groups);
    assert_eq!(h.app.editor_groups.active_group_id, active);

    h.key(cpui::Key::Escape);
    h.settle();
    assert_eq!(h.app.pending_close_group.as_ref().unwrap().dirty_titles, ["keybindings.json"]);
    h.type_text("must not be inserted");
    h.shortcut(cpui::Shortcut::command('s'));
    h.settle();
    assert!(!cpui::App::close_requested(&mut h.app, cpui::Window::MAIN));
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft.clone(), true)));
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(h.app.pending_close_group.is_none());
    assert!(h.app.preferences_modal_open());
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft.clone(), true)));
    assert_eq!(fs::read_to_string(&file).unwrap(), original);

    h.shortcut(cpui::Shortcut::command('w'));
    h.settle();
    assert!(h.app.pending_close_group.is_some());
    // Replacing the destination with a directory makes atomic save fail even as root.
    let backup = dir.join("user/original.json");
    fs::rename(&file, &backup).unwrap();
    fs::create_dir(&file).unwrap();
    h.app.resolve_pending_group_close(SaveAllAndClose);
    assert!(h.app.pending_close_group.is_some());
    assert_eq!(h.app.active_buffer_id(), Some(json));
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft.clone(), true)));

    fs::remove_dir(&file).unwrap();
    fs::rename(backup, &file).unwrap();
    h.app.resolve_pending_group_close(SaveAllAndClose);
    assert_eq!(fs::read_to_string(file).unwrap(), draft);
    assert!(h.app.pending_close_group.is_none());
    assert!(!h.app.preferences_modal_open());
    assert_eq!(h.app.active_buffer_id(), Some(main));
    assert_eq!(h.app.editor_groups.active_group_id, active);
    assert_eq!(h.app.snapshot_session().editor_groups, grid.editor_groups);
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn modal_json_dock_and_close_preserve_a_shared_dirty_buffer() {

    let (dir, mut app, _, setup) = new_modern_dark_app("json-dock");
    let main = app.open_memory_buffer("main.txt".into(), "main", false);
    let file = dir.join("user/settings.json");
    let original = fs::read_to_string(&file).unwrap();
    let grid = app.editor_groups.root.clone();
    app.execute_command(CommandId::OPEN_SETTINGS_JSON);
    let mut h = Harness::with(setup, app);
    h.settle();
    let json = h.app.active_buffer_id().unwrap();
    h.type_text("/* draft */");
    h.settle();
    let draft = format!("/* draft */{original}");
    assert_eq!(h.app.editor_groups.root, grid);
    let icon = h.app.icon_theme().codicon_char("link-external").unwrap().to_string();
    let mut header = preferences_modal_rect(1280., 800., false);
    header.h = PREFERENCES_MODAL_HEADER_H;
    let dock = h.all(Role::Label).into_iter()
        .find(|el| el.name() == Some(icon.as_str()) && header.contains(el.center().0, el.center().1))
        .expect("Dock to Editor").center();
    h.click_at(dock);
    h.settle();
    assert!(!h.app.preferences_modal_open());
    assert_eq!(h.app.active_buffer_id(), Some(json));
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft.clone(), true)));
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 2);

    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.app.execute_command(CommandId::OPEN_SETTINGS_JSON);
    h.settle();
    assert!(h.app.preferences_modal_open() && !h.app.settings_editor.modal_open);
    assert_eq!(h.app.active_buffer_id(), Some(json));
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(h.app.pending_close_group.is_none());
    assert!(h.app.settings_editor.modal_open);
    h.key(cpui::Key::Escape);
    h.settle();
    assert_eq!(h.app.buffer_text_and_dirty(json), Some((draft, true)));
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(h.app.pending_close_group.as_ref().unwrap().dirty_titles, ["settings.json"]);
    h.app.resolve_pending_group_close(rscode_workbench::DirtyGroupCloseAction::DontSave);
    assert_eq!(h.app.active_buffer_id(), Some(main));
    assert_eq!(h.app.editor_groups.root, grid);
    assert_eq!(fs::read_to_string(file).unwrap(), original);
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}
