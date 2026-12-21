//! Stream contracts exercised at the installed door, with a controlled vault clock.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::{fingerprint::file_hash, hex};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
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
use std::time::{Duration, Instant};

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
                    let _ = conn.write_all(line.as_bytes());
                }
                assert!(find);
                count
            });
            let result = self
                .program()
                .arg("hook")
                .args(args)
                .env(door::DOOR_VAR, &path)
                .output()
                .unwrap();
            drop(UnixStream::connect(&path).unwrap());
            let calls = listener.join().unwrap();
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
