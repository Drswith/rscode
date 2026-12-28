//! Resolve the action container for controls that expose only their label rect.
use std::cell::Cell;

use cpui::Rect;

use crate::{WorkbenchApp, view_containers::ViewContainerId};

thread_local! {
    static EXTENSION_LIST: Cell<Option<Rect>> = const { Cell::new(None) };
}

pub(crate) fn snapshot(app: &WorkbenchApp) {
    let views = &app.view_containers;
    let layout = &app.last_layout;
    let host = if views.active_primary == ViewContainerId::Extensions {
        layout.side_bar_rect
    } else if views.active_secondary == Some(ViewContainerId::Extensions) {
        layout.secondary_side_bar_rect
    } else if views.active_panel == ViewContainerId::Extensions {
        layout.panel_rect
    } else {
        None
    };
    // part.css and extensionsViewlet.css: exclude the title and search toolbar.
    EXTENSION_LIST.set(host.map(|r| {
        let header = if app.shell_metrics.is_modern() {
            32. + 42.
        } else {
            35. + 41.
        };
        Rect::new(r.x, r.y + header, r.w, (r.h - header).max(0.))
    }));
}

pub(super) fn anchor(r: Rect) -> Rect {
    // extensionsActions.ts:1279 and actionViewItems.ts:115 anchor to .action-item.
    // extension.css:261 and extensionActions.css:82 add 6px left and 2px top
    // to the icon in the vertically centered action container.
    if EXTENSION_LIST
        .get()
        .is_some_and(|list| list.contains(r.x, r.y))
    {
        const ICON_MARGIN_TOP: f32 = 2.;
        Rect::new(
            r.x - 6.,
            r.y - ICON_MARGIN_TOP * 0.5,
            r.w + 6.,
            r.h + ICON_MARGIN_TOP,
        )
    } else {
        r
    }
}

#[test]
fn only_extension_list_actions_include_the_icon_margins() {
    EXTENSION_LIST.set(Some(Rect::new(20., 80., 300., 400.)));
    assert_eq!(
        anchor(Rect::new(210., 120., 22., 22.)),
        Rect::new(204., 119., 28., 24.)
    );
    assert_eq!(
        anchor(Rect::new(210., 40., 22., 22.)),
        Rect::new(210., 40., 22., 22.)
    );
    EXTENSION_LIST.set(None);
}
