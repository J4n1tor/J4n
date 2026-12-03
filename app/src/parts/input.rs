//! The one text field every screen uses (the message box, Ctrl+K, the Log's find, a setting's text). gpui 0.2.2 has no input
//! widget; this one follows gpui's `examples/input.rs` (Apache-2.0): the field registers gpui's input handler, so an input
//! method's pre-edit (CJK, compose) shows underlined in place and its commit lands at the caret. Keys: typed characters,
//! ←→ Home End move the caret (Shift selects), Backspace and Delete, Ctrl+A select all, Ctrl+C/X/V copy, cut and paste,
//! Ctrl+U clear, Enter submits; a click or a drag places the caret or selects. Keys it does not take (↑↓, Tab, Esc) go on to
//! the screen around it.
//!
//! A typed key is put in by the field itself and goes no further: the window's A–Z card keys never see a letter typed here.

use super::{MONO_FONT, UI_FONT, ty};
use crate::theme::ThemeExt;
use gpui::{
    App, Bounds, ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, PaintQuad, ParentElement, Pixels, Point, Render, ShapedLine, SharedString, Style, Styled, TextRun, UTF16Selection,
    UnderlineStyle, Window, div, fill, point, px, relative, size,
};
use std::ops::Range;

/// Enter was pressed: the text, and the field is cleared.
pub struct Submit(pub String);

pub struct TextField {
    text: String,
    placeholder: SharedString,
    focus: FocusHandle,
    mono: bool,
    /// The selection in bytes; empty is the caret. `reversed`: the caret is at its start.
    selected: Range<usize>,
    reversed: bool,
    /// An input method's pre-edit, shown underlined until it commits.
    marked: Option<Range<usize>>,
    /// The last frame's line and where it was painted: for clicks, the input method's box, and keeping the caret in view.
    last_line: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the line is shifted left so the caret stays in view in a short field.
    scroll_x: Pixels,
    selecting: bool,
    /// When a key last reached the field: the caret stays solid while typing.
    last_key_ms: u64,
}

impl EventEmitter<Submit> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<TextField>) -> TextField {
        TextField {
            text: String::new(),
            placeholder: placeholder.into(),
            focus: cx.focus_handle(),
            mono: false,
            selected: 0..0,
            reversed: false,
            marked: None,
            last_line: None,
            last_bounds: None,
            scroll_x: px(0.0),
            selecting: false,
            last_key_ms: 0,
        }
    }

    /// Typed in the mono family (a command line, a find).
    pub fn mono(mut self) -> TextField {
        self.mono = true;
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Sets the words, the caret at their end.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<TextField>) {
        self.text = text.into();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    fn caret(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn move_to(&mut self, at: usize) {
        self.selected = at..at;
        self.reversed = false;
    }

    fn select_to(&mut self, at: usize) {
        if self.reversed {
            self.selected.start = at;
        } else {
            self.selected.end = at;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    /// The char boundary before or after `at`.
    fn before(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn after(&self, at: usize) -> usize {
        self.text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
    }

    /// Puts `new` in place of `range` (else the pre-edit, else the selection); the caret after it.
    fn put(&mut self, range: Option<Range<usize>>, new: &str) {
        let range = range.or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), new);
        self.move_to(range.start + new.len());
        self.marked = None;
    }

    fn key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<TextField>) {
        self.last_key_ms = crate::now_ms();
        let k = &ev.keystroke;
        let m = k.modifiers;
        let at = self.caret();
        let shift = m.shift;
        let go = |this: &mut TextField, to: usize| if shift { this.select_to(to) } else { this.move_to(to) };
        match (m.control || m.platform, m.alt, k.key.as_str()) {
            (false, false, "enter") => {
                let line = std::mem::take(&mut self.text);
                self.move_to(0);
                self.marked = None;
                if !line.trim().is_empty() {
                    cx.emit(Submit(line));
                }
            }
            (false, false, "backspace") => {
                if self.selected.is_empty() {
                    self.select_to(self.before(at));
                }
                self.put(None, "");
            }
            (false, false, "delete") => {
                if self.selected.is_empty() {
                    self.select_to(self.after(at));
                }
                self.put(None, "");
            }
            (false, false, "left") => {
                let to = if self.selected.is_empty() || shift { self.before(at) } else { self.selected.start };
                go(self, to);
            }
            (false, false, "right") => {
                let to = if self.selected.is_empty() || shift { self.after(at) } else { self.selected.end };
                go(self, to);
            }
            (false, false, "home") => go(self, 0),
            (false, false, "end") => go(self, self.text.len()),
            // Shift left out: Ctrl+Shift+A is the window's (Waiting on you).
            (true, false, "a") if !shift => {
                self.move_to(0);
                self.select_to(self.text.len());
            }
            (true, false, "u") => self.set_text("", cx),
            (true, false, "c" | "x") => {
                if !self.selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
                    if k.key == "x" {
                        self.put(None, "");
                    }
                }
            }
            (true, false, "v") => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.put(None, &text.replace('\n', " "));
                }
            }
            (false, false, _) => match &k.key_char {
                Some(ch) if !ch.chars().any(char::is_control) => self.put(None, ch),
                _ => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn index_at(&self, x: Pixels) -> usize {
        match (&self.last_line, &self.last_bounds) {
            (Some(line), Some(bounds)) if !self.text.is_empty() => line.closest_index_for_x(x - bounds.left() + self.scroll_x).min(self.text.len()),
            _ => 0,
        }
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<TextField>) {
        window.focus(&self.focus);
        self.selecting = true;
        let at = self.index_at(ev.position.x);
        if ev.modifiers.shift { self.select_to(at) } else { self.move_to(at) }
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<TextField>) {
        if self.selecting && ev.pressed_button == Some(MouseButton::Left) {
            self.select_to(self.index_at(ev.position.x));
            cx.notify();
        } else {
            self.selecting = false;
        }
    }

    fn byte_to_utf16(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].encode_utf16().count()
    }

    fn utf16_to_byte(&self, at: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.text.char_indices() {
            if units >= at {
                return i;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.byte_to_utf16(r.start)..self.byte_to_utf16(r.end)
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16_to_byte(r.start)..self.utf16_to_byte(r.end)
    }
}

/// What the platform's input method asks of the field and tells it (gpui's `EntityInputHandler`, ranges in UTF-16).
impl EntityInputHandler for TextField {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _ignore_disabled: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.range_from_utf16(&r));
        self.put(range, new);
        self.last_key_ms = crate::now_ms();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, new: &str, new_selected: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.range_from_utf16(&r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.text.replace_range(range.clone(), new);
        self.marked = (!new.is_empty()).then(|| range.start..range.start + new.len());
        // The pre-edit's own caret, inside the pre-edit; none puts it at the end.
        let pre = new_selected.map(|r| {
            let local = |u: usize| new.char_indices().scan(0, |units, (i, c)| {
                let here = (*units, i);
                *units += c.len_utf16();
                Some(here)
            }).find(|(units, _)| *units >= u).map_or(new.len(), |(_, i)| i);
            range.start + local(r.start)..range.start + local(r.end)
        });
        self.selected = pre.unwrap_or(range.start + new.len()..range.start + new.len());
        self.reversed = false;
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let line = self.last_line.as_ref()?;
        let range = self.range_from_utf16(&range);
        let x = |i: usize| bounds.left() + line.x_for_index(i) - self.scroll_x;
        Some(Bounds::from_corners(point(x(range.start), bounds.top()), point(x(range.end), bounds.bottom())))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let bounds = self.last_bounds?;
        let line = self.last_line.as_ref()?;
        let i = line.index_for_x(at.x - bounds.left() + self.scroll_x)?;
        Some(self.byte_to_utf16(i))
    }
}

impl Render for TextField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<TextField>) -> impl IntoElement {
        div()
            .key_context("TextInput")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .overflow_hidden()
            .cursor_text()
            .font_family(if self.mono { MONO_FONT } else { UI_FONT })
            .text_size(px(ty::BODY))
            .child(Line { field: cx.entity() })
    }
}

/// The field's line: shaped and painted here so the caret, the selection and the pre-edit sit on the glyphs, and the input
/// handler is registered with the line's bounds.
struct Line {
    field: Entity<TextField>,
}

struct Painted {
    line: ShapedLine,
    shift: Pixels,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl IntoElement for Line {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Painted {
        let t = cx.theme().t;
        let field = self.field.read(cx);
        let style = window.text_style();
        let empty = field.text.is_empty();
        let shown: SharedString = if empty { field.placeholder.clone() } else { field.text.clone().into() };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color: if empty { t.text_faint } else { t.text },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match field.marked.as_ref().filter(|_| !empty) {
            Some(m) => [
                TextRun { len: m.start, ..run.clone() },
                TextRun { len: m.end - m.start, underline: Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false }), ..run.clone() },
                TextRun { len: shown.len() - m.end, ..run },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(shown, font_size, &runs, None);
        let caret_at = if empty { 0 } else { field.caret() };
        let caret_x = line.x_for_index(caret_at);
        // Keep the caret in view: shift the line left as far as the caret is past the field's right edge.
        let room = bounds.size.width - px(CARET_W);
        let mut shift = field.scroll_x;
        if caret_x - shift > room {
            shift = caret_x - room;
        } else if caret_x < shift {
            shift = caret_x;
        }
        if empty {
            shift = px(0.0);
        }
        let x = |i: usize| bounds.left() + line.x_for_index(i) - shift;
        let (caret, selection) = if field.selected.is_empty() || empty {
            (Some(fill(Bounds::new(point(bounds.left() + caret_x - shift, bounds.top()), size(px(CARET_W), bounds.size.height)), t.accent)), None)
        } else {
            (None, Some(fill(Bounds::from_corners(point(x(field.selected.start), bounds.top()), point(x(field.selected.end), bounds.bottom())), t.selection)))
        };
        Painted { line, shift, caret, selection }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), p: &mut Painted, window: &mut Window, cx: &mut App) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        if let Some(selection) = p.selection.take() {
            window.paint_quad(selection);
        }
        let _ = p.line.paint(point(bounds.left() - p.shift, bounds.top()), window.line_height(), window, cx);
        // The caret blinks in the focused field of the active window only, and is solid while typing.
        let last_key = self.field.read(cx).last_key_ms;
        if focus.is_focused(window)
            && window.is_window_active()
            && super::caret_shown(cx.theme(), last_key, crate::now_ms())
            && let Some(caret) = p.caret.take()
        {
            window.paint_quad(caret);
        }
        let (line, shift) = (p.line.clone(), p.shift);
        self.field.update(cx, |f, _| {
            f.last_line = Some(line);
            f.last_bounds = Some(bounds);
            f.scroll_x = shift;
        });
    }
}

/// The find field (`/` on Settings and the Log): an input box, h 24, radius 6, 1 px `border_subtle` (`focus` while it has the
/// keys), the find glyph, then the field. The caller adds its key hint after it.
pub fn find_box(t: &crate::theme::Tokens, field: gpui::Entity<TextField>, focused: bool, w: f32) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(super::sp::S6))
        .w(px(w))
        .h(px(INPUT_H))
        .px(px(super::sp::S8))
        .border_1()
        .border_color(if focused { t.focus } else { t.border_subtle })
        .rounded(px(super::r::BUTTON))
        .text_size(px(ty::ROW))
        .child(div().flex_none().text_color(t.text_faint).child("⌕"))
        .child(field)
}

/// The caret's width: the line keeps this much room after the last glyph so the caret shows at the end.
const CARET_W: f32 = 1.5;

/// An input box's height: a button group's.
pub const INPUT_H: f32 = 24.0;
