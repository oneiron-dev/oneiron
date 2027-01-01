use crate::{PACK, body, declaration, verbs, words};
use core_pack::validate;
use core_pack_api::decls::secret::{Destination, RequestClass};
use core_pack_api::{Callers, CompiledBody, Declaration, FormNames};
use core_secret::broker::{Classified, OutsideRequest, classify_for};
use forms_compute::names::{RENT, op};

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[declaration()], "0.1.0 3205e790f1ca695016d2da06d700fd924e1d19644a1589b3fb48ca42963cd85f");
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
        [
            op::QUOTE,
            op::UP,
            op::DOWN,
            op::LOOK_UP,
            op::METER,
            op::EXEC,
            op::EXEC_READ
        ]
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
    // The host is the one the Owner's own deployment answers at: the kept login's.
    const OWN_HOST: &str = "ctl.example.com";
    let login = Destination {
        host: OWN_HOST.into(),
        subdomains: false,
    };
    let class = |host: &str, method: &str, path: &str| {
        let (host, method, path) = (host.into(), method.into(), path.into());
        classify_for(&table, &OutsideRequest { host, method, path }, Some(&login))
    };
    for (host, method, path, expected) in [
        (OWN_HOST, "GET", "/v1/version", RequestClass::Read),
        (OWN_HOST, "GET", "/v1/meter", RequestClass::Read),
        (OWN_HOST, "GET", "/v1/tariff", RequestClass::Read),
        (OWN_HOST, "GET", "/v1/sandboxes/one", RequestClass::Read),
        (
            OWN_HOST,
            "GET",
            "/v1/sandboxes/one/exec/one",
            RequestClass::Read,
        ),
        (OWN_HOST, "POST", "/v1/sandboxes", RequestClass::Pay),
        (
            OWN_HOST,
            "POST",
            "/v1/sandboxes/one/exec",
            RequestClass::Write,
        ),
        (
            OWN_HOST,
            "DELETE",
            "/v1/sandboxes/one",
            RequestClass::Destructive,
        ),
        (
            OWN_HOST,
            "DELETE",
            "/v1/volumes/one",
            RequestClass::Destructive,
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
    assert_eq!(
        class("other.example.com", "GET", "/v1/meter"),
        Classified::Unlisted
    );
}
