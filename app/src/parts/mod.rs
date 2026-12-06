//! The shared parts (GPUI-DESIGN "Shared parts"): every screen draws with these and nothing else draws its own. Sizes are
//! logical pixels; colours are role tokens.

mod grp;
mod input;
mod label;
mod menu;
mod motion;
mod nav;
mod scroll;
mod state;

pub use grp::{Grp, GrpItem, GrpTone};
pub use input::{INPUT_H, Submit, TextField, find_box};
pub use label::{age, fit_words, model_label, model_label_in, one_line, tick_for, time, usd};
pub use menu::{MenuItem, dd, menu};
pub use motion::{BLINK_MS, DockMotion, OPEN_MS, PULSE_TICK, appear, attention, caret_shown, pulse, take_blinking, take_pulsing};
pub use nav::{Count, STATUS_ICON, badge, icon, nav_item};
pub use scroll::{PageKey, page_handle, page_list, scrollbar};
pub use state::{Dot, agent_dot, mark, mark_words, plain_dot, status_dot, switch};

use crate::model::{Place, PlaceKind};
use crate::theme::Tokens;
use gpui::{Div, Hsla, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyleRefinement, div, px};

/// The UI family and the mono family, embedded and named exactly.
pub const UI_FONT: &str = "Hanken Grotesk";
pub const MONO_FONT: &str = "Fragment Mono";

/// The spacing scale: 2 · 4 · 6 · 8 · 10 · 12 · 16 · 24 · 36. Boards of a view are split by 1 px `border_subtle` lines, not
/// margins.
pub mod sp {
    pub const S2: f32 = 2.0;
    pub const S4: f32 = 4.0;
    pub const S6: f32 = 6.0;
    pub const S8: f32 = 8.0;
    pub const S10: f32 = 10.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S24: f32 = 24.0;
    pub const S36: f32 = 36.0;
}

/// The type scale. Line height 1.6 for prose, 1 for rows.
pub mod ty {
    /// Key hints.
    pub const KEY: f32 = 10.0;
    /// Caps headers, tags, places.
    pub const CAPS: f32 = 11.0;
    /// Secondary text and rows.
    pub const ROW: f32 = 12.0;
    /// UI body.
    pub const BODY: f32 = 13.0;
    /// Chat prose.
    pub const PROSE: f32 = 14.0;
    /// The first run's sentences.
    pub const SENTENCE: f32 = 17.0;
    /// Page titles.
    pub const TITLE: f32 = 18.0;
    /// The wordmark on the first run.
    pub const WORD: f32 = 20.0;
    pub const PROSE_LINE: f32 = 1.6;
}

/// Radii: key hint 3 · tag, place 4 · button, group, input 6 · card, message 8 · OS-window frame 10.
pub mod r {
    pub const KEY: f32 = 3.0;
    pub const TAG: f32 = 4.0;
    pub const BUTTON: f32 = 6.0;
    pub const CARD: f32 = 8.0;
    pub const FRAME: f32 = 10.0;
}

/// `Kc`, a key hint: mono 10/14, pad 0 4, 1 px `border_subtle`. It goes after its label with a 6 gap ([`with_key`]), never
/// inside it.
pub fn kc(t: &Tokens, keys: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .font_family(MONO_FONT)
        .text_size(px(ty::KEY))
        .line_height(px(14.0))
        .px(px(sp::S4))
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::KEY))
        .text_color(t.text_faint)
        .child(keys.into())
}

/// A key hint on a primary (`accent`) button: `accent_fg` at 0.6.
pub fn kc_on(t: &Tokens, keys: impl Into<SharedString>) -> Div {
    kc(t, keys).text_color(t.accent_fg.opacity(0.6)).border_color(t.accent_fg.opacity(0.6))
}

/// A label followed by its key hint, 6 apart.
pub fn with_key(t: &Tokens, label: impl IntoElement, keys: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(sp::S6)).child(label).child(kc(t, keys))
}

/// A panel with nothing in it says so in one line (`text_muted` 13), and at most one more (`text_faint` 12).
pub fn empty_state(t: &Tokens, line: &'static str, more: Option<&'static str>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(sp::S4))
        .p(px(sp::S12))
        .child(div().text_size(px(ty::BODY)).text_color(t.text_muted).child(line))
        .children(more.map(|m| div().text_size(px(ty::ROW)).text_color(t.text_faint).child(m)))
}

/// The caps header: 11 px, upper case, `text_faint`. The spec's +0.05em letter spacing is left out: gpui 0.2.2's text style has
/// no letter spacing (no field in `TextStyle`, `TextRun` or `Font`), so it cannot be drawn short of placing each glyph by hand.
pub fn caps(t: &Tokens, text: &str) -> Div {
    div().text_size(px(ty::CAPS)).text_color(t.text_faint).child(SharedString::from(text.to_uppercase()))
}

/// The `Place` tag: h 18, pad 0 6, 11 px, 1 px `border_subtle`; an account's place carries its account colour dot.
/// A place with no label (J4n has not said where yet) draws nothing.
pub fn place(t: &Tokens, p: &Place) -> Div {
    if p.label.is_empty() {
        return div();
    }
    let mut tag = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S4))
        .h(px(18.0))
        .px(px(sp::S6))
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::TAG))
        .text_size(px(ty::CAPS))
        .text_color(t.text_muted)
        .whitespace_nowrap();
    if let (PlaceKind::Browser, Some(slot)) = (p.kind, p.account) {
        tag = tag.child(agent_dot(t, slot, 6.0));
    }
    tag.child(SharedString::from(p.label.clone()))
}

/// A word tag in the `Place` tag's measure (h 18, pad 0 6, 11 px, 1 px border, radius 4): `quarantined`, `widens`. A `tone`
/// colours the words and the border (`experimental` in `warn`); none is `text_muted` on `border_subtle`.
pub fn tag(t: &Tokens, text: impl Into<SharedString>, tone: Option<Hsla>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.0))
        .px(px(sp::S6))
        .border_1()
        .border_color(tone.unwrap_or(t.border_subtle))
        .rounded(px(r::TAG))
        .text_size(px(ty::CAPS))
        .text_color(tone.unwrap_or(t.text_muted))
        .whitespace_nowrap()
        .child(text.into())
}

/// A filter chip: pad 3 9, radius 12, 12 px; off `text_muted`, on a `selection` fill.
pub fn chip(t: &Tokens, text: impl Into<SharedString>, on: bool) -> Div {
    let c = div()
        .flex_none()
        .py(px(3.0))
        .px(px(9.0))
        .rounded(px(12.0))
        .border_1()
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .child(text.into());
    if on {
        c.bg(t.selection).border_color(t.selection).text_color(t.text)
    } else {
        c.border_color(t.border_subtle).text_color(t.text_muted)
    }
}

/// The one look of a clickable: the pointer, `raised` under the pointer, `selection` while pressed. No view styles its own
/// clickable; a test fails on a pointer cursor set anywhere but here.
pub trait Press: StatefulInteractiveElement + Styled + Sized {
    fn press(self, t: &Tokens) -> Self {
        self.press_with(t, |s| s)
    }

    /// With more on hover (a text or border colour) over the `raised` fill.
    fn press_with(self, t: &Tokens, more: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        let (raised, selection) = (t.raised, t.selection);
        self.cursor_pointer().hover(move |s| more(s.bg(raised))).active(move |s| s.bg(selection))
    }

    /// For a clickable drawn chosen (`on`): it keeps its fill under the pointer, and still shows the press.
    fn press_on(self, t: &Tokens, on: bool) -> Self {
        if on {
            let selection = t.selection;
            self.cursor_pointer().active(move |s| s.bg(selection))
        } else {
            self.press(t)
        }
    }
}

impl<E: StatefulInteractiveElement + Styled> Press for E {}

/// The logo: `J4n` in Hanken Grotesk ExtraBold with the 4 in `accent`, three runs in a row (gpui shapes each run alone, so
/// nothing kerns across them). `size` is the type size: the header's title, or the first run's larger word.
pub fn wordmark(t: &Tokens, size: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .font_family(UI_FONT)
        .font_weight(gpui::FontWeight::EXTRA_BOLD)
        .text_size(px(size))
        .text_color(t.text)
        .child("J")
        .child(div().text_color(t.accent).child("4"))
        .child("n")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Every clickable goes through `Press`: a pointer cursor set outside the parts is a clickable with its own look.
    #[test]
    fn no_view_sets_its_own_pointer() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        let own: Vec<String> = files
            .iter()
            .filter(|f| !f.starts_with(src.join("parts")))
            .flat_map(|f| {
                let text = std::fs::read_to_string(f).expect("a source file");
                let name = f.strip_prefix(&src).unwrap_or(f).display().to_string();
                text.lines().enumerate().filter(|(_, l)| l.contains(concat!("cursor_", "pointer()"))).map(|(n, _)| format!("{name}:{}", n + 1)).collect::<Vec<_>>()
            })
            .collect();
        assert!(own.is_empty(), "a clickable styled by its view, not by parts::Press: {own:?}");
    }
}
