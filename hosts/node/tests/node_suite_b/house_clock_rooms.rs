//! One lead seated in two rooms by one profile (`rooms`): each room is a lane of its own, so the lead answers both
//! rooms at once, each turn in its own session, with no lock between them. A gated lane (`gate`) wakes on what names
//! its lead and hands the rest to its decision model, whose fallback (no model here) wakes it on the Owner's words
//! alone.

use proofs_host::native::{House, plan_note, protected};
use proofs_host::program::{Seat, output, program, wait_for, wait_within, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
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
fn start(h: &House, profile: &PathBuf) -> Child {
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
