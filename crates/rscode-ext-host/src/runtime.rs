//! Pure-Rust `wasmi` 2.0 capability-sandboxed plugin runtime (`M9-AC2`).
//!
//! Enforces:
//! - linear memory caps (`StoreLimitsBuilder::new().memory_size(...)`, default `32 MiB`)
//!   with `trap_on_grow_failure(true)` so memory bombs trap cleanly;
//! - deterministic fuel metering (`Config::consume_fuel(true)` + per-call fuel budget);
//! - explicit [`CapabilityPolicy`] checks on `"rscode"` host imports;
//! - declarative pure-CPU semantic UI ops only (zero HTML/CSS/DOM WebViews).

use std::fs;

use rscode_core::BufferId;
use wasmi::{
    Caller, Config, Engine, Error as WasmiError, Instance, Linker, Memory, Module, Store,
    StoreLimits, StoreLimitsBuilder, TrapCode,
};

use crate::{
    BufferEditProposal, CapabilityPolicy, ExtHostError, ExtensionTreeRow, MarkdownCard,
    PureCpuExtensionUiOp, WasmiSandboxLimits,
};

/// Maximum single byte buffer the host will copy out of guest linear memory.
const MAX_GUEST_PAYLOAD_BYTES: usize = 1024 * 1024;

/// Maximum declarative UI operations emitted within a single plugin invocation.
const MAX_UI_OPS_PER_INVOCATION: usize = 256;

/// Summary returned after a successful plugin function call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallReport {
    /// Approximate fuel consumed during the invocation.
    pub fuel_consumed: Option<u64>,
    /// Declarative UI operations emitted during the invocation.
    pub ui_ops: Vec<PureCpuExtensionUiOp>,
    /// Headless buffer edit proposals emitted during the invocation.
    pub edit_proposals: Vec<BufferEditProposal>,
    /// Capability denials recorded during the invocation (`(capability, detail)`).
    pub capability_denials: Vec<(String, String)>,
}

struct HostState {
    plugin_id: String,
    policy: CapabilityPolicy,
    limiter: StoreLimits,
    ui_ops: Vec<PureCpuExtensionUiOp>,
    edit_proposals: Vec<BufferEditProposal>,
    capability_denials: Vec<(String, String)>,
}

impl HostState {
    fn check_ui_allowed(&mut self, op_name: &str) -> bool {
        if !self.policy.can_emit_ui_ops() {
            self.capability_denials.push((
                "ui.op".to_owned(),
                format!("UI operation `{op_name}` denied by policy"),
            ));
            return false;
        }
        if self.ui_ops.len() >= MAX_UI_OPS_PER_INVOCATION {
            self.capability_denials.push((
                "ui.op".to_owned(),
                format!("UI operation quota ({MAX_UI_OPS_PER_INVOCATION}) exceeded"),
            ));
            return false;
        }
        true
    }
}

/// Sandboxed single-plugin `wasmi` interpreter instance.
pub struct WasmiPluginRuntime {
    plugin_id: String,
    limits: WasmiSandboxLimits,
    store: Store<HostState>,
    instance: Instance,
    quarantined: Option<String>,
}

impl WasmiPluginRuntime {
    /// Compiles, validates, links `"rscode"` host imports, and instantiates a
    /// WebAssembly module inside a fuel- and memory-bounded `wasmi` store.
    pub fn load(
        plugin_id: impl Into<String>,
        wasm_bytes: &[u8],
        policy: CapabilityPolicy,
        limits: WasmiSandboxLimits,
    ) -> Result<Self, ExtHostError> {
        let plugin_id = plugin_id.into();
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);

        let module = Module::new(&engine, wasm_bytes).map_err(|err| ExtHostError::Runtime {
            plugin_id: plugin_id.clone(),
            message: format!("failed to validate/compile wasm module: {err}"),
        })?;

        let limiter = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .table_elements(1024)
            .instances(1)
            .tables(4)
            .memories(1)
            .trap_on_grow_failure(true)
            .build();

        let state = HostState {
            plugin_id: plugin_id.clone(),
            policy,
            limiter,
            ui_ops: Vec::new(),
            edit_proposals: Vec::new(),
            capability_denials: Vec::new(),
        };

        let mut store = Store::new(&engine, state);
        store.limiter(|host| &mut host.limiter);
        store
            .set_fuel(limits.fuel_per_invocation)
            .map_err(|err| ExtHostError::Runtime {
                plugin_id: plugin_id.clone(),
                message: format!("failed to set instantiation fuel: {err}"),
            })?;

        let mut linker = <Linker<HostState>>::new(&engine);
        register_host_imports(&mut linker, &plugin_id)?;

        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|err| classify_wasmi_error(&plugin_id, limits, err))?;

        Ok(Self {
            plugin_id,
            limits,
            store,
            instance,
            quarantined: None,
        })
    }

    /// Returns this plugin's identifier.
    #[must_use]
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    /// Returns the quarantine reason if this runtime previously trapped.
    #[must_use]
    pub fn quarantine_reason(&self) -> Option<&str> {
        self.quarantined.as_deref()
    }

    /// Returns the configured sandbox limits.
    #[must_use]
    pub const fn limits(&self) -> WasmiSandboxLimits {
        self.limits
    }

    pub(crate) fn has_command_handler(&self) -> bool {
        self.instance
            .get_typed_func::<(), ()>(&self.store, "on_command")
            .is_ok()
    }

    /// Invokes an exported `() -> ()` function under a fresh fuel budget.
    ///
    /// On any Wasm trap (fuel exhaustion, memory limit violation, `unreachable`),
    /// the plugin is marked quarantined and subsequent calls are refused.
    pub fn call(&mut self, func_name: &str) -> Result<CallReport, ExtHostError> {
        if let Some(reason) = &self.quarantined {
            return Err(ExtHostError::PluginQuarantined {
                plugin_id: self.plugin_id.clone(),
                reason: reason.clone(),
            });
        }

        // Clear any residual outputs from previous calls or module start.
        let _ = self.drain_outputs();

        self.store
            .set_fuel(self.limits.fuel_per_invocation)
            .map_err(|err| ExtHostError::Runtime {
                plugin_id: self.plugin_id.clone(),
                message: format!("failed to reset fuel: {err}"),
            })?;

        let func = self
            .instance
            .get_typed_func::<(), ()>(&self.store, func_name)
            .map_err(|err| ExtHostError::Runtime {
                plugin_id: self.plugin_id.clone(),
                message: format!("missing or incompatible export `{func_name}`: {err}"),
            })?;

        if let Err(err) = func.call(&mut self.store, ()) {
            let classified = classify_wasmi_error(&self.plugin_id, self.limits, err);
            self.quarantined = Some(classified.to_string());
            return Err(classified);
        }

        let fuel_consumed = self
            .store
            .get_fuel()
            .ok()
            .map(|rem| self.limits.fuel_per_invocation.saturating_sub(rem));
        let (ui_ops, edit_proposals, capability_denials) = self.drain_outputs();
        Ok(CallReport {
            fuel_consumed,
            ui_ops,
            edit_proposals,
            capability_denials,
        })
    }

    /// Drains any pending UI ops, edit proposals, and capability denials.
    pub fn drain_outputs(
        &mut self,
    ) -> (
        Vec<PureCpuExtensionUiOp>,
        Vec<BufferEditProposal>,
        Vec<(String, String)>,
    ) {
        let state = self.store.data_mut();
        (
            std::mem::take(&mut state.ui_ops),
            std::mem::take(&mut state.edit_proposals),
            std::mem::take(&mut state.capability_denials),
        )
    }
}

fn classify_wasmi_error(
    plugin_id: &str,
    limits: WasmiSandboxLimits,
    err: WasmiError,
) -> ExtHostError {
    if err.as_trap_code() == Some(TrapCode::OutOfFuel) {
        return ExtHostError::FuelExhausted {
            plugin_id: plugin_id.to_owned(),
        };
    }
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("growth operation limited")
        || lower.contains("resource limiter")
        || (lower.contains("memory") && (lower.contains("limit") || lower.contains("denied")))
        || lower.contains("failed to grow")
    {
        return ExtHostError::MemoryLimitExceeded {
            plugin_id: plugin_id.to_owned(),
            limit_bytes: limits.max_memory_bytes,
            detail: msg,
        };
    }
    ExtHostError::Runtime {
        plugin_id: plugin_id.to_owned(),
        message: msg,
    }
}

fn register_host_imports(
    linker: &mut Linker<HostState>,
    plugin_id: &str,
) -> Result<(), ExtHostError> {
    let map_err = |err: wasmi::errors::LinkerError| ExtHostError::Runtime {
        plugin_id: plugin_id.to_owned(),
        message: format!("failed to register host import: {err}"),
    };

    // Capability-checked workspace file read.
    // Returns bytes written (>= 0), -1 capability denied, -2 I/O error, -3 buffer too small, -4 bad args.
    linker
        .func_wrap(
            "rscode",
            "read_workspace_file",
            |mut caller: Caller<'_, HostState>,
             path_ptr: i32,
             path_len: i32,
             out_ptr: i32,
             out_cap: i32|
             -> i32 {
                let Ok(rel_path) = read_guest_utf8(&caller, path_ptr, path_len) else {
                    return -4;
                };
                if out_ptr < 0 || out_cap < 0 {
                    return -4;
                }
                let plugin_id = caller.data().plugin_id.clone();
                let resolved = match caller
                    .data()
                    .policy
                    .check_workspace_read(&plugin_id, &rel_path)
                {
                    Ok(p) => p,
                    Err(ExtHostError::CapabilityDenied {
                        capability, detail, ..
                    }) => {
                        caller.data_mut().capability_denials.push((capability, detail));
                        return -1;
                    }
                    Err(_) => return -1,
                };
                let Ok(bytes) = fs::read(&resolved) else {
                    return -2;
                };
                if bytes.len() > out_cap as usize {
                    return -3;
                }
                let Some(memory) = guest_memory(&caller) else {
                    return -4;
                };
                if memory.write(&mut caller, out_ptr as usize, &bytes).is_err() {
                    return -4;
                }
                i32::try_from(bytes.len()).unwrap_or(-3)
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "register_command",
            |mut caller: Caller<'_, HostState>,
             id_ptr: i32,
             id_len: i32,
             title_ptr: i32,
             title_len: i32|
             -> i32 {
                let (Ok(id), Ok(title)) = (
                    read_guest_utf8(&caller, id_ptr, id_len),
                    read_guest_utf8(&caller, title_ptr, title_len),
                ) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("register_command") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::RegisterCommand { id, title });
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "show_quick_pick",
            |mut caller: Caller<'_, HostState>,
             request_id: i64,
             placeholder_ptr: i32,
             placeholder_len: i32,
             items_json_ptr: i32,
             items_json_len: i32|
             -> i32 {
                let (Ok(placeholder), Ok(items_json)) = (
                    read_guest_utf8(&caller, placeholder_ptr, placeholder_len),
                    read_guest_utf8(&caller, items_json_ptr, items_json_len),
                ) else {
                    return -4;
                };
                let Ok(items) = serde_json::from_str::<Vec<String>>(&items_json) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("show_quick_pick") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::ShowQuickPick {
                        request_id: request_id as u64,
                        placeholder,
                        items,
                    });
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "upsert_status_bar_item",
            |mut caller: Caller<'_, HostState>,
             item_id_ptr: i32,
             item_id_len: i32,
             text_ptr: i32,
             text_len: i32,
             tooltip_ptr: i32,
             tooltip_len: i32,
             cmd_ptr: i32,
             cmd_len: i32|
             -> i32 {
                let (Ok(item_id), Ok(text), Ok(tooltip), Ok(command)) = (
                    read_guest_utf8(&caller, item_id_ptr, item_id_len),
                    read_guest_utf8(&caller, text_ptr, text_len),
                    read_optional_guest_utf8(&caller, tooltip_ptr, tooltip_len),
                    read_optional_guest_utf8(&caller, cmd_ptr, cmd_len),
                ) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("upsert_status_bar_item") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::UpsertStatusBarItem {
                        item_id,
                        text,
                        tooltip,
                        command,
                    });
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "publish_tree_view_rows",
            |mut caller: Caller<'_, HostState>,
             view_id_ptr: i32,
             view_id_len: i32,
             rows_json_ptr: i32,
             rows_json_len: i32|
             -> i32 {
                let (Ok(view_id), Ok(rows_json)) = (
                    read_guest_utf8(&caller, view_id_ptr, view_id_len),
                    read_guest_utf8(&caller, rows_json_ptr, rows_json_len),
                ) else {
                    return -4;
                };
                let Ok(rows) = serde_json::from_str::<Vec<ExtensionTreeRow>>(&rows_json) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("publish_tree_view_rows") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::PublishTreeViewRows { view_id, rows });
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "set_inline_annotations",
            |mut caller: Caller<'_, HostState>,
             buffer_id: i64,
             ann_json_ptr: i32,
             ann_json_len: i32|
             -> i32 {
                let Ok(ann_json) = read_guest_utf8(&caller, ann_json_ptr, ann_json_len) else {
                    return -4;
                };
                let Ok(annotations) = serde_json::from_str::<Vec<(u32, String)>>(&ann_json) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("set_inline_annotations") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::SetInlineAnnotations {
                        buffer_id: BufferId(buffer_id as u64),
                        annotations,
                    });
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "show_markdown_card",
            |mut caller: Caller<'_, HostState>,
             card_id_ptr: i32,
             card_id_len: i32,
             title_ptr: i32,
             title_len: i32,
             md_ptr: i32,
             md_len: i32|
             -> i32 {
                let (Ok(card_id), Ok(title), Ok(markdown)) = (
                    read_guest_utf8(&caller, card_id_ptr, card_id_len),
                    read_guest_utf8(&caller, title_ptr, title_len),
                    read_guest_utf8(&caller, md_ptr, md_len),
                ) else {
                    return -4;
                };
                if !caller.data_mut().check_ui_allowed("show_markdown_card") {
                    return -1;
                }
                caller
                    .data_mut()
                    .ui_ops
                    .push(PureCpuExtensionUiOp::ShowMarkdownCard(MarkdownCard {
                        card_id,
                        title,
                        markdown,
                    }));
                0
            },
        )
        .map_err(map_err)?;

    linker
        .func_wrap(
            "rscode",
            "propose_buffer_edit",
            |mut caller: Caller<'_, HostState>,
             buffer_id: i64,
             start_byte: i32,
             end_byte: i32,
             text_ptr: i32,
             text_len: i32|
             -> i32 {
                if start_byte < 0 || end_byte < start_byte {
                    return -4;
                }
                let Ok(replacement) = read_guest_utf8(&caller, text_ptr, text_len) else {
                    return -4;
                };
                if !caller.data().policy.can_propose_buffer_edits() {
                    caller.data_mut().capability_denials.push((
                        "buffer.edit".to_owned(),
                        "buffer edit proposal capability not granted".to_owned(),
                    ));
                    return -1;
                }
                caller.data_mut().edit_proposals.push(BufferEditProposal {
                    buffer_id: BufferId(buffer_id as u64),
                    start_byte: start_byte as usize,
                    end_byte: end_byte as usize,
                    replacement,
                });
                0
            },
        )
        .map_err(map_err)?;

    Ok(())
}

fn guest_memory(caller: &Caller<'_, HostState>) -> Option<Memory> {
    caller.get_export("memory").and_then(wasmi::Extern::into_memory)
}

fn read_optional_guest_utf8(
    caller: &Caller<'_, HostState>,
    ptr: i32,
    len: i32,
) -> Result<Option<String>, ()> {
    if len == 0 {
        return Ok(None);
    }
    read_guest_utf8(caller, ptr, len).map(Some)
}

fn read_guest_utf8(caller: &Caller<'_, HostState>, ptr: i32, len: i32) -> Result<String, ()> {
    if ptr < 0 || len < 0 {
        return Err(());
    }
    let len_usize = len as usize;
    if len_usize > MAX_GUEST_PAYLOAD_BYTES {
        return Err(());
    }
    if len_usize == 0 {
        return Ok(String::new());
    }
    let memory = guest_memory(caller).ok_or(())?;
    let mut buf = vec![0u8; len_usize];
    memory.read(caller, ptr as usize, &mut buf).map_err(|_| ())?;
    String::from_utf8(buf).map_err(|_| ())
}
