//! Fixture-only desktop startup and offscreen input isolation.
use super::{Duration, Harness, Path, PathBuf, Rect, Result, WorkbenchApp, theme};
use cpui::{App, AppControl, Frame, Ui, Window};
use cpui_test::{Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_paint,
};
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::path::Component;

// cpui falls back to the OS clipboard even in a headless frame. Supply a local
// value before every UI pass, including when a click hits an unexpected pane.
pub(super) struct ReplayApp {
    pub(super) workbench: WorkbenchApp,
    pub(super) clipboard: String,
    pub(super) wheel_point: Option<(f32, f32)>,
    pub(super) wheel_clip: Option<Rect>,
}

// The fixture is ASCII, so the status bar's UTF-16 columns equal rope offsets.
fn editor_selection(app: &WorkbenchApp) -> Option<String> {
    let buffer = &app.active_buffer_entry()?.buffer;
    let selection = buffer.selections().primary();
    let row = buffer.rope().char_to_line(selection.head);
    let col = selection.head - buffer.rope().line_to_char(row);
    let mut text = format!("Ln {}, Col {}", row + 1, col + 1);
    let count = selection.end() - selection.start();
    if count != 0 {
        text.push_str(&format!(" ({count} selected)"));
    }
    Some(text)
}

fn controls(h: &Harness<ReplayApp>, reference: &Value, data: &mut Value) {
    let app = &h.app.workbench;
    let s = &app.search_view;
    let f = &app.find_widget;
    let mut values = if reference.get("term").is_some() {
        if app.find_widget.open {
            json!({"term":f.query, "replaceOpen":f.replace_expanded, "replacement":f.replace_text,
                "case-sensitive":f.case_sensitive, "whole-word":f.whole_word, "regex":f.is_regex,
                "preserve-case":f.preserve_case})
        } else {
            json!({"term":s.query, "replaceOpen":s.replace_expanded, "replacement":s.replace_text,
                "case-sensitive":s.case_sensitive, "whole-word":s.whole_word, "regex":s.is_regex,
                "preserve-case":s.preserve_case, "book":s.only_open_editors, "exclude":s.use_exclude_settings,
                "filtersOpen":s.filters_expanded, "include":s.include_globs, "excludePattern":s.exclude_globs,
                "matches":s.results.total_matches()})
        }
    } else {
        let scm = app.scm_view();
        let mut values = json!({"changes":scm.changes_expanded,"message":scm.commit_message});
        if let Some(r) = app.last_layout.side_bar_rect {
            let labels = h.all(Role::Label);
            for title in ["Changes", "Graph", "Installed", "Popular", "Recommended"] {
                let field = format!("{title} Section");
                if reference.get(&field).is_none() {
                    continue;
                }
                // Read the actual drawn disclosure next to the topmost matching header.
                let Some((x, y)) = labels
                    .iter()
                    .filter(|l| l.name().is_some_and(|s| s.eq_ignore_ascii_case(title)))
                    .map(|l| l.center())
                    .filter(|(x, _)| *x >= r.x && *x < r.x + r.w)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                else {
                    continue;
                };
                for (icon, expanded) in [("chevron-down", true), ("chevron-right", false)] {
                    let glyph = app
                        .icon_theme()
                        .codicon_char(icon)
                        .expect("disclosure")
                        .to_string();
                    if labels.iter().any(|l| {
                        let (u, v) = l.center();
                        l.name() == Some(glyph.as_str()) && u >= r.x && u < x && (v - y).abs() < 6.0
                    }) {
                        values[&field] = json!(expanded);
                    }
                }
            }
        }
        values
    };
    if reference.get("file").is_some() {
        values["file"] = data["activeFile"].clone();
        values["selection"] = json!(editor_selection(app));
    }
    values
        .as_object_mut()
        .unwrap()
        .retain(|key, _| reference.get(key).is_some());
    data["controls"] = values;
}

pub(super) fn record_panel(
    h: &Harness<ReplayApp>,
    reference: &Value,
    data: &mut Value,
    scene: Option<&str>,
) {
    let app = &h.app.workbench;
    if let Some(fields) = reference.get("controls") {
        controls(h, fields, data);
    }
    if reference.get("debug").is_some() {
        let debug = app.debug_state();
        data["debug"] = json!({
            "status": format!("{:?}", debug.status),
            "location": debug.stopped_location.as_ref().map(|(file, line)| {
                (file.file_name().and_then(|name| name.to_str()), line)
            }),
            "breakpoints": debug.breakpoint_rows.iter().map(|row| &row.label).collect::<Vec<_>>(),
            "error": debug.last_error,
        });
    }
    if reference.get("taskExits").is_some() {
        let task = app.tasks_ui();
        data["task"] = json!({
            "label": task.active_label, "exit": task.exit_summary, "revision": task.revision,
            "available": task.tasks.iter().map(|entry| &entry.label).collect::<Vec<_>>(),
        });
    }
    if reference.get("language").is_some() {
        data["locale"] = json!(app.nls().locale());
        data["catalogSize"] = json!(app.nls().entry_count());
        data["sideLabels"] = json!(app.last_layout.side_bar_rect.map(|r| menu_labels(h, r)));
    }
    if reference.get("terminalsCount").is_some() {
        data["terminalsCount"] = json!(app.terminals().len());
        data["terminalSelection"] = json!(app.active_terminal().and_then(|active| {
            app.terminal_split_groups()
                .iter()
                .flat_map(|group| &group.session_ids)
                .position(|id| *id == active.id)
        }));
    }
    if reference.get("listRows").is_some() {
        let area = if scene == Some("stateQuickRows") {
            app.quick_input_rect()
        } else {
            app.last_layout.side_bar_rect
        };
        let labels = h.all(Role::Label);
        let mut rows = Vec::new();
        if let Some(r) = h.app.wheel_clip
            && area.is_some_and(|a| a.contains(r.x + r.w / 2.0, r.y + r.h / 2.0))
        {
            data["listClip"] = json!([r.x, r.y, r.w, r.h]);
            for label in &labels {
                let (x, y) = label.center();
                if x >= r.x
                    && x < r.x + r.w
                    && y >= r.y
                    && y < r.y + r.h
                    && let Some(name) = label.name()
                    && name.starts_with("probe-row-")
                {
                    // Quick Open paints its matched prefix and suffix as adjacent text runs.
                    let mut file = name.to_owned();
                    if name == "probe-row-" {
                        let edge = label.rect().x + label.rect().w;
                        if let Some(suffix) = labels.iter().find_map(|s| {
                            let text = s.name()?;
                            ((s.center().1 - y).abs() <= 1.0
                                && (s.rect().x - edge).abs() <= 2.0
                                && text.len() == 7
                                && text.ends_with(".txt"))
                            .then_some(text)
                        }) {
                            file.push_str(suffix);
                        }
                    }
                    if file.ends_with(".txt") {
                        rows.push((file, y.floor() as i32));
                    }
                }
            }
        }
        rows.sort_unstable_by_key(|row| row.1);
        rows.dedup_by(|a, b| a.0 == b.0 && (a.1 - b.1).abs() <= 1);
        data["listRows"] = json!(rows);
    }
    if reference.get("pickerRows").is_some()
        && let Some(r) = app.quick_input_rect()
    {
        let labels = menu_labels(h, r);
        data["pickerRows"] = json!(
            app.quick_input_items()
                .into_iter()
                .filter(|item| labels.contains(&item.label))
                .map(|item| item.label)
                .collect::<Vec<_>>()
        );
    }
    for (key, on, off) in [
        ("problemTable", "list-tree", "list-flat"),
        ("outputLocked", "unlock", "lock"),
    ] {
        if reference.get(key).is_some()
            && let Some(r) = app.last_layout.panel_rect
        {
            let visible = |name| {
                let icon = app
                    .icon_theme()
                    .codicon_char(name)
                    .expect("panel icon")
                    .to_string();
                h.all(Role::Label).iter().any(|label| {
                    let (x, y) = label.center();
                    label.name() == Some(icon.as_str())
                        && x >= r.x
                        && x < r.x + r.w
                        && y >= r.y
                        && y < r.y + 35.0
                })
            };
            data[key] = match (visible(on), visible(off)) {
                (true, false) => json!(true),
                (false, true) => json!(false),
                _ => Value::Null,
            };
        }
    }
    if reference.get("consoleFind").is_some() {
        // Tree Find is an extra input in the panel body, separate from the title filter.
        data["consoleFind"] = json!(app.last_layout.panel_rect.is_some_and(|r| {
            h.all(Role::TextInput).iter().any(|input| {
                let (x, y) = input.center();
                x >= r.x && x < r.x + r.w && y > r.y + 35.0 && y < r.y + r.h / 2.0
            })
        }));
    }
}

pub(super) fn menu_rows(entries: &[VscMenuEntry]) -> Value {
    Value::Array(
        entries
            .iter()
            .filter_map(|entry| match entry {
                VscMenuEntry::Item {
                    label,
                    disabled,
                    checked,
                    ..
                } => Some(json!({"name":label, "disabled":disabled, "checked":checked})),
                VscMenuEntry::Submenu {
                    label, disabled, ..
                } => Some(json!({"name":label, "disabled":disabled, "checked":false})),
                VscMenuEntry::Separator => None,
            })
            .collect(),
    )
}

pub(super) fn menu_path(data: &mut Value) {
    fn label(items: &[VscMenuEntry], index: Option<usize>) -> &str {
        match index.and_then(|i| items.get(i)) {
            Some(VscMenuEntry::Item { label, .. } | VscMenuEntry::Submenu { label, .. }) => label,
            _ => "",
        }
    }
    let entries = active_menu_entries();
    let mut path = Vec::new();
    if let Some(paint) = active_menu_paint() {
        path.push(label(&entries, paint.highlighted[0]));
        if let Some(VscMenuEntry::Submenu {
            children,
            label: parent,
            ..
        }) = paint.parent.and_then(|i| entries.get(i))
        {
            data["submenuParent"] = json!(parent);
            data["submenuRows"] = menu_rows(children);
            path.push(label(children, paint.highlighted[1]));
        }
    }
    data["menuPath"] = json!(path);
}

// cpui text inputs own a separate edit menu outside VscFloatingMenu.
pub(super) fn record_input_menu(h: &Harness<ReplayApp>, data: &mut Value) {
    let Some(panel) = h.all(Role::Menu).pop() else { return };
    let rect = panel.rect();
    let mut labels = Vec::new();
    let mut rows = Vec::new();
    for item in h.all(Role::MenuItem) {
        let (x, y) = item.center();
        if rect.contains(x, y) && let Some(name) = item.name() {
            labels.push(name.to_owned());
            rows.push(json!({"name":name, "disabled":item.node.is_disabled(), "checked":false}));
        }
    }
    if !rows.is_empty() {
        data["menu"] = json!(super::bounds(rect));
        data["items"] = json!(labels);
        data["menuRows"] = Value::Array(rows);
    }
}

pub(super) fn menu_labels(h: &Harness<ReplayApp>, r: Rect) -> Vec<String> {
    h.all(Role::Label)
        .iter()
        .filter(|e| {
            let (x, y) = e.center();
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        })
        .filter_map(|e| e.name())
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .map(String::from)
        .collect()
}

impl App for ReplayApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        self.workbench.update(app);
    }
    fn close_requested(&mut self, window: Window) -> bool {
        self.workbench.close_requested(window)
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.copy_text(&self.clipboard);
        if let Some(point) = self.wheel_point {
            self.wheel_clip =
                rscode_workbench::vsc_ui::scroll_area::observe_scroll_viewport(point, || {
                    self.workbench.ui(ui)
                });
        } else {
            self.workbench.ui(ui);
        }
    }
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.workbench.paint(tag, frame, rect);
    }
}

pub(super) fn check_size([width, height]: [u32; 2]) -> Result<()> {
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || u64::from(width) * u64::from(height) > 16777216
    {
        return Err("invalid viewport".into());
    }
    Ok(())
}

pub(super) fn physical_size(viewport: [u32; 2], scale: u32) -> Result<[u32; 2]> {
    check_size(viewport)?;
    if !matches!(scale, 1 | 2) {
        return Err("unsupported scale".into());
    }
    let size = viewport.map(|n| n * scale);
    check_size(size)?;
    Ok(size)
}

pub(super) fn start(
    root: &Path,
    paths: &[PathBuf],
    launch: [u32; 2],
    viewport: [u32; 2],
    scale: u32,
    session: Option<PathBuf>,
    locale: Option<&str>,
) -> Result<Harness<ReplayApp>> {
    physical_size(launch, scale)?;
    // Only desktop startup skips demo buffers when there is no folder.
    let desktop = !paths.iter().any(|p| p.is_dir());
    if desktop && std::env::var("SHELL").as_deref() != Ok("/usr/bin/false") {
        return Err("folderless replay requires SHELL=/usr/bin/false".into());
    }
    let (fonts, kinds) = WorkbenchApp::desktop_fonts_with_kinds();
    let mut app = WorkbenchApp::with_options(
        paths.to_vec(),
        Platform::MacOs,
        Some(root.join("profile/User/settings.json")),
        session,
        desktop,
    );
    app.set_font_kinds(kinds);
    if std::env::var("RSCODE_AUDIT_PTY").as_deref() == Ok("1") {
        if desktop || std::env::var("SHELL").as_deref() != Ok("/bin/zsh") {
            return Err("PTY audit requires an isolated workspace and /bin/zsh".into());
        }
        app.enable_live_pty();
    }
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    let extensions = root.join("extensions");
    app.set_extensions_dir(extensions.clone());
    theme::mount(&mut app, &extensions)?;
    if let Some(locale) = locale {
        app.init_desktop_locale(Some(locale));
    }
    let mut h = Harness::with(
        Setup::new()
            .size(launch[0] as f32, launch[1] as f32)
            .scale(scale as f32)
            .fonts(fonts)
            .motion(false),
        ReplayApp {
            workbench: app,
            clipboard: String::new(),
            wheel_point: None,
            wheel_clip: None,
        },
    );
    for _ in 0..14 {
        std::thread::sleep(Duration::from_millis(15));
        h.advance(Duration::from_millis(25));
    }
    h.settle();
    if launch != viewport {
        h.resize(viewport[0] as f32, viewport[1] as f32);
        h.settle();
    }
    Ok(h)
}

pub(super) fn launch_paths(ws: &Path, paths: Option<Vec<PathBuf>>) -> Result<Vec<PathBuf>> {
    let Some(paths) = paths else {
        return Ok(vec![ws.to_owned(), ws.join("src/app.ts")]);
    };
    let ws = ws.canonicalize()?;
    paths
        .into_iter()
        .map(|p| {
            if p.as_os_str().is_empty()
                || p.components()
                    .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            {
                return Err("invalid workspace-relative path".into());
            }
            let target = ws.join(p).canonicalize()?;
            if !target.starts_with(&ws) {
                return Err("launch target escapes workspace".into());
            }
            Ok(rscode_workspace::strip_windows_verbatim_prefix(&target))
        })
        .collect()
}

// Metadata from Open VSX for the same package version as the frozen VS Code query.
// Stop at the first attempted VSIX request, before transferring or installing any bytes.
#[derive(Default)]
pub(super) struct PublisherGallery {
    pub(super) downloads: std::sync::atomic::AtomicUsize,
}

impl rscode_vsix::HttpTransport for PublisherGallery {
    fn get_bytes(&self, url: &str) -> std::result::Result<Vec<u8>, rscode_vsix::VsixError> {
        const DETAIL: &str = "https://open-vsx.org/api/MS-CEINTL/vscode-language-pack-de";
        const PACKAGE: &str = "https://open-vsx.org/api/MS-CEINTL/vscode-language-pack-de/1.148.0/file/MS-CEINTL.vscode-language-pack-de-1.148.0.vsix";
        if url.eq_ignore_ascii_case(DETAIL) {
            return Ok(serde_json::to_vec(&serde_json::json!({
                "namespace":"MS-CEINTL","name":"vscode-language-pack-de","version":"1.148.0",
                "files":{"download":PACKAGE}
            }))
            .unwrap());
        }
        let message = if url == PACKAGE {
            self.downloads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            "Test stopped before package download"
        } else {
            "Unexpected request in isolated publisher test"
        };
        Err(rscode_vsix::VsixError::Transport(message.into()))
    }
}
