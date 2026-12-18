//! End-to-end demonstration of `m3-resume-keeps-the-right-opening`:
//! a resumed session cannot finish a different ask.

use core_pack_api::base::hex;
use host_node::hook::{
    AS_VAR, BEAT_BOUND_SECONDS, DOOR_SESSION, ENDED_WITHOUT_END_MARK, GIVEN_AT_DOOR,
    INTERRUPTED_TURNS, OPEN_TURNS, OPENED, PLACE_VAR, ROOM_VAR, SESSION_VAR, UNREAD,
};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");

struct LocalVault {
    dir: tempfile::TempDir,
    place: String,
    room: String,
    seat: PathBuf,
    host: Option<Child>,
}

impl LocalVault {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let made = Command::new(ONEIRON)
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--first-person", "Ann"])
            .output()
            .expect("oneiron make");
        assert!(made.status.success(), "make: {}", text(&made.stderr));
        let place_out = Command::new(ONEIRON)
            .arg("id")
            .output()
            .expect("oneiron id");
        assert!(place_out.status.success());
        let place = text(&place_out.stdout).trim().to_string();
        let mut vault = Self {
            dir,
            place,
            room: String::new(),
            seat: PathBuf::new(),
            host: None,
        };
        vault.start_host();
        vault.install("notes");
        vault.install("talk");
        let status = vault.owner_json(&["status"]);
        let owner = status["first_person"]
            .as_str()
            .expect("first_person")
            .to_string();
        vault.seat = vault.enrol_seat(&owner);
        vault.room = vault.owner_done("scope.make_room", "null")["output"]
            .as_str()
            .expect("room id")
            .to_string();
        vault
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }

    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    fn door(&self) -> PathBuf {
        self.keys().join("door")
    }

    fn start_host(&mut self) {
        assert!(self.host.is_none(), "host already running");
        let mut child = Command::new(ONEIRON)
            .arg("run")
            .arg(self.data())
            .arg(self.keys())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("oneiron run");
        let started = Instant::now();
        while UnixStream::connect(self.door()).is_err() {
            if let Some(code) = child.try_wait().expect("try_wait") {
                let out = child.wait_with_output().expect("host output");
                panic!(
                    "host exited early ({code}): {} {}",
                    text(&out.stdout),
                    text(&out.stderr)
                );
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "door did not open in 30 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        self.host = Some(child);
    }

    fn stop_host(&mut self) {
        let Some(mut child) = self.host.take() else {
            return;
        };
        let stopped = self.run_cli(&["stop"], b"", None, None);
        assert!(stopped.status.success(), "stop: {}", text(&stopped.stderr));
        let started = Instant::now();
        while child.try_wait().expect("try_wait").is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "host did not stop in 30 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.wait_with_output();
    }

    fn run_cli(
        &self,
        args: &[&str],
        stdin: &[u8],
        as_seat: Option<&Path>,
        session_env: Option<&str>,
    ) -> Output {
        let mut cmd = Command::new(ONEIRON);
        if let Some(seat) = as_seat {
            cmd.arg("--as").arg(seat);
        }
        cmd.args(args)
            .env("ONEIRON_DOOR", self.door())
            .env_remove(AS_VAR)
            .env_remove(PLACE_VAR)
            .env_remove(ROOM_VAR)
            .env_remove(SESSION_VAR)
            .env_remove("SSH_CONNECTION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(session) = session_env {
            cmd.env(SESSION_VAR, session);
        }
        let mut child = cmd.spawn().expect("spawn oneiron");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(stdin)
            .expect("write stdin");
        child.wait_with_output().expect("wait oneiron")
    }

    fn owner_json(&self, args: &[&str]) -> Value {
        let out = self.run_cli(args, b"", None, None);
        assert!(
            out.status.success(),
            "{args:?}: {} {}",
            text(&out.stdout),
            text(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("json stdout")
    }

    fn owner_done(&self, verb: &str, args: &str) -> Value {
        let answer = self.owner_json(&["call", verb, "--place", &self.place, args]);
        assert_eq!(answer["answer"], "done", "{verb}: {answer}");
        answer
    }

    fn install(&self, pack: &str) {
        let answer = self.owner_json(&["install", pack]);
        assert_eq!(answer["answer"], "done", "install {pack}: {answer}");
    }

    fn enrol_seat(&self, person: &str) -> PathBuf {
        let seat = self.dir.path().join("seat");
        let made = self.owner_json(&["key", "new", seat.to_str().unwrap(), "--person", person]);
        let raw = made["args_raw"].as_str().expect("args_raw").to_string();
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            "resumed-opening-seat",
            "--args-raw",
            &raw,
        ];
        let first = self.owner_json(&enrol);
        if first["answer"] == "held" {
            self.confirm_held(&first);
            let started = Instant::now();
            while self.owner_json(&enrol)["answer"] != "done" {
                assert!(started.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            assert_eq!(first["answer"], "done", "enrol_key: {first}");
        }
        seat
    }

    fn confirm_held(&self, held: &Value) {
        let changed = held["receipt"]["changed"].as_array().expect("changed");
        let ask_id = changed
            .iter()
            .find(|r| r["table"] == "checkin.ask")
            .map(|r| hex_of_bytes(&r["key"]))
            .expect("checkin.ask");
        let open = self.owner_done("checkin.open_asks", "null");
        let ask = open["output"]
            .as_array()
            .expect("open asks")
            .iter()
            .find(|a| a["ask"] == ask_id.as_str())
            .expect("matching ask");
        let reply = json!({
            "ask": ask_id,
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
            "effect": ask["effect"],
        });
        let answered = self.owner_done("checkin.answer", &reply.to_string());
        assert_eq!(answered["answer"], "done");
    }

    fn make_place_and_room(&self) -> (String, String) {
        let place_out = Command::new(ONEIRON)
            .arg("id")
            .output()
            .expect("oneiron id");
        assert!(place_out.status.success());
        let place = text(&place_out.stdout).trim().to_string();
        let answer = self.owner_json(&["call", "scope.make_room", "--place", &place, "null"]);
        assert_eq!(answer["answer"], "done", "scope.make_room: {answer}");
        let room = answer["output"].as_str().expect("room id").to_string();
        (place, room)
    }

    fn hook_start(&self, session: Option<&str>, query: Option<&str>, stdin: &str) -> Output {
        self.hook_start_at(&self.place, &self.room, session, query, stdin)
    }

    fn hook_start_at(
        &self,
        place: &str,
        room: &str,
        session: Option<&str>,
        query: Option<&str>,
        stdin: &str,
    ) -> Output {
        let mut args = vec!["hook", "start", "--place", place, "--room", room];
        if let Some(s) = session {
            args.extend(["--session", s]);
        }
        if let Some(q) = query {
            args.extend(["--query", q]);
        }
        let out = self.run_cli(&args, stdin.as_bytes(), Some(&self.seat), None);
        assert!(
            out.status.success(),
            "hook start exited nonzero: {}",
            text(&out.stderr)
        );
        out
    }

    fn hook_end(&self, session: Option<&str>, stdin: &str) -> Output {
        self.hook_end_at(&self.place, &self.room, session, stdin)
    }

    fn hook_end_at(&self, place: &str, room: &str, session: Option<&str>, stdin: &str) -> Output {
        let mut args = vec!["hook", "end", "--place", place, "--room", room];
        if let Some(s) = session {
            args.extend(["--session", s]);
        }
        let out = self.run_cli(&args, stdin.as_bytes(), Some(&self.seat), None);
        assert!(
            out.status.success(),
            "hook end exited nonzero: {}",
            text(&out.stderr)
        );
        out
    }

    fn seat_create_note(&self, session: &str, title: &str, body: &str) -> String {
        let args = json!({
            "kind": "observation",
            "title": title,
            "text": body,
            "tags": [],
            "about": [],
            "overrides": {
                "extraction": null,
                "level": null,
                "retention": null,
                "archive_after_days": null
            },
            "source": "Observed",
            "written_from": [],
            "origin": null
        });
        let out = self.run_cli(
            &[
                "call",
                "notes.create",
                "--place",
                &self.place,
                &args.to_string(),
            ],
            b"",
            Some(&self.seat),
            Some(session),
        );
        assert!(out.status.success(), "notes.create: {}", text(&out.stderr));
        let answer: Value = serde_json::from_slice(&out.stdout).expect("note json");
        assert_eq!(answer["answer"], "done", "notes.create: {answer}");
        answer["output"]["note"]
            .as_str()
            .expect("note id")
            .to_string()
    }

    fn room_turns(&self) -> Vec<Value> {
        self.room_turns_at(&self.place, &self.room)
    }

    fn room_turns_at(&self, place: &str, room: &str) -> Vec<Value> {
        let mut all = Vec::new();
        let mut after = Value::Null;
        loop {
            let args = json!({
                "room": room,
                "after": after,
                "rows": 200,
                "order": "OldestFirst",
            });
            let page = self.owner_json(&[
                "call",
                "talk.read.room",
                "--place",
                place,
                &args.to_string(),
            ]);
            assert_eq!(page["answer"], "done", "talk.read.room: {page}");
            let turns = page["output"]["turns"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            all.extend(turns);
            let next = page["output"]["next_after"].clone();
            if next.is_null() {
                break;
            }
            after = next;
        }
        all
    }

    fn mark_path(&self, session: &str) -> PathBuf {
        self.seat
            .join(OPEN_TURNS)
            .join(hex::encode(session.as_bytes()))
    }

    fn open_marks(&self) -> Vec<(String, String)> {
        let Ok(entries) = fs::read_dir(self.seat.join(OPEN_TURNS)) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|e| e.path().extension().is_none())
            .filter_map(|e| {
                let raw = fs::read_to_string(e.path()).ok()?;
                let first = raw.lines().next()?.trim().to_string();
                Some((first, raw))
            })
            .collect()
    }

    fn interrupted_files(&self) -> Vec<(PathBuf, String)> {
        let Ok(entries) = fs::read_dir(self.seat.join(INTERRUPTED_TURNS)) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|e| e.path().extension().is_none())
            .filter_map(|e| Some((e.path(), fs::read_to_string(e.path()).ok()?)))
            .collect()
    }
}

impl Drop for LocalVault {
    fn drop(&mut self) {
        if let Some(mut child) = self.host.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn hex_of_bytes(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    let bytes: Vec<u8> = v
        .as_array()
        .expect("byte array")
        .iter()
        .map(|b| b.as_u64().expect("byte") as u8)
        .collect();
    hex::encode(&bytes)
}

fn turn_text(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn turn_id(turn: &Value) -> &str {
    turn["turn"].as_str().expect("turn id")
}

fn fnv_digest(asked: &str) -> String {
    let flat = asked.split_whitespace().collect::<Vec<_>>().join(" ");
    let digest = flat.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{digest:016x}")
}

fn find_turn_containing<'a>(turns: &'a [Value], needle: &str) -> &'a Value {
    turns
        .iter()
        .find(|t| turn_text(t).contains(needle))
        .unwrap_or_else(|| panic!("no turn containing {needle:?}"))
}

fn long_shared_prefix() -> String {
    "Verify the regional warehouse ledger across all audited crates carefully. ".repeat(35)
}

fn scenario_clean_interruption(v: &mut LocalVault) {
    let prefix = long_shared_prefix();
    assert!(prefix.len() > 2400);
    let ask_x = format!("{prefix}Final clause: reconcile crate ALPHA-X-901.");
    let ask_y = format!("{prefix}Final clause: reconcile crate BETA-Y-902.");
    let ans_y = "Completed BETA-Y-902 with zero discrepancies.";

    // 1. Start X in session s -> binds room, turn ID, and digest (NO prompt text).
    let start_x = v.hook_start(Some("s-clean"), Some(&ask_x), "");
    assert!(
        start_x.stderr.is_empty(),
        "start X stderr: {}",
        text(&start_x.stderr)
    );
    let turns_after_x = v.room_turns();
    let tx_id = turn_id(find_turn_containing(&turns_after_x, "ALPHA-X-901")).to_string();
    let mark_x = fs::read_to_string(v.mark_path("s-clean")).expect("mark X");
    assert!(mark_x.contains(&format!("room {}", v.room)), "{mark_x}");
    assert!(mark_x.contains(&format!("turn {tx_id}")), "{mark_x}");
    assert!(
        mark_x.contains(&format!("asks {}", fnv_digest(&ask_x))),
        "{mark_x}"
    );
    assert!(
        !mark_x.contains("ALPHA-X-901") && !mark_x.contains("warehouse ledger"),
        "{mark_x}"
    );

    // 2. Start Y in same session s -> reconciles X as Incomplete/unread, surfaces X's loss.
    let start_y = v.hook_start(Some("s-clean"), Some(&ask_y), "");
    assert!(
        start_y.stderr.is_empty(),
        "start Y stderr: {}",
        text(&start_y.stderr)
    );
    let start_y_out = text(&start_y.stdout);
    assert!(
        start_y_out.contains(&tx_id)
            && start_y_out.contains("NOT Complete")
            && start_y_out.contains("not kept"),
        "start Y must surface X's loss: {start_y_out}"
    );
    let turns_after_y_start = v.room_turns();
    let ty_id = turn_id(find_turn_containing(&turns_after_y_start, "BETA-Y-902")).to_string();
    assert_ne!(tx_id, ty_id);
    let mark_y = fs::read_to_string(v.mark_path("s-clean")).expect("mark Y");
    assert!(mark_y.contains(&format!("turn {ty_id}")), "{mark_y}");
    assert!(
        mark_y.contains(&format!("asks {}", fnv_digest(&ask_y))),
        "{mark_y}"
    );
    assert!(!mark_y.contains("BETA-Y-902"), "{mark_y}");

    // 3. End Y -> Y completes in its own turn; X stays Incomplete with unread interruption and nothing from Y.
    let end_y_in = json!({
        "hook_event_name": "Stop",
        "session_id": "s-clean",
        "asked": ask_y,
        "said": ans_y,
    })
    .to_string();
    let end_y = v.hook_end(Some("s-clean"), &end_y_in);
    assert!(
        end_y.stderr.is_empty(),
        "end Y stderr: {}",
        text(&end_y.stderr)
    );
    assert!(
        !v.mark_path("s-clean").exists(),
        "matching end must consume mark"
    );

    let turns = v.room_turns();
    let tx = turns.iter().find(|t| turn_id(t) == tx_id).expect("turn X");
    let ty = turns.iter().find(|t| turn_id(t) == ty_id).expect("turn Y");
    assert_eq!(tx["end"], "Incomplete", "X must stay Incomplete: {tx}");
    let tx_body = turn_text(tx);
    assert!(
        tx_body.contains(UNREAD),
        "X must carry unread interruption: {tx_body}"
    );
    assert!(
        !tx_body.contains("BETA-Y-902") && !tx_body.contains(ans_y),
        "X must contain nothing from Y: {tx_body}"
    );
    assert_eq!(ty["end"], "Complete", "Y must be Complete: {ty}");
    let ty_body = turn_text(ty);
    assert!(
        ty_body.contains("BETA-Y-902") && ty_body.contains(ans_y),
        "{ty_body}"
    );

    // 4. Host-unreachable reconciliation: persists interruption in sessions-interrupted, does not
    //    bind new start, and retries/surfaces X2's loss on the start immediately following Y2's end.
    let ask_x2 = "Offline interrupt ask OMEGA-X2-111";
    let ask_y2 = "Offline replacement ask OMEGA-Y2-222";
    let ask_z2 = "Post-recovery follow-up OMEGA-Z2-333";
    let start_x2 = v.hook_start(Some("s-offline"), Some(ask_x2), "");
    assert!(start_x2.stderr.is_empty());
    let tx2_id = turn_id(find_turn_containing(&v.room_turns(), "OMEGA-X2-111")).to_string();

    v.stop_host();
    let offline_start = v.hook_start(Some("s-offline"), Some(ask_y2), "");
    assert!(
        !offline_start.stderr.is_empty(),
        "offline start should report door error on stderr"
    );
    assert!(
        !v.mark_path("s-offline").exists(),
        "unreachable start must not save Y2 as open mark"
    );
    let pending = v.interrupted_files();
    assert_eq!(
        pending.len(),
        1,
        "expected 1 persisted interruption: {pending:?}"
    );
    assert!(pending[0].1.contains(&tx2_id), "{}", pending[0].1);
    assert!(
        !pending[0].1.contains("OMEGA-X2-111") && !pending[0].1.contains("OMEGA-Y2-222"),
        "interruption record must store no prompt text: {}",
        pending[0].1
    );

    v.start_host();
    let end_y2 = v.hook_end(
        Some("s-offline"),
        &format!("asked: {ask_y2}\ndone and said: completed Y2 separately\n"),
    );
    assert!(
        text(&end_y2.stdout).contains("kept turn"),
        "{}",
        text(&end_y2.stdout)
    );

    let start_z2 = v.hook_start(Some("s-offline"), Some(ask_z2), "");
    assert!(
        start_z2.stderr.is_empty(),
        "start Z2 stderr: {}",
        text(&start_z2.stderr)
    );
    let start_z2_out = text(&start_z2.stdout);
    assert!(
        start_z2_out.contains(&tx2_id)
            && start_z2_out.contains("NOT Complete")
            && start_z2_out.contains("not kept"),
        "start after Y2 end must surface X2 loss: {start_z2_out}"
    );
    assert!(
        v.interrupted_files().is_empty(),
        "sessions-interrupted should be drained"
    );
    let turns = v.room_turns();
    let tx2 = turns
        .iter()
        .find(|t| turn_id(t) == tx2_id)
        .expect("turn X2");
    assert_eq!(tx2["end"], "Incomplete");
    assert!(turn_text(tx2).contains(UNREAD));
    let ty2 = find_turn_containing(&turns, "completed Y2 separately");
    assert_eq!(ty2["end"], "Complete");
    assert_ne!(turn_id(ty2), tx2_id);

    // Close Z2 cleanly so s-offline does not stay open.
    v.hook_end(
        Some("s-offline"),
        &format!("asked: {ask_z2}\ndone and said: Z2 finished\n"),
    );
}

fn scenario_dropped_start(v: &LocalVault) {
    let prefix = long_shared_prefix();
    let ask_x = format!("{prefix}Final clause: dropped-start original GAMMA-X-301.");
    let ask_y = format!("{prefix}Final clause: dropped-start replacement DELTA-Y-302.");
    let ans_y = "Delivered DELTA-Y-302 with note booked.";

    let start_x = v.hook_start(Some("s-drop"), Some(&ask_x), "");
    assert!(start_x.stderr.is_empty());
    let tx_id = turn_id(find_turn_containing(&v.room_turns(), "GAMMA-X-301")).to_string();
    let mark_before = fs::read_to_string(v.mark_path("s-drop")).expect("mark before");

    // Y start is dropped. Session writes a note and ends Y.
    let note_id = v.seat_create_note("s-drop", "Delta note", "Recorded during dropped-start Y");
    let end_y = v.hook_end(
        Some("s-drop"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-drop",
            "asked": ask_y,
            "said": ans_y,
        })
        .to_string(),
    );
    assert!(
        text(&end_y.stdout).contains("kept turn"),
        "{}",
        text(&end_y.stdout)
    );

    // Mark for X must remain intact since Y did not match X.
    let mark_after = fs::read_to_string(v.mark_path("s-drop")).expect("mark still present");
    assert_eq!(mark_before, mark_after);

    let turns = v.room_turns();
    let tx = turns.iter().find(|t| turn_id(t) == tx_id).expect("turn X");
    assert_eq!(tx["end"], "Incomplete", "X must stay Incomplete: {tx}");
    assert_eq!(
        tx["messages"].as_array().unwrap().len(),
        1,
        "X must stay untouched: {tx}"
    );
    let tx_body = turn_text(tx);
    assert!(!tx_body.contains("DELTA-Y-302") && !tx_body.contains(&note_id));

    let ty = find_turn_containing(&turns, "DELTA-Y-302");
    assert_ne!(turn_id(ty), tx_id);
    assert_eq!(ty["end"], "Complete", "Y must land Complete: {ty}");
    let ty_body = turn_text(ty);
    assert!(ty_body.contains(ans_y), "{ty_body}");
    assert!(
        ty_body.contains(&format!("wrote: observation {note_id}")),
        "Y's separate turn must book its note: {ty_body}"
    );

    // Clean up s-drop's original X turn.
    v.hook_end(
        Some("s-drop"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-drop",
            "asked": ask_x,
            "said": "Original X finished later",
        })
        .to_string(),
    );
    assert!(!v.mark_path("s-drop").exists());
}

fn scenario_late_x_end_and_parallel_live_session(v: &LocalVault) {
    let ask_x = "Late-end older ask EPSILON-X-401";
    let ask_y = "Late-end active ask ZETA-Y-402";
    let ask_t = "Parallel live session ask ETA-T-403";

    v.hook_start(Some("s-late"), Some(ask_x), "");
    let tx_id = turn_id(find_turn_containing(&v.room_turns(), "EPSILON-X-401")).to_string();

    v.hook_start(Some("s-late"), Some(ask_y), "");
    let ty_id = turn_id(find_turn_containing(&v.room_turns(), "ZETA-Y-402")).to_string();
    let mark_s_before = fs::read_to_string(v.mark_path("s-late")).expect("s-late mark for Y");
    assert!(mark_s_before.contains(&format!("turn {ty_id}")));

    // Parallel live session t starts its own turn.
    v.hook_start(Some("t-live"), Some(ask_t), "");
    let tt_id = turn_id(find_turn_containing(&v.room_turns(), "ETA-T-403")).to_string();
    let mark_t_before = fs::read_to_string(v.mark_path("t-live")).expect("t-live mark");
    assert!(mark_t_before.contains(&format!("turn {tt_id}")));

    // Late end(s, X) arrives while s is on Y and t is live.
    v.hook_end(
        Some("s-late"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-late",
            "asked": ask_x,
            "said": "Late answer for older X",
        })
        .to_string(),
    );

    // s's mark for Y and t's mark must BOTH remain intact.
    assert_eq!(
        fs::read_to_string(v.mark_path("s-late")).expect("s-late mark kept"),
        mark_s_before
    );
    assert_eq!(
        fs::read_to_string(v.mark_path("t-live")).expect("t-live mark kept"),
        mark_t_before
    );
    let turns = v.room_turns();
    let tx = turns.iter().find(|t| turn_id(t) == tx_id).expect("turn X");
    let ty = turns.iter().find(|t| turn_id(t) == ty_id).expect("turn Y");
    let tt = turns.iter().find(|t| turn_id(t) == tt_id).expect("turn T");
    assert_eq!(tx["end"], "Incomplete");
    assert!(turn_text(tx).contains(UNREAD));
    assert_eq!(
        ty["end"], "Incomplete",
        "late X end must not close active Y: {ty}"
    );
    assert_eq!(
        tt["end"], "Incomplete",
        "late X end must not touch parallel t: {tt}"
    );

    // Now Y completes cleanly and consumes s-late's mark while t stays untouched.
    let end_y = v.hook_end(
        Some("s-late"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-late",
            "asked": ask_y,
            "said": "Active Y completed cleanly",
        })
        .to_string(),
    );
    assert!(
        end_y.stderr.is_empty(),
        "end Y stderr: {}",
        text(&end_y.stderr)
    );
    assert!(!v.mark_path("s-late").exists());
    assert!(
        v.mark_path("t-live").exists(),
        "t-live mark must stay intact"
    );

    let turns = v.room_turns();
    let ty = turns.iter().find(|t| turn_id(t) == ty_id).expect("turn Y");
    assert_eq!(ty["end"], "Complete");
    assert!(turn_text(ty).contains("Active Y completed cleanly"));
    let tt = turns.iter().find(|t| turn_id(t) == tt_id).expect("turn T");
    assert_eq!(tt["end"], "Incomplete");

    // Finally t completes cleanly.
    let end_t = v.hook_end(
        Some("t-live"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "t-live",
            "asked": ask_t,
            "said": "Parallel t completed cleanly",
        })
        .to_string(),
    );
    assert!(
        end_t.stderr.is_empty(),
        "end t stderr: {}",
        text(&end_t.stderr)
    );
    assert!(!v.mark_path("t-live").exists());
    let turns = v.room_turns();
    let tt = turns.iter().find(|t| turn_id(t) == tt_id).expect("turn T");
    assert_eq!(tt["end"], "Complete");
    assert!(turn_text(tt).contains("Parallel t completed cleanly"));
}

fn scenario_preserved_paths(v: &LocalVault) {
    // 1. Explicit unread end.
    let unread_ask = "Explicit unread ask THETA-501";
    v.hook_start(Some("s-unread"), Some(unread_ask), "");
    let tu_id = turn_id(find_turn_containing(&v.room_turns(), "THETA-501")).to_string();
    let end_u = v.hook_end(
        Some("s-unread"),
        &json!({
            "session_id": "s-unread",
            "asked": unread_ask,
            "unread": "transcript unreadable in harness",
        })
        .to_string(),
    );
    assert!(text(&end_u.stderr).contains("hook.transcript_unread"));
    assert!(!v.mark_path("s-unread").exists());
    let tu = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tu_id)
        .unwrap();
    assert_eq!(tu["end"], "Incomplete");
    assert!(turn_text(&tu).contains(&format!("{UNREAD}transcript unreadable in harness")));

    // 2. Known failure event (StopFailure) takes the same unread path without Stop.
    let fail_ask = "Known failure event ask IOTA-502";
    let start_f = v.hook_start(Some("s-fail"), Some(fail_ask), "");
    assert!(
        text(&start_f.stdout).contains(&tu_id),
        "start should surface prior unread turn"
    );
    let tf_id = turn_id(find_turn_containing(&v.room_turns(), "IOTA-502")).to_string();
    let end_f = v.hook_end(
        Some("s-fail"),
        &json!({
            "hook_event_name": "StopFailure",
            "session_id": "s-fail",
            "error": "rate_limit",
            "error_details": "429",
        })
        .to_string(),
    );
    assert!(text(&end_f.stderr).contains("hook.transcript_unread"));
    assert!(!v.mark_path("s-fail").exists());
    let tf = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tf_id)
        .unwrap();
    assert_eq!(tf["end"], "Incomplete");
    assert!(turn_text(&tf).contains(UNREAD) && turn_text(&tf).contains("StopFailure"));

    // 3. Sessionless pair (--query + plain asked:/done and said:).
    let sl_ask = "Sessionless pair ask KAPPA-503";
    let start_sl = v.hook_start(None, Some(sl_ask), "");
    assert!(start_sl.stderr.is_empty());
    assert!(
        text(&start_sl.stdout).contains(&tf_id),
        "next start surfaces StopFailure turn"
    );
    let tsl_id = turn_id(find_turn_containing(&v.room_turns(), "KAPPA-503")).to_string();
    assert!(
        v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with("hook-start-"))
    );
    let end_sl = v.hook_end(
        None,
        &format!("asked: {sl_ask}\ndone and said: sessionless KAPPA-503 complete\n"),
    );
    assert!(
        end_sl.stderr.is_empty(),
        "sessionless end stderr: {}",
        text(&end_sl.stderr)
    );
    assert!(
        !v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with("hook-start-"))
    );
    let tsl = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tsl_id)
        .unwrap();
    assert_eq!(tsl["end"], "Complete");
    assert!(turn_text(&tsl).contains("sessionless KAPPA-503 complete"));

    // 4. Promptless SessionStart adoption.
    let ss_in =
        json!({"hook_event_name": "SessionStart", "session_id": "s-promptless"}).to_string();
    let start_ss = v.hook_start(None, None, &ss_in);
    assert!(
        start_ss.stderr.is_empty(),
        "SessionStart stderr: {}",
        text(&start_ss.stderr)
    );
    let mark_ss = fs::read_to_string(v.mark_path("s-promptless")).expect("promptless mark");
    assert!(mark_ss.contains(&format!("asks {}", fnv_digest(""))));
    let tss_id = mark_ss
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("bound turn id")
        .to_string();
    let end_ss = v.hook_end(
        None,
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-promptless",
            "asked": "Promptless adopted ask LAMBDA-504",
            "said": "Promptless adopted answer LAMBDA-504",
        })
        .to_string(),
    );
    assert!(
        end_ss.stderr.is_empty(),
        "promptless end stderr: {}",
        text(&end_ss.stderr)
    );
    assert!(!v.mark_path("s-promptless").exists());
    let tss = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tss_id)
        .unwrap();
    assert_eq!(tss["end"], "Complete");
    assert!(turn_text(&tss).contains("Promptless adopted answer LAMBDA-504"));

    // 5. Promptless door-start adoption: binds door turn ID, room, and hook ask digest.
    let door_session = format!("{DOOR_SESSION}9001-abcd");
    let start_door = v.hook_start(Some(&door_session), Some(""), "");
    assert!(start_door.stderr.is_empty());
    let door_mark = fs::read_to_string(v.mark_path(&door_session)).expect("door mark");
    let tdoor_id = door_mark
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("door turn id")
        .to_string();
    let door_ask = "Adopted door task MU-505";
    let adopt = v.hook_start(Some("s-door"), Some(door_ask), "");
    assert!(
        text(&adopt.stdout).contains(GIVEN_AT_DOOR),
        "{}",
        text(&adopt.stdout)
    );
    assert!(
        !v.mark_path(&door_session).exists(),
        "door mark must be consumed on adoption"
    );
    let adopted_mark = fs::read_to_string(v.mark_path("s-door")).expect("adopted mark");
    assert!(
        adopted_mark.contains(&format!("took {door_session}")),
        "{adopted_mark}"
    );
    assert!(
        adopted_mark.contains(&format!("room {}", v.room)),
        "{adopted_mark}"
    );
    assert!(
        adopted_mark.contains(&format!("turn {tdoor_id}")),
        "{adopted_mark}"
    );
    assert!(
        adopted_mark.contains(&format!("asks {}", fnv_digest(door_ask))),
        "{adopted_mark}"
    );
    assert!(!adopted_mark.contains("MU-505"), "{adopted_mark}");

    // Mismatched end must not finish the adopted door turn or remove s-door's mark.
    v.hook_end(
        Some("s-door"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-door",
            "asked": "Wrong ask against adopted door NU-506",
            "said": "Should land separately",
        })
        .to_string(),
    );
    assert!(
        v.mark_path("s-door").exists(),
        "mismatched end must keep adopted mark"
    );
    let tdoor_mid = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tdoor_id)
        .unwrap();
    assert_eq!(tdoor_mid["end"], "Incomplete");

    // Matching end completes the adopted door turn and consumes s-door's mark.
    let end_door = v.hook_end(
        Some("s-door"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-door",
            "asked": door_ask,
            "said": "Adopted door task MU-505 completed",
        })
        .to_string(),
    );
    assert!(
        end_door.stderr.is_empty(),
        "adopted end stderr: {}",
        text(&end_door.stderr)
    );
    assert!(!v.mark_path("s-door").exists());
    let tdoor_done = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tdoor_id)
        .unwrap();
    assert_eq!(tdoor_done["end"], "Complete");
    assert!(turn_text(&tdoor_done).contains("Adopted door task MU-505 completed"));

    // 6. Old-format mark (no turn/asks lines) and ENDED WITHOUT AN END killed-start closing.
    let old_ask = "Legacy mark ask XI-507";
    v.hook_start(Some("s-old"), Some(old_ask), "");
    let told_id = turn_id(find_turn_containing(&v.room_turns(), "XI-507")).to_string();
    let old_path = v.mark_path("s-old");
    let legacy: String = fs::read_to_string(&old_path)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("turn ") && !l.starts_with("asks "))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&old_path, legacy).unwrap();
    let end_old = v.hook_end(
        Some("s-old"),
        &format!("asked: {old_ask}\ndone and said: legacy mark done\n"),
    );
    assert!(end_old.stderr.is_empty());
    assert!(!old_path.exists());
    let told = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == told_id)
        .unwrap();
    assert_eq!(told["end"], "Complete");

    let dead_ask = "Killed harness ask OMICRON-508";
    v.hook_start(Some("s-dead"), Some(dead_ask), "");
    let tdead_id = turn_id(find_turn_containing(&v.room_turns(), "OMICRON-508")).to_string();
    let dead_path = v.mark_path("s-dead");
    let dead_mark: String = fs::read_to_string(&dead_path)
        .unwrap()
        .lines()
        .map(|l| {
            if l.starts_with("harness ") {
                "harness 999999999/1"
            } else {
                l
            }
        })
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&dead_path, dead_mark).unwrap();
    let aged = SystemTime::now() - Duration::from_secs(BEAT_BOUND_SECONDS + 30);
    fs::OpenOptions::new()
        .write(true)
        .open(&dead_path)
        .unwrap()
        .set_modified(aged)
        .unwrap();
    let reaper = v.hook_start(Some("s-reaper"), Some("Reaper ask PI-509"), "");
    assert!(
        reaper.stderr.is_empty(),
        "reaper stderr: {}",
        text(&reaper.stderr)
    );
    assert!(!dead_path.exists(), "killed start mark must be removed");
    let tdead = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tdead_id)
        .unwrap();
    assert_eq!(tdead["end"], "Complete");
    let tdead_body = turn_text(&tdead);
    assert!(
        tdead_body.contains(OPENED) && tdead_body.contains(ENDED_WITHOUT_END_MARK),
        "killed start must close with ENDED WITHOUT AN END: {tdead_body}"
    );
    v.hook_end(
        Some("s-reaper"),
        "asked: Reaper ask PI-509\ndone and said: reaper done\n",
    );
}

fn scenario_stale_and_competing_openings(v: &LocalVault) {
    // 1. Stale promptless SessionStart must NEVER be hijacked after a newer turn of the same
    //    session completed and removed the mark.
    let ss_in = json!({"hook_event_name": "SessionStart", "session_id": "s-stale"}).to_string();
    v.hook_start(None, None, &ss_in);
    let tss_id = fs::read_to_string(v.mark_path("s-stale"))
        .unwrap()
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("SessionStart bound turn")
        .to_string();

    let ask_x = "Stale-guard prompt SIGMA-X-601";
    v.hook_start(Some("s-stale"), Some(ask_x), "");
    let tx_id = turn_id(find_turn_containing(&v.room_turns(), "SIGMA-X-601")).to_string();
    assert_ne!(tx_id, tss_id);
    v.hook_end(
        Some("s-stale"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-stale",
            "asked": ask_x,
            "said": "SIGMA-X-601 done",
        })
        .to_string(),
    );
    assert!(!v.mark_path("s-stale").exists());

    // Now start for Y is dropped; Stop(Y) must NOT hijack the stale promptless tss_id!
    let ask_y = "Dropped after completed X TAU-Y-602";
    v.hook_end(
        Some("s-stale"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-stale",
            "asked": ask_y,
            "said": "TAU-Y-602 separate answer",
        })
        .to_string(),
    );
    let turns = v.room_turns();
    let tss = turns.iter().find(|t| turn_id(t) == tss_id).unwrap();
    assert_eq!(
        tss["end"], "Incomplete",
        "stale SessionStart must never be hijacked: {tss}"
    );
    assert_eq!(tss["messages"].as_array().unwrap().len(), 1);
    let ty = find_turn_containing(&turns, "TAU-Y-602 separate answer");
    assert_ne!(turn_id(ty), tss_id);
    assert_ne!(turn_id(ty), tx_id);
    assert_eq!(ty["end"], "Complete");

    // 2. Same-ask re-opening binds the newest turn ID in the mark; end finishes THAT exact turn
    //    (even when Stop omits `asked`, as native Claude Code Stop does).
    let same_ask = "Repeated same ask UPSILON-603";
    v.hook_start(Some("s-same"), Some(same_ask), "");
    let t1_id = fs::read_to_string(v.mark_path("s-same"))
        .unwrap()
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("t1")
        .to_string();
    v.hook_start(Some("s-same"), Some(same_ask), "");
    let t2_id = fs::read_to_string(v.mark_path("s-same"))
        .unwrap()
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("t2")
        .to_string();
    assert_ne!(t1_id, t2_id);
    let end_no_ask = v.hook_end(
        Some("s-same"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-same",
            "last_assistant_message": "Finished exact bound t2",
        })
        .to_string(),
    );
    assert!(end_no_ask.stderr.is_empty(), "{}", text(&end_no_ask.stderr));
    assert!(!v.mark_path("s-same").exists());
    let turns = v.room_turns();
    let t1 = turns.iter().find(|t| turn_id(t) == t1_id).unwrap();
    let t2 = turns.iter().find(|t| turn_id(t) == t2_id).unwrap();
    assert_eq!(t1["end"], "Incomplete");
    assert_eq!(t2["end"], "Complete");
    assert!(turn_text(t2).contains("Finished exact bound t2"));
}

fn scenario_offline_late_x_end(v: &mut LocalVault) {
    // Offline interruption persists T_x in sessions-interrupted; even if late end(s, X) arrives
    // after the host comes back BEFORE the next start, T_x must NOT be falsely completed.
    let ask_x = "Offline-protected ask PHI-X-701";
    let ask_y = "Offline-protected replacement CHI-Y-702";
    v.hook_start(Some("s-offlate"), Some(ask_x), "");
    let tx_id = turn_id(find_turn_containing(&v.room_turns(), "PHI-X-701")).to_string();

    v.stop_host();
    v.hook_start(Some("s-offlate"), Some(ask_y), "");
    assert!(!v.mark_path("s-offlate").exists());
    assert_eq!(v.interrupted_files().len(), 1);
    // Also verify a fresh session starting while offline leaves NO open mark at all.
    v.hook_start(Some("s-offfresh"), Some("Offline fresh ask"), "");
    assert!(!v.mark_path("s-offfresh").exists());

    v.start_host();
    v.hook_end(
        Some("s-offlate"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-offlate",
            "asked": ask_x,
            "said": "Late answer after offline interrupt",
        })
        .to_string(),
    );
    let tx_mid = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tx_id)
        .unwrap();
    assert_eq!(
        tx_mid["end"], "Incomplete",
        "pending interrupted turn must not be completed by late end: {tx_mid}"
    );
    assert_eq!(v.interrupted_files().len(), 1);

    let recover = v.hook_start(Some("s-offlate"), Some("Recovery ask PSI-Z-703"), "");
    let recover_out = text(&recover.stdout);
    assert!(
        recover_out.contains(&tx_id)
            && recover_out.contains("NOT Complete")
            && recover_out.contains("not kept"),
        "recovery start must surface interrupted turn loss: {recover_out}"
    );
    assert!(v.interrupted_files().is_empty());
    let tx_after = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tx_id)
        .unwrap();
    assert_eq!(tx_after["end"], "Incomplete");
    assert!(turn_text(&tx_after).contains(UNREAD));

    v.hook_end(
        Some("s-offlate"),
        "asked: Recovery ask PSI-Z-703\ndone and said: recovered\n",
    );
}

fn scenario_interrupted_door_adoption(v: &LocalVault) {
    // Adopting a promptless door opening for ask X, then resuming the session with ask Y, must
    // reconcile the adopted door turn as Incomplete/unread and surface its loss.
    let door_session = format!("{DOOR_SESSION}9002-efgh");
    v.hook_start(Some(&door_session), Some(""), "");
    let tdoor_id = fs::read_to_string(v.mark_path(&door_session))
        .unwrap()
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("door turn id")
        .to_string();
    let adopt = v.hook_start(Some("s-door-int"), Some("Door ask X OMEGA-801"), "");
    assert!(text(&adopt.stdout).contains(GIVEN_AT_DOOR));

    let next_start = v.hook_start(Some("s-door-int"), Some("New ask Y OMEGA-802"), "");
    let next_out = text(&next_start.stdout);
    assert!(
        next_out.contains(&tdoor_id)
            && next_out.contains("NOT Complete")
            && next_out.contains("not kept"),
        "resumed start after adopted door interruption must surface loss: {next_out}"
    );
    let end_y = v.hook_end(
        Some("s-door-int"),
        &json!({
            "hook_event_name": "Stop",
            "session_id": "s-door-int",
            "asked": "New ask Y OMEGA-802",
            "said": "OMEGA-802 finished cleanly",
        })
        .to_string(),
    );
    assert!(end_y.stderr.is_empty(), "{}", text(&end_y.stderr));
    let turns = v.room_turns();
    let tdoor = turns.iter().find(|t| turn_id(t) == tdoor_id).unwrap();
    assert_eq!(tdoor["end"], "Incomplete");
    assert!(turn_text(tdoor).contains(UNREAD));
    assert!(!turn_text(tdoor).contains("OMEGA-802"));
}

fn scenario_cross_room_and_failure_events(v: &LocalVault) {
    // 1. Cross-room mark protection & cross-room reconciliation notice surfacing.
    let (place2, room2) = v.make_place_and_room();
    let ask_r1 = "Room one ask ALPHA-R1-901";
    v.hook_start(Some("s-rooms"), Some(ask_r1), "");
    let tr1_id = turn_id(find_turn_containing(&v.room_turns(), "ALPHA-R1-901")).to_string();
    let mark_r1 = fs::read_to_string(v.mark_path("s-rooms")).expect("r1 mark");

    // End in room2 must NOT consume s-rooms active mark in room1.
    v.hook_end_at(
        &place2,
        &room2,
        Some("s-rooms"),
        &format!("asked: {ask_r1}\ndone and said: wrong room end\n"),
    );
    assert_eq!(
        fs::read_to_string(v.mark_path("s-rooms")).expect("r1 mark kept"),
        mark_r1
    );

    // Starting a new ask in room2 reconciles room1 turn and surfaces its loss in room2 start.
    let start_r2 = v.hook_start_at(
        &place2,
        &room2,
        Some("s-rooms"),
        Some("Room two ask BETA-R2-902"),
        "",
    );
    let r2_out = text(&start_r2.stdout);
    assert!(
        r2_out.contains(&tr1_id) && r2_out.contains("NOT Complete") && r2_out.contains("not kept"),
        "cross-room start must surface room1 loss: {r2_out}"
    );
    let tr1 = v
        .room_turns()
        .into_iter()
        .find(|t| turn_id(t) == tr1_id)
        .unwrap();
    assert_eq!(tr1["end"], "Incomplete");
    assert!(turn_text(&tr1).contains(UNREAD));

    // SessionEnd without a Stop answer takes the unread path and consumes the room2 mark.
    let tr2_id = turn_id(find_turn_containing(
        &v.room_turns_at(&place2, &room2),
        "BETA-R2-902",
    ))
    .to_string();
    let end_se = v.hook_end_at(
        &place2,
        &room2,
        Some("s-rooms"),
        &json!({
            "hook_event_name": "SessionEnd",
            "session_id": "s-rooms",
            "reason": "killed_by_user",
        })
        .to_string(),
    );
    assert!(text(&end_se.stderr).contains("hook.transcript_unread"));
    assert!(!v.mark_path("s-rooms").exists());
    let tr2 = v
        .room_turns_at(&place2, &room2)
        .into_iter()
        .find(|t| turn_id(t) == tr2_id)
        .unwrap();
    assert_eq!(tr2["end"], "Incomplete");
    assert!(turn_text(&tr2).contains(UNREAD) && turn_text(&tr2).contains("SessionEnd"));

    // 2. Concurrent sessionless asks: ending one or a mismatched ask never clears another.
    let sl_a = "Sessionless A GAMMA-903";
    let sl_b = "Sessionless B DELTA-904";
    v.hook_start(None, Some(sl_a), "");
    v.hook_start(None, Some(sl_b), "");
    let ta_id = turn_id(find_turn_containing(&v.room_turns(), "GAMMA-903")).to_string();
    let tb_id = turn_id(find_turn_containing(&v.room_turns(), "DELTA-904")).to_string();
    let mark_a_prefix = format!("hook-start-{}-", fnv_digest(sl_a));
    let mark_b_prefix = format!("hook-start-{}-", fnv_digest(sl_b));

    v.hook_end(
        None,
        "asked: Sessionless C EPSILON-905\ndone and said: c done\n",
    );
    assert!(
        v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with(&mark_a_prefix))
    );
    assert!(
        v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with(&mark_b_prefix))
    );

    v.hook_end(None, &format!("asked: {sl_b}\ndone and said: b done\n"));
    assert!(
        v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with(&mark_a_prefix))
    );
    assert!(
        !v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with(&mark_b_prefix))
    );

    v.hook_end(None, &format!("asked: {sl_a}\ndone and said: a done\n"));
    assert!(
        !v.open_marks()
            .iter()
            .any(|(s, _)| s.starts_with(&mark_a_prefix))
    );
    let turns = v.room_turns();
    assert_eq!(
        turns.iter().find(|t| turn_id(t) == ta_id).unwrap()["end"],
        "Complete"
    );
    assert_eq!(
        turns.iter().find(|t| turn_id(t) == tb_id).unwrap()["end"],
        "Complete"
    );
}

fn scenario_door_adoption_keeps_to_its_room(v: &LocalVault) {
    // Row hook-resume-one-door-chooser: a promptless door turn open in room2, whose server shares
    // the harness of a hook start in room1 (both run under this test), is never adopted from room1
    // and stays intact; a start in room2 adopts it, taking that mark alone.
    let (place2, room2) = v.make_place_and_room();
    let door_session = format!("{DOOR_SESSION}9003-ijkl");
    v.hook_start_at(&place2, &room2, Some(&door_session), Some(""), "");
    let door_mark = fs::read_to_string(v.mark_path(&door_session)).expect("room2 door mark");
    let tdoor_id = door_mark
        .lines()
        .find_map(|l| l.trim().strip_prefix("turn "))
        .expect("door turn id")
        .to_string();

    let ask_r1 = "Room one ask KAPPA-R1-911";
    let start_r1 = v.hook_start(Some("s-room-one"), Some(ask_r1), "");
    assert!(
        !text(&start_r1.stdout).contains(GIVEN_AT_DOOR),
        "a room1 start must not adopt a room2 door turn: {}",
        text(&start_r1.stdout)
    );
    assert_eq!(
        fs::read_to_string(v.mark_path(&door_session)).expect("room2 door mark kept"),
        door_mark
    );
    let mark_r1 = fs::read_to_string(v.mark_path("s-room-one")).expect("room1 mark");
    assert!(
        !mark_r1.contains(&format!("took {door_session}"))
            && mark_r1.contains(&format!("room {}", v.room)),
        "{mark_r1}"
    );

    let ask_r2 = "Room two ask LAMBDA-R2-912";
    let start_r2 = v.hook_start_at(&place2, &room2, Some("s-room-two"), Some(ask_r2), "");
    assert!(
        text(&start_r2.stdout).contains(GIVEN_AT_DOOR),
        "{}",
        text(&start_r2.stdout)
    );
    assert!(
        !v.mark_path(&door_session).exists(),
        "door mark must be consumed on adoption"
    );
    assert_eq!(
        fs::read_to_string(v.mark_path("s-room-one")).expect("room1 mark kept"),
        mark_r1
    );

    v.hook_end(
        Some("s-room-one"),
        &format!("asked: {ask_r1}\ndone and said: room one done\n"),
    );
    v.hook_end_at(
        &place2,
        &room2,
        Some("s-room-two"),
        &format!("asked: {ask_r2}\ndone and said: room two door done\n"),
    );
    assert!(!v.mark_path("s-room-one").exists() && !v.mark_path("s-room-two").exists());
    let tdoor = v
        .room_turns_at(&place2, &room2)
        .into_iter()
        .find(|t| turn_id(t) == tdoor_id)
        .unwrap();
    assert_eq!(tdoor["end"], "Complete");
    assert!(turn_text(&tdoor).contains("room two door done"));
}

#[test]
fn resumed_opening() {
    let mut vault = LocalVault::new();
    scenario_clean_interruption(&mut vault);
    scenario_dropped_start(&vault);
    scenario_late_x_end_and_parallel_live_session(&vault);
    scenario_preserved_paths(&vault);
    scenario_stale_and_competing_openings(&vault);
    scenario_offline_late_x_end(&mut vault);
    scenario_interrupted_door_adoption(&vault);
    scenario_cross_room_and_failure_events(&vault);
    scenario_door_adoption_keeps_to_its_room(&vault);
    vault.stop_host();
}
