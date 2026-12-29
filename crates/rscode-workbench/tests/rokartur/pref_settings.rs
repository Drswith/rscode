use super::{
    CommandId, Desktop, Key, Role, preferences, run, settings,
    support::{center, icon, label},
    type_filter,
};
use cpui::Rect;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};

fn filters(h: &mut Desktop) {
    let filter = label(h, Rect::new(110., 120., 1050., 75.), &icon("filter"));
    h.click_at(center(filter));
    h.settle();
    assert!(active_menu_rect().is_some());
}
fn toggle(input: &str, action: &str) -> Option<String> {
    let (_ws, mut h) = settings(input);
    filters(&mut h);
    active_menu_entries().iter().find(
        |entry| matches!(entry,VscMenuEntry::Item{label,disabled:false,..} if label==action),
    )?;
    let item = label(&h, active_menu_rect().unwrap(), action);
    h.click_at(center(item));
    h.settle();
    assert!(active_menu_rect().is_none());
    Some(h.app.settings_editor.query.clone())
}
#[test]
fn toggling_settings_filters_adds_or_removes_tokens() {
    for (query, action, expected) in [
        ("", "Modified", "@modified"),
        ("editor", "Modified", "editor @modified"),
        ("editor @modified", "Modified", "editor"),
        ("editor ", "Extension ID", "editor @ext:"),
    ] {
        assert_eq!(toggle(query, action).as_deref(), Some(expected));
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn stable_excludes_preview() {
    let actual = toggle("font @tag:preview", "Stable");
    assert!(
        actual.as_deref() == Some("font @stable"),
        "[RK-1027] Stable filter result {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn experimental_excludes_stable() {
    let actual = toggle("@stable", "Experimental");
    assert!(
        actual.as_deref() == Some("@tag:experimental"),
        "[RK-1028] Experimental filter result {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_filter_menu_checks_the_query() {
    let (_ws, mut h) = settings("@modified @tag:advanced");
    filters(&mut h);
    let checked: Vec<_> = active_menu_entries()
        .into_iter()
        .filter_map(|entry| match entry {
            VscMenuEntry::Item {
                label,
                checked: true,
                ..
            } => Some(label),
            _ => None,
        })
        .collect();
    assert!(
        checked == ["Modified", "Advanced"],
        "[RK-1029] checked settings filters {checked:?}"
    );
}

fn copy_json(json: &str, key: &str, translated: bool) -> Option<String> {
    let (_ws, mut h) = preferences(json);
    if translated {
        localize_modified(&mut h);
    }
    run(&mut h, CommandId::OPEN_SETTINGS);
    type_filter(&mut h, key);
    let row = h.app.settings_editor.rows.iter().find(|r| r.key == key)?;
    let title = h.find(Role::Label, &row.title).expect("setting row title");
    let at = title.center();
    h.move_to(at);
    h.settle();
    let gear = label(
        &h,
        Rect::new(at.0 - 380., at.1 - 28., 380., 58.),
        &icon("gear"),
    );
    h.click_at(center(gear));
    h.settle();
    let item = label(&h, active_menu_rect().unwrap(), "Copy Setting as JSON");
    h.click_at(center(item)).clipboard
}
#[test]
fn copy_json_scalar_setting() {
    let actual = copy_json(r#"{"editor.fontSize":14}"#, "editor.fontSize", false);
    assert!(
        actual.as_deref() == Some("\"editor.fontSize\": 14"),
        "[RK-1030] copied font size {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn copy_json_nested_setting() {
    let actual = copy_json(
        r#"{"files.exclude":{"**/.git":true}}"#,
        "files.exclude",
        false,
    );
    assert!(
        actual.as_deref() == Some("\"files.exclude\": {\n  \"**/.git\": true\n}"),
        "[RK-1031] copied exclusion object {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn colon_suggestion_consumes_escape_before_closing_settings() {
    let (_ws, mut h) = settings("font @feature:chat ");
    for s in ["@", "x", "y", "z"] {
        h.type_text(s);
    }
    for _ in 0..3 {
        h.key(Key::Backspace);
    }
    type_filter(&mut h, ":");
    assert_eq!(h.app.settings_editor.query, "font @feature:chat @:");
    h.key(Key::Escape);
    h.settle();
    let state = &h.app.settings_editor;
    assert!(
        state.modal_open && state.query == "font @feature:chat @:",
        "[RK-1032] Escape after colon left modal={} and query={:?}",
        state.modal_open,
        state.query
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_contents_rail_drag_resizes_the_list() {
    let (_ws, mut h) = settings("editor.fontSize");
    let title = h
        .app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.fontSize")
        .unwrap()
        .title
        .clone();
    let before = h.find(Role::Label, &title).unwrap().rect();
    let from = ((1280. - 1024.) / 2. + 200., before.y + 10.);
    let to = (from.0 + 60., from.1);
    h.move_to(from);
    h.press_at(from);
    h.move_to(to);
    h.release_at(to);
    h.settle();
    let dx = h.find(Role::Label, &title).unwrap().rect().x - before.x;
    assert_eq!(h.app.settings_editor.query, "editor.fontSize");
    assert!(
        dx == 60.,
        "[RK-1033] expected 60px settings list shift, got {dx}"
    );
}

fn localize_modified(h: &mut Desktop) {
    let module = "vs/workbench/contrib/preferences/browser/settingsSearchMenu";
    let key = "modifiedSettingsSearch";
    let catalog =
        rscode_workspace::nls::NlsCatalog::from_contents("pl", [(module, [(key, "Zmienione")])]);
    h.app.set_nls_catalog(std::sync::Arc::new(catalog));
    assert!(h.app.nls().contains(module, key));
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn translated_settings_filter_is_checked() {
    let (_ws, mut h) = preferences("{}");
    localize_modified(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS);
    type_filter(&mut h, "@modified");
    filters(&mut h);
    let first = active_menu_entries()
        .into_iter()
        .next()
        .and_then(|v| match v {
            VscMenuEntry::Item { label, checked, .. } => Some((label, checked)),
            _ => None,
        });
    assert!(
        first == Some(("Zmienione".to_owned(), true)),
        "[RK-1040] first localized filter was {first:?}"
    );
}
#[test]
fn translated_filter_inserts_untranslated_token() {
    let (_ws, mut h) = preferences("{}");
    localize_modified(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS);
    type_filter(&mut h, "font");
    filters(&mut h);
    let VscMenuEntry::Item { label: name, .. } = active_menu_entries().remove(0) else {
        panic!("missing filter")
    };
    let target = label(&h, active_menu_rect().unwrap(), &name);
    h.click_at(center(target));
    h.settle();
    assert_eq!(h.app.settings_editor.query, "font @modified");
}
#[test]
fn localized_copy_preserves_setting_json() {
    let actual = copy_json(
        r#"{"editor.fontFamily":"Modified"}"#,
        "editor.fontFamily",
        true,
    );
    assert!(
        actual.as_deref() == Some("\"editor.fontFamily\": \"Modified\""),
        "[RK-1041] translated JSON copy {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn layout_settings_without_named_layout_explain_the_requirement() {
    let (_ws, mut h) = settings("");
    let msg = "Wechsle zuerst zu einem benannten Layout, um Layout-Einstellungen zu ändern.";
    let module = "vs/workbench/services/preferences/browser/preferencesService";
    let key = "switchToNamedLayoutFirst";
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents("de", [(module, [(key, msg)])]);
    h.app.set_nls_catalog(std::sync::Arc::new(catalog));
    assert!(h.app.nls().contains(module, key));
    run(&mut h, CommandId("_workbench.action.openLayoutSettings"));
    let actual: Vec<_> = h
        .app
        .notifications
        .items
        .iter()
        .map(|n| n.message.as_str())
        .collect();
    assert!(
        actual == [msg],
        "[RK-1046] named layout prerequisite {actual:?}"
    );
}
