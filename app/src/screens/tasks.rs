//! Tasks (TK1, with the OPERATOR marks), the Tasks panel, the Log (L1) and Ctrl+K (K1 + K2). One view per slot, each in
//! its own file under `tasks/`; this file registers them and binds their keys.
//!
//! The shell focuses only the chat's field and Ctrl+K's, so the Tasks and the Log take focus themselves when their surface comes
//! forward or Ctrl+K closes over them: their keys, and the shell's own (Ctrl+K, Esc), need a focused element that is drawn.

mod list;
mod log;
mod palette;
mod panel;

use super::{Pane, Registry, Slot};
use crate::model::{Store, Surface};
use gpui::{App, AppContext, Entity, KeyBinding, Window, actions};

actions!(
    tasks,
    [
        /// ↑ in a list.
        Prev,
        /// ↓ in a list.
        Next,
        /// Enter: open the row in focus.
        Open,
        /// Shift+Enter in Ctrl+K: K2's other road, a line to the chat in focus.
        OpenAside,
        /// Tab in Ctrl+K: K1 ↔ K2.
        SwitchMode,
    ]
);

/// The action an intent the core offers on a row stands for, sent as is: a setting set or a command run. Any other intent is not
/// offered on a [`crate::model::tasks::PlanRow`].
pub fn client_of(intent: &serde_json::Value) -> Option<j4n_wire::Client> {
    use j4n_proto::Intent;
    use j4n_wire::Client;
    match serde_json::from_value::<Intent>(intent.clone()).ok()? {
        Intent::Set { kind, id, field, value } => Some(Client::Set { id: crate::source::next_id(), kind, name: id, field, value }),
        Intent::Run { command, args } => Some(Client::Run { id: crate::source::next_id(), command, args }),
        _ => None,
    }
}

pub fn register(reg: &mut Registry, store: &Entity<Store>, _window: &mut Window, cx: &mut App) {
    for ctx in ["Tasks", "Log", "Palette"] {
        cx.bind_keys([KeyBinding::new("up", Prev, Some(ctx)), KeyBinding::new("down", Next, Some(ctx)), KeyBinding::new("enter", Open, Some(ctx))]);
    }
    cx.bind_keys([KeyBinding::new("shift-enter", OpenAside, Some("Palette")), KeyBinding::new("tab", SwitchMode, Some("Palette"))]);

    let chat_field = reg.focus(Slot::Chat(Pane::Left)).cloned();
    let tasks = cx.new(|cx| list::TasksView::new(store.clone(), chat_field.clone(), cx));
    reg.put_focus(Slot::Tasks, tasks.read(cx).focus.clone());
    reg.put(Slot::Tasks, tasks);

    let log = cx.new(|cx| log::LogView::new(store.clone(), cx));
    reg.put_focus(Slot::Log, log.read(cx).focus.clone());
    reg.put(Slot::Log, log);

    panel_views(reg, store, cx);

    let palette = cx.new(|cx| palette::PaletteView::new(store.clone(), chat_field, cx));
    reg.put_focus(Slot::Palette, palette.read(cx).field_focus(cx));
    reg.put(Slot::Palette, palette);
}

pub fn panel_views(reg: &mut Registry, store: &Entity<Store>, cx: &mut App) {
    let panel = cx.new(|cx| panel::TasksPanel::new(store.clone(), cx));
    reg.put_focus(Slot::TasksPanel, panel.read(cx).focus.clone());
    reg.put(Slot::TasksPanel, panel);
}

/// Brings a chat to the front as the tab in focus, opening its tab again if it was closed.
pub(crate) fn show_chat(s: &mut Store, id: &str) {
    s.ui.closed.retain(|c| c != id);
    let at = s.chats.open(&s.ui.closed).position(|c| c.id == id);
    if let Some(n) = at {
        s.ui.front(n);
    }
    s.ui.surface = Surface::Chat;
}

/// When a surface should take focus: it has just come forward, or Ctrl+K has just closed over it.
struct Forward {
    surface: Surface,
    last: (Surface, bool),
}

impl Forward {
    fn new(surface: Surface, s: &Store) -> Forward {
        Forward { surface, last: (s.ui.surface, s.ui.palette_open) }
    }

    /// Whether the surface is in front now with nothing over it.
    fn shown(&self, s: &Store) -> bool {
        s.ui.surface == self.surface && !s.ui.palette_open
    }

    /// True once each time the surface comes forward.
    fn came(&mut self, s: &Store) -> bool {
        let was = self.last.0 == self.surface && !self.last.1;
        self.last = (s.ui.surface, s.ui.palette_open);
        self.shown(s) && !was
    }
}

#[cfg(test)]
mod tests {
    use crate::model::tasks::TaskGroup;
    use crate::source::fixture;
    use std::path::Path;

    /// The fixtures the screenshots are taken from load, and hold the states they are for.
    #[test]
    fn the_tasks_fixtures_load_with_their_states() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let full = fixture::load(&dir.join("tasks.json")).expect("tasks.json reads");
        assert!(full.tasks.view.done_open && full.tasks.group(TaskGroup::Done).count() >= 5, "Done open with rows");
        assert!(full.log.view.open.is_some() && !full.log.view.kind.is_empty(), "a Log row open under a chip");
        assert!(full.palette.view.ask && !full.palette.view.query.is_empty(), "K2 with a sentence");
        let find = fixture::load(&dir.join("tasks-find.json")).expect("tasks-find.json reads");
        assert!(!find.log.view.find.is_empty(), "a find");
        assert!(find.palette.view.ask && find.palette.view.query.is_empty() && !find.palette.asked.is_empty(), "K2 empty, asked before");
        let empty = fixture::load(&dir.join("tasks-empty.json")).expect("tasks-empty.json reads");
        assert!(empty.tasks.list.is_empty() && empty.log.events.is_empty() && !empty.palette.view.query.is_empty(), "empty, K1 with words");
    }
}
