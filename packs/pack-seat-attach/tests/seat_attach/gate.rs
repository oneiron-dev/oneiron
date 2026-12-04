//! The sentences of the gate (the brief, part 6), each a door through the base host, named as its sentence. The
//! "harness" of every test is the attaching person's (or the agent's) own calls of take, ack and result: no proof of
//! a harness's identity is claimed (SEAT-1), and no harness's call of another verb is carried (G34).

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{Row, RowKey};
use pack_seat_attach::body::attachment_key;
use pack_seat_attach::forms::*;
use pack_seat_attach::{declaration, keys, kinds, verbs, words};
use core_pack_api::decls::setting::Value as SettingValue;
use proofs_host::{Vault, decode, done, refused};

fn attach(vault: &mut Vault, agent: Id) -> Attached {
    vault.owner(verbs::ATTACH, &AttachArgs { agent, harness: "a coding tool".to_string() }, home())
}

fn take(vault: &mut Vault, agent: Id, cursor: u64) -> WakesTaken {
    vault.owner(verbs::TAKE, &TakeArgs { agent, cursor }, home())
}

fn ack(vault: &mut Vault, agent: Id, run: Id, wakes: Vec<Id>) -> Acked {
    vault.owner(verbs::ACK, &AckArgs { agent, run, wakes }, home())
}

fn result(vault: &mut Vault, agent: Id, run: Id, streams: Vec<StreamLeft>) -> ResultTaken {
    vault.owner(verbs::RESULT, &ResultArgs { agent, run, end: HarnessEnd::Ended, streams }, home())
}

/// Every stored row of the pack's one table, after a close (the vault is reopened).
fn attachment_rows(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    assert_eq!(declaration().kinds.len(), 1, "every table the pack declares is scanned");
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, _)| k.table == kinds::ATTACHMENT).collect()
}

fn stored_attachment(vault: &mut Vault, agent: Id) -> Option<AttachmentRow> {
    attachment_rows(vault).into_iter().find(|(k, _)| k == &attachment_key(&agent)).map(|(_, r)| r.read_in_form().expect("the stored form"))
}

/// The four every pack owes, the first: installed and used with no step by hand.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    let attached = attach(&mut vault, agent);
    assert_eq!(attached.agent, agent);
    let row = stored_attachment(&mut vault, agent).expect("the attachment is stored");
    assert!(row.attached && row.carried.is_none());
    assert_eq!(row.by, Id::from(vault.owner_person()), "the attacher is the proved actor, not a name of the input");
}

/// Sentence 2: a take before the deliver deadline returns nothing; an ack marks the wakes taken in the try's first
/// commit; a repeated ack and a repeated result change nothing.
#[test]
fn s2_a_take_before_the_deliver_deadline_returns_nothing_an_ack_marks_the_wakes_and_a_repeat_changes_nothing() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    // Before the dispatcher's delivery hands a try to the seat: nothing to take.
    let early = take(&mut vault, agent, 0);
    assert_eq!((early.run, early.wakes.len(), early.cursor), (None, 0, 0), "a take before the deliver deadline returns nothing");
    let the_try = the_try(agent, 1, 0, vec![wake("first", agent), wake("second", agent)]);
    let parked = hand(&mut vault, &the_try);
    assert!(matches!(parked.end, SeatEnd::Parked { .. }), "the try waits for the harness: {parked:?}");
    let taken = take(&mut vault, agent, 0);
    assert_eq!((taken.run, taken.wakes.iter().map(|w| w.wake).collect::<Vec<_>>(), taken.cursor), (Some(the_try.id), vec![id("first"), id("second")], 2), "the two wakes, oldest first");
    let acked = ack(&mut vault, agent, the_try.id, vec![id("first"), id("second")]);
    assert_eq!((acked.marked, acked.taken), (2, 2));
    let marked = stored_attachment(&mut vault, agent).expect("stored").carried.expect("carried").taken;
    assert_eq!(marked, vec![id("first"), id("second")], "the marks are in the ack's own commit");
    let before = attachment_rows(&mut vault);
    let again = ack(&mut vault, agent, the_try.id, vec![id("second"), id("first")]);
    assert_eq!((again.marked, again.taken), (0, 2), "a repeated ack marks nothing");
    assert_eq!(attachment_rows(&mut vault), before, "a repeated ack writes nothing");
    let first = result(&mut vault, agent, the_try.id, vec![StreamLeft { label: Name::new("seatattach.harness_label"), bytes: b"the harness's answer".to_vec(), used_a_secret: false }]);
    assert!(first.first);
    let after_first = attachment_rows(&mut vault);
    let second = result(&mut vault, agent, the_try.id, vec![StreamLeft { label: Name::new("seatattach.harness_label"), bytes: b"another answer".to_vec(), used_a_secret: false }]);
    assert!(!second.first, "a repeated result is told so");
    assert_eq!(attachment_rows(&mut vault), after_first, "a repeated result changes nothing");
    // The dispatcher's next try is answered with the harness's end and the first result's stream, once.
    let ended = hand(&mut vault, &the_try_after(&the_try));
    assert_eq!(ended.end, SeatEnd::Ended);
    assert_eq!((ended.undone.len(), ended.streams.len()), (0, 1));
    assert_eq!((ended.streams[0].label.clone(), ended.streams[0].bytes.clone()), (pack_seat_attach::STREAM_OUTSIDE_TOOL, b"the harness's answer".to_vec()), "the stream lands under the outside tool's label");
    assert!(stored_attachment(&mut vault, agent).expect("stored").carried.is_none(), "the try is handed back and carried no more");
}

/// The same run's next try, after one more landed.
fn the_try_after(earlier: &SeatRun) -> SeatRun {
    SeatRun { landed: earlier.landed + 1, left: Some(Vec::new()), ..earlier.clone() }
}

/// Sentence 3: after a close, a reopen and a tick the attachment row is there on machine A and on no other machine;
/// the harness reads on from its cursor and takes no wake twice.
#[test]
fn s3_after_a_close_a_reopen_and_a_tick_the_attachment_is_there_on_this_machine_alone_and_the_harness_reads_on_from_its_cursor() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    done(vault.set(None, keys::WAKES_PAGE, SettingValue::Int(2)), &Name::new("setting.set"));
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("one", agent), wake("two", agent), wake("three", agent)]);
    hand(&mut vault, &the_try);
    let page = take(&mut vault, agent, 0);
    assert_eq!((page.wakes.iter().map(|w| w.wake).collect::<Vec<_>>(), page.cursor), (vec![id("one"), id("two")], 2), "one page of two");
    vault.close();
    vault.reopen();
    let _ = vault.tick_after(1_000);
    assert!(stored_attachment(&mut vault, agent).is_some_and(|a| a.attached), "the attachment row is there after the reopen");
    let rest = take(&mut vault, agent, page.cursor);
    assert_eq!((rest.wakes.iter().map(|w| w.wake).collect::<Vec<_>>(), rest.cursor), (vec![id("three")], 3), "read on from the cursor: the third wake alone");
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
    let theirs: Vec<_> = rows.into_iter().filter(|(k, _)| k.table == kinds::ATTACHMENT).collect();
    assert!(theirs.is_empty(), "the attachment stays on the machine that carries the connection: {theirs:?}");
}

/// Sentence 4 (as far as the seat goes): the harness goes away, the lease ends the try as "seat gone"; nothing of
/// any other pack is touched. The dispatcher's side (the run left unconfirmed and not taken again) is
/// `agent-dispatch`'s, which has not landed.
#[test]
fn s4_the_harness_goes_away_and_the_lease_ends_the_try_as_seat_gone() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("lost", agent), wake("kept", agent)]);
    hand(&mut vault, &the_try);
    ack(&mut vault, agent, the_try.id, vec![id("kept")]);
    // Within the lease the next try parks again.
    let _ = vault.tick_after(1_000);
    let next = the_try_after(&the_try);
    assert!(matches!(hand(&mut vault, &next).end, SeatEnd::Parked { .. }), "within the lease the try waits");
    let others = |vault: &mut Vault| -> Vec<(RowKey, Row)> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().filter(|(k, _)| !k.table.as_str().starts_with("seatattach.") && !k.table.as_str().starts_with("gate.") && !k.table.as_str().starts_with("run.")).collect()
    };
    let before = others(&mut vault).len();
    let _ = vault.tick_after(pack_seat_attach::declaration::LEASE_MS as u64 + 1);
    let gone = hand(&mut vault, &the_try_after(&next));
    assert_eq!(gone.end, SeatEnd::Failed { word: words::SEAT_GONE }, "the lease ends the try as seat gone");
    assert_eq!(gone.undone, vec![id("lost")], "the wake the harness did not take is reported undone");
    let row = stored_attachment(&mut vault, agent).expect("the attachment stays");
    assert!(row.attached && row.carried.is_none(), "the attachment stays; the try is carried no more");
    assert!(others(&mut vault).len() >= before, "no row of another pack is deleted");
    assert_eq!(refused(vault.owner_answer(verbs::ACK, &AckArgs { agent, run: the_try.id, wakes: vec![id("lost")] }, home())).word, words::NOT_THIS_TRY, "the ended try takes no late ack");
}

/// Sentence 5: a Member who does not hold the agent can neither attach nor take its wakes; another agent's harness
/// takes none of them.
#[test]
fn s5_a_member_who_does_not_hold_the_agent_can_neither_attach_nor_take_and_another_agents_harness_takes_none() {
    let mut vault = installed();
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
    // Another agent's ack (a one-way write: held for the Owner's ask on silence, or refused) marks nothing.
    let before = attachment_rows(&mut vault);
    let ack_args = AckArgs { agent: a, run: the_try(a, 1, 0, Vec::new()).id, wakes: vec![id("private")] };
    let _ = vault.call_as(&other.key, verbs::ACK, &ack_args, home());
    assert_eq!(attachment_rows(&mut vault), before, "another agent's ack marks no wake");
    // A reader in another place, with every power: the attachment is not there for him.
    let elsewhere = core_pack_api::rows::scope::Place::whole_world(id("another world"));
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &take_args, elsewhere)).word, words::NOT_ATTACHED, "another place shows no attachment");
    // The agent itself takes its own wakes.
    let own: WakesTaken = decode(&done(vault.call_as(&agent.key, verbs::TAKE, &take_args, home()), &verbs::TAKE).0);
    assert_eq!(own.wakes.iter().map(|w| w.wake).collect::<Vec<_>>(), vec![id("private")]);
}

/// Sentence 6, its first half, and the fourth of the four every pack owes: erasing the agent removes its
/// attachments, with the pack's body switched off.
#[test]
fn s6_erasing_the_agent_removes_its_attachments_with_the_body_switched_off() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    let stays: Id = vault.let_in_agent("an agent that stays", Some(home())).person.into();
    attach(&mut vault, agent);
    attach(&mut vault, stays);
    hand(&mut vault, &the_try(agent, 1, 0, vec![wake("of the erased", agent)]));
    let stored = agent.to_stored();
    let holding = |vault: &mut Vault| attachment_rows(vault).iter().filter(|(k, r)| [&k.key, &r.body].iter().any(|b| b.windows(stored.len()).any(|w| w == stored))).count();
    assert_eq!(holding(&mut vault), 1, "before the erase, the attachment holds the agent's id");
    let off = Name::new("pack.switch_off");
    done(vault.owner_answer(off.clone(), &pack_seat_attach::PACK, home()), &off);
    // The agent's person is an entity of Memory's, erased at the vault (the Owner's erase, confirmed, then ticks).
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, agent), core_vault::log::log_place());
    assert_eq!(holding(&mut vault), 0, "no row of the pack holds the erased agent");
    assert!(stored_attachment(&mut vault, stays).is_some(), "another agent's attachment stays");
}

/// Sentence 7, as far as the pack's own rows go: what a harness returns lands under the core's write-time scan (a
/// planted secret is refused and nothing of the act is stored); the pack spends nothing and deletes no row of
/// another pack.
#[test]
fn s7_what_a_harness_returns_lands_under_the_write_time_scan_and_the_pack_spends_and_deletes_nothing() {
    let mut vault = installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, 0, vec![wake("asked", agent)]);
    hand(&mut vault, &the_try);
    // A made-up value of the shape of an access key id, put together here so no file holds it whole.
    let planted = ["AKIA", "STANDIN", "000000001"].concat();
    let streams = vec![StreamLeft { label: Name::new("seatattach.harness_label"), bytes: format!("the answer holds {planted}").into_bytes(), used_a_secret: false }];
    let answer = vault.owner_answer(verbs::RESULT, &ResultArgs { agent, run: the_try.id, end: HarnessEnd::Ended, streams }, home());
    assert_eq!(refused(answer).word, Name::new("secret.content_holds_a_secret"), "the write-time scan refuses the planted value");
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(!rows.iter().any(|(_, r)| r.body.windows(planted.len()).any(|w| w == planted.as_bytes())), "no stored row holds it");
    assert!(stored_attachment(&mut vault, agent).expect("stored").carried.expect("carried").end.is_none(), "the refused result left the try open");
    // A stream the harness marks as having used a secret keeps no byte in the pack's row.
    let marker = b"bytes-of-a-stream-that-used-a-secret-3c9e";
    let used = vec![StreamLeft { label: Name::new("seatattach.harness_label"), bytes: marker.to_vec(), used_a_secret: true }];
    let _: ResultTaken = vault.owner(verbs::RESULT, &ResultArgs { agent, run: the_try.id, end: HarnessEnd::Ended, streams: used }, home());
    let rows = attachment_rows(&mut vault);
    assert!(!rows.iter().any(|(_, r)| r.body.windows(marker.len()).any(|w| w == marker)), "no byte of it is stored");
    let ended = hand(&mut vault, &SeatRun { landed: 1, left: Some(Vec::new()), ..the_try.clone() });
    assert_eq!((ended.streams.len(), ended.streams[0].bytes.len(), ended.streams[0].used_a_secret), (1, 0, true), "the dispatcher is told of it, with no byte");
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.effects.iter().all(|e| e == &pack_seat_attach::ATTACHMENT_ROWS) && v.ports.is_empty()), "no verb spends, reaches an effect but its own rows, or calls a port");
    assert!(d.effects.iter().all(|e| !e.guarded), "the pack's one effect is unguarded");
    assert!(d.grant_asked.powers.iter().all(|p| p.as_str().starts_with("seatattach.")), "the pack asks no power of another pack (none of Grant, People or Machine)");
}

/// Sentence 6, its second half as far as this seat goes: detaching ends the try the attachment carries ("seat gone"
/// at the dispatcher's next try), and the detached seat takes no new try and no take. The end of a CARRIED CALL of the
/// harness waits for G34. Also: another person's attachment stands until it is detached, and an Owner detaches it.
#[test]
fn s6_detaching_ends_the_try_the_attachment_carries() {
    let mut vault = installed();
    let agent = vault.let_in_agent("an agent", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let first = the_try(a, 1, 0, vec![wake("waiting", a)]);
    hand(&mut vault, &first);
    // The agent detaches its own seat (an agent's act asks the Owner, who confirms): the carried try is ended.
    let answer = vault.call_as(&agent.key, verbs::DETACH, &AgentArgs { agent: a }, home());
    vault.done_or_confirmed(answer, &verbs::DETACH);
    let row = stored_attachment(&mut vault, a).expect("stored");
    assert!(!row.attached && row.carried.as_ref().is_some_and(|c| c.id == first.id && c.end == Some(HarnessEnd::Failed { word: words::SEAT_GONE })), "{row:?}");
    let gone = hand(&mut vault, &the_try_after(&first));
    assert_eq!((gone.end, gone.undone), (SeatEnd::Failed { word: words::SEAT_GONE }, vec![id("waiting")]), "the dispatcher's next try is told seat gone");
    assert_eq!(hand(&mut vault, &the_try(a, 2, 0, vec![wake("later", a)])).end, SeatEnd::Failed { word: words::AGENT_NOT_NAMED_HERE }, "a detached seat takes no new try");
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &TakeArgs { agent: a, cursor: 0 }, home())).word, words::NOT_ATTACHED);
    // The agent holds no power to attach itself. The Owner attaches again and detaches it.
    assert_eq!(refused(vault.call_as(&agent.key, verbs::ATTACH, &AttachArgs { agent: a, harness: "x".to_string() }, home())).word, Name::new("grant.missing_power"));
    attach(&mut vault, a);
    let detached: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent: a }, home());
    assert_eq!(detached.ended, None, "no try was carried");
    assert!(!stored_attachment(&mut vault, a).expect("stored").attached);
}
