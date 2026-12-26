//! Interactive `Tier A` widget renderers and numeric validators for `Settings Editor` (`DRS-315`).

use cpui::{Style, Ui};
use serde_json::Value;

use super::{RowWidgetState, SettingsEditorAction, SettingsScopeTab};
use crate::vsc_ui::{
    VscButton, VscButtonKind, VscCheckbox, VscSelect, VscSelectMeta, VscTextInput,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_interactive_widget(
    ui: &mut Ui<'_>,
    key: &str,
    widget: &mut RowWidgetState,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    muted: cpui::Color,
    err_fg: cpui::Color,
    any_input_focused: &mut bool,
) -> SettingsEditorAction {
    match widget {
        RowWidgetState::Bool(val) => {
            if VscCheckbox::show(ui, val, "") {
                SettingsEditorAction::SetValue {
                    scope,
                    lang: lang.map(ToOwned::to_owned),
                    key: key.to_owned(),
                    value: Value::Bool(*val),
                }
            } else {
                SettingsEditorAction::None
            }
        }
        RowWidgetState::Enum { selected, options } => {
            let mut act = SettingsEditorAction::None;
            // `settingsWidgets.css:235` + `selectBoxCustom.css`: `320px`, `"default"` tag & description.
            let desc = if key == "files.autoSave" {
                Some("An editor with changes is automatically saved after the configured \"Files: Auto Save Delay\".")
            } else {
                None
            };
            let meta = VscSelectMeta {
                default_index: if key == "files.autoSave" { Some(0) } else { None },
                description: desc,
            };
            if VscSelect::show_detailed(ui, selected, options.as_slice(), 320.0, meta)
                && let Some(&(_, opt_val)) = options.get(*selected)
            {
                act = SettingsEditorAction::SetValue {
                    scope,
                    lang: lang.map(ToOwned::to_owned),
                    key: key.to_owned(),
                    value: Value::String(opt_val.to_owned()),
                };
            }
            act
        }
        RowWidgetState::Int {
            draft,
            min,
            max,
            error,
        } => {
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 140.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted()
                        || VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if commit {
                match parse_validated_int(draft, *min, *max) {
                    Ok(n) => {
                        *error = None;
                        SettingsEditorAction::SetValue {
                            scope,
                            lang: lang.map(ToOwned::to_owned),
                            key: key.to_owned(),
                            value: Value::Number(n.into()),
                        }
                    }
                    Err(msg) => {
                        *error = Some(msg);
                        SettingsEditorAction::None
                    }
                }
            } else {
                SettingsEditorAction::None
            }
        }
        RowWidgetState::Float {
            draft,
            min,
            max,
            error,
        } => {
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 140.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted()
                        || VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if commit {
                match parse_validated_float(draft, *min, *max) {
                    Ok(n) => match serde_json::Number::from_f64(n) {
                        Some(json_num) => {
                            *error = None;
                            SettingsEditorAction::SetValue {
                                scope,
                                lang: lang.map(ToOwned::to_owned),
                                key: key.to_owned(),
                                value: Value::Number(json_num),
                            }
                        }
                        None => {
                            *error = Some("Number must be finite".to_owned());
                            SettingsEditorAction::None
                        }
                    },
                    Err(msg) => {
                        *error = Some(msg);
                        SettingsEditorAction::None
                    }
                }
            } else {
                SettingsEditorAction::None
            }
        }
        RowWidgetState::String { draft } => {
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 320.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted()
                        || VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if commit {
                SettingsEditorAction::SetValue {
                    scope,
                    lang: lang.map(ToOwned::to_owned),
                    key: key.to_owned(),
                    value: Value::String(draft.clone()),
                }
            } else {
                SettingsEditorAction::None
            }
        }
        RowWidgetState::StringArray { items, add_draft } => {
            let mut remove_idx = None;
            ui.container(Style::row().gap(4).items_center())
                .children(|ui| {
                    for (idx, item) in items.iter().enumerate() {
                        if crate::vsc_ui::VscBadge::new(item.as_str())
                            .closable()
                            .show(ui)
                        {
                            remove_idx = Some(idx);
                        }
                    }
                });
            let mut add_item = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, add_draft, "Add item...", 200.0, false)
                        .response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted()
                        || VscButton::show(ui, "Add", VscButtonKind::Secondary, true).clicked()
                    {
                        add_item = true;
                    }
                });
            if let Some(idx) = remove_idx {
                items.remove(idx);
                return SettingsEditorAction::SetValue {
                    scope,
                    lang: lang.map(ToOwned::to_owned),
                    key: key.to_owned(),
                    value: Value::Array(items.iter().cloned().map(Value::String).collect()),
                };
            }
            if add_item {
                let trimmed = add_draft.trim();
                if !trimmed.is_empty() {
                    items.push(trimmed.to_owned());
                    add_draft.clear();
                    return SettingsEditorAction::SetValue {
                        scope,
                        lang: lang.map(ToOwned::to_owned),
                        key: key.to_owned(),
                        value: Value::Array(items.iter().cloned().map(Value::String).collect()),
                    };
                }
            }
            SettingsEditorAction::None
        }
        RowWidgetState::Object { preview } => {
            let mut open_json = false;
            ui.container(Style::row().gap(8).items_center())
                .children(|ui| {
                    ui.text(preview.as_str())
                        .text_size(11)
                        .truncate()
                        .text_color(muted);
                    if VscButton::show(
                        ui,
                        "Edit in settings.json",
                        VscButtonKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        open_json = true;
                    }
                });
            if open_json {
                SettingsEditorAction::OpenSettingsJson(scope)
            } else {
                SettingsEditorAction::None
            }
        }
        RowWidgetState::ReadOnly => SettingsEditorAction::None,
    }
}

fn parse_validated_int(raw: &str, min: Option<i64>, max: Option<i64>) -> Result<i64, String> {
    let val = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| "Enter a valid integer".to_owned())?;
    if let Some(lo) = min
        && val < lo
    {
        return Err(format!("Value must be >= {lo}"));
    }
    if let Some(hi) = max
        && val > hi
    {
        return Err(format!("Value must be <= {hi}"));
    }
    Ok(val)
}

fn parse_validated_float(raw: &str, min: Option<f64>, max: Option<f64>) -> Result<f64, String> {
    let val = raw
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a valid number".to_owned())?;
    if !val.is_finite() {
        return Err("Number must be finite".to_owned());
    }
    if let Some(lo) = min
        && val < lo
    {
        return Err(format!("Value must be >= {lo}"));
    }
    if let Some(hi) = max
        && val > hi
    {
        return Err(format!("Value must be <= {hi}"));
    }
    Ok(val)
}
