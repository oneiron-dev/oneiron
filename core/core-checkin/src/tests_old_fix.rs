//! Old fixes of the check-in code that brief 18 names by id, each held as the property it left
//! behind (brief 18, "The properties your tests must hold").

use super::*;

fn send() -> Act {
    act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
}

/// CK13: an ask and its binding to the held act land in one write. Check-in's half, proved here on
/// the batch `open` returns: `open` writes nothing itself; its one batch holds the ask's row, keyed
/// by the held act and naming the held act and its exact effect, expected absent (one ask per held
/// act), and the notice the ask owes. The one commit of this batch with the Gate's own held-act row
/// is the Gate's half and the Gate's test (NOTES.md, "Old-fix properties").
#[test]
fn an_ask_and_its_binding_to_the_held_act_land_in_one_batch() {
    use core_rows::store::{Draft, Expectation, Expected, Want};
    let mut v = Vault::new();
    let a = send();
    let (row, batch) = open(&v.view(), &ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), &here(0)).unwrap();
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
