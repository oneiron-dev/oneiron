use crate::price::{self, Size, Tariff};
use crate::{PACK, body, declaration, guard, verbs, wire, words};
use core_pack::validate;
use core_pack_api::decls::secret::{Destination, RequestClass};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Callers, CompiledBody, Declaration, FarAnswer, FormNames};
use core_secret::broker::{Classified, OutsideRequest, classify_for};
use forms_compute::IsolationTier;
use forms_compute::names::{RENT, op, words as said};
use proptest::prelude::*;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.1.0 794b0f90f7df681a76e54120b6a8f57c3ebdb222973a5d0a8fed2dd30edae539",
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

fn answered(body: &str) -> FarAnswer {
    FarAnswer {
        status: 200,
        body: body.as_bytes().to_vec(),
        ..FarAnswer::default()
    }
}

/// Made-up prices.
fn tariff() -> Tariff {
    let text = r#"{ "tariff": "modal-2026-12", "dated": "2026-12-01", "currency": "USD", "quantum_s": 1,
        "cpu_per_vcpu_hour_usd": "0.0500", "ram_per_gib_hour_usd": "0.0100",
        "gpu_per_hour_usd": { "t4": "0.5900", "l4": "0.8000", "a10g": "1.1000", "l40s": "1.9000",
            "a100": "2.5000", "h100": "3.5000", "h200": "4.5000" },
        "control_app_per_container_hour_usd": "0.0500", "control_app_bound_s_per_call": 2 }"#;
    wire::tariff_seen(&answered(text)).expect("the tariff reads")
}

fn size(vcpus: u32, gib: u64, gpu: Option<&'static str>) -> Size {
    Size {
        vcpus,
        memory_mib: gib * 1_024,
        gpu,
    }
}

/// The worked prices: the run, 10 seconds to start and 5 to end, in millionths of a dollar.
#[test]
fn the_maximum_is_the_tariff_over_the_whole_time_a_box_can_stand() {
    let tariff = tariff();
    for (size, run_s, expected) in [
        (size(8, 16, None), 3_600, 562_334),
        (size(4, 16, Some("t4")), 1_800, 478_959),
        (size(8, 32, Some("a100")), 3_600, 3_233_417),
        (size(4, 16, Some("h100")), 600, 659_417),
        (size(8, 32, Some("l40s")), 3_600, 2_630_917),
        (size(4, 16, Some("l4")), 3_600, 1_164_834),
        (size(4, 16, Some("a10g")), 3_600, 1_466_084),
    ] {
        let facts = price::facts(&tariff, &size, run_s * 1_000, Moment(0)).unwrap();
        assert_eq!(price::maximum(&facts), Some(expected), "{size:?}");
    }
    // One with no price is not free, and neither is a list of zeros.
    let unpriced = size(1, 1, Some("b200"));
    assert_eq!(price::facts(&tariff, &unpriced, 1, Moment(0)), None);
    let free = Tariff {
        vcpu_hour: 0,
        gib_hour: 0,
        ..tariff.clone()
    };
    assert_eq!(price::facts(&free, &size(1, 1, None), 1, Moment(0)), None);
    assert_eq!(
        price::facts(&tariff, &size(1, 1, None), u64::MAX, Moment(0)),
        None
    );
}

/// The control app costs beside the boxes. A call is bounded and rounded up by itself.
#[test]
fn a_call_to_the_control_app_has_a_small_bound() {
    let tariff = tariff();
    assert_eq!(price::control_app(&tariff, 1), Some(28));
    assert_eq!(price::control_app(&tariff, 288), Some(8_064));
    assert!(guard::control_app_bounded(&tariff));
    let held = |control_call_s| Tariff {
        control_call_s,
        ..tariff.clone()
    };
    assert!(guard::control_app_bounded(&held(144)));
    assert!(!guard::control_app_bounded(&held(145)));
    assert!(!guard::control_app_bounded(&held(u64::MAX)));
}

/// Strictly under two to the fortieth bytes, or the Owner's own cap where that is less.
#[test]
fn the_volume_cap_is_exclusive() {
    const T: u64 = 1 << 40;
    let fits = |peaks: &[u64], pending, growth, margin, cap| {
        guard::volumes_fit(peaks, pending, growth, margin, cap)
    };
    for (total, expected) in [(T - 1, true), (T, false), (T + 1, false)] {
        assert_eq!(fits(&[total], 0, 0, 0, u64::MAX), expected);
        assert_eq!(fits(&[total - 30, 10], 5, 5, 10, T), expected);
        assert_eq!(fits(&[], 0, total, 0, T + 2), expected);
    }
    assert!(fits(&[99], 0, 0, 0, 100) && !fits(&[99], 0, 1, 0, 100));
    assert!(!fits(&[u64::MAX], 1, 0, 0, u64::MAX) && !fits(&[], 0, 0, 0, 0));
    assert_eq!((guard::cap(u64::MAX), guard::cap(5)), (T, 5));
}

#[test]
fn any_bill_ends_all_and_the_fence_is_a_container() {
    assert!(guard::billed_flags(0).is_empty());
    for flag in [said::END_ALL, said::UNCOVERED_COST, words::BILLED] {
        assert!(guard::billed_flags(1).contains(&flag));
    }
    assert_eq!(guard::ISOLATION, IsolationTier::Container);
}

proptest! {
    /// The maximum is the price of the whole span rounded up once, and its parts never come to less.
    #[test]
    fn the_maximum_covers_the_whole_span(
        vcpus in 1u32..128, gib in 1u64..336, gpu in 0usize..8, run_ms in 1u64..86_390_000,
    ) {
        let gpu = price::GPUS.get(gpu).map(|one| one.0);
        let (tariff, gpu) = (tariff(), gpu.filter(|one| *one != "b200"));
        let size = size(vcpus, gib, gpu);
        let facts = price::facts(&tariff, &size, run_ms, Moment(0)).unwrap();
        let maximum = u128::from(price::maximum(&facts).unwrap());
        let rate = u128::from(price::per_hour(&tariff, &size).unwrap());
        let billed = u128::from(price::span_ms(run_ms).unwrap().div_ceil(1_000)) * 1_000;
        prop_assert_eq!(maximum, (rate * billed).div_ceil(3_600_000));
        let held = u128::from(price::timeout_s(run_ms).unwrap()) * 1_000;
        prop_assert!(held + u128::from(price::TEARDOWN_MS) <= billed);
    }

    /// No sum of volumes at the cap or over it fits, however it is made up.
    #[test]
    fn no_volumes_at_the_cap_fit(
        peaks in proptest::collection::vec(0u64..1 << 39, 0..6), pending in 0u64..1 << 38,
        growth in 0u64..1 << 38, margin in 0u64..1 << 30, cap in 0u64..1 << 41,
    ) {
        let all = peaks.iter().chain([&pending, &growth, &margin]);
        let total: u128 = all.map(|one| u128::from(*one)).sum();
        let fits = guard::volumes_fit(&peaks, pending, growth, margin, cap);
        prop_assert_eq!(fits, total < u128::from(cap.min(1 << 40)));
    }
}

/// A command's output is read by its bytes, and a text that is no hex is no output.
#[test]
fn an_output_is_read_whole_or_not_at_all() {
    let read = |out: &str| {
        let text = format!(
            r#"{{ "exec": "x", "state": "ended", "exit_code": 0, "took_ms": 1, "out_len": 9, "out": "{out}" }}"#
        );
        let id = core_pack_api::base::fingerprint::Id::of(crate::purposes::REQUEST, &[]);
        wire::exec_seen(&answered(&text), id, 0).map(|seen| seen.out)
    };
    for (text, expected) in [
        ("", Some(vec![])),
        ("66", Some(b"f".to_vec())),
        ("666f6f", Some(b"foo".to_vec())),
        ("00fbff", Some(vec![0, 0xfb, 0xff])),
        ("6", None),
        ("666", None),
        ("6g", None),
        ("66 6f", None),
    ] {
        assert_eq!(read(text), expected, "{text}");
    }
}

/// What the app and the pack each say of the same thing is the same.
#[test]
fn the_control_app_speaks_of_the_same_things() {
    let app = str::from_utf8(declaration::CONTROL_APP).unwrap();
    for (name, _) in price::GPUS {
        assert_eq!(app.matches(&format!("\"{name}\": \"")).count(), 2, "{name}");
    }
    assert!(app.contains("CAP_BYTES = 1 << 40 ") && guard::VOLUME_CAP_BYTES == 1 << 40);
    assert!(app.contains("cap = min(CAP_BYTES, owner_cap)"));
    assert!(app.contains("if total >= cap:"));
}
