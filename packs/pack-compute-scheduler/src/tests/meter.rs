//! One reading is whole or none, a charge read twice counts once, and a create's last charge is told from a passing
//! one (CS-12).

use super::made_up::*;
use crate::forms::kit::label;
use crate::forms::rent::{MeterPage, PostingObs};
use crate::forms::*;
use crate::meter::*;
use crate::names::words;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;

fn posting(n: usize, amount: u64) -> PostingObs {
    PostingObs {
        id: format!("posting-{n}"),
        lease_tag: label::key_label(&id("create")),
        unit: credit(),
        amount,
        at: NOW,
        settled: true,
    }
}

fn page(postings: Vec<PostingObs>, next: Option<&str>) -> MeterPage {
    MeterPage {
        v: V1,
        sequence: 7,
        as_of: NOW,
        through: NOW,
        funds: Vec::new(),
        postings,
        quota: Vec::new(),
        boxes: Vec::new(),
        volumes: Vec::new(),
        flags: Vec::new(),
        cash: CashRisk::Impossible,
        auto_top_up: Switch::Off,
        tariff: id("tariff"),
        whole: true,
        next: next.map(str::to_owned),
        evidence: id("page"),
    }
}

pub fn made(maximum: u64) -> BoxUsageRow {
    BoxUsageRow {
        create_key: id("create"),
        effect: id("effect"),
        lease: id("lease"),
        key: AttemptKey {
            place: home(),
            order: id("order"),
            attempt: 0,
        },
        provider: crate::names::provider::STANDIN,
        account: id("acct-promo"),
        billing_domain: id("billing"),
        storage_domain: id("storage"),
        quota_domain: id("quota"),
        unit: credit(),
        maximum,
        peak_per_hour: 0,
        vcpus: 2,
        slots: 1,
        resource: None,
        machine: None,
        made_at: Moment(0),
        stop_by: NOW,
        policy: Revision {
            row: stored::policy(&id("policy"), 1),
            version: id("v"),
        },
        gone_at: None,
        billed_ms: None,
        invoice: None,
        closed: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// However the postings are cut into pages, and however often one of them comes again, the sum is the same.
    #[test]
    fn the_sum_of_a_reading_does_not_depend_on_its_pages(
        amounts in prop::collection::vec(0u64..1_000, 1..12),
        cut in any::<prop::sample::Index>(),
        again in any::<prop::sample::Index>(),
    ) {
        let all: Vec<PostingObs> =
            amounts.iter().enumerate().map(|(n, amount)| posting(n, *amount)).collect();
        let at = cut.index(all.len());
        let mut second = all[at..].to_vec();
        second.push(all[again.index(all.len())].clone());
        let pages = [page(all[..at].to_vec(), Some("2")), page(second, None)];
        let reading = Reading::of(&pages, 0, NOW).unwrap();
        let invoice = reading.invoice(&made(1)).unwrap();
        prop_assert_eq!(invoice.amount, amounts.iter().sum::<u64>());
        prop_assert!(!invoice.last);
    }
}

#[test]
fn a_reading_in_part_or_at_odds_with_itself_is_none() {
    let of = |pages: &[MeterPage], after| Reading::of(pages, after, NOW).map(|_| ());
    let good = page(vec![posting(0, 5)], None);
    assert_eq!(of(std::slice::from_ref(&good), 7), Ok(()));
    assert_eq!(of(&[], 0), Err(words::PARTIAL_READING));
    let change = |change: &dyn Fn(&mut MeterPage)| {
        let mut one = good.clone();
        change(&mut one);
        of(&[one], 7)
    };
    assert_eq!(change(&|p| p.whole = false), Err(words::PARTIAL_READING));
    assert_eq!(
        change(&|p| p.next = Some("2".into())),
        Err(words::PARTIAL_READING)
    );
    assert_eq!(change(&|p| p.sequence = 6), Err(words::STALE_READING));
    assert_eq!(
        change(&|p| p.as_of = Moment(NOW.0 + 1)),
        Err(words::STALE_READING)
    );
    assert_eq!(
        change(&|p| p.as_of = Moment(NOW.0 - 1)),
        Err(words::STALE_READING)
    );
    let first = page(Vec::new(), Some("2"));
    let other = MeterPage {
        sequence: 8,
        ..good.clone()
    };
    assert_eq!(of(&[first, other], 0), Err(words::IN_DOUBT));
    // One charge with two amounts is no charge anybody can name.
    let twice = page(vec![posting(0, 5), posting(0, 6)], None);
    assert_eq!(of(&[twice], 0), Err(words::IN_DOUBT));
}

#[test]
fn a_charge_is_the_last_once_the_box_is_gone_and_every_posting_is_final() {
    let invoice = |postings: Vec<PostingObs>, made: &BoxUsageRow| {
        let reading = Reading::of(&[page(postings, None)], 0, NOW).unwrap();
        reading.invoice(made).map(|one| (one.amount, one.last))
    };
    let gone = |at| BoxUsageRow {
        gone_at: Some(Moment(at)),
        ..made(1)
    };
    assert_eq!(invoice(vec![], &made(1)), None);
    assert_eq!(invoice(vec![posting(0, 5)], &made(1)), Some((5, false)));
    assert_eq!(invoice(vec![posting(0, 5)], &gone(NOW.0)), Some((5, true)));
    assert_eq!(
        invoice(vec![posting(0, 5)], &gone(NOW.0 + 1)),
        Some((5, false))
    );
    let open = PostingObs {
        settled: false,
        ..posting(1, 2)
    };
    assert_eq!(
        invoice(vec![posting(0, 5), open], &gone(NOW.0)),
        Some((7, false))
    );
    // A box that stood and cost nothing is charged nothing; one that never stood is no charge at all.
    assert_eq!(invoice(vec![], &gone(NOW.0)), Some((0, true)));
    let never = BoxUsageRow {
        billed_ms: Some(0),
        ..gone(NOW.0)
    };
    assert_eq!(invoice(vec![], &never), None);
    // What cannot be added, or is in another unit, is more than any hold.
    let much = vec![posting(0, u64::MAX), posting(1, 1)];
    assert_eq!(invoice(much, &gone(NOW.0)), Some((u64::MAX, true)));
    let yen = PostingObs {
        unit: BillUnit {
            name: crate::names::unit::JPY_MICRO,
            ..credit()
        },
        ..posting(0, 1)
    };
    assert_eq!(invoice(vec![yen], &gone(NOW.0)), Some((u64::MAX, true)));
}

#[test]
fn a_tariff_is_rounded_up_and_never_above_what_was_held() {
    let mut offer = offer(1_000);
    assert_eq!(by_tariff(&offer, NOW, NOW, None, id("e")), None);
    offer.settle = SettleBasis::TariffTimesProviderClock;
    offer.facts.peak_per_hour = 3_600;
    (offer.facts.rounding_ms, offer.facts.least_billed_ms) = (1_000, 2_000);
    let cost = |billed| {
        let gone = Moment(NOW.0 + 10_000);
        by_tariff(&offer, NOW, gone, billed, id("e")).map(|one| (one.amount, one.last))
    };
    assert_eq!(cost(Some(1)), Some((2, true)));
    assert_eq!(cost(Some(2_001)), Some((3, true)));
    assert_eq!(cost(Some(u64::MAX)), Some((1_000, true)));
    // With no clock of the provider's, all the time since the create.
    assert_eq!(cost(None), Some((10, true)));
}
