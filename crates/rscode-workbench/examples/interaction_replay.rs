//! Drive the full workbench from scripts/interaction-audit or scripts/rokartur.
#![forbid(unsafe_code)]

#[path = "interaction_replay/desktop.rs"]
mod desktop;
#[path = "interaction_replay/pixeldiff.rs"]
mod pixeldiff;
#[path = "interaction_replay/theme.rs"]
mod theme;
use cpui::{Key, Rect, Shortcut};
use cpui_test::{Harness, Role};
use desktop::{launch_paths, physical_size, start};
use pixeldiff::{changed, picture};
use rscode_workbench::{
    ViewSlot, WorkbenchApp,
    focus_zone::{current_focus_zone, reset_focus_zone_state},
    vsc_ui::{
        active_tooltip_id,
        floating_menu::{VscMenuEntry, active_menu_entries, active_menu_rect, active_submenu_rect},
        reset_floating_menu_state, reset_hover_tooltip_state,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Step {
    seq: usize,
    op: String,
    point: [i32; 2],
    wait: u64,
    key: String,
    phase: String,
    image: Option<String>,
    wheel: Option<Wheel>,
    state: Option<Value>,
    #[serde(default)]
    modifiers: Vec<String>,
    #[serde(default)]
    button: Button,
    window: Option<String>,
    value: Option<Value>,
    #[serde(rename = "startupViewport")]
    startup_viewport: Option<[u32; 2]>,
    locale: Option<String>,
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Button {
    #[default]
    Left,
    Middle,
}
#[derive(Deserialize)]
struct Wheel {
    #[serde(rename = "wheelDeltaY")]
    wheel_delta_y: Option<f32>,
}

impl Step {
    fn logical_scroll(&self) -> Result<f32> {
        // mouseEvent.ts (StandardWheelEvent) reads legacy wheelDeltaY in preference
        // to deltaY. Playwright emits both even for a single physical notch.
        // scrollableElement.ts converts one notch to 50 logical px. cpui accepts px.
        if let Some(y) = self.wheel.as_ref().and_then(|w| w.wheel_delta_y) {
            let px = -y / 120.0 * 50.0;
            return Ok(px.signum() * px.abs().ceil());
        }
        Ok(self.key.parse::<i32>()? as f32)
    }
}

#[derive(Deserialize)]
struct Plan {
    scene: Option<String>,
    id: Option<String>,
    locale: Option<String>,
    #[serde(rename = "initialSize", alias = "startupViewport")]
    initial_size: Option<[u32; 2]>,
    viewport: Option<[u32; 2]>,
    scale: Option<u32>,
    #[serde(rename = "openPaths")]
    open_paths: Option<Vec<PathBuf>>,
    events: Vec<Step>,
}

fn shortcut(key: &str) -> Result<Shortcut> {
    let code = key
        .to_lowercase()
        .replace("meta", "cmd")
        .replace("control", "ctrl")
        .replace("option", "alt")
        .replace("backquote", "\u{60}")
        .replace("backslash", "\\")
        .replace("arrow", "")
        .replace('+', "-");
    Shortcut::parse(&code).ok_or_else(|| format!("invalid shortcut {key}").into())
}

fn bounds(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

fn menu_open(h: &Harness<desktop::ReplayApp>) -> bool {
    active_menu_rect().is_some() || !h.all(Role::Menu).is_empty()
}

fn run(root: &Path, dir: &Path) -> Result<()> {
    let plan: Plan = serde_json::from_slice(&fs::read(dir.join("baseline.json"))?)?;
    let ws = root.join("workspace");
    let raw = plan.viewport.is_some();
    let viewport = plan.viewport.unwrap_or([1280, 800]);
    let scale = plan.scale.unwrap_or(1);
    let physical @ [width, height] = physical_size(viewport, scale)?;
    let mut launch = plan.initial_size.unwrap_or(viewport);
    if !raw && scale != 1 {
        return Err("regional scans use a 1x viewport".into());
    }
    let paths = launch_paths(&ws, plan.open_paths)?;
    let session = plan
        .events
        .iter()
        .any(|s| s.op == "restart")
        .then(|| root.join("profile/User/session.jsonc"));
    let locale = plan.locale.as_deref();
    let initial = session.clone();
    let mut h = start(root, &paths, launch, viewport, scale, initial, locale)?;
    if plan
        .scene
        .as_deref()
        .is_some_and(|name| name.ends_with("Rows"))
    {
        h.app.wheel_point = plan
            .events
            .iter()
            .find(|s| s.op == "scroll")
            .map(|s| (s.point[0] as f32, s.point[1] as f32));
    }
    let gallery = matches!(
        plan.id.as_deref(),
        Some("steps/trusted-publisher" | "extensions/ui-display-language")
    )
    .then(|| {
        let gallery = std::sync::Arc::new(desktop::PublisherGallery::default());
        h.app.workbench.set_locale_transport(gallery.clone());
        gallery
    });
    let mut hover_started = None;
    let mut shown_after = None;
    let mut states = Vec::new();
    let mut unavailable = Vec::new();
    let track_windows = plan
        .events
        .iter()
        .any(|e| e.window.as_deref() == Some("auxiliary") || e.key == "Meta+Shift+n");
    let mut window_inputs = Vec::new();
    let mut origin: Option<[i32; 4]> = None;
    let mut context = false;
    let mut sent_escape = false;
    let added = ws.join("audit-added.txt");
    let mut created = false;
    let mut armed = None;
    let mut vs_base = Vec::new();
    let mut rs_base = Vec::new();
    let mut dy = 0;
    for step in plan.events {
        let shot = step.phase == "shot" || step.op == "shot";
        let window = step.window.as_deref().unwrap_or("main");
        let reason = match (window, step.op.as_str()) {
            ("main" | "auxiliary", "windows") => Some("window-list"),
            ("main" | "auxiliary", "frame") => Some("window-frame"),
            ("auxiliary", _) => Some("secondary-window"),
            ("main", _) => None,
            _ => return Err(format!("unknown window {window} at event {}", step.seq).into()),
        };
        if let Some(reason) = reason {
            unavailable.push(json!({"seq":step.seq,"op":step.op,"window":window,"reason":reason}));
            if shot {
                states.push(json!({"seq":step.seq,"point":step.point,"unavailable":reason}));
            }
            continue;
        }
        let mut point = step.point;
        if let Some([x, y, w, height]) = origin
            && point[0] >= x
            && point[0] < x + w
            && point[1] >= y
            && point[1] < y + height
        {
            point[1] += dy;
        }
        let pos = (point[0] as f32, point[1] as f32);
        // Honor recorded dismissals. An extra Escape before a backdrop click
        // or after a recorded Escape can close the window underneath the menu.
        if step.op != "key" && std::mem::take(&mut context) && !sent_escape && step.phase != "backdrop" {
            for _ in 0..3 {
                if !menu_open(&h) {
                    break;
                }
                h.key(Key::Escape);
                h.frame();
            }
        }
        let before = (step.phase == "context").then(|| h.snapshot().pixels.clone());
        if raw && matches!(step.op.as_str(), "move" | "down") {
            hover_started = Some(h.now());
            shown_after = None;
        }
        for modifier in &step.modifiers {
            match modifier.as_str() {
                "cmd" => h.hold_command(true),
                "shift" => h.hold_shift(true),
                _ => return Err(format!("unsupported pointer modifier {modifier}").into()),
            }
        }
        // Keep the initiating key/release frame. The next frame drains a different outbox.
        let mut opens = 0;
        match step.op.as_str() {
            "restart" => {
                h.app.workbench.save_session_now()?;
                drop(h);
                reset_floating_menu_state();
                reset_hover_tooltip_state();
                reset_focus_zone_state();
                launch = step.startup_viewport.ok_or("missing restart viewport")?;
                h = start(
                    root,
                    &paths,
                    launch,
                    viewport,
                    scale,
                    session.clone(),
                    step.locale.as_deref(),
                )?;
                hover_started = None;
                shown_after = None;
            }
            "launch" => {
                let requested = Vec::<PathBuf>::deserialize(
                    step.value.as_ref().ok_or("missing launch paths")?,
                )?;
                let args: Vec<_> = launch_paths(&ws, Some(requested))?
                    .into_iter()
                    .map(PathBuf::into_os_string)
                    .collect();
                h.app.workbench.open_cli_targets(&args, Some(&ws));
            }
            "key" if step.key.eq_ignore_ascii_case("shift") => {
                h.hold_shift(true);
                opens += h.frame().open_windows.len();
            }
            "key" if step.key == "Escape" => {
                sent_escape = true;
                if !context || menu_open(&h) {
                    opens += h.key(Key::Escape).open_windows.len();
                }
            }
            "key" => {
                let frame = h.shortcut(shortcut(&step.key)?);
                opens += frame.open_windows.len();
                if let Some(text) = frame.clipboard {
                    h.app.clipboard = text;
                }
            }
            "text" => {
                h.type_text(&step.key);
            }
            "move" => {
                h.move_to(pos);
            }
            "down" | "up" if step.button == Button::Middle => {
                let input = &mut h.ctx.input;
                input.pointer = Some(pos);
                input.middle_pressed = step.op == "down";
                input.middle_released = step.op == "up";
                input.middle_down = input.middle_pressed;
                opens += h.frame().open_windows.len();
            }
            "down" => {
                h.press_at(pos);
            }
            "up" => {
                opens += h.release_at(pos).open_windows.len();
            }
            "right" => {
                h.move_to(pos);
                h.secondary_click_at(pos);
                context = !raw && step.phase == "context";
                sent_escape = false;
            }
            "middle" => {
                h.move_to(pos);
                h.middle_click_at(pos);
            }
            "click" | "double" => {
                h.move_to(pos);
                h.click_at(pos);
                if step.op == "double" {
                    h.click_at(pos);
                }
            }
            "scroll" => {
                h.scroll_at(pos, 0.0, step.logical_scroll()?);
            }
            "blur" | "focus" => {
                h.ctx.set_window_focused(step.op == "focus");
            }
            // Mutate only the fixed file created by this run, like an external editor.
            "create" => {
                use std::io::Write;
                fs::File::create_new(&added)?.write_all(b"audit\n")?;
                created = true;
            }
            "remove" if created => {
                fs::remove_file(&added)?;
                created = false;
            }
            "wait" | "shot" => {}
            // The reference cache flag applies only to Electron.
            "refCache" if step.value == Some(Value::Bool(false)) => {}
            _ => return Err(format!("unknown input {}", step.op).into()),
        }
        h.hold_command(false);
        h.hold_shift(false);
        opens += h.frame().open_windows.len();
        if matches!(step.op.as_str(), "create" | "remove") {
            // File watchers run on wall time, unlike cpui's virtual hover clock.
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(50));
                h.frame();
                if h.find(Role::Label, "audit-added.txt").is_some() == created {
                    break;
                }
            }
        }
        if raw || step.phase == "typed" || h.app.workbench.search_view.is_searching() {
            // Option clicks also start worker searches. Honor the recorded delay even on release.
            let mut left = step.wait;
            while left > 0 {
                let dt = left.min(if hover_started.is_some() && shown_after.is_none() {
                    25
                } else {
                    50
                });
                std::thread::sleep(Duration::from_millis(dt));
                opens += h.advance(Duration::from_millis(dt)).open_windows.len();
                if let Some(started) = hover_started
                    && shown_after.is_none()
                    && active_tooltip_id().is_some()
                {
                    shown_after = Some(h.now().duration_since(started).as_millis());
                }
                left -= dt;
            }
        } else {
            if step.phase == "entry" || step.phase == "base" {
                for _ in 0..5 {
                    std::thread::sleep(Duration::from_millis(28));
                    h.advance(Duration::from_millis(10));
                }
            }
            h.advance(Duration::from_millis(step.wait));
        }
        // Harness::frame only calls ui. Publish completed workspace jobs before observing the frame.
        cpui::doctest::update(|ctx| cpui::App::update(&mut h.app, ctx));
        let previous_caret_count = rscode_workbench::vsc_ui::hover_caret_render_count();
        let frame = h.frame();
        if track_windows && matches!(step.op.as_str(), "key" | "up" | "wait") {
            opens += frame.open_windows.len();
            window_inputs.push(json!({"seq":step.seq,"openRequests":opens}));
        }
        if !shot && step.state.is_none() {
            continue;
        }
        let reference = step.state.as_ref().unwrap_or(&Value::Null);
        let app = &h.app.workbench;
        let panel = app.last_layout.panel_rect;
        if !raw
            && step.phase == "base"
            && let (Some(rect), Some(raw)) = (panel, reference["panel"].as_array())
        {
            let b: [i32; 4] = serde_json::from_value(Value::Array(raw.clone()))?;
            dy = rect.y.round() as i32 - b[1];
            origin = Some(b);
        }
        let menu = active_menu_rect();
        let keys = &app.keybindings_editor;
        // Detached panes have no corresponding legacy ActivityView or PanelTab.
        let current = |slot| app.view_containers.active_view(slot).map(|view| format!("{view:?}"));
        let mut data = json!({
            "startupViewport":launch,
            "seq":step.seq,"point":point,"cursor":format!("{:?}",frame.cursor),
            "menu":menu.map(bounds),"submenu":active_submenu_rect().map(bounds),
            "items":menu.map(|r|desktop::menu_labels(&h,r)).unwrap_or_default(),
            "tooltip":active_tooltip_id().is_some(),
            "panel":panel.map(bounds),"side":app.side_bar_visible.then(||current(ViewSlot::PrimarySideBar)),
            "tab":app.panel_visible.then(||current(ViewSlot::Panel)),
            "auxiliary":app.auxiliary_bar_visible,"quick":app.quick_input_open,"find":app.find_widget.open,
            "groups":app.editor_groups.leaf_count(),"modal":app.preferences_modal_open(),
            "activeFile":app.editor_groups.active_group().and_then(|g|g.active_tab_ref()).map(|t|&t.title),
            "query":app.quick_input_open.then_some(&app.quick_input_query),
            "preferences":app.preferences_modal_open(),
            "shortcutTitle":keys.rows.get(keys.selected_row).filter(|_|keys.has_selection && keys.modal_open).map(|r|&r.title),
            "formatOnSave":app.settings().format_on_save,
            "scopeTab":app.settings_editor.modal_open.then(||app.settings_editor.scope_tab.label()),
            "recorder":app.keybindings_editor.last_record_modal_rect.is_some()
                && app.keybindings_editor.recording.is_some(),
            "maximized":(app.keybindings_editor.modal_open && app.keybindings_editor.modal_maximized)
                || (app.settings_editor.modal_open && app.settings_editor.modal_maximized),
            "editorVisible":app.last_layout.editor_rect.w > 0.0 && app.last_layout.editor_rect.h > 0.0,
            "notifications":app.notifications.center_open,"terminals":app.terminals().len(),
            "panes":app.last_terminal_pane_count(),
            "tabs":app.editor_groups.active_group().map(|g|g.tabs.iter().map(|t|&t.title).collect::<Vec<_>>()),
        });
        desktop::record_panel(&h, reference, &mut data, plan.scene.as_deref());
        if shot || (menu.is_some() && matches!(step.phase.as_str(), "base" | "context" | "release"))
        {
            data["menuRows"] = desktop::menu_rows(&active_menu_entries());
        }
        if menu.is_none() {
            desktop::record_input_menu(&h, &mut data);
        }
        if reference.get("menuPath").is_some() {
            desktop::menu_path(&mut data);
        }
        if shot {
            theme::record(app, &mut data);
            if let Some(gallery) = &gallery {
                data["packageRequests"] =
                    json!(gallery.downloads.load(std::sync::atomic::Ordering::Relaxed));
            }
            data["shownAfter"] = json!(shown_after);
            if active_tooltip_id().is_some()
                && rscode_workbench::vsc_ui::hover_caret_render_count() > previous_caret_count
            {
                data["lastCaret"] = json!(rscode_workbench::vsc_ui::last_hover_caret_rect().map(
                    |(caret, anchor, side)| (bounds(caret), bounds(anchor), format!("{side:?}"))
                ));
            }
            if menu.is_some() {
                data["menuFocus"] =
                    json!(rscode_workbench::vsc_ui::floating_menu::active_menu_focus_index());
                data["menuEntries"] = json!(active_menu_entries().into_iter().map(|entry| match entry {
                    VscMenuEntry::Item { label, shortcut, disabled, checked, .. } =>
                        json!({"label": label,"shortcut":shortcut,"disabled":disabled,"checked":checked}),
                    VscMenuEntry::Submenu { label, disabled, .. } =>
                        json!({"label":label,"disabled":disabled,"submenu":true}),
                    VscMenuEntry::Separator => json!({"separator":true}),
                }).collect::<Vec<_>>());
            }
            data["focusZone"] = json!(format!("{:?}", current_focus_zone()));
            data["terminalFocused"] = json!(app.terminal_focused);
            data["liveTerminals"] = json!(
                app.terminals()
                    .iter()
                    .filter(|t| t.child_pid().is_some())
                    .count()
            );
            data["scrollback"] = json!(
                app.terminals()
                    .iter()
                    .map(|t| t.scrollback_len())
                    .collect::<Vec<_>>()
            );
            data["focusElement"] = json!(h.focused().map(|e| json!({
                "role": format!("{:?}", e.node.role()), "name": e.name(), "rect": bounds(e.rect())
            })));
        }
        if shot || reference.get("focused").is_some() {
            data["focused"] = json!(app.window_focused());
        }
        if step.op == "scroll" {
            data["scrollInput"] = json!(step.logical_scroll()?);
        }
        if shot || reference.get("scrollY").is_some() {
            data["scrollY"] = json!(app.active_tab_view().map(|v| v.scroll_y));
        }
        if shot || reference.get("selectedText").is_some() {
            data["selectedText"] = json!(app.active_buffer_entry().is_some_and(|entry| {
                entry
                    .buffer
                    .selections()
                    .as_slice()
                    .iter()
                    .any(|sel| sel.start() != sel.end())
            }));
        }
        if reference.get("hasAdded").is_some() {
            data["hasAdded"] = json!(h.find(Role::Label, "audit-added.txt").is_some());
        }
        if shot || reference.get("sidebarWidth").is_some() {
            data["sidebarWidth"] = json!(app.last_layout.side_bar_rect.map(|r| r.w));
        }
        if shot || step.phase == "base" {
            // The accessibility tree exposes laid-out ink boxes, including fractional widths.
            data["labels"] = json!(
                h.all(Role::Label)
                    .iter()
                    .filter_map(|e| {
                        let name = e.name()?;
                        let rect = e.rect();
                        (rect.w > 0.0 && rect.h > 0.0).then(|| (name, bounds(rect)))
                    })
                    .collect::<Vec<_>>()
            );
        }
        if shot || step.image.is_some() {
            let snap = h.snapshot();
            assert_eq!([snap.width, snap.height], physical);
            if let Some(previous) = before {
                let changed_pixels = previous
                    .iter()
                    .zip(snap.pixels.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                data["contextDelta"] = json!(changed_pixels);
            }
            let pixels = picture(snap);
            let name = format!("rs-{}.png", step.seq);
            fs::write(
                dir.join(&name),
                cpui_render::png::encode(width, height, &pixels),
            )?;
            data["image"] = json!(name);
            let baseline = dir.join(format!("vs-{}.png", step.seq));
            if shot && !baseline.try_exists()? {
                states.push(data);
                continue;
            }
            let bytes = fs::read(baseline)?;
            let (w, h, vs) = cpui_render::png::decode(&bytes, (width * height) as usize)?;
            if [w, h] != physical {
                return Err(format!("reference size {w}×{h} differs from {width}×{height}").into());
            }
            data["rgb"] = json!(pixeldiff::rgb(&vs, &pixels));
            if shot {
                data["pixeldiff"] = pixeldiff::write(dir, step.seq, physical, &vs, &pixels)?;
            }
            if step.phase == "ready" {
                armed = Some((vs, pixels));
            } else if step.phase == "base" {
                vs_base = vs;
                rs_base = pixels;
            } else if !vs_base.is_empty() {
                if let Some((v, r)) = armed.take() {
                    data["pressDelta"] = json!([
                        changed(&v, &vs, step.point, viewport),
                        changed(&r, &pixels, point, viewport)
                    ]);
                }
                data["delta"] = json!([
                    changed(&vs_base, &vs, step.point, viewport),
                    changed(&rs_base, &pixels, point, viewport)
                ]);
            }
        }
        states.push(data);
    }
    if track_windows {
        fs::write(
            dir.join("window-inputs.json"),
            serde_json::to_vec(&window_inputs)?,
        )?;
    }
    if raw {
        fs::write(
            dir.join("unavailable.json"),
            serde_json::to_vec(&unavailable)?,
        )?;
    }
    fs::write(dir.join("replay.json"), serde_json::to_vec(&states)?)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("expected a temporary fixture and audit directory".into());
    }
    run(Path::new(&args[0]), Path::new(&args[1]))
}

#[cfg(test)]
#[path = "interaction_replay/tests.rs"]
mod tests;
