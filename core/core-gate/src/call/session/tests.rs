//! Row gate-run-session-lanes, `run_lanes`: the session lanes of live runs, driven through
//! `SessionBook` with stand-in acts as the Gate makes them (the tries of a pack's work, the acts a
//! try's body started, a fill held and resumed, an act that waited and runs again, calls from
//! outside), a clock the test hands in, and a loopback carrier that sends over the tickets the book
//! hands out. The vault is of start C in a folder, so that a fresh boot reads the same rows. The
//! two H3 joins hold the book's two things used once: a cursor is gone on from once, a lane is
//! released once.

use super::{
    RunScope, Scope, SessionBook, Terms, Ticket, direct_run, kept, named, retire_direct, run_of,
    scope,
};
use crate::Gate;
use crate::call::waiting::Waited;
use crate::call::{
    Flight, FromOuter, FrozenActor, FrozenOrigin, HeldAct, WaitingAct, made_with, waiting_key,
};
use crate::core_body::part_a::memory::SearchQuery;
use crate::judge::{ProvedActor, held_of, pack_holder};
use crate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use crate::types::{CallAnswer, CallId, CallReq, Fill, OnTheWay, Origin, Ports, ReceiptEnd, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_pack_api::{ActInput, PortCall};
use core_rows::scope::{Moment, Place};
use core_rows::store::Batch;
use core_run::{Asker, NewPackWork, PackTryEnd, StartedUnder, TryRef, WaitFor, WorkId};
use proofs_harness::proptest::prelude::{BoxedStrategy, Strategy, any};
use proofs_harness::used_once::{UsedOnce, at_most_one};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const P: Purpose = Purpose::new("test.gate.session_lanes");
/// The pack whose work runs, and the pack that fills its port.
const PACK: Name = Name::new("lanes");
const FILLER: Name = Name::new("lanes_filler");
const KIND: Name = Name::new("lanes.turn");
const LEASE: u64 = 100_000_000;

/// Correlated, two lanes at once; turned over at 100 ms, retired at 300 ms.
const PAIRED: Terms = Terms {
    rotate: 100,
    lifetime: 300,
    capacity: 2,
    correlated: true,
};
/// Correlated, one lane at a time.
const SINGLE: Terms = Terms {
    rotate: 100,
    lifetime: 300,
    capacity: 1,
    correlated: true,
};
/// Not correlated: one send on a socket at a time, whatever the capacity.
const PLAIN: Terms = Terms {
    rotate: 100,
    lifetime: 300,
    capacity: 2,
    correlated: false,
};
/// The second pair: turned over at 250 ms, retired at 400 ms.
const SLOW: Terms = Terms {
    rotate: 250,
    lifetime: 400,
    capacity: 2,
    correlated: true,
};

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn place() -> Place {
    vault_place()
}

/// The test's carrier: a loopback socket for each generation the book hands out. A send answers
/// with the next cursor: the one its ticket carried and the call's own mark, so a cursor shows
/// every call it went on from.
#[derive(Default)]
struct Loopback {
    carried: BTreeMap<u64, Vec<String>>,
    closed: BTreeSet<u64>,
}

impl Loopback {
    fn send(&mut self, ticket: &Ticket, call: &str) -> Vec<u8> {
        assert!(
            !self.closed.contains(&ticket.socket),
            "a closed socket carries nothing: {call}"
        );
        self.carried
            .entry(ticket.socket)
            .or_default()
            .push(call.to_string());
        let mut next = ticket.cursor.clone().unwrap_or_default();
        next.extend_from_slice(call.as_bytes());
        next.push(b'/');
        next
    }

    /// The sockets a sweep names are closed, each once.
    fn close(&mut self, gone: Vec<u64>) {
        for generation in gone {
            assert!(self.closed.insert(generation), "a socket is closed once");
        }
    }
}

/// The default opaque binding revision used when a step does not vary the binding.
fn rev(label: &str) -> Id {
    id(&format!("binding:{label}"))
}

/// A lane for `call` under `binding_revision` at `ms`, going on from `after`.
fn reserve_under(
    gate: &mut Gate,
    lanes: &Scope,
    binding_revision: Id,
    call: &str,
    ms: u64,
    terms: Terms,
    after: Option<&str>,
) -> Ticket {
    let ticket = SessionBook::reserve(
        gate,
        lanes,
        binding_revision,
        id(call),
        ms,
        terms,
        after.map(id),
    );
    ticket.unwrap_or_else(|| panic!("{call} has a lane"))
}

/// A lane for `call` under the default binding revision at `ms`, going on from `after`.
fn reserve(
    gate: &mut Gate,
    lanes: &Scope,
    call: &str,
    ms: u64,
    terms: Terms,
    after: Option<&str>,
) -> Ticket {
    let ticket = super::reserve(
        gate,
        lanes,
        rev("default"),
        id(call),
        ms,
        terms,
        after.map(id),
    );
    ticket.unwrap_or_else(|| panic!("{call} has a lane"))
}

/// One send of `call` under `binding_revision` at `ms`: reserved, carried over the loopback,
/// finished with the cursor it was answered.
fn send_under(
    gate: &mut Gate,
    wire: &mut Loopback,
    lanes: &Scope,
    binding_revision: Id,
    call: &str,
    ms: u64,
    after: Option<&str>,
) -> Ticket {
    let ticket = reserve_under(gate, lanes, binding_revision, call, ms, PAIRED, after);
    let cursor = wire.send(&ticket, call);
    assert!(
        SessionBook::finish(gate, &ticket, Some(cursor)),
        "{call}: its lane is released"
    );
    ticket
}

/// One send of `call` under the default binding revision at `ms`: reserved, carried over the
/// loopback, finished with the cursor it was answered.
fn send(
    gate: &mut Gate,
    wire: &mut Loopback,
    lanes: &Scope,
    call: &str,
    ms: u64,
    after: Option<&str>,
) -> Ticket {
    let ticket = reserve(gate, lanes, call, ms, PAIRED, after);
    let cursor = wire.send(&ticket, call);
    assert!(
        SessionBook::finish(gate, &ticket, Some(cursor)),
        "{call}: its lane is released"
    );
    ticket
}

/// A vault of start C in `vault`, its keystore in `keys`: each open is a fresh boot over the same
/// rows.
fn open(vault: &Path, keys: &Path) -> Gate {
    let keystore = core_secret::Keystore::open(keys).expect("the keystore opens");
    let args = OpenArgs {
        store: StoreAt::Folder(vault.join("vault")),
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

/// The test's own rows: one commit through the door, by the first person.
fn write(gate: &mut Gate, what: &str, batch: Batch, ms: u64) {
    let person = gate
        .folded
        .people
        .first_person()
        .expect("the first commit wrote a first person");
    let call = CallId::of(&[b"session lanes", what.as_bytes()]);
    let verb = Name::new("gate.trial_write");
    let plan = plan_of(
        call,
        verb,
        Holder::person(person),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    crate::commit::commit_at(gate, plan, at(ms)).unwrap_or_else(|r| panic!("{what} lands: {r}"));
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

/// The pack's own work under `key`, enqueued by the act `act` with the input every work here has;
/// its open try runs. Enqueued again after its work failed, it is the ask for the next try, under
/// that act.
fn enqueue(gate: &mut Gate, key: &str, act: &str, ms: u64) -> (WorkId, TryRef) {
    let new = NewPackWork {
        pack: &PACK,
        kind: &KIND,
        may_be_taken_again: true,
        tried_again_on: &[],
        key: key.as_bytes(),
        bytes: b"the same input",
        place: place(),
        started_under: StartedUnder {
            act: id(act),
            grant: None,
        },
        asker: Some(Asker::Person(id("ann"))),
        started_by: Some(pack_holder(&PACK)),
    };
    let view = gate.store.snapshot();
    let batch = core_run::enqueue_pack_work(&view, &here(gate, ms), new, LEASE).expect("queued");
    write(gate, &format!("enqueue {key} under {act}"), batch, ms);
    let work = core_run::pack_work_id(&PACK, &KIND, key.as_bytes());
    (work, running(gate, work, ms))
}

/// The open try of `work`, claimed and started by this boot's worker.
fn running(gate: &mut Gate, work: WorkId, ms: u64) -> TryRef {
    let open = core_run::read_work(&gate.store.snapshot(), work).and_then(|row| row.open_try());
    let try_id = open.expect("an open try");
    let view = gate.store.snapshot();
    let claim = core_run::claim(&view, &here(gate, ms), try_id, worker(gate), LEASE, None);
    write(
        gate,
        &format!("claim {try_id:?}"),
        claim.expect("claimed"),
        ms,
    );
    let view = gate.store.snapshot();
    let at_try = core_run::read_try(&view, try_id)
        .expect("the try")
        .reference();
    let started = core_run::start(&view, &here(gate, ms), at_try, &worker(gate), true, None);
    let Ok(core_run::Started::Running(batch)) = started else {
        panic!("the try runs: {started:?}")
    };
    write(gate, &format!("start {try_id:?}"), batch, ms);
    core_run::read_try(&gate.store.snapshot(), try_id)
        .expect("the try")
        .reference()
}

/// The running try `at_try` of `work` ends `how`.
fn end(gate: &mut Gate, work: WorkId, at_try: TryRef, how: PackTryEnd, ms: u64) {
    let view = gate.store.snapshot();
    let ended = core_run::pack_try_ended(&view, &here(gate, ms), work, at_try, &worker(gate), how);
    write(
        gate,
        &format!("end {:?}", at_try.try_id),
        ended.expect("the try ends"),
        ms,
    );
}

/// The running try ends asking to be tried again, and the core makes the next try of the same work;
/// it runs.
fn tried_again(gate: &mut Gate, work: WorkId, at_try: TryRef, ms: u64) -> TryRef {
    let how = PackTryEnd::TryAgain {
        not_before: Moment(ms),
        left: Vec::new(),
    };
    end(gate, work, at_try, how, ms);
    let next = core_run::next_try(&gate.store.snapshot(), &here(gate, ms), work, Asker::Core);
    write(
        gate,
        &format!("the try after {:?}", at_try.try_id),
        next.expect("the next try").1,
        ms,
    );
    running(gate, work, ms)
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
    let verb = gate
        .verbs
        .get(&Name::new("memory.search"))
        .expect("a verb of the core");
    let mut row = verb.clone();
    row.owner = owner.clone();
    Flight {
        call: CallId::of(&[call.as_bytes()]),
        row,
        origin,
        actor,
        request: id(call),
        input: b"the same input".to_vec(),
        place: place(),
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

/// An act the body of `outer` called, carried as `GateCalls::inner_act` hands it on: called by the
/// pack, proved by the outer act's holders, with the outer act's run of the act, its try, what made
/// its words, and the run the Gate named for the outer act (`run_body`'s `in_run`). A fill of a
/// port another pack fills, or a verb of the pack's own.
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

/// The act a call from outside becomes, as `admit` makes it: the first person's own, proved by this
/// one machine.
fn direct(gate: &Gate, call: &str) -> Flight {
    let person = gate.folded.people.first_person().expect("the first person");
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
    let bytes = postcard::to_allocvec(row).expect("the row encodes");
    postcard::from_bytes(&bytes).expect("and its bytes read")
}

/// The fill held as `held::hold_act` keeps it: its origin frozen with the run it belongs to, or, as
/// a row written before the runs were kept, without. Read back from the bytes of its row.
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

/// The act `turn` kept waiting on the held fill `on`, as `waiting::keep_under` keeps it (with the
/// run it belongs to, or as a row written before, without), read back from its row's bytes.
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

/// The waiting act run again as `run_again` makes it from its row, now that the fill it waited on
/// is decided.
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

#[test]
fn run_lanes() {
    let (vault, keys) = (
        tempfile::tempdir().expect("a folder"),
        tempfile::tempdir().expect("a folder"),
    );
    let mut gate = open(vault.path(), keys.path());
    let mut wire = Loopback::default();
    let (work, second, run, held) = one_run_one_connection(&mut gate, &mut wire);
    disjoint_lanes(&mut gate, &mut wire, &run);
    a_waiting_try_goes_on_in_its_run(&mut gate, &mut wire);
    a_new_act_is_a_new_run(&mut gate, &mut wire, (work, second), &run, held);
    turnover(&mut gate, "turnover at 100 of 300", PAIRED, 20_000);
    turnover(&mut gate, "turnover at 250 of 400", SLOW, 1_000);
    occupancy(&mut gate, &mut wire);
    late_releases(&mut gate);
    retirement(&mut gate, &mut wire);
    a_call_from_outside_retires_its_lanes(&mut gate);
    let before = before_a_boot(&mut gate, &mut wire);
    drop(gate);
    let mut gate = open(vault.path(), keys.path());
    after_a_boot(&mut gate, &mut wire, before);
    stale_finish_after_lane_reuse(&mut gate);
    retired_close_notifications_are_not_dropped(&mut gate);
    rejected_reserve_ages_existing_sockets(&mut gate);
    stale_nested_fill_does_not_join_restarted_work(&mut gate);
    concurrent_sockets_exceed_256(&mut gate);
    real_gate_end_to_end();
}

/// The tries of one live work, a fill try 1's body started on a port another pack fills, an act of
/// the pack's own try 1's body called, the fill held and resumed, and that act, which waited on it,
/// run again: one run, one connection, one chain of cursors. What the Gate hands those acts besides
/// (the run of the act, the try, what made the words) is as it was, and rows written before the
/// runs were kept read as before and share nothing.
fn one_run_one_connection(
    gate: &mut Gate,
    wire: &mut Loopback,
) -> (WorkId, TryRef, Scope, HeldAct) {
    let (work, first) = enqueue(gate, "the run", "the act that started it", 10_000);
    let try_1 = try_of(gate, work, "try 1");
    let run = scope(gate, &try_1, place()).expect("a try of live work names its run");
    assert_eq!(
        run.run,
        RunScope::Work {
            work: work.0,
            act: id("the act that started it")
        }
    );
    let asked = send(gate, wire, &run, "try 1 asks", 10_000, None);
    // The filler is another pack: the run of the act stops at it, the lanes do not.
    let fill = inner(gate, &try_1, "the fill", true);
    assert_eq!(
        scope(gate, &fill, place()),
        Some(run.clone()),
        "the fill sends in the run"
    );
    assert_eq!(
        (fill.run_of_act(gate), fill.work_of_try()),
        (None, Some(work))
    );
    let turn = inner(gate, &try_1, "the turn", false);
    assert!(
        turn.run_of_act(gate).is_some(),
        "an act of the run's own pack is told the run"
    );
    assert_eq!(turn.run_of_act(gate), try_1.run_of_act(gate));
    let filled = send(
        gate,
        wire,
        &run,
        "the fill asks",
        10_010,
        Some("try 1 asks"),
    );
    assert_eq!(
        (filled.socket, filled.cursor.as_deref()),
        (asked.socket, Some(&b"try 1 asks/"[..]))
    );
    // The fill is held, and the turn waits on it: each frozen with the run, and as a row written
    // before.
    let (held, old_held) = (hold(gate, &fill, true), hold(gate, &fill, false));
    let (waiting, old_waiting) = (
        wait(gate, &turn, &held, true),
        wait(gate, &turn, &held, false),
    );
    assert_eq!(
        (held.origin.scope(), waiting.origin.scope()),
        (Some(run.run), Some(run.run))
    );
    assert_eq!(
        (old_held.origin.scope(), old_waiting.origin.scope()),
        (None, None)
    );
    assert_eq!(
        held.origin.called_by(),
        Some(PACK),
        "the case around the act gives what it gave"
    );
    assert_eq!(held.origin.outer(), Some(try_1.call));
    assert!(held.origin.rows_stand(&gate.store.snapshot()) && held.origin.named_rows().is_empty());
    assert_eq!(
        FrozenOrigin::freeze(&held.origin.thaw()),
        FrozenOrigin::freeze(&fill.origin)
    );
    // Try 1 ends asking to be tried again (a try waits on no held act); the core makes try 2.
    let second = tried_again(gate, work, first, 10_020);
    let try_2 = try_of(gate, work, "try 2");
    assert_eq!(
        scope(gate, &try_2, place()),
        Some(run.clone()),
        "the next try: the same run"
    );
    let again = send(
        gate,
        wire,
        &run,
        "try 2 asks",
        10_030,
        Some("the fill asks"),
    );
    // The fill, resumed: still a step of no try, told no run of the act, handed what it was handed.
    let resumed = resume(gate, held.clone());
    let old_resumed = resume(gate, old_held);
    assert_eq!(
        scope(gate, &resumed, place()),
        Some(run.clone()),
        "it goes on in its run"
    );
    assert_eq!(
        scope(gate, &old_resumed, place()),
        None,
        "a row written before shares no lane"
    );
    assert_eq!(
        (resumed.run_of_act(gate), resumed.work_of_try()),
        (None, None)
    );
    let view = gate.store.snapshot();
    let handed = (
        made_with::handed_on(&view, &resumed),
        made_with::handed_on(&view, &old_resumed),
    );
    assert_eq!(
        handed.0, handed.1,
        "the run hands on nothing of what made the words"
    );
    let resumed_asks = send(
        gate,
        wire,
        &run,
        "the fill asks again",
        10_040,
        Some("try 2 asks"),
    );
    // The turn runs again in the run; one written before goes on in none.
    let turn_again = run_again(gate, waiting);
    assert_eq!(scope(gate, &turn_again, place()), Some(run.clone()));
    assert_eq!(scope(gate, &run_again(gate, old_waiting), place()), None);
    let last = send(
        gate,
        wire,
        &run,
        "the turn asks",
        10_050,
        Some("the fill asks again"),
    );
    let one = [again.socket, resumed_asks.socket, last.socket];
    assert_eq!(one, [asked.socket; 3], "one connection");
    let lane = [&filled, &again, &resumed_asks, &last].map(|sent| (sent.socket, sent.lane));
    assert_eq!(
        lane,
        [(asked.socket, asked.lane); 4],
        "the sends of one run reserve the same session lane"
    );
    let calls = [
        "try 1 asks",
        "the fill asks",
        "try 2 asks",
        "the fill asks again",
        "the turn asks",
    ];
    assert_eq!(wire.carried[&asked.socket], calls.map(String::from));
    let chain = b"try 1 asks/the fill asks/try 2 asks/the fill asks again/";
    assert_eq!(
        last.cursor.as_deref(),
        Some(&chain[..]),
        "one chain of cursors"
    );
    (work, second, run, held)
}

/// What shares no lane with the run: a lookalike work (another work under the same act, of the same
/// pack, kind, input and place), another revision of the binding, and two calls from outside one
/// after the other. None of them is handed a cursor of another, and none spends one.
fn disjoint_lanes(gate: &mut Gate, wire: &mut Loopback, run: &Scope) {
    let (look, _) = enqueue(gate, "a lookalike", "the act that started it", 10_060);
    let lookalike =
        scope(gate, &try_of(gate, look, "the lookalike's try"), place()).expect("a run");
    assert_eq!(
        lookalike.run,
        RunScope::Work {
            work: look.0,
            act: id("the act that started it")
        }
    );
    let theirs = send(
        gate,
        wire,
        &lookalike,
        "the lookalike asks",
        10_060,
        Some("the turn asks"),
    );
    let ours = send(
        gate,
        wire,
        run,
        "the run asks on",
        10_061,
        Some("the turn asks"),
    );
    assert_ne!(theirs.socket, ours.socket);
    assert_eq!(
        theirs.cursor, None,
        "no cursor of another run, though it names its call"
    );
    assert!(
        ours.cursor.is_some(),
        "and the run's own was not spent by it"
    );
    let (rev_1, rev_2) = (rev("revision 1"), rev("revision 2"));
    let first = send_under(
        gate,
        wire,
        run,
        rev_1,
        "under revision 1",
        10_070,
        Some("the run asks on"),
    );
    let second = send_under(
        gate,
        wire,
        run,
        rev_2,
        "under revision 2",
        10_071,
        Some("under revision 1"),
    );
    assert_ne!((first.socket, second.socket), (ours.socket, first.socket));
    assert_eq!(
        (first.cursor, second.cursor),
        (None, None),
        "a changed binding revision gets other lanes and inherits no cursor"
    );
    let (a, b) = (
        direct(gate, "a call from outside"),
        direct(gate, "another call from outside"),
    );
    let (to_a, to_b) = (
        scope(gate, &a, place()).expect("a"),
        scope(gate, &b, place()).expect("b"),
    );
    assert_eq!(to_a.run, RunScope::Direct { outer: a.call });
    let sent_a = send(gate, wire, &to_a, "the first call sends", 10_080, None);
    let sent_b = send(
        gate,
        wire,
        &to_b,
        "the second call sends",
        10_081,
        Some("the first call sends"),
    );
    assert_ne!(sent_a.socket, sent_b.socket);
    assert_eq!(sent_b.cursor, None);
    let (end_a, end_b) = (direct_run(gate, &a), direct_run(gate, &b));
    let ended = CallAnswer::Refused {
        refusal: Refusal::new(Name::new("test.done"), "ended"),
        receipt: None,
    };
    retire_direct(gate, end_a, a.call, &ended);
    retire_direct(gate, end_b, b.call, &ended);
    let gone = SessionBook::sweep(gate);
    assert!(
        gone.contains(&sent_a.socket) && gone.contains(&sent_b.socket),
        "each ends with its call"
    );
    assert!(
        !gone.contains(&second.socket),
        "and the run's active lanes stay"
    );
    wire.close(gone);
}

/// A try's own act that waits on the fill its body started, held: it is kept waiting with its run
/// (frozen, a try's origin is the host's and names no work), and run again it goes on in that run,
/// on the run's session lane from the cursor it left, told no run of the act and no try, as before.
/// Kept as a row written before, it runs again in none. A job's firing of the same work keeps no
/// run: its frozen origin names the work itself, as the tick reads it, and gives the run again.
fn a_waiting_try_goes_on_in_its_run(gate: &mut Gate, wire: &mut Loopback) {
    let (work, _) = enqueue(gate, "a waiting try", "the act that started it", 11_000);
    let try_1 = try_of(gate, work, "the waiting try");
    let run = scope(gate, &try_1, place()).expect("a try of live work names its run");
    let asked = send(gate, wire, &run, "the waiting try asks", 11_000, None);
    let held = hold(gate, &inner(gate, &try_1, "its fill", true), true);
    let (waits, old_waits) = (
        wait(gate, &try_1, &held, true),
        wait(gate, &try_1, &held, false),
    );
    assert_eq!(
        (waits.origin.scope(), old_waits.origin.scope()),
        (Some(run.run), None),
        "kept with its run"
    );
    let job = Origin::Job {
        pack: PACK,
        job: Name::new("lanes.job"),
        work: work.0,
    };
    let firing = act(
        gate,
        "a firing",
        &PACK,
        job,
        ProvedActor::Pack(PACK),
        FromOuter::default(),
    );
    let frozen = FrozenOrigin::freeze(&firing.origin).scoped(kept(gate, &firing));
    assert_eq!(
        run_of(gate, &firing),
        Some(run.run),
        "a firing's run is its work's"
    );
    assert!(
        matches!(frozen, FrozenOrigin::Job { work: kept_work, .. } if kept_work == work.0),
        "and its frozen origin is the job's as it was"
    );
    let again = run_again(gate, waits);
    assert_eq!(
        named(&again),
        Some(run.run),
        "run again, it names the run it kept"
    );
    assert_eq!(
        scope(gate, &again, place()),
        Some(run.clone()),
        "and goes on in it"
    );
    assert_eq!((again.run_of_act(gate), again.work_of_try()), (None, None));
    assert_eq!(
        scope(gate, &run_again(gate, old_waits), place()),
        None,
        "a row written before goes on in none"
    );
    let on = send(
        gate,
        wire,
        &run,
        "the waiting try asks again",
        11_010,
        Some("the waiting try asks"),
    );
    assert_eq!(
        (on.socket, on.lane, on.cursor.as_deref()),
        (
            asked.socket,
            asked.lane,
            Some(&b"the waiting try asks/"[..])
        ),
        "on the run's session lane"
    );
}

/// Try 2 is refused for good: its work stands failed, so its lanes are retired and it gets none.
/// The pack's body asks for the same work again: a new starting act, a new run that inherits
/// nothing, and the fill held in the run before goes on in none.
fn a_new_act_is_a_new_run(
    gate: &mut Gate,
    wire: &mut Loopback,
    (work, second): (WorkId, TryRef),
    run: &Scope,
    held: HeldAct,
) {
    let late = send(gate, wire, run, "try 2 asks once more", 12_000, None);
    let word = Name::new("lanes.refused");
    end(
        gate,
        work,
        second,
        PackTryEnd::Refused {
            word,
            not_before: Moment(12_000),
        },
        12_000,
    );
    assert_eq!(
        run_of(gate, &try_of(gate, work, "after the refusal")),
        None,
        "failed work runs no more"
    );
    let none = SessionBook::reserve(
        gate,
        run,
        rev("default"),
        id("after the refusal"),
        12_000,
        PAIRED,
        None,
    );
    assert_eq!(none, None, "its scope gets no lane");
    let gone = SessionBook::sweep(gate);
    assert!(
        gone.contains(&late.socket),
        "a young socket of a run that ended is retired"
    );
    wire.close(gone);
    let (same, _) = enqueue(gate, "the run", "a new act", 12_010);
    assert_eq!(same, work, "the same work, asked again");
    let fresh = scope(gate, &try_of(gate, work, "try 3"), place()).expect("the work runs again");
    assert_eq!(
        fresh.run,
        RunScope::Work {
            work: work.0,
            act: id("a new act")
        }
    );
    let sent = send(
        gate,
        wire,
        &fresh,
        "try 3 asks",
        12_020,
        Some("try 2 asks once more"),
    );
    assert_eq!(sent.cursor, None, "the new run inherits no cursor");
    assert_eq!(
        scope(gate, &resume(gate, held), place()),
        None,
        "the fill held before goes on in no run"
    );
}

/// One pair of terms from `base`: below its rotation a send goes on the same socket; from it the
/// socket takes no new lane, its busy lane drains, and the send that asks gets a new socket; at its
/// lifetime a socket goes, busy lanes and all, and a late release of one finds nothing.
fn turnover(gate: &mut Gate, key: &str, terms: Terms, base: u64) {
    let (work, _) = enqueue(gate, key, "the act that started it", base);
    let lanes = scope(gate, &try_of(gate, work, key), place()).expect("a run");
    let call = |n: u8| format!("{key}: send {n}");
    let first = reserve(gate, &lanes, &call(1), base, terms, None);
    assert!(SessionBook::finish(gate, &first, Some(b"1".to_vec())));
    let below = reserve(
        gate,
        &lanes,
        &call(2),
        base + terms.rotate - 1,
        terms,
        Some(&call(1)),
    );
    assert_eq!(
        (below.socket, below.lane, below.cursor.as_deref()),
        (first.socket, first.lane, Some(&b"1"[..])),
        "reused below the rotation: the same session lane"
    );
    let replaced = reserve(gate, &lanes, &call(3), base + terms.rotate, terms, None);
    assert_ne!(
        replaced.socket, first.socket,
        "at the rotation a new socket replaces it"
    );
    let swept = SessionBook::sweep(gate);
    assert!(
        !swept.contains(&first.socket),
        "a socket with a busy lane drains"
    );
    assert!(SessionBook::finish(gate, &below, None), "its lane drains");
    let drained = SessionBook::sweep(gate);
    assert!(drained.contains(&first.socket) && !drained.contains(&replaced.socket));
    let past = base + terms.rotate + terms.lifetime;
    let next = reserve(gate, &lanes, &call(4), past, terms, None);
    assert_ne!(
        next.socket, replaced.socket,
        "at its lifetime the socket goes"
    );
    assert!(
        !SessionBook::finish(gate, &replaced, None),
        "busy lanes and all"
    );
    assert!(SessionBook::sweep(gate).contains(&replaced.socket));
    assert!(SessionBook::finish(gate, &next, None));
}

/// Parallel occupancy under the terms: correlated sends share a socket up to its capacity; one at a
/// time, or not correlated, a concurrent start takes another socket, and sends one after another
/// share one lane. A free lane is handed again: a call that goes on from another takes the lane it
/// ended on. Two calls that go on from one call: one goes on from its cursor on that lane, the
/// other starts afresh on another.
fn occupancy(gate: &mut Gate, wire: &mut Loopback) {
    let (work, _) = enqueue(gate, "occupancy", "the act that started it", 22_000);
    let lanes = scope(gate, &try_of(gate, work, "occupancy"), place()).expect("a run");
    let t = 22_000;
    let (x, y) = (
        reserve(gate, &lanes, "x", t, PAIRED, None),
        reserve(gate, &lanes, "y", t, PAIRED, None),
    );
    let z = reserve(gate, &lanes, "z", t, PAIRED, None);
    assert_eq!(
        [(x.socket, x.lane), (y.socket, y.lane)],
        [(x.socket, 0), (x.socket, 1)],
        "two concurrent starts, two lanes of one socket"
    );
    assert_ne!(z.socket, x.socket, "at capacity a third takes another");
    assert!(SessionBook::finish(gate, &x, Some(b"x/".to_vec())));
    let x_on = reserve(gate, &lanes, "x goes on", t, PAIRED, Some("x"));
    assert_eq!(
        (x_on.socket, x_on.lane, x_on.cursor.as_deref()),
        (x.socket, x.lane, Some(&b"x/"[..])),
        "a free lane is handed again: the same session lane"
    );
    for ticket in [&x_on, &y, &z] {
        assert!(SessionBook::finish(gate, ticket, None));
    }
    let single_rev = rev("one at once");
    let (p, q) = (
        reserve_under(gate, &lanes, single_rev, "p", t, SINGLE, None),
        reserve_under(gate, &lanes, single_rev, "q", t, SINGLE, None),
    );
    assert_ne!(p.socket, q.socket, "capacity 1: another socket");
    for ticket in [&p, &q] {
        assert!(SessionBook::finish(gate, ticket, None));
    }
    let plain_rev = rev("not correlated");
    let (r, s) = (
        reserve_under(gate, &lanes, plain_rev, "r", t, PLAIN, None),
        reserve_under(gate, &lanes, plain_rev, "s", t, PLAIN, None),
    );
    assert_ne!(
        r.socket, s.socket,
        "not correlated: another socket, whatever the capacity"
    );
    for ticket in [&r, &s] {
        assert!(SessionBook::finish(gate, ticket, None));
    }
    let then = reserve_under(gate, &lanes, plain_rev, "one after another", t, PLAIN, None);
    assert!(
        [r.socket, s.socket].contains(&then.socket) && then.lane == 0,
        "one after another they share one lane"
    );
    assert!(SessionBook::finish(gate, &then, None));
    let from = send(gate, wire, &lanes, "the call two go on from", t, None);
    let one = reserve(
        gate,
        &lanes,
        "one goes on",
        t,
        PAIRED,
        Some("the call two go on from"),
    );
    let other = reserve(
        gate,
        &lanes,
        "another goes on",
        t,
        PAIRED,
        Some("the call two go on from"),
    );
    assert_eq!(
        (one.socket, one.lane, one.cursor.as_deref()),
        (
            from.socket,
            from.lane,
            Some(&b"the call two go on from/"[..])
        )
    );
    assert_eq!(
        (
            other.cursor.as_deref(),
            (other.socket, other.lane) == (one.socket, one.lane)
        ),
        (None, false),
        "never two continuations of one call as one chain"
    );
    assert!(
        SessionBook::finish(gate, &one, Some(b"one/".to_vec()))
            && SessionBook::finish(gate, &other, None)
    );
    // A late second continuation of the spent predecessor starts on another lane without clobbering
    // `one`'s waiting cursor on lane 0.
    let late_fork = reserve(
        gate,
        &lanes,
        "late fork from spent predecessor",
        t,
        PAIRED,
        Some("the call two go on from"),
    );
    assert_eq!(late_fork.cursor, None);
    let cont_one = reserve(
        gate,
        &lanes,
        "continues one",
        t,
        PAIRED,
        Some("one goes on"),
    );
    assert_eq!(
        (cont_one.socket, cont_one.lane, cont_one.cursor.as_deref()),
        (one.socket, one.lane, Some(&b"one/"[..])),
        "active continuation cursor stays intact"
    );
    assert!(
        SessionBook::finish(gate, &late_fork, None) && SessionBook::finish(gate, &cont_one, None)
    );
}

/// A late release of an old generation, and a duplicate of it, change nothing: the replacement's
/// lane, with the same number, stays busy and keeps its own cursor, and nothing the late one
/// brought is gone on from. A duplicate release of the replacement changes nothing either.
fn late_releases(gate: &mut Gate) {
    let (work, _) = enqueue(gate, "late releases", "the act that started it", 23_000);
    let lanes = scope(gate, &try_of(gate, work, "late releases"), place()).expect("a run");
    let old = reserve(gate, &lanes, "the old send", 23_000, SINGLE, None);
    let t = 23_000 + SINGLE.lifetime;
    let new = reserve(gate, &lanes, "the new send", t, SINGLE, None);
    assert_eq!((new.lane, old.lane), (0, 0), "the same lane number");
    assert_ne!(new.socket, old.socket, "on a socket of another generation");
    for word in ["a late release", "a duplicate of the late release"] {
        let late = Some(word.as_bytes().to_vec());
        assert!(!SessionBook::finish(gate, &old, late), "{word}");
    }
    let other = reserve(gate, &lanes, "a concurrent send", t, SINGLE, None);
    assert_ne!(
        other.socket, new.socket,
        "the replacement's lane was not freed"
    );
    assert!(SessionBook::finish(
        gate,
        &new,
        Some(b"the new cursor".to_vec())
    ));
    assert!(
        !SessionBook::finish(gate, &new, Some(b"a duplicate".to_vec())),
        "a duplicate release"
    );
    let after_new = reserve(
        gate,
        &lanes,
        "after the new",
        t,
        SINGLE,
        Some("the new send"),
    );
    assert_eq!(
        (
            after_new.socket,
            after_new.lane,
            after_new.cursor.as_deref()
        ),
        (new.socket, new.lane, Some(&b"the new cursor"[..])),
        "neither the late releases nor the duplicate updated the replacement lane"
    );
    assert!(SessionBook::finish(gate, &after_new, None));
    let after_old = reserve(
        gate,
        &lanes,
        "after the old",
        t,
        SINGLE,
        Some("the old send"),
    );
    assert_eq!(
        (after_old.socket, after_old.cursor.as_deref()),
        (new.socket, None),
        "the late releases left nothing to go on from"
    );
    assert!(SessionBook::finish(gate, &after_old, None) && SessionBook::finish(gate, &other, None));
    late_release_across_binding_revisions(gate, &lanes, t);
}

/// Design Ruling 20261219-1313 proof 3: a late `finish` of a `Ticket` taken under an old
/// `binding_revision` returns `false` and frees or updates nothing under the new revision — whether
/// the old ticket's socket expired, was retired, or was already finished.
fn late_release_across_binding_revisions(gate: &mut Gate, lanes: &Scope, base: u64) {
    let (old_rev, new_rev) = (rev("old revision"), rev("new revision"));
    // 0. In-flight ticket under old_rev when binding_revision changes to new_rev:
    //    late finish of the old-revision ticket returns false and leaves new_rev's lane untouched.
    let inflight_old = reserve_under(gate, lanes, old_rev, "old rev inflight", base, SINGLE, None);
    let switched_new = reserve_under(
        gate,
        lanes,
        new_rev,
        "new rev switched",
        base + 1,
        SINGLE,
        Some("old rev inflight"),
    );
    assert_eq!((switched_new.lane, inflight_old.lane), (0, 0));
    assert_ne!(switched_new.socket, inflight_old.socket);
    assert_eq!(switched_new.cursor, None);
    assert!(
        !SessionBook::finish(gate, &inflight_old, Some(b"stale inflight".to_vec())),
        "late finish of in-flight old-revision ticket returns false"
    );
    let switched_busy = reserve_under(
        gate,
        lanes,
        new_rev,
        "new rev switched busy",
        base + 1,
        SINGLE,
        None,
    );
    assert_ne!(
        switched_busy.socket, switched_new.socket,
        "in-flight old-revision finish did not free new revision's lane"
    );
    assert!(
        SessionBook::finish(gate, &switched_new, Some(b"switched cursor".to_vec()))
            && SessionBook::finish(gate, &switched_busy, None)
    );
    let switched_cont = reserve_under(
        gate,
        lanes,
        new_rev,
        "new rev switched cont",
        base + 1,
        SINGLE,
        Some("new rev switched"),
    );
    assert_eq!(
        (
            switched_cont.socket,
            switched_cont.lane,
            switched_cont.cursor.as_deref()
        ),
        (
            switched_new.socket,
            switched_new.lane,
            Some(&b"switched cursor"[..])
        )
    );
    assert!(SessionBook::finish(gate, &switched_cont, None));

    // 1. Expired socket under old_rev, replacement lane 0 active under new_rev.
    let expired = reserve_under(gate, lanes, old_rev, "old rev expired", base, SINGLE, None);
    let t_exp = base + SINGLE.lifetime;
    let active = reserve_under(gate, lanes, new_rev, "new rev active", t_exp, SINGLE, None);
    assert_eq!((active.lane, expired.lane), (0, 0), "same lane number");
    assert_ne!(active.socket, expired.socket, "distinct socket generations");
    assert!(
        !SessionBook::finish(gate, &expired, Some(b"stale from old rev".to_vec())),
        "late finish of expired old-revision ticket returns false"
    );
    let busy_check = reserve_under(
        gate,
        lanes,
        new_rev,
        "new rev busy check",
        t_exp,
        SINGLE,
        None,
    );
    assert_ne!(
        busy_check.socket, active.socket,
        "late old-revision finish did not free the new revision's lane"
    );
    assert!(SessionBook::finish(
        gate,
        &active,
        Some(b"new rev cursor".to_vec())
    ));
    let cont = reserve_under(
        gate,
        lanes,
        new_rev,
        "new rev continues",
        t_exp,
        SINGLE,
        Some("new rev active"),
    );
    assert_eq!(
        (cont.socket, cont.lane, cont.cursor.as_deref()),
        (active.socket, active.lane, Some(&b"new rev cursor"[..])),
        "new revision's cursor was untouched by the old-revision late finish"
    );
    assert!(SessionBook::finish(gate, &cont, None) && SessionBook::finish(gate, &busy_check, None));

    // 2. Retired socket under old_rev, new active lane 0 under new_rev.
    let rev_a = rev("rev before retire");
    let rev_b = rev("rev after retire");
    let retired_old = reserve_under(gate, lanes, rev_a, "old before retire", t_exp, SINGLE, None);
    SessionBook::retire(gate, lanes);
    let fresh_new = reserve_under(gate, lanes, rev_b, "new after retire", t_exp, SINGLE, None);
    assert_eq!((fresh_new.lane, retired_old.lane), (0, 0));
    assert!(
        !SessionBook::finish(gate, &retired_old, Some(b"retired old rev".to_vec())),
        "late finish of retired old-revision ticket returns false"
    );
    let concurrent = reserve_under(
        gate,
        lanes,
        rev_b,
        "new rev concurrent",
        t_exp,
        SINGLE,
        None,
    );
    assert_ne!(
        concurrent.socket, fresh_new.socket,
        "retired old-revision finish did not free new revision's lane"
    );
    assert!(
        SessionBook::finish(gate, &fresh_new, Some(b"fresh cursor".to_vec()))
            && SessionBook::finish(gate, &concurrent, None)
    );

    // 3. Already-finished ticket under old_rev arriving late while new_rev holds lane 0.
    let dup_old = reserve_under(gate, lanes, rev_a, "old finished", t_exp, SINGLE, None);
    assert!(SessionBook::finish(gate, &dup_old, Some(b"c-old".to_vec())));
    let live_new = reserve_under(gate, lanes, rev_b, "new live", t_exp, SINGLE, None);
    assert!(
        !SessionBook::finish(gate, &dup_old, Some(b"dup old rev".to_vec())),
        "duplicate late finish of old-revision ticket returns false"
    );
    let check_live = reserve_under(gate, lanes, rev_b, "new live check", t_exp, SINGLE, None);
    assert_ne!(
        check_live.socket, live_new.socket,
        "duplicate old-revision finish did not free new revision's lane"
    );
    assert!(
        SessionBook::finish(gate, &live_new, Some(b"live cursor".to_vec()))
            && SessionBook::finish(gate, &check_live, None)
    );
    let cont_new = reserve_under(
        gate,
        lanes,
        rev_b,
        "new live continues",
        t_exp,
        SINGLE,
        Some("new live"),
    );
    assert_eq!(
        cont_new.cursor.as_deref(),
        Some(&b"live cursor"[..]),
        "new revision's cursor stays intact"
    );
    assert!(SessionBook::finish(gate, &cont_new, None));
}

/// A run's sockets are retired when its open try is paused, when it is stopped and when it
/// completes, and when the broker retires its run; the sweep names each socket once, and leaves a
/// run that goes on. A run that does not run gets no lane; a late release of a retired lane finds
/// nothing.
fn retirement(gate: &mut Gate, wire: &mut Loopback) {
    let t = 24_000;
    let mut runs = Vec::new();
    for key in ["paused", "stopped", "completed", "retired", "still running"] {
        let (work, at_try) = enqueue(gate, key, "the act that started it", t);
        let lanes = scope(gate, &try_of(gate, work, key), place()).expect("a run");
        let sent = send(gate, wire, &lanes, &format!("{key} sends"), t, None);
        let busy = reserve(gate, &lanes, &format!("{key} sends on"), t, PAIRED, None);
        runs.push((work, at_try, lanes, sent.socket, busy));
    }
    let [paused, stopped, completed, retired, going] = &runs[..] else {
        panic!("five runs")
    };
    let park = core_run::park(
        &gate.store.snapshot(),
        &here(gate, t),
        paused.1,
        WaitFor::Person(id("ann")),
    );
    write(gate, "a pause", park.expect("the try parks"), t);
    let cancel = core_run::cancel(&gate.store.snapshot(), &here(gate, t), stopped.0);
    write(gate, "a stop", cancel.expect("the work is cancelled"), t);
    end(gate, completed.0, completed.1, PackTryEnd::Done, t);
    let other = send_under(
        gate,
        wire,
        &retired.2,
        rev("another binding"),
        "retired sends under another binding",
        t,
        None,
    );
    let second_place = Place::whole_world(id("second place"));
    let retired_other_place = scope(
        gate,
        &try_of(gate, retired.0, "retired other place"),
        second_place,
    )
    .expect("live run at second place");
    let third_busy = reserve_under(
        gate,
        &retired_other_place,
        rev("third binding"),
        "retired busy under third binding",
        t,
        PAIRED,
        None,
    );
    // Paused, stopped and completed runs reject scope and finish immediately, even before sweep.
    for (work, _, _, _, busy) in [paused, stopped, completed] {
        assert_eq!(
            scope(gate, &try_of(gate, *work, "while halted"), place()),
            None,
            "halted run yields no scope"
        );
        assert!(
            !SessionBook::finish(gate, busy, Some(b"late halted".to_vec())),
            "finish rejects a halted run even before sweep"
        );
    }
    SessionBook::retire(gate, &retired.2);
    let gone = SessionBook::sweep(gate);
    for (_, _, _, socket, busy) in [paused, stopped, completed] {
        assert!(gone.contains(socket) && !SessionBook::finish(gate, busy, None));
    }
    assert!(
        gone.contains(&retired.3)
            && !SessionBook::finish(gate, &retired.4, None)
            && gone.contains(&other.socket)
            && gone.contains(&third_busy.socket)
            && !SessionBook::finish(gate, &third_busy, Some(b"late after retire".to_vec())),
        "retire retires a run's lanes under every binding_revision it used"
    );
    assert!(
        !gone.contains(&going.3) && SessionBook::finish(gate, &going.4, None),
        "a run that goes on"
    );
    wire.close(gone);
    for lanes in [&paused.2, &stopped.2, &completed.2] {
        assert_eq!(
            SessionBook::reserve(
                gate,
                lanes,
                rev("default"),
                id("once more"),
                t,
                PAIRED,
                None
            ),
            None
        );
    }
    let again = reserve(gate, &retired.2, "retired sends again", t, PAIRED, None);
    assert!(
        !wire.closed.contains(&again.socket),
        "a retired run that still runs opens a new socket"
    );
    assert!(SessionBook::finish(gate, &again, None));
    assert_eq!(
        SessionBook::sweep(gate),
        Vec::<u64>::new(),
        "nothing is named twice"
    );
}

/// A call from outside any work: the lanes its run holds are retired at its end, through the Gate's
/// own door.
fn a_call_from_outside_retires_its_lanes(gate: &mut Gate) {
    let stand_in = direct(gate, "a search from outside");
    let lanes = scope(gate, &stand_in, place()).expect("a call from outside names its run");
    let busy = reserve(gate, &lanes, "its send", 25_000, PAIRED, None);
    let words = Some("anything".to_string());
    let query = SearchQuery {
        words,
        vector: None,
        tables: vec![core_rows::memory::TABLE_RECORD],
        limit: 0,
    };
    let args = postcard::to_allocvec(&query).expect("the query encodes");
    let req = CallReq {
        call: stand_in.call,
        verb: Name::new("memory.search"),
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: place(),
    };
    let answer = gate.call(req, at(25_000));
    assert!(
        matches!(answer, CallAnswer::Done { .. }),
        "the call is done: {answer:?}"
    );
    assert!(
        !SessionBook::finish(gate, &busy, None),
        "its end retired its lanes"
    );
    assert!(SessionBook::sweep(gate).contains(&busy.socket));
}

/// Before a fresh boot: a live run that holds one lane busy and leaves a finished cursor on a
/// different lane of the same socket.
fn before_a_boot(gate: &mut Gate, wire: &mut Loopback) -> (WorkId, Scope, Ticket, Id) {
    let (work, _) = enqueue(gate, "across a boot", "the act that started it", 26_000);
    let before = scope(gate, &try_of(gate, work, "before the boot"), place()).expect("a run");
    let kept = reserve(gate, &before, "kept across the boot", 26_000, PAIRED, None);
    let sent = send(gate, wire, &before, "before the boot", 26_001, None);
    assert_eq!(sent.socket, kept.socket, "same socket before reboot");
    assert_ne!(
        sent.lane, kept.lane,
        "finished cursor stays on a different lane from the busy ticket"
    );
    (work, before, kept, gate.boot)
}

/// A fresh boot of the same vault: no ticket or cursor of the earlier boot goes on, and the work,
/// still live, gets a fresh socket with no inherited cursor on this boot. One book told another
/// boot retires every socket of the earlier one, and two Gate instances with the same boot id get
/// disjoint socket generations.
fn after_a_boot(
    gate: &mut Gate,
    wire: &mut Loopback,
    (work, before, kept, first): (WorkId, Scope, Ticket, Id),
) {
    assert_ne!(gate.boot, first, "a fresh boot");
    assert!(
        !SessionBook::finish(gate, &kept, None),
        "no ticket of the earlier boot is released"
    );
    // The open lapsed the try of the earlier boot, and the next try of the work is ready (RN-9).
    // Probe below the 100 ms rotation boundary so idle cursors would still be live if not cleared.
    running(gate, work, 26_050);
    let after = scope(gate, &try_of(gate, work, "after the boot"), place()).expect("still live");
    assert_eq!(after.run, before.run, "the same run");
    // Reusing `before` on the fresh Gate boot inherits no old cursor and gets a fresh socket.
    let reused_scope = SessionBook::reserve(
        gate,
        &before,
        rev("default"),
        id("fresh boot with earlier scope"),
        26_050,
        PAIRED,
        Some(id("before the boot")),
    )
    .expect("live work opens a fresh socket on the new boot");
    assert_ne!(reused_scope.socket, kept.socket, "fresh socket generation");
    assert_eq!(
        reused_scope.cursor, None,
        "no cursor of the earlier boot survives a fresh boot"
    );
    assert!(SessionBook::finish(gate, &reused_scope, None));
    let sent = send(
        gate,
        wire,
        &after,
        "after the boot",
        26_050,
        Some("before the boot"),
    );
    assert_eq!(sent.cursor, None, "no cursor of the earlier boot");
    assert_eq!(
        wire.carried[&sent.socket],
        ["after the boot".to_string()],
        "a socket of its own"
    );
    let mut book = SessionBook::default();
    let (earlier, later) = (id("an earlier boot"), id("a later boot"));
    let ticket = book
        .reserve_at(
            earlier,
            &after,
            rev("default"),
            id("a send"),
            1,
            PAIRED,
            None,
        )
        .expect("a lane");
    assert!(
        !book.finish_at(later, &ticket, None, |_| true),
        "told another boot, the book holds no ticket of the first"
    );
    assert_eq!(
        book.sweep_at(later, |_| true),
        vec![ticket.socket],
        "and names its socket to close"
    );
    // Two distinct Gate instances with the same boot id never share sockets or generations.
    let mut other_book = SessionBook::default();
    let other_ticket = other_book
        .reserve_at(
            earlier,
            &after,
            rev("default"),
            id("own"),
            1,
            PAIRED,
            Some(id("a send")),
        )
        .expect("own lane");
    assert_ne!(
        other_ticket.socket, ticket.socket,
        "distinct Gate instances get disjoint socket generations even under the same boot id"
    );
    assert_eq!(
        other_ticket.cursor, None,
        "no cursor shared across instances"
    );
    assert!(
        !other_book.finish_at(earlier, &ticket, None, |_| true),
        "a ticket of another Gate instance never releases this instance's lane"
    );
    assert!(other_book.finish_at(earlier, &other_ticket, None, |_| true));
}

/// Regression 1: a duplicate or stale `finish` after lane reuse on the same healthy capacity-one
/// socket returns `false`, leaves the current holder busy, and leaves its cursor untouched.
fn stale_finish_after_lane_reuse(gate: &mut Gate) {
    let (work, _) = enqueue(gate, "lane reuse", "start reuse", 27_000);
    let lanes = scope(gate, &try_of(gate, work, "lane reuse"), place()).expect("a run");
    let first = reserve(gate, &lanes, "reuse first", 27_000, SINGLE, None);
    assert!(SessionBook::finish(gate, &first, Some(b"first/".to_vec())));
    let second = reserve(
        gate,
        &lanes,
        "reuse second",
        27_001,
        SINGLE,
        Some("reuse first"),
    );
    assert_eq!(
        (second.socket, second.lane, second.cursor.as_deref()),
        (first.socket, first.lane, Some(&b"first/"[..])),
        "continuation reuses the same capacity-one socket and lane"
    );
    assert!(
        !SessionBook::finish(gate, &first, Some(b"stale/".to_vec())),
        "duplicate finish of the earlier ticket is rejected after lane reuse"
    );
    let third = reserve(gate, &lanes, "reuse third", 27_002, SINGLE, None);
    assert_ne!(
        third.socket, second.socket,
        "stale finish did not free the lane while the new holder is busy"
    );
    assert!(
        SessionBook::finish(gate, &second, Some(b"second/".to_vec())),
        "the real holder still finishes cleanly"
    );
    let fourth = reserve(
        gate,
        &lanes,
        "reuse fourth",
        27_003,
        SINGLE,
        Some("reuse second"),
    );
    assert_eq!(
        (fourth.socket, fourth.lane, fourth.cursor.as_deref()),
        (second.socket, second.lane, Some(&b"second/"[..])),
        "the real holder's cursor was not overwritten by the stale finish"
    );
    assert!(SessionBook::finish(gate, &fourth, None) && SessionBook::finish(gate, &third, None));
    let repeated_a = reserve(gate, &lanes, "repeated call", 27_004, SINGLE, None);
    assert!(SessionBook::finish(gate, &repeated_a, None));
    let repeated_b = reserve(gate, &lanes, "repeated call", 27_005, SINGLE, None);
    assert_eq!(
        (repeated_b.socket, repeated_b.lane),
        (repeated_a.socket, repeated_a.lane)
    );
    assert!(
        !SessionBook::finish(gate, &repeated_a, Some(b"stale repeat/".to_vec())),
        "ticket identity distinguishes two reservations even with the same call id"
    );
    assert!(SessionBook::finish(gate, &repeated_b, None));
}

/// Regression 2: retired close notifications are retained without a 1,024-entry drop until swept.
fn retired_close_notifications_are_not_dropped(gate: &mut Gate) {
    let (work, _) = enqueue(gate, "retire queue", "start retire queue", 28_000);
    let lanes = scope(gate, &try_of(gate, work, "retire queue"), place()).expect("a run");
    let _ = SessionBook::sweep(gate);
    let revs = [rev("alt-a"), rev("alt-b")];
    let mut sockets = Vec::with_capacity(1_026);
    let mut last = None;
    for i in 0..1_026usize {
        let ticket = reserve_under(
            gate,
            &lanes,
            revs[i % 2],
            &format!("alt-{i}"),
            28_000,
            SINGLE,
            None,
        );
        sockets.push(ticket.socket);
        last = Some(ticket);
    }
    let gone: BTreeSet<u64> = SessionBook::sweep(gate).into_iter().collect();
    for expected in &sockets[..1_025] {
        assert!(
            gone.contains(expected),
            "every retired socket generation is returned to close: missing {expected}"
        );
    }
    assert!(
        !gone.contains(&sockets[1_025]),
        "the still-active final socket is not retired"
    );
    assert!(SessionBook::finish(
        gate,
        &last.expect("final ticket"),
        None
    ));
}

/// Regression 3: `reserve` advances book time and retires spent sockets even when returning `None`
/// for a paused scope or rejected terms.
fn rejected_reserve_ages_existing_sockets(gate: &mut Gate) {
    let (work_a, _) = enqueue(gate, "live aging", "start live aging", 29_000);
    let (work_b, try_b) = enqueue(gate, "paused aging", "start paused aging", 29_000);
    let scope_a = scope(gate, &try_of(gate, work_a, "live a"), place()).expect("live a");
    let scope_b = scope(gate, &try_of(gate, work_b, "paused b"), place()).expect("live b");
    let live_ticket = reserve(gate, &scope_a, "live ticket", 29_000, SINGLE, None);
    let park = core_run::park(
        &gate.store.snapshot(),
        &here(gate, 29_010),
        try_b,
        WaitFor::Person(id("person-1")),
    );
    write(gate, "park b for aging check", park.expect("parks"), 29_010);
    let rejected_paused = SessionBook::reserve(
        gate,
        &scope_b,
        rev("default"),
        id("reserve paused at lifetime"),
        29_000 + SINGLE.lifetime,
        SINGLE,
        None,
    );
    assert_eq!(rejected_paused, None, "paused scope gets no lane");
    assert!(
        !SessionBook::finish(gate, &live_ticket, Some(b"expired".to_vec())),
        "rejected paused-scope reserve still aged and expired existing sockets"
    );
    assert!(
        SessionBook::sweep(gate).contains(&live_ticket.socket),
        "sweep closes the socket expired by the rejected paused-scope reserve"
    );
    let live_ticket_2 = reserve(gate, &scope_a, "live ticket 2", 29_400, SINGLE, None);
    let bad_terms = Terms {
        capacity: 0,
        ..SINGLE
    };
    let rejected_terms = SessionBook::reserve(
        gate,
        &scope_a,
        rev("default"),
        id("reserve bad terms at lifetime"),
        29_400 + SINGLE.lifetime,
        bad_terms,
        None,
    );
    assert_eq!(rejected_terms, None, "rejected terms get no lane");
    assert!(
        !SessionBook::finish(gate, &live_ticket_2, Some(b"expired".to_vec())),
        "rejected-terms reserve still aged and expired existing sockets"
    );
    assert!(
        SessionBook::sweep(gate).contains(&live_ticket_2.socket),
        "sweep closes the socket expired by the rejected-terms reserve"
    );
}

/// Regression 4: a nested fill carrying both work `W` and starting run `W/A` is rejected after `W`
/// is refused and restarted under `B`, rather than joining `W/B`.
fn stale_nested_fill_does_not_join_restarted_work(gate: &mut Gate) {
    let (work, first_try) = enqueue(gate, "restarted nested", "starting act a", 30_000);
    let try_a = try_of(gate, work, "try under act a");
    let fill_a = inner(gate, &try_a, "fill under act a", true);
    assert_eq!(fill_a.work_of_try(), Some(work));
    assert_eq!(
        run_of(gate, &fill_a),
        Some(RunScope::Work {
            work: work.0,
            act: id("starting act a"),
        }),
        "nested fill belongs to starting run A while A is active"
    );
    end(
        gate,
        work,
        first_try,
        PackTryEnd::Refused {
            word: Name::new("lanes.refused"),
            not_before: Moment(30_010),
        },
        30_010,
    );
    let (same_work, _) = enqueue(gate, "restarted nested", "starting act b", 30_020);
    assert_eq!(same_work, work, "same work id restarted under act B");
    assert_eq!(
        fill_a.work_of_try(),
        Some(work),
        "stale nested fill still carries the work id"
    );
    assert_eq!(
        run_of(gate, &fill_a),
        None,
        "stale nested fill carrying W/A must not join replacement run W/B"
    );
    assert_eq!(
        scope(gate, &fill_a, place()),
        None,
        "stale nested fill yields no session scope under replacement run W/B"
    );
    let try_b = try_of(gate, work, "try under act b");
    let fill_b = inner(gate, &try_b, "fill under act b", true);
    assert_eq!(
        run_of(gate, &fill_b),
        Some(RunScope::Work {
            work: work.0,
            act: id("starting act b"),
        }),
        "a fresh nested fill under replacement run W/B gets W/B"
    );
}

/// Regression 5: independent concurrent reservations are not capped at 256 sockets.
fn concurrent_sockets_exceed_256(gate: &mut Gate) {
    let (work, _) = enqueue(gate, "many sockets", "start many sockets", 31_000);
    let lanes = scope(gate, &try_of(gate, work, "many sockets"), place()).expect("a run");
    let _ = SessionBook::sweep(gate);
    let mut busy = Vec::with_capacity(256);
    let mut seen = BTreeSet::new();
    for i in 0..256usize {
        let ticket = reserve(gate, &lanes, &format!("busy-{i}"), 31_000, SINGLE, None);
        assert!(seen.insert(ticket.socket), "distinct socket for call {i}");
        busy.push(ticket);
    }
    let extra = SessionBook::reserve(
        gate,
        &lanes,
        rev("default"),
        id("busy-256"),
        31_000 + SINGLE.rotate,
        SINGLE,
        None,
    )
    .expect("257th independent reservation opens another socket instead of returning None");
    assert!(
        seen.insert(extra.socket),
        "257th reservation gets its own distinct socket"
    );
    for ticket in &busy {
        assert!(SessionBook::finish(gate, ticket, None));
    }
    assert!(SessionBook::finish(gate, &extra, None));
    let gone: BTreeSet<u64> = SessionBook::sweep(gate).into_iter().collect();
    for ticket in &busy {
        assert!(gone.contains(&ticket.socket), "rotated busy socket closes");
    }
    assert!(
        !gone.contains(&extra.socket),
        "fresh replacement socket stays open below its rotation"
    );
}

/// Real compiled packs run end-to-end through `call::run`, `Gate::call`, `call_port`, `hold_act`,
/// `waiting::keep_under`, `resume_held`, and `run_again` (plus raw legacy postcard bytes):
/// verifies `FrozenOrigin::Scoped` propagation, `run_of_act` and `made_with` preservation,
/// direct-call hold/wait survival and end-of-call retirement, and unshared legacy rows.
fn real_gate_end_to_end() {
    use crate::call::{held_key, read_held, read_waiting, resume_held, run, run_again};
    use core_pack_api::{
        ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, NextMove, Pin, PortAnswer, PortDecl, PortOperation, Reach, Undo,
        VerbDecl, Version, WorkDecl,
    };
    use core_rows::store::{Draft, View};
    use std::sync::{Arc, Mutex};

    const AGENT: Name = Name::new("sess_agent");
    const AGENT_TURN: Name = Name::new("sess_agent.turn");
    const AGENT_STEP: Name = Name::new("sess_agent.step");
    const AGENT_WIRE: Name = Name::new("sess_agent.wire");
    const AGENT_SEND: Name = Name::new("send");
    const AGENT_EFF: Name = Name::new("sess_agent.did");
    const PROV: Name = Name::new("sess_prov");
    const PROV_FILL: Name = Name::new("sess_prov.fill");
    const PROV_EFF: Name = Name::new("sess_prov.sent");
    const FORM: Name = Name::new("sess_agent.form");

    let agent_decl = || {
        let mut d = Declaration::new(AGENT, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: AGENT_EFF,
            guarded: false,
        }];
        let op = PortOperation::new(AGENT_SEND, Reach::Inside, FORM, FORM);
        d.ports_offered = vec![PortDecl::new(AGENT_WIRE, FORM, FORM).with(op)];
        let turn = VerbDecl::write(
            AGENT_TURN,
            FORM,
            FORM,
            core_checkin::classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &[AGENT_EFF],
        )
        .calling(AGENT_WIRE, AGENT_SEND);
        let step = VerbDecl::write(
            AGENT_STEP,
            FORM,
            FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: AGENT_STEP },
            &[AGENT_EFF],
        )
        .calling(AGENT_WIRE, AGENT_SEND);
        d.verbs = vec![
            VerbDecl {
                callers: Callers::CoreOnly,
                ..turn
            },
            step,
        ];
        d.work = vec![WorkDecl::new(AGENT_TURN).may_be_taken_again(&[])];
        d.grant_asked.powers.extend([AGENT_TURN, AGENT_STEP]);
        d
    };

    let prov_decl = || {
        let mut d = Declaration::new(PROV, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: PROV_EFF,
            guarded: false,
        }];
        d.ports_filled = vec![AGENT_WIRE];
        d.verbs = vec![
            VerbDecl::write(
                PROV_FILL,
                FORM,
                FORM,
                core_checkin::classes::LEGAL_SEND,
                Undo::OneWay,
                &[PROV_EFF],
            )
            .filling(AGENT_WIRE, AGENT_SEND),
        ];
        d.grant_asked.powers.insert(PROV_FILL);
        d
    };

    struct AgentBody {
        pin: Pin,
        seen_runs: Arc<Mutex<Vec<(Name, bool)>>>,
        last_held: Arc<Mutex<Option<crate::types::HeldId>>>,
    }
    impl CompiledBody for AgentBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            self.seen_runs
                .lock()
                .expect("lock")
                .push((name.clone(), core.run_of_act().is_some()));
            let via_step = postcard::from_bytes::<ActInput>(input)
                .map(|frame| frame.args == b"via-step")
                .unwrap_or(false);
            if *name == AGENT_TURN && via_step {
                match core.call_verb(&AGENT_STEP, &ActInput::default().encode()) {
                    core_pack_api::InnerCall::Held(held) => {
                        *self.last_held.lock().expect("lock") = Some(crate::types::HeldId(held.0));
                        return Ok(Answer {
                            output: b"turn-via-step".to_vec(),
                            next: NextMove::TryAgainAfter {
                                after_ms: 0,
                                left: Vec::new(),
                            },
                            ..Answer::default()
                        });
                    }
                    core_pack_api::InnerCall::Refused(r) => return Err(r),
                    other => {
                        return Err(Refusal::new(
                            Name::new("sess_agent.not_held"),
                            format!("{other:?}"),
                        ));
                    }
                }
            }
            let port = PortCall::new(AGENT_WIRE, AGENT_SEND).filled_by(PROV);
            let req_bytes = ActInput {
                args: name.as_str().as_bytes().to_vec(),
                ..ActInput::default()
            }
            .encode();
            let ans = core.call_port(&port, &req_bytes, None);
            match (*name == AGENT_TURN, ans) {
                (true, PortAnswer::Held(held)) => {
                    *self.last_held.lock().expect("lock") = Some(crate::types::HeldId(held.0));
                    Ok(Answer {
                        output: b"turn-held".to_vec(),
                        next: NextMove::TryAgainAfter {
                            after_ms: 0,
                            left: Vec::new(),
                        },
                        ..Answer::default()
                    })
                }
                (false, PortAnswer::Held(held)) => {
                    *self.last_held.lock().expect("lock") = Some(crate::types::HeldId(held.0));
                    Ok(Answer::waiting_on(held))
                }
                (_, PortAnswer::Answered(bytes)) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                (_, other) => Err(Refusal::new(
                    Name::new("sess_agent.unexpected"),
                    format!("{other:?}"),
                )),
            }
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    struct ProvBody {
        pin: Pin,
        seen_runs: Arc<Mutex<Vec<(Name, bool)>>>,
    }
    impl CompiledBody for ProvBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            self.seen_runs
                .lock()
                .expect("lock")
                .push((name.clone(), core.run_of_act().is_some()));
            Ok(Answer {
                output: b"filled".to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let (vault, keys) = (
        tempfile::tempdir().expect("vault"),
        tempfile::tempdir().expect("keys"),
    );
    let (a_decl, p_decl) = (agent_decl(), prov_decl());
    let seen_runs = Arc::new(Mutex::new(Vec::new()));
    let last_held = Arc::new(Mutex::new(None));
    let args = OpenArgs {
        store: StoreAt::Folder(vault.path().join("vault")),
        keystore: core_secret::Keystore::open(keys.path()).expect("keys"),
        compiled: vec![a_decl.clone(), p_decl.clone()],
        bodies: vec![
            Arc::new(AgentBody {
                pin: a_decl.pin(),
                seen_runs: seen_runs.clone(),
                last_held: last_held.clone(),
            }),
            Arc::new(ProvBody {
                pin: p_decl.pin(),
                seen_runs: seen_runs.clone(),
            }),
        ],
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("open: {r}"));
    let p_at = vault_place();
    for (idx, decl) in [a_decl, p_decl].into_iter().enumerate() {
        let (_, b) = core_pack::install(&gate.store.snapshot(), &decl, p_at).expect("install");
        write(&mut gate, &format!("install-{idx}"), b, 1_100 + idx as u64);
        let v = core_pack::Verdict {
            hash: decl.content_hash(),
            passed: true,
        };
        let b = core_pack::record_verdict(&gate.store.snapshot(), &decl.name, v, p_at)
            .expect("verdict");
        write(&mut gate, &format!("verdict-{idx}"), b, 1_110 + idx as u64);
    }
    crate::open::rebuild_tables(&mut gate, at(1_120)).expect("rebuild_tables");

    let give_pack = |gate: &mut Gate, call: &str, pack: Name, powers: &[Name], ms: u64| {
        let g = core_grant::fold::Give {
            holder: pack_holder(&pack),
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: core_grant::Reach::Vault,
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let req = CallReq {
            call: CallId::of(&[call.as_bytes()]),
            verb: Name::new("grant.give"),
            input: ActInput {
                args: postcard::to_allocvec(&g).expect("give"),
                ..ActInput::default()
            }
            .encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: p_at,
        };
        assert!(matches!(gate.call(req, at(ms)), CallAnswer::Done { .. }));
    };
    give_pack(
        &mut gate,
        "give-agent",
        AGENT,
        &[AGENT_TURN, AGENT_STEP],
        1_130,
    );
    give_pack(&mut gate, "give-prov", PROV, &[PROV_FILL], 1_131);

    let approve_held = |gate: &mut Gate, call: &str, held: &crate::types::HeldId, ms: u64| {
        #[derive(Serialize)]
        struct ApproveArgs {
            ask: core_checkin::AskId,
            reply: core_checkin::Reply,
            proof: core_checkin::ProofKind,
            effect: Id,
        }
        let (row, _) = read_held(&gate.store.snapshot(), held).expect("held row");
        let a = ApproveArgs {
            ask: row.ask,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
            effect: row.effect,
        };
        let req = CallReq {
            call: CallId::of(&[call.as_bytes()]),
            verb: Name::new("checkin.answer"),
            input: ActInput {
                args: postcard::to_allocvec(&a).expect("approve"),
                ..ActInput::default()
            }
            .encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: p_at,
        };
        assert!(matches!(gate.call(req, at(ms)), CallAnswer::Done { .. }));
    };

    // 1. Real Origin::Work -> call_port -> HELD fill -> approve -> resume_held.
    let work = core_run::pack_work_id(&AGENT, &AGENT_TURN, b"real-work");
    let new = NewPackWork {
        pack: &AGENT,
        kind: &AGENT_TURN,
        may_be_taken_again: true,
        tried_again_on: &[],
        key: b"real-work",
        bytes: &[],
        place: p_at,
        started_under: StartedUnder {
            act: id("real-work-act"),
            grant: None,
        },
        asker: Some(Asker::Core),
        started_by: Some(pack_holder(&AGENT)),
    };
    let batch =
        core_run::enqueue_pack_work(&gate.store.snapshot(), &here(&gate, 2_000), new, LEASE)
            .expect("enqueue");
    write(&mut gate, "enqueue-real-work", batch, 2_000);
    let tr = running(&mut gate, work, 2_001);
    let keep = core_run::keep_made_with(
        &gate.store.snapshot(),
        &here(&gate, 2_002),
        tr,
        Some(("model-real".to_string(), None)),
        None,
    )
    .expect("keep_made_with");
    write(&mut gate, "keep-made-with", keep, 2_002);

    let work_req = CallReq {
        call: CallId::of(&[b"real-work-try-1"]),
        verb: AGENT_TURN,
        input: ActInput::default().encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: p_at,
    };
    let ans = run(
        &mut gate,
        work_req,
        Origin::Work {
            pack: AGENT,
            work: work.0,
        },
        at(2_010),
    );
    assert!(
        matches!(ans, CallAnswer::Done { .. }),
        "try 1 done: {ans:?}"
    );
    let held_work = last_held
        .lock()
        .expect("lock")
        .take()
        .expect("fill was held");
    let (held_row, _) = read_held(&gate.store.snapshot(), &held_work).expect("held row stored");
    assert_eq!(
        held_row.origin.scope(),
        Some(RunScope::Work {
            work: work.0,
            act: id("real-work-act"),
        }),
        "real held fill carries work's RunScope in FrozenOrigin::Scoped"
    );
    approve_held(&mut gate, "approve-work-fill", &held_work, 2_020);
    let resumed = resume_held(&mut gate, held_work, at(2_030));
    match resumed {
        CallAnswer::Done { receipt, .. } => {
            assert_eq!(
                receipt.made_with.as_ref().map(|m| m.model.as_str()),
                Some("model-real"),
                "made_with preserved on resumed held fill"
            );
        }
        other => panic!("resumed fill failed: {other:?}"),
    }
    let observed = std::mem::take(&mut *seen_runs.lock().expect("lock"));
    assert_eq!(
        observed,
        vec![(AGENT_TURN, true), (PROV_FILL, false)],
        "run_of_act stays present on work pack and absent on filler pack"
    );

    // 1b. Try 2 of same live work: Origin::Work -> nested AGENT_STEP -> call_port -> HELD fill ->
    //     AGENT_STEP waits (WaitingAct) -> approve -> resume_held -> run_again.
    let (_, b_next) = core_run::next_try(
        &gate.store.snapshot(),
        &here(&gate, 2_040),
        work,
        Asker::Core,
    )
    .expect("next_try");
    write(&mut gate, "next-try-real", b_next, 2_040);
    running(&mut gate, work, 2_041);
    let try2_req = CallReq {
        call: CallId::of(&[b"real-work-try-2"]),
        verb: AGENT_TURN,
        input: ActInput {
            args: b"via-step".to_vec(),
            ..ActInput::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: p_at,
    };
    let ans2 = run(
        &mut gate,
        try2_req,
        Origin::Work {
            pack: AGENT,
            work: work.0,
        },
        at(2_050),
    );
    assert!(
        matches!(ans2, CallAnswer::Done { .. }),
        "try 2 done: {ans2:?}"
    );
    let held_step = last_held
        .lock()
        .expect("lock")
        .take()
        .expect("try 2 step held");
    approve_held(&mut gate, "approve-try2-step", &held_step, 2_055);
    assert!(
        matches!(
            resume_held(&mut gate, held_step, at(2_056)),
            CallAnswer::Held { .. }
        ),
        "resumed step waits on held fill"
    );
    let held_try2 = last_held
        .lock()
        .expect("lock")
        .take()
        .expect("try 2 fill held");
    let (wait_work_row, _) =
        read_waiting(&gate.store.snapshot(), &held_try2).expect("waiting act under work");
    assert_eq!(
        wait_work_row.origin.scope(),
        Some(RunScope::Work {
            work: work.0,
            act: id("real-work-act"),
        }),
        "real WaitingAct inside live work carries work's RunScope"
    );
    approve_held(&mut gate, "approve-try2-fill", &held_try2, 2_060);
    assert!(matches!(
        resume_held(&mut gate, held_try2, at(2_070)),
        CallAnswer::Done { .. }
    ));
    let (again_work, _) = run_again(&mut gate, held_try2, Vec::new(), at(2_080));
    match again_work {
        CallAnswer::Done { receipt, .. } => {
            assert_eq!(
                receipt.made_with.as_ref().map(|m| m.model.as_str()),
                Some("model-real"),
                "made_with preserved on waiting act run_again"
            );
        }
        other => panic!("work run_again failed: {other:?}"),
    }
    let observed2 = std::mem::take(&mut *seen_runs.lock().expect("lock"));
    assert_eq!(
        observed2,
        vec![
            (AGENT_TURN, true),
            (AGENT_STEP, false),
            (PROV_FILL, false),
            (AGENT_STEP, false),
        ],
        "run_of_act stays present on work try and absent after hold/wait and on filler"
    );

    // 2. Real direct call (Gate::call) -> call_port -> HELD -> waiting_on -> resume_held -> run_again:
    //    lanes of the direct call stay open while waiting and across resume_held, and retire on run_again.
    let person = gate.folded.people.first_person().expect("first person");
    {
        let (about, whom, author) = (
            core_checkin::Subject::Class(core_checkin::classes::LEGAL_SEND),
            core_checkin::Whom::Person(person),
            core_checkin::Author::PolicyHolder(person),
        );
        let row = core_checkin::ModeRow {
            id: core_checkin::mode_row_id(&about, &core_grant::Reach::Vault, &whom, &author),
            about,
            at: core_grant::Reach::Vault,
            whom,
            mode: core_checkin::Mode::AlwaysAsk,
            author,
        };
        let change = crate::core_body::part_b::checkin::ModeChange::Put(row);
        let req = CallReq {
            call: CallId::of(&[b"direct-always-asks"]),
            verb: Name::new("checkin.write_mode_row"),
            input: ActInput {
                args: postcard::to_allocvec(&change).expect("mode"),
                ..ActInput::default()
            }
            .encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: p_at,
        };
        assert!(matches!(gate.call(req, at(2_990)), CallAnswer::Done { .. }));
    }
    let direct_call_id = CallId::of(&[b"real-direct-wait"]);
    let direct_scope = Scope {
        run: RunScope::Direct {
            outer: direct_call_id,
        },
        actor: Holder::person(person),
        place: p_at,
    };
    let direct_ticket = reserve(
        &mut gate,
        &direct_scope,
        "direct before hold",
        3_000,
        PAIRED,
        None,
    );
    let direct_req = CallReq {
        call: direct_call_id,
        verb: AGENT_STEP,
        input: ActInput::default().encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: p_at,
    };
    let ans = gate.call(direct_req, at(3_000));
    assert!(
        matches!(ans, CallAnswer::Held { .. }),
        "direct call waits on held fill: {ans:?}"
    );
    let held_direct = last_held
        .lock()
        .expect("lock")
        .take()
        .expect("direct fill held");
    let (waiting_row, _) =
        read_waiting(&gate.store.snapshot(), &held_direct).expect("waiting row stored");
    assert_eq!(
        waiting_row.origin.scope(),
        Some(RunScope::Direct {
            outer: direct_call_id,
        }),
        "real WaitingAct keeps direct call's RunScope"
    );
    assert!(
        !SessionBook::sweep(&mut gate).contains(&direct_ticket.socket),
        "direct call's lane stays open while waiting on its held inner fill"
    );
    crate::call::drop_held(&mut gate, held_direct, Name::new("test.denied"), at(3_010))
        .expect("drop held direct fill");
    assert!(
        !SessionBook::sweep(&mut gate).contains(&direct_ticket.socket),
        "direct call's lane stays open until waiting outer act runs again"
    );
    let (again_ans, _) = run_again(&mut gate, held_direct, Vec::new(), at(3_030));
    assert!(
        matches!(again_ans, CallAnswer::Refused { .. }),
        "run_again finishes waiting direct call with refusal: {again_ans:?}"
    );
    assert!(
        !SessionBook::finish(&mut gate, &direct_ticket, None),
        "direct call's lane retired once run_again finished"
    );
    assert!(SessionBook::sweep(&mut gate).contains(&direct_ticket.socket));

    // 3. Raw legacy postcard HeldAct (CalledBy(8) -> Fills(3)) and WaitingAct (Host(0)) written
    //    directly to store still decode via read_held/read_waiting and keep no RunScope.
    let legacy_held_id = crate::types::HeldId(id("legacy-raw-held"));
    let legacy_held = HeldAct {
        id: legacy_held_id,
        call: CallId::of(&[b"legacy-raw-held-call"]),
        verb: PROV_FILL,
        input: ActInput::default().encode(),
        place: p_at,
        actor: FrozenActor::Carried {
            outer: CallId::of(&[b"legacy-outer"]),
            chain: vec![pack_holder(&AGENT)],
        },
        for_whom: None,
        origin: FrozenOrigin::CalledBy {
            act: Box::new(FrozenOrigin::Fills {
                outer: CallId::of(&[b"legacy-outer"]),
                chain: vec![pack_holder(&AGENT)],
                port: AGENT_WIRE,
                operation: AGENT_SEND,
                by_pack: AGENT,
                by_verb: AGENT_TURN,
                depth: 1,
                asked: vec![pack_holder(&AGENT)],
                power: AGENT_TURN,
                reach: core_grant::Reach::Vault,
                audience: Vec::new(),
            }),
            pack: AGENT,
        },
        request: id("legacy-req"),
        effect: id("legacy-eff"),
        ask: core_checkin::AskId(id("legacy-ask")),
        under: Vec::new(),
        reaches: Vec::new(),
        seq: 1,
    };
    let legacy_waiting = WaitingAct {
        call: CallId::of(&[b"legacy-raw-wait-call"]),
        verb: AGENT_STEP,
        input: ActInput::default().encode(),
        place: p_at,
        at: p_at,
        actor: FrozenActor::Machine(gate.machine),
        for_whom: None,
        origin: FrozenOrigin::Host,
        request: id("legacy-wait-req"),
        inner: legacy_held_id,
        inner_dropped: None,
        handed: None,
        random: None,
    };
    let batch = Batch::new()
        .put(Draft::of(
            held_key(&legacy_held_id),
            crate::kinds::KIND_HELD,
            p_at,
            &legacy_held,
        ))
        .put(Draft::of(
            waiting_key(&legacy_held_id),
            crate::kinds::KIND_WAITING,
            p_at,
            &legacy_waiting,
        ));
    write(&mut gate, "legacy-raw-rows", batch, 4_000);
    let (decoded_held, _) = read_held(&gate.store.snapshot(), &legacy_held_id).expect("read_held");
    let (decoded_wait, _) =
        read_waiting(&gate.store.snapshot(), &legacy_held_id).expect("read_waiting");
    assert_eq!(decoded_held.origin.scope(), None);
    assert_eq!(decoded_wait.origin.scope(), None);
    assert!(matches!(
        decoded_held.origin.thaw(),
        Origin::Nested { fills: Some(_), .. }
    ));
    assert!(matches!(decoded_wait.origin.thaw(), Origin::Host));
}

// --------------------------------------------------------------------------------------------- H3:
// what the book hands out once
// ---------------------------------------------------------------------------------------------

fn boot() -> Id {
    id("the boot of the H3 book")
}

fn key() -> Scope {
    let run = RunScope::Direct {
        outer: CallId::of(&[b"the H3 call"]),
    };
    Scope {
        run,
        actor: Holder::machine(id("a machine")),
        place: place(),
    }
}

/// The cursor a call left is gone on from once: whoever names that call, under its binding revision
/// or another binding revision, and however often, at most one call is handed it.
struct CursorGoneOnFrom;

impl UsedOnce for CursorGoneOnFrom {
    type Held = SessionBook;
    type Taker = (u8, bool);
    type Outcome = Vec<u8>;

    fn fresh() -> SessionBook {
        let mut book = SessionBook::default();
        let lanes = key();
        let ticket = book.reserve_at(
            boot(),
            &lanes,
            rev("h3-primary"),
            id("gone on from"),
            0,
            PAIRED,
            None,
        );
        let ticket = ticket.expect("a lane");
        assert!(book.finish_at(boot(), &ticket, Some(b"its cursor".to_vec()), |_| true));
        book
    }

    fn takers() -> BoxedStrategy<(u8, bool)> {
        (0u8..4, any::<bool>()).boxed()
    }

    fn take(book: &mut SessionBook, (n, same): &(u8, bool)) -> Option<Vec<u8>> {
        let binding_revision = if *same {
            rev("h3-primary")
        } else {
            rev("h3-other")
        };
        let lanes = key();
        let call = id(&format!("taker {n}"));
        let ticket = book.reserve_at(
            boot(),
            &lanes,
            binding_revision,
            call,
            1,
            PAIRED,
            Some(id("gone on from")),
        )?;
        assert!(book.finish_at(boot(), &ticket, None, |_| true));
        ticket.cursor
    }
}

/// A lane is released once, by its own ticket: a late ticket of an expired generation under an old
/// binding revision, a ticket of a lane never handed out and one of a socket the book never opened
/// release nothing, whatever the order.
struct LaneReleased;

impl UsedOnce for LaneReleased {
    type Held = (SessionBook, Vec<Ticket>);
    type Taker = u8;
    type Outcome = ();

    fn fresh() -> (SessionBook, Vec<Ticket>) {
        let mut book = SessionBook::default();
        let lanes = key();
        let old = book
            .reserve_at(boot(), &lanes, rev("h3-old"), id("old"), 0, SINGLE, None)
            .expect("a lane");
        let t = SINGLE.lifetime;
        let new = book
            .reserve_at(boot(), &lanes, rev("h3-new"), id("new"), t, SINGLE, None)
            .expect("a lane");
        let never = Ticket {
            lane: new.lane + 1,
            ..new.clone()
        };
        let elsewhere = Ticket {
            socket: new.socket.wrapping_add(7),
            ..new.clone()
        };
        (book, vec![new, old, never, elsewhere])
    }

    fn takers() -> BoxedStrategy<u8> {
        (0u8..4).boxed()
    }

    fn take((book, tickets): &mut (SessionBook, Vec<Ticket>), n: &u8) -> Option<()> {
        let ticket = &tickets[usize::from(*n)];
        book.finish_at(boot(), ticket, Some(vec![*n]), |_| true)
            .then_some(())
    }
}

/// After a lane on a healthy capacity-one socket is released and reused by a second call, only the
/// current reservation's ticket releases the lane; a stale ticket from the earlier occupancy
/// releases nothing, whatever the order.
struct ReusedLaneReleased;

impl UsedOnce for ReusedLaneReleased {
    type Held = (SessionBook, Vec<Ticket>);
    type Taker = u8;
    type Outcome = ();

    fn fresh() -> (SessionBook, Vec<Ticket>) {
        let mut book = SessionBook::default();
        let lanes = key();
        let stale = book
            .reserve_at(
                boot(),
                &lanes,
                rev("h3-reuse"),
                id("first"),
                0,
                SINGLE,
                None,
            )
            .expect("first lane");
        assert!(book.finish_at(boot(), &stale, Some(b"first".to_vec()), |_| true));
        let current = book
            .reserve_at(
                boot(),
                &lanes,
                rev("h3-reuse"),
                id("second"),
                1,
                SINGLE,
                Some(id("first")),
            )
            .expect("reused lane");
        assert_eq!((current.socket, current.lane), (stale.socket, stale.lane));
        let never = Ticket {
            lane: current.lane + 1,
            ..current.clone()
        };
        let elsewhere = Ticket {
            socket: current.socket.wrapping_add(7),
            ..current.clone()
        };
        (book, vec![current, stale, never, elsewhere])
    }

    fn takers() -> BoxedStrategy<u8> {
        (0u8..4).boxed()
    }

    fn take((book, tickets): &mut (SessionBook, Vec<Ticket>), n: &u8) -> Option<()> {
        let ticket = &tickets[usize::from(*n)];
        let released = book.finish_at(boot(), ticket, Some(vec![*n]), |_| true);
        if *n != 0 {
            assert!(
                !released,
                "stale or foreign ticket {n} must not release the current lane"
            );
        }
        released.then_some(())
    }
}

proofs_harness::join!(h3_a_session_cursor_is_gone_on_from_once: at_most_one::<CursorGoneOnFrom>());
proofs_harness::join!(h3_a_session_lane_is_released_once: at_most_one::<LaneReleased>());
proofs_harness::join!(
    h3_a_reused_lane_is_released_by_current_ticket_only: at_most_one::<ReusedLaneReleased>()
);
