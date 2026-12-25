//! End-to-end tests of row `an-invited-person-comes-in-at-the-outside-door-by-one-line` over the
//! live outside WebSocket door on loopback in a rooted vault.

use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people;
use core_gate::open::Start;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_pack_api::ActInput;
use core_people::{InvitationId, PersonId, PersonKind, Presented};
use core_vault::ActBody;
use host_node::door::{
    self, INVITE_ADDRESS_MISSING, INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, InviteLine, OwnKey,
    TURN_TRACE_VAR, join_by_invite_line, ws_client,
};
use host_node::{Host, Opening};
use proofs_host::program::{Home, fed, program_is, wait_for};
use proofs_host::{Machine, open as open_host};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

fn rooted_home() -> Home {
    program_is(PROGRAM);
    let home = Home::with(&[]);
    assert_eq!(home.status["rooted"], json!(true), "vault must be rooted");
    assert!(
        home.status["vault"].is_string(),
        "rooted vault must carry a vault id"
    );
    home
}

fn rooted_home_with_trace() -> Home {
    program_is(PROGRAM);
    let home = Home::with_env(&[], &[(TURN_TRACE_VAR, "1")]);
    assert_eq!(home.status["rooted"], json!(true), "vault must be rooted");
    home
}

fn invite_by_link(home: &Home, label: &str, lasts: u64) -> Value {
    home.owner_act(
        &Value::Null,
        "people.invite",
        json!({
            "kind": "Human",
            "label": label,
            "lasts": lasts,
            "by_link": true,
            "asks_account": false,
        }),
    )
}

fn roster_count(home: &Home) -> usize {
    home.owner("people.read", Value::Null)["people"]
        .as_array()
        .expect("people.read people array")
        .len()
}

fn connect_outside_door(addr: &str, key: &OwnKey) -> ws_client::Wire<TcpStream> {
    let stream = TcpStream::connect(addr).expect("connect outside door");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .expect("write timeout");
    let uri = format!("ws://{addr}/door");
    ws_client::Wire::open_with_options(stream, &uri, None, key, None)
        .expect("standing key connects over outside door")
}

fn connect_as_invitee(addr: &str, key: &OwnKey, line: &InviteLine) -> ws_client::Wire<TcpStream> {
    let stream = TcpStream::connect(addr).expect("connect outside door");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .expect("write timeout");
    let uri = format!("ws://{addr}/door");
    ws_client::Wire::open_as_invitee(stream, &uri, key, line, None)
        .expect("invitee proof admitted at outside door")
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn scan_dir_files(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_dir() {
            scan_dir_files(&path, out);
        } else if meta.file_type().is_file()
            && let Ok(bytes) = std::fs::read(&path)
        {
            out.push((path.display().to_string(), bytes));
        }
    }
}

#[test]
fn an_invited_person_comes_in_by_the_line_over_the_outside_door_in_a_rooted_vault() {
    let home = rooted_home();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));

    let invited = invite_by_link(&home, "Bob", 86_400_000);
    assert_eq!(invited["answer"], "done");
    let person = invited["output"]["person"].clone();
    assert!(person.is_string(), "invited person id: {invited}");
    assert!(
        invited.get("invite_address_missing").is_none(),
        "known address must not carry missing-address word: {invited}"
    );
    let line = invited["invite_line"]
        .as_str()
        .expect("invite_line beside invite answer")
        .to_owned();
    assert!(line.starts_with(INVITE_LINE_PREFIX));
    assert!(!line.contains('\n') && !line.contains(' '));

    // Join using the program's `join` command with an empty keys folder and the line on stdin.
    let bob_keys = home.file("bob-keys");
    let out = fed(
        home.program().arg("join").arg(&bob_keys),
        format!("{line}\n").as_bytes(),
    );
    assert!(
        out.status.success(),
        "join command failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let joined: Value = serde_json::from_slice(&out.stdout).expect("join prints JSON");
    assert_eq!(joined["person"], person);
    assert_eq!(joined["created_key"], json!(true));
    assert_eq!(joined["vault"], home.status["vault"]);
    assert_eq!(joined["machine"], home.status["machine"]);

    // With no Grant given, the new key connects over the outside door and a self-act names Bob as
    // its actor; a Grant-protected read is still refused (`grant.missing_power`).
    let bob_key = OwnKey::open(&bob_keys).expect("bob key created in keys folder");
    let mut wire = connect_outside_door(&ws_addr, &bob_key);

    let read_req =
        json!({"verb": "people.read_own", "args": null, "call": "bob-read-no-grant"}).to_string();
    let read_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&bob_key, 1, read_req.as_bytes())
            .expect("rpc reply"),
    )
    .expect("json");
    assert_eq!(
        read_reply["error"]["data"]["word"], "grant.missing_power",
        "an invitation gives no role and no Grant: {read_reply}"
    );

    let face_req = json!({
        "verb": "people.set_own_face",
        "args": {"face": 2},
        "call": "bob-own-face"
    })
    .to_string();
    let face_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&bob_key, 2, face_req.as_bytes())
            .expect("rpc reply"),
    )
    .expect("json");
    assert_eq!(face_reply["result"]["answer"], "done", "{face_reply}");
    assert_eq!(
        face_reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": person}),
        "call proved by new key must name invited person as actor: {face_reply}"
    );

    // After the Owner grants READ, `people.read_own` over the outside door returns Bob himself.
    home.give(json!({"kind": "Person", "id": person}), &["memory.read"]);
    let own_req = json!({
        "verb": "people.read_own",
        "args": null,
        "place": home.place,
        "call": "bob-read-own",
    })
    .to_string();
    let own_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&bob_key, 3, own_req.as_bytes())
            .expect("rpc reply"),
    )
    .expect("json");
    assert_eq!(own_reply["result"]["answer"], "done", "{own_reply}");
    assert_eq!(own_reply["result"]["output"], person);
    assert_eq!(
        own_reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": person})
    );
    let _ = wire.close();

    // Repeat after a lost answer (same line + same keys folder): ends by the closed word, never a
    // second person.
    let before = roster_count(&home);
    let repeat_err = join_by_invite_line(&line, &bob_keys, None)
        .expect_err("repeat of same line with same key folder must not admit twice");
    assert_eq!(repeat_err.word(), "people.invitation_closed");
    assert_eq!(roster_count(&home), before);
}

#[test]
fn the_same_line_again_or_after_a_withdraw_or_its_end_lets_nobody_new_in() {
    let home = rooted_home();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));
    let initial_roster = roster_count(&home);

    // 1. Same line a second time (after accepted by a first device): refused by `people.invitation_closed`.
    let first = invite_by_link(&home, "Bob", 86_400_000);
    let first_line = first["invite_line"].as_str().expect("first line");
    let first_keys = home.file("bob-1");
    let joined = join_by_invite_line(first_line, &first_keys, None).expect("first join succeeds");
    assert_eq!(json!(joined.person), first["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);

    let second_keys = home.file("bob-2");
    let err_again =
        join_by_invite_line(first_line, &second_keys, None).expect_err("second join refused");
    assert_eq!(err_again.word(), "people.invitation_closed");
    assert_eq!(roster_count(&home), initial_roster + 1);

    // 2. After a withdraw: refused by `people.invitation_closed`, nobody new is in.
    let withdrawn = invite_by_link(&home, "Carol", 86_400_000);
    let withdrawn_line = withdrawn["invite_line"].as_str().expect("withdrawn line");
    home.owner(
        "people.withdraw_invitation",
        json!({"invitation": withdrawn["output"]["invitation"]}),
    );
    let carol_keys = home.file("carol-keys");
    let err_withdrawn = join_by_invite_line(withdrawn_line, &carol_keys, None)
        .expect_err("withdrawn invite refused");
    assert_eq!(err_withdrawn.word(), "people.invitation_closed");
    assert_eq!(roster_count(&home), initial_roster + 1);

    // 3. After its end: refused by `people.invitation_ran_out` (or `people.invitation_closed` if
    // tick has already transitioned it to RanOut), nobody new is in.
    let expiring = invite_by_link(&home, "Dave", 25);
    let expiring_line = expiring["invite_line"].as_str().expect("expiring line");
    std::thread::sleep(Duration::from_millis(75));
    let dave_keys = home.file("dave-keys");
    let err_expired =
        join_by_invite_line(expiring_line, &dave_keys, None).expect_err("expired invite refused");
    assert!(
        matches!(
            err_expired.word(),
            "people.invitation_ran_out" | "people.invitation_closed"
        ),
        "expected invitation_ran_out or invitation_closed, got {err_expired}"
    );
    assert_eq!(roster_count(&home), initial_roster + 1);

    // 4. Unreadable line: refused by word before touching keys folder; nobody new is in.
    let bad_keys = home.file("bad-line-keys");
    let err_bad = join_by_invite_line("not-a-valid-invite-line", &bad_keys, None)
        .expect_err("unreadable line refused");
    assert_eq!(err_bad.word(), INVITE_LINE_UNREADABLE);
    assert!(!bad_keys.exists(), "unreadable line must not create a key");
    assert_eq!(roster_count(&home), initial_roster + 1);
}

#[test]
fn a_wrong_secret_is_refused_and_the_right_line_still_comes_in() {
    let home = rooted_home();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));
    let initial_roster = roster_count(&home);

    let invited = invite_by_link(&home, "Eve", 86_400_000);
    let right_line = invited["invite_line"].as_str().expect("right line");
    let parsed = InviteLine::parse(right_line).expect("parse right line");
    let mut wrong_secret = *parsed.secret();
    wrong_secret[0] ^= 0xff;
    let wrong_line = InviteLine::new(
        parsed.address().map(str::to_owned),
        parsed.vault(),
        parsed.machine(),
        parsed.invitation(),
        wrong_secret,
    )
    .encode();

    let wrong_keys = home.file("eve-wrong");
    let err = join_by_invite_line(&wrong_line, &wrong_keys, None)
        .expect_err("wrong secret must be refused");
    assert_eq!(err.word(), "people.invitation_secret_wrong");
    assert_eq!(roster_count(&home), initial_roster);

    // The invitation still waits and the right line still comes in.
    let eve_keys = home.file("eve-right");
    let joined = join_by_invite_line(right_line, &eve_keys, None)
        .expect("right line still comes in after wrong secret");
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);

    let eve_key = OwnKey::open(&eve_keys).expect("eve key");
    let mut wire = connect_outside_door(&ws_addr, &eve_key);
    let face_req = json!({
        "verb": "people.set_own_face",
        "args": {"face": 4},
        "call": "eve-face"
    })
    .to_string();
    let reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&eve_key, 1, face_req.as_bytes())
            .expect("eve call"),
    )
    .expect("json");
    assert_eq!(reply["result"]["answer"], "done");
    assert_eq!(
        reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": invited["output"]["person"]})
    );
    let _ = wire.close();
}

#[test]
fn a_key_for_nobody_reaches_only_its_own_invitations_accept() {
    let home = rooted_home();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));
    let initial_roster = roster_count(&home);

    let stranger_keys = home.file("stranger");
    let stranger_key = OwnKey::make(&stranger_keys).expect("make unbound key");

    // 1. With no invitation proof: refused at HTTP upgrade with 401, exactly as today.
    {
        let stream = TcpStream::connect(&ws_addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        let uri = format!("ws://{ws_addr}/door");
        assert!(
            ws_client::Wire::open_with_options(stream, &uri, None, &stranger_key, None).is_err(),
            "unbound key with no proof must be refused at upgrade"
        );

        // Also check raw HTTP 401 for an unbound key after reading the challenge carries no
        // Upgrade, no Sec-WebSocket-Accept, and no X-Oneiron-Refusal.
        let mut raw_stream = TcpStream::connect(&ws_addr).expect("connect raw");
        raw_stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        let mut reader = std::io::BufReader::new(raw_stream.try_clone().expect("clone"));
        let mut challenge_line = String::new();
        std::io::BufRead::read_line(&mut reader, &mut challenge_line).expect("read challenge");
        let challenge: Value = serde_json::from_str(&challenge_line).expect("challenge json");
        let caller = stranger_key.prove(&challenge).expect("sign challenge");
        let proof_hex = core_base::hex::encode(&serde_json::to_vec(&caller).expect("caller json"));
        let ws_key = format!("{}==", "A".repeat(22));
        let req = format!(
            "GET /door HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\nX-Oneiron-Proof: {proof_hex}\r\n\r\n"
        );
        raw_stream.write_all(req.as_bytes()).expect("write raw");
        raw_stream.flush().expect("flush raw");
        let mut resp = String::new();
        let _ = reader.read_to_string(&mut resp);
        assert!(resp.starts_with("HTTP/1.1 401 "), "got: {resp:?}");
        assert!(!resp.to_ascii_lowercase().contains("sec-websocket-accept"));
        assert!(!resp.to_ascii_lowercase().contains("x-oneiron-refusal"));
    }

    // 2. With one invitation's proof: admitted for that invitation's accept only; one other verb,
    // one read, a subscription, and another invitation's accept are each refused.
    let frank = invite_by_link(&home, "Frank", 86_400_000);
    let frank_line = InviteLine::parse(frank["invite_line"].as_str().expect("frank line"))
        .expect("parse frank line");
    let grace = invite_by_link(&home, "Grace", 86_400_000);
    let grace_inv: InvitationId =
        serde_json::from_value(grace["output"]["invitation"].clone()).expect("grace inv id");

    let mut wire = connect_as_invitee(&ws_addr, &stranger_key, &frank_line);

    // One other verb (write): refused.
    let other_verb = json!({
        "verb": "people.withdraw_invitation",
        "args": {"invitation": frank["output"]["invitation"]},
        "call": "stranger-withdraw"
    })
    .to_string();
    let other_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&stranger_key, 1, other_verb.as_bytes())
            .expect("other verb reply"),
    )
    .expect("json");
    assert_eq!(
        other_reply["error"]["data"]["word"], "people.key_not_bound",
        "other verb must be refused: {other_reply}"
    );

    // One read: refused.
    let read_req = json!({
        "verb": "people.read",
        "args": null,
        "call": "stranger-read"
    })
    .to_string();
    let read_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&stranger_key, 2, read_req.as_bytes())
            .expect("read reply"),
    )
    .expect("json");
    assert_eq!(
        read_reply["error"]["data"]["word"], "people.key_not_bound",
        "read must be refused: {read_reply}"
    );

    // A subscription: refused.
    let sub_req = json!({"verb": "people.read", "args": null}).to_string();
    wire.open_sub(&stranger_key, 1, sub_req.as_bytes())
        .expect("send sub.open");
    match wire.next().expect("sub error event") {
        ws_client::sub::Event::Sub(update) => {
            let sub_reply: Value = serde_json::from_slice(&update.line).expect("sub json");
            assert_eq!(
                sub_reply["error"]["data"]["word"], "people.key_not_bound",
                "subscription must be refused: {sub_reply}"
            );
        }
        other => panic!("expected Sub refusal event, got {other:?}"),
    }

    // A door method (not a verb): refused as an unbound key.
    let method_req = json!({"method": "status", "params": {}}).to_string();
    let method_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&stranger_key, 3, method_req.as_bytes())
            .expect("method reply"),
    )
    .expect("json");
    assert_eq!(
        method_reply["error"]["data"]["word"], "people.key_not_bound",
        "door method must be refused: {method_reply}"
    );

    // `people.accept_invite` targeting ANOTHER invitation (Grace's): refused.
    let wrong_inv_req = json!({
        "verb": "people.accept_invite",
        "step": "prepare",
        "invitation": grace_inv,
    })
    .to_string();
    let wrong_inv_reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&stranger_key, 4, wrong_inv_req.as_bytes())
            .expect("wrong inv reply"),
    )
    .expect("json");
    assert_eq!(
        wrong_inv_reply["error"]["data"]["word"], "people.not_the_invitee",
        "accepting another invitation must be refused: {wrong_inv_reply}"
    );

    let _ = wire.close();
    assert_eq!(roster_count(&home), initial_roster);
}

#[test]
fn no_row_log_or_kept_answer_holds_the_secret_or_the_line() {
    let mut home = rooted_home_with_trace();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));

    let invite_params = json!({
        "verb": "people.invite",
        "args": {
            "kind": "Human",
            "label": "Heidi",
            "lasts": 86_400_000,
            "by_link": true,
            "asks_account": false,
        },
        "call": "heidi-link-invite",
    });
    let first_reply = home.ask("call", invite_params.clone());
    assert_eq!(first_reply["result"]["answer"], "done", "{first_reply}");
    let line = first_reply["result"]["invite_line"]
        .as_str()
        .expect("invite_line on first answer")
        .to_owned();
    let parsed = InviteLine::parse(&line).expect("parse invite line");
    let secret = *parsed.secret();
    let secret_hex = core_base::hex::encode(&secret);
    let secret_hex_upper = secret_hex.to_ascii_uppercase();

    // The JSON output of the first answer holds Invited only, never the line or secret.
    let first_output_text = first_reply["result"]["output"].to_string();
    assert!(!first_output_text.contains(&line));
    assert!(!first_output_text.contains(&secret_hex));
    assert!(!first_output_text.contains(&secret_hex_upper));

    // 1. Kept answer (repeat of same call id): returns Invited, NEVER the line or secret.
    let repeated = home.ask("call", invite_params.clone());
    assert_eq!(repeated["result"]["answer"], "done", "{repeated}");
    assert_eq!(
        repeated["result"]["output"],
        first_reply["result"]["output"]
    );
    assert!(
        repeated["result"].get("invite_line").is_none(),
        "kept answer must never carry invite_line: {repeated}"
    );
    let repeated_text = repeated.to_string();
    assert!(!repeated_text.contains(&line));
    assert!(!repeated_text.contains(&secret_hex));
    assert!(!repeated_text.contains(&secret_hex_upper));

    // 2. Before accept: stop the host and verify NO row in the store, NO file in data/ or keys/,
    // and NO line of host.log holds the secret's bytes, hex, or the invite line.
    home.stop();
    {
        let host = home.machine.open();
        let snap = host.gate().store_snapshot();
        let mut checked_rows = 0usize;
        for (key, row) in snap.raw_rows() {
            checked_rows += 1;
            for blob in [&key.key[..], &row.body[..]] {
                assert!(
                    !contains_bytes(blob, &secret),
                    "row {} held raw secret before accept",
                    key.table
                );
                assert!(
                    !contains_bytes(blob, secret_hex.as_bytes()),
                    "row {} held hex secret before accept",
                    key.table
                );
                assert!(
                    !contains_bytes(blob, line.as_bytes()),
                    "row {} held invite line before accept",
                    key.table
                );
            }
        }
        assert!(checked_rows > 0, "must scan stored rows before accept");
        host.close();
    }
    let mut files = Vec::new();
    scan_dir_files(&home.machine.data(), &mut files);
    scan_dir_files(&home.machine.keys(), &mut files);
    assert!(!files.is_empty(), "must scan vault and key files");
    for (name, bytes) in &files {
        assert!(!contains_bytes(bytes, &secret), "{name} held raw secret");
        assert!(
            !contains_bytes(bytes, secret_hex.as_bytes()),
            "{name} held hex secret"
        );
        assert!(
            !contains_bytes(bytes, line.as_bytes()),
            "{name} held invite line"
        );
    }
    let log_before = std::fs::read(home.file("host.log")).expect("host.log");
    assert!(!contains_bytes(&log_before, &secret));
    assert!(!contains_bytes(&log_before, secret_hex.as_bytes()));
    assert!(!contains_bytes(&log_before, secret_hex_upper.as_bytes()));
    assert!(!contains_bytes(&log_before, line.as_bytes()));

    // 3. Restart, join over the outside door, and verify run log, keys folders, invitation row,
    // and kept answers still hold neither the line nor the secret.
    home.open();
    let heidi_keys = home.file("heidi-keys");
    let joined = join_by_invite_line(&line, &heidi_keys, Some(&home.ws_door()))
        .expect("heidi joins after restart");
    assert_eq!(
        json!(joined.person),
        first_reply["result"]["output"]["person"]
    );

    let repeated_after = home.ask("call", invite_params);
    assert!(repeated_after["result"].get("invite_line").is_none());
    let repeated_after_text = repeated_after.to_string();
    assert!(!repeated_after_text.contains(&line));
    assert!(!repeated_after_text.contains(&secret_hex));

    home.stop();
    let log_after = std::fs::read(home.file("host.log")).expect("host.log after join");
    assert!(!contains_bytes(&log_after, &secret));
    assert!(!contains_bytes(&log_after, secret_hex.as_bytes()));
    assert!(!contains_bytes(&log_after, secret_hex_upper.as_bytes()));
    assert!(!contains_bytes(&log_after, line.as_bytes()));

    let mut key_files = Vec::new();
    scan_dir_files(&home.machine.keys(), &mut key_files);
    scan_dir_files(&heidi_keys, &mut key_files);
    assert!(!key_files.is_empty(), "must scan key files after accept");
    for (name, bytes) in &key_files {
        assert!(!contains_bytes(bytes, &secret), "{name} held raw secret");
        assert!(
            !contains_bytes(bytes, secret_hex.as_bytes()),
            "{name} held hex secret"
        );
        assert!(
            !contains_bytes(bytes, line.as_bytes()),
            "{name} held invite line"
        );
    }
    {
        let host = home.machine.open();
        let snap = host.gate().store_snapshot();
        let (mut saw_invitation, mut saw_call) = (false, false);
        for (key, row) in snap.raw_rows() {
            assert!(
                !contains_bytes(&row.body, line.as_bytes()),
                "row {} held invite line after accept",
                key.table
            );
            if key.table.as_str() == "people.invitation" || key.table.as_str() == "gate.call" {
                saw_invitation |= key.table.as_str() == "people.invitation";
                saw_call |= key.table.as_str() == "gate.call";
                assert!(
                    !contains_bytes(&row.body, &secret),
                    "row {} held raw secret after accept",
                    key.table
                );
                assert!(
                    !contains_bytes(&row.body, secret_hex.as_bytes()),
                    "row {} held hex secret after accept",
                    key.table
                );
            }
        }
        assert!(
            saw_invitation && saw_call,
            "must check both people.invitation and gate.call rows after accept"
        );
        host.close();
    }
}

#[test]
fn with_no_address_known_the_answer_says_so_and_the_join_with_an_address_beside_comes_in() {
    let home = rooted_home();
    assert_eq!(
        home.setting("machine.ws_address"),
        json!(""),
        "machine.ws_address must default to empty"
    );

    // Invite succeeds with no reachable address known, line carries none, answer says so by word.
    let invited = invite_by_link(&home, "Ivan", 86_400_000);
    assert_eq!(invited["answer"], "done");
    let person = invited["output"]["person"].clone();
    assert_eq!(
        invited["invite_address_missing"], INVITE_ADDRESS_MISSING,
        "answer must say no address is known by word: {invited}"
    );
    let line = invited["invite_line"]
        .as_str()
        .expect("invite_line still handed")
        .to_owned();
    let parsed = InviteLine::parse(&line).expect("parse no-address line");
    assert_eq!(parsed.address(), None, "line must carry no address");

    // Joining without an address beside is refused by `host.invite_address_missing` before making a key.
    let ivan_keys = home.file("ivan-keys");
    let missing =
        join_by_invite_line(&line, &ivan_keys, None).expect_err("join without address refuses");
    assert_eq!(missing.word(), INVITE_ADDRESS_MISSING);
    assert!(
        !ivan_keys.exists(),
        "missing address must refuse before creating a key"
    );

    // Joining with the outside door address given beside the line via the program command succeeds.
    let ws_addr = home.ws_door();
    let out = home
        .program()
        .arg("join")
        .arg(&ivan_keys)
        .arg(&line)
        .arg("--address")
        .arg(&ws_addr)
        .output()
        .expect("run join with --address");
    assert!(
        out.status.success(),
        "join --address failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let joined: Value = serde_json::from_slice(&out.stdout).expect("join JSON");
    assert_eq!(joined["person"], person);
    assert_eq!(joined["created_key"], json!(true));

    // Prove Ivan's new key works at the outside door and names Ivan as actor.
    let ivan_key = OwnKey::open(&ivan_keys).expect("ivan key");
    let mut wire = connect_outside_door(&ws_addr, &ivan_key);
    let face_req = json!({
        "verb": "people.set_own_face",
        "args": {"face": 5},
        "call": "ivan-face"
    })
    .to_string();
    let reply: Value = serde_json::from_slice(
        &wire
            .call_reply(&ivan_key, 1, face_req.as_bytes())
            .expect("ivan call"),
    )
    .expect("json");
    assert_eq!(reply["result"]["answer"], "done");
    assert_eq!(
        reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": person})
    );
    let _ = wire.close();
}

struct ServedUnrooted {
    machine: Machine,
    owner_door: PathBuf,
    ws_addr: String,
    serving: Option<std::thread::JoinHandle<Host>>,
}

impl ServedUnrooted {
    fn open_with_invite(label: &str) -> (Self, PersonId, String) {
        let machine = Machine::new();
        let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
        opening.first_person = "Ann".to_owned();
        opening.start = Start::NoRootYet;
        let mut host = open_host(opening);
        assert!(
            !host.gate().standing().rooted,
            "unrooted vault must report rooted=false"
        );
        assert!(
            host.gate().standing().vault.is_none(),
            "unrooted vault must carry no vault id"
        );

        let args = people::InviteArgs {
            kind: PersonKind::Human,
            label: label.to_owned(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&args).expect("invite args encode"),
            ..ActInput::default()
        }
        .encode();
        let answer = host.call(CallReq {
            call: CallId::of(&[b"unrooted-link-invite", label.as_bytes()]),
            verb: people::INVITE,
            input,
            presented: Presented::OneMachine,
            for_whom: None,
            place: core_vault::log::log_place(),
        });
        let CallAnswer::Done { output, .. } = answer else {
            panic!("unrooted people.invite must succeed, got {answer:?}");
        };
        let handed: HandedValue =
            postcard::from_bytes(&output).expect("invite link returns HandedValue");
        let invited: people::Invited =
            postcard::from_bytes(&handed.answer).expect("invite link answers Invited");
        let secret: [u8; 32] = handed
            .value
            .try_into()
            .expect("invite link secret is 32 bytes");
        let line = InviteLine::new(
            None,
            None,
            host.gate().machine(),
            invited.invitation,
            secret,
        )
        .encode();

        let owner_door = door::door_in(&machine.keys());
        let seats_door = machine.folder().join("seats");
        let owner_for_thread = owner_door.clone();
        let seats_for_thread = seats_door.clone();
        let serving = std::thread::spawn(move || {
            host.serve_with_seats(&owner_for_thread, Some(&seats_for_thread))
                .expect("unrooted host serves its doors");
            host
        });
        let status = wait_for("unrooted host status with ws_door", || {
            assert!(!serving.is_finished(), "unrooted host ended early");
            let reply = door::ask(&owner_door, "status", &json!({})).ok()?;
            let result = reply.get("result")?;
            result.get("ws_door")?.as_str()?;
            Some(result.clone())
        });
        assert_eq!(
            status["rooted"],
            json!(false),
            "served vault stays unrooted"
        );
        assert!(status["vault"].is_null(), "served vault has no vault id");
        let ws_addr = status["ws_door"]
            .as_str()
            .expect("ws_door address")
            .to_owned();

        (
            Self {
                machine,
                owner_door,
                ws_addr,
                serving: Some(serving),
            },
            invited.person,
            line,
        )
    }

    fn stop_and_count_roster(&mut self) -> usize {
        let serving = self.serving.take().expect("unrooted host is still serving");
        door::ask(&self.owner_door, "stop", &json!({})).expect("stop unrooted host");
        let mut host = serving.join().expect("unrooted host thread joins");
        let answer = host.call(CallReq {
            call: CallId::of(&[b"unrooted-roster-read"]),
            verb: people::READ,
            input: ActInput::default().encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place: core_vault::log::log_place(),
        });
        let CallAnswer::Done { output, .. } = answer else {
            panic!("unrooted people.read must succeed, got {answer:?}");
        };
        let who: people::WhoIsIn = postcard::from_bytes(&output).expect("WhoIsIn decodes");
        let count = who.people.len();
        host.close();
        count
    }
}

impl Drop for ServedUnrooted {
    fn drop(&mut self) {
        if let Some(serving) = self.serving.take() {
            let _ = door::ask(&self.owner_door, "stop", &json!({}));
            if let Ok(host) = serving.join() {
                host.close();
            }
        }
    }
}

fn assert_repeat_after_lost_answer_ends_closed(
    ws_addr: &str,
    line: &str,
    keys_folder: &Path,
    expected_person: PersonId,
    expected_rooted: bool,
) {
    let parsed = InviteLine::parse(line).expect("parse invite line");
    let bob_key = OwnKey::make(keys_folder).expect("make invitee key");

    // Open two extra invitee wires BEFORE the first join lands, so their prepare and land steps
    // deterministically execute AFTER the key is bound and the invitation is closed.
    let mut wire_late_prepare = connect_as_invitee(ws_addr, &bob_key, &parsed);
    let mut wire_late_land = connect_as_invitee(ws_addr, &bob_key, &parsed);
    let prep_req = json!({
        "verb": "people.accept_invite",
        "step": "prepare",
        "invitation": parsed.invitation(),
    })
    .to_string();
    let prep_reply: Value = serde_json::from_slice(
        &wire_late_land
            .call_reply(&bob_key, 1, prep_req.as_bytes())
            .expect("pre-land prepare reply"),
    )
    .expect("pre-land prepare json");
    assert_eq!(prep_reply["result"]["answer"], "prepared", "{prep_reply}");
    assert_eq!(
        prep_reply["result"]["rooted"],
        json!(expected_rooted),
        "{prep_reply}"
    );
    let late_signed_act_raw = if expected_rooted {
        let hex_body = prep_reply["result"]["act_body_raw"]
            .as_str()
            .expect("rooted prepare returns act_body_raw");
        let raw_body = core_base::hex::decode_vec_any_case(hex_body).expect("act_body_raw hex");
        let body: ActBody = postcard::from_bytes(&raw_body).expect("ActBody decodes");
        let signed = bob_key
            .sign_invitee_act(body, &parsed)
            .expect("invitee signs prepared accept");
        let raw_signed = postcard::to_allocvec(&signed).expect("signed act encodes");
        Some(core_base::hex::encode(&raw_signed))
    } else {
        assert!(prep_reply["result"]["act_body_raw"].is_null());
        None
    };

    // 1. First join completes (opening the existing key in `keys_folder`).
    let joined = join_by_invite_line(line, keys_folder, Some(ws_addr))
        .expect("first join succeeds over outside door");
    assert_eq!(joined.person, expected_person);
    assert_eq!(joined.key, bob_key.public());
    assert!(!joined.created_key);

    // Proved as the invited person over a standing outside-door connection.
    let mut standing = connect_outside_door(ws_addr, &bob_key);
    let face_req = json!({
        "verb": "people.set_own_face",
        "args": {"face": 3},
        "call": "bob-own-face-repeat-test"
    })
    .to_string();
    let face_reply: Value = serde_json::from_slice(
        &standing
            .call_reply(&bob_key, 1, face_req.as_bytes())
            .expect("standing face reply"),
    )
    .expect("standing face json");
    assert_eq!(face_reply["result"]["answer"], "done", "{face_reply}");
    assert_eq!(
        face_reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": expected_person}),
        "{face_reply}"
    );
    let _ = standing.close();

    // 2. Repeat after a lost answer (same line + same keys folder) hitting bind_invitee_connection:
    // must end by `people.invitation_closed`, never `people.bad_proof`.
    let repeat_err = join_by_invite_line(line, keys_folder, Some(ws_addr))
        .expect_err("repeat after lost answer must refuse");
    assert_eq!(
        repeat_err.word(),
        "people.invitation_closed",
        "repeat after lost answer must end by closed word, got {repeat_err}"
    );
    assert_eq!(
        OwnKey::open(keys_folder)
            .expect("keys folder intact after repeat")
            .public(),
        bob_key.public()
    );

    // 3. In-flight repeat reaching answer_invitee_prepare after key binding: also closed word.
    let late_prep_reply: Value = serde_json::from_slice(
        &wire_late_prepare
            .call_reply(&bob_key, 1, prep_req.as_bytes())
            .expect("late prepare reply"),
    )
    .expect("late prepare json");
    assert_eq!(
        late_prep_reply["error"]["data"]["word"], "people.invitation_closed",
        "late prepare after key binding must end by closed word: {late_prep_reply}"
    );
    let _ = wire_late_prepare.close();

    // 4. In-flight repeat reaching answer_invitee_land after key binding: also closed word.
    let land_req = json!({
        "verb": "people.accept_invite",
        "step": "land",
        "invitation": parsed.invitation(),
        "signed_act_raw": late_signed_act_raw,
    })
    .to_string();
    let late_land_reply: Value = serde_json::from_slice(
        &wire_late_land
            .call_reply(&bob_key, 2, land_req.as_bytes())
            .expect("late land reply"),
    )
    .expect("late land json");
    assert_eq!(
        late_land_reply["error"]["data"]["word"], "people.invitation_closed",
        "late land after key binding must end by closed word: {late_land_reply}"
    );
    let _ = wire_late_land.close();

    // 5. Same bound key with a wrong secret must NOT map to `people.invitation_closed`.
    let mut wrong_secret = *parsed.secret();
    wrong_secret[0] ^= 0xff;
    let wrong_line = InviteLine::new(
        parsed.address().map(str::to_owned),
        parsed.vault(),
        parsed.machine(),
        parsed.invitation(),
        wrong_secret,
    )
    .encode();
    let wrong_err = join_by_invite_line(&wrong_line, keys_folder, Some(ws_addr))
        .expect_err("already-bound key with wrong secret must refuse");
    assert_eq!(
        wrong_err.word(),
        "people.bad_proof",
        "already-bound key with wrong secret must stay bad_proof, got {wrong_err}"
    );
}

#[test]
fn a_join_told_again_after_a_lost_answer_in_an_unrooted_vault_ends_by_the_closed_word() {
    let (mut unrooted, expected_person, line) = ServedUnrooted::open_with_invite("Bob");
    let bob_keys = unrooted.machine.folder().join("bob-keys");
    assert_repeat_after_lost_answer_ends_closed(
        &unrooted.ws_addr,
        &line,
        &bob_keys,
        expected_person,
        false,
    );
    assert_eq!(
        unrooted.stop_and_count_roster(),
        2,
        "repeat after lost answer in an unrooted vault must never add a second person"
    );
}

#[test]
fn a_join_told_again_after_a_lost_answer_in_a_rooted_vault_ends_by_the_closed_word() {
    let home = rooted_home();
    let ws_addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": ws_addr}));
    let initial_roster = roster_count(&home);

    let invited = invite_by_link(&home, "Bob", 86_400_000);
    assert_eq!(invited["answer"], "done");
    let expected_person: PersonId =
        serde_json::from_value(invited["output"]["person"].clone()).expect("invited PersonId");
    let line = invited["invite_line"]
        .as_str()
        .expect("invite_line beside invite answer")
        .to_owned();

    let bob_keys = home.file("bob-keys");
    assert_repeat_after_lost_answer_ends_closed(&ws_addr, &line, &bob_keys, expected_person, true);
    assert_eq!(
        roster_count(&home),
        initial_roster + 1,
        "repeat after lost answer in a rooted vault must never add a second person"
    );
}
