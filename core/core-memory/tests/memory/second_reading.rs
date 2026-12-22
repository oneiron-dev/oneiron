//! The doors the second reading of the body's moves found open, each proved shut: an erase after a delete, a
//! body's view that hides a plain row's side rows, a delete judged by its statement, a row shown to no reader,
//! the boundary of a key's parts, and a document rewritten past an edit its reader is not shown.

use super::body_moves::{Vault, human, whole, word};
use super::erased_with::{BADGE, VOICEPRINT, declared, register, vault};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, KEY_PART, RowKey, View, key_in_parts};
use std::collections::BTreeSet;

fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), whole(), &"bytes of the pack's own".to_string())
}
fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}

/// The other side of that door (ME-10): a DELETE already applied changes nothing when its mark arrives again.
/// What every kind of the table declares is read for a gone row only by an erase; a repeat of a delete's mark
/// takes no row written under the deleted row's key since, so a second hearing changes nothing.
#[test]
fn a_delete_that_arrives_again_takes_no_row_written_under_the_deleted_rows_key_since() {
    let kinds = register(declared());
    let (mut sender, r, _, _) = vault();
    let (_, batch) = delete_with(&sender.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    sender.apply(&human(20), batch);
    let mark = (mark_key_of(&r.person), sender.view().get(&mark_key_of(&r.person)).expect("the delete's mark"));

    let (mut here, _, _, _) = vault();
    let arrived = delete_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the delete arrives");
    here.apply(&human(30), arrived.batch);
    assert!(here.view().get(&r.person).is_none() && here.view().get(&r.voiceprint).is_none(), "the first hearing takes the person and its voiceprint");
    let late = RowKey::new(VOICEPRINT, [r.person.key.as_slice(), b"/late"].concat());
    put(&mut here, 31, &late);

    let again = delete_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the delete arrives again");
    assert!(!again.reach.iter().any(|x| x.key == late), "the second hearing reaches no row written since");
    here.apply(&human(32), again.batch);
    assert!(here.view().get(&late).is_some(), "and takes none");
}

/// The door: the reach by key had no boundary, so under a row keyed `<id>/1` it also took the declared rows
/// keyed `<id>/10...`, which hang on a sibling, and deleted or erased them for good. A row hangs on another only
/// where a new part begins after that row's whole key, and a body's move refuses a key that is not in parts.
#[test]
fn a_row_hangs_on_another_by_its_key_only_where_a_new_part_begins() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let under = |table: Name, of: &RowKey, more: &[u8]| RowKey::new(table, [of.key.as_slice(), more].concat());
    let (one, ten) = (under(VOICEPRINT, &r.person, b"/1"), under(VOICEPRINT, &r.person, b"/10"));
    let (badge_of_one, badge_of_ten, badge_at_one) = (under(BADGE, &one, b"/badge"), under(BADGE, &ten, b"/badge"), under(BADGE, &one, b""));
    for key in [&one, &ten, &badge_of_one, &badge_of_ten, &badge_at_one] {
        put(&mut v, 12, key);
    }
    let (statement, batch) = delete_with(&v.view(), &kinds, &human(20), &one, DeleteCause::Asked).expect("the delete");
    let taken: BTreeSet<RowKey> = statement.keys().into_iter().collect();
    assert_eq!(taken, BTreeSet::from([one.clone(), badge_of_one.clone(), badge_at_one.clone()]), "the row, the badge at its key and the badge one part below");
    v.apply(&human(20), batch);
    assert!(v.view().get(&ten).is_some() && v.view().get(&badge_of_ten).is_some(), "the sibling and what hangs on it stay");

    // The person's key is a whole stored id: every row keyed by it and then a part hangs on it.
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!([&ten, &badge_of_ten, &r.voiceprint].into_iter().all(|key| statement.keys().contains(key)));
    assert!(!statement.keys().contains(&r.other_voiceprint));

    // A body's move refuses a key that starts with a stored id and then begins no part.
    assert!(core_base::fingerprint::Id::from_stored(&[KEY_PART; 33]).is_none(), "the byte of a part begins no stored id");
    let voiceprint_kind = declared().into_iter().find(|k| k.name == VOICEPRINT).expect("the kind");
    let body_puts = |key: RowKey| put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &voiceprint_kind, &human(40), plain(&key), &[]);
    assert_eq!(word(body_puts(under(VOICEPRINT, &r.other_person, b"1"))), w::WRONG_SHAPE);
    assert_eq!(word(body_puts(under(VOICEPRINT, &r.other_person, &[r.person.key.as_slice(), b"1"].concat()))), w::WRONG_SHAPE);
    for kept in [under(VOICEPRINT, &r.other_person, b""), under(VOICEPRINT, &r.other_person, b"/1"), under(VOICEPRINT, &r.other_person, &[r.person.key.as_slice(), b"/1/2"].concat())] {
        assert!(key_in_parts(&kept.key) && body_puts(kept).is_ok());
    }
    assert!(body_puts(RowKey::new(VOICEPRINT, &b"a key that starts with no stored id"[..])).is_ok(), "it hangs on no row, and is free");
}
