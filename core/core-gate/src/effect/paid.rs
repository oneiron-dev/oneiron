//! A paid read (need WEB-N2): a read outside whose request the pack's own table sorts as `Pay`, as one search a
//! provider charges for. It is sent inside the act like every read outside, and ONCE for its act, because a second
//! send is a second charge. The act's one row ([`PaidRead`], keyed by the act alone) says so: it is committed before
//! the read leaves, and takes the first answer in a commit of its own as soon as that is here. The same act run
//! again (after a refusal, a stale write, a wait, a stop of the machine):
//! - is handed that first answer, and nothing leaves;
//! - is refused `gate.send_not_confirmed` when no answer is at hand (nobody could tell what the far side said, or no
//!   row may keep it): the read is not sent a second time;
//! - sends the read when the first surely did not leave: such a read takes its row away.
//!
//! Once the act lands, its own kept answer is what a repeat is given, and no byte of the far side's stays here.
//!
//! The act's hold on a line goes with the read, and the act's commit settles it at the cost its body states. Where no
//! line covers the read it is sent with no hold, and recorded (`core_secret::broker::admit_uncovered_paid_read`).

use super::broker::Sent;
use super::{SendOutcome, words};
use crate::Gate;
use crate::commit;
use crate::kinds::{KIND_PAID_READ, TABLE_PAID_READ};
use crate::types::{ActHeader, CallId, CommitPlan, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_line::HoldId;
use core_pack_api::{FarAnswer, PortCall};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use core_secret::custody::CustodyReceipt;
use serde::{Deserialize, Serialize};

/// The far side's first answer to a paid read, as the act's row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FirstAnswer {
    /// At hand, in the pack contract's form and stripped of every secret value: the act run again is handed it.
    AtHand {
        #[serde(with = "core_rows::form::bytes")]
        answer: Vec<u8>,
    },
    /// It came with this status, and none of its bytes is kept: the act landed, a row the read was made from was
    /// erased, or the bytes hold a value no row may keep.
    NotKept { status: u16 },
    /// The contract was asked on recovery and still cannot confirm delivery.
    /// Keep the original hold and identity quarantined, never buy again.
    Unresolved,
}

impl FirstAnswer {
    /// The far side's status; `None` when the answer kept is not in the contract's form.
    fn status(&self) -> Option<u16> {
        match self {
            FirstAnswer::AtHand { answer } => FarAnswer::read(answer).map(|far| far.status),
            FirstAnswer::NotKept { status } => Some(*status),
            FirstAnswer::Unresolved => None,
        }
    }
}

/// The one paid read of an act: a row of `gate.paid_read`, keyed by the act's id alone, so that no act has two. It
/// says for whom the read left, what it was (never the request itself), on which hold, and what first came back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaidRead {
    pub call: CallId,
    pub verb: Name,
    pub actor: Holder,
    pub for_whom: Holder,
    pub place: Place,
    pub port: Name,
    pub operation: Name,
    /// The digest of the port and the request ([`super::rows::request_digest`]).
    pub request: Id,
    /// The act's hold on a line; `None`: no line covers the read.
    pub hold: Option<HoldId>,
    pub written: Moment,
    /// The rows the request may have been made from, each at the version it was served: an erase's sweep finds the
    /// answer by them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<(RowKey, Id)>,
    /// `None`: the read left and nobody can tell what the far side answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<FirstAnswer>,
    /// The broker's receipt of the use of the login (never a value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<CustodyReceipt>,
    /// The request digest of the act that owns this paid read (`Flight::request`), binding the
    /// pending row to its exact act before the act's call key exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act_request: Option<Id>,
    /// The pricing Setting snapshot (`(key, value)`) in force at the original send, so crash/retry
    /// recovery prices the original purchase identically even if the Setting changes before retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<(Name, core_decls::setting::Value)>,
}

impl PaidRead {
    /// The row of the paid read `line` that the act `header` names asks for, of the request with this digest.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn of(
        header: &ActHeader,
        line: &PortCall,
        request: Id,
        hold: Option<HoldId>,
        read: &[(RowKey, Id)],
        act_request: Option<Id>,
        pricing: Option<(Name, core_decls::setting::Value)>,
        written: Moment,
    ) -> PaidRead {
        PaidRead {
            call: header.call,
            verb: header.verb.clone(),
            actor: header.actor,
            for_whom: header.for_whom,
            place: header.place,
            port: line.port.clone(),
            operation: line.operation.clone(),
            request,
            hold,
            written,
            read: read.to_vec(),
            answer: None,
            used: None,
            act_request,
            pricing,
        }
    }

    fn key(call: &CallId) -> RowKey {
        RowKey::by_id(TABLE_PAID_READ, call.0)
    }

    fn draft(&self) -> Draft {
        Draft::in_form(Self::key(&self.call), KIND_PAID_READ, self.place, self)
            .expect("a paid read has a stored form: ids, names, numbers and bytes")
    }

    /// For the commit made before the read leaves: the act has no paid read yet.
    pub(super) fn leaves(&self) -> Batch {
        Batch::new()
            .expect(Self::key(&self.call), Expected::Absent)
            .put(self.draft())
    }

    fn matches_act(
        &self,
        verb: &Name,
        actor: Holder,
        for_whom: Holder,
        place: Place,
        act_request: Option<Id>,
    ) -> bool {
        (self.actor, self.for_whom, self.place) == (actor, for_whom, place)
            && self.verb == *verb
            && match (self.act_request, act_request) {
                (Some(a), Some(b)) => a == b,
                (Some(_), None) => false,
                (None, _) => true,
            }
    }

    fn matches_flight(
        &self,
        verb: &Name,
        actor: Holder,
        for_whom: Holder,
        place: Place,
        act_request: Id,
    ) -> bool {
        (self.actor, self.for_whom) == (actor, for_whom)
            && self.verb == *verb
            && match self.act_request {
                Some(stored) => stored == act_request,
                None => self.place == place,
            }
    }

    fn is_of_the_same_act(&self, other: &PaidRead) -> bool {
        self.matches_act(
            &other.verb,
            other.actor,
            other.for_whom,
            other.place,
            other.act_request,
        )
    }

    fn is_the_same_read(&self, other: &PaidRead) -> bool {
        self.port == other.port
            && self.operation == other.operation
            && self.request == other.request
    }

    /// The row with no byte of the answer, over the version `seen`; nothing when it holds none.
    fn without_its_answer(mut self, seen: Id) -> Batch {
        let Some(FirstAnswer::AtHand { answer }) = &self.answer else {
            return Batch::new();
        };
        let status = FarAnswer::read(answer).map(|far| far.status);
        self.answer = status.map(|status| FirstAnswer::NotKept { status });
        Batch::new()
            .expect(Self::key(&self.call), Expected::Version(seen))
            .put(self.draft())
    }
}

/// The paid read of the act `call`, with the version of its row. A row that does not read refuses: a paid read that
/// nobody can tell of is not sent again.
fn stored(view: &dyn View, call: &CallId) -> Result<Option<(PaidRead, Id)>, Refusal> {
    let Some(row) = view.get(&PaidRead::key(call)) else {
        return Ok(None);
    };
    match row.read_in_form::<PaidRead>() {
        Ok(paid) => Ok(Some((paid, row.version()))),
        Err(_) => Err(Refusal::new(
            words::INTENT_UNREADABLE,
            "the stored row of the act's paid read could not be read: the read is not sent again",
        )),
    }
}

/// What the act's row says of the paid read `asked`. `Some`: its first answer, handed again. `None`: the act made no
/// paid read, so this one may leave. Every other case refuses, and nothing leaves: the act's first answer is not at
/// hand; the act made another paid read (one act pays once); the id made one for another actor, person, place or verb.
pub(super) fn first_answer(view: &dyn View, asked: &PaidRead) -> Result<Option<Vec<u8>>, Refusal> {
    let Some((paid, _)) = stored(view, &asked.call)? else {
        return Ok(None);
    };
    if !paid.is_of_the_same_act(asked) {
        return Err(Refusal::new(
            crate::words::CALL_ID_REUSED,
            "the call id made a paid read for another act: another actor, person, place or verb",
        ));
    }
    if !paid.is_the_same_read(asked) {
        return Err(Refusal::new(
            words::TOO_MANY_REQUESTS,
            "one act makes one paid read, and this act's left with another request: call again under a new id",
        ));
    }
    match paid.answer {
        Some(FirstAnswer::AtHand { answer }) => Ok(Some(answer)),
        _ => Err(Refusal::new(
            words::SEND_NOT_CONFIRMED,
            "the act's paid read left once and its answer is not at hand: run again, it is not sent (and paid) again; call again under a new id",
        )),
    }
}

/// Right after the send, in a commit of its own: what came back stands on the act's row before the body is handed
/// it, so that a stop of the machine or a refusal of the act loses no answer that was paid for. A read that surely
/// did not leave (the route, the login or the port refused it before its first byte) takes its row away.
pub(super) fn came_back(
    gate: &mut Gate,
    header: &ActHeader,
    sent: &Result<Sent, Refusal>,
    recovery: bool,
    times: Times,
) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    let Some((mut paid, seen)) = stored(&view, &header.call)? else {
        return Ok(());
    };
    // A callback from the worker cannot replace a settled answer or cancel
    // the reservation after recovery. A negative lookup is not a failed send.
    if paid.answer.is_some() {
        return Ok(());
    }
    let key = PaidRead::key(&header.call);
    let batch = Batch::new().expect(key.clone(), Expected::Version(seen));
    let (word, batch) = match sent {
        Err(refusal) if !recovery => (Some(refusal.word.clone()), batch.delete(key)),
        Ok(Sent {
            outcome: SendOutcome::Failed { .. },
            ..
        }) if !recovery => (Some(words::SEND_FAILED), batch.delete(key)),
        Err(_)
        | Ok(Sent {
            outcome: SendOutcome::Failed { .. },
            ..
        }) => {
            paid.answer = Some(FirstAnswer::Unresolved);
            (Some(words::READ_OUTCOME_UNKNOWN), batch.put(paid.draft()))
        }
        Ok(sent) => {
            let allowed = crate::call::pattern_scan_allows(&gate.read_state(times));
            let may_keep = |answer: &[u8]| {
                sent.withheld.is_none()
                    && core_secret::scan::first_pattern_in_stored(answer, allowed.as_ref())
                        .is_none()
            };
            paid.answer = match &sent.outcome {
                SendOutcome::Sent { answer } => FarAnswer::read(answer).map(|far| {
                    if may_keep(answer) {
                        FirstAnswer::AtHand {
                            answer: answer.clone(),
                        }
                    } else {
                        FirstAnswer::NotKept { status: far.status }
                    }
                }),
                _ => None,
            };
            paid.used = sent.used.clone();
            let unknown = paid.answer.is_none();
            if unknown && recovery {
                paid.answer = Some(FirstAnswer::Unresolved);
            }
            let word = unknown.then_some(words::READ_OUTCOME_UNKNOWN);
            (word, batch.put(paid.draft()))
        }
    };
    let plan = CommitPlan {
        header: header.clone(),
        end: ReceiptEnd::OutcomeRecorded,
        word,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(gate, plan, times).map(|_| ())
}

/// Reserves a pending paid-read call id for its own act before the act's call key exists: an
/// unrelated call (different verb, actor, beneficiary, place or request digest) attempting to
/// reuse that call id is refused with `gate.call_id_reused` without touching the pending row.
pub(crate) fn paid_read_admit(
    view: &dyn View,
    call: &CallId,
    verb: &Name,
    actor: Holder,
    for_whom: Holder,
    place: Place,
    act_request: Id,
) -> Result<(), Refusal> {
    let Some((paid, _)) = stored(view, call)? else {
        return Ok(());
    };
    if !paid.matches_flight(verb, actor, for_whom, place, act_request) {
        return Err(Refusal::new(
            crate::words::CALL_ID_REUSED,
            "the call id made a paid read for another act: another actor, person, place, verb or request",
        ));
    }
    Ok(())
}

/// The pricing Setting snapshot persisted on a pending paid-read row for this exact act, so a
/// crash/retry recovery prices the original purchase on the original basis even if Settings changed.
pub(crate) fn paid_read_pricing(
    view: &dyn View,
    call: &CallId,
    verb: &Name,
    actor: Holder,
    for_whom: Holder,
    place: Place,
    act_request: Id,
) -> Option<(Name, core_decls::setting::Value)> {
    let (paid, _) = stored(view, call).ok().flatten()?;
    paid.matches_flight(verb, actor, for_whom, place, act_request)
        .then_some(paid.pricing)
        .flatten()
}

/// For the commit that lands the act `call`: what a repeat is given is the act's own kept answer from now on, so the
/// far side's bytes leave the row of its paid read. Clears only when the landing act matches the paid read's own
/// identity (verb, actor, beneficiary, place and request digest); nothing for an act that made none.
pub(crate) fn paid_read_landed(
    view: &dyn View,
    call: &CallId,
    verb: &Name,
    actor: Holder,
    for_whom: Holder,
    place: Place,
    act_request: Option<Id>,
) -> Batch {
    match stored(view, call) {
        Ok(Some((paid, seen))) if paid.matches_act(verb, actor, for_whom, place, act_request) => {
            paid.without_its_answer(seen)
        }
        _ => Batch::new(),
    }
}

/// Whether money may be gone with the act's paid read: one left, and the far side did not say that it did not happen
/// (a status of the 4xx class, read as an effect's is). The hold of such an act is not given back when the act is
/// refused (LN-5: unknown is never zero): it stays held for the act run again, which settles it at the true cost.
pub(crate) fn may_have_paid(view: &dyn View, call: &CallId) -> bool {
    match stored(view, call) {
        Ok(None) => false,
        Ok(Some((paid, _))) => {
            let status = paid.answer.as_ref().and_then(FirstAnswer::status);
            !matches!(status, Some(400..=499))
        }
        Err(_) => true,
    }
}

/// For an erase's sweep: the first answer of every paid read whose request may have been made from the erased row.
pub(super) fn drop_answers_made_from(view: &dyn View, erased: &[RowKey]) -> Batch {
    let made_from = |paid: &PaidRead| paid.read.iter().any(|(read, _)| erased.contains(read));
    view.scan(&TABLE_PAID_READ, &[])
        .into_iter()
        .filter_map(|(_, row)| Some((row.read_in_form::<PaidRead>().ok()?, row.version())))
        .filter(|(paid, _)| made_from(paid))
        .fold(Batch::new(), |batch, (paid, seen)| {
            batch.and(paid.without_its_answer(seen))
        })
}

/// Redacts secret-pattern spans (other than `allowed`) from a paid read's `FarAnswer`, preserving
/// JSON structure so the stored pending answer, the first response, and unchanged authorized
/// repeats all carry the exact same safe hits and store zero raw matched secret bytes.
pub(crate) fn scrub_paid_read_answer(answer: Vec<u8>, allowed: Option<&Name>) -> Vec<u8> {
    if core_secret::scan::first_pattern_in_stored(&answer, allowed).is_none() {
        return answer;
    }
    if let Some(far) = FarAnswer::read(&answer) {
        let body = core_secret::scan::scrub_text_preserving_json(&far.body, allowed);
        let headers = far
            .headers
            .into_iter()
            .filter(|(k, _)| core_secret::scan::first_pattern_in(k.as_bytes(), allowed).is_none())
            .map(|(k, v)| {
                let cleaned = core_secret::scan::scrub_text_preserving_json(v.as_bytes(), allowed);
                (k, String::from_utf8_lossy(&cleaned).into_owned())
            })
            .collect();
        return FarAnswer {
            status: far.status,
            body,
            headers,
        }
        .encode();
    }
    core_secret::scan::scrub_text_preserving_json(&answer, allowed)
}

/// The paid read of an act, as its row keeps it: for a test and for a host that shows what an act did.
pub fn paid_read_of(view: &dyn View, call: &CallId) -> Option<PaidRead> {
    stored(view, call).ok().flatten().map(|(paid, _)| paid)
}
