//! The session lanes of live runs: which calls share a socket and go on from each other's cursor, and which never do.
//! The book alone is driven with a clock the test hands in; the runs are those of a real vault, with the acts of a run
//! made as the Gate makes them.

use super::*;
use crate::call::waiting::Waited;
use crate::call::{
    FromOuter, FrozenActor, FrozenOrigin, HeldAct, WaitingAct, made_with, waiting_key,
};
use crate::judge::{ProvedActor, held_of, pack_holder};
use crate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use crate::types::{Fill, OnTheWay, Origin, ReceiptEnd, Times};
use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_pack_api::{ActInput, PortCall};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_run::{Asker, NewPackWork, PackTryEnd, StartedUnder, TryRef, WaitFor, WorkId};
use serde::{Serialize, de::DeserializeOwned};

const PACK: Name = Name::new("lanes");
/// The pack that fills the port of [`PACK`].
const FILLER: Name = Name::new("lanes_filler");
const KIND: Name = Name::new("lanes.turn");
const LEASE: u64 = 100_000_000;
const NOW: u64 = 10_000;
/// Two calls at once on a socket, which takes no new one from 100 ms and is gone at 300.
const PAIRED: Terms = Terms {
    rotate: 100,
    lifetime: 300,
    capacity: 2,
    correlated: true,
};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.session_lanes"), &[label.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

// ---- the book alone ----

/// A book with a scope, a binding and a boot of its own.
struct Desk {
    book: SessionBook,
    scope: Scope,
    boot: Id,
}

impl Desk {
    fn new() -> Desk {
        let outer = CallId(id("a call"));
        let scope = Scope {
            run: RunScope::Direct { outer },
            actor: Holder::machine(id("a machine")),
            place: vault_place(),
        };
        Desk {
            book: SessionBook::default(),
            scope,
            boot: id("a boot"),
        }
    }

    fn take(&mut self, call: &str, ms: u64, terms: Terms, after: Option<&str>) -> Ticket {
        self.take_under("a binding", call, ms, terms, after)
    }

    fn take_under(
        &mut self,
        binding: &str,
        call: &str,
        ms: u64,
        terms: Terms,
        after: Option<&str>,
    ) -> Ticket {
        let after = after.map(id);
        let (scope, binding, call) = (self.scope.clone(), id(binding), id(call));
        let taken = self
            .book
            .reserve_at(self.boot, &scope, binding, call, ms, terms, after);
        taken.unwrap()
    }

    fn end(&mut self, ticket: &Ticket, cursor: Option<&str>) -> bool {
        let cursor = cursor.map(|c| c.as_bytes().to_vec());
        self.book.finish_at(self.boot, ticket, cursor, |_| true)
    }
}

fn lane(ticket: &Ticket) -> (u64, u16) {
    (ticket.socket, ticket.lane)
}

fn cursor(ticket: &Ticket) -> Option<&str> {
    ticket
        .cursor
        .as_deref()
        .map(|c| std::str::from_utf8(c).unwrap())
}

#[test]
fn a_socket_turns_over_and_drains() {
    for (rotate, lifetime) in [(100, 300), (250, 400)] {
        let mut desk = Desk::new();
        let terms = Terms {
            rotate,
            lifetime,
            ..PAIRED
        };
        let first = desk.take("one", 0, terms, None);
        assert!(desk.end(&first, Some("1")));
        let below = desk.take("two", rotate - 1, terms, Some("one"));
        assert_eq!((lane(&below), cursor(&below)), (lane(&first), Some("1")));
        let next = desk.take("three", rotate, terms, None);
        assert_ne!(
            next.socket, first.socket,
            "it takes no new call from its rotation"
        );
        assert!(desk.end(&below, None), "and its busy lane drains");
        let last = desk.take("four", rotate + lifetime, terms, None);
        assert_ne!(last.socket, next.socket);
        assert!(
            !desk.end(&next, None),
            "at its lifetime it goes, busy or not"
        );
    }
}

#[test]
fn a_lane_carries_one_call_at_a_time_and_its_cursor_goes_on_once() {
    let mut desk = Desk::new();
    let [x, y, z] = ["x", "y", "z"].map(|call| desk.take(call, 0, PAIRED, None));
    assert_eq!([lane(&x), lane(&y)], [(x.socket, 0), (x.socket, 1)]);
    assert_ne!(z.socket, x.socket, "at its capacity another socket");
    assert!(desk.end(&x, Some("x")) && desk.end(&y, None) && desk.end(&z, None));
    // Two go on from one call: one has its cursor and its lane, the other begins afresh beside it.
    let one = desk.take("one", 0, PAIRED, Some("x"));
    let other = desk.take("other", 0, PAIRED, Some("x"));
    assert_eq!((lane(&one), cursor(&one)), (lane(&x), Some("x")));
    assert!(cursor(&other).is_none() && lane(&other) != lane(&one));
    assert!(desk.end(&one, Some("one")) && desk.end(&other, None));
    let late = desk.take("late", 0, PAIRED, Some("x"));
    assert_eq!(cursor(&late), None);
    let on = desk.take("on", 0, PAIRED, Some("one"));
    assert_eq!(
        (lane(&on), cursor(&on)),
        (lane(&one), Some("one")),
        "left as it was"
    );

    // One at a time, or not correlated: whoever begins beside another has another socket.
    for (binding, capacity, correlated) in [("one lane", 1, true), ("plain", 2, false)] {
        let terms = Terms {
            capacity,
            correlated,
            ..PAIRED
        };
        let [p, q] = ["p", "q"].map(|call| desk.take_under(binding, call, 0, terms, None));
        assert_ne!(p.socket, q.socket);
        assert!(desk.end(&p, Some("p")) && desk.end(&q, None));
        let after = desk.take_under(binding, "after", 0, terms, Some("p"));
        assert_eq!((lane(&after), cursor(&after)), (lane(&p), Some("p")));
    }
    let nobody = desk.take_under("another binding", "n", 0, PAIRED, Some("on"));
    assert_eq!(
        cursor(&nobody),
        None,
        "nothing is shared under another binding"
    );
    let none = Terms {
        capacity: 0,
        ..PAIRED
    };
    let scope = desk.scope.clone();
    let refused = desk
        .book
        .reserve_at(desk.boot, &scope, id("b"), id("c"), 0, none, None);
    assert_eq!(refused, None);
}

/// Only the ticket of the call that holds a lane now releases it, once: not one of an earlier call on it, of a lane or
/// a socket that is not there, of another boot, nor one that comes late from under another binding.
#[test]
fn a_lane_is_released_once_by_its_own_ticket() {
    let mut desk = Desk::new();
    let single = Terms {
        capacity: 1,
        ..PAIRED
    };
    let old = desk.take_under("the old binding", "old", 0, single, None);
    let stale = desk.take("stale", 300, single, None);
    assert!(desk.end(&stale, Some("stale")));
    let now = desk.take("now", 301, single, Some("stale"));
    assert_eq!(lane(&now), lane(&stale));
    let never = Ticket {
        lane: now.lane + 1,
        ..now.clone()
    };
    let nowhere = Ticket {
        socket: now.socket.wrapping_add(7),
        ..now.clone()
    };
    for ticket in [&old, &stale, &never, &nowhere] {
        assert!(!desk.end(ticket, Some("late")));
    }
    assert!(desk.end(&now, Some("now")) && !desk.end(&now, Some("again")));
    let next = desk.take("next", 302, single, Some("now"));
    assert_eq!((lane(&next), cursor(&next)), (lane(&now), Some("now")));

    desk.boot = id("another boot");
    assert!(!desk.end(&next, None));
    let fresh = desk.take("fresh", 303, single, Some("now"));
    assert!(fresh.socket != next.socket && fresh.cursor.is_none());
    let elsewhere = Desk::new().take("fresh", 303, single, None);
    assert_ne!(elsewhere.socket, fresh.socket, "two Gates share no socket");
    // Nothing caps how many go at once.
    let sockets = (0..300).map(|n| desk.take(&format!("{n}"), 303, single, None).socket);
    assert_eq!(
        sockets.collect::<std::collections::BTreeSet<_>>().len(),
        300
    );
}

// ---- the runs of a vault ----

fn open(folder: &std::path::Path) -> Gate {
    let keys = core_secret::Keystore::open(&folder.join("keys")).unwrap();
    OpenArgs::new(StoreAt::Folder(folder.join("vault")), keys, at(1_000))
        .start(Start::NoRootYet)
        .first_person("Ann")
        .open()
        .unwrap()
}

fn write(gate: &mut Gate, what: &str, batch: Batch, ms: u64) {
    let person = Holder::person(gate.folded.people.first_person().unwrap());
    let (call, verb) = (CallId(id(what)), Name::new("gate.trial_write"));
    let plan = plan_of(call, verb, person, Origin::Host, ReceiptEnd::Applied, batch);
    crate::commit::commit_at(gate, plan, at(ms)).unwrap();
}

/// The pack's own work under `key`, begun by `started_by`; its try runs.
fn enqueue(gate: &mut Gate, key: &str, started_by: &str) -> (WorkId, TryRef) {
    let new = NewPackWork {
        pack: &PACK,
        kind: &KIND,
        may_be_taken_again: true,
        tried_again_on: &[],
        key: key.as_bytes(),
        bytes: b"the same input",
        place: vault_place(),
        started_under: StartedUnder {
            act: id(started_by),
            grant: None,
        },
        asker: Some(Asker::Person(id("ann"))),
        started_by: Some(pack_holder(&PACK)),
    };
    let queued = core_run::enqueue_pack_work(&gate.store.snapshot(), &here(gate, NOW), new, LEASE);
    write(gate, &format!("{key} {started_by}"), queued.unwrap(), NOW);
    let work = core_run::pack_work_id(&PACK, &KIND, key.as_bytes());
    (work, running(gate, work, NOW))
}

fn here(gate: &Gate, ms: u64) -> core_run::Here {
    core_run::Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: Moment(ms),
    }
}

fn worker(gate: &Gate) -> core_run::Holder {
    core_run::Holder::worker(MachineId(gate.machine), id("the worker"), gate.boot)
}

/// The open try of `work`, claimed and started by this boot's worker.
fn running(gate: &mut Gate, work: WorkId, ms: u64) -> TryRef {
    let open = core_run::read_work(&gate.store.snapshot(), work).and_then(|row| row.open_try());
    let try_id = open.unwrap();
    let view = gate.store.snapshot();
    let claim = core_run::claim(&view, &here(gate, ms), try_id, worker(gate), LEASE, None);
    write(gate, &format!("claim {try_id:?}"), claim.unwrap(), ms);
    let view = gate.store.snapshot();
    let at_try = core_run::read_try(&view, try_id).unwrap().reference();
    let started = core_run::start(&view, &here(gate, ms), at_try, &worker(gate), true, None);
    let Ok(core_run::Started::Running(batch)) = started else {
        panic!("the try runs: {started:?}")
    };
    write(gate, &format!("start {try_id:?}"), batch, ms);
    core_run::read_try(&gate.store.snapshot(), try_id)
        .unwrap()
        .reference()
}

/// The running try `at_try` of `work` ends `how`.
fn end(gate: &mut Gate, work: WorkId, at_try: TryRef, how: PackTryEnd, ms: u64) {
    let view = gate.store.snapshot();
    let ended = core_run::pack_try_ended(&view, &here(gate, ms), work, at_try, &worker(gate), how);
    write(
        gate,
        &format!("end {:?}", at_try.try_id),
        ended.unwrap(),
        ms,
    );
}

/// A stand-in act as the Gate makes it, with a verb of the core's table taken as one of `owner`'s.
fn act(
    gate: &Gate,
    call: &str,
    owner: &Name,
    origin: Origin,
    actor: ProvedActor,
    from_outer: FromOuter,
) -> Flight {
    let verb = gate.verbs.get(&Name::new("memory.search")).unwrap();
    let mut row = verb.clone();
    row.owner = owner.clone();
    Flight {
        call: CallId::of(&[call.as_bytes()]),
        row,
        origin,
        actor,
        request: id(call),
        input: b"the same input".to_vec(),
        place: vault_place(),
        for_whom: None,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    }
}

/// A try of the pack's work `work`, as the tick runs it.
fn try_of(gate: &Gate, work: WorkId, call: &str) -> Flight {
    let origin = Origin::Work {
        pack: PACK,
        work: work.0,
    };
    act(
        gate,
        call,
        &PACK,
        origin,
        ProvedActor::Pack(PACK),
        FromOuter::default(),
    )
}

/// An act the body of `outer` called, carried as `GateCalls.
fn inner(gate: &Gate, outer: &Flight, call: &str, fill: bool) -> Flight {
    let first = pack_holder(&PACK);
    let on_the_way = OnTheWay {
        asked: vec![first],
        power: KIND,
        reach: core_grant::Reach::Vault,
    };
    let line = PortCall::new(Name::new("lanes.model"), Name::new("lanes.model.ask"));
    let fills = fill.then(|| Fill {
        line,
        by_pack: PACK,
        by_verb: KIND,
        depth: 1,
        on_the_way,
    });
    let origin = Origin::Nested {
        outer: outer.call,
        chain: vec![first],
        fills,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
    };
    let actor = ProvedActor::Carried {
        outer: outer.call,
        first,
        chain: vec![first],
        owner_grade: false,
        sign_in_alone: false,
    };
    let from_outer = FromOuter {
        by_pack: Some(PACK),
        random: Some([7; 32]),
        run: outer.run_of_act(gate),
        work_of_try: outer.work_of_try(),
        made_with: made_with::handed_on(&gate.store.snapshot(), outer),
        scope: run_of(gate, outer),
        ..FromOuter::default()
    };
    let owner = if fill { FILLER } else { PACK };
    act(gate, call, &owner, origin, actor, from_outer)
}

/// The act a call from outside becomes, as `admit` makes it.
fn direct(gate: &Gate, call: &str) -> Flight {
    let person = gate.folded.people.first_person().unwrap();
    let proved = core_people::Proved {
        person,
        kind: core_people::ProofKind::OneMachine,
        strength: core_people::Strength::HostWord,
        owner_grade: true,
    };
    let actor = ProvedActor::Person(proved);
    act(
        gate,
        call,
        &core_pack::CORE,
        Origin::Host,
        actor,
        FromOuter::default(),
    )
}

/// A row as its stored bytes read back.
fn stored<T: Serialize + DeserializeOwned>(row: &T) -> T {
    let bytes = postcard::to_allocvec(row).unwrap();
    postcard::from_bytes(&bytes).unwrap()
}

/// The fill held as `held.
fn hold(gate: &Gate, fill: &Flight, scoped: bool) -> HeldAct {
    let frozen = FrozenOrigin::freeze(&fill.origin).calling(fill.from_outer.by_pack.as_ref());
    let origin = if scoped {
        frozen.scoped(kept(gate, fill))
    } else {
        frozen
    };
    stored(&HeldAct {
        id: held_of(fill.call),
        call: fill.call,
        verb: fill.row.entry.decl.name.clone(),
        input: fill.input.clone(),
        place: fill.place,
        actor: FrozenActor::freeze(&fill.actor),
        for_whom: None,
        origin,
        request: fill.request,
        effect: id("the effect asked about"),
        ask: core_checkin::AskId(id("the ask")),
        under: Vec::new(),
        reaches: Vec::new(),
        seq: 1,
    })
}

/// The held fill resumed as `resume_held_asked` makes it, from its row alone.
fn resume(gate: &Gate, row: HeldAct) -> Flight {
    let from_outer = FromOuter::of_row(&row.origin);
    let mut f = act(
        gate,
        "the fill",
        &FILLER,
        row.origin.thaw(),
        row.actor.thaw(),
        from_outer,
    );
    f.call = row.call;
    f.resumed = Some((row, id("the held row's version")));
    f
}

/// The act `turn` kept waiting on the held fill `on`, as `waiting.
fn wait(gate: &Gate, turn: &Flight, on: &HeldAct, scoped: bool) -> WaitingAct {
    let frozen = FrozenOrigin::freeze(&turn.origin).calling(turn.from_outer.by_pack.as_ref());
    let origin = if scoped {
        frozen.scoped(kept(gate, turn))
    } else {
        frozen
    };
    stored(&WaitingAct {
        call: turn.call,
        verb: turn.row.entry.decl.name.clone(),
        input: turn.input.clone(),
        place: turn.place,
        at: turn.place,
        actor: FrozenActor::freeze(&turn.actor),
        for_whom: None,
        origin,
        request: turn.request,
        inner: on.id,
        inner_dropped: None,
        handed: None,
        random: Some([7; 32]),
    })
}

/// The waiting act run again as `run_again` makes it from its row, now that the fill it waited on is decided.
fn run_again(gate: &Gate, row: WaitingAct) -> Flight {
    let from_outer = FromOuter::of_row(&row.origin);
    let mut f = act(
        gate,
        "the turn",
        &PACK,
        row.origin.thaw(),
        row.actor.thaw(),
        from_outer,
    );
    f.call = row.call;
    f.waited = Some(Waited {
        key: waiting_key(&row.inner),
        version: id("the waiting row's version"),
        inner: row.inner,
        inner_dropped: None,
        handed: None,
        random: row.random,
    });
    f
}

fn of(gate: &Gate, flight: &Flight) -> Option<Scope> {
    scope(gate, flight, vault_place())
}

fn take(gate: &mut Gate, lanes: &Scope, call: &str, after: Option<&str>) -> Option<Ticket> {
    reserve(
        gate,
        lanes,
        id("a binding"),
        id(call),
        NOW,
        PAIRED,
        after.map(id),
    )
}

/// One call sent and answered with a cursor of its own name.
fn send(gate: &mut Gate, lanes: &Scope, call: &str, after: Option<&str>) -> Ticket {
    let ticket = take(gate, lanes, call, after).unwrap();
    assert!(SessionBook::finish(
        gate,
        &ticket,
        Some(call.as_bytes().to_vec())
    ));
    ticket
}

/// A work's tries, what its body started, a fill that was held and resumed and the act that waited for it: one run, on
/// one connection, each going on from the last. A row written before the runs were kept shares nothing.
#[test]
fn run_lanes() {
    let folder = tempfile::tempdir().unwrap();
    let mut gate = open(folder.path());
    let (work, first) = enqueue(&mut gate, "the work", "an act");
    let try_1 = try_of(&gate, work, "try 1");
    let run = of(&gate, &try_1).unwrap();
    let act = id("an act");
    assert_eq!(run.run, RunScope::Work { work: work.0, act });
    let asked = send(&mut gate, &run, "one", None);
    let fill = inner(&gate, &try_1, "the fill", true);
    let turn = inner(&gate, &try_1, "the turn", false);
    let held = hold(&gate, &fill, true);
    let waits = wait(&gate, &turn, &held, true);
    let try_waits = wait(&gate, &try_1, &held, true);
    let old = [hold(&gate, &fill, false)].map(|row| resume(&gate, row));
    let old_turn = run_again(&gate, wait(&gate, &turn, &held, false));

    let again = PackTryEnd::TryAgain {
        not_before: Moment(NOW),
        left: Vec::new(),
    };
    end(&mut gate, work, first, again, NOW);
    let next = core_run::next_try(&gate.store.snapshot(), &here(&gate, NOW), work, Asker::Core);
    write(&mut gate, "the next try", next.unwrap().1, NOW);
    let second = running(&mut gate, work, NOW);
    let same_run = [
        try_of(&gate, work, "try 2"),
        fill,
        turn,
        resume(&gate, held.clone()),
        run_again(&gate, waits),
        run_again(&gate, try_waits),
    ];
    let mut last = "one".to_string();
    for (n, flight) in same_run.iter().enumerate() {
        assert_eq!(of(&gate, flight), Some(run.clone()), "act {n}");
        let call = format!("act {n}");
        let sent = send(&mut gate, &run, &call, Some(&last));
        assert_eq!(
            (lane(&sent), cursor(&sent)),
            (lane(&asked), Some(last.as_str()))
        );
        last = call;
    }
    for flight in old.iter().chain([&old_turn]) {
        assert_eq!(of(&gate, flight), None, "kept without its run");
    }
    // Other work of the same pack under the same act, and two calls from outside, each for itself.
    let (other, _) = enqueue(&mut gate, "a lookalike", "an act");
    let others = [
        try_of(&gate, other, "its try"),
        direct(&gate, "a call"),
        direct(&gate, "another"),
    ];
    for flight in &others {
        let lanes = of(&gate, flight).unwrap();
        let sent = send(&mut gate, &lanes, "elsewhere", Some(&last));
        assert!(sent.socket != asked.socket && sent.cursor.is_none());
    }

    // Refused for good and asked for again by another act: another run, which inherits nothing.
    let refused = PackTryEnd::Refused {
        word: Name::new("lanes.refused"),
        not_before: Moment(NOW),
    };
    end(&mut gate, work, second, refused, NOW);
    assert_eq!(of(&gate, &try_of(&gate, work, "after")), None);
    assert_eq!(take(&mut gate, &run, "after", None), None);
    assert!(SessionBook::sweep(&mut gate).contains(&asked.socket));
    enqueue(&mut gate, "the work", "a new act");
    let new = of(&gate, &try_of(&gate, work, "try 3")).unwrap();
    assert_ne!(new, run);
    assert_eq!(send(&mut gate, &new, "three", Some(&last)).cursor, None);
    assert_eq!(
        of(&gate, &resume(&gate, held)),
        None,
        "nor does what was held before join it"
    );

    // A fresh boot goes on with the work and with no socket of the one before.
    let busy = take(&mut gate, &new, "busy", None).unwrap();
    drop(gate);
    let mut gate = open(folder.path());
    running(&mut gate, work, NOW);
    let lanes = of(&gate, &try_of(&gate, work, "try 4")).unwrap();
    assert!(!SessionBook::finish(&mut gate, &busy, None));
    let fresh = send(&mut gate, &lanes, "four", Some("three"));
    assert!(fresh.socket != busy.socket && fresh.cursor.is_none());
}

/// A run that is paused, stopped, done or retired by its broker has no lane any more, and its sockets are named for
/// closing once; a run that goes on keeps its own.
#[test]
fn a_run_that_does_not_run_holds_no_lane() {
    let folder = tempfile::tempdir().unwrap();
    let mut gate = open(folder.path());
    let keys = ["paused", "stopped", "done", "retired", "going"];
    let runs = keys.map(|key| {
        let (work, at_try) = enqueue(&mut gate, key, "an act");
        let lanes = of(&gate, &try_of(&gate, work, key)).unwrap();
        let busy = take(&mut gate, &lanes, key, None).unwrap();
        (work, at_try, lanes, busy)
    });
    let [paused, stopped, finished, retired, going] = &runs;
    let ann = WaitFor::Person(id("ann"));
    let pause = core_run::park(&gate.store.snapshot(), &here(&gate, NOW), paused.1, ann);
    write(&mut gate, "a pause", pause.unwrap(), NOW);
    let stop = core_run::cancel(&gate.store.snapshot(), &here(&gate, NOW), stopped.0);
    write(&mut gate, "a stop", stop.unwrap(), NOW);
    end(&mut gate, finished.0, finished.1, PackTryEnd::Done, NOW);
    let other_binding = reserve(
        &mut gate,
        &retired.2,
        id("other"),
        id("c"),
        NOW,
        PAIRED,
        None,
    );
    SessionBook::retire(&mut gate, &retired.2);
    for (_, _, lanes, busy) in [paused, stopped, finished] {
        assert!(
            !SessionBook::finish(&mut gate, busy, None),
            "before any sweep"
        );
        assert_eq!(take(&mut gate, lanes, "more", None), None);
    }
    assert!(!SessionBook::finish(&mut gate, &retired.3, None));
    let mut gone = SessionBook::sweep(&mut gate);
    let mut expected: Vec<u64> = runs[..4].iter().map(|run| run.3.socket).collect();
    expected.push(other_binding.unwrap().socket);
    gone.sort();
    expected.sort();
    assert_eq!(gone, expected);
    assert!(SessionBook::sweep(&mut gate).is_empty());
    assert!(SessionBook::finish(&mut gate, &going.3, None));
    assert!(
        take(&mut gate, &retired.2, "again", None).is_some(),
        "it still runs"
    );
}

/// A call from outside any work: its lanes go with its end.
#[test]
fn a_call_from_outside_retires_its_lanes() {
    let folder = tempfile::tempdir().unwrap();
    let mut gate = open(folder.path());
    let stand_in = direct(&gate, "a call from outside");
    let lanes = of(&gate, &stand_in).unwrap();
    let busy = take(&mut gate, &lanes, "its send", None).unwrap();
    let input = ActInput {
        args: postcard::to_allocvec(&()).unwrap(),
        ..ActInput::default()
    };
    let req = crate::types::CallReq {
        call: stand_in.call,
        verb: Name::new("grant.show"),
        input: input.encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: vault_place(),
    };
    let answer = gate.call(req, at(NOW));
    assert!(
        matches!(answer, crate::types::CallAnswer::Done { .. }),
        "{answer:?}"
    );
    assert!(!SessionBook::finish(&mut gate, &busy, None));
    assert!(SessionBook::sweep(&mut gate).contains(&busy.socket));
}
