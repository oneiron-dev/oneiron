//! The free route to a model server of the owner's own (old `llm/run_admission/host.rs`: a keyless offer, its route
//! and origin bound by the host, no payer): a provider's row that names the server's host and NO login, a free offer
//! of it, and the Setting `model.roles` that binds the role to that offer. `model.generate` reaches the server
//! through one wire (`openai.chat`), costs nothing, and no row holds a key.

use super::fillers::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_model_routing::forms::{CacheWindows, CallAnswered, CallKind, Locality, Offer, OffersAsked, OffersShownOnRoutes, PaidBy, Provider, RowsChanged};
use pack_model_routing::{keys, verbs, words};

/// The filler that speaks the one wire to the server.
const WIRE: &str = "own-wire";
/// Where the owner's own server answers: a bare host and a port.
const OWN_HOST: &str = "127.0.0.1:8080";
const OWN_PROVIDER: &str = "own-server";
const OWN_OFFER: &str = "offer-own-server";

fn own_server() -> Provider {
    Provider {
        name: OWN_PROVIDER.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::OwnServer,
        host: Some(OWN_HOST.to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: [(CallKind::Generate, "openai.chat".to_string())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

#[test]
fn a_provider_row_that_names_an_own_server_with_no_login_and_the_setting_model_roles_that_binds_chat_to_its_free_offer_route_model_generate_to_that_server_with_no_key_and_no_cost() {
    // The wire's filler takes only a request whose route goes to the own server with no login.
    let mut vault = vault_with(&[Offered { route_at: Some(OWN_HOST), ..offered(WIRE, serves) }]);
    let put: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &own_server(), home());
    assert_eq!(put, RowsChanged { put: 1, removed: 0 });
    // The model's row is the fixture's; the offer is the server's own, free: no money leaves by it.
    let offer = Offer { name: OWN_OFFER.to_string(), model: format!("family/{WIRE}"), provider: OWN_PROVIDER.to_string(), wire_model: model_of(WIRE), kinds: vec![CallKind::Generate], paid: PaidBy::Free };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer, home());
    assert_eq!(put, RowsChanged { put: 1, removed: 0 });
    // The Setting binds the role `chat` to the own server's offer alone, over the season's binding.
    let roles = Value::Map([("chat".to_string(), Value::List(vec![Value::Text(OWN_OFFER.to_string())]))].into());
    proofs_host::done(vault.set(None, keys::ROLES, roles), &Name::new("setting.set"));

    // The read shows the one able offer and the route its requests leave by: the own server's host.
    let shown: OffersShownOnRoutes = vault.owner(verbs::OFFERS, &OffersAsked { bind: pack_model_routing::forms::Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.offers.able.iter().map(|able| (able.offer.as_str(), able.provider.as_str(), able.paid)).collect::<Vec<_>>(), vec![(OWN_OFFER, OWN_PROVIDER, PaidBy::Free)]);
    assert_eq!(shown.routes.iter().map(|route| (route.route_name.clone(), route.host.clone())).collect::<Vec<_>>(), vec![(format!("model.route.{OWN_OFFER}"), Some(OWN_HOST.to_string()))]);

    // A member's call is served by the own server, on its route, at no cost.
    let member = vault.let_in("member-a", Some(home()));
    let done = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let core_gate::types::CallAnswer::Done { output, receipt } = done else { panic!("the call is served by the own server: {done:?}") };
    assert_eq!(receipt.word, Some(words::SERVED));
    let answered: CallAnswered = proofs_host::decode(&output);
    assert_eq!(answered.served.offer, OWN_OFFER);
    assert_eq!(answered.served.model, format!("family/{WIRE}"));
    assert!(answered.served.passed_over.is_empty(), "{:?}", answered.served.passed_over);
    assert_eq!(answered.served.cost, None, "a free offer costs nothing");
    // One request reached the wire, on the own server's route (the filler refused any other host or a login).
    assert_eq!(requests_at(&mut vault, WIRE), 1);
    let heard: Vec<String> = heard_at(&mut vault, WIRE).into_iter().map(|(_, _, _, route)| route).collect();
    assert_eq!(heard, vec![format!("model.route.{OWN_OFFER}")]);
    // No key anywhere: the provider's row stored holds no login.
    let providers: Vec<Provider> = rows_in_form(&mut vault, &pack_model_routing::kinds::PROVIDER);
    let own: Vec<&Provider> = providers.iter().filter(|row| row.name == OWN_PROVIDER).collect();
    assert_eq!(own.len(), 1, "{providers:?}");
    assert_eq!((own[0].host.as_deref(), own[0].login), (Some(OWN_HOST), None));
}
