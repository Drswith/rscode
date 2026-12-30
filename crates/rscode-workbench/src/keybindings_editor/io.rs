//! Off-thread lossless CST `keybindings.json` I/O worker (`std::thread` + bounded channels +
//! `Waker::wake` + drop-before-join `Drop`) so `App::ui()` performs zero disk I/O.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;

use rscode_core::{BufferId, TextBuffer};
use rscode_workspace::{
    KeybindingMutation, mutate_keybindings_jsonc, read_vscode_user_keybindings,
};

const IO_CAP: usize = 16;

/// Request executed strictly on the background keybindings I/O thread.
pub(crate) enum KeybindingsIoRequest {
    Mutate {
        path: Option<PathBuf>,
        fallback_jsonc: Option<String>,
        mutation: KeybindingMutation,
    },
    ImportVsCode {
        path: Option<PathBuf>,
        fallback_jsonc: String,
    },
    OpenJson {
        buffer_id: BufferId,
        path: PathBuf,
        fallback_jsonc: String,
    },
    Shutdown,
}

/// Completed I/O result drained non-blockingly inside `poll_background_updates()`.
pub(crate) enum KeybindingsIoEvent {
    Updated {
        raw_jsonc: String,
        status: Option<(bool, String)>,
    },
    JsonReady(PathBuf, Box<TextBuffer>),
    Error(String),
}

/// Non-blocking worker owning all UI-initiated `keybindings.json` disk writes & imports.
pub(crate) struct KeybindingsIoWorker {
    req_tx: Option<mpsc::SyncSender<KeybindingsIoRequest>>,
    evt_rx: mpsc::Receiver<KeybindingsIoEvent>,
    worker: Option<thread::JoinHandle<()>>,
}

impl KeybindingsIoWorker {
    pub(crate) fn spawn(wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<KeybindingsIoRequest>(IO_CAP);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<KeybindingsIoEvent>(IO_CAP);
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

        let worker = thread::Builder::new()
            .name("rscode-keybindings-io".to_owned())
            .spawn(move || {
                while let Ok(req) = req_rx.recv() {
                    let evt = match req {
                        KeybindingsIoRequest::Mutate {
                            path,
                            fallback_jsonc,
                            mutation,
                        } => match apply_mutation(path.as_deref(), fallback_jsonc.as_deref(), &mutation) {
                            Ok(raw_jsonc) => KeybindingsIoEvent::Updated { raw_jsonc, status: None },
                            Err(err) => KeybindingsIoEvent::Error(err),
                        },
                        KeybindingsIoRequest::ImportVsCode {
                            path,
                            fallback_jsonc,
                        } => handle_import_vscode(path.as_deref(), &fallback_jsonc),
                        KeybindingsIoRequest::OpenJson {
                            buffer_id,
                            path,
                            fallback_jsonc,
                        } => {
                            let read = || {
                                if !path.is_file() {
                                    write_atomic(&path, &ensure_array_doc(&fallback_jsonc))?;
                                }
                                fs::read(&path)
                            };
                            match read() {
                                Ok(bytes) => {
                                    let buf = TextBuffer::from_bytes_auto_detect(buffer_id, Some(path.clone()), &bytes);
                                    KeybindingsIoEvent::JsonReady(path, Box::new(buf))
                                }
                                Err(err) => KeybindingsIoEvent::Error(err.to_string()),
                            }
                        }
                        KeybindingsIoRequest::Shutdown => break,
                    };
                    if evt_tx.send(evt).is_err() {
                        break;
                    }
                    (wake_arc)();
                }
            })
            .ok();

        Self {
            req_tx: Some(req_tx),
            evt_rx,
            worker,
        }
    }

    pub(crate) fn send(&self, req: KeybindingsIoRequest) {
        if let Some(tx) = &self.req_tx {
            let _ = tx.try_send(req);
        }
    }

    pub(crate) fn poll(&self) -> Option<KeybindingsIoEvent> {
        self.evt_rx.try_recv().ok()
    }
}

impl Drop for KeybindingsIoWorker {
    fn drop(&mut self) {
        if let Some(tx) = self.req_tx.take() {
            let _ = tx.try_send(KeybindingsIoRequest::Shutdown);
            drop(tx);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Always edit the current file. A missing document is only a new file when no
/// document was loaded, never a reason to resurrect a stale in-memory snapshot.
pub(super) fn apply_mutation(
    path: Option<&Path>,
    loaded: Option<&str>,
    mutation: &KeybindingMutation,
) -> Result<String, String> {
    let src = match path {
        None => ensure_array_doc(loaded.unwrap_or_default()),
        Some(path) => match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound
                && loaded.is_none() && !path.is_symlink() => ensure_array_doc(""),
            Err(err) => return Err(err.to_string()),
        },
    };
    let updated = mutate_keybindings_jsonc(&src, mutation).map_err(|err| err.to_string())?;
    if let Some(path) = path {
        write_atomic(path, &updated).map_err(|err| err.to_string())?;
    }
    Ok(updated)
}

pub(super) fn ensure_array_doc(raw: &str) -> String {
    if raw.trim().is_empty() {
        "[\n]\n".to_owned()
    } else {
        raw.to_owned()
    }
}

pub(super) fn handle_import_vscode(path: Option<&Path>, fallback_jsonc: &str) -> KeybindingsIoEvent {
    let entries = match read_vscode_user_keybindings() {
        Ok(Some(list)) => list,
        Ok(None) => {
            return KeybindingsIoEvent::Error("No host VS Code keybindings.json found".to_owned());
        }
        Err(err) => return KeybindingsIoEvent::Error(err.to_string()),
    };
    let mut text = path
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_else(|| ensure_array_doc(fallback_jsonc));
    let mut count = 0_usize;
    for entry in entries {
        let mutn = KeybindingMutation::Add {
            key: entry.key,
            command: entry.command,
            when: entry.when,
        };
        match mutate_keybindings_jsonc(&text, &mutn) {
            Ok(next) => {
                text = next;
                count += 1;
            }
            Err(err) => return KeybindingsIoEvent::Error(err.to_string()),
        }
    }
    if let Some(p) = path
        && let Err(err) = write_atomic(p, &text)
    {
        return KeybindingsIoEvent::Error(err.to_string());
    }
    KeybindingsIoEvent::Updated {
        raw_jsonc: text,
        status: Some((false, format!("Imported {count} keybinding(s) from VS Code"))),
    }
}

pub(super) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("keybindings.json");
    let tmp = path.with_file_name(format!(".{name}.tmp.{}", std::process::id()));
    fs::write(&tmp, text)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}
