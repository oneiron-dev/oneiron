//! Definitions: what a board, a start or a role of a pack is made of, as an authored tree of
//! blocks.
//!
//! A pack says in its declaration which of its kinds hold definitions and which block kinds it
//! reads in them ([`DefinitionDecl`], `Declaration::definitions`). A definition has no store of its
//! own: it is the text entity of that kind, laid out as a tree (`layout::DocumentLayout::Tree`). A
//! block is a node of that tree, found by the id its author gave it ([`BlockId`]), and each of its
//! fields ([`Field`]) is a cell of its own, so a change of one field writes that field and nothing
//! else.
//!
//! - Here: what a declaration says of its definitions, and the values a block is made of.
//! - [`document`]: a definition read at an exact cut of its document, edited by block id, forked,
//!   and two compared.
//! - [`resolve`](mod@resolve): what a call, a template, an agent and a preset say together, as one
//!   ordered plan for a reader.
//! - [`patch`]: a change of a view that is kept apart from it, by a definition of an agent or by the
//!   call that starts one.
//!
//! Nothing here runs a query or a program, keeps a row or judges who may write: the reader that is
//! handed a plan executes its sources, Memory's moves make every write, and the Gate judges them.

pub mod document;
pub mod patch;
pub mod resolve;

pub use document::{
    Change, Changed, Comparison, Cut, Definition, DefinitionError, DefinitionReader,
    DefinitionSave, DefinitionWriter, Edit, Frontiers, Kept, ONE_TEXT, Spot, Twin, compare, edited,
    is_one_text, one_text_cells,
};
pub use patch::{
    ContextPatch, ForkedContext, KeptPatches, digest_of, patches_as_blocks, patches_in,
};
pub use resolve::{
    Allotment, BlockSource, Bound, BoundCut, Bounded, DefinitionDigest, Layer, Layers, LeftOut,
    Made, Origin, Overlay, Placed, PlannedBlock, PlannedValue, PlannedZone, Reason, ReferenceRead,
    RenderedDigest, Room, SaidAt, Sparse, ViewPlan, WhyLeftOut, overlaid, resolve, resolve_over,
};

use core_base::register::Name;
use core_decls::schedule::ArgSource;
use core_decls::setting::Value;
use core_rows::document::{DocumentId, TextCursor};
use core_rows::layout::DocumentLayout;
use core_rows::memory::{RecordId, TABLE_ENTITY};
use core_rows::store::{DocumentForm, KindDecl, Shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;

// ---------------------------------------------------------------------------------------------
// What a declaration says
// ---------------------------------------------------------------------------------------------

/// The kinds of block a definition is made of: a closed set, each written as its lower-case word.
/// They stand here in the order of those words, so the derived order is the canonical one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    /// A program: the record that keeps it, or Code Mode source written in the block.
    Program,
    /// A read, by its name, with the arguments it is called with.
    Query,
    /// Another definition, expanded where the block stands.
    Reference,
    /// Authored words.
    Text,
}

/// One kind of definition a pack understands (`Declaration::definitions`): the kind it is kept as
/// and the block kinds the pack reads in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionDecl {
    /// The kind the definitions are kept as: one of this declaration's own, a text entity laid out
    /// as a tree.
    pub kind: Name,
    /// The block kinds the pack reads there: a set, written in any order.
    pub blocks: Vec<BlockKind>,
    /// The definitions the pack ships to start from, each by the path of a file it declares.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<String>,
    /// The policy the pack's author wrote for these definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub policy: Vec<PolicyDecl>,
}

impl DefinitionDecl {
    /// A definition kept as `kind` and made of `blocks`, with no preset and no policy.
    pub fn new(kind: Name, blocks: &[BlockKind]) -> DefinitionDecl {
        DefinitionDecl {
            kind,
            blocks: blocks.to_vec(),
            presets: Vec::new(),
            policy: Vec::new(),
        }
    }

    /// This definition with the declared file `file` as a text only an Owner may change, named `name`.
    pub fn for_owners(mut self, name: Name, file: &str) -> DefinitionDecl {
        self.policy.push(PolicyDecl {
            name,
            file: file.to_string(),
            owner_only: true,
        });
        self
    }

    /// Puts its sets in their one order (`Declaration::canonical`).
    pub(crate) fn sort(&mut self) {
        self.blocks.sort();
        self.presets.sort();
        self.policy.sort_by(|a, b| a.name.cmp(&b.name));
    }
}

/// The pack whose verbs write the branches of a text another pack ships.
const KEEPS_BRANCHES: Name = Name::new("documents");

/// How a pack declares the texts it ships for a vault to fork: the kind their branches are kept as (a text entity of
/// the pack's own, laid out as a tree, that `documents` writes) and the definition kept there: one text block, with the
/// files at `paths` to start from. Each path is a file the declaration pins. A list that is the Owners' alone is named
/// in the definition's policy instead ([`DefinitionDecl::for_owners`]).
pub fn shipped_texts(kind: Name, paths: &[&str]) -> (KindDecl, DefinitionDecl) {
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut kept = KindDecl::new(kind.clone(), TABLE_ENTITY, text);
    kept = kept.laid_out_as(DocumentLayout::Tree);
    kept.writer_admission = vec![KEEPS_BRANCHES];
    let mut definition = DefinitionDecl::new(kind, &[BlockKind::Text]);
    definition.presets = paths.iter().map(|path| path.to_string()).collect();
    (kept, definition)
}

/// A piece of policy a pack's author wrote for a kind of definition, as a file of the pack: what
/// may stand in one, or a list its blocks are screened against.
/// It can NOT: grant a power, refuse an act, or show its file to anyone: the body that applies the
/// policy reads the file and answers for what it does with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDecl {
    /// Its name, under the pack's own.
    pub name: Name,
    /// The path of the declared file that holds it.
    pub file: String,
    /// It is the Owner's alone to see and to change (a screening list). The declaration only says
    /// so; the body holds to it (`ActContext::actor_is_owner`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
}

// ---------------------------------------------------------------------------------------------
// A block
// ---------------------------------------------------------------------------------------------

/// A block's id as its author wrote it: one block's within a definition, and the same through every
/// edit and move. An edit, a layer and a comparison name a block by it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlockId(pub String);

impl BlockId {
    /// The definition itself, the outermost zone. The root of a tree holds no cells, so what is
    /// said of a whole definition (its total above all) is said of the block of this empty id.
    pub const WHOLE: BlockId = BlockId(String::new());

    pub fn is_whole(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for BlockId {
    fn from(id: &str) -> BlockId {
        BlockId(id.to_string())
    }
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_whole() {
            "(the whole definition)"
        } else {
            &self.0
        })
    }
}

/// One block of a definition: a zone, which holds other blocks, or something a reader shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub id: BlockId,
    /// `None`: a zone.
    pub kind: Option<BlockKind>,
    /// The zone it stands in; [`BlockId::WHOLE`]: at the top.
    pub zone: BlockId,
    /// What is said of it. A field not said here is not there: the layers below may say it.
    pub fields: Fields,
}

impl Block {
    /// A block of `kind` at the top, with nothing said of it.
    pub fn new(id: &str, kind: BlockKind) -> Block {
        Block {
            kind: Some(kind),
            ..Block::new_zone(id)
        }
    }

    /// A zone at the top.
    pub fn new_zone(id: &str) -> Block {
        Block {
            id: BlockId::from(id),
            kind: None,
            zone: BlockId::WHOLE,
            fields: Fields::default(),
        }
    }

    /// The definition itself, to say something of all of it.
    pub fn whole() -> Block {
        Block::new_zone("")
    }

    /// The same block inside `zone`.
    pub fn within(self, zone: &str) -> Block {
        Block {
            zone: BlockId::from(zone),
            ..self
        }
    }

    /// The same block with `value` said of it.
    pub fn with(mut self, value: FieldValue) -> Block {
        self.fields.set(value);
        self
    }
}

/// A field of a block. They stand here in the order of their names, the order a comparison lists
/// them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    Args,
    Filter,
    Folded,
    Placement,
    Program,
    Read,
    Reference,
    Rows,
    Size,
    Sort,
    Text,
    Total,
    Value,
    When,
}

impl Field {
    pub const ALL: [Field; 14] = [
        Field::Args,
        Field::Filter,
        Field::Folded,
        Field::Placement,
        Field::Program,
        Field::Read,
        Field::Reference,
        Field::Rows,
        Field::Size,
        Field::Sort,
        Field::Text,
        Field::Total,
        Field::Value,
        Field::When,
    ];

    /// Its name: the cell of the block's node that holds it.
    pub fn name(self) -> &'static str {
        match self {
            Field::Args => "args",
            Field::Filter => "filter",
            Field::Folded => "folded",
            Field::Placement => "placement",
            Field::Program => "program",
            Field::Read => "read",
            Field::Reference => "reference",
            Field::Rows => "rows",
            Field::Size => "size",
            Field::Sort => "sort",
            Field::Text => "text",
            Field::Total => "total",
            Field::Value => "value",
            Field::When => "when",
        }
    }

    /// True where a block of `kind` (`None`: a zone) has this field. How a block is shown is said
    /// of any block; a total, of what holds others; a value, of a zone; the rest, of the one kind it
    /// is the source of.
    pub fn is_of(self, kind: Option<BlockKind>) -> bool {
        match self {
            Field::Value => kind.is_none(),
            Field::Folded | Field::Placement | Field::Size | Field::When => true,
            Field::Total => matches!(kind, None | Some(BlockKind::Reference)),
            Field::Program => kind == Some(BlockKind::Program),
            Field::Reference => kind == Some(BlockKind::Reference),
            Field::Text => kind == Some(BlockKind::Text),
            Field::Args | Field::Filter | Field::Read | Field::Rows | Field::Sort => {
                kind == Some(BlockKind::Query)
            }
        }
    }
}

/// What is said of a field. The case says which field it is of ([`FieldValue::field`]), so no value
/// stands under another field's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldValue {
    /// The query's arguments ([`Query::args`]).
    Args(Vec<ArgSource>),
    /// The query's filter: every test holds. An empty one lets every row through.
    Filter(Vec<CellTest>),
    /// The block is shown as one line.
    Folded(bool),
    Placement(Placement),
    Program(Program),
    /// The name of the read a query makes.
    Read(Name),
    Reference(Reference),
    /// The most rows of a query's answer. Zero is an amount: none.
    Rows(u64),
    /// The room of the block; said of a zone, of each block in it that says no size of its own.
    Size(Size),
    /// The order of a query's rows, by the first key, then the next.
    Sort(Vec<SortKey>),
    /// The words of a text block. Empty words are words.
    Text(String),
    /// The room of everything in a zone, a reference or the definition together.
    Total(Size),
    /// What a zone holds beside blocks: a typed value its pack reads there by the zone's id (a count, a
    /// table of shares). The layer that says it says it whole.
    Value(Value),
    When(When),
}

impl FieldValue {
    pub fn field(&self) -> Field {
        match self {
            FieldValue::Args(_) => Field::Args,
            FieldValue::Filter(_) => Field::Filter,
            FieldValue::Folded(_) => Field::Folded,
            FieldValue::Placement(_) => Field::Placement,
            FieldValue::Program(_) => Field::Program,
            FieldValue::Read(_) => Field::Read,
            FieldValue::Reference(_) => Field::Reference,
            FieldValue::Rows(_) => Field::Rows,
            FieldValue::Size(_) => Field::Size,
            FieldValue::Sort(_) => Field::Sort,
            FieldValue::Text(_) => Field::Text,
            FieldValue::Total(_) => Field::Total,
            FieldValue::Value(_) => Field::Value,
            FieldValue::When(_) => Field::When,
        }
    }
}

/// The fields said of a block, each once. They are written as the list of their values, in the
/// order of the fields, so a value that is read back stands under its own field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<FieldValue>", into = "Vec<FieldValue>")]
pub struct Fields(BTreeMap<Field, FieldValue>);

impl Fields {
    pub fn get(&self, field: Field) -> Option<&FieldValue> {
        self.0.get(&field)
    }
    pub fn set(&mut self, value: FieldValue) {
        self.0.insert(value.field(), value);
    }
    pub fn clear(&mut self, field: Field) {
        self.0.remove(&field);
    }
    /// The values said, in the order of their fields.
    pub fn values(&self) -> impl Iterator<Item = &FieldValue> {
        self.0.values()
    }
}

impl From<Vec<FieldValue>> for Fields {
    fn from(values: Vec<FieldValue>) -> Fields {
        Fields(
            values
                .into_iter()
                .map(|value| (value.field(), value))
                .collect(),
        )
    }
}

impl From<Fields> for Vec<FieldValue> {
    fn from(fields: Fields) -> Vec<FieldValue> {
        fields.0.into_values().collect()
    }
}

// ---------------------------------------------------------------------------------------------
// The values of the fields
// ---------------------------------------------------------------------------------------------

/// Where in what a model reads a block stands: in the part that stays as it is from turn to turn,
/// or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Placement {
    Prefix,
    Tail,
}

/// How much room something may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    /// So many tokens. Zero is a size: no room.
    Tokens(u64),
    /// `num / den` of the window of the model that reads, whichever model that is.
    Window { num: u64, den: NonZeroU64 },
    /// So many percent of the board's allotment: the share a board's layout gave a section before
    /// definitions. It stays what it is and is never read as a share of the window.
    BoardPercent(u8),
}

impl Size {
    /// The size in tokens, for a model with this `window` and a board with this allotment. `None`:
    /// it is a share of one of the two that is not known. The product is taken wide and floored
    /// once.
    pub fn tokens(self, window: Option<u64>, board: Option<u64>) -> Option<u64> {
        let (whole, num, den) = match self {
            Size::Tokens(tokens) => return Some(tokens),
            Size::Window { num, den } => (window?, num, den.get()),
            Size::BoardPercent(percent) => (board?, u64::from(percent), 100),
        };
        let tokens = u128::from(whole) * u128::from(num) / u128::from(den);
        Some(u64::try_from(tokens).unwrap_or(u64::MAX))
    }
}

/// When a block is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// In every turn and part: what a block that says nothing is.
    Always,
    /// In the turns from `from` (the first is 1) to before `until` (`None`: no end), and in `part`
    /// alone (`None`: in either).
    Turn {
        from: u64,
        until: Option<u64>,
        part: Option<Part>,
    },
    /// Where this query answers a row. The reader asks it as it asks a query block's.
    Query(Query),
    /// Where this program answers true. The reader runs it as it runs a program block's.
    Program(Program),
}

impl When {
    /// What the turn and the part alone tell; `None` where the reader has a query or a program to
    /// ask.
    pub fn by_turn(&self, turn: u64, part: Part) -> Option<bool> {
        match self {
            When::Always => Some(true),
            When::Turn {
                from,
                until,
                part: only,
            } => Some(
                turn >= *from
                    && until.is_none_or(|until| turn < until)
                    && only.is_none_or(|only| only == part),
            ),
            When::Query(_) | When::Program(_) => None,
        }
    }
}

/// A part of what is built for a turn: the state, which reads no new message, or what is read for
/// the new message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

/// A read, as a query block or a [`When`] names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    /// The verb that reads.
    pub read: Name,
    /// A source for each field of the read's input, in the order of the fields, as the call of a
    /// declarative job gives them (`JobAction::Call`): bytes in the positional form, or something
    /// of the frame the reader calls from (the place, the subject, an agent, a Setting).
    pub args: Vec<ArgSource>,
    pub filter: Vec<CellTest>,
    /// `None`: as many as the read answers.
    pub rows: Option<u64>,
    pub sort: Vec<SortKey>,
}

/// A test of an answered row: its cell `cell` holds one of the words `is`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellTest {
    pub cell: String,
    pub is: Vec<String>,
}

/// One key of an order of rows: the cell compared, and which way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortKey {
    pub cell: String,
    pub descending: bool,
}

/// A program a reader runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Program {
    /// The program this record keeps.
    Record(RecordId),
    /// Code Mode source written in the block.
    Inline(String),
}

/// Another definition, and the version of it that is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// The kind it is kept as.
    pub kind: Name,
    pub line: DocumentId,
    pub basis: Basis,
}

/// Which version of a line a reference reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Basis {
    /// As it stands when it is read.
    Following,
    /// As it stood there, always.
    Pinned(Frontiers),
}

/// The handle of a run of a definition's own text document: the characters between two cursors. It
/// follows them through every later edit of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRun {
    pub from: TextCursor,
    pub to: TextCursor,
}
