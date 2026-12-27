//! A hand-over to another machine goes in parts from one cut of the vault, and is owed until that machine applied it.
//! The changes of a few commits leave in the turn after each, however busy the door is.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput, SeenRow};
use core_gate::core_body::part_b::machine::{MachineArgs, ResidenceArgs};
use core_gate::receive::Pass;
use core_gate::tick::TickBudget;
use core_gate::types::{Clock, Times};
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_replica::path::{MemoryPort, Port};
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use core_vault::log::log_place;
use host_door_client::connection::Connection;
use host_door_client::fresh_name;
use host_node::outside::{DoorPath, SharedPath};
use host_node::{Host, Opening};
use proofs_host::program::{PATIENCE, wait_for};
use proofs_host::{Machine, Vault, decode, done, open, owner_call};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{scope, sleep};
use std::time::{Duration, Instant};

fn pair() -> (Vault, Vault, MachineId) {
    let mut a = Vault::open(Default::default());
    let mut b = a.pair_a_second_machine();
    a.give_a_full_copy(&mut b);
    let peer = MachineId(b.host().gate().machine());
    (a, b, peer)
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.handover"), &[b"home"]))
}

fn write(a: &mut Vault, text: &str) -> RowKey {
    let record = PutRecordInput {
        kind: core_pack_api::base::register::Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: a.now().to_le_bytes().to_vec(),
        occurred: None,
    };
    let args = postcard::to_allocvec(&record).unwrap();
    let input = ActInput {
        place: Some(place()),
        args,
        ..Default::default()
    };
    decode(&done(a.owner_frame(PUT_RECORD, input, place()), &PUT_RECORD).0)
}

/// An erase, another level of residence and the machine's removal each end a hand-over that is under way.
#[test]
fn erasure_residence_change_and_removal_each_invalidate_a_cut() {
    let (mut a, _b, peer) = pair();
    let key = write(&mut a, "erased during the hand-over");
    let changes: [&dyn Fn(&mut Vault); 3] = [
        &|a| drop(a.erase(&key, place())),
        &|a| {
            let level = ResidenceArgs {
                machine: peer,
                level: ResidenceLevel::Shallow,
            };
            owner_call(a.host(), "shallow", "machine.set_residence", &level);
        },
        &|a| {
            drop(owner_call(
                a.host(),
                "remove",
                "machine.remove",
                &MachineArgs { machine: peer },
            ))
        },
    ];
    for change in changes {
        let now = |a: &Vault| Times {
            authority: Moment(a.now()),
            recording: Moment(a.now()),
        };
        let at = now(&a);
        let mut cut = a.host().gate().outgoing(peer, at, None, None).unwrap();
        assert!(!cut.next_part(a.host().gate(), at, 3).unwrap().is_empty());
        change(&mut a);
        let at = now(&a);
        assert!(cut.next_part(a.host().gate(), at, 3).is_none());
    }
}

/// The units a machine has not said it applied are handed again after the wait, in one turn.
#[test]
fn an_unanswered_full_pass_waits_then_retries_in_one_turn() {
    let (mut a, mut b, peer) = pair();
    a.reopen();
    a.host().meet(peer);
    let key = write(&mut a, "owed until applied");
    let budget = TickBudget::default();
    let sent = *a.host().turn(budget).sent[0].1.as_ref().unwrap();
    // Received outside the loop: no word that it was applied goes back.
    let got = b.host().receive();
    assert!(
        got[0]
            .1
            .receipts
            .iter()
            .any(|receipt| receipt.changed.contains(&key))
    );
    assert!(a.host().turn(budget).sent.is_empty());
    a.machine.later(60_000);
    let again = *a.host().turn(budget).sent[0].1.as_ref().unwrap();
    let received = b.host().turn(budget).received;
    assert!(received[0].1.known >= sent && received[0].1.refused.is_empty());
    assert!(again >= sent);
}

/// So long the loop holds its background work and its bulk back after a line at the door (`DOOR_QUIET`).
const QUIET: Duration = Duration::from_millis(50);

/// The time of hosts that serve: it goes on from the test's own, and no two looks at it are of one moment. So the moments
/// that a host's loop drew say in which order it did its work.
struct Running(u64, Instant, AtomicU64);

impl Running {
    fn on_from(a: &Vault) -> Arc<Running> {
        Arc::new(Running(a.now(), Instant::now(), AtomicU64::new(0)))
    }
}

impl Clock for Running {
    fn now(&self) -> Times {
        let now = self.0 + u64::try_from(self.1.elapsed().as_millis()).unwrap();
        let after = |last: u64| now.max(last + 1);
        let last = self
            .2
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |last| Some(after(last)));
        let now = Moment(after(last.unwrap()));
        Times {
            authority: now,
            recording: now,
        }
    }
}

/// Stops the hosts at these doors when a test ends or fails: the scope waits for their threads.
struct Stop(Vec<PathBuf>);

impl Drop for Stop {
    fn drop(&mut self) {
        for door in &self.0 {
            if let Ok(door) = Connection::connect(door) {
                let _ = door.ask("stop", "{}");
            }
        }
    }
}

/// Lets the threads that keep a door busy end, however the test ends.
struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn door(machine: &Machine) -> PathBuf {
    machine.folder().join("door")
}

/// The closed vault of `machine`, open again on `path`.
fn opened(machine: &Machine, clock: &Arc<Running>, path: SharedPath) -> Host {
    open(Opening {
        clock: clock.clone(),
        path,
        ..machine.opening()
    })
}

/// A connection to `door`, once a host answers there.
fn connect(door: &Path) -> Connection {
    wait_for("a host at its door", || Connection::connect(door).ok())
}

/// One call at a door, proved by the key its machine signs with: its output, and the moment its host's loop took it up.
fn call(door: &Connection, verb: &str, args: &[u8], place: Place) -> (Vec<u8>, u64) {
    let params = json!({
        "call": fresh_name(), "verb": verb, "args_raw": hex::encode(args), "place": place
    });
    let answer = door.ask("call", &params.to_string()).unwrap();
    let done = &answer["result"];
    assert_eq!(done["answer"], "done", "{verb}: {answer}");
    let output = hex::decode_vec_any_case(done["output_raw"].as_str().unwrap());
    (output.unwrap(), done["receipt"]["at"].as_u64().unwrap())
}

/// The Owner writes a record at a door: its row's key, in its bytes, and when.
fn post(door: &Connection, text: &str) -> (Vec<u8>, u64) {
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: fresh_name().into_bytes(),
        occurred: None,
    };
    let args = postcard::to_allocvec(&record).unwrap();
    call(door, "memory.put_record", &args, place())
}

/// Whether the host at a door has the row, and when it was asked.
fn has(door: &Connection, key: &[u8]) -> (bool, u64) {
    let (row, at) = call(door, "memory.read_row", key, place());
    (decode::<Option<SeenRow>>(&row).is_some(), at)
}

/// One turn of a host that serves, as its path saw it.
struct Turn {
    /// When it looked at the path, which it does first of all.
    at: u64,
    began: Instant,
    came: Vec<Vec<u8>>,
    left: Vec<Vec<u8>>,
    /// How long it had held the loop when its last hand-over was made: no less than the host counts for that one.
    held: Duration,
}

/// The first turn whose messages, one `way`, hold the row with this key.
fn carries(turns: &[Turn], way: fn(&Turn) -> &[Vec<u8>], key: &[u8]) -> Option<usize> {
    let holds = |message: &Vec<u8>| message.windows(key.len()).any(|part| part == key);
    turns.iter().position(|turn| way(turn).iter().any(holds))
}

/// What a host hands to another: who to whom, and the messages.
type Handed = (MachineId, MachineId, Vec<Vec<u8>>);

/// The path of a host that serves: it keeps what each turn of the loop did on it. What it is to hand over goes door to
/// door beside the loop, so that a busy machine does not make it a slow path.
struct Watched {
    path: DoorPath,
    beside: mpsc::Sender<Handed>,
    clock: Arc<Running>,
    turns: Arc<Mutex<Vec<Turn>>>,
}

impl Port for Watched {
    fn send(&mut self, a: MachineId, b: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        let mut turns = self.turns.lock().unwrap();
        let turn = turns.last_mut().unwrap();
        turn.left.extend(units.iter().cloned());
        turn.held = turn.began.elapsed();
        let _ = self.beside.send((a, b, units));
        Ok(())
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        let (began, looked) = (Instant::now(), self.clock.now());
        let came = self.path.take(at);
        self.turns.lock().unwrap().push(Turn {
            at: looked.recording.0,
            began,
            came: came.iter().map(|(_, message)| message.clone()).collect(),
            left: Vec::new(),
            held: Duration::ZERO,
        });
        came
    }
}

/// Two hosts on one machine, each at its own door with the other's at the end of its path. While the 30 posts go,
/// neither door is ever quiet: a host that holds a post back for the quiet window hands it over with the whole turn
/// that comes twice a second. A post comes at once when it leaves in the very turn after its line, and is there for
/// every line that the second host answers after the turn that found it on the path. The order of the two loops' work
/// says so, and no clock: that a busy machine takes longer for each turn is no wait. Where two hand-overs in a row may
/// have held the first host's loop for longer than the quiet window, that host takes its path for slow and lets the next
/// post wait for a whole turn, as it should: such a post says nothing here, and one more goes.
#[test]
fn post_reaches_other_host_without_quiet_wait() {
    const POSTS: usize = 30;
    const MAX_ATTEMPTS: usize = 300;
    let (mut a, mut b, peer) = pair();
    let me = MachineId(a.host().gate().machine());
    let reader = b.this_machine();
    a.give(reader, None, &[powers::READ], Reach::Vault);
    a.exchange_with(&mut b);
    a.close();
    b.close();
    let clock = Running::on_from(&a);
    let (here, there) = (door(&a.machine), door(&b.machine));
    let (left, came): (Arc<Mutex<Vec<Turn>>>, Arc<Mutex<Vec<Turn>>>) = Default::default();
    let over = AtomicBool::new(false);
    let serve = |machine: &Machine, peer: MachineId, peers: &Path, meets: bool| {
        let mut path = DoorPath::new();
        path.peer(peer, peers);
        let (beside, handed) = mpsc::channel::<Handed>();
        let watched = Watched {
            path: path.clone(),
            beside,
            clock: clock.clone(),
            turns: if meets { &left } else { &came }.clone(),
        };
        let mut host = opened(machine, &clock, SharedPath::new(watched));
        host.hear_at_door(path.given());
        if meets {
            host.meet(peer);
        }
        scope(|threads| {
            threads.spawn(move || {
                for (a, b, units) in handed {
                    // What is lost is handed again.
                    let _ = path.send(a, b, units);
                }
            });
            host.serve(&door(machine)).unwrap();
            drop(host);
        });
    };
    let late = scope(|threads| {
        let _stop = Stop(vec![here.clone(), there.clone()]);
        // The second host meets the first as its units arrive: by then both doors answer.
        threads.spawn(|| serve(&b.machine, me, &here, false));
        let second = connect(&there);
        threads.spawn(|| serve(&a.machine, peer, &there, true));
        let first = connect(&here);

        // The first hand-over after an open is the whole vault, each way: it goes while the doors are quiet.
        let (before, _) = post(&first, "before the posts");
        wait_for("the vault at the second host", || {
            sleep(QUIET * 2);
            has(&second, &before).0.then_some(())
        });
        sleep(QUIET * 10);

        let _over = Over(&over);
        for door in [&here, &there] {
            threads.spawn(|| {
                let door = connect(door);
                while !over.load(Ordering::SeqCst) {
                    let _ = door.ask("rows_read", "{}");
                    sleep(Duration::from_millis(5));
                }
            });
        }
        let mut late = Vec::new();
        for n in 0..MAX_ATTEMPTS {
            if late.len() == POSTS {
                break;
            }
            let (key, posted) = post(&first, &format!("post {n}"));
            // When the second host last said that it had none.
            let mut missed = 0;
            wait_for("the post at the second host", || {
                let (there, asked) = has(&second, &key);
                missed = if there { missed } else { asked };
                there.then_some(())
            });
            let (left, came) = (left.lock().unwrap(), came.lock().unwrap());
            let next = left.iter().position(|turn| turn.at > posted).unwrap();
            let handed = |turn: &&Turn| !turn.left.is_empty();
            let mut before = left[..next].iter().rev().filter(handed).take(2);
            if !before.all(|turn| turn.held > QUIET) {
                let found = carries(&came, |turn| &turn.came, &key).unwrap();
                let waited = carries(&left, |turn| &turn.left, &key) != Some(next);
                late.push(waited || missed > came[found].at);
            }
        }
        assert_eq!(
            late.len(),
            POSTS,
            "after {MAX_ATTEMPTS} attempts: {} accepted, {} discarded",
            late.len(),
            MAX_ATTEMPTS - late.len()
        );
        late
    });
    let late = late.into_iter().filter(|late| *late).count();
    println!("{late} of {POSTS} posts came late");
    assert!(late <= 3);
}

/// One turn of a host: when it looked at its path, and the units it took in.
fn takes_in(host: &mut Host) -> (Instant, usize) {
    sleep(Duration::from_millis(1));
    let looked = Instant::now();
    let received = host.turn(TickBudget::default()).received;
    let units = received
        .iter()
        .map(|(_, report)| report.taken + report.known);
    (looked, units.sum())
}

/// The first host of a pair serves at its door, with what `way` makes of the path between the two; the second is
/// moved by the test's own turns. Once both are at rest the test gets the connection to the door, the second host
/// and the units of the whole vault.
fn beside_a_served_host(
    way: impl FnOnce(SharedPath) -> SharedPath,
    test: impl FnOnce(&Connection, &mut Host, usize),
) {
    let (mut a, mut b, peer) = pair();
    a.close();
    b.close();
    let clock = Running::on_from(&a);
    let path = SharedPath::new(MemoryPort::new());
    let (at, way) = (door(&a.machine), way(path.clone()));
    scope(|threads| {
        let _stop = Stop(vec![at.clone()]);
        threads.spawn(|| {
            let mut host = opened(&a.machine, &clock, way);
            host.meet(peer);
            host.serve(&at).unwrap();
        });
        let mut second = opened(&b.machine, &clock, path);
        let (began, mut whole, mut last) = (Instant::now(), 0, None::<Instant>);
        while last.is_none_or(|last| last.elapsed() < QUIET * 10) {
            assert!(began.elapsed() < PATIENCE, "the two hosts come to rest");
            let (_, units) = takes_in(&mut second);
            if units > 0 {
                (whole, last) = (whole.max(units), Some(Instant::now()));
            }
        }
        test(&connect(&at), &mut second, whole);
    });
}

/// A change of what the second host may hold owes it the whole vault again: that waits until the door was quiet.
#[test]
fn a_whole_pass_still_waits_for_a_quiet_door() {
    beside_a_served_host(
        |path| path,
        |door, second, whole| {
            let level = ResidenceArgs {
                machine: MachineId(second.gate().machine()),
                level: ResidenceLevel::Shallow,
            };
            let level = postcard::to_allocvec(&level).unwrap();
            let asked = Instant::now();
            call(door, "machine.set_residence", &level, log_place());
            let (mut came, mut units) = (asked, 0);
            while units <= whole / 2 {
                assert!(asked.elapsed() < PATIENCE, "the whole vault comes again");
                (came, units) = takes_in(second);
            }
            let quiet = came - asked;
            assert!(
                quiet >= QUIET,
                "{units} units came {quiet:?} after the line"
            );
        },
    );
}

/// A path whose every hand-over holds the loop longer than the door's quiet lasts, as a far door's does.
struct Far(SharedPath, Arc<AtomicUsize>);

impl Port for Far {
    fn send(&mut self, a: MachineId, b: MachineId, units: Vec<Vec<u8>>) -> Result<(), Refusal> {
        self.1.fetch_add(1, Ordering::SeqCst);
        sleep(QUIET * 2);
        self.0.send(a, b, units)
    }
    fn take(&mut self, at: MachineId) -> Vec<(MachineId, Vec<u8>)> {
        self.0.take(at)
    }
}

/// On a slow path the lines that follow one another do not each wait behind the changes of the one before.
#[test]
fn lines_in_a_row_do_not_wait_behind_a_slow_path_each() {
    const POSTS: usize = 12;
    let sent = Arc::new(AtomicUsize::new(0));
    beside_a_served_host(
        |path| SharedPath::new(Far(path, sent.clone())),
        |door, _, _| {
            let before = sent.load(Ordering::SeqCst);
            for n in 0..POSTS {
                post(door, &format!("post {n}"));
            }
            let behind = sent.load(Ordering::SeqCst) - before;
            assert!(behind <= POSTS / 3, "{behind} hand-overs in {POSTS} lines");
        },
    );
}

/// The changes of each commit leave in the turn after it, before the other machine's word for the hand-over before
/// them. A backlog longer than a few commits waits for that word.
#[test]
fn a_few_changes_leave_before_the_word_for_the_last_hand_over() {
    let (mut a, mut b, peer) = pair();
    a.host().meet(peer);
    let budget = TickBudget::default();
    let rest = (0..16).any(|_| {
        let (here, there) = (a.host().turn(budget), b.host().turn(budget));
        here.sent.is_empty() && there.sent.is_empty()
    });
    assert!(rest, "the two hosts come to rest");
    // The second host takes no turn: its word for none of these is in.
    let mut left = Vec::new();
    for n in 0..60 {
        write(&mut a, &format!("post {n}"));
        left.push(a.host().turn(budget).sent.len());
    }
    assert_eq!(
        left[..3],
        [1, 1, 1],
        "each commit's changes leave: {left:?}"
    );
    assert_eq!(left[59], 0, "a backlog waits for the word: {left:?}");
    b.host().turn(budget);
    let turn = a.host().turn(budget);
    assert!(matches!(turn.passes[..], [(_, Pass::Changes { .. })]));
    assert!(matches!(turn.sent[..], [(to, Ok(_))] if to == peer));
}
