//! Installed clocks with concurrent rooms, leads and residents.
#[path = "../support/processes.rs"]
mod processes;

use crate::{clock_profile::profile, clock_profiles::plan};
use proofs_host::native::{Company, House, json_lines, plan_note, protected};
use proofs_host::program::{
    Seat, kit_env, output, program, script, text, wait_for, wait_within, with,
};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::Duration;
use tempfile::NamedTempFile;

// Allow two lane beats for an unaddressed turn to reach the decision fallback.
const QUIET: Duration = Duration::from_millis(8600);

struct Clock {
    child: Child,
    log: NamedTempFile,
}

impl Clock {
    fn spawn(command: &mut Command) -> Self {
        // A pipe can fill while the supervisor and its residents write concurrently.
        let log = NamedTempFile::new().unwrap();
        let child = command
            .stdout(Stdio::null())
            .stderr(log.reopen().unwrap())
            .spawn()
            .unwrap();
        Self { child, log }
    }

    fn stderr(&self) -> String {
        fs::read_to_string(self.log.path()).unwrap()
    }

    fn alive(&mut self) {
        if let Some(status) = self.child.try_wait().unwrap() {
            panic!("clock exited early ({status}): {}", self.stderr());
        }
    }

    fn stop(mut self) -> String {
        self.alive();
        assert!(
            Command::new("/bin/kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        let status = wait_for("clock shutdown", || self.child.try_wait().unwrap());
        let log = self.stderr();
        assert!(status.success(), "{status}: {log}");
        log
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        if self.child.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn events(stderr: &str) -> impl Iterator<Item = Value> + '_ {
    // The clock also logs plain diagnostic lines.
    stderr
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
}

fn no_lanes(h: &House) {
    let home = format!("HOME={}", h.file("home").display());
    wait_for("no lane outlives its set", || {
        let alive = processes::matching(&["clock-rooms"])
            .into_iter()
            .filter_map(|path| processes::read(path.join("environ")))
            .any(|env| env.split(|b| *b == 0).any(|v| v == home.as_bytes()));
        (!alive).then_some(())
    });
}

fn is_esrch(pid: i32) -> bool {
    assert!(pid > 0);
    // SAFETY: signal zero only probes whether this process exists.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

fn add(h: &House, room: &Company, seat: &Seat) {
    h.vault.owner_at(
        &room.place,
        "scope.add_to_room",
        json!({"room":room.room,"who":seat.id,"history":"Full","role":null}),
    );
}

fn resume(h: &House, place: &Value) {
    h.vault.owner_at(
        place,
        "notes.create",
        plan_note("resumed", "the Owner's word", &["wake-pause"]),
    );
}

fn room_at(h: &House, axis: &str, id: &Value, kind: Option<&str>) -> Company {
    let mut place = h.p.place.clone();
    place[axis] = json!({"One":id});
    let args = kind.map_or(
        Value::Null,
        |kind| json!({"kind":kind,"title":"the Owner and the lead"}),
    );
    let room = h.vault.owner_at(&place, "scope.make_room", args);
    let lane = Company {
        lead: h.p.lead.clone(),
        place,
        room,
    };
    for seat in [&lane.lead, &h.carrier] {
        add(h, &lane, seat);
    }
    resume(h, &lane.place);
    lane
}

fn limits(h: &House, per_hour: u64, additional: &[&Company]) {
    let limit =
        json!({"Map":{"gap_s":{"Int":1},"per_hour":{"Int":per_hour},"deadline_s":{"Int":120}}});
    let mut map = serde_json::Map::new();
    for room in std::iter::once(&h.p).chain(additional.iter().copied()) {
        let p = &room.place;
        let axis = |name: &str| p[name]["One"].as_str().unwrap_or("*");
        let world = text(&p["world"]);
        let key = if p == &h.p.place || p == &h.q.place {
            world.to_owned()
        } else {
            format!(
                "{world}:{}:{}:{}",
                axis("facet"),
                axis("relationship"),
                axis("project")
            )
        };
        map.insert(key, limit.clone());
    }
    h.vault.set("talk.wake.clock", json!({"Map":map}));
    h.control("resumed");
}

fn post(h: &House, seat: Option<&Seat>, room: &Company, words: &str, to: Option<&Seat>) -> String {
    let addressed = to.map_or_else(|| json!([]), |s| json!([{"Person":s.id}]));
    let args = h.vault.post_at(&room.place, &room.room, words, addressed);
    let turn = match seat {
        None => h.vault.owner_at(&room.place, "talk.turn.post", args),
        Some(seat) => output(h.vault.call_as(seat, &room.place, "talk.turn.post", args)),
    };
    text(&turn["turn"]).into()
}

fn answers(h: &House, room: &Company) -> usize {
    h.room(room)["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|turn| turn["row"]["author"] == room.lead.id && turn["end"] == "Complete")
        .count()
}

fn allow_house(seat: &Seat) {
    let made = seat.folder.with_added_extension("made");
    let original = fs::read_to_string(&made).unwrap();
    protected(&made, &format!("{original}harness_hold=house\n"));
}

#[test]
fn one_lead_answers_two_rooms_at_once_each_in_its_own_session() {
    let h = House::new();
    let second = room_at(&h, "relationship", &h.carrier.id, None);
    limits(&h, 10, &[&second]);
    let set = profile(
        &h,
        "profile",
        json!({"rooms":{"rooms":[{"room":second.room}]}}),
    );
    let nonce = plan(&h, "hold");
    let mut clock = Clock::spawn(&mut h.clock(&set));
    post(&h, None, &h.p, "first question", None);
    post(&h, None, &second, "second question", None);
    let starts = wait_within(Duration::from_secs(60), "both turns start", || {
        clock.alive();
        let starts = h.trace("start");
        (starts.len() == 2).then_some(starts)
    });
    assert!(h.trace("exit").is_empty(), "both turns run at once");
    for resume in [
        String::from("local-fixed"),
        format!("local-fixed-{}", &text(&second.room)[..16]),
    ] {
        assert!(
            starts
                .iter()
                .any(|s| s["argv"] == json!(["-p", "--resume", resume]) && s["nonce"] == nonce),
            "{starts:?}"
        );
    }
    fs::write(h.file("finish"), "").unwrap();
    wait_for("both answers", || {
        (answers(&h, &h.p) == 1 && answers(&h, &second) == 1).then_some(())
    });
    let log = clock.stop();
    assert!(log.contains("\"lane.started\""), "{log}");
    no_lanes(&h);
}

#[test]
fn a_gated_lane_wakes_on_its_name_and_on_the_owners_words_by_the_fallback() {
    let h = House::new();
    let peer = h.vault.seat("peer");
    h.vault.member_at(&peer, &h.p.place);
    add(&h, &h.p, &peer);
    h.limits(1, 10, 60);
    h.control("resumed");
    let gated = profile(&h, "gated", json!({"gate":"mentions","decide":{}}));
    plan(&h, "normal");
    let clock = Clock::spawn(&mut h.clock(&gated));
    post(&h, Some(&peer), &h.p, "chatter", None);
    sleep(QUIET);
    assert!(h.trace("start").is_empty());
    for (count, author, question, to) in [
        (1, None, "anyone?", None),
        (2, Some(&peer), "lead, look", Some(&h.p.lead)),
    ] {
        plan(&h, "normal");
        post(&h, author, &h.p, question, to);
        wait_for(question, || (answers(&h, &h.p) == count).then_some(()));
    }
    let log = clock.stop();
    assert!(
        log.contains("\"lane.decided\"") && log.contains("\"fallback\""),
        "{log}"
    );
}

fn reply_lane(h: &House) -> Company {
    let second = room_at(h, "relationship", &h.carrier.id, Some("direct"));
    limits(h, 20, &[&second]);
    second
}

fn thread_page(h: &House, room: &Company, root: &str) -> Value {
    h.vault.owner_at(
        &room.place,
        "talk.read.thread",
        json!({"room":room.room,"thread":root,"after":null,"rows":64}),
    )
}

fn ask_in(h: &House, root: &str, words: &str) -> String {
    let page = thread_page(h, &h.p, root);
    let head = page["turns"]
        .as_array()
        .unwrap()
        .last()
        .map_or(root, |t| text(&t["turn"]));
    let mut args = h.vault.post_at(&h.p.place, &h.p.room, words, json!([]));
    args["placing"]["thread"] = json!(root);
    args["placing"]["head"] = json!(head);
    text(&h.vault.owner("talk.turn.post", args)["turn"]).into()
}

// Whichever lane starts first owns the original journal.
fn lane_ends(h: &House) -> Vec<Value> {
    let world = h
        .file("home/.oneiron/clock")
        .join(text(&h.vault.status["vault"]))
        .join(text(&h.p.place["world"]));
    let mut events = h.events("end");
    if world.try_exists().unwrap() {
        for dir in fs::read_dir(world).unwrap() {
            let path = dir.unwrap().path();
            if path
                .file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b"lane-")
            {
                events.extend(
                    json_lines(&path.join("events.jsonl"))
                        .into_iter()
                        .filter(|e| e["kind"] == "end"),
                );
            }
        }
    }
    events
}
#[test]
fn owner_thread_posts_get_exact_thread_replies_and_two_threads_each_answer_own() {
    let h = House::new();
    let first = &h.p;
    let second = &reply_lane(&h);
    let set = profile(
        &h,
        "threads",
        json!({"rooms":{"rooms":[{"room":second.room,"reply_in_thread":true}]}}),
    );
    let a = post(&h, Some(&h.p.lead), first, "topic A", None);
    let b = post(&h, Some(&h.p.lead), first, "topic B", None);
    let nonce = plan(&h, "normal");
    let answered = |room: &Company, root: &str, asks: &[&str]| {
        let page = thread_page(&h, room, root);
        let replies: Vec<_> = page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["row"]["author"] == h.p.lead.id)
            .collect();
        assert_eq!(replies.len(), asks.len(), "{page}");
        for (reply, ask) in replies.iter().zip(asks) {
            let read = h.vault.owner_at(
                &room.place,
                "talk.read.turn",
                json!({"room":room.room, "turn":ask}),
            );
            let message = &read["turn"]["messages"][0]["message"];
            assert!(message.is_string());
            assert_eq!(reply["row"]["thread"], root);
            assert_eq!(reply["row"]["answers"], *message);
            assert_eq!(reply["end"], "Complete");
            assert!(reply["messages"].to_string().contains(&nonce));
        }
    };
    let first_ask = ask_in(&h, &a, "A alone");
    let clock = Clock::spawn(&mut h.clock(&set));
    wait_for("first thread reply verified", || {
        (!lane_ends(&h).is_empty()).then_some(())
    });
    clock.stop();
    answered(first, &a, &[&first_ask]);
    assert_eq!(answers(&h, first), 3, "only the two roots and one reply");

    // Both conversations are due before the clock takes either one.
    let again = ask_in(&h, &a, "A again");
    let in_b = ask_in(&h, &b, "B too");
    let trunk = post(&h, None, second, "start a thread here", None);
    let clock = Clock::spawn(&mut h.clock(&set));
    let ends = wait_for("four turns verified", || {
        let ends = lane_ends(&h);
        (ends.len() >= 4).then_some(ends)
    });
    clock.stop();
    assert!(
        ends.iter().all(|end| end["outcome"] == "complete"),
        "{ends:?}"
    );
    answered(first, &a, &[&first_ask, &again]);
    answered(first, &b, &[&in_b]);
    answered(second, &trunk, &[&trunk]);
    assert_eq!(answers(&h, first), 5);
    assert_eq!(answers(&h, second), 1);
    let mut seen: Vec<_> = h
        .trace("start")
        .into_iter()
        .map(|s| text(&s["env"]["ONEIRON_THREAD"]).to_owned())
        .collect();
    let mut expected = [a.clone(), a, b, trunk];
    seen.sort();
    expected.sort();
    assert_eq!(seen, expected);
}

#[test]
fn owner_stop_ends_running_turn_closes_with_stopped_and_leaves_other_room_and_next_post_live() {
    let h = House::new();
    let first = &h.p;
    let second = &reply_lane(&h);
    let peer = h.vault.seat("peer");
    h.vault.member_at(&peer, &h.p.place);
    // An inner post is also checked against the enclosing roster.
    for room in [first, second] {
        add(&h, room, &peer);
    }
    allow_house(&h.p.lead);
    let set = profile(
        &h,
        "stop",
        json!({"harness_hold":"house", "gate":"mentions", "rooms":{"rooms":[{"room":second.room}]}}),
    );
    h.plan("hold", |nonce| format!("finished {nonce}"));
    let root = post(&h, Some(&h.p.lead), first, "topic", None);
    ask_in(&h, &root, "hold A");
    post(&h, None, second, "hold B", None);
    let clock = Clock::spawn(&mut h.clock(&set));
    wait_for("both turns running", || {
        let ends = lane_ends(&h);
        assert!(
            ends.is_empty(),
            "ended before both harnesses held: {ends:?}"
        );
        (h.trace("mcp").len() == 2).then_some(())
    });
    let starts = h.trace("start");
    let a = starts
        .iter()
        .find(|s| s["env"]["ONEIRON_ROOM"] == h.p.room)
        .unwrap();
    let pid: i32 = text(&a["pid"]).parse().unwrap();
    let opening = thread_page(&h, first, &root)["turns"][1].take();
    assert_eq!(opening["end"], "Incomplete");
    assert!(
        opening["messages"]
            .to_string()
            .contains(text(&a["session"]))
    );
    post(&h, Some(&peer), first, "/stop", None);
    sleep(Duration::from_millis(1250));
    assert!(
        lane_ends(&h).is_empty() && !is_esrch(pid),
        "a peer stopped a turn"
    );
    post(&h, None, first, "/stop", None);
    let end = wait_within(Duration::from_secs(3), "Owner stop", || {
        lane_ends(&h)
            .into_iter()
            .find(|e| e["session"] == a["session"])
    });
    assert_eq!(end["outcome"], "stopped", "{end}");
    assert!(is_esrch(pid));
    let closed = thread_page(&h, first, &root);
    assert_eq!(closed["turns"].as_array().unwrap().len(), 2);
    let reply = &closed["turns"][1];
    assert_eq!(reply["turn"], opening["turn"]);
    assert_eq!(reply["end"], "Complete");
    assert!(reply["messages"].to_string().contains("Stopped."));
    wait_for("stop consumed", || {
        h.wake()["stop_turn"].is_null().then_some(())
    });
    assert_eq!(lane_ends(&h).len(), 1, "B is still running");
    fs::write(h.file("finish"), "").unwrap();
    wait_for("B completes normally", || {
        (answers(&h, second) == 1).then_some(())
    });
    h.plan("normal", |nonce| format!("next {nonce}"));
    post(&h, None, first, "next", Some(&h.p.lead));
    let ends = wait_for("next post answered without a resume", || {
        let ends = lane_ends(&h);
        (ends.len() >= 3).then_some(ends)
    });
    for room in [&h.p.room, &second.room] {
        assert!(
            ends.iter()
                .any(|e| e["room"] == *room && e["outcome"] == "complete"),
            "{ends:?}"
        );
    }
    let before = h.wake()["takes"].as_u64().unwrap();
    post(&h, None, first, "/stop", None);
    wait_for("idle stop taken", || {
        (h.wake()["takes"] == before + 1).then_some(())
    });
    h.next_look();
    clock.stop();
    assert!(h.wake()["stop_turn"].is_null());
    assert_eq!(h.trace("start").len(), 3, "a bare stop wakes nobody");
    assert_eq!(answers(&h, first), 3, "root, stopped reply and next answer");
}

#[test]
fn a_lead_seated_by_membership_gets_a_lane_per_room_with_the_gate_its_kind_calls_for() {
    let h = House::new();
    let direct = room_at(&h, "relationship", &h.p.lead.id, Some("direct"));
    let group = room_at(&h, "facet", &h.carrier.id, None);
    limits(&h, 20, &[&direct, &group]);
    let set = profile(
        &h,
        "multi-room-lead",
        json!({
            "rooms":{"member":true},
            "decide":{"fallback":"quiet","about":"the house's orchestrator"}
        }),
    );
    plan(&h, "normal");
    let mut clock = Clock::spawn(&mut h.clock(&set));
    post(&h, None, &direct, "a direct word", None);
    wait_within(Duration::from_secs(90), "direct reply", || {
        clock.alive();
        (answers(&h, &direct) == 1).then_some(())
    });
    plan(&h, "normal");
    post(&h, None, &group, "a word to the group", None);
    sleep(QUIET);
    assert_eq!(answers(&h, &group), 0);
    post(&h, None, &group, "lead, look", Some(&h.p.lead));
    wait_for("mention", || (answers(&h, &group) == 1).then_some(()));
    let log = clock.stop();
    for (lane, gate) in [
        (&h.p, Value::Null),
        (&direct, Value::Null),
        (&group, json!("mentions")),
    ] {
        assert!(
            events(&log).any(|e| e["clock"] == "lane.started"
                && e["room"] == lane.room
                && e["gate"] == gate),
            "{log}"
        );
    }
}

const CARRIER: &[&str] = &["talk.wake.read", "talk.wake.take", "talk.turn.job_end"];

fn write_made(company: &str, seat: &Seat, room: &Company) {
    let person = text(&seat.id);
    let place = &room.place;
    let room = text(&room.room);
    let key = json!(seat.key().public());
    let made =
        format!("company={company}\nperson={person}\nplace={place}\nroom={room}\nkey={key}\n");
    protected(&seat.folder.with_added_extension("made"), &made);
}

fn resident(h: &House, company: &Company, carrier: &Seat, resume: &str) -> Value {
    let new = h.file(&format!("NEW_{resume}"));
    fs::create_dir_all(new.join(".oneiron")).unwrap();
    let env = json!({
        "ONEIRON_DOOR": h.vault.seats,
        "ONEIRON_PLACE": company.place.to_string(),
        "ONEIRON_ROOM": company.room,
        "ONEIRON_HARNESS": "claude-code",
        "ONEIRON_MODEL": "unknown",
    });
    let server = json!({"command":program(),"args":["--as",company.lead.folder,"mcp"],"env":env});
    let kit = json!({"mcpServers":{"oneiron":server}}).to_string();
    for file in [".mcp.json", ".oneiron/kit.txt"] {
        fs::write(new.join(file), &kit).unwrap();
    }
    json!({
        "place":company.place,"room":company.room,"new":new,"resume":resume,
        "lead":company.lead.id,"lead_key":company.lead.folder,
        "carrier":carrier.id,"carrier_key":carrier.folder
    })
}

#[test]
fn two_leads_sharing_a_room_keep_separate_clock_room_profiles_without_clobber() {
    let h = House::new();
    let b = Company {
        lead: h.vault.seat("lead-B"),
        place: h.p.place.clone(),
        room: h.p.room.clone(),
    };
    let carrier = h.vault.seat("carrier-B");
    h.vault.member_at(&b.lead, &h.p.place);
    h.vault.give(carrier.holder(), CARRIER);
    for seat in [&b.lead, &carrier] {
        add(&h, &b, seat);
        write_made("B", seat, &b);
    }
    let shared = room_at(&h, "relationship", &h.carrier.id, None);
    for seat in [&b.lead, &carrier] {
        add(&h, &shared, seat);
    }
    limits(&h, 20, &[&shared]);
    let rooms = json!({"rooms":{"member":true},"decide":{"fallback":"quiet"}});
    let pa = profile(&h, "profile-lead-a", rooms.clone());
    let pb = profile(
        &h,
        "profile-lead-b",
        with(&resident(&h, &b, &carrier, "local-fixed-b"), rooms),
    );
    let mut a_clock = Clock::spawn(&mut h.clock(&pa));
    let mut b_clock = Clock::spawn(&mut h.clock(&pb));
    let base = h.file("home/.oneiron/clock-rooms");
    let vault = base.join(text(&h.vault.status["vault"]));
    let world = vault.join(text(&shared.place["world"]));
    let dir = |lead: &Seat| world.join(text(&lead.id));
    let file = |lead: &Seat| dir(lead).join(format!("{}.json", text(&shared.room)));
    let (a_file, b_file) = (file(&h.p.lead), file(&b.lead));
    assert_ne!(a_file.parent(), b_file.parent());
    wait_for("both shared profiles", || {
        a_clock.alive();
        b_clock.alive();
        (a_file.is_file() && b_file.is_file()).then_some(())
    });
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    for p in [&base, &vault, &world, &dir(&h.p.lead), &dir(&b.lead)] {
        assert_eq!(mode(p), 0o700, "{p:?}");
    }
    let check = |lead: &Seat| {
        let p = file(lead);
        assert_eq!(mode(&p), 0o600, "{p:?}");
        let raw: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        assert_eq!(raw["lead"], lead.id);
        assert_eq!(raw["room"], shared.room);
        assert_eq!(raw["lead_key"], json!(lead.folder));
        raw
    };
    check(&h.p.lead);
    let before = check(&b.lead);
    h.vault.owner_at(
        &shared.place,
        "scope.remove_from_room",
        json!({"room":shared.room,"who":h.p.lead.id}),
    );
    wait_within(
        Duration::from_secs(90),
        "A's shared profile removed",
        || {
            a_clock.alive();
            b_clock.alive();
            (!a_file.try_exists().unwrap()).then_some(())
        },
    );
    assert_eq!(check(&b.lead), before);
    let remaining = Company {
        lead: b.lead,
        ..shared
    };
    h.plan("normal", |n| format!("lead-b {n}"));
    post(
        &h,
        None,
        &remaining,
        "lead B, confirm still live",
        Some(&remaining.lead),
    );
    wait_for("B still answers", || {
        (answers(&h, &remaining) == 1).then_some(())
    });
    a_clock.stop();
    b_clock.stop();
}

#[test]
fn company_profile_claiming_house_without_owners_made_setting_is_refused() {
    let h = House::new();
    crate::clock_profiles::unapproved_house_profiles(&h, |path| {
        assert_eq!(
            h.clock_refuses(path),
            (Some(2), "clock.invalid_profile\n".into())
        );
    });
}

const HOUSE_HARNESS: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, sys
root = pathlib.Path(__file__).parent
r, w = os.pipe()
pid = os.fork()
if pid == 0:
    os.close(r)
    os.setsid()
    os.write(w, str(os.getpid()).encode())
    os.close(w)
    devnull = os.open("/dev/null", os.O_RDWR)
    for fd in (0, 1, 2):
        os.dup2(devnull, fd)
    if devnull > 2:
        os.close(devnull)
    os.execv("/bin/sleep", ["sleep", "60"])
os.close(w)
gpid = int(os.read(r, 64).decode().strip())
os.close(r)
row = dict(
    pid=os.getpid(),
    pid_ns=os.readlink("/proc/self/ns/pid"),
    room=os.environ.get("ONEIRON_ROOM"),
    harness=os.environ.get("ONEIRON_HARNESS"),
    xdg=os.environ.get("XDG_RUNTIME_DIR"),
    dbus=os.environ.get("DBUS_SESSION_BUS_ADDRESS"),
    grandchild_pid=gpid,
)
with open(root / "house-trace", "ab", buffering=0) as f:
    f.write((json.dumps(row) + "\n").encode())
print(f"house answered {row['room']}", flush=True)
"#;

#[test]
fn antigravity_house_with_rooms_runs_both_lanes_preserves_host_env_and_cleans_up_children() {
    let h = House::new();
    let second = room_at(&h, "relationship", &h.p.lead.id, Some("direct"));
    limits(&h, 20, &[&second]);
    allow_house(&h.p.lead);
    kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", "antigravity");
    let set = profile(
        &h,
        "antigravity-house-rooms",
        json!({
            "harness":script(h.vault.machine.folder(),"house-harness",HOUSE_HARNESS),
            "harness_protocol":"antigravity","harness_hold":"house","rooms":{"member":true}
        }),
    );
    let xdg = "/run/user/house-test";
    let dbus = "unix:path=/run/user/house-test/bus";
    let mut clock = Clock::spawn(
        h.clock(&set)
            .env("XDG_RUNTIME_DIR", xdg)
            .env("DBUS_SESSION_BUS_ADDRESS", dbus),
    );
    post(&h, None, &h.p, "first room", None);
    post(&h, None, &second, "second room", None);
    wait_for("both antigravity rooms answer", || {
        clock.alive();
        (answers(&h, &h.p) == 1 && answers(&h, &second) == 1).then_some(())
    });
    let traces = json_lines(&h.file("house-trace"));
    assert_eq!(traces.len(), 2);
    let namespace = fs::read_link("/proc/self/ns/pid").unwrap();
    for room in [&h.p.room, &second.room] {
        let row = traces.iter().find(|r| r["room"] == *room).unwrap();
        assert_eq!(row["pid_ns"], json!(namespace));
        assert_eq!(row["harness"], "antigravity");
        assert_eq!(row["xdg"], xdg);
        assert_eq!(row["dbus"], dbus);
    }
    let log = clock.stop();
    assert!(log.contains("\"lane.started\""), "{log}");
    for row in traces {
        for key in ["pid", "grandchild_pid"] {
            let pid = row[key].as_i64().unwrap().try_into().unwrap();
            assert!(is_esrch(pid), "process {pid} survived cleanup");
        }
    }
    no_lanes(&h);
}

fn resident_event(event: &Value, kind: &str, profile: &str) -> bool {
    event["clock"] == kind && event["profile"] == profile
}

fn started(clock: &mut Clock, profile: &str) -> i32 {
    wait_for(profile, || {
        clock.alive();
        events(&clock.stderr())
            .find(|e| resident_event(e, "resident.started", profile))
            .map(|e| e["pid"].as_i64().unwrap().try_into().unwrap())
    })
}

#[test]
fn multi_resident_supervisor_manages_dynamic_add_remove_and_clean_stop() {
    let h = House::new();
    let carrier = h.vault.seat("carrier-Q");
    h.vault
        .give_at(&h.q.place, carrier.holder(), CARRIER, json!("Ordinary"));
    add(&h, &h.q, &carrier);
    write_made("Q", &carrier, &h.q);
    for kind in ["plan", "decision"] {
        h.vault.owner_at(
            &h.q.place,
            "notes.kind.register",
            json!({
                "kind":kind,"name":kind,"extraction":"allowed","level":"vault",
                "retention":"durable","archive_after_days":null
            }),
        );
    }
    resume(&h, &h.q.place);
    limits(&h, 20, &[&h.q]);
    for seat in [&h.p.lead, &h.q.lead] {
        allow_house(seat);
    }
    let dir = h.file("clock-profiles");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    profile(
        &h,
        "clock-profiles/resident-a.json",
        json!({"harness_hold":"house","resume":"sup-res-a"}),
    );
    protected(&dir.join("broken.json"), "{}");
    let wide = dir.join("wide.json");
    fs::write(&wide, "{}").unwrap();
    fs::set_permissions(&wide, fs::Permissions::from_mode(0o644)).unwrap();

    let mut sup = Clock::spawn(
        Command::new(program())
            .env_clear()
            .env("HOME", h.file("home"))
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|f| ("LLVM_PROFILE_FILE", f)))
            .args(["host", "clock", "--all"])
            .arg(&dir),
    );
    let a = started(&mut sup, "resident-a.json");
    for (kind, name) in [
        ("resident.refused", "broken.json"),
        ("resident.skipped", "wide.json"),
    ] {
        wait_for(kind, || {
            sup.alive();
            events(&sup.stderr())
                .any(|e| resident_event(&e, kind, name))
                .then_some(())
        });
    }

    let args = resident(&h, &h.q, &carrier, "sup-res-b");
    let tmp = profile(
        &h,
        "clock-profiles/.tmp-resident-b.json",
        with(&args, json!({"harness_hold":"house"})),
    );
    let live = dir.join("resident-b.json");
    fs::rename(tmp, &live).unwrap();
    let b = started(&mut sup, "resident-b.json");
    assert_ne!(a, b);
    h.plan("normal", |n| format!("sup {n}"));
    post(&h, None, &h.p, "wake A", None);
    post(&h, None, &h.q, "wake B", None);
    wait_within(Duration::from_secs(30), "both residents answer", || {
        sup.alive();
        (answers(&h, &h.p) == 1 && answers(&h, &h.q) == 1).then_some(())
    });
    fs::remove_file(live).unwrap();
    wait_for("B stops after removal", || {
        sup.alive();
        let ended =
            events(&sup.stderr()).any(|e| resident_event(&e, "resident.ended", "resident-b.json"));
        (ended && is_esrch(b)).then_some(())
    });
    assert!(!is_esrch(a));
    h.plan("normal", |n| format!("sup-after-remove {n}"));
    post(&h, None, &h.p, "second wake for A", None);
    wait_for("A still answers", || {
        sup.alive();
        (answers(&h, &h.p) == 2).then_some(())
    });
    let log = sup.stop();
    assert!(is_esrch(a));
    for kind in ["resident.started", "resident.refused"] {
        let count = events(&log)
            .filter(|e| resident_event(e, kind, "broken.json"))
            .count();
        assert_eq!(count, 1, "{kind} hot-looped: {log}");
    }
}
