use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, words};
use std::collections::BTreeMap;

const SECRET: &str = "sk-made-up-0123456789";

fn word_of<T: std::fmt::Debug>(result: Result<T, Refusal>) -> Name {
    let refusal = result.unwrap_err();
    assert!(!refusal.why.contains(SECRET));
    assert!(!format!("{refusal} {refusal:?}").contains(SECRET));
    refusal.word
}

fn read(pairs: &[(&str, &str)]) -> Result<Endpoint, Refusal> {
    let entries = pairs.iter().map(|&(k, v)| (k.into(), Value::Text(v.into())));
    Endpoint::parse(&Value::Map(entries.collect()))
}

fn endpoint(url: &str) -> Result<Endpoint, Refusal> {
    read(&[("url", url), ("transport", "json")])
}

fn option(url: &str, transport: &str, key: &str, value: Value) -> Result<Endpoint, Refusal> {
    Endpoint::parse(&Value::Map(BTreeMap::from([
        ("url".into(), Value::Text(url.into())),
        ("transport".into(), Value::Text(transport.into())),
        (key.into(), value),
    ])))
}

#[test]
fn socket_numbers_are_positive_u32_and_rotation_precedes_expiry() {
    let url = "https://box.example/v1";
    let fields = BTreeMap::from([
        ("rotate_ms".to_string(), Value::Int(10)),
        ("lifetime_ms".into(), Value::Int(20)),
        ("max_active".into(), Value::Int(2)),
        ("stream_lanes".into(), Value::Bool(false)),
    ]);
    let offered = |fields| option(url, "sse", "socket", Value::Map(fields));
    let with_socket = offered(fields.clone()).unwrap();
    let without = read(&[("url", url), ("transport", "sse")]).unwrap();
    assert_ne!(with_socket.digest, without.digest);
    assert_eq!(Endpoint::parse(&with_socket.value()), Ok(with_socket));
    let invalid = |key: &str, number| {
        let mut changed = fields.clone();
        changed.insert(key.into(), Value::Int(number));
        assert_eq!(word_of(offered(changed)), words::SHAPE);
    };
    for key in ["rotate_ms", "lifetime_ms", "max_active"] {
        for n in [-1, 0, i64::from(u32::MAX) + 1] {
            invalid(key, n);
        }
    }
    for rotate in [20, 21] {
        invalid("rotate_ms", rotate);
    }
}

#[test]
fn a_host_or_a_port_that_does_not_read_its_one_way_is_refused() {
    for authority in [
        "", ":443", "box.example:", "box.example:0", "box.example:65536",
        "box.example:08443", "box.example:+443", "box.example:443:1",
        "box..example", "box.example.", "-box.example", "box-.example", "Box.Example", "box_1.example",
        "[::1", "[::1]x", "::1", "[::1]:", "[::1]:80:443", "[0:0:0:0:0:0:0:1]",
        "[::0001]", "[::FFFF]", "[2001:db8:0:0:0:0:0:1]", "[1::2::3]", "[fe80::1%25eth0]",
        "[::ffff:127.0.0.1]", "1.2.3", "1.2.3.4.5", "0x7f.1", "box.0x1", "127.000.0.1", "256.0.0.1",
    ] {
        assert_eq!(word_of(endpoint(&format!("https://{authority}"))), words::AUTHORITY, "{authority}");
    }
    for url in ["http://127.1", "http://2130706433"] {
        assert_eq!(word_of(endpoint(url)), words::AUTHORITY);
    }
}

#[test]
fn plain_http_reaches_a_literal_loopback_address_alone() {
    for url in ["http://127.0.0.1", "http://127.8.9.10:9000/", "http://[::1]:8080/v1"] {
        assert!(!endpoint(url).unwrap().tls);
    }
    for url in ["http://box.example", "http://localhost:8080", "http://10.0.0.1", "http://[2001:db8::1]"] {
        assert_eq!(word_of(endpoint(url)), words::SCHEME, "{url}");
    }
    assert!(endpoint("https://box.example").unwrap().tls);
}

#[test]
fn a_half_pair_of_handles_another_transport_or_another_shape_is_refused_unrepeated() {
    let id = |s: &str| Id::of(Purpose::new("test.named_frame"), &[s.as_bytes()]).to_hex();
    let login = id("a login");
    let account = id("an account");
    let url = ("url", "https://box.example");
    let json = ("transport", "json");
    let valid = [url, json, ("login", login.as_str()), ("account", account.as_str())];
    read(&valid).unwrap();
    for key in [valid[2], valid[3]] {
        assert_eq!(word_of(read(&[url, json, key])), words::HANDLES);
    }
    for bad in [SECRET, &login.to_uppercase()] {
        assert_eq!(word_of(read(&[url, json, ("login", bad), valid[3]])), words::HANDLES);
    }
    for transport in [SECRET, "JSON", "Sse", "", "json ", "grpc"] {
        assert_eq!(word_of(read(&[url, ("transport", transport)])), words::TRANSPORT);
    }
    assert_eq!(word_of(read(&[url])), words::TRANSPORT);
    assert_eq!(word_of(read(&[json])), words::SHAPE);
    assert_eq!(word_of(read(&[url, json, ("token", SECRET)])), words::SHAPE);
    for (usage, expected) in [
        (format!("https://user:{SECRET}@box.example/usage"), words::USERINFO),
        (format!("https://box.example/usage?key={SECRET}"), words::QUERY_OR_FRAGMENT),
    ] {
        assert_eq!(word_of(read(&[url, json, ("usage_url", &usage)])), expected);
    }
    assert_eq!(word_of(Endpoint::parse(&Value::Text(SECRET.into()))), words::SHAPE);
    for (address, transport) in [
        (Value::Int(443), Value::Text("json".into())),
        (Value::Text(url.1.into()), Value::Name(Name::new("json"))),
    ] {
        let bad = Value::Map([("url".into(), address), ("transport".into(), transport)].into());
        assert_eq!(word_of(Endpoint::parse(&bad)), words::SHAPE);
    }
}

#[test]
fn a_request_path_and_an_endpoint_base_have_no_dot_segment() {
    let nested = endpoint("https://box.example/infer/v1/").unwrap();
    assert_eq!(nested.path("/chat/completions").unwrap(), "/infer/v1/chat/completions");
    for suffix in ["/./elsewhere", "/v1/../elsewhere", "/v1/./elsewhere"] {
        assert_eq!(word_of(nested.path(suffix)), words::PATH);
        assert_eq!(word_of(endpoint(&format!("https://box.example{suffix}"))), words::PATH);
    }
}

#[test]
fn on_device_defaults_false_requires_canonical_loopback_and_affects_digest() {
    let with_flag = |url: &str, value| option(url, "json", "on_device", value);
    let local = "http://127.0.0.1:11434/v1";
    let remote = "https://api.example.com/v1";
    for url in [local, remote] {
        let omitted = endpoint(url).unwrap();
        let explicit = with_flag(url, Value::Bool(false)).unwrap();
        assert!(!omitted.on_device);
        assert_eq!(explicit, omitted);
        assert_eq!(explicit.digest, omitted.digest);
        assert_eq!(explicit.value(), omitted.value());
        assert!(!omitted.value().as_map().unwrap().contains_key("on_device"));
        assert_eq!(Endpoint::parse(&omitted.value()), Ok(omitted));
    }
    for url in [local, "https://127.0.0.1:11434/v1", "http://[::1]:11435/v1", "https://[::1]:11435/v1"] {
        let attested = with_flag(url, Value::Bool(true)).unwrap();
        let plain = endpoint(url).unwrap();
        assert!(attested.on_device && !plain.on_device);
        assert_ne!(attested.digest, plain.digest);
        let map = attested.value();
        assert_eq!(map.as_map().unwrap()["on_device"], Value::Bool(true));
        assert_eq!(Endpoint::parse(&map), Ok(attested));
    }
    for url in [
        remote, "https://localhost:11434/v1", "http://127.0.0.2:11434/v1", "https://10.0.0.1:11434/v1",
        &format!("https://{SECRET}.example.com/v1"), &format!("https://api.example.com/{SECRET}"),
    ] {
        assert_eq!(word_of(with_flag(url, Value::Bool(true))), words::SHAPE);
    }
    for invalid in [
        Value::Text(SECRET.into()), Value::Text("true".into()), Value::Int(1),
        Value::List(vec![Value::Bool(true)]), Value::Map([(SECRET.into(), Value::Bool(true))].into()),
    ] {
        assert_eq!(word_of(with_flag(local, invalid)), words::SHAPE);
    }
}
