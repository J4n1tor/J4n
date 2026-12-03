//! A shell line read as bash reads it, as far as J4n needs it: its statements (split at `;` and lines), the and-or lists they are
//! (`&&`, `||`), the pipelines in those (`|`) and the commands of each, with quotes, escapes, `$(…)`, `${…}` and heredoc bodies respected
//! (`go test -run 'A|B'` is one command). A `( … )` or `{ …; }` is one command that is not looked into. A line it cannot read plainly is
//! `None`: a backtick, a `&` that puts a command in the background, `if`, `for`, `while`, `case`, a function, `!`, `sh -c`/`eval`; its
//! callers keep their older, coarser reading there.
//!
//! One reader of what a line ran and what its exit says: what a run proves (`task::ran`), whether a line ran a command
//! (`report::runs_as`, `report::proves`) and the check that the doer already ran green. [`head`] is the one reading of which program a
//! command runs.

/// One word of a command: as written (`raw`), and with its quotes and escapes taken off (`text`; an expansion such as `$?` is kept as
/// written).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word {
    pub raw: String,
    pub text: String,
    /// The expansions bash makes in it (`$?`, `${PIPESTATUS[0]}`, `$HOME`, `$(…)`), as written, in order.
    pub vars: Vec<String>,
    /// A `$` in it that is no expansion (in single quotes, or escaped): what it prints is not its text with a value in place.
    pub plain_dollar: bool,
}

/// One command: its words, its redirections, or the group it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cmd {
    pub words: Vec<Word>,
    /// Its redirections: the operator and its target (`>` `/tmp/o`; `2>&1` is `>&` `1`; a heredoc is `<<` and its delimiter).
    pub redirs: Vec<(String, String)>,
    /// The inner text of the `( … )` or `{ …; }` it is.
    pub group: Option<String>,
    /// As written, its redirections in it.
    pub raw: String,
}

/// Commands joined by `|`: the pipeline ends as its last command does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pipeline {
    pub cmds: Vec<Cmd>,
    pub raw: String,
}

/// How two pipelines of an and-or list are joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    And,
    Or,
}

/// One statement: pipelines joined by `&&` and `||` (`joins[i]` joins `pipes[i]` and `pipes[i + 1]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stmt {
    pub pipes: Vec<Pipeline>,
    pub joins: Vec<Join>,
}

/// A whole line: its statements, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub stmts: Vec<Stmt>,
}

/// The words that start a compound command J4n does not read.
const KEYWORDS: [&str; 16] = ["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "function", "select", "coproc", "!"];

impl Cmd {
    /// Its words' texts.
    pub fn texts(&self) -> Vec<&str> {
        self.words.iter().map(|w| w.text.as_str()).collect()
    }

    /// The command as its words were written, without its redirections: what is kept of it as a line of its own.
    pub fn bare(&self) -> String {
        self.words.iter().map(|w| w.raw.as_str()).collect::<Vec<_>>().join(" ")
    }

    /// It goes to a folder and runs nothing: `cd x`.
    pub fn is_cd(&self) -> bool {
        self.group.is_none() && self.words.first().is_some_and(|w| w.text == "cd")
    }
}

impl Stmt {
    /// Its pipelines are joined by `&&` alone: each before the last ran and ended with exit 0 when the last ran.
    pub fn and_only(&self) -> bool {
        self.joins.iter().all(|j| *j == Join::And)
    }

    /// It goes to folders and runs nothing else: `cd a && cd b`.
    pub fn only_cds(&self) -> bool {
        self.and_only() && self.pipes.iter().all(|p| p.cmds.len() == 1 && p.cmds[0].is_cd())
    }
}

impl Line {
    /// The line's exit is each of its commands': one statement, its pipelines joined by `&&` alone, none of them a pipe or a group.
    pub fn each(&self) -> bool {
        self.stmts.len() == 1 && self.stmts[0].and_only() && self.stmts[0].pipes.iter().all(|p| p.cmds.len() == 1 && p.cmds[0].group.is_none())
    }

    /// Every command of the line, a group's as one command.
    pub fn cmds(&self) -> impl Iterator<Item = &Cmd> {
        self.stmts.iter().flat_map(|s| s.pipes.iter()).flat_map(|p| p.cmds.iter())
    }
}

/// What a statement says of `pipefail`: `Some(true)` for `set -o pipefail` (and `set -euo pipefail`, `set -eo pipefail`), `Some(false)` for
/// `set +o pipefail`; `None` for any other statement.
pub fn pipefail(stmt: &Stmt) -> Option<bool> {
    let [p] = stmt.pipes.as_slice() else { return None };
    let [c] = p.cmds.as_slice() else { return None };
    let w = c.texts();
    if w.first() != Some(&"set") {
        return None;
    }
    let at = w.iter().position(|x| *x == "pipefail")?;
    let flag = w.get(at.checked_sub(1)?)?;
    let on = |sign: char| flag.starts_with(sign) && !flag.starts_with("--") && flag.ends_with('o');
    if on('-') {
        Some(true)
    } else if on('+') {
        Some(false)
    } else {
        None
    }
}

/// Which exit an echo prints: `$?`, the last pipeline's, or `${PIPESTATUS[0]}`, its first command's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Last,
    First,
}

/// A statement that prints an exit and nothing else that varies: `echo "exit=$?"`, `echo EXIT ${PIPESTATUS[0]}`, `printf 'exit=$?\n'`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Echo {
    pub status: Status,
    before: String,
    after: String,
}

/// The statement as an [`Echo`], when it is one: `echo` (no flags) or `printf` (its format alone, no `%`), no redirection, and in its
/// words exactly one expansion, which is `$?` or `${PIPESTATUS[0]}`.
pub fn echo(stmt: &Stmt) -> Option<Echo> {
    let [p] = stmt.pipes.as_slice() else { return None };
    let [c] = p.cmds.as_slice() else { return None };
    if c.group.is_some() || !c.redirs.is_empty() {
        return None;
    }
    let (prog, args) = c.words.split_first()?;
    let vars: Vec<&String> = args.iter().flat_map(|w| w.vars.iter()).collect();
    let [var] = vars.as_slice() else { return None };
    let status = match var.as_str() {
        "$?" => Status::Last,
        "${PIPESTATUS[0]}" => Status::First,
        _ => return None,
    };
    if args.iter().any(|w| w.plain_dollar) || prog.text != prog.raw {
        return None;
    }
    let printed = match prog.text.as_str() {
        "echo" if !args.first().is_some_and(|a| a.text.starts_with('-')) => args.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
        "printf" if args.len() == 1 && !args[0].text.contains('%') => {
            let f = args[0].text.strip_suffix("\\n")?;
            if f.contains('\\') {
                return None;
            }
            f.to_string()
        }
        _ => return None,
    };
    let (before, after) = printed.split_once(var.as_str())?;
    Some(Echo { status, before: before.to_string(), after: after.to_string() })
}

impl Echo {
    /// The exit it printed in `out`: the one line of `out` that is its text with a whole number in place. None when no line, or more
    /// than one, is (the run printed the same text itself).
    pub fn exit(&self, out: &str) -> Option<i32> {
        self.exit_at(out, 0, 1)
    }

    /// The exit the `nth` of `of` echoes of this same text printed: the `nth` line of `out` that is its text with a number, when exactly
    /// `of` lines are. None when the count differs (one did not run, or a run printed the same text itself).
    pub fn exit_at(&self, out: &str, nth: usize, of: usize) -> Option<i32> {
        let found: Vec<i32> = out
            .lines()
            .filter_map(|l| {
                let n = l.trim_end().strip_prefix(&self.before)?.strip_suffix(&self.after)?;
                (!n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse::<i32>().ok()).flatten()
            })
            .collect();
        (found.len() == of).then(|| found.get(nth).copied()).flatten()
    }

    /// It prints what `other` prints, whichever exit it reads.
    pub fn same_text(&self, other: &Echo) -> bool {
        self.before == other.before && self.after == other.after
    }
}

/// What starts a program and is not it: `npx jest`, `env CI=1 jest`, `time make test`, `timeout 300 pytest`, `sh run_tests.sh`.
const LONE_WRAPPERS: &str = "npx bunx pnpx env time nice bash sh nohup stdbuf xvfb-run timeout";
/// The same in two words: `bundle exec rspec`, `uv run pytest`.
const PAIR_WRAPPERS: [(&str, &str); 12] = [
    ("bundle", "exec"), ("npm", "exec"), ("pnpm", "exec"), ("pnpm", "dlx"), ("yarn", "dlx"), ("uv", "run"), ("poetry", "run"), ("pipenv", "run"), ("pdm", "run"),
    ("hatch", "run"), ("rye", "run"), ("uv", "tool"),
];

/// Whether `w` is one of the words of `list`.
fn has_word(list: &str, w: &str) -> bool {
    list.split_whitespace().any(|x| x == w)
}

/// The flags of a wrapper that take the next word as their value.
fn takes_value(wrapper: &str, flag: &str) -> bool {
    matches!(
        (wrapper, flag),
        ("nice", "-n") | ("timeout", "-s" | "-k" | "--signal" | "--kill-after") | ("stdbuf", "-i" | "-o" | "-e") | ("xvfb-run", "-s" | "-n" | "-e" | "-f" | "-p" | "--server-args" | "--server-num") | ("env", "-u" | "-C" | "-S")
    )
}

/// The program a command runs and its arguments, the wrappers that start it taken off (`npx`, `bundle exec`, `uv run`, `env X=1`,
/// `timeout 300`, `nice -n 10`, `sh x.sh`, `python -m`; a `python` given a script runs the script), and the program as its file name.
/// `scripts/t test` keeps its path in the first part. The one reading of which program a command runs.
pub fn head<'a>(words: &[&'a str]) -> Option<(&'a str, &'a str, Vec<&'a str>)> {
    let mut w: Vec<&str> = words.to_vec();
    loop {
        while w.first().is_some_and(|x| x.contains('=') && !x.starts_with('-')) {
            w.remove(0);
        }
        let first = *w.first()?;
        let name = first.rsplit('/').next().unwrap_or(first);
        if has_word(LONE_WRAPPERS, name) && w.len() > 1 {
            w.remove(0);
            // the flags of a wrapper (`npx -y jest`), and the value of one that takes it (`nice -n 10`, `timeout -s KILL`)
            while w.len() > 1 && w[0].starts_with('-') {
                let flag = w.remove(0);
                if takes_value(name, flag) && w.len() > 1 {
                    w.remove(0);
                }
            }
            // `timeout` is given its duration first
            if name == "timeout" && w.len() > 1 {
                w.remove(0);
            }
        } else if w.len() > 2 && PAIR_WRAPPERS.iter().any(|(a, b)| *a == name && *b == w[1]) {
            w.drain(..2);
            while w.len() > 1 && w[0].starts_with('-') {
                w.remove(0);
            }
        } else if name.starts_with("python")
            && let Some(m) = w.iter().position(|x| *x == "-m").filter(|m| *m + 1 < w.len() && w[1..*m].iter().all(|f| f.starts_with('-')))
        {
            w.drain(..=m);
            break;
        } else if name.starts_with("python")
            && let Some(s) = w.iter().skip(1).position(|x| !x.starts_with('-')).map(|s| s + 1).filter(|s| w[*s].ends_with(".py") && w[1..*s].iter().all(|f| f.starts_with('-') && *f != "-c"))
        {
            w.drain(..s);
            break;
        } else {
            break;
        }
    }
    let path = *w.first()?;
    let name = path.rsplit('/').next().unwrap_or(path);
    Some((path, name, w[1..].to_vec()))
}

/// Reads `src` as statements; `None` where it cannot be read plainly (see the module's notes).
pub fn parse(src: &str) -> Option<Line> {
    let mut p = Parser { s: src.as_bytes(), src, i: 0, docs: Vec::new(), b: Build::default() };
    p.run()?;
    Some(p.b.line)
}

#[derive(Default)]
struct Build {
    line: Line,
    stmt: Stmt,
    pipe: Pipeline,
    cmd: Cmd,
    cmd_at: Option<(usize, usize)>,
    pipe_at: Option<(usize, usize)>,
    /// A `|`, `&&` or `||` waits for the command after it.
    open: bool,
}

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
    /// Heredocs whose bodies start at the next line: the delimiter, and whether leading tabs are taken off (`<<-`).
    docs: Vec<(String, bool)>,
    b: Build,
}

impl Parser<'_> {
    fn at(&self, k: usize) -> Option<u8> {
        self.s.get(self.i + k).copied()
    }

    fn run(&mut self) -> Option<()> {
        loop {
            self.blanks();
            let Some(c) = self.at(0) else { break };
            match c {
                b'\n' => {
                    self.i += 1;
                    self.bodies()?;
                    // a line after `|`, `&&` or `||` goes on with the same statement
                    if !self.b.open {
                        self.end_stmt()?;
                    }
                }
                b';' => {
                    if self.at(1) == Some(b';') || self.b.open {
                        return None;
                    }
                    self.i += 1;
                    self.end_stmt()?;
                }
                b'&' if self.at(1) == Some(b'&') => {
                    self.i += 2;
                    self.join(Join::And)?;
                }
                b'&' if self.at(1) == Some(b'>') => self.redirect(None)?,
                b'&' => return None,
                b'|' if self.at(1) == Some(b'|') => {
                    self.i += 2;
                    self.join(Join::Or)?;
                }
                b'|' => {
                    self.i += if self.at(1) == Some(b'&') { 2 } else { 1 };
                    self.end_cmd()?;
                    if self.b.pipe.cmds.is_empty() {
                        return None;
                    }
                    self.b.open = true;
                }
                b'#' if self.word_start() => {
                    while self.at(0).is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                b'(' => self.group(b'(', b')')?,
                b'{' if self.b.cmd.words.is_empty() && self.b.cmd.group.is_none() && self.at(1).is_some_and(|c| c == b' ' || c == b'\t' || c == b'\n') => self.group(b'{', b'}')?,
                b')' | b'`' => return None,
                b'<' | b'>' => self.redirect(None)?,
                b'0'..=b'9' if self.fd_redirect() => {
                    let from = self.i;
                    while self.at(0).is_some_and(|c| c.is_ascii_digit()) {
                        self.i += 1;
                    }
                    self.redirect(Some(from))?;
                }
                _ => {
                    let from = self.i;
                    let w = self.word()?;
                    if self.b.cmd.group.is_some() {
                        return None;
                    }
                    if self.b.cmd.words.is_empty() && w.raw == w.text && KEYWORDS.contains(&w.text.as_str()) {
                        return None;
                    }
                    self.b.cmd.words.push(w);
                    self.touch(from);
                }
            }
        }
        if !self.docs.is_empty() || self.b.open {
            return None;
        }
        self.end_stmt()
    }

    /// Spaces, tabs, and a `\` that joins the next line.
    fn blanks(&mut self) {
        loop {
            match (self.at(0), self.at(1)) {
                (Some(b' ' | b'\t' | b'\r'), _) => self.i += 1,
                (Some(b'\\'), Some(b'\n')) => self.i += 2,
                _ => return,
            }
        }
    }

    /// Nothing of a word is open: a `#` here starts a comment.
    fn word_start(&self) -> bool {
        self.i == 0 || matches!(self.s[self.i - 1], b' ' | b'\t' | b'\n' | b';' | b'&' | b'|' | b'(')
    }

    /// Digits right before `<` or `>`: a redirection of that descriptor (`2>&1`).
    fn fd_redirect(&self) -> bool {
        let mut k = 0;
        while self.at(k).is_some_and(|c| c.is_ascii_digit()) {
            k += 1;
        }
        matches!(self.at(k), Some(b'<' | b'>'))
    }

    fn touch(&mut self, from: usize) {
        let start = self.b.cmd_at.map_or(from, |(s, _)| s);
        self.b.cmd_at = Some((start, self.i));
        self.b.open = false;
    }

    fn end_cmd(&mut self) -> Option<()> {
        let Some((s, e)) = self.b.cmd_at.take() else { return Some(()) };
        let mut cmd = std::mem::take(&mut self.b.cmd);
        cmd.raw = self.src[s..e].trim().to_string();
        // a shell started on a line of its own, or `eval`, runs what J4n does not read
        let texts = cmd.texts();
        let shell = |w: &str| has_word("sh bash zsh dash", w.rsplit('/').next().unwrap_or(w));
        if texts.windows(2).any(|w| shell(w[0]) && w[1].starts_with('-') && w[1].ends_with('c')) || head(&texts).is_some_and(|(_, name, _)| name == "eval") {
            return None;
        }
        self.b.pipe.cmds.push(cmd);
        let start = self.b.pipe_at.map_or(s, |(ps, _)| ps);
        self.b.pipe_at = Some((start, e));
        Some(())
    }

    fn end_pipe(&mut self) -> Option<()> {
        self.end_cmd()?;
        let Some((s, e)) = self.b.pipe_at.take() else { return Some(()) };
        let mut pipe = std::mem::take(&mut self.b.pipe);
        pipe.raw = self.src[s..e].trim().to_string();
        self.b.stmt.pipes.push(pipe);
        Some(())
    }

    fn join(&mut self, j: Join) -> Option<()> {
        self.end_pipe()?;
        if self.b.open || self.b.stmt.pipes.len() != self.b.stmt.joins.len() + 1 {
            return None;
        }
        self.b.stmt.joins.push(j);
        self.b.open = true;
        Some(())
    }

    fn end_stmt(&mut self) -> Option<()> {
        self.end_pipe()?;
        if self.b.stmt.pipes.is_empty() {
            return Some(());
        }
        if self.b.stmt.pipes.len() != self.b.stmt.joins.len() + 1 {
            return None;
        }
        let stmt = std::mem::take(&mut self.b.stmt);
        self.b.line.stmts.push(stmt);
        Some(())
    }

    /// The bodies of the heredocs of the line just ended: each up to its delimiter on a line of its own.
    fn bodies(&mut self) -> Option<()> {
        for (delim, tabs) in std::mem::take(&mut self.docs) {
            loop {
                let end = self.s[self.i..].iter().position(|c| *c == b'\n').map_or(self.s.len(), |n| self.i + n);
                let l = &self.src[self.i..end];
                let l = if tabs { l.trim_start_matches('\t') } else { l };
                let done = l.trim_end_matches('\r') == delim;
                if end >= self.s.len() && !done {
                    return None;
                }
                self.i = (end + 1).min(self.s.len());
                if done {
                    break;
                }
            }
        }
        Some(())
    }

    /// A `( … )` or `{ …; }`: the command it is, its inside not read.
    fn group(&mut self, open: u8, close: u8) -> Option<()> {
        if !self.b.cmd.words.is_empty() || self.b.cmd.group.is_some() {
            return None;
        }
        let from = self.i;
        self.i += 1;
        let mut depth = 1;
        while depth > 0 {
            let c = self.at(0)?;
            match c {
                b'\'' => self.skip_single()?,
                b'"' => self.skip_double()?,
                b'\\' => self.i += 2,
                c if c == open => {
                    depth += 1;
                    self.i += 1;
                }
                c if c == close => {
                    depth -= 1;
                    self.i += 1;
                }
                _ => self.i += 1,
            }
        }
        self.b.cmd.group = Some(self.src[from + 1..self.i - 1].trim().to_string());
        self.touch(from);
        Some(())
    }

    fn skip_single(&mut self) -> Option<()> {
        self.i += 1;
        let n = self.s[self.i..].iter().position(|c| *c == b'\'')?;
        self.i += n + 1;
        Some(())
    }

    fn skip_double(&mut self) -> Option<()> {
        self.i += 1;
        loop {
            match self.at(0)? {
                b'\\' => self.i += 2,
                b'"' => {
                    self.i += 1;
                    return Some(());
                }
                _ => self.i += 1,
            }
        }
    }

    /// A redirection at the cursor (`from`: where its descriptor's digits began): its operator, then its target.
    fn redirect(&mut self, from: Option<usize>) -> Option<()> {
        let start = from.unwrap_or(self.i);
        let rest = &self.src[self.i..];
        const OPS: [&str; 12] = ["&>>", "<<<", "<<-", "&>", ">>", ">|", ">&", "<<", "<&", "<>", ">", "<"];
        let op = OPS.iter().find(|o| rest.starts_with(**o))?.to_string();
        self.i += op.len();
        self.blanks();
        let target = if (op == ">&" || op == "<&") && self.at(0).is_some_and(|c| c.is_ascii_digit() || c == b'-') {
            let s = self.i;
            while self.at(0).is_some_and(|c| c.is_ascii_digit() || c == b'-') {
                self.i += 1;
            }
            self.src[s..self.i].to_string()
        } else {
            match self.at(0) {
                None | Some(b'\n' | b';' | b'&' | b'|' | b'<' | b'>' | b'(' | b')') => return None,
                _ => self.word()?.text,
            }
        };
        if op == "<<" || op == "<<-" {
            self.docs.push((target.clone(), op == "<<-"));
        }
        self.b.cmd.redirs.push((op, target));
        self.touch(start);
        Some(())
    }

    /// A word at the cursor, up to a blank or an operator outside quotes.
    fn word(&mut self) -> Option<Word> {
        let from = self.i;
        let mut text: Vec<u8> = Vec::new();
        let mut w = Word::default();
        while let Some(c) = self.at(0) {
            match c {
                b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'<' | b'>' | b'(' | b')' => break,
                b'`' => return None,
                b'\\' => {
                    match self.at(1) {
                        Some(b'\n') => {}
                        Some(n) => {
                            if n == b'$' {
                                w.plain_dollar = true;
                            }
                            text.push(n);
                        }
                        None => return None,
                    }
                    self.i += 2;
                }
                b'\'' => {
                    let s = self.i + 1;
                    self.skip_single()?;
                    let inner = &self.s[s..self.i - 1];
                    w.plain_dollar |= inner.contains(&b'$');
                    text.extend_from_slice(inner);
                }
                b'"' => {
                    self.i += 1;
                    loop {
                        match self.at(0)? {
                            b'"' => {
                                self.i += 1;
                                break;
                            }
                            b'`' => return None,
                            b'\\' => {
                                let n = self.at(1)?;
                                if matches!(n, b'$' | b'`' | b'"' | b'\\' | b'\n') {
                                    if n == b'$' {
                                        w.plain_dollar = true;
                                    }
                                    if n != b'\n' {
                                        text.push(n);
                                    }
                                } else {
                                    text.extend_from_slice(&[b'\\', n]);
                                }
                                self.i += 2;
                            }
                            b'$' => self.dollar(&mut text, &mut w)?,
                            c => {
                                text.push(c);
                                self.i += 1;
                            }
                        }
                    }
                }
                b'$' if self.at(1) == Some(b'\'') => {
                    // ANSI-C quotes: taken as written
                    self.i += 1;
                    let s = self.i + 1;
                    self.skip_single()?;
                    let inner = &self.s[s..self.i - 1];
                    w.plain_dollar |= inner.contains(&b'$');
                    text.extend_from_slice(inner);
                }
                b'$' => self.dollar(&mut text, &mut w)?,
                c => {
                    text.push(c);
                    self.i += 1;
                }
            }
        }
        w.raw = self.src[from..self.i].to_string();
        w.text = String::from_utf8_lossy(&text).into_owned();
        Some(w)
    }

    /// An expansion at the cursor, kept as written in the word's text and said in its `vars`: `$?`, `$x`, `${…}`, `$(…)`, `$((…))`.
    fn dollar(&mut self, text: &mut Vec<u8>, w: &mut Word) -> Option<()> {
        let from = self.i;
        match self.at(1) {
            Some(b'(') => {
                self.i += 1;
                let mut depth = 0;
                loop {
                    match self.at(0)? {
                        b'(' => {
                            depth += 1;
                            self.i += 1;
                        }
                        b')' => {
                            depth -= 1;
                            self.i += 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        b'\'' => self.skip_single()?,
                        b'"' => self.skip_double()?,
                        b'\\' => self.i += 2,
                        b'`' => return None,
                        _ => self.i += 1,
                    }
                }
            }
            Some(b'{') => {
                let n = self.s[self.i..].iter().position(|c| *c == b'}')?;
                self.i += n + 1;
            }
            Some(c) if matches!(c, b'?' | b'!' | b'$' | b'#' | b'@' | b'*' | b'-') || c.is_ascii_digit() => self.i += 2,
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => {
                self.i += 1;
                while self.at(0).is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
                    self.i += 1;
                }
            }
            // a `$` alone is itself
            _ => {
                text.push(b'$');
                self.i += 1;
                w.plain_dollar = true;
                return Some(());
            }
        }
        let var = &self.src[from..self.i];
        text.extend_from_slice(var.as_bytes());
        w.vars.push(var.to_string());
        Some(())
    }
}
