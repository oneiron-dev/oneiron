//! End-to-end proof of the host's live WebSocket door (`oneiron`):
//! - Serves by default on loopback ephemeral port (`127.0.0.1:0`) with no CLI flag and no Setting.
//! - Publishes the bound address (`<keys>/ws-door` and `status["ws_door"]`) for same-machine clients.
//! - Admits any key-proved caller regardless of `Origin`, with no 4 MiB default cap, matching the
//!   Unix door's answers for both reads and writes.
//! - Live-rebinds with no restart when the risky `machine.ws_listen` Setting changes (TCP or Unix
//!   socket), survives a failed bind without stopping the host or Unix doors, and honors the
//!   persisted Setting after restart.
//! - Refuses every unverified upgrade with HTTP 401 before protocol switch and never lets a slow
//!   or idle connection block another connection's RPC.

use core_pack_api::base::hex;
use host_node::door::{self, OwnKey, RawAnswer, ws_client};
use proofs_host::program::{Home, PATIENCE, Seat, wait_for, word};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::thread;
use std::time::Duration;

fn free_loopback_addr() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr").to_string();
    drop(listener);
    addr
}

// The Setting succeeds even when the listener cannot bind. Only a fresh bind error for
// this exact address can explain a missing ws-door. Decode the OS code, not its wording.
fn bind_collision(home: &Home, addr: &str, mark: usize) -> bool {
    if door::ws_door_in(&home.machine.keys()).try_exists().unwrap() {
        return false;
    }
    let log = home.said_lines("host.ws: ");
    let [error] = &log[mark..] else {
        panic!("missing ws-door for {addr}: {:?}", &log[mark..]);
    };
    let prefix = format!("host.ws: failed to bind WebSocket door at {addr}: ");
    let code = error
        .strip_prefix(&prefix)
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.rsplit_once("(os error "))
        .and_then(|(_, code)| code.parse().ok());
    assert!(
        code.is_some_and(|n| io::Error::from_raw_os_error(n).kind() == io::ErrorKind::AddrInUse),
        "{error}"
    );
    true
}

fn rebind_explicit(home: &mut Home, restart: bool) -> String {
    for _ in 0..5 {
        let mark = home.said_lines("host.ws: ").len();
        let addr = free_loopback_addr();
        home.set_machine("machine.ws_listen", json!({"Text": addr}));
        if bind_collision(home, &addr, mark) {
            continue;
        }
        if restart {
            assert_eq!(home.ws_door(), addr);
            home.stop();
            assert!(
                !door::ws_door_in(&home.machine.keys()).exists(),
                "ws-door file removed when host stops"
            );
            let closed = TcpStream::connect(&addr).is_err();
            home.open();
            // A restart starts a new log. If another listener took the port while stopped,
            // repeat the whole persistence check, not just a live bind on the new host.
            if bind_collision(home, &addr, 0) {
                continue;
            }
            assert!(closed, "persisted port closed while host is stopped");
        }
        return addr;
    }
    panic!("explicit WebSocket port taken on all five attempts");
}

fn give_vault_powers(home: &Home, seat: &Seat, powers: &[&str]) {
    home.owner(
        "grant.give",
        json!({
            "holder": seat.holder(),
            "role": null,
            "powers": powers,
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
}

fn ws_call<S: Read + Write>(
    wire: &mut ws_client::Wire<S>,
    key: &OwnKey,
    id: u64,
    request: &Value,
) -> Value {
    let bytes = wire
        .call(key, id, request.to_string().as_bytes())
        .expect("WebSocket RPC answered");
    serde_json::from_slice(&bytes).expect("JSON-RPC reply")
}

fn raw_upgrade_request(host: &str, extra_headers: &str) -> String {
    let ws_key = format!("{}==", "A".repeat(22));
    format!(
        "GET /door HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         {extra_headers}\
         \r\n"
    )
}

fn read_http_response(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("read HTTP response");
    String::from_utf8(bytes).expect("UTF-8 HTTP response")
}

fn assert_http_401(raw: &str, context: &str) {
    let lower = raw.to_ascii_lowercase();
    assert!(
        raw.starts_with("HTTP/1.1 401 "),
        "{context}: expected HTTP 401 before protocol switch, got: {raw:?}"
    );
    let status_line = raw.lines().next().unwrap_or("");
    assert!(
        !status_line.contains("101"),
        "{context}: switched protocols: {raw:?}"
    );
    assert!(
        !lower.contains("sec-websocket-accept"),
        "{context}: emitted Sec-WebSocket-Accept on 401: {raw:?}"
    );
    assert!(
        !lower.contains("\r\nupgrade:"),
        "{context}: emitted Upgrade header on 401: {raw:?}"
    );
}

#[test]
fn a_content_length_of_101_is_not_a_protocol_switch() {
    let response = format!(
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 101\r\n\r\n{}",
        "x".repeat(101)
    );
    assert_http_401(&response, "unauthorized");
    let switch = "HTTP/1.1 101 Switching Protocols\r\n\r\n";
    assert!(std::panic::catch_unwind(|| assert_http_401(switch, "switch")).is_err());
}

#[test]
fn default_listener_serves_without_flags_or_setting_and_matches_unix_door() {
    // 1. Real `oneiron` started with NO WebSocket start argument and NO `machine.ws_listen` set.
    let home = Home::of_its_own(&[]);
    let ws_addr = home.ws_door();
    let parsed: SocketAddr = ws_addr.parse().expect("default ws-door is a SocketAddr");
    assert!(
        parsed.ip().is_loopback() && parsed.port() != 0,
        "expected loopback ephemeral port, got {ws_addr}"
    );
    assert_eq!(home.status["ws_door"], json!(ws_addr));
    let seats_status = door::ask(&home.seats, "status", &json!({})).expect("seats status");
    assert_eq!(seats_status["result"]["ws_door"], json!(ws_addr));

    // `machine.ws_listen` starts at its default `127.0.0.1:0` and is marked Risky.
    let setting = home.owner("setting.read", json!("machine.ws_listen"));
    assert_eq!(setting["value"], json!({"Text": "127.0.0.1:0"}));
    assert_eq!(setting["mark"], json!("Risky"));

    let mia = home.seat("mia");
    give_vault_powers(&home, &mia, &["memory.read", "memory.write"]);
    home.never_ask();
    let mia_key = mia.key();

    // Connect with a browser-style Origin header and no 4 MiB cap.
    let mut wire = home.connect_ws(&mia, &ws_addr, Some("https://app.example"));
    assert_eq!(wire.peer_decoders(), host_node::ws::decoders());

    // One read and one write over WebSocket, compared whole against the Unix seats door for Mia.
    let read_req = json!({
        "verb": "people.read_own",
        "args": null,
        "call": "ws-default-read",
    });
    let write_req = json!({
        "verb": "memory.put_record",
        "args": {
            "kind": "memory.record",
            "text": "planted basil by the south window",
            "fields": {},
            "source": "Observed",
            "level": 0,
            "written_from": [],
            "origin": b"ws-default-write-origin".to_vec(),
        },
        "place": home.place,
        "call": "ws-default-write",
    });

    let ws_read = ws_call(&mut wire, &mia_key, 1, &read_req);
    assert_eq!(ws_read["result"]["answer"], "done", "{ws_read}");
    assert_eq!(ws_read["result"]["output"], mia.id);
    let unix_read = home.tell_as(&mia, read_req);
    assert_eq!(ws_read["result"]["answer"], unix_read["result"]["answer"]);
    assert_eq!(ws_read["result"]["output"], unix_read["result"]["output"]);
    assert_eq!(
        ws_read["result"]["output_raw"],
        unix_read["result"]["output_raw"]
    );
    for field in [
        "actor", "for_whom", "verb", "call", "machine", "place", "proved", "under", "end", "acts",
        "changed", "word",
    ] {
        assert_eq!(
            ws_read["result"]["receipt"][field], unix_read["result"]["receipt"][field],
            "read receipt.{field} matches Unix door"
        );
    }

    let ws_write = ws_call(&mut wire, &mia_key, 2, &write_req);
    assert_eq!(ws_write["result"]["answer"], "done", "{ws_write}");
    let unix_write = home.tell_as(&mia, write_req);
    assert_eq!(ws_write["result"], unix_write["result"]);

    // Over 4 MiB of incompressible data travels cleanly in both directions with no default cap.
    let mut state = 1u64;
    let large: Vec<u8> = (0..((4 << 20) + 1024))
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 56) as u8
        })
        .collect();
    let echoed = wire.ping(99, &large).expect("over-4-MiB ping succeeds");
    assert_eq!(echoed, large);

    wire.close().expect("close wire");

    // Also verify starting `oneiron run <data> <keys>` with zero optional flags at all.
    let bare = Home::of_its_own(&[]);
    let bare_seat = bare.seat("bare");
    give_vault_powers(&bare, &bare_seat, &["memory.read"]);
    let mut bare = bare;
    bare.stop();
    let mut bare_proc = bare
        .program()
        .arg("run")
        .arg(bare.machine.data())
        .arg(bare.machine.keys())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start bare oneiron run");
    let bare_ws = wait_for("bare ws-door", || {
        assert!(bare_proc.try_wait().expect("state").is_none());
        door::read_ws_door(&bare.machine.keys()).ok()
    });
    let mut bare_wire = bare.connect_ws(&bare_seat, &bare_ws, None);
    let reply = ws_call(
        &mut bare_wire,
        &bare_seat.key(),
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "bare-read"}),
    );
    assert_eq!(reply["result"]["output"], bare_seat.id);
    bare_wire.close().expect("close bare wire");
    assert!(bare.run(["stop"]).status.success());
    assert!(bare_proc.wait().expect("bare exits").success());
    assert!(!door::ws_door_in(&bare.machine.keys()).exists());
}

#[test]
fn live_setting_change_rebinds_without_restart_and_persists_across_restart() {
    let mut home = Home::of_its_own(&[]);
    let initial_addr = home.ws_door();
    let mia = home.seat("mia");
    // Give Mia `setting.set` too: `machine.ws_listen` is Risky, so she must still be refused.
    give_vault_powers(&home, &mia, &["memory.read", "memory.write", "setting.set"]);
    let mia_key = mia.key();

    let attempted = home.call_as(
        &mia,
        &Value::Null,
        "setting.set",
        json!({
            "key": "machine.ws_listen",
            "place": {"Machine": home.status["machine"]},
            "value": {"Text": free_loopback_addr()},
        }),
    );
    assert_eq!(word(&attempted), "setting.risky_needs_owner");
    assert_eq!(home.ws_door(), initial_addr);

    // 1. Live rebind to an explicit TCP address with NO host restart.
    let explicit_1 = rebind_explicit(&mut home, false);
    assert_eq!(home.ws_door(), explicit_1);
    assert_eq!(
        home.ask("status", json!({}))["result"]["ws_door"],
        json!(explicit_1)
    );
    assert!(
        TcpStream::connect(&initial_addr).is_err(),
        "old ephemeral listener must be closed after live rebind"
    );

    let mut wire_1 = home.connect_ws(&mia, &explicit_1, Some("https://phone.example"));
    let reply_1 = ws_call(
        &mut wire_1,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "live-tcp-rebind"}),
    );
    assert_eq!(reply_1["result"]["output"], mia.id);
    wire_1.close().expect("close wire 1");

    // 2. Live rebind to a Unix socket path with NO host restart.
    let unix_ws = home.file("ws-live.sock");
    let unix_ws_str = unix_ws.to_string_lossy().into_owned();
    home.set_machine("machine.ws_listen", json!({"Text": unix_ws_str}));
    assert_eq!(home.ws_door(), unix_ws_str);
    let unix_stream = UnixStream::connect(&unix_ws).expect("connect Unix WS door");
    unix_stream
        .set_read_timeout(Some(PATIENCE))
        .expect("read timeout");
    unix_stream
        .set_write_timeout(Some(PATIENCE))
        .expect("write timeout");
    let mut unix_wire = ws_client::Wire::open_with_options(
        unix_stream,
        "ws://localhost/door",
        Some("https://mac.example"),
        &mia_key,
        None,
    )
    .expect("Unix WS handshake");
    let reply_unix = ws_call(
        &mut unix_wire,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "live-unix-rebind"}),
    );
    assert_eq!(reply_unix["result"]["output"], mia.id);
    unix_wire.close().expect("close unix wire");

    // 3. A failed bind (occupied port) logs without stopping the host or its Unix doors.
    let occupied = TcpListener::bind("127.0.0.1:0").expect("occupy port");
    let occupied_addr = occupied.local_addr().expect("occupied addr").to_string();
    let mark = home.said_lines("host.ws: ").len();
    home.set_machine("machine.ws_listen", json!({"Text": occupied_addr}));
    assert!(bind_collision(&home, &occupied_addr, mark));
    assert!(!unix_ws.exists(), "old Unix WS socket cleaned up on rebind");
    assert!(!door::ws_door_in(&home.machine.keys()).exists());
    let status_after_fail = home.ask("status", json!({}))["result"].clone();
    assert!(status_after_fail["ws_door"].is_null());
    assert_eq!(home.by(&mia, "people.read_own", Value::Null), mia.id);

    // 4. Rebind to an explicit persisted TCP address, restart the host, and verify persistence.
    let persisted = rebind_explicit(&mut home, true);
    drop(occupied);
    let restarted_status = home.ask("status", json!({}))["result"].clone();
    assert_eq!(restarted_status["ws_door"], json!(persisted));
    assert_eq!(home.ws_door(), persisted);

    let mut wire_after = home.connect_ws(&mia, &persisted, Some("https://app.example"));
    let reply_after = ws_call(
        &mut wire_after,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "after-restart-read"}),
    );
    assert_eq!(reply_after["result"]["answer"], "done");
    assert_eq!(reply_after["result"]["output"], mia.id);
    wire_after.close().expect("close wire after restart");
}

#[test]
fn unverified_upgrades_get_http_401_and_concurrent_connections_do_not_block() {
    let home = Home::of_its_own(&[]);
    let ws_addr = home.ws_door();
    let mia = home.seat("mia");
    let bob = home.seat("bob");
    give_vault_powers(&home, &mia, &["memory.read", "memory.write"]);
    give_vault_powers(&home, &bob, &["memory.read", "memory.write"]);
    home.never_ask();
    let mia_key = mia.key();
    let bob_key = bob.key();

    let rows_before = home.ask("rows_read", json!({}))["result"]["rows_read"].clone();

    // 1a. Raw RFC 6455 upgrade sent immediately without waiting for challenge (even with spoofed
    // connection/forwarded headers and Origin): HTTP 401 before protocol switch.
    {
        let mut stream = TcpStream::connect(&ws_addr).expect("connect raw");
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.set_write_timeout(Some(PATIENCE)).unwrap();
        let req = raw_upgrade_request(
            &ws_addr,
            "Origin: https://app.example\r\n\
             X-Connection-Id: spoof-owner\r\n\
             X-Forwarded-For: 127.0.0.1\r\n",
        );
        stream.write_all(req.as_bytes()).unwrap();
        stream.flush().unwrap();
        assert_http_401(&read_http_response(&mut stream), "raw immediate upgrade");
    }

    // 1b. Client reads challenge line, then sends HTTP upgrade with no X-Oneiron-Proof header.
    {
        let mut stream = TcpStream::connect(&ws_addr).expect("connect no proof");
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "received challenge line");
        let req = raw_upgrade_request(&ws_addr, "Origin: https://app.example\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        stream.flush().unwrap();
        assert_http_401(
            &read_http_response(&mut stream),
            "missing proof after challenge",
        );
    }

    // 1c. Client signs challenge with an unenrolled stranger key -> HTTP 401.
    let stranger_dir = home.file("stranger");
    let stranger_key = OwnKey::make(&stranger_dir).expect("stranger key");
    {
        let mut stream = TcpStream::connect(&ws_addr).expect("connect stranger");
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let challenge: Value = serde_json::from_str(&line).expect("challenge json");
        let caller = stranger_key.prove(&challenge).expect("stranger proves");
        let proof_hex = hex::encode(&serde_json::to_vec(&caller).unwrap());
        let req = raw_upgrade_request(&ws_addr, &format!("X-Oneiron-Proof: {proof_hex}\r\n"));
        stream.write_all(req.as_bytes()).unwrap();
        stream.flush().unwrap();
        assert_http_401(&read_http_response(&mut stream), "stranger key");
    }

    // 1d. Client replays a valid proof signed for a DIFFERENT connection's challenge -> HTTP 401.
    let captured_proof = {
        let s = TcpStream::connect(&ws_addr).expect("connect capture");
        s.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut line = String::new();
        BufReader::new(&s).read_line(&mut line).unwrap();
        let challenge: Value = serde_json::from_str(&line).expect("challenge json");
        let caller = mia_key.prove(&challenge).expect("mia proves");
        let proof_hex = hex::encode(&serde_json::to_vec(&caller).unwrap());
        drop(s);
        proof_hex
    };
    {
        let mut stream = TcpStream::connect(&ws_addr).expect("connect replay");
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let req = raw_upgrade_request(&ws_addr, &format!("X-Oneiron-Proof: {captured_proof}\r\n"));
        stream.write_all(req.as_bytes()).unwrap();
        stream.flush().unwrap();
        assert_http_401(&read_http_response(&mut stream), "replayed proof");
    }

    // Unverified attempts must never switch protocols or reach the Gate.
    assert_eq!(
        home.ask("rows_read", json!({}))["result"]["rows_read"],
        rows_before
    );

    // 2. Concurrent connections: an idle authenticated connection and a stalled raw TCP socket
    // must never block another connection's handshake or RPC calls.
    let mut idle_mia = home.connect_ws(&mia, &ws_addr, Some("https://idle.example"));
    let _stalled_raw = TcpStream::connect(&ws_addr).expect("stalled raw connection");

    let ws_addr_bob = ws_addr.clone();
    let bob_id = bob.id.clone();
    let bob_thread = thread::spawn(move || {
        let stream = TcpStream::connect(&ws_addr_bob).expect("bob connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        let mut wire = ws_client::Wire::open_with_options(
            stream,
            &format!("ws://{ws_addr_bob}/door"),
            Some("https://concurrent.example"),
            &bob_key,
            None,
        )
        .expect("bob handshake succeeds despite idle & stalled peers");
        for i in 1..=3u64 {
            let reply = ws_call(
                &mut wire,
                &bob_key,
                i,
                &json!({"verb": "people.read_own", "args": null, "call": format!("bob-concurrent-{i}")}),
            );
            assert_eq!(reply["result"]["answer"], "done");
            assert_eq!(reply["result"]["output"], bob_id);
        }
        wire.close().expect("bob close");
    });
    bob_thread.join().expect("bob concurrent thread succeeded");

    // Idle connection still works cleanly afterwards.
    let mia_reply = ws_call(
        &mut idle_mia,
        &mia_key,
        1,
        &json!({"verb": "people.read_own", "args": null, "call": "mia-after-idle"}),
    );
    assert_eq!(mia_reply["result"]["output"], mia.id);

    // Revoking Mia's key disconnects her on her next call without affecting Bob.
    home.owner(
        "people.remove_key",
        json!({"person": mia.id, "key": mia_key.public()}),
    );
    let raw = idle_mia
        .raw_call(
            &mia_key,
            2,
            "mia-after-revoke",
            json!({"verb": "people.read_own", "args": null, "call": "mia-after-revoke"})
                .to_string()
                .as_bytes(),
        )
        .expect("revoked call reply");
    let RawAnswer::Reached { line, .. } = raw else {
        panic!("expected refusal line before close, got {raw:?}");
    };
    let refused: Value = serde_json::from_slice(&line).expect("refusal json");
    assert_eq!(refused["error"]["data"]["word"], "people.key_not_bound");
    let after = idle_mia
        .raw_call(
            &mia_key,
            3,
            "mia-closed",
            json!({"verb": "people.read_own"}).to_string().as_bytes(),
        )
        .expect("closed connection returns NotReached");
    assert!(matches!(after, RawAnswer::NotReached { .. }));
}
