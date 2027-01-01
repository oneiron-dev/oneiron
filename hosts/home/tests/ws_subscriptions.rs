//! Drive the real WebSocket door. The wire id is independent of the inner JSON-RPC id.
use host_node::door::OwnKey;
use host_node::door::ws_client::Wire;
use host_node::door::ws_client::sub::{Beat, Event};
use proofs_host::program::{Home, PATIENCE, Seat, note, output, task, text, with, word, world};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TICK_DEADLINE: Duration = Duration::from_secs(10);
const ORIGIN: Option<&str> = Some("https://app.example");

struct Feed<'a> {
    wire: Wire<TcpStream>,
    key: OwnKey,
    place: &'a Value,
}

struct Page {
    commit: u64,
    body: Value,
}

impl Page {
    fn output(&self) -> &Value {
        let result = &self.body["result"];
        assert_eq!(result["answer"], "done", "{}", self.body);
        assert_eq!(result["receipt"], Value::Null);
        &result["output"]
    }

    fn titles(&self) -> Vec<&str> {
        self.output()
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| text(&entry["note"]["title"]))
            .collect()
    }

    fn turns(&self) -> Vec<&Value> {
        self.output()["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| &t["turn"])
            .collect()
    }

    fn receipts(&self) -> Vec<&str> {
        let verbs: Vec<_> = self.output()["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["verb"].as_str())
            .collect();
        assert!(!verbs.contains(&"vault.receipts"), "{verbs:?}");
        verbs
    }
}

impl<'a> Feed<'a> {
    fn new(home: &'a Home, seat: &Seat) -> Self {
        Self {
            wire: home.connect_ws(seat, &home.ws_door(), ORIGIN),
            key: seat.key(),
            place: &home.place,
        }
    }

    fn subscribe(&mut self, id: u64, request: Value) {
        self.wire
            .open_sub(&self.key, id, request.to_string().as_bytes())
            .unwrap();
    }

    fn watch(&mut self, id: u64, verb: &str, args: Value) {
        self.subscribe(id, json!({"verb":verb,"args":args,"place":self.place}));
    }

    fn room(&mut self, id: u64, room: &Value) {
        self.watch(
            id,
            "talk.read.room",
            json!({"room":room, "after":null, "rows":20}),
        );
    }

    fn tasks(&mut self, id: u64) {
        self.watch(
            id,
            "tasks.list",
            json!({"asked":null, "origin":null, "role":null, "live_only":false, "count":50}),
        );
    }

    fn find(&mut self, id: u64, words: &str) {
        self.watch(
            id,
            "notes.find",
            json!({"words":words, "kind":null, "count":10}),
        );
    }

    fn start(&mut self, id: u64, verb: &str, args: Value, call: &str) {
        let request = json!({"verb":verb,"args":args,"place":self.place,"call":call});
        self.wire
            .start_call(&self.key, id, request.to_string().as_bytes())
            .unwrap();
    }

    #[track_caller]
    fn reply(&mut self, expected: u64) -> Value {
        let event = self.wire.next_timeout(PATIENCE).unwrap();
        let Some(Event::Rpc { id, line }) = event else {
            panic!("expected rpc.response, got {event:?}")
        };
        assert_eq!(id, expected);
        output(serde_json::from_slice(&line).unwrap())
    }

    #[track_caller]
    fn update(&mut self, timeout: Duration) -> (u64, Page) {
        let event = self.wire.next_timeout(timeout).unwrap();
        let Some(Event::Sub(update)) = event else {
            panic!("expected sub.data, got {event:?}")
        };
        let body = update.json().unwrap();
        assert_eq!(body["jsonrpc"], "2.0");
        assert_eq!(body["id"], 1);
        assert_eq!(body["commit"], update.commit);
        (
            update.id,
            Page {
                commit: update.commit,
                body,
            },
        )
    }

    // Simultaneous snapshots may arrive in either order. Duplicates cannot replace missing ids.
    #[track_caller]
    fn snapshots<const N: usize>(&mut self, ids: [u64; N]) -> [Page; N] {
        let mut got = BTreeMap::from(ids.map(|_| self.update(PATIENCE)));
        ids.map(|id| {
            got.remove(&id)
                .unwrap_or_else(|| panic!("no update for subscription {id}"))
        })
    }

    #[track_caller]
    fn quiet(&mut self) {
        assert_eq!(
            self.wire.next_timeout(Duration::from_millis(250)).unwrap(),
            None
        );
    }
}

fn host_commit(home: &Home) -> u64 {
    home.ask("status", json!({}))["result"]["commit"]
        .as_u64()
        .unwrap()
}

// A status read resets the 50 ms quiet timer. Span more than a whole 500 ms forced tick.
fn settle_host_commit(home: &Home) -> u64 {
    let began = Instant::now();
    let mut commit = host_commit(home);
    let mut stable = 0;
    while stable < 6 {
        thread::sleep(Duration::from_millis(120));
        let observed = host_commit(home);
        if observed == commit {
            stable += 1;
        } else {
            assert!(
                began.elapsed() < TICK_DEADLINE,
                "unstable host: {commit} then {observed}"
            );
            (commit, stable) = (observed, 0);
        }
    }
    commit
}

#[test]
fn subscriptions_push_in_causal_order_deduplicate_and_separate_id_spaces() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    home.plans();
    let mia = home.seat("mia");
    let bob = home.seat("bob");
    let elsewhere = world();
    let other_world = world();
    home.member_at(&bob, &other_world);
    for seat in [&mia, &bob] {
        home.member(seat);
        home.member_at(seat, &elsewhere);
    }
    let room_b = home.room_at(&elsewhere, &[&mia, &bob]).id;
    let room_a = home.room(&[&mia]);
    let mut feed = Feed::new(&home, &mia);
    feed.room(1, &room_a);
    feed.tasks(2);
    let [room, tasks] = feed.snapshots([1, 2]);
    assert!(room.commit > 0);
    assert!(room.turns().is_empty());
    assert_eq!(tasks.output()["tasks"], json!([]));

    let before = settle_host_commit(&home);
    feed.watch(9, "tasks.create", task("must not be created by sub.open"));
    let [refusal] = feed.snapshots([9]);
    assert_eq!(refusal.commit, before);
    assert_eq!(word(&refusal.body), "gate.read_wrote");
    assert_eq!(host_commit(&home), before);
    feed.wire.close_sub(9).unwrap();

    // RPC 1 shares a wire id with subscription 1. The push must precede its committing reply.
    feed.start(1, "people.read_own", Value::Null, "same-id-read");
    assert_eq!(feed.reply(1), mia.id);
    let post = |room: &Value, words| home.post(room, words, json!([]));
    feed.start(
        1,
        "talk.turn.post",
        post(&room_a, "causal turn in room A"),
        "causal-post-a",
    );
    let [updated] = feed.snapshots([1]);
    let answer = feed.reply(1);
    assert!(updated.commit > room.commit);
    assert_eq!(updated.turns(), [&answer["turn"]]);
    feed.quiet();

    let open_task = |line| with(&task(line), json!({"open_to_take":true}));
    let line = "Check the weather vane";
    home.by(&bob, "tasks.create", open_task(line));
    let [tasks] = feed.snapshots([2]);
    assert!(tasks.commit > updated.commit);
    let [only] = tasks.output()["tasks"].as_array().unwrap().as_slice() else {
        panic!("expected one task")
    };
    assert_eq!(only[1]["line"], line);

    let other_post = home.post_at(&elsewhere, &room_b, "turn in unrelated room B", json!([]));
    home.call_as(&bob, &elsewhere, "talk.turn.post", other_post);
    home.call_as(
        &bob,
        &other_world,
        "tasks.create",
        open_task("Task in other world"),
    );
    feed.quiet();

    // A note invalidates the same memory.entity read without changing the task list.
    home.note_by(
        &bob,
        "plan",
        "Unrelated Note",
        "Same table, different entity",
        &[],
    );
    feed.quiet();

    for id in [1, 2] {
        feed.wire.close_sub(id).unwrap();
    }
    home.by(
        &mia,
        "talk.turn.post",
        post(&room_a, "turn posted after sub.close"),
    );
    home.by(&bob, "tasks.create", open_task("Task after sub.close"));
    feed.quiet();
    feed.wire.close().unwrap();

    let mut reopened = Feed::new(&home, &mia);
    reopened.room(1, &room_a);
    let [page] = reopened.snapshots([1]);
    assert_eq!(page.turns().len(), 2);
    reopened.wire.close().unwrap();
}

#[test]
fn subscription_writes_zero_receipts_and_vault_receipts_does_not_self_loop() {
    let home = Home::with(&[]);
    home.never_ask();
    let owner = home.owner_key("owner-ws");
    let mia = home.seat("mia");
    home.member(&mia);
    let before = settle_host_commit(&home);
    let mut feed = Feed::new(&home, &owner);
    feed.subscribe(
        10,
        json!({"verb":"vault.receipts",
        "args":{"from":0,"to":9_999_999_999_999u64,"order":"newest","size":50}}),
    );
    let [initial] = feed.snapshots([10]);
    assert_eq!(initial.commit, before);
    assert!(!initial.receipts().is_empty());
    feed.quiet();
    assert_eq!(host_commit(&home), before);

    home.by(
        &mia,
        "memory.put_record",
        json!({
            "kind":"memory.record", "text":"single record triggering vault.receipts push",
            "fields":{}, "source":"Observed", "level":0, "written_from":[],
            "origin":b"vault-receipts-sub-trigger".to_vec()
        }),
    );
    let [after] = feed.snapshots([10]);
    assert_eq!(after.commit, before + 1);
    assert!(after.receipts().contains(&"memory.put_record"));

    // The Gate's background feed reader also commits once after a write.
    let (id, tick) = feed.update(TICK_DEADLINE);
    assert_eq!(id, 10);
    assert_eq!(tick.receipts().first(), Some(&"gate.tick"));
    feed.quiet();
    assert_eq!(host_commit(&home), tick.commit);
    feed.wire.close().unwrap();
}

#[test]
fn refusal_stays_open_until_grant_held_rows_never_leak_and_revoked_key_disconnects() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    home.plans();
    let mia = home.seat("mia");
    home.member(&mia);
    let room = home.room(&[&mia]);
    let post = |words| home.by(&mia, "talk.turn.post", home.post(&room, words, json!([])));
    let diary = |title| {
        let private = with(
            &note("plan", title, "Obsidian writer-only secret diary", &[]),
            json!({"source":"Observed","overrides":{"level":"writer_only"}}),
        );
        home.by(&mia, "notes.create", private);
    };
    post("Mia private room message");
    home.note_by(
        &mia,
        "plan",
        "Public Bulletin",
        "Sunflower public bulletin",
        &[],
    );
    diary("Mia Secret Diary");

    let cara = home.seat("cara");
    let mut guest = Feed::new(&home, &cara);
    guest.find(1, "sunflower");
    guest.find(2, "obsidian");
    guest.room(3, &room);
    for page in guest.snapshots([1, 2, 3]) {
        assert_eq!(word(&page.body), "grant.missing_power");
        assert_eq!(page.body["error"]["data"]["receipt"], Value::Null);
    }
    home.give(
        cara.holder(),
        &["memory.read", "notes.find", "talk.read.room"],
    );
    let [public, private, turns] = guest.snapshots([1, 2, 3]);
    assert_eq!(public.titles(), ["Public Bulletin"]);
    assert!(private.titles().is_empty());
    assert!(turns.turns().is_empty());

    let mut author = Feed::new(&home, &mia);
    author.find(1, "obsidian");
    let [initial] = author.snapshots([1]);
    assert_eq!(initial.titles(), ["Mia Secret Diary"]);
    diary("Mia Second Diary");
    post("Second private room message");
    let [after] = author.snapshots([1]);
    let mut titles = after.titles();
    titles.sort();
    assert_eq!(titles, ["Mia Second Diary", "Mia Secret Diary"]);
    guest.quiet();

    home.owner(
        "people.remove_key",
        json!({"person":cara.id,"key":guest.key.public()}),
    );
    let (_, revoked) = guest.update(PATIENCE);
    assert_eq!(word(&revoked.body), "people.key_not_bound");
    let error = guest
        .wire
        .next_timeout(PATIENCE)
        .expect_err("connection closed on revocation");
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    author.wire.close().unwrap();
}

// Keep both sockets open while dropping traffic in both directions.
#[derive(Default)]
struct Relay {
    frozen: AtomicBool,
    stop: AtomicBool,
}

impl Relay {
    fn copy(&self, mut src: TcpStream, mut dst: TcpStream) {
        src.set_read_timeout(Some(Duration::from_millis(25)))
            .unwrap();
        dst.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut buf = [0u8; 4096];
        while !self.stop.load(Ordering::SeqCst) {
            match src.read(&mut buf) {
                Ok(0) => break,
                Ok(_) if self.frozen.load(Ordering::SeqCst) => continue,
                Ok(n) if dst.write_all(&buf[..n]).is_err() => break,
                Ok(_) => (),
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
}

struct FreezeProxy {
    addr: String,
    relay: Arc<Relay>,
    thread: Option<JoinHandle<()>>,
}

impl FreezeProxy {
    fn start(target: String) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let relay = Arc::new(Relay::default());
        let run = relay.clone();
        let thread = thread::spawn(move || {
            let (client, _) = listener.accept().unwrap();
            if run.stop.load(Ordering::SeqCst) {
                return;
            }
            let server = TcpStream::connect(target).unwrap();
            let from_client = client.try_clone().unwrap();
            let to_server = server.try_clone().unwrap();
            thread::scope(|scope| {
                scope.spawn(|| run.copy(from_client, to_server));
                run.copy(server, client);
            });
        });
        Self {
            addr,
            relay,
            thread: Some(thread),
        }
    }
}

impl Drop for FreezeProxy {
    fn drop(&mut self) {
        self.relay.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(&self.addr);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[test]
fn door_client_holder_configured_silence_beat_fires_when_path_goes_silent() {
    let home = Home::with(&["tasks"]);
    home.never_ask();
    let mia = home.seat("mia");
    home.member(&mia);
    let proxy = FreezeProxy::start(home.ws_door());
    let threshold = Duration::from_millis(240);
    let beat = Beat::with_interval(threshold, Duration::from_millis(60)).unwrap();
    let mut feed = Feed {
        wire: home.connect_ws_with_beat(&mia, &proxy.addr, ORIGIN, Some(beat)),
        key: mia.key(),
        place: &home.place,
    };
    feed.tasks(1);
    feed.snapshots([1]);
    assert_eq!(
        feed.wire.next_timeout(Duration::from_millis(550)).unwrap(),
        None
    );
    proxy.relay.frozen.store(true, Ordering::SeqCst);
    let began = Instant::now();
    assert_eq!(feed.wire.next().unwrap(), Event::Silent);
    assert!(began.elapsed() < Duration::from_secs(2));
    let _ = feed.wire.close();
}
