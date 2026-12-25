//! End-to-end proofs of row `two-machines-link-over-a-network-at-the-outside-door`: two hosts of
//! one vault linked over loopback TCP through the outside WebSocket door, only ONE given the
//! other's address, the kit owning the order with no sleeps.

use core_machine::{MachineId, PEER_REDIAL_DEFAULT_MS, PURPOSE_WS_DOOR_PROOF};
use core_secret::Keystore;
use host_node::door::REFUSAL_HEADER;
use host_node::door::ws_client::{
    MAX_GREETING_BYTES, PEER_PROOF_HEADER, PeerLinkProof, SealedGreeting, SealedStream,
    TLS_RECORD_HANDSHAKE, connect_peer_stream, refusal_word,
};
use proofs_host::joined::{NetworkJoined, TcpLink};
use proofs_host::program::{Home, PATIENCE, note, text, wait_for, word};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

const PACKS: [&str; 2] = ["notes", "talk"];

fn room_read(room: &Value) -> Value {
    json!({"room": room, "after": null, "rows": 16})
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// (a) A turn posted at A is read at B and a note written at B is read at A, over ONE dialled TCP
/// connection (only B was given A's address; A has no `--peer` flag).
#[test]
fn a_turn_at_a_is_read_at_b_and_a_note_at_b_is_read_at_a_over_one_dialled_connection() {
    let pair = NetworkJoined::with(&PACKS);
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);

    // Direction A -> B: a turn posted at A is read at B.
    let room = a.room(&[&mia]);
    let turn_words = "The kiln is lit over the outside door.";
    let turn = a.post(&room, turn_words, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    wait_for("the turn posted at A to be read at B", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_words)
            .then_some(())
    });

    // Direction B -> A: a note written at B is read at A.
    let note_words = "The blue glaze held cleanly on B.";
    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "Glaze", note_words, &[]),
    );
    let view = json!({"note": written["note"]});
    let read_at_a = wait_for("the note written at B to be read at A", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_words);

    // Exactly ONE dialled TCP connection carried the entire join and both directions.
    assert_eq!(
        pair.link.accepted_count(),
        1,
        "expected exactly one dialled TCP connection for both directions"
    );
}

/// (b) A key that is no machine of the vault dials: it is handed nothing, nothing of it is taken,
/// and the closed refusal word is asserted.
#[test]
fn a_key_that_is_no_machine_of_the_vault_dials_and_is_handed_nothing_and_nothing_of_it_is_taken() {
    let a = Home::with(&PACKS);
    let mia = a.person("mia");
    a.member(&mia);
    let room = a.room(&[&mia]);
    let held_turn = "Vault A turn that no outsider may read.";
    let held_note = "Vault A note that no outsider may read.";
    let turn = a.post(&room, held_turn, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    a.by(
        &mia,
        "notes.create",
        note("observation", "Private", held_note, &[]),
    );
    let a_machine = MachineId(a.machine_id());
    let a_ws_addr = a.ws_door();

    // 1. Direct dial by a freshly generated key that is no machine of vault A:
    //    must be refused with `machine.unknown_machine` before switching protocols.
    let mut ks = Keystore::in_memory();
    let outsider_handle = ks.generate();
    let outsider_signer = ks
        .signer_for(&outsider_handle, PURPOSE_WS_DOOR_PROOF)
        .expect("outsider signer");
    let (tls, binding) = SealedStream::connect_tcp(&a_ws_addr, Some(PATIENCE)).expect("tls dial");
    let err = match connect_peer_stream(
        tls,
        binding,
        &format!("wss://{a_ws_addr}/door"),
        a_machine,
        &outsider_signer,
    ) {
        Err(err) => err,
        Ok(_) => panic!("outsider machine must be refused"),
    };
    assert_eq!(
        refusal_word(&err),
        Some(core_machine::words::UNKNOWN_MACHINE.as_str()),
        "unexpected refusal word for outsider machine: {err}"
    );

    // 2. Verify raw HTTP refusal response carries the refusal word and hands ZERO vault bytes.
    let (mut tls, binding) =
        SealedStream::connect_tcp(&a_ws_addr, Some(PATIENCE)).expect("raw tls dial");
    let mut greeting_line = Vec::new();
    (&mut tls)
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut greeting_line)
        .expect("read sealed greeting");
    let greeting: SealedGreeting = serde_json::from_slice(&greeting_line).expect("parse greeting");
    let proved_door = greeting
        .verify(a_machine.0, &binding)
        .expect("door proves itself");
    let proof = PeerLinkProof::sign(&outsider_signer, &binding, &greeting.salt, &proved_door);
    let proof_hex = core_base::hex::encode(&serde_json::to_vec(&proof).expect("encode proof"));
    let ws_key = format!("{}==", "A".repeat(22));
    let upgrade_req = format!(
        "GET /door HTTP/1.1\r\n\
         Host: {a_ws_addr}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         {PEER_PROOF_HEADER}: {proof_hex}\r\n\
         \r\n"
    );
    tls.write_all(upgrade_req.as_bytes())
        .expect("write upgrade");
    tls.flush().expect("flush upgrade");
    let mut raw_resp = Vec::new();
    let _ = tls.read_to_end(&mut raw_resp);
    let resp_text = String::from_utf8_lossy(&raw_resp);
    assert!(
        resp_text.starts_with("HTTP/1.1 401 "),
        "expected HTTP 401 refusal, got: {resp_text}"
    );
    assert!(
        resp_text.contains(&format!(
            "{REFUSAL_HEADER}: {}",
            core_machine::words::UNKNOWN_MACHINE.as_str()
        )) || resp_text.to_ascii_lowercase().contains(&format!(
            "{}: {}",
            REFUSAL_HEADER.to_ascii_lowercase(),
            core_machine::words::UNKNOWN_MACHINE.as_str()
        )),
        "expected refusal word header in HTTP 401: {resp_text}"
    );
    assert!(
        !contains_bytes(&raw_resp, held_turn.as_bytes())
            && !contains_bytes(&raw_resp, held_note.as_bytes()),
        "outsider received vault content"
    );
    let (_, body) = resp_text
        .split_once("\r\n\r\n")
        .expect("HTTP response header/body split");
    assert!(
        body.is_empty(),
        "refused outsider must be handed zero body bytes, got: {body:?}"
    );

    // 3. A second real host of ANOTHER vault dials A through a proxy: A refuses it, hands it
    //    nothing, and takes none of its rows.
    let proxy = TcpLink::to(a_ws_addr);
    let mut stranger = Home::of_its_own(&PACKS);
    assert_ne!(
        stranger.status["vault"], a.status["vault"],
        "stranger must belong to a separate vault"
    );
    let stranger_note = "stranger-note-must-not-cross-310942";
    stranger.note("observation", "Stranger", stranger_note, &[]);
    stranger.set_machine("machine.peer_redial_ms", json!({"Int": 50}));
    let a_id = text(&a.status["machine"]).to_owned();
    stranger.with_peer(&a_id, &proxy.addr());

    // Wait for stranger's dialled connection to reach A and be closed on refusal (zero sleep).
    proxy.wait_for_closed_count(1);
    assert!(
        proxy.accepted_count() >= 1,
        "stranger host must have dialled A"
    );

    // Nothing of stranger was taken by A; nothing of A reached stranger.
    let a_notes = a.owner("notes.list", json!({}));
    assert!(
        !a_notes.to_string().contains(stranger_note),
        "A took a note from a machine not in its vault: {a_notes}"
    );
    let a_turns = a.turns(&room, 16);
    assert!(
        !a_turns.to_string().contains(stranger_note),
        "A took turn data from a machine not in its vault: {a_turns}"
    );
    let stranger_notes = stranger.owner("notes.list", json!({}));
    assert!(
        !stranger_notes.to_string().contains(held_note)
            && !stranger_notes.to_string().contains(held_turn),
        "stranger was handed rows of vault A: {stranger_notes}"
    );
}

/// (c) The connection is cut: both doors still answer meanwhile; after automatic redial (paced by
/// `machine.peer_redial_ms`, with no act of a person), the missing rows reach both machines.
#[test]
fn a_cut_connection_is_dialled_again_and_the_missing_rows_reach_both() {
    let pair = NetworkJoined::with(&PACKS);
    assert_eq!(
        pair.first.setting("machine.peer_redial_ms"),
        json!(PEER_REDIAL_DEFAULT_MS),
        "machine.peer_redial_ms must hold its default"
    );
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);
    let room = a.room(&[&mia]);

    // Confirm initial turn crosses on connection #1.
    let before_cut = "Before the cut: the kiln is warm.";
    let turn1 = a.post(&room, before_cut, json!([]));
    a.by(&mia, "talk.turn.post", turn1);
    wait_for("initial turn at B before cut", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(before_cut)
            .then_some(())
    });
    assert_eq!(pair.link.accepted_count(), 1);

    // Cut the TCP connection deterministically.
    pair.cut();

    // Both machines still answer their own doors while cut.
    let status_a = a.ask("status", json!({}))["result"].clone();
    let status_b = b.ask("status", json!({}))["result"].clone();
    assert_eq!(status_a["vault"], status_b["vault"]);

    let turn_while_cut = "Posted at A while the connection was cut.";
    let turn2 = a.post(&room, turn_while_cut, json!([]));
    a.by(&mia, "talk.turn.post", turn2);

    let note_while_cut = "Written at B while the connection was cut.";
    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "CutNote", note_while_cut, &[]),
    );
    let view = json!({"note": written["note"]});

    // Neither row has crossed while cut.
    let b_turns_cut = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
    assert!(
        !b_turns_cut["result"]["output"]["turns"]
            .to_string()
            .contains(turn_while_cut),
        "turn crossed while connection was cut"
    );
    let a_note_cut = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
    assert_eq!(word(&a_note_cut), "notes.no_such_note");

    // Mend the network with NO act on A or B: B redials automatically and both missing rows arrive.
    pair.mend();
    wait_for("missing turn from A reaches B after redial", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_while_cut)
            .then_some(())
    });
    let read_at_a = wait_for("missing note from B reaches A after redial", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_while_cut);
    assert!(
        pair.link.accepted_count() >= 2,
        "expected automatic redial after cut, saw {} connection(s)",
        pair.link.accepted_count()
    );
}

/// (d) The raw bytes of a linked connection, captured on the wire in the test, hold no part of
/// either marker text that crossed in either direction.
#[test]
fn the_bytes_of_a_linked_connection_hold_no_part_of_a_marker_that_crossed() {
    let pair = NetworkJoined::with(&PACKS);
    let mia = pair.member("mia");
    let (a, b) = (&pair.first, &pair.second);
    let room = a.room(&[&mia]);

    let turn_marker = "cobalt-cedar-turn-sentinel-91827364";
    let note_marker = "amber-willow-note-sentinel-46372819";

    let turn = a.post(&room, turn_marker, json!([]));
    a.by(&mia, "talk.turn.post", turn);
    wait_for("turn marker crosses A -> B", || {
        let answer = b.call_as(&mia, &b.place, "talk.read.room", room_read(&room));
        answer["result"]["output"]["turns"]
            .to_string()
            .contains(turn_marker)
            .then_some(())
    });

    let written = b.by(
        &mia,
        "notes.create",
        note("observation", "MarkerNote", note_marker, &[]),
    );
    let view = json!({"note": written["note"]});
    let read_at_a = wait_for("note marker crosses B -> A", || {
        let answer = a.call_as(&mia, &a.place, "notes.brief.view", view.clone());
        (answer["result"]["answer"] == "done").then_some(answer)
    });
    assert_eq!(read_at_a["result"]["output"]["text"], note_marker);

    let wire = pair.link.captured_bytes();
    assert!(
        wire.len() > 256,
        "expected real wire bytes on linked connection, got {} bytes",
        wire.len()
    );
    assert_eq!(
        wire[0], TLS_RECORD_HANDSHAKE,
        "linked connection must begin with TLS 1.3 handshake record"
    );
    assert_eq!(
        pair.link.accepted_count(),
        1,
        "expected a single sealed TCP connection"
    );

    // Neither marker, nor any 6-byte part or hex encoding of either marker, appears on the wire.
    for marker in [turn_marker, note_marker] {
        assert!(
            !contains_bytes(&wire, marker.as_bytes()),
            "wire bytes leaked full marker {marker}"
        );
        for part in marker.as_bytes().windows(6) {
            assert!(
                !contains_bytes(&wire, part),
                "wire bytes leaked 6-byte part {:?} of marker {marker}",
                String::from_utf8_lossy(part)
            );
        }
        let hex_lower = core_base::hex::encode(marker.as_bytes());
        assert!(
            !contains_bytes(&wire, hex_lower.as_bytes()),
            "wire bytes leaked hex encoding of marker {marker}"
        );
    }
}
