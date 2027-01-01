use crate::{PACK, body, declaration, verbs, wire, words};
use core_pack::validate;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::{Callers, CompiledBody, Declaration, FormNames};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::names::{RENT, op};

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.1.0 0bb0f4d53c97ae1e1f0b80a04f77c0d09fd731c4ed0e0da737b2f91c062fe2f9",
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
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/zones/one/instances/one",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/instances",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/operations",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/disks",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "POST",
            "/compute/v1/projects/one/zones/one/instances",
            RequestClass::Pay,
        ),
        (
            wire::COMPUTE,
            "POST",
            "/compute/v1/projects/one/zones/one/instances/one/stop",
            RequestClass::Write,
        ),
        (
            wire::COMPUTE,
            "DELETE",
            "/compute/v1/projects/one/zones/one/instances/one",
            RequestClass::Destructive,
        ),
        (
            wire::COMPUTE,
            "DELETE",
            "/compute/v1/projects/one/zones/one/disks/one",
            RequestClass::Destructive,
        ),
        (
            wire::BILLING,
            "GET",
            "/v1/projects/one/billingInfo",
            RequestClass::Read,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-readout:pull",
            RequestClass::Write,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-readout:acknowledge",
            RequestClass::Write,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-stop:pull",
            RequestClass::Write,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-stop:acknowledge",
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
