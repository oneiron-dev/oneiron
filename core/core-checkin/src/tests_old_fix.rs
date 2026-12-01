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

/// CK30: the core names the ask and the write stamps its version; the caller hands only what is
/// asked (the plan, the act as judged, who asks). The id is made from the held act and its exact
/// effect: the same act opened again is refused, and a changed effect is a new ask.
#[test]
fn the_core_names_the_ask_and_the_caller_hands_only_what_is_asked() {
    let mut v = Vault::new();
    let a = send();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
    assert_eq!(ask, ask_id(&a));
    let (_, stored) = read_ask(&v.view(), ask).unwrap();
    assert_eq!(stored.stamp.who, id("gate"), "the version is the write's stamp, not the caller's");
    assert_eq!(word(open(&v.view(), &plan, &a, &asker("another"), two_rungs(), &here(1))), words::ASK_EXISTS);
    let mut changed = a.clone();
    changed.effect = id("effect-2");
    assert_ne!(ask_id(&changed), ask, "a changed effect is a new ask");
}

/// CK16: an ask keeps its times as they happened. The time it opened and the rungs it was opened
/// with stay; the settlement keeps the time of the answer; a wait moves only through
/// `give_more_time` and only to later.
#[test]
fn an_asks_times_stay_as_they_happened_and_its_wait_moves_only_later() {
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &send(), &asker("ag"), two_rungs(), 0);
    let first = v.ask(ask);
    assert_eq!((first.opened_at, first.rung_ends), (Moment(0), Some(Moment(1_000))));
    v.apply(give_more_time(&v.view(), ask, person("holder2"), Moment(5_000), &here(10)).unwrap()).unwrap();
    assert_eq!(word(give_more_time(&v.view(), ask, person("holder2"), Moment(4_000), &here(11))), words::SHORTER_WAIT);
    let longer = v.ask(ask);
    assert_eq!((longer.opened_at, longer.rung_ends), (Moment(0), Some(Moment(5_000))));
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(20)).unwrap().batch).unwrap();
    let settled = v.ask(ask);
    assert_eq!(settled.opened_at, Moment(0));
    assert_eq!(settled.settlement.map(|s| s.at), Some(Moment(20)));
    assert_eq!(settled.rungs, first.rungs, "the route it was opened with stays");
}

/// CK18: a verdict already decided stays when what is optional around it fails or runs out: a
/// notice that nobody delivers, a rung's wait that ends, the asker's cutoff that comes later.
#[test]
fn a_decided_verdict_stays_when_its_notice_fails_and_its_waits_run_out() {
    let mut v = Vault::new();
    let mut by = asker("ag");
    by.cutoff = Some(Moment(3_000));
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &send(), &by, two_rungs(), 0);
    let owed = notice(&v.view(), ask).expect("a notice is owed");
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(10)).unwrap().batch).unwrap();
    let decided = v.ask(ask);
    assert_eq!(decided.settlement.as_ref().map(|s| s.reply), Some(Reply::ApproveOnce));
    assert_eq!(port::Notifier::send(&port::NoNotifier, &owed), port::Delivery::NotSent);
    for at in [1_000, 2_000, 3_000, 9_000] {
        assert!(on_due(&v.view(), ask, &here(at)).unwrap().is_empty(), "nothing is due on a decided ask at {at}");
    }
    assert_eq!(v.ask(ask), decided);
}
