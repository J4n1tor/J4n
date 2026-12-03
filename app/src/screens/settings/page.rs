//! Settings (S3): one column at most 760 wide. On top the title, the find field and the sections as a chip strip that
//! jumps to a section and follows the scroll; under it F1's sentences as the summary, then the sections, a row each
//! setting: its name, one line of what it does, the "no say" reason when locked, and its control on the right.

use super::{COLUMN, agent_slots, gutter, one_line, rows_with_app, set, slot_of};
use crate::model::Store;
use crate::model::settings::{Setting, SettingKind};
use crate::parts::{MONO_FONT, MenuItem, Press, Submit, TextField, agent_dot, caps, chip, dd, find_box, kc, menu, r, sp, switch, ty};
use crate::parts::{Grp, GrpItem, GrpTone, PageKey, page_handle};
use crate::theme::{Mode, Palette, Theme, ThemeExt, Tokens, tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight, HighlightStyle, InteractiveElement,
    InteractiveText, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, ScrollHandle, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Subscription, UnderlineStyle, Window, div, point, px, relative,
};
use serde_json::Value as Json;
use std::ops::Range;
use std::time::{Duration, Instant};

/// A choice with at most this many options, and this many letters in all, is a button group; a longer one a dropdown.
const GRP_MAX: (usize, usize) = (4, 30);

pub struct SettingsPage {
    store: Entity<Store>,
    body: ScrollHandle,
    strip: ScrollHandle,
    find: Entity<TextField>,
    editor: Entity<TextField>,
    focus: FocusHandle,
    /// The section in front: its chip is on.
    front: usize,
    /// A jump holds its section in front until the operator scrolls (the last sections cannot reach the top).
    pinned: Option<usize>,
    /// The fixture's `view.section` was jumped to.
    opened: bool,
    /// The row a summary link jumped to.
    lit: String,
    /// The dropdown a press outside its list closed, and when.
    closed: Option<(String, Instant)>,
    /// What was typed and refused: the row's key and why.
    wrong: Option<(String, String)>,
    _subs: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<SettingsPage>) -> SettingsPage {
        let view = store.read(cx).settings.view.clone();
        let find = cx.new(|cx| {
            let mut f = TextField::new("find", cx);
            f.set_text(view.find.clone(), cx);
            f
        });
        let editor = cx.new(|cx| TextField::new("", cx).mono());
        if let Some(row) = store.read(cx).settings.rows.iter().find(|r| r.key == view.edit) {
            let words = row.words();
            editor.update(cx, |e, cx| e.set_text(words, cx));
        }
        let editor_focus = editor.focus_handle(cx);
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&find, |_, _, cx| cx.notify()),
            // Enter on the find field keeps its words; with one row found it also acts on that row (`act_on_found`).
            cx.subscribe_in(&find, window, |this: &mut SettingsPage, field, Submit(text): &Submit, window, cx| {
                let text = text.clone();
                field.update(cx, |f, cx| f.set_text(text.clone(), cx));
                this.pinned = None;
                this.act_on_found(&text, window, cx);
            }),
            cx.subscribe_in(&editor, window, |this: &mut SettingsPage, _, Submit(text): &Submit, window, cx| this.typed(text, window, cx)),
            cx.on_blur(&editor_focus, window, |this: &mut SettingsPage, _, cx| this.end_edit(cx)),
        ];
        SettingsPage {
            store,
            body: ScrollHandle::new(),
            strip: ScrollHandle::new(),
            find,
            editor,
            focus: cx.focus_handle(),
            front: 0,
            pinned: None,
            opened: false,
            lit: String::new(),
            closed: None,
            wrong: None,
            _subs: subs,
        }
    }

    /// Brings section `n` (of those shown) to the top, at the next render.
    fn jump(&mut self, n: usize, cx: &mut Context<SettingsPage>) {
        self.pinned = Some(n);
        cx.notify();
    }

    /// A click on a dropdown's trigger: opens its list, or does nothing when the same press just closed it (a press on the
    /// trigger is outside the open list, which closes on it first).
    fn open_menu(&mut self, key: &str, cx: &mut Context<SettingsPage>) {
        if self.closed.take().is_some_and(|(k, at)| k == key && at.elapsed() < Duration::from_millis(500)) {
            return;
        }
        let key = key.to_string();
        self.store.update(cx, |s, cx| {
            s.settings.view.menu = key;
            cx.notify();
        });
    }

    /// The open list closed by a press outside it.
    fn closed_outside(&mut self, cx: &mut App) {
        let key = self.store.read(cx).settings.view.menu.clone();
        self.closed = Some((key, Instant::now()));
        self.close_menu(cx);
    }

    fn close_menu(&mut self, cx: &mut App) {
        self.store.update(cx, |s, cx| {
            s.settings.view.menu.clear();
            cx.notify();
        });
    }

    /// Enter in the find field when the words find one row: a switch flips, a choice steps to its next option, a value row
    /// opens its field. The keyboard's road to a change, as a click on the control is the pointer's. A locked row or a key is
    /// left as it is; more rows found, Enter only filters.
    fn act_on_found(&mut self, find: &str, window: &mut Window, cx: &mut Context<SettingsPage>) {
        let theme = cx.theme().clone();
        let found: Vec<Setting> = rows_with_app(&self.store.read(cx).settings.rows, &theme).into_iter().filter(|r| r.found(find)).collect();
        let [row] = found.as_slice() else { return };
        if row.locked.is_some() || row.secret || find.trim().is_empty() {
            return;
        }
        match row.kind {
            SettingKind::Bool => set(&self.store, &row.key, Json::from(!row.on()), cx),
            SettingKind::Choice if !row.choices.is_empty() => {
                let now = row.words();
                let next = row.choices.iter().position(|c| *c == now).map_or(0, |at| (at + 1) % row.choices.len());
                set(&self.store, &row.key, Json::from(row.choices[next].clone()), cx);
            }
            SettingKind::Choice => {}
            _ => self.begin_edit(row, window, cx),
        }
    }

    fn begin_edit(&mut self, row: &Setting, window: &mut Window, cx: &mut Context<SettingsPage>) {
        let (key, words) = (row.key.clone(), row.words());
        self.wrong = None;
        self.editor.update(cx, |e, cx| e.set_text(words, cx));
        self.store.update(cx, |s, cx| {
            s.settings.view.edit = key;
            cx.notify();
        });
        window.focus(&self.editor.focus_handle(cx));
    }

    fn end_edit(&mut self, cx: &mut Context<SettingsPage>) {
        self.wrong = None;
        self.store.update(cx, |s, cx| {
            s.settings.view.edit.clear();
            cx.notify();
        });
    }

    /// Enter in a row's field: the value sent, or the field kept with the reason it was refused. Sent, the field leaves the
    /// page, so the keys go back to the page first (`/` finds again): a handle no longer drawn would leave every key dead.
    fn typed(&mut self, text: &str, window: &mut Window, cx: &mut Context<SettingsPage>) {
        let key = self.store.read(cx).settings.view.edit.clone();
        let Some(row) = self.store.read(cx).settings.rows.iter().find(|r| r.key == key).cloned() else { return };
        match row.parse(text) {
            Ok(value) => {
                set(&self.store, &key, value, cx);
                window.focus(&self.focus);
                self.end_edit(cx);
            }
            Err(why) => {
                let text = text.to_string();
                self.editor.update(cx, |e, cx| e.set_text(text, cx));
                self.wrong = Some((key, why));
                cx.notify();
            }
        }
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<SettingsPage>) {
        // PageUp, PageDown, Home and End move the page (a field keeps Home and End for its caret); a jump's pin lets go, as
        // the wheel's does.
        if let Some(key) = PageKey::of(&ev.keystroke) {
            self.pinned = None;
            page_handle(&self.body, key);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if ev.keystroke.key == "/" && !ev.keystroke.modifiers.modified() {
            window.focus(&self.find.focus_handle(cx));
            cx.stop_propagation();
        }
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The rows of a section, in the order they came.
struct Section {
    name: String,
    rows: Vec<Setting>,
}

fn sections(store: &Store, rows: Vec<Setting>, find: &str) -> Vec<Section> {
    // The listed sections first, then any a row brings (the app's own Look among them), each once.
    let mut order: Vec<String> = Vec::new();
    for s in store.settings.sections.iter().chain(rows.iter().map(|r| &r.section)) {
        if !order.contains(s) {
            order.push(s.clone());
        }
    }
    if let Some(at) = order.iter().position(|s| s == "Look") {
        // The look rows the app adds come first; a fixture's own order is kept otherwise.
        let look = order.remove(at);
        order.insert(0, look);
    }
    order
        .into_iter()
        .map(|name| Section { rows: rows.iter().filter(|r| r.section == name && r.found(find)).cloned().collect(), name })
        .filter(|s| !s.rows.is_empty())
        .map(|s| Section { name: if s.name.is_empty() { "Other".into() } else { s.name }, ..s })
        .collect()
}

/// A sentence with its links: the text without the `[words](key)` marks, each link's range and key.
fn links(sentence: &str) -> (String, Vec<(Range<usize>, String)>) {
    let (mut text, mut out, mut rest) = (String::new(), Vec::new(), sentence);
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(end) = rest[close..].find(')').map(|i| close + i) else { break };
        text.push_str(&rest[..open]);
        let start = text.len();
        text.push_str(&rest[open + 1..close]);
        out.push((start..text.len(), rest[close + 2..end].to_string()));
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    (text, out)
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<SettingsPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let gutter = gutter(window);
        let find = self.find.read(cx).text().to_string();
        let store = self.store.read(cx);
        let (summary, view) = (store.settings.summary.clone(), store.settings.view.clone());
        let rows = rows_with_app(&store.settings.rows, &theme);
        let total = rows.len();
        let slots = agent_slots(store);
        let shown = sections(store, rows, &find);
        let has_summary = !summary.is_empty() && find.trim().is_empty();

        if !self.opened {
            self.opened = true;
            self.pinned = shown.iter().position(|s| s.name == view.section).filter(|_| !view.section.is_empty());
            if view.scroll > 0.0 {
                self.body.set_offset(point(px(0.0), px(-view.scroll)));
                // The section in front is read from the layout this offset gives: draw once more.
                window.request_animation_frame();
            }
        }
        // A jump is laid out again until the operator scrolls: the rows above it may still change height (fonts, the width).
        if let Some(n) = self.pinned {
            self.body.scroll_to_top_of_item(n + has_summary as usize);
        }
        // The chip in front follows the scroll: the section at the top, the last one at the bottom.
        let last = shown.len().saturating_sub(1);
        let at_bottom = -f32::from(self.body.offset().y) >= f32::from(self.body.max_offset().height) - 1.0
            && f32::from(self.body.max_offset().height) > 0.0;
        let front = match self.pinned {
            Some(n) => n,
            None if at_bottom => last,
            None => self.body.top_item().saturating_sub(has_summary as usize),
        }
        .min(last);
        if front != self.front {
            self.front = front;
            self.strip.scroll_to_item(front);
        }

        // A column, not a row: the width is set from outside, never from the text (a long help line is cut, not measured).
        let column = |d: gpui::Div| div().w_full().flex().flex_col().items_center().px(px(gutter)).child(d.w_full().max_w(px(COLUMN)).min_w(px(0.0)));

        // The title, the find field and the strip.
        let find_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S6))
            .child(find_box(&t, self.find.clone(), self.find.focus_handle(cx).is_focused(window), if gutter < sp::S24 { 160.0 } else { 200.0 }))
            .child(kc(&t, "/"));
        let title = div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .child(div().text_size(px(ty::TITLE)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
            .child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(if find.trim().is_empty() { total.to_string() } else { format!("{} of {total}", shown.iter().map(|s| s.rows.len()).sum::<usize>()) })))
            .child(div().flex_1())
            .child(find_row);
        let mut strip = div().id("settings-strip").track_scroll(&self.strip).flex().gap(px(sp::S4)).pb(px(sp::S8)).overflow_x_scroll();
        for (n, s) in shown.iter().enumerate() {
            strip = strip.child(
                chip(&t, s.name.clone(), n == front)
                    .id(("settings-chip", n))
                    .press(&t)
                    .on_click(cx.listener(move |this, _, _, cx| this.jump(n, cx))),
            );
        }
        let head = column(div().flex().flex_col().gap(px(sp::S10)).pt(px(sp::S16)).child(title).child(strip))
            .border_b_1()
            .border_color(t.border_subtle);

        // The body: the summary, then a child per section (the scroll handle's items).
        let mut body = div()
            .id("settings-body")
            .track_scroll(&self.body)
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .pb(px(sp::S24))
            .on_scroll_wheel(cx.listener(|this, _: &ScrollWheelEvent, _, cx| {
                this.pinned = None;
                cx.notify();
            }));
        if has_summary {
            body = body.child(column(self.summary(&summary, &shown, &t, cx)));
        }
        if shown.is_empty() {
            let words = if total == 0 { "No settings yet: they come when J4n is reached.".to_string() } else { format!("Nothing matches “{}”.", find.trim()) };
            body = body.child(column(div().pt(px(sp::S16)).text_color(t.text_muted).child(SharedString::from(words))));
        }
        for (n, section) in shown.iter().enumerate() {
            let mut block = div().flex().flex_col().child(caps(&t, &section.name).pt(px(if n == 0 { sp::S10 } else { sp::S16 })).pb(px(sp::S4)));
            for row in &section.rows {
                block = block.child(self.row(row, &view, &slots, &theme, cx));
            }
            body = body.child(column(block));
        }

        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.lit.clear();
                    if !this.focus.contains_focused(window, cx) {
                        window.focus(&this.focus);
                    }
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .child(head)
            .child(body)
    }
}

impl SettingsPage {
    /// F1's sentences: 17 px, `text_muted`; each value a link in `text` 600 with an `accent` underline that jumps to
    /// its row.
    fn summary(&self, sentences: &[String], shown: &[Section], t: &Tokens, cx: &mut Context<SettingsPage>) -> gpui::Div {
        let mut block = div().flex().flex_col().gap(px(sp::S4)).pt(px(sp::S16)).pb(px(sp::S8)).text_size(px(ty::SENTENCE)).line_height(relative(ty::PROSE_LINE)).text_color(t.text_muted);
        let link = HighlightStyle {
            color: Some(t.text),
            font_weight: Some(FontWeight::SEMIBOLD),
            underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(t.accent), wavy: false }),
            ..HighlightStyle::default()
        };
        for (i, sentence) in sentences.iter().enumerate() {
            let (text, marks) = links(sentence);
            let ranges: Vec<Range<usize>> = marks.iter().map(|(r, _)| r.clone()).collect();
            let keys: Vec<String> = marks.into_iter().map(|(_, k)| k).collect();
            let targets: Vec<Option<usize>> = keys
                .iter()
                .map(|k| shown.iter().position(|s| s.rows.iter().any(|r| &r.key == k)))
                .collect();
            let styled = StyledText::new(text).with_highlights(ranges.iter().map(|r| (r.clone(), link)));
            let page = cx.entity().downgrade();
            block = block.child(InteractiveText::new(("summary", i), styled).on_click(ranges, move |ix, _, cx| {
                let (Some(Some(n)), Some(key)) = (targets.get(ix).copied(), keys.get(ix).cloned()) else { return };
                let _ = page.update(cx, |page, cx| {
                    page.jump(n, cx);
                    page.lit = key;
                });
            }));
        }
        block
    }

    /// One setting: name (and `waits for a restart`), one line, the reason when locked, the control on the right.
    fn row(&self, row: &Setting, view: &crate::model::settings::SettingsView, slots: &[(String, u8)], theme: &Theme, cx: &mut Context<SettingsPage>) -> AnyElement {
        let t = &theme.t;
        let locked = row.locked.is_some();
        let mut name = div().flex().items_center().gap(px(sp::S8)).min_w(px(0.0));
        name = if row.keyed_name() {
            name.child(div().font_family(MONO_FONT).text_size(px(ty::ROW)).text_color(t.text).child(SharedString::from(row.key.clone())))
        } else {
            name.child(div().text_color(t.text).child(SharedString::from(row.name.clone())))
        };
        if row.waits {
            name = name.child(div().text_size(px(ty::CAPS)).text_color(t.text_faint).child("waits for a restart"));
        }
        let mut words = div().flex().flex_col().gap(px(sp::S2)).flex_1().min_w(px(0.0)).child(name);
        if !row.help.is_empty() {
            words = words.child(
                one_line(row.help.clone(), ty::ROW).text_color(t.text_muted),
            );
        }
        if let Some(why) = &row.locked {
            words = words.child(div().text_size(px(ty::ROW)).text_color(t.warn).child(SharedString::from(format!("No say: {why}"))));
        }
        if let Some((_, why)) = self.wrong.as_ref().filter(|(k, _)| *k == row.key) {
            words = words.child(div().text_size(px(ty::ROW)).text_color(t.error).child(SharedString::from(why.clone())));
        }
        div()
            .flex()
            .items_center()
            .gap(px(sp::S12))
            .py(px(sp::S10))
            .px(px(sp::S8))
            .mx(px(-sp::S8))
            .rounded(px(r::BUTTON))
            .border_t_1()
            .border_color(t.border_subtle)
            .when(self.lit == row.key, |d| d.bg(t.selection))
            .when(locked, |d| d.opacity(0.55))
            .child(words)
            .child(self.control(row, view, slots, theme, cx))
            .into_any_element()
    }

    /// The control of a row: a switch, a button group, a dropdown, a value box that turns into a field, or a key's `set`.
    fn control(&self, row: &Setting, view: &crate::model::settings::SettingsView, slots: &[(String, u8)], theme: &Theme, cx: &mut Context<SettingsPage>) -> AnyElement {
        let t = theme.t;
        let locked = row.locked.is_some();
        let id = |what: &str| ElementId::Name(format!("{what}-{}", row.key).into());
        let (store, key) = (self.store.clone(), row.key.clone());
        if row.secret {
            return div().font_family(MONO_FONT).text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(row.words())).into_any_element();
        }
        match row.kind {
            SettingKind::Bool => {
                let on = row.on();
                switch(theme, id("switch"), on).when(!locked, |s| s.on_click(move |_, _, cx| set(&store, &key, Json::from(!on), cx))).into_any_element()
            }
            SettingKind::Choice if row.choices.len() <= GRP_MAX.0 && row.choices.iter().map(String::len).sum::<usize>() <= GRP_MAX.1 => {
                let now = row.words();
                let items = row.choices.iter().map(|c| GrpItem::new(c.clone(), None, if *c == now { GrpTone::On } else { GrpTone::Plain })).collect();
                let choices = row.choices.clone();
                Grp::new(id("grp"), &t, items)
                    .when(!locked, |g| g.on_pick(move |n, _, cx| set(&store, &key, Json::from(choices[n].clone()), cx)))
                    .into_any_element()
            }
            SettingKind::Choice => {
                let now = row.words();
                let open = view.menu == row.key;
                let trigger = dd(&t, id("dd"), open, div().flex().items_center().gap(px(sp::S6)).children(lead(&now, &row.key, slots, theme)).child(SharedString::from(now.clone())));
                let trigger = if locked { trigger } else { trigger.on_click(cx.listener(move |this, _, _, cx| this.open_menu(&key, cx))) };
                let mut wrap = div().relative().flex_none().child(trigger);
                if open && !locked {
                    let items = row.choices.iter().map(|c| MenuItem { lead: lead(c, &row.key, slots, theme), label: c.clone().into(), on: *c == now }).collect();
                    let (choices, key) = (row.choices.clone(), row.key.clone());
                    let (pick_page, close_page) = (cx.entity().downgrade(), cx.entity().downgrade());
                    wrap = wrap.child(menu(
                        &t,
                        id("menu"),
                        items,
                        move |n, _, cx| {
                            set(&store, &key, Json::from(choices[n].clone()), cx);
                            let _ = pick_page.update(cx, |p, cx| p.close_menu(cx));
                        },
                        move |_, cx| {
                            let _ = close_page.update(cx, |p, cx| p.closed_outside(cx));
                        },
                    ));
                }
                wrap.into_any_element()
            }
            SettingKind::Text | SettingKind::Number | SettingKind::Duration => {
                let editing = view.edit == row.key && !locked;
                let width = if row.kind == SettingKind::Text { 240.0 } else { 88.0 };
                let mut b = div()
                    .id(id("box"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(width))
                    .h(px(24.0))
                    .px(px(sp::S8))
                    .border_1()
                    .border_color(if editing { t.focus } else { t.border_subtle })
                    .rounded(px(r::BUTTON))
                    .font_family(MONO_FONT)
                    .text_size(px(ty::ROW))
                    .text_color(t.text);
                if editing {
                    b = b.child(self.editor.clone());
                } else {
                    let words = row.words();
                    let shown: SharedString = if words.is_empty() { "—".into() } else { words.into() };
                    b = b.child(one_line(shown, ty::ROW).flex_1());
                    if !locked {
                        let row = row.clone();
                        b = b.cursor_text().hover(move |s| s.border_color(t.border_strong)).on_click(cx.listener(move |this, _, window, cx| this.begin_edit(&row, window, cx)));
                    }
                }
                b.into_any_element()
            }
        }
    }
}

/// What goes before a choice's words: the palette's three swatches, or the agent's dot for a `agent · model · effort` pick.
fn lead(choice: &str, key: &str, slots: &[(String, u8)], theme: &Theme) -> Option<AnyElement> {
    let t = &theme.t;
    if key == "app.palette" {
        let p = Palette::by_name(choice)?;
        let mode = if theme.mode == Mode::Light { Mode::Light } else { Mode::Dark };
        let pt = tokens(p, mode)?;
        let swatch = |c| div().size(px(8.0)).bg(c);
        return Some(div().flex().gap(px(sp::S2)).child(swatch(pt.ground).border_1().border_color(t.border_strong)).child(swatch(pt.accent)).child(swatch(pt.agent_2)).into_any_element());
    }
    let agent = choice.split(" · ").next()?;
    slots.iter().any(|(n, _)| n == agent).then(|| agent_dot(t, slot_of(slots, agent), 6.0).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::links;

    #[test]
    fn a_sentence_keeps_its_links() {
        let (text, marks) = links("New chats start on [claude · sonnet](agents.default) and stop at [97%](usage.stop).");
        assert_eq!(text, "New chats start on claude · sonnet and stop at 97%.");
        assert_eq!(marks.len(), 2);
        assert_eq!(&text[marks[0].0.clone()], "claude · sonnet");
        assert_eq!(marks[1].1, "usage.stop");
    }
}
