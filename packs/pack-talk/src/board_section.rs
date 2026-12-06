//! The context board's port `board.section`, which this pack fills with the reader's room: its recent turns as
//! references. The forms are the board's, spelt again from its published names in its field order (a pack's crate
//! names no other pack's crate); a test compares the bytes with the board's own forms.
// NAMES[context-board]: every form below is the board's.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The board's port and its one operation.
pub const PORT: Name = Name::new("board.section");
pub const FILL: Name = Name::new("board.section.fill");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    pub part: Part,
    pub message: Option<String>,
    pub budget_tokens: u32,
    pub rows_max: u32,
    pub after: Option<RowKey>,
    pub layout: SectionLayoutState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayoutState {
    pub folded: bool,
    pub keep: Vec<RowKey>,
    pub who: Option<WhoFilter>,
    pub status: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionAnswer {
    pub rows: Vec<TypedRow>,
    pub total: u64,
    pub counts: Vec<Count>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: u64,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    pub key: RowKey,
    pub cells: Vec<Cell>,
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub label: String,
    pub value: CellValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    Row(RowKey),
    Person(Id),
    Word(Name),
}
