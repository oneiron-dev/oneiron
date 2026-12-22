//! What a seat's order ends with: its measured cost, one result, and one telling of it to the lead.

mod laboratory;
#[path = "laboratory/seats.rs"]
mod seats;

use core_gate::Gate;
use core_gate::core_body::part_b::{grant, line};
use core_gate::meter::{Admission, End as MeterEnd, Mode, Quote};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt, Times};
use core_grant::fold::TakeBack;
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Moment;
use core_secret::Keystore;
use laboratory::{Before, bytes, end, frame, id, key_of};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, jobs, kinds, verbs, words};
use pack_talk::{self as talk, forms as turn};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{LetIn, decode, done, refused};
use seats::*;
use std::sync::Arc;

/// The machine and the lead with the powers of a result, and the carrier with those of its delivery alone.
fn results() -> Seats {
    let mut s = Seats::open();
    powers_of_results(&mut s);
    s
}

fn powers_of_results(s: &mut Seats) {
    let machine = s.v.this_machine();
    s.may(machine, &[verbs::RESULT_OBSERVE, verbs::RESULT_FINISH]);
    let lead = [verbs::RESULT_READ, talk::powers::READ];
    s.may(Holder::person(s.lead.person), &lead);
    let carrier = [
        verbs::RESULT_DELIVERY,
        verbs::RESULT_RECONCILE,
        talk::powers::JOB_END,
    ];
    s.may(Holder::person(s.carrier.person), &carrier);
}

/// What the machine saw of attempt one, which ended so and left these files.
fn evidence(s: &mut Seats, job: &Job, order: Id, end: End, files: &[(&str, &[u8])]) -> EndEvidence {
    s.v.machine.later(end.occupied_ms);
    let seen = s.seen(order);
    let (placed, start) = (&seen.placements[0].1, seen.attempts[0].1.started_at);
    let outputs = s
        .scope
        .ended(placed.machine, placed.key, end.clone(), files);
    EndEvidence {
        attempt: AttemptRef { order, n: 1 },
        key: placed.key,
        machine: placed.machine,
        devices: placed.devices.clone(),
        start,
        empty: Moment(start.0 + end.occupied_ms),
        end,
        evidence: id("what the machine measured"),
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs,
        charge: None,
    }
}

fn observed(s: &mut Seats, evidence: &EndEvidence) -> Cost {
    decode(
        &done(
            s.machine(verbs::RESULT_OBSERVE, evidence),
            &verbs::RESULT_OBSERVE,
        )
        .0,
    )
}

fn finish(s: &mut Seats, order: Id, last: Option<u16>, verdict: &str) -> CallAnswer {
    let verdict = verdict.into();
    s.machine(
        verbs::RESULT_FINISH,
        &Finish {
            order,
            last,
            verdict,
        },
    )
}

fn finished(s: &mut Seats, order: Id, last: Option<u16>, verdict: &str) -> ResultRecord {
    decode(&done(finish(s, order, last, verdict), &verbs::RESULT_FINISH).0)
}

fn read(s: &mut Seats, order: Id) -> ResultSeen {
    s.call(s.lead, verbs::RESULT_READ, &OrderRef { order })
}

/// An order that ran, ended so and was read, with its evidence observed.
fn ran(s: &mut Seats, tag: &str, how: End, files: &[(&str, &[u8])]) -> (Job, Id, EndEvidence) {
    let (job, order) = s.ordered(tag);
    s.pass();
    let told = evidence(s, &job, order, how, files);
    s.pass();
    observed(s, &told);
    (job, order, told)
}

// ---- the meter: a hold on the lead's line of compute seconds, taken before the launch ----

const SECONDS: Name = Name::new("gpu.compute_seconds");

/// The vault's own Gate with no host around it, as the machine that meters opens it.
fn metering<R>(s: &mut Seats, act: impl FnOnce(&mut Gate, Times) -> R) -> R {
    let now = Moment(s.v.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    s.v.close();
    let keys = Keystore::open(&s.v.machine.keys()).unwrap();
    let args = OpenArgs::new(StoreAt::Folder(s.v.machine.data()), keys, times);
    let args = args.compiled(s.v.build.compiled.clone());
    let args = args
        .bodies(s.v.build.bodies.clone())
        .start(Start::OwnersKey);
    let mut gate = Gate::open_existing(args.into()).unwrap();
    let out = act(&mut gate, times);
    drop(gate);
    s.v.reopen();
    out
}

/// A paid act of the lead's holds `seconds` of the line for the attempt under `effect`.
fn metered(s: &mut Seats, line: LineId, effect: Id, seconds: u64) -> Admission {
    let call = CallId::of(&[&effect.to_stored()]);
    let machine = MachineId(s.v.this_machine().id);
    let note = pack_notes::forms::CreateArgs {
        kind: "observation".into(),
        title: "the metered start".into(),
        text: "one attempt".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let hold = HoldRequest {
        line,
        amount: seconds,
        unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
        held_for: HeldFor::Act(call.0),
    };
    let quote = Quote {
        request: IssuerRequest {
            issuer: machine,
            generation: 1,
            hold,
        },
        effect,
        client: machine,
        person: s.lead.person.0,
        provider: "home".into(),
        account: "local".into(),
        parents: Vec::new(),
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: Vec::new(),
    };
    let (lead, device) = (s.lead, s.v.device_keys());
    metering(s, |gate, times| {
        let challenge = gate.challenge_for(call, times).message();
        let request = CallReq {
            call,
            verb: pack_notes::verbs::CREATE,
            input: frame(bytes(&note)).encode(),
            presented: device.proof(&lead.key, &challenge),
            for_whom: None,
            place: place(),
        };
        let admission = gate.reserve_metered(&request, &quote, times).unwrap();
        let started = gate.call_metered(request, &quote, &admission, times);
        done(started, &pack_notes::verbs::CREATE);
        admission
    })
}

fn settled(s: &mut Seats, held: &Admission, told: &EndEvidence) -> ChargeRef {
    let end = MeterEnd::Measured {
        evidence: told.evidence,
        start: told.start,
        empty: told.empty,
    };
    let receipt = |gate: &mut Gate, times| gate.finish_metered(&held.lease, &end, times);
    let receipt: Receipt = metering(s, receipt).unwrap();
    ChargeRef {
        line: held.lease.line.0,
        generation: held.lease.generation,
        hold: held.lease.hold.0,
        take: held.lease.take,
        effect: held.lease.effect,
        receipt: receipt.id.0,
        unit: SECONDS.to_string(),
    }
}

/// An order whose attempt is metered: placed, held for, launched.
fn metered_run(s: &mut Seats, tag: &str) -> (Job, Id, LineId, Admission) {
    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    let line = s.v.open_line_with_cap(s.lead.person, unit, place(), 100);
    let (job, order) = s.ordered(tag);
    for pass in [jobs::LOOP_SERVE, jobs::LOOP_PLACE] {
        let _: PassReport = s.v.owner(pass, &(), place());
    }
    let key = key_of(&s.seen(order), 1);
    let held = metered(s, line, key, 10);
    s.pass();
    (job, order, line, held)
}

fn counted(s: &mut Seats, line: LineId) -> (u64, u64) {
    let read = line::LineArgs { line };
    let seen: line::LineSeen = s.v.owner(line::READ, &read, place());
    (seen.held, seen.spent)
}

/// What an attempt cost is known, and told once, before its files are home; its result waits for them.
#[test]
fn cost_before_return() {
    let mut s = results();
    let (job, order, line, held) = metered_run(&mut s, "cost first");
    s.scope.known().refuses.insert("output");
    let files: [(&str, &[u8]); 1] = [("verdict.txt", b"pass: +0.15\n")];
    let mut told = evidence(
        &mut s,
        &job,
        order,
        end(words::EXITED, Some(0), 2_500),
        &files,
    );
    s.pass();
    let owed = &s.seen(order).attempts[0].1;
    assert!(owed.end.is_none() && owed.output_owed_since.is_some());
    told.charge = Some(settled(&mut s, &held, &told));
    assert_eq!(counted(&mut s, line), (0, 3), "each second begun, once");

    assert_eq!(
        refused(s.v.owner_answer(verbs::RESULT_OBSERVE, &told, place())).word,
        words::RESULT_DENIED
    );
    let cost = observed(&mut s, &told);
    assert_eq!((cost.seconds, cost.cash, &cost.observed), (3, 0, &told));
    assert_eq!(observed(&mut s, &told), cost);
    let evidence = id("another measurement");
    let other = EndEvidence { evidence, ..told };
    assert_eq!(
        denied(s.machine(verbs::RESULT_OBSERVE, &other)),
        words::RESULT_CONFLICT
    );
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "pass: +0.15")),
        words::RESULT_PENDING
    );
    let before = read(&mut s, order);
    assert_eq!(before.costs, [cost.clone()]);
    assert!(before.result.is_none() && before.report.is_none() && !before.unread);

    s.scope.known().refuses.clear();
    s.pass();
    let record = finished(&mut s, order, Some(1), "pass: +0.15");
    assert_eq!(
        (&record.state, &record.costs, record.outputs.len()),
        (&OrderState::Done, &vec![cost], 1)
    );
    s.v.reopen();
    let after = read(&mut s, order);
    assert!(after.unread && after.result.as_ref() == Some(&record));
    assert_eq!(after.report.unwrap().status, Delivery::Due);
}

/// One result an order: its verdict is the file the run left or the cause it ended for, and nobody's own words. It
/// stays with the ticket's own try, whoever the task went to since, and is read where the order stands by its lead.
#[test]
fn one_terminal_result() {
    let mut s = results();
    let ended = |exit| end(words::EXITED, Some(exit), 1_001);
    let (job, order, _) = ran(&mut s, "a verdict", ended(0), &[("verdict.txt", b"good\n")]);
    let long = "x".repeat(257);
    for bad in ["forged", "good\nextra", &long, ""] {
        assert_eq!(
            denied(finish(&mut s, order, Some(1), bad)),
            words::RESULT_INVALID,
            "{bad}"
        );
    }
    let record = finished(&mut s, order, Some(1), "good");
    assert_eq!((record.costs[0].seconds, record.costs[0].cash), (2, 0));
    assert_eq!(finished(&mut s, order, Some(1), "good"), record);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "changed")),
        words::RESULT_CONFLICT
    );
    let reads = OrderRef { order };
    s.may(Holder::person(s.carrier.person), &[verbs::RESULT_READ]);
    assert_eq!(
        s.no(s.carrier, verbs::RESULT_READ, &reads),
        words::RESULT_DENIED
    );
    s.v.give(
        Holder::person(s.lead.person),
        None,
        &[verbs::RESULT_READ],
        core_grant::Reach::Vault,
    );
    let away =
        s.v.call_as(&s.lead.key, verbs::RESULT_READ, &reads, elsewhere());
    assert_eq!(denied(away), words::NO_SUCH_ORDER);
    let _: task::Moved = s.v.owner(
        tasks::verbs::REASSIGN,
        &task::AssignArgs {
            task: job.task,
            to: s.lead.person.0,
        },
        place(),
    );
    let gone_on: task::TaskSeen =
        s.call(s.lead, tasks::verbs::GET, &task::TaskRef { task: job.task });
    assert_eq!(
        (gone_on.state, gone_on.result),
        (task::TaskState::Assigned, None)
    );

    // No verdict file, and one whose bytes are not what the machine stated.
    let (_, order, _) = ran(&mut s, "no verdict", ended(0), &[]);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "good")),
        words::RESULT_INVALID
    );
    let (job, order) = s.ordered("corrupt");
    s.pass();
    let told = evidence(&mut s, &job, order, ended(0), &[("verdict.txt", b"good")]);
    s.scope
        .known()
        .payloads
        .insert((told.key, "verdict.txt".into()), b"evil".to_vec());
    s.pass();
    observed(&mut s, &told);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "good")),
        words::RESULT_INVALID
    );

    // Cancelled before it was placed, and stopped while it ran: the one word of each, once the end is known.
    let cancel = |s: &mut Seats, order, why| {
        let args = CancelArgs {
            order,
            why,
            key: None,
        };
        let _: OrderOutcome = s.call(s.lead, verbs::ORDER_CANCEL, &args);
    };
    let (_, order) = s.ordered("cancelled");
    cancel(&mut s, order, words::CANCELLED);
    assert_eq!(
        denied(finish(&mut s, order, None, "aborted")),
        words::RESULT_INVALID
    );
    let record = finished(&mut s, order, None, words::CANCELLED.as_str());
    assert!(record.state == OrderState::Cancelled && record.costs.is_empty());
    let (job, order) = s.ordered("stopped");
    s.pass();
    cancel(&mut s, order, words::STOPPED);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "gpu.stopped")),
        words::RESULT_INVALID
    );
    s.pass();
    let how = s.seen(order).attempts[0].1.end.clone().unwrap();
    let told = evidence(&mut s, &job, order, how, &[]);
    observed(&mut s, &told);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "killed")),
        words::RESULT_INVALID
    );
    let record = finished(&mut s, order, Some(1), words::STOPPED.as_str());
    assert_eq!(record.state, OrderState::Cancelled);
}

/// A run that failed costs what it took and ends in its cause; a metered attempt names its charge, and one that was
/// not metered can name none.
#[test]
fn nonzero_exit_counts() {
    let mut s = results();
    let (job, order, line, held) = metered_run(&mut s, "fails");
    let mut told = evidence(&mut s, &job, order, end(words::EXITED, Some(7), 4_200), &[]);
    s.pass();
    let charge = settled(&mut s, &held, &told);
    assert_eq!(counted(&mut s, line), (0, 5));
    assert_eq!(
        denied(s.machine(verbs::RESULT_OBSERVE, &told)),
        words::RESULT_INVALID
    );
    told.charge = Some(charge.clone());
    let cost = observed(&mut s, &told);
    assert_eq!(cost.seconds, 5);
    assert_eq!(
        denied(finish(&mut s, order, Some(1), "pass")),
        words::RESULT_INVALID
    );
    let record = finished(&mut s, order, Some(1), words::EXITED.as_str());
    assert_eq!(record.state, OrderState::GivenUp { why: words::EXITED });
    assert_eq!(record.costs, [cost]);

    let (job, order) = s.ordered("not metered");
    s.pass();
    let mut told = evidence(
        &mut s,
        &job,
        order,
        end(words::TIME_LIMIT, None, 3_000),
        &[],
    );
    s.pass();
    told.charge = Some(charge);
    assert_eq!(
        denied(s.machine(verbs::RESULT_OBSERVE, &told)),
        words::RESULT_INVALID
    );
    told.charge = None;
    assert_eq!(observed(&mut s, &told).seconds, 3);
}

/// The carrier's telling of a report, under the call id the report names.
fn posts(s: &mut Seats, who: LetIn, call: &str, args: Vec<u8>) -> CallAnswer {
    let told = ActInput {
        place: Some(place()),
        ..frame(args)
    };
    s.v.call_named(call, &who.key, talk::verbs::TURN_JOB_END, told, place())
}

fn turns(s: &mut Seats) -> usize {
    let read = turn::ReadRoomArgs {
        room: s.room,
        after: None,
        rows: Some(20),
        order: None,
        limit: None,
    };
    let page: turn::RoomPage = s.call(s.lead, talk::verbs::READ_ROOM, &read);
    page.turns.len()
}

/// The report of a result is posted once, by its carrier, to its lead, in its own words; told again it is the same
/// turn, and until it is posted the delivery is not known.
#[test]
fn post_replay_one_turn() {
    let mut s = results();
    let how = end(words::EXITED, Some(0), 1_200);
    let (job, order, _) = ran(&mut s, "told once", how, &[("verdict.txt", b"win: +3")]);
    let record = finished(&mut s, order, Some(1), "win: +3");
    // The carrier delivers under its narrow powers alone.
    let intake = TakeBack { grant: s.intake };
    let taken =
        s.v.owner_answer(grant::TAKE_BACK, &intake, core_vault::log::log_place());
    s.v.done_or_confirmed(taken, &grant::TAKE_BACK);
    let of = OrderRef { order };
    let report: Option<Report> = s.call(s.carrier, verbs::RESULT_DELIVERY, &of);
    let report = report.unwrap();
    let told: turn::BoundJobEnd = decode(&report.args);
    assert_eq!(bytes(&told), report.args);
    assert_eq!(
        (told.order, told.request, told.result, told.report),
        (order, job.ticket.target.request, record.handle, report.id)
    );
    assert_eq!(
        told.post.placing.addressed,
        [turn::Addressed::Person(s.lead.person.0)]
    );
    let delivery = |s: &mut Seats| -> Delivery { s.call(s.carrier, verbs::RESULT_RECONCILE, &of) };
    assert_eq!(delivery(&mut s), Delivery::Unknown);

    let mut to_another = told.clone();
    to_another.post.placing.addressed = vec![turn::Addressed::Person(s.carrier.person.0)];
    let mut other_words = told.clone();
    other_words.post.parts[0].text.insert_str(0, "hi: ");
    s.may(
        Holder::person(s.lead.person),
        &[talk::powers::JOB_END, verbs::RESULT_DELIVERY],
    );
    let extra = [&report.args[..], &[7]].concat();
    let invalid = talk::words::INVALID_JOB_END;
    for (who, call, args, word) in [
        (
            s.carrier,
            "another call",
            report.args.clone(),
            invalid.clone(),
        ),
        (
            s.carrier,
            &report.call,
            extra,
            talk::words::INPUT_UNREADABLE,
        ),
        (s.carrier, &report.call, bytes(&to_another), invalid.clone()),
        (
            s.carrier,
            &report.call,
            bytes(&other_words),
            invalid.clone(),
        ),
        (s.lead, &report.call, report.args.clone(), invalid),
    ] {
        assert_eq!(denied(posts(&mut s, who, call, args)), word);
    }
    assert_eq!(turns(&mut s), 0);

    let carrier = s.carrier;
    let posted = posts(&mut s, carrier, &report.call, report.args.clone());
    let (out, receipt) = done(posted, &talk::verbs::TURN_JOB_END);
    let turn = decode::<turn::Posted>(&out).turn;
    let applied = Delivery::Applied {
        receipt: receipt.id.0,
        turn,
    };
    assert_eq!(delivery(&mut s), applied);
    let again = posts(&mut s, carrier, &report.call, report.args);
    assert_eq!(done(again, &talk::verbs::TURN_JOB_END).1.id, receipt.id);
    assert_eq!(turns(&mut s), 1);
    let after = read(&mut s, order);
    assert_eq!(
        (after.unread, after.report.unwrap().status),
        (true, applied)
    );
}

/// A bound order placed before the pack had results is finished and told after the upgrade.
#[test]
fn upgrade_old_copy_and_readback() {
    let added = [
        verbs::RESULT_OBSERVE,
        verbs::RESULT_FINISH,
        verbs::RESULT_READ,
        verbs::RESULT_DELIVERY,
        verbs::RESULT_RECONCILE,
    ];
    let new = [
        kinds::COST,
        kinds::RESULT,
        kinds::REPORT,
        kinds::RESULT_UNREAD,
    ];
    let mut old = gpu::declaration();
    old.version = core_pack_api::Version::new(0, 0, 9);
    old.verbs.retain(|verb| !added.contains(&verb.name));
    old.direct_only.retain(|verb| !added.contains(verb));
    old.kinds.retain(|kind| !new.contains(&kind.name));
    for kind in &mut old.kinds {
        kind.erased_with.retain(|name| !new.contains(name));
    }
    let (now_gpu, now_talk) = now();
    let mut old_talk = talk::declaration();
    old_talk.version = core_pack_api::Version::new(0, 0, 9);
    old_talk.grant_asked.powers.remove(&verbs::RESULT_DELIVERY);
    let body = Arc::new(Before(old.clone(), gpu::body()));
    let talks = Arc::new(Before(old_talk.clone(), talk::body()));
    let mut s = Seats::of((old, body), (old_talk, talks));
    let (job, order) = s.ordered("before the upgrade");
    let read_it =
        s.v.owner_answer(verbs::RESULT_READ, &OrderRef { order }, place());
    assert_eq!(denied(read_it), core_gate::words::NO_SUCH_VERB);
    let (build, _) = build(&s.scope, now_gpu, now_talk);
    upgraded(&mut s.v, build, &[gpu::declaration(), talk::declaration()]);
    powers_of_results(&mut s);
    s.pass();
    let how = end(words::EXITED, Some(0), 1_500);
    let told = evidence(&mut s, &job, order, how, &[("verdict.txt", b"pass")]);
    s.pass();
    observed(&mut s, &told);
    let record = finished(&mut s, order, Some(1), "pass");
    let after = read(&mut s, order);
    assert_eq!(
        (after.result, after.report.unwrap().status),
        (Some(record), Delivery::Due)
    );
}
