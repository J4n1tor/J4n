//! The plan card: what the planner said of the line (who planned, the roadmap, a tip, the rest behind `more`), each part as a
//! branch of a tree with its last steps, the join and what it waits on, and the GATHER line the joined answer follows.
//! A part is drawn from its newest task (`tasks`) and its steps from this turn or from its own chat (watched while the card
//! shows); a click on a part opens its chat. `stop` stops every part and the join; `change` starts a line in the box.

use super::ChatView;
use super::turn::{GLYPH_W, eid, step_el};
use crate::model::chat::{Block, PlanCard, PlanPart, Step, Turn};
use crate::model::tasks::TaskGroup;
use crate::model::{ModelLabel, RunState, Store};
use crate::parts::{Dot, Press, age, caps, chip, fit_words, model_label, one_line, sp, status_dot, ty, usd};
use crate::source::{self, Outbox};
use crate::theme::Theme;
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, Div, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, WeakEntity, div, px, relative};
use j4n_proto::Control;
use j4n_wire::Client;
use std::collections::HashSet;

/// The tree's column: its pipe is drawn down the middle.
const PIPE_W: f32 = 14.0;
/// The column of the words before a line of the head (`roadmap`, `tip`).
const LABEL_W: f32 = 64.0;
/// A part's name is cut with `…` past this width, so its model and state keep their place.
const NAME_MAX: f32 = 160.0;
/// Under each part, this many of its last steps.
const PART_STEPS: usize = 2;

/// Where a row stands in the tree: the first branch, one between, the last, or a line that only goes on down.
#[derive(Clone, Copy, PartialEq)]
enum Pipe {
    First,
    Mid,
    Last,
    On,
}

/// What a part of the plan is now, from its newest task.
struct PartNow<'a> {
    part: &'a PlanPart,
    state: RunState,
    ms: u64,
    steps: Vec<Step>,
    task: String,
}

/// The card of `card`, the plan of `turn` (item `ix` of the list).
#[allow(clippy::too_many_arguments)]
pub(super) fn card(theme: &Theme, chat: &str, turn: &Turn, card: &PlanCard, ix: usize, open: &HashSet<String>, now: u64, s: &Store, store: &Entity<Store>, view: &WeakEntity<ChatView>, cx: &App) -> AnyElement {
    let t = &theme.t;
    let line_h = (ty::ROW * ty::PROSE_LINE).round();
    let parts: Vec<PartNow> = card.parts.iter().map(|p| part_now(p, turn, s, now)).collect();
    // the join: once it began, its task says its state (it may hang from a line typed after the plan's)
    let joined = !card.join_task.is_empty();
    let (join_state, join_ms, join_row) = task_now(s, &card.join_task, now);
    let join_by = match join_row {
        Some(r) if !r.by.agent.is_empty() => r.by.clone(),
        _ => card.join.clone(),
    };
    // before the join, what else works for the plan in this chat: the checks and reviews of the parts
    let checks: Vec<String> = if joined {
        Vec::new()
    } else {
        s.tasks
            .list
            .iter()
            .filter(|t| t.chat == chat && TaskGroup::of(t.state) != TaskGroup::Done && t.helper != "read" && !parts.iter().any(|p| p.task == t.id))
            .map(|t| t.id.clone())
            .collect()
    };
    let at_work = |p: &PartNow| !p.part.held && TaskGroup::of(p.state) != TaskGroup::Done;
    let live = !card.stopped && !card.nothing && if joined { TaskGroup::of(join_state) != TaskGroup::Done } else { parts.iter().any(at_work) || !checks.is_empty() };
    let slot = |m: &ModelLabel| ModelLabel { slot: s.chats.doers.iter().position(|d| *d == m.agent).map_or(0, |n| (n % 6) as u8 + 1), model: short_model(&m.model), ..m.clone() };

    let right: Vec<String> = [(card.took_ms > 0).then(|| age(card.took_ms)), (card.usd_micros > 0).then(|| usd(card.usd_micros))].into_iter().flatten().collect();
    let tasks: Vec<String> = parts.iter().filter(|p| at_work(p)).map(|p| p.task.clone()).chain(checks.iter().cloned()).chain(joined.then(|| card.join_task.clone())).filter(|t| !t.is_empty()).collect();
    let head = div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .whitespace_nowrap()
        .child(caps(t, "plan").flex_none())
        .child(model_label(t, &slot(&card.planner)))
        .child(div().flex_1())
        .when(!right.is_empty(), |d| d.child(div().flex_none().text_color(t.text_muted).child(SharedString::from(right.join(" · ")))))
        .when(card.stopped, |d| d.child(div().flex_none().text_color(t.text_muted).child("stopped")))
        .when(live, |d| {
            let v = view.clone();
            d.child(chip(t, "stop", false).id(eid(&turn.key, "plan-stop")).press(t).on_click(move |_, _, cx| stop(&tasks, cx)))
                .child(chip(t, "change", false).id(eid(&turn.key, "plan-change")).press(t).on_click(move |_, window, cx| {
                    v.update(cx, |this, cx| this.start_change(window, cx)).ok();
                }))
        });

    let mut col = div().flex().flex_col().gap(px(sp::S4)).text_size(px(ty::ROW)).child(head);
    let names: Vec<String> = card.parts.iter().enumerate().map(|(n, p)| format!("{} {}", n + 1, p.id)).chain(["join".to_string()]).collect();
    if !card.roadmap.is_empty() {
        let road = if card.roadmap.iter().all(|r| r.chars().count() <= 16) { card.roadmap.iter().enumerate().map(|(n, r)| format!("{} {r}", n + 1)).collect::<Vec<_>>().join(" → ") } else { names.join(" → ") };
        col = col.child(labelled(theme, "roadmap", road, line_h));
    }
    if let Some(tip) = card.tips.first() {
        col = col.child(labelled(theme, "tip", tip.clone(), line_h));
    }
    let more: Vec<(&str, String)> = [
        (!card.roadmap.is_empty()).then(|| ("roadmap", card.roadmap.iter().enumerate().map(|(n, r)| format!("{} {r}", n + 1)).collect::<Vec<_>>().join("\n"))),
        (card.tips.len() > 1).then(|| ("tips", card.tips[1..].join("\n"))),
        (!card.advice.is_empty()).then(|| ("advice", card.advice.clone())),
        (!card.risks.is_empty()).then(|| ("risks", card.risks.join("\n"))),
        (!card.map.is_empty()).then(|| ("map", card.map.clone())),
        card.tell_waits.then(|| ("chats", "`tell` between the parts' chats waits for a restart of J4n".to_string())),
    ]
    .into_iter()
    .flatten()
    .chain(card.questions.iter().map(|(q, a)| ("asked", format!("{q} — {}", if a.is_empty() { "no answer" } else { a }))))
    .collect();
    let key = format!("plan:{}", turn.key);
    if !more.is_empty() {
        let shown = open.contains(&key);
        let v = view.clone();
        col = col.child(div().flex().child(chip(t, if shown { "▾ more" } else { "▸ more" }, shown).id(eid(&turn.key, "plan-more")).press(t).on_click(move |_, _, cx| {
            let key = key.clone();
            v.update(cx, |this, cx| this.toggle(key, ix, cx)).ok();
        })));
        if shown {
            col = col.child(div().flex().flex_col().gap(px(sp::S4)).children(more.into_iter().map(|(label, words)| {
                div()
                    .flex()
                    .gap(px(sp::S8))
                    .line_height(relative(ty::PROSE_LINE))
                    .child(div().flex_none().w(px(LABEL_W)).text_color(t.text_faint).child(label))
                    .child(div().flex_1().min_w(px(0.0)).text_color(t.text_muted).child(SharedString::from(words)))
            })));
        }
    }

    // the tree: each part, its last steps under it, and the join
    let mut tree = div().flex().flex_col().pt(px(sp::S4));
    let project = crate::source::live::attached().unwrap_or_default();
    for (n, p) in parts.iter().enumerate() {
        let pipe = if n == 0 { Pipe::First } else { Pipe::Mid };
        let chat = p.part.chat.clone();
        let click = (!chat.is_empty()).then(|| (chat, store.clone()));
        let name = div()
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .gap(px(sp::S8))
            .px(px(sp::S4))
            .rounded(px(crate::parts::r::TAG))
            .whitespace_nowrap()
            .child(div().flex_none().text_color(t.text_faint).child(SharedString::from(format!("{}", n + 1))))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(fit_words(&p.part.id, ty::ROW, FontWeight::SEMIBOLD, NAME_MAX, cx)))
            .child(model_label(t, &slot(&p.part.by)))
            .child(div().flex_1())
            .child(if p.part.held { state(theme, &turn.key, &format!("part{n}"), RunState::Waiting, 0, "held".into()) } else { state(theme, &turn.key, &format!("part{n}"), p.state, p.ms, String::new()) });
        let name = match click {
            Some((chat, store)) => name.id(eid(&turn.key, &format!("part-{n}"))).press(t).on_click(move |_, _, cx| open_chat(&store, &chat, cx)).into_any_element(),
            None => name.into_any_element(),
        };
        tree = tree.child(branch(theme, pipe, line_h + sp::S6).child(name));
        for step in p.steps.iter().rev().take(PART_STEPS).rev() {
            let step = Step { out: Vec::new(), ..step.clone() };
            tree = tree.child(branch(theme, Pipe::On, line_h + sp::S2).child(div().flex_1().min_w(px(0.0)).pl(px(sp::S4)).child(step_el(t, &step, &project))));
        }
    }
    let waits: Vec<String> = parts.iter().enumerate().filter(|(_, p)| at_work(p)).map(|(n, _)| (n + 1).to_string()).collect();
    let waits_on = join_words(card, joined, &waits, checks.is_empty());
    let join_state = if card.nothing && !joined { RunState::Stopped } else { join_state };
    tree = tree.child(
        branch(theme, if parts.is_empty() { Pipe::On } else { Pipe::Last }, line_h + sp::S6).child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap(px(sp::S8))
                .px(px(sp::S4))
                .whitespace_nowrap()
                .child(div().flex_none().text_color(t.text_muted).child("join"))
                .child(model_label(t, &slot(&join_by)))
                .child(div().flex_1())
                .child(state(theme, &turn.key, "join", join_state, join_ms, waits_on)),
        ),
    );
    col = col.child(tree);
    // GATHER: the joined answer follows as the turn's words; until it comes, a dash
    let gathered = card.nothing || join_state == RunState::Done || turn.blocks.iter().any(|b| matches!(b, Block::Text { .. }));
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .pt(px(sp::S4))
            .child(caps(t, "gather").flex_none())
            .when(!gathered, |d| d.child(div().text_color(t.text_faint).child("—"))),
    );
    // what J4n said of the parts as they went (sent back, held, reviewed), folded under GATHER
    if !turn.plan_notes.is_empty() {
        let key = format!("plan-notes:{}", turn.key);
        let shown = open.contains(&key);
        let n = turn.plan_notes.len();
        let words = format!("{} {n} note{} on the parts", if shown { "▾" } else { "▸" }, if n == 1 { "" } else { "s" });
        let v = view.clone();
        col = col.child(div().flex().child(chip(t, words, shown).id(eid(&turn.key, "plan-notes")).press(t).on_click(move |_, _, cx| {
            let key = key.clone();
            v.update(cx, |this, cx| this.toggle(key, ix, cx)).ok();
        })));
        if shown {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(sp::S4))
                    .border_l_2()
                    .border_color(t.border_subtle)
                    .pl(px(sp::S12))
                    .line_height(relative(ty::PROSE_LINE))
                    .text_color(t.text_muted)
                    .children(turn.plan_notes.iter().map(|n| div().child(SharedString::from(n.clone())))),
            );
        }
    }
    col.into_any_element()
}

/// What the join's row says beside its state: stopped, nothing to join (every part was stopped in its chat), what it waits on, or
/// nothing once it began.
fn join_words(card: &PlanCard, joined: bool, waits: &[String], no_checks: bool) -> String {
    match (joined, waits.is_empty(), no_checks) {
        (false, ..) if card.nothing => "nothing to join".to_string(),
        (false, ..) if card.stopped => "stopped".to_string(),
        (true, _, _) | (false, true, true) => String::new(),
        (false, false, _) => format!("waits on {}", waits.join(", ")),
        (false, true, false) => "waits on the checks".to_string(),
    }
}

/// The newest task of a part: its state and time, and its last steps, from this turn (a part sent back works here) or its chat.
fn part_now<'a>(part: &'a PlanPart, turn: &Turn, s: &Store, now: u64) -> PartNow<'a> {
    let task = part.tasks.last().cloned().unwrap_or_default();
    let (state, ms, _) = task_now(s, &task, now);
    let here = turn.part_steps.get(&task).filter(|s| !s.is_empty()).cloned();
    let steps = here.unwrap_or_else(|| {
        let turns = s.chats.list.iter().find(|c| c.id == part.chat).map(|c| c.turns.as_slice()).unwrap_or_default();
        let of_task: Vec<Step> = turns.iter().flat_map(|t| t.blocks.iter()).filter_map(|b| if let Block::Step(st) = b { Some(st) } else { None }).filter(|st| st.task == task).cloned().collect();
        if of_task.is_empty() { turns.last().map(|t| t.blocks.iter().filter_map(|b| if let Block::Step(st) = b { Some(st.clone()) } else { None }).collect()).unwrap_or_default() } else { of_task }
    });
    PartNow { part, state, ms, steps, task }
}

/// A task's state and time from the Tasks list (idle while it is not there), and its row.
fn task_now<'a>(s: &'a Store, id: &str, now: u64) -> (RunState, u64, Option<&'a crate::model::tasks::Task>) {
    let row = s.tasks.list.iter().find(|t| !id.is_empty() && t.id == id);
    let state = row.map_or(RunState::Idle, |r| r.state);
    let ms = match row {
        Some(r) if r.ended_ms > 0 && r.started_ms > 0 => r.ended_ms.saturating_sub(r.started_ms),
        Some(r) if r.started_ms > 0 && state.runs() => now.saturating_sub(r.started_ms),
        _ => 0,
    };
    (state, ms, row)
}

/// A model as the card says it: `claude-opus-5-5` is `opus 5.5`; a short name stays as it is.
fn short_model(model: &str) -> String {
    let m = model.strip_prefix("claude-").unwrap_or(model);
    let mut words: Vec<&str> = m.split('-').collect();
    let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
    if words.len() >= 3 && digits(words[words.len() - 1]) && digits(words[words.len() - 2]) {
        let minor = words.pop().unwrap_or_default();
        let major = words.pop().unwrap_or_default();
        return format!("{} {major}.{minor}", words.join("-"));
    }
    m.to_string()
}

/// A line of the head: its word in the label column, its words cut to one line.
fn labelled(theme: &Theme, label: &'static str, words: String, line_h: f32) -> Div {
    let t = &theme.t;
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .child(div().flex_none().w(px(LABEL_W)).text_color(t.text_faint).child(label))
        .child(one_line(words, line_h).flex_1().text_color(t.text))
}

/// A row of the tree, `h` high: the pipe in its column, the row's own content after it.
fn branch(theme: &Theme, pipe: Pipe, h: f32) -> Div {
    let colour = theme.t.border_strong;
    let x = PIPE_W / 2.0;
    let (from, to) = match pipe {
        Pipe::First => (0.5, 1.0),
        Pipe::Last => (0.0, 0.5),
        Pipe::Mid | Pipe::On => (0.0, 1.0),
    };
    let column = div()
        .flex_none()
        .w(px(PIPE_W))
        .h_full()
        .relative()
        .child(div().absolute().left(px(x)).w(px(1.0)).top(relative(from)).h(relative(to - from)).bg(colour))
        .when(pipe != Pipe::On, |d| d.child(div().absolute().left(px(x)).right(px(0.0)).top(relative(0.5)).h(px(1.0)).bg(colour)));
    div().flex().items_center().h(px(h)).child(column)
}

/// A part's state at the right of its row: the running dot and time, `✓` and how long it took, `◌` and what it waits on.
fn state(theme: &Theme, turn: &str, id: &str, state: RunState, ms: u64, waits: String) -> Div {
    let t = &theme.t;
    let (glyph, colour): (&str, Hsla) = match state {
        RunState::Done => ("✓", t.ok),
        RunState::Failed => ("✗", t.error),
        RunState::Stopped => ("■", t.text_faint),
        RunState::Waiting => ("", t.warn),
        RunState::Running | RunState::Cooling => ("", t.running),
        RunState::Idle => ("◌", t.text_faint),
    };
    let mark = if glyph.is_empty() {
        div().flex_none().w(px(GLYPH_W)).child(status_dot(theme, eid(turn, &format!("{id}-dot")), Dot::of(state), 7.0)).into_any_element()
    } else {
        div().flex_none().w(px(GLYPH_W)).font_family(crate::parts::MONO_FONT).text_color(colour).child(glyph).into_any_element()
    };
    let words = if !waits.is_empty() {
        waits
    } else if ms > 0 {
        age(ms)
    } else {
        String::new()
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .child(mark)
        .when(!words.is_empty(), |d| d.child(div().text_color(if state.runs() { t.running } else { t.text_faint }).child(SharedString::from(words))))
}

/// `stop`: every part still at work and the join are stopped (`control abort`), as `x` stops a task in Tasks.
fn stop(tasks: &[String], cx: &mut App) {
    let outbox = cx.global::<Outbox>();
    if !outbox.is_live() {
        return;
    }
    for task in tasks {
        outbox.send(Client::Control { id: source::next_id(), task: task.clone(), control: Control::Abort });
    }
}

/// A part's row: its chat comes to the front.
fn open_chat(store: &Entity<Store>, chat: &str, cx: &mut App) {
    store.update(cx, |s, cx| {
        crate::screens::tasks::show_chat(s, chat);
        cx.notify();
    });
}

#[cfg(test)]
mod tests {
    use super::{join_words, short_model};
    use crate::model::chat::PlanCard;

    /// A join left with nothing says so in its row; a stopped plan, a waiting join and one at work say theirs.
    #[test]
    fn the_join_row_says_nothing_to_join() {
        let nothing = PlanCard { nothing: true, ..PlanCard::default() };
        assert_eq!(join_words(&nothing, false, &[], true), "nothing to join");
        let stopped = PlanCard { stopped: true, ..PlanCard::default() };
        assert_eq!(join_words(&stopped, false, &["1".into()], true), "stopped");
        assert_eq!(join_words(&PlanCard::default(), false, &["1".into(), "3".into()], true), "waits on 1, 3");
        assert_eq!(join_words(&PlanCard::default(), true, &[], true), "");
    }

    #[test]
    fn a_model_is_said_short() {
        assert_eq!(short_model("claude-opus-5-5"), "opus 5.5");
        assert_eq!(short_model("haiku"), "haiku");
        assert_eq!(short_model("deepseek-v4.1-flash-1017"), "deepseek-v4.1-flash-1017");
    }
}
