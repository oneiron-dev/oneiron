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
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    assert!(
        d.keys
            .iter()
            .filter(|k| !owner_open.contains(&k.name))
            .all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky),
        "a lane's seconds are no money: no key is risky"
    );
    let int = |name: &core_pack_api::base::register::Name| d.keys.iter().find(|k| &k.name == name).and_then(|k| k.default.as_int());
    assert_eq!(int(&crate::keys::ALLOWANCE), Some(0), "no lane until the Owner sets it");
    assert_eq!(int(&crate::keys::REVIEW_OVERDUE_AFTER), Some(604_800), "seven days");
    assert_eq!(int(&crate::keys::HOLD_TTL), Some(259_200));
}

/// The preset is a file of values of keys this pack declares, each of the key's own type and inside its bounds: the
/// policy it spells passes the policy's own check.
#[test]
fn the_preset_names_only_declared_keys_and_its_values_pass_the_policys_check() {
    use core_pack_api::decls::setting::Value;
    let d = declaration();
    let text = std::str::from_utf8(crate::declaration::PRESET).expect("the preset is text");
    // The file is read here as lines of `"key": value` inside its "values" object: no JSON reader is brought for it.
    let values = text.split("\"values\": {").nth(1).and_then(|rest| rest.split('}').next()).expect("the values object");
    let mut read: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for line in values.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (key, value) = line.trim_end_matches(',').split_once(": ").expect("a key and its value");
        let key = key.trim_matches('"');
        let decl = d.keys.iter().find(|k| k.name.as_str() == key).unwrap_or_else(|| panic!("{key} is a key of the pack"));
        let fits = match &decl.default {
            Value::Int(_) => value.parse::<i64>().is_ok(),
            Value::Bool(_) => value.parse::<bool>().is_ok(),
            // A list of this pack's keys in the preset holds whole numbers: each is read.
            Value::List(_) => value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).is_some_and(|items| items.split(',').all(|n| n.trim().parse::<u64>().is_ok())),
            Value::Name(_) => value.starts_with('"'),
            _ => false,
        };
        assert!(fits, "{key}: {value} is of the key's type");
        read.insert(key, value.trim_end_matches(','));
    }
    assert_eq!(read.len(), 13);
    // The policy is made of the values READ, and checked as the mint checks it.
    let int = |key: &str| read[key].parse::<u64>().expect("a whole number");
    let int32 = |key: &str| u32::try_from(int(key)).expect("a small number");
    let mut policy = crate::policy::tests::policy();
    (policy.period_secs, policy.allowance_secs) = (int("lane.period"), int("lane.allowance"));
    policy.rung_caps_secs = read["lane.rungs"].trim_matches(['[', ']']).split(',').map(|n| n.trim().parse().expect("a cap")).collect();
    (policy.pinned_per_mille, policy.floor_arms, policy.seat_cap) = (int32("lane.pinned"), int32("lane.floor.arms"), int32("lane.seat_cap"));
    (policy.reserve_floors, policy.new_idea_slots, policy.window_periods) = (int32("lane.reserve"), int32("lane.new_idea.slots"), int32("lane.window_periods"));
    let seats = crate::policy::SeatCounts { pinned: 2, unpinned: u64::from(policy.seat_cap), new_ideas: u64::from(policy.new_idea_slots) };
    assert_eq!(policy.check(core_pack_api::rows::scope::Moment(0), seats), Ok(()));
}

/// The door "the vault's list fails closed when the core cannot read it": the core gives `lane.managed_offers` its
/// declared strictest where the vault's slot cannot be read (SG-2) and where two heads of it meet at the vault with no
/// value below both. That value says every offer is managed: an order with no claim, bound to no machine or bound to
/// one, is skipped, naming why. The plain empty list (the default, or the Owner's) still lets the order run.
#[test]
fn the_strictest_of_the_vaults_managed_offers_skips_an_unclaimed_order_and_the_empty_list_lets_it_run() {
    use core_pack_api::HookOutcome;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::decls::setting::Value;
    let d = declaration();
    let key = d.keys.iter().find(|k| k.name == crate::keys::MANAGED_OFFERS).expect("declared");
    let not_read = |outcome: Result<HookOutcome, _>| match outcome {
        Ok(HookOutcome::Skip { reason }) => reason.starts_with(crate::words::MANAGED_OFFERS_NOT_READ.as_str()),
        _ => false,
    };
    assert!(not_read(crate::body::judge_unclaimed_order(&key.strictest, || Ok(Vec::new()))), "an unread or conflicted vault slot lets no order with no claim through");
    let machine = Id::of(Purpose::new("lane.test"), &[&[1]]);
    assert!(not_read(crate::body::judge_unclaimed_order(&key.strictest, || Ok(vec![machine]))), "every offer stands as managed, so a bound order too");
    assert!(matches!(crate::body::managed_offers(&key.strictest), crate::body::ManagedOffers::Every), "a lane's own list lies inside it");
    assert_eq!(crate::body::judge_unclaimed_order(&key.default, || Ok(Vec::new())), Ok(HookOutcome::Continue), "no offer managed by default");
    assert_eq!(crate::body::judge_unclaimed_order(&Value::List(Vec::new()), || Ok(Vec::new())), Ok(HookOutcome::Continue), "the Owner's empty list lets it run");
}

/// The input of `gpu.order.place` as this pack reads it, against that pack's own form, byte for byte: with a
/// request and without, with a caller's key after it, and a form that is not an order.
// NAMES[gpu-jobs]
#[test]
fn the_machines_an_order_is_bound_to_are_read_from_the_bytes_of_the_gpu_packs_own_form() {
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
    assert_eq!(crate::body::machines_order_is_bound_to(&bytes), Some(vec![id(1), id(2)]), "the limits bind; the wish does not");
    let keyed = postcard::to_allocvec(&(order.clone(), b"a caller's key".to_vec())).expect("the form encodes");
    assert_eq!(crate::body::machines_order_is_bound_to(&keyed), Some(vec![id(1), id(2)]), "a caller's key after the order is read past");
    order.request = None;
    order.limits = Limits::default();
    order.wishes = Wishes::default();
    assert_eq!(crate::body::machines_order_is_bound_to(&postcard::to_allocvec(&order).expect("the form encodes")), Some(Vec::new()), "an order bound to no machine");
    assert_eq!(crate::body::machines_order_is_bound_to(&[0xff, 0xff]), None);
}

mod properties {





    use proptest::prelude::*;


    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
    }
}

/// Two cases of the old tree's own tests of the mint, held against the ported division.
mod old_mint_cases {





}

/// Cases of the old tree's own tests of the draw order, held against the ported room; and the room's promise as a
/// property: no sequence of asks overdraws a pool.
mod old_draw_order_cases {
    use crate::division::tests::{id, seat};
    use crate::division::{PeriodDivision, SeatTerms, divide_period};
    use crate::policy::tests::policy;
    use crate::policy::{LanePolicy, PinnedMode, RuleRef, ShareRule, Track};
    use crate::room::{DrawAsk, DrawPurpose, PeriodRoom, Pool, plan_draws};
    use proptest::prelude::*;

    const RULE: RuleRef = RuleRef { rule: ShareRule::Payoff, version: 1 };

    fn seats() -> Vec<SeatTerms> {
        vec![seat(10, Track::Demand), seat(11, Track::Demand), seat(20, Track::Interest), seat(30, Track::NewIdea)]
    }

    fn period(mode: PinnedMode) -> PeriodDivision {
        let policy = LanePolicy { pinned_mode: mode, ..policy() };
        divide_period(id(1), 0, &policy, &seats(), &Default::default(), None).expect("the mint")
    }

    fn claim(arm: u8, family: u8, track: Track, rung: u8, secs: u64) -> DrawAsk {
        DrawAsk { arm: id(arm), family: id(family), track, purpose: DrawPurpose::Claim { rung }, secs }
    }

    /// "Exclusive mode keeps an interest arm out of the market": past the pinned pool nothing fits.
    #[test]
    fn exclusive_mode_keeps_an_interest_arm_out_of_the_market() {
        let period = period(PinnedMode::Exclusive);
        let room = PeriodRoom::fold(&period, &seats(), &[]);
        let pinned = room.left(Pool::Pinned);
        assert!(plan_draws(&room, &claim(70, 20, Track::Interest, 2, pinned)).is_ok());
        let over = plan_draws(&room, &claim(70, 20, Track::Interest, 2, pinned + 1)).expect_err("one second past the pinned pool");
        assert_eq!(over.fits, pinned);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
    }
}

/// A stored form is positional: a claim with no binding reads back as it was written (a field skipped when empty
/// made such a row unreadable, and a scan dropped it).
#[test]
fn a_claim_row_with_no_binding_reads_back_as_written() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    let id = |n: u8| Id::of(Purpose::new("lane.test_row"), &[&[n]]);
    let row = crate::forms::ClaimRow { arm: id(1), family: id(2), rung: 1, period: 0, order: None, charged: None, binding: None };
    let back: crate::forms::ClaimRow = postcard::from_bytes(&postcard::to_allocvec(&row).expect("a row encodes")).expect("the row reads back");
    assert_eq!(back, row);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 8095d7e0cda2cdc3d529229a9d07f1f33720d8af8875aca1d0fdd9bf98610a82",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
