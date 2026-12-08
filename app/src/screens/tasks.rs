//! The Tasks panel (TK1, with the OPERATOR marks), the Log panel (L1) and Ctrl+K (K1 + K2). One view per slot, each in its
//! own file under `tasks/`; this file registers them and binds their keys. The shell gives a panel the keys when its button
//! or key shows it.

mod list;
mod log;
mod palette;

use super::{Pane, Registry, Slot};
use crate::model::{Store, Surface};
use gpui::{App, AppContext, Entity, FocusHandle, KeyBinding, Window, actions};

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
        Intent::Run { command, args } => Some(Client::Run { id: crate::source::next_id(), command, args, thread: String::new() }),
        _ => None,
    }
}

pub fn register(reg: &mut Registry, store: &Entity<Store>, _window: &mut Window, cx: &mut App) {
    for ctx in ["Tasks", "Log", "Palette"] {
        cx.bind_keys([KeyBinding::new("up", Prev, Some(ctx)), KeyBinding::new("down", Next, Some(ctx)), KeyBinding::new("enter", Open, Some(ctx))]);
    }
    cx.bind_keys([KeyBinding::new("shift-enter", OpenAside, Some("Palette")), KeyBinding::new("tab", SwitchMode, Some("Palette"))]);

    let chat_field = reg.focus(Slot::Chat(Pane::Left)).cloned();
    panel_views(reg, store, chat_field.clone(), cx);

    let palette = cx.new(|cx| palette::PaletteView::new(store.clone(), chat_field, cx));
    reg.put_focus(Slot::Palette, palette.read(cx).field_focus(cx));
    reg.put(Slot::Palette, palette);
}

/// The Tasks and Log panels' views. `chat_field`: the message box Enter on a task hands the keys to, in the main window only
/// (a panel's own window has none to focus).
pub fn panel_views(reg: &mut Registry, store: &Entity<Store>, chat_field: Option<FocusHandle>, cx: &mut App) {
    let tasks = cx.new(|cx| list::TasksView::new(store.clone(), chat_field, cx));
    reg.put_focus(Slot::Tasks, tasks.read(cx).focus.clone());
    reg.put(Slot::Tasks, tasks);

    let log = cx.new(|cx| log::LogView::new(store.clone(), cx));
    reg.put_focus(Slot::Log, log.read(cx).focus.clone());
    reg.put_focus(Slot::LogFind, log.read(cx).find_focus(cx));
    reg.put(Slot::Log, log);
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
        assert!(full.tasks.view.done && full.tasks.group(TaskGroup::Done).count() >= 5, "Done listed with rows");
        assert!(full.ui.panels.tasks.shown && full.ui.panels.log.shown, "the Tasks and Log panels shown");
        assert!(full.log.view.open.is_some() && !full.log.view.kind.is_empty(), "a Log row open under a chip");
        assert!(full.palette.view.ask && !full.palette.view.query.is_empty(), "K2 with a sentence");
        let find = fixture::load(&dir.join("tasks-find.json")).expect("tasks-find.json reads");
        assert!(!find.log.view.find.is_empty(), "a find");
        assert!(find.palette.view.ask && find.palette.view.query.is_empty() && !find.palette.asked.is_empty(), "K2 empty, asked before");
        let empty = fixture::load(&dir.join("tasks-empty.json")).expect("tasks-empty.json reads");
        assert!(empty.tasks.list.is_empty() && empty.log.events.is_empty() && !empty.palette.view.query.is_empty(), "empty, K1 with words");
    }
}
