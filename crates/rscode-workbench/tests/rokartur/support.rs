use cpui::{Rect, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::{MenuBarVisibility, WorkbenchApp};
use rscode_workspace::Platform;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub type Desktop = Harness<WorkbenchApp>;

pub fn desktop(mut app: WorkbenchApp) -> Desktop {
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts).motion(false), app);
    h.settle();
    h
}

pub fn sample() -> Desktop {
    desktop(WorkbenchApp::with_platform(vec![], Platform::MacOs))
}

pub fn shortcut(h: &mut Desktop, keys: &str) {
    h.shortcut(Shortcut::parse(keys).unwrap());
    h.settle();
}

pub fn label(h: &Desktop, area: Rect, name: &str) -> Rect {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && area.contains(e.center().0, e.center().1))
        .unwrap_or_else(|| panic!("missing {name} inside {area:?}"))
        .rect()
}

pub fn icon(name: &str) -> String {
    VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char(name)
        .unwrap_or_else(|| panic!("missing Codicon {name}"))
        .to_string()
}

pub fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2., rect.y + rect.h / 2.)
}

pub fn classic() -> Desktop {
    let mut app = WorkbenchApp::with_platform(vec![], Platform::WindowsLinux);
    app.menu_bar_visibility = MenuBarVisibility::Classic;
    app.native_menubar_active = false;
    desktop(app)
}

pub struct Fixture(pub PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        // A detached history save may publish its snapshot between read_dir and rmdir.
        let deadline = Instant::now() + Duration::from_secs(1);
        while let Err(error) = fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::DirectoryNotEmpty || Instant::now() >= deadline {
                panic!("cannot remove {}: {error}", self.0.display());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

pub fn wait_for(h: &mut Desktop, ready: impl Fn(&WorkbenchApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(&h.app) {
        assert!(
            Instant::now() < deadline,
            "workspace/search worker timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
    }
    h.settle();
}

pub fn fixture() -> Fixture {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "rscode-rokartur-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    Fixture(dir)
}

pub fn workspace() -> (Fixture, Desktop) {
    let ws = fixture();
    fs::create_dir(ws.0.join("sub")).unwrap();
    fs::write(ws.0.join("a.txt"), "alpha beta\nAlpha\n").unwrap();
    fs::write(ws.0.join("sub/b.txt"), "alphabet alpha\n").unwrap();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 2)
    });
    (ws, h)
}

pub fn search(query: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = workspace();
    shortcut(&mut h, "cmd-shift-f");
    h.type_text(query);
    assert_eq!(h.app.search_view.query, query);
    wait_for(&mut h, |app| !app.search_view.is_searching());
    (ws, h)
}

pub fn open_beta(h: &mut Desktop) {
    let mut results = h.app.last_layout.side_bar_rect.unwrap();
    let file = label(h, results, "a.txt");
    results.h = results.bottom() - file.bottom();
    results.y = file.bottom();
    h.click_at(center(label(h, results, "beta")));
    h.settle();
}

// Extracted from gpui::test command and selection assertions by behavior.py.
pub const VECTORS: &str = include_str!("../../../../scripts/rokartur/behavior-vectors.json");

#[derive(serde::Deserialize)]
struct BindingCase {
    bindings: Vec<(String, String, bool)>,
    steps: Vec<Step>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Step {
    Context {
        context: bool,
    },
    Press {
        key: String,
        waiting: bool,
        command: Option<String>,
    },
}

// Use real, independently observable commands for the upstream mock command handlers.
// The sidebar command changes key1 so the next keystroke observes fresh conditions.
pub fn keyboard_vector(name: &str, id: &str, platform: Platform) {
    use rscode_workspace::CommandId;
    let data: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
    let case: BindingCase = serde_json::from_value(data["keyboard"][name].clone()).unwrap();
    let positive = matches!(case.steps[0], Step::Context { context: true });
    let command_id = |s: &str| match s {
        "simpleCommand" | "myCommand" => CommandId::TOGGLE_SIDEBAR,
        "chordCommand" => CommandId::TOGGLE_PANEL,
        "" => CommandId(""),
        _ => panic!("unmapped upstream command {s}"),
    };
    let modifier = if platform == Platform::MacOs {
        "cmd"
    } else {
        "ctrl"
    };
    let mut app = WorkbenchApp::with_platform(vec![], platform);
    let bindings: Vec<_> = case
        .bindings
        .iter()
        .map(|(keys, command, conditional)| {
            let when = match (conditional, positive) {
                (false, _) => "",
                (true, true) => "sideBarVisible",
                (true, false) => "!sideBarVisible",
            };
            serde_json::json!({
                "key": keys.replace("cmd", modifier),
                "command": command_id(command).0,
                "when": when
            })
        })
        .collect();
    app.apply_user_keybindings_jsonc(Some(serde_json::to_string(&bindings).unwrap()));
    let mut h = desktop(app);
    for step in &case.steps {
        let (key, waiting, command) = match step {
            Step::Press {
                key,
                waiting,
                command,
            } => (key, waiting, command),
            Step::Context { context } => {
                assert_eq!(h.app.side_bar_visible == positive, *context);
                continue;
            }
        };
        let before = (h.app.side_bar_visible, h.app.panel_visible);
        let key = key.replace("cmd", modifier);
        let expected = command.as_deref().map(command_id);
        if key == "backspace" {
            h.key(cpui::Key::Backspace);
            h.settle();
        } else {
            shortcut(&mut h, &key);
        }
        let changed = (
            h.app.side_bar_visible != before.0,
            h.app.panel_visible != before.1,
        );
        let pending = h.app.pending_chord_banner.is_some();
        let toggles = (
            expected == Some(CommandId::TOGGLE_SIDEBAR),
            expected == Some(CommandId::TOGGLE_PANEL),
        );
        assert!(
            changed == toggles && pending == *waiting,
            "[{id}] {key} expected {toggles:?}, got {changed:?}, waiting={pending}"
        );
        if let Some(cmd) = expected {
            assert_eq!(h.app.last_command, Some(cmd));
        }
        if *waiting {
            assert!(
                h.app
                    .pending_chord_banner
                    .as_deref()
                    .unwrap()
                    .ends_with("Waiting for second key of chord...")
            );
        }
    }
}

pub fn selection(h: &Desktop) -> (usize, usize) {
    let all = h.app.active_buffer_entry().unwrap().buffer.selections();
    assert_eq!(all.as_slice().len(), 1);
    let s = all.primary();
    (s.anchor, s.head)
}

pub fn editor(contents: &str) -> Desktop {
    let mut h = sample();
    h.app.open_memory_buffer("a.txt".into(), contents, false);
    h.settle();
    h
}

pub fn caret(h: &Desktop) -> cpui::Rect {
    h.app.last_ime_window_rect().expect("active editor caret")
}

// Measure the first cell at the active zoom and font instead of assuming an advance.
pub fn two_lines() -> (Desktop, impl Fn(f32, f32) -> (f32, f32)) {
    let mut h = editor("hello world\nsecond line");
    let first = caret(&h);
    h.key(cpui::Key::Right);
    h.settle();
    let width = caret(&h).x - first.x;
    let height = h.app.active_editor_settings().render.line_height;
    assert!(width > 0.);
    (h, move |row, col| {
        (first.x + col * width, first.y + (row + 0.5) * height)
    })
}

pub fn goto_line(query: &str) -> Desktop {
    let contents: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    let mut h = editor(&contents);
    shortcut(&mut h, "ctrl-g");
    h.type_text(query);
    h.settle();
    assert_eq!(h.app.quick_input_query, format!(":{query}"));
    assert_eq!(selection(&h), (0, 0));
    h
}
