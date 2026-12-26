//! Typed JSON-lines wrapper around `scripts/macos-cua-pair/cua_pair_driver.swift`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

/// Window discovery / bounds metadata returned by `cua-pair-driver`.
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
    /// Capture path used (`"screencapture"` or `"cgwindow_list_create_image"`).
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

/// Compiles `scripts/macos-cua-pair/cua_pair_driver.swift` to `out_bin` via `/usr/bin/swiftc`.
pub fn compile_swift_driver(src_swift: &Path, out_bin: &Path) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("cua-pair native driver requires macOS".to_owned());
    }
    let needs_build = match (std::fs::metadata(src_swift), std::fs::metadata(out_bin)) {
        (Ok(src_m), Ok(bin_m)) => {
            src_m.modified().ok() > bin_m.modified().ok()
        }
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
        let n = self.stdout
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

    /// Queries backing scale, display dims, and Accessibility trust status.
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

    /// Sends a press + move-out + release cancel-on-leave sequence.
    pub fn press_move_cancel(
        &mut self,
        pid: u32,
        down_x: f64,
        down_y: f64,
        out_x: f64,
        out_y: f64,
        post: &str,
    ) -> Result<(), String> {
        let _ = self.call(json!({
            "cmd": "press_move_cancel",
            "pid": pid,
            "down_x": down_x,
            "down_y": down_y,
            "out_x": out_x,
            "out_y": out_y,
            "post": post,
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
