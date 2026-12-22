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
use pack_web_access::forms::{Hit, Hits, ProviderAccount, SearchArgs};
use pack_web_access::{UNIT_MICRO_USD, keys, provider_account_id, verbs, words};
use proofs_host::{Answer, Mode, Route, holds};
use std::path::Path;
use std::time::Duration;

const KEY: &str = "stand-in-key-0002-for-a-paid-search";
const QUERY: &str = "where do night herons roost beside the lock";
const TAVILY: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "content": "in the willows by the lock"}], "usage": {"credits": 2}}"#;
const EXA: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "highlights": ["in the willows", "by the lock"]}], "costDollars": {"total": 0.007}}"#;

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

/// Every file under `folder`, read whole, that holds `value`: what the host writes beside the vault's rows, a log
/// with it.
fn files_holding(folder: &Path, value: &[u8]) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("a folder of the machine");
    let paths = entries.map(|entry| entry.expect("an entry").path());
    paths
        .flat_map(|path| {
            if path.is_dir() {
                return files_holding(&path, value);
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            let found = holds(&bytes, value).then(|| path.display().to_string());
            found.into_iter().collect()
        })
        .collect()
}

/// THE ROW'S PROOF. The stand-in of `api.tavily.com` sees one `POST /search` with the pack's body and the connected
/// key; `web.search` answers its hits inside the call; the act told again, and again after a close and ticks, is
/// handed the first answer and the stand-in still saw one request; the receipt states the cost, two credits at
/// `web.price`; the key is in no row, no large bytes, no file of the machine, no receipt and no answer.
#[test]
fn a_search_at_tavily_is_sent_once_answered_in_the_call_and_replayed_with_its_cost() {
    let far = provider(200, TAVILY);
    let mut vault = connected("tavily", "api.tavily.com", Placement::BearerHeader, &far);
    let (hits, receipt) = found(&mut vault, "act");
    let hit = Hit {
        title: "Night herons".into(),
        address: "https://herons.example.org/roost".into(),
        snippet: "in the willows by the lock".into(),
    };
    assert_eq!(hits.provider.as_str(), "tavily");
    assert_eq!(
        (&hits.hits, hits.cost_millionths),
        (&vec![hit], Some(16_000))
    );
    assert_eq!(
        receipt.cost,
        cost(16_000),
        "two credits at 8,000 millionths each"
    );

    let seen = far.seen();
    let [post] = seen.as_slice() else {
        panic!("one request: {seen:?}")
    };
    assert_eq!(
        (post.method.as_str(), post.path.as_str()),
        ("POST", "/search")
    );
    let bearer = format!("Bearer {KEY}");
    assert_eq!(
        post.header("authorization"),
        Some(bearer.as_str()),
        "the broker placed the key"
    );
    let body: serde_json::Value = serde_json::from_slice(&post.body).expect("JSON");
    assert_eq!(
        (&body["query"], &body["max_results"]),
        (&QUERY.into(), &2.into())
    );
    assert_eq!(
        (&body["search_depth"], &body["include_usage"]),
        (&"basic".into(), &true.into())
    );
    let elsewhere = post
        .headers
        .iter()
        .filter(|(_, value)| value.contains(KEY))
        .count();
    assert_eq!(elsewhere, 1, "in its one header");
    assert!(!holds(&post.body, KEY.as_bytes()) && !post.path.contains(KEY));

    let mut told = vec![search(&mut vault, "act")];
    vault.reopen();
    vault.ticks(3);
    told.push(search(&mut vault, "act"));
    for again in &told {
        let CallAnswer::Done {
            output,
            receipt: first,
        } = again
        else {
            panic!("the first answer again: {again:?}")
        };
        assert_eq!((decode::<Hits>(output), first), (hits.clone(), &receipt));
    }
    assert_eq!(far.seen().len(), 1, "the act told again paid nothing");

    let said = format!("{told:?} {hits:?} {receipt:?}");
    assert!(
        !said.contains(KEY),
        "no answer and no receipt holds the key"
    );
    assert_eq!(vault.tables_holding(KEY.as_bytes()), Vec::<String>::new());
    assert_eq!(
        vault.tables_holding(QUERY.as_bytes()),
        Vec::<String>::new(),
        "nor the query"
    );
    assert_eq!(
        vault.large_bytes_holding(KEY.as_bytes()),
        Vec::<String>::new()
    );
    let folder = vault.machine.folder().to_path_buf();
    assert_eq!(files_holding(&folder, KEY.as_bytes()), Vec::<String>::new());
}

/// The same at Exa: its key in its own header, its hits from the highlights, and the cost its reply states in
/// dollars. A second act is a second search.
#[test]
fn a_search_at_exa_is_sent_once_with_its_own_header_and_costs_what_the_reply_states() {
    let far = provider(200, EXA);
    let header = Placement::Header("x-api-key".into());
    let mut vault = connected("exa", "api.exa.ai", header, &far);
    let (hits, receipt) = found(&mut vault, "act");
    assert_eq!(hits.hits[0].snippet, "in the willows by the lock");
    assert_eq!(
        (hits.cost_millionths, &receipt.cost),
        (Some(7_000), &cost(7_000))
    );
    assert_eq!(
        found(&mut vault, "act"),
        (hits, receipt),
        "the first answer again"
    );
    let seen = far.seen();
    let [post] = seen.as_slice() else {
        panic!("one request: {seen:?}")
    };
    assert_eq!(
        (post.path.as_str(), post.header("x-api-key")),
        ("/search", Some(KEY))
    );
    assert_eq!(post.header("authorization"), None);
    let body: serde_json::Value = serde_json::from_slice(&post.body).expect("JSON");
    assert_eq!(
        (&body["query"], &body["numResults"]),
        (&QUERY.into(), &2.into())
    );
    found(&mut vault, "another act");
    assert_eq!(far.seen().len(), 2);
    assert_eq!(vault.tables_holding(KEY.as_bytes()), Vec::<String>::new());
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

/// A provider that turns the search away ends it with the pack's word, and is not asked a second time by the same act.
#[test]
fn a_provider_that_turns_the_search_away_is_asked_once() {
    for (status, word) in [(429, words::RATE_LIMITED), (401, words::STATUS_REFUSED)] {
        let far = provider(status, "{}");
        let mut vault = connected("tavily", "api.tavily.com", Placement::BearerHeader, &far);
        for _ in 0..2 {
            let refusal = refused(search(&mut vault, "act"));
            assert_eq!((&refusal.word, far.seen().len()), (&word, 1), "{refusal:?}");
        }
    }
}
