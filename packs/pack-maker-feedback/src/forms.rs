//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and
//! the output bytes of each verb, encoded with postcard, the fields in the order written. The core never reads
//! them; their names in the declaration are [`names`]. A write answers ids, counts and states, never words.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("feedback.form.nothing");
    pub const ISSUE_REF: Name = Name::new("feedback.form.issue_ref");
    pub const PREVIEW_ARGS: Name = Name::new("feedback.form.preview_args");
    pub const ROUTED: Name = Name::new("feedback.form.routed");
    pub const PREVIEWED: Name = Name::new("feedback.form.previewed");
    pub const BUNDLE_REF: Name = Name::new("feedback.form.bundle_ref");
    pub const BUNDLE_SEEN: Name = Name::new("feedback.form.bundle_seen");
    pub const SENT_REF: Name = Name::new("feedback.form.sent_ref");
    pub const SEND_ARGS: Name = Name::new("feedback.form.send_args");
    pub const RETRY_ARGS: Name = Name::new("feedback.form.retry_args");
    pub const DELIVERY_MOVED: Name = Name::new("feedback.form.delivery_moved");
    /// The core's own form of an outcome (`core_pack_api::OutcomeTold`).
    pub const OUTCOME_TOLD: Name = Name::new("feedback.form.outcome_told");
    pub const EXPORTED: Name = Name::new("feedback.form.exported");
    pub const INTERVIEW_OPEN: Name = Name::new("feedback.form.interview_open");
    pub const INTERVIEW_SUBMIT: Name = Name::new("feedback.form.interview_submit");
    pub const INTERVIEW_REF: Name = Name::new("feedback.form.interview_ref");
    pub const INTERVIEW_SETTLE: Name = Name::new("feedback.form.interview_settle");
    pub const INTERVIEW_MOVED: Name = Name::new("feedback.form.interview_moved");
    pub const MAKER_BIND: Name = Name::new("feedback.form.maker_bind");
    pub const MAKER_REF: Name = Name::new("feedback.form.maker_ref");
    pub const MAKER_MOVED: Name = Name::new("feedback.form.maker_moved");
    pub const TAKE_ARGS: Name = Name::new("feedback.form.take_args");
    pub const TAKEN: Name = Name::new("feedback.form.taken");
    pub const LIST_ARGS: Name = Name::new("feedback.form.list_args");
    pub const ARRIVED: Name = Name::new("feedback.form.arrived");
    pub const SENT: Name = Name::new("feedback.form.sent");
    /// The core's own form of a stretch of heard changes (`core_pack_api::HeardChanges`).
    pub const HEARD: Name = Name::new("feedback.form.heard");
    /// The contract's request frame and far answer, as the port's forms.
    pub const REQUEST_FRAME: Name = Name::new("feedback.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("feedback.form.far_answer");
}

/// A verb that takes nothing but its frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Nothing {}

/// `feedback.route`: the issue (self-heal's id of it), at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRef {
    pub issue: Id,
}

/// `feedback.preview`: the issue, and the bundle's category by its wire word (`bug`, `papercut`, `confusion`,
/// `feature-wish`). The note and the proposed fix are read from the issue; the maker from where its subject came
/// from, never from the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewArgs {
    pub issue: Id,
    pub category: String,
}

/// Where a report about an issue goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteSeen {
    /// The owner made the thing, or its origin names no one maker: the report stays in the vault.
    Local,
    /// The thing came from one maker. `bound`: an address stands for that maker.
    Maker { maker: Id, hub: Id, bound: bool },
}

/// What `feedback.route` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routed {
    pub issue: Id,
    pub route: RouteSeen,
}

/// Whether the filter read the bytes of a preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterState {
    /// The tag slot marked the names and they were taken out.
    Filtered,
    /// The filter could not run: the bytes are as written, and the preview says so. Nothing leaves without the yes.
    NotFiltered,
}

/// What `feedback.preview` answers: the bundle it kept, the digest of its bytes and their length. No word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Previewed {
    pub bundle: Id,
    pub maker: Id,
    /// The digest of the exact bytes: lower-case hex. A send names it.
    pub digest: String,
    pub bytes: u64,
    pub filter: FilterState,
}

/// `feedback.bundle.read`, `feedback.bundle.drop`: one bundle, by its record's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleRef {
    pub bundle: Id,
}

/// The state of one send, as the pack's own row holds it. A row that names no send yet is `Previewed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryState {
    /// Kept and shown; no send was asked for yet.
    Previewed,
    /// Closed without a send.
    Dropped,
    /// A send was journalled; its outcome is not told yet.
    Going,
    /// The maker's host answered and took it.
    Sent,
    /// No answer, or an answer that proves nothing. It is never sent again by itself.
    Uncertain,
    /// The maker's host refused it. `feedback.retry` is a new act.
    NotDelivered,
    /// Retired before it left: its switch went off, or a row it froze was erased.
    Retired,
}

/// What `feedback.bundle.read` answers: the exact bytes a send carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleSeen {
    pub bundle: Id,
    pub issue: Id,
    pub maker: Id,
    /// The bundle's encoding token (`oneiron.feedback.bundle.v1` or `.v2`).
    pub encoding: String,
    pub digest: String,
    pub bytes: Vec<u8>,
    pub filter: FilterState,
    pub state: DeliveryState,
}

/// `feedback.send`: the bundle and the digest of the bytes the caller was shown. Another digest is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendArgs {
    pub bundle: Id,
    pub digest: String,
}

/// `feedback.retry`: the same, and whether an Owner sends again a send whose outcome stayed unknown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryArgs {
    pub bundle: Id,
    pub digest: String,
    pub outcome_unknown: bool,
}

/// What a write that moves a send answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryMoved {
    pub bundle: Id,
    pub state: DeliveryState,
    /// How many sends were journalled for it so far, this one included.
    pub sends: u32,
}

/// What the job `feedback.export` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Exported {
    /// Batches frozen and journalled in this act, one for each maker.
    pub batches: u32,
    /// Frozen batches retired (the switch went off, or a row they froze is gone).
    pub retired: u32,
    /// Rows left out because their world is private (counts are still carried).
    pub withheld_private: u32,
}

/// `feedback.interview.open`: the maker the digest is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewOpen {
    pub maker: Id,
}

/// `feedback.interview.submit`: the digest's text as the person edited it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewSubmit {
    pub interview: Id,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewRef {
    pub interview: Id,
}

/// `feedback.interview.settle`: the person's yes to the digest whose bytes have this digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewSettle {
    pub interview: Id,
    pub digest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterviewState {
    Open,
    Submitted,
    Settled,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewMoved {
    pub interview: Id,
    pub state: InterviewState,
    /// The digest of the text as it stands; empty while there is none.
    pub digest: String,
}

/// `feedback.maker.bind`: where a maker is reached. `host` is a bare host with an optional port; `path` a plain
/// path that starts with `/`; `login` the handle of a token an Owner put by the core's own verb, or none;
/// `encrypted`: whether the address is reached over an encrypted connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakerBind {
    pub maker: Id,
    pub host: String,
    pub path: String,
    pub login: Option<Id>,
    pub encrypted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakerRef {
    pub maker: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakerMoved {
    pub maker: Id,
    pub bound: bool,
}

/// `feedback.take`: a plain note (with an optional category of the closed list), or an encoded bundle with its
/// encoding token; and the sender's address as 16 bytes (IPv4 mapped into IPv6) when the host knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeArgs {
    pub note: Option<String>,
    pub category: Option<String>,
    pub bundle: Option<Vec<u8>>,
    pub encoding: Option<String>,
    pub sender: Option<[u8; 16]>,
}

/// What `feedback.take` answers. Nothing of the vault and no word of the note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub arrived: Id,
}

/// `feedback.arrived.list`, `feedback.sent.list`: how many of the newest; none: one page of 256.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ListArgs {
    pub count: Option<u32>,
}

/// How something came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrivedHow {
    Note,
    Bundle,
}

/// One thing that came in, as `feedback.arrived.list` gives it (the stored form of `feedback.arrived` too).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrivedSeen {
    pub arrived: Id,
    pub how: ArrivedHow,
    /// The digest of the bytes that came in: lower-case hex.
    pub digest: String,
    /// The note's text, or the note inside the bundle; empty when the bundle carries none.
    pub text: String,
    /// The category by its wire word, when one was named.
    pub category: Option<String>,
    pub at: Moment,
}

/// What kind of row a send carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SentWhat {
    Bundle,
    Batch,
    Interview,
}

/// One send, as `feedback.sent.list` gives it. No word of what was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentSeen {
    pub row: Id,
    pub what: SentWhat,
    pub maker: Id,
    pub digest: String,
    pub state: DeliveryState,
    pub sends: u32,
    pub at: Moment,
}
