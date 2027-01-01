//! Compare the running host's WebSocket and Unix doors before and after a live rebind.

use crate::mcp_wire::{connect, free_loopback_addr};
use core_pack_api::base::hex;
use host_node::door::{self, OwnKey, RawAnswer, ws_client};
use proofs_host::program::{Home, PATIENCE, Seat, output, wait_for, word};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::process::Stdio;

use std::time::Duration;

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
        let addr = free_loopback_addr().to_string();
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

fn read_own(call: &str) -> Value {
    json!({"verb":"people.read_own", "args":null, "call":call})
}

fn identify<S: Read + Write>(wire: &mut ws_client::Wire<S>, seat: &Seat, id: u64, call: &str) {
    let reply = ws_call(wire, &seat.key(), id, &read_own(call));
    assert_eq!(output(reply), seat.id);
}

fn answers<S: Read + Write>(mut wire: ws_client::Wire<S>, seat: &Seat, call: &str) {
    identify(&mut wire, seat, 1, call);
    wire.close().unwrap();
}

#[test]
fn default_listener_serves_without_flags_or_setting_and_matches_unix_door() {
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

    let mut wire = home.connect_ws(&mia, &ws_addr, Some("https://app.example"));
    assert_eq!(wire.peer_decoders(), host_node::ws::decoders());
    let read_req = read_own("ws-default-read");
    let ws = ws_call(&mut wire, &mia_key, 1, &read_req);
    let unix = home.tell_as(&mia, read_req);
    let (web, local) = (&ws["result"], &unix["result"]);
    assert_eq!(web["answer"], "done");
    assert_eq!(web["output"], mia.id);
    for field in ["answer", "output", "output_raw"] {
        assert_eq!(web[field], local[field], "{field}");
    }
    for field in [
        "actor", "for_whom", "verb", "call", "machine", "place", "proved", "under", "end", "acts",
        "changed", "word",
    ] {
        assert_eq!(
            web["receipt"][field], local["receipt"][field],
            "receipt.{field}"
        );
    }

    let write = json!({
        "verb": "memory.put_record",
        "args": {
            "kind": "memory.record", "text": "planted basil by the south window",
            "fields": {}, "source": "Observed", "level": 0, "written_from": [],
            "origin": b"ws-default-write-origin".to_vec(),
        },
        "place": home.place, "call": "ws-default-write",
    });
    let result = ws_call(&mut wire, &mia_key, 2, &write);
    assert_eq!(result["result"]["answer"], "done");
    assert_eq!(result["result"], home.tell_as(&mia, write)["result"]);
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

    // Home normally passes optional flags to `run`.
    let mut bare = Home::of_its_own(&[]);
    let bare_seat = bare.seat("bare");
    give_vault_powers(&bare, &bare_seat, &["memory.read"]);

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

    answers(
        bare.connect_ws(&bare_seat, &bare_ws, None),
        &bare_seat,
        "bare-read",
    );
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
            "value": {"Text": free_loopback_addr().to_string()},
        }),
    );
    assert_eq!(word(&attempted), "setting.risky_needs_owner");
    assert_eq!(home.ws_door(), initial_addr);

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

    let wire = home.connect_ws(&mia, &explicit_1, Some("https://phone.example"));
    answers(wire, &mia, "live-tcp-rebind");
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
    let unix_wire = ws_client::Wire::open_with_options(
        unix_stream,
        "ws://localhost/door",
        Some("https://mac.example"),
        &mia_key,
        None,
    )
    .expect("Unix WS handshake");

    answers(unix_wire, &mia, "live-unix-rebind");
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

    let persisted = rebind_explicit(&mut home, true);
    drop(occupied);
    let restarted_status = home.ask("status", json!({}))["result"].clone();
    assert_eq!(restarted_status["ws_door"], json!(persisted));
    assert_eq!(home.ws_door(), persisted);

    let wire = home.connect_ws(&mia, &persisted, Some("https://app.example"));
    answers(wire, &mia, "after-restart-read");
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

fn challenge(stream: &TcpStream) -> Value {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    assert!(line.ends_with('\n'));
    serde_json::from_str(&line).unwrap()
}

fn proof(key: &OwnKey, challenge: &Value) -> String {
    let caller = key.prove(challenge).unwrap();
    let bytes = serde_json::to_vec(&caller).unwrap();
    format!("X-Oneiron-Proof: {}\r\n", hex::encode(&bytes))
}

#[test]
fn unverified_upgrades_get_http_401_and_concurrent_connections_do_not_block() {
    let home = Home::of_its_own(&[]);
    let ws_addr = home.ws_door();
    let addr = ws_addr.parse().unwrap();
    let mia = home.seat("mia");
    let bob = home.seat("bob");
    for seat in [&mia, &bob] {
        give_vault_powers(&home, seat, &["memory.read", "memory.write"]);
    }
    home.never_ask();
    let mia_key = mia.key();
    let rows = || home.ask("rows_read", json!({}))["result"]["rows_read"].clone();
    let before = rows();
    let open = || connect(addr, PATIENCE).unwrap();
    let refused = |mut stream: TcpStream, headers: &str| {
        let request = raw_upgrade_request(&ws_addr, headers);
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        assert!(raw.starts_with("HTTP/1.1 401 "), "{raw:?}");
        let lower = raw.to_ascii_lowercase();
        assert!(!lower.contains("http/1.1 101"), "{raw:?}");
        assert!(!lower.contains("sec-websocket-accept"), "{raw:?}");
        assert!(!lower.contains("\r\nupgrade:"), "{raw:?}");
        assert_eq!(rows(), before);
    };
    let origin = "Origin: https://app.example\r\n";
    refused(
        open(),
        &format!("{origin}X-Connection-Id: spoof-owner\r\nX-Forwarded-For: 127.0.0.1\r\n"),
    );
    let missing = open();
    challenge(&missing);
    refused(missing, origin);
    let stranger = OwnKey::make(&home.file("stranger")).unwrap();
    let unknown = open();
    let header = proof(&stranger, &challenge(&unknown));
    refused(unknown, &header);
    let prior = proof(&mia_key, &challenge(&open()));
    let replay = open();
    challenge(&replay);
    refused(replay, &prior);

    // Keep an authenticated connection idle and a raw one stalled through Bob's RPCs.
    let mut idle = home.connect_ws(&mia, &ws_addr, Some("https://idle.example"));
    let _stalled = open();
    let mut active = ws_client::Wire::open_with_options(
        connect(addr, Duration::from_secs(15)).unwrap(),
        &format!("ws://{ws_addr}/door"),
        Some("https://concurrent.example"),
        &bob.key(),
        None,
    )
    .unwrap();
    for id in 1..=3 {
        identify(&mut active, &bob, id, &format!("bob-concurrent-{id}"));
    }
    identify(&mut idle, &mia, 1, "mia-after-idle");
    home.owner(
        "people.remove_key",
        json!({"person":mia.id, "key":mia_key.public()}),
    );
    let call = "mia-after-revoke";
    let reply = idle
        .raw_call(&mia_key, 2, call, read_own(call).to_string().as_bytes())
        .unwrap();
    let RawAnswer::Reached { line, .. } = reply else {
        panic!("expected refusal before close: {reply:?}")
    };
    assert_eq!(
        word(&serde_json::from_slice(&line).unwrap()),
        "people.key_not_bound"
    );
    let request = json!({"verb":"people.read_own"}).to_string();
    let closed = idle
        .raw_call(&mia_key, 3, "mia-closed", request.as_bytes())
        .unwrap();
    assert!(matches!(closed, RawAnswer::NotReached { .. }));
    identify(&mut active, &bob, 4, "bob-after-revoke");
    active.close().unwrap();
}
