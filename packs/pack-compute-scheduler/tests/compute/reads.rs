//! What each reader is told: the Owner everything he enrolled, everybody else what is his own, and no figure of a
//! balance. A read writes nothing and places nothing.

use crate::bench::*;
use crate::ends::standing_for;
use crate::far::On;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::{
    AttemptPhase, BillUnit, BillUnitClass, DomainStatus, FundingTier, V1, stored,
};
use pack_compute_scheduler::names::{key, unit, verb, words};
use proofs_host::KeyHandle;
use proofs_host::models::id;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A member with a rule of their own to draw on one of the two accounts.
fn member(b: &mut Bench) -> KeyHandle {
    let member = b.v.let_in("member", Some(home()));
    let rule = DrawRulePutArgs {
        rule: id("rule-m"),
        buckets: vec![id("bucket-0")],
        ..b.rule_args(member.person.0)
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
    member.key
}

#[track_caller]
fn told<T: DeserializeOwned>(
    b: &mut Bench,
    who: &KeyHandle,
    name: Name,
    args: &impl Serialize,
) -> T {
    match b.v.call_as(who, name, args, home()) {
        core_gate::types::CallAnswer::Done { output, .. } => {
            postcard::from_bytes(&output).expect("the answer reads")
        }
        other => panic!("it is not answered: {other:?}"),
    }
}

fn credits() -> CreditsAsk {
    CreditsAsk {
        v: V1,
        provider: None,
    }
}

fn leases(after: Option<core_pack_api::base::fingerprint::Id>, open_only: bool) -> LeasesAsk {
    LeasesAsk {
        v: V1,
        provider: None,
        open_only,
        after,
    }
}

fn ask(b: &mut Bench, funding: FundingView) -> ComputeAsk {
    let order = b.order_args("one");
    ComputeAsk {
        v: V1,
        spec: order.spec,
        workload_pin: Some(order.workload_pin),
        limits: order.limits,
        class: order.class,
        draw_rule: None,
        funding,
    }
}

/// The plan names what the loop then takes, and leaves no row and no create behind.
#[test]
fn a_plan_is_what_the_loop_then_does() {
    let mut b = Bench::attested();
    let args = ask(&mut b, FundingView::NonCash);
    let before = b.all_rows();
    let plan: Plan = b.v.owner(verb::PLAN, &args, home());
    assert_eq!(b.all_rows(), before);
    assert_eq!(b.far.asked(On::Create), 0);
    let Some(Take::Remote { offer }) = plan.pick.map(|pick| pick.take) else {
        panic!("a provider would take it")
    };
    let order = b.order_args("one");
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &order), words::PLACED);
    b.pass();
    let chosen = attempt(&mut b, "one").plan.expect("the loop chose");
    assert_eq!((chosen.account, chosen.class), (offer.account, offer.class));

    // At home it is planned for as well, and no order is placed there.
    b.gpu().machines = vec![id("node-gpu-1")];
    let mut at_home = args.clone();
    crate::bench::at_home(&mut at_home.spec);
    at_home.workload_pin = Some(b.pinned("none"));
    let plan: Plan = b.v.owner(verb::PLAN, &at_home, home());
    let Some(Take::Local { machine, .. }) = plan.pick.map(|pick| pick.take) else {
        panic!("the owned machine would take it")
    };
    assert_eq!(machine, id("node-gpu-1"));
    assert!(b.gpu().writes.is_empty());

    b.v.put_setting(key::ENABLED, Value::Bool(false));
    assert_eq!(word_of_read(&mut b, verb::PLAN, &args), words::OFF);
}

fn word_of_read(b: &mut Bench, name: Name, args: &impl Serialize) -> Name {
    match b.v.owner_answer(name, args, home()) {
        core_gate::types::CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("it is answered: {other:?}"),
    }
}

/// A member's code is foreign, and what a balance has is not theirs to know: the reasons stay, the figures go.
#[test]
fn who_is_no_owner_is_told_reasons_and_no_figures() {
    let mut b = Bench::attested();
    let who = member(&mut b);
    let mut args = ask(&mut b, FundingView::NonCash);
    args.spec.ext.run_ms = 20 * HOUR;
    args.spec.ext.deadline = Moment(b.v.now() + 30 * HOUR);
    let owners: Plan = b.v.owner(verb::PLAN, &args, home());
    let his: Plan = told(&mut b, &who, verb::PLAN, &args);
    let reasons = |plan: &Plan| -> Vec<Blocked> {
        plan.candidates
            .iter()
            .flat_map(|one| one.blocked.clone())
            .collect()
    };
    assert!(reasons(&owners).iter().any(|why| why.needs.is_some()));
    assert!(!reasons(&his).is_empty());
    assert!(
        reasons(&his)
            .iter()
            .all(|why| (why.needs, why.has) == (None, None))
    );
    // The key an offer is chosen by holds what it would leave: that too is a figure of the balance.
    let short = ask(&mut b, FundingView::NonCash);
    let left = |plan: &Plan| -> Vec<u64> {
        let keys = plan.candidates.iter().filter_map(|one| one.key.as_ref());
        let keys = keys.chain(plan.pick.iter().map(|one| &one.key));
        keys.map(|key| key.leftover_above_floor).collect()
    };
    let owners: Plan = b.v.owner(verb::PLAN, &short, home());
    assert!(left(&owners).iter().any(|left| *left > 0));
    let his: Plan = told(&mut b, &who, verb::PLAN, &short);
    assert!(!left(&his).is_empty() && left(&his).iter().all(|left| *left == 0));

    let all: CreditsSeen = b.v.owner(verb::CREDITS_STATUS, &credits(), home());
    assert_eq!((all.buckets.len(), all.accounts.len()), (2, 2));
    for line in &all.buckets {
        // 5 units were granted, and a tenth of one is never drawn.
        assert_eq!((line.granted, line.free_now), (5_000_000, Some(4_900_000)));
        assert_eq!((line.status, line.blocked.len()), (DomainStatus::Open, 0));
    }
    let seen: CreditsSeen = told(&mut b, &who, verb::CREDITS_STATUS, &credits());
    assert!(seen.accounts.is_empty());
    let [line] = &seen.buckets[..] else {
        panic!("a rule names one of the two: {:?}", seen.buckets)
    };
    assert_eq!(line.bucket, id("bucket-0"));
    assert_eq!((line.granted, line.free_now), (0, None));
    assert_eq!((line.stop_new_floor, line.end_all_floor), (0, 0));

    let audit = VolumesAsk {
        v: V1,
        storage_domain: None,
    };
    let refused = match b.v.call_as(&who, verb::VOLUMES_AUDIT, &audit, home()) {
        core_gate::types::CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused, words::NOT_OWNER);
}

/// What is held for a box is not free, on the next read, and the lease is its holder's and the Owner's to see.
#[test]
fn a_lease_is_seen_by_its_holder_and_its_hold_is_not_free() {
    let mut b = Bench::attested();
    let who = member(&mut b);
    let lease = standing_for(&mut b, "one", HOUR);
    let all: CreditsSeen = b.v.owner(verb::CREDITS_STATUS, &credits(), home());
    let drawn = all.buckets.iter().find(|one| one.account == lease.account);
    assert!(drawn.unwrap().free_now.unwrap() <= 4_900_000 - lease.maximum);
    let account = all.accounts.iter().find(|one| one.account == lease.account);
    assert_eq!(account.unwrap().open, 1);

    let seen: LeasesSeen = b.v.owner(verb::LEASES_LIST, &leases(None, true), home());
    assert_eq!((seen.leases.len(), seen.more), (1, false));
    let one = &seen.leases[0];
    assert_eq!((one.lease, one.phase), (lease.lease, AttemptPhase::Active));
    let asked = LeaseRefArgs {
        v: V1,
        lease: lease.lease,
    };
    let read: LeaseSeen = b.v.owner(verb::LEASE_READ, &asked, home());
    assert_eq!(read, *one);
    assert_eq!(
        read.lease_rev,
        b.revision(stored::lease_state(&lease.lease))
    );
    let next: LeasesSeen =
        b.v.owner(verb::LEASES_LIST, &leases(Some(lease.lease), true), home());
    assert!(next.leases.is_empty());

    // At another place there is none of it, for the Owner either.
    let elsewhere = Place::whole_world(id("elsewhere"));
    let none: LeasesSeen =
        b.v.owner(verb::LEASES_LIST, &leases(None, false), elsewhere);
    assert!(none.leases.is_empty());
    let none: CreditsSeen = b.v.owner(verb::CREDITS_STATUS, &credits(), elsewhere);
    assert!(none.buckets.is_empty() && none.accounts.is_empty());

    // Another person's is not there for a member.
    let his: LeasesSeen = told(&mut b, &who, verb::LEASES_LIST, &leases(None, false));
    assert!(his.leases.is_empty());
    assert_eq!(b.by(&who, verb::LEASE_READ, &asked), words::NOT_FOUND);

    // The revision that was read is the one that ends it.
    let done = LeaseDoneArgs {
        v: V1,
        lease: lease.lease,
        lease_rev: read.lease_rev,
    };
    assert_eq!(b.owner(verb::LEASE_DONE, &done), words::DONE);
    for _ in 0..3 {
        b.later(60_000);
    }
    let open: LeasesSeen = b.v.owner(verb::LEASES_LIST, &leases(None, true), home());
    assert!(open.leases.is_empty());
    let every: LeasesSeen = b.v.owner(verb::LEASES_LIST, &leases(None, false), home());
    assert_eq!(every.leases.len(), 1);
    assert!(every.leases[0].done);
}

/// What stands at a provider and what it means for taking the provider out.
#[test]
fn a_provider_is_drained_once_nothing_of_it_stands() {
    let mut b = Bench::attested();
    let who = member(&mut b);
    let line = |b: &mut Bench| {
        let seen: ProvidersSeen = b.v.owner(verb::PROVIDERS_LIST, &(), home());
        let [one] = &seen.providers[..] else {
            panic!("one provider is enrolled: {seen:?}")
        };
        one.clone()
    };
    let empty = line(&mut b);
    assert_eq!((empty.provider.clone(), empty.allowed), (STANDIN, true));
    assert_eq!(
        (empty.accounts, empty.open_leases, empty.drained),
        (2, 0, true)
    );
    standing_for(&mut b, "one", HOUR);
    let busy = line(&mut b);
    assert_eq!((busy.open_leases, busy.drained), (1, false));
    let his: ProvidersSeen = told(&mut b, &who, verb::PROVIDERS_LIST, &());
    let his = &his.providers[0];
    assert_eq!((his.open_leases, his.volumes, his.unknown), (0, 0, 0));
    assert!(!his.drained, "only the Owner is told that nothing stands");
}

/// A draft holds every step and no secret, and changes nothing.
#[test]
fn a_draft_of_the_setup_does_none_of_it() {
    let mut b = Bench::attested();
    let credit = BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    };
    let args = SetupAsk {
        v: V1,
        provider: STANDIN,
        label: "acct-promo".into(),
        funding: FundingTier::PrepaidCredit {
            auto_top_up_must_be_off: true,
        },
        unit: credit,
    };
    let before = b.all_rows();
    let draft: SetupDraft = b.v.owner(verb::SETUP_DRAFT, &args, home());
    assert_eq!(b.all_rows(), before);
    let verbs: Vec<&str> = draft.steps.iter().map(|one| one.verb.as_str()).collect();
    assert_eq!(
        verbs,
        [
            "secret.put",
            "provider.standin.account.connect",
            "line.open",
            "compute.policy.put",
            "compute.account.bind",
            "compute.bucket.enroll",
            "compute.draw_rule.put",
            "setting.set",
            "setting.set",
        ]
    );
    let value = |step: &SetupStep| step.fields[0].1.clone();
    assert!(value(&draft.steps[0]).starts_with("missing"));
    // Cash is counted in cents and in nothing else.
    let cash = SetupAsk {
        funding: FundingTier::OnDemandCash {
            billing_stop_proved: true,
        },
        ..args.clone()
    };
    assert_eq!(
        word_of_read(&mut b, verb::SETUP_DRAFT, &cash),
        words::BAD_FORM
    );
}
