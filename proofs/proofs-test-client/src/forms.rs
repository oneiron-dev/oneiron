//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`)
//! and the output bytes of each verb, encoded with postcard. The core never reads them; their names
//! in the declaration are [`names`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const PUT_ARGS: Name = Name::new("notes.form.put_args");
    pub const PUT_OUTPUT: Name = Name::new("notes.form.put_output");
    pub const ARCHIVE_ARGS: Name = Name::new("notes.form.archive_args");
    pub const ARCHIVE_OUTPUT: Name = Name::new("notes.form.archive_output");
    pub const LIST_ARGS: Name = Name::new("notes.form.list_args");
    pub const FIND_ARGS: Name = Name::new("notes.form.find_args");
    pub const NOTES: Name = Name::new("notes.form.notes");
    pub const FOUND: Name = Name::new("notes.form.found");
    pub const DIGEST_ARGS: Name = Name::new("notes.form.digest_args");
    pub const DIGESTS: Name = Name::new("notes.form.digests");
    /// The job's verb takes nothing but its frame (the Gate puts a due row's cursor in `args`) and
    /// answers how many notes it counted (a `u64`).
    pub const COUNT_ARGS: Name = Name::new("notes.form.count_args");
    pub const COUNTED: Name = Name::new("notes.form.counted");
}

/// `notes.note.put`: the note's text. Its place is the call's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutArgs {
    pub text: String,
}

/// What `put` answers: the new note's id and the length of its text in bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutOutput {
    pub note: Id,
    pub bytes: u64,
}

/// `notes.note.archive`: the note to take out of `list` and `find`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveArgs {
    pub note: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveOutput {
    pub note: Id,
}

/// `notes.note.list`: how many of the newest; `None` reads `notes.list.default_count`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ListArgs {
    pub count: Option<u32>,
}

/// `notes.note.find`: the words to search for, and how many; `None` reads `notes.list.default_count`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindArgs {
    pub words: String,
    pub count: Option<u32>,
}

/// One note as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSeen {
    pub note: Id,
    pub text: String,
    /// When the Gate stamped it (the recording clock).
    pub written: Moment,
    /// Who wrote it, by the stamp.
    pub writer: Id,
}

/// One note that `find` gives, with the score the core's search gave it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteFound {
    pub note: NoteSeen,
    pub score: f32,
}

/// `notes.digest.read`: no arguments; the digests are those at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DigestArgs {}

/// One digest as `notes.digest.read` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestSeen {
    /// Days since 1 January 1970, on the recording clock.
    pub day: u64,
    pub count: u64,
}
