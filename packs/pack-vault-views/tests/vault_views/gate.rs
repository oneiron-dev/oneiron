//! The sentences of the brief's gate (section 6), each a test named as the sentence or the half of it the core
//! lets this build prove.

use crate::*;
use pack_vault_views::forms::{AgentInboxArgs, Mark, MarkArgs, Marked};
use pack_vault_views::{kinds, verbs, words};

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
    settle(&mut v, window);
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
        let marked = v.call_as(&scout.key, verbs::MARK, &MarkArgs { reader: agent, item, mark, until: None }, home());
        settle(&mut v, marked);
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
    let marks_of = |v: &mut Vault, who: Id| pack_rows(v).iter().filter(|(k, _)| k.table == kinds::MARK && k.key.starts_with(&who.to_stored())).count();
    assert_eq!((marks_of(&mut v, ben_id), marks_of(&mut v, owner)), (1, 1), "each reader's mark is stored before the erase");
    v.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, ben_id), core_vault::log::log_place());
    assert_eq!((marks_of(&mut v, ben_id), marks_of(&mut v, owner)), (0, 1), "the erased reader's mark is gone, the Owner's stands");

    assert!(!v.tables_holding(line.as_bytes()).is_empty(), "the line sits in a stored row before the erase");
    v.reopen();
    v.erase(&about, home());
    assert!(activity(&mut v, home()).groups.is_empty(), "the item is gone from the view");
    let left = pack_rows(&mut v);
    assert!(left.is_empty(), "no item and no mark is left: {left:?}");
    let holding = v.tables_holding(line.as_bytes());
    assert!(holding.is_empty(), "no stored row holds the item's line: {holding:?}");
}
