use super::{
    labels, mac, pixels, preferences,
    support::{Desktop, Fixture, center, shortcut},
    type_filter,
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::keybindings_editor::KeybindingsEditorAction;
use rscode_workspace::{CommandId, KeyChord, Platform, nls::NlsCatalog};
use serde_json::json;
use std::sync::Arc;

fn open(h: &mut Desktop) {
    h.app.open_keybindings_editor();
    h.frame();
    h.settle();
    assert!(h.app.keybindings_editor.modal_open);
}
fn recorder(h: &mut Desktop) {
    open(h);
    type_filter(h, "copy");
    let copy = CommandId("editor.action.clipboardCopyAction");
    h.app
        .apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(copy, None));
    h.frame();
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_some());
}
fn chord(h: &Desktop) -> Option<KeyChord> {
    h.app
        .keybindings_editor
        .recording
        .as_ref()
        .unwrap()
        .current_chord()
}
fn modifiers(h: &mut Desktop, command: bool, shift: bool) {
    h.ctx.input.command = command;
    h.ctx.input.shift = shift;
    h.frame();
    h.settle();
}
fn held() -> (Fixture, Desktop) {
    let (ws, mut h) = preferences(Platform::WindowsLinux, "{}");
    recorder(&mut h);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn keyboard_table_columns_show_dividers_under_reduced_motion() {
    let (_ws, mut h) = mac("{}");
    open(&mut h);
    let mut stripes = vec![];
    for value in ["off", "on"] {
        h.app
            .apply_settings_jsonc(
                Some(&json!({"workbench.reduceMotion":value}).to_string()),
                None,
            )
            .unwrap();
        h.frame();
        h.settle();
        let mut borders = vec![];
        for name in ["Keybinding", "When", "Source"] {
            let row = h.get(Role::Label, name).rect();
            let area = Rect::new(row.x - 15., row.y, 10., row.h);
            let image = pixels(&mut h, area);
            let stripe = (1..9).any(|x| {
                image
                    .as_chunks::<10>()
                    .0
                    .iter()
                    .all(|line| line[x] != line[0] && line[x] != line[9])
            });
            borders.push(stripe);
        }
        stripes.push(borders);
    }
    assert!(
        stripes == [[false; 3], [true; 3]],
        "[RK-6040] column dividers with reduceMotion off and on {stripes:?}"
    );
}
#[test]
fn a_lone_command_modifier_is_replaced_by_the_next_keystroke() {
    let (_ws, mut h) = mac("{}");
    recorder(&mut h);
    modifiers(&mut h, true, false);
    shortcut(&mut h, "cmd-k");
    modifiers(&mut h, false, false);
    assert_eq!(
        chord(&h),
        Some(KeyChord::parse_for_platform("cmd+k", Platform::MacOs).unwrap())
    );
    modifiers(&mut h, true, false);
    shortcut(&mut h, "ctrl-j");
    modifiers(&mut h, false, false);
    assert_eq!(
        chord(&h),
        Some(KeyChord::parse_for_platform("cmd+k ctrl+j", Platform::MacOs).unwrap())
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn control_and_shift_appear_while_held_in_the_recorder() {
    let (_ws, mut h) = held();
    let mut visible = vec![];
    for shift in [false, true] {
        modifiers(&mut h, true, shift);
        visible.push(
            h.app
                .keybindings_editor
                .recording
                .as_ref()
                .unwrap()
                .captured_display
                .to_lowercase(),
        );
    }
    assert!(
        visible == ["ctrl", "ctrl+shift"],
        "[RK-6042] modifier-only previews on the Windows/Linux keymap {visible:?}"
    );
}
#[test]
fn releasing_modifiers_does_not_erase_the_control_shift_chord() {
    let (_ws, mut h) = held();
    modifiers(&mut h, true, false);
    modifiers(&mut h, true, true);
    shortcut(&mut h, "ctrl-shift-k");
    let expected = KeyChord::parse_for_platform("ctrl+shift+k", Platform::WindowsLinux).unwrap();
    assert_eq!(chord(&h), Some(expected));
    modifiers(&mut h, false, false);
    assert_eq!(chord(&h), Some(expected));
}
fn conflict(count: usize, translated: bool) -> Vec<String> {
    let (_ws, mut h) = mac("{}");
    if translated {
        let catalog = NlsCatalog::from_contents(
            "pl",
            [(
                "vs/workbench/contrib/preferences/browser/keybindingWidgets",
                [
                    ("defineKeybinding.oneExists", "Skrót ma jedno polecenie"),
                    (
                        "defineKeybinding.existing",
                        "Liczba poleceń ze skrótem: {0}",
                    ),
                ],
            )],
        );
        h.app.set_nls_catalog(Arc::new(catalog));
    }
    let rules = [
        CommandId::SAVE,
        CommandId::SHOW_COMMANDS,
        CommandId::QUICK_OPEN,
    ]
    .into_iter()
    .take(count)
    .map(|id| json!({"key":"ctrl+k ctrl+s","command":id.0,"when":"editorFocus"}))
    .collect::<Vec<_>>();
    h.app
        .apply_user_keybindings_jsonc(Some(json!(rules).to_string()));
    recorder(&mut h);
    shortcut(&mut h, "ctrl-k");
    shortcut(&mut h, "ctrl-s");
    assert_eq!(
        chord(&h),
        Some(KeyChord::parse_for_platform("ctrl+k ctrl+s", Platform::MacOs).unwrap())
    );
    let rec = h.app.keybindings_editor.recording.as_ref().unwrap();
    assert_eq!(rec.conflicts.len(), count);
    if count != 0 {
        assert!(rec.conflicts.iter().any(|r| r.command == CommandId::SAVE));
    }
    labels(&h)
        .into_iter()
        .map(|(s, _)| s)
        .filter(|s| {
            s.contains("have this keybinding")
                || s.starts_with("Skrót")
                || s.starts_with("Liczba poleceń")
        })
        .collect()
}
#[test]
#[ignore = "explicit difference suite"]
fn recorder_localizes_one_existing_command() {
    assert!(conflict(0, true).is_empty());
    let actual = conflict(1, true);
    assert!(
        actual == ["Skrót ma jedno polecenie"],
        "[RK-6043] single conflict link {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn recorder_substitutes_count_in_polish_conflict_text() {
    let actual = conflict(3, true);
    assert!(
        actual == ["Liczba poleceń ze skrótem: 3"],
        "[RK-6044] three-command conflict link {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn recorder_uses_the_plural_english_conflict_text_without_a_pack() {
    let actual = conflict(2, false);
    assert!(
        actual == ["2 existing commands have this keybinding"],
        "[RK-6045] two-command conflict link {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn empty_define_keybinding_input_paints_a_centered_one_pixel_caret() {
    let (_ws, mut h) = mac("{}");
    recorder(&mut h);
    let prompt = h
        .get(
            Role::Label,
            "Press desired key combination and then press ENTER.",
        )
        .rect();
    let x = center(prompt).0.round();
    let band = Rect::new(x - 30., prompt.bottom() + 17., 60., 12.);
    let image = pixels(&mut h, band);
    let caret = (1..59)
        .filter(|&column| {
            image.as_chunks::<60>().0.iter().all(|line| {
                line[column] != line[0]
                    && line[column + 1] == line[0]
                    && line[column - 1] == line[0]
            })
        })
        .collect::<Vec<_>>();
    shortcut(&mut h, "cmd-k");
    assert!(chord(&h).is_some());
    assert!(
        caret.len() == 1 && caret[0].abs_diff(30) <= 1,
        "[RK-6046] one-pixel caret columns across Define input center {caret:?}"
    );
}
