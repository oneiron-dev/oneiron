//! Local Events consent. Wire values are postcard; schemas and filters are JSON text.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

pub const LIST: Name = Name::new("tools.events.list");
pub const READ: Name = Name::new("tools.events.read");
pub const BIND: Name = Name::new("tools.events.bind");
pub const TYPE: Name = Name::new("tools.events.type");
pub const CATALOG: Name = Name::new("tools.events.catalog");
pub(crate) const STATUS: Name = Name::new("tools.form.event_status");
pub(crate) const BIND_ARGS: Name = Name::new("tools.form.event_bind");
pub(crate) const SUBJECT: Purpose = Purpose::new("tools.events.subject");
pub(crate) const TYPE_HASH: Purpose = Purpose::new("tools.events.type_hash");
pub(crate) const TYPE_NAME: Purpose = Purpose::new("tools.events.type_name");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventsRead {
    pub server: Id,
    pub waiting_slate: Option<Id>,
    pub types: Vec<EventStatus>,
    pub last_gap_or_hold: Option<String>,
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
