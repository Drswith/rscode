//! Optional feature-gated local script adapter stub (`ADR-0002` Decision C.2).
//!
//! Disabled by default so standard `rscode` builds remain 100% pure safe Rust
//! with zero embedded C JavaScript engines. Future builds may implement
//! [`LocalScriptAdapter`] in an isolated crate to execute `~/.config/rscode/init.js`
//! macros outside the UI thread.

use std::path::PathBuf;

use crate::{ExtHostError, PureCpuExtensionUiOp};

/// Configuration describing an optional user-local script entry point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalScriptConfig {
    /// Absolute path to the script file (e.g. `~/.config/rscode/init.js`).
    pub script_path: PathBuf,
    /// Hard execution timeout in milliseconds.
    pub timeout_ms: u64,
}

/// Abstract adapter boundary for future optional local scripting engines.
pub trait LocalScriptAdapter: Send {
    /// Evaluates a user-local script and returns declarative pure-CPU UI ops.
    fn eval_script(&mut self, config: &LocalScriptConfig)
        -> Result<Vec<PureCpuExtensionUiOp>, ExtHostError>;
}

/// Default pure-Rust no-op adapter used when no JS runtime is linked.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopLocalScriptAdapter;

impl LocalScriptAdapter for NoopLocalScriptAdapter {
    fn eval_script(
        &mut self,
        _config: &LocalScriptConfig,
    ) -> Result<Vec<PureCpuExtensionUiOp>, ExtHostError> {
        Ok(Vec::new())
    }
}
