//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and
//! the output bytes of each verb, postcard, fields in the order written here. An enum is its variant's number, in
//! the order written. The core never reads them; their names in the declaration are [`names`].
//!
//! `Id` is `core_pack_api::base::fingerprint::Id`, `RowKey` `core_pack_api::rows::store::RowKey`, `Moment`
//! `core_pack_api::rows::scope::Moment`, `Source` `core_pack_api::rows::memory::Source`, and a place in a note's
//! text is the core's: `core_pack_api::document::{TextCursor, Version}`.

pub use crate::collab_anchor::TextRange;
use crate::note_kinds::{Extraction, KindDefaults, Level, NoteOverrides, Retention, Seal};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::document::{OpId, TextCursor, Version};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
pub use forms_talk::RelaySource;
use serde::{Deserialize, Serialize};

/// No arguments: the one form of it, written in the crate `forms-hubs`.
pub use forms_hubs::Nothing;

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const RELAY_STOP_ARGS: Name = Name::new("notes.form.relay_stop_args");
    pub const RELAY_STOPPED: Name = Name::new("notes.form.relay_stopped");
    pub const CREATE_ARGS: Name = Name::new("notes.form.create_args");
    pub const CREATED: Name = Name::new("notes.form.created");
    pub const EDIT_ARGS: Name = Name::new("notes.form.edit_args");
    pub const EDITED: Name = Name::new("notes.form.edited");
    pub const NOTE_NAMED: Name = Name::new("notes.form.note_named");
    pub const NOTE_STATE: Name = Name::new("notes.form.note_state");
    pub const CITE_ARGS: Name = Name::new("notes.form.cite_args");
    pub const CITED: Name = Name::new("notes.form.cited");
    pub const UNCITE_ARGS: Name = Name::new("notes.form.uncite_args");
    pub const BRIEF_VIEW: Name = Name::new("notes.form.brief_view");
    pub const DIARY_READ_ARGS: Name = Name::new("notes.form.diary_read_args");
    pub const DIARY_READ: Name = Name::new("notes.form.diary_read");
    pub const READ_RECORDS: Name = Name::new("notes.form.read_records");
    pub const DIARY_READS_CLEARED: Name = Name::new("notes.form.diary_reads_cleared");
    pub const REVIEW_NEXT_ARGS: Name = Name::new("notes.form.review_next_args");
    pub const NOTES_FOR_REVIEW: Name = Name::new("notes.form.notes_for_review");
    pub const REVIEW_ARGS: Name = Name::new("notes.form.review_args");
    pub const PAD_OPEN_ARGS: Name = Name::new("notes.form.pad_open_args");
    pub const PAD_LINE_ARGS: Name = Name::new("notes.form.pad_line_args");
    pub const PAD_MARK_ARGS: Name = Name::new("notes.form.pad_mark_args");
    pub const PAD_STATE: Name = Name::new("notes.form.pad_state");
    pub const PAD_RECALL_ARGS: Name = Name::new("notes.form.pad_recall_args");
    pub const PAD_RECALLED: Name = Name::new("notes.form.pad_recalled");
    pub const KIND_ARGS: Name = Name::new("notes.form.kind_args");
    pub const KIND_NAMED: Name = Name::new("notes.form.kind_named");
    pub const NOTHING: Name = Name::new("notes.form.nothing");
    pub const PROPOSED: Name = Name::new("notes.form.proposed");
    pub const KINDS: Name = Name::new("notes.form.kinds");
    pub const LIST_ARGS: Name = Name::new("notes.form.list_args");
    pub const NOTES: Name = Name::new("notes.form.notes");
    pub const FIND_ARGS: Name = Name::new("notes.form.find_args");
    pub const FOUND: Name = Name::new("notes.form.found");
    pub const EDIT_REQUEST_ARGS: Name = Name::new("notes.form.edit_request_args");
    pub const EDIT_REQUEST_NAMED: Name = Name::new("notes.form.edit_request_named");
    pub const EDIT_REQUEST_VIEW: Name = Name::new("notes.form.edit_request_view");
    pub const EDIT_REQUEST_LIST_ARGS: Name = Name::new("notes.form.edit_request_list_args");
    pub const EDIT_REQUESTS: Name = Name::new("notes.form.edit_requests");
    pub const EDIT_REQUEST_ANSWER_ARGS: Name = Name::new("notes.form.edit_request_answer_args");
    pub const EDIT_REQUEST_APPLY_ARGS: Name = Name::new("notes.form.edit_request_apply_args");
    pub const DOCUMENT_EDITED: Name = Name::new("notes.form.document_edited");
    pub const SUGGEST_ARGS: Name = Name::new("notes.form.suggest_args");
    pub const SUGGESTION_NAMED: Name = Name::new("notes.form.suggestion_named");
    pub const SUGGESTION_LIST_ARGS: Name = Name::new("notes.form.suggestion_list_args");
    pub const SUGGESTIONS: Name = Name::new("notes.form.suggestions");
    pub const SUGGESTION_REJECT_ARGS: Name = Name::new("notes.form.suggestion_reject_args");
    pub const NOTE_HEAD: Name = Name::new("notes.form.note_head");
    pub const ATTACHMENT_ARGS: Name = Name::new("notes.form.attachment_args");
    pub const ATTACHMENT_VIEW: Name = Name::new("notes.form.attachment_view");
    /// The forms of the ports this pack fills, by the names their offerers gave them.
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
    pub const ARTIFACT_ASKED: Name = Name::new("artifacts.form.artifact_asked");
    pub const VERSION_ASKED: Name = Name::new("artifacts.form.version_asked");
    pub const CARRY_ASKED: Name = Name::new("artifacts.form.carry_asked");
    pub const ARTIFACT_VERSIONS: Name = Name::new("artifacts.form.versions");
    pub const ARTIFACT_UNITS: Name = Name::new("artifacts.form.units");
    pub const CARRIED: Name = Name::new("artifacts.form.carried");
    pub const FILE_MADE: Name = Name::new("artifacts.form.file_made");
    pub const PINNED: Name = Name::new("artifacts.form.pinned");
    /// A job's verb takes the core's own frame and answers a count (`u64`).
    pub const CORE_FRAME: Name = Name::new("notes.form.core_frame");
    pub const COUNTED: Name = Name::new("notes.form.counted");
}

/// A note's own overrides of its kind's defaults, each left out or given. `archive_after_days` is given exactly
/// with `retention: Some(Retention::ArchiveAfterDays)`, and is then positive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overrides {
    pub extraction: Option<Extraction>,
    pub level: Option<Level>,
    pub retention: Option<Retention>,
    pub archive_after_days: Option<u32>,
}

impl From<Overrides> for NoteOverrides {
    fn from(o: Overrides) -> NoteOverrides {
        NoteOverrides { extraction: o.extraction, level: o.level, retention: o.retention, archive_after_days: o.archive_after_days }
    }
}

impl From<NoteOverrides> for Overrides {
    fn from(o: NoteOverrides) -> Overrides {
        Overrides {
            extraction: o.extraction,
            level: o.level,
            retention: o.retention,
            archive_after_days: o.archive_after_days,
        }
    }
}

/// What a caller who writes the arguments as text leaves out of them, or gives as `null`: `left_out`.
/// The bytes of a form hold every one of its fields, so of the bytes a field is read as it stands.
fn given_or<'de, D, T>(from: D, left_out: fn() -> T) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    if !from.is_human_readable() {
        return T::deserialize(from);
    }
    Ok(Option::deserialize(from)?.unwrap_or_else(left_out))
}

fn given_or_none<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    given_or(from, T::default)
}

fn read_tail_bool<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    if from.is_human_readable() {
        return given_or_none(from);
    }
    core_pack_api::room_binding::read_tail(from)
}

/// The source of a note whose writer names none: the label a person and an agent may both give words
/// of their own (`UserStated` is a person's alone, `Generated` an agent's, and a form is not told who
/// writes).
fn source_left_out() -> Source {
    Source::Observed
}

fn given_source<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Source, D::Error> {
    given_or(from, source_left_out)
}

/// `notes.create`: one note at the call's place, its text the first version of its document. It asks no model
/// and calls no other pack. `kind`, `title` and `text` make a note: every other field may be left out, or `null`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateArgs {
    /// The kind's name: a shipped one (`scratchpad`, `observation`, `handoff`, `research`, `reflection`, `diary`, `conduct`)
    /// or a registered one (`brief`, `<pack>/<tag>`). Another name ends in `notes.kind_unknown`.
    pub kind: String,
    /// The title shown to people. Two notes may carry one title.
    pub title: String,
    /// The markdown of the note.
    pub text: String,
    /// Left out: none.
    #[serde(default, deserialize_with = "given_or_none")]
    pub tags: Vec<String>,
    /// The entities the note is about. Left out: none.
    #[serde(default, deserialize_with = "given_or_none")]
    pub about: Vec<Id>,
    /// Left out: the kind's defaults stand.
    #[serde(default, deserialize_with = "given_or_none")]
    pub overrides: Overrides,
    /// Where the words came from, by the core's label. Left out: `Observed`.
    #[serde(default = "source_left_out", deserialize_with = "given_source")]
    pub source: Source,
    /// The rows the words came from (an asset's text, an admitted room note, a transcript). Empty or left out: the
    /// writer's own. A row the caller is not shown refuses the call.
    #[serde(default, deserialize_with = "given_or_none")]
    pub written_from: Vec<RowKey>,
    /// What makes the note one of its own, for a caller that may run again (a landing of one transcript): the
    /// same origin is the same note, and the call then answers that note with nothing written. `None`: the act.
    pub origin: Option<Vec<u8>>,
}

/// What `notes.create` answers: the note's id (its row is `RowKey::by_id(TABLE_ENTITY, note)`), the length of
/// its text in bytes, and the pin of the text it wrote: the one id `memory.read_document_at` takes as `at` to read
/// the note as it stood here (`None`: a note of no text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Created {
    pub note: Id,
    pub bytes: u64,
    pub pin: Option<OpId>,
}

/// `notes.edit`: the whole text of one note, written anew. The note stays the note it was: its kind, title, tags,
/// writer and citations. A sealed or an archived note is not edited. The text it takes the place of is the one that
/// stands at the call, whoever wrote it last; that one stays readable at its pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub note: Id,
    /// The markdown of the note as it is to read after the call.
    pub text: String,
}

/// What `notes.edit` answers: the note, the length of its text in bytes, and the pin of that text (as
/// `Created::pin`). A text the note already had writes nothing, and its pin is the one it stands at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    pub note: Id,
    pub bytes: u64,
    pub pin: Option<OpId>,
}

/// One note, named by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteNamed {
    pub note: Id,
}

/// Where a note stands. The marks concern reach, not whether its text may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Active,
    Sealed,
    Archived,
}

/// What a write that changes a note's standing answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteState {
    pub note: Id,
    pub status: Status,
}

/// One note as a read gives it, without its text (`notes.brief.view` gives the text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSeen {
    pub note: Id,
    pub kind: String,
    pub title: String,
    pub tags: Vec<String>,
    pub about: Vec<Id>,
    pub status: Status,
    /// When the Gate stamped its row last (the recording clock): its first version, for a note's row is not written
    /// again when its text is edited.
    pub written: Moment,
    /// Who wrote it, by the stamp.
    pub writer: Id,
    /// Row hole-list-by-edit: when its newest version was stamped (the recording clock): the newest row of its text
    /// (`memory.edit_document` edits it in place), else `written`. Never before `written`.
    pub edited: Moment,
    /// Row turn-names-plan: who stamped its newest version (the actor of `edited`): the one who last edited its text
    /// in place, else `writer`.
    pub editor: Id,
    /// The version its text stands at now (`None`: no read of it is given), and that version as ONE pin where it has
    /// one head: what `memory.read_document_at` takes as `at`.
    pub version: Option<Version>,
    pub pin: Option<OpId>,
    /// The note entity's exact row key (`RowKey::by_id(TABLE_ENTITY, note)`).
    /// What `memory.erase` takes, so a caller need not build it by hand.
    pub key: RowKey,
    /// Where the note stands.
    pub place: Place,
    /// Whether this note holds a granted seal (`notes.approve`) and has not been superseded by an approved fork.
    pub approved: bool,
    /// Who approved this note (`None` when not approved).
    pub approved_by: Option<Id>,
    /// When this note was approved (`None` when not approved).
    pub approved_at: Option<Moment>,
    /// When this note was forked from an approved note (`notes.edit` on an approved note), the id of that note.
    pub fork_of: Option<Id>,
    /// Whether this note is locked for its writer alone (`notes.private_note` / `Level::WriterOnly`).
    #[serde(default, deserialize_with = "read_tail_bool")]
    pub writer_only: bool,
}

/// The order of `notes.list` (row hole-list-by-edit). `written` (and none named): the newest first by when each note
/// was first written; `edited`: the newest first by when each note's newest version was written, so a note edited in
/// place comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ListOrder {
    #[default]
    Written,
    Edited,
}

/// `notes.list`: the notes the caller is shown inside the call's place, the newest first; each filter left out
/// selects every note. `count`: at most so many, never more than `notes.list.count_max` (512 as it ships); `None`:
/// `notes.list.count_default` (64), or with `since` the most (good defaults B9). `order`: newest by first version (`written`, and when
/// left out) or by newest version (`edited`: a note edited in place comes first). `since` (row
/// t29-turn-end-notes-since-start): only the notes whose newest version was stamped at or after that moment (the
/// recording clock: a note written then, or one written before and edited in place since), so a turn's end asks for
/// what was written since its start and not for the place's whole history (`None`: every note).
/// The notes the Engine keeps of its own starts (`leans_on::START_BOOKKEEPING_TAGS`) are given only where `tag` is
/// one of theirs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub kind: Option<String>,
    pub tag: Option<String>,
    pub about: Option<Id>,
    pub count: Option<u32>,
    #[serde(default)]
    pub order: Option<ListOrder>,
    #[serde(default)]
    pub since: Option<Moment>,
    /// When true, hand only notes that are currently approved (`notes.approve`).
    #[serde(default, deserialize_with = "read_tail_bool")]
    pub approved_only: bool,
    /// When true, include notes at the call's place and at every place above it (its project above a room,
    /// and ancestor projects along the project parent chain).
    #[serde(default, deserialize_with = "read_tail_bool")]
    pub include_above: bool,
    /// When `Some(true)`, omit `writer_only` (`notes.private_note`) notes from `notes.list` results.
    #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub exclude_writer_only: Option<bool>,
}

/// `notes.find`: Memory's plain search by words of the title and the text, inside the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindArgs {
    pub words: String,
    pub kind: Option<String>,
    pub count: Option<u32>,
}

/// One note `notes.find` gives, with the score of the core's search; the best first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteFound {
    pub note: NoteSeen,
    pub score: f32,
    /// A piece of the note's text around the words asked for, at most `find_excerpt::EXCERPT_BYTES` long: of its
    /// title or its tags where only they hold one of the words, else the start of its text.
    pub excerpt: String,
}

/// One claim, named as Memory keys it: `claim_key(EntityId(subject), ClaimId(claim))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ClaimNamed {
    pub subject: Id,
    pub claim: Id,
}

/// `notes.cite`: the passage between two cursors of a read of the note's document at `version` cites `claims`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiteArgs {
    pub note: Id,
    pub version: Version,
    pub from: TextCursor,
    pub to: TextCursor,
    pub claims: Vec<ClaimNamed>,
}

/// What `notes.cite` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cited {
    pub note: Id,
    pub citation: Id,
}

/// `notes.uncite`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnciteArgs {
    pub note: Id,
    pub citation: Id,
}

/// One citation as the brief shows it to THIS reader, resolved at the moment of the read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CitationView {
    pub citation: Id,
    /// The passage in `BriefView::text`, in characters; `None` where the anchor no longer maps, and for a hidden one.
    pub span: Option<(u32, u32)>,
    /// The reader's view withholds a cited claim: nothing of it is shown.
    pub hidden: bool,
    /// A cited claim is no longer believed, or its evidence moved since the citation.
    pub stale: bool,
    /// The anchor no longer maps onto the text.
    pub drifted: bool,
    /// How sure the least sure cited claim is as read now, in thousandths; none for a hidden citation and where a
    /// cited claim states no sureness (Memory's claim states none today: always none). Never a made-up number.
    pub confidence: Option<u16>,
    /// The cited claims; empty for a hidden citation.
    pub claims: Vec<ClaimNamed>,
}

/// What `notes.brief.view` answers for a live note, and `notes.archived.view` (the recorded read) for an archived
/// one: the note, its text, and each citation resolved now through the reader's view. A note with no citation
/// reads the same way. `notes.brief.view` of an archived note ends in `notes.archived`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BriefView {
    pub note: NoteSeen,
    pub text: String,
    /// The version of the document the text was read at (a pin for `notes.cite`); `None` where the core's text
    /// door gives a body no read at a version.
    pub version: Option<Version>,
    pub citations: Vec<CitationView>,
}

/// What the two views tell a note's own author beside it, and no other reader: enough to carry the note to another
/// place as it is. A private override is told apart from what the kind gives, so nobody has to guess a default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryFields {
    /// The note's own overrides, as at its birth.
    pub overrides: Overrides,
    /// What its kind gives here, with the Settings applied; of a kind no longer in force, what its notes keep.
    pub kind_defaults: KindDefaults,
    /// The values in force for the note.
    pub in_force: KindDefaults,
    /// The rows it was written from that its author is shown: a reader who is not shown one is not given the note.
    pub written_from: Vec<RowKey>,
    /// How many more it was written from: not shown to its author now, or gone.
    pub not_shown: u32,
    /// Whether it is sealed. An archived note's status does not say.
    pub sealed: bool,
}

// Keep a malformed door source inside the typed call, so the Gate can give
// relay.bad_source instead of a generic form error. Postcard stays strict.
fn missing_source() -> RelaySource {
    RelaySource {
        route: String::new(),
        id: String::new(),
        at: Moment(0),
    }
}

fn read_source<'de, D: serde::Deserializer<'de>>(from: D) -> Result<RelaySource, D::Error> {
    if !from.is_human_readable() {
        return RelaySource::deserialize(from);
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Input {
        Source {
            #[serde(flatten)]
            source: RelaySource,
        },
        Invalid(serde::de::IgnoredAny),
    }
    Ok(match Input::deserialize(from)? {
        Input::Source { source } => source,
        Input::Invalid(_) => missing_source(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStopArgs {
    pub binding: Id,
    pub room: Id,
    #[serde(default = "missing_source", deserialize_with = "read_source")]
    pub source: RelaySource,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStopped {
    pub note: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayKind {
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayEvidence {
    pub kind: RelayKind,
    pub actor: Id,
    pub owner: Id,
    pub binding: Id,
    pub grant: Id,
    pub call: Id,
    pub source: RelaySource,
}

/// `BriefView` is the postcard prefix. Each later field is written only through the last
/// one present. In JSON the note gains `relay` and the view gains `carry` and `row_version`.
#[derive(Clone, Debug, PartialEq)]
pub struct RelayBriefView {
    pub view: BriefView,
    pub relay: Option<RelayEvidence>,
    /// For the note's own author alone.
    pub carry: Option<CarryFields>,
    /// Version of the stored entity row, distinct from the document's frontier.
    pub row_version: Option<Id>,
}

#[derive(Serialize)]
struct AttributedNoteRef<'a> {
    #[serde(flatten)]
    note: &'a NoteSeen,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relay: Option<&'a RelayEvidence>,
}

#[derive(Deserialize)]
struct AttributedNote {
    #[serde(flatten)]
    note: NoteSeen,
    #[serde(default)]
    relay: Option<RelayEvidence>,
}

#[derive(Deserialize)]
struct Brief {
    note: AttributedNote,
    text: String,
    version: Option<Version>,
    citations: Vec<CitationView>,
    #[serde(default)]
    carry: Option<CarryFields>,
    #[serde(default)]
    row_version: Option<Id>,
}

impl Serialize for RelayBriefView {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if !to.is_human_readable() {
            return match (&self.relay, &self.carry, &self.row_version) {
                (None, None, None) => self.view.serialize(to),
                (Some(_), None, None) => (&self.view, &self.relay).serialize(to),
                (relay, Some(_), None) => (&self.view, relay, &self.carry).serialize(to),
                (relay, carry, Some(_)) => {
                    (&self.view, relay, carry, &self.row_version).serialize(to)
                }
            };
        }
        let note = AttributedNoteRef {
            note: &self.view.note,
            relay: self.relay.as_ref(),
        };
        use serde::ser::SerializeStruct;
        let fields =
            4 + usize::from(self.carry.is_some()) + usize::from(self.row_version.is_some());
        let mut brief = to.serialize_struct("BriefView", fields)?;
        brief.serialize_field("note", &note)?;
        brief.serialize_field("text", &self.view.text)?;
        brief.serialize_field("version", &self.view.version)?;
        brief.serialize_field("citations", &self.view.citations)?;
        if self.carry.is_some() {
            brief.serialize_field("carry", &self.carry)?;
        }
        if self.row_version.is_some() {
            brief.serialize_field("row_version", &self.row_version)?;
        }
        brief.end()
    }
}

impl<'de> Deserialize<'de> for RelayBriefView {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if !from.is_human_readable() {
            #[derive(Deserialize)]
            struct Wire {
                view: BriefView,
                #[serde(default, deserialize_with = "read_tail")]
                relay: Option<RelayEvidence>,
                #[serde(default, deserialize_with = "read_tail")]
                carry: Option<CarryFields>,
                #[serde(default, deserialize_with = "read_tail")]
                row_version: Option<Id>,
            }
            let Wire {
                view,
                relay,
                carry,
                row_version,
            } = Wire::deserialize(from)?;
            return Ok(Self {
                view,
                relay,
                carry,
                row_version,
            });
        }
        let Brief {
            note: AttributedNote { note, relay },
            text,
            version,
            citations,
            carry,
            row_version,
        } = Brief::deserialize(from)?;
        Ok(Self {
            view: BriefView {
                note,
                text,
                version,
                citations,
            },
            relay,
            carry,
            row_version,
        })
    }
}

// Postcard's slice reader has no size hint for a one-field tuple only at EOF.
fn read_tail<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    if from.is_human_readable() {
        return Option::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Tail<T> {
        type Value = Option<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a field after the view")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(None);
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::missing_field("a field after the view"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

/// `notes.diary.read`: one note of whoever wrote it. `reason` is the reader's to state or to leave out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryReadArgs {
    pub note: Id,
    #[serde(default)]
    pub reason: String,
}

/// What `notes.diary.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryRead {
    pub note: NoteSeen,
    pub text: String,
}

/// One recorded open of a locked note by another than its writer, as `notes.diary.reads` gives it to the writer.
/// `reason` is empty where the reader stated none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRecord {
    pub note: Id,
    pub reader: Id,
    pub at: Moment,
    pub reason: String,
}

/// What `notes.diary.clear_reads` answers: the note and how many recorded opens were cleared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryReadsCleared {
    pub note: Id,
    pub cleared: u64,
}

/// `notes.review.next`: the notes the Dreamer may read that have no review of their text as it stands, the
/// oldest first. `count`: at most so many (`None`: all).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNextArgs {
    pub count: Option<u32>,
}

/// How a note was read for the Dreamer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadMode {
    Allowed,
    Sealed,
    SealedPad,
}

/// One note for a review: its text in ordered parts, or one part when no cap is set.
/// The per-part limit is `notes.note.max_bytes` with a floor of 4 bytes (`PART_MIN_BYTES`),
/// so even a four-byte UTF-8 character fits and splitting always makes progress.
/// In a sealed pad, scratch lines are blank and `keep` gives the byte range of each keep line
/// in the whole text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NoteForReview {
    pub note: Id,
    pub kind: String,
    pub title: String,
    pub mode: ReadMode,
    pub parts: Vec<String>,
    pub keep: Vec<(u64, u64)>,
    /// The text as read, by the core's hash with the mode's name: hand it back to `notes.review.record`.
    pub text_read: Id,
    /// The note entity's exact row key (`RowKey::by_id(TABLE_ENTITY, note)`).
    pub key: RowKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<Version>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<OpId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_version: Option<Id>,
}

// A multi-head document has no single pin. Omit absent fields only in JSON: each
// element in a postcard vector needs all three option tags, even in the middle.
impl Serialize for NoteForReview {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let binary = !to.is_human_readable();
        let version = binary || self.version.is_some();
        let pin = binary || self.pin.is_some();
        let row = binary || self.row_version.is_some();
        let fields = 8 + usize::from(version) + usize::from(pin) + usize::from(row);
        let mut note = to.serialize_struct("NoteForReview", fields)?;
        note.serialize_field("note", &self.note)?;
        note.serialize_field("kind", &self.kind)?;
        note.serialize_field("title", &self.title)?;
        note.serialize_field("mode", &self.mode)?;
        note.serialize_field("parts", &self.parts)?;
        note.serialize_field("keep", &self.keep)?;
        note.serialize_field("text_read", &self.text_read)?;
        note.serialize_field("key", &self.key)?;
        if version {
            note.serialize_field("version", &self.version)?;
        }
        if pin {
            note.serialize_field("pin", &self.pin)?;
        }
        if row {
            note.serialize_field("row_version", &self.row_version)?;
        }
        note.end()
    }
}

/// The Dreamer's verdict on a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Promote,
    Extract,
    Skip,
}

/// `notes.review.record`: the verdict on one note at the text `text_read` names. A newer review replaces it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewArgs {
    pub note: Id,
    pub text_read: Id,
    pub verdict: Verdict,
    pub importance: u8,
    /// The topic the review names, as the Dreamer classed it.
    pub topic: Option<String>,
}

/// A line's mark on a pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    Keep,
    Scratch,
}

/// `notes.pad.open`: the caller's own pad of one run. Opening it again answers the same pad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadOpenArgs {
    pub run: Id,
}

/// `notes.pad.line`: one more line on the pad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadLineArgs {
    pub pad: Id,
    pub text: String,
    pub mark: Option<Mark>,
    pub pin: bool,
}

/// `notes.pad.mark`: the mark and the pin of the line `line` (0 is the oldest) as they stand after the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadMarkArgs {
    pub pad: Id,
    pub line: u32,
    pub mark: Option<Mark>,
    pub pin: bool,
}

/// What the pad's writes answer: the pad and how many lines it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadState {
    pub pad: Id,
    pub lines: u32,
}

/// `notes.pad.recall`: the lines of a pad that hold every word of the query, the newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadRecallArgs {
    pub pad: Id,
    pub query: String,
}

/// What `notes.pad.recall` answers: `(line, text)` of each line given, and how many more matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadRecalled {
    pub lines: Vec<(u32, String)>,
    pub more: u32,
}

/// `notes.kind.register`: a kind of note with its defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindArgs {
    /// The kind's name: `brief`, or `<pack>/<tag>` for a kind another pack registers.
    pub kind: String,
    /// The name shown to people.
    pub name: String,
    pub extraction: Extraction,
    pub level: Level,
    pub retention: Retention,
    pub archive_after_days: Option<u32>,
}

/// One kind, named.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindNamed {
    pub kind: String,
}

/// One kind in force, as `notes.kind.list` gives it: its defaults with the Settings at its row applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindSeen {
    pub kind: String,
    pub name: String,
    pub shipped: bool,
    pub extraction: Extraction,
    pub level: Level,
    pub retention: Retention,
    pub archive_after_days: Option<u32>,
    pub seal: Seal,
    /// The kind's `notes.kind` row key at this place when registered as a row (`None` for a shipped kind
    /// with no row yet); what `setting.set_at_row` takes for `notes.kind.*` keys.
    pub key: Option<RowKey>,
}

/// One note the monthly review proposed to delete, as `notes.tombstone.proposed` gives it: archived by its kind's
/// time, long archived, linked from nothing, read by nobody. Its title only where the reader is given the note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub note: Id,
    pub title: Option<String>,
    pub archived_at: Moment,
    pub proposed_at: Moment,
    /// The days of its kind's time when it was proposed.
    pub days: u32,
}

/// What a request asks the agent for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditMode {
    /// The change itself (`notes.edit_request.apply`). Both sides hold `notes.edit`.
    Direct,
    /// A suggestion that somebody who edits the note accepts or rejects (`notes.suggest`).
    Suggest,
}

/// Where a request stands. Only an `Open` one still waits for its agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestState {
    Open,
    /// The agent made a suggestion (`EditRequestSeen::suggestion`).
    Suggested,
    /// The agent answered in words and changed nothing (`EditRequestSeen::answer`).
    Answered,
    /// The agent made the change (`EditRequestSeen::applied_version`).
    Applied,
    /// The note was archived, sealed or approved first. A note taken back does not open it again.
    Closed,
}

/// Where a suggestion stands. `Stale` is never stored: it is an open one whose words are gone from the text as it
/// stands at the read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestionState {
    Open,
    Accepted,
    /// Let go by somebody who edits the note, or taken back by its writer: `settled_by` says who.
    Rejected,
    Replaced,
    Stale,
}

/// `notes.edit_request`: asks the live agent `addressed` about the passage `offset..offset + len` (characters of the
/// whole text; `len` 0: a caret) of the note's text at the version `at`, the one it stands at now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestArgs {
    pub note: Id,
    pub at: Version,
    pub offset: usize,
    pub len: usize,
    pub addressed: Id,
    pub instruction: String,
    pub mode: EditMode,
    /// The suggestion on this note that the request goes on from.
    #[serde(default)]
    pub follows: Option<Id>,
    /// The caller's own word for this request: the same word again, with the same request, is the same request.
    pub once_for: String,
}

/// One request, named by its id: what `notes.edit_request` and `notes.edit_request.answer` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestNamed {
    pub request: Id,
}

/// One request as a reader of its note is shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestSeen {
    pub request: Id,
    pub note: Id,
    pub by: Id,
    /// Who the asker acted for; the asker where they acted for nobody else.
    pub for_whom: Id,
    pub addressed: Id,
    pub instruction: String,
    pub mode: EditMode,
    pub follows: Option<Id>,
    pub written: Moment,
    pub state: RequestState,
    /// When it left `Open`; `None` too where who closed it was not given it.
    pub settled_at: Option<Moment>,
    /// The version it was asked at, and where the passage stood in it: a suggestion that answers the request names
    /// these three, and lands on the same characters wherever they stand by then.
    pub at: Version,
    pub offset: usize,
    pub len: usize,
    /// The same characters in the text as it stands; `None`: they are gone, or new ones stand between them.
    pub now: Option<TextRange>,
    /// The words of the passage when it was asked.
    pub before: String,
    pub answer: Option<String>,
    pub suggestion: Option<Id>,
    pub applied_version: Option<Version>,
    pub applied_by: Option<Id>,
}

/// What `notes.edit_request.read` answers: the request, and the passage with the text around it as it stands now.
/// Where the passage is gone, `selected_text` is what it was and there is nothing around it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestView {
    pub request: EditRequestSeen,
    pub selected_text: String,
    pub before_context: String,
    pub after_context: String,
}

/// `notes.edit_request.list`: the requests on one note, the newest first: every open one, and of the settled ones the last
/// that moved. `count` is at least 1, and never more than `notes.list.count_max` are given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestListArgs {
    pub note: Id,
    #[serde(default)]
    pub state: Option<RequestState>,
    pub count: usize,
    /// The last one of the page before: the list goes on after it. One that the same list does not hold (any more) is
    /// followed by nothing; begin again without it.
    #[serde(default)]
    pub after: Option<Id>,
}

/// `notes.edit_request.answer`: for the asked agent alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestAnswerArgs {
    pub request: Id,
    pub words: String,
}

/// `notes.edit_request.apply`: for the asked agent alone; `insert` takes the place of the passage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequestApplyArgs {
    pub request: Id,
    pub insert: String,
}

/// What a change of a note's text through a request or a suggestion answers, in the words of `memory.edit_document`:
/// the note's row, and the version its text stands at with the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentEdited {
    pub key: RowKey,
    pub pin: Option<OpId>,
    pub version: Option<Version>,
    /// Always false: a change whose passage moved on is refused, never carried.
    pub stale: bool,
}

/// `notes.suggest`: `insert` in place of `remove` characters at `offset` of the text of the note `entity` at the
/// version `at`: the one it stands at now, or the one of the request it answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestArgs {
    pub entity: Id,
    pub at: Version,
    pub offset: usize,
    pub remove: usize,
    pub insert: String,
    /// The open request this answers.
    #[serde(default)]
    pub request: Option<Id>,
    #[serde(default)]
    pub reason: Option<String>,
    /// An open suggestion of the caller's own on this note that this one takes the place of.
    #[serde(default)]
    pub replaces: Option<Id>,
}

/// One suggestion, named by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionNamed {
    pub suggestion: Id,
}

/// `notes.suggestion.list`: the suggestions on one note, the newest first: every open one, and of the settled ones the last
/// that moved. `state` is asked of the state as read (`Stale` too). `count` is at least 1, and never more than
/// `notes.list.count_max` are given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionListArgs {
    pub note: Id,
    #[serde(default)]
    pub state: Option<SuggestionState>,
    pub count: usize,
    /// As in [`EditRequestListArgs::after`].
    #[serde(default)]
    pub after: Option<Id>,
}

/// One suggestion as a reader of its note is shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSuggestion {
    pub suggestion: Id,
    pub note: Id,
    pub by: Id,
    pub request: Option<Id>,
    pub written: Moment,
    pub state: SuggestionState,
    /// The version it was written against.
    pub at: Version,
    /// The same characters in the text as it stands; `None`: they are gone, or new ones stand between them.
    pub now: Option<TextRange>,
    /// The words it takes the place of, as they were.
    pub before: String,
    pub insert: String,
    pub reason: Option<String>,
    pub settled_by: Option<Id>,
}

/// `notes.suggestion.reject`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionRejectArgs {
    pub suggestion: Id,
    #[serde(default)]
    pub reason: Option<String>,
}

/// One suggestion in `NoteHead`: no word of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionPulse {
    pub suggestion_id: Id,
    pub state: SuggestionState,
    pub by: Id,
    /// When it was written, or settled.
    pub at: Moment,
}

/// One request in `NoteHead`: no word of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestPulse {
    pub request_id: Id,
    pub state: RequestState,
    pub addressed: Id,
    pub mode: EditMode,
    /// When it was written, or settled.
    pub at: Moment,
}

/// What `notes.head.read` answers: where a note's text, requests and suggestions stand, and not one word of them.
/// `revision` grows with every change of a request or a suggestion, also of one that is not among those given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteHead {
    pub note: Id,
    pub version: Version,
    pub pin: Option<OpId>,
    /// Who made the newest change of the text, and when, as `NoteSeen` says it.
    pub editor: Id,
    pub edited: Moment,
    pub revision: u64,
    pub last_suggestion_id: Option<Id>,
    pub last_request_id: Option<Id>,
    /// The version the last accepted suggestion or applied request left.
    pub last_edit_version: Option<Version>,
    /// The ones that moved last, the newest first.
    pub suggestions: Vec<SuggestionPulse>,
    pub requests: Vec<RequestPulse>,
}

/// `notes.attachment.view`: a note a message carries, and the version it was carried at where one was named.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentArgs {
    pub note: Id,
    #[serde(default)]
    pub pin: Option<Version>,
}

/// What `notes.attachment.view` answers: what a message shows of a live note this reader reads. No word of its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteAttachmentView {
    pub note: Id,
    pub title: String,
    pub kind: String,
    pub place: Place,
    /// The note stands at the call's own place, and for every reader of that place.
    pub shared_at_place: bool,
    /// Always true: a version that is none of the note's own line is refused, and nothing of the note is said.
    pub pin_valid: bool,
    /// The row that tells whether the note was erased (`kinds::WITNESS`). A note written before version 0.21.0 may
    /// have none.
    pub witness_key: RowKey,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. A job's
/// verb reads nothing of its `args` and answers a count.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::body::fills::{ArtifactAsked, CarryAsked, Carried, FileMade, Pinned, Unit, VersionAsked, VersionSeen};
    use crate::board_section_forms::{SectionAnswer, SectionRequest};
    w.form::<CreateArgs>(names::CREATE_ARGS);
    w.form::<Created>(names::CREATED);
    w.form::<EditArgs>(names::EDIT_ARGS);
    w.form::<Edited>(names::EDITED);
    w.form::<NoteNamed>(names::NOTE_NAMED);
    w.form::<NoteState>(names::NOTE_STATE);
    w.form::<CiteArgs>(names::CITE_ARGS);
    w.form::<Cited>(names::CITED);
    w.form::<UnciteArgs>(names::UNCITE_ARGS);
    w.form::<RelayBriefView>(names::BRIEF_VIEW);
    w.form::<RelayStopArgs>(names::RELAY_STOP_ARGS);
    w.form::<RelayStopped>(names::RELAY_STOPPED);
    w.form::<DiaryReadArgs>(names::DIARY_READ_ARGS);
    w.form::<DiaryRead>(names::DIARY_READ);
    w.form::<Vec<ReadRecord>>(names::READ_RECORDS);
    w.form::<DiaryReadsCleared>(names::DIARY_READS_CLEARED);
    w.form::<ReviewNextArgs>(names::REVIEW_NEXT_ARGS);
    w.form::<Vec<NoteForReview>>(names::NOTES_FOR_REVIEW);
    w.form::<ReviewArgs>(names::REVIEW_ARGS);
    w.form::<PadOpenArgs>(names::PAD_OPEN_ARGS);
    w.form::<PadLineArgs>(names::PAD_LINE_ARGS);
    w.form::<PadMarkArgs>(names::PAD_MARK_ARGS);
    w.form::<PadState>(names::PAD_STATE);
    w.form::<PadRecallArgs>(names::PAD_RECALL_ARGS);
    w.form::<PadRecalled>(names::PAD_RECALLED);
    w.form::<KindArgs>(names::KIND_ARGS);
    w.form::<KindNamed>(names::KIND_NAMED);
    w.form::<Nothing>(names::NOTHING);
    w.form::<Vec<Proposed>>(names::PROPOSED);
    w.form::<Vec<KindSeen>>(names::KINDS);
    w.form::<ListArgs>(names::LIST_ARGS);
    w.form::<Vec<NoteSeen>>(names::NOTES);
    w.form::<FindArgs>(names::FIND_ARGS);
    w.form::<Vec<NoteFound>>(names::FOUND);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
    w.form::<ArtifactAsked>(names::ARTIFACT_ASKED);
    w.form::<VersionAsked>(names::VERSION_ASKED);
    w.form::<CarryAsked>(names::CARRY_ASKED);
    w.form::<Vec<VersionSeen>>(names::ARTIFACT_VERSIONS);
    w.form::<Vec<Unit>>(names::ARTIFACT_UNITS);
    w.form::<Carried>(names::CARRIED);
    w.form::<FileMade>(names::FILE_MADE);
    w.form::<Pinned>(names::PINNED);
    w.form::<EditRequestArgs>(names::EDIT_REQUEST_ARGS);
    w.form::<EditRequestNamed>(names::EDIT_REQUEST_NAMED);
    w.form::<EditRequestView>(names::EDIT_REQUEST_VIEW);
    w.form::<EditRequestListArgs>(names::EDIT_REQUEST_LIST_ARGS);
    w.form::<Vec<EditRequestSeen>>(names::EDIT_REQUESTS);
    w.form::<EditRequestAnswerArgs>(names::EDIT_REQUEST_ANSWER_ARGS);
    w.form::<EditRequestApplyArgs>(names::EDIT_REQUEST_APPLY_ARGS);
    w.form::<DocumentEdited>(names::DOCUMENT_EDITED);
    w.form::<SuggestArgs>(names::SUGGEST_ARGS);
    w.form::<SuggestionNamed>(names::SUGGESTION_NAMED);
    w.form::<SuggestionListArgs>(names::SUGGESTION_LIST_ARGS);
    w.form::<Vec<NoteSuggestion>>(names::SUGGESTIONS);
    w.form::<SuggestionRejectArgs>(names::SUGGESTION_REJECT_ARGS);
    w.form::<NoteHead>(names::NOTE_HEAD);
    w.form::<AttachmentArgs>(names::ATTACHMENT_ARGS);
    w.form::<NoteAttachmentView>(names::ATTACHMENT_VIEW);
    w.form::<()>(names::CORE_FRAME);
    w.form::<u64>(names::COUNTED);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}
