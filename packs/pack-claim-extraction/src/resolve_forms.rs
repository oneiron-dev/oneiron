//! The forms of `entity-resolution`'s read `resolve.read` (the landed pack's `src/forms.rs` and its names page),
//! spelled again exactly: postcard, fields in the order written, variants numbered in the order written. A test
//! compares the bytes with the landed pack's.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionAt {
    pub turn: RowKey,
    pub message: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Binding {
    Known(EntityId),
    Candidates(Vec<EntityId>),
    Provisional(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rung {
    ExactKey,
    Hint,
    SoundsLike,
    Role,
    Vector,
    Context,
    Speaker,
    Settled,
    Minted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkState {
    Suggested,
    Settled,
    Unsure,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub mention: MentionAt,
    pub observation: RowKey,
    pub binding: Binding,
    pub rung: Rung,
    pub confidence: f32,
    pub state: LinkState,
    pub before: Option<Earlier>,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Earlier {
    pub binding: Binding,
    pub rung: Rung,
    pub confidence: f32,
    pub state: LinkState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Turns(Vec<RowKey>),
    Entity(EntityId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub links: Vec<Link>,
}
