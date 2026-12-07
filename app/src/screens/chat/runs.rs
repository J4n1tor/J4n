//! The chat header: what runs the chat in four parts, `program · model · paid · login`, with the login's dot. A click opens the
//! logins of that program, each with where it stands; a pick runs the project on it (`:login use <id>`). Under them, how hard a
//! line is thought on (`lane.effort`), which the next line takes.

use super::ChatView;
use crate::model::connect::{Login, LoginTone, login_row};
use crate::model::{Group, Note, Runs, Store};
use crate::parts::{Press, caps, plain_dot, r, sp, ty};
use crate::private::Private;
use crate::theme::{ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Corner, Div, Entity, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    anchored, deferred, div, px,
};

/// The picker's width.
const PICKER_W: f32 = 340.0;

/// The logins of the program that runs the chat. The one whose label is the chat's login is the one it runs on.
fn of_program(logins: &[Login], runs: &Runs) -> Vec<Login> {
    logins.iter().filter(|l| l.program == runs.program).cloned().collect()
}

fn tone_colour(t: &Tokens, tone: LoginTone) -> Hsla {
    match tone {
        LoginTone::Good => t.ok,
        LoginTone::Bad => t.error,
        LoginTone::Dim => t.text_faint,
    }
}

/// The header row of chat `id`: the chip at the right, and the picker under it when open. None while nothing says what runs it.
pub(super) fn header(view: &ChatView, id: &str, cx: &mut Context<ChatView>) -> Option<Div> {
    let theme = cx.theme().clone();
    let t = theme.t;
    let s = view.store.read(cx);
    let runs = s.chats.list.iter().find(|c| c.id == id)?.runs()?.clone();
    let open = s.ui.runs_open.as_deref() == Some(id);
    let logins = of_program(&s.connect.logins, &runs);
    let dot = logins.iter().find(|l| l.label == runs.login).map_or(t.text_faint, |l| tone_colour(&t, l.tone()));
    let rest = runs.rest(theme.private);
    let effort = s.settings.rows.iter().find(|r| r.key == "lane.effort").and_then(|r| r.value.as_str().map(String::from));
    let chat = id.to_string();
    let chip = div()
        .id("runs-chip")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .h(px(24.0))
        .px(px(sp::S8))
        .border_1()
        .border_color(if open { t.focus } else { t.border_subtle })
        .rounded(px(r::BUTTON))
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .press_with(&t, |d| d.bg(t.selection))
        .child(plain_dot(dot, 6.0))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(SharedString::from(runs.program.clone())))
        .when(!rest.is_empty(), |d| d.child(div().text_color(t.text_muted).child(SharedString::from(rest))))
        .child(div().text_color(t.text_faint).child("▾"))
        .on_click(cx.listener(move |this, _, _, cx| {
            let chat = chat.clone();
            this.store.update(cx, |s, cx| {
                s.ui.runs_open = if s.ui.runs_open.as_deref() == Some(chat.as_str()) { None } else { Some(chat) };
                cx.notify();
            });
        }));
    let mut anchor = div().relative().flex_none().child(chip);
    if open {
        anchor = anchor.child(picker(view, id, &runs, &logins, effort.as_deref(), theme.private, &t));
    }
    Some(div().flex().flex_none().items_center().justify_end().px(px(sp::S16)).pt(px(sp::S8)).child(anchor))
}

/// The open list: the program's logins, each with its dot, title and where it stands; the one the chat runs on is marked.
fn picker(view: &ChatView, id: &str, runs: &Runs, logins: &[Login], effort: Option<&str>, p: Private, t: &Tokens) -> Div {
    let store = view.store.clone();
    let close = store.clone();
    let mut list = div()
        .id("runs-picker")
        .occlude()
        .flex()
        .flex_col()
        .w(px(PICKER_W))
        .p(px(sp::S6))
        .gap(px(sp::S2))
        .bg(t.overlay)
        .border_1()
        .border_color(t.border_strong)
        .rounded(px(r::CARD))
        .shadow_lg()
        .on_mouse_down_out(move |_, _, cx| {
            close.update(cx, |s, cx| {
                s.ui.runs_open = None;
                cx.notify();
            });
        })
        .child(div().px(px(sp::S6)).py(px(sp::S4)).child(caps(t, "run this project on")));
    if logins.is_empty() {
        list = list.child(div().px(px(sp::S6)).py(px(sp::S4)).text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(format!("J4n has listed no login of {} yet", runs.program))));
    }
    for (nth, l) in logins.iter().enumerate() {
        let row = login_row(l, nth + 1, p, 0, &|c| c.to_string());
        let current = l.label == runs.login;
        let plan = if p == Private::Off && !l.plan.is_empty() { l.plan.clone() } else { String::new() };
        let (store, login, chat) = (store.clone(), l.clone(), id.to_string());
        list = list.child(
            div()
                .id(SharedString::from(format!("runs-{}", l.id)))
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .h(px(28.0))
                .px(px(sp::S6))
                .rounded(px(r::BUTTON))
                .text_size(px(ty::ROW))
                .whitespace_nowrap()
                .when(current, |d| d.bg(t.selection))
                .press_on(t, current)
                .child(plain_dot(tone_colour(t, row.tone), 6.0))
                .child(div().flex_none().text_color(t.text).when(current, |d| d.font_weight(FontWeight::SEMIBOLD)).child(SharedString::from(row.title.clone())))
                .when(!plan.is_empty(), |d| d.child(div().flex_none().text_color(t.text_muted).child(SharedString::from(plan))))
                .child(div().flex_1())
                .child(div().flex_none().text_color(if row.tone == LoginTone::Dim { t.text_muted } else { tone_colour(t, row.tone) }).child(SharedString::from(row.state.clone())))
                .on_click(move |_, _, cx| pick(&store, &login, &chat, cx)),
        );
    }
    list = list.child(effort_row(&store, effort, t));
    let to_all = store.clone();
    list = list.child(
        div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .mt(px(sp::S4))
            .px(px(sp::S6))
            .pt(px(sp::S6))
            .border_t_1()
            .border_color(t.border_subtle)
            .text_size(px(ty::ROW))
            .child(div().text_color(t.text_faint).child("for the whole project"))
            .child(div().flex_1())
            .child(
                div()
                    .id("runs-all")
                    .text_color(t.text_muted)
                    .press_with(t, |d| d.text_color(t.text))
                    .child("All logins")
                    .on_click(move |_, _, cx| {
                        to_all.update(cx, |s, cx| {
                            s.ui.runs_open = None;
                            s.go(Group::Connect);
                            cx.notify();
                        });
                    }),
            ),
    );
    div().absolute().top(px(28.0)).right_0().child(deferred(anchored().anchor(Corner::TopRight).snap_to_window_with_margin(px(sp::S8)).child(list)).with_priority(1))
}

/// A login picked: the project runs on it, as the row's own `use` says. In a fixture the chat's login changes in place.
fn pick(store: &Entity<Store>, login: &Login, chat: &str, cx: &mut gpui::App) {
    store.update(cx, |s, cx| {
        s.ui.runs_open = None;
        cx.notify();
    });
    let Some((command, args)) = login.act("use") else { return };
    let (label, id, chat, line) = (login.label.clone(), login.id.clone(), chat.to_string(), format!(":{command} {}", args.join(" ")));
    let program = login.program.clone();
    crate::source::run(store, &command, args, cx, move |s| {
        for l in s.connect.logins.iter_mut().filter(|l| l.program == program) {
            l.pinned = l.id == id;
        }
        let c = s.chats.by_id_mut(&chat);
        if let Some(r) = c.here_runs.as_mut().or(c.runs.as_mut()) {
            r.login = label;
        }
        s.shell.note = Some(Note { text: format!("{line} (a fixture: nothing was sent)"), bad: false });
    });
}

/// The efforts the header offers: the setting takes `xhigh` and `max` too, on the Settings page.
const EFFORTS: [&str; 3] = ["low", "medium", "high"];

/// How hard the doer thinks on a line: the setting `lane.effort`, one press away. The next line takes it; a chat keeps its session.
fn effort_row(store: &Entity<Store>, now: Option<&str>, t: &Tokens) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(sp::S6))
        .mt(px(sp::S4))
        .px(px(sp::S6))
        .pt(px(sp::S6))
        .border_t_1()
        .border_color(t.border_subtle)
        .text_size(px(ty::ROW))
        .child(div().text_color(t.text_faint).child("thinks"))
        .child(div().flex_1());
    for e in EFFORTS {
        let on = now == Some(e);
        let store = store.clone();
        row = row.child(
            div()
                .id(SharedString::from(format!("effort-{e}")))
                .px(px(sp::S6))
                .rounded(px(r::BUTTON))
                .text_color(if on { t.text } else { t.text_muted })
                .when(on, |d| d.bg(t.selection).font_weight(FontWeight::SEMIBOLD))
                .press_with(t, |d| d.text_color(t.text))
                .child(e)
                .on_click(move |_, _, cx| crate::screens::settings::set(&store, "lane.effort", serde_json::json!(e), cx)),
        );
    }
    row
}
