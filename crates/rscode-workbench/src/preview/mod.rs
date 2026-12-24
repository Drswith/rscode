//! Zero-WebView pure-CPU Markdown & SVG live split preview subsystem (`M8-AC1`).
//!
//! Disk reads, SVG XML parsing/`zeno` rasterization, and PNG decoding all run on a
//! dedicated background `rscode-preview-loader` thread; `ui()` only reads cached
//! `CachedMarkdownDoc` and `cpui::Bitmap` snapshots.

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

use crate::editor_canvas::EDITOR_LINE_HEIGHT;
use crate::editor_groups::{EditorGroup, EditorTab, SplitAxis, TabKind};
use crate::WorkbenchApp;

pub use markdown::{CachedMarkdownDoc, MdBlock, MdRun, PreviewImageEntry, parse_markdown_document};
pub use svg::{SvgDimensions, SvgPreviewAction, SvgPreviewAsset, parse_svg_dimensions, step_zoom};

enum LoaderRequest {
    Image { path: PathBuf, raster_size: u16 },
    SvgFile { path: PathBuf, raster_size: u16 },
}

enum LoaderResponse {
    Image {
        path: PathBuf,
        result: Result<(Bitmap, u32, u32), String>,
    },
    SvgFile {
        path: PathBuf,
        result: Result<(Bitmap, SvgDimensions, u16), String>,
    },
}

/// Persistent workbench state backing pure-CPU Markdown and SVG preview tabs.
pub struct PreviewState {
    md_engine: Option<SyntaxEngine>,
    /// Parsed Markdown caches keyed by workspace-relative path.
    md_docs: HashMap<PathBuf, CachedMarkdownDoc>,
    /// Loaded local SVG/PNG images for Markdown previews keyed by absolute path.
    pub images: HashMap<PathBuf, PreviewImageEntry>,
    /// Loaded standalone `.svg` preview assets keyed by absolute path.
    pub svg_assets: HashMap<PathBuf, Result<SvgPreviewAsset, String>>,
    /// In-flight asset paths deduplicating background loader requests.
    in_flight: HashSet<PathBuf>,
    /// Per-preview-tab synchronized scroll state `(last_source_ratio, last_applied_ratio)`.
    scroll_sync: HashMap<PathBuf, (f32, f32)>,
    /// Reusable cached source scroll ratios `(rel_path, ratio)` updated with zero steady-frame alloc.
    source_ratios: Vec<(PathBuf, f32)>,
    /// Current zoom percentage for standalone `.svg` previews.
    pub svg_zoom_percent: u16,
    /// Pre-formatted zoom label (`"100%"`) avoiding per-frame allocations.
    pub svg_zoom_label: Cow<'static, str>,
    /// Whether the subtle checkerboard/backdrop frame is enabled for SVG previews.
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
            md_engine: None,
            md_docs: HashMap::new(),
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

    /// Attaches the workbench's shared `Waker` so background raster completion wakes the UI.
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

    /// Returns `true` if `abs_path` has a ready rasterized SVG/PNG image in the preview cache.
    #[must_use]
    pub fn has_loaded_image(&self, abs_path: &Path) -> bool {
        matches!(
            self.images.get(abs_path),
            Some(PreviewImageEntry::Ready { .. })
        ) || matches!(self.svg_assets.get(abs_path), Some(Ok(_)))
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
                while let Ok(req) = req_rx.recv() {
                    let resp = match req {
                        LoaderRequest::Image { path, raster_size } => LoaderResponse::Image {
                            result: load_image_off_thread(&path, raster_size, &mut svg_cache),
                            path,
                        },
                        LoaderRequest::SvgFile { path, raster_size } => LoaderResponse::SvgFile {
                            result: load_svg_file_off_thread(&path, raster_size, &mut svg_cache),
                            path,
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

    fn request_image(&mut self, path: PathBuf, raster_size: u16) {
        if self.images.contains_key(&path) || !self.in_flight.insert(path.clone()) {
            return;
        }
        self.ensure_worker();
        if let Some(tx) = &self.loader_tx {
            let _ = tx.send(LoaderRequest::Image { path, raster_size });
        }
    }

    fn request_svg_file(&mut self, path: PathBuf, raster_size: u16) {
        if self.svg_assets.contains_key(&path) || !self.in_flight.insert(path.clone()) {
            return;
        }
        self.ensure_worker();
        if let Some(tx) = &self.loader_tx {
            let _ = tx.send(LoaderRequest::SvgFile { path, raster_size });
        }
    }

    /// Drains completed off-thread image/SVG rasterizations into the preview cache.
    pub fn poll_updates(&mut self) -> bool {
        let Some(rx) = &self.loader_rx else {
            return false;
        };
        let mut changed = false;
        while let Ok(msg) = rx.try_recv() {
            changed = true;
            match msg {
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
                LoaderResponse::SvgFile { path, result } => {
                    self.in_flight.remove(&path);
                    let mapped = result.map(|(bitmap, dims, raster_size)| SvgPreviewAsset {
                        bitmap,
                        dims,
                        dims_label: format!("{} × {} px", dims.width, dims.height),
                        raster_size,
                    });
                    self.svg_assets.insert(path, mapped);
                }
            }
        }
        changed
    }

    /// Updates the cached Markdown AST/highlights for `rel_path` when `version` changes.
    pub fn ensure_markdown_parsed(
        &mut self,
        rel_path: &Path,
        version: u64,
        text: &str,
        base_dir: Option<&Path>,
    ) {
        let needs_reparse = self
            .md_docs
            .get(rel_path)
            .is_none_or(|doc| doc.version != version);
        if !needs_reparse {
            return;
        }
        let engine = self.md_engine.get_or_insert_with(SyntaxEngine::new);
        let doc = parse_markdown_document(text, version, base_dir, engine);
        let imgs = doc.referenced_images.clone();
        self.md_docs.insert(rel_path.to_path_buf(), doc);
        for img in imgs {
            self.request_image(img, 256);
        }
    }

    /// Updates cached source editor scroll ratios for open preview tabs without reallocating on steady frames.
    pub(crate) fn refresh_source_ratios(
        &mut self,
        root: &crate::editor_groups::EditorGroupNode,
        path_to_buffer: &HashMap<PathBuf, rscode_core::BufferId>,
        buffers: &HashMap<rscode_core::BufferId, crate::BufferEntry>,
        tab_views: &HashMap<u64, crate::TabViewState>,
    ) {
        if self.md_docs.is_empty() {
            return;
        }
        self.source_ratios.retain(|(p, _)| self.md_docs.contains_key(p));
        update_source_ratios_node(root, &self.md_docs, path_to_buffer, buffers, tab_views, &mut self.source_ratios);
    }

    /// Looks up the cached source scroll ratio for `rel_path`.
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
                    let entry = self.scroll_sync.entry(rel_path.to_path_buf()).or_insert((0.0, 0.0));
                    if (ratio - entry.0).abs() > 0.002 {
                        entry.0 = ratio;
                        Some(ratio)
                    } else {
                        None
                    }
                });
                if let Some(doc) = self.md_docs.get(rel_path) {
                    let (_, applied) =
                        markdown::render_markdown_preview(ui, doc, &self.images, target, theme);
                    if let Some(entry) = self.scroll_sync.get_mut(rel_path) {
                        entry.1 = applied;
                    }
                } else {
                    ui.container(cpui::Style::column().fill().center()).children(|ui| {
                        ui.text("Empty Markdown preview.")
                            .text_sm()
                            .text_color(crate::to_cpui_color(theme.colors.tab_inactive_fg));
                    });
                }
            }
            TabKind::SvgPreview => {
                let abs_owned = if rel_path.is_absolute() {
                    Some(rel_path.to_path_buf())
                } else {
                    workspace_root.map(|r| r.join(rel_path))
                };
                if let Some(ref abs) = abs_owned {
                    self.request_svg_file(abs.clone(), 256);
                    let (asset, err) = match self.svg_assets.get(abs.as_path()) {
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
                } else {
                    ui.container(cpui::Style::column().fill().center()).children(|ui| {
                        ui.text("SVG file not found on disk.")
                            .text_sm()
                            .text_color(crate::to_cpui_color(theme.colors.tab_inactive_fg));
                    });
                }
            }
            TabKind::Text | TabKind::Diff { .. } => {}
        }
    }
}

fn load_image_off_thread(
    path: &Path,
    raster_size: u16,
    svg_cache: &mut SvgIconCache,
) -> Result<(Bitmap, u32, u32), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "svg" {
        let (bmp, dims, _) = load_svg_file_off_thread(path, raster_size, svg_cache)?;
        Ok((bmp, dims.width, dims.height))
    } else if ext == "png" {
        let bytes = fs::read(path).map_err(|e| format!("Failed to read PNG: {e}"))?;
        let bmp = Bitmap::from_png(&bytes).map_err(|e| format!("Invalid PNG: {e}"))?;
        let (w, h) = bmp.size();
        Ok((bmp, w, h))
    } else {
        Err(format!("Unsupported preview image format: .{ext}"))
    }
}

fn load_svg_file_off_thread(
    path: &Path,
    raster_size: u16,
    svg_cache: &mut SvgIconCache,
) -> Result<(Bitmap, SvgDimensions, u16), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Failed to read SVG: {e}"))?;
    let dims = parse_svg_dimensions(&raw);
    let key_str = format!("preview:{}@{raster_size}", path.display());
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
    /// Polls off-thread preview image/SVG rasterizations into `self.preview`.
    pub(crate) fn poll_preview_updates(&mut self) {
        self.preview.set_waker(Arc::clone(&self.shared_waker));
        let _ = self.preview.poll_updates();
        // Refresh cached Markdown previews for any open MarkdownPreview tabs whose buffer version changed.
        let mut md_paths: Vec<PathBuf> = Vec::new();
        collect_preview_paths(&self.editor_groups.root, &mut md_paths);
        let root = self
            .workspace_index
            .as_ref()
            .map(|i| i.root().to_path_buf());
        for rel in md_paths {
            let Some(&buf_id) = self.path_to_buffer.get(&rel) else {
                continue;
            };
            let Some(entry) = self.buffers.get(&buf_id) else {
                continue;
            };
            let ver = entry.buffer.version();
            let already_fresh = self
                .preview
                .md_docs
                .get(&rel)
                .is_some_and(|d| d.version == ver);
            if already_fresh {
                continue;
            }
            let text = entry.buffer.rope().to_string();
            let abs = root
                .as_ref()
                .map(|r| r.join(&rel))
                .or_else(|| entry.buffer.path().map(Path::to_path_buf));
            let base_dir = abs.as_deref().and_then(Path::parent);
            self.preview
                .ensure_markdown_parsed(&rel, ver, &text, base_dir);
        }
    }

    /// Opens a pure-CPU live preview for the active Markdown or SVG tab.
    ///
    /// When `to_side` is `true`, splits the active editor group horizontally (`Cmd/Ctrl+K V`).
    /// Otherwise opens the preview tab inside the active group (`Cmd/Ctrl+Shift+V`).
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

        // Warm parsed Markdown or SVG load request immediately.
        self.preview.set_waker(Arc::clone(&self.shared_waker));
        let root = self
            .workspace_index
            .as_ref()
            .map(|i| i.root().to_path_buf());
        if is_svg {
            let abs = if rel_path.is_absolute() {
                rel_path.clone()
            } else if let Some(r) = &root {
                r.join(&rel_path)
            } else {
                rel_path.clone()
            };
            self.preview.request_svg_file(abs, 256);
        } else if let Some(&buf_id) = self.path_to_buffer.get(&rel_path)
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            let text = entry.buffer.rope().to_string();
            let ver = entry.buffer.version();
            let abs = root
                .as_ref()
                .map(|r| r.join(&rel_path))
                .or_else(|| entry.buffer.path().map(Path::to_path_buf));
            self.preview
                .ensure_markdown_parsed(&rel_path, ver, &text, abs.as_deref().and_then(Path::parent));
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
                is_dirty: false,
                cursor_line: 1,
                cursor_col: 1,
                line_ending: active_tab.line_ending,
                breadcrumbs: active_tab.breadcrumbs,
            };
            if let Some(group) = self.editor_groups.active_group_mut() {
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

fn collect_preview_paths(node: &crate::editor_groups::EditorGroupNode, out: &mut Vec<PathBuf>) {
    match node {
        crate::editor_groups::EditorGroupNode::Leaf(group) => {
            for tab in &group.tabs {
                if tab.kind == TabKind::MarkdownPreview && !out.contains(&tab.rel_path) {
                    out.push(tab.rel_path.clone());
                }
            }
        }
        crate::editor_groups::EditorGroupNode::Split { first, second, .. } => {
            collect_preview_paths(first, out);
            collect_preview_paths(second, out);
        }
    }
}

fn update_source_ratios_node(
    node: &crate::editor_groups::EditorGroupNode,
    md_docs: &HashMap<PathBuf, CachedMarkdownDoc>,
    path_to_buffer: &HashMap<PathBuf, rscode_core::BufferId>,
    buffers: &HashMap<rscode_core::BufferId, crate::BufferEntry>,
    tab_views: &HashMap<u64, crate::TabViewState>,
    out: &mut Vec<(PathBuf, f32)>,
) {
    match node {
        crate::editor_groups::EditorGroupNode::Leaf(group) => {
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
        crate::editor_groups::EditorGroupNode::Split { first, second, .. } => {
            update_source_ratios_node(first, md_docs, path_to_buffer, buffers, tab_views, out);
            update_source_ratios_node(second, md_docs, path_to_buffer, buffers, tab_views, out);
        }
    }
}


