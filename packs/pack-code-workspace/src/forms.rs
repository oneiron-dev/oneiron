//! The forms of the pack `workspace`: postcard of each struct as written, fields in this order. Another pack copies
//! them from NOTES.md; `git-bridge` fills the port `workspace.form` with the three members below.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

// ---- The port `workspace.form`: three members, each `Reach::Inside`. The filler is handed the request as its
// frame's `args`, at the caller's place. ----

/// `workspace.form.lay`: lay `commit` of `repository` into the folder of `area` (the area's id names the folder).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayRequest {
    pub area: Id,
    pub repository: Id,
    pub commit: Id,
    /// The holder who opened the area. It names the holder only: no door reads the commit through their view yet, and
    /// the fill runs as the pack's own act (NEED[G38]).
    pub holder: Id,
}

/// What a filler laid: the files and their bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Laid {
    pub files: u64,
    pub bytes: u64,
}

/// `workspace.form.changed`: which files of `area` changed since `since`, the commit it was opened at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedRequest {
    pub area: Id,
    pub repository: Id,
    pub since: Id,
}

/// How one path differs from the commit the area was opened at (the variants in `code-history`'s order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PathChange {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChangedPath {
    pub path: String,
    pub change: PathChange,
}

/// The answer of `workspace.form.changed`. `certain: false`: the filler could not tell (an uncertain folder is
/// kept, never assumed clean: CWS-I1, FIX 8654).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedSince {
    pub paths: Vec<ChangedPath>,
    pub certain: bool,
}

/// `workspace.form.read_back`: read these paths of `area` back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadBackRequest {
    pub area: Id,
    pub paths: Vec<String>,
}

/// One file read back: its bytes are staged in the calling act (`stage_blob`) under `hash`, `bytes` long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileBack {
    pub path: String,
    pub mode: u32,
    pub hash: [u8; 32],
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadBackAnswer {
    pub files: Vec<FileBack>,
}

// ---- The verbs' forms. ----

/// `workspace.list`: the areas of one repository the caller is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub repository: Id,
}

/// One area by its id: the input of `workspace.read` and `workspace.drop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaRef {
    pub area: Id,
}

/// `workspace.save` and `workspace.close`: the area, and the try of its task the caller acts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAreaRef {
    pub area: Id,
    /// NEED[CWS-N2]: the act's context names no try, so the try is the CALLER'S WORD. Refused when it is not the
    /// area's try, or not the open try of the area's task that this caller holds; a run that names another try of
    /// its own person is not told apart from that try until the core names the try in the act.
    pub acting_as: Id,
}

/// `workspace.open`: an area of `repository` at `commit`, for the open try of `task` that the caller holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenArgs {
    pub repository: Id,
    pub commit: Id,
    pub task: Id,
}

/// `workspace.adopt`: the caller's open try of `task` takes the kept `area` (of that task).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdoptArgs {
    pub area: Id,
    pub task: Id,
    /// NEED[CWS-N2]: the NEW try the caller acts as, on the caller's word: refused unless it is the task's open
    /// try, held by this caller, and not the try the area was held by.
    pub acting_as: Id,
}

/// The answer of `workspace.open`, `workspace.adopt` and `workspace.close`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaNamed {
    pub area: Id,
}

/// The answer of `workspace.save`: the one change its forks are under, and the files saved under it so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub area: Id,
    pub change: Option<Id>,
    pub files: u64,
}

/// What `workspace.drop` lost, as far as the area's row can name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lost {
    /// The row names these unsaved paths (from the last answer of `workspace.form.changed`).
    Paths(Vec<String>),
    /// The row cannot name them: no filler ever said which files changed.
    NotKnown,
}

/// The answer of `workspace.drop` (not kept by the Gate: it names paths).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    pub area: Id,
    pub lost: Lost,
}

/// The answer of `workspace.read`: the row, and which files changed since the commit it was opened at, as its
/// filler says now (`None`: the filler did not answer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaRead {
    pub area: AreaRow,
    pub changed: Option<ChangedSince>,
}

/// The answer of the job `workspace.salvage`: the areas it closed and the areas it kept, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Salvaged {
    pub closed: u32,
    pub kept: u32,
}

// ---- The row. ----

/// Where an area stands. CHOICE[CWS-1]: no lease state here: who holds it is the open try of its task (`tasks`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AreaState {
    /// Opened; the fill is owed work (`workspace.fill`).
    Filling,
    /// The filler laid the version.
    Ready,
    /// A save began under `AreaRow::change` and has not ended: a repeat goes on under the same change.
    Saving,
    /// Kept with the reason, a declared word (a refusal's word, or `workspace.at_end`). No move of the pack's own
    /// deletes a kept area; `workspace.adopt` takes it, `workspace.drop` deletes it after Check-in's ask.
    Kept { why: String },
    /// Saved and its folder deleted, or never filled.
    Closed,
    /// Deleted by `workspace.drop`, unsaved.
    Dropped,
}

/// An area: a row of the table `workspace.area`, key: the area's stored id. Stored by name (`Draft::in_form`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaRow {
    pub area: Id,
    pub repository: Id,
    /// The commit the area was opened at: the base every save compares against.
    pub commit: Id,
    /// `files` or `git`: which filler of `workspace.form` lays and reads it (the key `workspace.form` at the open).
    pub form: String,
    /// The task, and the open try of it that holds the area.
    pub task: Id,
    pub held_by_try: Id,
    /// The try this one goes on from (`workspace.adopt`).
    pub went_on_from: Option<Id>,
    pub state: AreaState,
    /// The ONE change of `code-history` every save of this area writes its forks under.
    pub change: Option<Id>,
    /// The paths saved under that change so far: a repeat writes no second fork for them.
    pub saved: Vec<String>,
    /// The paths its filler last said changed and that are not saved: what a drop would lose.
    pub unsaved: Option<Vec<String>>,
    pub opened_at: Moment,
    /// The machine whose Store laid the folder: `None` until G38 (a folder the Store knows) and G13.
    pub machine: Option<Id>,
}
