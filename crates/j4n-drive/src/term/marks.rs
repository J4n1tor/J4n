//! A shell's prompt marks (OSC 133) and the command blocks they make: the shell an operator's terminal starts with says where its
//! prompt starts (`A`), where the typed line starts (`B`), where the output starts (`C`) and that the command ended, with its exit
//! status (`D;n`). The emulator drops these marks, so the bytes are read for them before it sees them, and each mark is taken with
//! the cursor where the emulator is at that byte.
//!
//! - **A block is copied out at `D`**: its command line, prompt and output leave the grid as text then, since the grid's rows move
//!   (a scroll, a full history, a clear, a resize). Only the command that runs is read live, from the screen.
//! - **Through the Redactor**, a logical line at a time (rows the terminal wrapped are read joined), as the screen is.
//! - **The shells' marks**: [`BASHRC`] and the files of [`zsh`] add them around the operator's own rc files, never in them.

use super::Sink;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use j4n_core::redact::Redactor;
use serde_json::{Value as Json, json};
use std::collections::VecDeque;
use std::time::Instant;

/// The blocks a session keeps, the lines of output a block keeps, and the longest line.
const KEPT: usize = 200;
const OUT_LINES: usize = 400;
const LINE_MAX: usize = 1000;
/// The blocks a value carries, and the lines of each.
const SENT: usize = 40;
const SENT_LINES: usize = 80;

/// One mark of the four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Prompt,
    Line,
    Output,
    Done(Option<i32>),
}

/// The OSC scanner, its state kept between two reads (a mark may be split by them).
#[derive(Debug, Default)]
pub struct Scan {
    /// 0 text, 1 after ESC, 2 in an OSC, 3 after ESC in an OSC, 4 in an OSC too long to be a mark.
    state: u8,
    body: Vec<u8>,
}

impl Scan {
    /// The marks in `bytes`, each with the offset just past its last byte.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, Mark)> {
        let mut out = Vec::new();
        for (i, &b) in bytes.iter().enumerate() {
            self.state = match (self.state, b) {
                (0 | 1, 0x1b) => 1,
                (1, b']') => {
                    self.body.clear();
                    2
                }
                (0 | 1, _) => 0,
                (2 | 4, 0x07) | (3, b'\\') => {
                    if let Some(m) = (self.state != 4).then(|| mark(&self.body)).flatten() {
                        out.push((i + 1, m));
                    }
                    0
                }
                (2 | 4, 0x1b) => 3,
                // an ESC in an OSC that is not its end ends it, and starts what follows
                (3, b']') => {
                    self.body.clear();
                    2
                }
                (3, _) => 0,
                (2, _) if self.body.len() < 16 => {
                    self.body.push(b);
                    2
                }
                _ => 4,
            };
        }
        out
    }
}

fn mark(body: &[u8]) -> Option<Mark> {
    let s = std::str::from_utf8(body).ok()?.strip_prefix("133;")?;
    let mut parts = s.split(';');
    Some(match parts.next()? {
        "A" => Mark::Prompt,
        "B" => Mark::Line,
        "C" => Mark::Output,
        "D" => Mark::Done(parts.next().and_then(|n| n.trim().parse().ok())),
        _ => return None,
    })
}

/// A command and what it wrote, copied out when it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub prompt: String,
    pub cmd: String,
    pub out: Vec<String>,
    pub exit: Option<i32>,
    pub ms: u64,
    /// When it started, in ms since the epoch.
    pub at_ms: u64,
}

impl Block {
    fn json(&self) -> Json {
        let more = self.out.len().saturating_sub(SENT_LINES);
        let mut v = json!({ "prompt": self.prompt, "cmd": self.cmd, "out": &self.out[..self.out.len().min(SENT_LINES)], "ms": self.ms, "at_ms": self.at_ms });
        if let Some(c) = self.exit {
            v["exit"] = json!(c);
        }
        if more > 0 {
            v["more"] = json!(more);
        }
        v
    }
}

/// A place in the grid: the line counted from the top of the history, and the column.
type At = (i64, usize);

/// The command that runs: where its output starts, its line, its prompt, and when it began.
#[derive(Debug, Clone)]
struct Running {
    from: i64,
    cmd: String,
    prompt: String,
    began: Instant,
    at_ms: u64,
}

/// What a session's marks made so far.
#[derive(Debug, Default)]
pub struct Marks {
    pub scan: Scan,
    /// A mark came: the shell speaks them.
    pub seen: bool,
    prompt: Option<At>,
    line: Option<At>,
    running: Option<Running>,
    pub done: VecDeque<Block>,
    /// The blocks made so far, those let go included.
    made: usize,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Hold the line above `abs` (counted from the top of the history) as the emulator's selection, which the emulator moves as rows
/// scroll, also once its history is full and the count from the top no longer moves; the line above, since nothing writes there
/// once the next line has begun (a write over a selection clears it). The selection is the app's to show nowhere else.
fn hold(term: &mut Term<Sink>, abs: i64) {
    let hist = term.grid().history_size() as i64;
    let line = abs - 1 - hist;
    term.selection = (line >= -hist).then(|| {
        let at = Point::new(Line(line as i32), Column(term.columns() - 1));
        let mut s = Selection::new(SelectionType::Simple, at, Side::Left);
        s.update(at, Side::Right);
        s
    });
}

/// The line [`hold`] holds, as it stands now, counted from the top of the history; `fallback` when the selection went (a clear, an
/// alternate screen, a new width).
fn held(term: &Term<Sink>, fallback: i64) -> i64 {
    let hist = term.grid().history_size() as i64;
    term.selection.as_ref().and_then(|s| s.to_range(term)).map_or(fallback, |r| hist + i64::from(r.start.line.0) + 1)
}

/// The cursor's place, counted from the top of the history.
fn here(term: &Term<Sink>) -> At {
    let g = term.grid();
    (g.history_size() as i64 + i64::from(g.cursor.point.line.0), g.cursor.point.column.0)
}

/// The logical lines of rows `[from, to)` (counted from the top of the history; rows the history no longer holds are left out), the
/// first from column `col`, each through the Redactor.
fn lines(term: &Term<Sink>, red: &Redactor, from: i64, to: i64, col: usize) -> Vec<String> {
    let g = term.grid();
    let (hist, screen, cols) = (g.history_size() as i64, term.screen_lines() as i64, term.columns());
    let (from, to) = (from.max(0), to.min(hist + screen));
    let mut out: Vec<String> = Vec::new();
    let mut joined = String::new();
    for abs in from..to {
        let row = &g[Line((abs - hist) as i32)];
        let start = if abs == from { col.min(cols) } else { 0 };
        for c in start..cols {
            let cell = &row[Column(c)];
            if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) && joined.len() < LINE_MAX {
                joined.push(if cell.flags.contains(Flags::HIDDEN) { ' ' } else { cell.c });
            }
        }
        if !row[Column(cols - 1)].flags.contains(Flags::WRAPLINE) {
            out.push(red.scrub(joined.trim_end()));
            joined.clear();
        }
    }
    if !joined.is_empty() {
        out.push(red.scrub(joined.trim_end()));
    }
    out
}

impl Marks {
    /// Take mark `m` with the emulator where the mark's byte left it.
    pub(super) fn take(&mut self, m: Mark, term: &mut Term<Sink>, red: &Redactor) {
        self.seen = true;
        let at = here(term);
        match m {
            Mark::Prompt => {
                (self.prompt, self.line) = (Some(at), None);
                hold(term, at.0);
            }
            Mark::Line => {
                self.line = Some(at);
                hold(term, at.0);
            }
            Mark::Output => {
                // where the typed line starts, as the emulator moved it since (an Enter at the foot of a full history scrolls it)
                let start = self.line.or(self.prompt).map_or(at, |(l, c)| (held(term, l), c));
                // the typed line ends where the output starts: on the line before the cursor once Enter moved it down
                let end = if at.1 == 0 { at.0 } else { at.0 + 1 };
                let cmd = lines(term, red, start.0, end.max(start.0 + 1), start.1).join(" ").trim().to_string();
                let prompt = match (self.prompt, self.line) {
                    (Some(p), Some(l)) if p.0 == l.0 => lines(term, red, start.0, start.0 + 1, p.1).first().map(|t| t.chars().take(l.1.saturating_sub(p.1)).collect::<String>().trim().to_string()).unwrap_or_default(),
                    _ => String::new(),
                };
                self.running = Some(Running { from: at.0, cmd, prompt, began: Instant::now(), at_ms: now_ms() });
                hold(term, at.0);
            }
            Mark::Done(exit) => {
                // a prompt with no command before it (an empty line, Ctrl+C at the prompt, the first prompt) makes no block
                let Some(r) = self.running.take() else { return };
                let end = if at.1 == 0 { at.0 } else { at.0 + 1 };
                let mut out = lines(term, red, held(term, r.from), end, 0);
                while out.last().is_some_and(String::is_empty) {
                    out.pop();
                }
                if out.len() > OUT_LINES {
                    out.drain(..out.len() - OUT_LINES);
                }
                if r.cmd.is_empty() && out.is_empty() {
                    return;
                }
                self.made += 1;
                self.done.push_back(Block { prompt: r.prompt, cmd: r.cmd, out, exit, ms: r.began.elapsed().as_millis() as u64, at_ms: r.at_ms });
                if self.done.len() > KEPT {
                    self.done.pop_front();
                }
            }
        }
    }

    /// What the value says of the marks: whether the shell speaks them, the last blocks (with `blocks` asked for), and the live part:
    /// the screen's row it starts on, and the command when one runs.
    pub(super) fn json(&self, term: &Term<Sink>, blocks: bool) -> Json {
        let hist = term.grid().history_size() as i64;
        let row = |abs: i64| (abs - hist).clamp(0, term.screen_lines() as i64 - 1);
        let mut v = json!({ "marks": self.seen, "count": self.made });
        if blocks {
            v["blocks"] = Json::Array(self.done.iter().skip(self.done.len().saturating_sub(SENT)).map(Block::json).collect());
        }
        if let Some(r) = &self.running {
            v["live"] = json!({ "from": row(held(term, r.from)), "cmd": r.cmd, "at_ms": r.at_ms });
        } else if let Some(p) = self.prompt {
            v["live"] = json!({ "from": row(held(term, p.0)) });
        }
        v
    }
}

/// The rc file of an operator's bash: the login files bash reads as a login shell (as the shell started before it had marks), then the
/// marks. `D` is said first, while `$?` is the command's; `A` and `B` go round the prompt at each prompt, after the operator's own
/// prompt command made it; `C` is said after the line is read (PS0).
pub const BASHRC: &str = r#"# Made by J4n for the operator's terminals in the app: the shell's own files, then its prompt marks (OSC 133).
[ -r /etc/profile ] && . /etc/profile
for __j4n_f in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -r "$__j4n_f" ]; then . "$__j4n_f"; break; fi
done
unset __j4n_f
__j4n_done() { local s=$?; printf '\e]133;D;%s\a' "$s"; return $s; }
__j4n_prompt() {
  case "$PS1" in *'133;A'*) ;; *) PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\]' ;; esac
  case "$PS0" in *'133;C'*) ;; *) PS0="$PS0"$'\e]133;C\a' ;; esac
}
if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
  PROMPT_COMMAND=(__j4n_done "${PROMPT_COMMAND[@]}" __j4n_prompt)
else
  PROMPT_COMMAND="__j4n_done"$'\n'"${PROMPT_COMMAND:-}"$'\n'"__j4n_prompt"
fi
"#;

/// The files of an operator's zsh, in a folder that `ZDOTDIR` names: its `.zshenv` gives `ZDOTDIR` back (the operator's, kept in
/// `J4N_ZDOTDIR`), reads the operator's own `.zshenv`, and hooks the marks: `D` as the first precmd, `C` as a preexec, `A` and `B` round
/// the prompt by a precmd that goes last (put there at the first prompt, after the operator's `.zshrc` added theirs).
pub fn zsh() -> [(&'static str, &'static str); 1] {
    [(
        ".zshenv",
        r#"# Made by J4n for the operator's terminals in the app: the shell's own files, then its prompt marks (OSC 133).
if [ -n "$J4N_ZDOTDIR" ]; then ZDOTDIR="$J4N_ZDOTDIR"; else unset ZDOTDIR; fi
unset J4N_ZDOTDIR
[ -r "${ZDOTDIR:-$HOME}/.zshenv" ] && . "${ZDOTDIR:-$HOME}/.zshenv"
if [[ -o interactive ]]; then
  __j4n_done() { print -n "\e]133;D;$?\a" }
  __j4n_run() { print -n "\e]133;C\a" }
  __j4n_prompt() { [[ "$PS1" == *'133;A'* ]] || PS1=$'%{\e]133;A\a%}'"$PS1"$'%{\e]133;B\a%}' }
  __j4n_first() { precmd_functions=(${precmd_functions:#__j4n_first} __j4n_prompt); __j4n_prompt }
  precmd_functions=(__j4n_done $precmd_functions __j4n_first)
  preexec_functions+=(__j4n_run)
fi
"#,
    )]
}
