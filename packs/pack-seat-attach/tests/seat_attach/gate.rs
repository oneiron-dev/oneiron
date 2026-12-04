//! The sentences of the gate (the brief, part 6), each a door through the base host, named as its sentence. The
//! "harness" of every test is the attaching person's (or the agent's) own calls of take, ack and result: no proof of
//! a harness's identity is claimed (SEAT-1), and no harness's call of another verb is carried (G34). A door that
//! hands a try twice runs under `OutsidePark::StaysLiveUnderTheTryLease` and stays NOT PASSED (SEAT-PARK) until
//! `agent-dispatch` lands that behaviour; the doors named `..._against_the_names_as_published_...` run as published.

use crate::stand_ins::*;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::store::{Row, RowKey};
use pack_seat_attach::body::attachment_key;
use pack_seat_attach::forms::*;
use pack_seat_attach::{declaration, keys, kinds, verbs, words};
use proofs_host::{LetIn, Vault, decode, done, refused};
use serde::Serialize;

const LIVE: OutsidePark = OutsidePark::StaysLiveUnderTheTryLease;

fn attach(vault: &mut Vault, agent: Id) -> Attached {
    vault.owner(verbs::ATTACH, &AttachArgs { agent, harness: "a coding tool".to_string() }, home())
}

fn take(vault: &mut Vault, agent: Id, cursor: u64) -> WakesTaken {
    vault.owner(verbs::TAKE, &TakeArgs { agent, cursor }, home())
}

fn ack(vault: &mut Vault, agent: Id, run: Id, wakes: Vec<Id>) -> Acked {
    vault.owner(verbs::ACK, &AckArgs { agent, run, wakes }, home())
}

/// Who makes the harness's calls in a door.
enum By<'a> {
    Owner,
    /// The agent's own key: its take and alive are reads and are done at once; its ack and result are one-way writes, held for
    /// the Owner's ask on silence (ASK-ON-SILENCE) and confirmed the real way, through the core's ask.
    Agent(&'a LetIn),
}

/// A call of the harness by `by`; the output when the act was done at once, None when it was held and confirmed.
fn harness<T: Serialize>(vault: &mut Vault, by: &By, verb: Name, args: &T) -> Option<Vec<u8>> {
    match by {
        By::Owner => Some(done(vault.owner_answer(verb.clone(), args, home()), &verb).0),
        By::Agent(agent) => {
            let answer = vault.call_as(&agent.key, verb.clone(), args, home());
            if verb == verbs::TAKE || verb == verbs::ALIVE {
                return Some(done(answer, &verb).0);
            }
            assert!(matches!(answer, CallAnswer::Held { .. }), "the agent's {verb} asks the Owner on silence: {answer:?}");
            vault.done_or_confirmed(answer, &verb);
            None
        }
    }
}

/// Every stored row of the pack's two tables (the attachments, the log of alive calls), after a close (the vault is
/// reopened).
fn attachment_rows(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    assert!(declaration().kinds.iter().all(|k| [kinds::ATTACHMENT, kinds::ALIVE_LOG].contains(&k.table)), "every table the pack declares is scanned");
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, _)| k.table == kinds::ATTACHMENT || k.table == kinds::ALIVE_LOG).collect()
}

fn stored_attachment(vault: &mut Vault, agent: Id) -> Option<AttachmentRow> {
    attachment_rows(vault).into_iter().find(|(k, _)| k == &attachment_key(&agent)).map(|(_, r)| r.read_in_form().expect("the stored form"))
}

fn carried(vault: &mut Vault, agent: Id) -> CarriedTry {
    stored_attachment(vault, agent).expect("stored").carried.expect("carried")
}

/// The four every pack owes, the first: installed and used with no step by hand. An id the view shows no person
/// for is refused.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = installed(LIVE);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    let nobody = AttachArgs { agent: id("no person"), harness: "a coding tool".to_string() };
    assert_eq!(refused(vault.owner_answer(verbs::ATTACH, &nobody, home())).word, words::NO_SUCH_AGENT, "an id that is no person here is refused");
    let attached = attach(&mut vault, agent);
    assert_eq!(attached.agent, agent);
    let row = stored_attachment(&mut vault, agent).expect("the attachment is stored");
    assert!(row.attached && row.carried.is_none());
    assert_eq!(row.by, Id::from(vault.owner_person()), "the attacher is the proved actor, not a name of the input");
}

/// Sentence 2 against the names of `agent-dispatch` as published: this outside seat parks its first try, and the
/// run fails at that first hand-over (`dispatch.outside_seat_parked`). The reason sentences 2, 3, 4 and 6 (detach)
/// are NOT PASSED (SEAT-PARK).
#[test]
fn s2_against_the_names_as_published_the_run_fails_at_its_first_hand_over() {
    let mut vault = installed(OutsidePark::FailsTheRunAsTheNamesPublish);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let ended = hand(&mut vault, &the_try(agent, 1, 0, vec![wake("first", agent)]));
    assert_eq!(ended.end, SeatEnd::Failed { word: OUTSIDE_SEAT_PARKED }, "the published names fail a parked outside run");
}

/// Sentence 2: a take before the deliver deadline returns nothing; an ack marks the wakes taken in its own commit;
/// a repeated ack and a repeated result change nothing; the dispatcher's next try is answered once.
fn s2_door(vault: &mut Vault, agent: &LetIn, by: By) {
    let a: Id = agent.person.into();
    attach(vault, a);
    // Before the dispatcher's delivery hands a try to the seat: nothing to take.
    let early: WakesTaken = decode(&harness(vault, &by, verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }).expect("a take is done"));
    assert_eq!((early.run, early.wakes.len(), early.cursor), (None, 0, 0), "a take before the deliver deadline returns nothing");
    let the_try = the_try(a, 1, 0, vec![wake("first", a), wake("second", a)]);
    let parked = hand(vault, &the_try);
    assert!(matches!(parked.end, SeatEnd::Parked { .. }), "the try waits for the harness: {parked:?}");
    let taken: WakesTaken = decode(&harness(vault, &by, verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }).expect("a take is done"));
    assert_eq!((taken.run, taken.wakes, taken.cursor), (Some(the_try.id), vec![id("first"), id("second")], 2), "the two wakes by id, oldest first");
    let acked = harness(vault, &by, verbs::ACK, &AckArgs { agent: a, run: the_try.id, wakes: vec![id("first"), id("second")] });
    if let Some(out) = acked {
        let out: Acked = decode(&out);
        assert_eq!((out.marked, out.taken), (2, 2));
    }
    let marked = carried(vault, a).taken;
    assert_eq!(marked, [id("first"), id("second")].into_iter().collect(), "the marks are in the ack's own commit");
    let again = harness(vault, &by, verbs::ACK, &AckArgs { agent: a, run: the_try.id, wakes: vec![id("second"), id("first")] });
    if let Some(out) = again {
        let out: Acked = decode(&out);
        assert_eq!((out.marked, out.taken), (0, 2), "a repeated ack marks nothing");
    }
    assert_eq!(carried(vault, a).taken, marked, "a repeated ack changes no mark (it renews the lease alone)");
    let stream = |bytes: &[u8]| vec![StreamLeft { label: Name::new("seatattach.harness_label"), bytes: bytes.to_vec(), used_a_secret: false }];
    let args = ResultArgs { agent: a, run: the_try.id, end: HarnessEnd::Ended, streams: stream(b"the harness's answer") };
    if let Some(out) = harness(vault, &by, verbs::RESULT, &args) {
        assert!(decode::<ResultTaken>(&out).first);
    }
    let after_first = attachment_rows(vault);
    let args = ResultArgs { streams: stream(b"another answer"), ..args };
    if let Some(out) = harness(vault, &by, verbs::RESULT, &args) {
        assert!(!decode::<ResultTaken>(&out).first, "a repeated result is told so");
    }
    assert_eq!(attachment_rows(vault), after_first, "a repeated result changes nothing");
    // The dispatcher's next try is answered with the harness's end and the stream's mark (no byte), once.
    let next = the_try_after(&the_try);
    let ended = hand(vault, &next);
    assert_eq!(ended.end, SeatEnd::Ended);
    assert_eq!(ended.undone.len(), 0);
    assert_eq!(ended.streams, vec![StreamLeft { label: pack_seat_attach::STREAM_OUTSIDE_TOOL, bytes: Vec::new(), used_a_secret: false }], "the stream's mark, under the outside tool's label");
    let row = stored_attachment(vault, a).expect("stored");
    assert!(row.carried.is_none(), "the try is handed back and carried no more");
    // The try's own commit lost: the same hand-over again is the same answer, one end, and no carry.
    assert_eq!(hand(vault, &next), ended, "a repeat of the ended try is answered the same");
    assert_eq!(stored_attachment(vault, a).expect("stored"), row, "the repeat changes nothing");
    assert!(take(vault, a, 0).wakes.is_empty(), "no wake is carried again");
}

#[test]
fn s2_for_the_owner_a_take_before_the_deadline_returns_nothing_an_ack_marks_the_wakes_and_a_repeat_changes_nothing() {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    s2_door(&mut vault, &agent, By::Owner);
}

/// The agent's own key, through its asks (ASK-ON-SILENCE: its ack and result ask the Owner, who confirms).
#[test]
fn s2_for_the_agent_through_its_asks_a_take_before_the_deadline_returns_nothing_an_ack_marks_the_wakes_and_a_repeat_changes_nothing() {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    s2_door(&mut vault, &agent, By::Agent(&agent));
}

/// The same run's next try, after one more landed.
fn the_try_after(earlier: &SeatRun) -> SeatRun {
    SeatRun { landed: earlier.landed + 1, left: Some(Vec::new()), ..earlier.clone() }
}

/// Sentence 3: after a close, a reopen and a tick the attachment row is there on machine A and on no other machine;
/// the harness reads on from its cursor and takes no wake twice. The door hands ONE try and reads nothing of the
/// dispatcher's answer, so it proves the seat's half under both readings of a park; under the published names the
/// run behind those wakes has already failed (SEAT-PARK), which is the dispatcher's half.
fn s3_door(park: OutsidePark) {
    let mut vault = installed(park);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    done(vault.set(None, keys::WAKES_PAGE, SettingValue::Int(2)), &Name::new("setting.set"));
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("one", agent), wake("two", agent), wake("three", agent)]);
    hand(&mut vault, &the_try);
    let page = take(&mut vault, agent, 0);
    assert_eq!((page.wakes.clone(), page.cursor), (vec![id("one"), id("two")], 2), "one page of two");
    vault.close();
    vault.reopen();
    let _ = vault.tick_after(1_000);
    assert!(stored_attachment(&mut vault, agent).is_some_and(|a| a.attached), "the attachment row is there after the reopen");
    let rest = take(&mut vault, agent, page.cursor);
    assert_eq!((rest.wakes.clone(), rest.cursor), (vec![id("three")], 3), "read on from the cursor: the third wake alone");
    let none = take(&mut vault, agent, rest.cursor);
    assert!(none.wakes.is_empty(), "no wake is taken twice");
    // On no other machine: a second machine paired and exchanged with holds no attachment row.
    let mut second = vault.pair_a_second_machine();
    vault.exchange_with(&mut second);
    assert!(!attachment_rows(&mut vault).is_empty(), "this machine keeps it");
    let rows = second.stored_rows();
    second.reopen();
    let person = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, agent);
    assert!(rows.iter().any(|(k, _)| k == &person), "the exchange carried the agent's person row to the second machine");
    let theirs: Vec<_> = rows.into_iter().filter(|(k, _)| k.table == kinds::ATTACHMENT || k.table == kinds::ALIVE_LOG).collect();
    assert!(theirs.is_empty(), "the attachment stays on the machine that carries the connection: {theirs:?}");
}

#[test]
fn s3_after_a_close_a_reopen_and_a_tick_the_attachment_is_there_on_this_machine_alone_and_the_harness_reads_on_from_its_cursor() {
    s3_door(LIVE);
}

#[test]
fn s3_against_the_names_as_published_the_seats_half_holds_the_row_on_this_machine_alone_and_the_cursor() {
    s3_door(OutsidePark::FailsTheRunAsTheNamesPublish);
}

/// Sentence 4 (as far as the seat goes): the harness goes away, the lease ends the try as "seat gone"; nothing of
/// any other pack is touched. The dispatcher's side (the run left unconfirmed and not taken again) is
/// `agent-dispatch`'s, which has not landed.
#[test]
fn s4_the_harness_goes_away_and_the_lease_ends_the_try_as_seat_gone() {
    let mut vault = installed(LIVE);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("lost", agent), wake("kept", agent)]);
    hand(&mut vault, &the_try);
    ack(&mut vault, agent, the_try.id, vec![id("kept")]);
    // Within the lease the next try parks again.
    let _ = vault.tick_after(1_000);
    let next = the_try_after(&the_try);
    assert!(matches!(hand(&mut vault, &next).end, SeatEnd::Parked { .. }), "within the lease the try waits");
    // The rows of every other pack's table, by key and version (the core's own gate. and run. rows move with every act).
    let others = |vault: &mut Vault| -> std::collections::BTreeMap<RowKey, Id> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().filter(|(k, _)| !k.table.as_str().starts_with("seatattach.") && !k.table.as_str().starts_with("gate.") && !k.table.as_str().starts_with("run.")).map(|(k, r)| (k, r.version())).collect()
    };
    let before = others(&mut vault);
    let _ = vault.tick_after(pack_seat_attach::declaration::LEASE_MS as u64 + 1);
    let gone = hand(&mut vault, &the_try_after(&next));
    assert_eq!(gone.end, SeatEnd::Failed { word: words::SEAT_GONE }, "the lease ends the try as seat gone");
    assert_eq!(gone.undone, vec![id("lost")], "the wake the harness did not take is reported undone");
    let row = stored_attachment(&mut vault, agent).expect("the attachment stays");
    assert!(row.attached && row.carried.is_none(), "the attachment stays; the try is carried no more");
    let after = others(&mut vault);
    let lost: Vec<_> = before.iter().filter(|(k, v)| after.get(*k) != Some(*v)).collect();
    assert!(lost.is_empty(), "no row of another pack is deleted or changed: {lost:?}");
    assert_eq!(refused(vault.owner_answer(verbs::ACK, &AckArgs { agent, run: the_try.id, wakes: vec![id("lost")] }, home())).word, words::NOT_THIS_TRY, "the ended try takes no late ack");
}

/// Sentence 4, the lease, with the AGENT's own key and no answer of the Owner's: `alive` is a read the Gate records
/// and is done at once, so alive calls alone keep the try past `seatattach.lease_ms`; without them the try ends as
/// "seat gone". An idle take and a refused alive leave no row; many alive calls and one hand-over leave the table
/// empty of the agent's rows (the bound: one lease of calls per carried try).
#[test]
fn s4_the_agents_alive_calls_alone_keep_the_lease_and_one_hand_over_leaves_no_row_of_them() {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let first = the_try(a, 1, 0, vec![wake("a wake", a)]);
    let log = |vault: &mut Vault| -> Vec<RowKey> {
        let rows: Vec<RowKey> = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::ALIVE_LOG).map(|(k, _)| k).collect();
        vault.reopen();
        rows
    };
    // Idle: a take is a plain read and an alive with no try carried is refused; neither leaves a row.
    for _ in 0..3 {
        let idle: WakesTaken = decode(&done(vault.call_as(&agent.key, verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }, home()), &verbs::TAKE).0);
        assert_eq!(idle.run, None);
    }
    let refused_alive = refused(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()));
    assert_eq!(refused_alive.word, words::NOT_THIS_TRY, "no try carried: alive is refused");
    assert!(log(&mut vault).is_empty(), "idle takes and a refused alive leave no row");
    hand(&mut vault, &first);
    let three_quarters = pack_seat_attach::declaration::LEASE_MS as u64 * 3 / 4;
    let mut next = first.clone();
    for _ in 0..3 {
        let _ = vault.tick_after(three_quarters);
        for _ in 0..4 {
            let alive: Alive = decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()), &verbs::ALIVE).0);
            assert_eq!((alive.run, alive.result), (first.id, false));
        }
        assert_eq!(log(&mut vault).len(), 4, "each answered alive leaves one row");
        next = the_try_after(&next);
        assert!(matches!(hand(&mut vault, &next).end, SeatEnd::Parked { .. }), "the agent's alive kept the lease: the try still waits");
        assert!(log(&mut vault).is_empty(), "the parked hand-over copied the newest alive into the row and deleted all of them");
    }
    assert!(vault.open_asks().is_empty(), "no ask of the Owner's stood in the way");
    let _ = vault.tick_after(pack_seat_attach::declaration::LEASE_MS as u64 + 1);
    let gone = hand(&mut vault, &the_try_after(&next));
    assert_eq!((gone.end, gone.undone), (SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("a wake")]), "without alive the try ends as seat gone");
}

/// The harness's duty under ASK-ON-SILENCE, with the agent's key: its ack and result are HELD for the Owner's yes.
/// `alive_kept`: the harness keeps calling `seatattach.alive` until its result is answered. With it, the result
/// lands on the try and the dispatcher is told the harness's end with no wake undone (none is handed again). Without
/// it, the try ends as "seat gone" one lease on and the late result is refused `seatattach.not_this_try`.
fn held_result_door(alive_kept: bool) {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let first = the_try(a, 1, 0, vec![wake("done by the harness", a)]);
    hand(&mut vault, &first);
    let held_of = |answer: CallAnswer| match answer {
        CallAnswer::Held { held, .. } => held,
        other => panic!("the agent's one-way write asks on silence: {other:?}"),
    };
    let ack = held_of(vault.call_as(&agent.key, verbs::ACK, &AckArgs { agent: a, run: first.id, wakes: vec![id("done by the harness")] }, home()));
    let result = held_of(vault.call_as(&agent.key, verbs::RESULT, &ResultArgs { agent: a, run: first.id, end: HarnessEnd::Ended, streams: Vec::new() }, home()));
    // Calling alive, the harness comes back every three quarters of a lease; stopped, it is silent for a lease and more.
    let lease = pack_seat_attach::declaration::LEASE_MS as u64;
    let step = if alive_kept { lease * 3 / 4 } else { lease + 1 };
    let mut next = first.clone();
    for _ in 0..2 {
        let _ = vault.tick_after(step);
        if alive_kept {
            let alive: Alive = decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()), &verbs::ALIVE).0);
            assert!(!alive.result, "the result is held: the harness keeps calling alive");
        }
        next = the_try_after(&next);
        let answer = hand(&mut vault, &next);
        if !alive_kept {
            assert_eq!((answer.end, answer.undone), (SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("done by the harness")]), "without alive the held result is lost to the lease");
            break;
        }
        assert!(matches!(answer.end, SeatEnd::Parked { .. }), "alive kept the try past the lease while the result was held");
    }
    // The Owner says yes to the ack, then to the result.
    vault.answer_the_ask_of(ack);
    let (_, ack_refusals) = vault.ticks_and_refusals(8);
    vault.answer_the_ask_of(result);
    let (_, result_refusals) = vault.ticks_and_refusals(8);
    if alive_kept {
        assert!(ack_refusals.is_empty() && result_refusals.is_empty(), "{ack_refusals:?} {result_refusals:?}");
        let alive: Alive = decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()), &verbs::ALIVE).0);
        assert!(alive.result, "the harness sees its result answered: only now may it stop");
        let ended = hand(&mut vault, &the_try_after(&next));
        assert_eq!((ended.end, ended.undone), (SeatEnd::Ended, Vec::new()), "the result landed on the try; no wake is handed again");
    } else {
        assert!(result_refusals.iter().any(|r| r.word == words::NOT_THIS_TRY), "the late result is refused: {result_refusals:?}");
        assert!(ack_refusals.iter().any(|r| r.word == words::NOT_THIS_TRY), "the late ack is refused: {ack_refusals:?}");
    }
    assert!(take(&mut vault, a, 0).wakes.is_empty(), "the ended try hands no wake");
}

/// Sentence 4, the ceiling of `alive` for a job's run (the third reading's LOW, the fourth's MED), with the agent's
/// key on both sides of the deadline. Before `wrap_at` the agent's `alive` is answered with the deadline and keeps the
/// try; past it `alive` is still answered with the deadline but renews nothing, and a take hands no wake. `result`: the
/// harness's ack and result, HELD for the Owner (SEATATTACH-N4), are let through past the wrap. With them the try ends
/// as the harness said with its wake done; without them the next hand-over ends the try as "seat gone" though an
/// `alive` came within the lease.
fn wrap_door(result: bool) {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let lease = pack_seat_attach::declaration::LEASE_MS as u64;
    let wrap_at = Some(core_pack_api::rows::scope::Moment(vault.now() + lease));
    let first = SeatRun { wrap_at, ..the_try(a, 1, 0, vec![wake("a job's wake", a)]) };
    hand(&mut vault, &first);
    let held_of = |answer: CallAnswer| match answer {
        CallAnswer::Held { held, .. } => held,
        other => panic!("the agent's one-way write asks on silence: {other:?}"),
    };
    let held = result.then(|| {
        let ack = held_of(vault.call_as(&agent.key, verbs::ACK, &AckArgs { agent: a, run: first.id, wakes: vec![id("a job's wake")] }, home()));
        (ack, held_of(vault.call_as(&agent.key, verbs::RESULT, &ResultArgs { agent: a, run: first.id, end: HarnessEnd::Ended, streams: Vec::new() }, home())))
    });
    let alive = |vault: &mut Vault| -> Alive { decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()), &verbs::ALIVE).0) };
    let _ = vault.tick_after(lease * 3 / 4);
    assert_eq!(alive(&mut vault), Alive { run: first.id, result: false, wrap_at }, "before the wrap the agent's alive is shown the deadline");
    let next = the_try_after(&first);
    assert!(matches!(hand(&mut vault, &next).end, SeatEnd::Parked { .. }), "before the wrap the agent's alive keeps the try");
    let _ = vault.tick_after(lease * 3 / 4);
    assert_eq!(alive(&mut vault), Alive { run: first.id, result: false, wrap_at }, "past the wrap the alive is answered and shows the deadline it passed");
    let taken: WakesTaken = decode(&done(vault.call_as(&agent.key, verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }, home()), &verbs::TAKE).0);
    assert_eq!((taken.run, taken.wakes.len()), (None, 0), "past the wrap a take hands no wake of that try");
    if let Some((ack, result)) = held {
        vault.answer_the_ask_of(ack);
        let (_, ack_refusals) = vault.ticks_and_refusals(8);
        vault.answer_the_ask_of(result);
        let (_, refusals) = vault.ticks_and_refusals(8);
        assert!(ack_refusals.is_empty() && refusals.is_empty(), "the ack and the result past the wrap land: {ack_refusals:?} {refusals:?}");
        assert!(alive(&mut vault).result, "the harness sees its result");
    }
    let end = hand(&mut vault, &the_try_after(&next));
    if result {
        assert_eq!((end.end, end.undone), (SeatEnd::Ended, Vec::new()), "the ack and the result after the wrap are judged as after a lapsed lease: they stand");
    } else {
        assert_eq!((end.end, end.undone), (SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("a job's wake")]), "an alive within the lease renewed nothing past the wrap");
    }
}

#[test]
fn s4_past_its_wrap_a_try_with_no_result_ends_as_seat_gone_though_the_agents_alive_is_answered_with_the_deadline() {
    wrap_door(false);
}

#[test]
fn s4_an_ack_and_a_result_let_through_past_the_wrap_land_and_the_try_ends_as_the_harness_said() {
    wrap_door(true);
}

/// Sentence 4 (the fourth reading's LOW): a hand-over answered early, here a run a detach ended unheard, deletes the
/// agent's recorded `alive` rows; it copies the newest into the carried try of ANOTHER run first, so that try,
/// whose harness kept calling, is not ended as "seat gone" at its next hand-over.
#[test]
fn s4_an_early_answer_for_one_run_keeps_the_alive_calls_of_another_runs_try() {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let lease = pack_seat_attach::declaration::LEASE_MS as u64;
    let first = the_try(a, 1, 0, vec![wake("a wake", a)]);
    hand(&mut vault, &first);
    let _: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent: a }, home());
    attach(&mut vault, a);
    let other = the_try(a, 2, 0, vec![wake("another wake", a)]);
    assert!(matches!(hand(&mut vault, &other).end, SeatEnd::Parked { .. }), "run 2 carried");
    let _ = vault.tick_after(lease * 3 / 4);
    let _: Alive = decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: other.id }, home()), &verbs::ALIVE).0);
    let late = hand(&mut vault, &the_try_after(&first));
    assert_eq!(late.end, SeatEnd::Failed { word: words::SEAT_GONE }, "run 1 is answered with the end the detach kept");
    let log = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::ALIVE_LOG).count();
    vault.reopen();
    assert_eq!(log, 0, "that answer deleted the recorded alive");
    let _ = vault.tick_after(lease * 3 / 4);
    assert!(matches!(hand(&mut vault, &the_try_after(&other)).end, SeatEnd::Parked { .. }), "run 2's alive was copied before the delete");
}

#[test]
fn s4_a_harness_that_keeps_alive_until_its_held_result_is_answered_lands_it_and_no_wake_is_handed_again() {
    held_result_door(true);
}

#[test]
fn s4_a_harness_that_stops_before_its_held_result_is_answered_loses_the_try_as_seat_gone_and_the_late_result_is_refused() {
    held_result_door(false);
}

/// Sentence 4, the lease for an ack: an ack with no ids renews it in a write (the Owner's keep-alive).
#[test]
fn s4_an_ack_with_no_ids_renews_the_lease() {
    let mut vault = installed(LIVE);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let first = the_try(agent, 1, 0, vec![wake("a wake", agent)]);
    hand(&mut vault, &first);
    let three_quarters = pack_seat_attach::declaration::LEASE_MS as u64 * 3 / 4;
    let _ = vault.tick_after(three_quarters);
    let kept = ack(&mut vault, agent, first.id, Vec::new());
    assert_eq!((kept.marked, kept.taken), (0, 0), "a keep-alive marks nothing");
    let _ = vault.tick_after(three_quarters);
    let next = the_try_after(&first);
    assert!(matches!(hand(&mut vault, &next).end, SeatEnd::Parked { .. }), "the keep-alive renewed the lease: the try still waits");
    let _ = vault.tick_after(pack_seat_attach::declaration::LEASE_MS as u64 + 1);
    assert_eq!(hand(&mut vault, &the_try_after(&next)).end, SeatEnd::Failed { word: words::SEAT_GONE });
}

/// Sentence 5: a Member who does not hold the agent can neither attach nor take its wakes; another agent's harness
/// takes none of them, its ack answered the real way and refused; an attacher who is no Owner any more is bound to
/// nothing. Run under `LIVE`: what it proves (the seat's refusals) reads none of the dispatcher's answer.
#[test]
fn s5_a_member_who_does_not_hold_the_agent_can_neither_attach_nor_take_and_another_agents_harness_takes_none() {
    let mut vault = installed(LIVE);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let other = vault.let_in_agent("another agent", Some(home()));
    let member = vault.let_in("a member", Some(home()));
    let a: Id = agent.person.into();
    let args = AttachArgs { agent: a, harness: "a tool of the member's".to_string() };
    let word = refused(vault.call_as(&member.key, verbs::ATTACH, &args, home())).word;
    assert_eq!(word, Name::new("grant.missing_power"), "a member does not attach an agent");
    attach(&mut vault, a);
    hand(&mut vault, &the_try(a, 1, 0, vec![wake("private", a)]));
    let take_args = TakeArgs { agent: a, cursor: 0 };
    assert_eq!(refused(vault.call_as(&member.key, verbs::TAKE, &take_args, home())).word, words::NOT_ATTACHED, "a member who holds the power to take still takes no wake of an agent it did not attach");
    assert_eq!(refused(vault.call_as(&other.key, verbs::TAKE, &take_args, home())).word, words::NOT_ATTACHED, "another agent takes none");
    // Another agent's ack: a one-way write, held for the Owner's ask; the Owner confirms, and the body refuses it.
    let before = attachment_rows(&mut vault);
    let ack_args = AckArgs { agent: a, run: the_try(a, 1, 0, Vec::new()).id, wakes: vec![id("private")] };
    let answer = vault.call_as(&other.key, verbs::ACK, &ack_args, home());
    let CallAnswer::Held { held, .. } = answer else { panic!("another agent's ack asks on silence: {answer:?}") };
    // Its ask reaches the Owner at its next rung, a day on (the agent's own ack reaches him at once: s2).
    assert!(vault.open_asks().is_empty(), "the ask has not reached the Owner yet");
    let _ = vault.tick_after(86_400_001);
    vault.answer_the_ask_of(held);
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|r| r.word == words::NOT_ATTACHED), "the confirmed ack is refused by the seat: {refusals:?}");
    assert_eq!(attachment_rows(&mut vault), before, "another agent's ack marks no wake");
    // A reader in another place, with every power: the attachment is not there for him.
    let elsewhere = core_pack_api::rows::scope::Place::whole_world(id("another world"));
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &take_args, elsewhere)).word, words::NOT_ATTACHED, "another place shows no attachment");
    // The agent itself takes its own wakes.
    let own: WakesTaken = decode(&done(vault.call_as(&agent.key, verbs::TAKE, &take_args, home()), &verbs::TAKE).0);
    assert_eq!(own.wakes, vec![id("private")]);
    // A member given the power to attach by a Grant: the member's view shows no agent's person row, and the attach
    // is refused. (An attacher who stops being an Owner is bound to nothing, as detach checks; no door of the base
    // host ends an Owner's standing, so that half is the body's check alone.)
    let unseen: Id = vault.let_in_agent("an agent the member names", Some(home())).person.into();
    vault.give(Holder::person(member.person), None, &[verbs::ATTACH], Reach::At(home()));
    let named = vault.call_as(&member.key, verbs::ATTACH, &AttachArgs { agent: unseen, harness: "a tool of the member's".to_string() }, home());
    assert_eq!(refused(named).word, words::NO_SUCH_AGENT, "a person the caller's view does not show is no agent to attach");
}

/// Sentence 6, its first half, and the fourth of the four every pack owes: erasing the agent removes its
/// attachments, with the pack's body switched off.
#[test]
fn s6_erasing_the_agent_removes_its_attachments_with_the_body_switched_off() {
    let mut vault = installed(LIVE);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    let stays: Id = vault.let_in_agent("an agent that stays", Some(home())).person.into();
    attach(&mut vault, agent);
    attach(&mut vault, stays);
    hand(&mut vault, &the_try(agent, 1, 0, vec![wake("of the erased", agent)]));
    let _: Alive = vault.owner(verbs::ALIVE, &AliveArgs { agent, run: the_try(agent, 1, 0, Vec::new()).id }, home());
    let stored = agent.to_stored();
    let holding = |vault: &mut Vault| attachment_rows(vault).iter().filter(|(k, r)| [&k.key, &r.body].iter().any(|b| b.windows(stored.len()).any(|w| w == stored))).count();
    assert_eq!(holding(&mut vault), 2, "before the erase, the attachment and the recorded alive hold the agent's id");
    let off = Name::new("pack.switch_off");
    done(vault.owner_answer(off.clone(), &pack_seat_attach::PACK, home()), &off);
    // The agent's person is an entity of Memory's, erased at the vault (the Owner's erase, confirmed, then ticks).
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, agent), core_vault::log::log_place());
    // NEED[SEATATTACH-N3]: the Gate keys a recorded alive by its act, so the agent's erase does not reach it. What stays
    // is the alive calls since the attachment's last write (each hand-over and detach deletes them): here the one.
    let left: Vec<RowKey> = attachment_rows(&mut vault).into_iter().filter(|(k, r)| [&k.key, &r.body].iter().any(|b| b.windows(stored.len()).any(|w| w == stored))).map(|(k, _)| k).collect();
    assert!(left.iter().all(|k| k.table == kinds::ALIVE_LOG) && left.len() == 1, "the attachment is gone; the one recorded alive since its last write stays (SEATATTACH-N3): {left:?}");
    assert!(stored_attachment(&mut vault, stays).is_some(), "another agent's attachment stays");
}

/// Sentence 7, as far as the pack's own rows go: what a harness returns keeps no byte in a row of the pack (its
/// marks alone, whether a secret was used); the pack spends nothing and deletes no row of another pack.
#[test]
fn s7_what_a_harness_returns_keeps_no_byte_in_the_packs_rows_and_the_pack_spends_and_deletes_nothing() {
    let mut vault = installed(LIVE);
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("asked", agent)]);
    hand(&mut vault, &the_try);
    let marker = b"bytes-of-a-stream-that-used-a-secret-3c9e";
    let streams = vec![
        StreamLeft { label: Name::new("seatattach.harness_label"), bytes: b"the harness's plain answer".to_vec(), used_a_secret: false },
        StreamLeft { label: Name::new("seatattach.harness_label"), bytes: marker.to_vec(), used_a_secret: true },
    ];
    let answer = vault.owner_answer(verbs::RESULT, &ResultArgs { agent, run: the_try.id, end: HarnessEnd::Ended, streams }, home());
    let (output, _) = done(answer, &verbs::RESULT);
    assert!(decode::<ResultTaken>(&output).first);
    let rows = vault.stored_rows();
    vault.reopen();
    for needle in [b"the harness's plain answer".as_slice(), marker.as_slice()] {
        assert!(!rows.iter().any(|(_, r)| r.body.windows(needle.len()).any(|w| w == needle)), "no stored row holds a byte of a stream");
    }
    let ended = hand(&mut vault, &the_try_after(&the_try));
    let marks: Vec<(usize, bool)> = ended.streams.iter().map(|s| (s.bytes.len(), s.used_a_secret)).collect();
    assert_eq!(marks, vec![(0, false), (0, true)], "the dispatcher is told of each stream and whether it used a secret, with no byte");
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.effects.iter().all(|e| e == &pack_seat_attach::ATTACHMENT_ROWS) && v.ports.is_empty()), "no verb spends, reaches an effect but its own rows, or calls a port");
    assert!(d.effects.iter().all(|e| !e.guarded), "the pack's one effect is unguarded");
    assert!(d.grant_asked.powers.iter().all(|p| p.as_str().starts_with("seatattach.")), "the pack asks no power of another pack (none of Grant, People or Machine)");
}

/// Sentence 6, its second half as far as this seat goes: a detach ENDS the try the attachment carries in its own
/// write ("seat gone") and clears the carry, whatever the dispatcher does later; an attach lands at once after it;
/// a later try of that run is answered with the kept end; the detached seat takes no new try and no take. Run under
/// both readings of a park: under the published names the dispatcher never hands that run again, and the seat is
/// free all the same. The end of a CARRIED CALL of the harness waits for G34.
fn s6_detach_door(park: OutsidePark) {
    let mut vault = installed(park);
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let first = the_try(a, 1, 0, vec![wake("waiting", a)]);
    hand(&mut vault, &first);
    let _: Alive = decode(&done(vault.call_as(&agent.key, verbs::ALIVE, &AliveArgs { agent: a, run: first.id }, home()), &verbs::ALIVE).0);
    // The agent detaches its own seat (an agent's act asks the Owner, who confirms): the carried try ends in it, and
    // every recorded alive of the agent is deleted in the same write.
    let answer = vault.call_as(&agent.key, verbs::DETACH, &AgentArgs { agent: a }, home());
    vault.done_or_confirmed(answer, &verbs::DETACH);
    let row = stored_attachment(&mut vault, a).expect("stored");
    let kept = row.unanswered.last().map(|e| (e.id, e.answer.end.clone(), e.answer.undone.clone()));
    assert!(!row.attached && row.carried.is_none(), "the detach cleared the carry in its own write: {row:?}");
    assert_eq!(kept, Some((first.id, SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("waiting")])), "the try ended as seat gone, kept until its run's next try");
    assert!(attachment_rows(&mut vault).iter().all(|(k, _)| k.table != kinds::ALIVE_LOG), "the detach deleted the agent's recorded alive calls");
    // A later try of that run (only under the mended dispatcher) is answered with the kept end.
    if matches!(park, OutsidePark::StaysLiveUnderTheTryLease) {
        let gone = hand(&mut vault, &the_try_after(&first));
        assert_eq!((gone.end, gone.undone), (SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("waiting")]), "the kept end");
    }
    assert_eq!(hand(&mut vault, &the_try(a, 2, 0, vec![wake("later", a)])).end, SeatEnd::Failed { word: words::AGENT_NOT_NAMED_HERE }, "a detached seat takes no new try");
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }, home())).word, words::NOT_ATTACHED);
    // The agent holds no power to attach itself. The Owner attaches again at once (the undo of detach) and a new try
    // is carried; then the Owner detaches it.
    assert_eq!(refused(vault.call_as(&agent.key, verbs::ATTACH, &AttachArgs { agent: a, harness: "x".to_string() }, home())).word, Name::new("grant.missing_power"));
    attach(&mut vault, a);
    assert!(matches!(hand(&mut vault, &the_try(a, 3, 0, vec![wake("after", a)])).end, SeatEnd::Parked { .. } | SeatEnd::Failed { .. }));
    assert!(carried(&mut vault, a).wakes == vec![id("after")], "the re-attached seat carries the new try");
    let detached: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent: a }, home());
    assert_eq!(detached.ended, Some(the_try(a, 3, 0, Vec::new()).id));
    assert!(!stored_attachment(&mut vault, a).expect("stored").attached);
    attach(&mut vault, a);
}

#[test]
fn s6_detaching_ends_the_try_the_attachment_carries_and_an_attach_lands_after_it() {
    s6_detach_door(LIVE);
}

#[test]
fn s6_against_the_names_as_published_a_detach_frees_the_seat_though_the_run_is_never_handed_again() {
    s6_detach_door(OutsidePark::FailsTheRunAsTheNamesPublish);
}
