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
    use crate::division::tests::{id, seat};
    use crate::division::{ScoredRung, SettledClaim, SettledTally, divide_period, seat_counts, window_tallies};
    use crate::policy::tests::policy;
    use crate::policy::{PeriodClock, RuleRef, ShareRule, Track, bounds};
    use core_pack_api::rows::scope::Moment;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn rule_sets() -> impl Strategy<Value = Vec<RuleRef>> {
        let one = |rule| vec![RuleRef::current(rule)];
        prop_oneof![
            Just(one(ShareRule::Payoff)),
            Just(one(ShareRule::Even)),
            Just(one(ShareRule::Proposed)),
            Just(vec![RuleRef::current(ShareRule::Posterior), RuleRef::current(ShareRule::Even)]),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Nothing is counted by the order of arrival: the same seats and tallies, handed in another order, give the
        /// same period, field for field, and its pools sum to the allowance.
        #[test]
        fn the_same_seats_in_any_order_give_the_same_division_and_it_balances(
            allowance_secs in 10_000u64..=(1 << 40),
            pinned_per_mille in 0u32..999,
            floor_arms in 0u32..=4,
            tracks in proptest::collection::vec(any::<bool>(), 1..8),
            wins in proptest::collection::vec(0u64..50, 8),
            rules in rule_sets(),
            turn in 0usize..8,
        ) {
            let mut p = policy();
            p.allowance_secs = allowance_secs;
            p.pinned_per_mille = pinned_per_mille;
            p.floor_arms = floor_arms;
            p.rules = rules;
            p.posterior_evidence = 15;
            p.posterior_slots = 16;
            let seats: Vec<_> = tracks.iter().enumerate().map(|(n, demand)| seat(n as u8 + 1, if *demand { Track::Demand } else { Track::Interest })).collect();
            let tallies: BTreeMap<_, _> = seats.iter().enumerate().map(|(n, s)| (s.family, SettledTally { wins: wins[n], losses: wins[7 - n], cost_secs: 100 * wins[n] + 1, invalid_secs: 0 })).collect();
            prop_assume!(p.check(Moment(0), seat_counts(&p, &seats, 3)).is_ok());
            let proposal = [(seats[0].family, 1u64)];
            let first = divide_period(id(200), 3, &p, &seats, &tallies, Some(&proposal)).expect("a policy inside its bounds divides");
            prop_assert!(first.balances());
            let mut turned = seats.clone();
            turned.rotate_left(turn % seats.len());
            turned.reverse();
            let second = divide_period(id(200), 3, &p, &turned, &tallies, Some(&proposal)).expect("the same seats divide again");
            prop_assert_eq!(first, second);
        }

        /// The period clock: a moment lies inside the bounds of the period that holds it, and the next period starts
        /// where it ends.
        #[test]
        fn a_moment_lies_inside_the_bounds_of_the_period_that_holds_it(period_secs in bounds::PERIOD_SECS, at in 0u64..4_000_000_000_000) {
            let clock = PeriodClock { anchor: Moment(0), period_secs };
            let index = clock.index_at(Moment(at)).expect("a moment of this century is in range");
            let (start, end) = clock.bounds(index).expect("its period has bounds");
            prop_assert!(start.0 <= at && at < end.0);
            prop_assert_eq!(clock.bounds(index + 1).map(|(next, _)| next), Some(end));
            prop_assert_eq!(clock.window_of(index + 1, 1), Some((start, end)));
        }

        /// A window's tallies do not depend on the order its rows arrive in.
        #[test]
        fn the_tallies_of_a_window_are_the_same_in_any_order_of_its_rows(rows in proptest::collection::vec((0u8..4, 0u64..1_000, 0u64..2_000, any::<bool>()), 0..24)) {
            let claims: Vec<SettledClaim> = rows.iter().map(|(family, secs, at, invalid)| SettledClaim { family: id(*family), charged_secs: *secs, ended_at: Moment(*at), rung_closed_invalid: *invalid }).collect();
            let rungs: Vec<ScoredRung> = rows.iter().map(|(family, _, at, won)| ScoredRung { family: id(*family), won: *won, at: Moment(*at) }).collect();
            let window = (Moment(500), Moment(1_500));
            let (mut claims_back, mut rungs_back) = (claims.clone(), rungs.clone());
            claims_back.reverse();
            rungs_back.reverse();
            prop_assert_eq!(window_tallies(window, &claims, &rungs), window_tallies(window, &claims_back, &rungs_back));
        }

        /// Hostile bytes: whatever stands in the place of an order, the reader answers and does not stop.
        #[test]
        fn bytes_that_are_no_order_are_answered_and_never_stop_the_reader(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
            let _ = crate::body::machines_order_is_bound_to(&bytes);
        }
    }
}

/// Two cases of the old tree's own tests of the mint, held against the ported division.
mod old_mint_cases {
    use crate::division::divide_period;
    use crate::division::tests::{id, seat};
    use crate::policy::tests::policy;
    use crate::policy::{LanePolicy, PinnedMode, Track};
    use std::collections::BTreeSet;

    /// The first lane's preset (`presets/fortnight-of-96-hours.json`).
    fn first_lane() -> LanePolicy {
        let mut p = policy();
        (p.period_secs, p.allowance_secs, p.rung_caps_secs) = (1_209_600, 345_600, vec![1_800, 10_800, 172_800]);
        (p.pinned_per_mille, p.floor_arms, p.seat_cap, p.reserve_floors, p.new_idea_slots, p.window_periods) = (333, 2, 6, 1, 4, 3);
        p
    }

    fn five_families() -> Vec<crate::division::SeatTerms> {
        vec![seat(10, Track::Demand), seat(11, Track::Demand), seat(12, Track::Demand), seat(20, Track::Interest), seat(21, Track::Interest)]
    }

    /// The old case "the lane numbers give the designed pools": three demand and two interest families under the
    /// first lane's preset. Every pool is the old tree's, but for the pinned third: the old lane pinned 1 part of 3
    /// (115,200 s) and the key `lane.pinned` is per mille, so 333 pins 115,084 s; the 116 s stand on the other side.
    #[test]
    fn the_first_lanes_numbers_give_the_old_trees_designed_pools_but_for_the_third_stated_per_mille() {
        const FLOOR: u64 = 3_600;
        let division = divide_period(id(1), 0, &first_lane(), &five_families(), &Default::default(), None).expect("the mint");
        assert_eq!((division.pinned_secs, division.unpinned_secs), (115_200 - 116, 230_400 + 116));
        assert_eq!(division.reserve, (FLOOR, FLOOR));
        assert_eq!(division.new_idea_pool, 14_400, "four slots of one floor");
        assert_eq!((division.pinned_pool, division.market_pool), (104_400 - 116, 201_600 + 116));
        assert_eq!(division.floors.len(), 5);
        assert!(division.floors.iter().all(|floor| floor.secs == FLOOR));
        assert_eq!((division.split_remainder, division.tables[0].unallocated), (0, 0));
        assert!(division.balances(), "the pools sum to the allowance");
    }

    /// The old case "the pinned mode decides who shares the market pool": floor plus market, every demand and
    /// interest seat and no new idea; exclusive, the unpinned side only.
    #[test]
    fn the_pinned_mode_decides_who_shares_the_market_pool() {
        let mut seats = five_families();
        seats.push(seat(30, Track::NewIdea));
        let sharing = |mode| -> BTreeSet<_> {
            let policy = LanePolicy { pinned_mode: mode, ..first_lane() };
            let division = divide_period(id(1), 0, &policy, &seats, &Default::default(), None).expect("the mint");
            division.tables[0].ceilings.iter().map(|(family, _)| *family).collect()
        };
        assert_eq!(sharing(PinnedMode::FloorPlusMarket), [10, 11, 12, 20, 21].map(id).into_iter().collect());
        assert_eq!(sharing(PinnedMode::Exclusive), [10, 11, 12].map(id).into_iter().collect());
    }
}

/// Cases of the old tree's own tests of the draw order, held against the ported room; and the room's promise as a
/// property: no sequence of asks overdraws a pool.
mod old_draw_order_cases {
    use crate::division::tests::{id, seat};
    use crate::division::{PeriodDivision, SeatTerms, divide_period};
    use crate::policy::tests::policy;
    use crate::policy::{LanePolicy, PinnedMode, RuleRef, ShareRule, Track};
    use crate::room::{ClaimCharge, Draw, DrawAsk, DrawPurpose, DrawSource, PeriodRoom, Pool, SpendRow, plan_draws};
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

    /// "An interest arm draws the market only after the pinned pool."
    #[test]
    fn an_interest_arm_draws_the_market_only_after_the_pinned_pool() {
        let period = period(PinnedMode::FloorPlusMarket);
        let room = PeriodRoom::fold(&period, &seats(), &[]);
        let pinned = room.left(Pool::Pinned);
        assert!(pinned > 0 && room.left(Pool::Market { family: id(20), rule: RULE }) > 0);
        let draws = plan_draws(&room, &claim(70, 20, Track::Interest, 2, pinned + 5)).expect("it fits");
        assert_eq!(draws, vec![Draw { source: DrawSource::Pinned, secs: pinned }, Draw { source: DrawSource::Market { rule: RULE }, secs: 5 }]);
        // "The pinned share is never drawn by a demand arm."
        let demand = plan_draws(&room, &claim(71, 10, Track::Demand, 2, 100)).expect("it fits");
        assert!(demand.iter().all(|draw| draw.source != DrawSource::Pinned));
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

    /// "A new idea arm never draws the pinned or the market pool": its slot at rung 1, nothing at a later rung.
    #[test]
    fn a_new_idea_arm_never_draws_the_pinned_or_the_market_pool() {
        let period = period(PinnedMode::FloorPlusMarket);
        let room = PeriodRoom::fold(&period, &seats(), &[]);
        let slot = room.left(Pool::Floor { family: id(30) });
        assert!(slot > 0);
        let draws = plan_draws(&room, &claim(72, 30, Track::NewIdea, 1, slot)).expect("its slot");
        assert_eq!(draws, vec![Draw { source: DrawSource::Floor, secs: slot }]);
        assert_eq!(plan_draws(&room, &claim(72, 30, Track::NewIdea, 1, slot + 1)).expect_err("past its slot").fits, slot);
        let later = plan_draws(&room, &claim(72, 30, Track::NewIdea, 2, 1)).expect_err("a new idea draws at rung 1 only");
        assert_eq!((later.short, later.fits), (None, 0));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// "Every pool conserves its seconds": whatever asks arrive, in whatever order, what was planned never takes
        /// more from a pool than the pool holds, a refused ask was larger than what fitted, and all that was taken
        /// is at most the allowance.
        #[test]
        fn no_sequence_of_asks_overdraws_a_pool(asks in proptest::collection::vec((0usize..4, 1u8..3, 1u64..60_000), 1..40), exclusive in any::<bool>()) {
            let period = period(if exclusive { PinnedMode::Exclusive } else { PinnedMode::FloorPlusMarket });
            let seats = seats();
            let mut rows: Vec<SpendRow> = Vec::new();
            let mut taken = 0u64;
            for (n, (who, rung, secs)) in asks.iter().enumerate() {
                let seat = &seats[*who];
                let ask = DrawAsk { arm: id(100 + n as u8), family: seat.family, track: seat.track, purpose: DrawPurpose::Claim { rung: *rung }, secs: *secs };
                let room = PeriodRoom::fold(&period, &seats, &rows);
                match plan_draws(&room, &ask) {
                    Ok(draws) => {
                        prop_assert_eq!(draws.iter().map(|draw| draw.secs).sum::<u64>(), *secs);
                        taken += secs;
                        rows.push(SpendRow::Claim { arm: ask.arm, family: ask.family, period: 0, draws, charge: ClaimCharge::Held });
                    }
                    Err(no_room) => prop_assert!(no_room.fits < *secs),
                }
            }
            let room = PeriodRoom::fold(&period, &seats, &rows);
            let mut pools = vec![Pool::Pinned];
            for seat in &seats {
                pools.push(Pool::Floor { family: seat.family });
                pools.push(Pool::Market { family: seat.family, rule: RULE });
            }
            let mut used = 0u64;
            for pool in pools {
                prop_assert!(room.used(pool) <= room.capacity(pool), "{:?} holds {} and {} were taken", pool, room.capacity(pool), room.used(pool));
                prop_assert_eq!(room.left(pool), room.capacity(pool) - room.used(pool));
                used += room.used(pool);
            }
            prop_assert_eq!(used, taken);
            prop_assert!(taken <= period.policy.allowance_secs);
        }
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
