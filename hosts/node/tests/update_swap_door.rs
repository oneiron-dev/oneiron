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
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys");
        std::fs::create_dir(&keys).unwrap();
        let private = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&keys, private).unwrap();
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
/// a call in hand for as long as the test says.
#[derive(Default)]
struct Latch {
    shut: Mutex<(bool, bool)>,
    changed: Condvar,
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
    let calls = || {
        let mut heard = Vec::new();
        while !over.load(Ordering::SeqCst) {
            let began = Instant::now();
            let answer = Caller::connect(&kept.door()).and_then(|mut one| one.ask("linked"));
            heard.push(engine_of(&answer.unwrap()));
            assert!(began.elapsed() < SILENT_AFTER);
        }
        heard
    };
    let (heard, engine) = thread::scope(|scope| {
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
        over.store(true, Ordering::SeqCst);
        let heard = callers.into_iter().flat_map(|one| one.join().unwrap());
        (heard.collect::<Vec<_>>(), engine)
    });
    assert!(ENGINES.iter().all(|name| heard.iter().any(|by| by == name)));
    kept.stop();
    engine.ends();
}
