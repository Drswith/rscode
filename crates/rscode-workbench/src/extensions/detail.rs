//! Main-editor `Extension: <DisplayName>` detail tab (`TabKind::ExtensionDetail`) with
//! off-thread pure-CPU Markdown README/Changelog parsing (`DRS-322`, `ADR-0004` Decision G).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use cpui::{CursorIcon, Style, Ui, Waker};
use rscode_syntax::SyntaxEngine;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_vsix::{ExtensionId, VsixContributes};

use crate::preview::markdown::{
    CachedMarkdownDoc, PreviewImageEntry, parse_markdown_document, render_markdown_preview,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

use super::ExtensionsAction;

/// Sub-tabs inside the main-editor `Extension: <DisplayName>` detail view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtensionDetailSubTab {
    /// README / overview rendered via off-thread pure-CPU Markdown blocks.
    #[default]
    Details,
    /// Themes, icon themes, grammars, languages, snippets, commands, menus, keybindings.
    FeatureContributions,
    /// CHANGELOG rendered via off-thread pure-CPU Markdown blocks.
    Changelog,
}

/// Background worker message delivering parsed README / Changelog Markdown documents.
pub struct ExtensionDocLoaded {
    /// Detail tab identifier matching `TabKind::ExtensionDetail { detail_id }`.
    pub detail_id: u64,
    /// Parsed `README.md` document.
    pub readme: CachedMarkdownDoc,
    /// Parsed `CHANGELOG.md` document.
    pub changelog: CachedMarkdownDoc,
}

/// State backing one open `TabKind::ExtensionDetail { detail_id }` editor tab.
#[derive(Clone, Debug)]
pub struct ExtensionDetailState {
    /// Unique identifier matching `TabKind::ExtensionDetail { detail_id }`.
    pub detail_id: u64,
    /// Extension `<publisher>.<name>` identifier.
    pub id: ExtensionId,
    /// Display title shown in header & tab title.
    pub display_name: String,
    /// Semantic version string.
    pub version: String,
    /// Short description.
    pub description: String,
    /// Whether this extension is currently installed locally.
    pub installed: bool,
    /// Whether this extension is currently disabled.
    pub disabled: bool,
    /// Whether a JS entrypoint (`main`/`browser`) was intentionally ignored.
    pub has_ignored_js_entrypoint: bool,
    /// Active detail sub-tab.
    pub sub_tab: ExtensionDetailSubTab,
    /// Contributed color theme IDs (for `Use Theme` button).
    pub theme_ids: Vec<String>,
    /// Declarative contribution metadata from `package.json`.
    pub contributes: VsixContributes,
    /// Parsed README document (populated off-thread).
    pub readme_doc: Option<CachedMarkdownDoc>,
    /// Parsed Changelog document (populated off-thread).
    pub changelog_doc: Option<CachedMarkdownDoc>,
    /// `true` while the background Markdown parser is still running.
    pub loading_docs: bool,
}

/// Launches a background `std::thread` to read optional `README.md` / `CHANGELOG.md` files
/// from `install_dir/extension/` and parse both via `SyntaxEngine` + `parse_markdown_document`.
///
/// Guarantees zero disk I/O and zero Markdown parsing inside `App::ui()`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_extension_doc_loader(
    detail_id: u64,
    display_name: String,
    id: ExtensionId,
    version: String,
    description: String,
    install_dir: Option<PathBuf>,
    tx: mpsc::Sender<ExtensionDocLoaded>,
    shared_waker: Arc<Mutex<Option<Waker>>>,
) {
    let _ = thread::Builder::new()
        .name("rscode-ext-doc".to_owned())
        .spawn(move || {
            let readme_raw = install_dir
                .as_deref()
                .and_then(|d| read_first_existing(&d.join("extension"), &["README.md", "readme.md"]))
                .unwrap_or_else(|| {
                    let desc = if description.trim().is_empty() {
                        "Declarative extension hosted on open-vsx.org (pure-CPU, zero JS)."
                    } else {
                        description.as_str()
                    };
                    format!(
                        "# {display_name}\n\n**Identifier:** `{id}`  \n**Version:** `v{version}`\n\n{desc}\n\n## Runtime Safety\n\n- Pure-CPU declarative loading (zero Node/Bun, zero WebView)\n- Registry source: `open-vsx.org` or offline `.vsix`\n"
                    )
                });
            let changelog_raw = install_dir
                .as_deref()
                .and_then(|d| {
                    read_first_existing(&d.join("extension"), &["CHANGELOG.md", "changelog.md"])
                })
                .unwrap_or_else(|| {
                    format!(
                        "# Changelog\n\n## v{version}\n\n- Current version registered in rscode.\n"
                    )
                });

            let mut syntax = SyntaxEngine::new();
            let base_dir = install_dir.map(|d| d.join("extension"));
            let readme = parse_markdown_document(
                &readme_raw,
                1,
                base_dir.as_deref(),
                base_dir.as_deref(),
                &mut syntax,
            );
            let changelog = parse_markdown_document(
                &changelog_raw,
                1,
                base_dir.as_deref(),
                base_dir.as_deref(),
                &mut syntax,
            );

            let _ = tx.send(ExtensionDocLoaded {
                detail_id,
                readme,
                changelog,
            });
            if let Ok(guard) = shared_waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
}

fn read_first_existing(dir: &Path, candidates: &[&str]) -> Option<String> {
    for name in candidates {
        let p = dir.join(name);
        if let Ok(text) = fs::read_to_string(&p) {
            return Some(text);
        }
    }
    None
}

/// Renders the pure-CPU `Extension: <DisplayName>` main-editor tab.
#[allow(clippy::too_many_arguments)]
pub fn render_extension_detail_tab(
    ui: &mut Ui<'_>,
    detail: &mut ExtensionDetailState,
    empty_images: &HashMap<PathBuf, PreviewImageEntry>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ExtensionsAction {
    let bg = to_cpui_color(theme.colors.editor_bg);
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let accent = to_cpui_color(theme.colors.focus_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let btn_fg = to_cpui_color(theme.colors.button.foreground);
    let badge_bg = to_cpui_color(theme.colors.editor_warning_fg.with_alpha(36));
    let badge_fg = to_cpui_color(theme.colors.editor_warning_fg);

    let mut action = ExtensionsAction::None;

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // Header block: icon + title/version/publisher + action buttons.
            ui.container(
                Style::row()
                    .w_fill()
                    .px(24)
                    .py(18)
                    .gap(16)
                    .items_center(),
            )
            .children(|ui| {
                ui.container(
                    Style::row()
                        .size(64, 64)
                        .rounded(12)
                        .bg(accent.alpha(0.18))
                        .border(1, accent.alpha(0.35))
                        .center(),
                )
                .children(|ui| {
                    render_codicon(ui, icons, font_kinds, "extensions", "X", 28.0, accent);
                });

                ui.container(Style::column().w_fill().gap(4))
                    .children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.text(detail.display_name.as_str())
                                .text_size(20)
                                .font_semibold()
                                .text_color(fg);
                            ui.container(
                                Style::row()
                                    .px(6)
                                    .h(18)
                                    .rounded(4)
                                    .bg(hover_bg)
                                    .center(),
                            )
                            .children(|ui| {
                                ui.text(format_args!("v{}", detail.version))
                                    .text_size(11)
                                    .text_color(muted);
                            });
                            if detail.has_ignored_js_entrypoint {
                                ui.container(
                                    Style::row()
                                        .px(6)
                                        .h(18)
                                        .rounded(4)
                                        .bg(badge_bg)
                                        .center(),
                                )
                                .children(|ui| {
                                    ui.text("JS ignored")
                                        .text_size(10)
                                        .text_color(badge_fg);
                                });
                            }
                        });

                        ui.text(detail.id.publisher.as_str())
                            .text_size(12)
                            .text_color(accent);

                        if !detail.description.is_empty() {
                            ui.text(detail.description.as_str())
                                .text_size(12)
                                .truncate()
                                .text_color(muted);
                        }

                        ui.row().pt(4).gap(6).items_center().children(|ui| {
                            if detail.installed {
                                let toggle_lbl = if detail.disabled { "Enable" } else { "Disable" };
                                if outline_btn(ui, toggle_lbl, fg, border, hover_bg) {
                                    action = ExtensionsAction::SetDisabled {
                                        id: detail.id.clone(),
                                        disabled: !detail.disabled,
                                    };
                                }
                                if outline_btn(ui, "Uninstall", fg, border, hover_bg) {
                                    action = ExtensionsAction::Uninstall(detail.id.clone());
                                }
                                if !detail.disabled
                                    && let Some(theme_id) = detail.theme_ids.first()
                                    && primary_btn(ui, "Use Theme", accent, btn_fg)
                                {
                                    action = ExtensionsAction::ApplyTheme(theme_id.clone());
                                }
                            } else if primary_btn(ui, "Install", accent, btn_fg) {
                                action = ExtensionsAction::InstallMarketplace {
                                    id: detail.id.clone(),
                                    version: detail.version.clone(),
                                };
                            }
                        });
                    });
            });

            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});

            // Sub-tab bar: Details | Feature Contributions | Changelog
            ui.container(
                Style::row()
                    .w_fill()
                    .h(34)
                    .px(24)
                    .gap(20)
                    .items_center(),
            )
            .children(|ui| {
                for (tab, label) in [
                    (ExtensionDetailSubTab::Details, "Details"),
                    (ExtensionDetailSubTab::FeatureContributions, "Feature Contributions"),
                    (ExtensionDetailSubTab::Changelog, "Changelog"),
                ] {
                    let active = detail.sub_tab == tab;
                    let (_, resp) = ui
                        .container(Style::column().h_fill().justify_between().items_center())
                        .children_with_response(|ui| {
                            ui.container(Style::row().h(2)).children(|_| {});
                            ui.text(label)
                                .text_size(12)
                                .font_medium()
                                .text_color(if active { fg } else { muted });
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(2)
                                    .bg(if active { accent } else { transparent() }),
                            )
                            .children(|_| {});
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        detail.sub_tab = tab;
                    }
                }
            });

            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});

            // Sub-tab content
            match detail.sub_tab {
                ExtensionDetailSubTab::Details => {
                    if let Some(doc) = &detail.readme_doc {
                        let _ = render_markdown_preview(ui, doc, empty_images, None, theme);
                    } else {
                        ui.container(Style::column().fill().p(24)).children(|ui| {
                            ui.text(if detail.loading_docs {
                                "Loading README..."
                            } else {
                                "No README provided."
                            })
                            .text_sm()
                            .text_color(muted);
                        });
                    }
                }
                ExtensionDetailSubTab::FeatureContributions => {
                    render_feature_contributions(ui, &detail.contributes, fg, muted, border);
                }
                ExtensionDetailSubTab::Changelog => {
                    if let Some(doc) = &detail.changelog_doc {
                        let _ = render_markdown_preview(ui, doc, empty_images, None, theme);
                    } else {
                        ui.container(Style::column().fill().p(24)).children(|ui| {
                            ui.text(if detail.loading_docs {
                                "Loading Changelog..."
                            } else {
                                "No Changelog provided."
                            })
                            .text_sm()
                            .text_color(muted);
                        });
                    }
                }
            }
        });

    action
}

fn render_feature_contributions(
    ui: &mut Ui<'_>,
    contributes: &VsixContributes,
    fg: cpui::Color,
    muted: cpui::Color,
    border: cpui::Color,
) {
    let menu_count = contributes.menus.editor_context.len()
        + contributes.menus.explorer_context.len()
        + contributes.menus.editor_title_context.len()
        + contributes.menus.scm_resource_state_context.len();
    let total = contributes.themes.len()
        + contributes.icon_themes.len()
        + contributes.grammars.len()
        + contributes.languages.len()
        + contributes.snippets.len()
        + contributes.commands.len()
        + menu_count
        + contributes.keybindings.len();

    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.container(Style::column().w_fill().px(24).py(16).gap(14))
            .children(|ui| {
                if total == 0 {
                    ui.text("No declarative feature contributions declared in package.json.")
                        .text_sm()
                        .text_color(muted);
                    return;
                }

                render_contrib_section(
                    ui,
                    "Color Themes",
                    contributes.themes.iter().map(|t| t.label.as_str()),
                    fg,
                    muted,
                    border,
                );
                render_contrib_section(
                    ui,
                    "Icon Themes",
                    contributes.icon_themes.iter().map(|t| t.label.as_str()),
                    fg,
                    muted,
                    border,
                );
                render_contrib_section(
                    ui,
                    "Grammars",
                    contributes.grammars.iter().map(|g| g.scope_name.as_str()),
                    fg,
                    muted,
                    border,
                );
                render_contrib_section(
                    ui,
                    "Languages",
                    contributes.languages.iter().map(|l| l.id.as_str()),
                    fg,
                    muted,
                    border,
                );
                render_contrib_section(
                    ui,
                    "Commands",
                    contributes.commands.iter().map(|c| c.title.as_str()),
                    fg,
                    muted,
                    border,
                );
                render_contrib_section(
                    ui,
                    "Keybindings",
                    contributes.keybindings.iter().map(|k| k.command.as_str()),
                    fg,
                    muted,
                    border,
                );
                if !contributes.snippets.is_empty() {
                    render_contrib_section(
                        ui,
                        "Snippets",
                        contributes.snippets.iter().map(|s| s.path.as_str()),
                        fg,
                        muted,
                        border,
                    );
                }
                if menu_count > 0 {
                    let labels = contributes
                        .menus
                        .editor_context
                        .iter()
                        .chain(contributes.menus.explorer_context.iter())
                        .chain(contributes.menus.editor_title_context.iter())
                        .chain(contributes.menus.scm_resource_state_context.iter())
                        .map(|m| m.command.as_str());
                    render_contrib_section(ui, "Menus", labels, fg, muted, border);
                }
            });
    });
}

fn render_contrib_section<'a>(
    ui: &mut Ui<'_>,
    heading: &str,
    items: impl Iterator<Item = &'a str>,
    fg: cpui::Color,
    muted: cpui::Color,
    border: cpui::Color,
) {
    let list: Vec<&str> = items.collect();
    if list.is_empty() {
        return;
    }
    ui.container(Style::column().w_fill().gap(4)).children(|ui| {
        ui.text(format_args!("{heading} ({})", list.len()))
            .text_size(12)
            .font_semibold()
            .text_color(fg);
        ui.container(
            Style::column()
                .w_fill()
                .rounded(4)
                .border(1, border)
                .overflow_hidden(),
        )
        .children(|ui| {
            for (idx, item) in list.iter().enumerate() {
                if idx > 0 {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
                ui.container(Style::row().w_fill().h(24).px(10).items_center())
                    .children(|ui| {
                        ui.text(*item).mono().text_size(11).truncate().text_color(muted);
                    });
            }
        });
    });
}

fn primary_btn(ui: &mut Ui<'_>, label: &str, bg: cpui::Color, fg: cpui::Color) -> bool {
    let (_, resp) = ui
        .container(Style::row().px(10).h(22).rounded(3).bg(bg).center())
        .children_with_response(|ui| {
            ui.text(label).text_size(11).font_medium().text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn outline_btn(
    ui: &mut Ui<'_>,
    label: &str,
    fg: cpui::Color,
    border: cpui::Color,
    hover_bg: cpui::Color,
) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .px(10)
                .h(22)
                .rounded(3)
                .border(1, border)
                .center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.text(label).text_size(11).text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}
