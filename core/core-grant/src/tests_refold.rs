//! GR24, GR22: after a refold the store holds exactly the fold's Grant rows. A give that was
//! projected and that a newly arrived take-back now reaches leaves no standing row behind.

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
    // the log is folded again from the start, and the give under the Grant taken back counts for nothing.
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    v.ancestry.add(&take);
    let mut refolded = start;
    let said: Vec<Result<(), Name>> = [&bobs, &take, &give]
        .iter()
        .map(|act| fold_act(&mut refolded, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id())).map_err(|r| r.word))
        .collect();
    assert_eq!(said, vec![Ok(()), Ok(()), Err(words::CONCURRENT_TAKE_BACK)]);
    assert!(refolded.grant(&grant_of(&give)).is_none(), "the refold does not hold the give");

    // The writes alone leave the former standing row; the one function for a refold deletes it.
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
