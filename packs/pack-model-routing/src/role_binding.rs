// PORTED FROM crates/oneiron-server/src/models/role_route.rs @ fc850abbb26
//! A role bound to an ordered list of offers: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/role_route.rs`, `role_route/on_device.rs`, `catalog.rs`,
//! `family.rs`, `ladder/model_list.rs` and `crates/oneiron/src/agent_def/models.rs`. Kept: the binding comes from
//! the Setting, then the season, then the agent's narrowed list, in that order; an agent's own list narrows only
//! when it is set; preferring local moves local offers to the front and hides none; a call kept on the device never
//! falls back to a cloud model silently. Replaced: the host config and the manifest reader.

use crate::forms::{Bind, CallKind, FailureClass, Locality, Model, Offer, PaidBy, PassedOver, Season, Unable, bounds};
use core_pack_api::decls::setting::Value;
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
    /// The role's first bound offer: the first that can be tried by the rows, or an offer with no row listed before it.
    pub first: Option<String>,
}

/// The role a bind names: a purpose names its role (old `purpose_key`, `ModelManifest::binding`).
/// Returns `None` for double-nested `Bind::OnDevice(Box::new(Bind::OnDevice(_)))`.
pub fn role_of(bind: &Bind, purposes: &BTreeMap<String, String>) -> Option<String> {
    let (inner, _) = bind.peel_on_device()?;
    let role = match inner {
        Bind::Role(role) | Bind::Scoped { role, .. } => role,
        Bind::Purpose(purpose) => purposes.get(purpose)?,
        Bind::OnDevice(_) => return None,
    };
    // A name over the bound or empty names no role.
    (!role.is_empty() && role.len() <= bounds::NAME_BYTES).then(|| role.clone())
}

/// The role every text role falls back to when nothing binds it (good defaults B10, 28 Dec 2026).
pub const CHAT_ROLE: &str = "chat";

/// The text roles that, bound by neither the Setting nor the season, are bound as [`CHAT_ROLE`] is: a vault with one
/// chat model compacts, chooses and extracts with it rather than answering `model.no_offer` (B10).
pub const FALLS_BACK_TO_CHAT: [&str; 3] = ["compaction", "choose", "extraction"];

/// What a role is bound to by the Setting, then the season.
fn listed_for<'a>(role: &str, from: &'a BindingFrom<'_>) -> Option<&'a Vec<String>> {
    from.roles.get(role).or_else(|| from.season.and_then(|season| season.roles.get(role)))
}

/// The catalogue's own offers for [`CHAT_ROLE`] when nothing binds it (B10): every offer whose row and model serve
/// `kind` and that charges nothing per call (free, or a plan whose spent window is a rest), in the catalogue's order.
/// So the first chat offer registered binds `chat` while `model.roles` and the season leave it unset. An offer that
/// charges per call (`PaidBy::Use`) is never bound unless a Setting or season names it.
fn catalogue_chat_offers(kind: CallKind, from: &BindingFrom<'_>) -> Vec<String> {
    from.offers
        .values()
        .filter(|offer| offer.paid != PaidBy::Use)
        .filter(|offer| unable_by_rows(&offer.name, kind, from).is_none())
        .map(|offer| offer.name.clone())
        .take(bounds::LIST_ENTRIES)
        .collect()
}

/// The binding of a bind for one kind of call (old `route_role_with_pack`, `model_pack_route`, `for_model_list`).
/// `None`: the bind names no role, or neither the Setting nor the season lists offers for it (and, for a text role,
/// for [`CHAT_ROLE`], and the catalogue holds no offer that serves it at no charge).
pub fn bind(what: &Bind, kind: CallKind, from: &BindingFrom<'_>) -> Option<Binding> {
    let (inner, on_device) = what.peel_on_device()?;
    let role = role_of(inner, from.purposes)?;
    // The Setting first, then the season: a manifest's binding before the model pack's (old `route_role_with_pack`).
    // B10: a text role neither lists is bound as `chat` is, and `chat` that neither lists is bound to the catalogue's
    // own no-charge offers that serve the call. Any other role neither lists is bound to nothing: no binding, as an
    // unbound role was no seat (old `NoSeat`).
    let chat_like = role == CHAT_ROLE || FALLS_BACK_TO_CHAT.contains(&role.as_str());
    let implicit;
    let listed = match listed_for(&role, from) {
        Some(listed) => listed,
        None if !chat_like => return None,
        None => match listed_for(CHAT_ROLE, from) {
            Some(listed) => listed,
            None => {
                implicit = catalogue_chat_offers(kind, from);
                if implicit.is_empty() {
                    return None;
                }
                &implicit
            }
        },
    };
    let mut binding = Binding { role, able: Vec::new(), unable: Vec::new(), first: None };
    let mut seen = BTreeSet::new();
    for offer in listed.iter().take(bounds::LIST_ENTRIES) {
        if !seen.insert(offer.as_str()) {
            continue;
        }
        match unable_by_rows(offer, kind, from) {
            Some(why) => {
                if why == Unable::NotInCatalogue && binding.able.is_empty() {
                    binding.first.get_or_insert_with(|| offer.clone());
                }
                binding.unable.push(PassedOver { offer: offer.clone(), why });
            }
            None => binding.able.push(offer.clone()),
        }
    }
    if from.prefer_local {
        // A stable sort: local offers to the front, each in its own order, none hidden.
        binding.able.sort_by_key(|offer| from.localities.get(offer).map_or(u8::MAX, |locality| locality_rank(*locality)));
    }
    binding.first = binding.first.take().or_else(|| binding.able.first().cloned());
    if on_device {
        binding = kept_on_device(binding, from.localities);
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

/// Whether a role is kept on this machine under the value in force of [`crate::keys::LOCAL_ONLY`]: the list names it.
/// A value that is no list is the key's strictest one (a row that cannot be read) and keeps every role.
pub fn kept_here(in_force: &Value, role: &str) -> bool {
    in_force.as_list().is_none_or(|roles| {
        roles.iter().any(|named| match named {
            Value::Text(text) => text == role,
            Value::Name(name) => name.as_str() == role,
            _ => false,
        })
    })
}

/// A binding for a call that must not leave this device (old `role_route/on_device.rs`): every offer that is not
/// on the device is passed over as a refused route, never tried and never dropped silently. The binding of a role
/// that is [`kept_here`] goes through it (`body/catalogue.rs`). A first bound offer that
/// is moved away is the first bound offer no longer: the first offer on the device is, so that a voice that names
/// no provider is never taken as a voice of a provider the call may not reach.
pub fn kept_on_device(mut binding: Binding, localities: &BTreeMap<String, Locality>) -> Binding {
    let (here, away): (Vec<String>, Vec<String>) = std::mem::take(&mut binding.able).into_iter().partition(|offer| localities.get(offer) == Some(&Locality::OnDevice));
    if binding.first.as_ref().is_some_and(|first| away.contains(first)) {
        binding.first = here.first().cloned();
    }
    binding.able = here;
    binding.unable.extend(away.into_iter().map(|offer| PassedOver { offer, why: Unable::Failed(FailureClass::RouteRefused) }));
    binding
}

/// True when a list of models admits this model: an empty list admits every one (old `list_admits`,
/// `ensure_listed`; a listed family admits its revisions as old `family.rs` says).
pub fn list_admits(listed: &[String], model: &str) -> bool {
    listed.is_empty() || listed.iter().any(|entry| entry == model || (!entry.contains('@') && model.strip_prefix(entry.as_str()).is_some_and(|rest| rest.starts_with('@'))))
}

/// The rank of a locality, the nearest first (old `catalog.rs`, `locality_rank`).
pub fn locality_rank(locality: Locality) -> u8 {
    match locality {
        Locality::OnDevice => 0,
        Locality::OwnServer => 1,
        Locality::ThirdParty => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Prices;
    use proptest::prelude::*;

    fn offer(name: &str, model: &str) -> Offer {
        Offer { name: name.into(), model: model.into(), provider: "p".into(), wire_model: name.into(), kinds: vec![CallKind::Generate], paid: crate::forms::PaidBy::Free }
    }

    fn model(id: &str) -> Model {
        Model { id: id.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 1, max_output_tokens: 1, prices: Prices::default(), descriptions: Default::default(), scores: Vec::new(), retires_at: None, abilities: Vec::new() }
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

    /// B10 (good defaults, 28 Dec 2026): a text role that neither the Setting nor the season binds is bound as `chat`
    /// is; with `chat` unbound too, the catalogue's no-charge offers that serve the call bind it, so the first chat
    /// offer registered binds `chat`. A role bound of its own keeps its own list, a role off the list of text roles
    /// still binds nothing, and an offer that charges per call is never bound by default.
    #[test]
    fn an_unbound_text_role_falls_back_to_chat_and_chat_to_the_catalogues_free_offers() {
        let mut rows = rows();
        rows.purposes = BTreeMap::new();
        for role in ["compaction", "choose", "extraction"] {
            let binding = bind(&Bind::Role(role.into()), CallKind::Generate, &from(&rows, &[], false)).unwrap();
            assert_eq!(binding.role, role, "the call keeps its own role's name");
            assert_eq!(binding.able, ["cloud", "own", "here"], "{role} is bound as the season binds chat");
        }
        rows.roles.insert("compaction".into(), vec!["here".into()]);
        let own = bind(&Bind::Role("compaction".into()), CallKind::Generate, &from(&rows, &[], false)).unwrap();
        assert_eq!(own.able, ["here"], "a role bound of its own keeps its list");
        assert!(bind(&Bind::Role("rerank".into()), CallKind::Generate, &from(&rows, &[], false)).is_none(), "no fallback off the list");

        // Neither the Setting nor a season binds chat: the catalogue's own offers that serve the call, free first in
        // its order, and none that charges per call.
        let mut bare = rows;
        bare.roles = BTreeMap::new();
        let mut paid = offer("metered", "a/big");
        paid.paid = PaidBy::Use;
        bare.offers.insert(paid.name.clone(), paid);
        let mut plan = offer("plan", "b/mid");
        plan.paid = PaidBy::Plan;
        bare.offers.insert(plan.name.clone(), plan);
        fn seasonless(rows: &Rows) -> BindingFrom<'_> {
            BindingFrom { season: None, ..from(rows, &[], false) }
        }
        for role in ["chat", "compaction", "choose", "extraction"] {
            let binding = bind(&Bind::Role(role.into()), CallKind::Generate, &seasonless(&bare)).unwrap();
            assert_eq!(binding.able, ["cloud", "here", "own", "plan"], "{role}: the catalogue's no-charge offers in its order");
            assert_eq!(binding.first.as_deref(), Some("cloud"));
        }
        assert!(bind(&Bind::Role("chat".into()), CallKind::Embed, &seasonless(&bare)).is_none(), "no offer serves the kind: no binding");
        assert!(bind(&Bind::Role("rerank".into()), CallKind::Generate, &seasonless(&bare)).is_none());
        let mut one = bare;
        one.offers.retain(|name, _| name == "metered");
        assert!(bind(&Bind::Role("chat".into()), CallKind::Generate, &seasonless(&one)).is_none(), "a metered offer alone binds nothing by default");
    }

    #[test]
    fn a_kind_not_served_is_passed_over() {
        let rows = rows();
        let binding = bind(&Bind::Role("chat".into()), CallKind::Embed, &from(&rows, &[], false)).unwrap();
        assert!(binding.able.is_empty());
        assert!(binding.unable.iter().filter(|p| p.offer != "gone").all(|p| p.why == Unable::KindNotServed));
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
        assert_eq!(binding.first.as_deref(), Some("here"), "the first bound offer is no longer the cloud offer that was passed over: a voice that names no provider is never a cloud provider's in a call kept on the device");
        assert!(binding.unable.contains(&PassedOver { offer: "cloud".into(), why: Unable::Failed(FailureClass::RouteRefused) }));
    }

    proptest! {
        /// The law of a role kept on this machine, for every order of offers and every place they run at (an offer
        /// with no locality too): what can still be tried is on this device, in the role's order; every other offer
        /// is told as a refused route; none is lost; and the first bound offer is never one that was moved away.
        #[test]
        fn a_kept_binding_tries_offers_on_this_device_alone_and_tells_every_other_as_a_refused_route(
            at in proptest::collection::vec(0..4usize, 0..12),
        ) {
            let places = [Locality::OnDevice, Locality::OwnServer, Locality::ThirdParty];
            let able: Vec<String> = (0..at.len()).map(|n| format!("offer-{n}")).collect();
            let localities: BTreeMap<String, Locality> = able
                .iter()
                .zip(&at)
                .filter_map(|(offer, at)| Some((offer.clone(), *places.get(*at)?)))
                .collect();
            let role = Binding {
                role: "chat".into(),
                able: able.clone(),
                unable: Vec::new(),
                first: able.first().cloned(),
            };
            let kept = kept_on_device(role, &localities);
            let here = |offer: &String| localities.get(offer) == Some(&Locality::OnDevice);
            let (stay, away): (Vec<String>, Vec<String>) = able.into_iter().partition(here);
            prop_assert_eq!(kept.first.as_ref(), stay.first());
            prop_assert_eq!(kept.able, stay);
            let why = Unable::Failed(FailureClass::RouteRefused);
            let told = |offer| PassedOver { offer, why: why.clone() };
            prop_assert_eq!(kept.unable, away.into_iter().map(told).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_role_is_kept_here_when_the_list_names_it_and_a_value_that_is_no_list_keeps_every_role() {
        let names = |roles: &[&str]| {
            Value::List(
                roles
                    .iter()
                    .map(|role| Value::Text(role.to_string()))
                    .collect(),
            )
        };
        assert!(!kept_here(&names(&[]), "chat"), "the default keeps none");
        assert!(
            kept_here(&names(&["asr", "chat"]), "chat")
                && !kept_here(&names(&["chat.hard"]), "chat")
        );
        assert!(
            kept_here(&Value::Absent, "chat"),
            "a limit that cannot be read is never read as no limit"
        );
    }

    #[test]
    fn a_listed_model_admits_its_revisions_only() {
        let listed = ["a/big".to_string()];
        assert!(list_admits(&listed, "a/big") && list_admits(&listed, "a/big@2026-01"));
        assert!(!list_admits(&listed, "a/bigger") && !list_admits(&listed, "b/big"));
        assert!(!list_admits(&["a/big@1".to_string()], "a/big@2"));
        assert!(list_admits(&[], "anything"));
    }
}
