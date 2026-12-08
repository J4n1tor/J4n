//! `app.private`, the screen-share switch: what the app leaves out of what it draws while others see the screen.
//!
//! - `off` (the default): everything.
//! - `on`: no account's usage. The header says `usage hidden while sharing`, each Usage card and each Connect account says
//!   `hidden while sharing`, and an account is labelled by its agent alone (`claude`), never by its login or plan.
//! - `bars`: the windows' % show (Usage's bars, the header's `claude 5h 42%`), and so does a key's balance (`credits: …`).
//!   A login, a plan word, any price (`$…/mo`), the day and week $ line (`today $… · this week $…`) and the day's spend are
//!   left out, and an account is labelled by its agent.
//!
//! Under `on` and `bars` the money of whole days is left out too: Usage's 14 days of spend and today by task, and the
//! Tasks page's `$… in 24h`. A turn's and a task's own cost still show.
//!
//! The screens draw an account's words from what this module gives them ([`usage`], [`header_usage`], [`connect_state`]),
//! never from the account itself ([`opened`] for the card opened to its window); a test reads their source for that.

use crate::model::connect::{AccountRow, Login};
use crate::model::settings::Account;
use std::sync::atomic::{AtomicU8, Ordering};

/// The setting's three words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Private {
    #[default]
    Off,
    On,
    Bars,
}

/// What a hidden part says.
pub const HIDDEN: &str = "hidden while sharing";

impl Private {
    pub const ALL: [Private; 3] = [Private::Off, Private::On, Private::Bars];

    pub fn name(self) -> &'static str {
        match self {
            Private::Off => "off",
            Private::On => "on",
            Private::Bars => "bars",
        }
    }

    pub fn by_name(name: &str) -> Option<Private> {
        Private::ALL.into_iter().find(|p| p.name() == name)
    }

    /// The next word, for Ctrl+K's row.
    pub fn next(self) -> Private {
        match self {
            Private::Off => Private::On,
            Private::On => Private::Bars,
            Private::Bars => Private::Off,
        }
    }

    /// The money of whole days (14 days of spend, today by task, the Tasks page's 24 h) is drawn.
    pub fn shows_spend(self) -> bool {
        self == Private::Off
    }
}

/// The switch as last set, for the parts that draw a login with no theme at hand (a turn's or a task's `runs`). Set by
/// [`set_shown`] wherever the theme's `private` is set.
static SHOWN: AtomicU8 = AtomicU8::new(0);

/// The theme's `private` was set: the parts drawn from now on follow it.
pub fn set_shown(p: Private) {
    SHOWN.store(Private::ALL.iter().position(|x| *x == p).unwrap_or(0) as u8, Ordering::Relaxed);
}

/// The switch as [`set_shown`] last set it.
pub fn shown() -> Private {
    Private::ALL.get(SHOWN.load(Ordering::Relaxed) as usize).copied().unwrap_or_default()
}

/// What a login is drawn as in `runs` (a chat header, a turn, a task): as the core said it with the switch off, else `login
/// hidden`, as an unnamed login is its e-mail and a named one may be a person's name.
pub fn runs_login(login: &str, p: Private) -> String {
    match p {
        Private::Off => login.to_string(),
        Private::On | Private::Bars => if login.is_empty() { String::new() } else { "login hidden".into() },
    }
}

/// A login's title and its facts' words, as `app.private` lets them show. `nth`: its place among its program's logins, from 1,
/// which names it while the screen is shared (`your login`, `login 2`). Off: its label, and the e-mail among the facts when the
/// label is not it, then org, plan, how it signs in and when that ends. On and bars: no e-mail, org or plan (a login, a plan
/// word, as for the accounts).
pub fn login_words(l: &Login, nth: usize, p: Private) -> (String, Vec<String>) {
    let expires = (!l.expires.is_empty()).then(|| format!("expires {}", l.expires));
    if p == Private::Off {
        let title = [&l.name, &l.label, &l.id].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_default();
        let email = (!l.email.is_empty() && l.email != title).then(|| l.email.clone());
        let facts = [email, Some(l.org.clone()), Some(l.plan.clone()), Some(l.method.clone()), expires].into_iter().flatten().filter(|f| !f.is_empty()).collect();
        return (title, facts);
    }
    let title = if l.own { "your login".to_string() } else if l.paid == "key" { "key".to_string() } else { format!("login {nth}") };
    (title, [Some(l.method.clone()), expires].into_iter().flatten().filter(|f| !f.is_empty()).collect())
}

/// The accounts as Usage and the header may draw them. `on`: the agent's name and `hidden while sharing`, no reading. `bars`:
/// the agent's name, the windows, and only the lines that name no price and no day's spend.
pub fn usage(accounts: &[Account], p: Private) -> Vec<Account> {
    accounts
        .iter()
        .map(|a| match p {
            Private::Off => a.clone(),
            Private::On => Account {
                name: a.agent.clone(),
                agent: a.agent.clone(),
                slot: a.slot,
                stop_pct: a.stop_pct,
                no_reading: true,
                notes: vec![HIDDEN.into()],
                ..Account::default()
            },
            Private::Bars => Account {
                name: a.agent.clone(),
                plan: String::new(),
                notes: a.notes.iter().filter(|n| note_shown_in_bars(n)).cloned().collect(),
                days: Vec::new(),
                today: Vec::new(),
                ..a.clone()
            },
        })
        .collect()
}

/// What opens card `n` of [`usage`]'s list: its account's own name, as two accounts of one agent are drawn with the same.
pub fn opening(accounts: &[Account], n: usize) -> String {
    accounts.get(n).map(|a| a.name.clone()).unwrap_or_default()
}

/// The card [`opening`] opened, as [`usage`] draws it; none under `on`, where a card does not open.
pub fn opened(accounts: &[Account], open: &str, p: Private) -> Option<Account> {
    let at = accounts.iter().position(|a| a.name == open).filter(|_| p != Private::On)?;
    usage(accounts, p).into_iter().nth(at)
}

/// A line of J4n's about an account that `bars` keeps: a key's balance, and any line that names no money.
fn note_shown_in_bars(note: &str) -> bool {
    note.starts_with("credits:") || !(note.contains('$') || note.starts_with("today "))
}

/// The header's usage: each account read so far, `claude-1 5h 42%`; `bars` names the agent; `on` says it is hidden. Empty
/// when no account was read.
pub fn header_usage(accounts: &[Account], p: Private) -> String {
    let read: Vec<&Account> = accounts.iter().filter(|a| !a.no_reading).collect();
    if read.is_empty() {
        return String::new();
    }
    match p {
        Private::On => format!("usage {HIDDEN}"),
        Private::Off | Private::Bars => usage(&read.into_iter().cloned().collect::<Vec<_>>(), p)
            .iter()
            .map(|a| format!("{} 5h {:.0}%", a.name, a.window_pct))
            .collect::<Vec<_>>()
            .join(" · "),
    }
}

/// A Connect account's name and its state while signed in: `claude-1` and `max · 5h 42%`; `bars` gives the agent and
/// `5h 42%`; `on` the agent and `hidden while sharing`. `agent` is the card the account sits under.
pub fn connect_state(acc: &AccountRow, agent: &str, p: Private) -> (String, String) {
    let pct = format!("5h {:.0}%", acc.window_pct);
    match p {
        Private::Off if acc.plan.is_empty() => (acc.name.clone(), pct),
        Private::Off => (acc.name.clone(), format!("{} · {pct}", acc.plan)),
        Private::Bars => (agent.to_string(), pct),
        Private::On => (agent.to_string(), HIDDEN.into()),
    }
}

/// A Connect account's window is high enough to warn: never said while it is hidden.
pub fn connect_warns(acc: &AccountRow, p: Private) -> bool {
    p != Private::On && acc.window_pct >= 80.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Store;
    use crate::model::settings::from_usage_value;
    use std::path::Path;

    /// The usage value as the core sends it for a priced plan, a login, the day and week line, and the demo key's balance.
    fn core_accounts() -> Vec<Account> {
        let mut store = Store::default();
        let value = serde_json::json!([
            {"group": "claude · work · max $200/mo"},
            {"label": "5h", "f": 0.42, "tone": "", "note": "resets in 1:40", "resets_ms": 2000, "left": "1:40"},
            {"label": "7d", "f": 0.18, "tone": "", "note": ""},
            {"text": "today $0.12 · 3 runs · this week $1.40 · 21 runs"},
            {"text": "as claude reported it · as of 2m", "tone": "dim"},
            {"group": "claude · home · pro"},
            {"label": "5h", "f": 0.07, "tone": "", "note": ""},
            {"group": "OpenRouter · J4n's own key"},
            {"text": "credits: $3.12 left of $4.00"}
        ]);
        from_usage_value(&mut store, &value);
        let mut accounts = store.usage.accounts;
        // A plan word as a fixture or an older core gives it, on its own.
        accounts[1].plan = "pro".into();
        accounts
    }

    fn connect_rows() -> Vec<AccountRow> {
        vec![
            AccountRow { name: "claude-1".into(), plan: "max".into(), window_pct: 42.0, ..AccountRow::default() },
            AccountRow { name: "claude-2".into(), plan: "pro $20/mo".into(), window_pct: 91.0, ..AccountRow::default() },
        ]
    }

    /// Every word the header, the Usage cards and the Connect accounts draw of an account under `p`: what the screens build
    /// from this module's output (a card's head is its name and `<plan> plan`, a read card adds its bars' `N%`).
    fn drawn(p: Private) -> Vec<String> {
        let accounts = core_accounts();
        let mut out = vec![header_usage(&accounts, p)];
        for a in usage(&accounts, p) {
            out.push(a.name.clone());
            if !a.plan.is_empty() {
                out.push(format!("{} plan", a.plan));
            }
            if !a.no_reading {
                out.push(format!("{:.0}%", a.window_pct));
                out.push(format!("{:.0}%", a.week_pct));
            }
            out.extend(a.notes.iter().cloned());
            out.extend(a.today.iter().map(|t| crate::parts::usd(t.usd_micros)));
        }
        for acc in connect_rows() {
            let (name, state) = connect_state(&acc, "claude", p);
            out.extend([name, state]);
        }
        out
    }

    const PLAN_WORDS: [&str; 8] = ["free", "pro", "plus", "max", "team", "business", "enterprise", "api"];

    fn has_plan_word(text: &str) -> bool {
        text.split(|c: char| !c.is_alphanumeric()).any(|w| PLAN_WORDS.contains(&w.to_lowercase().as_str()))
    }

    #[test]
    fn off_draws_everything() {
        let all = drawn(Private::Off).join("\n");
        for word in ["42%", "max $200/mo", "today $0.12", "credits: $3.12", "claude-1", "max · 5h 42%"] {
            assert!(all.contains(word), "off draws {word:?}:\n{all}");
        }
    }

    /// Under `on` no drawn text holds a window's %, and no account is named by its login.
    #[test]
    fn on_draws_no_window_percent() {
        for text in drawn(Private::On) {
            assert!(!text.contains('%'), "a window's % under on: {text:?}");
            assert!(!text.contains("work") && !text.contains("home") && !text.contains("claude-"), "a login under on: {text:?}");
            assert!(!text.contains('$'), "money under on: {text:?}");
        }
        assert_eq!(header_usage(&core_accounts(), Private::On), "usage hidden while sharing");
    }

    /// Under `bars` the windows' % and the key's balance show, and no drawn text holds a plan word, a `$…/mo` or a
    /// `today $` line.
    #[test]
    fn bars_draws_the_windows_and_no_plan_or_day() {
        let drawn = drawn(Private::Bars);
        for text in &drawn {
            assert!(!has_plan_word(text), "a plan word under bars: {text:?}");
            assert!(!text.contains("/mo"), "a price under bars: {text:?}");
            assert!(!text.contains("today $"), "the day and week $ line under bars: {text:?}");
            assert!(!text.contains("work") && !text.contains("home") && !text.contains("claude-"), "a login under bars: {text:?}");
        }
        let all = drawn.join("\n");
        assert!(all.contains("claude 5h 42%"), "the header's window: {all}");
        assert!(all.contains("credits: $3.12 left of $4.00"), "the key's balance: {all}");
        assert!(all.contains("5h 91%"), "Connect's window: {all}");
    }

    /// Under `bars` `claude · work` and `claude · home` are both drawn `claude`: a click on the second card opens its own window.
    #[test]
    fn a_card_opens_its_own_account_under_bars() {
        let accounts = core_accounts();
        let drawn = usage(&accounts, Private::Bars);
        assert_eq!(drawn[0].name, drawn[1].name, "the fixture's two cards are drawn alike");
        let home = opened(&accounts, &opening(&accounts, 1), Private::Bars).expect("the second card opens");
        assert_eq!(home.window_pct, accounts[1].window_pct);
        assert_eq!(home.name, "claude", "drawn by its agent");
        assert!(opened(&accounts, &opening(&accounts, 1), Private::On).is_none(), "no card opens under on");
    }

    #[test]
    fn the_words_read_back() {
        for p in Private::ALL {
            assert_eq!(Private::by_name(p.name()), Some(p));
        }
        assert_eq!(Private::by_name("system"), None);
    }

    /// The screens that draw an account take its words from this module: a line of theirs that reads the accounts or an
    /// account's plan, window or lines without going through it would draw them whatever the switch says.
    #[test]
    fn the_screens_draw_accounts_only_through_this_module() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let files = ["shell/mod.rs", "screens/settings/usage.rs", "screens/connect/agents.rs", "screens/tasks/list.rs"];
        for file in files {
            let text = std::fs::read_to_string(src.join(file)).expect("a source file");
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default();
                let reads_accounts = code.contains("usage.accounts") && !code.contains("private::");
                let reads_row = file.ends_with("agents.rs") && (code.contains("acc.plan") || code.contains("acc.window_pct"));
                assert!(!reads_accounts && !reads_row, "{file}:{}: an account drawn past app.private: {}", n + 1, line.trim());
            }
        }
    }
}
