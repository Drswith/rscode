//! Input paths across list decorations, rows and hover-only actions.
#[path = "support/merge_repo.rs"]
mod merge_repo;

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::{
    WorkbenchApp, begin_explorer_geom_capture, begin_scm_graph_geom_capture,
    take_explorer_geom_capture, take_scm_graph_geom_capture,
    vsc_ui::{active_tooltip_id, floating_menu::active_menu_rect},
};
use rscode_workspace::Platform;
use std::time::{Duration, Instant};

#[test]
fn file_icon_and_history_row_delegate_only_decorative_hits() {
    let ws = std::env::temp_dir().join(format!(
        "rscode-sidebar-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&ws).unwrap();
    merge_repo::build_branch_merge_repo(&ws);
    std::fs::create_dir_all(ws.join("pkg/middle/leaf")).unwrap();
    std::fs::write(ws.join("pkg/middle/leaf/sub.rs"), "").unwrap();
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_options(
        vec![ws.clone(), ws.join("main.rs")],
        Platform::MacOs,
        None,
        None,
        false,
    );
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    let deadline = Instant::now() + Duration::from_secs(8);
    let icon = loop {
        begin_explorer_geom_capture();
        h.frame();
        if let Some(r) = take_explorer_geom_capture()
            .iter()
            .find(|r| r.name == "README.md")
        {
            let slot = r.slot_rect;
            break (slot.x + slot.w / 2., slot.y + slot.h / 2.);
        }
        assert!(Instant::now() < deadline, "missing workspace file");
        std::thread::sleep(Duration::from_millis(20));
    };
    h.click_at(icon);
    h.settle();
    assert!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .tabs
            .iter()
            .any(|t| t.title == "README.md")
    );
    h.secondary_click_at(icon);
    h.settle();
    assert!(active_menu_rect().is_some());
    h.key(Key::Escape);
    h.settle();

    let segment = h.find(Role::Label, "middle").unwrap().center();
    h.secondary_click_at(segment);
    h.settle();
    let new_file = h
        .all(Role::Label)
        .into_iter()
        .find(|node| node.name().is_some_and(|name| name.starts_with("New File")))
        .expect("middle segment context menu")
        .center();
    h.move_to(new_file);
    h.settle();
    h.click_at(new_file);
    h.settle();
    assert_eq!(
        h.app.explorer_inline.as_ref().unwrap().base_dir,
        std::path::Path::new("pkg/middle")
    );
    h.key(Key::Escape);
    h.settle();
    h.shortcut(Shortcut::parse("ctrl-shift-g").unwrap());
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        begin_scm_graph_geom_capture();
        h.frame();
        if take_scm_graph_geom_capture().commit_rows.len() > 1 {
            break;
        }
        assert!(Instant::now() < deadline, "missing history rows");
        std::thread::sleep(Duration::from_millis(20));
    }
    h.settle();
    begin_scm_graph_geom_capture();
    h.frame();
    let graph = take_scm_graph_geom_capture();
    let row = graph.commit_rows[1];
    let refresh = graph
        .toolbar_buttons
        .iter()
        .find(|(name, _)| name == "refresh")
        .unwrap()
        .1;
    h.secondary_click_at((refresh.x + refresh.w / 2., refresh.y + refresh.h / 2.));
    h.settle();
    assert!(
        h.find(Role::Label, "History Item Reference Picker")
            .is_some()
    );
    assert!(h.find(Role::Label, "Fetch From All Remotes").is_some());
    h.key(Key::Escape);
    h.settle();
    let input = h.app.scm_view().commit_input_rect.unwrap();
    let commit = h.find(Role::Label, "Commit").unwrap().center();
    h.click_at((input.x + input.w - 12., commit.1));
    h.settle();
    assert!(h.find(Role::Label, "Commit Staged").is_some());
    assert!(h.find(Role::Label, "Commit (Amend)").is_some());
    h.key(Key::Escape);
    h.settle();
    let center = (row.x + row.w / 2., row.y + row.h / 2.);
    let glyph = VsCodeIconTheme::builtin()
        .codicon_char("diff-multiple")
        .unwrap()
        .to_string();
    let action = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label)
            .iter()
            .find(|e| e.name() == Some(glyph.as_str()) && row.contains(e.center().0, e.center().1))
            .map(|e| e.center())
    };
    assert!(action(&h).is_none());
    h.move_to(center);
    h.frame();
    h.advance(Duration::from_millis(1700));
    h.frame();
    let tooltip = active_tooltip_id().expect("history hover");
    let author = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("rscode-t3") && e.rect().x > row.x + row.w)
        .expect("history card contains the author outside the list")
        .rect();
    let image = h.snapshot();
    assert!(
        (author.y as u32..author.bottom() as u32).any(|y| {
            (author.x as u32..(author.x + author.w) as u32)
                .any(|x| image.pixels[(y * image.width + x) as usize] & 0xff > 120)
        }),
        "history hover clipped its author at {author:?}"
    );
    let button = action(&h).expect("inline history action");
    // padding.css:318 and scm.css:409 give a 4px inset and 20px action.
    assert!((row.x + row.w - button.0 - 14.).abs() <= 1.);
    h.move_to((button.0 - 11., button.1));
    h.advance(Duration::from_millis(1700));
    assert_eq!(active_tooltip_id(), Some(tooltip));
    h.move_to(button);
    h.frame();
    h.advance(Duration::from_millis(1700));
    h.frame();
    assert_ne!(tooltip, active_tooltip_id().expect("action tooltip"));
    // The last inline action must remain reachable even after it moves to More.
    h.secondary_click_at(button);
    h.settle();
    let hide = h.find(Role::Label, "Hide 'Open Changes'").unwrap().center();
    h.click_at(hide);
    h.settle();
    h.move_to(center);
    h.settle();
    assert!(action(&h).is_none());
    let more = VsCodeIconTheme::builtin().codicon_char("ellipsis").unwrap().to_string();
    let overflow = h.all(Role::Label).into_iter()
        .find(|e| e.name() == Some(more.as_str()) && row.contains(e.center().0, e.center().1))
        .expect("hidden action moves to the row's overflow").center();
    h.click_at(overflow);
    h.settle();
    let pick = h.find(Role::Label, "Open Changes").unwrap().center();
    h.move_to(pick);
    h.settle();
    assert!(active_menu_rect().is_some(), "leaving the row must not dismiss More");
    assert!(h.app.scm_view().selected_commit_hash().is_none());
    h.click_at(pick);
    h.settle();
    assert!(h.app.scm_view().selected_commit_hash().is_some());
    assert!(active_menu_rect().is_none());
    h.move_to(overflow);
    h.settle();
    h.secondary_click_at(overflow);
    h.settle();
    let reset = h.find(Role::Label, "Reset Menu").unwrap().center();
    h.click_at(reset);
    h.settle();
    h.move_to(center);
    h.settle();
    assert!(action(&h).is_some());
    h.secondary_click_at(center);
    h.settle();
    assert!(active_menu_rect().is_some());
    assert!(h.find(Role::Label, "Copy Commit Hash").is_some());
    drop(h);
    std::fs::remove_dir_all(ws).unwrap();
}

#[test]
fn search_rows_delegate_labels_and_keep_inline_actions_separate() {
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_options(vec![], Platform::MacOs, None, None, false);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.shortcut(Shortcut::parse("cmd-shift-f").unwrap());
    h.settle();
    assert!(h.app.search_view.replace_rect.is_none());
    let query = h.app.search_view.query_rect.unwrap();
    let toggle = (query.x - 9., query.y + query.h * 0.5);
    h.click_at(toggle);
    h.settle();
    assert!(h.app.search_view.replace_rect.is_some());
    h.app
        .execute_command(rscode_workspace::CommandId::VIEW_SEARCH);
    h.settle();
    assert!(h.app.search_view.replace_rect.is_some());
    h.shortcut(Shortcut::parse("cmd-shift-f").unwrap());
    h.settle();
    assert!(h.app.search_view.replace_rect.is_none());
    h.app
        .search_view
        .results
        .ingest([rscode_workspace::SearchMatch {
            match_id: 1,
            rel_path: "src/example.rs".into(),
            line: 0,
            byte_col: 4,
            match_len: 6,
            line_text: "let needle = 42;".into(),
        }]);
    h.settle();
    let label = h.find(Role::Label, "example.rs").unwrap().center();
    h.secondary_click_at(label);
    h.settle();
    assert!(h.find(Role::Label, "Copy Path").is_some());
    assert!(h.find(Role::Label, "Reveal in Explorer View").is_some());
    assert!(h.find(Role::Label, "Replace All").is_none());
    h.key(Key::Escape);
    h.settle();
    h.click_at(label);
    h.settle();
    assert!(h.app.search_view.results.groups()[0].collapsed);
    h.click_at(label);
    h.settle();
    assert!(!h.app.search_view.results.groups()[0].collapsed);
    let close = VsCodeIconTheme::builtin()
        .codicon_char("close")
        .unwrap()
        .to_string();
    let button = h
        .all(Role::Label)
        .iter()
        .find(|e| e.name() == Some(close.as_str()) && (e.center().1 - label.1).abs() < 2.)
        .expect("dismiss action")
        .center();
    h.secondary_click_at(button);
    h.settle();
    assert!(h.find(Role::Label, "Configure Keybinding").is_some());
    assert!(h.find(Role::Label, "Copy Path").is_none());
    h.key(Key::Escape);
    h.move_to(label);
    h.settle();
    h.click_at((button.0 + 8., button.1));
    h.settle();
    assert_eq!(h.app.search_view.results.total_files(), 0);
}

#[test]
fn fresh_profile_keeps_recommended_outside_the_scrolling_popular_cards() {
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_options(Vec::new(), Platform::MacOs, None, None, false);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.extensions.popular_fetched = true;
    app.extensions.marketplace_rows = (0..24)
        .map(|i| rscode_workbench::extensions::MarketplaceRow {
            namespace: "test".into(),
            name: format!("card{i}"),
            version: "1".into(),
            title: format!("Card {i}"),
            meta_line: String::new(),
            dir_key: format!("test.card{i}"),
            description: String::new(),
        })
        .collect();
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h.shortcut(Shortcut::parse("cmd-shift-x").unwrap());
    h.settle();
    let label = |name: &str| {
        h.all(Role::Label)
            .into_iter()
            .find(|n| n.name().is_some_and(|s| s.eq_ignore_ascii_case(name)))
            .unwrap_or_else(|| panic!("missing {name}"))
            .center()
    };
    let installed = label("Installed");
    let popular = label("Popular");
    let recommended = label("Recommended");
    assert!(installed.1 < popular.1 && popular.1 < recommended.1);
    let card = label("Card 1");
    assert!(h.find(Role::Label, "Card 23").is_none());
    h.scroll_at(card, 0., 2000.);
    h.settle();
    assert!(h.find(Role::Label, "Card 23").is_some());
    assert!(h.find(Role::Label, "Card 1").is_none());
    h.secondary_click_at(recommended);
    h.settle();
    let hide = h.find(Role::Label, "Hide 'Recommended'").unwrap().center();
    h.click_at(hide);
    h.settle();
    assert!(!h.all(Role::Label).iter().any(|n| {
        n.name()
            .is_some_and(|s| s.eq_ignore_ascii_case("Recommended"))
    }));
}
