//! Connect (C1, with the standing grid), Packs (PK1) and the first run (F1 + F2).
//!
//! | file | view |
//! |---|---|
//! | `connect/agents.rs` | a card per agent: models with efforts, accounts, the standing grid; the deciders as one line |
//! | `connect/packs.rs` | a row per pack with its switch; a `widens` pack asks twice; a row opens its parts |
//! | `connect/first_run.rs` | F2's checklist while the checks run, F1's sentences as the result |
//! | `connect/live.rs` | the `bind`s these read from a running J4n, one connection each |

mod agents;
mod first_run;
mod live;
mod packs;

use super::{Registry, Slot};
use crate::model::{Note, Store};
use crate::source::{Outbox, next_id};
use gpui::{App, AppContext, Entity, Window};
use j4n_wire::Client;

/// Connect's and Packs' one column (as Settings').
const PAGE_W: f32 = 760.0;

pub fn register(reg: &mut Registry, store: &Entity<Store>, _window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| agents::ConnectView::new(store.clone(), cx));
    reg.put_focus(Slot::Connect, view.read(cx).focus.clone());
    reg.put(Slot::Connect, view);
    let view = cx.new(|cx| packs::PacksView::new(store.clone(), cx));
    reg.put_focus(Slot::Packs, view.read(cx).focus.clone());
    reg.put(Slot::Packs, view);
    let view = cx.new(|cx| first_run::FirstRunView::new(store.clone(), cx));
    reg.put_focus(Slot::FirstRun, view.read(cx).focus.clone());
    reg.put(Slot::FirstRun, view);
    if cx.global::<Outbox>().is_live() {
        live::start(store.clone(), cx);
    }
}

/// One of J4n's commands (`:account signin claude-2`), sent as `run`; in a fixture `local` plays its effect on the store.
fn run(store: &Entity<Store>, command: &str, args: Vec<String>, cx: &mut App, local: impl FnOnce(&mut Store)) {
    if cx.global::<Outbox>().is_live() {
        cx.global::<Outbox>().send(Client::Run { id: next_id(), command: command.to_string(), args });
        return;
    }
    store.update(cx, |s, cx| {
        local(s);
        cx.notify();
    });
}

/// A word in the status line, as the shell shows J4n's notes.
fn note(store: &Entity<Store>, text: &str, cx: &mut App) {
    let text = text.to_string();
    store.update(cx, |s, cx| {
        s.shell.note = Some(Note { text, bad: false });
        cx.notify();
    });
}
