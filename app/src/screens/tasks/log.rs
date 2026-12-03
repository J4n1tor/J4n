//! The Log, L1: the stream, one line per event (seq 44 · age 40 · kind 96 · text, 12 px, padding 5 12), kind chips on
//! top, `/` finds. A row opens its raw `data` in mono under it on `sunken`. The list is virtual and stays at the bottom while new
//! events come.

use super::list::ROW_LINE;
use super::{Forward, Next, Open, Prev};
use crate::model::tasks::{LogRow, LogView as LogState};
use crate::model::{Store, Surface};
use crate::parts::{MONO_FONT, PageKey, Press, TextField, age, chip, find_box, page_list, r, sp, ty, with_key};
use crate::shell::keys::BackToInput;
use crate::theme::{ThemeExt, Tokens};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, Hsla, InteractiveElement, IntoElement, KeyDownEvent, ListAlignment,
    ListState, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, list,
    prelude::FluentBuilder, px, relative,
};
use std::rc::Rc;

const SEQ_W: f32 = 44.0;
const AGE_W: f32 = 40.0;
const KIND_W: f32 = 96.0;
/// The raw data sits under the kind column: padding 12, seq 44, age 40 and two gaps of 10.
const RAW_LEFT: f32 = sp::S12 + SEQ_W + AGE_W + 2.0 * sp::S10;
const FIND_W: f32 = 220.0;
/// How far past the visible rows the list lays out, so a fast scroll does not show a gap.
const OVERDRAW: f32 = 400.0;

pub struct LogView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    find: Entity<TextField>,
    /// The find field is shown (it also stays while it holds words).
    finding: bool,
    list: ListState,
    /// The rows that pass the chip and the find, as indices into the store's events, and their seqs.
    shown: Rc<Vec<usize>>,
    seqs: Vec<u64>,
    fwd: Forward,
    want_focus: bool,
    _subs: Vec<Subscription>,
}

impl LogView {
    pub fn new(store: Entity<Store>, cx: &mut Context<LogView>) -> LogView {
        let words = store.read(cx).log.view.find.clone();
        let find = cx.new(|cx| {
            let mut f = TextField::new("a word, a seq, a task", cx);
            f.set_text(words, cx);
            f
        });
        let fwd = Forward::new(Surface::Log, store.read(cx));
        let want_focus = fwd.shown(store.read(cx));
        let subs = vec![
            cx.observe(&store, |this: &mut LogView, store, cx| {
                if this.fwd.came(store.read(cx)) {
                    this.want_focus = true;
                }
                let words = store.read(cx).log.view.find.clone();
                if this.find.read(cx).text() != words {
                    this.find.update(cx, |f, cx| f.set_text(words, cx));
                }
                this.refresh(cx);
                cx.notify();
            }),
            cx.observe(&find, |this: &mut LogView, find, cx| {
                let words = find.read(cx).text().to_string();
                if this.store.read(cx).log.view.find != words {
                    this.store.update(cx, |s, cx| {
                        s.log.view.find = words;
                        cx.notify();
                    });
                }
            }),
        ];
        let mut view = LogView {
            store,
            focus: cx.focus_handle(),
            find,
            finding: false,
            list: ListState::new(0, ListAlignment::Bottom, px(OVERDRAW)),
            shown: Rc::new(Vec::new()),
            seqs: Vec::new(),
            fwd,
            want_focus,
            _subs: subs,
        };
        view.refresh(cx);
        view
    }

    /// Filters the events again; new rows at the end are added to the list, any other change resets it.
    fn refresh(&mut self, cx: &mut Context<LogView>) {
        let log = &self.store.read(cx).log;
        let shown: Vec<usize> = log.events.iter().enumerate().filter(|(_, e)| e.shows(&log.view)).map(|(n, _)| n).collect();
        let seqs: Vec<u64> = shown.iter().map(|&n| log.events[n].seq).collect();
        if seqs != self.seqs {
            // At the Log's cap the oldest rows go as new ones come: the rows still held start the new list.
            let capped = log.events.len() >= crate::model::tasks::LOG_CAP;
            let gone = seqs.first().filter(|_| capped).and_then(|first| self.seqs.binary_search(first).ok()).unwrap_or(0);
            let kept = &self.seqs[gone.min(self.seqs.len())..];
            if !kept.is_empty() && seqs.len() >= kept.len() && seqs.starts_with(kept) {
                // Splices, not a new list: what the operator scrolled to stays in view, and only new rows are measured.
                if gone > 0 {
                    self.list.splice(0..gone, 0);
                }
                let (old, new) = (kept.len(), seqs.len());
                if new > old {
                    self.list.splice(old..old, new - old);
                }
            } else {
                // The whole stream stays at its newest end; what a chip or a find picked reads from the top.
                let filtered = !log.view.kind.is_empty() || !log.view.find.trim().is_empty();
                self.list = ListState::new(seqs.len(), if filtered { ListAlignment::Top } else { ListAlignment::Bottom }, px(OVERDRAW));
            }
        }
        self.shown = Rc::new(shown);
        self.seqs = seqs;
    }

    fn state(&self, cx: &Context<LogView>) -> LogState {
        self.store.read(cx).log.view.clone()
    }

    fn set(&mut self, cx: &mut Context<LogView>, f: impl FnOnce(&mut LogState)) {
        self.store.update(cx, |s, cx| {
            f(&mut s.log.view);
            cx.notify();
        });
    }

    fn step(&mut self, by: isize, cx: &mut Context<LogView>) {
        if self.seqs.is_empty() {
            return;
        }
        let at = self.state(cx).selected.and_then(|seq| self.seqs.iter().position(|s| *s == seq));
        let last = self.seqs.len() as isize - 1;
        let to = match at {
            None if by > 0 => 0,
            None => last,
            Some(at) => (at as isize + by).clamp(0, last),
        } as usize;
        let seq = self.seqs[to];
        self.set(cx, |v| v.selected = Some(seq));
        self.list.scroll_to_reveal_item(to);
    }

    /// Opens or closes a row's raw data; the rows whose height changed are measured again.
    fn toggle(&mut self, seq: u64, cx: &mut Context<LogView>) {
        let before = self.state(cx).open;
        let now = if before == Some(seq) { None } else { Some(seq) };
        self.set(cx, |v| {
            v.open = now;
            v.selected = Some(seq);
        });
        for seq in [before, now].into_iter().flatten() {
            if let Some(ix) = self.seqs.iter().position(|s| *s == seq) {
                self.list.splice(ix..ix + 1, 1);
            }
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<LogView>) {
        if self.find.focus_handle(cx).is_focused(window) {
            // Enter in the find keeps the words and hands the keys back to the rows.
            window.focus(&self.focus);
            return;
        }
        if let Some(seq) = self.state(cx).selected {
            self.toggle(seq, cx);
        }
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<LogView>) {
        let k = &ev.keystroke;
        // PageUp, PageDown, Home and End move the rows (the find field keeps Home and End for its caret).
        if let Some(key) = PageKey::of(k) {
            page_list(&self.list, key);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if k.key == "/" && !(k.modifiers.control || k.modifiers.alt || k.modifiers.platform) {
            self.finding = true;
            window.focus(&self.find.focus_handle(cx));
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Esc in the find: the words go, the field closes, the rows have the keys again.
    fn leave_find(&mut self, window: &mut Window, cx: &mut Context<LogView>) {
        self.finding = false;
        self.find.update(cx, |f, cx| f.set_text("", cx));
        self.set(cx, |v| v.find.clear());
        window.focus(&self.focus);
    }

    /// The families of the kinds in the Log, in the order they first came.
    fn families(&self, cx: &Context<LogView>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in &self.store.read(cx).log.events {
            let f = e.family();
            if !f.is_empty() && !out.iter().any(|o| o == f) {
                out.push(f.to_string());
            }
        }
        out
    }
}

/// A kind that needs the operator (`warn`) or failed (`error`); the rest are `text_muted`.
/// The kind is read by its dot-separated words, so `task.settled` is not an `ask`.
fn kind_colour(t: &Tokens, kind: &str) -> Hsla {
    let has = |words: &[&str]| kind.split('.').any(|k| words.iter().any(|w| k.starts_with(w)));
    if has(&["fail", "error", "tamper", "deny", "refuse"]) {
        t.error
    } else if has(&["ask", "hold", "held", "stuck"]) {
        t.warn
    } else {
        t.text_muted
    }
}

/// The line of an event with no words: its data as one line of JSON. The Gate's verdict says what it came to first,
/// `block shell · push-is-yours: pushing is yours · git push`, so a long line of the doer's is cut, not the verdict; a hold
/// says its reason.
fn data_line(kind: &str, data: Option<&serde_json::Value>) -> String {
    let Some(d) = data else { return String::new() };
    let word = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or_default();
    if kind == "gate.verdict" && !word("verdict").is_empty() {
        return [format!("{} {}", word("verdict"), word("verb")).trim().to_string(), word("why").to_string(), word("target").to_string()]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
    }
    // the hold at a stop says why it held, not its data
    if kind == "run.held" && !word("reason").is_empty() {
        let at = if word("at").is_empty() { "stop" } else { word("at") };
        return crate::model::flat(&format!("held at its {at}: {}", word("reason")));
    }
    d.to_string()
}

/// One event: the line, and under it the raw data when the row is open.
fn row(t: &Tokens, e: &LogRow, open: bool, selected: bool, now: u64, view: WeakEntity<LogView>) -> AnyElement {
    let seq = e.seq;
    let text = if !e.text.is_empty() { e.text.clone() } else { data_line(&e.kind, e.data.as_ref()) };
    let block = e.kind == "gate.verdict" && e.data.as_ref().and_then(|d| d.get("verdict")).and_then(|v| v.as_str()) == Some("block");
    let line = div()
        .flex()
        .items_center()
        .gap(px(sp::S10))
        .py(px(sp::S6))
        .px(px(sp::S12))
        .child(div().w(px(SEQ_W)).flex_none().text_color(t.text_faint).child(SharedString::from(seq.to_string())))
        .child(div().w(px(AGE_W)).flex_none().text_color(t.text_faint).child(SharedString::from(age(now.saturating_sub(e.at_ms)))))
        .child(div().w(px(KIND_W)).flex_none().truncate().text_color(kind_colour(t, &e.kind)).child(SharedString::from(e.kind.clone())))
        .child(div().flex_1().min_w(px(0.0)).truncate().text_color(if block { t.error } else if e.text.is_empty() { t.text_faint } else { t.text }).child(SharedString::from(text)));
    let mut el = div()
        .id(("log-row", seq as usize))
        .w_full()
        .flex()
        .flex_col()
        .text_size(px(ty::ROW))
        .press_on(t, selected)
        .on_click(move |_, window, cx| {
            view.update(cx, |v, cx| {
                v.toggle(seq, cx);
                window.focus(&v.focus);
            })
            .ok();
        })
        .child(line);
    el = el.when(selected, |d| d.bg(t.selection));
    if open {
        let raw = match &e.data {
            Some(d) => serde_json::to_string_pretty(d).unwrap_or_default(),
            None => "no data".to_string(),
        };
        el = el.child(
            div()
                .ml(px(RAW_LEFT))
                .mr(px(sp::S12))
                .mt(px(sp::S2))
                .mb(px(sp::S6))
                .px(px(sp::S10))
                .py(px(sp::S8))
                .bg(t.sunken)
                .rounded(px(r::BUTTON))
                .font_family(MONO_FONT)
                .text_size(px(ty::CAPS))
                .line_height(relative(ty::PROSE_LINE))
                .text_color(t.text_muted)
                .children(raw.lines().map(|l| div().child(SharedString::from(l.to_string())))),
        );
    }
    el.into_any_element()
}

impl Render for LogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<LogView>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            window.focus(&self.focus);
        }
        let t = cx.theme().t;
        let state = self.state(cx);
        let total = self.store.read(cx).log.events.len();
        let finding = self.finding || !state.find.is_empty();
        let find_focused = self.find.focus_handle(cx).is_focused(window);

        let mut chips = div().flex().flex_wrap().items_center().gap(px(sp::S6));
        let all = state.kind.is_empty();
        chips = chips.child(div().id("chip-all").press(&t).child(chip(&t, "all", all)).on_click(cx.listener(|this, _, window, cx| {
            this.set(cx, |v| v.kind.clear());
            window.focus(&this.focus);
        })));
        for fam in self.families(cx) {
            let on = state.kind == fam;
            let pick = fam.clone();
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("chip-{fam}")))
                    .press(&t)
                    .child(chip(&t, fam, on))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let pick = pick.clone();
                        this.set(cx, |v| v.kind = if v.kind == pick { String::new() } else { pick });
                        window.focus(&this.focus);
                    })),
            );
        }
        let filtered = !state.kind.is_empty() || !state.find.is_empty();
        let right = if finding {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(sp::S8))
                .when(filtered, |d| d.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(format!("{} of {total}", self.seqs.len())))))
                .child(
                    div()
                        .key_context("LogFind")
                        .on_action(cx.listener(|this, _: &BackToInput, window, cx| this.leave_find(window, cx)))
                        .child(find_box(&t, self.find.clone(), find_focused, FIND_W)),
                )
        } else {
            div().flex_none().text_size(px(ty::ROW)).text_color(t.text_muted).child(with_key(&t, "find", "/"))
        };
        let head = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(sp::S12))
            .p(px(sp::S12))
            .border_b_1()
            .border_color(t.border_subtle)
            .child(chips.flex_1().min_w(px(0.0)))
            .child(right);

        let body: AnyElement = if self.seqs.is_empty() {
            let words = if total == 0 { "Nothing in the Log yet." } else { "No row matches." };
            div().p(px(sp::S12)).text_size(px(ty::ROW)).text_color(t.text_muted).child(words).into_any_element()
        } else {
            let (store, shown, view, now) = (self.store.clone(), self.shown.clone(), cx.entity().downgrade(), crate::now_ms());
            list(self.list.clone(), move |ix, _, cx| {
                let s = store.read(cx);
                match shown.get(ix).and_then(|&n| s.log.events.get(n)) {
                    Some(e) => row(&t, e, state.open == Some(e.seq), state.selected == Some(e.seq), now, view.clone()),
                    None => div().into_any_element(),
                }
            })
            .flex_1()
            .min_h(px(0.0))
            .py(px(sp::S6))
            .into_any_element()
        };

        div()
            .key_context("Log")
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
            .child(head)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    /// A verdict row reads verdict, verb and why before the doer's line, however long the line; another event keeps its JSON.
    #[test]
    fn a_verdict_row_says_its_verdict_before_its_target() {
        let d = json!({ "target": format!("python -m unittest 2>&1 | tail -3 && {}git push", "git add -A && ".repeat(20)), "verb": "shell", "verdict": "block", "why": "push-is-yours: pushing is yours" });
        let line = super::data_line("gate.verdict", Some(&d));
        assert!(line.starts_with("block shell · push-is-yours: pushing is yours · python -m unittest"), "{line}");
        assert_eq!(super::data_line("run.metrics", Some(&json!({ "usd": 1 }))), r#"{"usd":1}"#);
        assert_eq!(super::data_line("gate.verdict", None), "");
        let held = json!({ "at": "stop", "holds": 1, "reason": "You said the tests pass,\nand no test run shows exit 0." });
        assert_eq!(super::data_line("run.held", Some(&held)), "held at its stop: You said the tests pass, ⏎ and no test run shows exit 0.");
    }

    use crate::model::Store;
    use crate::model::tasks::LogView;
    use j4n_wire::{Event, Server};
    use serde_json::json;

    fn ev(seq: u64, kind: &str, task: &str, text: &str) -> Event {
        Event { seq, at_ms: 1, kind: kind.into(), task: task.into(), thread: String::new(), by: String::new(), data: Some(json!({ "text": text })) }
    }

    /// Live `log` events become rows, and the chip and the find pick them by family, words, task and seq.
    #[test]
    fn live_events_are_found_by_chip_and_words() {
        let mut s = Store::default();
        s.apply(Server::Events {
            seq: 3,
            more: false,
            events: vec![ev(1, "gate.ask", "t1", "docker compose up -d db"), ev(2, "gate.pass", "t2", "ls src/"), ev(3, "run.start", "t1", "claude started")],
        });
        let pick = |v: &LogView| s.log.events.iter().filter(|e| e.shows(v)).map(|e| e.seq).collect::<Vec<_>>();
        assert_eq!(pick(&LogView::default()), [1, 2, 3]);
        assert_eq!(pick(&LogView { kind: "gate".into(), ..LogView::default() }), [1, 2]);
        assert_eq!(pick(&LogView { find: "Docker".into(), ..LogView::default() }), [1]);
        assert_eq!(pick(&LogView { find: "t1".into(), ..LogView::default() }), [1, 3]);
        assert_eq!(pick(&LogView { find: "2".into(), ..LogView::default() }), [2]);
        assert_eq!(pick(&LogView { kind: "run".into(), find: "docker".into(), ..LogView::default() }), Vec::<u64>::new());
    }
}
