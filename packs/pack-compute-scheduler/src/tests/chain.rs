//! Floors, ends, quotas and readings, each at its edge (CS-5).

use super::made_up::*;
use crate::forms::rent::{ComputeOffer, ResourceKind, ResourceRef};
use crate::forms::*;
use crate::ledger::chain::{self, Draw, Short, Tail, Tranche};
use crate::ledger::{
    Owed, Purse, Takes, UnderWay,
    fold::{Charge, Kind},
};
use crate::names::words;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;

const END: Moment = Moment(NOW.0 + 720 * HOUR);

fn held(bound: u64) -> Owed {
    Owed {
        effect: format!("held {bound}"),
        charge: Charge::Held {
            kind: Kind::Own,
            bound,
        },
        tail: None,
    }
}

/// One tranche that reads `has`, with `debits` under way, asked for `offer`.
fn one(
    has: u64,
    debits: u64,
    offer: &ComputeOffer,
    change: impl Fn(&mut BucketSnapshotRow, &mut FundingPolicyRow, &mut CreditBucketRow),
) -> (DomainStatus, Result<u64, Name>) {
    let (mut reading, mut policy, mut bucket) = (reading(&[has]), policy(), bucket("b", 1, END));
    change(&mut reading, &mut policy, &mut bucket);
    let purse = Purse {
        tranches: vec![(&bucket, &policy)],
        reading: Some(&reading),
        owed: vec![held(debits)],
        counts: vec![&reading],
        takes: Vec::new(),
    };
    let said = purse
        .admit(offer, 0, NOW)
        .map(|(_, reached)| reached.left_above_floor);
    (purse.status(NOW).0, said.map_err(|why| why.word))
}

#[test]
fn nothing_new_starts_at_a_floor_and_everything_ends_below_the_lower_one() {
    let as_is = |_: &mut BucketSnapshotRow, _: &mut FundingPolicyRow, _: &mut CreditBucketRow| {};
    // The floors are 100 and 50.
    let status = |left: u64| one(1_000, 1_000 - left, &offer(1), as_is);
    assert_eq!(status(101), (DomainStatus::Open, Ok(0)));
    assert_eq!(status(100), (DomainStatus::StopNew, Err(words::STOP_NEW)));
    assert_eq!(status(99), (DomainStatus::StopNew, Err(words::STOP_NEW)));
    assert_eq!(status(50), (DomainStatus::StopNew, Err(words::STOP_NEW)));
    assert_eq!(status(49), (DomainStatus::EndAll, Err(words::END_ALL)));
    // What the provider itself has left is at the lower floor, whatever was held.
    assert_eq!(one(51, 0, &offer(1), as_is).0, DomainStatus::StopNew);
    assert_eq!(one(50, 0, &offer(1), as_is).0, DomainStatus::EndAll);
    // To the last unit above the floor, and not one more.
    assert_eq!(one(1_000, 0, &offer(900), as_is).1, Ok(0));
    assert_eq!(one(1_000, 0, &offer(901), as_is).1, Err(words::NO_ROOM));
    assert_eq!(one(1_000, 1, &offer(900), as_is).1, Err(words::NO_ROOM));
}

#[test]
fn a_reading_that_is_late_partial_or_risky_lets_nothing_new_start() {
    let case = |change: fn(&mut BucketSnapshotRow, &mut FundingPolicyRow, &mut CreditBucketRow)| {
        one(1_000, 0, &offer(10), change)
    };
    let open = (DomainStatus::Open, Ok(890));
    let stop = |word| (DomainStatus::StopNew, Err(word));
    let end = |word| (DomainStatus::EndAll, Err(word));
    assert_eq!(case(|_, _, _| {}), open);
    assert_eq!(
        case(|r, _, _| (r.as_of, r.through) = (Moment(NOW.0 - 900_000), Moment(NOW.0 - 900_000))),
        open
    );
    // What is final cannot be later than the word itself, and no word from before the tranche opened is about it.
    assert_eq!(
        case(|r, _, _| r.as_of = Moment(NOW.0 - 1)),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|r, _, b| (r.through, b.opens_at) = (Moment(NOW.0 - 1), NOW)),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|r, p, _| {
            r.as_of = Moment(NOW.0 - 900_001);
            p.max_lag_ms = u64::MAX
        }),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|r, _, _| r.through = Moment(NOW.0 - 900_001)),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|r, _, _| r.as_of = Moment(NOW.0 + 1)),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|_, p, b| {
            b.meter = MeterSource::Lagging { lag_ms: 10 };
            p.max_lag_ms = 9
        }),
        stop(words::STALE_READING)
    );
    assert_eq!(
        case(|_, p, b| {
            b.meter = MeterSource::Lagging { lag_ms: 10 };
            p.max_lag_ms = 10
        }),
        open
    );
    assert_eq!(
        case(|r, _, _| r.whole = false),
        stop(words::PARTIAL_READING)
    );
    assert_eq!(
        case(|r, _, _| r.observed.clear()),
        stop(words::PARTIAL_READING)
    );
    assert_eq!(
        case(|r, _, _| r.observed[0].remaining = None),
        stop(words::PARTIAL_READING)
    );
    assert_eq!(
        case(|r, _, _| r.observed[0].unit.class = BillUnitClass::Cash),
        stop(words::PARTIAL_READING)
    );
    assert_eq!(
        case(|r, _, _| r.cash = CashRisk::Unknown),
        stop(words::CASH_POSSIBLE)
    );
    assert_eq!(
        case(|r, _, _| r.cash = CashRisk::Possible),
        end(words::CASH_POSSIBLE)
    );
    assert_eq!(
        case(|r, _, _| r.flags.push(words::BILLING_OFF)),
        end(words::BILLING_OFF)
    );
    assert_eq!(
        case(|r, _, _| r.flags.push(words::UNCOVERED_COST)),
        end(words::UNCOVERED_COST)
    );
    assert_eq!(
        case(|r, _, _| r.quota[0].used = 8),
        stop(words::QUOTA_EXHAUSTED)
    );
    assert_eq!(
        case(|r, _, _| r.quota[0].used = 7),
        (DomainStatus::Open, Err(words::QUOTA_EXHAUSTED))
    );
    assert_eq!(case(|r, _, _| r.quota[0].used = 6), open);
    assert_eq!(case(|_, p, _| p.enabled = false).1, Err(words::ACCOUNT_OFF));
    assert_eq!(case(|_, p, _| p.per_act_max = 9).1, Err(words::CAP_REACHED));
    let prepaid = FundingTier::PrepaidCredit {
        auto_top_up_must_be_off: true,
    };
    for tier in [prepaid, promo(END)] {
        for switch in [Switch::On, Switch::Unknown] {
            let change =
                |r: &mut BucketSnapshotRow, _: &mut FundingPolicyRow, b: &mut CreditBucketRow| {
                    (r.auto_top_up, b.tier) = (switch, tier.clone());
                };
            assert_eq!(one(1_000, 0, &offer(10), change), stop(words::AUTO_TOP_UP));
        }
    }
    let risky = ComputeOffer {
        cash: CashRisk::Unknown,
        ..offer(10)
    };
    assert_eq!(
        one(1_000, 0, &risky, |_, _, _| {}).1,
        Err(words::CASH_POSSIBLE)
    );
}

/// Nothing stands past the end of what pays for it, less the margin; and near the end everything goes.
#[test]
fn nothing_is_made_that_outlives_its_credit() {
    let ends = |left: u64| {
        move |_: &mut BucketSnapshotRow, _: &mut FundingPolicyRow, b: &mut CreditBucketRow| {
            b.closes_at = Moment(NOW.0 + left)
        }
    };
    // The offer ends in an hour and the margin is another.
    assert_eq!(
        one(1_000, 0, &offer(10), ends(2 * HOUR)),
        (DomainStatus::Open, Ok(890))
    );
    assert_eq!(
        one(1_000, 0, &offer(10), ends(2 * HOUR - 1)),
        (DomainStatus::Open, Err(words::EXPIRING))
    );
    // An end takes 61 seconds at the most.
    assert_eq!(
        one(1_000, 0, &offer(10), ends(61_001)).0,
        DomainStatus::Open
    );
    assert_eq!(
        one(1_000, 0, &offer(10), ends(61_000)).0,
        DomainStatus::EndAll
    );
    // The provider's own word on the end counts where it is the earlier one.
    let sooner = |r: &mut BucketSnapshotRow, _: &mut FundingPolicyRow, _: &mut CreditBucketRow| {
        r.observed[0].ends_at = Some(Moment(NOW.0 + 2 * HOUR - 1));
    };
    assert_eq!(one(1_000, 0, &offer(10), sooner).1, Err(words::EXPIRING));
    let long = |_: &mut BucketSnapshotRow, p: &mut FundingPolicyRow, _: &mut CreditBucketRow| {
        p.max_span_ms = HOUR - 1
    };
    assert_eq!(one(1_000, 0, &offer(10), long).1, Err(words::DEADLINE));
}

/// A balance nobody reads is one the Owner vouches for: for each of the two things apart, and for every tranche.
#[test]
fn silence_about_a_card_or_a_top_up_is_no_word_that_it_costs_nothing() {
    let said = |attests: [OwnerAttests; 2], seen: Option<BucketSnapshotRow>| {
        let policy = policy();
        let mut tranches = [bucket("a", 1, END), bucket("b", 2, END)];
        for (one, word) in tranches.iter_mut().zip(attests) {
            (one.meter, one.owner_attests, one.attested_at) = (MeterSource::Attested, word, NOW);
        }
        let purse = Purse {
            tranches: tranches.iter().map(|one| (one, &policy)).collect(),
            reading: seen.as_ref(),
            owed: Vec::new(),
            counts: Vec::new(),
            takes: Vec::new(),
        };
        purse.admit(&offer(10), 0, NOW).err().map(|why| why.word)
    };
    let word = |no_card_on_file, auto_top_up_off| OwnerAttests {
        no_card_on_file,
        auto_top_up_off,
        billing_stop_proved: false,
    };
    let both = word(true, true);
    assert_eq!(said([both, both], None), None);
    for (lacks, why) in [
        (word(false, true), words::CASH_POSSIBLE),
        (word(true, false), words::AUTO_TOP_UP),
        (word(false, false), words::CASH_POSSIBLE),
    ] {
        assert_eq!(said([lacks, both], None), Some(why.clone()));
        assert_eq!(said([both, lacks], None), Some(why));
    }
    // What a provider says now goes before what the Owner said once.
    let on = BucketSnapshotRow {
        auto_top_up: Switch::On,
        ..reading(&[1_000, 1_000])
    };
    assert_eq!(said([both, both], Some(on)), Some(words::AUTO_TOP_UP));
}

/// Credit pays for what a new box may cost while nobody looks, beside its hold, and for what it leaves behind.
#[test]
fn a_new_draw_brings_its_own_margin_and_what_is_kept_after_it() {
    let as_is = |_: &mut BucketSnapshotRow, _: &mut FundingPolicyRow, _: &mut CreditBucketRow| {};
    // 91 seconds go by unseen: 2,275 at this peak, of which the hold covers 900.
    let mut asked = offer(900);
    asked.facts.peak_per_hour = 90_000;
    assert_eq!(one(2_374, 0, &asked, as_is).1, Err(words::NO_ROOM));
    assert_eq!(one(2_375, 0, &asked, as_is).1, Ok(0));
    let (policy, mut bucket, reading) = (policy(), bucket("b", 1, END), reading(&[1_000]));
    bucket.closes_at = Moment(NOW.0 + 2 * HOUR + 5);
    let purse = Purse {
        tranches: vec![(&bucket, &policy)],
        reading: Some(&reading),
        owed: Vec::new(),
        counts: Vec::new(),
        takes: Vec::new(),
    };
    let kept = |ms| purse.admit(&offer(10), ms, NOW).err().map(|why| why.word);
    assert_eq!(kept(5), None);
    assert_eq!(kept(6), Some(words::EXPIRING));
    assert_eq!(kept(u64::MAX), Some(words::EXPIRING));
}

/// Two balances with one quota between them: what either reads, and what either has under way, takes of the same.
#[test]
fn a_quota_is_one_whichever_balance_pays() {
    let (policy, bucket, mut mine) = (policy(), bucket("b", 1, END), reading(&[1_000]));
    mine.quota[0].name = Name::new("provider.standin.quota.slots");
    (mine.quota[0].used, mine.quota[0].limit) = (0, 1);
    let mut other = BucketSnapshotRow {
        billing_domain: id("another"),
        ..mine.clone()
    };
    let word = |counts: Vec<&BucketSnapshotRow>, takes: &[Takes]| {
        let purse = Purse {
            tranches: vec![(&bucket, &policy)],
            reading: Some(&mine),
            owed: Vec::new(),
            counts,
            takes: takes.to_vec(),
        };
        purse.admit(&offer(10), 0, NOW).err().map(|why| why.word)
    };
    let taken = |since| Takes {
        vcpus: 2,
        slots: 1,
        since,
    };
    let full = Some(words::QUOTA_EXHAUSTED);
    assert_eq!(word(vec![&mine, &other], &[]), None);
    assert_eq!(word(vec![&mine, &other], &[taken(None)]), full);
    assert_eq!(word(vec![&mine, &other], &[taken(Some(NOW))]), full);
    other.quota[0].used = 1;
    assert_eq!(word(vec![&mine, &other], &[]), full);
    // What the provider counts already is not counted again, and what it cannot have seen is counted beside it.
    (mine.quota[0].limit, mine.quota[0].used) = (2, 1);
    let word = |since| {
        let purse = Purse {
            tranches: vec![(&bucket, &policy)],
            reading: Some(&mine),
            owed: Vec::new(),
            counts: vec![&mine],
            takes: vec![taken(since)],
        };
        purse.admit(&offer(10), 0, NOW).err().map(|why| why.word)
    };
    assert_eq!(word(Some(NOW)), None);
    assert_eq!(word(Some(Moment(NOW.0 + 1))), full);
    assert_eq!(word(None), full);
}

/// What runs at a peak above its hold is counted for as long as nobody can surely end it.
#[test]
fn what_runs_while_nobody_looks_is_counted_above_its_hold() {
    let tail = |covered| Tail {
        peak_per_hour: 3_600,
        exposed_ms: HOUR,
        covered,
    };
    assert_eq!(chain::margin(&[tail(0)], 10_000), Some(10));
    assert_eq!(
        chain::margin(&[tail(4), tail(10), tail(11)], 10_000),
        Some(6)
    );
    assert_eq!(
        chain::margin(
            &[Tail {
                exposed_ms: 1_000,
                ..tail(0)
            }],
            10_000
        ),
        Some(1)
    );
    assert_eq!(
        chain::margin(
            &[
                Tail {
                    peak_per_hour: u64::MAX,
                    ..tail(0)
                },
                tail(0)
            ],
            u64::MAX
        ),
        None
    );
}

#[test]
fn a_class_is_paid_for_by_the_last_part_of_the_name() {
    let sku = Name::new("provider.standin.n2");
    for (class, pays) in [
        ("n2", true),
        ("n2-standard-4", true),
        ("n20", false),
        ("m1", false),
        ("", false),
    ] {
        assert_eq!(chain::pays_for(&sku, class), pays, "{class}");
    }
    assert!(chain::pays_for(&stored::ANY_SKU, "anything"));
}

/// An attempt is not a debt of its own, a closed hold is none, and what nobody knows the price of blocks the balance.
#[test]
fn what_is_owed_is_every_thing_once() {
    let usage = |effect: &str, closed| BoxUsageRow {
        create_key: id(effect),
        effect: id(effect),
        made_at: NOW,
        stop_by: END,
        closed,
        ..super::meter::made(100)
    };
    let boxes = [
        usage("open", None),
        usage("returned", Some(Closed::Returned { at: NOW })),
        usage(
            "charged",
            Some(Closed::Charged {
                at: Moment(NOW.0 + 1),
                amount: 7,
            }),
        ),
        BoxUsageRow {
            billing_domain: id("another"),
            ..usage("elsewhere", None)
        },
    ];
    // An attempt whose box stands is that box; one that is chosen for, or was taken back while it was issued, is owed.
    let permit = |effect: &str, phase| PermitRow {
        phase,
        plan: Some(offer(30)),
        effect: Some(id(effect)),
        domains: vec![id("billing"), id("quota")],
        ..super::permit::waiting()
    };
    let permits = [
        permit("open", AttemptPhase::Requested),
        permit("chosen", AttemptPhase::Issuing),
        permit("back", AttemptPhase::Cancelled),
        permit("asks for cash", AttemptPhase::AwaitYes),
    ];
    let way = UnderWay {
        boxes: boxes.iter().collect(),
        permits: permits.iter().collect(),
        ..UnderWay::default()
    };
    let slots: u32 = way.takes(&id("quota")).iter().map(|one| one.slots).sum();
    assert_eq!(slots, 4);
    let count = |unknown: &[UnknownRow], kept: &[(&VolumeUsageRow, Option<u64>)]| {
        let (policy, bucket, reading) = (policy(), bucket("b", 1, END), reading(&[1_000]));
        let way = UnderWay {
            unknown: unknown.iter().collect(),
            retained: kept.to_vec(),
            ..way.clone()
        };
        let purse = Purse {
            tranches: vec![(&bucket, &policy)],
            reading: Some(&reading),
            owed: way.owed(&id("billing"), NOW),
            counts: Vec::new(),
            takes: Vec::new(),
        };
        purse
            .standing(NOW)
            .map(|s| (s.debits, s.posted))
            .map_err(|why| why.word)
    };
    assert_eq!(count(&[], &[]), Ok((167, 7)));
    let resource = |kind| ResourceRef {
        kind,
        id: "box-9".into(),
        incarnation: "1".into(),
        owner_tag: "v".into(),
        create_key: id("none"),
        original_effect: id("none"),
    };
    let unknown = |kind| UnknownRow {
        provider: crate::names::provider::STANDIN,
        account: id("acct-promo"),
        billing_domain: id("billing"),
        storage_domain: id("storage"),
        resource: resource(kind),
        bytes: 0,
        first_seen: NOW,
        last_seen: NOW,
        let_go: false,
    };
    for kind in [ResourceKind::Volume, ResourceKind::Box] {
        let said = count(&[unknown(kind)], &[]);
        assert_eq!(said, Err(words::UNKNOWN_RESOURCE));
    }
    // What was kept of ours bills at what its maker billed, for as long as nobody looks.
    let volume = super::leak::volume();
    assert_eq!(count(&[], &[(&volume, Some(3_600_000))]), Ok((91_167, 7)));
    assert_eq!(count(&[], &[(&volume, None)]), Err(words::UNKNOWN_RESOURCE));
}

// ---- Chains, against a draw of one unit at a time ----

fn tranche() -> impl Strategy<Value = (u64, u64, bool, bool)> {
    (
        0u64..=12,
        prop_oneof![3 => Just(0u64), 2 => 0u64..=6],
        prop::bool::weighted(0.85),
        prop::bool::weighted(0.9),
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_draw_reaches_what_one_unit_after_another_reaches(
        parts in prop::collection::vec(tranche(), 1..=3),
        owed in 0u64..=20,
        stop_new in 0u64..=8,
        amount in 1u64..=20,
        beside in 0u64..=2,
    ) {
        let until = Moment(NOW.0 + HOUR);
        let of = |(n, (has, floor, lasts, pays)): (u16, &(u64, u64, bool, bool))| Tranche {
            bucket: ids("bucket", n as u8),
            period: id("period"),
            order: n,
            has: *has,
            floor: *floor,
            ends_at: Moment(until.0 + 10 + u64::from(*lasts) - 1),
            margin_ms: 10,
            sku: if *pays { stored::ANY_SKU } else { Name::new("provider.standin.other") },
        };
        let tranches: Vec<Tranche> = (1u16..).zip(&parts).map(of).collect();
        let asked = Draw { amount, beside, class: "small", until };
        let said = chain::draw(&tranches, owed, stop_new, &asked);

        // One unit at a time: first what is owed, then the draw.
        let mut left: Vec<u64> = parts.iter().map(|p| p.0).collect();
        let mut first = None;
        let mut missing = 0;
        for n in 0..owed + amount + beside {
            match left.iter().position(|has| *has > 0) {
                Some(at) => {
                    left[at] -= 1;
                    if n >= owed && first.is_none() { first = Some(at); }
                }
                None => missing += 1,
            }
        }
        let touched = |n: usize| left[n] < parts[n].0;
        let sound = (0..parts.len())
            .filter(|n| touched(*n))
            .all(|n| left[n] >= parts[n].1 && parts[n].2 && parts[n].3);
        let above: u64 = left.iter().sum();
        let holds = missing == 0 && above >= stop_new && sound;
        prop_assert_eq!(said.is_ok(), holds, "{:?}", said);
        if let Ok(reached) = said {
            prop_assert_eq!(Some(reached.marginal), first);
            prop_assert_eq!(reached.burn_by, tranches[reached.marginal].ends_at);
            prop_assert_eq!(reached.left_above_floor, above - stop_new);
        }
    }

    /// A tranche below its floor is a wall: what stands behind it is not drawn around it.
    #[test]
    fn no_tranche_is_passed_over(has in 1u64..100, floor in 1u64..100, behind in 0u64..1_000) {
        let tranche = |order, has, floor| Tranche {
            bucket: id("b"), period: id("p"), order, has, floor,
            ends_at: END, margin_ms: 0, sku: stored::ANY_SKU,
        };
        let chain = [tranche(1, has, floor), tranche(2, behind, 0)];
        let asked = Draw { amount: has + 1, beside: 0, class: "small", until: NOW };
        let said = chain::draw(&chain, 0, 0, &asked);
        prop_assert!(matches!(said, Err(Short::TrancheFloor | Short::Funds | Short::Floor)));
        let gap = [tranche(1, has, 0), tranche(3, behind, 0)];
        prop_assert_eq!(chain::draw(&gap, 0, 0, &asked), Err(Short::Order));
    }

    /// The numbers go to their end and nothing wraps.
    #[test]
    fn the_largest_numbers_are_counted_too(
        has in near(u64::MAX), more in near(u64::MAX), owed in near(u64::MAX), amount in near(u64::MAX), stop in near(100),
    ) {
        let tranche = |order, has| Tranche {
            bucket: id("b"), period: id("p"), order, has, floor: 0,
            ends_at: END, margin_ms: 0, sku: stored::ANY_SKU,
        };
        let asked = Draw { amount, beside: 0, class: "small", until: NOW };
        let said = chain::draw(&[tranche(1, has), tranche(2, more)], owed, stop, &asked);
        let standing = i128::from(has) + i128::from(more);
        let left = standing - i128::from(owed) - i128::from(amount) - i128::from(stop);
        let before = left + i128::from(amount);
        prop_assert_eq!(said.is_ok(), left >= 0 && before > 0 && amount > 0);
    }
}
