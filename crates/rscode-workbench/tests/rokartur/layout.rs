use super::support::{center, desktop, icon, label, sample, shortcut, workspace};
use rscode_workbench::{ActivityView, PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};

#[test]
fn the_source_control_run_and_debug_and_extensions_items_open_their_views() {
    let (_ws, mut h) = workspace();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    h.settle();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    for (glyph, view) in [
        ("source-control", ActivityView::SourceControl),
        ("debug-alt", ActivityView::Debug),
        ("extensions", ActivityView::Extensions),
        ("search", ActivityView::Search),
        ("files", ActivityView::Explorer),
    ] {
        h.click_at(center(label(&h, bar, &icon(glyph))));
        h.settle();
        assert!(h.app.last_layout.side_bar_rect.is_some());
        assert_eq!(h.app.activity_view, view);
    }
}

#[test]
fn a_window_resize_goes_to_the_editor_first() {
    let mut h = sample();
    shortcut(&mut h, "cmd-j");
    let before = h.app.last_layout;
    h.resize(1124., 868.);
    h.settle();
    let after = h.app.last_layout;
    assert_eq!(after.editor_rect.w - before.editor_rect.w, 100.);
    assert_eq!(after.editor_rect.h - before.editor_rect.h, 100.);
    assert_eq!(after.panel_rect.unwrap().h, before.panel_rect.unwrap().h);
    assert_eq!(
        after.side_bar_rect.unwrap().w,
        before.side_bar_rect.unwrap().w
    );
}

#[test]
fn toggling_side_bar_and_panel_returns_the_space_to_the_editor() {
    for (platform, key) in [(Platform::MacOs, "cmd"), (Platform::WindowsLinux, "ctrl")] {
        let mut h = desktop(WorkbenchApp::with_platform(vec![], platform));
        let before = h.app.last_layout;
        let bar = before.side_bar_rect.unwrap();
        shortcut(&mut h, &format!("{key}-b"));
        assert!(h.app.last_layout.side_bar_rect.is_none());
        assert!(h.app.last_layout.editor_rect.w >= before.editor_rect.w + bar.w);
        shortcut(&mut h, &format!("{key}-b"));
        assert_eq!(h.app.last_layout.side_bar_rect, Some(bar));
        assert_eq!(h.app.last_layout.editor_rect, before.editor_rect);
        shortcut(&mut h, &format!("{key}-j"));
        let panel = h.app.last_layout.panel_rect.unwrap();
        let editor = h.app.last_layout.editor_rect;
        assert!(editor.h > 0. && panel.h > 0. && panel.y >= editor.bottom());
        assert!(editor.h + panel.h <= before.editor_rect.h);
        shortcut(&mut h, &format!("{key}-j"));
        assert!(h.app.last_layout.panel_rect.is_none());
        assert_eq!(h.app.last_layout.editor_rect, before.editor_rect);
    }
}

#[test]
fn zen_mode_restores_only_the_parts_it_hid() {
    for hidden in [false, true] {
        let mut h = sample();
        if hidden {
            shortcut(&mut h, "cmd-b");
        }
        let before = h.app.last_layout;
        for zen in [true, false] {
            shortcut(&mut h, "cmd-k");
            shortcut(&mut h, "z");
            assert_eq!(h.app.zen_mode, zen);
            let layout = h.app.last_layout;
            assert_eq!(layout.side_bar_rect.is_some(), !zen && !hidden);
            assert_eq!(layout.activity_bar_rect.is_some(), !zen);
            assert_eq!(layout.status_bar_rect.is_some(), !zen);
        }
        assert_eq!(h.app.last_layout.editor_rect, before.editor_rect);
    }
}

#[test]
fn toggle_output_opens_and_closes_the_view() {
    let mut h = sample();
    let before = h.app.active_buffer_id();
    for visible in [true, false, true] {
        h.app.execute_command(CommandId::TOGGLE_OUTPUT);
        h.settle();
        assert_eq!(h.app.last_layout.panel_rect.is_some(), visible);
        assert_eq!(h.app.active_buffer_id(), before);
        if visible {
            assert_eq!(h.app.panel_tab, PanelTab::Output);
            label(&h, h.app.last_layout.panel_rect.unwrap(), "Output");
        }
    }
}
