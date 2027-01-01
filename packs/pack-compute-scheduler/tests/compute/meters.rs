//! What the providers' meters say: a balance is drawn on a whole reading of late alone, and when it runs low, or may
//! cost money, everything on it ends (CS-4, CS-5, CS-11, CS-12).

use crate::bench::*;
use crate::ends::{standing_as, standing_for};
use crate::far::{FarVolume, Fault, On};
use crate::rent::lease_of;
use forms_compute::kit::label;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{
    AttemptPhase, BucketSnapshotRow, DomainRow, DomainStatus, LeaseRow, MeterFailRow, NoticeRow,
    V1, VolumePhase, VolumeUsageRow,
};
use pack_compute_scheduler::names::{verb, words};
use proofs_host::models::id;

const MINUTE: u64 = 60_000;

fn status(b: &mut Bench, n: usize) -> DomainStatus {
    let domain = stored::domain(&id(&format!("billing-{n}")));
    b.row::<DomainRow>(&domain).unwrap().1.status
}

fn account_of(b: &Bench, lease: &LeaseRow) -> usize {
    let at = b.accounts.iter().position(|one| one.id == lease.account);
    at.expect("the account")
}

fn notices(b: &mut Bench) -> Vec<core_pack_api::base::register::Name> {
    b.rows::<NoticeRow>()
        .into_iter()
        .map(|(_, one)| one.word)
        .collect()
}

/// Nothing is placed before the first reading, or on one that grew old. A reading in part is no reading, and the last
/// whole one stays.
#[test]
fn credit_is_drawn_on_a_whole_reading_of_late_alone() {
    let mut b = Bench::enrolled();
    let args = b.order_args("one");
    b.owner(verb::ORDER_SUBMIT, &args);
    for _ in 0..2 {
        b.far.far().lay(On::Meter, Fault::Partial);
    }
    b.pass();
    assert!(b.rows::<BucketSnapshotRow>().is_empty());
    let failed = b.rows::<MeterFailRow>();
    assert_eq!(failed.len(), 2);
    assert!(
        failed
            .iter()
            .all(|(_, one)| one.word == words::PARTIAL_READING)
    );
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Waiting);

    b.later(5 * MINUTE);
    assert_eq!(b.rows::<BucketSnapshotRow>().len(), 2);
    assert!(b.rows::<MeterFailRow>().is_empty());
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Issuing);

    // The meters fail for longer than a reading holds.
    let args = b.order_args("two");
    for _ in 0..40 {
        b.far.far().lay(On::Meter, Fault::Status(503));
    }
    b.later(10 * MINUTE);
    b.later(10 * MINUTE);
    b.owner(verb::ORDER_SUBMIT, &args);
    b.pass();
    assert_eq!(attempt(&mut b, "two").phase, AttemptPhase::Waiting);
}

/// The balance falls below the floor that ends all, or its provider says it may cost money: what runs on it is ended,
/// what runs on the other goes on, and the Owner alone opens it again.
#[test]
fn everything_on_a_balance_ends_when_it_runs_low_or_may_cost_money() {
    side_by_side([true, false], |low| {
        let mut b = Bench::enrolled();
        b.later(5 * MINUTE);
        standing_for(&mut b, "one", 5 * HOUR);
        let first = lease_of(&mut b).0;
        let hit = account_of(&b, &first);
        // The other one runs on the other balance.
        let owner = b.v.owner_person().0;
        let rule = DrawRulePutArgs {
            rule: id("rule-2"),
            buckets: vec![id(&format!("bucket-{}", 1 - hit))],
            expected: Some(b.revision(stored::draw_rule(&home(), &owner)).version),
            ..b.rule_args(owner)
        };
        assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
        let mut args = b.order_args("two");
        args.draw_rule = rule.rule;
        args.spec.ext.run_ms = 5 * HOUR;
        standing_as(&mut b, "two", args);
        let login = WORKSPACES[hit].1.to_owned();
        {
            let mut far = b.far.far();
            let book = far.books.get_mut(&login).unwrap();
            if low {
                book.funds[0].remaining = 50_000;
            } else {
                book.cash = "possible";
            }
        }
        b.later(5 * MINUTE);
        assert_eq!(status(&mut b, hit), DomainStatus::EndAll);
        assert_ne!(status(&mut b, 1 - hit), DomainStatus::EndAll);
        b.pass();
        b.later(MINUTE);
        assert!(b.far.far().books[&login].boxes.is_empty());
        let left: usize = b
            .far
            .far()
            .books
            .values()
            .map(|book| book.boxes.len())
            .sum();
        assert_eq!(left, 1);
        let word = if low {
            words::END_ALL
        } else {
            words::CASH_POSSIBLE
        };
        assert!(notices(&mut b).contains(&word));
        // It is well again, and stays shut.
        {
            let mut far = b.far.far();
            let book = far.books.get_mut(&login).unwrap();
            (book.cash, book.funds[0].remaining) = ("impossible", 5_000_000);
        }
        b.later(5 * MINUTE);
        assert_eq!(status(&mut b, hit), DomainStatus::EndAll);
    });
}

/// The provider asks for more than was held. Nobody pays the rest, and nothing new draws on the balance.
#[test]
fn a_charge_above_the_hold_shuts_the_balance() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", 5 * HOUR);
    let hit = account_of(&b, &lease);
    let posting = (label::key_label(&lease.create_key), lease.maximum + 1, 1);
    let book = WORKSPACES[hit].1;
    b.far
        .far()
        .books
        .get_mut(book)
        .unwrap()
        .postings
        .push(posting);
    b.later(5 * MINUTE);
    assert_eq!(status(&mut b, hit), DomainStatus::Quarantined);
    assert!(notices(&mut b).contains(&words::EXCESS));
    let invoice = lease_of(&mut b).2.invoice.unwrap();
    assert_eq!((invoice.amount, invoice.last), (lease.maximum + 1, false));
    // What was paid for runs on.
    assert_eq!(b.far.far().books[book].boxes.len(), 1);
}

#[test]
fn a_volume_goes_by_itself_only_as_stale_scratch_and_by_the_owner_when_free() {
    let mut b = Bench::attested();
    // The Owner lets stale scratch go after an hour.
    let policy = PolicyPutArgs {
        policy: id("policy-2"),
        stale_volume_ms: HOUR,
        ..b.policy_args()
    };
    b.owner(verb::POLICY_PUT, &policy);
    for n in 0..2 {
        let rev = b.revision(stored::bucket(&id(&format!("bucket-{n}")), &id("period-1")));
        let args = BucketEnrollArgs {
            policy: b.revision(stored::policy(&id("policy-2"), 1)),
            meter: pack_compute_scheduler::forms::MeterSource::Attested,
            expected: Some(rev.version),
            ..b.bucket_args(n)
        };
        assert_eq!(b.owner(verb::BUCKET_ENROLL, &args), words::RECORDED);
    }
    let lease = standing_for(&mut b, "one", 10 * MINUTE);
    let hit = account_of(&b, &lease);
    let login = WORKSPACES[hit].1;
    let now = b.v.now();
    {
        let mut far = b.far.far();
        let book = far.books.get_mut(login).unwrap();
        let tag = book.boxes[0].vault_tag.clone();
        let volume = |name: &str, scratch, mounted| FarVolume {
            id: name.into(),
            vault_tag: tag.clone(),
            name: label::key_label(&lease.create_key),
            bytes: 1 << 30,
            mounted,
            scratch,
            created: now,
            last_used: now,
        };
        book.volumes = vec![
            volume("v-scratch", true, false),
            volume("v-kept", false, false),
            volume("v-held", true, true),
        ];
    }
    b.later(5 * MINUTE);
    b.later(5 * MINUTE);
    b.later(5 * MINUTE);
    let phases = |b: &mut Bench| {
        let all = b.rows::<VolumeUsageRow>().into_iter();
        let mut all: Vec<_> = all
            .map(|(_, one)| (one.resource.id.clone(), one.phase))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    };
    let kept = ("v-kept".to_owned(), VolumePhase::Retained);
    let held = ("v-held".to_owned(), VolumePhase::Mounted);
    let scratch = ("v-scratch".to_owned(), VolumePhase::Detached);
    assert_eq!(phases(&mut b), [held.clone(), kept.clone(), scratch]);
    let audit = b.audit();
    let reaped = audit.volumes.iter().filter(|one| one.reaped_at.is_some());
    let reaped: Vec<_> = reaped.map(|one| &*one.resource.id).collect();
    assert_eq!(reaped, ["v-scratch"]);
    b.later(HOUR);
    b.later(5 * MINUTE);
    b.later(5 * MINUTE);
    assert_eq!(phases(&mut b), [held, kept]);

    // What the audit says of each is all the Owner needs to end it.
    let seen = b.audit();
    assert!(seen.whole);
    assert_eq!(seen.counted_bytes, 2 << 30);
    assert_eq!(seen.cap_bytes, 2 << 40, "two accounts store apart");
    assert!(
        seen.volumes
            .iter()
            .all(|one| one.word.is_none() && one.reaped_at.is_none())
    );
    let destroy = |b: &mut Bench, name: &str| {
        let all = b.audit().volumes.into_iter();
        let one = all.into_iter().find(|one| one.resource.id == name).unwrap();
        let args = VolumeDestroyArgs {
            v: V1,
            storage_domain: one.storage_domain,
            resource: one.resource,
            volume_rev: one.volume_rev,
        };
        b.owner(verb::VOLUME_DESTROY, &args)
    };
    assert_eq!(destroy(&mut b, "v-held"), words::VOLUME_HELD);
    assert_eq!(destroy(&mut b, "v-kept"), words::ASKED);
    b.later(5 * MINUTE);
    assert_eq!(phases(&mut b).len(), 1);
    assert_eq!(b.far.far().books[login].volumes.len(), 1);
}
