//! Cross-platform facade for the native macOS `NSMenu` application menu bar bridge.
//!
//! On non-macOS targets, compiles to a zero-cost no-op stub so Windows and Linux render the
//! pure-CPU custom Title Bar menu bar via `rscode_workbench::menubar`.

use cpui::Waker;
use rscode_workbench::MenubarModel;

#[cfg(target_os = "macos")]
mod macos;

/// Native application menu bar bridge installed on macOS main thread.
#[derive(Default)]
pub struct MacosMenuBridge {
    #[cfg(target_os = "macos")]
    inner: Option<macos::Backend>,
}

impl MacosMenuBridge {
    /// Creates an inactive bridge (lazily installed on frame 1 on macOS).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if a native OS menu bar is actively installed.
    #[must_use]
    pub fn is_active(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// Updates the `cpui::Waker` fired whenever a native menu item is selected.
    pub fn set_waker(&self, waker: Waker) {
        #[cfg(target_os = "macos")]
        if let Some(backend) = &self.inner {
            backend.set_waker(waker);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = waker;
    }

    /// Installs or replaces `[NSApplication sharedApplication] setMainMenu:` on macOS.
    ///
    /// Returns `true` if native `NSMenu` installation succeeded.
    pub fn sync_menu(&mut self, model: &MenubarModel, waker: Waker) -> bool {
        #[cfg(target_os = "macos")]
        {
            if self.inner.is_none() {
                self.inner = macos::Backend::install(waker.clone());
            }
            if let Some(backend) = &self.inner {
                backend.set_waker(waker);
                backend.apply_model(model);
                return true;
            }
            false
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (model, waker);
            false
        }
    }

    /// Drains any pending wire IDs queued by native menu clicks (non-blocking).
    pub fn drain_wire_ids(&self, out: &mut Vec<String>) {
        #[cfg(target_os = "macos")]
        if let Some(backend) = &self.inner {
            backend.drain_wire_ids(out);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = out;
    }
}
