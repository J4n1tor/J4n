//! What the operator sees of J4n in its desktop app: where the app shows its panels, as the app last said it while that connection is
//! open, and the operator's own terminals. A doer with a shell is told of it, and so is the read of a line, only while an app is attached.

use j4n_wire::PanelAt;
use serde_json::Value as Json;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// What a doer with a shell is told while the app is attached; `{layout}` is [`Desk::line`].
pub const TELL: &str = "The operator watches J4n's desktop app. Layout now: {layout}. Run commands in your own shell as usual and read their output there (listings, tests, builds, scripts). Only a program the operator must see or use themselves (a game, a TUI, a server they will open) goes to a tab of the app's Terminal panel: with the `term_run` tool of J4n's toolbox when you have it, else `j4n term run '<command>'` from your shell; it prints the tab's id and first lines, and `term_read` (`j4n term read <id>`) shows its screen later. To show the operator something the app cannot (a picker, a table to browse), run a small script with `j4n term view '<command>'`: it runs walled, with no network. Never open terminal windows (foot, xterm, kitty, gnome-terminal) or tmux/screen for the operator.";

static CONN: AtomicU64 = AtomicU64::new(1);

/// A new connection's number, for [`Desk::said`] and [`Desk::gone`].
pub fn conn() -> u64 {
    CONN.fetch_add(1, Ordering::SeqCst)
}

type Sessions = Box<dyn Fn() -> Vec<Json> + Send + Sync>;

pub struct Desk {
    /// Each open connection that said a layout, the chat's place and the panels, the one that said it last at the end.
    said: Mutex<Vec<(u64, String, Vec<PanelAt>)>>,
    /// The operator's terminals as their list says them (`session`, `title`, `kind`, `alive`).
    sessions: Sessions,
}

impl Desk {
    pub fn new(sessions: impl Fn() -> Vec<Json> + Send + Sync + 'static) -> Desk {
        Desk { said: Mutex::new(Vec::new()), sessions: Box::new(sessions) }
    }

    /// The app on connection `conn` says where its panels are.
    pub fn said(&self, conn: u64, chat: String, panels: Vec<PanelAt>) {
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        said.retain(|(c, ..)| *c != conn);
        said.push((conn, chat, panels));
    }

    /// Connection `conn` ended: the layout it said goes with it, and another app still attached is the one that counts.
    pub fn gone(&self, conn: u64) {
        self.said.lock().unwrap_or_else(|e| e.into_inner()).retain(|(c, ..)| *c != conn);
    }

    /// Whether an app is attached: a connection open now said its layout.
    pub fn attached(&self) -> bool {
        !self.said.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    /// The layout as one line, the Terminal panel with its tabs: `chat left · Terminal panel bottom, open, tabs: 1 bash, 2 python3
    /// snake.py · Tasks panel hidden`. None: no app is attached.
    pub fn line(&self) -> Option<String> {
        let (_, chat, panels) = self.said.lock().unwrap_or_else(|e| e.into_inner()).last().cloned()?;
        let tabs: Vec<String> = (self.sessions)()
            .iter()
            .filter(|s| s["kind"] == "you")
            .map(|s| format!("{} {}{}", s["session"].as_str().unwrap_or_default(), s["title"].as_str().unwrap_or_default(), if s["alive"] == false { " (ended)" } else { "" }))
            .collect();
        let mut parts = vec![format!("chat {}", if chat.is_empty() { "left" } else { &chat })];
        for p in &panels {
            let name = p.id.chars().next().map(|c| c.to_uppercase().chain(p.id.chars().skip(1)).collect::<String>()).unwrap_or_default();
            let mut words = format!("{name} panel {}", if p.place.is_empty() { "hidden" } else { &p.place });
            if p.open && p.place != "hidden" {
                words.push_str(", open");
            }
            if p.id == "terminal" {
                words.push_str(&if tabs.is_empty() { ", no tabs".to_string() } else { format!(", tabs: {}", tabs.join(", ")) });
            }
            parts.push(words);
        }
        Some(parts.join(" · "))
    }

    /// What a doer with a shell is told now; none while no app is attached.
    pub fn tell(&self) -> Option<String> {
        self.line().map(|l| TELL.replace("{layout}", &l))
    }
}
