//! macOS AppKit `NSMenu` bridge built on `objc2 = "0.6"` (already resolved in `Cargo.lock`).
//!
//! Scope: this module only. Every `unsafe` block carries an explicit `// SAFETY:` rationale,
//! following `cpui-desktop-0.4.3/src/tray/platform/macos.rs`.
#![allow(unsafe_code)] // Objective-C messaging

use std::ffi::c_void;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use cpui::Waker;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, Sel};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send, sel};
use rscode_workbench::menubar::MenuKeyEquivalent;
use rscode_workbench::{MenubarAction, MenubarItem, MenubarModel, TopLevelMenuId};

/// `NSUTF8StringEncoding`.
const UTF8: usize = 4;
/// `NSControlStateValueOn` and `NSControlStateValueOff`.
const ON: isize = 1;
const OFF: isize = 0;

/// AppKit `NSEventModifierFlags` bit masks.
const MOD_SHIFT: usize = 1 << 17;
const MOD_CONTROL: usize = 1 << 18;
const MOD_OPTION: usize = 1 << 19;
const MOD_COMMAND: usize = 1 << 20;

/// Bounded queue depth preventing main-thread blocking on rapid menu bursts.
const MENU_EVENT_QUEUE_CAP: usize = 64;

struct Ivars {
    tx: SyncSender<String>,
    waker: Arc<Mutex<Option<Waker>>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `Target` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "RscodeMenuTarget"]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        /// Handles selection of any `NSMenuItem` whose `representedObject` holds a wire ID.
        // SAFETY: matches AppKit target-action signature `- (void)picked:(id)sender`.
        #[unsafe(method(picked:))]
        fn picked(&self, sender: &AnyObject) {
            // SAFETY: public `NSMenuItem` getter returning `nil` or the `NSString` we installed.
            let obj: Option<Retained<AnyObject>> = unsafe { msg_send![sender, representedObject] };
            // SAFETY: `obj` is either `nil` or an `NSString` created by `ns_string`.
            let wire_id = unsafe { rust_string(obj.as_deref()) };
            if !wire_id.is_empty() {
                let _ = self.ivars().tx.try_send(wire_id);
                if let Ok(guard) = self.ivars().waker.lock()
                    && let Some(waker) = guard.as_ref()
                {
                    waker.wake();
                }
            }
        }
    }
);

impl Target {
    fn new(tx: SyncSender<String>, waker: Arc<Mutex<Option<Waker>>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { tx, waker });
        // SAFETY: `NSObject`'s designated initializer called on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) struct Backend {
    target: Retained<Target>,
    rx: Receiver<String>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Backend {
    pub(crate) fn install(waker: Waker) -> Option<Self> {
        // SAFETY: `+[NSThread isMainThread]` is a safe public AppKit/Foundation class method.
        let is_main: Bool = unsafe { msg_send![class!(NSThread), isMainThread] };
        if !is_main.as_bool() {
            return None;
        }
        let (tx, rx) = sync_channel(MENU_EVENT_QUEUE_CAP);
        let shared_waker = Arc::new(Mutex::new(Some(waker)));
        let target = Target::new(tx, shared_waker.clone());
        Some(Self {
            target,
            rx,
            waker: shared_waker,
        })
    }

    pub(crate) fn set_waker(&self, waker: Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker);
        }
    }

    pub(crate) fn drain_wire_ids(&self, out: &mut Vec<String>) {
        while let Ok(id) = self.rx.try_recv() {
            out.push(id);
        }
    }

    pub(crate) fn apply_model(&self, model: &MenubarModel) {
        // SAFETY: caller verified main thread in `Backend::install`; all AppKit calls operate on
        // freshly allocated `NSMenu` / `NSMenuItem` objects and `self.target` outlives them.
        unsafe {
            let ns_app: Option<Retained<AnyObject>> =
                msg_send![class!(NSApplication), sharedApplication];
            let Some(ns_app) = ns_app else {
                return;
            };
            let main_menu = new_menu("");

            // 1. Standard macOS Application menu (`rscode`).
            let (app_item, app_menu, services_menu) = self.build_app_menu(model);
            let _: () = msg_send![&*main_menu, addItem: &*app_item];
            let _: () = msg_send![&*ns_app, setServicesMenu: &*services_menu];
            let _ = app_menu;

            // 2. Visible Vanilla `Code - OSS 1.151.1` menus (inserted before `Window` per HIG).
            let mut help_menu_ref: Option<Retained<AnyObject>> = None;
            for top in model.menus.iter().filter(|top| !top.items.is_empty()) {
                if top.id == TopLevelMenuId::Help {
                    let window_item = self.build_window_menu(&ns_app, model);
                    let _: () = msg_send![&*main_menu, addItem: &*window_item];
                }
                let item = self.build_top_item(&top.label, &top.items);
                if top.id == TopLevelMenuId::Help {
                    let sub: Option<Retained<AnyObject>> = msg_send![&*item, submenu];
                    help_menu_ref = sub;
                }
                let _: () = msg_send![&*main_menu, addItem: &*item];
            }
            if let Some(help_menu) = help_menu_ref {
                let _: () = msg_send![&*ns_app, setHelpMenu: &*help_menu];
            }

            let _: () = msg_send![&*ns_app, setMainMenu: &*main_menu];
        }
    }

    /// # Safety
    /// Must run on the macOS main thread.
    unsafe fn build_app_menu(
        &self,
        model: &MenubarModel,
    ) -> (Retained<AnyObject>, Retained<AnyObject>, Retained<AnyObject>) {
        // SAFETY: guaranteed by caller; builds standard macOS Application menu hierarchy.
        unsafe {
            let root_item = make_menu_item(MenubarModel::APP_NAME, None, None, "", 0);
            let menu = new_menu(MenubarModel::APP_NAME);

            let labels = &model.app_menu_labels;
            let about = self.make_action_item(
                &labels.about,
                &MenubarAction::ShowAbout,
                None,
                false,
                false,
            );
            let _: () = msg_send![&*menu, addItem: &*about];
            add_separator(&menu);

            // Mirror `File > Preferences` submenu inside macOS app menu if present.
            if let Some(file_menu) = model.menus.first()
                && let Some(MenubarItem::Submenu { items, .. }) = file_menu
                    .items
                    .iter()
                    .find(|i| matches!(i, MenubarItem::Submenu { submenu_id: Some("preferences"), .. }))
            {
                let prefs_item = make_menu_item(&labels.preferences, None, None, "", 0);
                let prefs_sub = self.build_submenu(&labels.preferences, items);
                let _: () = msg_send![&*prefs_item, setSubmenu: &*prefs_sub];
                let _: () = msg_send![&*menu, addItem: &*prefs_item];
                add_separator(&menu);
            }

            let services_item = make_menu_item(&labels.services, None, None, "", 0);
            let services_menu = new_menu(&labels.services);
            let _: () = msg_send![&*services_item, setSubmenu: &*services_menu];
            let _: () = msg_send![&*menu, addItem: &*services_item];
            add_separator(&menu);

            let hide = make_menu_item(&labels.hide, None, Some(sel!(hide:)), "h", MOD_COMMAND);
            let hide_others = make_menu_item(
                &labels.hide_others,
                None,
                Some(sel!(hideOtherApplications:)),
                "h",
                MOD_COMMAND | MOD_OPTION,
            );
            let show_all = make_menu_item(&labels.show_all, None, Some(sel!(unhideAllApplications:)), "", 0);
            let _: () = msg_send![&*menu, addItem: &*hide];
            let _: () = msg_send![&*menu, addItem: &*hide_others];
            let _: () = msg_send![&*menu, addItem: &*show_all];
            add_separator(&menu);

            let quit = make_menu_item(&labels.quit, None, Some(sel!(terminate:)), "q", MOD_COMMAND);
            let _: () = msg_send![&*menu, addItem: &*quit];

            let _: () = msg_send![&*root_item, setSubmenu: &*menu];
            (root_item, menu, services_menu)
        }
    }

    /// # Safety
    /// Must run on the macOS main thread.
    unsafe fn build_window_menu(&self, ns_app: &AnyObject, model: &MenubarModel) -> Retained<AnyObject> {
        // SAFETY: guaranteed by caller; registers standard AppKit Window menu actions.
        unsafe {
            let labels = &model.app_menu_labels;
            let root_item = make_menu_item(&labels.window, None, None, "", 0);
            let menu = new_menu(&labels.window);
            let minimize = make_menu_item(&labels.minimize, None, Some(sel!(performMiniaturize:)), "m", MOD_COMMAND);
            let zoom = make_menu_item(&labels.zoom, None, Some(sel!(performZoom:)), "", 0);
            let front = make_menu_item(&labels.bring_to_front, None, Some(sel!(arrangeInFront:)), "", 0);
            let _: () = msg_send![&*menu, addItem: &*minimize];
            let _: () = msg_send![&*menu, addItem: &*zoom];
            add_separator(&menu);
            let _: () = msg_send![&*menu, addItem: &*front];
            let _: () = msg_send![&*root_item, setSubmenu: &*menu];
            let _: () = msg_send![ns_app, setWindowsMenu: &*menu];
            root_item
        }
    }

    /// # Safety
    /// Must run on the macOS main thread.
    unsafe fn build_top_item(&self, label: &str, items: &[MenubarItem]) -> Retained<AnyObject> {
        // SAFETY: guaranteed by caller.
        unsafe {
            let root = make_menu_item(label, None, None, "", 0);
            let sub = self.build_submenu(label, items);
            let _: () = msg_send![&*root, setSubmenu: &*sub];
            root
        }
    }

    /// # Safety
    /// Must run on the macOS main thread.
    unsafe fn build_submenu(&self, title: &str, items: &[MenubarItem]) -> Retained<AnyObject> {
        // SAFETY: guaranteed by caller; disables auto-enabling so `WhenContext` governs state.
        unsafe {
            let menu = new_menu(title);
            for entry in items {
                match entry {
                    MenubarItem::Separator => add_separator(&menu),
                    MenubarItem::Action {
                        label,
                        action,
                        key_equivalent,
                        checked,
                        disabled,
                        ..
                    } => {
                        let ns_item = self.make_action_item(
                            label,
                            action,
                            key_equivalent.as_ref(),
                            *checked,
                            *disabled,
                        );
                        let _: () = msg_send![&*menu, addItem: &*ns_item];
                    }
                    MenubarItem::Submenu {
                        label,
                        disabled,
                        items,
                        ..
                    } => {
                        let ns_item = make_menu_item(label, None, None, "", 0);
                        let _: () = msg_send![&*ns_item, setEnabled: Bool::new(!*disabled)];
                        let sub = self.build_submenu(label, items);
                        let _: () = msg_send![&*ns_item, setSubmenu: &*sub];
                        let _: () = msg_send![&*menu, addItem: &*ns_item];
                    }
                }
            }
            menu
        }
    }

    /// # Safety
    /// Must run on the macOS main thread.
    unsafe fn make_action_item(
        &self,
        label: &str,
        action: &MenubarAction,
        key_eq: Option<&MenuKeyEquivalent>,
        checked: bool,
        disabled: bool,
    ) -> Retained<AnyObject> {
        let (key_str, mask) = key_eq.map_or(("", 0), |ke| (ke.key.as_str(), key_eq_mask(ke)));
        // SAFETY: guaranteed by caller; `self.target` responds to `picked:` and outlives the item.
        unsafe {
            let item = make_menu_item(label, Some(&self.target), Some(sel!(picked:)), key_str, mask);
            let wire = ns_string(&action.to_wire_id());
            let _: () = msg_send![&*item, setRepresentedObject: wire.as_deref()];
            let _: () = msg_send![&*item, setEnabled: Bool::new(!disabled)];
            let state = if checked { ON } else { OFF };
            let _: () = msg_send![&*item, setState: state];
            item
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: clear main menu only when dropping on the main thread so targets cannot dangle.
        unsafe {
            let is_main: Bool = msg_send![class!(NSThread), isMainThread];
            if is_main.as_bool() {
                let ns_app: Option<Retained<AnyObject>> =
                    msg_send![class!(NSApplication), sharedApplication];
                if let Some(app) = ns_app {
                    let _: () = msg_send![&*app, setMainMenu: None::<&AnyObject>];
                }
            }
        }
    }
}

fn key_eq_mask(ke: &MenuKeyEquivalent) -> usize {
    let mut mask = 0;
    if ke.shift {
        mask |= MOD_SHIFT;
    }
    if ke.ctrl {
        mask |= MOD_CONTROL;
    }
    if ke.alt {
        mask |= MOD_OPTION;
    }
    if ke.cmd {
        mask |= MOD_COMMAND;
    }
    mask
}

/// # Safety
/// Must run on the macOS main thread.
unsafe fn new_menu(title: &str) -> Retained<AnyObject> {
    let title_ns = ns_string(title);
    // SAFETY: guaranteed by caller; `alloc` result is initialized immediately.
    unsafe {
        let menu: Allocated<AnyObject> = msg_send![class!(NSMenu), alloc];
        let menu: Retained<AnyObject> = msg_send![menu, initWithTitle: title_ns.as_deref()];
        let _: () = msg_send![&*menu, setAutoenablesItems: Bool::NO];
        menu
    }
}

/// # Safety
/// Must run on the macOS main thread.
unsafe fn add_separator(menu: &AnyObject) {
    // SAFETY: guaranteed by caller; `+[NSMenuItem separatorItem]` returns a valid menu item.
    unsafe {
        let sep: Retained<AnyObject> = msg_send![class!(NSMenuItem), separatorItem];
        let _: () = msg_send![menu, addItem: &*sep];
    }
}

/// # Safety
/// Must run on the macOS main thread; if `action` is `Some`, `target` must respond to it.
unsafe fn make_menu_item(
    title: &str,
    target: Option<&Target>,
    action: Option<Sel>,
    key_eq: &str,
    mask: usize,
) -> Retained<AnyObject> {
    let title_clean = strip_trailing_ascii_mnemonic(title);
    let title_ns = ns_string(&title_clean);
    let key_ns = ns_string(key_eq);
    // SAFETY: guaranteed by caller; strings are valid `NSString`s and `alloc` is initialized at once.
    unsafe {
        let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
        let item: Retained<AnyObject> = msg_send![
            item,
            initWithTitle: title_ns.as_deref(),
            action: action,
            keyEquivalent: key_ns.as_deref()
        ];
        if !key_eq.is_empty() {
            let _: () = msg_send![&*item, setKeyEquivalentModifierMask: mask];
        }
        if let Some(t) = target {
            let _: () = msg_send![&*item, setTarget: t];
        }
        item
    }
}

fn strip_trailing_ascii_mnemonic(title: &str) -> std::borrow::Cow<'_, str> {
    // Strip Windows/Linux parenthetical mnemonics like `文件(F)`, `打开(O)...`, or `命令面板(C)…`
    // on macOS NSMenu while preserving any trailing ellipsis.
    let (core, suffix) = if let Some(s) = title.strip_suffix("...") {
        (s, "...")
    } else if let Some(s) = title.strip_suffix('…') {
        (s, "…")
    } else {
        (title, "")
    };
    let bytes = core.as_bytes();
    if bytes.len() >= 4
        && bytes[bytes.len() - 1] == b')'
        && bytes[bytes.len() - 2].is_ascii_alphabetic()
        && bytes[bytes.len() - 3] == b'('
    {
        let base = core[..bytes.len() - 3].trim_end();
        if suffix.is_empty() {
            return std::borrow::Cow::Borrowed(base);
        }
        return std::borrow::Cow::Owned(format!("{base}{suffix}"));
    }
    std::borrow::Cow::Borrowed(title)
}

fn ns_string(text: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: `alloc` is initialized immediately; `text.as_ptr()` is valid for `text.len()` bytes.
    unsafe {
        let s: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
        let bytes = text.as_ptr().cast::<c_void>();
        msg_send![s, initWithBytes: bytes, length: text.len(), encoding: UTF8]
    }
}

/// Copies an `NSString` into an owned Rust `String` (`nil` returns empty).
///
/// # Safety
/// `string` must be `nil` or a valid `NSString`.
unsafe fn rust_string(string: Option<&AnyObject>) -> String {
    let Some(string) = string else {
        return String::new();
    };
    // SAFETY: guaranteed by caller; `NSData` owns `length` bytes at `bytes` while alive.
    unsafe {
        let data: Option<Retained<AnyObject>> = msg_send![string, dataUsingEncoding: UTF8];
        let Some(data) = data else {
            return String::new();
        };
        let length: usize = msg_send![&*data, length];
        let bytes: *const c_void = msg_send![&*data, bytes];
        if bytes.is_null() || length == 0 {
            return String::new();
        }
        String::from_utf8_lossy(std::slice::from_raw_parts(bytes.cast::<u8>(), length)).into_owned()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_menu_refreshes_when_run_visibility_changes() {
        let mut app = rscode_workbench::WorkbenchApp::new(vec![]);
        let before = app.menubar_state_fingerprint();
        let has_run = |app: &rscode_workbench::WorkbenchApp| {
            app.build_menubar_model().menus.iter().any(|m| m.id == super::TopLevelMenuId::Run)
        };
        assert!(!has_run(&app));
        app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None).unwrap();
        assert_ne!(before, app.menubar_state_fingerprint());
        assert!(has_run(&app));
    }

    use super::strip_trailing_ascii_mnemonic;

    #[test]
    fn strips_parenthetical_mnemonics_including_before_ellipsis() {
        assert_eq!(strip_trailing_ascii_mnemonic("文件(F)"), "文件");
        assert_eq!(strip_trailing_ascii_mnemonic("打开(O)..."), "打开...");
        assert_eq!(strip_trailing_ascii_mnemonic("命令面板(C)…"), "命令面板…");
        assert_eq!(strip_trailing_ascii_mnemonic("设置"), "设置");
    }
}
