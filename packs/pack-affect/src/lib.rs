//! The **affect** pack: measured feeling as kept, revisable facts about a person. The tagger reads a
//! mood off each turn (`tag.observation`); this pack turns those readings into a rating of a claim
//! (the mean reading of its evidence turns), a record of which way of coping helped, and one composite
//! state per person and window, each with its evidence. It decides no behaviour: it sets no agent's
//! mode and changes no stored confidence, access or Grant (`// CHOICE[AFFECT-2]`).
//!
//! Every name the pack declares is a constant here; the declaration is in `declaration.rs`, the forms
//! in `forms.rs`, the pure sums in `sums.rs`, the verbs in `body/`.

mod body;
mod declaration;
pub mod forms;
pub mod sums;
pub mod tagging_forms;

#[cfg(test)]
mod tests;

pub use body::AffectBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("affect");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A reading given by hand on a turn or a message: a plain table of its own, read by the readers of the turn.
    pub const VAD: Name = Name::new("affect.vad");
    /// A claim's rating, one row per generation: a plain table of its own, read by the readers of every source.
    pub const CLAIM_VAD: Name = Name::new("affect.claim_vad");
    /// A claim worked through, one row per generation: a plain table of its own, read by the claim's readers.
    pub const PROCESSED: Name = Name::new("affect.processed");
    /// A way of coping and what it did: a claim in Memory's claim table, about a person.
    pub const COPING: Name = Name::new("affect.coping");
    /// The composite state of a person over one window: a claim in Memory's claim table, about a person.
    pub const STATE: Name = Name::new("affect.state");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the live ratings of the claims asked for, each with its age. Writes nothing.
    pub const READ: Name = Name::new("affect.read");
    /// Read: the ways of coping that helped in the nearest state; below the cold-start count also the general ways.
    pub const COPING_LOOKUP: Name = Name::new("affect.coping.lookup");
    /// Read: a person's state, for whoever may read every row it was made from.
    pub const STATE_GET: Name = Name::new("affect.state.get");
    /// Write: a reading by hand on a turn or a message, written as the caller who made it.
    pub const ANNOTATE: Name = Name::new("affect.annotate");
    /// Write: takes a reading by hand away.
    pub const ANNOTATE_REMOVE: Name = Name::new("affect.annotate.remove");
    /// The entry that hears: arms `affect.rate.pay` for a claim approved or whose evidence got a new reading.
    pub const MARK: Name = Name::new("affect.mark");
    /// The job armed for one claim: rates it from its evidence; the next rating supersedes.
    pub const RATE_PAY: Name = Name::new("affect.rate.pay");
    /// Write: marks a claim as worked through; a new mark supersedes the old one.
    pub const PROCESSED_MARK: Name = Name::new("affect.processed.mark");
    /// Write: an agent that tried a way of coping names the two turns around it.
    pub const COPING_RECORD: Name = Name::new("affect.coping.record");
    /// Write: a new outcome of the same way; the new claim supersedes the old, the count raised.
    pub const COPING_UPDATE: Name = Name::new("affect.coping.update");
    /// Write: withdraws a coping claim.
    pub const COPING_WITHDRAW: Name = Name::new("affect.coping.withdraw");
    /// The job (or a person now): one state for each person with readings in the window.
    pub const STATE_DERIVE: Name = Name::new("affect.state.derive");
}

/// Its Setting keys. Every one is NORMAL (the brief's ruling (a)).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The length of a state's window, in days (`// CHOICE[AFFECT-4]`: 7).
    pub const STATE_WINDOW: Name = Name::new("affect.state.window");
    /// How the three parts of a state are joined: a map of weights in thousandths.
    pub const STATE_WEIGHTS: Name = Name::new("affect.state.weights");
    /// Below this count of outcomes the lookup also offers the general ways.
    pub const COPING_COLD_START: Name = Name::new("affect.coping.cold_start");
    /// The confidence a general way is offered with, in thousandths.
    pub const COPING_PRIOR_CONFIDENCE: Name = Name::new("affect.coping.prior_confidence");
    /// The cadence of `affect.state.derive`.
    pub const STATE_EVERY: Name = Name::new("affect.state.every");
}

/// The kinds of another pack it hears and the verb it reads them through (`shared/names/tagging.md`).
pub mod tagging {
    use core_pack_api::base::register::Name;
    // NAMES[tagging]: spelt again from the published names file; the crate is no dependency.
    pub const OBSERVATION: Name = Name::new("tag.observation");
    pub const READ: Name = Name::new("tag.read");
}

/// The effects its writes reach. None is guarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const VAD_ROWS: Name = Name::new("affect.vad_rows");
    pub const RATING_ROWS: Name = Name::new("affect.rating_rows");
    pub const COPING_CLAIMS: Name = Name::new("affect.coping_claims");
    pub const STATE_CLAIMS: Name = Name::new("affect.state_claims");
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("affect.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("affect.no_such_entry");
    /// A reading outside the page's scale: valence -1 to +1, arousal and dominance 0 to 1, all finite.
    pub const READING_OUT_OF_RANGE: Name = Name::new("affect.reading_out_of_range");
    /// The row named is not shown to the act (not there, or out of the caller's reach).
    pub const NO_SUCH_ROW: Name = Name::new("affect.no_such_row");
    /// The key named is not a claim's key.
    pub const NOT_A_CLAIM: Name = Name::new("affect.not_a_claim");
    /// A list in the input is longer than the ceiling in code (`forms::MAX_ASKED`).
    pub const TOO_MANY: Name = Name::new("affect.too_many");
    /// The two turns of a coping outcome carry no reading each.
    pub const NO_READING: Name = Name::new("affect.no_reading");
    /// A reading is on a turn or a message; the row named is another kind.
    pub const NOT_A_TURN: Name = Name::new("affect.not_a_turn");
    /// A claim's evidence (its sources) cannot be read on the core as it is (NEED[AFFECT-N2]).
    pub const EVIDENCE_UNREADABLE: Name = Name::new("affect.evidence_unreadable");
    /// The verb is declared and its body waits on the core or on another pack's names (NOTES.md says which).
    pub const NOT_BUILT: Name = Name::new("affect.not_built");

    pub const ALL: &[Name] = &[INPUT_UNREADABLE, NO_SUCH_ENTRY, READING_OUT_OF_RANGE, NO_SUCH_ROW, NOT_A_CLAIM, TOO_MANY, NO_READING, NOT_A_TURN, EVIDENCE_UNREADABLE, NOT_BUILT];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AffectBody {
    AffectBody::new()
}
