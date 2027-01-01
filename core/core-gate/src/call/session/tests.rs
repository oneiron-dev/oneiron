//! Socket lifetime, cursor transfer and isolation across work, bindings and boots.

use super::*;
use crate::call::waiting::Waited;
use crate::call::{
    FromOuter, FrozenActor, FrozenOrigin, HeldAct, WaitingAct, made_with, waiting_key,
};
use crate::call::{
    nested::tests::admitted,
    tests::{args_frame, at, req},
};
use crate::core_body::part_a::memory::SEARCH;
use crate::judge::{ProvedActor, held_of, pack_holder};
use crate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use crate::types::{Fill, OnTheWay, Origin, ReceiptEnd};
use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_pack_api::PortCall;
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_run::{Asker, NewPackWork, PackTryEnd, StartedUnder, TryRef, WaitFor, WorkId};
use serde::{Serialize, de::DeserializeOwned};

const PACK: Name = Name::new("lanes");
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
        self.book
            .reserve_at(self.boot, &scope, binding, call, ms, terms, after)
            .expect("usable session terms")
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
    use proofs_harness::proptest::test_runner::TestRunner;
    let check = |rotate, lifetime| {
        let mut desk = Desk::new();
        let terms = Terms {
            rotate,
            lifetime,
            ..PAIRED
        };
        let first = desk.take("first", 0, terms, None);
        assert!(desk.end(&first, Some("cursor")));
        let below = desk.take("below", rotate - 1, terms, Some("first"));
        assert_eq!(lane(&below), lane(&first));
        assert_eq!(cursor(&below), Some("cursor"));
        let next = desk.take("next", rotate, terms, None);
        assert_ne!(next.socket, first.socket);
        assert!(desk.end(&below, None), "a rotating socket drains");
        let last = desk.take("last", rotate + lifetime, terms, None);
        assert_ne!(last.socket, next.socket);
        assert!(
            !desk.end(&next, None),
            "a busy socket expires at its lifetime"
        );
    };
    check(100, 300);
    check(250, 400);
    TestRunner::default()
        .run(&(1u64..60_000, 1u64..60_000), |(rotate, drain)| {
            check(rotate, rotate + drain);
            Ok(())
        })
        .unwrap();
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
    for terms in [
        Terms {
            capacity: 0,
            ..PAIRED
        },
        Terms {
            lifetime: 0,
            ..PAIRED
        },
    ] {
        assert!(
            desk.book
                .reserve_at(desk.boot, &desk.scope, id("b"), id("c"), 0, terms, None)
                .is_none()
        );
    }
}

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
    let sockets = (0..300).map(|n| desk.take(&format!("{n}"), 303, single, None).socket);
    assert_eq!(
        sockets.collect::<std::collections::BTreeSet<_>>().len(),
        300
    );
}

fn open(folder: &std::path::Path) -> Gate {
    let keys = core_secret::Keystore::open(&folder.join("keys")).unwrap();
    OpenArgs::new(StoreAt::Folder(folder.join("vault")), keys, at(1_000))
        .start(Start::NoRootYet)
        .first_person("Ann")
        .open()
        .unwrap()
}

fn write(gate: &mut Gate, what: &str, batch: Batch) {
    let person = Holder::person(gate.folded.people.first_person().unwrap());
    let (call, verb) = (CallId(id(what)), Name::new("gate.trial_write"));
    let plan = plan_of(call, verb, person, Origin::Host, ReceiptEnd::Applied, batch);
    crate::commit::commit_at(gate, plan, at(NOW)).unwrap();
}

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
    let queued = core_run::enqueue_pack_work(&gate.store.snapshot(), &here(gate), new, LEASE);
    write(gate, &format!("{key} {started_by}"), queued.unwrap());
    let work = core_run::pack_work_id(&PACK, &KIND, key.as_bytes());
    (work, running(gate, work))
}

fn here(gate: &Gate) -> core_run::Here {
    crate::open::run_here(gate, at(NOW))
}

fn worker(gate: &Gate) -> core_run::Holder {
    core_run::Holder::worker(MachineId(gate.machine), id("the worker"), gate.boot)
}

fn running(gate: &mut Gate, work: WorkId) -> TryRef {
    let view = gate.store.snapshot();
    let id = core_run::open_try_of(&view, work).expect("ready try").id();
    let batch = core_run::claim_and_start(&view, &here(gate), id, worker(gate), LEASE, true, None)
        .expect("start try");
    write(gate, &format!("start {id:?}"), batch);
    core_run::read_try(&gate.store.snapshot(), id)
        .unwrap()
        .reference()
}

fn end(gate: &mut Gate, work: WorkId, at_try: TryRef, how: PackTryEnd) {
    let view = gate.store.snapshot();
    let ended = core_run::pack_try_ended(&view, &here(gate), work, at_try, &worker(gate), how);
    write(gate, &format!("end {:?}", at_try.try_id), ended.unwrap());
}

fn direct(gate: &Gate, call: &str) -> Flight {
    let mut request = req(call, SEARCH, args_frame(&()), None);
    request.place = vault_place();
    admitted(gate, request, at(NOW))
}

fn try_of(gate: &Gate, work: WorkId, call: &str) -> Flight {
    let mut f = direct(gate, call);
    f.row.owner = PACK;
    f.actor = ProvedActor::Pack(PACK);
    f.origin = Origin::Work {
        pack: PACK,
        work: work.0,
    };
    f
}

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
        ordinal: 0,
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
    let mut f = direct(gate, call);
    f.row.owner = if fill { FILLER } else { PACK };
    f.actor = actor;
    f.origin = origin;
    f.from_outer = from_outer;
    f
}

fn frozen(gate: &Gate, f: &Flight, scoped: bool) -> FrozenOrigin {
    let origin = FrozenOrigin::freeze(&f.origin).calling(f.from_outer.by_pack.as_ref());
    if scoped {
        origin.scoped(kept(gate, f))
    } else {
        origin
    }
}

fn stored<T: Serialize + DeserializeOwned>(row: &T) -> T {
    let bytes = postcard::to_allocvec(row).unwrap();
    postcard::from_bytes(&bytes).unwrap()
}

fn hold(gate: &Gate, fill: &Flight, scoped: bool) -> HeldAct {
    stored(&HeldAct {
        id: held_of(fill.call),
        call: fill.call,
        verb: fill.row.entry.decl.name.clone(),
        input: fill.input.clone(),
        place: fill.place,
        actor: FrozenActor::freeze(&fill.actor),
        for_whom: None,
        origin: frozen(gate, fill, scoped),
        request: fill.request,
        effect: id("the effect asked about"),
        ask: core_checkin::AskId(id("the ask")),
        under: Vec::new(),
        reaches: Vec::new(),
        seq: 1,
    })
}

fn resume(gate: &Gate, row: HeldAct) -> Flight {
    let mut verb = gate.verbs.get(&row.verb).unwrap().clone();
    verb.owner = FILLER;
    let mut f = Flight::from_held(&row, verb, FromOuter::of_row(&row.origin));
    f.resumed = Some((row, id("the held row's version")));
    f
}

fn wait(gate: &Gate, turn: &Flight, on: &HeldAct, scoped: bool) -> WaitingAct {
    stored(&WaitingAct {
        call: turn.call,
        verb: turn.row.entry.decl.name.clone(),
        input: turn.input.clone(),
        place: turn.place,
        at: turn.place,
        actor: FrozenActor::freeze(&turn.actor),
        for_whom: None,
        origin: frozen(gate, turn, scoped),
        request: turn.request,
        inner: on.id,
        inner_dropped: None,
        handed: None,
        random: Some([7; 32]),
    })
}

/// The waiting act run again as `run_again` makes it from its row, now that the fill it waited on is decided.
fn run_again(gate: &Gate, row: WaitingAct) -> Flight {
    let mut f = direct(gate, "the turn");
    f.row.owner = PACK;
    f.origin = row.origin.thaw();
    f.actor = row.actor.thaw();
    f.from_outer = FromOuter::of_row(&row.origin);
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
    let old = resume(&gate, hold(&gate, &fill, false));
    let old_turn = run_again(&gate, wait(&gate, &turn, &held, false));

    let again = PackTryEnd::TryAgain {
        not_before: Moment(NOW),
        left: Vec::new(),
    };
    end(&mut gate, work, first, again);
    let next = core_run::next_try(&gate.store.snapshot(), &here(&gate), work, Asker::Core);
    write(&mut gate, "the next try", next.unwrap().1);
    let second = running(&mut gate, work);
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
    for flight in [&old, &old_turn] {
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
    end(&mut gate, work, second, refused);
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
    running(&mut gate, work);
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
    let pause = core_run::park(&gate.store.snapshot(), &here(&gate), paused.1, ann);
    write(&mut gate, "a pause", pause.unwrap());
    let stop = core_run::cancel(&gate.store.snapshot(), &here(&gate), stopped.0);
    write(&mut gate, "a stop", stop.unwrap());
    end(&mut gate, finished.0, finished.1, PackTryEnd::Done);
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
