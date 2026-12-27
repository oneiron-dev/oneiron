//! Notion 13: **Line** (step 2, seam 1 and 5.1 row 13; step 3, 1.11). New in step 2.
//!
//! The one decision it hides: how an amount that may leave is held before an effect, settled
//! after it, and counted. A line is who pays, in which unit, at which place. A hold is an amount
//! kept back on a line for one act or one try. The issuer is the one machine that writes the
//! holds of a line.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`LineId`],
//! [`HoldId`], [`HoldState`], [`HoldSummary`].
//!
//! What this crate gives:
//! - the rows ([`LineRow`], [`CountRow`] per generation, [`HoldRow`], [`WorkRow`]) and the reads
//!   [`read_line`], [`read_hold`], [`read_line_count`];
//! - step 3's table 1.11 as [`HOLD_LIFE`] and [`ISSUER_LIFE`], with [`INVARIANTS`] LN-1 to LN-8;
//! - the moves, each answering with a `Batch`: [`open_line`], [`hold`], [`settle`],
//!   [`settle_late`], [`give_back`], [`write_off`], [`record_charge`], [`move_issuer`]; and
//!   [`on_unknown_outcome`], which writes nothing;
//! - the cap as a Setting, one value per line, that nobody has switched on by default ([`cap_key`], [`cap_place`],
//!   [`cap_in_force`]),
//!   the Grant's maximum as a value ([`GrantMaximum`]), and [`needs_hold`];
//! - the line of a place in a unit, for an act that names no line ([`line_of_place`]);
//! - the caller and the payer judged as values ([`Caller`]: the payers' permission apart from the
//!   maxima, which only tighten; [`judge_payer`], [`hold_as`], [`PayerRequest`]);
//! - the issuer check from values handed in ([`issuer_is`], [`check_issuer`]) and the request
//!   to the issuer as data ([`IssuerRequest`]);
//! - a line's one book while its writer is switched, and the evidence a switch brings in ([`BOOK_LIFE`],
//!   [`import_exposure`], [`import_hold`], [`land`]).
//!
//! Presets for lines, warnings, views of what is left and bills are a pack's (step 2, 3.1), and
//! nothing of them is here.
// CHOICE[C22]: the count of money is core, a notion of its own; the notions are 19.
// CHOICE[C95]: "line" is used for every amount that may leave, not only seconds of compute.
// CHOICE[C68]: presets, warnings, views and bills stay with the pack "budget presets and billing".

use core_base::fingerprint::Id;
use core_base::register::{Invariant, Name};
use core_rows::store::{KindDecl, OverLive, Shape};
use serde::{Deserialize, Serialize};

mod cut;
mod hold;
mod issuer;
mod line;
mod payer;
mod place;
mod rows;
#[cfg(test)]
mod tests;

pub use cut::{
    BOOK_LIFE, BookMove, BookRow, BookStage, CutRow, EventId, IMPORT_LIFE, KIND_BOOK, KIND_CUT,
    TABLE_BOOK, TABLE_CUT, begin_cut, book_key, cut_key, cut_kinds, events_of, freeze_book,
    hand_back_book, import_exposure, import_hold, land, open_book, read_book, read_event,
};
pub use hold::{
    CallerHoldAnswer, HOLD_LIFE, HoldAnswer, HoldMove, HoldRequest, HoldStage, give_back, give_back_take, hold, hold_as, on_unknown_outcome, record_charge,
    reserve_reissue, settle, settle_late, write_off,
};
pub use issuer::{
    HandOnBasis, ISSUER_LIFE, IssuerIs, IssuerMove, IssuerRequest, IssuerStage, LineSpec, ThisMachine, check_issuer,
    issuer_is, issuer_unreachable, move_issuer, open_line,
};
pub use line::{
    Cap, Charged, GrantMaximum, HoldNeed, KEY_CAP, NoHoldBecause, cap_in_force, cap_key, cap_place, needs_hold,
};
pub use payer::{Caller, PayerPermission, PayerRequest, PayerVerdict, judge_payer};
pub use place::line_of_place;
pub use rows::{
    CountRow, HeldFor, HoldRow, KIND_COUNT, KIND_HOLD, KIND_LINE, KIND_WORK, LineCount, LineRow, NotHappened,
    TABLE_COUNT, TABLE_HOLD, TABLE_LINE, TABLE_WORK, Unit, UnitClass, WorkRow, count_key, hold_key, hold_row_of, line_key,
    read_count, read_hold, read_hold_row, read_line, read_line_count, work_key,
};

core_base::typed_id!(
    /// The id of a line.
    pub LineId, "line.line"
);
core_base::typed_id!(
    /// The id of a hold.
    pub HoldId, "line.hold"
);

/// The states of a hold (step 3, 1.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldState {
    Held,
    Spent,
    GivenBack,
}

/// What another notion may know of a hold, as a value: Run names the hold a claim carries;
/// Check-in asks who pays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldSummary {
    pub hold: HoldId,
    pub line: LineId,
    /// The amount held, in the line's unit.
    pub amount: u64,
    pub state: HoldState,
    /// The act or the try this hold is for.
    pub held_for: Id,
    /// Who pays: the payer of the line.
    pub payer: Id,
}

/// Line's invariants (step 3, 1.11).
pub const INVARIANTS: &[Invariant] = &[
    Invariant {
        id: "LN-1",
        says: "One issuer writes the holds of one line for one generation, and every write of a line is in that machine's one write transaction.",
    },
    Invariant {
        id: "LN-2",
        says: "A hold is admitted only if held plus spent plus its amount is within the cap as it stands at that commit; held is never counted as spent and never as free.",
    },
    Invariant { id: "LN-3", says: "A hold is settled or given back at most once, and a settle never charges more than was held." },
    Invariant { id: "LN-4", says: "An effect that can make money leave does not start without its hold." },
    Invariant {
        id: "LN-5",
        says: "Unknown is never read as zero and never as given back: the hold stays until a receipt, a loss that the machine which ran the work signed, or an Owner's write-off.",
    },
    Invariant {
        id: "LN-6",
        says: "One act's id has at most one hold, and one piece of work that carries a hold has at most one hold that is held, whichever machine or try asks.",
    },
    Invariant {
        id: "LN-7",
        says: "While a line's issuer cannot be reached, nothing new starts on that line; what runs goes on and settles when the issuer is back; no election replaces the issuer.",
    },
    Invariant { id: "LN-8", says: "No pack keeps a count of money of its own." },
];

/// The words a refusal of Line can end in.
pub mod words {
    use core_base::register::Name;
    pub const NO_SUCH_LINE: Name = Name::new("line.no_such_line");
    pub const NO_SUCH_HOLD: Name = Name::new("line.no_such_hold");
    /// A row of Line cannot be read; nothing is decided from it.
    pub const ROW_UNREADABLE: Name = Name::new("line.row_unreadable");
    pub const LINE_EXISTS: Name = Name::new("line.line_exists");
    /// The amount is quoted in another unit than the line's.
    pub const UNIT_MISMATCH: Name = Name::new("line.unit_mismatch");
    pub const ZERO_AMOUNT: Name = Name::new("line.zero_amount");
    /// Held plus spent plus the amount would pass the cap (LN-2).
    pub const OVER_CAP: Name = Name::new("line.over_cap");
    /// The line is another payer's and no Grant of the caller names it: that payer is asked.
    pub const PAYER_MUST_BE_ASKED: Name = Name::new("line.payer_must_be_asked");
    /// The amount passes the maximum the caller's Grant carries on the line.
    pub const OVER_GRANT_MAXIMUM: Name = Name::new("line.over_grant_maximum");
    /// The act or try already has another hold (LN-6).
    pub const ACT_HAS_A_HOLD: Name = Name::new("line.act_has_a_hold");
    /// The piece of work already has a hold that is held (LN-6).
    pub const WORK_HAS_A_HELD_HOLD: Name = Name::new("line.work_has_a_held_hold");
    /// The hold was already settled, given back or written off (LN-3).
    pub const ALREADY_CLOSED: Name = Name::new("line.already_closed");
    pub const NOT_HELD: Name = Name::new("line.not_held");
    /// A write-off before the bound the pack sets (LN-5).
    pub const BOUND_NOT_REACHED: Name = Name::new("line.bound_not_reached");
    /// This machine is not the issuer of that generation of the line (LN-1).
    pub const NOT_THE_ISSUER: Name = Name::new("line.not_the_issuer");
    /// The issuer is not a machine of the vault (LN-7).
    pub const ISSUER_NOT_IN: Name = Name::new("line.issuer_not_in");
    /// The issuer cannot be reached: nothing new starts on the line (LN-7).
    pub const ISSUER_UNREACHABLE: Name = Name::new("line.issuer_unreachable");
    /// The issuer is still in; it is not replaced (LN-7: no election).
    pub const ISSUER_STILL_IN: Name = Name::new("line.issuer_still_in");
    pub const ISSUER_UNCHANGED: Name = Name::new("line.issuer_unchanged");
    pub const NO_ISSUER: Name = Name::new("line.no_issuer");
    /// The issuer is moved only after every hold that is out was settled.
    pub const HOLDS_OUT: Name = Name::new("line.holds_out");
    pub const COUNT_OVERFLOW: Name = Name::new("line.count_overflow");
    /// Two lines of one unit sit at one place, or at two places equally near above it: Line picks neither.
    pub const TWO_LINES_OF_PLACE: Name = Name::new("line.two_lines_of_place");
    /// The line's one book is being switched: nothing new is held on it.
    pub const BOOK_NOT_OPEN: Name = Name::new("line.book_not_open");
    /// The line's book is open: it is frozen before its issuer is moved.
    pub const BOOK_OPEN: Name = Name::new("line.book_open");
    pub const BOOK_NOT_FROZEN: Name = Name::new("line.book_not_frozen");
    /// Events of the cut have not landed, or the event is none the cut still owes.
    pub const CUT_OWED: Name = Name::new("line.cut_owed");
    /// An event that was brought in before comes again with other bytes.
    pub const EVENT_CHANGED: Name = Name::new("line.event_changed");
    /// The book stood at this epoch or a later one before.
    pub const EPOCH_SPENT: Name = Name::new("line.epoch_spent");
}

/// Every word of [`words`].
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NO_SUCH_LINE,
        NO_SUCH_HOLD,
        ROW_UNREADABLE,
        LINE_EXISTS,
        UNIT_MISMATCH,
        ZERO_AMOUNT,
        OVER_CAP,
        PAYER_MUST_BE_ASKED,
        OVER_GRANT_MAXIMUM,
        ACT_HAS_A_HOLD,
        WORK_HAS_A_HELD_HOLD,
        ALREADY_CLOSED,
        NOT_HELD,
        BOUND_NOT_REACHED,
        NOT_THE_ISSUER,
        ISSUER_NOT_IN,
        ISSUER_UNREACHABLE,
        ISSUER_STILL_IN,
        ISSUER_UNCHANGED,
        NO_ISSUER,
        HOLDS_OUT,
        COUNT_OVERFLOW,
        TWO_LINES_OF_PLACE,
        BOOK_NOT_OPEN,
        BOOK_OPEN,
        BOOK_NOT_FROZEN,
        CUT_OWED,
        EVENT_CHANGED,
        EPOCH_SPENT,
    ]
}

/// Line's kinds of row. All of them travel: other machines read the status of a line and its
/// holds from them, and decide nothing from them (step 3, 1.11; ARCH-0084 8.7). Over a live vault
/// the live rows stand: an older image's count would free room that was spent (ARCH-0083 7.2,
/// item 10: after a restore the line admits nothing until its claims are reconciled). That rule fences no
/// writer: a copy restored elsewhere holds the same rows. The kinds of a switch are [`cut_kinds`].
pub fn kinds() -> Vec<KindDecl> {
    let kind = |name, table| KindDecl { over_live: OverLive::Live, ..KindDecl::new(name, table, Shape::Table) };
    vec![
        kind(KIND_LINE, TABLE_LINE),
        kind(KIND_COUNT, TABLE_COUNT),
        kind(KIND_HOLD, TABLE_HOLD),
        kind(KIND_WORK, TABLE_WORK),
    ]
}
