//! The forms of the pack's verbs and of its stored rows. Postcard, fields in the order written here. A write
//! answers ids, counts and states; the words of a request are answered by the read alone.
use crate::html_template::HtmlContentTemplate;
use crate::request_forms::{EsignDocument, EsignEventRow, EsignField, EsignRecipient, FieldValue, RecipientState, SignatureRow};
use crate::seal_port::SealProfile;
use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration carries them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const DRAFT_ARGS: Name = Name::new("esign.form.draft_args");
    pub const REQUEST_REF: Name = Name::new("esign.form.request_ref");
    pub const REQUEST_STATE: Name = Name::new("esign.form.request_state");
    pub const FIELDS_ARGS: Name = Name::new("esign.form.fields_args");
    pub const RECIPIENTS_ARGS: Name = Name::new("esign.form.recipients_args");
    pub const EXTEND_ARGS: Name = Name::new("esign.form.extend_args");
    pub const VOID_ARGS: Name = Name::new("esign.form.void_args");
    pub const SIGN_ARGS: Name = Name::new("esign.form.sign_args");
    pub const SIGN_OUTPUT: Name = Name::new("esign.form.sign_output");
    pub const REQUEST_SHOWN: Name = Name::new("esign.form.request_shown");
    pub const LIST_ARGS: Name = Name::new("esign.form.list_args");
    pub const LISTED: Name = Name::new("esign.form.listed");
    pub const ITEM_REF: Name = Name::new("esign.form.item_ref");
    pub const ITEM_RANGE: Name = Name::new("esign.form.item_range");
    pub const SEALED_RANGE: Name = Name::new("esign.form.sealed_range");
    pub const BYTES: Name = Name::new("esign.form.bytes");
    pub const SIGNATURE_ARGS: Name = Name::new("esign.form.signature_args");
    pub const SIGNATURE_PUT: Name = Name::new("esign.form.signature_put");
    pub const WORK_TRY: Name = Name::new("esign.form.work_try");
    pub const ARMED: Name = Name::new("esign.form.armed");
}

/// The state of a request, as a row and an answer name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Draft,
    Pending,
    /// Every needed answer is in, or one declined: the seal is owed and no sealed copy has verified yet.
    AwaitingSeal,
    Completed,
    Rejected,
    Voided,
    Expired,
    /// The seal is owed and the filler said it will not be made (the event `seal_failed` holds its code): the
    /// Owner's `esign.reseal` asks again. Added last: the states before it keep their bytes.
    SealFailed,
    /// A draft that was discarded: its row stays as a fence that holds no word of it, so that no copy of the draft
    /// another machine still holds is read or listed again. Added last.
    Discarded,
}

/// The frozen bytes of one item: a PDF as it is (the floor: it needs no template), or a template with its values,
/// which this pack writes as a PDF, the same bytes every time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Original {
    Pdf(Vec<u8>),
    Template { template: HtmlContentTemplate, values: BTreeMap<String, String> },
}

/// `esign.draft`: a new request. The caller hands the BYTES of each item and names no item: `document.items` is
/// empty, and the request's items are made here from the bytes (their hash and length). A field names its item by
/// its place in `originals`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftArgs {
    pub document: EsignDocument,
    /// The frozen bytes of each item, in order.
    // NAMES[artifacts]: an item names a file of `artifacts` by id and version, and its bytes are read with
    // `artifacts.read`, once that pack publishes its names. Until then no file is claimed.
    pub originals: Vec<Original>,
}

/// One request, by its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRef {
    pub request: Id,
}

/// What every write of a request answers, and one line of `esign.list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestState {
    pub request: Id,
    pub status: Status,
    /// How many events the request's chain holds.
    pub events: u64,
}

/// `esign.fields.place`: the fields of a draft, whole; they replace the fields placed before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldsArgs {
    pub request: Id,
    pub fields: Vec<EsignField>,
}

/// `esign.recipients.set`: the recipients of a draft, whole. A window of 0 is the vault's (`esign.window`), and has
/// no end while the vault sets none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientsArgs {
    pub request: Id,
    pub recipients: Vec<EsignRecipient>,
}

/// `esign.extend`: the pending request's window moves to this moment (seconds), and with it every recipient's
/// window not yet finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtendArgs {
    pub request: Id,
    pub expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidArgs {
    pub request: Id,
    pub reason: String,
}

/// What a signer asks, one step of the ceremony.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SignAction {
    Load,
    SaveField { field: String, value: FieldValue },
    /// The signer has seen the frozen items and their own values as they stand: [`SignArgs::shown`] says what was
    /// shown, and the review is written only when that is what the request holds.
    Review,
    /// The stated yes. [`SignArgs::next`] may name who is next.
    Complete { stated_yes: bool },
    Decline { reason: String },
}

/// `esign.sign`: the caller acts as the recipient of this id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignArgs {
    pub request: Id,
    pub recipient: String,
    pub action: SignAction,
    /// With `SignAction::Review`: what the signer was shown. Any other action hands none.
    pub shown: Option<ReviewShown>,
    /// With `SignAction::Complete`: the recipient the signer hands the turn to, where the request's order lets
    /// them (an ordered request, and one who waits). Any other action hands none.
    pub next: Option<String>,
}

/// What a signer was shown before a review, read back by the signer's own side: the hash of each frozen item's
/// bytes in the items' order (read with `esign.item.read`), the ids of this recipient's fields in the order of the
/// ids, the version of the rules whose review text was shown ([`crate::disclosure_version`]), and the hash of this
/// recipient's values as they were shown ([`crate::values_hash`] of the values `esign.read` gave).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewShown {
    pub item_sha256: Vec<[u8; 32]>,
    pub fields: Vec<String>,
    pub disclosure_version: String,
    /// Added last. A value saved between the signer's read and the review is not the value shown: the review is refused.
    pub values_sha256: [u8; 32],
}

/// `esign.signature.put`: a signature image (PNG or JPEG) of the recipient the caller acts as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureArgs {
    pub request: Id,
    pub recipient: String,
    pub image: Vec<u8>,
}

/// The reference a signature field's value names the image by (`FieldValue::Signature { image_ref }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignaturePut {
    pub image_ref: String,
}

/// Where the ceremony stands after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// The step landed; the signer goes on.
    Page,
    /// The recipient answered, or the request was declined: the seal is owed.
    AwaitingSeal,
    /// A completion without the stated yes: no signature was written. When it was the signer's first act, the
    /// evidence of their access ("viewed", or "access_verified" for an agent) was.
    StatedYesRequired,
    /// No review stands over what would be signed: no signature was written (the evidence of access as above).
    ReviewRequired,
    /// The request ended (completed, rejected, voided, expired): no edit and no sign act; the state says which.
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignOutput {
    pub state: RequestState,
    pub step: Step,
}

/// One sealed copy, as `esign.read` lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedShown {
    pub item: u32,
    /// The sequence of the event that sealed it: a reseal adds a copy with a later one.
    pub event: u64,
    pub hash: [u8; 32],
    pub len: u64,
    pub achieved: SealProfile,
    /// The copy seals a declined request.
    pub rejected: bool,
}

/// A fork of a request's chain, as `esign.read` shows it: two machines each appended at one place, and every
/// event of both is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForkShown {
    /// The word every act that would extend the chain is refused with while the fork stands (`esign.chain_forked`).
    pub word: String,
    /// Every event past the part the branches share, in the order of the sequences. Each names the hash of the
    /// event before it, which tells the branches apart.
    pub events: Vec<EsignEventRow>,
}

/// `esign.read`: the request whole, for a reader of its place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestShown {
    pub state: RequestState,
    pub document: EsignDocument,
    /// Each recipient's id and state, in the order of the ids.
    pub recipients: Vec<(String, RecipientState)>,
    /// One current value per field.
    pub values: Vec<SignatureRow>,
    pub events: Vec<EsignEventRow>,
    pub sealed: Vec<SealedShown>,
    /// Added last. None: one chain. With a fork, everything above is of the part the branches share (a void among
    /// the branches ends the request on all of them), and the branches are here.
    pub fork: Option<ForkShown>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub requests: Vec<RequestState>,
}

/// One sealed copy of one item of a request (`esign.verify`): the copy its `event` sealed, or the newest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRef {
    pub request: Id,
    pub item: u32,
    pub event: Option<u64>,
}

/// `esign.item.read`: a stretch of one frozen item, as the signers see it; the answer is the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRange {
    pub request: Id,
    pub item: u32,
    pub from: u64,
    pub len: u64,
}

/// `esign.sealed.read`: a stretch of one sealed copy; the answer is the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedRange {
    pub request: Id,
    pub item: u32,
    /// The copy this event sealed; none: the newest.
    pub event: Option<u64>,
    pub from: u64,
    pub len: u64,
}

/// The stored row of a request (kind `esign.request`): ids, states and moments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    pub status: Status,
    pub events: u64,
    /// The hash of the last event of the chain.
    pub head: [u8; 32],
    /// Who drafted it.
    pub drafted_by: Id,
    /// The hash of each item's frozen bytes, fixed at the send; empty before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<[u8; 32]>,
}

/// The stored row of one event's place in its request's chain (kind `esign.event_ref`): the id of the record of
/// Memory's that holds the event. The row's key is the request, the event's sequence and its hash; no word of the
/// event is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRef {
    pub record: Id,
}

/// The stored row of one frozen item (kind `esign.item`); the row uses the item's bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRow {
    /// The hash of the whole bytes.
    pub hash: [u8; 32],
    pub len: u64,
    /// The hash of each staged part, in order, where the bytes are kept in more than one (every part but the last
    /// is one full part long); empty where the whole is one part, whose hash is `hash`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<[u8; 32]>,
}

/// The stored row of one link of an outsider (kind `esign.link`): the hash of the link, never the link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRow {
    pub recipient: String,
    /// The hash of the link under the purpose `esign.link_hash`.
    pub hash: [u8; 32],
    /// The moment the link was made, in seconds.
    pub made_at: u64,
    /// When the link stops signing, and its cap end where the request's rules set one (`link_lifetime`).
    pub hard_expires_at: u64,
    pub cap_expires_at: Option<u64>,
    pub revoked: bool,
}

/// The stored row of one sealed copy (kind `esign.sealed`); the row uses the sealed bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedRow {
    pub item: u32,
    pub event: u64,
    pub hash: [u8; 32],
    pub len: u64,
    pub achieved: SealProfile,
    pub rejected: bool,
    /// The sealed bytes' staged parts, as an item's row names its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<[u8; 32]>,
}
