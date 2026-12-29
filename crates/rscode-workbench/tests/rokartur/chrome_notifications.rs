//! Notification model and toast interactions. Attribution in rokartur_chrome.rs.
use super::{center, sample};
use rscode_workbench::notifications::{
    NotificationAction, NotificationActionKind, NotificationProgress, NotificationSeverity,
    NotificationSource,
};
use rscode_workspace::nls::NlsCatalog;
use std::{sync::Arc, time::Duration};

fn action(title: &str, handle: u32) -> NotificationAction {
    NotificationAction {
        label: title.into(),
        kind: NotificationActionKind::Custom(handle.to_string()),
        is_primary: true,
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn extension_message_answers_the_picked_item_and_shows_in_the_bell() {
    let mut h = sample();
    let id = h.app.notifications.push(
        NotificationSeverity::Info,
        "Hello".into(),
        NotificationSource::Extension("Extension".into()),
        NotificationProgress::None,
        vec![action("Yes", 0), action("No", 1)],
        vec![],
        false,
        None,
    );
    h.frame();
    h.settle();
    let n = &h.app.notifications;
    let item = n.items.iter().find(|v| v.id == id).unwrap();
    assert_eq!(
        (item.message.as_str(), item.source.label()),
        ("Hello", "Extension")
    );
    assert!(n.has_visible_toasts() && !n.rects.toast_rects.is_empty());
    let tooltip = n.bell_tooltip().to_owned();
    let button = n
        .rects
        .action_rects
        .iter()
        .find(|&&(key, i, _)| key == id && i == 1)
        .expect("No action")
        .2;
    h.click_at(center(button));
    h.settle();
    let n = &h.app.notifications;
    assert_eq!(n.last_action_event, Some((id, "No".into())));
    assert!(n.items.is_empty() && !n.has_visible_toasts());
    assert!(
        tooltip == "1 New Notification",
        "[RK-1630] Expected singular bell tooltip for one extension message, got {tooltip:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn notification_progress_reports_into_its_toast_and_stays_800ms() {
    let mut h = sample();
    let mut report = |message: Option<String>, pct: Option<u32>| {
        h.app.notifications.upsert_progress(
            "1".into(),
            NotificationSeverity::Info,
            NotificationSource::Extension("port.messages".into()),
            "Working".into(),
            message,
            pct,
            false,
        )
    };
    let id = report(None, None);
    assert_eq!(report(Some("half".into()), Some(50)), id);
    h.frame();
    h.settle();
    let n = &h.app.notifications;
    let item = n.items.iter().find(|v| v.id == id).unwrap();
    assert_eq!(item.progress, NotificationProgress::Determinate(50));
    assert_eq!(item.progress_message.as_deref(), Some("half"));
    assert!(n.rects.toast_rects.iter().any(|&(key, _)| key == id));
    assert!(h.app.notifications.finish_progress("1", None));
    assert_eq!(h.app.notifications.items.len(), 1);
    h.advance(Duration::from_millis(800));
    h.settle();
    let remaining = h.app.notifications.items.len();
    assert!(
        remaining == 0,
        "[RK-1631] Completed notification progress should be removed after 800ms, got {remaining} retained item(s)"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_purge_timeout_runs_in_the_background_and_waits_for_focus_only_once_it_ends() {
    let mut h = sample();
    h.app
        .route_extension_message("Extension", NotificationSeverity::Info, "Hello".into());
    h.frame();
    h.settle();
    assert!(h.app.notifications.has_visible_toasts());
    h.advance(Duration::from_secs(3));
    h.ctx.set_window_focused(false);
    h.frame();
    assert!(h.app.notifications.has_visible_toasts());
    h.advance(Duration::from_secs(27));
    assert!(h.app.notifications.has_visible_toasts());
    h.ctx.set_window_focused(true);
    h.frame();
    assert!(h.app.notifications.has_visible_toasts());
    h.advance(Duration::from_secs(10));
    h.settle();
    assert!(
        !h.app.notifications.has_visible_toasts(),
        "[RK-1632] An expired background toast still shows after focus returns for 10s"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn localized_notification_preserves_extension_text_and_action_handles() {
    let mut h = sample();
    let module = "vs/workbench/browser/parts/notifications/notificationsStatus";
    let api = "vs/workbench/api/browser/mainThreadMessageService";
    let expected = "Jedno nowe powiadomienie";
    let catalog = NlsCatalog::from_contents(
        "pl",
        [
            (module, [("oneNotification", expected)]),
            (api, [("manageExtension", "Zarządzaj rozszerzeniem")]),
        ],
    );
    h.app.set_nls_catalog(Arc::new(catalog));
    assert!(h.app.nls().contains(module, "oneNotification"));
    let id = h.app.notifications.push(
        NotificationSeverity::Info,
        "Hello {1}".into(),
        NotificationSource::Extension("Example".into()),
        NotificationProgress::None,
        vec![action("Open", 42)],
        vec![],
        false,
        None,
    );
    h.frame();
    h.settle();
    let item = h
        .app
        .notifications
        .items
        .iter()
        .find(|it| it.id == id)
        .unwrap();
    assert_eq!(item.message, "Hello {1}");
    assert_eq!(item.actions[0].label, "Open");
    let tooltip = h.app.notifications.bell_tooltip().to_owned();
    h.app.dispatch_notification_action(id, 0);
    assert_eq!(
        h.app.notifications.last_action_event,
        Some((id, "Open".into()))
    );
    assert!(
        tooltip == expected,
        "[RK-1633] Expected Polish oneNotification from loaded language pack, got {tooltip:?}"
    );
}
