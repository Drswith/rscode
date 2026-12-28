//! extensionsViewlet.ts registers Popular only on a fresh profile, where it is mandatory.
use super::ExtensionsState;
use crate::vsc_ui::VscMenuBuilder;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Installed,
    Popular,
    Recommended,
}

impl ExtensionsState {
    pub(crate) fn section_menu(
        &self,
        menu: &mut VscMenuBuilder,
        current: Option<Section>,
        routes: &mut Vec<(usize, Section)>,
    ) {
        let sections = [
            (Section::Installed, "Installed", !self.installed_hidden),
            (Section::Popular, "Popular", self.installed.is_empty()),
            (
                Section::Recommended,
                "Recommended",
                !self.recommended_hidden,
            ),
        ];
        let visible = sections.iter().filter(|s| s.2).count();
        let fixed = |id, shown| id == Section::Popular || (shown && visible == 1);
        if let Some((id, title, shown)) = sections.iter().copied().find(|s| Some(s.0) == current) {
            let item = menu
                .item(format!("Hide '{title}'"))
                .disabled(fixed(id, shown));
            routes.push((item.id(), id));
            menu.separator();
        }
        for (id, title, shown) in sections {
            if id == Section::Popular && !shown {
                continue;
            }
            let item = menu.item(title).checked(shown).disabled(fixed(id, shown));
            routes.push((item.id(), id));
        }
    }

    pub(crate) fn toggle_section(&mut self, section: Section) {
        match section {
            Section::Installed => self.installed_hidden = !self.installed_hidden,
            Section::Recommended => self.recommended_hidden = !self.recommended_hidden,
            Section::Popular => {}
        }
    }
}
