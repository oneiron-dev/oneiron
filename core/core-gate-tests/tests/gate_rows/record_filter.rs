//! The vault's record (`vault.receipts`) narrowed for a reader: acts alone, what did not go through, one actor, one
//! Grant. The upkeep left out is counted page by page, and nobody but the Owner reads any of it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::ReceiptEnd;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::ERASE_ENTRIES;
use core_gate::core_body::part_b::people::PUT_OUT;
use core_gate::core_body::part_b::vault::*;
use core_memory::shapes::KIND_RECORD;
use core_rows::scope::Moment;
use laboratory::*;

fn ask(to: u64) -> ReceiptsFilterAsk {
    ReceiptsFilterAsk {
        from: Moment(0),
        to: Moment(to),
        after: None,
        under: None,
        order: ReceiptsOrder::Oldest,
        size: None,
        acts_only: None,
        actor: None,
        non_applied: None,
    }
}

fn upkeep(receipts: &[ReceiptListed]) -> usize {
    let of_upkeep = |r: &&ReceiptListed| matches!(r.verb.as_str(), "gate.tick" | "gate.hear");
    receipts.iter().filter(of_upkeep).count()
}

#[test]
fn record_filters_real_gate_acts_actor_vs_for_whom_non_applied_and_upkeep() {
    let ear = pack_of(hears(Name::new("ear"), &[KIND_RECORD]), |_| {
        Ok(Default::default())
    });
    let mut lab = Lab::with_packs(vec![ear]);
    let bob = lab.let_in("Bob", &[]);
    let grant = lab.give(bob.holder(), &[powers::READ]);
    let owner = Holder::person(lab.owner);
    let note = lab.keep(OWNER, KIND_RECORD, "a note", world("home"));
    lab.tick();
    // A read that is done leaves no receipt, one that is refused does: Bob's for the Owner, of a page of none.
    let no_page = ReceiptsFilterAsk {
        size: Some(0),
        ..ask(lab.clock)
    };
    refused(lab.call_for(&bob, owner, RECEIPTS, &no_page));
    refused(lab.call(&bob, PUT_OUT, &()));
    held(lab.call_at(OWNER, memory::ERASE, &note, world("home")));
    lab.keep(OWNER, KIND_RECORD, "another", world("home"));
    lab.tick();
    let to = lab.clock;
    lab.later(1_000);

    let whole: ReceiptsPage = lab.read(OWNER, RECEIPTS, &ask(to));
    let all_upkeep = upkeep(&whole.receipts);
    for verb in ["gate.tick", "gate.hear"] {
        assert!(whole.receipts.iter().any(|r| r.verb.as_str() == verb));
    }
    // The ask as it was before the filters is answered byte for byte alike.
    let old = ReceiptsAsk {
        from: Moment(0),
        to: Moment(to),
        after: None,
    };
    assert_eq!(lab.read::<_, ReceiptsPage>(OWNER, RECEIPTS, &old), whole);

    let mut read = |ask: ReceiptsFilterAsk| -> (Vec<ReceiptListed>, usize) {
        let page: ReceiptsCountedPage = lab.read(OWNER, RECEIPTS, &ask);
        assert_eq!(upkeep(&page.receipts), 0);
        (page.receipts, page.upkeep.unwrap() as usize)
    };
    let plain = ReceiptsFilterAsk {
        acts_only: Some(false),
        ..ask(to)
    };
    let (receipts, left_out) = read(plain);
    assert_eq!(left_out, all_upkeep);
    assert_eq!(receipts.len() + left_out, whole.receipts.len());
    let only_acts = ReceiptsFilterAsk {
        acts_only: Some(true),
        ..ask(to)
    };
    let (acts, left_out) = read(only_acts.clone());
    assert!(!acts.is_empty() && acts.iter().all(|r| r.did == Did::Act));
    assert_eq!(left_out, all_upkeep);
    let (not_applied, _) = read(ReceiptsFilterAsk {
        non_applied: Some(true),
        ..ask(to)
    });
    for end in [ReceiptEnd::Refused, ReceiptEnd::Held] {
        assert!(not_applied.iter().any(|r| r.end == end));
    }
    assert!(not_applied.iter().all(|r| r.end != ReceiptEnd::Applied));

    // An actor is who acted, not whom the act was for.
    let of = |actor, under| ReceiptsFilterAsk {
        actor: Some(actor),
        under,
        ..ask(to)
    };
    let (bobs, left_out) = read(of(bob.holder(), Some(grant.0)));
    assert_eq!((bobs.len(), left_out), (1, 0));
    assert_eq!(bobs[0].verb, RECEIPTS);
    let (owners, _) = read(of(owner, None));
    assert!(
        owners
            .iter()
            .all(|r| r.actor == owner && r.receipt != bobs[0].receipt)
    );

    // Page after page, either way: each receipt once and each upkeep counted once.
    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        let mut ask = ReceiptsFilterAsk {
            order,
            size: Some(2),
            ..only_acts.clone()
        };
        let (mut paged, mut counted) = (Vec::new(), 0);
        loop {
            let page: ReceiptsCountedPage = lab.read(OWNER, RECEIPTS, &ask);
            paged.extend(page.receipts);
            counted += page.upkeep.unwrap() as usize;
            ask.after = page.next;
            if ask.after.is_none() {
                break;
            }
        }
        if order == ReceiptsOrder::Newest {
            paged.reverse();
        }
        assert_eq!((paged, counted), (acts.clone(), all_upkeep));
    }
    let nothing = ReceiptsCountedPage {
        receipts: Vec::new(),
        next: None,
        upkeep: Some(0),
    };
    assert_eq!(
        lab.read::<_, ReceiptsCountedPage>(&bob, RECEIPTS, &only_acts),
        nothing
    );
}

#[test]
fn checkin_erase_entries_is_preserved_alongside_filtered_record() {
    let mut lab = Lab::rooted();
    let note = lab.keep(OWNER, KIND_RECORD, "to erase", world("home"));
    let erase = lab.call_at(OWNER, memory::ERASE, &note, world("home"));
    lab.settled(erase);
    let entries: Vec<core_checkin::EraseEntry> = lab.read(OWNER, ERASE_ENTRIES, &());
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].verb, memory::ERASE);
}
