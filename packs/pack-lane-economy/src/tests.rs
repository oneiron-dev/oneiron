//! The declaration, tried against the core's own check.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the lane economy's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn no_key_is_risky_and_a_lane_has_no_default_allowance() {
    let d = declaration();
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "a lane's seconds are no money: no key is risky");
    let int = |name: &core_pack_api::base::register::Name| d.keys.iter().find(|k| &k.name == name).and_then(|k| k.default.as_int());
    assert_eq!(int(&crate::keys::ALLOWANCE), Some(0), "no lane until the Owner sets it");
    assert_eq!(int(&crate::keys::REVIEW_OVERDUE_AFTER), Some(604_800), "seven days");
    assert_eq!(int(&crate::keys::HOLD_TTL), Some(259_200));
}

/// The input of `gpu.order.place` as this pack reads it, against that pack's own form, byte for byte: with a
/// request and without, with a caller's key after it, and a form that is not an order.
// NAMES[gpu-jobs]
#[test]
fn the_machines_of_an_order_are_read_from_the_bytes_of_the_gpu_packs_own_form() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use pack_gpu_jobs::forms::{DeviceClaim, Limits, OrderClass, PlaceArgs, Request, Sharing, Tool, Wait, Wishes};
    let id = |n: u8| Id::of(Purpose::new("lane.test"), &[&[n]]);
    let device = DeviceClaim { kind: Name::new("gpu"), count: 2, memory_mib: 16_000, features: vec!["fp16".into()], sharing: Sharing::Shared };
    let request = Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, devices: vec![device], tools: vec![Tool { name: "cc".into(), version: String::new() }], whole_machine: true };
    let mut order = PlaceArgs {
        workload: id(9),
        request: Some(request),
        cutoff_ms: Some(60_000),
        limits: Limits { machines: vec![id(1), id(2)], devices: vec!["gpu0".into()], caps: Vec::new() },
        wishes: Wishes { machine: Some(id(3)), ..Wishes::default() },
        class: OrderClass::Background,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    };
    let bytes = postcard::to_allocvec(&order).expect("the form encodes");
    assert_eq!(crate::body::machines_of_order(&bytes), Some(vec![id(1), id(2), id(3)]));
    let keyed = postcard::to_allocvec(&(order.clone(), b"a caller's key".to_vec())).expect("the form encodes");
    assert_eq!(crate::body::machines_of_order(&keyed), Some(vec![id(1), id(2), id(3)]), "a caller's key after the order is read past");
    order.request = None;
    order.limits = Limits::default();
    order.wishes = Wishes::default();
    assert_eq!(crate::body::machines_of_order(&postcard::to_allocvec(&order).expect("the form encodes")), Some(Vec::new()), "an order that names no machine");
    assert_eq!(crate::body::machines_of_order(&[0xff, 0xff]), None);
}
