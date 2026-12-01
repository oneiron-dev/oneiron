// PORTED FROM crates/oneiron/src/gpu_line/fold.rs, crates/oneiron/src/gpu_line/store.rs, crates/oneiron-contracts/src/wallet.rs @ fc850abbb26 (REWRITE: the line, its rows; wallet.rs FIX 7766 "a grant names one wallet that funds what it backs" is LN13, LN14: a hold names one line and keeps its payer).
//! The rows of Line: the line, the count of each generation, the holds, and the one held hold of
//! a piece of work. Every row carries the line's place. All of them travel: "Any replica reads
//! status, because the rows sync" (ARCH-0084 8.7); a machine that is behind reads them and decides
//! nothing from them (step 3, 1.11).

use crate::hold::HoldStage;
use crate::{HoldId, HoldState, HoldSummary, LineId, words};
use core_base::fingerprint::Id;
use core_machine::MachineId;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::{Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TABLE_LINE: Name = Name::new("line.line");
pub const KIND_LINE: Name = Name::new("line.line");
/// The count of one generation of one line: held and spent (keyed by line, then generation).
pub const TABLE_COUNT: Name = Name::new("line.count");
pub const KIND_COUNT: Name = Name::new("line.count");
pub const TABLE_HOLD: Name = Name::new("line.hold");
pub const KIND_HOLD: Name = Name::new("line.hold");
/// The one hold that is held for a piece of work, while it is held (LN-6).
pub const TABLE_WORK: Name = Name::new("line.work");
pub const KIND_WORK: Name = Name::new("line.work");

/// What a line counts (a closed list; step 2, 3.1: "every amount that may leave").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum UnitClass {
    /// Money, in the minor unit of the currency the unit names (cents of `usd`).
    Cash,
    /// Credit bought before, spent by use (an API account's credit).
    Credit,
    /// Seconds of compute on a machine that bills them.
    ComputeSeconds,
}

/// The unit of a line: its class and a declared name (the currency, the credit's account kind,
/// the kind of compute). The core converts nothing between two names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Unit {
    pub class: UnitClass,
    pub name: Name,
}

impl Unit {
    pub fn new(class: UnitClass, name: Name) -> Unit {
        Unit { class, name }
    }
}

/// A line: who pays, in which unit, at which place, and which machine writes its holds now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRow {
    pub line: LineId,
    /// Who pays: a person or an account outside, by id (Check-in asks whoever pays, OF-531).
    pub payer: Id,
    pub unit: Unit,
    pub place: Place,
    /// The issuer of the current generation: the one machine that writes new holds (LN-1).
    pub issuer: MachineId,
    /// The current generation; it goes up by one at each hand-on of the issuer.
    pub generation: u64,
}

/// The count of one generation of one line. Its one writer is the generation's issuer.
// TRIAL[line-10]: the count is kept per generation, not per line, so that each count row has one writer; the line's count is their sum.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountRow {
    pub line: LineId,
    pub generation: u64,
    /// The machine that writes this generation's holds (LN-1).
    pub issuer: MachineId,
    /// The amounts of the holds of this generation that are held.
    pub held: u64,
    /// What was charged: settles, late receipts and charges recorded by hand.
    pub spent: u64,
    /// The holds of this generation that are held, listed (step 3, 1.11: "every hold that is out
    /// was listed").
    pub out: BTreeSet<HoldId>,
}

/// What a hold is for: one act, or one try of a piece of work (step 3, 1.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldFor {
    Act(Id),
    Try { work: Id, try_id: Id },
}

impl HeldFor {
    /// The act's id or the try's id: what [`HoldSummary::held_for`] names.
    pub fn id(&self) -> Id {
        match self {
            HeldFor::Act(act) => *act,
            HeldFor::Try { try_id, .. } => *try_id,
        }
    }
    pub fn work(&self) -> Option<Id> {
        match self {
            HeldFor::Act(_) => None,
            HeldFor::Try { work, .. } => Some(*work),
        }
    }
    /// The id of the one hold this act or try may have, on any line (LN-6).
    pub fn hold_id(&self) -> HoldId {
        HoldId::of(&[&self.id().to_stored()])
    }
}

/// Why a hold is given back: the effect is known not to have happened (step 3, 1.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotHappened {
    /// Refused before it was sent.
    RefusedBeforeSent,
    /// Surely not sent.
    SurelyNotSent,
    /// A loss that the machine which ran it signed (the Gate checked the signature).
    SignedLoss { machine: MachineId },
}

/// One hold, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRow {
    pub hold: HoldId,
    pub line: LineId,
    /// The generation it was held in; that generation's issuer settles it.
    pub generation: u64,
    /// The amount held, in the line's unit.
    pub amount: u64,
    pub held_for: HeldFor,
    pub payer: Id,
    /// Only [`HoldStage::Held`], `Spent`, `GivenBack` and `WrittenOff` are stored.
    pub stage: HoldStage,
    /// What the count paid; zero unless spent.
    pub charged: u64,
    /// What the receipt said the effect cost, kept as evidence even where it passes the hold.
    pub reported: Option<u64>,
    pub given_back: Option<NotHappened>,
    /// The number of this take: 0 for the first, one more each time the hold is taken again after a give-back
    /// (CHOICE C75). A give-back names the take it gives back.
    // The hold's row is kept in the stored form (`Draft::in_form`, read by the one strict reader): a field added
    // from here on carries `#[serde(default, skip_serializing_if = ...)]`, as this one does.
    #[serde(default, skip_serializing_if = "is_first_take")]
    pub take: u32,
}

fn is_first_take(take: &u32) -> bool {
    *take == 0
}

impl HoldRow {
    /// What another notion may know of this hold.
    pub fn summary(&self) -> HoldSummary {
        HoldSummary {
            hold: self.hold,
            line: self.line,
            amount: self.amount,
            state: summary_state(self.stage),
            held_for: self.held_for.id(),
            payer: self.payer,
        }
    }
}

/// The fixed three states of a summary, from the table's stages.
fn summary_state(stage: HoldStage) -> HoldState {
    match stage {
        HoldStage::Held | HoldStage::HeldOutcomeUnknown | HoldStage::NoHold => HoldState::Held,
        HoldStage::Spent => HoldState::Spent,
        HoldStage::GivenBack => HoldState::GivenBack,
        // TRIAL[line-1]: the fixed HoldState has no "written off"; a summary shows it as given back (it charges nothing and frees room), the row keeps WrittenOff.
        HoldStage::WrittenOff => HoldState::GivenBack,
    }
}

/// The work row: the hold that is held for a piece of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRow {
    pub work: Id,
    pub hold: HoldId,
}

/// The count of a line over all its generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LineCount {
    pub held: u64,
    pub spent: u64,
}

pub fn line_key(line: &LineId) -> RowKey {
    RowKey::by_id(TABLE_LINE, line.0)
}
pub fn count_key(line: &LineId, generation: u64) -> RowKey {
    let mut key = line.0.to_stored().to_vec();
    key.extend_from_slice(&generation.to_be_bytes());
    RowKey::new(TABLE_COUNT, key)
}
pub fn hold_key(hold: &HoldId) -> RowKey {
    RowKey::by_id(TABLE_HOLD, hold.0)
}
pub fn work_key(work: &Id) -> RowKey {
    RowKey::by_id(TABLE_WORK, *work)
}

pub fn read_line(view: &dyn View, line: &LineId) -> Option<LineRow> {
    view.get(&line_key(line))?.read()
}
pub fn read_count(view: &dyn View, line: &LineId, generation: u64) -> Option<CountRow> {
    view.get(&count_key(line, generation))?.read()
}
/// A hold as another notion may know it (Run, Check-in).
pub fn read_hold(view: &dyn View, hold: &HoldId) -> Option<HoldSummary> {
    read_hold_row(view, hold).map(|h| h.summary())
}
pub fn read_hold_row(view: &dyn View, hold: &HoldId) -> Option<HoldRow> {
    hold_row_of(&view.get(&hold_key(hold))?)
}
/// The one reader of a hold's row: the stored form, through the strict reader. `None`: the bytes are not a hold's.
pub fn hold_row_of(row: &Row) -> Option<HoldRow> {
    row.read_in_form().ok()
}

/// The count of a line, summed over its generations. A count row that cannot be read refuses:
/// a count is never guessed (LN-2).
pub fn read_line_count(view: &dyn View, line: &LineId) -> Result<LineCount, Refusal> {
    let mut sum = LineCount::default();
    for (_, row) in view.scan(&TABLE_COUNT, &line.0.to_stored()) {
        let count: CountRow = row.read().ok_or_else(|| unreadable("a count row of the line"))?;
        sum.held = sum.held.checked_add(count.held).ok_or_else(overflow)?;
        sum.spent = sum.spent.checked_add(count.spent).ok_or_else(overflow)?;
    }
    Ok(sum)
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("{what} cannot be read"))
}
pub(crate) fn overflow() -> Refusal {
    Refusal::new(words::COUNT_OVERFLOW, "the count of the line would pass the largest number it can hold")
}

/// What a batch expects of a row: exactly the version this view saw, or its absence.
pub(crate) fn as_seen(row: Option<&Row>) -> Expected {
    row.map_or(Expected::Absent, |r| Expected::Version(r.version()))
}

pub(crate) fn load_line(view: &dyn View, line: &LineId) -> Result<(Row, LineRow), Refusal> {
    let row = view
        .get(&line_key(line))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_LINE, "no such line"))?;
    let body = row.read().ok_or_else(|| unreadable("the line"))?;
    Ok((row, body))
}
pub(crate) fn load_count(view: &dyn View, line: &LineId, generation: u64) -> Result<(Row, CountRow), Refusal> {
    let row = view
        .get(&count_key(line, generation))
        .ok_or_else(|| unreadable("the count of this generation of the line"))?;
    let body = row.read().ok_or_else(|| unreadable("the count of this generation of the line"))?;
    Ok((row, body))
}
pub(crate) fn load_hold(view: &dyn View, hold: &HoldId) -> Result<(Row, HoldRow), Refusal> {
    let row = view
        .get(&hold_key(hold))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_HOLD, "no such hold"))?;
    let body = hold_row_of(&row).ok_or_else(|| unreadable("the hold"))?;
    Ok((row, body))
}

pub(crate) fn line_draft(line: &LineRow) -> Draft {
    Draft::of(line_key(&line.line), KIND_LINE, line.place, line)
}
pub(crate) fn count_draft(count: &CountRow, place: Place) -> Draft {
    Draft::of(count_key(&count.line, count.generation), KIND_COUNT, place, count)
}
pub(crate) fn hold_draft(hold: &HoldRow, place: Place) -> Draft {
    Draft::in_form(hold_key(&hold.hold), KIND_HOLD, place, hold).expect("a hold has a stored form: ids, numbers and plain choices")
}
pub(crate) fn work_draft(work: &WorkRow, place: Place) -> Draft {
    Draft::of(work_key(&work.work), KIND_WORK, place, work)
}
