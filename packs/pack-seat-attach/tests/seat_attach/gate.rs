//! The sentences of the gate (the brief, part 6), each a door through the base host, named as its sentence. The
//! "harness" of every test is the attaching person's (or the agent's) own calls of take, ack and result: no proof of
//! a harness's identity is claimed (SEAT-1), and no harness's call of another verb is carried (G34). A door that
//! hands a try twice runs under `OutsidePark::StaysLiveUnderTheTryLease` and stays NOT PASSED (SEAT-PARK) until
//! `agent-dispatch` lands that behaviour; the doors named `..._against_the_names_as_published_...` run as published.

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::store::{Row, RowKey};
use pack_seat_attach::body::attachment_key;
use pack_seat_attach::forms::*;
use pack_seat_attach::{declaration, keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

const LIVE: OutsidePark = OutsidePark::StaysLiveUnderTheTryLease;

fn attach(vault: &mut Vault, agent: Id) -> Attached {
    vault.owner(verbs::ATTACH, &AttachArgs { agent, harness: "a coding tool".to_string() }, home())
}

fn take(vault: &mut Vault, agent: Id, cursor: u64) -> WakesTaken {
    vault.owner(verbs::TAKE, &TakeArgs { agent, cursor }, home())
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
    // Another agent's ack is refused immediately at pre-judgement (`select_power`) with no ask.
    let before = attachment_rows(&mut vault);
    let ack_args = AckArgs { agent: a, run: the_try(a, 1, 0, Vec::new()).id, wakes: vec![id("private")] };
    let answer = vault.call_as(&other.key, verbs::ACK, &ack_args, home());
    assert_eq!(
        refused(answer).word,
        words::NOT_ATTACHED,
        "another agent's ack is refused immediately"
    );
    assert!(vault.open_asks().is_empty(), "another agent's ack opens no Check-in ask");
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

#[test]
fn seatattach_attach_refuses_human_person_and_accepts_live_agent() {
    let mut vault = installed(LIVE);
    let human = vault.let_in("human", Some(home()));
    let args = AttachArgs {
        agent: human.person.into(),
        harness: "a tool".into(),
    };
    let rejected = vault.owner_answer(verbs::ATTACH, &args, home());
    assert_eq!(refused(rejected).word, words::NO_SUCH_AGENT);

    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    assert_eq!(attach(&mut vault, agent).agent, agent);
    let first = the_try(agent, 1, 0, vec![wake("pending", agent)]);
    hand(&mut vault, &first);
    let content = b"contents of the unanswered stream";
    let streams = vec![
        StreamLeft {
            label: Name::new("tool.report"),
            bytes: content.to_vec(),
            used_a_secret: true,
        },
        StreamLeft {
            label: Name::new("tool.empty"),
            bytes: vec![],
            used_a_secret: false,
        },
    ];
    let result = ResultArgs {
        agent,
        run: first.id,
        end: HarnessEnd::Ended,
        streams,
    };
    let taken: ResultTaken = vault.owner(verbs::RESULT, &result, home());
    assert!(taken.first);
    let hash = core_pack_api::rows::store::BlobHash::of(content);
    let marks = carried(&mut vault, agent).streams;
    assert_eq!(
        (marks[0].blob, marks[0].byte_len),
        (Some(hash), content.len() as u64)
    );
    assert_eq!((marks[1].blob, marks[1].byte_len), (None, 0));
    // A detach moves the result to unanswered. A later hand-over keeps it for replay.
    let _: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent }, home());
    assert_eq!(
        vault.large_bytes_holding(content),
        vec![format!("{} ({})", kinds::ATTACHMENT, hash.to_hex())]
    );
    vault.reopen();
    let again = the_try_after(&first);
    let ended = hand(&mut vault, &again);
    assert_eq!(ended.streams, result.streams);
    assert_eq!(ended.undone, vec![id("pending")]);
    for (_, row) in attachment_rows(&mut vault) {
        assert!(!row.body.windows(content.len()).any(|w| w == content));
    }
    assert_eq!(hand(&mut vault, &again), ended);
    attach(&mut vault, agent);
    let next = the_try(agent, 2, 0, vec![]);
    hand(&mut vault, &next);
    let _: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent }, home());
    hand(&mut vault, &the_try_after(&next));
    assert!(vault.large_bytes_holding(content).is_empty());
}

#[test]
fn seatattach_attach_refuses_human_person_and_admits_live_agent() {
    let mut vault = installed(LIVE);
    let human: Id = vault.let_in("a human", Some(home())).person.into();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    let removed = vault.let_in_agent("a removed agent", Some(home()));
    vault.remove_person(removed.person);
    let removed_id: Id = removed.person.into();
    let owner: Id = vault.owner_person().into();

    for (label, target) in [
        ("human person", human),
        ("Owner person", owner),
        ("removed agent", removed_id),
        ("unknown id", id("no such agent")),
    ] {
        let answer = vault.owner_answer(
            verbs::ATTACH,
            &AttachArgs {
                agent: target,
                harness: "a coding tool".to_string(),
            },
            home(),
        );
        assert_eq!(
            refused(answer).word,
            words::NO_SUCH_AGENT,
            "attaching to {label} must refuse with NO_SUCH_AGENT"
        );
        assert!(
            attachment_rows(&mut vault).is_empty(),
            "refused attach for {label} must write no attachment row"
        );
    }

    let attached = attach(&mut vault, agent);
    assert_eq!(attached.agent, agent);
    let stored = stored_attachment(&mut vault, agent)
        .expect("attaching a live agent writes its attachment row");
    assert!(stored.attached);
    assert_eq!(stored.agent, agent);
    assert_eq!(stored.by, owner);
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
    let marks: Vec<_> = ended
        .streams
        .iter()
        .map(|s| (s.bytes.as_slice(), s.used_a_secret))
        .collect();
    assert_eq!(
        marks,
        vec![
            (b"the harness's plain answer".as_slice(), false),
            (marker.as_slice(), true),
        ]
    );
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.effects.iter().all(|e| e == &pack_seat_attach::ATTACHMENT_ROWS) && v.ports.is_empty()), "no verb spends, reaches an effect but its own rows, or calls a port");
    assert!(d.effects.iter().all(|e| !e.guarded), "the pack's one effect is unguarded");
    assert!(d.grant_asked.powers.iter().all(|p| p.as_str().starts_with("seatattach.")), "the pack asks no power of another pack (none of Grant, People or Machine)");
}

/// Hand the first try to the seat and return its next request with the parked clock.
fn queued(vault: &mut Vault, agent: Id, n: u64) -> SeatRun {
    let mut request = the_try(agent, n, 0, Vec::new());
    let child = request.id;
    request.run = RunRef::Child { asker: agent, child };
    request.child = Some(ChildStart {
        definition: id("definition"),
        version: 1,
        need: Name::new("review"),
        prompt: RowKey::by_id(Name::new("memory.entity"), id("prompt")),
        narrowing: None,
        parent: None,
    });
    request.wakes.push(WakeCarried {
        wake: id(&format!("spawn {n}")),
        cause: Cause {
            kind: Name::new("dispatch.spawn"),
            row: RowKey::by_id(Name::new("dispatch.child"), child),
        },
        class: MessageClass::FollowUp,
        caused_by: agent,
    });
    let answer = hand(vault, &request);
    let SeatEnd::Parked { left, .. } = answer.end else {
        panic!("expected a parked child, got {answer:?}");
    };
    request.landed = 1;
    request.left = Some(left);
    request
}

#[test]
fn queued_child_waits_past_lease_while_carried_child_stays_alive() {
    let lease = pack_seat_attach::declaration::LEASE_MS as u64;
    for ack in [false, true] {
        let mut vault = with_children(LIVE);
        let agent = vault.let_in_agent("agent", Some(home())).person.into();
        attach(&mut vault, agent);
        let first = queued(&mut vault, agent, 1);
        let second = queued(&mut vault, agent, 2);
        let page = take(&mut vault, agent, 0);
        let run = first.id;
        assert_eq!(page.run, Some(run));
        if ack {
            let args = AckArgs { agent, run, wakes: page.wakes };
            let acked: Acked = vault.owner(verbs::ACK, &args, home());
            assert_eq!(acked.marked, 1);
        }
        vault.tick_after(lease * 3 / 4);
        let alive: Alive = vault.owner(verbs::ALIVE, &AliveArgs { agent, run }, home());
        assert!(!alive.result);
        vault.tick_after(lease / 2);
        assert_eq!(hand(&mut vault, &second).end, SeatEnd::GaveBack, "ack={ack}");
        assert!(matches!(hand(&mut vault, &first).end, SeatEnd::Parked { .. }));
        let a = stored_attachment(&mut vault, agent).unwrap();
        assert_eq!(a.carried.map(|c| c.id), ack.then_some(run));
    }
}

#[test]
fn reattach_by_same_person_still_offers_pending_child_wakes() {
    let mut vault = with_children(LIVE);
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    let attached = attach(&mut vault, agent);
    let pending = queued(&mut vault, agent, 1);
    assert!(attach(&mut vault, agent).at > attached.at);
    let page = take(&mut vault, agent, 0);
    assert_eq!(page.run, Some(pending.id));
    assert_eq!(page.wakes, [pending.wakes[0].wake]);
}

#[test]
fn ended_or_detached_child_does_not_block_reattach_or_ended_kept_one() {
    let mut vault = with_children(LIVE);
    vault.put_setting(keys::ENDED_KEPT, SettingValue::Int(1));
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    attach(&mut vault, agent);
    for (n, before) in [(1, true), (2, false)] {
        let child = queued(&mut vault, agent, n);
        let page = take(&mut vault, agent, 0);
        assert_eq!(page.run, Some(child.id));
        let result = ResultArgs {
            agent,
            run: child.id,
            end: HarnessEnd::Ended,
            streams: vec![StreamLeft {
                label: Name::new("tool.report"),
                bytes: b"child's private output".to_vec(),
                used_a_secret: true,
            }],
        };
        let taken: ResultTaken = vault.owner(verbs::RESULT, &result, home());
        assert!(taken.first);
        if before {
            attach(&mut vault, agent);
            let row = stored_attachment(&mut vault, agent).unwrap();
            assert!(row.carried.is_none());
            assert_eq!(row.unanswered.len(), 1);
            assert!(row.unanswered[0].child);
            assert_eq!(take(&mut vault, agent, 0).run, None);
        }
        let heard = hand(&mut vault, &child);
        assert_eq!(heard.end, SeatEnd::Ended);
        assert_eq!(heard.streams, result.streams);
        assert_eq!(heard.undone, page.wakes);
        attach(&mut vault, agent);
        let row = stored_attachment(&mut vault, agent).unwrap();
        assert!(row.carried.is_none() && row.unanswered.is_empty());
        assert_eq!(row.handed, n);
    }
    let interrupted = queued(&mut vault, agent, 3);
    assert_eq!(take(&mut vault, agent, 2).run, Some(interrupted.id));
    let detached: Detached = vault.owner(verbs::DETACH, &AgentArgs { agent }, home());
    assert_eq!(detached.ended, Some(interrupted.id));
    let heard = hand(&mut vault, &interrupted);
    assert_eq!(heard.end, SeatEnd::Failed { word: words::SEAT_GONE });
    attach(&mut vault, agent);
    assert!(stored_attachment(&mut vault, agent).unwrap().unanswered.is_empty());
    let next = queued(&mut vault, agent, 4);
    assert_eq!(take(&mut vault, agent, 3).run, Some(next.id));
}

#[test]
fn wood_clone_lead_self_attaches_at_project_without_person_row_in_project_view() {
    let mut vault = installed(LIVE);
    let at = vault.start_project("A", home().world);
    let lead = vault.let_in_agent("Lead", Some(at));
    let member = vault.let_in("Member", Some(at));
    vault.name_agent(lead.person);
    for person in [lead.person, member.person] {
        vault.give(
            Holder::person(person),
            None,
            &[verbs::ATTACH],
            Reach::At(at),
        );
    }
    let agent = lead.person.0;
    let args = AttachArgs {
        agent,
        harness: "project harness".into(),
    };
    let probe = vault.call_as(&member.key, verbs::ATTACH, &args, at);
    assert_eq!(refused(probe).word, words::NO_SUCH_AGENT);
    let attached: Attached = vault.done_by(Some(lead.key), verbs::ATTACH, &args, at);
    assert_eq!(attached.agent, agent);
    let request = the_try(agent, 1, 0, vec![wake("work", agent)]);
    let _: SeatEnded = vault.owner(TRY, &request, at);
    let take = TakeArgs { agent, cursor: 0 };
    let page: WakesTaken = vault.done_by(Some(lead.key), verbs::TAKE, &take, at);
    assert_eq!(page.wakes, [id("work")]);
}
