//! Replay the positions discovered by scripts/interaction-audit against a full workbench.
#![forbid(unsafe_code)]

use cpui::{Key, Rect, Shortcut, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    WorkbenchApp,
    menubar::MenuBarVisibility,
    vsc_ui::{
        active_tooltip_id,
        floating_menu::{VscMenuEntry, active_menu_entries, active_menu_rect, active_submenu_rect},
    },
};
use rscode_workspace::Platform;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{error::Error, fs, path::Path, time::Duration};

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
    #[serde(rename = "initialSize")]
    initial_size: Option<[u32; 2]>,
    events: Vec<Step>,
}

fn shortcut(key: &str) -> Result<Shortcut> {
    let code = key
        .to_lowercase()
        .replace("meta", "cmd")
        .replace("control", "ctrl")
        .replace("backquote", "\u{60}")
        .replace("backslash", "\\")
        .replace("arrow", "")
        .replace('+', "-");
    Shortcut::parse(&code).ok_or_else(|| format!("invalid shortcut {key}").into())
}

fn picture(s: &Snapshot) -> Vec<u8> {
    let mut data = Vec::with_capacity(s.pixels.len() * 4);
    for p in &s.pixels {
        data.extend_from_slice(&(p << 8 | 0xff).to_be_bytes());
    }
    data
}

// Measure only each engine's response to the event, not its absolute text rasterization.
fn changed(before: &[u8], after: &[u8], point: [i32; 2]) -> usize {
    let [x, y] = point;
    let mut count = 0;
    for row in (y - 10).max(0)..(y + 11).min(800) {
        for col in (x - 14).max(0)..(x + 15).min(1280) {
            let i = ((row * 1280 + col) * 4) as usize;
            if (0..3).any(|c| before[i + c].abs_diff(after[i + c]) > 4) {
                count += 1;
            }
        }
    }
    count
}

fn bounds(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

fn menu_labels(h: &Harness<WorkbenchApp>, r: Rect) -> Vec<String> {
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

fn run(root: &Path, dir: &Path) -> Result<()> {
    let plan: Plan = serde_json::from_slice(&fs::read(dir.join("baseline.json"))?)?;
    let ws = root.join("workspace");
    let (fonts, kinds) = WorkbenchApp::desktop_fonts_with_kinds();
    let mut app = WorkbenchApp::with_options(
        vec![ws.clone(), ws.join("src/app.ts")],
        Platform::MacOs,
        Some(root.join("profile/User/settings.json")),
        None,
        false,
    );
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.set_extensions_dir(root.join("extensions"));
    let [width, height] = plan.initial_size.unwrap_or([1280, 800]);
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || u64::from(width) * u64::from(height) > 16777216
    {
        return Err("invalid launch viewport".into());
    }
    let mut h = Harness::with(
        Setup::new()
            .size(width as f32, height as f32)
            .scale(1.)
            .fonts(fonts)
            .motion(false),
        app,
    );
    for _ in 0..14 {
        std::thread::sleep(Duration::from_millis(15));
        h.advance(Duration::from_millis(25));
    }
    h.settle();
    if [width, height] != [1280, 800] {
        h.resize(1280., 800.);
        h.settle();
    }
    let mut states = Vec::new();
    let mut origin: Option<[i32; 4]> = None;
    let mut context = false;
    let added = ws.join("audit-added.txt");
    let mut created = false;
    let mut vs_base = Vec::new();
    let mut rs_base = Vec::new();
    let mut dy = 0;
    for step in plan.events {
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
        // Independently dismiss menus. A missing RSCode menu must not make Escape
        // close the settings editor, or leave an unexpected menu over the next row.
        if context && step.op != "key" {
            for _ in 0..3 {
                if active_menu_rect().is_none() {
                    break;
                }
                h.key(Key::Escape);
                h.frame();
            }
            context = false;
        }
        let before = (step.phase == "context").then(|| h.snapshot().pixels.clone());
        match step.op.as_str() {
            "key" if step.key == "Escape" => {
                if !context || active_menu_rect().is_some() {
                    h.key(Key::Escape);
                }
            }
            "key" => {
                h.shortcut(shortcut(&step.key)?);
            }
            "text" => {
                h.type_text(&step.key);
            }
            "move" => {
                h.move_to(pos);
            }
            "down" => {
                h.press_at(pos);
            }
            "up" => {
                h.release_at(pos);
            }
            "right" => {
                h.move_to(pos);
                h.secondary_click_at(pos);
                context = step.phase == "context";
            }
            "click" => {
                h.move_to(pos);
                h.click_at(pos);
            }
            "scroll" => {
                h.scroll_at(pos, 0.0, step.logical_scroll()?);
            }
            "blur" | "focus" => {
                h.ctx.set_window_focused(step.op == "focus");
            }
            // A trace never supplies filesystem paths or contents. Mutate only a file
            // created by this run, outside WorkbenchApp, like an external editor.
            "create" => {
                use std::io::Write;
                fs::File::create_new(&added)?.write_all(b"audit\n")?;
                created = true;
            }
            "remove" if created => {
                fs::remove_file(&added)?;
                created = false;
            }
            "wait" => {}
            _ => return Err(format!("unknown input {}", step.op).into()),
        }
        h.frame();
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
        if step.phase == "entry" || step.phase == "base" {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(28));
                h.advance(Duration::from_millis(10));
            }
        }
        h.advance(Duration::from_millis(step.wait));
        let frame = h.frame();
        let Some(reference) = step.state.as_ref() else {
            continue;
        };
        let app = &h.app;
        let panel = app.last_layout.panel_rect;
        if step.phase == "base"
            && let (Some(rect), Some(raw)) = (panel, reference["panel"].as_array())
        {
            let b: [i32; 4] = serde_json::from_value(Value::Array(raw.clone()))?;
            dy = rect.y.round() as i32 - b[1];
            origin = Some(b);
        }
        let menu = active_menu_rect();
        let mut data = json!({
            "seq":step.seq,"point":point,"cursor":format!("{:?}",frame.cursor),
            "menu":menu.map(bounds),"submenu":active_submenu_rect().map(bounds),
            "items":menu.map(|r|menu_labels(&h,r)).unwrap_or_default(),
            "tooltip":active_tooltip_id().is_some(),
            "panel":panel.map(bounds),"side":app.side_bar_visible.then(||format!("{:?}",app.activity_view)),
            "tab":app.panel_visible.then(||format!("{:?}",app.panel_tab)),
            "auxiliary":app.auxiliary_bar_visible,"quick":app.quick_input_open,"find":app.find_widget.open,
            "groups":app.editor_groups.leaf_count(),"modal":app.preferences_modal_open(),
            "notifications":app.notifications.center_open,"terminals":app.terminals().len(),
            "panes":app.last_terminal_pane_count(),
            "tabs":app.editor_groups.active_group().map(|g|g.tabs.iter().map(|t|&t.title).collect::<Vec<_>>()),
        });
        if menu.is_some() && matches!(step.phase.as_str(), "base" | "context" | "release") {
            let items: Vec<_> = active_menu_entries()
                .into_iter()
                .filter_map(|entry| match entry {
                    VscMenuEntry::Item {
                        label,
                        disabled,
                        checked,
                        ..
                    } => Some(json!({"name": label, "disabled": disabled, "checked": checked})),
                    VscMenuEntry::Submenu {
                        label, disabled, ..
                    } => Some(json!({"name": label, "disabled": disabled, "checked": false})),
                    VscMenuEntry::Separator => None,
                })
                .collect();
            data["menuRows"] = json!(items);
        }
        if reference.get("focused").is_some() {
            data["focused"] = json!(app.window_focused());
        }
        if step.op == "scroll" {
            data["scrollInput"] = json!(step.logical_scroll()?);
        }
        if reference.get("scrollY").is_some() {
            data["scrollY"] = json!(app.active_tab_view().map(|v| v.scroll_y));
        }
        if reference.get("selectedText").is_some() {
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
        if reference.get("sidebarWidth").is_some() {
            data["sidebarWidth"] = json!(app.last_layout.side_bar_rect.map(|r| r.w));
        }
        if reference.get("groups").is_some() {
            data["groups"] = json!(app.editor_groups.leaf_count());
        }
        if step.phase == "base" {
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
        if step.image.is_some() {
            let snap = h.snapshot();
            assert_eq!((snap.width, snap.height), (1280, 800));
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
                cpui_render::png::encode(1280, 800, &pixels),
            )?;
            data["image"] = json!(name);
            let bytes = fs::read(dir.join(format!("vs-{}.png", step.seq)))?;
            let (w, h, vs) = cpui_render::png::decode(&bytes, 1280 * 800)?;
            assert_eq!((w, h), (1280, 800));
            // A raw full-frame measure independent of the interactive signals and CI masks.
            let mut different = 0_u32;
            let mut absolute = 0_u64;
            for (left, right) in vs.chunks(64).zip(pixels.chunks(64)) {
                if left == right {
                    continue;
                }
                for (a, b) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0) {
                    if a[..3] != b[..3] {
                        different += 1;
                        absolute += u64::from(a[0].abs_diff(b[0]))
                            + u64::from(a[1].abs_diff(b[1]))
                            + u64::from(a[2].abs_diff(b[2]));
                    }
                }
            }
            data["rgb"] = json!([different, absolute]);
            if step.phase == "base" {
                vs_base = vs;
                rs_base = pixels;
            } else if !vs_base.is_empty() {
                data["delta"] = json!([
                    changed(&vs_base, &vs, step.point),
                    changed(&rs_base, &pixels, point)
                ]);
            }
        }
        states.push(data);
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
mod tests {
    use super::*;
    #[test]
    fn wheel_translation_depends_only_on_input_not_observed_scrolling() {
        let mut step: Step = serde_json::from_value(json!({"seq":1, "op":"scroll","point":[0,0],
            "wait":100,"phase":"scroll","key":"180","wheel":{"wheelDeltaY":-240,"deltaY":180}}))
        .unwrap();
        assert_eq!(step.logical_scroll().unwrap(), 100.);
        step.wheel = None;
        assert_eq!(step.logical_scroll().unwrap(), 180.);
    }

    #[test]
    fn chords_and_local_change_are_bounded() {
        for s in [
            "Meta+Backslash",
            "Control+Backquote",
            "Meta+Shift+d",
            "Shift+ArrowRight",
            "ArrowLeft",
            "Meta+,",
            "Enter",
        ] {
            assert!(shortcut(s).is_ok(), "{s}");
        }
        let black = vec![0; 1280 * 800 * 4];
        let mut next = black.clone();
        next[0] = 200;
        assert_eq!(changed(&black, &next, [0, 0]), 1);
        assert_eq!(changed(&black, &next, [1279, 799]), 0);
    }
}
