//! Stream contracts exercised at the installed door, with a controlled vault clock.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::{fingerprint::file_hash, hex};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::hook::stream::{StartReceipt, score_milli};
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const BODY: &str = "Stand under the amber bough.";

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
}

struct Seat {
    machine: Machine,
    place: Place,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
    me: Value,
}

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

fn attached(board: bool, test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("stream.test"), &[b"grove"]));
    let mut v = Vault::open(build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    if board {
        v.install(&pack_context_board::declaration());
    }
    v.never_ask_for_reversible_work();
    // Invite without a device key: the CLI seat enrolls its own first key below.
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Writer".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    v.close();
    let socket = v.machine.folder().join("door");
    let mut f = Seat {
        machine: v.machine,
        place,
        folder,
        socket,
        room: Value::Null,
        me: json!(person),
    };
    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = f.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![
                pack_notes::forms,
                pack_talk::forms,
                pack_context_board::forms,
            ];
            proofs_host::open(opening).serve(&f.socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&f.socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&f.socket);
        f.owner(
            "notes.kind.register",
            json!({"kind":"plan","name":"Plan","level":"vault",
            "extraction":"allowed","retention":"durable","archive_after_days":null}),
        );
        f.owner(
            "notes.kind.register",
            json!({"kind":"memory","name":"Memory","level":"writer_only",
            "extraction":"allowed","retention":"durable","archive_after_days":null}),
        );
        f.room = f.owner("scope.make_room", Value::Null);
        f.owner(
            "scope.add_to_room",
            json!({"room":f.room,"who":person,"history":"Full","role":null}),
        );
        test(&f);
    });
}

impl Seat {
    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn program(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        cmd.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.folder)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR);
        cmd
    }

    fn hook(&self, args: &[&str], input: Value) -> String {
        let mut child = self
            .program()
            .arg("hook")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_null() {
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }
}

fn plan(title: &str, text: &str, tags: &[&str]) -> Value {
    json!({"kind":"plan","title":title,"text":text,"tags":tags,"about":[],
        "source":"UserStated","written_from":[],"origin":null,
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}})
}

fn memory(title: &str, text: &str) -> Value {
    let mut args = plan(title, text, &[]);
    args["kind"] = json!("memory");
    args
}

impl Seat {
    fn set(&self, key: &str, n: u64) {
        self.owner(
            "setting.set",
            json!({"key":key,"place":"Vault","value":{"Int":n}}),
        );
        assert_eq!(self.call("setting.read", json!(key))["value"]["Int"], n);
    }
    fn create(&self, args: Value) -> String {
        self.machine.later(1);
        self.call("notes.create", args)["note"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn end(&self, session: Option<&str>, query: &str, text: &str) -> StartReceipt {
        let end = self.hook(
            &["end"],
            json!({"session_id":session,"asked":query,"said":"finished"}),
        );
        assert!(end.starts_with("kept turn "), "{end}: {text}");
        let turn = end.split_whitespace().nth(2).unwrap();
        let dir = self.folder.join("start-receipts");
        let path = dir.join(format!("{turn}.json"));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{e}: {text}"));
        assert_eq!(
            fs::metadata(dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let receipt: StartReceipt = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(receipt.turn, turn);
        assert_eq!(receipt.session.as_deref(), session);
        assert_eq!(receipt.model_calls, 0);
        assert_eq!(receipt.bytes, text.len());
        assert_eq!(receipt.blake3, hex::encode(&file_hash(text.as_bytes())));
        receipt
    }
    fn run(&self, session: &str, query: &str) -> (String, StartReceipt) {
        self.machine.later(1);
        let text = self.hook(&["start"], json!({"session_id":session,"prompt":query}));
        let receipt = self.end(Some(session), query, &text);
        (text, receipt)
    }
    fn proxy(&self, args: &[&str], lag: Duration) -> (String, usize) {
        self.measured(self.program().arg("hook").args(args), lag, |_| false)
    }

    fn sessionless(&self, room: bool, refuse: impl Fn(&Value) -> bool + Send) -> (String, usize) {
        let mut cmd = self.program();
        cmd.env_remove(hook::ROOM_VAR)
            .args(["hook", "start", "--query", QUERY]);
        if room {
            cmd.args(["--room", self.room.as_str().unwrap()]);
        }
        self.measured(&mut cmd, Duration::ZERO, refuse)
    }

    fn measured(
        &self,
        cmd: &mut Command,
        lag: Duration,
        refuse: impl Fn(&Value) -> bool + Send,
    ) -> (String, usize) {
        let path = self.folder.join("proxy");
        let socket = UnixListener::bind(&path).unwrap();
        thread::scope(|s| {
            let listener = s.spawn(move || {
                let mut count = 0;
                let mut find = false;
                for conn in socket.incoming() {
                    let mut conn = conn.unwrap();
                    let mut line = String::new();
                    if BufReader::new(&conn).read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    let req: Value = serde_json::from_str(&line).unwrap();
                    if req["method"] != "beat" {
                        count += 1;
                    }
                    if line.contains("notes.find") {
                        if !lag.is_zero() {
                            assert!(line.contains("board.start.rank_ms"));
                        }
                        find = true;
                        thread::sleep(lag);
                    }
                    let mut real = UnixStream::connect(&self.socket).unwrap();
                    real.write_all(line.as_bytes()).unwrap();
                    line.clear();
                    BufReader::new(real).read_line(&mut line).unwrap();
                    if req["method"] == "calls"
                        && let Some(i) = req["params"]["calls"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .position(&refuse)
                    {
                        let mut reply: Value = serde_json::from_str(&line).unwrap();
                        reply["result"]["answers"][i] = json!({"error":{
                            "code":"gate.not_available_here",
                            "message":"refused (gate.not_available_here): read unavailable"
                        }});
                        line = format!("{reply}\n");
                    }
                    let _ = conn.write_all(line.as_bytes());
                }
                assert!(find);
                count
            });
            let result = cmd.env(door::DOOR_VAR, &path).output().unwrap();
            drop(UnixStream::connect(&path).unwrap());
            let calls = listener.join().unwrap();
            fs::remove_file(path).unwrap();
            assert!(result.status.success(), "{:?}", result.stderr);
            (String::from_utf8(result.stdout).unwrap(), calls)
        })
    }
}

#[test]
fn production_bar_receipt_and_opening_use_the_same_hits() {
    assert_eq!(score_milli(0., 1.), 0);
    assert_eq!(score_milli(1., f64::NAN), 0);
    assert_eq!(score_milli(f64::NAN, 1.), 0);
    attached(true, |f| {
        let id = f.create(memory("carried logbook", "amber lighthouse"));
        for floor in [500, 499] {
            f.set("board.recall.push_floor", floor);
            let (out, r) = f.run("pier", "amber");
            assert_eq!(out.contains(&id), floor == 499, "{out} {r:?}");
            let posted = f.call("talk.read.turn", json!({"room":f.room,"turn":r.turn}));
            let text = posted["turn"]["messages"][0]["text"].as_str().unwrap();
            assert_eq!(text.contains(&id), floor == 499);
            assert_eq!(r.recall.len(), usize::from(floor == 499));
            if let Some(first) = r.recall.first() {
                assert_eq!(first.id, id);
                assert_eq!(first.score_milli, 500);
                assert_eq!(first.raw, 1.);
            }
            assert!(!out.contains("0 matches"));
        }
    });
}

#[test]
fn note_and_turn_tie_and_another_writers_held_note_is_never_a_candidate() {
    attached(true, |f| {
        let other = f.owner("notes.create", memory("carried silo", "amber chandelier"));
        let head = f.call(
            "talk.read.room",
            json!({"room":f.room,"after":null,"rows":1}),
        );
        let posted=f.call("talk.turn.post",json!({"placing":{"room":f.room,"thread":null,"head":head["head"],"answers":null,"addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"amber chandelier","quote":null}],"end":"Complete"}));
        let mine = f.call(
            "notes.create",
            memory("carried archive", "amber chandelier"),
        );
        let (out, r) = f.run("beam", "amber");
        assert!(!out.contains("silo") && !out.contains(other["note"].as_str().unwrap()));
        assert_eq!(r.recall.len(), 2, "{out} {r:?}");
        assert_eq!(r.recall[0].id, mine["note"]);
        assert_eq!(r.recall[1].id, posted["turn"]);
        assert_eq!(r.recall[0].score_milli, r.recall[1].score_milli);
        assert!(out.find(&r.recall[0].id) < out.find(&r.recall[1].id));
    });
}

#[test]
fn zero_count_preserves_state_and_a_delta_tracks_edits_removals_and_compaction() {
    attached(true, |f| {
        f.set("board.start.count", 0);
        let held = f.create(memory("carried amber", "amber chandelier"));
        let id = f.create(plan("day", "inspect the quay", &[]));
        let (first, r) = f.run("jetty", "amber");
        assert_eq!(r.frame, "keyframe");
        assert!(
            first.contains(&id) && first.contains("inspect the quay") && !first.contains(&held),
            "{first}"
        );
        let (same, d) = f.run("jetty", "amber");
        assert_eq!(d.frame, "delta");
        assert!(!same.contains(&id));
        f.call("memory.edit_document",json!({"entity":id,"offset":0,"remove":16,"insert":"repair the boards","source":"Observed","written_from":[]}));
        assert!(f.run("jetty", "amber").0.contains("repair the boards"));
        let next = f.create(plan("new day", "continue repairs", &[]));
        let (change, _) = f.run("jetty", "amber");
        assert!(
            change.contains(&format!("removed plan {id}")) && change.contains(&next),
            "{change}"
        );
        assert!(!f.run("jetty", "amber").0.contains(&id));
        f.hook(&["compact", "--session", "jetty"], Value::Null);
        let (fresh, k) = f.run("jetty", "amber");
        assert_eq!(k.frame, "keyframe");
        assert_ne!(k.epoch, r.epoch);
        assert!(fresh.contains(&next));
    });
}

#[test]
fn slow_shared_search_times_out_without_a_fourth_call() {
    attached(true, |f| {
        f.set("board.start.rank_ms", 50);
        let plan = f.create(plan("day", "today at the docks", &[]));
        let note = f.create(memory("carried lamp", "amber lighthouse"));
        let (out, calls) = f.proxy(&["start", "--query", "amber"], Duration::from_millis(500));
        assert!(calls <= 3, "{calls}: {out}");
        assert_eq!(out.matches("partial:").count(), 1, "{out}");
        assert!(
            out.contains("timeout")
                && out.contains(&plan)
                && out.contains("today at the docks")
                && !out.contains(&note),
            "{out}"
        );
        let r = f.end(None, "amber", &out);
        assert!(r.rank.contains("timeout") && r.recall.is_empty());
    });
}

/// Row hook-end-gives-up-in-time-and-says-so at a real door: an end reads the start's own deadline
/// there. Under one too short for any door it keeps no turn, the next start's frame says so once,
/// and a start does not call a killed session closed when its closing end gave up.
#[test]
fn an_end_past_the_start_deadline_is_said_in_the_next_frame_and_closes_no_killed_session() {
    attached(true, |f| {
        let mark = f.folder.join(hook::END_NOT_KEPT);
        let opened = |session: &str| {
            let input = json!({"session_id":session,"prompt":"amber"});
            f.hook(&["start"], input)
        };
        // A session whose harness is gone, its turn open in the room.
        opened("gone");
        let gone = f
            .folder
            .join(hook::OPEN_TURNS)
            .join(hex::encode("gone".as_bytes()));
        let text = fs::read_to_string(&gone).unwrap();
        let dead = |line: &str| match line.starts_with("harness ") {
            true => "harness 999999999/1\n".to_string(),
            false => format!("{line}\n"),
        };
        fs::write(&gone, text.lines().map(dead).collect::<String>()).unwrap();
        let old = SystemTime::now() - Duration::from_secs(hook::BEAT_BOUND_SECONDS + 30);
        let file = fs::OpenOptions::new().write(true).open(&gone).unwrap();
        file.set_modified(old).unwrap();

        f.set("board.start.deadline_ms", 1);
        let out = opened("next");
        assert!(out.contains("session gone"), "{out}");
        assert!(out.contains("could not be closed: "), "{out}");
        assert!(out.contains(hook::NOT_KEPT_IN_TIME), "{out}");
        assert!(!out.contains("closed now"), "{out}");
        assert!(gone.exists() && !mark.exists());

        let mut end = f.program();
        end.args(["hook", "end", "--session", "next"]);
        let mut end = end
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let turn = b"asked: amber\ndone and said: finished\n";
        end.stdin.take().unwrap().write_all(turn).unwrap();
        let end = end.wait_with_output().unwrap();
        let err = String::from_utf8(end.stderr).unwrap();
        assert!(end.status.success() && end.stdout.is_empty(), "{err}");
        let why = "not kept: timeout: the door did not answer in time \
                   (the deadline is 1 ms, board.start.deadline_ms): ";
        let said = format!(
            "oneiron hook: {}: the turn was {why}",
            hook::NOT_KEPT_IN_TIME
        );
        assert!(err.starts_with(&said), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");

        // `run` checks the frame against its receipt: the line is counted in both.
        let line = fs::read_to_string(&mark).unwrap();
        assert!(line.starts_with(&format!("the last turn's end was {why}")));
        f.set("board.start.deadline_ms", 10_000);
        let (out, _) = f.run("later", "amber");
        assert_eq!(out.matches(line.as_str()).count(), 1, "{out}");
        assert!(out.contains("session gone") && out.contains("closed now"));
        assert!(!mark.exists() && !gone.exists());
        let (out, _) = f.run("last", "amber");
        assert!(!out.contains("the last turn's end was"), "{out}");
    });
}

#[test]
fn bare_start_keeps_search_errors_carried_memory_and_three_calls() {
    attached(false, |f| {
        let note = f.create(memory("carried lamp", "amber lighthouse"));
        let unfiltered = f.create(memory("carried pewter", "another distant island"));
        let out = f.hook(
            &[
                "start",
                "--query",
                "amber",
                "--session",
                "bare",
                "--count",
                "4294967296",
            ],
            Value::Null,
        );
        assert!(
            out.contains("partial: not read: the notes the words find")
                && out.contains("a memory carried for you")
                && out.contains(&unfiltered),
            "{out}"
        );
        f.hook(
            &["end"],
            json!({"session_id":"bare","asked":"amber","said":"finished"}),
        );
        let (out, calls) = f.proxy(&["start", "--query", "amber"], Duration::ZERO);
        assert!(calls <= 3 && out.contains(&note), "{calls}: {out}");
    });
}

#[test]
fn sole_older_match_in_430_held_notes() {
    attached(true, |f| {
        f.set("board.start.rank_ms", 5000);
        let old = f.create(memory("carried first", "portside lighthouse"));
        for i in 1..430 {
            f.create(memory(
                &format!("carried manifest {i}"),
                "cargo from a distant island",
            ));
        }
        let (out, r) = f.run("inventory", "portside");
        assert!(out.contains(&old) && !out.contains("manifest"), "{out}");
        assert_eq!(r.recall.len(), 1);
        assert_eq!(r.recall[0].id, old);
    });
}

#[test]
fn charter_survives_board_clipping_and_is_not_stamped_by_a_tiny_fit() {
    attached(true, |f| {
        let text = format!("{BODY}\n{}", "木".repeat(12000));
        f.create(plan("constitution", &text, &["charter"]));
        for i in 0..8 {
            f.create(plan(
                "pier",
                "place the survey marks",
                &["project", &format!("dock{i}")],
            ));
        }
        for limit in [1, 2, 9, 12, 100] {
            f.set("board.start.bytes", limit);
            let (out, r) = f.run("small", "amber");
            assert!(out.len() <= limit as usize && !out.contains(BODY), "{out}");
            assert!(r.recall.is_empty());
        }
        f.set("board.start.bytes", 327680);
        let (out, _) = f.run("small", "amber");
        assert!(out.contains(BODY));
        let n = out.chars().count();
        let head = out
            .lines()
            .find(|l| l.starts_with(hook::START_HEAD))
            .unwrap();
        assert!(head.contains(&format!("{n} characters in all")));
        assert!(head.contains("start_map {}"));
        let map = fs::read_to_string(f.folder.join(hook::START_MAP)).unwrap();
        assert!(map.contains("; read it again: memory.read_document_at "));
        assert!(out.lines().last().unwrap().contains(hook::START_END));
        let sum: usize = out
            .lines()
            .filter(|l| l.starts_with(hook::START_PART))
            .map(|l| {
                l.split_whitespace()
                    .nth(3)
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
            })
            .sum();
        assert_eq!(sum, n);
        let (again, _) = f.run("small", "amber");
        assert!(again.contains("memory.read_document_at") && !again.contains(BODY));
    });
}

#[test]
fn a_beating_peer_cannot_reset_the_monotonic_rank_deadline() {
    attached(true, |f| {
        f.set("board.start.rank_ms", 2400);
        let id = f.create(plan("work", "mend the pier", &[]));
        f.create(memory("carried lamp", "amber lighthouse"));
        // Leave the vault's fake clock still. Hold just the optional read open
        // while forwarding even the heartbeat beside that request.
        let path = f.folder.join("delayed");
        let socket = UnixListener::bind(&path).unwrap();
        thread::scope(|s| {
            let listener = s.spawn(move || {
                let mut held = None;
                let mut beat = false;
                for conn in socket.incoming() {
                    let mut conn = conn.unwrap();
                    let mut line = String::new();
                    if BufReader::new(&conn).read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    if line.contains("notes.find") {
                        held = Some(conn);
                        continue;
                    }
                    let req: Value = serde_json::from_str(&line).unwrap();
                    if held.is_some() && req["method"] == "beat" {
                        beat = true;
                    }
                    let mut real = UnixStream::connect(&f.socket).unwrap();
                    real.write_all(line.as_bytes()).unwrap();
                    line.clear();
                    BufReader::new(real).read_line(&mut line).unwrap();
                    let _ = conn.write_all(line.as_bytes());
                }
                assert!(beat);
                let mut held = held.unwrap();
                held.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                assert_eq!(std::io::Read::read(&mut held, &mut [0]).unwrap(), 0);
            });
            let start = Instant::now();
            let result = f
                .program()
                .args(["hook", "start", "--query", "amber", "--session", "ebb"])
                .env(door::DOOR_VAR, &path)
                .output()
                .unwrap();
            let elapsed = start.elapsed();
            drop(UnixStream::connect(&path).unwrap());
            listener.join().unwrap();
            assert!(result.status.success() && elapsed < Duration::from_secs(6));
            let out = String::from_utf8(result.stdout).unwrap();
            assert!(
                out.contains("partial:")
                    && out.contains("timeout")
                    && out.contains(&id)
                    && !out.contains("carried lamp"),
                "{out}"
            );
            let r = f.end(Some("ebb"), "amber", &out);
            assert!(r.recall.is_empty() && r.rank.contains("timeout"));
        });
    });
}

#[test]
fn a_clipped_addressed_answer_survives_end_and_epoch_rotation() {
    attached(true, |f| {
        let head = f.call(
            "talk.read.room",
            json!({"room":f.room,"after":null,"rows":1}),
        );
        let text = format!(
            "answer to ask {} (ask): seaward {}",
            "ab".repeat(32),
            "水".repeat(500)
        );
        let answer=f.owner("talk.turn.post",json!({"placing":{"room":f.room,"thread":null,"head":head["head"],"answers":null,"addressed":[{"Person":f.me}],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":text,"quote":null}],"end":"Complete"}));
        f.set("board.start.bytes", 350);
        let (cut, r) = f.run("pool", "seaward");
        assert!(
            cut.contains("talk.read.turn") && !cut.contains("seaward"),
            "{cut}"
        );
        assert!(r.recall.is_empty());
        let start = f.call("talk.read.turn", json!({"room":f.room,"turn":r.turn}));
        assert!(
            !start["turn"]["messages"][0]["text"]
                .as_str()
                .unwrap()
                .contains(answer["turn"].as_str().unwrap())
        );
        f.hook(&["compact", "--session", "pool"], Value::Null);
        f.set("board.start.bytes", 327680);
        assert!(f.run("pool", "quay").0.contains("seaward"));
        assert!(!f.run("pool", "quay").0.contains("seaward"));
    });
}

#[test]
fn first_handover_is_pinned_state_not_a_second_match() {
    attached(true, |f| {
        let id = f.create(plan("carried checklist", "finish the lantern survey", &[]));
        let (first, r) = f.run("cape", "lantern");
        assert!(first.contains("finish the lantern survey"));
        assert!(r.recall.is_empty());
        let kept = f.call("talk.read.turn", json!({"room":f.room,"turn":r.turn}));
        assert!(
            kept["turn"]["messages"][0]["text"]
                .as_str()
                .unwrap()
                .contains(hook::CARRIED_SHOWN)
        );
        let (same, d) = f.run("cape", "lantern");
        assert!(!same.contains(&id) && d.recall.is_empty(), "{same}");
        f.call("memory.edit_document",json!({"entity":id,"offset":0,"remove":6,"insert":"repeat","source":"Observed","written_from":[]}));
        let (edit, _) = f.run("cape", "lantern");
        assert!(edit.contains("repeat the lantern survey"));
    });
}

#[test]
fn anomalous_input_abstains_and_corrupt_cursor_cannot_suppress_a_plan() {
    attached(true, |f| {
        let id = f.create(plan("today", "rebuild the pier", &[]));
        let query = "a".repeat(40);
        f.create(memory("carried item", &query));
        let (text, r) = f.run("anchor", &query);
        assert!(r.recall.is_empty() && !text.contains("partial:"), "{text}");
        let file = fs::read_dir(f.folder.join("start-cursors"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(file, b"{").unwrap();
        let (out, r) = f.run("anchor", "sails");
        assert!(out.contains(&id));
        assert_eq!(r.frame, "keyframe");
    });
}

#[test]
fn a_refused_note_count_discards_the_whole_pool_but_not_the_plan_or_charter() {
    attached(true, |f| {
        let state = f.create(plan("day", "walk the north embankment", &[]));
        f.create(plan("charter", BODY, &["charter"]));
        let note = f.create(memory("carried lamp", "amber lighthouse"));
        let head = f.call(
            "talk.read.room",
            json!({"room":f.room,"after":null,"rows":1}),
        );
        let prior = f.call("talk.turn.post",json!({"placing":{"room":f.room,"thread":null,"head":head["head"],"answers":null,"addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"amber chandelier","quote":null}],"end":"Complete"}));
        let turn = prior["turn"].as_str().unwrap();
        let out = f.hook(
            &["start", "--count", "4294967296"],
            json!({"session_id":"bluff","prompt":"amber"}),
        );
        let r = f.end(Some("bluff"), "amber", &out);
        assert_eq!(out.matches("partial:").count(), 1, "{out}");
        assert!(out.contains(&state) && out.contains(BODY));
        assert!(!out.contains(&note) && !out.contains(turn));
        assert!(r.rank.contains("failed") && r.recall.is_empty());
        let opened = f.call("talk.read.turn", json!({"room":f.room,"turn":r.turn}));
        let text = opened["turn"]["messages"][0]["text"].as_str().unwrap();
        assert!(!text.contains(&note) && !text.contains(turn));
    });
}

#[test]
fn outside_ledger_additions_do_not_replay_earlier_files_or_rank_as_talk() {
    attached(true, |f| {
        let files = [
            ("inlet.md", "an ask to you from"),
            ("outlet.md", "your letter to"),
            ("bridge.md", "your ask to"),
        ];
        for (i, (name, relation)) in files.iter().enumerate() {
            f.machine.later(1);
            let head = f.call(
                "talk.read.room",
                json!({"room":f.room,"after":null,"rows":1}),
            );
            let text =
                format!("{name}, {relation} Robin, dated 2026-03-04, carried in at the move");
            let posted = f.call("talk.turn.post",json!({
                "placing":{"room":f.room,"thread":null,"head":head["head"],"answers":null,
                    "addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},
                "parts":[{"text":text,"quote":null}],"end":"Complete"
            }));
            let (out, r) = f.run("harbour", "Robin");
            assert!(out.contains(name), "{out}");
            assert!(
                files[..i].iter().all(|(old, _)| !out.contains(old)),
                "{out}"
            );
            assert!(r.recall.is_empty());
            assert_eq!(r.frame, if i == 0 { "keyframe" } else { "delta" });
            let kept = f.call("talk.read.turn", json!({"room":f.room,"turn":r.turn}));
            let opening = kept["turn"]["messages"][0]["text"].as_str().unwrap();
            assert!(opening.contains(hook::CARRIED_SHOWN));
            assert!(opening.contains(posted["turn"].as_str().unwrap()));
            assert!(files[..i].iter().all(|(old, _)| !opening.contains(old)));
            let (again, receipt) = f.run("harbour", "Robin");
            assert!(!again.contains(name), "{again}");
            assert!(receipt.recall.is_empty());
        }
    });
}

const QUERY: &str = "amber beacon";

impl Seat {
    fn todays_plan(&self) -> String {
        let snippet = "inspect the new moorings";
        let today = self.call("notes.create", plan("today", snippet, &[]));
        let pin = today["pin"].as_str().unwrap();
        format!(", at its version {pin}): {snippet}")
    }

    fn opening(&self, receipt: &StartReceipt) -> String {
        let posted = self.call(
            "talk.read.turn",
            json!({"room":self.room,"turn":receipt.turn}),
        );
        posted["turn"]["messages"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

#[test]
fn sessionless_without_room_or_refused_room_keeps_plan_pin_and_charter() {
    attached(true, |f| {
        let plan_text = f.todays_plan();
        f.create(plan("rules", BODY, &["charter"]));
        for room in [false, true] {
            let (out, calls) = f.sessionless(room, |call| call["verb"] == "talk.read.room");
            assert!(calls <= 3, "{calls}: {out}");
            assert_eq!(out.contains("talk.read.room refused"), room, "{out}");
            assert!(out.contains(&plan_text) && out.contains(BODY), "{out}");
        }
    });
}

#[test]
fn sessionless_with_room_renders_long_charter_tight_cap_plan_pin_and_late_refusal() {
    attached(true, |f| {
        f.set("board.start.rank_ms", 5000);
        let body = "木".repeat(12_000);
        let charter = f.create(plan("rules", &body, &["charter"]));
        let plan_text = f.todays_plan();
        let (out, calls) = f.sessionless(true, |_| false);
        assert!(calls <= 3, "{calls}");
        assert!(out.contains(&body));
        assert!(out.contains(hook::START_HEAD) && out.contains("start_map {}"));
        assert!(out.lines().last().unwrap().contains(hook::START_END));
        let map = fs::read_to_string(f.folder.join(hook::START_MAP)).unwrap();
        assert!(
            map.lines()
                .any(|l| l.contains(&charter) && l.contains("memory.read_document_at"))
        );
        assert!(out.contains(&plan_text));
        assert_eq!(f.end(None, QUERY, &out).byte_limit, 327_680);

        for (refuse_charter, part, sibling) in [
            (true, "the charter's text", &plan_text),
            (false, "the plan's text", &body),
        ] {
            let (partial, calls) = f.sessionless(true, |call| {
                call["verb"] == "memory.read_document_at"
                    && (call["args"]["document"]["entity"] == charter) == refuse_charter
            });
            assert_eq!(calls, 3);
            let first = partial.lines().next().unwrap();
            assert!(
                first.starts_with("partial:") && first.contains(part),
                "{first}"
            );
            assert!(first.contains("memory.read_document_at refused"), "{first}");
            assert!(partial.contains(sibling));
            // end also verifies the byte count and hash against the exact stdout.
            assert_eq!(f.end(None, QUERY, &partial).outcome, "partial");
        }
    });
    attached(true, |f| {
        f.set("board.start.rank_ms", 5000);
        let cap = 1600;
        f.set("board.start.bytes", cap);
        let body = "x".repeat(1200);
        let charter = f.create(plan("rules", &body, &["charter"]));
        let note = f.create(memory("carried lamp", QUERY));
        let (out, _) = f.sessionless(true, |_| false);
        assert!(out.len() <= cap as usize && out.contains(&body), "{out}");
        assert!(!out.contains(&note));
        let r = f.end(None, QUERY, &out);
        assert_eq!(r.rank, "ranked");
        assert!(r.recall.is_empty());
        let posted = f.opening(&r);
        assert!(
            posted.contains(&charter) && !posted.contains(&note),
            "{posted}"
        );
    });
}

#[test]
fn sessionless_recalls_complete_room_turn_over_score_bytes() {
    attached(true, |f| {
        f.set("board.start.rank_ms", 5000);
        let head = f.call(
            "talk.read.room",
            json!({"room":f.room,"after":null,"rows":1}),
        );
        let text = format!("{QUERY} {}", "waves ".repeat(1000));
        let posted = f.call("talk.turn.post", json!({
            "placing":{"room":f.room,"thread":null,"head":head["head"],"answers":null,
                "addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},
            "parts":[{"text":text,"quote":null}],"end":"Complete"
        }));
        let id = posted["turn"].as_str().unwrap();
        let (out, calls) = f.sessionless(true, |_| false);
        assert!(calls <= 3 && out.contains(id), "{calls}: {out}");
        let r = f.end(None, QUERY, &out);
        let hit = r.recall.iter().find(|h| h.id == id).unwrap();
        assert_eq!(hit.kind, "turn");
        assert!(u64::from(hit.score_milli) > r.bar);
        assert!(f.opening(&r).contains(id));
    });
}

/// Row start-newest-notes-count-research: the newest research a person wrote is read, shown and taken back as its newest
/// decision and its newest result are, in the plain start and in the Board's. What starts keep for themselves under
/// that kind (the map of a long start, a mark ended with no turn) is not the person's research.
#[test]
fn the_newest_research_stands_as_the_newest_decision_and_result_do() {
    let kinds = ["decision", "result", "research"];
    for board in [false, true] {
        attached(board, |f| {
            // The notes pack ships the kind `research`; a company registers the other two.
            for kind in ["decision", "result"] {
                f.owner(
                    "notes.kind.register",
                    json!({"kind":kind,"name":kind,"level":"vault",
                    "extraction":"allowed","retention":"durable","archive_after_days":null}),
                );
            }
            if board {
                f.set("board.recall.push_floor", 1);
            }
            let write = |kind: &str, title: &str, tags: &[&str], level: Value| {
                let mut args = plan(title, "under the amber bough", tags);
                args["kind"] = json!(kind);
                args["overrides"]["level"] = level;
                f.create(args)
            };
            let turn = || {
                f.machine.later(1);
                let out = f.hook(&["start"], json!({"session_id":"pier","prompt":"amber"}));
                f.hook(
                    &["end"],
                    json!({"session_id":"pier","asked":"amber","said":"finished"}),
                );
                out
            };
            let newest = |out: &str, kind: &str| -> Vec<String> {
                let mark = format!("; your newest {kind})");
                let lines = out.lines().filter(|l| l.ends_with(&mark));
                lines
                    .map(|l| l["- note ".len()..].split(':').next().unwrap().to_string())
                    .collect()
            };

            let first = kinds.map(|kind| write(kind, &format!("first {kind}"), &[], Value::Null));
            let out = turn();
            for (kind, id) in kinds.iter().zip(&first) {
                assert_eq!(&newest(&out, kind), std::slice::from_ref(id), "{out}");
            }

            // The starts' own notes, each newer than the person's research, written as the hook writes them.
            let own = [
                (hook::START_MAP_TITLE, hook::START_MAP_TAG),
                (hook::ENDED_NO_TURN_TITLE, hook::ENDED_NO_TURN_TAG),
            ]
            .map(|(title, tag)| write("research", title, &[tag], json!("explicit_only")));
            let out = turn();
            for (kind, id) in kinds.iter().zip(&first) {
                // The Board shows what changed: nothing did.
                let shown = if board {
                    &[][..]
                } else {
                    std::slice::from_ref(id)
                };
                assert_eq!(newest(&out, kind), shown, "{out}");
                assert!(!out.contains(&format!("- removed {kind}")), "{out}");
            }
            assert!(own.iter().all(|id| !out.contains(id)), "{out}");

            // Two of each kind in one turn: both stand, the newest first, and the Board takes the earlier one back.
            let later = ["second", "third"]
                .map(|n| kinds.map(|kind| write(kind, &format!("{n} {kind}"), &[], Value::Null)));
            let out = turn();
            for (i, kind) in kinds.iter().enumerate() {
                assert_eq!(
                    newest(&out, kind),
                    [&later[1][i], &later[0][i]].map(String::as_str),
                    "{out}"
                );
                let removed = format!("- removed {kind} {}", first[i]);
                assert_eq!(out.lines().any(|l| l == removed), board, "{out}");
                let again = format!("- note {}", first[i]);
                assert!(!board || !out.contains(&again), "{out}");
            }
            assert!(own.iter().all(|id| !out.contains(id)), "{out}");
        });
    }
}
