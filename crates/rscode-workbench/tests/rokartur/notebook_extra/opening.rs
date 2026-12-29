use super::{
    BOOK, book, buffer, code, document, jump, launch, md, open, run,
    support::{selection, shortcut},
    tab,
};
use cpui_test::Role;
use rscode_workspace::CommandId;
use std::path::Path;

#[test]
fn a_file_backed_notebook_keeps_its_name_and_represents_its_path() {
    let name = "Лабораторна 10.ipynb";
    let (ws, h) = open(name, &document(&[code("x")]));
    assert_eq!(tab(&h).title, name);
    let actual = buffer(&h).path().unwrap();
    let expected = ws.0.join("notes").join(name);
    assert_eq!(
        actual.canonicalize().unwrap(),
        expected.canonicalize().unwrap()
    );
    let r = h.app.last_layout.editor_rect;
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some(name) && r.contains(e.center().0, e.center().1))
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_reopened_notebook_editor_brings_back_its_focused_cell_editor_and_selection() {
    let (_ws, mut h) = book(&[code("a = 1"), code("b = 22")]);
    let start = super::index(&h, "b = 22");
    jump(&mut h, "b = 22");
    for _ in 0..6 {
        h.key(cpui::Key::Right);
    }
    h.settle();
    shortcut(&mut h, "shift-left");
    let prior = selection(&h);
    assert_eq!(prior, (start + 6, start + 5));
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(h.app.active_buffer_id().is_none());
    assert!(h.app.open_file(Path::new(BOOK), false));
    h.settle();
    let after = selection(&h);
    assert_eq!(super::index(&h, "b = 22"), start);
    assert!(
        after == prior,
        "[RK-7301] Reopening the notebook should restore the backward selection over the final digit of b = 22, it moved or collapsed"
    );
}

fn status(h: &super::Desktop) -> Vec<String> {
    let area = h.app.last_layout.status_bar_rect.unwrap();
    h.all(Role::Label)
        .iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

#[test]
#[ignore = "explicit difference suite"]
fn the_editor_status_of_a_notebook_opened_on_a_markdown_cell_stays_empty() {
    let (_ws, mut h) = book(&[md("# m"), code("x")]);
    jump(&mut h, "x\"");
    let labels = status(&h);
    assert!(
        !labels
            .iter()
            .any(|s| s.contains("Ln ") && s.contains("Col ")),
        "[RK-7336] Opening on Markdown should keep the notebook editor status empty when switching to code, the text editor displays a line and column"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn workbench_open_shows_a_notebook_in_the_modal_group() {
    let name = "linked.ipynb";
    let ws = super::files(name, document(&[code("linked")]));
    let mut h = launch(&ws);
    super::configure(&mut h, r#"{"workbench.editor.useModal":"all"}"#);
    assert!(h.app.open_file(Path::new(name), false));
    h.settle();
    let r = h.app.last_layout.editor_rect;
    let in_grid = h.app.editor_groups.leaf_ids().iter().any(|id| {
        h.app
            .editor_groups
            .root
            .find_group(*id)
            .unwrap()
            .tabs
            .iter()
            .any(|t| t.rel_path == Path::new(name))
    });
    let drawn = h
        .all(Role::Label)
        .iter()
        .any(|e| e.name() == Some(name) && r.contains(e.center().0, e.center().1));
    assert!(
        !in_grid && drawn,
        "[RK-7303] Opening linked.ipynb with modal routing requested should keep it outside the editor grid, the grid has a normal file tab"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_cell_language_picker_changes_the_language_and_the_kind() {
    use super::support::{center, label};
    use rscode_workbench::QuickInputMode;
    let (_ws, mut h) = book(&[code("x")]);
    jump(&mut h, "x\"");
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let pos = center(label(&h, bar, "Plain Text"));
    h.click_at(pos);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::LanguagePicker);
    let items = h.app.quick_input_items();
    assert!(items.iter().any(|row| row.label == "Python"));
    let target = items
        .iter()
        .position(|row| row.label == "Markdown")
        .unwrap();
    h.key(cpui::Key::Home);
    h.settle();
    for _ in 0..target {
        h.key(cpui::Key::Down);
        h.settle();
    }
    h.key(cpui::Key::Enter);
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().language.vscode_id(),
        "markdown"
    );
    let s = super::content(&h);
    assert_eq!(s["cells"][0]["source"], "x");
    assert!(
        s["cells"][0]["cell_type"] == "markdown",
        "[RK-7342] Selecting Markdown with the first code source active should change that cell to Markdown, only the whole document language changed"
    );
}
// Exercise the public URI primitives only. No transport can reach the network.
