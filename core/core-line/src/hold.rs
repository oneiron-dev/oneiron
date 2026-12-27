// PORTED FROM crates/oneiron/src/gpu_line/claim/ @ fc850abbb26 (the hold reserved in one write and settled once: LN2, LN3, LN5 to LN9 in tests.rs; claim/ carries no FIX comment).
//! A hold and its life (step 3, 1.11: held, spent, given back; LN-1 to LN-6).
//!
//! Every move is a function that answers with a `Batch`; the Gate applies it. Every move that
//! changes the count expects the count row as this view saw it, so of two requests at once on one
//! Store exactly one lands and the other is refused as stale (`store.stale`) and may be tried again
//! on a fresh view (LN-1). A replay that would change nothing answers an empty batch.

use crate::issuer::{IssuerIs, IssuerRequest, ThisMachine, issuer_is, must_be_here};
use crate::line::{Cap, GrantMaximum};
use crate::payer::{Caller, PayerRequest, PayerVerdict, judge_payer};
use crate::rows::{
    CountRow, HeldFor, HoldRow, LineCount, LineRow, NotHappened, WorkRow, as_seen, count_key, count_draft, hold_draft, hold_key,
    hold_row_of, line_key, load_count, load_hold, load_line, overflow, read_line_count, unreadable, work_draft, work_key,
};
use crate::{HoldId, HoldSummary, LineId, Unit, words};
use core_base::fingerprint::Id;
use core_base::register::{Life, Refusal, Row};
use core_rows::scope::Moment;
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};

/// The states of step 3's table 1.11 for a hold. [`crate::HoldState`] (the fixed summary) has
/// three of them; a stored hold is `Held`, `Spent`, `GivenBack` or `WrittenOff`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldStage {
    NoHold,
    Held,
    /// "held, the outcome is not known": a held hold whose effect the Gate holds as unknown. It
    /// is not stored apart from `Held`; the Gate says which applies by the move it asks for.
    HeldOutcomeUnknown,
    Spent,
    GivenBack,
    WrittenOff,
}

/// The moves of step 3's table 1.11 for a hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldMove {
    Hold,
    Settle,
    GiveBack,
    /// The table's "(nothing)": the hold stays.
    Wait,
    LateReceipt,
    WriteOff,
    RecordCharge,
}

/// The life of a hold, row by row in the table's order.
// TRIAL[line-4]: the table's fifth row holds two moves with two ends ("a late receipt; or write off"); written as two rows.
pub static HOLD_LIFE: Life<HoldStage, HoldMove> = Life {
    of: "Line, step 3 1.11 (a hold)",
    rows: &[
        Row { from: HoldStage::NoHold, by: HoldMove::Hold, to: HoldStage::Held, keeps: &["LN-1", "LN-2", "LN-4", "LN-6", "LN-7"] },
        Row { from: HoldStage::Held, by: HoldMove::Settle, to: HoldStage::Spent, keeps: &["LN-1", "LN-3"] },
        Row { from: HoldStage::Held, by: HoldMove::GiveBack, to: HoldStage::GivenBack, keeps: &["LN-1", "LN-3", "LN-5"] },
        Row { from: HoldStage::HeldOutcomeUnknown, by: HoldMove::Wait, to: HoldStage::Held, keeps: &["LN-5"] },
        Row { from: HoldStage::HeldOutcomeUnknown, by: HoldMove::LateReceipt, to: HoldStage::Spent, keeps: &["LN-1", "LN-3", "LN-5"] },
        Row { from: HoldStage::HeldOutcomeUnknown, by: HoldMove::WriteOff, to: HoldStage::WrittenOff, keeps: &["LN-1", "LN-3", "LN-5"] },
        Row { from: HoldStage::NoHold, by: HoldMove::RecordCharge, to: HoldStage::Spent, keeps: &["LN-1", "LN-2"] },
        // CHOICE[C75]: not a row of the design's table: the same act run again takes its hold again under the same id.
        Row { from: HoldStage::GivenBack, by: HoldMove::Hold, to: HoldStage::Held, keeps: &["LN-1", "LN-2", "LN-4", "LN-6", "LN-7"] },
    ],
};

/// A hold the Gate asks for before an effect that can make money leave. The verb's declaration
/// says how the amount is quoted and which line pays (D2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRequest {
    pub line: LineId,
    /// The quoted amount, in `unit`.
    pub amount: u64,
    /// The unit the amount was quoted in; it must be the line's.
    pub unit: Unit,
    pub held_for: HeldFor,
}

/// The answer to a hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoldAnswer {
    /// This machine is the issuer: the batch writes the hold, in a commit of its own before the
    /// act's (C37).
    Held { batch: Batch, hold: HoldSummary },
    /// The act or the try already has this hold: a replay returns it and writes nothing (GA-3).
    Exists(HoldSummary),
    /// Another machine is the issuer: ask it, and wait for its answer.
    AskIssuer(IssuerRequest),
}

/// The answer to a hold asked for a proved caller ([`hold_as`]).
// TRIAL[join-payer]: once the Gate calls `hold_as` and the old `hold` goes, `AskPayer` joins `HoldAnswer` beside `AskIssuer` and this enum goes; kept apart so the Gate's match on `HoldAnswer` still compiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallerHoldAnswer {
    /// The payer's word stands (the caller's own line, or the payer's permission): the hold's answer.
    Answer(HoldAnswer),
    /// The line is another payer's and its permission does not stand: ask that payer (the full id,
    /// for Check-in's ladder). Nothing is held.
    AskPayer(PayerRequest),
}

/// Holds the quoted amount on its line (the table's first row), with the maximum of the Grant
/// handed in looked up by the line named.
///
/// Refused when held plus spent plus the amount would pass the cap in force (handed in, read by
/// [`crate::cap_in_force`]), when the amount passes the maximum the caller's Grant carries on this
/// line, when this act already has another hold, or when this piece of work has a hold that is
/// held (LN-2, LN-6). A line whose issuer is not in the vault starts nothing (LN-7).
// TRIAL[join-payer]: the Gate still calls this form, which looks the maximum up by the line named and never asks the payer; `hold_as` is the mend.
pub fn hold(
    view: &dyn View,
    here: &ThisMachine,
    request: &HoldRequest,
    cap: Cap,
    grant: Option<&GrantMaximum>,
) -> Result<HoldAnswer, Refusal> {
    let maximum = grant.filter(|g| g.line == request.line).map(|g| g.maximum);
    hold_within(view, here, request, cap, load_line(view, &request.line)?, maximum)
}

/// Reserve another exposure without releasing or replacing the unknown one.
/// Both the original hold and the issuer's count must still be as read.
pub fn reserve_reissue(
    view: &dyn View,
    here: &ThisMachine,
    keys: &core_setting::KeyTable,
    original: &HoldId,
    act: Id,
) -> Result<(HoldId, Batch), Refusal> {
    let (seen, old) = load_hold(view, original)?;
    if old.stage != HoldStage::Held {
        return Err(Refusal::new(
            words::NOT_HELD,
            "the original exposure is no longer held",
        ));
    }
    let held_for = HeldFor::Act(act);
    if view.get(&hold_key(&held_for.hold_id())).is_some() {
        return Err(Refusal::new(
            words::ACT_HAS_A_HOLD,
            "the new act already has a hold",
        ));
    }
    let loaded = load_line(view, &old.line)?;
    let cap = crate::cap_in_force(view, keys, &loaded.1)?;
    let request = HoldRequest {
        line: old.line,
        unit: loaded.1.unit.clone(),
        amount: old.amount,
        held_for,
    };
    match hold_within(view, here, &request, cap, loaded, None)? {
        HoldAnswer::Held { hold, batch } => Ok((
            hold.hold,
            batch.expect(hold_key(original), as_seen(Some(&seen))),
        )),
        HoldAnswer::Exists(_) => Err(already_closed()),
        HoldAnswer::AskIssuer(_) => Err(Refusal::new(
            words::NOT_THE_ISSUER,
            "only the Line issuer can reserve the reissue",
        )),
    }
}

/// Holds the quoted amount on its line for `caller` (the table's first row). The payer is judged
/// first ([`judge_payer`]) from the permission and the maxima the Gate hands in: a line of another
/// payer whose permission does not stand answers [`CallerHoldAnswer::AskPayer`] and holds nothing; a
/// maximum only tightens the hold, whoever pays.
///
/// The Gate's call: `hold_as(&snapshot, &ThisMachine { .. }, &Caller { person: <the proved actor>,
/// permission: <lines whose payer, or one above it, gave the actor a Grant that stands now>, maxima:
/// <the merged line maxima> }, &request, cap_in_force(..)?)`.
// CHOICE[C37]: one hold per act and one held hold per piece of work, on every line; the hold is written before the act.
// CHOICE[C75]: the same act run again takes its hold again under the same id, on the line and at the amount asked then, inside the cap as it stands then; the hold row counts its takes.
pub fn hold_as(
    view: &dyn View,
    here: &ThisMachine,
    caller: &Caller,
    request: &HoldRequest,
    cap: Cap,
) -> Result<CallerHoldAnswer, Refusal> {
    let loaded = load_line(view, &request.line)?;
    let maximum = match judge_payer(caller, &loaded.1) {
        PayerVerdict::OwnLine { maximum } | PayerVerdict::Granted { maximum } => maximum,
        PayerVerdict::AskPayer { payer } => {
            return Ok(CallerHoldAnswer::AskPayer(PayerRequest { payer, hold: request.clone() }));
        }
    };
    hold_within(view, here, request, cap, loaded, maximum).map(CallerHoldAnswer::Answer)
}

/// The first row of the table, once the line is loaded and the maximum of one hold is known.
fn hold_within(
    view: &dyn View,
    here: &ThisMachine,
    request: &HoldRequest,
    cap: Cap,
    (line_seen, line): (core_rows::store::Row, LineRow),
    maximum: Option<u64>,
) -> Result<HoldAnswer, Refusal> {
    if request.unit != line.unit {
        return Err(Refusal::new(words::UNIT_MISMATCH, "the amount is quoted in another unit than the line's"));
    }
    if request.amount == 0 {
        return Err(Refusal::new(words::ZERO_AMOUNT, "a hold of nothing is not a hold"));
    }
    let id = request.held_for.hold_id();
    let hold_seen = view.get(&hold_key(&id));
    // The take this hold would be, and the stage it is taken from: the first, from no hold; or, after a give-back, the next.
    let (from, take) = match &hold_seen {
        None => (HoldStage::NoHold, 0),
        Some(seen) => {
            let existing = hold_row_of(seen).ok_or_else(|| unreadable("the hold of this act"))?;
            // A hold that was given back binds nothing: the act takes its hold again on the line and at the amount
            // asked now, whatever the given-back hold named. LN-6 forbids another hold while this one stands.
            if existing.stage != HoldStage::GivenBack {
                if existing.line != request.line || existing.amount != request.amount || existing.held_for != request.held_for {
                    return Err(Refusal::new(words::ACT_HAS_A_HOLD, "this act or try already has another hold (LN-6)"));
                }
                return Ok(HoldAnswer::Exists(existing.summary()));
            }
            (HoldStage::GivenBack, existing.take.checked_add(1).ok_or_else(overflow)?)
        }
    };
    if let IssuerIs::Another(issuer) = issuer_is(line.issuer, here)? {
        return Ok(HoldAnswer::AskIssuer(IssuerRequest { issuer, generation: line.generation, hold: request.clone() }));
    }
    // A line whose one book is being switched holds nothing new, the same act's next take included.
    let book = crate::cut::may_hold(view, &line)?;
    // TRIAL[line-12]: one held hold per piece of work is checked on the issuer's own store; two tries of one work on two lines with two issuers both pass.
    let work_seen = match request.held_for.work() {
        Some(work) => {
            let seen = view.get(&work_key(&work));
            if seen.is_some() {
                return Err(Refusal::new(words::WORK_HAS_A_HELD_HOLD, "this piece of work already has a hold that is held (LN-6)"));
            }
            Some((work, seen))
        }
        None => None,
    };
    if let Some(maximum) = maximum {
        // TRIAL[line-3]: the Grant's maximum bounds one hold (today's per-job maximum), a second check beside the cap.
        if request.amount > maximum {
            return Err(Refusal::new(
                words::OVER_GRANT_MAXIMUM,
                format!("the amount {} passes the maximum of {maximum} the caller's Grant carries on this line", request.amount),
            ));
        }
    }
    check_room(view, &line, request.amount, cap)?;
    HOLD_LIFE.go(from, HoldMove::Hold, HoldStage::Held)?;

    let (count_seen, mut count) = load_count(view, &line.line, line.generation)?;
    // The cap was judged on the whole line above. This row is one generation's, so the amount only joins it here.
    let own = LineCount { held: count.held, spent: count.spent };
    count.held = own.with_hold(request.amount, Cap::Uncapped).map_err(|_| overflow())?.held;
    count.out.insert(id);
    let row = HoldRow {
        hold: id,
        line: line.line,
        generation: line.generation,
        amount: request.amount,
        held_for: request.held_for,
        payer: line.payer,
        stage: HoldStage::Held,
        charged: 0,
        reported: None,
        given_back: None,
        take,
    };
    let mut batch = book
        .expect(line_key(&line.line), as_seen(Some(&line_seen)))
        .expect(count_key(&line.line, line.generation), as_seen(Some(&count_seen)))
        .expect(hold_key(&id), as_seen(hold_seen.as_ref()))
        .put(count_draft(&count, line.place))
        .put(hold_draft(&row, line.place));
    if let Some((work, seen)) = work_seen {
        batch = batch.expect(work_key(&work), as_seen(seen.as_ref())).put(work_draft(&WorkRow { work, hold: id }, line.place));
    }
    Ok(HoldAnswer::Held { batch, hold: row.summary() })
}

/// LN-2: held plus spent plus the amount within the cap as it stands at this commit. Held counts
/// as neither spent nor free: it is in the sum until it is settled or given back. A line with no
/// cap switched on is never refused for a cap.
fn check_room(view: &dyn View, line: &LineRow, amount: u64, cap: Cap) -> Result<(), Refusal> {
    let Cap::AtMost(most) = cap else { return Ok(()) };
    let count = read_line_count(view, &line.line)?;
    // Under a cap there is one refusal: what fits the cap also fits the count.
    match count.with_hold(amount, cap) {
        Ok(_) => Ok(()),
        Err(_) => Err(Refusal::new(
            words::OVER_CAP,
            format!(
                "held {} plus spent {} plus {amount} would pass {most}, the stricter of the caps in force; a hold must fit every one of them: the Setting {} at the line's item {} and at the vault",
                count.held,
                count.spent,
                crate::KEY_CAP,
                line.line.0.to_hex()
            ),
        )),
    }
}

/// Why a count stays as it is. The caller says it in words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CountRefused {
    /// Held plus spent plus the amount would pass the cap.
    OverCap,
    /// The count would pass the largest number it can hold.
    Overflow,
    /// The count holds less than the amount to close.
    NotHeld,
}

/// The arithmetic of the money, and nothing else. Proved for every input: `tools/price_proof` (`take`, `close`). Its job
/// judges an edit made here.
impl LineCount {
    /// LN-2: the count with a hold of `amount` in it. Held plus spent never passes the cap by a hold.
    pub(crate) fn with_hold(mut self, amount: u64, cap: Cap) -> Result<LineCount, CountRefused> {
        if let Cap::AtMost(cap) = cap {
            let after = self.held.checked_add(self.spent).and_then(|s| s.checked_add(amount));
            match after {
                Some(after) if after <= cap => {}
                _ => return Err(CountRefused::OverCap),
            }
        }
        self.held = self.held.checked_add(amount).ok_or(CountRefused::Overflow)?;
        Ok(self)
    }

    /// LN-3: the count with a hold of `amount` closed at `cost`: the amount leaves held, the charge enters spent. Held
    /// plus spent never rises by it.
    pub(crate) fn closed(mut self, amount: u64, cost: Option<u64>) -> Result<LineCount, CountRefused> {
        self.held = self.held.checked_sub(amount).ok_or(CountRefused::NotHeld)?;
        self.spent = self.spent.checked_add(charged_for(amount, cost)).ok_or(CountRefused::Overflow)?;
        Ok(self)
    }
}

/// What a hold of `amount` is charged when its effect cost `cost`; with no cost known, the whole amount.
pub(crate) fn charged_for(amount: u64, cost: Option<u64>) -> u64 {
    // TRIAL[line-7]: the charge is capped at the hold; a cost above it is kept as `reported` evidence and the count does not show it.
    cost.unwrap_or(amount).min(amount)
}

/// Settles a hold once its effect is confirmed (the table's second row): the issuer of its
/// generation, in the commit of the outcome or when the outcome's row reaches it, or at `tick`.
/// `cost` is what the effect really cost when known; with none ("a reply that reports no usage")
/// the hold's whole amount is paid, never zero. The charge never passes what was held (LN-3).
pub fn settle(view: &dyn View, here: &ThisMachine, hold: &HoldId, cost: Option<u64>) -> Result<Batch, Refusal> {
    charge(view, here, hold, cost, HoldStage::Held, HoldMove::Settle)
}

/// A receipt that arrives for a hold whose outcome was not known (the table's fifth row). The
/// same charge as [`settle`]; after a write-off it is evidence and charges nothing.
pub fn settle_late(view: &dyn View, here: &ThisMachine, hold: &HoldId, cost: Option<u64>) -> Result<Batch, Refusal> {
    charge(view, here, hold, cost, HoldStage::HeldOutcomeUnknown, HoldMove::LateReceipt)
}

fn charge(view: &dyn View, here: &ThisMachine, hold: &HoldId, cost: Option<u64>, from: HoldStage, by: HoldMove) -> Result<Batch, Refusal> {
    let (seen, mut row) = load_hold(view, hold)?;
    let charged = charged_for(row.amount, cost);
    match row.stage {
        HoldStage::Held => {}
        HoldStage::Spent if row.charged == charged => return Ok(Batch::new()),
        HoldStage::WrittenOff => return Ok(Batch::new()),
        _ => return Err(already_closed()),
    }
    HOLD_LIFE.go(from, by, HoldStage::Spent)?;
    row.stage = HoldStage::Spent;
    row.charged = charged;
    row.reported = cost;
    close(view, here, &seen, row, cost)
}

/// Gives a hold back: the effect is known not to have happened (the table's third row). The take given back is
/// the one this view shows; a caller that took the hold earlier names its take ([`give_back_take`]).
pub fn give_back(view: &dyn View, here: &ThisMachine, hold: &HoldId, why: NotHappened) -> Result<Batch, Refusal> {
    let loaded = load_hold(view, hold)?;
    let take = loaded.1.take;
    give_back_loaded(view, here, loaded, take, why)
}

/// Gives back the take `take` of a hold (`HoldRow::take`). A give-back repeated for an earlier take writes nothing:
/// that take was given back before the hold was taken again, and the later take stays as it is.
pub fn give_back_take(view: &dyn View, here: &ThisMachine, hold: &HoldId, take: u32, why: NotHappened) -> Result<Batch, Refusal> {
    give_back_loaded(view, here, load_hold(view, hold)?, take, why)
}

/// The give-back of the take `take` of a hold's row as loaded.
fn give_back_loaded(view: &dyn View, here: &ThisMachine, (seen, mut row): (core_rows::store::Row, HoldRow), take: u32, why: NotHappened) -> Result<Batch, Refusal> {
    if take < row.take {
        return Ok(Batch::new());
    }
    if take > row.take {
        return Err(Refusal::new(words::NOT_HELD, "the hold was not taken that many times"));
    }
    match row.stage {
        HoldStage::Held => {}
        HoldStage::GivenBack if row.given_back == Some(why) => return Ok(Batch::new()),
        _ => return Err(already_closed()),
    }
    HOLD_LIFE.go(HoldStage::Held, HoldMove::GiveBack, HoldStage::GivenBack)?;
    row.stage = HoldStage::GivenBack;
    row.given_back = Some(why);
    close(view, here, &seen, row, Some(0))
}

/// What the table says of a hold whose effect is not known (the fourth row): nothing is written
/// and the hold stays held; unknown is never zero and never given back (LN-5).
pub fn on_unknown_outcome(view: &dyn View, hold: &HoldId) -> Result<HoldSummary, Refusal> {
    let (_, row) = load_hold(view, hold)?;
    if row.stage != HoldStage::Held {
        return Err(Refusal::new(words::NOT_HELD, "the hold is not held"));
    }
    HOLD_LIFE.go(HoldStage::HeldOutcomeUnknown, HoldMove::Wait, HoldStage::Held)?;
    Ok(row.summary())
}

/// An Owner writes off a hold whose outcome is not known, after the bound the pack sets
/// (`bound`, in ms after the hold was written, handed in): the hold is closed at zero (the fifth
/// row). Refused before the bound (LN-5).
pub fn write_off(view: &dyn View, here: &ThisMachine, hold: &HoldId, now: Moment, bound: u64) -> Result<Batch, Refusal> {
    let (seen, mut row) = load_hold(view, hold)?;
    match row.stage {
        HoldStage::Held => {}
        HoldStage::WrittenOff => return Ok(Batch::new()),
        _ => return Err(already_closed()),
    }
    let due = seen.stamp.when.0.checked_add(bound).ok_or_else(overflow)?;
    if now.0 < due {
        return Err(Refusal::new(
            words::BOUND_NOT_REACHED,
            "the bound after which an unconfirmed hold may be written off has not passed",
        ));
    }
    HOLD_LIFE.go(HoldStage::HeldOutcomeUnknown, HoldMove::WriteOff, HoldStage::WrittenOff)?;
    row.stage = HoldStage::WrittenOff;
    close(view, here, &seen, row, Some(0))
}

/// Closes a held hold: the hold row as given, the count of its generation (the amount leaves
/// held, the charge for `cost` enters spent), and the work's row. Written by the generation's issuer.
fn close(view: &dyn View, here: &ThisMachine, seen: &core_rows::store::Row, row: HoldRow, cost: Option<u64>) -> Result<Batch, Refusal> {
    let (count_seen, mut count): (core_rows::store::Row, CountRow) = load_count(view, &row.line, row.generation)?;
    must_be_here(count.issuer, here)?;
    if !count.out.remove(&row.hold) {
        return Err(unreadable("the count does not list the hold; the count"));
    }
    let own = LineCount { held: count.held, spent: count.spent };
    let after = own.closed(row.amount, cost).map_err(|why| match why {
        CountRefused::NotHeld => unreadable("the count of the hold's generation"),
        CountRefused::OverCap | CountRefused::Overflow => overflow(),
    })?;
    (count.held, count.spent) = (after.held, after.spent);
    let place = seen.place;
    let mut batch = Batch::new()
        .expect(hold_key(&row.hold), as_seen(Some(seen)))
        .expect(count_key(&row.line, row.generation), as_seen(Some(&count_seen)))
        .put(count_draft(&count, place))
        .put(hold_draft(&row, place));
    if let Some(work) = row.held_for.work() {
        let key = work_key(&work);
        if let Some(work_seen) = view.get(&key) {
            if work_seen.read::<WorkRow>().is_some_and(|w| w.hold == row.hold) {
                batch = batch.expect(key.clone(), as_seen(Some(&work_seen))).delete(key);
            }
        }
    }
    Ok(batch)
}

// PORTED FROM crates/oneiron/src/agent_dispatch/spend_record.rs and crates/oneiron/src/agent_dispatch/spend_lease/late_spend.rs @ fc850abbb26 (money that left by hand, LN10: counted once). spend_record.rs FIX 7766 (funding bound once at opening, never rebound) is LN14: a hold's line and payer are fixed when it is written; FIX 11777 (erase clears spend references) is LN22, not built (NOTES B14-6).
/// An Owner records money that left outside the engine (the table's sixth row): a spent entry
/// with no hold before it. It is not judged against the cap, since it already left; a line it
/// puts over its cap holds nothing new (LN-2).
pub fn record_charge(view: &dyn View, here: &ThisMachine, line: &LineId, amount: u64, act: Id) -> Result<Batch, Refusal> {
    HOLD_LIFE.go(HoldStage::NoHold, HoldMove::RecordCharge, HoldStage::Spent)?;
    already_out(view, here, line, amount, (act, 0), HoldStage::Spent)
}

/// An amount that is out already, written on the line with no hold before it and past any cap: spent
/// ([`record_charge`]), or still held for work another writer started ([`crate::import_hold`]). The caller's
/// table says which of the two it may be. The same act with the same amount again writes nothing. An earlier take
/// of the act that was given back is written over, as when the act itself takes its hold again (CHOICE C75).
pub(crate) fn already_out(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    amount: u64,
    (act, take): (Id, u32),
    stage: HoldStage,
) -> Result<Batch, Refusal> {
    let charged = if stage == HoldStage::Spent { amount } else { 0 };
    let (line_seen, line) = load_line(view, line)?;
    let held_for = HeldFor::Act(act);
    let id = held_for.hold_id();
    let hold_seen = view.get(&hold_key(&id));
    if let Some(seen) = &hold_seen {
        let existing = hold_row_of(seen).ok_or_else(|| unreadable("the entry of this act"))?;
        let same = (existing.line, existing.stage, existing.charged) == (line.line, stage, charged);
        let alike = (existing.amount, existing.take) == (amount, take);
        if same && (stage == HoldStage::Spent || alike) {
            return Ok(Batch::new());
        }
        if existing.stage != HoldStage::GivenBack || existing.take >= take {
            return Err(Refusal::new(
                words::ACT_HAS_A_HOLD,
                "this act already has another hold (LN-6)",
            ));
        }
    }
    must_be_here(line.issuer, here)?;
    let (count_seen, mut count) = load_count(view, &line.line, line.generation)?;
    count.spent = count.spent.checked_add(charged).ok_or_else(overflow)?;
    if stage == HoldStage::Held {
        count.held = count.held.checked_add(amount).ok_or_else(overflow)?;
        count.out.insert(id);
    }
    let row = HoldRow {
        hold: id,
        line: line.line,
        generation: line.generation,
        amount,
        held_for,
        payer: line.payer,
        stage,
        charged,
        reported: (stage == HoldStage::Spent).then_some(amount),
        given_back: None,
        take,
    };
    Ok(Batch::new()
        .expect(line_key(&line.line), as_seen(Some(&line_seen)))
        .expect(count_key(&line.line, line.generation), as_seen(Some(&count_seen)))
        .expect(hold_key(&id), as_seen(hold_seen.as_ref()))
        .put(count_draft(&count, line.place))
        .put(hold_draft(&row, line.place)))
}

fn already_closed() -> Refusal {
    Refusal::new(words::ALREADY_CLOSED, "the hold was already settled, given back or written off (LN-3)")
}
