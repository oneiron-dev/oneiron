use crate::price::{Class, Size};
use crate::{PACK, body, declaration, guard, ports, verbs, wire, words};
use core_pack::validate;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::{
    Callers, CompiledBody, Declaration, FarAnswer, FormNames, LookUpVerdict, RequestFrame,
};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::names::{RENT, op, words as said};
use serde_json::json;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.2.0 e79d500889fc109279ac0aeb3045d4496cc3cb798d8d4ea07c2ed5cd42f89250",
    );
}

#[test]
fn the_declaration_validates_and_every_form_it_names_is_walked_once() {
    let decl = declaration();
    validate(&decl).expect("the declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    let mut walked = FormNames::default();
    crate::forms(&mut walked);
    walked.against(&decl).expect("one form for each name");
    assert!(words::ALL.iter().all(|word| word.is_under(&PACK)));
}

/// Each operation it fills takes and answers the forms the scheduler offers it with, and the core alone calls it.
#[test]
fn it_fills_the_port_as_the_scheduler_offers_it() {
    let (ours, offerer) = (declaration(), pack_compute_scheduler::declaration());
    let port = &offerer.ports_offered[0];
    let mut filled = Vec::new();
    for verb in ours.verbs.iter().filter(|verb| verb.fills.is_some()) {
        let fill = verb.fills.as_ref().expect("a fill");
        let offered = port
            .operation(&fill.operation)
            .expect("an operation of the port");
        assert_eq!(fill.port, RENT);
        assert_eq!(
            (&verb.input, &verb.output),
            (&offered.request, &offered.answer)
        );
        assert_eq!(verb.callers, Callers::CoreOnly);
        assert!(verb.money.is_none(), "{}", verb.name);
        filled.push(fill.operation.clone());
    }
    assert_eq!(
        filled,
        [op::QUOTE, op::UP, op::DOWN, op::LOOK_UP, op::METER]
    );
    assert!(
        ours.verbs
            .iter()
            .any(|verb| verb.name == verbs::ACCOUNT_CONNECT && verb.callers != Callers::CoreOnly)
    );
}

/// Each request has one class, and one that is not in the table has none.
#[test]
fn every_request_has_its_class_and_no_other_leaves() {
    let table = declaration().requests;
    let class = |host: &str, method: &str, path: &str| {
        let (host, method, path) = (host.into(), method.into(), path.into());
        classify(&table, &OutsideRequest { host, method, path })
    };
    for (host, method, path, expected) in [
        (wire::API, "GET", "/v1/billing", RequestClass::Read),
        (wire::API, "GET", "/v1/usage", RequestClass::Read),
        (wire::API, "GET", "/v1/instances", RequestClass::Read),
        (wire::API, "GET", "/v1/instances/one", RequestClass::Read),
        (wire::API, "POST", "/v1/instances", RequestClass::Pay),
        (
            wire::API,
            "DELETE",
            "/v1/instances/one",
            RequestClass::Destructive,
        ),
        (
            wire::SANDBOX,
            "POST",
            "/v1/instances/one/exec",
            RequestClass::Write,
        ),
    ] {
        assert_eq!(
            class(host, method, path),
            Classified::Listed(expected),
            "{method} {path}"
        );
        assert!(
            !matches!(class(host, "PUT", path), Classified::Listed(_)),
            "PUT {path}"
        );
    }
}

/// Neither host takes what is the other's.
#[test]
fn the_two_hosts_do_not_cross() {
    let table = declaration().requests;
    let listed = |host: &str, frame: &RequestFrame| {
        let (method, path) = (frame.method.clone(), frame.path.clone());
        let host = host.into();
        let class = classify(&table, &OutsideRequest { host, method, path });
        matches!(class, Classified::Listed(_))
    };
    let key = wire::exec("inst-0001", "true");
    let (api, sandbox) = (wire::API, wire::SANDBOX);
    assert!(listed(sandbox, &key) && !listed(api, &key));
    for frame in [
        wire::billing(),
        wire::usage(),
        wire::instances(),
        wire::instance("inst-0001"),
        wire::delete("inst-0001"),
    ] {
        assert_eq!(frame.host, api);
        assert!(listed(api, &frame) && !listed(sandbox, &frame));
        // The host writes the key of a repeat, and the broker the login.
        assert!(frame.headers.is_empty() && frame.login.is_none());
    }
}

const BOX: Size = Size {
    cpu: 4,
    memory_gb: 8,
    disk_gb: 20,
};
const UNIT_BOX: Size = Size {
    cpu: 1,
    memory_gb: 1,
    disk_gb: 1,
};

/// The worked examples of the tariff: rounded up once, at the end, and the disk never multiplied.
#[test]
fn the_tariff_is_exact() {
    let (hour, day) = (3_600_000, 86_400_000);
    for (size, class, ms, micro) in [
        (UNIT_BOX, Class::Default, hour, 2_165),
        (UNIT_BOX, Class::Default, day, 51_946),
        (UNIT_BOX, Class::Vm, hour, 5_247),
        (UNIT_BOX, Class::Vm, day, 125_918),
        (BOX, Class::Default, hour, 14_247),
        (BOX, Class::Default, day, 341_918),
        (BOX, Class::Vm, hour, 32_329),
        (BOX, Class::Vm, day, 775_891),
        (BOX, Class::Vm, 3_661_000, 32_877),
        // A part of a second is a second.
        (BOX, Class::Vm, 3_660_001, 32_877),
        (BOX, Class::Default, 730 * hour, 10_400_000),
        (BOX, Class::Vm, 730 * hour, 23_600_000),
    ] {
        assert_eq!(size.charge(class, ms), Some(micro), "{class:?} {ms}");
    }
    let huge = Size {
        memory_gb: u64::MAX / 2,
        ..BOX
    };
    assert_eq!(huge.charge(Class::Default, hour), None);
    assert_eq!(BOX.charge(Class::Vm, u64::MAX), None);
}

/// An amount is read as it is written, a number or a text; what is missing or of another kind is not known.
#[test]
fn a_wallet_is_read_field_by_field() {
    let read = |body: serde_json::Value| {
        let body = body.to_string().into_bytes();
        wire::billing_seen(&FarAnswer {
            status: 200,
            body,
            headers: Vec::new(),
        })
    };
    let clean = json!({
        "balance_usd": 41.87, "memory_limit_gb": 200, "past_due": false,
        "auto_top_up": { "enabled": false }, "a field of tomorrow": 1,
    });
    let seen = read(clean.clone()).expect("a wallet");
    assert_eq!(seen.balance, Some(41_870_000));
    assert_eq!(seen.memory_limit_gb, Some(200));
    assert!(guard::wallet(&seen).is_empty());
    let mut text = clean.clone();
    text["balance_usd"] = json!("41.8700009");
    assert_eq!(read(text).expect("a wallet").balance, Some(41_870_000));
    let nothing = read(json!({})).expect("an object");
    assert_eq!((nothing.balance, nothing.past_due), (None, None));
    let all = [
        words::AUTO_TOP_UP_ON,
        words::PAST_DUE,
        said::PARTIAL_READING,
    ];
    assert_eq!(guard::wallet(&nothing), all);
    assert_eq!(read(json!([])), None);
}

/// No list proves a create: not an empty one, nor one that shows a single instance, for it may be another create's. An end is
/// proved by the instance's own answer.
#[test]
fn no_list_proves_a_create() {
    let pack = body();
    let verdict = |operation, status: u16, said: &serde_json::Value| {
        let far = FarAnswer {
            status,
            body: said.to_string().into_bytes(),
            headers: Vec::new(),
        };
        match pack.read_look_up(&operation, &far) {
            LookUpVerdict::Taken(_) => "taken",
            LookUpVerdict::NotThere => "not there",
            LookUpVerdict::CannotTell => "cannot tell",
        }
    };
    let one = json!({ "id": "inst-0001", "name": "lone", "status": "running",
        "labels": { "oneiron-vault": "vone", "oneiron-lease": "lone" } });
    for list in [
        json!({ "data": [] }),
        json!({ "data": [one] }),
        json!({ "data": [one, one] }),
        json!({}),
        one.clone(),
    ] {
        assert_eq!(verdict(ports::CREATE, 200, &list), "cannot tell", "{list}");
    }
    let mut going = one.clone();
    going["status"] = json!("deleting");
    for (status, said, expected) in [
        (404, &json!({}), "taken"),
        (200, &going, "taken"),
        (200, &one, "not there"),
        (200, &json!({}), "cannot tell"),
        (500, &one, "cannot tell"),
    ] {
        assert_eq!(verdict(ports::END, status, said), expected);
    }
}
