use super::isolated;
use super::support::{Desktop, Fixture};
use rscode_workbench::EditorTab;
use rscode_workspace::CommandId;

fn active(h: &Desktop) -> Option<&EditorTab> {
    h.app.editor_groups.active_group()?.active_tab_ref()
}

fn open(command: &'static str) -> (Fixture, Desktop) {
    // An empty folder avoids the demo tabs in no-folder headless windows.
    let (ws, mut h, _) = isolated(true, false, "{}");
    assert!(active(&h).is_none());
    h.app.execute_command(CommandId(command));
    h.frame();
    h.settle();
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn playground_opens_the_named_editor() {
    let (_ws, h) = open("workbench.action.showInteractivePlayground");
    let title = active(&h).map(|tab| tab.title.as_str());
    assert!(
        title == Some("Editor Playground"),
        "[RK-4231] active tab after opening the playground {title:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn terminal_startup_opens_a_terminal_editor() {
    let (_ws, mut h, _) = isolated(false, false, r#"{"workbench.startupEditor":"terminal"}"#);
    h.frame();
    h.settle();
    let scheme = active(&h).and_then(|tab| tab.rel_path.to_str()?.split_once(':').map(|(s, _)| s));
    assert!(
        scheme == Some("vscode-terminal"),
        "[RK-4234] startup active tab URI scheme {scheme:?}"
    );
}
