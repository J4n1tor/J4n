//! Tasks, TK1: groups Running, Waiting on you and Done (folded); a row is the state dot, goal, model label, place,
//! mark, time and cost. ↑↓ move, Enter opens the task's chat, `x` stops it.

use super::{Forward, Next, Open, Prev, show_chat};
use crate::model::tasks::{PlanRow, Task, TaskGroup, TasksModel};
use crate::model::{Note, RunState, Store, Surface};
use crate::parts::{Dot, Press, age, caps, mark, model_label, one_line, place, sp, status_dot, tick_for, ty, usd, with_key};
use crate::shell::keys::BackToInput;
use crate::source::{self, Outbox};
use crate::theme::{Theme, ThemeExt};
use gpui::{
    ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px, relative,
};
use j4n_proto::Control;
use j4n_wire::Client;
use std::time::Duration;

/// The fixed columns, after the dot (14) and the goal (the rest).
const DOT_W: f32 = 14.0;
const LABEL_W: f32 = 150.0;
const PLACE_W: f32 = 130.0;
const MARK_W: f32 = 150.0;
const TIME_W: f32 = 36.0;
const COST_W: f32 = 48.0;
/// The head line over the groups.
const HEAD_H: f32 = 34.0;
/// The head line adds up what the tasks started in the last day spent.
const DAY_MS: u64 = 86_400_000;
/// Rows are dense: 12 px type on 15 px lines.
pub(super) const ROW_LINE: f32 = 1.25;

pub struct TasksView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    chat_field: Option<FocusHandle>,
    scroll: ScrollHandle,
    fwd: Forward,
    want_focus: bool,
    /// The row last scrolled into view: a wheel scroll is not undone on the next draw.
    revealed: Option<String>,
    _subs: Vec<Subscription>,
}

impl TasksView {
    pub fn new(store: Entity<Store>, chat_field: Option<FocusHandle>, cx: &mut Context<TasksView>) -> TasksView {
        let fwd = Forward::new(Surface::Tasks, store.read(cx));
        let want_focus = fwd.shown(store.read(cx));
        let subs = vec![cx.observe(&store, |this: &mut TasksView, store, cx| {
            if this.fwd.came(store.read(cx)) {
                this.want_focus = true;
            }
            cx.notify();
        })];
        // A live time ticks every second while it is under a minute, every minute after.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |v, cx| {
                    let now = crate::now_ms();
                    let young = v.store.read(cx).tasks.list.iter().any(|t| TaskGroup::of(t.state) != TaskGroup::Done && tick_for(now.saturating_sub(t.started_ms)) == 1000);
                    if young {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        TasksView { store, focus: cx.focus_handle(), chat_field, scroll: ScrollHandle::new(), fwd, want_focus, revealed: None, _subs: subs }
    }

    /// The rows ↑↓ walk through, in the order drawn: Running, Waiting on you, then Done when it is open.
    fn walk(tasks: &TasksModel) -> Vec<String> {
        groups(tasks).into_iter().filter(|(g, _)| *g != TaskGroup::Done || tasks.view.done_open).flat_map(|(_, ts)| ts).map(|t| t.id.clone()).collect()
    }

    fn step(&mut self, by: isize, cx: &mut Context<TasksView>) {
        let mut ids = Self::walk(&self.store.read(cx).tasks);
        let at = self.store.read(cx).tasks.view.selected.as_ref().and_then(|id| ids.iter().position(|i| i == id));
        // ↓ past the last row open (or on none) opens Done, folded until then: its rows are reached by keys as by a click.
        let tasks = &self.store.read(cx).tasks;
        let at_end = ids.is_empty() || at == Some(ids.len() - 1);
        if by > 0 && at_end && !tasks.view.done_open && tasks.list.iter().any(|t| TaskGroup::of(t.state) == TaskGroup::Done) {
            // Done comes after the groups walked so far, so `at` still names the same row.
            self.store.update(cx, |s, _| s.tasks.view.done_open = true);
            ids = Self::walk(&self.store.read(cx).tasks);
        }
        if ids.is_empty() {
            return;
        }
        let to = match at {
            None if by > 0 => 0,
            None => ids.len() - 1,
            Some(at) => (at as isize + by).clamp(0, ids.len() as isize - 1) as usize,
        };
        self.select(&ids[to], cx);
    }

    fn select(&mut self, id: &str, cx: &mut Context<TasksView>) {
        let id = id.to_string();
        self.store.update(cx, |s, cx| {
            s.tasks.view.selected = Some(id);
            cx.notify();
        });
    }

    /// Enter: the task's chat; a task with no chat the app knows opens the Log on its rows.
    fn open(&mut self, window: &mut Window, cx: &mut Context<TasksView>) {
        let Some(id) = self.store.read(cx).tasks.view.selected.clone() else { return };
        let to_chat = self.store.update(cx, |s, cx| {
            let Some(task) = s.tasks.list.iter().find(|t| t.id == id).cloned() else { return false };
            let known = !task.chat.is_empty() && s.chats.list.iter().any(|c| c.id == task.chat);
            if known {
                show_chat(s, &task.chat);
            } else {
                s.log.view.kind.clear();
                s.log.view.find = task.id.clone();
                s.ui.surface = Surface::Log;
            }
            cx.notify();
            known
        });
        if to_chat && let Some(f) = &self.chat_field {
            window.focus(f);
        }
    }

    /// `x`: stop the task in focus (`control abort`); on a fixture the row is stopped in place.
    fn stop(&mut self, cx: &mut Context<TasksView>) {
        let s = self.store.read(cx);
        let Some(task) = s.tasks.view.selected.as_ref().and_then(|id| s.tasks.list.iter().find(|t| t.id == *id)).cloned() else { return };
        if TaskGroup::of(task.state) == TaskGroup::Done {
            return;
        }
        if cx.global::<Outbox>().is_live() {
            cx.global::<Outbox>().send(Client::Control { id: source::next_id(), task: task.id, control: Control::Abort });
            return;
        }
        self.store.update(cx, |s, cx| {
            if let Some(t) = s.tasks.list.iter_mut().find(|t| t.id == task.id) {
                t.state = RunState::Stopped;
                t.ended_ms = crate::now_ms();
            }
            s.shell.note = Some(Note { text: format!("stopped {} (a fixture: nothing was sent)", task.goal), bad: false });
            cx.notify();
        });
    }

    fn key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<TasksView>) {
        let k = &ev.keystroke;
        if k.key == "x" && !(k.modifiers.control || k.modifiers.alt || k.modifiers.platform) {
            self.stop(cx);
            cx.stop_propagation();
        }
    }

    /// A row that is not a task: the one switch (its word, what it turns on, the needs) or a plan or branch row, each action the
    /// core offers a button with its key.
    fn plan_row(&self, theme: &Theme, p: &PlanRow, n: usize, cx: &mut Context<TasksView>) -> Div {
        let t = &theme.t;
        let needs: Vec<String> = self.store.read(cx).packs.packs.iter().flat_map(|pk| pk.needs.iter().cloned()).collect();
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(sp::S10))
            .py(px(sp::S6))
            .px(px(sp::S12))
            .when(p.parent.is_some(), |r| r.pl(px(sp::S12 * 2.0)))
            .text_size(px(ty::ROW))
            .child(caps(t, &p.head))
            .child(one_line(p.words_with(&needs), (ty::ROW * ROW_LINE).round()).flex_1().text_color(t.text_muted));
        for (i, a) in p.actions.iter().enumerate() {
            let (intent, label) = (a.intent.clone(), a.label.clone());
            let key = if a.key == "enter" { "↵".to_string() } else { a.key.clone() };
            row = row.child(
                div()
                    .id(SharedString::from(format!("plan-{n}-{i}")))
                    .press(t)
                    .child(with_key(t, SharedString::from(a.label.clone()), key))
                    .on_click(cx.listener(move |this, _, _, cx| this.act(&intent, &label, cx))),
            );
        }
        row
    }

    /// A [`PlanRow`]'s action pressed: sent live; on a fixture said and not sent.
    fn act(&mut self, intent: &serde_json::Value, label: &str, cx: &mut Context<TasksView>) {
        let sent = super::client_of(intent);
        if let Some(c) = sent.filter(|_| cx.global::<Outbox>().is_live()) {
            cx.global::<Outbox>().send(c);
            return;
        }
        let text = format!("{label} (a fixture: nothing was sent)");
        self.store.update(cx, |s, cx| {
            s.shell.note = Some(Note { text, bad: false });
            cx.notify();
        });
    }

    fn row(&self, theme: &Theme, task: &Task, cols: Cols, selected: bool, now: u64, cx: &mut Context<TasksView>) -> Stateful<Div> {
        let t = &theme.t;
        let group = TaskGroup::of(task.state);
        let (ms, time_colour) = match group {
            TaskGroup::Running => (now.saturating_sub(task.started_ms), t.running),
            TaskGroup::Waiting => (now.saturating_sub(task.started_ms), t.warn),
            TaskGroup::Done => (task.ended_ms.saturating_sub(task.started_ms), t.text_muted),
        };
        let id = task.id.clone();
        let mut row = div()
            .id(SharedString::from(format!("task-{}", task.id)))
            .flex()
            .items_center()
            .gap(px(sp::S10))
            .py(px(sp::S6))
            .px(px(sp::S12))
            .border_t_1()
            .border_color(t.border_subtle)
            .text_size(px(ty::ROW))
            .press_on(t, selected)
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                this.select(&id, cx);
                window.focus(&this.focus);
                if ev.click_count() > 1 {
                    this.open(window, cx);
                }
            }));
        row = row.when(selected, |r| r.bg(t.selection));
        let done = group == TaskGroup::Done;
        // J4n's own helper (a read of a line, a card, a check): one dim line, what it was, on what, how long, what it cost
        if !task.helper.is_empty() {
            return row
                .text_color(t.text_muted)
                .child(div().w(px(DOT_W)).flex_none().child(status_dot(theme, SharedString::from(format!("dot-{}", task.id)), Dot::of(task.state), 6.0)))
                .child(div().flex_none().whitespace_nowrap().child(SharedString::from(task.helper_words(ms))))
                .child(div().flex_1().min_w(px(0.0)).truncate().text_color(t.text_faint).child(SharedString::from(task.line().to_string())));
        }
        let mut tail = div().w(px(MARK_W)).flex().flex_none().overflow_hidden();
        if let Some(m) = &task.mark {
            tail = tail.child(mark(theme, m));
        } else if !done && task.plan_left > 0 {
            // New, §Data "Done when, open count": `plan_left`.
            tail = tail.text_color(t.text_muted).child(SharedString::from(format!("{} left", task.plan_left)));
        }
        row.child(div().w(px(DOT_W)).flex_none().child(status_dot(theme, SharedString::from(format!("dot-{}", task.id)), Dot::of(task.state), 8.0)))
            .child(div().flex_1().min_w(px(0.0)).truncate().text_color(if done { t.text_muted } else { t.text }).child(SharedString::from(task.line().to_string())))
            .child(div().w(px(LABEL_W)).flex().flex_none().overflow_hidden().child(model_label(t, &task.by)))
            .when(cols.place, |r| r.child(div().w(px(PLACE_W)).flex().flex_none().overflow_hidden().child(place(t, &task.place))))
            .when(cols.mark, |r| r.child(tail))
            .child(div().w(px(TIME_W)).flex_none().flex().justify_end().text_color(time_colour).child(SharedString::from(age(ms))))
            .child(div().w(px(COST_W)).flex_none().flex().justify_end().text_color(t.text_muted).child(SharedString::from(usd(task.spent_micros))))
    }
}

/// The columns only some tasks fill: left out when no task has one (live rows carry no place and no mark yet).
#[derive(Clone, Copy)]
struct Cols {
    place: bool,
    mark: bool,
}

/// The tasks by group, in the order drawn; Done newest first.
fn groups(tasks: &TasksModel) -> Vec<(TaskGroup, Vec<&Task>)> {
    [TaskGroup::Running, TaskGroup::Waiting, TaskGroup::Done]
        .into_iter()
        .map(|g| {
            let mut ts: Vec<&Task> = tasks.group(g).collect();
            if g == TaskGroup::Done {
                ts.sort_by_key(|t| std::cmp::Reverse(t.ended_ms));
            }
            (g, ts)
        })
        .collect()
}

fn title(g: TaskGroup) -> &'static str {
    match g {
        TaskGroup::Running => "Running",
        TaskGroup::Waiting => "Waiting on you",
        TaskGroup::Done => "Done",
    }
}

impl Render for TasksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TasksView>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            window.focus(&self.focus);
        }
        let theme = cx.theme().clone();
        let t = theme.t;
        let now = crate::now_ms();
        let tasks = self.store.read(cx).tasks.clone();
        let cols = Cols { place: tasks.list.iter().any(|t| !t.place.label.is_empty()), mark: tasks.list.iter().any(|t| t.mark.is_some() || t.plan_left > 0) };
        let spent_day: u64 = tasks.list.iter().filter(|t| now.saturating_sub(t.started_ms) < DAY_MS).map(|t| t.spent_micros).sum();
        let selected = tasks.view.selected.clone();
        let helpers = tasks.helpers();
        // The key hints show only what a key would do now.
        let picked = selected.as_ref().and_then(|id| tasks.list.iter().find(|t| t.id == *id));
        let can_stop = picked.is_some_and(|t| TaskGroup::of(t.state) != TaskGroup::Done);

        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S12))
            .h(px(HEAD_H))
            .px(px(sp::S12))
            .text_size(px(ty::ROW))
            .text_color(t.text_muted)
            // The day's spend is left out while the screen is shared (`app.private`).
            .when(theme.private.shows_spend(), |d| d.child(SharedString::from(format!("{} in 24h", usd(spent_day)))))
            .child(div().flex_1())
            // J4n's own helpers are counted, and listed on a click
            .when(helpers > 0, |d| {
                d.child(
                    div()
                        .id("tasks-helpers")
                        .press(&t)
                        .child(SharedString::from(format!("{} {helpers} internal", if tasks.view.helpers { "▾" } else { "▸" })))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store.update(cx, |s, cx| {
                                s.tasks.view.helpers = !s.tasks.view.helpers;
                                cx.notify();
                            })
                        })),
                )
            })
            .when(can_stop, |d| d.child(with_key(&t, "stop", "x")))
            .when(picked.is_some(), |d| d.child(with_key(&t, "open", "↵")));

        let mut body = div().id("tasks-body").track_scroll(&self.scroll).flex().flex_col().flex_1().min_h(px(0.0)).overflow_y_scroll().pb(px(sp::S12));
        let mut at = 0usize;
        let mut reveal = None;
        for (n, p) in tasks.plan.iter().enumerate() {
            body = body.child(self.plan_row(&theme, p, n, cx));
        }
        if groups(&tasks).iter().all(|(_, ts)| ts.is_empty()) {
            body = body.child(div().p(px(sp::S12)).text_color(t.text_muted).child("No tasks yet: a line in a chat starts one."));
        }
        for (g, ts) in groups(&tasks) {
            if ts.is_empty() {
                continue;
            }
            let fold = g == TaskGroup::Done;
            let open = !fold || tasks.view.done_open;
            let mut header = div()
                .id(SharedString::from(format!("group-{}", title(g))))
                .flex()
                .items_center()
                .gap(px(sp::S6))
                .px(px(sp::S12))
                .pt(px(if at == 0 { sp::S8 } else { sp::S12 }))
                .pb(px(sp::S4))
                .child(caps(&t, &format!("{} · {}", title(g), ts.len())));
            if fold {
                header = header
                    .press(&t)
                    .child(div().text_size(px(ty::CAPS)).text_color(t.text_faint).child(if open { "▾" } else { "▸" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |s, cx| {
                            s.tasks.view.done_open = !s.tasks.view.done_open;
                            cx.notify();
                        })
                    }));
            }
            body = body.child(header);
            at += 1;
            if !open {
                continue;
            }
            for task in ts {
                let on = selected.as_deref() == Some(task.id.as_str());
                if on {
                    reveal = Some(at);
                }
                body = body.child(self.row(&theme, task, cols, on, now, cx));
                at += 1;
            }
        }
        if let Some(ix) = reveal
            && self.revealed != selected
        {
            self.scroll.scroll_to_item(ix);
        }
        self.revealed = selected;

        div()
            .key_context("Tasks")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &Prev, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open(window, cx)))
            // Esc: the shell closes what is open and hands the keys to the chat's field, which is not drawn here, so this
            // surface takes them back on its next draw.
            .on_action(cx.listener(|this, _: &BackToInput, _, cx| {
                this.want_focus = true;
                cx.notify();
                cx.propagate();
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_w(px(0.0))
            .line_height(relative(ROW_LINE))
            .when(!tasks.list.is_empty(), |d| d.child(head))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Store;
    use j4n_proto::Row;
    use j4n_wire::{Server, Topic};
    use serde_json::json;

    fn row(key: &str, data: serde_json::Value) -> Row {
        Row { key: key.into(), data: Some(data), ..Row::default() }
    }

    /// The live `tasks` topic fills the three groups, and a later delta moves a row between them.
    #[test]
    fn live_rows_fill_the_groups() {
        let mut s = Store::default();
        s.apply(Server::Rows {
            topic: Topic::Tasks,
            seq: 1,
            reset: true,
            rows: vec![
                row("t1", json!({"id": "t1", "state": "running", "doer": "claude", "model": "sonnet", "goal": "write the test", "spent_micros": 40000, "started_ms": 1})),
                row("t2", json!({"id": "t2", "state": "asking", "goal": "run compose"})),
                row("t3", json!({"id": "t3", "state": "settled", "goal": "review", "ended_ms": 9})),
            ],
            total: 3,
            from: 0,
            put: Vec::new(),
            drop: Vec::new(),
            order: None,
        });
        let n = |s: &Store, g| s.tasks.group(g).count();
        assert_eq!((n(&s, TaskGroup::Running), n(&s, TaskGroup::Waiting), n(&s, TaskGroup::Done)), (1, 1, 1));
        assert_eq!(s.tasks.list[0].by.agent, "claude");
        s.tasks.view.done_open = true;
        assert_eq!(TasksView::walk(&s.tasks), ["t1", "t2", "t3"]);
        s.apply(Server::Rows {
            topic: Topic::Tasks,
            seq: 2,
            reset: false,
            rows: Vec::new(),
            total: 0,
            from: 0,
            put: vec![row("t1", json!({"id": "t1", "state": "done", "goal": "write the test"}))],
            drop: Vec::new(),
            order: None,
        });
        assert_eq!((n(&s, TaskGroup::Running), n(&s, TaskGroup::Done)), (0, 2));
        assert!(s.tasks.view.done_open, "the view's state outlives a delta");
    }
}
