//! Settings (with F1's sentences as the summary) and Usage.

use super::{ModelLabel, Store};
use j4n_proto::Row;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsModel {
    /// F1's sentences at the top (the first run's result). A value the operator can change is written `[words](key)`: it is
    /// drawn as a link that jumps to the setting's row. New, §Data "First run": the core sends no summary yet.
    pub summary: Vec<String>,
    /// The chip strip: the sections in order. Empty: the order the rows bring them in.
    pub sections: Vec<String>,
    pub rows: Vec<Setting>,
    /// What the page shows now; a fixture sets it to shoot a state.
    pub view: SettingsView,
}

/// The page's own state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsView {
    /// The section scrolled to on open.
    pub section: String,
    /// The setting whose choices are open (a dropdown).
    pub menu: String,
    /// The setting typed in now.
    pub edit: String,
    /// The find field's words.
    pub find: String,
    /// The body scrolled down this far on open, in pixels (the strip then follows the scroll).
    pub scroll: f32,
}

/// One row: name, control, one line of what it does, the "no say" reason when locked.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setting {
    /// The setting key, sent back with `set`.
    pub key: String,
    /// The name shown. Live rows carry none yet: the key stands in, drawn in mono.
    pub name: String,
    /// New, §Data "Settings": `section` where the view lacks it. Live, the key's first part stands in.
    pub section: String,
    pub kind: SettingKind,
    pub value: Json,
    pub default: Json,
    pub choices: Vec<String>,
    /// What it does, one line.
    pub help: String,
    /// Why it cannot be changed here (a rule, a pack, the place). New, §Data "Settings": the view's `says` is not on the wire.
    pub locked: Option<String>,
    /// Takes effect at once; false waits for the next start.
    pub live: bool,
    /// Changed, and the change waits for the next start.
    pub waits: bool,
    /// A key: shows `set` / `unset` only, and is typed where J4n runs.
    pub secret: bool,
    /// A number that must be whole (the core's `int`): sent as an integer.
    pub whole: bool,
    /// A number's bounds.
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    #[default]
    Bool,
    Choice,
    Text,
    Number,
    /// Milliseconds, shown and typed in the one time unit (`6h`).
    Duration,
}

impl Setting {
    /// The key stands in for a name the core does not send.
    pub fn keyed_name(&self) -> bool {
        self.name.is_empty() || self.name == self.key
    }

    pub fn on(&self) -> bool {
        match &self.value {
            Json::Bool(b) => *b,
            Json::String(s) => matches!(s.as_str(), "on" | "true" | "yes" | "set"),
            _ => false,
        }
    }

    /// The value as words: `on`, `auto`, `97`, `6h`, `set`.
    pub fn words(&self) -> String {
        if self.secret {
            return if self.on() { "set".into() } else { "unset".into() };
        }
        match (&self.value, self.kind) {
            (Json::Number(n), SettingKind::Duration) => crate::parts::age(n.as_f64().unwrap_or(0.0).max(0.0) as u64),
            (Json::Number(n), _) => number_words(n.as_f64().unwrap_or(0.0)),
            (Json::String(s), _) => s.clone(),
            (Json::Bool(b), _) => if *b { "on" } else { "off" }.into(),
            (Json::Null, _) => String::new(),
            (other, _) => other.to_string(),
        }
    }

    /// What was typed, as the value to send; the reason when it is not one.
    pub fn parse(&self, typed: &str) -> Result<Json, String> {
        let typed = typed.trim();
        match self.kind {
            SettingKind::Number => {
                let n: f64 = typed.parse().map_err(|_| format!("{typed:?} is not a number"))?;
                if let Some(min) = self.min.filter(|m| n < *m) {
                    return Err(format!("at least {}", number_words(min)));
                }
                if let Some(max) = self.max.filter(|m| n > *m) {
                    return Err(format!("at most {}", number_words(max)));
                }
                match self.whole {
                    true if n.fract() != 0.0 => Err("a whole number".into()),
                    true => Ok(Json::from(n as i64)),
                    false => Ok(Json::from(n)),
                }
            }
            // The core reads a time in its words (`2h`, `90m`), not in milliseconds.
            SettingKind::Duration => match duration_ms(typed) {
                Some(_) if typed.ends_with(|c: char| c.is_ascii_alphabetic()) => Ok(Json::from(typed)),
                _ => Err(format!("{typed:?} is not a time: 90s, 30m, 6h, 2d")),
            },
            _ => Ok(Json::from(typed)),
        }
    }

    /// Matches the find field's words (any case, in the name, the key or the line).
    pub fn found(&self, find: &str) -> bool {
        let find = find.trim().to_lowercase();
        find.is_empty() || [&self.name, &self.key, &self.help].iter().any(|s| s.to_lowercase().contains(&find))
    }
}

fn number_words(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// `90s`, `30m`, `6h`, `2d`, or plain milliseconds.
pub fn duration_ms(typed: &str) -> Option<u64> {
    let (digits, unit) = typed.split_at(typed.find(|c: char| !c.is_ascii_digit()).unwrap_or(typed.len()));
    let n: u64 = digits.parse().ok()?;
    let per = match unit.trim() {
        "" | "ms" => 1,
        "s" => 1000,
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        _ => return None,
    };
    Some(n * per)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageModel {
    pub accounts: Vec<Account>,
    /// The usage value as J4n sent it (live), for what the cards do not show yet.
    pub raw: Json,
    /// The account card opened to its window over time (U2), by the account's own name, not the one `app.private` draws;
    /// empty: the cards.
    pub open: String,
}

/// One account card: 5h and week bars with the 97% stop line, 14-day spend by agent, today by task.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// `claude-1`
    pub name: String,
    pub agent: String,
    pub slot: u8,
    pub plan: String,
    pub window_pct: f32,
    pub week_pct: f32,
    /// The stop line, 97 by default.
    pub stop_pct: f32,
    /// The 5h window resets in, worded (`1h`). Live, [`Account::resets_ms`] is counted down instead.
    pub resets: String,
    /// When the 5h window resets (live: the entry's `resets_ms`).
    pub resets_ms: Option<u64>,
    pub week_resets: String,
    pub week_resets_ms: Option<u64>,
    /// No window was read yet: the bars are not drawn, the notes say why.
    pub no_reading: bool,
    /// J4n's own lines for the account (`no reading yet …`, `today $0.12 · …`, `limited, back in 1:40`).
    pub notes: Vec<String>,
    /// 14 days, oldest first: spend per agent. New, §Data "Usage": the core sends no days yet.
    pub days: Vec<DaySpend>,
    /// New, §Data "Usage": `effort` per task. Today by task with the model label.
    pub today: Vec<TaskSpend>,
    /// New, §Data "Usage": a window series (`bind` or a `usage` field). The window over time, U2's chart.
    pub series: Vec<Point>,
}

impl Account {
    /// The 5h window's reset in the one unit (`40m`), counted from `now`.
    pub fn resets_words(&self, now: u64) -> String {
        match self.resets_ms {
            Some(at) => crate::parts::age(at.saturating_sub(now)),
            None => self.resets.clone(),
        }
    }

    pub fn week_resets_words(&self, now: u64) -> String {
        match self.week_resets_ms {
            Some(at) => crate::parts::age(at.saturating_sub(now)),
            None => self.week_resets.clone(),
        }
    }

    /// When the 5h window resets: the live moment, else the fixture's words counted from `now`.
    pub fn resets_at(&self, now: u64) -> Option<u64> {
        self.resets_ms.or_else(|| duration_ms(&self.resets).map(|ms| now + ms))
    }

    /// The window's pace, in percent an hour: the climb since the window's first point, over the time since. None with less
    /// than ten minutes of series.
    pub fn pace_per_h(&self) -> Option<f32> {
        let (first, last) = (self.series.first()?, self.series.last()?);
        let span = last.at_ms.checked_sub(first.at_ms).filter(|s| *s >= 600_000)?;
        Some((last.pct - first.pct) / (span as f32 / 3_600_000.0))
    }

    /// How long until the stop line at this pace, in ms; None when it is not reached before the reset.
    pub fn stop_in_ms(&self, now: u64) -> Option<u64> {
        let pace = self.pace_per_h().filter(|p| *p > 0.0)?;
        let left = (self.stop_pct - self.window_pct).max(0.0);
        let ms = (left / pace * 3_600_000.0) as u64;
        match self.resets_at(now) {
            Some(at) if now + ms > at => None,
            _ => Some(ms),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DaySpend {
    pub day: String,
    /// usd micros per agent.
    pub by_agent: Vec<(String, u64)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskSpend {
    pub goal: String,
    pub by: ModelLabel,
    pub usd_micros: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub at_ms: u64,
    pub pct: f32,
}

/// The `settings` topic's rows (STAGE4B §2.4): cells `[key, the value worded, …, what it does]`, the setting under
/// `data.edit` (`kind` bool/enum/int/num/usd/dur/str/secret, `value`, `options`, `min`, `max`, `next_start`, `waits`), and a
/// detail line `default <word>`.
pub fn from_settings_rows(store: &mut Store) {
    store.settings.rows = store.wire.settings.rows.iter().map(setting_of_row).collect();
}

fn setting_of_row(row: &Row) -> Setting {
    let data = row.data.clone().unwrap_or_default();
    let edit = data.get("edit").cloned().unwrap_or_default();
    let text = |v: &Json, k: &str| v.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let num = |k: &str| edit.get(k).and_then(Json::as_f64);
    let cells: Vec<&str> = row.cells.iter().map(|c| c.text.as_str()).collect();
    let kind_word = text(&edit, "kind");
    let secret = kind_word == "secret" || data.get("secret").is_some();
    let kind = match kind_word.as_str() {
        "bool" => SettingKind::Bool,
        "enum" | "choice" => SettingKind::Choice,
        "int" | "num" | "number" | "usd" => SettingKind::Number,
        "dur" => SettingKind::Duration,
        _ => SettingKind::Text,
    };
    // A key's value is never sent: the row's worded cell says `set` or `unset`.
    let value = if secret { Json::from(cells.get(1).copied().unwrap_or("unset")) } else { edit.get("value").cloned().unwrap_or_default() };
    let default = row
        .detail
        .iter()
        .find_map(|d| d.text.strip_prefix("default "))
        .map(|w| Json::from(w.split(" · ").next().unwrap_or(w).trim()))
        .unwrap_or_default();
    // The line: the view's brief, else its last cell that says something past the key and the value.
    let doc = Some(text(&data, "brief"))
        .filter(|b| !b.is_empty())
        .or_else(|| cells.iter().skip(2).rev().find(|c| !c.is_empty() && **c != "—").map(|c| c.to_string()))
        .unwrap_or_default();
    let key = Some(text(&data, "key")).filter(|k| !k.is_empty()).unwrap_or_else(|| row.key.clone());
    Setting {
        name: Some(text(&data, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| key.clone()),
        // New, §Data "Settings": `section`. Until the core sends it, the key's first part (`approval.inside` → Approval).
        section: Some(text(&data, "section")).filter(|s| !s.is_empty()).unwrap_or_else(|| section_of_key(&key)),
        key,
        kind,
        value,
        default,
        choices: edit.get("options").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
        help: one_line(&doc),
        locked: Some(text(&data, "says")).filter(|s| !s.is_empty()),
        live: !edit.get("next_start").and_then(Json::as_bool).unwrap_or(false),
        waits: edit.get("waits").and_then(Json::as_bool).unwrap_or(false),
        secret,
        whole: kind_word == "int",
        min: num("min"),
        max: num("max"),
    }
}

fn section_of_key(key: &str) -> String {
    let head = key.split('.').next().unwrap_or(key);
    let mut c = head.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The first sentence of a doc, without its code quotes: what a row says in its one line.
pub fn one_line(doc: &str) -> String {
    let plain = doc.replace('`', "");
    let end = plain.find(". ").map(|i| i + 1).unwrap_or(plain.len());
    plain[..end].trim().to_string()
}

/// The `usage` value (`front/usage.rs`): a list of entries. `{group}` opens an account (`claude · work · max`, with
/// `· limited, back in 1:40` when shut), `{label: "5h" | "7d", f, resets_ms}` is a window, `{text}` a line about it. What it
/// cannot map stays in `raw`.
pub fn from_usage_value(store: &mut Store, value: &Json) {
    store.usage.raw = value.clone();
    let entries = value.as_array().cloned().unwrap_or_default();
    let mut accounts: Vec<Account> = Vec::new();
    for e in entries {
        if let Some(group) = e.get("group").and_then(Json::as_str) {
            accounts.push(account_of_group(group, accounts.len()));
            continue;
        }
        let Some(account) = accounts.last_mut() else { continue };
        let label = e.get("label").and_then(Json::as_str);
        let resets = e.get("resets_ms").and_then(Json::as_u64);
        match (label, e.get("f").and_then(Json::as_f64)) {
            (Some("5h"), Some(f)) => {
                account.window_pct = (f * 100.0) as f32;
                account.resets_ms = resets;
                account.no_reading = false;
            }
            (Some("7d" | "week"), Some(f)) => {
                account.week_pct = (f * 100.0) as f32;
                account.week_resets_ms = resets;
                account.no_reading = false;
            }
            (Some(other), Some(f)) => account.notes.push(format!("{other} {:.0}%", f * 100.0)),
            _ => {
                if let Some(text) = e.get("text").and_then(Json::as_str) {
                    account.notes.push(text.to_string());
                }
            }
        }
    }
    store.usage.accounts = accounts;
}

/// The words a group's plan part starts with.
const PLANS: [&str; 8] = ["free", "pro", "plus", "max", "team", "business", "enterprise", "api"];

fn account_of_group(group: &str, at: usize) -> Account {
    let parts: Vec<&str> = group.split(" · ").map(str::trim).collect();
    let agent = parts.first().copied().unwrap_or(group).to_string();
    let mut account = Account { agent: agent.clone(), slot: at as u8 + 1, stop_pct: 97.0, no_reading: true, ..Account::default() };
    let mut login = String::new();
    for part in parts.iter().skip(1) {
        if let Some(back) = part.strip_prefix("limited, back in ") {
            account.notes.push(format!("limited, back in {back}"));
        } else if PLANS.contains(&part.split(' ').next().unwrap_or_default().to_lowercase().as_str()) {
            // `max`, or `max $200/mo` when the plan row has a price.
            account.plan = part.to_string();
        } else if login.is_empty() && *part != "default" {
            login = part.to_string();
        }
    }
    account.name = if login.is_empty() { agent } else { format!("{agent} · {login}") };
    account
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: &str) -> Vec<Row> {
        serde_json::from_str(json).expect("rows read")
    }

    /// Rows as `j4n serve` sends them for `view:settings` and `view:settings-features` (texts shortened).
    #[test]
    fn live_setting_rows_map_to_controls() {
        let mut store = Store::default();
        store.wire.settings.rows = rows(
            r#"[
            {"key":"approval.inside","cells":[{"text":"approval.inside"},{"text":"auto"},{"text":"`auto` (the default): on while `lanes` is `orchestrate`. On: more."}],
             "detail":[{"text":"…","tone":"dim"},{"text":"default auto","tone":"dim"}],
             "data":{"edit":{"kind":"enum","next_start":false,"options":["auto","on","off"],"start":"auto","value":"auto","waits":false}}},
            {"key":"tabs.all","cells":[{"text":"tabs.all"},{"text":"off"},{"text":"—"},{"text":"Show every tab and page. More."}],
             "detail":[{"text":"default off · the whole text: Settings › All"}],
             "data":{"edit":{"kind":"bool","next_start":false,"value":false,"waits":false}}},
            {"key":"cool.max","cells":[{"text":"cool.max"},{"text":"6h00m"},{"text":"The longest a task is let wait out a limit."}],
             "data":{"edit":{"kind":"dur","next_start":true,"value":21600000,"waits":true}}},
            {"key":"compact.max","cells":[{"text":"compact.max"},{"text":"3"},{"text":"How many times."}],
             "data":{"edit":{"kind":"int","min":0.0,"max":20.0,"next_start":false,"value":3.0,"waits":false}}}
        ]"#,
        );
        from_settings_rows(&mut store);
        let r = &store.settings.rows;
        assert_eq!((r[0].kind, r[0].choices.len(), r[0].default.as_str()), (SettingKind::Choice, 3, Some("auto")));
        assert_eq!(r[0].help, "auto (the default): on while lanes is orchestrate.");
        assert_eq!(r[0].section, "Approval");
        assert!(r[0].keyed_name() && r[0].live);
        assert_eq!((r[1].kind, r[1].on(), r[1].help.as_str(), r[1].default.as_str()), (SettingKind::Bool, false, "Show every tab and page.", Some("off")));
        assert_eq!((r[2].kind, r[2].words(), r[2].live, r[2].waits), (SettingKind::Duration, "6h".to_string(), false, true));
        // As `j4n serve` takes them: an int as an integer, a time in its words.
        assert_eq!((r[3].words(), r[3].parse("25"), r[3].parse("4")), ("3".to_string(), Err("at most 20".to_string()), Ok(Json::from(4))));
        assert_eq!(r[3].parse("2.5"), Err("a whole number".to_string()));
        assert_eq!((r[2].parse("90m"), r[2].parse("5400000").is_err()), (Ok(Json::from("90m")), true));
        // A time set in a fixture keeps its words until the core sends it back.
        let mut typed = r[2].clone();
        typed.value = Json::from("90m");
        assert_eq!(typed.words(), "90m");
    }

    #[test]
    fn live_usage_value_maps_to_cards() {
        let mut store = Store::default();
        let value: Json = serde_json::from_str(
            r#"[
            {"group":"claude · work · max"},
            {"label":"5h","f":0.42,"tone":"","note":"resets in 1:40","resets_ms":2000,"left":"1:40"},
            {"label":"7d","f":0.18,"resets_ms":9000},
            {"text":"today $0.12 · this week $1.40"},
            {"group":"codex"},
            {"text":"no reading yet · the next task through it shows its windows","tone":"dim"}
        ]"#,
        )
        .unwrap();
        from_usage_value(&mut store, &value);
        let a = &store.usage.accounts;
        assert_eq!((a[0].name.as_str(), a[0].plan.as_str(), a[0].window_pct.round(), a[0].week_pct.round()), ("claude · work", "max", 42.0, 18.0));
        assert_eq!((a[0].resets_words(1000), a[0].no_reading, a[0].notes.len()), ("1s".to_string(), false, 1));
        assert_eq!((a[1].name.as_str(), a[1].no_reading, a[1].slot), ("codex", true, 2));
    }

    #[test]
    fn pace_reads_the_whole_window() {
        let a = Account {
            window_pct: 40.0,
            stop_pct: 97.0,
            series: vec![Point { at_ms: 0, pct: 0.0 }, Point { at_ms: 3_600_000, pct: 30.0 }, Point { at_ms: 7_200_000, pct: 40.0 }],
            ..Account::default()
        };
        assert_eq!(a.pace_per_h(), Some(20.0));
        assert_eq!(a.stop_in_ms(0).map(|ms| ms / 60_000), Some(171));
    }
}
