//! `web` at the door of the real program: the Owner installs it and connects the keys of two search providers; a
//! member searches at the one his Setting names and reads a page. `run --reach` leads the names to stand-ins here.
use proofs_host::program::{Home, fed, plain, tagged, text, word};
use proofs_host::{Answer, Route, Service};
use serde_json::{Value, json};

const TAVILY: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost", "content": "in the willows"}], "usage": {"credits": 2}}"#;
const EXA: &str = r#"{"results": [{"title": "Heron roosts", "url": "https://birds.example.org/herons", "highlights": ["in the alders", "by the mill"]}], "costDollars": {"total": 0.007}}"#;

fn answers(method: &str, path: &str, body: String) -> Service {
    Service::start(vec![Route::new(method, path, move |_| {
        Answer::new(200, body.clone())
    })])
}

/// The Owner keeps a provider's key, sent as `placement` says, and connects the account it opens.
fn connect(home: &Home, provider: &str, host: &str, placement: Value, key: &str) {
    let binding = json!({"account": pack_web_access::provider_account_id(provider), "destination": {"host": host, "subdomains": false}, "purpose": "web.search"});
    let put = json!({"bindings": [binding], "placement": placement, "paid": true}).to_string();
    let kept = proofs_host::program::said(fed(
        home.program()
            .args(["call", "secret.put", &put, "--stdin", "value"]),
        key.as_bytes(),
    ));
    let kept: Value = serde_json::from_str(&kept).unwrap();
    home.owner(
        "web.provider.connect",
        json!({"provider": provider, "login": kept["output"]["secret"]}),
    );
}

#[test]
fn a_member_searches_at_tavily_then_at_exa_and_reads_a_page() {
    let (tavily, exa) = (
        answers("POST", "/search", TAVILY.into()),
        answers("POST", "/search", EXA.into()),
    );
    let words = "The grey heronry by the weir is counted each spring by the people of the village, before the sun is over the alders. ".repeat(4);
    let web = answers(
        "GET",
        "/heron",
        format!(
            "<html><head><title>Herons</title></head><body><article><p>{words}</p></article></body></html>"
        ),
    );
    let reach = [
        ("api.tavily.com", &tavily),
        ("api.exa.ai", &exa),
        ("pages.example.com", &web),
    ]
    .map(|(name, at)| format!("{name}={}", at.address()));
    let mut home = Home::with_flags(
        &["web"],
        &[
            "--reach", &reach[0], "--reach", &reach[1], "--reach", &reach[2],
        ],
    );
    connect(
        &home,
        "tavily",
        "api.tavily.com",
        json!("BearerHeader"),
        "made-up-tavily-key",
    );
    connect(
        &home,
        "exa",
        "api.exa.ai",
        json!({"Header": "x-api-key"}),
        "made-up-exa-key",
    );
    let mia = home.seat("mia");
    let search = json!({"query": "where do night herons roost"});
    assert_eq!(
        word(&home.call_as(&mia, &home.place, "web.search", search.clone())),
        "grant.missing_power"
    );
    assert!(tavily.seen().is_empty());
    home.member(&mia);

    let found = home.by(&mia, "web.search", search.clone());
    let hit = json!({"title": "Night herons", "address": "https://herons.example.org/roost", "snippet": "in the willows"});
    assert_eq!(
        found,
        json!({"provider": "tavily", "hits": [hit], "cost_millionths": 16_000})
    );
    home.set("web.search.provider", json!({"Text": "exa"}));
    let found = home.by(&mia, "web.search", search);
    assert_eq!(
        (&found["provider"], &found["hits"][0]["snippet"]),
        (&json!("exa"), &json!("in the alders by the mill"))
    );
    for (service, host, header, key) in [
        (
            &tavily,
            "api.tavily.com",
            "authorization",
            "Bearer made-up-tavily-key",
        ),
        (&exa, "api.exa.ai", "x-api-key", "made-up-exa-key"),
    ] {
        let [asked] = &service.seen()[..] else {
            panic!("one request at {host}")
        };
        assert_eq!(
            (asked.header("host"), asked.header(header)),
            (Some(host), Some(key))
        );
    }

    // This machine's own addresses are behind the floor, also for a name the Owner reaches, until he takes them off it.
    let fetch = json!({"address": "http://pages.example.com/heron"});
    assert_eq!(
        word(&home.call_as(&mia, &home.place, "web.fetch", fetch.clone())),
        "web.destination_refused"
    );
    assert!(web.seen().is_empty());
    let floor = plain(&home.owner("setting.read", json!("web.destinations.floor"))["value"]);
    let without: Vec<&Value> = floor
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| *entry != "127.0.0.0/8")
        .collect();
    home.set("web.destinations.floor", tagged(&json!(without)));
    let page = home.by(&mia, "web.fetch", fetch);
    assert!(
        page["title"] == "Herons" && text(&page["text"]).contains("The grey heronry"),
        "{page}"
    );
    home.stop();
    for key in ["made-up-tavily-key", "made-up-exa-key"] {
        assert!(!home.machine.a_stored_row_holds(key.as_bytes()));
    }
}
