//! The foreground clock and the kit receiver exchange these same records.
use core_base::Id;
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemKey {
    pub vault: Id,
    pub place: Place,
    pub room: Id,
    pub kind: String,
    pub item: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub key: ItemKey,
    pub asker: Id,
    pub source: [u8; 32],
    pub messages: Vec<Id>,
    pub lead: Id,
    pub carrier: Id,
    pub handler: Id,
    pub rule: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acceptance {
    pub binding: Binding,
    pub receipt: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub accepted: Acceptance,
    pub answer: Id,
    pub status: Status,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Lookup(ItemKey),
    Accept { binding: Binding, text: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Missing,
    Accepted(Acceptance),
    Finished(Outcome),
    Refused(Fault),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fault {
    Mismatch,
    Denied,
    Paused,
    NoReceiver,
    Unavailable,
    Unknown,
}

/// Fingerprint the full A1 source, independently of the Owner rule.
pub fn source_revision(
    item: Id,
    kind: &str,
    at: Moment,
    asker: Id,
    text: &str,
    messages: &[Id],
) -> [u8; 32] {
    let bytes = postcard::to_allocvec(&(item, kind, at, asker, text, messages))
        .expect("source fields are plain postcard data");
    core_base::fingerprint::file_hash(&bytes)
}
