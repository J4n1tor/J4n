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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

/// The road out: J4n's actions (`say`, `answer`, `control`, `set`, `run`), or nothing in a fixture.
#[derive(Default)]
pub struct Outbox {
    tx: Option<Sender<Client>>,
}

impl Global for Outbox {}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A fresh action id, echoed in J4n's ack.
pub fn next_id() -> Json {
    Json::from(NEXT_ID.fetch_add(1, Ordering::Relaxed))
}

impl Outbox {
    pub fn live(tx: Sender<Client>) -> Outbox {
        Outbox { tx: Some(tx) }
    }

    pub fn is_live(&self) -> bool {
        self.tx.is_some()
    }

    /// Sends one action; false when the app shows a fixture or the connection's thread is gone.
    pub fn send(&self, msg: Client) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.send(msg).is_ok())
    }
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
