use super::{detail, editor_labels, enter_features, local, package, refresh};
use serde_json::{Value, json};

// Exercise the actual installed extension and its Feature Contributions page.
// Restrict label comparisons to the content after the sub-tab strip.
fn shown(extra: Value) -> Vec<String> {
    let (ws, mut h) = local();
    package(&ws, "test.configuration", "Features", extra);
    refresh(&mut h, 1);
    let id = detail(&mut h, "test.configuration");
    enter_features(&mut h, id);
    let all = editor_labels(&h);
    let strip = all.iter().position(|s| s == "Changelog").unwrap();
    all[strip + 1..].to_vec()
}
fn contains(rows: &[String], s: &str) -> bool {
    rows.iter().any(|row| row == s)
}
#[test]
#[ignore = "explicit difference suite"]
fn inactive_manifest_lists_empty_feature_categories_in_label_order() {
    let labels = shown(
        json!({"main":"./out/extension.js","activationEvents":["onLanguage:yaml"],"contributes":{"commands":[],"colors":[],"iconThemes":[],"grammars":[]}}),
    );
    assert!(
        labels == ["Activation Events", "Colors", "Commands", "Themes"],
        "[RK-4800] inactive extension categories {labels:?}"
    );
}
fn commands() -> Value {
    json!({"contributes":{
        "commands":[{"command":"b.run","title":"Run"},{"command":"a.hidden","title":{"value":"Hidden","original":"Hidden"}}],
        "menus":{"commandPalette":[{"command":"a.hidden","when":"false"}],"editor/title":[{"command":"b.run"},{"command":"c.menuOnly"}]},
        "keybindings":[{"command":"b.run","key":"ctrl+r","mac":"cmd+r","win":"alt+r","linux":"shift+r"},{"command":"d.keyOnly","key":""}]
    }})
}
#[test]
#[ignore = "explicit difference suite"]
fn command_feature_includes_shortcuts_and_menu_context_columns() {
    let mut extra = commands();
    // Isolate the display assertion from object-valued title parsing.
    extra["contributes"]["commands"][1]["title"] = json!("Hidden");
    let rows = shown(extra);
    assert!(contains(&rows, "Hidden"));
    let columns =
        ["ID", "Title", "Keyboard Shortcuts", "Menu Contexts"].map(|s| contains(&rows, s));
    assert!(
        columns == [true; 4],
        "[RK-4803] command feature column visibility {columns:?}"
    );
}
fn config() -> Value {
    json!({"contributes":{"configuration":[
        {"properties":{"z.flag":{"type":"boolean","description":"Flag."}}},
        {"properties":{"a.list":{"type":["array","null"],"markdownDescription":"A *list*."}},
         "allOf":[{"properties":{"m.size":{"type":"number","default":4}}}]}
    ]}})
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_feature_lists_sorted_keys_and_default_column() {
    let rows = shown(config());
    let keys = rows
        .iter()
        .filter(|s| matches!(s.as_str(), "z.flag" | "a.list" | "m.size"))
        .map(String::as_str)
        .collect::<Vec<_>>();
    let columns = ["ID", "Description", "Default"].map(|s| contains(&rows, s));
    assert!(
        columns == [true; 3] && keys == ["a.list", "m.size", "z.flag"],
        "[RK-4805] settings columns {columns:?}, keys {keys:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_feature_lists_combined_go_and_mod_override() {
    let rows = shown(
        json!({"contributes":{"configurationDefaults":{"[go][mod]":{"editor.tabSize":4},"files.eol":"\n"}}}),
    );
    let labels = ["go, mod", "editor.tabSize", "files.eol"].map(|s| contains(&rows, s));
    assert!(
        labels == [true; 3],
        "[RK-4806] combined language override and settings visible {labels:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn snippets_add_an_undeclared_language_to_the_feature_list() {
    let rows = shown(json!({"contributes":{
        "languages":[{"id":"toml","aliases":["TOML"],"extensions":[".toml",".tml"]}],
        "grammars":[{"language":"toml","scopeName":"source.toml","path":"toml.json"},{"scopeName":"source.include","path":"include.json"}],
        "snippets":[{"language":"ini","path":"snippets.json"}]
    }}));
    let languages = rows
        .iter()
        .map(String::as_str)
        .filter(|s| matches!(*s, "toml" | "ini"))
        .collect::<Vec<_>>();
    assert!(
        languages == ["ini", "toml"],
        "[RK-4808] declared and snippet-only languages {languages:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn color_feature_keeps_named_light_default_as_code() {
    let rows = shown(
        json!({"contributes":{"colors":[{"id":"my.background","description":"Background.","defaults":{"dark":"#ff0000","light":"editor.background","highContrast":"#00ff00"}}]}}),
    );
    assert!(
        contains(&rows, "editor.background"),
        "[RK-4809] no editor.background reference in color contribution"
    );
}
fn themes() -> Value {
    json!({"activationEvents":["onStartupFinished"],"contributes":{"themes":[{"label":"Night"}],"productIconThemes":[{"label":"Icons"}]}})
}
#[test]
fn theme_list_shows_night_under_color_themes() {
    let rows = shown(themes());
    assert!(
        rows.windows(2)
            .any(|p| p[0].starts_with("Color Themes") && p[1] == "Night"),
        "[RK-4810] color theme section {rows:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn product_icon_theme_and_startup_event_are_listed() {
    let rows = shown(themes());
    let visible = ["Icons", "onStartupFinished"].map(|s| contains(&rows, s));
    assert!(
        visible == [true, true],
        "[RK-4811] product icon and activation event visible {visible:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn views_feature_lists_locations_in_id_order() {
    let rows = shown(
        json!({"contributes":{"views":{"explorer":[{"id":"z.tree","name":"Tree"}],"test":[{"id":"a.view","name":"View"}]}}}),
    );
    let expected = [
        "ID", "Name", "Where", "a.view", "View", "test", "z.tree", "Tree", "explorer",
    ];
    let relevant = rows
        .iter()
        .map(String::as_str)
        .filter(|s| expected.contains(s))
        .collect::<Vec<_>>();
    assert!(
        relevant == expected,
        "[RK-4812] view locations table {relevant:?}"
    );
}
