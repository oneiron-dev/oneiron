//! The forms of the verbs this build declares: postcard of each struct as written, fields in this order. A git id
//! is its 40 lower-case hex characters (SHA-1), as `push_ref_requests::parse_git_oid` reads it.

pub use crate::push_ref_requests::RefUpdate;
use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// `git.refs` input; `git.origin.move`'s input names the machine too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefsArgs {
    pub repository: Id,
}

/// `git.refs` answer: the origin as far as it is set, and every ref the caller is shown, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefsSeen {
    pub origin: Option<OriginRow>,
    pub refs: Vec<RefRow>,
}

/// The stored body of a `git.origin` row (stored by name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginRow {
    pub repository: Id,
    pub machine: Id,
    pub number: u64,
}

/// The stored body of a `git.ref` row (stored by name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefRow {
    pub name: String,
    pub oid: String,
}

/// The stored body of a `git.keep` row (stored by name): the commit and what needs it, as an id (never a word).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepRow {
    pub oid: String,
    pub needed_by: Id,
}

/// `git.push` input: the ref moves of one push, and the origin's number the pusher expects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushArgs {
    pub repository: Id,
    pub expect_origin: u64,
    pub moves: Vec<RefUpdate>,
}

/// `git.push` answer: how many refs moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pushed {
    pub moved: u32,
}

/// `git.origin.move` input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginMoveArgs {
    pub repository: Id,
    pub machine: Id,
}

/// `git.origin.move` answer: the origin's new number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginMoved {
    pub number: u64,
}

/// The stored body of a `git.lfs` row (stored by name): git's id of a large file (its SHA-256, 64 lower-case hex),
/// its length, and the Store's hash of the same bytes, which the row uses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsRow {
    pub oid: String,
    pub size: u64,
    pub hash: [u8; 32],
}

/// `git.lfs.put` input: the bytes of one large file of `repository`, the id and the size its pointer claims. The
/// bytes travel in the input until a host stages them (G3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsPutArgs {
    pub repository: Id,
    pub oid: String,
    pub size: u64,
    pub bytes: Vec<u8>,
}

/// `git.lfs.put` answer: `false` when the repository held the file already (its bytes were checked all the same).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsPut {
    pub created: bool,
}

/// `git.lfs.get` input: a stretch of a large file, `len` bytes from `from` (cut at its end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsGetArgs {
    pub repository: Id,
    pub oid: String,
    pub from: u64,
    pub len: u64,
}

/// `git.lfs.get` answer: the file's whole length and the stretch asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsBytes {
    pub size: u64,
    pub bytes: Vec<u8>,
}

/// `git.lfs.verify` input: is the file with this id and size here?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsVerifyArgs {
    pub repository: Id,
    pub oid: String,
    pub size: u64,
}

/// `git.lfs.verify` answer: `true` only when a file with that id AND that size is here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsVerified {
    pub present: bool,
}

/// `git.worktree` input: the repository's folder on the machine whose door is asked, the new branch (a short name,
/// as `git worktree add -b` takes it), the worktree's folder (it must not stand yet) and the revision it starts at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeArgs {
    pub repository: String,
    pub branch: String,
    pub worktree: String,
    pub base: String,
}

/// How the making of a worktree reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorktreeState {
    /// Sent to the host; stock git runs at its next turn.
    Making,
    /// Git made it: the worktree stands on its branch, at `commit`.
    Made,
    /// Git ran and refused (its exit and last lines say why), or the host could not start it.
    Failed,
    /// The host stopped while git ran: nobody saw its end.
    Cut,
}

/// `git.worktree` and `git.worktree.read` answer: the worktree kept under its folder, who asked for it and how it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeSeen {
    pub asked: WorktreeArgs,
    pub who: Id,
    pub state: WorktreeState,
    /// The commit the new branch stands at once made.
    pub commit: Option<String>,
    pub exit: Option<i32>,
    pub last_lines: Vec<String>,
}

/// What the host's port `program.process` is asked, as JSON (the port's own form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessRequest {
    pub worktree: String,
    pub command: String,
    pub env: Vec<(String, String)>,
    pub keep: u32,
    pub tree: bool,
    pub owners: bool,
}

/// What the host's port answers, as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessAnswer {
    pub exit: Option<i32>,
    pub millis: u64,
    pub out: Vec<String>,
    pub err: Vec<String>,
}

pub mod names {
    use core_pack_api::base::register::Name;
    pub const REFS_ARGS: Name = Name::new("git.verb_form.refs_args");
    pub const REFS_SEEN: Name = Name::new("git.verb_form.refs_seen");
    pub const PUSH_ARGS: Name = Name::new("git.verb_form.push_args");
    pub const PUSHED: Name = Name::new("git.verb_form.pushed");
    pub const ORIGIN_MOVE_ARGS: Name = Name::new("git.verb_form.origin_move_args");
    pub const ORIGIN_MOVED: Name = Name::new("git.verb_form.origin_moved");
    pub const LFS_PUT_ARGS: Name = Name::new("git.verb_form.lfs_put_args");
    pub const LFS_PUT: Name = Name::new("git.verb_form.lfs_put");
    pub const LFS_GET_ARGS: Name = Name::new("git.verb_form.lfs_get_args");
    pub const LFS_BYTES: Name = Name::new("git.verb_form.lfs_bytes");
    pub const LFS_VERIFY_ARGS: Name = Name::new("git.verb_form.lfs_verify_args");
    pub const LFS_VERIFIED: Name = Name::new("git.verb_form.lfs_verified");
    pub const WORKTREE_ARGS: Name = Name::new("git.verb_form.worktree_args");
    pub const WORKTREE_SEEN: Name = Name::new("git.verb_form.worktree_seen");
    pub const WORKTREE_FOLDER: Name = Name::new("git.verb_form.worktree_folder");
    pub const OUTCOME: Name = Name::new("git.verb_form.outcome");
    pub const NOTHING: Name = Name::new("git.verb_form.nothing");
    pub const REQUEST: Name = Name::new("git.verb_form.request");
    pub const ANSWER: Name = Name::new("git.verb_form.answer");
}

/// Every form the declaration names, with its Rust type.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<RefsArgs>(names::REFS_ARGS);
    w.form::<RefsSeen>(names::REFS_SEEN);
    w.form::<PushArgs>(names::PUSH_ARGS);
    w.form::<Pushed>(names::PUSHED);
    w.form::<OriginMoveArgs>(names::ORIGIN_MOVE_ARGS);
    w.form::<OriginMoved>(names::ORIGIN_MOVED);
    w.form::<LfsPutArgs>(names::LFS_PUT_ARGS);
    w.form::<LfsPut>(names::LFS_PUT);
    w.form::<LfsGetArgs>(names::LFS_GET_ARGS);
    w.form::<LfsBytes>(names::LFS_BYTES);
    w.form::<LfsVerifyArgs>(names::LFS_VERIFY_ARGS);
    w.form::<LfsVerified>(names::LFS_VERIFIED);
    w.form::<WorktreeArgs>(names::WORKTREE_ARGS);
    w.form::<WorktreeSeen>(names::WORKTREE_SEEN);
    w.form::<String>(names::WORKTREE_FOLDER);
    w.form::<core_pack_api::OutcomeTold>(names::OUTCOME);
    w.form::<()>(names::NOTHING);
    w.bytes(names::REQUEST);
    w.bytes(names::ANSWER);
}
