//! Local Events consent and polling wire forms. Wire values are postcard; schemas and filters are JSON text.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

pub const LIST: Name = Name::new("tools.events.list");
pub const READ: Name = Name::new("tools.events.read");
pub const BIND: Name = Name::new("tools.events.bind");
pub const DUE: Name = Name::new("tools.events.due");
pub const EVERY_MS: Name = Name::new("tools.events.every_ms");
pub const TYPE: Name = Name::new("tools.events.type");
pub const CATALOG: Name = Name::new("tools.events.catalog");
pub const CHECKPOINT: Name = Name::new("tools.events.checkpoint");
pub const SEEN: Name = Name::new("tools.events.seen");
pub const OCCURRENCE: Name = Name::new("tools.events.occurrence");
pub const DIAGNOSTIC: Name = Name::new("tools.events.diagnostic");
pub(crate) const TALK_TURN_POST: Name = Name::new("talk.turn.post");
pub(crate) const STATUS: Name = Name::new("tools.form.event_status");
pub(crate) const BIND_ARGS: Name = Name::new("tools.form.event_bind");
pub(crate) const SUBJECT: Purpose = Purpose::new("tools.events.subject");
pub(crate) const TYPE_HASH: Purpose = Purpose::new("tools.events.type_hash");
pub(crate) const TYPE_NAME: Purpose = Purpose::new("tools.events.type_name");
pub(crate) const FILTER_HASH: Purpose = Purpose::new("tools.events.filter_hash");
pub(crate) const CURSOR_SCOPE: Purpose = Purpose::new("tools.events.cursor_scope");
pub(crate) const OCCURRENCE_ID: Purpose = Purpose::new("tools.events.occurrence_id");
pub(crate) const CONTENT_DIGEST: Purpose = Purpose::new("tools.events.content_digest");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventsRead {
    pub server: Id,
    pub waiting_slate: Option<Id>,
    pub types: Vec<EventStatus>,
    pub last_gap_or_hold: Option<String>,
    #[serde(default)]
    pub occurrences: Vec<EventOccurrence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventOccurrence {
    /// Scoped local occurrence id (deterministic per server, event type, and server eventId).
    pub id: Id,
    /// Bound event type name.
    pub name: String,
    /// Validated RFC 3339 occurrence timestamp.
    pub timestamp: String,
    /// Screened canonical JSON payload (`None` when quarantined by `screening::foreign_findings`).
    pub data_json: Option<String>,
    /// Fixed screen rule names when quarantined; empty when clean.
    pub findings: Vec<String>,
    /// True when the page delivering this occurrence reported `truncated: true`.
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventStatus {
    pub name: String,
    pub hash: Id,
    pub eligible: bool,
    pub rules: Vec<String>,
    pub binding: Option<ActiveBinding>,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveBinding {
    pub slate: Id,
    pub filter_json: String,
    pub room: Id,
    pub lead: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub server: Id,
    pub name: String,
    pub hash: Id,
    pub slate: Id,
    pub place: Place,
    /// None withdraws this route.
    pub route: Option<RouteSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSelection {
    pub filter_json: String,
    pub room: Id,
    pub lead: Id,
}

/// The exact draft returned for this generation's eligible types, never a tool slate.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Proposal {
    pub slate: Id,
    pub description_hash: Id,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct EventCatalog {
    pub subject: Id,
    pub proposal: Option<Proposal>,
    pub last_gap_or_hold: Option<String>,
}

/// Only a bound type carries a destination. No cursor or poll time confers permission.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Permission {
    Unavailable,
    Proposed,
    Bound(ActiveBinding),
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct EventRow {
    pub name: String,
    pub hash: Id,
    pub delivery: Vec<String>,
    /// Canonical on success. Outside the profile, retain the JSON (only a digest for secrets).
    pub input_schema: String,
    pub payload_schema: String,
    pub rules: Vec<String>,
    pub name_flagged: bool,
    pub permission: Permission,
    pub stale: bool,
}

/// Companion checkpoint per (server, event type): cursor, anchor, and retained server floor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CheckpointRow {
    pub name: String,
    pub cursor_scope: Option<Id>,
    pub cursor: Option<String>,
    pub anchor_ms: u64,
    pub server_floor_until_ms: Option<u64>,
    pub last_turn_head: Option<Id>,
    pub next_seq: u64,
}

/// Companion seen key per (server, scoped occurrence id): immutable digest, never erased on pause/withdraw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SeenRow {
    pub id: Id,
    pub name: String,
    pub digest: Id,
}

/// Companion screened occurrence per (server, scoped occurrence id).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OccurrenceRow {
    pub id: Id,
    pub name: String,
    pub lead: Id,
    pub room: Id,
    pub recorded_at_ms: u64,
    pub seq: u64,
    pub timestamp: String,
    pub data_json: Option<String>,
    pub findings: Vec<String>,
    pub truncated: bool,
}

/// Companion safe gap/hold/quarantine diagnostic per (server, event type): fixed words only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DiagnosticRow {
    pub name: String,
    pub message: String,
    pub recorded_at_ms: u64,
}
