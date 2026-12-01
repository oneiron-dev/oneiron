//! A role bound to an ordered list of offers: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/role_route.rs`, `role_route/on_device.rs`, `catalog.rs`,
//! `family.rs`, `ladder/model_list.rs` and `crates/oneiron/src/agent_def/models.rs`. Kept: the binding comes from
//! the Setting, then the season, then the agent's narrowed list, in that order; an agent's own list narrows only
//! when it is set; preferring local moves local offers to the front and hides none; a call kept on the device never
//! falls back to a cloud model silently. Replaced: the host config and the manifest reader.

use crate::forms::{Bind, CallKind, Locality, Model, Offer, PassedOver, Season};
use std::collections::BTreeMap;

/// What the binding is made from: the Settings in force for the act and the rows its view gives.
pub struct BindingFrom<'a> {
    /// `model.purposes`: purpose to role.
    pub purposes: &'a BTreeMap<String, String>,
    /// `model.roles`: role to offers; a role it does not name is bound by the season.
    pub roles: &'a BTreeMap<String, Vec<String>>,
    /// The season in force.
    pub season: Option<&'a Season>,
    /// `model.agent.models`: empty narrows nothing.
    pub callers_models: &'a [String],
    /// `model.prefer_local`.
    pub prefer_local: bool,
    pub offers: &'a BTreeMap<String, Offer>,
    pub models: &'a BTreeMap<String, Model>,
    /// The locality of each offer, derived from its provider and the `model.here` rows.
    pub localities: &'a BTreeMap<String, Locality>,
}

/// A role's binding: the offers that can be tried, in order, and those that cannot, each with why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub role: String,
    pub able: Vec<String>,
    pub unable: Vec<PassedOver>,
}

/// The role a bind names: a purpose names its role (old `purpose_key`, `ModelManifest::binding`).
pub fn role_of(bind: &Bind, purposes: &BTreeMap<String, String>) -> Option<String> {
    let _ = (bind, purposes);
    todo!("port of old models/role_route.rs: route_role; llm/routing.rs: purpose_key")
}

/// The binding of a bind for one kind of call (old `route_role_with_pack`, `model_pack_route`, `for_model_list`).
/// `None`: the bind names no role.
pub fn bind(what: &Bind, kind: CallKind, from: &BindingFrom<'_>) -> Option<Binding> {
    let _ = (what, kind, from);
    todo!("port of old models/role_route.rs: route_role_with_pack, model_pack_route; ladder/model_list.rs")
}

/// True when a list of models admits this model: an empty list admits every one (old `list_admits`,
/// `ensure_listed`; a listed family admits its revisions as old `family.rs` says).
pub fn list_admits(listed: &[String], model: &str) -> bool {
    let _ = (listed, model);
    todo!("port of old agent_def/models.rs: list_admits; models/family.rs: model_family")
}

/// The family of a model id: the part before the first `/` (old `catalog.rs`, `model_family`).
pub fn model_family(model: &str) -> Option<&str> {
    let _ = model;
    todo!("port of old models/catalog.rs: model_family, engine_model_id")
}

/// The rank of a locality, the nearest first (old `catalog.rs`, `locality_rank`).
pub fn locality_rank(locality: Locality) -> u8 {
    let _ = locality;
    todo!("port of old models/catalog.rs: locality_rank")
}

/// The model an agent compacts with: its own when set, else the season's `compaction` entry (old
/// `resolve_compaction_model`).
pub fn compaction_model<'a>(own: &'a str, season: Option<&'a Season>, offers: &'a BTreeMap<String, Offer>) -> Option<&'a str> {
    let _ = (own, season, offers);
    todo!("port of old agent_def/models.rs: resolve_compaction_model")
}
