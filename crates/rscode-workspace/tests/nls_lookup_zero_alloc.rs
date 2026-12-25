//! Verifies that `NlsCatalog::lookup_plain` and `NlsCatalog::lookup_mnemonic` perform
//! strictly `0` heap allocations on both catalog hits and `default_en` fallbacks.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rscode_workspace::nls::{NlsCatalog, NlsKey};

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[test]
fn nls_catalog_lookups_perform_zero_heap_allocations() {
    const HIT_KEY: NlsKey = NlsKey::new("vs/editor/browser/editorExtensions", "miUndo", "Undo");
    const MISS_KEY: NlsKey = NlsKey::new("vs/missing", "miMissing", "Fallback");

    let catalog = NlsCatalog::from_main_i18n_json(
        "zh-cn",
        r#"{
            "version": "1.0.0",
            "contents": {
                "vs/editor/browser/editorExtensions": {
                    "miUndo": "撤消(&&U)"
                }
            }
        }"#,
    )
    .expect("build catalog");
    let english = NlsCatalog::english();

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);

    for _ in 0..1000 {
        let hit = std::hint::black_box(catalog.lookup_plain(HIT_KEY));
        assert_eq!(hit, "撤消(U)");
        let (mnem_text, mnem_ch) = std::hint::black_box(catalog.lookup_mnemonic(HIT_KEY));
        assert_eq!((mnem_text, mnem_ch), ("撤消(U)", Some('U')));
        let miss = std::hint::black_box(catalog.lookup_plain(MISS_KEY));
        assert_eq!(miss, "Fallback");
        let (en_text, en_ch) = std::hint::black_box(english.lookup_mnemonic(HIT_KEY));
        assert_eq!((en_text, en_ch), ("Undo", None));
    }

    TRACKING.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOC_COUNT.load(Ordering::SeqCst),
        0,
        "steady-frame NLS lookups must allocate 0 times"
    );
}
