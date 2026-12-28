//! Zero-WebView pure-CPU declarative semantic extension UI (`M9-AC3`, `ADR-0002`).
//!
//! Bridges [`rscode_ext_host::ExtensionHostSupervisor`] events into native
//! `cpui` controls and `Frame::cell_*` inline virtual annotations:
//! 1. `RegisterCommand` -> dynamic Command Palette entries
//! 2. `ShowQuickPick` -> native pure-CPU `floating_panel` QuickPick
//! 3. `PublishTreeViewRows` -> virtual sidebar `TreeView` sections in Extensions
//! 4. `UpsertStatusBarItem` -> Status Bar badges (hidden when empty)
//! 5. `SetInlineAnnotations` -> `Frame::cell_text` virtual line annotations
//! 6. `ShowMarkdownCard` -> cached pure-CPU Markdown info card (`pulldown-cmark`)

mod commands;
pub mod render;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

use rscode_core::BufferId;
use rscode_ext_host::{
    BufferEditProposal, CapabilityPolicy, ExtensionHostEvent, ExtensionHostSupervisor,
    ExtensionManifest, ExtensionTreeRow, MarkdownCard, PureCpuExtensionUiOp, WasmiSandboxLimits,
};
use rscode_syntax::SyntaxEngine;
use rscode_workspace::{CommandDescriptor, CommandId};

use crate::WorkbenchApp;
use crate::preview::markdown::{CachedMarkdownDoc, parse_markdown_document};

/// Dynamic command registered by a sandboxed extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionCommandEntry {
    /// Extension-supplied command ID (e.g. `"demo.hello"`).
    pub id: String,
    /// Human-readable Command Palette title.
    pub title: String,
    /// Owning plugin identifier.
    pub plugin_id: String,
}

/// Extension-contributed Status Bar badge item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionStatusBarItem {
    /// Owning plugin identifier.
    pub plugin_id: String,
    /// Stable item identifier.
    pub item_id: String,
    /// Short displayed text.
    pub text: String,
    /// Optional tooltip description.
    pub tooltip: Option<String>,
    /// Optional command ID invoked on click.
    pub command: Option<String>,
}

/// Extension-contributed virtual `TreeView` section in the Extensions sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionTreeView {
    /// Owning plugin identifier.
    pub plugin_id: String,
    /// View identifier.
    pub view_id: String,
    /// Header title rendered above the rows.
    pub header: String,
    /// Flattened rows to display.
    pub rows: Vec<ExtensionTreeRow>,
    /// Whether this tree view section is collapsed.
    pub collapsed: bool,
}

/// Active QuickPick overlay requested by a sandboxed extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionQuickPick {
    /// Owning plugin identifier.
    pub plugin_id: String,
    /// Correlation request identifier.
    pub request_id: u64,
    /// Prompt placeholder text.
    pub placeholder: String,
    /// Candidate labels.
    pub items: Vec<String>,
    /// Currently highlighted item index.
    pub selected: usize,
}

/// Pure-CPU Markdown info card cached once on receipt (`zero WebView`).
pub struct ExtensionMarkdownCard {
    /// Owning plugin identifier.
    pub plugin_id: String,
    /// Stable card ID (updates replace existing card).
    pub card_id: String,
    /// Card header title.
    pub title: String,
    /// Raw Markdown source text.
    pub markdown: String,
    /// Pre-parsed pure-CPU Markdown AST blocks (zero per-frame allocations).
    pub cached_doc: CachedMarkdownDoc,
}

struct CardParseJob {
    plugin_id: String,
    card_id: String,
    title: String,
    markdown: String,
}

/// Workbench state backing Tier 2 (`extension.toml`) & Tier 3 (`wasmi`) extensions.
#[derive(Default)]
pub struct ExtensionUiState {
    supervisor: Option<ExtensionHostSupervisor>,
    card_tx: Option<SyncSender<CardParseJob>>,
    card_rx: Option<Receiver<ExtensionMarkdownCard>>,
    card_worker: Option<JoinHandle<()>>,
    /// Commands registered dynamically by extensions.
    pub commands: Vec<ExtensionCommandEntry>,
    /// Status Bar items contributed by extensions (empty by default so M1–M5 pixels stay exact).
    pub status_bar_items: Vec<ExtensionStatusBarItem>,
    /// Sidebar `TreeView` sections contributed by extensions.
    pub tree_views: Vec<ExtensionTreeView>,
    /// Inline virtual annotations `(0-based line, text)` keyed by `BufferId`.
    pub inline_annotations: HashMap<BufferId, Vec<(u32, String)>>,
    /// Active pure-CPU Markdown cards (`zero WebView`).
    pub markdown_cards: Vec<ExtensionMarkdownCard>,
    /// Active extension QuickPick overlay.
    pub active_quick_pick: Option<ExtensionQuickPick>,
    /// Last user QuickPick resolution `(plugin_id, request_id, selected_item)`.
    pub last_quick_pick_selection: Option<(String, u64, Option<String>)>,
    /// Tier 2 `extension.toml` manifests discovered off-thread.
    pub discovered_manifests: Vec<ExtensionManifest>,
    /// Quarantined plugins `(plugin_id, reason)`.
    pub quarantined_plugins: Vec<(String, String)>,
    /// Capability denial records `(plugin_id, capability, detail)`.
    pub capability_denials: Vec<(String, String, String)>,
    /// Headless buffer edit proposals emitted by plugins.
    pub buffer_edit_proposals: Vec<(String, BufferEditProposal)>,
    /// Monotonic revision incremented when inline annotations change.
    pub annotations_revision: u64,
    /// Last extension command invoked by the user (via palette, tree row, or status bar click).
    pub last_invoked_command: Option<String>,
    /// Non-fatal extension host error messages.
    pub errors: Vec<String>,
}

impl Drop for ExtensionUiState {
    fn drop(&mut self) {
        self.card_tx.take();
        if let Some(handle) = self.card_worker.take() {
            let _ = handle.join();
        }
    }
}

impl ExtensionUiState {
    /// Creates an empty extension UI state with zero heap allocations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_card_worker(&mut self, wake: Option<Arc<dyn Fn() + Send + Sync>>) {
        if self.card_tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel::<CardParseJob>(64);
        let (out_tx, out_rx) = mpsc::sync_channel::<ExtensionMarkdownCard>(64);
        let handle = thread::Builder::new()
            .name("rscode-ext-card-md".to_owned())
            .spawn(move || {
                let mut engine = SyntaxEngine::new();
                while let Ok(job) = rx.recv() {
                    let cached_doc =
                        parse_markdown_document(&job.markdown, 0, None, None, &mut engine);
                    let card = ExtensionMarkdownCard {
                        plugin_id: job.plugin_id,
                        card_id: job.card_id,
                        title: job.title,
                        markdown: job.markdown,
                        cached_doc,
                    };
                    let _ = out_tx.try_send(card);
                    if let Some(cb) = &wake {
                        cb();
                    }
                }
            });
        if let Ok(h) = handle {
            self.card_tx = Some(tx);
            self.card_rx = Some(out_rx);
            self.card_worker = Some(h);
        }
    }

    fn upsert_parsed_card(&mut self, card: ExtensionMarkdownCard) {
        if let Some(existing) = self
            .markdown_cards
            .iter_mut()
            .find(|c| c.plugin_id == card.plugin_id && c.card_id == card.card_id)
        {
            *existing = card;
        } else {
            self.markdown_cards.push(card);
        }
    }

    fn drain_parsed_cards(&mut self) {
        let Some(rx) = self.card_rx.as_ref() else {
            return;
        };
        let mut ready = Vec::new();
        while let Ok(card) = rx.try_recv() {
            ready.push(card);
        }
        for card in ready {
            self.upsert_parsed_card(card);
        }
    }

    /// Returns inline annotations for `buffer_id` without allocating.
    #[must_use]
    pub fn annotations_for_buffer(&self, buffer_id: BufferId) -> &[(u32, String)] {
        self.inline_annotations
            .get(&buffer_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Returns `true` if a background `ExtensionHostSupervisor` is attached.
    #[must_use]
    pub fn has_supervisor(&self) -> bool {
        self.supervisor.is_some()
    }

    /// Resolves and closes the active extension QuickPick overlay.
    pub fn resolve_quick_pick(&mut self, index: Option<usize>) -> Option<(String, u64, Option<String>)> {
        let qp = self.active_quick_pick.take()?;
        let picked = index.and_then(|i| qp.items.get(i).cloned());
        let record = (qp.plugin_id, qp.request_id, picked);
        self.last_quick_pick_selection = Some(record.clone());
        Some(record)
    }

    /// Dismisses a Markdown card by `card_id`.
    pub fn dismiss_markdown_card(&mut self, card_id: &str) {
        self.markdown_cards.retain(|c| c.card_id != card_id);
    }

    /// Clears all inline annotations for `buffer_id`.
    pub fn clear_annotations(&mut self, buffer_id: BufferId) {
        if self.inline_annotations.remove(&buffer_id).is_some() {
            self.annotations_revision = self.annotations_revision.wrapping_add(1);
        }
    }

    /// Returns `true` if `plugin_id` has been quarantined after trapping.
    #[must_use]
    pub fn is_quarantined(&self, plugin_id: &str) -> bool {
        self.quarantined_plugins
            .iter()
            .any(|(id, _)| id == plugin_id)
    }

    /// Applies a single [`PureCpuExtensionUiOp`] emitted by `plugin_id`.
    pub fn apply_ui_op(&mut self, plugin_id: &str, op: PureCpuExtensionUiOp) {
        match op {
            PureCpuExtensionUiOp::RegisterCommand { id, title } => {
                if let Some(existing) = self.commands.iter_mut().find(|c| c.id == id) {
                    existing.title = title;
                    existing.plugin_id = plugin_id.to_owned();
                } else {
                    self.commands.push(ExtensionCommandEntry {
                        id,
                        title,
                        plugin_id: plugin_id.to_owned(),
                    });
                }
            }
            PureCpuExtensionUiOp::ShowQuickPick {
                request_id,
                placeholder,
                items,
            } => {
                self.active_quick_pick = Some(ExtensionQuickPick {
                    plugin_id: plugin_id.to_owned(),
                    request_id,
                    placeholder,
                    items,
                    selected: 0,
                });
            }
            PureCpuExtensionUiOp::UpsertStatusBarItem {
                item_id,
                text,
                tooltip,
                command,
            } => {
                if let Some(existing) = self
                    .status_bar_items
                    .iter_mut()
                    .find(|i| i.plugin_id == plugin_id && i.item_id == item_id)
                {
                    existing.text = text;
                    existing.tooltip = tooltip;
                    existing.command = command;
                } else {
                    self.status_bar_items.push(ExtensionStatusBarItem {
                        plugin_id: plugin_id.to_owned(),
                        item_id,
                        text,
                        tooltip,
                        command,
                    });
                }
            }
            PureCpuExtensionUiOp::PublishTreeViewRows { view_id, rows } => {
                if let Some(existing) = self
                    .tree_views
                    .iter_mut()
                    .find(|v| v.plugin_id == plugin_id && v.view_id == view_id)
                {
                    existing.rows = rows;
                } else {
                    let header = view_id.to_ascii_uppercase();
                    self.tree_views.push(ExtensionTreeView {
                        plugin_id: plugin_id.to_owned(),
                        view_id,
                        header,
                        rows,
                        collapsed: false,
                    });
                }
            }
            PureCpuExtensionUiOp::SetInlineAnnotations {
                buffer_id,
                mut annotations,
            } => {
                annotations.sort_by_key(|(line, _)| *line);
                if annotations.is_empty() {
                    self.inline_annotations.remove(&buffer_id);
                } else {
                    self.inline_annotations.insert(buffer_id, annotations);
                }
                self.annotations_revision = self.annotations_revision.wrapping_add(1);
            }
            PureCpuExtensionUiOp::ShowMarkdownCard(card) => {
                self.ensure_card_worker(None);
                let MarkdownCard {
                    card_id,
                    title,
                    markdown,
                } = card;
                if let Some(tx) = self.card_tx.as_ref() {
                    let _ = tx.try_send(CardParseJob {
                        plugin_id: plugin_id.to_owned(),
                        card_id,
                        title,
                        markdown,
                    });
                }
            }
        }
    }
}

impl WorkbenchApp {
    /// Read-only access to the pure-CPU extension UI state.
    #[must_use]
    pub fn ext_ui(&self) -> &ExtensionUiState {
        &self.ext_ui
    }

    /// Mutable access to the pure-CPU extension UI state for headless tests.
    pub fn ext_ui_mut(&mut self) -> &mut ExtensionUiState {
        &mut self.ext_ui
    }

    /// Starts (or replaces) the background `ExtensionHostSupervisor` wired to this
    /// workbench's `Waker`.
    pub fn attach_extension_host(&mut self) {
        let waker_arc = Arc::clone(&self.shared_waker);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Ok(guard) = waker_arc.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
        self.ext_ui.ensure_card_worker(Some(Arc::clone(&wake)));
        match ExtensionHostSupervisor::spawn(Some(wake)) {
            Ok(supervisor) => {
                self.ext_ui.disable_command_links(None);
                self.extensions.menu_command_owners.clear();
                self.extensions.menu_command_revision += 1;
                self.ext_ui.supervisor = Some(supervisor);
            }
            Err(err) => self.ext_ui.errors.push(err.to_string()),
        }
    }

    /// Loads a `.wasm` plugin module into the background `ExtensionHostSupervisor`.
    pub fn load_wasm_extension(
        &mut self,
        plugin_id: impl Into<String>,
        wasm_bytes: Vec<u8>,
        policy: CapabilityPolicy,
        limits: WasmiSandboxLimits,
    ) -> Result<(), String> {
        if self.ext_ui.supervisor.is_none() {
            self.attach_extension_host();
        }
        let sup = self
            .ext_ui
            .supervisor
            .as_ref()
            .ok_or_else(|| "extension host supervisor unavailable".to_owned())?;
        sup.load_plugin_with_limits(plugin_id, wasm_bytes, policy, limits)
            .map_err(|e| e.to_string())
    }

    /// Invokes an exported function on a loaded `.wasm` plugin off-thread.
    pub fn invoke_wasm_extension(
        &self,
        plugin_id: impl Into<String>,
        function: impl Into<String>,
    ) -> Result<u64, String> {
        let sup = self
            .ext_ui
            .supervisor
            .as_ref()
            .ok_or_else(|| "extension host supervisor not started".to_owned())?;
        sup.invoke(plugin_id, function).map_err(|e| e.to_string())
    }

    /// Queues an off-thread directory scan for Tier 2 `extension.toml` manifests.
    pub fn discover_extension_toml_dir(&mut self, root: PathBuf) -> Result<(), String> {
        if self.ext_ui.supervisor.is_none() {
            self.attach_extension_host();
        }
        let sup = self
            .ext_ui
            .supervisor
            .as_ref()
            .ok_or_else(|| "extension host supervisor unavailable".to_owned())?;
        sup.discover_manifests(root).map_err(|e| e.to_string())
    }

    /// Dispatches an extension-contributed command ID by recording it and
    /// triggering the owning plugin's exported handler when loaded.
    pub fn invoke_extension_command(&mut self, command_id: &str) {
        let (Some(plugin_id), Some(sup)) = (
            self.extensions.menu_command_owners.get(command_id),
            &self.ext_ui.supervisor,
        ) else {
            return;
        };
        if let Err(err) = sup.invoke(plugin_id, "on_command") {
            self.ext_ui.errors.push(err.to_string());
            return;
        }
        self.ext_ui.last_invoked_command = Some(command_id.to_owned());
        self.last_command = Some(CommandId("workbench.action.extensionCommand"));
    }

    /// Non-blocking drain of events emitted by `ExtensionHostSupervisor` and
    /// background Markdown card parser snapshots.
    pub(crate) fn poll_ext_ui_updates(&mut self) {
        self.ext_ui.drain_parsed_cards();
        while let Some((mut evt, handler)) = self
            .ext_ui
            .supervisor
            .as_ref()
            .and_then(ExtensionHostSupervisor::try_recv_ui_event)
        {
            self.observe_extension_command(&mut evt, handler);
            match evt {
                ExtensionHostEvent::UiOp { plugin_id, op } => {
                    if let PureCpuExtensionUiOp::RegisterCommand { ref id, ref title } = op
                        && self.commands.resolve_id(id).is_none()
                    {
                        let static_id: &'static str = Box::leak(id.clone().into_boxed_str());
                        let static_title: &'static str = Box::leak(title.clone().into_boxed_str());
                        self.commands.register(CommandDescriptor {
                            id: CommandId(static_id),
                            category: "Extension",
                            title: static_title,
                        });
                    }
                    self.ext_ui.apply_ui_op(&plugin_id, op);
                }
                ExtensionHostEvent::PluginQuarantined { plugin_id, reason } => {
                    self.route_extension_message(
                        &plugin_id,
                        crate::notifications::NotificationSeverity::Error,
                        reason.clone(),
                    );
                    self.ext_ui.quarantined_plugins.push((plugin_id, reason));
                }
                ExtensionHostEvent::CapabilityDenied {
                    plugin_id,
                    capability,
                    detail,
                } => {
                    self.route_extension_message(
                        &plugin_id,
                        crate::notifications::NotificationSeverity::Warning,
                        format!("Capability denied ({capability}): {detail}"),
                    );
                    self.ext_ui
                        .capability_denials
                        .push((plugin_id, capability, detail));
                }
                ExtensionHostEvent::BufferEditProposed {
                    plugin_id,
                    proposal,
                } => {
                    self.ext_ui
                        .buffer_edit_proposals
                        .push((plugin_id, proposal));
                }
                ExtensionHostEvent::ManifestsDiscovered {
                    manifests, errors, ..
                } => {
                    self.ext_ui.discovered_manifests = manifests;
                    self.ext_ui.errors.extend(errors);
                }
                ExtensionHostEvent::Error { message } => {
                    self.route_extension_message(
                        "Extension Host",
                        crate::notifications::NotificationSeverity::Error,
                        message.clone(),
                    );
                    self.ext_ui.errors.push(message);
                }
                ExtensionHostEvent::InvocationFailed {
                    plugin_id,
                    reason,
                    quarantined,
                    ..
                } => {
                    if quarantined && !self.ext_ui.is_quarantined(&plugin_id) {
                        self.ext_ui.quarantined_plugins.push((plugin_id, reason));
                    } else {
                        self.ext_ui.errors.push(reason);
                    }
                }
                ExtensionHostEvent::PluginLoaded { .. }
                | ExtensionHostEvent::PluginUnloaded { .. }
                | ExtensionHostEvent::InvocationCompleted { .. } => {}
            }
        }
    }
}
