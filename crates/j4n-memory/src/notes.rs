//! The project's notes for agents: the files a repository keeps for the tools that work in it (`AGENTS.md`, `CLAUDE.md`, Cursor's rules,
//! Copilot's and Gemini's files, `docs/agents*`), read as they are, with no model and no network. They are the Brief's section `guide`,
//! less what the doer reads by itself, cut to [`NOTES_TOKENS`], behind the setting `brief.project_notes`.
//!
//! Only the top of the project is looked at, hidden folders on purpose. A link is never followed, at any part of a path, and a file over
//! the card's read limit is left out. Two files that hold the same text are kept once. An `@path` import (anywhere in the text, outside
//! code) is followed one level, inside the project, never with `..`. The text is the project's and untrusted: it is given as
//! `DataClass::Project`, as the card is, and says nothing to J4n itself.

use crate::card::READ_MAX;
use j4n_core::brief::tokens;
use j4n_core::front::checkmode::Hint;
use j4n_core::front::{Guide, Reads};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// What the guide as a Brief section may take, the `## guide` heading included: a long `AGENTS.md` whole, about 8 KB.
pub const NOTES_TOKENS: usize = 2000;
const HEAD: &str = "The notes the project keeps for agents, as its files say:";
/// Where the notes are, in the order they are given. A `*` is any name in the last part.
const SOURCES: [&str; 13] = [
    "AGENTS.override.md",
    "AGENTS.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
    ".claude/CLAUDE.md",
    ".claude/rules/*.md",
    ".cursor/rules/*.mdc",
    ".cursor/rules/*.md",
    ".cursorrules",
    "docs/agents*.md",
    "docs/agents/*.md",
    ".github/copilot-instructions.md",
    "GEMINI.md",
];

/// The files of another tool: Cursor's rules, Copilot's and Gemini's notes.
const OTHERS: [&str; 4] = [".cursor/", ".cursorrules", ".github/copilot-instructions.md", "GEMINI.md"];

/// One file of the notes, as it is given: a Cursor rule that is not always applied is one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteFile {
    pub path: String,
    pub text: String,
}

/// The files of the notes, and which file imports which, as they are now.
#[derive(Debug, Clone, Default)]
pub struct Notes {
    pub files: Vec<NoteFile>,
    /// `(from, to)`: `from` names `to` as an `@` import; kept whether or not `to` was already read as a file of its own.
    pub imports: Vec<(String, String)>,
}

/// Reads the notes of one project, again only where a file's length or time changed.
pub struct NotesReader {
    root: PathBuf,
    seen: Mutex<HashMap<String, (u64, SystemTime, String)>>,
}

/// A `*` matches any run of characters within one name.
fn glob(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, rest)) => name.strip_prefix(head).is_some_and(|tail| (0..=tail.len()).filter(|i| tail.is_char_boundary(*i)).any(|i| glob(rest, &tail[i..]))),
    }
}

/// A path inside the project that may be read: relative, no `..`, no link at any part, a file no larger than the read limit.
fn plain(root: &Path, rel: &str) -> Option<std::fs::Metadata> {
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('~') || rel.split('/').any(|c| c == ".." || c.is_empty()) {
        return None;
    }
    let mut at = root.to_path_buf();
    for part in rel.split('/') {
        at.push(part);
        if std::fs::symlink_metadata(&at).ok()?.file_type().is_symlink() {
            return None;
        }
    }
    std::fs::symlink_metadata(&at).ok().filter(|m| m.is_file() && m.len() <= READ_MAX)
}

/// The paths a source names in the project, sorted: itself, or with a `*` the names of its folder the pattern matches.
fn expand(root: &Path, source: &str) -> Vec<String> {
    let (dir, last) = source.rsplit_once('/').unwrap_or(("", source));
    if !last.contains('*') {
        return plain(root, source).map(|_| vec![source.to_string()]).unwrap_or_default();
    }
    let at = if dir.is_empty() { root.to_path_buf() } else { root.join(dir) };
    let mut names: Vec<String> = std::fs::read_dir(at).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str().map(String::from)).filter(|n| glob(last, n)).collect();
    names.sort();
    names.into_iter().map(|n| if dir.is_empty() { n } else { format!("{dir}/{n}") }).filter(|p| plain(root, p).is_some()).collect()
}

/// The `@path` imports of a text: an `@` at the start of the text or after a space, outside fenced code and inline code, up to the next space,
/// with the punctuation after it left off.
pub fn imports(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        for part in line.split('`').step_by(2) {
            let mut prev = ' ';
            for (i, c) in part.char_indices() {
                if c == '@' && (prev.is_whitespace() || prev == '(') {
                    let word: String = part[i + 1..].chars().take_while(|c| !c.is_whitespace()).collect();
                    let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'']);
                    if !word.is_empty() && !word.contains('@') && !out.iter().any(|w| w == word) {
                        out.push(word.to_string());
                    }
                }
                prev = c;
            }
        }
    }
    out
}

/// A Cursor rule as it is given: whole when it says `alwaysApply: true`, else one line with its description and the files it is for.
fn cursor_rule(path: &str, text: &str) -> String {
    let front = text.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map(|(f, _)| f).unwrap_or_default();
    let field = |k: &str| front.lines().find_map(|l| l.trim().strip_prefix(k).and_then(|v| v.trim_start().strip_prefix(':'))).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty());
    if field("alwaysApply").as_deref() == Some("true") {
        return text.to_string();
    }
    let what = field("description").unwrap_or_else(|| "a rule".into());
    format!("{path}: {what}{}", field("globs").map(|g| format!(" (for {g})")).unwrap_or_default())
}

/// A file cut to its headings (outside code), as many as fit `room` tokens, and where the rest is.
fn headings(path: &str, text: &str, room: usize) -> String {
    let rest = format!("the rest: read {path}");
    let mut out = String::new();
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
        }
        if fenced || !t.starts_with('#') {
            continue;
        }
        let next = format!("{out}{line}\n");
        if tokens(&format!("{next}{rest}")) > room {
            break;
        }
        out = next;
    }
    format!("{out}{rest}")
}

impl NotesReader {
    pub fn new(root: &Path) -> NotesReader {
        NotesReader { root: root.to_path_buf(), seen: Mutex::new(HashMap::new()) }
    }

    /// What a file holds now: read again only when its length or time is not what it was.
    fn read(&self, rel: &str) -> Option<String> {
        let meta = plain(&self.root, rel)?;
        let (len, at) = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((l, t, text)) = seen.get(rel)
            && (*l, *t) == (len, at)
        {
            return Some(text.clone());
        }
        let text = String::from_utf8_lossy(&std::fs::read(self.root.join(rel)).ok()?).into_owned();
        seen.insert(rel.to_string(), (len, at, text.clone()));
        Some(text)
    }

    /// The notes as the files are now.
    pub fn notes(&self) -> Notes {
        let mut notes = Notes::default();
        let mut hashes: Vec<String> = Vec::new();
        let mut keep = |notes: &mut Notes, path: String, text: String| {
            let hash = j4n_core::text::short_hash(&text);
            if !notes.files.iter().any(|f| f.path == path) && !hashes.contains(&hash) && !text.trim().is_empty() {
                hashes.push(hash);
                notes.files.push(NoteFile { path, text });
            }
        };
        for source in SOURCES {
            for path in expand(&self.root, source) {
                let Some(raw) = self.read(&path) else { continue };
                let cursor = path.starts_with(".cursor/rules/");
                let text = if cursor { cursor_rule(&path, &raw) } else { raw.clone() };
                let named = if cursor { Vec::new() } else { imports(&raw) };
                keep(&mut notes, path.clone(), text);
                // an import is followed one level: what an imported file imports is not read
                for to in named {
                    let to = to.strip_prefix("./").unwrap_or(&to).to_string();
                    let Some(held) = self.read(&to) else { continue };
                    notes.imports.push((path.clone(), to.clone()));
                    keep(&mut notes, to, held);
                }
            }
        }
        notes
    }

    /// The folders at the top that hold a guide of their own, not given in full: one line that names them.
    fn components(&self, given: &[NoteFile]) -> Option<String> {
        let mut dirs: Vec<String> = std::fs::read_dir(&self.root).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|k| k.is_dir())).filter_map(|e| e.file_name().to_str().map(String::from)).filter(|n| !n.starts_with('.')).collect();
        dirs.sort();
        let found: Vec<String> = dirs.iter().flat_map(|d| ["AGENTS.md", "CLAUDE.md"].map(|f| format!("{d}/{f}"))).filter(|p| plain(&self.root, p).is_some() && !given.iter().any(|f| f.path == *p)).collect();
        (!found.is_empty()).then(|| format!("component guides: {}", found.join(", ")))
    }

    /// The paths of the notes a doer reads by itself: each entry's first path that is there, and with `imports` what those import.
    pub fn read_by_doer(&self, notes: &Notes, reads: &Reads) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for entry in &reads.files {
            if let Some(found) = entry.split('|').map(|alt| expand(&self.root, alt.trim())).find(|f| !f.is_empty()) {
                out.extend(found);
            }
        }
        if reads.imports {
            let more: Vec<String> = notes.imports.iter().filter(|(from, _)| out.contains(from)).map(|(_, to)| to.clone()).collect();
            out.extend(more);
        }
        let mut once = Vec::new();
        for p in out {
            if !once.contains(&p) {
                once.push(p);
            }
        }
        once
    }

    /// The section: whole files in order while they fit `cap`; one that does not becomes its headings and where the rest is. What the
    /// doer reads by itself is left out and named. None when the project keeps no notes.
    pub fn guide(&self, reads: &Reads, cap: usize) -> Option<Guide> {
        let notes = self.notes();
        let comps = self.components(&notes.files);
        if notes.files.is_empty() && comps.is_none() {
            return None;
        }
        let by_doer = self.read_by_doer(&notes, reads);
        // another tool's own files go only to a doer that reads no notes of its own
        let other = |f: &NoteFile| !reads.files.is_empty() && OTHERS.iter().any(|o| f.path.starts_with(o)) && !by_doer.contains(&f.path);
        let others: Vec<String> = notes.files.iter().filter(|f| other(f)).map(|f| f.path.clone()).collect();
        let (sent, skipped): (Vec<&NoteFile>, Vec<&NoteFile>) = notes.files.iter().filter(|f| !other(f)).partition(|f| !by_doer.contains(&f.path));
        let mut text = HEAD.to_string();
        let mut files = Vec::new();
        // the heading the Brief puts over a section, `## guide\n`, and the line of component guides are kept room for
        let room = |text: &str| cap.saturating_sub(tokens(text) + 3 + comps.as_deref().map_or(0, |c| tokens(c) + 1));
        for f in sent {
            let whole = format!("\n### {}\n{}", f.path, f.text.trim());
            let next = if tokens(&whole) <= room(&text) { whole } else { format!("\n### {}\n{}", f.path, headings(&f.path, &f.text, room(&text).saturating_sub(tokens(&f.path) + 3))) };
            if tokens(&next) > room(&text) {
                continue;
            }
            text.push_str(&next);
            files.push(f.path.clone());
        }
        if let Some(c) = comps {
            text = format!("{text}\n{c}");
        }
        let text = if files.is_empty() && !text.contains("component guides") { String::new() } else { text };
        Some(Guide { text, files, skipped: skipped.iter().map(|f| f.path.clone()).collect(), others })
    }
}

/// The runners a check command may start with when it is not a file of the project.
const RUNNERS: [&str; 18] = ["cargo", "pytest", "npm", "pnpm", "yarn", "bun", "deno", "make", "just", "go", "uv", "python", "python3", "tox", "nox", "mvn", "gradle", "ruff"];
/// What a check command may not hold: a shell would read it.
const SHELL: [char; 16] = ['|', '&', ';', '<', '>', '$', '`', '(', ')', '{', '}', '*', '?', '!', '\'', '"'];

/// The check the notes name, read by code: the first command in backticks on a line that says check, verify, test or claim done, whose
/// program is a file of the project or a known runner and which a shell would read as plain words; and whether a line of the notes says
/// the project is checked or tested by deploying it. None when they name no such command.
pub fn check_guess(notes: &Notes, root: &Path) -> Option<Hint> {
    let says = |l: &str, words: &[&str]| words.iter().any(|w| l.contains(w));
    let deploy = notes.files.iter().flat_map(|f| f.text.lines()).map(str::to_lowercase).any(|l| l.contains("deploy") && says(&l, &["test", "check", "verif"]));
    for f in &notes.files {
        for (n, line) in f.text.lines().enumerate() {
            if !says(&line.to_lowercase(), &["check", "verify", "test", "claim done"]) {
                continue;
            }
            for code in line.split('`').skip(1).step_by(2) {
                let argv: Vec<String> = code.split_whitespace().map(String::from).collect();
                let Some(program) = argv.first() else { continue };
                let words_only = !code.contains(SHELL);
                let ours = program.contains('/') && plain(root, program).is_some();
                if words_only && (ours || RUNNERS.contains(&program.as_str())) {
                    return Some(Hint { argv, path: f.path.clone(), line: n + 1, deploy });
                }
            }
        }
    }
    None
}

impl NotesReader {
    /// The check the notes name, as they are now.
    pub fn check_hint(&self) -> Option<Hint> {
        check_guess(&self.notes(), &self.root)
    }
}
