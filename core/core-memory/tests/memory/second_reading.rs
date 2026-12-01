//! The doors the second reading of the body's moves found open, each proved shut: an erase after a delete, a
//! body's view that hides a plain row's side rows, a delete judged by its statement, a row shown to no reader,
//! the boundary of a key's parts, and a document rewritten past an edit its reader is not shown.

use super::body_moves::{Vault, human, whole};
use super::erased_with::{VOICEPRINT, declared, register, vault};
use core_memory::*;
use core_rows::store::{Batch, Draft, RowKey, View};

fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), whole(), &"bytes of the pack's own".to_string())
}
fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}

/// The door: a person is deleted, a row of a declared kind is written under the person's key afterwards, and
/// the person is then erased (here, and by a mark that arrives). The row's kind is no longer read from the
/// row, which is gone: the late row goes with the erase on both machines.
#[test]
fn an_erase_after_a_delete_takes_the_declared_rows_written_under_the_deleted_rows_key() {
    let kinds = register(declared());
    let late_under = |person: &RowKey| RowKey::new(VOICEPRINT, [person.key.as_slice(), b"/late"].concat());
    let deleted_then_written = || {
        let (mut v, r, _, _) = vault();
        let batch = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
        v.apply(&human(20), batch);
        assert!(v.view().get(&r.person).is_none() && v.view().get(&r.voiceprint).is_none(), "the delete took the person and its voiceprint");
        put(&mut v, 21, &late_under(&r.person));
        (v, r)
    };

    let (mut sender, r) = deleted_then_written();
    let late = late_under(&r.person);
    let (statement, taken) = erase_taken_with(&sender.view(), &kinds, &human(30), &r.person).expect("the erase of a deleted row");
    assert!(statement.reach.iter().any(|x| x.key == late && x.why == Reach::PartOf(r.person.clone())), "the late row is in the statement");
    assert!(statement.keys().contains(&r.voiceprint), "and what the delete took, by its mark");
    assert!(!statement.keys().contains(&r.other_voiceprint), "nothing of another person");
    sender.apply(&human(30), taken);
    assert!(sender.view().get(&late).is_none(), "the late row did not outlive the erase");

    // The other machine: the person was deleted there too, a late row written there, and the erase's mark arrives.
    let (mut here, _) = deleted_then_written();
    let mark = (mark_key_of(&r.person), sender.view().get(&mark_key_of(&r.person)).expect("the erase's mark"));
    let arrived = erase_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the erase arrives");
    here.apply(&human(40), arrived.batch);
    assert!(here.view().get(&late).is_none(), "nor the erase that arrived");
    assert!(here.view().get(&r.other_voiceprint).is_some(), "another person's row stays");
}
