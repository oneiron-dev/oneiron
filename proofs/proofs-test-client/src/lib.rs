//! A small pack installed alongside the core in Gate tests. Hosts register [`declaration`]
//! and [`body`]. Notes use Memory's record shape, so the core can still search and erase
//! them when the compiled body is unavailable. Daily digests use a separate table.

mod body;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::NotesBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("notes");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A note: a record of Memory's shape. Its rows live in Memory's record table (memory-2).
    pub const NOTE: Name = Name::new("notes.note");
    /// One row per day and place: how many notes were written there that day.
    pub const DIGEST: Name = Name::new("notes.digest");
    pub const TABLE_DIGEST: Name = DIGEST;
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const PUT: Name = Name::new("notes.note.put");
    pub const ARCHIVE: Name = Name::new("notes.note.archive");
    pub const LIST: Name = Name::new("notes.note.list");
    pub const FIND: Name = Name::new("notes.note.find");
    pub const DIGEST_READ: Name = Name::new("notes.digest.read");
}

pub mod keys {
    use core_pack_api::base::register::Name;
    /// How many notes `list` and `find` give when the caller names no number.
    pub const DEFAULT_COUNT: Name = Name::new("notes.list.default_count");
    /// The most bytes a note's text may have.
    pub const MAX_BYTES: Name = Name::new("notes.note.max_bytes");
    /// The cadence of the digest's job.
    pub const DIGEST_EVERY: Name = Name::new("notes.digest.every");
}

pub const JOB_DIGEST_COUNT: Name = Name::new("notes.digest.count");

pub const HOOK_ANNOTATE_LENGTH: Name = Name::new("notes.note.annotate_length");

pub const EFFECT_NOTE_ROWS: Name = Name::new("notes.note_rows");

pub const EFFECT_DIGEST_ROWS: Name = Name::new("notes.digest_rows");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("notes.input_unreadable");
    pub const NOTE_EMPTY: Name = Name::new("notes.note_empty");
    /// A note longer than the cap in force (`notes.note.max_bytes`).
    pub const NOTE_TOO_LONG: Name = Name::new("notes.note_too_long");
    /// No note with that id at the call's place.
    pub const NO_SUCH_NOTE: Name = Name::new("notes.no_such_note");
    /// The body was called with a name that is not one of its verbs, jobs or hooks.
    pub const NO_SUCH_ENTRY: Name = Name::new("notes.no_such_entry");
    /// A hook's point does not carry the result of `put`.
    pub const HOOK_POINT_UNREADABLE: Name = Name::new("notes.hook_point_unreadable");

    pub const ALL: &[Name] = &[INPUT_UNREADABLE, NOTE_EMPTY, NOTE_TOO_LONG, NO_SUCH_NOTE, NO_SUCH_ENTRY, HOOK_POINT_UNREADABLE];
}

pub fn body() -> NotesBody {
    NotesBody::new()
}
