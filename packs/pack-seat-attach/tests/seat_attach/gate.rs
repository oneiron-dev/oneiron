//! Gate calls use the attaching person's or agent's authority. No external identity is assumed.

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, Row, RowKey};
use pack_seat_attach::body::attachment_key;
use pack_seat_attach::forms::*;
use pack_seat_attach::{declaration, keys, kinds, verbs, words};
use proofs_host::{Vault, done, refused};

fn attached(mut vault: Vault) -> (Vault, Id) {
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    assert_eq!(attach(&mut vault, agent).agent, agent);
    (vault, agent)
}

fn attach(vault: &mut Vault, agent: Id) -> Attached {
    vault.owner(verbs::ATTACH, &AttachArgs { agent, harness: "a coding tool".to_string() }, home())
}

fn take(vault: &mut Vault, agent: Id, cursor: u64) -> WakesTaken {
    vault.owner(verbs::TAKE, &TakeArgs { agent, cursor }, home())
}

fn attachment_rows(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    assert!(declaration().kinds.iter().all(|k| [kinds::ATTACHMENT, kinds::ALIVE_LOG].contains(&k.table)), "every table the pack declares is scanned");
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, _)| k.table == kinds::ATTACHMENT || k.table == kinds::ALIVE_LOG).collect()
}

fn stored(vault: &mut Vault, agent: Id) -> AttachmentRow {
    let key = attachment_key(&agent);
    attachment_rows(vault).into_iter().find(|(k, _)| k == &key).unwrap().1.read_in_form().unwrap()
}

#[test]
fn s3_after_a_close_a_reopen_and_a_tick_the_attachment_is_there_on_this_machine_alone_and_the_harness_reads_on_from_its_cursor() {
    let mut vault = dispatch().installed();
    let agent: Id = vault.let_in_agent("an agent", Some(home())).person.into();
    done(vault.set(None, keys::WAKES_PAGE, SettingValue::Int(2)), &Name::new("setting.set"));
    attach(&mut vault, agent);
    let the_try = the_try(agent, 1, ["one", "two", "three"].map(|label| wake(label, agent)).into());
    hand(&mut vault, &the_try);
    let page = take(&mut vault, agent, 0);
    assert_eq!((page.wakes, page.cursor), (vec![id("one"), id("two")], 2), "one page of two");
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    assert!(stored(&mut vault, agent).attached);
    let rest = take(&mut vault, agent, page.cursor);
    assert_eq!((rest.wakes, rest.cursor), (vec![id("three")], 3), "read on from the cursor: the third wake alone");
    assert!(take(&mut vault, agent, rest.cursor).wakes.is_empty());
    let mut second = vault.pair_a_second_machine();
    vault.exchange_with(&mut second);
    assert!(!attachment_rows(&mut vault).is_empty(), "this machine keeps it");
    let rows = second.stored_rows();
    second.reopen();
    let person = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, agent);
    assert!(rows.iter().any(|(k, _)| k == &person), "the exchange carried the agent's person row to the second machine");
    assert!(!rows.iter().any(|(k, _)| k.table == kinds::ATTACHMENT || k.table == kinds::ALIVE_LOG));
}

#[test]
fn s5_a_member_who_does_not_hold_the_agent_can_neither_attach_nor_take_and_another_agents_harness_takes_none() {
    let mut vault = dispatch().installed();
    let agent = vault.let_in_agent("an agent", Some(home()));
    let other = vault.let_in_agent("another agent", Some(home()));
    let member = vault.let_in("a member", Some(home()));
    let a: Id = agent.person.into();
    let mut args = AttachArgs { agent: a, harness: "member's tool".into() };
    let word = refused(vault.call_as(&member.key, verbs::ATTACH, &args, home())).word;
    assert_eq!(word, Name::new("grant.missing_power"));
    attach(&mut vault, a);
    let run = the_try(a, 1, vec![wake("private", a)]);
    hand(&mut vault, &run);

    let take = TakeArgs { agent: a, cursor: 0 };
    for key in [member.key, other.key] {
        let denied = vault.call_as(&key, verbs::TAKE, &take, home());
        assert_eq!(refused(denied).word, words::NOT_ATTACHED);
    }
    let before = attachment_rows(&mut vault);
    let ack = AckArgs { agent: a, run: run.id, wakes: vec![id("private")] };
    assert_eq!(refused(vault.call_as(&other.key, verbs::ACK, &ack, home())).word, words::NOT_ATTACHED);
    assert!(vault.open_asks().is_empty());
    assert_eq!(attachment_rows(&mut vault), before);
    let elsewhere = core_pack_api::rows::scope::Place::whole_world(id("elsewhere"));
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &take, elsewhere)).word, words::NOT_ATTACHED);
    let own: WakesTaken = vault.done_by(Some(agent.key), verbs::TAKE, &take, home());
    assert_eq!(own.wakes, [id("private")]);

    args.agent = vault.let_in_agent("unseen", Some(home())).person.into();
    vault.give(Holder::person(member.person), None, &[verbs::ATTACH], Reach::At(home()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::ATTACH, &args, home())).word, words::NO_SUCH_AGENT);
}

#[test]
fn seatattach_attach_refuses_human_person_and_admits_live_agent() {
    let mut vault = dispatch().installed();
    let human = vault.let_in("human", Some(home())).person.into();
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    let removed = vault.let_in_agent("removed agent", Some(home()));
    vault.remove_person(removed.person);
    let owner = vault.owner_person().into();
    for agent in [human, owner, removed.person.into(), id("unknown")] {
        let args = AttachArgs { agent, harness: "tool".into() };
        assert_eq!(refused(vault.owner_answer(verbs::ATTACH, &args, home())).word, words::NO_SUCH_AGENT);
        assert!(attachment_rows(&mut vault).is_empty());
    }
    let attached = attach(&mut vault, agent);
    assert_eq!(attached.agent, agent);
    let row = stored(&mut vault, agent);
    assert!(row.attached);
    assert_eq!((row.agent, row.by), (agent, owner));
}

fn stream(label: &'static str, bytes: &[u8], used_a_secret: bool) -> StreamLeft {
    StreamLeft { label: Name::new(label), bytes: bytes.to_vec(), used_a_secret }
}

fn result(v: &mut Vault, run: &SeatRun, streams: Vec<StreamLeft>) -> Vec<StreamLeft> {
    let args = ResultArgs { agent: run.agent, run: run.id, end: HarnessEnd::Ended, streams };
    let taken: ResultTaken = v.owner(verbs::RESULT, &args, home());
    assert!(taken.first);
    args.streams
}

fn detach(v: &mut Vault, agent: Id) -> Detached {
    v.owner(verbs::DETACH, &AgentArgs { agent }, home())
}

#[test]
fn a_detached_result_replays_from_a_blob_until_its_replacement() {
    let (mut vault, agent) = attached(dispatch().installed());
    let first = the_try(agent, 1, vec![wake("pending", agent)]);
    hand(&mut vault, &first);
    let content = b"contents of the unanswered stream";
    let streams = result(&mut vault, &first, vec![
        stream("tool.report", content, true), stream("tool.empty", &[], false),
    ]);
    let hash = BlobHash::of(content);
    let marks = stored(&mut vault, agent).carried.unwrap().streams;
    assert_eq!((marks[0].blob, marks[0].byte_len), (Some(hash), content.len() as u64));
    assert_eq!((marks[1].blob, marks[1].byte_len), (None, 0));
    detach(&mut vault, agent);
    let holder = format!("{} ({})", kinds::ATTACHMENT, hash.to_hex());
    assert_eq!(vault.large_bytes_holding(content), [holder]);
    vault.reopen();
    let replay = again(&first);
    let ended = hand(&mut vault, &replay);
    assert_eq!(ended.streams, streams);
    assert_eq!(ended.undone, [id("pending")]);
    for (_, row) in attachment_rows(&mut vault) {
        assert!(!row.body.windows(content.len()).any(|w| w == content));
    }
    assert_eq!(hand(&mut vault, &replay), ended);
    attach(&mut vault, agent);
    let next = the_try(agent, 2, vec![]);
    hand(&mut vault, &next);
    detach(&mut vault, agent);
    hand(&mut vault, &again(&next));
    assert!(vault.large_bytes_holding(content).is_empty());
}

#[test]
fn s7_what_a_harness_returns_keeps_no_byte_in_the_packs_rows_and_the_pack_spends_and_deletes_nothing() {
    let (mut vault, agent) = attached(dispatch().installed());
    let first = the_try(agent, 1, vec![wake("asked", agent)]);
    hand(&mut vault, &first);
    let streams = result(&mut vault, &first, vec![
        stream("seatattach.harness_label", b"the harness's plain answer", false),
        stream("seatattach.harness_label", b"bytes-of-a-stream-that-used-a-secret-3c9e", true),
    ]);
    let rows = vault.stored_rows();
    vault.reopen();
    for s in &streams {
        assert!(!rows.iter().any(|(_, row)| row.body.windows(s.bytes.len()).any(|w| w == s.bytes)));
    }
    assert_eq!(hand(&mut vault, &again(&first)).streams, streams);
    let d = declaration();
    for v in d.verbs {
        assert!(v.money.is_none() && v.ports.is_empty());
        assert!(v.effects.iter().all(|e| *e == pack_seat_attach::ATTACHMENT_ROWS));
    }
    assert!(d.effects.iter().all(|e| !e.guarded));
    assert!(d.grant_asked.powers.iter().all(|p| p.as_str().starts_with("seatattach.")));
}

// Only child scenarios install the inbox read. A port-only dispatcher
// supplies no retirement evidence and needs no inbox power.
fn with_children() -> Vault {
    let mut peer = dispatch();
    peer.declaration.verbs.push(core_pack_api::VerbDecl::read(
        INBOX, Name::new("dispatch.form.inbox"), Name::new("dispatch.form.inbox_shown"),
    ));
    peer.declaration.verbs.push(core_pack_api::VerbDecl::read(
        FORKS, Name::new("dispatch.form.forks_list_args"), Name::new("dispatch.form.forks_listed"),
    ));
    peer.installed()
}

/// A vault whose dispatcher shows an inbox, and that inbox: a firing's wake is put into it by hand.
fn with_firings() -> (Vault, Inbox) {
    let mut peer = dispatch();
    let inbox = peer.inbox_kept();
    for (verb, asked, answered) in [
        (INBOX, "dispatch.form.inbox", "dispatch.form.inbox_shown"),
        (FORKS, "dispatch.form.forks_list_args", "dispatch.form.forks_listed"),
    ] {
        let read = core_pack_api::VerbDecl::read(verb, Name::new(asked), Name::new(answered));
        peer.declaration.verbs.push(read);
    }
    (peer.installed(), inbox)
}

fn queued(vault: &mut Vault, agent: Id, n: u64) -> SeatRun {
    queued_as(vault, agent, n, None)
}

fn queued_as(vault: &mut Vault, agent: Id, n: u64, fork_spec: Option<ForkSpec>) -> SeatRun {
    let mut request = the_try(agent, n, Vec::new());
    let child = request.id;
    request.run = RunRef::Child { asker: agent, child };
    request.child = Some(ChildStart {
        definition: id("definition"),
        version: 1,
        need: Name::new("review"),
        prompt: RowKey::by_id(Name::new("memory.entity"), id("prompt")),
        narrowing: None,
        parent: None,
        fork_spec,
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
        let (mut vault, agent) = attached(with_children());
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
        let a = stored(&mut vault, agent);
        assert_eq!(a.carried.map(|c| c.id), ack.then_some(run));
    }
}

fn cancel(vault: &mut Vault, run: &SeatRun) -> Cancelled {
    let (agent, run, reason) = (run.agent, run.id, "the owner stopped it".to_owned());
    vault.owner(verbs::CANCEL, &CancelArgs { agent, run, reason }, home())
}

const STOPPED: SeatEnd = SeatEnd::Failed { word: words::CANCELLED };

#[test]
fn a_cancel_ends_the_carried_try_once_and_its_harness_hears_it() {
    let (mut vault, agent) = attached(with_children());
    let first = the_try(agent, 1, vec![wake("work", agent)]);
    hand(&mut vault, &first);
    let heard = |vault: &mut Vault, run| -> Alive {
        vault.owner(verbs::ALIVE, &AliveArgs { agent, run }, home())
    };
    assert_eq!(heard(&mut vault, first.id).stop_rev, 0);
    let run = first.id;
    assert_eq!(cancel(&mut vault, &first), Cancelled { run, first: true, stop_rev: 1 });
    let alive = heard(&mut vault, run);
    assert!(alive.result);
    assert_eq!(alive.stop_rev, 1);
    assert_eq!(take(&mut vault, agent, 0).run, None, "a stopped try is offered no more");
    assert_eq!(cancel(&mut vault, &first), Cancelled { run, first: false, stop_rev: 1 });
    let late = ResultArgs { agent, run, end: HarnessEnd::Ended, streams: vec![] };
    let late: ResultTaken = vault.owner(verbs::RESULT, &late, home());
    assert!(!late.first, "a late result changes nothing");
    let ended = hand(&mut vault, &again(&first));
    assert_eq!((ended.end, ended.undone), (STOPPED, vec![id("work")]));
    assert_eq!(cancel(&mut vault, &first), Cancelled { run, first: false, stop_rev: 1 });
    // The seat is free, and a try that ended by itself keeps its end.
    let next = the_try(agent, 2, vec![]);
    hand(&mut vault, &next);
    result(&mut vault, &next, vec![]);
    assert_eq!(cancel(&mut vault, &next), Cancelled { run: next.id, first: false, stop_rev: 0 });
    assert_eq!(hand(&mut vault, &again(&next)).end, SeatEnd::Ended);
}

#[test]
fn a_cancel_is_the_agents_its_attachers_or_an_owners_and_names_the_carried_try() {
    let mut vault = dispatch().installed();
    let agent = vault.let_in_agent("agent", Some(home()));
    let other = vault.let_in_agent("another", Some(home()));
    let a: Id = agent.person.into();
    attach(&mut vault, a);
    let run = the_try(a, 1, vec![]);
    hand(&mut vault, &run);
    let args = |run, reason: &str| CancelArgs { agent: a, run, reason: reason.into() };
    let before = attachment_rows(&mut vault);
    let denied = vault.call_as(&other.key, verbs::CANCEL, &args(run.id, ""), home());
    assert!([words::NOT_ATTACHED, Name::new("grant.missing_power")].contains(&refused(denied).word));
    let unknown = vault.owner_answer(verbs::CANCEL, &args(id("none"), ""), home());
    assert_eq!(refused(unknown).word, words::NOT_THIS_TRY);
    let long = vault.owner_answer(verbs::CANCEL, &args(run.id, &"x".repeat(201)), home());
    assert_eq!(refused(long).word, words::REASON_TOO_LONG);
    assert_eq!(attachment_rows(&mut vault), before);
    let own: Cancelled = vault.done_by(Some(agent.key), verbs::CANCEL, &args(run.id, ""), home());
    assert!(own.first);
}

/// A child pulled from the inbox is the fork its start said, and a cancel ends it as any try.
#[test]
fn a_shadow_clones_spec_is_kept_with_the_carried_try_and_shown_to_its_harness() {
    let want = HarnessWant {
        model: Some("muse-ember-1.1".into()),
        harness: None,
        effort: Some(CareEffort::Max),
    };
    let spec = ForkSpec::shadow_clone(id("attempt"), None, want);
    let (mut vault, agent) = attached(with_children());
    let child = queued_as(&mut vault, agent, 1, Some(spec.clone()));
    let page = take(&mut vault, agent, 0);
    assert_eq!((page.run, page.fork_spec.as_ref()), (Some(child.id), Some(&spec)));
    let args = AckArgs { agent, run: child.id, wakes: page.wakes };
    let _: Acked = vault.owner(verbs::ACK, &args, home());
    let carried = stored(&mut vault, agent).carried.unwrap();
    assert_eq!(carried.fork_spec.as_ref(), Some(&spec));
    assert_eq!(carried.lane_key.unwrap().lane, LaneId::Child(child.id));
    assert!(cancel(&mut vault, &child).first);
    let carried = stored(&mut vault, agent).carried.unwrap();
    assert_eq!((carried.stop_rev, carried.stop_reason.as_deref()), (1, Some("the owner stopped it")));
    assert_eq!(hand(&mut vault, &child).end, STOPPED);
}

#[test]
fn reattach_by_same_person_still_offers_pending_child_wakes() {
    let mut vault = with_children();
    let caller = vault.let_in_agent("agent", Some(home()));
    let agent = caller.person.into();
    let attached = attach(&mut vault, agent);
    let pending = queued(&mut vault, agent, 1);
    assert!(attach(&mut vault, agent).at > attached.at);
    let request = TakeArgs { agent, cursor: 0 };
    let denied = refused(vault.call_as(&caller.key, verbs::TAKE, &request, home()));
    assert_eq!(denied.word, Name::new("grant.missing_power"));
    assert!(denied.why.contains(INBOX.as_str()));
    let page = take(&mut vault, agent, 0);
    assert_eq!(page.run, Some(pending.id));
    assert_eq!(page.wakes, [pending.wakes[0].wake]);
}

#[test]
fn ended_or_detached_child_does_not_block_reattach_or_ended_kept_one() {
    let mut vault = with_children();
    vault.put_setting(keys::ENDED_KEPT, SettingValue::Int(1));
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    attach(&mut vault, agent);
    for (n, before) in [(1, true), (2, false)] {
        let child = queued(&mut vault, agent, n);
        let page = take(&mut vault, agent, 0);
        assert_eq!(page.run, Some(child.id));
        let streams = result(&mut vault, &child, vec![stream("tool.report", b"child's private output", true)]);
        if before {
            attach(&mut vault, agent);
            let row = stored(&mut vault, agent);
            assert!(row.carried.is_none());
            assert_eq!(row.unanswered.len(), 1);
            assert!(row.unanswered[0].child);
            assert_eq!(take(&mut vault, agent, 0).run, None);
        }
        let heard = hand(&mut vault, &child);
        assert_eq!(heard.end, SeatEnd::Ended);
        assert_eq!(heard.streams, streams);
        assert_eq!(heard.undone, page.wakes);
        attach(&mut vault, agent);
        let row = stored(&mut vault, agent);
        assert!(row.carried.is_none() && row.unanswered.is_empty());
        assert_eq!(row.handed, n);
    }
    let interrupted = queued(&mut vault, agent, 3);
    assert_eq!(take(&mut vault, agent, 2).run, Some(interrupted.id));
    let detached = detach(&mut vault, agent);
    assert_eq!(detached.ended, Some(interrupted.id));
    let heard = hand(&mut vault, &interrupted);
    assert_eq!(heard.end, SeatEnd::Failed { word: words::SEAT_GONE });
    attach(&mut vault, agent);
    assert!(stored(&mut vault, agent).unanswered.is_empty());
    let next = queued(&mut vault, agent, 4);
    assert_eq!(take(&mut vault, agent, 3).run, Some(next.id));
}

#[test]
fn wood_clone_lead_self_attaches_at_project_without_person_row_in_project_view() {
    let mut vault = dispatch().installed();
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
    let request = the_try(agent, 1, vec![wake("work", agent)]);
    let _: SeatEnded = vault.owner(TRY, &request, at);
    let take = TakeArgs { agent, cursor: 0 };
    let page: WakesTaken = vault.done_by(Some(lead.key), verbs::TAKE, &take, at);
    assert_eq!(page.wakes, [id("work")]);
}

/// A long while after anything a test's vault does by itself.
fn later(attached: &Attached, n: u64) -> Moment {
    Moment(attached.at.0 + 1_000_000_000 + n)
}

/// What a job's firing leaves in the inbox is carried like a spawned child, but nobody hears its end: the seat closes
/// it with its result and keeps no end of it, and the wake that stays in the inbox is offered no more.
#[test]
fn a_scheduled_occurrence_is_carried_once_and_closed_by_its_result() {
    let (mut vault, inbox) = with_firings();
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    let attached = attach(&mut vault, agent);
    assert_eq!(take(&mut vault, agent, 0).run, None);
    let (work, wake) = fire(&inbox, agent, "first", later(&attached, 1));
    let page = take(&mut vault, agent, 0);
    assert_eq!((page.run, page.wakes.as_slice(), page.cursor), (Some(work), &[wake][..], 1));
    assert_eq!(page.fork_spec, Some(ForkSpec::occurrence(wake, HarnessWant::default())));
    assert!(stored(&mut vault, agent).carried.is_none(), "a take writes nothing");
    let alive: Alive = vault.owner(verbs::ALIVE, &AliveArgs { agent, run: work }, home());
    assert_eq!((alive.run, alive.result, alive.stop_rev), (work, false, 0));
    let acked: Acked = vault.owner(verbs::ACK, &AckArgs { agent, run: work, wakes: page.wakes }, home());
    assert_eq!((acked.marked, acked.taken), (1, 1));
    let carried = stored(&mut vault, agent).carried.unwrap();
    assert_eq!((carried.id, carried.run.clone(), carried.occurrence), (work, None, Some(later(&attached, 1))));
    assert!(matches!(carried.lane_key.unwrap().lane, LaneId::Fork(_)));

    // A second firing waits while the first is carried.
    let (next, next_wake) = fire(&inbox, agent, "second", later(&attached, 2));
    assert_eq!(take(&mut vault, agent, 0).run, Some(work));

    let report = stream("wood_clone.report", b"what the occurrence did", false);
    let args = ResultArgs { agent, run: work, end: HarnessEnd::Ended, streams: vec![report] };
    let taken: ResultTaken = vault.owner(verbs::RESULT, &args, home());
    assert!(taken.first);
    let row = stored(&mut vault, agent);
    assert!(row.carried.is_none() && row.ended.is_none() && row.unanswered.is_empty());
    assert_eq!((row.handed, row.occurrences_to), (1, Some(InboxPlace { at: later(&attached, 1), wake })));
    let rows = attachment_rows(&mut vault);
    assert_eq!(rows.len(), 1, "the heartbeat's record went with the try");
    assert_eq!(inbox.lock().unwrap().len(), 2, "its wake stands in the inbox as before");

    let alive = vault.owner_answer(verbs::ALIVE, &AliveArgs { agent, run: work }, home());
    assert_eq!(refused(alive).word, words::NOT_THIS_TRY);
    let page = take(&mut vault, agent, 1);
    assert_eq!((page.run, page.wakes.as_slice(), page.cursor), (Some(next), &[next_wake][..], 2));
    // The same after the attachment is made again by the same person.
    attach(&mut vault, agent);
    assert_eq!(take(&mut vault, agent, 1).run, Some(next));
}

#[test]
fn an_occurrence_waits_its_turn_with_the_children_and_ends_by_a_cancel_or_a_detach_too() {
    let (mut vault, inbox) = with_firings();
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    let attached = attach(&mut vault, agent);
    // The oldest first, whichever it is: a child spawned before the firing.
    let child = queued(&mut vault, agent, 1);
    let (first, first_wake) = fire(&inbox, agent, "first", later(&attached, 1));
    assert_eq!(take(&mut vault, agent, 0).run, Some(child.id));
    result(&mut vault, &child, vec![]);
    assert_eq!(take(&mut vault, agent, 0).run, None, "the child's end waits to be heard");
    assert_eq!(hand(&mut vault, &child).end, SeatEnd::Ended);
    assert_eq!(take(&mut vault, agent, 1).run, Some(first));

    // A cancel ends it at once, and its harness hears that there is no such try.
    let ack = AckArgs { agent, run: first, wakes: vec![first_wake] };
    let _: Acked = vault.owner(verbs::ACK, &ack, home());
    let stop = CancelArgs { agent, run: first, reason: "the owner stopped it".into() };
    let stopped: Cancelled = vault.owner(verbs::CANCEL, &stop, home());
    assert_eq!(stopped, Cancelled { run: first, first: true, stop_rev: 1 });
    let alive = vault.owner_answer(verbs::ALIVE, &AliveArgs { agent, run: first }, home());
    assert_eq!(refused(alive).word, words::NOT_THIS_TRY);
    let row = stored(&mut vault, agent);
    assert!(row.carried.is_none() && row.unanswered.is_empty());
    assert_eq!(take(&mut vault, agent, 2).run, None);

    // A detach ends the next one, and the attachment made after it starts from its own moment.
    let (second, second_wake) = fire(&inbox, agent, "second", later(&attached, 2));
    let ack = AckArgs { agent, run: second, wakes: vec![second_wake] };
    let _: Acked = vault.owner(verbs::ACK, &ack, home());
    assert_eq!(detach(&mut vault, agent).ended, Some(second));
    let row = stored(&mut vault, agent);
    assert!(row.carried.is_none() && row.unanswered.is_empty());
    assert_eq!(row.occurrences_to, Some(InboxPlace { at: later(&attached, 2), wake: second_wake }));
    let again = attach(&mut vault, agent);
    assert_eq!(take(&mut vault, agent, 3).run, None);
    let (third, _) = fire(&inbox, agent, "third", later(&again, 3));
    assert_eq!(take(&mut vault, agent, 3).run, Some(third));
}

#[test]
fn a_firing_of_before_the_attachment_and_a_wake_that_names_no_work_are_not_carried() {
    let (mut vault, inbox) = with_firings();
    let agent = vault.let_in_agent("agent", Some(home())).person.into();
    vault.tick_after(10);
    let attached = attach(&mut vault, agent);
    fire(&inbox, agent, "early", Moment(attached.at.0 - 1));
    assert_eq!(take(&mut vault, agent, 0).run, None);
    // Whoever may wake the agent writes the cause: one with no work's id in it refuses the harness nothing.
    fire(&inbox, agent, "broken", later(&attached, 1));
    inbox.lock().unwrap().last_mut().unwrap().1.cause.row.key = b"no id".to_vec();
    assert_eq!(take(&mut vault, agent, 0).run, None);
    let (work, _) = fire(&inbox, agent, "whole", later(&attached, 2));
    assert_eq!(take(&mut vault, agent, 0).run, Some(work));
}
