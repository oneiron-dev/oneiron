//! The shared forms of a named send (row named-send-and-reply-contract), as a pack and a host read
//! them: an Owner's entry of `<wire>.servers` read strictly into an endpoint and written back as
//! its one map; the path of a request under the endpoint's base; the digest of one entry, whatever
//! its siblings; refusals that end in their own word and repeat nothing they were handed; and the
//! named frame, which reads back as itself, never as a legacy request, and no legacy request as it.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame, Price, Quote, Reported, Transport, Usage, words,
};
use core_pack_api::rows::form;
use core_pack_api::{LoginUse, RequestFrame};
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

/// An HTTPS entry reads as its authority with the effective port, the bare name TLS verifies and
/// its base; the default port and a trailing slash, written or not, read as one endpoint.
#[test]
fn an_https_entry_reads_its_authority_effective_port_and_bare_server_name() {
    let nested = read(&[
        ("url", "https://box.example:9443/infer/v1"),
        ("transport", "sse"),
    ]);
    assert_eq!(
        fields(&nested),
        ("box.example:9443", "box.example", 9443, true, "/infer/v1")
    );
    let rest = (
        nested.transport,
        nested.login,
        nested.account,
        nested.usage_url,
    );
    assert_eq!(rest, (Transport::Sse, None, None, None));
    let root = read(&[("url", "https://box.example"), ("transport", "json")]);
    assert_eq!(
        fields(&root),
        ("box.example:443", "box.example", 443, true, "")
    );
    for same in [
        "https://box.example/",
        "https://box.example:443",
        "https://box.example:443/",
    ] {
        let endpoint = read(&[("url", same), ("transport", "json")]);
        assert_eq!(
            endpoint, root,
            "{same} is the same endpoint, digest and all"
        );
    }
    let literal = read(&[
        ("url", "https://[2001:db8::1]:8443/v1/"),
        ("transport", "json"),
    ]);
    let bare = ("[2001:db8::1]:8443", "2001:db8::1", 8443, true, "/v1");
    assert_eq!(fields(&literal), bare);
}

/// Plain `http` reaches a literal loopback address alone, an IPv6 one in brackets; any other host
/// over it, and any other scheme, is refused.
#[test]
fn plain_http_reaches_a_literal_loopback_address_alone() {
    let v6 = read(&[("url", "http://[::1]:8080/v1"), ("transport", "sse")]);
    assert_eq!(fields(&v6), ("[::1]:8080", "::1", 8080, false, "/v1"));
    let v6_default = read(&[("url", "http://[::1]"), ("transport", "sse")]);
    assert_eq!(fields(&v6_default), ("[::1]:80", "::1", 80, false, ""));
    let v4 = read(&[("url", "http://127.0.0.1"), ("transport", "json")]);
    assert_eq!(fields(&v4), ("127.0.0.1:80", "127.0.0.1", 80, false, ""));
    let other = read(&[("url", "http://127.8.9.10:9000/"), ("transport", "json")]);
    assert_eq!(
        fields(&other),
        ("127.8.9.10:9000", "127.8.9.10", 9000, false, "")
    );
    let elsewhere = [
        "http://box.example",
        "http://localhost:8080",
        "http://10.0.0.1",
        "http://[2001:db8::1]",
        "ftp://box.example",
        "HTTPS://box.example",
        "https:box.example",
        "https:/box.example",
        "//box.example",
        "box.example",
        "",
    ];
    for url in elsewhere {
        assert_eq!(url_word(url), words::SCHEME, "{url:?}");
    }
}

/// An entry is written back as its one map, the URL its canonical way, and that map reads back as
/// the same endpoint; the handles and the usage URL are kept when the entry names them.
#[test]
fn an_entry_is_written_back_as_its_one_map_and_reads_back_the_same() {
    let (login, account) = (id("a login").to_hex(), id("an account").to_hex());
    let named = [("login", login.as_str()), ("account", account.as_str())];
    let full = read(&[
        ("url", "https://box.example:443/infer/v1/"),
        ("transport", "sse"),
        named[0],
        named[1],
        ("usage_url", "https://box.example/usage/"),
    ]);
    let kept = (full.login, full.account, full.usage_url.as_deref());
    assert_eq!(
        kept,
        (
            Some(id("a login")),
            Some(id("an account")),
            Some("https://box.example/usage")
        )
    );
    let canonical = entry(&[
        ("url", "https://box.example/infer/v1"),
        ("transport", "sse"),
        named[0],
        named[1],
        ("usage_url", "https://box.example/usage"),
    ]);
    assert_eq!(
        full.value(),
        canonical,
        "no default port, no trailing slash"
    );
    let plain = read(&[("url", "http://[::1]:8080"), ("transport", "json")]);
    assert_eq!(
        plain.value(),
        entry(&[("url", "http://[::1]:8080"), ("transport", "json")])
    );
    let literal = read(&[("url", "https://[2001:db8::1]"), ("transport", "json")]);
    let root = read(&[("url", "https://box.example/"), ("transport", "json")]);
    assert_eq!(
        root.value(),
        entry(&[("url", "https://box.example"), ("transport", "json")])
    );
    for endpoint in [full, plain, literal, root] {
        assert_eq!(Endpoint::parse(&endpoint.value()), Ok(endpoint));
    }
}

/// A request's path is the base, then a plain suffix: a root base gives the suffix itself, a nested
/// one joins it with one slash; a suffix that is not plain is refused with a URL's words.
#[test]
fn a_path_joins_a_root_or_a_nested_base_with_one_slash_and_no_dot_segment() {
    let root = read(&[("url", "https://box.example"), ("transport", "json")]);
    let nested = read(&[
        ("url", "https://box.example/infer/v1/"),
        ("transport", "json"),
    ]);
    assert_eq!(
        root.path("/v1/chat/completions").as_deref(),
        Ok("/v1/chat/completions")
    );
    assert_eq!(
        nested.path("/chat/completions").as_deref(),
        Ok("/infer/v1/chat/completions")
    );
    assert_eq!(root.path("/").as_deref(), Ok("/"));
    assert_eq!(nested.path("/").as_deref(), Ok("/infer/v1/"));
    assert_eq!(nested.path("/models/").as_deref(), Ok("/infer/v1/models/"));
    let refused = [
        ("chat".to_string(), words::PATH),
        (String::new(), words::PATH),
        ("//".to_string(), words::PATH),
        ("/models//".to_string(), words::PATH),
        (format!("//{SECRET}"), words::PATH),
        (format!("/v1//{SECRET}"), words::PATH),
        (format!("/v1/../{SECRET}"), words::PATH),
        (format!("/./{SECRET}"), words::PATH),
        (format!("/%2e%2e/{SECRET}"), words::PATH),
        (format!("/{SECRET} x"), words::PATH),
        (format!("/{SECRET}\\x"), words::PATH),
        (format!("/v1?key={SECRET}"), words::QUERY_OR_FRAGMENT),
        (format!("/v1#{SECRET}"), words::QUERY_OR_FRAGMENT),
        (format!("/v1/{SECRET}\r\n"), words::CONTROL),
    ];
    for (suffix, word) in refused {
        assert_eq!(word_of(nested.path(&suffix)), word, "{suffix:?}");
    }
}

/// The digest is of the one entry: the same entry beside other siblings has the same digest;
/// another entry, or this one with another base, port, transport, handle or usage URL, has
/// another.
#[test]
fn the_digest_is_of_the_one_entry_whatever_its_siblings() {
    let a = entry(&[("url", "https://a.example/v1"), ("transport", "json")]);
    let b = entry(&[("url", "https://b.example/v1"), ("transport", "json")]);
    let c = entry(&[("url", "https://c.example"), ("transport", "sse")]);
    let one = Value::Map(BTreeMap::from([
        ("a".to_string(), a.clone()),
        ("b".to_string(), b),
    ]));
    let other = Value::Map(BTreeMap::from([("a".to_string(), a), ("c".to_string(), c)]));
    let digest = |servers: &Value, name: &str| {
        let entry = &servers.as_map().expect("a map of servers")[name];
        Endpoint::parse(entry).expect("an entry").digest
    };
    assert_eq!(
        digest(&one, "a"),
        digest(&other, "a"),
        "a sibling changes no other entry's digest"
    );
    assert_ne!(digest(&one, "a"), digest(&one, "b"));
    let (login, account) = (id("a login").to_hex(), id("an account").to_hex());
    let (other_login, other_account) =
        (id("another login").to_hex(), id("another account").to_hex());
    let base = [
        ("url", "https://box.example:9443/infer/v1"),
        ("transport", "json"),
        ("login", login.as_str()),
        ("account", account.as_str()),
        ("usage_url", "https://box.example/usage"),
    ];
    let digest = read(&base).digest;
    let changes = [
        ("url", "https://box.example:9443/infer/v2"),
        ("url", "https://box.example:9443"),
        ("url", "https://box.example:9444/infer/v1"),
        ("url", "https://box.example/infer/v1"),
        ("transport", "sse"),
        ("login", other_login.as_str()),
        ("account", other_account.as_str()),
        ("usage_url", "https://box.example/usage/today"),
    ];
    for (key, text) in changes {
        assert_ne!(
            read(&with(&base, key, text)).digest,
            digest,
            "{key}: {text}"
        );
    }
    let bare = read(&[
        ("url", "https://box.example:9443/infer/v1"),
        ("transport", "json"),
    ]);
    assert_ne!(
        bare.digest, digest,
        "the handles and the usage URL are in the digest"
    );
    assert_eq!(read(&base).digest, digest, "and it is the same each time");
}

/// A URL with a user, a query, a fragment, a dot, encoded or empty segment, or a control character
/// is refused with its own word, and the refusal repeats nothing of it.
#[test]
fn a_url_with_a_user_a_query_a_fragment_a_bad_segment_or_a_control_is_refused_unrepeated() {
    let refused = [
        (
            format!("https://user:{SECRET}@box.example/v1"),
            words::USERINFO,
        ),
        (format!("https://{SECRET}@box.example"), words::USERINFO),
        (
            format!("https://box.example/v1?key={SECRET}"),
            words::QUERY_OR_FRAGMENT,
        ),
        (
            format!("https://box.example/v1#{SECRET}"),
            words::QUERY_OR_FRAGMENT,
        ),
        (format!("https://box.example/v1/../{SECRET}"), words::PATH),
        (format!("https://box.example/./{SECRET}"), words::PATH),
        (format!("https://box.example/%2e%2e/{SECRET}"), words::PATH),
        (format!("https://box.example/{SECRET}%2Fadmin"), words::PATH),
        (format!("https://box.example/v1//{SECRET}"), words::PATH),
        (format!("https://box.example/{SECRET}\n"), words::CONTROL),
        (format!("https://box.example/\t{SECRET}"), words::CONTROL),
        (
            format!("https://box.example/{SECRET}\u{7f}"),
            words::CONTROL,
        ),
        (
            format!("https://box.example/{SECRET}\u{85}"),
            words::CONTROL,
        ),
        (format!("https://box.example:{SECRET}/v1"), words::AUTHORITY),
    ];
    for (url, word) in refused {
        assert_eq!(url_word(&url), word, "{url:?}");
    }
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

/// A named frame reads back as itself; it is no legacy request, and no legacy request is one.
#[test]
fn a_named_frame_reads_back_and_is_never_a_legacy_request() {
    let named = frame();
    assert_eq!(Frame::read(&named.encode()), Ok(named.clone()));
    let legacy = named.request.clone();
    assert_eq!(
        RequestFrame::read(&legacy.encode()),
        Some(legacy.clone()),
        "read as before"
    );
    assert_eq!(
        RequestFrame::read(&named.encode()),
        None,
        "a named frame is no legacy request"
    );
    assert_eq!(
        word_of(Frame::read(&legacy.encode())),
        words::FRAME,
        "a request is no named frame"
    );
    let untagged = form::encode(&named).expect("a frame is plain data");
    assert_eq!(
        word_of(Frame::read(&untagged)),
        words::FRAME,
        "nor its stored form without the tag"
    );
}

/// A login is still a pair of handles and a destination in the old request form. Putting
/// that request in a named frame changes neither its bytes nor the opaque payload.
#[test]
fn a_request_with_login_keeps_its_legacy_form_inside_a_frame() {
    #[derive(serde::Serialize)]
    struct Legacy<'a> {
        host: &'a str,
        method: &'a str,
        path: &'a str,
        query: &'a [(String, String)],
        headers: &'a [(String, String)],
        #[serde(with = "form::bytes")]
        body: &'a [u8],
        login: &'a Option<LoginUse>,
    }
    let mut named = frame();
    let request = &mut named.request;
    request.login = Some(LoginUse {
        login: id("login"),
        account: id("account"),
        destination: Destination {
            host: request.host.clone(),
            subdomains: false,
        },
    });
    request.query.push(("format".into(), "plain".into()));
    request.body = vec![0, 0xff, 1];
    let legacy = form::encode(&Legacy {
        host: &request.host,
        method: &request.method,
        path: &request.path,
        query: &request.query,
        headers: &request.headers,
        body: &request.body,
        login: &request.login,
    })
    .expect("the legacy request has a form");
    assert_eq!(request.encode(), legacy);
    assert_eq!(word_of(Frame::read(&legacy)), words::FRAME);
    let decoded = Frame::read(&named.encode()).expect("tagged frame");
    assert_eq!(decoded, named);
    assert_eq!(decoded.request.encode(), legacy);
}

/// Bytes that are not one named frame exactly (none, the tag alone, cut, longer, another tag or
/// form version, opaque bytes) are refused, and the refusal repeats none of them.
#[test]
fn bytes_that_are_not_one_named_frame_exactly_are_refused_unrepeated() {
    let bytes = frame().encode();
    let tag = b"\0named-frame.1\0";
    assert!(bytes.starts_with(tag), "a named frame starts with its tag");
    let changed = |at: usize, to: u8| {
        let mut changed = bytes.clone();
        changed[at] = to;
        changed
    };
    let refused = [
        Vec::new(),
        tag.to_vec(),
        [tag.as_slice(), &frame().request.encode()].concat(),
        bytes[..bytes.len() - 1].to_vec(),
        bytes[..bytes.len() / 2].to_vec(),
        [bytes.as_slice(), &[0]].concat(),
        changed(1, b'N'),
        changed(tag.len(), 2),
        SECRET.as_bytes().to_vec(),
        vec![1, 0, 0],
    ];
    for bad in refused {
        assert_eq!(word_of(Frame::read(&bad)), words::FRAME, "{bad:?}");
    }
}

/// A legacy request is written byte for byte as before the named forms: the form's version, then
/// its seven fields by name, the look-up it does not carry left out; pinned here.
#[test]
fn a_legacy_request_is_written_byte_for_byte_as_before() {
    let request = RequestFrame {
        host: "a.example".into(),
        method: "POST".into(),
        path: "/v1".into(),
        body: b"x".to_vec(),
        ..RequestFrame::default()
    };
    let pinned = concat!(
        "0187",
        "a4626f6479c40178",
        "a4686f7374a9612e6578616d706c65",
        "a470617468a32f7631",
        "a56c6f67696ec0",
        "a5717565727990",
        "a66d6574686f64a4504f5354",
        "a76865616465727390",
    );
    assert_eq!(hex::encode(&request.encode()), pinned);
    assert_eq!(RequestFrame::read(&request.encode()), Some(request));
}

#[test]
fn no_report_is_distinct_from_zero_usage_or_a_zero_price() {
    let absent = Reported::default();
    assert_eq!(Finished::default().reported, absent);
    assert_eq!(absent.usage, None);
    assert_eq!(absent.price, None);
    let zero = Usage {
        input_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        output_tokens: 0,
        reasoning_tokens: 0,
    };
    assert_eq!(Usage::default(), zero);
    let stored = |usage, price| form::encode(&Reported { usage, price }).expect("a report");
    let missing = form::encode(&absent).expect("an empty report");
    assert_ne!(missing, stored(Some(zero), None));
    assert_ne!(missing, stored(None, Some(price(0))));
}

fn price(amount: u64) -> Price {
    Price {
        amount,
        unit: Name::new("model.unit.micro_usd"),
    }
}

#[test]
fn a_finished_answer_round_trips_usage_and_price_independently() {
    let counts = Usage {
        input_tokens: 80,
        cache_read_tokens: 30,
        cache_write_tokens: 10,
        output_tokens: 19,
        reasoning_tokens: 7,
    };
    for (usage, price) in [
        (None, None),
        (Some(Usage::default()), None),
        (None, Some(price(0))),
        (None, Some(price(41))),
        (Some(counts), None),
        (Some(counts), Some(price(53))),
    ] {
        let finished = Finished {
            answer: vec![0, 0xff, 1],
            reported: Reported { usage, price },
        };
        let stored = form::encode(&finished).expect("a finished answer has a form");
        let decoded: Finished = form::decode(&stored).expect("the form reads back");
        assert_eq!(decoded, finished);
    }
}
