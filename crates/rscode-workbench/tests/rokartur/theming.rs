//! Ports of rokartur/rscode edb1012d, workbench/{themes,part_view,view_locations}/tests.rs.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0. CPU snapshots test visible changes,
//! not the original renderer's per-view invalidation counters.

use super::support::{self, Desktop, desktop, fixture, selection, shortcut, wait_for};
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{fs, time::Duration};

// A real folder and plain file avoid unrelated startup demo tabs and syntax jobs.
pub(super) fn editing(contents: &str) -> (support::Fixture, Desktop) {
    let ws = fixture();
    let file = ws.0.join("a.txt");
    fs::write(&file, contents).unwrap();
    let mut app = WorkbenchApp::with_platform(vec![ws.0.clone(), file], Platform::MacOs);
    // Use the harness's bundled mono font for both the text and the gutter. On macOS,
    // a separate host font atlas otherwise replaces the line numbers mid-measurement.
    app.apply_settings_jsonc(Some(r#"{"editor.fontFamily":""}"#), None)
        .unwrap();
    assert!(app.active_editor_settings().font_family.is_empty());
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() == 1)
    });
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), contents);
    (ws, h)
}

fn laid_out() -> (support::Fixture, Desktop) {
    use rscode_workbench::notifications::{
        NotificationAction, NotificationActionKind, NotificationProgress, NotificationSeverity,
        NotificationSource,
    };
    let ws = fixture();
    let mut paths = vec![ws.0.clone()];
    for file in ["a.txt", "b.txt"] {
        let path = ws.0.join(file);
        fs::write(&path, "hello world\nsecond line").unwrap();
        paths.push(path);
    }
    let mut h = desktop(WorkbenchApp::with_platform(paths, Platform::MacOs));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() == 2)
    });
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 2);
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.colorTheme":"Dark Modern"}"#), None)
        .unwrap();
    h.app.execute_command(CommandId::TOGGLE_PANEL);
    h.app.notifications.push(
        NotificationSeverity::Info,
        "message".into(),
        NotificationSource::System("Test".into()),
        NotificationProgress::None,
        ["Yes", "No"]
            .into_iter()
            .map(|s| NotificationAction {
                label: s.into(),
                is_primary: true,
                kind: NotificationActionKind::Custom(s.into()),
            })
            .collect(),
        vec![],
        false,
        None,
    );
    h.settle();
    assert!(h.app.last_layout.panel_rect.is_some());
    (ws, h)
}

fn labels(h: &Desktop) -> Vec<(String, Rect)> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}

#[test]
fn switching_the_color_theme_preserves_zone_bounds() {
    let (_ws, mut h) = laid_out();
    let rects = h.app.last_layout;
    let before = labels(&h);
    assert!(before.len() > 50);
    let themes: Vec<_> = h
        .app
        .theme_registry()
        .all()
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert!(themes.len() >= 6);
    let original = h.app.active_theme().id.clone();
    for id in themes.into_iter().chain([original]) {
        assert!(h.app.preview_theme(&id));
        h.settle();
        assert_eq!(h.app.active_theme().id, id);
        assert_eq!(h.app.last_layout, rects, "{id}");
        assert_eq!(labels(&h).len(), before.len(), "{id}");
    }
}

#[test]
fn defining_a_border_color_moves_nothing() {
    let (_ws, mut h) = laid_out();
    let rects = h.app.last_layout;
    let before = labels(&h);
    let initial = h.app.colors.clone();
    let mut applied = 0;
    for key in BORDERS.split_whitespace() {
        let cfg = serde_json::json!({"workbench.colorTheme":"Dark Modern","workbench.colorCustomizations":{(key):"#ff00ff"}});
        h.app
            .apply_settings_jsonc(Some(&cfg.to_string()), None)
            .unwrap();
        h.settle();
        assert_eq!(
            h.app.resolved_settings().workbench_color_customizations()[key],
            "#ff00ff"
        );
        applied += usize::from(h.app.colors != initial);
        assert_eq!(h.app.last_layout, rects, "{key}");
        assert_eq!(labels(&h), before, "{key}");
    }
    assert!(applied > 0, "no border overrides reached WorkbenchColors");
}

#[test]
fn theme_picker_restores_on_escape_and_only_writes_on_accept() {
    let ws = fixture();
    let file = ws.0.join("settings.json");
    let mut h = desktop(WorkbenchApp::with_options(
        vec![],
        Platform::MacOs,
        Some(file.clone()),
        None,
        false,
    ));
    let original = h.app.active_theme().id.clone();
    for key in [Key::Escape, Key::Enter] {
        shortcut(&mut h, "cmd-k");
        shortcut(&mut h, "cmd-t");
        assert!(h.app.quick_input_open);
        let preview = h.app.active_theme().id.clone();
        assert_ne!(original, preview);
        assert!(!file.exists());
        h.key(key);
        h.settle();
        assert!(!h.app.quick_input_open);
        if key == Key::Escape {
            assert_eq!(h.app.active_theme().id, original);
            assert!(!file.exists());
        } else {
            wait_for(&mut h, |a| {
                a.resolved_settings().workbench_color_theme() == preview
            });
            let persisted: serde_json::Value =
                serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(persisted["workbench.colorTheme"], preview);
            assert_eq!(h.app.active_theme().id, preview);
        }
    }
}

// Compare every pixel including the edges of the retained parts. A changed part must
// show at least one changed pixel to avoid vacuous success for undelivered events.
pub(super) fn zones(h: &mut Desktop) -> [Vec<u32>; 7] {
    let l = h.app.last_layout;
    let snap = h.snapshot();
    [
        l.title_bar_rect,
        l.activity_bar_rect,
        l.side_bar_rect,
        Some(l.editor_rect),
        l.panel_rect,
        l.status_bar_rect,
        l.secondary_side_bar_rect,
    ]
    .map(|rect| {
        let mut out = Vec::new();
        if let Some(r) = rect {
            for y in r.y as usize..r.bottom() as usize {
                let offset = y * snap.width as usize;
                out.extend_from_slice(
                    &snap.pixels[offset + r.x as usize..offset + r.right() as usize],
                );
            }
        }
        out
    })
}
pub(super) fn changed(before: &[Vec<u32>; 7], h: &mut Desktop) -> Vec<&'static str> {
    let after = zones(h);
    [
        "title",
        "activity",
        "side",
        "editor",
        "panel",
        "status",
        "secondary",
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, name)| (before[i] != after[i]).then_some(name))
    .collect()
}

#[test]
fn an_editor_scroll_draws_the_editor_part_alone() {
    let (_ws, mut h) = editing(&"line\n".repeat(500));
    let p = (1024. * 0.7, 384.);
    h.move_to(p);
    h.settle();
    let before = zones(&mut h);
    h.scroll_at(p, 0., 50.);
    h.settle();
    assert!(h.app.active_tab_view().unwrap().scroll_y > 0.);
    assert_eq!(changed(&before, &mut h), ["editor"]);
}

#[test]
fn a_mouse_move_over_the_editor_text_draws_nothing() {
    let (_ws, mut h) = editing(&"line\n".repeat(500));
    let (x, y) = (1024. * 0.7, 384.);
    h.move_to((x, y));
    h.settle();
    let before = zones(&mut h);
    for step in 1..=10 {
        h.move_to((x + 3. * step as f32, y));
        h.frame();
        assert_eq!(changed(&before, &mut h), Vec::<&str>::new());
    }
    for step in 1..=10 {
        h.move_to((x + 30., y + 20. * step as f32));
        h.frame();
        let delta = changed(&before, &mut h);
        assert!(delta.iter().all(|s| *s == "editor"), "{delta:?}");
    }
}

#[test]
fn a_side_bar_sash_drag_draws_only_the_parts_that_resize() {
    let (_ws, mut h) = editing("line\n");
    let sash = h.app.last_layout.primary_sash.unwrap();
    let (x, y) = (sash.x + sash.gap / 2., 300.);
    let w = h.app.last_layout.side_bar_rect.unwrap().w;
    h.move_to((x, y));
    h.press_at((x, y));
    h.frame();
    let before = zones(&mut h);
    h.move_to((x + 40., y));
    h.settle();
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().w, w + 40.);
    assert_eq!(changed(&before, &mut h), ["side", "editor"]);
    let after = zones(&mut h);
    h.move_to((x + 40., y + 5.));
    h.settle();
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().w, w + 40.);
    let delta = changed(&after, &mut h);
    assert!(delta.iter().all(|s| *s == "side"), "{delta:?}");
    h.release_at((x + 40., y + 5.));
}

#[test]
fn a_cursor_blink_draws_the_editor_part_alone() {
    let (_ws, mut h) = editing("text\n");
    h.app.enable_virtual_cursor_blink_for_test();
    for _ in 0..4 {
        h.app.advance_cursor_blink(Duration::from_millis(500));
        h.frame();
    }
    let before = zones(&mut h);
    let visible = h.app.editor_cursor_blink_visible();
    assert!(h.app.advance_cursor_blink(Duration::from_millis(500)));
    h.frame();
    assert_ne!(h.app.editor_cursor_blink_visible(), visible);
    assert_eq!(changed(&before, &mut h), ["editor"]);
}

fn typing(s: &str) {
    let (_ws, mut h) = editing(&"line\n".repeat(20));
    h.type_text("a");
    h.settle();
    let before = zones(&mut h);
    h.type_text(s);
    h.settle();
    let entry = h.app.active_buffer_entry().unwrap();
    assert_eq!(
        entry.buffer.text().lines().next().unwrap(),
        format!("a{s}line")
    );
    assert!(
        entry.buffer.is_dirty()
            && h.app
                .when_context()
                .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
    assert_eq!(changed(&before, &mut h), ["editor", "status"]);
}

#[test]
fn typing_draws_the_editor_part_and_the_status_bar_alone() {
    typing("b");
}
#[test]
fn a_line_typed_past_the_editor_width_draws_the_editor_part_and_the_status_bar_alone() {
    typing(&"w".repeat(400));
}
#[test]
fn a_caret_move_draws_the_editor_part_and_the_status_bar_alone() {
    let (_ws, mut h) = editing(&"line\n".repeat(20));
    let before = zones(&mut h);
    h.key(Key::Right);
    h.settle();
    assert_eq!(selection(&h), (1, 1));
    assert_eq!(changed(&before, &mut h), ["editor", "status"]);
}

fn terminal(first: &[u8]) {
    let (_ws, mut h) = editing(&"line\n".repeat(20));
    shortcut(&mut h, "ctrl-`");
    h.app.active_terminal_mut().unwrap().feed_output(first);
    h.settle();
    let before = zones(&mut h);
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"second\r\n");
    h.settle();
    assert_eq!(changed(&before, &mut h), ["panel"]);
}
#[test]
fn terminal_output_draws_the_panel_alone() {
    terminal(b"first\r\n");
}
#[test]
fn a_running_command_s_output_draws_the_panel_alone() {
    terminal(b"\x1b]633;A\x07$ \x1b]633;B\x07loop\r\n\x1b]633;E;loop\x07\x1b]633;C\x07first\r\n");
}

// src/webview/color_ids.txt filtered exactly as in themes/tests.rs at edb1012d.
const BORDERS: &str = "
activityBar.activeBorder
activityBar.activeFocusBorder
activityBar.border
activityBar.dropBorder
activityBarTop.activeBorder
activityBarTop.dropBorder
agentFeedbackEditorWidget.border
agentFeedbackInputWidget.border
agentsActivityBar.border
agentsBottomPanel.border
agentsCard.border
agentsChatInput.border
agentsChatInput.focusBorder
agentSessionSelectedBadge.border
agentSessionSelectedUnfocusedBadge.border
agentsNewSessionButton.border
agentsPanel.border
browser.border
button.border
button.secondaryBorder
chat.requestBorder
chat.requestCodeBorder
chat.sessionStateIndicator.inProgressBorder
chat.sessionStateIndicator.needsInputBorder
chat.sessionStateIndicator.unvisitedBorder
checkbox.border
checkbox.selectBorder
commandCenter.activeBorder
commandCenter.border
commandCenter.inactiveBorder
debugExceptionWidget.border
debugToolBar.border
diffEditor.border
diffEditor.insertedTextBorder
diffEditor.move.border
diffEditor.moveActive.border
diffEditor.removedTextBorder
dropdown.border
editor.border
editor.compositionBorder
editor.findMatchBorder
editor.findMatchHighlightBorder
editor.findRangeHighlightBorder
editor.lineHighlightBorder
editor.rangeHighlightBorder
editor.selectionHighlightBorder
editor.snippetFinalTabstopHighlightBorder
editor.snippetTabstopHighlightBorder
editor.symbolHighlightBorder
editor.wordHighlightBorder
editor.wordHighlightStrongBorder
editor.wordHighlightTextBorder
editorBracketMatch.border
editorCommentsWidget.rangeBorder
editorCommentsWidget.resolvedBorder
editorCommentsWidget.unresolvedBorder
editorError.border
editorGhostText.border
editorGroup.border
editorGroup.dropIntoPromptBorder
editorGroup.focusedEmptyBorder
editorGroupHeader.border
editorGroupHeader.tabsBorder
editorHint.border
editorHoverWidget.border
editorInfo.border
editorOverviewRuler.border
editorStickyScroll.border
editorSuggestWidget.border
editorUnicodeHighlight.border
editorUnnecessaryCode.border
editorWarning.border
editorWidget.border
editorWidget.resizeBorder
extensionButton.border
focusBorder
inlineChat.border
inlineChatInput.border
inlineChatInput.focusBorder
inlineEdit.gutterIndicator.primaryBorder
inlineEdit.gutterIndicator.secondaryBorder
inlineEdit.gutterIndicator.successfulBorder
inlineEdit.modifiedBorder
inlineEdit.originalBorder
inlineEdit.tabWillAcceptModifiedBorder
inlineEdit.tabWillAcceptOriginalBorder
input.border
inputOption.activeBorder
inputValidation.errorBorder
inputValidation.infoBorder
inputValidation.warningBorder
interactive.activeCodeBorder
interactive.inactiveCodeBorder
keybindingLabel.border
keybindingLabel.bottomBorder
list.filterMatchBorder
menu.border
menu.selectionBorder
menubar.selectionBorder
merge.border
mergeEditor.conflict.handledFocused.border
mergeEditor.conflict.handledUnfocused.border
mergeEditor.conflict.unhandledFocused.border
mergeEditor.conflict.unhandledUnfocused.border
modernActivityBar.border
modernPanel.border
multiDiffEditor.border
notebook.focusedCellBorder
notebook.focusedEditorBorder
notebook.inactiveFocusedCellBorder
notebook.inactiveSelectedCellBorder
notebook.selectedCellBorder
notificationCenter.border
notifications.border
notificationToast.border
panel.border
panel.dropBorder
panelInput.border
panelSection.border
panelSectionHeader.border
panelStickyScroll.border
panelTitle.activeBorder
panelTitle.border
peekView.border
peekViewEditor.matchHighlightBorder
pickerGroup.border
profiles.sashBorder
radio.activeBorder
radio.inactiveBorder
sash.hoverBorder
searchEditor.findMatchBorder
searchEditor.textInputBorder
settings.checkboxBorder
settings.dropdownBorder
settings.dropdownListBorder
settings.focusedRowBorder
settings.headerBorder
settings.numberInputBorder
settings.sashBorder
settings.textInputBorder
sideBar.border
sideBarActivityBarTop.border
sideBarSectionHeader.border
sideBarStickyScroll.border
sideBarTitle.border
sideBySideEditor.horizontalBorder
sideBySideEditor.verticalBorder
simpleFindWidget.sashBorder
statusBar.border
statusBar.debuggingBorder
statusBar.focusBorder
statusBar.noFolderBorder
statusBarItem.focusBorder
surface.border
tab.activeBorder
tab.activeModifiedBorder
tab.border
tab.dragAndDropBorder
tab.hoverBorder
tab.inactiveModifiedBorder
tab.lastPinnedBorder
tab.unfocusedActiveBorder
tab.unfocusedActiveModifiedBorder
tab.unfocusedHoverBorder
tab.unfocusedInactiveModifiedBorder
terminal.border
terminal.findMatchBorder
terminal.findMatchHighlightBorder
terminal.tab.activeBorder
terminalOverviewRuler.border
terminalStickyScroll.border
testing.coveredBorder
testing.message.error.badgeBorder
testing.messagePeekBorder
testing.peekBorder
testing.uncoveredBorder
textBlockQuote.border
textPreformat.border
titleBar.border
tree.tableColumnsBorder
welcomePage.tileBorder
widget.border
";

fn scroll_explorer(extra_parts: bool) {
    let ws = fixture();
    for i in 0..80 {
        fs::write(ws.0.join(format!("item-{i:02}.txt")), "line\n").unwrap();
    }
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() == 80)
    });
    if extra_parts {
        h.app.execute_command(CommandId::TOGGLE_PANEL);
        h.app.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
        h.settle();
        assert!(h.app.last_layout.secondary_side_bar_rect.is_some());
        assert!(h.app.last_layout.panel_rect.is_some());
    }
    let sidebar = h.app.last_layout.side_bar_rect.unwrap();
    let p = support::center(sidebar);
    h.move_to(p);
    h.settle();
    let before = zones(&mut h);
    let y = support::label(&h, sidebar, "item-08.txt").y;
    h.frame();
    assert_eq!(changed(&before, &mut h), Vec::<&str>::new());
    h.scroll_at(p, 0., 50.);
    h.settle();
    let moved = y - support::label(&h, sidebar, "item-08.txt").y;
    assert_eq!(moved, 50.);
    assert_eq!(changed(&before, &mut h), ["side"]);
}

#[test]
fn the_side_bar_draws_again_on_a_workbench_change_and_its_own_scroll_only() {
    scroll_explorer(false);
}
#[test]
fn the_other_parts_stay_cached_through_a_side_bar_scroll() {
    scroll_explorer(true);
}
