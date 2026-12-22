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
//!
//! A layout belongs to the SAME [`DocumentId`] as the text (row document-fork-keeps-the-tree): a fork has the layout of
//! the line it was opened from, as it stood then, and an import joins two layouts as it joins two texts
//! ([`LayoutStep`]). Text that is edited does not go into a cell: every block has a text line of its own
//! ([`ContainerId::text_line`]), edited by characters, so two writers of one block keep both edits.

use crate::document::{CharId, CharSpan, DocumentId, DocumentRead, OpId, TextChange, Version};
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
    /// The line the text of this container is written on from the line `document`: a block's own, apart from the
    /// entity's text and from every other block's, however short or long it is. The container's id is the block's
    /// stable handle: it is the same whatever is written into the block, by whom and on which fork. On a fork the
    /// block's text has a branch of its own, which starts with the first edit made there, on what the block held;
    /// until then the fork reads the operations its line held, and none is copied. Which operations a version of the
    /// layout holds is said by the layout's own history ([`LayoutStep::Wrote`]).
    pub fn text_line(self, document: DocumentId) -> DocumentId {
        let block = self.0.to_stored();
        let line = match document.fork {
            None => OpId::of(&[b"block text", &block]),
            Some(fork) => OpId::of(&[b"block text", &block, &fork.0.to_stored()]),
        };
        DocumentId { entity: document.entity, fork: Some(line) }
    }
}

/// Stands for the operation that change `n` (from 0) of ONE call makes, in the changes after it in that call: the
/// true id is a hash Memory takes when it makes the operation, so no caller can name it before. [`ContainerId::made_by`]
/// of it is the child that change puts in, and it is that child's slot. Memory writes the true id in its place: a
/// stand-in is never stored.
pub fn change_of_this_call(n: usize) -> OpId {
    OpId::of(&[b"change of this call", &(n as u64).to_be_bytes()])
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
    /// ASKED ONLY, never stored: `change` of the text of `block`, between two cursors of its read at the version the
    /// call names ([`LayoutRead::texts`]; in a block with no text yet, both cursors are its start). Every such
    /// change of one call on one block is made together on that read. Memory writes the characters as operations of the
    /// block's own line and the one [`LayoutStep::Wrote`] that names them. Of no [`DocumentLayout::MarkedText`],
    /// whose words are the entity's text.
    Text { block: ContainerId, change: TextChange },
    /// STORED ONLY, never asked: a step of the line itself, which Memory's own moves write.
    Step(LayoutStep),
}

/// What Memory's own moves write into a layout's history beside the changes asked: where a line starts, where two
/// meet, which edits of a block's text it holds, and which version is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutStep {
    /// Opens the layout of the fork the operation's `document` names, at exactly the version of the line it was opened
    /// from that the operation's `cause` names (the empty one too): bound by the fork's id, so nothing written on that
    /// line later is in the fork.
    OpensFork,
    /// Joins the lines whose versions the operation's `cause` names: an import. It puts in nothing again: every
    /// container keeps its id.
    Joins,
    /// The text of `block` was edited: `version` names the operations of its text line this step brings. A block's
    /// text at a version of the layout is made by ALL the steps that version holds, so of two edits made apart
    /// neither takes the other's place.
    Wrote { block: ContainerId, version: Version },
    /// Marks exactly the version the operation's `cause` names, with the text at `text`, as kept frozen
    /// ([`crate::store::KindDecl::frozen_versions`]). It is no part of any line: no line's version moves by it.
    Freezes { text: Version },
}

/// A cut through both bodies of one document line: the version of its text and the version of its layout. A pin of
/// both together: what is read at it never changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentCut {
    pub text: Version,
    /// The layout's version. Where a call names a cut, `None` is the line's layout as it stands, if it has one; in an
    /// answer, `None` is a line that has no layout.
    pub layout: Option<Version>,
}

/// The changes of ONE save of a line, to both its bodies: they land together or not at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentEdits {
    pub text: Vec<TextChange>,
    pub layout: Vec<LayoutChange>,
}

impl DocumentEdits {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.layout.is_empty()
    }
}

/// What a write of both bodies of a line answers beside its batch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutWritten {
    /// The cut it was made on, both halves as they were taken: of a fork's opening, the fork's exact base.
    pub before: DocumentCut,
    /// The line's cut once the batch lands.
    pub after: DocumentCut,
    /// For each change asked of the layout, in order: the container it made (a child put in, a cell's map), if any.
    pub made: Vec<Option<ContainerId>>,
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
    pub text: Option<DocumentRead>,
    /// The text of every block above that holds one, made from every edit of it this version holds
    /// ([`LayoutStep::Wrote`]), with the places a change of it is made between. A block that is not here is empty.
    pub texts: BTreeMap<ContainerId, DocumentRead>,
    /// The slot of every child above as it stands: what a [`ChildPlace`] names to put another just after it.
    pub slots: BTreeMap<ContainerId, OpId>,
    /// True where exactly this cut of this line is kept frozen ([`LayoutStep::Freezes`]): this version of the layout with
    /// the line's text at the version the read names (as it stands, where it names none). Never of a later one, of
    /// either.
    pub frozen: bool,
    /// The operations of the version that change nothing they may change (a move that would put a node inside
    /// itself, a change of a container that is not there or was removed, its text's too): each is left out whole and
    /// named here.
    pub skipped: Vec<OpId>,
    /// A read of a line as it stands only: its operations that wait for a cause not here; left out, named here.
    pub waiting: Vec<OpId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::TextCursor;

    /// A stored operation writes its change under the change's place in the enum: the five of the first form keep the
    /// numbers their rows were written with, and whatever came since stands after them.
    #[test]
    fn a_change_of_the_first_form_keeps_the_number_its_rows_were_written_with() {
        let id = OpId::of(&[b"an operation"]);
        let map = ContainerId::made_by(id);
        let at = ChildPlace { parent: map, after: Some(id) };
        let start = TextCursor { after: None };
        let changes = [
            LayoutChange::Mark { chars: Vec::new(), mark: Name::new("text.bold"), value: None },
            LayoutChange::Set { map, name: "A1".into(), value: Some(CellValue::Map) },
            LayoutChange::Insert { at },
            LayoutChange::Move { child: map, at },
            LayoutChange::Remove { child: map },
            LayoutChange::Text { block: map, change: TextChange { from: start, to: start, insert: "a word".into() } },
            LayoutChange::Step(LayoutStep::OpensFork),
        ];
        for (number, change) in changes.iter().enumerate() {
            let bytes = postcard::to_allocvec(change).expect("plain data");
            assert_eq!(usize::from(bytes[0]), number, "{change:?}");
            assert_eq!(postcard::from_bytes::<LayoutChange>(&bytes).as_ref(), Ok(change));
        }
    }
}
