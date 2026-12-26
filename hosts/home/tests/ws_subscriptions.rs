//! End-to-end proof of live WebSocket subscriptions (`sub.open` / `sub.data` / `sub.close`)
//! on a real `oneiron` host using its default WebSocket door listener:
//! 1. Two open subscriptions (`talk.read.room` and `tasks.list`) receiving initial `sub.data`
//!    with `"commit": N`, concurrent with an RPC using the same numeric `id` (separate ID spaces),
//!    and clean refusal of non-read/write verbs.
//! 2. Causal ordering on the committing connection (`sub.data` leaves BEFORE `rpc.response`),
//!    automatic push when a second caller writes, zero pushes on commits elsewhere, and zero
//!    resends when a re-evaluated answer is identical.
//! 3. Zero writes during subscription evaluation (`vault.receipts` never self-loops and leaves
//!    `status.commit` unchanged).
//! 4. Refusal-as-answer keeping the subscription open across a later Grant, strict visibility
//!    isolation (private rooms and `writer_only` held rows never leak), and disconnect on key
//!    revocation.
//! 5. `sub.close` stopping further pushes, reconnect + re-open, and `door-client`'s
//!    holder-configured silence `beat` staying quiet on a live host and firing when the path goes
//!    silent.

use host_node::door::ws_client::sub::{Beat, Event, Update};
use host_node::door::ws_client::{TimeoutStream, Wire};
use proofs_host::program::{Home, PATIENCE, note, task, with, world};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const QUIET_WAIT: Duration = Duration::from_millis(250);

/// The longest a write's `gate.tick` may take to be pushed: the door's quiet time, then a commit
/// that waits for the disk. Only a run that fails waits this long.
const TICK_DEADLINE: Duration = Duration::from_secs(10);

fn room_read_req(room: &Value, place: &Value) -> Value {
    json!({
        "verb": "talk.read.room",
        "args": {"room": room, "after": null, "rows": 20},
        "place": place,
    })
}

fn tasks_list_req(place: &Value) -> Value {
    json!({
        "verb": "tasks.list",
        "args": {"asked": null, "origin": null, "role": null, "live_only": false, "count": 50},
        "place": place,
    })
}

fn notes_find_req(words: &str, place: &Value) -> Value {
    json!({
        "verb": "notes.find",
        "args": {"words": words, "kind": null, "count": 10},
        "place": place,
    })
}

fn receipts_req() -> Value {
    json!({
        "verb": "vault.receipts",
        "args": {
            "from": 0,
            "to": 9_999_999_999_999u64,
            "order": "newest",
            "size": 50,
        },
    })
}

fn next_sub<S: TimeoutStream>(wire: &mut Wire<S>, label: &str) -> Update {
    match wire
        .next_timeout(PATIENCE)
        .unwrap_or_else(|e| panic!("{label}: read failed: {e}"))
    {
        Some(Event::Sub(update)) => update,
        other => panic!("{label}: expected Event::Sub, got {other:?}"),
    }
}

fn assert_quiet<S: TimeoutStream>(wire: &mut Wire<S>, wait: Duration, label: &str) {
    let got = wire
        .next_timeout(wait)
        .unwrap_or_else(|e| panic!("{label}: wire errored while expecting silence: {e}"));
    assert_eq!(got, None, "{label}: expected no frame, got {got:?}");
}

fn turn_ids(body: &Value) -> Vec<Value> {
    body["result"]["output"]["turns"]
        .as_array()
        .expect("room turns array")
        .iter()
        .map(|t| t["turn"].clone())
        .collect()
}

fn task_lines(body: &Value) -> Vec<String> {
    body["result"]["output"]["tasks"]
        .as_array()
        .expect("tasks array")
        .iter()
        .map(|entry| entry[1]["line"].as_str().expect("task line").to_owned())
        .collect()
}

fn note_titles(body: &Value) -> Vec<String> {
    body["result"]["output"]
        .as_array()
        .expect("notes.find array")
        .iter()
        .map(|found| {
            found["note"]["title"]
                .as_str()
                .expect("note title")
                .to_owned()
        })
        .collect()
}

fn host_commit(home: &Home) -> u64 {
    home.ask("status", json!({}))["result"]["commit"]
        .as_u64()
        .expect("status commit")
}

/// The host's commit number once it holds still: the background `gate.tick` that earlier writes
/// left behind is committed. That tick waits until the door was quiet for 50 ms (`DOOR_QUIET`), and
/// any line at the door, a look of this one's too, cuts it short; but one runs whole at least every
/// 500 ms (`WHOLE_TICK_AT_LEAST`). So the number has to be found again by looks that span more than
/// that: a single one could be what held the tick back.
fn settle_host_commit(home: &Home) -> u64 {
    let began = Instant::now();
    let mut commit = host_commit(home);
    let mut found_again = 0;
    while found_again < 6 {
        thread::sleep(Duration::from_millis(120));
        let now_commit = host_commit(home);
        if now_commit == commit {
            found_again += 1;
            continue;
        }
        assert!(
            began.elapsed() < TICK_DEADLINE,
            "the host still commits after {TICK_DEADLINE:?}: {commit}, then {now_commit}"
        );
        (commit, found_again) = (now_commit, 0);
    }
    commit
}

/// Transparent raw TCP relay in front of the real `oneiron` WebSocket door that can be frozen on
/// demand to simulate a black-holed silent network path without closing either TCP endpoint.
struct FreezeProxy {
    addr: String,
    freeze: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FreezeProxy {
    fn start(target: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind proxy");
        let addr = listener.local_addr().expect("proxy addr").to_string();
        let freeze = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let freeze_t = Arc::clone(&freeze);
        let stop_t = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let Ok((client, _)) = listener.accept() else {
                return;
            };
            let Ok(server) = TcpStream::connect(&target) else {
                return;
            };
            let (c2s_f, s2c_f) = (Arc::clone(&freeze_t), Arc::clone(&freeze_t));
            let (c2s_s, s2c_s) = (Arc::clone(&stop_t), Arc::clone(&stop_t));
            let (c_read, s_write) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            let t1 = thread::spawn(move || relay_half(c_read, s_write, c2s_f, c2s_s));
            relay_half(server, client, s2c_f, s2c_s);
            let _ = t1.join();
        });
        Self {
            addr,
            freeze,
            stop,
            thread: Some(thread),
        }
    }

    fn freeze(&self) {
        self.freeze.store(true, Ordering::SeqCst);
    }
}

impl Drop for FreezeProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(&self.addr);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn relay_half(
    mut src: TcpStream,
    mut dst: TcpStream,
    freeze: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let _ = src.set_read_timeout(Some(Duration::from_millis(25)));
    let _ = dst.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 4096];
    while !stop.load(Ordering::SeqCst) {
        if freeze.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if freeze.load(Ordering::SeqCst) {
                    continue;
                }
                if dst.write_all(&buf[..n]).is_err() || dst.flush().is_err() {
                    break;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
    let _ = dst.shutdown(Shutdown::Write);
}

#[test]
fn subscriptions_push_in_causal_order_deduplicate_and_separate_id_spaces() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    home.plans();
    let ws_addr = home.ws_door();

    let mia = home.seat("mia");
    let bob = home.seat("bob");
    home.member(&mia);
    home.member(&bob);
    let mia_key = mia.key();

    let room_a = home.room(&[&mia]);
    let room_b_place = world();
    home.member_at(&mia, &room_b_place);
    home.member_at(&bob, &room_b_place);
    let room_b = home.owner_at(&room_b_place, "scope.make_room", Value::Null);
    for seat in [&mia, &bob] {
        home.owner_at(
            &room_b_place,
            "scope.add_to_room",
            json!({"room": room_b, "who": seat.id, "history": "Full", "role": null}),
        );
    }
    let other_world = world();
    home.member_at(&bob, &other_world);

    let mut wire = home.connect_ws(&mia, &ws_addr, Some("https://app.example"));

    // 1. Open two subscriptions (room_a read on id=1, tasks.list on id=2) and receive initial
    //    `sub.data` answers carrying top-level `"commit": N`.
    let room_sub_req = room_read_req(&room_a, &home.place);
    let tasks_sub_req = tasks_list_req(&home.place);
    wire.open_sub(&mia_key, 1, room_sub_req.to_string().as_bytes())
        .expect("open room sub");
    wire.open_sub(&mia_key, 2, tasks_sub_req.to_string().as_bytes())
        .expect("open tasks sub");

    let mut initial = BTreeMap::new();
    for _ in 0..2 {
        let u = next_sub(&mut wire, "initial snapshot");
        initial.insert(u.id, u);
    }
    let u_room = initial.remove(&1).expect("room initial sub.data");
    let u_tasks = initial.remove(&2).expect("tasks initial sub.data");
    let room_json = u_room.json().expect("room json");
    let tasks_json = u_tasks.json().expect("tasks json");
    assert_eq!(room_json["jsonrpc"], "2.0");
    assert_eq!(room_json["id"], 1);
    assert_eq!(room_json["commit"], json!(u_room.commit));
    assert!(u_room.commit > 0);
    assert_eq!(room_json["result"]["answer"], "done");
    assert_eq!(room_json["result"]["receipt"], Value::Null);
    assert!(turn_ids(&room_json).is_empty());

    assert_eq!(tasks_json["commit"], json!(u_tasks.commit));
    assert_eq!(tasks_json["result"]["answer"], "done");
    assert_eq!(tasks_json["result"]["receipt"], Value::Null);
    assert!(task_lines(&tasks_json).is_empty());

    // Refuse non-read / write call cleanly on `sub.open` without breaking the wire or writing. The
    // setup's own background `gate.tick` finishes first, so a commit after it is the refused call's.
    let commit_before_bad_sub = settle_host_commit(&home);
    let write_sub = json!({
        "verb": "tasks.create",
        "args": task("must not be created by sub.open"),
        "place": home.place,
    });
    wire.open_sub(&mia_key, 9, write_sub.to_string().as_bytes())
        .expect("send write sub.open");
    let bad_reply = next_sub(&mut wire, "refused write sub.open");
    assert_eq!(bad_reply.id, 9);
    assert_eq!(bad_reply.commit, commit_before_bad_sub);
    let bad_json = bad_reply.json().expect("write sub error json");
    assert_eq!(bad_json["error"]["data"]["word"], "gate.read_wrote");
    assert_eq!(host_commit(&home), commit_before_bad_sub);
    wire.close_sub(9).expect("close refused sub id cleanly");

    // 1b. Run an RPC using the EXACT SAME numeric id=1 as active subscription 1!
    let own_rpc = json!({
        "verb": "people.read_own",
        "args": null,
        "place": home.place,
        "call": "same-id-read",
    });
    wire.start_call(&mia_key, 1, own_rpc.to_string().as_bytes())
        .expect("rpc with id=1 alongside active sub id=1");
    match wire.next_timeout(PATIENCE).expect("rpc 1 answer") {
        Some(Event::Rpc { id, line }) => {
            assert_eq!(id, 1);
            let reply: Value = serde_json::from_slice(&line).expect("rpc json");
            assert_eq!(reply["result"]["answer"], "done", "{reply}");
            assert_eq!(reply["result"]["output"], mia.id);
        }
        other => panic!("expected Event::Rpc id=1, got {other:?}"),
    }

    // 2a. Causal ordering on the committing connection: Mia posts a turn into room_a using
    //     RPC id=1 (still same numeric id as sub id=1!). Updated `sub.data` for room_a MUST
    //     arrive STRICTLY BEFORE `rpc.response` of the post!
    let post_args = home.post(&room_a, "causal turn in room A", json!([]));
    let post_rpc = json!({
        "verb": "talk.turn.post",
        "args": post_args,
        "place": home.place,
        "call": "causal-post-a",
    });
    wire.start_call(&mia_key, 1, post_rpc.to_string().as_bytes())
        .expect("start talk.turn.post rpc id=1");

    let first = wire.next_timeout(PATIENCE).expect("first event after post");
    let second = wire
        .next_timeout(PATIENCE)
        .expect("second event after post");
    let (sub_after_post, rpc_after_post) = match (first, second) {
        (Some(Event::Sub(sub)), Some(Event::Rpc { id, line })) => (sub, (id, line)),
        other => panic!("causal order violated: expected Sub(1) BEFORE Rpc(1), got: {other:?}"),
    };
    assert_eq!(sub_after_post.id, 1);
    assert_eq!(rpc_after_post.0, 1);
    let post_reply: Value = serde_json::from_slice(&rpc_after_post.1).expect("post reply json");
    assert_eq!(post_reply["result"]["answer"], "done", "{post_reply}");
    let posted_turn = post_reply["result"]["output"]["turn"].clone();
    let room_after = sub_after_post.json().expect("updated room json");
    assert!(sub_after_post.commit > u_room.commit);
    assert_eq!(turn_ids(&room_after), vec![posted_turn]);

    // Posting into room_a did not wake tasks.list (sub 2).
    assert_quiet(&mut wire, QUIET_WAIT, "tasks sub quiet after room post");

    // 2b. Second caller (Bob) adds a task -> Mia's `tasks.list` subscription (id=2) receives
    //     `sub.data` automatically.
    home.by(
        &bob,
        "tasks.create",
        with(
            &task("Check the weather vane"),
            json!({"open_to_take": true}),
        ),
    );
    let tasks_update = next_sub(&mut wire, "tasks push from second caller");
    assert_eq!(tasks_update.id, 2);
    assert!(tasks_update.commit > sub_after_post.commit);
    let tasks_after = tasks_update.json().expect("updated tasks json");
    assert_eq!(
        task_lines(&tasks_after),
        vec!["Check the weather vane".to_owned()]
    );

    // 2c. Commits elsewhere send NOTHING:
    //     - A turn posted into a different room (room_b)
    //     - A task created in a different world (`other_world`)
    let post_b = json!({
        "placing": {
            "room": room_b,
            "thread": null,
            "head": null,
            "answers": null,
            "addressed": [],
            "once_for": null,
            "continues": null,
            "regenerates": null,
            "started_session": null,
        },
        "parts": [{"text": "turn in unrelated room B", "quote": null}],
        "end": "Complete",
    });
    home.call_as(&bob, &room_b_place, "talk.turn.post", post_b);
    home.call_as(
        &bob,
        &other_world,
        "tasks.create",
        with(&task("Task in other world"), json!({"open_to_take": true})),
    );
    assert_quiet(&mut wire, QUIET_WAIT, "commits elsewhere send nothing");

    // 2d. Identical re-evaluated answer is NOT resent:
    //     Creating a note writes to `memory.entity` at `home.place` (the same table+place
    //     `tasks.list` reads), so `tasks.list` re-evaluates to the identical task list and MUST
    //     NOT push a duplicate `sub.data`.
    home.note_by(
        &bob,
        "plan",
        "Unrelated Note",
        "This note shares memory.entity at home.place without changing tasks.list at all.",
        &[],
    );
    assert_quiet(&mut wire, QUIET_WAIT, "identical answer not resent");

    // 5a. `sub.close` stops further pushes.
    wire.close_sub(1).expect("close room sub");
    wire.close_sub(2).expect("close tasks sub");
    home.by(
        &mia,
        "talk.turn.post",
        home.post(&room_a, "turn posted after sub.close", json!([])),
    );
    home.by(
        &bob,
        "tasks.create",
        with(&task("Task after sub.close"), json!({"open_to_take": true})),
    );
    assert_quiet(&mut wire, QUIET_WAIT, "closed subs receive nothing");
    wire.close().expect("close initial wire");

    // 5b. Reconnect allows re-opening subscriptions and immediately sees all state written while
    //     disconnected.
    let mut reconnected = home.connect_ws(&mia, &ws_addr, Some("https://app.example"));
    reconnected
        .open_sub(&mia_key, 1, room_sub_req.to_string().as_bytes())
        .expect("re-open room sub after reconnect");
    let reopened = next_sub(&mut reconnected, "reopened room snapshot");
    assert_eq!(reopened.id, 1);
    let reopened_json = reopened.json().expect("reopened room json");
    assert_eq!(
        turn_ids(&reopened_json).len(),
        2,
        "reopened subscription sees both turns"
    );
    reconnected.close().expect("close reconnected wire");
}

#[test]
fn subscription_writes_zero_receipts_and_vault_receipts_does_not_self_loop() {
    let home = Home::with(&[]);
    home.never_ask();
    let ws_addr = home.ws_door();

    let owner = home.owner_key("owner-ws");
    let owner_key = owner.key();
    let mia = home.seat("mia");
    home.member(&mia);

    // Wait for any post-setup background `gate.tick` (after DOOR_QUIET=50ms) to finish so the
    // commit counter is quiescent before opening the subscription.
    let commit_before = settle_host_commit(&home);

    let mut wire = home.connect_ws(&owner, &ws_addr, Some("https://app.example"));
    wire.open_sub(&owner_key, 10, receipts_req().to_string().as_bytes())
        .expect("subscribe to vault.receipts");
    let initial = next_sub(&mut wire, "initial vault.receipts");
    assert_eq!(initial.id, 10);
    assert_eq!(
        initial.commit, commit_before,
        "opening vault.receipts subscription must write zero commits"
    );
    let init_json = initial.json().expect("initial receipts json");
    assert_eq!(init_json["result"]["answer"], "done", "{init_json}");
    assert_eq!(init_json["result"]["receipt"], Value::Null);
    let init_verbs: Vec<&str> = init_json["result"]["output"]["receipts"]
        .as_array()
        .expect("receipts list")
        .iter()
        .filter_map(|r| r["verb"].as_str())
        .collect();
    assert!(!init_verbs.is_empty());
    assert!(
        !init_verbs.contains(&"vault.receipts"),
        "subscription evaluation must never write a vault.receipts receipt: {init_verbs:?}"
    );

    // Must not self-loop and must not advance commit count.
    assert_quiet(&mut wire, QUIET_WAIT, "vault.receipts does not self-loop");
    assert_eq!(
        host_commit(&home),
        commit_before,
        "commit number stays unchanged after zero-write subscription evaluation"
    );

    // One real core write (`memory.put_record`, no background pack jobs) commits one receipt ->
    // `vault.receipts` pushes it, writes zero receipts of its own, and stops.
    home.by(
        &mia,
        "memory.put_record",
        json!({
            "kind": "memory.record",
            "text": "single record triggering vault.receipts push",
            "fields": {},
            "source": "Observed",
            "level": 0,
            "written_from": [],
            "origin": b"vault-receipts-sub-trigger".to_vec(),
        }),
    );
    let after = next_sub(&mut wire, "vault.receipts after real act");
    assert_eq!(after.id, 10);
    assert_eq!(
        after.commit,
        commit_before + 1,
        "only the single real write committed; subscription evaluation wrote nothing"
    );
    let after_json = after.json().expect("after receipts json");
    let verbs: Vec<&str> = after_json["result"]["output"]["receipts"]
        .as_array()
        .expect("receipts list")
        .iter()
        .filter_map(|r| r["verb"].as_str())
        .collect();
    assert!(
        verbs.contains(&"memory.put_record"),
        "expected memory.put_record receipt in pushed page: {verbs:?}"
    );
    assert!(
        !verbs.contains(&"vault.receipts"),
        "re-evaluating vault.receipts must write zero receipts: {verbs:?}"
    );
    // The first whole tick after the write passes the Gate's own feed reader over the record in one
    // commit, `gate.tick`. How soon it lands hangs on the disk, so its push is waited for; assert
    // it is only `gate.tick` (never `vault.receipts`) and then silent.
    let tick_push = match wire
        .next_timeout(TICK_DEADLINE)
        .expect("post-write tick check")
    {
        Some(Event::Sub(push)) => push,
        other => panic!(
            "no `gate.tick` push within {TICK_DEADLINE:?} of the write, got {other:?}: \
             the last push, of commit {}, held {verbs:?}, and the host is at commit {}",
            after.commit,
            host_commit(&home)
        ),
    };
    let tick_json = tick_push.json().expect("tick json");
    let tick_verbs: Vec<&str> = tick_json["result"]["output"]["receipts"]
        .as_array()
        .expect("receipts list")
        .iter()
        .filter_map(|r| r["verb"].as_str())
        .collect();
    assert_eq!(
        tick_verbs.first().copied(),
        Some("gate.tick"),
        "unexpected post-write receipt: {tick_verbs:?}"
    );
    assert!(
        !tick_verbs.contains(&"vault.receipts"),
        "no vault.receipts receipt may ever be written: {tick_verbs:?}"
    );
    assert_quiet(&mut wire, QUIET_WAIT, "vault.receipts quiet after push");
    assert_eq!(host_commit(&home), tick_push.commit);
    wire.close().expect("close owner wire");
}

#[test]
fn refusal_stays_open_until_grant_held_rows_never_leak_and_revoked_key_disconnects() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    home.plans();
    let ws_addr = home.ws_door();

    let mia = home.seat("mia");
    home.member(&mia);
    let mia_key = mia.key();

    // Private room containing only Mia (not Cara).
    let mia_room = home.room(&[&mia]);
    home.by(
        &mia,
        "talk.turn.post",
        home.post(&mia_room, "Mia private room message", json!([])),
    );

    // Mia creates ONE public note and ONE `writer_only` held note (`notes.private_note`).
    home.note_by(
        &mia,
        "plan",
        "Public Bulletin",
        "Sunflower public bulletin visible to any member granted notes.find in this world.",
        &[],
    );
    let private_args = with(
        &note(
            "plan",
            "Mia Secret Diary",
            "Obsidian writer-only secret diary held exclusively for Mia and never leaked.",
            &[],
        ),
        json!({"source": "Observed", "overrides": {"level": "writer_only"}}),
    );
    home.by(&mia, "notes.create", private_args);

    // Cara has NO Grants yet!
    let cara = home.seat("cara");
    let cara_key = cara.key();
    let mut cara_wire = home.connect_ws(&cara, &ws_addr, Some("https://app.example"));

    // Cara subscribes BEFORE receiving any Grant:
    //   id=1: notes.find("sunflower") — public note
    //   id=2: notes.find("obsidian")  — Mia's writer_only held note
    //   id=3: talk.read.room(mia_room) — room Cara is NOT on the roster of
    cara_wire
        .open_sub(
            &cara_key,
            1,
            notes_find_req("sunflower", &home.place)
                .to_string()
                .as_bytes(),
        )
        .expect("open cara public note sub");
    cara_wire
        .open_sub(
            &cara_key,
            2,
            notes_find_req("obsidian", &home.place)
                .to_string()
                .as_bytes(),
        )
        .expect("open cara secret note sub");
    cara_wire
        .open_sub(
            &cara_key,
            3,
            room_read_req(&mia_room, &home.place).to_string().as_bytes(),
        )
        .expect("open cara private room sub");

    let mut refused = BTreeMap::new();
    for _ in 0..3 {
        let u = next_sub(&mut cara_wire, "initial refused sub.data");
        refused.insert(u.id, u);
    }
    for id in [1u64, 2, 3] {
        let u = &refused[&id];
        let body = u.json().expect("refusal json");
        assert_eq!(body["commit"], json!(u.commit));
        assert_eq!(
            body["error"]["data"]["word"], "grant.missing_power",
            "sub {id} expected grant.missing_power: {body}"
        );
        assert_eq!(body["error"]["data"]["receipt"], Value::Null);
    }

    // Owner now grants Cara read powers at `home.place`: all 3 subscriptions stay open and
    // automatically push the newly authorized answers!
    home.give(
        cara.holder(),
        &["memory.read", "notes.find", "talk.read.room"],
    );

    let mut permitted = BTreeMap::new();
    for _ in 0..3 {
        let u = next_sub(&mut cara_wire, "post-grant sub.data");
        permitted.insert(u.id, u);
    }
    let pub_body = permitted[&1].json().expect("public note push");
    assert_eq!(pub_body["result"]["answer"], "done", "{pub_body}");
    assert_eq!(note_titles(&pub_body), vec!["Public Bulletin".to_owned()]);

    // Mia's held `writer_only` row MUST NEVER leak to Cara!
    let sec_body = permitted[&2].json().expect("secret note push");
    assert_eq!(sec_body["result"]["answer"], "done", "{sec_body}");
    assert!(
        note_titles(&sec_body).is_empty(),
        "held writer_only note leaked to Cara: {sec_body}"
    );

    // Mia's private room turns MUST NEVER leak to Cara (who is not on the roster)!
    let room_body = permitted[&3].json().expect("private room push");
    assert_eq!(room_body["result"]["answer"], "done", "{room_body}");
    assert!(
        turn_ids(&room_body).is_empty(),
        "private room turns leaked to non-member Cara: {room_body}"
    );

    // Mia writes a SECOND `writer_only` held note and posts again in `mia_room`:
    // Cara receives NOTHING, while Mia's own subscription DOES see Mia's own held notes!
    let mut mia_wire = home.connect_ws(&mia, &ws_addr, Some("https://app.example"));
    mia_wire
        .open_sub(
            &mia_key,
            1,
            notes_find_req("obsidian", &home.place)
                .to_string()
                .as_bytes(),
        )
        .expect("open mia own secret note sub");
    let mia_init = next_sub(&mut mia_wire, "mia own held note initial");
    assert_eq!(
        note_titles(&mia_init.json().unwrap()),
        vec!["Mia Secret Diary".to_owned()]
    );

    let second_private = with(
        &note(
            "plan",
            "Mia Second Diary",
            "Another obsidian writer-only secret entry belonging only to Mia.",
            &[],
        ),
        json!({"source": "Observed", "overrides": {"level": "writer_only"}}),
    );
    home.by(&mia, "notes.create", second_private);
    home.by(
        &mia,
        "talk.turn.post",
        home.post(&mia_room, "Second private room message", json!([])),
    );

    let mia_updated = next_sub(&mut mia_wire, "mia own held note push");
    let mut mia_titles = note_titles(&mia_updated.json().unwrap());
    mia_titles.sort();
    assert_eq!(
        mia_titles,
        vec!["Mia Second Diary".to_owned(), "Mia Secret Diary".to_owned()]
    );
    assert_quiet(
        &mut cara_wire,
        QUIET_WAIT,
        "Cara receives neither held notes nor private room turns",
    );

    // Revoking Cara's key pushes `people.key_not_bound` and closes Cara's connection.
    home.owner(
        "people.remove_key",
        json!({"person": cara.id, "key": cara_key.public()}),
    );
    let revoked = next_sub(&mut cara_wire, "revoked key refusal push");
    let revoked_json = revoked.json().expect("revoked json");
    assert_eq!(
        revoked_json["error"]["data"]["word"], "people.key_not_bound",
        "{revoked_json}"
    );
    let closed_err = cara_wire
        .next_timeout(PATIENCE)
        .expect_err("connection closes after key revocation");
    assert_eq!(closed_err.kind(), io::ErrorKind::UnexpectedEof);

    mia_wire.close().expect("close mia wire");
}

#[test]
fn door_client_holder_configured_silence_beat_fires_when_path_goes_silent() {
    let home = Home::with(&["tasks"]);
    home.never_ask();
    let ws_addr = home.ws_door();
    let mia = home.seat("mia");
    home.member(&mia);
    let mia_key = mia.key();

    // Connect through a transparent raw TCP relay to the REAL `oneiron` WebSocket door with a
    // holder-configured silence threshold (240 ms, NOT hardcoded).
    let proxy = FreezeProxy::start(ws_addr);
    let threshold = Duration::from_millis(240);
    let beat = Beat::with_interval(threshold, Duration::from_millis(60)).expect("valid beat");
    let mut wire =
        home.connect_ws_with_beat(&mia, &proxy.addr, Some("https://app.example"), Some(beat));

    wire.open_sub(
        &mia_key,
        1,
        tasks_list_req(&home.place).to_string().as_bytes(),
    )
    .expect("open tasks sub through proxy");
    let initial = next_sub(&mut wire, "initial tasks through proxy");
    assert_eq!(initial.id, 1);

    // While live `oneiron` is reachable and idle for > 2x `silent_after`, pings keep the path
    // alive and `Event::Silent` MUST NOT fire!
    assert_quiet(
        &mut wire,
        Duration::from_millis(550),
        "live oneiron answering pings must not fire Silent",
    );

    // Freeze the path (no bytes cross, TCP stays open): holder-configured silence `beat` MUST
    // fire right around the configured 240 ms threshold.
    proxy.freeze();
    let began = Instant::now();
    let event = wire.next().expect("beat notifies holder of silence");
    let elapsed = began.elapsed();
    assert_eq!(event, Event::Silent);
    assert!(
        elapsed < Duration::from_secs(2),
        "holder-configured 240ms silence threshold fired too late: {elapsed:?}"
    );
    let _ = wire.close();
}
