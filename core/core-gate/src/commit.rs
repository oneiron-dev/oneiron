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
//! - [`hook_rows`]`(view, tables, batch, now, zones)`: what a changed key's hook owes. The commit joins it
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
    AuthorizedPlaceOpening, BatchBuildError, BatchCodecError, BatchLeafInput, BatchMetadata,
    BatchPolicyEpoch, BatchPolicyHistory, BatchVerifyContext, BatchVerifyError,
    KIND_RECEIPT_PLACE_OPENING, KIND_RECEIPT_SIGNATURE, MixedReceiptVerdict, PendingProofReason,
    PinnedKeyRecord, PlaceOpening, ReceiptBatchBundle, ReceiptBatchHead, ReceiptBatchLeaf,
    ReceiptBatchProofRecord, ReceiptInclusionProof, ReceiptJudged, ReceiptProofState,
    ReceiptSignature, ReceiptWireVersion, SignedReceiptBatch, StoredReceiptProof,
    TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, TrustedPinDirectory, UnreceiptedReason,
    VerifiedBatchAttribution, batch_result_to_mixed_verdict, build_and_sign_receipt_batch,
    build_and_sign_receipt_batch_from, decode_stored_receipt_proof, encode_stored_receipt_proof,
    judge_receipt_history_entry, payload_commitment, read_receipt_signature,
    read_stored_receipt_proof, read_stored_receipt_proof_for_places, receipt_verdict,
    receipt_verdict_with_provider, sign_archival_slh_dsa_batch, sign_receipt,
    verify_batch_inclusion, verify_batch_inclusion_with_directory, verify_receipt,
    verify_receipt_with_provider, verify_stored_receipt_proof_bytes, verify_view_receipt_proof,
};
pub use receipt::{ReceiptLine, every_receipt, read_receipt, receipt_as_seen, receipt_key};
pub(crate) use receipt::{receipt_id, scrub_erased_receipt_openings};
pub use run_measure::{
    FlushReason, GroupCommitBatchMetrics, GroupCommitComparisonSummary, GroupCommitTelemetry,
    ProofBindingStatus, ProofStatus,
};

use crate::Gate;
use crate::fold::{FoldOutcome, FoldStep};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CommitDone, CommitPlan, Origin, ReadState, Receipt, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_rows::store::{
    Batch, BlobHash, Change, Committed, Expectation, Expected, KindDecl, Op, Row, RowKey, Stamp,
    View, Want,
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
    /// N4=B: group-commit or archival root signing failed; retryable under chosen policy with zero unsafe fallback.
    pub const RECEIPT_SIGN_RETRYABLE: Name = Name::new("gate.receipt_sign_retryable");
    /// N4=B: proof evidence was compacted under `explicit_unavailable` retention and is no longer available.
    pub const PROOF_UNAVAILABLE: Name = Name::new("gate.proof_unavailable");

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
            RECEIPT_SIGN_RETRYABLE,
            PROOF_UNAVAILABLE,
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
        PURPOSE_GROUP_COMMIT_PAYLOAD,
    ];
    all.extend(receipt::batch_purposes());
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
    /// Single-writer N4=B ordered group-commit queue, recovery index, archival state, and telemetry.
    pub(crate) group: GroupCommitState,
    /// Pure in-memory volatile presence/cursor lane (zero Store mutations).
    pub(crate) presence: EphemeralPresenceState,
}

impl Writer {
    pub fn new(handle: core_store::WriteHandle) -> Writer {
        Writer {
            handle,
            last: None,
            line: false,
            group: GroupCommitState::new(),
            presence: EphemeralPresenceState::new(),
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
    land_with_outcomes(gate, plan, times, None, Said::default(), false, None, None)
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
    land_with_outcomes(gate, plan, times, request, said, false, None, None).map(|(done, _)| done)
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
    land_with_outcomes(gate, plan, times, request, said, false, Some(measure), None)
        .map(|(done, _)| done)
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
    land_with_outcomes(gate, plan, times, None, said, true, None, None).map(|(done, _)| done)
}

/// [`commit_plain_read_at`] carrying call-side run measurement context while retaining plain-read batching.
pub(crate) fn commit_plain_read_measured_at(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    said: Said,
    measure: run_measure::CallContext,
) -> Result<CommitDone, Refusal> {
    land_with_outcomes(gate, plan, times, None, said, true, Some(measure), None)
        .map(|(done, _)| done)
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
    land_with_outcomes(
        gate,
        plan,
        times,
        request,
        Said::default(),
        false,
        None,
        None,
    )
    .map(|(done, _)| done)
}

/// The basis the next commit of `call` that ends in `end` stamps its rows with (the id of its receipt): for a row
/// the Gate writes in that same commit that names the commit's own rows (a told mark, need G2).
pub(crate) fn basis_of_next(gate: &Gate, call: &crate::types::CallId, end: ReceiptEnd) -> Id {
    receipt::receipt_id(&gate.store.snapshot(), &gate.machine, call, end).0
}

struct DirectGroupCommitCtx {
    logical_write_id: Id,
    request_digest: Id,
    policy: crate::tables::GroupCommitPolicy,
    payload_commitment: Id,
    outcome: Option<SlotCommitOutcome>,
}

#[allow(clippy::too_many_arguments)]
fn land_with_outcomes(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    request: Option<Id>,
    said: Said,
    plain: bool,
    measure_ctx: Option<run_measure::CallContext>,
    mut direct_group: Option<&mut DirectGroupCommitCtx>,
) -> Result<(CommitDone, Vec<FoldOutcome>), Refusal> {
    // Writer-order fence: flush any earlier queued group writes before an ordinary/Setting commit
    // so later commits never land ahead of earlier queued group writes.
    if !gate.writer.group.pending.is_empty() {
        gate.flush_group_commit(FlushReason::WriterFence, times)?;
    }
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
            let after = steps.last().map_or(gate.folded.as_ref(), |step| &step.next);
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
        &gate.known_zones,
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
    let (erased_openings_batch, preserved_local_lines, erased_receipt_places) =
        receipt::scrub_erased_receipt_openings(&before, &erased);
    batch = batch.and(erased_openings_batch);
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
    finalize_document_heads(&before, &mut ops);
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
    let mut direct_proof_status = ProofStatus::DirectUnsigned;
    let mut direct_batch_seq: Option<u64> = None;
    let mut direct_leaf_index: Option<u32> = None;
    let mut direct_extra_ops: Vec<Op> = Vec::new();
    if with_receipt {
        let (rows, travelling) = receipt::rows(&receipt, &changed, &stamp, &gate.tables.kinds);
        expects.push(Expectation {
            key: rows[0].0.clone(),
            is: Expected::Absent,
        });
        let mut signed = Vec::new();
        if let Some(dctx) = direct_group.as_deref() {
            if dctx.policy.opt_out {
                direct_proof_status = ProofStatus::IntentionallyUnreceiptedOptOut;
            } else if receipt.end == ReceiptEnd::Received {
                direct_proof_status = ProofStatus::DirectUnsigned;
            } else if dctx.policy.suite == crate::tables::ReceiptSuitePolicy::DualSlhDsa {
                let Some((key_handle, pinned)) = gate.resolve_group_signing_key(&before) else {
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        "direct dual_slh_dsa receipt signing key or trusted pin unavailable; retryable with zero unsafe fallback",
                    ));
                };
                let bseq = gate.writer.group.next_batch_seq;
                let term_or_cut = gate.writer.group.term_or_cut;
                let vault_id = core_vault::log::identity(&before)
                    .map(|i| i.vault)
                    .unwrap_or(core_vault::VaultId(gate.machine));
                let meta = BatchMetadata {
                    vault: vault_id,
                    machine: gate.machine,
                    term_or_cut,
                    batch_seq: bseq,
                    suite: core_secret::DualSuite::Ed25519SlhDsa,
                    policy_revision: dctx.policy.policy_revision,
                };
                let leaf_input = BatchLeafInput {
                    logical_write_id: dctx.logical_write_id,
                    receipt: &receipt,
                    payload_commitment: dctx.payload_commitment,
                    travelling_lines: &travelling,
                };
                let bundle = receipt::build_and_sign_receipt_batch(
                    meta,
                    &[leaf_input],
                    &gate.keystore,
                    &key_handle,
                    Some(&pinned),
                )
                .map_err(|err| {
                    Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        format!(
                            "direct dual_slh_dsa receipt signing failed ({err:?}); retryable with zero unsafe fallback"
                        ),
                    )
                })?;
                let batch_stamp = Stamp {
                    who: gate.machine,
                    when: stamp.when,
                    basis: bundle.signed_batch.head.merkle_root,
                    machine: gate.machine,
                };
                signed = receipt::batch_signature_rows(&bundle, &[&receipt], &batch_stamp);
                if signed.is_empty() {
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        "direct dual_slh_dsa receipt produced no signature rows; retryable with zero unsafe fallback",
                    ));
                }
                has_signature = true;
                let cursor_row = GroupCommitCursorRow {
                    term_or_cut,
                    next_batch_seq: bseq + 1,
                    policy_revision: dctx.policy.policy_revision,
                    epochs: gate.export_policy_epochs_up_to(dctx.policy.policy_revision),
                    compacted_proof_horizon: gate.writer.group.compacted_proof_horizon,
                    pending_archival_heads: gate.writer.group.pending_archival.clone(),
                    last_suite: Some(dctx.policy.suite),
                };
                let cursor_body = core_rows::form::encode(&cursor_row).expect("cursor encodes");
                direct_extra_ops.push(Op::Put {
                    key: group_cursor_key(),
                    row: Row::new(
                        crate::kinds::KIND_LOCAL,
                        crate::open::vault_place(),
                        batch_stamp,
                        cursor_body,
                    ),
                });
                direct_proof_status = ProofStatus::GroupBatchV2DualSlhDsa {
                    batch_seq: bseq,
                    leaf_index: 0,
                    tree_size: 1,
                    policy_revision: dctx.policy.policy_revision,
                };
                direct_batch_seq = Some(bseq);
                direct_leaf_index = Some(0);
            } else {
                let Some((key_handle, pinned)) = gate.resolve_group_signing_key(&before) else {
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        "direct receipt signing key or trusted pin unavailable; retryable with zero unsafe fallback",
                    ));
                };
                if !pinned.has_valid_pin_for(core_secret::DualSuite::Ed25519MlDsa87) {
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        "direct receipt ML-DSA-87 trusted pin unavailable; retryable with zero unsafe fallback",
                    ));
                }
                signed = receipt::signature_rows(
                    &receipt,
                    &travelling,
                    &gate.keystore,
                    &key_handle,
                    &stamp,
                    &rows[0].1.body,
                );
                if signed.is_empty() {
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        "direct v1 receipt signing unavailable; retryable under policy with no unsafe fallback",
                    ));
                }
                has_signature = true;
                direct_proof_status = ProofStatus::DirectV1Signed {
                    suite: core_secret::DualSuite::Ed25519MlDsa87,
                };
            }
        } else {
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
            signed = machine_key
                .map(|key| {
                    receipt::signature_rows(&receipt, &travelling, &gate.keystore, &key, &stamp, &rows[0].1.body)
                })
                .unwrap_or_default();
            has_signature = !signed.is_empty();
        }
        ops.extend(rows.into_iter().chain(signed).map(|(key, row)| Op::Put { key, row }));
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
    ops.extend(preserved_local_lines);
    for (erased_rid, erased_place) in &erased_receipt_places {
        let marker = ErasedReceiptPlaceMarker {
            receipt_id: *erased_rid,
            place: *erased_place,
        };
        let body = core_rows::form::encode(&marker).expect("erased place marker encodes");
        ops.push(Op::Put {
            key: group_erased_place_key(erased_rid, erased_place),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                stamp,
                body,
            ),
        });
    }
    let mut direct_recovered: Option<RecoveredSlotOutcome> = None;
    let mut direct_total_bytes = 0u64;
    if let Some(dctx) = direct_group.as_deref() {
        let rec = RecoveredSlotOutcome {
            logical_write_id: dctx.logical_write_id,
            call: plan.header.call,
            request_digest: dctx.request_digest,
            seq,
            receipt: receipt.clone(),
            proof_status: direct_proof_status,
            batch_seq: direct_batch_seq,
            leaf_index: direct_leaf_index,
            opted_out: dctx.policy.opt_out,
            acknowledged: false,
        };
        let slot_body = core_rows::form::encode(&rec).expect("recovered slot encodes");
        ops.push(Op::Put {
            key: group_slot_key(&dctx.logical_write_id),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                stamp,
                slot_body,
            ),
        });
        ops.extend(direct_extra_ops);
        direct_total_bytes = serialized_ops_bytes(&ops);
        direct_recovered = Some(rec);
    }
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
        let rows_alone =
            direct_group.is_none() && plan.end == ReceiptEnd::Applied && plan.acts.is_empty();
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
                let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
                gate.end_organs_of_ended_grants(&before);
            }
            if !leaves_nothing {
                std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
            }
            gate.index_embedder.owed.extend(vectors_owed);
            crate::tier_of::forget(gate, &gone);
            let done = CommitDone { committed, receipt };
            if !erased_receipt_places.is_empty() {
                gate.record_erased_receipt_places(&erased_receipt_places);
            }
            if let (Some(dctx), Some(rec)) = (direct_group.as_deref_mut(), direct_recovered) {
                if let Some(bseq) = direct_batch_seq {
                    gate.writer.group.next_batch_seq = bseq + 1;
                }
                gate.writer.group.telemetry.record_direct_commit(
                    direct_total_bytes,
                    has_signature,
                    direct_proof_status,
                    0,
                );
                gate.writer
                    .group
                    .call_to_logical
                    .insert(rec.call, rec.logical_write_id);
                gate.writer
                    .group
                    .receipt_to_slot
                    .insert(rec.receipt.id, rec.logical_write_id);
                gate.writer
                    .group
                    .recovery_index
                    .insert(rec.logical_write_id, rec);
                dctx.outcome = Some(SlotCommitOutcome {
                    logical_write_id: dctx.logical_write_id,
                    call: done.receipt.call,
                    status: SlotOutcomeStatus::Committed {
                        seq: done.committed.seq,
                        receipt: done.receipt.clone(),
                        proof_status: direct_proof_status,
                        batch_seq: direct_batch_seq,
                        leaf_index: direct_leaf_index,
                        opted_out: dctx.policy.opt_out,
                    },
                    persisted: true,
                    queue_delay_ms: 0,
                });
            }
            if changed_under(&done, &SETTING) {
                relax_store(gate);
                compress_store(gate, gate.machine);
                size_store(gate, gate.machine);
                sync_mldsa87_provider(gate, gate.machine);
                gate.sync_group_commit_policy_after_setting_change(times);
            }
            if !leaves_nothing {
                gate.refresh_read_handle();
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
        Err(refusal) => {
            gate.refresh_read_handle();
            Err(refusal)
        }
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
/// every page) and the room (`store.room_bytes`; by default "free", the disk's own end). After every commit that
/// changed a row of Setting's; `open` hands them over before there is a Gate ([`size_store_from`]). A value that
/// cannot be read reads as the default.
pub(crate) fn size_store(gate: &mut Gate, machine: Id) {
    let view = gate.store.snapshot();
    size_store_from(&view, &gate.tables.keys, machine, &mut gate.writer.handle);
}

/// [`size_store`] by the Settings as `view` holds them, for the Store that `handle` writes.
pub(crate) fn size_store_from(
    view: &dyn View,
    keys: &core_setting::KeyTable,
    machine: Id,
    handle: &mut core_store::WriteHandle,
) {
    use crate::tables::keys::{MEMORY_BYTES, ROOM_BYTES};
    use crate::tables::{Bytes, bytes_in_force};
    let memory = match bytes_in_force(view, keys, &MEMORY_BYTES, machine) {
        Bytes::Most(bytes) => Some(bytes),
        Bytes::Free => None,
        Bytes::Default => Some(memory_the_process_may_use() / 4),
    };
    let room = match bytes_in_force(view, keys, &ROOM_BYTES, machine) {
        Bytes::Most(bytes) => Some(bytes),
        Bytes::Free | Bytes::Default => None,
    };
    handle.hold_pages_under(memory);
    handle.keep_within_room(room);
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
    gate.refresh_read_handle();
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
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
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

/// A move works through a narrowed view, before the served floor and the final
/// stamp are known. Certify the actual rows, including arrivals and side-row changes,
/// on the commit overlay. An unindexed change must not leave an older head live.
fn finalize_document_heads(before: &dyn View, ops: &mut Vec<Op>) {
    use core_memory::index::{
        DocumentHeadSummary, TABLE_DOC_HEAD, decode_row_key, doc_head_key, document_head_owner,
    };
    let touched: std::collections::BTreeSet<_> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Put { key, .. } if key.table == TABLE_DOC_HEAD => decode_row_key(&key.key)
                .and_then(|row_key| document_head_owner(&row_key))
                .filter(|&entity| doc_head_key(entity) == *key),
            Op::Put { key, .. } | Op::Delete { key } => document_head_owner(key),
            _ => None,
        })
        .collect();
    if touched.is_empty() {
        return;
    }
    let staged = ops
        .iter()
        .filter_map(|op| match op {
            Op::Put { key, row } => Some((key.clone(), Some(row.clone()))),
            Op::Delete { key } => Some((key.clone(), None)),
            _ => None,
        })
        .collect();
    let after = CommitOverlay { before, staged };
    for entity in touched {
        let key = doc_head_key(entity);
        match after.staged.get(&key) {
            Some(Some(_)) => {
                let head = DocumentHeadSummary::from_view(&after, entity);
                for op in ops.iter_mut() {
                    if let Op::Put { key: k, row } = op
                        && *k == key
                    {
                        if let Some(head) = &head {
                            row.place = head.of.place;
                            row.body = core_memory::stored::bytes(head);
                        } else {
                            *op = Op::Delete { key: key.clone() };
                        }
                    }
                }
            }
            None if before.get(&key).is_some() => ops.push(Op::Delete { key }),
            _ => {}
        }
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
        let start = RowKey::new(table.clone(), prefix.to_vec());
        for (key, row) in self.staged.range(start..) {
            if key.table != *table || !key.key.starts_with(prefix) {
                break;
            }
            match row {
                Some(r) => {
                    out.insert(key.key.clone(), r.clone());
                }
                None => {
                    out.remove(&key.key);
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

// ============================================================================
// N4=B Single-Writer Ordered Group Commit Queue, Atomic Root Signing,
// Restart Recovery, Compaction Retention & Ephemeral Presence Lane (P19)
// ============================================================================

/// Purpose used for deterministic payload commitments of queued group-commit plans.
pub(crate) const PURPOSE_GROUP_COMMIT_PAYLOAD: core_base::fingerprint::Purpose =
    core_base::fingerprint::Purpose::new("gate.group_commit_payload");

/// Local recovery-index row keys inside `TABLE_LOCAL` (never written on first commit or clean open).
const GROUP_COMMIT_CURSOR_KEY: &[u8] = b"group_commit:cursor";
const GROUP_COMMIT_SLOT_PREFIX: &[u8] = b"group_commit:slot:";
const GROUP_COMMIT_ARCHIVAL_PREFIX: &[u8] = b"group_commit:archival:";
const GROUP_COMMIT_UNAVAILABLE_PREFIX: &[u8] = b"group_commit:unavailable:";
const GROUP_COMMIT_ERASED_PLACE_PREFIX: &[u8] = b"group_commit:erased_place:";

fn group_cursor_key() -> RowKey {
    RowKey::new(crate::kinds::TABLE_LOCAL, GROUP_COMMIT_CURSOR_KEY.to_vec())
}

fn group_slot_key(logical_write_id: &Id) -> RowKey {
    let mut raw = Vec::with_capacity(GROUP_COMMIT_SLOT_PREFIX.len() + 32);
    raw.extend_from_slice(GROUP_COMMIT_SLOT_PREFIX);
    raw.extend_from_slice(&logical_write_id.to_stored());
    RowKey::new(crate::kinds::TABLE_LOCAL, raw)
}

fn group_archival_key(batch_seq: u64) -> RowKey {
    let mut raw = Vec::with_capacity(GROUP_COMMIT_ARCHIVAL_PREFIX.len() + 8);
    raw.extend_from_slice(GROUP_COMMIT_ARCHIVAL_PREFIX);
    raw.extend_from_slice(&batch_seq.to_be_bytes());
    RowKey::new(crate::kinds::TABLE_LOCAL, raw)
}

fn group_unavailable_key(receipt_id: &crate::types::ReceiptId) -> RowKey {
    let mut raw = Vec::with_capacity(GROUP_COMMIT_UNAVAILABLE_PREFIX.len() + 32);
    raw.extend_from_slice(GROUP_COMMIT_UNAVAILABLE_PREFIX);
    raw.extend_from_slice(&receipt_id.0.to_stored());
    RowKey::new(crate::kinds::TABLE_LOCAL, raw)
}

fn group_erased_place_key(
    receipt_id: &crate::types::ReceiptId,
    place: &core_rows::scope::Place,
) -> RowKey {
    let place_bytes = core_rows::form::encode(place).expect("place encodes");
    let digest = Id::of(
        PURPOSE_GROUP_COMMIT_PAYLOAD,
        &[b"erased_place", &receipt_id.0.to_stored(), &place_bytes],
    );
    let mut raw = Vec::with_capacity(GROUP_COMMIT_ERASED_PLACE_PREFIX.len() + 32);
    raw.extend_from_slice(GROUP_COMMIT_ERASED_PLACE_PREFIX);
    raw.extend_from_slice(&digest.to_stored());
    RowKey::new(crate::kinds::TABLE_LOCAL, raw)
}

/// Classification of a logical write for N4=B group-commit batch eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum WriteClass {
    /// Explicit batch-eligible page data (`gate.receipt.batch_eligibility = "page_data"` or `"declared"`).
    PageData,
    /// Declared batch-eligible non-page write (`gate.receipt.batch_eligibility = "declared"` only).
    DeclaredBatchEligible,
    /// Must always take the direct/immediate path regardless of group-commit policy.
    DirectOnly,
}

impl WriteClass {
    pub const fn is_eligible_under(self, policy: crate::tables::BatchEligibility) -> bool {
        match (self, policy) {
            (
                Self::PageData,
                crate::tables::BatchEligibility::PageData
                | crate::tables::BatchEligibility::Declared,
            ) => true,
            (Self::DeclaredBatchEligible, crate::tables::BatchEligibility::Declared) => true,
            _ => false,
        }
    }
}

/// Configurable resource-pressure limits that trigger an immediate group-commit flush.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupCommitLimits {
    pub max_entries: usize,
    pub max_bytes: u64,
}

impl Default for GroupCommitLimits {
    fn default() -> Self {
        Self {
            max_entries: 64,
            max_bytes: 1024 * 1024,
        }
    }
}

/// Logical write submitted to the single-writer group-commit queue.
#[derive(Clone, Debug)]
pub struct GroupWriteRequest {
    /// Stable logical request ID (derived from P03 slot identity / CallId; used for crash recovery).
    pub logical_write_id: Id,
    pub plan: CommitPlan,
    /// Canonical request digest for GA-3 business idempotency (`gate.call`), independent of audit receipts.
    pub request_digest: Id,
    pub write_class: WriteClass,
    /// Fake-clock or wall-clock moment at admission.
    pub enqueued_at: Times,
    /// Optional explicit payload commitment (computed canonically from `plan.batch` when `None`).
    pub payload_commitment: Option<Id>,
}

/// Per-slot outcome inside a flushed group-commit batch or direct commit.
#[derive(Clone, Debug)]
pub enum SlotOutcomeStatus {
    Committed {
        seq: u64,
        receipt: Receipt,
        proof_status: ProofStatus,
        batch_seq: Option<u64>,
        leaf_index: Option<u32>,
        opted_out: bool,
    },
    CasConflict {
        refusal: Refusal,
    },
    AuthorityRefused {
        refusal: Refusal,
    },
    RetryableSignFailure {
        refusal: Refusal,
    },
}

/// Per-slot result returned to callers; `persisted` is `true` ONLY after atomic Store commit.
#[derive(Clone, Debug)]
pub struct SlotCommitOutcome {
    pub logical_write_id: Id,
    pub call: crate::types::CallId,
    pub status: SlotOutcomeStatus,
    pub persisted: bool,
    pub queue_delay_ms: u64,
}

/// Durable recovery-index entry persisted atomically with each committed group-commit slot so a
/// crash after Store before ACK recovers the exact committed result by stable request ID.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecoveredSlotOutcome {
    pub logical_write_id: Id,
    pub call: crate::types::CallId,
    pub request_digest: Id,
    pub seq: u64,
    pub receipt: Receipt,
    pub proof_status: ProofStatus,
    pub batch_seq: Option<u64>,
    pub leaf_index: Option<u32>,
    pub opted_out: bool,
    pub acknowledged: bool,
}

/// Result of submitting a logical write through [`Gate::submit_group_write`].
/// `QueuedProvisional` ALWAYS sets `persisted: false` and never presents provisional acceptance as persisted.
#[derive(Clone, Debug)]
pub enum SubmitOutcome {
    QueuedProvisional {
        logical_write_id: Id,
        queued_at: core_rows::scope::Moment,
        flush_due_at: core_rows::scope::Moment,
        persisted: bool,
    },
    Committed(SlotCommitOutcome),
    AlreadyCommitted(RecoveredSlotOutcome),
}

/// Result of flushing the single-writer group-commit queue.
#[derive(Clone, Debug)]
pub struct GroupFlushReport {
    pub reason: FlushReason,
    pub batch_seq: Option<u64>,
    pub committed_seq: Option<u64>,
    pub outcomes: Vec<SlotCommitOutcome>,
    pub metrics: Option<GroupCommitBatchMetrics>,
    pub bundle: Option<ReceiptBatchBundle>,
    pub archival_flushed: usize,
}

/// Durable group-commit cursor persisted atomically inside `TABLE_LOCAL`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct GroupCommitCursorRow {
    term_or_cut: u64,
    next_batch_seq: u64,
    policy_revision: u64,
    epochs: Vec<(u64, Vec<core_secret::DualSuite>)>,
    compacted_proof_horizon: Option<u64>,
    pending_archival_heads: Vec<ReceiptBatchHead>,
    last_suite: Option<crate::tables::ReceiptSuitePolicy>,
}

/// Explicit proof-unavailability marker persisted under `explicit_unavailable` retention when
/// compaction prunes old proof rows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProofUnavailableMarker {
    pub receipt_id: crate::types::ReceiptId,
    pub compacted_before_seq: u64,
    pub reason: String,
}

/// Durable marker persisted in `TABLE_LOCAL` whenever a `(ReceiptId, Place)` pair is scrubbed due
/// to erasure so erased places remain scrubbed and skipped across restarts.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ErasedReceiptPlaceMarker {
    receipt_id: crate::types::ReceiptId,
    place: core_rows::scope::Place,
}

/// Volatile in-memory entry in the single-writer group-commit queue.
#[derive(Clone, Debug)]
struct QueuedWrite {
    req: GroupWriteRequest,
    bound_policy: crate::tables::GroupCommitPolicy,
}

/// Volatile in-memory presence/cursor entry (ZERO Store mutations).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EphemeralPresenceEntry {
    pub room: String,
    pub actor: String,
    pub cursor: String,
    pub state: String,
    pub updated_at_ms: u64,
}

/// Bounded in-memory ephemeral presence/cursor table (structurally holds no `WriteHandle`).
pub(crate) struct EphemeralPresenceState {
    entries: std::collections::BTreeMap<(String, String), EphemeralPresenceEntry>,
    max_entries: usize,
}

impl EphemeralPresenceState {
    pub(crate) fn new() -> Self {
        Self {
            entries: std::collections::BTreeMap::new(),
            max_entries: 4096,
        }
    }

    pub(crate) fn update(
        &mut self,
        room: String,
        actor: String,
        cursor: String,
        state: String,
        updated_at_ms: u64,
    ) -> EphemeralPresenceEntry {
        let key = (room.clone(), actor.clone());
        if !self.entries.contains_key(&key) && self.entries.len() >= self.max_entries {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.updated_at_ms)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }
        let entry = EphemeralPresenceEntry {
            room,
            actor,
            cursor,
            state,
            updated_at_ms,
        };
        self.entries.insert(key, entry.clone());
        entry
    }

    pub(crate) fn list(&self, room: Option<&str>) -> Vec<EphemeralPresenceEntry> {
        self.entries
            .values()
            .filter(|e| room.is_none_or(|r| e.room == r))
            .cloned()
            .collect()
    }

    pub(crate) fn clear(&mut self, room: &str, actor: &str) -> bool {
        self.entries
            .remove(&(room.to_string(), actor.to_string()))
            .is_some()
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Per-open-Gate single-writer group-commit state owned inside [`Writer`].
pub(crate) struct GroupCommitState {
    pending: Vec<QueuedWrite>,
    pending_bytes: u64,
    limits: GroupCommitLimits,
    term_or_cut: u64,
    next_batch_seq: u64,
    policy_revision: u64,
    last_bound_suite: Option<crate::tables::ReceiptSuitePolicy>,
    last_bound_key: Option<core_secret::PublicKey>,
    policy_history: BatchPolicyHistory,
    pending_archival: Vec<ReceiptBatchHead>,
    archival_seals: std::collections::BTreeMap<u64, SignedReceiptBatch>,
    recovery_index: std::collections::BTreeMap<Id, RecoveredSlotOutcome>,
    call_to_logical: std::collections::BTreeMap<crate::types::CallId, Id>,
    receipt_to_slot: std::collections::BTreeMap<crate::types::ReceiptId, Id>,
    compacted_proof_horizon: Option<u64>,
    unavailable_proofs: std::collections::BTreeMap<crate::types::ReceiptId, u64>,
    erased_places: std::collections::BTreeMap<
        crate::types::ReceiptId,
        std::collections::BTreeSet<core_rows::scope::Place>,
    >,
    telemetry: GroupCommitTelemetry,
}

impl GroupCommitState {
    pub(crate) fn new() -> Self {
        let mut policy_history = BatchPolicyHistory::default();
        policy_history.record_epoch(BatchPolicyEpoch::with_suites(
            1,
            crate::tables::ReceiptSuitePolicy::FastPq.allowed_epoch_suites(),
        ));
        Self {
            pending: Vec::new(),
            pending_bytes: 0,
            limits: GroupCommitLimits::default(),
            term_or_cut: 1,
            next_batch_seq: 1,
            policy_revision: 1,
            last_bound_suite: None,
            last_bound_key: None,
            policy_history,
            pending_archival: Vec::new(),
            archival_seals: std::collections::BTreeMap::new(),
            recovery_index: std::collections::BTreeMap::new(),
            call_to_logical: std::collections::BTreeMap::new(),
            receipt_to_slot: std::collections::BTreeMap::new(),
            compacted_proof_horizon: None,
            unavailable_proofs: std::collections::BTreeMap::new(),
            erased_places: std::collections::BTreeMap::new(),
            telemetry: GroupCommitTelemetry::default(),
        }
    }
}

fn estimate_plan_bytes(plan: &CommitPlan) -> u64 {
    let mut bytes = 64u64;
    for want in &plan.batch.wants {
        match want {
            Want::Put(draft) => {
                bytes += draft.key.key.len() as u64 + draft.body.len() as u64 + 48;
            }
            Want::Delete(key) => {
                bytes += key.key.len() as u64 + 24;
            }
            Want::Owe { key, .. } => {
                bytes += key.len() as u64 + 24;
            }
        }
    }
    bytes
}

fn compute_plan_payload_commitment(plan: &CommitPlan) -> Id {
    let encoded = postcard::to_allocvec(&plan.batch).unwrap_or_default();
    receipt::payload_commitment(&encoded)
}

fn check_expectation_on_view(view: &dyn View, exp: &Expectation) -> bool {
    let existing = view.get(&exp.key);
    match exp.is {
        Expected::Absent => existing.is_none(),
        Expected::Present => existing.is_some(),
        Expected::Version(v) => existing.is_some_and(|row| row.version() == v),
    }
}

fn grant_expired_at(kind: &core_decls::grant::GrantKind, times: Times) -> bool {
    use core_decls::grant::{EndChoice, GrantKind};
    match kind {
        GrantKind::Ordinary => false,
        GrantKind::Delegate { ends } | GrantKind::ComputePermit { ends } => {
            times.authority >= *ends
        }
        GrantKind::Support { ends } => times.recording >= *ends,
        GrantKind::OrdinaryEnding { end }
        | GrantKind::DelegateEnding { end }
        | GrantKind::Proposal { end } => match end {
            EndChoice::At(ends) => times.authority >= *ends,
            _ => false,
        },
    }
}

/// Rechecks authority for a queued write right before commit on the live folded state.
fn recheck_group_authority(
    folded: &crate::folded::Folded,
    header: &crate::types::ActHeader,
    times: Times,
) -> Result<(), Refusal> {
    power_still_stands(folded, &header.under)?;
    for id in &header.under {
        let grant_id = core_grant::GrantId(*id);
        if let Some((grant, state)) = folded.grant.grant(&grant_id) {
            if state == core_grant::GrantState::Ended || grant_expired_at(&grant.kind, times) {
                return Err(Refusal::new(
                    crate::words::POWER_ENDED,
                    "a Grant the queued write runs under has ended or expired",
                ));
            }
        }
    }
    if let Some(person_id) = header.actor.person_id().map(core_people::PersonId)
        && folded.people.standing(&person_id) == Some(core_people::Standing::Out)
    {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "the actor of the queued write no longer stands in the vault",
        ));
    }
    Ok(())
}

fn serialized_ops_bytes(ops: &[Op]) -> u64 {
    let mut total = 0u64;
    for op in ops {
        match op {
            Op::Put { key, row } => {
                total += key.table.as_str().len() as u64
                    + key.key.len() as u64
                    + row.body.len() as u64
                    + 64;
            }
            Op::Delete { key } => {
                total += key.table.as_str().len() as u64 + key.key.len() as u64 + 16;
            }
            Op::Owe { work, key } => {
                total += work.as_str().len() as u64 + key.len() as u64 + 16;
            }
            Op::Clear { work, key, .. } => {
                total += work.as_str().len() as u64 + key.len() as u64 + 24;
            }
            Op::Acknowledge { reader, .. } | Op::Resync { reader, .. } => {
                total += reader.len() as u64 + 24;
            }
            Op::UseBlob { .. } | Op::DropBlob { .. } => {
                total += 40;
            }
            Op::UseBlobFor { key, .. } | Op::DropBlobFor { key, .. } => {
                total += key.table.as_str().len() as u64 + key.key.len() as u64 + 48;
            }
        }
    }
    total
}

impl Gate {
    /// Reads the effective N4=B group-commit policy bound to this Gate's Setting table.
    pub fn group_commit_policy(&self) -> crate::tables::GroupCommitPolicy {
        let view = self.store.snapshot();
        crate::tables::group_commit_policy_in_force(
            &view,
            &self.tables.keys,
            Some(self.machine),
            self.writer.group.policy_revision,
        )
    }

    /// Configures resource-pressure thresholds (`max_entries`, `max_bytes`) for the group-commit queue.
    pub fn set_group_commit_limits(&mut self, limits: GroupCommitLimits) {
        self.writer.group.limits = GroupCommitLimits {
            max_entries: limits.max_entries.max(1),
            max_bytes: limits.max_bytes.max(1),
        };
    }

    /// Visible group-commit and ephemeral-presence telemetry for this open Gate.
    pub fn group_commit_telemetry(&self) -> &GroupCommitTelemetry {
        &self.writer.group.telemetry
    }

    /// Historical policy epochs recorded across suite flips for verifying mixed receipt histories.
    pub fn group_policy_history(&self) -> &BatchPolicyHistory {
        &self.writer.group.policy_history
    }

    pub fn group_commit_term(&self) -> u64 {
        self.writer.group.term_or_cut
    }

    pub fn group_commit_policy_revision(&self) -> u64 {
        self.writer.group.policy_revision
    }

    pub fn pending_group_writes(&self) -> usize {
        self.writer.group.pending.len()
    }

    pub fn pending_archival_batches(&self) -> usize {
        self.writer.group.pending_archival.len()
    }

    pub fn has_pending_group_work(&self) -> bool {
        !self.writer.group.pending.is_empty() || !self.writer.group.pending_archival.is_empty()
    }

    /// Earliest fake/recording clock moment at which the oldest queued group write's window elapses.
    pub fn group_commit_due_at(&self) -> Option<core_rows::scope::Moment> {
        let oldest = self.writer.group.pending.first()?;
        Some(core_rows::scope::Moment(
            oldest
                .req
                .enqueued_at
                .recording
                .0
                .saturating_add(oldest.bound_policy.commit_window_ms),
        ))
    }

    /// Remaining duration until the oldest queued group write's window elapses, for non-blocking host wakeups.
    pub fn group_commit_due_in(&self, now: Times) -> Option<std::time::Duration> {
        let due = self.group_commit_due_at()?;
        let remaining_ms = due.0.saturating_sub(now.recording.0);
        Some(std::time::Duration::from_millis(remaining_ms))
    }

    /// Looks up a durably committed slot outcome by stable logical request ID.
    pub fn lookup_recovered_slot(&self, logical_write_id: &Id) -> Option<&RecoveredSlotOutcome> {
        self.writer.group.recovery_index.get(logical_write_id)
    }

    /// Lists committed slots whose final ACK has not yet been confirmed (e.g., recovered after crash before ACK).
    pub fn unacknowledged_committed_slots(&self) -> Vec<&RecoveredSlotOutcome> {
        self.writer
            .group
            .recovery_index
            .values()
            .filter(|slot| !slot.acknowledged)
            .collect()
    }

    /// Marks a committed slot as acknowledged to its caller and persists the updated slot record
    /// durably to `group_slot_key(&logical_write_id)` in `TABLE_LOCAL` so acknowledged slots do
    /// not reappear in `unacknowledged_committed_slots()` after restart.
    pub fn acknowledge_committed_slot(&mut self, logical_write_id: &Id) -> bool {
        let Some(existing) = self.writer.group.recovery_index.get(logical_write_id) else {
            return false;
        };
        if existing.acknowledged {
            return true;
        }
        let mut updated = existing.clone();
        updated.acknowledged = true;
        let before = self.store.snapshot();
        if self.folded.store_seq != before.seq() {
            return false;
        }
        let stamp = Stamp {
            who: self.machine,
            when: updated.receipt.at,
            basis: updated.receipt.id.0,
            machine: self.machine,
        };
        let body = core_rows::form::encode(&updated).expect("recovered slot encodes");
        let ops = vec![Op::Put {
            key: group_slot_key(logical_write_id),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                stamp,
                body,
            ),
        }];
        let Ok(proof) = self.writer.handle.apply_proved(Change {
            expects: Vec::new(),
            ops,
        }) else {
            return false;
        };
        std::sync::Arc::make_mut(&mut self.folded).store_seq = proof.committed().seq;
        self.refresh_read_handle();
        self.writer.last = Some(proof);
        self.writer
            .group
            .recovery_index
            .insert(*logical_write_id, updated);
        true
    }

    /// True ONLY when `receipt_id` was recorded as intentionally opted out (`opt_out == true`) in
    /// durable slot metadata.
    pub fn is_receipt_opted_out(&self, receipt_id: &crate::types::ReceiptId) -> bool {
        self.writer
            .group
            .receipt_to_slot
            .get(receipt_id)
            .and_then(|lid| self.writer.group.recovery_index.get(lid))
            .is_some_and(|slot| slot.opted_out)
    }

    /// Returns the off-path `SLH-DSA-SHA2-256s` archival signature for `batch_seq`, if sealed.
    pub fn archival_seal_for_batch(&self, batch_seq: u64) -> Option<&SignedReceiptBatch> {
        self.writer.group.archival_seals.get(&batch_seq)
    }

    /// Returns `Some(compacted_before_seq)` if proof evidence for `receipt_id` was explicitly
    /// marked unavailable by compaction under `explicit_unavailable` retention.
    pub fn is_proof_explicitly_unavailable(
        &self,
        receipt_id: &crate::types::ReceiptId,
    ) -> Option<u64> {
        if let Some(seq) = self.writer.group.unavailable_proofs.get(receipt_id) {
            return Some(*seq);
        }
        let view = self.store.snapshot();
        view.get(&group_unavailable_key(receipt_id))
            .and_then(|row| row.read_in_form::<ProofUnavailableMarker>().ok())
            .map(|m| m.compacted_before_seq)
    }

    /// True if `place` was scrubbed for `receipt_id` due to erasure.
    pub fn is_place_erased_for_receipt(
        &self,
        receipt_id: &crate::types::ReceiptId,
        place: &core_rows::scope::Place,
    ) -> bool {
        if self
            .writer
            .group
            .erased_places
            .get(receipt_id)
            .is_some_and(|places| places.contains(place))
        {
            return true;
        }
        self.store
            .snapshot()
            .get(&group_erased_place_key(receipt_id, place))
            .is_some()
    }

    /// Scrubs local receipt-line and place-opening derivatives bound to `erased` rows.
    pub fn scrub_erased_receipt_derivatives(
        &mut self,
        erased: &[RowKey],
        times: Times,
    ) -> Result<usize, Refusal> {
        crate::tick::peer_receipt_lines::scrub_erased_derivatives(self, erased, times)
    }

    /// Records erased `(ReceiptId, Place)` derivatives in memory AND persists any not-yet-stored
    /// markers durably in `TABLE_LOCAL` so erased places remain scrubbed and skipped across restarts.
    pub(crate) fn record_erased_receipt_places(
        &mut self,
        erased: &[(crate::types::ReceiptId, core_rows::scope::Place)],
    ) {
        if erased.is_empty() {
            return;
        }
        let before = self.store.snapshot();
        let mut ops = Vec::new();
        for (receipt_id, place) in erased {
            self.writer
                .group
                .erased_places
                .entry(*receipt_id)
                .or_default()
                .insert(*place);
            let key = group_erased_place_key(receipt_id, place);
            if before.get(&key).is_none() {
                let marker = ErasedReceiptPlaceMarker {
                    receipt_id: *receipt_id,
                    place: *place,
                };
                let body = core_rows::form::encode(&marker).expect("erased place marker encodes");
                let when = before
                    .get(&receipt::receipt_key(receipt_id))
                    .map(|r| r.stamp.when)
                    .unwrap_or(core_rows::scope::Moment(0));
                let stamp = Stamp {
                    who: self.machine,
                    when,
                    basis: receipt_id.0,
                    machine: self.machine,
                };
                ops.push(Op::Put {
                    key,
                    row: Row::new(
                        crate::kinds::KIND_LOCAL,
                        crate::open::vault_place(),
                        stamp,
                        body,
                    ),
                });
            }
        }
        if !ops.is_empty() && self.folded.store_seq == before.seq() {
            if let Ok(proof) = self.writer.handle.apply_proved(Change {
                expects: Vec::new(),
                ops,
            }) {
                std::sync::Arc::make_mut(&mut self.folded).store_seq = proof.committed().seq;
                self.refresh_read_handle();
                self.writer.last = Some(proof);
            }
        }
    }

    /// Pure in-memory ephemeral presence/cursor update with ZERO Store mutations, receipts, or signatures.
    pub fn update_ephemeral_presence(
        &mut self,
        room: String,
        actor: String,
        cursor: String,
        state: String,
        updated_at_ms: u64,
    ) -> EphemeralPresenceEntry {
        self.writer.group.telemetry.ephemeral_presence_events += 1;
        self.writer
            .presence
            .update(room, actor, cursor, state, updated_at_ms)
    }

    /// Reads ephemeral presence/cursor entries (optionally filtered to one room).
    pub fn list_ephemeral_presence(&self, room: Option<&str>) -> Vec<EphemeralPresenceEntry> {
        self.writer.presence.list(room)
    }

    /// Clears one ephemeral presence/cursor entry in memory (ZERO Store mutations).
    pub fn clear_ephemeral_presence(&mut self, room: &str, actor: &str) -> bool {
        self.writer.presence.clear(room, actor)
    }

    /// Number of active ephemeral presence/cursor entries held in memory.
    pub fn ephemeral_presence_count(&self) -> usize {
        self.writer.presence.len()
    }

    /// Builds a [`TrustedPinDirectory`] strictly from folded vault/machine pins
    /// (`self.folded.vault.pins_of` / `self.folded.machine.signing_keys_of`). Never inserts
    /// keystore-derived or keystore-backfilled keys.
    pub fn trusted_pin_directory(&self) -> TrustedPinDirectory {
        let mut dir = TrustedPinDirectory::default();
        for machine_id in self.folded.machine.all_machines() {
            let of_root = self
                .folded
                .machine
                .record(&machine_id)
                .and_then(|r| self.folded.vault.pins_of(&r.key));
            if let Some(keys) = of_root.or_else(|| self.folded.machine.signing_keys_of(&machine_id))
            {
                dir.insert(PinnedKeyRecord {
                    machine: machine_id.0,
                    keys,
                    from_term: 1,
                    until_term: None,
                });
            }
        }
        dir
    }

    fn resolve_group_signing_key(
        &self,
        _before: &dyn View,
    ) -> Option<(core_secret::KeyHandle, core_secret::SignerKeys)> {
        let machine = core_machine::MachineId(self.machine);
        let pinned = self
            .folded
            .machine
            .record(&machine)
            .and_then(|record| self.folded.vault.pins_of(&record.key))
            .or_else(|| self.folded.machine.signing_keys_of(&machine))?;
        let handle = core_secret::KeyHandle(pinned.classical.id());
        if !self.keystore.holds(&handle) || self.keystore.public(&handle) != Some(pinned.classical)
        {
            return None;
        }
        Some((handle, pinned))
    }

    fn record_epoch_for_policy(&mut self, suite: crate::tables::ReceiptSuitePolicy) {
        let rev = self.writer.group.policy_revision;
        self.writer
            .group
            .policy_history
            .record_epoch(BatchPolicyEpoch::with_suites(
                rev,
                suite.allowed_epoch_suites(),
            ));
    }

    fn export_policy_epochs(&self) -> Vec<(u64, Vec<core_secret::DualSuite>)> {
        self.export_policy_epochs_up_to(self.writer.group.policy_revision)
    }

    fn export_policy_epochs_up_to(
        &self,
        max_revision: u64,
    ) -> Vec<(u64, Vec<core_secret::DualSuite>)> {
        let mut epochs = Vec::new();
        for rev in 1..=max_revision {
            let mut suites = Vec::new();
            for candidate in [
                core_secret::DualSuite::Ed25519MlDsa87,
                core_secret::DualSuite::Ed25519SlhDsa,
            ] {
                if self.writer.group.policy_history.allows(rev, candidate) {
                    suites.push(candidate);
                }
            }
            if !suites.is_empty() {
                epochs.push((rev, suites));
            }
        }
        epochs
    }

    /// Synchronizes N4=B policy binding after a Setting commit: detects suite flips, flushes any
    /// queued writes under the previous policy, and advances `policy_revision` / `last_bound_suite`
    /// ONLY once `pending` is actually empty (never discarding flush errors).
    pub(crate) fn sync_group_commit_policy_after_setting_change(&mut self, times: Times) {
        let view = self.store.snapshot();
        let current = crate::tables::group_commit_policy_in_force(
            &view,
            &self.tables.keys,
            Some(self.machine),
            self.writer.group.policy_revision,
        );
        let suite_changed = self
            .writer
            .group
            .last_bound_suite
            .is_some_and(|prev| prev != current.suite);
        if !self.writer.group.pending.is_empty()
            && self
                .flush_group_commit(FlushReason::PolicyOrKeyChange, times)
                .is_err()
        {
            return;
        }
        if !self.writer.group.pending.is_empty() {
            return;
        }
        if suite_changed {
            self.writer.group.policy_revision = self.writer.group.policy_revision.saturating_add(1);
            self.record_epoch_for_policy(current.suite);
        } else if self.writer.group.last_bound_suite.is_none() {
            self.record_epoch_for_policy(current.suite);
        }
        self.writer.group.last_bound_suite = Some(current.suite);
    }

    /// Checks whether policy suite or machine signing key changed since admission of the queued
    /// writes; if so, flushes prior writes under the prior policy/key and cleanly advances
    /// `policy_revision` / `term_or_cut`.
    fn sync_policy_and_key_before_admission(
        &mut self,
        times: Times,
    ) -> Result<crate::tables::GroupCommitPolicy, Refusal> {
        let before = self.store.snapshot();
        let current_key = self
            .resolve_group_signing_key(&before)
            .map(|(_, pin)| pin.classical);
        let mut policy = crate::tables::group_commit_policy_in_force(
            &before,
            &self.tables.keys,
            Some(self.machine),
            self.writer.group.policy_revision,
        );
        let suite_changed = self
            .writer
            .group
            .last_bound_suite
            .is_some_and(|prev| prev != policy.suite);
        let key_changed = self
            .writer
            .group
            .last_bound_key
            .is_some_and(|prev| current_key.is_some_and(|now| now != prev));
        if (suite_changed || key_changed) && !self.writer.group.pending.is_empty() {
            self.flush_group_commit(FlushReason::PolicyOrKeyChange, times)?;
        }
        if suite_changed {
            self.writer.group.policy_revision = self.writer.group.policy_revision.saturating_add(1);
            policy.policy_revision = self.writer.group.policy_revision;
            self.record_epoch_for_policy(policy.suite);
        } else if self.writer.group.last_bound_suite.is_none() {
            self.record_epoch_for_policy(policy.suite);
        }
        if key_changed {
            self.writer.group.term_or_cut = self.writer.group.term_or_cut.saturating_add(1);
        }
        self.writer.group.last_bound_suite = Some(policy.suite);
        if current_key.is_some() {
            self.writer.group.last_bound_key = current_key;
        }
        Ok(policy)
    }

    /// Submits a logical write to the single-writer group-commit queue without blocking on any timer.
    ///
    /// - Replays by stable request ID (`logical_write_id` / `CallId`) return [`SubmitOutcome::AlreadyCommitted`]
    ///   regardless of whether audit receipts are opted out (business idempotency is independent).
    /// - Writes outside group policy or when `gate.data.commit_window_ms == 0` take the immediate
    ///   direct path.
    /// - Eligible writes are queued in writer order and return [`SubmitOutcome::QueuedProvisional`]
    ///   with `persisted: false` unless resource pressure or window expiration triggers an immediate flush.
    pub fn submit_group_write(&mut self, req: GroupWriteRequest) -> Result<SubmitOutcome, Refusal> {
        // 1. Business idempotency check by stable logical request ID (recovery index) and GA-3 call key.
        if let Some(existing) = self.writer.group.recovery_index.get(&req.logical_write_id) {
            if existing.request_digest != req.request_digest {
                return Err(Refusal::new(
                    crate::words::CALL_ID_REUSED,
                    "logical write id was already committed for a different request",
                ));
            }
            return Ok(SubmitOutcome::AlreadyCommitted(existing.clone()));
        }
        if let Some(existing_id) = self.writer.group.call_to_logical.get(&req.plan.header.call)
            && let Some(existing) = self.writer.group.recovery_index.get(existing_id)
        {
            if existing.request_digest != req.request_digest {
                return Err(Refusal::new(
                    crate::words::CALL_ID_REUSED,
                    "call id was already committed for a different request",
                ));
            }
            return Ok(SubmitOutcome::AlreadyCommitted(existing.clone()));
        }
        let before = self.store.snapshot();
        if let Some(kept) = call_key::find_call(&before, &req.plan.header.call) {
            if kept.request != req.request_digest {
                return Err(Refusal::new(
                    crate::words::CALL_ID_REUSED,
                    "the call id was used for another request",
                ));
            }
            if !matches!(kept.end, ReceiptEnd::Held | ReceiptEnd::IntentWritten) {
                let receipt =
                    receipt::read_receipt(&before, &kept.receipt).unwrap_or_else(|| Receipt {
                        id: kept.receipt,
                        call: kept.call,
                        verb: req.plan.header.verb.clone(),
                        actor: req.plan.header.actor,
                        for_whom: req.plan.header.for_whom,
                        place: req.plan.header.place,
                        at: req.enqueued_at.recording,
                        machine: self.machine,
                        under: req.plan.header.under.clone(),
                        end: kept.end,
                        word: None,
                        changed: Vec::new(),
                        acts: Vec::new(),
                        outer: None,
                        proved: None,
                        made_with: None,
                        carried: None,
                        cost: None,
                        partial: false,
                        versions_beside: Vec::new(),
                    });
                let recovered = RecoveredSlotOutcome {
                    logical_write_id: req.logical_write_id,
                    call: kept.call,
                    request_digest: kept.request,
                    seq: kept.seq,
                    receipt,
                    proof_status: ProofStatus::DirectUnsigned,
                    batch_seq: None,
                    leaf_index: None,
                    opted_out: false,
                    acknowledged: true,
                };
                return Ok(SubmitOutcome::AlreadyCommitted(recovered));
            }
        }
        // Check if already waiting in the volatile queue.
        if let Some(queued) = self.writer.group.pending.iter().find(|q| {
            q.req.logical_write_id == req.logical_write_id
                || q.req.plan.header.call == req.plan.header.call
        }) {
            if queued.req.request_digest != req.request_digest {
                return Err(Refusal::new(
                    crate::words::CALL_ID_REUSED,
                    "queued logical write id was reused for a different request",
                ));
            }
            let due = self
                .group_commit_due_at()
                .unwrap_or(queued.req.enqueued_at.recording);
            return Ok(SubmitOutcome::QueuedProvisional {
                logical_write_id: queued.req.logical_write_id,
                queued_at: queued.req.enqueued_at.recording,
                flush_due_at: due,
                persisted: false,
            });
        }

        // 2. Bind effective policy at admission; flush prior queue if policy or key changed.
        let policy = self.sync_policy_and_key_before_admission(req.enqueued_at)?;

        // 3. Direct/immediate path when window == 0, ineligible, invalid policy, or carries signed acts/erases.
        let has_erase_or_setting = req.plan.batch.wants.iter().any(|w| match w {
            Want::Put(d) => {
                d.key.table.is_under(&SETTING) || d.kind == core_memory::shapes::KIND_ERASE_MARK
            }
            Want::Delete(k) => k.table.is_under(&SETTING),
            Want::Owe { .. } => false,
        });
        let can_group = policy.valid
            && policy.commit_window_ms > 0
            && req.write_class.is_eligible_under(policy.eligibility)
            && req.plan.acts.is_empty()
            && req.plan.arrived.is_empty()
            && req.plan.clear.is_empty()
            && req.plan.end == ReceiptEnd::Applied
            && !has_erase_or_setting;

        if !can_group {
            if !self.writer.group.pending.is_empty() {
                self.flush_group_commit(FlushReason::WriterFence, req.enqueued_at)?;
            }
            let outcome = self.commit_direct_group_request(req, policy)?;
            return Ok(SubmitOutcome::Committed(outcome));
        }

        // 4. Compatible batch-eligible write: check if queue has a different policy opt_out/window binding.
        if let Some(first) = self.writer.group.pending.first()
            && (first.bound_policy.opt_out != policy.opt_out
                || first.bound_policy.suite != policy.suite
                || first.bound_policy.policy_revision != policy.policy_revision)
        {
            self.flush_group_commit(FlushReason::PolicyOrKeyChange, req.enqueued_at)?;
        }

        let logical_write_id = req.logical_write_id;
        let enqueued_at = req.enqueued_at;
        let est = estimate_plan_bytes(&req.plan);
        self.writer.group.pending.push(QueuedWrite {
            req,
            bound_policy: policy,
        });
        self.writer.group.pending_bytes += est;
        self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
        self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;

        let pressure = self.writer.group.pending.len() >= self.writer.group.limits.max_entries
            || self.writer.group.pending_bytes >= self.writer.group.limits.max_bytes;
        let oldest_due = self.group_commit_due_at().unwrap_or(enqueued_at.recording);
        let window_elapsed = enqueued_at.recording >= oldest_due;

        if pressure || window_elapsed {
            let reason = if pressure {
                FlushReason::ResourcePressure
            } else {
                FlushReason::WindowElapsed
            };
            let report = self.flush_group_commit(reason, enqueued_at)?;
            if let Some(slot) = report
                .outcomes
                .into_iter()
                .find(|o| o.logical_write_id == logical_write_id)
            {
                return Ok(SubmitOutcome::Committed(slot));
            }
        }

        Ok(SubmitOutcome::QueuedProvisional {
            logical_write_id,
            queued_at: enqueued_at.recording,
            flush_due_at: oldest_due,
            persisted: false,
        })
    }

    /// Direct/immediate path for writes outside group policy or when `gate.data.commit_window_ms == 0`.
    /// Preserves CAS, authority recheck, GA-3 business idempotency, and honest opted-out / direct v1 evidence.
    fn commit_direct_group_request(
        &mut self,
        req: GroupWriteRequest,
        policy: crate::tables::GroupCommitPolicy,
    ) -> Result<SlotCommitOutcome, Refusal> {
        let before = self.store.snapshot();
        if self.folded.store_seq != before.seq() {
            return Err(Refusal::new(
                crate::words::STALE,
                "the folded state is behind the store; fold before a commit",
            ));
        }
        if let Err(refusal) =
            recheck_group_authority(&self.folded, &req.plan.header, req.enqueued_at)
        {
            return Ok(SlotCommitOutcome {
                logical_write_id: req.logical_write_id,
                call: req.plan.header.call,
                status: SlotOutcomeStatus::AuthorityRefused { refusal },
                persisted: false,
                queue_delay_ms: 0,
            });
        }
        if req
            .plan
            .batch
            .expects
            .iter()
            .any(|exp| !check_expectation_on_view(&before, exp))
        {
            return Ok(SlotCommitOutcome {
                logical_write_id: req.logical_write_id,
                call: req.plan.header.call,
                status: SlotOutcomeStatus::CasConflict {
                    refusal: Refusal::new(
                        crate::words::STALE,
                        "expected row version did not match on direct commit",
                    ),
                },
                persisted: false,
                queue_delay_ms: 0,
            });
        }
        let payload_commitment = req
            .payload_commitment
            .unwrap_or_else(|| compute_plan_payload_commitment(&req.plan));
        let mut ctx = DirectGroupCommitCtx {
            logical_write_id: req.logical_write_id,
            request_digest: req.request_digest,
            policy,
            payload_commitment,
            outcome: None,
        };
        land_with_outcomes(
            self,
            req.plan,
            req.enqueued_at,
            Some(req.request_digest),
            Said::default(),
            false,
            None,
            Some(&mut ctx),
        )?;
        Ok(ctx
            .outcome
            .expect("direct group commit produced slot outcome"))
    }

    /// Flushes the queued compatible logical writes atomically:
    /// 1. Rechecks authority and CAS (`Expected`) revisions in writer order on a staged overlay.
    /// 2. Signs ONE v2 group-commit batch root for the accepted ordered set (unless opted out).
    /// 3. Commits proofs, per-slot outcomes, cursor, recovery index, and business rows atomically
    ///    in ONE Store transaction before final ACK.
    /// 4. On signing failure, aborts with retryable `gate.receipt_sign_retryable` and ZERO unsafe
    ///    fallback or partial root.
    pub fn flush_group_commit(
        &mut self,
        reason: FlushReason,
        times: Times,
    ) -> Result<GroupFlushReport, Refusal> {
        let mut archival_flushed = 0usize;
        if self.writer.group.pending.is_empty() {
            if matches!(
                reason,
                FlushReason::PublishPushReleaseBarrier | FlushReason::OrderlyClose
            ) {
                archival_flushed = self.flush_archival_signatures(times)?;
                if archival_flushed > 0 {
                    self.writer.group.telemetry.last_flush_reason = Some(reason);
                }
            }
            return Ok(GroupFlushReport {
                reason,
                batch_seq: None,
                committed_seq: None,
                outcomes: Vec::new(),
                metrics: None,
                bundle: None,
                archival_flushed,
            });
        }

        let before = self.store.snapshot();
        if self.folded.store_seq != before.seq() {
            return Err(Refusal::new(
                crate::words::STALE,
                "the folded state is behind the store; fold before a commit",
            ));
        }
        let queued = std::mem::take(&mut self.writer.group.pending);
        let saved_bytes = std::mem::replace(&mut self.writer.group.pending_bytes, 0);
        self.writer.group.telemetry.queued_entries = 0;
        self.writer.group.telemetry.queued_bytes = 0;

        let batch_policy = queued[0].bound_policy;
        let oldest_moment = queued[0].req.enqueued_at.recording;
        let actual_window_ms = times.recording.0.saturating_sub(oldest_moment.0);
        let seq = before.seq() + 1;
        let batch_seq = self.writer.group.next_batch_seq;
        let term_or_cut = self.writer.group.term_or_cut;

        let mut overlay = CommitOverlay {
            before: &before,
            staged: std::collections::BTreeMap::new(),
        };
        let mut store_expects: Vec<Expectation> = Vec::new();
        let mut pinned_before_keys: std::collections::BTreeSet<RowKey> =
            std::collections::BTreeSet::new();
        let mut all_ops: Vec<Op> = Vec::new();

        struct AcceptedSlot {
            logical_write_id: Id,
            call: crate::types::CallId,
            request_digest: Id,
            payload_commitment: Id,
            receipt: Receipt,
            travelling_lines: Vec<(core_rows::scope::Place, ReceiptLine)>,
            queue_delay_ms: u64,
            stamp: Stamp,
        }

        let mut accepted: Vec<AcceptedSlot> = Vec::new();
        let mut rejected_outcomes: Vec<SlotCommitOutcome> = Vec::new();

        for entry in &queued {
            let req = &entry.req;
            let delay_ms = times
                .recording
                .0
                .saturating_sub(req.enqueued_at.recording.0);

            // Recheck GA-3 business idempotency on staged overlay.
            if let Some(kept) = call_key::find_call(&overlay, &req.plan.header.call) {
                if kept.request != req.request_digest {
                    rejected_outcomes.push(SlotCommitOutcome {
                        logical_write_id: req.logical_write_id,
                        call: req.plan.header.call,
                        status: SlotOutcomeStatus::CasConflict {
                            refusal: Refusal::new(
                                crate::words::CALL_ID_REUSED,
                                "call id reused inside group commit batch",
                            ),
                        },
                        persisted: false,
                        queue_delay_ms: delay_ms,
                    });
                    continue;
                }
            }

            // Recheck authority on the live folded state right before commit.
            if let Err(refusal) = recheck_group_authority(&self.folded, &req.plan.header, times) {
                rejected_outcomes.push(SlotCommitOutcome {
                    logical_write_id: req.logical_write_id,
                    call: req.plan.header.call,
                    status: SlotOutcomeStatus::AuthorityRefused { refusal },
                    persisted: false,
                    queue_delay_ms: delay_ms,
                });
                continue;
            }

            // Recheck CAS (`Expected`) revisions on the staged overlay in writer order.
            let cas_ok = req
                .plan
                .batch
                .expects
                .iter()
                .all(|exp| check_expectation_on_view(&overlay, exp));
            if !cas_ok {
                rejected_outcomes.push(SlotCommitOutcome {
                    logical_write_id: req.logical_write_id,
                    call: req.plan.header.call,
                    status: SlotOutcomeStatus::CasConflict {
                        refusal: Refusal::new(
                            crate::words::STALE,
                            "CAS expectation failed against prior staged write in group commit",
                        ),
                    },
                    persisted: false,
                    queue_delay_ms: delay_ms,
                });
                continue;
            }

            // Recheck writer identity rules on staged overlay.
            if let Err(refusal) =
                check::check_writers(&overlay, &req.plan.batch, &req.plan.header.actor.id)
            {
                rejected_outcomes.push(SlotCommitOutcome {
                    logical_write_id: req.logical_write_id,
                    call: req.plan.header.call,
                    status: SlotOutcomeStatus::AuthorityRefused { refusal },
                    persisted: false,
                    queue_delay_ms: delay_ms,
                });
                continue;
            }

            let receipt_id =
                receipt::receipt_id(&overlay, &self.machine, &req.plan.header.call, req.plan.end);
            let stamp_when = core_replica::stamp_from(
                &overlay,
                &self.tables.kinds,
                &req.plan.batch,
                times.recording,
            );
            let stamp = Stamp {
                who: req.plan.header.actor.id,
                when: stamp_when,
                basis: receipt_id.0,
                machine: self.machine,
            };

            let call_batch = match call_key::rows(
                &overlay,
                &req.plan.header,
                req.plan.end,
                req.request_digest,
                receipt_id,
                seq,
                req.plan.keep_answer.clone(),
            ) {
                Ok(b) => b,
                Err(refusal) => {
                    rejected_outcomes.push(SlotCommitOutcome {
                        logical_write_id: req.logical_write_id,
                        call: req.plan.header.call,
                        status: SlotOutcomeStatus::CasConflict { refusal },
                        persisted: false,
                        queue_delay_ms: delay_ms,
                    });
                    continue;
                }
            };

            // Preserve original `before` expectations for every key touched by this write so the
            // atomic Store commit verifies serializability against `before` without rejecting
            // intra-batch chained CAS updates that already passed on `overlay`.
            let mut combined_batch = req.plan.batch.clone().and(call_batch);
            let owed = match hook::owed(
                &overlay,
                &self.tables,
                &combined_batch,
                &[],
                times.recording,
                &self.known_zones,
            ) {
                Ok(owed) => owed,
                Err(refusal) => {
                    rejected_outcomes.push(SlotCommitOutcome {
                        logical_write_id: req.logical_write_id,
                        call: req.plan.header.call,
                        status: SlotOutcomeStatus::AuthorityRefused { refusal },
                        persisted: false,
                        queue_delay_ms: delay_ms,
                    });
                    continue;
                }
            };
            combined_batch = combined_batch.and(owed);
            let local_versions = core_replica::versions_beside::for_local_commit(
                &overlay,
                &self.tables.kinds,
                &combined_batch,
                &[],
                false,
                &stamp,
            );
            combined_batch = combined_batch.and(local_versions);
            for exp in &combined_batch.expects {
                if !overlay.staged.contains_key(&exp.key)
                    && pinned_before_keys.insert(exp.key.clone())
                {
                    store_expects.push(exp.clone());
                }
            }
            let mut stamped = Change::from_batch(combined_batch, &stamp);
            finalize_document_heads(&overlay, &mut stamped.ops);
            // Compute receipt::changed against the staged overlay BEFORE applying this slot's ops
            // so intra-batch create+delete and update+delete record accurate changed keys,
            // travelling lines, and signed place commitments.
            let changed = receipt::changed(&overlay, &stamped.ops);
            for op in &stamped.ops {
                match op {
                    Op::Put { key, row } => {
                        if !overlay.staged.contains_key(key)
                            && pinned_before_keys.insert(key.clone())
                        {
                            let is = match before.get(key) {
                                Some(prev) => Expected::Version(prev.version()),
                                None => Expected::Absent,
                            };
                            store_expects.push(Expectation {
                                key: key.clone(),
                                is,
                            });
                        }
                        overlay.staged.insert(key.clone(), Some(row.clone()));
                    }
                    Op::Delete { key } => {
                        if !overlay.staged.contains_key(key)
                            && pinned_before_keys.insert(key.clone())
                        {
                            let is = match before.get(key) {
                                Some(prev) => Expected::Version(prev.version()),
                                None => Expected::Absent,
                            };
                            store_expects.push(Expectation {
                                key: key.clone(),
                                is,
                            });
                        }
                        overlay.staged.insert(key.clone(), None);
                    }
                    _ => {}
                }
            }
            let receipt = Receipt {
                id: receipt_id,
                call: req.plan.header.call,
                verb: req.plan.header.verb.clone(),
                actor: req.plan.header.actor,
                for_whom: req.plan.header.for_whom,
                place: req.plan.header.place,
                at: stamp.when,
                machine: self.machine,
                under: req.plan.header.under.clone(),
                end: req.plan.end,
                word: req.plan.word.clone(),
                changed: changed.iter().map(|c| c.key.clone()).collect(),
                acts: Vec::new(),
                outer: match &req.plan.header.origin {
                    Origin::Nested { outer, .. } => Some(*outer),
                    _ => None,
                },
                proved: req.plan.header.proved.map(|how| how.says().to_string()),
                made_with: None,
                carried: match &req.plan.header.origin {
                    Origin::Nested { carried, .. } => carried.clone(),
                    _ => None,
                },
                cost: None,
                partial: false,
                versions_beside: Vec::new(),
            };
            let (receipt_rows, travelling_lines) =
                receipt::rows(&receipt, &changed, &stamp, &self.tables.kinds);
            if pinned_before_keys.insert(receipt_rows[0].0.clone()) {
                store_expects.push(Expectation {
                    key: receipt_rows[0].0.clone(),
                    is: Expected::Absent,
                });
            }
            for (k, r) in &receipt_rows {
                overlay.staged.insert(k.clone(), Some(r.clone()));
            }
            all_ops.extend(stamped.ops);
            all_ops.extend(
                receipt_rows
                    .into_iter()
                    .map(|(key, row)| Op::Put { key, row }),
            );

            let payload_commit = req
                .payload_commitment
                .unwrap_or_else(|| compute_plan_payload_commitment(&req.plan));
            accepted.push(AcceptedSlot {
                logical_write_id: req.logical_write_id,
                call: req.plan.header.call,
                request_digest: req.request_digest,
                payload_commitment: payload_commit,
                receipt,
                travelling_lines,
                queue_delay_ms: delay_ms,
                stamp,
            });
        }

        // If every queued write lost CAS or failed authority recheck: commit nothing.
        if accepted.is_empty() {
            if let Some(refusal) = before.fault() {
                self.writer.group.pending = queued;
                self.writer.group.pending_bytes = saved_bytes;
                self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
                self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
                return Err(refusal);
            }
            if let Err(r) = nothing_unread(self) {
                self.writer.group.pending = queued;
                self.writer.group.pending_bytes = saved_bytes;
                self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
                self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
                return Err(r);
            }
            if matches!(
                reason,
                FlushReason::PublishPushReleaseBarrier | FlushReason::OrderlyClose
            ) {
                archival_flushed = self.flush_archival_signatures(times)?;
            }
            return Ok(GroupFlushReport {
                reason,
                batch_seq: None,
                committed_seq: None,
                outcomes: rejected_outcomes,
                metrics: None,
                bundle: None,
                archival_flushed,
            });
        }

        // Sign ONE batch root for the entire accepted ordered set (unless opted out).
        let vault_id = core_vault::log::identity(&before)
            .map(|i| i.vault)
            .unwrap_or(core_vault::VaultId(self.machine));
        let mut proof_ops: Vec<Op> = Vec::new();
        let mut signed_bundle: Option<ReceiptBatchBundle> = None;
        let hot_suite = batch_policy.suite.hot_suite();
        let tree_size = accepted.len() as u32;

        if !batch_policy.opt_out {
            let Some((key_handle, pinned)) = self.resolve_group_signing_key(&before) else {
                // Restore pending queue so caller may retry once signer/pin is restored; zero unsafe fallback!
                self.writer.group.pending = queued;
                self.writer.group.pending_bytes = saved_bytes;
                self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
                self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
                return Err(Refusal::new(
                    words::RECEIPT_SIGN_RETRYABLE,
                    "group-commit signing key or trusted pin unavailable; retryable with zero unsafe fallback",
                ));
            };
            let meta = BatchMetadata {
                vault: vault_id,
                machine: self.machine,
                term_or_cut,
                batch_seq,
                suite: hot_suite,
                policy_revision: batch_policy.policy_revision,
            };
            let leaf_inputs: Vec<BatchLeafInput<'_>> = accepted
                .iter()
                .map(|slot| BatchLeafInput {
                    logical_write_id: slot.logical_write_id,
                    receipt: &slot.receipt,
                    payload_commitment: slot.payload_commitment,
                    travelling_lines: &slot.travelling_lines,
                })
                .collect();
            let bundle = match receipt::build_and_sign_receipt_batch(
                meta,
                &leaf_inputs,
                &self.keystore,
                &key_handle,
                Some(&pinned),
            ) {
                Ok(b) => b,
                Err(err) => {
                    self.writer.group.pending = queued;
                    self.writer.group.pending_bytes = saved_bytes;
                    self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
                    self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
                    return Err(Refusal::new(
                        words::RECEIPT_SIGN_RETRYABLE,
                        format!(
                            "group-commit root signing failed ({err:?}); retryable with zero unsafe fallback"
                        ),
                    ));
                }
            };
            let receipt_refs: Vec<&Receipt> = accepted.iter().map(|s| &s.receipt).collect();
            let batch_stamp = Stamp {
                who: self.machine,
                when: times.recording,
                basis: bundle.signed_batch.head.merkle_root,
                machine: self.machine,
            };
            let sig_rows = receipt::batch_signature_rows(&bundle, &receipt_refs, &batch_stamp);
            proof_ops.extend(sig_rows.into_iter().map(|(key, row)| Op::Put { key, row }));
            signed_bundle = Some(bundle);
        }

        let proof_bytes = serialized_ops_bytes(&proof_ops);
        all_ops.extend(proof_ops);

        // Persist per-slot recovery index entries & group-commit cursor atomically inside the SAME Store commit.
        let cursor_stamp = Stamp {
            who: self.machine,
            when: times.recording,
            basis: signed_bundle
                .as_ref()
                .map(|b| b.signed_batch.head.merkle_root)
                .unwrap_or(accepted[0].receipt.id.0),
            machine: self.machine,
        };
        let mut recovered_slots: Vec<RecoveredSlotOutcome> = Vec::with_capacity(accepted.len());
        let mut outcomes: Vec<SlotCommitOutcome> =
            Vec::with_capacity(accepted.len() + rejected_outcomes.len());

        for (leaf_idx, slot) in accepted.iter().enumerate() {
            let leaf_index = leaf_idx as u32;
            let status = if batch_policy.opt_out {
                ProofStatus::IntentionallyUnreceiptedOptOut
            } else if batch_policy.suite.requires_archival_slh_dsa() {
                ProofStatus::GroupBatchV2HotPendingArchival {
                    batch_seq,
                    leaf_index,
                    tree_size,
                    suite: hot_suite,
                    policy_revision: batch_policy.policy_revision,
                }
            } else {
                ProofStatus::GroupBatchV2DualSlhDsa {
                    batch_seq,
                    leaf_index,
                    tree_size,
                    policy_revision: batch_policy.policy_revision,
                }
            };
            let rec = RecoveredSlotOutcome {
                logical_write_id: slot.logical_write_id,
                call: slot.call,
                request_digest: slot.request_digest,
                seq,
                receipt: slot.receipt.clone(),
                proof_status: status,
                batch_seq: Some(batch_seq),
                leaf_index: Some(leaf_index),
                opted_out: batch_policy.opt_out,
                acknowledged: false,
            };
            let body = core_rows::form::encode(&rec).expect("recovered slot encodes");
            all_ops.push(Op::Put {
                key: group_slot_key(&slot.logical_write_id),
                row: Row::new(
                    crate::kinds::KIND_LOCAL,
                    crate::open::vault_place(),
                    slot.stamp,
                    body,
                ),
            });
            recovered_slots.push(rec);
            outcomes.push(SlotCommitOutcome {
                logical_write_id: slot.logical_write_id,
                call: slot.call,
                status: SlotOutcomeStatus::Committed {
                    seq,
                    receipt: slot.receipt.clone(),
                    proof_status: status,
                    batch_seq: Some(batch_seq),
                    leaf_index: Some(leaf_index),
                    opted_out: batch_policy.opt_out,
                },
                persisted: true,
                queue_delay_ms: slot.queue_delay_ms,
            });
        }

        // Prepare updated cursor row (including pending archival head when FastPq is active).
        let mut next_pending_archival = self.writer.group.pending_archival.clone();
        if let Some(bundle) = &signed_bundle
            && batch_policy.suite.requires_archival_slh_dsa()
        {
            next_pending_archival.push(bundle.signed_batch.head.clone());
        }
        let cursor_row = GroupCommitCursorRow {
            term_or_cut,
            next_batch_seq: batch_seq + 1,
            policy_revision: batch_policy.policy_revision,
            epochs: self.export_policy_epochs_up_to(batch_policy.policy_revision),
            compacted_proof_horizon: self.writer.group.compacted_proof_horizon,
            pending_archival_heads: next_pending_archival.clone(),
            last_suite: Some(batch_policy.suite),
        };
        let cursor_body = core_rows::form::encode(&cursor_row).expect("cursor row encodes");
        all_ops.push(Op::Put {
            key: group_cursor_key(),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                cursor_stamp,
                cursor_body,
            ),
        });

        let total_bytes = serialized_ops_bytes(&all_ops);
        if let Err(r) = nothing_unread(self) {
            self.writer.group.pending = queued;
            self.writer.group.pending_bytes = saved_bytes;
            self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
            self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
            return Err(r);
        }

        // Atomic Store commit BEFORE final ACK.
        let proof = match self.writer.handle.apply_proved(Change {
            expects: store_expects,
            ops: all_ops,
        }) {
            Ok(proof) => proof,
            Err(r) => {
                self.writer.group.pending = queued;
                self.writer.group.pending_bytes = saved_bytes;
                self.writer.group.telemetry.queued_entries = self.writer.group.pending.len();
                self.writer.group.telemetry.queued_bytes = self.writer.group.pending_bytes;
                return Err(if r.word == core_rows::store::words::STALE {
                    Refusal::new(crate::words::STALE, r.why)
                } else {
                    r
                });
            }
        };
        let committed = proof.committed();
        self.writer.last = Some(proof);
        std::sync::Arc::make_mut(&mut self.folded).store_seq = committed.seq;
        self.refresh_read_handle();
        self.writer.group.next_batch_seq = batch_seq + 1;
        self.writer.group.pending_archival = next_pending_archival;
        self.writer.group.telemetry.pending_archival_batches =
            self.writer.group.pending_archival.len();

        for rec in recovered_slots {
            self.writer
                .group
                .call_to_logical
                .insert(rec.call, rec.logical_write_id);
            self.writer
                .group
                .receipt_to_slot
                .insert(rec.receipt.id, rec.logical_write_id);
            self.writer
                .group
                .recovery_index
                .insert(rec.logical_write_id, rec);
        }

        let batch_proof_status = if batch_policy.opt_out {
            ProofStatus::IntentionallyUnreceiptedOptOut
        } else if batch_policy.suite.requires_archival_slh_dsa() {
            ProofStatus::GroupBatchV2HotPendingArchival {
                batch_seq,
                leaf_index: 0,
                tree_size,
                suite: hot_suite,
                policy_revision: batch_policy.policy_revision,
            }
        } else {
            ProofStatus::GroupBatchV2DualSlhDsa {
                batch_seq,
                leaf_index: 0,
                tree_size,
                policy_revision: batch_policy.policy_revision,
            }
        };
        let mut metrics = GroupCommitBatchMetrics {
            batch_seq,
            flush_reason: reason,
            entry_count: tree_size,
            rejected_count: rejected_outcomes.len() as u32,
            queue_delays_ms: accepted.iter().map(|s| s.queue_delay_ms).collect(),
            actual_commit_window_ms: actual_window_ms,
            total_bytes,
            proof_bytes,
            signature_count: u32::from(!batch_policy.opt_out),
            archival_signature_count: 0,
            suite: (!batch_policy.opt_out).then_some(hot_suite),
            policy_revision: batch_policy.policy_revision,
            proof_status: batch_proof_status,
        };
        self.writer
            .group
            .telemetry
            .record_group_batch(metrics.clone());
        outcomes.extend(rejected_outcomes);

        // Mandatory CL-4=A archival flush on publish/push/release or orderly close: run BEFORE
        // finalizing returned outcomes and metrics so ProofStatus and archival_signature_count
        // accurately reflect the completed archival seal.
        if matches!(
            reason,
            FlushReason::PublishPushReleaseBarrier | FlushReason::OrderlyClose
        ) {
            archival_flushed = self.flush_archival_signatures(times)?;
            if let Some(updated_metrics) = self
                .writer
                .group
                .telemetry
                .batches
                .iter()
                .rev()
                .find(|b| b.batch_seq == batch_seq)
                .cloned()
            {
                metrics = updated_metrics;
            }
            for outcome in &mut outcomes {
                if let SlotOutcomeStatus::Committed {
                    ref mut proof_status,
                    ..
                } = outcome.status
                    && let Some(rec) = self
                        .writer
                        .group
                        .recovery_index
                        .get(&outcome.logical_write_id)
                {
                    *proof_status = rec.proof_status;
                }
            }
        }

        Ok(GroupFlushReport {
            reason,
            batch_seq: Some(batch_seq),
            committed_seq: Some(committed.seq),
            outcomes,
            metrics: Some(metrics),
            bundle: signed_bundle,
            archival_flushed,
        })
    }

    /// Flushes queued writes only if the oldest queued write's `gate.data.commit_window_ms` window
    /// has elapsed on `times.recording`. Never blocks or sleeps on a timer.
    pub fn flush_group_commit_if_due(
        &mut self,
        times: Times,
    ) -> Result<Option<GroupFlushReport>, Refusal> {
        let Some(due) = self.group_commit_due_at() else {
            return Ok(None);
        };
        if times.recording < due {
            return Ok(None);
        }
        self.flush_group_commit(FlushReason::WindowElapsed, times)
            .map(Some)
    }

    /// Advances the writer fence (`term_or_cut`), flushing any queued writes under the previous fence first.
    pub fn advance_writer_fence(&mut self, times: Times) -> Result<GroupFlushReport, Refusal> {
        let report = self.flush_group_commit(FlushReason::WriterFence, times)?;
        self.writer.group.term_or_cut = self.writer.group.term_or_cut.saturating_add(1);
        Ok(report)
    }

    /// Read barrier: flushes queued writes so a dependent read observes committed Store state.
    pub fn read_barrier(&mut self, times: Times) -> Result<GroupFlushReport, Refusal> {
        self.flush_group_commit(FlushReason::ReadBarrier, times)
    }

    /// Executes off-path `SLH-DSA-SHA2-256s` archival signing for all committed `FastPq` batches
    /// awaiting archival sealing (`CL-4=A`). Persists archival seals atomically and refuses with
    /// retryable `gate.receipt_sign_retryable` if SLH-DSA signing is unavailable (zero unsafe fallback).
    pub fn flush_archival_signatures(&mut self, times: Times) -> Result<usize, Refusal> {
        if self.writer.group.pending_archival.is_empty() {
            return Ok(0);
        }
        let before = self.store.snapshot();
        if self.folded.store_seq != before.seq() {
            return Err(Refusal::new(
                crate::words::STALE,
                "the folded state is behind the store; fold before archival signing",
            ));
        }
        let Some((key_handle, pinned)) = self.resolve_group_signing_key(&before) else {
            return Err(Refusal::new(
                words::RECEIPT_SIGN_RETRYABLE,
                "archival SLH-DSA-SHA2-256s signing key or pin unavailable; publish/push/release blocked",
            ));
        };

        let heads = self.writer.group.pending_archival.clone();
        let mut sealed: Vec<(u64, SignedReceiptBatch, Vec<u8>)> = Vec::with_capacity(heads.len());
        for head in &heads {
            let archival = receipt::sign_archival_slh_dsa_batch(
                head,
                &self.keystore,
                &key_handle,
                Some(&pinned),
                None,
            )
            .map_err(|err| {
                Refusal::new(
                    words::RECEIPT_SIGN_RETRYABLE,
                    format!("archival SLH-DSA-SHA2-256s signing failed ({err:?}); publish/push/release blocked"),
                )
            })?;
            let encoded = receipt::encode_signed_batch(&archival).map_err(|err| {
                Refusal::new(
                    words::RECEIPT_SIGN_RETRYABLE,
                    format!("archival batch failed canonical encoding: {err:?}"),
                )
            })?;
            sealed.push((head.batch_seq, archival, encoded));
        }

        let stamp = Stamp {
            who: self.machine,
            when: times.recording,
            basis: sealed.last().expect("non-empty").1.head.merkle_root,
            machine: self.machine,
        };
        let mut ops: Vec<Op> = Vec::with_capacity(sealed.len() + 1);
        for (batch_seq, _, encoded) in &sealed {
            ops.push(Op::Put {
                key: group_archival_key(*batch_seq),
                row: Row::new(
                    crate::kinds::KIND_LOCAL,
                    crate::open::vault_place(),
                    stamp,
                    encoded.clone(),
                ),
            });
        }

        // Update persisted recovery-index slots to GroupBatchV2ArchivalSealed.
        let sealed_seqs: std::collections::BTreeSet<u64> =
            sealed.iter().map(|(seq, _, _)| *seq).collect();
        let mut updated_slots: Vec<RecoveredSlotOutcome> = Vec::new();
        for rec in self.writer.group.recovery_index.values() {
            if let Some(bseq) = rec.batch_seq
                && sealed_seqs.contains(&bseq)
                && let ProofStatus::GroupBatchV2HotPendingArchival {
                    batch_seq,
                    leaf_index,
                    tree_size,
                    suite,
                    policy_revision,
                } = rec.proof_status
            {
                let mut next = rec.clone();
                next.proof_status = ProofStatus::GroupBatchV2ArchivalSealed {
                    batch_seq,
                    leaf_index,
                    tree_size,
                    hot_suite: suite,
                    archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                    policy_revision,
                };
                let body = core_rows::form::encode(&next).expect("recovered slot encodes");
                ops.push(Op::Put {
                    key: group_slot_key(&next.logical_write_id),
                    row: Row::new(
                        crate::kinds::KIND_LOCAL,
                        crate::open::vault_place(),
                        stamp,
                        body,
                    ),
                });
                updated_slots.push(next);
            }
        }

        let cursor_row = GroupCommitCursorRow {
            term_or_cut: self.writer.group.term_or_cut,
            next_batch_seq: self.writer.group.next_batch_seq,
            policy_revision: self.writer.group.policy_revision,
            epochs: self.export_policy_epochs(),
            compacted_proof_horizon: self.writer.group.compacted_proof_horizon,
            pending_archival_heads: Vec::new(),
            last_suite: self.writer.group.last_bound_suite,
        };
        ops.push(Op::Put {
            key: group_cursor_key(),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                stamp,
                core_rows::form::encode(&cursor_row).expect("cursor encodes"),
            ),
        });

        let proof = self.writer.handle.apply_proved(Change {
            expects: Vec::new(),
            ops,
        })?;
        let committed = proof.committed();
        self.writer.last = Some(proof);
        std::sync::Arc::make_mut(&mut self.folded).store_seq = committed.seq;
        self.refresh_read_handle();
        self.writer.group.pending_archival.clear();
        self.writer.group.telemetry.pending_archival_batches = 0;

        let count = sealed.len();
        for (batch_seq, archival, encoded) in sealed {
            self.writer.group.archival_seals.insert(batch_seq, archival);
            self.writer
                .group
                .telemetry
                .record_archival_sealed(batch_seq, encoded.len() as u64);
        }
        for rec in updated_slots {
            self.writer
                .group
                .recovery_index
                .insert(rec.logical_write_id, rec);
        }
        Ok(count)
    }

    /// Mandatory `CL-4=A` flush barrier before publish, push, or release: flushes any queued
    /// writes AND completes all off-path `SLH-DSA-SHA2-256s` archival signatures.
    pub fn publish_push_release_barrier(
        &mut self,
        times: Times,
    ) -> Result<GroupFlushReport, Refusal> {
        self.flush_group_commit(FlushReason::PublishPushReleaseBarrier, times)
    }

    /// Orderly close barrier: flushes queued writes and drains off-path archival signatures cleanly.
    pub fn orderly_close_group_commit(
        &mut self,
        times: Times,
    ) -> Result<GroupFlushReport, Refusal> {
        self.flush_group_commit(FlushReason::OrderlyClose, times)
    }

    /// Compaction proof-retention handler:
    /// - Under `gate.receipt.retention = "retain_with_compaction"`: retains ALL stored proofs and
    ///   place openings across compaction (returns `Ok(0)` pruned).
    /// - Under `gate.receipt.retention = "explicit_unavailable"`: records explicit unavailability
    ///   markers for proofs from commits `< before_seq` before pruning their stored proof rows, so
    ///   verification truthfully reports explicit unavailability and NEVER fakes verification.
    pub fn compact_group_proofs_under_policy(
        &mut self,
        before_seq: u64,
        times: Times,
    ) -> Result<usize, Refusal> {
        let policy = self.group_commit_policy();
        if policy.retention == crate::tables::ReceiptRetentionPolicy::RetainWithCompaction {
            return Ok(0);
        }
        let before = self.store.snapshot();
        if self.folded.store_seq != before.seq() {
            return Err(Refusal::new(
                crate::words::STALE,
                "folded state behind store before proof compaction",
            ));
        }
        let stamp = Stamp {
            who: self.machine,
            when: times.recording,
            basis: Id::of(
                PURPOSE_GROUP_COMMIT_PAYLOAD,
                &[b"compact_proofs", &before_seq.to_le_bytes()],
            ),
            machine: self.machine,
        };
        let mut ops = Vec::new();
        let mut pruned_ids: Vec<(Id, crate::types::ReceiptId)> = Vec::new();

        for (logical_id, rec) in &self.writer.group.recovery_index {
            if rec.seq < before_seq && !rec.opted_out {
                let sig_key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, rec.receipt.id.0);
                if before.get(&sig_key).is_some() {
                    let marker = ProofUnavailableMarker {
                        receipt_id: rec.receipt.id,
                        compacted_before_seq: before_seq,
                        reason: format!(
                            "receipt proof compacted before seq {before_seq} under explicit_unavailable retention"
                        ),
                    };
                    ops.push(Op::Put {
                        key: group_unavailable_key(&rec.receipt.id),
                        row: Row::new(
                            crate::kinds::KIND_LOCAL,
                            crate::open::vault_place(),
                            stamp,
                            core_rows::form::encode(&marker).expect("marker encodes"),
                        ),
                    });
                    ops.push(Op::Delete { key: sig_key });
                    for (raw_key, _) in
                        before.scan(&TABLE_RECEIPT_PLACE_OPENING, &rec.receipt.id.0.to_stored())
                    {
                        ops.push(Op::Delete {
                            key: RowKey::new(TABLE_RECEIPT_PLACE_OPENING, raw_key),
                        });
                    }
                    let mut updated = rec.clone();
                    updated.proof_status = ProofStatus::ExplicitlyUnavailable {
                        compacted_before_seq: before_seq,
                    };
                    ops.push(Op::Put {
                        key: group_slot_key(logical_id),
                        row: Row::new(
                            crate::kinds::KIND_LOCAL,
                            crate::open::vault_place(),
                            stamp,
                            core_rows::form::encode(&updated).expect("updated slot encodes"),
                        ),
                    });
                    pruned_ids.push((*logical_id, rec.receipt.id));
                }
            }
        }
        if let Some(refusal) = before.fault() {
            return Err(refusal);
        }
        nothing_unread(self)?;
        if pruned_ids.is_empty() {
            return Ok(0);
        }
        let new_horizon = self
            .writer
            .group
            .compacted_proof_horizon
            .map_or(before_seq, |prev| prev.max(before_seq));
        let cursor_row = GroupCommitCursorRow {
            term_or_cut: self.writer.group.term_or_cut,
            next_batch_seq: self.writer.group.next_batch_seq,
            policy_revision: self.writer.group.policy_revision,
            epochs: self.export_policy_epochs(),
            compacted_proof_horizon: Some(new_horizon),
            pending_archival_heads: self.writer.group.pending_archival.clone(),
            last_suite: self.writer.group.last_bound_suite,
        };
        ops.push(Op::Put {
            key: group_cursor_key(),
            row: Row::new(
                crate::kinds::KIND_LOCAL,
                crate::open::vault_place(),
                stamp,
                core_rows::form::encode(&cursor_row).expect("cursor encodes"),
            ),
        });
        let proof = self.writer.handle.apply_proved(Change {
            expects: Vec::new(),
            ops,
        })?;
        std::sync::Arc::make_mut(&mut self.folded).store_seq = proof.committed().seq;
        self.refresh_read_handle();
        self.writer.last = Some(proof);
        self.writer.group.compacted_proof_horizon = Some(new_horizon);
        for (logical_id, receipt_id) in &pruned_ids {
            self.writer
                .group
                .unavailable_proofs
                .insert(*receipt_id, before_seq);
            if let Some(rec) = self.writer.group.recovery_index.get_mut(logical_id) {
                rec.proof_status = ProofStatus::ExplicitlyUnavailable {
                    compacted_before_seq: before_seq,
                };
            }
        }
        Ok(pruned_ids.len())
    }

    /// Rebuilds the in-memory group-commit recovery index, cursor, policy epochs, pending archival
    /// queue, and explicit-unavailability markers from durable `TABLE_LOCAL` rows on open / restart.
    /// Advances `term_or_cut` strictly past the last persisted term so post-restart batches carry a
    /// fresh tenure fence; incomplete volatile work is never recovered or committed as a partial root.
    pub(crate) fn recover_group_commit_from_store(&mut self) -> usize {
        let view = self.store.snapshot();
        let mut recovered = 0usize;

        if let Some(row) = view.get(&group_cursor_key())
            && let Some(cursor) = row.read_in_form::<GroupCommitCursorRow>().ok()
        {
            self.writer.group.term_or_cut = cursor.term_or_cut.saturating_add(1);
            self.writer.group.next_batch_seq = cursor.next_batch_seq.max(1);
            self.writer.group.policy_revision = cursor.policy_revision.max(1);
            self.writer.group.compacted_proof_horizon = cursor.compacted_proof_horizon;
            self.writer.group.last_bound_suite = cursor.last_suite;
            for (rev, suites) in cursor.epochs {
                self.writer
                    .group
                    .policy_history
                    .record_epoch(BatchPolicyEpoch::with_suites(rev, suites));
            }
            self.writer.group.pending_archival = cursor.pending_archival_heads;
        }

        for (_, row) in view.scan(&crate::kinds::TABLE_LOCAL, GROUP_COMMIT_ARCHIVAL_PREFIX) {
            if let Ok(archival) = receipt::decode_signed_batch(&row.body) {
                let bseq = archival.head.batch_seq;
                self.writer.group.archival_seals.insert(bseq, archival);
                self.writer
                    .group
                    .pending_archival
                    .retain(|h| h.batch_seq != bseq);
            }
        }
        self.writer.group.telemetry.pending_archival_batches =
            self.writer.group.pending_archival.len();

        for (_, row) in view.scan(&crate::kinds::TABLE_LOCAL, GROUP_COMMIT_UNAVAILABLE_PREFIX) {
            if let Some(marker) = row.read_in_form::<ProofUnavailableMarker>().ok() {
                self.writer
                    .group
                    .unavailable_proofs
                    .insert(marker.receipt_id, marker.compacted_before_seq);
            }
        }

        for (_, row) in view.scan(&crate::kinds::TABLE_LOCAL, GROUP_COMMIT_ERASED_PLACE_PREFIX) {
            if let Ok(marker) = row.read_in_form::<ErasedReceiptPlaceMarker>() {
                self.writer
                    .group
                    .erased_places
                    .entry(marker.receipt_id)
                    .or_default()
                    .insert(marker.place);
            }
        }

        for (_, row) in view.scan(&crate::kinds::TABLE_LOCAL, GROUP_COMMIT_SLOT_PREFIX) {
            if let Some(slot) = row.read_in_form::<RecoveredSlotOutcome>().ok() {
                self.writer
                    .group
                    .call_to_logical
                    .insert(slot.call, slot.logical_write_id);
                self.writer
                    .group
                    .receipt_to_slot
                    .insert(slot.receipt.id, slot.logical_write_id);
                self.writer
                    .group
                    .recovery_index
                    .insert(slot.logical_write_id, slot);
                recovered += 1;
            }
        }
        recovered
    }
}

/// Checkpoint dependencies carried alongside a replicated v2/v1 receipt proof.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplicaCheckpointDependency {
    pub vault: core_vault::VaultId,
    pub source_machine: core_machine::MachineId,
    pub commit_seq: u64,
    pub term_or_cut: u64,
    pub batch_seq: Option<u64>,
    pub policy_revision: u64,
    pub required_suite: Option<core_secret::DualSuite>,
    pub archival_sealed: bool,
    pub archival_batch: Option<SignedReceiptBatch>,
    pub wants_mark: Id,
}

/// Truthful availability of a receipt's proof for a replica peer (never silently fakes verification).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplicaProofAvailability {
    Available {
        stored_proof: StoredReceiptProof,
        authorized_openings: Vec<AuthorizedPlaceOpening>,
        travelling_lines: Vec<(core_rows::scope::Place, ReceiptLine)>,
    },
    IntentionallyOptedOut,
    ArrivalStaysLocal,
    PendingAwaitingSeal,
    ExplicitlyUnavailable {
        compacted_before_seq: u64,
        reason: String,
    },
}

/// Peer-projected replica proof package carrying only authorized place openings, checkpoint
/// dependencies, and honest availability state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaProofPackage {
    pub receipt: Receipt,
    pub availability: ReplicaProofAvailability,
    pub checkpoint: ReplicaCheckpointDependency,
}

#[cfg(test)]
pub(crate) mod p19_tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tables::keys;
    use crate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::Holder;
    use core_decls::setting::Value as SettingValue;
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, Draft, Expected, RowKey};
    use core_setting::SettingPlace;

    const P: Purpose = Purpose::new("test.gate.p19.commit");

    fn at(ms: u64) -> Times {
        Times {
            authority: Moment(ms),
            recording: Moment(ms),
        }
    }

    /// Enrolls this machine's post-quantum signing pins (ML-DSA-87 + SLH-DSA-SHA2-256s) through
    /// real folded Vault/People signed acts (`KIND_SIGNER_PINNED` + `KIND_KEY_ENROLLED`) so
    /// `gate.folded.vault.pins_of(&machine_pub)` holds trusted folded PQ pins without fabricating
    /// anything from the local keystore.
    pub(crate) fn enroll_machine_pq_pins(gate: &mut Gate, ms: u64) {
        gate.line_raise_allowed = true;
        std::sync::Arc::make_mut(&mut gate.tables).line_raise_allowed = true;
        let machine = core_machine::MachineId(gate.machine);
        let machine_pub = gate
            .folded
            .machine
            .record(&machine)
            .expect("rooted gate has machine record")
            .key;
        if gate.folded.vault.pins_of(&machine_pub).is_some() {
            return;
        }
        let vault = gate.folded.vault.vault().expect("rooted vault");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_pub = gate.keystore.public(&owner_key).expect("owner public key");
        let first = gate
            .folded
            .people
            .first_person()
            .expect("first person admitted");
        let machine_handle = core_secret::KeyHandle(machine_pub.id());
        let pinned = core_vault::signer_pinned(&gate.keystore, &machine_handle, vault)
            .expect("machine key PQ pins");
        let possession_msg = core_people::acts::possession_message(
            Some(vault),
            first,
            machine_pub,
            core_people::acts::KeyClass::Device,
        );
        let possession = gate
            .keystore
            .sign(
                &machine_handle,
                core_people::acts::PURPOSE_KEY_POSSESSION,
                &possession_msg,
            )
            .expect("machine possession proof");
        let view = gate.store.snapshot();
        let mut sseq = core_vault::log::signer_seq(&view, &owner_pub).map_or(0, |s| s.last);
        let mut parents = core_vault::log::heads(&view);
        parents.sort();
        sseq += 1;
        let offer_act = core_vault::SignedAct::sign(
            core_vault::ActBody {
                vault: Some(vault),
                kind: core_vault::part::KIND_SIGNER_PINNED,
                payload: postcard::to_allocvec(&core_vault::part::PinOffered {
                    pinned,
                    key: machine_pub,
                })
                .expect("pin offer encodes"),
                signer: owner_pub,
                seq: sseq,
                parents,
                at: Moment(ms),
                actor: None,
            },
            &gate.keystore,
            &owner_key,
        )
        .expect("sign pin offer");
        sseq += 1;
        let enrol_act = core_vault::SignedAct::sign(
            core_vault::ActBody {
                vault: Some(vault),
                kind: core_people::acts::KIND_KEY_ENROLLED,
                payload: postcard::to_allocvec(&core_people::acts::KeyEnrolment {
                    person: first,
                    key: machine_pub,
                    class: core_people::acts::KeyClass::Device,
                    possession: Some(possession),
                })
                .expect("enrolment encodes"),
                signer: owner_pub,
                seq: sseq,
                parents: vec![offer_act.id()],
                at: Moment(ms),
                actor: None,
            },
            &gate.keystore,
            &owner_key,
        )
        .expect("sign key enrolment");
        let owner_holder = Holder::person(first);
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-enroll-machine-pq-pins", &machine_pub.id().to_stored()]),
                verb: Name::new("people.enrol_key"),
                actor: owner_holder,
                for_whom: owner_holder,
                place: core_vault::log::log_place(),
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: vec![offer_act, enrol_act],
            arrived: Vec::new(),
            batch: Batch::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(gate, plan, at(ms)).expect("machine PQ pin enrolment commits");
        let folded_pin = gate
            .folded
            .vault
            .pins_of(&machine_pub)
            .expect("folded vault holds machine PQ pins");
        assert!(folded_pin.lattice.is_some() && folded_pin.hash_based.is_some());
    }

    fn open_rooted_mem(at_ms: u64) -> Gate {
        let mut gate = crate::open::OpenRequest::from(
            OpenArgs::new(
                StoreAt::InMemory,
                core_secret::Keystore::in_memory(),
                at(at_ms),
            )
            .start(Start::OwnersKey)
            .first_person("owner"),
        )
        .line_raise_allowed(true)
        .open()
        .expect("rooted in-memory Gate opens");
        enroll_machine_pq_pins(&mut gate, at_ms + 1);
        gate
    }

    fn set_vault_setting(gate: &mut Gate, key: &Name, val: SettingValue, ms: u64) {
        let batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            key,
            SettingPlace::Vault,
            val,
        )
        .expect("setting batch builds");
        let who = Holder::machine(gate.machine);
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-set", key.as_str().as_bytes(), &ms.to_le_bytes()]),
                verb: Name::new("setting.set"),
                actor: who,
                for_whom: who,
                place: vault_place(),
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch,
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(gate, plan, at(ms)).expect("setting commit lands");
    }

    fn page_req(
        gate: &Gate,
        tag: &str,
        key_bytes: &[u8],
        body: &[u8],
        expected: Expected,
        write_class: WriteClass,
        ms: u64,
        place: Place,
    ) -> GroupWriteRequest {
        let row_key = RowKey::new(core_memory::TABLE_ENTITY, key_bytes.to_vec());
        let draft = Draft::new(
            row_key.clone(),
            core_memory::KIND_CONTACT,
            place,
            body.to_vec(),
        );
        let batch = Batch::new().expect(row_key, expected).put(draft);
        let actor = Holder::machine(gate.machine);
        let call = CallId::of(&[b"p19-call", tag.as_bytes()]);
        let plan = CommitPlan {
            header: ActHeader {
                call,
                verb: Name::new("gate.page_data.put"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch,
            clear: Vec::new(),
            keep_answer: None,
        };
        GroupWriteRequest {
            logical_write_id: Id::of(P, &[b"logical", tag.as_bytes()]),
            request_digest: Id::of(P, &[b"req", tag.as_bytes(), body]),
            plan,
            write_class,
            enqueued_at: at(ms),
            payload_commitment: None,
        }
    }

    #[test]
    fn p19_fake_clock_group_commit_cas_window_zero_opt_out_and_presence_lane() {
        let mut gate = open_rooted_mem(100);
        let place = vault_place();
        let seq_start = gate.store.snapshot().seq();

        // 1. Default batch_eligibility = "page_data": a DeclaredBatchEligible write is NOT batched
        //    under page_data default (takes immediate/direct path).
        let non_page = page_req(
            &gate,
            "non-page",
            b"non-page-1",
            b"direct-body",
            Expected::Absent,
            WriteClass::DeclaredBatchEligible,
            500,
            place,
        );
        match gate
            .submit_group_write(non_page)
            .expect("direct path works")
        {
            SubmitOutcome::Committed(slot) => {
                assert!(slot.persisted);
                assert!(matches!(
                    slot.status,
                    SlotOutcomeStatus::Committed {
                        proof_status: ProofStatus::DirectV1Signed { .. },
                        batch_seq: None,
                        ..
                    }
                ));
            }
            other => panic!("non-page write under page_data must go direct, got {other:?}"),
        }
        assert_eq!(gate.pending_group_writes(), 0);
        let seq_after_direct = gate.store.snapshot().seq();
        assert_eq!(seq_after_direct, seq_start + 1);

        // 2. Fake clock burst in ONE 250ms window (t=1000..1150): 4 unique writes + 1 conflicting CAS loser.
        let burst_tags = ["w1", "w2", "w3", "w4"];
        for (idx, tag) in burst_tags.iter().enumerate() {
            let ms = 1000 + (idx as u64) * 35;
            let key = format!("page-{tag}");
            let req = page_req(
                &gate,
                tag,
                key.as_bytes(),
                format!("payload-{tag}").as_bytes(),
                Expected::Absent,
                WriteClass::PageData,
                ms,
                place,
            );
            match gate.submit_group_write(req).expect("queues provisionally") {
                SubmitOutcome::QueuedProvisional {
                    persisted,
                    flush_due_at,
                    ..
                } => {
                    assert!(
                        !persisted,
                        "provisional queue must NEVER report persisted=true"
                    );
                    assert_eq!(flush_due_at, Moment(1250));
                }
                other => panic!("expected QueuedProvisional for {tag}, got {other:?}"),
            }
        }
        // Conflicting CAS write targeting "page-w1" with Expected::Absent in the SAME window!
        let cas_loser = page_req(
            &gate,
            "w1-cas-loser",
            b"page-w1",
            b"loser-payload",
            Expected::Absent,
            WriteClass::PageData,
            1140,
            place,
        );
        assert!(matches!(
            gate.submit_group_write(cas_loser)
                .expect("queues loser before flush"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        assert_eq!(gate.pending_group_writes(), 5);
        assert_eq!(
            gate.store.snapshot().seq(),
            seq_after_direct,
            "nothing persisted before window elapses"
        );

        // Before window elapses (t=1249): flush_if_due does nothing.
        assert!(
            gate.flush_group_commit_if_due(at(1249))
                .expect("if_due before window")
                .is_none()
        );
        assert_eq!(gate.pending_group_writes(), 5);

        // At t=1250 (window elapsed): ONE group commit with ONE dual signature covers all 4 winners;
        // CAS loser cleanly reports CasConflict and does NOT overwrite w1!
        let report = gate
            .flush_group_commit_if_due(at(1250))
            .expect("flush succeeds")
            .expect("window elapsed triggers flush");
        assert_eq!(report.reason, FlushReason::WindowElapsed);
        assert_eq!(report.batch_seq, Some(1));
        assert_eq!(gate.pending_group_writes(), 0);
        let metrics = report.metrics.as_ref().expect("batch metrics recorded");
        assert_eq!(metrics.entry_count, 4);
        assert_eq!(metrics.rejected_count, 1);
        assert_eq!(
            metrics.signature_count, 1,
            "ONE dual signature for the whole batch"
        );
        assert_eq!(metrics.actual_commit_window_ms, 250);
        assert_eq!(metrics.queue_delays_ms, vec![250, 215, 180, 145]);

        let mut winner_receipts = Vec::new();
        let mut saw_cas_loser = false;
        for outcome in &report.outcomes {
            if outcome.logical_write_id == Id::of(P, &[b"logical", b"w1-cas-loser"]) {
                assert!(!outcome.persisted);
                assert!(matches!(
                    outcome.status,
                    SlotOutcomeStatus::CasConflict { .. }
                ));
                saw_cas_loser = true;
            } else {
                assert!(outcome.persisted);
                match &outcome.status {
                    SlotOutcomeStatus::Committed {
                        receipt,
                        proof_status:
                            ProofStatus::GroupBatchV2HotPendingArchival {
                                batch_seq: 1,
                                tree_size: 4,
                                suite: core_secret::DualSuite::Ed25519MlDsa87,
                                policy_revision: 1,
                                ..
                            },
                        ..
                    } => winner_receipts.push(receipt.clone()),
                    other => panic!("unexpected winner status: {other:?}"),
                }
            }
        }
        assert!(saw_cas_loser, "conflicting CAS must report a loser cleanly");
        assert_eq!(winner_receipts.len(), 4);
        // Winner w1's payload stood untouched by loser.
        let w1_row = gate
            .store
            .snapshot()
            .get(&RowKey::new(core_memory::TABLE_ENTITY, b"page-w1".to_vec()))
            .expect("w1 committed");
        assert_eq!(w1_row.body, b"payload-w1");

        // Distinct per-slot receipts and valid v2 Merkle inclusion proofs verified against trusted pins.
        let distinct_ids: std::collections::BTreeSet<_> =
            winner_receipts.iter().map(|r| r.id).collect();
        assert_eq!(distinct_ids.len(), 4, "distinct per-slot ReceiptIds");
        let pins = gate.trusted_pin_directory();
        let view = gate.store.snapshot();
        let vault_id = gate.standing().vault;
        for rec in &winner_receipts {
            let verdict = verify_view_receipt_proof(
                &view,
                rec,
                &pins,
                gate.group_policy_history(),
                vault_id,
                false,
                false,
                &|_| true,
                &|_| false,
            );
            assert_eq!(
                verdict,
                MixedReceiptVerdict::BatchV2Dual {
                    suite: core_secret::DualSuite::Ed25519MlDsa87,
                    policy_revision: 1,
                    all_places_here: true,
                }
            );
            assert!(verdict.is_dual_verified());
        }

        // 3. Signing failure returns retryable gate.receipt_sign_retryable with ZERO unsafe fallback or partial root.
        let mut no_key_gate = open_rooted_mem(100);
        no_key_gate.keystore = core_secret::Keystore::in_memory(); // signing key unavailable
        let retry_req = page_req(
            &no_key_gate,
            "sign-fail-1",
            b"page-sign-fail",
            b"body",
            Expected::Absent,
            WriteClass::PageData,
            2000,
            place,
        );
        assert!(matches!(
            no_key_gate.submit_group_write(retry_req).expect("queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let seq_before_sign_fail = no_key_gate.store.snapshot().seq();
        let sign_err = no_key_gate
            .flush_group_commit(FlushReason::WindowElapsed, at(2250))
            .expect_err("missing signer must refuse retryably without fallback");
        assert_eq!(sign_err.word, words::RECEIPT_SIGN_RETRYABLE);
        assert_eq!(
            no_key_gate.store.snapshot().seq(),
            seq_before_sign_fail,
            "zero partial roots or unsigned rows committed on signing failure"
        );
        assert!(
            no_key_gate
                .store
                .snapshot()
                .get(&RowKey::new(
                    core_memory::TABLE_ENTITY,
                    b"page-sign-fail".to_vec()
                ))
                .is_none()
        );

        // 4. gate.data.commit_window_ms = 0 fixture: immediate direct v1 path + idempotency.
        set_vault_setting(
            &mut gate,
            &keys::DATA_COMMIT_WINDOW_MS,
            SettingValue::Int(0),
            2000,
        );
        let w0_req = page_req(
            &gate,
            "window-zero-1",
            b"page-w0",
            b"w0-body",
            Expected::Absent,
            WriteClass::PageData,
            2010,
            place,
        );
        let w0_receipt = match gate
            .submit_group_write(w0_req.clone())
            .expect("direct commit")
        {
            SubmitOutcome::Committed(slot) => {
                assert!(slot.persisted);
                match slot.status {
                    SlotOutcomeStatus::Committed {
                        receipt,
                        proof_status:
                            ProofStatus::DirectV1Signed {
                                suite: core_secret::DualSuite::Ed25519MlDsa87,
                            },
                        batch_seq: None,
                        ..
                    } => receipt,
                    other => panic!("expected DirectV1Signed, got {other:?}"),
                }
            }
            other => panic!("window=0 must commit immediately, got {other:?}"),
        };
        let w0_verdict = verify_view_receipt_proof(
            &gate.store.snapshot(),
            &w0_receipt,
            &pins,
            gate.group_policy_history(),
            vault_id,
            false,
            false,
            &|_| true,
            &|_| false,
        );
        assert_eq!(
            w0_verdict,
            MixedReceiptVerdict::DirectV1Dual {
                suite: core_secret::DualSuite::Ed25519MlDsa87,
                all_places_here: true,
            }
        );
        // Same-key replay under window=0 is idempotent.
        let seq_before_replay = gate.store.snapshot().seq();
        assert!(matches!(
            gate.submit_group_write(w0_req).expect("idempotent replay"),
            SubmitOutcome::AlreadyCommitted(_)
        ));
        assert_eq!(gate.store.snapshot().seq(), seq_before_replay);

        // 5. Opted-out fixture (gate.receipt.opt_out = true): honest IntentionallyUnreceipted
        //    evidence (NEVER verified!) while preserving business idempotency.
        set_vault_setting(
            &mut gate,
            &keys::DATA_COMMIT_WINDOW_MS,
            SettingValue::Int(250),
            2100,
        );
        set_vault_setting(
            &mut gate,
            &keys::RECEIPT_OPT_OUT,
            SettingValue::Bool(true),
            2110,
        );
        let opt_req = page_req(
            &gate,
            "opt-out-1",
            b"page-opt-out",
            b"opt-out-body",
            Expected::Absent,
            WriteClass::PageData,
            2200,
            place,
        );
        assert!(matches!(
            gate.submit_group_write(opt_req.clone())
                .expect("queues opt-out"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let opt_flush = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(2450))
            .expect("opt-out flush");
        assert_eq!(opt_flush.metrics.as_ref().unwrap().signature_count, 0);
        let opt_receipt = match &opt_flush.outcomes[0].status {
            SlotOutcomeStatus::Committed {
                receipt,
                proof_status: ProofStatus::IntentionallyUnreceiptedOptOut,
                opted_out: true,
                ..
            } => receipt.clone(),
            other => panic!("expected IntentionallyUnreceiptedOptOut, got {other:?}"),
        };
        assert!(
            gate.store
                .snapshot()
                .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, opt_receipt.id.0))
                .is_none(),
            "opted-out commit must write NO signature row"
        );
        let opt_verdict = verify_view_receipt_proof(
            &gate.store.snapshot(),
            &opt_receipt,
            &pins,
            gate.group_policy_history(),
            vault_id,
            true,
            false,
            &|_| true,
            &|_| false,
        );
        assert_eq!(
            opt_verdict,
            MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
        );
        assert!(
            !opt_verdict.is_dual_verified(),
            "opt-out must never report dual verified"
        );
        // Business idempotency still holds identically under opt-out!
        let seq_after_opt = gate.store.snapshot().seq();
        assert!(matches!(
            gate.submit_group_write(opt_req).expect("opt-out replay idempotent"),
            SubmitOutcome::AlreadyCommitted(rec) if rec.opted_out && rec.receipt.id == opt_receipt.id
        ));
        assert_eq!(gate.store.snapshot().seq(), seq_after_opt);
        // Reusing same call ID with a different payload under opt-out is still refused!
        let mut reused_diff = page_req(
            &gate,
            "opt-out-1",
            b"page-opt-out",
            b"different-body",
            Expected::Absent,
            WriteClass::PageData,
            2460,
            place,
        );
        reused_diff.request_digest = Id::of(P, &[b"different-digest"]);
        assert_eq!(
            gate.submit_group_write(reused_diff)
                .expect_err("reused call id with different request refused")
                .word,
            crate::words::CALL_ID_REUSED
        );

        // 6. Ephemeral presence/cursor flood produces ZERO durable Store commits.
        let seq_before_flood = gate.store.snapshot().seq();
        let receipts_before_flood = every_receipt(&gate.store.snapshot()).len();
        for i in 0..200u64 {
            gate.update_ephemeral_presence(
                format!("room-{}", i % 3),
                format!("actor-{}", i % 10),
                format!("cursor:{i}"),
                "typing".into(),
                3000 + i,
            );
        }
        assert_eq!(
            gate.store.snapshot().seq(),
            seq_before_flood,
            "presence flood produced zero Store commits"
        );
        assert_eq!(
            every_receipt(&gate.store.snapshot()).len(),
            receipts_before_flood,
            "presence flood produced zero receipts"
        );
        assert_eq!(gate.group_commit_telemetry().ephemeral_presence_events, 200);
        assert_eq!(gate.ephemeral_presence_count(), 30);
    }

    #[test]
    fn p19_direct_commit_preserves_acts_and_slh_dsa_and_fails_closed_without_signing_key() {
        let mut gate = open_rooted_mem(100);
        let place = vault_place();

        // 1. Owe a work marker so we can prove `req.plan.clear` is preserved on the direct path.
        let work_name = Name::new("test.p19.direct_clear_work");
        let owe_actor = Holder::machine(gate.machine);
        let owe_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-direct-owe-marker"]),
                verb: Name::new("test.owe"),
                actor: owe_actor,
                for_whom: owe_actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: Batch::new().owe(work_name.clone(), b"marker-1".to_vec()),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(&mut gate, owe_plan, at(200)).expect("marker owed");
        let markers = gate.store.markers(&work_name);
        assert_eq!(markers.len(), 1);

        // 2. Build a direct GroupWriteRequest carrying signed `acts`, `arrived`, `clear`, and a put.
        let p_new = core_people::PersonId::of(&[b"p19-direct-admitted-person"]);
        let owner_key = gate.signing_key.expect("owner key");
        let owner_pub = gate.keystore.public(&owner_key).expect("owner pub");
        let vault = gate.folded.vault.vault().expect("rooted vault");
        let view = gate.store.snapshot();
        let sseq = core_vault::log::signer_seq(&view, &owner_pub).map_or(0, |s| s.last) + 1;
        let mut parents = core_vault::log::heads(&view);
        parents.sort();
        let admit_act = core_vault::SignedAct::sign(
            core_vault::ActBody {
                vault: Some(vault),
                kind: core_people::acts::KIND_PERSON_ADMITTED,
                payload: postcard::to_allocvec(&core_people::acts::Admitted {
                    person: p_new,
                    kind: core_people::PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                })
                .unwrap(),
                signer: owner_pub,
                seq: sseq,
                parents,
                at: Moment(300),
                actor: None,
            },
            &gate.keystore,
            &owner_key,
        )
        .unwrap();
        let admit_act_id = admit_act.id();

        let arrived_key = RowKey::new(core_memory::TABLE_ENTITY, b"direct-arrived-k".to_vec());
        let arrived_op = Op::Put {
            key: arrived_key.clone(),
            row: Row::new(
                core_memory::KIND_CONTACT,
                place,
                Stamp {
                    who: gate.machine,
                    when: Moment(290),
                    basis: Id::of(P, &[b"arrived-basis"]),
                    machine: gate.machine,
                },
                b"arrived-body".to_vec(),
            ),
        };
        let direct_key = RowKey::new(core_memory::TABLE_ENTITY, b"direct-batch-k".to_vec());
        let owner_holder = Holder::person(gate.folded.people.first_person().unwrap());
        let direct_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-direct-full-pipeline"]),
                verb: Name::new("people.admit"),
                actor: owner_holder,
                for_whom: owner_holder,
                place: core_vault::log::log_place(),
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: vec![admit_act],
            arrived: vec![arrived_op],
            batch: Batch::new()
                .expect(direct_key.clone(), Expected::Absent)
                .put(Draft::new(
                    direct_key.clone(),
                    core_memory::KIND_CONTACT,
                    place,
                    b"direct-body".to_vec(),
                )),
            clear: markers,
            keep_answer: None,
        };
        let direct_req = GroupWriteRequest {
            logical_write_id: Id::of(P, &[b"direct-full-pipeline-logical"]),
            request_digest: Id::of(P, &[b"direct-full-pipeline-req"]),
            plan: direct_plan,
            write_class: WriteClass::PageData, // non-empty acts/arrived/clear forces direct path
            enqueued_at: at(300),
            payload_commitment: None,
        };
        let direct_receipt = match gate
            .submit_group_write(direct_req)
            .expect("direct full pipeline succeeds")
        {
            SubmitOutcome::Committed(slot) => {
                assert!(slot.persisted);
                match slot.status {
                    SlotOutcomeStatus::Committed { receipt, .. } => receipt,
                    other => panic!("expected Committed, got {other:?}"),
                }
            }
            other => panic!("expected Committed, got {other:?}"),
        };
        assert_eq!(direct_receipt.acts, vec![admit_act_id], "acts preserved");
        assert_eq!(
            gate.folded.people.standing(&p_new),
            Some(core_people::Standing::In),
            "folded state stayed in exact sync with committed acts"
        );
        assert_eq!(
            gate.folded.store_seq,
            gate.store.snapshot().seq(),
            "folded.store_seq matches Store seq"
        );
        assert_eq!(
            gate.store.snapshot().get(&arrived_key).unwrap().body,
            b"arrived-body",
            "arrived ops preserved"
        );
        assert!(
            gate.store.markers(&work_name).is_empty(),
            "plan.clear cleared the owed marker"
        );
        assert!(gate.store.snapshot().get(&direct_key).is_some());

        // 3. Direct Setting commit via submit_group_write triggers sync_group_commit_policy_after_setting_change.
        let setting_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::RECEIPT_SUITE,
            SettingPlace::Vault,
            SettingValue::Text("dual_slh_dsa".into()),
        )
        .expect("setting batch");
        let setting_req = GroupWriteRequest {
            logical_write_id: Id::of(P, &[b"direct-setting-suite"]),
            request_digest: Id::of(P, &[b"direct-setting-suite-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-direct-setting-suite"]),
                    verb: Name::new("setting.set"),
                    actor: owe_actor,
                    for_whom: owe_actor,
                    place,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: setting_batch,
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(400),
            payload_commitment: None,
        };
        assert!(matches!(
            gate.submit_group_write(setting_req)
                .expect("direct setting commit succeeds"),
            SubmitOutcome::Committed(_)
        ));
        assert_eq!(
            gate.group_commit_policy().suite,
            crate::tables::ReceiptSuitePolicy::DualSlhDsa
        );
        assert_eq!(gate.group_commit_policy_revision(), 2);

        // 4. Under dual_slh_dsa (!opt_out), direct writes sign with Ed25519SlhDsa (NO downgrade to Ed25519MlDsa87).
        let slh_req = page_req(
            &gate,
            "direct-slh-dsa",
            b"direct-slh-key",
            b"slh-payload",
            Expected::Absent,
            WriteClass::DirectOnly,
            500,
            place,
        );
        let slh_receipt = match gate
            .submit_group_write(slh_req)
            .expect("direct dual_slh_dsa succeeds")
        {
            SubmitOutcome::Committed(slot) => {
                assert!(slot.persisted);
                match slot.status {
                    SlotOutcomeStatus::Committed {
                        receipt,
                        proof_status:
                            ProofStatus::GroupBatchV2DualSlhDsa {
                                leaf_index: 0,
                                tree_size: 1,
                                policy_revision: 2,
                                ..
                            },
                        batch_seq: Some(_),
                        leaf_index: Some(0),
                        opted_out: false,
                        ..
                    } => receipt,
                    other => panic!("expected GroupBatchV2DualSlhDsa at rev 2, got {other:?}"),
                }
            }
            other => panic!("expected Committed, got {other:?}"),
        };
        let view = gate.store.snapshot();
        let sig_row = view
            .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, slh_receipt.id.0))
            .expect("signature row written");
        let raw_proof = decode_stored_receipt_proof(&sig_row.body).expect("valid proof");
        match raw_proof {
            StoredReceiptProof::GroupBatchV2(record) => {
                assert_eq!(
                    record.batch.head.suite,
                    core_secret::DualSuite::Ed25519SlhDsa
                );
                assert_eq!(record.batch.head.policy_revision, 2);
                assert!(record.proof.authorized_openings.is_empty());
            }
            other => panic!("expected GroupBatchV2 with Ed25519SlhDsa, got {other:?}"),
        }
        let pins = gate.trusted_pin_directory();
        let verdict = verify_view_receipt_proof(
            &view,
            &slh_receipt,
            &pins,
            gate.group_policy_history(),
            gate.standing().vault,
            false,
            false,
            &|_| true,
            &|_| false,
        );
        assert_eq!(
            verdict,
            MixedReceiptVerdict::BatchV2Dual {
                suite: core_secret::DualSuite::Ed25519SlhDsa,
                policy_revision: 2,
                all_places_here: true,
            }
        );

        // 5. Fail closed (gate.receipt_sign_retryable, NEVER DirectUnsigned) when opt_out == false
        //    and no folded signing key is available (both unpinned gate and wiped keystore).
        let mut unpinned_gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            at(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .expect("unpinned gate opens");
        let seq_unpinned = unpinned_gate.store.snapshot().seq();
        let unpinned_req = page_req(
            &unpinned_gate,
            "unpinned-direct",
            b"unpinned-k",
            b"body",
            Expected::Absent,
            WriteClass::DirectOnly,
            600,
            place,
        );
        let unpinned_lid = unpinned_req.logical_write_id;
        let err = unpinned_gate
            .submit_group_write(unpinned_req)
            .expect_err("unpinned direct commit must fail closed");
        assert_eq!(err.word, words::RECEIPT_SIGN_RETRYABLE);
        assert_eq!(unpinned_gate.store.snapshot().seq(), seq_unpinned);
        assert!(
            unpinned_gate
                .store
                .snapshot()
                .get(&RowKey::new(
                    core_memory::TABLE_ENTITY,
                    b"unpinned-k".to_vec()
                ))
                .is_none()
        );
        assert!(unpinned_gate.lookup_recovered_slot(&unpinned_lid).is_none());

        let mut wiped_gate = open_rooted_mem(100);
        wiped_gate.keystore = core_secret::Keystore::in_memory();
        let seq_wiped = wiped_gate.store.snapshot().seq();
        let wiped_req = page_req(
            &wiped_gate,
            "wiped-direct",
            b"wiped-k",
            b"body",
            Expected::Absent,
            WriteClass::DirectOnly,
            700,
            place,
        );
        let err2 = wiped_gate
            .submit_group_write(wiped_req)
            .expect_err("missing keystore signing key must fail closed");
        assert_eq!(err2.word, words::RECEIPT_SIGN_RETRYABLE);
        assert_eq!(wiped_gate.store.snapshot().seq(), seq_wiped);
    }

    #[test]
    fn p19_intra_batch_delete_writer_fence_and_policy_flip_cursor_integrity() {
        let mut gate = open_rooted_mem(100);
        let place = vault_place();

        // (a) Create + delete of key K inside ONE group-commit batch records K in slot 2's
        //     Receipt.changed, TABLE_RECEIPT_LINE, and signed place_commitments.
        let key_k = RowKey::new(core_memory::TABLE_ENTITY, b"intra-batch-k".to_vec());
        let create_req = page_req(
            &gate,
            "intra-create",
            b"intra-batch-k",
            b"created-in-slot-1",
            Expected::Absent,
            WriteClass::PageData,
            1000,
            place,
        );
        let actor = Holder::machine(gate.machine);
        let delete_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-intra-delete-call"]),
                verb: Name::new("gate.page_data.delete"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: Batch::new()
                .expect(key_k.clone(), Expected::Present)
                .delete(key_k.clone()),
            clear: Vec::new(),
            keep_answer: None,
        };
        let delete_req = GroupWriteRequest {
            logical_write_id: Id::of(P, &[b"intra-delete-logical"]),
            request_digest: Id::of(P, &[b"intra-delete-req"]),
            plan: delete_plan,
            write_class: WriteClass::PageData,
            enqueued_at: at(1050),
            payload_commitment: None,
        };
        assert!(matches!(
            gate.submit_group_write(create_req).unwrap(),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        assert!(matches!(
            gate.submit_group_write(delete_req).unwrap(),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let flush = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(1250))
            .expect("create+delete batch flushes");
        assert_eq!(flush.outcomes.len(), 2);
        assert!(
            gate.store.snapshot().get(&key_k).is_none(),
            "key K created in slot 1 then deleted in slot 2 is absent after flush"
        );
        let delete_receipt = match &flush.outcomes[1].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected slot 2 Committed, got {other:?}"),
        };
        assert!(
            delete_receipt.changed.contains(&key_k),
            "slot 2 Receipt.changed must record K deleted after intra-batch create"
        );
        let view = gate.store.snapshot();
        let travelling_keys: Vec<RowKey> = view
            .scan(
                &crate::kinds::TABLE_RECEIPT_LINE,
                &delete_receipt.id.0.to_stored(),
            )
            .into_iter()
            .filter_map(|(_, row)| row.read::<ReceiptLine>().map(|l| l.key))
            .collect();
        assert!(
            travelling_keys.contains(&key_k),
            "TABLE_RECEIPT_LINE must record K for slot 2's intra-batch delete"
        );
        let stored_proof = read_stored_receipt_proof(&view, &delete_receipt.id)
            .expect("slot 2 stored proof present");
        match &stored_proof {
            StoredReceiptProof::GroupBatchV2(record) => {
                assert!(
                    !record.proof.leaf.place_commitments.is_empty(),
                    "slot 2 signed place_commitments must commit to K's travelling line"
                );
            }
            other => panic!("expected GroupBatchV2, got {other:?}"),
        }
        let pins = gate.trusted_pin_directory();
        assert_eq!(
            verify_view_receipt_proof(
                &view,
                &delete_receipt,
                &pins,
                gate.group_policy_history(),
                gate.standing().vault,
                false,
                false,
                &|_| true,
                &|_| false,
            ),
            MixedReceiptVerdict::BatchV2Dual {
                suite: core_secret::DualSuite::Ed25519MlDsa87,
                policy_revision: 1,
                all_places_here: true,
            }
        );

        // (b) `land_with_outcomes` flushes queued group writes FIRST (WriterFence) so later
        //     ordinary/Setting commits never land ahead of earlier queued group writes.
        let key_q = RowKey::new(core_memory::TABLE_ENTITY, b"fence-order-q".to_vec());
        let queued_req = page_req(
            &gate,
            "fence-queued",
            b"fence-order-q",
            b"queued-first",
            Expected::Absent,
            WriteClass::PageData,
            2000,
            place,
        );
        let queued_lid = queued_req.logical_write_id;
        assert!(matches!(
            gate.submit_group_write(queued_req).unwrap(),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        assert_eq!(gate.pending_group_writes(), 1);
        assert!(gate.store.snapshot().get(&key_q).is_none());

        let ordinary_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-ordinary-after-queued"]),
                verb: Name::new("gate.ordinary.update"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: Batch::new()
                .expect(key_q.clone(), Expected::Present)
                .put(Draft::new(
                    key_q.clone(),
                    core_memory::KIND_CONTACT,
                    place,
                    b"ordinary-second".to_vec(),
                )),
            clear: Vec::new(),
            keep_answer: None,
        };
        let ordinary_done = commit_at(&mut gate, ordinary_plan, at(2050))
            .expect("land_with_outcomes must flush queued group write first");
        assert_eq!(gate.pending_group_writes(), 0);
        let rec_q = gate
            .lookup_recovered_slot(&queued_lid)
            .expect("queued write flushed before ordinary commit");
        assert!(
            rec_q.seq < ordinary_done.committed.seq,
            "queued write seq {} must precede ordinary commit seq {}",
            rec_q.seq,
            ordinary_done.committed.seq
        );
        assert_eq!(
            gate.store.snapshot().get(&key_q).unwrap().body,
            b"ordinary-second"
        );

        // (c) Failed policy-change flush does NOT advance policy_revision / last_bound_suite
        //     or corrupt the durable cursor.
        let pending_before_flip = page_req(
            &gate,
            "pending-before-flip",
            b"flip-pending-k",
            b"old-policy-body",
            Expected::Absent,
            WriteClass::PageData,
            3000,
            place,
        );
        assert!(matches!(
            gate.submit_group_write(pending_before_flip).unwrap(),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        assert_eq!(gate.group_commit_policy_revision(), 1);
        assert_eq!(
            gate.writer.group.last_bound_suite,
            Some(crate::tables::ReceiptSuitePolicy::FastPq)
        );

        // Remove signing keys so flushing fails with RECEIPT_SIGN_RETRYABLE.
        let saved_ks = std::mem::replace(&mut gate.keystore, core_secret::Keystore::in_memory());

        // Attempt 1: Setting commit through land_with_outcomes fails closed while flushing pending.
        let setting_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::RECEIPT_SUITE,
            SettingPlace::Vault,
            SettingValue::Text("dual_slh_dsa".into()),
        )
        .expect("setting batch");
        let setting_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-flip-suite-fails-closed"]),
                verb: Name::new("setting.set"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: setting_batch.clone(),
            clear: Vec::new(),
            keep_answer: None,
        };
        let setting_err = commit_at(&mut gate, setting_plan, at(3050))
            .expect_err("Setting commit must fail when WriterFence flush cannot sign");
        assert_eq!(setting_err.word, words::RECEIPT_SIGN_RETRYABLE);
        assert_eq!(gate.pending_group_writes(), 1);
        assert_eq!(gate.group_commit_policy_revision(), 1);
        assert_eq!(
            gate.writer.group.last_bound_suite,
            Some(crate::tables::ReceiptSuitePolicy::FastPq)
        );

        // Attempt 2: Even if the Setting row already landed in Store and
        // `sync_group_commit_policy_after_setting_change` is invoked while `pending` fails to flush,
        // it MUST NOT advance policy_revision or last_bound_suite.
        let stamp = Stamp {
            who: gate.machine,
            when: Moment(3080),
            basis: Id::of(P, &[b"raw-setting-basis"]),
            machine: gate.machine,
        };
        let raw_setting_change = Change::from_batch(setting_batch, &stamp);
        let proof = gate
            .writer
            .handle
            .apply_proved(raw_setting_change)
            .expect("raw setting applies");
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
        gate.writer.last = Some(proof);

        gate.sync_group_commit_policy_after_setting_change(at(3100));
        assert_eq!(gate.pending_group_writes(), 1);
        assert_eq!(
            gate.group_commit_policy_revision(),
            1,
            "failed policy-change flush must NOT advance policy_revision"
        );
        assert_eq!(
            gate.writer.group.last_bound_suite,
            Some(crate::tables::ReceiptSuitePolicy::FastPq),
            "failed policy-change flush must NOT advance last_bound_suite"
        );

        // Restore keystore and flush the queued old-policy batch: cursor must stamp rev 1 + FastPq.
        gate.keystore = saved_ks;
        let old_flush = gate
            .flush_group_commit(FlushReason::PolicyOrKeyChange, at(3150))
            .expect("old-policy batch flushes once key restored");
        assert_eq!(old_flush.outcomes.len(), 1);
        let cursor: GroupCommitCursorRow = gate
            .store
            .snapshot()
            .get(&group_cursor_key())
            .expect("cursor row persisted")
            .read_in_form()
            .expect("cursor decodes");
        assert_eq!(
            cursor.policy_revision, 1,
            "old-policy batch must stamp its own batch_policy.policy_revision onto cursor"
        );
        assert_eq!(
            cursor.last_suite,
            Some(crate::tables::ReceiptSuitePolicy::FastPq)
        );

        // Now that pending is empty, sync advances cleanly to rev 2 / DualSlhDsa.
        gate.sync_group_commit_policy_after_setting_change(at(3160));
        assert_eq!(gate.group_commit_policy_revision(), 2);
        assert_eq!(
            gate.writer.group.last_bound_suite,
            Some(crate::tables::ReceiptSuitePolicy::DualSlhDsa)
        );
    }

    #[test]
    fn p19_trusted_pins_reject_unpinned_keystore_keys_and_ack_plus_barrier_archival_persist() {
        let place = vault_place();

        // (a) trusted_pin_directory and resolve_group_signing_key NEVER fabricate or backfill
        //     unpinned keystore keys.
        let mut raw_gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            at(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .expect("fresh rooted gate opens");
        let machine_pub = raw_gate
            .folded
            .machine
            .record(&core_machine::MachineId(raw_gate.machine))
            .expect("machine record")
            .key;
        let machine_handle = core_secret::KeyHandle(machine_pub.id());
        // Local keystore holds full classical + ML-DSA-87 + SLH-DSA keys, yet folded state has NO pin.
        let ks_keys = raw_gate
            .keystore
            .signer_keys(&machine_handle)
            .expect("keystore holds machine keys");
        assert!(ks_keys.lattice.is_some() && ks_keys.hash_based.is_some());
        assert!(raw_gate.folded.vault.pins_of(&machine_pub).is_none());
        assert!(
            raw_gate
                .folded
                .machine
                .signing_keys_of(&core_machine::MachineId(raw_gate.machine))
                .is_none()
        );
        assert!(
            raw_gate
                .resolve_group_signing_key(&raw_gate.store.snapshot())
                .is_none(),
            "resolve_group_signing_key must NEVER fall back to unpinned keystore keys"
        );
        assert_eq!(
            raw_gate
                .trusted_pin_directory()
                .lookup(&raw_gate.machine, &machine_pub, 1),
            receipt::PinLookup::NotPinned,
            "trusted_pin_directory must NEVER fabricate a pin from local keystore"
        );

        // Publish ONLY machine.signing_key_pinned (lattice pinned, hash_based = None):
        // must NEVER backfill missing hash_based from local keystore!
        raw_gate
            .state_this_machines_keys(at(200))
            .expect("machine pins lattice signing key");
        let (_, partial_pin) = raw_gate
            .resolve_group_signing_key(&raw_gate.store.snapshot())
            .expect("folded lattice pin resolves");
        assert!(partial_pin.lattice.is_some());
        assert!(
            partial_pin.hash_based.is_none(),
            "resolve_group_signing_key must NEVER backfill missing hash_based from keystore"
        );
        let dir = raw_gate.trusted_pin_directory();
        match dir.lookup(&raw_gate.machine, &machine_pub, 1) {
            receipt::PinLookup::Matched(keys) => {
                assert!(keys.lattice.is_some());
                assert!(
                    keys.hash_based.is_none(),
                    "trusted_pin_directory must NEVER backfill missing hash_based from keystore"
                );
            }
            other => panic!("expected Matched lattice-only pin, got {other:?}"),
        }
        // Hot ML-DSA-87 flush works under lattice-only pin, but archival SLH-DSA must fail closed!
        let partial_req = page_req(
            &raw_gate,
            "partial-pin-write",
            b"partial-pin-k",
            b"body",
            Expected::Absent,
            WriteClass::PageData,
            300,
            place,
        );
        raw_gate.submit_group_write(partial_req).unwrap();
        raw_gate
            .flush_group_commit(FlushReason::WindowElapsed, at(550))
            .expect("hot ML-DSA-87 flush uses folded lattice pin");
        let arch_err = raw_gate
            .flush_archival_signatures(at(600))
            .expect_err("archival SLH-DSA must fail closed without folded hash_based pin");
        assert_eq!(arch_err.word, words::RECEIPT_SIGN_RETRYABLE);

        // (b) acknowledge_committed_slot persists across restart (unacknowledged_committed_slots stays empty).
        let disk = tempfile::tempdir().unwrap();
        let data_dir = disk.path().join("data");
        let keys_dir = disk.path().join("keys");
        let open_disk = |ms: u64| -> Gate {
            let ks = core_secret::Keystore::open(&keys_dir).expect("keystore opens");
            let mut g = crate::open::OpenRequest::from(
                OpenArgs::new(StoreAt::Folder(data_dir.clone()), ks, at(ms))
                    .start(Start::OwnersKey)
                    .first_person("owner"),
            )
            .line_raise_allowed(true)
            .open()
            .expect("disk gate opens");
            enroll_machine_pq_pins(&mut g, ms + 1);
            g
        };

        let ack_id_1;
        let ack_id_2;
        {
            let mut gate = open_disk(1000);
            let r1 = page_req(
                &gate,
                "ack-persist-1",
                b"ack-k1",
                b"v1",
                Expected::Absent,
                WriteClass::PageData,
                1100,
                place,
            );
            let r2 = page_req(
                &gate,
                "ack-persist-2",
                b"ack-k2",
                b"v2",
                Expected::Absent,
                WriteClass::PageData,
                1120,
                place,
            );
            ack_id_1 = r1.logical_write_id;
            ack_id_2 = r2.logical_write_id;
            gate.submit_group_write(r1).unwrap();
            gate.submit_group_write(r2).unwrap();
            gate.flush_group_commit(FlushReason::WindowElapsed, at(1350))
                .expect("batch commits");
            assert_eq!(gate.unacknowledged_committed_slots().len(), 2);
            assert!(gate.acknowledge_committed_slot(&ack_id_1));
            assert!(gate.acknowledge_committed_slot(&ack_id_2));
            assert!(gate.unacknowledged_committed_slots().is_empty());
        }

        // Reopen from disk: acknowledged slots MUST NOT reappear in unacknowledged_committed_slots()!
        let close_id;
        {
            let mut gate = open_disk(2000);
            assert!(
                gate.unacknowledged_committed_slots().is_empty(),
                "acknowledged slots must persist across restart"
            );
            assert!(gate.lookup_recovered_slot(&ack_id_1).unwrap().acknowledged);
            assert!(gate.lookup_recovered_slot(&ack_id_2).unwrap().acknowledged);

            // (c) PublishPushReleaseBarrier and OrderlyClose flushes return archival-sealed
            //     ProofStatus and non-zero archival_signature_count.
            let bar_req = page_req(
                &gate,
                "barrier-archival",
                b"bar-k1",
                b"bar-v1",
                Expected::Absent,
                WriteClass::PageData,
                3000,
                place,
            );
            let bar_id = bar_req.logical_write_id;
            gate.submit_group_write(bar_req).unwrap();
            let bar_report = gate
                .publish_push_release_barrier(at(3100))
                .expect("barrier flush completes archival seal");
            assert!(bar_report.archival_flushed >= 1);
            let bar_metrics = bar_report.metrics.as_ref().expect("barrier metrics");
            assert!(
                bar_metrics.archival_signature_count >= 1,
                "barrier metrics must report non-zero archival_signature_count"
            );
            assert!(
                matches!(
                    bar_metrics.proof_status,
                    ProofStatus::GroupBatchV2ArchivalSealed {
                        archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                        ..
                    }
                ),
                "barrier metrics proof_status must be GroupBatchV2ArchivalSealed, got {:?}",
                bar_metrics.proof_status
            );
            assert!(
                matches!(
                    bar_report.outcomes[0].status,
                    SlotOutcomeStatus::Committed {
                        proof_status: ProofStatus::GroupBatchV2ArchivalSealed {
                            archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                            ..
                        },
                        ..
                    }
                ),
                "barrier outcome proof_status must be GroupBatchV2ArchivalSealed, got {:?}",
                bar_report.outcomes[0].status
            );
            assert!(matches!(
                gate.lookup_recovered_slot(&bar_id).unwrap().proof_status,
                ProofStatus::GroupBatchV2ArchivalSealed { .. }
            ));

            let close_req = page_req(
                &gate,
                "orderly-close-archival",
                b"close-k1",
                b"close-v1",
                Expected::Absent,
                WriteClass::PageData,
                4000,
                place,
            );
            close_id = close_req.logical_write_id;
            gate.submit_group_write(close_req).unwrap();
            let close_report = gate
                .orderly_close_group_commit(at(4100))
                .expect("orderly close completes archival seal");
            assert_eq!(close_report.archival_flushed, 1);
            let close_metrics = close_report.metrics.as_ref().expect("close metrics");
            assert_eq!(close_metrics.archival_signature_count, 1);
            assert!(matches!(
                close_metrics.proof_status,
                ProofStatus::GroupBatchV2ArchivalSealed {
                    archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                    ..
                }
            ));
            assert!(matches!(
                close_report.outcomes[0].status,
                SlotOutcomeStatus::Committed {
                    proof_status: ProofStatus::GroupBatchV2ArchivalSealed {
                        archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                        ..
                    },
                    ..
                }
            ));
        }

        // Verify archival-sealed recovery slot persists across restart too.
        {
            let gate = open_disk(5000);
            assert!(matches!(
                gate.lookup_recovered_slot(&close_id).unwrap().proof_status,
                ProofStatus::GroupBatchV2ArchivalSealed {
                    archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                    ..
                }
            ));
            assert_eq!(gate.pending_archival_batches(), 0);
        }
    }

    #[test]
    fn group_commit_restores_pending_on_failure_and_prune_rejects_unread_fault() {
        use std::collections::BTreeSet;
        use std::path::Path;

        fn page_files(dir: &Path) -> BTreeSet<String> {
            std::fs::read_dir(dir)
                .expect("read store dir")
                .map(|e| e.expect("dir entry").file_name().into_string().expect("utf8"))
                .filter(|name| name.starts_with("oneiron.pages."))
                .collect()
        }

        fn compact_new_files(dir: &Path, gate: &mut Gate) -> Vec<String> {
            let before = page_files(dir);
            gate.writer.handle.compact().expect("compact store");
            let after = page_files(dir);
            let added: Vec<String> = after.difference(&before).cloned().collect();
            assert!(!added.is_empty(), "compaction wrote a new page file");
            added
        }

        fn corrupt_all_pages(path: &Path) -> Vec<u8> {
            let orig = std::fs::read(path).expect("read page file");
            let mut bytes = orig.clone();
            let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
            let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
            let start = 44 + head_len;
            assert!(index_at > start, "page file holds at least one page byte");
            for b in &mut bytes[start..index_at] {
                *b ^= 0x55;
            }
            std::fs::write(path, &bytes).expect("write corrupted page file");
            orig
        }

        fn open_disk_gate(dir: &Path, ms: u64) -> Gate {
            let data_dir = dir.join("data");
            let keys_dir = dir.join("keys");
            let ks = core_secret::Keystore::open(&keys_dir).expect("keystore opens");
            let mut g = crate::open::OpenRequest::from(
                OpenArgs::new(StoreAt::Folder(data_dir), ks, at(ms))
                    .start(Start::OwnersKey)
                    .first_person("owner"),
            )
            .line_raise_allowed(true)
            .open()
            .expect("disk gate opens");
            enroll_machine_pq_pins(&mut g, ms + 1);
            g
        }

        let place = vault_place();

        // 1. `nothing_unread(self)` failure during `flush_group_commit` restores `pending`
        //    (and `pending_bytes` / telemetry) so queued writes are never dropped and succeed on
        //    retry once the transient read fault clears.
        {
            let dir = tempfile::tempdir().expect("tempdir 1");
            let data_dir = dir.path().join("data");
            let mut gate = open_disk_gate(dir.path(), 1_000);
            gate.writer.handle.compact().expect("compact baseline");

            let probe_key = RowKey::new(core_memory::TABLE_ENTITY, b"gc-unread-probe".to_vec());
            let probe_stamp = Stamp {
                who: gate.machine,
                when: Moment(1_010),
                basis: Id::of(P, &[b"probe-1"]),
                machine: gate.machine,
            };
            let proof = gate
                .writer
                .handle
                .apply_proved(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: probe_key.clone(),
                        row: Row::new(
                            core_memory::KIND_CONTACT,
                            place,
                            probe_stamp,
                            b"probe".to_vec(),
                        ),
                    }],
                })
                .expect("plant probe row");
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
            let probe_files = compact_new_files(&data_dir, &mut gate);
            let saved_probe_files: Vec<(std::path::PathBuf, Vec<u8>)> = probe_files
                .iter()
                .map(|file| {
                    let path = data_dir.join(file);
                    let orig = corrupt_all_pages(&path);
                    (path, orig)
                })
                .collect();

            let w1 = page_req(
                &gate,
                "restore-unread-1",
                b"restore-k1",
                b"v1",
                Expected::Absent,
                WriteClass::PageData,
                1_100,
                place,
            );
            let w2 = page_req(
                &gate,
                "restore-unread-2",
                b"restore-k2",
                b"v2",
                Expected::Absent,
                WriteClass::PageData,
                1_120,
                place,
            );
            let id1 = w1.logical_write_id;
            let id2 = w2.logical_write_id;
            gate.submit_group_write(w1).expect("queue w1");
            gate.submit_group_write(w2).expect("queue w2");
            let expected_bytes = gate.writer.group.pending_bytes;
            assert_eq!(gate.pending_group_writes(), 2);
            assert!(expected_bytes > 0);

            // Trigger an unread fault on the corrupted probe page before flushing.
            assert!(gate.store.snapshot().get(&probe_key).is_none());
            assert!(gate.store.unread_so_far() > gate.unread_asked);

            let err = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(1_400))
                .expect_err("flush must fail closed on unread fault");
            assert_eq!(err.word, core_rows::store::words::DAMAGED);
            assert_eq!(gate.pending_group_writes(), 2);
            assert_eq!(gate.writer.group.pending_bytes, expected_bytes);
            assert_eq!(gate.group_commit_telemetry().queued_entries, 2);
            assert_eq!(gate.group_commit_telemetry().queued_bytes, expected_bytes);
            let retained: Vec<Id> = gate
                .writer
                .group
                .pending
                .iter()
                .map(|q| q.req.logical_write_id)
                .collect();
            assert_eq!(retained, vec![id1, id2]);

            // Restore the probe file bytes (transient I/O fault cleared): retry commits cleanly.
            for (path, orig) in saved_probe_files {
                std::fs::write(&path, &orig).expect("restore probe page file");
            }
            let report = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(1_450))
                .expect("retry commits restored entries");
            assert_eq!(report.batch_seq, Some(1));
            assert_eq!(gate.pending_group_writes(), 0);
            assert_eq!(gate.writer.group.pending_bytes, 0);
            assert!(gate.lookup_recovered_slot(&id1).is_some());
            assert!(gate.lookup_recovered_slot(&id2).is_some());

            // 2a. `apply_proved` transient failure (`store.blob_missing`) restores `pending` and
            //     commits cleanly once the missing blob is staged.
            let blob_bytes = b"pending-retry-blob-payload";
            let blob_hash = core_rows::store::BlobHash::of(blob_bytes);
            let blob_key = RowKey::new(core_memory::TABLE_ENTITY, b"apply-blob-k1".to_vec());
            let mut w_blob = page_req(
                &gate,
                "restore-apply-blob",
                b"apply-blob-k1",
                b"blob-body",
                Expected::Absent,
                WriteClass::PageData,
                1_600,
                place,
            );
            let blob_id = w_blob.logical_write_id;
            w_blob.plan.batch = w_blob.plan.batch.use_blob(blob_key, blob_hash);
            gate.submit_group_write(w_blob).expect("queue w_blob");
            let blob_pending_bytes = gate.writer.group.pending_bytes;
            assert_eq!(gate.pending_group_writes(), 1);
            assert_eq!(gate.store.unread_so_far(), gate.unread_asked);

            let err = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(1_900))
                .expect_err("apply_proved must fail on unstaged blob");
            assert_eq!(err.word, core_rows::store::words::BLOB_MISSING);
            assert_eq!(gate.pending_group_writes(), 1);
            assert_eq!(gate.writer.group.pending_bytes, blob_pending_bytes);
            assert_eq!(gate.group_commit_telemetry().queued_entries, 1);
            assert_eq!(
                gate.group_commit_telemetry().queued_bytes,
                blob_pending_bytes
            );
            assert_eq!(gate.writer.group.pending[0].req.logical_write_id, blob_id);

            let staged = gate
                .writer
                .handle
                .stage_blob(blob_bytes)
                .expect("stage missing blob");
            assert_eq!(staged, blob_hash);
            let retry_report = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(1_950))
                .expect("retry succeeds once blob is staged");
            assert!(retry_report.committed_seq.is_some());
            assert_eq!(gate.pending_group_writes(), 0);
            assert!(gate.lookup_recovered_slot(&blob_id).is_some());
        }

        // 2b. `apply_proved` Store read fault (`store.damaged` while updating `group_cursor_key`
        //     on a non-BothStand local row write) restores `pending` rather than dropping it.
        {
            let dir = tempfile::tempdir().expect("tempdir 2");
            let data_dir = dir.path().join("data");
            let mut gate = open_disk_gate(dir.path(), 2_000);
            gate.writer.handle.compact().expect("compact baseline");

            let cursor_row = GroupCommitCursorRow {
                term_or_cut: gate.writer.group.term_or_cut,
                next_batch_seq: gate.writer.group.next_batch_seq,
                policy_revision: gate.writer.group.policy_revision,
                epochs: gate.export_policy_epochs(),
                compacted_proof_horizon: None,
                pending_archival_heads: Vec::new(),
                last_suite: None,
            };
            let cursor_stamp = Stamp {
                who: gate.machine,
                when: Moment(2_010),
                basis: Id::of(P, &[b"cursor-seed"]),
                machine: gate.machine,
            };
            let proof = gate
                .writer
                .handle
                .apply_proved(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: group_cursor_key(),
                        row: Row::new(
                            crate::kinds::KIND_LOCAL,
                            place,
                            cursor_stamp,
                            core_rows::form::encode(&cursor_row).expect("cursor encodes"),
                        ),
                    }],
                })
                .expect("seed cursor row");
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
            let cursor_files = compact_new_files(&data_dir, &mut gate);
            for file in &cursor_files {
                let _ = corrupt_all_pages(&data_dir.join(file));
            }

            let local_key = RowKey::new(
                crate::kinds::TABLE_LOCAL,
                b"apply-damaged-local-k1".to_vec(),
            );
            let local_draft = Draft::new(
                local_key.clone(),
                crate::kinds::KIND_LOCAL,
                place,
                b"body".to_vec(),
            );
            let actor = Holder::machine(gate.machine);
            let w_cur = GroupWriteRequest {
                logical_write_id: Id::of(P, &[b"logical", b"restore-apply-damaged"]),
                request_digest: Id::of(P, &[b"req", b"restore-apply-damaged"]),
                plan: CommitPlan {
                    header: ActHeader {
                        call: CallId::of(&[b"p19-call", b"restore-apply-damaged"]),
                        verb: Name::new("gate.page_data.put"),
                        actor,
                        for_whom: actor,
                        place,
                        origin: Origin::Host,
                        under: Vec::new(),
                        proved: None,
                    },
                    end: ReceiptEnd::Applied,
                    word: None,
                    acts: Vec::new(),
                    arrived: Vec::new(),
                    batch: Batch::new()
                        .expect(local_key, Expected::Absent)
                        .put(local_draft),
                    clear: Vec::new(),
                    keep_answer: None,
                },
                write_class: WriteClass::PageData,
                enqueued_at: at(2_100),
                payload_commitment: None,
            };
            let cur_id = w_cur.logical_write_id;
            gate.submit_group_write(w_cur).expect("queue w_cur");
            let cur_bytes = gate.writer.group.pending_bytes;
            assert_eq!(gate.store.unread_so_far(), gate.unread_asked);

            let err = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(2_400))
                .expect_err("apply_proved must fail closed on damaged cursor page");
            assert_eq!(err.word, core_rows::store::words::DAMAGED);
            assert_eq!(gate.pending_group_writes(), 1);
            assert_eq!(gate.writer.group.pending_bytes, cur_bytes);
            assert_eq!(gate.group_commit_telemetry().queued_entries, 1);
            assert_eq!(gate.group_commit_telemetry().queued_bytes, cur_bytes);
            assert_eq!(gate.writer.group.pending[0].req.logical_write_id, cur_id);
        }

        // 3a. `compact_group_proofs_under_policy` refuses when `before.fault()` detects an
        //     unreadable signature page instead of silently returning `Ok(0)`.
        {
            let dir = tempfile::tempdir().expect("tempdir 3");
            let data_dir = dir.path().join("data");
            let mut gate = open_disk_gate(dir.path(), 3_000);
            gate.writer.handle.compact().expect("compact baseline");

            let w_p1 = page_req(
                &gate,
                "prune-before-fault",
                b"prune-fault-k1",
                b"v1",
                Expected::Absent,
                WriteClass::PageData,
                3_100,
                place,
            );
            let p1_id = w_p1.logical_write_id;
            gate.submit_group_write(w_p1).expect("queue w_p1");
            let report = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(3_400))
                .expect("flush w_p1");
            let seq1 = report.committed_seq.expect("committed seq");

            // Compact the signature into its own page file BEFORE setting retention so the
            // retention setting lives in the in-memory journal and never touches `sig_files`.
            let sig_files = compact_new_files(&data_dir, &mut gate);
            set_vault_setting(
                &mut gate,
                &keys::RECEIPT_RETENTION,
                SettingValue::Text(crate::tables::RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE.into()),
                3_450,
            );
            gate.writer.handle.hold_pages_under(Some(0));
            for file in &sig_files {
                let _ = corrupt_all_pages(&data_dir.join(file));
            }
            assert_eq!(gate.store.unread_so_far(), gate.unread_asked);

            let err = gate
                .compact_group_proofs_under_policy(seq1 + 1, at(3_500))
                .expect_err("prune must refuse when before.fault() sees damaged signature");
            assert_eq!(err.word, core_rows::store::words::DAMAGED);
            assert!(gate.writer.group.compacted_proof_horizon.is_none());
            assert!(gate.writer.group.unavailable_proofs.is_empty());
            assert!(!matches!(
                gate.lookup_recovered_slot(&p1_id).unwrap().proof_status,
                ProofStatus::ExplicitlyUnavailable { .. }
            ));
        }

        // 3b. `compact_group_proofs_under_policy` refuses when `nothing_unread(self)` reports a
        //     prior Store unread fault even if `before.fault()` is `None` and the signature is
        //     readable.
        {
            let dir = tempfile::tempdir().expect("tempdir 4");
            let data_dir = dir.path().join("data");
            let mut gate = open_disk_gate(dir.path(), 4_000);
            gate.writer.handle.compact().expect("compact baseline");

            let probe_key = RowKey::new(core_memory::TABLE_ENTITY, b"prune-unread-probe".to_vec());
            let probe_stamp = Stamp {
                who: gate.machine,
                when: Moment(4_060),
                basis: Id::of(P, &[b"probe-4"]),
                machine: gate.machine,
            };
            let proof = gate
                .writer
                .handle
                .apply_proved(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: probe_key.clone(),
                        row: Row::new(
                            core_memory::KIND_CONTACT,
                            place,
                            probe_stamp,
                            b"probe".to_vec(),
                        ),
                    }],
                })
                .expect("plant unrelated probe row");
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
            let probe_files = compact_new_files(&data_dir, &mut gate);

            // Set retention and commit a group write BEFORE corrupting `probe_files` so both the
            // retention setting and the signature live in the uncorrupted in-memory journal.
            set_vault_setting(
                &mut gate,
                &keys::RECEIPT_RETENTION,
                SettingValue::Text(crate::tables::RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE.into()),
                4_080,
            );
            let w_p2 = page_req(
                &gate,
                "prune-nothing-unread",
                b"prune-unread-k2",
                b"v2",
                Expected::Absent,
                WriteClass::PageData,
                4_100,
                place,
            );
            let p2_id = w_p2.logical_write_id;
            gate.submit_group_write(w_p2).expect("queue w_p2");
            let report = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(4_400))
                .expect("flush w_p2");
            let seq_before = report.committed_seq.expect("committed seq");
            let rec2 = gate.lookup_recovered_slot(&p2_id).unwrap().clone();
            let sig_key2 = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, rec2.receipt.id.0);
            assert!(gate.store.snapshot().get(&sig_key2).is_some());

            // Evict cached pages, corrupt the unrelated probe file, and trigger an unread fault.
            gate.writer.handle.hold_pages_under(Some(0));
            for file in &probe_files {
                let _ = corrupt_all_pages(&data_dir.join(file));
            }
            assert!(gate.store.snapshot().get(&probe_key).is_none());
            assert!(gate.store.unread_so_far() > gate.unread_asked);

            let err = gate
                .compact_group_proofs_under_policy(seq_before + 1, at(4_500))
                .expect_err("prune must refuse on pending Store unread fault");
            assert_eq!(err.word, core_rows::store::words::DAMAGED);
            assert_eq!(
                gate.store.snapshot().seq(),
                seq_before,
                "refused prune must commit nothing"
            );
            assert!(
                gate.store.snapshot().get(&sig_key2).is_some(),
                "refused prune must not delete the stored receipt signature"
            );
            assert!(gate.writer.group.compacted_proof_horizon.is_none());
            assert!(gate.writer.group.unavailable_proofs.is_empty());
            assert!(!matches!(
                gate.lookup_recovered_slot(&p2_id).unwrap().proof_status,
                ProofStatus::ExplicitlyUnavailable { .. }
            ));
        }
    }

    fn register_doc_page_kind(gate: &mut Gate) -> core_rows::store::KindDecl {
        let page_kind = core_rows::store::KindDecl::new(
            Name::new("notes.page"),
            core_memory::TABLE_ENTITY,
            core_rows::store::Shape::Entity {
                document: Some(core_rows::store::DocumentForm::Text),
            },
        );
        let mut builder = core_base::register::RegisterBuilder::new(gate.tables.kinds.list());
        for d in gate.tables.kinds.iter() {
            builder
                .declare(&d.owner, d.name.clone(), d.what.clone())
                .expect("copy existing kind");
        }
        builder
            .declare(
                &Name::new("notes"),
                page_kind.name.clone(),
                page_kind.clone(),
            )
            .expect("declare notes.page kind");
        std::sync::Arc::make_mut(&mut gate.tables).kinds = builder.close();
        gate.writer
            .handle
            .set_kinds(&gate.tables.kinds)
            .expect("update store kinds");
        gate.refresh_read_handle();
        page_kind
    }

    fn doc_group_req(
        gate: &Gate,
        tag: &str,
        batch: Batch,
        ms: u64,
        place: Place,
    ) -> GroupWriteRequest {
        let actor = Holder::machine(gate.machine);
        let call = CallId::of(&[b"doc-head-gc-call", tag.as_bytes()]);
        let plan = CommitPlan {
            header: ActHeader {
                call,
                verb: Name::new("gate.page_data.put"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch,
            clear: Vec::new(),
            keep_answer: None,
        };
        GroupWriteRequest {
            logical_write_id: Id::of(P, &[b"doc-head-gc-logical", tag.as_bytes()]),
            request_digest: Id::of(P, &[b"doc-head-gc-req", tag.as_bytes()]),
            plan,
            write_class: WriteClass::PageData,
            enqueued_at: at(ms),
            payload_commitment: None,
        }
    }

    fn doc_reader(
        name: &str,
        place: Place,
        at_ms: u64,
        window: core_rows::scope::Window,
    ) -> crate::view::Reader {
        crate::view::Reader::Value(core_rows::scope::ScopeValue {
            reader: Id::of(P, &[b"doc-reader", name.as_bytes()]),
            at: Moment(at_ms),
            sights: vec![core_rows::scope::Sight {
                place,
                window,
                floor: core_rows::scope::level::PUBLIC,
            }],
        })
    }

    fn doc_narrowed_view(
        gate: &Gate,
        times: Times,
        caller: crate::view::Reader,
    ) -> crate::view::NarrowedView {
        let read = gate.read_state(times);
        crate::view::NarrowedView::new(
            &read,
            crate::view::BodyOf::Pack(Name::new("notes")),
            caller,
            Vec::new(),
        )
    }

    fn scanned_head_for_reader(
        gate: &Gate,
        times: Times,
        caller: crate::view::Reader,
        entity: core_memory::EntityId,
    ) -> (Option<core_rows::document::Version>, Option<(Moment, Id)>) {
        use core_memory::shapes::TABLE_DOCUMENT;
        use core_memory::text_ops::head_edited_scanned;
        let snap = gate.store.snapshot();
        let raw = doc_narrowed_view(gate, times, caller);
        if raw.get(&core_memory::entity_key(entity)).is_none() {
            return (None, None);
        }
        let prefix = entity.0.to_stored();
        let rows = raw.scan(&TABLE_DOCUMENT, &prefix);
        if rows.len() == snap.scan(&TABLE_DOCUMENT, &prefix).len() {
            head_edited_scanned(&raw, entity, Some(rows))
        } else {
            (None, None)
        }
    }

    fn commit_doc_entity(
        gate: &mut Gate,
        page_kind: &core_rows::store::KindDecl,
        place: Place,
        origin: &[u8],
        text: &str,
        ms: u64,
    ) -> core_memory::EntityId {
        use core_rows::memory::{NewEntity, Source, WriteContext, Writer, WriterClass};
        let cx = WriteContext {
            writer: Writer {
                id: gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(ms),
        };
        let new = NewEntity {
            origin: origin.to_vec(),
            place,
            label: "note".into(),
            fields: std::collections::BTreeMap::new(),
            level: core_rows::scope::level::PUBLIC,
            document: Some(text.into()),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (entity, batch) = core_memory::put_entity_with_document(
            &gate.store.snapshot(),
            &|_| true,
            page_kind,
            &cx,
            new,
        )
        .expect("put_entity_with_document builds");
        let actor = Holder::machine(gate.machine);
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"doc-birth", origin]),
                verb: Name::new("gate.page_data.put"),
                actor,
                for_whom: actor,
                place,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch,
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(gate, plan, at(ms)).expect("entity birth commits");
        entity
    }

    #[test]
    fn group_commit_document_head_recomputes_stamp_from_t0_to_t1_matching_full_scan() {
        use core_memory::index::{DocumentHeadSummary, TABLE_DOC_HEAD, doc_head_key};
        use core_memory::shapes::TABLE_DOCUMENT;
        use core_memory::text_ops::document_edited_scanned;
        use core_rows::memory::{MemoryCalls, Source, WriteContext, Writer, WriterClass};
        use core_rows::scope::Window;

        let mut gate = open_rooted_mem(100);
        let page_kind = register_doc_page_kind(&mut gate);
        let place = vault_place();
        let entity = commit_doc_entity(&mut gate, &page_kind, place, b"doc-t0-t1", "alpha", 500);
        let head_key = doc_head_key(entity);

        let t0 = 1_000;
        let t1 = 1_250;
        let cx = WriteContext {
            writer: Writer {
                id: gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(t0),
        };
        let edit_batch = core_memory::edit_document(
            &gate.store.snapshot(),
            &page_kind,
            &cx,
            entity,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " beta".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit_document builds");

        // Confirm the queued batch carries the pre-flush T0 summary before flushing at T1.
        let queued_head = edit_batch
            .wants
            .iter()
            .find_map(|want| match want {
                Want::Put(d) if d.key == head_key && d.kind == TABLE_DOC_HEAD => {
                    postcard::from_bytes::<DocumentHeadSummary>(&d.body).ok()
                }
                _ => None,
            })
            .expect("edit batch carries pre-flush TABLE_DOC_HEAD");
        assert_eq!(queued_head.max_when, Moment(t0));
        assert_eq!(queued_head.edited, Some((Moment(t0), gate.machine)));

        let req = doc_group_req(&gate, "edit-t0-t1", edit_batch, t0, place);
        assert!(matches!(
            gate.submit_group_write(req).expect("edit queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let report = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(t1))
            .expect("group commit flushes at T1");
        assert_eq!(report.outcomes.len(), 1);
        let slot_receipt = match &report.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt,
            other => panic!("expected Committed outcome, got {other:?}"),
        };
        assert!(
            !slot_receipt.changed.contains(&head_key),
            "TABLE_DOC_HEAD is an index table and must stay unnamed in Receipt.changed"
        );

        let snap = gate.store.snapshot();
        let stored_head = snap
            .get(&head_key)
            .expect("TABLE_DOC_HEAD present after flush")
            .read::<DocumentHeadSummary>()
            .expect("TABLE_DOC_HEAD decodes");
        assert!(stored_head.uniform_plain);
        assert_eq!(stored_head.doc_row_count, 2);
        assert_eq!(stored_head.min_when, Moment(500));
        assert_eq!(stored_head.max_when, Moment(t1));
        assert_eq!(stored_head.edited, Some((Moment(t1), gate.machine)));
        assert!(stored_head.version.is_some());

        let reader = doc_reader("unbounded", place, t1, Window::ALWAYS);
        let expected_head = scanned_head_for_reader(&gate, at(t1), reader.clone(), entity);
        assert_eq!(
            expected_head,
            (stored_head.version.clone(), Some((Moment(t1), gate.machine)))
        );

        let fast_view = doc_narrowed_view(&gate, at(t1), reader.clone());
        let fast_head = fast_view.memory().head_edited(&snap, entity);
        assert_eq!(fast_head, expected_head);
        assert!(
            fast_view
                .served()
                .iter()
                .any(|r| r.key == core_memory::entity_key(entity))
        );
        assert!(
            fast_view
                .served()
                .iter()
                .all(|r| r.key.table != TABLE_DOCUMENT),
            "head_edited must use the finalized fast head without scanning TABLE_DOCUMENT"
        );

        let edited_view = doc_narrowed_view(&gate, at(t1), reader.clone());
        let fast_edited = edited_view.memory().document_edited(&snap, entity);
        let scan_view = doc_narrowed_view(&gate, at(t1), reader);
        let scanned_edited = document_edited_scanned(&scan_view, entity, None);
        assert_eq!(fast_edited, Some((Moment(t1), gate.machine)));
        assert_eq!(fast_edited, scanned_edited);
    }

    #[test]
    fn group_commit_document_head_window_sight_boundary_fails_closed() {
        use core_memory::index::{DocumentHeadSummary, doc_head_key};
        use core_memory::shapes::TABLE_DOCUMENT;
        use core_rows::memory::{MemoryCalls, Source, WriteContext, Writer, WriterClass};
        use core_rows::scope::Window;

        let mut gate = open_rooted_mem(100);
        let page_kind = register_doc_page_kind(&mut gate);
        let place = vault_place();
        let entity = commit_doc_entity(&mut gate, &page_kind, place, b"doc-window", "alpha", 500);

        let t0 = 1_000;
        let t1 = 1_250;
        let cx = WriteContext {
            writer: Writer {
                id: gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(t0),
        };
        let edit_batch = core_memory::edit_document(
            &gate.store.snapshot(),
            &page_kind,
            &cx,
            entity,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " secret-after-window".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit_document builds");
        let req = doc_group_req(&gate, "edit-window-boundary", edit_batch, t0, place);
        assert!(matches!(
            gate.submit_group_write(req).expect("edit queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        gate.flush_group_commit(FlushReason::WindowElapsed, at(t1))
            .expect("group commit flushes at T1");

        let snap = gate.store.snapshot();
        let stored_head = snap
            .get(&doc_head_key(entity))
            .expect("TABLE_DOC_HEAD exists")
            .read::<DocumentHeadSummary>()
            .expect("decodes");
        assert_eq!(stored_head.max_when, Moment(t1));

        // Reader window [0, T0 + 1) strictly separates pre-flush T0 from stamped T1.
        let cut_window = Window {
            from: Some(Moment(0)),
            until: Some(Moment(t0 + 1)),
        };
        let cut_reader = doc_reader("window-between-t0-t1", place, t1, cut_window);
        let check_view = doc_narrowed_view(&gate, at(t1), cut_reader.clone());
        assert!(
            check_view.get(&core_memory::entity_key(entity)).is_some(),
            "entity born at 500 is visible inside [0, T0 + 1)"
        );
        let raw_doc_times: Vec<Moment> = snap
            .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
            .into_iter()
            .map(|(_, row)| row.stamp.when)
            .collect();
        assert_eq!(raw_doc_times.len(), 2);
        assert!(raw_doc_times.contains(&Moment(500)));
        assert!(raw_doc_times.contains(&Moment(t1)));
        assert!(
            check_view
                .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
                .is_empty(),
            "NarrowedView withholds the document whole when the T1 edit lies outside [0, T0 + 1)"
        );
        let expected_cut = scanned_head_for_reader(&gate, at(t1), cut_reader.clone(), entity);
        assert_eq!(expected_cut, (None, None));

        let head_view = doc_narrowed_view(&gate, at(t1), cut_reader.clone());
        assert_eq!(
            head_view.memory().head_edited(&snap, entity),
            (None, None),
            "head_edited must withhold T1 edit from [0, T0 + 1) reader identically to full scan"
        );
        let edited_view = doc_narrowed_view(&gate, at(t1), cut_reader);
        assert_eq!(
            edited_view.memory().document_edited(&snap, entity),
            None,
            "document_edited must withhold T1 edit from [0, T0 + 1) reader identically to full scan"
        );

        // Once the window covers T1, both head_edited and full scan admit the T1 head.
        let full_window = Window {
            from: Some(Moment(0)),
            until: Some(Moment(t1 + 1)),
        };
        let full_reader = doc_reader("window-covers-t1", place, t1, full_window);
        let expected_full = scanned_head_for_reader(&gate, at(t1), full_reader.clone(), entity);
        assert_eq!(
            expected_full,
            (stored_head.version, Some((Moment(t1), gate.machine)))
        );
        let full_view = doc_narrowed_view(&gate, at(t1), full_reader);
        assert_eq!(full_view.memory().head_edited(&snap, entity), expected_full);
    }

    #[test]
    fn group_commit_document_head_unindexed_touch_deletes_prior_and_same_batch_head() {
        use core_memory::index::{TABLE_DOC_HEAD, doc_head_key};
        use core_memory::lineage::{Lineage, SealCause, lineage_draft};
        use core_memory::shapes::TABLE_DOCUMENT;
        use core_rows::memory::{MemoryCalls, NewEntity, Source, WriteContext, Writer, WriterClass};
        use core_rows::scope::Window;

        let mut gate = open_rooted_mem(100);
        let page_kind = register_doc_page_kind(&mut gate);
        let place = vault_place();

        // Part A: Prior TABLE_DOC_HEAD committed earlier in `before` is deleted by an unindexed
        // grouped document touch (without an accompanying TABLE_DOC_HEAD put).
        let e_prior = commit_doc_entity(&mut gate, &page_kind, place, b"doc-prior", "start", 500);
        let prior_head_key = doc_head_key(e_prior);
        assert!(
            gate.store.snapshot().get(&prior_head_key).is_some(),
            "prior head exists before grouped unindexed edit"
        );

        let t0 = 1_000;
        let t1 = 1_250;
        let cx_prior = WriteContext {
            writer: Writer {
                id: gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(t0),
        };
        let mut unindexed_edit = core_memory::edit_document(
            &gate.store.snapshot(),
            &page_kind,
            &cx_prior,
            e_prior,
            core_memory::DocumentChange {
                offset: 5,
                remove: 0,
                insert: " more".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit_document builds");
        unindexed_edit.wants.retain(|want| match want {
            Want::Put(d) => d.key.table != TABLE_DOC_HEAD,
            Want::Delete(k) => k.table != TABLE_DOC_HEAD,
            Want::Owe { .. } => true,
        });
        let req_prior = doc_group_req(&gate, "unindexed-prior", unindexed_edit, t0, place);
        assert!(matches!(
            gate.submit_group_write(req_prior).expect("queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let flush_prior = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(t1))
            .expect("unindexed grouped edit flushes");
        assert_eq!(flush_prior.outcomes.len(), 1);
        let prior_receipt = match &flush_prior.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt,
            other => panic!("expected Committed, got {other:?}"),
        };
        assert!(
            !prior_receipt.changed.contains(&prior_head_key),
            "synthesized TABLE_DOC_HEAD delete must stay unnamed in Receipt.changed"
        );

        let snap_a = gate.store.snapshot();
        assert!(
            snap_a.get(&prior_head_key).is_none(),
            "unindexed grouped document edit must delete the prior TABLE_DOC_HEAD row"
        );
        let all_reader = doc_reader("all-a", place, t1, Window::ALWAYS);
        let expected_a = scanned_head_for_reader(&gate, at(t1), all_reader.clone(), e_prior);
        assert_eq!(expected_a.1, Some((Moment(t1), gate.machine)));
        let view_a = doc_narrowed_view(&gate, at(t1), all_reader);
        assert_eq!(view_a.memory().head_edited(&snap_a, e_prior), expected_a);
        assert!(
            view_a
                .served()
                .iter()
                .any(|r| r.key.table == TABLE_DOCUMENT),
            "with TABLE_DOC_HEAD deleted, head_edited must fall back to full scan"
        );
        let cut_reader = doc_reader(
            "cut-a",
            place,
            t1,
            Window {
                from: Some(Moment(0)),
                until: Some(Moment(t0 + 1)),
            },
        );
        assert_eq!(
            doc_narrowed_view(&gate, at(t1), cut_reader)
                .memory()
                .head_edited(&snap_a, e_prior),
            (None, None)
        );

        // Part B: Slot 1 creates TABLE_DOC_HEAD in `overlay.staged` (absent in `before`) and
        // Slot 2 in the SAME group commit batch writes a side row (sealed lineage on the document
        // row) without a TABLE_DOC_HEAD put; Slot 2 must see Slot 1's staged head on `&overlay`
        // and delete it so the committed Store holds no stale head.
        let t2 = 2_000;
        let t3 = 2_250;
        let cx_same = WriteContext {
            writer: Writer {
                id: gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(t2),
        };
        let (e_same, slot1_batch) = core_memory::put_entity_with_document(
            &gate.store.snapshot(),
            &|_| true,
            &page_kind,
            &cx_same,
            NewEntity {
                origin: b"doc-same-batch".to_vec(),
                place,
                label: "same".into(),
                fields: std::collections::BTreeMap::new(),
                level: core_rows::scope::level::PUBLIC,
                document: Some("fresh".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("slot 1 entity+doc builds");
        let same_head_key = doc_head_key(e_same);
        assert!(
            gate.store.snapshot().get(&same_head_key).is_none(),
            "TABLE_DOC_HEAD must be absent in `before` prior to the multi-slot batch"
        );
        assert!(
            slot1_batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key == same_head_key)),
            "slot 1 batch must stage TABLE_DOC_HEAD"
        );
        let doc_row_key = slot1_batch
            .wants
            .iter()
            .find_map(|w| match w {
                Want::Put(d) if d.key.table == TABLE_DOCUMENT => Some(d.key.clone()),
                _ => None,
            })
            .expect("slot 1 writes a TABLE_DOCUMENT row");

        let seal = Lineage {
            sealed: Some(SealCause::SourceErased),
            ..Lineage::default()
        };
        let slot2_batch = Batch::new().put(lineage_draft(&doc_row_key, place, &seal));

        let req_slot1 = doc_group_req(&gate, "same-batch-slot1", slot1_batch, t2, place);
        let req_slot2 = doc_group_req(&gate, "same-batch-slot2", slot2_batch, t2 + 20, place);
        assert!(matches!(
            gate.submit_group_write(req_slot1).expect("slot 1 queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        assert!(matches!(
            gate.submit_group_write(req_slot2).expect("slot 2 queues"),
            SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ));
        let flush_same = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(t3))
            .expect("multi-slot batch flushes");
        assert_eq!(flush_same.outcomes.len(), 2);
        for outcome in &flush_same.outcomes {
            match &outcome.status {
                SlotOutcomeStatus::Committed { receipt, .. } => {
                    assert!(!receipt.changed.contains(&same_head_key));
                }
                other => panic!("expected both slots Committed, got {other:?}"),
            }
        }

        let snap_b = gate.store.snapshot();
        assert!(
            snap_b.get(&same_head_key).is_none(),
            "slot 2 side-row touch must delete slot 1's same-batch TABLE_DOC_HEAD"
        );
        let reader_b = doc_reader("all-b", place, t3, Window::ALWAYS);
        let expected_b = scanned_head_for_reader(&gate, at(t3), reader_b.clone(), e_same);
        assert_eq!(
            expected_b,
            (None, None),
            "sealed document row must withhold the document on full scan"
        );
        assert_eq!(
            doc_narrowed_view(&gate, at(t3), reader_b.clone())
                .memory()
                .head_edited(&snap_b, e_same),
            (None, None),
            "head_edited must fail closed identically to full scan after same-batch head deletion"
        );
        assert_eq!(
            doc_narrowed_view(&gate, at(t3), reader_b)
                .memory()
                .document_edited(&snap_b, e_same),
            None
        );
    }
}
