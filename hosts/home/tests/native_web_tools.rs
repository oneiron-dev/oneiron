//! A resident on Oneiron's own native seat that looks at the web on its way through one task: its model answers with
//! `web.search` and `web.fetch` as tools, the seat makes both calls under the resident's own Grants, and the model's next
//! ask tells it the hits and the page. The provider and the page are stand-ins that `--reach` leads to, as in
//! `link_pack_web.rs`, and so is the far side of the model.
#![cfg(target_os = "linux")]

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use host_home::linked;
use host_node::program::{Units, serve_with_units};
use proofs_host::program::{Home, tagged};
use proofs_host::seats::native_seat::NativeSeat;
use proofs_host::{Answer, Route, Service, shows};
use serde_json::{Value, json};
use std::process::ExitCode;

const KEY: &str = "made-up-tavily-key";
const HERONRY: &str = "The grey heronry by the weir is counted each spring by the people of \
    the village, before the sun is over the alders. ";

/// `oneiron run`, with other units than this machine's.
fn serves(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    let (ports, quote) = (inference::configure_ports, native::ports::quote);
    serve_with_units("oneiron", linked::linked, ports, quote, units, vault, flags)
}

fn answers(method: &str, path: &str, body: String) -> Service {
    Service::start(vec![Route::new(method, path, move |_| {
        Answer::new(200, body.clone())
    })])
}

/// The Owner keeps the key of the search provider and connects its account, says that it is the one, and takes this
/// machine's own addresses off the floor for the page that stands on one.
fn connect(home: &Home) {
    let account = pack_web_access::provider_account_id("tavily");
    let login = home.keeps_login(account, "api.tavily.com", "web.search", true, KEY);
    let connected = json!({"provider": "tavily", "login": login});
    home.owner("web.provider.connect", connected);
    home.set("web.search.provider", json!({"Text": "tavily"}));
    let mut floor = home.setting("web.destinations.floor");
    let refused = floor.as_array_mut().expect("the floor's addresses");
    refused.retain(|entry| entry != "127.0.0.0/8");
    home.set("web.destinations.floor", tagged(&floor));
}

/// What an ask tells the model of its looks at the web so far: each verb and its whole answer.
fn seen(ask: &str) -> Vec<(&str, Value)> {
    ask.lines()
        .filter_map(|line| {
            line.strip_prefix("OBSERVED: web.")?
                .split_once(" is done: ")
        })
        .map(|(verb, answer)| (verb, serde_json::from_str(answer).expect("a whole answer")))
        .collect()
}

#[test]
fn a_native_seat_searches_the_web_and_reads_a_page_as_tools() {
    let hit = json!({
        "title": "Night herons", "url": "https://herons.example.org/roost",
        "content": "in the willows",
    });
    let found = json!({"results": [hit], "usage": {"credits": 2}});
    let tavily = answers("POST", "/search", found.to_string());
    let page = format!(
        "<html><head><title>Herons</title></head><body><article><p>{}</p></article></body></html>",
        HERONRY.repeat(4)
    );
    let web = answers("GET", "/heron", page);
    let reach = [("api.tavily.com", &tavily), ("pages.example.com", &web)];
    let seat = NativeSeat::open(serves, "web", "web.search web.fetch", &reach);
    connect(&seat.home);

    let search = json!({"op": "web.search", "query": "where do night herons roost"});
    let fetch = json!({"op": "web.fetch", "address": "http://pages.example.com/heron"});
    // The same question again is a look of its own.
    let told = seat.turn(&[search.clone(), fetch, search]);

    let hits = json!({
        "provider": "tavily", "cost_millionths": 16_000,
        "hits": [{
            "title": "Night herons", "address": "https://herons.example.org/roost",
            "snippet": "in the willows",
        }],
    });
    let [first, second, third] = [0, 1, 2].map(|look| seen(&told[look]));
    assert_eq!(first, [("search", hits.clone())]);
    let [searched, (verb, page)] = &second[..] else {
        panic!("both looks: {second:?}")
    };
    assert_eq!((searched, *verb), (&first[0], "fetch"));
    shows!(page, {"title": "Herons", "address": "http://pages.example.com/heron"});
    let text = page["text"].as_str().expect("the page's text");
    assert!(text.contains("The grey heronry by the weir"), "{text}");
    assert_eq!(third[..2], second[..]);
    assert_eq!(third[2..], [("search", hits)]);

    let bearer = format!("Bearer {KEY}");
    let asked = tavily.seen();
    let logins = asked.iter().map(|ask| ask.header("authorization"));
    assert_eq!(logins.collect::<Vec<_>>(), [Some(bearer.as_str()); 2]);
    assert_eq!(web.seen().len(), 1);
}
