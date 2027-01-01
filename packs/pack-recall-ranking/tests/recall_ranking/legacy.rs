//! An older caller knows only seven reasons, and eleven fields per reply and served row.

use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_recall_ranking::{Cut, Empty, Mark, ModelStage, Part, Read, ReadMade};
use serde::Deserialize;

#[derive(Deserialize)]
#[allow(dead_code)]
pub(crate) enum LegacyWhy {
    SkippedByProfile,
    Deadline { deadline_ms: u64 },
    ReadNotMade { read: Read, need: String },
    StageNotStarted { stage: ModelStage, why: String },
    NoEvidence,
    ReadCeiling { read: Read, at_most: u32 },
    RowsCeiling { at_most: u32 },
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub(crate) struct LegacyServed {
    pub(crate) key: RowKey,
    version: Id,
    kind: Name,
    place: Place,
    sources: Vec<RowKey>,
    sources_not_shown: u32,
    score: f32,
    parts: Vec<Part>,
    pub(crate) text: String,
    occurred: Option<Moment>,
    learned: Moment,
}

// Replies before passages, plans, vectors and document versions had this exact prefix.
pub(crate) type LegacyReply = (
    Mark,
    Vec<LegacyWhy>,
    String,
    Vec<LegacyServed>,
    Vec<Cut>,
    u32,
    Option<Empty>,
    Vec<ReadMade>,
    Option<Id>,
    Option<String>,
    Option<Vec<u8>>,
);
