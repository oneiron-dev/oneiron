//! The pack's forms (postcard, fields in the order written), its two stored rows, and the forms of the packs it
//! leans on, copied field by field from their published names (a pack's crate cannot name another's).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NAME_ARGS: Name = Name::new("trust.form.name_args");
    pub const ACCEPT_ARGS: Name = Name::new("trust.form.accept_args");
    pub const RELATION_REF: Name = Name::new("trust.form.relation_ref");
    pub const RELATION_ANSWER: Name = Name::new("trust.form.relation_answer");
    pub const NOTHING: Name = Name::new("trust.form.nothing");
    pub const RELATIONS: Name = Name::new("trust.form.relations");
    pub const PROPOSE_ARGS: Name = Name::new("trust.form.propose_args");
    pub const PROPOSED: Name = Name::new("trust.form.proposed");
    pub const NOTICE_ANSWER: Name = Name::new("trust.form.notice_answer");
    pub const HEARD_COUNT: Name = Name::new("trust.form.heard_count");
}

/// `trust.name`: the contact (a contact of Memory, or a person of the vault, by id) and the reach the two agreed:
/// a `channels.thread` row (the platform and the address are that row's). Called at the person's own place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameArgs {
    pub contact: Id,
    pub thread: RowKey,
}

/// `trust.accept`: the relation and the exact version the contact was shown, and their own word that they are an
/// adult.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub relation: RowKey,
    pub version: u32,
    pub adult: bool,
}

/// `trust.end`: the relation to end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationRef {
    pub relation: RowKey,
}

/// What `trust.name`, `trust.accept` and `trust.end` answer: ids and a state, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationAnswer {
    pub relation: RowKey,
    pub version: u32,
    pub state: RelationState,
}

/// `trust.list` (input `trust.form.nothing`, the unit `()`): the caller's own relations at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relations {
    pub relations: Vec<(RowKey, Relation)>,
}

/// `trust.propose`: the text an agent with the person would show, and the row it comes from. The pack hands it to
/// `egress.judge` and keeps it nowhere; it hands in no verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeArgs {
    pub text: String,
    pub about: Option<RowKey>,
}

/// What `trust.propose` answers: the policy's word and the `egress.help` row it wrote, if any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub word: Name,
    pub help: Option<RowKey>,
}

/// What `trust.notify` and `trust.settle` answer: the notice and its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeAnswer {
    pub notice: RowKey,
    pub state: NoticeState,
}

/// The stored row of `trust.relation`, at the person's place. Written in the stored form by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    pub person: Id,
    pub contact: Id,
    /// The `channels.thread` row the two agreed; a new one is a new version and needs a new acceptance.
    pub thread: RowKey,
    pub version: u32,
    pub state: RelationState,
    /// Who ended it, once ended.
    pub ended_by: Option<Party>,
    pub changed_at: Moment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelationState {
    /// Named by the person; the contact has not accepted this version.
    Named,
    /// The contact accepted this version and said they are an adult.
    Live,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Party {
    Person,
    Contact,
}

/// The stored row of `trust.notice`: refs and a state; no text field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub relation: RowKey,
    pub version: u32,
    /// The `egress.help` row it rests on.
    pub help: RowKey,
    pub state: NoticeState,
    /// The `channels.delivery` row of its send, once `channels.send` answered.
    pub delivery: Option<RowKey>,
    pub changed_at: Moment,
    /// The turn its fixed words were posted as (the key `channels.read` finds the delivery by).
    pub turn: Option<RowKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeState {
    Staged,
    Going,
    Sent,
    Uncertain,
    NotDelivered,
    Withdrawn,
}

impl NoticeState {
    /// A notice in this state stands for its naming: another route to help makes no second one.
    pub fn is_pending(self) -> bool {
        matches!(self, NoticeState::Staged | NoticeState::Going | NoticeState::Uncertain | NoticeState::NotDelivered)
    }
}

// ---- egress-policy (shared/names/egress-policy.md) ----

/// `egress.help`'s stored form, read with `read_in_form`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpRow {
    pub act: Id,
    pub rule: String,
    pub tier: Tier,
    pub person: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tier {
    Concern,
    Imminent,
}

/// `egress.form.judge_args`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    pub text: String,
    pub about: Option<RowKey>,
}

/// `egress.form.verdict`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub word: Name,
    pub rule: Option<String>,
    pub deliver: bool,
    pub matched: Vec<String>,
    pub not_judged: Vec<String>,
    pub help: Option<RowKey>,
}

// ---- channels (shared/names/channels.md) ----

/// `channels.form.send_args`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendArgs {
    pub word: String,
    pub thread: RowKey,
    pub turn: RowKey,
    pub about: Option<RowKey>,
    pub mark: Option<String>,
    pub take_back: bool,
}

/// `channels.form.sent`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub delivery: RowKey,
    pub state: DeliveryState,
    pub service_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryState {
    Waiting,
    Sending,
    Delivered,
    Failed,
    Unknown,
    Cancelled,
    Held,
    Suppressed,
}

/// `channels.delivery`'s stored form, read with `read_in_form`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub turn: RowKey,
    pub thread: RowKey,
    pub identity: Id,
    pub platform: Name,
    pub word: String,
    pub state: DeliveryState,
    pub service_id: Option<String>,
    pub reason: Option<String>,
    pub sender: Id,
    pub made_at: Moment,
    pub changed_at: Moment,
    pub about: Option<RowKey>,
}

/// `channels.read`'s input: only the variants this pack asks, at their published indexes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelsRead {
    Threads,
    Deliveries { turn: RowKey },
}

/// `channels.read`'s answer: only the variant this pack reads (index 1); any other is unreadable here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelsReadAnswer {
    Threads(Vec<(RowKey, ChannelsThread)>),
    Deliveries(Vec<(RowKey, Delivery)>),
}

/// `channels.thread`'s form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelsThread {
    pub platform: Name,
    pub outside: String,
    pub identity: Id,
    pub from: String,
}

// ---- persona (shared/names/persona.md) ----

/// `persona.form.expression_get_args`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionGetArgs {
    pub subject: Id,
}

/// `persona.form.expression_set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionSet {
    pub live: Vec<ExpressionLive>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionLive {
    pub value: ExpressionValue,
    pub said_by: SaidBy,
    pub claim: RowKey,
    pub since: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpressionValue {
    Language(String),
    Register(Register),
    Formality(Formality),
    Style(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Register {
    Casual,
    Neutral,
    Formal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Formality {
    None,
    Teineigo,
    Sonkeigo,
    Kenjogo,
    Adaptive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaidBy {
    Stated,
    Observed,
    Inferred,
}

// ---- talk ----

// NAMES[talk]: `talk` has published no names and is not built; this form is spelt from `briefs/talk.md`, section 2
// (`talk.turn.post`: the thread, the head the writer read, the message answered, the parts). Replace it field by
// field when `shared/names/talk.md` appears.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPost {
    pub thread: RowKey,
    pub head: Option<RowKey>,
    pub answers: Option<RowKey>,
    pub parts: Vec<String>,
}

// NAMES[talk]: the answer of `talk.turn.post`, as above.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPosted {
    pub turn: RowKey,
}
