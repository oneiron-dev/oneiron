//! The key of a call already made (GA-3; the second design, B.8): one row of `gate.call` per call
//! id, holding the digest of the request that first used the id, how the act stands, and the
//! answer kept for a repeat.
//!
//! For `call.rs`: [`find_call`] before anything is judged; then [`same_request`]. The same id and
//! request after "applied" gives `answer` and writes nothing; the same id with another request is
//! refused (`gate.call_id_reused`); a refusal is not kept, so the same request may run again,
//! except the end of a held act (TEAM-27): refused after its ask was answered, or dropped when
//! its ask ended without a yes. That end stays on the key with the receipt that closed it, so a
//! repeat is told how the act ended; a call under a new id asks again.

use crate::kinds::{KIND_CALL, TABLE_CALL};
use crate::types::{ActHeader, CallId, CallReq, ReceiptEnd, ReceiptId};
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_base::register::Refusal;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

pub(super) const PURPOSE_REQUEST: Purpose = Purpose::new("gate.request");

/// The body of a row of `gate.call`.
// CHOICE[C33]: a repeat of an applied act gets its first answer; a refusal is not kept as an answer.
// CHOICE[C74]: a verb that says its answer is not kept leaves the digest and no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptCall {
    pub call: CallId,
    /// [`request_digest`] of the request that first used this id.
    pub request: Id,
    /// How the act stands: `Held` and `IntentWritten` are open; `Applied` and `OutcomeRecorded`
    /// are its end, and so are `Refused` and `Dropped` closing a held act (TEAM-27).
    pub end: ReceiptEnd,
    /// The receipt of the commit that wrote this row.
    pub receipt: ReceiptId,
    /// The answer for a repeat; `None` when the verb says its answer is not kept (C74), and for
    /// an act that is not done yet.
    pub answer: Option<Vec<u8>>,
    /// The number of the commit that wrote this row.
    pub seq: u64,
}

fn call_key(call: &CallId) -> RowKey {
    RowKey::by_id(TABLE_CALL, call.0)
}

/// The digest of a request: the verb, the input bytes, the proved actor, who the act is for, and
/// the place it is made at. Not the proof bytes, not the moment.
pub(crate) fn request_digest(req: &CallReq, actor: &Holder) -> Id {
    let for_whom = req.for_whom.unwrap_or(*actor);
    Id::of(
        PURPOSE_REQUEST,
        &[req.verb.as_str().as_bytes(), &req.input, &enc(actor), &enc(&for_whom), &enc(&req.place)],
    )
}

fn enc<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a holder and a place encode: plain data")
}

opened! {
/// The key of a call already made, when this view holds one for `call`.
pub fn find_call(view: &dyn View, call: &CallId) -> Option<KeptCall> {
    view.get(&call_key(call))?.read()
}
}

/// True when `req`, proved as `actor`, is the request the kept call was made with.
pub(crate) fn same_request(kept: &KeptCall, req: &CallReq, actor: &Holder) -> bool {
    kept.request == request_digest(req, actor)
}

fn is_open(end: ReceiptEnd) -> bool {
    matches!(end, ReceiptEnd::Held | ReceiptEnd::IntentWritten)
}

/// The rows of `gate.call` this commit writes (GA-3), judged against the row as the commit finds it.
pub(super) fn rows(
    view: &dyn View,
    header: &ActHeader,
    end: ReceiptEnd,
    request: Id,
    receipt: ReceiptId,
    seq: u64,
    answer: Option<Vec<u8>>,
) -> Result<Batch, Refusal> {
    let key = call_key(&header.call);
    let old = view.get(&key);
    let kept = match &old {
        None => None,
        Some(row) => Some(row.read::<KeptCall>().ok_or_else(|| {
            Refusal::new(crate::words::CALL_ID_REUSED, "the call id is kept already and its row cannot be read")
        })?),
    };
    let closing = matches!(end, ReceiptEnd::Refused | ReceiptEnd::Dropped);
    if closing {
        // TEAM-27: a HELD act of the same request that ends undone keeps that end on its key,
        // with no answer and the receipt that closed it: refused once its ask was answered and
        // it resumed, or dropped when its ask ended without a yes (denied, let go by silence,
        // withdrawn, replaced, its pack switched off). The same request told again is told how
        // it ended, not "held" for ever nor a second ask of the same act; a call under a new id
        // asks again.
        if let (Some(row), Some(k)) = (&old, &kept)
            && k.request == request
            && k.end == ReceiptEnd::Held
        {
            let body = KeptCall { call: header.call, request, end, receipt, answer: None, seq };
            return Ok(Batch::new().expect(key.clone(), Expected::Version(row.version())).put(Draft::of(key, KIND_CALL, header.place, &body)));
        }
        // A refusal is not kept as the act's answer. An open stage of the same request that is not
        // held (an intent written) ends with it, so that the same request may run again; any other
        // row stays as it is.
        return Ok(match (old, kept) {
            (Some(row), Some(k)) if k.request == request && is_open(k.end) => {
                Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key)
            }
            _ => Batch::new(),
        });
    }
    let expected = match (&old, &kept) {
        (Some(row), Some(k)) => {
            if k.request != request {
                return Err(Refusal::new(crate::words::CALL_ID_REUSED, "the call id was used for another request"));
            }
            if !is_open(k.end) {
                return Err(Refusal::new(super::words::ALREADY_APPLIED, "the call was applied already; its first answer stands"));
            }
            Expected::Version(row.version())
        }
        _ => Expected::Absent,
    };
    let body = KeptCall { call: header.call, request, end, receipt, answer, seq };
    Ok(Batch::new().expect(key.clone(), expected).put(Draft::of(key, KIND_CALL, header.place, &body)))
}
