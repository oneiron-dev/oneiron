use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};
use host_node::door::{self, SILENT_AFTER};
use host_node::program::Linked;
use proofs_host::program::said;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

#[path = "update/running.rs"]
mod running;
use running::{Home, NODE, ask, finish, release, until};

const WAIT: Duration = Duration::from_secs(60);
/// Longer than the longest pause between two looks of a waiting offer at the engine.
const SEVERAL_LOOKS: Duration = Duration::from_millis(2500);
const CHANGE: &str = "B waits its turn";
const IDLE: &str = "waiting for idle";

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
    running::marker(name).pack(pack_program::declaration(), Gated, pack_program::forms)
}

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
        _ => panic!("unknown test engine {role}"),
    }
    running::serve(&words);
}

fn waits(end: &str) -> String {
    format!("n=0; while [ ! -e {end} ] && [ $n -lt 2400 ]; do sleep 0.05; n=$((n+1)); done")
}

fn call(path: &Path, verb: &str, args: Value) -> Value {
    let answer = ask(path, "call", json!({"verb":verb,"args":args}));
    assert_eq!(answer["answer"], "done", "{answer}");
    answer["output"].clone()
}

fn refused(child: Child, why: &str) -> String {
    let output = finish(child);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains(why), "{error}");
    error
}

const PINNED: &str = "update is pinned to version";

fn installed_notice() -> String {
    format!("installed update: 2\nchanges:\n- {CHANGE}\n")
}

type Reply = thread::JoinHandle<std::io::Result<Value>>;

impl Home {
    fn start() -> Self {
        let mut home = Self::new();
        // A concurrent fork must not inherit a writer to the executable (ETXTBSY).
        said(finish(home.offer("a")));
        home.start_a();
        home.serves("engine_a");
        home
    }

    fn stop_a(&mut self) {
        self.stop();
        self.reaped_a();
    }

    fn update(&self, words: &[&str]) -> Child {
        self.update_on(words, &self.listeners)
    }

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

    fn shell(&self, words: &[&str]) -> String {
        let mut cmd = self.command(Path::new(NODE));
        said(cmd.args(["host", "update"]).args(words).output().unwrap())
    }

    fn status(&self) -> String {
        self.shell(&["--status"])
    }

    fn status_json(&self) -> Value {
        serde_json::from_str(&self.shell(&["--status", "--json"])).unwrap()
    }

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

    fn waiting_offer(&self, role: &str) -> Child {
        let offer = self.offer(role);
        self.until_waiting_for_idle();
        offer
    }

    fn a_was_left_alone(&mut self) {
        assert!(self.a.as_mut().unwrap().try_wait().unwrap().is_none());
        self.serves("engine_a");
        assert_eq!(self.engines(), ["a"]);
        assert_eq!(self.installed(), release("a"));
    }

    fn still_waiting(&mut self, child: &mut Child, before: &Value, duration: Duration) {
        let start = Instant::now();
        while start.elapsed() < duration {
            self.a_was_left_alone();
            self.waits_for_idle();
            assert!(child.try_wait().unwrap().is_none(), "update gave up");
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(&self.receipt(), before);
    }

    fn swapped(&mut self, engines: &[&str]) {
        self.serves("engine_b");
        self.reaped_a();
        assert_eq!(self.engines(), engines);
        assert_eq!(self.installed(), release("b"));
        assert_eq!(self.waits_for_no_idle(), Value::Null);
    }

    fn installed(&self) -> String {
        fs::read_to_string(self.at(".oneiron/bin/oneiron")).unwrap()
    }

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

    fn ended(&self) {
        self.end_run();
        until("the run ended", || self.receipt()["state"] == "Ended");
    }

    fn beside(&self, method: &'static str, params: Value) -> Reply {
        let path = self.owner.clone();
        thread::spawn(move || door::ask(&path, method, &params))
    }

    fn hold_read(&self) -> Reply {
        fs::write(self.at("hold-read"), "").unwrap();
        let read = self.beside("call", json!({"verb":"program.receipts","args":"job"}));
        until("A has the call in hand", || self.at("reading").exists());
        read
    }

    fn release_read(&self) {
        fs::remove_file(self.at("reading")).unwrap();
        fs::remove_file(self.at("hold-read")).unwrap();
    }

    fn pinned_offer(&self) {
        let offer = self.waiting_offer("b");
        self.shell(&["--pin"]);
        refused(offer, PINNED);
    }

    fn receipt(&self) -> Value {
        let receipts = call(&self.owner, "program.receipts", json!("job"));
        assert_eq!(receipts.as_array().unwrap().len(), 1, "{receipts}");
        receipts[0].clone()
    }
}

#[test]
fn update_automatic_waits_for_the_run_and_then_serves_with_no_press() {
    let mut home = Home::start();
    let before = home.run();
    assert_eq!(before["state"], "Running");
    let mut offer = home.waiting_offer("gated");
    home.still_waiting(&mut offer, &before, SEVERAL_LOOKS);
    home.end_run();
    home.drained();
    home.between("engine_b");

    assert_eq!(said(finish(offer)), installed_notice());
    home.serves("engine_b");
    assert_eq!(home.engines(), ["a", "gated"]);
    assert_eq!(home.installed(), release("gated"));
    assert_eq!(home.status(), "update mode: automatic\n");
    assert_eq!(home.waits_for_no_idle(), Value::Null);
    let after = home.receipt();
    assert_eq!(after["receipt"], before["receipt"]);
    assert_eq!(after["state"], "Ended");
    assert_eq!(after["reads"], "done command passed");
    assert_eq!(fs::read_to_string(home.at("starts")).unwrap(), "began\n");
    home.stop();
}

#[test]
fn update_automatic_forces_nothing_on_a_run_that_does_not_end() {
    let mut home = Home::start();
    let before = home.run();
    let mut offer = home.waiting_offer("b");
    home.still_waiting(&mut offer, &before, 2 * SEVERAL_LOOKS);
    offer.kill().unwrap();
    offer.wait().unwrap();
    assert_eq!(home.waits_for_no_idle(), "2");
    home.ended();
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    home.stop();
}

#[test]
fn update_automatic_waits_for_the_call_in_hand() {
    for pin_in_shell in [false, true] {
        let mut home = Home::start();
        let before = home.run();
        home.ended();
        let read = home.hold_read();
        let mut offer = home.waiting_offer("b");
        if pin_in_shell {
            // A shell without listeners must leave the waiting offer in charge of the swap.
            home.shell(&["--pin"]);
            assert_eq!(home.waits_for_no_idle(), "2");
            assert_eq!(
                home.shell(&["--unpin"]),
                "update mode unpinned to automatic\n"
            );
        } else {
            thread::sleep(SEVERAL_LOOKS);
        }
        home.waits_for_idle();
        assert!(offer.try_wait().unwrap().is_none());
        assert!(home.a.as_mut().unwrap().try_wait().unwrap().is_none());
        assert_eq!(home.engines(), ["a"]);
        assert_eq!(home.installed(), release("a"));
        assert!(!read.is_finished());

        home.release_read();
        let answer = read.join().unwrap().unwrap();
        assert_eq!(answer["result"]["output"][0]["receipt"], before["receipt"]);
        assert_eq!(said(finish(offer)), installed_notice());
        home.swapped(&["a", "b"]);
        home.stop();
    }
}

#[test]
fn update_automatic_on_an_idle_engine_swaps_at_once() {
    let mut home = Home::start();
    assert_eq!(said(finish(home.offer("b"))), installed_notice());
    home.swapped(&["a", "b"]);
    home.stop();
}

#[test]
fn update_automatic_that_cannot_serve_brings_a_back() {
    let mut home = Home::start();
    let error = refused(home.offer("exit"), "exit status: 4");
    assert!(error.contains("previous engine was restored"), "{error}");
    home.serves("engine_a");
    home.reaped_a();
    assert_eq!(home.engines(), ["a", "exit", "a"]);
    assert_eq!(home.installed(), release("a"));
    assert_eq!(home.waits_for_no_idle(), "2");
    home.stop();
}

#[test]
fn update_automatic_does_not_start_an_engine_the_owner_stopped() {
    for pending in [false, true] {
        let mut home = Home::start();
        let offer = if pending {
            home.run();
            let offer = home.waiting_offer("b");
            home.stop_a();
            offer
        } else {
            home.stop_a();
            home.offer("b")
        };
        assert_eq!(said(finish(offer)), installed_notice());
        assert_eq!(home.installed(), release("b"));
        assert_eq!(home.engines(), ["a"]);
        assert_eq!(home.waits_for_no_idle(), Value::Null);
    }
}

#[test]
fn update_on_press_and_pinned_are_unchanged_on_a_serving_engine() {
    let mut home = Home::start();
    let waits = format!("waiting update: 2\nwaiting changes:\n- {CHANGE}\n");
    home.shell(&["--pin"]);
    refused(home.offer("b"), PINNED);
    assert_eq!(home.waits_for_no_idle(), Value::Null);
    home.shell(&["--unpin"]);

    home.shell(&["--mode", "on-press"]);
    let before = home.run();
    assert_eq!(said(finish(home.offer("b"))), waits);
    let mode = format!("update mode: on-press\n{waits}");
    assert_eq!(home.status(), mode);
    assert_eq!(home.waits_for_no_idle(), "2");
    assert_eq!(home.receipt(), before);
    home.ended();
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    assert_eq!(home.status(), mode);

    home.shell(&["--pin"]);
    refused(home.update(&["--now"]), PINNED);
    home.a_was_left_alone();
    home.shell(&["--unpin"]);
    let told = said(finish(home.update(&["--now"])));
    assert!(told.starts_with("installed waiting update: 2\n"), "{told}");
    home.swapped(&["a", "b"]);
    home.stop();
}

#[test]
fn update_automatic_that_waits_follows_a_mode_chosen_meanwhile() {
    let mut home = Home::start();
    home.run();
    let offer = home.waiting_offer("b");
    home.shell(&["--mode", "on-press"]);
    assert_eq!(
        said(finish(offer)),
        format!("waiting update: 2\nwaiting changes:\n- {CHANGE}\n")
    );
    assert_eq!(home.waits_for_no_idle(), "2");
    home.shell(&["--mode", "automatic"]);
    assert_eq!(home.waits_for_no_idle(), "2");
    home.pinned_offer();
    home.ended();
    thread::sleep(SEVERAL_LOOKS);
    home.a_was_left_alone();
    home.stop();
}

#[test]
fn update_unpin_to_automatic_waits_for_the_run_and_then_serves_with_no_press() {
    for kept_for_press in [true, false] {
        let mut home = Home::start();
        let before = home.run();
        if kept_for_press {
            home.shell(&["--mode", "on-press"]);
            said(finish(home.offer("b")));
            home.shell(&["--mode", "automatic"]);
            home.shell(&["--pin"]);
        } else {
            home.pinned_offer();
        }
        assert_eq!(home.waits_for_no_idle(), "2");
        let mut unpin = home.update(&["--unpin"]);
        home.until_waiting_for_idle();
        home.still_waiting(&mut unpin, &before, SEVERAL_LOOKS);
        home.end_run();
        let installed = format!("installed waiting update: 2\nchanges:\n- {CHANGE}\n");
        assert_eq!(
            said(finish(unpin)),
            format!("update mode unpinned to automatic\n{installed}")
        );
        home.swapped(&["a", "b"]);
        let command = fs::metadata(home.at(".oneiron/bin/oneiron")).unwrap();
        assert_eq!(command.permissions().mode() & 0o777, 0o755);
        assert_eq!(home.receipt()["state"], "Ended");
        home.stop();
    }
}

#[test]
fn update_now_goes_before_the_automatic_offer_that_waits() {
    let mut home = Home::start();
    home.run();
    let offer = home.waiting_offer("b");
    let pressed = said(finish(home.update(&["--now"])));
    assert!(pressed.starts_with("installed waiting update: 2\n"));
    let told = said(finish(offer));
    assert!(told.starts_with("installed update: 2\n"), "{told}");
    home.swapped(&["a", "b"]);
    assert_eq!(home.receipt()["state"], "Cut");
    home.stop();
}

#[test]
fn update_automatic_offers_that_wait_give_way_to_the_newest() {
    let mut home = Home::start();
    home.run();
    let older = home.waiting_offer("exit");
    let newer = home.offer("b");
    refused(older, "another update took its place");
    home.until_waiting_for_idle();
    home.end_run();
    said(finish(newer));
    home.swapped(&["a", "b"]);
    home.stop();
}

#[test]
fn update_automatic_outlasts_a_restart_of_the_engine() {
    for crash in [false, true] {
        let mut home = Home::start();
        let offer = if crash {
            home.install_program();
            let read = home.hold_read();
            let offer = home.waiting_offer("b");
            thread::sleep(Duration::from_millis(500));
            let mut a = home.a.take().unwrap();
            a.kill().unwrap();
            a.wait().unwrap();
            assert!(read.join().unwrap().is_err());
            home.release_read();
            thread::sleep(SEVERAL_LOOKS);
            home.waits_for_idle();
            assert_eq!(home.installed(), release("a"));
            offer
        } else {
            home.run();
            let offer = home.waiting_offer("b");
            home.stop_a();
            thread::sleep(SEVERAL_LOOKS);
            offer
        };
        home.start_a();
        said(finish(offer));
        home.swapped(&["a", "a", "b"]);
        home.stop();
    }
}

#[test]
fn update_automatic_with_a_partial_listener_set_leaves_a_serving() {
    let mut home = Home::start();
    let seats = home.listeners.remove(0);
    let error = refused(home.offer("b"), "update 2 still waits: ");
    assert!(error.contains("has no listener"), "{error}");
    home.a_was_left_alone();
    assert_eq!(home.waits_for_no_idle(), "2");
    drop(seats);
    home.stop();
}

#[test]
fn update_stop_if_idle_takes_no_credit_for_the_stop_of_another() {
    let mut home = Home::start();
    home.run();
    let read = home.hold_read();
    // Both words queue behind the read. In either order the run is still in flight.
    let stop = home.beside("stop", json!({}));
    thread::sleep(Duration::from_millis(100));
    let if_idle = home.beside("stop_if_idle", json!({}));
    thread::sleep(Duration::from_millis(100));
    home.release_read();
    let answers = [read, if_idle, stop].map(|asked| asked.join().unwrap().unwrap());
    assert_eq!(answers[0]["result"]["answer"], "done");
    assert_eq!(answers[1]["result"], json!({"stopping":false}));
    assert_eq!(answers[2]["result"]["stopping"], true);
    home.reaped_a();
}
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

#[test]
fn update_stop_if_idle_leaves_a_run_just_asked_for() {
    let mut home = Home::start();
    let answer = door::ask_waiting(&home.seats, "stop_if_idle", &json!({}), SILENT_AFTER).unwrap();
    let why = answer["error"]["message"].as_str().unwrap();
    assert!(why.contains("Owner's side"), "{answer}");
    home.run();
    home.ended();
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
        let asked = home.beside("calls", line);
        until("A has the line in hand", || home.at("reading").exists());
        let told = home.beside("stop_if_idle", json!({}));
        thread::sleep(Duration::from_millis(100));
        home.release_read();
        let asked = asked.join().unwrap().unwrap();
        let run = &asked["result"]["answers"][1]["result"]["output"];
        assert_eq!(run["state"], "Running", "{asked}");
        assert_eq!(
            told.join().unwrap().unwrap()["result"],
            json!({"stopping": false})
        );
        home.a_was_left_alone();
        fs::write(home.at(&end), "").unwrap();
        until("the run ended", || {
            call(&home.owner, "program.receipts", json!(work))[0]["state"] == "Ended"
        });
    }
    let stopped = ask(&home.owner, "stop_if_idle", json!({}));
    assert_eq!(stopped["stopping"], true, "{stopped}");
    home.reaped_a();
}
