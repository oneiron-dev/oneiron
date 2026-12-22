//! A route is an OFFER (the person-window design, section c, "the one leave judge"; probe P11, as the chief's
//! correction of Sun 6 Dec says it): each offer names its route and the host its requests go to, `model.offers`
//! shows both, and the request a filler hears names the route. The pack names no level: the core's Setting does.

use super::fillers::*;
use pack_model_routing::forms::Bind;
use pack_model_routing::forms::{CallKind, OfferRoute, OffersAsked, OffersWithContexts, Provider};
use pack_model_routing::{kinds, verbs};
use proofs_host::Vault;

/// The routes `model.offers` shows, one per able offer and in its order, read whole and exactly.
fn shown(vault: &mut Vault) -> Vec<OfferRoute> {
    let (bytes, _) = proofs_host::done(vault.owner_answer(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home()), &verbs::OFFERS);
    let told: OffersWithContexts =
        postcard::from_bytes(&bytes).expect("the answer reads as its form");
    assert_eq!(
        postcard::to_allocvec(&told).expect("plain data"),
        bytes,
        "nothing after the contexts"
    );
    let shown = told.offers;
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
