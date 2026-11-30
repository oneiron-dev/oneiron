//! The broker's part of one send (DESIGN.md 4.3 item 10 and 3.16; step 2, seams 4 and 10; step 3,
//! 1.2 row "use"): the route is checked before the call leaves; a request that names a secret's
//! handle is admitted against the value's bindings and the verb's pack's table of requests (D10),
//! the value is placed into the request only at the send, and the far side's answer is stripped of
//! every secret value before it is written anywhere.
//!
//! Secret's own moves do the custody work (`broker::admit_use`, `broker::place`,
//! `PlacedRequest::strip_answer`, `Keystore::mask_known_values`); what is here is the Gate's part:
//! fetching the record and the table, the binding's purpose, the wire frame, the wipe.

use super::rows::{IntentRow, RequestFrame, WireRequest};
use super::{OutsidePort, SendOutcome, words};
use crate::Gate;
use core_base::register::Refusal;
use core_scope::audience::Shown;
use core_secret::CustodyRecord;
use core_decls::secret::RequestTable;
use core_secret::broker::{AdmittedUse, OutsideRequest as BrokerRequest, PlacedRequest, UseAsk, admit_use, place};
use core_secret::custody::{CustodyReceipt, TABLE_CUSTODY};
use core_rows::store::{RowKey, View};

/// What a send ended in, its answer stripped; and the broker's receipt of the use of a secret.
pub(super) struct Sent {
    pub outcome: SendOutcome,
    pub used: Option<CustodyReceipt>,
}

/// The checks that need no bytes, made before a try is made or claimed: the route (step 2, seam
/// 4) and the admission of the secret's use (SE-3: judged at each use).
pub(super) fn preflight(gate: &Gate, view: &dyn View, row: &IntentRow) -> Result<(), Refusal> {
    route_check(row)?;
    if let Some(frame) = RequestFrame::read(&row.request) {
        admission(gate, view, row, &frame)?;
    }
    Ok(())
}

/// Scope's route check over what the act's view served, on the route it was judged on.
// TRIAL[gate-g7-3]: the header carries neither the rows served nor the route; `call` must hand them to `journal_with`, and no notion keeps the owner's choice of routes, so the check runs on the route frozen at the bind.
fn route_check(row: &IntentRow) -> Result<(), Refusal> {
    let Some(carried) = &row.carried else { return Ok(()) };
    let shown: Vec<Shown> = carried.rows.iter().map(|r| r.shown()).collect();
    carried.route.check_all(&shown)
}

/// Secret's admission of one use: the record as it stands now, the binding the request names, the
/// verb's pack's table of requests (D10), the act's hold for a paid use (LN-4).
fn admission(gate: &Gate, view: &dyn View, row: &IntentRow, frame: &RequestFrame) -> Result<Option<(CustodyRecord, AdmittedUse)>, Refusal> {
    let Some(secret) = &frame.secret else { return Ok(None) };
    // TRIAL[gate-g7-12]: "the purpose its verb declared": `VerbDecl` declares no purpose, so the verb's own name stands in and the binding must name it.
    if secret.binding.purpose != row.verb {
        return Err(Refusal::new(words::WRONG_PURPOSE, format!("the binding is for another purpose than the verb {}", row.verb)));
    }
    let record = view
        .get(&RowKey::by_id(TABLE_CUSTODY, secret.secret.0))
        .and_then(|r| r.read::<CustodyRecord>())
        .ok_or_else(|| Refusal::new(words::SECRET_RECORD_MISSING, "the request names a secret this machine keeps no record of"))?;
    let table: RequestTable = gate
        .tables
        .verbs
        .owner_of(&row.verb)
        .and_then(|pack| crate::tables::requests_for_broker(&gate.tables, pack))
        .cloned()
        .unwrap_or_default();
    let request = BrokerRequest { host: frame.destination.clone(), method: frame.method.clone(), path: frame.path.clone() };
    let ask = UseAsk { granted: Some(secret.binding.clone()), request, hold: row.hold.map(|h| h.0) };
    let admitted = admit_use(&record, ask, &table)?;
    Ok(Some((record, admitted)))
}

/// One send: the route checked again, the secret admitted and placed, the wire frame handed to the
/// port with no lock held and outside any commit, the bytes wiped, the answer stripped. A refusal
/// means nothing left: the route or the secret refused the request at the last check.
pub(super) fn send(gate: &Gate, view: &dyn View, row: &IntentRow, port: &dyn OutsidePort) -> Result<Sent, Refusal> {
    route_check(row)?;
    let frame = RequestFrame::read(&row.request);
    let admitted = match &frame {
        Some(f) => admission(gate, view, row, f)?,
        None => None,
    };
    let names_secret = admitted.is_some();
    let mut used = None;
    let placed = match admitted {
        Some((record, admitted)) => {
            used = Some(admitted.receipt.clone());
            Some(place(&gate.keystore, &record, admitted)?)
        }
        None => None,
    };
    let mut wire = wire_of(row, frame, placed.as_ref());
    let mut bytes = postcard::to_allocvec(&wire).expect("a wire request encodes: plain data");
    if let Some((_, value)) = wire.header.as_mut() {
        wipe(value);
    }
    let outcome = port.send(row.key.sent_under(), &bytes);
    wipe(&mut bytes);
    let outcome = match outcome {
        SendOutcome::Sent { answer } => SendOutcome::Sent { answer: strip(gate, placed.as_ref(), names_secret, answer) },
        SendOutcome::Failed { why } => {
            SendOutcome::Failed { why: String::from_utf8_lossy(&strip(gate, placed.as_ref(), names_secret, why.into_bytes())).into_owned() }
        }
        SendOutcome::Unknown => SendOutcome::Unknown,
    };
    // The placed request wipes its copy of the value when it is dropped here.
    Ok(Sent { outcome, used })
}

/// A look-up's answer, stripped. No value was placed for a look-up (the port is asked by id
/// only), so an answer of a request that names a secret is masked against every value the
/// keystore knows; one that is not text cannot be masked and is not kept.
// TRIAL[gate-g7-13]: `look_up(act)` carries no request, so no key can be placed for it and its answer is stripped by the keystore's mask of known values only; a non-text answer of a request that names a secret is dropped.
pub(super) fn strip_looked_up(gate: &Gate, row: &IntentRow, answer: Vec<u8>) -> Vec<u8> {
    let names_secret = RequestFrame::read(&row.request).is_some_and(|f| f.secret.is_some());
    strip(gate, None, names_secret, answer)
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

fn wire_of(row: &IntentRow, frame: Option<RequestFrame>, placed: Option<&PlacedRequest>) -> WireRequest {
    let act = row.key.sent_under();
    let number = row.key.number;
    match frame {
        Some(f) => WireRequest {
            act,
            number,
            destination: f.destination,
            method: f.method,
            path: f.path,
            header: placed.map(|p| {
                let (name, value) = p.secret_header();
                (name.to_string(), value.to_vec())
            }),
            payload: f.payload,
        },
        None => WireRequest {
            act,
            number,
            destination: String::new(),
            method: String::new(),
            path: String::new(),
            header: None,
            payload: row.request.clone(),
        },
    }
}

/// Overwrites bytes that held a secret value. A best effort with no `unsafe` and no outside crate
/// (as Secret's own wipe; its notes, secret-2).
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}
