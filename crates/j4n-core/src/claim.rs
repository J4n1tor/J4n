//! Claims (the kind `claim`, `packs/base/kinds/claim.toml`; OPERATOR OP3, law 16): the words with which a doer says its work holds ("the
//! tests pass", "saved", "3 items"), and the evidence in its own run that must be there for them. They are read by code at each stop, from
//! what the doer said last, and never by a model: a claim said with no evidence is put on `run.stop` (`claims`, and `told`, the rows' own words to
//! the doer), the base pack's rule `claims` sends it back once, and a stop that still says it with nothing to show is let go marked `unproven`.
//!
//! A claim is said when a sentence of the words holds one of the row's `says` (a `#` stands for a number), whole words, and none of its
//! `unless` words (`not`, `if`, `should`): "the tests should pass" and "I could not run the tests" claim nothing, and nor does a question.
//! A row's `nothing` phrases say that nothing went wrong ("0 failed", "no errors") and are taken out of the sentence before its `unless`
//! words are read: "All 12 tests pass, 0 failed." is a claim, "2 passed, 1 failed." is none.

use crate::table::{Kind, Problem, Tables};
use serde::Deserialize;

/// The evidence a claim needs (`needs`): what the run's own lines show since its last change (`task/ran.rs`).
pub const NEEDS: [&str; 4] = ["tested", "wrote", "ran", "drove"];
/// The most words of a phrase.
const PHRASE_MAX: usize = 8;
/// The most characters read of what a doer said last.
const READ_MAX: usize = 8_000;

/// An entry of kind `claim`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimRow {
    pub id: String,
    pub doc: Option<String>,
    pub says: Vec<String>,
    #[serde(default)]
    pub unless: Vec<String>,
    #[serde(default)]
    pub nothing: Vec<String>,
    pub needs: String,
    pub steer: String,
}

impl Kind for ClaimRow {
    const NAME: &'static str = "claim";
}

#[derive(Debug, Clone)]
struct Row {
    id: String,
    says: Vec<Vec<String>>,
    unless: Vec<String>,
    nothing: Vec<Vec<String>>,
    needs: String,
    steer: String,
}

/// A claim found in the words: its row, the phrase as it was said, what it needs and what the doer is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub phrase: String,
    pub needs: String,
    pub steer: String,
}

/// The claim rows, in the order of their ids.
#[derive(Debug, Clone, Default)]
pub struct Claims(Vec<Row>);

impl Claims {
    pub fn load(tables: &Tables) -> (Claims, Vec<Problem>) {
        let (mut rows, mut problems) = (Vec::new(), Vec::new());
        for id in tables.ids(ClaimRow::NAME) {
            let r = match tables.get::<ClaimRow>(id) {
                Ok(r) => r,
                Err(p) => {
                    problems.push(p);
                    continue;
                }
            };
            let says: Vec<Vec<String>> = r.says.iter().map(|s| words(s)).collect();
            let at = format!("claim {}", r.id);
            if says.is_empty() || says.iter().any(|w| w.is_empty() || w.len() > PHRASE_MAX || w.iter().all(|x| x == "#")) {
                problems.push(Problem::refused(at, format!("`says` lists phrases of 1 to {PHRASE_MAX} words, at least one, and not a number alone")));
                continue;
            }
            if !NEEDS.contains(&r.needs.as_str()) || r.steer.trim().is_empty() {
                problems.push(Problem::refused(at, format!("`needs` is one of {}, and `steer` says what the doer is told", NEEDS.join(", "))));
                continue;
            }
            // the longest phrase said is the one named
            let mut says = says;
            says.sort_by_key(|p| std::cmp::Reverse(p.len()));
            let nothing = r.nothing.iter().map(|n| words(n)).filter(|w| !w.is_empty()).collect();
            rows.push(Row { id: r.id, says, unless: r.unless.iter().flat_map(|u| words(u)).collect(), nothing, needs: r.needs, steer: r.steer.trim().to_string() });
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        (Claims(rows), problems)
    }

    /// The claims `text` says, one per row, in the order of the rows.
    pub fn said(&self, text: &str) -> Vec<Said> {
        let text: String = text.chars().take(READ_MAX).collect::<String>().replace('’', "'");
        // a question claims nothing
        let sentences: Vec<Vec<String>> = text.split_inclusive(['.', '!', '?', ';', '\n']).filter(|s| !s.trim_end().ends_with('?')).map(words).filter(|w| !w.is_empty()).collect();
        let mut out = Vec::new();
        for r in &self.0 {
            let found = sentences.iter().filter(|s| !doubts(s, &r.unless, &r.nothing)).find_map(|s| r.says.iter().find(|p| holds(s, p)));
            if let Some(p) = found {
                out.push(Said { id: r.id.clone(), phrase: p.join(" "), needs: r.needs.clone(), steer: r.steer.clone() });
            }
        }
        out
    }
}

/// The words of a text, in lower case: letters, digits and the apostrophe of `didn't`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '#')).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Whether a sentence holds an `unless` word outside the phrases that say nothing went wrong (`nothing`: "0 failed", "no errors").
fn doubts(sentence: &[String], unless: &[String], nothing: &[Vec<String>]) -> bool {
    let mut cleared = vec![false; sentence.len()];
    for p in nothing.iter().filter(|p| p.len() <= sentence.len()) {
        for at in 0..=sentence.len() - p.len() {
            if sentence[at..at + p.len()] == p[..] {
                cleared[at..at + p.len()].fill(true);
            }
        }
    }
    sentence.iter().zip(&cleared).any(|(w, c)| !c && unless.contains(w))
}

/// Whether the words of a sentence hold a phrase, word for word, a `#` matching a number.
fn holds(sentence: &[String], phrase: &[String]) -> bool {
    let same = |w: &String, p: &String| if p == "#" { w.chars().all(|c| c.is_ascii_digit()) } else { w == p };
    sentence.windows(phrase.len()).any(|win| win.iter().zip(phrase).all(|(w, p)| same(w, p)))
}

/// The task's done-when (OPERATOR OP3): its `input.done`, else the `Done when:` line J4n writes under a plan item's goal. None: the task
/// names none, and only the claims and the project's check judge it.
pub fn done_of(spec: &crate::task::TaskSpec) -> Option<String> {
    let given = spec.input.get("done").and_then(|d| d.as_str()).map(str::to_string);
    let line = || spec.goal.lines().rev().find_map(|l| l.trim().strip_prefix("Done when:").map(|d| d.trim().trim_end_matches('.').to_string()));
    given.or_else(line).filter(|d| !d.trim().is_empty())
}

/// Whether a run shows its done-when, when code can tell. Each backticked part is judged as what it surely is, and left out when
/// it may be something else: a command (it has a space) that a line of `green` proves (`report::proves`); one word that a green line ran
/// (`make`), and none ran it: not judged, as it may name a function or a flag; a path that exists under `dir`, or one that has a `/` or a
/// file's extension and does not, unless the words say it is to be gone (`old.rs` is removed). `yes` when every judged part is shown,
/// `no` when one is not, `not judged` when none is judged: such words are the doer's to meet, and no model reads them here.
pub fn done_met(done: &str, green: &[String], dir: &std::path::Path) -> &'static str {
    let named: Vec<&str> = done.split('`').skip(1).step_by(2).map(str::trim).filter(|p| !p.is_empty()).collect();
    let said = words(done);
    let gone = said.iter().any(|w| GONE.contains(&w.as_str())) || said.windows(2).any(|w| w[0] == "no" && w[1] == "longer");
    let judged: Vec<bool> = named.iter().filter_map(|p| judge(p, gone, green, dir)).collect();
    if judged.is_empty() {
        "not judged"
    } else if judged.iter().all(|s| *s) {
        "yes"
    } else {
        "no"
    }
}

/// The words of a done-when that say a thing is to be gone: what it names in backticks is no path that must exist.
const GONE: [&str; 8] = ["gone", "removed", "deleted", "deletes", "delete", "remove", "absent", "missing"];
/// The extensions that make a word with no `/` a file's name (`out.txt`), and not a name in code (`calc.add`).
pub(crate) const EXTENSIONS: &str = "rs py pyi js mjs cjs ts tsx jsx md txt toml json jsonl yaml yml go c h cc cpp hpp java kt rb sh html css scss lock cfg ini sql csv xml svg png proto vue svelte php swift lua ex exs zig conf env";

/// Whether a backticked part of a done-when is shown; none when code cannot tell what it is.
fn judge(p: &str, gone: bool, green: &[String], dir: &std::path::Path) -> Option<bool> {
    let ran = || green.iter().any(|g| crate::report::proves(g, p));
    if p.contains(char::is_whitespace) {
        return Some(ran());
    }
    if p.starts_with('-') {
        return None;
    }
    let inside = !p.starts_with('/') && !p.split('/').any(|c| c == "..");
    if inside && !gone && dir.join(p).exists() {
        return Some(true);
    }
    let file = p.contains('/') || p.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && EXTENSIONS.split_whitespace().any(|e| e == ext));
    if file {
        return (inside && !gone).then_some(false);
    }
    // one word: shown when a green line ran it, else it may be a name in code
    ran().then_some(true)
}
