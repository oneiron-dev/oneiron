//! The forms of the port `esign.seal`: what its filler inspects, cleans, seals, verifies and renews, what it answers,
//! and where a field stands on its page; and the names of the kinds of `esign` ([`kinds`]). Every other crate that
//! sends or reads one names this crate: `pack-e-sign` is the publisher, and no other crate spells a type of it.
//! Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The names of the kinds `esign` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One signing request: its state, the count of its events and the hash of the last one. Ids, states and
    /// moments, no word of content.
    pub const REQUEST: Name = Name::new("esign.request");
    /// One event of a request's chain: a record of Memory's (in Memory's own table), written once. It holds what
    /// the event says: names, addresses, values, evidence. The first event's record is the request's root (the
    /// request's id is that record's id); every later one is written from it, and all go with the request.
    pub const EVENT: Name = Name::new("esign.event");
    /// The place of one event in its request's chain: keyed by the request, the event's sequence and its hash; it
    /// holds the id of the event's record and no word of it. It goes with its request.
    pub const EVENT_REF: Name = Name::new("esign.event_ref");
    /// One frozen item of a request: the hash and length of its bytes; the row uses the bytes. It goes with its
    /// request.
    pub const ITEM: Name = Name::new("esign.item");
    /// One signature image of one recipient: PNG bytes `esign` decoded and wrote again; the row uses them. It
    /// goes with its request.
    pub const SIGNATURE_IMAGE: Name = Name::new("esign.signature_image");
    /// One sealed copy of one item of a request: its hash, length and level; the row uses the sealed bytes. It
    /// goes with its request.
    pub const SEALED: Name = Name::new("esign.sealed");
    /// One link of an outsider (a recipient who names no person of the vault): the hash of the link, its recipient
    /// and how long it lives. It holds no link. It goes with its request.
    pub const LINK: Name = Name::new("esign.link");
}

/// A field's place on its page, in parts of a hundred of the page (page from 1, from its top left).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldGeometry {
    pub page: u32,
    pub x_percent: f64,
    pub y_percent: f64,
    pub width_percent: f64,
    pub height_percent: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldMeta {
    Signature,
    Initials,
    Name,
    Email,
    Date,
    Text { max_bytes: u32 },
    Checkbox,
    Select { options: Vec<String> },
}

/// The level of a sealed copy, lowest first (the PAdES baseline profiles of the old port).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SealProfile {
    BaselineB,
    BaselineT,
    BaselineLt,
    BaselineLta,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealVerdict {
    Passed,
    Failed,
    Indeterminate,
}

/// Active content seen in a PDF: what was found, not a certificate that nothing else is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveContent {
    pub javascript: bool,
    pub launch: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealDegradeReason {
    TimestampUnavailable,
    ValidationMaterialUnavailable,
    DocumentTimestampUnavailable,
}

/// Why the level reached is lower than the level asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealDegrade {
    pub requested: SealProfile,
    pub achieved: SealProfile,
    pub reason: SealDegradeReason,
}

/// The report on one sealed PDF: the answer of `verify`, and a part of `Sealed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub verdict: SealVerdict,
    /// The filler's own finding codes, carried as its word and never parsed here.
    pub reasons: Vec<String>,
    /// The lowest level any ordinary signature reached.
    pub achieved: Option<SealProfile>,
    /// Passed, with an ordinary signature that reached a level: what the seal work asks before it commits.
    pub self_verify_ok: bool,
    /// The filler's full report, kept as its word.
    pub report: Vec<u8>,
    pub active_content: ActiveContent,
}

/// Why a filler could not do what was asked. `stage` and `code` are the filler's own names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unable {
    /// It may succeed later: the seal work tries again.
    Retryable {
        stage: String,
        code: String,
        retry_after_ms: Option<u64>,
    },
    /// It will not succeed with these bytes and this request.
    Fatal { stage: String, code: String },
    /// The filler cannot work now (its key, its service): the seal work tries again.
    Unavailable { retry_after_ms: Option<u64> },
    /// The PDF handed in cannot be read or sealed.
    InputInvalid { code: String },
}

/// The size of one page, in thousandths of a PDF point, and its rotation in degrees (0, 90, 180, 270).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageBox {
    pub width_millipoints: u32,
    pub height_millipoints: u32,
    pub rotation: u16,
}

/// `esign.seal.inspect`: the request. The bytes of one PDF.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.inspect`: what the filler read of the PDF's pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspected {
    pub pages: Vec<PageBox>,
    pub active_content: ActiveContent,
}

/// `esign.seal.clean`: the request. The bytes of one PDF.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.clean`: the same PDF with its active content taken out, and what was taken out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleaned {
    pub pdf: Vec<u8>,
    pub removed: ActiveContent,
}

/// What stands in one field of the sealed copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealValue {
    Text(String),
    Checked(bool),
    /// A signature's image: PNG bytes `esign` decoded and wrote again.
    SignaturePng(Vec<u8>),
}

/// One field to draw: where, what kind, and its value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SealField {
    pub id: String,
    pub geometry: FieldGeometry,
    pub meta: FieldMeta,
    pub value: SealValue,
}

/// `esign.seal.seal`: the request. One frozen item of one signing request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SealRequest {
    /// Binds every signature of this seal to this item of this request: the same id asks for the same seal.
    pub operation: Id,
    pub profile: SealProfile,
    /// The frozen bytes, as the signers saw them.
    pub original: Vec<u8>,
    pub fields: Vec<SealField>,
    /// The evidence, one line an event, in the chain's order; drawn on pages appended after the original's.
    pub evidence_lines: Vec<String>,
    /// The hash of the last event of the request's chain.
    pub chain_head: [u8; 32],
}

/// A sealed PDF and what the filler says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    /// The sealed bytes: the original's bytes first, unchanged, then what was appended.
    pub bytes: Vec<u8>,
    pub requested: SealProfile,
    pub achieved: SealProfile,
    pub degraded: Vec<SealDegrade>,
    /// The filler's own verification of `bytes`.
    pub self_verify: Verdict,
}

/// `esign.seal.seal` and `esign.seal.renew`: the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealAnswer {
    Sealed(Sealed),
    Unable(Unable),
}

/// `esign.seal.verify`: the request. The bytes of one sealed PDF.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.verify`: the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifyAnswer {
    Verified(Verdict),
    Unable(Unable),
}

/// `esign.seal.renew`: the request. A sealed PDF whose own format's proof is renewed at `profile`; the answer is
/// [`SealAnswer`]. The renewal is the outside format's own, never a new seal by the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewRequest {
    pub pdf: Vec<u8>,
    pub profile: SealProfile,
}
