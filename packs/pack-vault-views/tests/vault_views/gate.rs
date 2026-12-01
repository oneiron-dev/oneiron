//! The sentences of the brief's gate (section 6), each a test named as the sentence or the half of it the core
//! lets this build prove.

use crate::*;
use pack_vault_views::forms::{AgentInboxArgs, Mark, MarkArgs, Marked};
use pack_vault_views::{kinds, verbs, words};

/// Sentence 2, the half without Check-in's ask (G15): a read writes no row; "done" hides an item; a newer event on
/// the same row shows its group again.
#[test]
fn a_read_writes_no_row_and_done_hides_an_item_until_a_newer_event_on_its_row() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let first = add(&mut v, &add_args(&about, b"e1", "a note was written", vec![]), home());
    let rows_before = v.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::MARK || k.table == kinds::ACTIVITY_ITEM).count();
    v.reopen();
    assert_eq!(keys_of(&activity(&mut v, home())), vec![first.item.clone()]);
    let rows_after = v.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::MARK || k.table == kinds::ACTIVITY_ITEM).count();
    v.reopen();
    assert_eq!(rows_before, rows_after, "a read writes no row of the pack's");

    let owner = v.owner_person().into();
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item: first.item.clone(), mark: Mark::Done, until: None }, home());
    assert!(activity(&mut v, home()).groups.is_empty(), "done hides the item");

    v.tick_after(1_000);
    let newer = add(&mut v, &add_args(&about, b"e2", "the note was written again", vec![]), home());
    let page = activity(&mut v, home());
    assert_eq!(keys_of(&page), vec![newer.item], "a newer event on the row shows its group again, the done item stays hidden");
}

/// Sentence 3, the half without the end of a run (G2): one call gives one item; the same event added twice gives
/// one; a reader outside the item's place does not get it.
#[test]
fn one_call_gives_one_item_the_same_event_twice_gives_one_and_a_reader_outside_its_place_does_not_get_it() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let args = add_args(&about, b"e1", "a note was written", vec![]);
    let first = add(&mut v, &args, home());
    let again = add(&mut v, &args, home());
    assert!(first.written && !again.written, "the replay finds the item");
    assert_eq!(first.item, again.item);
    assert_eq!(v.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::ACTIVITY_ITEM).count(), 1, "one item stored");
    v.reopen();

    let ben = v.let_in("Ben", Some(elsewhere()));
    let theirs: ViewPage = outcome(v.call_as(&ben.key, verbs::ACTIVITY, &ActivityArgs::default(), elsewhere())).expect("Ben reads where he is a member");
    assert!(theirs.groups.is_empty(), "a reader outside the item's place does not get it");
    let at_home = outcome::<ViewPage>(v.call_as(&ben.key, verbs::ACTIVITY, &ActivityArgs::default(), home()));
    assert!(at_home.is_err(), "nor at the item's place, which he does not reach: {at_home:?}");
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
}

/// Sentence 5: the rows `views.agent_inbox` answers for an agent are the owner's rows cut to that agent, in the
/// same order.
#[test]
fn the_rows_agent_inbox_answers_for_an_agent_are_the_owners_rows_cut_to_that_agent_in_the_same_order() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let agent: Id = v.let_in("Agent", Some(home())).person.into();
    let mut made = Vec::new();
    for (n, concerns) in [vec![], vec![owner, agent], vec![owner], vec![agent, owner], vec![]].into_iter().enumerate() {
        let about = note(&mut v, &format!("note {n}"), home());
        made.push((add(&mut v, &add_args(&about, &[n as u8], "line", concerns.clone()), home()).item, concerns));
        v.tick_after(1_000);
    }
    let owners = keys_of(&activity(&mut v, home()));
    assert_eq!(owners.len(), 5);
    let slice: ViewPage = v.owner(verbs::AGENT_INBOX, &AgentInboxArgs { agent, page: None, after: None }, home());
    let cut: Vec<RowKey> = owners.iter().filter(|k| made.iter().any(|(m, c)| m == *k && (c.is_empty() || c.contains(&agent)))).cloned().collect();
    assert_eq!(cut.len(), 4);
    assert_eq!(keys_of(&slice), cut, "the owner's rows cut to the agent, in the same order");
}

/// Sentence 6, without the erase of a reader (VIEWS-N1): erasing the row an item is about removes the item and
/// the marks on it; a second reader gets `views.not_your_mark` for another reader's mark.
#[test]
fn erasing_the_row_an_item_is_about_removes_the_item_and_a_second_reader_gets_not_your_mark_for_another_readers_mark() {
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

    assert!(!v.tables_holding(line.as_bytes()).is_empty(), "the line sits in a stored row before the erase");
    v.reopen();
    assert!(v.stored_rows().iter().any(|(k, _)| k.table == kinds::MARK), "the mark is stored before the erase");
    v.reopen();
    v.erase(&about, home());
    assert!(activity(&mut v, home()).groups.is_empty(), "the item is gone from the view");
    let left: Vec<_> = v.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::ACTIVITY_ITEM || k.table == kinds::MARK).map(|(k, _)| k).collect();
    assert!(left.is_empty(), "no item and no mark is left: {left:?}");
    let holding = v.tables_holding(line.as_bytes());
    assert!(holding.is_empty(), "no stored row holds the item's line: {holding:?}");
}
