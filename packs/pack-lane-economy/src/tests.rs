use crate::{body, declaration, forms::ClaimRow, gpu, hooks, keys, offer_of_machine, ports, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::{
    grant::owner_open_key,
    setting::{SetBy, Value},
};
use core_pack_api::rows::scope::Place;
use core_pack_api::{CompiledBody, FormNames, HookOutcome, HookPoint, Phase, Reach, forms::Walked};
use proofs_host::{
    decode, frame,
    models::{Rows, call_of_a_person, encode, id},
};

#[test]
fn no_risky_lane_keys_no_default_allowance_and_no_publication_port() {
    let d = declaration();
    let key = |name| d.keys.iter().find(|k| k.name == name).unwrap();
    let openings: Vec<_> = d.verbs.iter().filter_map(|v| owner_open_key(v.name.as_str())).collect();
    assert!(d.keys.iter().all(|k| openings.contains(&k.name) || k.set_by != SetBy::Risky));
    assert_eq!(key(keys::ALLOWANCE).default.as_int(), Some(0));
    assert_eq!(key(keys::REVIEW_OVERDUE_AFTER).default.as_int(), Some(604_800));
    assert_eq!(key(keys::HOLD_TTL).default.as_int(), Some(259_200));
    let [port] = d.ports_offered.as_slice() else { panic!("expected share_used only") };
    assert_eq!(port.name, ports::SHARE_USED);
    assert!(port.operations.iter().map(|op| op.reach).eq([Reach::Inside]));
    assert_eq!(d.ports_filled, [ports::SHARE_USED]);
    assert_eq!(d.requests, Default::default());
    let mut forms = FormNames::default();
    crate::forms(&mut forms);
    forms.against(&d).unwrap();
    assert!(forms.0.iter().all(|(_, kind)| matches!(kind, Walked::Form(_))));
}

// NAMES[gpu-jobs]. Exercise the hook against both published order forms.
#[test]
fn the_strictest_of_the_vaults_managed_offers_skips_an_unclaimed_order_and_the_empty_list_lets_it_run() {
    use pack_gpu_jobs::forms::{DeviceClaim, Limits, OrderClass, PlaceArgs, Request, Sharing, Tool, Wait, Wishes};
    let [a, b, wish] = ["a", "b", "wish"].map(id);
    let device = DeviceClaim {
        kind: Name::new("gpu"),
        count: 2,
        memory_mib: 16_000,
        features: vec!["fp16".into()],
        sharing: Sharing::Shared,
    };
    let request = Request {
        threads: 4,
        memory_mib: 8000,
        disk_mib: 1000,
        devices: vec![device],
        tools: vec![Tool { name: "cc".into(), version: String::new() }],
        whole_machine: true,
    };
    let mut order = PlaceArgs {
        workload: id("workload"),
        request: Some(request),
        cutoff_ms: Some(60_000),
        limits: Limits { machines: vec![a, b], devices: vec!["gpu0".into()], caps: vec![] },
        wishes: Wishes { machine: Some(wish), ..Default::default() },
        class: OrderClass::Background,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
    };
    let key = declaration().keys.into_iter().find(|k| k.name == keys::MANAGED_OFFERS).unwrap();
    let managed = |machine| Value::List(vec![Value::Text(offer_of_machine(&machine))]);
    let lane = body();
    let run = |verb, args: &[u8], list: Value| {
        let settings = [(keys::MANAGED_OFFERS, list)].into();
        let cx = call_of_a_person(Place::whole_world(id("home")), 1, settings);
        let point = HookPoint { verb, phase: Phase::Before, args: frame(args.to_vec()), result: None };
        lane.hook(&hooks::MANAGED_OFFER, &cx, &Rows::default(), &point)
    };
    let bound = encode(&order);
    let keyed = encode(&(order.clone(), b"a caller's key".to_vec()));
    order.request = None;
    order.limits = Limits::default();
    order.wishes = Wishes::default();
    let unbound = encode(&order);
    for (verb, args) in [(gpu::ORDER_PLACE, &bound), (gpu::ORDER_PLACE_OPEN, &keyed), (gpu::ORDER_PLACE, &unbound)]
    {
        let check = |list| run(verb.clone(), args, list).unwrap();
        for list in [key.default.clone(), Value::List(vec![])] {
            assert_eq!(check(list), [HookOutcome::Continue]);
        }
        let skipped = |list, word: Name| {
            let outcomes = check(list);
            let [HookOutcome::Skip { reason }] = outcomes.as_slice() else { panic!("expected skip {outcomes:?}") };
            assert!(reason.starts_with(word.as_str()), "{reason}");
        };
        skipped(key.strictest.clone(), words::MANAGED_OFFERS_NOT_READ);
        for machine in [a, b] {
            skipped(managed(machine), words::OFFER_MANAGED);
        }
        if args == &unbound {
            skipped(managed(wish), words::OFFER_MANAGED);
        } else {
            assert_eq!(check(managed(wish)), [HookOutcome::Continue]);
        }
    }
    assert_eq!(run(gpu::ORDER_PLACE, &[0xff, 0xff], managed(a)).unwrap_err().word, words::INPUT_UNREADABLE);
}

#[test]
fn a_claim_row_with_no_binding_reads_back_as_written() {
    let row = ClaimRow {
        arm: id("arm"),
        family: id("family"),
        rung: 1,
        period: 0,
        order: None,
        charged: None,
        binding: None,
    };
    // Each empty option occupies a byte, including the trailing result binding.
    let bytes = encode(&(row.arm, row.family, 1_u8, 0_u32, [0_u8; 3]));
    assert_eq!(encode(&row), bytes);
    assert_eq!(decode::<ClaimRow>(&bytes), row);
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 57d2dc7d2ecdacfc6895e1023f62d62fb0b8e53a4b8af97cc947285d4915898d",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
