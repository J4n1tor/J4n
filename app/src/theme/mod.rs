//! The theme: role tokens (never a colour in a view), the five palettes in both modes, and the one motion switch.
//!
//! The values are `palettes.toml`, the role tokens of `docs/dev/gpui-research/palettes.md` as that file ships them. A view asks
//! `cx.theme().t.accent`; the palette and the mode change at run time and every view is drawn again.

use crate::model::chat::Feed;
use crate::model::term_browser::TermColour;
use crate::private::Private;
use gpui::{App, Global, Hsla, Rgba, WindowAppearance};

const PALETTES: &str = include_str!("palettes.toml");

/// Declares the token struct and the setter that reads a token by its name in `palettes.toml`.
macro_rules! tokens {
    ($($name:ident),* $(,)?) => {
        /// Every role a view can colour with.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Tokens { $(pub $name: Hsla,)* }

        impl Default for Tokens {
            fn default() -> Self { Tokens { $($name: Hsla::default(),)* } }
        }

        impl Tokens {
            /// Sets the token named `name`; false when there is no such token.
            fn set(&mut self, name: &str, value: Hsla) -> bool {
                match name {
                    $(stringify!($name) => { self.$name = value; true })*
                    _ => false,
                }
            }

            /// The names of every token, in the order of the file.
            pub const NAMES: &[&str] = &[$(stringify!($name)),*];
        }
    };
}

tokens!(
    ground, sunken, raised, overlay, border_subtle, border_strong, text, text_muted, text_faint, accent, accent_hover, accent_fg,
    focus, selection, ok, warn, error, info, running, agent_1, agent_2, agent_3, agent_4, agent_5, agent_6, risk_low, risk_mid,
    risk_high, risk_high_bg, diff_add_bg, diff_add_fg, diff_del_bg, diff_del_fg, chart_1, chart_2, chart_3, chart_4, chart_5,
    chart_6, chart_7, chart_8, syn_keyword, syn_function, syn_type, syn_string, syn_number, syn_constant, syn_comment, ansi_0,
    ansi_1, ansi_2, ansi_3, ansi_4, ansi_5, ansi_6, ansi_7, ansi_8, ansi_9, ansi_10, ansi_11, ansi_12, ansi_13, ansi_14, ansi_15,
);

impl Tokens {
    /// The colour of agent slot `n` (1–6; any other number wraps).
    pub fn agent(&self, n: u8) -> Hsla {
        [self.agent_1, self.agent_2, self.agent_3, self.agent_4, self.agent_5, self.agent_6][(n.max(1) as usize - 1) % 6]
    }

    /// Chart series `n` (1–8, a fixed order per agent; any other number wraps).
    pub fn chart(&self, n: u8) -> Hsla {
        [self.chart_1, self.chart_2, self.chart_3, self.chart_4, self.chart_5, self.chart_6, self.chart_7, self.chart_8]
            [(n.max(1) as usize - 1) % 8]
    }

    /// A terminal run's colour: the palette's ANSI 16 for the first 16 indices, the xterm 6×6×6 cube and grey ramp for the rest,
    /// and an RGB the program set as it is.
    pub fn term(&self, c: &TermColour) -> Hsla {
        match c {
            TermColour::Index(n) if *n < 16 => self.ansi(*n),
            TermColour::Index(n) => {
                let (r, g, b) = xterm256(*n);
                Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }.into()
            }
            TermColour::Rgb(text) => hex(text).unwrap_or(self.text),
        }
    }

    /// The terminal's colour `n` of the ANSI 16.
    pub fn ansi(&self, n: u8) -> Hsla {
        [
            self.ansi_0, self.ansi_1, self.ansi_2, self.ansi_3, self.ansi_4, self.ansi_5, self.ansi_6, self.ansi_7, self.ansi_8,
            self.ansi_9, self.ansi_10, self.ansi_11, self.ansi_12, self.ansi_13, self.ansi_14, self.ansi_15,
        ][n as usize % 16]
    }
}

/// The five palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Palette {
    #[default]
    Tidewater,
    Verdigris,
    Lichen,
    Damson,
    Sumi,
}

impl Palette {
    pub const ALL: [Palette; 5] = [Palette::Tidewater, Palette::Verdigris, Palette::Lichen, Palette::Damson, Palette::Sumi];

    pub fn name(self) -> &'static str {
        match self {
            Palette::Tidewater => "tidewater",
            Palette::Verdigris => "verdigris",
            Palette::Lichen => "lichen",
            Palette::Damson => "damson",
            Palette::Sumi => "sumi",
        }
    }

    pub fn by_name(name: &str) -> Option<Palette> {
        Palette::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name))
    }

    pub fn next(self) -> Palette {
        let at = Palette::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Palette::ALL[(at + 1) % Palette::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }

    pub fn by_name(name: &str) -> Option<Mode> {
        match name {
            "dark" => Some(Mode::Dark),
            "light" => Some(Mode::Light),
            _ => None,
        }
    }

    /// The desktop's colour scheme.
    pub fn of(appearance: WindowAppearance) -> Mode {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        }
    }
}

/// The app's look: the tokens of the chosen palette and mode, and whether anything may move.
#[derive(Clone, Debug)]
pub struct Theme {
    pub t: Tokens,
    pub palette: Palette,
    pub mode: Mode,
    /// Off: no animation anywhere (the running dot holds still, collapses jump). The setting `app.motion`.
    pub motion: bool,
    /// The mode is the desktop's, read at start: `app.mode` set to `system`. Otherwise it is dark until one is chosen.
    pub follow: bool,
    /// `app.private`, what is left out while the screen is shared ([`crate::private`]).
    pub private: Private,
    /// `chat.steps`: a turn's steps in their place as they come, or folded under one chip.
    pub steps: Feed,
}

impl Global for Theme {}

impl Theme {
    pub fn new(palette: Palette, mode: Mode, motion: bool) -> Theme {
        Theme { t: tokens(palette, mode).unwrap_or_default(), palette, mode, motion, follow: false, private: Private::Off, steps: Feed::Live }
    }

    /// Dark or light, chosen here: the desktop's is no longer followed.
    pub fn flip_mode(&mut self) {
        let mode = if self.mode == Mode::Dark { Mode::Light } else { Mode::Dark };
        self.set(self.palette, mode);
        self.follow = false;
    }

    pub fn set(&mut self, palette: Palette, mode: Mode) {
        if let Some(t) = tokens(palette, mode) {
            self.t = t;
            self.palette = palette;
            self.mode = mode;
        }
    }
}

/// `cx.theme()` in any view.
pub trait ThemeExt {
    fn theme(&self) -> &Theme;
}

impl ThemeExt for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// The tokens of `[palette.<name>.<mode>]`, every token set; none when the file lacks the table or a token.
pub fn tokens(palette: Palette, mode: Mode) -> Option<Tokens> {
    let head = format!("[palette.{}.{}]", palette.name(), mode.name());
    let mut out = Tokens::default();
    let mut seen = 0;
    let mut inside = false;
    for line in PALETTES.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == head;
            continue;
        }
        if !inside {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else { continue };
        let Some(colour) = hex(value.trim().trim_matches('"')) else { continue };
        if out.set(name.trim(), colour) {
            seen += 1;
        }
    }
    (seen == Tokens::NAMES.len()).then_some(out)
}

/// Index 16–255 of the xterm palette: the 6×6×6 cube (each step 0, 95, 135, 175, 215, 255), then 24 greys from 8 by 10.
fn xterm256(n: u8) -> (u8, u8, u8) {
    if n >= 232 {
        let v = 8 + 10 * (n - 232);
        return (v, v, v);
    }
    let k = n.saturating_sub(16);
    let step = |x: u8| if x == 0 { 0 } else { 55 + 40 * x };
    (step(k / 36), step((k / 6) % 6), step(k % 6))
}

fn hex(text: &str) -> Option<Hsla> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    let c = Rgba { r: ((n >> 16) & 0xff) as f32 / 255.0, g: ((n >> 8) & 0xff) as f32 / 255.0, b: (n & 0xff) as f32 / 255.0, a: 1.0 };
    Some(c.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_256_colours_are_xterms_and_an_rgb_is_itself() {
        assert_eq!((xterm256(16), xterm256(21), xterm256(196), xterm256(231)), ((0, 0, 0), (0, 0, 255), (255, 0, 0), (255, 255, 255)));
        assert_eq!((xterm256(232), xterm256(255)), ((8, 8, 8), (238, 238, 238)));
        let t = Tokens { ansi_3: hex("#808000").unwrap(), ..Tokens::default() };
        assert_eq!(t.term(&TermColour::Index(3)), t.ansi_3, "the first 16 are the palette's");
        assert_eq!(t.term(&TermColour::Rgb("#0a141e".into())), hex("#0a141e").unwrap());
    }

    #[test]
    fn every_palette_has_every_token_in_both_modes() {
        for p in Palette::ALL {
            for m in [Mode::Dark, Mode::Light] {
                assert!(tokens(p, m).is_some(), "{} {} misses a token", p.name(), m.name());
            }
        }
    }

    #[test]
    fn the_modes_differ() {
        let dark = tokens(Palette::Sumi, Mode::Dark).unwrap();
        let light = tokens(Palette::Sumi, Mode::Light).unwrap();
        assert!(dark.ground.l < light.ground.l);
    }
}
