//! GR24, GR22: after a refold the store holds exactly the fold's Grant rows. A give that was
//! projected and that a newly arrived take-back now reaches leaves no standing row behind: the
//! refold holds it ended (lead's word b11-3-2), and a row the refolded part does not hold at all
//! is among the deletes.

use super::*;
use crate::role_table::powers;
use core_rows::store::{RowKey, Want};

#[test]
fn gr24_a_refold_that_drops_a_projected_give_names_its_standing_row_among_the_deletes() {
    let (store, mut write) = Store::open_in_memory();
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let start = v.part.clone();
    let bobs = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![v.root]);
    let g = Give::new(carol, None, set(&[powers::INVITE]), Reach::Vault, GrantKind::Ordinary);
    let give = v.sign("bob", act_kinds::GIVE, payload(&g), vec![bobs.id()]);
    v.fold(&give).expect("the give counts on what Bob held at its parents");
    // The give is projected: Carol's Grant is a standing row.
    apply(&mut write, rows::rewrite_rows_with_deletes(&store.snapshot(), &v.part, &vault_place()));
    let carols = RowKey::by_id(rows::TABLE_GRANT, grant_of(&give).0);
    assert!(store.snapshot().get(&carols).is_some(), "the give's row is in the store");

    // A take-back of Bob's Grant, made without knowing of the give, arrives and sorts before it:
    // the log is folded again from the start, and the give under the Grant taken back is ended by it.
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    v.ancestry.add(&take);
    let mut refolded = start;
    let said: Vec<Result<(), Name>> = [&bobs, &take, &give]
        .iter()
        .map(|act| fold_act(&mut refolded, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id())).map_err(|r| r.word))
        .collect();
    assert_eq!(said, vec![Ok(()), Ok(()), Ok(())]);
    assert_eq!(refolded.end_of(&grant_of(&give)).map(|e| (e.by, e.cause)), Some((Some(take.id()), EndCause::ReachedByEnd)));
    let mut ended_store = Store::open_in_memory();
    apply(&mut ended_store.1, rows::rewrite_rows_with_deletes(&ended_store.0.snapshot(), &v.part, &vault_place()));
    apply(&mut ended_store.1, rows::rewrite_rows_with_deletes(&ended_store.0.snapshot(), &refolded, &vault_place()));
    assert!(rows::part_from_rows(&ended_store.0.snapshot()).0.standing_of(&carol).is_empty(), "the give's row is ended, not standing");

    // A refold that does not hold the give at all (here: the log folded again before the give is
    // delivered): the writes alone leave the former standing row; the one function deletes it.
    let mut refolded = v.part.clone();
    refolded.grants.remove(&grant_of(&give));
    refolded.by_holder.values_mut().for_each(|ids| {
        ids.remove(&grant_of(&give));
    });
    fold_act(&mut refolded, &take, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&take.id())).expect("the take-back folds");
    let writes_only = rows::rewrite_rows(&store.snapshot(), &refolded, &vault_place());
    assert!(!writes_only.wants.iter().any(|w| matches!(w, Want::Delete(_))), "the writes alone delete nothing");
    let batch = rows::rewrite_rows_with_deletes(&store.snapshot(), &refolded, &vault_place());
    assert!(batch.wants.contains(&Want::Delete(carols.clone())), "the standing row of the dropped give is among the deletes");
    apply(&mut write, batch);
    assert!(store.snapshot().get(&carols).is_none(), "no standing row is left for the give");
    let left = rows::part_from_rows(&store.snapshot()).0;
    assert!(left.standing_of(&carol).is_empty() && left.standing_of(&bob).is_empty(), "read from its rows, nobody holds under the Grant taken back");
    assert!(rows::rewrite_rows_with_deletes(&store.snapshot(), &refolded, &vault_place()).is_empty(), "nothing more to write");
}
