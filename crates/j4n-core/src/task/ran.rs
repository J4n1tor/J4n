//! What the shell lines of a run show, read by code and never by a model.
//!
//! **What the rule `stuck` counts**: the fold `failing` is the commands that failed in a row, and two lines that failed are
//! not attempts of the doer's own: a line the Gate refused (the doer was told no, and nothing ran) and the first run of the project's
//! tests before the task changed anything (it is red because the task is about making it green). The engine marks such a `run.shell`
//! with `uncounted`, and the fold skips it: it neither counts nor starts the count again.
//!
//! **What is proved since the last change** (OPERATOR OP3, law 16): the lines that ended with exit 0 after the run's last change, each of
//! their commands ending as the line did (`&&` alone: a pipe ends as its last command does). A line of several statements or a pipe is read
//! as bash reads it ([`crate::shline`]): a test in it proves its own command when its exit is known, as the line's own exit (its last
//! statement, no pipe, or `set -o pipefail` first) or as the next statement prints it (`T; echo "exit=$?"`, `T | tail; echo
//! "exit=${PIPESTATUS[0]}"`), read from the line's output; that command, with the `cd`s it ran after, is kept, not the whole line. A test
//! or check that fails after them takes the green test lines back; a line that ends with another exit takes them back unless each test in
//! it showed exit 0. A claim is held against this (`claim` rows), and `task.settled.green` hands the lines on, so the project's check is not
//! run again when the doer already ran it green.
//!
//! **What a change is**, read before the line's exit (a line that fails may have written first) and where it stands in the line (`pytest -q &&
//! sed -i …` leaves the work changed since the tests), two ways:
//! - a line that is no test or check and surely writes the work is a change: a `run.changed`, a file written by a redirect, `tee`, `sed -i`,
//!   a copy or a move; a removal; a git verb that rewrites the tree (`checkout`, `reset`, `stash`, …); a formatter that writes; a package
//!   tool that adds or removes. Nothing before it proves anything. A scratch file written outside the task's folder (`cat > /tmp/x`,
//!   `mkdir -p /tmp/y`) is none.
//! - a line the Gate reads as one that may write, and J4n cannot read further (`make`, `python x.py`), takes back the lines handed on
//!   (`green`: the check and the done-when are not proved by a run from before it) but not the claim's evidence: the doer is not held for
//!   saying the tests pass after it, and the project's check runs again. A git verb that leaves the tree as it is (`add`, `commit`, `push`,
//!   `tag`) and `gh` (but `pr checkout`, `repo clone`) are neither: a commit after the tests keeps their proof.
//!
//! **Where a line ran**: a line in a folder below the task's (`cd api && pytest -q`) proves nothing of the same command at the
//! task's folder. A doer whose shell keeps its folder from line to line (claude's Bash: [`Ran::new`]'s `keeps`) is followed through its
//! `cd`s, and a green line it ran elsewhere is kept with that `cd` in front, so `report::proves` sees where it ran.

use crate::gate::danger::SAFE_RUNNERS;

/// The most lines kept as green.
const GREEN_MAX: usize = 8;
/// The longest line kept as green.
const LINE_MAX: usize = 300;

/// Test runners by their own name, however they are started (`npx jest`, `bundle exec rspec`, `python -m tox`).
const RUNNERS: [&str; 22] = [
    "pytest", "py.test", "unittest", "nosetests", "tox", "nox", "jest", "vitest", "mocha", "ava", "jasmine", "karma", "rspec", "phpunit", "pest", "ctest",
    "behave", "cucumber", "busted", "prove", "tap", "trial",
];
/// The tools whose verb says what they run: `bun test`, `mvn verify`, `./gradlew check`, `dotnet test`. A project's own script (a path,
/// `scripts/t test`, `./manage.py test`) is read the same way.
const TOOLS: &str = "npm pnpm yarn bun deno go cargo mvn mvnw gradle gradlew dotnet swift mix make just task rake lein sbt stack cabal zig flutter dart bazel bazelisk";
/// The verbs of [`TOOLS`] that run the tests; a package's script `test:unit` (`npm run test:unit`) is one too.
const TEST_VERBS: [&str; 2] = ["test", "tests"];
/// The tools given goals or targets, any of which may be the tests (`mvn -pl api test`, `mvn clean verify`, `make -C api test`).
const GOAL_TOOLS: &str = "mvn mvnw gradle gradlew make just task rake bazel bazelisk";
/// The verbs of [`TOOLS`] that check the work (`cargo check` only compiles: it is no test, and not one of these).
const CHECK_VERBS: [&str; 2] = ["check", "verify"];
/// The git verbs that rewrite the work tree; `add`, `commit`, `push`, `tag` and the readers leave it as it is.
const GIT_TREE: &str = "checkout switch restore reset apply am cherry-pick revert merge rebase pull stash rm mv clean";
/// Programs that remove what they are given.
const REMOVERS: &str = "rm rmdir unlink shred truncate";
/// Formatters, which rewrite the files they read unless told only to check.
const FORMATTERS: &str = "black isort autopep8 autoflake rustfmt";
/// Linters, and the formatters [`alters`] reads by their flags.
const LINTERS: &str = "ruff gofmt goimports prettier biome eslint mypy pyright flake8 pylint tsc shellcheck";
/// The verbs of a package tool that change the project's manifest or lock (`npm install`, `cargo add`, `uv lock`, `go mod tidy`).
const PACKAGE_VERBS: &str = "install i add remove rm uninstall update upgrade up lock tidy get";
const PACKAGE_TOOLS: &str = "npm pnpm yarn bun cargo uv poetry pdm pipenv go composer bundle";

/// The shell lines of one run, as far as they tell a failure from an attempt, and what they prove.
#[derive(Default)]
pub(super) struct Ran {
    /// The lines the Gate refused whose result has not come yet.
    blocked: Vec<String>,
    /// The task said it changed something.
    changed: bool,
    /// A run of the tests was seen.
    tested: bool,
    /// The lines that ended with exit 0 since the last change and since the last line that may have written, oldest first: what is handed on.
    green: Vec<String>,
    /// The test and check lines that ended with exit 0 since the last change: what a claim that the tests pass is held against.
    tests: Vec<String>,
    /// The doer's shell keeps its folder from line to line, so a `cd` stays for the lines after it.
    keeps: bool,
    /// The task's folder, as text: an absolute `cd` into it is a folder below it.
    dir: String,
    /// Where the doer's shell stands, below the task's folder (empty: at it), when it keeps its folder.
    cwd: String,
    /// A cell of the run sent a move Jev picked to a terminal session the task started (a `term_send` host row `by: jev`).
    drove: bool,
}

impl Ran {
    /// The lines of a run in `dir`; `keeps`: the doer's shell keeps its folder from line to line (a doer that is steered live keeps one
    /// shell for its run, as claude's Bash does).
    pub(crate) fn new(dir: &std::path::Path, keeps: bool) -> Ran {
        Ran { keeps, dir: dir.to_string_lossy().trim_end_matches('/').to_string(), ..Ran::default() }
    }

    /// The Gate said no to this line.
    pub(crate) fn refuse(&mut self, cmd: &str) {
        self.blocked.push(cmd.trim().to_string());
    }

    /// A cell's host rows (`py.cell`'s `host`): a `term_send` whose move Jev picked is evidence that the run drove a program. Sessions are
    /// the task's own (`Terms` keys them by task), so no other task's game counts.
    pub(crate) fn cell(&mut self, host: &serde_json::Value) {
        let jev = |r: &serde_json::Value| r["tool"] == "term_send" && r["by"] == "jev";
        self.drove |= host.as_array().is_some_and(|rows| rows.iter().any(jev));
    }

    /// A change: nothing that ran before it proves the work as it is now.
    pub(crate) fn change(&mut self) {
        self.changed = true;
        self.green.clear();
        self.tests.clear();
    }

    /// A line ended with `exit`, having printed `out`. Why it is not a failed attempt: `refused`, or `first test`; `None` for every other
    /// line, and for one that worked.
    pub(crate) fn uncounted(&mut self, cmd: &str, exit: i32, out: &str) -> Option<&'static str> {
        let cmd = cmd.trim();
        if let Some(at) = self.blocked.iter().position(|b| b == cmd) {
            self.blocked.remove(at);
            return (exit != 0).then_some("refused");
        }
        match crate::shline::parse(cmd) {
            Some(line) if line.each() => self.prove_each(cmd, &line, exit),
            Some(line) => self.prove_parts(&line, exit, out),
            None => self.prove(cmd, exit),
        }
        self.moved(cmd, exit);
        let first = !self.tested && test_run(cmd);
        self.tested |= first;
        (first && !self.changed && exit != 0).then_some("first test")
    }

    /// A line whose exit is each of its commands' (`&&` alone, no pipe), read in order: a write after the tests (`pytest -q && sed -i …`)
    /// leaves the work changed since them, and one before them (`sed -i … && pytest -q`) is a change they ran after. A line that ended
    /// well is green as a whole, with the folder it ran in when that is not the task's; one that tests is evidence for a claim too.
    fn prove_each(&mut self, cmd: &str, line: &crate::shline::Line, exit: i32) {
        let pipes = &line.stmts[0].pipes;
        let check: Vec<bool> = pipes.iter().map(|p| checks(&p.raw)).collect();
        let last = check.iter().rposition(|c| *c);
        let mut after = (false, false);
        for (i, p) in pipes.iter().enumerate().filter(|(i, _)| !check[*i]) {
            let (w, m) = (self.writes(p), self.may_write(p));
            if last.is_some_and(|l| i > l) {
                after = (after.0 || w, after.1 || m);
            } else if w {
                self.change();
            } else if m {
                self.green.clear();
            }
        }
        if exit != 0 {
            if last.is_some() {
                self.take_back();
            }
        } else if !crate::report::only_cds(cmd) {
            self.keep(cmd, last.is_some());
        }
        if after.0 {
            self.change();
        } else if after.1 {
            self.green.clear();
        }
    }

    /// A line of statements, or of pipes: each statement read in order. A write is a change where it stands. A test (the last pipeline
    /// of an and-or list joined by `&&` alone, whose first command tests) proves its own command when its exit is known: it is the line's
    /// last statement and no pipe stands for it (or `set -o pipefail` came first), or the next statement prints it (`; echo "exit=$?"`, after a
    /// pipe `"exit=${PIPESTATUS[0]}"`) and `out` has that one line. Exit 0 keeps the test's command, with the `cd`s it ran after; another
    /// exit takes the green tests back. A line that ends with another exit takes them back unless each statement in it that tests showed
    /// exit 0 (`T; echo "exit=$?"; python3 -c …` that ends 1 for the python keeps them; `T || exit 1` and `T; exit $?` do not).
    fn prove_parts(&mut self, line: &crate::shline::Line, exit: i32, out: &str) {
        use crate::shline::{Status, echo, pipefail};
        let (mut fail, mut cds) = (false, Vec::<String>::new());
        // every statement that tests showed exit 0: a red line exit is then another command's
        let mut shown = true;
        let n = line.stmts.len();
        // the echoes of the line: two that print the same text are told apart by their order, when the output has as many such lines
        let echoes: Vec<Option<crate::shline::Echo>> = line.stmts.iter().map(echo).collect();
        for (si, st) in line.stmts.iter().enumerate() {
            if let Some(on) = pipefail(st) {
                fail = on;
                continue;
            }
            for p in st.pipes.iter().filter(|p| !checks(&p.raw)) {
                if self.writes(p) {
                    self.change();
                } else if self.may_write(p) {
                    self.green.clear();
                }
            }
            // the folders the statement goes to, for the statements after it: each `cd` of its own (`cd api && source …`, `cd api || exit
            // 1`), as if it went there, and a `{ cd x; }`; not one in a pipe or a `( … )`, which run in a shell of their own
            let went: Vec<String> = st
                .pipes
                .iter()
                .filter(|p| p.cmds.len() == 1)
                .flat_map(|p| {
                    let c = &p.cmds[0];
                    match &c.group {
                        Some(inner) if c.raw.starts_with('{') => crate::report::cds(inner).into_iter().map(|to| format!("cd {to}")).collect(),
                        Some(_) => Vec::new(),
                        None if c.is_cd() => vec![c.bare()],
                        None => Vec::new(),
                    }
                })
                .collect();
            'test: {
                if st.only_cds() {
                    break 'test;
                }
                let t = &st.pipes[st.pipes.len() - 1];
                let first = &t.cmds[0];
                if !st.and_only() || first.group.is_some() || !checks(&first.raw) {
                    shown &= !st.pipes.iter().any(|p| checks(&p.raw));
                    break 'test;
                }
                let piped = t.cmds.len() > 1;
                let known = if si + 1 == n {
                    (!piped || fail).then_some(exit)
                } else {
                    // `${PIPESTATUS[0]}` is the first command's of the last pipeline that ran: none before the test may be a pipe
                    let clean = st.pipes[..st.pipes.len() - 1].iter().all(|p| p.cmds.len() == 1);
                    echoes[si + 1].as_ref().filter(|e| if e.status == Status::Last { !piped || fail } else { clean }).and_then(|e| {
                        let same: Vec<usize> = echoes.iter().enumerate().filter(|(_, x)| x.as_ref().is_some_and(|x| x.same_text(e))).map(|(i, _)| i).collect();
                        e.exit_at(out, same.iter().position(|i| *i == si + 1)?, same.len())
                    })
                };
                shown &= known == Some(0);
                match known {
                    Some(0) => {
                        let mut at = cds.clone();
                        at.extend(st.pipes[..st.pipes.len() - 1].iter().filter(|p| p.cmds.len() == 1 && p.cmds[0].is_cd()).map(|p| p.cmds[0].bare()));
                        at.push(first.bare());
                        self.keep(&at.join(" && "), true);
                    }
                    Some(_) => self.take_back(),
                    None => {}
                }
            }
            cds.extend(went);
        }
        if exit != 0 && !shown {
            self.take_back();
        }
    }

    /// A pipeline that surely writes the work: [`alters`], unless all it writes is outside the task's folder ([`Self::outside`]).
    fn writes(&self, p: &crate::shline::Pipeline) -> bool {
        !self.outside(p) && alters(&p.raw)
    }

    /// A pipeline that may write the work ([`may_alter`]), unless all it writes is outside the task's folder.
    fn may_write(&self, p: &crate::shline::Pipeline) -> bool {
        !self.outside(p) && may_alter(&p.raw)
    }

    /// A pipeline that writes only outside the task's folder: each command is `cat`, `echo`, `printf`, `mkdir`, `tee` or `touch`, every
    /// file it is given to write and every redirection it writes to is an absolute path out of the folder (or `/dev/null`), and none has
    /// a `$`, a `~` or a `..`: a scratch file in `/tmp` is no change of the work.
    fn outside(&self, p: &crate::shline::Pipeline) -> bool {
        let out = |t: &str| {
            t == "/dev/null"
                || (t.starts_with('/') && !t.contains(['$', '~']) && !t.split('/').any(|c| c == "..") && !self.dir.is_empty() && t != self.dir && !t.starts_with(&format!("{}/", self.dir)))
        };
        let writes = |op: &str| op.contains('>') && op != ">&";
        let made = |c: &crate::shline::Cmd| c.redirs.iter().any(|(op, _)| writes(op)) || c.words.first().is_some_and(|w| matches!(w.text.as_str(), "mkdir" | "tee" | "touch"));
        p.cmds.iter().any(made)
            && p.cmds.iter().all(|c| {
                let words = c.texts();
                let Some((_, name, args)) = c.group.is_none().then(|| head(&words)).flatten() else { return false };
                let given = match name {
                    "cat" | "echo" | "printf" => true,
                    "mkdir" | "tee" | "touch" => args.iter().filter(|a| !a.starts_with('-')).all(|a| out(a)),
                    _ => false,
                };
                given && c.redirs.iter().all(|(op, t)| !writes(op) || out(t))
            })
    }

    /// A line that ended well, said from the task's folder: green, and evidence for a claim when it tests or checks (`check`).
    fn keep(&mut self, cmd: &str, check: bool) {
        let line = crate::text::clip(&self.placed(cmd), LINE_MAX);
        for kept in [&mut self.green].into_iter().chain(check.then_some(&mut self.tests)) {
            kept.retain(|c| *c != line);
            kept.push(line.clone());
            if kept.len() > GREEN_MAX {
                kept.remove(0);
            }
        }
    }

    /// A test or a check failed: the green tests and checks are taken back, the other green lines stay.
    fn take_back(&mut self) {
        self.green.retain(|c| !checks(c));
        self.tests.clear();
    }

    /// What a line that ran says of the work where it cannot be read as statements ([`crate::shline::parse`]), as it was read before:
    /// one that surely writes is a change, whatever its exit; a check that failed takes back the green checks; one whose exit is each of its
    /// commands' and ended well is green.
    fn prove(&mut self, cmd: &str, exit: i32) {
        let check = checks(cmd);
        if !check && alters(cmd) {
            self.change();
        } else if !check && may_alter(cmd) {
            self.green.clear();
        }
        if exit != 0 {
            if check {
                self.green.retain(|c| !checks(c));
                self.tests.clear();
            }
            return;
        }
        // a line whose exit is another command's (`pytest -q | tail`) proves nothing of its commands, and a `cd` alone runs nothing
        if !crate::report::exit_is_each(cmd) || crate::report::only_cds(cmd) {
            return;
        }
        let line = crate::text::clip(&self.placed(cmd), LINE_MAX);
        for kept in [&mut self.green].into_iter().chain(check.then_some(&mut self.tests)) {
            kept.retain(|c| *c != line);
            kept.push(line.clone());
            if kept.len() > GREEN_MAX {
                kept.remove(0);
            }
        }
    }

    /// A line as it ran, said from the task's folder: the `cd`s it starts with (`cd /…/task/api && pytest -q`) and the folder the shell
    /// stood in are one `cd` below the task's folder, or none at it (`cd /…/task && pytest -q` is `pytest -q`).
    fn placed(&self, cmd: &str) -> String {
        let (mut at, mut rest) = (self.cwd.clone(), cmd.trim());
        while let Some((to, after)) = rest.strip_prefix("cd ").and_then(|r| r.split_once("&&")).filter(|(to, _)| !to.trim().contains(char::is_whitespace)) {
            at = step(&at, to.trim().trim_end_matches('/'), &self.dir);
            rest = after.trim_start();
        }
        if at.is_empty() { rest.to_string() } else { format!("cd {at} && {rest}") }
    }

    /// Follows the `cd`s of a line that ran, for a shell that keeps its folder: a line of `cd`s alone that failed went nowhere.
    fn moved(&mut self, cmd: &str, exit: i32) {
        let cds = crate::report::cds(cmd);
        if !self.keeps || cds.is_empty() || (exit != 0 && crate::report::only_cds(cmd)) {
            return;
        }
        for to in cds {
            self.cwd = step(&self.cwd, &to, &self.dir);
        }
    }

    /// The lines that ended with exit 0 since the last change.
    pub(crate) fn green(&self) -> &[String] {
        &self.green
    }

    /// Evidence for a claim (`claim.needs`): `tested`, a test or check line green since the last change; `wrote`, a change was seen;
    /// `ran`, a line ran or something changed; `drove`, a cell sent a move Jev picked to the task's own terminal. Any other word has none.
    pub(crate) fn shows(&self, needs: &str, worked: bool) -> bool {
        match needs {
            "tested" => !self.tests.is_empty(),
            "wrote" => self.changed,
            "ran" => worked,
            "drove" => self.drove,
            _ => false,
        }
    }
}

/// The folder a shell at `cwd` (below `dir`; empty: at it) is in after `cd to`. A folder outside `dir`, or one J4n cannot name (`cd -`,
/// `cd ~`, `cd $X`), is kept as it was said: no check of the task's folder is proved there.
fn step(cwd: &str, to: &str, dir: &str) -> String {
    if to.starts_with('/') {
        return match to.strip_prefix(dir) {
            Some("") => String::new(),
            Some(rest) if rest.starts_with('/') => rest.trim_matches('/').to_string(),
            _ => to.to_string(),
        };
    }
    if to.starts_with(['~', '-', '$']) || cwd.starts_with(['/', '~', '-', '$']) {
        return to.to_string();
    }
    let mut at: Vec<&str> = cwd.split('/').filter(|c| !c.is_empty()).collect();
    for c in to.split('/') {
        match c {
            "" | "." => {}
            // above the task's folder: somewhere no check of it is proved
            ".." if at.is_empty() || at.last() == Some(&"..") => at.push(".."),
            ".." => {
                at.pop();
            }
            c => at.push(c),
        }
    }
    at.join("/")
}

/// The commands of a line, as words: split at `&&`, `||`, `;`, `|`, `&` and lines. A quoted `;` splits too: what writes is found more
/// often, never less; what tests or checks is read through [`any_cmd`].
fn commands(cmd: &str) -> impl Iterator<Item = Vec<&str>> {
    cmd.split(['&', ';', '|', '\n']).map(|part| part.split_whitespace().collect::<Vec<_>>()).filter(|w| !w.is_empty())
}

use crate::shline::head;

/// The verb a tool or a project's script is given (its first word that is no flag; `npm run test` and `yarn test` alike), when it is one.
fn verb<'a>(path: &str, name: &str, args: &[&'a str]) -> Option<&'a str> {
    // a project's own script is a relative path or a script by its name (`manage.py test`); `/bin/ls tests` is a reader, whatever it is given
    if !(has_word(TOOLS, name) || (!path.starts_with('/') && (path.contains('/') || name.ends_with(".py") || name.ends_with(".sh")))) {
        return None;
    }
    let mut plain = args.iter().copied().filter(|a| !a.starts_with('-'));
    match plain.next()? {
        "run" | "exec" => plain.next(),
        v => Some(v),
    }
}

/// Whether a command of a line, as its words, is `is`: the commands as the line is read ([`crate::shline::parse`], quotes kept whole, so
/// `grep "a\|test_add" f` is one `grep`), a group's inside read the same way; a line that cannot be read is split raw ([`commands`]).
fn any_cmd(cmd: &str, is: &dyn Fn(&[&str]) -> bool) -> bool {
    match crate::shline::parse(cmd) {
        Some(line) => line.cmds().any(|c| match &c.group {
            Some(inner) => any_cmd(inner, is),
            None => is(&c.texts()),
        }),
        None => commands(cmd).any(|words| is(&words)),
    }
}

/// A line that runs the project's tests: a test runner however it is started, a tool given a test verb (`bun test`, `mvn test`,
/// `scripts/t test`), or a line the Gate takes for a test run (`SAFE_RUNNERS`), alone or after `cd x &&`.
pub(super) fn test_run(cmd: &str) -> bool {
    any_cmd(cmd, &|words| {
        let line: Vec<&str> = words.iter().copied().skip_while(|w| *w == "cd" || w.contains('=') || *w == "uv" || *w == "run").collect();
        let line = line.join(" ");
        if SAFE_RUNNERS.iter().filter(|r| r.contains("test") || r.contains("unittest")).any(|r| line == *r || line.starts_with(&format!("{r} "))) {
            return true;
        }
        head(words).is_some_and(|(path, name, args)| {
            RUNNERS.contains(&name)
                || verb(path, name, &args).is_some_and(|v| TEST_VERBS.contains(&v) || v.starts_with("test:"))
                || (has_word(GOAL_TOOLS, name) && args.iter().any(|a| TEST_VERBS.contains(a)))
                || (name == "cargo" && args.first() == Some(&"nextest"))
                // `yarn jest`, `pnpm vitest`: a package tool runs the runner it is given
                || (has_word("npm pnpm yarn bun", name) && args.first().is_some_and(|a| RUNNERS.contains(a)))
        })
    })
}

/// A line that tests or checks the work: a test run ([`test_run`]), a tool given a check verb (`make check`, `mvn verify`, `./gradlew check`;
/// `cargo check` only compiles), or a program whose own name says `test` or `check` (`scripts/check.sh`, `./run_tests`). What a reader
/// is given (`echo test`, `ls tests`, `git add tests`, `grep "foo\|test_add"`, `git commit -m "fix; tests pass"`) is not its name.
pub(super) fn checks(cmd: &str) -> bool {
    test_run(cmd)
        || any_cmd(cmd, &|words| match head(words) {
            // `cd tests` goes to a folder: it runs nothing
            Some((_, "cd", _)) | None => false,
            Some((path, name, args)) => name.contains("test") || name.contains("check") || verb(path, name, &args).is_some_and(|v| CHECK_VERBS.contains(&v) && !(name == "cargo" && v == "check")),
        })
}

/// A line that surely changes the work (see the module's notes): a file it writes, a removal, a git verb that rewrites the tree, a formatter
/// that writes, a package tool that adds or removes. A program J4n cannot read is none.
fn alters(cmd: &str) -> bool {
    let d = crate::gate::danger::danger(cmd);
    if d.files || d.classes.iter().any(|c| matches!(c.as_str(), "delete" | "wipe" | "discard")) {
        return true;
    }
    commands(cmd).any(|words| {
        let Some((_, name, args)) = head(&words) else { return false };
        let has = |f: &[&str]| args.iter().any(|a| f.contains(a));
        let first = args.iter().copied().find(|a| !a.starts_with('-')).unwrap_or_default();
        match name {
            "git" => git_verb(&args).is_some_and(|(v, rest)| has_word(GIT_TREE, v) && !(v == "stash" && rest.first().is_some_and(|r| matches!(*r, "list" | "show")))),
            n if has_word(REMOVERS, n) => true,
            n if has_word(FORMATTERS, n) => !has(&["--check", "--diff", "-c"]),
            "gofmt" | "goimports" => has(&["-w"]),
            "prettier" | "biome" => has(&["--write", "-w"]),
            "eslint" => has(&["--fix"]),
            "ruff" => (first == "format" && !has(&["--check", "--diff"])) || has(&["--fix"]),
            "cargo" if first == "fmt" => !has(&["--check"]),
            "go" if first == "mod" => args.contains(&"tidy"),
            n if has_word(PACKAGE_TOOLS, n) => has_word(PACKAGE_VERBS, first),
            _ => false,
        }
    })
}

/// Whether `w` is one of the words of `list`.
fn has_word(list: &str, w: &str) -> bool {
    list.split_whitespace().any(|x| x == w)
}

/// A line the Gate reads as one that may write (any program it has not vetted), but for the git verbs that leave the tree as it is, `gh`
/// (but `pr checkout`, `repo clone`, `gist clone`) and the formatters and linters [`alters`] reads: see the module's notes.
fn may_alter(cmd: &str) -> bool {
    crate::gate::danger::danger(cmd).writes
        && !commands(cmd).all(|words| match head(&words) {
            Some((_, "git", args)) => git_verb(&args).is_none_or(|(v, _)| !has_word(GIT_TREE, v)),
            Some((_, "gh", args)) => !args.windows(2).any(|w| matches!(w, ["pr", "checkout"] | ["repo", "clone"] | ["gist", "clone"])),
            Some((_, "cd", _)) => true,
            // a formatter or a linter is read above: what it writes is a change there, and told only to check it writes nothing
            Some((_, n, args)) => has_word(FORMATTERS, n) || has_word(LINTERS, n) || (n == "cargo" && args.first() == Some(&"fmt")),
            None => false,
        })
}

/// A git command's verb and what follows it, past the global flags (`-C x`, `-c k=v`, `--no-pager`).
fn git_verb<'a>(args: &[&'a str]) -> Option<(&'a str, Vec<&'a str>)> {
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match *a {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => i += 2,
            a if a.starts_with('-') => i += 1,
            v => return Some((v, args[i + 1..].to_vec())),
        }
    }
    None
}
