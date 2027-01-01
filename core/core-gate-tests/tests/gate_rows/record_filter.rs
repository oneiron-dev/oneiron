//! The vault's record (`vault.receipts`) narrowed for a reader: acts alone, what did not go through, one actor, one
//! Grant. Upkeep is counted page by page within the caller's reach.

use crate::laboratory::*;
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::ReceiptEnd;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::ERASE_ENTRIES;
use core_gate::core_body::part_b::people::PUT_OUT;
use core_gate::core_body::part_b::vault::*;
use core_memory::shapes::KIND_RECORD;
use core_rows::scope::Moment;

fn ask(to: u64) -> ReceiptsFilterAsk {
    ReceiptsAsk {
        from: Moment(0),
        to: Moment(to),
        after: None,
    }
    .into()
}

fn check_pages(
    lab: &mut Lab,
    mut query: ReceiptsFilterAsk,
    expected: &[ReceiptListed],
    upkeep: u64,
) {
    let mut receipts = Vec::new();
    let mut counted = 0;
    loop {
        let page: ReceiptsCountedPage = lab.read(OWNER, RECEIPTS, &query);
        assert!(query.size.is_none_or(|size| page.receipts.len() <= size));
        counted += page.upkeep.expect("counted mode");
        assert!(page.next.is_none() || Some(page.receipts.len()) == query.size);
        receipts.extend(page.receipts);
        if page.next.is_none() {
            break;
        }
        assert_ne!(page.next, query.after);
        assert!(receipts.len() < expected.len());
        query.after = page.next;
    }
    if query.order == ReceiptsOrder::Newest {
        receipts.reverse();
    }
    assert_eq!(receipts, expected);
    assert_eq!(counted, upkeep);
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
    assert_eq!(whole.next, None);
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

    let (upkeep, entries): (Vec<_>, Vec<_>) = whole
        .receipts
        .into_iter()
        .partition(|r| matches!(r.verb.as_str(), "gate.tick" | "gate.hear"));
    let count = upkeep.len() as u64;
    let only_acts = ReceiptsFilterAsk {
        acts_only: Some(true),
        ..ask(to)
    };
    let acts: Vec<_> = entries
        .iter()
        .filter(|r| r.did == Did::Act)
        .cloned()
        .collect();
    assert!(!acts.is_empty() && acts.len() < entries.len());

    for (only, expected) in [(false, &entries), (true, &acts)] {
        for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
            for size in [None, Some(1), Some(2), Some(3)] {
                let query = ReceiptsFilterAsk {
                    acts_only: Some(only),
                    order,
                    size,
                    ..ask(to)
                };
                check_pages(&mut lab, query, expected, count);
            }
        }
    }
    let failed: Vec<_> = entries
        .iter()
        .filter(|r| r.end != ReceiptEnd::Applied)
        .cloned()
        .collect();
    for end in [ReceiptEnd::Refused, ReceiptEnd::Held] {
        assert!(failed.iter().any(|r| r.end == end));
    }
    let query = ReceiptsFilterAsk {
        non_applied: Some(true),
        ..ask(to)
    };
    check_pages(&mut lab, query, &failed, count);

    // Bob requested the page on the owner's behalf. Only Bob's filter may select it.
    let of = |actor, under| ReceiptsFilterAsk {
        actor: Some(actor),
        under,
        ..ask(to)
    };
    let bobs: ReceiptsCountedPage = lab.read(OWNER, RECEIPTS, &of(bob.holder(), Some(grant.0)));
    assert_eq!(
        (bobs.receipts.len(), bobs.next, bobs.upkeep),
        (1, None, Some(0))
    );
    let refused = &bobs.receipts[0];
    assert_eq!((&refused.verb, refused.actor), (&RECEIPTS, bob.holder()));
    assert_eq!(refused.end, ReceiptEnd::Refused);
    let owners: Vec<_> = entries.into_iter().filter(|r| r.actor == owner).collect();
    assert!(!owners.iter().any(|r| r.receipt == refused.receipt));
    let owner_count = upkeep.iter().filter(|r| r.actor == owner).count() as u64;
    check_pages(&mut lab, of(owner, None), &owners, owner_count);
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

#[test]
fn receipts_grant_b3_pack_reads_refused_run_receipt_in_its_grant_and_sees_nothing_outside_place() {
    use core_base::register::Refusal;
    use core_decls::grant::pack_holder;
    use core_gate::CallAnswer;

    const PACK: Name = Name::new("healthprobe");
    const DETECT: Name = Name::new("healthprobe.detect");
    const TRY: Name = Name::new("healthprobe.run");
    const FAILED: Name = Name::new("healthprobe.failed");

    let mut declaration = declared(PACK, &[DETECT]);
    declaration.verbs.push(writes(&PACK, &TRY));
    declaration.words.error_words = vec![FAILED];
    let probe = pack_of(declaration, |run| {
        if *run.verb == TRY {
            return Err(Refusal::new(FAILED, "the run was refused"));
        }
        let bytes = run.nested(&RECEIPTS, run.input)?;
        Ok(says(&decode::<ReceiptsMetaPage>(&bytes)))
    });
    let mut lab = Lab::with_packs(vec![probe]);
    let home = world("home");
    let other = world("other");
    let holder = pack_holder(&PACK);
    lab.give(holder, &[powers::READ]);
    let from = Moment(lab.clock);
    let [here, away] = [home, other].map(|place| {
        let CallAnswer::Refused {
            refusal,
            receipt: Some(receipt),
        } = lab.call_at(OWNER, TRY, &(), place)
        else {
            panic!("expected a refused run with a receipt");
        };
        assert_eq!(refusal.word, FAILED);
        assert_eq!(receipt.place, place);
        receipt
    });
    let query = ReceiptsScopedAsk {
        from,
        non_applied: Some(true),
        include_meta: Some(true),
        ..ask(lab.clock).into()
    };
    let detect = |lab: &mut Lab| -> ReceiptsMetaPage { lab.read_at(OWNER, DETECT, &query, home) };
    // Even an Owner calling through this pack does not lend it the Owner's reach.
    let closed = detect(&mut lab);
    assert!(closed.receipts.is_empty());
    assert_eq!(closed.meta, Some(vec![]));
    assert_eq!((closed.next, closed.upkeep), (None, Some(0)));

    lab.give_at(holder, &[powers::VAULT_RECEIPTS], home);
    let page = detect(&mut lab);
    assert_eq!(page.receipts.len(), 1);
    let listed = &page.receipts[0];
    assert_eq!(listed.receipt, here.id);
    assert_ne!(listed.receipt, away.id);
    assert_eq!(listed.verb, TRY);
    assert_eq!(listed.end, ReceiptEnd::Refused);
    assert_eq!(page.next, None);
    let meta = page.meta.unwrap();
    assert_eq!(meta.len(), 1);
    assert_eq!(meta[0].word, Some(FAILED));
    assert_eq!(meta[0].place, home);
    assert_eq!(meta[0].made_with, here.made_with);
    assert_eq!(meta[0].cost, here.cost);
}

#[test]
fn b3_fix_hold_gate_agent_place_grant_for_owner_scoped_to_grant_place() {
    use core_rows::scope::{Axis, Place};

    let mut lab = Lab::rooted();
    let owner = Holder::person(lab.owner);
    let home = world("home");
    let room = Place {
        facet: Axis::One(id("room")),
        ..home
    };
    let other = world("other");

    let agent = lab.let_in_agent("Agent", &[powers::READ]);
    lab.give_at(agent.holder(), &[powers::VAULT_RECEIPTS], home);
    let bob = lab.let_in("Bob", &[powers::READ]);

    lab.later(1);
    let from = Moment(lab.clock);
    lab.keep(OWNER, KIND_RECORD, "in home", home);
    lab.keep(OWNER, KIND_RECORD, "in room", room);
    lab.keep(OWNER, KIND_RECORD, "in other", other);
    let to = lab.clock;

    let query = ReceiptsScopedAsk {
        from,
        include_meta: Some(true),
        ..ask(to).into()
    };

    let owners: ReceiptsMetaPage = lab.read(OWNER, RECEIPTS, &query);
    assert_eq!(owners.receipts.len(), 3);
    let owner_meta = owners.meta.unwrap();
    let home_ids: Vec<_> = owners
        .receipts
        .iter()
        .zip(&owner_meta)
        .filter(|(_, m)| m.place == home || m.place == room)
        .map(|(r, _)| r.receipt)
        .collect();
    assert_eq!(home_ids.len(), 2);

    let page: ReceiptsMetaPage = done_as(lab.call_for(&agent, owner, RECEIPTS, &query));
    let got_ids: Vec<_> = page.receipts.iter().map(|r| r.receipt).collect();
    assert_eq!(got_ids, home_ids);
    let meta = page.meta.unwrap();
    assert_eq!(meta.len(), 2);
    assert_eq!(meta[0].place, home);
    assert_eq!(meta[1].place, room);
    assert_eq!(page.next, None);

    let outside = ReceiptsScopedAsk {
        place: Some(other),
        ..query.clone()
    };
    let empty = ReceiptsMetaPage {
        receipts: Vec::new(),
        next: None,
        upkeep: Some(0),
        meta: Some(Vec::new()),
    };
    for (reader, scope) in [(&agent, &outside), (&bob, &query)] {
        let page: ReceiptsMetaPage = done_as(lab.call_for(reader, owner, RECEIPTS, scope));
        assert_eq!(page, empty);
    }
}
