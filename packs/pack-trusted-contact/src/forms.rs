//! The pack's forms (postcard, fields in the order written), its two stored rows, and the forms of the packs it
//! leans on, copied field by field from their published names (a pack's crate cannot name another's).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    /// CHANGED: the reach is a typed id (`trust.form.name_args` held a row key a caller filled).
    pub const NAME_BY_IDS: Name = Name::new("trust.form.name_by_ids");
    /// CHANGED: the relation by the two parties' ids, the version a `u64` (`trust.form.accept_args` held a row key
    /// whose bytes a caller filled, and a `u32`).
    pub const ACCEPT_BY_IDS: Name = Name::new("trust.form.accept_by_ids");
    /// CHANGED: the relation by the two parties' ids (`trust.form.relation_ref` held a row key a caller filled).
    pub const RELATION_BY_IDS: Name = Name::new("trust.form.relation_by_ids");
    pub const RELATION_ANSWER: Name = Name::new("trust.form.relation_answer");
    pub const NOTHING: Name = Name::new("trust.form.nothing");
    pub const RELATIONS: Name = Name::new("trust.form.relations");
    /// CHANGED: ids only (`trust.form.propose_args` held a row key whose bytes a caller filled).
    pub const PROPOSE_BY_ID: Name = Name::new("trust.form.propose_by_id");
}

/// `trust.name` (`trust.form.name_by_ids`): the contact (a contact of Memory, or a human person who is in the
/// vault, by id) and the reach the two agreed: the id of a `channels.thread` row, fixed in size, never bytes a
/// caller fills. A reach is refused `trust.reach_not_checked` until a published read binds that thread to the
/// contact. Called at the person's own place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameArgs {
    pub contact: Id,
    pub reach: Option<Id>,
}

/// `trust.accept` (`trust.form.accept_by_ids`): the relation by its two parties' ids, the exact version the
/// contact was shown, and their own word that they are an adult. Ids, a number and a flag: a frame that decodes
/// holds no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub relation: RelationRef,
    pub version: u64,
    pub adult: bool,
}

/// `trust.end` (`trust.form.relation_by_ids`): the relation to end, by the ids of its person and its contact
/// (its key is [`crate::relation_key`] of the two).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationRef {
    pub person: Id,
    pub contact: Id,
}

/// What `trust.name`, `trust.accept` and `trust.end` answer: ids and a state, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationAnswer {
    pub relation: RowKey,
    pub version: u64,
    pub state: RelationState,
}

/// `trust.list` (input `trust.form.nothing`, the unit `()`): the caller's own relations at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relations {
    pub relations: Vec<(RowKey, Relation)>,
}

/// `trust.propose` (`trust.form.propose_by_id`): the id of the message an agent with the person would show, and
/// nothing else. It is a READ that refuses `trust.propose_closed`: no hold keeps its frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeById {
    pub message: Id,
}

/// The stored row of `trust.relation`, at the person's place. Written in the stored form by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    pub person: Id,
    pub contact: Id,
    /// The id of the `channels.thread` row the two agreed; a new one is a new version and needs a new acceptance.
    /// `None` until a reach can be checked (`trust.reach_not_checked`).
    pub reach: Option<Id>,
    /// 1 at the first naming; each naming again takes the next (old lines 212 to 214, a `u64`).
    pub version: u64,
    pub state: RelationState,
    /// Who ended it, once ended: a party, or `PutOut` when the pack heard that a party was put out of the vault.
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
    /// Not a party: the pack ended the relation when it heard that its person or its contact was put out of the
    /// vault (the chief's ruling of 3 Dec 2026). A word, no content. Added last, so the older bytes read as before.
    PutOut,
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
