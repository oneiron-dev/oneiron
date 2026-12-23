//! The handles of a text document (need G37): which document, which version of it, which operation, a place in
//! it that survives edits, and the one operation that changes it.
//!
//! Owner: Memory (`core-memory`). A text document belongs to an entity whose kind declares one. Its words are a
//! set of immutable operations ([`DocumentOp`]) kept as rows; each names the operations it was made on (its
//! cause), and its id is a hash of its content, its cause and its writer, so two machines that hold the same
//! operations hold the same document. ONE fold (`core_memory::text_ops::Loaded`) makes the text of any set of
//! operations closed under cause; a machine that takes in operations from another unions the rows and folds
//! with the same function. A fork is a second line of operations of the same entity that starts at a version;
//! an import brings a fork's operations into another line of the same entity by one more operation whose cause
//! names both. Nothing here reads or writes a row: the calls are [`crate::memory::MemoryCalls`]'s.

use crate::memory::EntityId;
use core_base::register::Name;
use serde::{Deserialize, Serialize};

core_base::typed_id!(
    /// The id of one operation on a text document: a hash of the document line it was written on, its cause,
    /// its content, its writer and its moment. Two operations with one id are one operation.
    pub OpId, "memory.document_op"
);

/// Which document: the text document of `entity`, on its head (`fork: None`) or on the fork opened by the
/// operation `fork`. Every line of one entity shares the entity's operations up to where it started, and an
/// erase of the entity takes every line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DocumentId {
    pub entity: EntityId,
    /// The operation that opened the fork; `None`: the head, the document the entity reads as.
    pub fork: Option<OpId>,
}

impl DocumentId {
    /// The head of an entity's text document.
    pub fn head(entity: EntityId) -> DocumentId {
        DocumentId { entity, fork: None }
    }
}

/// Which document a caller means (row document-fork-keeps-the-tree): a line it holds the id of, or the head of an
/// entity a pack put under an origin of its own choosing (a preset page), named by that entity's kind and origin, so
/// that a client of the pack holds no id of it. Naming a document gives nobody a read of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DocumentSelector {
    /// The line itself: a head, or a fork by the operation that opened it.
    Line(DocumentId),
    /// The head of the entity the pack that owns `kind` put under `origin` ([`crate::memory::entity_id`]).
    Preset { kind: Name, origin: Vec<u8> },
}

impl DocumentSelector {
    /// The line named. It reads no row: an entity never put answers an id nothing stands under.
    pub fn document(&self) -> DocumentId {
        match self {
            DocumentSelector::Line(document) => *document,
            DocumentSelector::Preset { kind, origin } => {
                DocumentId::head(crate::memory::entity_id(kind, origin))
            }
        }
    }
}

impl From<DocumentId> for DocumentSelector {
    fn from(document: DocumentId) -> DocumentSelector {
        DocumentSelector::Line(document)
    }
}

/// A version of a document: the operations that no other operation of the version names as its cause (its
/// frontier), sorted by value and without a repeat. The version holds them and every operation their causes
/// reach. The empty version is the document before its first operation; each edit of the old door
/// (`core_memory::shapes::DocumentEdit`) stands in the head's line as an operation of no text of its own, caused by
/// its writer's edit before it, so a version names the old door's edits it was read on (an erased one too). A version is a pin: the text at it
/// never changes, and once an operation of it is erased, a read at it answers that it is missing.
/// A link's cause is the writer's edit before it that the edit's own row names (the last one its machine held), so one
/// writer's late edit from a second machine joins no version read before it. THE BOUND: an edit written before its row
/// named one, or one whose row an erase emptied, is chained to the same writer's edit before it among those that stand
/// NOW; for such an edit a late edit of the same writer can still join a pin read before it. A pin that holds an erased
/// edit of the old door reads its text as the edits that stand fold, not the text it was read at.
///
/// ONE PIN: a version of one head is cited by that head's id alone. In a form people read, a version is taken as
/// that one id or as its heads; it is always written with its heads, and [`Version::pin`] beside it where a verb
/// answers one.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Version {
    pub heads: Vec<OpId>,
}

/// What a version is said to be where it is read from a form people read (and what a tool's schema shows of it).
const VERSION_SAYS: &str = "any of two values: the version's one pin, the id of its one head as text (the `pin` a read or a \
    write answered), or the version's heads, {\"heads\": [<operation id>, ...]} (the `version` a read answered)";

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Version, D::Error> {
        use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
        use serde::de::{IntoDeserializer, MapAccess, SeqAccess, Visitor};
        #[derive(Deserialize)]
        #[serde(rename = "Version")]
        struct Heads {
            heads: Vec<OpId>,
        }
        if !from.is_human_readable() {
            return Heads::deserialize(from).map(|read| Version { heads: read.heads });
        }
        // A visitor of its own, not an untagged enum: it says which values it takes, so a schema read off the type
        // names each (a pin as text, or the heads), and a value of neither kind is refused as of the wrong type.
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Version;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(VERSION_SAYS)
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Version, E> {
                core_base::Id::deserialize(text.into_deserializer()).map(|head| Version::of([OpId(head)]))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<Version, A::Error> {
                // a pin's bytes as a list of numbers, as an id is read
                core_base::Id::deserialize(SeqAccessDeserializer::new(list)).map(|head| Version::of([OpId(head)]))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Version, A::Error> {
                Heads::deserialize(MapAccessDeserializer::new(map)).map(|read| Version { heads: read.heads })
            }
        }
        from.deserialize_any(Either)
    }
}

impl Version {
    /// The one pin of a version of one head: that head. `None` for a version of several heads, or of none.
    pub fn pin(&self) -> Option<OpId> {
        match self.heads[..] {
            [head] => Some(head),
            _ => None,
        }
    }

    /// The version whose frontier is `heads`, sorted by value, each once.
    pub fn of(heads: impl IntoIterator<Item = OpId>) -> Version {
        let mut heads: Vec<OpId> = heads.into_iter().collect();
        heads.sort();
        heads.dedup();
        Version { heads }
    }
}

/// One character's place, for as long as the document lives: the operation that inserted it and its index (in
/// characters) in that operation's inserted text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CharId {
    pub op: OpId,
    pub index: u32,
}

/// A place between two characters that follows its text through every later edit: just after the character
/// `after` (`None`: the start of the document). Where that character was deleted since, the cursor stands
/// where it stood among the characters that remain. A cursor names a character, never its word: it tells nothing
/// a read of the document at a version that holds the character does not tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TextCursor {
    pub after: Option<CharId>,
}

/// A run of characters one operation inserted: its indexes `from..to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CharSpan {
    pub op: OpId,
    pub from: u32,
    pub to: u32,
}

/// The one operation on a text document, as it is stored: immutable, bound to its content and its cause. Its body is
/// written positionally, as every body of Memory's is (see `core_memory::stored`): a field is never skipped. It
/// inserts `insert` just after `after` and deletes the characters `delete` names; an operation with neither
/// opens a fork (`opens_fork`) or joins lines (an import, whose cause names a version of each). An erase
/// that reaches the operation empties `insert` and keeps its length in `emptied`, so the places of the
/// characters after it stand and no version, fork or cursor shows or brings back the erased words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentOp {
    /// The document line it was written on.
    pub document: DocumentId,
    /// The version it was made on: every character it names is in it.
    pub cause: Version,
    /// Where its text goes: just after this character (`None`: the start).
    pub after: Option<CharId>,
    /// The text it inserts.
    pub insert: String,
    /// The characters it deletes.
    pub delete: Vec<CharSpan>,
    /// The number of characters an erase took out of `insert`; 0 for an operation no erase reached.
    pub emptied: u32,
    /// True for the operation that opens a fork of `document` at `cause`: the fork is the line
    /// `DocumentId { entity, fork: Some(<this operation's id>) }`, and this operation is of that line, not of `document`.
    pub opens_fork: bool,
}


/// A change a body asks for at a version it read: the characters between two cursors are replaced by
/// `insert` (an insert alone: `from == to`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChange {
    pub from: TextCursor,
    pub to: TextCursor,
    pub insert: String,
}

/// A document as a read at one version gives it: its text, the version (a pin to read it at again), and the
/// place of each of its characters, in order, to make a cursor from an offset and back.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DocumentRead {
    pub text: String,
    pub version: Version,
    /// The place of each character of `text`, in order.
    pub places: Vec<CharId>,
    /// The operations of the version the read could not place (an anchor that is no character, or more characters
    /// than one operation holds): each is left out whole and named here, so a reader can say that a change could not
    /// be placed. Empty for a read whose every operation stands. They are still named by `version`.
    pub skipped: Vec<OpId>,
    /// A read of a line as it stands only: the operations of the line that wait for a cause not here (not yet
    /// carried, or not given to this reader), and the text the entity's row names while that is not here itself. The
    /// text and `version` leave them out until what is missing comes, and say so here, never in silence. Empty when
    /// none waits, and for a read at a pinned version.
    pub waiting: Vec<OpId>,
}

impl DocumentRead {
    /// The cursor just before the character at `offset` (in characters); past the end: the end.
    pub fn cursor(&self, offset: usize) -> TextCursor {
        TextCursor { after: offset.min(self.places.len()).checked_sub(1).map(|i| self.places[i]) }
    }
    /// The offset of `cursor` in this read; `None` when its character is not one of this read's (deleted at
    /// this version, or of a version this read does not hold).
    pub fn offset(&self, cursor: &TextCursor) -> Option<usize> {
        match cursor.after {
            None => Some(0),
            Some(at) => self.places.iter().position(|p| *p == at).map(|i| i + 1),
        }
    }
}
