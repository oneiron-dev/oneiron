//! End-to-end tests of row `an-invited-person-comes-in-at-the-outside-door-by-one-line` over the
//! live outside WebSocket door on loopback in a rooted vault.

use core_gate::core_body::part_b::people;
use core_gate::open::Start;
use core_gate::types::{CallId, CallReq};
use core_pack_api::ActInput;
use core_people::{InvitationId, PersonId, Presented};
use core_vault::ActBody;
use host_node::door::{
    INVITE_ADDRESS_MISSING, INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, InviteLine, OwnKey,
    TURN_TRACE_VAR, join_by_invite_line, ws_client,
};
use proofs_host::program::{Home, fed, program_is, said, text, word};
use proofs_host::{decode, done, seats::Served};
use serde_json::{Value, json};
use std::io::BufReader;
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use super::{
    DAY_MS, PROGRAM, connect,
    http::{read_greeting_line, read_until_eof_or_close, unauthorized, write_upgrade},
    invite_by_link, invite_unrooted, rooted_home, roster_count, ws_call,
};
use proofs_harness::recording::holds;

fn advertised() -> (Home, String) {
    let home = rooted_home();
    let addr = home.ws_door();
    home.set_machine("machine.ws_address", json!({"Text": addr}));
    (home, addr)
}

fn connect_outside_door(addr: &str, key: &OwnKey) -> ws_client::Wire<TcpStream> {
    let stream = connect(addr);
    let uri = format!("ws://{addr}/door");
    ws_client::Wire::open_with_options(stream, &uri, None, key, None)
        .expect("standing key connects over outside door")
}

fn connect_as_invitee(addr: &str, key: &OwnKey, line: &InviteLine) -> ws_client::Wire<TcpStream> {
    let stream = connect(addr);
    let uri = format!("ws://{addr}/door");
    ws_client::Wire::open_as_invitee(stream, &uri, key, line, None)
        .expect("invitee proof admitted at outside door")
}

fn check_files(dir: &Path, clean: &impl Fn(&[u8], &str)) -> usize {
    let mut count = 0;
    for entry in dir.read_dir().unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            count += check_files(&path, clean);
        } else if kind.is_file() {
            clean(&std::fs::read(&path).unwrap(), &path.display().to_string());
            count += 1;
        }
    }
    count
}

fn set_own_face(
    wire: &mut ws_client::Wire<TcpStream>,
    key: &OwnKey,
    id: u64,
    call: &str,
    face: u8,
    person: Value,
) {
    let req = json!({"verb": "people.set_own_face", "args": {"face": face}, "call": call});
    let reply = ws_call(wire, key, id, &req);
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    assert_eq!(
        reply["result"]["receipt"]["actor"],
        json!({"kind":"Person", "id":person})
    );
}

#[test]
fn an_invited_person_comes_in_by_the_line_over_the_outside_door_in_a_rooted_vault() {
    let (home, ws_addr) = advertised();

    let invited = invite_by_link(&home, "Bob", DAY_MS);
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

    let bob_keys = home.file("bob-keys");
    let out = fed(
        home.program().arg("join").arg(&bob_keys),
        format!("{line}\n").as_bytes(),
    );
    let joined: Value = serde_json::from_str(&said(out)).unwrap();
    assert_eq!(joined["person"], person);
    assert_eq!(joined["created_key"], json!(true));
    assert_eq!(joined["vault"], home.status["vault"]);
    assert_eq!(joined["machine"], home.status["machine"]);

    let bob_key = OwnKey::open(&bob_keys).expect("bob key created in keys folder");
    let mut wire = connect_outside_door(&ws_addr, &bob_key);

    let read = json!({"verb":"people.read", "args":null, "call":"bob-read-no-grant"});
    let denied = ws_call(&mut wire, &bob_key, 1, &read);
    assert_eq!(word(&denied), "grant.missing_power");
    set_own_face(&mut wire, &bob_key, 2, "bob-own-face", 2, person.clone());

    home.give(json!({"kind": "Person", "id": person}), &["memory.read"]);
    let own =
        json!({"verb":"people.read_own", "args":null, "place":home.place, "call":"bob-read-own"});
    let own_reply = ws_call(&mut wire, &bob_key, 3, &own);
    assert_eq!(own_reply["result"]["answer"], "done", "{own_reply}");
    assert_eq!(own_reply["result"]["output"], person);
    assert_eq!(
        own_reply["result"]["receipt"]["actor"],
        json!({"kind": "Person", "id": person})
    );
    let _ = wire.close();

    let before = roster_count(&home);
    let repeat_err = join_by_invite_line(&line, &bob_keys, None)
        .expect_err("repeat of same line with same key folder must not admit twice");
    assert_eq!(repeat_err.word(), "people.invitation_closed");
    assert_eq!(roster_count(&home), before);
}

#[test]
fn the_same_line_again_or_after_a_withdraw_or_its_end_lets_nobody_new_in() {
    let (home, _) = advertised();
    let initial_roster = roster_count(&home);

    let first = invite_by_link(&home, "Bob", DAY_MS);
    let first_line = text(&first["invite_line"]);
    let joined = join_by_invite_line(first_line, &home.file("bob-1"), None).unwrap();
    assert_eq!(json!(joined.person), first["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);

    let closed = |line: &str, keys: &str| {
        let error = join_by_invite_line(line, &home.file(keys), None).unwrap_err();
        assert_eq!(error.word(), "people.invitation_closed");
        assert_eq!(roster_count(&home), initial_roster + 1);
    };
    closed(first_line, "bob-2");
    let withdrawn = invite_by_link(&home, "Carol", DAY_MS);
    home.owner(
        "people.withdraw_invitation",
        json!({"invitation":withdrawn["output"]["invitation"]}),
    );
    closed(text(&withdrawn["invite_line"]), "carol-keys");

    // A tick can close the invitation before the join reports its expiry.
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

    let bad_keys = home.file("bad-line-keys");
    let err_bad = join_by_invite_line("not-a-valid-invite-line", &bad_keys, None)
        .expect_err("unreadable line refused");
    assert_eq!(err_bad.word(), INVITE_LINE_UNREADABLE);
    assert!(!bad_keys.exists(), "unreadable line must not create a key");
    assert_eq!(roster_count(&home), initial_roster + 1);
}

#[test]
fn a_wrong_secret_is_refused_and_the_right_line_still_comes_in() {
    let (home, ws_addr) = advertised();
    let initial_roster = roster_count(&home);

    let invited = invite_by_link(&home, "Eve", DAY_MS);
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

    let eve_keys = home.file("eve-right");
    let joined = join_by_invite_line(right_line, &eve_keys, None)
        .expect("right line still comes in after wrong secret");
    assert_eq!(json!(joined.person), invited["output"]["person"]);
    assert_eq!(roster_count(&home), initial_roster + 1);

    let eve_key = OwnKey::open(&eve_keys).expect("eve key");
    let mut wire = connect_outside_door(&ws_addr, &eve_key);
    set_own_face(
        &mut wire,
        &eve_key,
        1,
        "eve-face",
        4,
        invited["output"]["person"].clone(),
    );
    let _ = wire.close();
}

#[test]
fn a_key_for_nobody_reaches_only_its_own_invitations_accept() {
    let (home, ws_addr) = advertised();
    let initial_roster = roster_count(&home);

    let stranger_keys = home.file("stranger");
    let stranger_key = OwnKey::make(&stranger_keys).expect("make unbound key");

    {
        let uri = format!("ws://{ws_addr}/door");
        let stream = connect(&ws_addr);
        assert!(
            ws_client::Wire::open_with_options(stream, &uri, None, &stranger_key, None).is_err(),
            "an unbound key must be refused at upgrade"
        );

        let mut raw = connect(&ws_addr);
        let greeting = read_greeting_line(&mut BufReader::new(&raw));
        let challenge: Value = serde_json::from_slice(&greeting).unwrap();
        let caller = stranger_key.prove(&challenge).unwrap();
        let proof = core_base::hex::encode(&serde_json::to_vec(&caller).unwrap());
        write_upgrade(&mut raw, "127.0.0.1", Some(("X-Oneiron-Proof", &proof)));
        let bytes = read_until_eof_or_close(&mut raw);
        assert!(bytes.starts_with(b"HTTP/1.1 401 "));
        assert!(
            !unauthorized(&bytes)
                .headers()
                .contains_key("X-Oneiron-Refusal")
        );
    }

    let frank = invite_by_link(&home, "Frank", DAY_MS);
    let frank_line = InviteLine::parse(frank["invite_line"].as_str().expect("frank line"))
        .expect("parse frank line");
    let grace = invite_by_link(&home, "Grace", DAY_MS);
    let grace_inv: InvitationId =
        serde_json::from_value(grace["output"]["invitation"].clone()).expect("grace inv id");

    let mut wire = connect_as_invitee(&ws_addr, &stranger_key, &frank_line);

    let withdraw = json!({
        "verb":"people.withdraw_invitation", "args":{"invitation":frank["output"]["invitation"]},
        "call":"stranger-withdraw",
    });
    let read = json!({"verb":"people.read", "args":null, "call":"stranger-read"});
    for (id, request) in [(1, withdraw), (2, read)] {
        let reply = ws_call(&mut wire, &stranger_key, id, &request);
        assert_eq!(word(&reply), "people.key_not_bound");
    }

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

    let status = json!({"method":"status", "params":{}});
    let other = json!({"verb":"people.accept_invite", "step":"prepare", "invitation":grace_inv});
    assert_eq!(
        word(&ws_call(&mut wire, &stranger_key, 3, &status)),
        "people.key_not_bound"
    );
    assert_eq!(
        word(&ws_call(&mut wire, &stranger_key, 4, &other)),
        "people.not_the_invitee"
    );

    let _ = wire.close();
    assert_eq!(roster_count(&home), initial_roster);
}

#[test]
fn no_row_log_or_kept_answer_holds_the_secret_or_the_line() {
    program_is(PROGRAM);
    let mut home = Home::with_env(&[], &[(TURN_TRACE_VAR, "1")]);
    assert_eq!(home.status["rooted"], true);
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

    let clean = |blob: &[u8], source: &str| {
        for needle in [
            secret.as_slice(),
            secret_hex.as_bytes(),
            secret_hex_upper.as_bytes(),
            line.as_bytes(),
        ] {
            assert!(!holds(blob, needle), "{source} held invitation material");
        }
    };
    clean(
        first_reply["result"]["output"].to_string().as_bytes(),
        "first output",
    );
    let repeat = |home: &Home| {
        let again = home.ask("call", invite_params.clone());
        assert_eq!(again["result"]["answer"], "done", "{again}");
        assert_eq!(again["result"]["output"], first_reply["result"]["output"]);
        assert!(again["result"].get("invite_line").is_none());
        clean(again.to_string().as_bytes(), "kept answer");
    };
    let inspect = |home: &mut Home, other: &Path| {
        home.stop();
        clean(&std::fs::read(home.file("host.log")).unwrap(), "host.log");
        assert!(check_files(&home.machine.keys(), &clean) > 0);
        assert!(check_files(other, &clean) > 0);

        let host = home.machine.open();
        let snap = host.gate().store_snapshot();
        let mut tables = std::collections::BTreeSet::new();
        for (key, row) in snap.raw_rows() {
            let table = key.table.as_str();
            tables.insert(table.to_owned());
            clean(&key.key, table);
            clean(&row.body, table);
        }
        for table in ["people.invitation", "gate.call"] {
            assert!(tables.contains(table), "missing {table} rows");
        }
        host.close();
    };
    repeat(&home);
    let data = home.machine.data();
    inspect(&mut home, &data);

    home.open();
    let heidi_keys = home.file("heidi-keys");
    let joined = join_by_invite_line(&line, &heidi_keys, Some(&home.ws_door())).unwrap();
    assert_eq!(
        json!(joined.person),
        first_reply["result"]["output"]["person"]
    );
    repeat(&home);
    inspect(&mut home, &heidi_keys);
}

#[test]
fn with_no_address_known_the_answer_says_so_and_the_join_with_an_address_beside_comes_in() {
    let home = rooted_home();
    assert_eq!(
        home.setting("machine.ws_address"),
        json!(""),
        "machine.ws_address must default to empty"
    );

    let invited = invite_by_link(&home, "Ivan", DAY_MS);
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

    let ivan_keys = home.file("ivan-keys");
    let missing =
        join_by_invite_line(&line, &ivan_keys, None).expect_err("join without address refuses");
    assert_eq!(missing.word(), INVITE_ADDRESS_MISSING);
    assert!(
        !ivan_keys.exists(),
        "missing address must refuse before creating a key"
    );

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
    let joined: Value = serde_json::from_str(&said(out)).unwrap();
    assert_eq!(joined["person"], person);
    assert_eq!(joined["created_key"], json!(true));

    let ivan_key = OwnKey::open(&ivan_keys).expect("ivan key");
    let mut wire = connect_outside_door(&ws_addr, &ivan_key);
    set_own_face(&mut wire, &ivan_key, 1, "ivan-face", 5, person);
    let _ = wire.close();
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

    // Open both extra connections before binding the key, then retry on those same connections.
    let mut wire_late_prepare = connect_as_invitee(ws_addr, &bob_key, &parsed);
    let mut wire_late_land = connect_as_invitee(ws_addr, &bob_key, &parsed);
    let prep_req =
        json!({"verb":"people.accept_invite", "step":"prepare", "invitation":parsed.invitation()});
    let prep_reply = ws_call(&mut wire_late_land, &bob_key, 1, &prep_req);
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

    let joined = join_by_invite_line(line, keys_folder, Some(ws_addr))
        .expect("first join succeeds over outside door");
    assert_eq!(joined.person, expected_person);
    assert_eq!(joined.key, bob_key.public());
    assert!(!joined.created_key);

    let mut standing = connect_outside_door(ws_addr, &bob_key);
    set_own_face(
        &mut standing,
        &bob_key,
        1,
        "bob-own-face-repeat-test",
        3,
        json!(expected_person),
    );
    let _ = standing.close();

    // After a lost reply, the same line and key must report closed, not bad proof.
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

    let late = ws_call(&mut wire_late_prepare, &bob_key, 1, &prep_req);
    assert_eq!(word(&late), "people.invitation_closed");
    let _ = wire_late_prepare.close();

    let land_req = json!({
        "verb":"people.accept_invite", "step":"land", "invitation":parsed.invitation(),
        "signed_act_raw":late_signed_act_raw,
    });
    let late = ws_call(&mut wire_late_land, &bob_key, 2, &land_req);
    assert_eq!(word(&late), "people.invitation_closed");
    let _ = wire_late_land.close();

    // A different secret must still fail authentication.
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
    let mut home = Served::opening_bare(|o| o.start = Start::NoRootYet);
    let call = CallId::of(&[b"unrooted-link-invite", b"Bob"]);
    let (person, line) = invite_unrooted(home.stop(), "Bob", call);
    home.serve();
    let status = home.ask("status", json!({}));
    assert_eq!(status["result"]["rooted"], false);
    assert!(status["result"]["vault"].is_null());
    assert_repeat_after_lost_answer_ends_closed(
        text(&status["result"]["ws_door"]),
        &line,
        &home.file("bob-keys"),
        person,
        false,
    );
    let reply = home.stop().call(CallReq {
        call: CallId::of(&[b"unrooted-roster-read"]),
        verb: people::READ,
        input: ActInput::default().encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place: core_vault::log::log_place(),
    });
    let who: people::WhoIsIn = decode(&done(reply, &people::READ).0);
    assert_eq!(who.people.len(), 2);
    home.close();
}

#[test]
fn a_join_told_again_after_a_lost_answer_in_a_rooted_vault_ends_by_the_closed_word() {
    let (home, ws_addr) = advertised();
    let initial_roster = roster_count(&home);

    let invited = invite_by_link(&home, "Bob", DAY_MS);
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
