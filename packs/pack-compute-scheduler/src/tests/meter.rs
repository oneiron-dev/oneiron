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

/// Nothing was kept before.
const START: (u64, Moment) = (0, Moment(0));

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
        workspace: id("ws-a"),
        project: id("example-project-1"),
        binding_commit: id("binding"),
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
        bad_posting: None,
        no_send: None,
        looked_at: None,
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
        let reading = Reading::of(&pages, START, NOW).unwrap();
        let invoice = reading.invoice(&made(1)).unwrap().unwrap();
        prop_assert_eq!(invoice.amount, amounts.iter().sum::<u64>());
        prop_assert!(!invoice.last);
    }
}

#[test]
fn a_reading_in_part_or_at_odds_with_itself_is_none() {
    let of = |pages: &[MeterPage], after| Reading::of(pages, after, NOW).map(|_| ());
    let good = page(vec![posting(0, 5)], None);
    let kept = (7, NOW);
    assert_eq!(of(std::slice::from_ref(&good), kept), Ok(()));
    assert_eq!(of(&[], START), Err(words::PARTIAL_READING));
    let change = |change: &dyn Fn(&mut MeterPage)| {
        let mut one = good.clone();
        change(&mut one);
        of(&[one], kept)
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
    // What was final once is never open again, and nothing is final after the moment it was read.
    assert_eq!(
        change(&|p| p.through = Moment(NOW.0 - 1)),
        Err(words::STALE_READING)
    );
    let first = page(Vec::new(), Some("2"));
    let other = MeterPage {
        sequence: 8,
        ..good.clone()
    };
    assert_eq!(of(&[first, other], START), Err(words::IN_DOUBT));
    // One charge with two amounts is no charge anybody can name.
    let twice = page(vec![posting(0, 5), posting(0, 6)], None);
    assert_eq!(of(&[twice], START), Err(words::IN_DOUBT));
}

#[test]
fn a_charge_is_the_last_once_the_box_is_gone_and_every_posting_is_final() {
    let invoice = |postings: Vec<PostingObs>, made: &BoxUsageRow| {
        let reading = Reading::of(&[page(postings, None)], START, NOW).unwrap();
        let said = reading.invoice(made)?;
        Ok(said.map(|one| (one.amount, one.last)))
    };
    let gone = |at| BoxUsageRow {
        gone_at: Some(Moment(at)),
        ..made(1)
    };
    assert_eq!(invoice(vec![], &made(1)), Ok(None));
    assert_eq!(invoice(vec![posting(0, 5)], &made(1)), Ok(Some((5, false))));
    assert_eq!(
        invoice(vec![posting(0, 5)], &gone(NOW.0)),
        Ok(Some((5, true)))
    );
    assert_eq!(
        invoice(vec![posting(0, 5)], &gone(NOW.0 + 1)),
        Ok(Some((5, false)))
    );
    let open = PostingObs {
        settled: false,
        ..posting(1, 2)
    };
    assert_eq!(
        invoice(vec![posting(0, 5), open], &gone(NOW.0)),
        Ok(Some((7, false)))
    );
    // A box that stood and cost nothing is charged nothing; one that never stood is no charge at all.
    assert_eq!(invoice(vec![], &gone(NOW.0)), Ok(Some((0, true))));
    let never = BoxUsageRow {
        billed_ms: Some(0),
        ..gone(NOW.0)
    };
    assert_eq!(invoice(vec![], &never), Ok(None));
    // What cannot be added, or is in another unit, is no amount at all.
    let much = vec![posting(0, u64::MAX), posting(1, 1)];
    assert_eq!(invoice(much, &gone(NOW.0)), Err(BadPosting::Overflow));
    let yen = PostingObs {
        unit: BillUnit {
            name: crate::names::unit::JPY_MICRO,
            ..credit()
        },
        ..posting(0, 1)
    };
    assert_eq!(invoice(vec![yen], &gone(NOW.0)), Err(BadPosting::Unit));
}

/// Two creates of one reading are closed on two proofs, and each on the same one whenever it is read again.
#[test]
fn each_create_of_a_reading_has_a_proof_of_its_own() {
    let other = PostingObs {
        lease_tag: label::key_label(&id("other")),
        ..posting(1, 5)
    };
    let pages = [page(vec![posting(0, 5), other], None)];
    let reading = Reading::of(&pages, START, NOW).unwrap();
    let of = |create: &str, effect: &str| {
        let made = BoxUsageRow {
            create_key: id(create),
            effect: id(effect),
            gone_at: Some(NOW),
            ..made(1)
        };
        reading.invoice(&made).unwrap().unwrap()
    };
    let (one, two) = (of("create", "effect"), of("other", "effect-2"));
    assert_eq!((one.amount, two.amount), (5, 5));
    assert_ne!(one.evidence, two.evidence);
    assert_eq!((one.source, two.source), (id("page"), id("page")));
    assert_eq!(of("create", "effect"), one);
}

#[test]
fn a_tariff_is_rounded_up_and_told_also_above_what_was_held() {
    let mut offer = offer(1_000);
    let effect = id("effect");
    assert_eq!(
        by_tariff(&offer, &effect, NOW, NOW, None, id("e")),
        Ok(None)
    );
    offer.settle = SettleBasis::TariffTimesProviderClock;
    offer.facts.peak_per_hour = 3_600;
    (offer.facts.rounding_ms, offer.facts.least_billed_ms) = (1_000, 2_000);
    let cost = |billed| {
        let gone = Moment(NOW.0 + 10_000);
        let said = by_tariff(&offer, &effect, NOW, gone, billed, id("e"))?;
        Ok(said.map(|one| (one.amount, one.last)))
    };
    assert_eq!(cost(Some(1)), Ok(Some((2, true))));
    assert_eq!(cost(Some(2_001)), Ok(Some((3, true))));
    assert_eq!(cost(Some(2_000_000)), Ok(Some((2_000, true))));
    assert_eq!(cost(Some(u64::MAX)), Err(BadPosting::Overflow));
    // With no clock of the provider's, all the time since the create.
    assert_eq!(cost(None), Ok(Some((10, true))));
}
