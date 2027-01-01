//! What the reads answer: an offer that is exact to the end of the box, and what was used.

use crate::bench::{Bench, RUN_MS};
use crate::service::{Fault, ORG_A, On};
use core_pack_api::rows::scope::Moment;
use forms_compute::names::words as said;
use forms_compute::rent::*;
use forms_compute::{
    CashRisk, FundingTier, IsolationTier, NetworkEgress, SettleBasis, TerminationMode,
};
use pack_provider_daytona::words;
use serde_json::json;

const HOUR: u64 = 3_600_000;

#[test]
fn a_quote_holds_the_idle_time_and_says_what_it_cannot_do() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    let reply = b.quote(&ask);
    let [offer] = reply.offers.as_slice() else {
        panic!("one region, one offer: {reply:?}");
    };
    // 0.33174 dollars an hour: one hour, 15 minutes idle, and a minute at each end; then a day of 5 GiB of disk.
    assert_eq!(offer.maximum, 438_693);
    assert_eq!(
        (offer.facts.peak_per_hour, offer.facts.storage_max),
        (331_740, 12_960)
    );
    let idle = TerminationMode::IdleStopPlusArmedGuard {
        idle_stop_ms: 900_000,
        delete_after_stop_ms: 24 * HOUR,
    };
    assert_eq!(
        (offer.termination, offer.settle),
        (idle, SettleBasis::PerEffectPosting)
    );
    assert_eq!(
        (offer.isolation, offer.cash),
        (IsolationTier::Container, CashRisk::Unknown)
    );
    // The stop is armed by this, so the disk's day is no part of it.
    let span = RUN_MS + 900_000 + 120_000;
    assert_eq!(offer.ends_at, Moment(offer.latest_accept.0 + span));
    assert!(offer.ends_at <= ask.spec.ext.deadline);

    let asked = b.far.seen().len();
    ask.spec.ext.isolation_tier = IsolationTier::MicroVm;
    ask.spec.ext.network_egress = NetworkEgress::Relay;
    ask.spec.ext.image = "a name of nobody".into();
    ask.spec.ext.cold_start_ms_max = Some(1_000);
    ask.funding = FundingTier::OnDemandCash {
        billing_stop_proved: true,
    };
    let reply = b.quote(&ask);
    let denied: Vec<_> = reply.denials.iter().map(|no| no.word.clone()).collect();
    assert!(reply.offers.is_empty());
    assert_eq!(
        denied,
        [
            said::ISOLATION,
            said::EGRESS,
            said::IMAGE,
            said::UNSUPPORTED,
            said::NO_START_BOUND
        ]
    );
    assert_eq!(b.far.seen().len(), asked);

    let good = b.quote_ask();
    let word = |b: &mut Bench, change: fn(&mut QuoteAsk)| {
        let mut ask = good.clone();
        change(&mut ask);
        b.quote(&ask).denials[0].word.clone()
    };
    assert_eq!(
        word(&mut b, |ask| ask.spec.resources.threads = 5),
        said::TOO_LARGE
    );
    assert_eq!(word(&mut b, |ask| ask.region = "eu".into()), said::REGION);
    let short = |ask: &mut QuoteAsk| ask.spec.ext.deadline.0 -= 9 * RUN_MS;
    assert_eq!(word(&mut b, short), said::DEADLINE);
    let kept = |ask: &mut QuoteAsk| ask.spec.ext.keep_ms = 24 * HOUR + 1;
    assert_eq!(word(&mut b, kept), said::DEADLINE);
}

/// The meter names a box by its id alone. After its end the lease is known by the row of its create. No time that passes
/// makes its charge final: Daytona's own word does.
#[test]
fn a_charge_is_final_only_when_daytona_says_so() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.later(600_000);
    let page = b.meter("");
    assert!(page.whole && page.flags.is_empty());
    assert_eq!((page.cash, page.through), (CashRisk::Unknown, Moment(0)));
    assert_eq!((page.boxes.len(), page.postings.len()), (1, 1));
    assert_eq!(page.boxes[0].lease_tag, b.label_of("a box"));
    assert!(!page.postings[0].settled);
    let vcpus = page
        .quota
        .iter()
        .find(|q| q.name.as_str().ends_with("vcpus"));
    assert_eq!(vcpus.map(|q| (q.used, q.limit)), Some((16, 100)));

    let delete = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    b.down(&delete);
    let young = b.meter("");
    assert!(young.boxes.is_empty() && !young.postings[0].settled);
    for _ in 0..3 {
        b.later(30 * 24 * HOUR);
        let page = b.meter("");
        assert!(page.whole && !page.postings[0].settled);
        // A later posting may still come, and nothing says up to when none does.
        assert_eq!(page.through, Moment(0));
    }
    b.far.far().of(ORG_A).certifies = true;
    let page = b.meter("");
    let [posting] = page.postings.as_slice() else {
        panic!("one box, one charge");
    };
    assert!(posting.settled);
    assert_eq!(posting.lease_tag, b.label_of("a box"));
    assert_eq!(posting.id, young.postings[0].id);
    let spent = b.far.far().of(ORG_A).spent[0].3;
    assert!(
        posting.amount == spent && (55_000..60_000).contains(&spent),
        "{spent}"
    );
}

/// A stopped box that Daytona did not delete yet bills its disk above the free size, and nothing else.
#[test]
fn a_stopped_box_bills_its_disk_alone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let before = b.meter("").postings[0].amount;
    let now = b.v.now();
    {
        let mut far = b.far.far();
        let one = far.of(ORG_A).boxes.get_mut(&resource.id).unwrap();
        (one["state"], one["_stopped"]) = (json!("stopped"), json!(now));
    }
    b.later(10 * HOUR);
    let page = b.meter("");
    let more = page.postings[0].amount - before;
    // Ten hours of 5 GiB at 0.000108 dollars, beside what the last second of the run cost.
    assert!((5_400..5_800).contains(&more), "{more}");
    assert_eq!(page.flags, [words::STOPPED_DISK_BILLS]);
    assert!(!page.postings[0].settled);
}

/// Nobody asked for the end in time and Daytona does not delete at the stop. What it posts a day later is still within
/// what was held, and past that the page says that nobody holds the rest.
#[test]
fn a_missed_end_and_a_late_delete_stay_within_the_maximum() {
    let mut b = Bench::new();
    b.far.far().of(ORG_A).keeps_stopped = true;
    let ask = b.up_ask("a box");
    b.up(&ask);
    let resource = b.told().resource.unwrap();
    // Touched until the last moment of its run, and then left alone.
    let made = b.v.now();
    for _ in 0..6 {
        b.later(600_000);
        let now = b.v.now();
        let mut far = b.far.far();
        far.of(ORG_A).boxes.get_mut(&resource.id).unwrap()["_touched"] = json!(now);
    }
    b.later(15 * 60_000 + 24 * HOUR);
    let page = b.meter("");
    assert_eq!(page.flags, [words::STOPPED_DISK_BILLS]);
    let posted = page.postings[0].amount;
    assert!((427_635..ask.offer.maximum).contains(&posted), "{posted}");
    let gone_by = ask.offer.ends_at.0 + 24 * HOUR;
    b.later(gone_by - b.v.now());
    let page = b.meter("");
    assert_eq!(
        page.flags,
        [words::STOPPED_DISK_BILLS, said::UNCOVERED_COST]
    );
    assert!(b.v.now() - made > 25 * HOUR && !page.postings[0].settled);
}

#[test]
fn a_part_that_does_not_read_makes_the_page_not_whole() {
    let mut b = Bench::new();
    b.a_box("a box");
    let row = |price| {
        json!([{ "sandboxId": "sbx-0001", "firstStart": "2027-01-01T10:00:00Z",
            "lastEnd": "2027-01-01T10:42:00Z", "totalPrice": price }])
    };
    let other = json!({ "id": "sbx-other", "name": "dt-3", "state": "stopped" });
    for (on, fault) in [
        (On::Spent, Fault::Status(500)),
        (On::Spent, Fault::Says(json!({ "items": [] }))),
        (On::Spent, Fault::Says(row(json!("0.2318")))),
        (On::Spent, Fault::Says(row(json!(-1)))),
        (On::Limits, Fault::Status(429)),
        (On::Limits, Fault::Says(json!({ "regionUsage": [{}] }))),
        (On::List, Fault::Says(json!([]))),
        (On::List, Fault::Says(json!({ "items": vec![other; 200] }))),
    ] {
        b.far.far().lay(on, fault.clone());
        let page = b.meter("");
        assert!(!page.whole, "{fault:?}");
        assert!(page.flags.contains(&said::PARTIAL_READING));
        assert!(page.postings.iter().all(|posting| !posting.settled));
    }
    b.far.far().lay(On::Spent, Fault::Says(row(json!(0.2318))));
    let page = b.meter("");
    assert!(page.whole);
    assert_eq!(page.postings[0].amount, 231_800);

    b.far.far().of(ORG_A).permissions.pop();
    let page = b.meter("");
    assert!(page.whole && page.quota.is_empty());
    assert_eq!(page.flags, [words::QUOTA_UNKNOWN]);
}
