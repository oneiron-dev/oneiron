//! A release that comes in `automatic` mode while the engine is at work. The trusted host keeps
//! both listeners and hands copies of them to the offer; each engine is a separate program with
//! the real `run` entry point and a pack that names it. Nobody presses `--now`, but where a test
//! says so. Every wait is bounded.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, Version,
};
use host_node::door::{self, SILENT_AFTER, inherited};
use host_node::program::{self, Linked};
use serde_json::{Value, json};
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const WAIT: Duration = Duration::from_secs(60);
/// Longer than the longest pause between two looks of a waiting offer at the engine.
const SEVERAL_LOOKS: Duration = Duration::from_millis(2500);
const CHANGE: &str = "B waits its turn";
const IDLE: &str = "waiting for idle";

fn until(note: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "timed out: {note}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The program pack, with a read that stays in hand inside the engine while `hold-read` is there.
struct Gated;

impl CompiledBody for Gated {
    fn pin(&self) -> Pin {
        pack_program::body().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &pack_program::verbs::RECEIPTS && Path::new("hold-read").exists() {
            fs::write("reading", std::process::id().to_string()).unwrap();
            until("finish the read", || !Path::new("hold-read").exists());
        }
        pack_program::body().call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        pack_program::body().hook(name, cx, view, point)
    }
}

fn linked() -> Linked {
    let name = if std::env::var("ENGINE").unwrap() == "a" {
        "engine_a"
    } else {
        "engine_b"
    };
    let mut marker = Declaration::new(Name::new(name), Version::new(1, 0, 0));
    marker.body = BodyForm::Compiled;
    Linked::default().declaration(marker).pack(
        pack_program::declaration(),
        Gated,
        pack_program::forms,
    )
}

/// Run by the installed launchers, with exactly the command's arguments.
#[test]
fn update_engine() {
    let Ok(role) = std::env::var("ENGINE") else {
        return;
    };
    let args = std::env::var("RUN_WORDS").unwrap();
    let words: Vec<_> = args.lines().collect();
    if words == ["id"] {
        return;
    }
    assert_eq!(words[0], "run");
    let mut log = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open("engines")
        .unwrap();
    writeln!(log, "{role} {}", std::process::id()).unwrap();
    match role.as_str() {
        "a" | "b" => (),
        "exit" => std::process::exit(4),
        "gated" => {
            fs::write("starting", "").unwrap();
            until("the waiting call is written", || Path::new("go").exists());
        }
        _ => unreachable!(),
    }
    assert_eq!(
        program::main_on("engine", linked, |_| {}, &words),
        ExitCode::SUCCESS
    );
    fs::write(format!("closed-{}", std::process::id()), "").unwrap();
}

fn release(role: &str) -> String {
    let test = concat!(module_path!(), "::update_engine");
    let test = test.split_once("::").unwrap().1;
    format!(
        r#"#!/bin/sh
export ENGINE={role}
export RUN_WORDS="$(printf '%s\n' "$@")"
exec "$TEST_ENGINE" --exact {test} --nocapture
"#
    )
}

/// The part of a run's command that goes on until the file `end` is there. Bounded, so that a test
/// that fails leaves nothing behind for long.
fn waits(end: &str) -> String {
    format!("n=0; while [ ! -e {end} ] && [ $n -lt 2400 ]; do sleep 0.05; n=$((n+1)); done")
}

fn ask(path: &Path, method: &str, params: Value) -> Value {
    let answer = door::ask_waiting(path, method, &params, SILENT_AFTER).unwrap();
    assert!(answer.get("result").is_some(), "{answer}");
    answer["result"].clone()
}

fn call(path: &Path, verb: &str, args: Value) -> Value {
    let answer = ask(path, "call", json!({"verb":verb,"args":args}));
    assert_eq!(answer["answer"], "done", "{answer}");
    answer["output"].clone()
}

fn finish(mut child: Child) -> Output {
    until("process exit", || child.try_wait().unwrap().is_some());
    child.wait_with_output().unwrap()
}

fn said(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn refused(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// A home whose installed command A serves on the listeners that the trusted host keeps. Nothing
/// waits, and no update mode was ever chosen: that is `automatic`.
struct Home {
    root: tempfile::TempDir,
    owner: PathBuf,
    seats: PathBuf,
    listeners: Vec<UnixListener>,
    a: Option<Child>,
}

impl Home {
    fn start() -> Self {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let path = root.path();
        let (keys, data) = (path.join("keys"), path.join("data"));
        let made = Command::new(NODE)
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--first-person", "Ann", "--recovery-kit"])
            .arg(path.join("kit"))
            .env("HOME", path)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let owner = door::door_in(&keys);
        let seats = path.join("seats");
        let listeners = [&seats, &owner]
            .map(|at| {
                let listener = UnixListener::bind(at).unwrap();
                fs::set_permissions(at, Permissions::from_mode(0o600)).unwrap();
                listener
            })
            .into();
        let mut home = Self {
            root,
            owner,
            seats,
            listeners,
            a: None,
        };
        // The updater installs A: it writes a file of its own, closes it and renames it into place,
        // and it has ended before A is run. If this process wrote the command, a child that another
        // test's thread has just forked could still hold it open for writing, and A would not start.
        said(&finish(home.offer("a")));
        home.start_a();
        home.serves("engine_a");
        home
    }

    /// The trusted host starts the installed command A.
    fn start_a(&mut self) {
        // Its log goes to a file: in this program's own output it cuts the lines of the results in two.
        let log = fs::File::options()
            .append(true)
            .create(true)
            .open(self.at("a.log"))
            .unwrap();
        let mut engine = self.command(&self.at(".oneiron/bin/oneiron"));
        engine
            .current_dir(self.root.path())
            .arg("run")
            .args([self.at("data"), self.at("keys")])
            .arg("--seats")
            .arg(&self.seats)
            .args(["--code-fence", "none"])
            .stdout(Stdio::null())
            .stderr(log);
        self.a = Some(inherited::spawn(engine, &self.listeners).unwrap());
    }

    /// The Owner stops A: a run it had in flight is cut.
    fn stop_a(&mut self) {
        self.stop();
        assert!(finish(self.a.take().unwrap()).status.success());
    }

    fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("TEST_ENGINE", std::env::current_exe().unwrap())
            .env("HOME", self.root.path())
            .env(door::DOOR_VAR, &self.owner);
        cmd
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// `host update` with `words`, on copies of both listeners.
    fn update(&self, words: &[&str]) -> Child {
        let mut cmd = self.command(Path::new(NODE));
        cmd.args(["host", "update"])
            .args(words)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        inherited::spawn(cmd, &self.listeners).unwrap()
    }

    /// Offers the release `role` as version 2.
    fn offer(&self, role: &str) -> Child {
        let (program, record) = (self.at("release"), self.at("record.json"));
        let text = release(role);
        let hash = core_base::fingerprint::file_hash(text.as_bytes());
        fs::write(&program, &text).unwrap();
        let named = json!({
            "version": "2",
            "changes": [CHANGE],
            "executable_hash": core_base::hex::encode(&hash),
        });
        fs::write(&record, named.to_string()).unwrap();
        let (program, record) = (program.to_str().unwrap(), record.to_str().unwrap());
        self.update(&["--offer", program, "--record", record])
    }

    /// `host update` with `words` in an Owner's shell, which was handed no listeners.
    fn shell(&self, words: &[&str]) -> Output {
        let mut cmd = self.command(Path::new(NODE));
        cmd.args(["host", "update"]).args(words).output().unwrap()
    }

    fn status(&self) -> String {
        said(&self.shell(&["--status"]))
    }

    fn status_json(&self) -> Value {
        serde_json::from_str(&said(&self.shell(&["--status", "--json"]))).unwrap()
    }

    /// Both forms of `--status` name version 2 and say that it waits for idle.
    fn waits_for_idle(&self) {
        let text = self.status();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[..2], ["update mode: automatic", "waiting update: 2"]);
        assert!(lines[2].starts_with(IDLE), "{text}");
        assert_eq!(lines[3..], ["waiting changes:", &format!("- {CHANGE}")]);
        let json = self.status_json();
        assert_eq!(json["mode"], "automatic", "{json}");
        assert_eq!(json["waiting_version"], "2", "{json}");
        assert_eq!(json["waiting_changes"], json!([CHANGE]), "{json}");
        assert_eq!(json["waiting_for_idle"], true, "{json}");
    }

    /// Neither form of `--status` says that anything waits for idle; what waits, if anything does.
    fn waits_for_no_idle(&self) -> Value {
        let text = self.status();
        assert!(!text.contains("idle"), "{text}");
        let json = self.status_json();
        assert_eq!(json["waiting_for_idle"], false, "{json}");
        json["waiting_version"].clone()
    }

    fn until_waiting_for_idle(&self) {
        until("the offer waits for idle", || self.status().contains(IDLE));
        self.waits_for_idle();
    }

    /// Who answers at both sides of the door.
    fn serves(&self, name: &str) {
        for path in [&self.owner, &self.seats] {
            let linked = ask(path, "linked", json!({}));
            assert_eq!(linked["packs"][0]["name"], name);
        }
    }

    /// A is the only engine that ever ran, it is alive, it answers, and it is the command.
    fn a_was_left_alone(&mut self) {
        assert!(self.a.as_mut().unwrap().try_wait().unwrap().is_none());
        self.serves("engine_a");
        assert_eq!(self.engines(), ["a"]);
        assert_eq!(self.installed(), release("a"));
    }

    fn installed(&self) -> String {
        fs::read_to_string(self.at(".oneiron/bin/oneiron")).unwrap()
    }

    /// The roles of the engines that were started, in their order.
    fn engines(&self) -> Vec<String> {
        let log = fs::read_to_string(self.at("engines")).unwrap();
        log.lines()
            .map(|line| line.split_once(' ').unwrap().0.to_string())
            .collect()
    }

    fn install_program(&self) {
        let install = self
            .command(Path::new(NODE))
            .args(["install", "program"])
            .output()
            .unwrap();
        assert!(install.status.success(), "{install:?}");
    }

    /// Starts a run that goes on until [`Home::end_run`], and gives its receipt.
    fn run(&self) -> Value {
        self.install_program();
        let started = call(
            &self.owner,
            "program.run",
            json!({
                "work":"job", "worktree":self.root.path(), "expect":"ended by itself", "env":[],
                "command":format!("echo began >> starts; {}; echo ended by itself", waits("end-run")),
            }),
        );
        assert_eq!(started["state"], "Running");
        until("the run is in flight", || self.at("starts").exists());
        self.receipt()
    }

    fn end_run(&self) {
        fs::write(self.at("end-run"), "").unwrap();
    }

    /// The one receipt of the run.
    fn receipt(&self) -> Value {
        let receipts = call(&self.owner, "program.receipts", json!("job"));
        assert_eq!(receipts.as_array().unwrap().len(), 1, "{receipts}");
        receipts[0].clone()
    }

    fn stop(&self) {
        let pid = ask(&self.owner, "started_as", json!({}))["pid"].clone();
        assert_eq!(ask(&self.owner, "stop", json!({}))["stopping"], true);
        until("last engine closed", || {
            self.at(&format!("closed-{pid}")).exists()
        });
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::write(self.at("end-run"), "");
        if let Some(child) = &mut self.a {
            let _ = child.kill();
            let _ = child.wait();
        }
        // On a test failure, don't leave a successor serving in its temporary home.
        let _ = door::ask_waiting(&self.owner, "stop", &json!({}), Duration::from_millis(200));
        if thread::panicking() {
            let log = fs::read_to_string(self.at("a.log"));
            eprintln!("A said:\n{}", log.unwrap_or_default());
        }
    }
}

#[test]
fn update_automatic_waits_for_the_run_and_then_serves_with_no_press() {
    let mut home = Home::start();
    let before = home.run();
    assert_eq!(before["state"], "Running", "{before}");
    let mut offer = home.offer("gated");
    home.until_waiting_for_idle();
    let start = Instant::now();
    while start.elapsed() < SEVERAL_LOOKS {
        home.a_was_left_alone();
        home.waits_for_idle();
        assert!(offer.try_wait().unwrap().is_none(), "the offer gave up");
    }
    assert_eq!(home.receipt(), before);

    home.end_run();
    let ended = finish(home.a.take().unwrap());
    assert!(ended.status.success(), "{ended:?}");
    until("B has started", || home.at("starting").exists());
    // A has ended and B has not opened the vault yet: a line told now is answered, by B.
    let mut stream = UnixStream::connect(&home.owner).unwrap();
    stream.set_read_timeout(Some(SILENT_AFTER)).unwrap();
    let line = json!({"jsonrpc":"2.0", "id":1, "method":"linked", "params":{}});
    writeln!(stream, "{line}").unwrap();
    fs::write(home.at("go"), "").unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["result"]["packs"][0]["name"], "engine_b");

    let told = said(&finish(offer));
    assert_eq!(told, format!("installed update: 2\nchanges:\n- {CHANGE}\n"));
    home.serves("engine_b");
    assert_eq!(home.engines(), ["a", "gated"]);
    assert_eq!(home.installed(), release("gated"));
    assert_eq!(home.status(), "update mode: automatic\n");
    assert_eq!(home.waits_for_no_idle(), Value::Null);
    // The run went to its own end in A: it was not cut, and it was not started again in B.
    let after = home.receipt();
    assert_eq!(after["receipt"], before["receipt"]);
    assert_eq!(after["state"], "Ended", "{after}");
    assert_eq!(after["reads"], "done command passed", "{after}");
    assert_eq!(fs::read_to_string(home.at("starts")).unwrap(), "began\n");
    home.stop();
}

#[test]
fn update_automatic_forces_nothing_on_a_run_that_does_not_end() {
    let mut home = Home::start();
    let before = home.run();
    let mut offer = home.offer("b");
    home.until_waiting_for_idle();
    let start = Instant::now();
    while start.elapsed() < 2 * SEVERAL_LOOKS {
        home.a_was_left_alone();
        home.waits_for_idle();
        assert!(offer.try_wait().unwrap().is_none(), "the offer gave up");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(home.receipt(), before);
    // An offer that is ended waits no longer, and `--status` does not say so. A goes on.
    offer.kill().unwrap();
    offer.wait().unwrap();
    assert_eq!(home.waits_for_no_idle(), "2");
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    home.stop();
}

#[test]
fn update_automatic_waits_for_the_call_in_hand() {
    let mut home = Home::start();
    let before = home.run();
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    fs::write(home.at("hold-read"), "").unwrap();
    let path = home.owner.clone();
    let read = json!({"verb":"program.receipts", "args":"job"});
    let in_hand = thread::spawn(move || door::ask(&path, "call", &read).unwrap());
    until("A has the call in hand", || home.at("reading").exists());
    let mut offer = home.offer("b");
    home.until_waiting_for_idle();
    thread::sleep(SEVERAL_LOOKS);
    home.waits_for_idle();
    assert!(offer.try_wait().unwrap().is_none(), "the offer gave up");
    assert!(home.a.as_mut().unwrap().try_wait().unwrap().is_none());
    assert_eq!(home.engines(), ["a"]);
    assert_eq!(home.installed(), release("a"));
    assert!(!in_hand.is_finished());

    fs::remove_file(home.at("hold-read")).unwrap();
    let read = in_hand.join().unwrap();
    let receipt = &read["result"]["output"][0]["receipt"];
    assert_eq!(*receipt, before["receipt"], "{read}");
    said(&finish(offer));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    home.stop();
}

#[test]
fn update_automatic_on_an_idle_engine_swaps_at_once() {
    let mut home = Home::start();
    let told = said(&finish(home.offer("b")));
    assert_eq!(told, format!("installed update: 2\nchanges:\n- {CHANGE}\n"));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "b"]);
    assert_eq!(home.installed(), release("b"));
    assert_eq!(home.waits_for_no_idle(), Value::Null);
    home.stop();
}

#[test]
fn update_automatic_that_cannot_serve_brings_a_back() {
    let mut home = Home::start();
    let error = refused(&finish(home.offer("exit")));
    assert!(error.contains("exit status: 4"), "{error}");
    assert!(error.contains("previous engine was restored"), "{error}");
    home.serves("engine_a");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "exit", "a"]);
    assert_eq!(home.installed(), release("a"));
    assert_eq!(home.waits_for_no_idle(), "2");
    home.stop();
}

#[test]
fn update_automatic_installs_at_once_where_no_engine_serves() {
    let mut home = Home::start();
    home.stop_a();
    let told = said(&finish(home.offer("b")));
    assert_eq!(told, format!("installed update: 2\nchanges:\n- {CHANGE}\n"));
    assert_eq!(home.installed(), release("b"));
    // The trusted host starts the engine; the offer only ran the release's `id`.
    assert_eq!(home.engines(), ["a"]);
    assert_eq!(home.waits_for_no_idle(), Value::Null);
}

#[test]
fn update_on_press_and_pinned_are_unchanged_on_a_serving_engine() {
    let mut home = Home::start();
    let waits = format!("waiting update: 2\nwaiting changes:\n- {CHANGE}\n");
    said(&home.shell(&["--pin"]));
    let error = refused(&finish(home.offer("b")));
    assert!(error.contains("update is pinned to version"), "{error}");
    assert_eq!(home.waits_for_no_idle(), Value::Null);
    said(&home.shell(&["--unpin"]));

    said(&home.shell(&["--mode", "on-press"]));
    let before = home.run();
    assert_eq!(said(&finish(home.offer("b"))), waits);
    assert_eq!(home.status(), format!("update mode: on-press\n{waits}"));
    assert_eq!(home.waits_for_no_idle(), "2");
    assert_eq!(home.receipt(), before);
    // The end of the run swaps nothing: only a press does.
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    assert_eq!(home.status(), format!("update mode: on-press\n{waits}"));
    said(&home.shell(&["--pin"]));
    let error = refused(&finish(home.update(&["--now"])));
    assert!(error.contains("update is pinned to version"), "{error}");
    home.a_was_left_alone();
    said(&home.shell(&["--unpin"]));
    let told = said(&finish(home.update(&["--now"])));
    assert!(told.starts_with("installed waiting update: 2\n"), "{told}");
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    home.stop();
}

#[test]
fn update_automatic_that_waits_follows_a_mode_chosen_meanwhile() {
    let mut home = Home::start();
    home.run();
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    said(&home.shell(&["--mode", "on-press"]));
    let told = said(&finish(offer));
    assert_eq!(
        told,
        format!("waiting update: 2\nwaiting changes:\n- {CHANGE}\n")
    );
    assert_eq!(home.waits_for_no_idle(), "2");
    said(&home.shell(&["--mode", "automatic"]));
    // Automatic again, but the offer that waited has ended.
    assert_eq!(home.waits_for_no_idle(), "2");

    let offer = home.offer("b");
    home.until_waiting_for_idle();
    said(&home.shell(&["--pin"]));
    let error = refused(&finish(offer));
    assert!(error.contains("update is pinned to version"), "{error}");
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    home.stop();
}

/// `--unpin` brings `automatic` back, and a release that waited through the pin goes by it: on the
/// listeners of an engine at work it waits for idle too, with no `--now`. That is so for a release
/// that was kept for the press before the pin, and for one whose offer the pin refused.
#[test]
fn update_unpin_to_automatic_waits_for_the_run_and_then_serves_with_no_press() {
    for kept_for_the_press in [true, false] {
        let mut home = Home::start();
        let before = home.run();
        if kept_for_the_press {
            said(&home.shell(&["--mode", "on-press"]));
            said(&finish(home.offer("b")));
            said(&home.shell(&["--mode", "automatic"]));
            said(&home.shell(&["--pin"]));
        } else {
            let offer = home.offer("b");
            home.until_waiting_for_idle();
            said(&home.shell(&["--pin"]));
            let error = refused(&finish(offer));
            assert!(error.contains("update is pinned to version"), "{error}");
        }
        assert_eq!(home.waits_for_no_idle(), "2");

        let mut unpin = home.update(&["--unpin"]);
        home.until_waiting_for_idle();
        let start = Instant::now();
        while start.elapsed() < SEVERAL_LOOKS {
            home.a_was_left_alone();
            home.waits_for_idle();
            assert!(unpin.try_wait().unwrap().is_none(), "the update gave up");
        }
        assert_eq!(home.receipt(), before);

        home.end_run();
        let told = said(&finish(unpin));
        let installed = format!("installed waiting update: 2\nchanges:\n- {CHANGE}\n");
        assert_eq!(
            told,
            format!("update mode unpinned to automatic\n{installed}")
        );
        home.serves("engine_b");
        assert!(finish(home.a.take().unwrap()).status.success());
        assert_eq!(home.engines(), ["a", "b"]);
        assert_eq!(home.installed(), release("b"));
        let command = fs::metadata(home.at(".oneiron/bin/oneiron")).unwrap();
        assert_eq!(command.permissions().mode() & 0o777, 0o755);
        assert_eq!(home.waits_for_no_idle(), Value::Null);
        assert_eq!(home.receipt()["state"], "Ended");
        home.stop();
    }
}

/// A pin that came and went while the offer's question waited behind a call in hand was not heard
/// of by that offer, which goes on. An `--unpin` in a shell, which has no listeners to swap the
/// engine on, does not take the release out of its hands.
#[test]
fn update_unpin_leaves_the_release_to_the_offer_that_waits_with_it() {
    let mut home = Home::start();
    let before = home.run();
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    fs::write(home.at("hold-read"), "").unwrap();
    let path = home.owner.clone();
    let read = json!({"verb":"program.receipts", "args":"job"});
    let in_hand = thread::spawn(move || door::ask(&path, "call", &read).unwrap());
    until("A has the call in hand", || home.at("reading").exists());
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    said(&home.shell(&["--pin"]));
    assert_eq!(home.waits_for_no_idle(), "2");
    let told = said(&home.shell(&["--unpin"]));
    assert_eq!(told, "update mode unpinned to automatic\n");
    home.waits_for_idle();
    assert_eq!(home.installed(), release("a"));
    assert!(!in_hand.is_finished());

    fs::remove_file(home.at("hold-read")).unwrap();
    let read = in_hand.join().unwrap();
    let receipt = &read["result"]["output"][0]["receipt"];
    assert_eq!(*receipt, before["receipt"], "{read}");
    let told = said(&finish(offer));
    assert_eq!(told, format!("installed update: 2\nchanges:\n- {CHANGE}\n"));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "b"]);
    home.stop();
}

/// `--now` is the Owner's own word: it never waits for the run that an automatic offer waits for.
#[test]
fn update_now_goes_before_the_automatic_offer_that_waits() {
    let mut home = Home::start();
    home.run();
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    let pressed = said(&finish(home.update(&["--now"])));
    assert!(pressed.starts_with("installed waiting update: 2\n"));
    let told = said(&finish(offer));
    assert!(told.starts_with("installed update: 2\n"), "{told}");
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "b"]);
    assert_eq!(home.receipt()["state"], "Cut");
    home.stop();
}

/// A newer release takes the place of the one that waits: the newer is swapped in, once.
#[test]
fn update_automatic_offers_that_wait_give_way_to_the_newest() {
    let mut home = Home::start();
    home.run();
    let older = home.offer("exit");
    home.until_waiting_for_idle();
    let newer = home.offer("b");
    let error = refused(&finish(older));
    assert!(error.contains("another update took its place"), "{error}");
    home.until_waiting_for_idle();
    home.end_run();
    said(&finish(newer));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "b"]);
    home.stop();
}

/// The Owner stops the engine that an offer waits for, and nobody starts it again. The release is
/// installed then, as in any idle installation; the offer does not start what the Owner stopped.
#[test]
fn update_automatic_does_not_start_an_engine_the_owner_stopped() {
    let mut home = Home::start();
    home.run();
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    home.stop_a();
    let told = said(&finish(offer));
    assert_eq!(told, format!("installed update: 2\nchanges:\n- {CHANGE}\n"));
    assert_eq!(home.installed(), release("b"));
    assert_eq!(home.engines(), ["a"]);
    assert_eq!(home.waits_for_no_idle(), Value::Null);
}

/// The engine is restarted while an offer waits for it: the offer goes on, and swaps the new one,
/// which is idle from the start.
#[test]
fn update_automatic_outlasts_a_restart_of_the_engine() {
    let mut home = Home::start();
    home.run();
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    home.stop_a();
    thread::sleep(SEVERAL_LOOKS);
    home.start_a();
    said(&finish(offer));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "a", "b"]);
    home.stop();
}

/// The engine crashes with a call in hand, and the question of the offer that waits behind it is
/// cut off. An engine that may be started again is no idle installation yet.
#[test]
fn update_automatic_outlasts_a_crash_of_the_engine() {
    let mut home = Home::start();
    home.install_program();
    fs::write(home.at("hold-read"), "").unwrap();
    let path = home.owner.clone();
    let read = json!({"verb":"program.receipts", "args":"job"});
    let in_hand = thread::spawn(move || door::ask(&path, "call", &read));
    until("A has the call in hand", || home.at("reading").exists());
    let offer = home.offer("b");
    home.until_waiting_for_idle();
    thread::sleep(Duration::from_millis(500));
    let mut a = home.a.take().unwrap();
    a.kill().unwrap();
    a.wait().unwrap();
    assert!(in_hand.join().unwrap().is_err());
    fs::remove_file(home.at("hold-read")).unwrap();
    thread::sleep(SEVERAL_LOOKS);
    home.waits_for_idle();
    assert_eq!(home.installed(), release("a"));
    home.start_a();
    said(&finish(offer));
    home.serves("engine_b");
    assert!(finish(home.a.take().unwrap()).status.success());
    assert_eq!(home.engines(), ["a", "a", "b"]);
    home.stop();
}

#[test]
fn update_automatic_with_a_partial_listener_set_leaves_a_serving() {
    let mut home = Home::start();
    let seats = home.listeners.remove(0);
    let error = refused(&finish(home.offer("b")));
    assert!(error.contains("update 2 still waits: "), "{error}");
    assert!(error.contains("has no listener"), "{error}");
    home.a_was_left_alone();
    assert_eq!(home.waits_for_no_idle(), "2");
    drop(seats);
    home.stop();
}

/// An engine that is being stopped tells an offer that it does not stop for it: the offer would
/// start the successor that whoever stopped the engine did not ask for.
#[test]
fn update_stop_if_idle_takes_no_credit_for_the_stop_of_another() {
    let mut home = Home::start();
    home.run();
    fs::write(home.at("hold-read"), "").unwrap();
    let ask_beside = |method: &'static str, params: Value| {
        let path = home.owner.clone();
        thread::spawn(move || door::ask(&path, method, &params).unwrap())
    };
    let read = ask_beside("call", json!({"verb":"program.receipts", "args":"job"}));
    until("A has the call in hand", || home.at("reading").exists());
    // Both words wait behind that call. Were they taken the other way round, the run is in flight.
    let stop = ask_beside("stop", json!({}));
    thread::sleep(Duration::from_millis(100));
    let if_idle = ask_beside("stop_if_idle", json!({}));
    thread::sleep(Duration::from_millis(100));
    fs::remove_file(home.at("hold-read")).unwrap();
    let answers = [read, if_idle, stop].map(|asked| asked.join().unwrap());
    assert_eq!(answers[0]["result"]["answer"], "done", "{answers:?}");
    assert_eq!(answers[1]["result"], json!({"stopping": false}));
    assert_eq!(answers[2]["result"]["stopping"], true, "{answers:?}");
    assert!(finish(home.a.take().unwrap()).status.success());
}

/// An offer that gave up, or was ended, starts no successor: the word it left behind stops nothing.
#[test]
fn update_stop_if_idle_of_an_asker_that_left_stops_nothing() {
    let mut home = Home::start();
    for _ in 0..20 {
        let mut stream = UnixStream::connect(&home.owner).unwrap();
        let line = json!({"jsonrpc":"2.0", "id":1, "method":"stop_if_idle", "params":{}});
        writeln!(stream, "{line}").unwrap();
    }
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    home.stop();
}

/// The word the offer tells the engine: taken from the Owner alone, and refused for a run that the
/// line just before it asked for, which the engine has not started yet.
#[test]
fn update_stop_if_idle_leaves_a_run_just_asked_for() {
    let mut home = Home::start();
    let answer = door::ask_waiting(&home.seats, "stop_if_idle", &json!({}), SILENT_AFTER).unwrap();
    let why = answer["error"]["message"].as_str().unwrap();
    assert!(why.contains("Owner's side"), "{answer}");
    home.run();
    home.end_run();
    until("the run ended", || home.receipt()["state"] == "Ended");
    for n in 0..5 {
        let (work, end) = (format!("next-{n}"), format!("end-{n}"));
        fs::write(home.at("hold-read"), "").unwrap();
        // One line of two calls: while the read is held in hand, the word comes in behind both.
        let line = json!({"calls":[
            {"verb":"program.receipts", "args":"job"},
            {"verb":"program.run", "args":{
                "work":work, "worktree":home.root.path(), "command":waits(&end), "expect":"",
                "env":[]
            }},
        ]});
        let path = home.owner.clone();
        let asked = thread::spawn(move || door::ask(&path, "calls", &line).unwrap());
        until("A has the line in hand", || home.at("reading").exists());
        let path = home.owner.clone();
        let told = thread::spawn(move || door::ask(&path, "stop_if_idle", &json!({})).unwrap());
        thread::sleep(Duration::from_millis(100));
        fs::remove_file(home.at("reading")).unwrap();
        fs::remove_file(home.at("hold-read")).unwrap();
        let asked = asked.join().unwrap();
        let run = &asked["result"]["answers"][1]["result"]["output"];
        assert_eq!(run["state"], "Running", "{asked}");
        assert_eq!(told.join().unwrap()["result"], json!({"stopping": false}));
        home.a_was_left_alone();
        fs::write(home.at(&end), "").unwrap();
        until("the run ended", || {
            call(&home.owner, "program.receipts", json!(work))[0]["state"] == "Ended"
        });
    }
    let stopped = ask(&home.owner, "stop_if_idle", json!({}));
    assert_eq!(stopped["stopping"], true, "{stopped}");
    assert!(finish(home.a.take().unwrap()).status.success());
}
