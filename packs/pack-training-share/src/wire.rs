// PORTED FROM crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs @ fc850abbb26
//! The intake's wire: its requests as frames of the declared table, and its answers read in the intake's own JSON.
//! The shapes are the old contract's (`PieceBatchV1`, `PieceReceiptAskV1`, `PieceReceiptPageV1`, `PieceStateV1`,
//! `PieceErrorV1`, `TrainingKeysV1`), with the same names and the same strictness (`deny_unknown_fields`). No request
//! carries a login, a cookie, an account, an install's key or a vault's id; the install check is never sent.
//! A batch's piece entries (facts pages, sealed ranges, a final) are not built: they wait for SHARE-SEAL.

use crate::cut::SizeRefusal;
use crate::forms::{ReceiptRow, ReceiptState};
use crate::intake;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::RequestFrame;
use serde::{Deserialize, Serialize};

/// The wire's version.
pub const WIRE_VERSION: u32 = 1;
/// The intake's refusal "split required" (a 413): its bounds come with it.
pub const ERROR_SPLIT_REQUIRED: &str = "split_required";

/// `GET /feedback/training/v1/keys`: the intake's public descriptor. Every field is text; Secret reads the keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingKeys {
    pub generation: u64,
    pub recipient: String,
    pub recipient_blake3: String,
    pub receipt_keys: Vec<String>,
}

/// The JSON part of a `POST /feedback/training/v1/batches`. This build sends withdrawals alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRequest {
    pub version: u32,
    /// The piece windows: none until SHARE-SEAL.
    pub pieces: Vec<serde_json::Value>,
    pub withdrawals: Vec<Withdrawal>,
    /// The intake's optional install check: never sent.
    pub install_check: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Withdrawal {
    pub code: String,
}

/// The answer to a batch: one result per entry, the pieces first, then the withdrawals, in request order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchResult {
    pub results: Vec<EntryResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryResult {
    pub code: String,
    pub outcome: EntryOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryOutcome {
    /// Taken; the intake signed where the piece now stands.
    Receipt { duplicate: bool, receipt: SignedReceipt },
    /// An unsigned refusal of this entry alone: it changes nothing at the intake.
    Refused { error: String, retry_after_secs: Option<u64> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedReceipt {
    pub body: ReceiptBody,
    /// 128 hex, by the intake's current receipt key or the one before it. Checked by the core (SHARE-SEAL).
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptBody {
    pub code: String,
    pub revision: u64,
    pub state: PieceState,
    /// Unix seconds.
    pub at: u64,
}

/// Where a piece stands at the intake, tagged as the intake writes it: a state with no fields is its name alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PieceState {
    /// Part of a resumed upload; the cursor belongs to the old transport and is read, not kept.
    Uploading { cursor: serde_json::Value },
    Accepted,
    Rejected { reason: String },
    Conflict,
    InvalidSubmission,
    Eligible,
    Refused { reason: String },
    RemovalPending,
    Removed,
    Unknown,
}

/// The body of a `POST /feedback/training/v1/receipts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptAsk {
    pub codes: Vec<ReceiptCursorAsk>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptCursorAsk {
    pub code: String,
    /// Only receipts past this revision; 0 for all.
    pub after_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptPage {
    pub entries: Vec<ReceiptEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptEntry {
    pub code: String,
    pub receipts: Vec<SignedReceipt>,
    pub more: bool,
}

/// The body of a refused request (a 413, a 429, a 503).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorAnswer {
    pub error: ErrorBody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorBody {
    pub code: String,
    pub bound: Option<String>,
    pub dimension: Option<String>,
    pub retry_after_secs: Option<u64>,
    pub bounds: Option<Bounds>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub max_request_bytes: u64,
    pub max_part_bytes: u64,
    pub max_items_per_page: u64,
    pub max_pieces_per_batch: u64,
}

/// A request of the declared table, with no login.
fn frame(method: &str, path: &str, body: Vec<u8>) -> RequestFrame {
    let headers = if body.is_empty() { Vec::new() } else { vec![("content-type".into(), "application/json".into())] };
    RequestFrame { host: intake::HOST.into(), method: method.into(), path: path.into(), headers, body, ..RequestFrame::default() }
}

/// `GET /feedback/training/v1/keys`.
pub fn keys_request() -> RequestFrame {
    frame("GET", intake::KEYS_PATH, Vec::new())
}

/// `POST /feedback/training/v1/receipts` for the codes, each past the revision held.
pub fn receipts_request(codes: &[(String, u64)]) -> RequestFrame {
    let ask = ReceiptAsk { codes: codes.iter().map(|(code, after)| ReceiptCursorAsk { code: code.clone(), after_revision: *after }).collect() };
    frame("POST", intake::RECEIPTS_PATH, serde_json::to_vec(&ask).expect("plain data"))
}

/// The length of a code in lower-case hex (the old contract's `DIGEST_HEX`).
pub const CODE_HEX: usize = 64;

/// `chars` lower-case hex characters (the old contract's `check_hex`): the core's checker.
fn is_hex(text: &str, chars: usize) -> bool {
    core_pack_api::base::hex::is_lower_hex(text, Some(chars))
}

/// Whether the codes of one request are what the intake takes, as old
/// `crates/oneiron-vault-contract/src/lib/conversation_training/piece_check.rs` checks a batch's withdrawals: each 64
/// lower-case hex characters, none named twice.
pub fn codes_are_valid(codes: &[String]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    codes.iter().all(|c| is_hex(c, CODE_HEX) && seen.insert(c.as_str()))
}

/// The descriptor's shape as the old contract checks it (`TrainingKeysV1::validate`): `recipient_blake3` 64 hex, a
/// recipient, the current receipt key and at most the one before it. Whether the keys are keys is Secret's (SHARE-SEAL).
pub fn keys_are_valid(keys: &TrainingKeys) -> bool {
    is_hex(&keys.recipient_blake3, CODE_HEX) && !keys.recipient.is_empty() && matches!(keys.receipt_keys.len(), 1 | 2) && keys.receipt_keys.iter().all(|k| !k.is_empty())
}

/// A receipt page's shape as the old contract checks it (`PieceReceiptPageV1::validate`): every code 64 hex and
/// answered once, every receipt about its entry's code with a 128-hex signature, each entry's receipts rising by
/// revision. Whether the signature is the intake's is Secret's (SHARE-SEAL): a page of the right shape proves nothing.
pub fn page_is_valid(page: &ReceiptPage) -> bool {
    let mut codes = std::collections::BTreeSet::new();
    page.entries.iter().all(|entry| {
        is_hex(&entry.code, CODE_HEX)
            && codes.insert(entry.code.as_str())
            && entry.receipts.iter().all(|r| r.body.code == entry.code && is_hex(&r.signature, 2 * CODE_HEX))
            && entry.receipts.windows(2).all(|w| w[0].body.revision < w[1].body.revision)
    })
}

/// The multipart boundary of a batch: drawn from the act, so a repeat of the act sends the same bytes.
pub fn boundary(act: &Id) -> String {
    act.to_hex()
}

/// `POST /feedback/training/v1/batches` naming codes for removal: one multipart part, `batch`, holding the JSON. The
/// send asks no look-up (its reading would need a checked signature, SHARE-SEAL, and a body, SHARE-LOOKUP-BODY): an
/// unknown outcome goes to the Owner.
pub fn withdrawals_request(act: &Id, codes: &[String]) -> RequestFrame {
    let batch = BatchRequest { version: WIRE_VERSION, pieces: Vec::new(), withdrawals: codes.iter().map(|code| Withdrawal { code: code.clone() }).collect(), install_check: None };
    let json = serde_json::to_vec(&batch).expect("plain data");
    let b = boundary(act);
    let mut body = format!("--{b}\r\nContent-Disposition: form-data; name=\"batch\"\r\nContent-Type: application/json\r\n\r\n").into_bytes();
    body.extend_from_slice(&json);
    body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
    RequestFrame { headers: vec![("content-type".into(), format!("multipart/form-data; boundary={b}"))], ..frame("POST", intake::BATCHES_PATH, body) }
}

/// A receipt's state as this pack keeps it, with the reason a rejected or refused state carries. `None`: an
/// uploading state, which belongs to the old transport and moves nothing here.
pub fn receipt_state(state: &PieceState) -> Option<(ReceiptState, Option<String>)> {
    Some(match state {
        PieceState::Uploading { .. } => return None,
        PieceState::Accepted => (ReceiptState::Accepted, None),
        PieceState::Rejected { reason } => (ReceiptState::Rejected, Some(reason.clone())),
        PieceState::Conflict => (ReceiptState::Conflict, None),
        PieceState::InvalidSubmission => (ReceiptState::InvalidSubmission, None),
        PieceState::Eligible => (ReceiptState::Eligible, None),
        PieceState::Refused { reason } => (ReceiptState::Refused, Some(reason.clone())),
        PieceState::RemovalPending => (ReceiptState::RemovalPending, None),
        PieceState::Removed => (ReceiptState::Removed, None),
        PieceState::Unknown => (ReceiptState::Unknown, None),
    })
}

/// A signed receipt as a row of `share.receipt`, once the core has checked its signature (SHARE-SEAL).
pub fn receipt_row(batch: Id, receipt: &SignedReceipt, signed_by: &str) -> Option<ReceiptRow> {
    let (state, reason) = receipt_state(&receipt.body.state)?;
    Some(ReceiptRow { batch, code: receipt.body.code.clone(), state, signed_by: signed_by.into(), at: receipt.body.at, revision: receipt.body.revision, reason, fenced: false })
}

/// What a refused request taught of the intake's bounds (`split_required`, a 413).
pub fn size_refusal(body: &ErrorBody) -> Option<SizeRefusal> {
    (body.code == ERROR_SPLIT_REQUIRED).then(|| SizeRefusal {
        max_request_bytes: body.bounds.as_ref().map(|b| b.max_request_bytes),
        max_part_bytes: body.bounds.as_ref().map(|b| b.max_part_bytes),
        max_items_per_page: body.bounds.as_ref().map(|b| b.max_items_per_page),
        max_pieces_per_request: body.bounds.as_ref().map(|b| b.max_pieces_per_batch),
        dimension: body.dimension.clone(),
    })
}
