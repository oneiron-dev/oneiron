//! A definition as it is kept: the tree of one text entity, read at an exact cut, changed by block
//! id, forked, and two compared.
//!
//! A block is a node of the tree. Its cells are the id its author gave it, its kind, and one cell
//! for each field said of it; the node keeps its own id (`layout::ContainerId`) through every edit
//! and move. What is said of the whole definition stands on a node of the empty id under the root,
//! for the root of a tree holds no cells. The words of a text block are its own, or a run of the
//! entity's text document ([`TextRun`]), which `MemoryCalls::edit` changes and the block follows.
//!
//! Or they are characters of the block's own line, which two writers change at one moment without losing a word: so
//! [`DefinitionSave`] writes them, and a reader gives them as it gives any others. A pack may keep its own words of a
//! block beside the fields ([`Definition::kept`]): no view shows those.
//!
//! A [`Definition`] is what two reads of Memory gave, a value and no second tree:
//! [`DefinitionWriter`] plans `LayoutChange`s from one and answers the batch that Memory's own move
//! makes of them.

use super::{Basis, Block, BlockId, BlockKind, Field, FieldValue, Fields, Reference, TextRun};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_rows::document::{DocumentId, DocumentRead, OpId, TextChange, TextCursor, Version};
use core_rows::form::{self, FormError};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, ContainerRead, DocumentLayout, LayoutChange,
    change_of_this_call,
};
use core_rows::memory::{
    EntityId, LayoutOn, MemoryCalls, NewEntity, Source, TABLE_ENTITY, WriteContext,
};
use core_rows::store::{Batch, DocumentForm, KindDecl, RowKey, Shape, View};
use core_rows::text_diff::{ChangedRun, changed_words};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The cells that say which block a node is. Every other cell of it is a field, by its name.
const CELL_ID: &str = "id";
const CELL_KIND: &str = "kind";

/// The word of Memory's one answer for a line that is not there, hidden or erased.
const NOT_SHOWN: &str = "memory.not_shown";

// ---------------------------------------------------------------------------------------------
// The exact version
// ---------------------------------------------------------------------------------------------

/// Where a definition stands: every head of its layout and every head of its text, each frontier
/// sorted. A version of several heads has no one pin (`Version::pin`), so each is kept whole.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Frontiers {
    pub layout: Version,
    pub text: Version,
}

impl Frontiers {
    pub fn of(layout: &Version, text: &Version) -> Frontiers {
        let whole = |version: &Version| Version::of(version.heads.iter().copied());
        Frontiers {
            layout: whole(layout),
            text: whole(text),
        }
    }
}

/// The exact version of a definition: its line, and where it stands. Memory answers it with every
/// read and write; nobody numbers a version.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Cut {
    pub line: DocumentId,
    pub at: Frontiers,
}

impl Cut {
    /// The cut of a definition of `kind` that no document keeps, made of what it is (the bytes of a
    /// preset's file, the acts that edited one). The same parts give the same cut on every machine, and
    /// all of one kind are versions of one line. It is a name and no address: Memory reads nothing at it.
    pub fn of_parts(kind: &Name, parts: &[&[u8]]) -> Cut {
        let unkept = &b"a definition no document keeps"[..];
        let line: Vec<&[u8]> = vec![unkept, kind.as_str().as_bytes()];
        let named: Vec<&[u8]> = line.iter().chain(parts).copied().collect();
        let version = Version::of([OpId::of(&named)]);
        Cut {
            line: DocumentId::head(EntityId::of(&line)),
            at: Frontiers::of(&version, &Version::default()),
        }
    }
}

/// Why a definition was not read, or a change of it not planned. Nothing is written either way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefinitionError {
    /// Memory refused the move.
    Memory(Refusal),
    /// The reader is not given this line at this cut: one answer for one that is not there, hidden
    /// or erased.
    NotShown(DocumentId),
    /// The cell of this field holds no value of it, or a run the text of this cut does not have.
    Unreadable { block: BlockId, field: Field },
    /// A value has no stored form.
    Form(FormError),
    /// No block of this id stands in the definition.
    NoSuchBlock(BlockId),
    /// Two blocks of one id.
    IdTwice(BlockId),
    /// The block cannot stand there: its zone is not there, is no zone or is inside the block, or
    /// the block it goes after is not in that zone.
    NoPlace(BlockId),
    /// A block of this kind has no such field.
    NoSuchField { block: BlockId, field: Field },
    /// The pack's declaration does not name this kind among those it reads.
    KindNotRead { block: BlockId, kind: BlockKind },
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DefinitionError::Memory(refusal) => write!(f, "{refusal}"),
            DefinitionError::NotShown(_) => f.write_str("this reader is given no such definition"),
            DefinitionError::Unreadable { block, field } => {
                write!(f, "the {} of the block {block} does not read", field.name())
            }
            DefinitionError::Form(why) => write!(f, "{why}"),
            DefinitionError::NoSuchBlock(block) => write!(f, "no block {block} stands there"),
            DefinitionError::IdTwice(block) => write!(f, "two blocks have the id {block}"),
            DefinitionError::NoPlace(block) => write!(f, "the block {block} cannot stand there"),
            DefinitionError::NoSuchField { block, field } => {
                write!(f, "a block of the kind of {block} has no {}", field.name())
            }
            DefinitionError::KindNotRead { block, kind } => {
                write!(
                    f,
                    "the block {block} is a {kind:?}, a kind the pack does not read"
                )
            }
        }
    }
}

impl std::error::Error for DefinitionError {}

impl From<FormError> for DefinitionError {
    fn from(why: FormError) -> DefinitionError {
        DefinitionError::Form(why)
    }
}

/// What a refusal of Memory's says of `line`.
fn refused(line: DocumentId, refusal: Refusal) -> DefinitionError {
    if refusal.word.as_str() == NOT_SHOWN {
        DefinitionError::NotShown(line)
    } else {
        DefinitionError::Memory(refusal)
    }
}

// ---------------------------------------------------------------------------------------------
// Read
// ---------------------------------------------------------------------------------------------

/// What the cell of a field holds: what is said of it, or the run that the words of a text block
/// are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Held {
    Value(FieldValue),
    Run(TextRun),
}

impl Held {
    /// What a cell holds for `field`; `run`: the run the words of the block follow.
    fn of(fields: &Fields, field: Field, run: Option<&TextRun>) -> Option<Held> {
        match run.filter(|_| field == Field::Text) {
            Some(run) => Some(Held::Run(*run)),
            None => fields.get(field).cloned().map(Held::Value),
        }
    }
}

/// A value as a cell holds it: the hex of its stored form.
fn cell<T: Serialize>(value: &T) -> Result<CellValue, DefinitionError> {
    Ok(CellValue::Value(hex::encode(&form::encode(value)?)))
}

fn from_cell<T: Serialize + DeserializeOwned>(cell: &CellValue) -> Option<T> {
    match cell {
        CellValue::Value(stored) => form::decode(&hex::decode_vec(stored)?).ok(),
        CellValue::Map => None,
    }
}

/// Which block a node is, and of what kind; `None` where its cells do not say.
fn block_of(node: &ContainerRead) -> Option<(BlockId, Option<BlockKind>)> {
    let Some(CellValue::Value(id)) = node.cells.get(CELL_ID) else {
        return None;
    };
    Some((BlockId(id.clone()), from_cell(node.cells.get(CELL_KIND)?)?))
}

/// A definition as it stood at one cut: read from its document ([`DefinitionReader`]), or handed whole
/// where no document is asked ([`Definition::of_blocks`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// The kind it is kept as.
    pub kind: Name,
    pub cut: Cut,
    /// Its blocks in the order of the tree, a zone before what it holds. First of all, where
    /// something is said of the whole definition, the block of [`BlockId::WHOLE`].
    pub blocks: Vec<Block>,
    /// The nodes that are no block this build reads (one with no id, of an unknown kind, of an id
    /// that stands already or in no zone) and those with a field it does not know. They stay as
    /// they are, and are named here so that a reader can say so.
    pub unread: BTreeSet<ContainerId>,
    /// What a pack keeps of a block beside its fields.
    pub kept: Kept,
    /// What stands under an id that another block has, each with what is in it: two writers each made the block at one
    /// moment. The one that comes first is the block, for every reader; these are for a pack that can join what the
    /// others say to it. [`DefinitionSave`] takes them out.
    pub twins: Vec<Twin>,
    nodes: BTreeMap<BlockId, ContainerId>,
    runs: BTreeMap<BlockId, TextRun>,
    /// The text of a block's own line, where one was written.
    lines: BTreeMap<BlockId, DocumentRead>,
    /// The text blocks whose words a cell holds: it says them, whatever the block's own line reads.
    in_cells: BTreeSet<BlockId>,
    /// Those of `unread` whose id another node stands under: two writers each made the block at one moment.
    again: BTreeSet<ContainerId>,
}

/// What a pack keeps of the blocks of a definition beside their fields, by block, then by name: cells of the block's
/// node whose names stand under the pack's own (`<pack>.<word>`: no field of a block has a dot in its name). They are
/// data of the pack, which alone knows what they say: no view shows them, no layer lays them, and a reader that knows
/// none of them reads the block all the same.
pub type Kept = BTreeMap<BlockId, BTreeMap<String, String>>;

/// A block that is not read as one, for another stands under its id ([`Definition::twins`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Twin {
    pub block: Block,
    pub kept: BTreeMap<String, String>,
}

impl Definition {
    /// The definition of `kind` that `blocks` are, listed with a zone before what it holds: a preset a
    /// pack ships as a file, or one that was read before and kept with its cut. A layer takes it as it
    /// takes any other. It has no node, so no write is made on it.
    pub fn of_blocks(kind: Name, cut: Cut, blocks: Vec<Block>) -> Definition {
        Definition {
            blocks,
            ..Definition::empty(&kind, cut)
        }
    }

    pub fn block(&self, id: &BlockId) -> Option<&Block> {
        self.blocks.iter().find(|block| block.id == *id)
    }

    /// The node that holds the block, the same through every edit and move of it.
    pub fn node(&self, id: &BlockId) -> Option<ContainerId> {
        self.nodes.get(id).copied()
    }

    /// The definition of `cut` with nothing in it.
    fn empty(kind: &Name, cut: Cut) -> Definition {
        Definition {
            kind: kind.clone(),
            cut,
            blocks: Vec::new(),
            unread: BTreeSet::new(),
            kept: Kept::new(),
            twins: Vec::new(),
            nodes: BTreeMap::new(),
            runs: BTreeMap::new(),
            lines: BTreeMap::new(),
            in_cells: BTreeSet::new(),
            again: BTreeSet::new(),
        }
    }
}

/// What one node says of its block.
#[derive(Default)]
struct Said {
    fields: Fields,
    kept: BTreeMap<String, String>,
    run: Option<TextRun>,
    /// A cell says its words, and not its own line.
    in_a_cell: bool,
    /// It has a cell of a field this build does not know.
    unknown: bool,
}

/// The id of the one block of a definition that is a single text: the shipped file of a pack, and each branch a vault
/// keeps of it (`definition::shipped_texts`).
pub const ONE_TEXT: &str = "text";

impl Definition {
    /// The definition a single text is: `words`, whole, as the one text block of a definition kept as `kind`. `cut` says
    /// where they stand. Every word of the line belongs to the block, those written after its last one too.
    pub fn of_one_text(kind: &Name, cut: Cut, words: String) -> Definition {
        let block = Block::new(ONE_TEXT, BlockKind::Text).with(FieldValue::Text(words));
        Definition::of_blocks(kind.clone(), cut, vec![block])
    }
}

/// True where `node` is the one text block of such a definition.
pub fn is_one_text(node: &ContainerRead) -> bool {
    matches!(node.cells.get(CELL_ID), Some(CellValue::Value(id)) if id == ONE_TEXT)
}

/// The cells of the node that is the one text block of a line whose own text document holds the words: its id, its kind
/// and the run of `text` from its start to its end, as [`DefinitionReader`] reads them.
pub fn one_text_cells(text: &DocumentRead) -> Result<Vec<(String, CellValue)>, DefinitionError> {
    let run = TextRun {
        from: text.cursor(0),
        to: text.cursor(text.places.len()),
    };
    Ok(vec![
        (CELL_ID.to_string(), CellValue::Value(ONE_TEXT.to_string())),
        (CELL_KIND.to_string(), cell(&Some(BlockKind::Text))?),
        (Field::Text.name().to_string(), cell(&Held::Run(run))?),
    ])
}

/// Reads definitions for one act, through its view: what the view does not show is not there.
#[derive(Clone, Copy)]
pub struct DefinitionReader<'a> {
    pub memory: &'a dyn MemoryCalls,
    pub view: &'a dyn View,
}

impl DefinitionReader<'_> {
    /// The definition kept as `kind` on `line`, at `at` (`None`: as it stands).
    pub fn read(
        &self,
        kind: &Name,
        line: DocumentId,
        at: Option<&Frontiers>,
    ) -> Result<Definition, DefinitionError> {
        let shape = Shape::Entity {
            document: Some(DocumentForm::Text),
        };
        let tree = KindDecl::new(kind.clone(), TABLE_ENTITY, shape);
        let tree = tree.laid_out_as(DocumentLayout::Tree);
        let layout = self
            .memory
            .read_layout(self.view, &tree, line, at.map(|at| &at.layout), None)
            .map_err(|refusal| refused(line, refusal))?;
        let text = self
            .memory
            .read_at(self.view, line, at.map(|at| &at.text))
            .ok_or(DefinitionError::NotShown(line))?;
        let at = Frontiers::of(&layout.version, &text.version);
        let mut read = Definition::empty(kind, Cut { line, at });
        let root = layout.containers.get(&ContainerId::root(line.entity));
        let top = root.into_iter().flat_map(|root| root.children.iter().rev());
        // Each node still to read, with the zone it stands in and whether that zone is a twin's.
        let mut open: Vec<(ContainerId, BlockId, bool)> =
            top.map(|child| (*child, BlockId::WHOLE, false)).collect();
        while let Some((node, zone, in_twin)) = open.pop() {
            let Some(container) = layout.containers.get(&node) else {
                continue;
            };
            let in_its_place = |id: &BlockId, kind: Option<BlockKind>| {
                !id.is_whole() || (zone.is_whole() && kind.is_none())
            };
            let block = block_of(container).filter(|(id, kind)| in_its_place(id, *kind));
            let Some((id, kind)) = block else {
                read.unread.extend((!in_twin).then_some(node));
                continue;
            };
            let words = layout.texts.get(&node);
            let said = self.said_of(line, &text, container, words, (&id, kind));
            let inside = container.children.iter().rev().copied();
            if in_twin || read.nodes.contains_key(&id) {
                if !in_twin {
                    read.again.insert(node);
                    read.unread.insert(node);
                }
                if let Ok(said) = said {
                    if kind.is_none() {
                        open.extend(inside.map(|child| (child, id.clone(), true)));
                    }
                    let (fields, kept) = (said.fields, said.kept);
                    let block = Block {
                        id,
                        kind,
                        zone,
                        fields,
                    };
                    read.twins.push(Twin { block, kept });
                }
                continue;
            }
            let said = said?;
            if said.unknown {
                read.unread.insert(node);
            }
            if said.in_a_cell {
                read.in_cells.insert(id.clone());
            }
            if !said.kept.is_empty() {
                read.kept.insert(id.clone(), said.kept);
            }
            read.runs.extend(said.run.map(|run| (id.clone(), run)));
            read.lines.extend(
                words
                    .filter(|_| kind == Some(BlockKind::Text))
                    .map(|own| (id.clone(), own.clone())),
            );
            if kind.is_none() && !id.is_whole() {
                open.extend(inside.map(|child| (child, id.clone(), false)));
            } else {
                read.unread.extend(inside);
            }
            read.nodes.insert(id.clone(), node);
            let first = if id.is_whole() { 0 } else { read.blocks.len() };
            let fields = said.fields;
            read.blocks.insert(
                first,
                Block {
                    id,
                    kind,
                    zone,
                    fields,
                },
            );
        }
        Ok(read)
    }

    /// What the cells of one node say of the block `id` of `kind`, and its own words (`own`) where no cell says them.
    fn said_of(
        &self,
        line: DocumentId,
        text: &DocumentRead,
        node: &ContainerRead,
        own: Option<&DocumentRead>,
        (id, kind): (&BlockId, Option<BlockKind>),
    ) -> Result<Said, DefinitionError> {
        let mut said = Said::default();
        for (name, cell) in &node.cells {
            if name == CELL_ID || name == CELL_KIND {
                continue;
            }
            if let (true, CellValue::Value(word)) = (name.contains('.'), cell) {
                said.kept.insert(name.clone(), word.clone());
                continue;
            }
            let Some(field) = Field::ALL.into_iter().find(|field| field.name() == name) else {
                said.unknown = true;
                continue;
            };
            let value = match from_cell(cell) {
                Some(Held::Value(value)) if value.field() == field => Some(value),
                Some(Held::Run(run)) if field == Field::Text => {
                    said.run = Some(run);
                    self.words(line, text, &run).map(FieldValue::Text)
                }
                _ => None,
            };
            let unreadable = || DefinitionError::Unreadable {
                block: id.clone(),
                field,
            };
            said.fields.set(value.ok_or_else(unreadable)?);
        }
        said.in_a_cell = said.fields.get(Field::Text).is_some();
        if let Some(own) = own.filter(|_| kind == Some(BlockKind::Text) && !said.in_a_cell) {
            said.fields.set(FieldValue::Text(own.text.clone()));
        }
        Ok(said)
    }

    /// The definition a reference names, at the version it reads; `None` where the reader is not
    /// given it. One that is given and does not read is an error, as it is where it is read itself.
    pub fn follow(&self, to: &Reference) -> Result<Option<Definition>, DefinitionError> {
        let at = match &to.basis {
            Basis::Following => None,
            Basis::Pinned(at) => Some(at),
        };
        match self.read(&to.kind, to.line, at) {
            Err(DefinitionError::NotShown(_)) => Ok(None),
            read => read.map(Some),
        }
    }

    /// The words of `run` in `text`; `None` where one of its ends is no place of that version.
    fn words(&self, line: DocumentId, text: &DocumentRead, run: &TextRun) -> Option<String> {
        let offset = |end: &TextCursor| {
            let deleted = || {
                self.memory
                    .cursor_offset(self.view, line, Some(&text.version), end)
            };
            text.offset(end).or_else(deleted)
        };
        let (from, to) = (offset(&run.from)?, offset(&run.to)?);
        Some(
            text.text
                .chars()
                .skip(from)
                .take(to.saturating_sub(from))
                .collect(),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Where the blocks stand
// ---------------------------------------------------------------------------------------------

/// Which block stands in which zone, and in what order: ids alone. The top is the zone
/// [`BlockId::WHOLE`], and the block of that id stands in none.
#[derive(Clone, Debug, Default)]
pub(super) struct Outline {
    zones: BTreeMap<BlockId, BlockId>,
    inside: BTreeMap<BlockId, Vec<BlockId>>,
}

impl Outline {
    /// The outline of blocks listed with a zone before what it holds.
    pub(super) fn of(blocks: &[Block]) -> Outline {
        let mut outline = Outline::default();
        for block in blocks.iter().filter(|block| !block.id.is_whole()) {
            outline.zones.insert(block.id.clone(), block.zone.clone());
            outline
                .inside
                .entry(block.zone.clone())
                .or_default()
                .push(block.id.clone());
        }
        outline
    }

    pub(super) fn inside(&self, zone: &BlockId) -> &[BlockId] {
        self.inside.get(zone).map(Vec::as_slice).unwrap_or_default()
    }

    /// The zone `block` stands in.
    pub(super) fn zone_of(&self, block: &BlockId) -> BlockId {
        self.zones.get(block).cloned().unwrap_or(BlockId::WHOLE)
    }

    /// Puts `block`, with everything in it, into `zone`: just after the first of `after` that
    /// stands there, else first. False, and nothing is changed, where the zone does not stand or
    /// is inside the block.
    pub(super) fn place(&mut self, block: &BlockId, zone: &BlockId, after: &[BlockId]) -> bool {
        let mut around = zone;
        while !around.is_whole() {
            match self.zones.get(around) {
                Some(outer) if around != block => around = outer,
                _ => return false,
            }
        }
        if block.is_whole() {
            return false;
        }
        if let Some(left) = self.zones.insert(block.clone(), zone.clone()) {
            self.inside
                .entry(left)
                .or_default()
                .retain(|sibling| sibling != block);
        }
        let siblings = self.inside.entry(zone.clone()).or_default();
        let stands = |id: &BlockId| siblings.iter().position(|sibling| sibling == id);
        let at = after.iter().find_map(stands).map_or(0, |before| before + 1);
        siblings.insert(at, block.clone());
        true
    }

    /// Takes `block` out with everything in it, and answers all that went.
    pub(super) fn take_out(&mut self, block: &BlockId) -> Vec<BlockId> {
        let Some(zone) = self.zones.get(block).cloned() else {
            return Vec::new();
        };
        self.inside
            .entry(zone)
            .or_default()
            .retain(|sibling| sibling != block);
        let (mut out, mut next) = (vec![block.clone()], 0);
        while let Some(gone) = out.get(next).cloned() {
            self.zones.remove(&gone);
            out.extend(self.inside.remove(&gone).unwrap_or_default());
            next += 1;
        }
        out
    }

    /// Every block, a zone before what it holds.
    fn in_order(&self) -> Vec<BlockId> {
        let mut order = Vec::with_capacity(self.zones.len());
        let mut open: Vec<&BlockId> = self.inside(&BlockId::WHOLE).iter().rev().collect();
        while let Some(id) = open.pop() {
            order.push(id.clone());
            open.extend(self.inside(id).iter().rev());
        }
        order
    }

    fn spot(&self, block: &BlockId) -> Spot {
        let zone = self.zone_of(block);
        let siblings = self.inside(&zone);
        let at = siblings.iter().position(|sibling| sibling == block);
        let after = at
            .and_then(|at| at.checked_sub(1))
            .map(|before| siblings[before].clone());
        Spot { zone, after }
    }
}

// ---------------------------------------------------------------------------------------------
// Compare
// ---------------------------------------------------------------------------------------------

/// What changed between two definitions, and between which two cuts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub from: Cut,
    pub to: Cut,
    /// In the order of the block ids, and for one block where it stands, then its fields in the
    /// order of their names.
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub block: BlockId,
    pub what: Changed,
}

/// What became of a block. One that is of another kind under its old id was removed and added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Changed {
    Removed(Block),
    Added(Block),
    /// It stands in another zone, or in another order among those that stayed in its zone (the
    /// fewest that tell the new order).
    Moved {
        from: Spot,
        to: Spot,
    },
    /// `None`: nothing is said of the field there.
    Field {
        field: Field,
        before: Option<FieldValue>,
        after: Option<FieldValue>,
    },
}

/// Where a block stands: its zone, and the block before it there (`None`: it is the first).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub zone: BlockId,
    pub after: Option<BlockId>,
}

/// What changed from `from` to `to`, block by block by its id. The words of a text block are
/// compared as they read, whichever way the block holds them.
pub fn compare(from: &Definition, to: &Definition) -> Comparison {
    Comparison {
        from: from.cut.clone(),
        to: to.cut.clone(),
        changes: changes(&from.blocks, &to.blocks),
    }
}

fn by_id(blocks: &[Block]) -> BTreeMap<&BlockId, &Block> {
    blocks.iter().map(|block| (&block.id, block)).collect()
}

/// [`compare`], of the blocks alone.
pub(super) fn changes(from: &[Block], to: &[Block]) -> Vec<Change> {
    let (before, after) = (by_id(from), by_id(to));
    let (was, is) = (Outline::of(from), Outline::of(to));
    let stays = |id: &BlockId| match (before.get(id), after.get(id)) {
        (Some(before), Some(after)) => before.kind == after.kind,
        _ => false,
    };
    let mut resting: BTreeSet<&BlockId> = BTreeSet::new();
    for (zone, siblings) in &is.inside {
        let places: BTreeMap<&BlockId, usize> = was
            .inside(zone)
            .iter()
            .enumerate()
            .map(|(place, id)| (id, place))
            .collect();
        let stayed = siblings.iter().filter(|id| stays(id));
        let stayed: Vec<(usize, &BlockId)> = stayed
            .filter_map(|id| Some((*places.get(id)?, id)))
            .collect();
        resting.extend(longest_rising(&stayed));
    }
    let whole = Block::whole();
    let mut changes = Vec::new();
    for id in before
        .keys()
        .chain(after.keys())
        .copied()
        .collect::<BTreeSet<&BlockId>>()
    {
        let (mut old, mut new) = (before.get(id).copied(), after.get(id).copied());
        if id.is_whole() {
            // The definition itself is always there; its block stands for what is said of it.
            (old, new) = (old.or(Some(&whole)), new.or(Some(&whole)));
        }
        let mut changed = |what| {
            changes.push(Change {
                block: id.clone(),
                what,
            })
        };
        if let (Some(old), Some(new)) = (old, new)
            && old.kind == new.kind
        {
            if !id.is_whole() && !resting.contains(id) {
                changed(Changed::Moved {
                    from: was.spot(id),
                    to: is.spot(id),
                });
            }
            for field in Field::ALL {
                let (before, after) = (old.fields.get(field), new.fields.get(field));
                if before != after {
                    let (before, after) = (before.cloned(), after.cloned());
                    changed(Changed::Field {
                        field,
                        before,
                        after,
                    });
                }
            }
        } else {
            old.into_iter()
                .for_each(|block| changed(Changed::Removed(block.clone())));
            new.into_iter()
                .for_each(|block| changed(Changed::Added(block.clone())));
        }
    }
    changes
}

/// One longest run of `siblings`, in their order, whose places rise: those that kept their order,
/// so that the rest are the fewest that moved.
fn longest_rising<'b>(siblings: &[(usize, &'b BlockId)]) -> Vec<&'b BlockId> {
    // `ends[n]`: which sibling a rising run of n + 1 ends in, the one of the least place.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(siblings.len());
    for (at, (place, _)) in siblings.iter().enumerate() {
        let shorter = ends.partition_point(|end| siblings[*end].0 < *place);
        before.push(shorter.checked_sub(1).map(|run| ends[run]));
        match ends.get_mut(shorter) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut rising = Vec::with_capacity(ends.len());
    let mut last = ends.last().copied();
    while let Some(at) = last {
        rising.push(siblings[at].1);
        last = before[at];
    }
    rising
}

// ---------------------------------------------------------------------------------------------
// Write
// ---------------------------------------------------------------------------------------------

/// One change of a definition, asked for by block id. It is plain data: one who may not write the
/// definition can propose it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    /// Puts a new block in its zone, just after `after` there (`None`: first).
    Put {
        block: Block,
        after: Option<BlockId>,
    },
    /// Says a field anew. Said of the words of a block that followed a run, they are its own again.
    Set { block: BlockId, value: FieldValue },
    /// Makes the words of a text block a run of the definition's own text document.
    Hold { block: BlockId, run: TextRun },
    /// Says nothing of a field any more.
    Clear { block: BlockId, field: Field },
    /// Moves a block, with everything in it, into `zone`, just after `after` there (`None`: first).
    Move {
        block: BlockId,
        zone: BlockId,
        after: Option<BlockId>,
    },
    /// Takes a block out with everything in it.
    Remove { block: BlockId },
}

/// Plans the writes of one act to definitions of one kind. Each answers the cut the definition
/// stands at after it, and the batch of Memory's own move, which the body puts in its answer; the
/// Gate judges it as it judges any other. A write that changes nothing answers the same cut and an
/// empty batch.
///
/// THE COST OF AN ORDER: a read of a layout does not tell the slot a node stands in, so a block is
/// put after its neighbours by putting them, in their order, first again. The blocks after it stay
/// as they are; those before it are moved to where they stand, and another machine's move of one of
/// them at the same moment may lose to that.
#[derive(Clone, Copy)]
pub struct DefinitionWriter<'a> {
    pub memory: &'a dyn MemoryCalls,
    pub view: &'a dyn View,
    /// The kind, as the pack declares it.
    pub kind: &'a KindDecl,
    /// The block kinds the pack reads in it (`DefinitionDecl::blocks`): no other is put.
    pub blocks: &'a [BlockKind],
    pub cx: &'a WriteContext,
    pub source: Source,
    /// The rows the write came from; empty for ground truth.
    pub written_from: &'a [RowKey],
}

/// The blocks of `on` after `edits`, made one after another: what [`DefinitionWriter::edit`] writes of
/// them. The words of a block an edit made follow a run stand empty here, for only a read tells them.
pub fn edited(on: &Definition, edits: &[Edit]) -> Result<Vec<Block>, DefinitionError> {
    made(on, edits).map(|(blocks, _)| blocks)
}

/// [`edited`], and the runs the words of its blocks follow.
fn made(
    on: &Definition,
    edits: &[Edit],
) -> Result<(Vec<Block>, BTreeMap<BlockId, TextRun>), DefinitionError> {
    let mut outline = Outline::of(&on.blocks);
    let mut runs = on.runs.clone();
    let mut blocks: BTreeMap<BlockId, Block> = on
        .blocks
        .iter()
        .map(|block| (block.id.clone(), block.clone()))
        .collect();
    for edit in edits {
        match edit {
            Edit::Put { block, after } => {
                if blocks.contains_key(&block.id) {
                    return Err(DefinitionError::IdTwice(block.id.clone()));
                }
                if !block.id.is_whole() {
                    put(
                        &mut outline,
                        &blocks,
                        &block.id,
                        &block.zone,
                        after.as_ref(),
                    )?;
                }
                blocks.insert(block.id.clone(), block.clone());
            }
            Edit::Move { block, zone, after } => {
                said_of(&mut blocks, block)?.zone = zone.clone();
                put(&mut outline, &blocks, block, zone, after.as_ref())?;
            }
            Edit::Set { block, value } => {
                if value.field() == Field::Text {
                    runs.remove(block);
                }
                said_of(&mut blocks, block)?.fields.set(value.clone());
            }
            Edit::Hold { block, run } => {
                // The words are read with the run; till then the block says that it has some.
                said_of(&mut blocks, block)?
                    .fields
                    .set(FieldValue::Text(String::new()));
                runs.insert(block.clone(), *run);
            }
            Edit::Clear { block, field } => {
                if *field == Field::Text {
                    runs.remove(block);
                }
                said_of(&mut blocks, block)?.fields.clear(*field);
            }
            Edit::Remove { block } => {
                if blocks.remove(block).is_none() {
                    return Err(DefinitionError::NoSuchBlock(block.clone()));
                }
                for gone in outline.take_out(block) {
                    blocks.remove(&gone);
                    runs.remove(&gone);
                }
            }
        }
    }
    let whole = blocks.remove(&BlockId::WHOLE);
    let standing = outline
        .in_order()
        .into_iter()
        .filter_map(|id| blocks.remove(&id));
    Ok((whole.into_iter().chain(standing).collect(), runs))
}

impl DefinitionWriter<'_> {
    /// `edits`, made one after another on the definition as read. Only the nodes and cells they
    /// change are written.
    pub fn edit(&self, on: &Definition, edits: &[Edit]) -> Result<(Cut, Batch), DefinitionError> {
        let (wanted, runs) = made(on, edits)?;
        self.write(on, &wanted, &runs)
    }

    /// Opens a definition of `blocks`, listed with a zone before what it holds, as the new entity
    /// `new`: the entity and its tree land in one batch of Memory's, so no reader finds the one
    /// without the other.
    pub fn open(&self, new: NewEntity, blocks: &[Block]) -> Result<(Cut, Batch), DefinitionError> {
        let nothing = Cut::of_parts(&self.kind.name, &[]);
        let nothing = Definition::of_blocks(self.kind.name.clone(), nothing, Vec::new());
        self.stand(&nothing, blocks)?;
        let mut cells: Vec<Vec<(&str, CellValue)>> = Vec::with_capacity(blocks.len());
        for block in blocks {
            let mut said = vec![
                (CELL_ID, CellValue::Value(block.id.0.clone())),
                (CELL_KIND, cell(&block.kind)?),
            ];
            for value in block.fields.values() {
                said.push((value.field().name(), cell(&Held::Value(value.clone()))?));
            }
            cells.push(said);
        }
        let laid = |root: ContainerId| {
            let mut changes: Vec<LayoutChange> = Vec::new();
            let mut nodes: BTreeMap<&BlockId, ContainerId> = BTreeMap::new();
            // The slot of the last block put into each zone: the next one goes just after it.
            let mut last: BTreeMap<&BlockId, OpId> = BTreeMap::new();
            for (block, cells) in blocks.iter().zip(&cells) {
                let slot = change_of_this_call(changes.len());
                let parent = nodes.get(&block.zone).copied().unwrap_or(root);
                let after = last.insert(&block.zone, slot);
                let at = ChildPlace { parent, after };
                changes.push(LayoutChange::Insert { at });
                let map = ContainerId::made_by(slot);
                if !block.id.is_whole() {
                    nodes.insert(&block.id, map);
                }
                changes.extend(cells.iter().map(|(name, value)| LayoutChange::Set {
                    map,
                    name: name.to_string(),
                    value: Some(value.clone()),
                }));
            }
            changes
        };
        let opened = self
            .memory
            .put_entity_laid_out(self.view, self.kind, self.cx, new, &laid);
        let (entity, at, batch) = opened.map_err(DefinitionError::Memory)?;
        let layout = at.layout.unwrap_or_default();
        let cut = Cut {
            line: DocumentId::head(entity),
            at: Frontiers::of(&layout, &at.text),
        };
        Ok((cut, batch))
    }

    /// Makes the definition `blocks`, listed with a zone before what it holds. A block that stands
    /// under its id and is of the same kind keeps its node, and only what differs is written; one
    /// that is not listed is taken out. Words that follow a run and are listed as they read go on
    /// following it.
    pub fn save(&self, on: &Definition, blocks: &[Block]) -> Result<(Cut, Batch), DefinitionError> {
        self.write(on, blocks, &following(on, blocks))
    }

    /// Opens a line of the definition that starts at `cut`, by Memory's own fork. Memory answers
    /// the line, and says what a reader is given of it. The line it starts from stays as it is.
    pub fn fork_at(&self, cut: &Cut) -> Result<(DocumentId, Batch), DefinitionError> {
        let forked = self
            .memory
            .fork_at(self.view, self.kind, self.cx, cut.line, &cut.at.text);
        forked.map_err(|refusal| refused(cut.line, refusal))
    }

    /// The changes that make `on` into `wanted`: first the blocks to where they stand, the zones
    /// before what they hold; then out with those that went; then the cells that differ.
    fn write(
        &self,
        on: &Definition,
        wanted: &[Block],
        runs: &BTreeMap<BlockId, TextRun>,
    ) -> Result<(Cut, Batch), DefinitionError> {
        let changes = self.plan(on, wanted, runs, None)?;
        if changes.is_empty() {
            return Ok((on.cut.clone(), Batch::new()));
        }
        let (layout, batch) = self.edit_layout(on, changes)?;
        Ok((
            Cut {
                line: on.cut.line,
                at: Frontiers::of(&layout, &on.cut.at.text),
            },
            batch,
        ))
    }

    /// Plans all changes for one call to Memory. For [`DefinitionSave`], `kept` supplies what the
    /// pack keeps of each block, words are characters of the block's own line, and a second node
    /// of a block goes.
    fn plan(
        &self,
        on: &Definition,
        wanted: &[Block],
        runs: &BTreeMap<BlockId, TextRun>,
        kept: Option<&Kept>,
    ) -> Result<Vec<LayoutChange>, DefinitionError> {
        let before = by_id(&on.blocks);
        let kinds = self.stand(on, wanted)?;
        // A block keeps its node for as long as it stands and is of one kind.
        let stands = |id: &BlockId| {
            before
                .get(id)
                .is_some_and(|was| kinds.get(id) == Some(&was.kind))
        };
        let (was, is) = (Outline::of(&on.blocks), Outline::of(wanted));
        let mut nodes = on.nodes.clone();
        nodes.retain(|id, _| stands(id));
        let root = ContainerId::root(on.cut.line.entity);
        let mut changes: Vec<LayoutChange> = Vec::new();
        let top = BlockId::WHOLE;
        if kinds.contains_key(&top) && !nodes.contains_key(&top) {
            let node = Self::insert(&mut changes, root);
            nodes.insert(top.clone(), node);
        }
        let zones = wanted
            .iter()
            .filter(|block| block.kind.is_none() && !block.id.is_whole());
        for zone in std::iter::once(&top).chain(zones.map(|zone| &zone.id)) {
            let parent = if zone.is_whole() { root } else { nodes[zone] };
            let now = if zone.is_whole() || stands(zone) {
                was.inside(zone)
            } else {
                &[]
            };
            let then = is.inside(zone);
            let placed = then.len() - resting(now, then, stands);
            for id in then[..placed].iter().rev() {
                let at = ChildPlace {
                    parent,
                    after: None,
                };
                match nodes.get(id) {
                    Some(child) => changes.push(LayoutChange::Move { child: *child, at }),
                    None => {
                        let node = Self::insert(&mut changes, parent);
                        nodes.insert(id.clone(), node);
                    }
                }
            }
        }
        for gone in on.blocks.iter().filter(|block| !stands(&block.id)) {
            // What stands in a zone that goes, goes with it.
            if gone.zone.is_whole() || stands(&gone.zone) {
                changes.push(LayoutChange::Remove {
                    child: on.nodes[&gone.id],
                });
            }
        }
        if kept.is_some() {
            let again = on.again.iter();
            changes.extend(again.map(|child| LayoutChange::Remove { child: *child }));
        }
        for block in wanted {
            let map = nodes[&block.id];
            let set = |name: &str, value| LayoutChange::Set {
                map,
                name: name.to_string(),
                value,
            };
            let was = before.get(&block.id).filter(|_| stands(&block.id));
            if was.is_none() {
                changes.push(set(CELL_ID, Some(CellValue::Value(block.id.0.clone()))));
                changes.push(set(CELL_KIND, Some(cell(&block.kind)?)));
            }
            for field in Field::ALL {
                let mut now =
                    was.and_then(|was| Held::of(&was.fields, field, on.runs.get(&block.id)));
                let mut then = Held::of(&block.fields, field, runs.get(&block.id));
                let of_words = field == Field::Text && block.kind == Some(BlockKind::Text);
                if of_words && kept.is_some() && !matches!(then, Some(Held::Run(_))) {
                    let line = on.lines.get(&block.id).filter(|_| was.is_some());
                    let said = match &then {
                        Some(Held::Value(FieldValue::Text(words))) => words.as_str(),
                        _ => "",
                    };
                    let respelled = respelled(line, said);
                    // What its own line says needs no cell; where it says nothing yet, only empty words do.
                    if line.is_some() || !respelled.is_empty() {
                        then = None;
                    }
                    if !on.in_cells.contains(&block.id) {
                        now = None;
                    }
                    let respelled = respelled.into_iter();
                    changes
                        .extend(respelled.map(|change| LayoutChange::Text { block: map, change }));
                }
                if now == then {
                    continue;
                }
                changes.push(set(field.name(), then.map(|held| cell(&held)).transpose()?));
            }
            let Some(kept) = kept else { continue };
            let nothing = BTreeMap::new();
            let now = was.and_then(|_| on.kept.get(&block.id)).unwrap_or(&nothing);
            let then = kept.get(&block.id).unwrap_or(&nothing);
            for name in now.keys().chain(then.keys()).collect::<BTreeSet<_>>() {
                if now.get(name) != then.get(name) {
                    let word = then.get(name).cloned();
                    changes.push(set(name, word.map(CellValue::Value)));
                }
            }
        }
        Ok(changes)
    }

    /// Whether `wanted` may stand as one definition after `on`, and the kind of each of its blocks: each
    /// in a zone listed before it, under an id of its own, of a kind the pack reads where it is new, and
    /// with nothing new said of a field a block of its kind has not.
    fn stand<'w>(
        &self,
        on: &Definition,
        wanted: &'w [Block],
    ) -> Result<BTreeMap<&'w BlockId, Option<BlockKind>>, DefinitionError> {
        let mut kinds: BTreeMap<&BlockId, Option<BlockKind>> = BTreeMap::new();
        for block in wanted {
            let in_zone = block.zone.is_whole() || kinds.get(&block.zone) == Some(&None);
            let whole = block.zone.is_whole() && block.kind.is_none();
            if !in_zone || (block.id.is_whole() && !whole) {
                return Err(DefinitionError::NoPlace(block.id.clone()));
            }
            if kinds.insert(&block.id, block.kind).is_some() {
                return Err(DefinitionError::IdTwice(block.id.clone()));
            }
            let was = on.block(&block.id).filter(|was| was.kind == block.kind);
            if let Some(kind) = block.kind
                && was.is_none()
                && !self.blocks.contains(&kind)
            {
                return Err(DefinitionError::KindNotRead {
                    block: block.id.clone(),
                    kind,
                });
            }
            let mut said = block.fields.values();
            let unfit = said.find(|value| {
                let stood = was.and_then(|was| was.fields.get(value.field()));
                !value.field().is_of(block.kind) && stood != Some(*value)
            });
            if let Some(value) = unfit {
                return Err(DefinitionError::NoSuchField {
                    block: block.id.clone(),
                    field: value.field(),
                });
            }
        }
        Ok(kinds)
    }

    /// Inserts a node first under `parent`. Its name always comes from `change_of_this_call(n)`,
    /// where `n` is the index of the insert. Later changes can name it without asking Memory for
    /// a partial batch, so `edit` and `save` call `edit_layout` at most once per act.
    fn insert(changes: &mut Vec<LayoutChange>, parent: ContainerId) -> ContainerId {
        let node = ContainerId::made_by(change_of_this_call(changes.len()));
        changes.push(LayoutChange::Insert {
            at: ChildPlace {
                parent,
                after: None,
            },
        });
        node
    }

    fn edit_layout(
        &self,
        on: &Definition,
        changes: Vec<LayoutChange>,
    ) -> Result<(Version, Batch), DefinitionError> {
        let (line, at) = (on.cut.line, &on.cut.at.layout);
        self.memory
            .edit_layout(
                self.view,
                self.kind,
                self.cx,
                line,
                at,
                changes,
                self.source,
                self.written_from,
            )
            .map_err(|refusal| refused(line, refusal))
    }
}

/// The changes of a block's own line (`None`: it has none) that make it read `words`, one for each stretch that differs:
/// what another writer puts between two of them at the same moment stands. Empty: it reads so already.
fn respelled(line: Option<&DocumentRead>, words: &str) -> Vec<TextChange> {
    let nothing = DocumentRead::default();
    let line = line.unwrap_or(&nothing);
    let said: Vec<char> = words.chars().collect();
    let change = |run: ChangedRun| TextChange {
        from: line.cursor(run.base.0),
        to: line.cursor(run.base.1),
        insert: said[run.text.0..run.text.1].iter().collect(),
    };
    changed_words(&line.text, words)
        .into_iter()
        .map(change)
        .collect()
}

/// One act's save of a definition that is written FROM a row of the same act: the row that stands for the version the
/// save makes, so that an erase of that row takes what was written with it. No view gives that row before the act is
/// written, so [`DefinitionWriter::open`] and [`DefinitionWriter::save`] cannot write from it.
///
/// It differs from them in three more ways. The words of a text block are written as characters of the block's own
/// line, so two saves made at one moment keep what each wrote, and a search finds them. What the pack keeps of a block
/// ([`Definition::kept`]) is saved with it. And a block that two writers made at one moment under one id is made one
/// again: the node that is read stays.
#[derive(Clone, Copy)]
pub struct DefinitionSave<'a> {
    /// Who writes, and from which rows: each stands where the act's reader is shown it, or in `batch`.
    pub writer: DefinitionWriter<'a>,
    /// What the act writes so far. The save reads its sources there and answers rows to join to it.
    pub batch: &'a Batch,
}

impl DefinitionSave<'_> {
    /// Puts the entity `new` and lays it out as `blocks`, listed with a zone before what it holds.
    pub fn first(
        &self,
        new: NewEntity,
        blocks: &[Block],
        kept: &Kept,
    ) -> Result<(Cut, Batch), DefinitionError> {
        let kind = &self.writer.kind.name;
        let line = DocumentId::head(EntityId::of(&[kind.as_str().as_bytes(), &new.origin]));
        let nowhere = Version::default();
        let at = Frontiers::of(&nowhere, &nowhere);
        let nothing = Definition::empty(kind, Cut { line, at });
        self.write(&nothing, LayoutOn::New(new), blocks, kept)
    }

    /// Makes the definition `blocks`, as [`DefinitionWriter::save`] does. One that changes nothing answers the same cut
    /// and an empty batch.
    pub fn save(
        &self,
        on: &Definition,
        blocks: &[Block],
        kept: &Kept,
    ) -> Result<(Cut, Batch), DefinitionError> {
        let line = LayoutOn::Line(on.cut.line, on.cut.at.layout.clone());
        self.write(on, line, blocks, kept)
    }

    fn write(
        &self,
        on: &Definition,
        at: LayoutOn,
        blocks: &[Block],
        kept: &Kept,
    ) -> Result<(Cut, Batch), DefinitionError> {
        let DefinitionWriter {
            memory,
            view,
            kind,
            cx,
            source,
            written_from,
            ..
        } = self.writer;
        let runs = following(on, blocks);
        let changes = self.writer.plan(on, blocks, &runs, Some(kept))?;
        if changes.is_empty() && matches!(at, LayoutOn::Line(..)) {
            return Ok((on.cut.clone(), Batch::new()));
        }
        let made = memory.edit_layout_in_batch(
            view,
            kind,
            cx,
            at,
            changes,
            source,
            written_from,
            self.batch,
        );
        let (line, layout, batch) = made.map_err(|refusal| refused(on.cut.line, refusal))?;
        let at = Frontiers::of(&layout, &on.cut.at.text);
        Ok((Cut { line, at }, batch))
    }
}

/// The runs the words of `blocks` go on following: those of blocks listed as they read.
fn following(on: &Definition, blocks: &[Block]) -> BTreeMap<BlockId, TextRun> {
    let listed = by_id(blocks);
    let words = |block: &Block| block.fields.get(Field::Text).cloned();
    let follows = |id: &BlockId| {
        let now = listed.get(id).and_then(|block| words(block));
        now.is_some() && now == on.block(id).and_then(words)
    };
    let runs = on.runs.iter().filter(|(id, _)| follows(id));
    runs.map(|(id, run)| (id.clone(), *run)).collect()
}

/// How many of the last of `then` stand among `now` in this order already, so that they may stay
/// where they are when every block before them is put first.
fn resting(now: &[BlockId], then: &[BlockId], stands: impl Fn(&BlockId) -> bool) -> usize {
    let mut before = now.len();
    let stays = |id: &&BlockId| {
        let place = now[..before].iter().rposition(|sibling| sibling == *id);
        before = place.unwrap_or(0);
        place.is_some() && stands(id)
    };
    then.iter().rev().take_while(stays).count()
}

/// Puts `block` into `zone`, just after `after` there (`None`: first).
fn put(
    outline: &mut Outline,
    blocks: &BTreeMap<BlockId, Block>,
    block: &BlockId,
    zone: &BlockId,
    after: Option<&BlockId>,
) -> Result<(), DefinitionError> {
    let is_zone = zone.is_whole() || blocks.get(zone).is_some_and(|zone| zone.kind.is_none());
    let stands = |after: &BlockId| after != block && outline.inside(zone).contains(after);
    let fits = is_zone && after.is_none_or(stands);
    if fits
        && outline.place(
            block,
            zone,
            after.map(std::slice::from_ref).unwrap_or_default(),
        )
    {
        Ok(())
    } else {
        Err(DefinitionError::NoPlace(block.clone()))
    }
}

/// The block an edit says something of. The definition itself is always there.
fn said_of<'b>(
    blocks: &'b mut BTreeMap<BlockId, Block>,
    id: &BlockId,
) -> Result<&'b mut Block, DefinitionError> {
    if id.is_whole() {
        return Ok(blocks.entry(BlockId::WHOLE).or_insert_with(Block::whole));
    }
    blocks
        .get_mut(id)
        .ok_or_else(|| DefinitionError::NoSuchBlock(id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::memory::{Filter, Found, NewRecord, Query, RecordId, Seen, Writer, WriterClass};
    use core_rows::scope::Moment;
    use core_rows::store::Row;
    use std::cell::OnceCell;

    #[derive(Default)]
    struct LayoutCall(OnceCell<Vec<LayoutChange>>);

    impl MemoryCalls for LayoutCall {
        fn edit_layout(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: DocumentId,
            _: &Version,
            changes: Vec<LayoutChange>,
            _: Source,
            _: &[RowKey],
        ) -> Result<(Version, Batch), Refusal> {
            self.0.set(changes).expect("edit_layout called twice");
            Ok((Version::of([OpId::of(&[b"head"])]), Batch::new()))
        }

        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!()
        }
        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!()
        }
        fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
            unreachable!()
        }
        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            unreachable!()
        }
        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            unreachable!()
        }
    }

    impl View for LayoutCall {
        fn get(&self, _: &RowKey) -> Option<Row> {
            unreachable!()
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            unreachable!()
        }
        fn seq(&self) -> u64 {
            unreachable!()
        }
    }

    #[test]
    fn edit_inserts_nodes_and_sets_their_fields_in_one_layout_call() {
        let (kind, definition) = crate::shipped_texts(Name::new("test.definition"), &[]);
        let on = Definition::empty(&kind.name, Cut::of_parts(&kind.name, &[]));
        let call = LayoutCall::default();
        let writer = DefinitionWriter {
            memory: &call,
            view: &call,
            kind: &kind,
            blocks: &definition.blocks,
            cx: &WriteContext {
                writer: Writer {
                    id: Default::default(),
                    class: WriterClass::Human,
                },
                at: Moment(0),
            },
            source: Source::UserStated,
            written_from: &[],
        };
        let folded = FieldValue::Folded(true);
        let text = FieldValue::Text("a note".into());
        let edits = [
            Edit::Set {
                block: BlockId::WHOLE,
                value: folded.clone(),
            },
            Edit::Put {
                block: Block::new("note", BlockKind::Text).with(text.clone()),
                after: None,
            },
        ];
        writer.edit(&on, &edits).unwrap();

        let changes = call.0.into_inner().expect("edit_layout not called");
        for (idx, value) in [folded, text].into_iter().enumerate() {
            assert!(matches!(changes[idx], LayoutChange::Insert { .. }));
            assert!(changes[idx + 1..].contains(&LayoutChange::Set {
                map: ContainerId::made_by(change_of_this_call(idx)),
                name: value.field().name().into(),
                value: Some(cell(&Held::Value(value)).unwrap()),
            }));
        }
    }
}
