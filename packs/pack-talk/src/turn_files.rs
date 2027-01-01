//! A file part of a turn: the forms a post, a read and the take-out say it in, and the one row it stands in.
//!
//! The turn holds no bytes. A part names one version of a file the vault keeps (`artifacts.version`, the artifacts
//! pack's) by its pin, and the part's row holds the ids and the numbers of that pin alone. The file's name and media
//! type are words; a version's never change, so they are read from the version's own row at each read, under the
//! reader's own view. An erase of the file takes them with the bytes, and no copy of either stays in the turn.

use crate::forms::{
    ChoiceSelection, End, PartArgs, PostArgs, QuoteArgs, TurnPlacing, ViewAnchor, ViewPart,
    read_tail,
};
use crate::kept_forms::turn_row_key;
use crate::kinds;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::document::Version;
use core_pack_api::rows::store::{BlobHash, RowKey};
pub use forms_talk::{
    CommentSeen, FileFacts, FilePartSeen, FileState, NotePartFacts, NotePartSeen, NotePartState,
    TurnNotes, ViewRow, ViewSeen,
};
use serde::de::Error;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The purpose of a part's id: the act that posted it and its place among that post's files.
const PURPOSE_FILE: Purpose = Purpose::new("talk.turn.file");

/// The id of the file that is the `index`th of those the act `act` posted.
pub fn part_id(act: Id, index: u32) -> Id {
    Id::of(
        PURPOSE_FILE,
        &[act.to_stored().as_slice(), index.to_be_bytes().as_slice()],
    )
}

/// The prefix of the rows of a turn's file parts: under the turn's kept key, so they go with the turn's erase.
pub fn rows_prefix(room: Id, turn: Id) -> Vec<u8> {
    [turn_row_key(room, turn).key.as_slice(), b"/file/"].concat()
}

pub fn row_key(room: Id, turn: Id, part: Id) -> RowKey {
    let key = [rows_prefix(room, turn), part.to_stored().to_vec()].concat();
    RowKey::new(kinds::TURN_FILE, key)
}

/// One version of a kept file by its pin, as the act that kept it answered it (`artifacts.upload`, `artifacts.copy`),
/// and what whoever posts it states of it. The Engine opens no file: what is stated is kept as stated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    pub file: Id,
    pub version: u64,
    /// The hash and the length of the version's bytes, whole.
    pub hash: BlobHash,
    pub bytes: u64,
    /// In pixels, of a picture or a video.
    #[serde(default)]
    pub width: Option<u64>,
    #[serde(default)]
    pub height: Option<u64>,
    /// In milliseconds, of a video or an audio file.
    #[serde(default)]
    pub length_ms: Option<u64>,
}

/// A file among the texts of one post.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedFile {
    /// How many of the post's text parts stand before it.
    pub after: u32,
    pub part: FilePart,
    /// The poster says that the file is kept at another place than the turn's, and the post does not look for it at
    /// this one. A file kept in a room inside the turn's place is posted so.
    pub elsewhere: bool,
}

/// The purpose of a note part's id: the act that posted it and its place among that post's notes.
const PURPOSE_NOTE: Purpose = Purpose::new("talk.turn.note");

/// The id of the note part that is the `index`th of those the act `act` posted.
pub fn note_part_id(act: Id, index: u32) -> Id {
    Id::of(
        PURPOSE_NOTE,
        &[act.to_stored().as_slice(), index.to_be_bytes().as_slice()],
    )
}

/// The prefix of the rows of a turn's note parts: under the turn's kept key, so they go with the turn's erase.
pub fn note_rows_prefix(room: Id, turn: Id) -> Vec<u8> {
    [turn_row_key(room, turn).key.as_slice(), b"/note/"].concat()
}

pub fn note_row_key(room: Id, turn: Id, part: Id) -> RowKey {
    let key = [note_rows_prefix(room, turn), part.to_stored().to_vec()].concat();
    RowKey::new(kinds::TURN_NOTE, key)
}

/// A note as a post's JSON names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePart {
    pub note: Id,
    /// The version it is carried at; none: the note as it stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Version>,
    /// What the poster's page shows of the note. It is taken so that a page may send its part as it holds it, and
    /// dropped here: each read takes both from the note, under the reader's own view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// A note among the texts and the files of one post. Its bytes hold every field: it stands in a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedNote {
    /// How many of the post's text parts stand before it.
    pub after: u32,
    /// How many of the files and notes between the same two texts stand before it.
    pub slot: u32,
    pub note: Id,
    pub pin: Option<Version>,
}

/// The body of a `talk.turn.note` row: one note part of a turn. It names the note and holds no word of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    /// It stands before the turn's message of this order, and after every message of a smaller one.
    pub order: u32,
    /// Its place among the turn's notes.
    pub index: u32,
    /// How many of the turn's files and notes of the same `order` stand before it, files taken out since among them.
    pub slot: u32,
    /// The note stood at the turn's own place when it was posted.
    pub here: bool,
    pub note: Id,
    pub pin: Option<Version>,
    /// The row that stands while the note does: what an erase of the note is asked by.
    pub witness_key: Option<RowKey>,
}

/// Presentation of a text part, not a second part to index. `at` counts only texts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedView {
    pub at: u32,
    pub view: ViewPart,
}

/// The turn and first message identify a part even when two machines continue a turn
/// at the same order. Block ids are relative to that stable part, not to a page or frame.
pub fn view_part_id(turn: Id, message: Id) -> Id {
    Id::of(
        Purpose::new("talk.turn.view"),
        &[&turn.to_stored(), &message.to_stored()],
    )
}

pub fn block_id(part: Id, index: u32) -> Id {
    Id::of(
        Purpose::new("talk.turn.view.block"),
        &[&part.to_stored(), &index.to_be_bytes()],
    )
}

pub fn view_key(room: Id, turn: Id, part: Id) -> RowKey {
    let key = [
        turn_row_key(room, turn).key.as_slice(),
        b"/view/",
        &part.to_stored(),
    ]
    .concat();
    RowKey::new(kinds::TURN_VIEW, key)
}

/// The input of `talk.turn.post`. In the bytes a post of texts alone is [`PostArgs`] and nothing more, as every caller
/// writes it; its files, in the order they are shown, follow it. In JSON a file stands among the `parts`, where the
/// turn shows it: `{"text": ..}`, `{"file": ..}`, `{"file": .., "elsewhere": true}`, `{"note": ..}`, `{"text": ..}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostInput {
    pub post: PostArgs,
    pub files: Vec<PlacedFile>,
    /// The words this post ends its turn with are the host's own, not the author's: the turn then reads
    /// `forms::TurnMark::HostEnded`, the one mark a post can give. In the bytes it follows the files, and there and in
    /// JSON it is written only when it is true.
    pub host_ended: bool,
    pub views: Vec<PlacedView>,
    pub comment: Option<ViewAnchor>,
    pub choice: Option<ChoiceSelection>,
    /// The notes it carries, in the order they are shown. In the bytes they stand last, and only when there are some.
    pub notes: Vec<PlacedNote>,
}

/// Whether the files and the notes stand in the order of the texts, each between two of them or at an end, and every
/// note's `slot` is a place among those it stands with.
fn in_order(files: &[PlacedFile], notes: &[PlacedNote], texts: usize) -> bool {
    let fits = |last: Option<u32>| last.is_none_or(|after| after as usize <= texts);
    let in_its_place = |beside: &[PlacedNote]| {
        let after = beside[0].after;
        let files = files.partition_point(|file| file.after <= after)
            - files.partition_point(|file| file.after < after);
        beside.is_sorted_by(|a, b| a.slot < b.slot)
            && (beside[beside.len() - 1].slot as usize) < beside.len() + files
    };
    files.is_sorted_by_key(|file| file.after)
        && notes.is_sorted_by_key(|note| note.after)
        && fits(files.last().map(|file| file.after))
        && fits(notes.last().map(|note| note.after))
        && notes.chunk_by(|a, b| a.after == b.after).all(in_its_place)
}

const OUT_OF_ORDER: &str = "expected files and notes in the order of the texts they stand between";

/// One part of a post's JSON as it is written.
#[derive(Serialize)]
#[serde(untagged)]
enum PartOut<'a> {
    Words {
        text: &'a str,
        quote: Option<QuoteArgs>,
        #[serde(skip_serializing_if = "Option::is_none")]
        view: Option<&'a ViewPart>,
    },
    File {
        file: &'a FilePart,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        elsewhere: bool,
    },
    Note {
        note: NotePart,
    },
}

impl Serialize for PostInput {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let PostInput {
            post,
            files,
            host_ended,
            views,
            comment,
            choice,
            notes,
        } = self;
        let extended =
            !views.is_empty() || comment.is_some() || choice.is_some() || !notes.is_empty();
        if files.is_empty() && !host_ended && !extended {
            return post.serialize(to);
        }
        if !to.is_human_readable() {
            if !notes.is_empty() {
                return (post, files, host_ended, views, comment, choice, notes).serialize(to);
            }
            if extended {
                return (post, files, host_ended, views, comment, choice).serialize(to);
            }
            if *host_ended {
                return (post, files, host_ended).serialize(to);
            }
            return (post, files).serialize(to);
        }
        if !in_order(files, notes, post.parts.len()) {
            return Err(serde::ser::Error::custom(OUT_OF_ORDER));
        }
        let mut parts = Vec::with_capacity(post.parts.len() + files.len() + notes.len());
        let mut files = files.iter().peekable();
        let mut notes = notes.iter().peekable();
        let mut views = views.iter().peekable();
        for before in 0..=post.parts.len() {
            for slot in 0.. {
                let here = |note: &&PlacedNote| note.after as usize == before && note.slot == slot;
                if let Some(placed) = notes.next_if(here) {
                    parts.push(PartOut::Note {
                        note: NotePart {
                            note: placed.note,
                            pin: placed.pin.clone(),
                            title: None,
                            kind: None,
                        },
                    });
                } else if let Some(placed) = files.next_if(|file| file.after as usize == before) {
                    parts.push(PartOut::File {
                        file: &placed.part,
                        elsewhere: placed.elsewhere,
                    });
                } else {
                    break;
                }
            }
            if let Some(part) = post.parts.get(before) {
                let view = views.next_if(|v| v.at as usize == before).map(|v| &v.view);
                parts.push(PartOut::Words {
                    text: &part.text,
                    quote: part.quote,
                    view,
                });
            }
        }
        if views.peek().is_some() {
            return Err(serde::ser::Error::custom("expected views in text order"));
        }
        let fields = 4
            + usize::from(*host_ended)
            + usize::from(comment.is_some())
            + usize::from(choice.is_some());
        let mut input = to.serialize_struct("PostInput", fields)?;
        input.serialize_field("placing", &post.placing)?;
        input.serialize_field("parts", &parts)?;
        input.serialize_field("end", &post.end)?;
        input.serialize_field("level", &post.level)?;
        if *host_ended {
            input.serialize_field("host_ended", host_ended)?;
        }
        if let Some(comment) = comment {
            input.serialize_field("comment", comment)?;
        }
        if let Some(choice) = choice {
            input.serialize_field("choice", choice)?;
        }
        input.end()
    }
}

/// A post's JSON as it is read: every field by its name, for the door's schema walker.
#[derive(Deserialize)]
struct PostText {
    placing: TurnPlacing,
    parts: Vec<PartText>,
    end: End,
    #[serde(default)]
    level: Option<u8>,
    #[serde(default)]
    host_ended: Option<bool>,
    #[serde(default)]
    comment: Option<ViewAnchor>,
    #[serde(default)]
    choice: Option<ChoiceSelection>,
}

/// One part of that JSON: a text, with what it quotes, a file or a note.
#[derive(Deserialize)]
struct PartText {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    quote: Option<QuoteArgs>,
    #[serde(default)]
    file: Option<FilePart>,
    #[serde(default)]
    note: Option<NotePart>,
    #[serde(default)]
    view: Option<ViewPart>,
    #[serde(default)]
    elsewhere: bool,
}

impl PostText {
    /// The post with each file and note taken out from between its texts, as the bytes hold it.
    fn apart<E: Error>(self) -> Result<PostInput, E> {
        let (mut parts, mut files) = (Vec::with_capacity(self.parts.len()), Vec::new());
        let (mut views, mut notes) = (Vec::new(), Vec::new());
        // How many files and notes stand since the last text.
        let mut slot = 0;
        for part in self.parts {
            let after = u32::try_from(parts.len()).unwrap_or(u32::MAX);
            match part {
                PartText {
                    text: Some(text),
                    quote,
                    file: None,
                    note: None,
                    elsewhere: false,
                    view,
                } => {
                    if let Some(view) = view {
                        views.push(PlacedView {
                            at: parts.len() as u32,
                            view,
                        });
                    }
                    parts.push(PartArgs { text, quote });
                    slot = 0;
                }
                PartText {
                    text: None,
                    quote: None,
                    file: Some(part),
                    note: None,
                    view: None,
                    elsewhere,
                } => {
                    files.push(PlacedFile {
                        after,
                        part,
                        elsewhere,
                    });
                    slot += 1;
                }
                PartText {
                    text: None,
                    quote: None,
                    file: None,
                    note: Some(NotePart { note, pin, .. }),
                    view: None,
                    elsewhere: false,
                } => {
                    notes.push(PlacedNote {
                        after,
                        slot,
                        note,
                        pin,
                    });
                    slot += 1;
                }
                PartText {
                    text: None,
                    file: None,
                    note: None,
                    ..
                } => return Err(E::missing_field("text")),
                _ => {
                    return Err(E::custom(
                        "a part is a text, with what it quotes, a file, kept here or elsewhere, or a note, and one of them alone",
                    ));
                }
            }
        }
        let post = PostArgs {
            placing: self.placing,
            parts,
            end: self.end,
            level: self.level,
        };
        Ok(PostInput {
            post,
            files,
            host_ended: self.host_ended.unwrap_or_default(),
            views,
            comment: self.comment,
            choice: self.choice,
            notes,
        })
    }
}

impl<'de> Deserialize<'de> for PostInput {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            return PostText::deserialize(from)?.apart();
        }
        #[derive(Deserialize)]
        struct Wire {
            post: PostArgs,
            #[serde(deserialize_with = "read_tail")]
            files: Vec<PlacedFile>,
            #[serde(deserialize_with = "read_tail")]
            host_ended: bool,
            #[serde(deserialize_with = "read_tail")]
            views: Vec<PlacedView>,
            #[serde(deserialize_with = "read_tail")]
            comment: Option<ViewAnchor>,
            #[serde(deserialize_with = "read_tail")]
            choice: Option<ChoiceSelection>,
            #[serde(deserialize_with = "read_tail")]
            notes: Vec<PlacedNote>,
        }
        let Wire {
            post,
            files,
            host_ended,
            views,
            comment,
            choice,
            notes,
        } = Wire::deserialize(from)?;
        if !in_order(&files, &notes, post.parts.len()) {
            return Err(D::Error::custom(OUT_OF_ORDER));
        }
        Ok(PostInput {
            post,
            files,
            host_ended,
            views,
            comment,
            choice,
            notes,
        })
    }
}

/// The body of a `talk.turn.file` row: one file part of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRow {
    /// It stands before the turn's message of this order, and after every message of a smaller one.
    pub order: u32,
    /// Its place among the turn's files, for those that stand between the same two messages.
    pub index: u32,
    /// The file is kept at the turn's own place, so whoever is shown the turn may read it. False: at another place.
    pub here: bool,
    /// `None`: the part was taken out of the turn. The row stays, so a second machine learns of it.
    pub part: Option<FilePart>,
}

/// The files of one turn as a read gives them. Its notes ride here inside this crate alone: a read's answer gives them
/// beside the files ([`TurnNotes`]), and a turn of notes and nothing else stands among no answer's files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFiles {
    pub turn: Id,
    /// In the order the turn shows them.
    pub parts: Vec<FilePartSeen>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewSeen>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<CommentSeen>,
    #[serde(skip)]
    pub notes: Vec<NotePartSeen>,
}

impl TurnFiles {
    pub(crate) fn of(turn: Id) -> Self {
        Self {
            turn,
            parts: Vec::new(),
            views: Vec::new(),
            comments: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Whether it holds anything an answer gives among the files.
    pub(crate) fn holds_files(&self) -> bool {
        !self.parts.is_empty() || !self.views.is_empty() || !self.comments.is_empty()
    }
}

/// `talk.read.turn_file`: a stretch of the bytes of one file part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFileArgs {
    pub room: Id,
    pub turn: Id,
    pub part: Id,
    /// The first byte of the stretch, counted from 0.
    pub from: u64,
    /// At most this many bytes; `None`: to the end.
    #[serde(default)]
    pub len: Option<u64>,
}

/// What it answers: the stretch, and what names the whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRead {
    /// The hash and the length of the WHOLE of the file's bytes.
    pub hash: BlobHash,
    pub total: u64,
    pub name: String,
    pub media_type: String,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// `talk.turn.file.take_out`, and what it answers: the part that no longer stands in its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileNamed {
    pub room: Id,
    pub turn: Id,
    pub part: Id,
}
