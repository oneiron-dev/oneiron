//! The **extract** pack: reads someone's own words (a turn, a note) and answers with candidates (subject,
//! predicate, value, confidence), each bound by code to its passage and an exact quote found once. It writes no
//! claim about the vault's content and changes no belief: that is `memory-consolidation`'s. It keeps the work list
//! of what is owed a reading (`extract.owed`) and the questions a landed claim would answer (`extract.hint`).
//! Design: the pack map, "Pack claim-extraction". Every name it declares is a constant here; `declaration.rs`
//! assembles them, `forms.rs` holds the forms, `body/` the verbs; the other modules are the pure rules ported
//! from the old engine (`PORTED.md`).

pub(crate) mod body;
pub mod call_labels;
mod declaration;
pub mod declared_people;
pub mod forms;
pub mod hint_text;
pub mod quote_binding;
pub mod model_forms;
pub mod reply_wire;
pub mod resolve_forms;
pub mod screen_score;
pub mod sieve_rules;
pub mod tag_forms;
mod note_policy;
mod sieve_words;
mod talk;
pub mod turn_projection;

#[cfg(test)]
mod tests;

pub use body::ExtractBody;
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("extract");

/// Its kinds of row.
pub use forms_claim_extraction::kinds;

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Candidates from rows of source content: from saved tags with no model (`answer_not_kept`).
    pub const CANDIDATES: Name = Name::new("extract.candidates");
    /// The cheap score of one text alone.
    pub const SCREEN: Name = Name::new("extract.screen");
    /// The reading of one temporal phrase against a reference, by the workspace's one reader
    /// (`core_pack_api::temporal`).
    pub const PHRASE_READ: Name = Name::new("extract.phrase.read");
    /// The work list, best first.
    pub const OWED_PAGE: Name = Name::new("extract.owed.page");
    /// Marks spans as read at a version.
    pub const OWED_DONE: Name = Name::new("extract.owed.done");
    /// Takes the read mark back: the span is owed again.
    pub const OWED_REOPEN: Name = Name::new("extract.owed.reopen");
    /// Puts a landed claim's hints (a hint put twice is one row).
    pub const HINT_PUT: Name = Name::new("extract.hint.put");
    /// Deletes ONE hint row of a claim, named by its key.
    pub const HINT_DROP: Name = Name::new("extract.hint.drop");
    /// The entry that hears source content land: scores it and writes `extract.owed` (no model).
    pub const SWEEP: Name = Name::new("extract.sweep");
    /// The core runs these entries under the pack's Grant after settlement.
    pub const SETTLE_HINTS_WORK: Name = Name::new("extract.settle.hints");
    pub const SETTLE_READ_WORK: Name = Name::new("extract.settle.read");
}

/// After settlement the hooks enqueue keys only, never a claim's or a passage's words.
pub mod hooks {
    use core_pack_api::base::register::Name;
    /// After `consolidate.settle`: put hints for newly landed claims.
    /// // NAMES[memory-consolidation]
    pub const HINTS_AFTER_SETTLE: Name = Name::new("extract.hints_after_settle");
    /// After `consolidate.settle`: mark settled spans with no held candidate as read.
    /// // NAMES[memory-consolidation]
    pub const READ_AFTER_SETTLE: Name = Name::new("extract.read_after_settle");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The screen's floor, per mille: a span scored under it is skipped and stays listed. Default 0.
    pub const SCREEN_FLOOR: Name = Name::new("extract.screen.floor");
    /// How many questions (hints) a reading by a model asks for; every one returned is kept.
    pub const HINTS_ASK: Name = Name::new("extract.hints.ask");
    /// The screen's five weights, per mille, by axis.
    pub const SCREEN_WEIGHTS: Name = Name::new("extract.screen.w");
    /// Whose words may warrant a candidate (RISKY).
    pub const SPEAKERS: Name = Name::new("extract.speakers");
    // CHOICE[R1-KEYS]: the sieve's byte bounds (old `dreamer_wake/sieve/rules.rs`), NORMAL keys with today's values;
    // the window (4608) is their sum, not a key of its own.
    /// Where a segment of a longer text may end at the latest (4096).
    pub const SIEVE_SEGMENT_BYTES: Name = Name::new("extract.screen.segment_bytes");
    /// How far past it a segment's rules read (512).
    pub const SIEVE_SEGMENT_REACH: Name = Name::new("extract.screen.segment_reach");
    /// The longest inline code span (256).
    pub const SIEVE_INLINE_CODE_BYTES: Name = Name::new("extract.screen.inline_code_bytes");
    /// The longest temporal phrase (256).
    pub const SIEVE_PHRASE_BYTES: Name = Name::new("extract.screen.phrase_bytes");
    /// The longest name (256).
    pub const SIEVE_NAME_BYTES: Name = Name::new("extract.screen.name_bytes");
}

/// The effects its writes reach. Unguarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// The owed list's rows: the owed rows, the ties of messages to their turns and the recheck's cursor.
    pub const OWED_ROWS: Name = Name::new("extract.owed_rows");
    pub const HINT_ROWS: Name = Name::new("extract.hint_rows");
}

/// The verbs and kinds of other packs and of the core it names.
pub mod theirs {
    use core_pack_api::base::register::Name;
    /// `tagging`'s read of a turn's saved observation (its names page; landed).
    pub const TAG_READ: Name = Name::new("tag.read");
    /// `entity-resolution`'s read of a turn's links, mention to entity (its names page; landed).
    pub const RESOLVE_READ: Name = Name::new("resolve.read");
    /// The core's turn of a conversation (need G50; `talk` is its keeper and declares none of the four kinds).
    pub const TURN: Name = core_pack_api::rows::conversation::TABLE_TURN;
    /// The core's later message of a turn, keyed under its turn.
    pub const MESSAGE: Name = core_pack_api::rows::conversation::TABLE_MESSAGE;
    /// The core's record of one part of an imported message, whose text is that part's whole words: the keeper writes
    /// it, and `body/imported.rs` finds it by its key.
    pub const CONVERSATION_PART: Name = Name::new("memory.conversation.part");
    /// `notes`'s note: an Entity of Memory's with a text document. A Record of this kind is the older shape, still read.
    pub const NOTES_NOTE: Name = Name::new("notes.note");
    /// A writer-only note is never a general text document.
    pub const NOTES_PRIVATE_NOTE: Name = Name::new("notes.private_note");
    /// The seal that hangs on a note, keyed by the note's stored id then `/seal`: a kind of `after_seal` is read from it on.
    pub const NOTES_SEAL: Name = Name::new("notes.seal");
    /// A registered kind of note, with its defaults.
    pub const NOTES_KIND: Name = Name::new("notes.kind");
    /// The Setting that stands over a kind's default of extraction, at the kind's row or the vault.
    pub const NOTES_KIND_EXTRACTION: Name = Name::new("notes.kind.extraction");
    /// The core's reads of a Setting, both under the power `memory.read`: the one in force at the act's place, and the
    /// one at a row.
    pub const SETTING_READ: Name = Name::new("setting.read");
    pub const SETTING_READ_AT_ROW: Name = Name::new("setting.read_at_row");
    /// The core's refusal of a key no installed pack declares.
    pub const SETTING_UNKNOWN_KEY: Name = Name::new("setting.unknown_key");
    /// The verb `pack-memory-consolidation` ships to settle candidates. // NAMES[memory-consolidation]
    pub const CONSOLIDATE_SETTLE: Name = Name::new("consolidate.settle");
    /// `model-routing`'s generation whose answer is kept nowhere (landed; its names page and `src/lib.rs`).
    pub const MODEL_GENERATE: Name = Name::new("model.generate.unkept");
    /// The serving pack's read of the offers a bind can be served by: asked before a row's private or unstamped words
    /// are handed to a model, which happens only when every such offer runs on this machine (G109, good defaults B11).
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    /// The verbs the serving pack calls inside `model.generate.unkept`: every holder on the way of a nested call holds
    /// them (as `tagging`'s names page says for its own call).
    pub const MODEL_INSIDE_GENERATE: [Name; 2] = [Name::new("model.bind"), Name::new("model.attempt.free.unkept")];
    /// The core's read of Memory.
    pub const MEMORY_READ: Name = Name::new("memory.read");
    /// The core's delete of a row of Memory's: how `extract.hint.drop` takes a hint record away.
    pub const MEMORY_DELETE: Name = Name::new("memory.delete");
}

/// The words its receipts and refusals end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A reading answered candidates.
    pub const READ: Name = Name::new("extract.read");
    /// The sweep scored spans.
    pub const SCORED: Name = Name::new("extract.scored");
    /// `extract.hint.drop` deleted the hint it named.
    pub const HINT_DROPPED: Name = Name::new("extract.hint_dropped");
    /// A quote is not found in its passage.
    pub const QUOTE_NOT_FOUND: Name = Name::new("extract.quote_not_found");
    /// A quote is found more than once in its passage.
    pub const QUOTE_TWICE: Name = Name::new("extract.quote_twice");
    /// The source row is not at the version asked.
    pub const SOURCE_MOVED: Name = Name::new("extract.source_moved");
    /// A row the pack does not read, or a hint's claim that is not a claim shown to the caller.
    pub const NOT_ELIGIBLE: Name = Name::new("extract.not_eligible");
    /// The arguments do not read exactly as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("extract.input_unreadable");
    /// A ceiling in code was met (named in the sentence).
    pub const OVER_CEILING: Name = Name::new("extract.over_ceiling");
    /// A temporal phrase's reference is out of range (the moment, the zone, the first day of the week), or the phrase
    /// read against it lies wholly before 1970.
    pub const REFERENCE_OUT_OF_RANGE: Name = Name::new("extract.reference_out_of_range");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("extract.no_such_entry");

    pub const RECEIPTS: &[Name] = &[READ, SCORED, HINT_DROPPED];
    pub const ERRORS: &[Name] =
        &[QUOTE_NOT_FOUND, QUOTE_TWICE, SOURCE_MOVED, NOT_ELIGIBLE, INPUT_UNREADABLE, OVER_CEILING, REFERENCE_OUT_OF_RANGE, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ExtractBody {
    ExtractBody::new()
}
