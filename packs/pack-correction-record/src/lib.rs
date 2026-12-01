//! The **correction** pack (the record of corrections): one record for each piece of an agent's work that a person
//! settled (let stand untouched, changed, or rejected), and for changed work how much was changed, as two refs and
//! a few counts. The record blames nobody; other packs and the core's Check-in read it.
//!
//! Design: the pack design "correction-record" (designed, read, revised); its brief, sections 2, 3 and 6.
//!
//! What it declares:
//! - the kind [`kinds::RECORD`]: a row of a table of its own, read by whoever may read both of its versions
//!   (`ReaderRule::ReadersOfSources`), written with its sources so that an erase of either version takes it;
//! - the verbs capture, void, read, list, tally, pairs and streak ([`verbs`]);
//! - the Setting keys ([`keys`]): the weight of a moved part in the measure, and whether `pairs` leaves out what the
//!   Owner's governed read withholds (risky);
//! - its words ([`words`]), role presets and one file for models (`PACK.md`).

mod body;
mod declaration;
pub mod forms;
pub mod measure;

#[cfg(test)]
mod tests;

pub use body::CorrectionBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("correction");

/// Its kind and the table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One settled proposal: untouched, changed, rejected, or a later record that voids one.
    pub const RECORD: Name = Name::new("correction.record");
    pub const TABLE_RECORD: Name = Name::new("correction.record");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Write the one record of a settlement; the pack measures from the two refs.
    pub const CAPTURE: Name = Name::new("correction.capture");
    /// Write a later record that voids one; the first stays.
    pub const VOID: Name = Name::new("correction.void");
    pub const READ: Name = Name::new("correction.read");
    pub const LIST: Name = Name::new("correction.list");
    /// Three counts and a mean size for a subject inside one type of task.
    pub const TALLY: Name = Name::new("correction.tally");
    /// The proposed and the final bodies of changed work the caller may read.
    pub const PAIRS: Name = Name::new("correction.pairs");
    /// How many in a row stood untouched for an agent, a class of act and a place, and how sure that is.
    pub const STREAK: Name = Name::new("correction.streak");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// What a moved part counts, per mille, against an added or a removed one. Part of the measure's version.
    pub const MEASURE_MOVED: Name = Name::new("correction.measure.moved");
    /// A pair whose row or source the Owner's governed read withholds is left out of `pairs` (RISKY).
    pub const PAIRS_LEAVE_OUT_WITHHELD: Name = Name::new("correction.pairs.leave_out_withheld");
}

/// The one effect its writes reach: the rows of records change. Unguarded.
pub const EFFECT_RECORD_ROWS: Name = Name::new("correction.record_rows");

/// The words its receipts carry.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    pub const UNTOUCHED: Name = Name::new("correction.untouched");
    pub const CHANGED: Name = Name::new("correction.changed");
    pub const REJECTED: Name = Name::new("correction.rejected");
    pub const VOIDED: Name = Name::new("correction.voided");
    pub const ALL: &[Name] = &[UNTOUCHED, CHANGED, REJECTED, VOIDED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form, or carry more bytes than it (a size handed in).
    pub const INPUT_UNREADABLE: Name = Name::new("correction.input_unreadable");
    /// The refs do not fit the settlement: untouched or rejected work with a final version, changed work without one.
    pub const ENDS_DO_NOT_FIT: Name = Name::new("correction.ends_do_not_fit");
    /// An end of a changed piece of work cannot be read by this act (not shown, or no such version).
    pub const END_NOT_READABLE: Name = Name::new("correction.end_not_readable");
    /// A text, a name or a list in the input is over the bound of the form.
    pub const OVER_BOUND: Name = Name::new("correction.over_bound");
    /// No record with that id is shown at this place.
    pub const NO_SUCH_RECORD: Name = Name::new("correction.no_such_record");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("correction.no_such_entry");
    pub const ALL: &[Name] = &[INPUT_UNREADABLE, ENDS_DO_NOT_FIT, END_NOT_READABLE, OVER_BOUND, NO_SUCH_RECORD, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CorrectionBody {
    CorrectionBody::new()
}
