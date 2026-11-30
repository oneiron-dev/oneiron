//! The rows of an effect that leaves the Store: the intent (table `gate.intent`), its key, its
//! state in `GATE_LIFE`'s words, its outcome; the frame of an outside request a body hands in,
//! and the frame a port is handed at the send.

use super::words;
use crate::kinds::{KIND_INTENT, TABLE_INTENT, WORK_INTENT_OPEN};
use crate::life::ActState;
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
use core_secret::broker::Binding;
use core_secret::SecretId;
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
/// The worker of this machine that holds the tries of sends.
pub const PURPOSE_SENDER: Purpose = Purpose::new("gate.sender");

/// The kind of Run work that one intent is: its tries are its sends.
pub const KIND_SEND_WORK: Name = Name::new("gate.send");

/// The key of one intent: the act it belongs to and the number of the request in that act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IntentKey {
    pub call: CallId,
    pub number: u16,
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

impl IntentState {
    pub fn act_state(self) -> ActState {
        match self {
            IntentState::IntentWritten => ActState::IntentWritten,
            IntentState::Sent => ActState::Sent,
            IntentState::Failed => ActState::Failed,
            IntentState::Unknown => ActState::Unknown,
            IntentState::Closed => ActState::Closed,
        }
    }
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
    /// The pack that sent and the entry that hears the outcome (card T12), frozen at the first move
    /// of `work`, before any send: a pack switched off, or a declaration changed, between the send
    /// and its outcome changes neither whether the outcome is owed nor to which entry.
    pub told: Option<ToldTo>,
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

/// The frame of an outside request (the trial's): where it goes, how, the secret it names (a
/// handle and the binding it is used under), and the payload, which is the pack's. A request
/// whose bytes do not read as this frame is sent as an opaque payload, with no secret.
// TRIAL[gate-g7-4]: the frame is the Gate's here; a body builds its request bytes, so the frame belongs in the pack contract (core-pack), which has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestFrame {
    /// The host the request goes to.
    pub destination: String,
    pub method: String,
    pub path: String,
    pub secret: Option<SecretUse>,
    pub payload: Vec<u8>,
}

/// A secret a request uses: its handle and the binding it is used under.
// TRIAL[gate-g7-11]: "the binding the caller's Grant must name": no Grant carries a binding, so the request names it and Secret checks that it is the value's (as verbs-b-15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretUse {
    pub secret: SecretId,
    pub binding: Binding,
}

impl RequestFrame {
    pub fn read(bytes: &[u8]) -> Option<RequestFrame> {
        postcard::from_bytes(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a request frame encodes: plain data")
    }
}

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
    pub header: Option<(String, Vec<u8>)>,
    pub payload: Vec<u8>,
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
    Draft::of(row.key.row_key(), KIND_INTENT, row.place, row)
}

/// An intent as stored; `None` when there is none under the key.
pub fn read_intent(view: &dyn View, key: &IntentKey) -> Result<Option<IntentRow>, Refusal> {
    match view.get(&key.row_key()) {
        None => Ok(None),
        Some(row) => row
            .read::<IntentRow>()
            .map(Some)
            .ok_or_else(|| Refusal::new(words::INTENT_UNREADABLE, "a stored intent could not be read")),
    }
}

/// Every intent of one act, in the order of its requests.
pub fn intents_of_act(view: &dyn View, call: &CallId) -> Result<Vec<IntentRow>, Refusal> {
    view.scan(&TABLE_INTENT, &call.0.to_stored())
        .into_iter()
        .map(|(_, row)| row.read::<IntentRow>().ok_or_else(|| Refusal::new(words::INTENT_UNREADABLE, "a stored intent could not be read")))
        .collect()
}

/// The marker `gate.intent_open` of one intent, as this moment holds it (with its token: ST-3).
pub fn marker_of(snapshot: &Snapshot, key: &IntentKey) -> Option<Marker> {
    let bytes = key.bytes();
    snapshot.markers(&WORK_INTENT_OPEN).into_iter().find(|m| m.key == bytes)
}
