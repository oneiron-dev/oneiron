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
