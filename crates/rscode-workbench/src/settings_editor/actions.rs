//! Source: preferences/browser/settingsTree.ts (settingActions), settingsEditor2.ts,
//! and media/settingsEditor2.css (.setting-toolbar-container).
use super::{SettingsEditorAction, SettingsEditorRow, SettingsScopeTab};
use crate::vsc_ui::{VscPalette, action, vsc_context_menu_with_extra_trigger, vsc_dropdown_menu};
use cpui::{CursorIcon, Key, Rect, Response, Style, Ui};
use rscode_theme::VsCodeIconTheme;

const FILTERS: &[(&str, &str)] = &[
    ("Modified", "@modified"),
    ("Extension ID", "@ext:"),
    ("Language", "@lang:"),
    ("Unsupported", "@unsupported"),
];

pub(super) fn filter(ui: &mut Ui<'_>, button: &Response) -> Option<&'static str> {
    action::bind(
        ui,
        button,
        "settings.action.suggestFilters",
        "Filter Settings",
    );
    vsc_dropdown_menu(ui, button, |menu| {
        for (label, _) in FILTERS {
            menu.item(*label);
        }
    })
    .and_then(|index| FILTERS.get(index).map(|(_, token)| *token))
}

pub(super) fn toggle_filter(query: &mut String, token: &str) {
    let mut terms: Vec<_> = query.split_whitespace().collect();
    if let Some(index) = terms
        .iter()
        .position(|word| word.eq_ignore_ascii_case(token))
    {
        terms.remove(index);
    } else {
        terms.push(token);
    }
    *query = terms.join(" ");
}

// The gutter remains hittable when its gear is transparent. Absolute placement
// keeps the title, description, and input at the same coordinates during hover.
pub(super) fn hovered(ui: &mut Ui<'_>) -> bool {
    let pointer = ui.pointer();
    ui.local_mut(
        "settings-row",
        || Rect::new(0., 0., 0., 0.),
        |r| {
            pointer
                .is_some_and(|(x, y)| x >= r.x - 22.0 && x < r.x + r.w && y >= r.y && y < r.y + r.h)
        },
    )
}
pub(super) fn gear(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    fonts: crate::WorkbenchFontKinds,
    visible: bool,
) -> Response {
    let pal = VscPalette::current();
    let (_, resp) = ui
        .container(
            Style::row()
                .absolute()
                .left(-22)
                .top(8)
                .size(22, 22)
                .center()
                .rounded(4),
        )
        .hover(|s| s.bg(pal.toolbar_hover_bg))
        .children_with_response(|ui| {
            if visible {
                crate::render_codicon(ui, icons, fonts, "gear", "⚙", 16.0, pal.icon_fg);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    crate::vsc_ui::VscHoverTooltip::show_attached(
        ui,
        &resp,
        "More Actions...",
        Some("⇧F9"),
        cpui::Side::Bottom,
    );
    resp
}

#[allow(clippy::too_many_arguments)]
pub(super) fn menu(
    ui: &mut Ui<'_>,
    row: &SettingsEditorRow,
    bounds: &Response,
    gear: &Response,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    saved: Option<&serde_json::Value>,
) -> SettingsEditorAction {
    ui.local_mut("settings-row", || bounds.rect(), |r| *r = bounds.rect());
    let mut default = None;
    let show = (row.highlighted || bounds.hovered()) && ui.input().shift && ui.take_key(Key::F9);
    let mut reset = None;
    let mut copy_id = None;
    let mut copy_json = None;
    let mut copy_url = None;
    let mut build = |menu: &mut crate::vsc_ui::floating_menu::VscMenuBuilder| {
        default = rscode_workspace::SETTING_DESCRIPTORS
            .iter()
            .find(|d| d.key == row.key)
            .map(|d| d.default_json);
        reset = Some(
            menu.item("Reset Setting")
                .disabled(!row.is_interactive() || !row.modified_in_active_scope)
                .id(),
        );
        menu.separator();
        copy_id = Some(menu.item("Copy Setting ID").id());
        copy_json = Some(
            menu.item("Copy Setting as JSON")
                .disabled(saved.is_none() && default.is_none())
                .id(),
        );
        copy_url = Some(menu.item("Copy Setting as URL").id());
    };
    let chosen = vsc_dropdown_menu(ui, gear, &mut build).or_else(|| {
        vsc_context_menu_with_extra_trigger(ui, gear, show || bounds.secondary_clicked(), build)
    });
    if chosen.is_none() {
        return SettingsEditorAction::None;
    }
    if chosen == reset && row.is_interactive() && row.modified_in_active_scope {
        return SettingsEditorAction::ResetSetting {
            scope,
            lang: lang.map(str::to_owned),
            key: row.key.clone(),
        };
    } else if chosen == copy_id {
        ui.copy_text(&row.key);
    } else if chosen == copy_json {
        let raw = saved.map_or_else(
            || default.unwrap_or_default().to_owned(),
            ToString::to_string,
        );
        ui.copy_text(format!(
            "{}: {raw}",
            serde_json::Value::String(row.key.clone())
        ));
    } else if chosen == copy_url {
        ui.copy_text(format!("vscode://settings/{}", row.key));
    }
    SettingsEditorAction::None
}

#[test]
fn toggling_filter_keeps_search_terms() {
    let mut text = "editor font".to_owned();
    toggle_filter(&mut text, "@modified");
    assert!(super::ParsedSearchFilter::parse(&text).modified_only);
    toggle_filter(&mut text, "@modified");
    assert_eq!(text, "editor font");
}
