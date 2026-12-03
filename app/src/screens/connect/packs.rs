//! Packs (PK1): a row per pack (name, `widens` / `experimental` tags, switch; what it adds; part counts). Turning on a
//! `widens` pack asks twice, under its row; a row opens its parts, each with its source.

use super::PAGE_W;
use crate::model::Store;
use crate::model::connect::Pack;
use crate::parts::{Grp, GrpItem, GrpTone, MONO_FONT, Press, caps, sp, switch, tag, ty};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};

/// The part counts a row names before `n more`.
const COUNTS: usize = 6;

pub struct PacksView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    _watch: Subscription,
}

impl PacksView {
    pub fn new(store: Entity<Store>, cx: &mut Context<PacksView>) -> PacksView {
        let watch = cx.observe(&store, |_, _, cx| cx.notify());
        PacksView { store, focus: cx.focus_handle(), _watch: watch }
    }

    fn update(&self, cx: &mut Context<PacksView>, f: impl FnOnce(&mut Store)) {
        self.store.update(cx, |s, cx| {
            f(s);
            cx.notify();
        });
    }

    fn press(&mut self, name: &str, cx: &mut Context<PacksView>) {
        let say = self.store.update(cx, |s, cx| {
            cx.notify();
            s.packs.press(name)
        });
        if let Some(pack) = say {
            self.say(&pack, cx);
        }
    }

    fn answer(&mut self, yes: bool, cx: &mut Context<PacksView>) {
        let say = self.store.update(cx, |s, cx| {
            cx.notify();
            s.packs.answer(yes)
        });
        if let Some(pack) = say {
            self.say(&pack, cx);
        }
    }

    /// The pack's own command (a live row carries it); in a fixture the switch moves.
    fn say(&mut self, pack: &Pack, cx: &mut Context<PacksView>) {
        let (command, args) = pack.flip.clone().unwrap_or_else(|| {
            let mut args = vec![if pack.on { "off" } else { "on" }.to_string(), pack.name.clone()];
            if pack.widens && !pack.on {
                args.push("yes".into());
            }
            ("pack".into(), args)
        });
        let name = pack.name.clone();
        super::run(&self.store, &command, args, cx, move |s| {
            if let Some(p) = s.packs.packs.iter_mut().find(|p| p.name == name) {
                p.on = !p.on;
            }
        });
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<PacksView>) {
        let k = &ev.keystroke;
        if k.modifiers.modified() || self.store.read(cx).packs.asking.is_none() {
            return;
        }
        match k.key.as_str() {
            "1" => self.answer(true, cx),
            "0" => self.answer(false, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, p: &Pack, open: bool, asking: Option<u8>, theme: &Theme, cx: &mut Context<PacksView>) -> Stateful<Div> {
        let t = &theme.t;
        let name = p.name.clone();
        let mut sw = switch(theme, SharedString::from(format!("switch-{name}")), p.on);
        if p.locked {
            sw = sw.cursor_default().opacity(0.6);
        } else {
            sw = sw.on_click(cx.listener({
                let name = name.clone();
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.press(&name, cx)
                }
            }));
        }
        let first = div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(name.clone())))
            .when(p.widens, |d| d.child(tag(t, "widens", None)))
            .when(p.experimental, |d| d.child(tag(t, "experimental", Some(t.warn))))
            .child(div().flex_1())
            .when(!p.note.is_empty(), |d| d.child(div().flex_none().text_size(px(ty::ROW)).text_color(t.warn).child(SharedString::from(p.note.clone()))))
            .when(p.locked && p.note.is_empty(), |d| d.child(div().flex_none().text_size(px(ty::ROW)).text_color(t.text_faint).child("always on")))
            .child(sw);
        // `base` adds some thirty kinds of part: the row names the first few and how many more.
        let mut counts = p.counts.iter().take(COUNTS).map(|c| c.words()).collect::<Vec<_>>().join(" · ");
        if p.counts.len() > COUNTS {
            counts = format!("{counts} · {} more", p.counts.len() - COUNTS);
        }
        let third = if p.widens && !p.on && asking.is_none() {
            div().text_size(px(ty::CAPS)).text_color(t.warn).child("Turning it on asks twice: it widens what J4n may do.")
        } else {
            div().text_size(px(ty::CAPS)).text_color(t.text_faint).child(SharedString::from(counts))
        };
        div()
            .id(SharedString::from(format!("pack-{name}")))
            .flex()
            .flex_col()
            .gap(px(sp::S4))
            .px(px(sp::S12))
            .py(px(sp::S10))
            .border_t_1()
            .border_color(t.border_subtle)
            .press(t)
            .when(!p.on && asking.is_none(), |d| d.opacity(0.7))
            .child(first)
            .when(!p.line.is_empty(), |d| d.child(div().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(p.line.clone()))))
            .child(third)
            .when_some(asking, |d, step| d.child(self.ask(p, step, t, cx)))
            .when(open, |d| d.child(parts(p, t)))
            .on_click(cx.listener(move |this, _, _, cx| {
                let name = name.clone();
                this.update(cx, |s| s.packs.open = if s.packs.open.as_deref() == Some(name.as_str()) { None } else { Some(name) });
            }))
    }

    /// The two asks of a `widens` pack, one at a time, under its row.
    fn ask(&self, p: &Pack, step: u8, t: &Tokens, cx: &mut Context<PacksView>) -> Div {
        let yes = |label: &'static str| GrpItem::new(label, Some("1"), if step < 2 { GrpTone::Wide } else { GrpTone::On });
        let no = GrpItem::new("Keep off", Some("0"), GrpTone::No);
        // The second ask puts its yes where the first had its no, so a double click cannot pass both.
        let (words, items, yes_at) = if step < 2 {
            (format!("{} widens what J4n may do. Turn it on?", p.name), vec![yes("Turn on"), no], 0)
        } else {
            (format!("Asked again, as it widens: turn {} on? It acts from the next start.", p.name), vec![no, yes("Yes, turn it on")], 1)
        };
        div()
            .flex()
            .items_center()
            .gap(px(sp::S12))
            .mt(px(sp::S4))
            .p(px(sp::S8))
            .rounded(px(crate::parts::r::BUTTON))
            .bg(t.warn.opacity(0.16))
            .child(div().flex_1().min_w(px(0.0)).text_size(px(ty::ROW)).child(SharedString::from(words)))
            .child(
                Grp::new(SharedString::from(format!("ask-{}-{step}", p.name)), t, items).on_pick({
                    let view = cx.entity();
                    move |n, _, cx| {
                        cx.stop_propagation();
                        view.update(cx, |this, cx| this.answer(n == yes_at, cx))
                    }
                }),
            )
    }
}

/// The opened row: each part and the file it comes from.
fn parts(p: &Pack, t: &Tokens) -> Div {
    let list = div().flex().flex_col().gap(px(sp::S4)).mt(px(sp::S4)).pt(px(sp::S8)).border_t_1().border_color(t.border_subtle);
    if p.parts.is_empty() {
        return list.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child("J4n does not list this pack's parts yet"));
    }
    list.child(caps(t, "Parts")).children(p.parts.iter().map(|part| {
        div()
            .flex()
            .items_center()
            .gap(px(sp::S12))
            .text_size(px(ty::ROW))
            .child(div().flex_none().child(SharedString::from(part.name.clone())))
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font_family(MONO_FONT)
                    .text_size(px(ty::CAPS))
                    .text_color(t.text_muted)
                    .child(SharedString::from(part.source.clone())),
            )
    }))
}

impl Render for PacksView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<PacksView>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let model = self.store.read(cx).packs.clone();
        let on = model.packs.iter().filter(|p| p.on).count();
        let head = div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .px(px(sp::S12))
            .py(px(sp::S10))
            .child(caps(&t, "Packs"))
            .child(div().flex_1())
            .child(div().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(format!("{on} on · {} off", model.packs.len() - on))));
        let rows: Vec<Stateful<Div>> = model
            .packs
            .iter()
            .map(|p| {
                let asking = model.asking.as_ref().filter(|a| a.pack == p.name).map(|a| a.step);
                self.row(p, model.open.as_deref() == Some(p.name.as_str()), asking, &theme, cx)
            })
            .collect();
        div()
            .id("packs")
            .key_context("Packs")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, _| window.focus(&this.focus)))
            .size_full()
            // a flex column, as the Settings body is: the page's column is then stretched to a width of its own before its
            // words are measured, so a description that wraps grows its row and the count line stays above the next rule
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(div().flex().flex_col().flex_none().max_w(px(PAGE_W)).pb(px(sp::S12)).child(head).children(rows).child(div().border_t_1().border_color(t.border_subtle)))
    }
}
