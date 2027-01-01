//! The meter and the two budgets it asks for.

use crate::aws::budgets;
use crate::bench::Bench;
use core_pack_api::rows::scope::Moment;
use forms_compute::CashRisk;
use forms_compute::names::{op, unit, words as said};
use forms_compute::rent::{MeterPage, QuoteReply, RentState};
use pack_provider_aws::words;
use proofs_host::models::id;
use serde_json::{Value, json};

/// What stands after the credits is a cost nobody meant: it stops what is new, at the quote and at the create.
#[test]
fn a_cost_that_no_credit_covers_stops_what_is_new() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    let page = b.meter("");
    assert_eq!((page.flags, page.cash), (vec![], CashRisk::Unknown));
    let fund = &page.funds[0];
    assert_eq!(fund.unit.name, unit::USD_MICRO);
    assert_eq!(fund.granted, Some(1_000_000_000));
    assert_eq!(fund.remaining, Some(981_580_000));
    assert_eq!(page.through, Moment(0));

    b.far.far().first().budgets = budgets("18.42", "0.0000001");
    let page = b.meter("");
    assert_eq!(page.flags, [said::UNCOVERED_COST, said::STOP_NEW]);
    assert_eq!(page.cash, CashRisk::Possible);
    let word = said::UNCOVERED_COST;
    let quote = b.quote_ask();
    assert_eq!(b.quote(&quote).denials[0].word, word);
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
    // The other account's budgets are its own.
    b.turn_to(1);
    assert_eq!(b.meter("").flags, []);
}

/// A budget that is missing, counts credits the other way or is in another currency says nothing, and nothing new starts.
#[test]
fn a_budget_that_does_not_say_stops_what_is_new() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    // In the stand-in's list the net one comes first: each is read by its name.
    for (path, value) in [
        ("/Budgets/0/BudgetName", json!("another")),
        ("/Budgets/1/BudgetName", json!("another")),
        ("/Budgets/0/CostTypes/IncludeCredit", json!(false)),
        ("/Budgets/0/CalculatedSpend", Value::Null),
        ("/Budgets/0/CalculatedSpend/ActualSpend/Unit", json!("EUR")),
    ] {
        let mut said_now = budgets("18.42", "0.0");
        *said_now.pointer_mut(path).unwrap() = value;
        b.far.far().first().budgets = said_now;
        let word = said::PARTIAL_READING;
        assert_eq!(b.meter("").flags, [word.clone(), said::STOP_NEW], "{path}");
        assert_eq!(b.up(&ask), RentState::Refused { word }, "{path}");
    }
    assert_eq!(b.far.creates().len(), 0);
}

/// The instances, then the volumes nobody holds, a page at a time, under one number.
#[test]
fn the_meter_is_read_to_its_last_page() {
    let mut b = Bench::new();
    for one in ["one", "two", "three"] {
        b.a_box(one);
    }
    for volume in &mut b.far.far().first().volumes {
        volume.holder.clear();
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
    let counts = pages.iter().map(|p| (p.boxes.len(), p.volumes.len()));
    let counts: Vec<_> = counts.collect();
    assert_eq!(counts, [(2, 0), (1, 0), (0, 2), (0, 1)]);
    assert!(pages.iter().all(|p| p.sequence == pages[0].sequence));
}

/// A reading whose budgets changed between two of its pages is none: the page tells what holds now, and no page follows. Nor
/// does a page of one account or one period go on in another.
#[test]
fn a_reading_of_two_states_of_the_budgets_is_not_whole() {
    let mut b = Bench::new();
    b.a_box("a box");
    b.far.far().first().volumes[0].holder.clear();
    let cursor = b.meter("").next.expect("the volumes");
    b.far.far().first().budgets = budgets("18.42", "0.5");
    let page = b.meter(&cursor);
    assert_eq!(page.flags, [said::UNCOVERED_COST, said::STOP_NEW]);
    assert_eq!(
        (page.whole, page.volumes.len(), page.next),
        (false, 0, None)
    );
    let all = b.whole_meter();
    assert_eq!(
        (all.whole, all.boxes.len(), all.volumes.len()),
        (true, 1, 1)
    );
    assert_eq!(all.flags, [said::UNCOVERED_COST, said::STOP_NEW]);

    let cursor = b.meter("").next.expect("the volumes");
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

/// What does not say that it is a stand-in is taken for AWS itself, which needs signed requests: nothing is offered or made.
#[test]
fn nothing_is_made_where_no_stand_in_answers() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    let silent = json!({ "Budgets": budgets("18.42", "0.0")["Budgets"] });
    b.far.far().first().budgets = silent;
    let quote = b.quote_ask();
    let refused = Err(words::NOT_SIGNED);
    assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &quote), refused);
    assert_eq!(b.ask::<RentState>(op::UP, &ask), Err(words::NOT_SIGNED));
    assert_eq!(b.far.creates().len(), 0);
}
