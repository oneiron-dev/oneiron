use super::*;

#[test]
fn an_ask_and_its_binding_to_the_held_act_land_in_one_batch() {
    use core_rows::store::{Draft, Expectation, Expected, Want};
    let mut v = Vault::new();
    let a = send("1");
    let (row, batch) = open(&v.view(), &strict_plan(), &a, &asker("ag"), two_rungs(), &here(0)).unwrap();
    assert!(read_ask(&v.view(), row.id).is_err(), "nothing of the ask is written before its batch lands");
    assert!(v.store.markers(&WORK_NOTICE).is_empty());
    assert_eq!(row.id, ask_id(&a), "the ask's key is made from the held act and its effect");
    assert_eq!((row.act.held_act, row.act.effect), (a.held_act, a.effect));
    let key = ask_key(row.id);
    assert!(batch.expects.contains(&Expectation { key: key.clone(), is: Expected::Absent }), "the ask's row is expected absent");
    let ask_put = Want::Put(Draft::of(key.clone(), KIND_ASK, a.place, &row));
    assert_eq!(batch.wants.iter().filter(|w| **w == ask_put).count(), 1, "the ask's row, as the caller was told of it, is in the batch");
    let owed = |w: &&Want| matches!(w, Want::Owe { work, .. } if *work == WORK_NOTICE);
    assert_eq!(batch.wants.iter().filter(owed).count(), 1, "the notice it owes is in the same batch");
    v.apply(batch).unwrap();
    assert_eq!(v.ask(row.id), row, "the row the caller was told of is the row that landed");
    assert_eq!(v.store.markers(&WORK_NOTICE).len(), 1, "the notice it owes landed with it");
}
