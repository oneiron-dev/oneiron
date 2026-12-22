//! A paid search (needs WEB-N2 and G21) through the Gate and the base host, against stand-ins of `api.tavily.com` and
//! `api.exa.ai`: ONE request for the act, with the pack's body and the connected key placed by the broker; the hits
//! in the call; the first answer handed to the act told again; the cost on the receipt; the key in nothing the vault
//! writes or answers.

use crate::harness::*;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::{CallAnswer, CallId, Receipt};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActInput, Cost};
use core_secret::broker::{Binding, Destination, Placement};
use pack_web_access::forms::{Hits, ProviderAccount, SearchArgs};
use pack_web_access::{UNIT_MICRO_USD, keys, provider_account_id, verbs};
use proofs_host::{Answer, Mode, Route};
use std::time::Duration;

const KEY: &str = "stand-in-key-0002-for-a-paid-search";
const QUERY: &str = "where do night herons roost beside the lock";
const TAVILY: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "content": "in the willows by the lock"}], "usage": {"credits": 2}}"#;

/// The stand-in of a provider: every `POST /search` is answered `status` with `body`.
fn provider(status: u16, body: &'static str) -> Service {
    let search = Route::new("POST", "/search", move |_| Answer::new(status, body));
    Service::start(vec![search])
}

/// A vault whose network leads `host` to the stand-in. The Owner names `provider` in the Setting, puts its key into
/// custody as a PAID one, bound to the account, the host and `web.search`, and connects the account at home.
fn connected(name: &'static str, host: &str, placement: Placement, far: &Service) -> Vault {
    let (mut vault, _pages) = vault_with_renderer_reaching(host, far);
    let named = vault.set(None, keys::SEARCH_PROVIDER, Value::Text(name.into()));
    done(named, &keys::SEARCH_PROVIDER);
    let binding = Binding {
        account: provider_account_id(name),
        destination: Destination {
            host: host.into(),
            subdomains: false,
        },
        purpose: verbs::SEARCH,
    };
    let put = PutArgs {
        bindings: vec![binding],
        placement,
        paid: true,
        value: KEY.into(),
    };
    let at_the_vault = core_vault::log::log_place();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &put, at_the_vault);
    let account = ProviderAccount {
        provider: Name::new(name),
        login: kept.secret.0,
    };
    let _: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &account, home());
    vault
}

/// One telling of the act `call`: the Owner's search for two results, at home.
fn search(vault: &mut Vault, call: &str) -> CallAnswer {
    vault.machine.later(10);
    let asked = SearchArgs {
        query: QUERY.into(),
        results: Some(2),
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&asked).expect("plain data"),
        ..ActInput::default()
    };
    let call = CallId::of(&[b"web paid search", call.as_bytes()]);
    vault
        .host()
        .call_with_this_machines_key(call, verbs::SEARCH, frame.encode(), home())
        .expect("this machine keeps the Owner's key")
}

/// A search that is done: its hits and its receipt.
fn found(vault: &mut Vault, call: &str) -> (Hits, Receipt) {
    let (output, receipt) = done(search(vault, call), &verbs::SEARCH);
    (decode(&output), receipt)
}

fn cost(amount: u64) -> Option<Cost> {
    Some(Cost {
        unit: UNIT_MICRO_USD,
        amount,
    })
}

/// A search that left and whose answer never came may have been charged: the act told again is refused, and sends
/// nothing. A new act searches.
#[test]
fn a_search_nobody_can_tell_the_end_of_is_not_sent_again() {
    let far = provider(200, TAVILY);
    let mut vault = connected("tavily", "api.tavily.com", Placement::BearerHeader, &far);
    vault.build.network.deadline = Duration::from_millis(400);
    vault.reopen();
    far.set_for_next(Mode::NeverAnswer);
    let first = refused(search(&mut vault, "act"));
    assert_eq!(
        first.word.as_str(),
        "gate.read_outcome_unknown",
        "{first:?}"
    );
    let again = refused(search(&mut vault, "act"));
    assert_eq!(again.word.as_str(), "gate.send_not_confirmed", "{again:?}");
    assert_eq!(far.seen().len(), 1, "nothing left a second time");
    let (hits, _) = found(&mut vault, "a new act");
    assert_eq!((hits.hits.len(), far.seen().len()), (1, 2));
}
