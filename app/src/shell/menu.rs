//! The top bar's model menu, at its right: what runs the chat in front, `● claude · opus · medium ▾`, with the accounts' usage beside it. The dot is
//! the link to J4n (green live, amber connecting, red down or the last thing the app sent refused; the tooltip says why), so a core that does not
//! answer is seen without reading the chat.
//!
//! Open, it lists every login of every program, each by its name (never an e-mail outside this open menu, and none while the screen is
//! shared), its models (a long list, pi's, is found by the field at the top) and the efforts its program takes. A pick is the app's own
//! `pick` and a reset its own `reset`: typed calls of J4n, never a line of the chat, and they work whatever else is set.

use crate::model::connect::{Login, LoginTone};
use crate::model::shell::ConnState;
use crate::model::{Group, Note, Store};
use crate::parts::{Press, TextField, find_box, plain_dot, r, sp, ty};
use crate::private::{self, Private};
use crate::theme::{Theme, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{AppContext, Focusable};
use gpui::{
    App, Corner, Div, Entity, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, anchored, deferred, div,
    px,
};

/// What `ui.runs_open` holds while the menu is open.
pub const OPEN: &str = "menu";
const MENU_W: f32 = 400.0;
/// The models a login shows with nothing typed in the field; the field finds the rest.
const SHOWN: usize = 8;

fn tone_colour(t: &Tokens, tone: LoginTone) -> Hsla {
    match tone {
        LoginTone::Good => t.ok,
        LoginTone::Bad => t.error,
        LoginTone::Dim => t.text_faint,
    }
}

/// The chat in front: its id, and the login, model and effort it runs on as far as J4n said.
struct Front {
    chat: String,
    program: String,
    model: String,
    login: Option<Login>,
    effort: String,
}

fn front(s: &Store) -> Front {
    let chat = s.chats.open(&s.ui.closed).nth(s.ui.tab).map(|c| c.id.clone()).unwrap_or_else(|| s.shell.thread.clone());
    let runs = s.chats.list.iter().find(|c| c.id == chat).and_then(|c| c.runs()).cloned().unwrap_or_default();
    let login = s
        .connect
        .logins
        .iter()
        .find(|l| !runs.login_id.is_empty() && l.id == runs.login_id)
        .or_else(|| s.connect.logins.iter().find(|l| l.program == runs.program && l.label == runs.login))
        .or_else(|| s.connect.logins.iter().find(|l| l.pinned))
        .cloned();
    let effort = s.settings.rows.iter().find(|r| r.key == "lane.effort").and_then(|r| r.value.as_str().map(String::from)).unwrap_or_default();
    Front { chat, program: runs.program, model: crate::model::short_model(&runs.model), login, effort }
}

/// The link's colour and what its tooltip says: the last refusal of what the app sent shows here too, until the note goes.
fn link(t: &Tokens, s: &Store, login: Option<&Login>) -> (Hsla, String) {
    let why = s.shell.conn.why.clone();
    match s.shell.conn.state {
        ConnState::Fixture => (t.text_faint, "a fixture: nothing is sent".into()),
        ConnState::Connecting => (t.warn, if why.is_empty() { "connecting to J4n".into() } else { why }),
        ConnState::NoServer | ConnState::Ended => (t.error, if why.is_empty() { "J4n is not answering".into() } else { why }),
        ConnState::Live => match (&s.shell.note, login) {
            (Some(Note { text, bad: true }), _) => (t.error, text.clone()),
            (_, Some(l)) if l.tone() == LoginTone::Bad => (t.error, format!("{}: {}", l.name_shown(), if l.reason.is_empty() { &l.shown_state } else { &l.reason })),
            _ => (t.ok, "J4n is live".into()),
        },
    }
}

/// The top bar's part: the chip, and the menu under it while open.
pub fn top(store: &Entity<Store>, find: &Entity<TextField>, theme: &Theme, cx: &App) -> Div {
    let t = theme.t;
    let s = store.read(cx);
    let f = front(s);
    let open = s.ui.runs_open.as_deref() == Some(OPEN);
    let (dot, why) = link(&t, s, f.login.as_ref());
    let usage = private::header_usage(&s.usage.accounts, theme.private);
    let what = [f.program.as_str(), f.model.as_str(), f.effort.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
    let (toggle, focus) = (store.clone(), find.clone());
    let chip = div()
        .id("model-menu")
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
        .tooltip(move |_, cx| cx.new(|_| super::Tip(why.clone().into())).into())
        .child(plain_dot(dot, 7.0))
        .child(div().text_color(t.text).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(if what.is_empty() { "pick a model".to_string() } else { what })))
        .when(!usage.is_empty(), |d| d.child(div().text_color(t.text_muted).min_w(px(0.0)).truncate().child(SharedString::from(usage))))
        .child(div().text_color(t.text_faint).child("▾"))
        .on_click(move |_, window, cx| {
            let opened = toggle.update(cx, |s, cx| {
                s.ui.runs_open = if s.ui.runs_open.as_deref() == Some(OPEN) { None } else { Some(OPEN.into()) };
                cx.notify();
                s.ui.runs_open.is_some()
            });
            // the find field takes the keys at once: typing a model's name finds it
            if opened {
                window.focus(&focus.focus_handle(cx));
            }
        });
    let mut anchor = div().relative().flex_none().min_w(px(0.0)).child(chip);
    if open {
        anchor = anchor.child(menu(store, find, &f, theme, cx));
    }
    anchor
}

fn menu(store: &Entity<Store>, find: &Entity<TextField>, f: &Front, theme: &Theme, cx: &App) -> Div {
    let (t, p) = (theme.t, theme.private);
    let s = store.read(cx);
    let query = find.read(cx).text().trim().to_lowercase();
    let close = store.clone();
    let mut list = div()
        .id("model-menu-list")
        .occlude()
        .flex()
        .flex_col()
        .w(px(MENU_W))
        .max_h(px(560.0))
        .overflow_y_scroll()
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
        .child(div().px(px(sp::S6)).py(px(sp::S4)).child(find_box(&t, find.clone(), false, MENU_W - 2.0 * sp::S12)));
    let logins: Vec<&Login> = s.connect.logins.iter().collect();
    if logins.is_empty() {
        list = list.child(div().px(px(sp::S6)).py(px(sp::S4)).text_size(px(ty::ROW)).text_color(t.text_muted).child("J4n has listed no login yet · Connect › Logins"));
    }
    let current = f.login.as_ref().map(|l| l.id.clone()).unwrap_or_default();
    for (nth, l) in logins.iter().enumerate() {
        let here = l.id == current;
        let models: Vec<&String> = l.models.iter().filter(|m| query.is_empty() || m.to_lowercase().contains(&query) || l.name_shown().to_lowercase().contains(&query)).collect();
        if !query.is_empty() && models.is_empty() && !l.name_shown().to_lowercase().contains(&query) {
            continue;
        }
        list = list.child(login_head(store, l, nth + 1, here, f, p, &t));
        let max = if query.is_empty() { SHOWN } else { 40 };
        let mut row = div().flex().flex_wrap().gap(px(sp::S4)).pl(px(sp::S16)).pr(px(sp::S6)).pb(px(sp::S4)).text_size(px(ty::ROW));
        for m in models.iter().take(max) {
            let on = here && same_model(m, &f.model);
            row = row.child(word(store, &f.chat, ("model", nth * 1000 + l.models.iter().position(|x| x == *m).unwrap_or(0)), m, on, &l.id, m, "", &t));
        }
        if models.len() > max {
            row = row.child(div().text_color(t.text_faint).child(SharedString::from(format!("{} more · type to find", models.len() - max))));
        }
        list = list.child(row);
        if here && !l.efforts.is_empty() {
            let mut efforts = div().flex().flex_wrap().items_center().gap(px(sp::S4)).pl(px(sp::S16)).pr(px(sp::S6)).pb(px(sp::S6)).text_size(px(ty::ROW)).child(div().text_color(t.text_faint).child("thinks"));
            for (n, e) in l.efforts.iter().enumerate() {
                efforts = efforts.child(word(store, &f.chat, ("effort", n), e, *e == f.effort, &l.id, "", e, &t));
            }
            list = list.child(efforts);
        }
    }
    list = list.child(footer(store, f, theme));
    div().absolute().top(px(28.0)).right_0().child(deferred(anchored().anchor(Corner::TopRight).snap_to_window_with_margin(px(sp::S8)).child(list)).with_priority(1))
}

/// A login's own row: its dot, its name, and in the open menu its plan and e-mail while the screen is not shared; a click runs the chat on it.
fn login_head(store: &Entity<Store>, l: &Login, nth: usize, here: bool, f: &Front, p: Private, t: &Tokens) -> gpui::Stateful<Div> {
    let (title, facts) = private::login_words(l, nth, p);
    let facts = facts.into_iter().take(2).collect::<Vec<_>>().join(" · ");
    let (store, id, chat) = (store.clone(), l.id.clone(), f.chat.clone());
    div()
        .id(SharedString::from(format!("menu-login-{}", l.id)))
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .mt(px(sp::S4))
        .h(px(28.0))
        .px(px(sp::S6))
        .rounded(px(r::BUTTON))
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .when(here, |d| d.bg(t.selection))
        .press_on(t, here)
        .child(plain_dot(tone_colour(t, l.tone()), 6.0))
        .child(div().flex_none().text_color(t.text).font_weight(if here { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(SharedString::from(title)))
        .child(div().flex_none().text_color(t.text_faint).child(SharedString::from(l.program.clone())))
        .when(!facts.is_empty(), |d| d.child(div().min_w(px(0.0)).truncate().text_color(t.text_muted).child(SharedString::from(facts))))
        .child(div().flex_1())
        .child(div().flex_none().text_color(if l.tone() == LoginTone::Dim { t.text_muted } else { tone_colour(t, l.tone()) }).child(SharedString::from(l.shown_state.clone())))
        .on_click(move |_, _, cx| pick(&store, &chat, &id, "", "", cx))
}

/// A model or an effort, one press away.
#[allow(clippy::too_many_arguments)]
fn word(store: &Entity<Store>, chat: &str, key: (&'static str, usize), shown: &str, on: bool, login: &str, model: &str, effort: &str, t: &Tokens) -> gpui::Stateful<Div> {
    let (store, chat, login, model, effort) = (store.clone(), chat.to_string(), login.to_string(), model.to_string(), effort.to_string());
    div()
        .id(key)
        .px(px(sp::S6))
        .rounded(px(r::BUTTON))
        .text_color(if on { t.text } else { t.text_muted })
        .when(on, |d| d.bg(t.selection).font_weight(FontWeight::SEMIBOLD))
        .press_with(t, |d| d.text_color(t.text))
        .child(SharedString::from(shown.to_string()))
        .on_click(move |_, _, cx| pick(&store, &chat, &login, &model, &effort, cx))
}

fn footer(store: &Entity<Store>, f: &Front, theme: &Theme) -> Div {
    let t = theme.t;
    let item = |id: &'static str, label: String| div().id(id).text_color(t.text_muted).press_with(&t, |d| d.text_color(t.text)).child(SharedString::from(label));
    let (fresh, clear, all) = (store.clone(), store.clone(), store.clone());
    let (c1, c2) = (f.chat.clone(), f.chat.clone());
    let sharing = theme.private;
    div()
        .flex()
        .items_center()
        .gap(px(sp::S12))
        .mt(px(sp::S6))
        .px(px(sp::S6))
        .pt(px(sp::S6))
        .border_t_1()
        .border_color(t.border_subtle)
        .text_size(px(ty::ROW))
        .child(item("menu-new", "New session".into()).on_click(move |_, _, cx| reset(&fresh, &c1, false, cx)))
        .child(item("menu-clear", "Clear chat".into()).on_click(move |_, _, cx| reset(&clear, &c2, true, cx)))
        .child(div().flex_1())
        .child(item("menu-sharing", format!("sharing {}", sharing.name())).on_click(|_, _, cx| {
            let theme = cx.global_mut::<Theme>();
            theme.private = if theme.private == Private::Off { Private::On } else { Private::Off };
            private::set_shown(theme.private);
            cx.refresh_windows();
        }))
        .child(item("menu-all", "All logins →".into()).on_click(move |_, _, cx| {
            all.update(cx, |s, cx| {
                s.ui.runs_open = None;
                s.go(Group::Connect);
                cx.notify();
            });
        }))
}

/// A pick: the chat runs on `login`, with `model` and `effort` when given. In a fixture the chat's runs change in place.
fn pick(store: &Entity<Store>, chat: &str, login: &str, model: &str, effort: &str, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.ui.runs_open = None;
        cx.notify();
    });
    let args = vec![login.to_string(), model.to_string(), effort.to_string()];
    let sent = chat.to_string();
    let (chat, login, model, effort) = (chat.to_string(), login.to_string(), model.to_string(), effort.to_string());
    crate::source::run_in(store, &sent, "pick", args, cx, move |s| {
        let found = s.connect.logins.iter().find(|l| l.id == login).cloned();
        if let Some(l) = &found {
            let c = s.chats.by_id_mut(&chat);
            if let Some(r) = c.here_runs.as_mut().or(c.runs.as_mut()) {
                (r.program, r.login, r.login_id) = (l.program.clone(), l.label.clone(), l.id.clone());
                if !model.is_empty() {
                    r.model = model.clone();
                }
            }
        }
        if !effort.is_empty()
            && let Some(row) = s.settings.rows.iter_mut().find(|r| r.key == "lane.effort")
        {
            row.value = serde_json::json!(effort);
        }
        s.shell.note = Some(Note { text: "picked (a fixture: nothing was sent)".into(), bad: false });
    });
}

/// A new session for the chat in front, and with `clear` its rows cleared: works while the chat runs and whatever the settings say.
fn reset(store: &Entity<Store>, chat: &str, clear: bool, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.ui.runs_open = None;
        cx.notify();
    });
    let args = if clear { vec!["clear".to_string()] } else { Vec::new() };
    let sent = chat.to_string();
    let chat = chat.to_string();
    crate::source::run_in(store, &sent, "reset", args, cx, move |s| {
        if clear {
            s.chats.by_id_mut(&chat).turns.clear();
        }
        s.shell.note = Some(Note { text: format!("{} (a fixture: nothing was sent)", if clear { "cleared" } else { "a new session" }), bad: false });
    });
}

/// Whether the listed model `listed` is the one the chat runs on, said short (`opus 5.5`): a list may name the family only (`opus`).
fn same_model(listed: &str, running: &str) -> bool {
    let short = crate::model::short_model(listed);
    !running.is_empty() && (short == running || running.strip_prefix(short.as_str()).is_some_and(|rest| rest.starts_with(' ')))
}

impl Login {
    /// What the menu and the link's tooltip call it: its name, else its label, else its id.
    pub fn name_shown(&self) -> &str {
        [&self.name, &self.label, &self.id].into_iter().find(|t| !t.is_empty()).map(String::as_str).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::same_model;

    #[test]
    fn the_model_a_chat_runs_on_is_marked_whether_the_list_names_it_whole_or_by_its_family() {
        assert!(same_model("claude-opus-5-5", "opus 5.5"));
        assert!(same_model("opus", "opus 5.5"));
        assert!(same_model("deepseek/v4", "deepseek/v4"));
        assert!(!same_model("opus", "opusx"));
        assert!(!same_model("sonnet", "opus 5.5"));
        assert!(!same_model("opus", ""));
    }
}
