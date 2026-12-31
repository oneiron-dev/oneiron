//! G109 security tests: Owner-attested literal loopback (`127.0.0.1:<port>` or `[::1]:<port>`)
//! `wire_chat` relays admitted for `PRIVATE` and `UNSTAMPED` words while failing strictly closed
//! on every non-attested, non-loopback, mixed, mismatched, or higher-sensitivity route.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use forms_model_call::{
    WIRE_CHAT_PACK, WIRE_CHAT_SERVERS_KEY, is_literal_loopback_endpoint, may_hand_to_model,
    served_on_this_machine_only,
};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{
    Bind, CacheWindows, CallKind, FailureClass, Locality, LoginHandle, Model, ModelHere, Offer,
    OffersAsked, OffersShown, PaidBy, PassedOver, Prices, Provider, RowsChanged, SlotDescribed,
    Unable, route_name_of,
};
use pack_model_routing::{body, declaration, keys, port, verbs};
use proofs_host::{Build, Vault, refused};
use std::collections::BTreeMap;

struct WireChatStub {
    declaration: Declaration,
}

fn wire_chat_stub() -> (Declaration, WireChatStub) {
    let pack = Name::new(WIRE_CHAT_PACK);
    let mut d = Declaration::new(pack, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let empty = || Value::Map(BTreeMap::new());
    d.keys = vec![
        KeyDecl::new(
            WIRE_CHAT_SERVERS_KEY,
            empty(),
            empty(),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    let effect = Name::new("wire_chat.request_sent");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let describe = VerbDecl::read(
        Name::new("wire_chat.describe"),
        form::NOTHING,
        form::SLOT_DESCRIBED,
    )
    .filling(port::SLOT, port::DESCRIBE);
    let serve = VerbDecl::write(
        Name::new("wire_chat.serve"),
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(port::SLOT, port::SERVE);
    d.verbs = vec![describe, serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    (d.clone(), WireChatStub { declaration: d })
}

impl CompiledBody for WireChatStub {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name.as_str() == "wire_chat.describe" {
            let described = SlotDescribed {
                models: vec![ModelHere {
                    model: "wire-no-host".to_string(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                }],
                serve_keeps_no_answer: false,
            };
            return Ok(Answer {
                output: postcard::to_allocvec(&described).expect("plain data"),
                ..Answer::default()
            });
        }
        Err(Refusal::new(
            Name::new("wire_chat.stub_refused"),
            "stub wire_chat does not send",
        ))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("g109.loopback.tests"), &[b"home"]))
}

fn vault_with_wire_chat(install_wire_chat: bool) -> Vault {
    let mut build = Build::default().with_pack(declaration(), body());
    let wire = if install_wire_chat {
        let (decl, stub) = wire_chat_stub();
        build = build.with_pack(decl.clone(), stub);
        Some(decl)
    } else {
        None
    };
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    if let Some(wire_decl) = wire {
        vault.install(&wire_decl);
    }
    vault
}

fn server_entry(
    url: &str,
    transport: &str,
    login: Option<LoginHandle>,
    on_device: Option<Value>,
) -> Value {
    let mut map = BTreeMap::from([
        ("url".to_string(), Value::Text(url.to_string())),
        ("transport".to_string(), Value::Text(transport.to_string())),
    ]);
    if let Some(handle) = login {
        map.insert("login".to_string(), Value::Text(handle.login.to_hex()));
        map.insert("account".to_string(), Value::Text(handle.account.to_hex()));
    }
    if let Some(flag) = on_device {
        map.insert("on_device".to_string(), flag);
    }
    Value::Map(map)
}

fn attested_server_entry(url: &str, transport: &str, login: Option<LoginHandle>) -> Value {
    server_entry(url, transport, login, Some(Value::Bool(true)))
}

fn put_wire_chat_servers(vault: &mut Vault, entries: &[(&str, Value)]) {
    let map = entries
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.clone()))
        .collect();
    vault.put_setting(WIRE_CHAT_SERVERS_KEY, Value::Map(map));
}

fn put_offer_stack(
    vault: &mut Vault,
    provider_name: &str,
    filler: &'static str,
    host: Option<&str>,
    base_path: &str,
    login: Option<LoginHandle>,
) -> String {
    let provider = Provider {
        name: provider_name.to_string(),
        filler: Name::new(filler),
        locality: if host.is_none() {
            Locality::OnDevice
        } else {
            Locality::OwnServer
        },
        host: host.map(str::to_string),
        base_path: base_path.to_string(),
        login,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: format!("family/{provider_name}"),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices: Prices::default(),
        descriptions: [
            "g109 model".to_string(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer_name = format!("offer-{provider_name}");
    let offer = Offer {
        name: offer_name.clone(),
        model: model.id.clone(),
        provider: provider_name.to_string(),
        wire_model: format!("wire-{provider_name}"),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let changed: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    let changed: RowsChanged = vault.owner(verbs::MODEL_PUT, &model, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    let changed: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    offer_name
}

fn bind_role(vault: &mut Vault, role: &str, offers: &[&str]) {
    let list = offers
        .iter()
        .map(|name| Value::Text((*name).to_string()))
        .collect();
    vault.put_setting(
        keys::ROLES,
        Value::Map(BTreeMap::from([(role.to_string(), Value::List(list))])),
    );
}

fn extraction_offers(vault: &mut Vault) -> OffersShown {
    vault.owner(
        verbs::OFFERS,
        &OffersAsked {
            bind: Bind::Purpose("extraction".to_string()),
            kind: CallKind::Generate,
        },
        home(),
    )
}

#[test]
fn owner_attested_literal_loopback_ipv4_and_ipv6_admit_private_extraction() {
    let mut vault = vault_with_wire_chat(true);
    let handle = LoginHandle {
        login: Id::of(Purpose::new("g109.test.login"), &[b"login-v6"]),
        account: Id::of(Purpose::new("g109.test.account"), &[b"acct-v6"]),
    };
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "relay-v4",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                "relay-v6",
                attested_server_entry("http://[::1]:11435/v1", "sse", Some(handle)),
            ),
            (
                "relay-root",
                attested_server_entry("http://127.0.0.1:11436", "json", None),
            ),
        ],
    );
    let offer_v4 = put_offer_stack(
        &mut vault,
        "relay-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    let offer_v6 = put_offer_stack(
        &mut vault,
        "relay-v6",
        WIRE_CHAT_PACK,
        Some("[::1]:11435"),
        "/v1/",
        Some(handle),
    );
    let offer_root = put_offer_stack(
        &mut vault,
        "relay-root",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11436"),
        "/",
        None,
    );
    bind_role(
        &mut vault,
        "extraction",
        &[&offer_v4, &offer_v6, &offer_root],
    );

    let shown = extraction_offers(&mut vault);
    assert_eq!(shown.able.len(), 3, "{shown:?}");
    assert!(
        shown.able.iter().all(|o| o.locality == Locality::OnDevice),
        "all Owner-attested loopback offers must classify as OnDevice: {shown:?}"
    );
    assert!(served_on_this_machine_only(&shown));
    assert!(may_hand_to_model(level::PUBLIC, true));
    assert!(may_hand_to_model(level::PRIVATE, true));
    assert!(may_hand_to_model(level::UNSTAMPED, true));

    // A Member reading `model.offers` at `home()` sees the same attested locality.
    let member = vault.let_in("member-g109", Some(home()));
    let member_shown: OffersShown = vault.done_by(
        Some(member.key.clone()),
        verbs::OFFERS,
        &OffersAsked {
            bind: Bind::Purpose("extraction".to_string()),
            kind: CallKind::Generate,
        },
        home(),
    );
    assert!(served_on_this_machine_only(&member_shown));

    // Clearing the risky Vault Setting immediately revokes attestation (live read, no stale state).
    vault.clear_setting(WIRE_CHAT_SERVERS_KEY);
    let after_clear = extraction_offers(&mut vault);
    assert_eq!(after_clear.able.len(), 3);
    assert!(
        after_clear
            .able
            .iter()
            .all(|o| o.locality == Locality::ThirdParty),
        "clearing wire_chat.servers must fail closed immediately: {after_clear:?}"
    );
    assert!(!served_on_this_machine_only(&after_clear));
}

#[test]
fn unattested_loopback_provider_without_wire_chat_servers_stays_third_party() {
    // Case A: wire_chat installed, but wire_chat.servers never set; non-Owner cannot set it.
    let mut vault = vault_with_wire_chat(true);
    let member = vault.let_in("member-unattested", Some(home()));
    let attempted = vault.set(
        Some(member.key.clone()),
        WIRE_CHAT_SERVERS_KEY,
        Value::Map(BTreeMap::from([(
            "unattested-v4".to_string(),
            attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
        )])),
    );
    let _ = refused(attempted);

    let offer_v4 = put_offer_stack(
        &mut vault,
        "unattested-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    let offer_v6 = put_offer_stack(
        &mut vault,
        "unattested-v6",
        WIRE_CHAT_PACK,
        Some("[::1]:11435"),
        "/v1",
        None,
    );
    bind_role(&mut vault, "extraction", &[&offer_v4, &offer_v6]);

    let shown = extraction_offers(&mut vault);
    assert_eq!(shown.able.len(), 2);
    assert!(
        shown
            .able
            .iter()
            .all(|o| o.locality == Locality::ThirdParty),
        "unattested loopback providers must stay ThirdParty: {shown:?}"
    );
    assert!(!served_on_this_machine_only(&shown));
    assert!(!may_hand_to_model(level::PRIVATE, false));
    assert!(!may_hand_to_model(level::UNSTAMPED, false));

    // Case B: wire_chat.servers has an entry, but the provider uses another filler.
    put_wire_chat_servers(
        &mut vault,
        &[(
            "other-filler-provider",
            attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
        )],
    );
    let non_wire_chat = put_offer_stack(
        &mut vault,
        "other-filler-provider",
        "rogue_wire",
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    bind_role(&mut vault, "extraction", &[&non_wire_chat]);
    let shown_other_filler = extraction_offers(&mut vault);
    assert_eq!(shown_other_filler.able.len(), 1);
    assert_eq!(shown_other_filler.able[0].locality, Locality::ThirdParty);
    assert!(!served_on_this_machine_only(&shown_other_filler));

    // Case C: wire_chat pack is absent so wire_chat.servers does not exist at all -> fails closed.
    let mut no_wire = vault_with_wire_chat(false);
    let offer_absent = put_offer_stack(
        &mut no_wire,
        "no-wire-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    bind_role(&mut no_wire, "extraction", &[&offer_absent]);
    let shown_absent = extraction_offers(&mut no_wire);
    assert_eq!(shown_absent.able.len(), 1);
    assert_eq!(shown_absent.able[0].locality, Locality::ThirdParty);
    assert!(!served_on_this_machine_only(&shown_absent));
}

#[test]
fn localhost_lan_zero_addr_and_cloud_hosts_are_refused_for_private_words() {
    for refused_endpoint in [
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
        assert!(
            !is_literal_loopback_endpoint(refused_endpoint),
            "endpoint {refused_endpoint} must be refused"
        );
    }

    let mut vault = vault_with_wire_chat(true);
    let cases = [
        (
            "host-localhost",
            "localhost:11434",
            "https://localhost:11434/v1",
        ),
        (
            "host-127-0-0-2",
            "127.0.0.2:11434",
            "http://127.0.0.2:11434/v1",
        ),
        ("host-zero", "0.0.0.0:11434", "https://0.0.0.0:11434/v1"),
        (
            "host-lan-192",
            "192.168.1.10:11434",
            "https://192.168.1.10:11434/v1",
        ),
        (
            "host-lan-10",
            "10.0.0.10:11434",
            "https://10.0.0.10:11434/v1",
        ),
        (
            "host-cloud",
            "api.example.com:443",
            "https://api.example.com:443/v1",
        ),
    ];
    let entries: Vec<(&str, Value)> = cases
        .iter()
        .map(|(name, _, url)| (*name, attested_server_entry(url, "json", None)))
        .collect();
    put_wire_chat_servers(&mut vault, &entries);

    for (name, host, _) in cases {
        let offer = put_offer_stack(&mut vault, name, WIRE_CHAT_PACK, Some(host), "/v1", None);
        bind_role(&mut vault, "extraction", &[&offer]);
        let shown = extraction_offers(&mut vault);
        assert_eq!(shown.able.len(), 1, "{name}: {shown:?}");
        assert_eq!(
            shown.able[0].locality,
            Locality::ThirdParty,
            "{name} ({host}) must NEVER classify as OnDevice"
        );
        let on_this_machine = served_on_this_machine_only(&shown);
        assert!(!on_this_machine, "{name} must not prove this-machine-only");
        assert!(!may_hand_to_model(level::PRIVATE, on_this_machine));
        assert!(!may_hand_to_model(level::UNSTAMPED, on_this_machine));
        assert!(may_hand_to_model(level::PUBLIC, on_this_machine));
    }
}

#[test]
fn mixed_loopback_and_cloud_offers_refuse_private_words_fail_closed() {
    let mut vault = vault_with_wire_chat(true);
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "attested-loopback",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                "cloud-provider",
                server_entry("https://cloud.example.com:443/v1", "json", None, None),
            ),
        ],
    );
    let offer_local = put_offer_stack(
        &mut vault,
        "attested-loopback",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    let offer_cloud = put_offer_stack(
        &mut vault,
        "cloud-provider",
        WIRE_CHAT_PACK,
        Some("cloud.example.com:443"),
        "/v1",
        None,
    );
    let offer_unattested = put_offer_stack(
        &mut vault,
        "unattested-loopback",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11439"),
        "/v1",
        None,
    );

    // Mixed attested loopback + cloud: fails closed.
    bind_role(&mut vault, "extraction", &[&offer_local, &offer_cloud]);
    let mixed_cloud = extraction_offers(&mut vault);
    assert_eq!(mixed_cloud.able.len(), 2);
    assert_eq!(mixed_cloud.able[0].locality, Locality::OnDevice);
    assert_eq!(mixed_cloud.able[1].locality, Locality::ThirdParty);
    assert!(!served_on_this_machine_only(&mixed_cloud));
    assert!(!may_hand_to_model(level::PRIVATE, false));
    assert!(!may_hand_to_model(level::UNSTAMPED, false));

    // Mixed attested loopback + unattested loopback: also fails closed.
    bind_role(&mut vault, "extraction", &[&offer_local, &offer_unattested]);
    let mixed_unattested = extraction_offers(&mut vault);
    assert_eq!(mixed_unattested.able.len(), 2);
    assert_eq!(mixed_unattested.able[0].locality, Locality::OnDevice);
    assert_eq!(mixed_unattested.able[1].locality, Locality::ThirdParty);
    assert!(!served_on_this_machine_only(&mixed_unattested));
}

#[test]
fn restricted_and_sealed_words_remain_refused_even_on_attested_loopback() {
    let mut vault = vault_with_wire_chat(true);
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "loopback-v4",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                "loopback-v6",
                attested_server_entry("http://[::1]:11435/v1", "json", None),
            ),
        ],
    );
    let offer_v4 = put_offer_stack(
        &mut vault,
        "loopback-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    let offer_v6 = put_offer_stack(
        &mut vault,
        "loopback-v6",
        WIRE_CHAT_PACK,
        Some("[::1]:11435"),
        "/v1",
        None,
    );
    bind_role(&mut vault, "extraction", &[&offer_v4, &offer_v6]);

    let shown = extraction_offers(&mut vault);
    let on_this_machine = served_on_this_machine_only(&shown);
    assert!(on_this_machine, "attested loopback proves on-this-machine");
    assert!(!may_hand_to_model(level::RESTRICTED, on_this_machine));
    assert!(!may_hand_to_model(level::SEALED, on_this_machine));
    for band in (level::UNSTAMPED + 1)..=u8::MAX {
        assert!(
            !may_hand_to_model(band, on_this_machine),
            "band {band} must remain refused even on attested loopback"
        );
    }
}

#[test]
fn mismatched_port_or_base_path_against_wire_chat_servers_fails_closed() {
    let mut vault = vault_with_wire_chat(true);
    let expected_login = LoginHandle {
        login: Id::of(Purpose::new("g109.mismatch.login"), &[b"l1"]),
        account: Id::of(Purpose::new("g109.mismatch.account"), &[b"a1"]),
    };
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "relay-port",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                "relay-path",
                attested_server_entry("http://127.0.0.1:11435/v1", "json", None),
            ),
            (
                "relay-v6-port",
                attested_server_entry("http://[::1]:11436/v1", "json", None),
            ),
            (
                "relay-login",
                attested_server_entry("http://127.0.0.1:11437/v1", "json", Some(expected_login)),
            ),
            (
                "relay-bad-url",
                attested_server_entry("http://127.0.0.1:11438/v1?secret=1", "json", None),
            ),
        ],
    );

    let wrong_port = put_offer_stack(
        &mut vault,
        "relay-port",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:19999"),
        "/v1",
        None,
    );
    let wrong_path = put_offer_stack(
        &mut vault,
        "relay-path",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11435"),
        "/v2",
        None,
    );
    let wrong_v6_port = put_offer_stack(
        &mut vault,
        "relay-v6-port",
        WIRE_CHAT_PACK,
        Some("[::1]:19999"),
        "/v1",
        None,
    );
    let missing_login = put_offer_stack(
        &mut vault,
        "relay-login",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11437"),
        "/v1",
        None,
    );
    let bad_url = put_offer_stack(
        &mut vault,
        "relay-bad-url",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11438"),
        "/v1",
        None,
    );

    for offer in [
        &wrong_port,
        &wrong_path,
        &wrong_v6_port,
        &missing_login,
        &bad_url,
    ] {
        bind_role(&mut vault, "extraction", &[offer]);
        let shown = extraction_offers(&mut vault);
        assert_eq!(shown.able.len(), 1, "{offer}: {shown:?}");
        assert_eq!(
            shown.able[0].locality,
            Locality::ThirdParty,
            "mismatched offer {offer} must fail closed"
        );
        assert!(!served_on_this_machine_only(&shown));
    }

    // Correcting provider row to match the exact attested port and base_path immediately admits it.
    let fixed = put_offer_stack(
        &mut vault,
        "relay-port",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    bind_role(&mut vault, "extraction", &[&fixed]);
    let shown_fixed = extraction_offers(&mut vault);
    assert_eq!(shown_fixed.able.len(), 1);
    assert_eq!(shown_fixed.able[0].locality, Locality::OnDevice);
    assert!(served_on_this_machine_only(&shown_fixed));
}

#[test]
fn loopback_relay_without_on_device_flag_stays_third_party_and_blocks_private_words() {
    let mut vault = vault_with_wire_chat(true);
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "relay-v4",
                server_entry("http://127.0.0.1:18100/v1", "json", None, None),
            ),
            (
                "relay-v6",
                server_entry("http://[::1]:18101/v1", "json", None, None),
            ),
            (
                "relay-false",
                server_entry(
                    "http://127.0.0.1:18102/v1",
                    "json",
                    None,
                    Some(Value::Bool(false)),
                ),
            ),
            (
                "relay-malformed",
                server_entry(
                    "http://127.0.0.1:18103/v1",
                    "json",
                    None,
                    Some(Value::Text("true".to_string())),
                ),
            ),
        ],
    );
    let offer_v4 = put_offer_stack(
        &mut vault,
        "relay-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:18100"),
        "/v1",
        None,
    );
    let offer_v6 = put_offer_stack(
        &mut vault,
        "relay-v6",
        WIRE_CHAT_PACK,
        Some("[::1]:18101"),
        "/v1",
        None,
    );
    let offer_false = put_offer_stack(
        &mut vault,
        "relay-false",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:18102"),
        "/v1",
        None,
    );
    let offer_malformed = put_offer_stack(
        &mut vault,
        "relay-malformed",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:18103"),
        "/v1",
        None,
    );

    for offer in [&offer_v4, &offer_v6, &offer_false, &offer_malformed] {
        bind_role(&mut vault, "extraction", &[offer]);

        let shown = extraction_offers(&mut vault);
        assert_eq!(shown.able.len(), 1, "{offer}: {shown:?}");
        assert_eq!(
            shown.able[0].locality,
            Locality::ThirdParty,
            "unattested loopback relay {offer} must stay ThirdParty"
        );
        let on_this_machine = served_on_this_machine_only(&shown);
        assert!(!on_this_machine, "{offer} must not prove this-machine-only");
        assert!(!may_hand_to_model(level::PRIVATE, on_this_machine));
        assert!(!may_hand_to_model(level::UNSTAMPED, on_this_machine));
        assert!(may_hand_to_model(level::PUBLIC, on_this_machine));

        let on_device_shown: OffersShown = vault.owner(
            verbs::OFFERS,
            &OffersAsked {
                bind: Bind::OnDevice(Box::new(Bind::Purpose("extraction".to_string()))),
                kind: CallKind::Generate,
            },
            home(),
        );
        assert!(
            on_device_shown.able.is_empty(),
            "{offer} must have empty able under Bind::OnDevice: {on_device_shown:?}"
        );
        assert_eq!(
            on_device_shown.unable,
            vec![PassedOver {
                offer: offer.clone(),
                why: Unable::Failed(FailureClass::RouteRefused),
            }],
            "{offer} must be RouteRefused under Bind::OnDevice"
        );
        assert!(!served_on_this_machine_only(&on_device_shown));

        vault.put_setting(
            keys::LOCAL_ONLY,
            Value::List(vec![Value::Text("extraction".to_string())]),
        );
        let local_only_shown = extraction_offers(&mut vault);
        assert!(
            local_only_shown.able.is_empty(),
            "{offer} must have empty able under model.roles.local_only: {local_only_shown:?}"
        );
        assert_eq!(
            local_only_shown.unable,
            vec![PassedOver {
                offer: offer.clone(),
                why: Unable::Failed(FailureClass::RouteRefused),
            }],
            "{offer} must be RouteRefused under model.roles.local_only"
        );
        assert!(!served_on_this_machine_only(&local_only_shown));
        vault.clear_setting(keys::LOCAL_ONLY);
    }
}

#[test]
fn route_override_without_on_device_flag_fails_closed_even_on_same_loopback() {
    let mut vault = vault_with_wire_chat(true);
    let offer = put_offer_stack(
        &mut vault,
        "local-v4",
        WIRE_CHAT_PACK,
        Some("127.0.0.1:11434"),
        "/v1",
        None,
    );
    let route_key = route_name_of(&offer);
    assert!(!route_key.is_empty());
    bind_role(&mut vault, "extraction", &[&offer]);

    // Control: provider entry carries on_device: true and no route override exists.
    put_wire_chat_servers(
        &mut vault,
        &[(
            "local-v4",
            attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
        )],
    );
    let baseline = extraction_offers(&mut vault);
    assert_eq!(baseline.able.len(), 1, "{baseline:?}");
    assert_eq!(baseline.able[0].locality, Locality::OnDevice);
    assert!(served_on_this_machine_only(&baseline));

    // Route-keyed entry pointing to the exact same loopback URL without on_device fails closed.
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "local-v4",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                route_key.as_str(),
                server_entry("http://127.0.0.1:11434/v1", "json", None, None),
            ),
        ],
    );
    let omitted = extraction_offers(&mut vault);
    assert_eq!(omitted.able.len(), 1, "{omitted:?}");
    assert_eq!(
        omitted.able[0].locality,
        Locality::ThirdParty,
        "route override omitting on_device must fail closed: {omitted:?}"
    );
    assert!(!served_on_this_machine_only(&omitted));
    assert!(!may_hand_to_model(level::PRIVATE, false));
    assert!(!may_hand_to_model(level::UNSTAMPED, false));

    // Route-keyed entry on the same loopback URL with explicit on_device: false fails closed.
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "local-v4",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                route_key.as_str(),
                server_entry(
                    "http://127.0.0.1:11434/v1",
                    "json",
                    None,
                    Some(Value::Bool(false)),
                ),
            ),
        ],
    );
    let explicit_false = extraction_offers(&mut vault);
    assert_eq!(explicit_false.able.len(), 1, "{explicit_false:?}");
    assert_eq!(
        explicit_false.able[0].locality,
        Locality::ThirdParty,
        "route override with on_device: false must fail closed: {explicit_false:?}"
    );
    assert!(!served_on_this_machine_only(&explicit_false));

    // Route-keyed entry with explicit on_device: true on the same loopback URL is admitted.
    put_wire_chat_servers(
        &mut vault,
        &[
            (
                "local-v4",
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
            (
                route_key.as_str(),
                attested_server_entry("http://127.0.0.1:11434/v1", "json", None),
            ),
        ],
    );
    let both_attested = extraction_offers(&mut vault);
    assert_eq!(both_attested.able.len(), 1, "{both_attested:?}");
    assert_eq!(both_attested.able[0].locality, Locality::OnDevice);
    assert!(served_on_this_machine_only(&both_attested));
}

#[test]
fn wire_needs_an_attested_endpoint_and_an_unambiguous_route_for_private_words() {
    let mut vault = vault_with_wire_chat(true);
    let endpoint = "127.0.0.1:18104";
    let url = "http://127.0.0.1:18104/v1";
    put_wire_chat_servers(
        &mut vault,
        &[
            ("no-host", attested_server_entry(url, "json", None)),
            (endpoint, attested_server_entry(url, "json", None)),
            // The wire selects by route first. An empty route can shadow the provider.
            ("", server_entry(url, "json", None, None)),
        ],
    );
    // A ready wire that names no host cannot establish a match, even labelled OnDevice.
    let hostless = put_offer_stack(&mut vault, "no-host", WIRE_CHAT_PACK, None, "/v1", None);
    let changed: RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    assert_eq!(changed.put, 1);
    let ambiguous = put_offer_stack(
        &mut vault,
        endpoint,
        WIRE_CHAT_PACK,
        Some(endpoint),
        "/v1",
        None,
    );
    assert!(route_name_of(&ambiguous).is_empty());
    for offer in [&hostless, &ambiguous] {
        bind_role(&mut vault, "extraction", &[offer]);
        let shown = extraction_offers(&mut vault);
        assert_eq!(shown.able.len(), 1, "{shown:?}");
        assert_eq!(shown.able[0].locality, Locality::ThirdParty);
        let here = served_on_this_machine_only(&shown);
        assert!(!may_hand_to_model(level::PRIVATE, here));
        assert!(!may_hand_to_model(level::UNSTAMPED, here));
        let kept: OffersShown = vault.owner(
            verbs::OFFERS,
            &OffersAsked {
                bind: Bind::Purpose("extraction".into()).on_device(),
                kind: CallKind::Generate,
            },
            home(),
        );
        assert!(kept.able.is_empty());
    }
}
