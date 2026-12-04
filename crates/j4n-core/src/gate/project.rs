//! Project trust (DEMO-GAME DG2b, the setting `approval.project`): one yes of the operator's for one folder, which lets the
//! Gate say yes inside it and puts every task of it behind the sealed box.
//!
//! - **The mark** is `trust.json` in the operator's own folder for the project, `<home>/projects/<key>/` ([`here_dir`]): outside
//!   the project, hidden from a box, never in the Log. It keeps the folder's path, device and inode, its root commit (none for a
//!   folder with no commit yet) and whether the trust card's second line (Jev may see the folder's text) was said yes to.
//! - **Who writes it:** only [`trust`], called by `j4n trust-folder` typed where J4n was started, or by the trust card after its
//!   second press. No doer, Decider, script or project layer: a doer's `j4n …` line is blocked (class `own`), a cell cannot call
//!   it, and the setting's value in any file is overridden by [`layer`], which reads the mark alone.
//! - **Offered only on an empty folder** ([`offered`]): nothing but `.git` (no commit, no remote) and `.j4n`. A folder with files
//!   nobody here wrote needs DG2b's tier 2 (the pins and the scan), which is not built.
//! - **Checked again at each start** ([`check`]): another folder at the same path, a remote, or a root commit the mark does not
//!   name ends trust, and the folder is asked again. A commit made in the trusted folder ends it too, since the root commits J4n's
//!   own tasks make are not recorded yet: the safe side.
//! - **What it does** ([`layer`], a layer above the operator's own): `approval.inside = on`, `box.all = sealed` (every task boxed,
//!   or refused when no box can run), and with the second line `kit.judge = on`. Every Block stays a Block, and what asks outside
//!   the project still asks.

use super::grant::here_dir;
use crate::place::gitsafe;
use crate::table::{Layer, LayerKind, SourceFile};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The name of the layer trust gives: above the operator's own, and never the one a setting is written to.
pub const LAYER: &str = "trust";

/// The mark's file in the operator's folder for the project.
pub const FILE: &str = "trust.json";

/// The operator's yes for one folder, as the mark keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    /// The folder's root commit when trust was given; none for a folder with no commit.
    pub root: Option<String>,
    /// The card's second line: Jev may see this folder's text and the screens of programs it starts (redacted).
    pub jev: bool,
    pub at_ms: u64,
}

fn mark_path(home: &Path, root: &Path) -> PathBuf {
    here_dir(home, root).join(FILE)
}

/// The folder's root commit and remotes, read with J4n's own hardened git; none outside a repository.
fn git_facts(root: &Path) -> (Option<String>, Vec<String>) {
    let Some(repo) = gitsafe::find(root).filter(|r| r.top == root) else { return (None, Vec::new()) };
    let real = gitsafe::Real::of(&repo);
    let first = real.run(&["rev-list", "--max-parents=0", "HEAD"]).ok().map(gitsafe::text).and_then(|t| t.lines().next().map(str::to_string)).filter(|s| !s.is_empty());
    let remotes = real.run(&["remote"]).ok().map(gitsafe::text).map(|t| t.lines().map(str::to_string).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
    (first, remotes)
}

/// Whether trust may be offered on `root`: an empty folder, but for `.git` with no commit and no remote, and `.j4n`. Why not, else.
pub fn offered(root: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(root).map_err(|e| format!("{} cannot be read: {e}", root.display()))?;
    let mut other: Vec<String> = entries.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n != ".git" && n != ".j4n").collect();
    other.sort();
    if !other.is_empty() {
        let shown: Vec<&str> = other.iter().take(3).map(String::as_str).collect();
        return Err(format!("trust is offered only on an empty folder, and this one holds {} (DG2b's scan of a folder with files is not built)", shown.join(", ")));
    }
    let (first, remotes) = git_facts(root);
    if first.is_some() {
        return Err("trust is offered only on a folder with no commit yet".into());
    }
    if !remotes.is_empty() {
        return Err(format!("trust is not offered on a folder with a remote ({})", remotes.join(", ")));
    }
    Ok(())
}

/// The mark for `root`, if there is one and it still holds; why it lapsed, else (`Ok(None)`: never given).
pub fn check(home: &Path, root: &Path) -> Result<Option<Mark>, String> {
    let text = match std::fs::read_to_string(mark_path(home, root)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("the trust mark cannot be read: {e}")),
    };
    let mark: Mark = serde_json::from_str(&text).map_err(|e| format!("the trust mark is not one J4n wrote: {e}"))?;
    let meta = std::fs::metadata(root).map_err(|e| format!("{} cannot be read: {e}", root.display()))?;
    if mark.path != root || mark.dev != meta.dev() || mark.ino != meta.ino() {
        return Err("another folder stands at this path now".into());
    }
    let (first, remotes) = git_facts(root);
    if !remotes.is_empty() {
        return Err(format!("the folder has a remote now ({})", remotes.join(", ")));
    }
    if first != mark.root {
        return Err("the folder has a commit the trust mark does not name".into());
    }
    Ok(Some(mark))
}

/// Give trust to `root`: the operator's yes, by `j4n trust-folder` or the card's second press. Refused where it is not offered.
pub fn trust(home: &Path, root: &Path, jev: bool, at_ms: u64) -> Result<Mark, String> {
    offered(root)?;
    let meta = std::fs::metadata(root).map_err(|e| format!("{} cannot be read: {e}", root.display()))?;
    let mark = Mark { path: root.to_path_buf(), dev: meta.dev(), ino: meta.ino(), root: None, jev, at_ms };
    let path = mark_path(home, root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} cannot be made: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&mark).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| format!("the trust mark cannot be written: {e}"))?;
    Ok(mark)
}

/// Take trust back: the mark is removed. Whether there was one.
pub fn untrust(home: &Path, root: &Path) -> Result<bool, String> {
    match std::fs::remove_file(mark_path(home, root)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("the trust mark cannot be removed: {e}")),
    }
}

/// The settings trust gives, as a layer above the operator's own: `approval.project` always (so no file can say `trusted`), and with a
/// mark that holds, `approval.inside = on`, `box.all = sealed` and, with the card's second line, `kit.judge = on`.
pub fn layer(mark: Option<&Mark>) -> Layer {
    let row = |id: &str, value: &str| format!("[[setting]]\nid = \"{id}\"\nvalue = \"{value}\"\n");
    let mut text = String::from("api = 1\n");
    text.push_str(&row("approval.project", if mark.is_some() { "trusted" } else { "ask" }));
    if let Some(m) = mark {
        text.push_str(&row("approval.inside", "on"));
        text.push_str(&row("box.all", "sealed"));
        if m.jev {
            text.push_str(&row("kit.judge", "on"));
        }
    }
    Layer::new(LayerKind::User, LAYER, vec![SourceFile { path: "settings/trust.toml".into(), text }])
}

/// The trust layer for `root` now, and why a mark lapsed (said once at the start).
pub fn layer_for(home: &Path, root: &Path) -> (Layer, Option<String>) {
    match check(home, root) {
        Ok(m) => (layer(m.as_ref()), None),
        Err(why) => (layer(None), Some(format!("this folder is not trusted any more: {why}; `j4n trust-folder` gives it again"))),
    }
}

/// The card's words (DG2b "The card"), for the card and for `j4n trust-folder`.
pub fn card_words(root: &Path) -> String {
    format!(
        "Trust {}? The agent may edit, test and run programs inside it without asking, behind a wall: it cannot write outside the folder, \
         cannot see your home, cannot reach your desktop session, and each task is capped (box.mem, box.tasks, box.fsize). Programs J4n starts \
         have no network. Still asked when typed: network, installs, anything outside, git settings, the agent's own settings. Not walled: \
         code the agent writes and runs (tests, scripts) has the network, and can read the agent's sign-in token.",
        root.display()
    )
}

/// The card's second line (DEMO-GAME P9).
pub const JEV_LINE: &str = "Jev may see this folder's text and the screens of programs it starts (redacted).";
