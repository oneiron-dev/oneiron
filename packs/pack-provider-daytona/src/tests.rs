use crate::price::{self, Size};
use crate::{PACK, body, declaration, guard, verbs, wire, words};
use core_pack::validate;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Callers, CompiledBody, Declaration, FarAnswer, FormNames};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::TerminationMode;
use forms_compute::kit::money;
use forms_compute::names::{RENT, op};
use proptest::prelude::*;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.1.0 d8b6a23bdf0a4f11109df4d3cc73cc98e5b272289a0d68957ce635637c37fd6c",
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
            .any(|verb| verb.name == verbs::ACCOUNT_BIND && verb.callers != Callers::CoreOnly)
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
            wire::API,
            "GET",
            "/api/api-keys/current",
            RequestClass::Read,
        ),
        (
            wire::API,
            "GET",
            "/api/organizations/one/usage",
            RequestClass::Read,
        ),
        (wire::API, "GET", "/api/sandbox", RequestClass::Read),
        (wire::API, "GET", "/api/sandbox/one", RequestClass::Read),
        (wire::API, "POST", "/api/sandbox", RequestClass::Pay),
        (
            wire::API,
            "POST",
            "/api/sandbox/one/stop",
            RequestClass::Write,
        ),
        (
            wire::API,
            "DELETE",
            "/api/sandbox/one",
            RequestClass::Destructive,
        ),
        (
            wire::ANALYTICS,
            "GET",
            "/organization/one/usage/sandbox",
            RequestClass::Read,
        ),
        (
            wire::PROXY,
            "POST",
            "/toolbox/one/process/session",
            RequestClass::Write,
        ),
        (
            wire::PROXY,
            "POST",
            "/toolbox/one/process/session/one/exec",
            RequestClass::Write,
        ),
        (
            wire::PROXY,
            "GET",
            "/toolbox/one/process/session/one/command/one",
            RequestClass::Read,
        ),
        (
            wire::PROXY,
            "GET",
            "/toolbox/one/process/session/one/command/one/logs",
            RequestClass::Read,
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

/// The worked prices: the run, 15 minutes idle and a minute at each end, and a day of the disk of a stopped box that is
/// not deleted, in millionths of a dollar.
#[test]
fn the_maximum_is_the_tariff_over_the_whole_time_a_box_can_stand() {
    for (cpu, memory_gib, disk_gib, hours, expected) in [
        (4, 8, 10, 1, 438_693),
        (4, 8, 10, 4, 1_433_913),
        (2, 4, 10, 1, 226_173),
        (4, 8, 5, 1, 425_040),
    ] {
        let size = Size {
            cpu,
            memory_gib,
            disk_gib,
        };
        let facts = price::facts(size, hours * 3_600_000, Moment(0)).unwrap();
        assert_eq!(price::maximum(&facts), Some(expected));
    }
    let size = |disk_gib| Size {
        cpu: 4,
        memory_gib: 8,
        disk_gib,
    };
    assert_eq!(price::stopped_per_hour(size(5)), Some(0));
    assert_eq!(price::stopped_per_hour(size(10)), Some(540));
    assert_eq!(price::facts(size(u64::MAX), 1, Moment(0)), None);
    assert_eq!(price::facts(size(10), u64::MAX, Moment(0)), None);
}

/// The armed end came too late and the delete a day after the stop: 75 minutes of the whole rate and 24 hours of the
/// disk alone are still within the maximum, which they were not when a stop was taken for a delete.
#[test]
fn a_delete_that_comes_a_day_late_is_paid_for() {
    let size = Size {
        cpu: 4,
        memory_gib: 8,
        disk_gib: 10,
    };
    let cost = |rate: Option<u64>, ms| money::for_time(rate.unwrap(), ms, 1_000, 0).unwrap();
    let ran = cost(price::running_per_hour(size), 75 * 60_000);
    let stood = cost(price::stopped_per_hour(size), 24 * 3_600_000);
    assert_eq!((ran, stood, ran + stood), (414_675, 12_960, 427_635));
    let facts = price::facts(size, 3_600_000, Moment(0)).unwrap();
    assert_eq!(facts.storage_max, stood);
    let without = facts.run_max + facts.startup_max + facts.teardown_max;
    assert!(without == 425_733 && without < ran + stood);
    assert!(price::maximum(&facts).unwrap() >= ran + stood);
}

proptest! {
    /// The maximum is never under the tariff over the whole span and the disk after it, and never above that by more
    /// than a rounding of each of its four parts.
    #[test]
    fn the_maximum_covers_every_end_of_a_box(
        cpu in 1u32..64, memory_gib in 1u64..512, disk_gib in 0u64..4_096, run_ms in 1u64..86_400_000,
    ) {
        let size = Size { cpu, memory_gib, disk_gib };
        let facts = price::facts(size, run_ms, Moment(0)).unwrap();
        let maximum = u128::from(price::maximum(&facts).unwrap());
        let rate = u128::from(price::running_per_hour(size).unwrap());
        let disk = u128::from(price::stopped_per_hour(size).unwrap());
        let disk = disk * u128::from(guard::DELETED_WITHIN_MS);
        let exact = rate * u128::from(price::span_ms(run_ms).unwrap()) + disk;
        prop_assert!(maximum * 3_600_000 >= exact);
        let second = rate * 1_000;
        prop_assert!(maximum * 3_600_000 <= exact + second + 4 * 3_600_000);
        let stopped = price::stopped_per_hour(size).unwrap();
        prop_assert!(stopped < price::running_per_hour(size).unwrap());
    }
}

#[test]
fn a_box_is_made_only_with_an_idle_stop_and_a_delete_at_its_stop() {
    const DAY: u64 = guard::DELETED_WITHIN_MS;
    assert_eq!(DAY, 86_400_000);
    let end = |idle_stop_ms, delete_after_stop_ms| {
        guard::stop_minutes(&TerminationMode::IdleStopPlusArmedGuard {
            idle_stop_ms,
            delete_after_stop_ms,
        })
    };
    assert_eq!(
        (end(900_000, DAY), end(1_800_000, DAY)),
        (Some(15), Some(30))
    );
    for (idle, kept) in [
        (0, DAY),
        (840_000, DAY),
        (900_001, DAY),
        // Another bound on the disk is not the one that was priced, a shorter one too.
        (900_000, 0),
        (900_000, DAY + 1),
        (900_000, u64::MAX),
    ] {
        assert_eq!(end(idle, kept), None, "{idle} {kept}");
    }
    assert_eq!(
        guard::stop_minutes(&TerminationMode::ProviderHardEnd { run_ms: 900_000 }),
        None
    );
}

/// The room between the floors holds an hour of 25 boxes of 4 vCPUs, and not of 50.
#[test]
fn the_floors_hold_what_the_meter_does_not_show_yet() {
    let (stop_new, end_all) = (guard::STOP_NEW_FLOOR, guard::END_ALL_FLOOR);
    assert_eq!((stop_new, end_all), (30_000_000, 15_000_000));
    assert_eq!(guard::unseen(&[331_740; 25]), Some(8_293_500));
    assert!(guard::floors_hold(stop_new, end_all, &[331_740; 25]));
    assert!(!guard::floors_hold(stop_new, end_all, &[331_740; 50]));
    assert!(!guard::floors_hold(end_all, stop_new, &[]));
    assert!(!guard::floors_hold(stop_new, end_all, &[u64::MAX, 1]));
}

/// A price is read by its digits, a small one too, and rounded up.
#[test]
fn a_price_is_read_as_it_is_written() {
    let read = |price: &str| {
        let body = format!(
            r#"[{{"sandboxId":"sbx-0001","firstStart":"2027-01-01T10:00:00Z",
            "lastEnd":"2027-01-01T10:42:00Z","totalPrice":{price}}}]"#
        );
        let far = FarAnswer {
            status: 200,
            body: body.into_bytes(),
            ..FarAnswer::default()
        };
        wire::spent_seen(&far).map(|rows| rows[0].amount)
    };
    for (price, expected) in [
        ("0.2318", Some(231_800)),
        ("12", Some(12_000_000)),
        ("0.0000001", Some(1)),
        ("0.0000054", Some(6)),
        ("5.4e-6", Some(6)),
        ("0", Some(0)),
        ("-0.1", None),
        ("1e30", None),
        ("\"0.2318\"", None),
        ("null", None),
    ] {
        assert_eq!(read(price), expected, "{price}");
    }
}
