//! The forms of the pack `slate` (grant-slate) that this pack sends and reads, spelled again from its published
//! names: a pack's crate names no other pack's crate. A test compares them with the real pack through the Gate.
// NAMES[grant-slate]: every name and form in this file is grant-slate's; change it only with its published names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

pub const DRAFT: Name = Name::new("slate.draft");
pub const DIFF: Name = Name::new("slate.diff");
pub const READ: Name = Name::new("slate.read");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorKind {
    ToolServer,
    ForeignAgent,
    Pack,
    OwnAgent,
}

/// One thing of a description: a tool, exactly as this pack's screen saw it (`shape` is the tool's hash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    pub name: String,
    pub data_class: crate::forms::DataClass,
    pub header_parameters: Vec<String>,
    pub read_only: bool,
    pub destroys: bool,
    pub spends: bool,
    pub sends_outward: bool,
    pub shape: Id,
    pub admitted_by_hand: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    pub actor: Id,
    pub kind: ActorKind,
    pub things: Vec<Thing>,
    pub elicitation: bool,
    pub powers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftArgs {
    pub description: Description,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffArgs {
    pub from: Id,
    pub description: Description,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlateState {
    Drafted,
    Accepted,
    Discarded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateAnswer {
    pub slate: Id,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub rows: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffAnswer {
    pub slate: Id,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub asked_again: u32,
    pub carried: u32,
    pub dropped: u32,
    pub powers_widened: bool,
}

/// The input of `slate.read`. Only the first variant is sent from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Slate { slate: Id },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    Thing(String),
    Elicitation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    AlwaysAllow,
    AskWhenUnsure,
    AlwaysAsk,
    NeverAllow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowAsk {
    New,
    AskedAgain,
    Carried,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordsState {
    Read,
    NotAtHand,
    Broken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateRow {
    pub subject: Subject,
    pub mode: Option<Mode>,
    pub shown: crate::forms::DataClass,
    pub reason: String,
    pub changed_by_owner: bool,
    pub admitted_shape: Option<Id>,
    pub ask: RowAsk,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateSeen {
    pub slate: Id,
    pub actor: Id,
    pub kind: ActorKind,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub rows: Vec<SlateRow>,
    pub powers: Vec<String>,
    pub revises: Option<Id>,
    pub dropped: Vec<Subject>,
    pub powers_widened: bool,
    pub words: WordsState,
}

/// The answer of `slate.read`. Only the first variant is read here: any other does not decode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Slates(Vec<SlateSeen>),
}
