//! The **clipboard** pack: what a person copies on their machine is kept as clips, in a place of that person's own;
//! the clips are listed newest first, found by their words, removed by the person, and cleaned up by the person's
//! switches (by size, by age, on low disk).
//!
//! A host adds it with [`declaration`] and [`body`]. Every name the pack declares is a constant here.

mod body;
mod cleanup;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_body;

pub use body::{ClipboardBody, MARKS_CEILING, is_private};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("clipboard");

/// Its one kind of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One clip: a record of Memory's shape (the copied text, indexed by words; the copying machine's time in its
    /// fields). Two copies of the same text are two clips.
    pub const CLIP: Name = Name::new("clipboard.clip");
    /// One row per clip whose delete waits on the Owner's word: no content, keyed `<clip id>/asked`, written from its
    /// clip, read by the readers of its clip and by nobody else, deleted and erased with its clip. The clean-up
    /// asks once per clip: such a clip is not selected again and stops no clip behind it. `clipboard.remove` reads
    /// only the caller's own row, and only to ask no second time; another caller's row stops nothing.
    pub const DELETE_ASKED: Name = Name::new("clipboard.delete_asked");
    pub const TABLE_DELETE_ASKED: Name = Name::new("clipboard.delete_asked");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Keep one ordinary text copy as a clip at the call's place (the host's watcher calls it as the person).
    pub const CAPTURE: Name = Name::new("clipboard.capture");
    /// The clips at the call's place, newest first by the recording clock of the machine each capture was applied on.
    pub const LIST: Name = Name::new("clipboard.list");
    /// The clips at the call's place whose words match.
    pub const FIND: Name = Name::new("clipboard.find");
    /// Remove one clip, a span of copy times, or all, at the call's place.
    pub const REMOVE: Name = Name::new("clipboard.remove");
    /// The clean-up job's verb.
    pub const CLEANUP: Name = Name::new("clipboard.cleanup");
}

/// The one effect its writes reach: the rows of clips change. Unguarded.
pub const EFFECT_CLIP_ROWS: Name = Name::new("clipboard.clip_rows");

/// The clean-up job: the same name as its verb.
pub const JOB_CLEANUP: Name = verbs::CLEANUP;

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. True: a copy marked only as transient goes the private way.
    pub const TRANSIENT_IS_PRIVATE: Name = Name::new("clipboard.transient_is_private");
    /// RISKY. The marks of a copy that make it private: such a copy is refused and writes no clip.
    pub const PRIVATE_MARKS: Name = Name::new("clipboard.private_marks");
    /// Capture on or off.
    pub const CAPTURE: Name = Name::new("clipboard.capture");
    /// The most bytes of clip text kept; absent: nothing is cleaned by size; zero is a real size.
    pub const CLEANUP_SIZE_BYTES: Name = Name::new("clipboard.cleanup.size_bytes");
    /// Clips older than this many days are cleaned; absent: nothing is cleaned by age.
    pub const CLEANUP_AGE_DAYS: Name = Name::new("clipboard.cleanup.age_days");
    /// The low-disk arm of the clean-up on or off. The arm does nothing until a job is handed the free room (G159).
    pub const CLEANUP_LOW_DISK: Name = Name::new("clipboard.cleanup.low_disk");
    /// The free room under which the low-disk arm acts; absent: nothing is cleaned for want of room.
    pub const CLEANUP_LOW_DISK_FREE_BYTES: Name = Name::new("clipboard.cleanup.low_disk_free_bytes");
    /// The clean-up job's cadence (a trigger value; every 60 seconds by default).
    pub const CLEANUP_EVERY: Name = Name::new("clipboard.cleanup.every");
    /// How often the host's watcher looks for a new copy, in milliseconds (read by the host, not by this body).
    pub const WATCH_POLL_MS: Name = Name::new("clipboard.watch.poll_ms");
}

/// The words of its refusals. Its receipts carry no word of the pack's: an answer cannot name one (CLIP-N3).
pub mod words {
    use core_pack_api::base::register::Name;
    /// A copy that carries a private mark: nothing is written.
    pub const PRIVATE_COPY: Name = Name::new("clipboard.private_copy");
    /// Capture is switched off (`clipboard.capture`).
    pub const CAPTURE_OFF: Name = Name::new("clipboard.capture_off");
    /// The arguments do not read as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("clipboard.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("clipboard.no_such_entry");
    /// A capture with more type marks than the ceiling in code (`MARKS_CEILING`).
    pub const TOO_MANY_MARKS: Name = Name::new("clipboard.too_many_marks");
    pub const ERROR_ALL: &[Name] = &[PRIVATE_COPY, CAPTURE_OFF, INPUT_UNREADABLE, NO_SUCH_ENTRY, TOO_MANY_MARKS];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ClipboardBody {
    ClipboardBody::new()
}
