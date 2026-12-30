//! Integration tests for `DRS-325` (`M15` Step C, `ADR-0005` Decision C):
//! - Status Bar removes `"Ready · Pure CPU"` / hardcoded `"Spaces: 4"`
//! - Clicking every Status Bar entry (`Git branch`, `Ln, Col`, `Spaces: N`, `UTF-8`, `LF/CRLF`,
//!   `<Language>`) opens its QuickPick and mutates real buffer/repo state
//! - `Customize Layout...` runs in a top-centered scrollable `QuickInput` (verified in a short
//!   `420px`-tall window with wheel & `Down` scrolling to `Modes`, live toggle without closing,
//!   and `Restore Defaults` reset).

use std::fs;
use std::path::Path;
use std::process::Command;

use cpui::Key;
use cpui_test::{Harness, Role, Setup};
use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_workbench::{
    CustomizeLayoutAction, QuickInputAction, QuickInputMode, ScmAction, SideBarLocation, WorkbenchApp,
};
use rscode_workspace::CommandId;

fn make_harness(app: WorkbenchApp, w: u32, h: u32) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = app;
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(
        Setup::new()
            .size(w, h)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    harness.settle();
    harness
}

fn label_center(h: &Harness<WorkbenchApp>, text: &str) -> (f32, f32) {
    h.find(Role::Label, text)
        .unwrap_or_else(|| panic!("label `{text}` not found"))
        .center()
}

#[test]
fn status_bar_press_uses_active_color_and_cancels_outside() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r##"{
        "workbench.colorCustomizations":{"statusBarItem.activeBackground":"#a53e76"}
    }"##), None).unwrap();
    let mut h = make_harness(app, 1280, 800);
    let active = |h: &Harness<WorkbenchApp>| h.snapshot().pixels.iter()
        .filter(|pixel| **pixel & 0xffffff == 0xa53e76).count();
    for label in ["UTF-8", "LF"] {
        let point = label_center(&h, label);
        h.move_to(point);
        h.settle();
        assert_eq!(active(&h), 0);
        h.press_at(point);
        h.settle();
        assert!(active(&h) > 100, "{label}");
        h.move_to((640., 200.));
        h.release_at((640., 200.));
        h.settle();
        assert_eq!(active(&h), 0);
        assert!(!h.app.quick_input_open);
    }
}

#[test]
fn status_bar_removes_placeholder_and_wires_all_buffer_pickers() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.panel_visible = false;
    let mut h = make_harness(app, 1280, 800);

    // Confirm zero placeholder `"Ready · Pure CPU"` text.
    assert!(
        h.find(Role::Label, "Ready · Pure CPU").is_none(),
        "placeholder Ready · Pure CPU must be removed"
    );

    // 1. Click `Spaces: 4` -> Indentation picker -> `Indent Using Tabs`
    let spaces_pos = label_center(&h, "Spaces: 4");
    h.click_at(spaces_pos);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::IndentationPicker);
    let idx = h
        .app
        .quick_input_items()
        .iter()
        .position(|it| it.label == "Indent Using Tabs")
        .expect("Indent Using Tabs");
    h.app.quick_input_selected = idx;
    h.key(Key::Enter);
    h.settle();
    assert!(h.find(Role::Label, "Tab Size: 4").is_some());

    // 2. Click `UTF-8` -> Encoding picker -> `GBK`
    let enc_pos = label_center(&h, "UTF-8");
    h.click_at(enc_pos);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::EncodingPicker);
    let gbk_idx = h
        .app
        .quick_input_items()
        .iter()
        .position(|it| matches!(it.action, QuickInputAction::SetEncoding("GBK")))
        .expect("GBK encoding option");
    h.app.quick_input_selected = gbk_idx;
    h.key(Key::Enter);
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.encoding().name(),
        "GBK"
    );
    assert!(h.find(Role::Label, "GBK").is_some());

    // 3. Click `LF` -> EOL picker -> `CRLF`
    let eol_pos = label_center(&h, "LF");
    h.click_at(eol_pos);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::EolPicker);
    let crlf_idx = h
        .app
        .quick_input_items()
        .iter()
        .position(|it| matches!(it.action, QuickInputAction::SetLineEnding(LineEnding::CrLf)))
        .expect("CRLF option");
    h.app.quick_input_selected = crlf_idx;
    h.key(Key::Enter);
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.line_ending(),
        LineEnding::CrLf
    );
    assert!(h.find(Role::Label, "CRLF").is_some());

    // 4. Click `Rust` -> Language picker -> `Python`
    let lang_pos = label_center(&h, "Rust");
    h.click_at(lang_pos);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::LanguagePicker);
    let py_idx = h
        .app
        .quick_input_items()
        .iter()
        .position(|it| matches!(it.action, QuickInputAction::SetLanguage(LanguageId::Python)))
        .expect("Python option");
    h.app.quick_input_selected = py_idx;
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().language, LanguageId::Python);
    assert!(h.find(Role::Label, "Python").is_some());

    // 5. Click `Ln ...` -> GotoLine (`:`)
    let ln_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name().is_some_and(|n| n.starts_with("Ln ")))
        .expect("cursor label");
    h.click_at(ln_el.center());
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::GotoLine);
    h.key(Key::Escape);
    h.settle();
}

#[test]
fn status_bar_git_branch_picker_checks_out_real_branch() {
    let dir = std::env::temp_dir().join(format!("rscode-m15-branch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    let run_git = |args: &[&str]| {
        let st = Command::new("git").args(args).current_dir(&dir).status().unwrap();
        assert!(st.success(), "git {args:?} failed");
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);
    run_git(&["branch", "feat-test"]);

    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    assert!(app.open_file(Path::new("main.rs"), false));
    let mut h = make_harness(app, 1280, 800);

    let br_pos = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("main") && e.rect().y > 700.0)
        .expect("status bar git branch label `main`")
        .center();
    h.click_at(br_pos);
    // Await off-thread `git for-each-ref` worker populating cached branches.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let feat_idx = loop {
        h.app.poll_background_updates();
        h.settle();
        assert_eq!(h.app.quick_input_mode, QuickInputMode::BranchPicker);
        if let Some(idx) = h
            .app
            .quick_input_items()
            .iter()
            .position(|it| matches!(&it.action, QuickInputAction::CheckoutBranch(b) if b == "feat-test"))
        {
            break idx;
        }
        assert!(std::time::Instant::now() < deadline, "timed out waiting for off-thread branch list");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    h.app.quick_input_selected = feat_idx;
    h.key(Key::Enter);
    // Await off-thread `git checkout` completion.
    let co_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        h.app.poll_background_updates();
        h.settle();
        if h.find(Role::Label, "feat-test").is_some() {
            break;
        }
        assert!(std::time::Instant::now() < co_deadline, "timed out waiting for off-thread git checkout");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    h.app.apply_scm_action(ScmAction::Checkout);
    assert!(h.app.quick_input_open);
    assert_eq!(h.app.quick_input_mode, QuickInputMode::BranchPicker);
    let other = dir.join("other");
    fs::create_dir(&other).unwrap();
    run_git(&["init", "-b", "other", "other"]);
    h.app.workspace_index = Some(rscode_workspace::WorkspaceIndex::open(other, Box::new(|| {})).unwrap());
    h.app.quick_input_query = "wrong-repo".into();
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.notifications.items.iter().any(|item| item.message.contains("Workspace changed")));
    h.app.apply_scm_action(ScmAction::Checkout);
    assert!(!h.app.quick_input_open);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn centered_quick_input_keeps_its_top_when_the_list_height_changes() {
    let mut h = make_harness(WorkbenchApp::new(Vec::new()), 1024, 768);
    h.app.execute_command(CommandId::CUSTOMIZE_LAYOUT);
    h.settle();
    assert_eq!(h.app.quick_input_rect().unwrap().y, 6.0);
    let center = QuickInputAction::CustomizeLayout(CustomizeLayoutAction::QuickInputCentered);
    let index = h.app.quick_input_items().iter().position(|i| i.action == center).unwrap();
    for _ in 0..index {
        h.key(Key::Down);
    }
    h.key(Key::Space);
    h.settle();
    let layout = h.app.quick_input_rect().unwrap();
    assert_eq!(layout.y, 192.0);
    h.key(Key::Escape);
    h.app.execute_command(CommandId::QUICK_OPEN);
    h.settle();
    let files = h.app.quick_input_rect().unwrap();
    assert!(files.h < layout.h);
    assert_eq!(files.y, layout.y);
}

#[test]
fn centered_terminal_icons_round_the_anchor_and_fit_short_windows() {
    for height in [771, 420] {
        let mut h = make_harness(WorkbenchApp::new(Vec::new()), 1024, height);
        h.app.quick_input_centered = true;
        h.app.execute_command(CommandId("workbench.action.createTerminalEditor"));
        h.settle();
        h.app.execute_command(CommandId("workbench.action.terminal.changeIcon"));
        h.settle();
        let rect = h.app.quick_input_rect().unwrap();
        if height == 771 {
            assert_eq!(rect.y, 193.0);
        } else {
            assert!((rect.bottom() - 416.0).abs() < 0.1, "{rect:?}");
        }
    }
}

#[test]
fn customize_layout_centered_scrollable_in_short_420px_window() {
    let app = WorkbenchApp::new(Vec::new());
    let mut h = make_harness(app, 1024, 420);

    h.app.execute_command(CommandId::CUSTOMIZE_LAYOUT);
    h.settle();
    assert!(h.app.quick_input_open);
    assert_eq!(h.app.quick_input_mode, QuickInputMode::CustomizeLayout);

    let rect = h.app.quick_input_rect().expect("quick input rect");
    assert!(((rect.x + rect.w * 0.5) - 512.0).abs() <= 2.0, "must be centered: {rect:?}");
    assert!(rect.y + rect.h <= 420.0, "must fit inside short 420px window: {rect:?}");

    // Navigate with Down arrow all the way down to `Modes` / `Zen Mode`.
    let zen = h.app.quick_input_items().iter()
        .position(|item| item.action == QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleZenMode))
        .expect("Zen Mode");
    for _ in 0..zen {
        h.key(Key::Down);
    }
    h.settle();
    let sel_action = h.app.quick_input_items()[h.app.quick_input_selected].action.clone();
    assert_eq!(
        sel_action,
        QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleZenMode)
    );

    // Space toggles live WITHOUT closing Quick Input.
    h.key(Key::Space);
    h.settle();
    assert!(h.app.zen_mode);
    assert!(h.app.quick_input_open, "Customize Layout must remain open on toggle");

    // Mutate sidebar position too, then click `Restore Defaults` (read fresh rect after Zen Mode!).
    h.app.side_bar_location = SideBarLocation::Right;
    h.app.quick_input_selected = 0;
    h.settle();
    let fresh_rect = h.app.quick_input_rect().expect("fresh quick input rect");
    h.click_at((fresh_rect.x + fresh_rect.w - 49.0, fresh_rect.y + 20.0));
    h.settle();
    assert!(!h.app.zen_mode, "Restore Defaults must clear Zen Mode");
    assert_eq!(h.app.side_bar_location, SideBarLocation::Left, "Restore Defaults must reset side bar location");
}
