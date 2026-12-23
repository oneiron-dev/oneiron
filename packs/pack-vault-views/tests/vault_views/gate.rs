//! The sentences of the brief's gate (section 6), each a test named as the sentence or the half of it the core
//! lets this build prove.

use crate::*;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use pack_vault_views::forms::{AgentInboxArgs, Mark, MarkArgs, Marked};
use pack_vault_views::{kinds, verbs};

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

    // Turn off the shipped `views.power.agent_inbox` default on `member` so `ben` holds only
    // ordinary `views.agent_inbox` (his own inbox alone; naming another reader holds for the act
    // power and discloses no mark or item state when denied).
    v.set_role_power(
        &verbs::AGENT_INBOX,
        core_pack_api::decls::grant::roles::MEMBER,
        Reach::Vault,
        false,
    );
    for named in [owner, cleo_id, scout_id] {
        let answer = v.call_as(&ben.key, verbs::AGENT_INBOX, &inbox(named), home());
        v.deny_held_power(answer, &verbs::AGENT_INBOX);
        v.tick_after(86_400_001);
    }
    let bens = outcome::<ViewPage>(v.call_as(&ben.key, verbs::AGENT_INBOX, &inbox(ben.person.into()), home())).expect("a member reads her own inbox");
    assert_eq!(sorted(bens), both, "his own inbox: both items, unmarked");

    // An agent the Owner gave only ordinary `views.agent_inbox`: its own inbox, while naming the
    // Owner, a member, or another agent holds for `views.power.agent_inbox` and discloses nothing.
    v.give(Holder::person(rover.person), None, &[verbs::AGENT_INBOX], Reach::At(home()));
    for named in [owner, cleo_id, scout_id] {
        let answer = v.call_as(&rover.key, verbs::AGENT_INBOX, &inbox(named), home());
        v.deny_held_power(answer, &verbs::AGENT_INBOX);
        v.tick_after(86_400_001);
    }
    let own: ViewPage = outcome(v.call_as(&rover.key, verbs::AGENT_INBOX, &inbox(rover_id), home())).expect("the agent reads its own inbox");
    assert!(own.groups.iter().all(|g| g.items.iter().all(|i| i.mark.is_none())), "with its own marks: it set none");
    assert_eq!(sorted(own), both, "its own inbox: both items");

    // The Owner reads an agent's slice, with the agent's marks.
    let slice: ViewPage = v.owner(verbs::AGENT_INBOX, &inbox(scout_id), home());
    assert_eq!(keys_of(&slice), vec![seen], "the agent's done hides the other item");
    assert_eq!(slice.groups[0].items[0].mark, Some(Mark::Seen));
}
