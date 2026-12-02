//! The colour of a line of terminal output: its SGR codes (`ESC [ … m`) read into runs of one style, so a line is shaped and
//! painted as a few runs, never one glyph at a time (`terminal.md` §2). The colours are indices into the palette's ANSI 16;
//! the view turns them into role tokens. Fragment Mono has one weight, so bold is read and dropped: emphasis is colour
//! (the mono family's faces are all there is). Every other escape is cut out of the text.
//!
//! This reads the fixture's lines until the core serves the terminal (topic `term`, §Data "Terminal"); then the grid comes
//! from an emulator's cells and the same runs are made from them.

use std::ops::Range;

/// One style: a foreground and a background from the ANSI 16 (none is the surface's own), and dim.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<u8>,
    pub bg: Option<u8>,
    pub dim: bool,
}

/// A line with its escapes cut out, and the byte ranges of its styled runs (default-style text has no run).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Styled {
    pub text: String,
    pub runs: Vec<(Range<usize>, Style)>,
}

pub fn parse(line: &str) -> Styled {
    let mut out = Styled::default();
    let mut style = Style::default();
    let mut start = 0;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.text.push(c);
            continue;
        }
        // CSI: ESC [ params final. Anything else after ESC is one dropped character.
        if chars.peek() != Some(&'[') {
            chars.next();
            continue;
        }
        chars.next();
        let mut params = String::new();
        let mut last = None;
        for p in chars.by_ref() {
            if ('\u{40}'..='\u{7e}').contains(&p) {
                last = Some(p);
                break;
            }
            params.push(p);
        }
        if last != Some('m') {
            continue;
        }
        let next = apply(style, &params);
        if next != style {
            push(&mut out, start, style);
            start = out.text.len();
            style = next;
        }
    }
    push(&mut out, start, style);
    out
}

fn push(out: &mut Styled, start: usize, style: Style) {
    if style != Style::default() && start < out.text.len() {
        out.runs.push((start..out.text.len(), style));
    }
}

/// One SGR sequence applied to a style: 0 reset, 2/22 dim, 30–37 and 90–97 foreground, 40–47 and 100–107 background,
/// 39/49 the surface's own, `38;5;n` / `48;5;n` for n under 16.
fn apply(mut s: Style, params: &str) -> Style {
    let codes: Vec<u16> = if params.is_empty() { vec![0] } else { params.split(';').map(|p| p.parse().unwrap_or(0)).collect() };
    let mut i = 0;
    while i < codes.len() {
        match codes[i] {
            0 => s = Style::default(),
            2 => s.dim = true,
            22 => s.dim = false,
            n @ 30..=37 => s.fg = Some((n - 30) as u8),
            n @ 90..=97 => s.fg = Some((n - 90 + 8) as u8),
            39 => s.fg = None,
            n @ 40..=47 => s.bg = Some((n - 40) as u8),
            n @ 100..=107 => s.bg = Some((n - 100 + 8) as u8),
            49 => s.bg = None,
            n @ (38 | 48) => {
                // Only the 16 are in the palette; a 256 or true colour keeps the surface's own.
                let pick = match codes.get(i + 1) {
                    Some(5) => {
                        let at = codes.get(i + 2).copied().filter(|c| *c < 16).map(|c| c as u8);
                        i += 2;
                        at
                    }
                    Some(2) => {
                        i += 4;
                        None
                    }
                    _ => None,
                };
                if n == 38 { s.fg = pick } else { s.bg = pick }
            }
            _ => {}
        }
        i += 1;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(n: u8) -> Style {
        Style { fg: Some(n), ..Style::default() }
    }

    #[test]
    fn plain_text_has_no_runs() {
        assert_eq!(parse("1 failed"), Styled { text: "1 failed".into(), runs: vec![] });
    }

    #[test]
    fn colours_make_runs_and_reset_ends_them() {
        let s = parse("\u{1b}[31mM\u{1b}[0m src/limits.py");
        assert_eq!(s.text, "M src/limits.py");
        assert_eq!(s.runs, vec![(0..1, fg(1))]);
    }

    #[test]
    fn bright_and_256_under_16() {
        let s = parse("\u{1b}[92mok\u{1b}[38;5;3m!\u{1b}[39m.");
        assert_eq!(s.text, "ok!.");
        assert_eq!(s.runs, vec![(0..2, fg(10)), (2..3, fg(3))]);
    }

    #[test]
    fn bold_is_dropped_and_other_escapes_cut() {
        let s = parse("\u{1b}[1;32mPASS\u{1b}[22m\u{1b}[2K x");
        assert_eq!(s.text, "PASS x");
        assert_eq!(s.runs, vec![(0..6, fg(2))]);
    }

    #[test]
    fn true_colour_keeps_the_surface() {
        let s = parse("\u{1b}[38;2;1;2;3ma\u{1b}[33mb");
        assert_eq!(s.text, "ab");
        assert_eq!(s.runs, vec![(1..2, fg(3))]);
    }
}
