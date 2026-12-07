//! Settings (S3, with F1's sentences on top) and Usage (U1 opening to U2).
//!
//! | file | holds |
//! |---|---|
//! | `settings/page.rs` | Settings: the summary, the chip strip that jumps and follows the scroll, the one-line rows and their controls |
//! | `settings/usage.rs` | Usage: the account cards, the 14-day spend, today by task, and a card opened to its window |
//! | `settings/chart.rs` | the window-over-time chart (canvas) |

mod chart;
mod page;
mod usage;

use super::{Registry, Slot};
use crate::model::Store;
use crate::model::chat::Feed;
use crate::model::settings::{Setting, SettingKind};
use crate::source::{Outbox, next_id};
use crate::private::Private;
use crate::theme::{Mode, Palette, Theme};
use gpui::{App, AppContext, Div, Entity, Focusable, SharedString, Styled, Window, px};
use j4n_wire::Client;
use serde_json::Value as Json;

pub fn register(reg: &mut Registry, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let settings = cx.new(|cx| page::SettingsPage::new(store.clone(), window, cx));
    // `/` reaches the find field from the page's own focus; the shell does not focus a surface yet when it changes.
    reg.put_focus(Slot::Settings, settings.focus_handle(cx));
    reg.put(Slot::Settings, settings);
    let usage = cx.new(|cx| usage::UsagePage::new(store.clone(), cx));
    reg.put(Slot::Usage, usage);
}

/// Settings and Usage are one column at most this wide, so a line stays readable.
const COLUMN: f32 = 760.0;

/// The page's side gutter: 16 in a narrow window, else 24.
fn gutter(window: &Window) -> f32 {
    if f32::from(window.viewport_size().width) < crate::shell::layout::WIDE_FROM { crate::parts::sp::S16 } else { crate::parts::sp::S24 }
}

/// One line of words cut with "…" to the room it is given (the caller sets that room: `flex_1` in a row, the width of a
/// column). The words sit in an absolute child, laid out once the room is known: gpui 0.2.2 keeps a text's lines from its
/// last measure, and a size probe of the page at another width otherwise leaves the line running on, cut without the "…".
fn one_line(words: impl Into<SharedString>, size: f32) -> Div {
    crate::parts::one_line(words, (size * 1.6).round()).text_size(px(size))
}

/// The app's own settings, kept by the app and not by J4n: the look. Their truth is the [`Theme`].
const APP: &str = "app.";
/// How a chat draws a turn's steps: the app's own too, though named for the chat it changes.
pub const STEPS: &str = "chat.steps";

/// A setting the app keeps itself, never sent to J4n.
pub fn own(key: &str) -> bool {
    key.starts_with(APP) || key == STEPS
}

/// Sends a setting's new value. The app's own are applied at once; J4n's go as `set` and the settings topic's put brings the
/// new value back (nothing is changed before J4n says so); in a fixture the row changes in place.
pub(crate) fn set(store: &Entity<Store>, key: &str, value: Json, cx: &mut App) {
    if own(key) {
        set_app(key, &value, cx);
    } else if cx.global::<Outbox>().is_live() {
        cx.global::<Outbox>().send(Client::Set { id: next_id(), kind: "setting".into(), name: key.into(), field: "value".into(), value });
        return;
    }
    let key = key.to_string();
    store.update(cx, |s, cx| {
        if let Some(row) = s.settings.rows.iter_mut().find(|r| r.key == key) {
            row.value = value;
        }
        cx.notify();
    });
}

fn set_app(key: &str, value: &Json, cx: &mut App) {
    let word = value.as_str().unwrap_or_default();
    let system = Mode::of(cx.window_appearance());
    let theme = cx.global_mut::<Theme>();
    match key {
        "app.palette" => {
            if let Some(p) = Palette::by_name(word) {
                let mode = theme.mode;
                theme.set(p, mode);
            }
        }
        "app.mode" => {
            let mode = Mode::by_name(word).unwrap_or(system);
            let palette = theme.palette;
            theme.set(palette, mode);
            theme.follow = word == crate::remember::SYSTEM;
        }
        "app.motion" => theme.motion = value.as_bool().unwrap_or(true),
        "app.private" => {
            theme.private = Private::by_name(word).unwrap_or_default();
            crate::private::set_shown(theme.private);
        }
        STEPS => theme.steps = Feed::by_name(word).unwrap_or_default(),
        _ => {}
    }
    // Every view takes its colours from the theme: all are drawn again, not only this one.
    cx.refresh_windows();
}

/// The rows to show: J4n's, with the app's own look rows first (each from the fixture when it has it, else made here), their
/// values read from the theme.
fn rows_with_app(rows: &[Setting], theme: &Theme) -> Vec<Setting> {
    let mut out: Vec<Setting> = rows.to_vec();
    let row = |key: &str, name: &str, help: &str, kind: SettingKind, choices: Vec<String>, default: Json| Setting {
        key: key.into(),
        name: name.into(),
        section: "Look".into(),
        kind,
        choices,
        default,
        help: help.into(),
        live: true,
        ..Setting::default()
    };
    let palettes = Palette::ALL.iter().map(|p| p.name().to_string()).collect();
    let modes = vec!["dark".into(), "light".into(), crate::remember::SYSTEM.into()];
    let made = vec![
        row("app.palette", "Palette", "the colours of the app", SettingKind::Choice, palettes, Json::from("tidewater")),
        row("app.mode", "Mode", "dark or light, or the desktop's at each start", SettingKind::Choice, modes, Json::from("dark")),
        row("app.motion", "Motion", "animations; off, nothing moves", SettingKind::Bool, Vec::new(), Json::from(true)),
        row(
            "app.private",
            "Sharing",
            "while the screen is shared: on hides every account's usage, bars shows only the windows' %",
            SettingKind::Choice,
            Private::ALL.iter().map(|p| p.name().to_string()).collect(),
            Json::from("off"),
        ),
        row(STEPS, "Steps", "live: each step of a turn in its place as it runs; folded: under one chip", SettingKind::Choice, Feed::ALL.iter().map(|f| f.name().to_string()).collect(), Json::from("live")),
    ];
    // A row the fixture lacks goes after the app rows it has.
    for made in made {
        if !out.iter().any(|r| r.key == made.key) {
            let at = out.iter().rposition(|r| own(&r.key)).map_or(0, |i| i + 1);
            out.insert(at, made);
        }
    }
    for row in out.iter_mut() {
        match row.key.as_str() {
            "app.palette" => row.value = Json::from(theme.palette.name()),
            "app.mode" => row.value = Json::from(if theme.follow { crate::remember::SYSTEM } else { theme.mode.name() }),
            "app.motion" => row.value = Json::from(theme.motion),
            "app.private" => row.value = Json::from(theme.private.name()),
            STEPS => row.value = Json::from(theme.steps.name()),
            _ => {}
        }
    }
    out
}

/// Each agent's fixed colour slot, for its `agent_n` and its chart series `chart_n` (a fixed order per agent): the
/// slot Connect gives it, else its account's, else the next free one in the order the agents are first met.
fn agent_slots(s: &Store) -> Vec<(String, u8)> {
    let mut slots: Vec<(String, u8)> = Vec::new();
    let put = |name: &str, slot: Option<u8>, slots: &mut Vec<(String, u8)>| {
        if name.is_empty() || slots.iter().any(|(n, _)| n == name) {
            return;
        }
        let taken = |n: u8| slots.iter().any(|(_, s)| *s == n);
        let slot = slot.filter(|n| *n > 0 && !taken(*n)).unwrap_or_else(|| (1..=8).find(|n| !taken(*n)).unwrap_or(8));
        slots.push((name.to_string(), slot));
    };
    for a in &s.connect.agents {
        put(&a.name, Some(a.slot), &mut slots);
    }
    for a in &s.usage.accounts {
        put(&a.agent, Some(a.slot), &mut slots);
    }
    for a in &s.usage.accounts {
        for (name, _) in a.days.iter().flat_map(|d| &d.by_agent) {
            put(name, None, &mut slots);
        }
        for t in &a.today {
            put(&t.by.agent, Some(t.by.slot), &mut slots);
        }
    }
    slots
}

fn slot_of(slots: &[(String, u8)], agent: &str) -> u8 {
    slots.iter().find(|(n, _)| n == agent).map(|(_, s)| *s).unwrap_or(1)
}
