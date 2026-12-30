//! Zero-WebView pure-CPU Markdown & SVG live split preview subsystem (`M8-AC1`).
//!
//! Disk reads, Markdown/`tree-sitter` parsing, SVG XML parsing/`zeno` rasterization,
//! and PNG decoding all run on a dedicated background `rscode-preview-loader` thread;
//! `ui()` only reads cached `CachedMarkdownDoc` and `cpui::Bitmap` snapshots with zero
//! steady-frame heap allocations.

pub mod markdown;
pub mod svg;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use cpui::{Bitmap, Ui, Waker};
use rscode_syntax::SyntaxEngine;
use rscode_theme::{SvgIconCache, ThemePackage};

use crate::WorkbenchApp;
use crate::editor_canvas::EDITOR_LINE_HEIGHT;
use crate::editor_groups::{EditorGroup, EditorGroupNode, EditorTab, SplitAxis, TabKind};

pub use markdown::{CachedMarkdownDoc, MdBlock, MdRun, PreviewImageEntry, parse_markdown_document};
pub use svg::{SvgDimensions, SvgPreviewAction, SvgPreviewAsset, parse_svg_dimensions, step_zoom};

enum LoaderRequest {
    Markdown {
        rel_path: PathBuf,
        version: u64,
        text: String,
        base_dir: Option<PathBuf>,
        boundary_root: Option<PathBuf>,
    },
    Image {
        path: PathBuf,
        boundary_root: Option<PathBuf>,
        raster_size: u16,
    },
    SvgFile {
        rel_key: PathBuf,
        abs_path: PathBuf,
        boundary_root: Option<PathBuf>,
        raster_size: u16,
    },
}

enum LoaderResponse {
    Markdown {
        rel_path: PathBuf,
        doc: CachedMarkdownDoc,
        boundary_root: Option<PathBuf>,
    },
    Image {
        path: PathBuf,
        result: Result<(Bitmap, u32, u32), String>,
    },
    SvgFile {
        rel_key: PathBuf,
        result: Result<(Bitmap, SvgDimensions, u16), String>,
    },
}

/// Persistent workbench state backing pure-CPU Markdown and SVG preview tabs.
pub struct PreviewState {
    /// Parsed Markdown caches keyed by workspace-relative path.
    md_docs: HashMap<PathBuf, CachedMarkdownDoc>,
    /// In-flight Markdown parse requests keyed by `rel_path -> version`.
    in_flight_md: HashMap<PathBuf, u64>,
    /// Loaded local SVG/PNG images for Markdown previews keyed by normalized absolute path.
    pub images: HashMap<PathBuf, PreviewImageEntry>,
    /// Loaded standalone `.svg` preview assets keyed by tab `rel_path` (zero-alloc lookup).
    pub svg_assets: HashMap<PathBuf, Result<SvgPreviewAsset, String>>,
    /// In-flight image/SVG asset keys deduplicating background loader requests.
    in_flight: HashSet<PathBuf>,
    /// Per-preview-tab synchronized scroll state `(last_source_ratio, last_applied_ratio)`.
    scroll_sync: HashMap<PathBuf, (f32, f32)>,
    /// Reusable cached source scroll ratios `(rel_path, ratio)` updated with zero steady-frame alloc.
    source_ratios: Vec<(PathBuf, f32)>,
    /// Current zoom percentage for standalone `.svg` previews.
    pub svg_zoom_percent: u16,
    /// Pre-formatted zoom label (`"100%"`) avoiding per-frame allocations.
    pub svg_zoom_label: Cow<'static, str>,
    /// Whether the subtle backdrop frame is enabled for SVG previews.
    pub svg_show_backdrop: bool,
    loader_tx: Option<mpsc::Sender<LoaderRequest>>,
    loader_rx: Option<mpsc::Receiver<LoaderResponse>>,
    shared_waker: Option<Arc<Mutex<Option<Waker>>>>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewState {
    /// Creates an empty preview subsystem with lazy background loader startup.
    #[must_use]
    pub fn new() -> Self {
        Self {
            md_docs: HashMap::new(),
            in_flight_md: HashMap::new(),
            images: HashMap::new(),
            svg_assets: HashMap::new(),
            in_flight: HashSet::new(),
            scroll_sync: HashMap::new(),
            source_ratios: Vec::new(),
            svg_zoom_percent: 100,
            svg_zoom_label: Cow::Borrowed("100%"),
            svg_show_backdrop: true,
            loader_tx: None,
            loader_rx: None,
            shared_waker: None,
        }
    }

    /// Attaches the workbench's shared `Waker` so background raster/parse completion wakes the UI.
    pub(crate) fn set_waker(&mut self, waker: Arc<Mutex<Option<Waker>>>) {
        self.shared_waker = Some(waker);
    }

    /// Returns the cached parsed Markdown document for `rel_path`, if built.
    #[must_use]
    pub fn markdown_doc(&self, rel_path: &Path) -> Option<&CachedMarkdownDoc> {
        self.md_docs.get(rel_path)
    }

    /// Returns the most recently synchronized scroll ratio (`0.0..=1.0`) for `rel_path`.
    #[must_use]
    pub fn scroll_ratio_for(&self, rel_path: &Path) -> f32 {
        self.scroll_sync
            .get(rel_path)
            .map_or(0.0, |&(_, applied)| applied)
    }

    /// Returns `true` if `path` (canonicalized or lexical) has a ready rasterized image in cache.
    #[must_use]
    pub fn has_loaded_image(&self, path: &Path) -> bool {
        matches!(self.images.get(path), Some(PreviewImageEntry::Ready { .. }))
            || matches!(self.svg_assets.get(path), Some(Ok(_)))
    }

    /// Sets the SVG preview zoom level and updates the pre-formatted label.
    pub fn set_svg_zoom(&mut self, percent: u16) {
        self.svg_zoom_percent = percent.clamp(25, 400);
        self.svg_zoom_label = Cow::Owned(format!("{}%", self.svg_zoom_percent));
    }

    fn ensure_worker(&mut self) {
        if self.loader_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<LoaderRequest>();
        let (resp_tx, resp_rx) = mpsc::channel::<LoaderResponse>();
        let waker_slot = self.shared_waker.clone();

        let _ = thread::Builder::new()
            .name("rscode-preview-loader".into())
            .spawn(move || {
                let mut svg_cache = SvgIconCache::new();
                let mut md_engine = SyntaxEngine::new();
                while let Ok(req) = req_rx.recv() {
                    let resp = match req {
                        LoaderRequest::Markdown {
                            rel_path,
                            version,
                            text,
                            base_dir,
                            boundary_root,
                        } => {
                            let doc = parse_markdown_document(
                                &text,
                                version,
                                base_dir.as_deref(),
                                boundary_root.as_deref(),
                                &mut md_engine,
                            );
                            LoaderResponse::Markdown {
                                rel_path,
                                doc,
                                boundary_root,
                            }
                        }
                        LoaderRequest::Image {
                            path,
                            boundary_root,
                            raster_size,
                        } => LoaderResponse::Image {
                            result: load_image_off_thread(
                                &path,
                                boundary_root.as_deref(),
                                raster_size,
                                &mut svg_cache,
                            ),
                            path,
                        },
                        LoaderRequest::SvgFile {
                            rel_key,
                            abs_path,
                            boundary_root,
                            raster_size,
                        } => LoaderResponse::SvgFile {
                            result: load_svg_file_off_thread(
                                &abs_path,
                                boundary_root.as_deref(),
                                raster_size,
                                &mut svg_cache,
                            ),
                            rel_key,
                        },
                    };
                    if resp_tx.send(resp).is_err() {
                        break;
                    }
                    if let Some(slot) = &waker_slot
                        && let Ok(guard) = slot.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                }
            });

        self.loader_tx = Some(req_tx);
        self.loader_rx = Some(resp_rx);
    }

    fn request_markdown(
        &mut self,
        rel_path: PathBuf,
        version: u64,
        text: String,
        base_dir: Option<PathBuf>,
        boundary_root: Option<PathBuf>,
    ) {
        if self.in_flight_md.get(&rel_path) == Some(&version) {
            return;
        }
        self.in_flight_md.insert(rel_path.clone(), version);
        self.ensure_worker();
        if let Some(tx) = &self.loader_tx {
            let _ = tx.send(LoaderRequest::Markdown {
                rel_path,
                version,
                text,
                base_dir,
                boundary_root,
            });
        }
    }

    fn request_image(&mut self, path: PathBuf, boundary_root: Option<PathBuf>, raster_size: u16) {
        if self.images.contains_key(&path) || !self.in_flight.insert(path.clone()) {
            return;
        }
        self.ensure_worker();
        if let Some(tx) = &self.loader_tx {
            let _ = tx.send(LoaderRequest::Image {
                path,
                boundary_root,
                raster_size,
            });
        }
    }

    fn request_svg_file(
        &mut self,
        rel_key: &Path,
        workspace_root: Option<&Path>,
        raster_size: u16,
    ) {
        if self.svg_assets.contains_key(rel_key) || self.in_flight.contains(rel_key) {
            return;
        }
        let abs_path = if rel_key.is_absolute() {
            rel_key.to_path_buf()
        } else if let Some(r) = workspace_root {
            r.join(rel_key)
        } else {
            return;
        };
        let boundary_root = workspace_root
            .map(Path::to_path_buf)
            .or_else(|| abs_path.parent().map(Path::to_path_buf));
        let key_owned = rel_key.to_path_buf();
        self.in_flight.insert(key_owned.clone());
        self.ensure_worker();
        if let Some(tx) = &self.loader_tx {
            let _ = tx.send(LoaderRequest::SvgFile {
                rel_key: key_owned,
                abs_path,
                boundary_root,
                raster_size,
            });
        }
    }

    /// Drains completed off-thread Markdown parses and image/SVG rasterizations into cache.
    pub fn poll_updates(&mut self) -> bool {
        let Some(rx) = &self.loader_rx else {
            return false;
        };
        let mut changed = false;
        let mut pending_imgs: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            changed = true;
            match msg {
                LoaderResponse::Markdown {
                    rel_path,
                    doc,
                    boundary_root,
                } => {
                    if self.in_flight_md.get(&rel_path) == Some(&doc.version) {
                        self.in_flight_md.remove(&rel_path);
                    }
                    let is_newer = self
                        .md_docs
                        .get(&rel_path)
                        .is_none_or(|prev| doc.version >= prev.version);
                    if is_newer {
                        for img in &doc.referenced_images {
                            pending_imgs.push((img.clone(), boundary_root.clone()));
                        }
                        self.md_docs.insert(rel_path, doc);
                    }
                }
                LoaderResponse::Image { path, result } => {
                    self.in_flight.remove(&path);
                    let entry = match result {
                        Ok((bitmap, width, height)) => PreviewImageEntry::Ready {
                            bitmap,
                            width,
                            height,
                            dims_label: format!("{width} × {height} px"),
                        },
                        Err(e) => PreviewImageEntry::Failed(e),
                    };
                    self.images.insert(path, entry);
                }
                LoaderResponse::SvgFile { rel_key, result } => {
                    self.in_flight.remove(&rel_key);
                    let mapped = result.map(|(bitmap, dims, raster_size)| SvgPreviewAsset {
                        bitmap,
                        dims,
                        dims_label: format!("{} × {} px", dims.width, dims.height),
                        raster_size,
                    });
                    self.svg_assets.insert(rel_key, mapped);
                }
            }
        }
        for (img, boundary) in pending_imgs {
            self.request_image(img, boundary, 256);
        }
        changed
    }

    /// Updates cached source editor scroll ratios for open preview tabs with zero steady-frame alloc.
    pub(crate) fn refresh_source_ratios(
        &mut self,
        root: &EditorGroupNode,
        path_to_buffer: &HashMap<PathBuf, rscode_core::BufferId>,
        buffers: &HashMap<rscode_core::BufferId, crate::BufferEntry>,
        tab_views: &HashMap<u64, crate::TabViewState>,
    ) {
        if self.md_docs.is_empty() {
            return;
        }
        self.source_ratios
            .retain(|(p, _)| self.md_docs.contains_key(p));
        update_source_ratios_node(
            root,
            &self.md_docs,
            path_to_buffer,
            buffers,
            tab_views,
            &mut self.source_ratios,
        );
    }

    fn cached_source_ratio(&self, rel_path: &Path) -> Option<f32> {
        self.source_ratios
            .iter()
            .find(|(p, _)| p == rel_path)
            .map(|&(_, r)| r)
    }

    /// Renders a Markdown or SVG preview tab directly via pure-CPU `cpui` widgets.
    pub fn render_tab(
        &mut self,
        ui: &mut Ui<'_>,
        rel_path: &Path,
        kind: TabKind,
        workspace_root: Option<&Path>,
        theme: &ThemePackage,
    ) {
        match kind {
            TabKind::MarkdownPreview => {
                let source_scroll_ratio = self.cached_source_ratio(rel_path);
                let target = source_scroll_ratio.and_then(|ratio| {
                    if let Some(entry) = self.scroll_sync.get_mut(rel_path) {
                        if (ratio - entry.0).abs() > 0.002 {
                            entry.0 = ratio;
                            Some(ratio)
                        } else {
                            None
                        }
                    } else {
                        self.scroll_sync.insert(rel_path.to_path_buf(), (ratio, 0.0));
                        Some(ratio)
                    }
                });
                if let Some(doc) = self.md_docs.get(rel_path) {
                    let (_, applied) =
                        markdown::render_markdown_preview(ui, doc, &self.images, target, theme);
                    if let Some(entry) = self.scroll_sync.get_mut(rel_path) {
                        entry.1 = applied;
                    }
                } else {
                    ui.container(cpui::Style::column().fill().center())
                        .children(|ui| {
                            ui.text("Rendering Markdown preview...")
                                .text_sm()
                                .text_color(crate::to_cpui_color(theme.colors.tab_inactive_fg));
                        });
                }
            }
            TabKind::SvgPreview => {
                self.request_svg_file(rel_path, workspace_root, 256);
                let (asset, err) = match self.svg_assets.get(rel_path) {
                    Some(Ok(a)) => (Some(a), None),
                    Some(Err(e)) => (None, Some(e.as_str())),
                    None => (None, None),
                };
                let act = svg::render_svg_preview(
                    ui,
                    rel_path,
                    asset,
                    err,
                    self.svg_zoom_percent,
                    &self.svg_zoom_label,
                    self.svg_show_backdrop,
                    theme,
                );
                match act {
                    SvgPreviewAction::None => {}
                    SvgPreviewAction::ZoomOut => {
                        self.set_svg_zoom(step_zoom(self.svg_zoom_percent, false));
                    }
                    SvgPreviewAction::ZoomReset => self.set_svg_zoom(100),
                    SvgPreviewAction::ZoomIn => {
                        self.set_svg_zoom(step_zoom(self.svg_zoom_percent, true));
                    }
                    SvgPreviewAction::ToggleBackdrop => {
                        self.svg_show_backdrop = !self.svg_show_backdrop;
                    }
                }
            }
            TabKind::Text
            | TabKind::Diff { .. }
            | TabKind::SettingsEditor
            | TabKind::KeybindingsEditor
            | TabKind::Terminal { .. }
            | TabKind::ExtensionDetail { .. } => {}
        }
    }
}

fn verify_contained(target: &Path, boundary_root: Option<&Path>) -> Result<PathBuf, String> {
    let canon_target = fs::canonicalize(target).map_err(|e| format!("Image unavailable: {e}"))?;
    if let Some(root) = boundary_root {
        let canon_root =
            fs::canonicalize(root).map_err(|e| format!("Workspace root unavailable: {e}"))?;
        if !canon_target.starts_with(&canon_root) {
            return Err("Blocked image path outside workspace boundary".to_owned());
        }
    }
    Ok(canon_target)
}

fn load_image_off_thread(
    path: &Path,
    boundary_root: Option<&Path>,
    raster_size: u16,
    svg_cache: &mut SvgIconCache,
) -> Result<(Bitmap, u32, u32), String> {
    let canon = verify_contained(path, boundary_root)?;
    let ext = canon
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "svg" {
        let (bmp, dims, _) = load_svg_file_off_thread(&canon, boundary_root, raster_size, svg_cache)?;
        Ok((bmp, dims.width, dims.height))
    } else if ext == "png" {
        let bytes = fs::read(&canon).map_err(|e| format!("Failed to read PNG: {e}"))?;
        let bmp = Bitmap::from_png(&bytes).map_err(|e| format!("Invalid PNG: {e}"))?;
        let (w, h) = bmp.size();
        Ok((bmp, w, h))
    } else {
        Err(format!("Unsupported preview image format: .{ext}"))
    }
}

fn load_svg_file_off_thread(
    path: &Path,
    boundary_root: Option<&Path>,
    raster_size: u16,
    svg_cache: &mut SvgIconCache,
) -> Result<(Bitmap, SvgDimensions, u16), String> {
    let canon = verify_contained(path, boundary_root)?;
    let raw = fs::read_to_string(&canon).map_err(|e| format!("Failed to read SVG: {e}"))?;
    let dims = parse_svg_dimensions(&raw);
    let key_str = format!("preview:{}@{raster_size}", canon.display());
    let key = svg_cache
        .insert_svg(&key_str, &raw, raster_size)
        .ok_or_else(|| "SVG contains no rasterizable zeno vector shapes".to_owned())?;
    let rgba = svg_cache
        .get(key)
        .ok_or_else(|| "Missing rasterized SVG bitmap".to_owned())?;
    let bmp = Bitmap::from_rgba(u32::from(rgba.width), u32::from(rgba.height), rgba.rgba.clone())
        .ok_or_else(|| "Failed to construct preview bitmap".to_owned())?;
    Ok((bmp, dims, raster_size))
}

impl WorkbenchApp {
    /// Polls completed off-thread preview results and queues stale Markdown tabs with zero steady alloc.
    pub(crate) fn poll_preview_updates(&mut self) {
        if !self.preview.shared_waker.is_some() {
            self.preview.set_waker(Arc::clone(&self.shared_waker));
        }
        let _ = self.preview.poll_updates();
        let root = self
            .workspace_index
            .as_ref()
            .map(rscode_workspace::WorkspaceIndex::root);
        queue_stale_markdown_node(
            &self.editor_groups.root,
            &self.path_to_buffer,
            &self.buffers,
            root,
            &mut self.preview,
        );
    }

    /// Opens a pure-CPU live preview for the active Markdown or SVG tab.
    pub fn open_preview_current(&mut self, to_side: bool) -> bool {
        let Some(active_tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .cloned()
        else {
            return false;
        };
        let is_svg = active_tab
            .rel_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        let kind = if is_svg {
            TabKind::SvgPreview
        } else {
            TabKind::MarkdownPreview
        };
        let preview_title = format!("Preview {}", active_tab.title);
        let rel_path = active_tab.rel_path.clone();

        self.preview.set_waker(Arc::clone(&self.shared_waker));
        let root = self
            .workspace_index
            .as_ref()
            .map(rscode_workspace::WorkspaceIndex::root);
        if is_svg {
            self.preview.request_svg_file(&rel_path, root, 256);
        } else if let Some(&buf_id) = self.path_to_buffer.get(&rel_path)
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            let text = entry.buffer.rope().to_string();
            let ver = entry.buffer.version();
            let abs = root
                .map(|r| r.join(&rel_path))
                .or_else(|| entry.buffer.path().map(Path::to_path_buf));
            let base_dir = abs.as_deref().and_then(Path::parent).map(Path::to_path_buf);
            let boundary_root = root.map(Path::to_path_buf).or_else(|| base_dir.clone());
            self.preview
                .request_markdown(rel_path.clone(), ver, text, base_dir, boundary_root);
        }

        if to_side {
            let new_group_id = self.editor_groups.split_active(SplitAxis::Horizontal);
            self.editor_group_count = self.editor_groups.leaf_count();
            let tab_id = self.editor_groups.alloc_tab_id();
            if let Some(group) = self.editor_groups.root.find_group_mut(new_group_id) {
                group.tabs = vec![EditorTab {
                    id: tab_id,
                    title: preview_title,
                    rel_path,
                    language: active_tab.language,
                    kind,
                    is_preview: false,
                    is_sticky: false,
                    is_dirty: false,
                    cursor_line: 1,
                    cursor_col: 1,
                    line_ending: active_tab.line_ending,
                    breadcrumbs: active_tab.breadcrumbs,
                }];
                group.active_tab = 0;
            }
        } else {
            let tab_id = self.editor_groups.alloc_tab_id();
            let preview_tab = EditorTab {
                id: tab_id,
                title: preview_title,
                rel_path,
                language: active_tab.language,
                kind,
                is_preview: false,
                is_sticky: false,
                is_dirty: false,
                cursor_line: 1,
                cursor_col: 1,
                line_ending: active_tab.line_ending,
                breadcrumbs: active_tab.breadcrumbs,
            };
            if let Some(group) = self.editor_groups.active_grid_group_mut() {
                group.open_or_focus(preview_tab, false);
            }
        }
        true
    }

    /// Exposes mutable tab viewport state by `tab_id` for deterministic preview scroll sync tests.
    pub fn tab_views_mut_for_test(&mut self, tab_id: u64) -> Option<&mut crate::TabViewState> {
        self.tab_views.get_mut(&tab_id)
    }
}

fn queue_stale_markdown_node(
    node: &EditorGroupNode,
    path_to_buffer: &HashMap<PathBuf, rscode_core::BufferId>,
    buffers: &HashMap<rscode_core::BufferId, crate::BufferEntry>,
    workspace_root: Option<&Path>,
    preview: &mut PreviewState,
) {
    match node {
        EditorGroupNode::Leaf(group) => {
            for tab in &group.tabs {
                if tab.kind != TabKind::MarkdownPreview {
                    continue;
                }
                let Some(&buf_id) = path_to_buffer.get(&tab.rel_path) else {
                    continue;
                };
                let Some(entry) = buffers.get(&buf_id) else {
                    continue;
                };
                let ver = entry.buffer.version();
                let fresh = preview
                    .md_docs
                    .get(&tab.rel_path)
                    .is_some_and(|d| d.version == ver);
                let pending = preview.in_flight_md.get(&tab.rel_path) == Some(&ver);
                if fresh || pending {
                    continue;
                }
                let text = entry.buffer.rope().to_string();
                let abs = workspace_root
                    .map(|r| r.join(&tab.rel_path))
                    .or_else(|| entry.buffer.path().map(Path::to_path_buf));
                let base_dir = abs.as_deref().and_then(Path::parent).map(Path::to_path_buf);
                let boundary_root = workspace_root
                    .map(Path::to_path_buf)
                    .or_else(|| base_dir.clone());
                preview.request_markdown(tab.rel_path.clone(), ver, text, base_dir, boundary_root);
            }
        }
        EditorGroupNode::Split { first, second, .. } => {
            queue_stale_markdown_node(first, path_to_buffer, buffers, workspace_root, preview);
            queue_stale_markdown_node(second, path_to_buffer, buffers, workspace_root, preview);
        }
    }
}

fn update_source_ratios_node(
    node: &EditorGroupNode,
    md_docs: &HashMap<PathBuf, CachedMarkdownDoc>,
    path_to_buffer: &HashMap<PathBuf, rscode_core::BufferId>,
    buffers: &HashMap<rscode_core::BufferId, crate::BufferEntry>,
    tab_views: &HashMap<u64, crate::TabViewState>,
    out: &mut Vec<(PathBuf, f32)>,
) {
    match node {
        EditorGroupNode::Leaf(group) => {
            for tab in &group.tabs {
                if tab.kind == TabKind::Text
                    && md_docs.contains_key(&tab.rel_path)
                    && let Some(&buf_id) = path_to_buffer.get(&tab.rel_path)
                    && let Some(entry) = buffers.get(&buf_id)
                    && let Some(view) = tab_views.get(&tab.id)
                {
                    let line_count = entry.buffer.line_count().max(1);
                    let max_scroll_y = ((line_count as f32 * EDITOR_LINE_HEIGHT)
                        - view.last_rect.h * 0.5)
                        .max(1.0);
                    let ratio = (view.scroll_y / max_scroll_y).clamp(0.0, 1.0);
                    if let Some((_, existing)) = out.iter_mut().find(|(p, _)| p == &tab.rel_path) {
                        *existing = ratio;
                    } else {
                        out.push((tab.rel_path.clone(), ratio));
                    }
                }
            }
        }
        EditorGroupNode::Split { first, second, .. } => {
            update_source_ratios_node(first, md_docs, path_to_buffer, buffers, tab_views, out);
            update_source_ratios_node(second, md_docs, path_to_buffer, buffers, tab_views, out);
        }
    }
}
