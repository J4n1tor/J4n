//! Where the app's data comes from: a running J4n over its data socket ([`live`]), or a fixture file (`--fixture`). Both fill
//! the same [`Store`]; a screen never knows which. What a screen sends goes through [`Outbox`]: to J4n when live, applied to
//! the store in place when the data is a fixture, so every screen can be tried without a J4n.

pub mod conn;
pub mod fixture;
pub mod live;

use crate::model::chat::{Block, Turn};
use crate::model::{RunState, Store};
use gpui::{App, Entity, Global};
use j4n_wire::Client;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// The road out: J4n's actions (`say`, `answer`, `control`, `set`, `run`), or nothing in a fixture.
#[derive(Default)]
pub struct Outbox {
    tx: Option<Sender<Client>>,
    /// Each chat feed's connection, by thread: a chat's window is asked on the connection that watches it.
    feeds: Feeds,
}

/// The chat feeds' writing halves, by thread, as each feed's thread connects.
pub type Feeds = Arc<Mutex<HashMap<String, conn::Writer>>>;

impl Global for Outbox {}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A fresh action id, echoed in J4n's ack.
pub fn next_id() -> Json {
    Json::from(NEXT_ID.fetch_add(1, Ordering::Relaxed))
}

impl Outbox {
    pub fn live(tx: Sender<Client>, feeds: Feeds) -> Outbox {
        Outbox { tx: Some(tx), feeds }
    }

    pub fn is_live(&self) -> bool {
        self.tx.is_some()
    }

    /// Sends one action; false when the app shows a fixture or the connection's thread is gone.
    pub fn send(&self, msg: Client) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.send(msg).is_ok())
    }

    /// Asks J4n for the turns before the first one the chat of `thread` holds (`window {older}`), on that chat's feed.
    /// J4n sends 40 more turns each time (more when a task's turns would split), the rows' `from` still counting the ones
    /// left out, so a Home asks again while it is above 0. False in a fixture or when no feed of that chat is connected.
    pub fn older(&self, thread: &str) -> bool {
        let Ok(mut feeds) = self.feeds.lock() else { return false };
        let Some(writer) = feeds.get_mut(thread) else { return false };
        let ask = Client::Window { id: next_id(), topic: j4n_wire::Topic::Chat, from: 0, count: 0, sort: String::new(), find: String::new(), older: true };
        writer.send(&ask).is_ok()
    }
}

/// One of J4n's commands (`:login use claude/work`), sent as `run`; in a fixture `local` plays its effect on the store and the
/// status line says nothing was sent.
pub fn run(store: &Entity<Store>, command: &str, args: Vec<String>, cx: &mut App, local: impl FnOnce(&mut Store)) {
    run_in(store, "", command, args, cx, local);
}

/// A command for one chat (`chat`, empty: the one the connection is in): the connection enters that chat first.
pub fn run_in(store: &Entity<Store>, chat: &str, command: &str, args: Vec<String>, cx: &mut App, local: impl FnOnce(&mut Store)) {
    if cx.global::<Outbox>().is_live() {
        cx.global::<Outbox>().send(Client::Run { id: next_id(), command: command.to_string(), args, thread: chat.to_string() });
        return;
    }
    store.update(cx, |s, cx| {
        local(s);
        cx.notify();
    });
}

/// A typed line, as the message box sends it: `say` to J4n, or in a fixture a new turn in the chat in front.
pub fn say(store: &Entity<Store>, chat: &str, text: String, cx: &mut App) {
    if cx.global::<Outbox>().is_live() {
        let thread = if chat.is_empty() { String::new() } else { chat.to_string() };
        cx.global::<Outbox>().send(Client::Say { id: next_id(), text, with: Vec::new(), thread });
        return;
    }
    store.update(cx, |s, cx| {
        let chat = s.chats.by_id_mut(chat);
        chat.turns.push(Turn {
            key: format!("local-{}", chat.turns.len()),
            you: Some(text),
            state: RunState::Done,
            blocks: vec![Block::Text { text: "(a fixture: nothing was sent)".into() }],
            ..Turn::default()
        });
        cx.notify();
    });
}
