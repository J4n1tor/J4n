//! What this version took out of J4n that an operator's folder may still name: a pack, a kind only that pack declared, or an entry
//! it shipped (a setting, a connector). A row that names one loads with a note in place of a refusal, so an old folder starts as it
//! did; the note says what went, the start says it once, and the doctor lists it as `gone` until the row is deleted. An id J4n never
//! had is not here, and is refused or left out as before. An entry that only changed its name is read under the new one, with a note.

/// `(what, id, note)`: `what` is `pack`, `kind`, or the kind of an entry (`setting`, `connector`); the note says in one line what went.
pub type Row = (&'static str, &'static str, &'static str);

/// Every removed thing a layer may still name: the settings of the reads a plain line went through before it was sent.
pub const RETIRED: [Row; 11] = [
    ("setting", "weigh.on", "no line is weighed and routed by its weight: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "weigh.answer", "no line is weighed and routed by its weight: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.read", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.read_doer", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.read_model", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.wait_ms", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.strong", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.strong_doer", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.strong_model", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.strong_effort", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
    ("setting", "intake.strong_wait_ms", "the intake read is gone: the chat's doer reads a plain line itself, with J4n's tools: no line is read first"),
];

/// `(what, old, new)`: an entry this version renamed. A layer's row of the old id is read as the new one where that layer has no row of
/// the new id, and the start says so; where it has both, the row of the new id is read and the old one is ignored, in either order.
pub type Rename = (&'static str, &'static str, &'static str);

/// Every entry this version renamed: the price words belong to the tiers, which every feature that picks a model reads.
pub const RENAMED: [Rename; 1] = [("setting", "offload.prices", "tiers.prices")];

/// The note of `what` `id` when `table` says it was removed.
pub fn find<'a>(table: &'a [Row], what: &str, id: &str) -> Option<&'a str> {
    table.iter().find(|(w, i, _)| *w == what && *i == id).map(|(.., note)| *note)
}

/// A row of a layer that names a removed thing: what it names (`pack old`), where it is said, and the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub what: String,
    pub at: String,
    pub note: String,
}

impl Said {
    /// The line the start says: where, that it is ignored, and why.
    pub fn line(&self) -> String {
        format!("{}: ignored: {}", self.at, self.note)
    }
}
