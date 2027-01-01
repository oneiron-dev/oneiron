//! The clock of leads, `oneiron host clock`, on a [`Home`]: the Owner's Settings that arm it, the profile it is
//! started with, the program run beside a test, and a receiver outside it that keeps what it accepted.

use super::Team;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::{id, private};
use crate::program::{Home, PATIENCE, Seat, now_ms, text, wait_within};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::program::{program, read, script};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use core_pack_api::base::fingerprint::Id;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use host_node::clock::handoff::{Acceptance, Outcome, Reply, Request, Status};
use serde_json::{Value, json};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::collections::BTreeMap;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io::{BufRead, BufReader, Write};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::sync::{Arc, Mutex};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::thread::JoinHandle;
use std::time::Duration;

impl Home {
    /// How often the clock may wake a lead of the home's world: the least gap in seconds, and the most in an hour.
    pub fn wake_limits(&self, gap_s: u64, per_hour: u64) {
        self.wake_limits_with_deadline(gap_s, per_hour, 120);
    }

    /// The same, with a per-turn deadline in seconds (`deadline_s`).
    pub fn wake_limits_with_deadline(&self, gap_s: u64, per_hour: u64, deadline_s: u64) {
        self.wake_limits_at(&self.place, gap_s, per_hour, deadline_s);
    }

    pub(crate) fn wake_limits_at(&self, place: &Value, gap_s: u64, per_hour: u64, deadline_s: u64) {
        let limits = json!({
            "gap_s": {"Int": gap_s},
            "per_hour": {"Int": per_hour},
            "deadline_s": {"Int": deadline_s},
        });
        self.set(
            "talk.wake.clock",
            json!({"Map": {(text(&place["world"])): {"Map": limits}}}),
        );
    }

    /// The Owner signs where a lead's open items go: asks by relay, jobs by ticket, and each kind of `to` to a
    /// person. The act that is the rule's revision.
    pub fn carries(&self, room: &Value, lead: &Seat, to: &[(&str, &Value)]) -> Value {
        let kind = |via: &str, kind: &str| json!({"via": {"Text": via}, "accepts": {"List": [{"Text": kind}]}});
        let mut handlers =
            json!({"ask": {"Map": kind("relay", "ask")}, "job": {"Map": kind("ticket", "job")}});
        for (name, person) in to {
            let mut entry = kind("person", name);
            entry["to"] = json!({"Text": person});
            handlers[*name] = json!({"Map": entry});
        }
        let entry = json!({"room": {"Text": room}, "lead": {"Text": lead.id}, "handlers": {"Map": handlers}});
        self.set_at(
            "talk.carry",
            "Vault",
            json!({"Map": {(format!("{}:*:*:*", text(&self.place["world"]))): {"Map": entry}}}),
        )
    }

    /// What the clock knows of a lead: `talk.wake.read`.
    pub fn wake(&self, team: &Team) -> Value {
        self.owner(
            "talk.wake.read",
            json!({"room": team.room, "lead": team.lead.id, "page": 64}),
        )
    }

    /// The record of each of the team's two seats beside its key, as what made the seat leaves it.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn records(&self, team: &Team) {
        for seat in [&team.lead, &team.carrier] {
            let folder = seat.folder.to_str().expect("a plain path");
            let company = folder
                .rsplit('-')
                .next()
                .expect("the folder is <role>-<company>");
            let (person, room) = (text(&seat.id), text(&team.room));
            let (place, key) = (&self.place, json!(seat.key().public()));
            let made = format!(
                "company={company}\nperson={person}\nroom={room}\nplace={place}\nkey={key}\n"
            );
            let path = seat.folder.with_added_extension("made");
            std::fs::write(&path, made).expect("the seat's record");
            private(&path);
        }
    }

    /// The profile of the clock for this team, its harness a script of the shell that is run in the folder `new`.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn profile(&self, team: &Team, harness: &str, receivers: &[&Peer]) -> PathBuf {
        self.records(team);
        let new = self.file("new");
        std::fs::create_dir_all(&new).expect("the lead's folder");
        private(&new);
        private(&self.file("home"));
        let harness = script(
            self.machine.folder(),
            "harness",
            &format!("#!/bin/sh\nset -eu\n{harness}"),
        );
        let servers = self.kit_servers(&team.lead, &team.room, &self.place, "unknown");
        std::fs::write(new.join(".mcp.json"), servers).expect("the lead's servers");
        let receiver = |peer: &&Peer| json!({"person": peer.seat, "socket": peer.socket});
        let receivers: Vec<Value> = receivers.iter().map(receiver).collect();
        let profile = json!({"vault": self.status["vault"], "place": self.place, "room": team.room, "lead": team.lead.id, "carrier": team.carrier.id, "seats": self.seats,
            "carrier_key": team.carrier.folder, "lead_key": team.lead.folder, "new": new, "program": program(), "harness": harness, "resume": "fixed-session", "receivers": receivers});
        let file = self.file("profile");
        std::fs::write(&file, profile.to_string()).expect("the profile");
        private(&file);
        host_node::clock::read_profile(&file).expect("a profile the clock takes");
        file
    }

    /// The clock's own record of what it did, one kind of event.
    pub fn clock_events(&self, kind: &str) -> Vec<Value> {
        self.clock_events_in(&self.file("home"), kind)
    }

    /// The same, reading from a clock whose `HOME` folder is `home_dir`.
    pub fn clock_events_in(&self, home_dir: &Path, kind: &str) -> Vec<Value> {
        let (vault, world) = (text(&self.status["vault"]), text(&self.place["world"]));
        clock_events_at(home_dir, vault, world, kind)
    }

    /// The ends of attempts that took a wake, in journal order. An attempt whose read outlived its
    /// second before `talk.wake.take` closes as `no-take` (`hosts/node/src/clock/mod.rs`,
    /// `take_with`) and the clock asks again on the next tick; every `no-take` session in the
    /// journal is checked to have only `intent` and `end` (it took and ran nothing).
    pub fn clock_taken_ends(&self) -> Vec<Value> {
        let events = clock_journal_at(
            &self.file("home"),
            text(&self.status["vault"]),
            text(&self.place["world"]),
        );
        taken_ends(&events)
    }
}

pub(crate) fn clock_journal_at(home_dir: &Path, vault: &str, world: &str) -> Vec<Value> {
    let record = home_dir.join(format!(".oneiron/clock/{vault}/{world}/events.jsonl"));
    crate::native::json_lines(&record)
}

pub(crate) fn clock_events_at(home_dir: &Path, vault: &str, world: &str, kind: &str) -> Vec<Value> {
    clock_journal_at(home_dir, vault, world)
        .into_iter()
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn taken_ends(events: &[Value]) -> Vec<Value> {
    let mut ends = Vec::new();
    for event in events {
        if event["kind"] != "end" {
            continue;
        }
        if event["outcome"] == "no-take" {
            let session = &event["session"];
            let kinds: Vec<&str> = events
                .iter()
                .filter(|row| &row["session"] == session)
                .filter_map(|row| row["kind"].as_str())
                .collect();
            assert_eq!(
                kinds,
                ["intent", "end"],
                "a no-take attempt took or ran something: {event}"
            );
            assert!(
                event["code"].is_null()
                    && event["signal"].is_null()
                    && event["elapsed_ms"].is_null()
                    && event["turn"].is_null(),
                "a no-take end carries run fields: {event}"
            );
            continue;
        }
        ends.push(event.clone());
    }
    ends
}

/// A program's home where the clock carries for one team, and a receiver for each kind of request.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct Carrying {
    pub peers: Vec<Peer>,
    pub team: Team,
    pub home: Home,
    profile: PathBuf,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Carrying {
    pub fn to(kinds: &[&str], harness: &str) -> Carrying {
        let home = Home::with(&["notes", "talk", "tasks", "gpu"]);
        home.never_ask();
        let team = home.team("orchard", json!({}));
        let peers: Vec<Peer> = kinds
            .iter()
            .map(|kind| Peer::listen(&home, &team.room, kind))
            .collect();
        let routes: Vec<_> = kinds
            .iter()
            .zip(&peers)
            .map(|(kind, peer)| (*kind, &peer.seat))
            .collect();
        home.carries(&team.room, &team.lead, &routes);
        home.wake_limits(1, 8);
        let profile = home.profile(&team, harness, &peers.iter().collect::<Vec<_>>());
        Carrying {
            peers,
            team,
            home,
            profile,
        }
    }

    pub fn start(&self) -> Clock {
        Clock::start(&self.home, &self.profile)
    }

    /// The items of the room that are open, as the Owner reads them.
    pub fn open(&self) -> Value {
        self.home
            .owner("talk.read.place_asks", json!({"room": self.team.room}))
    }

    pub fn is_open(&self, item: &Value) -> bool {
        self.open()["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|entry| &entry["id"] == item))
    }

    /// Some once every receiver has accepted an item.
    pub fn all_accepted(&self) -> Option<()> {
        self.peers
            .iter()
            .all(|peer| !peer.accepted().is_empty())
            .then_some(())
    }

    /// A turn of the lead's to the Owner: an ask of his.
    pub fn ask_owner(&self) -> Value {
        let to = json!([{"Person": self.home.first_person()}]);
        self.home.by(
            &self.team.lead,
            "talk.turn.post",
            self.home.post(&self.team.room, "Which plan?", to),
        )["turn"]
            .take()
    }
}

/// The clock, running, and the file of the home that what it says goes to.
pub struct Clock(Option<Child>, PathBuf);

impl Clock {
    pub fn start(home: &Home, profile: &Path) -> Clock {
        let mut clock = home.program();
        clock.args(["host", "clock"]).arg(profile);
        let said = home.file("clock.log");
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(&said)
            .expect("a file for what it says");
        clock.stdout(Stdio::null()).stderr(log);
        Clock(Some(clock.spawn().expect("the clock starts")), said)
    }

    /// What the clocks of this home said so far.
    pub fn said(&self) -> String {
        std::fs::read_to_string(&self.1).expect("what the clock says")
    }

    /// Waits until `there` gives a value, the clock alive all the while.
    pub fn until<T>(&mut self, what: &str, there: impl FnMut() -> Option<T>) -> T {
        self.until_within(PATIENCE, what, there)
    }

    /// The same for what a turn of the clock's brings, `longest` the deadline that the clock itself holds the turn to: a
    /// turn is as slow as the place it runs in, and one that hangs is ended by the clock.
    pub fn until_within<T>(
        &mut self,
        longest: Duration,
        what: &str,
        mut there: impl FnMut() -> Option<T>,
    ) -> T {
        let child = self.0.as_mut().expect("the clock runs");
        wait_within(longest, what, || {
            if let Some(status) = child.try_wait().expect("the clock's state") {
                panic!("the clock ended early: {status}");
            }
            there()
        })
    }

    /// Longer than the clock is ever idle: what it had to do is done.
    pub fn idles(&mut self) {
        let since = now_ms();
        self.until("an idle clock", || (now_ms() > since + 5_000).then_some(()));
    }

    /// Ends the clock as a service manager does; it must end well.
    pub fn stop(self) {
        assert!(self.terminated().success());
    }

    /// Ends the clock as a service manager does, and waits until it has: how it ended.
    pub fn terminated(mut self) -> std::process::ExitStatus {
        let mut child = self.0.take().expect("the clock runs");
        let mut kill = std::process::Command::new("kill");
        let told = kill.args(["-TERM", &child.id().to_string()]).status();
        assert!(told.expect("kill").success());
        child.wait().expect("the clock ends")
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // A test that fails shows why the clock did not do what it waited for.
        if std::thread::panicking() {
            let said = std::fs::read_to_string(&self.1);
            eprintln!("the clock said: {}", said.unwrap_or_default());
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type Kept = Arc<Mutex<BTreeMap<Id, Reply>>>;
#[cfg(any(target_os = "linux", target_os = "macos"))]
type Heard = Arc<Mutex<Vec<Request>>>;

/// A receiver outside the clock: a person of the vault at a socket of their own, who accepts each item once and
/// answers a look-up from what they kept.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct Peer {
    pub seat: Value,
    pub socket: PathBuf,
    kept: Kept,
    heard: Heard,
    worker: Option<JoinHandle<()>>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Peer {
    /// A person in the team's room who may post there, listening for items of this kind.
    pub fn listen(home: &Home, room: &Value, kind: &str) -> Peer {
        let seat = home.seat(kind);
        home.enters(room, &seat);
        home.give(seat.holder(), &["talk.turn.post"]);
        Peer::at(seat.id, home.file(&format!("{kind}.sock")))
    }

    /// This person, listening at this socket.
    fn at(seat: Value, socket: PathBuf) -> Peer {
        let listener = UnixListener::bind(&socket).expect("the receiver's socket");
        private(&socket);
        let (kept, heard) = (Kept::default(), Heard::default());
        let (keeps, hears) = (kept.clone(), heard.clone());
        let worker = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a caller");
                let mut line = String::new();
                if BufReader::new(&stream)
                    .read_line(&mut line)
                    .expect("a line")
                    == 0
                {
                    break;
                }
                let request: Request =
                    serde_json::from_str(&line).expect("a request of the clock's");
                let mut kept = keeps.lock().expect("what was kept");
                // Heard before it is judged: an item handed over twice is in the list twice.
                hears.lock().expect("what was heard").push(request.clone());
                let reply = match &request {
                    Request::Lookup(key) => kept.get(&key.item).cloned().unwrap_or(Reply::Missing),
                    Request::Accept { binding, .. } => {
                        let (item, binding) = (binding.key.item, binding.clone());
                        let receipt = id(&item.to_hex());
                        let accepted = Reply::Accepted(Acceptance { binding, receipt });
                        let before = kept.insert(item, accepted.clone());
                        assert!(before.is_none(), "an item is handed over once");
                        accepted
                    }
                };
                writeln!(stream, "{}", json!(reply)).expect("the clock reads");
            }
        });
        Peer {
            seat,
            socket,
            kept,
            heard,
            worker: Some(worker),
        }
    }

    /// Every request so far.
    pub fn heard(&self) -> Vec<Request> {
        self.heard.lock().expect("what was heard").clone()
    }

    /// The items handed over so far, each with its words.
    pub fn accepted(&self) -> Vec<(Acceptance, String)> {
        let kept = self.kept.lock().expect("what was kept");
        let accepted = |request| {
            let Request::Accept { binding, text } = request else {
                return None;
            };
            match &kept[&binding.key.item] {
                Reply::Accepted(accepted) => Some((accepted.clone(), text)),
                Reply::Finished(outcome) => Some((outcome.accepted.clone(), text)),
                other => panic!("{other:?}"),
            }
        };
        self.heard().into_iter().filter_map(accepted).collect()
    }

    /// The item's outcome, with these words, stands from now on.
    pub fn finishes(&self, item: &Value, status: Status, words: &str) -> Outcome {
        let item: Id = read(item);
        let (answer, text) = (id(words), words.to_owned());
        let mut kept = self.kept.lock().expect("what was kept");
        let accepted = match &kept[&item] {
            Reply::Accepted(accepted) => accepted.clone(),
            Reply::Finished(outcome) => outcome.accepted.clone(),
            other => panic!("{other:?}"),
        };
        let outcome = Outcome {
            accepted,
            answer,
            status,
            text,
        };
        kept.insert(item, Reply::Finished(outcome.clone()));
        outcome
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for Peer {
    /// What failed in the receiver's thread fails its test here, unless the test is failing already.
    fn drop(&mut self) {
        let _ = UnixStream::connect(&self.socket);
        if let Some(worker) = self.worker.take()
            && let Err(why) = worker.join()
            && !std::thread::panicking()
        {
            std::panic::resume_unwind(why);
        }
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;
    use core_pack_api::rows::scope::Place;
    use host_node::clock::handoff::{Binding, ItemKey};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn an_item_handed_over_twice_is_heard_twice_and_fails_the_test_where_the_receiver_ends() {
        let folder = tempfile::tempdir().expect("a folder");
        let peer = Peer::at(Value::Null, folder.path().join("ask.sock"));
        let key = ItemKey {
            vault: id("vault"),
            place: Place::whole_world(id("world")),
            room: id("room"),
            kind: "ask".into(),
            item: id("item"),
        };
        let binding = Binding {
            key,
            asker: id("asker"),
            source: [0; 32],
            messages: Vec::new(),
            lead: id("lead"),
            carrier: id("carrier"),
            handler: id("handler"),
            rule: id("rule"),
        };
        let text = "Which plan?".to_string();
        let request = Request::Accept { binding, text };
        for _ in 0..2 {
            let mut clock = UnixStream::connect(&peer.socket).expect("the receiver listens");
            writeln!(clock, "{}", json!(request)).expect("the receiver reads");
            // Until the receiver is through with it: it answers, or fails, and closes the path.
            std::io::read_to_string(&clock).expect("the path closes");
        }
        assert_eq!(peer.heard(), [request.clone(), request]);
        let ended = catch_unwind(AssertUnwindSafe(|| drop(peer)));
        let why = ended.expect_err("the receiver's end fails the test");
        let why = why.downcast_ref::<&str>();
        assert_eq!(why, Some(&"an item is handed over once"));
    }

    #[test]
    fn taken_ends_skips_no_take_and_rejects_a_no_take_that_won() {
        let events = vec![
            json!({"kind": "intent", "session": "s0"}),
            json!({"kind": "end", "session": "s0", "outcome": "no-take", "code": null, "signal": null, "elapsed_ms": null, "turn": null}),
            json!({"kind": "intent", "session": "s1"}),
            json!({"kind": "won", "session": "s1"}),
            json!({"kind": "start", "session": "s1"}),
            json!({"kind": "end", "session": "s1", "outcome": "stopped", "code": null, "signal": 15, "elapsed_ms": 50, "turn": null}),
        ];
        let taken = taken_ends(&events);
        assert_eq!(taken.len(), 1);
        assert_eq!(
            (&taken[0]["session"], &taken[0]["outcome"]),
            (&json!("s1"), &json!("stopped"))
        );

        let bad = vec![
            json!({"kind": "intent", "session": "s0"}),
            json!({"kind": "won", "session": "s0"}),
            json!({"kind": "end", "session": "s0", "outcome": "no-take", "code": null, "signal": null, "elapsed_ms": null, "turn": null}),
        ];
        assert!(catch_unwind(AssertUnwindSafe(|| taken_ends(&bad))).is_err());
    }

    #[test]
    fn clock_events_at_filters_by_kind_while_clock_journal_at_reads_all() {
        let dir = tempfile::tempdir().expect("a temp home");
        let journal = dir.path().join(".oneiron/clock/v1/w1/events.jsonl");
        std::fs::create_dir_all(journal.parent().expect("parent")).expect("clock dir");
        let contents = [
            json!({"kind": "intent", "session": "s1"}),
            json!({"kind": "start", "session": "s1"}),
            json!({"kind": "end", "session": "s1", "outcome": "done"}),
        ]
        .into_iter()
        .map(|event| event.to_string())
        .collect::<Vec<_>>()
        .join("\n");
        std::fs::write(&journal, format!("{contents}\n")).expect("journal written");

        let all = clock_journal_at(dir.path(), "v1", "w1");
        assert_eq!(all.len(), 3);

        let ends = clock_events_at(dir.path(), "v1", "w1", "end");
        assert_eq!(ends.len(), 1);
        assert_eq!(ends[0]["kind"], "end");
        assert_eq!(ends[0]["outcome"], "done");

        let native = clock_events_at(dir.path(), "v1", "w1", "native");
        assert!(native.is_empty());

        let missing = clock_events_at(dir.path(), "v1", "missing-world", "end");
        assert!(missing.is_empty());
    }
}
