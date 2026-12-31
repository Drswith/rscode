use rscode_theme::{SvgIconCache, ThemeLoader, VsCodeIconTheme};
use rscode_vsix::{ExtensionId, InstalledVsixPackage};
use rscode_workbench::{
    WorkbenchApp,
    extensions::hot_reload::{HotReloadState, LoadedIconTheme},
};

pub fn mount(app: &mut WorkbenchApp) {
    install(app, None);
}

pub fn install(
    app: &mut WorkbenchApp,
    svg: Option<(VsCodeIconTheme, u32, rscode_theme::RgbaBitmap)>,
) {
    let pkg = InstalledVsixPackage {
        id: ExtensionId::new("fixture", "night"),
        version: "1.0.0".into(),
        display_name: "Night".into(),
        install_dir: Default::default(),
        has_ignored_js_entrypoint: false,
        contributes: Default::default(),
    };
    let mut assets = HotReloadState::load_package_assets(&pkg, &mut SvgIconCache::new());
    assets.themes.push(
        ThemeLoader::load_from_jsonc(
            "fixture.night.blue",
            r##"{
        // Legacy extension with no Modern UI contributions.
        "name":"Night Blue", "type":"dark", "colors":{
            "editor.background":"#1a1b26", "editor.foreground":"#c0caf5",
            "sideBar.background":"#16161e", "activityBar.background":"#15161e",
            "panel.background":"#191a24", "titleBar.activeBackground":"#16161e",
            "statusBar.background":"#24283b", "tab.activeBackground":"#1a1b26",
            "tab.inactiveBackground":"#16161e", "list.activeSelectionBackground":"#33467c",
            "focusBorder":"#7aa2f7", "list.hoverBackground":"#292e4280",
            "list.inactiveSelectionBackground":"#414868",
        }
    }"##,
        )
        .unwrap(),
    );
    // rscode-theme embeds Codicons and loads file icon themes only. Contributed
    // fontCharacter uses bundled Seti, with no custom WebFont or product icon theme.
    let icons = |dark| {
        VsCodeIconTheme::from_icon_theme_jsonc(
            r##"{
        "iconDefinitions":{"rust":{"fontCharacter":"\\e001","fontColor":"#ff9966"}},
        "file":"rust", "fileExtensions":{"rs":"rust"}
    }"##,
            None,
            dark,
            None,
        )
        .unwrap()
    };
    let (dark, bitmap_keys) = if let Some((theme, key, bitmap)) = svg {
        assets.pre_rasterized.push((key, bitmap));
        (theme, vec![key])
    } else {
        (icons(true), vec![])
    };
    assets.icon_themes.push(LoadedIconTheme {
        id: "night-files".into(),
        label: "Night Files".into(),
        dark,
        light: icons(false),
        bitmap_keys,
    });
    app.mount_preloaded_package(pkg, assets, false);
    assert_eq!(app.active_theme_id, "fixture.night.blue");
}
