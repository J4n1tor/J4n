//! The trust card (DEMO-GAME DG2b): with `approval.offer = empty`, a start in an empty folder that is not trusted asks once whether to
//! trust it. Trust widens what J4n may do, so it takes two presses: the first `trust` turns the card into its confirmation, and only the
//! second writes the mark ([`crate::gate::project::trust`]); every option that gives it `widens`, so a client of the data socket must
//! send it with `confirm`. `not now` writes nothing. The mark acts from the next start here (the settings are read with it then).

use super::{Front, Said};
use crate::change::Actor;
use crate::gate::project;
use j4n_proto::{AskView, By, Choice, Reply, Shape};
use serde_json::json;

/// The id of the question: the replies name it.
const ASK: &str = "trust:folder";

impl Front {
    /// Raise the card when it is due: `approval.offer` is `empty`, the folder is empty and not trusted. Nothing else is done.
    pub fn trust_card_open(&self) {
        let cfg = self.cfg();
        let Some(home) = cfg.home.clone() else { return };
        if self.0.live.word("approval.offer", "off") != "empty" || !matches!(project::check(&home, &cfg.root), Ok(None)) || project::offered(&cfg.root).is_err() {
            return;
        }
        let mut held = self.0.trust.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() && self.write("main", "trust.asked", Actor::Core, json!({ "ask": ASK, "folder": cfg.root.display().to_string() })) {
            *held = Some(card(&cfg.root, false));
        }
    }

    /// The card, while it waits (`Down::Asks`).
    pub fn trust_asks(&self) -> Vec<AskView> {
        self.0.trust.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    /// The operator's reply: `None` when `ask` is not the card. The first `trust` asks again; the second writes the mark.
    pub(super) fn trust_reply(&self, ask: &str, reply: &Reply) -> Option<Said> {
        if ask != ASK {
            return None;
        }
        let mut held = self.0.trust.lock().unwrap_or_else(|e| e.into_inner());
        let Some(open) = held.take() else { return Some(Said::Refused("that question is not open any more".into())) };
        let word = match reply {
            Reply::Yes => "trust",
            Reply::Pick { id } => id.as_str(),
            _ => "no",
        };
        let second = open.question.starts_with("Again");
        let cfg = self.cfg();
        if word == "no" || word == "later" {
            self.write("main", "trust.answered", Actor::Operator, json!({ "ask": ASK, "answer": "not now" }));
            self.note("main", "not trusted · `j4n trust-folder` gives it later", "dim");
            return Some(Said::Nothing);
        }
        let jev = word != "trust-no-jev";
        if !second {
            *held = Some(card(&cfg.root, true).with_jev(jev));
            return Some(Said::Nothing);
        }
        drop(held);
        let Some(home) = cfg.home.clone() else { return Some(Said::Refused("no J4n home here to keep the mark in".into())) };
        let now = self.0.log.clock().now_ms();
        match project::trust(&home, &cfg.root, open.jev_kept(), now) {
            Ok(_) => {
                self.write("main", "trust.answered", Actor::Operator, json!({ "ask": ASK, "answer": "trusted", "jev": open.jev_kept() }));
                self.note("main", "trusted · boxed: from the next start here, every task runs sealed and the Gate says yes inside", "dim");
                Some(Said::Nothing)
            }
            Err(why) => Some(Said::Refused(format!("not trusted: {why}"))),
        }
    }
}

/// The card, first or second press. The second keeps which of the two `trust` options was taken in its `effect`.
fn card(root: &std::path::Path, again: bool) -> AskView {
    let opt = |id: &str, label: &str, widens: bool| Choice { id: id.into(), label: label.into(), widens, by: By::Core, recommended: false, ..Choice::default() };
    AskView {
        ask: ASK.into(),
        asker: "j4n".into(),
        question: if again { format!("Again, to trust {}?", root.display()) } else { format!("Trust {}?", root.display()) },
        shape: Shape::Approval,
        options: vec![opt("trust", "trust", true), opt("trust-no-jev", "trust, without Jev's line", true), opt("no", "not now", false)],
        effect: format!("{} {}", project::card_words(root), project::JEV_LINE),
        why: if again { "Trust widens what J4n may do, so it is asked twice. It acts from the next start here.".into() } else { "One question for this folder; `j4n untrust-folder` takes it back.".into() },
        ..AskView::default()
    }
}

/// Which `trust` the first press took, carried on the second card.
trait JevKept {
    fn with_jev(self, jev: bool) -> Self;
    fn jev_kept(&self) -> bool;
}

impl JevKept for AskView {
    fn with_jev(mut self, jev: bool) -> AskView {
        if !jev {
            self.options.retain(|o| o.id != "trust");
            self.effect = project::card_words(std::path::Path::new(self.question.trim_start_matches("Again, to trust ").trim_end_matches('?')));
        } else {
            self.options.retain(|o| o.id != "trust-no-jev");
        }
        self
    }

    fn jev_kept(&self) -> bool {
        self.options.iter().any(|o| o.id == "trust")
    }
}
