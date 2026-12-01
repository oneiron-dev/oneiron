//! The broker's part of one send (DESIGN.md 4.3 item 10 and 3.16; step 2, seams 4 and 10; step 3,
//! 1.2 row "use"): the route is checked before the call leaves; a request that names a secret's
//! handle is admitted against the value's bindings and the verb's pack's table of requests (D10),
//! the value is placed into the request only at the send, and the far side's answer is stripped of
//! every secret value before it is written anywhere.
//!
//! Secret's own moves do the custody work (`broker::admit_use`, `broker::place`,
//! `PlacedRequest::strip_answer`, `Keystore::mask_known_values`); what is here is the Gate's part:
//! fetching the record and the table, the binding's purpose, the wire frame, the wipe.

use super::rows::{Carried, IntentRow, RequestFrame, WireRequest};
use super::{LookUp, OutsidePort, SendOutcome, renewal, words};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack_api::FarAnswer;
use core_scope::audience::Shown;
use core_secret::CustodyRecord;
use core_decls::secret::RequestTable;
use core_secret::broker::{AdmittedUse, Binding, OutsideRequest as BrokerRequest, PlacedRequest, UseAsk, admit_use};
use core_secret::custody::{CustodyReceipt, TABLE_CUSTODY};
use core_rows::store::{RowKey, View};

/// What a send ended in, its answer stripped; and the broker's receipt of the use of a secret.
pub(super) struct Sent {
    pub outcome: SendOutcome,
    pub used: Option<CustodyReceipt>,
}

/// What the broker reads of one request that leaves: an intent's (an effect outside), or a read outside's.
pub(super) struct Leaving<'a> {
    pub verb: &'a Name,
    pub hold: Option<core_line::HoldId>,
    pub carried: Option<&'a Carried>,
    pub request: &'a [u8],
    /// The id the far side is sent and asked under, and the request's number within its act.
    pub sent_under: Id,
    pub number: u16,
    /// Whether the request may be sent once more: a read always; an effect by the word frozen on its intent
    /// (`None`: not frozen yet, so the declaration in force says).
    pub may_repeat: Option<bool>,
}

impl<'a> Leaving<'a> {
    pub fn of(row: &'a IntentRow) -> Leaving<'a> {
        Leaving { verb: &row.verb, hold: row.hold, carried: row.carried.as_ref(), request: &row.request, sent_under: row.key.sent_under(), number: row.key.number, may_repeat: row.idempotent_outside }
    }
}

/// The checks that need no bytes, made before a try is made or claimed: the route (step 2, seam
/// 4) and the admission of the secret's use (SE-3: judged at each use).
pub(super) fn preflight(gate: &Gate, view: &dyn View, leaving: &Leaving) -> Result<(), Refusal> {
    route_check(leaving)?;
    if let Some(frame) = RequestFrame::read(leaving.request) {
        admission(gate, view, leaving, &frame)?;
    }
    Ok(())
}

/// Scope's route check over what the act's view served, on the route it was judged on.
// TRIAL[gate-g7-3]: the header carries neither the rows served nor the route; `call` must hand them to `journal_with`, and no notion keeps the owner's choice of routes, so the check runs on the route frozen at the bind.
fn route_check(leaving: &Leaving) -> Result<(), Refusal> {
    let Some(carried) = leaving.carried else { return Ok(()) };
    let shown: Vec<Shown> = carried.rows.iter().map(|r| r.shown()).collect();
    carried.route.check_all(&shown)
}

/// Secret's admission of one use: the record as it stands now, the binding the request names, the
/// verb's pack's table of requests (D10), the act's hold for a paid use (LN-4).
fn admission(gate: &Gate, view: &dyn View, leaving: &Leaving, frame: &RequestFrame) -> Result<Option<(CustodyRecord, AdmittedUse)>, Refusal> {
    let Some(login) = &frame.login else { return Ok(None) };
    // TRIAL[gate-g7-12]: "the purpose its verb declared": `VerbDecl` declares no purpose, so the verb's own name is the purpose of the binding the use is admitted under; Secret refuses a value that is not bound to it.
    let binding = Binding { account: login.account, destination: login.destination.clone(), purpose: leaving.verb.clone() };
    let record = view
        .get(&RowKey::by_id(TABLE_CUSTODY, login.login))
        .and_then(|r| r.read::<CustodyRecord>())
        .ok_or_else(|| Refusal::new(words::SECRET_RECORD_MISSING, "the request names a secret this machine keeps no record of"))?;
    let table: RequestTable = gate
        .tables
        .verbs
        .owner_of(leaving.verb)
        .and_then(|pack| crate::tables::requests_for_broker(&gate.tables, pack))
        .cloned()
        .unwrap_or_default();
    let request = BrokerRequest { host: frame.host.clone(), method: frame.method.clone(), path: frame.path.clone() };
    let ask = UseAsk { granted: Some(binding), request, hold: leaving.hold.map(|h| h.0) };
    let admitted = admit_use(&record, ask, &table)?;
    Ok(Some((record, admitted)))
}

/// The wire request of one request that leaves, for a send or for a look-up: the route checked again, the secret
/// admitted and placed, the wire frame handed to `ask` with no lock held and outside any commit, the bytes wiped.
/// Gives what the port said, the placed request to strip its answer with, and the broker's receipt of the use. A
/// refusal means nothing left: the route or the secret refused the request at the last check.
fn with_wire<T>(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort, renew: bool, ask: impl FnOnce(&[u8]) -> T) -> Result<(T, Option<PlacedRequest>, Option<CustodyReceipt>), Refusal> {
    route_check(leaving)?;
    let frame = RequestFrame::read(leaving.request);
    let admitted = match &frame {
        Some(f) => admission(gate, view, leaving, f)?,
        None => None,
    };
    let mut used = None;
    let placed = match admitted {
        Some((record, admitted)) => {
            used = Some(admitted.receipt.clone());
            Some(renewal::place_for(gate, port, leaving, &record, admitted, renew)?)
        }
        None => None,
    };
    let mut wire = wire_of(leaving, frame, placed.as_ref());
    let mut bytes = postcard::to_allocvec(&wire).expect("a wire request encodes: plain data");
    if let Some((_, value)) = wire.header.as_mut() {
        wipe(value);
    }
    let said = ask(&bytes);
    wipe(&mut bytes);
    Ok((said, placed, used))
}

/// One send, its answer stripped. The placed request wipes its copy of the value when it is dropped here.
pub(super) fn send(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort) -> Result<Sent, Refusal> {
    let mut sent = with_wire(gate, view, leaving, port, false, |wire| port.send(leaving.sent_under, wire))?;
    // A login that renews itself: "not authorized" forces one renewal and one more send (`renewal.rs`).
    if renewal::sends_once_more(gate, leaving, sent.1.as_ref(), &mut sent.0) {
        sent = with_wire(gate, view, leaving, port, true, |wire| port.send(leaving.sent_under, wire))?;
    }
    let (outcome, placed, used) = sent;
    let (placed, names_secret) = (placed.as_ref(), placed.is_some());
    let outcome = match outcome {
        SendOutcome::Sent { answer } => SendOutcome::Sent { answer: strip_answer(gate, placed, names_secret, answer) },
        SendOutcome::Failed { why } => SendOutcome::Failed { why: String::from_utf8_lossy(&strip(gate, placed, names_secret, why.into_bytes())).into_owned() },
        SendOutcome::Unknown => SendOutcome::Unknown,
    };
    Ok(Sent { outcome, used })
}

/// What a look-up found, its answer stripped; and the broker's receipt of the use of a secret.
pub(super) struct LookedUp {
    pub found: LookUp,
    pub used: Option<CustodyReceipt>,
}

/// One look-up: the port is handed the wire request again, the login placed as for the send, and its answer is
/// stripped the same way.
pub(super) fn look_up(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort) -> Result<LookedUp, Refusal> {
    let (found, placed, used) = with_wire(gate, view, leaving, port, false, |wire| port.look_up(leaving.sent_under, wire))?;
    let found = match found {
        LookUp::Sent { answer } => LookUp::Sent { answer: strip_answer(gate, placed.as_ref(), placed.is_some(), answer) },
        other => other,
    };
    Ok(LookedUp { found, used })
}

/// The far side's answer with every secret value stripped. An answer in the contract's form (`FarAnswer`) is
/// stripped in its BODY and framed again, so its lengths stay true; bytes that are not that form are stripped whole.
fn strip_answer(gate: &Gate, placed: Option<&PlacedRequest>, names_secret: bool, answer: Vec<u8>) -> Vec<u8> {
    match FarAnswer::read(&answer) {
        Some(far) => FarAnswer { status: far.status, body: strip(gate, placed, names_secret, far.body) }.encode(),
        None => strip(gate, placed, names_secret, answer),
    }
}

fn strip(gate: &Gate, placed: Option<&PlacedRequest>, names_secret: bool, answer: Vec<u8>) -> Vec<u8> {
    let answer = match placed {
        Some(p) => p.strip_answer(&answer),
        None => answer,
    };
    match String::from_utf8(answer) {
        Ok(text) => gate.keystore.mask_known_values(&text).into_bytes(),
        Err(not_text) if names_secret && placed.is_none() => {
            drop(not_text);
            Vec::new()
        }
        Err(not_text) => not_text.into_bytes(),
    }
}

fn wire_of(leaving: &Leaving, frame: Option<RequestFrame>, placed: Option<&PlacedRequest>) -> WireRequest {
    let act = leaving.sent_under;
    let number = leaving.number;
    match frame {
        Some(f) => WireRequest {
            act,
            number,
            destination: f.host,
            method: f.method,
            path: f.path,
            query: f.query,
            headers: f.headers,
            header: placed.map(|p| {
                let (name, value) = p.secret_header();
                (name.to_string(), value.to_vec())
            }),
            payload: f.body,
        },
        None => WireRequest {
            act,
            number,
            destination: String::new(),
            method: String::new(),
            path: String::new(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: leaving.request.to_vec(),
        },
    }
}

/// Overwrites bytes that held a secret value. A best effort with no `unsafe` and no outside crate
/// (as Secret's own wipe; its notes, secret-2).
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}
