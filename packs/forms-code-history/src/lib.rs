//! The forms of `code-history` that other packs ask with: a commit recorded, a pointer read and moved, a change
//! opened, `code.read` at a commit or a change, one changed path. Every other crate that sends or reads one names this
//! crate: `pack-code-history` is the publisher, and no other crate spells a type of it. Postcard, the fields and the
//! cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-code-history` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The kinds of row `code-history` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A repository: an Entity of Memory's with no document, keyed by its id; its label is its name.
    pub const REPOSITORY: Name = Name::new("code.repository");
    /// The tree of a commit, or a part of it: a Record whose text is one line per path; it uses the files' bytes.
    pub const SNAPSHOT: Name = Name::new("code.snapshot");
    /// A commit: a Record whose text is its message.
    pub const COMMIT: Name = Name::new("code.commit");
    /// A pointer: a row of the table `code.pointer`, keyed `<the repository's stored id>/<the pointer's name>`,
    /// read by anyone in its place. Other packs HEAR this kind.
    pub const POINTER: Name = Name::new("code.pointer");
    /// A change against a base commit: a Record whose text is its intent.
    pub const CHANGE: Name = Name::new("code.change");
    /// A conflict: a Claim about the repository; a resolution is a newer claim that replaces it.
    pub const CONFLICT: Name = Name::new("code.conflict");
    /// The bytes of one file content of a repository: a row of the table `code.blob`, keyed
    /// `<the repository's stored id>/<the 32 bytes of the hash>`; its body is the length, and it uses the bytes.
    /// It declares no reader rule: its rows are given to `code-history`'s body alone, never to a pack that hears.
    pub const BLOB: Name = Name::new("code.blob");
    /// A unit of code (a Rust definition) of the tree green names: an Entity whose label is its name. Made again
    /// by the ingest at each move of green.
    pub const SYMBOL: Name = Name::new("code.symbol");
    /// An edge of Memory's graph between two symbols: one mentions the other, or they are neighbours in a file.
    pub const EDGE: Name = Name::new("code.edge");
    /// What the ingest last made for a repository: a row of the table `code.ingest`, keyed
    /// `<the repository's stored id>/ingest`; ids and counts only.
    pub const INGEST: Name = Name::new("code.ingest");
    /// A file of a repository as a DOCUMENT: an Entity with a text document, written from its repository (its
    /// erase takes it), its label the path. The pack `documents` edits, forks and accepts it through the Gate's
    /// door (`writer_admission`); no other pack writes it. Since 0.2.0.
    pub const FILE: Name = Name::new("code.file");
    /// The path one commit's tree gives one file document: a Record whose text is the path, written FROM the file
    /// and from its repository, so the erase of either takes it. The tree row names it by its id and holds no path. Since 0.2.0.
    pub const PATH_NAME: Name = Name::new("code.path_name");
}

/// The pointer every landing moves.
pub const POINTER_HEAD: &str = "head";

/// The pointer that names the newest commit whose tree was tested.
pub const POINTER_GREEN: &str = "green";

/// The answer of `code.commit.record` and of `code.revert`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecorded {
    pub commit: Id,
}

/// `code.pointer.advance`: the pointer moves from `expected` (`None`: it names nothing yet) to `to`, or the call
/// is refused `code.pointer_moved` and nothing is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanceArgs {
    pub repository: Id,
    pub pointer: String,
    pub expected: Option<Id>,
    pub to: Id,
}

/// The answer of an advance: both commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanced {
    pub to: Id,
    pub from: Option<Id>,
}

/// `code.pointer.read`: answers `Option<PointerSeen>`; `None` where the pointer names nothing or the caller is not
/// shown the repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerReadArgs {
    pub repository: Id,
    pub pointer: String,
}

/// A pointer's row as it stands (also its stored form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerSeen {
    /// The commit it names.
    pub to: Id,
    /// The commit it named before its last move.
    pub from: Option<Id>,
    /// How many times it was moved.
    pub moves: u64,
}

/// `code.change.open`: a change against `base`, with its intent in one line.
// NEED[G37]: the forks of the files the change edits (`documents.fork` under the change's id) join here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOpenArgs {
    pub repository: Id,
    pub base: Id,
    pub intent: String,
}

/// The answer of `code.change.open` and of `code.change.withdraw`, and the input of `code.change.withdraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeNamed {
    pub change: Id,
}

/// Which commit a read is at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum At {
    /// The commit a pointer names now.
    Pointer(String),
    Commit(Id),
}

/// What `code.read` reads.
// NEED[G37]: `Live { path }` (a file's document as it stands) and a symbol with its neighbours join as variants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadWhat {
    /// The commit and its whole tree map.
    Tree,
    /// A stretch of one file's bytes: `len` bytes from `from` (cut at the file's end).
    File { path: String, from: u64, len: u64 },
    /// Every conflict claim of the repository the caller is shown, oldest first.
    Conflicts,
    /// The symbols the ingest made for the tree green names (of one path, or of every path), each with the
    /// symbols it is related to. `at` is not read.
    Symbols { path: Option<String> },
    /// The commit `at` names, alone: no tree is read. Since 0.2.0.
    Commit,
    /// A change of the repository and its state; `at` is not read. Since 0.2.0.
    Change { change: Id },
    /// The file document the tree at `at` names for `path`, as it stands now (its head), answered as
    /// `ReadAnswer::File` whole; a path of bytes is refused `code.invalid`. Since 0.2.0.
    Live { path: String },
}

/// `code.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub repository: Id,
    pub at: At,
    pub what: ReadWhat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PathChange {
    Added,
    Removed,
    Changed,
}
