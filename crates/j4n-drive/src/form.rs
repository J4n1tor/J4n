//! `j4n form`: questions drawn in a terminal and answered by keys, for what the app has no card for. A spec in JSON (a title and
//! questions: a choice, several picks, a line of text, yes or no) is drawn one question at a time under the ones answered; the keys
//! move and pick; the answers are printed as JSON when the last one is given (`{"answers": {id: …}}`), or `{"cancelled": true}`.
//!
//! The spec may be written by a model: its words lose every control character before they are drawn, and its sizes are bounded.

use serde_json::{Map, Value as Json, json};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::time::Duration;

/// The most questions a form holds, the most options a question offers, and the longest text answer and word.
pub const QUESTIONS: usize = 20;
pub const OPTIONS: usize = 50;
pub const TEXT_MAX: usize = 240;
const WORDS_MAX: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Choice,
    Multi,
    Text,
    YesNo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub kind: Kind,
    pub text: String,
    /// Each option's id and label.
    pub options: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub title: String,
    pub questions: Vec<Question>,
}

/// Words a spec gives, made safe to draw: no control character, on one line, bounded.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(WORDS_MAX).collect::<String>().trim().to_string()
}

/// A spec from its JSON: `{"title": …, "questions": [{"id", "kind": "choice|multi|text|yesno", "text", "options": ["a", {"id", "label"}]}]}`.
pub fn parse(text: &str) -> Result<Spec, String> {
    let v: Json = serde_json::from_str(text).map_err(|e| format!("the form is not JSON: {e}"))?;
    let qs = v["questions"].as_array().ok_or("a form has `questions`, a list")?;
    if qs.is_empty() || qs.len() > QUESTIONS {
        return Err(format!("a form has 1 to {QUESTIONS} questions"));
    }
    let mut questions: Vec<Question> = Vec::new();
    for (n, q) in qs.iter().enumerate() {
        let id = q["id"].as_str().map(clean).filter(|i| !i.is_empty() && i.len() <= 64).unwrap_or_else(|| format!("q{}", n + 1));
        if questions.iter().any(|p| p.id == id) {
            return Err(format!("the question id `{id}` is used twice"));
        }
        let kind = match q["kind"].as_str().unwrap_or("text") {
            "choice" => Kind::Choice,
            "multi" => Kind::Multi,
            "text" => Kind::Text,
            "yesno" | "yes-no" => Kind::YesNo,
            other => return Err(format!("`{other}` is no kind of question: choice, multi, text or yesno")),
        };
        let text = q["text"].as_str().map(clean).filter(|t| !t.is_empty()).ok_or_else(|| format!("question `{id}` has no `text`"))?;
        let options: Vec<(String, String)> = q["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| match o {
                Json::String(s) => Some((clean(s), clean(s))),
                Json::Object(_) => {
                    let id = o["id"].as_str().map(clean)?;
                    let label = o["label"].as_str().map(clean).filter(|l| !l.is_empty()).unwrap_or_else(|| id.clone());
                    Some((id, label))
                }
                _ => None,
            })
            .filter(|(id, _)| !id.is_empty())
            .collect();
        if matches!(kind, Kind::Choice | Kind::Multi) && (options.is_empty() || options.len() > OPTIONS) {
            return Err(format!("question `{id}` offers 1 to {OPTIONS} options"));
        }
        if options.iter().enumerate().any(|(i, o)| options[..i].iter().any(|p| p.0 == o.0)) {
            return Err(format!("question `{id}` offers an option twice"));
        }
        questions.push(Question { id, kind, text, options });
    }
    Ok(Spec { title: v["title"].as_str().map(clean).unwrap_or_default(), questions })
}

/// A key as the form reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Back,
    Esc,
    Interrupt,
    Char(char),
}

/// The keys in bytes a terminal sent (an arrow in either cursor mode; an Esc alone is Esc, one before another sequence is not).
pub fn keys(bytes: &[u8]) -> Vec<Key> {
    let mut out = Vec::new();
    let text = String::from_utf8_lossy(bytes);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        out.push(match c {
            '\x1b' if matches!(it.peek(), Some('[' | 'O')) => {
                it.next();
                // the parameters, then the final byte
                let mut last = None;
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() || d == '~' {
                        last = Some(d);
                        break;
                    }
                }
                match last {
                    Some('A') => Key::Up,
                    Some('B') => Key::Down,
                    Some('C') => Key::Right,
                    Some('D') => Key::Left,
                    Some('Z') => Key::Up,
                    _ => continue,
                }
            }
            '\x1b' => Key::Esc,
            '\r' | '\n' => Key::Enter,
            ' ' => Key::Space,
            '\x7f' | '\x08' => Key::Back,
            '\x03' | '\x04' => Key::Interrupt,
            '\t' => Key::Down,
            c if c.is_control() => continue,
            c => Key::Char(c),
        });
    }
    out
}

/// A form being answered.
#[derive(Debug, Clone)]
pub struct Form {
    pub spec: Spec,
    /// The question asked now.
    pub at: usize,
    /// The option the cursor is on.
    pub cursor: usize,
    /// The options picked of a multi question, and the text typed.
    picked: Vec<bool>,
    pub text: String,
    pub answers: Vec<Json>,
    /// Given (all answered) or cancelled; none while it is answered.
    pub end: Option<bool>,
}

impl Form {
    pub fn new(spec: Spec) -> Form {
        let mut f = Form { spec, at: 0, cursor: 0, picked: Vec::new(), text: String::new(), answers: Vec::new(), end: None };
        f.ask();
        f
    }

    fn q(&self) -> &Question {
        &self.spec.questions[self.at]
    }

    /// Set up the question `at`.
    fn ask(&mut self) {
        self.cursor = 0;
        self.text.clear();
        self.picked = vec![false; self.q().options.len()];
    }

    fn give(&mut self, answer: Json) {
        self.answers.push(answer);
        if self.at + 1 == self.spec.questions.len() {
            self.end = Some(true);
        } else {
            self.at += 1;
            self.ask();
        }
    }

    /// How many rows the cursor moves over: the options, or yes and no.
    fn rows(&self) -> usize {
        if self.q().kind == Kind::YesNo { 2 } else { self.q().options.len() }
    }

    pub fn key(&mut self, k: Key) {
        if self.end.is_some() {
            return;
        }
        if matches!(k, Key::Esc | Key::Interrupt) {
            self.end = Some(false);
            return;
        }
        let (kind, rows) = (self.q().kind, self.rows());
        match (kind, k) {
            (Kind::Text, Key::Char(c)) if self.text.chars().count() < TEXT_MAX => self.text.push(c),
            (Kind::Text, Key::Space) if self.text.chars().count() < TEXT_MAX => self.text.push(' '),
            (Kind::Text, Key::Back) => drop(self.text.pop()),
            (Kind::Text, Key::Enter) if !self.text.trim().is_empty() => self.give(json!(self.text.trim())),
            (Kind::Text, _) => {}
            (_, Key::Up | Key::Left) | (Kind::Choice | Kind::Multi, Key::Char('k')) => self.cursor = (self.cursor + rows - 1) % rows,
            (_, Key::Down | Key::Right) | (Kind::Choice | Kind::Multi, Key::Char('j')) => self.cursor = (self.cursor + 1) % rows,
            (Kind::YesNo, Key::Char('y' | 'Y')) => self.give(json!(true)),
            (Kind::YesNo, Key::Char('n' | 'N')) => self.give(json!(false)),
            (Kind::YesNo, Key::Enter) => self.give(json!(self.cursor == 0)),
            (Kind::Choice, Key::Char(d)) if d.to_digit(10).is_some_and(|n| n >= 1 && n as usize <= rows) => {
                let n = d.to_digit(10).map_or(0, |n| n as usize - 1);
                self.give(json!(self.q().options[n].0))
            }
            (Kind::Choice, Key::Enter | Key::Space) => self.give(json!(self.q().options[self.cursor].0)),
            (Kind::Multi, Key::Space) => self.picked[self.cursor] = !self.picked[self.cursor],
            (Kind::Multi, Key::Enter) => {
                let ids: Vec<&String> = self.q().options.iter().zip(&self.picked).filter(|(_, on)| **on).map(|(o, _)| &o.0).collect();
                self.give(json!(ids))
            }
            _ => {}
        }
    }

    /// The answers by question id, or that the form was cancelled.
    pub fn result(&self) -> Json {
        if self.end != Some(true) {
            return json!({ "cancelled": true });
        }
        let answers: Map<String, Json> = self.spec.questions.iter().zip(&self.answers).map(|(q, a)| (q.id.clone(), a.clone())).collect();
        json!({ "answers": answers })
    }

    /// The answer of a one-question form as the reply to an ask (`{"reply": "pick", "id": …}` or `text`); none when it was cancelled or
    /// holds more than one question. A yes or a no is never one: an approval is answered on its card, never by a form a model may word.
    pub fn reply(&self) -> Option<Json> {
        let ([q], [a], Some(true)) = (&self.spec.questions[..], &self.answers[..], self.end) else { return None };
        Some(match (q.kind, a) {
            (Kind::Choice, Json::String(id)) => json!({ "reply": "pick", "id": id }),
            (Kind::Text, Json::String(text)) => json!({ "reply": "text", "text": text }),
            _ => return None,
        })
    }

    /// The whole screen, drawn for `cols` × `rows`: the title, the questions answered (dim), the one asked now with its options or
    /// its line, and the keys that work on it.
    pub fn draw(&self, cols: usize, rows: usize) -> String {
        let cut = |s: &str, w: usize| s.chars().take(w.saturating_sub(4)).collect::<String>();
        let mut out = String::from("\x1b[?25l\x1b[H\x1b[2J");
        let mut line = |s: String| {
            out.push_str(&s);
            out.push_str("\x1b[0m\r\n");
        };
        line(String::new());
        if !self.spec.title.is_empty() {
            line(format!("  \x1b[1m{}", cut(&self.spec.title, cols)));
            line(String::new());
        }
        for (q, a) in self.spec.questions.iter().zip(&self.answers) {
            let said = match a {
                Json::String(id) => q.options.iter().find(|o| &o.0 == id).map_or(id.clone(), |o| o.1.clone()),
                Json::Bool(y) => if *y { "yes" } else { "no" }.to_string(),
                Json::Array(ids) => ids.iter().filter_map(Json::as_str).collect::<Vec<_>>().join(", "),
                _ => String::new(),
            };
            line(format!("  \x1b[32m✓\x1b[0m \x1b[2m{}\x1b[0m  {}", cut(&q.text, cols / 2), cut(&said, cols / 2)));
        }
        if self.end.is_some() {
            return out + "\x1b[?25h";
        }
        let q = self.q();
        let n = self.spec.questions.len();
        if !self.answers.is_empty() {
            line(String::new());
        }
        line(format!("  {}\x1b[1m{}", if n > 1 { format!("\x1b[2m{}/{n}\x1b[0m  ", self.at + 1) } else { String::new() }, cut(&q.text, cols.saturating_sub(8))));
        line(String::new());
        let mark = |on: bool, here: bool, s: &str| format!("  {} {}{}", if here { "\x1b[36m›\x1b[0m" } else { " " }, if here { "\x1b[1m" } else { "" }, if on { format!("\x1b[36m{s}") } else { s.to_string() });
        let hints = match q.kind {
            Kind::Text => {
                let shown: String = self.text.chars().rev().take(cols.saturating_sub(8)).collect::<Vec<_>>().into_iter().rev().collect();
                line(format!("  \x1b[36m›\x1b[0m {shown}"));
                "Enter answer · Esc cancel"
            }
            Kind::YesNo => {
                line(mark(false, self.cursor == 0, "yes"));
                line(mark(false, self.cursor == 1, "no"));
                "↑↓ move · y / n · Enter answer · Esc cancel"
            }
            Kind::Choice | Kind::Multi => {
                // the options that fit, kept round the cursor
                let room = rows.saturating_sub(10 + self.answers.len()).max(3);
                let first = self.cursor.saturating_sub(room.saturating_sub(1));
                for (i, (_, label)) in q.options.iter().enumerate().skip(first).take(room) {
                    let lead = match q.kind {
                        Kind::Multi => if self.picked[i] { "[x] " } else { "[ ] " }.to_string(),
                        _ if i < 9 => format!("\x1b[2m{}\x1b[22m ", i + 1),
                        _ => "  ".to_string(),
                    };
                    line(mark(q.kind == Kind::Multi && self.picked[i], self.cursor == i, &format!("{lead}{}", cut(label, cols.saturating_sub(8)))));
                }
                if q.kind == Kind::Multi { "↑↓ move · Space pick · Enter answer · Esc cancel" } else { "↑↓ move · 1-9 or Enter pick · Esc cancel" }
            }
        };
        line(String::new());
        line(format!("  \x1b[2m{hints}"));
        if q.kind == Kind::Text {
            // the terminal's own cursor, at the end of the line typed
            let row = out.matches("\r\n").count() - 2;
            let col = 5 + self.text.chars().count().min(cols.saturating_sub(8));
            out.push_str(&format!("\x1b[{row};{col}H\x1b[?25h"));
        }
        out
    }
}

/// The terminal in raw mode while it is held; its mode as it was when it is dropped.
pub struct Raw {
    fd: RawFd,
    was: libc::termios,
}

impl Raw {
    pub fn on(fd: RawFd) -> io::Result<Raw> {
        // SAFETY: a termios filled by tcgetattr on a descriptor the caller holds, then set back on it
        unsafe {
            let mut was: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut was) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = was;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(fd, libc::TCSANOW, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Raw { fd, was })
        }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: the mode read in `on`, set back on the same descriptor
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSANOW, &self.was);
        }
    }
}

/// The size of the terminal on `fd`, as columns and rows; 80 × 24 when it says none.
fn size(fd: RawFd) -> (usize, usize) {
    // SAFETY: TIOCGWINSZ fills a winsize the call owns
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0;
    if ok { (usize::from(ws.ws_col), usize::from(ws.ws_row)) } else { (80, 24) }
}

/// Answer `spec` on the terminal `tty` (its keys read, the form drawn on it), redrawn when a key comes or its size changes (polled: a
/// program in a box gets no signal for a resize). It ends unanswered once `gone` says the question went (answered elsewhere). The form
/// as it ended.
pub fn run(spec: Spec, tty: &mut std::fs::File, gone: &dyn Fn() -> bool) -> io::Result<Form> {
    let fd = tty.as_raw_fd();
    let raw = Raw::on(fd)?;
    let mut form = Form::new(spec);
    let mut shown = (String::new(), (0, 0));
    let mut buf = [0u8; 256];
    while form.end.is_none() {
        if gone() {
            form.end = Some(false);
            break;
        }
        let now = size(fd);
        let screen = form.draw(now.0, now.1);
        if shown.0 != screen || shown.1 != now {
            tty.write_all(screen.as_bytes())?;
            tty.flush()?;
            shown = (screen, now);
        }
        let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd the call owns
        if unsafe { libc::poll(&mut poll, 1, Duration::from_millis(200).as_millis() as i32) } <= 0 {
            continue;
        }
        let n = tty.read(&mut buf)?;
        if n == 0 {
            form.end = Some(false);
        }
        keys(&buf[..n]).into_iter().for_each(|k| form.key(k));
    }
    let (cols, rows) = size(fd);
    tty.write_all(form.draw(cols, rows).as_bytes())?;
    // what is printed after the form starts on a line of its own
    tty.write_all(b"\r\n")?;
    drop(raw);
    Ok(form)
}
