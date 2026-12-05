//! Each provider row names its route and that route's default leave level (the person-window design, section c,
//! "the one leave judge"; probe P11): a row with a host starts at PRIVATE, a row with no host at RESTRICTED;
//! `model.offers` shows both, and the request a filler hears names the route. The core judges what leaves.

use super::fillers::*;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::level;
use pack_model_routing::forms::{CallAnswered, CallKind, OfferRoute, OffersAsked, OffersShownOnRoutes, Provider, ProviderRow, RowsChanged};
use pack_model_routing::forms::Bind;
use pack_model_routing::{kinds, verbs, words};
use proofs_host::{Vault, refused};

/// A hosted offer (`filler-a`) and one on this machine (`filler-b`), its filler's report made by the daily job.
fn hosted_and_local() -> Vault {
    let mut vault = vault_with(&[offered("filler-a", serves), Offered { on_this_machine: true, ..offered("filler-b", serves) }]);
    assert!(vault.tick_after(24 * 60 * 60 * 1000).refused.is_empty());
    vault
}

/// The routes `model.offers` shows, one per able offer and in its order, read whole and exactly.
fn shown(vault: &mut Vault) -> Vec<OfferRoute> {
    let (bytes, _) = proofs_host::done(vault.owner_answer(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home()), &verbs::OFFERS);
    let shown: OffersShownOnRoutes = postcard::from_bytes(&bytes).expect("the answer reads as its form");
    assert_eq!(postcard::to_allocvec(&shown).expect("plain data"), bytes, "nothing after the routes");
    assert_eq!(shown.offers.able.iter().map(|able| &able.offer).collect::<Vec<_>>(), shown.routes.iter().map(|route| &route.offer).collect::<Vec<_>>(), "a route for each able offer, in order");
    shown.routes
}

fn route_and_level(vault: &mut Vault, pack: &str) -> (String, u8) {
    let route = shown(vault).into_iter().find(|route| route.offer == offer_of(pack)).expect("the offer is able");
    (route.route_name, route.default_leave_level)
}

fn stored_row(vault: &mut Vault, pack: &str) -> ProviderRow {
    rows_in_form::<ProviderRow>(vault, &kinds::PROVIDER).into_iter().find(|row| row.name == pack).expect("the provider's row")
}

#[test]
fn p11_turned_model_offers_shows_a_hosted_provider_rows_route_at_private_and_a_route_on_this_machine_at_restricted() {
    let mut vault = hosted_and_local();
    assert_eq!(route_and_level(&mut vault, "filler-a"), ("model.route.filler-a".to_string(), level::PRIVATE));
    assert_eq!(route_and_level(&mut vault, "filler-b"), ("model.route.filler-b".to_string(), level::RESTRICTED));
}

#[test]
fn a_provider_row_of_the_landed_form_is_stored_with_no_level_and_reads_by_the_rule_a_host_private_none_restricted() {
    let mut vault = hosted_and_local();
    // The fixture puts each provider as a `Provider`, the form of 0.2.0: its stored bytes are that form's, unchanged.
    let landed: Vec<Provider> = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER);
    assert_eq!(landed.len(), 2, "both rows read in the landed form: no byte was added");
    for (pack, by_rule) in [("filler-a", level::PRIVATE), ("filler-b", level::RESTRICTED)] {
        let row = stored_row(&mut vault, pack);
        assert_eq!((row.default_leave_level, row.default_leave_level_or_rule()), (None, by_rule), "{pack}");
    }
}

#[test]
fn the_owners_raise_of_a_hosted_route_is_read_back_in_model_offers_and_a_stewards_raise_is_refused_as_a_risky_change_while_a_lowering_and_a_sealed_level_are_judged_apart() {
    let mut vault = hosted_and_local();
    let keeper = vault.let_in("keeper-a", None);
    vault.give(Holder::person(keeper.person), Some(core_pack_api::decls::grant::roles::STEWARD), &[], Reach::At(home()));
    let raised = ProviderRow { default_leave_level: Some(level::RESTRICTED), ..stored_row(&mut vault, "filler-a") };
    // A steward holds the provider put, but a level above the rule's widens what leaves: the Owner's alone.
    let refusal = refused(vault.call_as(&keeper.key, verbs::PROVIDER_PUT, &raised, home()));
    assert_eq!(refusal.word, words::LEAVE_RAISE_NOT_THE_OWNERS);
    assert_eq!(route_and_level(&mut vault, "filler-a").1, level::PRIVATE, "nothing changed");
    // The Owner's own put raises it, and model.offers reads it back.
    let _: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &raised, home());
    assert_eq!(route_and_level(&mut vault, "filler-a"), ("model.route.filler-a".to_string(), level::RESTRICTED));
    // A steward may lower a route (stricter), and no one may set a level a sealed row would travel at.
    let lowered = ProviderRow { default_leave_level: Some(level::PUBLIC), ..stored_row(&mut vault, "filler-b") };
    let _ = proofs_host::done(vault.call_as(&keeper.key, verbs::PROVIDER_PUT, &lowered, home()), &verbs::PROVIDER_PUT);
    assert_eq!(route_and_level(&mut vault, "filler-b").1, level::PUBLIC);
    let sealed = ProviderRow { default_leave_level: Some(level::SEALED), ..stored_row(&mut vault, "filler-b") };
    assert_eq!(refused(vault.owner_answer(verbs::PROVIDER_PUT, &sealed, home())).word, words::ROW_INVALID);
}

#[test]
fn the_request_a_filler_hears_names_its_offers_route_after_the_slot_requests_bytes() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let routes: Vec<String> = heard_at(&mut vault, "filler-a").into_iter().map(|(_, _, _, route)| route).collect();
    assert_eq!(routes, vec!["model.route.filler-a".to_string()]);
}
