//! The **saved-query** pack: a standing question over entities ("which people match this"), asked once and kept
//! true as the evidence changes. It keeps the question (an Entity of Memory's), the verdict worked out for each
//! entity so that the same evidence is not judged twice, and the change ("entered", "left") it reports when the
//! answer turns. `crm` hears the change and writes its own membership (`// CHOICE[SQ-1]`).
//!
//! Every name the pack declares is a constant here; `declaration.rs` is the data, `body/` the code.

mod body;
mod declaration;
pub mod evidence;
pub mod filter;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::SavedQueryBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("savedquery");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A standing question: an Entity of Memory's, its definition in the entity's fields.
    pub const QUERY: Name = Name::new("savedquery.query");
    /// A kept verdict for one entity under one query: a row of a table of the pack's own, read by the readers of
    /// its sources (the query, the entity and its evidence rows), erased with any, kept on the machine that worked it out.
    pub const VERDICT: Name = Name::new("savedquery.verdict");
    /// A change of membership: "entered" or "left", once for each epoch. It travels; `crm` hears it.
    pub const CHANGE: Name = Name::new("savedquery.change");
    /// The highest epoch a pair (query, entity) ever took: ids and a number, read and erased with the query and
    /// the entity. It stays past an erase of a claim, so a re-entry takes a new epoch and a new id.
    pub const EPOCH: Name = Name::new("savedquery.epoch");
    /// A watch: who watches which row.
    pub const WATCH: Name = Name::new("savedquery.watch");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const READ: Name = Name::new("savedquery.read");
    pub const VERDICTS: Name = Name::new("savedquery.verdicts");
    pub const CHANGES: Name = Name::new("savedquery.changes");
    pub const HEALTH: Name = Name::new("savedquery.health");
    pub const PUT: Name = Name::new("savedquery.put");
    pub const PAUSE: Name = Name::new("savedquery.pause");
    pub const RESUME: Name = Name::new("savedquery.resume");
    pub const ARCHIVE: Name = Name::new("savedquery.archive");
    pub const EVALUATE: Name = Name::new("savedquery.evaluate");
    /// The job's verb: evaluate a page of what is in the query's place, write the changes, arm the next firing.
    pub const SWEEP: Name = Name::new("savedquery.sweep");
    pub const WATCH_SET: Name = Name::new("savedquery.watch.set");
    pub const WATCH_CLEAR: Name = Name::new("savedquery.watch.clear");
    pub const WATCH_LIST: Name = Name::new("savedquery.watch.list");
}

/// Its Setting keys. Every one NORMAL (the brief's ruling (a): no key is risky).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The sweep's cadence in seconds (old: the host worker's loop of 60 s).
    pub const SWEEP_EVERY_SECS: Name = Name::new("savedquery.sweep.every_secs");
    /// Entities of one page; a full page arms the next firing at once and keeps its cursor.
    pub const SWEEP_PAGE_ROWS: Name = Name::new("savedquery.sweep.page_rows");
    /// The length of a verdict's "why"; a longer text is cut, not refused.
    pub const WHY_MAX_BYTES: Name = Name::new("savedquery.verdict.why_max_bytes");
    /// The longest predicate, field name, edge kind or operand of a filter that a put takes (old `MAX_TEXT_BYTES`).
    pub const FILTER_TEXT_MAX_BYTES: Name = Name::new("savedquery.filter.text_max_bytes");
}

/// The effects its writes reach: the pack's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("savedquery.rows");

/// The words of the pack: refusals, receipts and purposes.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A filter names an operator that compares entities (top-K, a rank, a percentile): SQ-I2.
    pub const RANKED_OPERATOR: Name = Name::new("savedquery.ranked_operator");
    /// The query cannot be read as the caller: not there, or out of reach. One word for both.
    pub const UNREADABLE: Name = Name::new("savedquery.unreadable");
    /// The input does not read as the verb's form, or the filter's JSON does not read as the grammar.
    pub const INPUT_UNREADABLE: Name = Name::new("savedquery.input_unreadable");
    /// A put, a pause, a resume, an archive or a sweep that names another version than the query's: the caller saw
    /// an older definition.
    pub const STALE_VERSION: Name = Name::new("savedquery.stale_version");
    /// The query is not active (paused, disabled or archived): it is not evaluated.
    pub const NOT_ACTIVE: Name = Name::new("savedquery.not_active");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("savedquery.no_such_entry");

    pub const ERRORS: &[Name] = &[RANKED_OPERATOR, UNREADABLE, INPUT_UNREADABLE, STALE_VERSION, NOT_ACTIVE, NO_SUCH_ENTRY];

    /// The words a done act's receipt ends in. An evaluate, and a sweep that reported no turn: `evaluated`. A sweep
    /// that reported a "left" (with or without an "entered"): `left`; one that reported only "entered": `entered`.
    /// The counts of both are in the answer. A pause: `paused`.
    pub const EVALUATED: Name = Name::new("savedquery.evaluated");
    pub const ENTERED: Name = Name::new("savedquery.entered");
    pub const LEFT: Name = Name::new("savedquery.left");
    pub const PAUSED: Name = Name::new("savedquery.paused");
    pub const RECEIPTS: &[Name] = &[EVALUATED, ENTERED, LEFT, PAUSED];
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A verdict's evidence fingerprint: the query, its version and owner, the entity, its evidence (SQ-I3). A
    /// verdict is keyed by it, after the query and the entity.
    pub const EVIDENCE: Purpose = Purpose::new("savedquery.evidence");
    /// A change's id: the query, the entity and the epoch. A repeat of one change is one row.
    pub const CHANGE: Purpose = Purpose::new("savedquery.change");
    /// A new query's origin: the act that put it, so a repeat of the act is the same query.
    pub const QUERY: Purpose = Purpose::new("savedquery.query");
    pub const ALL: &[Purpose] = &[EVIDENCE, CHANGE, QUERY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SavedQueryBody {
    SavedQueryBody::new()
}
