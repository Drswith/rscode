//! multiEditorTabsControl.ts:623–645 scopes blank-rail commands to the group.
use cpui::{Response, Ui};
use rscode_workspace::WhenContext;

use super::{append_commands, map_split_move_cmd, pick_route};
use crate::editor_groups::EditorGroupNode;
use crate::menus::{MenuId, MenuWhenEnv, TabContextAction};
use crate::vsc_ui::vsc_context_menu;

pub(crate) fn render_tab_strip_menu(
    ui: &mut Ui<'_>,
    strip: &Response,
    ctx: WhenContext,
) -> Option<TabContextAction> {
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, strip, |menu| {
        append_commands(
            menu,
            MenuId::EditorTabsBarContext,
            &MenuWhenEnv::from_when_context(ctx),
            |id| {
                let action = match id {
                    "workbench.action.quickOpen" => TabContextAction::OpenFilePicker,
                    "workbench.action.configureEditorTabs" => {
                        TabContextAction::ConfigureEditors { tabs: true }
                    }
                    _ => map_split_move_cmd(id)?.0,
                };
                Some((action, true))
            },
            &mut routes,
        );
    });
    pick_route(chosen, routes)
}

// The split command always inserts after its source. Reverse only the new pair.
pub(crate) fn place_split_before(node: &mut EditorGroupNode, new_id: u64) -> bool {
    let EditorGroupNode::Split { first, second, .. } = node else {
        return false;
    };
    if matches!(&**second, EditorGroupNode::Leaf(group) if group.id == new_id) {
        std::mem::swap(first, second);
        return true;
    }
    place_split_before(first, new_id) || place_split_before(second, new_id)
}
