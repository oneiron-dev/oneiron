//! The **summary** pack: the summary of a span a caller names (a session, a branch, an arc of sessions, a period,
//! a set of notes), kept tied to the exact records it was written from.
//!
//! A caller names the span and a purpose and passes no text. The pack's code picks the records, reads them through
//! the requester's view, asks a model for the words, and lands the summary only if every record is still at the
//! version it read. Design: the pack map, "Pack span-summary: Summaries of a named span".
//!
//! Every name the pack declares is a constant here; `declaration.rs` assembles them, `forms.rs` holds the forms,
//! `body/` the verbs, `compose.rs` the pure rules of the composing (labels, citations, the text ceiling).

mod body;
pub mod compose;
mod declaration;
pub mod forms;
pub mod model_forms;

#[cfg(test)]
mod tests;

pub use body::SummaryBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("summary");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A summary: an Entity with a text document in Memory's entity table. Its fields hold the span as declared
    /// (by fingerprint), the purpose, the keep line and the state of its last request; its document the text;
    /// its lineage every cover.
    pub const SPAN: Name = Name::new("summary.span");
    /// The covers a landed summary was written from, each with the version read: ids and versions only, keyed
    /// `<summary id>/covers`, read by the readers of its sources, erased with the summary and with any cover.
    pub const COVER_LIST: Name = Name::new("summary.cover_list");
    /// A composing's text that waits beside a person's edit (ruling SUM-4): one Entity for each summary, with a text
    /// document written from the covers and erased with any of them; the newest composing replaces the last.
    pub const PROPOSAL: Name = Name::new("summary.proposal");
    /// The forks a vault keeps of the writer's instruction (`WRITER.md`): a text document with a tree beside it, written
    /// by the pack `documents`.
    pub const TEXT: Name = Name::new("summary.text");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Asks for the summary of a span: answers the standing one when nothing changed, else composes it (nested,
    /// CHOICE[SUM-G1]; owed work `summary.compose` once need SUM-TRY-HOLD is met).
    pub const REQUEST: Name = Name::new("summary.request");
    /// The core's archive of the summary; the sources are untouched.
    pub const WITHDRAW: Name = Name::new("summary.withdraw");
    /// Sets the keep line the next composing reads first.
    pub const KEEP: Name = Name::new("summary.keep");
    /// A person's edit of the summary's text: a version stamped as that person.
    pub const EDIT: Name = Name::new("summary.edit");
    /// The summary as the reader's view gives it.
    pub const READ: Name = Name::new("summary.read");
    /// The state of the last request of a summary: none, or landed (queued and failed come with owed work).
    pub const STATUS: Name = Name::new("summary.status");
    /// The covers the reader may read, each with the version read and whether it still stands at it.
    pub const COVERS: Name = Name::new("summary.covers");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// What is read for each kind of span (a map: span kind -> the level below).
    pub const LEVEL: Name = Name::new("summary.level");
    /// The writer's effort.
    pub const MODEL_EFFORT: Name = Name::new("summary.model.effort");
}

/// The one effect its writes reach: the summary's rows change. Unguarded.
pub const EFFECT_SPAN_ROWS: Name = Name::new("summary.span_rows");

/// The verbs of other packs and of the core it calls.
pub mod calls {
    use core_pack_api::base::register::Name;
    // NAMES[talk]: `talk` has no names file; the verb is the one its brief's section 2 gives.
    pub const TALK_READ_THREAD: Name = Name::new("talk.read.thread");
    // NAMES[talk]: "a span between two turns" (talk's brief, section 2); here from a conversation's root to a head.
    pub const TALK_READ_SPAN: Name = Name::new("talk.read.span");
    // NAMES[notes]: `notes` has no names file; its note is an Entity with a text document of this kind.
    pub const NOTES_NOTE: Name = Name::new("notes.note");
    /// `model-routing`'s verb (its names file, part 2), the twin whose answer the Gate keeps nowhere: the writer's
    /// words would otherwise stay in the Gate's kept answer past an erase of a cover.
    pub const MODEL_GENERATE: Name = Name::new("model.generate.unkept");
    /// `model-routing`'s kind of a place's FILL TURN (its names file, section 0a), keyed by the postcard bytes of the
    /// place: a call held first that names it is asked once, and the yes covers the hub's walk below it.
    pub const MODEL_FILL: Name = Name::new("model.fill");
    /// The hub's verbs its walk of `model.generate.unkept` calls inside this pack's act (its names file, part 2):
    /// every holder on the way of a nested call holds their powers, so this pack's Grant asks them too.
    pub const MODEL_INSIDE_GENERATE: [Name; 3] = [Name::new("model.bind"), Name::new("model.attempt.free.unkept"), Name::new("model.attempt.paid.unkept")];
    /// The core's read of Memory: the power every holder on the way of a nested read holds.
    pub const MEMORY_READ: Name = Name::new("memory.read");
}

/// The words its receipts and refusals end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A summary landed.
    pub const LANDED: Name = Name::new("summary.landed");
    /// The span and its covers are unchanged: the standing summary is the answer.
    pub const UNCHANGED: Name = Name::new("summary.unchanged");
    /// No writer answered: no text is made up.
    pub const NO_WRITER: Name = Name::new("summary.no_writer");
    /// The writer's call waited for an ask and was made once; its answer is kept nowhere, so it did not reach this
    /// request when it ran again: no summary landed. (Need SUM-HELD-UNKEPT: handed to the waiting act once.)
    pub const WRITER_ANSWER_NOT_KEPT: Name = Name::new("summary.writer_answer_not_kept");
    /// The span names nothing this reader may read, or a kind of span that reads nothing yet.
    pub const SPAN_UNKNOWN: Name = Name::new("summary.span_unknown");
    /// The arguments do not read exactly as the verb's form (a request that carries text is one).
    pub const INPUT_UNREADABLE: Name = Name::new("summary.input_unreadable");
    /// A summary of the span is stored and Memory's read withholds it from this reader (withdrawn, or a source is
    /// not shown): nothing is composed over it.
    pub const WITHHELD: Name = Name::new("summary.withheld");
    /// A person's edit of the summary stands: an edit by an actor that is no human (an agent, a pack, a machine) is
    /// refused; a composing waits beside the edit as a proposal.
    pub const PERSONS_EDIT_STANDS: Name = Name::new("summary.persons_edit_stands");
    /// No summary with that id at the call's place for this reader.
    pub const NO_SUCH_SUMMARY: Name = Name::new("summary.no_such_summary");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("summary.no_such_entry");
    /// A ceiling in code was met (named in the sentence).
    pub const OVER_CEILING: Name = Name::new("summary.over_ceiling");

    pub const RECEIPTS: &[Name] = &[LANDED, UNCHANGED];
    pub const ERRORS: &[Name] = &[NO_WRITER, WRITER_ANSWER_NOT_KEPT, SPAN_UNKNOWN, INPUT_UNREADABLE, WITHHELD, PERSONS_EDIT_STANDS, NO_SUCH_SUMMARY, NO_SUCH_ENTRY, OVER_CEILING];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SummaryBody {
    SummaryBody::new()
}
