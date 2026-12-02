//! The pack's forms: its rows, and the arguments and outputs of its verbs (inside the core's frame), encoded with
//! postcard. A source or a message is named by the bytes of its stored row key; a batch by its id.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("share.form.nothing");
    pub const ASSEMBLED: Name = Name::new("share.form.assembled");
    pub const BATCH_REF: Name = Name::new("share.form.batch_ref");
    pub const PREVIEW: Name = Name::new("share.form.preview");
    pub const DROP_ARGS: Name = Name::new("share.form.drop_args");
    pub const REDACT_ARGS: Name = Name::new("share.form.redact_args");
    pub const WITHDRAW_ARGS: Name = Name::new("share.form.withdraw_args");
    pub const BATCH_STATE: Name = Name::new("share.form.batch_state");
    pub const STATUS: Name = Name::new("share.form.status");
    /// The contract's own form: `core_pack_api::OutcomeTold`.
    pub const OUTCOME_TOLD: Name = Name::new("share.form.outcome_told");
    /// The contract's own forms of a request and its answer: `core_pack_api::RequestFrame`, `FarAnswer`.
    pub const REQUEST_FRAME: Name = Name::new("share.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("share.form.far_answer");
}

/// Where a batch stands. Order of the variants is the stored form: add only at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatchState {
    /// Assembled; the send is held for the window. An Admin may take things out.
    InPreview,
    /// An Admin skipped the month: the held send was withdrawn and the pieces purged.
    Skipped,
    /// `share.on` went off, or a purge, while it was in preview: nothing leaves.
    Retired,
    /// The send was journalled; its outcome is not told yet.
    Going,
    /// The intake's answer proved the send.
    Sent,
    /// The send's outcome is not known; it is looked up, never sent again blindly.
    Uncertain,
    /// Withdrawn after the send: the intake's own answer, its signature checked, proved "removed" for every code of
    /// the pending withdrawal. Never on the journal's admission (the core's check of a published key's signature is
    /// need SHARE-SEAL: no batch reaches this state today).
    Withdrawn,
}

/// Why a source or a message is not in the batch. Order is the stored form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// The world is private.
    PrivateWorld,
    /// The conversation has more than one writer in its world.
    NotOneWriter,
    /// Something in it is hidden or imported.
    HiddenOrImported,
    /// Talk off the record.
    OffTheRecord,
    /// The person left (`share.member.out`): their own messages and their one-on-one chats give nothing.
    PersonOut,
    /// The tag model marked what identifies a person here: the span is removed.
    Identifies,
    /// An Admin took it out (`share.drop`).
    TakenOutByAdmin,
    /// An Admin removed more (`share.redact`).
    RedactedByAdmin,
    /// The source was deleted or erased before the send.
    SourceGone,
}

/// One removal, with its reason: a whole source, one message of it, or a span of one message's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    /// The stored key of the source (a conversation or a run).
    pub source: Vec<u8>,
    /// The stored key of the message, when one message of the source is removed.
    pub message: Option<Vec<u8>>,
    /// The span of the message's text, in bytes, when only a span is removed.
    pub span: Option<Span>,
    pub reason: Reason,
}

/// A stretch of a text, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: u32,
    pub len: u32,
}

/// `share.batch`: one month. Holds keys and reasons, never a word of talk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchRow {
    /// The month, as `YYYY-MM`.
    pub month: String,
    pub state: BatchState,
    /// The stored keys of the sources selected, in the order they were judged.
    pub sources: Vec<Vec<u8>>,
    /// Every removal with its reason.
    pub removals: Vec<Removal>,
    /// The batch's staged pieces: only these may be sent. A drop or a redaction takes the pieces it touches out in
    /// the same act, so no send uses a piece that holds what was removed.
    pub pieces: Vec<StagedPiece>,
    pub assembled_at: Moment,
    /// The moment the held send goes, fixed when the batch is assembled (the window as it stood then): the preview
    /// shows it; a later change of `share.preview.days` applies to later batches. The Gate's own deadline of the
    /// held act is not readable by a pack yet (SHARE-DELAY-WINDOW).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends_at: Option<Moment>,
    /// The held act of the send, while it waits.
    pub held_send: Option<Id>,
    /// The intake's own id for the batch, kept from the answer that proved the send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intake_batch: Option<String>,
    /// The ONE pending withdrawal after the send, keyed to the codes it affects: work until the intake's checked
    /// "removed"; a failure leaves it pending; a second call on the same codes joins it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawal: Option<PendingWithdrawal>,
    /// The stored keys of pieces taken out of the batch that STILL STAND: the batch no longer lists them, so no
    /// send takes them, and the job's next act deletes each with the core's `memory.delete_own` (an Admin's act may
    /// not delete a record the job wrote; need SHARE-PIECE-PURGE). Empty once every piece taken out is gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purge_owed: Vec<Vec<u8>>,
}

/// One staged piece, as the home-only batch row knows it: the stored key of its `share.piece` record (Memory's, which
/// holds the text and names its source by lineage), its source and its messages with the length of each text. The
/// piece record itself holds no source's or message's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedPiece {
    pub piece: Vec<u8>,
    pub source: Vec<u8>,
    pub messages: Vec<StagedMessage>,
}

/// One message of a staged piece: its stored key and the length of its text in bytes, the bounds a redaction is
/// judged against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedMessage {
    pub message: Vec<u8>,
    pub len: u32,
}

/// A withdrawal after the send: the codes it names, the act of its latest request, and whether that act failed (a
/// failed one is asked again under the same codes by the next call).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingWithdrawal {
    pub codes: Vec<String>,
    pub act: Id,
    pub failed: bool,
}

/// `share.code`: the opaque code a later withdrawal names a piece by. The raw ids stay in the vault. Its key begins
/// with the batch's stored id (`body::code_prefix`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRow {
    pub batch: Id,
    pub piece: Vec<u8>,
    /// The stored key of the piece's source: the home-only map from a source to its codes, by which a withdrawal
    /// after the send names only that source's pieces. A key, no content; the row stays on the home machine.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source: Vec<u8>,
    /// The code, as the intake knows it. Made with a key of the vault (need G5: SHARE-G5).
    pub code: String,
}

/// The state of one piece at the intake, as only a signed receipt moves it. Order is the stored form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReceiptState {
    /// Quarantine: "accepted" is not "stored".
    Accepted,
    Stored,
    /// Final for that code.
    Rejected,
    /// Final for that code.
    Conflict,
    /// Our signed "removed": a withdrawal is intent until this.
    Removed,
    /// The intake holds nothing: the piece goes again from its start; never stands in for "removed".
    Unknown,
    /// The intake's filter of its own passed it.
    Eligible,
    /// The intake's filter of its own refused it (a reason).
    Refused,
    /// Final for that code.
    InvalidSubmission,
    /// A withdrawal reached the intake; "removed" is still to come.
    RemovalPending,
}

impl ReceiptState {
    /// Final for the piece's code: the piece is never sent again (old FIX 7414).
    pub fn is_final(self) -> bool {
        matches!(self, ReceiptState::Rejected | ReceiptState::Conflict | ReceiptState::InvalidSubmission | ReceiptState::Removed)
    }
}

/// `share.receipt`: the intake's signed answer for one piece.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptRow {
    pub batch: Id,
    pub code: String,
    pub state: ReceiptState,
    /// The id of the intake's receipt key that signed it.
    pub signed_by: String,
    /// The moment the intake signed, as it states it (data, not proof of anything but order between its receipts).
    pub at: u64,
    /// The intake's revision of the piece's state: only a strictly newer one moves it.
    pub revision: u64,
    /// The reason a rejected or refused state carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Once the intake signed the piece final (old FIX 7414), its code is never uploaded again, whatever a later
    /// receipt moves its state to: a fence apart from the receipts' order.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fenced: bool,
}

/// `share.form.assembled`: what one tick of the job did. Counts and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assembled {
    /// The batch written, or none (off, no filter, or a batch already in preview).
    pub batch: Option<Id>,
    pub sources: u32,
    pub removals: u32,
    pub pieces: u32,
    /// The receipt word it ended in (`share.assembled`, `share.withheld_no_filter`, ...).
    pub word: Name,
}

/// `share.form.batch_ref`: names one batch. The input of `share.send`, `share.skip`, `share.preview`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchRef {
    pub batch: Id,
}

/// `share.form.preview`: the batch with every removal and its reason in place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub batch: Id,
    pub month: String,
    pub state: BatchState,
    pub sources: Vec<Vec<u8>>,
    pub removals: Vec<Removal>,
    /// When the window ends and the batch sends itself.
    pub sends_at: Option<Moment>,
}

/// `share.form.drop_args`: a message (or, with no message, the whole source) to take out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropArgs {
    pub batch: Id,
    pub source: Vec<u8>,
    pub message: Option<Vec<u8>>,
}

/// `share.form.redact_args`: a span of one message's text to remove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactArgs {
    pub batch: Id,
    pub source: Vec<u8>,
    pub message: Vec<u8>,
    pub span: Span,
}

/// `share.form.withdraw_args`: the batch, and the sources to withdraw (none: the whole batch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawArgs {
    pub batch: Id,
    pub sources: Vec<Vec<u8>>,
}

/// `share.form.batch_state`: the answer of a write on a batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchStateSeen {
    pub batch: Id,
    pub state: BatchState,
    pub removals: u32,
}

/// `share.form.status`: what any person in the vault sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub on: bool,
    /// The line members see, when it is on.
    pub line: Option<String>,
    /// Whether each person may leave on their own (`share.member.may_leave`).
    pub member_may_leave: bool,
    /// Who set training on, as the vault's own rows say it: the signers of the act(s) that decided `share.on`
    /// (the core's `setting_origin`). Empty where no signed act decided it: the line then names nobody.
    pub set_by: Vec<core_pack_api::decls::grant::Holder>,
}
