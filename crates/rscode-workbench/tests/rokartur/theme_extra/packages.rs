use super::{
    extension, mac, pixels, refresh,
    support::{Desktop, Fixture, shortcut, wait_for},
};
use cpui::Key;
use rscode_theme::Rgba8;
use serde_json::{Value, json};
use std::fs;

const LABEL: &str = "Liquid Glass";
const SHELL: Rgba8 = Rgba8::rgba(0x0e1116a6);
const OPAQUE: Rgba8 = Rgba8::rgba(0x0e1116ff);
const GLASS_EDITOR: u32 = 0x183149;
const SETTINGS: &str = r#"{"workbench.colorTheme":"Dark 2026","window.glass.blur":4}"#;

// A declarative extension uses the original shell override and a distinctive
// opaque editor background so rendered previews can be sampled independently.
fn glass(user: &str, defaults: Value) -> (Fixture, Desktop) {
    let (ws, mut h) = mac(user);
    let dir = extension(
        &ws,
        "rscode.liquid-glass",
        json!({
            "themes":[{"id":LABEL,"label":LABEL,"uiTheme":"vs-dark","path":"./theme.json"}],
            "configurationDefaults":defaults
        }),
    );
    fs::write(
        dir.join("theme.json"),
        json!({
            "name":LABEL,"type":"dark","colors":{
                "modernUI.shellBackground":"#0E1116A6",
                "editor.background":"#183149"
            },"tokenColors":[]
        })
        .to_string(),
    )
    .unwrap();
    refresh(&mut h);
    (ws, h)
}
fn assert_preview(h: &mut Desktop) {
    assert_eq!(h.app.active_theme().label, LABEL);
    assert_eq!(h.app.colors.shell_bg, SHELL);
    assert_eq!(h.app.colors.editor_bg.to_rgb_u32(), GLASS_EDITOR);
    let area = h.app.last_layout.editor_rect;
    let rendered = pixels(h, area);
    let bg = rendered
        .iter()
        .filter(|&&p| p & 0xffffff == GLASS_EDITOR)
        .count();
    assert!(bg > rendered.len() / 2, "{bg} editor pixels");
}
fn preview(h: &mut Desktop) {
    shortcut(h, "cmd-k");
    shortcut(h, "cmd-t");
    assert!(h.app.quick_input_open);
    let target = h
        .app
        .quick_input_items()
        .iter()
        .position(|item| item.label == LABEL)
        .unwrap();
    let distance = target as isize - h.app.quick_input_selected as isize;
    for _ in 0..distance.unsigned_abs() {
        h.key(if distance > 0 { Key::Down } else { Key::Up });
        h.settle();
    }
    assert_eq!(h.app.quick_input_selected, target);
    assert_preview(h);
}
#[test]
fn preview_cancel_and_accept_an_installed_translucent_theme() {
    let user = r#"{"window.glass.blur":4}"#;
    let (ws, mut h) = glass(user, json!({}));
    assert_eq!(h.app.active_theme().label, "Dark 2026");
    let original = h.app.colors.clone();
    preview(&mut h);
    h.key(Key::Escape);
    h.settle();
    assert_eq!(h.app.colors, original);
    assert_eq!(
        fs::read_to_string(ws.0.join("User/settings.json")).unwrap(),
        user
    );
    preview(&mut h);
    h.key(Key::Enter);
    h.settle();
    wait_for(&mut h, |a| {
        a.resolved_settings().workbench_color_theme() == a.committed_theme_id
    });
    assert_preview(&mut h);
    assert_eq!(h.app.active_theme_id, h.app.committed_theme_id);
}
#[test]
fn accepting_the_translucent_theme_persists_the_selected_package() {
    let (ws, mut h) = glass(SETTINGS, json!({}));
    assert_eq!(h.app.active_theme().label, "Dark 2026");
    assert!(h.app.commit_theme(LABEL));
    h.frame();
    h.settle();
    assert_preview(&mut h);
    let written: Value =
        serde_json::from_slice(&fs::read(ws.0.join("User/settings.json")).unwrap()).unwrap();
    assert_eq!(written["workbench.colorTheme"], LABEL);
    assert_eq!(written["window.glass.blur"], 4);
}
#[test]
fn customization_during_a_translucent_preview_does_not_commit_the_preview() {
    let (ws, mut h) = glass(SETTINGS, json!({}));
    assert!(h.app.preview_theme(LABEL));
    h.frame();
    h.settle();
    assert_preview(&mut h);
    let updated = r##"{"workbench.colorTheme":"Dark 2026","window.glass.blur":4,"window.glass.opacity":80,"workbench.colorCustomizations":{"editor.background":"#101010"}}"##;
    fs::write(ws.0.join("User/settings.json"), updated).unwrap();
    h.app.apply_settings_jsonc(Some(updated), None).unwrap();
    h.frame();
    h.settle();
    assert_eq!(h.app.colors.editor_bg.to_rgb_u32(), 0x101010);
    assert_eq!(h.app.committed_theme_id, "dark-2026");
    assert_eq!(
        h.app.resolved_settings().workbench_color_theme(),
        "Dark 2026"
    );
}
#[test]
fn null_workspace_shell_restores_the_installed_themes_translucency() {
    let user = r##"{"workbench.colorCustomizations":{"modernUI.shellBackground":"#0E1116FF"}}"##;
    let (_ws, mut h) = glass(user, json!({}));
    assert!(h.app.preview_theme(LABEL));
    assert_eq!(h.app.colors.shell_bg, OPAQUE);
    h.app
        .apply_settings_jsonc(
            Some(user),
            Some(r#"{"workbench.colorCustomizations":{"modernUI.shellBackground":null}}"#),
        )
        .unwrap();
    assert!(h.app.preview_theme(LABEL));
    h.frame();
    h.settle();
    assert_preview(&mut h);
}
