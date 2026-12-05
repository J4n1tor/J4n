//! A panel in a window of its own (`↗` in its header, Ctrl+Shift+O). The window holds its own views of the panel over the
//! shared store, so no view is drawn in two windows; the main window leaves the panel out of its docks while it is out.
//! `⤓ dock` or Ctrl+Shift+O there brings it back; closing the window docks it back hidden. Only the main window's close quits.
//!
//! On Wayland gpui cannot place a window: the compositor does. A `Floating` window is made the child of the window that had
//! the keys, which compositors commonly float.

use super::keys::{PopOut, Quit};
use super::{At, Body, frame};
use crate::model::panels::Panel;
use crate::model::{Note, Store};
use crate::parts::{UI_FONT, ty};
use crate::screens::{self, Registry, Slot};
use crate::theme::ThemeExt;
use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, Entity, FocusHandle, Global, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, Subscription, Window, WindowBounds, WindowId, WindowKind, WindowOptions, div, px, size,
};
use std::time::Duration;

/// The smallest a panel's window may be.
const MIN_W: f32 = 300.0;
const MIN_H: f32 = 200.0;
/// The header and status line of the main window: a panel's first window is as high as the main window's body.
const CHROME_H: f32 = super::layout::HEADER_H + super::layout::STATUS_H;

/// The panels' windows that are open.
#[derive(Default)]
struct OutWindows(Vec<(Panel, AnyWindowHandle)>);

impl Global for OutWindows {}

/// Opens `p` in a window of its own (or brings its window forward when it has one). A window that does not open leaves the
/// panel where it was, and the status line says why.
pub fn pop_out(store: &Entity<Store>, p: Panel, cx: &mut App) {
    let open = cx.windows();
    let had = cx.default_global::<OutWindows>().0.iter().find(|(q, h)| *q == p && open.contains(h)).map(|(_, h)| *h);
    if let Some(handle) = had {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let s = store.read(cx);
    // The first time, the shape it has docked: a bottom panel as wide as the chat and as high as its dock, else the right
    // dock's width by the body's height.
    let lay = s.layout();
    let docked = if lay.bottom.contains(&p) { (lay.chat_w, lay.bottom_h + super::layout::PANEL_HEAD_H) } else { (s.ui.panels.right_w, (s.run.win.1 - CHROME_H).max(MIN_H)) };
    let (w, h) = s.ui.panels.get(p).out_size.unwrap_or(docked);
    // No larger than the main window: a size kept from a window the compositor tiled full screen would open as large.
    let (w, h) = match s.run.win {
        (mw, mh) if mw > 0.0 && mh > 0.0 => (w.min(mw), h.min(mh)),
        _ => (w, h),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(w.max(MIN_W)), px(h.max(MIN_H))), cx))),
        app_id: Some("j4n-app".into()),
        kind: WindowKind::Floating,
        window_min_size: Some(size(px(MIN_W), px(MIN_H))),
        ..WindowOptions::default()
    };
    let st = store.clone();
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&format!("J4n · {}", p.title()));
        cx.new(|cx| PanelWindow::new(st, p, window, cx))
    });
    match opened {
        Ok(handle) => {
            cx.default_global::<OutWindows>().0.push((p, handle.into()));
            store.update(cx, |s, cx| {
                s.popped_out(p);
                cx.notify();
            });
        }
        // Out with no window (one from the last run that did not reopen): it docks back, so it is drawn somewhere.
        Err(e) => store.update(cx, |s, cx| {
            s.out_failed(p);
            s.shell.note = Some(Note { text: format!("the {} window did not open: {e}", p.title()), bad: true });
            cx.notify();
        }),
    }
}

/// The panels' windows draw again on the main window's clock: their ages, running dots and carets move with the main
/// window's, as a view's notify draws only the window that holds it.
pub fn redraw_out(cx: &mut App) {
    let outs: Vec<AnyWindowHandle> = cx.try_global::<OutWindows>().map(|o| o.0.iter().map(|(_, h)| *h).collect()).unwrap_or_default();
    for h in outs {
        let _ = h.update(cx, |_, window, _| window.refresh());
    }
}

/// Opens the windows of the panels that were out when the app last closed, once the main window has the keys (for up to
/// 3 s): a `Floating` window opened before any window has them gets no parent, and the compositor tiles it full size.
pub fn reopen(main: AnyWindowHandle, store: &Entity<Store>, cx: &mut App) {
    let out: Vec<Panel> = Panel::ALL.into_iter().filter(|p| store.read(cx).ui.panels.get(*p).shown && store.read(cx).ui.panels.get(*p).out).collect();
    if out.is_empty() {
        return;
    }
    let store = store.clone();
    cx.spawn(async move |cx| {
        for _ in 0..30 {
            if main.update(cx, |_, window, _| window.is_window_active()).unwrap_or(true) {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(100)).await;
        }
        // A panel docked back or hidden during the wait stays where it is now.
        cx.update(|cx| {
            for p in out {
                let st = store.read(cx).ui.panels.get(p);
                if st.shown && st.out {
                    pop_out(&store, p, cx);
                }
            }
        })
        .ok();
    })
    .detach();
}

/// When a window closes: the main one quits the app; a panel's (closed by the compositor or its own close) docks the panel
/// back hidden.
pub fn watch(main: WindowId, store: Entity<Store>, cx: &mut App) {
    cx.on_window_closed(move |cx| {
        let open: Vec<WindowId> = cx.windows().iter().map(|w| w.window_id()).collect();
        if !open.contains(&main) {
            cx.quit();
            return;
        }
        let gone: Vec<Panel> = {
            let outs = &mut cx.default_global::<OutWindows>().0;
            let gone = outs.iter().filter(|(_, h)| !open.contains(&h.window_id())).map(|(p, _)| *p).collect();
            outs.retain(|(_, h)| open.contains(&h.window_id()));
            gone
        };
        for p in gone {
            store.update(cx, |s, cx| {
                if s.ui.panels.get(p).out {
                    s.out_closed(p);
                    cx.notify();
                }
            });
        }
    })
    .detach();
}

/// The root view of a panel's window.
pub struct PanelWindow {
    store: Entity<Store>,
    panel: Panel,
    reg: Registry,
    focus: FocusHandle,
    /// The frame's own handle: the panel's keys stay inside it.
    frame_focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl PanelWindow {
    fn new(store: Entity<Store>, panel: Panel, window: &mut Window, cx: &mut Context<PanelWindow>) -> PanelWindow {
        let reg = screens::panel_views(panel, &store, window, cx);
        let focus = cx.focus_handle();
        let inner = match panel {
            Panel::Waiting => reg.focus(Slot::Waiting),
            Panel::Tasks => reg.focus(Slot::Tasks),
            Panel::Log => reg.focus(Slot::Log),
            Panel::Terminal if store.read(cx).serves("term") => reg.focus(Slot::Terminal),
            _ => None,
        };
        window.focus(inner.unwrap_or(&focus));
        let subs = vec![
            // Docked back or hidden from the main window: this window goes.
            cx.observe_in(&store, window, |this: &mut PanelWindow, store, window, cx| {
                let st = store.read(cx).ui.panels.get(this.panel);
                if !(st.shown && st.out) {
                    window.remove_window();
                }
                cx.notify();
            }),
            // Its size is remembered for the next time it pops out.
            cx.observe_window_bounds(window, |this: &mut PanelWindow, window, cx| {
                let v = window.viewport_size();
                let size = (f32::from(v.width), f32::from(v.height));
                let p = this.panel;
                this.store.update(cx, |s, cx| {
                    let st = s.ui.panels.get_mut(p);
                    if st.out && st.out_size != Some(size) {
                        st.out_size = Some(size);
                        cx.notify();
                    }
                });
            }),
        ];
        PanelWindow { store, panel, reg, focus, frame_focus: cx.focus_handle(), _subs: subs }
    }
}

impl Render for PanelWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<PanelWindow>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let s = self.store.read(cx);
        let (p, served, side) = (self.panel, s.served_panel(self.panel), s.ui.panels.get(self.panel).side);
        div()
            .id("panel-window")
            .key_context("PanelWindow")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(t.ground)
            .font_family(UI_FONT)
            .text_size(px(ty::BODY))
            .text_color(t.text)
            .on_action(cx.listener(move |this, _: &PopOut, _, cx| {
                this.store.update(cx, |s, cx| {
                    s.dock_back(p);
                    cx.notify();
                })
            }))
            .on_action(|_: &Quit, _: &mut Window, cx: &mut App| cx.quit())
            .child(frame(p, Body::Fill, At::Window, served, side, self.frame_focus.contains_focused(window, cx), &t, &self.reg, &self.frame_focus, &self.store).flex_1())
    }
}
