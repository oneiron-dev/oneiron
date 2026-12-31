//! One lead seated in two rooms by one profile (`rooms`): each room is a lane of its own, so the lead answers both
//! rooms at once, each turn in its own session, with no lock between them. A gated lane (`gate`) wakes on what names
//! its lead and hands the rest to its decision model, whose fallback (no model here) wakes it on the Owner's words
//! alone.

use proofs_host::native::{House, json_lines, plan_note, protected};
use proofs_host::program::{Seat, kit_env, output, program, script, wait_for, wait_within, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

/// Longer than a lane's beat, and than a pinged turn's question to a model that is not there.
const A_BEAT: Duration = Duration::from_millis(4_300);

/// A second room, at a place inside P's world (a place holds one room), with the lead and the carrier in it: the
/// lane of a room inside the world, as a project's room is.
fn second_room(h: &House) -> (Value, Value) {
    let mut place = h.p.place.clone();
    place["relationship"] = json!({"One": h.carrier.id});
    let room = h.vault.owner_at(&place, "scope.make_room", Value::Null);
    for who in [&h.p.lead.id, &h.carrier.id] {
        let add = json!({"room": room, "who": who, "history": "Full", "role": null});
        h.vault.owner_at(&place, "scope.add_to_room", add);
    }
    (room, place)
}

/// A turn in `room` by the Owner (no seat) or a seat, addressed to these people.
fn post(
    h: &House,
    seat: Option<&Seat>,
    (room, place): (&Value, &Value),
    text: &str,
    to: &[&Value],
) -> String {
    let page = h.vault.owner_at(
        place,
        "talk.read.room",
        json!({"room": room, "after": null, "rows": 64}),
    );
    let addressed: Vec<Value> = to.iter().map(|id| json!({"Person": id})).collect();
    let placing = json!({"room": room, "thread": null, "head": page["head"], "answers": null, "addressed": addressed,
        "once_for": null, "continues": null, "regenerates": null, "started_session": null});
    let args =
        json!({"placing": placing, "parts": [{"text": text, "quote": null}], "end": "Complete"});
    let posted = match seat {
        None => h.vault.owner_at(place, "talk.turn.post", args),
        Some(seat) => output(h.vault.call_as(seat, place, "talk.turn.post", args)),
    };
    posted["turn"].as_str().expect("a turn").into()
}

/// The lead's complete turns in `room`.
fn answers(h: &House, (room, place): (&Value, &Value)) -> usize {
    let page = h.vault.owner_at(
        place,
        "talk.read.room",
        json!({"room": room, "after": null, "rows": 64}),
    );
    page["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["row"]["author"] == json!(h.p.lead.id) && t["end"] == "Complete")
        .count()
}

fn profile(h: &House, name: &str, more: Value) -> PathBuf {
    let runs = json!({"program": program(), "harness": h.harness(), "resume": "local-fixed"});
    let path = h.file(name);
    protected(&path, &with(&with(&h.profile(), runs), more).to_string());
    path
}

/// The clock of a set, started as its keeper starts it.
fn start(h: &House, profile: &Path) -> Child {
    h.clock(profile)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the clock starts")
}

/// Ends it with TERM as its keeper does: it ends well, and its lanes with it.
fn stop(mut clock: Child) -> String {
    let sent = Command::new("/bin/kill")
        .args(["-TERM", &clock.id().to_string()])
        .status();
    assert!(sent.expect("kill runs").success());
    wait_for("the clock's end", || {
        clock.try_wait().expect("the clock's state")
    });
    let out = clock.wait_with_output().expect("its output");
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn one_lead_answers_two_rooms_at_once_each_in_its_own_session() {
    let h = House::new();
    let (other, inside) = second_room(&h);
    let first = (&h.p.room, &h.p.place);
    let second = (&other, &inside);
    // The Owner's limits and his word are by exact place: the world's for the first room, the inner place's for the
    // second, whose lane acts there.
    let limits =
        json!({"Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 10}, "deadline_s": {"Int": 120}}});
    let world = h.p.place["world"].as_str().unwrap().to_owned();
    let inner = format!("{world}:*:{}:*", h.carrier.id.as_str().unwrap());
    h.vault.set(
        "talk.wake.clock",
        json!({"Map": {world: limits.clone(), inner: limits}}),
    );
    h.control("resumed");
    h.vault.owner_at(
        &inside,
        "notes.create",
        plan_note("resumed", "the Owner's word", &["wake-pause"]),
    );
    let set = profile(
        &h,
        "profile",
        json!({"rooms": {"rooms": [{"room": other}]}}),
    );
    // The harness holds each turn until it is let go: two turns that run at once both start before either ends.
    let nonce = h.plan("hold", |nonce| format!("said {nonce}"));
    let clock = start(&h, &set);
    post(&h, None, first, "the first room's question", &[]);
    post(&h, None, second, "the second room's question", &[]);
    let mut clock = clock;
    let mut starts = Vec::new();
    for _ in 0..600 {
        starts = h.trace("start");
        if starts.len() == 2 || clock.try_wait().expect("the clock's state").is_some() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    if starts.len() != 2 {
        let _ = clock.kill();
        let out = clock.wait_with_output().expect("its output");
        let wake = |place: &Value| {
            h.vault.call_as(
                &h.carrier,
                place,
                "talk.wake.read",
                json!({"room": other, "lead": h.p.lead.id, "page": 64}),
            )
        };
        panic!(
            "both turns did not start: {} started; the clock said:\n{}\nthe second room's wake at the world: {}\nat its place: {}\njournal: {:?}",
            starts.len(),
            String::from_utf8_lossy(&out.stderr),
            wake(&h.p.place),
            wake(&inside),
            fs::read_dir(h.file("home").join(".oneiron/clock"))
                .ok()
                .map(|d| d.count()),
        );
    }
    assert!(h.trace("exit").is_empty(), "both turns run at once");
    let mut resumed: Vec<Value> = starts.iter().map(|s| s["argv"].clone()).collect();
    resumed.sort_by_key(Value::to_string);
    let own = format!("local-fixed-{}", &other.as_str().unwrap()[..16]);
    let mut expected = vec![
        json!(["-p", "--resume", "local-fixed"]),
        json!(["-p", "--resume", own]),
    ];
    expected.sort_by_key(Value::to_string);
    assert_eq!(resumed, expected, "each room its own session");
    assert!(starts.iter().all(|s| s["nonce"] == json!(nonce)));
    fs::write(h.file("finish"), "").expect("let them go");
    wait_for("both answers", || {
        (answers(&h, first) == 1 && answers(&h, second) == 1).then_some(())
    });
    let said = stop(clock);
    assert!(said.contains("\"lane.started\""), "{said}");
    sleep(Duration::from_millis(300));
    let lanes = Command::new("/usr/bin/pgrep")
        .args(["-f", "clock-rooms"])
        .output()
        .expect("pgrep runs");
    assert!(
        !String::from_utf8_lossy(&lanes.stdout)
            .lines()
            .any(|pid| fs::read_to_string(format!("/proc/{pid}/environ"))
                .is_ok_and(|e| e.contains(h.file("home").to_str().unwrap()))),
        "no lane outlives its set"
    );
}

#[test]
fn a_gated_lane_wakes_on_its_name_and_on_the_owners_words_by_the_fallback() {
    let h = House::new();
    let peer = h.vault.seat("peer");
    h.vault.member_at(&peer, &h.p.place);
    let add = json!({"room": h.p.room, "who": peer.id, "history": "Full", "role": null});
    h.vault.owner_at(&h.p.place, "scope.add_to_room", add);
    h.limits(1, 10, 60);
    h.control("resumed");
    let gated = profile(&h, "gated", json!({"gate": "mentions", "decide": {}}));
    h.plan("normal", |nonce| format!("said {nonce}"));
    let clock = start(&h, &gated);
    let room = (&h.p.room, &h.p.place);
    // A peer's turn to nobody: pinged, the fallback lets it lie.
    post(&h, Some(&peer), room, "chatter", &[]);
    sleep(A_BEAT + A_BEAT);
    assert_eq!(
        h.trace("start").len(),
        0,
        "a ping the fallback lets lie wakes nobody"
    );
    // The Owner's words to nobody: pinged, and the fallback wakes the lead.
    h.plan("normal", |nonce| format!("said {nonce}"));
    post(&h, None, room, "anyone?", &[]);
    wait_for("the Owner's words wake the lead", || {
        (answers(&h, room) == 1).then_some(())
    });
    // A peer's turn that names the lead wakes it at once.
    h.plan("normal", |nonce| format!("said {nonce}"));
    post(&h, Some(&peer), room, "lead, look", &[&json!(h.p.lead.id)]);
    wait_for("a mention wakes the lead", || {
        (answers(&h, room) == 2).then_some(())
    });
    let said = stop(clock);
    assert!(
        said.contains("\"lane.decided\"") && said.contains("\"fallback\""),
        "{said}"
    );
}

/// A room at a place of its own inside P's world (`axis` of the place set to one of the house's ids), described as
/// `kind` when one is given, with the lead and the carrier in it; the Owner's limits and his word stand there.
fn room_at(h: &House, axis: &str, id: &Value, kind: Option<&str>) -> (Value, Value) {
    let mut place = h.p.place.clone();
    place[axis] = json!({"One": id});
    let described = kind.map_or(
        Value::Null,
        |kind| json!({"kind": kind, "title": "the Owner and the lead"}),
    );
    let room = h.vault.owner_at(&place, "scope.make_room", described);
    for who in [&h.p.lead.id, &h.carrier.id] {
        let add = json!({"room": room, "who": who, "history": "Full", "role": null});
        h.vault.owner_at(&place, "scope.add_to_room", add);
    }
    h.vault.owner_at(
        &place,
        "notes.create",
        plan_note("resumed", "the Owner's word", &["wake-pause"]),
    );
    (room, place)
}

fn key_of(place: &Value) -> String {
    let axis = |name: &str| {
        place[name]["One"]
            .as_str()
            .map_or("*".to_owned(), str::to_owned)
    };
    format!(
        "{}:{}:{}:{}",
        place["world"].as_str().unwrap(),
        axis("facet"),
        axis("relationship"),
        axis("project")
    )
}

/// A second lane with the same clock limits as the first.
fn reply_lane(h: &House) -> (Value, Value) {
    let second = room_at(h, "relationship", &h.carrier.id, Some("direct"));
    let limits =
        json!({"Map":{"gap_s":{"Int":1}, "per_hour":{"Int":20}, "deadline_s":{"Int":120}}});
    let world = h.p.place["world"].as_str().unwrap();
    let inner = key_of(&second.1);
    h.vault.set(
        "talk.wake.clock",
        json!({"Map":{world:limits, inner:limits}}),
    );
    h.control("resumed");
    second
}

fn thread_page(h: &House, (room, place): (&Value, &Value), root: &str) -> Value {
    h.vault.owner_at(
        place,
        "talk.read.thread",
        json!({"room":room, "thread":root, "after":null, "rows":64}),
    )
}

fn ask_in(h: &House, root: &str, text: &str) -> String {
    let page = thread_page(h, (&h.p.room, &h.p.place), root);
    let head = page["turns"]
        .as_array()
        .unwrap()
        .last()
        .map_or(root, |t| t["turn"].as_str().unwrap());
    let placing = json!({"room":h.p.room, "thread":root, "head":head, "answers":null, "addressed":[],
        "once_for":null, "continues":null, "regenerates":null, "started_session":null});
    let args = json!({"placing":placing, "parts":[{"text":text, "quote":null}], "end":"Complete"});
    h.vault.owner("talk.turn.post", args)["turn"]
        .as_str()
        .unwrap()
        .into()
}

/// Whichever lane starts first owns the original journal; the other has its own directory.
fn lane_ends(h: &House) -> Vec<Value> {
    let world = h
        .file("home/.oneiron/clock")
        .join(h.vault.status["vault"].as_str().unwrap())
        .join(h.p.place["world"].as_str().unwrap());
    let mut events = h.events("end");
    for dir in fs::read_dir(world).into_iter().flatten().flatten() {
        if dir.file_name().as_encoded_bytes().starts_with(b"lane-") {
            events.extend(
                json_lines(&dir.path().join("events.jsonl"))
                    .into_iter()
                    .filter(|e| e["kind"] == "end"),
            );
        }
    }
    events
}

#[test]
fn owner_thread_posts_get_exact_thread_replies_and_two_threads_each_answer_own() {
    let h = House::new();
    let (other, inside) = reply_lane(&h);
    let first = (&h.p.room, &h.p.place);
    let second = (&other, &inside);
    let set = profile(
        &h,
        "threads",
        json!({"rooms":{"rooms":[{"room":other,"reply_in_thread":true}]}}),
    );
    let a = post(&h, Some(&h.p.lead), first, "topic A", &[]);
    let b = post(&h, Some(&h.p.lead), first, "topic B", &[]);
    let nonce = h.plan("normal", |nonce| format!("said {nonce}"));
    let answered = |room: (&Value, &Value), root: &str, asks: &[&str]| {
        let page = thread_page(&h, room, root);
        let replies: Vec<_> = page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["row"]["author"] == h.p.lead.id)
            .collect();
        assert_eq!(replies.len(), asks.len(), "{page}");
        for (reply, ask) in replies.iter().zip(asks) {
            let read =
                h.vault
                    .owner_at(room.1, "talk.read.turn", json!({"room":room.0, "turn":ask}));
            let message = &read["turn"]["messages"][0]["message"];
            assert!(message.is_string());
            assert_eq!(reply["row"]["thread"], root);
            assert_eq!(reply["row"]["answers"], *message);
            assert_eq!(reply["end"], "Complete");
            assert!(reply["messages"].to_string().contains(&nonce));
        }
    };
    let first_ask = ask_in(&h, &a, "A alone");
    let clock = start(&h, &set);
    wait_for("first thread reply verified", || {
        (!lane_ends(&h).is_empty()).then_some(())
    });
    stop(clock);
    answered(first, &a, &[&first_ask]);
    assert_eq!(answers(&h, first), 3, "only the two roots and one reply");

    // Both conversations are due before the clock takes either one.
    let again = ask_in(&h, &a, "A again");
    let in_b = ask_in(&h, &b, "B too");
    let trunk = post(&h, None, second, "start a thread here", &[]);
    let clock = start(&h, &set);
    let ends = wait_for("four turns verified", || {
        let ends = lane_ends(&h);
        (ends.len() >= 4).then_some(ends)
    });
    stop(clock);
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
        .map(|s| s["env"]["ONEIRON_THREAD"].as_str().unwrap().to_owned())
        .collect();
    let mut expected = [a.clone(), a, b, trunk];
    seen.sort();
    expected.sort();
    assert_eq!(seen, expected);
}

#[test]
fn owner_stop_ends_running_turn_closes_with_stopped_and_leaves_other_room_and_next_post_live() {
    let h = House::new();
    let (other, inside) = reply_lane(&h);
    let first = (&h.p.room, &h.p.place);
    let second = (&other, &inside);
    let peer = h.vault.seat("peer");
    h.vault.member_at(&peer, &h.p.place);
    // Inner posts are judged for the enclosing room's roster too. Give
    // the peer the same history in both rooms before either turn opens.
    for (room, place) in [first, second] {
        h.vault.owner_at(
            place,
            "scope.add_to_room",
            json!({"room":room,"who":peer.id,"history":"Full","role":null}),
        );
    }
    let made = h.p.lead.folder.with_added_extension("made");
    protected(
        &made,
        &format!("{}harness_hold=house\n", fs::read_to_string(&made).unwrap()),
    );
    let set = profile(
        &h,
        "stop",
        json!({"harness_hold":"house", "gate":"mentions", "rooms":{"rooms":[{"room":other}]}}),
    );
    h.plan("hold", |nonce| format!("finished {nonce}"));
    let root = post(&h, Some(&h.p.lead), first, "topic", &[]);
    ask_in(&h, &root, "hold A");
    post(&h, None, second, "hold B", &[]);
    let clock = start(&h, &set);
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
    let pid: i32 = a["pid"].as_str().unwrap().parse().unwrap();
    let opening = thread_page(&h, first, &root)["turns"][1].take();
    assert_eq!(opening["end"], "Incomplete");
    assert!(
        opening["messages"]
            .to_string()
            .contains(a["session"].as_str().unwrap())
    );
    post(&h, Some(&peer), first, "/stop", &[]);
    sleep(Duration::from_millis(1250));
    assert!(
        lane_ends(&h).is_empty() && !is_esrch(pid),
        "a peer stopped a turn"
    );
    post(&h, None, first, "/stop", &[]);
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
    post(&h, None, first, "next", &[&h.p.lead.id]);
    let ends = wait_for("next post answered without a resume", || {
        let ends = lane_ends(&h);
        (ends.len() >= 3).then_some(ends)
    });
    for room in [&h.p.room, &other] {
        assert!(
            ends.iter()
                .any(|e| e["room"] == *room && e["outcome"] == "complete"),
            "{ends:?}"
        );
    }
    let before = h.wake()["takes"].as_u64().unwrap();
    post(&h, None, first, "/stop", &[]);
    wait_for("idle stop taken", || {
        (h.wake()["takes"] == before + 1).then_some(())
    });
    h.next_look();
    stop(clock);
    assert!(h.wake()["stop_turn"].is_null());
    assert_eq!(h.trace("start").len(), 3, "a bare stop wakes nobody");
    assert_eq!(answers(&h, first), 3, "root, stopped reply and next answer");
}

/// Multi-room lead shape: one profile with `rooms.member`, every room the lead stands in a lane of its own, each with the gate
/// its kind calls for: the direct room none, a room of nobody's project `mentions`; the decision model's fallback
/// `quiet` lets an unnamed turn lie there, and a mention wakes it.
#[test]
fn a_lead_seated_by_membership_gets_a_lane_per_room_with_the_gate_its_kind_calls_for() {
    let h = House::new();
    let direct = room_at(&h, "relationship", &json!(h.p.lead.id), Some("direct"));
    let group = room_at(&h, "facet", &json!(h.carrier.id), None);
    let limits =
        json!({"Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 20}, "deadline_s": {"Int": 120}}});
    let mut map = serde_json::Map::new();
    for place in [&h.p.place, &direct.1, &group.1] {
        let key = if place == &h.p.place {
            h.p.place["world"].as_str().unwrap().to_owned()
        } else {
            key_of(place)
        };
        map.insert(key, limits.clone());
    }
    h.vault.set("talk.wake.clock", json!({"Map": map}));
    h.control("resumed");
    let set = profile(
        &h,
        "multi-room-lead",
        json!({"rooms": {"member": true}, "decide": {"fallback": "quiet", "about": "the house's orchestrator"}}),
    );
    h.plan("normal", |nonce| format!("said {nonce}"));
    let mut clock = start(&h, &set);
    let ready = std::time::Instant::now();
    // The direct room wakes the lead on every turn.
    post(
        &h,
        None,
        (&direct.0, &direct.1),
        "a word in the direct room",
        &[],
    );
    let woke = (0..900).any(|_| {
        sleep(Duration::from_millis(100));
        answers(&h, (&direct.0, &direct.1)) == 1
    });
    if !woke {
        let _ = clock.kill();
        let out = clock.wait_with_output().expect("its output");
        panic!(
            "the direct room's lane did not answer after {:?}; the clock said:\n{}",
            ready.elapsed(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // A room of nobody's project: an unnamed turn is pinged and lies (fallback quiet); a mention wakes the lead.
    h.plan("normal", |nonce| format!("said {nonce}"));
    post(&h, None, (&group.0, &group.1), "a word to the group", &[]);
    sleep(A_BEAT + A_BEAT);
    assert_eq!(
        answers(&h, (&group.0, &group.1)),
        0,
        "an unnamed turn lies in a gated room"
    );
    post(
        &h,
        None,
        (&group.0, &group.1),
        "lead, this one is for you",
        &[&json!(h.p.lead.id)],
    );
    wait_for("a mention wakes the lead", || {
        (answers(&h, (&group.0, &group.1)) == 1).then_some(())
    });
    let said = stop(clock);
    let gates: Vec<Value> = said
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["clock"] == "lane.started")
        .map(|line| json!([line["room"], line["gate"]]))
        .collect();
    for (room, gate) in [
        (&h.p.room, Value::Null),
        (&direct.0, Value::Null),
        (&group.0, json!("mentions")),
    ] {
        assert!(
            gates.contains(&json!([room, gate])),
            "{room} {gate}: {said}"
        );
    }
}

/// Complete turns authored by `lead_id` in `room`.
fn answers_by(h: &House, (room, place): (&Value, &Value), lead_id: &Value) -> usize {
    let page = h.vault.owner_at(
        place,
        "talk.read.room",
        json!({"room": room, "after": null, "rows": 64}),
    );
    page["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["row"]["author"] == json!(lead_id) && t["end"] == "Complete")
        .count()
}

/// C-2: two concurrent leads sharing a vault, world, and room write their lane profiles into distinct
/// `$HOME/.oneiron/clock-rooms/<vault>/<world>/<lead>/` directories (`0700`) without cross-clobber,
/// and Lead A leaving the shared room removes only Lead A's profile while Lead B's profile and lane stay intact.
fn write_made(company: &str, seat: &Seat, room: &Value, place: &Value) {
    let person = seat.id.as_str().expect("seat id");
    let room = room.as_str().expect("room id");
    let key = json!(seat.key().public());
    let made =
        format!("company={company}\nperson={person}\nplace={place}\nroom={room}\nkey={key}\n");
    protected(&seat.folder.with_added_extension("made"), &made);
}

#[test]
fn two_leads_sharing_a_room_keep_separate_clock_room_profiles_without_clobber() {
    let h = House::new();
    let lead_b = h.vault.seat("lead-B");
    let carrier_b = h.vault.seat("carrier-B");
    h.vault.member_at(&lead_b, &h.p.place);
    h.vault.give(
        carrier_b.holder(),
        &["talk.wake.read", "talk.wake.take", "talk.turn.job_end"],
    );
    for who in [&lead_b.id, &carrier_b.id] {
        h.vault.owner_at(
            &h.p.place,
            "scope.add_to_room",
            json!({"room": h.p.room, "who": who, "history": "Full", "role": null}),
        );
    }
    write_made("B", &lead_b, &h.p.room, &h.p.place);
    write_made("B", &carrier_b, &h.p.room, &h.p.place);

    let mut shared_place = h.p.place.clone();
    shared_place["relationship"] = json!({"One": h.carrier.id});
    let shared = h
        .vault
        .owner_at(&shared_place, "scope.make_room", Value::Null);
    for who in [&h.p.lead.id, &lead_b.id, &h.carrier.id, &carrier_b.id] {
        h.vault.owner_at(
            &shared_place,
            "scope.add_to_room",
            json!({"room": shared, "who": who, "history": "Full", "role": null}),
        );
    }
    h.vault.owner_at(
        &shared_place,
        "notes.create",
        plan_note("resumed", "the Owner's word", &["wake-pause"]),
    );

    let limits =
        json!({"Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 20}, "deadline_s": {"Int": 120}}});
    let world = h.p.place["world"].as_str().unwrap().to_owned();
    let mut map = serde_json::Map::new();
    map.insert(world.clone(), limits.clone());
    map.insert(key_of(&shared_place), limits);
    h.vault.set("talk.wake.clock", json!({"Map": map}));
    h.control("resumed");

    let new_b = h.file("NEW_B");
    fs::create_dir_all(new_b.join(".oneiron")).expect("lead B folder");
    let env_b = json!({
        "ONEIRON_DOOR": h.vault.seats,
        "ONEIRON_PLACE": h.p.place.to_string(),
        "ONEIRON_ROOM": h.p.room,
        "ONEIRON_HARNESS": "claude-code",
        "ONEIRON_MODEL": "unknown",
    });
    let server_b =
        json!({"command": program(), "args": ["--as", lead_b.folder, "mcp"], "env": env_b});
    let servers_b = json!({"mcpServers": {"oneiron": server_b}}).to_string();
    fs::write(new_b.join(".mcp.json"), &servers_b).expect("lead B mcp.json");
    fs::write(new_b.join(".oneiron/kit.txt"), servers_b).expect("lead B kit");

    let profile_a = profile(
        &h,
        "profile-lead-a",
        json!({"rooms": {"member": true}, "decide": {"fallback": "quiet"}}),
    );
    let profile_b = h.file("profile-lead-b");
    let raw_b = json!({
        "vault": h.vault.status["vault"],
        "place": h.p.place,
        "room": h.p.room,
        "lead": lead_b.id,
        "carrier": carrier_b.id,
        "seats": h.vault.seats,
        "carrier_key": carrier_b.folder,
        "lead_key": lead_b.folder,
        "new": new_b,
        "program": program(),
        "harness": h.harness(),
        "resume": "local-fixed-b",
        "rooms": {"member": true},
        "decide": {"fallback": "quiet"},
    });
    protected(&profile_b, &raw_b.to_string());

    let mut clock_a = start(&h, &profile_a);
    let mut clock_b = start(&h, &profile_b);

    let vault_id = h.vault.status["vault"].as_str().unwrap();
    let shared_id = shared.as_str().unwrap();
    let base_dir = h.file("home").join(".oneiron").join("clock-rooms");
    let vault_dir = base_dir.join(vault_id);
    let world_dir = vault_dir.join(&world);
    let lead_a_id = h.p.lead.id.as_str().expect("lead A id");
    let lead_b_id = lead_b.id.as_str().expect("lead B id");
    let dir_a = world_dir.join(lead_a_id);
    let dir_b = world_dir.join(lead_b_id);
    let file_a = dir_a.join(format!("{shared_id}.json"));
    let file_b = dir_b.join(format!("{shared_id}.json"));

    assert_ne!(
        dir_a, dir_b,
        "each lead must have its own clock-rooms directory"
    );
    wait_for(
        "both leads write distinct lane profiles for the shared room",
        || {
            if let Some(status) = clock_a.try_wait().expect("clock_a") {
                let mut err = String::new();
                if let Some(mut s) = clock_a.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut s, &mut err);
                }
                panic!("clock_a exited early ({status}): {err}");
            }
            if let Some(status) = clock_b.try_wait().expect("clock_b") {
                let mut err = String::new();
                if let Some(mut s) = clock_b.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut s, &mut err);
                }
                panic!("clock_b exited early ({status}): {err}");
            }
            (file_a.exists() && file_b.exists()).then_some(())
        },
    );

    for dir in [&base_dir, &vault_dir, &world_dir, &dir_a, &dir_b] {
        let mode = fs::metadata(dir)
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "dir {dir:?} must be 0700, got {mode:o}");
    }
    for file in [&file_a, &file_b] {
        let mode = fs::metadata(file)
            .expect("file metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "profile {file:?} must be 0600, got {mode:o}");
    }

    let prof_a: Value =
        serde_json::from_slice(&fs::read(&file_a).expect("read file_a")).expect("json a");
    let prof_b: Value =
        serde_json::from_slice(&fs::read(&file_b).expect("read file_b")).expect("json b");
    assert_eq!(prof_a["lead"], json!(h.p.lead.id));
    assert_eq!(prof_a["room"], shared);
    assert_eq!(prof_a["lead_key"], json!(h.p.lead.folder));
    assert_eq!(prof_b["lead"], json!(lead_b.id));
    assert_eq!(prof_b["room"], shared);
    assert_eq!(prof_b["lead_key"], json!(lead_b.folder));

    // Lead A leaves the shared room: once Lead A's supervisor refreshes standing rooms,
    // Lead A's lane profile is removed while Lead B's profile and lane stay intact.
    h.vault.owner_at(
        &shared_place,
        "scope.remove_from_room",
        json!({"room": shared, "who": h.p.lead.id}),
    );
    wait_within(
        Duration::from_secs(90),
        "lead A's shared room lane profile removed after leaving",
        || {
            assert!(
                clock_a.try_wait().expect("clock_a").is_none(),
                "clock_a exited early"
            );
            assert!(
                clock_b.try_wait().expect("clock_b").is_none(),
                "clock_b exited early"
            );
            (!file_a.exists()).then_some(())
        },
    );

    assert!(
        !file_a.exists(),
        "lead A's lane profile must be removed after leaving"
    );
    assert!(
        file_b.exists(),
        "lead B's lane profile must remain intact after lead A leaves"
    );
    let prof_b_after: Value =
        serde_json::from_slice(&fs::read(&file_b).expect("read file_b after"))
            .expect("json b after");
    assert_eq!(prof_b_after["lead"], json!(lead_b.id));
    assert_eq!(prof_b_after["room"], shared);

    // Lead B still serves the shared room after Lead A leaves.
    h.plan("normal", |nonce| format!("lead-b {nonce}"));
    post(
        &h,
        None,
        (&shared, &shared_place),
        "lead B, confirm still live",
        &[&json!(lead_b.id)],
    );
    wait_for("lead B answers in the shared room", || {
        (answers_by(&h, (&shared, &shared_place), &lead_b.id) == 1).then_some(())
    });

    let _ = stop(clock_a);
    let _ = stop(clock_b);
}

fn is_esrch(pid: i32) -> bool {
    // SAFETY: signal 0 only probes whether `pid` exists.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[test]
fn company_profile_claiming_house_without_owners_made_setting_is_refused() {
    let h = House::new();

    // Update .mcp.json to antigravity so the ONLY missing authorization is `harness_hold=house` in lead-P.made.
    kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", "antigravity");

    let single_ag_house = profile(
        &h,
        "single-ag-house",
        json!({"harness_protocol": "antigravity", "harness_hold": "house"}),
    );
    let (code, err) = h.clock_refuses(&single_ag_house);
    assert_eq!(code, Some(2), "{err}");
    assert_eq!(err.trim(), "clock.invalid_profile", "{err}");

    let rooms_ag_house = profile(
        &h,
        "rooms-ag-house",
        json!({
            "harness_protocol": "antigravity",
            "harness_hold": "house",
            "rooms": {"member": true},
        }),
    );
    let (code, err) = h.clock_refuses(&rooms_ag_house);
    assert_eq!(code, Some(2), "{err}");
    assert_eq!(err.trim(), "clock.invalid_profile", "{err}");

    // Boxed antigravity with rooms remains refused with exit 2.
    let rooms_ag_boxed = profile(
        &h,
        "rooms-ag-boxed",
        json!({
            "harness_protocol": "antigravity",
            "entries": [{"name": "run", "when": "now", "args": ["--model", "m1"]}],
            "rooms": {"member": true},
        }),
    );
    let (code, err) = h.clock_refuses(&rooms_ag_boxed);
    assert_eq!(code, Some(2), "{err}");
    assert_eq!(err.trim(), "clock.invalid_profile", "{err}");

    // Claude Code claiming house without `harness_hold=house` in lead-P.made is also refused (single + rooms).
    kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", "claude-code");
    let single_cc_house = profile(&h, "single-cc-house", json!({"harness_hold": "house"}));
    let (code, err) = h.clock_refuses(&single_cc_house);
    assert_eq!(code, Some(2), "{err}");
    assert_eq!(err.trim(), "clock.invalid_profile", "{err}");

    let rooms_cc_house = profile(
        &h,
        "rooms-cc-house",
        json!({"harness_hold": "house", "rooms": {"member": true}}),
    );
    let (code, err) = h.clock_refuses(&rooms_cc_house);
    assert_eq!(code, Some(2), "{err}");
    assert_eq!(err.trim(), "clock.invalid_profile", "{err}");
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
    let second = room_at(&h, "relationship", &json!(h.p.lead.id), Some("direct"));
    let first = (&h.p.room, &h.p.place);
    let other = (&second.0, &second.1);

    let limits =
        json!({"Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 20}, "deadline_s": {"Int": 120}}});
    let world = h.p.place["world"].as_str().unwrap().to_owned();
    let mut map = serde_json::Map::new();
    map.insert(world, limits.clone());
    map.insert(key_of(&second.1), limits);
    h.vault.set("talk.wake.clock", json!({"Map": map}));
    h.control("resumed");

    // Owner authorizes `harness_hold=house` in lead-P.made and installs `ONEIRON_HARNESS=antigravity`.
    let made_path = h.p.lead.folder.with_added_extension("made");
    let orig_made = fs::read_to_string(&made_path).expect("lead-P.made");
    protected(&made_path, &format!("{orig_made}harness_hold=house\n"));
    kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", "antigravity");

    let house_harness = script(h.vault.machine.folder(), "house-harness", HOUSE_HARNESS);
    let set = profile(
        &h,
        "antigravity-house-rooms",
        json!({
            "harness": house_harness,
            "harness_protocol": "antigravity",
            "harness_hold": "house",
            "rooms": {"member": true},
        }),
    );

    let xdg = "/run/user/house-test";
    let dbus = "unix:path=/run/user/house-test/bus";
    let mut clock = h
        .clock(&set)
        .env("XDG_RUNTIME_DIR", xdg)
        .env("DBUS_SESSION_BUS_ADDRESS", dbus)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("house clock starts");

    post(&h, None, first, "question in room one", &[]);
    post(&h, None, other, "question in room two", &[]);

    wait_for("both antigravity house rooms answer", || {
        if let Some(status) = clock.try_wait().expect("clock state") {
            let mut err = String::new();
            if let Some(mut s) = clock.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut s, &mut err);
            }
            panic!("house clock exited early ({status}): {err}");
        }
        (answers(&h, first) == 1 && answers(&h, other) == 1).then_some(())
    });

    let traces = json_lines(&h.file("house-trace"));
    assert_eq!(traces.len(), 2, "expected two harness runs: {traces:?}");

    let host_ns = fs::read_link("/proc/self/ns/pid")
        .expect("host pid ns")
        .to_string_lossy()
        .into_owned();
    let mut seen_rooms = std::collections::BTreeSet::new();
    let mut pids = Vec::new();
    for row in &traces {
        assert_eq!(
            row["pid_ns"].as_str(),
            Some(host_ns.as_str()),
            "house turn must preserve host PID namespace: {row}"
        );
        assert_eq!(
            row["harness"].as_str(),
            Some("antigravity"),
            "ONEIRON_HARNESS must be forwarded: {row}"
        );
        assert_eq!(
            row["xdg"].as_str(),
            Some(xdg),
            "XDG_RUNTIME_DIR must be preserved: {row}"
        );
        assert_eq!(
            row["dbus"].as_str(),
            Some(dbus),
            "DBUS_SESSION_BUS_ADDRESS must be preserved: {row}"
        );
        seen_rooms.insert(row["room"].as_str().expect("room").to_owned());
        pids.push(row["pid"].as_i64().expect("pid") as i32);
        pids.push(row["grandchild_pid"].as_i64().expect("grandchild_pid") as i32);
    }
    assert!(
        seen_rooms.contains(h.p.room.as_str().unwrap()),
        "{seen_rooms:?}"
    );
    assert!(
        seen_rooms.contains(second.0.as_str().unwrap()),
        "{seen_rooms:?}"
    );

    let said = stop(clock);
    assert!(said.contains("\"lane.started\""), "{said}");

    // Every harness process and every detached grandchild must be dead (ESRCH).
    for pid in pids {
        assert!(
            is_esrch(pid),
            "process {pid} (harness or detached grandchild) survived house clock cleanup"
        );
    }
    let home_str = h.file("home").to_str().unwrap().to_owned();
    wait_for("no clock-rooms lane outlives the set", || {
        let lanes = Command::new("/usr/bin/pgrep")
            .args(["-f", "clock-rooms"])
            .output()
            .expect("pgrep runs");
        let alive = String::from_utf8_lossy(&lanes.stdout).lines().any(|pid| {
            fs::read_to_string(format!("/proc/{pid}/environ")).is_ok_and(|e| e.contains(&home_str))
        });
        (!alive).then_some(())
    });
}

fn supervisor_events(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

#[test]
fn multi_resident_supervisor_manages_dynamic_add_remove_and_clean_stop() {
    let h = House::new();

    // Provision a carrier and workspace for resident B (`h.q`, its own world and room).
    let carrier_q = h.vault.seat("carrier-Q");
    h.vault.give_at(
        &h.q.place,
        carrier_q.holder(),
        &["talk.wake.read", "talk.wake.take", "talk.turn.job_end"],
        json!("Ordinary"),
    );
    h.vault.owner_at(
        &h.q.place,
        "scope.add_to_room",
        json!({"room": h.q.room, "who": carrier_q.id, "history": "Full", "role": null}),
    );
    write_made("Q", &carrier_q, &h.q.room, &h.q.place);
    for kind in ["plan", "decision"] {
        let of = json!({
            "kind": kind,
            "name": kind,
            "extraction": "allowed",
            "level": "vault",
            "retention": "durable",
            "archive_after_days": null,
        });
        h.vault.owner_at(&h.q.place, "notes.kind.register", of);
    }
    h.vault.owner_at(
        &h.q.place,
        "notes.create",
        plan_note("resumed", "the Owner's word", &["wake-pause"]),
    );

    let new_q = h.file("NEW_Q");
    fs::create_dir_all(new_q.join(".oneiron")).expect("resident B folder");
    let env_q = json!({
        "ONEIRON_DOOR": h.vault.seats,
        "ONEIRON_PLACE": h.q.place.to_string(),
        "ONEIRON_ROOM": h.q.room,
        "ONEIRON_HARNESS": "claude-code",
        "ONEIRON_MODEL": "unknown",
    });
    let server_q =
        json!({"command": program(), "args": ["--as", h.q.lead.folder, "mcp"], "env": env_q});
    let servers_q = json!({"mcpServers": {"oneiron": server_q}}).to_string();
    fs::write(new_q.join(".mcp.json"), &servers_q).expect("resident B mcp.json");
    fs::write(new_q.join(".oneiron/kit.txt"), servers_q).expect("resident B kit");

    let limits =
        json!({"Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 20}, "deadline_s": {"Int": 120}}});
    let world_p = h.p.place["world"].as_str().unwrap().to_owned();
    let world_q = h.q.place["world"].as_str().unwrap().to_owned();
    h.vault.set(
        "talk.wake.clock",
        json!({"Map": {world_p: limits.clone(), world_q: limits}}),
    );
    h.control("resumed");

    let profiles_dir = h.file("clock-profiles");
    fs::create_dir(&profiles_dir).expect("profiles dir");
    fs::set_permissions(&profiles_dir, fs::Permissions::from_mode(0o700)).expect("0700 dir");

    for seat in [&h.p.lead, &h.q.lead] {
        let made = seat.folder.with_added_extension("made");
        let orig = fs::read_to_string(&made).expect("lead .made");
        protected(&made, &format!("{orig}harness_hold=house\n"));
    }

    let runs = json!({
        "program": program(),
        "harness": h.harness(),
        "harness_hold": "house",
        "resume": "sup-res-a",
    });
    let raw_a = with(&h.profile(), runs);
    protected(&profiles_dir.join("resident-a.json"), &raw_a.to_string());

    // An invalid 0600 profile is refused once (exit 2) and must not hot-loop.
    protected(&profiles_dir.join("broken.json"), "{}");

    // A group/world-readable profile is skipped without disturbing valid residents.
    let wide = profiles_dir.join("wide.json");
    fs::write(&wide, "{}").expect("wide json");
    fs::set_permissions(&wide, fs::Permissions::from_mode(0o644)).expect("0644");

    let stderr_path = h.file("supervisor.stderr");
    let stderr_file = fs::File::create(&stderr_path).expect("stderr file");
    let mut sup = Command::new(program())
        .env_clear()
        .env("HOME", h.file("home"))
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|f| ("LLVM_PROFILE_FILE", f)))
        .args(["host", "clock", "--all"])
        .arg(&profiles_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("supervisor starts");

    let check_sup_alive = |sup: &mut Child| {
        if let Some(status) = sup.try_wait().expect("sup state") {
            let err = fs::read_to_string(&stderr_path).unwrap_or_default();
            panic!("supervisor exited early ({status}): {err}");
        }
    };

    let pid_a = wait_for("resident A started and broken refused", || {
        check_sup_alive(&mut sup);
        let events = supervisor_events(&stderr_path);
        let started_a = events
            .iter()
            .find(|e| e["clock"] == "resident.started" && e["profile"] == "resident-a.json")
            .and_then(|e| e["pid"].as_i64())
            .map(|p| p as i32);
        let refused_broken = events
            .iter()
            .any(|e| e["clock"] == "resident.refused" && e["profile"] == "broken.json");
        let skipped_wide = events
            .iter()
            .any(|e| e["clock"] == "resident.skipped" && e["profile"] == "wide.json");
        if refused_broken && skipped_wide {
            started_a
        } else {
            None
        }
    });

    // Dynamically add resident B atomically via dotfile temp + rename.
    let raw_b = json!({
        "vault": h.vault.status["vault"],
        "place": h.q.place,
        "room": h.q.room,
        "lead": h.q.lead.id,
        "carrier": carrier_q.id,
        "seats": h.vault.seats,
        "carrier_key": carrier_q.folder,
        "lead_key": h.q.lead.folder,
        "new": new_q,
        "program": program(),
        "harness": h.harness(),
        "harness_hold": "house",
        "resume": "sup-res-b",
    });
    let tmp_b = profiles_dir.join(".tmp-resident-b.json");
    protected(&tmp_b, &raw_b.to_string());
    fs::rename(&tmp_b, profiles_dir.join("resident-b.json")).expect("publish resident B");

    let pid_b = wait_for("resident B started dynamically", || {
        check_sup_alive(&mut sup);
        supervisor_events(&stderr_path)
            .iter()
            .find(|e| e["clock"] == "resident.started" && e["profile"] == "resident-b.json")
            .and_then(|e| e["pid"].as_i64())
            .map(|p| p as i32)
    });
    assert_ne!(pid_a, pid_b);

    // Both residents answer wakes concurrently.
    let first = (&h.p.room, &h.p.place);
    let second = (&h.q.room, &h.q.place);
    h.plan("normal", |nonce| format!("sup {nonce}"));
    post(&h, None, first, "wake resident A", &[]);
    post(&h, None, second, "wake resident B", &[]);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while answers(&h, first) < 1 || answers_by(&h, second, &h.q.lead.id) < 1 {
        check_sup_alive(&mut sup);
        if std::time::Instant::now() >= deadline {
            let err = fs::read_to_string(&stderr_path).unwrap_or_default();
            let wake_p = h.vault.call_as(
                &h.carrier,
                &h.p.place,
                "talk.wake.read",
                json!({"room": h.p.room, "lead": h.p.lead.id, "page": 64}),
            );
            let wake_q = h.vault.call_as(
                &carrier_q,
                &h.q.place,
                "talk.wake.read",
                json!({"room": h.q.room, "lead": h.q.lead.id, "page": 64}),
            );
            let _ = sup.kill();
            let _ = sup.wait();
            panic!(
                "both residents did not answer: a={} b={}\nsupervisor stderr:\n{err}\nwake_p={wake_p}\nwake_q={wake_q}\njournal_p={:?}",
                answers(&h, first),
                answers_by(&h, second, &h.q.lead.id),
                h.journal(),
            );
        }
        sleep(Duration::from_millis(100));
    }

    // Removing resident B stops ONLY resident B; resident A stays alive and keeps serving.
    fs::remove_file(profiles_dir.join("resident-b.json")).expect("remove resident B");
    wait_for("resident B stops after removal", || {
        check_sup_alive(&mut sup);
        let ended_b = supervisor_events(&stderr_path)
            .iter()
            .any(|e| e["clock"] == "resident.ended" && e["profile"] == "resident-b.json");
        (ended_b && is_esrch(pid_b)).then_some(())
    });
    assert!(
        !is_esrch(pid_a),
        "resident A must stay running after B is removed"
    );

    h.plan("normal", |nonce| format!("sup-after-remove {nonce}"));
    post(&h, None, first, "second wake for resident A", &[]);
    wait_for("resident A answers second wake", || {
        check_sup_alive(&mut sup);
        (answers(&h, first) == 2).then_some(())
    });

    // SIGTERM cleanly stops all residents and exits 0.
    let sent = Command::new("/bin/kill")
        .args(["-TERM", &sup.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(sent.success());
    let status = wait_for("supervisor clean stop", || {
        sup.try_wait().expect("sup state")
    });
    let stderr_text = fs::read_to_string(&stderr_path).unwrap_or_default();
    assert!(
        status.success(),
        "supervisor status={status}: {stderr_text}"
    );
    assert!(
        is_esrch(pid_a),
        "resident A ({pid_a}) must be dead after supervisor SIGTERM"
    );

    // Invalid profile must have been started and refused exactly once (no hot-loop).
    let events = supervisor_events(&stderr_path);
    let broken_starts = events
        .iter()
        .filter(|e| e["clock"] == "resident.started" && e["profile"] == "broken.json")
        .count();
    let broken_refusals = events
        .iter()
        .filter(|e| e["clock"] == "resident.refused" && e["profile"] == "broken.json")
        .count();
    assert_eq!(broken_starts, 1, "broken.json hot-looped: {stderr_text}");
    assert_eq!(broken_refusals, 1, "broken.json refusals: {stderr_text}");
}
