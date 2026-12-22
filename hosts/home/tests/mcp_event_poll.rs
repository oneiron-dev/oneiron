//! End-to-end integration tests for MCP `io.modelcontextprotocol/events` (`events/list` and
//! `events/poll`) driving the real linked `oneiron` binary against an isolated disposable door
//! (no outside network, no real services).

use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::{grant, people};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::hook;
use pack_gpu_jobs::{self as gpu, forms as gpu_forms, verbs as gpu_verbs, words as gpu_words};
use pack_notes as notes;
use pack_talk::{self as talk, powers as talk_powers};
use pack_tasks::{self as tasks, forms as task_forms, verbs as task_verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const EVENTS_EXT: &str = "io.modelcontextprotocol/events";
const LEAD_DEFAULTS: &str = "talk.lead.defaults";

fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("mcp.event_poll.test"), &[tag.as_bytes()])
}

fn world_place(tag: &str) -> Place {
    Place {
        relationship: Axis::One(test_id(tag)),
        ..Place::whole_world(test_id("world"))
    }
}

fn pack_build() -> Build {
    Build::default()
        .with_pack(talk::declaration(), talk::body())
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(gpu::declaration(), gpu::body())
}

fn postcard_bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

struct Enrolled {
    person: Id,
    folder: PathBuf,
    key: OwnKey,
}

fn enrol_seat(
    v: &mut Vault,
    folder: PathBuf,
    label: &str,
    place: Place,
    seat_powers: &[Name],
) -> Enrolled {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    if !seat_powers.is_empty() {
        v.give(
            Holder::person(invited.person),
            None,
            seat_powers,
            Reach::At(place),
        );
    }
    let vault = v.host().gate().open_report().unwrap().vault;
    let key = OwnKey::make(&folder).unwrap();
    let args = key.enrol_args(vault, invited.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    Enrolled {
        person: invited.person.0,
        folder,
        key,
    }
}

fn owner_move<T: Serialize>(v: &mut Vault, verb: Name, args: &T, place: Place) -> Vec<u8> {
    let input = ActInput {
        place: Some(place),
        args: postcard_bytes(args),
        ..Default::default()
    };
    done(v.owner_frame(verb.clone(), input, place), &verb).0
}

fn make_room(v: &mut Vault, place: Place, members: &[Id]) -> Id {
    let room: Id = decode(&owner_move(v, scope::MAKE_ROOM, &scope::Nothing, place));
    for &who in members {
        let add = scope::RoomAdd {
            room,
            who,
            history: scope::History::Full,
            role: None,
        };
        owner_move(v, scope::ADD_TO_ROOM, &add, place);
    }
    room
}

fn grant_id_of(v: &mut Vault, holder: Holder, power: Name, place: Place) -> Id {
    let shown: grant::Shown = v.owner(grant::SHOW, &(), place);
    shown
        .grants
        .into_iter()
        .find(|(g, _)| g.holder == holder && g.powers.contains(&power))
        .expect("grant exists")
        .0
        .id
        .0
}

fn door_owner(socket: &Path, place: &Value, verb: &str, args: Value) -> Value {
    let params = json!({"verb": verb, "place": place, "args": args, "call": door::fresh_name()});
    let call = || door::ask(socket, "call", &params).unwrap();
    let mut reply = call();
    if reply["result"]["answer"] == "held" {
        let open = door_owner(socket, place, "checkin.open_asks", Value::Null);
        let asks = open.as_array().unwrap();
        let ask = asks.last().expect("open checkin ask");
        door_owner(
            socket,
            place,
            "checkin.answer",
            json!({
                "ask": ask["ask"],
                "effect": ask["effect"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand",
            }),
        );
        let started = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "{verb}: {reply}"
            );
            thread::sleep(Duration::from_millis(50));
            reply = call();
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].clone()
}

fn door_owner_raw<T: Serialize>(socket: &Path, place: &Value, verb: &str, args: &T) -> Value {
    let params = json!({
        "verb": verb,
        "place": place,
        "args_raw": hex::encode(&postcard_bytes(args)),
        "call": door::fresh_name(),
    });
    let reply = door::ask(socket, "call", &params).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].clone()
}

fn door_as_raw<T: Serialize>(
    socket: &Path,
    key: &OwnKey,
    place: &Value,
    verb: &str,
    args: &T,
) -> Value {
    let req = json!({
        "verb": verb,
        "place": place,
        "args_raw": hex::encode(&postcard_bytes(args)),
        "call": door::fresh_name(),
    })
    .to_string();
    let (reply, _) = door::call_as(socket, key, &req).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"].clone()
}

fn door_as_json(socket: &Path, key: &OwnKey, place: &Value, verb: &str, args: Value) -> Value {
    let req = json!({
        "verb": verb,
        "place": place,
        "args": args,
        "call": door::fresh_name(),
    })
    .to_string();
    let (reply, _) = door::call_as(socket, key, &req).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].clone()
}

fn post_turn(
    socket: &Path,
    key: &OwnKey,
    place: &Value,
    room: &str,
    head: &Value,
    answers: &Value,
    thread: &Value,
    addressed: Value,
    words: &str,
) -> Value {
    door_as_json(
        socket,
        key,
        place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": room,
                "thread": thread,
                "head": head,
                "answers": answers,
                "addressed": addressed,
                "once_for": null,
                "continues": null,
                "regenerates": null,
                "started_session": null,
            },
            "parts": [{"text": words, "quote": null}],
            "end": "Complete",
        }),
    )
}

struct McpPipe {
    child: Child,
    out: BufReader<ChildStdout>,
}

impl McpPipe {
    fn start(
        socket: &Path,
        key_folder: Option<&Path>,
        place: &Value,
        budget: usize,
        home: &Path,
    ) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        if let Some(folder) = key_folder {
            cmd.arg("--as").arg(folder);
        }
        cmd.args(["mcp", "--door"])
            .arg(socket)
            .arg("--place")
            .arg(place.to_string())
            .arg("--reply-budget")
            .arg(budget.to_string())
            .env("HOME", home)
            .env_remove(hook::AS_VAR)
            .env_remove(hook::PLACE_VAR)
            .env_remove(hook::SESSION_VAR)
            .env_remove(hook::ROOM_VAR)
            .env_remove(hook::TABLE_VAR)
            .env_remove(door::DOOR_VAR)
            .env_remove(host_mcp::BUDGET_VAR)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("spawn oneiron mcp");
        let out = BufReader::new(child.stdout.take().unwrap());
        Self { child, out }
    }

    fn ask_raw(&mut self, line: &str) -> String {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let mut answer = String::new();
        let n = self.out.read_line(&mut answer).unwrap();
        assert!(n > 0, "oneiron mcp closed stdout before answering {line}");
        answer.trim_end_matches(['\r', '\n']).to_string()
    }

    fn ask(&mut self, line: &str) -> Value {
        let raw = self.ask_raw(line);
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("invalid JSON {e}: {raw}"))
    }
}

impl Drop for McpPipe {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

fn req(id: u64, method: &str, mut params: Value, with_events: bool) -> String {
    let caps = if with_events {
        json!({"extensions": {EVENTS_EXT: {}}})
    } else {
        json!({})
    };
    params.as_object_mut().unwrap().insert(
        "_meta".into(),
        json!({
            "io.modelcontextprotocol/protocolVersion": REVISION,
            "io.modelcontextprotocol/clientCapabilities": caps,
        }),
    );
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn serve_door<F>(mut v: Vault, test: F)
where
    F: FnOnce(&Path),
{
    v.close();
    let machine = v.machine;
    let socket = machine.folder().join("door");
    thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut opening = machine.opening();
            let b = pack_build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![talk::forms, tasks::forms, notes::forms, gpu::forms];
            proofs_host::open(opening).serve(&socket).unwrap();
        });
        let started = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!handle.is_finished() && started.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        struct StopDoor(PathBuf);
        impl Drop for StopDoor {
            fn drop(&mut self) {
                let _ = door::ask(&self.0, "stop", &json!({}));
            }
        }
        let _guard = StopDoor(socket.clone());
        test(&socket);
    });
}

#[test]
fn only_visible_asks_resume_in_order() {
    let place = world_place("asks-place");
    let other_place = world_place("other-place");
    let place_json = serde_json::to_value(place).unwrap();
    let other_place_json = serde_json::to_value(other_place).unwrap();

    let mut v = Vault::open(pack_build());
    v.install(&talk::declaration());
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.never_ask_for_reversible_work();

    let base = v.machine.folder().to_path_buf();
    let lead_powers = [powers::READ, talk_powers::READ, talk_powers::POST];
    let lead = enrol_seat(&mut v, base.join("lead-key"), "Lead", place, &lead_powers);
    let peer = enrol_seat(&mut v, base.join("peer-key"), "Peer", place, &lead_powers);
    let bare = enrol_seat(
        &mut v,
        base.join("bare-key"),
        "Bare",
        place,
        &[powers::READ],
    );
    let private_place = Place {
        facet: Axis::One(test_id("private-facet")),
        ..place
    };
    let private_place_json = serde_json::to_value(private_place).unwrap();
    let room_visible = make_room(&mut v, place, &[lead.person, peer.person]);
    let room_private = make_room(&mut v, private_place, &[peer.person]);
    let room_vis_hex = room_visible.to_hex();
    let room_priv_hex = room_private.to_hex();
    let lead_hex = lead.person.to_hex();
    let peer_hex = peer.person.to_hex();

    serve_door(v, |socket| {
        let home = tempfile::tempdir().unwrap();

        // Static discovery advertises events identically whether or not client declares it.
        let mut lead_pipe = McpPipe::start(socket, Some(&lead.folder), &place_json, 0, home.path());
        let disc_plain = lead_pipe.ask(&req(1, "server/discover", json!({}), false));
        let disc_events = lead_pipe.ask(&req(2, "server/discover", json!({}), true));
        assert_eq!(disc_plain["result"], disc_events["result"]);
        assert_eq!(
            disc_plain["result"]["capabilities"]["extensions"][EVENTS_EXT],
            json!({})
        );

        // Request without the events add-on is refused on events/* and keeps existing calls intact.
        let no_ext_list = lead_pipe.ask(&req(3, "events/list", json!({}), false));
        assert!(no_ext_list.get("result").is_none() && no_ext_list["error"].is_object());
        let no_ext_poll = lead_pipe.ask(&req(
            4,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}}),
            false,
        ));
        assert!(no_ext_poll.get("result").is_none() && no_ext_poll["error"].is_object());
        let legacy_ping = lead_pipe.ask(r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#);
        assert_eq!(
            legacy_ping,
            json!({"id": 5, "jsonrpc": "2.0", "result": {}})
        );
        let stream_refused = lead_pipe.ask(&req(
            6,
            "events/stream",
            json!({"name": "ask.open", "arguments": {}}),
            true,
        ));
        assert!(stream_refused.get("result").is_none() && stream_refused["error"].is_object());

        // Seat without talk.read.room does NOT see ask.open in events/list and is refused on poll.
        let mut bare_pipe = McpPipe::start(socket, Some(&bare.folder), &place_json, 0, home.path());
        let bare_list = bare_pipe.ask(&req(7, "events/list", json!({}), true));
        assert_eq!(bare_list["result"]["resultType"], "complete");
        assert_eq!(bare_list["result"]["events"], json!([]));
        let bare_poll = bare_pipe.ask(&req(
            8,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}}),
            true,
        ));
        assert!(bare_poll.get("result").is_none() && bare_poll["error"].is_object());
        drop(bare_pipe);

        // Lead sees ONLY ask.open in events/list.
        let lead_list = lead_pipe.ask(&req(9, "events/list", json!({}), true));
        let listed = lead_list["result"]["events"].as_array().unwrap();
        assert_eq!(listed.len(), 1, "{lead_list}");
        assert_eq!(listed[0]["name"], "ask.open");
        assert_eq!(listed[0]["delivery"], json!(["poll"]));
        assert_eq!(listed[0]["inputSchema"]["type"], "object");
        assert!(listed[0]["payloadSchema"].is_object());

        // Post three visible asks to lead, one ask in a hidden room, and one ask to peer.
        let t1 = post_turn(
            socket,
            &peer.key,
            &place_json,
            &room_vis_hex,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            json!([{"Person": lead_hex}]),
            "SECRET_BODY_ALPHA",
        );
        let ask1 = t1["turn"].as_str().unwrap().to_string();
        let head1 = t1["head"].clone();

        let _hidden = post_turn(
            socket,
            &peer.key,
            &private_place_json,
            &room_priv_hex,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            json!([{"Person": peer_hex}]),
            "SECRET_HIDDEN_ROOM",
        );

        let t_peer = post_turn(
            socket,
            &lead.key,
            &place_json,
            &room_vis_hex,
            &head1,
            &Value::Null,
            &Value::Null,
            json!([{"Person": peer_hex}]),
            "SECRET_OTHER_SEAT",
        );
        let head2 = t_peer["head"].clone();

        let t2 = post_turn(
            socket,
            &peer.key,
            &place_json,
            &room_vis_hex,
            &head2,
            &Value::Null,
            &Value::Null,
            json!([{"Person": lead_hex}]),
            "SECRET_BODY_BETA",
        );
        let ask2 = t2["turn"].as_str().unwrap().to_string();
        let head3 = t2["head"].clone();

        let t3 = post_turn(
            socket,
            &peer.key,
            &place_json,
            &room_vis_hex,
            &head3,
            &Value::Null,
            &Value::Null,
            json!([{"Person": lead_hex}]),
            "SECRET_BODY_GAMMA",
        );
        let ask3 = t3["turn"].as_str().unwrap().to_string();
        let _head4 = t3["head"].clone();

        // Ground-truth (at, turn) order from talk.read.asks for lead.
        let direct = door_as_json(
            socket,
            &lead.key,
            &place_json,
            "talk.read.asks",
            Value::Null,
        );
        let direct_asks = direct["asks"].as_array().unwrap();
        assert_eq!(direct_asks.len(), 3, "{direct}");
        let ordered: Vec<String> = direct_asks
            .iter()
            .map(|a| a["turn"].as_str().unwrap().to_string())
            .collect();
        let mut expected_set = vec![ask1.clone(), ask2.clone(), ask3.clone()];
        let mut got_set = ordered.clone();
        expected_set.sort();
        got_set.sort();
        assert_eq!(got_set, expected_set);
        let first_ask = ordered[0].clone();
        let first_msg = direct_asks[0]["messages"][0].as_str().unwrap().to_string();
        let second_ask = ordered[1].clone();
        let third_ask = ordered[2].clone();

        // First poll with maxEvents: 1 returns first_ask (no bodies!), nextPollMs from setting (5000).
        let raw_p1 = lead_pipe.ask_raw(&req(
            10,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": null, "maxEvents": 1}),
            true,
        ));
        assert!(!raw_p1.contains("SECRET_"), "body leaked: {raw_p1}");
        let p1: Value = serde_json::from_str(&raw_p1).unwrap();
        assert_eq!(p1["result"]["resultType"], "complete");
        assert_eq!(p1["result"]["nextPollMs"], 5_000);
        assert_eq!(p1["result"]["truncated"], false);
        assert_eq!(p1["result"]["hasMore"], true);
        let ev1 = p1["result"]["events"].as_array().unwrap();
        assert_eq!(ev1.len(), 1);
        assert_eq!(ev1[0]["name"], "ask.open");
        assert_eq!(ev1[0]["data"]["turn"], first_ask);
        let c1 = p1["result"]["cursor"].as_str().unwrap().to_string();

        // Owner overrides talk.lead.defaults mcp.poll_ms to 12500.
        let vault_place = serde_json::to_value(Place::whole_world(test_id("world"))).unwrap();
        let current_defaults =
            door_owner(socket, &vault_place, "setting.read", json!(LEAD_DEFAULTS));
        let mut updated = current_defaults["value"].clone();
        updated["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 12_500});
        door_owner(
            socket,
            &vault_place,
            "setting.set",
            json!({"key": LEAD_DEFAULTS, "place": "Vault", "value": updated}),
        );
        drop(lead_pipe);

        // Restart MCP process with a tight reply budget that fits 1 ask at a time, NOT 2.
        let one_ask_budget = raw_p1.len() + 40;
        let mut restarted = McpPipe::start(
            socket,
            Some(&lead.folder),
            &place_json,
            one_ask_budget,
            home.path(),
        );
        let raw_p2 = restarted.ask_raw(&req(
            11,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c1}),
            true,
        ));
        assert!(
            raw_p2.len() <= one_ask_budget,
            "{} > {one_ask_budget}: {raw_p2}",
            raw_p2.len()
        );
        assert!(!raw_p2.contains("SECRET_"));
        let p2: Value = serde_json::from_str(&raw_p2).unwrap();
        assert_eq!(p2["result"]["nextPollMs"], 12_500);
        assert_eq!(p2["result"]["hasMore"], true);
        assert_eq!(p2["result"]["truncated"], false);
        assert_eq!(p2["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(p2["result"]["events"][0]["data"]["turn"], second_ask);
        let c2 = p2["result"]["cursor"].as_str().unwrap().to_string();

        let raw_p3 = restarted.ask_raw(&req(
            12,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c2}),
            true,
        ));
        assert!(raw_p3.len() <= one_ask_budget);
        let p3: Value = serde_json::from_str(&raw_p3).unwrap();
        assert_eq!(p3["result"]["hasMore"], false);
        assert_eq!(p3["result"]["truncated"], false);
        assert_eq!(p3["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(p3["result"]["events"][0]["data"]["turn"], third_ask);
        let c3 = p3["result"]["cursor"].as_str().unwrap().to_string();

        let p4 = restarted.ask(&req(
            13,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c3}),
            true,
        ));
        assert_eq!(p4["result"]["events"], json!([]));
        assert_eq!(p4["result"]["hasMore"], false);
        drop(restarted);

        // Answering ask1 changes the delivered prefix -> polling with c3 rebases onto [ask2, ask3].
        post_turn(
            socket,
            &lead.key,
            &place_json,
            &room_vis_hex,
            &json!(first_ask),
            &json!(first_msg),
            &json!(first_ask),
            json!([{"Person": peer_hex}]),
            "Answering ask one",
        );
        let mut after_answer =
            McpPipe::start(socket, Some(&lead.folder), &place_json, 0, home.path());
        let p5 = after_answer.ask(&req(
            14,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c3}),
            true,
        ));
        let rebased: Vec<&str> = p5["result"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["data"]["turn"].as_str().unwrap())
            .collect();
        assert_eq!(rebased, vec![second_ask.as_str(), third_ask.as_str()]);
        drop(after_answer);

        // Foreign reader and foreign place cannot reuse lead's cursor.
        let mut peer_pipe = McpPipe::start(socket, Some(&peer.folder), &place_json, 0, home.path());
        let foreign_reader = peer_pipe.ask(&req(
            15,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c1}),
            true,
        ));
        assert!(foreign_reader.get("result").is_none() && foreign_reader["error"].is_object());
        drop(peer_pipe);

        let mut other_place_pipe = McpPipe::start(
            socket,
            Some(&lead.folder),
            &other_place_json,
            0,
            home.path(),
        );
        let foreign_place = other_place_pipe.ask(&req(
            16,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": c1}),
            true,
        ));
        assert!(foreign_place.get("result").is_none() && foreign_place["error"].is_object());
        drop(other_place_pipe);

        // Budget too small for even 1 whole event -> actionable error within budget, position preserved.
        let mut tiny = McpPipe::start(socket, Some(&lead.folder), &place_json, 180, home.path());
        let raw_tiny = tiny.ask_raw(&req(
            17,
            "events/poll",
            json!({"name": "ask.open", "arguments": {}, "cursor": null}),
            true,
        ));
        assert!(
            raw_tiny.len() <= 180,
            "{} > 180: {raw_tiny}",
            raw_tiny.len()
        );
        let parsed_tiny: Value = serde_json::from_str(&raw_tiny).unwrap();
        assert!(parsed_tiny.get("result").is_none() && parsed_tiny["error"].is_object());
    });
}

#[test]
fn board_and_order_are_reads() {
    let place = world_place("board-order-place");
    let place_json = serde_json::to_value(place).unwrap();

    let mut v = Vault::open(pack_build());
    v.install(&talk::declaration());
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.never_ask_for_reversible_work();
    v.give(
        pack_holder(&gpu::PACK),
        None,
        &[task_verbs::GET, task_verbs::BRIEF, powers::READ],
        Reach::At(place),
    );

    let base = v.machine.folder().to_path_buf();
    let lead_powers = [
        powers::READ,
        task_verbs::LIST,
        task_verbs::GET,
        task_verbs::BRIEF,
        task_verbs::DISPATCH,
        notes::verbs::CREATE,
        gpu_verbs::WORKLOAD_PIN,
        gpu_verbs::ORDER_AUTHORIZE,
        gpu_verbs::ORDER_BOUND,
        gpu_verbs::ORDER_CANCEL,
    ];
    let lead = enrol_seat(&mut v, base.join("lead-key"), "Lead", place, &lead_powers);
    let carrier = enrol_seat(
        &mut v,
        base.join("carrier-key"),
        "Carrier",
        place,
        &[
            powers::READ,
            task_verbs::GET,
            task_verbs::BRIEF,
            gpu_verbs::ORDER_BY_KEY,
            gpu_verbs::ORDER_PLACE_BOUND,
        ],
    );
    let other_lead = enrol_seat(
        &mut v,
        base.join("other-lead-key"),
        "OtherLead",
        place,
        &[powers::READ, gpu_verbs::ORDER_BOUND],
    );
    let room = make_room(&mut v, place, &[lead.person, carrier.person]);
    let lead_grant = grant_id_of(
        &mut v,
        Holder::person(core_pack_api::decls::people::PersonId(lead.person)),
        gpu_verbs::ORDER_AUTHORIZE,
        place,
    );
    let now = v.now();

    serve_door(v, |socket| {
        let home = tempfile::tempdir().unwrap();
        let mut lead_pipe = McpPipe::start(socket, Some(&lead.folder), &place_json, 0, home.path());
        let mut other_pipe = McpPipe::start(
            socket,
            Some(&other_lead.folder),
            &place_json,
            0,
            home.path(),
        );

        // events/list reflects exact grants and sorts by name.
        let lead_events: Vec<String> =
            lead_pipe.ask(&req(1, "events/list", json!({}), true))["result"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect();
        assert_eq!(lead_events, vec!["board.changed", "job.changed"]);

        let other_events: Vec<String> =
            other_pipe.ask(&req(2, "events/list", json!({}), true))["result"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect();
        assert_eq!(other_events, vec!["job.changed"]);

        // First poll on empty board -> 1 snapshot occurrence; second poll unchanged -> empty.
        let b0 = lead_pipe.ask(&req(
            3,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": null}),
            true,
        ));
        assert_eq!(b0["result"]["resultType"], "complete");
        assert_eq!(b0["result"]["nextPollMs"], 5_000);
        assert_eq!(b0["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(b0["result"]["events"][0]["data"]["count"], 0);
        let ev_empty_0 = b0["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        let bc0 = b0["result"]["cursor"].as_str().unwrap().to_string();

        let b0_same = lead_pipe.ask(&req(
            4,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc0}),
            true,
        ));
        assert_eq!(b0_same["result"]["events"], json!([]));

        // Creating a task fires board.changed (no task title leaked) with repeatable eventId.
        let mut create = task_forms::CreateArgs::line("SECRET_TASK_TITLE_ONE");
        create.brief.objective = "Verify board read projection".into();
        let created = door_owner_raw(socket, &place_json, "tasks.create", &create);
        let task_id_hex = created["task"].as_str().unwrap().to_string();
        let task_id: Id = serde_json::from_value(created["task"].clone()).unwrap();

        let b1 = lead_pipe.ask(&req(
            5,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc0}),
            true,
        ));
        assert!(!b1.to_string().contains("SECRET_TASK_TITLE"));
        assert_eq!(b1["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(b1["result"]["events"][0]["data"]["count"], 1);
        let ev1 = b1["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        let b1_repeat = lead_pipe.ask(&req(
            6,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc0}),
            true,
        ));
        assert_eq!(b1_repeat["result"]["events"][0]["eventId"], ev1);
        let bc1 = b1["result"]["cursor"].as_str().unwrap().to_string();

        // Revising ONLY the task line does NOT fire board.changed.
        let revise = task_forms::ReviseArgs {
            task: task_id,
            line: Some("SECRET_TASK_TITLE_TWO".into()),
            objective: None,
            intent: None,
            limits: None,
            read_first: None,
            done_means: None,
            ask_when: None,
            priority: None,
            expected: None,
            waits_on: None,
            open_to_take: None,
        };
        door_owner_raw(socket, &place_json, "tasks.revise", &revise);
        let b_revised = lead_pipe.ask(&req(
            7,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc1}),
            true,
        ));
        assert_eq!(b_revised["result"]["events"], json!([]));

        // Dispatching the task changes assignment/state -> fires board.changed.
        door_as_raw(
            socket,
            &lead.key,
            &place_json,
            "tasks.dispatch",
            &task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: task_id,
                    to: carrier.person,
                }],
            },
        );
        let b2 = lead_pipe.ask(&req(
            8,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc1}),
            true,
        ));
        assert_eq!(b2["result"]["events"].as_array().unwrap().len(), 1);
        let bc2 = b2["result"]["cursor"].as_str().unwrap().to_string();

        // Seat lacking tasks.list is refused on board.changed (even with lead's cursor).
        let ungranted_board = other_pipe.ask(&req(
            9,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc2}),
            true,
        ));
        assert!(ungranted_board.get("result").is_none() && ungranted_board["error"].is_object());

        // Arbitrary actor filter argument is rejected.
        let bad_filter = lead_pipe.ask(&req(
            10,
            "events/poll",
            json!({"name": "board.changed", "arguments": {"asked": carrier.person.to_hex()}}),
            true,
        ));
        assert!(bad_filter.get("result").is_none() && bad_filter["error"].is_object());

        // Prepare and place a bound GPU order on the dispatched task.
        let get_res = door_as_raw(
            socket,
            &lead.key,
            &place_json,
            "tasks.get",
            &task_forms::DispatchQuery {
                task: task_id,
                dispatch_view: true,
            },
        );
        let raw_get = hex::decode_vec(get_res["output_raw"].as_str().unwrap()).unwrap();
        let (prefix, len_bytes) = raw_get.split_last_chunk::<4>().unwrap();
        let tail_len = u32::from_le_bytes(*len_bytes) as usize;
        let assignment: gpu_forms::DispatchSeen =
            decode::<Option<gpu_forms::DispatchSeen>>(&prefix[prefix.len() - tail_len..]).unwrap();

        let ticket_id = test_id("order-ticket-1");
        let note_args = notes::forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: ticket:{}", ticket_id.to_hex()),
            text: format!("ticket:{}", ticket_id.to_hex()),
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        };
        let note_res = door_as_raw(socket, &lead.key, &place_json, "notes.create", &note_args);
        let request_note: Id = serde_json::from_value(note_res["output"]["note"].clone()).unwrap();

        let inputs = vec![("ledger".into(), file_hash(b"sample-input"))];
        let pin = gpu_forms::WorkloadPin {
            spec: b"PRIVATE_WORKLOAD_SPEC".to_vec(),
            scope_form: Name::new("local"),
            args: vec![
                "summarise".into(),
                "model-alpha".into(),
                "rev-1".into(),
                "total".into(),
                "ledger".into(),
                hex::encode(&inputs[0].1),
            ],
            request: gpu_forms::Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 128,
                ..Default::default()
            },
            network: gpu_forms::NETWORK_NONE,
            require: vec![],
            outputs: vec!["totals.txt".into()],
            retry_safe: false,
            resumable: false,
        };
        let pin_res = door_as_raw(socket, &lead.key, &place_json, "gpu.workload.pin", &pin);
        let workload: Id = serde_json::from_value(pin_res["output"]["workload"].clone()).unwrap();
        let machine: Id = serde_json::from_value(pin_res["receipt"]["machine"].clone()).unwrap();

        let ticket = gpu_forms::JobTicket {
            ticket: ticket_id,
            target: gpu_forms::ReturnPath {
                place,
                lead: lead.person,
                carrier: carrier.person,
                room,
                request: request_note,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: lead_grant,
            },
            assignment,
            need: "PRIVATE_TICKET_NEED".into(),
            prompt: "PRIVATE_PROMPT".into(),
            difficulty: gpu_forms::Difficulty::Easy,
            deliverable: "totals.txt".into(),
            budget: 500,
            unit: "steps".into(),
            deadline: Moment(now + 120_000),
            entry: "summarise".into(),
            inputs,
            model: "model-alpha".into(),
            revision: "rev-1".into(),
            rule: "total".into(),
            verdict_file: "totals.txt".into(),
            recipient: lead.person,
            order: gpu_forms::PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(1_000),
                limits: gpu_forms::Limits {
                    machines: vec![machine],
                    ..Default::default()
                },
                wishes: gpu_forms::Wishes::default(),
                class: gpu_forms::OrderClass::Normal,
                wait: gpu_forms::Wait::No,
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request_note),
            },
        };
        door_as_raw(
            socket,
            &lead.key,
            &place_json,
            "gpu.order.authorize",
            &ticket,
        );
        let placed = door_as_raw(
            socket,
            &carrier.key,
            &place_json,
            "gpu.order.place_bound",
            &gpu_forms::Redemption {
                ticket: ticket.ticket,
                request: ticket.target.request,
                expected: Some(ticket),
            },
        );
        let order_hex = placed["output"]["order"].as_str().unwrap().to_string();
        let order_id: Id = serde_json::from_value(placed["output"]["order"].clone()).unwrap();

        // Lead polls job.changed for its own placed order -> 1 snapshot, no private details.
        let j0 = lead_pipe.ask(&req(
            11,
            "events/poll",
            json!({"name": "job.changed", "arguments": {"order": order_hex}, "cursor": null}),
            true,
        ));
        let j0_text = j0.to_string();
        for forbidden in [
            "PRIVATE_WORKLOAD_SPEC",
            "PRIVATE_TICKET_NEED",
            "PRIVATE_PROMPT",
            "totals.txt",
            &machine.to_hex(),
        ] {
            assert!(
                !j0_text.contains(forbidden),
                "leaked {forbidden}: {j0_text}"
            );
        }
        assert_eq!(j0["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(j0["result"]["events"][0]["data"]["order"], order_hex);
        assert_eq!(j0["result"]["events"][0]["data"]["status"], "open");
        let jc0 = j0["result"]["cursor"].as_str().unwrap().to_string();

        let j0_same = lead_pipe.ask(&req(
            12,
            "events/poll",
            json!({"name": "job.changed", "arguments": {"order": order_hex}, "cursor": jc0}),
            true,
        ));
        assert_eq!(j0_same["result"]["events"], json!([]));

        // Another lead holding gpu.order.bound STILL cannot poll lead's order (door refuses -> error, never empty).
        let other_order = other_pipe.ask(&req(
            13,
            "events/poll",
            json!({"name": "job.changed", "arguments": {"order": order_hex}, "cursor": null}),
            true,
        ));
        assert!(other_order.get("result").is_none() && other_order["error"].is_object());
        let other_cursor = other_pipe.ask(&req(
            14,
            "events/poll",
            json!({"name": "job.changed", "arguments": {"order": order_hex}, "cursor": jc0}),
            true,
        ));
        assert!(other_cursor.get("result").is_none() && other_cursor["error"].is_object());

        // Cancelling the order fires job.changed with status "cancelled".
        door_as_raw(
            socket,
            &lead.key,
            &place_json,
            "gpu.order.cancel",
            &gpu_forms::CancelArgs {
                order: order_id,
                why: gpu_words::STOPPED,
                key: None,
            },
        );
        let j1 = lead_pipe.ask(&req(
            15,
            "events/poll",
            json!({"name": "job.changed", "arguments": {"order": order_hex}, "cursor": jc0}),
            true,
        ));
        assert_eq!(j1["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(j1["result"]["events"][0]["data"]["status"], "cancelled");

        // Cancelling the task returns the board to empty with a NEW eventId (generation distinguishes return)
        // and does not leak the deleted task id.
        door_owner_raw(
            socket,
            &place_json,
            "tasks.cancel",
            &task_forms::NoteArgs {
                task: task_id,
                text: "Done testing".into(),
                attempt: None,
            },
        );
        let b3 = lead_pipe.ask(&req(
            16,
            "events/poll",
            json!({"name": "board.changed", "arguments": {}, "cursor": bc2}),
            true,
        ));
        assert!(
            !b3.to_string().contains(&task_id_hex),
            "deleted id leaked: {b3}"
        );
        assert_eq!(b3["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(b3["result"]["events"][0]["data"]["count"], 0);
        let ev_empty_2 = b3["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(ev_empty_2, ev_empty_0);
    });
}
