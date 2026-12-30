//! Secret's verbs (DESIGN.md 3.16; step 3, 1.2; "What a bare node can do" item 7): put a secret
//! (its value into custody, a handle back); use it for a caller without showing it; lend it into a
//! sandbox; reveal it; rotate it; take it back; erase it.
//!
//! Secret sits below the Store, so its custody rows (`secret.custody`, `secret.lend`, keyed by the
//! value's and the lend's id) are written HERE from the records Secret's moves give.
//!
//! Card T27, the order of every move of custody. What adds a key is saved first, as a pending
//! deposit, and the act names it: [`put_deposited`] and [`rotate_deposited`] take the deposit's
//! handle in their args (never the bytes) and only READ the keystore. What destroys a key runs
//! after the commit that owes it: an erase is [`erase_rows`] (pure), the commit, then
//! [`finish_erase_witnessed`] against the Store's witness. The declared verbs' `CoreVerbFn` of
//! put, rotate and erase refuses with `gate.body_needs_handle`. Three moves give a ticket that is not `Clone` and not serde
//! (`AdmittedUse`, `PendingLend`, `PendingReveal`), consumed after the commit: they are built as
//! `*_outside_body` functions that give the answer AND the ticket; their `CoreVerbFn` gives the
//! same rows and drops the ticket, so a Gate that ran only the body could never hand bytes out.
//!
//! What the Gate must do with `ProofOfCommit` for a lend (SE-7) and a reveal (SE-1):
//! 1. call `lend_outside_body` (or `reveal_outside_body`) and keep the ticket; no lock is held;
//! 2. commit the answer's batch with the receipt through `WriteHandle::apply_proved`, which gives a
//!    `core_store::ProofOfCommit` listing `committed_body_digest` of every row body it put;
//! 3. call `core_secret::custody::hand_over_to(sandbox, &keystore, &record, &lend, pending, &proof)`
//!    (a reveal: `hand_reveal_to`) with the rows the move gave, which the commit holds;
//! 4. the bytes go to the sandbox port only (never the caller, a row, a log or a receipt).
//!    If the commit is refused, the ticket is dropped and no byte leaves; an open lend whose bytes
//!    never left ends at its cutoff (`tick`).

use super::{args, effects, needs_handle, output, read, write, words};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{classes, effects as guarded};
use core_base::fingerprint::Id;
use core_pack_api::{ActContext, MoneyOut, PayerLine, Quote, Undo};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_decls::secret::RequestTable;
use core_secret::broker::{AdmittedUse, Binding, OutsideRequest, Placement, UseAsk, admit_use};
use core_secret::custody::{
    CustodyReceipt, KIND_CUSTODY_RECORD, KIND_LEND, LendAsk, LendBasis, LendTarget, PendingHandle, PendingLend, PendingReveal, PutAsk, PutBy,
    RevealAsk, RevealBasis, TABLE_CUSTODY, TABLE_LEND, WORK_LEND_CLEANUP,
};
use core_secret::settings::LeavingGuards;
use core_secret::{CustodyRecord, Keystore, LendId, LendRecord, ListedSecret, SecretId};
use core_decls::setting::Loss;
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};

pub const PUT: Name = Name::new("secret.put");
pub const USE: Name = Name::new("secret.use");
pub const USE_PAID: Name = Name::new("secret.use_paid");
pub const LEND: Name = Name::new("secret.lend");
pub const REVEAL: Name = Name::new("secret.reveal");
pub const ROTATE: Name = Name::new("secret.rotate");
pub const TAKE_BACK: Name = Name::new("secret.take_back");
pub const ERASE: Name = Name::new("secret.erase");
pub const LIST: Name = Name::new("secret.list");

// --- Input and output forms -------------------------------------------------------------------

/// `secret.put`, the old args with the bytes.
// TRIAL[join-b05-1]: these args carry the value, so a put held for an ask would freeze it in the held act's row, outside custody (verbs-b-14). The Gate's door decodes them, deposits the bytes and frames `PutDepositedArgs` for `put_deposited`; no body takes them.
#[derive(Clone, Serialize, Deserialize)]
pub struct PutArgs {
    pub bindings: Vec<Binding>,
    pub placement: Placement,
    pub paid: bool,
    pub value: Vec<u8>,
}

/// `secret.put`, as card T27 has it: the bytes were deposited before the call
/// (`core_secret::custody::deposit`), and the args carry the deposit's handle, which shows nothing.
/// An act held for days, tried again or replayed names the same deposit and so the same row.
#[derive(Clone, Serialize, Deserialize)]
pub struct PutDepositedArgs {
    pub bindings: Vec<Binding>,
    pub placement: Placement,
    pub paid: bool,
    pub pending: PendingHandle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutDone {
    pub secret: SecretId,
    /// The text that stands where the value stood (`[secret:<short id>]`).
    pub handle: String,
}

/// `secret.use` and `secret.use_paid`.
// TRIAL[verbs-b-15]: "the binding the caller's Grant must name" (ARCH-0069): no Grant carries a binding (account, destination, purpose); the caller names it here and Secret checks it is the value's and that the request goes where it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseArgs {
    pub secret: SecretId,
    pub binding: Binding,
    pub request: OutsideRequest,
}

/// `secret.lend`.
// TRIAL[verbs-b-16]: "a caller under a further Grant, or with an Owner's yes" is the Gate's judgement, and `ActContext` does not hand the Grants the act runs under; the caller names the basis and the Gate must check it against `ActHeader::under`.
/// The basis is the caller's own or none (card T27): the body passes it as it is, and Secret judges it under the
/// guards in force. The args are written in ONE form, with an optional basis.
// TRIAL[join-T27-basis]: the parameter `B` lets a caller that still writes a bare basis build the args; both spellings write the one form. It goes, with `as_optional`, when the callers in `core-gate/src/call/tests_joins.rs` write `Some(..)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "B: Clone + Into<Option<LendBasis>>"))]
pub struct LendArgs<B = Option<LendBasis>> {
    pub secret: SecretId,
    pub holder: Id,
    pub target: LendTarget,
    pub until: Moment,
    #[serde(serialize_with = "as_optional::<LendBasis, _, _>")]
    pub basis: B,
}

fn as_optional<T: Serialize, B: Clone + Into<Option<T>>, S: serde::Serializer>(basis: &B, to: S) -> Result<S::Ok, S::Error> {
    basis.clone().into().serialize(to)
}

/// What a lend answers: the lend and the digest of its committed row, which the Gate's
/// `ProofOfCommit` must hold before the bytes are handed over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LendMade {
    pub lend: LendId,
    pub secret: SecretId,
    pub version: u32,
    pub body_digest: Id,
}

/// `secret.reveal`; the basis as in [`LendArgs`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "B: Clone + Into<Option<RevealBasis>>"))]
pub struct RevealArgs<B = Option<RevealBasis>> {
    pub secret: SecretId,
    pub why: String,
    #[serde(serialize_with = "as_optional::<RevealBasis, _, _>")]
    pub basis: B,
}

// TRIAL[join-b05-1]: the args of a rotation as a caller writes them, with the bytes; the Gate's door decodes them and deposits, as for a put.
#[derive(Clone, Serialize, Deserialize)]
pub struct RotateArgs {
    pub secret: SecretId,
    pub value: Vec<u8>,
}

/// `secret.rotate`, as card T27 has it: the next value's deposit by its handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotateDepositedArgs {
    pub secret: SecretId,
    pub pending: PendingHandle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretArgs {
    pub secret: SecretId,
}

/// What `secret.list` answers: custody metadata of every secret standing at or inside the asked
/// place within the caller's reach, with no value bytes, version bytes, wrapping-key handle,
/// deposit handle, lend id, or placement member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretList {
    pub secrets: Vec<ListedSecret>,
}

// --- Declarations -----------------------------------------------------------------------------

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let custody = [effects::CUSTODY];
    let leaving = [Loss::SecretLeaving];
    let mut use_paid =
        write(USE_PAID, "secret.use_args", "secret.custody_receipt", classes::OUTBOUND_SEND, Undo::OneWay, &[effects::OUTSIDE_USE], &[Loss::MoneyLeaving], USE_PAID);
    // TRIAL[verbs-b-17]: a quote names one unit per verb; a paid credential's unit is its payer line's, so one core verb cannot name it. Built: the amount and the payer's line come from the input, in the unit `line.unit_of_payer`.
    use_paid.money = Some(MoneyOut { quote: Quote::Input { unit: Name::new("line.unit_of_payer") }, payer: PayerLine::Input });
    vec![
        CoreVerb { decl: write(PUT, "secret.put_args", "secret.put_done", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: TAKE_BACK }, &custody, &[], PUT), run: put },
        CoreVerb { decl: write(USE, "secret.use_args", "secret.custody_receipt", classes::OUTBOUND_SEND, Undo::OneWay, &[effects::OUTSIDE_USE], &[], USE), run: use_unpaid },
        CoreVerb { decl: use_paid, run: use_with_hold },
        // A lend puts the bytes into a sandbox: a secret leaving (DESIGN.md part 5).
        CoreVerb { decl: write(LEND, "secret.lend_args", "secret.lend_made", classes::OUTBOUND_SEND, Undo::OneWay, &custody, &leaving, LEND), run: lend },
        CoreVerb { decl: write(REVEAL, "secret.reveal_args", "secret.custody_receipt", classes::OUTBOUND_SEND, Undo::OneWay, &custody, &leaving, REVEAL), run: reveal },
        CoreVerb { decl: write(ROTATE, "secret.rotate_args", "secret.custody_receipt", classes::REVERSIBLE_WORK, Undo::Unstated, &custody, &[], ROTATE), run: rotate },
        CoreVerb { decl: write(TAKE_BACK, "secret.secret_args", "secret.custody_receipt", classes::REVERSIBLE_WORK, Undo::OneWay, &custody, &[], TAKE_BACK), run: take_back },
        // Erase destroys the value's last key: data with no copy (DESIGN.md part 5), a guarded act.
        CoreVerb {
            decl: write(ERASE, "secret.secret_args", "secret.custody_receipt", classes::ERASE, Undo::OneWay, &[effects::CUSTODY, guarded::ERASE], &[Loss::DataWithNoCopy], ERASE),
            run: erase,
        },
        CoreVerb {
            decl: read(LIST, "secret.nothing", "secret.listed", LIST),
            run: list,
        },
    ]
}

// --- Rows ---------------------------------------------------------------------------------------

fn custody_key(id: SecretId) -> RowKey {
    RowKey::by_id(TABLE_CUSTODY, id.0)
}

fn lend_key(id: LendId) -> RowKey {
    RowKey::by_id(TABLE_LEND, id.0)
}

/// The ONE place that says which bytes a row of Secret's holds.
// TRIAL[join-b05-3]: Secret's stored form is `core_secret::custody::row_body`; the entries of the Gate still read these two kinds with `Row::read` (the positional form) in nine places, so this writer keeps the positional form until they read through `custody_record_of` and `lend_record_of` below. Then `STORED_FORM` turns to true and the positional arm of the two readers goes.
const STORED_FORM: bool = false;

fn secret_row<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Draft {
    match STORED_FORM {
        true => Draft::new(key, kind, place, core_secret::custody::row_body(value)),
        false => Draft::of(key, kind, place, value),
    }
}

/// The draft of a custody record's row, at the record's own place: the one writer of its bytes, also for the
/// Gate's own commit of a record a renewal changed (a login the issuer ended).
pub fn record_draft(record: &CustodyRecord) -> Draft {
    secret_row(custody_key(record.id), KIND_CUSTODY_RECORD, record.place, record)
}

fn lend_draft(lend: &LendRecord, place: Place) -> Draft {
    secret_row(lend_key(lend.id), KIND_LEND, place, lend)
}

/// A custody row's record: Secret's one reader of its stored form, else the positional form.
pub fn custody_record_of(row: &Row) -> Option<CustodyRecord> {
    core_secret::custody::read_custody_record(&row.body).ok().or_else(|| row.read())
}

/// A lend row's record, read as [`custody_record_of`] reads.
pub fn lend_record_of(row: &Row) -> Option<LendRecord> {
    core_secret::custody::read_lend_record(&row.body).ok().or_else(|| row.read())
}

/// A custody record and its row's version, for the expectation of the move.
fn read_record(view: &dyn View, secret: SecretId) -> Result<(CustodyRecord, Id), Refusal> {
    let row = view.get(&custody_key(secret)).ok_or_else(|| Refusal::new(words::ROW_MISSING, "no custody record of this value here"))?;
    let record = custody_record_of(&row).ok_or_else(|| Refusal::new(words::ROW_MISSING, "the custody record does not read"))?;
    Ok((record, row.version()))
}

/// Every open lend the record lists, as read (SE-5: Secret refuses unless all are given).
fn open_lends(view: &dyn View, record: &CustodyRecord) -> Result<Vec<(LendRecord, Id)>, Refusal> {
    record
        .open_lends
        .iter()
        .map(|id| {
            let row = view.get(&lend_key(*id)).ok_or_else(|| Refusal::new(words::ROW_MISSING, format!("the open lend {id:?} is not on this machine")))?;
            let lend = lend_record_of(&row).ok_or_else(|| Refusal::new(words::ROW_MISSING, "a lend's row does not read"))?;
            Ok((lend, row.version()))
        })
        .collect()
}

/// The rows of a take back or an erase: the record, every lend it ended, and the clean-up owed.
fn closed_rows(record_version: Id, closed: &core_secret::custody::Closed, lends: &[(LendRecord, Id)]) -> Batch {
    let mut batch = Batch::new().expect(custody_key(closed.record.id), Expected::Version(record_version)).put(record_draft(&closed.record));
    for (ended, (_, version)) in closed.ended.iter().zip(lends) {
        batch = batch
            .expect(lend_key(ended.id), Expected::Version(*version))
            .put(lend_draft(ended, closed.record.place))
            .owe(WORK_LEND_CLEANUP, ended.id.0.to_stored().to_vec());
    }
    batch
}

fn receipt(r: &CustodyReceipt) -> Vec<u8> {
    output(r)
}

// --- Bodies that need the keystore --------------------------------------------------------------

fn put(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&PUT, "the keystore (the pending deposit is read there)", "core_body::part_b::secret::put_deposited"))
}

fn rotate(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&ROTATE, "the keystore (the pending deposit is read there)", "core_body::part_b::secret::rotate_deposited"))
}

fn erase(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&ERASE, "the keystore (every version's key is retired after the commit that says erased)", "core_body::part_b::secret::erase_rows"))
}

/// Put (step 3, 1.2, row 1; card T27): the pending deposit becomes the kept value's first
/// version. The keystore is read, never written; the row's id is the deposit's, so a second run of
/// the same act expects the same absent row.
pub fn put_deposited(keystore: &Keystore, cx: &ActContext, _view: &dyn View, input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: PutDepositedArgs = args(&PUT, input)?;
    let ask = PutAsk { place: cx.place, bindings: a.bindings, placement: a.placement, paid: a.paid, by: PutBy::Owner(cx.actor.id), now: cx.at };
    let kept = core_secret::custody::put_deposited(keystore, a.pending, ask)?;
    Ok(kept_answer(kept))
}

fn kept_answer(kept: core_secret::custody::Kept) -> CoreAnswer {
    let batch = Batch::new().expect(custody_key(kept.record.id), Expected::Absent).put(record_draft(&kept.record));
    CoreAnswer { output: output(&PutDone { secret: kept.record.id, handle: kept.handle.text() }), batch, acts: Vec::new() }
}

/// Rotate (row "rotate"; card T27): the pending deposit becomes the next version, and the commit
/// owes the retire of the keys the value no longer needs (`secret.retire_keys`): after the
/// witnessed commit the Gate calls `core_secret::custody::retire_after`, after a stop
/// `resume_retires` at `tick`.
pub fn rotate_deposited(keystore: &Keystore, cx: &ActContext, view: &dyn View, input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: RotateDepositedArgs = args(&ROTATE, input)?;
    let (record, version) = read_record(view, a.secret)?;
    let (next, r) = core_secret::custody::rotate_deposited(keystore, &record, a.pending, cx.actor.id, cx.at)?;
    let batch = Batch::new()
        .expect(custody_key(next.id), Expected::Version(version))
        .put(record_draft(&next))
        .owe(core_secret::custody::WORK_RETIRE_KEYS, next.id.0.to_stored().to_vec());
    Ok(CoreAnswer { output: receipt(&r), batch, acts: Vec::new() })
}

/// What an erase leaves to do once its commit has landed: Secret's ticket (the keys to retire).
pub struct EraseAfterCommit {
    ticket: core_secret::custody::EraseTicket,
}

/// The erase's rows, with nothing irreversible done (Secret's two-phase erase, first phase):
/// `prepare_erase` is pure; its record, ended lends and receipt are the batch, with the marker
/// `secret.retire_keys` owed in the same commit, so a crash between the commit and the retire is
/// finished at the next `tick` (`tick::owed::keys_to_retire`). The keys are retired only after the
/// commit, by [`finish_erase_witnessed`]. A refused, stale or held commit drops the ticket.
pub fn erase_rows(view: &dyn View, input: &[u8]) -> Result<(CoreAnswer, EraseAfterCommit), Refusal> {
    let a: SecretArgs = args(&ERASE, input)?;
    let (record, version) = read_record(view, a.secret)?;
    let lends = open_lends(view, &record)?;
    let given: Vec<LendRecord> = lends.iter().map(|(l, _)| l.clone()).collect();
    let prepared = core_secret::custody::prepare_erase(&record, &given)?;
    let batch = closed_rows(version, &prepared.closed, &lends).owe(core_secret::custody::WORK_RETIRE_KEYS, record.id.0.to_stored().to_vec());
    let answer = CoreAnswer { output: receipt(&prepared.closed.receipt), batch, acts: Vec::new() };
    Ok((answer, EraseAfterCommit { ticket: prepared.ticket }))
}

/// The ruling ERASE-WAIT for a secret's erase, joined by the Gate to [`erase_rows`]' batch: the entry names the
/// custody record's key, never a byte of the value.
pub fn erase_entry(cx: &ActContext, input: &[u8]) -> Result<Batch, Refusal> {
    let a: SecretArgs = args(&ERASE, input)?;
    Ok(crate::core_body::erase_entry(cx, ERASE, core_checkin::Erased::Row(custody_key(a.secret)), None))
}

/// The erase's second phase (card T27): once the commit that says erased landed, every version's
/// key is retired on `keystore` against the Store's witness of that commit (SE-6). A proof with
/// no witness retires nothing; after a stop the marker `secret.retire_keys` finishes it at `tick`.
pub fn finish_erase_witnessed(keystore: &mut Keystore, pending: EraseAfterCommit, proof: &dyn core_secret::custody::CommitProof) -> Result<(), Refusal> {
    core_secret::custody::finish_erase(keystore, pending.ticket, proof).map(|_| ())
}

// --- Bodies whose ticket is consumed after the commit ---------------------------------------------

/// A use without showing (row "use"): admitted here, placed by the Gate after the commit
/// (`core_secret::broker::place`, then the broker's send and `strip_answer`).
pub fn use_outside_body(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>, paid: bool) -> Result<(CoreAnswer, AdmittedUse), Refusal> {
    let verb = if paid { USE_PAID } else { USE };
    let a: UseArgs = args(&verb, input)?;
    let (record, _) = read_record(view, a.secret)?;
    // The request table is pack data (D10): a use a pack's body called nested is sorted (and paid) by that pack's
    // table, as its own request would be; the core's own uses are under the core's declaration.
    let table: RequestTable = facts.tables.requests.get(facts.called_by.unwrap_or(&core_pack::CORE)).cloned().unwrap_or_default();
    // A paid use names its hold: the one hold of this act (LN-6), which the Gate's `call` made
    // before the body ran, because the verb declares money leaving.
    let hold = paid.then(|| core_line::HeldFor::Act(cx.act).hold_id().0);
    let admitted = admit_use(&record, UseAsk { granted: Some(a.binding), request: a.request, hold }, &table)?;
    Ok((CoreAnswer { output: receipt(&admitted.receipt), batch: Batch::new(), acts: Vec::new() }, admitted))
}

fn use_unpaid(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    use_outside_body(cx, view, input, facts, false).map(|(a, _)| a)
}

fn use_with_hold(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    use_outside_body(cx, view, input, facts, true).map(|(a, _)| a)
}

/// The guards before a secret leaves, as Secret's Settings in force say them for this act, read once (card T27). A
/// key that does not read is at its strictest: the guard is on.
// TRIAL[join-secret-keys]: the Gate's tables do not declare Secret's Setting keys yet (`core_secret::settings::setting_keys`), so every guard reads on until they do.
fn leaving_guards(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>) -> LeavingGuards {
    let at = super::super::part_a::setting::read_at(view, cx, facts).ok();
    LeavingGuards::in_force(&|key| Some(core_setting::value_in_force(view, &facts.tables.keys, key, at.as_ref()?).ok()?.value))
}

/// A lend (row "lend"): the custody record and the lend's row, written BEFORE any byte is handed
/// over (SE-7). The ticket is the Gate's to keep across the commit (see the head).
// TRIAL[verbs-b-19]: `PendingLend` is not `Clone`, not serde, has private fields and a random lend id, so it cannot leave a `CoreVerbFn` through `CoreAnswer` and cannot be made again after the commit; the Gate must run this function itself and keep the ticket, or Secret must give a constructor from the committed `LendRecord`.
pub fn lend_outside_body(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<(CoreAnswer, PendingLend), Refusal> {
    let a: LendArgs = args(&LEND, input)?;
    let (record, version) = read_record(view, a.secret)?;
    // A paid value is refused here (`secret.paid_without_hold`): this verb declares no money, so no
    // hold exists for it. A paid lend needs a verb that declares money leaving, as `secret.use_paid`.
    let ask = LendAsk { holder: a.holder, target: a.target, until: a.until, now: cx.at, basis: a.basis, hold: None };
    let opened = core_secret::custody::lend_under(&record, ask, &leaving_guards(cx, view, facts))?;
    let lend_row = lend_draft(&opened.lend, opened.record.place);
    let made = LendMade { lend: opened.lend.id, secret: record.id, version: opened.lend.version, body_digest: core_secret::committed_body_digest(&lend_row.body) };
    let batch = Batch::new()
        .expect(custody_key(record.id), Expected::Version(version))
        .put(record_draft(&opened.record))
        .expect(lend_key(opened.lend.id), Expected::Absent)
        .put(lend_row);
    Ok((CoreAnswer { output: output(&made), batch, acts: Vec::new() }, opened.pending))
}

fn lend(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    lend_outside_body(cx, view, input, facts).map(|(a, _)| a)
}

/// A reveal (row "reveal"): the record with the reveal counted, then the bytes after the commit.
pub fn reveal_outside_body(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<(CoreAnswer, PendingReveal), Refusal> {
    let a: RevealArgs = args(&REVEAL, input)?;
    let (record, version) = read_record(view, a.secret)?;
    let opened = core_secret::custody::reveal_under(&record, RevealAsk { to: cx.actor.id, why: a.why, basis: a.basis }, &leaving_guards(cx, view, facts))?;
    let batch = Batch::new().expect(custody_key(record.id), Expected::Version(version)).put(record_draft(&opened.record));
    Ok((CoreAnswer { output: receipt(&opened.receipt), batch, acts: Vec::new() }, opened.pending))
}

/// The Owner's export with his kept values, first step (Secret's `prepare_export`): every kept value's record with
/// the reveal counted, for the export act's own commit, and the ticket the Gate spends after that commit against its
/// witness (`core_secret::custody::export_values`, which seals the values for the archive `archive`). `view` is the
/// whole vault; `act` is the Owner's own act the receipts stand on. Nothing is opened here.
pub fn export_values_outside_body(view: &dyn View, owner: Id, act: Id, archive: Id) -> Result<(Batch, core_secret::custody::PendingExport), Refusal> {
    let read: Vec<(CustodyRecord, Id)> = view.scan(&TABLE_CUSTODY, b"").into_iter().filter_map(|(_, row)| Some((custody_record_of(&row)?, row.version()))).collect();
    let records: Vec<CustodyRecord> = read.iter().map(|(record, _)| record.clone()).collect();
    let ask = core_secret::custody::ExportAsk { basis: core_secret::custody::ExportBasis::OwnersOwn { owner, act }, archive };
    let opened = core_secret::custody::prepare_export(&records, ask)?;
    let mut batch = Batch::new();
    for counted in &opened.records {
        let (_, version) = read.iter().find(|(record, _)| record.id == counted.id).expect("a counted record is one that was read");
        batch = batch.expect(custody_key(counted.id), Expected::Version(*version)).put(record_draft(counted));
    }
    Ok((batch, opened.pending))
}

fn reveal(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    reveal_outside_body(cx, view, input, facts).map(|(a, _)| a)
}

// --- A pure body ----------------------------------------------------------------------------------

/// Take back (row "take back"): custody closed, every open lend ended, its clean-up owed (SE-5).
fn take_back(cx: &ActContext, view: &dyn View, input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: SecretArgs = args(&TAKE_BACK, input)?;
    let (record, version) = read_record(view, a.secret)?;
    let lends = open_lends(view, &record)?;
    let given: Vec<LendRecord> = lends.iter().map(|(l, _)| l.clone()).collect();
    let closed = core_secret::custody::take_back(&record, &given, cx.actor.id)?;
    Ok(CoreAnswer { output: receipt(&closed.receipt), batch: closed_rows(version, &closed, &lends), acts: Vec::new() })
}

/// True when every holder on this act holds `secret.list` at `place`. At `cx.place` itself the
/// Gate already proved `secret.list`; at a sub-place strictly inside `cx.place`, a Grant standing
/// at `cx.place` may have been narrowed away, so we judge again there.
fn may_list_at(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, place: &Place) -> bool {
    if *place == cx.place {
        return true;
    }
    let chain = crate::core_body::chain_at(view, place)
        .unwrap_or_else(|_| core_scope::ParentChain::alone(*place));
    let f = facts.folded;
    let reach = core_grant::Reach::At(*place);
    let holds = |holder| {
        core_gate_read::judge::judge_with_table_max_hops_folded(
            f,
            &facts.tables.keys,
            holder,
            &LIST,
            &reach,
            f.role_table(),
            &chain,
            facts.times.authority,
        )
        .into_result()
        .is_ok()
    };
    holds(&cx.actor) && (cx.for_whom == cx.actor || holds(&cx.for_whom))
}

/// List custody metadata at and inside `cx.place` without opening the keystore, writing any row,
/// or counting any reveal or lend.
fn list(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (): () = args(&LIST, input)?;
    let mut secrets = Vec::new();
    for (_, row) in view.scan(&TABLE_CUSTODY, b"") {
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        let Some(record) = custody_record_of(&row) else {
            continue;
        };
        if !record.place.is_inside(&cx.place) {
            continue;
        }
        if !may_list_at(cx, view, facts, &row.place)
            || (record.place != row.place && !may_list_at(cx, view, facts, &record.place))
        {
            continue;
        }
        secrets.push(ListedSecret::from(&record));
    }
    secrets.sort_by_key(|s| s.secret);
    Ok(CoreAnswer {
        output: output(&SecretList { secrets }),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_secret::broker::Destination;
    use core_secret::{LendState, SecretValue, ValueState};

    fn binding() -> Binding {
        Binding { account: id("account"), destination: Destination { host: "api.example.com".into(), subdomains: false }, purpose: Name::new("secret.test_purpose") }
    }

    fn kept(bed: &mut Bed, ks: &mut Keystore, paid: bool) -> SecretId {
        let cx = bed.cx(person("ann"), "put");
        let pending = core_secret::custody::deposit(ks, SecretValue::new(b"fixture-value-0001".to_vec()), None).expect("the deposit");
        let a = PutDepositedArgs { bindings: vec![binding()], placement: Placement::BearerHeader, paid, pending };
        let answer = put_deposited(ks, &cx, &bed.store.snapshot(), &frame(&a), &bed.facts()).expect("the put");
        let done: PutDone = postcard::from_bytes(&answer.output).unwrap();
        assert!(done.handle.starts_with("[secret:"));
        bed.apply(answer.batch);
        done.secret
    }

    fn request() -> OutsideRequest {
        OutsideRequest { host: "api.example.com".into(), method: "POST".into(), path: "/v1/thing".into() }
    }

    #[test]
    fn the_put_body_says_it_needs_the_keystore() {
        let bed = Bed::with_owner("ann");
        let a = PutArgs { bindings: vec![], placement: Placement::BearerHeader, paid: false, value: b"x".to_vec() };
        assert_eq!(word(bed.run(&verb("secret.put"), person("ann"), "put", &a)), words::BODY_NEEDS_HANDLE);
    }

    #[test]
    fn a_use_is_admitted_only_on_the_values_binding_and_a_paid_one_names_its_hold() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        let s = kept(&mut bed, &mut ks, false);
        let a = bed.run(&verb("secret.use"), person("ann"), "use", &UseArgs { secret: s, binding: binding(), request: request() }).expect("the use");
        assert!(a.batch.is_empty());
        let mut other = binding();
        other.account = id("another account");
        let r = bed.run(&verb("secret.use"), person("ann"), "use2", &UseArgs { secret: s, binding: other, request: request() });
        assert_eq!(word(r), core_secret::words::BINDING_NOT_ON_RECORD);

        let p = kept(&mut bed, &mut ks, true);
        assert_eq!(word(bed.run(&verb("secret.use"), person("ann"), "use3", &UseArgs { secret: p, binding: binding(), request: request() })), core_secret::words::PAID_WITHOUT_HOLD);
        let paid = bed.run(&verb("secret.use_paid"), person("ann"), "use4", &UseArgs { secret: p, binding: binding(), request: request() }).expect("a paid use with its hold");
        let r: CustodyReceipt = postcard::from_bytes(&paid.output).unwrap();
        let CustodyReceipt::Used { hold, .. } = r else { panic!("a use's receipt") };
        assert_eq!(hold, Some(core_line::HeldFor::Act(id("use4")).hold_id().0));
    }

    #[test]
    fn a_lend_writes_its_rows_before_any_byte_and_the_proof_of_the_commit_hands_them_over() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        bed.handle.take_witness_key(ks.commit_witness_key(id("store")).expect("the witness key"));
        let s = kept(&mut bed, &mut ks, false);
        let cx = bed.cx(person("ann"), "lend");
        let args = LendArgs { secret: s, holder: id("sandbox holder"), target: LendTarget::Sandbox(id("sandbox")), until: core_rows::scope::Moment(10_000), basis: Some(LendBasis::OwnerYes(id("ann's yes"))) };
        let snapshot = bed.store.snapshot();
        let (answer, pending) = lend_outside_body(&cx, &snapshot, &frame(&args), &bed.facts()).expect("the lend");
        let made: LendMade = postcard::from_bytes(&answer.output).unwrap();
        // The Gate's commit, with the proof (G5 uses `apply_proved` for this act).
        let stamp = core_rows::store::Stamp { who: id("ann"), when: core_rows::scope::Moment(200), basis: id("lend"), machine: bed.machine };
        let proof = bed.handle.apply_proved(core_rows::store::Change::from_batch(answer.batch, &stamp)).expect("the commit");
        assert!(core_secret::CommitProof::holds_body(&proof, &made.body_digest));
        let (record, _) = read_record(&bed.store.snapshot(), s).unwrap();
        assert!(record.open_lends.contains(&made.lend));
        let lend: LendRecord = bed.store.snapshot().get(&lend_key(made.lend)).unwrap().read().unwrap();
        let mut sandbox = proofs_harness::recording::Taken::default();
        core_secret::custody::hand_over_to(&mut sandbox, &ks, &record, &lend, pending, &proof).expect("bytes only after the commit");
        assert_eq!(sandbox.bytes(), [b"fixture-value-0001".to_vec()]);
    }

    #[test]
    fn a_take_back_ends_every_open_lend_and_owes_its_clean_up() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        let s = kept(&mut bed, &mut ks, false);
        let args = LendArgs { secret: s, holder: id("h"), target: LendTarget::Sandbox(id("sb")), until: core_rows::scope::Moment(10_000), basis: Some(LendBasis::OwnerYes(id("yes"))) };
        let l = bed.run(&verb("secret.lend"), person("ann"), "lend", &args).unwrap();
        let made: LendMade = postcard::from_bytes(&l.output).unwrap();
        bed.apply(l.batch);
        let t = bed.run(&verb("secret.take_back"), person("ann"), "tb", &SecretArgs { secret: s }).expect("the take back");
        assert!(t.batch.wants.iter().any(|w| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == WORK_LEND_CLEANUP)));
        bed.apply(t.batch);
        let snapshot = bed.store.snapshot();
        let (record, _) = read_record(&snapshot, s).unwrap();
        assert_eq!(record.state, ValueState::TakenBack);
        let lend: LendRecord = snapshot.get(&lend_key(made.lend)).unwrap().read().unwrap();
        assert_eq!(lend.state, LendState::Ended);
    }

    /// Card T27: an erase is two phases. The rows say erased and no key is gone; the keys go only
    /// against the Store's witness of that commit. (The baseline test of the one-call erase, which
    /// retired the keys BEFORE the row said erased, keeps its name with the new condition.)
    #[test]
    fn an_erase_with_the_keystore_retires_the_keys_before_the_row_says_erased() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        bed.handle.take_witness_key(ks.commit_witness_key(id("store")).expect("the witness key"));
        let s = kept(&mut bed, &mut ks, false);
        let (answer, pending) = erase_rows(&bed.store.snapshot(), &frame(&SecretArgs { secret: s })).expect("the erase's rows");
        let (before, _) = read_record(&bed.store.snapshot(), s).unwrap();
        assert!(before.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)), "phase one retires nothing");
        // A proof with no witness finishes nothing: the value's keys stay.
        struct NoWitness;
        impl core_secret::CommitProof for NoWitness {
            fn holds_body(&self, _: &Id) -> bool {
                true
            }
        }
        let (_, refused) = erase_rows(&bed.store.snapshot(), &frame(&SecretArgs { secret: s })).unwrap();
        assert!(finish_erase_witnessed(&mut ks, refused, &NoWitness).is_err());
        assert!(before.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)));
        let stamp = core_rows::store::Stamp { who: id("ann"), when: core_rows::scope::Moment(300), basis: id("erase"), machine: bed.machine };
        let proof = bed.handle.apply_proved(core_rows::store::Change::from_batch(answer.batch, &stamp)).expect("the commit");
        assert_eq!(read_record(&bed.store.snapshot(), s).unwrap().0.state, ValueState::Erased);
        assert!(before.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)), "the row says erased and the keys are still here");
        finish_erase_witnessed(&mut ks, pending, &proof).expect("the witnessed second phase");
        let (record, _) = read_record(&bed.store.snapshot(), s).unwrap();
        assert_eq!(record.state, ValueState::Erased);
        assert!(record.versions.iter().all(|v| v.sealed.is_none() && !ks.holds_wrapping_key(&v.wrap)));
    }

    /// Card T27: a put and a rotation name a deposit by its handle; the body reads the keystore and
    /// the rotation's commit owes the retire of the old key.
    #[test]
    fn a_put_and_a_rotation_take_the_handle_of_a_deposit_and_never_the_bytes() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        let pending = core_secret::custody::deposit(&mut ks, SecretValue::new(b"fixture-value-0001".to_vec()), None).expect("the deposit");
        let a = PutDepositedArgs { bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, pending };
        let input = frame(&a);
        assert!(!input.windows(18).any(|w| w == b"fixture-value-0001"), "the act's input holds no byte of the value");
        let cx = bed.cx(person("ann"), "put");
        let answer = put_deposited(&ks, &cx, &bed.store.snapshot(), &input, &bed.facts()).expect("the put");
        let again = put_deposited(&ks, &cx, &bed.store.snapshot(), &input, &bed.facts()).expect("the same act run again");
        assert_eq!(answer.batch, again.batch, "one deposit, one row");
        let done: PutDone = postcard::from_bytes(&answer.output).unwrap();
        assert_eq!(done.secret, pending.secret_of_put());
        bed.apply(answer.batch);
        // A handle no deposit stands behind is refused by Secret.
        let unknown = PutDepositedArgs { pending: PendingHandle(core_secret::WrapKeyHandle(id("no deposit"))), ..a };
        assert_eq!(word(put_deposited(&ks, &cx, &bed.store.snapshot(), &frame(&unknown), &bed.facts())), core_secret::words::NO_DEPOSIT);

        let next = core_secret::custody::deposit(&mut ks, SecretValue::new(b"fixture-value-0002".to_vec()), Some(done.secret)).expect("the next deposit");
        let cx = bed.cx(person("ann"), "rotate");
        let r = rotate_deposited(&ks, &cx, &bed.store.snapshot(), &frame(&RotateDepositedArgs { secret: done.secret, pending: next }), &bed.facts()).expect("the rotation");
        assert!(r.batch.wants.iter().any(|w| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == core_secret::custody::WORK_RETIRE_KEYS)));
        bed.apply(r.batch);
        let (record, _) = read_record(&bed.store.snapshot(), done.secret).unwrap();
        assert_eq!(record.version(), 2);
    }

    /// Card T27: the basis is the caller's own or none, and only the guards in force let a lend or a reveal with no
    /// basis through. With the guard on (the default) no basis is refused; a caller that names the relaxed guard
    /// itself is refused whatever the guard; under the Owner's relaxed risky Setting a lend and a reveal with no
    /// basis go, and the row and the receipt say that the guard was relaxed.
    #[test]
    fn a_lend_and_a_reveal_with_no_basis_go_only_under_the_relaxed_setting_in_force() {
        use core_secret::settings::{KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS};
        let mut bed = Bed::with_owner("ann");
        let mut core = declaration();
        core.keys = core_secret::settings::setting_keys();
        bed.tables = crate::core_body::part_a::testing::put_together(&core, &[])
            .expect("the declaration with Secret's keys");
        let mut ks = Keystore::in_memory();
        let s = kept(&mut bed, &mut ks, false);
        let lend = |basis| LendArgs { secret: s, holder: id("h"), target: LendTarget::Sandbox(id("sb")), until: Moment(10_000), basis };
        let reveal = |basis| RevealArgs { secret: s, why: "the owner reads it".into(), basis };
        assert_eq!(word(bed.run(&verb("secret.lend"), person("ann"), "l1", &lend(None))), core_secret::words::LEND_WITHOUT_BASIS);
        assert_eq!(word(bed.run(&verb("secret.reveal"), person("ann"), "r1", &reveal(None))), core_secret::words::REVEAL_WITHOUT_BASIS);
        for key in [KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS] {
            let relaxed = core_setting::set(&bed.store.snapshot(), &bed.tables.keys, &key, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(false));
            bed.apply(relaxed.expect("the Owner's relaxing row"));
        }
        assert_eq!(word(bed.run(&verb("secret.lend"), person("ann"), "l2", &lend(Some(LendBasis::GuardRelaxed)))), core_secret::words::LEND_WITHOUT_BASIS);
        assert_eq!(word(bed.run(&verb("secret.reveal"), person("ann"), "r2", &reveal(Some(RevealBasis::GuardRelaxed)))), core_secret::words::REVEAL_WITHOUT_BASIS);
        let lent = bed.run(&verb("secret.lend"), person("ann"), "l3", &lend(None)).expect("no basis, under the relaxed Setting");
        let made: LendMade = postcard::from_bytes(&lent.output).unwrap();
        bed.apply(lent.batch);
        let row = lend_record_of(&bed.store.snapshot().get(&lend_key(made.lend)).unwrap()).unwrap();
        assert_eq!(row.basis, LendBasis::GuardRelaxed);
        let shown = bed.run(&verb("secret.reveal"), person("ann"), "r3", &reveal(None)).expect("no basis, under the relaxed Setting");
        assert!(matches!(postcard::from_bytes(&shown.output).unwrap(), CustodyReceipt::Revealed { basis: RevealBasis::GuardRelaxed, .. }));
    }

    /// TRIAL[join-b05-3]: the two readers take a row in Secret's stored form and in the positional form.
    #[test]
    fn a_custody_row_reads_in_secrets_stored_form_and_in_the_positional_form() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        let s = kept(&mut bed, &mut ks, false);
        let snapshot = bed.store.snapshot();
        let mut row = snapshot.get(&custody_key(s)).unwrap();
        let record = custody_record_of(&row).expect("as written today");
        row.body = core_secret::custody::row_body(&record);
        assert_eq!(custody_record_of(&row), Some(record), "the whole record, by either reader");
        let lend = LendArgs { secret: s, holder: id("h"), target: LendTarget::Sandbox(id("sb")), until: Moment(10_000), basis: Some(LendBasis::OwnerYes(id("yes"))) };
        let lent = bed.run(&verb("secret.lend"), person("ann"), "lend", &lend).unwrap();
        let made: LendMade = postcard::from_bytes(&lent.output).unwrap();
        bed.apply(lent.batch);
        let mut row = bed.store.snapshot().get(&lend_key(made.lend)).unwrap();
        let record = lend_record_of(&row).expect("as written today");
        row.body = core_secret::custody::row_body(&record);
        assert_eq!(lend_record_of(&row), Some(record));
    }

    #[test]
    fn list_returns_records_at_and_under_asked_place_with_counts_and_skips_narrowed_or_corrupt() {
        use core_decls::grant::Holder;
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT};
        use core_grant::{Giver, Grant, GrantId, GrantKind, GrantState, Narrowing, Reach};
        use core_rows::scope::Axis;
        use core_secret::PlacementKind;
        use std::collections::{BTreeMap, BTreeSet};

        let mut bed = Bed::with_owner("ann");
        bed.folded
            .people
            .admit(person("bob"), core_people::PersonKind::Human);
        let mut ks = Keystore::in_memory();

        let world = place();
        let sub_ok = Place {
            facet: Axis::One(id("facet-ok")),
            ..world
        };
        let sub_blocked = Place {
            facet: Axis::One(id("facet-blocked")),
            ..world
        };
        let other_world = Place::whole_world(id("other-world"));

        let put_at = |bed: &mut Bed,
                      ks: &mut Keystore,
                      at: Place,
                      placement: Placement,
                      paid: bool,
                      label: &str| {
            let mut cx = bed.cx(person("ann"), label);
            cx.place = at;
            let pending = core_secret::custody::deposit(
                ks,
                SecretValue::new(format!("secret-bytes-{label}").into_bytes()),
                None,
            )
            .expect("deposit");
            let a = PutDepositedArgs {
                bindings: vec![binding()],
                placement,
                paid,
                pending,
            };
            let ans = put_deposited(ks, &cx, &bed.store.snapshot(), &frame(&a), &bed.facts())
                .expect("put");
            let done: PutDone = postcard::from_bytes(&ans.output).unwrap();
            bed.apply(ans.batch);
            done
        };

        let s_world = put_at(
            &mut bed,
            &mut ks,
            world,
            Placement::Header("x-never-shown-header".into()),
            false,
            "world",
        );
        // Rotate, reveal, and lend s_world so version=2, reveals=1, open_lends=1.
        let next = core_secret::custody::deposit(
            &mut ks,
            SecretValue::new(b"rotated-secret-value-0002".to_vec()),
            Some(s_world.secret),
        )
        .expect("next deposit");
        let rot_cx = bed.cx(person("ann"), "rot");
        let rot = rotate_deposited(
            &ks,
            &rot_cx,
            &bed.store.snapshot(),
            &frame(&RotateDepositedArgs {
                secret: s_world.secret,
                pending: next,
            }),
            &bed.facts(),
        )
        .expect("rotate");
        bed.apply(rot.batch);
        let rev = bed
            .run(
                &verb("secret.reveal"),
                person("ann"),
                "rev",
                &RevealArgs {
                    secret: s_world.secret,
                    why: "check".into(),
                    basis: Some(RevealBasis::OwnerYes(id("yes-rev"))),
                },
            )
            .expect("reveal");
        bed.apply(rev.batch);
        let lent = bed
            .run(
                &verb("secret.lend"),
                person("ann"),
                "lend",
                &LendArgs {
                    secret: s_world.secret,
                    holder: id("holder"),
                    target: LendTarget::Sandbox(id("sb")),
                    until: Moment(10_000),
                    basis: Some(LendBasis::OwnerYes(id("yes-lend"))),
                },
            )
            .expect("lend");
        bed.apply(lent.batch);

        let s_sub_ok = put_at(&mut bed, &mut ks, sub_ok, Placement::BearerHeader, true, "sub-ok");
        let s_sub_blocked = put_at(
            &mut bed,
            &mut ks,
            sub_blocked,
            Placement::ClientSecret {
                issuer: Destination {
                    host: "issuer.example.test".into(),
                    subdomains: false,
                },
            },
            false,
            "sub-blocked",
        );
        let _s_other = put_at(
            &mut bed,
            &mut ks,
            other_world,
            Placement::BearerHeader,
            false,
            "other-world",
        );
        let s_taken_back = put_at(
            &mut bed,
            &mut ks,
            world,
            Placement::BearerHeader,
            false,
            "taken-back",
        );
        let tb = bed
            .run(
                &verb("secret.take_back"),
                person("ann"),
                "tb",
                &SecretArgs {
                    secret: s_taken_back.secret,
                },
            )
            .expect("take_back");
        bed.apply(tb.batch);

        let s_erased = put_at(
            &mut bed,
            &mut ks,
            world,
            Placement::BearerHeader,
            false,
            "erased",
        );
        let (erased_ans, _) = erase_rows(
            &bed.store.snapshot(),
            &frame(&SecretArgs {
                secret: s_erased.secret,
            }),
        )
        .expect("erase_rows");
        bed.apply(erased_ans.batch);
        // Rewrite the erased record in Secret's stored form to verify `list` reads both forms.
        let (erased_rec, _) = read_record(&bed.store.snapshot(), s_erased.secret).unwrap();
        bed.apply(Batch::new().put(Draft::new(
            custody_key(s_erased.secret),
            KIND_CUSTODY_RECORD,
            world,
            core_secret::custody::row_body(&erased_rec),
        )));

        // Plant a corrupt row in TABLE_CUSTODY at world; `list` skips it cleanly.
        bed.apply(Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_CUSTODY, id("corrupt-custody-row")),
            KIND_CUSTODY_RECORD,
            world,
            b"not-a-custody-record".to_vec(),
        )));

        // Give bob a Grant of `secret.list` at `world`, narrowed away at `sub_blocked`.
        let mut bob_powers = BTreeSet::new();
        bob_powers.insert(LIST);
        let mut narrowed_out = BTreeSet::new();
        narrowed_out.insert(LIST);
        let bob_grant = Grant {
            id: GrantId::of(&[b"bob-list-grant"]),
            holder: Holder::person(person("bob")),
            role: None,
            powers: bob_powers,
            reach: Reach::At(world),
            giver: Giver::Root,
            parent: None,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            narrowings: vec![Narrowing {
                at: Reach::At(sub_blocked),
                removes: narrowed_out,
            }],
        };
        bed.apply(Batch::new().put(Draft::of(
            RowKey::by_id(TABLE_GRANT, bob_grant.id.0),
            KIND_GRANT,
            world,
            &GrantRow::vault(bob_grant, GrantState::Standing),
        )));
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot())
            .0
            .into();

        let run_list = |who: &str, at: Place| {
            let mut cx = bed.cx(person(who), "list");
            cx.place = at;
            let ans = (verb("secret.list").run)(&cx, &bed.store.snapshot(), &frame(&()), &bed.facts())
                .expect("secret.list");
            assert!(ans.batch.is_empty(), "secret.list writes nothing");
            assert!(ans.acts.is_empty(), "secret.list emits no acts");
            postcard::from_bytes::<SecretList>(&ans.output).expect("decode SecretList")
        };

        // Owner at world sees world + sub_ok + sub_blocked + taken_back + erased (not other_world).
        let owner_world = run_list("ann", world);
        let owner_ids: BTreeSet<SecretId> = owner_world.secrets.iter().map(|s| s.secret).collect();
        let expected_owner: BTreeSet<SecretId> = [
            s_world.secret,
            s_sub_ok.secret,
            s_sub_blocked.secret,
            s_taken_back.secret,
            s_erased.secret,
        ]
        .into_iter()
        .collect();
        assert_eq!(owner_ids, expected_owner);

        let w = owner_world
            .secrets
            .iter()
            .find(|s| s.secret == s_world.secret)
            .unwrap();
        assert_eq!(w.handle, s_world.handle);
        assert_eq!(w.state, ValueState::Kept);
        assert_eq!(w.placement, PlacementKind::Header);
        assert_eq!(w.version, 2);
        assert_eq!(w.open_lends, 1);
        assert_eq!(w.reveals, 1);

        let tb_item = owner_world
            .secrets
            .iter()
            .find(|s| s.secret == s_taken_back.secret)
            .unwrap();
        assert_eq!(tb_item.state, ValueState::TakenBack);

        let er_item = owner_world
            .secrets
            .iter()
            .find(|s| s.secret == s_erased.secret)
            .unwrap();
        assert_eq!(er_item.state, ValueState::Erased);

        // Owner at sub_ok sees only s_sub_ok.
        let owner_sub = run_list("ann", sub_ok);
        assert_eq!(owner_sub.secrets.len(), 1);
        assert_eq!(owner_sub.secrets[0].secret, s_sub_ok.secret);
        assert_eq!(owner_sub.secrets[0].paid, true);

        // Bob at world sees world + sub_ok + taken_back + erased, but NOT sub_blocked (narrowed).
        let bob_world = run_list("bob", world);
        let bob_ids: BTreeSet<SecretId> = bob_world.secrets.iter().map(|s| s.secret).collect();
        assert!(!bob_ids.contains(&s_sub_blocked.secret));
        let expected_bob: BTreeSet<SecretId> = [
            s_world.secret,
            s_sub_ok.secret,
            s_taken_back.secret,
            s_erased.secret,
        ]
        .into_iter()
        .collect();
        assert_eq!(bob_ids, expected_bob);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    // A caller writes the put and the rotation WITH the bytes: the Gate's door deposits them and frames
    // `PutDepositedArgs` / `RotateDepositedArgs` for the body (card T27).
    w.form::<PutArgs>(Name::new("secret.put_args"));
    w.form::<PutDone>(Name::new("secret.put_done"));
    w.form::<UseArgs>(Name::new("secret.use_args"));
    w.form::<CustodyReceipt>(Name::new("secret.custody_receipt"));
    w.form::<LendArgs>(Name::new("secret.lend_args"));
    w.form::<LendMade>(Name::new("secret.lend_made"));
    w.form::<RevealArgs>(Name::new("secret.reveal_args"));
    w.form::<RotateArgs>(Name::new("secret.rotate_args"));
    w.form::<SecretArgs>(Name::new("secret.secret_args"));
    w.form::<()>(Name::new("secret.nothing"));
    w.form::<SecretList>(Name::new("secret.listed"));
}
