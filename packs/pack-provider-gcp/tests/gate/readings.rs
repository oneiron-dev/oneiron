//! The meter, the project's billing, and the job that takes the cost messages.

use crate::bench::Bench;
use crate::google::{ACCOUNTS, Fault, On, PROJECTS, costs};
use core_pack_api::rows::scope::Moment;
use forms_compute::CashRisk;
use forms_compute::names::{op, unit, words as said};
use forms_compute::rent::{MeterPage, RentState};
use pack_provider_gcp::{wire::Budget, words};
use proofs_host::models::id;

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
        &costs(Budget::Readout, "USD", "12.345678", "300.0"),
        account,
    );
    b.far
        .far()
        .publish(project, &costs(Budget::Stop, "USD", "0.0", "1.0"), account);
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, []);
    let fund = &page.funds[0];
    // The amount of a budget is a bound somebody wrote, and when a message came says nothing of what is not in it yet.
    assert_eq!((fund.granted, fund.remaining), (None, None));
    assert_eq!(fund.unit.name, unit::USD_MICRO);
    assert_eq!((page.through, page.cash), (Moment(0), CashRisk::Unknown));
    assert_eq!(b.far.far().first().acknowledged.len(), 2);

    // Nothing new: the older figure stays.
    b.collect();
    assert_eq!(b.meter("").funds, page.funds);
    let ask = b.up_ask("a box");

    b.far
        .far()
        .publish(project, &costs(Budget::Stop, "USD", "0.01", "1.0"), account);
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, [said::UNCOVERED_COST, said::STOP_NEW]);
    assert_eq!(page.cash, CashRisk::Possible);
    let word = said::UNCOVERED_COST;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
    assert!(b.far.far().first().messages.is_empty());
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
        &costs(Budget::Readout, "JPY", "1500", "45000"),
        account,
    );
    b.far
        .far()
        .publish(project, &costs(Budget::Stop, "JPY", "0", "1"), account);
    b.collect();
    b.far
        .far()
        .publish(project, &costs(Budget::Stop, "JPY", "7", "1"), ACCOUNTS[0]);
    b.collect();
    let page = b.meter("");
    assert_eq!(page.flags, []);
    assert_eq!(page.funds[0].unit.name, unit::JPY_MICRO);
    // Nobody here is enrolled with the account it names, so nobody keeps it, and it is left where it is.
    assert_eq!(b.far.far().projects[project].messages.len(), 1);
    assert_eq!(page.cash, CashRisk::Unknown);

    b.far
        .far()
        .publish_raw(project, "bm90IGEgZmlndXJl", account);
    b.collect();
    assert_eq!(b.meter("").flags, [said::PARTIAL_READING, said::STOP_NEW]);
    b.far
        .far()
        .publish(project, &costs(Budget::Stop, "JPY", "0", "1"), account);
    b.collect();
    assert_eq!(b.meter("").flags, []);
    // The first account heard none of it.
    b.turn_to(0);
    assert_eq!(b.meter("").funds.len(), 0);
}

/// That billing is off is told at once, also while Google shows nothing else: what ends everything waits for no listing.
#[test]
fn the_end_of_everything_is_told_though_no_machine_can_be_listed() {
    for status in [403, 500] {
        let mut b = Bench::new();
        b.a_box("a box");
        b.far.far().first().billing_on = false;
        b.far
            .far()
            .lay(On::Machines, Fault::Error(status, "a fault"));
        let page = b.meter("");
        assert_eq!(page.flags, [said::BILLING_OFF, said::END_ALL], "{status}");
        assert_eq!((page.whole, page.boxes.len()), (false, 0));
        // The disks may still be had, and their page says it again.
        let page = b.meter(&page.next.expect("the disks"));
        assert_eq!(page.flags, [said::BILLING_OFF, said::END_ALL]);
        assert_eq!((page.volumes.len(), page.next), (1, None));

        b.far.far().first().billing_on = true;
        b.far.far().first().billing_account = ACCOUNTS[1].into();
        b.far
            .far()
            .lay(On::Machines, Fault::Error(status, "a fault"));
        let page = b.meter("");
        assert_eq!(page.flags, [words::BILLING_ACCOUNT_CHANGED, said::STOP_NEW]);
        assert!(!page.whole);

        // With nothing to tell, a listing that cannot be had is no page at all.
        b.far.far().first().billing_account = ACCOUNTS[0].into();
        b.far
            .far()
            .lay(On::Machines, Fault::Error(status, "a fault"));
        let ask = b.meter_ask("");
        assert!(b.ask::<MeterPage>(op::METER, &ask).is_err());
    }
}

/// A reading whose billing changed between two of its pages is none: the page tells what holds now, and no page follows.
/// Nor does a page of one account or one period go on in another.
#[test]
fn a_reading_of_two_billings_is_not_whole() {
    let mut b = Bench::new();
    b.a_box("a box");
    let first = b.meter("");
    let cursor = first.next.expect("the disks");
    b.far.far().first().billing_on = false;
    let page = b.meter(&cursor);
    assert_eq!(page.flags, [said::BILLING_OFF, said::END_ALL]);
    assert_eq!(
        (page.whole, page.volumes.len(), page.next),
        (false, 0, None)
    );
    let all = b.whole_meter();
    assert_eq!(
        (all.whole, all.boxes.len(), all.volumes.len()),
        (true, 1, 1)
    );

    // Begun while it was off and read on while it is on: no whole reading either.
    let cursor = b.meter("").next.expect("the disks");
    b.far.far().first().billing_on = true;
    let page = b.meter(&cursor);
    assert_eq!((page.whole, page.flags.len(), page.next), (false, 0, None));

    let cursor = b.meter("").next.expect("the disks");
    let mut another = b.meter_ask(&cursor);
    another.period = id("another period");
    let page: MeterPage = b.ask(op::METER, &another).unwrap();
    assert_eq!((page.whole, page.next), (false, None));
    b.turn_to(1);
    let page = b.meter(&cursor);
    assert_eq!(
        (page.whole, page.volumes.len(), page.next),
        (false, 0, None)
    );
}

/// Two messages of one moment, in either order: a zero never hides a cost.
#[test]
fn of_two_messages_of_one_moment_the_dearer_counts() {
    for order in [["0.0", "0.01"], ["0.01", "0.0"]] {
        for apart in [false, true] {
            let mut b = Bench::new();
            b.later(1);
            let at = b.far.far().now;
            for cost in order {
                b.far.far().now = at;
                let said = costs(Budget::Stop, "USD", cost, "1.0");
                b.far.far().publish(PROJECTS[0], &said, ACCOUNTS[0]);
                if apart {
                    b.collect();
                }
            }
            b.collect();
            let flags = b.meter("").flags;
            assert_eq!(flags, [said::UNCOVERED_COST, said::STOP_NEW], "{order:?}");
        }
    }
}

/// A project that moved has one subscription for both its billing accounts. What is told of one is kept for that one,
/// whoever pulled it, and is not given back as read before somebody keeps it.
#[test]
fn a_moved_projects_messages_go_to_the_account_they_name() {
    let mut b = Bench::new();
    let old = b.ctx.clone();
    b.far.far().first().billing_account = ACCOUNTS[1].into();
    let said = costs(Budget::Stop, "USD", "0.5", "1.0");
    b.far.far().publish(PROJECTS[0], &said, ACCOUNTS[1]);
    b.collect();
    assert_eq!(b.far.far().first().acknowledged.len(), 0);
    assert_eq!(b.far.far().first().messages.len(), 1);
    assert!(!b.meter("").flags.contains(&said::UNCOVERED_COST));

    b.ctx = b.connect(0, 1).unwrap();
    b.collect();
    assert_eq!(b.meter("").flags, [said::UNCOVERED_COST, said::STOP_NEW]);
    assert!(b.far.far().first().messages.is_empty());
    let moved = std::mem::replace(&mut b.ctx, old);
    assert!(!b.meter("").flags.contains(&said::UNCOVERED_COST));

    // A late one about the account of before is the old one's, and hides nothing of the new one's.
    let said = costs(Budget::Stop, "USD", "0.0", "1.0");
    b.far.far().publish(PROJECTS[0], &said, ACCOUNTS[0]);
    b.collect();
    assert!(b.far.far().first().messages.is_empty());
    b.ctx = moved;
    assert_eq!(b.meter("").flags, [said::UNCOVERED_COST, said::STOP_NEW]);
}

/// One that names no billing account may be about this one: new things stop, and it is not given back as read.
#[test]
fn a_message_that_names_no_account_leaves_a_doubt() {
    let mut b = Bench::new();
    b.far.far().publish_raw(PROJECTS[0], "bm90IGEgZmlndXJl", "");
    b.collect();
    assert_eq!(b.meter("").flags, [said::PARTIAL_READING, said::STOP_NEW]);
    assert_eq!(b.far.far().first().messages.len(), 1);
}
