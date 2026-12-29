//! The forms of the tag pack: the stored form of an observation, and the arguments and outputs of its verbs
//! (postcard, fields in the order written here, enum variants numbered from 0 in the order written here).
//!
//! THE FORM OF AN OBSERVATION, and what `tag.read` is asked and answers, stand in the crate of the forms this pack
//! publishes (`packs/forms-tag`) and nowhere else: a pack that hears `tag.observation` reads it through `tag.read` and
//! names that crate. A turn is named by the key of its row (`RowKey`).
//! Offsets are UTF-8 byte offsets, half open, into the text of ONE message of the turn; `message` counts the
//! turn's messages from 0, `mention` counts the observation's mentions from 0.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormWalker, HeardChanges};
use serde::{Deserialize, Serialize};

pub use forms_tag::{
    Antecedent, ContextLink, Envelope, Freshness, MadeBy, Mention, Mood, MoodPart, Observation,
    ReadArgs, ReadOutput, Reading, Relation, SpeakerLink, SpeakerTarget, TurnObserved, Vad,
};

/// The key of the observation numbered `made` (from 0) of a turn of the KEEPER'S (`memory.turn`): made from the turn
/// and the number alone, so a pack that may read the observation and cannot call `tag.read` finds it by its key.
/// No number is used twice: a key whose row was archived or erased takes no row again.
pub fn observation_key(turn: &RowKey, made: u64) -> RowKey {
    use core_pack_api::rows::memory::{RecordId, record_key};
    record_key(RecordId::of(&[crate::kinds::OBSERVATION.as_str().as_bytes(), &observation_origin(turn, made)]))
}

pub(crate) fn observation_origin(turn: &RowKey, made: u64) -> [u8; 33] {
    Id::of(Purpose::new("tag.observation"), &[&turn.key, &made.to_be_bytes()]).to_stored()
}

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const READ_ARGS: Name = Name::new("tag.form.read_args");
    pub const READ_OUTPUT: Name = Name::new("tag.form.read_output");
    pub const STATUS_ARGS: Name = Name::new("tag.form.status_args");
    pub const STATUS_OUTPUT: Name = Name::new("tag.form.status_output");
    pub const TURN_ARGS: Name = Name::new("tag.form.turn_args");
    pub const TURN_OUTPUT: Name = Name::new("tag.form.turn_output");
    pub const FORGET_ARGS: Name = Name::new("tag.form.forget_args");
    pub const FORGET_OUTPUT: Name = Name::new("tag.form.forget_output");
    /// The entry that hears is handed the core's stretch of changes; a firing of `tag.pay` the key of its row.
    pub const HEARD: Name = Name::new("tag.form.heard");
    pub const ARMED_ABOUT: Name = Name::new("tag.form.armed_about");
    pub const NOTHING: Name = Name::new("tag.form.nothing");
    pub const MARKED: Name = Name::new("tag.form.marked");
}

/// `tag.status`: the turns asked about; empty asks for every armed turn the caller is shown at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusArgs {
    pub turns: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusOutput {
    pub armed: Vec<TurnArmed>,
}

/// One turn that waits for a reading on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnArmed {
    pub turn: RowKey,
    pub reading: Reading,
    pub armed_at: Moment,
}

/// `tag.turn`: tag this turn now. With `held`, the tags that came with an import land through the same checks
/// and no model is called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnArgs {
    pub turn: RowKey,
    pub held: Option<HeldTags>,
}

/// Tags an import carried for one turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldTags {
    /// What made them, as the import names it.
    pub model: String,
    /// The tagger's answer, as JSON text in the form of the tag slot's answer.
    pub answer: String,
    /// The messages the tags were read from, in the order their spans index, when that is not the turn's own
    /// order of messages with text. The tags land only when they read all of the turn's text: every message the
    /// turn shows was sent, and every span names a sent message the turn shows with the text it was sent with.
    pub sent: Option<Vec<SentMessage>>,
}

/// One message as an import's tagger read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentMessage {
    pub message: RowKey,
    pub text: String,
}

/// What `tag.turn`, `tag.pay` answer: ids, a state and a count, never a word of the turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnOutput {
    pub turn: RowKey,
    pub outcome: Outcome,
    pub mentions: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// A new observation replaced the old one whole, or was the first.
    Saved,
    /// The turn already holds an observation under the same envelope: nothing was written.
    Unchanged,
    /// Nothing is owed: the turn is gone or has no text; or, for a firing, a verb ended what it was owed, `tag.on`
    /// is off, or the Owner said no to its call of the tag slot (the turn is then passed over).
    OwesNothing,
    /// A firing whose answer was refused for good: nothing was saved, and the reading stays owed until
    /// `tag.remark` arms it again; its receipt ends in `tag.reading_refused`.
    Refused,
}

/// `tag.forget`: drop this turn's observation and disarm it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetArgs {
    pub turn: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetOutput {
    pub turn: RowKey,
    pub dropped: bool,
}

/// What `tag.mark` and `tag.remark` answer: how many turns were armed, how many rows dropped, and how many turns
/// that lack a current observation were left as they are because they already wait for a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Marked {
    pub armed: u32,
    pub dropped: u32,
    pub waiting: u32,
}

/// The shipped label map (`tag.labels`): which kind of thing a label of the tagger names.
pub fn shipped_labels() -> core_pack_api::decls::setting::Value {
    text_map(&[
        ("person", "people.person"),
        ("organization", "org"),
        ("place", "place"),
        ("project", "project"),
        ("tool", "tool"),
        ("topic", "topic"),
        ("date", "date"),
        ("preference", "preference"),
    ])
}

/// The shipped relation map (`tag.relations`): which predicate a relation label suggests.
pub fn shipped_relations() -> core_pack_api::decls::setting::Value {
    text_map(&[
        ("works_at", "works_at"),
        ("lives_in", "lives_in"),
        ("knows", "knows"),
        ("prefers", "prefers"),
        ("uses", "uses"),
        ("part_of", "part_of"),
        ("authored_by", "authored_by"),
        ("related_to", "related_to"),
    ])
}

fn text_map(entries: &[(&str, &str)]) -> core_pack_api::decls::setting::Value {
    use core_pack_api::decls::setting::Value;
    Value::Map(entries.iter().map(|(label, names)| (label.to_string(), Value::Text(names.to_string()))).collect())
}

/// Each distinct argument and answer form, including the inputs the core supplies to jobs.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<ReadArgs>(names::READ_ARGS);
    w.form::<ReadOutput>(names::READ_OUTPUT);
    w.form::<StatusArgs>(names::STATUS_ARGS);
    w.form::<StatusOutput>(names::STATUS_OUTPUT);
    w.form::<TurnArgs>(names::TURN_ARGS);
    w.form::<TurnOutput>(names::TURN_OUTPUT);
    w.form::<ForgetArgs>(names::FORGET_ARGS);
    w.form::<ForgetOutput>(names::FORGET_OUTPUT);
    w.form::<HeardChanges>(names::HEARD);
    w.form::<RowKey>(names::ARMED_ABOUT);
    w.form::<()>(names::NOTHING);
    w.form::<Marked>(names::MARKED);
}

#[test]
fn tagging_form_walker_covers_every_declared_verb() {
    use core_pack_api::forms::Walked;

    let mut probe = core_pack_api::FormNames::default();
    crate::forms(&mut probe);
    probe
        .against(&crate::declaration())
        .expect("each declared input and output form must be walked exactly once");
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} needs a Rust type");
    }
}
