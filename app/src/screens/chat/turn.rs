//! One turn of the chat (T3 with T1's header): the operator's line as a bubble, the header (agent, `model · effort`,
//! places, time · cost), the prose with tables and code, the steps folded into chips, and under the last turn the live strip
//! and the held strip. A turn J4n split names the item count, a done-when line with `n of m left`, and the items.

use super::{ChatView, Snap, live_strip};
use crate::model::chat::{Block, Feed, Held, Item, Live, STREAMING_MS, Shown, Split, Step, StepMark, Turn, shown};
use crate::model::{Mark, MarkKind, RunState, Store};
use crate::parts::{Dot, MONO_FONT, Press, UI_FONT, age, agent_dot, appear, caps, caret_shown, chip, kc, mark, model_label, one_line, place, r, sp, status_dot, ty, usd, with_key};
use crate::theme::{Theme, ThemeExt, Tokens};
use std::collections::HashSet;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Div, ElementId, Font, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, StyledText, TextRun, WeakEntity, div, font, px, relative,
};

/// Prose runs at most 72 characters of 14 px Hanken Grotesk.
const PROSE_MAX: f32 = 580.0;
/// A table in a reply is no wider than this.
const TABLE_MAX: f32 = 560.0;
/// The state glyph's column in an item row; the why line starts under the goal, past it and the row's gap.
pub(super) const GLYPH_W: f32 = 10.0;

/// Element ids unique to a turn and a part of it.
pub(super) fn eid(turn: &str, part: &str) -> ElementId {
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
    // A plan's card is the turn's head: the join's agent and time are on its rows.
    let planned = turn.blocks.iter().any(|b| matches!(b, Block::Plan(_)));
    let mut answer = div().flex().flex_col().gap(px(sp::S10)).when((!turn.by.agent.is_empty() || turn.split.is_some()) && !planned, |d| d.child(header(&t, turn, snap.now)));
    if let Some(split) = &turn.split {
        answer = answer.child(done_line(&theme, split)).child(items(&theme, turn, split, ix, &snap.open, view));
    }
    // Words still arriving: a bar in `running` after the last word, on the caret's blink, gone 2 s after the last word. After
    // prose it is the text's last glyph, so it sits on the line of the last word; after a table or code, a bar of its own.
    let streaming = turn.state == RunState::Running && turn.changed_ms > 0 && snap.now.saturating_sub(turn.changed_ms) < STREAMING_MS;
    let tail = streaming.then(|| if caret_shown(&theme, 0, snap.now) { t.running } else { Hsla { a: 0.0, ..t.running } });
    // Live: the steps in their place among the words. A turn with none drawn (a fixture's, or only marks that fold) keeps the chip.
    let live_feed = theme.steps == Feed::Live;
    let feed = if live_feed && turn.blocks.iter().any(|b| matches!(b, Block::Step(_))) { Feed::Live } else { Feed::Folded };
    let open_steps = snap.open.contains(&format!("steps:{}", turn.key));
    let pieces = shown(turn, feed);
    let last_is_prose = matches!(pieces.last(), Some(Shown::Block(Block::Text { .. } | Block::Note { .. })));
    let project = crate::source::live::attached().unwrap_or_default();
    for (n, piece) in pieces.iter().enumerate() {
        answer = answer.child(match piece {
            Shown::Block(Block::Plan(card)) => super::plan::card(&theme, &snap.id, turn, card, snap.now, s, store, view, cx),
            Shown::Block(block) => block_el(&t, block, tail.filter(|_| n + 1 == pieces.len())),
            Shown::Steps(run) => steps_feed(&t, run, &project, &snap.open, ix, view).into_any_element(),
        });
    }
    if let Some(colour) = tail.filter(|_| !last_is_prose) {
        answer = answer.child(div().w(px(sp::S2)).h(px(ty::PROSE)).bg(colour));
    }
    if turn.chips.iter().enumerate().any(|(n, c)| feed == Feed::Folded || !is_steps_chip(turn, n, c)) {
        answer = answer.child(chips(&t, turn, feed, ix, &snap.open, view));
    }
    if feed == Feed::Folded && open_steps && !turn.steps.is_empty() {
        answer = answer.child(appear(&theme, eid(&turn.key, "steps-body"), steps(&t, &turn.steps)));
    }
    if last {
        if let Some(live) = live_strip(chat, &s.shell.busy.work, &s.asks.cards) {
            // Live, a running turn ends with what it does now, as the feed's last line; the strip says the rest (waits, failed).
            answer = answer.child(if live_feed && live.state == RunState::Running {
                now_line(&theme, turn, &live, snap.now)
            } else {
                live_el(&theme, &turn.key, &live, snap.now, store)
            });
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
        Block::Text { text } => rich(t, text, ty::PROSE, t.text, tail).into_any_element(),
        // J4n's own words read as the doer's do: code spans and emphasis drawn, their marks dropped
        Block::Note { text } => rich(t, text, ty::ROW, t.text_muted, tail).into_any_element(),
        Block::Verdict { no, said, line, why, held } => verdict(t, *no, *held, said, line, why).into_any_element(),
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
        // drawn by the feed, in a column with its neighbours; the plan's card by `plan`
        Block::Step(_) | Block::Plan(_) => div().into_any_element(),
    }
}

/// A verdict on the turn, one line: `✗ blocked git push` in `error` (`✓ you answered …` in `ok`, `! held at its stop` in
/// `warn`), the line in mono cut with `…`, and the reason under it, past the glyph.
fn verdict(t: &Tokens, no: bool, held: bool, said: &str, line: &str, why: &str) -> Div {
    let (glyph, colour) = match (held, no) {
        (true, _) => ("!", t.warn),
        (false, true) => ("✗", t.error),
        (false, false) => ("✓", t.ok),
    };
    let line_h = (ty::ROW * ty::PROSE_LINE).round();
    div()
        .max_w(px(PROSE_MAX))
        .flex()
        .flex_col()
        .gap(px(sp::S2))
        .text_size(px(ty::ROW))
        .line_height(px(line_h))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .whitespace_nowrap()
                .child(div().flex_none().w(px(GLYPH_W)).font_family(MONO_FONT).text_color(colour).child(glyph))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(colour).child(SharedString::from(said.to_string())))
                .when(!line.is_empty(), |d| d.child(one_line(line.to_string(), line_h).flex_1().font_family(MONO_FONT).text_color(t.text))),
        )
        .when(!why.is_empty(), |d| d.child(div().pl(px(GLYPH_W + sp::S8)).text_color(t.text_muted).child(SharedString::from(why.to_string()))))
}

/// The glyph a streaming reply ends with: a bar in the UI face, so it sits after the last word on its line.
const TAIL: &str = "|";

/// What a run of prose is drawn as. Code wins over emphasis: the mono face has one weight.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Run {
    Plain,
    Code,
    Bold,
    Italic,
    /// The streaming bar after the last word.
    Tail,
}

/// Prose's text and its runs: `inline code` between paired backticks, `**bold**` and `*italic*` (the marks dropped), also
/// round a code span (`**`--version`** prints`). A star inside code is code; an unpaired mark is left as it is, and so is a
/// `*` with a space on its inner side (a list's bullet, `2 * 3`). `tail` adds the streaming bar as the last glyph.
fn prose_runs(text: &str, tail: bool) -> (String, Vec<(usize, Run)>) {
    // each byte's run, or none for a mark that is dropped
    let mut runs: Vec<Option<Run>> = vec![Some(Run::Plain); text.len()];
    let mut masked = text.as_bytes().to_vec();
    if text.contains('`') && text.matches('`').count().is_multiple_of(2) {
        let ticks: Vec<usize> = text.match_indices('`').map(|(i, _)| i).collect();
        for pair in ticks.chunks(2) {
            let (open, close) = (pair[0], pair[1]);
            runs[open] = None;
            runs[close] = None;
            runs[open + 1..close].fill(Some(Run::Code));
            // emphasis is looked for round code, never in it: the code reads as a word with no marks
            masked[open..=close].fill(b'x');
        }
    }
    let masked = String::from_utf8_lossy(&masked).into_owned();
    for (open, inner, close, run) in emphasis(&masked) {
        runs[open..inner.start].fill(None);
        runs[inner.end..close].fill(None);
        for r in runs[inner].iter_mut().flatten().filter(|r| **r == Run::Plain) {
            *r = run;
        }
    }
    let (mut plain, mut out): (String, Vec<(usize, Run)>) = (String::with_capacity(text.len() + 1), Vec::new());
    for (at, ch) in text.char_indices() {
        let Some(run) = runs[at] else { continue };
        plain.push(ch);
        match out.last_mut() {
            Some((len, last)) if *last == run => *len += ch.len_utf8(),
            _ => out.push((ch.len_utf8(), run)),
        }
    }
    if tail {
        plain.push_str(TAIL);
        out.push((TAIL.len(), Run::Tail));
    }
    (plain, out)
}

/// The `**bold**` and `*italic*` spans of `text`: where the opening mark starts, the words inside, where the closing mark
/// ends, and which.
fn emphasis(text: &str) -> Vec<(usize, std::ops::Range<usize>, usize, Run)> {
    // a span's words touch its marks on the inside: `**a b**`, never `** a**`
    let span = |rest: &str, mark: &str| -> Option<usize> {
        let inner = rest.strip_prefix(mark)?;
        let end = inner.find(mark)?;
        let words = &inner[..end];
        let touches = !words.is_empty() && !words.starts_with(char::is_whitespace) && !words.ends_with(char::is_whitespace);
        // `*a**` is no italic: its closing mark is part of a bold one
        let single_ok = mark.len() == 2 || !inner[end..].starts_with("**");
        (touches && single_ok).then_some(end)
    };
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(found) = text[at..].find('*') {
        let start = at + found;
        let rest = &text[start..];
        let hit = span(rest, "**").map(|n| (2, n, Run::Bold)).or_else(|| if rest.starts_with("**") { None } else { span(rest, "*").map(|n| (1, n, Run::Italic)) });
        match hit {
            Some((mark, n, run)) => {
                out.push((start, start + mark..start + mark + n, start + 2 * mark + n, run));
                at = start + 2 * mark + n;
            }
            // the mark stays as text: a run of stars is passed over whole
            None => at = start + (rest.len() - rest.trim_start_matches('*').len()),
        }
    }
    out
}

/// A piece of a reply: a paragraph, or an item of a list with its mark (`•`, `2.`) and how deep it sits.
#[derive(Debug, PartialEq)]
enum Piece {
    Para { text: String, after_blank: bool },
    Item { mark: String, depth: usize, text: String, after_blank: bool },
}

/// A reply's lines as paragraphs and list items: `- `, `* `, `+ ` and `1. ` at a line's start (after any indent) begin an
/// item, a blank line ends a paragraph, and a line under an item that begins none goes on with it.
fn pieces(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut blank = false;
    let mut open = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            (blank, open) = (true, false);
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let body = line.trim_start();
        let numbered = body.find(|c: char| !c.is_ascii_digit()).filter(|&n| n > 0 && n <= 3).filter(|&n| body[n..].starts_with(". ") || body[n..].starts_with(") "));
        let item = match numbered {
            Some(n) => Some((format!("{}.", &body[..n]), body[n + 2..].trim_start())),
            None => ["- ", "* ", "+ "].iter().find_map(|m| body.strip_prefix(m)).map(|rest| ("•".to_string(), rest.trim_start())),
        };
        match (item, out.last_mut()) {
            (Some((mark, words)), _) => out.push(Piece::Item { mark, depth: indent / 2, text: words.to_string(), after_blank: blank }),
            (None, Some(Piece::Item { text, .. })) if open => {
                text.push(' ');
                text.push_str(body);
            }
            (None, Some(Piece::Para { text, .. })) if open => {
                text.push('\n');
                text.push_str(line);
            }
            (None, _) => out.push(Piece::Para { text: line.to_string(), after_blank: blank }),
        }
        (blank, open) = (false, true);
    }
    out
}

/// A list item's mark column: room for `10.`.
const MARK_W: f32 = 18.0;
/// The indent of a list inside a list.
const NEST_W: f32 = 16.0;

/// Words of a reply or a note at `size` in `colour`: paragraphs and list items, each with its code spans and emphasis. The
/// streaming bar, when given, ends the last piece.
fn rich(t: &Tokens, text: &str, size: f32, colour: Hsla, tail: Option<Hsla>) -> Div {
    let all = pieces(text);
    let last = all.len().saturating_sub(1);
    let mut col = div().max_w(px(PROSE_MAX)).flex().flex_col().text_size(px(size)).line_height(relative(ty::PROSE_LINE));
    let mut was_item = false;
    for (n, piece) in all.iter().enumerate() {
        let tail = tail.filter(|_| n == last);
        let (el, after_blank, item) = match piece {
            Piece::Para { text, after_blank } => (div().child(prose(t, text, colour, tail)), *after_blank, false),
            Piece::Item { mark, depth, text, after_blank } => (
                div()
                    .flex()
                    .gap(px(sp::S6))
                    .pl(px(*depth as f32 * NEST_W))
                    .child(div().flex_none().min_w(px(MARK_W)).text_color(t.text_muted).child(SharedString::from(mark.clone())))
                    .child(div().flex_1().min_w(px(0.0)).child(prose(t, text, colour, tail))),
                *after_blank,
                true,
            ),
        };
        // items of one list sit close; a paragraph, or a list after one, keeps its room
        let gap = if n == 0 { 0.0 } else if item && was_item && !after_blank { sp::S2 } else { sp::S8 };
        col = col.child(el.mt(px(gap)));
        was_item = item;
    }
    col
}

/// Prose in `colour` with `inline code` in the mono family on `sunken`, bold in the semibold face, italic in the italic style
/// (upright where the face has none), and the streaming bar in `tail`'s colour when given.
fn prose(t: &Tokens, text: &str, colour: Hsla, tail: Option<Hsla>) -> StyledText {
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
            color: if kind == Run::Tail { tail.unwrap_or(t.running) } else { colour },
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

/// The chip `▸ 9 steps` (the first, when the turn kept the steps' lines).
fn is_steps_chip(turn: &Turn, n: usize, chip: &str) -> bool {
    n == 0 && chip.starts_with('▸') && !turn.steps.is_empty()
}

/// The steps folded into chips: `▸ 9 steps` opens them when the turn kept their lines. Live, the steps are drawn in their
/// place and that chip is left out.
fn chips(t: &Tokens, turn: &Turn, feed: Feed, ix: usize, opened: &HashSet<String>, view: &WeakEntity<ChatView>) -> Div {
    let key = format!("steps:{}", turn.key);
    let open = opened.contains(&key);
    let mut row = div().flex().flex_wrap().gap(px(sp::S6));
    for (n, c) in turn.chips.iter().enumerate() {
        let is_steps = is_steps_chip(turn, n, c);
        if is_steps && feed == Feed::Live {
            continue;
        }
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

/// The verb's column in a step line: room for `thinking`.
const VERB_W: f32 = 52.0;
/// Steps one after another, as one column on the turn's rule, one line each: `▸ read  src/router.rs`, `▸ run  cargo test
/// 0.4s ✓`, `◆ thinking` with two lines of the reasoning. A step with output opens it on a click.
fn steps_feed(t: &Tokens, run: &[&Step], project: &str, opened: &HashSet<String>, ix: usize, view: &WeakEntity<ChatView>) -> Div {
    feed_column(t).children(run.iter().map(|s| {
        let key = format!("out:{}", s.key);
        let open = opened.contains(&key);
        let line = step_el(t, s, project, open);
        if s.out.iter().all(|l| l.trim().is_empty()) {
            return line.into_any_element();
        }
        let v = view.clone();
        line.id(eid(&s.key, "step"))
            .rounded(px(r::TAG))
            .press(t)
            .on_click(move |_, _, cx| {
                let key = key.clone();
                v.update(cx, |this, cx| this.toggle(key, ix, cx)).ok();
            })
            .into_any_element()
    }))
}

/// The rule the feed's lines hang from, as the folded steps' list has it.
fn feed_column(t: &Tokens) -> Div {
    div().flex().flex_col().gap(px(sp::S4)).border_l_2().border_color(t.border_subtle).pl(px(sp::S12)).text_size(px(ty::ROW))
}

/// A step's line; `open`, all its output under it. Closed, a failed step shows its last line of output, the others none.
pub(super) fn step_el(t: &Tokens, step: &Step, project: &str, open: bool) -> Div {
    let line_h = (ty::ROW * ty::PROSE_LINE).round();
    let (glyph, colour) = match (step.icon.as_str(), step.failed) {
        (_, true) => ("✗", t.error),
        ("think", _) => ("◆", t.text_faint),
        _ => ("▸", t.text_faint),
    };
    let verb = match step.verb() {
        "" => step.targets.first().and_then(|t| t.split_whitespace().next()).unwrap_or("tool").to_string(),
        v => v.to_string(),
    };
    let lead = |d: Div| d.child(div().flex_none().w(px(GLYPH_W)).font_family(MONO_FONT).text_color(colour).child(glyph)).child(div().flex_none().w(px(VERB_W)).text_color(t.text_muted).child(SharedString::from(verb.clone())));
    let paths: Vec<String> = step.targets.iter().map(|p| short_path(p, project)).collect();
    let head = div().flex().items_start().gap(px(sp::S8)).line_height(px(line_h));
    let head = match step.icon.as_str() {
        // the reasoning: two lines of it, in the words' own face
        "think" => lead(head).child(div().flex_1().min_w(px(0.0)).line_clamp(2).text_color(t.text_muted).child(SharedString::from(crate::model::flat(&paths.join(" "))))),
        _ if paths.len() > 1 => lead(head.whitespace_nowrap())
            .child(div().flex_none().text_color(t.text).child(SharedString::from(format!("{} files", paths.len()))))
            .child(one_line(paths.iter().map(|p| file_name(p)).collect::<Vec<_>>().join(", "), line_h).flex_1().font_family(MONO_FONT).text_color(t.text_faint)),
        "tool" => {
            let rest = paths.first().map(|p| p.split_once(' ').map_or("", |(_, r)| r).to_string()).unwrap_or_default();
            lead(head.whitespace_nowrap()).child(one_line(rest, line_h).flex_1().font_family(MONO_FONT).text_color(t.text))
        }
        // a shell call before its command is known says what it is for, in words, not as a command
        "run" if !step.ran && step.out.is_empty() => lead(head.whitespace_nowrap()).child(one_line(paths.first().cloned().unwrap_or_default(), line_h).flex_1().text_color(t.text_muted)),
        _ => lead(head.whitespace_nowrap()).child(one_line(paths.first().cloned().unwrap_or_default(), line_h).flex_1().font_family(MONO_FONT).text_color(if step.failed { t.error } else { t.text })),
    };
    // an edit's lines (`+12 −3`) and how long a shell line ran, when the core knows them
    let head = head
        .when_some(step.added.filter(|_| matches!(step.icon.as_str(), "edit" | "new")), |d, n| d.child(div().flex_none().font_family(MONO_FONT).text_color(t.diff_add_fg).child(SharedString::from(format!("+{n}")))))
        .when_some(step.removed.filter(|n| *n > 0 && matches!(step.icon.as_str(), "edit" | "new")), |d, n| d.child(div().flex_none().font_family(MONO_FONT).text_color(t.diff_del_fg).child(SharedString::from(format!("−{n}")))))
        .when(step.took_ms > 0, |d| d.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(took(step.took_ms)))));
    let head = head.when(!step.exit.is_empty(), |d| d.child(div().flex_none().text_color(t.error).child(SharedString::from(format!("exit {}", step.exit)))));
    let head = head.when_some(step.mark, |d, m| d.child(mark_el(t, &step.key, m)));
    let out: Vec<&str> = step.out.iter().map(|l| l.as_str()).filter(|l| !l.trim().is_empty()).collect();
    let out = if open { &out[..] } else if step.failed { &out[out.len().saturating_sub(1)..] } else { &[][..] };
    div().flex().flex_col().child(head).when(!out.is_empty(), |d| {
        d.child(
            div()
                .ml(px(GLYPH_W + sp::S8 + VERB_W + sp::S8))
                .pl(px(sp::S8))
                .border_l_1()
                .border_color(t.border_subtle)
                .flex()
                .flex_col()
                .font_family(MONO_FONT)
                .text_color(if step.failed { t.error } else { t.text_faint })
                .children(out.iter().map(|l| one_line(l.to_string(), line_h))),
        )
    })
}

/// The answer to the approval a step needed, at its line's end: `✓`, `✓ you`, `✗`, `‖ needs your ok`; who said it on hover. In the mono face, which
/// has every one of these glyphs (the text face has none of them).
fn mark_el(t: &Tokens, key: &str, m: StepMark) -> AnyElement {
    let colour = match m {
        StepMark::Allowed | StepMark::You => t.ok,
        StepMark::Denied | StepMark::YouRefused => t.error,
        StepMark::Waits => t.warn,
    };
    div()
        .id(eid(key, "mark"))
        .flex_none()
        .font_family(MONO_FONT)
        .text_color(colour)
        .child(m.words())
        .tooltip(move |_, cx| cx.new(|_| crate::shell::Tip(m.why().into())).into())
        .into_any_element()
}

/// How long a step ran: `80ms` under a second, `4.5s` under a minute, else the one unit.
fn took(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms}ms"),
        1000..60_000 => format!("{:.1}s", ms as f64 / 1000.0),
        _ => crate::parts::age(ms),
    }
}

/// A path as the feed says it: inside the project, from the project's folder; in the home folder, from `~`.
fn short_path(path: &str, project: &str) -> String {
    let project = project.trim_end_matches('/');
    if !project.is_empty()
        && let Some(rest) = path.strip_prefix(project).and_then(|r| r.strip_prefix('/'))
    {
        return rest.to_string();
    }
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&format!("{home}/")) => format!("~{}", &path[home.len()..]),
        _ => path.to_string(),
    }
}

/// The last part of a path: `src/router.rs` is `router.rs`.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The feed's last line while the turn runs: the running dot, what the agent does now (`writing the answer…`, the call it
/// is at), and for how long.
fn now_line(theme: &Theme, turn: &Turn, live: &Live, now: u64) -> AnyElement {
    let t = &theme.t;
    let line_h = (ty::ROW * ty::PROSE_LINE).round();
    let (words, since) = match &turn.tail {
        Some(tail) => (tail.words(), tail.since_ms),
        None => (format!("{}…", live.text.trim_end_matches('…')), live.since_ms),
    };
    feed_column(t)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .h(px(line_h))
                .whitespace_nowrap()
                .text_color(t.running)
                .child(div().flex_none().w(px(GLYPH_W)).child(status_dot(theme, eid(&turn.key, "now-dot"), Dot::Runs, 7.0)))
                .child(one_line(words, line_h).flex_1())
                .when(since > 0, |d| d.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(age(now.saturating_sub(since)))))),
        )
        .into_any_element()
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
        .child(one_line(live.text.clone(), (ty::BODY * ty::PROSE_LINE).round()).flex_1());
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
        strip = strip.child(div().flex_none().child(SharedString::from(age(now.saturating_sub(live.since_ms)))));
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
    use super::{Piece, Run, TAIL, pieces, prose_runs};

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

    /// Bold round a code span is drawn, its stars dropped: the code stays code, the words beside it bold.
    #[test]
    fn bold_reads_across_a_code_span() {
        let kinds = |text: &str| {
            let (plain, runs) = prose_runs(text, false);
            let mut at = 0;
            runs.iter().map(|(len, run)| {
                at += len;
                (plain[at - len..at].to_string(), *run)
            }).collect::<Vec<_>>()
        };
        let p = |s: &str, r: Run| (s.to_string(), r);
        assert_eq!(kinds("**`--version`** prints it"), [p("--version", Run::Code), p(" prints it", Run::Plain)]);
        assert_eq!(kinds("**Bare `add` with no text.**"), [p("Bare ", Run::Bold), p("add", Run::Code), p(" with no text.", Run::Bold)]);
        assert_eq!(kinds("(`:undo e1` takes it back)"), [p("(", Run::Plain), p(":undo e1", Run::Code), p(" takes it back)", Run::Plain)]);
    }

    /// A reply's list items are pieces of their own with a mark, not paragraphs that keep their `- `; a blank line ends a
    /// paragraph, and an indented line goes on with its item.
    #[test]
    fn list_items_are_drawn_as_items() {
        let item = |mark: &str, depth: usize, text: &str, after_blank: bool| Piece::Item { mark: mark.into(), depth, text: text.into(), after_blank };
        assert_eq!(
            pieces("I added it.\n\n- **Change:** a flag\n- **Tests:** pass\n  both of them\n\n1. first\n10) tenth\n  - inner\nafter"),
            [
                Piece::Para { text: "I added it.".into(), after_blank: false },
                item("•", 0, "**Change:** a flag", true),
                item("•", 0, "**Tests:** pass both of them", false),
                item("1.", 0, "first", true),
                item("10.", 0, "tenth", false),
                item("•", 1, "inner after", false),
            ]
        );
        assert_eq!(pieces("one\ntwo\n\n2 * 3 is six"), [Piece::Para { text: "one\ntwo".into(), after_blank: false }, Piece::Para { text: "2 * 3 is six".into(), after_blank: true }]);
    }
}
