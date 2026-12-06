//! The rows Connect, Packs and Ctrl+K's Do group read from a running J4n. A connection holds one `bind` and its rows do not name it, so
//! each read is a connection of its own on a thread of its own, reconnecting as the main reader does; the window gets the whole
//! list of rows each time it changes.

use crate::model::connect::{agents_from_rows, deciders_from_rows, logins_from_rows, packs_from_rows};
use crate::model::tasks::commands_from_rows;
use crate::model::{Keyed, Store};
use crate::source::{live, next_id};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{App, Entity};
use j4n_proto::Row;
use j4n_wire::{Client, Server, Topic};
use std::time::Duration;

const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
enum Read {
    Packs,
    Agents,
    Deciders,
    Commands,
    Logins,
}

impl Read {
    /// The topic and its argument: `packs:all` is a `bind`; the connector views come as a settings topic's `view`.
    fn watch(self) -> Client {
        let (topic, view, bind) = match self {
            Read::Packs => (Topic::Bind, "", "packs:all"),
            Read::Commands => (Topic::Bind, "", "commands:all"),
            Read::Agents => (Topic::Settings, "connector-agents", ""),
            Read::Deciders => (Topic::Settings, "connector-deciders", ""),
            Read::Logins => (Topic::Settings, "logins", ""),
        };
        Client::Watch {
            id: next_id(),
            topic,
            from: None,
            thread: String::new(),
            view: view.to_string(),
            kinds: String::new(),
            bind: bind.to_string(),
            session: String::new(),
        }
    }

    fn apply(self, s: &mut Store, rows: &[Row]) {
        match self {
            Read::Packs => s.packs.packs = packs_from_rows(rows, &s.packs.packs),
            Read::Agents => s.connect.agents = agents_from_rows(rows, &s.connect.agents),
            Read::Deciders => s.connect.deciders = deciders_from_rows(rows),
            Read::Commands => s.palette.commands = commands_from_rows(rows),
            Read::Logins => s.connect.logins = logins_from_rows(rows),
        }
    }
}

pub fn start(store: Entity<Store>, cx: &mut App) {
    let (tx, mut rx) = unbounded::<(Read, Vec<Row>)>();
    for read in [Read::Packs, Read::Agents, Read::Deciders, Read::Commands, Read::Logins] {
        let tx = tx.clone();
        std::thread::Builder::new().name("j4n-app connect".into()).spawn(move || watch(read, tx)).ok();
    }
    cx.spawn(async move |cx| {
        while let Some((read, rows)) = rx.next().await {
            let ok = store.update(cx, |s, cx| {
                read.apply(s, &rows);
                cx.notify();
            });
            if ok.is_err() {
                break;
            }
        }
    })
    .detach();
}

/// One read: connect, watch, hand on the rows after each message; on an end or an error connect again. A J4n that has
/// nothing bound by that name says `not_bound`, and the read stops.
fn watch(read: Read, tx: UnboundedSender<(Read, Vec<Row>)>) {
    loop {
        if let Ok((mut link, _)) = live::link()
            && link.send(&read.watch()).is_ok()
        {
            let mut held = Keyed::default();
            while let Ok(Some(msg)) = link.take() {
                match msg {
                    Server::Rows { reset, rows, put, drop, order, .. } => {
                        held.apply(reset, rows, put, drop, order);
                        if tx.unbounded_send((read, held.rows.clone())).is_err() {
                            return;
                        }
                    }
                    Server::Error { .. } => return,
                    _ => {}
                }
            }
        }
        if tx.is_closed() {
            return;
        }
        std::thread::sleep(RETRY);
    }
}
