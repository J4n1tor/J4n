//! The layout the app remembers per user: which panels are shown and where, the docks' sizes, split, the Tasks panel's
//! chips, and the look. One file,
//! `$XDG_STATE_HOME/j4n-app/layout.json` (`~/.local/state/j4n-app/layout.json`), kept apart from J4n's own folder, which
//! holds the core's state. Read once at start; written a moment after the last change, on quit, and when the main window
//! closes, through a temporary file renamed over the old one. A run on a fixture never reads or writes it.

use crate::model::chat::Feed;
use crate::model::panels::{PanelState, Panels};
use crate::private::Private;
use crate::theme::{Mode, Palette, Theme};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The file's version; a file of another is set aside, not read.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remembered {
    pub v: u32,
    pub panels: Shown,
    pub right_w: f32,
    pub bottom_h: f32,
    pub split: bool,
    pub look: Look,
    /// A file of an earlier build has none: Done listed, J4n's helpers not.
    #[serde(default)]
    pub tasks: TaskChips,
}

/// Each panel's state, by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub waiting: PanelState,
    pub tasks: PanelState,
    /// A file of an earlier build has no Log panel: it docks at the bottom, as a new one does.
    #[serde(default = "log_panel")]
    pub log: PanelState,
    pub terminal: PanelState,
    pub browser: PanelState,
}

fn log_panel() -> PanelState {
    Panels::default().log
}

/// The Tasks panel's two chips: Done's rows listed, J4n's own helper tasks listed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskChips {
    pub done: bool,
    pub helpers: bool,
}

impl Default for TaskChips {
    fn default() -> TaskChips {
        let v = crate::model::tasks::TasksView::default();
        TaskChips { done: v.done, helpers: v.helpers }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub palette: String,
    /// `dark`, `light` or `system` (the desktop's, read at each start) once chosen in the app; none is dark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub motion: bool,
    /// `app.private`'s word once chosen in the app; none is `off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private: Option<String>,
    /// `chat.steps`'s word once chosen in the app; none is `live`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<String>,
}

impl Look {
    pub fn of(theme: &Theme) -> Look {
        let mode = if theme.follow { SYSTEM } else { theme.mode.name() };
        Look {
            palette: theme.palette.name().into(),
            mode: Some(mode.into()),
            motion: theme.motion,
            private: Some(theme.private.name().into()),
            steps: Some(theme.steps.name().into()),
        }
    }

    pub fn palette(&self) -> Option<Palette> {
        Palette::by_name(&self.palette)
    }

    pub fn mode(&self) -> Option<Mode> {
        self.mode.as_deref().and_then(Mode::by_name)
    }

    pub fn private(&self) -> Option<Private> {
        self.private.as_deref().and_then(Private::by_name)
    }

    pub fn steps(&self) -> Option<Feed> {
        self.steps.as_deref().and_then(Feed::by_name)
    }

    /// `app.mode` was set to `system`: the desktop's mode is read at each start.
    pub fn follows(&self) -> bool {
        self.mode.as_deref() == Some(SYSTEM)
    }

    /// What is written of the look `now`: each part changed since the start (`start`), else what the file held. A part given
    /// by a flag, or the dark a start falls back to, is never written until it is changed here.
    pub fn kept(now: Look, start: &Look, file: Option<&Look>) -> Look {
        let palette = if now.palette != start.palette { now.palette } else { file.map_or(now.palette, |f| f.palette.clone()) };
        let motion = if now.motion != start.motion { now.motion } else { file.map_or(now.motion, |f| f.motion) };
        let mode = if now.mode != start.mode { now.mode } else { file.and_then(|f| f.mode.clone()) };
        let private = if now.private != start.private { now.private } else { file.and_then(|f| f.private.clone()) };
        let steps = if now.steps != start.steps { now.steps } else { file.and_then(|f| f.steps.clone()) };
        Look { palette, mode, motion, private, steps }
    }
}

impl Remembered {
    pub fn of(panels: &Panels, split: bool, look: Look, tasks: TaskChips) -> Remembered {
        Remembered {
            v: VERSION,
            panels: Shown {
                waiting: panels.waiting.clone(),
                tasks: panels.tasks.clone(),
                log: panels.log.clone(),
                terminal: panels.terminal.clone(),
                browser: panels.browser.clone(),
            },
            right_w: panels.right_w,
            bottom_h: panels.bottom_h,
            split,
            look,
            tasks,
        }
    }

    /// The panels as remembered, the sizes kept to what a dock can be.
    pub fn panels(&self) -> Panels {
        Panels {
            waiting: self.panels.waiting.clone(),
            tasks: self.panels.tasks.clone(),
            log: self.panels.log.clone(),
            terminal: self.panels.terminal.clone(),
            browser: self.panels.browser.clone(),
            right_w: self.right_w.max(crate::shell::layout::RIGHT_MIN),
            bottom_h: self.bottom_h.max(crate::shell::layout::BOTTOM_MIN),
            unfold: None,
        }
    }
}

/// `app.mode`'s word for the desktop's mode.
pub const SYSTEM: &str = "system";

/// The mode a start opens in: the flag's, else the one chosen in the app; dark when none was. None: the desktop's, read from
/// the window (`app.mode` set to `system`, and no flag).
pub fn start_mode(flag: Option<Mode>, file: Option<&Look>) -> Option<Mode> {
    match (flag, file) {
        (Some(mode), _) => Some(mode),
        (None, Some(look)) if look.follows() => None,
        (None, file) => Some(file.and_then(Look::mode).unwrap_or(Mode::Dark)),
    }
}

/// `$XDG_STATE_HOME/j4n-app/layout.json`, or under `~/.local/state` when the variable is not set.
pub fn path() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("j4n-app").join("layout.json"))
}

/// What reading the file found.
#[derive(Debug, PartialEq)]
pub enum Read {
    Found(Remembered),
    /// No file yet: the defaults.
    None,
    /// A file that does not parse, or of another version: set aside as `layout.json.bad`, and why.
    Bad(String),
}

pub fn read(path: &Path) -> Read {
    let Ok(text) = std::fs::read_to_string(path) else { return Read::None };
    let why = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(v) if v.get("v").and_then(|v| v.as_u64()) != Some(VERSION as u64) => format!("version {} is not {VERSION}", v.get("v").map(|v| v.to_string()).unwrap_or_else(|| "none".into())),
        Ok(v) => match serde_json::from_value::<Remembered>(v) {
            Ok(r) => return Read::Found(r),
            Err(e) => e.to_string(),
        },
        Err(e) => e.to_string(),
    };
    let bad = path.with_extension("json.bad");
    let _ = std::fs::rename(path, &bad);
    Read::Bad(format!("the remembered layout was set aside ({why}): {}", bad.display()))
}

/// Writes the file whole: a temporary file beside it, renamed over the old one, so a crash never leaves half a file.
pub fn write(path: &Path, r: &Remembered) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(r).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, path)
}

/// The file a run remembers to: none on a fixture, so a fixture's look and panels never reach the operator's own.
pub fn file_for(fixture: bool) -> Option<PathBuf> {
    if fixture { None } else { path() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::panels::Dock;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("j4n-app-remember-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a test folder");
        dir
    }

    fn sample() -> Remembered {
        let mut p = Panels::default();
        p.waiting.shown = true;
        p.terminal.side = Dock::Right;
        p.right_w = 360.0;
        Remembered::of(&p, false, Look { palette: "sumi".into(), mode: Some("light".into()), motion: false, private: Some("bars".into()), steps: Some("folded".into()) }, TaskChips { done: false, helpers: true })
    }

    #[test]
    fn what_is_written_reads_back() {
        let path = folder("round").join("j4n-app/layout.json");
        write(&path, &sample()).expect("written");
        assert_eq!(read(&path), Read::Found(sample()));
        let p = sample().panels();
        assert!(p.waiting.shown && p.terminal.side == Dock::Right && p.right_w == 360.0);
        assert!(!path.with_extension("json.tmp").exists(), "the temporary file is renamed, not left");
    }

    /// A file written before the Log was a panel and the Tasks panel had chips reads: the Log docks at the bottom, Done is
    /// listed and the helpers are not.
    #[test]
    fn a_file_of_an_earlier_build_reads() {
        let path = folder("earlier").join("layout.json");
        let old = r#"{"v": 1, "panels": {"tasks": {"shown": true}}, "right_w": 400, "bottom_h": 280, "split": true, "look": {"palette": "sumi", "motion": true}}"#;
        std::fs::write(&path, old).expect("written");
        let Read::Found(r) = read(&path) else { panic!("an earlier file reads") };
        assert!(r.panels().tasks.shown && r.panels().log.side == Dock::Bottom && !r.panels().log.shown);
        assert_eq!(r.tasks, TaskChips { done: true, helpers: false });
    }

    #[test]
    fn a_bad_file_is_set_aside_and_the_defaults_are_used() {
        let dir = folder("bad");
        let path = dir.join("layout.json");
        std::fs::write(&path, "{ not json").expect("written");
        assert!(matches!(read(&path), Read::Bad(_)));
        assert!(!path.exists() && dir.join("layout.json.bad").exists(), "renamed to .bad");
        assert_eq!(read(&path), Read::None, "next start: no file, the defaults");
    }

    #[test]
    fn a_file_of_another_version_is_set_aside() {
        let dir = folder("version");
        let path = dir.join("layout.json");
        std::fs::write(&path, r#"{"v": 2, "panels": {}}"#).expect("written");
        match read(&path) {
            Read::Bad(why) => assert!(why.contains("version 2"), "{why}"),
            other => panic!("{other:?}"),
        }
        assert!(dir.join("layout.json.bad").exists());
    }

    #[test]
    fn a_start_is_dark_until_a_mode_is_chosen() {
        let look = |mode: Option<&str>| Look { palette: "sumi".into(), mode: mode.map(Into::into), motion: true, private: None, steps: None };
        assert_eq!(start_mode(None, None), Some(Mode::Dark), "no file: dark, whatever the desktop's mode");
        assert_eq!(start_mode(None, Some(&look(None))), Some(Mode::Dark), "a file of an earlier build, no mode in it: dark");
        assert_eq!(start_mode(None, Some(&look(Some("light")))), Some(Mode::Light), "light chosen in the app: light");
        assert_eq!(start_mode(None, Some(&look(Some("system")))), None, "system chosen: the desktop's, read from the window");
        assert_eq!(start_mode(Some(Mode::Light), Some(&look(Some("system")))), Some(Mode::Light), "the flag wins for the run");
        let mut theme = Theme::new(Palette::Sumi, Mode::Light, true);
        theme.follow = true;
        assert_eq!(Look::of(&theme).mode.as_deref(), Some("system"), "following the desktop is written as its word, not as the mode it read");
        theme.flip_mode();
        assert_eq!((Look::of(&theme).mode.as_deref(), theme.mode), (Some("dark"), Mode::Dark), "a flip is a choice: the desktop is no longer followed");
    }

    #[test]
    fn the_start_mode_is_not_written_until_it_is_chosen() {
        let look = |palette: &str, mode: Option<&str>, motion| Look { palette: palette.into(), mode: mode.map(Into::into), motion, private: None, steps: None };
        let start = look("sumi", Some("dark"), true);
        assert_eq!(Look::kept(start.clone(), &start, None), look("sumi", None, true), "no file, nothing changed: no mode written, the next start is dark");
        let now = look("kiri", Some("dark"), true);
        assert_eq!(Look::kept(now, &start, None), look("kiri", None, true), "a palette chosen: still no mode written");
        let now = look("sumi", Some("light"), true);
        assert_eq!(Look::kept(now, &start, None), look("sumi", Some("light"), true), "a mode chosen: written");
        let file = look("kiri", Some("light"), false);
        let flags = look("sumi", Some("light"), true);
        assert_eq!(Look::kept(flags.clone(), &flags, Some(&file)), file, "a look given by flags: the file's is kept");
        let legacy: Look = serde_json::from_str(r#"{"palette": "sumi", "motion": true}"#).expect("a look with no mode reads");
        assert_eq!(legacy.mode(), None);
        assert!(!serde_json::to_string(&legacy).expect("written").contains("mode"), "no mode: none written");
        assert_eq!(legacy.private(), None, "no word: app.private is off");
        let start = Look { private: Some("off".into()), ..start };
        assert_eq!(Look::kept(start.clone(), &start, None).private, None, "app.private untouched: not written");
        let now = Look { private: Some("on".into()), ..start.clone() };
        assert_eq!(Look::kept(now, &start, None).private(), Some(Private::On), "app.private chosen: written, so a restart keeps it hidden");
        // chat.steps: a file of an earlier build reads, live; untouched it is not written, chosen it is
        assert_eq!(legacy.steps(), None, "no word: chat.steps is live");
        let start = Look { steps: Some("live".into()), ..start };
        assert_eq!(Look::kept(start.clone(), &start, None).steps, None, "chat.steps untouched: not written");
        let now = Look { steps: Some("folded".into()), ..start.clone() };
        assert_eq!(Look::kept(now, &start, None).steps(), Some(Feed::Folded), "chat.steps chosen: written");
    }

    #[test]
    fn a_fixture_run_has_no_file() {
        assert_eq!(file_for(true), None);
    }
}
