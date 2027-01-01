//! What is enrolled, by whom, and that no row of it is a balance (CS-3).

use crate::bench::*;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Moment;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{
    AccountRow, BillUnit, BillUnitClass, CreditBucketRow, DomainRow, DomainStatus, DrawRuleRow,
    FundingPolicyRow, FundingTier, V1,
};
use pack_compute_scheduler::names::{unit, verb, words};
use proofs_host::Reach;
use proofs_host::models::id;

const OWNERS: [core_pack_api::base::register::Name; 6] = [
    verb::ACCOUNT_BIND,
    verb::BUCKET_ENROLL,
    verb::POLICY_PUT,
    verb::POLICY_REVOKE,
    verb::DRAW_RULE_PUT,
    verb::PROVIDER_DRAIN,
];

#[test]
fn the_owner_enrols_and_no_stored_row_says_what_is_left() {
    let mut b = Bench::enrolled();
    assert_eq!(b.rows::<AccountRow>().len(), 2);
    assert_eq!(b.rows::<CreditBucketRow>().len(), 2);
    assert_eq!(b.rows::<FundingPolicyRow>().len(), 1);
    assert_eq!(b.rows::<DrawRuleRow>().len(), 1);
    let domains = b.rows::<DomainRow>();
    assert_eq!(domains.len(), 6);
    assert!(
        domains
            .iter()
            .all(|(_, d)| d.status == DomainStatus::Open && d.locked_by.is_none())
    );
    let ours = b.all_rows();
    assert!(ours.len() >= 12);
    assert!(
        ours.iter().any(|(_, row)| holds_field(row, "granted")),
        "the search finds a field that is there"
    );
    for counter in [
        "available",
        "held_total",
        "spent_total",
        "spent",
        "remaining",
        "credits_left",
        "balance",
        "free",
        "left",
    ] {
        assert!(
            ours.iter().all(|(_, row)| !holds_field(row, counter)),
            "{counter}"
        );
    }
}

/// Neither a member, nor an agent that holds every one of these powers by name, changes what money may be drawn.
#[test]
fn nobody_but_an_owner_in_person_enrols_or_relabels() {
    let mut b = Bench::bare();
    let member = b.v.let_in("member", Some(home()));
    let agent = b.v.let_in_agent("agent", Some(home()));
    for who in [&member, &agent] {
        b.v.give(Holder::person(who.person), None, &OWNERS, Reach::At(home()));
    }
    let (account, policy) = (b.account_args(0), b.policy_args());
    for who in [&member, &agent] {
        assert_eq!(
            b.by(&who.key, verb::ACCOUNT_BIND, &account),
            words::NOT_OWNER
        );
        assert_eq!(b.by(&who.key, verb::POLICY_PUT, &policy), words::NOT_OWNER);
    }
    assert_eq!(b.owner(verb::ACCOUNT_BIND, &account), words::RECORDED);
    assert_eq!(b.owner(verb::POLICY_PUT, &policy), words::RECORDED);
    let bucket = b.bucket_args(0);
    let relabelled = AccountBindArgs {
        label: "another".into(),
        expected: Some(bucket.account_rev.version),
        ..account
    };
    let rule = b.rule_args(agent.person.0);
    let drain = ProviderDrainArgs {
        v: V1,
        provider: STANDIN,
    };
    let revoke = PolicyRevokeArgs {
        v: V1,
        policy: policy.policy,
        policy_rev: bucket.policy.clone(),
    };
    for who in [&member, &agent] {
        assert_eq!(
            b.by(&who.key, verb::ACCOUNT_BIND, &relabelled),
            words::NOT_OWNER
        );
        assert_eq!(
            b.by(&who.key, verb::BUCKET_ENROLL, &bucket),
            words::NOT_OWNER
        );
        assert_eq!(b.by(&who.key, verb::DRAW_RULE_PUT, &rule), words::NOT_OWNER);
        assert_eq!(
            b.by(&who.key, verb::PROVIDER_DRAIN, &drain),
            words::NOT_OWNER
        );
        assert_eq!(
            b.by(&who.key, verb::POLICY_REVOKE, &revoke),
            words::NOT_OWNER
        );
    }
    assert_eq!(b.rows::<AccountRow>()[0].1.label, "ws-a");
    assert!(b.rows::<CreditBucketRow>().is_empty() && b.rows::<DrawRuleRow>().is_empty());
}

/// The agent of an Owner acts for the Owner and is not the Owner.
#[test]
fn an_agent_for_an_owner_is_no_owner() {
    let mut b = Bench::bare();
    let agent = b.v.let_in_agent("agent", Some(home()));
    b.v.give(
        Holder::person(agent.person),
        None,
        &OWNERS,
        Reach::At(home()),
    );
    let args = postcard::to_allocvec(&b.policy_args()).unwrap();
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let answer = b.v.call(Some(agent.key), verb::POLICY_PUT, frame, home());
    assert_eq!(word_of(answer), words::NOT_OWNER);
}

#[test]
fn a_row_is_written_over_the_one_that_was_seen() {
    let mut b = Bench::bare();
    let first = b.account_args(0);
    assert_eq!(b.owner(verb::ACCOUNT_BIND, &first), words::RECORDED);
    assert_eq!(b.owner(verb::ACCOUNT_BIND, &first), words::STALE_ROW);
    let seen = b
        .revision(stored::account(&STANDIN, &first.account))
        .version;
    let second = AccountBindArgs {
        max_open: 1,
        expected: Some(seen),
        ..first
    };
    assert_eq!(b.owner(verb::ACCOUNT_BIND, &second), words::RECORDED);
    assert_eq!(b.owner(verb::ACCOUNT_BIND, &second), words::STALE_ROW);
    let (_, kept) = b.rows::<AccountRow>().remove(0);
    assert_eq!((kept.max_open, kept.epoch), (1, 2));

    let policy = b.policy_args();
    assert_eq!(b.owner(verb::POLICY_PUT, &policy), words::RECORDED);
    assert_eq!(
        b.owner(verb::POLICY_PUT, &policy),
        words::STALE_ROW,
        "an epoch is written once"
    );
    let bucket = b.bucket_args(0);
    assert_eq!(bucket.expected, None);
    let old = BucketEnrollArgs {
        account_rev: pack_compute_scheduler::forms::Revision {
            version: seen,
            ..bucket.account_rev.clone()
        },
        ..bucket.clone()
    };
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &old), words::STALE_ROW);
    let revoke = PolicyRevokeArgs {
        v: V1,
        policy: policy.policy,
        policy_rev: bucket.policy.clone(),
    };
    assert_eq!(b.owner(verb::POLICY_REVOKE, &revoke), words::RECORDED);
    assert_eq!(
        b.owner(verb::BUCKET_ENROLL, &bucket),
        words::STALE_ROW,
        "the policy is another now"
    );
}

/// A line of another class under the same account, a second line for one balance, and one line for two balances.
#[test]
fn a_bucket_is_bound_to_one_line_of_its_own_class() {
    let mut b = Bench::bare();
    let policy = b.policy_args();
    b.owner(verb::POLICY_PUT, &policy);
    for n in 0..2 {
        let args = b.account_args(n);
        b.owner(verb::ACCOUNT_BIND, &args);
    }
    let good = b.bucket_args(0);
    let pay = good.pay.clone().unwrap();
    let with = |class, name| {
        let pay = Some(pack_compute_scheduler::forms::PayerBinding {
            unit: BillUnit { class, name },
            ..pay.clone()
        });
        BucketEnrollArgs {
            pay,
            ..good.clone()
        }
    };
    for (class, name) in [
        (BillUnitClass::Cash, unit::USD_MICRO),
        (BillUnitClass::Cash, unit::USD_CENT),
        (BillUnitClass::Credit, unit::USD_CENT),
        (BillUnitClass::Credit, unit::SECOND),
        (BillUnitClass::ComputeSeconds, unit::USD_MICRO),
    ] {
        assert_eq!(
            b.owner(verb::BUCKET_ENROLL, &with(class, name)),
            words::LINE_MISMATCH
        );
    }
    let unpaid = BucketEnrollArgs {
        pay: None,
        ..good.clone()
    };
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &unpaid), words::BAD_FORM);
    let cash = BucketEnrollArgs {
        funding: FundingTier::OnDemandCash {
            billing_stop_proved: true,
        },
        ..with(BillUnitClass::Cash, unit::USD_CENT)
    };
    assert_eq!(
        b.owner(verb::BUCKET_ENROLL, &cash),
        words::BAD_FORM,
        "the policy allows no cash"
    );
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &good), words::RECORDED);

    let second = b.bucket_args(1);
    let shared = BucketEnrollArgs {
        pay: good.pay.clone(),
        ..second.clone()
    };
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &shared), words::LINE_MISMATCH);
    let tranche = BucketEnrollArgs {
        bucket: id("bucket-0-promo"),
        drain_order: 2,
        ..good.clone()
    };
    let other_line = BucketEnrollArgs {
        pay: second.pay.clone(),
        ..tranche.clone()
    };
    assert_eq!(
        b.owner(verb::BUCKET_ENROLL, &other_line),
        words::LINE_MISMATCH
    );
    let same_place = BucketEnrollArgs {
        drain_order: 1,
        ..tranche.clone()
    };
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &same_place), words::BAD_FORM);
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &tranche), words::RECORDED);
    assert_eq!(b.owner(verb::BUCKET_ENROLL, &second), words::RECORDED);
}

#[test]
fn a_rule_names_credit_that_stands_and_a_drained_provider_takes_nothing_new() {
    let mut b = Bench::enrolled();
    let owner = b.v.owner_person().0;
    let rule = b.rule_args(id("somebody"));
    let unknown = DrawRulePutArgs {
        buckets: vec![id("no bucket")],
        ..rule.clone()
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &unknown), words::NOT_FOUND);
    let over = DrawRulePutArgs {
        expires: Moment(1),
        ..rule.clone()
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &over), words::BAD_FORM);
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
    let blind = b.rule_args(owner);
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &blind), words::STALE_ROW);

    let drain = ProviderDrainArgs {
        v: V1,
        provider: STANDIN,
    };
    assert_eq!(
        b.owner(verb::PROVIDER_DRAIN, &drain),
        words::DONE,
        "nothing of it stands"
    );
    assert!(
        b.rows::<AccountRow>()
            .iter()
            .all(|(_, a)| !a.enabled_for_create)
    );
}
