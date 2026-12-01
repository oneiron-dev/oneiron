// PORTED FROM crates/oneiron-server/src/models/role_route.rs @ fc850abbb26
//! A role bound to an ordered list of offers: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/role_route.rs`, `role_route/on_device.rs`, `catalog.rs`,
//! `family.rs`, `ladder/model_list.rs` and `crates/oneiron/src/agent_def/models.rs`. Kept: the binding comes from
//! the Setting, then the season, then the agent's narrowed list, in that order; an agent's own list narrows only
//! when it is set; preferring local moves local offers to the front and hides none; a call kept on the device never
//! falls back to a cloud model silently. Replaced: the host config and the manifest reader.

use crate::forms::{Bind, CallKind, FailureClass, Locality, Model, Offer, PassedOver, Season, Unable, bounds};
use std::collections::{BTreeMap, BTreeSet};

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
    let role = match bind {
        Bind::Role(role) => role,
        Bind::Purpose(purpose) => purposes.get(purpose)?,
    };
    // A name over the bound or empty names no role.
    (!role.is_empty() && role.len() <= bounds::NAME_BYTES).then(|| role.clone())
}

/// The binding of a bind for one kind of call (old `route_role_with_pack`, `model_pack_route`, `for_model_list`).
/// `None`: the bind names no role, or neither the Setting nor the season lists offers for it.
pub fn bind(what: &Bind, kind: CallKind, from: &BindingFrom<'_>) -> Option<Binding> {
    let role = role_of(what, from.purposes)?;
    // The Setting first, then the season: a manifest's binding before the model pack's (old `route_role_with_pack`).
    // A role neither lists is bound to nothing: no binding, as an unbound role was no seat (old `NoSeat`).
    let listed = from.roles.get(&role).or_else(|| from.season.and_then(|season| season.roles.get(&role)))?;
    let mut binding = Binding { role, able: Vec::new(), unable: Vec::new() };
    let mut seen = BTreeSet::new();
    for offer in listed.iter().take(bounds::LIST_ENTRIES) {
        if !seen.insert(offer.as_str()) {
            continue;
        }
        match unable_by_rows(offer, kind, from) {
            Some(why) => binding.unable.push(PassedOver { offer: offer.clone(), why }),
            None => binding.able.push(offer.clone()),
        }
    }
    if from.prefer_local {
        // A stable sort: local offers to the front, each in its own order, none hidden.
        binding.able.sort_by_key(|offer| from.localities.get(offer).map_or(u8::MAX, |locality| locality_rank(*locality)));
    }
    Some(binding)
}

/// Why the rows say an offer cannot serve this kind of call for this caller; `None` when they do not.
fn unable_by_rows(offer: &str, kind: CallKind, from: &BindingFrom<'_>) -> Option<Unable> {
    let Some(row) = from.offers.get(offer) else { return Some(Unable::NotInCatalogue) };
    let Some(model) = from.models.get(&row.model) else { return Some(Unable::NotInCatalogue) };
    if !row.kinds.contains(&kind) || !model.kinds.contains(&kind) {
        return Some(Unable::KindNotServed);
    }
    // Every allowed offer stays in order at its own place; an empty list narrows nothing (old `for_model_list`).
    (!list_admits(from.callers_models, &row.model)).then_some(Unable::OutsideCallersModels)
}

/// A binding for a call that must not leave this device (old `role_route/on_device.rs`): every offer that is not
/// on the device is passed over as a refused route, never tried and never dropped silently. The spine calls it when
/// the call is kept on the device; the binding's fields do not say so (see the hand-in).
pub fn kept_on_device(mut binding: Binding, localities: &BTreeMap<String, Locality>) -> Binding {
    let (here, away): (Vec<String>, Vec<String>) = std::mem::take(&mut binding.able).into_iter().partition(|offer| localities.get(offer) == Some(&Locality::OnDevice));
    binding.able = here;
    binding.unable.extend(away.into_iter().map(|offer| PassedOver { offer, why: Unable::Failed(FailureClass::RouteRefused) }));
    binding
}

/// True when a list of models admits this model: an empty list admits every one (old `list_admits`,
/// `ensure_listed`; a listed family admits its revisions as old `family.rs` says).
pub fn list_admits(listed: &[String], model: &str) -> bool {
    listed.is_empty() || listed.iter().any(|entry| entry == model || (!entry.contains('@') && model.strip_prefix(entry.as_str()).is_some_and(|rest| rest.starts_with('@'))))
}

/// The family of a model id: the part before the first `/` (old `catalog.rs`, `model_family`).
pub fn model_family(model: &str) -> Option<&str> {
    // A family nothing names is unknown, never guessed (old `family.rs`): an id with no `/` has none.
    model.split_once('/').map(|(family, _)| family).filter(|family| !family.is_empty())
}

/// The rank of a locality, the nearest first (old `catalog.rs`, `locality_rank`).
pub fn locality_rank(locality: Locality) -> u8 {
    match locality {
        Locality::OnDevice => 0,
        Locality::OwnServer => 1,
        Locality::ThirdParty => 2,
    }
}

/// The model an agent compacts with: its own when set, else the season's `compaction` entry (old
/// `resolve_compaction_model`).
pub fn compaction_model<'a>(own: &'a str, season: Option<&'a Season>, offers: &'a BTreeMap<String, Offer>) -> Option<&'a str> {
    if !own.is_empty() {
        return Some(own);
    }
    // The season's first compaction offer that is in the catalogue; it need not be on the agent's list (FIX 20042).
    let listed = season?.roles.get("compaction")?;
    listed.iter().find_map(|offer| offers.get(offer)).map(|offer| offer.model.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Prices;

    fn offer(name: &str, model: &str) -> Offer {
        Offer { name: name.into(), model: model.into(), provider: "p".into(), wire_model: name.into(), kinds: vec![CallKind::Generate], paid: crate::forms::PaidBy::Free }
    }

    fn model(id: &str) -> Model {
        Model { id: id.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 1, max_output_tokens: 1, prices: Prices::default(), descriptions: Default::default(), scores: Vec::new(), retires_at: None }
    }

    struct Rows {
        purposes: BTreeMap<String, String>,
        roles: BTreeMap<String, Vec<String>>,
        season: Season,
        offers: BTreeMap<String, Offer>,
        models: BTreeMap<String, Model>,
        localities: BTreeMap<String, Locality>,
    }

    fn rows() -> Rows {
        let offers = [offer("cloud", "a/big"), offer("own", "b/mid"), offer("here", "c/small")];
        Rows {
            purposes: BTreeMap::from([("extraction".to_string(), "chat".to_string())]),
            roles: BTreeMap::new(),
            season: Season { name: "s".into(), roles: BTreeMap::from([("chat".to_string(), vec!["cloud".into(), "own".into(), "here".into(), "gone".into(), "cloud".into()])]), replaced: None },
            models: offers.iter().map(|o| (o.model.clone(), model(&o.model))).collect(),
            localities: BTreeMap::from([("cloud".into(), Locality::ThirdParty), ("own".into(), Locality::OwnServer), ("here".into(), Locality::OnDevice)]),
            offers: offers.into_iter().map(|o| (o.name.clone(), o)).collect(),
        }
    }

    fn from<'a>(rows: &'a Rows, callers: &'a [String], prefer_local: bool) -> BindingFrom<'a> {
        BindingFrom { purposes: &rows.purposes, roles: &rows.roles, season: Some(&rows.season), callers_models: callers, prefer_local, offers: &rows.offers, models: &rows.models, localities: &rows.localities }
    }

    #[test]
    fn the_season_binds_a_role_no_setting_binds_in_its_order_and_a_purpose_names_its_role_fix_5366() {
        let rows = rows();
        let binding = bind(&Bind::Purpose("extraction".into()), CallKind::Generate, &from(&rows, &[], false)).unwrap();
        assert_eq!(binding.role, "chat");
        assert_eq!(binding.able, ["cloud", "own", "here"], "an offer listed twice is tried once");
        assert_eq!(binding.unable, [PassedOver { offer: "gone".into(), why: Unable::NotInCatalogue }]);
        assert!(bind(&Bind::Purpose("nothing".into()), CallKind::Generate, &from(&rows, &[], false)).is_none());
        assert!(bind(&Bind::Role("unlisted".into()), CallKind::Generate, &from(&rows, &[], false)).is_none(), "a role neither lists binds nothing");
    }

    #[test]
    fn the_setting_wins_over_the_season_fix_5367() {
        let mut rows = rows();
        rows.roles.insert("chat".into(), vec!["here".into()]);
        assert_eq!(bind(&Bind::Role("chat".into()), CallKind::Generate, &from(&rows, &[], false)).unwrap().able, ["here"]);
    }

    #[test]
    fn a_kind_not_served_is_passed_over() {
        let rows = rows();
        let binding = bind(&Bind::Role("chat".into()), CallKind::Embed, &from(&rows, &[], false)).unwrap();
        assert!(binding.able.is_empty());
        assert!(binding.unable.iter().filter(|p| p.offer != "gone").all(|p| p.why == Unable::KindNotServed));
    }

    #[test]
    fn the_callers_list_narrows_only_when_set_and_keeps_the_order_fix_4472_fix_6030() {
        // FIX 4472: an agent's list holds the run to a listed model; an empty list narrows nothing.
        let rows = rows();
        let listed = ["c/small".to_string(), "a/big".to_string()];
        let binding = bind(&Bind::Role("chat".into()), CallKind::Generate, &from(&rows, &listed, false)).unwrap();
        assert_eq!(binding.able, ["cloud", "here"]);
        assert!(binding.unable.contains(&PassedOver { offer: "own".into(), why: Unable::OutsideCallersModels }));
    }

    #[test]
    fn a_list_that_admits_no_offer_binds_none_and_never_an_unlisted_one_fix_4539_fix_4544() {
        // FIX 4539, FIX 4544 (the ruling of FIX 6030): a list that admits no eligible model refuses; the run is never
        // born on an unlisted model.
        let rows = rows();
        let listed = ["z/none".to_string()];
        let binding = bind(&Bind::Role("chat".into()), CallKind::Generate, &from(&rows, &listed, false)).unwrap();
        assert!(binding.able.is_empty());
        assert!(binding.unable.iter().filter(|p| p.offer != "gone").all(|p| p.why == Unable::OutsideCallersModels));
    }

    #[test]
    fn preferring_local_moves_local_offers_first_and_hides_none() {
        let rows = rows();
        let binding = bind(&Bind::Role("chat".into()), CallKind::Generate, &from(&rows, &[], true)).unwrap();
        assert_eq!(binding.able, ["here", "own", "cloud"]);
    }

    #[test]
    fn a_call_kept_on_the_device_never_falls_back_to_a_cloud_model_silently() {
        let rows = rows();
        let binding = kept_on_device(bind(&Bind::Role("chat".into()), CallKind::Generate, &from(&rows, &[], false)).unwrap(), &rows.localities);
        assert_eq!(binding.able, ["here"]);
        assert!(binding.unable.contains(&PassedOver { offer: "cloud".into(), why: Unable::Failed(FailureClass::RouteRefused) }));
    }

    #[test]
    fn a_listed_model_admits_its_revisions_only() {
        let listed = ["a/big".to_string()];
        assert!(list_admits(&listed, "a/big") && list_admits(&listed, "a/big@2026-01"));
        assert!(!list_admits(&listed, "a/bigger") && !list_admits(&listed, "b/big"));
        assert!(!list_admits(&["a/big@1".to_string()], "a/big@2"));
        assert!(list_admits(&[], "anything"));
        assert_eq!(model_family("a/big@1"), Some("a"));
        assert_eq!(model_family("big"), None, "a family nothing names is unknown");
    }

    #[test]
    fn compaction_is_the_agents_own_else_the_seasons_fix_20042() {
        // FIX 20042: with no compaction model of its own, the agent compacts with the active season's.
        let mut rows = rows();
        rows.season.roles.insert("compaction".into(), vec!["gone".into(), "here".into()]);
        assert_eq!(compaction_model("x/own", Some(&rows.season), &rows.offers), Some("x/own"));
        assert_eq!(compaction_model("", Some(&rows.season), &rows.offers), Some("c/small"));
        assert_eq!(compaction_model("", None, &rows.offers), None);
    }
}
