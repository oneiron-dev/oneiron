//! The pack's input and output forms (postcard): the `args` inside the core's frame and the output bytes of each
//! verb. Their names in the declaration are [`names`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CAPTURE_ARGS: Name = Name::new("clipboard.form.capture_args");
    pub const CAPTURED: Name = Name::new("clipboard.form.captured");
    pub const LIST_ARGS: Name = Name::new("clipboard.form.list_args");
    pub const CLIPS: Name = Name::new("clipboard.form.clips");
    pub const FIND_ARGS: Name = Name::new("clipboard.form.find_args");
    pub const FOUND: Name = Name::new("clipboard.form.found");
    pub const REMOVE_ARGS: Name = Name::new("clipboard.form.remove_args");
    pub const REMOVED: Name = Name::new("clipboard.form.removed");
    pub const CLEANUP_ARGS: Name = Name::new("clipboard.form.cleanup_args");
    pub const CLEANED: Name = Name::new("clipboard.form.cleaned");
}

/// `clipboard.capture`: one ordinary text copy, as the host's watcher read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureArgs {
    pub text: String,
    /// When the copying machine says the copy was made, in milliseconds since 1970 on ITS clock: kept and shown,
    /// never used to order clips.
    pub copied_at_ms: u64,
    /// The copy's type marks as the pasteboard gave them (`org.nspasteboard.ConcealedType`, ...): at most
    /// `MARKS_CEILING` (1,024), more is refused `clipboard.too_many_marks`.
    pub marks: Vec<String>,
}

/// What `capture` answers: the new clip's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Captured {
    pub clip: Id,
}

/// A clip's position in the order of clips: the moment of its write on the recording clock of the machine the capture
/// was applied on (the row's stamp), then the clip's id. Across machines it follows those clocks, not the log's order
/// (CLIP-N5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ClipPosition {
    pub written: Moment,
    pub clip: Id,
}

/// `clipboard.list`: the newest `limit` clips strictly before `before` (none: from the newest). Zero asks for none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub before: Option<ClipPosition>,
    pub limit: u32,
}

/// One clip as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipSeen {
    pub clip: Id,
    pub text: String,
    /// The copying machine's own time (a claim of that machine; shown, not ordered by).
    pub copied_at_ms: u64,
    /// Where the clip stands in the list's order (the stamp of its write: the applying machine's recording clock).
    pub position: ClipPosition,
    /// The machine the capture was applied on.
    pub machine: Id,
}

/// `clipboard.find`: the words, and how many.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindArgs {
    pub words: String,
    pub limit: u32,
}

/// One clip `find` gives, with the core's search score.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipFound {
    pub clip: ClipSeen,
    pub score: f32,
}

/// `clipboard.remove`: which clips. A span is `[from_ms, before_ms)` of the copying machine's time, as shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoveArgs {
    Clip { clip: Id },
    Span { from_ms: u64, before_ms: u64 },
    All,
}

/// What `remove` answers: the clips the core's delete removed in this call, the clips whose delete waits on a
/// word (each lands by itself after that word; a second remove by the same caller answers such a clip here again
/// and asks no second time while its `asked` row stands), and the clips whose delete the core refused (they
/// stand). A call in which every delete was refused ends in the first refusal instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub removed: Vec<Id>,
    pub waiting: Vec<Id>,
    pub refused: Vec<Id>,
}

/// `clipboard.cleanup`: the job's verb takes nothing of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CleanupArgs {}

/// What the clean-up answers: the clips the core's delete removed in this firing, the clips whose copy on this
/// machine it dropped (none until G159), and the clip text bytes it selected (not bytes freed on disk).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Cleaned {
    pub deleted: Vec<Id>,
    pub dropped_here: Vec<Id>,
    pub selected_text_bytes: u64,
}
