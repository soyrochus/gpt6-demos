//! AppKit's application menu is global. Keep its actions bound to the focused window.
use super::{Msg, window};
use crate::app::menus::Menu;
use iced::futures::{Stream, channel::mpsc};
use muda::{Menu as NativeMenu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::collections::BTreeMap;

pub(super) fn events() -> impl Stream<Item = String> {
    let (tx, rx) = mpsc::unbounded();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let _ = tx.unbounded_send(event.id.0);
    }));
    rx
}
#[derive(Default)]
pub(super) struct Native {
    installed: Option<NativeMenu>,
    signature: Option<(window::Id, Vec<String>)>,
    actions: BTreeMap<String, (window::Id, Msg)>,
}
impl Native {
    pub(super) fn action(&self, key: &str) -> Option<(window::Id, Msg)> {
        self.actions.get(key).cloned()
    }
    pub(super) fn sync(&mut self, id: window::Id, groups: &[Menu]) {
        let signature = (
            id,
            groups
                .iter()
                .flat_map(|g| {
                    g.items
                        .iter()
                        .map(|(s, m)| format!("{}:{s}:{m:?}", g.title))
                })
                .collect(),
        );
        if self.signature.as_ref() == Some(&signature) {
            return;
        }
        let install = || -> muda::Result<_> {
            let root = NativeMenu::new();
            let app = Submenu::new("Constellation", true);
            app.append(&PredefinedMenuItem::about(
                Some("About Constellation"),
                None,
            ))?;
            app.append(&PredefinedMenuItem::hide(None))?;
            app.append(&PredefinedMenuItem::show_all(None))?;
            root.append(&app)?;
            let mut actions = BTreeMap::new();
            for group in groups {
                let submenu = Submenu::new(group.title, !group.items.is_empty());
                for (name, msg) in &group.items {
                    let item = MenuItem::new(name, true, None);
                    actions.insert(item.id().0.clone(), (id, msg.clone()));
                    submenu.append(&item)?;
                }
                root.append(&submenu)?;
            }
            root.init_for_nsapp();
            Ok((root, actions))
        };
        match install() {
            Ok((root, actions)) => {
                self.installed = Some(root);
                self.actions = actions;
                self.signature = Some(signature);
            }
            Err(error) => eprintln!("Could not install the application menu: {error}"),
        }
    }
}
