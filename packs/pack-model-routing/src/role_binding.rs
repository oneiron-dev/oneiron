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

/// Narrows a binding under the value in force of [`crate::keys::CLOUD_ALLOWLIST`].
///
/// When `in_force` is [`Value::Absent`], the binding is returned unchanged. Otherwise, offers with
/// [`Locality::OnDevice`] or [`Locality::OwnServer`] remain admitted, and every other offer
/// (`Some(Locality::ThirdParty)` or `None`, failing closed on unknown locality) is admitted only
/// when its exact offer name or provider name appears in `in_force` as a [`Value::Text`] or
/// [`Value::Name`] entry. Any non-absent non-list value fails closed as `[]`. Refused offers are
/// moved to `binding.unable` as `Unable::Failed(FailureClass::RouteRefused)`, and `binding.first`
/// is updated to the first remaining able offer when the previous `first` was refused.
pub fn apply_cloud_allowlist(
    mut binding: Binding,
    in_force: &Value,
    offers: &BTreeMap<String, Offer>,
    localities: &BTreeMap<String, Locality>,
) -> Binding {
    if matches!(in_force, Value::Absent) {
        return binding;
    }
    let allowed_set: BTreeSet<&str> = in_force
        .as_list()
        .map(|list| {
            list.iter()
                .filter_map(|entry| match entry {
                    Value::Text(text) => Some(text.as_str()),
                    Value::Name(name) => Some(name.as_str()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let (allowed, refused): (Vec<String>, Vec<String>) =
        std::mem::take(&mut binding.able).into_iter().partition(|offer| {
            if matches!(localities.get(offer), Some(Locality::OnDevice | Locality::OwnServer)) {
                return true;
            }
            allowed_set.contains(offer.as_str())
                || offers
                    .get(offer)
                    .is_some_and(|row| allowed_set.contains(row.provider.as_str()))
        });
    if binding.first.as_ref().is_some_and(|first| refused.contains(first)) {
        binding.first = allowed.first().cloned();
    }
    binding.able = allowed;
    binding.unable.extend(
        refused
            .into_iter()
            .map(|offer| PassedOver { offer, why: Unable::Failed(FailureClass::RouteRefused) }),
    );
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
    use crate::tests::model;
    use proptest::prelude::*;

    fn catalogue(check: impl FnOnce(BindingFrom<'_>)) {
        use Locality::{OnDevice, OwnServer, ThirdParty};
        use PaidBy::{Free, Plan, Use};
        let mut models = BTreeMap::new();
        let mut offers = BTreeMap::new();
        let mut localities = BTreeMap::new();
        for (name, id, locality, paid) in [
            ("cloud", "a/big", ThirdParty, Free),
            ("own", "b/mid", OwnServer, Free),
            ("here", "c/small", OnDevice, Free),
            ("metered", "a/big", ThirdParty, Use),
            ("plan", "b/mid", OwnServer, Plan),
        ] {
            let row = model(id);
            let offer = Offer {
                name: name.into(),
                model: id.into(),
                provider: "p".into(),
                wire_model: name.into(),
                kinds: row.kinds.clone(),
                paid,
            };
            offers.insert(name.into(), offer);
            models.insert(id.into(), row);
            localities.insert(name.into(), locality);
        }
        let chat = ["cloud", "own", "here", "gone", "cloud"].map(String::from).into();
        let season = Season { name: "s".into(), roles: [("chat".into(), chat)].into(), replaced: None };
        check(BindingFrom {
            purposes: &[("extraction".into(), "chat".into())].into(),
            roles: &BTreeMap::new(),
            season: Some(&season),
            callers_models: &[],
            prefer_local: false,
            offers: &offers,
            models: &models,
            localities: &localities,
        });
    }

    #[test]
    fn explicit_roles_override_the_season_then_only_free_and_plan_offers_are_implicit() {
        use CallKind::{Embed, Generate};
        let role = |name: &str| Bind::Role(name.into());
        catalogue(|from| {
            let extraction = Bind::Purpose("extraction".into());
            let chat = bind(&extraction, Generate, &from).unwrap();
            assert_eq!(chat.role, "chat");
            assert_eq!(chat.able, ["cloud", "own", "here"]);
            assert_eq!(chat.unable, [PassedOver { offer: "gone".into(), why: Unable::NotInCatalogue }]);
            assert!(bind(&Bind::Purpose("nothing".into()), Generate, &from).is_none());
            assert!(bind(&role("unlisted"), Generate, &from).is_none());
            let local = BindingFrom { prefer_local: true, ..from };
            assert_eq!(bind(&role("chat"), Generate, &local).unwrap().able, ["here", "own", "cloud"]);

            let none = BindingFrom { callers_models: &["z/none".into()], ..from };
            for (kind, input, reason) in
                [(Generate, &none, Unable::OutsideCallersModels), (Embed, &from, Unable::KindNotServed)]
            {
                let result = bind(&role("chat"), kind, input).unwrap();
                assert!(result.able.is_empty());
                let passed: Vec<_> =
                    result.unable.iter().filter(|p| p.why == reason).map(|p| p.offer.as_str()).collect();
                assert_eq!(passed, ["cloud", "own", "here"]);
            }
            let explicit = BindingFrom { roles: &[("compaction".into(), vec!["here".into()])].into(), ..from };
            assert_eq!(bind(&role("compaction"), Generate, &explicit).unwrap().able, ["here"]);
            let bare = BindingFrom { season: None, ..from };
            for name in ["chat", "compaction", "choose", "extraction"] {
                let b = bind(&role(name), Generate, &from).unwrap();
                assert_eq!(b.role, name);
                assert_eq!(b.able, chat.able);
                let b = bind(&role(name), Generate, &bare).unwrap();
                assert_eq!(b.able, ["cloud", "here", "own", "plan"]);
                assert_eq!(b.first.as_deref(), Some("cloud"));
            }
            for input in [&from, &bare] {
                assert!(bind(&role("rerank"), Generate, input).is_none());
            }
            assert!(bind(&role("chat"), Embed, &bare).is_none());
            let paid = [("metered".into(), bare.offers["metered"].clone())].into();
            assert!(bind(&role("chat"), Generate, &BindingFrom { offers: &paid, ..bare }).is_none());
        });
    }

    #[test]
    fn a_call_kept_on_the_device_never_falls_back_to_a_cloud_model_silently() {
        catalogue(|from| {
            let local = Bind::OnDevice(Box::new(Bind::Role("chat".into())));
            let binding = bind(&local, CallKind::Generate, &from).unwrap();
            assert_eq!(binding.able, ["here"]);
            assert_eq!(binding.first.as_deref(), Some("here"));
            for offer in ["cloud", "own"] {
                assert!(
                    binding
                        .unable
                        .contains(&PassedOver { offer: offer.into(), why: Unable::Failed(FailureClass::RouteRefused) })
                );
            }
        });
    }

    proptest! {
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
        let list = |names: &[&str]| Value::List(names.iter().map(|n| Value::Text((*n).into())).collect());
        assert!(!kept_here(&list(&[]), "chat"));
        assert!(kept_here(&list(&["asr", "chat"]), "chat"));
        assert!(!kept_here(&list(&["chat.hard"]), "chat"));
        assert!(kept_here(&Value::Absent, "chat"));
    }

    #[test]
    fn a_listed_model_admits_its_revisions_only() {
        let listed = ["a/big".to_string()];
        assert!(list_admits(&listed, "a/big") && list_admits(&listed, "a/big@2026-01"));
        assert!(!list_admits(&listed, "a/bigger") && !list_admits(&listed, "b/big"));
        assert!(!list_admits(&["a/big@1".to_string()], "a/big@2"));
        assert!(list_admits(&[], "anything"));
    }

    fn cloud_fixture() -> (Binding, BTreeMap<String, Offer>, BTreeMap<String, Locality>) {
        use Locality::{OnDevice, OwnServer, ThirdParty};
        let mut offers = BTreeMap::new();
        let mut localities = BTreeMap::new();
        for (name, provider, locality) in [
            ("cloud-a", "prov-a", Some(ThirdParty)),
            ("cloud-a2", "prov-a", Some(ThirdParty)),
            ("cloud-b", "prov-b", Some(ThirdParty)),
            ("unknown", "prov-u", None),
            ("own", "prov-own", Some(OwnServer)),
            ("here", "prov-here", Some(OnDevice)),
        ] {
            offers.insert(
                name.into(),
                Offer {
                    name: name.into(),
                    model: format!("m/{name}"),
                    provider: provider.into(),
                    wire_model: name.into(),
                    kinds: vec![CallKind::Generate],
                    paid: PaidBy::Free,
                },
            );
            if let Some(loc) = locality {
                localities.insert(name.into(), loc);
            }
        }
        let able: Vec<String> =
            ["cloud-a", "cloud-a2", "cloud-b", "unknown", "own", "here"].map(String::from).into();
        let binding = Binding {
            role: "chat".into(),
            first: Some("cloud-a".into()),
            able,
            unable: vec![PassedOver { offer: "gone".into(), why: Unable::NotInCatalogue }],
        };
        (binding, offers, localities)
    }

    #[test]
    fn cloud_allowlist_absent_leaves_third_party_untouched() {
        let (binding, offers, localities) = cloud_fixture();
        let out = apply_cloud_allowlist(binding.clone(), &Value::Absent, &offers, &localities);
        assert_eq!(out, binding);
    }

    #[test]
    fn cloud_allowlist_empty_keeps_local_refuses_third_party_and_unknown_and_updates_first() {
        let (binding, offers, localities) = cloud_fixture();
        let out = apply_cloud_allowlist(binding, &Value::List(Vec::new()), &offers, &localities);
        assert_eq!(out.able, ["own", "here"]);
        assert_eq!(out.first.as_deref(), Some("own"));
        let refused_why = Unable::Failed(FailureClass::RouteRefused);
        assert_eq!(
            out.unable,
            vec![
                PassedOver { offer: "gone".into(), why: Unable::NotInCatalogue },
                PassedOver { offer: "cloud-a".into(), why: refused_why.clone() },
                PassedOver { offer: "cloud-a2".into(), why: refused_why.clone() },
                PassedOver { offer: "cloud-b".into(), why: refused_why.clone() },
                PassedOver { offer: "unknown".into(), why: refused_why.clone() },
            ]
        );

        let cloud_only = Binding {
            role: "chat".into(),
            able: vec!["cloud-a".into(), "unknown".into()],
            unable: Vec::new(),
            first: Some("cloud-a".into()),
        };
        let empty =
            apply_cloud_allowlist(cloud_only, &Value::List(Vec::new()), &offers, &localities);
        assert!(empty.able.is_empty());
        assert_eq!(empty.first, None);
        assert_eq!(
            empty.unable,
            vec![
                PassedOver { offer: "cloud-a".into(), why: refused_why.clone() },
                PassedOver { offer: "unknown".into(), why: refused_why },
            ]
        );
    }

    #[test]
    fn cloud_allowlist_admits_matching_offer_or_provider_names_only() {
        use core_pack_api::base::register::Name;
        let (binding, offers, localities) = cloud_fixture();
        let refused_why = Unable::Failed(FailureClass::RouteRefused);

        let by_offer = apply_cloud_allowlist(
            binding.clone(),
            &Value::List(vec![Value::Text("cloud-b".into())]),
            &offers,
            &localities,
        );
        assert_eq!(by_offer.able, ["cloud-b", "own", "here"]);
        assert_eq!(by_offer.first.as_deref(), Some("cloud-b"));
        for blocked in ["cloud-a", "cloud-a2", "unknown"] {
            assert!(
                by_offer
                    .unable
                    .contains(&PassedOver { offer: blocked.into(), why: refused_why.clone() }),
                "{blocked} must be refused"
            );
        }

        for list in [
            Value::List(vec![Value::Text("prov-a".into())]),
            Value::List(vec![Value::Name(Name::new("prov-a"))]),
        ] {
            let by_provider = apply_cloud_allowlist(binding.clone(), &list, &offers, &localities);
            assert_eq!(by_provider.able, ["cloud-a", "cloud-a2", "own", "here"]);
            assert_eq!(by_provider.first.as_deref(), Some("cloud-a"));
            for blocked in ["cloud-b", "unknown"] {
                assert!(
                    by_provider
                        .unable
                        .contains(&PassedOver { offer: blocked.into(), why: refused_why.clone() }),
                    "{blocked} must be refused"
                );
            }
        }
    }

    #[test]
    fn cloud_allowlist_malformed_non_list_value_fails_closed() {
        let (binding, offers, localities) = cloud_fixture();
        let refused_why = Unable::Failed(FailureClass::RouteRefused);
        for malformed in [
            Value::Bool(true),
            Value::Int(1),
            Value::Text("cloud-a".into()),
            Value::Map(BTreeMap::new()),
            Value::List(vec![Value::Bool(true), Value::Int(7)]),
        ] {
            let out = apply_cloud_allowlist(binding.clone(), &malformed, &offers, &localities);
            assert_eq!(out.able, ["own", "here"], "malformed={malformed:?}");
            assert_eq!(out.first.as_deref(), Some("own"), "malformed={malformed:?}");
            for blocked in ["cloud-a", "cloud-a2", "cloud-b", "unknown"] {
                assert!(
                    out.unable
                        .contains(&PassedOver { offer: blocked.into(), why: refused_why.clone() }),
                    "malformed={malformed:?} blocked={blocked}"
                );
            }
        }
    }

    proptest! {
        #[test]
        fn cloud_allowlist_never_admits_unlisted_third_party_or_unknown_offers(
            at in proptest::collection::vec(0..4usize, 0..10),
            providers in proptest::collection::vec(0..3usize, 0..10),
            mode in 0..3u8,
            listed_offers in proptest::collection::vec(0..10usize, 0..5),
            listed_providers in proptest::collection::vec(0..3usize, 0..3),
        ) {
            let places = [Locality::OnDevice, Locality::OwnServer, Locality::ThirdParty];
            let able: Vec<String> = (0..at.len()).map(|n| format!("offer-{n}")).collect();
            let mut offers = BTreeMap::new();
            let mut localities = BTreeMap::new();
            for (idx, offer) in able.iter().enumerate() {
                let provider = format!("prov-{}", providers.get(idx).copied().unwrap_or(0));
                offers.insert(
                    offer.clone(),
                    Offer {
                        name: offer.clone(),
                        model: "m/x".into(),
                        provider,
                        wire_model: offer.clone(),
                        kinds: vec![CallKind::Generate],
                        paid: PaidBy::Free,
                    },
                );
                if let Some(&loc) = places.get(at[idx]) {
                    localities.insert(offer.clone(), loc);
                }
            }
            let binding = Binding {
                role: "chat".into(),
                able: able.clone(),
                unable: Vec::new(),
                first: able.first().cloned(),
            };
            let in_force = match mode {
                0 => Value::Absent,
                1 => Value::Bool(true),
                _ => {
                    let mut items: Vec<Value> = listed_offers
                        .iter()
                        .map(|n| Value::Text(format!("offer-{n}")))
                        .collect();
                    items.extend(listed_providers.iter().map(|p| Value::Text(format!("prov-{p}"))));
                    Value::List(items)
                }
            };
            let out = apply_cloud_allowlist(binding.clone(), &in_force, &offers, &localities);
            if mode == 0 {
                prop_assert_eq!(out, binding);
            } else {
                let allow: BTreeSet<String> = if mode == 1 {
                    BTreeSet::new()
                } else {
                    listed_offers
                        .iter()
                        .map(|n| format!("offer-{n}"))
                        .chain(listed_providers.iter().map(|p| format!("prov-{p}")))
                        .collect()
                };
                let admits = |offer: &String| {
                    matches!(localities.get(offer), Some(Locality::OnDevice | Locality::OwnServer))
                        || allow.contains(offer)
                        || offers.get(offer).is_some_and(|row| allow.contains(&row.provider))
                };
                let (stay, away): (Vec<String>, Vec<String>) = able.into_iter().partition(admits);
                prop_assert_eq!(out.able, stay.clone());
                prop_assert_eq!(out.first.as_ref(), stay.first());
                let why = Unable::Failed(FailureClass::RouteRefused);
                let expected_unable: Vec<PassedOver> =
                    away.into_iter().map(|offer| PassedOver { offer, why: why.clone() }).collect();
                prop_assert_eq!(out.unable, expected_unable);
            }
        }
    }
}
