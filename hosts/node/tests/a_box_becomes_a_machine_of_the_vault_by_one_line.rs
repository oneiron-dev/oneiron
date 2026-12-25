//! End-to-end tests of row `a-box-becomes-a-machine-of-the-vault-by-one-line` over the live
//! outside WebSocket door and Unix peer doors in a rooted vault.

use core_gate::core_body::part_b::machine::SHOW_LINK;
use core_gate::open::Start;
use core_gate::tick::TickBudget;
use core_gate::types::{Clock, Times};
use core_machine::{DeviceClass, MachineId};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_secret::Keystore;
use host_node::door::{
    self, DOOR_VAR, MACHINE_ADDRESS_MISSING, MACHINE_JOIN_WAITING, MACHINE_LINE_PREFIX,
    MACHINE_LINE_UNREADABLE, MACHINE_WRONG_DOOR, MachineLine, OWN_KEY_FILE, OwnKey,
    WS_DOOR_MACHINE_MISMATCH, connect_machine_join, read_ws_door, resolve_machine_door_target,
};
use host_node::outside::{DoorPath, SharedPath};
use host_node::program::{MachineJoinOutcome, join_machine_with_opening};
use host_node::{Host, Opening};
use proofs_host::program::{Home, Seat, note, program, wait_for, with, word};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

/// Child `oneiron machine join` process that stops cleanly on drop so repeated runs leave no
/// background process behind.
struct RunningBox {
    child: Option<Child>,
    door: PathBuf,
}

impl RunningBox {
    fn spawn(data: &Path, keys: &Path, extra_args: &[&str]) -> Self {
        let mut cmd = Command::new(program());
        cmd.arg("machine")
            .arg("join")
            .arg(data)
            .arg(keys)
            .args(extra_args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = cmd.spawn().expect("spawn oneiron machine join");
        Self {
            child: Some(child),
            door: door::door_in(keys),
        }
    }

    fn door(&self) -> &Path {
        &self.door
    }

    fn status(&self) -> Option<Value> {
        door::ask(&self.door, "status", &json!({}))
            .ok()
            .and_then(|v| v.get("result").cloned())
    }

    fn wait_joined(&mut self, expected_vault: &Value) -> Value {
        wait_for("joined box answers status with joined=true", || {
            if let Some(child) = &mut self.child
                && let Ok(Some(exit)) = child.try_wait()
            {
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut err);
                }
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_string(&mut out);
                }
                panic!("oneiron machine join exited early ({exit}): stdout={out} stderr={err}");
            }
            let st = self.status()?;
            (st["joined"] == json!(true) && &st["vault"] == expected_vault).then_some(st)
        })
    }

    fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        let _ = door::ask(&self.door, "stop", &json!({}));
        if let Some(mut child) = self.child.take() {
            for _ in 0..100 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for RunningBox {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn show_machine_link(home: &Home) -> Value {
    home.owner_act(
        &Value::Null,
        "machine.show_link",
        json!({"reach": "Vault", "answer": null, "temporary": null}),
    )
}

fn machines_seen(home: &Home) -> Vec<Value> {
    home.owner("machine.read", Value::Null)
        .as_array()
        .expect("machine.read returns array")
        .clone()
}

fn call_as_result(door_path: &Path, key: &OwnKey, params: Value) -> Value {
    let (reply, _) = door::call_as(door_path, key, &params.to_string()).expect("door call_as");
    reply.get("result").cloned().unwrap_or(reply)
}

fn try_call_as_result(door_path: &Path, key: &OwnKey, params: Value) -> Option<Value> {
    let (reply, _) = door::call_as(door_path, key, &params.to_string()).ok()?;
    Some(reply.get("result").cloned().unwrap_or(reply))
}

fn machines_seen_at_door(door_path: &Path, signer: &OwnKey) -> Vec<Value> {
    let ans = call_as_result(
        door_path,
        signer,
        json!({"verb": "machine.read", "args": null}),
    );
    assert_eq!(ans["answer"], "done", "machine.read failed: {ans}");
    ans["output"]
        .as_array()
        .expect("machine.read output array")
        .clone()
}

fn call_at_door(door_path: &Path, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
    call_as_result(
        door_path,
        &seat.key(),
        json!({"verb": verb, "place": place, "args": args}),
    )
}

/// Deterministic RFC 6455 frame reader/writer for the lost-answer proxy test.
fn read_ws_frame(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head)?;
    let masked = (head[1] & 0x80) != 0;
    let len7 = (head[1] & 0x7f) as u64;
    let mut raw = Vec::from(head);
    let payload_len = match len7 {
        0..=125 => len7 as usize,
        126 => {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext)?;
            raw.extend_from_slice(&ext);
            u16::from_be_bytes(ext) as usize
        }
        127 => {
            let mut ext = [0u8; 8];
            stream.read_exact(&mut ext)?;
            raw.extend_from_slice(&ext);
            u64::from_be_bytes(ext) as usize
        }
        _ => unreachable!(),
    };
    if masked {
        let mut mask = [0u8; 4];
        stream.read_exact(&mut mask)?;
        raw.extend_from_slice(&mask);
    }
    let mut payload = vec![0u8; payload_len];
    stream.read_exact(&mut payload)?;
    raw.extend_from_slice(&payload);
    Ok(raw)
}

fn read_http_block(reader: &mut BufReader<TcpStream>) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "eof inside HTTP header block",
            ));
        }
        buf.extend_from_slice(&line);
        if buf.ends_with(b"\r\n\r\n") {
            return Ok(buf);
        }
    }
}

/// Loopback TCP proxy that forwards the joining handshake, `hello`, and `machine.redeem` RPC to A,
/// reads A's complete `rpc.response` frame (proving A landed the redeem), and then closes B's
/// connection WITHOUT forwarding A's reply.
fn spawn_drop_after_redeem_proxy(upstream: String) -> (String, thread::JoinHandle<bool>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind proxy");
    let addr = listener.local_addr().expect("proxy addr").to_string();
    let handle = thread::spawn(move || {
        let (client, _) = listener.accept().expect("proxy accept");
        let server = TcpStream::connect(&upstream).expect("proxy connect upstream");
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = server.set_read_timeout(Some(Duration::from_secs(30)));

        let mut c_reader = BufReader::new(client.try_clone().expect("clone client"));
        let mut s_reader = BufReader::new(server.try_clone().expect("clone server"));
        let mut c_write = client;
        let mut s_write = server;

        // 1. Challenge line: A -> B.
        let mut challenge = Vec::new();
        s_reader
            .read_until(b'\n', &mut challenge)
            .expect("proxy read challenge");
        c_write
            .write_all(&challenge)
            .expect("proxy write challenge");
        c_write.flush().expect("flush challenge");

        // 2. HTTP upgrade request: B -> A.
        let req = read_http_block(&mut c_reader).expect("proxy read http req");
        s_write.write_all(&req).expect("proxy write http req");
        s_write.flush().expect("flush http req");

        // 3. HTTP 101 response: A -> B.
        let resp = read_http_block(&mut s_reader).expect("proxy read http resp");
        c_write.write_all(&resp).expect("proxy write http resp");
        c_write.flush().expect("flush http resp");

        // Switch to raw TcpStreams (headers are consumed and no pipelined data precedes reply).
        let mut c_sock = c_reader.into_inner();
        let mut s_sock = s_reader.into_inner();

        // 4. hello: B -> A, then A -> B.
        let hello_b = read_ws_frame(&mut c_sock).expect("proxy read B hello");
        s_sock.write_all(&hello_b).expect("proxy write B hello");
        s_sock.flush().expect("flush B hello");
        let hello_a = read_ws_frame(&mut s_sock).expect("proxy read A hello");
        c_sock.write_all(&hello_a).expect("proxy write A hello");
        c_sock.flush().expect("flush A hello");

        // 5. machine.redeem RPC: B -> A.
        let redeem_req = read_ws_frame(&mut c_sock).expect("proxy read B redeem");
        s_sock.write_all(&redeem_req).expect("proxy write B redeem");
        s_sock.flush().expect("flush B redeem");

        // 6. Read A's complete redeem response frame (confirming A landed it!), then drop it!
        let redeem_resp = read_ws_frame(&mut s_sock).expect("proxy read A redeem reply");
        assert!(!redeem_resp.is_empty(), "A sent a non-empty redeem reply");
        let _ = c_sock.shutdown(Shutdown::Both);
        let _ = s_sock.shutdown(Shutdown::Both);
        true
    });
    (addr, handle)
}

#[test]
fn a_fresh_folder_becomes_a_machine_of_the_vault_by_the_line_and_one_command() {
    let home = Home::with(&["notes", "talk"]);
    home.notes_of("memo", "Memo");
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));

    let mia = home.person("mia");
    home.member(&mia);
    let room = home.room(&[&mia]);
    home.owner(
        "talk.turn.post",
        home.post(&room, "turn written on A before B joined", json!([])),
    );
    let note_a = home.note(
        "memo",
        "From A",
        "note written on A before B joined",
        &["a"],
    );
    let note_a_id = note_a["note"].clone();
    assert!(note_a_id.is_string(), "note_a id: {note_a}");
    let login_secret = home.keeps_login(
        home.first_person(),
        "api.example",
        "test-login",
        false,
        "owner-only-login-token-never-on-b",
    );

    let shown = show_machine_link(&home);
    assert_eq!(shown["answer"], "done", "show_link failed: {shown}");
    assert!(
        shown.get("machine_address_missing").is_none(),
        "known ws_address must not emit missing-address word: {shown}"
    );
    let line = shown["machine_line"]
        .as_str()
        .expect("show_link emits machine_line")
        .to_owned();
    assert!(line.starts_with(MACHINE_LINE_PREFIX));
    assert!(
        line.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
        "machine_line must be one chat-safe line: {line}"
    );

    // One command on fresh folders makes B a machine of the vault and runs it linked.
    let data_b = home.file("box-b-data");
    let keys_b = home.file("box-b-keys");
    assert!(!data_b.exists() && !keys_b.exists());
    let mut box_b = RunningBox::spawn(&data_b, &keys_b, &[&line]);
    let status_b = box_b.wait_joined(&home.status["vault"]);
    let machine_b = status_b["machine"].clone();
    assert_ne!(machine_b, home.status["machine"]);

    // A holds both A and B.
    let seen_a = machines_seen(&home);
    assert_eq!(seen_a.len(), 2, "A must hold A and B: {seen_a:?}");
    assert!(
        seen_a.iter().any(|m| m["machine"] == machine_b),
        "A's machine list must contain B: {seen_a:?}"
    );

    // Vault's room turns and notes arrive on B, and Mia reads them at B.
    let turns_on_b = wait_for("room turn arrives on B", || {
        let ans = call_at_door(
            box_b.door(),
            &mia,
            &home.place,
            "talk.read.room",
            json!({"room": room, "after": null, "rows": 20}),
        );
        if ans["answer"] != "done" {
            return None;
        }
        let s = ans["output"].to_string();
        s.contains("turn written on A before B joined")
            .then_some(ans)
    });
    assert!(
        turns_on_b["output"]
            .to_string()
            .contains("turn written on A before B joined")
    );

    let note_a_on_b = wait_for("note from A arrives on B", || {
        let ans = call_at_door(
            box_b.door(),
            &mia,
            &home.place,
            "notes.brief.view",
            json!({"note": note_a_id}),
        );
        (ans["answer"] == "done"
            && ans["output"]
                .to_string()
                .contains("note written on A before B joined"))
        .then_some(ans)
    });
    assert!(
        note_a_on_b["output"]
            .to_string()
            .contains("note written on A before B joined")
    );

    // Mia writes a note at B, and A reads it.
    let created_on_b = call_at_door(
        box_b.door(),
        &mia,
        &home.place,
        "notes.create",
        with(
            &note("memo", "From B", "written by mia on B", &["b"]),
            json!({"source": "Observed"}),
        ),
    );
    assert_eq!(
        created_on_b["answer"], "done",
        "mia notes.create at B failed: {created_on_b}"
    );
    let note_b_id = created_on_b["output"]["note"].clone();
    assert!(note_b_id.is_string(), "note_b id: {created_on_b}");

    let note_b_on_a = wait_for("note written at B arrives on A", || {
        let reply = home.ask(
            "call",
            json!({
                "verb": "notes.brief.view",
                "place": home.place,
                "args": {"note": note_b_id},
                "call": door::fresh_name(),
            }),
        );
        let ans = reply.get("result")?.clone();
        (ans["answer"] == "done" && ans["output"].to_string().contains("written by mia on B"))
            .then_some(ans)
    });
    assert!(
        note_b_on_a["output"]
            .to_string()
            .contains("written by mia on B")
    );

    // B's folder holds ONLY its own key (no Owner's key, no vault key, no login) and holds no
    // power that Pairing does not give.
    let key_b = OwnKey::open(&keys_b).expect("B's keys folder holds its own machine key");
    let key_b_machine = MachineId::of_key(&key_b.public());
    assert_eq!(
        serde_json::to_value(key_b_machine).unwrap(),
        machine_b,
        "B's own key matches B's machine id"
    );
    let ks_b = Keystore::read(&keys_b).expect("read B's keystore");
    assert!(
        ks_b.holds(&core_secret::KeyHandle(key_b.public().id())),
        "B's keystore holds B's own machine key"
    );
    assert!(
        !ks_b.holds(&core_secret::KeyHandle(mia.key().public().id())),
        "B's keystore must not hold Mia's key"
    );
    let login_secret_id: core_secret::SecretId =
        serde_json::from_value(login_secret).expect("login secret id");
    assert_eq!(
        ks_b.known_value_count(&login_secret_id),
        0,
        "B's keystore must hold no login kept on A"
    );
    assert!(
        ks_b.pending_deposits().is_empty(),
        "B's keystore must hold no pending login deposits"
    );
    // Unproved calls on B's own door use B's keystore signing key: because B holds no Owner's
    // key (and speaks for no person), `people.read_own` and `machine.show_link` are refused on B.
    let unproved_person = door::ask(
        box_b.door(),
        "call",
        &json!({"verb": "people.read_own", "args": null}),
    )
    .expect("door call people.read_own on B");
    assert_ne!(
        unproved_person.pointer("/result/answer"),
        Some(&json!("done")),
        "B's keystore must not speak for any person or Owner: {unproved_person}"
    );
    let unproved_show = door::ask(
        box_b.door(),
        "call",
        &json!({
            "verb": "machine.show_link",
            "args": {"reach": "Vault", "answer": null, "temporary": null},
        }),
    )
    .expect("door call machine.show_link on B");
    assert_ne!(
        unproved_show.pointer("/result/answer"),
        Some(&json!("done")),
        "B's keystore must not hold Owner authority to show links: {unproved_show}"
    );
    let dir_names: Vec<String> = std::fs::read_dir(&keys_b)
        .expect("read keys_b")
        .map(|e| {
            e.expect("read keys_b entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        dir_names.iter().any(|n| n == OWN_KEY_FILE),
        "keys_b holds its public key marker: {dir_names:?}"
    );
    assert!(
        !dir_names
            .iter()
            .any(|n| n.contains("recovery") || n.contains("login") || n.contains("owner")),
        "keys_b must hold no recovery kit, login or owner key file: {dir_names:?}"
    );

    // Grant check: B's pairing Grant holds ONLY `machine.hold`.
    let grants = home.owner("grant.show", Value::Null);
    let b_grants: Vec<&Value> = grants["grants"]
        .as_array()
        .expect("grants array")
        .iter()
        .filter(|g| g[0]["holder"]["id"] == machine_b)
        .collect();
    assert_eq!(
        b_grants.len(),
        1,
        "B must hold exactly its one pairing Grant: {b_grants:?}"
    );
    assert_eq!(
        b_grants[0][0]["powers"],
        json!(["machine.hold"]),
        "B holds no power that Pairing does not give: {:?}",
        b_grants[0]
    );

    // B's own key cannot call a work verb like `notes.create`.
    let refused_work = call_as_result(
        box_b.door(),
        &key_b,
        json!({
            "verb": "notes.create",
            "place": home.place,
            "args": note("memo", "Should Refuse", "machines do not create notes", &[]),
        }),
    );
    assert_ne!(
        refused_work["answer"], "done",
        "B's machine key must not be allowed to create notes: {refused_work}"
    );

    box_b.stop();
}

#[test]
fn the_same_line_on_a_second_fresh_folder_is_refused_as_a_used_link_and_nothing_is_written() {
    let home = Home::with(&["notes", "talk"]);
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));

    let shown = show_machine_link(&home);
    assert_eq!(shown["answer"], "done");
    let line = shown["machine_line"]
        .as_str()
        .expect("machine_line")
        .to_owned();

    // First fresh folder joins cleanly.
    let data_b1 = home.file("b1-data");
    let keys_b1 = home.file("b1-keys");
    let mut b1 = RunningBox::spawn(&data_b1, &keys_b1, &[&line]);
    let status_b1 = b1.wait_joined(&home.status["vault"]);
    assert_eq!(machines_seen(&home).len(), 2);

    // Second fresh folder (not yet created): refused as `machine.link_used` and nothing is written.
    let data_b2 = home.file("b2-data");
    let keys_b2 = home.file("b2-keys");
    let out = Command::new(program())
        .args(["machine", "join"])
        .arg(&data_b2)
        .arg(&keys_b2)
        .arg(&line)
        .output()
        .expect("run second machine join");
    assert!(!out.status.success(), "second join must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("machine.link_used"),
        "expected machine.link_used refusal, got: {stderr}"
    );
    assert!(
        !data_b2.exists() && !keys_b2.exists(),
        "nothing may be created on refusal"
    );

    // Also test pre-existing empty folders: both must remain completely empty.
    let data_b3 = home.file("b3-data");
    let keys_b3 = home.file("b3-keys");
    std::fs::create_dir_all(&data_b3).unwrap();
    std::fs::create_dir_all(&keys_b3).unwrap();
    let out3 = Command::new(program())
        .args(["machine", "join"])
        .arg(&data_b3)
        .arg(&keys_b3)
        .arg(&line)
        .output()
        .expect("run third machine join");
    assert!(!out3.status.success(), "third join must fail");
    let stderr3 = String::from_utf8_lossy(&out3.stderr);
    assert!(
        stderr3.contains("machine.link_used"),
        "expected machine.link_used refusal, got: {stderr3}"
    );
    assert!(
        std::fs::read_dir(&data_b3).unwrap().next().is_none(),
        "empty data folder must remain empty"
    );
    assert!(
        std::fs::read_dir(&keys_b3).unwrap().next().is_none(),
        "empty keys folder must remain empty"
    );

    // A still holds only A and B1.
    let seen = machines_seen(&home);
    assert_eq!(seen.len(), 2, "A must still hold only A and B1: {seen:?}");
    assert!(seen.iter().any(|m| m["machine"] == status_b1["machine"]));

    b1.stop();
}

#[test]
fn the_same_folder_told_again_after_a_lost_answer_ends_as_that_machine_and_a_holds_one() {
    let home = Home::with(&["notes", "talk"]);
    home.notes_of("memo", "Memo");
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));
    let mia = home.person("mia");
    home.member(&mia);
    let note_a = home.note("memo", "Retry Note", "arrives after retry", &[]);

    let shown = show_machine_link(&home);
    assert_eq!(shown["answer"], "done");
    let line = shown["machine_line"]
        .as_str()
        .expect("machine_line")
        .to_owned();

    // Attempt 1 through a proxy that drops A's reply AFTER A lands `machine.redeem`.
    let (proxy_addr, proxy_done) = spawn_drop_after_redeem_proxy(ws_addr);
    let data_b = home.file("retry-b-data");
    let keys_b = home.file("retry-b-keys");
    let first = Command::new(program())
        .args(["machine", "join"])
        .arg(&data_b)
        .arg(&keys_b)
        .arg(&line)
        .args(["--address", &format!("ws://{proxy_addr}")])
        .output()
        .expect("first join through drop proxy");
    assert!(
        !first.status.success(),
        "first join must fail when answer is lost"
    );
    assert!(
        proxy_done.join().expect("proxy thread finished"),
        "proxy must have received A's redeem reply before closing"
    );

    // A ALREADY holds B as a machine, and B kept its key folder for retry.
    let key_b = OwnKey::open(&keys_b).expect("B kept its own key on transport loss");
    let expected_machine = serde_json::to_value(MachineId::of_key(&key_b.public())).unwrap();
    let seen_after_first = machines_seen(&home);
    assert_eq!(
        seen_after_first.len(),
        2,
        "A must already hold B after landed redeem: {seen_after_first:?}"
    );
    assert!(
        seen_after_first
            .iter()
            .any(|m| m["machine"] == expected_machine),
        "A holds B's exact key identity: {seen_after_first:?}"
    );

    // Attempt 2: same folder, same line, now direct to A -> ends as THAT SAME machine, linked,
    // and A holds ONE machine for B.
    let mut box_b = RunningBox::spawn(&data_b, &keys_b, &[&line]);
    let status_b = box_b.wait_joined(&home.status["vault"]);
    assert_eq!(
        status_b["machine"], expected_machine,
        "retried folder must end as the exact same machine"
    );

    let seen_after_retry = machines_seen(&home);
    assert_eq!(
        seen_after_retry.len(),
        2,
        "A must still hold ONE machine for B (total 2): {seen_after_retry:?}"
    );
    assert_eq!(
        seen_after_retry
            .iter()
            .filter(|m| m["machine"] == expected_machine)
            .count(),
        1
    );

    // Verify B actually received A's vault content after the retry.
    let synced = wait_for("note arrives on retried B", || {
        let ans = call_at_door(
            box_b.door(),
            &mia,
            &home.place,
            "notes.brief.view",
            json!({"note": note_a["note"]}),
        );
        (ans["answer"] == "done" && ans["output"].to_string().contains("arrives after retry"))
            .then_some(ans)
    });
    assert!(synced["output"].to_string().contains("arrives after retry"));

    box_b.stop();
}

struct TestClock(AtomicU64);

impl TestClock {
    fn new(ms: u64) -> Self {
        Self(AtomicU64::new(ms))
    }

    fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Times {
        let m = Moment(self.0.load(Ordering::SeqCst));
        Times {
            recording: m,
            authority: m,
        }
    }
}

fn open_in_process_host(
    data: PathBuf,
    keys: PathBuf,
    start: Start,
    clock: Arc<TestClock>,
    path: DoorPath,
) -> Result<Host, core_base::register::Refusal> {
    let mut opening = Opening::on_this_machine(data, keys);
    opening.start = start;
    opening.clock = clock;
    opening.compiled = vec![pack_talk::declaration()];
    opening.bodies = vec![Arc::new(pack_talk::body())];
    opening.forms = vec![pack_talk::forms];
    opening.ports.peer_fetch = Some(Arc::new(path.clone()));
    opening.path = SharedPath::new(path.clone());
    let mut host = Host::open(opening)?;
    host.hear_at_door(path.given());
    host.use_door_path(path);
    Ok(host)
}

#[test]
fn a_temporary_link_with_no_job_ends_the_machines_grant_and_it_is_sent_nothing_after() {
    let dir = tempfile::tempdir().expect("tempdir");
    let clock = Arc::new(TestClock::new(10_000));

    let data_a = dir.path().join("a-data");
    let keys_a = dir.path().join("a-keys");
    let door_a = door::door_in(&keys_a);
    let path_a = DoorPath::new();
    let mut host_a = open_in_process_host(
        data_a,
        keys_a.clone(),
        Start::OwnersKey,
        clock.clone(),
        path_a,
    )
    .expect("open host A");

    // Serve A in a background thread over real Unix door + real WebSocket door.
    let door_a_srv = door_a.clone();
    let thread_a = thread::spawn(move || {
        host_a.serve(&door_a_srv).expect("serve A");
        host_a
    });

    let status_a = wait_for("A serves", || {
        door::ask(&door_a, "status", &json!({}))
            .ok()
            .and_then(|v| v.get("result").cloned())
    });
    let ws_a = wait_for("A publishes ws-door", || read_ws_door(&keys_a).ok());

    let owner_call = |door_path: &Path, place: Value, verb: &str, args: Value| -> Value {
        let ans = door::ask(
            door_path,
            "call",
            &json!({"verb": verb, "place": place, "args": args}),
        )
        .expect("door call");
        if let Some(res) = ans.get("result") {
            res.clone()
        } else {
            ans
        }
    };

    // Install talk (via its linked declaration), publish ws_address, create a room, post Turn 1.
    let linked = door::ask(&door_a, "linked", &json!({})).expect("linked");
    let talk_decl_raw = linked
        .pointer("/result/packs")
        .and_then(Value::as_array)
        .expect("linked packs")
        .iter()
        .find(|p| p["name"] == "talk")
        .and_then(|p| p["declaration_raw"].as_str())
        .expect("talk declaration_raw")
        .to_owned();
    let install_ans = door::ask(
        &door_a,
        "call",
        &json!({"verb": "pack.install", "args_raw": talk_decl_raw}),
    )
    .expect("pack.install talk");
    assert_eq!(
        install_ans.pointer("/result/answer"),
        Some(&json!("done")),
        "pack.install talk: {install_ans}"
    );
    assert_eq!(
        owner_call(
            &door_a,
            Value::Null,
            "setting.set",
            json!({
                "key": "machine.ws_address",
                "place": {"Machine": status_a["machine"]},
                "value": {"Text": ws_a},
            })
        )["answer"],
        "done"
    );
    let world_place: Value =
        serde_json::from_str(&door::new_world_place()).expect("new world place json");
    let room_ans = owner_call(&door_a, world_place.clone(), "scope.make_room", Value::Null);
    assert_eq!(room_ans["answer"], "done", "make room: {room_ans}");
    let room_id = room_ans["output"].clone();
    let post1 = owner_call(
        &door_a,
        world_place.clone(),
        "talk.turn.post",
        json!({
            "placing": {
                "room": room_id, "thread": null, "head": null, "answers": null,
                "addressed": [], "once_for": null, "continues": null,
                "regenerates": null, "started_session": null
            },
            "parts": [{"text": "turn before temporary cutoff", "quote": null}],
            "end": "Complete"
        }),
    );
    assert_eq!(post1["answer"], "done", "post turn 1: {post1}");

    // A temporary link whose cutoff is already past (9_000 <= 10_000) is refused with
    // `grant.end_not_allowed`.
    let past = owner_call(
        &door_a,
        Value::Null,
        "machine.show_link",
        json!({"reach": "Vault", "answer": null, "temporary": {"job": null, "cutoff": 9_000}}),
    );
    assert_eq!(
        word(&past),
        "grant.end_not_allowed",
        "past cutoff must be refused at show_link: {past}"
    );

    // Show a temporary link with NO job ending at cutoff 20_000.
    let shown = owner_call(
        &door_a,
        Value::Null,
        "machine.show_link",
        json!({"reach": "Vault", "answer": null, "temporary": {"job": null, "cutoff": 20_000}}),
    );
    assert_eq!(shown["answer"], "done", "show temporary link: {shown}");
    let line = shown["machine_line"]
        .as_str()
        .expect("machine_line")
        .to_owned();

    // Join B through the exact `join_machine_with_opening` path using the shared `TestClock`.
    let data_b = dir.path().join("b-data");
    let keys_b = dir.path().join("b-keys");
    let clock_b = clock.clone();
    let outcome = join_machine_with_opening(
        &data_b,
        &keys_b,
        &line,
        None,
        DeviceClass::Computer,
        move |d, k, path| open_in_process_host(d, k, Start::Joining, clock_b, path),
    )
    .expect("temporary box joins cleanly before cutoff");

    let (mut host_b, door_b, listener_b, joined) = match outcome {
        MachineJoinOutcome::Joined {
            host,
            owner_door,
            listener,
            joined,
        } => (*host, owner_door, listener, joined),
        MachineJoinOutcome::Waiting { .. } => panic!("start A should not wait on owner press"),
    };
    let machine_b = joined.machine;
    let machine_b_val = serde_json::to_value(machine_b).unwrap();

    let door_b_srv = door_b.clone();
    let thread_b = thread::spawn(move || {
        host_b
            .serve_with_prebound_door(&door_b_srv, listener_b, None)
            .expect("serve B");
        host_b
    });

    // Wait for B to join and receive Turn 1 before the cutoff.
    let owner_key_a = {
        // Use an enrolled Owner key to read B's room cleanly.
        let owner_folder = dir.path().join("owner-read-key");
        let k = OwnKey::make(&owner_folder).expect("make owner key");
        let people = owner_call(&door_a, Value::Null, "people.read", Value::Null);
        let owner_person = people["output"]["people"][0][0].clone();
        let enrol = k.enrol_args(
            serde_json::from_value(status_a["vault"].clone()).unwrap(),
            serde_json::from_value(owner_person).unwrap(),
        );
        let enrol_call = json!({
            "verb": "people.enrol_key",
            "place": Value::Null,
            "args": enrol,
            "call": door::fresh_name(),
        });
        let mut enrolled =
            door::ask(&door_a, "call", &enrol_call).expect("enrol_key call")["result"].take();
        if enrolled["answer"] == "held" {
            let asks = owner_call(&door_a, Value::Null, "checkin.open_asks", Value::Null);
            let ask = asks["output"]
                .as_array()
                .and_then(|a| a.first())
                .expect("one open check-in ask")
                .clone();
            let ans = owner_call(
                &door_a,
                Value::Null,
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            assert_eq!(ans["answer"], "done", "confirm open ask: {ans}");
            enrolled = wait_for("people.enrol_key completes after approve", || {
                let r = door::ask(&door_a, "call", &enrol_call).ok()?["result"].take();
                (r["answer"] != "held").then_some(r)
            });
        }
        assert_eq!(enrolled["answer"], "done", "enrol owner key: {enrolled}");
        k
    };

    wait_for("B receives Turn 1 before cutoff", || {
        let ans = try_call_as_result(
            &door_b,
            &owner_key_a,
            json!({
                "verb": "talk.read.room",
                "place": world_place,
                "args": {"room": room_id, "after": null, "rows": 20}
            }),
        )?;
        (ans["answer"] == "done"
            && ans["output"]
                .to_string()
                .contains("turn before temporary cutoff"))
        .then_some(())
    });

    // Confirm B holds a Standing grant on A and stands in B's machine list before the cutoff.
    let grants_before = owner_call(&door_a, Value::Null, "grant.show", Value::Null);
    let b_grants_before: Vec<&Value> = grants_before["output"]["grants"]
        .as_array()
        .expect("grants array before cutoff")
        .iter()
        .filter(|g| g[0]["holder"]["id"] == machine_b_val)
        .collect();
    assert_eq!(
        b_grants_before.len(),
        1,
        "B must hold one Standing grant before cutoff: {b_grants_before:?}"
    );
    assert_eq!(b_grants_before[0][1], json!("Standing"));
    assert!(
        machines_seen_at_door(&door_b, &owner_key_a)
            .iter()
            .any(|m| m["machine"] == machine_b_val),
        "B must stand in its own machine list before cutoff"
    );

    // Advance clock past the temporary cutoff (20_000 -> 20_001).
    clock.set(20_001);

    // Wait until B's Grant has ended on A AND B has given itself up on B (and A).
    wait_for("B's Grant ends on A at cutoff", || {
        // Asking status wakes A's loop to run a turn at the new clock moment.
        let _ = door::ask(&door_a, "status", &json!({}));
        let _ = door::ask(&door_b, "status", &json!({}));
        let grants = owner_call(&door_a, Value::Null, "grant.show", Value::Null);
        let b_grants: Vec<&Value> = grants["output"]["grants"]
            .as_array()?
            .iter()
            .filter(|g| g[0]["holder"]["id"] == machine_b_val)
            .collect();
        (!b_grants.is_empty() && b_grants.iter().all(|g| g[1] == json!("Ended"))).then_some(())
    });

    // Wait for B itself to give up its own standing at the cutoff.
    wait_for("B gives itself up at cutoff", || {
        let _ = door::ask(&door_b, "status", &json!({}));
        let seen_b = machines_seen_at_door(&door_b, &owner_key_a);
        (!seen_b.iter().any(|m| m["machine"] == machine_b_val)).then_some(())
    });

    // Post Turn 2 on A AFTER the cutoff (T = 20_005).
    clock.set(20_005);
    let head = owner_call(
        &door_a,
        world_place.clone(),
        "talk.read.room",
        json!({"room": room_id, "after": null, "rows": 5}),
    )["output"]["head"]
        .clone();
    let post2 = owner_call(
        &door_a,
        world_place.clone(),
        "talk.turn.post",
        json!({
            "placing": {
                "room": room_id, "thread": null, "head": head, "answers": null,
                "addressed": [], "once_for": null, "continues": null,
                "regenerates": null, "started_session": null
            },
            "parts": [{"text": "secret turn after temporary cutoff", "quote": null}],
            "end": "Complete"
        }),
    );
    assert_eq!(post2["answer"], "done", "post turn 2: {post2}");

    // Retrying the expired line after cutoff is refused with `grant.end_not_allowed` or
    // `machine.removed`.
    let target = resolve_machine_door_target(&MachineLine::parse(&line).unwrap(), None).unwrap();
    let key_b = OwnKey::open(&keys_b).expect("open B's key");
    let retry_err = connect_machine_join(
        &target,
        &key_b,
        &MachineLine::parse(&line).unwrap(),
        DeviceClass::Computer,
    )
    .err()
    .expect("retrying past temporary cutoff must refuse");
    assert!(
        retry_err.word() == "grant.end_not_allowed" || retry_err.word() == "machine.removed",
        "unexpected refusal word after cutoff: {retry_err}"
    );

    // Stop both hosts and inspect directly: A sends NOTHING to B after cutoff, and B holds ONLY
    // Turn 1 (never Turn 2).
    let _ = door::ask(&door_a, "stop", &json!({}));
    let _ = door::ask(&door_b, "stop", &json!({}));
    let mut host_a = thread_a.join().expect("A stopped cleanly");
    let mut host_b = thread_b.join().expect("B stopped cleanly");

    // Drive extra turns on A and verify A's Gate offers ZERO units for B after cutoff!
    let _ = host_a.turn(TickBudget::default());
    let offered = host_a.gate().units_for(machine_b, clock.now());
    assert!(
        offered.is_empty(),
        "A must offer NOTHING to B after its temporary cutoff: {offered:?}"
    );
    let (_, _, is_in, _) = host_b
        .gate()
        .machine_join_record(&machine_b)
        .expect("B holds its own machine record");
    assert!(!is_in, "B gave itself up at cutoff");

    let _ = host_b.turn(TickBudget::default());
    // Scan B's store directly to assert Turn 2's bytes NEVER arrived anywhere in B's store!
    let snap_b = host_b.gate().store_snapshot();
    let mut saw_turn1 = false;
    let mut saw_turn2 = false;
    for (_, row) in snap_b
        .scan(&pack_talk::kinds::MESSAGE, b"")
        .into_iter()
        .chain(snap_b.scan(&pack_talk::kinds::TURN, b""))
    {
        let bytes = &row.body;
        if bytes
            .windows(b"turn before temporary cutoff".len())
            .any(|w| w == b"turn before temporary cutoff")
        {
            saw_turn1 = true;
        }
        if bytes
            .windows(b"secret turn after temporary cutoff".len())
            .any(|w| w == b"secret turn after temporary cutoff")
        {
            saw_turn2 = true;
        }
    }
    assert!(saw_turn1, "Turn 1 must be present in B's store");
    assert!(
        !saw_turn2,
        "Turn 2 posted after cutoff must NEVER arrive in B's store"
    );
}

#[test]
fn on_the_joining_connection_any_verb_but_the_redeem_is_refused() {
    let home = Home::with(&["notes", "talk"]);
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));

    let shown1 = show_machine_link(&home);
    assert_eq!(shown1["answer"], "done");
    let line1 = MachineLine::parse(shown1["machine_line"].as_str().unwrap()).unwrap();

    let shown2 = show_machine_link(&home);
    assert_eq!(shown2["answer"], "done");
    let line2 = MachineLine::parse(shown2["machine_line"].as_str().unwrap()).unwrap();

    let key = OwnKey::in_memory();
    let target = resolve_machine_door_target(&line1, None).unwrap();
    let (mut wire, _answer1) = connect_machine_join(&target, &key, &line1, DeviceClass::Computer)
        .expect("joining connection upgrades for waiting link 1");

    // 1. Another write verb is refused (`people.key_not_bound`).
    let w_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(
                &key,
                1,
                br#"{"verb":"machine.show_link","args":{"reach":"Vault","answer":null,"temporary":null}}"#,
            )
            .expect("ws rpc reply"),
    )
    .expect("json");
    assert_eq!(
        w_reply.pointer("/error/data/word").and_then(Value::as_str),
        Some("people.key_not_bound"),
        "write verb must be refused: {w_reply}"
    );

    // 2. A read verb is refused (`people.key_not_bound`).
    let r_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&key, 2, br#"{"verb":"machine.read","args":null}"#)
            .expect("ws rpc reply"),
    )
    .expect("json");
    assert_eq!(
        r_reply.pointer("/error/data/word").and_then(Value::as_str),
        Some("people.key_not_bound"),
        "read verb must be refused: {r_reply}"
    );

    // 3. A door method is refused (`people.key_not_bound`).
    let m_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&key, 3, br#"{"method":"status","params":{}}"#)
            .expect("ws rpc reply"),
    )
    .expect("json");
    assert_eq!(
        m_reply.pointer("/error/data/word").and_then(Value::as_str),
        Some("people.key_not_bound"),
        "door method must be refused: {m_reply}"
    );

    // 4. A subscription is refused (`people.key_not_bound`).
    wire.open_sub(&key, 1, br#"{"verb":"machine.read","args":null}"#)
        .expect("send sub.open");
    let ev = wire.next().expect("sub refusal event");
    let sub_payload = match ev {
        door::ws_client::sub::Event::Sub(update) => update.line,
        other => panic!("expected Sub refusal, got {other:?}"),
    };
    let sub_json: Value = serde_json::from_slice(&sub_payload).expect("sub json");
    assert_eq!(
        sub_json.pointer("/error/data/word").and_then(Value::as_str),
        Some("people.key_not_bound"),
        "subscription must be refused: {sub_json}"
    );

    // 5. `machine.redeem` for ANOTHER link (line2) is refused (`machine.link_not_here`).
    let challenge = core_people::Challenge {
        vault: Some(line2.vault()),
        machine: line2.shown_on().0,
        nonce: [0u8; 32],
        at: Moment(1),
    };
    let (_, answer2) = key
        .prove_machine_join(&challenge, line2.offer(), DeviceClass::Computer)
        .unwrap();
    let answer2_raw = core_base::hex::encode(&postcard::to_allocvec(&answer2).unwrap());
    let other_req = json!({
        "verb": "machine.redeem",
        "answer_raw": answer2_raw,
    })
    .to_string();
    let other_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&key, 4, other_req.as_bytes())
            .expect("ws rpc reply"),
    )
    .expect("json");
    assert_eq!(
        other_reply
            .pointer("/error/data/word")
            .and_then(Value::as_str),
        Some("machine.link_not_here"),
        "redeem for another link must be refused: {other_reply}"
    );

    let _ = wire.close();
    // A's machine list is completely unchanged (still just A).
    assert_eq!(machines_seen(&home).len(), 1);
}

#[test]
fn a_showing_machine_without_an_owner_key_waits_for_one_press_of_the_owner() {
    let home = Home::with(&["notes", "talk"]);
    let ws_a = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_a}));

    // Enrol a portable Owner key (as on an Owner's device).
    let owner_dev = home.owner_key("owner-device");

    // Join paired machine M onto A (M has NO Owner key in its own keystore!).
    let shown_a = show_machine_link(&home);
    assert_eq!(shown_a["answer"], "done");
    let line_a = shown_a["machine_line"].as_str().unwrap().to_owned();
    let data_m = home.file("machine-m-data");
    let keys_m = home.file("machine-m-keys");
    let mut box_m = RunningBox::spawn(&data_m, &keys_m, &[&line_a]);
    let status_m = box_m.wait_joined(&home.status["vault"]);
    let ws_m = wait_for("M publishes ws-door", || read_ws_door(&keys_m).ok());

    // Wait until M has folded the Owner's enrolled key.
    wait_for("M recognises owner_dev key", || {
        let ans = try_call_as_result(
            box_m.door(),
            &owner_dev.key(),
            json!({"verb": "machine.read", "args": null}),
        )?;
        (ans["answer"] == "done").then_some(())
    });

    // Owner sets M's `machine.ws_address` and shows a pairing link on M.
    let set_m = call_as_result(
        box_m.door(),
        &owner_dev.key(),
        json!({
            "verb": "setting.set",
            "args": {
                "key": "machine.ws_address",
                "place": {"Machine": status_m["machine"]},
                "value": {"Text": ws_m},
            }
        }),
    );
    assert_eq!(set_m["answer"], "done", "set ws_address on M: {set_m}");

    let shown_m = call_as_result(
        box_m.door(),
        &owner_dev.key(),
        json!({
            "verb": SHOW_LINK.as_str(),
            "args": {"reach": "Vault", "answer": null, "temporary": null}
        }),
    );
    assert_eq!(shown_m["answer"], "done", "show_link on M: {shown_m}");
    let line_m = shown_m["machine_line"]
        .as_str()
        .expect("M emits machine_line")
        .to_owned();

    // Box B joins using M's line: since M has no Owner key, B gets `waiting` cleanly and exits 0.
    let data_b = home.file("box-b-via-m-data");
    let keys_b = home.file("box-b-via-m-keys");
    let wait_out = Command::new(program())
        .args(["machine", "join"])
        .arg(&data_b)
        .arg(&keys_b)
        .arg(&line_m)
        .output()
        .expect("join on M without Owner key");
    assert!(
        wait_out.status.success(),
        "waiting join should exit 0: stdout={} stderr={}",
        String::from_utf8_lossy(&wait_out.stdout),
        String::from_utf8_lossy(&wait_out.stderr)
    );
    let wait_json: Value = serde_json::from_slice(&wait_out.stdout).expect("waiting JSON");
    assert_eq!(wait_json["answer"], "waiting");
    assert_eq!(wait_json["word"], MACHINE_JOIN_WAITING);

    // M still holds only 2 machines before the Owner approves.
    assert_eq!(
        machines_seen_at_door(box_m.door(), &owner_dev.key()).len(),
        2
    );

    // ONE press of the Owner on M: `oneiron --as <owner-device> machine approve`.
    let approve_out = Command::new(program())
        .env(DOOR_VAR, box_m.door())
        .arg("--as")
        .arg(&owner_dev.folder)
        .args(["machine", "approve"])
        .output()
        .expect("owner approve on M");
    assert!(
        approve_out.status.success(),
        "machine approve failed: stdout={} stderr={}",
        String::from_utf8_lossy(&approve_out.stdout),
        String::from_utf8_lossy(&approve_out.stderr)
    );
    let approved_json: Value = serde_json::from_slice(&approve_out.stdout).expect("approve JSON");
    assert_eq!(approved_json["answer"], "done");

    // M now holds 3 machines (A, M, B).
    let seen_m = machines_seen_at_door(box_m.door(), &owner_dev.key());
    assert_eq!(seen_m.len(), 3, "M must now hold A, M and B: {seen_m:?}");

    // Running the same join command on B's folder finishes as that same machine, linked to M!
    let mut box_b = RunningBox::spawn(&data_b, &keys_b, &[&line_m]);
    let status_b = box_b.wait_joined(&home.status["vault"]);
    assert_eq!(status_b["machine"], wait_json["machine"]);

    box_b.stop();
    box_m.stop();
}

#[test]
fn missing_address_unreadable_line_wrong_door_and_past_end_refuse_and_write_nothing() {
    let home_a = Home::with(&["notes", "talk"]);
    let ws_a = home_a.ws_door();

    // 1. No `machine.ws_address` set: show_link reports `host.machine_address_missing`.
    let shown_no_addr = show_machine_link(&home_a);
    assert_eq!(shown_no_addr["answer"], "done");
    assert_eq!(
        shown_no_addr["machine_address_missing"],
        json!(MACHINE_ADDRESS_MISSING)
    );
    let no_addr_line = shown_no_addr["machine_line"]
        .as_str()
        .expect("machine_line even without address")
        .to_owned();

    // Joining without `--address` refuses with `host.machine_address_missing` and writes nothing.
    let d_missing = home_a.file("missing-addr-data");
    let k_missing = home_a.file("missing-addr-keys");
    let out_missing = Command::new(program())
        .args(["machine", "join"])
        .arg(&d_missing)
        .arg(&k_missing)
        .arg(&no_addr_line)
        .output()
        .expect("join missing address");
    assert!(!out_missing.status.success());
    assert!(
        String::from_utf8_lossy(&out_missing.stderr).contains(MACHINE_ADDRESS_MISSING),
        "stderr: {}",
        String::from_utf8_lossy(&out_missing.stderr)
    );
    assert!(!d_missing.exists() && !k_missing.exists());

    // 2. Unreadable line refuses with `host.machine_line_unreadable` and writes nothing.
    let d_bad = home_a.file("bad-line-data");
    let k_bad = home_a.file("bad-line-keys");
    let out_bad = Command::new(program())
        .args(["machine", "join"])
        .arg(&d_bad)
        .arg(&k_bad)
        .arg("oneiron-machine-1-deadbeef")
        .output()
        .expect("join unreadable line");
    assert!(!out_bad.status.success());
    assert!(
        String::from_utf8_lossy(&out_bad.stderr).contains(MACHINE_LINE_UNREADABLE),
        "stderr: {}",
        String::from_utf8_lossy(&out_bad.stderr)
    );
    assert!(!d_bad.exists() && !k_bad.exists());

    // 3. Wrong door (a second vault's outside door): sealed TLS refuses with
    // `host.ws_door_machine_mismatch` (machine proof mismatch), plain loopback `ws://` refuses
    // with `host.machine_wrong_door`, and neither writes anything on either machine.
    let home_other = Home::with(&[]);
    let ws_other = home_other.ws_door();
    let d_wrong = home_a.file("wrong-door-data");
    let k_wrong = home_a.file("wrong-door-keys");
    let out_wrong_sealed = Command::new(program())
        .args(["machine", "join"])
        .arg(&d_wrong)
        .arg(&k_wrong)
        .arg(&no_addr_line)
        .args(["--address", &ws_other])
        .output()
        .expect("join wrong door (sealed)");
    assert!(!out_wrong_sealed.status.success());
    assert!(
        String::from_utf8_lossy(&out_wrong_sealed.stderr).contains(WS_DOOR_MACHINE_MISMATCH),
        "stderr: {}",
        String::from_utf8_lossy(&out_wrong_sealed.stderr)
    );
    assert!(!d_wrong.exists() && !k_wrong.exists());

    let out_wrong_plain = Command::new(program())
        .args(["machine", "join"])
        .arg(&d_wrong)
        .arg(&k_wrong)
        .arg(&no_addr_line)
        .args(["--address", &format!("ws://{ws_other}")])
        .output()
        .expect("join wrong door (plain loopback)");
    assert!(!out_wrong_plain.status.success());
    assert!(
        String::from_utf8_lossy(&out_wrong_plain.stderr).contains(MACHINE_WRONG_DOOR),
        "stderr: {}",
        String::from_utf8_lossy(&out_wrong_plain.stderr)
    );
    assert!(!d_wrong.exists() && !k_wrong.exists());
    assert_eq!(machines_seen(&home_other).len(), 1);
    assert_eq!(machines_seen(&home_a).len(), 1);

    // 4. Supplying `--address` for the address-less line succeeds!
    let d_override = home_a.file("override-addr-data");
    let k_override = home_a.file("override-addr-keys");
    let mut box_ok = RunningBox::spawn(
        &d_override,
        &k_override,
        &[&no_addr_line, "--address", &ws_a],
    );
    let st = box_ok.wait_joined(&home_a.status["vault"]);
    assert_eq!(st["joined"], json!(true));
    assert_eq!(machines_seen(&home_a).len(), 2);
    box_ok.stop();
}
