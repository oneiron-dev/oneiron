//! Custody orders side effects around the commit (T27). A put or rotation
//! deposits the value first. Its act carries only the handle. Erasure prepares
//! rows with [`erase_rows`] and retires keys with [`finish_erase_witnessed`]
//! only after the Store witnesses the commit.
//!
//! For a lend or reveal (SE-7, SE-1), the Gate keeps the single-use ticket
//! from the outside body and commits its batch with the receipt through
//! `WriteHandle::apply_proved`. The commit proof binds each written body's
//! digest. Only then can `hand_over_to` or `hand_reveal_to` deliver bytes to
//! the destination port. No bytes enter a row, log or receipt. On failure
//! the ticket is dropped and an unused open lend expires at its cutoff.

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

    fn lend_args(secret: SecretId) -> LendArgs {
        LendArgs {
            secret,
            holder: id("h"),
            target: LendTarget::Sandbox(id("sb")),
            until: Moment(10_000),
            basis: Some(LendBasis::OwnerYes(id("yes"))),
        }
    }

    fn rotate(bed: &mut Bed, ks: &mut Keystore, secret: SecretId) {
        let bytes = SecretValue::new(b"fixture-value-0002".to_vec());
        let pending = core_secret::custody::deposit(ks, bytes, Some(secret)).unwrap();
        let cx = bed.cx(person("ann"), "rotate");
        let args = frame(&RotateDepositedArgs { secret, pending });
        let r = rotate_deposited(ks, &cx, &bed.store.snapshot(), &args, &bed.facts()).unwrap();
        assert!(r.batch.wants.iter().any(|w| matches!(w,
            core_rows::store::Want::Owe { work, .. } if *work == core_secret::custody::WORK_RETIRE_KEYS
        )));
        bed.apply(r.batch);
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
        let args = lend_args(s);
        let l = bed
            .run(&verb("secret.lend"), person("ann"), "lend", &args)
            .unwrap();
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

    // Despite the historical guard name, retirement requires proof of the erase commit.
    #[test]
    fn an_erase_with_the_keystore_retires_the_keys_before_the_row_says_erased() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        bed.handle.take_witness_key(ks.commit_witness_key(id("store")).expect("the witness key"));
        let s = kept(&mut bed, &mut ks, false);
        let (answer, pending) = erase_rows(&bed.store.snapshot(), &frame(&SecretArgs { secret: s })).expect("the erase's rows");
        let (before, _) = read_record(&bed.store.snapshot(), s).unwrap();
        assert!(before.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)), "phase one retires nothing");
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
        let unknown = PutDepositedArgs { pending: PendingHandle(core_secret::WrapKeyHandle(id("no deposit"))), ..a };
        assert_eq!(word(put_deposited(&ks, &cx, &bed.store.snapshot(), &frame(&unknown), &bed.facts())), core_secret::words::NO_DEPOSIT);

        rotate(&mut bed, &mut ks, done.secret);
        let (record, _) = read_record(&bed.store.snapshot(), done.secret).unwrap();
        assert_eq!(record.version(), 2);
    }

    // A relaxed guard allows omission of the basis. Callers still cannot invent one.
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
        assert_eq!(
            custody_record_of(&row),
            Some(record),
            "the whole record, by either reader"
        );
        let lend = lend_args(s);
        let lent = bed
            .run(&verb("secret.lend"), person("ann"), "lend", &lend)
            .unwrap();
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
        use std::collections::BTreeMap;

        let mut bed = Bed::with_owner("ann");
        let [owner, bob] = ["ann", "bob"].map(person);
        bed.folded.people.admit(bob, core_people::PersonKind::Human);
        let mut ks = Keystore::in_memory();
        let facet = |name| Place {
            facet: Axis::One(id(name)),
            ..place()
        };
        let [here, blocked] = ["in", "out"].map(facet);
        let mut keep = |label, at, placement, paid| {
            let mut cx = bed.cx(owner, label);
            cx.place = at;
            let bytes = SecretValue::new(format!("secret-bytes-{label}").into_bytes());
            let pending = core_secret::custody::deposit(&mut ks, bytes, None).unwrap();
            let args = PutDepositedArgs {
                bindings: vec![binding()],
                placement,
                paid,
                pending,
            };
            let ans = put_deposited(&ks, &cx, &bed.store.snapshot(), &frame(&args), &bed.facts())
                .unwrap();
            bed.apply(ans.batch);
            postcard::from_bytes::<PutDone>(&ans.output).unwrap()
        };
        let main = keep(
            "world",
            place(),
            Placement::Header("x-never-shown-header".into()),
            false,
        );
        let child = keep("child", here, Placement::BearerHeader, true).secret;
        let issuer = Destination {
            host: "issuer.example.test".into(),
            subdomains: false,
        };
        let hidden = keep(
            "blocked",
            blocked,
            Placement::ClientSecret { issuer },
            false,
        )
        .secret;
        let away = Place::whole_world(id("other-world"));
        keep("away", away, Placement::BearerHeader, false);
        let taken = keep("taken", place(), Placement::BearerHeader, false).secret;
        let erased = keep("erased", place(), Placement::BearerHeader, false).secret;

        let secret = main.secret;
        rotate(&mut bed, &mut ks, secret);
        let reveal = RevealArgs {
            secret,
            why: "check".into(),
            basis: Some(RevealBasis::OwnerYes(id("yes"))),
        };
        let shown = bed
            .run(&verb("secret.reveal"), owner, "show", &reveal)
            .unwrap();
        bed.apply(shown.batch);
        let loan = bed
            .run(&verb("secret.lend"), owner, "lend", &lend_args(secret))
            .unwrap();
        bed.apply(loan.batch);
        let close = bed
            .run(
                &verb("secret.take_back"),
                owner,
                "tb",
                &SecretArgs { secret: taken },
            )
            .unwrap();
        bed.apply(close.batch);
        let (rows, _) = erase_rows(
            &bed.store.snapshot(),
            &frame(&SecretArgs { secret: erased }),
        )
        .unwrap();
        bed.apply(rows.batch);

        let (record, _) = read_record(&bed.store.snapshot(), erased).unwrap();
        let legacy = Draft::new(
            custody_key(erased),
            KIND_CUSTODY_RECORD,
            place(),
            core_secret::custody::row_body(&record),
        );
        let corrupt = Draft::new(
            RowKey::by_id(TABLE_CUSTODY, id("corrupt")),
            KIND_CUSTODY_RECORD,
            place(),
            b"not a record".to_vec(),
        );
        let mut grant = Grant::new(
            GrantId::of(&[b"bob-list"]),
            Holder::person(bob),
            None,
            [LIST].into(),
            Reach::At(place()),
            Giver::Root,
            None,
            GrantKind::Ordinary,
        );
        grant.narrowings.push(Narrowing {
            at: Reach::At(blocked),
            removes: [LIST].into(),
        });
        let grant = Draft::of(
            RowKey::by_id(TABLE_GRANT, grant.id.0),
            KIND_GRANT,
            place(),
            &GrantRow::vault(grant, GrantState::Standing),
        );
        bed.apply_grants(Batch::new().put(legacy).put(corrupt).put(grant));

        let read = |who, target, at| {
            let mut cx = bed.cx(who, "list");
            cx.place = at;
            cx.for_whom = Holder::person(target);
            let ans =
                (verb("secret.list").run)(&cx, &bed.store.snapshot(), &frame(&()), &bed.facts())
                    .unwrap();
            assert!(ans.batch.is_empty() && ans.acts.is_empty());
            for private in [
                "secret-bytes-",
                "x-never-shown-header",
                "issuer.example.test",
            ] {
                assert!(
                    !ans.output
                        .windows(private.len())
                        .any(|w| w == private.as_bytes())
                );
            }
            let SecretList { secrets } = postcard::from_bytes(&ans.output).unwrap();
            assert!(secrets.windows(2).all(|w| w[0].secret < w[1].secret));
            secrets
                .into_iter()
                .map(|s| (s.secret, s))
                .collect::<BTreeMap<_, _>>()
        };
        let mut all = read(owner, owner, place());
        assert_eq!(all.len(), 5);
        let listed = &all[&secret];
        assert_eq!(listed.handle, main.handle);
        assert_eq!(listed.state, ValueState::Kept);
        assert_eq!(listed.placement, PlacementKind::Header);
        assert_eq!(
            (listed.version, listed.open_lends, listed.reveals),
            (2, 1, 1)
        );
        assert_eq!(all[&taken].state, ValueState::TakenBack);
        assert_eq!(all[&erased].state, ValueState::Erased);
        assert!(all[&child].paid);
        assert_eq!(
            read(owner, owner, here),
            BTreeMap::from([(child, all[&child].clone())])
        );
        assert!(all.remove(&hidden).is_some());
        for (who, target) in [(bob, bob), (owner, bob), (bob, owner)] {
            assert_eq!(read(who, target, place()), all);
        }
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
