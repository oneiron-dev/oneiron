//! The pack's input and output forms: the arguments inside the core's frame and the output bytes of each verb,
//! encoded with postcard. `voice`, `source-import` and `phone-line` call `speaker.match` and `speaker.roster.put`
//! with these forms (NOTES.md, "The names others lean on").

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ENROLL_ARGS: Name = Name::new("speaker.form.enroll_args");
    pub const ENROLLED: Name = Name::new("speaker.form.enrolled");
    pub const MATCH_ARGS: Name = Name::new("speaker.form.match_args");
    pub const MATCHED: Name = Name::new("speaker.form.matched");
    pub const ROSTER_PUT_ARGS: Name = Name::new("speaker.form.roster_put_args");
    pub const ROSTER_PUT: Name = Name::new("speaker.form.roster_put");
    pub const ENTERED_ARGS: Name = Name::new("speaker.form.entered_args");
    pub const ENTERED: Name = Name::new("speaker.form.entered");
    pub const FORGET_ARGS: Name = Name::new("speaker.form.forget_args");
    pub const FORGOTTEN: Name = Name::new("speaker.form.forgotten");
    pub const FORGET_OTHER_ARGS: Name = Name::new("speaker.form.forget_other_args");
    pub const END_ARGS: Name = Name::new("speaker.form.relationship_end_args");
    pub const ENDED: Name = Name::new("speaker.form.relationship_ended");
    /// The job's verb takes nothing but its frame and answers [`super::Expired`].
    pub const EXPIRE_ARGS: Name = Name::new("speaker.form.expire_args");
    pub const EXPIRED: Name = Name::new("speaker.form.expired");
    /// `speaker.release.owed` takes nothing but its frame and answers [`super::ReleasesOwed`].
    pub const RELEASE_OWED_ARGS: Name = Name::new("speaker.form.release_owed_args");
    pub const RELEASES_OWED: Name = Name::new("speaker.form.releases_owed");
}

/// What a print may be used for. A match uses only prints enrolled for its purpose (old fix 10217).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Purpose {
    /// Telling speakers inside recorded meeting material.
    MeetingAttribution,
    /// Telling the live partner of a conversation.
    LiveInterlocutor,
}

/// The family of the speaker-embedding model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmbeddingFamily {
    EcapaTdnn,
    CamPlusPlus,
}

/// The pinned space one vector belongs to. Changing any field makes another space; vectors are compared only inside
/// one space. Its id is the pack's fingerprint of every field (`speaker::print::space_id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingSpace {
    pub family: EmbeddingFamily,
    pub model_id: String,
    pub model_revision: String,
    pub sample_rate: u32,
    pub dimension: u32,
    pub preprocessing: String,
}

/// Where one enrolment sample came from: the two admissible provenances. Audio of a meeting with several speakers
/// arrives only as the second.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SampleOrigin {
    /// The subject's own proved session with one speaker.
    OwnSoloSession { session: String, speaker_count: u32 },
    /// One diarized segment of a named recording, agreed for this.
    AgreedDiarizedSegment { recording: String, segment_id: String },
}

/// One enrolment sample: its vector and provenance. The audio itself is never sent or kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub sample_id: String,
    /// The reference of the material the sample was cut from, and the SHA-256 of that material, 64 hex characters.
    pub source: String,
    pub source_sha256: String,
    /// The language tag of the sample (`ja`, `en`).
    pub language: String,
    pub origin: SampleOrigin,
    pub duration_ms: u64,
    pub vector: Vec<f32>,
}

/// Which law an enrolment is made under, as the host resolved it (old fix 10218): kept on the print as a record.
/// It decides nothing: whether a release is asked is the Setting `speaker.enroll.release_asked` of the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Jurisdiction {
    Unresolved,
    Resolved { jurisdiction: String, written_release_required: bool },
}

/// A written release the host holds. It counts for one enrolment only: it names the subject and the enrolment
/// (`print::enrolment_id`: the subject, the purpose, the space and the samples); any other is not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenRelease {
    pub document_ref: String,
    pub signed_at: Moment,
    pub subject: Id,
    pub enrolment: Id,
}

/// `speaker.enroll`: build or rebuild one subject's print in one space. A later enrolment replaces the print whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnrollArgs {
    /// The subject; `None` is the caller's own voice.
    pub subject: Option<Id>,
    /// The contact the subject is known by, for a print of a contact.
    pub contact: Option<Id>,
    /// The relationship the print is kept for, when there is one: `speaker.relationship.end` names it to start the
    /// keeping time. An enrolment for the same relationship keeps the end the standing print carries.
    pub relationship: Option<Id>,
    pub purpose: Purpose,
    pub space: EmbeddingSpace,
    pub samples: Vec<Sample>,
    pub jurisdiction: Jurisdiction,
    pub written_release: Option<WrittenRelease>,
}

/// How well spread a print's samples are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Calibration {
    /// Fewer languages than `speaker.calibration.min_languages`: usable, never called calibrated.
    Collecting,
    Calibrated,
}

/// What `speaker.enroll` answers: ids, counts and states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrolled {
    pub subject: Id,
    /// The id of the act that enrolled: another for every enrolment, never a count.
    pub generation: Id,
    pub calibration: Calibration,
    pub samples: u32,
}

/// One diarized segment heard, offered for matching.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SegmentHeard {
    pub segment_id: String,
    /// The capture's key for one physical speaker in the session: the same for every segment of that speaker.
    pub speaker_key: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub vector: Vec<f32>,
}

/// `speaker.match`: the segments of one session, all in `space`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatchArgs {
    pub purpose: Purpose,
    pub space: EmbeddingSpace,
    pub segments: Vec<SegmentHeard>,
    /// The people invited to the session: one left unplaced after matching is told by elimination.
    pub invitees: Vec<Id>,
}

/// How one speaker was told. No score, ever (SPKR-I6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToldBy {
    /// A print at or above `speaker.match.known`.
    Print { subject: Id, generation: Id, calibration: Calibration },
    /// The one invitee left after matching.
    Invitation { attendee: Id },
    /// A speaker nobody knows: a cluster label local to the session; it names no one.
    Unknown { cluster: String },
}

/// One segment told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentTold {
    pub segment_id: String,
    pub speaker_key: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub told: ToldBy,
}

/// What `speaker.match` answers: every segment told, in the order `(start_ms, segment_id)` whatever order was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Matched {
    pub segments: Vec<SegmentTold>,
}

/// How much of its session one run heard (old fix 1522).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Coverage {
    /// A live call or a partial run: a speaker an earlier run heard and this one did not stays as last placed.
    Partial,
    /// A run over the whole recording: the roster keeps only the speakers it heard.
    WholeRecording,
}

/// The first entry of a speaker into a container: what a question "who is this?" and a later naming hang on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstEntry {
    pub speaker_key: String,
    /// The container (a room, a thread) the speaker entered.
    pub container: Id,
    /// The turn that caused the entry.
    pub turn: Id,
}

/// `speaker.roster.put`: the segments one run heard of one session. The put tells them itself, in the same act
/// that keeps the roster, exactly as `speaker.match` does; how a speaker was told is never the caller's word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RosterPutArgs {
    /// The session or the recording the roster is of: the roster's key.
    pub session: Id,
    pub purpose: Purpose,
    pub space: EmbeddingSpace,
    pub coverage: Coverage,
    pub segments: Vec<SegmentHeard>,
    /// The people invited to the session, as in `speaker.match`.
    pub invitees: Vec<Id>,
    /// Speakers that entered a container in this run.
    pub entries: Vec<FirstEntry>,
    /// Speaker keys whose earlier segments leave the roster (old fix 1522, the departure of one speaker); a
    /// segment of such a speaker heard in this run is placed again.
    pub depart: Vec<String>,
}

/// What `speaker.roster.put` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterPut {
    pub session: Id,
    /// Starts at 1 and moves only when a speaker joins, leaves or is told differently; 0 when no roster stands
    /// and the put had nothing to keep.
    pub revision: u64,
    pub speakers: u32,
    /// Earlier segments that left with the speakers named in `depart`.
    pub departed: u32,
}

/// `speaker.roster.entered`: which speakers entered `container`, from the rosters at the call's place; narrowed to
/// one session and one speaker when they are named.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnteredArgs {
    pub container: Id,
    pub session: Option<Id>,
    pub speaker_key: Option<String>,
}

/// One first entry as a roster keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntrySeen {
    pub session: Id,
    pub speaker_key: String,
    pub turn: Id,
    /// The roster's revision the speaker entered under.
    pub revision: u64,
}

/// What `speaker.roster.entered` answers: at most 1,024 entries, in the order of the rosters' keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entered {
    pub entries: Vec<EntrySeen>,
}

/// `speaker.forget`: the subject whose print to delete; `None` is the caller's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetArgs {
    pub subject: Option<Id>,
}

/// What `speaker.forget` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forgotten {
    pub subject: Id,
    /// False when the subject had no print: nothing was written.
    pub deleted: bool,
}

/// `speaker.forget.other`: the subject whose print to delete, whoever enrolled it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetOtherArgs {
    pub subject: Id,
}

/// `speaker.relationship.end`: the relationship the subject's standing print is kept for has ended (`ended`), or
/// has not after all (`ended: false` clears the end). `subject: None` is the caller's own print.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndArgs {
    pub subject: Option<Id>,
    pub relationship: Id,
    pub ended: bool,
}

/// What `speaker.relationship.end` answers: the end the print carries now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub subject: Id,
    pub relationship_ends: Option<Moment>,
}

/// What `speaker.expire` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expired {
    /// Prints whose keeping time ran out, deleted by this run.
    pub deleted: u64,
    /// Rows of the print kind that do not read in the stored form, or that the scan gave and a read at their key
    /// did not: left as they are, counted here.
    pub unreadable: u64,
}

/// What `speaker.release.owed` answers: the subjects whose print inside the call's place owes a written release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasesOwed {
    pub subjects: Vec<Id>,
}
