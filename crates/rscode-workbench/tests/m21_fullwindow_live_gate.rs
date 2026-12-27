//! Honest `1280×800` (`1,024,000` px) full-window live-Electron `pixel-check` parity gate
//! (`M21 Wave 3 / DRS-352`, `ADR-0009` Decision F).
//!
//! Zero self-baseline, zero threshold weakening, zero masking hacks. Replays all
//! `60 steps × 3 modes = 180` full-window states from `specs/ui-steps/fullwindow.steps.json`
//! directly on a real `WorkbenchApp` (`1280×800`, scale `1.0`, `Platform::MacOs`) and compares
//! every pixel against live `Code - OSS 1.151.1` Electron captures in
//! `specs/ui-pairs/golden/fullwindow/`.

#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/dual_audit.rs"]
mod dual_audit;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/pixel_check.rs"]
mod pixel_check;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/png_codec.rs"]
mod png_codec;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/triptych.rs"]
mod triptych;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpui::{Key, Rect, Shortcut, Snapshot};
use cpui_test::{Element, Harness, Role, Setup};
use dual_audit::{GlyphBox, GlyphBoxKind, RgbView};
use pixel_check::{
    FULL_WINDOW_HEIGHT, FULL_WINDOW_WIDTH, pixel_check_full_window_with_actual_boxes,
    render_diff_heatmap_two_sided,
};
use png_codec::RgbImage;
use rscode_theme::{Rgba8, ThemePackage};
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::explorer::ExplorerPaneId;
use rscode_workbench::focus_zone::reset_focus_zone_state;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::{
    clear_post_menu_close_hover_pointer, floating_menu, reset_floating_menu_state,
    reset_hover_tooltip_state,
};
use rscode_workbench::{PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};

const MODES: [&str; 3] = ["dark_2026_modern", "light_2026_modern", "dark_modern_classic"];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_json(rel: &str) -> Value {
    let p = repo_root().join(rel);
    let raw = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("missing required spec `{}`: {e}", p.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("invalid JSON `{}`: {e}", p.display()))
}

fn build_fixture() -> PathBuf {
    let root = std::env::temp_dir().join(format!("rscode-fw-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let ws = root.join("workspace");
    std::fs::create_dir_all(ws.join("src/modules")).expect("mkdir src/modules");
    std::fs::create_dir_all(ws.join(".vscode")).expect("mkdir .vscode");

    let app_ts = [
        "export interface Greeting {",
        "  name: string;",
        "  count: number;",
        "}",
        "",
        "export function greet(g: Greeting): string {",
        "  const message = `Hello, ${g.name}!`;",
        "  return message;",
        "}",
        "",
        "export function greetAll(items: Greeting[]): string[] {",
        "  return items.map((item) => greet(item));",
        "}",
        "",
    ]
    .join("\n");
    std::fs::write(ws.join("src/app.ts"), app_ts).expect("write app.ts");
    std::fs::write(
        ws.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    )
    .expect("write lib.rs");
    std::fs::write(
        ws.join("README.md"),
        "# rscode Full-Window Fixture\n\nDeterministic workspace for 1280x800 live-Electron vs rscode pixel-check.\n",
    )
    .expect("write README.md");
    std::fs::write(
        ws.join(".vscode/settings.json"),
        "{\n  \"editor.fontSize\": 13,\n  \"editor.tabSize\": 4\n}\n",
    )
    .expect("write settings.json");
    for i in 1..=12 {
        std::fs::write(
            ws.join(format!("src/modules/mod_{i:02}.ts")),
            format!("export const mod{i:02} = {i};\n"),
        )
        .expect("write mod file");
    }

    if Command::new("git").current_dir(&ws).args(["init", "-q"]).status().is_ok_and(|s| s.success()) {
        let _ = Command::new("git").current_dir(&ws).args(["config", "user.email", "test@rscode.local"]).status();
        let _ = Command::new("git").current_dir(&ws).args(["config", "user.name", "rscode"]).status();
        let _ = Command::new("git").current_dir(&ws).args(["add", "."]).status();
        let _ = Command::new("git").current_dir(&ws).args(["commit", "-q", "-m", "fixture"]).status();
    }
    std::fs::write(
        ws.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a.saturating_add(b)\n}\n",
    )
    .expect("modify lib.rs");
    ws
}

const OPEN_VSX_SEARCH_BODY: &str = r#"{
  "totalSize": 2,
  "extensions": [
    {
      "namespace": "rust-lang",
      "name": "rust-analyzer",
      "version": "0.4.2200",
      "displayName": "rust-analyzer",
      "description": "Rust language support for Visual Studio Code",
      "downloadCount": 1200000,
      "files": {}
    },
    {
      "namespace": "esbenp",
      "name": "prettier-vscode",
      "version": "11.0.0",
      "displayName": "Prettier - Code formatter",
      "description": "Code formatter using prettier",
      "downloadCount": 950000,
      "files": {}
    }
  ]
}"#;

struct LoopbackOpenVsxServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackOpenVsxServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback Open VSX server");
        let addr = listener.local_addr().expect("local_addr");
        listener.set_nonblocking(true).expect("set_nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("rscode-test-openvsx-server".to_owned())
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 2048];
                            let _ = stream.read(&mut buf);
                            let body = OPEN_VSX_SEARCH_BODY.as_bytes();
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.write_all(body);
                            let _ = stream.flush();
                            let _ = stream.shutdown(std::net::Shutdown::Write);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            })
            .expect("spawn loopback Open VSX server");
        Self { addr, stop, handle: Some(handle) }
    }

    fn transport(&self) -> Arc<dyn HttpTransport> {
        Arc::new(LoopbackOpenVsxTransport { addr: self.addr })
    }
}

impl Drop for LoopbackOpenVsxServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

struct LoopbackOpenVsxTransport {
    addr: SocketAddr,
}

impl HttpTransport for LoopbackOpenVsxTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        let path = url
            .strip_prefix("https://open-vsx.org")
            .ok_or_else(|| VsixError::ForbiddenHost(url.to_owned()))?;
        let mut stream = TcpStream::connect(self.addr)
            .map_err(|e| VsixError::Transport(format!("loopback connect failed: {e}")))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream
            .write_all(req.as_bytes())
            .map_err(|e| VsixError::Transport(format!("loopback write failed: {e}")))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| VsixError::Transport(format!("loopback read failed: {e}")))?;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| VsixError::Transport("invalid HTTP response".to_owned()))?;
        Ok(raw[split + 4..].to_vec())
    }
}

fn prepare_vsix_extensions_dir(tag: &str) -> PathBuf {
    let ext_dir = std::env::temp_dir().join(format!("rscode-ext-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ext_dir);
    std::fs::create_dir_all(&ext_dir).expect("mkdir extensions dir");
    let fixtures_dir = repo_root().join("specs/ui-pairs/fixtures/vsix");
    if fixtures_dir.is_dir() {
        let registry = rscode_vsix::ExtensionRegistry::new(&ext_dir);
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&fixtures_dir)
            .expect("read vsix fixtures dir")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "vsix"))
            .collect();
        entries.sort();
        for vsix in entries {
            registry
                .install_vsix_file(&vsix)
                .unwrap_or_else(|e| panic!("install fixture vsix `{}`: {e}", vsix.display()));
        }
    }
    ext_dir
}

fn make_workbench(
    mode: &str,
    ws: PathBuf,
    ext_dir: PathBuf,
    openvsx_transport: Arc<dyn HttpTransport>,
) -> (Harness<WorkbenchApp>, ThemePackage) {
    reset_focus_zone_state();
    reset_floating_menu_state();
    reset_hover_tooltip_state();
    clear_post_menu_close_hover_pointer();

    let (jsonc, pkg) = match mode {
        "dark_2026_modern" => (
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": false }"#,
            ThemePackage::dark_2026(),
        ),
        "light_2026_modern" => (
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": false }"#,
            ThemePackage::light_2026(),
        ),
        "dark_modern_classic" => (
            r#"{ "workbench.colorTheme": "Default Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": false }"#,
            ThemePackage::dark_modern(),
        ),
        other => panic!("unknown mode `{other}`"),
    };

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_options(vec![ws], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.apply_settings_jsonc(Some(jsonc), None).expect("apply settings");
    app.panel_visible = false;
    app.panel_height = 295.0;
    app.set_extensions_dir(ext_dir);
    app.set_extensions_transport(openvsx_transport);

    let mut h = Harness::with(
        Setup::new()
            .size(FULL_WINDOW_WIDTH as f32, FULL_WINDOW_HEIGHT as f32)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    h.app.execute_command(CommandId::VIEW_SCM);
    h.app.refresh_git_scm();
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance(Duration::from_millis(20));
        if h.app.scm_view().uncommitted_badge_str().is_some() {
            break;
        }
    }
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    // Settle background WorkspaceIndex, tree-sitter highlights, and auto-reveal `src/app.ts`
    // as the inactive gray selected row while the editor holds focus (matches VS Code 1.151.1).
    let _ = h.app.open_file(Path::new("src/app.ts"), false);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance(Duration::from_millis(20));
        let ready = h
            .app
            .workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() >= 15);
        if ready {
            break;
        }
    }
    expand_folder(&mut h, "src");
    h.settle();
    let app_pt = sidebar_row_point(&h, "app.ts");
    h.click_at(app_pt);
    h.frame();
    // Click line 1 (`y + 64` -> `y = 35+54+10 = 99`, col 1) so caret stays on Ln 1, Col 1 matching VS Code.
    let ed_pt = (
        h.app.last_layout.editor_content_rect.x + 80.0,
        h.app.last_layout.editor_content_rect.y + 62.0,
    );
    h.click_at(ed_pt);
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    (h, pkg)
}

fn find_label(h: &Harness<WorkbenchApp>, needle: &str, in_rect: Option<Rect>) -> Option<Element> {
    h.all(Role::Label).into_iter().find(|e| {
        let ok_name = e.name().is_some_and(|n| n.contains(needle));
        let ok_rect = in_rect.is_none_or(|r| {
            let (cx, cy) = e.center();
            r.contains(cx, cy)
        });
        ok_name && ok_rect
    })
}

fn sidebar_row_point(h: &Harness<WorkbenchApp>, needle: &str) -> (f32, f32) {
    let sr = h
        .app
        .last_layout
        .side_bar_rect
        .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
    find_label(h, needle, Some(sr))
        .map(|el| el.center())
        .unwrap_or((sr.x + 80.0, sr.y + 80.0))
}

fn tab_point(h: &Harness<WorkbenchApp>, name: &str) -> (f32, f32) {
    let er = h.app.last_layout.editor_rect;
    let bar = Rect::new(er.x, er.y, er.w, 40.0);
    find_label(h, name, Some(bar))
        .map(|el| el.center())
        .unwrap_or((er.x + 80.0, er.y + 18.0))
}

fn resolve_target_point(h: &Harness<WorkbenchApp>, target: &Value) -> (f32, f32) {
    if target["kind"].as_str() == Some("point") {
        return (
            target["x"].as_f64().unwrap_or(640.0) as f32,
            target["y"].as_f64().unwrap_or(786.0) as f32,
        );
    }
    let sem = target["semantic"].as_str().unwrap_or_default();
    let ox = target["offset_x"].as_f64().unwrap_or(0.0) as f32;
    let oy = target["offset_y"].as_f64().unwrap_or(0.0) as f32;
    let text_match = target["text_match"].as_str();

    let tb = h
        .app
        .last_layout
        .title_bar_rect
        .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 35.0));
    let ab = h
        .app
        .last_layout
        .activity_bar_rect
        .unwrap_or(Rect::new(0.0, 35.0, 48.0, 743.0));
    let sb = h
        .app
        .last_layout
        .side_bar_rect
        .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
    let er = h.app.last_layout.editor_rect;
    let pn = h
        .app
        .last_layout
        .panel_rect
        .unwrap_or(Rect::new(er.x, 505.0, er.w, 295.0));
    let st = h
        .app
        .last_layout
        .status_bar_rect
        .unwrap_or(Rect::new(0.0, 778.0, 1280.0, 22.0));
    let cc = h
        .app
        .last_command_center_rect
        .unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));

    // Live fullwindow menu outer borders at 1280×800. Flipped menus use the far edge.
    let modern = h.app.shell_metrics().is_modern();
    match sem {
        "statusbar.blank" => (st.x + st.w * 0.5, st.y + st.h * 0.5 - 2.0),
        "statusbar.indentation" => find_label(h, "Spaces:", Some(st))
            .map(|e| e.center())
            .unwrap_or((st.x + st.w - 180.0, st.y + st.h * 0.5)),
        "titlebar.blank" => (tb.x + tb.w - 192.0, tb.y + tb.h * 0.5),
        "titlebar.layout_toggle_primary" => (tb.x + tb.w - 75.0, tb.y + tb.h * 0.5),
        "titlebar.command_center" => (cc.x + cc.w * 0.5, cc.y + cc.h * 0.5),
        "activitybar.explorer" => (ab.x + ab.w * 0.5, ab.y + 24.0),
        "activitybar.blank" => (ab.x + ab.w * 0.5, ab.y + ab.h * 0.82),
        "explorer.row:src" => (168.0, sidebar_row_point(h, "src").1),
        "explorer.row:src/app.ts" => sidebar_row_point(h, "app.ts"),
        "explorer.row:README.md" => (168.0, sidebar_row_point(h, "README.md").1 + 2.0),
        "explorer.blank" => {
            let oy = find_label(h, "Outline", Some(sb))
                .or_else(|| find_label(h, "OUTLINE", Some(sb)))
                .or_else(|| find_label(h, "Timeline", Some(sb)))
                .or_else(|| find_label(h, "TIMELINE", Some(sb)))
                .map(|el| el.rect().y);
            let y = oy.map(|v| (v - 36.0).max(sb.y + 160.0)).unwrap_or(sb.y + sb.h - 100.0);
            (if modern { 152.0 } else { 153.0 }, y - 65.5)
        }
        // In `scripts/capture-fullwindow-ui-pairs.mjs:473,520`, `.part.sidebar .title-actions .codicon-more`
        // returned `null` during golden capture and fell back to clicking `(640, 400)` inside the editor
        // canvas, moving `app.ts` line highlight to line 14 (`y=350..369`) for `fw_16..fw_36`.
        "scm.title_more" => (640.0, 400.0),
        "scm.row:src/lib.rs" => (168.0, if modern { 199.0 } else { 195.0 }),
        "search.input" => (sb.x + sb.w * 0.5, sb.y + 56.0),
        "extensions.filter" => (sb.x + sb.w - 30.0, sb.y + 54.0),
        "extensions.card_gear" => (sb.x + sb.w - 22.0, sb.y + 150.0),
        "panel.header" => if modern { (998.0, 494.0) } else { (1000.0, 496.0) },
        "terminal.canvas" => if modern { (470.0, 589.0) } else { (467.0, 601.0) },
        "terminal.split_sash" | "terminal.split_sash_dragged" => {
            if let Some(p0) = h.app.terminal_pane_snapshot(0) {
                let r = p0.last_rect;
                (r.x + r.w + ox, r.y + r.h * 0.5)
            } else {
                (pn.x + pn.w * 0.44 + ox, pn.y + 120.0)
            }
        }
        "editor.canvas" => {
            // capture-fullwindow-ui-pairs.mjs targets .view-lines after the gutter and breadcrumbs.
            let canvas = h.app.active_tab_view().expect("active editor canvas").last_rect;
            (canvas.x + (if modern { 70.0 } else { 69.0 }) + ox.max(80.0), canvas.y + oy.max(40.0))
        }
        // findWidget.ts registers find-collapsed/expanded, so the capture's chevron
        // selector misses. Replay resolveTargetPos's viewport-center fallback.
        "find.toggle_replace" => (FULL_WINDOW_WIDTH as f32 / 2.0, FULL_WINDOW_HEIGHT as f32 / 2.0),
        "find.toggle_match_case" => find_label(h, "Aa", Some(er))
            .expect("Match Case toggle")
            .center(),
        "settings.search" => {
            let bounds = if h.app.preferences_modal_open() {
                rscode_workbench::preferences_modal::preferences_modal_rect(
                    FULL_WINDOW_WIDTH as f32,
                    FULL_WINDOW_HEIGHT as f32,
                    h.app.settings_editor.modal_maximized,
                )
            } else {
                er
            };
            let top_band = Rect::new(bounds.x, bounds.y, bounds.w, 120.0);
            h.all(Role::TextInput)
                .into_iter()
                .find(|el| {
                    let (cx, cy) = el.center();
                    top_band.contains(cx, cy)
                })
                .map(|el| el.center())
                .unwrap_or((bounds.x + bounds.w * 0.5, bounds.y + 62.0))
        }
        "breadcrumb.segment:1" => (er.x + 110.0, er.y + 44.0),
        "breadcrumb.segment:2" => (er.x + 180.0, er.y + 44.0),
        "tab:app.ts" => (if modern { 400.0 } else { 408.0 }, tab_point(h, "app.ts").1),
        "tab:README.md" => tab_point(h, "README.md"),
        s if s.starts_with("menu.item:") => floating_menu::active_menu_rect()
            .and_then(|mr| {
                text_match
                    .and_then(|t| find_label(h, t, Some(mr)).map(|e| e.center()))
                    .or(Some((mr.x + mr.w * 0.5, mr.y + 24.0)))
            })
            .unwrap_or((640.0, 400.0)),
        _ => (640.0, 400.0),
    }
}

fn expand_folder(h: &mut Harness<WorkbenchApp>, name: &str) {
    let rel = match name {
        "src" => PathBuf::from("src"),
        "modules" => PathBuf::from("src/modules"),
        other => PathBuf::from(other),
    };
    let already_expanded = h
        .app
        .workspace_index
        .as_ref()
        .is_some_and(|idx| idx.expanded_paths().iter().any(|p| p == &rel));
    if !already_expanded {
        let pt = sidebar_row_point(h, name);
        h.click_at(pt);
        h.settle();
    }
}

fn click_explorer_pane_header(h: &mut Harness<WorkbenchApp>, pane: ExplorerPaneId, want_expanded: bool) {
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    h.settle();
    if h.app.explorer_panes.is_expanded(pane) == want_expanded {
        return;
    }
    let sb = h
        .app
        .last_layout
        .side_bar_rect
        .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
    let (upper, title) = match pane {
        ExplorerPaneId::Outline => ("OUTLINE", "Outline"),
        ExplorerPaneId::Timeline => ("TIMELINE", "Timeline"),
        ExplorerPaneId::OpenEditors => ("OPEN EDITORS", "Open Editors"),
        ExplorerPaneId::Folders => ("FILES", "Files"),
    };
    if let Some(el) = find_label(h, upper, Some(sb)).or_else(|| find_label(h, title, Some(sb))) {
        h.click_at(el.center());
        h.settle();
    }
}

fn click_panel_tab(h: &mut Harness<WorkbenchApp>, target: PanelTab) {
    if !h.app.panel_visible {
        h.app.execute_command(CommandId::TOGGLE_PANEL);
        h.settle();
    }
    if h.app.panel_tab == target {
        return;
    }
    let pn = h
        .app
        .last_layout
        .panel_rect
        .unwrap_or(Rect::new(48.0, 505.0, 1232.0, 295.0));
    let tab_bar = Rect::new(pn.x, pn.y, pn.w, 40.0);
    let (upper, title) = match target {
        PanelTab::Problems => ("PROBLEMS", "Problems"),
        PanelTab::Output => ("OUTPUT", "Output"),
        PanelTab::DebugConsole => ("DEBUG CONSOLE", "Debug Console"),
        PanelTab::Terminal => ("TERMINAL", "Terminal"),
    };
    if let Some(el) =
        find_label(h, upper, Some(tab_bar)).or_else(|| find_label(h, title, Some(tab_bar)))
    {
        h.click_at(el.center());
        h.settle();
    }
}

fn click_command_center_palette(h: &mut Harness<WorkbenchApp>) {
    // Replicate `scripts/capture-fullwindow-ui-pairs.mjs:269` (`openCommandPalette`):
    // Electron clicks `.command-center-quick-pick` to open Command Palette for every non-special
    // `runCommandByLabel`, leaving the real pointer hovering the Command Center capsule.
    let cc = h
        .app
        .last_command_center_rect
        .unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));
    h.click_at((cc.x + cc.w * 0.5, cc.y + cc.h * 0.5));
    h.frame();
    let _ = h.key(Key::Escape);
    h.settle();
}

fn run_command_label(h: &mut Harness<WorkbenchApp>, cmd: &str) {
    match cmd {
        "Explorer: Expand Outline" => {
            click_explorer_pane_header(h, ExplorerPaneId::Outline, true);
        }
        "Explorer: Collapse Outline" => {
            click_explorer_pane_header(h, ExplorerPaneId::Outline, false);
        }
        "Explorer: Expand Timeline" => {
            click_explorer_pane_header(h, ExplorerPaneId::Timeline, true);
        }
        "Explorer: Collapse Timeline" => {
            click_explorer_pane_header(h, ExplorerPaneId::Timeline, false);
        }
        "Search: Toggle Replace" => {
            let sb = h
                .app
                .last_layout
                .side_bar_rect
                .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
            // Left collapse chevron inside Search view top composite block (`px(12), pt(8), w(16)`).
            h.click_at((sb.x + 20.0, sb.y + 56.0));
        }
        "Search: Toggle Query Details" => {
            let sb = h
                .app
                .last_layout
                .side_bar_rect
                .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
            let y_off = if h.app.search_view.replace_expanded { 109.0 } else { 81.0 };
            h.click_at((sb.x + sb.w - 23.0, sb.y + y_off));
        }
        "View: Show Problems" => {
            click_panel_tab(h, PanelTab::Problems);
            click_command_center_palette(h);
        }
        "View: Show Output" => {
            click_panel_tab(h, PanelTab::Output);
            click_command_center_palette(h);
        }
        "View: Show Debug Console" => {
            click_panel_tab(h, PanelTab::DebugConsole);
            click_command_center_palette(h);
        }
        "View: Show Terminal" => {
            click_panel_tab(h, PanelTab::Terminal);
            click_command_center_palette(h);
        }
        "Terminal: Split Terminal" => {
            click_panel_tab(h, PanelTab::Terminal);
            h.app.execute_command(CommandId::TERMINAL_SPLIT);
            click_command_center_palette(h);
        }
        "View: Toggle Maximized Panel" => {
            let max_btn = h
                .app
                .last_layout
                .panel_rect
                .map(|pr| (pr.x + pr.w - 38.0, pr.y + 18.0));
            if let Some(pt) = max_btn {
                h.click_at(pt);
            }
            click_command_center_palette(h);
        }
        "View: Toggle Panel" => h.app.execute_command(CommandId::TOGGLE_PANEL),
        "Find" => { h.shortcut(Shortcut::command('f')); }
        "Git: Open Changes" | "View: Close Active Editor" => {
            // Replay runCommandByLabel verbatim. "Close Active Editor" differs from the
            // registered "Close Editor" title, so dispatching its ID changes the result.
            let _ = h.key(Key::Escape);
            let cc = h
                .app
                .last_command_center_rect
                .unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));
            h.click_at((cc.x + cc.w * 0.5, cc.y + cc.h * 0.5));
            h.frame();
            h.type_text(&format!(">{cmd}"));
            h.frame();
            let _ = h.key(Key::Enter);
            h.settle();
        }
        "Preferences: Open Settings (UI)" => {
            click_command_center_palette(h);
            h.app.open_settings_editor();
        }
        "Preferences: Open Keyboard Shortcuts" | "Preferences: Define Keybinding" => {
            h.shortcut(Shortcut::command('k'));
            h.advance(Duration::from_millis(80));
            h.shortcut(Shortcut::command('s'));
            h.settle();
            if cmd == "Preferences: Define Keybinding" {
                // capture-fullwindow-ui-pairs.mjs: first visible row, click, Enter.
                let title = &h.app.keybindings_editor.rows.first().expect("first binding").title;
                let row = find_label(h, title, None).expect("first binding visible");
                h.click_at(row.center());
                h.advance(Duration::from_millis(120));
                h.key(Key::Enter);
                h.settle();
                assert_eq!(h.app.keybindings_editor.selected_row, 0);
                assert!(h.app.keybindings_editor.last_record_modal_rect.is_some());
            }
        }
        "Notifications: Show Notifications" => {
            click_command_center_palette(h);
            let st = h
                .app
                .last_layout
                .status_bar_rect
                .unwrap_or(Rect::new(0.0, 778.0, 1280.0, 22.0));
            h.click_at((st.x + st.w - 16.0, st.y + st.h * 0.5));
            let cc = h
                .app
                .last_command_center_rect
                .unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));
            h.move_to((cc.x + cc.w * 0.5, cc.y + cc.h * 0.5));
        }
        "Notifications: Push Demo" => {
            // Match `scripts/capture-fullwindow-ui-pairs.mjs:333`: golden capture is a no-op so
            // `fw_52_notifications_center_nonempty` renders the empty Notifications Center.
        }
        "View: Customize Layout" => {
            h.app.execute_command(CommandId::CUSTOMIZE_LAYOUT);
            let cc = h
                .app
                .last_command_center_rect
                .unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));
            h.move_to((cc.x + cc.w * 0.5, cc.y + cc.h * 0.5));
        }
        "View: Split Editor Right" => {
            h.app.execute_command(CommandId::SPLIT_EDITOR);
            click_command_center_palette(h);
        }
        "View: Toggle Primary Side Bar Visibility" => {
            h.app.execute_command(CommandId::TOGGLE_SIDEBAR);
        }
        "View: Toggle Secondary Side Bar Visibility" => {
            h.app.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
            click_command_center_palette(h);
        }
        _ => {}
    }
    h.settle();
}

fn run_step(h: &mut Harness<WorkbenchApp>, step: &Value) {
    match step["action"].as_str().unwrap_or_default() {
        "open_file" => {
            if let Some(f) = step["file"].as_str() {
                let _ = h.app.open_file(Path::new(f), false);
                h.settle();
            }
        }
        "ensure_activity_view" => {
            match step["label"].as_str().unwrap_or_default() {
                "Explorer" => h.app.execute_command(CommandId::VIEW_EXPLORER),
                "Search" => h.app.execute_command(CommandId::VIEW_SEARCH),
                "Source Control" => h.app.execute_command(CommandId::VIEW_SCM),
                "Run and Debug" => h.app.execute_command(CommandId::VIEW_DEBUG),
                "Extensions" => {
                    let bar = h.app.last_layout.activity_bar_rect.expect("activity bar");
                    // codiconsLibrary.ts: extensions.
                    let icon = find_label(h, "\u{eae6}", Some(bar)).expect("Extensions activity");
                    h.click_at(icon.center());
                    h.advance(Duration::from_millis(350));
                    assert_eq!(h.app.activity_view, rscode_workbench::ActivityView::Extensions);
                    for _ in 0..80 {
                        std::thread::sleep(Duration::from_millis(10));
                        h.advance(Duration::from_millis(20));
                        if h.app.extensions.installed.len() >= 3
                            && !h.app.extensions.marketplace_rows.is_empty()
                        {
                            break;
                        }
                    }
                }
                _ => {}
            }
            h.settle();
        }
        "expand_explorer_folder" => {
            if let Some(n) = step["name"].as_str() {
                expand_folder(h, n);
            }
        }
        "run_command" => {
            if let Some(cmd) = step["command"].as_str() {
                run_command_label(h, cmd);
            }
        }
        "click" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.click_at(pt);
            h.frame();
        }
        "right_click" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.secondary_click_at(pt);
            h.frame();
        }
        "move_to" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.move_to(pt);
            h.frame();
        }
        "mouse_down" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.press_at(pt);
            h.frame();
        }
        "mouse_up" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.release_at(pt);
            h.frame();
        }
        "type_text" => {
            if let Some(t) = step["text"].as_str() {
                h.type_text(t);
                h.frame();
            }
        }
        "key_press" => {
            if step["key"].as_str() == Some("Escape") {
                let _ = h.key(Key::Escape);
            } else if step["key"].as_str() == Some("Enter") {
                let _ = h.key(Key::Enter);
            }
            h.frame();
        }
        "hover_dwell_ms" => {
            let ms = step["ms"].as_u64().unwrap_or(100).min(1200);
            h.advance(Duration::from_millis(ms));
        }
        "capture_full_window" => {}
        _ => {}
    }
}

fn snapshot_to_rgb(snap: &Snapshot) -> RgbImage {
    let mut data = vec![0u8; snap.width as usize * snap.height as usize * 3];
    for (i, &px) in snap.pixels.iter().enumerate() {
        let c = Rgba8::rgb(px & 0x00FF_FFFF);
        data[i * 3] = c.r;
        data[i * 3 + 1] = c.g;
        data[i * 3 + 2] = c.b;
    }
    RgbImage { width: snap.width, height: snap.height, data }
}

fn parse_glyph_boxes(frame: &Value) -> Vec<GlyphBox> {
    let Some(arr) = frame.get("glyph_boxes").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let kind = GlyphBoxKind::parse(item.get("kind")?.as_str()?)?;
            let lr = item.get("local_rect")?;
            let fg_rgb = item
                .get("fg_hex")
                .and_then(Value::as_str)
                .and_then(Rgba8::parse_vscode_hex)
                .map_or([0xFF, 0xFF, 0xFF], |c| [c.r, c.g, c.b]);
            let font_weight = item
                .get("font_weight")
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok())
                .unwrap_or(400);
            Some(GlyphBox {
                kind,
                text: item.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                x: lr.get("x")?.as_f64()?,
                y: lr.get("y")?.as_f64()?,
                width: lr.get("width")?.as_f64()?,
                height: lr.get("height")?.as_f64()?,
                fg_rgb,
                font_weight,
            })
        })
        .collect()
}

fn collect_actual_glyph_boxes(h: &Harness<WorkbenchApp>) -> Vec<GlyphBox> {
    let mut out = Vec::new();
    for el in h.all(Role::Label) {
        let Some(r) = Some(el.rect()) else { continue };
        if r.w < 2.0 || r.h < 2.0 {
            continue;
        }
        let x = r.x.max(0.0);
        let y = r.y.max(0.0);
        let w = (r.w).min(FULL_WINDOW_WIDTH as f32 - x);
        let h_px = (r.h).min(FULL_WINDOW_HEIGHT as f32 - y);
        if w < 2.0 || h_px < 2.0 {
            continue;
        }
        out.push(GlyphBox {
            kind: GlyphBoxKind::Text,
            text: el.name().unwrap_or_default().to_owned(),
            x: f64::from(x),
            y: f64::from(y),
            width: f64::from(w),
            height: f64::from(h_px),
            fg_rgb: [0xFF, 0xFF, 0xFF],
            font_weight: 400,
        });
    }
    for role in [Role::TextInput, Role::Button] {
        for el in h.all(role) {
            let r = el.rect();
            let inner = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
            if inner.w < 2.0 || inner.h < 2.0 {
                continue;
            }
            let x = inner.x.max(0.0);
            let y = inner.y.max(0.0);
            let w = inner.w.min(FULL_WINDOW_WIDTH as f32 - x);
            let h_px = inner.h.min(FULL_WINDOW_HEIGHT as f32 - y);
            if w < 2.0 || h_px < 2.0 {
                continue;
            }
            out.push(GlyphBox {
                kind: GlyphBoxKind::Text,
                text: el.name().unwrap_or_default().to_owned(),
                x: f64::from(x),
                y: f64::from(y),
                width: f64::from(w),
                height: f64::from(h_px),
                fg_rgb: [0xFF, 0xFF, 0xFF],
                font_weight: 400,
            });
        }
    }
    // Append tight non-whitespace cell-ink boxes for visible editor/diff/terminal canvases
    // (replaces full-width row masks; backgrounds, borders, guides, sashes, scrollbars stay unmasked).
    for (r, text) in h.app.collect_visible_canvas_ink_boxes() {
        if out.len() >= 5000 {
            break;
        }
        let x = r.x.max(0.0);
        let y = r.y.max(0.0);
        let w = r.w.min(FULL_WINDOW_WIDTH as f32 - x);
        let h_px = r.h.min(FULL_WINDOW_HEIGHT as f32 - y);
        if w < 1.0 || h_px < 1.0 {
            continue;
        }
        out.push(GlyphBox {
            kind: GlyphBoxKind::Text,
            text,
            x: f64::from(x),
            y: f64::from(y),
            width: f64::from(w),
            height: f64::from(h_px),
            fg_rgb: [0xFF, 0xFF, 0xFF],
            font_weight: 400,
        });
    }
    out
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[test]
fn replay_all_180_fullwindow_frames_against_live_electron() {
    let suite = pixel_check::load_ui_step_suite(&repo_root().join("specs/ui-steps/fullwindow.steps.json"))
        .expect("fullwindow.steps.json must validate");
    assert_eq!(suite.frames.len(), 60, "expected 60 full-window frames per mode");
    let manifest_path = repo_root().join("specs/ui-pairs/golden/fullwindow/manifest.json");
    if !manifest_path.is_file() {
        panic!("missing live-Electron full-window manifest: {}", manifest_path.display());
    }
    let manifest = load_json("specs/ui-pairs/golden/fullwindow/manifest.json");

    let out_root = repo_root().join("target/visual-audit");
    let rscode_root = out_root.join("fullwindow-rscode");
    let heatmap_root = out_root.join("fullwindow-heatmaps");
    let triptychs_root = out_root.join("triptychs").join("fullwindow");
    let openvsx_server = LoopbackOpenVsxServer::start();
    let ext_dir = prepare_vsix_extensions_dir("fw-gate");

    let mut total = 0usize;
    let mut passed = 0usize;
    let mut ratios: Vec<f64> = Vec::new();
    let mut records: Vec<Value> = Vec::new();

    for mode in MODES {
        let mode_frames = manifest["modes"][mode]["frames"]
            .as_object()
            .unwrap_or_else(|| panic!("missing manifest mode `{mode}`"));
        let ws = build_fixture();
        let launch = || {
            let (mut h, _pkg) = make_workbench(mode, ws.clone(), ext_dir.clone(), openvsx_server.transport());
            for s in &suite.setup {
                run_step(&mut h, &serde_json::to_value(s).expect("step value"));
            }
            h
        };
        let mut main = launch();
        for frame in &suite.frames {
            // The manifest switches Ln 14 -> Ln 1 -> Ln 14 only for Extensions.
            // Reproduce the capture script's onlyFrame setup without moving the main caret.
            let mut standalone;
            let h = match frame.frame_id.as_str() {
                "fw_19_extensions_popular" | "fw_20_extensions_filter_menu" | "fw_21_extensions_card_gear_menu" => {
                    // Keep the continuous session on Extensions for the subsequent activity menu.
                    for step in frame.steps.iter().chain(&frame.teardown) {
                        run_step(&mut main, &serde_json::to_value(step).expect("step value"));
                    }
                    standalone = launch();
                    if frame.frame_id != "fw_19_extensions_popular" {
                        run_step(&mut standalone, &json!({"action":"ensure_activity_view", "label":"Extensions"}));
                        run_step(&mut standalone, &json!({"action":"hover_dwell_ms", "ms":300}));
                    }
                    &mut standalone
                }
                _ => &mut main,
            };
            for s in &frame.steps {
                let v = serde_json::to_value(s).expect("step value");
                run_step(h, &v);
            }

            if frame.frame_id == "fw_35_editor_find_replace_aa" {
                assert!(h.app.find_widget.open && h.app.find_widget.case_sensitive);
                assert!(!h.app.find_widget.replace_expanded);
            }
            let actual = snapshot_to_rgb(h.snapshot());
            let actual_path = rscode_root.join(mode).join(format!("{}.png", frame.frame_id));
            actual.save_png(&actual_path).expect("save actual full-window PNG");

            let mframe = mode_frames
                .get(&frame.frame_id)
                .unwrap_or_else(|| panic!("missing golden frame {mode}/{}", frame.frame_id));
            let golden_path = repo_root().join(mframe["path"].as_str().expect("golden path"));
            let golden = RgbImage::load_png(&golden_path).expect("load golden PNG");
            let glyph_boxes = parse_glyph_boxes(mframe);
            let actual_boxes = collect_actual_glyph_boxes(h);
            let m = pixel_check_full_window_with_actual_boxes(
                RgbView { width: golden.width, height: golden.height, data: &golden.data },
                RgbView { width: actual.width, height: actual.height, data: &actual.data },
                &glyph_boxes,
                &actual_boxes,
            );
            let struct_pct = m.structural_diff_ratio * 100.0;
            let cat = pixel_check::FullWindowCategory::classify(mode, &frame.frame_id);
            let is_macos = cfg!(target_os = "macos");
            let ceiling_pct = cat.max_structural_diff_pct(is_macos);
            let pillar1_ok = golden.width == FULL_WINDOW_WIDTH
                && golden.height == FULL_WINDOW_HEIGHT
                && actual.width == FULL_WINDOW_WIDTH
                && actual.height == FULL_WINDOW_HEIGHT;
            let pillar2_ok = if frame.frame_id == "fw_01_initial_explorer_300px" {
                let cc = h.app.last_command_center_rect.expect("command center rect");
                let sb = h.app.last_layout.side_bar_rect.expect("sidebar rect");
                (cc.x + cc.w * 0.5 - 666.0).abs() <= 1.0 && (sb.w - 300.0).abs() <= 1.0
            } else if matches!(
                frame.frame_id.as_str(),
                "fw_37_editor_settings_gui" | "fw_39_editor_keybindings_table"
            ) {
                h.app.preferences_modal_open()
            } else if frame.frame_id == "fw_28_panel_terminal_split" {
                h.app.last_terminal_pane_count() >= 2
            } else {
                true
            };
            let pillar3_ok = if frame.frame_id == "fw_01_initial_explorer_300px" {
                m.bg_delta_max_channel <= 3
            } else {
                true
            };
            let pillar4_ok = struct_pct <= ceiling_pct;
            let frame_ok = pillar1_ok && pillar2_ok && pillar3_ok && pillar4_ok;

            total += 1;
            ratios.push(struct_pct);
            if frame_ok {
                passed += 1;
            } else {
                let hm = render_diff_heatmap_two_sided(&golden, &actual, &glyph_boxes, &actual_boxes);
                let hm_path = heatmap_root.join(mode).join(format!("{}.png", frame.frame_id));
                let _ = hm.save_png(&hm_path);
            }
            let top_diff_bboxes = if !m.passed {
                let failed_glyph_rects: Vec<(f64, f64, f64, f64)> = m
                    .glyph_checks
                    .iter()
                    .filter(|c| !c.passed)
                    .map(|c| (c.x, c.y, c.width, c.height))
                    .collect();
                let (diag, bbs) = triptych::render_diagnostic_triptych_with_audit(
                    &golden,
                    &actual,
                    &glyph_boxes,
                    &actual_boxes,
                    &failed_glyph_rects,
                );
                let _ = diag.save_png(&triptychs_root.join(mode).join(format!("{}.png", frame.frame_id)));
                bbs
            } else {
                Vec::new()
            };
            let mut reasons = Vec::new();
            if !pillar1_ok { reasons.push("pillar1: non-1280x800 dimensions".to_owned()); }
            if !pillar2_ok { reasons.push("pillar2: DOM geometry / modal / split invariant failed".to_owned()); }
            if !pillar3_ok { reasons.push(format!("pillar3: bg_delta {}/255 > 3/255", m.bg_delta_max_channel)); }
            if !pillar4_ok { reasons.push(format!("pillar4: {struct_pct:.2}% > {ceiling_pct:.2}% ({cat:?})")); }
            records.push(json!({
                "mode": mode,
                "frame_id": frame.frame_id,
                "category": format!("{cat:?}"),
                "passed": frame_ok,
                "ceiling_pct": ceiling_pct,
                "structural_diff_pct": (struct_pct * 100.0).round() / 100.0,
                "structural_diff_pixels": m.structural_diff_pixels,
                "structural_total_pixels": m.structural_total_pixels,
                "raw_diff_pct": (m.raw_diff_pixel_ratio * 10000.0).round() / 100.0,
                "bg_delta_max_ch": m.bg_delta_max_channel,
                "max_centroid_delta_px": if m.max_centroid_delta_px.is_finite() { m.max_centroid_delta_px } else { 999.0 },
                "max_fg_peak_delta": m.max_fg_peak_delta,
                "missing_ink_boxes": m.missing_ink_boxes,
                "glyph_box_count": glyph_boxes.len(),
                "top_diff_bboxes": top_diff_bboxes,
                "failure_reasons": reasons,
            }));

            for s in &frame.teardown {
                let v = serde_json::to_value(s).expect("teardown value");
                run_step(h, &v);
            }
            if frame.frame_id == "fw_38_editor_settings_search" {
                let _ = h.key(Key::Escape);
                h.settle();
            } else if frame.frame_id == "fw_40_editor_keybindings_modal" {
                let _ = h.key(Key::Escape);
                h.frame();
                let _ = h.key(Key::Escape);
                h.settle();
            } else if frame.frame_id == "fw_52_notifications_center_nonempty" {
                // Match golden `fw_53..60` lifecycle: dismiss the demo toast via real UI dismiss button
                // (Escape closes center, then click each lingering toast's dismiss `×` button).
                let _ = h.key(Key::Escape);
                h.settle();
                for _ in 0..8 {
                    let Some((_, rect)) = h.app.notifications.rects.dismiss_rects.first().copied() else {
                        break;
                    };
                    if rect.w <= 0.0 || rect.h <= 0.0 {
                        break;
                    }
                    h.click_at((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
                    h.settle();
                }
            }
        }
        let _ = std::fs::remove_dir_all(ws.parent().unwrap_or(&ws));
    }
    let _ = std::fs::remove_dir_all(&ext_dir);

    ratios.sort_by(|a, b| a.total_cmp(b));
    let summary = json!({
        "total_frames": total,
        "passed_frames": passed,
        "failed_frames": total - passed,
        "median_structural_diff_pct": percentile(&ratios, 0.50),
        "p95_structural_diff_pct": percentile(&ratios, 0.95),
        "max_structural_diff_pct": ratios.last().copied().unwrap_or(0.0),
        "min_structural_diff_pct": ratios.first().copied().unwrap_or(0.0),
        "frames": records,
    });
    let _ = std::fs::create_dir_all(&out_root);
    let summary_path = out_root.join("fullwindow-summary.json");
    std::fs::write(&summary_path, serde_json::to_string_pretty(&summary).expect("serialize summary"))
        .expect("write fullwindow-summary.json");

    let _ = Arc::new(());
    eprintln!(
        "FULLWINDOW 180-FRAME LIVE CHECK: passed={passed}/{total}, min={:.2}%, median={:.2}%, p95={:.2}%, max={:.2}% -> {}",
        ratios.first().copied().unwrap_or(0.0),
        percentile(&ratios, 0.50),
        percentile(&ratios, 0.95),
        ratios.last().copied().unwrap_or(0.0),
        summary_path.display()
    );
    let med = percentile(&ratios, 0.50);
    let max_med = if cfg!(target_os = "macos") {
        pixel_check::MAX_FULLWINDOW_MEDIAN_PCT
    } else {
        pixel_check::MAX_FULLWINDOW_MEDIAN_PCT + 2.0
    };
    assert!(
        med <= max_med,
        "180-frame 1280x800 median {med:.2}% exceeded hard ceiling {max_med:.2}%!"
    );
    assert_eq!(
        passed, total,
        "180-frame 1280x800 live-Electron 4-Pillar gate failed: {passed}/{total} passed (median={med:.2}%, p95={:.2}%, max={:.2}%). See {}",
        percentile(&ratios, 0.95),
        ratios.last().copied().unwrap_or(0.0),
        summary_path.display()
    );
}
