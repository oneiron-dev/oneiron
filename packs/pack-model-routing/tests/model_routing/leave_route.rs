//! A route is an OFFER (the person-window design, section c, "the one leave judge"; probe P11, as the chief's
//! correction of Sun 6 Dec says it): each offer names its route and the host its requests go to, `model.offers`
//! shows both, and the request a filler hears names the route. The pack names no level: the core's Setting does.

use super::fillers::*;
use pack_model_routing::forms::Bind;
use pack_model_routing::forms::{CallAnswered, CallKind, OfferRoute, OffersAsked, OffersShownOnRoutes, Provider};
use pack_model_routing::{kinds, verbs};
use proofs_host::Vault;

/// The routes `model.offers` shows, one per able offer and in its order, read whole and exactly.
fn shown(vault: &mut Vault) -> Vec<OfferRoute> {
    let (bytes, _) = proofs_host::done(vault.owner_answer(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home()), &verbs::OFFERS);
    let shown: OffersShownOnRoutes = postcard::from_bytes(&bytes).expect("the answer reads as its form");
    assert_eq!(postcard::to_allocvec(&shown).expect("plain data"), bytes, "nothing after the routes");
    assert_eq!(shown.offers.able.iter().map(|able| &able.offer).collect::<Vec<_>>(), shown.routes.iter().map(|route| &route.offer).collect::<Vec<_>>(), "a route for each able offer, in order");
    shown.routes
}

#[test]
fn p11_turned_model_offers_shows_each_offers_route_and_the_host_its_requests_go_to_none_for_a_model_on_this_machine() {
    let mut vault = vault_with(&[offered("filler-a", serves), Offered { on_this_machine: true, ..offered("filler-b", serves) }]);
    assert!(vault.tick_after(24 * 60 * 60 * 1000).refused.is_empty());
    let routes = shown(&mut vault);
    let route = |offer: &str, host: Option<&str>| OfferRoute { offer: offer.to_string(), route_name: format!("model.route.{offer}"), host: host.map(str::to_string) };
    assert_eq!(routes, vec![route(&offer_of("filler-a"), Some("filler-a.example.com")), route(&offer_of("filler-b"), None)]);
    // The stored provider rows keep the landed form: no field was added to any row of the pack.
    assert_eq!(rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).len(), 2);
}

#[test]
fn the_request_a_filler_hears_names_its_offers_route_after_the_slot_requests_bytes() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let routes: Vec<String> = heard_at(&mut vault, "filler-a").into_iter().map(|(_, _, _, route)| route).collect();
    assert_eq!(routes, vec![format!("model.route.{}", offer_of("filler-a"))]);
}

#[test]
fn no_form_of_the_route_carries_a_level_a_route_is_its_offer_its_name_and_its_host_and_nothing_more() {
    let route = OfferRoute { offer: "offer-a".to_string(), route_name: "model.route.offer-a".to_string(), host: Some("a.example.com".to_string()) };
    let bytes = postcard::to_allocvec(&route).expect("plain data");
    assert_eq!(bytes, postcard::to_allocvec(&(route.offer.clone(), route.route_name.clone(), route.host.clone())).expect("plain data"), "three fields, no level");
    assert_eq!(pack_model_routing::forms::route_name_of("offer-a"), "model.route.offer-a");
    assert_eq!(pack_model_routing::forms::route_name_of("Offer A"), "", "a name that forms no route name names none");
}
