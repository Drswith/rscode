//! Use the public offline extension loader for Code - OSS themes missing from the built-ins.

use super::{Path, Result, Value, WorkbenchApp, json};
use rscode_theme::IconThemeProvider;
use rscode_vsix::ExtensionRegistry;

pub(super) fn mount(app: &mut WorkbenchApp, dir: &Path) -> Result<()> {
    if dir.join("port.menus-0.0.1").is_dir() {
        let menus = ExtensionRegistry::new(dir)
            .list_installed()?
            .into_iter()
            .find(|pkg| {
                pkg.id.publisher == "port"
                    && pkg.id.name == "menus"
                    && !pkg.has_ignored_js_entrypoint
            })
            .ok_or("missing offline menu contributions")?;
        app.mount_and_hot_reload_package(menus);
    }
    for (folder, id) in [
        ("port.product-icons-0.0.1", "fixture-icons"),
        ("miguelsolorio.fluent-icons-0.0.19", "fluent-icons"),
    ] {
        if !dir.join(folder).is_dir() {
            continue;
        }
        let pkg = ExtensionRegistry::new(dir)
            .list_installed()?
            .into_iter()
            .find(|pkg| {
                !pkg.has_ignored_js_entrypoint
                    && pkg
                        .contributes
                        .product_icon_themes
                        .iter()
                        .any(|t| t.id == id)
            })
            .ok_or("missing offline product icon contribution")?;
        app.mount_and_hot_reload_package(pkg);
    }
    let requested = app.resolved_settings().workbench_color_theme();
    if app.theme_registry().get(&requested).is_some() {
        return Ok(());
    }
    for mut pkg in ExtensionRegistry::new(dir).list_installed_for_locale("en")? {
        if pkg.has_ignored_js_entrypoint
            || pkg.id.publisher != "vscode"
            || !pkg.id.name.starts_with("theme-")
        {
            continue;
        }
        // The loader activates the first contributed theme and icon set on install.
        pkg.contributes
            .themes
            .retain(|t| t.id.as_deref() == Some(&requested));
        if !pkg.contributes.themes.is_empty() {
            pkg.contributes.icon_themes.clear();
            app.mount_and_hot_reload_package(pkg);
            break;
        }
    }
    Ok(())
}

pub(super) fn record(app: &WorkbenchApp, data: &mut Value) {
    let requested = app.resolved_settings().workbench_color_theme();
    let active = app.active_theme();
    // High contrast has distinct VS Code setting IDs and localized display labels.
    let contributed = app
        .extensions
        .installed
        .iter()
        .flat_map(|record| &record.pkg.contributes.themes)
        .find(|t| t.id.as_deref() == Some(&requested));
    let label = contributed.map_or(requested.as_str(), |t| &t.label);
    if app
        .extensions
        .installed
        .iter()
        .any(|ext| !ext.pkg.contributes.product_icon_themes.is_empty())
    {
        data["searchIcon"] = json!(app.icon_theme().codicon_char("search").map(u32::from));
    }
    data["theme"] = json!(active.id);
    data["themeLabel"] = json!(active.label);
    data["requestedTheme"] = json!(requested);
    data["themeApplied"] = json!(
        app.theme_registry()
            .get(label)
            .is_some_and(|t| t.id == active.id)
    );
}
