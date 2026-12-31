//! The shared forms of a named send (row named-send-and-reply-contract), as a pack and a host read
//! them: an Owner's entry of `<wire>.servers` read strictly into an endpoint and written back as
//! its one map; the path of a request under the endpoint's base; the digest of one entry, whatever
//! its siblings; refusals that end in their own word and repeat nothing they were handed; and the
//! named frame, which reads back as itself, never as a legacy request, and no legacy request as it.

use core_pack_api::RequestFrame;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Frame, Price, Quote, words};
use std::collections::BTreeMap;
use std::fmt::Debug;

/// A token a careless Owner wrote into an entry, or a body into a path: no refusal repeats it.
const SECRET: &str = "sk-made-up-0123456789";

fn id(what: &str) -> Id {
    Id::of(Purpose::new("test.named_frame"), &[what.as_bytes()])
}

/// An entry of `<wire>.servers`: texts under their keys.
fn entry(pairs: &[(&str, &str)]) -> Value {
    let texts = pairs
        .iter()
        .map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
    Value::Map(texts.collect())
}

fn read(pairs: &[(&str, &str)]) -> Endpoint {
    Endpoint::parse(&entry(pairs)).expect("a well-formed entry reads")
}

/// The entry with `key` set to `text`, the others as they were.
fn with<'a>(pairs: &[(&'a str, &'a str)], key: &'a str, text: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut changed: Vec<_> = pairs
        .iter()
        .copied()
        .filter(|(other, _)| *other != key)
        .collect();
    changed.push((key, text));
    changed
}

/// The authority, the name TLS verifies, the effective port, TLS, and the base.
fn fields(endpoint: &Endpoint) -> (&str, &str, u16, bool, &str) {
    let Endpoint {
        host,
        server_name,
        port,
        tls,
        base,
        ..
    } = endpoint;
    (host, server_name, *port, *tls, base)
}

/// The word a refusal ends in, once it is clear that nothing of it repeats [`SECRET`].
fn word_of<T: Debug>(refused: Result<T, Refusal>) -> Name {
    let refusal = refused.expect_err("refused");
    let shown = format!("{refusal} {refusal:?}");
    assert!(
        !shown.contains(SECRET),
        "a refusal repeats what it was handed: {shown}"
    );
    refusal.word
}

/// The word of the refusal of an entry with this URL and a transport.
fn url_word(url: &str) -> Name {
    word_of(Endpoint::parse(&entry(&[
        ("url", url),
        ("transport", "json"),
    ])))
}

/// A host or a port that does not read, or is not written its one way, is refused: no host, a port
/// of 0, past 65535 or with a leading zero, an empty, hyphen-led or capital label, an IPv6 address
/// not in its one text, and a host a browser reads as an IPv4 address that is not one plainly.
#[test]
fn a_host_or_a_port_that_does_not_read_its_one_way_is_refused() {
    let malformed = [
        "https://",
        "https://:443",
        "https://box.example:",
        "https://box.example:0",
        "https://box.example:65536",
        "https://box.example:08443",
        "https://box.example:+443",
        "https://box.example:443:1",
        "https://box..example",
        "https://box.example.",
        "https://-box.example",
        "https://box-.example",
        "https://Box.Example",
        "https://box_1.example",
        "https://[::1",
        "https://[::1]x",
        "https://::1",
        "https://[::1]:",
        "https://[::1]:80:443",
        "http://127.1",
        "http://2130706433",
        "https://[0:0:0:0:0:0:0:1]",
        "https://[::0001]",
        "https://[::FFFF]",
        "https://[2001:db8:0:0:0:0:0:1]",
        "https://[1::2::3]",
        "https://[fe80::1%25eth0]",
        "https://[::ffff:127.0.0.1]",
        "https://1.2.3",
        "https://1.2.3.4.5",
        "https://0x7f.1",
        "https://box.0x1",
        "https://127.000.0.1",
        "https://256.0.0.1",
    ];
    for url in malformed {
        assert_eq!(url_word(url), words::AUTHORITY, "{url}");
    }
}

// Guards against a kept login going out in clear text to an internet host.
#[test]
fn plain_http_reaches_a_literal_loopback_address_alone() {
    for url in [
        "http://127.0.0.1",
        "http://127.8.9.10:9000/",
        "http://[::1]:8080/v1",
    ] {
        read(&[("url", url), ("transport", "json")]);
    }
    for url in [
        "http://box.example",
        "http://localhost:8080",
        "http://10.0.0.1",
        "http://[2001:db8::1]",
    ] {
        assert_eq!(url_word(url), words::SCHEME, "{url}");
    }
    read(&[("url", "https://box.example"), ("transport", "json")]);
}

/// One handle without the other, a handle that is not an id's hex, another transport or none, a
/// usage URL with a credential, and an entry of another shape are refused with their own words,
/// repeating nothing.
#[test]
fn a_half_pair_of_handles_another_transport_or_another_shape_is_refused_unrepeated() {
    let (login, account) = (id("a login").to_hex(), id("an account").to_hex());
    let upper = login.to_uppercase();
    let (url, json) = (("url", "https://box.example"), ("transport", "json"));
    let refused = |pairs: &[(&str, &str)]| word_of(Endpoint::parse(&entry(pairs)));
    assert_eq!(
        refused(&[url, json, ("login", &login)]),
        words::HANDLES,
        "a login, no account"
    );
    assert_eq!(
        refused(&[url, json, ("account", &account)]),
        words::HANDLES,
        "an account, no login"
    );
    assert_eq!(
        refused(&[url, json, ("login", SECRET), ("account", &account)]),
        words::HANDLES
    );
    assert_eq!(
        refused(&[url, json, ("login", &upper), ("account", &account)]),
        words::HANDLES
    );
    for transport in [SECRET, "JSON", "Sse", "", "json ", "grpc"] {
        assert_eq!(
            refused(&[url, ("transport", transport)]),
            words::TRANSPORT,
            "{transport:?}"
        );
    }
    assert_eq!(
        refused(&[url]),
        words::TRANSPORT,
        "no transport is inferred"
    );
    assert_eq!(refused(&[json]), words::SHAPE, "an entry names its URL");
    assert_eq!(
        refused(&[url, json, ("token", SECRET)]),
        words::SHAPE,
        "and no other key"
    );
    let user = format!("https://user:{SECRET}@box.example/usage");
    assert_eq!(
        refused(&[url, json, ("usage_url", &user)]),
        words::USERINFO,
        "no credential"
    );
    let query = format!("https://box.example/usage?key={SECRET}");
    assert_eq!(
        refused(&[url, json, ("usage_url", &query)]),
        words::QUERY_OR_FRAGMENT
    );
    let typed = |value: Value| word_of(Endpoint::parse(&value));
    assert_eq!(
        typed(Value::Text(SECRET.to_string())),
        words::SHAPE,
        "an entry is a map"
    );
    let number = [
        ("url", Value::Int(443)),
        ("transport", Value::Text("json".into())),
    ];
    let name = [
        ("url", Value::Text("https://box.example".into())),
        ("transport", Value::Name(Name::new("json"))),
    ];
    for pairs in [number, name] {
        let entry = pairs.map(|(key, value)| (key.to_string(), value));
        assert_eq!(
            typed(Value::Map(BTreeMap::from(entry))),
            words::SHAPE,
            "every value is text"
        );
    }
}

/// A named request, as a body builds it for one endpoint.
fn frame() -> Frame {
    let endpoint = read(&[
        ("url", "https://box.example:9443/infer/v1"),
        ("transport", "sse"),
    ]);
    let request = RequestFrame {
        host: endpoint.host.clone(),
        method: "POST".into(),
        path: endpoint.path("/chat/completions").expect("a plain path"),
        headers: vec![("content-type".into(), "application/json".into())],
        body: format!(r#"{{"stream":true,"note":"{SECRET}"}}"#).into_bytes(),
        ..RequestFrame::default()
    };
    Frame {
        key: Name::new("wire.servers"),
        name: "box".into(),
        digest: endpoint.digest,
        transport: endpoint.transport,
        request,
        quote: Quote {
            model: "made-up-model".into(),
            context_tokens: 4_096,
            max_output_tokens: 512,
        },
    }
}

fn price(amount: u64) -> Price {
    Price {
        amount,
        unit: Name::new("model.unit.micro_usd"),
    }
}

// A dot segment would send the request outside the declared base path.
#[test]
fn a_request_path_and_an_endpoint_base_have_no_dot_segment() {
    let nested = read(&[
        ("url", "https://box.example/infer/v1/"),
        ("transport", "json"),
    ]);
    assert_eq!(
        nested.path("/chat/completions").as_deref(),
        Ok("/infer/v1/chat/completions")
    );
    for suffix in ["/./elsewhere", "/v1/../elsewhere", "/v1/./elsewhere"] {
        assert_eq!(word_of(nested.path(suffix)), words::PATH, "{suffix:?}");
    }
    for url in [
        "https://box.example/./elsewhere",
        "https://box.example/v1/../elsewhere",
    ] {
        assert_eq!(url_word(url), words::PATH, "{url}");
    }
}

/// `on_device` defaults strictly to `false` (omitted in canonical `value()`), accepts `true` only
/// on canonical literal loopback (`127.0.0.1` or `::1`), changes `Endpoint::digest`, and refuses
/// non-boolean values and non-canonical hosts with `words::SHAPE` without repeating caller data.
#[test]
fn on_device_defaults_false_requires_canonical_loopback_and_affects_digest() {
    let make = |url: &str, on_device: Option<Value>| {
        let mut map = BTreeMap::from([
            ("url".to_string(), Value::Text(url.to_string())),
            ("transport".to_string(), Value::Text("json".to_string())),
        ]);
        if let Some(flag) = on_device {
            map.insert("on_device".to_string(), flag);
        }
        Value::Map(map)
    };

    for url in ["http://127.0.0.1:11434/v1", "https://api.example.com/v1"] {
        let omitted = Endpoint::parse(&make(url, None)).expect("omitted on_device reads");
        assert!(!omitted.on_device, "{url}: omitted must default to false");
        let map = omitted.value();
        assert!(
            !map.as_map().expect("map").contains_key("on_device"),
            "{url}: false on_device must be omitted from canonical value"
        );
        assert_eq!(Endpoint::parse(&map), Ok(omitted.clone()));

        let explicit_false = Endpoint::parse(&make(url, Some(Value::Bool(false))))
            .expect("explicit false on_device reads");
        assert!(!explicit_false.on_device);
        assert_eq!(explicit_false.value(), map);
        assert_eq!(explicit_false.digest, omitted.digest);
        assert_eq!(explicit_false, omitted);
    }

    for url in [
        "http://127.0.0.1:11434/v1",
        "https://127.0.0.1:11434/v1",
        "http://[::1]:11435/v1",
        "https://[::1]:11435/v1",
    ] {
        let attested = Endpoint::parse(&make(url, Some(Value::Bool(true))))
            .expect("canonical loopback accepts on_device: true");
        assert!(attested.on_device, "{url}: on_device must be true");
        let canonical = attested.value();
        assert_eq!(
            canonical.as_map().expect("map").get("on_device"),
            Some(&Value::Bool(true)),
            "{url}: canonical value must emit on_device: true"
        );
        assert_eq!(Endpoint::parse(&canonical), Ok(attested.clone()));

        let unattested = Endpoint::parse(&make(url, None)).expect("unattested loopback reads");
        assert!(!unattested.on_device);
        assert_ne!(
            attested.digest, unattested.digest,
            "{url}: on_device flag must change Endpoint::digest"
        );
    }

    let secret_host = format!("https://{SECRET}.example.com/v1");
    let secret_path = format!("https://api.example.com/{SECRET}");
    for url in [
        "https://api.example.com/v1",
        "https://localhost:11434/v1",
        "http://127.0.0.2:11434/v1",
        "https://10.0.0.1:11434/v1",
        secret_host.as_str(),
        secret_path.as_str(),
    ] {
        assert_eq!(
            word_of(Endpoint::parse(&make(url, Some(Value::Bool(true))))),
            words::SHAPE,
            "on_device: true must be refused on non-canonical host {url}"
        );
    }

    for bad_value in [
        Value::Text(SECRET.to_string()),
        Value::Text("true".to_string()),
        Value::Int(1),
        Value::List(vec![Value::Bool(true)]),
        Value::Map(BTreeMap::from([(SECRET.to_string(), Value::Bool(true))])),
    ] {
        assert_eq!(
            word_of(Endpoint::parse(&make(
                "http://127.0.0.1:11434/v1",
                Some(bad_value.clone()),
            ))),
            words::SHAPE,
            "non-boolean on_device must be refused: {bad_value:?}"
        );
    }
}
