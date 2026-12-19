//! A data set is not a setting. Only the signed server map supplies socket terms.

use core_gate::core_body::part_a::setting::{Change, MOVE_MARK, MarkMove, READ, SET, ValueInForce};
use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::RequestFrame;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::{SetBy, SlotStanding, Source, Value};
use core_pack_api::outside::named::{Endpoint, Frame, Quote, Transport};
use core_pack_api::outside::socket::SocketTerms;
use core_secret::KeyHandle;
use core_vault::log::log_place;
use pack_model_wire::{Wire, body, declaration, keys, responses, socket_offers::load};
use proofs_host::{Build, Service, SettingPlace, Vault, decode, done, refused, setting_key_power};
use std::collections::BTreeMap;

const DATA: &str = include_str!("../src/socket_offers.json");

#[test]
fn offer_terms() {
    let offers = load(DATA).unwrap();
    assert_eq!(offers.len(), 2);
    assert_eq!(
        offers["openai"],
        SocketTerms {
            rotate_ms: 3540000,
            lifetime_ms: 3600000,
            max_active: 16,
            stream_lanes: true,
        }
    );
    assert_eq!(
        offers["xai"],
        SocketTerms {
            rotate_ms: 3480000,
            lifetime_ms: 3540000,
            max_active: 1,
            stream_lanes: false,
        }
    );
    let edited = DATA
        .replace("openai", "trial")
        .replace("3540000", "3510000");
    let changed = load(&edited).unwrap();
    assert!(!changed.contains_key("openai"));
    assert_eq!(
        changed["trial"],
        SocketTerms {
            rotate_ms: 3510000,
            ..offers["openai"]
        }
    );
    assert_eq!(
        changed["xai"],
        SocketTerms {
            lifetime_ms: 3510000,
            ..offers["xai"]
        }
    );
}

#[test]
fn malformed_or_incomplete_offers_are_refused() {
    let good = r#"{"rotate_ms":2,"lifetime_ms":3,"max_active":1,"stream_lanes":true}"#;
    let named = |object: &str| format!(r#"{{"trial":{object}}}"#);
    assert!(load(&named(good)).is_ok());
    for bad in [
        "{".into(),
        "[]".into(),
        format!(r#"{{"":{good}}}"#),
        format!(r#"{{"trial":{good},"trial":{good}}}"#),
        named("[2,3,1,true]"),
        named(&good.replace("2", "0")),
        named(&good.replace("2", "3")),
        named(&good.replace("2", "4")),
        named(&good.replace("3", "-1")),
        named(&good.replace("1", "0")),
        named(&good.replace("1", "4294967296")),
        named(&good.replace("1", "1.5")),
        named(&good.replace("true", "1")),
        named(&good.replace(r#","stream_lanes":true"#, "")),
        named(&good.replace('}', r#","host":"x"}"#)),
        named(&good.replace('}', r#","url":"x"}"#)),
    ] {
        assert!(load(&bad).is_err(), "{bad}");
    }
}

const GENERATING: [Wire; 3] = [Wire::Responses, Wire::Chat, Wire::Messages];
const SERVER: &str = "garden.example";

fn in_force(vault: &mut Vault, key: Name) -> ValueInForce {
    vault.owner(READ, &key, log_place())
}

fn installed(service: &Service) -> Vault {
    let mut build = Build::default()
        .reaching(SERVER, service)
        .reaching(&format!("{SERVER}:443"), service);
    for wire in GENERATING {
        build = build.with_pack(declaration(wire), body(wire));
    }
    let mut vault = Vault::open(build);
    for wire in GENERATING {
        let report = vault.install(&declaration(wire));
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let fresh = in_force(&mut vault, wire.name("servers"));
        assert_eq!(fresh.mark, Some(SetBy::Risky));
        assert_eq!(fresh.value, Value::Map(BTreeMap::new()));
    }
    vault
}

// All names have the same HTTP endpoint. Only their socket offers differ.
fn servers(first: SocketTerms, second: SocketTerms) -> Value {
    let entry = |offer: Option<SocketTerms>| {
        let mut map = BTreeMap::from([
            ("url".into(), Value::Text(format!("https://{SERVER}"))),
            ("transport".into(), Value::Text("sse".into())),
        ]);
        if let Some(terms) = offer {
            map.insert("socket".into(), terms.value());
        }
        Value::Map(map)
    };
    Value::Map(BTreeMap::from([
        ("first".into(), entry(Some(first))),
        ("second".into(), entry(Some(second))),
        ("plain".into(), entry(None)),
    ]))
}

/// Keep the settled value read at this signed revision, not the caller's input.
fn write(vault: &mut Vault, who: Option<KeyHandle>, key: Name, value: Value) -> ValueInForce {
    let (output, receipt) = done(vault.set_signed(who, key.clone(), value.clone()), &SET);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(decode::<Change>(&output).signed);
    assert!(!receipt.acts.is_empty());
    let admitted = in_force(vault, key);
    assert_eq!(admitted.source, Source::Row(SettingPlace::Vault));
    assert_eq!(admitted.standing, SlotStanding::Settled);
    assert_eq!(admitted.value, value);
    admitted
}

fn resolve(revision: &ValueInForce, name: &str) -> Endpoint {
    Endpoint::parse(&revision.value.as_map().unwrap()[name]).unwrap()
}

#[test]
fn risky_writes_need_the_owner_or_a_grant_naming_this_map() {
    let service = Service::start(Vec::new());
    let mut vault = installed(&service);
    let member = vault.let_in("a member", None);
    let holder = Holder::person(member.person.0);
    vault.give(holder, Some(roles::MEMBER), &[SET], Reach::Vault);
    let key = Wire::Responses.name("servers");
    let other = Wire::Chat.name("servers");
    let offers = load(DATA).unwrap();
    let initial = servers(offers["openai"], offers["xai"]);
    let edited = servers(offers["xai"], offers["openai"]);
    let who = Some(member.key);
    let denied = |vault: &mut Vault, key: &Name, value: &Value| {
        let refusal = refused(vault.set_signed(who, key.clone(), value.clone()));
        assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"));
    };
    denied(&mut vault, &key, &initial);
    let before = write(&mut vault, None, key.clone(), initial);
    denied(&mut vault, &key, &edited);
    assert_eq!(in_force(&mut vault, key.clone()), before);

    // MayChange::UnderOwnerGrant: the same signer can now change just this risky key.
    vault.give(
        holder,
        None,
        &[setting_key_power(&key).unwrap()],
        Reach::Vault,
    );
    let after = write(&mut vault, who, key, edited.clone());
    assert_eq!(after.mark, Some(SetBy::Risky));
    denied(&mut vault, &other, &edited);
    let movement = MarkMove {
        key: other.clone(),
        to: SetBy::Normal,
    };
    let mark: SetBy = vault.owner(MOVE_MARK, &movement, log_place());
    assert_eq!(mark, SetBy::Normal);
    let ordinary = write(&mut vault, who, other, edited);
    assert_eq!(ordinary.mark, Some(SetBy::Normal));
    assert!(vault.open_asks().is_empty());
    vault.ticks(3);
    assert!(service.seen().is_empty());
}

/// Even a request that asks for sockets identifies the admitted entry by name and digest.
fn request(revision: &ValueInForce, name: &str) -> Frame {
    let endpoint = resolve(revision, name);
    let frame = Frame {
        key: revision.key.clone(),
        name: name.into(),
        digest: endpoint.digest,
        transport: endpoint.transport,
        request: RequestFrame {
            method: "POST".into(),
            path: endpoint.path(responses::PATH).unwrap(),
            host: endpoint.host,
            headers: vec![("Upgrade".into(), "websocket".into())],
            body: br#"{"socket":true}"#.to_vec(),
            ..RequestFrame::default()
        },
        quote: Quote {
            model: "socket-model".into(),
            ..Quote::default()
        },
    };
    Frame::read(&frame.encode()).unwrap()
}

#[test]
fn only_the_admitted_entry_supplies_terms_and_digest() {
    let service = Service::start(Vec::new());
    let mut vault = installed(&service);
    let offers = load(DATA).unwrap();
    let (a, b) = (offers["openai"], offers["xai"]);
    let key = Wire::Responses.name("servers");
    let preference = in_force(&mut vault, keys::RESPONSES_SOCKET);
    assert_eq!(preference.value, Value::Bool(true));
    let before = write(&mut vault, None, key.clone(), servers(a, b));
    let frames = ["first", "second", "plain"].map(|name| request(&before, name));
    let after = write(&mut vault, None, key, servers(b, a));

    let [first, second, plain] = frames.each_ref().map(|frame| {
        assert_eq!(frame.key, before.key);
        let endpoint = resolve(&before, &frame.name);
        assert_eq!(endpoint.digest, frame.digest);
        assert_eq!(endpoint.transport, Transport::Sse);
        endpoint
    });
    assert_eq!(first.socket, Some(a));
    assert_eq!(second.socket, Some(b));
    assert_ne!(first.digest, second.digest);
    assert_eq!(plain.socket, None);
    assert_ne!(plain.digest, first.digest);
    assert_ne!(plain.digest, second.digest);

    // The complete endpoints swap, including their digests. The third name is unaffected.
    assert_eq!(resolve(&after, "first"), second);
    assert_eq!(resolve(&after, "second"), first);
    assert_eq!(resolve(&after, "plain"), plain);
    vault.ticks(3);
    assert!(service.seen().is_empty(), "no outbound probe");
}
