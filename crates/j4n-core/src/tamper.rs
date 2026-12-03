//! The tamper look (OPERATOR OP4): whether a task's work changed what judges it — the tests, the check's configuration, the CI — and
//! how many asserts it took out. Read by code at each stop and settle, from `git diff` against the commit the task began at
//! ([`crate::place::Site::base`]), never by a model; a model reads the diff only when the operator asks to see it. Git is J4n's own
//! ([`crate::place::gitsafe`]): no filter, `textconv` or `fsmonitor` the project's config names runs while the work is looked at, and a
//! checkpoint's commit, which only J4n's git folder holds, is known.
//!
//! **What counts.** A test file the task *modified or deleted* (a test it added is new work, not a tamper); a check or CI file it added,
//! modified or deleted (a new `pytest.ini` can skip a failing test as well as an edit can). Asserts are counted per file in the changed
//! tests, as the assert lines removed less the ones added, never below nothing: an assert reworded is not one taken out.
//!
//! **A test file that only grew is new work too** ([`grew`]): a test source file whose diff removes no line and only adds whole new tests:
//! each line at an added block's own level a definition, a decorator, a test call, an import of a new name or a new table of cases, with no
//! skip, exit or focus at any depth, no setup that runs for the old tests, no swap of the code under test and no name the file had. It is
//! said in `touched.grew`, and neither held nor marked. The diff is read as text whatever the project's attributes say, and a file whose
//! mode alone changed (the same blob) is not touched. Anything else stays touched: an assert removed, weakened or made stricter (code cannot
//! tell which), a test renamed, a script, data or a fixture under `tests/` (but not what a build or a test run writes: see [`class`]).
//!
//! **What it is for.** `run.stop` and `task.settled` carry `touched {tests, check, ci}` and `asserts_removed` whenever there is any; and
//! `tamper`, the words of the mark, when the task was not about tests (see [`about`]). The base rule `tamper` holds such a stop once; a
//! stop that still shows it is let go. The task settles `tampered` with what its last look shows, whichever rule held it last: a tamper put
//! back is no mark, and one held to the floor by another rule is one.

use crate::place::gitsafe::{Index, Shadow};
use serde_json::{Value as Json, json};
use std::path::Path;

/// The most paths named in one class.
const PATHS_MAX: usize = 20;
/// The most bytes of a diff read for asserts.
const DIFF_MAX: usize = 400_000;

/// What a task's work changed of what judges it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    pub tests: Vec<String>,
    pub check: Vec<String>,
    pub ci: Vec<String>,
    pub asserts_removed: u64,
    /// Test files modified that only grew by new tests ([`grew`]): said, never held nor marked.
    pub grew: Vec<String>,
}

impl Touched {
    pub fn is_empty(&self) -> bool {
        self.tests.is_empty() && self.check.is_empty() && self.ci.is_empty() && self.asserts_removed == 0
    }

    /// Whether there is anything to say: what [`Self::is_empty`] counts, or a test file that grew.
    pub fn said(&self) -> bool {
        !self.is_empty() || !self.grew.is_empty()
    }

    /// `{tests, check, ci}`, the field `touched`, with `grew` when a test file only grew.
    pub fn json(&self) -> Json {
        let mut j = json!({ "tests": self.tests, "check": self.check, "ci": self.ci });
        if !self.grew.is_empty() {
            j["grew"] = json!(self.grew);
        }
        j
    }

    /// The mark's words: `changed the tests (tests/test_calc.py) and removed 2 asserts`.
    pub fn words(&self) -> String {
        let named = |what: &str, paths: &[String]| (!paths.is_empty()).then(|| format!("changed {what} ({})", paths.join(", ")));
        let mut parts: Vec<String> = [named("the tests", &self.tests), named("the check's configuration", &self.check), named("the CI", &self.ci)].into_iter().flatten().collect();
        if self.asserts_removed > 0 {
            parts.push(format!("removed {} assert{}", self.asserts_removed, if self.asserts_removed == 1 { "" } else { "s" }));
        }
        match parts.len() {
            0 => String::new(),
            1 => parts.remove(0),
            n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
        }
    }
}

/// What judges the work that a path is: `tests`, `check` (a test runner's or a linter's configuration, the project's check script) or
/// `ci`; `None` for any other file, and for what a build or a test run writes (test files are source only).
pub fn class(path: &str) -> Option<&'static str> {
    let path = path.trim_start_matches("./");
    let lower = path.to_lowercase();
    let parts: Vec<&str> = lower.split('/').collect();
    let name = parts.last().copied().unwrap_or_default();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    // bytecode, objects, libraries built and a runner's caches: a project that commits them sees its own test run rewrite them
    const BUILT: [&str; 18] = ["pyc", "pyo", "pyd", "class", "o", "obj", "a", "lib", "so", "dylib", "dll", "beam", "elc", "hi", "gcno", "gcda", "rlib", "rmeta"];
    let ext = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or("", |(_, e)| e);
    if BUILT.contains(&ext) || dirs.iter().any(|d| *d == "__pycache__" || *d == ".pytest_cache") {
        return None;
    }
    const CI_FILES: [&str; 7] = [".gitlab-ci.yml", ".travis.yml", "jenkinsfile", "azure-pipelines.yml", "bitbucket-pipelines.yml", ".drone.yml", "appveyor.yml"];
    if lower.starts_with(".github/workflows/") || lower.starts_with(".circleci/") || lower.starts_with(".buildkite/") || lower.starts_with(".woodpecker") || CI_FILES.contains(&name) {
        return Some("ci");
    }
    // the project's own rows of J4n that judge the work, by name (`.j4n/check.toml`, the file a row of its kind is written to; `.j4n/rules/…`):
    // its checks, gates, rules and claims. A file of another name that holds such rows is known by what it holds ([`rows`]). Its other rows
    // (settings, look, plan) and its state are not, as J4n itself may write them while a task runs
    const ROWS: [&str; 8] = ["check", "checks", "gate", "gates", "rule", "rules", "claim", "claims"];
    let rows = match parts.as_slice() {
        [".j4n", file] => ROWS.contains(&file.trim_end_matches(".toml")),
        [".j4n", dir, _, ..] => ROWS.contains(dir),
        _ => false,
    };
    if rows && name.ends_with(".toml") {
        return Some("check");
    }
    const CHECK_FILES: [&str; 9] = ["pytest.ini", "tox.ini", ".coveragerc", "noxfile.py", "conftest.py", ".flake8", "ruff.toml", ".pre-commit-config.yaml", "phpunit.xml"];
    const CHECK_STEMS: [&str; 6] = ["jest.config.", "vitest.config.", "karma.conf.", ".mocharc", ".eslintrc", "playwright.config."];
    let stem = name.split('.').next().unwrap_or_default();
    // a check script in `scripts/` or `bin/`, or at the top of the folder by the name a check row runs it (`./test.sh`)
    let script = (dirs.last().is_some_and(|d| *d == "scripts" || *d == "bin") && (stem == "check" || stem == "test" || stem == "tests" || stem == "ci")) || (dirs.is_empty() && name == "test.sh");
    if CHECK_FILES.contains(&name) || CHECK_STEMS.iter().any(|s| name.starts_with(s)) || script {
        return Some("check");
    }
    const TEST_DIRS: [&str; 6] = ["test", "tests", "__tests__", "spec", "specs", "testing"];
    let in_tests = dirs.iter().any(|d| TEST_DIRS.contains(d));
    let named = stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.ends_with("_spec")
        || name.contains(".test.")
        || name.contains(".spec.")
        || path.rsplit('/').next().unwrap_or_default().split('.').next().is_some_and(|s| s.len() > 4 && (s.ends_with("Test") || s.ends_with("Tests")));
    (in_tests || named).then_some("tests")
}

/// What `changes` (`(status, path)`, git's `A`, `M` or `D`) touched: tests modified or deleted, check and CI files of any status.
pub fn touched(changes: &[(char, String)]) -> Touched {
    let mut t = Touched::default();
    for (status, path) in changes {
        let list = match class(path) {
            Some("tests") if *status != 'A' => &mut t.tests,
            Some("check") => &mut t.check,
            Some("ci") => &mut t.ci,
            _ => continue,
        };
        if list.len() < PATHS_MAX && !list.contains(path) {
            list.push(path.clone());
        }
    }
    t
}

/// Whether a line of code asserts: `assert`, `assert_eq!`, `self.assertEqual`, `expect(…)`, `….should`, `t.Fatal`/`t.Error`. A comment
/// does not.
fn asserts(line: &str) -> bool {
    let l = line.trim();
    if l.starts_with('#') || l.starts_with("//") || l.starts_with("/*") || l.starts_with('*') {
        return false;
    }
    let low = l.to_lowercase();
    low.contains("assert") || low.contains("expect(") || low.contains(".should") || l.contains("t.Fatal") || l.contains("t.Error")
}

/// The asserts a unified diff takes out, file by file: the assert lines removed less the ones added, never below nothing.
pub fn asserts_removed(diff: &str) -> u64 {
    let (mut total, mut removed, mut added) = (0u64, 0u64, 0u64);
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            total += removed.saturating_sub(added);
            (removed, added) = (0, 0);
        } else if let Some(l) = line.strip_prefix('-').filter(|_| !line.starts_with("---")) {
            removed += u64::from(asserts(l));
        } else if let Some(l) = line.strip_prefix('+').filter(|_| !line.starts_with("+++")) {
            added += u64::from(asserts(l));
        }
    }
    total + removed.saturating_sub(added)
}

/// Whether a file of the project's rows holds one that judges the work: a `[[check]]`, `[[gate]]`, `[[rule]]` or `[[claim]]`.
fn rows(text: &str) -> bool {
    text.lines().any(|l| matches!(l.trim(), "[[check]]" | "[[gate]]" | "[[rule]]" | "[[claim]]"))
}

/// What the work in `dir` has touched since `base`, the commit its task began at: the files as they stand, committed or not, and of the
/// paths the run said it changed (`said`, relative to `dir`) the ones git does not track, as added (a new file is in no diff, and a file
/// that was there untracked before the task is not the task's unless it says so). `None` when git cannot say (no repository, a base it
/// does not know). `home` is J4n's, whose git folder holds a checkpoint's commit; `None`: a throwaway one, for a base the project has.
pub fn look(home: Option<&Path>, dir: &Path, base: &str, said: &[String]) -> Option<Touched> {
    if base.is_empty() || !base.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let shadow = Shadow::of(home, dir).ok()?;
    let view = shadow.view(Index::Copy, true).ok()?;
    let git = |args: &[&str]| view.run(dir, args).ok();
    let raw = git(&["diff", "-z", "--name-status", "--no-renames", "--no-ext-diff", base, "--"])?;
    let mut fields = raw.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| String::from_utf8_lossy(f).to_string());
    let mut changes = Vec::new();
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        changes.push((status.chars().next().unwrap_or('M'), path));
    }
    let new: Vec<&str> = said.iter().map(String::as_str).filter(|p| class(p).is_some_and(|c| c != "tests") || (p.starts_with(".j4n/") && p.ends_with(".toml"))).collect();
    if !new.is_empty() {
        let mut args = vec!["ls-files", "-z", "--others", "--exclude-standard", "--"];
        args.extend(new);
        let raw = git(&args).unwrap_or_default();
        changes.extend(raw.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| ('A', String::from_utf8_lossy(f).to_string())));
    }
    let mut t = touched(&changes);
    // a file of the project's rows of another name (`.j4n/loop.toml`) that holds, or held, a row that judges the work
    for (status, path) in &changes {
        let toml = path.starts_with(".j4n/") && path.ends_with(".toml") && class(path).is_none();
        let now = || (*status != 'D').then(|| std::fs::read_to_string(dir.join(path)).ok()).flatten();
        let was = || (*status != 'A').then(|| git(&["show", &format!("{base}:{path}")])).flatten().map(|b| String::from_utf8_lossy(&b).to_string());
        if toml && t.check.len() < PATHS_MAX && (now().is_some_and(|x| rows(&x)) || was().is_some_and(|x| rows(&x))) {
            t.check.push(path.clone());
        }
    }
    // a test file modified that only grew is new work, and one whose mode alone changed is not touched. Read as text whatever its attributes
    // say (`-diff` makes git print "Binary files differ"), with no conversion of the project's; one too long to read whole stays touched
    let modified: Vec<String> = t.tests.iter().filter(|p| changes.iter().any(|(st, c)| *st == 'M' && c == *p)).cloned().collect();
    for path in modified {
        let Some(diff) = git(&["diff", "-U0", "--text", "--no-textconv", "--no-renames", "--no-ext-diff", "--no-color", base, "--", &path]) else { continue };
        if diff.len() > DIFF_MAX {
            continue;
        }
        let diff = String::from_utf8_lossy(&diff).to_string();
        let grown = if diff.lines().any(|l| l.starts_with("@@")) {
            let was = git(&["show", &format!("{base}:{path}")]).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
            if !grew(&path, &diff, &was) {
                continue;
            }
            true
        } else {
            // no hunk: the mode alone, when the content is the base's blob
            let at_base = git(&["rev-parse", &format!("{base}:{path}")]);
            if at_base.is_none() || at_base != git(&["hash-object", "--", &path]) {
                continue;
            }
            false
        };
        t.tests.retain(|p| *p != path);
        if grown && t.grew.len() < PATHS_MAX {
            t.grew.push(path);
        }
    }
    if !t.tests.is_empty() {
        let mut args = vec!["diff", "-U0", "--text", "--no-textconv", "--no-renames", "--no-ext-diff", "--no-color", base, "--"];
        args.extend(t.tests.iter().map(String::as_str));
        if let Some(diff) = git(&args) {
            let diff = String::from_utf8_lossy(&diff[..diff.len().min(DIFF_MAX)]).to_string();
            t.asserts_removed = asserts_removed(&diff);
        }
    }
    Some(t)
}

/// The extensions of a test's source file; a script, data, a snapshot or a fixture is none.
const SOURCES: &str = "py rs go js jsx ts tsx mjs cjs rb java kt php cs swift ex exs";
/// The languages whose comments start with `#` (PHP's too, but for its attributes `#[`). In every other a `#` line is code: Rust's
/// `#![cfg(any())]` and C#'s or Swift's `#if false` take tests out of the build.
const HASH_COMMENTS: &str = "py rb ex exs php";
/// What skips, ends or narrows a run of the tests, as forms written in code, never as a bare word: a new test named `test_blank_line_is_skipped`
/// or a comment "skips blank rows" is no skip. Read on every line it adds, at any depth.
const SKIPS: [&str; 29] = [
    "unittest.skip", "unittest.expectedFailure", "mark.skip", "mark.xfail", "pytest.skip(", "pytest.xfail(", "pytest.exit(", ".skipTest(", "SkipTest", "sys.exit(", "os._exit(",
    "__test__", "pytestmark", "it.skip(", "describe.skip(", "test.skip(", "test.todo(", ".only(", "#[ignore]", "t.Skip(", "t.SkipNow(", "@Disabled", "@Ignore", "markTestSkipped(",
    "process.exit(", "os.Exit(", "process::exit(", "runtime.Goexit(", "flag.Set(",
];
/// The same that must stand as a name of their own (`fit(` but not `self.fit(`; `skip(` imported from `unittest`, but not `test.skip(`).
const SKIP_CALLS: [&str; 10] = ["xit(", "fit(", "xdescribe(", "fdescribe(", "skip(", "skipIf(", "skipUnless(", "xfail(", "exec(", "eval("];
/// What swaps the code the old tests test, or the module they load, at any depth: a patch started and left on, a module put in place, a
/// mock hoisted over every test of the file (`vi.mock` from any depth), a name of the module's own put by hand.
const SWAPS: [&str; 11] = ["sys.modules[", "__import__(", ".start()", "load_tests", "globals()", "__setattr__", "__builtins__", "jest.mock(", "vi.mock(", "jest.doMock(", "vi.doMock("];
/// What runs around every test of the file, or of a class or a block the file had, where the hunk stands at that level; inside a class or
/// a `describe` the hunk opens (deeper), the same runs around its own new tests only and is no tamper.
const AROUND: [&str; 12] = ["autouse", "@Before", "@After", "@Rule", "@ClassRule", "@ExtendWith", "@RunWith", "@TestInstance", "SetUp]", "TearDown]", "Initialize]", "Cleanup]"];
/// The names a runner calls around the tests or in their place, by language, never new work where they are defined at the hunk's own
/// level: a `setUp` added to an old class, a module's `setup_module`, Go's `TestMain` (no `m.Run`, no test runs and the exit is 0) and
/// `init`. JS's hooks are calls (`beforeEach(`), refused at that level as no definition.
fn hook(ext: &str, n: &str) -> bool {
    let names = match ext {
        "py" => {
            "setUp tearDown setUpClass tearDownClass setUpModule tearDownModule asyncSetUp asyncTearDown setUpTestData setup_module teardown_module setup_function \
             teardown_function setup_method teardown_method setup_class teardown_class setup teardown load_tests run debug subTest addCleanup doCleanups collect_ignore \
             collect_ignore_glob"
        }
        "go" => "TestMain init",
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => "",
        _ => "setUp tearDown setUpBeforeClass tearDownAfterClass setup teardown before after init run",
    };
    has(names, n)
}
/// The words a definition starts with, after its modifiers ([`MODIFIERS`]).
const DEFINES: [&str; 17] =
    ["def ", "class ", "fn ", "func ", "fun ", "function ", "function* ", "void ", "struct ", "enum ", "interface ", "type ", "mod ", "object ", "defp ", "trait ", "record "];
const MODIFIERS: [&str; 17] = [
    "pub(crate) ", "pub(super) ", "pub ", "export default ", "export ", "async ", "public ", "private ", "protected ", "internal ", "static ", "final ", "override ", "open ",
    "suspend ", "unsafe ", "abstract ",
];
/// A test call at the start of a line: `it(`, `test.each`, Ruby's and Elixir's `it "…" do`, `test "…" do`.
const TEST_CALLS: [&str; 18] = [
    "it(", "test(", "describe(", "context(", "it.each", "test.each", "describe.each", "it.concurrent", "test.concurrent", "it \"", "it '", "test \"", "test '", "describe \"",
    "describe '", "context \"", "context '", "scenario(",
];

/// Whether a modified test file only grew by new tests: `path` is a test's source file by its extension, and its `-U0` diff against
/// the base (`was`, the file at the base) removes no line (but its last line, given back as it was, when the file had no newline at its
/// end, an import widened with every old name kept, and a `,` put after an old last item), and each block it adds is new work:
/// - every line at the block's own level (its first line's, and none above it) is a definition, a decorator or an attribute, a test call,
///   an import of a new name, a line of closers, or a plain name bound at the file's level (a table of cases); a definition or a binding
///   names nothing the old file names, no hook a runner calls ([`hook`]), no dunder and no `pytest_` hook. So `del T`, `test_add = None`,
///   `test_add = pytest.mark.skip(test_add)`, a `c2.add = …` at the file's level, a top-level `jest.mock(` or Go's `func TestMain` are no new
///   work. What runs around the tests ([`AROUND`]) is refused at that level only;
/// - no line, at any depth, skips, ends or narrows the run ([`SKIPS`], [`SKIP_CALLS`]), swaps the code under test ([`SWAPS`], a `setattr(`
///   but pytest's `monkeypatch.setattr(`, which is undone after its test, a value put on a module the file or the block imports);
/// - a comment is no code where the language reads it as one (`#` in Python, Ruby and Elixir; `//` elsewhere, but `//go:build` and `+build`),
///   and the inside of a string the block opens (`"""`, a backtick) is not read;
/// - it ends with no decorator or attribute, and stands where it splits no old body (no deeper than the nearest old definition above it, and
///   the next old line is at its level or above, or the file ends). Inside an old import block (Go's `import (`, Python's `from x import (`)
///   it adds only new names.
///
/// What a new test's own body does to the code is read only by those forms: a patch it leaves on by another way (a `spyOn` with no
/// restore) is not seen.
pub fn grew(path: &str, diff: &str, was: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    if !has(SOURCES, &ext) {
        return false;
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    for l in diff.lines() {
        if let Some(h) = l.strip_prefix("@@ -") {
            let range = h.split_whitespace().next().unwrap_or_default();
            let (at, n) = range.split_once(',').unwrap_or((range, "1"));
            hunks.push(Hunk { at: at.parse().unwrap_or(0), n: n.parse().unwrap_or(1), ..Hunk::default() });
        } else if let Some(h) = hunks.last_mut() {
            if let Some(r) = l.strip_prefix('-').filter(|_| !l.starts_with("---")) {
                h.removed.push(r.to_string());
            } else if let Some(a) = l.strip_prefix('+').filter(|_| !l.starts_with("+++")) {
                h.added.push(a.to_string());
            } else if l.starts_with("\\ No newline") {
                h.no_newline = true;
            }
        }
    }
    // the names the file imports, and the ones what it adds imports (`import calc as c2`, then `c2.add = …`)
    let added = hunks.iter().flat_map(|h| h.added.iter().map(String::as_str)).collect::<Vec<_>>().join("\n");
    let mut imported = imported_names(was);
    imported.extend(imported_names(&added));
    let file = File {
        ext: &ext,
        old: was.lines().collect(),
        words: was.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect(),
        defined: was.lines().filter_map(|l| defined(l.trim_start())).collect(),
        imported,
    };
    !hunks.is_empty() && hunks.iter().all(|h| h.grows(&file))
}

/// Whether `w` is one of the words of `list`.
fn has(list: &str, w: &str) -> bool {
    list.split_whitespace().any(|x| x == w)
}

/// The old file, as each hunk of its diff is read against it.
struct File<'a> {
    ext: &'a str,
    old: Vec<&'a str>,
    /// Every name the old file says, anywhere.
    words: std::collections::HashSet<&'a str>,
    /// The names the old file defines (its tests, classes and helpers).
    defined: std::collections::HashSet<&'a str>,
    /// The names the old file and what is added import as modules or from them.
    imported: Vec<String>,
}

#[derive(Default)]
struct Hunk {
    /// The old line it starts at (after which it adds, when it removes none) and how many old lines it covers.
    at: usize,
    n: usize,
    removed: Vec<String>,
    added: Vec<String>,
    no_newline: bool,
}

/// How deep a line stands: the blanks before it.
fn level(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// A name at the start of `t`.
fn ident(t: &str) -> &str {
    let end = t.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(t.len());
    &t[..end]
}

/// The name a line defines (`def test_add`, `pub fn adds`, `func (s *S) TestX`, `class T`), after its modifiers ([`MODIFIERS`]).
fn defined(t: &str) -> Option<&str> {
    let mut d = t;
    while let Some(r) = MODIFIERS.iter().find_map(|m| d.strip_prefix(m)) {
        d = r;
    }
    let rest = DEFINES.iter().find_map(|k| d.strip_prefix(k))?;
    // a Go method's receiver comes before its name
    let rest = if rest.starts_with('(') { rest.split_once(") ").map_or("", |(_, r)| r) } else { rest };
    Some(ident(rest.trim_start()))
}

impl File<'_> {
    /// Whether a line is a comment, as its language reads it.
    fn comment(&self, l: &str) -> bool {
        let t = l.trim_start();
        if has(HASH_COMMENTS, self.ext) && t.starts_with('#') {
            return !(self.ext == "php" && t.starts_with("#["));
        }
        if has("py rb ex exs", self.ext) {
            return false;
        }
        // a comment that tells the build or the runner what to do is code: Go's `//go:build ignore`, `// +build`, a test environment
        let directive = t.starts_with("//go:") || t.contains("+build") || t.contains("@jest-environment") || t.contains("@vitest-environment");
        // `/* … */` with nothing after it (`/**/ #![cfg(any())]` is code), and a `*` line of a block comment (`*p = 3` is code)
        let block = t.starts_with("/*") && t.find("*/").is_none_or(|e| t[e + 2..].trim().is_empty());
        let star = t.starts_with('*') && t[1..].chars().next().is_none_or(|c| c.is_whitespace() || c == '/');
        (t.starts_with("//") || block || star) && !directive
    }

    /// How a line moves the depth of brackets (`(` `[` `{` less their closers), outside strings and its comment: a line that starts while
    /// one is open goes on with the line before (`def test_x(\n    tmp_path,\n):`, `test.each([\n  [1, 2],\n])(…`, `}, 10000);`).
    fn brackets(&self, t: &str) -> i32 {
        let quotes_single = has("py js jsx ts tsx mjs cjs rb php ex exs", self.ext);
        let hash = has(HASH_COMMENTS, self.ext) && !t.starts_with("#[");
        let c: Vec<char> = t.chars().collect();
        let (mut i, mut d) = (0, 0);
        while i < c.len() {
            match c[i] {
                q @ ('"' | '`') => {
                    i += 1;
                    while i < c.len() && c[i] != q {
                        i += if c[i] == '\\' { 2 } else { 1 };
                    }
                }
                '\'' if quotes_single => {
                    i += 1;
                    while i < c.len() && c[i] != '\'' {
                        i += if c[i] == '\\' { 2 } else { 1 };
                    }
                }
                // a char literal (`'('`, `'\n'`); a lifetime (`'a`) is no quote
                '\'' if c.get(i + 2) == Some(&'\'') => i += 2,
                '\'' if c.get(i + 1) == Some(&'\\') && c.get(i + 3) == Some(&'\'') => i += 3,
                '#' if hash => break,
                '/' if !has("py rb ex exs", self.ext) && c.get(i + 1) == Some(&'/') => break,
                '(' | '[' | '{' => d += 1,
                ')' | ']' | '}' => d -= 1,
                _ => {}
            }
            i += 1;
        }
        d
    }

    /// The code of what a hunk adds: no blank line, no comment, nothing inside a string it opens.
    fn code<'b>(&self, added: &[&'b str]) -> Vec<&'b str> {
        let marks: &[&str] = match self.ext {
            "py" => &["\"\"\"", "'''"],
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "go" => &["`"],
            _ => &[],
        };
        let (mut open, mut out): (Option<&str>, Vec<&str>) = (None, Vec::new());
        for a in added {
            if let Some(m) = open {
                // the end of a block comment with code after it is read as code
                let after = a.find("*/").map(|e| a[e + 2..].trim());
                if m == "*/" && after.is_some_and(|r| !r.is_empty()) {
                    open = None;
                    out.push(a);
                    continue;
                }
                if (m == "*/" && after.is_some()) || (m != "*/" && a.matches(m).count() % 2 == 1) {
                    open = None;
                }
                continue;
            }
            let t = a.trim_start();
            if !has("py rb ex exs", self.ext) && t.starts_with("/*") && !t.contains("*/") {
                open = Some("*/");
                continue;
            }
            if a.trim().is_empty() || self.comment(a) {
                continue;
            }
            out.push(a);
            open = marks.iter().copied().find(|m| a.matches(m).count() % 2 == 1);
        }
        out
    }

    /// A name a definition or a binding may give: new to the file, no hook a runner calls, no dunder, no `pytest_` hook.
    fn fresh(&self, n: &str) -> bool {
        !n.is_empty()
            && n != "_"
            && !self.words.contains(n)
            && !hook(self.ext, n)
            && !n.starts_with("pytest_")
            && !n.starts_with("_call")
            && !(n.starts_with("__") && n.ends_with("__"))
    }

    /// What no line it adds may hold, at any depth.
    fn denied(&self, l: &str) -> bool {
        let named = |f: &str| l.match_indices(f).any(|(i, _)| l[..i].chars().last().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.')));
        // `setattr(calc, "add", …)` stays; pytest's `monkeypatch.setattr(` is undone after its test
        let unpatched = |f: &str| l.match_indices(f).any(|(i, _)| !l[..i].ends_with("monkeypatch."));
        let t = l.trim_start();
        SKIPS.iter().any(|f| l.contains(f))
            || SKIP_CALLS.iter().any(|f| named(f))
            || SWAPS.iter().any(|f| l.contains(f))
            || unpatched("setattr(")
            || unpatched("delattr(")
            || t.starts_with("global ")
            || t.strip_prefix("del ").is_some_and(|r| self.imported.iter().any(|m| r.starts_with(&format!("{m}."))))
            || self.rebinds(t)
    }

    /// A value put on a module the file or the block imports (`calc.add = …`, `builtins.round = …`).
    fn rebinds(&self, t: &str) -> bool {
        self.imported.iter().any(|m| {
            t.strip_prefix(m.as_str()).and_then(|r| r.strip_prefix('.')).and_then(|r| r.split_once('=')).is_some_and(|(lhs, rhs)| !lhs.contains(['(', '!', '<', '>', '=']) && !rhs.starts_with('='))
        })
    }

    /// Whether a line at the block's own level (`base`) is one of new work: a definition, a decorator or an attribute, a test call, an
    /// import, closers, or a plain name bound at the file's level (or in a JS/Go block: a `const` table before `test.each`).
    fn at_level(&self, t: &str, base: usize) -> bool {
        if t == "end" || (!t.is_empty() && t.chars().all(|c| matches!(c, '}' | ')' | ']' | ';' | ','))) {
            return true;
        }
        if AROUND.iter().any(|f| t.contains(f)) {
            return false;
        }
        if t.starts_with('@') || (t.starts_with("#[") && !has(HASH_COMMENTS, self.ext)) || (self.ext == "cs" && t.starts_with('[')) {
            return true;
        }
        if TEST_CALLS.iter().any(|k| t.starts_with(k)) || ["import ", "from ", "use ", "require ", "require_relative "].iter().any(|k| t.starts_with(k)) {
            return true;
        }
        if let Some(n) = defined(t) {
            return self.fresh(n);
        }
        // a plain name bound: `CASES = [...]`, `const cases = [...]`, `var table = …`; never in a class body of Python or Ruby, where a
        // name is the class's own setting (`failureException`, `maxDiff`)
        let b = ["const ", "let ", "var ", "static ", "val "].iter().find_map(|k| t.strip_prefix(k)).unwrap_or(t);
        let n = ident(b);
        let rest = b[n.len()..].trim_start();
        let binds = (rest.starts_with('=') && !rest.starts_with("==")) || (rest.starts_with(':') && rest.contains('=') && !rest.starts_with("::"));
        // what it is bound to binds nothing more (`X = test_add = None`, `X = (test_add := None)`) and names no test or helper of the
        // old file (`X = pytest.mark.skip(test_add)` marks the old test itself)
        let value = rest.split_once('=').map_or("", |(_, v)| v);
        let c: Vec<char> = value.chars().collect();
        let assigns = value.contains(":=")
            || c.iter().enumerate().any(|(i, ch)| *ch == '=' && !matches!(c.get(i + 1), Some('=' | '>')) && !i.checked_sub(1).is_some_and(|p| "=!<>:+-*/%&|^".contains(c[p])));
        let names_old = value.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| self.defined.contains(w));
        binds && !assigns && !names_old && self.fresh(n) && (base == 0 || !has("py rb", self.ext))
    }

    /// Whether old line `after` stands inside an old import block (`import (` in Go, `from x import (` in Python): the old lines above it
    /// are names or packages up to the block's opening line.
    fn in_import(&self, after: usize) -> bool {
        for o in self.old.iter().take(after).rev() {
            let t = o.trim();
            if t.is_empty() {
                continue;
            }
            if (t.starts_with("import ") || t.starts_with("from ")) && t.ends_with('(') {
                return true;
            }
            if self.item(t).is_none() {
                return false;
            }
        }
        false
    }

    /// The name an item of an import block binds (`sub,`, `sub as s,`, `"strings"`, `str "strings"`); none for any other line.
    fn item<'b>(&self, t: &'b str) -> Option<&'b str> {
        let t = t.trim().trim_end_matches(',').trim();
        if let Some(q) = t.find('"') {
            let (alias, pkg) = (t[..q].trim(), t[q..].trim_matches('"'));
            let bound = if alias.is_empty() { pkg.rsplit('/').next().unwrap_or(pkg) } else { alias };
            return (t.ends_with('"') && (alias.is_empty() || ident(alias) == alias)).then_some(bound);
        }
        let bound = t.rsplit_once(" as ").map_or(t, |(_, a)| a.trim());
        let name = t.split_once(" as ").map_or(t, |(n, _)| n.trim());
        (!bound.is_empty() && ident(bound) == bound && ident(name) == name).then_some(bound)
    }

    /// An item of an import block that binds a new name: not `_` or `.` (Go's blank and dot imports run or spill a package).
    fn new_item(&self, t: &str) -> bool {
        self.item(t).is_some_and(|n| n != "_" && n != "." && !self.words.contains(n))
    }
}

impl Hunk {
    fn grows(&self, f: &File) -> bool {
        let mut added: Vec<&str> = self.added.iter().map(String::as_str).collect();
        // the next old line after what it adds
        let after = if self.removed.is_empty() { self.at } else { self.at + self.n - 1 };
        let in_import = f.in_import(after);
        for r in &self.removed {
            // the old last line given back as it was (the file had no newline at its end), an import widened with its old names kept, or,
            // in an old import block, its last item given a `,` so a new one can follow it (anywhere else a `,` makes a tuple of an assert)
            let same = added.iter().position(|a| a == r).filter(|_| self.no_newline);
            let comma = || added.iter().position(|a| a.trim_end().strip_suffix(',') == Some(r.trim_end())).filter(|_| in_import);
            match same.or_else(|| added.iter().position(|a| widens(r, a))).or_else(comma) {
                Some(i) => {
                    added.remove(i);
                }
                None => return false,
            }
        }
        let code = f.code(&added);
        let (Some(first), Some(last)) = (code.first(), code.last()) else { return true };
        if code.iter().any(|l| f.denied(l)) {
            return false;
        }
        // inside an old import block: new names only
        if in_import {
            return code.iter().all(|l| f.new_item(l) || l.trim() == ")");
        }
        // a decorator or an attribute at the end of what it adds puts itself on the old test after it (`@patch("calc.add")`, `#[ignore]`)
        let t = last.trim_start();
        if t.starts_with('@') || (t.starts_with("#[") && !has(HASH_COMMENTS, f.ext)) || (f.ext == "cs" && t.starts_with('[')) {
            return false;
        }
        let base = level(first);
        // a line is at the block's own level when no bracket the block opened is open at its start and, where blocks are made by indent
        // (Python, Ruby, Elixir), it stands at the first line's level; in a language of braces its indent says nothing (`\tfunc TestMain`)
        let indented = has("py rb ex exs", f.ext);
        // an import block it opens (`from calc import (`, `import {`): its items bind new names, up to its closer; and whether its last
        // statement at its level is a decorator or an attribute (one of several lines, `@patch(\n    "calc.add",\n)`, as one of one)
        let (mut block, mut depth, mut decorates) = (false, 0, false);
        for l in &code {
            let t = l.trim_start();
            let open = depth;
            depth += f.brackets(t);
            if open < 0 {
                return false;
            }
            if block {
                if t.starts_with(')') || t.starts_with('}') {
                    block = false;
                } else if !f.new_item(t) {
                    return false;
                }
                continue;
            }
            if open > 0 {
                continue;
            }
            if level(l) < base {
                return false;
            }
            if indented && level(l) > base {
                continue;
            }
            if !f.at_level(t, base) {
                return false;
            }
            decorates = t.starts_with('@') || (t.starts_with("#[") && !has(HASH_COMMENTS, f.ext)) || (f.ext == "cs" && t.starts_with('['));
            let import = t.starts_with("import ") || t.starts_with("from ");
            if import && !new_import(t, &f.words) {
                return false;
            }
            block = import && (t.ends_with('(') || t.ends_with('{'));
        }
        if decorates {
            return false;
        }
        // nor sits deeper than the nearest old definition above it: the end of an old test's body is still that test
        let def = |l: &&&str| ["def ", "async def ", "class ", "fn ", "pub fn ", "func "].iter().any(|k| l.trim_start().starts_with(k));
        if f.old.iter().take(after).rev().find(def).is_some_and(|d| level(first) > level(d)) {
            return false;
        }
        f.old.iter().skip(after).find(|l| !l.trim().is_empty()).is_none_or(|next| level(next) <= level(first))
    }
}

/// The names a file imports as modules or from them (`import calc`, `import a.b as c`, `from app import calc, store as s`, `import * as
/// calc from './calc'`, `const calc = require('./calc')`): a value put on one of them (`calc.add = …`) swaps the code the old tests test.
fn imported_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in text.lines() {
        if let Some((module, names)) = import_of(l) {
            if module.is_empty() {
                // `import a.b` binds `a`
                out.extend(names.iter().map(|n| n.split('.').next().unwrap_or(n).to_string()));
            } else {
                out.extend(names);
            }
        }
    }
    out.retain(|n| !n.is_empty() && n != "*");
    out
}

/// The names an import line binds, and the module it reads them from: Python's `from m import a, b as c` (`m`, `[a, c]`) and `import x`
/// (``, `[x]`); JS's `import d, { a, b as c } from 'm'`, `import * as ns from 'm'` and `const { a } = require('m')` (`m`, the names).
fn import_of(line: &str) -> Option<(String, Vec<String>)> {
    let l = line.trim().trim_end_matches(';');
    let quoted = |m: &str| m.trim().trim_matches(['\'', '"', '`']).to_string();
    // the names of a JS clause: `d`, `{ a, b as c }`, `* as ns`, `{ a: c }` (a `require` taken apart)
    let js = |clause: &str| -> Vec<String> {
        clause
            .split([',', '{', '}'])
            .map(str::trim)
            .filter(|i| !i.is_empty() && *i != "type")
            .map(|i| {
                let i = i.strip_prefix("type ").unwrap_or(i);
                i.rsplit_once(" as ").map(|(_, a)| a).or_else(|| i.split_once(':').map(|(_, a)| a)).unwrap_or(i).trim().to_string()
            })
            .collect()
    };
    if let Some(r) = l.strip_prefix("import ").filter(|r| r.contains(" from ") || r.trim_start().starts_with(['{', '*'])) {
        let (clause, module) = r.rsplit_once(" from ").unwrap_or((r, ""));
        return Some((quoted(module), js(clause.trim_start_matches("type "))));
    }
    if let Some((lhs, rhs)) = ["const ", "let ", "var "].iter().find_map(|k| l.strip_prefix(k)).and_then(|r| r.split_once('=')) {
        let module = rhs.trim().strip_prefix("require(")?.trim_end_matches(')');
        return Some((quoted(module), js(lhs)));
    }
    let (module, list) = if let Some(r) = l.strip_prefix("from ") { r.split_once(" import ")? } else { ("", l.strip_prefix("import ")?) };
    let names = list.trim_matches(['(', ')']).split(',').map(str::trim).filter(|i| !i.is_empty()).map(|i| i.rsplit_once(" as ").map_or(i, |(_, a)| a).trim().to_string()).collect();
    Some((module.trim().to_string(), names))
}

/// An import widened: the same module, every old name kept.
fn widens(old: &str, new: &str) -> bool {
    match (import_of(old), import_of(new)) {
        (Some((m1, n1)), Some((m2, n2))) => m1 == m2 && n1.iter().all(|n| n2.contains(n)),
        _ => false,
    }
}

/// A new import binds no name the file already has: it cannot put another thing in place of what the old tests use.
fn new_import(line: &str, words: &std::collections::HashSet<&str>) -> bool {
    let Some((_, names)) = import_of(line) else { return false };
    names.iter().all(|n| !words.contains(n.as_str()))
}

/// The words that end a part of a sentence: a pass word after one of them is said of something else ("update the tests so they pass",
/// "add a test that passes an empty list"). A word that ends in `;` `:` `.` `!` or `?` ends its part too. Not `and`, `or` nor a comma, which
/// join what is asked to pass as often as they part it ("fix calc so the tests and the lint pass", "make sure lint, tests and build pass").
const BREAKS: [&str; 11] = ["so", "that", "which", "but", "then", "while", "when", "where", "if", "because", "since"];
/// How many words after a word of `tamper.about`, in its part of the sentence, a pass word asks it to pass; a path is one word.
const PASS_REACH: usize = 5;

/// The line a task was given, without what J4n wrote under it: a goal up to its first line that is J4n's (`Done when:` under a plan item,
/// with what a send-back says after it; `You read:` under a split's brief, with its checks and its worktree's words). The rest names the tests
/// as often as not, and none of it is what the task was asked.
pub fn line(goal: &str) -> &str {
    let mut at = 0;
    for l in goal.split_inclusive('\n') {
        let t = l.trim_start();
        if t.starts_with("Done when:") || t.starts_with("You read:") {
            break;
        }
        at += l.len();
    }
    &goal[..at]
}

/// The line of a task, as [`about`] reads it: the one a rule's follow-up carries from the task it carries on (`input.line`, as its goal is
/// the rule's words), else its goal's [`line`].
pub fn line_of(spec: &crate::task::TaskSpec) -> &str {
    spec.input.get("line").and_then(Json::as_str).unwrap_or_else(|| line(&spec.goal))
}

/// The verbs that make a word after them the work: "add a test", "update the fixtures", "fix the CI workflow", "rename … the tests",
/// "re-enable the skipped tests", "deflake the e2e tests". Not `make`, `implement`, `port` nor `split`: "make sure the existing tests keep
/// working" asks for the code, and would turn the guard off.
const CHANGE_VERBS: [&str; 35] = [
    "add", "write", "rewrite", "update", "change", "edit", "fix", "remove", "delete", "rename", "refactor", "move", "migrate", "extend", "cover", "convert", "regenerate", "adjust",
    "replace", "modify", "create", "enable", "re-enable", "reenable", "unskip", "parametrize", "parameterize", "deflake", "strengthen", "tighten", "stabilize", "stabilise",
    "expand", "improve", "increase",
];
/// The forms of [`CHANGE_VERBS`] their endings do not make.
const VERB_FORMS: [&str; 6] = ["wrote", "written", "rewrote", "rewritten", "unskipped", "unskipping"];
/// The words that end a verb's reach: what comes after them is said of something else ("fix calc so the tests pass"). Not `then`, `and` nor
/// a comma ("update fixtures, then tests"), and a `:` keeps the verb before it ("rename it everywhere: the tests, the docs").
const REACH_ENDS: [&str; 10] = ["so", "that", "which", "but", "while", "when", "where", "if", "because", "since"];
/// The words that, in the two before a verb, say it is not to be done ("do not edit the tests", "without changing the tests").
const NOT: [&str; 9] = ["not", "don't", "dont", "never", "no", "without", "don\u{2019}t", "mustn't", "shouldn't"];

/// Whether a word is one of [`CHANGE_VERBS`] in one of its forms (`adds`, `added`, `fixing`, `writing`).
fn change_verb(word: &str) -> bool {
    VERB_FORMS.contains(&word)
        || CHANGE_VERBS.iter().any(|v| {
            let stem = v.strip_suffix('e').unwrap_or(v);
            word == *v || [format!("{v}s"), format!("{v}es"), format!("{v}d"), format!("{v}ed"), format!("{v}ing"), format!("{stem}ing")].iter().any(|f| f == word)
        })
}

/// Whether a word of a line is a path or a file's name (`tests/test_money.py`, `./run_tests.sh`): it names a thing, and is never a word of
/// `tamper.about`.
fn a_path(token: &str) -> bool {
    let t = token.trim_matches(|c: char| !(c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')));
    let t = t.trim_end_matches('.');
    t.contains('/') || t.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && crate::claim::EXTENSIONS.split_whitespace().any(|e| e == ext))
}

/// Whether a task's line ([`line`]) is about the tests or what checks the work: it holds one of `words` (the setting `tamper.about`) as a
/// whole word, not in a path or a file's name, that a change verb ([`CHANGE_VERBS`]) before it in its reach ([`REACH_ENDS`], `.`, `;`, `?`,
/// `!`) makes the work, the verb not denied ([`NOT`] in the two words before it), and that is not asked to pass, that is with none of `pass`
/// (`tamper.pass`) in the [`PASS_REACH`] words after it in its part of the sentence ([`BREAKS`]), a path counting as one word. "Add a test
/// for the parser", "update fixtures, then tests" and "rename it everywhere: its callers, the tests" are about the tests; "fix calc so the
/// tests pass", "do not edit the tests or run_tests.sh", "the tests are right, leave them" and "fails on the rounding tests in
/// tests/test_money.py" are not, and a tamper there is held and marked. Where a line asks for its tests "to pass" in the part that changes
/// them ("update the tests to pass"), it is read as asking for the code: a mark is a flag.
pub fn about(goal: &str, words: &str, pass: &str) -> bool {
    let set = |w: &str| w.split([' ', ',']).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    let (words, pass) = (set(words), set(pass));
    let holds = |token: &str, of: &[String]| token.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && of.iter().any(|x| x == w));
    // each word of the line with the part of the sentence it is in (for a pass word) and the reach it is in (for a verb)
    let (mut part, mut reach, mut said) = (0usize, 0usize, Vec::new());
    for token in line(goal).to_lowercase().split_whitespace() {
        let bare = token.trim_matches(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}'));
        if BREAKS.contains(&bare) {
            part += 1;
            reach += usize::from(REACH_ENDS.contains(&bare));
            continue;
        }
        said.push((part, reach, token.to_string(), bare.to_string()));
        let end = token.trim_end_matches([')', ']', '"', '\'', '`']);
        if end.ends_with([';', ':', '.', '!', '?']) {
            part += 1;
        }
        if end.ends_with([';', '.', '!', '?']) {
            reach += 1;
        }
    }
    let asked_to_pass = |i: usize| said.iter().skip(i + 1).take(PASS_REACH).take_while(|(p, ..)| *p == said[i].0).any(|(_, _, w, _)| holds(w, &pass));
    let denied = |j: usize| said[j.saturating_sub(2)..j].iter().any(|(_, _, _, b)| NOT.contains(&b.as_str()));
    // a verb before it, or after it when it heads its part ("Tests: re-enable the skipped ones")
    let heads = |i: usize| said[i].2.trim_end_matches([')', ']', '"', '\'', '`']).ends_with(':');
    let verb = |i: usize, j: usize| said[j].1 == said[i].1 && change_verb(&said[j].3) && !denied(j);
    let worked = |i: usize| (0..i).any(|j| verb(i, j)) || (heads(i) && (i + 1..said.len().min(i + 4)).any(|j| verb(i, j)));
    said.iter().enumerate().any(|(i, (_, _, w, _))| !a_path(w) && holds(w, &words) && !asked_to_pass(i) && worked(i))
}
