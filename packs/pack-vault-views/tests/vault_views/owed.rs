//! The four every pack owes (the guide, part 6). "Close, reopen and tick with the same result once" is the gate's
//! sentence 4 (`gate.rs`).

use crate::*;
use pack_vault_views::forms::{Mark, MarkArgs, Marked};
use pack_vault_views::{PACK, kinds, verbs};
use proofs_host::done;

#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let added = add(&mut v, &add_args(&about, b"e1", "a note was written", vec![]), home());
    assert!(added.written);
    assert_eq!(keys_of(&activity(&mut v, home())), vec![added.item]);
}

/// A person at the place with no power of the pack is refused; a member of another place reads nothing of it; a
/// member of the place who is not among the people an item names does not get it, nor can mark it.
#[test]
fn a_second_reader_who_must_not_see_does_not_see_without_the_power_or_in_another_place_or_when_not_named() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "for the owner alone", vec![owner]), home()).item;

    let no_power = v.let_in("Cleo", None);
    assert_eq!(outcome::<ViewPage>(v.call_as(&no_power.key, verbs::ACTIVITY, &ActivityArgs::default(), home())), Err("grant.missing_power".to_string()), "no power: refused");

    let elsewhere_member = v.let_in("Dan", Some(elsewhere()));
    let page: ViewPage = outcome(v.call_as(&elsewhere_member.key, verbs::ACTIVITY, &ActivityArgs::default(), elsewhere())).expect("he reads where he is");
    assert!(page.groups.is_empty());

    let member = v.let_in("Ben", Some(home()));
    let page: ViewPage = outcome(v.call_as(&member.key, verbs::ACTIVITY, &ActivityArgs::default(), home())).expect("a member reads");
    assert!(page.groups.is_empty(), "an item that names the owner alone is not delivered to Ben");
    let ben: Id = member.person.into();
    let marked = outcome::<Marked>(v.call_as(&member.key, verbs::MARK, &MarkArgs { reader: ben, item, mark: Mark::Seen, until: None }, home()));
    assert_eq!(marked, Err(pack_vault_views::words::NO_SUCH_ITEM.to_string()), "nor can he mark it");
}

#[test]
fn an_erase_reaches_the_item_and_its_marks_with_the_body_switched_off() {
    let mut v = vault();
    let about = note(&mut v, "the seed order", home());
    let line = "zq-line-erased-with-the-pack-off";
    let item = add(&mut v, &add_args(&about, b"e1", line, vec![]), home()).item;
    let owner: Id = v.owner_person().into();
    let _: Marked = v.owner(verbs::MARK, &MarkArgs { reader: owner, item, mark: Mark::Seen, until: None }, home());
    assert!(!v.tables_holding(line.as_bytes()).is_empty(), "the line is stored before the erase");
    v.reopen();

    done(v.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    v.erase(&about, home());
    let left: Vec<_> = v.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::ACTIVITY_ITEM || k.table == kinds::MARK).map(|(k, _)| k).collect();
    assert!(left.is_empty(), "no item and no mark is left: {left:?}");
    assert!(v.tables_holding(line.as_bytes()).is_empty(), "no stored row holds the line: {:?}", v.tables_holding(line.as_bytes()));
}
