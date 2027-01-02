use crate::{PACK, body, declaration, verbs, wire, words};
use core_pack::validate;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::{Callers, CompiledBody, Declaration, FormNames};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::names::{RENT, op};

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
    let class = |host: &str, method: &str, path: &str| {
        let (host, method, path) = (host.into(), method.into(), path.into());
        classify(&table, &OutsideRequest { host, method, path })
    };
    for (host, method, path, expected) in [
        (wire::HOST, "GET", "/v1/quote", RequestClass::Read),
        (wire::HOST, "GET", "/v1/meter", RequestClass::Read),
        (wire::HOST, "GET", "/v1/boxes", RequestClass::Read),
        (wire::HOST, "GET", "/v1/boxes/one", RequestClass::Read),
        (
            wire::HOST,
            "GET",
            "/v1/boxes/one/exec/one",
            RequestClass::Read,
        ),
        (wire::HOST, "GET", "/v1/ends/one", RequestClass::Read),
        (wire::HOST, "POST", "/v1/boxes", RequestClass::Pay),
        (
            wire::HOST,
            "POST",
            "/v1/boxes/one/stop",
            RequestClass::Write,
        ),
        (
            wire::HOST,
            "POST",
            "/v1/boxes/one/exec",
            RequestClass::Write,
        ),
        (
            wire::HOST,
            "DELETE",
            "/v1/boxes/one",
            RequestClass::Destructive,
        ),
        (
            wire::HOST,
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
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 fcf3d9e20db6ba5f02f961d5038dfbafc589136e3a4a69349ab790d4fb8c0553",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
