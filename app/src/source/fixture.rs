//! A fixture: a [`Store`] written as JSON (`app/fixtures/*.json`). Every field has a default, so a screen's own fixture names
//! only what the screen needs.
//!
//! Times: a moment (`at_ms`, `asked_ms`, `since_ms`, `started_ms`, `ended_ms`, `touched_ms`) under 10^12 is read as that many
//! ms before the fixture is loaded, so `"asked_ms": 12000` shows as `12s` in every run and every screenshot.

use crate::model::Store;
use crate::model::shell::ConnState;
use serde_json::Value as Json;
use std::path::Path;

const MOMENTS: [&str; 9] = ["at_ms", "asked_ms", "since_ms", "started_ms", "ended_ms", "touched_ms", "changed_ms", "worked_ms", "failed_ms"];

pub fn load(path: &Path) -> Result<Store, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut json: Json = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    to_moments(&mut json, crate::now_ms());
    let mut store: Store = serde_json::from_value(json).map_err(|e| format!("{}: {e}", path.display()))?;
    store.shell.conn.state = ConnState::Fixture;
    Ok(store)
}

fn to_moments(json: &mut Json, now: u64) {
    match json {
        Json::Array(items) => items.iter_mut().for_each(|j| to_moments(j, now)),
        Json::Object(map) => {
            for (key, value) in map.iter_mut() {
                match value.as_u64() {
                    Some(ago) if MOMENTS.contains(&key.as_str()) && ago > 0 && ago < 1_000_000_000_000 => *value = Json::from(now.saturating_sub(ago)),
                    _ => to_moments(value, now),
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::approval::{CardKind, Risk};
    use crate::model::tasks::TaskGroup;
    use crate::model::{MarkKind, PlaceKind};
    use std::collections::BTreeSet;

    fn demo() -> Store {
        load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/demo.json")).expect("demo.json reads")
    }

    /// The demo fixture holds every state each screen draws, so a screen step can shoot all of them from one file.
    #[test]
    fn the_demo_fixture_covers_every_screen_and_state() {
        let s = demo();
        assert!(s.chats.list.len() >= 3, "several chats");
        let kinds: BTreeSet<_> = s.chats.list.iter().map(|c| format!("{:?}", c.place.kind)).collect();
        assert!(kinds.len() >= 3, "places of several kinds: {kinds:?}");
        assert!(s.chats.list.iter().any(|c| c.turns.is_empty()), "an empty chat");
        assert!(s.chats.list.iter().any(|c| c.held.is_some()), "a held strip");
        let split = s.chats.list.iter().flat_map(|c| &c.turns).find_map(|t| t.split.as_ref()).expect("a split turn");
        assert!(split.items.iter().any(|i| !i.depends.is_empty()), "an item that waits for others");

        let mut marks: BTreeSet<String> = BTreeSet::new();
        for m in split.items.iter().filter_map(|i| i.mark.as_ref()).chain(s.tasks.list.iter().filter_map(|t| t.mark.as_ref())) {
            marks.insert(format!("{:?}", m.kind));
        }
        for kind in [MarkKind::Proved, MarkKind::HeldProved, MarkKind::Unproven, MarkKind::Tampered, MarkKind::Stuck, MarkKind::NoPlan] {
            assert!(marks.contains(&format!("{kind:?}")), "a mark {kind:?}");
        }

        for risk in [Risk::Low, Risk::Mid, Risk::High] {
            assert!(s.asks.cards.iter().any(|c| c.risk == risk && c.kind == CardKind::Approval), "an ask of risk {risk:?}");
        }
        assert!(s.asks.cards.iter().all(|c| c.kind != CardKind::Approval || c.grant.is_some()), "every approval has a grant preview");
        assert!(s.asks.cards.iter().any(|c| c.kind == CardKind::Tamper), "a tamper card");
        assert!(s.asks.cards.iter().any(|c| c.grant.as_ref().is_some_and(|g| g.pins.iter().any(|p| !p.changed_by.is_empty()))), "a changed pin");

        for g in [TaskGroup::Running, TaskGroup::Waiting, TaskGroup::Done] {
            assert!(s.tasks.group(g).next().is_some(), "a task in {g:?}");
        }
        assert!(s.usage.accounts.len() >= 2, "usage for two accounts");
        assert!(s.usage.accounts.iter().all(|a| a.days.len() == 14 && !a.series.is_empty()), "14 days and a window series");
        assert!(s.log.events.len() >= 10, "log rows");
        assert!(s.palette.commands.len() >= 5, "Ctrl+K commands");
        assert!(s.settings.rows.iter().any(|r| r.locked.is_some()) && !s.settings.summary.is_empty(), "settings with a lock and F1's summary");
        assert!(s.connect.agents.iter().any(|a| !a.standing.is_empty()) && s.connect.agents.iter().any(|a| !a.stop_point), "connect with standing");
        assert!(s.packs.packs.iter().any(|p| p.widens) && s.packs.packs.iter().any(|p| p.experimental), "packs");
        assert!(!s.first_run.checks.is_empty() && !s.first_run.sentences.is_empty(), "first-run checks");
        assert!(s.term.blocks.iter().any(|b| b.held.is_some()) && s.term.blocks.iter().any(|b| b.exit.is_some_and(|e| e != 0)), "terminal blocks");
        assert!(!s.browser.acting.is_empty() && !s.browser.scraped.is_empty(), "a browser line");
        assert!(s.shell.places.iter().any(|p| p.kind == PlaceKind::Browser && p.account.is_some()), "a browser account place");
    }
}
