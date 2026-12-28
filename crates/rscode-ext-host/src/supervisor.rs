//! Background-thread supervisor for sandboxed `wasmi` plugins and off-thread
//! `extension.toml` discovery.
//!
//! Guarantees zero main-thread blocking: all `.wasm` compilation, instantiation,
//! execution, and filesystem manifest scanning run on a dedicated `std::thread`
//! communicating over bounded channels with an optional wake callback.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rscode_dap::strip_windows_verbatim_prefix;

use crate::{
    CapabilityPolicy, ExtHostError, ExtensionHostEvent, WasmiPluginRuntime, WasmiSandboxLimits,
    discover_extension_manifests,
};

const REQUEST_CHANNEL_CAPACITY: usize = 256;
const EVENT_CHANNEL_CAPACITY: usize = 1024;

enum HostRequest {
    LoadPlugin {
        plugin_id: String,
        wasm_bytes: Vec<u8>,
        policy: CapabilityPolicy,
        limits: WasmiSandboxLimits,
    },
    UnloadPlugin {
        plugin_id: String,
    },
    Invoke {
        request_id: u64,
        plugin_id: String,
        function: String,
    },
    DiscoverManifests {
        dir: PathBuf,
    },
    Shutdown,
}

/// Non-blocking handle to the background extension host worker thread.
pub struct ExtensionHostSupervisor {
    default_limits: WasmiSandboxLimits,
    next_request_id: AtomicU64,
    tx: Option<SyncSender<HostRequest>>,
    rx: Receiver<(ExtensionHostEvent, bool)>,
    worker: Option<JoinHandle<()>>,
}

impl ExtensionHostSupervisor {
    /// Spawns a new background supervisor using [`WasmiSandboxLimits::default`].
    pub fn spawn(wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Result<Self, ExtHostError> {
        Self::spawn_with_limits(WasmiSandboxLimits::default(), wake)
    }

    /// Spawns a new background supervisor with custom default sandbox limits.
    pub fn spawn_with_limits(
        default_limits: WasmiSandboxLimits,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, ExtHostError> {
        let (req_tx, req_rx) = sync_channel(REQUEST_CHANNEL_CAPACITY);
        let (evt_tx, evt_rx) = sync_channel(EVENT_CHANNEL_CAPACITY);

        let worker = thread::Builder::new()
            .name("rscode-ext-host".to_owned())
            .spawn(move || run_worker(req_rx, evt_tx, wake))?;

        Ok(Self {
            default_limits,
            next_request_id: AtomicU64::new(1),
            tx: Some(req_tx),
            rx: evt_rx,
            worker: Some(worker),
        })
    }

    /// Queues a plugin load using the supervisor's default sandbox limits.
    pub fn load_plugin(
        &self,
        plugin_id: impl Into<String>,
        wasm_bytes: Vec<u8>,
        policy: CapabilityPolicy,
    ) -> Result<(), ExtHostError> {
        self.load_plugin_with_limits(plugin_id, wasm_bytes, policy, self.default_limits)
    }

    /// Queues a plugin load with explicit per-plugin sandbox limits.
    pub fn load_plugin_with_limits(
        &self,
        plugin_id: impl Into<String>,
        wasm_bytes: Vec<u8>,
        policy: CapabilityPolicy,
        limits: WasmiSandboxLimits,
    ) -> Result<(), ExtHostError> {
        self.enqueue(HostRequest::LoadPlugin {
            plugin_id: plugin_id.into(),
            wasm_bytes,
            policy,
            limits,
        })
    }

    /// Queues unloading a loaded plugin.
    pub fn unload_plugin(&self, plugin_id: impl Into<String>) -> Result<(), ExtHostError> {
        self.enqueue(HostRequest::UnloadPlugin {
            plugin_id: plugin_id.into(),
        })
    }

    /// Queues invoking an exported `() -> ()` function and returns its request ID.
    pub fn invoke(
        &self,
        plugin_id: impl Into<String>,
        function: impl Into<String>,
    ) -> Result<u64, ExtHostError> {
        let request_id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        self.enqueue(HostRequest::Invoke {
            request_id,
            plugin_id: plugin_id.into(),
            function: function.into(),
        })?;
        Ok(request_id)
    }

    /// Queues an off-thread directory scan for `extension.toml` manifests.
    pub fn discover_manifests(&self, dir: impl Into<PathBuf>) -> Result<(), ExtHostError> {
        self.enqueue(HostRequest::DiscoverManifests { dir: dir.into() })
    }

    /// Attempts to receive the next pending event without blocking.
    #[must_use]
    pub fn try_recv_event(&self) -> Option<ExtensionHostEvent> {
        self.try_recv_ui_event().map(|(event, _)| event)
    }

    /// For UI operations, the flag reports whether their emitting instance exports
    /// `on_command: () -> ()`. It travels with the event so reloads cannot reorder it.
    #[must_use]
    pub fn try_recv_ui_event(&self) -> Option<(ExtensionHostEvent, bool)> {
        self.rx.try_recv().ok()
    }

    /// Waits up to `timeout` for the next supervisor event.
    #[must_use]
    pub fn recv_event_timeout(&self, timeout: Duration) -> Option<ExtensionHostEvent> {
        self.rx.recv_timeout(timeout).ok().map(|(event, _)| event)
    }

    /// Drains all currently queued events without blocking.
    #[must_use]
    pub fn drain_events(&self) -> Vec<ExtensionHostEvent> {
        let mut out = Vec::new();
        while let Some(evt) = self.try_recv_event() {
            out.push(evt);
        }
        out
    }

    /// Requests orderly shutdown of the background worker thread and joins it.
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(HostRequest::Shutdown);
            // Always drop the sender before joining so a full bounded channel cannot deadlock.
            drop(tx);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    fn enqueue(&self, req: HostRequest) -> Result<(), ExtHostError> {
        let Some(tx) = self.tx.as_ref() else {
            return Err(ExtHostError::Channel("supervisor shut down".to_owned()));
        };
        match tx.try_send(req) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                Err(ExtHostError::Channel("request channel full".to_owned()))
            }
            Err(TrySendError::Disconnected(_)) => {
                Err(ExtHostError::Channel("worker thread exited".to_owned()))
            }
        }
    }
}

impl Drop for ExtensionHostSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_worker(
    req_rx: Receiver<HostRequest>,
    evt_tx: SyncSender<(ExtensionHostEvent, bool)>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    let mut plugins: HashMap<String, WasmiPluginRuntime> = HashMap::new();
    let mut quarantined: HashSet<String> = HashSet::new();

    let send = |event, handler| {
        let _ = evt_tx.try_send((event, handler));
        if let Some(cb) = &wake {
            cb();
        }
    };

    let emit = |event| send(event, false);

    while let Ok(req) = req_rx.recv() {
        match req {
            HostRequest::LoadPlugin {
                plugin_id,
                wasm_bytes,
                policy,
                limits,
            } => {
                if quarantined.contains(&plugin_id) {
                    emit(ExtensionHostEvent::PluginQuarantined {
                        plugin_id: plugin_id.clone(),
                        reason: "plugin remains quarantined after a prior violation".to_owned(),
                    });
                    continue;
                }
                match WasmiPluginRuntime::load(plugin_id.clone(), &wasm_bytes, policy, limits) {
                    Ok(runtime) => {
                        plugins.insert(plugin_id.clone(), runtime);
                        emit(ExtensionHostEvent::PluginLoaded { plugin_id });
                    }
                    Err(err @ ExtHostError::FuelExhausted { .. })
                    | Err(err @ ExtHostError::MemoryLimitExceeded { .. }) => {
                        let reason = err.to_string();
                        plugins.remove(&plugin_id);
                        quarantined.insert(plugin_id.clone());
                        emit(ExtensionHostEvent::PluginQuarantined { plugin_id, reason });
                    }
                    Err(err) => emit(ExtensionHostEvent::Error {
                        message: err.to_string(),
                    }),
                }
            }
            HostRequest::UnloadPlugin { plugin_id } => {
                plugins.remove(&plugin_id);
                quarantined.remove(&plugin_id);
                emit(ExtensionHostEvent::PluginUnloaded { plugin_id });
            }
            HostRequest::Invoke {
                request_id,
                plugin_id,
                function,
            } => {
                let Some(runtime) = plugins.get_mut(&plugin_id) else {
                    let is_quarantined = quarantined.contains(&plugin_id);
                    emit(ExtensionHostEvent::InvocationFailed {
                        request_id,
                        plugin_id: plugin_id.clone(),
                        function,
                        reason: if is_quarantined {
                            "plugin is quarantined and unloaded".to_owned()
                        } else {
                            "plugin is not loaded".to_owned()
                        },
                        quarantined: is_quarantined,
                    });
                    continue;
                };

                // The module may have been replaced since a menu queued the invocation.
                if function == "on_command" && !runtime.has_command_handler() {
                    emit(ExtensionHostEvent::InvocationFailed {
                        request_id,
                        plugin_id,
                        function,
                        reason: "No compatible on_command export".to_owned(),
                        quarantined: false,
                    });
                    continue;
                }
                match runtime.call(&function) {
                    Ok(report) => {
                        let handler = !report.ui_ops.is_empty() && runtime.has_command_handler();
                        for op in report.ui_ops {
                            send(
                                ExtensionHostEvent::UiOp {
                                    plugin_id: plugin_id.clone(),
                                    op,
                                },
                                handler,
                            );
                        }
                        for proposal in report.edit_proposals {
                            emit(ExtensionHostEvent::BufferEditProposed {
                                plugin_id: plugin_id.clone(),
                                proposal,
                            });
                        }
                        for (capability, detail) in report.capability_denials {
                            emit(ExtensionHostEvent::CapabilityDenied {
                                plugin_id: plugin_id.clone(),
                                capability,
                                detail,
                            });
                        }
                        emit(ExtensionHostEvent::InvocationCompleted {
                            request_id,
                            plugin_id,
                            function,
                            fuel_consumed: report.fuel_consumed,
                        });
                    }
                    Err(err) => {
                        let (_, _, denials) = runtime.drain_outputs();
                        for (capability, detail) in denials {
                            emit(ExtensionHostEvent::CapabilityDenied {
                                plugin_id: plugin_id.clone(),
                                capability,
                                detail,
                            });
                        }
                        let reason = err.to_string();
                        plugins.remove(&plugin_id);
                        quarantined.insert(plugin_id.clone());
                        emit(ExtensionHostEvent::InvocationFailed {
                            request_id,
                            plugin_id: plugin_id.clone(),
                            function,
                            reason: reason.clone(),
                            quarantined: true,
                        });
                        emit(ExtensionHostEvent::PluginQuarantined { plugin_id, reason });
                    }
                }
            }
            HostRequest::DiscoverManifests { dir } => {
                let root = strip_windows_verbatim_prefix(&dir);
                let (manifests, errors) = discover_extension_manifests(&root);
                emit(ExtensionHostEvent::ManifestsDiscovered {
                    root,
                    manifests,
                    errors,
                });
            }
            HostRequest::Shutdown => break,
        }
    }
}
