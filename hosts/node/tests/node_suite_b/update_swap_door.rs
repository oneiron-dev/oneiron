//! The trusted host owns one listener through a swap. The old engine drains
//! accepted lines and the new one inherits queued connections and live proofs.

use core_gate::types::{Clock, Times};
use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, Version};
use host_node::door::{OwnKey, SILENT_AFTER, ask_waiting, door_in, fresh_proofs_as};
use host_node::outside::SystemClock;
use host_node::{Host, Opening};
use proofs_host::Machine;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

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

struct Kept {
    machine: Machine,
    clock: Arc<Latch>,
    door: PathBuf,
    listener: UnixListener,
}

impl Kept {
    fn new() -> Self {
        let machine = Machine::new();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(machine.keys())
            .unwrap();
        let clock = Arc::new(Latch::default());
        let host = Host::open(Opening {
            recovery_kit: vec![machine.folder().join("kit")],
            clock: clock.clone(),
            ..machine.opening()
        })
        .unwrap();
        host.close_durably().unwrap();
        let door = door_in(&machine.keys());
        let listener = UnixListener::bind(&door).unwrap();
        std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
        Self {
            machine,
            clock,
            door,
            listener,
        }
    }

    // Each linked pack identifies the engine which answered the caller.
    fn engine(&self, name: &'static str) -> Engine {
        let mut pack = Declaration::new(Name::new(name), Version::new(1, 0, 0));
        pack.body = BodyForm::Compiled;
        let opening = Opening {
            clock: self.clock.clone(),
            compiled: vec![pack],
            ..self.machine.opening()
        };
        let listener = self.listener.try_clone().unwrap();
        let (door, (tell, ended)) = (self.door.clone(), mpsc::channel());
        thread::spawn(move || {
            let mut host = Host::open(opening).unwrap();
            let served = host.serve_listeners(&door, None, vec![listener]);
            host.close_durably().unwrap();
            let _ = tell.send(served);
        });
        Engine { ended }
    }

    fn caller(&self) -> Caller {
        let stream = UnixStream::connect(&self.door).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        Caller(BufReader::new(stream))
    }

    fn stop(&self, engine: Engine) {
        let stopped = ask_waiting(&self.door, "stop", &json!({}), WAIT).unwrap();
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
        engine.ends();
    }

    fn answered_by(&self, name: &str) {
        let answer = self.caller().ask("linked");
        assert_eq!(engine_of(&answer.unwrap()), name);
    }

    fn proved(&self) -> (String, Value) {
        let key = OwnKey::of_kit(&self.machine.folder().join("kit")).unwrap();
        let mut proofs = fresh_proofs_as(&self.door, &key, 1).unwrap();
        proofs.remove(0)
    }

    fn read(&self, (name, proof): (String, Value)) -> Value {
        let read = json!({"verb": "people.read", "args": null, "call": name, "as": proof});
        ask_waiting(&self.door, "call", &read, WAIT).unwrap()
    }

    fn stop_and_behind_it<T: Send>(&self, behind: impl FnOnce() -> T + Send) -> (Caller, T) {
        // A beat is answered beside the loop: the engine took each connection made before it.
        let beat = || self.caller().ask("beat").unwrap();
        self.clock.shut();
        let mut stop = self.caller();
        stop.tell("stop", json!({})).unwrap();
        beat();
        thread::sleep(REACHES_THE_QUEUE);
        let heard = thread::scope(|scope| {
            let behind = scope.spawn(behind);
            thread::sleep(REACHES_THE_QUEUE);
            beat();
            self.clock.open();
            behind.join().unwrap()
        });
        (stop, heard)
    }

    fn next_answers_who_comes_now(&self, ending: Engine, mut stop: Caller) -> Engine {
        let mut late = self.caller();
        late.tell("linked", json!({})).unwrap();
        assert_eq!(stop.answer().unwrap()["result"]["stopping"], true);
        ending.ends();
        let next = self.engine("engine_b");
        assert_eq!(engine_of(&late.answer().unwrap()), "engine_b");
        next
    }
}

struct Engine {
    ended: mpsc::Receiver<io::Result<()>>,
}

impl Engine {
    fn ends(self) {
        self.ended.recv_timeout(WAIT).unwrap().unwrap();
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
    fn shut(&self) {
        let mut shut = self.shut.lock().unwrap();
        *shut = (true, false);
        let (_guard, late) = self
            .changed
            .wait_timeout_while(shut, WAIT, |(_, read)| !*read)
            .unwrap();
        assert!(!late.timed_out(), "the engine's loop reads its clock");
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
            let (next, late) = self.changed.wait_timeout(shut, WAIT).unwrap();
            assert!(!late.timed_out(), "the coordinator opens the latch");
            shut = next;
        }
        drop(shut);
        let (mut now, ahead) = (SystemClock.now(), self.ahead.load(Ordering::SeqCst));
        now.recording.0 += ahead;
        now.authority.0 += ahead;
        now
    }
}

struct Caller(BufReader<UnixStream>);

impl Caller {
    fn tell(&mut self, method: &str, params: Value) -> io::Result<()> {
        let line = json!({"jsonrpc": "2.0", "id": method, "method": method, "params": params});
        self.0.get_mut().write_all(format!("{line}\n").as_bytes())
    }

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

fn engine_of(answer: &Value) -> String {
    let named = answer["result"]["packs"][0]["name"].as_str();
    named.unwrap_or_else(|| panic!("{answer}")).to_owned()
}

fn the_old_engine_answers_every_line_it_took(kept: &Kept) {
    let a = kept.engine("engine_a");
    let mut held = kept.caller();
    held.ask("linked").unwrap();
    let mut silent = kept.caller();
    // A connection made after it is answered: the engine took `silent` too.
    kept.caller().ask("linked").unwrap();
    kept.clock.shut();
    let (mut in_hand, mut stop) = (kept.caller(), kept.caller());
    let read = json!({"verb": "people.read", "args": null});
    in_hand.tell("call", read).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    stop.tell("stop", json!({})).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    held.tell("linked", json!({})).unwrap();
    silent.tell("linked", json!({})).unwrap();
    thread::sleep(REACHES_THE_QUEUE);
    kept.clock.open();
    assert_eq!(in_hand.answer().unwrap()["result"]["answer"], "done");
    for caller in [&mut held, &mut silent] {
        assert_eq!(engine_of(&caller.answer().unwrap()), "engine_a");
    }
    assert_eq!(stop.answer().unwrap()["result"]["stopping"], true);
    a.ends();
}

fn an_idle_connection_ends_before_it_takes_a_line(kept: &Kept) {
    let a = kept.engine("engine_a");
    let mut held = kept.caller();
    held.ask("linked").unwrap();
    let _never_speaks = kept.caller();
    let began = Instant::now();
    kept.stop(a);
    assert!(began.elapsed() < SILENT_AFTER / 2);
    let told = held.tell("linked", json!({}));
    assert_eq!(told.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    let mut again = kept.caller();
    again.tell("linked", json!({})).unwrap();
    let b = kept.engine("engine_b");
    assert_eq!(engine_of(&again.answer().unwrap()), "engine_b");
    kept.stop(b);
}

fn swapping(
    kept: &Kept,
    engines: &[&'static str],
    period: Duration,
    workers: usize,
    call: impl Fn(usize) + Sync,
) {
    let over = AtomicBool::new(false);
    let deadline = Instant::now() + SWAP_LIMIT;
    let mut engine = kept.engine(engines[0]);
    kept.answered_by(engines[0]);
    let run = |n| {
        loop {
            assert!(Instant::now() < deadline, "engine swaps did not finish");
            call(n);
            if over.load(Ordering::SeqCst) {
                break;
            }
        }
    };
    let last = thread::scope(|scope| {
        let _signal = SignalOver(&over);
        for n in 0..workers {
            scope.spawn(move || run(n));
        }
        for next in &engines[1..] {
            thread::sleep(period);
            kept.stop(engine);
            engine = kept.engine(next);
            kept.answered_by(next);
        }
        thread::sleep(period);
        engine
    });
    kept.stop(last);
}

#[test]
fn update_swap_no_caller_is_refused_while_engines_change_places() {
    let kept = Kept::new();
    the_old_engine_answers_every_line_it_took(&kept);
    an_idle_connection_ends_before_it_takes_a_line(&kept);
    const ENGINES: [&str; 3] = ["engine_a", "engine_b", "engine_c"];
    let heard = Mutex::new(std::collections::BTreeSet::new());
    swapping(&kept, &ENGINES, REACHES_THE_QUEUE, 4, |_| {
        let began = Instant::now();
        let by = engine_of(&kept.caller().ask("linked").unwrap());
        assert!(began.elapsed() < SILENT_AFTER);
        heard.lock().unwrap().insert(by);
    });
    assert_eq!(
        heard.into_inner().unwrap(),
        ENGINES.map(str::to_owned).into()
    );
}

#[test]
fn update_swap_an_abandoned_challenge_runs_out_and_holds_no_stop() {
    let kept = Kept::new();
    let a = kept.engine("engine_a");
    kept.answered_by("engine_a");
    let (told_late, never_told) = (kept.proved(), kept.proved());
    let a_day = Duration::from_secs(24 * 60 * 60).as_millis() as u64;
    kept.clock.ahead.store(a_day, Ordering::SeqCst);
    let stale = |answer: Value| assert_eq!(answer["error"]["data"]["word"], "people.bad_proof");
    stale(kept.read(told_late));
    let (stop, ()) = kept.stop_and_behind_it(|| kept.answered_by("engine_a"));
    let b = kept.next_answers_who_comes_now(a, stop);
    stale(kept.read(never_told));
    kept.stop(b);
}

#[test]
fn update_swap_each_call_proved_to_the_old_engine_is_answered_by_the_next() {
    let kept = Kept::new();
    let a = kept.engine("engine_a");
    kept.answered_by("engine_a");
    let a_minute_ago = kept.proved();
    kept.clock.ahead.store(60 * 1000, Ordering::SeqCst);
    let just_now = kept.proved();
    let (stop, behind) = kept.stop_and_behind_it(|| kept.proved());
    let b = kept.next_answers_who_comes_now(a, stop);
    for proved in [a_minute_ago, just_now, behind] {
        let read = kept.read(proved);
        assert_eq!(read["result"]["answer"], "done", "{read}");
    }
    kept.stop(b);
}

#[test]
fn update_swap_no_proved_call_is_refused_while_engines_change_places() {
    let kept = Kept::new();
    let engines = ["engine_a", "engine_b", "engine_c", "engine_d"];
    swapping(&kept, &engines, 3 * REACHES_THE_QUEUE, 6, |n| {
        let proved = kept.proved();
        thread::sleep(Duration::from_millis(50 * n as u64));
        let read = kept.read(proved);
        assert_eq!(read["result"]["answer"], "done", "{read}");
    });
}
