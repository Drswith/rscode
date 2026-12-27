//! Setting row and scalar input rendering helpers extracted from `settings_editor/render.rs`.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css`.

use std::fmt::Write as _;

use cpui::{Key, Style, Ui};
use rscode_workspace::SettingSupportTier;
use serde_json::{Map, Value};

use crate::settings_editor::{
    RowWidgetState, SettingsEditorAction, SettingsEditorRow, SettingsScopeTab,
};
use crate::vsc_ui::{VscButton, VscButtonKind, VscTextInput};
use crate::transparent;

#[derive(Clone, Copy)]
pub(super) struct ScopeRawMaps<'a> {
    pub(super) user: &'a Map<String, Value>,
    pub(super) workspace: &'a Map<String, Value>,
    pub(super) folder: &'a Map<String, Value>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_setting_row(
    ui: &mut Ui<'_>,
    row: &mut SettingsEditorRow,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    raw_maps: ScopeRawMaps<'_>,
    nls: &rscode_workspace::nls::NlsCatalog,
    fg: cpui::Color,
    muted: cpui::Color,
    accent: cpui::Color,
    warn_fg: cpui::Color,
    err_fg: cpui::Color,
    any_input_focused: &mut bool,
) -> SettingsEditorAction {
    let mut action = SettingsEditorAction::None;
    let is_muted = row.tier != SettingSupportTier::WiredAndTested
        || row.blocked_application_scope
        || row.blocked_folder_scope;
    let pal = crate::vsc_ui::VscPalette::current();
    let bar_color = if row.modified_in_active_scope {
        pal.settings_modified
    } else {
        transparent()
    };
    let card_bg = if row.highlighted {
        accent.alpha(0.10)
    } else {
        transparent()
    };

    // settingsEditorColorRegistry.ts derives hover and focus fills from list.hoverBackground.
    let hover = pal.hover_bg;
    // A select's list takes focus in an overlay outside the setting row.
    let hover_opacity = if matches!(row.widget, RowWidgetState::Enum { .. })
        && crate::vsc_ui::select::dropdown_open() { 0.6 } else { 0.3 };
    ui.container(Style::column().w_fill().pt(12).pb(if matches!(row.widget, RowWidgetState::Bool(_)) { 26 } else { 18 }).bg(card_bg)
        .rounded(if pal.modern_ui { crate::vsc_ui::CORNER_RADIUS_MEDIUM } else { 0.0 }))
        .hover(|s| s.bg(hover.alpha(hover.a * hover_opacity)))
        .focus_within(|s| s.bg(hover.alpha(hover.a * 0.6)))
        .children(|ui| {
            ui.container(Style::row().w_fill()).children(|ui| {
                // VS Code vertical `2px` left modified indicator bar.
                ui.container(Style::column().absolute().left(5).top(3).bottom(0).w(2).bg(bar_color))
                    .children(|_| {});

                ui.container(Style::column().fill().px(14))
                    .children(|ui| {
                        let cat_label = if nls.is_empty() && row.category == "Text Editor" {
                            "Editor"
                        } else { localized_settings_category(row.category.as_str(), nls) };
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(20)
                                .mb(2)
                                .gap(8)
                                .items_center()
                                .justify_between(),
                        )
                        .children(|ui| {
                            ui.container(Style::row().fill().gap(6).items_center())
                                .children(|ui| {
                                    ui.container(Style::row().items_center()).children(|ui| {
                                        if let Some(lang_id) = lang {
                                            ui.text("[").text_size(13).text_color(muted);
                                            ui.text(lang_id).text_size(13).text_color(muted);
                                            ui.text("] ").text_size(13).text_color(muted);
                                        }
                                        if row.key == "editor.minimap.enabled" {
                                            ui.text("Editor › Minimap: ").text_size(13).font_semibold().text_color(fg.alpha(0.9));
                                            ui.text("Enabled")
                                                .text_size(13)
                                                .font_semibold()
                                                .truncate()
                                                .text_color(if is_muted { muted } else { pal.settings_header_fg });
                                        } else {
                                            ui.text(cat_label).text_size(13).font_semibold().text_color(fg.alpha(0.9));
                                            ui.text(": ").text_size(13).font_semibold().text_color(fg.alpha(0.9));
                                            ui.text(row.title.as_str())
                                                .text_size(13)
                                                .font_semibold()
                                                .truncate()
                                                .text_color(if is_muted { muted } else { pal.settings_header_fg });
                                        }
                                    });
                                    if let Some(badge) = row.unsupported_badge() {
                                        crate::vsc_ui::VscBadge::new(badge).warning().show(ui);
                                    }
                                });
                            // Per `Code - OSS 1.151.1` `settingsEditor2.css`, `Reset Setting` lives
                            // inside the hover gear menu rather than permanently visible at rest.
                        });

                        // `settingsWidgets.css`: boolean settings place the `18x18` checkbox directly
                        // inline beside the description string (no redundant `"Enabled"` label).
                        if matches!(row.widget, RowWidgetState::Bool(_))
                            && !row.blocked_application_scope
                            && !row.blocked_folder_scope
                            && row.tier == SettingSupportTier::WiredAndTested
                        {
                            // files.contribution.ts:426 and editorOptions.ts:2201.
                            let description = if nls.is_empty() && row.key == "editor.formatOnSave" {
                                "Format a file on save. A formatter must be available and the editor must not be shutting down. When Files: Auto Save is set to afterDelay, the file will only be formatted when saved explicitly."
                            } else { row.description.as_str() };
                            if let RowWidgetState::Bool(ref mut val) = row.widget
                                && crate::vsc_ui::VscCheckbox::show(
                                    ui,
                                    val,
                                    description,
                                )
                            {
                                action = SettingsEditorAction::SetValue {
                                    scope,
                                    lang: lang.map(ToOwned::to_owned),
                                    key: row.key.clone(),
                                    value: Value::Bool(*val),
                                };
                            }
                            return;
                        }

                        ui.container(Style::column().w_fill().min_h(20).justify_center())
                            .children(|ui| {
                                // files.contribution.ts:293 and settingsEditor2.css:519–525.
                                if nls.is_empty() && row.key == "files.autoSave" {
                                    ui.row().children(|ui| {
                                        // style.css uses -apple-system. NSFont 13pt advances, in em units of 1/2048.
                                        for (text, color, advance) in [
                                            ("Controls ", fg, 8633),
                                            ("auto save", pal.text_link_fg, 9134),
                                            (" of editors that have unsaved changes.", fg, 36838),
                                        ] {
                                            let natural = ui.font_system().measure(cpui::Font::ui(13.0), text);
                                            let spacing = if cfg!(target_os = "macos") {
                                                (advance as f32 * 13.0 / 2048.0 - natural) / (text.len() - 1) as f32
                                            } else { 0.0 };
                                            ui.text(text).text_size(13).letter_spacing(spacing)
                                                .line_height(13.0 * 1.4).text_color(color.alpha(0.9));
                                        }
                                    });
                                } else {
                                    let text = if nls.is_empty() && row.key == "editor.fontSize" {
                                        "Controls the font size in pixels."
                                    } else { row.description.as_str() };
                                    ui.text(text).text_size(13).line_height(13.0 * 1.4).text_color(fg.alpha(0.9));
                                }
                            });

                        if row.blocked_application_scope {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .mt(4)
                                    .px(10)
                                    .py(6)
                                    .gap(8)
                                    .items_center()
                                    .bg(warn_fg.alpha(0.12))
                                    .border(1, warn_fg.alpha(0.35))
                                    .rounded(4),
                            )
                            .children(|ui| {
                                ui.text("Application-scoped setting — ignored in Workspace for security.")
                                    .text_size(11)
                                    .text_color(warn_fg);
                                if VscButton::show(
                                    ui,
                                    "Open in User Settings",
                                    VscButtonKind::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    action =
                                        SettingsEditorAction::OpenInUserSettings(row.key.clone());
                                }
                            });
                            return;
                        }

                        if row.blocked_folder_scope {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .mt(4)
                                    .px(10)
                                    .py(6)
                                    .gap(8)
                                    .items_center()
                                    .bg(warn_fg.alpha(0.12))
                                    .border(1, warn_fg.alpha(0.35))
                                    .rounded(4),
                            )
                            .children(|ui| {
                                ui.text("Not supported in Folder scope")
                                    .text_size(11)
                                    .text_color(warn_fg);
                            });
                            return;
                        }

                        if row.tier != SettingSupportTier::WiredAndTested {
                            return;
                        }

                        ui.container(Style::column().w_fill().mt(9.0))
                            .children(|ui| {
                                let widget_act = match &mut row.widget {
                                    RowWidgetState::Int { .. }
                                    | RowWidgetState::Float { .. }
                                    | RowWidgetState::String { .. } => render_scalar_input_widget(
                                        ui,
                                        &row.key,
                                        &mut row.widget,
                                        raw_maps,
                                        scope,
                                        lang,
                                        err_fg,
                                        any_input_focused,
                                    ),
                                    _ => super::widgets::render_interactive_widget(
                                        ui,
                                        &row.key,
                                        &mut row.widget,
                                        scope,
                                        lang,
                                        muted,
                                        err_fg,
                                        any_input_focused,
                                    ),
                                };
                                if widget_act != SettingsEditorAction::None {
                                    action = widget_act;
                                }
                            });
                    });
            });
        });

    action
}

/// Renders scalar text/number widgets with dirty-only `[Apply]` button and `Enter`-to-commit.
#[allow(clippy::too_many_arguments)]
fn render_scalar_input_widget(
    ui: &mut Ui<'_>,
    key: &str,
    widget: &mut RowWidgetState,
    raw_maps: ScopeRawMaps<'_>,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    err_fg: cpui::Color,
    any_input_focused: &mut bool,
) -> SettingsEditorAction {
    let saved = lookup_saved_value(raw_maps, scope, lang, key);
    let default_json = rscode_workspace::find_descriptor(key).map(|d| d.default_json);
    match widget {
        RowWidgetState::Int {
            draft,
            min,
            max,
            error,
        } => {
            let saved_int = saved
                .and_then(Value::as_i64)
                .or_else(|| default_json.and_then(|s| s.trim().parse::<i64>().ok()))
                .unwrap_or(0);
            let mut buf = StackBuf::<32>::new();
            let _ = write!(buf, "{saved_int}");
            let is_dirty = draft.as_str() != buf.as_str();
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 200.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty
                        && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if !commit {
                return SettingsEditorAction::None;
            }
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
        }
        RowWidgetState::Float {
            draft,
            min,
            max,
            error,
        } => {
            let saved_float = saved
                .and_then(Value::as_f64)
                .or_else(|| default_json.and_then(|s| s.trim().parse::<f64>().ok()))
                .unwrap_or(0.0);
            let mut buf = StackBuf::<64>::new();
            if saved_float.fract() == 0.0 {
                let _ = write!(buf, "{saved_float:.0}");
            } else {
                let _ = write!(buf, "{saved_float}");
            }
            let is_dirty = draft.as_str() != buf.as_str();
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 200.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty
                        && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if !commit {
                return SettingsEditorAction::None;
            }
            match parse_validated_float(draft, *min, *max) {
                Ok(n) => match serde_json::Number::from_f64(n) {
                    Some(num) => {
                        *error = None;
                        SettingsEditorAction::SetValue {
                            scope,
                            lang: lang.map(ToOwned::to_owned),
                            key: key.to_owned(),
                            value: Value::Number(num),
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
        }
        RowWidgetState::String { draft } => {
            let is_dirty = if let Some(s) = saved.and_then(Value::as_str) {
                draft.as_str() != s
            } else if let Some(raw) = default_json {
                let trimmed = raw.trim();
                if let Some(inner) = trimmed.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                    if inner.contains('\\') {
                        serde_json::from_str::<String>(trimmed)
                            .is_ok_and(|unesc| draft.as_str() != unesc.as_str())
                    } else {
                        draft.as_str() != inner
                    }
                } else {
                    !draft.is_empty()
                }
            } else {
                !draft.is_empty()
            };
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 320.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty
                        && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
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
        _ => SettingsEditorAction::None,
    }
}

fn lookup_saved_value<'a>(
    raw_maps: ScopeRawMaps<'a>,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    key: &str,
) -> Option<&'a Value> {
    let lookup_in = |map: &'a Map<String, Value>| -> Option<&'a Value> {
        if let Some(l) = lang {
            let mut sec = StackBuf::<64>::new();
            let _ = write!(sec, "[{l}]");
            if let Some(v) = map
                .get(sec.as_str())
                .and_then(Value::as_object)
                .and_then(|o| o.get(key))
            {
                return Some(v);
            }
        }
        map.get(key)
    };
    match scope {
        SettingsScopeTab::Folder => lookup_in(raw_maps.folder)
            .or_else(|| lookup_in(raw_maps.workspace))
            .or_else(|| lookup_in(raw_maps.user)),
        SettingsScopeTab::Workspace => {
            lookup_in(raw_maps.workspace).or_else(|| lookup_in(raw_maps.user))
        }
        SettingsScopeTab::User => lookup_in(raw_maps.user),
    }
}

struct StackBuf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> std::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let src = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let n = src.len().min(avail);
        self.bytes[self.len..self.len + n].copy_from_slice(&src[..n]);
        self.len += n;
        Ok(())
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

pub(super) fn localized_settings_category<'a>(
    cat: &'a str,
    nls: &'a rscode_workspace::nls::NlsCatalog,
) -> &'a str {
    use crate::nls::keys as nk;
    if nls.is_empty() {
        return cat;
    }
    match cat {
        "Commonly Used" => nls.lookup_plain(nk::SETTINGS_COMMONLY_USED),
        "Text Editor" => nls.lookup_plain(nk::SETTINGS_TEXT_EDITOR),
        "Workbench" => nls.lookup_plain(nk::SETTINGS_WORKBENCH),
        "Window" => nls.lookup_plain(nk::SETTINGS_WINDOW),
        "Features" => nls.lookup_plain(nk::SETTINGS_FEATURES),
        "Application" => nls.lookup_plain(nk::SETTINGS_APPLICATION),
        "Security" => nls.lookup_plain(nk::SETTINGS_SECURITY),
        "Extensions" => nls.lookup_plain(nk::SETTINGS_EXTENSIONS),
        _ => cat,
    }
}

pub(super) fn stable_key_hash(key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
