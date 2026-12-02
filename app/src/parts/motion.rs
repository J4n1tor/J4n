//! The animation rules: at most 150 ms ease-out to open, close or collapse; the running dot pulses 0.5↔1 over 1.2 s; nothing
//! moves when idle; `Theme::motion` off stops all of it.
//!
//! The pulse is not a per-frame animation: gpui asks for a frame on every vsync while one runs, and with no cached views each
//! frame draws the whole window. A running dot instead reads its opacity from the clock and says it was drawn ([`PULSING`]);
//! the shell's [`PULSE_TICK`] timer draws the window again only while some dot pulses, about 12 times a second.

use crate::theme::Theme;
use gpui::{Animation, AnimationExt, AnyElement, ElementId, IntoElement, Styled, ease_out_quint};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The longest open, close or collapse.
pub const OPEN_MS: u64 = 150;
/// One pulse, 0.5 → 1 → 0.5.
const PULSE_MS: u64 = 1200;
/// How often the window is drawn again while a dot pulses.
pub const PULSE_TICK: Duration = Duration::from_millis(80);

/// Set when a pulsing dot was drawn; the shell's timer takes it and draws again.
pub static PULSING: AtomicBool = AtomicBool::new(false);

/// Whether a dot pulsed since the last call; clears the mark.
pub fn take_pulsing() -> bool {
    PULSING.swap(false, Ordering::Relaxed)
}

/// The running dot's pulse: its opacity from the clock, eased like a breath.
pub fn pulse<E: IntoElement + Styled + 'static>(theme: &Theme, el: E) -> AnyElement {
    if !theme.motion {
        return el.into_any_element();
    }
    PULSING.store(true, Ordering::Relaxed);
    let phase = (crate::now_ms() % PULSE_MS) as f32 / PULSE_MS as f32;
    // 0.5 at the ends, 1 in the middle.
    let lift = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    el.opacity(0.5 + 0.5 * lift).into_any_element()
}

/// Something that opens: fades in over [`OPEN_MS`], ease-out. Give it a new `id` each time it opens, or it plays once only.
pub fn appear<E: IntoElement + Styled + 'static>(theme: &Theme, id: impl Into<ElementId>, el: E) -> AnyElement {
    if !theme.motion {
        return el.into_any_element();
    }
    el.with_animation(id, Animation::new(Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()), |el, delta| el.opacity(delta))
        .into_any_element()
}
