//! `<program> host update --now` while an engine serves on listeners the trusted host keeps: each engine is a program of
//! its own with the real `run` entry point.

use host_node::door;
use host_node::program::Linked;
use proofs_host::program as lab;
use serde_json::{Value, json};
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

#[path = "update/running.rs"]
mod running;
use running::{Home, NODE, ask, finish, release, until};

const WAIT: Duration = Duration::from_secs(30);

fn linked() -> Linked {
    running::marker("engine_a")
}

#[test]
fn update_engine() {
    let Ok(role) = std::env::var("ENGINE") else {
        return;
    };
    if role != "a" {
        fs::write("starting", std::process::id().to_string()).unwrap();
        until("the waiting call is written", || Path::new("go").exists());
        std::process::exit(4);
    }
    let args = std::env::var("RUN_WORDS").unwrap();
    let words: Vec<_> = args.lines().collect();
    running::serve(&words);
}

fn failed(child: Child, expected: &[&str]) -> String {
    let out = finish(child);
    assert!(!out.status.success(), "{out:?}");
    let error = String::from_utf8(out.stderr).unwrap();
    for why in expected {
        assert!(error.contains(why), "{error}");
    }
    error
}

fn line_from(stream: &UnixStream) -> String {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

fn told(path: &Path, line: &str) -> String {
    let mut stream = UnixStream::connect(path).unwrap();
    stream.write_all(line.as_bytes()).unwrap();
    line_from(&stream)
}

impl Home {
    fn start(role: &str) -> Self {
        let mut home = Self::new();
        let bin = home.at(".oneiron/bin");
        let waiting = home.at(".oneiron/update-waiting");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&waiting).unwrap();
        // Only the child opens A for writing, so no other test's fork can inherit a writer.
        let install = "cat > oneiron.new && chmod 755 oneiron.new && mv oneiron.new oneiron";
        lab::said(lab::fed(
            Command::new("sh").current_dir(&bin).args(["-c", install]),
            release("a").as_bytes(),
        ));
        fs::write(waiting.join("oneiron"), release(role)).unwrap();
        fs::write(waiting.join("version.json"), r#"{"version":"2"}"#).unwrap();
        home.start_a();
        // On a busy machine it may open its vault for longer than a caller waits in silence.
        door::ask_waiting(&home.owner, "linked", &json!({}), WAIT).unwrap();
        home.serves("engine_a");
        home
    }

    fn press(&self, from: usize) -> Child {
        self.update_on(&["--now"], &self.listeners[from..])
    }

    fn press_misled(&mut self, astray: impl FnOnce(&mut Self, &str) -> &'static str) -> Child {
        let aside = self.at("keys/door-aside");
        fs::rename(&self.owner, &aside).unwrap();
        let before = UnixListener::bind(&self.owner).unwrap();
        before.set_nonblocking(true).unwrap();
        fs::set_permissions(&self.owner, Permissions::from_mode(0o600)).unwrap();
        let press = self.press(0);
        loop {
            let (mut from_press, _) =
                lab::wait_within(WAIT, "the next line", || match before.accept() {
                    Ok(pair) => Some(pair),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
                    Err(e) => panic!("cannot accept update connection: {e}"),
                });
            from_press.set_nonblocking(false).unwrap();
            let line = line_from(&from_press);
            if line.contains(r#""method":"stop""#) {
                fs::rename(&aside, &self.owner).unwrap();
                let heard = astray(self, &line);
                from_press.write_all(heard.as_bytes()).unwrap();
                return press;
            }
            let answer = told(&aside, &line);
            from_press.write_all(answer.as_bytes()).unwrap();
        }
    }
}

#[test]
fn update_exit_before_serving_restores_a() {
    let mut home = Home::start("exit");
    failed(home.press(1), &["has no listener"]);
    assert!(home.a.as_mut().unwrap().try_wait().unwrap().is_none());
    home.serves("engine_a");

    let installed = home.at(".oneiron/bin/oneiron");
    let inode = fs::metadata(&installed).unwrap().ino();
    let press = home.press(0);
    home.drained();
    home.between("engine_a");
    failed(press, &["exit status: 4", "previous engine was restored"]);
    assert_eq!(fs::metadata(installed).unwrap().ino(), inode);
    assert!(home.at(".oneiron/update-waiting/oneiron").exists());
    home.serves("engine_a");
    home.stop();
}

fn restarted(home: &Home, press: Child, why: &str) {
    home.between("engine_a");
    failed(press, &[why, "previous engine was restored"]);
    assert!(home.at(".oneiron/update-waiting/oneiron").exists());
    home.serves("engine_a");
    home.stop();
}

#[test]
fn update_a_lost_answer_to_the_stop_restarts_a() {
    let refusal = r#"{"id":1,"error":{"code":1,"message":"refused (store.stopped)"}}"#;
    for (heard, why) in [
        ("", "the door's answer is no JSON"),
        (refusal, "the durable stop failed"),
    ] {
        let mut home = Home::start("exit");
        let press = home.press_misled(|home, stop| {
            let answer = told(&home.owner, stop);
            assert!(answer.contains(r#""stopping":true"#), "{answer}");
            heard
        });
        home.reaped_a();
        restarted(&home, press, why);
    }
}

/// A dies before it takes the stop, whose line stays in the kept listener's queue. The engine started again takes it
#[test]
fn update_a_stop_left_in_the_queue_does_not_stop_the_restarted_a() {
    let mut home = Home::start("exit");
    let press = home.press_misled(|home, stop| {
        let mut a = home.a.take().unwrap();
        a.kill().unwrap();
        a.wait().unwrap();
        let mut queued = UnixStream::connect(&home.owner).unwrap();
        queued.write_all(stop.as_bytes()).unwrap();
        ""
    });
    restarted(&home, press, "the door's answer is no JSON");
}

#[test]
fn update_a_stop_a_never_heard_starts_no_second_engine() {
    let mut home = Home::start("exit");
    let error = failed(
        home.press_misled(|_, _| ""),
        &["could not serve", "still holds"],
    );
    assert!(!error.contains("previous engine was restored"), "{error}");
    let serving = ask(&home.owner, "started_as", json!({}));
    assert_eq!(serving["pid"], home.a.as_ref().unwrap().id());
    home.stop();
}

#[test]
fn update_a_call_proved_to_a_is_answered_by_the_restored_a() {
    let mut home = Home::start("exit");
    let key = door::OwnKey::of_kit(&home.at("kit")).unwrap();
    let mut proofs = door::fresh_proofs_as(&home.seats, &key, 1).unwrap();
    let (name, proof) = proofs.remove(0);
    let press = home.press(0);
    home.drained();
    let read = json!({"verb":"people.read", "args":null, "call":name, "as":proof});
    thread::scope(|scope| {
        let waiting = scope.spawn(|| ask(&home.seats, "call", read));
        home.between("engine_a");
        let read = waiting.join().unwrap();
        assert_eq!(read["answer"], "done", "{read}");
    });
    assert!(!finish(press).status.success());
    home.stop();
}

#[test]
fn update_swap_expired_challenge_never_holds_started_door_stop_open() {
    const STOP_WAIT: &str = "machine.door_stop_wait_ms";
    lab::program_is(NODE);
    let mut home = lab::Home::supplied();
    let lead = home.seat("lead");
    home.member(&lead);
    let key = lead.key();
    // Three challenges as the next engine finds them: made this many minutes ago, each with its caller's proof over that
    // moment. A challenge waits ten minutes, so the first is still good: it shows that the engine read what was left to
    // it, and that the other two are refused for their age alone.
    let mut left = Vec::new();
    let [in_time, told_late, never_told] = [5, 11, 11].map(|minutes| {
        let call = door::fresh_name();
        let mut asked = ask(&home.seats, "challenge", json!({"call": call}));
        let at = asked["challenge"]["at"].as_u64().unwrap() - minutes * 60 * 1000;
        asked["challenge"]["at"] = json!(at);
        left.push(json!([asked["call"], at, at]));
        let proof = key.prove(&asked["challenge"]).unwrap();
        json!({
            "verb": "setting.read", "args": STOP_WAIT, "place": home.place,
            "call": call, "as": proof,
        })
    });
    home.stop();
    let waiting = home.machine.keys().join("challenges-waiting");
    fs::write(waiting, json!(left).to_string()).unwrap();
    let seats = home.seats.clone();
    let told = |call: &Value| door::ask_waiting(&seats, "call", call, WAIT).unwrap();

    home.open_supplied();
    let started_as = home.ask("started_as", json!({}));
    assert!(started_as["result"]["pid"].is_u64(), "{started_as}");
    home.set_machine(STOP_WAIT, json!({"Int": 10_000}));
    let read = lab::output(told(&in_time));
    assert_eq!(read["value"], json!({"Int": 10_000}));
    assert_eq!(lab::word(&told(&told_late)), "people.bad_proof");
    let began = Instant::now();
    let stopped = door::ask_waiting(&home.door, "stop", &json!({}), WAIT).unwrap();
    let held = began.elapsed();
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    assert!(held < Duration::from_millis(2_000), "held for {held:?}");
    home.ended();

    home.open_supplied();
    assert_eq!(lab::word(&told(&never_told)), "people.bad_proof");
}
