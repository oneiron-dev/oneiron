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

/// `git.keep` input: keep `oid` of `repository` for `needed_by` (a snapshot's or a conflict's id).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepArgs {
    pub repository: Id,
    pub oid: String,
    pub needed_by: Id,
}

/// `git.keep` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub created: bool,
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
