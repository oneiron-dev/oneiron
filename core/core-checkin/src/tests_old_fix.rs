//! Old fixes of the check-in code that brief 18 names by id, each held as the property it left
//! behind (brief 18, "The properties your tests must hold").

use super::*;

fn send() -> Act {
    act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
}

/// CK13: an ask and its binding to the held act land in one write. Nothing of the ask is stored
/// before its one batch lands; the row it writes names the held act and the exact effect, and the
/// notice it owes is in the same batch. Check-in's half: `open` writes nothing itself and hands a
/// batch the caller joins its held act's row to, so both rows carry one commit's stamp. The Gate's
/// half (it joins its real held row to this batch, not to a commit of its own) is the Gate's test.
#[test]
fn an_ask_and_its_binding_to_the_held_act_land_in_one_batch() {
    let mut v = Vault::new();
    let a = send();
    let (row, batch) = open(&v.view(), &ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), &here(0)).unwrap();
    assert!(read_ask(&v.view(), row.id).is_err(), "nothing of the ask is written before its batch lands");
    assert!(v.store.markers(&WORK_NOTICE).is_empty());
    // A stand-in for the Gate's held-act row, joined to the ask's batch as the Gate joins its own.
    let held_table = Name::new("gate.held_stand_in");
    let held_key = core_rows::store::RowKey::by_id(held_table.clone(), a.held_act);
    let held = Batch::new().put(core_rows::store::Draft::new(held_key.clone(), held_table, a.place, b"held".to_vec()));
    v.apply(batch.and(held)).unwrap();
    let stored = v.ask(row.id);
    assert_eq!(stored, row, "the row the caller was told of is the row that landed");
    assert_eq!((stored.act.held_act, stored.act.effect), (a.held_act, a.effect));
    assert_eq!(v.store.markers(&WORK_NOTICE).len(), 1, "the notice it owes landed with it");
    let (_, ask_row) = read_ask(&v.view(), row.id).unwrap();
    let held_row = v.view().get(&held_key).expect("the held act's row landed");
    assert_eq!(ask_row.stamp, held_row.stamp, "the ask and the held act are one commit");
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
