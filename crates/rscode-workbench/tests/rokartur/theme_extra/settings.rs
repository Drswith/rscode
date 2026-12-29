use super::{
    labels, mac, pixels,
    support::{Desktop, Fixture, center, shortcut},
    type_filter,
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workspace::{CommandId, nls::NlsCatalog};
use std::{fs, sync::Arc, time::Duration};

fn settings(h: &mut Desktop, query: &str) {
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.frame();
    h.settle();
    assert!(h.app.settings_editor.modal_open);
    if !query.is_empty() {
        type_filter(h, query);
    }
    assert_eq!(h.app.settings_editor.query, query);
}
fn point(h: &mut Desktop, at: (f32, f32)) {
    h.move_to(at);
    h.frame();
    h.settle();
}
fn sample(h: &mut Desktop, x: f32, y: f32) -> u32 {
    pixels(h, Rect::new(x.round(), y.round(), 1., 1.))[0]
}
// Use the painted interior along a blank part of the row to measure its
// vertical extent without deriving the answer from the next title.
fn painted_height(h: &mut Desktop, title: Rect, x: f32) -> usize {
    let y = center(title).1.round();
    point(h, (5., 5.));
    let bg = sample(h, x, y);
    point(h, center(title));
    let fill = sample(h, x, y);
    assert_ne!(bg, fill);
    let column = pixels(h, Rect::new(x, y - 130., 1., 260.));
    let above = column[..130]
        .iter()
        .rev()
        .take_while(|&&p| p == fill)
        .count();
    let below = column[130..].iter().take_while(|&&p| p == fill).count();
    assert!(above > 0 && below > 0 && above < 130 && below < 130);
    above + below
}
#[test]
fn adjacent_settings_advance_by_the_painted_row_height() {
    let (_ws, mut h) =
        mac(r##"{"workbench.colorCustomizations":{"list.hoverBackground":"#ff00ff"}}"##);
    settings(&mut h, "");
    let [size, format, save] =
        ["Font Size", "Format On Save", "Auto Save"].map(|name| h.get(Role::Label, name).rect());
    // Left of both the titles and the description, inside the rounded card.
    let x = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("Editor: "))
        .unwrap()
        .rect()
        .x
        - 7.;
    let first = painted_height(&mut h, size, x);
    let second = painted_height(&mut h, format, x);
    assert_eq!((format.y - size.y).round() as usize, first);
    assert_eq!((save.y - format.y).round() as usize, second);
}
fn caret_visible(h: &mut Desktop, area: Rect) -> bool {
    let width = area.w.round() as usize;
    let image = pixels(h, area);
    let columns = (1..width - 1)
        .filter(|&x| {
            image
                .chunks_exact(width)
                .all(|row| row[x] != row[0] && row[x - 1] == row[0] && row[x + 1] == row[0])
        })
        .count();
    assert!(columns <= 1, "extra marks in a whitespace-only input");
    columns == 1
}
fn off_phase(settings_search: bool) -> bool {
    let (_ws, mut h) = mac(r#"{"editor.cursorBlinking":"solid"}"#);
    if settings_search {
        settings(&mut h, "");
    } else {
        shortcut(&mut h, "cmd-f");
    }
    h.type_text(" ");
    h.settle();
    let r = h.focused().unwrap().rect();
    let area = Rect::new(r.x + 3., r.y + 3., r.w - 6., r.h - 6.);
    assert!(caret_visible(&mut h, area));
    h.advance(Duration::from_millis(600));
    h.frame();
    let visible = caret_visible(&mut h, area);
    h.advance(Duration::from_millis(600));
    h.frame();
    assert!(caret_visible(&mut h, area));
    visible
}
#[test]
#[ignore = "explicit difference suite"]
fn solid_blinking_keeps_settings_search_caret_during_the_find_off_phase() {
    let phases = (off_phase(true), off_phase(false));
    assert!(
        phases == (true, false),
        "[RK-6030] visible carets in Settings and Find at 600ms {phases:?}"
    );
}
fn cursor_styles() -> (Fixture, Desktop) {
    let (ws, mut h) =
        mac(r##"{"workbench.colorCustomizations":{"list.hoverBackground":"#ff00ff"}}"##);
    settings(&mut h, "cursorStyle");
    (ws, h)
}
fn popup(h: &mut Desktop) -> Rect {
    h.click(Role::Label, "line");
    h.settle();
    let last = h.get(Role::Label, "underline-thin").rect();
    point(h, (5., 5.));
    last
}
#[test]
fn hovering_last_enum_option_moves_the_selection_fill() {
    let (_ws, mut h) = cursor_styles();
    let last = popup(&mut h);
    let first = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("line"))
        .map(|e| e.rect())
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap();
    let x = last.right() + 30.;
    let (a, b) = (center(first).1, center(last).1);
    let selected = sample(&mut h, x, a);
    let idle = sample(&mut h, x, b);
    assert_ne!(selected, idle);
    point(&mut h, center(last));
    assert_eq!(sample(&mut h, x, a), idle);
    assert_eq!(sample(&mut h, x, b), selected);
}
#[test]
fn enum_popup_occludes_the_terminal_cursor_style_row() {
    let (_ws, mut h) = cursor_styles();
    let under = h.get(Role::Label, "Terminal Cursor Style").rect();
    let x = under.right() + 180.;
    let y = center(under).1;
    let idle = sample(&mut h, x, y);
    point(&mut h, center(under));
    let hovered = sample(&mut h, x, y);
    assert_ne!(hovered, idle);
    let last = popup(&mut h);
    assert_eq!(sample(&mut h, x, y), idle);
    point(&mut h, center(last));
    assert_eq!(
        sample(&mut h, x, y),
        idle,
        "the enum list must block hover on the row behind it"
    );
}
#[test]
fn workspace_scope_keeps_its_name_when_layout_is_localized() {
    let (ws, mut h) = mac("{}");
    let file = ws.0.join("workspace/.vscode/settings.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, r#"{"editor.fontSize":21}"#).unwrap();
    let module = "vs/workbench/contrib/preferences/browser/settingsEditorSettingIndicators";
    h.app.set_nls_catalog(Arc::new(NlsCatalog::from_contents(
        "pl",
        [(module, [("layout", "Układ")])],
    )));
    h.app
        .apply_settings_jsonc(Some("{}"), Some(r#"{"editor.fontSize":21}"#))
        .unwrap();
    settings(&mut h, "editor.fontSize");
    let indicator = labels(&h);

    let label = indicator
        .windows(2)
        .find(|pair| pair[0].0 == "(Modified in ")
        .map(|pair| pair[1].0.as_str());
    assert_eq!(label, Some("Workspace"));
}
