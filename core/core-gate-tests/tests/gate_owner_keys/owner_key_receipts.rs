//! `vault.receipts` in each form of its question: closed it says nothing, not even how many there are; opened it says
//! to the letter what it says to the Owner.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::powers;
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::core_body::part_b::vault::*;
use core_gate::core_body::part_b::words::INPUT_UNREADABLE;
use core_rows::scope::Moment;
use laboratory::*;

#[test]
fn owner_key_receipts() {
    let mut lab = Lab::rooted();
    lab.tick();
    let mina = lab.let_in("Mina", &[powers::READ]);
    let (from, to) = (Moment(0), Moment(lab.clock));
    let record = ReceiptsRecordAsk {
        from,
        to,
        after: None,
        under: None,
        order: ReceiptsOrder::Newest,
        size: Some(2),
    };
    let counted = ReceiptsFilterAsk {
        from,
        to,
        after: None,
        under: None,
        order: ReceiptsOrder::Oldest,
        size: Some(2),
        acts_only: Some(true),
        actor: None,
        non_applied: None,
    };
    let none = encode(&ReceiptsPage {
        receipts: vec![],
        next: None,
    });
    let none_counted = encode(&ReceiptsCountedPage {
        receipts: vec![],
        next: None,
        upkeep: Some(0),
    });
    let ask = |lab: &mut Lab, who: Option<&Device>| {
        let pages = [
            lab.call(who, RECEIPTS, &record),
            lab.call(who, RECEIPTS, &counted),
        ];
        pages.map(|page| done(page).0)
    };
    assert_eq!(ask(&mut lab, Some(&mina)), [none, none_counted]);
    let whole = ask(&mut lab, OWNER);
    let page: ReceiptsPage = decode(&whole[0]);
    assert!(page.receipts.len() == 2 && page.next.is_some());
    lab.open_to(&mina, &RECEIPTS);
    assert_eq!(ask(&mut lab, Some(&mina)), whole);

    let no_page = ReceiptsRecordAsk {
        size: Some(0),
        ..record.clone()
    };
    assert_eq!(
        refused(lab.call(&mina, RECEIPTS, &no_page)).word,
        INPUT_UNREADABLE
    );

    // one Grant that gives an act and its act power is named once on the single Gate decision receipt, and a page by Grant shows it once
    let (_, opening) = opening_of(&SET_NAME);
    let tavi = lab.let_in("Tavi", &[]);
    let both = lab.give(tavi.holder(), &[SET_NAME, opening]);
    let desk = NameArgs {
        machine: lab.machine(),
        name: "Desk".into(),
    };
    let (_, receipt) = done(lab.call(&tavi, SET_NAME, &desk));
    assert_eq!(receipt.under, [both.0]);
    let to = Moment(lab.clock);
    let by_grant = ReceiptsRecordAsk {
        to,
        under: Some(both.0),
        size: None,
        ..record
    };
    let page: ReceiptsPage = lab.read(OWNER, RECEIPTS, &by_grant);
    let of_it = page.receipts.iter().filter(|r| r.receipt == receipt.id);
    assert_eq!(of_it.count(), 1);
}
