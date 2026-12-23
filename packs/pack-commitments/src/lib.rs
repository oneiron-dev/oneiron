//! The **commitments** pack: a promise made to someone, kept as a claim (who owes, to whom, what, by when, how
//! strong), and the evidence by which the promise, or one occurrence of it, counts as kept, released, replaced or
//! lapsed. It sends nothing: when an occurrence comes due it commits that fact as a `commitments.due` row, and
//! whoever reminds hears that row.
//!
//! Every name the pack declares is a constant here. [`declaration`] is the data the core carries it by; [`body`]
//! is the compiled body.

mod body;
mod declaration;
pub mod forms;
mod schedule;

#[cfg(test)]
mod tests;

pub use body::CommitmentsBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("commitments");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A promise: a record in Memory's record table; its text is the promise's text, its form the rest
    /// ([`crate::forms::Promise`]).
    pub const PROMISE: Name = Name::new("commitments.promise");
    /// One occurrence of a promise: a row of the pack's table, keyed under its promise, its id the fingerprint of
    /// the promise and its window.
    pub const OCCURRENCE: Name = Name::new("commitments.occurrence");
    /// One phase an occurrence passed (coming due, due, lapsed), written once: a derived record of Memory's whose
    /// source is its promise. The row other packs hear; they read it with `commitments.get_due`.
    pub const DUE: Name = Name::new("commitments.due");
    /// This occurrence was kept, or this promise was released, and the row it rests on: a record of Memory's.
    pub const EVIDENCE: Name = Name::new("commitments.evidence");
    /// The moves of a promise after its birth (opened, replaced, the task that works for it): ids and a state.
    pub const STATE: Name = Name::new("commitments.state");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const MAKE: Name = Name::new("commitments.make");
    pub const OPEN: Name = Name::new("commitments.open");
    pub const REPLACE: Name = Name::new("commitments.replace");
    pub const KEEP: Name = Name::new("commitments.keep");
    pub const RELEASE: Name = Name::new("commitments.release");
    pub const LINK: Name = Name::new("commitments.link");
    pub const GET: Name = Name::new("commitments.get");
    pub const OCCURRENCES: Name = Name::new("commitments.occurrences");
    pub const LEDGER: Name = Name::new("commitments.ledger");
    /// The read of one `commitments.due` record, for a pack that heard its key.
    pub const GET_DUE: Name = Name::new("commitments.get_due");
}

/// Its jobs, each also a write verb of the same name that only the core calls.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed for a promise with a schedule: makes its next occurrence and arms that occurrence's phases.
    pub const PROJECT: Name = Name::new("commitments.project");
    /// Armed for an occurrence: writes the phase that came due and arms the next.
    pub const PHASE: Name = Name::new("commitments.phase");
    /// The entry that hears `tasks.result` and `tasks.fact`.
    pub const HEARD: Name = Name::new("commitments.heard");
}

/// What the pack hears and calls of the pack `tasks` (its published names, `tasks` NAMES at 6ab3d39e).
pub mod tasks {
    use core_pack_api::base::register::Name;
    /// A row of the result of a task (`tasks.result`, a plain table of the same name).
    pub const RESULT: Name = Name::new("tasks.result");
    /// A row of a fact of a task (`tasks.fact`): a redo, a fork and a cancel are facts.
    pub const FACT: Name = Name::new("tasks.fact");
    /// The read of one task (`tasks.get`, input `TaskRef`, output `TaskSeen`).
    pub const GET: Name = Name::new("tasks.get");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Seconds before an occurrence's due time at which "coming due" is committed.
    pub const LEAD: Name = Name::new("commitments.lead");
    /// The most bytes a promise's text may have; not set, any number (as the two below).
    pub const TEXT_MAX: Name = Name::new("commitments.text_max");
    /// The most bytes a payload reference or a birth reference may have.
    pub const REFERENCE_MAX: Name = Name::new("commitments.reference_max");
    /// The most bytes a calendar rule (and its time zone) may have.
    pub const SCHEDULE_TEXT_MAX: Name = Name::new("commitments.schedule_text_max");
    /// How many slots of a "count in a period" one run of `commitments.project` makes.
    pub const SLOTS_PER_PASS: Name = Name::new("commitments.project.slots_per_pass");
}

/// The field of a record by which its writer releases one promise owed to them: its value is the promise's id,
/// as `Id::to_hex` writes it. A row without it is about something else and releases nothing.
pub const FIELD_RELEASES: &str = "commitments.releases";

/// The one effect its writes reach: the rows of promises change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("commitments.rows");

/// The words its receipts say.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const MADE: Name = Name::new("commitments.made");
    pub const OPENED: Name = Name::new("commitments.opened");
    pub const KEPT: Name = Name::new("commitments.kept");
    pub const RELEASED: Name = Name::new("commitments.released");
    pub const REPLACED: Name = Name::new("commitments.replaced");
    pub const LAPSED: Name = Name::new("commitments.lapsed");
    pub const ALL: &[Name] = &[MADE, OPENED, KEPT, RELEASED, REPLACED, LAPSED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A keep with no reference the vault holds (or with a row of this pack's own kinds, or by an agent), or a
    /// release, or a replacement that changes who owes, to whom or how strongly, that does not rest on the word of
    /// the one the promise is owed to.
    pub const NO_EVIDENCE: Name = Name::new("commitments.no_evidence");
    /// A text longer than `commitments.text_max`.
    pub const TEXT_TOO_LONG: Name = Name::new("commitments.text_too_long");
    /// A reference longer than `commitments.reference_max`, or a calendar rule longer than
    /// `commitments.schedule_text_max`.
    pub const REFERENCE_TOO_LONG: Name = Name::new("commitments.reference_too_long");
    /// The input does not read as the verb's form (an unknown, doubled, missing or wrongly typed field; an empty
    /// text; a schedule that cannot hold).
    pub const INPUT_UNREADABLE: Name = Name::new("commitments.input_unreadable");
    /// No promise (or occurrence, or due record) with that id at the call's place.
    pub const NO_SUCH_PROMISE: Name = Name::new("commitments.no_such_promise");
    /// The promise's state does not allow this move (a closed promise is not opened, kept or replaced again; a
    /// replacement is made open by a person or the agent who owes it; a promise not yet open is released by its
    /// maker, the one it would be owed to or, a proposal, a person).
    pub const NOT_OPEN: Name = Name::new("commitments.not_open");
    /// A calendar rule: the core has no one place for dates that expands one.
    pub const CALENDAR_RULE_NOT_BUILT: Name = Name::new("commitments.calendar_rule_not_built");
    /// The task a link or a make names is no task the caller is shown (`tasks.get` does not answer it).
    pub const NOT_A_TASK: Name = Name::new("commitments.not_a_task");
    /// A link, or a make that names a task, by a caller who is neither the one who owes the promise nor the one it
    /// is owed to: the task whose result keeps a promise is named by one of the two.
    pub const NOT_A_PARTY: Name = Name::new("commitments.not_a_party");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("commitments.no_such_entry");

    pub const ALL: &[Name] =
        &[NO_EVIDENCE, TEXT_TOO_LONG, REFERENCE_TOO_LONG, INPUT_UNREADABLE, NO_SUCH_PROMISE, NOT_OPEN, CALENDAR_RULE_NOT_BUILT, NOT_A_TASK, NOT_A_PARTY, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CommitmentsBody {
    CommitmentsBody::new()
}
