//! The door of a listener the trusted host keeps, while one engine ends and the next begins: what a
//! swap of a serving engine by `host update --now` stands on. The test is the trusted host here: it
//! binds the listener, keeps it, and hands each engine a copy (`Host::serve_listeners`). An engine
//! answers every line it took, a connection it did not take waits for the next engine, and no
//! caller is refused. Every wait here is bounded.

use core_gate::types::{Clock, Times};
use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, Version};
use host_node::door::{OwnKey, SILENT_AFTER, ask_waiting, door_in, fresh_proofs_as};
use host_node::outside::SystemClock;
use host_node::{Host, Opening};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// The bound of one wait.
const WAIT: Duration = Duration::from_secs(30);

/// Bounds the whole series of swaps, even if individual calls keep succeeding.
const SWAP_LIMIT: Duration = Duration::from_secs(120);

/// Signal before the scope joins its callers, even when the coordinator panics.
struct SignalOver<'a>(&'a AtomicBool);

impl Drop for SignalOver<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Long enough for a line written on a taken connection to reach the engine's queue.
const REACHES_THE_QUEUE: Duration = Duration::from_millis(100);

/// The vault's two folders, and the listener at `<keys>/door` that the test keeps through every
/// engine that serves it.
struct Kept {
    dir: tempfile::TempDir,
    listener: UnixListener,
}

impl Kept {
    /// Makes the vault too, with the kit whose key proves calls: that costs seconds of work, and here no caller waits
    /// for it.
    fn new() -> Kept {
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys");
        std::fs::create_dir(&keys).unwrap();
        let private = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&keys, private).unwrap();
        let made = Host::open(Opening {
            first_person: "Ann".into(),
            recovery_kit: vec![dir.path().join("kit")],
            ..Opening::on_this_machine(dir.path().join("vault"), keys.clone())
        });
        made.unwrap().close_durably().unwrap();
        let door = door_in(&keys);
        let listener = UnixListener::bind(&door).unwrap();
        let owners = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&door, owners).unwrap();
        Kept { dir, listener }
    }

    fn door(&self) -> PathBuf {
        door_in(&self.dir.path().join("keys"))
    }

    /// Starts an engine that links the pack `name` (the door's `linked` then names the engine that
    /// answered) on a copy of the listener.
    fn engine(&self, name: &'static str, clock: &Arc<Latch>) -> Engine {
        let mut pack = Declaration::new(Name::new(name), Version::new(1, 0, 0));
        pack.body = BodyForm::Compiled;
        let folder = self.dir.path();
        let opening = Opening {
            first_person: "Ann".into(),
            clock: clock.clone(),
            compiled: vec![pack],
            ..Opening::on_this_machine(folder.join("vault"), folder.join("keys"))
        };
        let listener = self.listener.try_clone().unwrap();
        let (door, (tell, ended)) = (self.door(), mpsc::channel());
        thread::spawn(move || {
            let mut host = Host::open(opening).unwrap();
            let served = host.serve_listeners(&door, None, vec![listener]);
            host.close_durably().unwrap();
            let _ = tell.send(served);
        });
        Engine { ended }
    }

    /// The Owner's stop, answered.
    fn stop(&self) {
        let stopped = ask_waiting(&self.door(), "stop", &json!({}), WAIT).unwrap();
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    }

    fn answered_by(&self, name: &str) {
        let answer = Caller::connect(&self.door()).unwrap().ask("linked");
        assert_eq!(engine_of(&answer.unwrap()), name);
    }

    /// The name of a new call and the proof of it, over the challenge the engine gives now.
    fn proved(&self) -> (String, Value) {
        let key = OwnKey::of_kit(&self.dir.path().join("kit")).unwrap();
        let mut proofs = fresh_proofs_as(&self.door(), &key, 1).unwrap();
        proofs.remove(0)
    }

    /// The answer to the read called `name`, told with that `proof` on a connection of its own.
    fn read(&self, (name, proof): (String, Value)) -> Value {
        let read = json!({"verb": "people.read", "args": null, "call": name, "as": proof});
        ask_waiting(&self.door(), "call", &read, WAIT).unwrap()
    }

    /// Tells the stop and has `behind` ask behind it: the stop's caller, and what `behind` heard. When this returns the
    /// engine has taken the stop, and takes no connection more.
    fn stop_and_behind_it<T: Send>(
        &self,
        clock: &Latch,
        behind: impl FnOnce() -> T + Send,
    ) -> (Caller, T) {
        // A beat is answered beside the loop: the engine took each connection made before it.
        let beat = || Caller::connect(&self.door()).unwrap().ask("beat").unwrap();
        clock.shut();
        let mut stop = Caller::connect(&self.door()).unwrap();
        stop.tell("stop", json!({})).unwrap();
        beat();
        thread::sleep(REACHES_THE_QUEUE);
        let heard = thread::scope(|scope| {
            let behind = scope.spawn(behind);
            thread::sleep(REACHES_THE_QUEUE);
            beat();
            clock.open();
            behind.join().unwrap()
        });
        (stop, heard)
    }

    /// A caller comes while `ending` stops, which leaves it in the queue: the engine started next answers it, and
    /// serves on.
    fn next_answers_who_comes_now(
        &self,
        ending: Engine,
        mut stop: Caller,
        clock: &Arc<Latch>,
    ) -> Engine {
        let mut late = Caller::connect(&self.door()).unwrap();
        late.tell("linked", json!({})).unwrap();
        assert_eq!(stop.answer().unwrap()["result"]["stopping"], true);
        ending.ends();
        let next = self.engine("engine_b", clock);
        assert_eq!(engine_of(&late.answer().unwrap()), "engine_b");
        next
    }
}

/// An engine that serves on a thread of its own and closes its vault before it ends.
struct Engine {
    ended: mpsc::Receiver<io::Result<()>>,
}

impl Engine {
    fn ends(self) {
        let ended = self.ended.recv_timeout(WAIT);
        let served = ended.unwrap();
        served.unwrap();
    }
}

/// This machine's clock, which holds whoever reads it while it is shut: the engine's loop then has
/// a call in hand for as long as the test says. It runs `ahead` of the machine's by that many milliseconds.
#[derive(Default)]
struct Latch {
    shut: Mutex<(bool, bool)>,
    changed: Condvar,
    ahead: AtomicU64,
}

impl Latch {
    /// Shuts the clock and waits until the engine's loop stands at it.
    fn shut(&self) {
        let mut shut = self.shut.lock().unwrap();
        *shut = (true, false);
        while !shut.1 {
            let (now, late) = self.changed.wait_timeout(shut, WAIT).unwrap();
            assert!(!late.timed_out(), "the engine's loop reads its clock");
            shut = now;
        }
    }

    fn open(&self) {
        *self.shut.lock().unwrap() = (false, false);
        self.changed.notify_all();
    }
}

impl Clock for Latch {
    fn now(&self) -> Times {
        let mut shut = self.shut.lock().unwrap();
        while shut.0 {
            shut.1 = true;
            self.changed.notify_all();
            shut = self.changed.wait(shut).unwrap();
        }
        drop(shut);
        let (mut now, ahead) = (SystemClock.now(), self.ahead.load(Ordering::SeqCst));
        now.recording.0 += ahead;
        now.authority.0 += ahead;
        now
    }
}

/// One caller's connection to the door.
struct Caller(BufReader<UnixStream>);

impl Caller {
    fn connect(door: &Path) -> io::Result<Caller> {
        let stream = UnixStream::connect(door)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        Ok(Caller(BufReader::new(stream)))
    }

    fn tell(&mut self, method: &str, params: Value) -> io::Result<()> {
        let line = json!({"jsonrpc": "2.0", "id": method, "method": method, "params": params});
        self.0.get_mut().write_all(format!("{line}\n").as_bytes())
    }

    /// The answer to the line told last; an error when the connection ended without one.
    fn answer(&mut self) -> io::Result<Value> {
        let mut line = String::new();
        if self.0.read_line(&mut line)? == 0 {
            let lost = "the door closed without an answer";
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, lost));
        }
        Ok(serde_json::from_str(&line)?)
    }

    fn ask(&mut self, method: &str) -> io::Result<Value> {
        self.tell(method, json!({}))?;
        self.answer()
    }
}

/// The engine that answered `linked`: the one pack it links.
fn engine_of(answer: &Value) -> String {
    let named = answer["result"]["packs"][0]["name"].as_str();
    named.unwrap_or_else(|| panic!("{answer}")).to_owned()
}

/// With a call in hand and the stop behind it, lines come on a connection held since earlier and on one that said nothing
/// yet: the engine took them all, so it answers them all, the stop last.
fn the_old_engine_answers_every_line_it_took(kept: &Kept, clock: &Arc<Latch>) {
    let a = kept.engine("engine_a", clock);
    let connect = || Caller::connect(&kept.door()).unwrap();
    let mut held = connect();
    held.ask("linked").unwrap();
    let mut silent = connect();
    // A connection made after it is answered: the engine took `silent` too.
    connect().ask("linked").unwrap();
    clock.shut();
    let (mut in_hand, mut stop) = (connect(), connect());
    let read = json!({"verb": "people.read", "args": null});
    in_hand.tell("call", read).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    stop.tell("stop", json!({})).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    held.tell("linked", json!({})).unwrap();
    silent.tell("linked", json!({})).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    clock.open();
    assert_eq!(in_hand.answer().unwrap()["result"]["answer"], "done");
    for caller in [&mut held, &mut silent] {
        assert_eq!(engine_of(&caller.answer().unwrap()), "engine_a");
    }
    assert_eq!(stop.answer().unwrap()["result"]["stopping"], true);
    a.ends();
}

/// A connection its caller holds without a word neither holds the swap up nor swallows the next line: that line is not
/// taken at all, and told again it is the next engine's.
fn an_idle_connection_ends_before_it_takes_a_line(kept: &Kept, clock: &Arc<Latch>) {
    let a = kept.engine("engine_a", clock);
    let mut held = Caller::connect(&kept.door()).unwrap();
    held.ask("linked").unwrap();
    let _never_speaks = Caller::connect(&kept.door()).unwrap();
    let began = Instant::now();
    kept.stop();
    a.ends();
    assert!(began.elapsed() < SILENT_AFTER / 2);
    let told = held.tell("linked", json!({}));
    assert_eq!(told.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    let mut again = Caller::connect(&kept.door()).unwrap();
    again.tell("linked", json!({})).unwrap();
    let b = kept.engine("engine_b", clock);
    assert_eq!(engine_of(&again.answer().unwrap()), "engine_b");
    kept.stop();
    b.ends();
}

/// Callers call without a pause while engines follow one another at the one listener: every call is answered inside the
/// door's budget, and each engine answered some.
#[test]
fn update_swap_no_caller_is_refused_while_engines_change_places() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    the_old_engine_answers_every_line_it_took(&kept, &clock);
    an_idle_connection_ends_before_it_takes_a_line(&kept, &clock);
    const ENGINES: [&str; 3] = ["engine_a", "engine_b", "engine_c"];
    let over = AtomicBool::new(false);
    let first = kept.engine(ENGINES[0], &clock);
    let deadline = Instant::now() + SWAP_LIMIT;
    let calls = || {
        let mut heard = Vec::new();
        while !over.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "engine swaps did not finish");
            let began = Instant::now();
            let answer = Caller::connect(&kept.door()).and_then(|mut one| one.ask("linked"));
            heard.push(engine_of(&answer.unwrap()));
            assert!(began.elapsed() < SILENT_AFTER);
        }
        heard
    };
    let (heard, engine) = thread::scope(|scope| {
        let signal = SignalOver(&over);
        let callers: Vec<_> = (0..4).map(|_| scope.spawn(calls)).collect();
        let mut engine = first;
        for next in &ENGINES[1..] {
            thread::sleep(REACHES_THE_QUEUE);
            kept.stop();
            engine.ends();
            engine = kept.engine(next, &clock);
        }
        let mut last = Caller::connect(&kept.door()).unwrap();
        last.ask("linked").unwrap();
        thread::sleep(REACHES_THE_QUEUE);
        drop(signal);
        let heard = callers.into_iter().flat_map(|one| one.join().unwrap());
        (heard.collect::<Vec<_>>(), engine)
    });
    assert!(ENGINES.iter().all(|name| heard.iter().any(|by| by == name)));
    kept.stop();
    engine.ends();
}

/// A challenge nobody told the call for runs out: its proof is stale to the engine that gave it and to the next one. It
/// holds no stop up, and a caller who comes behind the stop is left to the next engine.
#[test]
fn update_swap_an_abandoned_challenge_runs_out_and_holds_no_stop() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let a = kept.engine("engine_a", &clock);
    kept.answered_by("engine_a");
    let (told_late, never_told) = (kept.proved(), kept.proved());
    let a_day = Duration::from_secs(24 * 60 * 60).as_millis() as u64;
    clock.ahead.store(a_day, Ordering::SeqCst);
    let stale = |answer: Value| assert_eq!(answer["error"]["data"]["word"], "people.bad_proof");
    stale(kept.read(told_late));
    let (stop, ()) = kept.stop_and_behind_it(&clock, || kept.answered_by("engine_a"));
    let b = kept.next_answers_who_comes_now(a, stop, &clock);
    stale(kept.read(never_told));
    kept.stop();
    b.ends();
}

/// The stop finds two challenges whose calls did not come, one of them a minute old, and a third is asked behind it (and
/// given, for the engine answers every line it took). The next engine takes the proofs of all three.
#[test]
fn update_swap_each_call_proved_to_the_old_engine_is_answered_by_the_next() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let a = kept.engine("engine_a", &clock);
    kept.answered_by("engine_a");
    let a_minute_ago = kept.proved();
    clock.ahead.store(60 * 1000, Ordering::SeqCst);
    let just_now = kept.proved();
    let (stop, behind) = kept.stop_and_behind_it(&clock, || kept.proved());
    let b = kept.next_answers_who_comes_now(a, stop, &clock);
    for proved in [a_minute_ago, just_now, behind] {
        let read = kept.read(proved);
        assert_eq!(read["result"]["answer"], "done", "{read}");
    }
    kept.stop();
    b.ends();
}

/// Callers prove each call they make, its challenge and the call on two connections and up to a quarter of a second
/// apart, while engines follow one another at the one listener: whichever of them gave the challenge, the one that
/// hears the call takes its proof.
#[test]
fn update_swap_no_proved_call_is_refused_while_engines_change_places() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let over = AtomicBool::new(false);
    let first = kept.engine("engine_a", &clock);
    kept.answered_by("engine_a");
    let deadline = Instant::now() + SWAP_LIMIT;
    let calls = |apart: Duration| {
        while !over.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "engine swaps did not finish");
            let proved = kept.proved();
            thread::sleep(apart);
            let read = kept.read(proved);
            assert_eq!(read["result"]["answer"], "done", "{read}");
        }
    };
    let last = thread::scope(|scope| {
        let _signal = SignalOver(&over);
        for n in 0..6 {
            scope.spawn(move || calls(Duration::from_millis(50 * n)));
        }
        let mut engine = first;
        for next in ["engine_b", "engine_c", "engine_d"] {
            thread::sleep(3 * REACHES_THE_QUEUE);
            kept.stop();
            engine.ends();
            engine = kept.engine(next, &clock);
            kept.answered_by(next);
        }
        engine
    });
    kept.stop();
    last.ends();
}
