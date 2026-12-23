//! The texts a pack ships for a vault to fork: which of its declared files they are, the bytes this build holds of
//! them, what a vault's branch rests on, and the one rule of which words are in force.
//!
//! The file API beside this module stays the lower one: `file_in_force` says which file the installed pin declares and
//! `serve` checks bytes against it. A build's bytes pass that check before anybody reads them, whoever linked them, and
//! where a vault keeps a branch in force they are not asked for: a branch wins over every file.
//!
//! What a vault keeps of a text stands in the branches' own document, as cells of the node of its one text block, so
//! that it is forked, joined, taken back, replicated and erased with the words. There is no second list of texts:
//! - on the head: the branch in force ([`CELL_ACTIVE`]), and each changed file staged beside a branch ([`Staged`]);
//! - on every line: the file its words rest on ([`RestsOn`]).
//!
//! Nothing here reads a row or writes one.

use crate::declaration::{ContentHash, Declaration, FileDecl, Pin};
use crate::words;
use core_base::fingerprint::Id;
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_pack_api::BlockKind;
use core_pack_api::definition::{
    BlockSource, Cut, Definition, Frontiers, Layers, Made, Room, resolve,
};
use core_rows::document::{DocumentId, OpId, Version};
use core_rows::form;
use core_rows::layout::{CellValue, DocumentCut};
use core_rows::scope::Moment;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// A declared file that a vault may fork, as one declaration ships it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippedFile {
    /// The kind its branches are kept as.
    pub kind: Name,
    pub file: FileDecl,
    /// Only an Owner's own act changes which words of it are in force.
    pub owner_only: bool,
}

/// The texts `decl` ships: the files its definitions of one text block start from or name as policy
/// (`core_pack_api::shipped_texts`).
pub fn shipped_files(decl: &Declaration) -> Vec<ShippedFile> {
    let of_one_text = |kind: &Name| {
        decl.definition(kind)
            .is_some_and(|definition| definition.blocks == [BlockKind::Text])
    };
    let mut found: Vec<ShippedFile> = Vec::new();
    for definition in decl.definitions.iter().filter(|d| of_one_text(&d.kind)) {
        let presets = definition.presets.iter().map(|path| (path, false));
        let policy = definition.policy.iter().map(|p| (&p.file, p.owner_only));
        for (path, owner_only) in presets.chain(policy) {
            let Some(file) = decl.files.iter().find(|file| file.path == *path) else {
                continue;
            };
            // A file named twice is held to the stricter of the two.
            match found.iter_mut().find(|had| had.file.path == *path) {
                Some(had) => had.owner_only |= owner_only,
                None => found.push(ShippedFile {
                    kind: definition.kind.clone(),
                    file: file.clone(),
                    owner_only,
                }),
            }
        }
    }
    found
}

/// The text `decl` ships at `path`, if that file is one.
pub fn shipped_file(decl: &Declaration, path: &str) -> Option<ShippedFile> {
    shipped_files(decl)
        .into_iter()
        .find(|shipped| shipped.file.path == path)
}

/// The files this build holds, by the hash of their bytes: what each linked pack's body was built with
/// (`CompiledBody::shipped_files`). A lookup is by the hash a pin declares, so the bytes of another release are not
/// found under it.
#[derive(Clone, Default)]
pub struct LinkedFiles(Arc<BTreeMap<ContentHash, &'static [u8]>>);

impl LinkedFiles {
    pub fn of(files: impl IntoIterator<Item = &'static [u8]>) -> LinkedFiles {
        let by_hash = files
            .into_iter()
            .map(|bytes| (ContentHash::of(bytes), bytes));
        LinkedFiles(Arc::new(by_hash.collect()))
    }

    /// The bytes this build holds of `file`, for `crate::serve` to check.
    pub fn bytes(&self, file: &FileDecl) -> Option<&'static [u8]> {
        self.0.get(&file.hash).copied()
    }
}

impl fmt::Debug for LinkedFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LinkedFiles({})", self.0.len())
    }
}

/// The shipped texts of the packs in force in a vault, by the kind that keeps their branches, with the bytes this build
/// holds. A part of the tables of declarations, built again with them at every change of a pin.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    kinds: BTreeMap<Name, TextKind>,
    pub linked: LinkedFiles,
}

/// The texts one pack keeps the branches of under one kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextKind {
    /// The pin in force that declares them.
    pub pin: Pin,
    pub files: Vec<ShippedFile>,
}

impl Texts {
    /// The texts of the declaration `decl`, which is in force.
    pub fn take_in(&mut self, decl: &Declaration) {
        for shipped in shipped_files(decl) {
            let of_kind = self.kinds.entry(shipped.kind.clone());
            let of_kind = of_kind.or_insert_with(|| TextKind {
                pin: decl.pin(),
                files: Vec::new(),
            });
            of_kind.files.push(shipped);
        }
    }

    pub fn of_kind(&self, kind: &Name) -> Option<&TextKind> {
        self.kinds.get(kind)
    }

    /// Every text in force, with the pin that ships it.
    pub fn all(&self) -> impl Iterator<Item = (&Pin, &ShippedFile)> {
        let of_kinds = self.kinds.values();
        of_kinds.flat_map(|TextKind { pin, files }| files.iter().map(move |file| (pin, file)))
    }
}

/// `<version> <hash>`: a declaration's exact pin as people read it.
pub fn pin_text(pin: &Pin) -> String {
    format!("{} {}", pin.version, hex::encode(&pin.hash.0))
}

// ---------------------------------------------------------------------------------------------
// What a vault keeps
// ---------------------------------------------------------------------------------------------

/// The cell of the head that names the branch in force, by the operation that opened it.
pub const CELL_ACTIVE: &str = "active";
/// The cell of every line that holds its [`RestsOn`].
pub const CELL_RESTS_ON: &str = "rests_on";
/// What the name of every cell of the head that holds a [`Staged`] starts with.
const CELL_STAGED: &str = "staged ";

/// The shipped file a line's words rest on: which file of which declaration, and the exact place where its words stand
/// as they were shipped. What a vault changed of a file is what its branch says beside that place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestsOn {
    pub pin: Pin,
    pub file: FileDecl,
    /// The line and the version of its text that read as the file, word for word.
    pub line: DocumentId,
    pub text: Version,
}

/// A changed file, kept beside the branch it was made for: a sibling line that holds the words the branch rests on with
/// what the new file changes of them, and nothing of the branch's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// The branch it was made for, and the file that branch rested on.
    pub target: DocumentId,
    pub over: ContentHash,
    /// The new file, and the sibling where its words stand.
    pub brings: RestsOn,
    /// The version the sibling started at, and the exact version of it that is proposed.
    pub base: Version,
    pub at: DocumentCut,
    pub staged_at: Moment,
    /// The machine that staged it, which alone puts it to an Owner; true once it did.
    pub machine: Id,
    pub asked: bool,
}

impl Staged {
    /// The cell it is kept in: one for each branch and incoming file, so the same change is staged once.
    pub fn cell(&self) -> String {
        let of = |line: DocumentId| line.fork.map(|op| hex::encode(&op.id().to_stored()));
        let target = of(self.target).unwrap_or_default();
        let file = hex::encode(&self.brings.file.hash.0);
        format!("{CELL_STAGED}{target} {file}")
    }
}

/// What the cells of the head say of a text's branches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub active: Option<OpId>,
    pub staged: Vec<Staged>,
}

impl Kept {
    /// Reads the head's cells. A cell that does not read refuses: nobody guesses which words a vault chose.
    pub fn read(cells: &BTreeMap<String, CellValue>) -> Result<Kept, Refusal> {
        let mut kept = Kept::default();
        for (name, cell) in cells {
            if name == CELL_ACTIVE {
                kept.active = Some(from_cell(cell)?);
            } else if name.starts_with(CELL_STAGED) {
                kept.staged.push(from_cell(cell)?);
            }
        }
        kept.staged.sort_by_key(|staged| staged.staged_at);
        Ok(kept)
    }
}

/// The file a line rests on, from the cells of its node.
pub fn rests_on(cells: &BTreeMap<String, CellValue>) -> Result<RestsOn, Refusal> {
    let cell = cells.get(CELL_RESTS_ON);
    from_cell(cell.ok_or_else(|| unreadable("the branch does not say which file it rests on"))?)
}

/// A value as a cell keeps it: the hex of its stored form.
pub fn to_cell<T: Serialize>(value: &T) -> Result<CellValue, Refusal> {
    let stored = form::encode(value).map_err(|why| unreadable(&why.to_string()))?;
    Ok(CellValue::Value(hex::encode(&stored)))
}

fn from_cell<T: Serialize + DeserializeOwned>(cell: &CellValue) -> Result<T, Refusal> {
    let stored = match cell {
        CellValue::Value(stored) => hex::decode_vec(stored),
        CellValue::Map => None,
    };
    let read = stored.and_then(|stored| form::decode(&stored).ok());
    read.ok_or_else(|| unreadable("a cell of the text's branches does not read"))
}

fn unreadable(why: &str) -> Refusal {
    Refusal::new(words::TEXT_UNREADABLE, why.to_string())
}

// ---------------------------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------------------------

/// True where `incoming`, the file now in force, is to be staged beside the branch `target`: the branch rests on
/// another file, and this very change was not staged for it before, whatever became of it. An upgrade that ships the
/// same bytes owes nothing.
pub fn owes_update(
    target: DocumentId,
    over: &RestsOn,
    staged: &[Staged],
    incoming: &FileDecl,
) -> bool {
    let same = |s: &Staged| s.target == target && s.brings.file.hash == incoming.hash;
    over.file.hash != incoming.hash && !staged.iter().any(same)
}

/// True where the staged change still says what an accept of it would do: it brings the file in force (no later release
/// took its place), and the branch rests on the file it was made over.
pub fn is_current(staged: &Staged, target_rests_on: &RestsOn, in_force: &FileDecl) -> bool {
    staged.brings.file.hash == in_force.hash && staged.over == target_rests_on.file.hash
}

/// Whether a non-Owner's incoming declaration may take the place of one shipped text `kept` of the pin in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerBring {
    /// Not an Owner-only text, or kept identically (`owner_only`, `kind`, and `file` all unchanged).
    Allowed,
    /// Only the file's bytes changed (still `owner_only`, same `kind`, same `path`): allowed only while an active
    /// fork holds force in the vault.
    NeedsActiveFork,
    /// Dropped, `kind` renamed, or `owner_only` cleared: refused for a non-Owner even while an active fork holds
    /// force.
    Refused,
}

/// Judges what a non-Owner's incoming `brought` texts do to one shipped text `kept` of the pin in force.
pub fn judge_non_owner_bring(kept: &ShippedFile, brought: &[ShippedFile]) -> OwnerBring {
    if !kept.owner_only {
        return OwnerBring::Allowed;
    }
    let same = |new: &ShippedFile| new.owner_only && new.kind == kept.kind && new.file == kept.file;
    if brought.iter().any(same) {
        return OwnerBring::Allowed;
    }
    let same_owner_text = |new: &ShippedFile| {
        new.owner_only && new.kind == kept.kind && new.file.path == kept.file.path
    };
    if brought.iter().any(same_owner_text) {
        OwnerBring::NeedsActiveFork
    } else {
        OwnerBring::Refused
    }
}

/// The words in force: those of the vault's branch where it has one, else the shipped file's, by the one rule that
/// resolves a definition over its preset (`core_pack_api::definition::resolve`). `None` where there is neither.
pub fn words_in_force(
    kind: &Name,
    shipped: Option<(DocumentId, &str)>,
    branch: Option<(DocumentId, &DocumentCut, &str)>,
) -> Result<Option<String>, Refusal> {
    let of = |line: DocumentId, at: Frontiers, text: &str| {
        Definition::of_one_text(kind, Cut { line, at }, text.to_string())
    };
    let nowhere = Frontiers {
        layout: Version::default(),
        text: Version::default(),
    };
    let shipped = shipped.map(|(line, text)| of(line, nowhere, text));
    let branch = branch.map(|(line, cut, text)| {
        let layout = cut.layout.clone().unwrap_or_default();
        of(line, Frontiers::of(&layout, &cut.text), text)
    });
    let preset = shipped.as_ref().map(Made::alone);
    let layers = Layers {
        preset,
        template: branch.as_ref().map(|definition| Made {
            definition,
            parent: preset.as_ref(),
        }),
        ..Layers::default()
    };
    let plan = resolve(&layers, &Room::default(), &|_| Ok(None))
        .map_err(|why| unreadable(&why.to_string()))?;
    Ok(plan
        .blocks
        .into_iter()
        .find_map(|block| match block.source {
            BlockSource::Text(words) => Some(words),
            _ => None,
        }))
}

#[cfg(test)]
mod tests;
