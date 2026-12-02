//! The sentences of the brief's gate (section 6), each a test named as the sentence or the half of it the core
//! lets this build prove.

use crate::*;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use pack_vault_views::forms::{AgentInboxArgs, Mark, MarkArgs, Marked};
use pack_vault_views::{kinds, verbs, words};
use proofs_host::done;

/// Sentence 2, the half without Check-in's ask (G15): a read writes no row; "done" hides an item; a newer event on
/// it (on its thread: the row it is about) shows the SAME item again; an item with no newer event stays hidden.
#[test]
fn a_read_writes_no_row_done_hides_an_item_and_a_newer_event_on_it_shows_it_again() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let quiet = note(&mut v, "the tool list", home());
    let first = add(&mut v, &add_args(&about, b"e1", "a note was written", vec![]), home());
    let other = add(&mut v, &add_args(&quiet, b"e0", "another note was written", vec![]), home());
    let before = pack_rows(&mut v);
    assert_eq!(before.len(), 2, "the two items are stored");
    assert_eq!(keys_of(&activity(&mut v, home())).len(), 2);
    assert_eq!(pack_rows(&mut v), before, "a read writes no row of the pack's and changes none");

    let owner = v.owner_person().into();
    for item in [&first.item, &other.item] {
        let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: item.clone(), mark: Mark::Done, until: None }, home());
    }
    assert!(activity(&mut v, home()).groups.is_empty(), "done hides both items");

    v.tick_after(1_000);
    let newer = add(&mut v, &add_args(&about, b"e2", "the note was written again", vec![]), home());
    let page = activity(&mut v, home());
    assert_eq!(keys_of(&page), vec![newer.item, first.item], "the newer event shows the done item again; the item with no newer event stays hidden");
    assert!(page.groups[0].items.iter().all(|i| i.mark.is_none()), "a done that gave way shows as no mark");
}

/// Sentence 3, the half without the end of a run (G2): one call gives one item; the same event added twice gives
/// one; the same event about another row is another item; a reader outside the item's place does not get it.
#[test]
fn one_call_gives_one_item_the_same_event_twice_gives_one_and_a_reader_outside_its_place_does_not_get_it() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let args = add_args(&about, b"e1", "a note was written", vec![]);
    let first = add(&mut v, &args, home());
    let again = add(&mut v, &args, home());
    assert!(first.written && !again.written, "the replay finds the item");
    assert_eq!(first.item, again.item);
    assert_eq!(pack_rows(&mut v).len(), 1, "one item stored");

    let other = note(&mut v, "the tool list", home());
    let about_another = add(&mut v, &add_args(&other, b"e1", "a note was written", vec![]), home());
    assert!(about_another.written && about_another.item != first.item, "the same event about another row is another item");
    assert_eq!(pack_rows(&mut v).len(), 2);

    let ben = v.let_in("Ben", Some(elsewhere()));
    let theirs: ViewPage = outcome(v.call_as(&ben.key, verbs::ACTIVITY, &ActivityArgs::default(), elsewhere())).expect("Ben reads where he is a member");
    assert!(theirs.groups.is_empty(), "a reader outside the item's place does not get it");
    let at_home = outcome::<ViewPage>(v.call_as(&ben.key, verbs::ACTIVITY, &ActivityArgs::default(), home()));
    assert_eq!(at_home, Err("grant.missing_power".to_string()), "nor at the item's place, which he does not reach");
}

/// An item is THIS item by its place too: the same event of the same producer about the same row, added at the
/// row's own place and at the wider place that holds it, is two items; each replay finds its own; a reader at the
/// narrower place gets the one that was added there.
#[test]
fn the_same_event_added_at_another_place_is_another_item_and_each_replay_finds_its_own() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", nook());
    let args = add_args(&about, b"e1", "a note was written", vec![]);
    let (inside, wider) = (add(&mut v, &args, nook()), add(&mut v, &args, home()));
    assert!(inside.written && wider.written && inside.item != wider.item, "two places, two items");
    let (again_inside, again_wider) = (add(&mut v, &args, nook()), add(&mut v, &args, home()));
    assert_eq!((again_inside.written, again_inside.item, again_wider.written, again_wider.item), (false, inside.item.clone(), false, wider.item.clone()), "each replay finds its own item");
    assert_eq!(pack_rows(&mut v).len(), 2, "two items stored, none twice");

    assert_eq!(keys_of(&activity(&mut v, nook())), vec![inside.item.clone()], "at the narrower place: the item added there");
    let mut at_home = keys_of(&activity(&mut v, home()));
    at_home.sort();
    let mut both = vec![inside.item, wider.item];
    both.sort();
    assert_eq!(at_home, both, "at the world that holds it: both");
}

/// The page (old `inbox_list`): its bound counts rows, it ends at a thread's boundary, the cursor reads on to every
/// item once though each window holds one row, a "later" names until when, and a page of no rows is refused.
#[test]
fn a_page_counts_rows_ends_at_a_threads_boundary_and_the_cursor_reads_on_to_every_item_once() {
    let mut v = vault();
    let window = v.set(None, pack_vault_views::keys::SCAN_WINDOW, core_pack_api::decls::setting::Value::Int(1));
    settle(&mut v, window, setting_row(pack_vault_views::keys::SCAN_WINDOW));
    let notes: Vec<RowKey> = ["the seed order", "the tool list", "the water plan"].iter().map(|text| note(&mut v, text, home())).collect();
    let mut all = Vec::new();
    for (n, about) in [&notes[0], &notes[0], &notes[1], &notes[2]].into_iter().enumerate() {
        all.push(add(&mut v, &add_args(about, &[n as u8], "line", vec![]), home()).item);
    }
    let (mut read, mut after, mut pages) = (Vec::new(), None, 0);
    loop {
        let page: ViewPage = v.owner(verbs::ACTIVITY, &ActivityArgs { page: Some(1), after }, home());
        assert_eq!(page.groups.len(), 1, "a page of one row holds the thread it began, whole");
        read.extend(keys_of(&page));
        pages += 1;
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    assert_eq!(pages, 3, "three threads, a page each");
    read.sort();
    all.sort();
    assert_eq!(read, all, "every item once");
    let whole: ViewPage = v.owner(verbs::ACTIVITY, &ActivityArgs { page: Some(4), after: None }, home());
    assert_eq!((keys_of(&whole).len(), whole.next), (4, None), "four rows fit a page of four, and nothing lies past it");

    let zero = outcome::<ViewPage>(v.owner_answer(verbs::ACTIVITY, &ActivityArgs { page: Some(0), after: None }, home()));
    assert_eq!(zero, Err(words::PAGE_ZERO.to_string()));
    let owner = v.owner_person().into();
    let endless = outcome::<Marked>(v.owner_answer(verbs::MARK, &MarkArgs { reader: owner, item: all[0].clone(), mark: Mark::Later, until: None }, home()));
    assert_eq!(endless, Err(words::LATER_NEEDS_UNTIL.to_string()));
}

/// Sentence 4: after a close, a reopen and a tick the marks stand; an item marked "later" until a time that has
/// passed is shown again though no job ran; no item exists twice.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_marks_stand_a_later_that_passed_shows_again_and_no_item_exists_twice() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let a = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home());
    let other = note(&mut v, "the tool list", home());
    let b = add(&mut v, &add_args(&other, b"e2", "second", vec![]), home());
    let owner = v.owner_person().into();
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: a.item.clone(), mark: Mark::Seen, until: None }, home());
    let until = core_pack_api::rows::scope::Moment(v.now() + 60_000);
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: b.item.clone(), mark: Mark::Later, until: Some(until) }, home());
    assert_eq!(keys_of(&activity(&mut v, home())), vec![a.item.clone()], "later hides b");

    v.close();
    v.reopen();
    v.tick_after(1_000);
    let page = activity(&mut v, home());
    assert_eq!(keys_of(&page), vec![a.item.clone()], "the marks stand after a reopen");
    assert_eq!(page.groups[0].items[0].mark, Some(Mark::Seen));

    v.tick_after(120_000);
    let page = activity(&mut v, home());
    let keys = keys_of(&page);
    assert!(keys.contains(&b.item) && keys.contains(&a.item), "the later that passed shows b again: {keys:?}");
    assert_eq!(keys.len(), 2, "no item twice");
    assert_eq!(add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).written, false, "the replay after a reopen writes nothing");
    let stored = pack_rows(&mut v);
    assert_eq!(stored.iter().filter(|(k, _)| k.table == kinds::ACTIVITY_ITEM).count(), 2, "no item is stored twice: {stored:?}");
}

/// Sentence 5: the rows `views.agent_inbox` answers for an agent are the owner's rows cut to that agent, in the
/// same order; the read state is the AGENT's marks (the agent sets two, the Owner none).
#[test]
fn the_rows_agent_inbox_answers_for_an_agent_are_the_owners_rows_cut_to_that_agent_in_the_same_order() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let scout = v.let_in_agent("Scout", Some(home()));
    let agent: Id = scout.person.into();
    let mut made = Vec::new();
    for (n, concerns) in [vec![], vec![owner, agent], vec![owner], vec![agent, owner], vec![]].into_iter().enumerate() {
        let about = note(&mut v, &format!("note {n}"), home());
        made.push((add(&mut v, &add_args(&about, &[n as u8], "line", concerns.clone()), home()).item, concerns));
        v.tick_after(1_000);
    }
    let owners = keys_of(&activity(&mut v, home()));
    assert_eq!(owners.len(), 5);
    let cut: Vec<RowKey> = owners.iter().filter(|k| made.iter().any(|(m, c)| m == *k && (c.is_empty() || c.contains(&agent)))).cloned().collect();
    assert_eq!(cut.len(), 4);
    let slice: ViewPage = v.owner(verbs::AGENT_INBOX, &AgentInboxArgs { agent, page: None, after: None }, home());
    assert_eq!(keys_of(&slice), cut, "the owner's rows cut to the agent, in the same order");

    // The agent marks one of its rows done and one seen; the Owner sets no mark.
    for (item, mark) in [(cut[0].clone(), Mark::Done), (cut[1].clone(), Mark::Seen)] {
        let marked = v.call_as(&scout.key, verbs::MARK, &MarkArgs { reader: agent, item: item.clone(), mark, until: None }, home());
        settle(&mut v, marked, mark_row(agent, &item));
    }
    let slice: ViewPage = v.owner(verbs::AGENT_INBOX, &AgentInboxArgs { agent, page: None, after: None }, home());
    assert_eq!(keys_of(&slice), cut[1..].to_vec(), "the agent's done hides the row in the agent's slice, the order kept");
    let marks: Vec<Option<Mark>> = slice.groups.iter().flat_map(|g| g.items.iter().map(|i| i.mark)).collect();
    assert_eq!(marks, vec![Some(Mark::Seen), None, None], "the read state is the agent's marks");
    let own = activity(&mut v, home());
    assert_eq!(keys_of(&own), owners, "the Owner's own view keeps every row");
    assert!(own.groups.iter().all(|g| g.items.iter().all(|i| i.mark.is_none())), "and shows no mark: the Owner set none");
}

/// Sentence 6: erasing the row an item is about removes the item and the marks on it; erasing a reader removes that
/// reader's marks and no other reader's; a second reader gets `views.not_your_mark` for another reader's mark.
#[test]
fn erasing_the_row_an_item_is_about_removes_the_item_erasing_a_reader_removes_that_readers_marks_and_a_second_reader_gets_not_your_mark() {
    let mut v = vault();
    let about = note(&mut v, "the distinctive tomato order", home());
    let line = "zq-distinctive-line-of-the-item";
    let item = add(&mut v, &add_args(&about, b"e1", line, vec![]), home()).item;
    let owner: Id = v.owner_person().into();
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: item.clone(), mark: Mark::Seen, until: None }, home());

    // `reader` is cut to the act's own person: a member who names the Owner, or another member, is refused; the
    // same member marking as himself is not (so the refusal is not one he meets for every mark).
    let ben = v.let_in("Ben", Some(home()));
    let cleo = v.let_in("Cleo", Some(home()));
    let ben_id: Id = ben.person.into();
    let refused = outcome::<Marked>(v.call_as(&ben.key, verbs::MARK, &MarkArgs { reader: owner, item: item.clone(), mark: Mark::Done, until: None }, home()));
    assert_eq!(refused, Err(words::NOT_YOUR_MARK.to_string()));
    let refused = outcome::<Marked>(v.call_as(&cleo.key, verbs::MARK, &MarkArgs { reader: ben_id, item: item.clone(), mark: Mark::Done, until: None }, home()));
    assert_eq!(refused, Err(words::NOT_YOUR_MARK.to_string()), "a member who names another member is refused");
    let own = outcome::<Marked>(v.call_as(&ben.key, verbs::MARK, &MarkArgs { reader: ben_id, item: item.clone(), mark: Mark::Seen, until: None }, home()));
    assert!(own.is_ok(), "Ben marks as himself: {own:?}");
    let owners: ViewPage = v.owner(verbs::ACTIVITY, &ActivityArgs::default(), home());
    assert_eq!(owners.groups[0].items[0].mark, Some(Mark::Seen), "the Owner's own mark, untouched by the refused calls");

    // Erasing a reader removes that reader's marks: Ben's mark goes with Ben, the Owner's stands.
    // The marks are counted by their KEYS, whatever their bodies hold: a key left with an emptied body is a mark left.
    let marks_of = |v: &mut Vault, who: Id| {
        let kept = v.stored_rows().iter().filter(|(k, _)| k.table == kinds::MARK && k.key.starts_with(&who.to_stored())).count();
        v.reopen();
        kept
    };
    assert_eq!((marks_of(&mut v, ben_id), marks_of(&mut v, owner)), (1, 1), "each reader's mark is stored before the erase");
    assert!(v.tables_holding(&ben_id.to_stored()).iter().any(|table| table.starts_with("views.")), "the pack's rows hold the reader's id before the erase");
    v.reopen();
    v.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, ben_id), core_vault::log::log_place());
    assert_eq!((marks_of(&mut v, ben_id), marks_of(&mut v, owner)), (0, 1), "the erased reader's mark is gone, the Owner's stands");
    // Every stored row is scanned for the reader's id, key and body: no row of this pack's holds it.
    let holding: Vec<String> = v.tables_holding(&ben_id.to_stored()).into_iter().filter(|table| table.starts_with("views.")).collect();
    assert!(holding.is_empty(), "no row of the pack's holds the erased reader's id: {holding:?}");
    v.reopen();

    assert!(!v.tables_holding(line.as_bytes()).is_empty(), "the line sits in a stored row before the erase");
    v.reopen();
    v.erase(&about, home());
    assert!(activity(&mut v, home()).groups.is_empty(), "the item is gone from the view");
    let left = pack_rows(&mut v);
    assert!(left.is_empty(), "no item and no mark is left: {left:?}");
    let holding = v.tables_holding(line.as_bytes());
    assert!(holding.is_empty(), "no stored row holds the item's line: {holding:?}");
}

/// A person or an agent named in the input of `views.agent_inbox` is a wish of the caller, not a right. A member
/// reads their own inbox and is refused `views.not_your_mark` whoever else they name (the Owner, another member, an
/// agent), though the power is in their role; an agent the Owner gave the power reads its own inbox and is refused
/// the same for every other id; the Owner reads an agent's slice with the agent's marks (landing 31's Owner check:
/// the open half of the second reading, a human holder who names a human, is closed).
#[test]
fn a_caller_who_names_another_reader_in_agent_inbox_reads_no_mark_and_no_items_state_of_them() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let scout = v.let_in_agent("Scout", Some(home()));
    let scout_id: Id = scout.person.into();
    let about = note(&mut v, "the seed order", home());
    let seen = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).item;
    let other = note(&mut v, "the tool list", home());
    let hidden = add(&mut v, &add_args(&other, b"e2", "second", vec![]), home()).item;
    v.tick_after(1_000);
    // The agent Scout, the member Cleo and the Owner each mark one item seen and the other done. (An agent's mark
    // is held for a person's confirm and its ask reaches the Owner at once only while it is the one agent in the
    // vault: Scout's are set before a second agent is let in. Need VIEWS-N7 in CORE-CHANGE-REQUESTS.md.)
    let marks = |who: Id| [(seen.clone(), Mark::Seen), (hidden.clone(), Mark::Done)].map(|(item, mark)| MarkArgs { reader: who, item, mark, until: None });
    for args in marks(scout_id) {
        let marked = v.call_as(&scout.key, verbs::MARK, &args, home());
        settle(&mut v, marked, mark_row(scout_id, &args.item));
    }
    let rover = v.let_in_agent("Rover", Some(home()));
    let rover_id: Id = rover.person.into();
    let ben = v.let_in("Ben", Some(home()));
    let cleo = v.let_in("Cleo", Some(home()));
    let cleo_id: Id = cleo.person.into();
    for args in marks(cleo_id) {
        let _: Marked = outcome(v.call_as(&cleo.key, verbs::MARK, &args, home())).expect("a member marks as herself");
    }
    for args in marks(owner) {
        let _: Marked = v.owner(verbs::MARK, &args, home());
    }
    let inbox = |agent: Id| AgentInboxArgs { agent, page: None, after: None };
    let mut both = vec![seen.clone(), hidden.clone()];
    both.sort();
    let sorted = |page: ViewPage| {
        let mut keys = keys_of(&page);
        keys.sort();
        keys
    };

    // A member holds the power by her role: her own inbox, and the one word whoever else she names.
    for named in [owner, cleo_id, scout_id] {
        let read = outcome::<ViewPage>(v.call_as(&ben.key, verbs::AGENT_INBOX, &inbox(named), home()));
        assert_eq!(read, Err(pack_vault_views::words::NOT_YOUR_MARK.as_str().to_string()), "a member reads no other reader's inbox and no other reader's marks");
    }
    let bens = outcome::<ViewPage>(v.call_as(&ben.key, verbs::AGENT_INBOX, &inbox(ben.person.into()), home())).expect("a member reads her own inbox");
    assert_eq!(sorted(bens), both, "his own inbox: both items, unmarked");

    // An agent the Owner gave the power: its own inbox, and the same word for the Owner's id, a member's and
    // another agent's (each of whom keeps a seen and a done that a page would tell).
    v.give(Holder::person(rover.person), None, &[verbs::AGENT_INBOX], Reach::At(home()));
    for named in [owner, cleo_id, scout_id] {
        let read = outcome::<ViewPage>(v.call_as(&rover.key, verbs::AGENT_INBOX, &inbox(named), home()));
        assert_eq!(read, Err(pack_vault_views::words::NOT_YOUR_MARK.as_str().to_string()), "no mark and no item's state of the reader named");
    }
    let own: ViewPage = outcome(v.call_as(&rover.key, verbs::AGENT_INBOX, &inbox(rover_id), home())).expect("the agent reads its own inbox");
    assert!(own.groups.iter().all(|g| g.items.iter().all(|i| i.mark.is_none())), "with its own marks: it set none");
    assert_eq!(sorted(own), both, "its own inbox: both items");

    // The Owner reads an agent's slice, with the agent's marks.
    let slice: ViewPage = v.owner(verbs::AGENT_INBOX, &inbox(scout_id), home());
    assert_eq!(keys_of(&slice), vec![seen], "the agent's done hides the other item");
    assert_eq!(slice.groups[0].items[0].mark, Some(Mark::Seen));
}

/// The whole circle on ONE item: done hides it; a newer event on its thread shows it again with no mark; done
/// again WRITES (the reader was shown no mark) and hides it again; a done in force writes nothing; and the same
/// once more after a close and a reopen.
#[test]
fn a_done_that_gave_way_to_a_newer_event_is_set_again_and_hides_the_item_again_after_a_close_and_a_reopen_too() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).item;
    let owner: Id = v.owner_person().into();
    let set = |v: &mut Vault, mark: Mark| -> (Mark, Option<core_pack_api::base::register::Name>) {
        let args = MarkArgs { reader: owner, item: item.clone(), mark, until: None };
        let (output, receipt) = done(v.owner_answer(verbs::MARK, &args, home()), &verbs::MARK);
        (decode::<Marked>(&output).before, receipt.word)
    };
    let set_done = |v: &mut Vault| set(v, Mark::Done);
    let shown = |v: &mut Vault| activity(v, home()).groups.iter().flat_map(|g| g.items.clone()).find(|i| i.key == item).map(|i| i.mark);

    assert_eq!(set_done(&mut v), (Mark::Unmarked, Some(words::MARKED)));
    assert_eq!(shown(&mut v), None, "done hides the item");
    for (round, event) in [b"e2", b"e3"].into_iter().enumerate() {
        v.tick_after(1_000);
        add(&mut v, &add_args(&about, event, "the note was written again", vec![]), home());
        assert_eq!(shown(&mut v), Some(None), "a newer event on its thread shows it again, with no mark");
        v.tick_after(1_000);
        assert_eq!(set_done(&mut v), (Mark::Unmarked, Some(words::MARKED)), "the reader was shown no mark: done again writes");
        assert_eq!(shown(&mut v), None, "and hides the item again");
        assert_eq!(set_done(&mut v), (Mark::Done, None), "a done in force writes nothing");
        if round == 0 {
            v.close();
            v.reopen();
            v.tick_after(1_000);
            assert_eq!(shown(&mut v), None, "hidden still after a close, a reopen and a tick");
        }
    }
    // A done that gave way is kept but is no mark: taking it back removes the kept row, once.
    v.tick_after(1_000);
    add(&mut v, &add_args(&about, b"e4", "the note was written again", vec![]), home());
    assert_eq!(shown(&mut v), Some(None));
    assert_eq!(set(&mut v, Mark::Unmarked), (Mark::Unmarked, Some(words::MARKED)), "the kept row that gave way is taken away");
    assert_eq!(set(&mut v, Mark::Unmarked), (Mark::Unmarked, None), "and nothing is left to take back");
    assert_eq!(pack_rows(&mut v).iter().filter(|(k, _)| k.table == kinds::MARK).count(), 0, "no mark is stored");
}

/// An event addressed to another person is not this reader's: it lifts no done of theirs and is not on their page;
/// the person it names gets it; a later event for everyone lifts the done.
#[test]
fn a_newer_event_addressed_to_another_person_lifts_no_done_of_this_reader() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let ben = v.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).item;
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: item.clone(), mark: Mark::Done, until: None }, home());
    v.tick_after(1_000);
    let for_ben = add(&mut v, &add_args(&about, b"e2", "for Ben alone", vec![ben_id]), home()).item;
    assert!(activity(&mut v, home()).groups.is_empty(), "an event addressed to another person lifts no done of this reader's and is not on their page");
    let bens: ViewPage = outcome(v.call_as(&ben.key, verbs::ACTIVITY, &ActivityArgs::default(), home())).expect("Ben reads where he is a member");
    assert!(keys_of(&bens).contains(&for_ben), "the person it names gets it");

    v.tick_after(1_000);
    let for_all = add(&mut v, &add_args(&about, b"e3", "for everyone", vec![]), home()).item;
    let mut page = keys_of(&activity(&mut v, home()));
    page.sort();
    let mut both = vec![item, for_all];
    both.sort();
    assert_eq!(page, both, "an event this reader is given lifts the done; the other person's item stays off the page");
}

/// One rule for the read and the write in an agent's slice: the agent's done is held against the events delivered
/// to the AGENT, in the agent's own read and in the Owner's read of that slice. An event for the Owner alone lifts
/// it in neither; an event that concerns the agent alone shows the item again in both (the Owner is shown the read
/// state the agent has), and that event's own item is the agent's, not on the Owner's page of the slice.
#[test]
fn after_an_agents_done_an_event_that_concerns_the_agent_alone_shows_the_item_again_to_the_agent_and_in_the_owners_read_of_its_slice() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let scout = v.let_in_agent("Scout", Some(home()));
    let agent: Id = scout.person.into();
    v.give(Holder::person(scout.person), None, &[verbs::AGENT_INBOX], Reach::At(home()));
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).item;
    v.tick_after(1_000);
    let marked = v.call_as(&scout.key, verbs::MARK, &MarkArgs { reader: agent, item: item.clone(), mark: Mark::Done, until: None }, home());
    settle(&mut v, marked, mark_row(agent, &item));
    let inbox = AgentInboxArgs { agent, page: None, after: None };
    let agents = |v: &mut Vault| -> Vec<RowKey> {
        let mut keys = keys_of(&outcome::<ViewPage>(v.call_as(&scout.key, verbs::AGENT_INBOX, &inbox, home())).expect("the agent reads its own inbox"));
        keys.sort();
        keys
    };
    let owners = |v: &mut Vault| -> Vec<RowKey> { keys_of(&v.owner::<_, ViewPage>(verbs::AGENT_INBOX, &inbox, home())) };
    assert_eq!((agents(&mut v), owners(&mut v)), (vec![], vec![]), "the agent's done hides the item in both reads");

    v.tick_after(1_000);
    add(&mut v, &add_args(&about, b"e2", "for the Owner alone", vec![owner]), home());
    assert_eq!((agents(&mut v), owners(&mut v)), (vec![], vec![]), "an event the agent is not delivered lifts its done in neither read");

    v.tick_after(1_000);
    let for_agent = add(&mut v, &add_args(&about, b"e3", "for the agent alone", vec![agent]), home()).item;
    let mut both = vec![item.clone(), for_agent];
    both.sort();
    assert_eq!(agents(&mut v), both, "the agent is shown the item again, and the event that concerns it");
    assert_eq!(owners(&mut v), vec![item], "the Owner's read of the slice shows the item again too: the read state is the agent's");
}

/// The old door's order (old `inbox/list.rs`, `inbox_mark`): a "seen" over a "done" or a "later" that hides the item
/// writes nothing and answers the mark that stands, so a "seen" a client sends as it draws never takes a done back.
#[test]
fn a_seen_sent_after_a_done_writes_nothing_and_the_item_stays_hidden() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "first", vec![]), home()).item;
    let mark = |mark| MarkArgs { reader: owner, item: item.clone(), mark, until: None };
    let _: Marked = v.owner(verbs::MARK, &mark(Mark::Done), home());
    let stored = pack_rows(&mut v);
    let seen: Marked = v.owner(verbs::MARK, &mark(Mark::Seen), home());
    assert_eq!((seen.mark, seen.before), (Mark::Done, Mark::Done), "the answer names the done that stands");
    assert_eq!(pack_rows(&mut v), stored, "no row was written or changed");
    assert!(activity(&mut v, home()).groups.is_empty(), "the item stays hidden");
}

/// A cursor is a position among the items: an `after` that names a row of another table is refused with the
/// pack's word, on a page and in the board's section, never read from the start.
#[test]
fn an_after_that_names_a_row_of_another_table_is_refused_on_a_page_and_in_the_section() {
    use pack_vault_views::forms::{ActivityArgs, Part, SectionLayoutState, SectionRequest};
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    add(&mut v, &add_args(&about, b"e1", "first", vec![]), home());
    let word = Err(pack_vault_views::words::INPUT_UNREADABLE.as_str().to_string());
    let page = v.owner_answer(verbs::ACTIVITY, &ActivityArgs { after: Some(about.clone()), ..ActivityArgs::default() }, home());
    assert_eq!(outcome::<ViewPage>(page), word, "a page");
    let request = SectionRequest { part: Part::State, message: None, budget_tokens: 1_000, rows_max: 16, after: Some(about), layout: SectionLayoutState::default() };
    let section = v.owner_answer(crate::board_caller::ASK, &request, home());
    assert!(matches!(&section, core_gate::CallAnswer::Refused { .. }), "the section: {section:?}");
}
