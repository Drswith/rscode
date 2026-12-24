//! Non-blocking background syntax worker with per-buffer request coalescing.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use ropey::Rope;
use rscode_core::BufferId;
use tree_sitter::InputEdit;

use crate::syntect_track::TextMateGrammarRegistry;
use crate::{LanguageId, SyntaxEngine, SyntaxSnapshot};

/// Work item submitted to [`SyntaxWorker`].
#[derive(Clone, Debug)]
pub enum SyntaxRequest {
    /// Performs a full parse of `rope` for `buffer_id`.
    ParseFull {
        /// Target buffer identifier.
        buffer_id: BufferId,
        /// Buffer revision corresponding to `rope`.
        version: u64,
        /// Language grammar to apply.
        language: LanguageId,
        /// Snapshot of the buffer rope at `version`.
        rope: Rope,
    },
    /// Applies a single incremental [`InputEdit`] to `buffer_id`'s cached parse tree.
    ParseIncremental {
        /// Target buffer identifier.
        buffer_id: BufferId,
        /// Buffer revision corresponding to `rope`.
        version: u64,
        /// Updated rope after applying `edit`.
        rope: Rope,
        /// Byte/point edit delta relative to the previous parsed tree.
        edit: InputEdit,
    },
    /// Applies an ordered batch of incremental [`InputEdit`]s to `buffer_id`'s cached parse tree.
    ParseIncrementalBatch {
        /// Target buffer identifier.
        buffer_id: BufferId,
        /// Buffer revision corresponding to `rope`.
        version: u64,
        /// Updated rope after applying all `edits` in order.
        rope: Rope,
        /// Ordered edit deltas relative to the previous parsed tree.
        edits: Vec<InputEdit>,
    },
    /// Parses `rope` on the background thread using a pre-compiled `syntect` TextMate registry.
    ParseTextMate {
        /// Target buffer identifier.
        buffer_id: BufferId,
        /// Buffer revision corresponding to `rope`.
        version: u64,
        /// Root TextMate scope name.
        scope_name: String,
        /// Immutable pre-compiled grammar registry snapshot.
        registry: Arc<TextMateGrammarRegistry>,
        /// Snapshot of the buffer rope at `version`.
        rope: Rope,
    },
    /// Releases cached parse state for a closed buffer.
    CloseBuffer {
        /// Buffer identifier being closed.
        buffer_id: BufferId,
    },
}

impl SyntaxRequest {
    fn buffer_id(&self) -> BufferId {
        match self {
            Self::ParseFull { buffer_id, .. }
            | Self::ParseIncremental { buffer_id, .. }
            | Self::ParseIncrementalBatch { buffer_id, .. }
            | Self::ParseTextMate { buffer_id, .. }
            | Self::CloseBuffer { buffer_id } => *buffer_id,
        }
    }
}

struct SharedQueue {
    requests: VecDeque<SyntaxRequest>,
    shutdown: bool,
}

/// Dedicated pure-CPU background thread driving a [`SyntaxEngine`].
///
/// Calls to [`Self::send`] enqueue and coalesce requests per [`BufferId`] without waiting
/// for parsing to finish, ensuring the UI thread stays well under its frame budget.
pub struct SyntaxWorker {
    shared: Arc<(Mutex<SharedQueue>, Condvar)>,
    results: Arc<Mutex<Vec<Arc<SyntaxSnapshot>>>>,
    thread: Option<JoinHandle<()>>,
}

impl SyntaxWorker {
    /// Spawns a background worker thread invoking `wake` after new snapshots are published.
    #[must_use]
    pub fn spawn(wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new((
            Mutex::new(SharedQueue {
                requests: VecDeque::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let results: Arc<Mutex<Vec<Arc<SyntaxSnapshot>>>> = Arc::new(Mutex::new(Vec::new()));

        let worker_shared = Arc::clone(&shared);
        let worker_results = Arc::clone(&results);
        let thread = thread::Builder::new()
            .name("rscode-syntax-worker".into())
            .spawn(move || {
                worker_loop(worker_shared, worker_results, wake);
            })
            .expect("spawn rscode-syntax-worker thread");

        Self {
            shared,
            results,
            thread: Some(thread),
        }
    }

    /// Enqueues a [`SyntaxRequest`] without blocking on parsing.
    ///
    /// Queued requests for the same [`BufferId`] are coalesced:
    /// - `CloseBuffer` drops earlier pending requests for that buffer.
    /// - `ParseFull` replaces earlier pending requests for that buffer (`latest-wins`).
    /// - `ParseIncremental` / `ParseIncrementalBatch` folds into a trailing `ParseFull`
    ///   (updating its version and rope) or appends ordered edits into a batch.
    pub fn send(&self, req: SyntaxRequest) {
        let (lock, cvar) = &*self.shared;
        {
            let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
            coalesce_enqueue(&mut queue.requests, req);
        }
        cvar.notify_one();
    }

    /// Drains all completed [`SyntaxSnapshot`]s produced since the last call.
    #[must_use]
    pub fn drain_snapshots(&self) -> Vec<Arc<SyntaxSnapshot>> {
        let mut guard = self.results.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }
}

impl Drop for SyntaxWorker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
            queue.shutdown = true;
            queue.requests.clear();
        }
        cvar.notify_all();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn coalesce_enqueue(queue: &mut VecDeque<SyntaxRequest>, req: SyntaxRequest) {
    let target_id = req.buffer_id();

    match req {
        SyntaxRequest::CloseBuffer { .. } => {
            queue.retain(|item| item.buffer_id() != target_id);
            queue.push_back(req);
        }
        SyntaxRequest::ParseFull { .. } | SyntaxRequest::ParseTextMate { .. } => {
            queue.retain(|item| item.buffer_id() != target_id);
            queue.push_back(req);
        }
        SyntaxRequest::ParseIncremental {
            buffer_id,
            version,
            rope,
            edit,
        } => {
            if let Some(pos) = queue.iter().rposition(|item| item.buffer_id() == target_id) {
                match &mut queue[pos] {
                    SyntaxRequest::ParseFull {
                        version: prev_ver,
                        rope: prev_rope,
                        ..
                    } => {
                        *prev_ver = version;
                        *prev_rope = rope;
                        return;
                    }
                    SyntaxRequest::ParseIncremental {
                        version: prev_ver,
                        rope: prev_rope,
                        edit: prev_edit,
                        ..
                    } => {
                        let edits = vec![*prev_edit, edit];
                        let _ = (*prev_ver, prev_rope);
                        queue[pos] = SyntaxRequest::ParseIncrementalBatch {
                            buffer_id,
                            version,
                            rope,
                            edits,
                        };
                        return;
                    }
                    SyntaxRequest::ParseIncrementalBatch {
                        version: prev_ver,
                        rope: prev_rope,
                        edits,
                        ..
                    } => {
                        *prev_ver = version;
                        *prev_rope = rope;
                        edits.push(edit);
                        return;
                    }
                    SyntaxRequest::ParseTextMate { .. }
                    | SyntaxRequest::CloseBuffer { .. } => {}
                }
            }
            queue.push_back(SyntaxRequest::ParseIncremental {
                buffer_id,
                version,
                rope,
                edit,
            });
        }
        SyntaxRequest::ParseIncrementalBatch {
            buffer_id,
            version,
            rope,
            mut edits,
        } => {
            if let Some(pos) = queue.iter().rposition(|item| item.buffer_id() == target_id) {
                match &mut queue[pos] {
                    SyntaxRequest::ParseFull {
                        version: prev_ver,
                        rope: prev_rope,
                        ..
                    } => {
                        *prev_ver = version;
                        *prev_rope = rope;
                        return;
                    }
                    SyntaxRequest::ParseIncremental {
                        edit: prev_edit, ..
                    } => {
                        let mut combined = Vec::with_capacity(1 + edits.len());
                        combined.push(*prev_edit);
                        combined.append(&mut edits);
                        queue[pos] = SyntaxRequest::ParseIncrementalBatch {
                            buffer_id,
                            version,
                            rope,
                            edits: combined,
                        };
                        return;
                    }
                    SyntaxRequest::ParseIncrementalBatch {
                        version: prev_ver,
                        rope: prev_rope,
                        edits: prev_edits,
                        ..
                    } => {
                        *prev_ver = version;
                        *prev_rope = rope;
                        prev_edits.append(&mut edits);
                        return;
                    }
                    SyntaxRequest::ParseTextMate { .. }
                    | SyntaxRequest::CloseBuffer { .. } => {}
                }
            }
            queue.push_back(SyntaxRequest::ParseIncrementalBatch {
                buffer_id,
                version,
                rope,
                edits,
            });
        }
    }
}

fn worker_loop(
    shared: Arc<(Mutex<SharedQueue>, Condvar)>,
    results: Arc<Mutex<Vec<Arc<SyntaxSnapshot>>>>,
    wake: Box<dyn Fn() + Send + Sync>,
) {
    let mut engine = SyntaxEngine::new();
    let (lock, cvar) = &*shared;

    loop {
        let req = {
            let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
            while queue.requests.is_empty() && !queue.shutdown {
                queue = cvar.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
            if queue.shutdown {
                return;
            }
            queue.requests.pop_front()
        };

        let Some(req) = req else {
            continue;
        };

        let snapshot = match req {
            SyntaxRequest::ParseFull {
                buffer_id,
                version,
                language,
                rope,
            } => Some(engine.parse_full(buffer_id, version, language, &rope)),
            SyntaxRequest::ParseIncremental {
                buffer_id,
                version,
                rope,
                edit,
            } => engine.apply_incremental(buffer_id, version, &rope, edit),
            SyntaxRequest::ParseIncrementalBatch {
                buffer_id,
                version,
                rope,
                edits,
            } => engine.apply_incremental_batch(buffer_id, version, &rope, &edits),
            SyntaxRequest::ParseTextMate {
                buffer_id,
                version,
                scope_name,
                registry,
                rope,
            } => registry
                .highlight_rope_compiled(buffer_id, version, &scope_name, &rope)
                .ok(),
            SyntaxRequest::CloseBuffer { buffer_id } => {
                engine.close_buffer(buffer_id);
                None
            }
        };

        if let Some(snapshot) = snapshot {
            {
                let mut guard = results.lock().unwrap_or_else(|e| e.into_inner());
                guard.push(snapshot);
            }
            wake();
        }
    }
}
