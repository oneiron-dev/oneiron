//! The pack's forms: the arguments inside the core's frame and the output bytes of each verb (postcard), and the
//! stored form of a link. Ids, offsets, states and moments: a write answers no word.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormWalker, HeardChanges};
use serde::{Deserialize, Deserializer, Serialize};

/// The forms of `resolve.read`, of `resolve.bind_name` and of a stored link, written once in the crate `forms-claim-extraction` beside those of
/// the pack that asks for them.
pub use forms_claim_extraction::{
    BindName, BindNameArgs, BindNameOutput, Binding, Earlier, Link, LinkState, MentionAt, ReadArgs, ReadOutput, Rung, SourceAt,
};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
        pub const READ_ARGS: Name = Name::new("resolve.form.read_args");
    pub const READ_OUTPUT: Name = Name::new("resolve.form.read_output");
    pub const BIND_NAME_ARGS: Name = Name::new("resolve.form.bind_name_args");
    pub const BIND_NAME_OUTPUT: Name = Name::new("resolve.form.bind_name_output");
    pub const NEED_ARGS: Name = Name::new("resolve.form.need_args");
    pub const NEED_OUTPUT: Name = Name::new("resolve.form.need_output");
    pub const SETTLE_ARGS: Name = Name::new("resolve.form.settle_args");
    pub const SETTLE_OUTPUT: Name = Name::new("resolve.form.settle_output");
    pub const UNSETTLE_ARGS: Name = Name::new("resolve.form.unsettle_args");
    pub const UNSETTLE_OUTPUT: Name = Name::new("resolve.form.unsettle_output");
    /// The job's verb takes nothing but its frame.
    pub const RECHECK_ARGS: Name = Name::new("resolve.form.recheck_args");
    pub const RECHECK_OUTPUT: Name = Name::new("resolve.form.recheck_output");
    /// The entry that hears is handed the core's stretch of changes.
    pub const HEAR_ARGS: Name = Name::new("resolve.form.hear_args");
    pub const HEAR_OUTPUT: Name = Name::new("resolve.form.hear_output");
}

/// The turn's key followed by `/<message>/<start>/<end>` in decimal.
pub fn link_key(mention: &MentionAt) -> RowKey {
    let mut key = mention.turn.key.clone();
    let span = format!("/{}/{}/{}", mention.message, mention.start, mention.end);
    key.extend_from_slice(span.as_bytes());
    RowKey::new(crate::kinds::LINK, key)
}

/// Older vaults stored only the start of a span. The link itself still carries both offsets.
pub(crate) fn legacy_link_key(mention: &MentionAt) -> RowKey {
    let mut key = mention.turn.key.clone();
    key.extend_from_slice(format!("/{}/{}", mention.message, mention.start).as_bytes());
    RowKey::new(crate::kinds::LINK, key)
}

/// `resolve.need`: the mention an act is about to act for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedArgs {
    pub mention: MentionAt,
    /// Whether the act LEAVES THE VAULT: a message sent, an order placed, any act on the world outside. Only such an
    /// act waits for a person while nobody confirmed the name, so its caller MUST say `true`. `false`, or left out:
    /// work inside the vault (a note, a read, a local task, talk), which a name never holds.
    #[serde(default, deserialize_with = "flag_at_the_end")]
    pub leaves_vault: bool,
}

/// Reads a flag added at the END of a published form: bytes that end where it would stand, a form written before it,
/// read as not set. `serde(default)` does that for JSON alone: postcard has no word for "no more fields". Any other
/// fault stays one, so a byte that is no flag is never taken for work inside the vault.
fn flag_at_the_end<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    bool::deserialize(from).or_else(|fault| {
        let ended = postcard::Error::DeserializeUnexpectedEnd.to_string();
        if fault.to_string() == ended { Ok(false) } else { Err(fault) }
    })
}

/// What `resolve.need` answers. Work inside the vault goes ahead on every answer it is given (`Settled`, `Proceed`,
/// `NoLink`) and is never given `Asked`. An act that leaves the vault goes ahead on `Settled` alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Need {
    /// The mention is bound to this entity.
    Settled(EntityId),
    /// Of an act that leaves the vault: the binding is unsure, the question was put (or is due), and the caller does
    /// not go ahead until the name is settled (`resolve.settle`).
    Asked { candidates: Vec<EntityId> },
    /// No link the caller is shown for that mention.
    NoLink,
    /// Of work inside the vault: nobody confirmed the name, and the caller goes ahead. The entities it may be, of
    /// those the caller is shown (none: nobody is known by it). Last, so the answers before it keep their numbers.
    Proceed { candidates: Vec<EntityId> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedOutput {
    pub mention: MentionAt,
    pub need: Need,
}

/// A person's answer about one mention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    /// The mention is this entity.
    Entity(EntityId),
    /// The mention is someone new: one entity of Memory is put from the provisional row.
    SomeoneNew,
    /// The mention is not this entity: it is taken out of the candidates (two names kept separate).
    Apart(EntityId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleArgs {
    pub mention: MentionAt,
    pub choice: Choice,
}

/// What `resolve.settle` answers: the binding now in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleOutput {
    pub mention: MentionAt,
    pub binding: Binding,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsettleArgs {
    pub mention: MentionAt,
}

/// `restored`: the link was given back its binding from before; false when nothing still matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsettleOutput {
    pub mention: MentionAt,
    pub restored: bool,
}

/// What one run of the late pass did, in counts.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecheckOutput {
    pub read: u32,
    pub settled: u32,
    pub asked: u32,
    pub hints: u32,
}

/// What the entry that hears did, in counts.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HearOutput {
    pub observations: u32,
    pub links: u32,
    pub provisional: u32,
}

/// The stored form of a `resolve.provisional` row: what a mention named, in its words. It is written from the
/// observation that first named it and goes with an erase of that observation's turn; a turn that still says the
/// name then makes it anew from its own observation, under the same id. ONE row for one name: its id is made from
/// the place, the kind, the name in its normal form and, for a role phrase, its possessor or, if
/// there is none, the observation. Its key begins with that id. Not read by another pack:
/// `Binding::Provisional` names its id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provisional {
    pub id: Id,
    /// The kind of thing the mention names, as the tagger's label map gives it for the mention's label.
    pub kind: String,
    /// The tagger's label of the mention.
    pub label: String,
    /// The mention's text.
    pub name: String,
    /// Whose "my ..." it is: the author of the turn, for a role phrase alone.
    pub possessor: Option<EntityId>,
    /// The observation it was made from: its one source.
    pub observation: RowKey,
    /// The entity a "someone new" answer put for it; `resolve.unsettle` takes it out again.
    pub someone: Option<EntityId>,
    pub made_at: Moment,
}

const PROVISIONAL_ID: Purpose = Purpose::new("resolve.provisional");

/// The id of THE provisional row of a name: one for a place, a kind, a name with case and runs of white space set
/// aside, and a possessor (old `T/provisional.rs`, the hint key: kind, digest of the name; FIX
/// LINKER-ROLE-PROVISIONAL-PER-SPEAKER for the possessor).
pub fn provisional_id(place: &Place, kind: &str, name: &str, possessor: Option<&EntityId>) -> Id {
    let place = postcard::to_allocvec(place).expect("plain data");
    let possessor = possessor.map(|entity| entity.0.to_stored().to_vec()).unwrap_or_default();
    Id::of(PROVISIONAL_ID, &[&place, kind.as_bytes(), crate::rungs::normal_form(name).as_bytes(), &possessor])
}

/// With no possessor to share a role across turns, a manual answer belongs to this observation.
pub(crate) fn authorless_role_id(name_id: Id, observation: &RowKey) -> Id {
    Id::of(
        PROVISIONAL_ID,
        &[
            &name_id.to_stored(),
            observation.table.as_str().as_bytes(),
            &observation.key,
        ],
    )
}

/// The key of a provisional row: table `resolve.provisional`, its id, then the key bytes of the observation it is
/// written from. The row of a name is one read by the prefix of its id; a row that went with its turn leaves the
/// next row of the name, made from another observation, a key no erase ever closed (a key an erase took is not
/// written again).
pub fn provisional_key(id: &Id, observation: &RowKey) -> RowKey {
    RowKey::new(crate::kinds::PROVISIONAL, [id.to_stored().as_slice(), &observation.key].concat())
}

/// Walk each declared form once, even when several verbs share it.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<ReadArgs>(names::READ_ARGS);
    w.form::<ReadOutput>(names::READ_OUTPUT);
    w.form::<BindNameArgs>(names::BIND_NAME_ARGS);
    w.form::<BindNameOutput>(names::BIND_NAME_OUTPUT);
    w.form::<NeedArgs>(names::NEED_ARGS);
    w.form::<NeedOutput>(names::NEED_OUTPUT);
    w.form::<SettleArgs>(names::SETTLE_ARGS);
    w.form::<SettleOutput>(names::SETTLE_OUTPUT);
    w.form::<UnsettleArgs>(names::UNSETTLE_ARGS);
    w.form::<UnsettleOutput>(names::UNSETTLE_OUTPUT);
    w.form::<()>(names::RECHECK_ARGS);
    w.form::<RecheckOutput>(names::RECHECK_OUTPUT);
    w.form::<HeardChanges>(names::HEAR_ARGS);
    w.form::<HearOutput>(names::HEAR_OUTPUT);
}
