//! The Tasks panel: what runs and what waits on you, one line each, beside the chat. A click opens the task's chat; `all
//! tasks ▸` opens the Tasks surface, which keeps the done ones.

use super::show_chat;
use crate::model::tasks::{Task, TaskGroup};
use crate::model::{Store, Surface};
use crate::parts::{Dot, Press, age, caps, empty_state, sp, status_dot, ty};
use crate::theme::{Theme, ThemeExt};
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, px,
};

const ROW_H: f32 = 26.0;
const TIME_W: f32 = 44.0;

pub struct TasksPanel {
    store: Entity<Store>,
    pub focus: FocusHandle,
    _watch: Subscription,
}

impl TasksPanel {
    pub fn new(store: Entity<Store>, cx: &mut Context<TasksPanel>) -> TasksPanel {
        let watch = cx.observe(&store, |_, _, cx| cx.notify());
        TasksPanel { store, focus: cx.focus_handle(), _watch: watch }
    }
}

/// A task's line: its dot, its goal cut with `…`, and how long it has run.
fn row(theme: &Theme, task: &Task, now: u64, store: &Entity<Store>) -> impl IntoElement {
    let t = &theme.t;
    let colour = if TaskGroup::of(task.state) == TaskGroup::Waiting { t.warn } else { t.running };
    let (store, id, chat) = (store.clone(), task.id.clone(), task.chat.clone());
    div()
        .id(SharedString::from(format!("panel-task-{}", task.id)))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S8))
        .h(px(ROW_H))
        .px(px(sp::S12))
        .text_size(px(ty::ROW))
        .press(t)
        .child(status_dot(theme, SharedString::from(format!("panel-dot-{}", task.id)), Dot::of(task.state), 6.0))
        .child(div().flex_1().min_w(px(0.0)).truncate().child(SharedString::from(task.line().to_string())))
        .when(task.started_ms > 0, |d| {
            d.child(div().w(px(TIME_W)).flex_none().flex().justify_end().text_color(colour).child(SharedString::from(age(now.saturating_sub(task.started_ms)))))
        })
        .on_click(move |_, _, cx| {
            store.update(cx, |s, cx| {
                if !chat.is_empty() && s.chats.list.iter().any(|c| c.id == chat) {
                    show_chat(s, &chat);
                } else {
                    s.log.view.kind.clear();
                    s.log.view.find = id.clone();
                    s.ui.surface = Surface::Log;
                }
                cx.notify();
            })
        })
}

impl Render for TasksPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<TasksPanel>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let s = self.store.read(cx);
        let now = crate::now_ms();
        let running: Vec<&Task> = s.tasks.group(TaskGroup::Running).collect();
        let waiting: Vec<&Task> = s.tasks.group(TaskGroup::Waiting).collect();
        let done = s.tasks.group(TaskGroup::Done).count();
        let store = self.store.clone();
        let all = div()
            .id("panel-all-tasks")
            .flex_none()
            .px(px(sp::S12))
            .py(px(sp::S6))
            .text_size(px(ty::ROW))
            .text_color(t.text_muted)
            .press_with(&t, |d| d.text_color(t.text))
            .child(SharedString::from(all_words(done)))
            .on_click(move |_, _, cx| {
                store.update(cx, |s, cx| {
                    s.ui.surface = Surface::Tasks;
                    cx.notify();
                })
            });
        let root = div().id("tasks-panel").key_context("TasksPanel").track_focus(&self.focus).size_full().flex().flex_col().overflow_y_scroll();
        if running.is_empty() && waiting.is_empty() {
            return root.child(empty_state(&t, "Nothing runs now.", None)).when(done > 0, |d| d.child(all));
        }
        let group = |name: &str, tasks: &[&Task]| {
            div()
                .flex()
                .flex_col()
                .child(div().px(px(sp::S12)).pt(px(sp::S10)).pb(px(sp::S4)).child(caps(&t, name)))
                .children(tasks.iter().map(|task| row(&theme, task, now, &self.store)))
        };
        root.when(!running.is_empty(), |d| d.child(group("Running", &running)))
            .when(!waiting.is_empty(), |d| d.child(group("Waiting on you", &waiting)))
            .child(all)
    }
}

/// The way to the Tasks page, with what it holds that the dock does not show: `all tasks · 7 done ▸`.
fn all_words(done: usize) -> String {
    if done == 0 { "all tasks ▸".into() } else { format!("all tasks · {done} done ▸") }
}

#[cfg(test)]
mod tests {
    /// The dock lists what runs; the done ones are counted on its way to the Tasks page, so an empty dock does not read as
    /// no task at all.
    #[test]
    fn the_dock_counts_the_done_on_its_way_to_the_tasks_page() {
        assert_eq!(super::all_words(7), "all tasks · 7 done ▸");
        assert_eq!(super::all_words(0), "all tasks ▸");
    }
}
