//! The rows of an effect that leaves the Store: the intent (table `gate.intent`), its key, its
//! state in `GATE_LIFE`'s words, its outcome; the frame of an outside request a body hands in,
//! and the frame a port is handed at the send; the record that a read outside left (table
//! `gate.read_left`).

use super::words;
use crate::kinds::{KIND_INTENT, KIND_READ_LEFT, TABLE_INTENT, TABLE_READ_LEFT, WORK_INTENT_OPEN};
use crate::types::CallId;
use core_checkin::AskId;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_line::HoldId;
use core_base::register::{Name, Refusal};
use core_run::WorkId;
use core_scope::audience::Shown;
use core_scope::route::Route;
use core_rows::scope::{Moment, Place};
use core_secret::custody::CustodyReceipt;
use core_rows::store::{Draft, Marker, RowKey, View};
use core_store::Snapshot;
use serde::{Deserialize, Serialize};

/// The id of one intent (the act's id and the request's number).
pub const PURPOSE_INTENT: Purpose = Purpose::new("gate.intent");
/// The id a request after the first of one act is sent under.
pub const PURPOSE_SENT_UNDER: Purpose = Purpose::new("gate.sent_under");
/// The digest of an intent's frozen request: the exact effect an ask about it is for (CK-4).
pub const PURPOSE_INTENT_REQUEST: Purpose = Purpose::new("gate.intent_request");
/// The effect an ask about one unknown send is for: the request and the number of sends made.
pub const PURPOSE_ASKED_EFFECT: Purpose = Purpose::new("gate.asked_effect");
/// The id a read outside is sent under: made from the act's id and the read's number, apart from every effect's.
pub const PURPOSE_READ_SENT_UNDER: Purpose = Purpose::new("gate.read_sent_under");
/// The worker of this machine that holds the tries of sends.
pub const PURPOSE_SENDER: Purpose = Purpose::new("gate.sender");

/// The kind of Run work that one intent is: its tries are its sends.
pub const KIND_SEND_WORK: Name = Name::new("gate.send");


/// Slot identity excludes the digest: different bytes for the same logical step
/// are a reconciliation error, not permission to pay again.
pub const PURPOSE_OBLIGATION: Purpose = Purpose::new("gate.effect.obligation");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObligationKey {
    pub id: Id,
    pub digest: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSender {
    /// None denotes Home, never "whichever machine is asking".
    pub machine: Option<Id>,
    pub epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub obligation: ObligationKey,
    pub account: Id,
    pub sender: AccountSender,
}

impl Reservation {
    pub(super) fn for_request(
        view: &dyn View,
        header: &crate::types::ActHeader,
        row: &IntentRow,
    ) -> Result<Self, Refusal> {
        use crate::types::Origin;
        let id = match &row.bound {
            Some(b) => fingerprint(b"bound", &(&b.row, b.revision, b.account)),
            None => {
                let step = match &header.origin {
                    Origin::HeldResume(held) => {
                        let task = row.answer_bound.and_then(|binding| {
                            let (ask, _) = core_checkin::read_ask(view, binding.ask).ok()?;
                            ask.slot.map(|slot| (ask.run, slot))
                        });
                        match task {
                            Some(task) => fingerprint(b"task", &(task, &row.verb)),
                            None => fingerprint(b"held", &held.0),
                        }
                    }
                    Origin::Work { work, .. } | Origin::Job { work, .. } => {
                        fingerprint(b"work", &(work, &row.verb))
                    }
                    Origin::Nested {
                        carried: Some(carried),
                        ordinal,
                        ..
                    } => fingerprint(
                        b"carried",
                        &(carried.work, carried.step, ordinal, &row.verb),
                    ),
                    Origin::Nested { outer, ordinal, .. } => {
                        fingerprint(b"nested", &(outer, ordinal, &row.verb))
                    }
                    // A standalone host act has no parent run. Its call names the run.
                    _ => fingerprint(b"act", &header.call),
                };
                fingerprint(b"step", &(step, row.key.number))
            }
        };
        let account = account_of(row);
        Ok(Self {
            obligation: ObligationKey {
                id,
                digest: contract_digest(row),
            },
            account,
            sender: super::account_sender(view, account)?,
        })
    }
}

pub(super) fn account_of(row: &IntentRow) -> Id {
    row.bound
        .as_ref()
        .map(|bound| bound.account)
        .or_else(|| {
            request_frame(&row.request)?
                .login
                .map(|login| login.account)
        })
        .unwrap_or(row.for_whom.id)
}

fn fingerprint(domain: &[u8], value: &impl Serialize) -> Id {
    let bytes = postcard::to_allocvec(value).expect("an obligation consists of plain data");
    Id::of(PURPOSE_OBLIGATION, &[domain, &bytes])
}

fn contract_digest(row: &IntentRow) -> Id {
    fingerprint(
        b"contract",
        &(
            &row.verb,
            &row.port,
            &row.operation,
            row.look_up,
            row.never_sent_again,
            &row.bound,
            row.request_digest,
        ),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ExpectedRequest {
    key: IntentKey,
    request_digest: Id,
    idempotent: Option<bool>,
    reservation: Reservation,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Manifest {
    pub call: CallId,
    hold: Option<HoldId>,
    paid_charge: Option<u64>,
    expected_count: u16,
    // prepare_named joins the issuer's reservation to this same commit after
    // journal. Its only possible hold is the act's, and only for a paid attempt.
    named_hold: Option<HoldId>,
    requests: Vec<ExpectedRequest>,
}

#[derive(Serialize, Deserialize)]
struct Slot {
    call: CallId,
    digest: Id,
    seal: Id,
}

pub(super) fn slot_key(id: Id) -> RowKey {
    RowKey::by_id(crate::kinds::OBLIGATION, id)
}

fn manifest_key(call: CallId) -> RowKey {
    RowKey::by_id(crate::kinds::MANIFEST, call.0)
}

fn mismatch() -> Refusal {
    Refusal::new(
        words::MANIFEST_MISMATCH,
        "the requests differ from the sealed manifest",
    )
}

/// Reserve every slot and the ordered manifest in the intent commit. A proposal
/// records only identities and digests: no content, work, or open marker.
pub(super) fn reserve(
    view: &dyn View,
    act: &[IntentRow],
    mut batch: core_rows::store::Batch,
) -> Result<core_rows::store::Batch, Refusal> {
    use crate::kinds::{MANIFEST, OBLIGATION, PROPOSAL};
    use core_rows::store::{Batch, Expected};
    let first = act.first().ok_or_else(mismatch)?;
    let call = first.key.call;
    let mut slots = std::collections::BTreeSet::new();
    let mut requests = Vec::with_capacity(act.len());
    let mut accounts = std::collections::BTreeMap::new();
    let mut duplicate = false;
    for row in act {
        let reservation = row.reservation.ok_or_else(mismatch)?;
        let obligation = reservation.obligation;
        let conflict = || {
            Refusal::new(
                words::OBLIGATION_CONFLICT,
                "the obligation already reserves a different request; reconcile before sending",
            )
        };
        if !slots.insert(obligation.id) {
            return Err(conflict());
        }
        if let Some(prior) = view.get(&slot_key(obligation.id)) {
            let slot = prior.read::<Slot>().ok_or_else(conflict)?;
            if slot.digest != obligation.digest {
                return Err(conflict());
            }
            duplicate |= slot.call != call;
        }
        accounts.insert(reservation.account, reservation.sender);
        requests.push(ExpectedRequest {
            key: row.key,
            request_digest: row.request_digest,
            idempotent: row.idempotent_outside,
            reservation,
        });
    }
    let manifest = Manifest {
        call,
        hold: first.hold,
        paid_charge: first.paid_charge,
        expected_count: u16::try_from(act.len()).map_err(|_| mismatch())?,
        named_hold: (first.hold.is_none()
            && super::broker::named::is_named_or_duplex(&first.request))
        .then(|| core_line::HeldFor::Act(call.0).hold_id()),
        requests,
    };
    let local = super::local_sender(view);
    if accounts.values().any(|s| !local.accepts(*s)) {
        let key = RowKey::by_id(PROPOSAL, call.0);
        let draft = Draft::of(key.clone(), PROPOSAL, first.place, &manifest);
        let mut proposal = Batch::new().expect(key, Expected::Absent).put(draft);
        if let Some(hold) = first.hold {
            proposal = proposal.and(give_back_proposal_hold(
                view,
                &local,
                &call,
                &hold,
                manifest.paid_charge,
            ));
        }
        return Ok(proposal);
    }
    if duplicate {
        // The call's refusal path returns its own unneeded pre-hold, never the
        // reservation of the call that won. Do not bind a second Check-in.
        return Err(Refusal::new(
            words::OBLIGATION_CONFLICT,
            "already reserved by another act",
        ));
    }
    // A replay of this transport is not a new reservation. Never write its
    // slots or seal again. Pin the observed winner so a concurrent deletion
    // cannot turn the journal's absent check into permission to restart it.
    if let Some(sealed) = view.get(&manifest_key(call)) {
        let previous = verified_act(view, &call)?;
        for row in act {
            let Some(prior) = previous.get(usize::from(row.key.number)) else {
                return Err(mismatch());
            };
            if prior.reservation != row.reservation {
                return Err(mismatch());
            }
            let key = row.key.row_key();
            let winner = view.get(&key).ok_or_else(incomplete)?;
            batch = batch.expect(key, Expected::Version(winner.version()));
        }
        return Ok(batch.expect(manifest_key(call), Expected::Version(sealed.version())));
    }
    batch = super::reserve_senders(view, accounts, batch)?;
    let seal = fingerprint(b"manifest", &manifest);
    for expected in &manifest.requests {
        let ObligationKey { id, digest } = expected.reservation.obligation;
        let key = slot_key(id);
        let draft = Draft::of(
            key.clone(),
            OBLIGATION,
            first.place,
            &Slot { call, digest, seal },
        );
        batch = batch.expect(key, Expected::Absent).put(draft);
    }
    let key = manifest_key(call);
    Ok(batch.expect(key.clone(), Expected::Absent).put(Draft::of(
        key,
        MANIFEST,
        first.place,
        &manifest,
    )))
}

/// Settles or returns the pre-reserved Line hold of an act whose outbound send became a `PROPOSAL`:
/// - Never touches a metered hold (`meter::metered_hold`), keeping Line and `Meter` synchronized.
/// - Never touches a hold that is not currently `HoldState::Held`.
/// - If the act already made a paid read outside (`may_have_paid`), settles at `paid_charge`
///   instead of refunding already-spent funds (LN-5 / WEB-N2).
/// - Otherwise (unmetered, zero paid reads, `Held`), gives the hold back as `RefusedBeforeSent`.
pub(crate) fn settle_proposal_hold(
    view: &dyn View,
    here: &core_line::ThisMachine<'_>,
    call: &CallId,
    hold: &HoldId,
    paid_charge: Option<u64>,
) -> core_rows::store::Batch {
    if crate::meter::metered_hold(view, hold) {
        return core_rows::store::Batch::new();
    }
    if core_line::read_hold(view, hold).is_none_or(|h| h.state != core_line::HoldState::Held) {
        return core_rows::store::Batch::new();
    }
    if super::may_have_paid(view, call) {
        return core_line::settle(view, here, hold, paid_charge).unwrap_or_default();
    }
    core_line::give_back(
        view,
        here,
        hold,
        core_line::NotHappened::RefusedBeforeSent,
    )
    .unwrap_or_default()
}

fn give_back_proposal_hold(
    view: &dyn View,
    local: &super::LocalSender,
    call: &CallId,
    hold: &HoldId,
    paid_charge: Option<u64>,
) -> core_rows::store::Batch {
    if crate::meter::metered_hold(view, hold) {
        return core_rows::store::Batch::new();
    }
    let machine_rows = view.scan(&core_machine::rows::TABLE_MACHINE, &[]);
    let Some(me) = local.machine.or_else(|| {
        if machine_rows.is_empty() && local.home {
            let hold_row = core_line::read_hold_row(view, hold)?;
            let count = core_line::read_count(view, &hold_row.line, hold_row.generation)?;
            Some(count.issuer.0)
        } else {
            None
        }
    }) else {
        return core_rows::store::Batch::new();
    };
    let machines = if machine_rows.is_empty() {
        core_machine::MachinePart::one_machine(me)
    } else {
        let mut part = core_machine::MachinePart::default();
        for (_, row) in &machine_rows {
            if let Ok(m) = core_machine::rows::MachineRow::from_row(row) {
                part.admit(m.record);
            }
        }
        part
    };
    let here = core_line::ThisMachine {
        machine: core_machine::MachineId(me),
        machines: &machines,
    };
    settle_proposal_hold(view, &here, call, hold, paid_charge)
}

fn incomplete() -> Refusal {
    Refusal::new(
        words::MANIFEST_INCOMPLETE,
        "not all of the sealed requests have arrived",
    )
}

impl Manifest {
    fn load(view: &dyn View, call: CallId) -> Result<Self, Refusal> {
        let stored = view.get(&manifest_key(call)).ok_or_else(incomplete)?;
        let manifest = stored.read::<Self>().ok_or_else(mismatch)?;
        if manifest.call != call || manifest.requests.len() != usize::from(manifest.expected_count)
        {
            return Err(mismatch());
        }
        Ok(manifest)
    }

    fn hold(&self, view: &dyn View) -> Result<Option<HoldId>, Refusal> {
        if let Some(held) = self.named_hold {
            let attempt = super::step::named::Attempt::get(view, self.call.0)?;
            Ok((attempt.amount > 0).then_some(held))
        } else {
            Ok(self.hold)
        }
    }

    fn verify(
        &self,
        view: &dyn View,
        seal: Id,
        hold: Option<HoldId>,
        row: &IntentRow,
    ) -> Result<(), Refusal> {
        let expected = self
            .requests
            .get(usize::from(row.key.number))
            .ok_or_else(mismatch)?;
        let obligation = expected.reservation.obligation;
        let freed_unsent = row.state == IntentState::Closed
            && row.tries == 0
            && matches!(
                &row.outcome,
                Some(IntentOutcome::Failed {
                    before_send: true,
                    word,
                    ..
                }) if *word == words::SENDER_EPOCH_STALE
                    || *word == words::NOT_THE_ACCOUNT_SENDER
                    || *word == words::SEND_NOT_THERE
            );
        let slot_ok = if freed_unsent {
            true
        } else {
            let slot = view
                .get(&slot_key(obligation.id))
                .ok_or_else(incomplete)?
                .read::<Slot>()
                .ok_or_else(mismatch)?;
            slot.seal == seal && slot.call == self.call && slot.digest == obligation.digest
        };
        if !slot_ok
            || obligation.digest != contract_digest(row)
            || row.reservation != Some(expected.reservation)
            || expected.idempotent.is_some() && expected.idempotent != row.idempotent_outside
            || row.key != expected.key
            || row.key.call != self.call
            || row.work != row.key.work()
            || row.request_digest != expected.request_digest
            || !row.request.is_empty()
                && request_digest(&row.port, &row.request) != row.request_digest
            || row.hold != hold
            || row.paid_charge != self.paid_charge
        {
            return Err(mismatch());
        }
        Ok(())
    }
}

/// The winning slot must still bind this very transport id and account.
/// No scan of siblings is needed to dispatch one request.
pub(super) fn check_dispatch(view: &dyn View, row: &IntentRow) -> Result<(), Refusal> {
    let manifest = Manifest::load(view, row.key.call)?;
    let seal = fingerprint(b"manifest", &manifest);
    manifest.verify(view, seal, manifest.hold(view)?, row)
}

/// The same join at the issuer and the executor. A prefix is never evidence of
/// completeness. Check physical storage order as well as the embedded keys.
pub(super) fn verified_act(view: &dyn View, call: &CallId) -> Result<Vec<IntentRow>, Refusal> {
    let manifest = Manifest::load(view, *call)?;
    let act = view.scan(&TABLE_INTENT, &call.0.to_stored());
    if act.len() != manifest.requests.len() || act.is_empty() {
        return Err(incomplete());
    }
    let seal = fingerprint(b"manifest", &manifest);
    let hold = manifest.hold(view)?;
    let mut rows = Vec::with_capacity(act.len());
    for (bytes, stored) in act {
        let row = stored.read_in_form::<IntentRow>().map_err(|_| mismatch())?;
        if row.key.bytes() != bytes || usize::from(row.key.number) != rows.len() {
            return Err(mismatch());
        }
        manifest.verify(view, seal, hold, &row)?;
        rows.push(row);
    }
    Ok(rows)
}

pub(crate) fn reservation_call(row: &core_rows::store::Row) -> Option<CallId> {
    if row.kind == crate::kinds::MANIFEST {
        row.read::<Manifest>().map(|m| m.call)
    } else {
        row.read::<Slot>().map(|s| s.call)
    }
}

/// The key of one intent: the act it belongs to and the number of the request in that act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IntentKey {
    pub call: CallId,
    pub number: u16,
}

/// Only released events cross from the broker's job to the live reader. The
/// broker retains its login placement and strip state until the last drain.
#[derive(Default, Clone)]
pub(crate) struct Released(pub std::sync::Arc<std::sync::Mutex<Vec<crate::host::named::Event>>>);

impl crate::host::named::Job for Released {
    fn drain(&mut self) -> Vec<crate::host::named::Event> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

pub(crate) struct Pending {
    pub started: super::broker::named::Started,
    pub released: Released,
    pub stream: crate::live::Stream,
}

impl IntentKey {
    /// The stored key: the act's stored id (33 bytes), then the number (2 bytes, big-endian), so
    /// that the intents of one act are one prefix, in order.
    pub fn bytes(&self) -> Vec<u8> {
        let mut key = self.call.0.to_stored().to_vec();
        key.extend_from_slice(&self.number.to_be_bytes());
        key
    }
    pub fn from_bytes(bytes: &[u8]) -> Option<IntentKey> {
        if bytes.len() != 35 {
            return None;
        }
        let call = CallId(Id::from_stored(&bytes[..33])?);
        Some(IntentKey { call, number: u16::from_be_bytes([bytes[33], bytes[34]]) })
    }
    pub fn row_key(&self) -> RowKey {
        RowKey::new(TABLE_INTENT, self.bytes())
    }
    /// The intent's own id: the held act of an ask about it.
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_INTENT, &[&self.call.0.to_stored(), &self.number.to_be_bytes()])
    }
    /// MW-1, an awaited send: the held id its act is kept waiting on in `gate.waiting` until the far side's answer is
    /// recorded, and the id the body is handed (`PortAnswer::Held`). Apart from the act's own held id and from the
    /// intent's id that an ask about an unknown send names.
    pub fn awaited(&self) -> crate::types::HeldId {
        crate::types::HeldId::of(&[b"an awaited send", &self.id().to_stored()])
    }
    /// The id the far side is sent and asked under. The first request of an act goes under the
    /// act's id itself (GA-5: "a send is first looked up by the act's id"); a later request of the
    /// same act under an id made from the act's id and its number, so that a look-up can tell the
    /// two apart, and a send again of request n goes under the same id as its first send.
    // TRIAL[gate-g7-5]: `OutsidePort` carries one id; two requests of one act under the act's id alone could not be told apart by a look-up, so request n > 0 goes under an id made from the act's id and n.
    pub fn sent_under(&self) -> Id {
        if self.number == 0 {
            self.call.0
        } else {
            Id::of(PURPOSE_SENT_UNDER, &[&self.call.0.to_stored(), &self.number.to_be_bytes()])
        }
    }
    /// The Run work of this intent: "the work's id is made from the act's id".
    pub fn work(&self) -> WorkId {
        WorkId::of(&[&self.call.0.to_stored(), &self.number.to_be_bytes()])
    }
}

/// The states of an intent, in `GATE_LIFE`'s words. Only three are ever stored: "intent
/// written", "unknown" (while an ask about it is open) and "closed". "Sent" and "failed" stand
/// between the send and the commit that records its outcome, in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentState {
    IntentWritten,
    Sent,
    Failed,
    Unknown,
    Closed,
}

/// How an intent ended: Pack's type, so that the record and the pack's entry hear one value (card T12).
// TRIAL[gate-g7-14]: the far side's answer lands on the intent and as the act's kept answer (GA-3); a pack's body can read neither (the core's tables are not in its view), and the contract names no kind of the pack's for it.
pub use core_pack::IntentOutcome;

/// An ask the intent is tied to: its id, and the act and the effect it was asked about (Check-in
/// spends a go only for exactly these: GA-9, CK-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRef {
    pub ask: AskId,
    pub act: Id,
    pub effect: Id,
}

/// One row the act's view served, as Scope's route check reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedRow {
    pub row: Id,
    pub place: Place,
    pub written: Moment,
    pub level: u8,
}

impl CarriedRow {
    pub fn from_shown(s: &Shown) -> CarriedRow {
        CarriedRow { row: s.row, place: s.place, written: s.written, level: s.level }
    }
    pub fn shown(&self) -> Shown {
        Shown { row: self.row, place: self.place, written: self.written, level: self.level }
    }
}

/// What the request carries out of the vault: the route the act was judged on and the rows its
/// view served (step 2, seam 4: "the Gate makes that check before every call that leaves").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub route: Route,
    pub rows: Vec<CarriedRow>,
}

impl Carried {
    /// What a request carries out: the route the act was judged on, and the rows its view served.
    pub fn of(route: Route, shown: &[Shown]) -> Carried {
        Carried { route, rows: shown.iter().map(CarriedRow::from_shown).collect() }
    }
}

/// The intent of one outside request of one act: a row of `gate.intent`. It travels, so that the
/// line's issuer on another machine can settle the hold when the outcome arrives (step 3, 1.11).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRow {
    pub key: IntentKey,
    pub verb: Name,
    /// The proved actor, and who the act is for.
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    /// The Grants the act ran under: looked up again at the start of each send (GA-2, RN-10).
    pub under: Vec<Id>,
    /// The outer act, when a body called this one.
    pub outer: Option<CallId>,
    /// The declared port the request leaves through.
    pub port: Name,
    /// The request bytes, frozen at the bind (a changed request is a new act, not a new try).
    // TRIAL[gate-g7-10]: the bytes sit in the row; a large request would be a blob, and a batch cannot say that a row uses one (store-10).
    #[serde(with = "core_rows::form::bytes")]
    pub request: Vec<u8>,
    /// [`request_digest`] of the port and the request.
    pub request_digest: Id,
    /// The act's one hold, when money may leave (LN-6: one act's id has at most one hold).
    pub hold: Option<HoldId>,
    /// `VerbDecl.idempotent_outside`, frozen once: at the bind when `call` hands it in, else at
    /// the first move of `work`, before any send.
    pub idempotent_outside: Option<bool>,
    /// The settled answer of a held act, bound to this one act at the bind; spent with the outcome
    /// of the act's last intent (GA-9; step 2, seam 5).
    pub answer_bound: Option<AskRef>,
    /// What the request carries out of the vault, when `call` handed it in.
    pub carried: Option<Carried>,
    pub state: IntentState,
    /// The work whose tries are the sends.
    pub work: WorkId,
    /// Sends begun: tries that started.
    pub tries: u32,
    /// The one ask about an unknown send that is open now (GA-5: asked once).
    pub ask: Option<AskRef>,
    /// The person whose word makes the next try (the owner who said "send again").
    pub again_by: Option<Id>,
    /// The broker's receipt of the last use of a secret for this request (never a value).
    pub used: Option<CustodyReceipt>,
    pub outcome: Option<IntentOutcome>,
    /// "Not available here" was reported once.
    pub not_here_reported: bool,
    pub written: Moment,
    /// The pack that sent and the entry that hears the outcome (card T12), frozen at the bind (else at
    /// the first move of `work`, before any send): a pack switched off, or a declaration changed,
    /// between the bind and the outcome changes neither whether the outcome is owed nor to which entry.
    pub told: Option<ToldTo>,
    /// The operation of the port this request is (card T12); `None`: a request a step of the Gate's own made.
    // The intent is kept in the stored form (`Draft::in_form`, read by the one strict reader): a field added from
    // here on carries `#[serde(default, skip_serializing_if = ...)]`, as the three below do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<Name>,
    /// What a send to people was admitted with: compared again before the request leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<Bound>,
    /// Whether the operation declares a look-up (card T12), frozen at the bind: a port is asked what became of an
    /// unknown send only when it does. `None`: a request of the Gate's own, looked up as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_up: Option<bool>,
    // CHOICE[T12-sent-by]: "the intent records the sending pack's content hash and the form's version" is kept as the pack's pin in force at the bind: its name, its declaration's version and its content hash.
    /// The pack that sent, as it was in force at the bind: its pin (name, version, content hash). `None`: a verb of
    /// the core's own, which has no catalogue row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_by: Option<core_pack_api::Pin>,
    /// The operation is declared never sent a second time (`Declaration::never_sent_again`, need BROWSER-N6),
    /// frozen at the bind: a send nobody can tell the end of closes not confirmed, with no ask to send it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_sent_again: bool,
    /// The pack whose act called the core's verb that made this request (a nested `secret.use`): each send sorts it
    /// again by that pack's rows, as that pack's own request is sorted. `None`: no pack called it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub called_by: Option<Name>,
    /// The rows the request may have been made from, each at the version it was served: the act's view's, its inner
    /// acts', and the acts' further out. Each is judged again right before every send (an erase or a redaction since
    /// ends the intent unsent, `gate.envelope_changed`), and an erase's sweep finds the intent by them. It can NOT let
    /// a send through: a row here only stops one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<(RowKey, Id)>,
    /// The deadline the caller stated for an awaited send (`PortCall::until`, need MW-16), frozen at the bind: the
    /// send is waited for to it when the wait of `gate.awaited_send_wait_ms` ends sooner. `None`: none was stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Moment>,
    /// Same-unit cost stated by the act's paid read (need G21): when every journalled effect of
    /// the act fails without sending, the hold settles at this cost instead of the full hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_charge: Option<u64>,
    /// Absent on pre-manifest rows. The transport id does not confer sender authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation: Option<Reservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_here_since: Option<Moment>,
    /// A separate obligation was issued; this one may only take a late receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reissued: Option<Id>,
    /// The original act whose commit was permitted to advance a bound outgoing row, preserved across reissue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_call: Option<CallId>,
    /// Number of refused unknown-send ask rounds cleared for recovery so each new ask gets a fresh AskId.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub ask_round: u32,
    /// True after the previous try was verified absent (`SEND_NOT_THERE` / `VerifiedNotThere`)
    /// until the next try starts sending or the intent leaves `IntentWritten`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last_try_verified_not_there: bool,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl IntentRow {
    /// True while the row holds a byte of its request or of the far side's answer.
    pub fn holds_content(&self) -> bool {
        !self.request.is_empty() || self.outcome.as_ref().is_some_and(|o| *o != outcome_without_content(o.clone()))
    }
    /// What is left of an intent once its outcome's mark has ended (card T12, "How the answer comes back"): what
    /// proves the send (the request's key, the port, the operation, the digest of the request, the outcome's kind
    /// and the far side's status, the binding), and no byte of the request or of the answer.
    pub fn without_content(mut self) -> IntentRow {
        self.request = Vec::new();
        self.outcome = self.outcome.map(outcome_without_content);
        self
    }
}

/// An outcome with the far side's answer cut to its status: an answer in the contract's form keeps the status and
/// an empty body; any other answer keeps nothing.
pub fn outcome_without_content(outcome: IntentOutcome) -> IntentOutcome {
    match outcome {
        IntentOutcome::Sent { answer } => {
            let status = core_pack_api::FarAnswer::read(&answer).map(|far| core_pack_api::FarAnswer { status: far.status, body: Vec::new(), ..Default::default() }.encode());
            IntentOutcome::Sent { answer: status.unwrap_or_default() }
        }
        other => other,
    }
}

// CHOICE[bound-envelope]: the intent keeps the id of the admitted envelope and what the Gate can read again (the row's revision, the account); the addresses stay in the pack's row.
/// What a send to people was bound to when it was admitted (`core_pack_api::BoundEnvelope`), as its intent keeps
/// it: the id of the whole envelope, the outgoing row at its admitted revision, and the account. The recipients
/// and the attachments are held by `binding` and by the row's revision; no address is written here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    pub binding: Id,
    pub row: RowKey,
    pub revision: Id,
    pub account: Id,
}

fn request_frame(request: &[u8]) -> Option<RequestFrame> {
    RequestFrame::read(request)
        .or_else(|| core_pack_api::outside::named::Frame::read(request).ok().map(|f| f.request))
        .or_else(|| core_pack_api::outside::duplex::Frame::read(request).ok().map(|f| f.named.request))
}

impl Bound {
    pub fn of(envelope: &core_pack_api::BoundEnvelope) -> Bound {
        Bound { binding: envelope.binding(), row: envelope.row.clone(), revision: envelope.revision, account: envelope.account }
    }
    /// At admission: the outgoing row is at the revision the envelope names, and the request leaves from its
    /// account. `Err`: what differs.
    pub fn admitted(&self, view: &dyn View, request: &[u8]) -> Result<(), Refusal> {
        self.holds(view, request, None, None)
    }
    /// Before the request of the act `sending` leaves: the outgoing row is still the admitted one, and the request
    /// leaves from the admitted account. The act's own commit may have moved the row on (a pack writes "sending" on
    /// the row it sends): that commit expected the row at the admitted revision, so a row whose last write is a
    /// receipt of this act is the admitted row. A write by any other act is a changed envelope.
    pub fn still_holds(&self, view: &dyn View, request: &[u8], sending: &CallId) -> Result<(), Refusal> {
        self.holds(view, request, Some(sending), None)
    }
    /// [`Self::still_holds`], also accepting a write by `bound_call` when a bound send was riskily reissued.
    pub fn still_holds_for(
        &self,
        view: &dyn View,
        request: &[u8],
        sending: &CallId,
        bound_call: Option<&CallId>,
    ) -> Result<(), Refusal> {
        self.holds(view, request, Some(sending), bound_call)
    }
    fn holds(
        &self,
        view: &dyn View,
        request: &[u8],
        sending: Option<&CallId>,
        bound_call: Option<&CallId>,
    ) -> Result<(), Refusal> {
        let changed = |what: &str| Err(Refusal::new(words::ENVELOPE_CHANGED, format!("the send was admitted with another envelope: {what}; it is not sent under that approval")));
        let Some(row) = view.get(&self.row) else { return changed("the outgoing row is gone") };
        let written_by = |act: &CallId| view.get(&crate::commit::receipt_key(&crate::types::ReceiptId(row.stamp.basis))).and_then(|r| r.read_in_form::<crate::types::Receipt>().ok()).is_some_and(|receipt| receipt.call == *act);
        let allowed_writer = sending.is_some_and(written_by) || bound_call.is_some_and(written_by);
        if row.version() != self.revision && !allowed_writer {
            return changed("the outgoing row is no longer at the admitted revision");
        }
        let frame = request_frame(request);
        match frame.and_then(|frame| frame.login) {
            Some(login) if login.account != self.account => changed("the request leaves from another account"),
            _ => Ok(()),
        }
    }
}

// CHOICE[T12]: that a read outside leaves is a row of its own, committed before the request leaves; it holds no content and nothing sends from it.
/// The record that a read outside left (card T12): the port, the operation and the request's key (the act's id and
/// the read's number within the act). No content. It is a record, never an order to send: nothing reads it to send
/// again, and after a stop of the machine it says "left, outcome unknown".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadLeft {
    pub key: IntentKey,
    pub verb: Name,
    pub port: Name,
    pub operation: Name,
    pub written: Moment,
    /// The digest of the request as the body handed it ([`request_digest`]): with the port and the operation, what
    /// the read is, whatever its number in a run. `None` in a row written before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<Id>,
}

impl ReadLeft {
    /// Whether `self` records the same read as `other`: the same port, operation and request. A row with no
    /// digest is taken as the same for any request of its port and operation, so it never lets a read leave twice.
    pub fn is_the_same_read(&self, other: &ReadLeft) -> bool {
        self.port == other.port && self.operation == other.operation && (self.request.is_none() || self.request == other.request)
    }
    pub fn row_key(&self) -> RowKey {
        RowKey::new(TABLE_READ_LEFT, self.key.bytes())
    }
    pub fn draft(&self, place: Place) -> Draft {
        Draft::of(self.row_key(), KIND_READ_LEFT, place, self)
    }
    /// The id the read is sent under: its own, so that the far side can tell it from every effect of the act.
    pub fn sent_under(&self) -> Id {
        Id::of(PURPOSE_READ_SENT_UNDER, &[&self.key.call.0.to_stored(), &self.key.number.to_be_bytes()])
    }
}

/// Every read outside of one act that left, in the order they left: also of an act that ended refused or stale.
pub fn reads_left_of(view: &dyn View, call: &CallId) -> Vec<ReadLeft> {
    view.scan(&TABLE_READ_LEFT, &call.0.to_stored()).into_iter().filter_map(|(_, row)| row.read::<ReadLeft>()).collect()
}

/// Whom an intent's outcome is owed to: the sending pack and the entry its verb named in `on_outcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldTo {
    pub pack: Name,
    pub entry: Name,
}

/// The digest of a request through a port: the exact effect.
pub fn request_digest(port: &Name, request: &[u8]) -> Id {
    Id::of(PURPOSE_INTENT_REQUEST, &[port.as_str().as_bytes(), request])
}

/// The frame of an outside request and the kept login it names: the pack contract's, one definition a body builds
/// and the Gate reads. A request whose bytes do not read as the frame is sent as an opaque payload, with no login.
pub use core_pack_api::{LoginUse, RequestFrame};

/// What a port is handed at the send: the act's id (or the request's, [`IntentKey::sent_under`]),
/// the request's number, where it goes, the header the broker placed the secret in, the payload.
/// It holds a secret value while the send runs, so it prints nothing and is wiped after.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRequest {
    pub act: Id,
    pub number: u16,
    pub destination: String,
    pub method: String,
    pub path: String,
    /// The query, as pairs in the order they are sent.
    pub query: Vec<(String, String)>,
    /// The request's own headers.
    pub headers: Vec<(String, String)>,
    /// The one header the broker placed the kept login in.
    pub header: Option<(String, Vec<u8>)>,
    pub payload: Vec<u8>,
    /// True: this is the look-up's own request, shaped by the pack that sent; a port performs it as one request
    /// and gives the far side's answer back unread (`OutsidePort::look_up`).
    pub is_look_up: bool,
    /// MW-1: the time an awaited send has left, worked out by the Gate at the send: the port gives the request up
    /// at it, in place of its own deadline. `None`: the port's own deadline.
    #[serde(default)]
    pub within_ms: Option<u64>,
}

impl WireRequest {
    pub fn read(bytes: &[u8]) -> Option<WireRequest> {
        postcard::from_bytes(bytes).ok()
    }
}

// ---------------------------------------------------------------------------------------------
// Reading and drafting
// ---------------------------------------------------------------------------------------------

pub fn intent_draft(row: &IntentRow) -> Draft {
    Draft::in_form(row.key.row_key(), KIND_INTENT, row.place, row).expect("an intent has a stored form: ids, names, numbers and bytes")
}

/// An intent as stored; `None` when there is none under the key.
pub fn read_intent(view: &dyn View, key: &IntentKey) -> Result<Option<IntentRow>, Refusal> {
    match view.get(&key.row_key()) {
        None => Ok(None),
        Some(row) => row.read_in_form::<IntentRow>().map(Some).map_err(|_| Refusal::new(words::INTENT_UNREADABLE, "a stored intent could not be read")),
    }
}

/// Every intent of one act, in the order of its requests.
pub fn intents_of_act(view: &dyn View, call: &CallId) -> Result<Vec<IntentRow>, Refusal> {
    view.scan(&TABLE_INTENT, &call.0.to_stored())
        .into_iter()
        .map(|(_, row)| row.read_in_form::<IntentRow>().map_err(|_| Refusal::new(words::INTENT_UNREADABLE, "a stored intent could not be read")))
        .collect()
}

/// The intent in `gate.intent` whose open ask is `ask` (or whose `key.id()` equals `held_act`).
pub fn intent_for_ask(view: &dyn View, ask: AskId, held_act: Id) -> Option<IntentRow> {
    let mut by_id = None;
    for (_, row) in view.scan(&TABLE_INTENT, &[]) {
        let Ok(intent) = row.read_in_form::<IntentRow>() else {
            continue;
        };
        if intent.ask.as_ref().is_some_and(|a| a.ask == ask) {
            return Some(intent);
        }
        if by_id.is_none() && intent.key.id() == held_act {
            by_id = Some(intent);
        }
    }
    by_id
}

/// The marker `gate.intent_open` of one intent, as this moment holds it (with its token: ST-3).
pub fn marker_of(snapshot: &Snapshot, key: &IntentKey) -> Option<Marker> {
    let bytes = key.bytes();
    snapshot.markers(&WORK_INTENT_OPEN).into_iter().find(|m| m.key == bytes)
}
