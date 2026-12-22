//! The door of a listener the trusted host keeps, while one engine ends and the next begins: what a
//! swap of a serving engine by `host update --now` stands on. The test is the trusted host here: it
//! binds the listener, keeps it, and hands each engine a copy (`Host::serve_listeners`). An engine
//! answers every line it took, a connection it did not take waits for the next engine, and no
//! caller is refused. Every wait here is bounded.

use core_gate::types::{Clock, Times};
use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, Version};
use host_node::door::{SILENT_AFTER, ask_waiting, door_in};
use host_node::outside::SystemClock;
use host_node::{Host, Opening};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// The bound of every wait of these tests.
const WAIT: Duration = Duration::from_secs(30);

/// Long enough for a line written on a taken connection to reach the engine's queue.
const REACHES_THE_QUEUE: Duration = Duration::from_millis(100);

/// The vault's two folders, and the listener at `<keys>/door` that the test keeps through every
/// engine that serves it.
struct Kept {
    dir: tempfile::TempDir,
    listener: UnixListener,
}

impl Kept {
    fn new() -> Kept {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let keys = dir.path().join("keys");
        std::fs::create_dir(&keys).expect("the keys folder");
        let private = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&keys, private).expect("the folder's mode");
        let door = door_in(&keys);
        let listener = UnixListener::bind(&door).expect("the trusted host binds the door");
        let owners = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&door, owners).expect("the door's mode");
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
        let listener = self.listener.try_clone().expect("a copy of the listener");
        let (door, (tell, ended)) = (self.door(), mpsc::channel());
        thread::spawn(move || {
            let mut host = Host::open(opening).unwrap_or_else(|no| panic!("the vault opens: {no}"));
            let served = host.serve_listeners(&door, None, vec![listener]);
            host.close_durably().expect("the vault closes");
            let _ = tell.send(served);
        });
        Engine { ended }
    }

    /// Waits for the engine `name` to answer a caller of its own.
    fn answered_by(&self, name: &str) {
        let asked = Caller::connect(&self.door()).and_then(|mut one| one.ask("linked"));
        let answer = asked.unwrap_or_else(|e| panic!("{name} does not answer: {e}"));
        assert_eq!(engine_of(&answer), name);
    }

    /// The Owner's stop, answered.
    fn stop(&self) {
        let stopped = ask_waiting(&self.door(), "stop", &json!({}), WAIT).expect("the stop");
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    }
}

/// An engine that serves on a thread of its own and closes its vault before it ends.
struct Engine {
    ended: mpsc::Receiver<io::Result<()>>,
}

impl Engine {
    fn ends(self) {
        let ended = self.ended.recv_timeout(WAIT);
        let served = ended.expect("the engine ends within the wait");
        served.expect("the serving ends well");
    }
}

/// This machine's clock, which holds whoever reads it while it is shut: the engine's loop then has
/// a call in hand for as long as the test says.
#[derive(Default)]
struct Latch {
    shut: Mutex<(bool, bool)>,
    changed: Condvar,
}

impl Latch {
    /// Shuts the clock and waits until the engine's loop stands at it.
    fn shut(&self) {
        let mut shut = self.shut.lock().expect("the latch");
        *shut = (true, false);
        while !shut.1 {
            let (now, late) = self.changed.wait_timeout(shut, WAIT).expect("the latch");
            assert!(!late.timed_out(), "the engine's loop reads its clock");
            shut = now;
        }
    }

    fn open(&self) {
        *self.shut.lock().expect("the latch") = (false, false);
        self.changed.notify_all();
    }
}

impl Clock for Latch {
    fn now(&self) -> Times {
        let mut shut = self.shut.lock().expect("the latch");
        while shut.0 {
            shut.1 = true;
            self.changed.notify_all();
            shut = self.changed.wait(shut).expect("the latch");
        }
        drop(shut);
        SystemClock.now()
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

/// With a call in hand and the stop behind it, lines come on a connection held since earlier and on
/// one that said nothing yet. The engine took them all, so it answers them all, the stop last.
#[test]
fn update_swap_the_old_engine_answers_every_line_it_took() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let a = kept.engine("engine_a", &clock);
    let connect = || Caller::connect(&kept.door()).expect("a connection to the door");
    let mut held = connect();
    held.ask("linked").expect("the held connection is answered");
    let mut silent = connect();
    // A connection made after it is answered: the engine took `silent` too.
    connect().ask("linked").expect("the next is answered");

    clock.shut();
    let (mut in_hand, mut stop) = (connect(), connect());
    let read = json!({"verb": "people.read", "args": null});
    in_hand.tell("call", read).expect("the call in hand");
    thread::sleep(REACHES_THE_QUEUE);
    stop.tell("stop", json!({})).expect("the stop");
    thread::sleep(REACHES_THE_QUEUE);
    held.tell("linked", json!({}))
        .expect("a line behind the stop");
    silent
        .tell("linked", json!({}))
        .expect("a first line behind the stop");
    thread::sleep(REACHES_THE_QUEUE);
    clock.open();

    let read = in_hand.answer().expect("the call in hand is answered");
    assert_eq!(read["result"]["answer"], "done", "{read}");
    for (caller, line) in [(&mut held, "held"), (&mut silent, "silent")] {
        let answer = caller.answer();
        let answer = answer.unwrap_or_else(|e| panic!("the {line} line was lost: {e}"));
        assert_eq!(engine_of(&answer), "engine_a");
    }
    let stopped = stop.answer().expect("the stop is answered");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    a.ends();
}

/// A connection its caller holds without a word neither holds the swap up nor swallows the next
/// line: that line is not taken at all, and told again it is the next engine's.
#[test]
fn update_swap_an_idle_connection_ends_before_it_takes_a_line() {
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let a = kept.engine("engine_a", &clock);
    let mut held = Caller::connect(&kept.door()).expect("a connection");
    held.ask("linked").expect("the held connection is answered");
    let _never_speaks = Caller::connect(&kept.door()).expect("a silent connection");
    let began = Instant::now();
    kept.stop();
    a.ends();
    let took = began.elapsed();
    assert!(
        took < SILENT_AFTER / 2,
        "idle callers held the swap up for {took:?}"
    );
    let told = held.tell("linked", json!({}));
    let kind = told.expect_err("the line was not taken").kind();
    assert_eq!(kind, io::ErrorKind::BrokenPipe);

    let mut again = Caller::connect(&kept.door()).expect("the door is still there");
    again
        .tell("linked", json!({}))
        .expect("the line told again");
    let b = kept.engine("engine_b", &clock);
    let answer = again.answer().expect("the next engine answers it");
    assert_eq!(engine_of(&answer), "engine_b");
    kept.stop();
    b.ends();
}

/// Six callers call without a pause while four engines follow one another at the one listener:
/// every call is answered inside the door's budget, and each engine answered some.
#[test]
fn update_swap_no_caller_is_refused_while_engines_change_places() {
    const ENGINES: [&str; 4] = ["engine_a", "engine_b", "engine_c", "engine_d"];
    let (kept, clock) = (Kept::new(), Arc::new(Latch::default()));
    let over = Arc::new(AtomicBool::new(false));
    let mut engine = kept.engine(ENGINES[0], &clock);
    // The vault is made before anybody calls: a swap never waits for that.
    kept.answered_by(ENGINES[0]);
    let calling = |_| {
        let (door, over) = (kept.door(), over.clone());
        thread::spawn(move || {
            let mut heard = Vec::new();
            while !over.load(Ordering::SeqCst) {
                let began = Instant::now();
                let answer = Caller::connect(&door).and_then(|mut one| one.ask("linked"));
                heard.push((answer.map(|a| engine_of(&a)), began.elapsed()));
            }
            heard
        })
    };
    let callers: Vec<_> = (0..6).map(calling).collect();
    for next in &ENGINES[1..] {
        thread::sleep(Duration::from_millis(300));
        kept.stop();
        engine.ends();
        engine = kept.engine(next, &clock);
        kept.answered_by(next);
    }
    thread::sleep(Duration::from_millis(300));
    over.store(true, Ordering::SeqCst);
    let heard = callers.into_iter().map(|one| one.join().expect("a caller"));
    let heard: Vec<_> = heard.flatten().collect();
    let lost: Vec<_> = heard.iter().filter_map(|(a, _)| a.as_ref().err()).collect();
    assert!(
        lost.is_empty(),
        "{} of {} calls were lost: {lost:?}",
        lost.len(),
        heard.len()
    );
    let slowest = heard.iter().map(|(_, took)| *took).max().expect("calls");
    assert!(slowest < SILENT_AFTER, "a call waited {slowest:?}");
    println!(
        "{} calls, none lost, the slowest in {slowest:?}",
        heard.len()
    );
    for name in ENGINES {
        let answered = heard
            .iter()
            .any(|(by, _)| by.as_ref().is_ok_and(|by| by == name));
        assert!(answered, "{name} answered no caller");
    }
    kept.stop();
    engine.ends();
}
