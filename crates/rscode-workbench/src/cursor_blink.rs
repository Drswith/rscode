//! 2 Hz zero-idle-spin cursor blink state machine for editor and terminal viewports.
//!
//! Design invariants:
//! - Upstream defaults: editor blinking is **enabled** (`true`), terminal blinking is
//!   **disabled** (`false`, solid by default; blinks at 2 Hz when enabled).
//! - Blinks strictly every `500 ms` (2 Hz, never 60fps). Parks immediately on a `Condvar`
//!   when the window blurs, focus leaves, or blinking is disabled (`0%` idle CPU).
//! - Any keypress or cursor movement resets the `500 ms` Solid Hold (`blink_visible = true`).
//! - Headless `cpui-test` mode keeps `driver_enabled = false`, spawning zero background threads
//!   and keeping `blink_visible = true` deterministically with zero allocations.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Half-period of the 2 Hz cursor blink cycle (`500 ms` on, `500 ms` off).
pub const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);
/// Solid-hold duration after any keypress or cursor movement before blinking resumes.
pub const CURSOR_SOLID_HOLD: Duration = Duration::from_millis(500);

struct BlinkShared {
    inner: Mutex<BlinkSharedInner>,
    cvar: Condvar,
    pending_flip: AtomicBool,
}

struct BlinkSharedInner {
    should_run: bool,
    blink_visible: bool,
    next_toggle_at: Instant,
    shutdown: bool,
}

/// Manages 2 Hz cursor blinking with zero idle spin and zero steady-frame allocations.
pub struct CursorBlinkState {
    editor_blink_enabled: bool,
    terminal_blink_enabled: bool,
    window_active: bool,
    window_active_override: Option<bool>,
    editor_focused: bool,
    terminal_focused: bool,
    blink_visible: bool,
    /// `true` in real desktop mode; `false` in headless `cpui-test` (no thread spawned).
    driver_enabled: bool,
    /// `true` when driven deterministically via `advance_virtual` in unit/integration tests.
    virtual_mode: bool,
    virtual_elapsed: Duration,
    shared: Option<Arc<BlinkShared>>,
    worker: Option<JoinHandle<()>>,
}

impl CursorBlinkState {
    /// Creates a new blink state machine. Pass `driver_enabled = true` only for live desktop runs.
    #[must_use]
    pub fn new(driver_enabled: bool) -> Self {
        Self {
            editor_blink_enabled: true,
            terminal_blink_enabled: false,
            window_active: true,
            window_active_override: None,
            editor_focused: false,
            terminal_focused: false,
            blink_visible: true,
            driver_enabled,
            virtual_mode: false,
            virtual_elapsed: Duration::ZERO,
            shared: None,
            worker: None,
        }
    }

    /// Returns whether editor cursor blinking is enabled (default `true`).
    #[must_use]
    pub fn editor_blink_enabled(&self) -> bool {
        self.editor_blink_enabled
    }

    /// Returns whether terminal cursor blinking is enabled (default `false`).
    #[must_use]
    pub fn terminal_blink_enabled(&self) -> bool {
        self.terminal_blink_enabled
    }

    /// Enables or disables editor cursor blinking (runtime hook for `editor.cursorBlinking`).
    pub fn set_editor_blinking(&mut self, enabled: bool) {
        if self.editor_blink_enabled == enabled {
            return;
        }
        self.editor_blink_enabled = enabled;
        self.reconcile_driver_state(true);
    }

    /// Enables or disables terminal cursor blinking (runtime hook for `terminal.integrated.cursorBlinking`).
    pub fn set_terminal_blinking(&mut self, enabled: bool) {
        if self.terminal_blink_enabled == enabled {
            return;
        }
        self.terminal_blink_enabled = enabled;
        self.reconcile_driver_state(true);
    }

    /// Updates window active state from the host unless overridden for a deterministic test.
    pub fn set_window_active(&mut self, active: bool) {
        let effective = self.window_active_override.unwrap_or(active);
        if self.window_active == effective {
            return;
        }
        self.window_active = effective;
        self.reconcile_driver_state(true);
    }

    /// Deterministically overrides window active state in tests (ignores host `ui.window_focused()`).
    pub fn set_window_active_for_test(&mut self, active: bool) {
        self.window_active_override = Some(active);
        if self.window_active != active {
            self.window_active = active;
            self.reconcile_driver_state(true);
        }
    }

    /// Syncs current editor/terminal focus flags. Zero-lock and zero-alloc when unchanged.
    pub fn sync_focus(&mut self, editor_focused: bool, terminal_focused: bool) {
        if self.editor_focused == editor_focused && self.terminal_focused == terminal_focused {
            return;
        }
        self.editor_focused = editor_focused;
        self.terminal_focused = terminal_focused;
        self.reconcile_driver_state(true);
    }

    /// Resets the `500 ms` Solid Hold on any keypress or cursor movement.
    pub fn notify_activity(&mut self) {
        if !self.should_blink() {
            return;
        }
        self.blink_visible = true;
        self.virtual_elapsed = Duration::ZERO;
        if let Some(shared) = &self.shared
            && let Ok(mut inner) = shared.inner.lock()
        {
            inner.blink_visible = true;
            inner.next_toggle_at = Instant::now() + CURSOR_SOLID_HOLD;
            shared.pending_flip.store(false, Ordering::Release);
            shared.cvar.notify_one();
        }
    }

    /// Returns `true` when the desktop 2 Hz sleeper thread should be spawned.
    #[must_use]
    pub fn needs_worker(&self) -> bool {
        self.driver_enabled && !self.virtual_mode && self.worker.is_none()
    }

    /// Spawns the low-frequency 2 Hz sleeper thread once when running on desktop.
    pub fn ensure_worker(&mut self, wake_cb: Box<dyn Fn() + Send + Sync>) {
        if !self.driver_enabled || self.virtual_mode || self.worker.is_some() {
            return;
        }
        let shared = Arc::new(BlinkShared {
            inner: Mutex::new(BlinkSharedInner {
                should_run: self.should_blink(),
                blink_visible: true,
                next_toggle_at: Instant::now() + CURSOR_BLINK_INTERVAL,
                shutdown: false,
            }),
            cvar: Condvar::new(),
            pending_flip: AtomicBool::new(false),
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("rscode-cursor-blink".to_owned())
            .spawn(move || blink_sleeper_loop(worker_shared, wake_cb))
            .ok();
        if let Some(handle) = handle {
            self.shared = Some(shared);
            self.worker = Some(handle);
        }
    }

    /// Polls any pending background blink flip. Lock-free fast path when idle.
    pub fn poll(&mut self) -> bool {
        let Some(shared) = &self.shared else {
            return false;
        };
        if !shared.pending_flip.swap(false, Ordering::AcqRel) {
            return false;
        }
        if let Ok(inner) = shared.inner.lock() {
            let next = if self.should_blink() {
                inner.blink_visible
            } else {
                true
            };
            if self.blink_visible != next {
                self.blink_visible = next;
                return true;
            }
        }
        false
    }

    /// Returns `true` when the active blinking condition holds right now.
    #[must_use]
    pub fn is_active_blinking(&self) -> bool {
        self.should_blink()
    }

    /// Returns the raw blink phase flag (`true` = caret drawn, `false` = caret hidden).
    #[must_use]
    pub fn blink_visible_raw(&self) -> bool {
        self.blink_visible
    }

    /// Returns whether the editor caret should be visible this frame.
    #[must_use]
    pub fn editor_cursor_visible(&self) -> bool {
        if (self.driver_enabled || self.virtual_mode)
            && self.window_active
            && self.editor_focused
            && self.editor_blink_enabled
        {
            self.blink_visible
        } else {
            true
        }
    }

    /// Returns whether the terminal cursor should be visible this frame.
    #[must_use]
    pub fn terminal_cursor_visible(&self) -> bool {
        if (self.driver_enabled || self.virtual_mode)
            && self.window_active
            && self.terminal_focused
            && self.terminal_blink_enabled
        {
            self.blink_visible
        } else {
            true
        }
    }

    /// Switches into deterministic virtual-clock mode without spawning any background thread.
    pub fn enable_virtual_clock_for_test(&mut self) {
        self.virtual_mode = true;
        self.virtual_elapsed = Duration::ZERO;
        self.blink_visible = true;
    }

    /// Advances the virtual blink clock by `dt`. Returns `true` if `blink_visible` changed.
    pub fn advance_virtual(&mut self, dt: Duration) -> bool {
        if !self.virtual_mode {
            return false;
        }
        if !self.should_blink() {
            self.virtual_elapsed = Duration::ZERO;
            let changed = !self.blink_visible;
            self.blink_visible = true;
            return changed;
        }
        let prev = self.blink_visible;
        self.virtual_elapsed = self.virtual_elapsed.saturating_add(dt);
        while self.virtual_elapsed >= CURSOR_BLINK_INTERVAL {
            self.virtual_elapsed -= CURSOR_BLINK_INTERVAL;
            self.blink_visible = !self.blink_visible;
        }
        self.blink_visible != prev
    }

    fn should_blink(&self) -> bool {
        (self.driver_enabled || self.virtual_mode)
            && self.window_active
            && ((self.editor_focused && self.editor_blink_enabled)
                || (self.terminal_focused && self.terminal_blink_enabled))
    }

    fn reconcile_driver_state(&mut self, reset_solid: bool) {
        let should_run = self.should_blink();
        if reset_solid || !should_run {
            self.blink_visible = true;
            self.virtual_elapsed = Duration::ZERO;
        }
        if let Some(shared) = &self.shared
            && let Ok(mut inner) = shared.inner.lock()
        {
            inner.should_run = should_run;
            if reset_solid || !should_run {
                inner.blink_visible = true;
                inner.next_toggle_at = Instant::now() + CURSOR_BLINK_INTERVAL;
            }
            shared.pending_flip.store(false, Ordering::Release);
            shared.cvar.notify_one();
        }
    }
}

impl Drop for CursorBlinkState {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            if let Ok(mut inner) = shared.inner.lock() {
                inner.shutdown = true;
                inner.should_run = false;
            }
            shared.cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn blink_sleeper_loop(shared: Arc<BlinkShared>, wake_cb: Box<dyn Fn() + Send + Sync>) {
    let Ok(mut inner) = shared.inner.lock() else {
        return;
    };
    loop {
        if inner.shutdown {
            return;
        }
        if !inner.should_run {
            inner = match shared.cvar.wait(inner) {
                Ok(guard) => guard,
                Err(_) => return,
            };
            continue;
        }
        let now = Instant::now();
        if now >= inner.next_toggle_at {
            inner.blink_visible = !inner.blink_visible;
            inner.next_toggle_at = now + CURSOR_BLINK_INTERVAL;
            shared.pending_flip.store(true, Ordering::Release);
            drop(inner);
            wake_cb();
            inner = match shared.inner.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            continue;
        }
        let wait_dur = inner.next_toggle_at.saturating_duration_since(now);
        let (guard, _) = match shared.cvar.wait_timeout(inner, wait_dur) {
            Ok(pair) => pair,
            Err(_) => return,
        };
        inner = guard;
    }
}
