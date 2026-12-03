//! J4n's own git, which runs nothing a project's own config names. A task (and code in a box) can write the project's `.git/config`:
//! a filter, a `textconv`, `diff.external`, `core.fsmonitor`, a hooks folder or an included `core.worktree` there would run, or write
//! outside the project, the next time J4n reads the folder. Filter names are the project's own, so no fixed list of `-c` flags covers them.
//!
//! * [`Shadow`]: a git folder of J4n's own, `<J4n home>/git/<project key>/`, one per repository. Its objects are the project's, borrowed
//!   (`objects/info/alternates`), plus the ones J4n writes (a checkpoint's snapshot, a lane's backup); its refs are its own; its config is
//!   J4n's. Each use is a [`View`]: a folder of its own with its `HEAD` and an index file (a copy of the work tree's own, or a lane's),
//!   so tasks running at once never share one. Every read, snapshot, diff, restore, lane checkout and apply goes through it.
//! * [`Real`]: the project's own git folder, named with `--git-dir`, its hooks and `fsmonitor` turned off. Only what must change the
//!   project's refs or its list of worktrees goes there (`worktree add --no-checkout`, `worktree remove`, `branch -D`, the ref that keeps a shadow ref's
//!   project commit alive ([`Shadow::keep`]), a lane's own index,
//!   `init` and a first commit), and the reading of a revision the operator names.
//!
//! The operator's own global and system config are still read: code in a box cannot write them, and a filter they define (`git-lfs`)
//! keeps working. A conditional include of theirs (`includeIf "gitdir:…"`, `"onbranch:…"`) is matched against J4n's own folder and its
//! detached `HEAD`, not the project, so a filter set up only there is not applied either. A gitlink or a nested repository is never given to J4n's `add`: git asks that repository whether it is dirty, with that
//! repository's own config, whatever the shadow's says. So a snapshot leaves them out by pathspec ([`View::nested`]), and every `status`
//! and `diff` is given `--ignore-submodules=all`: a `.gitmodules` entry's `ignore` would turn the config's own setting back off.
//!
//! The files of the project's git folder J4n reads itself (a `.git` file, `commondir`, `info/exclude`, the index) are read only when
//! they are regular files under a cap ([`small`]): code in a box can write them, and a link to `/dev/zero` must not be read on.
//!
//! A shadow ref holds commits of J4n's own; the project's commits they are made on are kept alive in the project as data
//! ([`Shadow::keep`]), so a history rewritten and pruned there does not take a checkpoint's base or a lane's commits with it.

use crate::state::project_key;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The shadow's own config: no hooks, no `fsmonitor`, no automatic `gc` (it would drop what only a view's `HEAD` holds), no submodule
/// walked into, and an index never split (a lane's index outlives the view that wrote it).
const CONFIG: &str = "[core]\n\tbare = false\n\tfsmonitor = false\n\thooksPath = /dev/null\n\tsplitIndex = false\n\tuntrackedCache = false\n[gc]\n\tauto = 0\n[diff]\n\tignoreSubmodules = all\n[status]\n\tsubmoduleSummary = false\n[submodule]\n\trecurse = false\n";

/// Flags on every call of either runner. The identity is J4n's: a snapshot is a commit, and the operator's may be unset.
const FLAGS: [&str; 10] = ["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "user.name=j4n", "-c", "user.email=j4n@localhost", "-c", "commit.gpgsign=false"];

/// Variables of the operator's environment that would point git at another repository, work tree, index or object store.
const PLACED: [&str; 8] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_COMMON_DIR", "GIT_NAMESPACE", "GIT_PREFIX"];

static N: AtomicUsize = AtomicUsize::new(0);

/// Caps of the files read from a git folder code in a box can write: a path (`.git`, `commondir`), `info/exclude`, an index.
const PATH_CAP: u64 = 64 << 10;
const EXCLUDE_CAP: u64 = 16 << 20;
const INDEX_CAP: u64 = 1 << 30;

/// Where J4n keeps a shadow ref's project commit alive in the project: `refs/j4n/checkpoints/t1` → `refs/j4n/kept/checkpoints/t1`.
fn kept(name: &str) -> String {
    format!("refs/j4n/kept/{}", name.strip_prefix("refs/j4n/").unwrap_or(name))
}

/// A file of a git folder code in a box can write, opened only when it is a regular file of at most `cap` bytes: a link to a device
/// (`/dev/zero`), a pipe or a file past the cap is refused, so a read of it ends.
fn small(path: &Path, cap: u64) -> std::io::Result<std::io::Take<fs::File>> {
    let refuse = |why: &str| std::io::Error::other(format!("{} {why}", path.display()));
    // a pipe is never opened: the open would wait for a writer
    if !fs::metadata(path)?.is_file() {
        return Err(refuse("is not a plain file"));
    }
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(refuse("is not a plain file"));
    }
    if meta.len() > cap {
        return Err(refuse("is too big"));
    }
    Ok(std::io::Read::take(file, cap))
}

fn read_small(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut small(path, cap)?, &mut out)?;
    Ok(out)
}

fn text_small(path: &Path) -> Option<String> {
    read_small(path, PATH_CAP).ok().and_then(|b| String::from_utf8(b).ok())
}

/// Copy `from` to `to` (by a rename), no more than `cap` bytes, `from` a plain file.
/// The copy keeps the source's modification time: git takes an index entry whose file changed in the second the index was written as
/// racy and reads that file's content, and it knows the second only from the index file's own time. A copy dated now made git trust the
/// file's stat instead, so an edit of the same size in that second (`one` to `two`) went unseen by an `add` or a `restore`.
fn copy_small(from: &Path, to: &Path, cap: u64) -> std::io::Result<()> {
    let mut src = small(from, cap)?;
    let when = src.get_ref().metadata()?.modified()?;
    let tmp = to.with_extension(format!("tmp{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let mut out = fs::File::create(&tmp)?;
    std::io::copy(&mut src, &mut out)?;
    out.set_modified(when)?;
    drop(out);
    fs::rename(&tmp, to)
}

/// `args` with `--ignore-submodules=all` after a `status` or `diff` verb: only the flag stops a `.gitmodules` entry's `ignore = none`
/// from asking a submodule, with that submodule's own config, whether it is dirty.
fn walled<'s>(args: &[&'s str]) -> Vec<&'s str> {
    let mut out = args.to_vec();
    if let Some(at) = out.iter().position(|a| !a.starts_with('-'))
        && matches!(out[at], "status" | "diff" | "diff-files" | "diff-index")
    {
        out.insert(at + 1, "--ignore-submodules=all");
    }
    out
}

/// A repository as its files say, no git run: the folder that holds `.git` (the work tree), the git folder of that work tree (a linked
/// worktree's is under the project's `worktrees/`), and the common one that holds the objects and refs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub top: PathBuf,
    pub git_dir: PathBuf,
    pub common: PathBuf,
}

/// The repository `dir` stands in: the nearest `.git` up the tree, a folder or a `gitdir:` file. `None` outside one.
pub fn find(dir: &Path) -> Option<Repo> {
    let start = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().ok()?.join(dir) };
    let top = start.ancestors().find(|d| d.join(".git").exists())?.to_path_buf();
    let dot = top.join(".git");
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let text = text_small(&dot)?;
        let to = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
        if to.is_absolute() { to } else { top.join(to) }
    };
    let git_dir = git_dir.canonicalize().ok()?;
    let common = match read_small(&git_dir.join("commondir"), PATH_CAP) {
        Ok(c) => {
            let c = PathBuf::from(String::from_utf8(c).ok()?.trim());
            (if c.is_absolute() { c } else { git_dir.join(c) }).canonicalize().ok()?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => git_dir.clone(),
        Err(_) => return None,
    };
    common.join("objects").is_dir().then_some(Repo { top, git_dir, common })
}

fn command() -> Command {
    // the operator's keys are taken out where the program is made (`host::keyless`)
    let mut cmd = std::mem::replace(crate::host::keyless(&mut Command::new("git")), Command::new("git"));
    for name in PLACED {
        cmd.env_remove(name);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0").args(FLAGS);
    cmd
}

/// Run `cmd`, with `input` on its stdin when there is one: what it printed, or why it failed in git's words.
fn finish(mut cmd: Command, input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let what = cmd.get_args().map(|a| a.to_string_lossy().to_string()).find(|a| !a.starts_with('-') && !a.contains('=')).unwrap_or_default();
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("git cannot run ({e})"))?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        // a refusal closes the pipe before the input is all written
        let _ = stdin.write_all(bytes);
    }
    let out = child.wait_with_output().map_err(|e| format!("git {what}: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("git {what} failed: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// The text of what git printed, trimmed.
pub fn text(out: Vec<u8>) -> String {
    String::from_utf8_lossy(&out).trim().to_string()
}

/// The project's own git folder, for its refs and its worktree list only.
pub struct Real {
    git_dir: PathBuf,
    work: Option<PathBuf>,
}

impl Real {
    pub fn of(repo: &Repo) -> Real {
        Real { git_dir: repo.git_dir.clone(), work: Some(repo.top.clone()) }
    }

    /// A git folder named outright (a lane's own, under the project's `worktrees/`), with its work tree.
    pub fn at(git_dir: &Path, work: &Path) -> Real {
        Real { git_dir: git_dir.to_path_buf(), work: Some(work.to_path_buf()) }
    }

    pub fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut cmd = command();
        cmd.arg(format!("--git-dir={}", self.git_dir.display()));
        if let Some(w) = &self.work {
            cmd.arg(format!("--work-tree={}", w.display())).current_dir(w);
        }
        cmd.args(args);
        finish(cmd, None)
    }

    pub fn feed(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
        let mut cmd = command();
        cmd.arg(format!("--git-dir={}", self.git_dir.display())).args(args);
        finish(cmd, Some(input))
    }

    /// The commit a revision names here (`HEAD`, `main~2`), as an id: what the shadow, which has no branches of its own, is given.
    pub fn commit(&self, rev: &str) -> Option<String> {
        self.run(&["rev-parse", "--verify", "-q", "--end-of-options", &format!("{rev}^{{commit}}")]).ok().map(text).filter(|s| !s.is_empty())
    }
}

/// `git init` of a folder that is no repository, with J4n's flags (no template hook runs).
pub fn init(dir: &Path) -> Result<(), String> {
    let mut cmd = command();
    cmd.args(["init", "-q"]).arg(dir);
    finish(cmd, None).map(drop)
}

/// J4n's own git folder for one repository.
pub struct Shadow {
    store: PathBuf,
    repo: Repo,
    /// A throwaway one, removed when it is dropped.
    passing: bool,
}

/// Which index a view works on.
pub enum Index<'a> {
    /// None: the view reads refs and objects only.
    Bare,
    /// A copy of the work tree's own, thrown away with the view.
    Copy,
    /// A lane's, kept in the shadow (`lanes/<task>.index`) from one view to the next.
    Lane(&'a str),
}

impl Shadow {
    /// The shadow of the repository `dir` stands in, under `<home>/git/<project key>/`, made or brought up to date.
    pub fn open(home: &Path, dir: &Path) -> Result<Shadow, String> {
        let repo = find(dir).ok_or_else(|| format!("{} is not in a git repository", dir.display()))?;
        let store = home.join("git").join(project_key(&repo.common));
        Shadow::make(store, repo, false)
    }

    /// A throwaway shadow in a private temporary folder, for a reader that has no J4n home (a part's look at the folder): removed when dropped.
    pub fn passing(dir: &Path) -> Result<Shadow, String> {
        let repo = find(dir).ok_or_else(|| format!("{} is not in a git repository", dir.display()))?;
        // a folder of its own, made here and now: one already at the name (left by anyone) is never taken, nor its config
        let store = (0..100)
            .map(|_| std::env::temp_dir().join(format!("j4n-git-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst))))
            .find(|d| std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(d).is_ok())
            .ok_or("no private temporary folder for J4n's git")?;
        Shadow::make(store, repo, true)
    }

    /// The shadow under `home`, else a throwaway one.
    pub fn of(home: Option<&Path>, dir: &Path) -> Result<Shadow, String> {
        home.map_or_else(|| Shadow::passing(dir), |h| Shadow::open(h, dir))
    }

    fn make(store: PathBuf, repo: Repo, passing: bool) -> Result<Shadow, String> {
        let shown = store.display().to_string();
        let fail = |e: std::io::Error| format!("cannot make J4n's git folder {shown}: {e}");
        crate::state::private_dir(&store).map_err(fail)?;
        for d in ["objects/info", "refs/heads", "refs/tags", "info", "views", "lanes"] {
            fs::create_dir_all(store.join(d)).map_err(fail)?;
        }
        let shadow = Shadow { store, repo, passing };
        if passing || !shadow.store.join("config").is_file() {
            // a repository of SHA-256 ids needs a shadow that says so
            let format = Real { git_dir: shadow.repo.git_dir.clone(), work: None }.run(&["rev-parse", "--show-object-format"]).map(text).unwrap_or_default();
            let ext = if format == "sha256" { "[extensions]\n\tobjectFormat = sha256\n" } else { "" };
            let version = if ext.is_empty() { 0 } else { 1 };
            put(&shadow.store.join("config"), format!("{CONFIG}[core]\n\trepositoryformatversion = {version}\n{ext}").as_bytes()).map_err(fail)?;
        }
        if !shadow.store.join("HEAD").is_file() {
            put(&shadow.store.join("HEAD"), b"ref: refs/heads/none\n").map_err(fail)?;
        }
        let alt = format!("{}\n", shadow.repo.common.join("objects").display());
        if fs::read_to_string(shadow.store.join("objects/info/alternates")).ok().as_deref() != Some(alt.as_str()) {
            put(&shadow.store.join("objects/info/alternates"), alt.as_bytes()).map_err(fail)?;
        }
        let exclude = match read_small(&shadow.repo.common.join("info/exclude"), EXCLUDE_CAP) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            read => read.map_err(fail)?,
        };
        if fs::read(shadow.store.join("info/exclude")).ok().as_ref() != Some(&exclude) {
            put(&shadow.store.join("info/exclude"), &exclude).map_err(fail)?;
        }
        shadow.sweep();
        Ok(shadow)
    }

    /// Views a process left when it was killed, an hour on.
    fn sweep(&self) {
        let Ok(rd) = fs::read_dir(self.store.join("views")) else { return };
        let old = |e: &fs::DirEntry| e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 3600);
        for e in rd.flatten().filter(old) {
            let _ = fs::remove_dir_all(e.path());
        }
    }

    pub fn repo(&self) -> &Repo {
        &self.repo
    }

    pub fn real(&self) -> Real {
        Real::of(&self.repo)
    }

    /// The shadow's own folder.
    pub fn dir(&self) -> &Path {
        &self.store
    }

    /// A view on `index`. With `head`, its `HEAD` is the work tree's commit (what a `status` or a `HEAD` in a range is measured
    /// against); without, it is unborn.
    pub fn view(&self, index: Index, head: bool) -> Result<View<'_>, String> {
        let dir = self.store.join("views").join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let fail = |e: std::io::Error| format!("cannot make a view of J4n's git folder: {e}");
        fs::create_dir_all(&dir).map_err(fail)?;
        let mut view = View { shadow: self, index: dir.join("index"), dir };
        put(&view.dir.join("commondir"), b"../..\n").map_err(fail)?;
        let at = if head { Real { git_dir: self.repo.git_dir.clone(), work: None }.commit("HEAD") } else { None };
        put(&view.dir.join("HEAD"), at.map_or("ref: refs/heads/none\n".to_string(), |c| format!("{c}\n")).as_bytes()).map_err(fail)?;
        let index = match index {
            Index::Bare => return Ok(view),
            Index::Copy => view.index.clone(),
            Index::Lane(task) => self.store.join("lanes").join(format!("{task}.index")),
        };
        if !index.is_file() {
            // a lane cut before its index was the shadow's starts from its own; one that is no plain file, or too big, is refused
            match copy_small(&self.repo.git_dir.join("index"), &index, INDEX_CAP) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                done => done.map_err(fail)?,
            }
            // a split index's other half is looked for beside it
            let plain = |e: &fs::DirEntry| e.file_type().is_ok_and(|t| t.is_file()) && e.file_name().to_string_lossy().starts_with("sharedindex.");
            for e in fs::read_dir(&self.repo.git_dir).into_iter().flatten().flatten().filter(plain) {
                let _ = fs::hard_link(e.path(), view.dir.join(e.file_name())).or_else(|_| copy_small(&e.path(), &view.dir.join(e.file_name()), INDEX_CAP));
            }
        }
        view.index = index;
        Ok(view)
    }

    /// A ref of the shadow's, as a commit id.
    pub fn get(&self, name: &str) -> Option<String> {
        self.view(Index::Bare, false).ok()?.run(&self.repo.top, &["rev-parse", "--verify", "-q", &format!("{name}^{{commit}}")]).ok().map(text).filter(|s| !s.is_empty())
    }

    /// Set a ref of the shadow's to `sha`, or delete it (`None`, with the project's ref [`Self::keep`] made for it).
    pub fn set(&self, name: &str, sha: Option<&str>) -> Result<(), String> {
        let view = self.view(Index::Bare, false)?;
        match sha {
            Some(sha) => view.run(&self.repo.top, &["update-ref", name, sha]),
            None => {
                let _ = self.common().run(&["update-ref", "-d", &kept(name)]);
                view.run(&self.repo.top, &["update-ref", "-d", name])
            }
        }
        .map(drop)
    }

    /// Set a ref of the shadow's to `sha`, a commit of J4n's made on the project's commit `on`, and keep `on` alive in the project
    /// (`refs/j4n/kept/…`): the shadow borrows its files from there, and the project's own refs may stop naming it (an amend, a reset,
    /// a lane's `branch -D`) before a `gc` prunes it. The project's ref is only data; J4n reads the shadow's.
    pub fn keep(&self, name: &str, sha: &str, on: &str) -> Result<(), String> {
        self.set(name, Some(sha))?;
        self.common().run(&["update-ref", &kept(name), on]).map(drop)
    }

    /// The project's common git folder, for its refs (a lane's own git folder shares them).
    fn common(&self) -> Real {
        Real { git_dir: self.repo.common.clone(), work: None }
    }

    /// A lane is gone: its index goes too.
    pub fn forget_lane(&self, task: &str) {
        let _ = fs::remove_file(self.store.join("lanes").join(format!("{task}.index")));
    }
}

impl Drop for Shadow {
    fn drop(&mut self) {
        if self.passing {
            let _ = fs::remove_dir_all(&self.store);
        }
    }
}

/// One use of a shadow: its own `HEAD` and index, removed when dropped (a lane's index stays).
pub struct View<'a> {
    shadow: &'a Shadow,
    dir: PathBuf,
    index: PathBuf,
}

impl View<'_> {
    fn command(&self, cwd: &Path) -> Command {
        let mut cmd = command();
        cmd.current_dir(cwd).arg(format!("--git-dir={}", self.dir.display())).arg(format!("--work-tree={}", self.shadow.repo.top.display())).env("GIT_INDEX_FILE", &self.index);
        cmd
    }

    /// `git <args>` run from `cwd` (inside the work tree: paths are taken and given relative to it, as with `git -C`).
    pub fn run(&self, cwd: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut cmd = self.command(cwd);
        cmd.args(walled(args));
        finish(cmd, None)
    }

    /// [`Self::run`] with `input` on stdin; a refusal is git's own words (`apply`).
    pub fn feed(&self, cwd: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
        let mut cmd = self.command(cwd);
        cmd.args(walled(args));
        finish(cmd, Some(input)).map_err(|e| e.split_once(" failed: ").map_or(e.clone(), |(_, why)| why.to_string()))
    }

    /// What J4n's own `add` must leave out, as pathspecs: every gitlink of the index (mode `160000`), and every folder git does not
    /// track that holds a `.git` (a nested repository, at any depth of an untracked folder).
    pub fn nested(&self) -> Result<Vec<String>, String> {
        let top = &self.shadow.repo.top;
        let mut out = Vec::new();
        let staged = self.run(top, &["ls-files", "-s", "-z"])?;
        for entry in staged.split(|b| *b == 0).filter(|e| !e.is_empty()) {
            let entry = String::from_utf8_lossy(entry);
            if let (Some(("160000", _)), Some((_, path))) = (entry.split_once(' '), entry.split_once('\t')) {
                out.push(path.to_string());
            }
        }
        let others = self.run(top, &["ls-files", "-o", "--directory", "--exclude-standard", "-z"])?;
        let mut budget = 50_000usize;
        for entry in others.split(|b| *b == 0).filter(|e| e.ends_with(b"/")) {
            let rel = String::from_utf8_lossy(&entry[..entry.len() - 1]).to_string();
            repos_under(top, &rel, &mut out, &mut budget);
        }
        Ok(out.into_iter().map(|p| format!(":(exclude,literal){p}")).collect())
    }

    /// Stage the work tree in this view's index: the tracked files (`all` false) or every file git does not ignore, with gitlinks and
    /// nested repositories left out ([`Self::nested`]).
    pub fn add(&self, all: bool) -> Result<(), String> {
        let mut args = vec!["add".to_string(), if all { "-A" } else { "-u" }.to_string(), "--".to_string(), ".".to_string()];
        args.extend(self.nested()?);
        self.run(&self.shadow.repo.top, &args.iter().map(String::as_str).collect::<Vec<_>>()).map(drop)
    }

    /// A commit of the work tree as it stands, made on this view's index with `parent` as its parent: the tracked files (`all` false, as a
    /// stash would hold them) or every file git does not ignore. Never `stash create`, and gitlinks and nested repositories left out
    /// ([`Self::nested`]): `parent` itself when nothing differs from it.
    pub fn snapshot(&self, all: bool, parent: &str, message: &str) -> Result<String, String> {
        let top = &self.shadow.repo.top;
        self.add(all)?;
        let tree = text(self.run(top, &["write-tree"])?);
        if self.run(top, &["rev-parse", "--verify", "-q", &format!("{parent}^{{tree}}")]).map(text).ok().as_deref() == Some(tree.as_str()) {
            return Ok(parent.to_string());
        }
        self.run(top, &["commit-tree", &tree, "-p", parent, "-m", message]).map(text)
    }
}

impl Drop for View<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The folders under `rel` (one git does not track) that hold a `.git`: `rel` itself, or any below it; a repository is not looked into.
fn repos_under(top: &Path, rel: &str, out: &mut Vec<String>, budget: &mut usize) {
    let path = top.join(rel);
    if fs::symlink_metadata(path.join(".git")).is_ok() {
        out.push(rel.to_string());
        return;
    }
    let Ok(rd) = fs::read_dir(&path) else { return };
    for e in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            repos_under(top, &format!("{rel}/{}", e.file_name().to_string_lossy()), out, budget);
        }
    }
}

/// Write a file whole, by a rename: a view made at the same time never reads half of it.
fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

/// What `git <args>` prints in `dir` through a shadow (the one under `home`, else a throwaway one) and a copy of the folder's index,
/// with `HEAD` as the folder's: for a part that only reads. `None` outside a repository, or when git fails.
pub fn read(home: Option<&Path>, dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    Shadow::of(home, dir).ok()?.view(Index::Copy, true).ok()?.run(dir, args).ok()
}
