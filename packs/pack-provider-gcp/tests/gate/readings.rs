//! The meter, the project's billing, and the job that takes the cost messages.

use crate::bench::Bench;
use crate::google::{ACCOUNTS, PROJECTS, costs};
use core_pack_api::rows::scope::Moment;
use forms_compute::CashRisk;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::RentState;
use pack_provider_gcp::{wire::Budget, words};

/// Each time the meter is read the billing is asked for, and nothing here ever switches it.
#[test]
fn billing_that_is_off_ends_everything_and_makes_nothing() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    assert_eq!(b.meter("").flags, []);
    let before = b.far.asked("/billingInfo");
    b.far.far().first().billing_on = false;
    for _ in 0..2 {
        let page = b.meter("");
        assert_eq!(page.flags, [said::BILLING_OFF, said::END_ALL]);
        assert_ne!(page.cash, CashRisk::Impossible);
    }
    assert_eq!(b.far.asked("/billingInfo"), before + 2);
    let quote = b.quote_ask();
    assert_eq!(b.quote(&quote).denials[0].word, said::BILLING_OFF);
    let word = said::BILLING_OFF;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
    assert_eq!(
        b.far.asked("/billingInfo"),
        b.far.asked("GET /v1/projects/")
    );
}

#[test]
fn a_project_moved_to_another_billing_account_starts_nothing_new() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().first().billing_account = ACCOUNTS[1].into();
    let page = b.meter("");
    assert_eq!(page.flags, [words::BILLING_ACCOUNT_CHANGED, said::STOP_NEW]);
    let word = words::BILLING_ACCOUNT_CHANGED;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
}

/// The machines, then the disks, a page at a time, under one number.
#[test]
fn the_meter_is_read_to_its_last_page() {
    let mut b = Bench::new();
    for one in ["one", "two", "three"] {
        b.a_box(one);
    }
    b.far.far().page = 2;
    let (mut cursor, mut pages) = (String::new(), Vec::new());
    loop {
        let page = b.meter(&cursor);
        cursor = page.next.clone().unwrap_or_default();
        pages.push(page);
        if cursor.is_empty() {
            break;
        }
    }
    let counts: Vec<_> = pages
        .iter()
        .map(|p| (p.boxes.len(), p.volumes.len()))
        .collect();
    assert_eq!(counts, [(2, 0), (1, 0), (0, 2), (0, 1)]);
    assert!(
        pages
            .iter()
            .all(|p| p.whole && p.sequence == pages[0].sequence)
    );
    assert_eq!(b.far.asked("/billingInfo"), 3 * 2 + 4);
    // No budget spoke yet: nothing certifies a charge.
    assert_eq!((pages[0].through, pages[0].funds.len()), (Moment(0), 0));
}

/// What the credit does not cover stops what is new; each figure is a whole month, and the last one counts.
#[test]
fn a_cost_that_no_credit_covers_stops_what_is_new() {
    let mut b = Bench::new();
    b.later(1);
    let (project, account) = (PROJECTS[0], ACCOUNTS[0]);
    b.far.far().publish(
        project,
        Budget::Readout,
        &costs(Budget::Readout, "USD", "12.345678", "300.0"),
        account,
    );
    b.far.far().publish(
        project,
        Budget::Stop,
        &costs(Budget::Stop, "USD", "0.0", "1.0"),
        account,
    );
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, []);
    let fund = &page.funds[0];
    assert_eq!(
        (fund.granted, fund.remaining),
        (Some(300_000_000), Some(287_654_322))
    );
    assert_eq!(fund.unit.name, unit::USD_MICRO);
    assert!(page.through > Moment(0) && page.through <= page.as_of);
    assert_eq!(b.far.far().first().acknowledged.len(), 2);

    // Nothing new: the older figure stays, with its own moment.
    b.collect();
    assert_eq!(b.meter("").through, page.through);
    let ask = b.up_ask("a box");

    b.far.far().publish(
        project,
        Budget::Stop,
        &costs(Budget::Stop, "USD", "0.01", "1.0"),
        account,
    );
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, [said::UNCOVERED_COST, said::STOP_NEW]);
    assert_eq!(page.cash, CashRisk::Possible);
    let word = said::UNCOVERED_COST;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
    assert!(b.far.far().first().messages.values().all(Vec::is_empty));
}

/// Yen are counted as yen; a message of another billing account is none of this account's, and one that does not read
/// leaves a doubt until a later one reads.
#[test]
fn a_message_is_read_whole_and_for_its_own_account() {
    let mut b = Bench::new();
    b.turn_to(1);
    let (project, account) = (PROJECTS[1], ACCOUNTS[1]);
    b.far.far().publish(
        project,
        Budget::Readout,
        &costs(Budget::Readout, "JPY", "1500", "45000"),
        account,
    );
    b.far.far().publish(
        project,
        Budget::Stop,
        &costs(Budget::Stop, "JPY", "0", "1"),
        account,
    );
    b.collect();
    b.far.far().publish(
        project,
        Budget::Stop,
        &costs(Budget::Stop, "JPY", "7", "1"),
        ACCOUNTS[0],
    );
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, []);
    assert_eq!(page.funds[0].unit.name, unit::JPY_MICRO);
    assert_eq!(page.funds[0].remaining, Some(43_500_000_000));
    assert_eq!(page.cash, CashRisk::Unknown);

    b.far
        .far()
        .publish_raw(project, Budget::Stop, "bm90IGEgZmlndXJl", account);
    b.collect();
    assert_eq!(b.meter("").flags, [said::PARTIAL_READING, said::STOP_NEW]);
    b.far.far().publish(
        project,
        Budget::Stop,
        &costs(Budget::Stop, "JPY", "0", "1"),
        account,
    );
    b.collect();
    assert_eq!(b.meter("").flags, []);
    // The first account heard none of it.
    b.turn_to(0);
    assert_eq!(b.meter("").funds.len(), 0);
}
