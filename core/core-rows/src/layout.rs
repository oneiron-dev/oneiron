//! The declared layout of a document (need G48): which containers a kind's document is made of, the stable id of each
//! container, and the one operation that changes them.
//!
//! Owner: Memory (`core-memory`). A kind declares at most ONE layout ([`crate::store::KindDecl::document_layout`]);
//! every operation of its documents is written under that layout and names it, so a row written under another layout,
//! or under one this build does not know, is REFUSED where it is read, never read as a weaker form. The words of a
//! marked text are the entity's text document (need G37, [`crate::document`]); its marks, and every map, list and tree,
//! are [`LayoutOp`]s kept as rows of the same table, beside the text operations: there is no second document store.
//! Each operation names the layout operations it was made on (its cause), and ONE fold
//! (`core_memory::layout_ops::fold`) makes the containers of any set of them closed under cause, so two machines that
//! hold the same rows hold the same document, whatever order they came in. A value set into a map's cell is replaced
//! WHOLE: two writes of one cell at once keep one of them (the later by the fold's order), never a merge of the text
//! inside the cell. A value made from others (a formula's result) is not stored here: it is made again on each machine
//! (need G127).

use crate::document::{CharId, CharSpan, DocumentId, OpId, Version};
use crate::memory::EntityId;
use core_base::register::Name;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The layout of a kind's document: one per kind, named by [`DocumentLayout::name`]. An unknown name does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DocumentLayout {
    /// The entity's text (need G37) with marks over runs of its characters (bold, a link, a comment's anchor).
    MarkedText,
    /// Named cells under the root, each a whole value or a container of its own (a workbook's cells).
    Map,
    /// An ordered list of child containers that move (slides, sheets); each child is a map.
    MovableList,
    /// A tree of child containers that move under any node (sections, an outline); each node is a map.
    Tree,
}

impl DocumentLayout {
    /// The layout's one name, as a declaration and a refusal say it.
    pub fn name(&self) -> Name {
        match self {
            DocumentLayout::MarkedText => Name::new("memory.layout.marked_text"),
            DocumentLayout::Map => Name::new("memory.layout.map"),
            DocumentLayout::MovableList => Name::new("memory.layout.movable_list"),
            DocumentLayout::Tree => Name::new("memory.layout.tree"),
        }
    }
}

core_base::typed_id!(
    /// The id of one container of a document, stable for as long as the document lives and the same on every machine:
    /// the root's is made of the entity's id ([`ContainerId::root`]); a map's cell's of its map and its name
    /// ([`ContainerId::named`]), so two machines that make one cell at once make ONE container; a list's or a tree's
    /// child's of the operation that made it ([`ContainerId::made_by`]).
    pub ContainerId, "memory.document_container"
);

impl ContainerId {
    /// The root container of `entity`'s document, of the kind's layout.
    pub fn root(entity: EntityId) -> ContainerId {
        ContainerId::of(&[b"root", &entity.0.to_stored()])
    }
    /// The container that the cell `name` of the map `parent` holds.
    pub fn named(parent: ContainerId, name: &str) -> ContainerId {
        ContainerId::of(&[b"named", &parent.0.to_stored(), name.as_bytes()])
    }
    /// The child that the operation `op` put into a list or a tree.
    pub fn made_by(op: OpId) -> ContainerId {
        ContainerId::of(&[b"made", &op.0.to_stored()])
    }
}

/// What a cell of a map holds: a whole value (replaced whole by a later write), or a map of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Value(String),
    /// A map, whose id is [`ContainerId::named`] of the cell.
    Map,
}

/// Where a child of a list or a tree stands: under `parent`, just after the slot `after` (`None`: first). A slot is
/// the operation that last put a child there; a slot stays where it stood when its child moves on, so a child placed
/// after it keeps its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildPlace {
    pub parent: ContainerId,
    pub after: Option<OpId>,
}

/// One change of a document's containers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutChange {
    /// Marks the characters `chars` of the text with `mark` set to `value` (`None`: the mark taken off them). A
    /// character inserted later between them is not marked. Of [`DocumentLayout::MarkedText`] only.
    Mark { chars: Vec<CharSpan>, mark: Name, value: Option<String> },
    /// Sets the cell `name` of the map `map` (`value: None`: clears it).
    Set { map: ContainerId, name: String, value: Option<CellValue> },
    /// Puts a new child (a map, [`ContainerId::made_by`] this operation) at `at`.
    Insert { at: ChildPlace },
    /// Moves the child `child` to `at`: in a list within its list, in a tree under any node that is not inside it.
    Move { child: ContainerId, at: ChildPlace },
    /// Takes the child `child` and everything in it out of the document, for good: no move made at the same time
    /// brings it back.
    Remove { child: ContainerId },
}

/// The one operation on a document's layout, as it is stored: immutable, bound to its content and its cause. Its
/// body is written positionally: a field is never skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutOp {
    /// The document line it was written on.
    pub document: DocumentId,
    /// The layout it was written under: a row whose layout is not the kind's is refused where it is read.
    pub layout: DocumentLayout,
    /// The layout operations it was made on.
    pub cause: Version,
    pub change: LayoutChange,
}

/// One run of a marked text: the characters `from..=to` of the text as read, in its order, and the marks they bear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkRun {
    pub from: CharId,
    pub to: CharId,
    pub marks: BTreeMap<Name, String>,
}

/// One container as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ContainerRead {
    /// The cells that hold something, by name: of a map (a map's root, a cell's map, a list's or a tree's child).
    pub cells: BTreeMap<String, CellValue>,
    /// The children, in order: of a list's root, of a tree's root and of a tree's node.
    pub children: Vec<ContainerId>,
}

/// A document's layout as a read at one version gives it: the layout version (a pin to read it at again), every
/// container that stands (reached from the root through cells and children), by id, the marks of a marked text over
/// the text read beside them, and what could not be placed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LayoutRead {
    pub version: Version,
    pub containers: BTreeMap<ContainerId, ContainerRead>,
    /// The marks of a marked text, run by run over `text`; empty for every other layout.
    pub marks: Vec<MarkRun>,
    /// The text the marks run over (need G37's read of the same document); `None` for every other layout.
    pub text: Option<crate::document::DocumentRead>,
    /// The operations of the version that change nothing they may change (a move that would put a node inside
    /// itself, a change of a container that is not there or was removed): each is left out whole and named here.
    pub skipped: Vec<OpId>,
    /// A read of a line as it stands only: its operations that wait for a cause not here; left out, named here.
    pub waiting: Vec<OpId>,
}
