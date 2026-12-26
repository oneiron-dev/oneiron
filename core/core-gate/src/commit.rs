//! G5: the commit door (DESIGN.md 3.10, "what ties one allowed effect to its proof in one
//! commit"; 4.4; 4.7; step 2, 4.4, the last step of `call`; step 3, 1.17 GA-1, GA-3, GA-6 and
//! 1.3 ST-2, ST-3).
//!
//! The ONLY module that names `WriteHandle`. One commit holds, in this order of its ops: the clears
//! of the markers the plan took (ST-3), the rows that arrived already stamped (Replica's
//! `Taken::carried`), the short numbers of what the rows put here name, where this machine gives
//! them (`tick::model_ids`), then everything stamped with this act: the log rows and views of the plan's
//! signed acts (folded as ONE run with `fold::fold_run`, each act on the state the ones before it
//! leave), the plan's batch, what a changed Setting key's hook owes, the key of the call (GA-3),
//! and the receipt (GA-1). It is applied with ONE `apply_proved`; only after it landed does the
//! live folded state move. A plain read that changes no row leaves nothing: no commit, no receipt and no
//! signature (DESIGN.md part 5; row plain-reads-leave-no-signed-receipt).
//!
//! A signed act made on this machine that the fold does not count refuses the whole plan with the
//! rule's own word (nothing lands, not even a receipt); an act that ARRIVED (a plan whose end is
//! `Received`) is landed with whatever verdict the fold gives it, held aside included (RP-5).
//!
//! SEAM (keep the signatures): [`Writer`], [`commit`].
//!
//! For the builders of `open`, `call`, `tick` and `receive` (all `pub(crate)` unless said):
//! - [`commit`]`(gate, plan)`: the stamp's moment from the clock port; `gate.no_clock` without one.
//! - [`commit_at`]`(gate, plan, times)`: the same, with the two clocks handed in.
//! - [`commit_call_at`]`(gate, plan, times, request)`: the same, and the key of the call is written from
//!   `request` ([`request_digest`]).
//! - [`commit_made_with_at`]`(gate, plan, times, request, said)`: the same as `commit_at` or, with a request,
//!   `commit_call_at`, and the receipt says what made the act's words (need N4).
//! - [`commit_plain_read_at`]`(gate, plan, times, said)`: `commit_made_with_at` with no request, for a plain
//!   read `call` judged: it leaves nothing, or, when a row stands beside its receipt, its commit may wait for the
//!   disk (`read_wait`).
//! - [`commit_acts_at`]`(gate, plan, times)`: the same as `commit_at`, and the fold's outcome of
//!   each of `plan.acts` is given back (`receive`);
//! - [`verdict_word`]`(step)`: the word a fold step's verdict row carries when the act did not count.
//! - [`receipt_only`]`(plan, word)`: the plan of the second, small commit after a stale refusal (GA-6).
//! - [`check_batch`]`(owner, verb, batch, tables)`: the checks of a body's batch, run before the plan.
//! - [`find_call`], [`same_request`], [`request_digest`], [`KeptCall`]: the key of a call (GA-3).
//! - [`hook_rows`]`(view, tables, batch, now)`: what a changed key's hook owes. The commit joins it
//!   itself for every change it applies; a maker calls it only to see it, never joins it again.
//! - [`read_receipt`], [`receipt_key`], [`every_receipt`]: a receipt as the view gives it, the head joined with
//!   the lines the view gives ([`ReceiptLine`]); a receipt of an arrival is a row of the local kind
//!   `gate.receipt_of_arrival` (card T21). A head read straight from its table names no changed row.
//! - [`receipt_as_seen`]`(view, id, reader)`: the receipt as ONE reader may see it, the head and only the lines
//!   the reader's scope admits. What `call` hands its caller, at the first answer and at a repeat, is this
//!   (card T21). `CommitDone.receipt` itself names every changed key: it is the Gate's own (what to fold or build
//!   again).
//! - [`changed_under`]`(done, prefix)`: whether the commit changed a row of a table under `prefix`.
//! - [`relax_store`]`(gate)`: the Store's two constraints of a write, from the Settings in force (`open` calls it;
//!   the door calls it itself after a commit that changed a row of Setting's).
//! - [`compress_store`]`(gate, machine)`: whether the Store compresses what it writes, from the Setting in force at
//!   this machine (`open` calls it before its first record; the door after the same commits as `relax_store`).
//! - [`set_kinds`], [`prune_feed`], [`compact_when_larger`], [`stage_blob`]: the Store's other
//!   writes, through the one handle.
//! - [`Writer::new`], [`Writer::last_proof`] (`pub`): the proof of the last commit (Secret's
//!   `hand_over`, SE-7).

// The entries that call this door (`open`, `call`, `tick`, `receive`) are built in the next wave.
#![cfg_attr(not(test), allow(dead_code, unused_imports))]

mod call_key;
mod check;
mod hook;
mod open_held;
#[cfg(test)]
mod open_held_tests;
mod read_wait;
mod receipt;
mod settle_versions;
opened! {
pub mod run_measure;
}
#[cfg(test)]
mod stamp_tests;
#[cfg(test)]
mod tests;

pub use call_key::KeptCall;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub use call_key::find_call;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) use call_key::find_call;
pub(crate) use call_key::{request_digest, same_request};
#[allow(unused_imports)]
pub(crate) use check::check_batch;
pub(crate) use check::{KeptAct, Within, check_kept_rows_over, check_side_rows_over};
pub(crate) use open_held::plan_open_held;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub use run_measure::measure_for_receipt;
#[cfg(not(feature = "opened_for_its_tests"))]
#[allow(unused_imports)]
pub(crate) use run_measure::measure_for_receipt;
pub(crate) use settle_versions::plan_settle_versions;

/// A body's batch names no row's readers: the Gate alone sets them (the served floor, run 1; from run 2 the commit sets
/// them for every put). Refused by its own word, naming the key, for a pack's body and a core body alike. The core's own
/// copies of a row that keep its readers (a bring-in, an image restored, a conflict copy, an arrival) never pass here.
pub(crate) fn refuse_drafts_naming_readers(batch: &Batch) -> Result<(), Refusal> {
    match batch.wants.iter().find_map(|w| match w {
        core_rows::store::Want::Put(d) if d.readers.is_some() => Some(&d.key),
        _ => None,
    }) {
        None => Ok(()),
        Some(key) => Err(Refusal::new(
            words::DRAFT_NAMES_READERS,
            format!(
                "the body's draft of a row of {} names its readers; the Gate alone sets them",
                key.table
            ),
        )),
    }
}
/// THE SERVED FLOOR AT THE COMMIT (decisions D3 and D5): every put of a BODY'S batch, a core body's as a pack's, is
/// written with readers no wider than `floor`, the meet of everything the act was served (`types::served_floor`):
/// - a row born now gets `floor`; a row that stands keeps its own field, met with `floor` (a rewrite never widens);
///   a draft that came with a field (a copy the Gate passed) keeps it, met with both;
/// - a row that stands with NO field, rewritten by an act whose floor is not absent, is refused by
///   [`words::HELD_FLOOR_NARROWS_SHARED_ROW`] (a shared row is never narrowed in passing);
/// - a row BORN now of a kind whose rule has a birth term (`ReaderRule::birth_term`; `Holders` today) is held besides:
///   `named([writer])`, or `named([])` for an act whose writer is no person; and so is every other put of its batch
///   (a row put earlier in the same batch is served to the rest of it: its side rows and its words are its).
/// Left as they come (they hold no words of a row, or are a later run's): Memory's index entries (`memory.index.*`:
/// an entry carries the field on its own row in run 4) and holders lists (`memory.holders`: a list of persons,
/// which run 6 removes). It can NOT widen a field, and reads no served key again: the floor is the values at the serve.
pub(crate) fn with_served_floor(
    seen: &dyn View,
    kinds: &Register<KindDecl>,
    batch: Batch,
    floor: Option<&core_rows::readers::Readers>,
    writer: Option<Id>,
) -> Result<Batch, Refusal> {
    use core_rows::readers::Readers;
    let words_free = |table: &Name| {
        table.is_under(&core_memory::index::INDEX_PREFIX)
            || *table == core_rows::memory::TABLE_HOLDERS
    };
    // A row born held in this batch is a row put earlier in the same batch (D4): every put of the batch (its side rows,
    // its document's words, a row written from it) is no wider. Born held only at the birth: a rewrite keeps the field
    // that stands (the Owner's edit of a held row leaves its holder reading it).
    let born = batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) if !words_free(&d.key.table) => kinds
            .get(&d.kind)?
            .readers
            .birth_term()
            .filter(|_| seen.get(&d.key).is_none()),
        _ => None,
    });
    let born = born
        .map(|core_rows::store::BirthTerm::TheProvedWriter| Readers::named(writer))
        .reduce(|a, b| a.meet(&b));
    let floor = Readers::meet_fields(floor, born.as_ref());
    let mut wants = Vec::with_capacity(batch.wants.len());
    for want in batch.wants {
        let Want::Put(mut d) = want else {
            wants.push(want);
            continue;
        };
        if !words_free(&d.key.table) {
            let stands = seen.get(&d.key);
            if floor.is_some() && stands.as_ref().is_some_and(|row| row.readers.is_none()) {
                return Err(Refusal::new(
                    words::HELD_FLOOR_NARROWS_SHARED_ROW,
                    format!(
                        "the act was served a held row and would rewrite a row of {} that stands for every reader of its place: a shared row is never narrowed in passing",
                        d.key.table
                    ),
                ));
            }
            // The draft's own field is met too: a body's draft names none (`refuse_drafts_naming_readers`); a copy the
            // Gate lets through that check (an import's rows) keeps the readers it came with, never widened here.
            let kept = Readers::meet_fields(
                d.readers.as_ref(),
                stands.as_ref().and_then(|row| row.readers.as_ref()),
            );
            d.readers = Readers::meet_fields(kept.as_ref(), floor.as_ref());
        }
        wants.push(Want::Put(d));
    }
    Ok(Batch { wants, ..batch })
}

/// The refusal of an act that was served a held row and would carry its words into a later act ([`words::HELD_FLOOR_NOT_CARRIED`]),
/// naming the carrier and nothing of what was served.
pub(crate) fn held_floor_not_carried(carrier: &str) -> Refusal {
    Refusal::new(
        words::HELD_FLOOR_NOT_CARRIED,
        format!(
            "the act was served a held row, so it may not {carrier} until those carriers are stamped"
        ),
    )
}
pub(crate) use hook::hook_rows;
pub use receipt::{
    KIND_RECEIPT_PLACE_OPENING, KIND_RECEIPT_SIGNATURE, PlaceOpening, ReceiptJudged,
    ReceiptSignature, TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, read_receipt_signature,
    receipt_verdict, receipt_verdict_with_provider, sign_receipt, verify_receipt,
    verify_receipt_with_provider,
};
pub use receipt::{ReceiptLine, every_receipt, read_receipt, receipt_as_seen, receipt_key};

use crate::Gate;
use crate::fold::{FoldOutcome, FoldStep};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CommitDone, CommitPlan, Origin, ReadState, Receipt, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_rows::store::{
    Batch, BlobHash, Change, Committed, Expectation, Expected, KindDecl, Op, RowKey, Stamp, View,
    Want,
};
use core_store::{Compacted, ProofOfCommit};
use core_vault::SignedAct;

/// The words this module adds to the Gate's (`crate::words` joins them at the merge).
pub mod words {
    use core_base::register::Name;
    /// `commit` was called on a Gate with no clock port: the stamp's moment must be read inside
    /// the write (DESIGN.md 3.10, "two clocks"); the caller hands it in through `commit_at`.
    pub const NO_CLOCK: Name = Name::new("gate.no_clock");
    /// A refusal's or a drop's plan carries a signed act, an arriving row or an answer to keep:
    /// a refusal and a drop change nothing the act asked for (GA-1).
    pub const REFUSAL_WITH_EFFECT: Name = Name::new("gate.refusal_with_effect");
    /// A put names a kind that no declaration in force declares.
    pub const KIND_NOT_DECLARED: Name = Name::new("gate.kind_not_declared");
    /// A row of Memory's names a writer that is not the act's proved actor (memory-1).
    pub const WRITER_MISMATCH: Name = Name::new("gate.writer_mismatch");
    /// The call id was applied already with this request: its first answer stands (GA-3).
    pub const ALREADY_APPLIED: Name = Name::new("gate.already_applied");
    /// A signed act this machine made waits for a parent or a signer, or its frame set it aside,
    /// so it does not count, and its rule gave no word of its own: nothing of the plan lands.
    pub const ACT_NOT_COUNTED: Name = Name::new("gate.act_not_counted");
    /// A pack's body put or deleted a row outside the place its act was judged at.
    pub const OUTSIDE_THE_PLACE: Name = Name::new("gate.outside_the_place");
    /// Need G50: a put of a kind a keeper port keeps, while no pack in force fills that port: the kind stays unwritten.
    pub const NO_KEEPER: Name = Name::new("gate.no_keeper");
    /// Need G50: a put of a kind a keeper port keeps, by a body that is not the one pack filling that port.
    pub const NOT_THE_KEEPER: Name = Name::new("gate.not_the_keeper");
    /// Need G50: a put of a kind a keeper port keeps that is not the row's birth (expected absent): born once, never rewritten.
    pub const KEPT_ROW_BORN_ONCE: Name = Name::new("gate.kept_row_born_once");
    /// Need G50: a put of a kind a keeper port keeps, stamped at a band below the strictest its act's view served.
    pub const KEPT_ROW_BELOW_ITS_READING: Name = Name::new("gate.kept_row_below_its_reading");
    /// Need G50: a row of the four kinds is put at a place outside the roster's place of a row its act was served (a
    /// turn of a private thread's words written at the room's place, or at home).
    pub const KEPT_ROW_OUTSIDE_ITS_READING: Name = Name::new("gate.kept_row_outside_its_reading");
    /// A body's draft names a row's readers: the Gate alone sets them (the served floor). Nothing of the act lands.
    pub const DRAFT_NAMES_READERS: Name = Name::new("gate.draft_names_readers");
    /// The served floor (decision D3): an act that was served a held row would rewrite a row that stands with no
    /// readers field, so a shared row would be narrowed in passing. Nothing of the act lands; the word names the
    /// table of the row that stands, nothing of what was served.
    pub const HELD_FLOOR_NARROWS_SHARED_ROW: Name = Name::new("gate.held_floor_narrows_shared_row");
    /// The served floor, until the carriers of words between acts are stamped (decision D6, run 3): an act that was
    /// served a held row keeps no answer, hands none to an act that waits, enqueues no work, leaves no try's `left`,
    /// waits on no inner act and lets no hook write a note or enqueue a call. Nothing of the act lands.
    pub const HELD_FLOOR_NOT_CARRIED: Name = Name::new("gate.held_floor_not_carried");

    pub fn words() -> Vec<Name> {
        vec![
            NO_CLOCK,
            REFUSAL_WITH_EFFECT,
            KIND_NOT_DECLARED,
            WRITER_MISMATCH,
            ALREADY_APPLIED,
            ACT_NOT_COUNTED,
            OUTSIDE_THE_PLACE,
            NO_KEEPER,
            NOT_THE_KEEPER,
            KEPT_ROW_BORN_ONCE,
            KEPT_ROW_BELOW_ITS_READING,
            KEPT_ROW_OUTSIDE_ITS_READING,
            DRAFT_NAMES_READERS,
            HELD_FLOOR_NARROWS_SHARED_ROW,
            HELD_FLOOR_NOT_CARRIED,
        ]
    }
}

/// The purposes this module makes ids under (for the check that no purpose is declared twice).
pub fn purposes() -> Vec<core_base::fingerprint::Purpose> {
    let mut all = vec![
        call_key::PURPOSE_REQUEST,
        crate::types::ReceiptId::PURPOSE,
        receipt::PURPOSE_LINE,
        receipt::PURPOSE_RECEIPT_SIGNATURE,
        crate::budget::PURPOSE,
    ];
    all.extend(run_measure::purposes());
    all
}

/// The holder of the Store's one write handle, and the proof of the last commit it applied.
// TRIAL[gate-g5-14]: the proof is kept in a private field beside `handle`, so `Writer { handle }` no longer builds; `open` uses `Writer::new`.
pub struct Writer {
    pub(crate) handle: core_store::WriteHandle,
    /// `ProofOfCommit` is not `Clone` and `CommitDone` is fixed, so the proof stays here until the
    /// next commit replaces it. A commit that waits for the disk gives no proof and does not move it (`read_wait`).
    last: Option<ProofOfCommit>,
    /// True while the calls of one line wait for the disk together ([`Gate::begin_line`]).
    line: bool,
}

impl Writer {
    pub fn new(handle: core_store::WriteHandle) -> Writer {
        Writer {
            handle,
            last: None,
            line: false,
        }
    }

    /// The proof of the last commit this writer applied (SE-7: Secret hands over a lent value only
    /// against the proof of the commit that put its lend row). `None` before the first commit.
    pub fn last_proof(&self) -> Option<&ProofOfCommit> {
        self.last.as_ref()
    }
}

/// Applies a plan, the stamp's moment read from the clock port here, inside the write (DESIGN.md
/// 3.10, "a row's stamp from the recording clock read inside the write"). Writes no key of the
/// call: the plan of `call` goes through [`commit_call_at`].
pub(crate) fn commit(gate: &mut Gate, plan: CommitPlan) -> Result<CommitDone, Refusal> {
    let times = read_clock(gate)?;
    land(gate, plan, times, None)
}

opened! {
/// Applies a plan with the two clocks handed in (a test; a host with no clock port that read its
/// clock just before).
pub fn commit_at(gate: &mut Gate, plan: CommitPlan, times: Times) -> Result<CommitDone, Refusal> {
    land(gate, plan, times, None)
}
}

/// [`commit_at`], and the key of the call is written for `request` ([`request_digest`] of the request
/// as the host sent it): GA-3.
// TRIAL[gate-g5-10]: CommitPlan holds no input, so the request's digest that GA-3 keeps is handed in beside the plan.
pub(crate) fn commit_call_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Id,
) -> Result<CommitDone, Refusal> {
    land(gate, plan, times, Some(request))
}

/// [`commit_at`], and the fold's outcome of each act of `plan.acts`, in order (`receive`: an act
/// that arrived may be held aside or count for nothing and still lands).
pub(crate) fn commit_acts_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
) -> Result<(CommitDone, Vec<FoldOutcome>), Refusal> {
    land_with_outcomes(gate, plan, times, None, Said::default(), false, None)
}

/// What the receipt of an act a body ran for says beside its plan, as `call` read it from the body's answer. Every
/// other commit's receipt says neither.
#[derive(Clone, Debug, Default)]
pub(crate) struct Said {
    /// What made the act's words (need N4), from the body's answer and the try the act is a step of
    /// (`call::made_with`).
    pub made_with: Option<core_rows::act::MadeWith>,
    /// What the act paid a far side (needs WEB-N2 and G21; `call::paid`).
    pub cost: Option<core_rows::act::Cost>,
    /// True when a shallow copy answered a search offline from its local rows only.
    pub partial: bool,
}

/// What made its words, and no cost: an act that is held, waits or is refused.
impl From<Option<core_rows::act::MadeWith>> for Said {
    fn from(made_with: Option<core_rows::act::MadeWith>) -> Said {
        Said {
            made_with,
            cost: None,
            partial: false,
        }
    }
}

/// [`commit_at`], or with a `request` [`commit_call_at`], for an act a body ran for: its receipt says what made
/// the act's words and what the act paid ([`Said`]).
#[allow(dead_code)]
pub(crate) fn commit_made_with_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Option<Id>,
    said: Said,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, request, said, false, None).map(|(done, _)| done)
}

/// [`commit_made_with_at`] carrying call-side run measurement context for stamping inside this commit.
pub(crate) fn commit_measured_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Option<Id>,
    said: Said,
    measure: run_measure::CallContext,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, request, said, false, Some(measure)).map(|(done, _)| done)
}

/// [`commit_made_with_at`] with no request, for a plain read `call` judged (`call::plain_read`). Nothing is stored,
/// signed or committed when its commit would hold its receipt alone: the receipt goes back to the caller and nowhere
/// else. With a hook's note beside its receipt its commit waits for the disk (`read_wait`), and with any other row it
/// lands at once.
#[allow(dead_code)]
pub(crate) fn commit_plain_read_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    said: Said,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, None, said, true, None).map(|(done, _)| done)
}

/// [`commit_plain_read_at`] carrying call-side run measurement context while retaining plain-read batching.
pub(crate) fn commit_plain_read_measured_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    said: Said,
    measure: run_measure::CallContext,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, None, said, true, Some(measure)).map(|(done, _)| done)
}

/// The word the verdict row of `step` carries, when the fold did not count its act
/// (TRIAL[gate-g4-4]: `FoldStep` carries no word of its own).
pub(crate) fn verdict_word(step: &FoldStep) -> Option<Name> {
    step.batch.wants.iter().find_map(|w| match w {
        core_rows::store::Want::Put(d) if d.key.table == core_vault::log::TABLE_VERDICT => {
            match core_vault::log::read_verdict(&d.body)? {
                core_vault::log::Verdict::CountsForNothing(word) => Some(word),
                _ => None,
            }
        }
        _ => None,
    })
}

/// The refusal of a plan whose act number `n` (of `of`), made on this machine, did not count.
fn not_counted(step: &FoldStep, act: &SignedAct, n: usize, of: usize) -> Refusal {
    let why = format!(
        "the signed act {} of {of} ({}) does not count in the fold ({:?}); nothing of the plan lands",
        n + 1,
        act.body.kind,
        step.outcome
    );
    Refusal::new(verdict_word(step).unwrap_or(words::ACT_NOT_COUNTED), why)
}

/// True for the first commit of a copy that joins a vault made elsewhere: its store row and
/// nothing else (step 2, 4.5 "A machine that joins later", step 2). It holds no vault yet, so GA-1
/// ("no change to the vault without its receipt") asks no receipt of it, and Replica's restore
/// into an empty place needs a store that holds `store.copy` rows only.
// TRIAL[gate-j3-3]: G6 wrote a receipt with the joining copy's first commit (gate-g6-6) and Replica's restore then refused the store as not empty; the door writes none for it (the receipt is given back to the caller, not stored).
fn is_joining_first_commit(plan: &CommitPlan) -> bool {
    matches!(plan.header.origin, Origin::FirstCommit)
        && plan.end == ReceiptEnd::FirstCommit
        && plan.acts.is_empty()
        && plan.arrived.is_empty()
        && plan.clear.is_empty()
        && !plan.batch.wants.is_empty()
        && plan.batch.wants.iter().all(|w| matches!(w, core_rows::store::Want::Put(d) if d.key.table == core_rows::store::TABLE_COPY))
}

// TRIAL[gate-g5-15]: CommitPlan holds no moment, so with no clock port `commit` has none to stamp with and refuses.
fn read_clock(gate: &Gate) -> Result<Times, Refusal> {
    match &gate.ports.clock {
        Some(clock) => Ok(clock.now()),
        None => Err(Refusal::new(
            words::NO_CLOCK,
            "the Gate has no clock port; hand the moment in with commit_at",
        )),
    }
}

/// The plan of the receipt-only commit that follows a refused plan: the same header, the end
/// "refused" with `word`, and nothing else. After a stale apply (GA-6) nothing of the first plan
/// landed, not even its receipt of "applied"; this second commit leaves the refusal's receipt.
/// The markers the first plan took are not cleared: their work is not done (ST-3), so `tick`
/// takes them again. A refusal is not kept as the act's answer.
// CHOICE[C33]: a batch based on an old state is refused with a receipt of its own, in a second commit.
pub(crate) fn receipt_only(plan: &CommitPlan, word: Name) -> Result<CommitPlan, Refusal> {
    if word == crate::words::STALE {
        GATE_LIFE.go(ActState::Stale, ActMove::RefuseStale, ActState::Refused)?;
    }
    Ok(CommitPlan {
        header: plan.header.clone(),
        end: ReceiptEnd::Refused,
        word: Some(word),
        batch: core_rows::store::Batch::new(),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    })
}

/// The one function in the crate that applies a change of rows (steps a to h of the brief).
fn land(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Option<Id>,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, request, Said::default(), false, None)
        .map(|(done, _)| done)
}

/// The basis the next commit of `call` that ends in `end` stamps its rows with (the id of its receipt): for a row
/// the Gate writes in that same commit that names the commit's own rows (a told mark, need G2).
pub(crate) fn basis_of_next(gate: &Gate, call: &crate::types::CallId, end: ReceiptEnd) -> Id {
    receipt::receipt_id(&gate.store.snapshot(), &gate.machine, call, end).0
}

fn land_with_outcomes(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Option<Id>,
    said: Said,
    plain: bool,
    measure_ctx: Option<run_measure::CallContext>,
) -> Result<(CommitDone, Vec<FoldOutcome>), Refusal> {
    // The Gate's own steps read every row, of any kind (store's notes: `snapshot()` stays raw).
    let before = gate.store.snapshot();
    if gate.folded.store_seq != before.seq() {
        return Err(Refusal::new(
            crate::words::STALE,
            "the folded state is behind the store; fold before a commit",
        ));
    }
    let closing = matches!(plan.end, ReceiptEnd::Refused | ReceiptEnd::Dropped);
    let with_receipt = !is_joining_first_commit(&plan);
    let from_reserve = commit_from_reserve(gate, &before, &plan);
    // TRIAL[gate-g5-11]: one Batch holds the body's rows and the Gate's own alike, so "nothing of the act's batch" on a refusal rests on the plan's maker; the door checks the rest.
    if closing && (!plan.acts.is_empty() || !plan.arrived.is_empty() || plan.keep_answer.is_some())
    {
        return Err(Refusal::new(
            words::REFUSAL_WITH_EFFECT,
            "a refusal or a drop carries no signed act, no arriving row and no answer to keep",
        ));
    }

    // a. The stamp. The Gate is the one writer and holds `&mut Gate`, so the next commit's number
    // is known before the commit; the receipt's id is made from it.
    let seq = before.seq() + 1;
    let receipt_id = receipt::receipt_id(&before, &gate.machine, &plan.header.call, plan.end);
    let stamp = Stamp {
        who: plan.header.actor.id,
        when: times.recording,
        basis: receipt_id.0,
        machine: gate.machine,
    };

    // c. The signed acts, folded as ONE run in the plan's order: each on the log and the state the
    // ones before it leave (G4's overlay), so a chain made in one commit counts whole (g5-1, g6-14).
    let arrived_acts = plan.end == ReceiptEnd::Received;
    // With no signed acts only the sequence advances. Do not copy all the authority
    // tables just to write that number.
    let mut folded = None;
    let mut batch = core_rows::store::Batch::new();
    let mut appended = Vec::new();
    let mut outcomes = Vec::with_capacity(plan.acts.len());
    if !plan.acts.is_empty() {
        let read = ReadState {
            snapshot: before.clone(),
            folded: gate.folded.clone(),
            tables: gate.tables.clone(),
            verbs: gate.verbs.clone(),
            copy: gate.copy,
            machine: gate.machine,
            times,
        };
        let steps = gate.with_mldsa87(|| crate::fold::fold_run(&read, &plan.acts))?;
        if !arrived_acts {
            // An act made here that does not count refuses the plan with the rule's own word: it
            // would land "applied" while the log says it counts for nothing (NOTES-G6-CALL, 7).
            let of = steps.len();
            if let Some((n, (step, act))) = steps
                .iter()
                .zip(&plan.acts)
                .enumerate()
                .find(|(_, (s, _))| !matches!(s.outcome, FoldOutcome::Counted | FoldOutcome::Known))
            {
                return Err(not_counted(step, act, n, of));
            }
        }
        // CHOICE[C25]: only acts made here are subject to VA-3.
        if !arrived_acts {
            let after = steps.last().map_or(&gate.folded, |step| &step.next);
            crate::fold::check_ways_remain(&gate.folded, after)?;
        }
        for (step, act) in steps.into_iter().zip(&plan.acts) {
            folded = Some(step.next);
            outcomes.push(step.outcome);
            if step.outcome != FoldOutcome::Known {
                appended.push(act.id());
            }
            batch = batch.and(step.batch);
        }
    }
    // The plan's own batch after the fold's rows: what it writes is made on the state the acts
    // leave (the rooting's seal of a project over the fold's views of it), and every expectation is
    // checked against the store before the commit whatever the order of the ops.
    let links = crate::meter::transition(gate, &before, &plan, receipt_id, times)?;
    let mut batch = batch.and(plan.batch).and(links);
    if plan.end == ReceiptEnd::Held
        && let Some((call, draft)) = gate.pending_hold_cut.take()
    {
        if call == plan.header.call {
            let key = draft.key.clone();
            batch = batch
                .expect(key, core_rows::store::Expected::Absent)
                .put(draft);
        }
    }
    let budgets = crate::budget::changes(
        gate,
        &before,
        &plan.header,
        &batch,
        &plan.arrived,
        receipt_id,
        times,
    )?;
    batch = batch.and(budgets);

    // GA-2, the part this door can carry: the Grants the act runs under still stand in the folded
    // state as this commit leaves it (a take-back folded since the call, or in this very plan).
    // The rest of the judgement (role table, Settings, lifetimes) is `call.rs`'s, again, just before.
    if matches!(plan.end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten) {
        power_still_stands(folded.as_ref().unwrap_or(&gate.folded), &plan.header.under)?;
    }

    // b. The check of a row's writer against the stamp (memory-1); the checks of a body's tables
    // ran before the plan was made (`check_batch`).
    check::check_writers(&before, &batch, &stamp.who)?;

    // f. What a changed key's hook owes: for the batch, the fold's views and the arriving rows.
    let owed = hook::owed(
        &before,
        &gate.tables,
        &batch,
        &plan.arrived,
        times.recording,
    )?;
    batch = batch.and(owed);
    // Need MQ-N2: an erase in this commit, or one that arrives with it, ends a pack's open work about the erased rows
    // and takes the input of its ended work (Run's index).
    let erased = erased_rows(&batch, &plan.arrived);
    let erased_work = erased_work(&before, &crate::open::run_here(gate, times), &erased)?;
    batch = batch.and(erased_work);
    // A layout kept for a dispatch child goes with the child's agent and with whom it was made from.
    let erased_layouts = crate::call::run_cut::layout::erased_with(&before, &erased);
    batch = batch.and(erased_layouts);
    // The one copy of a fork's change goes with the prompt, a version, the caller or the agent it was made from.
    let erased_changes = crate::call::run_cut::spawn::forks::erased_with(&before, &erased);
    batch = batch.and(erased_changes);
    if !erased.is_empty() {
        // The short numbers leave with the erased objects, not with an ordinary delete.
        let erased_numbers = crate::kinds::model_numbers::erased_with(gate, &before, &erased);
        batch = batch.and(erased_numbers);
        // An erase takes every concurrent version beside and version vector of each erased row (and any version beside derived from one).
        let already_deleted: std::collections::BTreeSet<RowKey> = batch
            .wants
            .iter()
            .filter_map(|w| match w {
                Want::Delete(k) => Some(k.clone()),
                _ => None,
            })
            .collect();
        let erased_versions =
            core_replica::versions_beside::erased_with(&before, &erased, &already_deleted);
        batch = batch.and(erased_versions);
    }
    // Objective 52: the last use of a row this commit erases or deletes goes with it, in the same commit; its use that
    // waits in memory goes once the commit landed.
    let (uses_gone, gone) = crate::tier_of::gone_with(&before, &batch, &plan.arrived, &erased);
    batch = batch.and(uses_gone);
    // Need G80: the values at a row of a keyed kind leave in the commit by which the row leaves.
    let leaving = hook::values_leaving(&before, &gate.tables, &batch, &plan.arrived);
    batch = batch.and(leaving);
    // Need G81: what is armed about a row ends in the commit by which the row leaves.
    let disarmed = crate::call::arming::disarmed_with(
        &before,
        &gate.tables,
        &batch,
        &plan.arrived,
        times.recording,
    );
    batch = batch.and(disarmed);
    // What a redaction owes the acts that are held or wait on this machine (the packs' need TAG-N8).
    let swept = crate::call::owed_by_a_redaction(&before, &batch, &plan.arrived);
    batch = batch.and(swept);
    // Scrub local opening requester_reason whenever a person is erased/removed or an opening ask closes.
    let scrubbed = scrub_opening_reservations(&before, &plan.acts, &batch, &plan.arrived);
    batch = batch.and(scrubbed);
    // The short numbers of what the rows put here name: given in this commit, or owed to the tick where it cannot give
    // them. They are the Gate's own upkeep and no part of the act's batch: under the machine's name, and with no say in
    // the stamp's moment below, for every numbering writes the high water again, and which row of the numbers stands is
    // told by no later stamp (`receive::model_ids`).
    let numbers =
        crate::tick::model_ids::given_or_owed(gate, &before, &batch, &plan.arrived, plan.end);

    // e. The key of the call.
    if let Some(request) = request {
        let keep = plan.keep_answer.clone();
        batch = batch.and(call_key::rows(
            &before,
            &plan.header,
            plan.end,
            request,
            receipt_id,
            seq,
            keep,
        )?);
    }

    // g. The clears first (a clear is checked against the moment being built: store's notes), then
    // the arriving rows with their own stamps, then this act's rows under its stamp.
    let mut ops: Vec<Op> = plan
        .clear
        .iter()
        .map(|m| Op::Clear {
            work: m.work.clone(),
            key: m.key.clone(),
            token: m.token,
        })
        .collect();
    ops.extend(plan.arrived);
    // The stamp's moment, raised for the whole batch whatever door made it (an act, a tick, an open, an arrival): past
    // a delete mark ordered by stamps at a key it puts under and past the row held there (need ART-N5,
    // `core_replica::stamp_from`), so a row written again after its delete is not taken away on any machine.
    let mut stamp_when =
        core_replica::stamp_from(&before, &gate.tables.kinds, &batch, times.recording);
    stamp_when = proved_catalogue_stamp_floor(&before, &batch, stamp_when);
    if plan.header.verb == crate::core_body::part_a::memory::OPEN_HELD
        || plan.header.verb == crate::core_body::part_b::replica_versions::SETTLE_VERSIONS
    {
        for op in &ops {
            if let Op::Put { row, .. } = op {
                stamp_when = stamp_when.max(row.stamp.when);
            }
        }
        for want in &batch.wants {
            if let Want::Put(draft) = want
                && draft.key.table == core_memory::index::TABLE_TEXT
                && let Some(row_key) = core_memory::index::decode_row_key(&draft.key.key)
            {
                if let Some(src) = before.get(&row_key) {
                    stamp_when = stamp_when.max(src.stamp.when);
                }
                if row_key.table == core_memory::TABLE_ENTITY
                    && let Some(id) = Id::from_stored(&row_key.key).map(core_memory::EntityId)
                {
                    for (_, drow) in entity_all_document_rows(&before, id) {
                        stamp_when = stamp_when.max(drow.stamp.when);
                    }
                }
            }
        }
    }
    let stamp = Stamp {
        when: stamp_when,
        ..stamp
    };
    // Local `BothStand` version-vector upkeep beside `stamp_from`, so an act, a tick and an arrival stay alike.
    let local_versions = core_replica::versions_beside::for_local_commit(
        &before,
        &gate.tables.kinds,
        &batch,
        &ops,
        plan.end == ReceiptEnd::Received,
        &stamp,
    );
    batch = batch.and(local_versions);
    // The moment and the basis of the numbers are the receipt's: by them another copy proves them. They lie before the
    // act's own rows, for from `stamped_start` on is what the act wrote: its measure is taken over that alone.
    let who = gate.machine;
    let numbered = Change::from_batch(numbers, &Stamp { who, ..stamp });
    ops.extend(numbered.ops);
    let stamped = Change::from_batch(batch, &stamp);
    let stamped_start = ops.len();
    ops.extend(stamped.ops);
    let mut expects = stamped.expects;
    expects.extend(numbered.expects);
    let text_witness_ops = commit_text_witness_ops(
        &before,
        &gate.tables.kinds,
        gate.machine,
        &plan.header.verb,
        plan.end,
        with_receipt,
        &stamp,
        &ops,
        stamped_start,
    );
    let proved_catalogue_ops = commit_proved_catalogue_ops(
        &before,
        folded.as_ref().unwrap_or(&gate.folded),
        &plan.header.verb,
        plan.end,
        &stamp,
        &ops,
        stamped_start,
    );

    // d. The receipt: the keys the change puts or deletes and the acts appended, never a row's content. It is
    // stored as a head and lines (card T21): the head at the act's place, each line at its row's place.
    let changed = receipt::changed(&before, &ops);
    let receipt = Receipt {
        id: receipt_id,
        call: plan.header.call,
        verb: plan.header.verb.clone(),
        actor: plan.header.actor,
        for_whom: plan.header.for_whom,
        place: plan.header.place,
        at: stamp.when,
        machine: gate.machine,
        under: plan.header.under.clone(),
        end: plan.end,
        word: plan.word.clone(),
        changed: changed.iter().map(|c| c.key.clone()).collect(),
        acts: appended,
        outer: match &plan.header.origin {
            Origin::Nested { outer, .. } => Some(*outer),
            _ => None,
        },
        proved: plan.header.proved.map(|how| how.says().to_string()),
        made_with: said.made_with,
        carried: match &plan.header.origin {
            Origin::Nested { carried, .. } => carried.clone(),
            _ => None,
        },
        cost: said.cost,
        partial: said.partial,
        versions_beside: Vec::new(),
    };
    // A plain read leaves no receipt (DESIGN.md part 5; row plain-reads-leave-no-signed-receipt): when this commit
    // would hold the receipt alone, no row is stored, nothing is signed and no commit is made. A row beside the
    // receipt, and the record of a read of this call that left the vault, keep it: no change and no leaving is
    // without its receipt (GA-1). That record is looked for by its key, so one whose body does not read back counts.
    let of_call = plan.header.call.0.to_stored();
    let leaves_nothing = plain
        && ops.is_empty()
        && before
            .scan(&crate::kinds::TABLE_READ_LEFT, &of_call)
            .is_empty();
    let with_receipt = with_receipt && !leaves_nothing;
    let ops_before_receipt = ops.len();
    let mut has_signature = false;
    if with_receipt {
        let rows = receipt::rows(&receipt, &changed, &stamp, &gate.tables.kinds);
        expects.push(Expectation {
            key: rows[0].0.clone(),
            is: Expected::Absent,
        });
        ops.extend(rows.into_iter().map(|(key, row)| Op::Put { key, row }));
        // The owner's ruling ENC-SWITCH-SIGNATURES: the machine signs the receipt's head with its own key, Ed25519 +
        // ML-DSA-87 (a receipt names the machine; `receipt::sign_receipt` signs only with that machine's key).
        // The key is the one this machine made before its first commit, and on a machine that joined later (it has
        // no such row: it made its key when it answered its pairing) the key Machine's record names for it.
        let of_the_record = || {
            gate.folded
                .machine
                .record(&core_machine::MachineId(gate.machine))
                .map(|record| record.key)
        };
        let machine_key = crate::open::read_machine_key(&before)
            .or_else(of_the_record)
            .map(|key| core_secret::KeyHandle(key.id()))
            .filter(|key| gate.keystore.holds(key));
        // The signature binds the lines that travel to the head (card T21): what every machine is sent.
        let travelling = receipt::travelling_lines_of(&receipt, &changed, &gate.tables.kinds);
        let signed = machine_key
            .map(|key| receipt::signature_rows(&receipt, &travelling, &gate.keystore, &key, &stamp))
            .unwrap_or_default();
        has_signature = !signed.is_empty();
        ops.extend(signed.into_iter().map(|(key, row)| Op::Put { key, row }));
    }

    // Stamp Gate-local receipt measurements inside this commit, after receipt lines & signature so
    // measurement adds no world-visible line, never flips Did::Read to Did::Act, and never vetoes.
    let run_measure_ops = run_measure::commit_ops(
        gate,
        &before,
        &plan.header,
        plan.end,
        &plan.acts,
        &plan.clear,
        &ops[..ops_before_receipt],
        stamped_start,
        &receipt,
        with_receipt,
        has_signature,
        &stamp,
        measure_ctx,
    );
    ops.extend(run_measure_ops);
    ops.extend(text_witness_ops);
    ops.extend(proved_catalogue_ops);
    let vectors_owed: Vec<Vec<u8>> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Owe { work, key } if *work == core_memory::index::WORK_VECTOR => Some(key.clone()),
            _ => None,
        })
        .collect();
    // What this commit was planned on was read whole: a page that could not be read ends it here, nothing written.
    nothing_unread(gate)?;
    // The step profile: the write path carries the handle of the host's call this commit is for.
    let steps = gate.steps_of(&plan.header.call);
    let landed = if leaves_nothing {
        debug_assert!(ops.is_empty(), "a row beside a receipt that is not kept");
        gate.writer
            .apply_nothing(&expects, before.seq(), steps.as_ref())
    } else {
        gate.writer.handle.carry_steps(steps);
        // A plain read's commit may wait for the disk, and so may that of an act of a line of calls that is done and
        // appends no signed act: each is checked on these final ops (`read_wait`).
        let read = plain.then_some((&receipt.id, &plan.header.call));
        let rows_alone = plan.end == ReceiptEnd::Applied && plan.acts.is_empty();
        gate.writer
            .apply(Change { expects, ops }, read, rows_alone, from_reserve)
    };
    match landed {
        Ok(committed) => {
            if leaves_nothing {
                gate.reads_answered.keep(plan.header.call, times.authority);
            }
            // h. Only now does the live folded state move.
            if let Some(next) = folded {
                gate.folded = next;
            }
            gate.folded.store_seq = committed.seq;
            gate.index_embedder.owed.extend(vectors_owed);
            crate::tier_of::forget(gate, &gone);
            let done = CommitDone { committed, receipt };
            if changed_under(&done, &SETTING) {
                relax_store(gate);
                compress_store(gate, gate.machine);
                size_store(gate, gate.machine);
                sync_mldsa87_provider(gate, gate.machine);
            }
            Ok((done, outcomes))
        }
        Err(refusal) if refusal.word == core_rows::store::words::STALE => {
            if plan.end == ReceiptEnd::Applied {
                // The row "go, apply the body's batch: stale" of step 3, 1.17.
                GATE_LIFE.go(ActState::Go, ActMove::ApplyBatch, ActState::Stale)?;
            }
            Err(Refusal::new(crate::words::STALE, refusal.why))
        }
        Err(refusal) => Err(refusal),
    }
}

/// True when `plan` belongs to an erase or its sweep (or a pure feed cursor ack) and therefore
/// draws from the Store's reserve so an erase completes at a full place.
fn commit_from_reserve(gate: &Gate, before: &dyn View, plan: &CommitPlan) -> bool {
    if gate.in_erase_sweep {
        return true;
    }
    let verb = &plan.header.verb;
    if *verb == crate::core_body::part_a::memory::ERASE
        || *verb == crate::core_body::part_a::memory::ERASE_PICKED
        || *verb == crate::core_body::part_a::memory::REDACT
        || *verb == core_memory::words::WORK_ERASE_PURGE
        || *verb == core_memory::words::WORK_ERASE_CARRY
        || *verb == crate::tick::JOB_ERASE_SWEEP
        || *verb == crate::kinds::WORK_REDACTION_SWEEP
        || *verb == core_secret::custody::WORK_RETIRE_KEYS
    {
        return true;
    }
    let is_erase_ask = |ask: &core_checkin::AskRow| {
        ask.act.class == core_checkin::classes::ERASE
            || crate::call::read_held(before, &crate::types::HeldId(ask.act.held_act))
                .is_some_and(|(held, _)| held.verb == crate::core_body::part_a::memory::REDACT)
    };
    if *verb == crate::core_body::part_b::checkin::ANSWER {
        return plan.batch.wants.iter().any(|want| {
            let Want::Put(d) = want else { return false };
            d.key.table == core_checkin::ask::TABLE_ASK
                && postcard::from_bytes::<core_checkin::AskRow>(&d.body)
                    .is_ok_and(|ask| is_erase_ask(&ask))
        });
    }
    if (*verb == core_checkin::WORK_NOTICE || *verb == core_checkin::WORK_SETTLED)
        && plan.batch.wants.is_empty()
        && plan.acts.is_empty()
        && !plan.clear.is_empty()
    {
        return plan.clear.iter().all(|marker| {
            Id::from_stored(&marker.key)
                .map(core_checkin::AskId)
                .and_then(|id| core_checkin::read_ask(before, id).ok())
                .is_some_and(|(ask, _)| {
                    is_erase_ask(&ask)
                        || ask.closed.as_ref()
                            == Some(&core_checkin::words::WITHDRAWN_HELD_ACT_DROPPED)
                })
        });
    }
    if matches!(plan.end, ReceiptEnd::Refused | ReceiptEnd::Dropped)
        && plan.acts.is_empty()
        && !plan.clear.is_empty()
        && plan.clear.iter().all(|marker| {
            marker.work == crate::kinds::WORK_INNER_DECIDED
                && Id::from_stored(&marker.key)
                    .map(crate::types::HeldId)
                    .and_then(|id| crate::call::read_waiting(before, &id))
                    .is_some_and(|(act, _)| {
                        act.inner_dropped.as_ref() == Some(&crate::effect::words::ENVELOPE_CHANGED)
                    })
        })
    {
        return true;
    }
    *verb == crate::tick::VERB_TICK && plan.batch.wants.is_empty() && plan.acts.is_empty()
}

/// True when the commit changed a row of a table under `prefix`: the one question the Gate's own steps ask of a
/// commit's whole receipt (the door: is a constraint of the Store changed; `call`: which parts to make again).
pub(crate) fn changed_under(done: &CommitDone, prefix: &Name) -> bool {
    done.receipt
        .changed
        .iter()
        .any(|key| key.table.is_under(prefix))
}

/// Setting's tables: a commit that changes a row of one may have changed a constraint of the Store.
const SETTING: Name = Name::new("setting");

/// Hands the Store the Gate's word on its two constraints of a write, the risky Settings
/// `core_store::KEY_REFUSE_A_STALE_CHANGE` and `core_store::KEY_REFUSE_A_TOKEN_USED_TWICE`, as they are in force at
/// the vault in the store as it stands: at `open`, and after every commit that changed a row of Setting's. A key
/// the tables do not declare and a value that cannot be read leave the constraint in force. Whether a second open
/// is refused is the policy of the open itself and is not read here.
// TRIAL[gate-store-second-open]: the third constraint is read before the Store is open, when no Setting can be read; `open` asks the strict open until a read-only start exists.
pub(crate) fn relax_store(gate: &mut Gate) {
    let view = gate.store.snapshot();
    let keys = &gate.tables.keys;
    let off = |key: &Name| {
        crate::tables::value_at_vault(&view, keys, key)
            == Some(core_decls::setting::Value::Bool(false))
    };
    let relaxed = core_store::Relaxed {
        second_reader: false,
        stale_change: off(&core_store::KEY_REFUSE_A_STALE_CHANGE),
        token_used_twice: off(&core_store::KEY_REFUSE_A_TOKEN_USED_TWICE),
    };
    gate.writer.handle.relax(relaxed);
}

/// Hands the Store the Gate's word on the Setting `store.compression`, as it is in force at `machine` (this one):
/// before the first record an `open` writes, and after every commit that changed a row of Setting's. The value
/// refuses nothing: one that cannot be read reads as the default, on.
pub(crate) fn compress_store(gate: &mut Gate, machine: Id) {
    let view = gate.store.snapshot();
    let on = crate::tables::compression_in_force(&view, &gate.tables.keys, machine);
    gate.writer.handle.keep_compressed(on);
}

/// Hands the Store the Gate's word on its two Settings of size, as they are in force at `machine` (this one): the
/// one number of memory (`store.memory_bytes`; by default a quarter of the memory the process may use, "free" for
/// every page) and the room (`store.room_bytes`; by default "free", the disk's own end). At `open`, and after every
/// commit that changed a row of Setting's. A value that cannot be read reads as the default.
pub(crate) fn size_store(gate: &mut Gate, machine: Id) {
    use crate::tables::{Bytes, bytes_in_force, keys};
    let view = gate.store.snapshot();
    let memory = match bytes_in_force(&view, &gate.tables.keys, &keys::MEMORY_BYTES, machine) {
        Bytes::Most(bytes) => Some(bytes),
        Bytes::Free => None,
        Bytes::Default => Some(memory_the_process_may_use() / 4),
    };
    let room = match bytes_in_force(&view, &gate.tables.keys, &keys::ROOM_BYTES, machine) {
        Bytes::Most(bytes) => Some(bytes),
        Bytes::Free | Bytes::Default => None,
    };
    drop(view);
    gate.writer.handle.hold_pages_under(memory);
    gate.writer.handle.keep_within_room(room);
}

/// The memory the process may use: the smaller of what its control group allows and of what the machine has, as
/// Linux tells them (`/sys/fs/cgroup/memory.max`, `MemTotal` of `/proc/meminfo`); 1 GiB where neither is told.
fn memory_the_process_may_use() -> u64 {
    const NOT_TOLD: u64 = 1 << 30;
    let told = |path: &str, begins: &str, unit: u64| {
        let text = std::fs::read_to_string(path).ok()?;
        let line = text.lines().find(|line| line.starts_with(begins))?;
        let digits = line[begins.len()..].trim().trim_end_matches("kB").trim();
        digits.parse::<u64>().ok().map(|n| n.saturating_mul(unit))
    };
    let group = told("/sys/fs/cgroup/memory.max", "", 1);
    let machine = told("/proc/meminfo", "MemTotal:", 1024);
    [group, machine]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(NOT_TOLD)
}

/// The names of the Store's files of pages are drawn here, by the Gate, and handed in: 16 bytes of
/// [`crate::open::fresh_bytes`] for each file (Secret's door to the machine's randomness). The Store draws none.
pub(crate) fn name_store_files(gate: &mut Gate) {
    let drawn = || {
        let fresh = crate::open::fresh_bytes(b"the name of a file of pages");
        let mut name = [0u8; 16];
        name.copy_from_slice(&fresh[..16]);
        name
    };
    gate.writer.handle.name_files_by(Box::new(drawn));
}

/// The ask before a commit and before an answer: a read of the Store's files that could not be given since the
/// last ask (a page that does not open) answered its reader as if nothing were there, so what was planned or is
/// about to be answered on it does not stand. Gives the Store's refusal (`store.damaged`) once for each such read.
/// An ask told `store.word_index_being_made` leaves with the word the mark that the word index is needed: the
/// mover's next step makes it again (`Gate::word_index_needed`).
pub(crate) fn nothing_unread(gate: &mut Gate) -> Result<(), Refusal> {
    let so_far = gate.store.unread_so_far();
    if so_far == gate.unread_asked {
        return Ok(());
    }
    let unread = gate.store.unread_since(gate.unread_asked);
    gate.unread_asked = so_far;
    let being_made = core_rows::store::words::WORD_INDEX_BEING_MADE;
    if unread.as_ref().is_some_and(|told| told.word == being_made) {
        gate.word_index_needed();
    }
    unread.map_or(Ok(()), Err)
}

/// Syncs this Gate's per-instance ML-DSA-87 provider from `machine.crypto.mldsa87_provider` at
/// `machine`: called at `open` and after every commit that changed a Setting row. Runs/reads only
/// the requested provider's KAT, updates ONLY `gate.mldsa87_status` and `gate.keystore`, and
/// never mutates process-global provider state.
pub(crate) fn sync_mldsa87_provider(gate: &mut Gate, machine: Id) {
    let view = gate.store.snapshot();
    let requested = crate::tables::mldsa87_provider_in_force(&view, &gate.tables.keys, machine);
    let status = core_secret::signing::select_mldsa87_provider(requested);
    gate.keystore.set_mldsa87_provider(status.serving);
    gate.mldsa87_status = status;
}

/// A Grant the folded state knows and holds as ended refuses the write (`gate.power_ended`). A
/// Grant it does not know (start C, a pass) is the judgement's to have found; the door cannot tell more.
// TRIAL[gate-g5-8]: GA-2 says the power is looked up again inside the commit; the Store's door takes a finished change and judges nothing, so only this check and row pins can be inside it.
pub(crate) fn power_still_stands(
    folded: &crate::folded::Folded,
    under: &[Id],
) -> Result<(), Refusal> {
    use core_grant::{GrantId, GrantState};
    for id in under {
        let grant = GrantId(*id);
        let state = folded
            .grant
            .grant(&grant)
            .map(|(_, s)| s)
            .or_else(|| folded.grant.own_data_grant(&grant).map(|(_, s)| s));
        if state == Some(GrantState::Ended) {
            return Err(Refusal::new(
                crate::words::POWER_ENDED,
                "a Grant the act runs under has ended",
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The Store's other writes, through the one handle (rule 1 of ARCHITECTURE-GATE.md)
// ---------------------------------------------------------------------------------------------

/// Hands the Store the table of kinds (ST-7), at `open` and after an install. A table that differs
/// is a commit of its own with no row of the vault in it, so the folded state, if it was current,
/// is current at the new number too.
pub(crate) fn set_kinds(gate: &mut Gate, kinds: &Register<KindDecl>) -> Result<Committed, Refusal> {
    let was_current = gate.folded.store_seq == gate.store.snapshot().seq();
    let committed = gate.writer.handle.set_kinds(kinds)?;
    if was_current {
        gate.folded.store_seq = committed.seq;
    }
    Ok(committed)
}

/// Drops the feed no reader needs any more (ST-8), at `tick`; `retention` is `feeds.retention`.
/// The feed after the commit a peer applied last is kept while the host's word of it moved within `retention`
/// ([`Gate::hold_feed_for`]).
pub(crate) fn prune_feed(
    gate: &mut Gate,
    now: core_rows::scope::Moment,
    retention: u64,
) -> Result<u64, Refusal> {
    let held = gate
        .feed_held
        .values()
        .filter(|(_, at)| now.0.saturating_sub(at.0) <= retention)
        .map(|(commit, _)| *commit)
        .min();
    gate.writer.handle.prune_feed_held(now, retention, held)
}

/// Compacts the log when it holds more than `limit` bytes (store's notes, second pass), at `tick`.
pub(crate) fn compact_when_larger(
    gate: &mut Gate,
    limit: u64,
) -> Result<Option<Compacted>, Refusal> {
    gate.writer.handle.compact_when_larger(limit)
}

/// The compaction of a sweep (after an erase, a redaction, a cleanup of rows the Gate kept): when it is done no
/// file of the Store holds an older version of a row (`WriteHandle::compact_leaving_no_older`).
// TRIAL[paged-erase-since]: the Store's door takes the commit at which an erase began (`compact_erasing`); the Gate hands the first commit, because a row redacted or deleted BEFORE its erase began has versions older than that commit, which a later one would leave in their file.
pub(crate) fn compact_leaving_no_older(gate: &mut Gate) -> Result<Option<Compacted>, Refusal> {
    gate.writer.handle.compact_leaving_no_older()
}

/// The tables in which the Gate keeps an act that is on its way: what it was asked, what it sends and what it is told.
const OF_ACTS_ON_THEIR_WAY: [Name; 5] = [
    crate::kinds::TABLE_CALL,
    crate::kinds::TABLE_HELD,
    crate::kinds::TABLE_INTENT,
    crate::kinds::TABLE_PAID_READ,
    crate::kinds::TABLE_WAITING,
];

/// The compaction after an answer that its verb keeps nowhere was handed over (`call::waiting::WaitingAct::handed`):
/// when it is done no file of the Store holds an older version of a row of [`OF_ACTS_ON_THEIR_WAY`], so what carried
/// the answer or its request is gone. It leaves a file with none of these as it is: a seat's turn hands over the answer
/// of each step of its model, and nobody at the host's door is answered while files are written again.
pub(crate) fn compact_after_hand_over(gate: &mut Gate) -> Result<Option<Compacted>, Refusal> {
    let handle = &mut gate.writer.handle;
    handle.compact_leaving_no_older_of(&OF_ACTS_ON_THEIR_WAY)
}

/// The tick's compaction: when the log holds more than the larger of `floor` (the Setting) and the last image's
/// bytes, so a compaction's bytes for each act stay flat as the vault grows.
/// The image is written beside the loop's thread (q178): a write that comes in meanwhile does not wait for it.
pub(crate) fn compact_past_image(
    gate: &mut Gate,
    floor: u64,
) -> Result<Option<Compacted>, Refusal> {
    gate.writer.handle.compact_past_image_beside(floor)
}

/// Keeps large bytes beside the rows before the commit that uses them. A batch cannot say that a
/// row uses them (store-10), so the plan's maker puts `Op::UseBlob` / `Op::DropBlob` in
/// `plan.arrived`, the one field of ops that are applied as they are.
// TRIAL[gate-g5-2]: CommitPlan has no field for UseBlob/DropBlob; they ride in `arrived`, which the receipt lists as changed only for Put and Delete.
/// Each call is one hold, which the holder (an act, a run of arriving rows) gives back with [`unstage_blob`] once.
pub(crate) fn stage_blob(gate: &mut Gate, bytes: &[u8]) -> Result<BlobHash, Refusal> {
    gate.writer.handle.stage_blob_until_taken_back(bytes)
}

/// Gives back one hold of [`stage_blob`]; the file goes when no hold stands and no row uses it (need G3).
pub(crate) fn unstage_blob(gate: &mut Gate, hash: &BlobHash) {
    // A file that cannot be removed now is removed at the next open, as every blob no row uses.
    let _ = gate.writer.handle.unstage_blob(hash);
}

/// The bytes of a staging of [`stage_blob`] whose hold is not given back, read whole; `None` for any other hash (need
/// G23: the code an act staged, handed to the host's runner). A read: it writes nothing, and it can NOT read bytes no
/// staging holds, also not bytes only a row uses.
pub(crate) fn staged_blob(gate: &Gate, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
    gate.writer.handle.staged_blob(hash)
}

/// Every row whose erase mark `batch` puts or `arrived` brings from another machine.
fn erased_rows(batch: &Batch, arrived: &[Op]) -> Vec<RowKey> {
    let erased_at = |key: &RowKey, body: &[u8]| {
        matches!(
            postcard::from_bytes::<core_memory::Mark>(body),
            Ok(core_memory::Mark::Erased { .. })
        )
        .then(|| core_memory::row_of_mark_key(key))
        .flatten()
    };
    let put = batch.wants.iter().filter_map(|w| match w {
        Want::Put(m) => erased_at(&m.key, &m.body),
        _ => None,
    });
    let came = arrived.iter().filter_map(|op| match op {
        Op::Put { key, row } => erased_at(key, &row.body),
        _ => None,
    });
    put.chain(came).collect()
}

/// Need MQ-N2: Run's batch that ends a pack's OPEN work and takes the key, bytes and left-over of its ENDED work
/// about every row of `erased` (`core_run::pack_work_erased`); empty when nothing is erased.
fn erased_work(
    before: &dyn View,
    here: &core_run::Here,
    erased: &[RowKey],
) -> Result<Batch, Refusal> {
    if erased.is_empty() {
        return Ok(Batch::new());
    }
    core_run::pack_work_erased(before, here, erased)
}

/// Scrubs local `gate.opening` reservations (clearing `requester_reason`) atomically in any commit
/// that erases a person (`EraseMark` on `TABLE_ENTITY`), removes a person (`people.person_put_out`
/// or `Standing::Out` person row), or closes a waiting opening ask without a go (withdrawal,
/// silence/let-go, replacement). Skips any `gate.opening` key already touched by `batch`.
fn scrub_opening_reservations(
    before: &dyn View,
    acts: &[SignedAct],
    batch: &Batch,
    arrived: &[Op],
) -> Batch {
    use core_people::PersonId;
    use std::collections::BTreeSet;

    let mut touched_opening: BTreeSet<RowKey> = batch
        .wants
        .iter()
        .filter_map(|w| match w {
            Want::Put(d) if d.key.table.as_str() == "gate.opening" => Some(d.key.clone()),
            Want::Delete(k) if k.table.as_str() == "gate.opening" => Some(k.clone()),
            _ => None,
        })
        .collect();
    for exp in &batch.expects {
        if exp.key.table.as_str() == "gate.opening" {
            touched_opening.insert(exp.key.clone());
        }
    }

    let mut people_to_erase: BTreeSet<PersonId> = BTreeSet::new();

    // 1. Erased entities in batch or arrived ops.
    let erased_entity_of = |key: &RowKey, body: &[u8]| {
        matches!(
            postcard::from_bytes::<core_memory::Mark>(body),
            Ok(core_memory::Mark::Erased { .. })
        )
        .then(|| core_memory::row_of_mark_key(key))
        .flatten()
        .filter(|row_key| row_key.table == core_rows::memory::TABLE_ENTITY)
        .and_then(|row_key| Id::from_stored(&row_key.key))
        .map(PersonId)
    };
    for want in &batch.wants {
        if let Want::Put(d) = want {
            if let Some(person) = erased_entity_of(&d.key, &d.body) {
                people_to_erase.insert(person);
            }
            if d.kind == core_people::person::KIND_PERSON
                && d.key.table == core_rows::memory::TABLE_ENTITY
                && let Ok(entity) = postcard::from_bytes::<core_rows::memory::EntityBody>(&d.body)
                && entity.kind == core_people::person::KIND_PERSON
                && entity.fields.get("standing").map(String::as_str) == Some("out")
                && let Some(id) = Id::from_stored(&d.key.key)
            {
                people_to_erase.insert(PersonId(id));
            }
        }
    }
    for op in arrived {
        if let Op::Put { key, row } = op
            && let Some(person) = erased_entity_of(key, &row.body)
        {
            people_to_erase.insert(person);
        }
    }
    // 2. Signed person put-out acts (local or arrived).
    for act in acts {
        if act.body.kind == core_people::acts::KIND_PERSON_PUT_OUT
            && let Ok(put_out) =
                postcard::from_bytes::<core_people::acts::PutOut>(&act.body.payload)
        {
            people_to_erase.insert(put_out.person);
        }
    }

    let mut out = Batch::new();
    let mut append_untouched = |candidate: Batch, out: &mut Batch| {
        let mut keys_kept = BTreeSet::new();
        for want in candidate.wants {
            match want {
                Want::Put(d) => {
                    if touched_opening.insert(d.key.clone()) {
                        keys_kept.insert(d.key.clone());
                        out.wants.push(Want::Put(d));
                    }
                }
                Want::Delete(k) => {
                    if touched_opening.insert(k.clone()) {
                        keys_kept.insert(k.clone());
                        out.wants.push(Want::Delete(k));
                    }
                }
                Want::Owe { work, key } => {
                    out.wants.push(Want::Owe { work, key });
                }
            }
        }
        for exp in candidate.expects {
            if keys_kept.contains(&exp.key) {
                out.expects.push(exp);
            }
        }
    };

    for person in people_to_erase {
        if let Ok(scrub) = crate::kinds::opening::erase(before, person) {
            append_untouched(scrub, &mut out);
        }
    }

    // 3. Opening asks transitioning directly to closed states without a go (withdraw / let-go / replaced).
    for want in &batch.wants {
        let Want::Put(d) = want else { continue };
        if d.key.table != core_checkin::ask::TABLE_ASK {
            continue;
        }
        let Ok(ask) = postcard::from_bytes::<core_checkin::AskRow>(&d.body) else {
            continue;
        };
        if !core_checkin::ask::opening::is_opening(&ask)
            || ask.state.is_waiting()
            || matches!(ask.state, core_checkin::AskState::Answered)
        {
            continue;
        }
        let held_id = crate::types::HeldId(ask.act.held_act);
        if let Some((held, _)) = crate::call::read_held(before, &held_id) {
            let release = crate::call::opening::release_if_held(before, &held);
            append_untouched(release, &mut out);
            let clear_batch = crate::call::pack_batch_once::clear_record(before, &held.id);
            append_untouched(clear_batch, &mut out);
        }
    }

    out
}

const TEXT_WITNESS_PREFIX: &[u8] = b"index.text_witness:";

/// Gate-local key holding the durable [`crate::TextRevisionWitness`] for one `TABLE_TEXT` row.
pub(crate) fn text_witness_key(encoded_row_key: &[u8]) -> RowKey {
    let mut key = Vec::with_capacity(TEXT_WITNESS_PREFIX.len() + encoded_row_key.len());
    key.extend_from_slice(TEXT_WITNESS_PREFIX);
    key.extend_from_slice(encoded_row_key);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

/// Reads the durable [`crate::TextRevisionWitness`] stored under `TABLE_LOCAL`, when present and
/// well-formed.
pub(crate) fn read_text_revision_witness(
    view: &dyn View,
    encoded_row_key: &[u8],
) -> Option<crate::TextRevisionWitness> {
    view.get(&text_witness_key(encoded_row_key))?.read()
}

pub(crate) fn is_deferred_index_verb(verb: &Name) -> bool {
    *verb == core_memory::index::WORK_INDEX_OWED
        || *verb == core_replica::WORK_INDEX_ARRIVAL
        || *verb == core_replica::copies::WORK_INDEX_OWED
}

pub(crate) fn is_entity_doc_change(key: &RowKey, entity: core_memory::EntityId) -> bool {
    core_memory::keys::entity_of_document_key(key) == Some(entity)
        || core_memory::keys::row_of_mark_key(key)
            .and_then(|r| core_memory::keys::entity_of_document_key(&r))
            == Some(entity)
}

pub(crate) fn entity_all_document_rows(
    view: &dyn View,
    id: core_memory::EntityId,
) -> Vec<(RowKey, core_rows::store::Row)> {
    view.scan(&core_memory::shapes::TABLE_DOCUMENT, &id.0.to_stored())
        .into_iter()
        .map(|(k, row)| (RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k), row))
        .collect()
}

pub(crate) fn entity_document_rows(
    view: &dyn View,
    id: core_memory::EntityId,
) -> Vec<(RowKey, core_rows::store::Row)> {
    use core_memory::stored::Body as _;
    entity_all_document_rows(view, id)
        .into_iter()
        .filter(|(key, row)| {
            core_memory::keys::document_key_parts(key)
                .is_some_and(|_| row.body::<core_memory::shapes::DocumentEdit>().is_some())
                || core_memory::text_ops::op_of_key(key).is_some()
                || core_memory::layout_ops::layout_op_of_key(key).is_some()
        })
        .collect()
}

pub(crate) fn entity_docs_not_newer(
    view: &dyn View,
    id: core_memory::EntityId,
    text_when: core_rows::scope::Moment,
) -> bool {
    entity_all_document_rows(view, id)
        .into_iter()
        .all(|(_, doc_row)| doc_row.stamp.when <= text_when)
}

/// Captures the exact cryptographic revision tuple of `text_row`, `source_row`, its side rows, and
/// (for `TABLE_ENTITY`) every document row and its side rows in `view`.
pub(crate) fn snapshot_revision_witness(
    view: &dyn View,
    row: &RowKey,
    text_row: &core_rows::store::Row,
    source_row: &core_rows::store::Row,
) -> Option<crate::TextRevisionWitness> {
    use core_memory::keys::{archive_key_of, lineage_key, mark_key_of};
    let entity_docs = if row.table == core_memory::TABLE_ENTITY {
        let id = Id::from_stored(&row.key).map(core_memory::EntityId)?;
        let mut docs: Vec<crate::DocRevisionWitness> = entity_all_document_rows(view, id)
            .into_iter()
            .map(|(doc_key, doc_row)| crate::DocRevisionWitness {
                row_version: doc_row.version(),
                lineage_version: view.get(&lineage_key(&doc_key)).map(|r| r.version()),
                mark_version: view.get(&mark_key_of(&doc_key)).map(|r| r.version()),
                archive_version: view.get(&archive_key_of(&doc_key)).map(|r| r.version()),
                key: doc_key.key,
            })
            .collect();
        docs.sort_by(|a, b| a.key.cmp(&b.key));
        docs
    } else {
        Vec::new()
    };
    Some(crate::TextRevisionWitness {
        text_version: text_row.version(),
        source_version: source_row.version(),
        lineage_version: view.get(&lineage_key(row)).map(|r| r.version()),
        mark_version: view.get(&mark_key_of(row)).map(|r| r.version()),
        archive_version: view.get(&archive_key_of(row)).map(|r| r.version()),
        entity_docs,
    })
}

pub(crate) fn live_source_row_in_view(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    row: &RowKey,
    text_row: &core_rows::store::Row,
    text_entry: &core_memory::index::TextEntry,
) -> Option<core_rows::store::Row> {
    if text_entry.of.row != *row
        || text_entry.fingerprint != core_memory::index::text_fingerprint(&text_entry.text)
        || row.table.is_under(&core_memory::index::INDEX_PREFIX)
        || core_memory::keys::row_of_side_key(row).is_some()
    {
        return None;
    }
    let source_row = view.get(row)?;
    if core_memory::presence(view, row) != Some(core_memory::PresenceState::Shown) {
        return None;
    }
    let kind = kinds.get(&source_row.kind)?;
    if !core_memory::enters_shared_index(kind) || !kind.indexed.vector {
        return None;
    }
    let same_meta = text_entry.of.place == source_row.place
        && text_row.place == source_row.place
        && text_entry.of.written == source_row.stamp.when
        && text_row.stamp.when >= source_row.stamp.when;
    same_meta.then_some(source_row)
}

pub(crate) fn matches_live_content(
    view: &dyn View,
    row: &RowKey,
    source_row: &core_rows::store::Row,
    text_row: &core_rows::store::Row,
    text_entry: &core_memory::index::TextEntry,
) -> bool {
    use core_memory::stored::Body as _;
    if row.table == core_memory::shapes::TABLE_RECORD {
        let Some(body) = source_row.body::<core_memory::shapes::RecordBody>() else {
            return false;
        };
        body.text == text_entry.text
            && body.level == text_entry.of.level
            && lineage_marks_of_view(view, row).is_some_and(|m| m == text_entry.of.sources)
    } else if row.table == core_memory::shapes::TABLE_CLAIM {
        let Some(body) = source_row.body::<core_memory::shapes::ClaimBody>() else {
            return false;
        };
        body.approval == core_memory::ApprovalState::Approved
            && body.value == text_entry.text
            && body.level == text_entry.of.level
            && lineage_marks_of_view(view, row).is_some_and(|m| m == text_entry.of.sources)
    } else if row.table == core_memory::TABLE_ENTITY {
        matches_live_entity_in_view(view, row, source_row, text_entry)
    } else {
        text_row.stamp == source_row.stamp
            && lineage_marks_of_view(view, row).is_some_and(|m| m == text_entry.of.sources)
    }
}

fn matches_live_entity_in_view(
    view: &dyn View,
    row: &RowKey,
    source_row: &core_rows::store::Row,
    text_entry: &core_memory::index::TextEntry,
) -> bool {
    use core_memory::stored::Body as _;
    let Some(body) = source_row.body::<core_memory::EntityBody>() else {
        return false;
    };
    let Some(id) = Id::from_stored(&row.key).map(core_memory::EntityId) else {
        return false;
    };
    if body.level != text_entry.of.level {
        return false;
    }
    if entity_live_text_in_view(view, id, &body) != text_entry.text {
        return false;
    }
    entity_live_sources_in_view(view, row, id, body.level)
        .is_some_and(|m| m == text_entry.of.sources)
}

fn entity_live_text_in_view(
    view: &dyn View,
    id: core_memory::EntityId,
    body: &core_memory::EntityBody,
) -> String {
    core_memory::indexing::entity_words(body, [core_memory::moves::document_text(view, id)])
}

fn entity_live_sources_in_view(
    view: &dyn View,
    row: &RowKey,
    id: core_memory::EntityId,
    level: u8,
) -> Option<Vec<core_memory::SourceMark>> {
    let mut marks: std::collections::BTreeSet<core_memory::SourceMark> =
        lineage_marks_of_view(view, row)?.into_iter().collect();
    for (doc_key, doc_row) in entity_document_rows(view, id) {
        marks.insert(core_memory::SourceMark::Seen {
            place: doc_row.place,
            written: doc_row.stamp.when,
            level,
        });
        marks.extend(lineage_marks_of_view(view, &doc_key)?);
    }
    Some(marks.into_iter().collect())
}

fn lineage_marks_of_view(view: &dyn View, row: &RowKey) -> Option<Vec<core_memory::SourceMark>> {
    match core_memory::lineage_held(view, row) {
        core_memory::Held::Ground => Some(Vec::new()),
        core_memory::Held::Lineage(lin) if lin.sealed.is_none() => Some(lin.marks()),
        core_memory::Held::Lineage(_) | core_memory::Held::Unreadable => None,
    }
}

struct CommitOverlay<'a> {
    before: &'a dyn View,
    staged: std::collections::BTreeMap<RowKey, Option<core_rows::store::Row>>,
}

impl View for CommitOverlay<'_> {
    fn get(&self, key: &RowKey) -> Option<core_rows::store::Row> {
        match self.staged.get(key) {
            Some(row) => row.clone(),
            None => self.before.get(key),
        }
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        let mut out: std::collections::BTreeMap<Vec<u8>, core_rows::store::Row> =
            self.before.scan(table, prefix).into_iter().collect();
        for (key, row) in &self.staged {
            if key.table == *table && key.key.starts_with(prefix) {
                match row {
                    Some(r) => {
                        out.insert(key.key.clone(), r.clone());
                    }
                    None => {
                        out.remove(&key.key);
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    fn seq(&self) -> u64 {
        self.before.seq() + 1
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_proves_text_witness(
    after: &dyn View,
    machine: Id,
    verb: &Name,
    end: ReceiptEnd,
    row: &RowKey,
    source_row: &core_rows::store::Row,
    text_row: &core_rows::store::Row,
    actually_changed: &std::collections::BTreeSet<RowKey>,
    last_put_from_stamped: &std::collections::BTreeSet<RowKey>,
) -> bool {
    let entity_id = if row.table == core_memory::TABLE_ENTITY {
        let Some(id) = Id::from_stored(&row.key).map(core_memory::EntityId) else {
            return false;
        };
        if !entity_docs_not_newer(after, id, text_row.stamp.when) {
            return false;
        }
        Some(id)
    } else {
        None
    };

    if (*verb == crate::core_body::part_a::memory::OPEN_HELD
        || *verb == crate::core_body::part_b::replica_versions::SETTLE_VERSIONS)
        && end == ReceiptEnd::Applied
    {
        let opened_in_commit = actually_changed.contains(row)
            || entity_id
                .is_some_and(|id| actually_changed.iter().any(|k| is_entity_doc_change(k, id)))
            || actually_changed
                .iter()
                .any(|k| core_memory::keys::row_of_side_key(k).as_ref() == Some(row));
        let basis_matches_or_older = if actually_changed.contains(row) {
            source_row.stamp.basis == text_row.stamp.basis && source_row.stamp.machine == machine
        } else {
            true
        };
        return opened_in_commit
            && basis_matches_or_older
            && source_row.stamp.when <= text_row.stamp.when;
    }

    if text_row.stamp == source_row.stamp {
        return last_put_from_stamped.contains(row);
    }

    if let Some(id) = entity_id
        && !actually_changed.contains(row)
        && actually_changed.iter().any(|k| is_entity_doc_change(k, id))
    {
        return source_row.stamp.when <= text_row.stamp.when;
    }

    let arrived_in_text_commit = actually_changed.contains(row)
        || entity_id.is_some_and(|id| actually_changed.iter().any(|k| is_entity_doc_change(k, id)))
        || actually_changed
            .iter()
            .any(|k| core_memory::keys::row_of_side_key(k).as_ref() == Some(row));
    if arrived_in_text_commit {
        return end == ReceiptEnd::Received || source_row.stamp.machine != machine;
    }

    if is_deferred_index_verb(verb) && !actually_changed.contains(row) {
        return source_row.stamp.when <= text_row.stamp.when;
    }

    false
}

/// Raises `stamp_when` strictly past any Owner-proved `proved_catalogue/<pack>` stamp written in
/// `batch` (e.g. `settle_catalogue` storing an arriving `winner`) or held in `before` for any
/// `pack.catalogue/<pack>` written in `batch`, so local writes never stamp backwards behind a peer.
fn proved_catalogue_stamp_floor(
    before: &dyn View,
    batch: &Batch,
    mut stamp_when: core_rows::scope::Moment,
) -> core_rows::scope::Moment {
    let past = |m: core_rows::scope::Moment| core_rows::scope::Moment(m.0.saturating_add(1));
    for want in &batch.wants {
        let Want::Put(draft) = want else { continue };
        if crate::open::is_proved_catalogue_key(&draft.key) {
            if let Some(proved) = crate::open::decode_proved_catalogue_bytes(&draft.body) {
                stamp_when = stamp_when.max(past(proved.stamp.when));
            }
        } else if draft.key.table == core_pack::TABLE_CATALOGUE
            && let Ok(name) = std::str::from_utf8(&draft.key.key)
            && let Ok(pack) = Name::parse(name)
            && let Some(saved) = crate::open::read_proved_catalogue(before, &pack)
        {
            stamp_when = stamp_when.max(past(saved.stamp.when));
        }
    }
    stamp_when
}

/// Keeps Gate-local (`TABLE_LOCAL`) `proved_catalogue/<pack>` synchronized with local and received
/// mutations to `pack.catalogue` in a rooted vault: removes it on delete or once `pack.catalogue`
/// becomes directly Owner-proved again (e.g. `pack.accept_upgrade`), or updates it by projecting
/// replicated mutations (`switch_off`, `switch_on`, `remove`, proved `upgrade`/`record_verdict`)
/// onto the Owner-proved base row with the commit's final stamp (preserving PK-7).
fn commit_proved_catalogue_ops(
    before: &dyn View,
    folded: &crate::folded::Folded,
    verb: &Name,
    end: ReceiptEnd,
    stamp: &Stamp,
    ops: &[Op],
    stamped_start: usize,
) -> Vec<Op> {
    if !folded.rooted || *verb == crate::open::VERB_PACK_AUTO_LANDED {
        return Vec::new();
    }
    let mut proved_already_touched = std::collections::BTreeSet::new();
    for op in ops {
        match op {
            Op::Put { key, .. } | Op::Delete { key }
                if crate::open::is_proved_catalogue_key(key) =>
            {
                proved_already_touched.insert(key.clone());
            }
            _ => {}
        }
    }
    let scan_ops = if end == ReceiptEnd::Received {
        ops
    } else {
        &ops[stamped_start..]
    };
    let mut touched: std::collections::BTreeMap<RowKey, Option<&core_rows::store::Row>> =
        std::collections::BTreeMap::new();
    for op in scan_ops {
        match op {
            Op::Put { key, row } if key.table == core_pack::TABLE_CATALOGUE => {
                touched.insert(key.clone(), Some(row));
            }
            Op::Delete { key } if key.table == core_pack::TABLE_CATALOGUE => {
                touched.insert(key.clone(), None);
            }
            _ => {}
        }
    }
    if touched.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (key, final_op) in touched {
        let Some(pack) = std::str::from_utf8(&key.key)
            .ok()
            .and_then(|s| Name::parse(s).ok())
        else {
            continue;
        };
        let proved_key = crate::open::proved_catalogue_key(&pack);
        if proved_already_touched.contains(&proved_key) {
            continue;
        }
        let Some(row) = final_op else {
            if before.get(&proved_key).is_some() {
                out.push(Op::Delete { key: proved_key });
            }
            continue;
        };
        let Some(pins) = folded.pins.get(&pack) else {
            continue;
        };
        if core_pack::proved_by_installs(&key, row, pins) {
            if before.get(&proved_key).is_some() {
                out.push(Op::Delete { key: proved_key });
            }
            continue;
        }
        if end == ReceiptEnd::Received {
            continue;
        }
        let Some(saved) = crate::open::read_proved_catalogue(before, &pack) else {
            continue;
        };
        let previous = before.get(&key);
        if let Some(projected) =
            core_pack::project_auto_landed_commit(&key, previous.as_ref(), row, &saved, pins)
        {
            let draft = crate::open::proved_catalogue_draft(&pack, &projected);
            let local_row = core_rows::store::Row::new(draft.kind, draft.place, *stamp, draft.body);
            out.push(Op::Put {
                key: proved_key,
                row: local_row,
            });
        }
    }
    out
}

/// Builds Gate-local (`TABLE_LOCAL`) durable exact-revision witness puts/deletes to apply
/// atomically with `ops` whenever `TABLE_TEXT` is written/deleted or `WORK_VECTOR` is cleared on
/// an absent `TABLE_TEXT` entry.
#[allow(clippy::too_many_arguments)]
fn commit_text_witness_ops(
    before: &dyn View,
    kinds: &Register<KindDecl>,
    machine: Id,
    verb: &Name,
    end: ReceiptEnd,
    with_receipt: bool,
    stamp: &Stamp,
    ops: &[Op],
    stamped_start: usize,
) -> Vec<Op> {
    use core_memory::index::{
        TABLE_TEXT, TextEntry, WORK_VECTOR, decode_row_key, encode_row_key, text_key,
    };
    use core_memory::stored::Body as _;

    let relevant = ops.iter().any(|op| match op {
        Op::Put { key, .. } | Op::Delete { key } => key.table == TABLE_TEXT,
        Op::Clear { work, .. } => *work == WORK_VECTOR,
        _ => false,
    });
    if !relevant {
        return Vec::new();
    }

    let mut staged: std::collections::BTreeMap<RowKey, Option<core_rows::store::Row>> =
        std::collections::BTreeMap::new();
    let mut last_put_from_stamped: std::collections::BTreeSet<RowKey> =
        std::collections::BTreeSet::new();
    let mut touched_text: std::collections::BTreeSet<Vec<u8>> = std::collections::BTreeSet::new();
    let mut cleared_vector: std::collections::BTreeSet<Vec<u8>> = std::collections::BTreeSet::new();

    for (idx, op) in ops.iter().enumerate() {
        match op {
            Op::Put { key, row } => {
                if key.table == TABLE_TEXT {
                    touched_text.insert(key.key.clone());
                }
                staged.insert(key.clone(), Some(row.clone()));
                if idx >= stamped_start {
                    last_put_from_stamped.insert(key.clone());
                } else {
                    last_put_from_stamped.remove(key);
                }
            }
            Op::Delete { key } => {
                if key.table == TABLE_TEXT {
                    touched_text.insert(key.key.clone());
                }
                staged.insert(key.clone(), None);
                last_put_from_stamped.remove(key);
            }
            Op::Clear { work, key, .. } if *work == WORK_VECTOR => {
                cleared_vector.insert(key.clone());
            }
            _ => {}
        }
    }

    let actually_changed: std::collections::BTreeSet<RowKey> = staged
        .iter()
        .filter(|(k, v)| v.is_some() || before.get(k).is_some())
        .map(|(k, _)| k.clone())
        .collect();
    let after = CommitOverlay { before, staged };
    let mut out = Vec::new();

    for encoded in &touched_text {
        let wkey = text_witness_key(encoded);
        let tkey = text_key(encoded);
        let witness = after.get(&tkey).and_then(|text_row| {
            if !with_receipt {
                return None;
            }
            let row = decode_row_key(encoded).filter(|r| encode_row_key(r) == *encoded)?;
            let text_entry = text_row.body::<TextEntry>()?;
            let source_row = live_source_row_in_view(&after, kinds, &row, &text_row, &text_entry)?;
            if !matches_live_content(&after, &row, &source_row, &text_row, &text_entry) {
                return None;
            }
            if !commit_proves_text_witness(
                &after,
                machine,
                verb,
                end,
                &row,
                &source_row,
                &text_row,
                &actually_changed,
                &last_put_from_stamped,
            ) {
                return None;
            }
            snapshot_revision_witness(&after, &row, &text_row, &source_row)
        });
        match witness {
            Some(w) => {
                let body = postcard::to_allocvec(&w).expect("text revision witness encodes");
                out.push(Op::Put {
                    key: wkey,
                    row: core_rows::store::Row::new(
                        crate::kinds::KIND_LOCAL,
                        crate::open::vault_place(),
                        *stamp,
                        body,
                    ),
                });
            }
            None => {
                if before.get(&wkey).is_some() {
                    out.push(Op::Delete { key: wkey });
                }
            }
        }
    }

    for encoded in &cleared_vector {
        if touched_text.contains(encoded) {
            continue;
        }
        let wkey = text_witness_key(encoded);
        if after.get(&text_key(encoded)).is_none() && before.get(&wkey).is_some() {
            out.push(Op::Delete { key: wkey });
        }
    }

    out
}
