//! The task table at one exact place: its cut `T` and the evidence carried in from a source. A carried entry is a
//! label of the source's history, never a claim made by the people it names: only the native rows take part in the
//! task and Ask folds, and no entry is a receipt, an Accepted, a grant, an answer, a result or a holder.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// `T`, a cut of the task table at one exact place of the bound vault, compared only under the same authorized view.
/// `stamp` is opaque: a digest of the place and every standing row of the table by key, with its version
/// and the act that wrote it. `revision` counts those rows and the tasks' entity edits; `through` is the highest
/// carried source ordinal. Neither is a clock, and neither stands in for the stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCut {
    pub stamp: Id,
    pub revision: u64,
    pub through: u64,
}

/// One event of a source row as `tasks.steer` `Carry` sends it: its ordinal in the source, the source's
/// own time and actor (labels: not a moment of this vault, not a person proved here), what happened, and the detail
/// verbatim. The source's other data (positions, scheduling hints, names, holders, sessions, commits, question
/// authors and defaults, pause and resume) travels in `detail` as canonical JSON text, so no number is rounded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub seq: u64,
    pub at: u64,
    pub action: String,
    pub by: Id,
    pub detail: String,
}

/// One carried entry as `tasks.tries` gives it: the event, with the source it was carried from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub source: Id,
    pub seq: u64,
    pub at: u64,
    pub action: String,
    pub by: Id,
    pub detail: String,
}

/// A row of `tasks.entry`, keyed `<task>/<seq>` in the task's erase tree. The act that wrote it is its stamp's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryRow {
    pub task: Id,
    pub source: Id,
    /// The first ordinal in this source, so a deleted prefix is detectable.
    pub first_seq: u64,
    pub event: Event,
}

impl EntryRow {
    /// The entry as `tasks.tries` gives it.
    pub fn entry(self) -> Entry {
        let Event {
            seq,
            at,
            action,
            by,
            detail,
        } = self.event;
        Entry {
            source: self.source,
            seq,
            at,
            action,
            by,
            detail,
        }
    }
}

/// A place in the order of a task's entries (source ordinal, then the act that wrote the entry). A page goes on
/// strictly after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryCursor {
    pub seq: u64,
    pub act: Id,
}

/// An opt-in page of a task's entries: at most `count` of them, after `after` (from the first when `None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryPage {
    pub after: Option<EntryCursor>,
    pub count: u32,
}
