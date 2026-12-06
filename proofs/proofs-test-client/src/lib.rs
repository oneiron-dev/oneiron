//! The **notes** pack: a person or an agent keeps short notes in a project; they can be found
//! again; a daily count is kept. Small on purpose: it is the plan's test of the core (DESIGN.md
//! 4.3 item 1, "It is added with no hand edit of the core"; item 16, its own check runs alone).
//!
//! A host adds the pack to a build with two calls and nothing else: [`declaration`] (the data the
//! core carries it by, DESIGN.md 4.2) and [`body`] (the compiled body, DESIGN.md 4.6, fourth form).
//!
//! It leans only on the pack contract (`core_pack`), on the types the contract's own types are made
//! of (Store's row types, Register's names, Scope's places, Setting's keys, Schedule's jobs, Grant's
//! role names), and on Memory's public door for the record it keeps (DESIGN.md 4.3 item 5: "Memory's
//! shapes and indexes"). It does not depend on the Gate: the Gate reaches it at run time through
//! `core_pack_api::CompiledBody`.
//!
//! What it declares:
//! - kinds: [`kinds::NOTE`], a record of Memory's shape whose text is indexed by words, and
//!   [`kinds::DIGEST`], a plain table of its own, one row per day and place;
//! - verbs: put, archive, list, find, and the digest's read ([`verbs`]);
//! - Setting keys: how many a list gives, the cap on a note's length, the digest's cadence ([`keys`]);
//! - the job [`JOB_DIGEST_COUNT`], the hook [`HOOK_ANNOTATE_LENGTH`], its words ([`words`]), role
//!   presets, the Grant it asks for itself and one file for models (`PACK.md`).

mod body;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::NotesBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("notes");

/// Its kinds of row and the table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A note: a record of Memory's shape. Its rows live in Memory's record table (memory-2).
    pub const NOTE: Name = Name::new("notes.note");
    /// One row per day and place: how many notes were written there that day.
    pub const DIGEST: Name = Name::new("notes.digest");
    pub const TABLE_DIGEST: Name = Name::new("notes.digest");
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

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How many notes `list` and `find` give when the caller names no number.
    pub const DEFAULT_COUNT: Name = Name::new("notes.list.default_count");
    /// The most bytes a note's text may have.
    pub const MAX_BYTES: Name = Name::new("notes.note.max_bytes");
    /// The cadence of the digest's job.
    pub const DIGEST_EVERY: Name = Name::new("notes.digest.every");
}

/// The job that counts the notes written since the last digest and writes the digest rows.
pub const JOB_DIGEST_COUNT: Name = Name::new("notes.digest.count");

/// The hook after `put` that annotates the receipt with the note's length.
pub const HOOK_ANNOTATE_LENGTH: Name = Name::new("notes.note.annotate_length");

/// The one effect its writes reach: the rows of notes change. Unguarded.
pub const EFFECT_NOTE_ROWS: Name = Name::new("notes.note_rows");

/// The effect of the job's verb: the digest rows change. Unguarded.
pub const EFFECT_DIGEST_ROWS: Name = Name::new("notes.digest_rows");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("notes.input_unreadable");
    /// A note with no text.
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

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> NotesBody {
    NotesBody::new()
}
