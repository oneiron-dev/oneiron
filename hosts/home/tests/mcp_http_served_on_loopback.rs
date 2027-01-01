//! Home serves MCP on loopback. Each request resolves its bearer against the current
//! host-kept books and acts with that seat's live grants.
use crate::mcp_wire::{
    HttpReply, IO_TIMEOUT, connect, current_msg, finish_pages, free_loopback_addr, one_reply, post,
    post_wire, raw_http, read_http_reply, success,
};
use host_mcp::http::books::{BearerDigest, Books};
use host_mcp::http::{DEFAULT_HTTP_IO_TIMEOUT, Limits};
use host_node::door;
use proofs_host::mcp::page;
use proofs_host::program::{Home, Seat, fed, note, said, task, text, with, word, world};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Output;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCOPE_MCP: &str = "mcp";
const ISSUER: &str = "https://issuer.example.test";
const METADATA: &str = "/.well-known/oauth-protected-resource";
const SCOPED: &str = "/.well-known/oauth-protected-resource/mcp";

fn notes_home() -> Home {
    let home = Home::with(&["notes"]);
    home.never_ask();
    home
}

fn reader(home: &Home, name: &str) -> Seat {
    let seat = home.seat(name);
    home.give(seat.holder(), &["memory.read", "notes.list"]);
    seat
}

fn books(home: &Home, args: &[&str]) -> Value {
    let out = home.program().arg("mcp-books").args(args).output().unwrap();
    parsed(out)
}

fn parsed(out: Output) -> Value {
    serde_json::from_str(&said(out)).unwrap()
}

struct Registration<'a> {
    home: &'a Home,
    issuer: &'a str,
    subject: &'a str,
    scope: &'a str,
    folder: &'a Path,
    cwd: Option<&'a Path>,
}

impl<'a> Registration<'a> {
    fn new(home: &'a Home, issuer: &'a str, subject: &'a str, folder: &'a Path) -> Self {
        Self {
            home,
            issuer,
            subject,
            scope: SCOPE_MCP,
            folder,
            cwd: None,
        }
    }

    fn run(&self, bearer: &str, options: &[&str]) -> Output {
        let mut cmd = self.home.program();
        if let Some(dir) = self.cwd {
            cmd.current_dir(dir);
        }
        cmd.args([
            "mcp-books",
            "add",
            "--issuer",
            self.issuer,
            "--subject",
            self.subject,
            "--scope",
            self.scope,
            "--as",
        ])
        .arg(self.folder)
        .arg("--place")
        .arg(self.home.place.to_string())
        .arg("--bearer-stdin")
        .args(options);
        fed(&mut cmd, bearer.as_bytes())
    }

    fn add(&self, bearer: &str) -> Value {
        let added = parsed(self.run(bearer, &[]));
        assert!(
            !added.to_string().contains(bearer),
            "CLI printed the bearer"
        );
        added
    }
}

// The external front owns the association between residents and raw bearers.
// Home receives only the bearer on POST /mcp and must resolve the seat itself.
struct Front {
    issuer: String,
    door: SocketAddr,
    sessions: BTreeMap<String, String>,
}

impl Front {
    fn at(home: &Home, door: SocketAddr) -> Self {
        let issuer = format!("http://{}", free_loopback_addr());
        configure_issuer(home, &issuer, SCOPE_MCP);
        bind_at(home, door);
        Self {
            issuer,
            door,
            sessions: BTreeMap::new(),
        }
    }

    fn issue(&mut self, resident: &str, bearer: &str) {
        self.sessions.insert(resident.to_owned(), bearer.to_owned());
    }

    fn enrol(&mut self, home: &Home, resident: &str, seat: &Seat, bearer: &str) -> Value {
        self.issue(resident, bearer);
        Registration::new(home, &self.issuer, resident, &seat.folder).add(bearer)
    }

    fn post_as(&self, resident: &str, body: &str) -> HttpReply {
        self.post_with_bearer(Some(&self.sessions[resident]), body)
    }

    fn post_with_bearer(&self, bearer: Option<&str>, body: &str) -> HttpReply {
        post(self.door, &self.door.to_string(), bearer, &[], body)
    }

    fn notes_list(&self, resident: &str, id: i64) -> Value {
        let reply = self.post_as(resident, &call_tool_msg(id, "notes_list", json!({})));
        success(reply)
    }
}

fn call_tool_msg(id: i64, tool: &str, args: Value) -> String {
    current_msg(
        id,
        "tools/call",
        json!({"name": tool, "arguments": {"args": args, "view": "whole"}}),
    )
}

fn configure_issuer(home: &Home, issuer: &str, scope: &str) {
    let out = books(home, &["issuer", issuer, "--scope", scope]);
    assert_eq!(out["issuer"], issuer);
    assert_eq!(out["scope"], scope);
}

fn bind_loopback_door(home: &Home) -> SocketAddr {
    let addr = free_loopback_addr();
    bind_at(home, addr);
    addr
}

fn bind_at(home: &Home, addr: SocketAddr) {
    home.set_machine("machine.mcp_http_listen", json!({"Text": addr.to_string()}));
    assert_eq!(
        home.ask("status", json!({}))["result"]["mcp_http_door"],
        addr.to_string()
    );
    assert_eq!(
        door::read_mcp_http_door(&home.machine.keys()).unwrap(),
        addr.to_string()
    );
}

#[track_caller]
fn unbound(home: &Home, addr: SocketAddr) {
    assert_eq!(home.setting("machine.mcp_http_listen"), "");
    assert!(home.ask("status", json!({}))["result"]["mcp_http_door"].is_null());
    assert!(!door::mcp_http_door_in(&home.machine.keys()).exists());
    assert!(
        TcpStream::connect_timeout(&addr, IO_TIMEOUT).is_err(),
        "unexpected listener at {addr}"
    );
}

#[test]
fn with_the_setting_unset_nothing_listens_and_set_the_door_answers_on_that_loopback_address_only() {
    let home = Home::with(&["notes", "talk"]);
    home.never_ask();

    let chosen = free_loopback_addr();
    unbound(&home, chosen);
    let front = Front::at(&home, chosen);
    let meta_json = raw_http(
        chosen,
        "GET",
        METADATA,
        &[("Host", &chosen.to_string())],
        "",
    )
    .unwrap()
    .ok();
    assert_eq!(meta_json["resource"], json!(format!("http://{chosen}/mcp")));
    assert_eq!(meta_json["authorization_servers"], json!([front.issuer]));
    assert_eq!(meta_json["scopes_supported"], json!([SCOPE_MCP]));

    let discover = front.post_with_bearer(None, &current_msg(1, "server/discover", json!({})));
    discover.check(200);
    assert_eq!(discover.json()["result"]["resultType"], json!("complete"));

    // macOS need not route every address in 127/8 to the loopback interface.
    for other in [
        SocketAddr::from((Ipv4Addr::new(127, 0, 0, 2), chosen.port())),
        SocketAddr::from((Ipv6Addr::LOCALHOST, chosen.port())),
        free_loopback_addr(),
    ] {
        assert!(
            TcpStream::connect_timeout(&other, IO_TIMEOUT).is_err(),
            "unexpected listener: {other}"
        );
    }

    home.owner_at(
        &Value::Null,
        "setting.clear",
        json!({"key": "machine.mcp_http_listen", "place": {"Machine": home.status["machine"]}}),
    );
    unbound(&home, chosen);
}

#[test]
fn an_address_that_is_not_loopback_is_refused_and_nothing_binds() {
    let home = Home::with(&[]);
    home.never_ask();
    let machine_place = json!({"Machine": home.status["machine"]});
    let addr = free_loopback_addr();
    let port = addr.port();
    let setting = |bad: &str| {
        json!({
            "key":"machine.mcp_http_listen", "place":machine_place, "value":{"Text":bad}
        })
    };

    for bad in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
        format!("10.0.0.1:{port}"),
        format!("[::ffff:127.0.0.1]:{port}"),
        format!("localhost:{port}"),
        format!("example.com:{port}"),
        "/tmp/oneiron-mcp-http.sock".to_string(),
        format!("http://127.0.0.1:{port}"),
    ] {
        let reply = home.ask("call", json!({"verb":"setting.set","args":setting(&bad)}));
        assert_eq!(
            word(&reply),
            "machine.mcp_http_not_loopback",
            "{bad}: {reply}"
        );
        unbound(&home, addr);
    }

    // Even with Vault-wide `setting.set`, a non-Owner seat cannot change this risky Setting.
    let seat = home.seat("member");
    home.owner(
        "grant.give",
        json!({
            "holder": seat.holder(),
            "role": null,
            "powers": ["setting.set"],
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
    let refused = home.call_as(
        &seat,
        &Value::Null,
        "setting.set",
        setting(&addr.to_string()),
    );
    assert_eq!(word(&refused), "setting.risky_needs_owner", "{refused}");
    unbound(&home, addr);
}

#[test]
fn two_bearers_are_judged_as_their_two_seats_and_a_verb_one_lacks_is_refused_to_it_alone() {
    let home = notes_home();

    let reader = reader(&home, "reader");
    let writer = home.seat("writer");
    home.give(
        writer.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );

    let mut front = Front::at(&home, free_loopback_addr());

    let reader_bearer = "front-bearer-reader-111111";
    let writer_bearer = "front-bearer-writer-222222";
    for (name, seat, token) in [
        ("reader", &reader, reader_bearer),
        ("writer", &writer, writer_bearer),
    ] {
        assert_eq!(front.enrol(&home, name, seat, token)["revoked"], false);
    }
    let listed = books(&home, &["list"]);
    assert_eq!(listed["entries"].as_array().unwrap().len(), 2);
    assert!(!listed.to_string().contains(reader_bearer));
    assert!(!listed.to_string().contains(writer_bearer));
    for name in ["reader", "writer"] {
        front.notes_list(name, 1);
    }

    let create_args = with(
        &note("observation", "Harbour", "Tide rose at dawn", &[]),
        json!({"source": "Observed"}),
    );
    let denied = front
        .post_as(
            "reader",
            &call_tool_msg(2, "notes_create", create_args.clone()),
        )
        .ok();
    assert_eq!(denied["result"]["isError"], true);
    assert!(denied.to_string().contains("grant.missing_power"));
    let elsewhere = current_msg(
        3,
        "tools/call",
        json!({
            "name": "notes_create",
            "arguments": {"args": create_args, "place": world(), "view": "whole"},
        }),
    );
    assert_eq!(front.post_as("writer", &elsewhere).status, 403);

    success(front.post_as("writer", &call_tool_msg(4, "notes_create", create_args)));
    let notes = front.notes_list("reader", 5)["result"]["structuredContent"]["output"].take();
    let notes = notes.as_array().expect("notes array");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0]["writer"], writer.id, "must act as writer seat");
    assert_eq!(notes[0]["title"], json!("Harbour"));
}

#[test]
fn a_revoked_bearer_is_refused_from_its_next_request_and_the_other_still_works() {
    let home = notes_home();

    let mut front = Front::at(&home, free_loopback_addr());
    let tokens = [
        "secret-resident-bearer-alice-91c7e4f2",
        "secret-resident-bearer-bob-38a5d0b6",
    ];
    let digests = tokens.map(|token| BearerDigest::for_bearer(&front.issuer, token).to_hex());
    for ((name, token), digest) in ["alice", "bob"].into_iter().zip(tokens).zip(&digests) {
        let added = front.enrol(&home, name, &reader(&home, name), token);
        assert_eq!(added["digest"], digest.as_str());
        front.notes_list(name, 1);
    }
    let path = door::mcp_books_in(&home.machine.keys());
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let digests_only = |raw: &str| {
        for (token, digest) in tokens.iter().zip(&digests) {
            assert!(!raw.contains(token));
            assert!(!raw.contains(&token[token.len() - 8..]));
            assert!(raw.contains(digest));
        }
    };
    digests_only(&fs::read_to_string(&path).unwrap());
    digests_only(&books(&home, &["list"]).to_string());

    let revoked = books(&home, &["revoke", "--digest", &digests[0]]);
    assert_eq!(revoked["count"], 1);
    assert_eq!(revoked["revoked"], json!([digests[0]]));
    digests_only(&fs::read_to_string(&path).unwrap());
    let after = front.post_as("alice", &call_tool_msg(2, "notes_list", json!({})));
    after.check(401);
    assert!(
        after
            .header("www-authenticate")
            .unwrap()
            .contains("error=\"invalid_token\"")
    );
    front.notes_list("bob", 3);

    let cmd = &mut home.program();
    let revoked = parsed(fed(
        cmd.args(["mcp-books", "revoke", "--bearer-stdin"]),
        tokens[1].as_bytes(),
    ));
    assert_eq!(revoked["count"], 1);
    front
        .post_as("bob", &call_tool_msg(4, "notes_list", json!({})))
        .check(401);
}

#[test]
fn unknown_and_wrongly_scoped_bearers_are_refused_as_the_landed_access_rule_states() {
    let home = notes_home();

    let alice = reader(&home, "alice");
    let narrow = reader(&home, "narrow");
    let mut front = Front::at(&home, free_loopback_addr());
    front.enrol(&home, "alice", &alice, "front-bearer-good-scope-mcp");
    let restricted = "front-bearer-wrong-scope-read";
    front.issue("narrow", restricted);
    let mut registration = Registration::new(&home, &front.issuer, "narrow", &narrow.folder);
    registration.scope = "read-only";
    registration.add(restricted);
    let other = "front-bearer-other-issuer-999";
    Registration::new(
        &home,
        "https://other-issuer.example.test",
        "stranger",
        &narrow.folder,
    )
    .add(other);

    let list = current_msg(1, "tools/list", json!({}));
    let metadata = format!("resource_metadata=\"http://{}{METADATA}\"", front.door);
    for token in [None, Some("totally-unknown-bearer-xyz"), Some(other)] {
        let reply = front.post_with_bearer(token, &list);
        reply.check(401);
        let www = reply.header("www-authenticate").unwrap();
        assert!(www.contains(&metadata), "{www}");
        if token.is_some() {
            assert!(www.contains("error=\"invalid_token\""), "{www}");
        } else {
            assert!(!www.contains("invalid_token"), "{www}");
        }
    }
    let bad = front.post_as("narrow", &list);
    bad.check(403);
    let challenge = bad.header("www-authenticate").unwrap();
    for expected in ["error=\"insufficient_scope\"", "scope=\"mcp\"", &metadata] {
        assert!(challenge.contains(expected), "{challenge}");
    }
    assert!(front.post_as("alice", &list).ok()["result"]["tools"].is_array());
}

#[test]
fn an_outside_resident_reads_its_task_by_name_writes_its_result_and_the_giver_is_woken_once() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();

    let giver = home.seat("giver");
    let resident = home.seat("outside-resident");
    home.member(&giver);
    home.give(giver.holder(), &["talk.wake.read", "talk.wake.take"]);
    home.give(
        resident.holder(),
        &[
            "memory.read",
            "tasks.list",
            "tasks.get",
            "tasks.brief",
            "tasks.take",
            "tasks.finish",
            "talk.read.room",
            "talk.turn.post",
        ],
    );
    let room = home.room(&[&giver, &resident]);

    // Before the resident acts, nothing is due for the giver.
    let wake_args = json!({"room": room, "lead": giver.id});
    let before_wake = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert_eq!(before_wake["line"], json!("nothing due"), "{before_wake}");
    assert_eq!(before_wake["takes"], json!(0));

    // The giver creates a task given to the outside resident by name, with its brief.
    let brief = json!({
        "objective": "Verify the harbour beacon schedule",
        "intent": "Confirm high-water timing before departure",
        "limits": ["Read-only inspection"],
        "read_first": [],
        "done_means": ["Report exact beacon hours"],
        "ask_when": [],
    });
    let create_args = with(
        &task("Check harbour beacons"),
        json!({
            "assignee": resident.id,
            "open_to_take": false,
            "brief": brief,
        }),
    );
    let task_id = home.by(&giver, "tasks.create", create_args)["task"].take();

    let mut front = Front::at(&home, free_loopback_addr());

    front.enrol(
        &home,
        "outside-resident",
        &resident,
        "front-bearer-outside-resident-77",
    );
    let mut next_id = 1;
    let send = |body: &str| front.post_as("outside-resident", body);
    let mut call_as_resident = |tool: &str, args: Value| {
        let body = success(send(&call_tool_msg(next_id, tool, args)));
        next_id += 1;
        let result = &body["result"];
        let payload = result
            .get("structuredContent")
            .cloned()
            .unwrap_or_else(|| finish_pages(page(result), &mut next_id, send));
        payload["output"].clone()
    };

    let listed = call_as_resident(
        "tasks_list",
        json!({
            "asked": resident.id,
            "origin": null,
            "role": null,
            "live_only": true,
            "count": 10,
        }),
    );
    let items = listed["tasks"].as_array().expect("tasks list");
    assert_eq!(items.len(), 1, "{listed}");
    assert_eq!(items[0][1]["task"], task_id);
    assert_eq!(items[0][1]["assignee"], resident.id);
    assert_eq!(items[0][1]["line"], json!("Check harbour beacons"));

    let seen = call_as_resident("tasks_get", json!({"task": task_id}));
    assert_eq!(seen["task"], task_id);
    assert_eq!(seen["assignee"], resident.id);
    assert_eq!(
        seen["brief"]["objective"],
        json!("Verify the harbour beacon schedule")
    );
    let seen_brief = call_as_resident("tasks_brief", json!({"task": task_id, "revision": 0}));
    assert_eq!(
        seen_brief["brief"]["done_means"],
        json!(["Report exact beacon hours"])
    );

    let taken = call_as_resident("tasks_take", json!({"task": task_id}));
    let attempt = taken["attempt"].clone();
    assert!(attempt.is_string(), "{taken}");

    let result_text = "Harbour beacons confirmed: lights at 06:00 and 18:00.";
    let finished = call_as_resident(
        "tasks_finish",
        json!({
            "task": task_id,
            "attempt": attempt,
            "result": result_text,
            "behind": null,
            "judged": null,
        }),
    );
    assert_eq!(finished["state"], json!("Done"), "{finished}");

    let report_post = json!({
        "placing": {
            "room": room,
            "thread": null,
            "head": null,
            "answers": null,
            "addressed": [{"Person": giver.id}],
            "once_for": null,
            "continues": null,
            "regenerates": null,
            "started_session": null,
        },
        "parts": [{"text": format!("Finished task {}: {result_text}", text(&task_id)), "quote": null}],
        "end": "Complete",
    });
    let posted = call_as_resident("talk_turn_post", report_post);
    assert!(posted["turn"].is_string(), "{posted}");

    let after_task = home.by(&giver, "tasks.get", json!({"task": task_id}));
    assert_eq!(after_task["state"], json!("Done"), "{after_task}");
    assert_eq!(after_task["result"]["text"], json!(result_text));
    assert_eq!(after_task["result"]["by"], resident.id);

    let due = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert!(
        text(&due["line"]).starts_with("due now:"),
        "expected giver wake due now: {due}"
    );
    let first_take = home.by(&giver, "talk.wake.take", wake_args.clone());
    assert_eq!(first_take["taken"], json!(true), "{first_take}");
    assert_eq!(first_take["takes"], json!(1), "{first_take}");

    let after_take = home.by(&giver, "talk.wake.read", wake_args.clone());
    assert_eq!(after_take["line"], json!("nothing due"), "{after_take}");
    assert_eq!(after_take["takes"], json!(1), "{after_take}");
    let second_take = home.by(&giver, "talk.wake.take", wake_args);
    assert_eq!(second_take["taken"], json!(false), "{second_take}");
    assert_eq!(second_take["takes"], json!(1), "{second_take}");
}

#[test]
fn a_key_folder_given_by_a_relative_path_serves_from_any_working_directory() {
    let home = notes_home();

    let intended = home.seat("intended");
    home.give(
        intended.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );

    let mut front = Front::at(&home, free_loopback_addr());

    let seat_parent = intended.folder.parent().expect("seat parent dir");
    let seat_name = intended
        .folder
        .file_name()
        .and_then(|n| n.to_str())
        .expect("seat folder name");
    let cli_cwd = seat_parent.join("cli-relative-cwd");
    fs::create_dir_all(&cli_cwd).expect("create CLI cwd");
    let rel_arg = format!("../{seat_name}");

    let bearer = "front-bearer-relative-path-101";
    front.issue("intended", bearer);
    let mut reg = Registration::new(&home, &front.issuer, "intended", Path::new(&rel_arg));
    reg.cwd = Some(&cli_cwd);
    let added = reg.add(bearer);

    let canonical = fs::canonicalize(&intended.folder).expect("canonical seat folder");
    assert_eq!(added["key_folder"], json!(canonical.to_str().unwrap()));

    let books_path = door::mcp_books_in(&home.machine.keys());
    let loaded = Books::load(&books_path).expect("books load");
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].key_folder, canonical);
    assert!(loaded.entries[0].key_folder.is_absolute());

    // The serving process runs in a different working directory than `cli_cwd` and must still
    // open `intended`'s canonical key folder (never 403, never a different seat).
    let create_args = with(
        &note(
            "observation",
            "RelativePath",
            "Served from canonical path",
            &[],
        ),
        json!({"source": "Observed"}),
    );
    let created = front.post_as("intended", &call_tool_msg(1, "notes_create", create_args));
    created.check(200);
    assert_eq!(created.json()["result"]["isError"], json!(false));

    let listed = front.post_as("intended", &call_tool_msg(2, "notes_list", json!({})));
    listed.check(200);
    let notes = listed.json()["result"]["structuredContent"]["output"].take();
    let notes = notes.as_array().expect("notes array");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0]["writer"], intended.id);
    assert_eq!(notes[0]["title"], json!("RelativePath"));

    // A relative path written into the books file before this row must be refused by name at load
    // and never resolved against the serving process's working directory.
    let mut tampered: Value =
        serde_json::from_str(&fs::read_to_string(&books_path).unwrap()).unwrap();
    tampered["entries"][0]["key_folder"] = json!("legacy-relative/seat");
    fs::write(&books_path, serde_json::to_vec_pretty(&tampered).unwrap()).unwrap();

    let load_err = Books::load(&books_path).expect_err("relative key_folder must be refused");
    assert!(
        load_err.to_string().contains("legacy-relative/seat"),
        "load error must name the refused relative path: {load_err}"
    );
    let list_out = home.run(["mcp-books", "list"]);
    assert!(!list_out.status.success());
    assert!(
        String::from_utf8_lossy(&list_out.stderr).contains("legacy-relative/seat"),
        "CLI stderr must name the refused relative path: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let refused = front.post_as("intended", &call_tool_msg(3, "notes_list", json!({})));
    refused.check(500);
}

#[test]
fn two_spellings_of_one_key_folder_are_one_seat() {
    let home = notes_home();

    let alice = reader(&home, "alice");
    let other = reader(&home, "other");
    let mut front = Front::at(&home, free_loopback_addr());

    let seat_parent = alice.folder.parent().expect("alice parent dir");
    let seat_name = alice
        .folder
        .file_name()
        .and_then(|n| n.to_str())
        .expect("alice folder name");
    let rel_spelling = format!("./{seat_name}");
    let link_spelling = home.machine.folder().join("alice-key-symlink");
    symlink(&alice.folder, &link_spelling).expect("create symlink to alice key folder");
    let detour = seat_parent.join("detour");
    fs::create_dir_all(&detour).expect("create detour dir");
    let dotdot_spelling = detour.join("..").join(seat_name);

    let canonical = fs::canonicalize(&alice.folder).unwrap();
    for (name, token, path, cwd) in [
        (
            "alice-1",
            "front-bearer-alice-spelling-1",
            Path::new(&rel_spelling),
            Some(seat_parent),
        ),
        (
            "alice-2",
            "front-bearer-alice-spelling-2",
            &link_spelling,
            None,
        ),
        (
            "alice-3",
            "front-bearer-alice-spelling-3",
            &dotdot_spelling,
            None,
        ),
    ] {
        front.issue(name, token);
        let mut reg = Registration::new(&home, &front.issuer, "alice", path);
        reg.cwd = cwd;
        assert_eq!(reg.add(token)["key_folder"], json!(canonical));
    }
    for who in ["alice-1", "alice-2", "alice-3"] {
        front.notes_list(who, 1);
    }
    let other = Registration::new(&home, &front.issuer, "alice", &other.folder);
    assert!(
        !other
            .run("front-bearer-alice-conflict-4", &[])
            .status
            .success()
    );

    // Even when two distinct absolute spellings already sit in the books file on disk, Books::load
    // and the live door treat them as one seat.
    let books_path = door::mcp_books_in(&home.machine.keys());
    let mut on_disk: Value =
        serde_json::from_str(&fs::read_to_string(&books_path).unwrap()).unwrap();
    on_disk["entries"][1]["key_folder"] = json!(link_spelling.to_str().unwrap());
    fs::write(&books_path, serde_json::to_vec_pretty(&on_disk).unwrap()).unwrap();
    Books::load(&books_path).expect("two absolute spellings of one folder must validate");
    for who in ["alice-1", "alice-2"] {
        front.notes_list(who, 2);
    }
}

// Pause between sending the request line and headers. A seat must be judged after the
// whole request arrives, even if the connection was accepted under an earlier policy.
fn held_post(
    addr: SocketAddr,
    change: impl FnOnce(),
    headers: &[(&str, &str)],
    body: &str,
) -> HttpReply {
    let wire = post_wire(&addr.to_string(), None, headers, body);
    let (request, rest) = wire.split_at(wire.find('\n').unwrap() + 1);
    let mut stream = connect(addr, IO_TIMEOUT).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    // Let the accept loop (5 ms poll) enter its blocking read.
    thread::sleep(Duration::from_millis(80));
    change();
    stream.write_all(rest.as_bytes()).unwrap();
    read_http_reply(stream).unwrap()
}

#[test]
fn a_bearer_that_expires_while_its_request_is_unread_is_refused() {
    let home = notes_home();
    let alice = reader(&home, "alice");
    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let addr = bind_loopback_door(&home);
    let bearer = "bearer-expires-while-unread-303";
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let expiry = now() + 2;
    let reg = Registration::new(&home, ISSUER, "alice", &alice.folder);
    parsed(reg.run(bearer, &["--expires-at", &expiry.to_string()]));
    let wait_for_expiry = || {
        assert!(now() < expiry, "the bearer must be live upon connection");
        while now() < expiry {
            thread::sleep(Duration::from_millis(50));
        }
    };
    let reply = held_post(
        addr,
        wait_for_expiry,
        &[("Authorization", &format!("Bearer {bearer}"))],
        &call_tool_msg(1, "notes_list", json!({})),
    );
    reply.check(401);
    assert!(
        reply
            .header("www-authenticate")
            .unwrap()
            .contains("error=\"invalid_token\"")
    );
}

fn held_read(
    home: &Home,
    bearer: &str,
    extra: &[(&str, &str)],
    change: impl FnOnce(),
) -> HttpReply {
    let alice = reader(home, "alice");
    let addr = bind_loopback_door(home);
    Registration::new(home, ISSUER, "alice", &alice.folder).add(bearer);
    let read = |id| call_tool_msg(id, "notes_list", json!({}));
    post(addr, &addr.to_string(), Some(bearer), extra, &read(1)).check(200);
    let auth = format!("Bearer {bearer}");
    let mut headers = extra.to_vec();
    headers.push(("Authorization", &auth));
    let after = held_post(addr, change, &headers, &read(2));
    after.check(403);
    after
}

#[test]
fn a_scope_narrowed_while_a_request_is_unread_is_judged_by_the_narrower_scope() {
    let home = notes_home();
    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let after = held_read(&home, "bearer-scope-narrowed-404", &[], || {
        configure_issuer(&home, ISSUER, "mcp:strict")
    });
    let www = after.header("www-authenticate").unwrap();
    assert!(www.contains("error=\"insufficient_scope\""), "{www}");
    assert!(www.contains("scope=\"mcp:strict\""), "{www}");
    let books = Books::load(&door::mcp_books_in(&home.machine.keys())).unwrap();
    assert!(
        books
            .resolve_seat_entry(ISSUER, "alice", SCOPE_MCP)
            .is_none()
    );
}

#[test]
fn an_origin_cleared_while_a_request_is_unread_is_refused() {
    let home = notes_home();
    let origin = "https://browser.example.test";
    books(
        &home,
        &["issuer", ISSUER, "--scope", SCOPE_MCP, "--origin", origin],
    );
    let after = held_read(
        &home,
        "bearer-origin-cleared-505",
        &[("Origin", origin)],
        || {
            books(&home, &["issuer", ISSUER, "--clear-origins"]);
        },
    );
    assert_eq!(after.json()["error"], "forbidden_origin");
}

#[test]
fn a_request_not_read_within_its_bound_is_dropped() {
    let home = Home::with(&["notes", "talk"]);
    home.never_ask();
    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let addr = bind_loopback_door(&home);
    let defaults = home.owner("setting.read", json!("talk.lead.defaults"));
    assert_eq!(Limits::from_lead_defaults(&defaults).unwrap().io_ms(), None);

    let stalled = move |partial: &[u8]| {
        let started = Instant::now();
        let mut stream = connect(addr, IO_TIMEOUT).unwrap();
        stream.write_all(partial).unwrap();
        stream.flush().unwrap();
        let reply = one_reply(stream);
        let elapsed = started.elapsed();
        reply.check(408);
        assert_eq!(reply.json()["error"], "request_timeout");
        elapsed
    };
    let idle = thread::spawn(move || stalled(b""));
    let partial = thread::spawn(move || stalled(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1"));
    for handle in [idle, partial] {
        let elapsed = handle.join().unwrap();
        assert!(
            elapsed >= DEFAULT_HTTP_IO_TIMEOUT.saturating_sub(Duration::from_millis(500)),
            "{elapsed:?}"
        );
        assert!(
            elapsed < DEFAULT_HTTP_IO_TIMEOUT + Duration::from_secs(5),
            "{elapsed:?}"
        );
    }

    let mut overridden = defaults["value"].clone();
    overridden["Map"]["mcp"]["Map"]["http_io_ms"] = json!({"Int":200});
    home.set("talk.lead.defaults", overridden);
    assert!(stalled(b"POST /mcp HTTP/1.1\r\n") < Duration::from_secs(2));
}

#[test]
fn two_requests_of_one_seat_at_once_keep_both_cursors() {
    let home = notes_home();

    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.brief.view"]);

    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let door_addr = bind_loopback_door(&home);
    let bearer = "bearer-concurrent-paging-707";
    Registration::new(&home, ISSUER, "alice", &alice.folder).add(bearer);

    const COUNT: usize = 4;
    let host = door_addr.to_string();
    let requests = std::array::from_fn::<_, COUNT, _>(|i| {
        let body = format!("HEAD-{i}-{}-TAIL-{i}", "p".repeat(11_500));
        let note = home.note("observation", &format!("Paged-{i}"), &body, &[]);
        let read = call_tool_msg(
            i as i64 + 1,
            "notes_brief_view",
            json!({"note":note["note"]}),
        );
        post_wire(&host, Some(bearer), &[], &read)
    });
    let pending = requests.map(|request| (connect(door_addr, IO_TIMEOUT).unwrap(), request));
    let barrier = Barrier::new(COUNT);
    let first_pages = thread::scope(|s| {
        let workers = pending.map(|(mut stream, wire)| {
            let ready = &barrier;
            s.spawn(move || {
                ready.wait();
                stream.write_all(wire.as_bytes()).unwrap();
                let body = success(read_http_reply(stream).unwrap());
                let (cursor, first) = page(&body["result"]);
                (cursor.expect("large note must paginate"), first)
            })
        });
        workers.map(|worker| worker.join().unwrap())
    });
    let unique_cursors: BTreeSet<&str> = first_pages.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(
        unique_cursors.len(),
        COUNT,
        "every overlapping request must get its own distinct cursor: {first_pages:?}"
    );

    // Every cursor saved by the overlapping requests must remain readable via `reply_more` after
    // all initial requests have finished.
    let mut next_id = 100i64;
    for (i, (first_cursor, joined)) in first_pages.into_iter().enumerate() {
        let decoded = finish_pages((Some(first_cursor), joined), &mut next_id, |body| {
            post(door_addr, &door_addr.to_string(), Some(bearer), &[], body)
        });
        assert_eq!(
            decoded["output"]["note"]["title"],
            json!(format!("Paged-{i}"))
        );
        let note_text = text(&decoded["output"]["text"]);
        assert!(note_text.contains(&format!("HEAD-{i}-")));
        assert!(note_text.contains(&format!("-TAIL-{i}")));
    }
}

#[test]
fn public_endpoint_config_and_path_scoped_prm_and_host_pinning() {
    let home = notes_home();
    let path = door::mcp_books_in(&home.machine.keys());
    let public_url = "https://mcp.example.test/mcp";
    let public_host = "mcp.example.test";
    let set = |url: &str| home.run(["mcp-books", "public-endpoint", url]);
    let list = || books(&home, &["list"]);
    let before = list();
    assert_eq!(before["issuer"], Value::Null);
    assert_eq!(before["entries"], json!([]));
    assert!(!set(public_url).status.success());
    assert!(!path.exists());

    let alice = reader(&home, "alice");
    home.note(
        "observation",
        "PublicDoorNote",
        "served through explicit public https endpoint",
        &[],
    );
    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let bearer = "bearer-public-endpoint-808";
    Registration::new(&home, ISSUER, "alice", &alice.folder).add(bearer);
    let addr = bind_loopback_door(&home);
    let local = addr.to_string();

    assert_eq!(parsed(set(public_url))["public_endpoint"], public_url);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(list()["public_endpoint"], public_url);
    let get = |target: &str, headers: &[(&str, &str)]| {
        raw_http(addr, "GET", target, headers, "").unwrap()
    };
    let metadata = |headers: &[(&str, &str)]| {
        let root = get(METADATA, headers).ok();
        assert_eq!(get(SCOPED, headers).ok(), root);
        root
    };
    let meta = metadata(&[("Host", public_host), ("Accept", "application/json")]);
    assert_eq!(meta["resource"], public_url);
    assert_eq!(meta["authorization_servers"], json!([ISSUER]));
    assert_eq!(meta["bearer_methods_supported"], json!(["header"]));
    assert_eq!(meta["scopes_supported"], json!([SCOPE_MCP]));
    let wrong_method = raw_http(
        addr,
        "POST",
        SCOPED,
        &[("Host", public_host), ("Content-Length", "0")],
        "",
    )
    .unwrap();
    wrong_method.check(405);
    assert_eq!(wrong_method.header("Allow"), Some("GET"));
    get(&format!("{SCOPED}?x=1"), &[("Host", public_host)]).check(404);

    let forwarded = [
        ("Host", local.as_str()),
        ("X-Forwarded-Host", public_host),
        ("X-Forwarded-Proto", "https"),
    ];
    let explicit_port = [("Host", "mcp.example.test:443")];
    for path in [METADATA, SCOPED] {
        get(path, &forwarded).check(400);
        get(path, &explicit_port).check(400);
    }
    get(
        METADATA,
        &[("Host", "evil.test"), ("X-Forwarded-Host", public_host)],
    )
    .check(400);

    let challenge = |host: &str, url: &str| {
        let body = current_msg(1, "tools/list", json!({}));
        let reply = post(addr, host, None, &[], &body);
        reply.check(401);
        let expected = format!(r#"Bearer resource_metadata="{url}", scope="{SCOPE_MCP}""#);
        assert_eq!(reply.header("WWW-Authenticate"), Some(expected.as_str()));
    };
    let read = |host: &str, id| {
        let reply = post(
            addr,
            host,
            Some(bearer),
            &[],
            &call_tool_msg(id, "notes_list", json!({})),
        );
        assert!(reply.body.contains("PublicDoorNote"));
        success(reply);
    };
    challenge(public_host, &format!("https://{public_host}{SCOPED}"));
    read(public_host, 2);
    let loaded = Books::load(&path).unwrap();
    let audience = loaded.endpoint_for(addr);
    assert_eq!(audience, public_url);
    assert_eq!(
        loaded
            .lookup_token(ISSUER, bearer, &audience)
            .unwrap()
            .audience,
        public_url
    );

    let mut proxy = forwarded.to_vec();
    proxy.push(("Forwarded", "host=mcp.example.test;proto=https"));
    let auth = format!("Bearer {bearer}");
    for mut headers in [explicit_port.to_vec(), proxy] {
        headers.extend([
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", auth.as_str()),
        ]);
        let body = call_tool_msg(2, "notes_list", json!({}));
        raw_http(addr, "POST", "/mcp", &headers, &body)
            .unwrap()
            .check(400);
    }

    let snapshot = fs::read(&path).unwrap();
    for invalid in [
        "http://mcp.example.test/mcp",
        "https://mcp.example.test/mcp?x=1",
        "https://mcp.example.test/.well-known/x",
        "https://user@mcp.example.test/mcp",
        "https://mcp.example.test/../mcp",
    ] {
        assert!(!set(invalid).status.success(), "{invalid}");
        let mut candidate = loaded.clone();
        candidate.public_endpoint = Some(invalid.to_owned());
        assert!(candidate.validate().is_err(), "{invalid}");
        assert_eq!(fs::read(&path).unwrap(), snapshot);
    }

    assert_eq!(parsed(set("--clear"))["public_endpoint"], Value::Null);
    assert!(list().get("public_endpoint").is_none());
    get(METADATA, &[("Host", public_host)]).check(400);
    let reverted = metadata(&[("Host", &local)]);
    assert_eq!(reverted["resource"], format!("http://{addr}/mcp"));
    challenge(&local, &format!("http://{addr}{METADATA}"));
    read(&local, 3);
}

#[test]
fn seat_projection_tools_budget_and_live_refresh() {
    let home = Home::with(&["notes", "artifacts"]);
    home.never_ask();
    let path = door::mcp_books_in(&home.machine.keys());
    let bearer = "bearer-seat-projection-909";
    let alice = home.seat("alice");
    home.give(
        alice.holder(),
        &["memory.read", "notes.list", "notes.create"],
    );
    configure_issuer(&home, ISSUER, SCOPE_MCP);
    let reg = Registration::new(&home, ISSUER, "alice", &alice.folder);
    let added = parsed(reg.run(
        bearer,
        &[
            "--tools",
            "notes.list,notes.create,artifacts.publish",
            "--reply-budget",
            "16000",
            "--reply-view",
            "whole",
        ],
    ));
    let listed = books(&home, &["list"]);
    assert!(!added.to_string().contains(bearer));
    assert!(!listed.to_string().contains(bearer));
    assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
    for entry in [&added, &listed["entries"][0]] {
        assert_eq!(
            entry["tools"],
            json!(["notes.list", "notes.create", "artifacts.publish"])
        );
        assert_eq!(entry["reply_budget"], 16_000);
        assert_eq!(entry["reply_view"], "whole");
    }
    let before = fs::read(&path).unwrap();
    let invalid = Registration::new(&home, ISSUER, "alice-bad", &alice.folder);
    for extra in [
        ["--tools", "--full"],
        ["--tools", ""],
        ["--tools", "notes.list,"],
        ["--tools", "notes.list,notes.list"],
        ["--reply-budget", "0"],
        ["--reply-budget", "1048577"],
        ["--reply-view", "bogus"],
    ] {
        let out = invalid.run("bearer-unused-invalid-1", &extra);
        assert_eq!(out.status.code(), Some(2), "{extra:?}: {out:?}");
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    let addr = bind_loopback_door(&home);
    let send = |id, method: &str, params| {
        post(
            addr,
            &addr.to_string(),
            Some(bearer),
            &[],
            &current_msg(id, method, params),
        )
    };
    let projection = |id, expected: &[&str], budget: &str| {
        let list = send(id, "tools/list", json!({})).ok();
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: BTreeSet<_> = tools.iter().map(|t| text(&t["name"])).collect();
        assert_eq!(names, expected.iter().copied().collect());
        let more = tools.iter().find(|t| t["name"] == "reply_more").unwrap();
        assert!(text(&more["description"]).contains(budget));
    };
    projection(
        1,
        &["notes_create", "notes_list", "reply_more"],
        "16000 bytes",
    );

    let create_args = with(
        &note(
            "observation",
            "ProjectedNote",
            "Created over scoped HTTP",
            &[],
        ),
        json!({"source":"Observed"}),
    );
    let call = |id, name: &str, args: Value| {
        send(
            id,
            "tools/call",
            json!({"name":name,"arguments":{"args":args}}),
        )
    };
    success(call(2, "notes_create", create_args));
    let list = call(3, "notes_list", json!({}));
    assert!(list.body.contains("ProjectedNote"));
    success(list);

    let publish = json!({
        "artifact":{"table":"artifacts.file","key":[1,2,3,4]},
        "version":1,"pointer":"Published","tier":"PlaceMembers",
    });
    let denied = call(4, "artifacts_publish", publish).ok();
    assert_eq!(denied["result"]["isError"], true);
    assert!(denied.to_string().contains("grant.missing_power"));
    send(5, "tools/call", json!({"name":"start_map","arguments":{}})).check(403);

    let mut books = Books::load(&path).unwrap();
    books.entries[0].tools = Some(vec!["notes.list".into()]);
    books.entries[0].reply_budget = Some(10_000);
    books.save_atomic(&path).unwrap();
    projection(6, &["notes_list", "reply_more"], "10000 bytes");
}
