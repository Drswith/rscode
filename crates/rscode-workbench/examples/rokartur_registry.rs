//! Dump RSCode's live menu model and executable command registry for scripts/rokartur/registry.mjs.
#![forbid(unsafe_code)]

use cpui_test::{Harness, Setup};
use rscode_workbench::{MenubarItem, WorkbenchApp};
use rscode_workspace::{Platform, nls::NlsKey, settings::schema::SETTING_DESCRIPTORS};
use serde_json::{Value, json};
use std::{error::Error, path::PathBuf, time::Duration};

fn menu_item(item: &MenubarItem) -> Value {
    match item {
        MenubarItem::Separator => json!({"type":"separator"}),
        MenubarItem::Submenu {
            submenu_id,
            label,
            disabled,
            items,
        } => json!({"type":"submenu","id":submenu_id,"label":label,"enabled":!disabled,
                "submenu":items.iter().map(menu_item).collect::<Vec<_>>()}),
        MenubarItem::Action {
            label,
            action,
            command,
            shortcut,
            key_equivalent,
            checked,
            disabled,
            ..
        } => {
            json!({"type":"normal","id":command.map(|id|id.0),"label":label,"wire":action.to_wire_id(),
                "enabled":!disabled,"checked":checked,"shortcut":shortcut,
                "key":key_equivalent.as_ref().map(|k|json!({"key":k.key,"cmd":k.cmd,"ctrl":k.ctrl,"alt":k.alt,"shift":k.shift}))})
        }
    }
}

fn descriptor(key: NlsKey) -> Value {
    json!({"module":key.module,"key":key.key,"text":key.default_en})
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected isolated fixture")?,
    );
    let ws = root.join("workspace");
    let mut app = WorkbenchApp::with_options(
        vec![ws.clone(), ws.join("notes.txt")],
        Platform::MacOs,
        Some(root.join("profile/User/settings.json")),
        None,
        false,
    );
    app.native_menubar_active = true;
    app.set_extensions_dir(root.join("extensions"));
    let mut h = Harness::with(
        Setup::new()
            .size(1024., 768.)
            .fonts(cpui_test::fonts())
            .motion(false),
        app,
    );
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(25));
        h.advance(Duration::from_millis(25));
    }
    h.settle();
    let app = &h.app;
    let menus: Vec<_> = app
        .build_menubar_model()
        .menus
        .iter()
        .map(|menu| {
            json!({
                "label":menu.label,"titleKey":descriptor(menu.id.nls_key()),
                "submenu":menu.items.iter().map(menu_item).collect::<Vec<_>>()
            })
        })
        .collect();
    let commands:Vec<_>=app.commands.all().iter().map(|d| {
        let (category,title)=app.commands.nls_binding(d.id).unwrap_or_default();
        json!({"id":d.id.0,"label":app.commands.localized_palette_label(d,app.nls()),
            "title":app.commands.display_title(d,app.nls()),"category":app.commands.display_category(d,app.nls()),
            "keybinding":app.keymap.display_binding_for(d.id),"titleKey":title.map(descriptor),"categoryKey":category.map(descriptor)})
    }).collect();
    let settings: std::collections::BTreeMap<_, _> = SETTING_DESCRIPTORS
        .iter()
        .map(|d| (d.key, format!("{:?}", d.tier)))
        .collect();
    println!(
        "{}",
        json!({"menus":menus,"commands":commands,"settings":settings})
    );
    Ok(())
}
