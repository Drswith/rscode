//! Deterministic macOS dual-real-window `cua-pair` runner and connected-component
//! auto diff-cluster slicer (`ADR-0011` Decision A / `DRS-354`).
//!
//! Pure Rust (`#![forbid(unsafe_code)]`), zero new crates. All macOS CoreGraphics /
//! `CGEvent` / `CGWindowID` operations live strictly in
//! `scripts/macos-cua-pair/cua_pair_driver.swift`.

pub mod cluster;
pub mod dom_map;
pub mod driver;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::visual_audit::pixel_check::{FULL_WINDOW_HEIGHT, FULL_WINDOW_WIDTH};
use crate::visual_audit::png_codec::RgbImage;

pub use cluster::{
    DEFAULT_DILATION_RADIUS, DEFAULT_MAX_CLUSTERS_PER_FRAME, DEFAULT_MIN_CLUSTER_PIXELS,
    DEFAULT_TRIPTYCH_PAD, DiffClusterRecord, RawDiffCluster, cluster_mismatch_mask,
    compute_structural_mismatch_mask, dilate_mask, normalize_to_logical, render_cluster_triptych,
    slice_frame_pair,
};
pub use dom_map::{ClusterRect, DomSelectorHint, RefDomBoxIndex, vscode_src_hints_for};
pub use driver::{
    CaptureMetadata, CuaBackend, CuaDriverCliBackend, SwiftDriver, TrafficLightInset,
    WindowGeometry, compile_swift_driver, default_driver_bin,
};

/// Default VS Code binary path on macOS.
pub const DEFAULT_VSCODE_MACOS_BIN: &str =
    "/Applications/Visual Studio Code.app/Contents/MacOS/Code";

/// Configuration for `cargo xtask cua-pair`.
#[derive(Clone, Debug)]
pub struct CuaPairOptions {
    /// Repository root directory.
    pub workspace_root: PathBuf,
    /// Output directory (`target/cua-pair`).
    pub out_dir: PathBuf,
    /// Optional explicit `rscode` release binary path.
    pub rscode_bin: Option<PathBuf>,
    /// Optional explicit `Visual Studio Code` binary path.
    pub vscode_bin: Option<PathBuf>,
    /// Fast smoke mode (single mode + 2 frames).
    pub smoke: bool,
    /// Modes to execute (e.g. `["dark_2026_modern"]`).
    pub modes: Vec<String>,
    /// Frame IDs to execute.
    pub frames: Vec<String>,
}

/// Recorded window capture metadata for one side of a dual-window pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SideCaptureMeta {
    /// Raw captured pixel width.
    pub pixel_width: u32,
    /// Raw captured pixel height.
    pub pixel_height: u32,
    /// Reported logical window width.
    pub logical_width: f64,
    /// Reported logical window height.
    pub logical_height: f64,
    /// Reported backing scale (`2.0` on Retina, `1.0` on non-Retina).
    pub backing_scale: f64,
    /// Capture backend used.
    pub method: String,
    /// Optional measured macOS traffic-light button inset.
    #[serde(default)]
    pub traffic_light_inset: Option<TrafficLightInset>,
}

impl From<&CaptureMetadata> for SideCaptureMeta {
    fn from(m: &CaptureMetadata) -> Self {
        Self {
            pixel_width: m.pixel_width,
            pixel_height: m.pixel_height,
            logical_width: m.logical_width,
            logical_height: m.logical_height,
            backing_scale: m.backing_scale,
            method: m.method.clone(),
            traffic_light_inset: m.traffic_light_inset.clone(),
        }
    }
}

/// Diff-cluster report for a single `(mode, frame_id)` real-window pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameClusterReport {
    /// Theme/shell mode ID.
    pub mode: String,
    /// Captured frame ID.
    pub frame_id: String,
    /// Normalized comparison viewport width (`1280`).
    pub normalized_width: u32,
    /// Normalized comparison viewport height (`800`).
    pub normalized_height: u32,
    /// Total structural mismatch pixels (`> 3/255`).
    pub total_mismatch_pixels: usize,
    /// Structural mismatch ratio (`0.0..=1.0`).
    pub mismatch_ratio: f64,
    /// VS Code capture metadata.
    pub vscode_capture: SideCaptureMeta,
    /// rscode capture metadata.
    pub rscode_capture: SideCaptureMeta,
    /// Clusters sorted descending by `mismatch_pixels`.
    pub clusters: Vec<DiffClusterRecord>,
}

/// Top-level JSON written to `target/cua-pair/diff-clusters.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffClustersManifest {
    /// Schema revision (`1`).
    pub schema_version: u32,
    /// Target logical viewport (`[1280, 800]`).
    pub viewport: [u32; 2],
    /// Backend name (`"cua-driver"` or `"swift"`).
    pub backend: String,
    /// Whether macOS Accessibility permission was granted to the driver backend.
    pub driver_ax_trusted: bool,
    /// Event posting mode used (window-targeted background or `"pid"`).
    pub event_post_mode: String,
    /// Dilation radius used for connected-component clustering.
    pub dilation_radius: usize,
    /// Per-frame cluster summaries.
    pub frames: Vec<FrameClusterReport>,
}

/// Return summary from [`run_cua_pair`].
#[derive(Clone, Debug)]
pub struct CuaPairOutcome {
    /// Path to `diff-clusters.json`.
    pub manifest_path: PathBuf,
    /// Parsed manifest summary.
    pub manifest: DiffClustersManifest,
}

#[derive(Clone, Copy)]
struct ModeConfig {
    id: &'static str,
    color_theme: &'static str,
    modern_ui: bool,
}

fn resolve_mode(id: &str) -> Result<ModeConfig, String> {
    match id {
        "dark_2026_modern" => Ok(ModeConfig {
            id: "dark_2026_modern",
            color_theme: "Dark 2026",
            modern_ui: true,
        }),
        "light_2026_modern" => Ok(ModeConfig {
            id: "light_2026_modern",
            color_theme: "Light 2026",
            modern_ui: true,
        }),
        "dark_modern_classic" => Ok(ModeConfig {
            id: "dark_modern_classic",
            color_theme: "Dark Modern",
            modern_ui: false,
        }),
        other => Err(format!("unsupported cua-pair mode `{other}`")),
    }
}

/// RAII guard ensuring spawned desktop app PIDs are always terminated and temp dirs cleaned up.
struct ProcessGuard {
    children: Vec<(&'static str, Child)>,
    temp_dirs: Vec<PathBuf>,
}

impl ProcessGuard {
    fn new() -> Self {
        Self {
            children: Vec::new(),
            temp_dirs: Vec::new(),
        }
    }

    fn track_child(&mut self, label: &'static str, child: Child) {
        self.children.push((label, child));
    }

    fn track_temp(&mut self, dir: PathBuf) {
        self.temp_dirs.push(dir);
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        for (_label, mut child) in self.children.drain(..) {
            let pid = child.id();
            if child.try_wait().ok().flatten().is_none() {
                // Attempt graceful termination first so Chromium/Electron helpers unwind cleanly.
                let _ = Command::new("/bin/kill")
                    .args(["-TERM", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    if child.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        for dir in self.temp_dirs.drain(..) {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Runs the deterministic macOS dual-real-window `cua-pair` pipeline.
pub fn run_cua_pair(opts: &CuaPairOptions) -> Result<CuaPairOutcome, String> {
    if !cfg!(target_os = "macos") {
        return Err("cargo xtask cua-pair is currently macOS-only (ADR-0011 Decision A)".to_owned());
    }
    let vscode_bin = opts
        .vscode_bin
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_VSCODE_MACOS_BIN));
    if !vscode_bin.exists() {
        return Err(format!("VS Code binary not found at `{}`", vscode_bin.display()));
    }
    let rscode_bin = resolve_rscode_bin(&opts.workspace_root, opts.rscode_bin.as_deref())?;

    let swift_src = opts
        .workspace_root
        .join("scripts")
        .join("macos-cua-pair")
        .join("cua_pair_driver.swift");
    let driver_bin = default_driver_bin(&opts.workspace_root);
    compile_swift_driver(&swift_src, &driver_bin)?;

    let ref_dom_path = opts
        .workspace_root
        .join("specs")
        .join("vscode-1.151.1-ref")
        .join("ref-dom-boxes.json");
    let dom_index = RefDomBoxIndex::load(&ref_dom_path)?;

    let mode_ids: Vec<String> = if !opts.modes.is_empty() {
        opts.modes.clone()
    } else if opts.smoke {
        vec!["dark_2026_modern".to_owned()]
    } else {
        vec![
            "dark_2026_modern".to_owned(),
            "light_2026_modern".to_owned(),
            "dark_modern_classic".to_owned(),
        ]
    };
    let frame_ids: Vec<String> = if !opts.frames.is_empty() {
        opts.frames.clone()
    } else if opts.smoke {
        vec![
            "smoke_01_initial_explorer_300px".to_owned(),
            "smoke_02_command_palette_open".to_owned(),
        ]
    } else {
        vec![
            "smoke_01_initial_explorer_300px".to_owned(),
            "smoke_02_command_palette_open".to_owned(),
            "smoke_03_panel_terminal_open".to_owned(),
            "search".to_owned(),
            "source_control".to_owned(),
            "status_context".to_owned(),
        ]
    };

    fs::create_dir_all(&opts.out_dir)
        .map_err(|e| format!("failed creating `{}`: {e}", opts.out_dir.display()))?;

    let (mut backend, ax_trusted, post_mode, backend_name) =
        CuaBackend::auto_select(&swift_src, &driver_bin)?;

    let mut frame_reports = Vec::new();
    for mode_id in &mode_ids {
        let mode_cfg = resolve_mode(mode_id)?;
        let reports = run_single_mode(
            &mut backend,
            &opts.out_dir,
            &vscode_bin,
            &rscode_bin,
            mode_cfg,
            &frame_ids,
            &dom_index,
            post_mode,
        )?;
        frame_reports.extend(reports);
    }

    let manifest = DiffClustersManifest {
        schema_version: 1,
        viewport: [FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT],
        backend: backend_name,
        driver_ax_trusted: ax_trusted,
        event_post_mode: post_mode.to_owned(),
        dilation_radius: DEFAULT_DILATION_RADIUS,
        frames: frame_reports,
    };
    let manifest_path = opts.out_dir.join("diff-clusters.json");
    let json_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("failed serializing diff-clusters.json: {e}"))?;
    fs::write(&manifest_path, json_text)
        .map_err(|e| format!("failed writing `{}`: {e}", manifest_path.display()))?;

    Ok(CuaPairOutcome {
        manifest_path,
        manifest,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_single_mode(
    driver: &mut CuaBackend,
    out_dir: &Path,
    vscode_bin: &Path,
    rscode_bin: &Path,
    mode: ModeConfig,
    frame_ids: &[String],
    dom_index: &RefDomBoxIndex,
    post_mode: &str,
) -> Result<Vec<FrameClusterReport>, String> {
    let mode_short = match mode.id {
        "dark_2026_modern" => "d26",
        "light_2026_modern" => "l26",
        "dark_modern_classic" => "dmc",
        _ => "m",
    };
    let ts_suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() % 100_000);
    // Keep Unix domain socket `<user-data-dir>/1.15-main.sock` well under macOS's 104-byte sun_path limit.
    let tmp_base = if cfg!(target_os = "macos") {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    let tmp_root = tmp_base.join(format!("rsc-{}-{mode_short}-{ts_suffix}", std::process::id()));
    let ws_dir = tmp_root.join("ws");
    let vscode_ud = tmp_root.join("vu");
    let vscode_ext = tmp_root.join("ve");
    let rscode_ud = tmp_root.join("ru");
    let rscode_ext = tmp_root.join("re");
    let mut guard = ProcessGuard::new();
    guard.track_temp(tmp_root.clone());

    create_fixture_workspace(&ws_dir)?;
    fs::write(tmp_root.join(".zshrc"), "PROMPT='$ '\nRPROMPT=''\n")
        .map_err(|e| format!("failed writing fixture prompt: {e}"))?;
    seed_isolated_profiles(&vscode_ud, &vscode_ext, &rscode_ud, &rscode_ext, mode)?;

    // Launch isolated Visual Studio Code 1.151.1 (never `open` / `osascript` / `focus()`).
    let vscode_child = Command::new(vscode_bin)
        .args([
            format!("--user-data-dir={}", vscode_ud.display()),
            format!("--extensions-dir={}", vscode_ext.display()),
            "--locale=en-US".to_owned(),
            "--disable-workspace-trust".to_owned(),
            "--disable-background-networking".to_owned(),
            "--skip-welcome".to_owned(),
            "--skip-release-notes".to_owned(),
            "--force-color-profile=srgb".to_owned(),
            "--window-size=1280,800".to_owned(),
            "--new-window".to_owned(),
            ws_dir.display().to_string(),
        ])
        .env("PS1", "$ ")
        .env("PROMPT_COMMAND", "")
        .env("ENV", "")
        .env("ZDOTDIR", &tmp_root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed spawning VS Code: {e}"))?;
    let vscode_pid = vscode_child.id();
    guard.track_child("vscode", vscode_child);

    // Launch isolated target/release/rscode alongside VS Code on the same screen.
    let rscode_child = Command::new(rscode_bin)
        .args([
            "--new-window".to_owned(),
            "--user-data-dir".to_owned(),
            rscode_ud.display().to_string(),
            "--extensions-dir".to_owned(),
            rscode_ext.display().to_string(),
            ws_dir.display().to_string(),
        ])
        .env("PS1", "$ ")
        .env("PROMPT_COMMAND", "")
        .env("ENV", "")
        .env("ZDOTDIR", &tmp_root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed spawning rscode `{}`: {e}", rscode_bin.display()))?;
    let rscode_pid = rscode_child.id();
    guard.track_child("rscode", rscode_child);

    // Wait for both real windows to appear via CGWindowListCopyWindowInfo.
    let mut vscode_win = wait_for_window(driver, vscode_pid, Duration::from_secs(25), "VS Code")?;
    let mut rscode_win = wait_for_window(driver, rscode_pid, Duration::from_secs(20), "rscode")?;

    // Resize/position both windows to exact 1280x800 and verify readback.
    let width = f64::from(FULL_WINDOW_WIDTH);
    let height = f64::from(FULL_WINDOW_HEIGHT);
    for win in [&mut vscode_win, &mut rscode_win] {
        *win = driver.set_window_bounds(win, 60.0, 60.0, width, height)?;
    }

    // Allow initial startup rendering and async git status to settle.
    driver.wait_ms(3200)?;
    // Background pointer events require a fresh window screenshot and its scale.
    for win in [&mut vscode_win, &mut rscode_win] {
        *win = driver.find_window(win.pid)?;
        if win.width != width || win.height != height {
            return Err(format!("unexpected window geometry for PID {}: {}x{}", win.pid, win.width, win.height));
        }
        driver.capture(win, &tmp_root.join(format!("warmup-{}.png", win.pid)))?;
    }
    driver.key(&vscode_win, "Escape", &[], post_mode)?;
    driver.key(&rscode_win, "Escape", &[], post_mode)?;
    driver.wait_ms(250)?;

    let mut reports = Vec::new();
    for frame_id in frame_ids {
        let preferred_states = prepare_frame_on_both(
            driver,
            &vscode_win,
            &rscode_win,
            frame_id,
            post_mode,
        )?;

        // Park cursor at fixed safe anchor and let hover/scrollbar settle before capture.
        driver.park_cursor_local(&vscode_win, 640.0, 786.0, post_mode)?;
        driver.park_cursor_local(&rscode_win, 640.0, 786.0, post_mode)?;
        driver.wait_ms(250)?;

        let raw_dir = out_dir.join("raw").join(mode.id);
        let vscode_raw_path = raw_dir.join(format!("{frame_id}_vscode.png"));
        let rscode_raw_path = raw_dir.join(format!("{frame_id}_rscode.png"));

        let v_meta = driver.capture(&vscode_win, &vscode_raw_path)?;
        let r_meta = driver.capture(&rscode_win, &rscode_raw_path)?;

        let v_img = RgbImage::load_png(&vscode_raw_path)?;
        let r_img = RgbImage::load_png(&rscode_raw_path)?;
        let v_norm = normalize_to_logical(
            &v_img,
            FULL_WINDOW_WIDTH,
            FULL_WINDOW_HEIGHT,
            v_meta.backing_scale,
        );
        let r_norm = normalize_to_logical(
            &r_img,
            FULL_WINDOW_WIDTH,
            FULL_WINDOW_HEIGHT,
            r_meta.backing_scale,
        );

        let cluster_dir = out_dir.join("clusters").join(mode.id).join(frame_id);
        fs::create_dir_all(&cluster_dir)
            .map_err(|e| format!("failed creating `{}`: {e}", cluster_dir.display()))?;
        let display_prefix = format!("clusters/{}/{frame_id}", mode.id);
        let (total_mismatch, ratio, clusters) = slice_frame_pair(
            &v_norm,
            &r_norm,
            dom_index,
            &preferred_states,
            &cluster_dir,
            &display_prefix,
        )?;

        reports.push(FrameClusterReport {
            mode: mode.id.to_owned(),
            frame_id: frame_id.clone(),
            normalized_width: FULL_WINDOW_WIDTH,
            normalized_height: FULL_WINDOW_HEIGHT,
            total_mismatch_pixels: total_mismatch,
            mismatch_ratio: ratio,
            vscode_capture: SideCaptureMeta::from(&v_meta),
            rscode_capture: SideCaptureMeta::from(&r_meta),
            clusters,
        });

        // Reset transient overlays cleanly after frame capture.
        driver.key(&vscode_win, "Escape", &[], post_mode)?;
        driver.key(&rscode_win, "Escape", &[], post_mode)?;
        driver.wait_ms(120)?;
    }

    drop(guard);
    Ok(reports)
}

fn prepare_frame_on_both(
    driver: &mut CuaBackend,
    vscode_win: &WindowGeometry,
    rscode_win: &WindowGeometry,
    frame_id: &str,
    post_mode: &str,
) -> Result<Vec<&'static str>, String> {
    match frame_id {
        "smoke_01_initial_explorer_300px" => {
            driver.move_local(vscode_win, 640.0, 786.0, post_mode)?;
            driver.move_local(rscode_win, 640.0, 786.0, post_mode)?;
            Ok(vec!["initial"])
        }
        "smoke_02_command_palette_open" => {
            driver.click_local(vscode_win, 640.0, 18.0, "left", post_mode)?;
            driver.click_local(rscode_win, 640.0, 18.0, "left", post_mode)?;
            driver.wait_ms(220)?;
            driver.type_text_local(vscode_win, ">View: Toggle", None, post_mode)?;
            driver.type_text_local(rscode_win, ">View: Toggle", None, post_mode)?;
            driver.wait_ms(260)?;
            Ok(vec!["command_palette", "initial"])
        }
        "search" | "source_control" => {
            let (key, modifier, state) = if frame_id == "search" {
                ("f", "cmd", "view_search")
            } else {
                ("g", "ctrl", "view_scm")
            };
            for win in [vscode_win, rscode_win] {
                driver.key(win, key, &[modifier, "shift"], post_mode)?;
            }
            driver.wait_ms(450)?;
            Ok(vec![state, "initial"])
        }
        "status_context" => {
            for win in [vscode_win, rscode_win] {
                driver.click_local(win, 640.0, 786.0, "right", post_mode)?;
            }
            driver.wait_ms(250)?;
            Ok(vec!["initial"])
        }
        "smoke_03_panel_terminal_open" => {
            driver.key(vscode_win, "`", &["ctrl"], post_mode)?;
            driver.key(rscode_win, "`", &["ctrl"], post_mode)?;
            driver.wait_ms(450)?;
            Ok(vec!["panel_terminal", "initial"])
        }
        _ => Ok(vec!["initial"]),
    }
}

fn wait_for_window(
    driver: &mut CuaBackend,
    pid: u32,
    timeout: Duration,
    label: &str,
) -> Result<WindowGeometry, String> {
    let deadline = Instant::now() + timeout;
    let mut last_err = String::new();
    while Instant::now() < deadline {
        match driver.find_window(pid) {
            Ok(win) => return Ok(win),
            Err(err) => {
                last_err = err;
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    Err(format!("timed out waiting for {label} window (pid={pid}): {last_err}"))
}

fn resolve_rscode_bin(workspace_root: &Path, explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        if !p.exists() {
            return Err(format!("specified rscode binary not found: `{}`", p.display()));
        }
        return Ok(p.to_path_buf());
    }
    let release = workspace_root.join("target").join("release").join("rscode");
    if release.exists() {
        return Ok(release);
    }
    let status = Command::new("cargo")
        .args(["build", "--release", "-p", "rscode"])
        .current_dir(workspace_root)
        .status()
        .map_err(|e| format!("failed invoking cargo build --release -p rscode: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build --release -p rscode failed: {status}"));
    }
    if !release.exists() {
        return Err(format!("expected release binary at `{}`", release.display()));
    }
    Ok(release)
}

fn seed_isolated_profiles(
    vscode_ud: &Path,
    vscode_ext: &Path,
    rscode_ud: &Path,
    rscode_ext: &Path,
    mode: ModeConfig,
) -> Result<(), String> {
    for dir in [
        vscode_ud.join("User"),
        vscode_ext.to_path_buf(),
        rscode_ud.join("User"),
        rscode_ext.to_path_buf(),
    ] {
        fs::create_dir_all(&dir).map_err(|e| format!("failed creating `{}`: {e}", dir.display()))?;
    }

    let settings = json!({
        "window.titleBarStyle": "custom",
        "window.menuStyle": "custom",
        "window.menuBarVisibility": "toggle",
        "window.commandCenter": true,
        "workbench.startupEditor": "none",
        "telemetry.telemetryLevel": "off",
        "security.workspace.trust.enabled": false,
        "update.mode": "none",
        "chat.disableAIFeatures": true,
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.experimental.modernUI": mode.modern_ui,
        "workbench.colorTheme": mode.color_theme,
        "workbench.tips.enabled": false,
        "workbench.enableExperiments": false,
        "extensions.ignoreRecommendations": true,
        "extensions.autoCheckUpdates": false,
        "git.openRepositoryInParentFolders": "never",
        "breadcrumbs.enabled": true,
        "editor.accessibilitySupport": "off",
        "editor.minimap.enabled": false,
        "editor.hover.delay": 50,
        "editor.fontSize": 13,
        "editor.tabSize": 4,
        "editor.cursorBlinking": "solid",
        "editor.occurrencesHighlight": "off",
        "editor.selectionHighlight": false,
        "editor.renderLineHighlight": "all",
        "terminal.integrated.tabs.enabled": true,
        "terminal.integrated.tabs.showActiveTerminal": "always",
        "terminal.integrated.shellIntegration.enabled": false,
        "terminal.integrated.gpuAcceleration": "off",
    });
    let settings_text = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("settings serialize error: {e}"))?;
    fs::write(vscode_ud.join("User").join("settings.json"), &settings_text)
        .map_err(|e| format!("failed writing VS Code settings.json: {e}"))?;
    fs::write(rscode_ud.join("User").join("settings.json"), &settings_text)
        .map_err(|e| format!("failed writing rscode settings.json: {e}"))?;
    Ok(())
}

/// Creates a deterministic fixture workspace outside the repository with git dirty state on `src/lib.rs`.
pub fn create_fixture_workspace(ws_dir: &Path) -> Result<(), String> {
    let mut files: Vec<(String, String)> = vec![
        (
            "src/app.ts".to_owned(),
            [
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
            .join("\n"),
        ),
        (
            "src/lib.rs".to_owned(),
            "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n".to_owned(),
        ),
        (
            "README.md".to_owned(),
            "# rscode CUA Pair Fixture\n\nDeterministic workspace for macOS dual-window captures.\n"
                .to_owned(),
        ),
        (
            ".vscode/settings.json".to_owned(),
            "{\n  \"editor.fontSize\": 13,\n  \"editor.tabSize\": 4\n}\n".to_owned(),
        ),
    ];
    for i in 1..=12 {
        files.push((
            format!("src/modules/mod_{i:02}.ts"),
            format!("export const mod{i:02} = {i};\n"),
        ));
    }
    for (rel, content) in files {
        let dst = ws_dir.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating `{}`: {e}", parent.display()))?;
        }
        fs::write(&dst, content).map_err(|e| format!("failed writing `{}`: {e}", dst.display()))?;
    }

    let git_cmds: &[&[&str]] = &[
        &["init", "-q"],
        &["config", "user.email", "test@rscode.local"],
        &["config", "user.name", "rscode"],
        &["add", "."],
        &["commit", "-q", "-m", "fixture"],
    ];
    for args in git_cmds {
        let _ = Command::new("git")
            .args(*args)
            .current_dir(ws_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fs::write(
        ws_dir.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a.saturating_add(b)\n}\n",
    )
    .map_err(|e| format!("failed modifying fixture src/lib.rs: {e}"))?;
    Ok(())
}
