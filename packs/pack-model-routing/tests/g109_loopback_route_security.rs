//! G109. A wire can relay private speech only under the Owner's live loopback attestation.

#[path = "../../test_model.rs"]
pub mod model;

use Locality::{OnDevice, ThirdParty};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::{Place, level};
use forms_model_call::{
    WIRE_CHAT_PACK, WIRE_CHAT_SERVERS_KEY as SERVERS, is_literal_loopback_endpoint, may_hand_to_model,
    served_on_this_machine_only,
};
use pack_model_routing::forms::{
    Bind, CallKind::Generate, FailureClass, Locality, LoginHandle, OffersAsked, OffersShown, PassedOver, Provider,
    RowsChanged, Unable, route_name_of,
};
use pack_model_routing::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault, models::id, refused};
use std::collections::BTreeMap;

const V4: &str = "127.0.0.1:11434";
const V6: &str = "[::1]:11435";
const URL: &str = "http://127.0.0.1:11434/v1";

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn vault() -> Vault {
    let mut wire = model::slot(WIRE_CHAT_PACK, Generate, &["wire-no-host"], false, |_, _, _| {
        panic!("model.offers must never send")
    })
    .keeping_answers();
    let empty = Value::Map(BTreeMap::new());
    let key = KeyDecl::new(SERVERS, empty.clone(), empty, CompareRule::NotComparable);
    wire.declaration.keys.push(key.at(&[PlaceKind::Vault]).risky());
    let d = wire.declaration.clone();
    let build = Build::default().with_pack(declaration(), body()).with_pack(d.clone(), wire);
    let mut v = Vault::open(build);
    v.install(&declaration());
    v.install(&d);
    v
}

fn server(url: &str, transport: &str, login: Option<LoginHandle>, flag: Option<Value>) -> Value {
    let mut map =
        BTreeMap::from([("url".into(), Value::Text(url.into())), ("transport".into(), Value::Text(transport.into()))]);
    if let Some(handle) = login {
        map.insert("login".into(), Value::Text(handle.login.to_hex()));
        map.insert("account".into(), Value::Text(handle.account.to_hex()));
    }
    if let Some(flag) = flag {
        map.insert("on_device".into(), flag);
    }
    Value::Map(map)
}

fn local(url: &str) -> Value {
    server(url, "json", None, Some(Value::Bool(true)))
}

fn servers<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Map(entries.into_iter().map(|(n, v)| (n.to_owned(), v)).collect())
}

fn relay(name: &str, host: &str) -> Provider {
    Provider { name: name.into(), locality: Locality::OwnServer, ..model::provider(WIRE_CHAT_PACK, Some(host)) }
}

fn add(v: &mut Vault, p: Provider) -> String {
    let name = &p.name;
    let m = model::model(&format!("family/{name}"), Generate);
    let o = model::offer(&format!("offer-{name}"), name, &m, &format!("wire-{name}"));
    model::put(v, home(), verbs::PROVIDER_PUT, &p);
    model::put(v, home(), verbs::MODEL_PUT, &m);
    model::put(v, home(), verbs::OFFER_PUT, &o);
    o.name
}

fn ask() -> OffersAsked {
    OffersAsked { bind: Bind::Purpose("extraction".into()), kind: Generate }
}

fn bind(v: &mut Vault, names: &[&str]) {
    let role = Value::List(names.iter().map(|s| Value::Text(s.to_string())).collect());
    v.put_setting(keys::ROLES, Value::Map(BTreeMap::from([("extraction".into(), role)])));
}

fn check(shown: OffersShown, expected: &[Locality]) {
    let localities = shown.able.iter().map(|o| o.locality).collect::<Vec<_>>();
    assert_eq!(localities, expected, "{shown:?}");
    let here = served_on_this_machine_only(&shown);
    assert_eq!(here, !expected.is_empty() && expected.iter().all(|l| *l == OnDevice));
    assert!(may_hand_to_model(level::PUBLIC, here));
    for band in [level::PRIVATE, level::UNSTAMPED] {
        assert_eq!(may_hand_to_model(band, here), here);
    }
    for band in (level::UNSTAMPED + 1)..=u8::MAX {
        assert!(!may_hand_to_model(band, here), "{band}");
    }
}

fn expect(v: &mut Vault, expected: &[Locality]) {
    check(v.owner(verbs::OFFERS, &ask(), home()), expected);
}

fn blocked(v: &mut Vault, offer: &str) {
    bind(v, &[offer]);
    expect(v, &[ThirdParty]);
    let mut forced = ask();
    forced.bind = forced.bind.on_device();
    let direct: OffersShown = v.owner(verbs::OFFERS, &forced, home());
    v.put_setting(keys::LOCAL_ONLY, Value::List(vec![Value::Text("extraction".into())]));
    for shown in [direct, v.owner(verbs::OFFERS, &ask(), home())] {
        let why = Unable::Failed(FailureClass::RouteRefused);
        assert_eq!(shown.unable, [PassedOver { offer: offer.into(), why }]);
        check(shown, &[]);
    }
    v.clear_setting(keys::LOCAL_ONLY);
}

#[test]
fn loopback_relay_without_on_device_flag_stays_third_party_and_blocks_private_words() {
    let mut v = vault();
    for (name, host, flag) in [
        ("relay-v4", "127.0.0.1:18100", None),
        ("relay-v6", "[::1]:18101", None),
        ("relay-false", "127.0.0.1:18102", Some(Value::Bool(false))),
        ("relay-malformed", "127.0.0.1:18103", Some(Value::Text("true".into()))),
    ] {
        let entry = server(&format!("http://{host}/v1"), "json", None, flag);
        v.put_setting(SERVERS, servers([(name, entry)]));
        let offer = add(&mut v, relay(name, host));
        blocked(&mut v, &offer);
    }
}

#[test]
fn only_the_owner_can_attest_and_clearing_revokes_immediately() {
    let mut v = vault();
    let member = v.let_in("member", Some(home()));
    let login = LoginHandle { login: id("login"), account: id("account") };
    let entries = servers([
        ("v4", local(URL)),
        ("v6", server("http://[::1]:11435/v1", "sse", Some(login), Some(Value::Bool(true)))),
        ("root", local("http://127.0.0.1:11436")),
    ]);
    refused(v.set(Some(member.key), SERVERS, entries.clone()));
    let v4 = add(&mut v, relay("v4", V4));
    let mut p = relay("v6", V6);
    p.base_path = "/v1/".into();
    p.login = Some(login);
    let v6 = add(&mut v, p);
    bind(&mut v, &[&v4, &v6]);
    expect(&mut v, &[ThirdParty; 2]);
    let root = add(&mut v, Provider { base_path: "/".into(), ..relay("root", "127.0.0.1:11436") });
    bind(&mut v, &[&v4, &v6, &root]);
    v.put_setting(SERVERS, entries);
    expect(&mut v, &[OnDevice; 3]);
    check(v.done_by(Some(member.key), verbs::OFFERS, &ask(), home()), &[OnDevice; 3]);
    v.clear_setting(SERVERS);
    expect(&mut v, &[ThirdParty; 3]);
}

#[test]
fn an_override_needs_its_own_attestation() {
    let mut v = vault();
    let offer = add(&mut v, relay("relay", V4));
    let route = route_name_of(&offer);
    assert!(!route.is_empty());
    bind(&mut v, &[&offer]);
    v.put_setting(SERVERS, servers([("relay", local(URL))]));
    expect(&mut v, &[OnDevice]);
    for (flag, expected) in
        [(None, ThirdParty), (Some(Value::Bool(false)), ThirdParty), (Some(Value::Bool(true)), OnDevice)]
    {
        let entry = server(URL, "json", None, flag);
        v.put_setting(SERVERS, servers([("relay", local(URL)), (&route, entry)]));
        expect(&mut v, &[expected]);
    }
}

#[test]
fn every_offer_needs_the_attested_wire_and_endpoint() {
    let mut v = vault();
    let local_offer = add(&mut v, relay("local", V4));
    let cloud = add(&mut v, relay("cloud", "cloud.example.com:443"));
    let absent = add(&mut v, relay("absent", "127.0.0.1:11439"));
    let rogue = add(&mut v, Provider { filler: Name::new("rogue_wire"), ..relay("rogue", V4) });
    v.put_setting(
        SERVERS,
        servers([
            ("local", local(URL)),
            ("rogue", local(URL)),
            ("cloud", server("https://cloud.example.com:443/v1", "json", None, None)),
        ]),
    );
    for other in [cloud, absent, rogue] {
        bind(&mut v, &[&local_offer, &other]);
        expect(&mut v, &[OnDevice, ThirdParty]);
    }
    let mut none = Vault::open(Build::default().with_pack(declaration(), body()));
    none.install(&declaration());
    let offer = add(&mut none, relay("no-wire", V4));
    bind(&mut none, &[&offer]);
    expect(&mut none, &[ThirdParty]);
}

#[test]
fn localhost_lan_zero_addr_and_cloud_hosts_are_refused_for_private_words() {
    for endpoint in [
        "localhost:11434",
        "localhost",
        "LOCALHOST:11434",
        "localhost.:11434",
        "127.0.0.2:11434",
        "127.0.1.1:11434",
        "0.0.0.0:11434",
        "[::]:11434",
        "10.0.0.5:11434",
        "172.16.0.5:11434",
        "192.168.1.5:11434",
        "169.254.169.254:80",
        "api.example.com:443",
        "[::ffff:127.0.0.1]:11434",
        "[0:0:0:0:0:0:0:1]:11434",
        "127.0.0.1:0",
        "[::1]:0",
        "127.0.0.1:08080",
        "127.0.0.1",
        "[::1]",
    ] {
        assert!(!is_literal_loopback_endpoint(endpoint), "{endpoint}");
    }
    let mut v = vault();
    for host in [
        "localhost:11434",
        "127.0.0.2:11434",
        "0.0.0.0:11434",
        "192.168.1.10:11434",
        "10.0.0.10:11434",
        "api.example.com:443",
    ] {
        let scheme = if host == "127.0.0.2:11434" { "http" } else { "https" };
        v.put_setting(SERVERS, servers([("remote", local(&format!("{scheme}://{host}/v1")))]));
        let offer = add(&mut v, relay("remote", host));
        bind(&mut v, &[&offer]);
        expect(&mut v, &[ThirdParty]);
    }
}

#[test]
fn server_url_base_port_and_login_must_match_the_offer() {
    let mut v = vault();
    let login = LoginHandle { login: id("server"), account: id("account") };
    for (host, path, entry) in [
        ("127.0.0.1:19999", "/v1", local(URL)),
        ("127.0.0.1:11435", "/v2", local("http://127.0.0.1:11435/v1")),
        ("[::1]:19999", "/v1", local("http://[::1]:11436/v1")),
        (V4, "/v1", server(URL, "json", Some(login), Some(Value::Bool(true)))),
        (V4, "/v1", local(&format!("{URL}?secret=1"))),
        (V4, "/v1", server(URL, "bogus", None, Some(Value::Bool(true)))),
    ] {
        let offer = add(&mut v, Provider { base_path: path.into(), ..relay("match", host) });
        bind(&mut v, &[&offer]);
        v.put_setting(SERVERS, servers([("match", entry)]));
        expect(&mut v, &[ThirdParty]);
    }
    let fixed = add(&mut v, relay("match", V4));
    bind(&mut v, &[&fixed]);
    v.put_setting(SERVERS, servers([("match", local(URL))]));
    expect(&mut v, &[OnDevice]);
}

#[test]
fn a_ready_wire_needs_a_host_and_an_unambiguous_route() {
    let mut v = vault();
    let endpoint = "127.0.0.1:18104";
    let url = "http://127.0.0.1:18104/v1";
    v.put_setting(
        SERVERS,
        servers([("no-host", local(url)), (endpoint, local(url)), ("", server(url, "json", None, None))]),
    );
    let mut provider = relay("no-host", endpoint);
    provider.locality = OnDevice;
    provider.host = None;
    let hostless = add(&mut v, provider);
    let changed: RowsChanged = v.owner(verbs::HERE_REPORT, &(), home());
    assert_eq!(changed.put, 1);
    let ambiguous = add(&mut v, relay(endpoint, endpoint));
    assert!(route_name_of(&ambiguous).is_empty());
    for offer in [hostless, ambiguous] {
        blocked(&mut v, &offer);
    }
}
