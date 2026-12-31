//! Off-thread pure-CPU extension icon decoding and `cpui::Bitmap::from_rgba` cache (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/extensions/browser/media/extensionsWidgets.css` (`36×36` list icon)
//! - `src/vs/workbench/contrib/extensions/browser/extensionsWidgets.ts` (`ExtensionIconWidget`)
//!
//! Zero disk I/O, zero network, zero PNG/SVG decoding, and zero heap allocations occur inside
//! `ui()` during steady frames: all decoding and premultiplied-alpha area scaling execute on a
//! dedicated background `std::thread` worker (`rscode-ext-icons`) publishing RGBA buffers over a
//! bounded channel and calling `Waker::wake`.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;

use cpui::{Bitmap, Waker};
use rscode_theme::SvgIconCache;
use rscode_vsix::{
    ExtensionIconFormat, HttpTransport, OpenVsxClient, VsixError, detect_icon_format,
    read_extension_icon,
};

use super::png_decode::{decode_png_rgba, scale_rgba_contain, scale_rgba_gaussian};

/// List row extension icon edge length matching `extensionsWidgets.css` (`36×36` logical px)
/// and live Electron `08_03_extensions_list_item_real_icon` (`icon_0: 36×36`).
pub const LIST_ICON_SIZE: u32 = 36;
/// Extension detail tab header icon edge length (`64×64` logical px).
pub const DETAIL_ICON_SIZE: u32 = 64;
const ICON_CHANNEL_CAPACITY: usize = 64;
const SVG_SUPERSAMPLE_FACTOR: u16 = 2;

enum IconRequest {
    Local {
        dir_key: String,
        install_dir: PathBuf,
    },
    Remote {
        dir_key: String,
        url: String,
        cache_dir: PathBuf,
    },
}

pub(super) struct DecodedIconResult {
    dir_key: String,
    list_rgba: Option<Arc<[u8]>>,
    detail_rgba: Option<Arc<[u8]>>,
}

pub(super) fn decode_local(dir_key: String, install_dir: &std::path::Path) -> DecodedIconResult {
    let decoded = read_extension_icon(install_dir)
        .and_then(|(fmt, bytes)| decode_icon_pair(fmt, &bytes));
    DecodedIconResult {
        dir_key,
        list_rgba: decoded.as_ref().map(|d| Arc::clone(&d.0)),
        detail_rgba: decoded.map(|d| d.1),
    }
}

enum IconEntry {
    Pending,
    Ready {
        list: Bitmap,
        detail: Option<Bitmap>,
    },
    Unavailable,
}

struct IconWorker {
    tx: SyncSender<IconRequest>,
    rx: Receiver<DecodedIconResult>,
}

struct SharedIconTransport(Arc<dyn HttpTransport>);

impl HttpTransport for SharedIconTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.0.get_bytes(url)
    }

    fn get_icon_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.0.get_icon_bytes(url)
    }
}

impl IconWorker {
    fn spawn(transport: Arc<dyn HttpTransport>, waker: Arc<Mutex<Option<Waker>>>) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<IconRequest>(ICON_CHANNEL_CAPACITY);
        let (res_tx, res_rx) = mpsc::sync_channel::<DecodedIconResult>(ICON_CHANNEL_CAPACITY);

        let _ = thread::Builder::new()
            .name("rscode-ext-icons".to_owned())
            .spawn(move || {
                let client = OpenVsxClient::with_transport(SharedIconTransport(transport));
                while let Ok(req) = req_rx.recv() {
                    let result = match req {
                        IconRequest::Local {
                            dir_key,
                            install_dir,
                        } => {
                            decode_local(dir_key, &install_dir)
                        }
                        IconRequest::Remote {
                            dir_key,
                            url,
                            cache_dir,
                        } => {
                            let decoded = client
                                .fetch_and_cache_icon(&url, &cache_dir, &dir_key)
                                .ok()
                                .and_then(|p| fs::read(p).ok())
                                .and_then(|bytes| {
                                    let fmt = detect_icon_format(&bytes)?;
                                    decode_icon_pair(fmt, &bytes)
                                });
                            DecodedIconResult {
                                dir_key,
                                list_rgba: decoded.as_ref().map(|d| Arc::clone(&d.0)),
                                detail_rgba: decoded.map(|d| d.1),
                            }
                        }
                    };
                    if res_tx.send(result).is_err() {
                        break;
                    }
                    if let Ok(guard) = waker.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                }
            });

        Self {
            tx: req_tx,
            rx: res_rx,
        }
    }
}

/// Decodes raw PNG or SVG icon bytes into `(LIST_ICON_SIZE, DETAIL_ICON_SIZE)` RGBA buffers.
#[must_use]
pub fn decode_icon_bytes_to_rgba(
    format: ExtensionIconFormat,
    bytes: &[u8],
    target_size: u32,
) -> Option<Arc<[u8]>> {
    match format {
        ExtensionIconFormat::Png => {
            let img = decode_png_rgba(bytes).ok()?;
            let scaled = scale_rgba_contain(&img.rgba, img.width, img.height, target_size, target_size);
            Some(Arc::from(scaled))
        }
        ExtensionIconFormat::Svg => {
            let raw = std::str::from_utf8(bytes).ok()?;
            let mut cache = SvgIconCache::new();
            let supersample = (target_size as u16).saturating_mul(SVG_SUPERSAMPLE_FACTOR).max(32);
            let key = cache.insert_svg("ext-icon", raw, supersample)?;
            let hi = cache.get(key)?;
            let scaled = scale_rgba_contain(
                &hi.rgba,
                u32::from(hi.width),
                u32::from(hi.height),
                target_size,
                target_size,
            );
            Some(Arc::from(scaled))
        }
    }
}

type DecodedIconPair = (Arc<[u8]>, Arc<[u8]>);

fn scale_png_list_icon(src: &[u8], src_w: u32, src_h: u32) -> Vec<u8> {
    if src_w == src_h && src_w > LIST_ICON_SIZE && src_w < LIST_ICON_SIZE * 2 {
        return scale_rgba_gaussian(src, src_w, LIST_ICON_SIZE);
    }
    scale_rgba_contain(src, src_w, src_h, LIST_ICON_SIZE, LIST_ICON_SIZE)
}

fn decode_icon_pair(format: ExtensionIconFormat, bytes: &[u8]) -> Option<DecodedIconPair> {
    match format {
        ExtensionIconFormat::Png => {
            let img = decode_png_rgba(bytes).ok()?;
            let list = scale_png_list_icon(&img.rgba, img.width, img.height);
            let detail = scale_rgba_contain(
                &img.rgba,
                img.width,
                img.height,
                DETAIL_ICON_SIZE,
                DETAIL_ICON_SIZE,
            );
            Some((Arc::from(list), Arc::from(detail)))
        }
        ExtensionIconFormat::Svg => {
            let raw = std::str::from_utf8(bytes).ok()?;
            let mut cache = SvgIconCache::new();
            let list = rscode_theme::RgbaBitmap::from_svg_multisampled(raw, LIST_ICON_SIZE as u16)?.rgba;
            let detail_key = cache.insert_svg("ext-icon-detail", raw, DETAIL_ICON_SIZE as u16)?;
            let detail = cache.get(detail_key)?.rgba.clone();
            Some((list, detail))
        }
    }
}

/// Thread-offloaded cache of `cpui::Bitmap` extension icons keyed by normalized `dir_key`.
#[derive(Default)]
pub struct ExtensionIconCache {
    entries: HashMap<String, IconEntry>,
    worker: Option<IconWorker>,
}

impl ExtensionIconCache {
    /// Creates an empty cache with zero spawned threads and zero allocations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets the cache and drops any active worker (e.g. when switching extensions directory or transport).
    pub fn reset(&mut self) {
        self.entries.clear();
        self.worker = None;
    }

    /// Returns the decoded `36×36` list icon bitmap if ready (zero I/O, zero allocations).
    #[inline]
    #[must_use]
    pub fn get_list_icon(&self, dir_key: &str) -> Option<&Bitmap> {
        match self.entries.get(dir_key)? {
            IconEntry::Ready { list, .. } => Some(list),
            IconEntry::Pending | IconEntry::Unavailable => None,
        }
    }

    /// Returns the decoded `64×64` detail icon bitmap if ready (zero I/O, zero allocations).
    #[inline]
    #[must_use]
    pub fn get_detail_icon(&self, dir_key: &str) -> Option<&Bitmap> {
        match self.entries.get(dir_key)? {
            IconEntry::Ready {
                detail: Some(bmp), ..
            } => Some(bmp),
            _ => None,
        }
    }

    /// Returns `true` if `dir_key` has already been queued, loaded, or marked unavailable.
    #[inline]
    #[must_use]
    pub fn has_entry(&self, dir_key: &str) -> bool {
        self.entries.contains_key(dir_key)
    }

    /// Queues off-thread decoding for a locally unpacked extension icon.
    pub fn request_local(
        &mut self,
        dir_key: String,
        install_dir: PathBuf,
        transport: &Arc<dyn HttpTransport>,
        waker: &Arc<Mutex<Option<Waker>>>,
    ) {
        if self.entries.contains_key(&dir_key) {
            return;
        }
        let worker = self.ensure_worker(transport, waker);
        if worker
            .tx
            .try_send(IconRequest::Local {
                dir_key: dir_key.clone(),
                install_dir,
            })
            .is_ok()
        {
            self.entries.insert(dir_key, IconEntry::Pending);
        }
    }

    /// Queues off-thread fetching and decoding for an Open VSX `files.icon` URL.
    pub fn request_remote(
        &mut self,
        dir_key: String,
        url: String,
        cache_dir: PathBuf,
        transport: &Arc<dyn HttpTransport>,
        waker: &Arc<Mutex<Option<Waker>>>,
    ) {
        if self.entries.contains_key(&dir_key) {
            return;
        }
        let worker = self.ensure_worker(transport, waker);
        if worker
            .tx
            .try_send(IconRequest::Remote {
                dir_key: dir_key.clone(),
                url,
                cache_dir,
            })
            .is_ok()
        {
            self.entries.insert(dir_key, IconEntry::Pending);
        }
    }

    /// Removes a stale cache entry (e.g. after reinstall or uninstall).
    pub fn invalidate(&mut self, dir_key: &str) {
        self.entries.remove(dir_key);
    }

    /// Non-blockingly drains completed icon decodes into `cpui::Bitmap::from_rgba` entries.
    pub fn poll(&mut self) -> bool {
        let mut updated = false;
        while let Some(res) = self.worker.as_ref().and_then(|w| w.rx.try_recv().ok()) {
            // A newer installed snapshot may already have replaced this remote icon.
            if matches!(self.entries.get(&res.dir_key), Some(IconEntry::Pending)) {
                self.install(res);
                updated = true;
            }
        }
        updated
    }

    pub(super) fn install(&mut self, res: DecodedIconResult) {
        let entry = res.list_rgba.and_then(|rgba| Bitmap::from_rgba(LIST_ICON_SIZE, LIST_ICON_SIZE, rgba))
            .map_or(IconEntry::Unavailable, |list| IconEntry::Ready {
                list,
                detail: res.detail_rgba.and_then(|d| Bitmap::from_rgba(DETAIL_ICON_SIZE, DETAIL_ICON_SIZE, d)),
            });
        self.entries.insert(res.dir_key, entry);
    }

    fn ensure_worker(
        &mut self,
        transport: &Arc<dyn HttpTransport>,
        waker: &Arc<Mutex<Option<Waker>>>,
    ) -> &IconWorker {
        if self.worker.is_none() {
            self.worker = Some(IconWorker::spawn(Arc::clone(transport), Arc::clone(waker)));
        }
        self.worker.as_ref().expect("icon worker spawned")
    }
}

#[cfg(test)]
#[path = "../../tests/support/stored_zip.rs"]
mod stored_zip;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_icons_preserve_coverage_and_ignore_transparent_rgb() {
        let svg = r##"<svg viewBox="0 0 2 2"><rect width="1" height="2" fill="#ff0000"/></svg>"##;
        let half = rscode_theme::RgbaBitmap::from_svg_multisampled(svg, 1).unwrap();
        assert_eq!(&*half.rgba, &[255, 0, 0, 128]);
        let mut src = [10, 20, 30, 128].repeat(64 * 64);
        assert_eq!(scale_png_list_icon(&src, 64, 64), [10, 20, 30, 128].repeat(36 * 36));
        src[..4].copy_from_slice(&[255, 255, 255, 0]);
        let scaled = scale_png_list_icon(&src, 64, 64);
        assert_eq!(&scaled[..3], &[10, 20, 30]);
        assert!(scaled[3] < 128);
    }

    #[test]
    fn decodes_vsix_icon_fixtures_png_and_svg_to_36x36_rgba() {
        // A single opaque red RGBA pixel.
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82,
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
            137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
            31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69,
            78, 68, 174, 66, 96, 130,
        ];
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#ff0000"/></svg>"##;
        for (name, icon) in [("icon.png", png), ("icon.svg", svg.as_slice())] {
            let tmp = std::env::temp_dir().join(format!("rscode-icon-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&tmp);
            let manifest = format!(r#"{{"name":"icons","publisher":"rscode","version":"1.0.0","icon":"{name}"}}"#);
            let zip = stored_zip::build_stored_zip(&[
                ("extension/package.json", manifest.as_bytes()),
                (&format!("extension/{name}"), icon),
            ]);
            let pkg = rscode_vsix::extract_vsix_reader(
                std::io::Cursor::new(zip), &tmp, rscode_vsix::ArchiveLimits::default(),
            ).unwrap();
            let (fmt, bytes) = read_extension_icon(&pkg.install_dir).unwrap();
            assert_eq!(bytes, icon);
            let mut cache = ExtensionIconCache::new();
            cache.install(decode_local(pkg.id.dir_key(), &pkg.install_dir));
            assert!(cache.get_list_icon(&pkg.id.dir_key()).is_some());
            assert!(cache.get_detail_icon(&pkg.id.dir_key()).is_some());
            let list = decode_icon_bytes_to_rgba(fmt, &bytes, LIST_ICON_SIZE).unwrap();
            let (rgba, _) = decode_icon_pair(fmt, &bytes).unwrap();
            assert_eq!(list.len(), rgba.len());
            assert_eq!(rgba.len(), (LIST_ICON_SIZE * LIST_ICON_SIZE * 4) as usize);
            let mid = ((LIST_ICON_SIZE / 2) * LIST_ICON_SIZE + (LIST_ICON_SIZE / 2)) as usize * 4;
            assert!(rgba[mid] > 200 && rgba[mid + 3] > 200, "{name}");
            fs::remove_dir_all(tmp).unwrap();
        }
    }
}
