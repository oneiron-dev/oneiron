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
    /// The job's verb takes nothing but its frame and answers how many prints it deleted (a `u64`).
    pub const EXPIRE_ARGS: Name = Name::new("speaker.form.expire_args");
    pub const EXPIRED: Name = Name::new("speaker.form.expired");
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

/// Which law an enrolment is made under, as the host resolved it (old fix 10218). The pack holds no law of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Jurisdiction {
    Unresolved,
    Resolved { jurisdiction: String, written_release_required: bool },
}

/// A written release the host holds, linked to this enrolment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenRelease {
    pub document_ref: String,
    pub signed_at: Moment,
}

/// `speaker.enroll`: build or rebuild one subject's print in one space. A later enrolment replaces the print whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnrollArgs {
    /// The subject; `None` is the caller's own voice.
    pub subject: Option<Id>,
    /// The contact the subject is known by, for a print of a contact.
    pub contact: Option<Id>,
    /// The moment the relationship the print is kept for ends, when one does; `speaker.print.keep_after_end` counts
    /// from it. `None` keeps the moment of the print it replaces.
    pub relationship_ends: Option<Moment>,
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
    pub generation: u64,
    pub calibration: Calibration,
    pub samples: u32,
}

/// One diarized segment heard, offered for matching.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SegmentHeard {
    pub segment_id: String,
    pub label: String,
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
    Print { subject: Id, generation: u64, calibration: Calibration },
    /// The one invitee left after matching.
    Invitation { attendee: Id },
    /// A speaker nobody knows: a cluster label local to the session; it names no one.
    Unknown { cluster: String },
}

/// One segment told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentTold {
    pub segment_id: String,
    pub label: String,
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

/// `speaker.roster.put`: the roster of one session. The roster is keyed by `session`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterPutArgs {
    /// The session or the recording the roster is of.
    pub session: Id,
    /// The purpose and the space the segments were matched for: every print a segment is told by is checked again.
    pub purpose: Purpose,
    pub space: EmbeddingSpace,
    pub coverage: Coverage,
    pub segments: Vec<SegmentTold>,
    /// Speakers that entered a container in this run.
    pub entries: Vec<FirstEntry>,
}

/// What `speaker.roster.put` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterPut {
    pub session: Id,
    /// Starts at 1 and moves only when a speaker joins, leaves or is told differently.
    pub revision: u64,
    pub speakers: u32,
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
