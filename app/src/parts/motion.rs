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
/// Set when a blinking caret (or a streaming tail on its clock) was drawn; the shell's caret timer draws again at the
/// next half period.
pub static BLINKING: AtomicBool = AtomicBool::new(false);
/// The caret's half period: on this long, off this long.
pub const BLINK_MS: u64 = 530;
/// The caret stays solid this long after a key.
const SOLID_AFTER_KEY_MS: u64 = 500;

/// Whether a dot pulsed since the last call; clears the mark.
pub fn take_pulsing() -> bool {
    PULSING.swap(false, Ordering::Relaxed)
}

/// Whether a caret blinked since the last call; clears the mark.
pub fn take_blinking() -> bool {
    BLINKING.swap(false, Ordering::Relaxed)
}

/// Whether a caret is drawn now: solid while typing and for a moment after (`last_key_ms`), or with motion off; else on for
/// [`BLINK_MS`], off for as long. A blinking caret says it was drawn, so the shell's timer draws the next half.
pub fn caret_shown(theme: &Theme, last_key_ms: u64, now: u64) -> bool {
    if !theme.motion || now.saturating_sub(last_key_ms) < SOLID_AFTER_KEY_MS {
        // Still asks for the frame that starts the blink.
        BLINKING.store(theme.motion, Ordering::Relaxed);
        return true;
    }
    BLINKING.store(true, Ordering::Relaxed);
    (now / BLINK_MS).is_multiple_of(2)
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

/// A count that asks to be looked at: it pulses twice over `ms` after `since_ms`, then stays still.
pub fn attention<E: IntoElement + Styled + 'static>(theme: &Theme, since_ms: u64, ms: u64, el: E) -> AnyElement {
    let gone = crate::now_ms().saturating_sub(since_ms);
    if !theme.motion || gone >= ms {
        return el.into_any_element();
    }
    PULSING.store(true, Ordering::Relaxed);
    let phase = gone as f32 / ms as f32;
    // 1 at the ends and between the two pulses, 0.35 at each pulse's middle.
    let dip = 0.5 - 0.5 * (phase * 2.0 * std::f32::consts::TAU).cos();
    el.opacity(1.0 - 0.65 * dip).into_any_element()
}

/// A dock or the drawer as it opens and closes: how many times it opened (a new key for its slide each time), and for
/// [`OPEN_MS`] after it closed, its size, so it can be drawn sliding shut.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockMotion {
    pub opened: u32,
    /// Open, or closed less than [`OPEN_MS`] ago.
    was_open: bool,
    size: f32,
    closed_at: Option<u64>,
}

impl DockMotion {
    /// The dock as drawn now: open or not, and its size. A dock that just closed keeps its size.
    pub fn step(&mut self, open: bool, size: f32, now: u64) {
        if open {
            // Opened from shut, or again while it was sliding shut.
            if !self.was_open || self.closed_at.is_some() {
                self.opened += 1;
            }
            self.closed_at = None;
            self.was_open = true;
            self.size = size;
            return;
        }
        if !self.was_open {
            return;
        }
        let at = *self.closed_at.get_or_insert(now);
        if now.saturating_sub(at) >= OPEN_MS {
            self.was_open = false;
            self.closed_at = None;
        }
    }

    /// The dock's size and when it closed, while it is closing; `None` once it has shut (or it is open).
    pub fn closing(&self, now: u64) -> Option<(f32, u64)> {
        let at = self.closed_at?;
        (now.saturating_sub(at) < OPEN_MS).then_some((self.size, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_dock_is_kept_for_its_slide_then_dropped() {
        let mut d = DockMotion::default();
        d.step(true, 400.0, 0);
        assert_eq!((d.opened, d.closing(0)), (1, None), "open: nothing closing");
        d.step(false, 0.0, 1_000);
        assert_eq!(d.closing(1_000), Some((400.0, 1_000)), "just closed: kept with its size");
        d.step(false, 0.0, 1_000 + OPEN_MS - 1);
        assert!(d.closing(1_000 + OPEN_MS - 1).is_some(), "kept until the slide ends");
        d.step(false, 0.0, 1_000 + OPEN_MS);
        assert_eq!(d.closing(1_000 + OPEN_MS), None, "dropped once it has shut");
        d.step(true, 300.0, 2_000);
        assert_eq!(d.opened, 2, "each open is a new slide");
        d.step(false, 0.0, 3_000);
        d.step(true, 300.0, 3_050);
        assert_eq!((d.opened, d.closing(3_050)), (3, None), "opened again while sliding shut: a new slide, nothing closing");
    }

    #[test]
    fn the_caret_is_solid_while_typing_and_with_motion_off() {
        let theme = Theme::new(crate::theme::Palette::default(), crate::theme::Mode::Dark, true);
        assert!(caret_shown(&theme, 10_000, 10_100), "just typed: solid");
        let on = caret_shown(&theme, 0, 2 * BLINK_MS);
        let off = caret_shown(&theme, 0, 3 * BLINK_MS);
        assert!(on && !off, "idle: on for a half period, off for the next");
        let still = Theme::new(crate::theme::Palette::default(), crate::theme::Mode::Dark, false);
        assert!(caret_shown(&still, 0, 3 * BLINK_MS), "motion off: solid");
    }
}
