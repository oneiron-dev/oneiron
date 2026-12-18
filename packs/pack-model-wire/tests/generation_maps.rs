//! The three wires whose generation a server the Owner names may serve (Chat, Responses, Messages)
//! each declare the risky map `<pack>.servers` at the vault alone, one row at the host that Setting
//! names at the codec's own path, and the awaited `<pack>.provider.named_send` that `serve` may
//! call. No other wire declares any of them, and no row of any wire is of class pay. Through the
//! base host and the real Gate: the three install, the Owner sets the map and nothing leaves, and a
//! member holding the ordinary power to set a Setting is refused, the key being risky.

use core_gate::core_body::part_a::setting::SET;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::{Declaration, PortCall, Reach};
use pack_model_wire::{Wire, body, chat, declaration, keys, messages, responses};
use proofs_host::{Build, Service, Vault, done, refused};
use std::collections::BTreeMap;

/// The three wires, each with the path its codec builds a generation at.
const GENERATING: [(Wire, &str); 3] = [
    (Wire::Chat, chat::PATH),
    (Wire::Responses, responses::PATH),
    (Wire::Messages, messages::PATH),
];

/// A server of the Owner's own; the vault's network leads it to a service on the loopback.
const OWN: &str = "own-model-server.example.com";

fn servers(wire: Wire) -> Name {
    wire.name("servers")
}

fn named_send(wire: Wire) -> Name {
    wire.name("provider.named_send")
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("model-wire.tests"), &[b"home"]))
}

/// A rooted vault with the three wires compiled in and installed with the core's own verb (an
/// install the Gate refuses fails here), whose network leads the Owner's server to `service`.
fn the_three_installed(service: &Service) -> Vault {
    let mut build = Build::default().reaching(OWN, service);
    for (wire, _) in GENERATING {
        build = build.with_pack(declaration(wire), body(wire));
    }
    let mut vault = Vault::open(build);
    for (wire, _) in GENERATING {
        let report = vault.install(&declaration(wire));
        assert!(
            report.refused.is_empty(),
            "{wire:?} installs: {:?}",
            report.refused
        );
    }
    vault
}

/// Every line of a declaration that names the map `servers` or the operation `named_send`: among
/// its keys, its rows, the operations of the ports it offers and the calls of its verbs.
fn naming_servers_or_named_send(d: &Declaration) -> Vec<String> {
    let keys = d.keys.iter().map(|key| format!("key {}", key.name));
    let rows = d
        .requests
        .shapes
        .iter()
        .map(|row| format!("row {} {} {}", row.method, row.host, row.path));
    let operations = d
        .ports_offered
        .iter()
        .flat_map(|port| &port.operations)
        .map(|op| format!("operation {}", op.name));
    let calls = d.verbs.iter().flat_map(|verb| {
        verb.ports
            .iter()
            .map(move |call| format!("{} calls {}", verb.name, call.operation))
    });
    let named = |line: &String| line.contains(".servers") || line.contains(".named_send");
    keys.chain(rows)
        .chain(operations)
        .chain(calls)
        .filter(named)
        .collect()
}

/// Installed through the real Gate, each of the three declares the risky map at the vault alone,
/// empty by default and at its strictest, with no order; its row at the codec's own path, appended
/// last; and the awaited named send of its provider port, not safe to repeat, with the port's own
/// forms, which `serve` calls. The send and the chat wire's own server stay as they were.
#[test]
fn the_three_wires_install_with_the_risky_servers_map_its_row_and_the_awaited_named_send() {
    let service = Service::start(Vec::new());
    let _installed = the_three_installed(&service);
    let empty = Value::Map(BTreeMap::new());
    for (wire, path) in GENERATING {
        let d = declaration(wire);
        let key = d
            .keys
            .iter()
            .find(|key| key.name == servers(wire))
            .expect("the map");
        let rule = (key.value_type, &key.default, &key.strictest, key.rule);
        assert_eq!(
            rule,
            (ValueType::Map, &empty, &empty, CompareRule::NotComparable),
            "{wire:?}"
        );
        let mark = (key.places.as_slice(), key.set_by);
        assert_eq!(
            mark,
            (&[PlaceKind::Vault][..], SetBy::Risky),
            "{wire:?}: risky, at the vault"
        );
        let row = RequestShape {
            host: format!("@setting:{}", servers(wire)),
            method: "POST".to_string(),
            path: path.to_string(),
            class: RequestClass::Send,
        };
        assert_eq!(
            d.requests.shapes.last(),
            Some(&row),
            "{wire:?}: the row is appended"
        );
        let port = d
            .ports_offered
            .iter()
            .find(|port| port.name == wire.provider_port())
            .expect("the port");
        let op = port.operation(&named_send(wire)).expect("the named send");
        let reach = (op.reach, op.awaited, op.safe_to_repeat);
        assert_eq!(reach, (Reach::EffectOutside, true, false), "{wire:?}");
        assert_eq!(
            (&op.request, &op.answer),
            (&port.input, &port.output),
            "{wire:?}: the port's forms"
        );
        let serve = d
            .verbs
            .iter()
            .find(|verb| verb.name == wire.serve())
            .expect("serve");
        let call = PortCall::new(wire.provider_port(), named_send(wire));
        assert!(
            serve.ports.contains(&call),
            "{wire:?}: serve calls the named send"
        );
        let send = port
            .operation(&wire.name("provider.send"))
            .expect("the send");
        assert_eq!(
            send.awaited,
            wire == Wire::Chat,
            "{wire:?}: the send as it was"
        );
    }
    let chat = declaration(Wire::Chat);
    let own = chat
        .keys
        .iter()
        .find(|key| key.name == keys::CHAT_OWN_SERVER)
        .expect("own server");
    assert_eq!(
        (own.value_type, own.set_by),
        (ValueType::Text, SetBy::Risky),
        "the old own server"
    );
}

/// No other wire declares the map, a row at the host it names or the named send, and no row of any
/// wire is of class pay.
#[test]
fn no_other_wire_declares_the_servers_map_or_the_named_send_and_no_row_is_of_class_pay() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        let pay = d
            .requests
            .shapes
            .iter()
            .filter(|row| row.class == RequestClass::Pay)
            .count();
        assert_eq!(pay, 0, "{wire:?}: no row is of class pay");
        let of_three = GENERATING.iter().find(|(three, _)| *three == wire);
        let expected = match of_three {
            Some((_, path)) => vec![
                format!("key {}", servers(wire)),
                format!("row POST @setting:{} {path}", servers(wire)),
                format!("operation {}", named_send(wire)),
                format!("{} calls {}", wire.serve(), named_send(wire)),
            ],
            None => Vec::new(),
        };
        assert_eq!(naming_servers_or_named_send(&d), expected, "{wire:?}");
    }
}

/// The Owner sets the map with the core's own verb: applied at once, with nothing sent, not even
/// to the server it names. A member the Owner gave the ordinary power to set a Setting, at the
/// vault, is refused at the door, the key being risky (as `model_wire/own_server.rs` shows for the
/// chat wire's own server), and no ask is opened.
#[test]
fn the_owner_sets_the_servers_map_and_nothing_leaves_while_an_ordinary_member_is_refused() {
    let service = Service::start(Vec::new());
    let mut vault = the_three_installed(&service);
    let member = vault.let_in("a member", Some(home()));
    vault.give(
        Holder::person(member.person.0),
        None,
        &[SET],
        core_grant::Reach::Vault,
    );
    let named = Value::Map(BTreeMap::from([(
        "own".to_string(),
        Value::Text(OWN.to_string()),
    )]));
    for (wire, _) in GENERATING {
        let (_, receipt) = done(vault.set(None, servers(wire), named.clone()), &SET);
        assert_eq!(
            receipt.end,
            ReceiptEnd::Applied,
            "{wire:?}: the Owner's set is applied at once"
        );
        vault.ticks(3);
        assert!(
            service.seen().is_empty(),
            "{wire:?}: nothing leaves with the set"
        );
        let refusal = refused(vault.set(Some(member.key), servers(wire), named.clone()));
        assert_eq!(
            refusal.word,
            Name::new("setting.risky_needs_owner"),
            "{wire:?}: {}",
            refusal.why
        );
        assert!(
            vault.open_asks().is_empty(),
            "{wire:?}: refused at the door, no ask is opened"
        );
    }
    assert!(service.seen().is_empty(), "the service saw no request");
}
