//! Dual macOS automation backends for `cargo xtask cua-pair`:
//! 1. [`CuaDriverCliBackend`] — uses the already-TCC-authorized `cua-driver` daemon CLI
//!    (`delivery_mode: "background"`, zero AX tree walks, lossless PNG capture, session cleanup).
//! 2. [`SwiftDriver`] — standalone `scripts/macos-cua-pair/cua_pair_driver.swift` helper for hosts
//!    where the responsible terminal/IDE already holds Screen Recording permission.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CUA_SESSION: &str = "cua-pair";

/// Measured macOS traffic-light button inset relative to window top-left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrafficLightInset {
    /// Rightmost edge of the traffic-light buttons in logical px.
    pub left: f64,
    /// Topmost edge in logical px.
    pub top: f64,
    /// Bottommost edge in logical px.
    pub bottom: f64,
    /// Count of standard buttons discovered.
    pub buttons_found: u32,
}

/// Window discovery / bounds metadata returned by either backend.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    /// macOS `CGWindowID`.
    pub window_id: u32,
    /// Owning PID.
    pub pid: u32,
    /// Window X origin in global logical coordinates.
    pub x: f64,
    /// Window Y origin in global logical coordinates.
    pub y: f64,
    /// Achieved logical width.
    pub width: f64,
    /// Achieved logical height.
    pub height: f64,
    /// Backing scale factor (`2.0` on Retina, `1.0` on non-Retina).
    pub backing_scale: f64,
    /// Optional measured macOS traffic-light inset.
    #[serde(default)]
    pub traffic_light_inset: Option<TrafficLightInset>,
}

/// Metadata returned after capturing one occlusion-free window PNG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureMetadata {
    /// Capture path used (`"cua-driver"`, `"screencapture"`, or `"cgwindow_list_create_image"`).
    pub method: String,
    /// Output PNG path.
    pub path: String,
    /// Raw captured pixel width.
    pub pixel_width: u32,
    /// Raw captured pixel height.
    pub pixel_height: u32,
    /// Logical window width.
    pub logical_width: f64,
    /// Logical window height.
    pub logical_height: f64,
    /// Computed backing scale (`pixel_width / logical_width`).
    pub backing_scale: f64,
    /// Optional measured macOS traffic-light inset.
    #[serde(default)]
    pub traffic_light_inset: Option<TrafficLightInset>,
}

/// Selected automation backend for a `cua-pair` run.
pub enum CuaBackend {
    /// TCC-authorized `cua-driver` daemon CLI (`delivery_mode: "background"`).
    CuaDriverCli(CuaDriverCliBackend),
    /// Direct Swift CoreGraphics driver (`scripts/macos-cua-pair/cua_pair_driver.swift`).
    Swift(SwiftDriver),
}

impl CuaBackend {
    /// Auto-selects `cua-driver` daemon when available and responding, else compiles and checks
    /// `cua-pair-driver` Swift helper.
    pub fn auto_select(
        swift_src: &Path,
        swift_bin: &Path,
    ) -> Result<(Self, bool, &'static str, String), String> {
        if let Some(cli) = find_cua_driver_cli()
            && is_cua_driver_daemon_running(&cli)
        {
            let backend = CuaDriverCliBackend::new(cli);
            backend.start_session()?;
            return Ok((
                Self::CuaDriverCli(backend),
                true,
                "cua-driver-background",
                "cua-driver".to_owned(),
            ));
        }

        compile_swift_driver(swift_src, swift_bin)?;
        let mut swift = SwiftDriver::spawn(swift_bin)?;
        let ping = swift.ping()?;
        let ax_trusted = ping.get("ax_trusted").and_then(Value::as_bool).unwrap_or(false);
        let screen_capture_access = ping
            .get("screen_capture_access")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !screen_capture_access {
            return Err(
                "No Screen Recording-authorized capture backend available: `cua-driver` daemon is not running and `CGPreflightScreenCaptureAccess() == false` for `cua-pair-driver`. Start `cua-driver` or grant Screen Recording permission in System Settings -> Privacy & Security -> Screen & System Audio Recording."
                    .to_owned(),
            );
        }
        // The two test windows overlap. Never deliver an event to the foreground app.
        let post_mode = "pid";
        Ok((Self::Swift(swift), ax_trusted, post_mode, "swift".to_owned()))
    }

    /// Finds the largest normal layer-0 window for `pid`.
    pub fn find_window(&mut self, pid: u32) -> Result<WindowGeometry, String> {
        match self {
            Self::CuaDriverCli(b) => b.find_window(pid),
            Self::Swift(s) => s.find_window(pid),
        }
    }

    /// Resizes and positions the window to `(x, y, width, height)` and returns verified readback geometry.
    pub fn set_window_bounds(
        &mut self,
        win: &WindowGeometry,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Result<WindowGeometry, String> {
        match self {
            Self::CuaDriverCli(b) => b.set_window_frame(win.pid, win.window_id, x, y, width, height),
            Self::Swift(s) => s.set_window_bounds(win.pid, x, y, width, height),
        }
    }

    /// Captures a lossless occlusion-free single-window PNG (zero AX tree walk).
    pub fn capture(&mut self, win: &WindowGeometry, out_path: &Path) -> Result<CaptureMetadata, String> {
        match self {
            Self::CuaDriverCli(b) => b.capture(win, out_path),
            Self::Swift(s) => s.capture(win.window_id, win.pid, out_path),
        }
    }

    /// Moves cursor using **window-local** logical coordinates `(lx, ly)`.
    pub fn move_local(&mut self, win: &WindowGeometry, lx: f64, ly: f64, post: &str) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(b) => b.move_local(win, lx, ly),
            Self::Swift(s) => s.move_to(win.pid, win.x + lx, win.y + ly, post),
        }
    }

    /// Clicks at **window-local** logical coordinates `(lx, ly)`.
    pub fn click_local(
        &mut self,
        win: &WindowGeometry,
        lx: f64,
        ly: f64,
        button: &str,
        post: &str,
    ) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(b) => b.click_local(win, lx, ly, button),
            Self::Swift(s) => s.click(win.pid, win.x + lx, win.y + ly, button, post),
        }
    }

    /// Sends a single key press or modifier keychord (`mods`: e.g. `["ctrl"]`, `["cmd", "shift"]`).
    pub fn key(&mut self, win: &WindowGeometry, key: &str, mods: &[&str], post: &str) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(b) => b.key(win, key, mods),
            Self::Swift(s) => s.key(win.pid, key, mods, post),
        }
    }

    /// Sends Unicode text into the window, optionally focusing via window-local `(lx, ly)` click.
    pub fn type_text_local(
        &mut self,
        win: &WindowGeometry,
        text: &str,
        focus_xy: Option<(f64, f64)>,
        post: &str,
    ) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(b) => b.type_text_local(win, text, focus_xy),
            Self::Swift(s) => {
                if let Some((lx, ly)) = focus_xy {
                    let _ = s.click(win.pid, win.x + lx, win.y + ly, "left", post);
                }
                s.type_text(win.pid, text, post)
            }
        }
    }

    /// Parks the cursor at a fixed safe window-local anchor point.
    pub fn park_cursor_local(&mut self, win: &WindowGeometry, lx: f64, ly: f64, post: &str) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(b) => b.move_local(win, lx, ly),
            Self::Swift(s) => s.park_cursor(win.pid, win.x + lx, win.y + ly, post),
        }
    }

    /// Waits deterministically for `ms` milliseconds.
    pub fn wait_ms(&mut self, ms: u64) -> Result<(), String> {
        match self {
            Self::CuaDriverCli(_) => {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                Ok(())
            }
            Self::Swift(s) => s.wait_ms(ms),
        }
    }
}

/// Locates `cua-driver` binary on `PATH` or at `$HOME/.local/bin/cua-driver`.
#[must_use]
pub fn find_cua_driver_cli() -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join("cua-driver");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let fallback = PathBuf::from(home).join(".local").join("bin").join("cua-driver");
        if fallback.is_file() {
            return Some(fallback);
        }
    }
    None
}

fn is_cua_driver_daemon_running(cli: &Path) -> bool {
    let Ok(out) = Command::new(cli).arg("status").output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.contains("daemon is running")
}

/// Parses a PNG IHDR header directly for `(pixel_width, pixel_height)`.
#[must_use]
pub fn read_png_dims(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 24];
    f.read_exact(&mut buf).ok()?;
    if &buf[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let h = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
    Some((w, h))
}

/// Parses the largest layer-0 window for `pid` from a `cua-driver call list_windows` JSON reply.
#[must_use]
pub fn parse_best_window_from_list(val: &Value, pid: u32, default_scale: f64) -> Option<WindowGeometry> {
    let arr = val.get("windows").and_then(Value::as_array)?;
    let mut best: Option<(f64, WindowGeometry)> = None;
    for entry in arr {
        let w_pid = entry.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32;
        if w_pid != pid {
            continue;
        }
        let layer = entry.get("layer").and_then(Value::as_i64).unwrap_or(-1);
        if layer != 0 {
            continue;
        }
        let Some(b) = entry.get("bounds").and_then(Value::as_object) else {
            continue;
        };
        let x = b.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let y = b.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        let width = b.get("width").and_then(Value::as_f64).unwrap_or(0.0);
        let height = b.get("height").and_then(Value::as_f64).unwrap_or(0.0);
        if width < 400.0 || height < 300.0 {
            continue;
        }
        let area = width * height;
        let window_id = entry.get("window_id").and_then(Value::as_u64).unwrap_or(0) as u32;
        if window_id == 0 {
            continue;
        }
        let geom = WindowGeometry {
            window_id,
            pid,
            x,
            y,
            width,
            height,
            backing_scale: default_scale,
            traffic_light_inset: None,
        };
        if best.as_ref().is_none_or(|(best_area, _)| area > *best_area) {
            best = Some((area, geom));
        }
    }
    best.map(|(_, g)| g)
}

/// Backend powered by the running TCC-authorized `cua-driver` daemon CLI.
pub struct CuaDriverCliBackend {
    cli_path: PathBuf,
    window_scales: HashMap<u32, f64>,
}

impl CuaDriverCliBackend {
    /// Creates a new CLI backend handle scoped to session `"cua-pair"`.
    #[must_use]
    pub fn new(cli_path: PathBuf) -> Self {
        Self {
            cli_path,
            window_scales: HashMap::new(),
        }
    }

    fn call_tool(&self, tool: &str, payload: &Value) -> Result<Value, String> {
        let arg_json = serde_json::to_string(payload).map_err(|e| format!("json encode: {e}"))?;
        let out = Command::new(&self.cli_path)
            .args(["call", tool, &arg_json])
            .output()
            .map_err(|e| format!("failed invoking `{} call {tool}`: {e}", self.cli_path.display()))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            return Err(format!(
                "cua-driver `{tool}` failed (status {}): {} {}",
                out.status,
                stdout.trim(),
                stderr.trim()
            ));
        }
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(trimmed).map_err(|e| {
            format!("invalid JSON from `cua-driver call {tool}`: {e} (raw: {trimmed})")
        })
    }

    fn scale_for(&self, win: &WindowGeometry) -> f64 {
        self.window_scales
            .get(&win.window_id)
            .copied()
            .unwrap_or(win.backing_scale)
    }

    fn window_target(win: &WindowGeometry) -> Value {
        json!({
            "kind": "window",
            "pid": win.pid,
            "window_id": win.window_id,
        })
    }

    /// Starts or revives the idempotent `"cua-pair"` session label.
    pub fn start_session(&self) -> Result<(), String> {
        let _ = self.call_tool("start_session", &json!({ "session": CUA_SESSION }))?;
        Ok(())
    }

    /// Finds the largest normal layer-0 window for `pid`.
    pub fn find_window(&mut self, pid: u32) -> Result<WindowGeometry, String> {
        let val = self.call_tool("list_windows", &json!({ "pid": pid, "session": CUA_SESSION }))?;
        parse_best_window_from_list(&val, pid, 2.0)
            .ok_or_else(|| format!("cua-driver list_windows found no layer-0 window for pid={pid}"))
    }

    /// Sets exact window frame via `set_window_frame` and reads back verified geometry.
    pub fn set_window_frame(
        &mut self,
        pid: u32,
        window_id: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Result<WindowGeometry, String> {
        let _ = self.call_tool(
            "set_window_frame",
            &json!({
                "pid": pid,
                "window_id": window_id,
                "x": x,
                "y": y,
                "width": width,
                "height": height,
                "session": CUA_SESSION,
            }),
        )?;
        self.find_window(pid)
    }

    /// Captures a lossless single-window PNG with zero AX tree walk.
    pub fn capture(&mut self, win: &WindowGeometry, out_path: &Path) -> Result<CaptureMetadata, String> {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating `{}`: {e}", parent.display()))?;
        }
        let abs_path = if out_path.is_absolute() {
            out_path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| format!("current_dir failed: {e}"))?
                .join(out_path)
        };
        let abs_str = abs_path.to_str().ok_or("non-UTF8 screenshot output path")?;
        let _ = self.call_tool(
            "get_window_state",
            &json!({
                "pid": win.pid,
                "window_id": win.window_id,
                "include_accessibility_tree": false,
                "max_image_dimension": 0,
                "screenshot_format": "png",
                "screenshot_out_file": abs_str,
                "session": CUA_SESSION,
            }),
        )?;
        let (pw, ph) = read_png_dims(&abs_path)
            .ok_or_else(|| format!("invalid PNG written to `{}`", abs_path.display()))?;
        let scale = if win.width > 0.0 {
            f64::from(pw) / win.width
        } else {
            f64::from(pw) / 1280.0
        };
        self.window_scales.insert(win.window_id, scale);
        Ok(CaptureMetadata {
            method: "cua-driver".to_owned(),
            path: abs_str.to_owned(),
            pixel_width: pw,
            pixel_height: ph,
            logical_width: win.width,
            logical_height: win.height,
            backing_scale: scale,
            traffic_light_inset: None,
        })
    }

    /// Moves cursor in background mode using PNG screenshot-pixel coordinates (`logical * scale`).
    pub fn move_local(&mut self, win: &WindowGeometry, lx: f64, ly: f64) -> Result<(), String> {
        let s = self.scale_for(win);
        let _ = self.call_tool(
            "move_cursor",
            &json!({
                "target": Self::window_target(win),
                "x": (lx * s).round(),
                "y": (ly * s).round(),
                "delivery_mode": "background",
                "session": CUA_SESSION,
            }),
        )?;
        Ok(())
    }

    /// Clicks in background mode using PNG screenshot-pixel coordinates (`logical * scale`).
    pub fn click_local(
        &mut self,
        win: &WindowGeometry,
        lx: f64,
        ly: f64,
        button: &str,
    ) -> Result<(), String> {
        let s = self.scale_for(win);
        let _ = self.call_tool(
            "click",
            &json!({
                "target": Self::window_target(win),
                "x": (lx * s).round(),
                "y": (ly * s).round(),
                "button": button,
                "count": 1,
                "delivery_mode": "background",
                "session": CUA_SESSION,
            }),
        )?;
        Ok(())
    }

    /// Sends a single key press or modifier chord in background mode.
    pub fn key(&mut self, win: &WindowGeometry, key: &str, mods: &[&str]) -> Result<(), String> {
        let mapped_key = match key {
            "Escape" | "Esc" => "escape",
            "Enter" | "Return" => "return",
            other => other,
        };
        if mods.is_empty() {
            let _ = self.call_tool(
                "press_key",
                &json!({
                    "target": Self::window_target(win),
                    "key": mapped_key,
                    "delivery_mode": "background",
                    "session": CUA_SESSION,
                }),
            )?;
        } else {
            let mut keys: Vec<String> = mods.iter().map(|m| (*m).to_owned()).collect();
            keys.push(mapped_key.to_owned());
            let _ = self.call_tool(
                "hotkey",
                &json!({
                    "target": Self::window_target(win),
                    "keys": keys,
                    "delivery_mode": "background",
                    "session": CUA_SESSION,
                }),
            )?;
        }
        Ok(())
    }

    /// Sends Unicode text in background mode, optionally focusing at `(lx, ly)` first.
    pub fn type_text_local(
        &mut self,
        win: &WindowGeometry,
        text: &str,
        focus_xy: Option<(f64, f64)>,
    ) -> Result<(), String> {
        let mut payload = json!({
            "target": Self::window_target(win),
            "text": text,
            "delivery_mode": "background",
            "session": CUA_SESSION,
        });
        if let Some((lx, ly)) = focus_xy {
            let s = self.scale_for(win);
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("x".to_owned(), json!((lx * s).round()));
                obj.insert("y".to_owned(), json!((ly * s).round()));
            }
        }
        let _ = self.call_tool("type_text", &payload)?;
        Ok(())
    }
}

impl Drop for CuaDriverCliBackend {
    fn drop(&mut self) {
        let _ = Command::new(&self.cli_path)
            .args(["call", "end_session", r#"{"session":"cua-pair"}"#])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Compiles `scripts/macos-cua-pair/cua_pair_driver.swift` to `out_bin` via `/usr/bin/swiftc`.
pub fn compile_swift_driver(src_swift: &Path, out_bin: &Path) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("cua-pair native driver requires macOS".to_owned());
    }
    let needs_build = match (std::fs::metadata(src_swift), std::fs::metadata(out_bin)) {
        (Ok(src_m), Ok(bin_m)) => src_m.modified().ok() > bin_m.modified().ok(),
        _ => true,
    };
    if !needs_build {
        return Ok(());
    }
    if let Some(parent) = out_bin.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating `{}`: {e}", parent.display()))?;
    }
    let status = Command::new("/usr/bin/swiftc")
        .args([
            "-O",
            src_swift.to_str().ok_or("non-UTF8 swift source path")?,
            "-o",
            out_bin.to_str().ok_or("non-UTF8 driver output path")?,
            "-framework",
            "CoreGraphics",
            "-framework",
            "ApplicationServices",
            "-framework",
            "AppKit",
            "-framework",
            "Foundation",
        ])
        .status()
        .map_err(|e| format!("failed invoking /usr/bin/swiftc: {e}"))?;
    if !status.success() {
        return Err(format!("swiftc failed with status {status}"));
    }
    Ok(())
}

/// Active child `cua-pair-driver` JSON-lines session.
pub struct SwiftDriver {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl SwiftDriver {
    /// Spawns the compiled `cua-pair-driver` binary in stdin/stdout RPC mode.
    pub fn spawn(bin: &Path) -> Result<Self, String> {
        let mut child = Command::new(bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("failed spawning `{}`: {e}", bin.display()))?;
        let stdin = child.stdin.take().ok_or("missing driver stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("missing driver stdout")?);
        Ok(Self { child, stdin, stdout })
    }

    /// Sends one JSON command and reads the single-line JSON reply.
    pub fn call(&mut self, payload: Value) -> Result<Value, String> {
        let line = serde_json::to_string(&payload).map_err(|e| format!("json encode: {e}"))?;
        writeln!(self.stdin, "{line}").map_err(|e| format!("driver stdin write: {e}"))?;
        self.stdin.flush().map_err(|e| format!("driver stdin flush: {e}"))?;
        let mut resp = String::new();
        let n = self
            .stdout
            .read_line(&mut resp)
            .map_err(|e| format!("driver stdout read: {e}"))?;
        if n == 0 {
            return Err("cua-pair-driver exited unexpectedly".to_owned());
        }
        let val: Value = serde_json::from_str(resp.trim())
            .map_err(|e| format!("invalid driver JSON `{}`: {e}", resp.trim()))?;
        if val.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(format!("driver error for {line}: {val}"));
        }
        Ok(val)
    }

    /// Queries backing scale, display dims, Accessibility trust, and Screen Recording access.
    pub fn ping(&mut self) -> Result<Value, String> {
        self.call(json!({ "cmd": "ping" }))
    }

    /// Finds the largest normal layer-0 window for `pid`.
    pub fn find_window(&mut self, pid: u32) -> Result<WindowGeometry, String> {
        let val = self.call(json!({
            "cmd": "find_window",
            "pid": pid,
            "min_width": 400,
            "min_height": 300,
        }))?;
        serde_json::from_value(val).map_err(|e| format!("bad find_window response: {e}"))
    }

    /// Positions and resizes the largest window of `pid` to `(x, y, width, height)`.
    pub fn set_window_bounds(
        &mut self,
        pid: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Result<WindowGeometry, String> {
        let val = self.call(json!({
            "cmd": "set_window_bounds",
            "pid": pid,
            "x": x,
            "y": y,
            "width": width,
            "height": height,
        }))?;
        serde_json::from_value(val).map_err(|e| format!("bad set_window_bounds response: {e}"))
    }

    /// Captures an occlusion-free single-window PNG by `CGWindowID`.
    pub fn capture(&mut self, window_id: u32, pid: u32, out_path: &Path) -> Result<CaptureMetadata, String> {
        let out_str = out_path.to_str().ok_or("non-UTF8 capture path")?;
        let val = self.call(json!({
            "cmd": "capture",
            "window_id": window_id,
            "pid": pid,
            "out": out_str,
        }))?;
        serde_json::from_value(val).map_err(|e| format!("bad capture response: {e}"))
    }

    /// Moves cursor (or posts pid-targeted move) to global logical coordinates.
    pub fn move_to(&mut self, pid: u32, x: f64, y: f64, post: &str) -> Result<(), String> {
        let _ = self.call(json!({ "cmd": "move", "pid": pid, "x": x, "y": y, "post": post }))?;
        Ok(())
    }

    /// Sends left or right click at global logical coordinates.
    pub fn click(&mut self, pid: u32, x: f64, y: f64, button: &str, post: &str) -> Result<(), String> {
        let _ = self.call(json!({
            "cmd": "click", "pid": pid, "x": x, "y": y, "button": button, "count": 1, "post": post
        }))?;
        Ok(())
    }

    /// Sends a deterministic keychord (`mods`: e.g. `["cmd", "shift"]`).
    pub fn key(&mut self, pid: u32, key: &str, mods: &[&str], post: &str) -> Result<(), String> {
        let _ = self.call(json!({
            "cmd": "key", "pid": pid, "key": key, "mods": mods, "post": post
        }))?;
        Ok(())
    }

    /// Sends Unicode text via `CGEvent`.
    pub fn type_text(&mut self, pid: u32, text: &str, post: &str) -> Result<(), String> {
        let _ = self.call(json!({
            "cmd": "type_text", "pid": pid, "text": text, "post": post
        }))?;
        Ok(())
    }

    /// Parks the cursor at a fixed safe anchor point.
    pub fn park_cursor(&mut self, pid: u32, x: f64, y: f64, post: &str) -> Result<(), String> {
        let _ = self.call(json!({
            "cmd": "park_cursor", "pid": pid, "x": x, "y": y, "post": post
        }))?;
        Ok(())
    }

    /// Sleeps deterministically inside the driver.
    pub fn wait_ms(&mut self, ms: u64) -> Result<(), String> {
        let _ = self.call(json!({ "cmd": "wait_ms", "ms": ms }))?;
        Ok(())
    }
}

impl Drop for SwiftDriver {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "{{\"cmd\":\"quit\"}}");
        let _ = self.stdin.flush();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// Resolves default driver binary path (`target/cua-pair/bin/cua-pair-driver`).
#[must_use]
pub fn default_driver_bin(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join("target")
        .join("cua-pair")
        .join("bin")
        .join("cua-pair-driver")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_largest_layer0_window_from_cua_driver_list_windows() {
        let sample = json!({
            "current_space_id": 5,
            "windows": [
                {
                    "pid": 123,
                    "layer": 0,
                    "window_id": 10,
                    "bounds": { "x": 0.0, "y": 0.0, "width": 500.0, "height": 500.0 }
                },
                {
                    "pid": 123,
                    "layer": 24,
                    "window_id": 11,
                    "bounds": { "x": 0.0, "y": 0.0, "width": 1512.0, "height": 982.0 }
                },
                {
                    "pid": 123,
                    "layer": 0,
                    "window_id": 42,
                    "bounds": { "x": 60.0, "y": 60.0, "width": 1280.0, "height": 800.0 }
                },
                {
                    "pid": 999,
                    "layer": 0,
                    "window_id": 77,
                    "bounds": { "x": 0.0, "y": 0.0, "width": 1920.0, "height": 1080.0 }
                }
            ]
        });
        let win = parse_best_window_from_list(&sample, 123, 2.0).expect("largest layer-0");
        assert_eq!(win.window_id, 42);
        assert_eq!((win.width, win.height), (1280.0, 800.0));
        assert_eq!(win.backing_scale, 2.0);
    }
}
