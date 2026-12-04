//! The forms of the port `esign.seal`, spelt again from its offerer's published names (`esign`, NAMES at commit
//! 34b5806e, unchanged at 59b8c44b; its `seal_port.rs` and the two forms of a field from its `request_forms.rs`). Postcard, fields in this
//! order: a form here that differs from the offerer's by one field is a call that does not read. A test compares one
//! request and one answer byte for byte with the offerer's own constructor once `esign` has landed.
// NAMES[e-sign]: copied, not named: this crate cannot name `pack-e-sign`.
use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// A field's place on its page, in parts of a hundred of the page (page from 1, from its top left).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldGeometry {
    pub page: u32,
    pub x_percent: f64,
    pub y_percent: f64,
    pub width_percent: f64,
    pub height_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SealProfile {
    BaselineB,
    BaselineT,
    BaselineLt,
    BaselineLta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealVerdict {
    Passed,
    Failed,
    Indeterminate,
}

/// Active content seen in a PDF: what was found, not a certificate that nothing else is there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveContent {
    pub javascript: bool,
    pub launch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealDegradeReason {
    TimestampUnavailable,
    ValidationMaterialUnavailable,
    DocumentTimestampUnavailable,
}

/// Why the level reached is lower than the level asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealDegrade {
    pub requested: SealProfile,
    pub achieved: SealProfile,
    pub reason: SealDegradeReason,
}

/// The report on one sealed PDF: the answer of `verify`, and a part of `Sealed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unable {
    /// It may succeed later: the seal work tries again.
    Retryable { stage: String, code: String, retry_after_ms: Option<u64> },
    /// It will not succeed with these bytes and this request.
    Fatal { stage: String, code: String },
    /// The filler cannot work now (its key, its service): the seal work tries again.
    Unavailable { retry_after_ms: Option<u64> },
    /// The PDF handed in cannot be read or sealed.
    InputInvalid { code: String },
}

/// The size of one page, in thousandths of a PDF point, and its rotation in degrees (0, 90, 180, 270).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageBox {
    pub width_millipoints: u32,
    pub height_millipoints: u32,
    pub rotation: u16,
}

/// `esign.seal.inspect`: the request. The bytes of one PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.inspect`: what the filler read of the PDF's pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspected {
    pub pages: Vec<PageBox>,
    pub active_content: ActiveContent,
}

/// `esign.seal.clean`: the request. The bytes of one PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.clean`: the same PDF with its active content taken out, and what was taken out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleaned {
    pub pdf: Vec<u8>,
    pub removed: ActiveContent,
}

/// What stands in one field of the sealed copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealValue {
    Text(String),
    Checked(bool),
    /// A signature's image: PNG bytes this pack decoded and wrote again.
    SignaturePng(Vec<u8>),
}

/// One field to draw: where, what kind, and its value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealField {
    pub id: String,
    pub geometry: FieldGeometry,
    pub meta: FieldMeta,
    pub value: SealValue,
}

/// `esign.seal.seal`: the request. One frozen item of one signing request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealAnswer {
    Sealed(Sealed),
    Unable(Unable),
}

/// `esign.seal.verify`: the request. The bytes of one sealed PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyRequest {
    pub pdf: Vec<u8>,
}

/// `esign.seal.verify`: the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifyAnswer {
    Verified(Verdict),
    Unable(Unable),
}

/// `esign.seal.renew`: the request. A sealed PDF whose own format's proof is renewed at `profile`; the answer is
/// [`SealAnswer`]. The renewal is the outside format's own, never a new seal by the vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewRequest {
    pub pdf: Vec<u8>,
    pub profile: SealProfile,
}
