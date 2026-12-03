//! One turn of the chat (T3 with T1's header): the operator's line as a bubble, the header (agent, `model · effort`,
//! places, time · cost), the prose with tables and code, the steps folded into chips, and under the last turn the live strip
//! and the held strip. A turn J4n split names the item count, a done-when line with `n of m left`, and the items.

use super::{ChatView, Snap, live_strip};
use crate::model::chat::{Block, Held, Item, Live, STREAMING_MS, Split, Turn};
use crate::model::{Mark, MarkKind, RunState, Store};
use crate::parts::{Dot, MONO_FONT, Press, UI_FONT, age, agent_dot, appear, caps, caret_shown, chip, kc, mark, model_label, place, r, sp, status_dot, ty, usd, with_key};
use crate::theme::{Theme, ThemeExt, Tokens};
use std::collections::HashSet;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Div, ElementId, Font, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, StyledText, TextRun, WeakEntity, div, font, px, relative,
};

/// Prose runs at most 72 characters of 14 px Hanken Grotesk.
const PROSE_MAX: f32 = 580.0;
/// A table in a reply is no wider than this.
const TABLE_MAX: f32 = 560.0;
/// The state glyph's column in an item row; the why line starts under the goal, past it and the row's gap.
const GLYPH_W: f32 = 10.0;

/// Element ids unique to a turn and a part of it.
fn eid(turn: &str, part: &str) -> ElementId {
    ElementId::Name(SharedString::from(format!("{turn}-{part}")))
}

/// Item `ix` of the list: turn `ix`, with the strips under it when it is the last.
pub(super) fn item(snap: &Snap, ix: usize, view: &WeakEntity<ChatView>, store: &gpui::Entity<Store>, cx: &mut App) -> AnyElement {
    let theme = cx.theme().clone();
    let s = store.read(cx);
    let Some(chat) = s.chats.list.iter().find(|c| c.id == snap.id) else { return div().into_any_element() };
    let Some(turn) = chat.turns.get(ix) else { return div().into_any_element() };
    let t = theme.t;
    let last = ix + 1 == chat.turns.len();
    // A turn no agent answered (a line that steered or answered a task at work, which its own turn shows) has no header.
    let mut answer = div().flex().flex_col().gap(px(sp::S10)).when(!turn.by.agent.is_empty() || turn.split.is_some(), |d| d.child(header(&t, turn, snap.now)));
    if let Some(split) = &turn.split {
        answer = answer.child(done_line(&theme, split)).child(items(&theme, turn, split, ix, &snap.open, view));
    }
    // Words still arriving: a bar in `running` after the last word, on the caret's blink, gone 2 s after the last word. After
    // prose it is the text's last glyph, so it sits on the line of the last word; after a table or code, a bar of its own.
    let streaming = turn.state == RunState::Running && turn.changed_ms > 0 && snap.now.saturating_sub(turn.changed_ms) < STREAMING_MS;
    let tail = streaming.then(|| if caret_shown(&theme, 0, snap.now) { t.running } else { Hsla { a: 0.0, ..t.running } });
    let last_is_prose = matches!(turn.blocks.last(), Some(Block::Text { .. }));
    for (n, block) in turn.blocks.iter().enumerate() {
        answer = answer.child(block_el(&t, block, tail.filter(|_| n + 1 == turn.blocks.len())));
    }
    if let Some(colour) = tail.filter(|_| !last_is_prose) {
        answer = answer.child(div().w(px(sp::S2)).h(px(ty::PROSE)).bg(colour));
    }
    if !turn.chips.is_empty() {
        answer = answer.child(chips(&t, turn, ix, &snap.open, view));
    }
    if snap.open.contains(&format!("steps:{}", turn.key)) && !turn.steps.is_empty() {
        answer = answer.child(appear(&theme, eid(&turn.key, "steps-body"), steps(&t, &turn.steps)));
    }
    if last {
        if let Some(live) = live_strip(chat, &s.shell.busy.work, &s.asks.cards) {
            answer = answer.child(live_el(&theme, &turn.key, &live, snap.now, store));
        }
        if let Some(held) = &chat.held {
            answer = answer.child(held_el(&t, held, snap.now, view));
        }
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(sp::S16))
        .px(px(sp::S24))
        .pb(px(sp::S16))
        .text_size(px(ty::BODY))
        .when_some(turn.you.as_ref(), |d, you| d.child(bubble(&t, you)))
        .child(answer)
        .into_any_element()
}

/// Your line: right-aligned, `raised`, 1 px `border_subtle`, radius 8, at most 72 % wide.
fn bubble(t: &Tokens, text: &str) -> Div {
    div().flex().justify_end().child(
        div()
            .max_w(relative(0.72))
            .px(px(sp::S12))
            .py(px(sp::S8))
            .bg(t.raised)
            .border_1()
            .border_color(t.border_subtle)
            .rounded(px(r::CARD))
            .line_height(relative(ty::PROSE_LINE))
            .child(SharedString::from(text.to_string())),
    )
}

/// The header, one line: dot 8 in the agent's colour, `agent model · effort` (or `J4n split into n items`), the places, and
/// on the right the time and the cost.
fn header(t: &Tokens, turn: &Turn, now: u64) -> Div {
    let colour = t.agent(turn.by.slot);
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .min_w(px(0.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .child(agent_dot(t, turn.by.slot, 8.0));
    row = match &turn.split {
        Some(split) => row
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(colour).child(SharedString::from(turn.by.agent.clone())))
            .child(div().flex_none().text_color(t.text_muted).child(SharedString::from(format!("split into {} items", split.items.len())))),
        None => row.child(model_label(t, &turn.by).text_size(px(ty::BODY)).gap(px(sp::S8))),
    };
    for p in &turn.places {
        row = row.child(place(t, p));
    }
    let took = match turn.state {
        RunState::Running | RunState::Waiting if turn.at_ms > 0 => Some(now.saturating_sub(turn.at_ms)),
        _ if turn.took_ms > 0 => Some(turn.took_ms),
        _ => None,
    };
    let right: Vec<String> = took.map(age).into_iter().chain((turn.usd_micros > 0).then(|| usd(turn.usd_micros))).collect();
    row.child(div().flex_1()).when(!right.is_empty(), |d| d.child(div().flex_none().text_color(t.text_muted).child(SharedString::from(right.join(" · ")))))
}

/// `DONE WHEN the project check is green · default` and, on the right, `2 of 4 left` (or `no plan seen`).
fn done_line(theme: &Theme, split: &Split) -> Div {
    let t = &theme.t;
    let done = if split.done_when.is_empty() { "the project check is green" } else { split.done_when.as_str() };
    let right = if split.plan_seen {
        div().flex_none().text_color(t.text_muted).child(SharedString::from(format!("{} of {} left", split.left, split.items.len())))
    } else {
        mark(theme, &Mark { kind: MarkKind::NoPlan, detail: String::new() })
    };
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .child(caps(t, "done when").flex_none())
        .child(div().min_w(px(0.0)).overflow_hidden().text_color(t.text).child(SharedString::from(done.to_string())))
        .when(split.done_default, |d| d.child(div().flex_none().text_color(t.text_faint).child("· default")))
        .child(div().flex_1())
        .child(right)
}

/// The items of a split, under a 2 px `border_subtle` rule: state, goal, model label, mark or `after n`, time. A click opens
/// the item's why-this-model line.
fn items(theme: &Theme, turn: &Turn, split: &Split, ix: usize, opened: &HashSet<String>, view: &WeakEntity<ChatView>) -> Div {
    let t = &theme.t;
    let mut col = div().flex().flex_col().border_l_2().border_color(t.border_subtle).pl(px(sp::S12));
    for it in &split.items {
        let key = format!("why:{}:{}", turn.key, it.n);
        let open = opened.contains(&key);
        let v = view.clone();
        let row = item_row(theme, it, &turn.key)
            .id(eid(&turn.key, &format!("item{}", it.n)))
            .rounded(px(r::TAG))
            .press(t)
            .on_click(move |_, _, cx| {
                let key = key.clone();
                v.update(cx, |this, cx| this.toggle(key, ix, cx)).ok();
            });
        col = col.child(row);
        if open && !it.why.is_empty() {
            col = col.child(
                div()
                    .pl(px(GLYPH_W + sp::S8))
                    .pb(px(sp::S4))
                    .text_size(px(ty::ROW))
                    .line_height(relative(ty::PROSE_LINE))
                    .text_color(t.text_muted)
                    .child(SharedString::from(format!("why this model: {}", it.why))),
            );
        }
    }
    col
}

fn item_row(theme: &Theme, it: &Item, turn: &str) -> Div {
    let t = &theme.t;
    let (glyph, colour) = state_glyph(t, it.state);
    let waits = matches!(it.state, RunState::Idle | RunState::Waiting);
    let glyph_el = match it.state {
        RunState::Running | RunState::Cooling => div().flex_none().w(px(GLYPH_W)).child(status_dot(theme, eid(turn, &format!("dot{}", it.n)), Dot::of(it.state), 7.0)).into_any_element(),
        _ => div().flex_none().w(px(GLYPH_W)).font_family(MONO_FONT).text_color(colour).child(glyph).into_any_element(),
    };
    let after = (!it.depends.is_empty() && it.state != RunState::Done)
        .then(|| format!("after {}", it.depends.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")));
    let time = (it.took_ms > 0 && !waits).then(|| age(it.took_ms));
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .py(px(sp::S6))
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .child(glyph_el)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .text_color(if waits { t.text_muted } else { t.text })
                .child(SharedString::from(it.goal.clone())),
        )
        .child(model_label(t, &it.by))
        .when_some(it.mark.as_ref(), |d, m| d.child(mark(theme, m)))
        .when_some(after, |d, a| d.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(a))))
        .when_some(time, |d, a| {
            d.child(div().flex_none().text_color(if it.state == RunState::Running { t.running } else { t.text_faint }).child(SharedString::from(a)))
        })
}

/// The glyph of a state, in the mono family that has them all: `✓` done, `○` waits, `✗` failed, `■` stopped; a running one is the pulsing status dot instead.
fn state_glyph(t: &Tokens, state: RunState) -> (&'static str, gpui::Hsla) {
    match state {
        RunState::Done => ("✓", t.ok),
        RunState::Running | RunState::Cooling => ("", t.running),
        RunState::Idle | RunState::Waiting => ("○", t.text_faint),
        RunState::Failed => ("✗", t.error),
        RunState::Stopped => ("■", t.text_faint),
    }
}

/// `tail`: the streaming bar's colour, drawn after the last word of prose (other blocks leave it to the caller).
fn block_el(t: &Tokens, block: &Block, tail: Option<Hsla>) -> AnyElement {
    match block {
        Block::Text { text } => div()
            .max_w(px(PROSE_MAX))
            .text_size(px(ty::PROSE))
            .line_height(relative(ty::PROSE_LINE))
            .child(prose(t, text, tail))
            .into_any_element(),
        Block::Note { text } => div()
            .max_w(px(PROSE_MAX))
            .text_size(px(ty::ROW))
            .line_height(relative(ty::PROSE_LINE))
            .text_color(t.text_muted)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        Block::Verdict { no, said, line, why } => verdict(t, *no, said, line, why).into_any_element(),
        Block::Table { head, rows } => table(t, head, rows).into_any_element(),
        Block::Code { text } => div()
            .max_w(px(PROSE_MAX))
            .px(px(sp::S10))
            .py(px(sp::S8))
            .bg(t.sunken)
            .border_1()
            .border_color(t.border_subtle)
            .rounded(px(r::BUTTON))
            .font_family(MONO_FONT)
            .text_size(px(ty::ROW))
            .line_height(relative(ty::PROSE_LINE))
            .child(SharedString::from(text.clone()))
            .into_any_element(),
    }
}

/// A verdict on the turn, one line: `✗ blocked git push` in `error` (`✓ you allowed …` in `ok`), the line in mono, and the
/// reason under it, past the glyph.
fn verdict(t: &Tokens, no: bool, said: &str, line: &str, why: &str) -> Div {
    let colour = if no { t.error } else { t.ok };
    div()
        .max_w(px(PROSE_MAX))
        .flex()
        .flex_col()
        .gap(px(sp::S2))
        .text_size(px(ty::ROW))
        .line_height(relative(ty::PROSE_LINE))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .whitespace_nowrap()
                .child(div().flex_none().w(px(GLYPH_W)).font_family(MONO_FONT).text_color(colour).child(if no { "✗" } else { "✓" }))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(colour).child(SharedString::from(said.to_string())))
                .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().font_family(MONO_FONT).text_color(t.text).child(SharedString::from(line.to_string()))),
        )
        .when(!why.is_empty(), |d| d.child(div().pl(px(GLYPH_W + sp::S8)).text_color(t.text_muted).child(SharedString::from(why.to_string()))))
}

/// The glyph a streaming reply ends with: a bar in the UI face, so it sits after the last word on its line.
const TAIL: &str = "|";

/// What a run of prose is drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Run {
    Plain,
    Code,
    Bold,
    Italic,
    /// The streaming bar after the last word.
    Tail,
}

/// Prose's text and its runs: `inline code` between paired backticks, `**bold**` and `*italic*` outside code (the marks
/// dropped). An unpaired mark is left as it is, and so is a `*` with a space on its inner side (a list's bullet, `2 * 3`).
/// `tail` adds the streaming bar as the last glyph.
fn prose_runs(text: &str, tail: bool) -> (String, Vec<(usize, Run)>) {
    let mut parts: Vec<(&str, Run)> = Vec::new();
    if text.matches('`').count() % 2 == 1 || !text.contains('`') {
        emphasis(text, &mut parts);
    } else {
        for (n, part) in text.split('`').enumerate() {
            if n % 2 == 1 {
                parts.push((part, Run::Code));
            } else {
                emphasis(part, &mut parts);
            }
        }
    }
    let (mut plain, mut runs) = (String::with_capacity(text.len() + 1), Vec::new());
    for (part, run) in parts.into_iter().filter(|(p, _)| !p.is_empty()) {
        plain.push_str(part);
        match runs.last_mut() {
            Some((len, last)) if *last == run => *len += part.len(),
            _ => runs.push((part.len(), run)),
        }
    }
    if tail {
        plain.push_str(TAIL);
        runs.push((TAIL.len(), Run::Tail));
    }
    (plain, runs)
}

/// `text` split at its `**bold**` and `*italic*` spans, onto `out`.
fn emphasis<'a>(mut text: &'a str, out: &mut Vec<(&'a str, Run)>) {
    // a span's words touch its marks on the inside: `**a b**`, never `** a**`
    let span = |rest: &'a str, mark: &str| -> Option<(&'a str, usize)> {
        let inner = rest.strip_prefix(mark)?;
        let end = inner.find(mark)?;
        let words = &inner[..end];
        let touches = !words.is_empty() && !words.starts_with(char::is_whitespace) && !words.ends_with(char::is_whitespace);
        // `*a**` is no italic: its closing mark is part of a bold one
        let single_ok = mark.len() == 2 || !inner[end..].starts_with("**");
        (touches && single_ok).then_some((words, mark.len() * 2 + end))
    };
    while let Some(at) = text.find('*') {
        let rest = &text[at..];
        let found = span(rest, "**").map(|(w, n)| (w, n, Run::Bold)).or_else(|| if rest.starts_with("**") { None } else { span(rest, "*").map(|(w, n)| (w, n, Run::Italic)) });
        match found {
            Some((words, taken, run)) => {
                out.push((&text[..at], Run::Plain));
                out.push((words, run));
                text = &text[at + taken..];
            }
            None => {
                // the mark stays as text: a run of stars is passed over whole
                let stars = rest.len() - rest.trim_start_matches('*').len();
                out.push((&text[..at + stars], Run::Plain));
                text = &text[at + stars..];
            }
        }
    }
    out.push((text, Run::Plain));
}

/// Prose with `inline code` in the mono family on `sunken`, bold in the semibold face, italic in the italic style (upright
/// where the face has none), and the streaming bar in `tail`'s colour when given.
fn prose(t: &Tokens, text: &str, tail: Option<Hsla>) -> StyledText {
    let (plain, runs) = prose_runs(text, tail.is_some());
    let runs = runs
        .into_iter()
        .map(|(len, kind)| TextRun {
            len,
            font: match kind {
                Run::Code => font(MONO_FONT),
                Run::Bold => Font { weight: FontWeight::SEMIBOLD, ..font(UI_FONT) },
                Run::Italic => font(UI_FONT).italic(),
                Run::Plain | Run::Tail => font(UI_FONT),
            },
            color: if kind == Run::Tail { tail.unwrap_or(t.running) } else { t.text },
            background_color: (kind == Run::Code).then_some(t.sunken),
            underline: None,
            strikethrough: None,
        })
        .collect();
    StyledText::new(plain).with_runs(runs)
}

/// A table in a reply: 12 px, the header row on `sunken`, rows split by 1 px `border_subtle`. The first column takes the rest
/// of the width; the others are as wide as their longest cell.
fn table(t: &Tokens, head: &[String], rows: &[Vec<String>]) -> Div {
    let cols = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let widths: Vec<f32> = (0..cols)
        .map(|c| {
            let longest = std::iter::once(head.get(c)).chain(rows.iter().map(|r| r.get(c))).flatten().map(|s| s.chars().count()).max().unwrap_or(0);
            (longest as f32 * 7.0 + 16.0).clamp(56.0, 180.0)
        })
        .collect();
    let line = |cells: &[String]| {
        let mut row = div().flex().px(px(sp::S10)).py(px(sp::S6)).gap(px(sp::S8));
        for (c, w) in widths.iter().enumerate() {
            let text = SharedString::from(cells.get(c).cloned().unwrap_or_default());
            let cell = div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text);
            row = row.child(if c == 0 { cell.flex_1().min_w(px(0.0)) } else { cell.flex_none().w(px(*w)) });
        }
        row
    };
    let mut tab = div()
        .flex()
        .flex_col()
        .max_w(px(TABLE_MAX))
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::BUTTON))
        .overflow_hidden()
        .text_size(px(ty::ROW))
        .child(line(head).bg(t.sunken).text_color(t.text_muted));
    for cells in rows {
        tab = tab.child(line(cells).border_t_1().border_color(t.border_subtle));
    }
    tab
}

/// The steps folded into chips: `▸ 9 steps` opens them when the turn kept their lines.
fn chips(t: &Tokens, turn: &Turn, ix: usize, opened: &HashSet<String>, view: &WeakEntity<ChatView>) -> Div {
    let key = format!("steps:{}", turn.key);
    let open = opened.contains(&key);
    let mut row = div().flex().flex_wrap().gap(px(sp::S6));
    for (n, c) in turn.chips.iter().enumerate() {
        let is_steps = n == 0 && c.starts_with('▸') && !turn.steps.is_empty();
        if !is_steps {
            row = row.child(chip(t, c.clone(), false));
            continue;
        }
        let shown = if open { c.replacen('▸', "▾", 1) } else { c.clone() };
        let (v, key) = (view.clone(), key.clone());
        row = row.child(
            chip(t, shown, open).id(eid(&turn.key, "steps")).press(t).on_click(move |_, _, cx| {
                let key = key.clone();
                v.update(cx, |this, cx| this.toggle(key, ix, cx)).ok();
            }),
        );
    }
    row
}

fn steps(t: &Tokens, lines: &[String]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(sp::S2))
        .border_l_2()
        .border_color(t.border_subtle)
        .pl(px(sp::S12))
        .font_family(MONO_FONT)
        .text_size(px(ty::ROW))
        .text_color(t.text_muted)
        .children(lines.iter().map(|l| div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(l.clone()))))
}

/// The live strip: `sunken`, the state's colour (`running`, `warn` while it waits on you, `error` failed, `text_muted`
/// stopped), what runs now, `waits on you → A`, and how long.
fn live_el(theme: &Theme, turn: &str, live: &Live, now: u64, store: &gpui::Entity<Store>) -> AnyElement {
    let t = &theme.t;
    let (colour, border) = match live.state {
        RunState::Failed => (t.error, t.error),
        RunState::Stopped => (t.text_muted, t.border_subtle),
        RunState::Waiting => (t.warn, t.border_subtle),
        _ => (t.running, t.border_subtle),
    };
    let glyph_el = match live.state {
        RunState::Running => status_dot(theme, eid(turn, "live-dot"), Dot::Runs, 7.0),
        RunState::Waiting => status_dot(theme, eid(turn, "live-dot"), Dot::NeedsYou, 7.0),
        state => div().flex_none().font_family(MONO_FONT).child(state_glyph(t, state).0).into_any_element(),
    };
    let mut strip = div()
        .id(eid(turn, "live"))
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .px(px(sp::S10))
        .py(px(sp::S8))
        .bg(t.sunken)
        .border_1()
        .border_color(border)
        .rounded(px(r::BUTTON))
        .text_color(colour)
        .whitespace_nowrap()
        .child(glyph_el)
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().child(SharedString::from(live.text.clone())));
    if let Some(letter) = live.waits_on {
        let store = store.clone();
        strip = strip
            .child(div().flex_none().child("· waits on you →"))
            .child(kc(t, letter.to_string()))
            .press(t)
            .on_click(move |_, _, cx| {
                store.update(cx, |s, cx| {
                    s.focus_card(letter);
                    cx.notify();
                });
            });
    }
    if live.since_ms > 0 {
        strip = strip.child(div().flex_1()).child(div().flex_none().child(SharedString::from(age(now.saturating_sub(live.since_ms)))));
    }
    strip.into_any_element()
}

/// Held at the stop: `warn` tint, `Held at the stop · n of 3`, the item and its model label, the reason in one
/// sentence, `release r`, `see the run ↵`. A hold never enters Waiting on you.
fn held_el(t: &Tokens, held: &Held, now: u64, view: &WeakEntity<ChatView>) -> Div {
    let (v1, v2) = (view.clone(), view.clone());
    let action = |id: &'static str, label: &'static str, keys: &'static str| {
        div().id(id).press_with(t, |s| s.text_color(t.text)).child(with_key(t, label, keys))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(sp::S4))
        .px(px(sp::S10))
        .py(px(sp::S8))
        .bg(t.warn.opacity(0.12))
        .border_1()
        .border_color(t.warn.opacity(0.5))
        .rounded(px(r::BUTTON))
        .text_size(px(ty::ROW))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .whitespace_nowrap()
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.warn).child(SharedString::from(format!("Held at the stop · {} of {}", held.n, held.max))))
                .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().text_color(t.text_muted).child(SharedString::from(format!("{} ·", held.item))))
                .child(model_label(t, &held.by))
                .child(div().flex_1())
                .when(held.since_ms > 0, |d| d.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(age(now.saturating_sub(held.since_ms)))))),
        )
        .child(div().line_height(relative(ty::PROSE_LINE)).child(SharedString::from(held.reason.clone())))
        .child(
            div()
                .flex()
                .gap(px(sp::S12))
                .text_color(t.text_muted)
                .child(action("held-release", "release", "r").on_click(move |_, _, cx| {
                    v1.update(cx, |this, cx| this.release(cx)).ok();
                }))
                .child(action("held-run", "see the run", "↵").on_click(move |_, _, cx| {
                    v2.update(cx, |this, cx| this.see_run(cx)).ok();
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::{Run, TAIL, prose_runs};

    /// A streaming reply's bar is the prose's last glyph, so it is drawn after the last word on that word's line.
    #[test]
    fn the_streaming_bar_follows_the_last_word() {
        let (text, runs) = prose_runs("Day one, then the coast", true);
        assert!(text.ends_with(&format!("coast{TAIL}")), "{text}");
        assert_eq!(runs.last(), Some(&(TAIL.len(), Run::Tail)));
        assert_eq!(runs.iter().map(|r| r.0).sum::<usize>(), text.len(), "the runs cover the text");
        let (text, runs) = prose_runs("run `ls` here", true);
        assert_eq!(text, format!("run ls here{TAIL}"));
        assert_eq!(runs.iter().map(|r| r.1).collect::<Vec<_>>(), [Run::Plain, Run::Code, Run::Plain, Run::Tail]);
        let (text, runs) = prose_runs("settled", false);
        assert_eq!((text.as_str(), runs), ("settled", vec![(7, Run::Plain)]), "no tail once the words stop");
    }

    /// A reply's markdown emphasis is drawn, its marks dropped; a star that marks nothing stays, and code keeps its stars.
    #[test]
    fn bold_and_italic_are_drawn_and_their_marks_dropped() {
        let kinds = |text: &str| {
            let (plain, runs) = prose_runs(text, false);
            let mut at = 0;
            let parts: Vec<(String, Run)> = runs.iter().map(|(len, run)| {
                at += len;
                (plain[at - len..at].to_string(), *run)
            }).collect();
            parts
        };
        let p = |s: &str, r: Run| (s.to_string(), r);
        assert_eq!(kinds("- **Flag:** todo.py --version prints it"), [p("- ", Run::Plain), p("Flag:", Run::Bold), p(" todo.py --version prints it", Run::Plain)]);
        assert_eq!(kinds("an *old* name and `a*b*c`"), [p("an ", Run::Plain), p("old", Run::Italic), p(" name and ", Run::Plain), p("a*b*c", Run::Code)]);
        assert_eq!(kinds("* a bullet, 2 * 3 * 4, and **open"), [p("* a bullet, 2 * 3 * 4, and **open", Run::Plain)]);
        assert_eq!(kinds("**two** and **three**"), [p("two", Run::Bold), p(" and ", Run::Plain), p("three", Run::Bold)]);
    }
}
