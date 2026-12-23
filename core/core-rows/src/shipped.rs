//! A text a pack ships, as one vault holds it: the file the pin in force declares, and the branch the vault keeps of
//! it. Values only: which files those are and what a branch rests on is said by `core_pack::files::text`, and the
//! two moves that open and choose a branch are [`crate::memory::MemoryCalls::fork_shipped`] and
//! [`crate::memory::MemoryCalls::select_shipped`].
//!
//! A text is named by its pack and the path the pack declares it under, never by a path of a host. Its branches are
//! the lines of ONE entity of the pack's own kind, found by that pair alone, so an upgrade of the pack changes no
//! name: the head holds the pinned words the vault started from, and nobody writes on it.

use crate::document::{DocumentId, DocumentRead, Version};
use crate::layout::DocumentCut;
use crate::memory::EntityId;
use crate::scope::Moment;
use core_base::register::{Name, Refusal};

/// Which shipped text a call means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShippedRef<'a> {
    /// The text the pack `pack` declares at `path`.
    File { pack: &'a Name, path: &'a str },
    /// The one whose branches this entity keeps.
    Entity(EntityId),
}

/// One shipped text in one vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedText {
    pub pack: Name,
    pub path: String,
    /// The version and the hash of the declaration in force.
    pub pin: String,
    /// The hash of the file that declaration ships at the path.
    pub file: [u8; 32],
    /// The words of that file, checked against the pin; or why this machine cannot give them.
    pub words: Result<String, Refusal>,
    /// The pack keeps the text for the vault's Owners: only an Owner's own act changes which words are in force.
    pub owner_only: bool,
    /// The entity that keeps the branches; `None`: nobody forked the text, and the file is what is in force.
    pub entity: Option<EntityId>,
    /// The branch whose words are in force; `None`: the file's.
    pub active: Option<DocumentId>,
    /// The hash of the file the branch in force rests on.
    pub rests_on: Option<[u8; 32]>,
    /// The changed files that wait beside a branch, each a sibling of it.
    pub updates: Vec<ShippedUpdate>,
}

impl ShippedText {
    /// The line a fork is made of and accepted into: the branch in force, or the head.
    pub fn line(&self, entity: EntityId) -> DocumentId {
        self.active.unwrap_or(DocumentId::head(entity))
    }

    /// The update that waits on `line`, if it is one.
    pub fn update(&self, line: DocumentId) -> Option<&ShippedUpdate> {
        self.updates.iter().find(|update| update.line == line)
    }
}

/// A changed file of an upgrade, kept as a sibling of the branch it was made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedUpdate {
    /// The sibling: the words the branch rests on, with what the new file changes of them.
    pub line: DocumentId,
    /// The exact version of it that was proposed.
    pub at: DocumentCut,
    /// The version it started at, which `target` holds too.
    pub base: Version,
    /// The branch it was made for.
    pub target: DocumentId,
    /// The hash of the file `target` rested on.
    pub over: [u8; 32],
    /// The hash of the new file, and the declaration that ships it.
    pub file: [u8; 32],
    pub pin: String,
    pub staged_at: Moment,
}

/// A branch a call opened of a shipped text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedBranch {
    pub entity: EntityId,
    pub line: DocumentId,
    /// The line it was opened from.
    pub of: DocumentId,
    /// The version of `of` it started at.
    pub base: DocumentCut,
    /// The branch as it read before the changes of the call that opened it.
    pub before: DocumentRead,
    /// Its version after them.
    pub after: Version,
    /// Its words are in force from this commit on.
    pub selected: bool,
}
