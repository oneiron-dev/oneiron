//! What the reads answer: offers that are exact to the end of the box, and what was used.

use crate::bench::{Bench, RUN_MS, bound, home, terms};
use crate::service::{Fault, On, WS_A, token_of};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use forms_compute::{
    CashRisk, DeviceClaim, FundingTier, IsolationTier, NetworkEgress, SettleBasis, Sharing,
    TerminationMode,
};
use pack_provider_modal::forms::{AccountSeen, BindArgs, Terms};
use pack_provider_modal::{verbs, words};
use proofs_host::models::id;
use serde_json::json;

const HOUR: u64 = 3_600_000;

fn gpu(memory_mib: u64, features: &[&str]) -> DeviceClaim {
    DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib,
        features: features.iter().map(|one| (*one).into()).collect(),
        sharing: Sharing::Exclusive,
    }
}

#[test]
fn a_quote_is_priced_to_the_end_of_the_box_and_says_what_it_cannot_do() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    let reply = b.quote(&ask);
    let [offer] = reply.offers.as_slice() else {
        panic!("one size, one offer: {reply:?}");
    };
    // 0.56 dollars an hour: one hour, 10 seconds to start and 5 to end.
    assert_eq!((offer.maximum, offer.class.as_str()), (562_334, "cpu"));
    let end = TerminationMode::ProviderHardEnd { run_ms: RUN_MS };
    assert_eq!(
        (offer.termination, offer.settle),
        (end, SettleBasis::PerEffectPosting)
    );
    assert_eq!(
        (offer.isolation, offer.cash),
        (IsolationTier::Container, CashRisk::Unknown)
    );
    assert_eq!(
        offer.ends_at,
        Moment(offer.latest_accept.0 + RUN_MS + 15_000)
    );
    let caps = &reply.capabilities;
    assert!(caps.exec && caps.volumes && !caps.snapshot);
    assert_eq!(caps.isolation, [IsolationTier::Container]);
    assert_eq!(caps.storage_cap_bytes, Some(1 << 40));

    let good = b.quote_ask();
    let asked = b.far.seen().len();
    ask.spec.ext.isolation_tier = IsolationTier::MicroVm;
    ask.spec.ext.network_egress = NetworkEgress::Allowlist {
        policy: id("a list"),
        revision: id("its version"),
    };
    ask.spec.ext.image = "a name of nobody".into();
    ask.spec.ext.cold_start_ms_max = Some(1_000);
    ask.spec.resources.threads = 129;
    ask.funding = FundingTier::OnDemandCash {
        billing_stop_proved: true,
    };
    let denied: Vec<_> = (b.quote(&ask).denials.iter())
        .map(|no| no.word.clone())
        .collect();
    let expected = [
        said::ISOLATION,
        said::EGRESS,
        said::IMAGE,
        said::UNSUPPORTED,
        said::NO_START_BOUND,
        said::TOO_LARGE,
    ];
    assert_eq!(denied, expected);
    assert_eq!(b.far.seen().len(), asked);

    // The time it may stand with its start is a day.
    for (run_ms, offers) in [(86_390_000, 1), (86_390_001, 0)] {
        let mut ask = good.clone();
        ask.spec.ext.run_ms = run_ms;
        ask.spec.ext.deadline.0 += 2 * 86_400_000;
        assert_eq!(b.quote(&ask).offers.len(), offers);
    }
    let mut short = good;
    short.spec.ext.deadline.0 -= 9 * RUN_MS;
    assert_eq!(b.quote(&short).denials[0].word, said::DEADLINE);
}

/// An accelerator is found by its name, or by its memory alone, the cheapest first.
#[test]
fn an_accelerator_is_offered_by_name_or_by_memory() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    let mut classes = |claims: Vec<DeviceClaim>| -> Vec<String> {
        ask.spec.resources.devices = claims;
        let offers = b.quote(&ask).offers;
        offers.iter().map(|one| one.class.clone()).collect()
    };
    assert_eq!(classes(vec![gpu(0, &["a100"])]), ["a100"]);
    assert_eq!(
        classes(vec![gpu(40_000, &[])]),
        ["l40s", "a100", "h100", "h200", "b200"]
    );
    assert!(classes(vec![gpu(100_000, &["a100"])]).is_empty());
    assert!(classes(vec![gpu(0, &["a100", "h100"])]).is_empty());
    assert!(classes(vec![gpu(0, &[]), gpu(0, &[])]).is_empty());
    let mut two = gpu(0, &["t4"]);
    two.count = 2;
    assert!(classes(vec![two]).is_empty());

    let mut ask = b.quote_ask();
    ask.spec.resources.devices = vec![gpu(0, &["t4"])];
    let mut up = b.up_ask("a box");
    (up.offer, up.spec) = (b.quote(&ask).offers.remove(0), ask.spec);
    b.up(&up);
    assert_eq!(b.far.bodies(On::Create)[0]["gpu"], "t4");
}

/// Where a report is cut off is no word on what may still be posted before it.
#[test]
fn a_charge_is_final_only_when_modal_says_so() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().of(WS_A).beside = 1_234;
    b.later(600_000);
    let page = b.meter();
    assert!(page.whole && page.flags.is_empty(), "{:?}", page.flags);
    assert_eq!(page.through, Moment(0));
    assert_eq!((page.boxes.len(), page.postings.len()), (1, 2));
    assert_eq!(page.boxes[0].lease_tag, b.label_of("a box"));

    let delete = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    b.down(&delete);
    let young = b.meter();
    assert!(young.boxes.is_empty() && !young.postings[0].settled);
    for _ in 0..3 {
        b.later(30 * 24 * HOUR);
        let page = b.meter();
        assert!(page.whole && page.through == Moment(0));
        assert!(page.postings.iter().all(|posting| !posting.settled));
    }
    b.far.far().of(WS_A).certifies = true;
    let page = b.meter();
    assert_eq!(page.through, Moment(page.as_of.0 - HOUR));
    let [lease, beside] = page.postings.as_slice() else {
        panic!("one lease, and what is beside it");
    };
    assert!(lease.settled && !beside.settled);
    assert_eq!(lease.lease_tag, b.label_of("a box"));
    assert_eq!(lease.id, young.postings[0].id);
    // 0.56 dollars an hour for ten minutes.
    assert!((93_334..94_000).contains(&lease.amount), "{lease:?}");
    assert_eq!((beside.lease_tag.as_str(), beside.amount), ("", 1_234));
    // The month's credit, less everything metered.
    let [month] = page.funds.as_slice() else {
        panic!("one tranche");
    };
    assert_eq!(month.granted, Some(30_000_000));
    assert_eq!(month.remaining, Some(30_000_000 - lease.amount - 1_234));

    // A report that does not name the lease: no box is free, so nothing is final.
    let cost = lease.amount;
    b.far.far().of(WS_A).unnamed = true;
    let page = b.meter();
    assert!(page.postings[0].amount == 0 && !page.postings[0].settled);
    assert_eq!(page.postings[1].amount, 1_234 + cost);
}

/// Money that reached a card ends everything, and nothing new is made, however small it is.
#[test]
fn a_bill_ends_all() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    b.far.far().of(WS_A).billed = "0.0000001";
    let page = b.meter();
    assert_eq!(page.cash, CashRisk::Possible);
    assert_eq!(
        page.flags,
        [words::BILLED, said::UNCOVERED_COST, said::END_ALL]
    );
    let ask = b.quote_ask();
    let reply = b.quote(&ask);
    assert!(reply.offers.is_empty());
    assert_eq!(reply.denials[0].word, words::BILLED);
    let word = words::BILLED;
    assert_eq!(b.up(&good), RentState::Refused { word });
    assert_eq!(b.far.asked(On::Create), 0);
    // Credits that do not cover what was metered are no bill: Modal's own word on the bill counts.
    let mut far = b.far.far();
    (far.of(WS_A).billed, far.of(WS_A).beside) = ("0.00", 12_418_700);
    far.of(WS_A).credits_applied = "12.41";
    drop(far);
    let page = b.meter();
    assert!(page.flags.is_empty());
    assert_eq!(page.cash, CashRisk::Unknown);
}

/// Two credits are one chain: the month's own is drawn down first, and what an earlier month drew of the other is not
/// known here.
#[test]
fn two_credits_are_read_as_one_chain() {
    let mut b = Bench::new();
    let ctx = bound(&mut b.v, WS_A, token_of(WS_A));
    let login = crate::bench::kept_login(
        &mut b.v,
        ctx.account,
        &pack_provider_modal::wire::host(WS_A),
        token_of(WS_A),
    );
    let ends_at = Moment(b.v.now() + 90 * 24 * HOUR);
    let args = BindArgs {
        v: 1,
        workspace: WS_A.into(),
        login,
        terms: Terms {
            promo_credit: Some((500_000_000, ends_at)),
            ..terms()
        },
    };
    let seen: AccountSeen = b.v.owner(verbs::ACCOUNT_BIND, &args, home());
    b.ctx.binding_commit = seen.binding_commit;
    b.far.far().of(WS_A).beside = 31_000_000;
    let page = b.meter();
    let funds: Vec<_> = (page.funds.iter())
        .map(|one| (one.drain_order, one.granted, one.remaining))
        .collect();
    assert_eq!(
        funds,
        [(1, Some(30_000_000), Some(0)), (2, Some(500_000_000), None)]
    );
    assert_eq!(page.funds[1].ends_at, Some(ends_at));
}

#[test]
fn a_reading_that_is_not_whole_proves_nothing_and_one_that_does_not_read_is_none() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    b.down(&delete);
    b.later(2 * HOUR);
    b.far.far().of(WS_A).certifies = true;
    assert!(b.meter().postings[0].settled);
    b.far.far().of(WS_A).whole = false;
    let page = b.meter();
    assert!(!page.whole && page.flags == [said::PARTIAL_READING]);
    assert!(page.postings.iter().all(|posting| !posting.settled));
    b.far.far().of(WS_A).whole = true;

    let now = b.v.now();
    let good = b.far.far().of(WS_A).meter(now);
    let ask = b.meter_ask();
    let mut read = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut one = good.clone();
        change(&mut one);
        b.far.far().lay(On::Meter, Fault::Says(one));
        b.ask::<MeterPage>(op::METER, &ask)
    };
    assert!(read(&|_| {}).is_ok());
    assert!(read(&|one| one["a new field"] = json!(1)).is_ok());
    for field in [
        "billing",
        "whole",
        "tariff",
        "as_of",
        "volumes",
        "by_lease",
        "pending_bytes",
    ] {
        let heard = read(&|one| drop(one.as_object_mut().unwrap().remove(field)));
        assert_eq!(heard, Err(words::UNREADABLE), "{field}");
    }
    // An amount is a text, and the moments follow on each other.
    let heard = read(&|one| one["billing"]["billed_usd"] = json!(0.0));
    assert_eq!(heard, Err(words::UNREADABLE));
    let heard = read(&|one| one["billing"]["metered_usd"] = json!("-1.00"));
    assert_eq!(heard, Err(words::UNREADABLE));
    for field in ["through", "report_end"] {
        let heard = read(&|one| one["billing"][field] = one["cycle"]["end"].clone());
        assert_eq!(heard, Err(words::UNREADABLE), "{field}");
    }
    for last in [json!(null), json!("true")] {
        let heard = read(&|one| one["by_lease"][0]["final"] = last.clone());
        assert_eq!(heard, Err(words::UNREADABLE));
    }
    let heard = read(&|one| one["workspace"] = json!("ws-b"));
    assert_eq!(heard, Err(words::WRONG_WORKSPACE));
    // A clock that runs an hour before ours.
    let ahead = forms_compute::kit::moment::write(Moment(now + HOUR));
    let page = read(&|one| one["as_of"] = json!(ahead)).unwrap();
    assert!(!page.whole && page.as_of == Moment(b.v.now()));
}
