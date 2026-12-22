//! The trusted host keeps both listeners. Each engine below is a separate program with
//! the real `run` entry point and a distinguishable linked pack. Every wait is bounded.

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
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const WAIT: Duration = Duration::from_secs(30);

fn until(note: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "timed out: {note}");
        thread::sleep(Duration::from_millis(10));
    }
}

// Latch a real read inside the engine, not just a client before its write.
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

/// Invoked by the two installed launchers, using exactly the command's arguments.
#[test]
fn update_engine() {
    let Ok(role) = std::env::var("ENGINE") else {
        return;
    };
    let args = std::env::var("RUN_WORDS").unwrap();
    let words: Vec<_> = args.lines().collect();
    assert_eq!(words[0], "run");
    let mut log = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open("engines")
        .unwrap();
    writeln!(log, "{role} {}", std::process::id()).unwrap();
    if role != "a" {
        fs::write("starting", std::process::id().to_string()).unwrap();
        until("the waiting call is written", || Path::new("go").exists());
        match role.as_str() {
            "exit" => std::process::exit(4),
            "hang" => thread::sleep(WAIT),
            "b" => (),
            _ => unreachable!(),
        }
    }
    assert_eq!(
        program::main_on("engine", linked, |_| {}, &words),
        ExitCode::SUCCESS
    );
    fs::write(format!("closed-{}", std::process::id()), "").unwrap();
}

fn release(role: &str) -> String {
    format!(
        r#"#!/bin/sh
export ENGINE={role}
export RUN_WORDS="$(printf '%s\n' "$@")"
exec "$TEST_ENGINE" --exact update_engine --nocapture
"#
    )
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

struct Home {
    root: tempfile::TempDir,
    owner: PathBuf,
    seats: PathBuf,
    listeners: Vec<UnixListener>,
    a: Option<Child>,
}

impl Home {
    fn start(role: &str) -> Self {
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
        let bin = path.join(".oneiron/bin");
        let waiting = path.join(".oneiron/update-waiting");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&waiting).unwrap();
        fs::write(bin.join("oneiron"), release("a")).unwrap();
        fs::set_permissions(bin.join("oneiron"), Permissions::from_mode(0o755)).unwrap();
        fs::write(waiting.join("oneiron"), release(role)).unwrap();
        fs::write(waiting.join("version.json"), r#"{"version":"2"}"#).unwrap();
        let mut home = Self {
            root,
            owner,
            seats,
            listeners,
            a: None,
        };
        let mut engine = home.command(&bin.join("oneiron"));
        engine
            .current_dir(home.root.path())
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .arg("--seats")
            .arg(&home.seats)
            .args(["--code-fence", "none"])
            .stdout(Stdio::null());
        let a = inherited::spawn(engine, &home.listeners).unwrap();
        home.a = Some(a);
        home.answered_by("engine_a");
        home
    }

    fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("TEST_ENGINE", std::env::current_exe().unwrap())
            .env("HOME", self.root.path())
            .env(door::DOOR_VAR, &self.owner);
        cmd
    }

    fn press(&self) -> Child {
        let mut cmd = self.command(Path::new(NODE));
        cmd.args(["host", "update", "--now"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        inherited::spawn(cmd, &self.listeners).unwrap()
    }

    fn answered_by(&self, name: &str) {
        for path in [&self.owner, &self.seats] {
            let linked = ask(path, "linked", json!({}));
            assert_eq!(linked["packs"][0]["name"], name);
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn drained(&mut self) {
        let ended = finish(self.a.take().unwrap());
        assert!(ended.status.success(), "{ended:?}");
        until("B has started but is not serving yet", || {
            self.at("starting").exists()
        });
    }

    // At this point A has exited and B is held before opening the vault. No retry:
    // the very same connection must carry the answer within the door's silence bound.
    fn between(&self, expected: &str) {
        let start = Instant::now();
        let mut stream = UnixStream::connect(&self.owner).unwrap();
        stream.set_read_timeout(Some(SILENT_AFTER)).unwrap();
        stream.set_write_timeout(Some(SILENT_AFTER)).unwrap();
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0", "id":1, "method":"linked", "params":{}})
        )
        .unwrap();
        fs::write(self.at("go"), "").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        assert!(start.elapsed() < SILENT_AFTER);
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["result"]["packs"][0]["name"], expected);
    }

    fn stop(&self) {
        let pid = ask(&self.owner, "started_as", json!({}))["pid"]
            .as_u64()
            .unwrap();
        assert_eq!(ask(&self.owner, "stop", json!({}))["stopping"], true);
        until("last engine closed", || {
            self.at(&format!("closed-{pid}")).exists()
        });
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(child) = &mut self.a {
            let _ = child.kill();
            let _ = child.wait();
        }
        // On a test failure, don't leave a successor serving in its temporary home.
        let _ = door::ask_waiting(&self.owner, "stop", &json!({}), Duration::from_millis(200));
    }
}

#[test]
fn update_serving_keeps_the_call_in_hand_the_queue_and_the_run() {
    let mut home = Home::start("b");
    let install = home
        .command(Path::new(NODE))
        .args(["install", "program"])
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    let run = call(
        &home.owner,
        "program.run",
        json!({
            "work":"swap", "worktree":home.root.path(), "command":"echo began >> starts; exec sleep 30",
            "expect":"finished", "env":[]
        }),
    );
    assert_eq!(run["state"], "Running");
    until("program in flight", || home.at("starts").exists());
    let path = home.owner.clone();
    fs::write(home.at("hold-read"), "").unwrap();
    let in_hand = thread::spawn(move || call(&path, "program.receipts", json!("swap")));
    until("A has the call in hand", || home.at("reading").exists());
    let press = home.press();
    until("B in place", || {
        fs::read_to_string(home.at(".oneiron/bin/oneiron")).unwrap() == release("b")
    });
    assert_eq!(
        fs::read_to_string(home.at("reading")).unwrap(),
        home.a.as_ref().unwrap().id().to_string()
    );
    fs::remove_file(home.at("hold-read")).unwrap();
    let before = in_hand.join().unwrap();
    assert_eq!(before[0]["state"], "Running", "{before}");
    home.drained();
    home.between("engine_b");
    let pressed = finish(press);
    assert!(pressed.status.success(), "{pressed:?}");
    home.answered_by("engine_b");
    // A non-repeatable program interrupted across an open is kept as Cut: one terminal
    // receipt for the original act, never a second dispatch or an invented success.
    let after = call(&home.owner, "program.receipts", json!("swap"));
    assert_eq!(after.as_array().unwrap().len(), 1);
    assert!(before[0]["receipt"].is_string());
    assert_eq!(after[0]["receipt"], before[0]["receipt"]);
    assert_eq!(after[0]["state"], "Cut", "{after}");
    assert_eq!(call(&home.owner, "program.receipts", json!("swap")), after);
    assert_eq!(fs::read_to_string(home.at("starts")).unwrap(), "began\n");
    home.stop();
}

fn rollback(role: &str, why: &str) {
    let mut home = Home::start(role);
    let installed = home.at(".oneiron/bin/oneiron");
    let inode = fs::metadata(&installed).unwrap().ino();
    let press = home.press();
    home.drained();
    home.between("engine_a");
    let pressed = finish(press);
    assert!(!pressed.status.success(), "{pressed:?}");
    let error = String::from_utf8(pressed.stderr).unwrap();
    assert!(
        error.contains(why) && error.contains("previous engine was restored"),
        "{error}"
    );
    assert_eq!(fs::metadata(installed).unwrap().ino(), inode);
    assert!(home.at(".oneiron/update-waiting/oneiron").exists());
    let b: i32 = fs::read_to_string(home.at("starting"))
        .unwrap()
        .parse()
        .unwrap();
    // SAFETY: signal zero checks for the process, sending no signal.
    assert_eq!(unsafe { libc::kill(b, 0) }, -1, "B still exists");
    home.answered_by("engine_a");
    home.stop();
}

#[test]
fn update_exit_before_serving_restores_a() {
    rollback("exit", "exit status: 4");
}

#[test]
fn update_hung_before_serving_is_killed_before_a_returns() {
    rollback("hang", "killed");
}

#[test]
fn update_keeps_a_proved_call_together_across_two_connections() {
    let mut home = Home::start("b");
    let key = door::OwnKey::of_kit(&home.at("kit")).unwrap();
    let name = door::fresh_name();
    let proof = door::proofs_as(&home.seats, &key, std::slice::from_ref(&name)).unwrap();
    let press = home.press();
    until("B in place", || {
        fs::read_to_string(home.at(".oneiron/bin/oneiron")).unwrap() == release("b")
    });
    // Give the stop time to reach A before the second connection.
    thread::sleep(Duration::from_millis(150));
    let read = ask(
        &home.seats,
        "call",
        json!({
            "verb":"people.read", "args":null, "call":name, "as":proof[0]
        }),
    );
    assert_eq!(read["answer"], "done", "{read}");
    home.drained();
    home.between("engine_b");
    let pressed = finish(press);
    assert!(pressed.status.success(), "{pressed:?}");
    home.stop();
}

#[test]
fn update_a_partial_listener_set_leaves_a_serving() {
    let mut home = Home::start("b");
    let _seats = home.listeners.remove(0);
    let press = finish(home.press());
    assert!(!press.status.success(), "{press:?}");
    let error = String::from_utf8(press.stderr).unwrap();
    assert!(error.contains("has no listener"), "{error}");
    assert!(home.a.as_mut().unwrap().try_wait().unwrap().is_none());
    home.answered_by("engine_a");
    home.stop();
    assert!(finish(home.a.take().unwrap()).status.success());
}

#[test]
fn update_two_presses_start_one_successor() {
    let mut home = Home::start("b");
    let presses = [home.press(), home.press()];
    home.drained();
    home.between("engine_b");
    let mut installed = 0;
    for press in presses {
        let out = finish(press);
        assert!(out.status.success(), "{out:?}");
        let said = String::from_utf8(out.stdout).unwrap();
        if said.contains("installed waiting update") {
            installed += 1;
        } else {
            assert!(said.contains("no waiting update"), "{said}");
        }
    }
    assert_eq!(installed, 1);
    home.answered_by("engine_b");
    let log = fs::read_to_string(home.at("engines")).unwrap();
    let roles: Vec<_> = log.lines().map(|l| l.split_once(' ').unwrap().0).collect();
    assert_eq!(roles, ["a", "b"]);
    home.stop();
}
