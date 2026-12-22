//! Real-vault end-to-end proof for `tools/house/kit/pages.py` (row kit-status-and-page-directory).
//!
//! Runs the real linked `oneiron` binary behind real Owner and Seats Unix doors with a controlled
//! server clock, strict launch environment, and live `ONEIRON_CONTROL_FD` socketpair handshake.

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::{Axis, Place};
use host_home as _;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const HOUR_MS: u64 = 3_600_000;
const TEST_PURPOSE: Purpose = Purpose::new("home.kit_pages.test");
const SECRET_ROOM_CANARY: &str = "CANARY_SECRET_ROOM_TEXT";
const SECRET_PEER_LABEL: &str = "CANARY_SECRET_PEER_AGENT";
const OWNER_NOTE_CANARY: &str = "CANARY_OWNER_PRIVATE_NOTE";
const SHARED_PLAN_CANARY: &str = "CANARY_SHARED_PLAN_ROADMAP";
const DELIVERABLE_NAME: &str = "CANARY_DELIVERABLE_NAME.txt";
const DELIVERABLE_V1: &[u8] = b"CANARY_ORIGINAL_V1_BYTES_0123456789";
const DELIVERABLE_V2: &[u8] = b"EDITED_DRAFT_V2_REPLACED_CONTENT";
const DIRECT_NAME: &str = "CANARY_DIRECT_NAME.txt";
const DIRECT_V1: &[u8] = b"CANARY_DIRECT_V1_BODY";
const DIRECT_V2: &[u8] = b"DIRECT_V2_EDITED_BODY";
const BINARY_NAME: &str = "CANARY_BINARY_BLOB.bin";
const BINARY_V1: &[u8] = &[0xff, 0x00, 0xfe, 0x7f, 0x80, 0x42];

enum ControlReply {
    Revision(Value),
    Stop,
    Unreadable(&'static str),
    Close,
}

struct Stop<'a>(&'a Path);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

struct SeatKey {
    person: Id,
    folder: PathBuf,
}

struct Env {
    machine: Machine,
    vault_id: String,
    owner_id: Id,
    world: Place,
    owner_door: PathBuf,
    seats_door: PathBuf,
    program: PathBuf,
    script: PathBuf,
}

fn id_of(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn id_from_hex(text: &str) -> Id {
    serde_json::from_value(json!(text)).expect("valid hex id")
}

fn sub_place(world: Place, label: &str) -> Place {
    Place {
        relationship: Axis::One(id_of(label)),
        ..world
    }
}

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(pack_vault_views::declaration(), pack_vault_views::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
}

fn program_path() -> PathBuf {
    let raw =
        std::env::var("M1_PROGRAM").unwrap_or_else(|_| env!("CARGO_BIN_EXE_oneiron").to_string());
    std::fs::canonicalize(&raw).unwrap_or_else(|e| panic!("canonicalize {raw}: {e}"))
}

fn script_path() -> PathBuf {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/house/kit/pages.py");
    std::fs::canonicalize(&p).unwrap_or_else(|e| panic!("canonicalize {}: {e}", p.display()))
}

fn enroll_seat(v: &mut Vault, world: Place, label: &str, kind: PersonKind) -> SeatKey {
    enroll_seat_at(v, world, world, label, kind)
}

fn enroll_seat_at(
    v: &mut Vault,
    world: Place,
    reach: Place,
    label: &str,
    kind: PersonKind,
) -> SeatKey {
    let invite = people::InviteArgs {
        kind,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, world);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, world),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(reach),
    );
    let folder = v.machine.folder().join(format!("seat-{label}"));
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, world);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    SeatKey {
        person: person.0,
        folder,
    }
}

fn assert_safe_reason_word(reply: &Value) {
    let reason = reply["reason"].as_str().expect("string reason");
    assert!(
        !reason.is_empty() && reason.len() <= 96,
        "reason length out of bounds: {reason:?}"
    );
    assert!(
        reason
            .bytes()
            .all(|b| { b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-') }),
        "reason must match [A-Za-z0-9_.:-]{{1,96}}: {reason:?}"
    );
}

fn collect_key<'a>(node: &'a Value, target: &str, out: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            for (k, v) in map {
                if k == target {
                    out.push(v);
                }
                collect_key(v, target, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_key(item, target, out);
            }
        }
        _ => {}
    }
}

fn assert_status_refs_contract(out: &Value) {
    let refs = out["refs"].as_array().expect("status refs array");
    assert!(!refs.is_empty(), "done status must have non-empty refs");
    let mut rooms = Vec::new();
    let mut statuses = Vec::new();
    collect_key(&out["refs"], "room", &mut rooms);
    collect_key(&out["refs"], "status", &mut statuses);
    let expected_rooms: Vec<&Value> = refs.iter().map(|l| &l["room"]).collect();
    let expected_statuses: Vec<&Value> = refs.iter().map(|l| &l["status"]).collect();
    assert_eq!(
        rooms, expected_rooms,
        "exactly one `room` key per visible lane and no other `room` key: {out}"
    );
    assert_eq!(
        statuses, expected_statuses,
        "exactly one `status` key per visible lane and no other `status` key: {out}"
    );
}

fn assert_link_refs_contract(out: &Value, file_name: &str, file_bytes: &[u8]) {
    let mut links = Vec::new();
    collect_key(&out["refs"], "link", &mut links);
    assert_eq!(links.len(), 1, "exactly one `link` key in link refs: {out}");
    let link_json = links[0].to_string();
    assert!(!link_json.is_empty() && links[0] != &json!(""));
    assert!(
        !link_json.contains(file_name),
        "link value must not contain artifact file name: {link_json}"
    );
    let refs_text = out["refs"].to_string();
    assert!(
        !refs_text.contains(&json!(file_bytes).to_string()),
        "link refs leaked raw byte array: {refs_text}"
    );
    if let Ok(plain) = std::str::from_utf8(file_bytes) {
        assert!(
            !refs_text.contains(plain),
            "link refs leaked plain bytes: {refs_text}"
        );
    }
}

fn assert_range_refs_contract(
    out: &Value,
    pinned_version: u64,
    expected_slice: &[u8],
    whole_file: &[u8],
) {
    let mut versions = Vec::new();
    collect_key(&out["refs"], "version", &mut versions);
    assert!(
        !versions.is_empty(),
        "range refs must carry pinned version: {out}"
    );
    for v in versions {
        assert_eq!(
            v,
            &json!(pinned_version),
            "every nested version in range refs must equal pinned version: {out}"
        );
    }
    let slice = &out["refs"][0];
    assert_eq!(slice["bytes"], json!(expected_slice));
    if expected_slice != whole_file {
        let refs_text = out["refs"].to_string();
        assert!(
            !refs_text.contains(&json!(whole_file).to_string()),
            "range refs leaked whole file byte array: {refs_text}"
        );
        if let Ok(whole_plain) = std::str::from_utf8(whole_file) {
            assert!(
                !refs_text.contains(whole_plain),
                "range refs leaked whole file plain text: {refs_text}"
            );
        }
    }
}

fn assert_valid_wire_envelope(reply: &Value) {
    let mut keys: Vec<&str> = reply
        .as_object()
        .expect("answer is a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["reason", "refs", "state"],
        "exactly state, refs, reason: {reply}"
    );
    let state = reply["state"].as_str().expect("string state");
    assert!(
        matches!(state, "done" | "waiting" | "refused" | "unknown"),
        "invalid kit state {state:?}: {reply}"
    );
    assert!(reply["refs"].is_array(), "refs must be array: {reply}");
    assert_safe_reason_word(reply);
    if state != "done" {
        assert_eq!(reply["refs"], json!([]), "non-done must have empty refs");
    } else {
        assert!(
            !reply["refs"].as_array().unwrap().is_empty(),
            "done must have non-empty refs"
        );
    }
}

fn b64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

impl Env {
    fn owner_call(&self, place: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        let reply = door::ask(&self.owner_door, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "owner {verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn seat_call(&self, seat: &SeatKey, place: Place, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&seat.folder).unwrap();
        let params = json!({"verb": verb, "args": args, "place": place});
        let (reply, _) = door::call_as(&self.seats_door, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "seat {verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn make_room(&self, place: Place, members: &[Id]) -> String {
        let room = self
            .owner_call(place, "scope.make_room", Value::Null)
            .as_str()
            .expect("room id")
            .to_string();
        for who in members {
            self.owner_call(
                place,
                "scope.add_to_room",
                json!({"room": room, "who": who, "history": "Full", "role": null}),
            );
        }
        room
    }

    fn post_turn(
        &self,
        seat: Option<&SeatKey>,
        place: Place,
        room: &str,
        text: &str,
        addressed: &[Id],
        end: &str,
    ) -> Value {
        self.post_turn_with_head(seat, place, room, None, text, addressed, end)
    }

    #[allow(clippy::too_many_arguments)]
    fn post_turn_with_head(
        &self,
        seat: Option<&SeatKey>,
        place: Place,
        room: &str,
        head: Option<&str>,
        text: &str,
        addressed: &[Id],
        end: &str,
    ) -> Value {
        let addr: Vec<Value> = addressed.iter().map(|id| json!({"Person": id})).collect();
        let args = json!({
            "placing": {
                "room": room, "thread": null, "head": head, "answers": null,
                "addressed": addr, "once_for": null, "continues": null,
                "regenerates": null, "started_session": null
            },
            "parts": [{"text": text, "quote": null}],
            "end": end
        });
        match seat {
            Some(s) => self.seat_call(s, place, "talk.turn.post", args),
            None => self.owner_call(place, "talk.turn.post", args),
        }
    }

    fn create_note(
        &self,
        place: Place,
        kind: &str,
        title: &str,
        text: &str,
        tags: &[&str],
        level: Option<&str>,
    ) -> (String, String, u64) {
        let args = json!({
            "kind": kind,
            "title": title,
            "text": text,
            "tags": tags,
            "about": [],
            "overrides": {
                "extraction": null,
                "level": level,
                "retention": null,
                "archive_after_days": null
            },
            "source": "UserStated",
            "written_from": [],
            "origin": null
        });
        let created = self.owner_call(place, "notes.create", args);
        let note = created["note"].as_str().expect("note id").to_string();
        let pin = created["pin"].as_str().expect("note pin").to_string();
        let brief = self.owner_call(place, "notes.brief.view", json!({"note": note}));
        let edited = brief["note"]["edited"].as_u64().expect("server edited ms");
        (note, pin, edited)
    }

    fn create_task(&self, place: Place, line: &str, open_to_take: bool) -> String {
        let mut args = pack_tasks::forms::CreateArgs::line(line);
        args.open_to_take = Some(open_to_take);
        let payload = serde_json::to_value(&args).expect("CreateArgs JSON");
        self.owner_call(place, "tasks.create", payload)["task"]
            .as_str()
            .expect("task id")
            .to_string()
    }

    fn hook_start(&self, seat: Option<&SeatKey>, room: &str, query: &str) -> String {
        let mut cmd = Command::new(&self.program);
        cmd.env_clear()
            .env(
                door::DOOR_VAR,
                if seat.is_some() {
                    &self.seats_door
                } else {
                    &self.owner_door
                },
            )
            .env(hook::PLACE_VAR, json!(self.world).to_string())
            .env(hook::ROOM_VAR, room)
            .args(["hook", "start", "--query", query]);
        if let Some(s) = seat {
            cmd.env(hook::AS_VAR, &s.folder);
        }
        let out = proofs_host::output_of(&mut cmd);
        assert!(out.status.success(), "hook start: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn run_pages_with_env(
        &self,
        seat: Option<&SeatKey>,
        op: &str,
        frame: &Value,
        control: ControlReply,
        extra_env: &[(&str, &str)],
    ) -> (Value, String) {
        let (peer, child_end) = UnixStream::pair().expect("control socketpair");
        let door_path = if seat.is_some() {
            &self.seats_door
        } else {
            &self.owner_door
        };

        let mut cmd = Command::new("python3");
        cmd.current_dir("/")
            .args(["-I", self.script.to_str().unwrap(), op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", door_path)
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child_end)));
        if let Some(s) = seat {
            cmd.env("ONEIRON_AS", &s.folder);
        } else {
            cmd.env("ONEIRON_AS", "");
        }
        for (k, v) in extra_env {
            cmd.env(k, v);
        }

        let mut child = cmd.spawn().expect("spawn pages.py");
        drop(cmd);
        let peer_handle = thread::spawn(move || {
            let mut reader = BufReader::new(peer.try_clone().expect("clone peer"));
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let mut writer = peer;
            if !line.is_empty() {
                match control {
                    ControlReply::Revision(rev) => {
                        let _ = writeln!(writer, "{rev}");
                        let _ = writer.flush();
                    }
                    ControlReply::Stop => {
                        let _ = writeln!(writer, "stop");
                        let _ = writer.flush();
                    }
                    ControlReply::Unreadable(bad) => {
                        let _ = writeln!(writer, "{bad}");
                        let _ = writer.flush();
                    }
                    ControlReply::Close => {}
                }
            }
            let _ = writer.shutdown(Shutdown::Write);
            drop(writer);
            // Wait for clean EOF on the control fd (proves child closes it cleanly).
            let mut trailing = String::new();
            let _ = reader.read_line(&mut trailing);
            assert!(
                trailing.is_empty(),
                "unexpected extra control bytes: {trailing:?}"
            );
            line
        });

        let payload = serde_json::to_vec(frame).expect("frame JSON");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&payload)
            .expect("write frame");
        let output = child.wait_with_output().expect("wait pages.py");
        let seen_go = peer_handle.join().expect("control peer");
        assert!(
            output.status.success(),
            "pages.py {op} exited {:?}",
            output.status
        );
        let parsed: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
            panic!(
                "pages.py {op} stdout not JSON ({e}): {}",
                String::from_utf8_lossy(&output.stdout)
            )
        });
        assert_valid_wire_envelope(&parsed);
        (parsed, seen_go)
    }

    fn run_pages(
        &self,
        seat: Option<&SeatKey>,
        op: &str,
        frame: &Value,
        control: ControlReply,
    ) -> (Value, String) {
        self.run_pages_with_env(seat, op, frame, control, &[])
    }
}

/// The lanes of a status answer, in wire order: every ref is a lane naming its room and status.
fn lanes(out: &Value) -> Vec<&Value> {
    let refs = out["refs"].as_array().expect("refs array");
    for lane in refs {
        assert!(
            lane["room"].is_string(),
            "every ref is a lane naming its room: {out}"
        );
        assert!(lane["status"].is_string(), "every lane has a status: {out}");
    }
    refs.iter().collect()
}

/// The lead's one read, carried by its focus room's lane: phone line, opening summary, page
/// and directory.
fn read_view(out: &Value) -> &Value {
    let carriers: Vec<&Value> = lanes(out)
        .into_iter()
        .filter(|lane| !lane["read"].is_null())
        .collect();
    assert_eq!(
        carriers.len(),
        1,
        "exactly one lane carries the read: {out}"
    );
    let carrier: &Value = carriers[0];
    assert_eq!(
        carrier["focus"], true,
        "the focus lane carries the read: {out}"
    );
    &carrier["read"]
}

fn lane_rooms(out: &Value) -> Vec<&str> {
    lanes(out)
        .into_iter()
        .map(|r| r["room"].as_str().unwrap())
        .collect()
}

fn lane_by_room<'a>(out: &'a Value, room: &str) -> &'a Value {
    lanes(out)
        .into_iter()
        .find(|r| r["room"].as_str() == Some(room))
        .unwrap_or_else(|| panic!("room {room} missing in refs: {out}"))
}

fn page_entry<'a>(out: &'a Value, name: &str) -> &'a Value {
    read_view(out)["directory"]["pages"]
        .as_array()
        .expect("directory.pages array")
        .iter()
        .find(|p| p["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("page {name} missing in directory: {out}"))
}

fn assert_no_raw_or_public_links(out: &Value) {
    let text = out.to_string();
    for bad in [
        "http://", "https://", "file://", "/tmp/", "/home/", "/var/", "/Users/",
    ] {
        assert!(
            !text.contains(bad),
            "unexpected link marker {bad} in {text}"
        );
    }
}

fn check_control_and_env(env: &Env, frame: &Value, source: &str) {
    for (reply, expected_state) in [
        (ControlReply::Stop, "refused"),
        (ControlReply::Close, "refused"),
        (
            ControlReply::Revision(json!("wrong-revision-pin")),
            "refused",
        ),
        (ControlReply::Unreadable("{not-valid-json"), "refused"),
        (ControlReply::Unreadable("NaN"), "refused"),
    ] {
        let (out, go_line) = env.run_pages(None, "status", frame, reply);
        assert_eq!(go_line, format!("go {source}\n"));
        assert_eq!(out["state"], expected_state, "unexpected state: {out}");
        assert_eq!(out["refs"], json!([]));
    }

    // Wrong phase & unsupported op are refused before release.
    let mut bad_phase = frame.clone();
    bad_phase["phase"] = json!("write");
    let (out, _) = env.run_pages(None, "status", &bad_phase, ControlReply::Stop);
    assert_eq!(out["state"], "refused");

    let (bad_op, _) = env.run_pages(None, "bogus", frame, ControlReply::Stop);
    assert_eq!(bad_op["state"], "refused");

    // Wrong vault & negative stale_hours are refused.
    let mut bad_vault = frame.clone();
    bad_vault["vault"] = json!(id_of("wrong-vault").to_hex());
    let (vault_out, _) = env.run_pages(
        None,
        "status",
        &bad_vault,
        ControlReply::Revision(frame["revision"].clone()),
    );
    assert_eq!(vault_out["state"], "refused");

    let mut bad_stale = frame.clone();
    bad_stale["settings"] = json!({"desk": {"stale_hours": -1}});
    let (stale_out, _) = env.run_pages(
        None,
        "status",
        &bad_stale,
        ControlReply::Revision(frame["revision"].clone()),
    );
    assert_eq!(stale_out["state"], "refused");

    // Nonexistent source note & wrong revision pin are refused.
    let mut bad_src = frame.clone();
    let bogus_note = id_of("nonexistent-status-source").to_hex();
    bad_src["source"] = json!(bogus_note);
    let (src_out, _) = env.run_pages(
        None,
        "status",
        &bad_src,
        ControlReply::Revision(frame["revision"].clone()),
    );
    assert_eq!(src_out["state"], "refused");

    let mut wrong_pin = frame.clone();
    wrong_pin["revision"] = json!(id_of("stale-source-pin").to_hex());
    let (pin_out, _) = env.run_pages(
        None,
        "status",
        &wrong_pin,
        ControlReply::Revision(wrong_pin["revision"].clone()),
    );
    assert_eq!(pin_out["state"], "refused");

    // KIT_CONTROL_FD / KIT_CONTROL_REVISION without ONEIRON_CONTROL_FD must never release.
    let mut no_ctrl = Command::new("python3");
    no_ctrl
        .args(["-I", env.script.to_str().unwrap(), "status"])
        .env_clear()
        .env("ONEIRON_PROGRAM", &env.program)
        .env("ONEIRON_DOOR", &env.owner_door)
        .env("ONEIRON_AS", "")
        .env("KIT_CONTROL_FD", "0")
        .env("KIT_CONTROL_REVISION", frame["revision"].to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = no_ctrl.spawn().expect("spawn without control fd");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(frame).unwrap())
        .unwrap();
    let res = child.wait_with_output().unwrap();
    assert!(res.status.success());
    let parsed: Value = serde_json::from_slice(&res.stdout).unwrap();
    assert_valid_wire_envelope(&parsed);
    assert_eq!(parsed["state"], "refused");

    // Relative ONEIRON_PROGRAM must be refused even when PATH holds the binary directory.
    let bin_dir = env.program.parent().unwrap().to_str().unwrap();
    let path_with_bin = format!("{bin_dir}:/usr/bin:/bin");
    let (rel_out, _) = env.run_pages_with_env(
        None,
        "status",
        frame,
        ControlReply::Revision(frame["revision"].clone()),
        &[("ONEIRON_PROGRAM", "oneiron"), ("PATH", &path_with_bin)],
    );
    assert_eq!(rel_out["state"], "refused");

    // Poisoned ONEIRON_PLACE / ROOM / VAULT / LEAD / KIT_PROFILE must be ignored.
    let (poison_out, _) = env.run_pages_with_env(
        None,
        "status",
        frame,
        ControlReply::Revision(frame["revision"].clone()),
        &[
            ("ONEIRON_PLACE", "not-a-place"),
            ("ONEIRON_ROOM", "poisoned-room"),
            ("ONEIRON_VAULT", "poisoned-vault"),
            ("ONEIRON_LEAD", "poisoned-lead"),
            ("ONEIRON_KIT_PROFILE", "/nonexistent/profile.json"),
        ],
    );
    assert_eq!(
        poison_out["state"], "done",
        "poisoned env vars broke frame-scoped read: {poison_out}"
    );

    // Unreachable door reports unknown cleanly with empty refs.
    let (down_out, _) = env.run_pages_with_env(
        None,
        "status",
        frame,
        ControlReply::Revision(frame["revision"].clone()),
        &[("ONEIRON_DOOR", "/tmp/nonexistent-oneiron-kit-pages.sock")],
    );
    assert_eq!(down_out["state"], "unknown");
    assert_eq!(down_out["refs"], json!([]));
}

fn check_deliverables(
    env: &Env,
    ben: &SeatKey,
    narrow: &SeatKey,
    idle_seat: &SeatKey,
    p_secret: Place,
    focus_room: &str,
) {
    let upload_args = json!({
        "file": null,
        "name": DELIVERABLE_NAME,
        "media_type": "text/plain",
        "bytes": DELIVERABLE_V1,
        "fork_from": null,
        "made_from": null
    });
    let up1 = env.owner_call(env.world, "artifacts.upload", upload_args);
    let file_id = up1["file"].as_str().expect("file id").to_string();
    assert_eq!(up1["version"], 1);
    let hash_v1 = up1["hash"].clone();
    let artifact_key = json!(pack_artifacts::file_key(id_from_hex(&file_id)));

    // Pin version 1 via Private published pointer.
    env.owner_call(
        env.world,
        "artifacts.publish",
        json!({
            "artifact": artifact_key,
            "version": 1,
            "pointer": "Published",
            "tier": "Private"
        }),
    );

    let link_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": file_id,
        "revision": 1,
        "settings": {},
        "input": {"artifact": artifact_key, "version": 1, "hash": hash_v1}
    });

    // Narrower seat cannot mint a link for a deliverable in an inaccessible room place.
    let sec_up = env.owner_call(
        p_secret,
        "artifacts.upload",
        json!({
            "file": null,
            "name": "CANARY_SECRET_DELIVERABLE.txt",
            "media_type": "text/plain",
            "bytes": b"SECRET_ROOM_DELIVERABLE_BYTES",
            "fork_from": null,
            "made_from": null
        }),
    );
    let sec_file = sec_up["file"].as_str().unwrap().to_string();
    let sec_key = json!(pack_artifacts::file_key(id_from_hex(&sec_file)));
    let sec_link_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": ben.person,
        "phase": "read",
        "source": sec_file,
        "revision": 1,
        "settings": {},
        "input": {"artifact": sec_key, "version": 1, "hash": sec_up["hash"]}
    });
    let (ben_link_denied, _) = env.run_pages(
        Some(narrow),
        "link",
        &sec_link_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(ben_link_denied["state"], "refused");
    assert!(
        !ben_link_denied
            .to_string()
            .contains("CANARY_SECRET_DELIVERABLE.txt")
    );
    assert!(
        !ben_link_denied
            .to_string()
            .contains("SECRET_ROOM_DELIVERABLE_BYTES")
    );

    // Wrong hash on link is refused.
    let mut bad_hash_frame = link_frame.clone();
    bad_hash_frame["input"]["hash"] = json!("00".repeat(32));
    let (bad_hash_out, _) = env.run_pages(
        None,
        "link",
        &bad_hash_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(bad_hash_out["state"], "refused");

    // `source` and `revision` are the file id and its current version: a pinned version newer
    // than that revision, or a source that is another file, is refused even once released.
    let mut other_rev = link_frame.clone();
    other_rev["revision"] = json!(0);
    let (other_rev_out, _) =
        env.run_pages(None, "link", &other_rev, ControlReply::Revision(json!(0)));
    assert_eq!(other_rev_out["state"], "refused", "{other_rev_out}");
    assert_eq!(other_rev_out["reason"], bad_hash_out["reason"]);
    let mut other_src = link_frame.clone();
    other_src["source"] = json!(sec_file);
    let (other_src_out, go_other) =
        env.run_pages(None, "link", &other_src, ControlReply::Revision(json!(1)));
    assert_eq!(go_other, format!("go {sec_file}\n"));
    assert_eq!(other_src_out["state"], "refused", "{other_src_out}");
    assert_eq!(other_src_out["reason"], bad_hash_out["reason"]);
    assert!(!other_src_out.to_string().contains(DELIVERABLE_NAME));

    // The host's revision must equal the frame's as JSON is written: 1.0 is not 1.
    let (float_rev_out, _) =
        env.run_pages(None, "link", &link_frame, ControlReply::Unreadable("1.0"));
    assert_eq!(float_rev_out["state"], "refused", "{float_rev_out}");
    assert_eq!(float_rev_out["reason"], "control-revision-mismatch");

    let (linked, go_link) =
        env.run_pages(None, "link", &link_frame, ControlReply::Revision(json!(1)));
    assert_eq!(go_link, format!("go {file_id}\n"));
    assert_eq!(linked["state"], "done", "link failed: {linked}");
    assert_no_raw_or_public_links(&linked);
    assert_link_refs_contract(&linked, DELIVERABLE_NAME, DELIVERABLE_V1);
    let link_str = linked["refs"][0]["link"]
        .as_str()
        .expect("deliverable link")
        .to_string();
    assert!(link_str.starts_with("oneiron://private/deliverable/"));
    assert!(!link_str.contains(DELIVERABLE_NAME));

    // Edit draft by uploading v2; head moves to 2 while pinned link stays on v1.
    let up2 = env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": file_id,
            "name": DELIVERABLE_NAME,
            "media_type": "text/plain",
            "bytes": DELIVERABLE_V2,
            "fork_from": null,
            "made_from": null
        }),
    );
    assert_eq!(up2["version"], 2);

    // Owner fetches range from original v1 bytes despite draft v2 edit.
    let range_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": file_id,
        "revision": 1,
        "settings": {},
        "input": {"link": link_str, "from": 7, "len": 11}
    });
    let (ranged, go_range) = env.run_pages(
        None,
        "range",
        &range_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(go_range, format!("go {file_id}\n"));
    assert_eq!(ranged["state"], "done", "range failed: {ranged}");
    assert_range_refs_contract(&ranged, 1, b"ORIGINAL_V1", DELIVERABLE_V1);

    // After the edit the host answers the file's current version, 2, at the fence: a link
    // rendered now still pins version 1, and its range serves the original bytes.
    let mut after_edit = link_frame.clone();
    after_edit["revision"] = json!(2);
    let (relinked, _) = env.run_pages(None, "link", &after_edit, ControlReply::Revision(json!(2)));
    assert_eq!(
        relinked["state"], "done",
        "link after the draft edit: {relinked}"
    );
    assert_eq!(relinked["refs"][0]["version"], 1);
    let mut relinked_range = range_frame.clone();
    relinked_range["revision"] = json!(2);
    relinked_range["input"]["link"] = relinked["refs"][0]["link"].clone();
    let (reranged, _) = env.run_pages(
        None,
        "range",
        &relinked_range,
        ControlReply::Revision(json!(2)),
    );
    assert_eq!(reranged["state"], "done", "{reranged}");
    assert_range_refs_contract(&reranged, 1, b"ORIGINAL_V1", DELIVERABLE_V1);

    // Range edge cases: len omitted (to end), len=0 (empty), and out-of-bounds from > total.
    let mut to_end = range_frame.clone();
    to_end["input"] = json!({"link": link_str, "from": 25, "len": null});
    let (tail_out, _) = env.run_pages(None, "range", &to_end, ControlReply::Revision(json!(1)));
    assert_eq!(tail_out["state"], "done");
    assert_range_refs_contract(&tail_out, 1, b"0123456789", DELIVERABLE_V1);

    let mut zero_len = range_frame.clone();
    zero_len["input"] = json!({"link": link_str, "from": 0, "len": 0});
    let (zero_out, _) = env.run_pages(None, "range", &zero_len, ControlReply::Revision(json!(1)));
    assert_eq!(zero_out["state"], "done");
    assert_range_refs_contract(&zero_out, 1, b"", DELIVERABLE_V1);

    let mut oob = range_frame.clone();
    oob["input"] = json!({"link": link_str, "from": 9999, "len": 4});
    let (oob_out, _) = env.run_pages(None, "range", &oob, ControlReply::Revision(json!(1)));
    assert_eq!(oob_out["state"], "refused");
    assert!(!oob_out.to_string().contains(DELIVERABLE_NAME));

    // Narrower seat cannot fetch Owner's private deliverable link.
    let (seat_denied, _) = env.run_pages(
        Some(ben),
        "range",
        &range_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(seat_denied["state"], "refused");
    let seat_denied_text = seat_denied.to_string();
    assert!(!seat_denied_text.contains(DELIVERABLE_NAME));
    assert!(!seat_denied_text.contains("ORIGINAL_V1"));

    // Narrower seat forging a link payload for a secret-room artifact is refused at the Gate.
    let sec_hash_hex: String = sec_up["hash"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| format!("{:02x}", b.as_u64().unwrap()))
        .collect();
    let tampered_payload = json!({
        "v": 1,
        "vault": env.vault_id,
        "place": env.world,
        "artifact": {"table": "memory.entity", "key": sec_file},
        "version": 1,
        "hash": sec_hash_hex,
        "mode": "version",
        "pointer": null,
        "owner": narrow.person
    });
    let tampered_link = format!(
        "oneiron://private/deliverable/{}",
        b64url_encode(tampered_payload.to_string().as_bytes())
    );
    let mut tampered_frame = range_frame.clone();
    tampered_frame["input"]["link"] = json!(tampered_link);
    // Its source names the forged file, so the fence passes and the Gate is what refuses.
    tampered_frame["source"] = json!(sec_file);
    let (tampered_out, _) = env.run_pages(
        Some(narrow),
        "range",
        &tampered_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(tampered_out["state"], "refused");
    assert!(
        !tampered_out
            .to_string()
            .contains("CANARY_SECRET_DELIVERABLE.txt")
    );
    assert!(
        !tampered_out
            .to_string()
            .contains("SECRET_ROOM_DELIVERABLE_BYTES")
    );

    // Repointing Published pointer from v1 to v2 causes v1 link range to fail pinned version check.
    env.owner_call(
        env.world,
        "artifacts.repoint",
        json!({
            "artifact": artifact_key,
            "pointer": "Published",
            "expected": 1,
            "version": 2
        }),
    );
    let (repointed_out, _) = env.run_pages(
        None,
        "range",
        &range_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(repointed_out["state"], "refused");
    assert!(!repointed_out.to_string().contains(DELIVERABLE_NAME));
    assert!(!repointed_out.to_string().contains("EDITED_DRAFT_V2"));

    // Revoke access via unpublish: Owner's next range is refused without leaking name or content.
    env.owner_call(
        env.world,
        "artifacts.unpublish",
        json!({"artifact": artifact_key, "pointer": "Published"}),
    );
    let (revoked, _) = env.run_pages(
        None,
        "range",
        &range_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(revoked["state"], "refused");
    let revoked_text = revoked.to_string();
    assert!(!revoked_text.contains(DELIVERABLE_NAME));
    assert!(!revoked_text.contains("ORIGINAL_V1"));

    // Unknown artifact & bogus link return identical safe refusal without leaking anything.
    let unknown_id = id_of("unknown-artifact-never-uploaded");
    let unknown_hex = unknown_id.to_hex();
    let unknown_key = json!(pack_artifacts::file_key(unknown_id));
    let unknown_link_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": unknown_hex,
        "revision": 1,
        "settings": {},
        "input": {"artifact": unknown_key, "version": 1, "hash": null}
    });
    let (unknown_out, _) = env.run_pages(
        None,
        "link",
        &unknown_link_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(unknown_out["state"], "refused");
    assert_eq!(unknown_out["reason"], revoked["reason"]);

    let mut bogus_range = range_frame.clone();
    bogus_range["input"]["link"] = json!("oneiron://private/deliverable/not-valid-base64!!!");
    let (bogus_out, _) = env.run_pages(
        None,
        "range",
        &bogus_range,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(bogus_out["state"], "refused");
    assert_eq!(bogus_out["reason"], revoked["reason"]);

    // Non-UTF-8 binary deliverable returns bytes, hex, base64 cleanly with text=null.
    let bup = env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": null,
            "name": BINARY_NAME,
            "media_type": "application/octet-stream",
            "bytes": BINARY_V1,
            "fork_from": null,
            "made_from": null
        }),
    );
    let bfile = bup["file"].as_str().unwrap().to_string();
    let bkey = json!(pack_artifacts::file_key(id_from_hex(&bfile)));
    let blink_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": bfile,
        "revision": 1,
        "settings": {},
        "input": {"artifact": bkey, "version": 1, "hash": bup["hash"]}
    });
    let (blinked, _) = env.run_pages(None, "link", &blink_frame, ControlReply::Revision(json!(1)));
    assert_eq!(blinked["state"], "done");
    let brange_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": bfile,
        "revision": 1,
        "settings": {},
        "input": {"link": blinked["refs"][0]["link"], "from": 0, "len": 6}
    });
    let (branged, _) = env.run_pages(
        None,
        "range",
        &brange_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(branged["state"], "done");
    assert_range_refs_contract(&branged, 1, BINARY_V1, BINARY_V1);

    // Direct version-mode deliverable (no pointer): pin v1 with hex hash, edit draft v2, fetch v1,
    // verify seat is denied, then archive v1 and verify Owner is denied without leaking.
    let dup1 = env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": null,
            "name": DIRECT_NAME,
            "media_type": "text/plain",
            "bytes": DIRECT_V1,
            "fork_from": null,
            "made_from": null
        }),
    );
    let dfile = dup1["file"].as_str().unwrap().to_string();
    let dkey = json!(pack_artifacts::file_key(id_from_hex(&dfile)));
    let dhash_hex: String = dup1["hash"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| format!("{:02x}", b.as_u64().unwrap()))
        .collect();
    let dlink_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": dfile,
        "revision": 1,
        "settings": {},
        "input": {"artifact": dkey, "version": 1, "hash": dhash_hex}
    });
    let (dlinked, _) = env.run_pages(None, "link", &dlink_frame, ControlReply::Revision(json!(1)));
    assert_eq!(dlinked["state"], "done");
    assert_link_refs_contract(&dlinked, DIRECT_NAME, DIRECT_V1);
    let dlink = dlinked["refs"][0]["link"].as_str().unwrap().to_string();
    env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": dfile,
            "name": DIRECT_NAME,
            "media_type": "text/plain",
            "bytes": DIRECT_V2,
            "fork_from": null,
            "made_from": null
        }),
    );
    let drange_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": dfile,
        "revision": 1,
        "settings": {},
        "input": {"link": dlink, "from": 7, "len": 9}
    });
    let (dranged, _) = env.run_pages(
        None,
        "range",
        &drange_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(dranged["state"], "done");
    assert_range_refs_contract(&dranged, 1, b"DIRECT_V1", DIRECT_V1);

    let (dseat_denied, _) = env.run_pages(
        Some(ben),
        "range",
        &drange_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(dseat_denied["state"], "refused");
    assert!(!dseat_denied.to_string().contains(DIRECT_NAME));
    assert!(!dseat_denied.to_string().contains("DIRECT_V1"));

    env.owner_call(
        env.world,
        "artifacts.version.archive",
        json!({"file": dfile, "version": 1}),
    );
    let (drevoked, _) = env.run_pages(
        None,
        "range",
        &drange_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(drevoked["state"], "refused");
    let drevoked_text = drevoked.to_string();
    assert!(!drevoked_text.contains(DIRECT_NAME));
    assert!(!drevoked_text.contains("DIRECT_V1"));

    // Seat-level link on Owner-uploaded unpublished artifact: pin v1 as ben, edit draft to v2,
    // fetch v1 range even with revision=2 (edited draft head), Owner can read, third seat denied.
    let sup1 = env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": null,
            "name": "CANARY_SEAT_DELIVERABLE.txt",
            "media_type": "text/plain",
            "bytes": b"SEAT_PINNED_V1_CONTENT",
            "fork_from": null,
            "made_from": null
        }),
    );
    let sfile = sup1["file"].as_str().unwrap().to_string();
    let skey = json!(pack_artifacts::file_key(id_from_hex(&sfile)));
    let slink_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": ben.person,
        "phase": "read",
        "source": sfile,
        "revision": 1,
        "settings": {},
        "input": {"artifact": skey, "version": 1, "hash": sup1["hash"]}
    });
    let (slinked, _) = env.run_pages(
        Some(ben),
        "link",
        &slink_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(slinked["state"], "done", "seat link failed: {slinked}");
    let slink = slinked["refs"][0]["link"].as_str().unwrap().to_string();

    env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": sfile,
            "name": "CANARY_SEAT_DELIVERABLE.txt",
            "media_type": "text/plain",
            "bytes": b"SEAT_EDITED_V2_DRAFT",
            "fork_from": null,
            "made_from": null
        }),
    );
    let srange_v2rev = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": ben.person,
        "phase": "read",
        "source": sfile,
        "revision": 2,
        "settings": {},
        "input": {"link": slink, "from": 5, "len": 9}
    });
    let (sranged, _) = env.run_pages(
        Some(ben),
        "range",
        &srange_v2rev,
        ControlReply::Revision(json!(2)),
    );
    assert_eq!(sranged["state"], "done", "range with revision=2: {sranged}");
    assert_range_refs_contract(&sranged, 1, b"PINNED_V1", b"SEAT_PINNED_V1_CONTENT");

    let (sranged_owner, _) = env.run_pages(
        None,
        "range",
        &srange_v2rev,
        ControlReply::Revision(json!(2)),
    );
    assert_eq!(sranged_owner["state"], "done");
    assert_range_refs_contract(&sranged_owner, 1, b"PINNED_V1", b"SEAT_PINNED_V1_CONTENT");

    // Third seat cannot read ben's private deliverable link.
    let (sother_denied, _) = env.run_pages(
        Some(idle_seat),
        "range",
        &srange_v2rev,
        ControlReply::Revision(json!(2)),
    );
    assert_eq!(sother_denied["state"], "refused");
    assert!(
        !sother_denied
            .to_string()
            .contains("CANARY_SEAT_DELIVERABLE.txt")
    );
    assert!(!sother_denied.to_string().contains("PINNED_V1"));

    // Pointer-mode deliverable revoked via artifacts.version.archive(v1) is also denied.
    let aup1 = env.owner_call(
        env.world,
        "artifacts.upload",
        json!({
            "file": null,
            "name": "CANARY_ARCHIVED_PTR.txt",
            "media_type": "text/plain",
            "bytes": b"ARCHIVED_PTR_V1_DATA",
            "fork_from": null,
            "made_from": null
        }),
    );
    let afile = aup1["file"].as_str().unwrap().to_string();
    let akey = json!(pack_artifacts::file_key(id_from_hex(&afile)));
    env.owner_call(
        env.world,
        "artifacts.publish",
        json!({
            "artifact": akey,
            "version": 1,
            "pointer": "Published",
            "tier": "Private"
        }),
    );
    let alink_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": afile,
        "revision": 1,
        "settings": {},
        "input": {"artifact": akey, "version": 1, "hash": aup1["hash"]}
    });
    let (alinked, _) = env.run_pages(None, "link", &alink_frame, ControlReply::Revision(json!(1)));
    assert_eq!(alinked["state"], "done");
    env.owner_call(
        env.world,
        "artifacts.version.archive",
        json!({"file": afile, "version": 1}),
    );
    let arange_frame = json!({
        "vault": env.vault_id,
        "place": env.world,
        "room": focus_room,
        "lead": env.owner_id,
        "phase": "read",
        "source": afile,
        "revision": 1,
        "settings": {},
        "input": {"link": alinked["refs"][0]["link"], "from": 0, "len": 8}
    });
    let (arevoked, _) = env.run_pages(
        None,
        "range",
        &arange_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(arevoked["state"], "refused");
    assert!(!arevoked.to_string().contains("CANARY_ARCHIVED_PTR.txt"));
    assert!(!arevoked.to_string().contains("ARCHIVED_PTR_V1"));
}

#[test]
fn kit_piece() {
    let world = Place::whole_world(id_of("world"));
    let mut v = Vault::open(build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    v.install(&pack_tasks::declaration());
    v.install(&pack_artifacts::declaration());
    v.install(&pack_vault_views::declaration());
    v.install(&pack_gpu_jobs::declaration());
    v.never_ask_for_reversible_work();

    let report = v.host().gate().open_report().unwrap();
    let vault_id = report.vault.expect("vault id").0.to_hex();
    let owner_id = v.host().gate().first_person().unwrap().0;

    let ben = enroll_seat(&mut v, world, "ben", PersonKind::Human);
    let idle_seat = enroll_seat(&mut v, world, "idle", PersonKind::Human);
    let busy_peer = enroll_seat(&mut v, world, "busy", PersonKind::Human);
    let waiting_peer = enroll_seat(&mut v, world, "waiting", PersonKind::Human);
    let stale_peer = enroll_seat(&mut v, world, "stale", PersonKind::Human);
    let blocked_peer = enroll_seat(&mut v, world, "blocked", PersonKind::Human);
    let secret_peer = enroll_seat(&mut v, world, SECRET_PEER_LABEL, PersonKind::Agent);
    let temp_seat = enroll_seat(&mut v, world, "temp-revoked", PersonKind::Agent);
    let narrow_seat = enroll_seat_at(
        &mut v,
        world,
        sub_place(world, "focus"),
        "narrow-focus",
        PersonKind::Human,
    );
    v.close();

    let owner_door = v.machine.folder().join("owner.door");
    let seats_door = v.machine.folder().join("seats.door");
    let env = Env {
        machine: v.machine,
        vault_id,
        owner_id,
        world,
        owner_door: owner_door.clone(),
        seats_door: seats_door.clone(),
        program: program_path(),
        script: script_path(),
    };

    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = env.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![
                pack_notes::forms,
                pack_talk::forms,
                pack_tasks::forms,
                pack_artifacts::forms,
                pack_vault_views::forms,
                pack_gpu_jobs::forms,
            ];
            proofs_host::open(opening)
                .serve_with_seats(&owner_door, Some(&seats_door))
                .unwrap();
        });

        let wait_start = Instant::now();
        while UnixStream::connect(&owner_door).is_err() || UnixStream::connect(&seats_door).is_err()
        {
            assert!(!server.is_finished() && wait_start.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&owner_door);

        env.owner_call(
            world,
            "notes.kind.register",
            json!({
                "kind": "plan",
                "name": "Plan",
                "level": "vault",
                "extraction": "allowed",
                "retention": "durable",
                "archive_after_days": null
            }),
        );

        let p_focus = sub_place(world, "focus");
        let p_busy = sub_place(world, "busy");
        let p_waiting = sub_place(world, "waiting");
        let p_stale = sub_place(world, "stale");
        let p_blocked = sub_place(world, "blocked");
        let p_secret = sub_place(world, "secret");

        let r_focus = env.make_room(
            p_focus,
            &[
                ben.person,
                idle_seat.person,
                temp_seat.person,
                narrow_seat.person,
            ],
        );
        let r_busy = env.make_room(p_busy, &[ben.person, busy_peer.person]);
        let r_waiting = env.make_room(p_waiting, &[ben.person, waiting_peer.person]);
        let r_stale = env.make_room(p_stale, &[ben.person, stale_peer.person]);
        let r_blocked = env.make_room(p_blocked, &[ben.person, blocked_peer.person]);
        let r_secret = env.make_room(p_secret, &[secret_peer.person]);

        // Stale peer starts work at early clock time, then clock advances 25 hours.
        let stale_task = env.create_task(p_stale, "migrate old index", true);
        env.seat_call(
            &stale_peer,
            p_stale,
            "tasks.take",
            json!({"task": stale_task}),
        );
        env.post_turn(
            Some(&stale_peer),
            p_stale,
            &r_stale,
            "started stale migration",
            &[],
            "Complete",
        );

        env.machine.later(25 * HOUR_MS);

        // Busy peer holds open task and incomplete turn.
        let busy_task = env.create_task(p_busy, "compile release bundle", true);
        env.seat_call(&busy_peer, p_busy, "tasks.take", json!({"task": busy_task}));
        env.post_turn(
            Some(&busy_peer),
            p_busy,
            &r_busy,
            "compiling bundle now",
            &[],
            "Incomplete",
        );

        // Waiting peer posts an open ask addressed to Owner and has an assigned task.
        let waiting_task = env.create_task(p_waiting, "await signoff", false);
        env.owner_call(
            p_waiting,
            "tasks.assign",
            json!({"task": waiting_task, "to": waiting_peer.person}),
        );
        env.post_turn(
            Some(&waiting_peer),
            p_waiting,
            &r_waiting,
            "need owner signoff on rollout",
            &[owner_id],
            "Complete",
        );

        // Blocked peer holds a task reported blocked on a dependency.
        let dep_task = env.create_task(p_blocked, "upstream prerequisite", false);
        let blocked_task = env.create_task(p_blocked, "ship blocked adapter", true);
        env.seat_call(
            &blocked_peer,
            p_blocked,
            "tasks.take",
            json!({"task": blocked_task}),
        );
        env.seat_call(
            &blocked_peer,
            p_blocked,
            "tasks.report",
            json!({
                "task": blocked_task,
                "text": "blocked on upstream prerequisite",
                "blocked_on": [dep_task]
            }),
        );

        // Secret room (Owner + SecretPeer only; Ben is NOT on roster).
        env.post_turn(
            None,
            p_secret,
            &r_secret,
            SECRET_ROOM_CANARY,
            &[],
            "Complete",
        );

        // Standing notes: status source, shared plan, usage note, Owner-private note, overrides.
        let (source_note, source_pin, _) = env.create_note(
            world,
            "observation",
            "Status Source",
            "desk status source note",
            &["status"],
            None,
        );
        let (shared_note, _, _) = env.create_note(
            world,
            "plan",
            "Shared Roadmap",
            SHARED_PLAN_CANARY,
            &["roadmap"],
            None,
        );
        env.create_note(
            world,
            "observation",
            "Account Usage",
            "monthly token quota nominal",
            &["usage:meter:pin"],
            None,
        );
        let (private_note, private_pin, _) = env.create_note(
            world,
            "diary",
            "Owner Private Strategy",
            OWNER_NOTE_CANARY,
            &["private"],
            Some("writer_only"),
        );

        let shared_entity_key = json!(pack_artifacts::file_key(id_from_hex(&shared_note)));
        env.owner_call(
            world,
            "views.activity.add",
            json!({
                "about": shared_entity_key,
                "what": "notes.note_written",
                "event": id_of("activity-event-1"),
                "line": "shared roadmap updated",
                "concerns": []
            }),
        );

        // Scoped override note on focus room carrying forged future body clocks + paused label.
        let (override_note, override_pin, override_server_ms) = env.create_note(
            p_focus,
            "observation",
            "Focus Override",
            "timestamp: 9999999999999\nupdated_at: 9999999999999\nas_of_ms: 9999999999999\n\
             label: paused\nline: paused pending vendor key\nnext: resume once vendor key arrives",
            &["override"],
            None,
        );

        // JSON override variant (tests JSON override parsing + forged future clock rejection).
        let (json_override_note, json_override_pin, json_override_ms) = env.create_note(
            p_focus,
            "observation",
            "Focus JSON Override",
            &json!({
                "status": "paused",
                "reason": "json pause awaiting key",
                "as_of_ms": 9_999_999_999_999_u64
            })
            .to_string(),
            &["override"],
            None,
        );

        let all_candidates = vec![
            r_waiting.clone(),
            r_secret.clone(),
            r_stale.clone(),
            r_focus.clone(),
            r_blocked.clone(),
            r_busy.clone(),
        ];
        let owner_frame = json!({
            "vault": env.vault_id,
            "place": world,
            "room": r_focus,
            "lead": owner_id,
            "phase": "read",
            "source": source_note,
            "revision": source_pin,
            "settings": {"desk": {"stale_hours": 24}},
            "input": {
                "rooms": all_candidates,
                "override": {"note": override_note, "pin": override_pin},
                "pages": ["Owner Private Strategy", "missing-playbook"]
            }
        });

        // 1. Control handshake, launch env, phase, op, vault, source/revision & error checks.
        check_control_and_env(&env, &owner_frame, &source_note);

        // 2. Owner status read: 5 peer states + secret room + override + directory + absent page.
        let (owner_out, go_status) = env.run_pages(
            None,
            "status",
            &owner_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(go_status, format!("go {source_note}\n"));
        assert_eq!(owner_out["state"], "done", "owner status: {owner_out}");
        assert_no_raw_or_public_links(&owner_out);
        assert_status_refs_contract(&owner_out);

        // Idempotence: repeated read yields identical refs even after the live clock ticks.
        env.machine.later(5_000);
        let (owner_out_again, _) = env.run_pages(
            None,
            "status",
            &owner_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(owner_out["refs"], owner_out_again["refs"]);
        assert_eq!(
            read_view(&owner_out)["phone_line"],
            read_view(&owner_out_again)["phone_line"]
        );

        // `talk.read.last_activity` numeric ms stamp appears in status refs for active rooms.
        let la_busy = env.owner_call(
            p_busy,
            "talk.read.last_activity",
            json!({"rooms": [r_busy]}),
        );
        let busy_act = la_busy["rooms"][0]["last_activity_at"]
            .as_u64()
            .expect("busy last_activity_at");
        assert!(
            owner_out["refs"]
                .to_string()
                .contains(&busy_act.to_string()),
            "last_activity_at must appear in status refs"
        );
        assert_eq!(
            lane_by_room(&owner_out, &r_busy)["last_activity_at"],
            json!(busy_act)
        );
        assert_eq!(
            lane_by_room(&owner_out, &r_focus)["last_activity_at"],
            Value::Null
        );

        let owner_rooms = lane_rooms(&owner_out);
        assert_eq!(
            owner_rooms.len(),
            6,
            "owner sees all 6 rooms: {owner_rooms:?}"
        );
        assert_eq!(owner_rooms[0], r_blocked, "blocked room must sort first");
        let mut rest_sorted = owner_rooms[1..].to_vec();
        rest_sorted.sort();
        assert_eq!(
            &owner_rooms[1..],
            rest_sorted.as_slice(),
            "non-blocked rooms sort by stable lane id"
        );

        let focus_lane = lane_by_room(&owner_out, &r_focus);
        assert_eq!(
            focus_lane["status"], "idle",
            "paused is a label, not status"
        );
        assert_eq!(focus_lane["label"], "paused");
        assert_eq!(focus_lane["paused"], true);
        assert_eq!(focus_lane["override_line"], "paused pending vendor key");
        assert_eq!(focus_lane["override_written_ms"], override_server_ms);
        assert_eq!(focus_lane["override_stamp_ms"], override_server_ms);
        assert!(focus_lane["override_stamp_ms"].as_u64().unwrap() < 9_999_999_999_999);
        assert!(
            focus_lane["roster"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["who"] == json!(idle_seat.person) && m["idle"] == true),
            "idle roster member must be included: {focus_lane}"
        );

        // Verify JSON override body works and ignores forged future stamp.
        let mut json_ov_frame = owner_frame.clone();
        json_ov_frame["input"]["override"] =
            json!({"note": json_override_note, "pin": json_override_pin});
        let (json_ov_out, _) = env.run_pages(
            None,
            "status",
            &json_ov_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_status_refs_contract(&json_ov_out);
        let json_focus = lane_by_room(&json_ov_out, &r_focus);
        assert_eq!(json_focus["status"], "idle");
        assert_eq!(json_focus["label"], "paused");
        assert_eq!(json_focus["override_line"], "json pause awaiting key");
        assert_eq!(json_focus["override_written_ms"], json_override_ms);
        assert_eq!(json_focus["override_stamp_ms"], json_override_ms);

        // Override-body status: "blocked" marks the lane blocked, sorts it first, exposes server
        // written stamp + line, and never leaks forged body clock values.
        let (blk_ov_note, blk_ov_pin, blk_ov_written) = env.create_note(
            p_focus,
            "observation",
            "Focus Blocked Override",
            &json!({
                "room": r_focus,
                "who": "ben",
                "status": "blocked",
                "line": "blocked by vendor outage",
                "blocks": ["vendor outage"],
                "next": "escalate vendor",
                "at": 9_999_999_999_991_u64,
                "updated_at": 9_999_999_999_992_u64,
                "timestamp": 9_999_999_999_993_u64,
                "last_activity_at": 9_999_999_999_994_u64
            })
            .to_string(),
            &["override"],
            None,
        );
        let mut blk_ov_frame = owner_frame.clone();
        blk_ov_frame["input"]["override"] = json!({"note": blk_ov_note, "pin": blk_ov_pin});
        let (blk_ov_out, _) = env.run_pages(
            None,
            "status",
            &blk_ov_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_status_refs_contract(&blk_ov_out);
        let blk_rooms = lane_rooms(&blk_ov_out);
        let mut expected_blk_pair = vec![r_blocked.as_str(), r_focus.as_str()];
        expected_blk_pair.sort();
        assert_eq!(
            &blk_rooms[0..2],
            expected_blk_pair.as_slice(),
            "blocked override lane must sort before non-blocked lanes"
        );
        let blk_focus = lane_by_room(&blk_ov_out, &r_focus);
        assert_eq!(blk_focus["status"], "blocked");
        let blk_refs_text = blk_ov_out["refs"].to_string();
        assert!(blk_refs_text.contains("blocked by vendor outage"));
        assert!(blk_refs_text.contains(&blk_ov_written.to_string()));
        for forged in [
            "9999999999991",
            "9999999999992",
            "9999999999993",
            "9999999999994",
        ] {
            assert!(
                !blk_ov_out.to_string().contains(forged),
                "leaked forged body clock {forged}"
            );
        }

        assert_eq!(lane_by_room(&owner_out, &r_busy)["status"], "busy");
        assert_eq!(lane_by_room(&owner_out, &r_waiting)["status"], "waiting");
        assert_eq!(lane_by_room(&owner_out, &r_stale)["status"], "stale");
        assert_eq!(lane_by_room(&owner_out, &r_stale)["stale"], true);
        assert_eq!(lane_by_room(&owner_out, &r_blocked)["status"], "blocked");
        assert!(
            !lane_by_room(&owner_out, &r_blocked)["blocks"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        // All four views, the scoped assistant surface and the directory sit in the focus lane.
        let owner_read = read_view(&owner_out);
        assert_eq!(owner_read["lead"], json!(owner_id));
        assert_eq!(lane_by_room(&owner_out, &r_focus)["read"], *owner_read);
        assert!(!owner_read["phone_line"].as_str().unwrap().contains('\n'));
        assert!(
            owner_read["opening_summary"]
                .as_str()
                .unwrap()
                .contains(&r_blocked)
        );
        assert!(
            owner_read["private_page"]
                .as_str()
                .unwrap()
                .contains("# Status")
        );
        assert_eq!(
            owner_read["surface"]["phone_line"],
            owner_read["phone_line"]
        );
        assert_eq!(
            owner_read["surface"]["opening_summary"],
            owner_read["opening_summary"]
        );
        assert_eq!(
            owner_read["surface"]["private_page"],
            owner_read["private_page"]
        );
        assert!(
            !owner_read["directory"]["tools"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            !owner_read["directory"]["owners"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(owner_read["directory"]["fleet"]["label"], "present");
        assert_eq!(owner_read["directory"]["usage"]["label"], "present");
        assert_eq!(owner_read["directory"]["jobs"]["label"], "present");
        assert_eq!(owner_read["directory"]["review"]["label"], "present");

        assert_eq!(
            page_entry(&owner_out, "Owner Private Strategy")["label"],
            "present"
        );
        assert_eq!(
            page_entry(&owner_out, "missing-playbook")["label"],
            "absent"
        );
        assert!(
            owner_read["private_page"]
                .as_str()
                .unwrap()
                .contains("missing-playbook: absent")
        );

        // 3. Stale threshold comes from frame settings (48 -> not stale, 0 -> immediately stale).
        let mut frame_48h = owner_frame.clone();
        frame_48h["settings"] = json!({"desk": {"stale_hours": 48}});
        let (out_48h, _) = env.run_pages(
            None,
            "status",
            &frame_48h,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(lane_by_room(&out_48h, &r_stale)["stale"], false);
        assert_eq!(lane_by_room(&out_48h, &r_stale)["status"], "busy");

        let mut frame_0h = owner_frame.clone();
        frame_0h["settings"] = json!({"desk": {"stale_hours": 0}});
        let (out_0h, _) = env.run_pages(
            None,
            "status",
            &frame_0h,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(lane_by_room(&out_0h, &r_busy)["stale"], true);
        assert_eq!(lane_by_room(&out_0h, &r_busy)["status"], "stale");

        // 4. Narrower seat (Ben) vs Owner: list, page, and hook never leak or reorder.
        let ben_frame_with_secret = json!({
            "vault": env.vault_id,
            "place": world,
            "room": r_focus,
            "lead": ben.person,
            "phase": "read",
            "source": source_note,
            "revision": source_pin,
            "settings": {"desk": {"stale_hours": 24}},
            "input": {
                "rooms": all_candidates,
                "override": {"note": private_note, "pin": private_pin},
                "pages": ["Owner Private Strategy", "missing-playbook"]
            }
        });
        let ben_frame_without_secret = json!({
            "vault": env.vault_id,
            "place": world,
            "room": r_focus,
            "lead": ben.person,
            "phase": "read",
            "source": source_note,
            "revision": source_pin,
            "settings": {"desk": {"stale_hours": 24}},
            "input": {
                "rooms": [r_busy, r_focus, r_stale, r_blocked, r_waiting],
                "pages": ["Owner Private Strategy", "missing-playbook"]
            }
        });
        let (ben_with, _) = env.run_pages(
            Some(&ben),
            "status",
            &ben_frame_with_secret,
            ControlReply::Revision(json!(source_pin)),
        );
        let (ben_without, _) = env.run_pages(
            Some(&ben),
            "status",
            &ben_frame_without_secret,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(ben_with["state"], "done", "ben status: {ben_with}");
        assert_no_raw_or_public_links(&ben_with);
        assert_status_refs_contract(&ben_with);
        assert_status_refs_contract(&ben_without);

        let ben_rooms_a = lane_rooms(&ben_with);
        let ben_rooms_b = lane_rooms(&ben_without);
        assert_eq!(ben_rooms_a.len(), 5, "ben must not see secret room");
        assert_eq!(ben_rooms_a, ben_rooms_b, "hidden room must not reorder");
        assert_eq!(ben_rooms_a[0], r_blocked);
        assert!(!ben_rooms_a.contains(&r_secret.as_str()));

        let ben_text = ben_with.to_string();
        assert!(!ben_text.contains(&r_secret));
        assert!(!ben_text.contains(SECRET_ROOM_CANARY));
        assert!(!ben_text.contains(OWNER_NOTE_CANARY));
        assert!(
            !ben_text.contains(SECRET_PEER_LABEL),
            "ben leaked hidden peer label: {ben_text}"
        );
        assert!(
            !ben_text.contains(&secret_peer.person.to_hex()),
            "ben leaked hidden peer id"
        );
        assert_eq!(
            page_entry(&ben_with, "Owner Private Strategy")["label"],
            "absent"
        );
        assert_eq!(page_entry(&ben_with, "missing-playbook")["label"], "absent");

        // Ben cannot use an invisible focus room or an Owner writer-only source note.
        let mut ben_secret_focus = ben_frame_without_secret.clone();
        ben_secret_focus["room"] = json!(r_secret);
        let (ben_bad_room, _) = env.run_pages(
            Some(&ben),
            "status",
            &ben_secret_focus,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(ben_bad_room["state"], "refused");

        let mut ben_private_src = ben_frame_without_secret.clone();
        ben_private_src["source"] = json!(private_note);
        ben_private_src["revision"] = json!(private_pin);
        let (ben_bad_src, _) = env.run_pages(
            Some(&ben),
            "status",
            &ben_private_src,
            ControlReply::Revision(json!(private_pin)),
        );
        assert_eq!(ben_bad_src["state"], "refused");
        assert!(!ben_bad_src.to_string().contains(OWNER_NOTE_CANARY));

        // Revoked seat grant is refused immediately.
        let grants = env.owner_call(world, "grant.show", Value::Null);
        let temp_grant = grants["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pair| pair[0]["holder"]["id"] == json!(temp_seat.person))
            .expect("temp_seat grant");
        env.owner_call(
            world,
            "grant.take_back",
            json!({"grant": temp_grant[0]["id"]}),
        );
        let mut temp_frame = ben_frame_without_secret.clone();
        temp_frame["lead"] = json!(temp_seat.person);
        let (revoked_seat_out, _) = env.run_pages(
            Some(&temp_seat),
            "status",
            &temp_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_eq!(revoked_seat_out["state"], "refused");

        // 5. Forged future body time on override cannot prevent staleness or beat newer real work.
        env.machine.later(25 * HOUR_MS);
        let (stale_override, _) = env.run_pages(
            None,
            "status",
            &owner_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        let stale_focus = lane_by_room(&stale_override, &r_focus);
        assert_eq!(
            stale_focus["stale"], true,
            "forged future clock must not stop stale"
        );
        assert_eq!(stale_focus["status"], "stale");
        assert_eq!(stale_focus["override_stamp_ms"], override_server_ms);

        // Newer real work supersedes the older override using server stamps only.
        let resumed_turn = env.post_turn(
            Some(&idle_seat),
            p_focus,
            &r_focus,
            "resumed real work after override",
            &[],
            "Incomplete",
        );
        let resumed_head = resumed_turn["head"].as_str().expect("resumed head");
        let (after_work, _) = env.run_pages(
            None,
            "status",
            &owner_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        let resumed_focus = lane_by_room(&after_work, &r_focus);
        assert_eq!(resumed_focus["status"], "busy");
        assert_eq!(resumed_focus["override_active"], false);
        assert_eq!(resumed_focus["override_line"], Value::Null);

        // Completing the turn keeps focus room busy while its last_activity_at is inside
        // settings.desk.stale_hours (and becomes stale once the clock advances past stale_hours).
        env.post_turn_with_head(
            Some(&idle_seat),
            p_focus,
            &r_focus,
            Some(resumed_head),
            "finished focus work",
            &[],
            "Complete",
        );
        let (after_complete, _) = env.run_pages(
            None,
            "status",
            &owner_frame,
            ControlReply::Revision(json!(source_pin)),
        );
        assert_status_refs_contract(&after_complete);
        assert_eq!(lane_by_room(&after_complete, &r_focus)["status"], "busy");
        assert!(
            lane_by_room(&after_complete, &r_focus)["last_activity_at"].is_u64(),
            "completed turn still reports last_activity_at"
        );

        // Compare real `oneiron hook start` under Owner vs Ben (matches list & page scoping).
        let query = format!("{OWNER_NOTE_CANARY} {SHARED_PLAN_CANARY}");
        let owner_hook = env.hook_start(None, &r_focus, &query);
        let ben_hook = env.hook_start(Some(&ben), &r_focus, &query);
        assert!(
            owner_hook.contains("Owner Private Strategy"),
            "owner hook should see private strategy: {owner_hook}"
        );
        assert!(
            owner_hook.contains(SHARED_PLAN_CANARY),
            "owner hook should see shared plan: {owner_hook}"
        );
        assert!(
            ben_hook.contains("Shared Roadmap"),
            "ben hook should see shared roadmap: {ben_hook}"
        );
        assert!(
            !ben_hook.contains("Owner Private Strategy") && !ben_hook.contains(OWNER_NOTE_CANARY),
            "ben hook leaked owner private note: {ben_hook}"
        );
        assert!(
            !ben_hook.contains(SECRET_ROOM_CANARY),
            "ben hook leaked secret room: {ben_hook}"
        );

        // 6. Fixed-version private deliverable link, edit draft, range, revoke, and unknown denial.
        check_deliverables(&env, &ben, &narrow_seat, &idle_seat, p_secret, &r_focus);

        // 7. Minimal wire-contract stub check (exact launch env, minimal place, receipt-less
        // `{answer, output}`, room-scoped `relationship: {"One": world}`, and all negative paths).
        check_minimal_stub_wire_contract(&env.script, env.machine.folder());
    });
}

fn run_stub_pages(
    script: &Path,
    stub: &Path,
    as_value: &str,
    op: &str,
    frame: &Value,
    control: ControlReply,
) -> (Value, String, String) {
    let (peer, child_end) = UnixStream::pair().expect("control socketpair");
    let mut cmd = Command::new("python3");
    cmd.current_dir("/")
        .args(["-I", script.to_str().unwrap(), op])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/tmp")
        .env("ONEIRON_PROGRAM", stub)
        .env("ONEIRON_DOOR", "/tmp/stub-door.sock")
        .env("ONEIRON_AS", as_value)
        .env("ONEIRON_CONTROL_FD", "2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(OwnedFd::from(child_end)));
    let mut child = cmd.spawn().expect("spawn stub pages.py");
    drop(cmd);
    let peer_handle = thread::spawn(move || {
        let mut reader = BufReader::new(peer.try_clone().expect("clone peer"));
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        let mut writer = peer;
        if !line.is_empty() {
            match control {
                ControlReply::Revision(rev) => {
                    let _ = writeln!(writer, "{rev}");
                    let _ = writer.flush();
                }
                ControlReply::Stop => {
                    let _ = writeln!(writer, "stop");
                    let _ = writer.flush();
                }
                ControlReply::Unreadable(bad) => {
                    let _ = writeln!(writer, "{bad}");
                    let _ = writer.flush();
                }
                ControlReply::Close => {}
            }
        }
        let _ = writer.shutdown(Shutdown::Write);
        line
    });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(frame).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let go_line = peer_handle.join().unwrap();
    assert!(
        output.status.success(),
        "stub {op} exited {:?}",
        output.status
    );
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stub {op} stdout not JSON ({e}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    assert_valid_wire_envelope(&parsed);
    (parsed, go_line, stderr)
}

fn check_minimal_stub_wire_contract(script: &Path, folder: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let stub_path = folder.join("minimal_door_stub.py");
    let state_path = folder.join("minimal_door_state.json");
    let file_id = id_of("stub-deliverable").to_hex();
    let key_bytes: Vec<u8> = (0..file_id.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&file_id[i..i + 2], 16).unwrap())
        .collect();
    let v1_bytes = b"STUB_PINNED_V1_WHOLE_BODY_PAYLOAD";
    let v2_bytes = b"STUB_EDITED_V2_DRAFT_BODY_PAYLOAD";
    let v1_hash: Vec<u8> = (0u8..32u8).collect();
    let v2_hash: Vec<u8> = (100u8..132u8).collect();
    let world_id = "world-minimal-001";
    let r_idle = "room-a-idle";
    let r_busy = "room-b-busy";
    let r_blk = "room-z-blocked";
    let r_hidden = "room-hidden-secret";
    let src_note = "note-source-001";
    let src_pin = "pin-source-001";
    let ov_note = "note-override-001";
    let ov_pin = "pin-override-001";
    let written_stamp: u64 = 1_700_000_010_000;
    let busy_stamp: u64 = 1_700_000_020_000;
    let hidden_stamp: u64 = 1_700_000_099_999;

    let state = json!({
        "world": world_id,
        "revoked": false,
        "rooms": [r_idle, r_busy, r_blk],
        "activity": {
            r_idle: null,
            r_busy: busy_stamp,
            r_blk: null,
            r_hidden: hidden_stamp
        },
        "notes": {
            src_note: {
                "note": {
                    "note": src_note,
                    "pin": src_pin,
                    "writer": "lead-1",
                    "written": 1_700_000_000_000_u64
                },
                "text": "status source"
            },
            ov_note: {
                "note": {
                    "note": ov_note,
                    "pin": ov_pin,
                    "writer": "lead-1",
                    "written": written_stamp
                },
                "text": json!({
                    "room": r_blk,
                    "who": "alice",
                    "status": "blocked",
                    "line": "override blocked line",
                    "blocks": ["waiting on signoff"],
                    "next": "ping reviewer",
                    "at": 9_900_000_000_001_u64,
                    "updated_at": 9_900_000_000_002_u64,
                    "timestamp": 9_900_000_000_003_u64,
                    "last_activity_at": 9_900_000_000_004_u64
                }).to_string()
            }
        },
        "file_id": file_id,
        "key": key_bytes,
        "v1": v1_bytes.to_vec(),
        "v2": v2_bytes.to_vec(),
        "v1_hash": v1_hash,
        "v2_hash": v2_hash
    });
    std::fs::write(&state_path, state.to_string()).unwrap();

    let stub_src = format!(
        r#"#!/usr/bin/env python3
import json, sys

STATE = json.loads(open({state_file:?}).read())
argv = sys.argv[1:]
as_val = ""
if len(argv) >= 2 and argv[0] == "--as":
    as_val = argv[1]
    argv = argv[2:]
if len(argv) < 5 or argv[0] != "call" or argv[2] != "--place" or argv[4] != "--args-stdin":
    sys.exit(2)
verb = argv[1]
place = json.loads(argv[3])
args = json.loads(sys.stdin.read())
world = STATE["world"]
room_place = {{"world": world, "relationship": {{"One": world}}}}
frame_place = {{"world": world, "relationship": "Whole"}}

def ok(out):
    print(json.dumps({{"answer": "done", "output": out}}))
    sys.exit(0)

def deny():
    print(json.dumps({{"answer": "refused", "output": None}}))
    sys.exit(0)

if verb == "scope.read_rooms" and args is None and place == frame_place:
    ok([{{"room": r}} for r in STATE["rooms"]])
if verb == "notes.brief.view" and place == room_place:
    nid = (args or {{}}).get("note")
    if nid in STATE["notes"]:
        ok(STATE["notes"][nid])
    deny()
if verb == "talk.read.last_activity" and place == room_place:
    rooms = (args or {{}}).get("rooms") or []
    out = [{{"last_activity_at": STATE["activity"].get(r)}} for r in rooms]
    ok({{"rooms": out}})
if verb == "artifacts.read" and place == frame_place:
    if STATE["revoked"] or as_val == "revoked-seat":
        deny()
    art = (args or {{}}).get("artifact") or {{}}
    if art.get("table") != "memory.entity" or art.get("key") != STATE["key"]:
        deny()
    ver = args.get("version")
    blob = STATE["v1"] if ver == 1 else (STATE["v2"] if ver == 2 else None)
    if blob is None:
        deny()
    start = args.get("from", 0)
    length = args.get("len", len(blob))
    if start > len(blob):
        deny()
    end = len(blob) if length is None else start + length
    ok({{"bytes": blob[start:end]}})
deny()
"#,
        state_file = state_path.to_str().unwrap()
    );
    std::fs::write(&stub_path, stub_src).unwrap();
    let mut perms = std::fs::metadata(&stub_path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&stub_path, perms).unwrap();

    let min_place = json!({"world": world_id, "relationship": "Whole"});
    let st_frame = json!({
        "vault": "vault-minimal-001",
        "place": min_place,
        "room": r_idle,
        "lead": "lead-1",
        "phase": "read",
        "source": src_note,
        "revision": src_pin,
        "settings": {"desk": {"stale_hours": 24}},
        "input": {
            "rooms": [r_busy, r_hidden, r_blk, r_idle],
            "override": {"note": ov_note, "pin": ov_pin}
        }
    });

    // Control stop -> refused with empty refs.
    let (stopped, go_stop, _) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "status",
        &st_frame,
        ControlReply::Stop,
    );
    assert_eq!(go_stop, format!("go {src_note}\n"));
    assert_eq!(stopped["state"], "refused");
    assert_eq!(stopped["refs"], json!([]));

    // Status happy path + repeat determinism + blocked-first order + no leaked clocks/hidden room.
    let (st1, _, err1) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "status",
        &st_frame,
        ControlReply::Revision(json!(src_pin)),
    );
    let (st2, _, _) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "status",
        &st_frame,
        ControlReply::Revision(json!(src_pin)),
    );
    assert_eq!(st1["state"], "done", "stub status: {st1}");
    assert_eq!(
        st1["refs"], st2["refs"],
        "identical repeat frame must match"
    );
    assert_status_refs_contract(&st1);
    assert_eq!(lane_rooms(&st1), vec![r_blk, r_idle, r_busy]);
    assert_eq!(lane_by_room(&st1, r_blk)["status"], "blocked");
    assert_eq!(lane_by_room(&st1, r_idle)["status"], "idle");
    assert_eq!(lane_by_room(&st1, r_busy)["status"], "busy");
    let st_text = format!("{st1}{err1}");
    assert!(st1["refs"].to_string().contains("override blocked line"));
    assert!(st1["refs"].to_string().contains(&written_stamp.to_string()));
    assert!(st1["refs"].to_string().contains(&busy_stamp.to_string()));
    assert!(!st_text.contains(r_hidden));
    assert!(!st_text.contains(&hidden_stamp.to_string()));
    for forged in [
        "9900000000001",
        "9900000000002",
        "9900000000003",
        "9900000000004",
    ] {
        assert!(!st_text.contains(forged), "forged clock leaked: {forged}");
    }

    // Link + Range + Revoke against minimal stub (receipt-less {answer, output}).
    let art = json!({"table": "memory.entity", "key": key_bytes});
    let lk_frame = json!({
        "vault": "vault-minimal-001",
        "place": min_place,
        "room": r_idle,
        "lead": "lead-1",
        "phase": "read",
        "source": file_id,
        "revision": 1,
        "settings": {},
        "input": {"artifact": art, "version": 1, "hash": v1_hash}
    });
    let (lk_out, _, lk_err) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "link",
        &lk_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(lk_out["state"], "done", "stub link: {lk_out}");
    assert_no_raw_or_public_links(&lk_out);
    assert!(lk_err.is_empty());
    assert_link_refs_contract(&lk_out, "stub-deliverable.bin", v1_bytes);
    let link_val = lk_out["refs"][0]["link"].clone();

    let rg_frame = json!({
        "vault": "vault-minimal-001",
        "place": min_place,
        "room": r_idle,
        "lead": "lead-1",
        "phase": "read",
        "source": file_id,
        "revision": 1,
        "settings": {},
        "input": {"link": link_val, "from": 5, "len": 9}
    });
    let (rg_out, _, _) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "range",
        &rg_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(rg_out["state"], "done", "stub range: {rg_out}");
    assert_range_refs_contract(&rg_out, 1, b"PINNED_V1", v1_bytes);

    // Revoked access denies range cleanly without leaking bytes or name.
    let mut revoked_state: Value =
        serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
    revoked_state["revoked"] = json!(true);
    std::fs::write(&state_path, revoked_state.to_string()).unwrap();
    let (denied, _, den_err) = run_stub_pages(
        script,
        &stub_path,
        "owner-seat",
        "range",
        &rg_frame,
        ControlReply::Revision(json!(1)),
    );
    assert_eq!(denied["state"], "refused");
    assert_eq!(denied["refs"], json!([]));
    assert!(den_err.is_empty());
    let den_text = denied.to_string();
    assert!(!den_text.contains("PINNED_V1"));
    assert!(!den_text.contains("STUB_PINNED"));
    assert!(!den_text.contains("STUB_EDITED"));
}
