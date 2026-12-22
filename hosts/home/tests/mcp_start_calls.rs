//! Fresh-vault end-to-end tests for MCP bare verb-input arguments (`tools/call`)
//! matching the exact call lines printed by `hook start` and `start_map`.

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::{Declaration, FormWalker, WorkTry};
use host_home as _;
use host_mcp::{Replies, Server};
use host_node::door::{self, OwnKey};
use host_node::forms::{Forms, WalkForms};
use host_node::hook;
use pack_model_wire::Wire;
use pack_tasks::forms::CreateArgs as TaskCreateArgs;
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SURFACE_KEYS: [&str; 3] = ["args", "place", "call"];

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

struct Seat {
    machine: Machine,
    place: Place,
    table_place: Option<Place>,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
    person: Id,
}

impl Seat {
    fn owner_at(&self, place: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        self.owner_at(self.place, verb, args)
    }

    fn call_at(&self, place: Place, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb": verb, "args": args, "place": place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        self.call_at(self.place, verb, args)
    }

    fn create_note(&self, args: Value) -> String {
        self.machine.later(1);
        self.call("notes.create", args)["note"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn set_int(&self, key: &str, n: u64) {
        self.owner(
            "setting.set",
            json!({"key": key, "place": "Vault", "value": {"Int": n}}),
        );
    }

    fn program(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        cmd.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.folder)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::SESSION_VAR);
        match self.table_place {
            Some(table) => {
                cmd.env(hook::TABLE_VAR, json!(table).to_string());
            }
            None => {
                cmd.env_remove(hook::TABLE_VAR);
            }
        }
        cmd
    }

    fn hook(&self, args: &[&str], input: Value) -> String {
        let mut child = self
            .program()
            .arg("hook")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_null() {
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }

    fn mcp_server(&self, walks: &[WalkForms]) -> Server {
        Server {
            door: self.socket.clone(),
            key: Some(OwnKey::open(&self.folder).unwrap()),
            folder: Some(self.folder.clone()),
            place: Some(json!(self.place).to_string()),
            forms: Forms::walked(walks),
        }
    }

    fn owner_mcp_server(&self, walks: &[WalkForms]) -> Server {
        Server {
            door: self.socket.clone(),
            key: None,
            folder: None,
            place: Some(json!(self.place).to_string()),
            forms: Forms::walked(walks),
        }
    }
}

fn note_args(kind: &str, title: &str, text: &str, tags: &[&str]) -> Value {
    json!({
        "kind": kind,
        "title": title,
        "text": text,
        "tags": tags,
        "about": [],
        "source": "UserStated",
        "written_from": [],
        "origin": null,
        "overrides": {
            "extraction": null,
            "level": null,
            "retention": null,
            "archive_after_days": null
        }
    })
}

fn with_fresh_vault(with_board: bool, with_table: bool, test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("mcp.start.calls"), &[b"harbor"]));
    let table_place = with_table
        .then(|| Place::whole_world(Id::of(Purpose::new("mcp.start.calls"), &[b"table"])));

    let make_build = || {
        let mut b = Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        if with_board {
            b = b.with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            );
        }
        b
    };

    let mut v = Vault::open(make_build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    v.install(&pack_tasks::declaration());
    if with_board {
        v.install(&pack_context_board::declaration());
    }
    v.never_ask_for_reversible_work();

    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Writer".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    if let Some(table) = table_place {
        v.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &[],
            Reach::At(table),
        );
    }

    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let enrol = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &enrol, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    v.close();

    let socket = v.machine.folder().join("door");
    let mut seat = Seat {
        machine: v.machine,
        place,
        table_place,
        folder,
        socket,
        room: Value::Null,
        person: person.into(),
    };

    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = seat.machine.opening();
            let b = make_build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = if with_board {
                vec![
                    pack_notes::forms,
                    pack_talk::forms,
                    pack_tasks::forms,
                    pack_context_board::forms,
                ]
            } else {
                vec![pack_notes::forms, pack_talk::forms, pack_tasks::forms]
            };
            proofs_host::open(opening).serve(&seat.socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&seat.socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&seat.socket);

        for (kind, name, level) in [
            ("plan", "Plan", "vault"),
            ("memory", "Memory", "writer_only"),
        ] {
            seat.owner(
                "notes.kind.register",
                json!({
                    "kind": kind,
                    "name": name,
                    "level": level,
                    "extraction": "allowed",
                    "retention": "durable",
                    "archive_after_days": null
                }),
            );
        }
        seat.room = seat.owner("scope.make_room", Value::Null);
        seat.owner(
            "scope.add_to_room",
            json!({"room": seat.room, "who": person, "history": "Full", "role": null}),
        );
        test(&seat);
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PrintedCall {
    verb: String,
    place: Option<Value>,
    args: Value,
    raw: String,
}

fn is_verb_token(tok: &str) -> bool {
    if tok == hook::MAP_TOOL {
        return true;
    }
    tok.contains('.')
        && tok.split('.').all(|seg| {
            !seg.is_empty()
                && seg.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

fn parse_leading_json_object(input: &str) -> Option<(Value, usize)> {
    if !input.starts_with('{') {
        return None;
    }
    let mut stream = serde_json::Deserializer::from_str(input).into_iter::<Value>();
    let value = stream.next()?.ok()?;
    if !value.is_object() {
        return None;
    }
    Some((value, stream.byte_offset()))
}

/// Extract every printed call `<verb> <json-object>` and `<verb> --place <place-json> <json-object>`
/// from `hook start` stdout or `start_map` text.
fn extract_printed_calls(text: &str) -> Vec<PrintedCall> {
    let mut calls = Vec::new();
    for line in text.lines() {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let at_boundary = i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b';' | b':' | b'(');
            if !at_boundary || !bytes[i].is_ascii_lowercase() {
                i += 1;
                continue;
            }
            let start = i;
            let mut end = i;
            while end < bytes.len()
                && (bytes[end].is_ascii_lowercase()
                    || bytes[end].is_ascii_digit()
                    || matches!(bytes[end], b'_' | b'.'))
            {
                end += 1;
            }
            let tok = &line[start..end];
            if is_verb_token(tok)
                && let Some(after_tok) = line[end..].strip_prefix(' ')
            {
                if let Some(after_flag) = after_tok.strip_prefix("--place ")
                    && let Some((place, place_end)) = parse_leading_json_object(after_flag)
                    && let Some(after_place) = after_flag[place_end..].strip_prefix(' ')
                    && let Some((args, args_end)) = parse_leading_json_object(after_place)
                {
                    let total_end = end + 1 + "--place ".len() + place_end + 1 + args_end;
                    calls.push(PrintedCall {
                        verb: tok.to_owned(),
                        place: Some(place),
                        args,
                        raw: line[start..total_end].to_owned(),
                    });
                    i = total_end;
                    continue;
                }
                if let Some((args, args_end)) = parse_leading_json_object(after_tok) {
                    let total_end = end + 1 + args_end;
                    calls.push(PrintedCall {
                        verb: tok.to_owned(),
                        place: None,
                        args,
                        raw: line[start..total_end].to_owned(),
                    });
                    i = total_end;
                    continue;
                }
            }
            i = end.max(i + 1);
        }
    }
    calls
}

fn mcp_call(
    server: &Server,
    replies: &Replies,
    id: u64,
    name: &str,
    arguments: Value,
) -> (String, Value) {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments,
        }
    })
    .to_string();
    let raw = server
        .answer_within(replies, &req)
        .expect("tools/call must return a JSON-RPC response");
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    (raw, parsed)
}

fn call_as_printed(
    server: &Server,
    replies: &Replies,
    id: u64,
    printed: &PrintedCall,
) -> (String, Value) {
    let arguments = match &printed.place {
        Some(place) => json!({"args": printed.args, "place": place}),
        None => printed.args.clone(),
    };
    let (raw, parsed) = mcp_call(server, replies, id, &printed.verb, arguments);
    assert!(
        parsed.get("error").is_none(),
        "printed call `{}` returned JSON-RPC error: {raw}",
        printed.raw
    );
    assert_eq!(
        parsed["result"]["isError"], false,
        "printed call `{}` was refused: {raw}",
        printed.raw
    );
    if printed.verb != hook::MAP_TOOL {
        assert_eq!(
            parsed["result"]["structuredContent"]["answer"], "done",
            "printed call `{}` did not answer done: {raw}",
            printed.raw
        );
    }
    (raw, parsed)
}

#[test]
fn hook_start_and_start_map_calls_succeed_as_printed_and_keep_wrapped_and_collision_laws() {
    with_fresh_vault(false, true, |seat| {
        let walks: &[WalkForms] = &[pack_notes::forms, pack_talk::forms, pack_tasks::forms];

        // 1. Build vault contents through the Gate:
        //    - long plan + project plans so `hook start` exceeds START_WHOLE and produces a start_map
        //    - carried memory note (prints `notes.brief.view {"note": ...}` + `notes.list`)
        //    - kept turn from a completed prior session (prints `talk.read.room`)
        //    - assigned task at a separate table place (prints `tasks.list --place ...`)
        for i in 0..10 {
            seat.create_note(note_args(
                "plan",
                &format!("Dock Survey {i}"),
                "Measure tide marks along the granite wall.",
                &["project", &format!("dock{i}")],
            ));
        }
        let charter_body = format!(
            "Standing rules for the breakwater station.\n{}",
            "Keep the lantern dry and log every tide mark.\n".repeat(260)
        );
        seat.create_note(note_args(
            "plan",
            "Harbor Charter",
            &charter_body,
            &["charter"],
        ));
        let long_plan_body = format!(
            "Survey the outer breakwater before dawn.\n{}",
            "Keep the lantern dry and check the brass hinges.\n".repeat(40)
        );
        let plan_id = seat.create_note(note_args("plan", "Harbor Plan", &long_plan_body, &[]));
        let memory_id = seat.create_note(note_args(
            "memory",
            "carried lantern oil",
            "Spare oil canisters stand behind the north boathouse door.",
            &[],
        ));

        let table_place = seat.table_place.unwrap();
        let mut task_args = TaskCreateArgs::line("Inspect the east quay bollards");
        task_args.assignee = Some(seat.person);
        task_args.open_to_take = Some(false);
        seat.owner_at(table_place, "tasks.create", json!(task_args));

        // Create a kept turn from a completed prior session.
        seat.machine.later(1);
        let _prior_start = seat.hook(
            &["start"],
            json!({"session_id": "prior", "prompt": "check lantern"}),
        );
        let prior_end = seat.hook(
            &["end"],
            json!({
                "session_id": "prior",
                "asked": "check lantern",
                "said": "checked the lantern hinges and stored spare oil"
            }),
        );
        assert!(prior_end.starts_with("kept turn "), "{prior_end}");

        // Run the main session's first `hook start` producing a shortened head and `start-map`.
        seat.machine.later(1);
        let start_out = seat.hook(&["start"], json!({"session_id": "main", "prompt": ""}));
        assert!(
            start_out.contains(hook::START_HEAD),
            "expected long start head: {start_out}"
        );
        assert!(
            seat.folder.join(hook::START_MAP).is_file(),
            "long start must leave a start-map file in the key folder"
        );

        let server = seat.mcp_server(walks);
        let replies = Replies::new(0);

        // Call `start_map {}` over MCP and read the map text it prints.
        let (_, map_resp) = mcp_call(&server, &replies, 1, hook::MAP_TOOL, json!({}));
        assert_eq!(map_resp["result"]["isError"], false, "{map_resp}");
        let map_text = map_resp["result"]["content"][0]["text"]
            .as_str()
            .expect("start_map returns text");
        assert!(
            map_text.contains(hook::READ_AGAIN),
            "start_map must contain read-it-again calls: {map_text}"
        );

        // (b) Extract EVERY printed call from both `hook start` and `start_map` and run each
        //     one against `host_mcp::Server` exactly as printed.
        let mut printed_calls = extract_printed_calls(&start_out);
        printed_calls.extend(extract_printed_calls(map_text));
        assert!(
            !printed_calls.is_empty(),
            "expected printed calls in hook start / start_map"
        );

        let seen_verbs: BTreeSet<&str> = printed_calls.iter().map(|c| c.verb.as_str()).collect();
        for required in [
            "notes.brief.view",
            "memory.read_document_at",
            "notes.list",
            "talk.read.room",
            "tasks.list",
        ] {
            assert!(
                seen_verbs.contains(required),
                "expected `{required}` among printed calls {seen_verbs:?}\nstart:\n{start_out}\nmap:\n{map_text}"
            );
        }
        assert!(
            printed_calls
                .iter()
                .any(|c| c.verb == "tasks.list" && c.place.is_some()),
            "expected a `--place` printed call for tasks.list in {printed_calls:?}"
        );

        let mut next_id = 10_u64;
        for printed in &printed_calls {
            let (_, bare_resp) = call_as_printed(&server, &replies, next_id, printed);
            next_id += 1;

            // (c) Verify wrapped form returns identical output for every printed vault verb.
            if printed.verb != hook::MAP_TOOL {
                let wrapped_args = match &printed.place {
                    Some(place) => json!({"args": printed.args, "place": place}),
                    None => json!({"args": printed.args}),
                };
                let (_, wrapped_resp) =
                    mcp_call(&server, &replies, next_id, &printed.verb, wrapped_args);
                next_id += 1;
                assert_eq!(wrapped_resp["result"]["isError"], false, "{wrapped_resp}");
                assert_eq!(
                    wrapped_resp["result"]["structuredContent"]["answer"],
                    "done"
                );
                assert_eq!(
                    wrapped_resp["result"]["structuredContent"]["output"],
                    bare_resp["result"]["structuredContent"]["output"],
                    "wrapped vs bare output must match for {}",
                    printed.raw
                );
            }
        }

        // (a) Bare calls with dotted and underscore names, bare empty `{}`, and untrusted `as`.
        let (_, bare_view) = mcp_call(
            &server,
            &replies,
            next_id,
            "notes_brief_view",
            json!({"note": memory_id}),
        );
        next_id += 1;
        assert_eq!(bare_view["result"]["isError"], false, "{bare_view}");
        assert_eq!(
            bare_view["result"]["structuredContent"]["answer"], "done",
            "{bare_view}"
        );
        assert_eq!(
            bare_view["result"]["structuredContent"]["output"]["note"]["title"],
            "carried lantern oil"
        );

        // Bare `{}` on a verb with all-optional fields (`notes.list`) and a `takes_nothing` verb (`pack.list_verbs`).
        for verb in ["notes.list", "pack.list_verbs"] {
            let (_, resp) = mcp_call(&server, &replies, next_id, verb, json!({}));
            next_id += 1;
            assert_eq!(resp["result"]["isError"], false, "{verb}: {resp}");
            assert_eq!(
                resp["result"]["structuredContent"]["answer"], "done",
                "{verb}: {resp}"
            );
        }

        // Bare call carrying an untrusted top-level `as` strips `as` and executes as the seat's key.
        let (_, safe_resp) = mcp_call(
            &server,
            &replies,
            next_id,
            "notes.brief.view",
            json!({"note": plan_id, "as": {"key": "00".repeat(32)}}),
        );
        next_id += 1;
        assert_eq!(safe_resp["result"]["isError"], false, "{safe_resp}");
        assert_eq!(
            safe_resp["result"]["structuredContent"]["answer"], "done",
            "{safe_resp}"
        );
        assert_eq!(
            safe_resp["result"]["structuredContent"]["receipt"]["actor"]["id"],
            json!(seat.person)
        );

        // (c) Wrapped form with idempotency key `call` and explicit `place` is byte-for-byte identical on replay.
        let wrapped_with_call = json!({
            "args": note_args(
                "memory",
                "carried compass",
                "Brass compass verified against the north marker.",
                &[],
            ),
            "place": seat.place,
            "call": "wrapped-byte-for-byte-pin"
        });
        let (first_bytes, first_val) = mcp_call(
            &server,
            &replies,
            999,
            "notes.create",
            wrapped_with_call.clone(),
        );
        let (second_bytes, _) = mcp_call(&server, &replies, 999, "notes.create", wrapped_with_call);
        assert_eq!(first_val["result"]["isError"], false, "{first_bytes}");
        assert_eq!(first_val["result"]["structuredContent"]["answer"], "done");
        assert_eq!(
            first_bytes, second_bytes,
            "wrapped call with args/place/call must answer byte for byte identically on replay"
        );

        // (d) Surface-key collisions stay parsed as surface keys, never as bare verb args.
        // `setting.set` has top-level input field `place`.
        let owner_server = seat.owner_mcp_server(walks);
        let setting_input = json!({
            "key": "tasks.open_to_take",
            "place": "Vault",
            "value": {"Bool": true}
        });
        let (_, bare_collision) = mcp_call(
            &owner_server,
            &replies,
            next_id,
            "setting.set",
            setting_input.clone(),
        );
        next_id += 1;
        assert_eq!(
            bare_collision["result"]["isError"], true,
            "bare object containing surface key `place` must not be treated as bare verb args: {bare_collision}"
        );
        let (_, wrapped_collision) = mcp_call(
            &owner_server,
            &replies,
            next_id,
            "setting.set",
            json!({"args": setting_input}),
        );
        next_id += 1;
        assert_eq!(
            wrapped_collision["result"]["isError"], false,
            "{wrapped_collision}"
        );
        assert_eq!(
            wrapped_collision["result"]["structuredContent"]["answer"], "done",
            "{wrapped_collision}"
        );

        // Top-level `call` triggers surface-key parsing (drops sibling `note`); wrapped succeeds.
        let (_, call_collision) = mcp_call(
            &server,
            &replies,
            next_id,
            "notes.brief.view",
            json!({"call": "surface-call-collision", "note": memory_id}),
        );
        next_id += 1;
        assert_eq!(
            call_collision["result"]["isError"], true,
            "bare object containing surface key `call` must stay wrapped: {call_collision}"
        );
        let (_, call_wrapped) = mcp_call(
            &server,
            &replies,
            next_id,
            "notes.brief.view",
            json!({"args": {"note": memory_id}, "call": "surface-call-collision"}),
        );
        next_id += 1;
        assert_eq!(call_wrapped["result"]["isError"], false, "{call_wrapped}");
        assert_eq!(
            call_wrapped["result"]["structuredContent"]["answer"],
            "done"
        );

        // Top-level `args` triggers surface-key parsing (drops sibling `note`).
        let (_, args_collision) = mcp_call(
            &server,
            &replies,
            next_id,
            "notes.brief.view",
            json!({"args": null, "note": memory_id}),
        );
        assert_eq!(
            args_collision["result"]["isError"], true,
            "object containing surface key `args` must parse as CallArguments: {args_collision}"
        );
    });
}

#[test]
fn board_start_and_start_map_printed_calls_succeed_as_printed_over_mcp() {
    with_fresh_vault(true, false, |seat| {
        let walks: &[WalkForms] = &[
            pack_notes::forms,
            pack_talk::forms,
            pack_tasks::forms,
            pack_context_board::forms,
        ];
        seat.set_int("board.start.bytes", 327_680);

        let charter_text = format!(
            "Keep the breakwater lantern lit through every gale.\n{}",
            "木".repeat(12_000)
        );
        seat.create_note(note_args(
            "plan",
            "Harbor Charter",
            &charter_text,
            &["charter"],
        ));
        seat.create_note(note_args(
            "plan",
            "Breakwater Plan",
            "Check the lantern shutter and brass hinges.",
            &[],
        ));
        seat.create_note(note_args(
            "memory",
            "Lantern Keeper Note",
            "The spare lantern wicks sit in the dry locker.",
            &[],
        ));

        // Create a kept turn matching the query so board start emits `talk.read.turn`.
        seat.machine.later(1);
        let _s1 = seat.hook(
            &["start"],
            json!({"session_id": "board-prior", "prompt": "lantern"}),
        );
        let end = seat.hook(
            &["end"],
            json!({
                "session_id": "board-prior",
                "asked": "lantern",
                "said": "trimmed the lantern wick and logged the dry locker count"
            }),
        );
        assert!(end.starts_with("kept turn "), "{end}");

        seat.machine.later(1);
        let start_out = seat.hook(
            &["start"],
            json!({"session_id": "board-main", "prompt": "lantern"}),
        );
        assert!(
            start_out.contains(hook::START_HEAD) && start_out.contains("start_map {}"),
            "expected board start head naming `start_map {{}}`: {start_out}"
        );
        assert!(seat.folder.join(hook::START_MAP).is_file());

        let server = seat.mcp_server(walks);
        let replies = Replies::new(0);

        let (_, map_resp) = mcp_call(&server, &replies, 1, hook::MAP_TOOL, json!({}));
        assert_eq!(map_resp["result"]["isError"], false, "{map_resp}");
        let map_text = map_resp["result"]["content"][0]["text"].as_str().unwrap();

        let mut printed_calls = extract_printed_calls(&start_out);
        printed_calls.extend(extract_printed_calls(map_text));
        let seen_verbs: BTreeSet<&str> = printed_calls.iter().map(|c| c.verb.as_str()).collect();
        for required in ["start_map", "memory.read_document_at", "talk.read.turn"] {
            assert!(
                seen_verbs.contains(required),
                "expected `{required}` among board printed calls {seen_verbs:?}\nstart:\n{start_out}\nmap:\n{map_text}"
            );
        }

        for (idx, printed) in printed_calls.iter().enumerate() {
            call_as_printed(&server, &replies, 100 + idx as u64, printed);
        }
    });
}

fn budget_tell_forms(forms: &mut Forms) {
    pack_budget_presets::forms(forms);
    forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
}

#[test]
fn catalog_verbs_with_surface_key_input_fields() {
    let all_walks: Vec<WalkForms> = vec![
        pack_talk::forms,
        pack_notes::forms,
        pack_recall_ranking::forms,
        pack_memory_consolidation::forms,
        pack_dreamer::forms,
        pack_model_routing::forms,
        pack_model_wire::forms,
        pack_claim_extraction::forms,
        pack_agent_definitions::forms,
        pack_agent_loop::forms,
        pack_tasks::forms,
        pack_program::forms,
        pack_git_bridge::forms,
        pack_code_mode::forms,
        pack_code_workspace::forms,
        pack_context_board::forms,
        pack_lens::forms,
        pack_vault_views::forms,
        pack_artifacts::forms,
        pack_work_planning::forms,
        pack_model_library::forms,
        budget_tell_forms,
        pack_gpu_jobs::forms,
        pack_linux_scope::forms,
        pack_agent_dispatch::forms,
        pack_context_folding::forms,
        pack_keepsake::forms,
    ];
    let forms = Forms::walked(&all_walks);

    let mut verb_inputs: BTreeMap<String, String> = BTreeMap::new();

    // 1. All core verbs from a fresh vault via `pack.list_verbs`.
    with_fresh_vault(false, false, |seat| {
        let listed = seat.owner("pack.list_verbs", Value::Null);
        for v in listed.as_array().unwrap() {
            if let (Some(name), Some(input)) = (v["name"].as_str(), v["input"].as_str()) {
                verb_inputs.insert(name.to_owned(), input.to_owned());
            }
        }
    });

    // 2. All linked pack declarations in `host-home`.
    let declarations: Vec<Declaration> = vec![
        pack_talk::declaration(),
        pack_notes::declaration(),
        pack_recall_ranking::declaration(),
        pack_memory_consolidation::declaration(),
        pack_dreamer::declaration(),
        pack_model_routing::declaration(),
        pack_model_wire::declaration(Wire::Chat),
        pack_model_wire::declaration(Wire::Responses),
        pack_model_wire::declaration(Wire::Messages),
        pack_claim_extraction::declaration(),
        pack_agent_definitions::declaration(),
        pack_agent_loop::declaration_at_the_door(),
        pack_tasks::declaration(),
        pack_program::declaration(),
        pack_git_bridge::declaration(),
        pack_code_mode::declaration(),
        pack_code_history::declaration(),
        pack_code_workspace::declaration(),
        pack_context_board::declaration(),
        pack_lens::declaration(),
        pack_vault_views::declaration(),
        pack_artifacts::declaration(),
        pack_work_planning::declaration(),
        pack_model_library::declaration(),
        pack_budget_presets::declaration(),
        pack_gpu_jobs::declaration(),
        pack_linux_scope::declaration(),
        pack_agent_dispatch::declaration(),
        pack_context_folding::declaration(),
        pack_keepsake::declaration(),
    ];
    for decl in declarations {
        for v in decl.verbs {
            verb_inputs.insert(v.name.to_string(), v.input.to_string());
        }
    }

    let mut colliding: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for (verb, input) in &verb_inputs {
        let Some(form) = host_node::forms::form_name(input) else {
            continue;
        };
        let Some(schema) = forms.schema(&form) else {
            continue;
        };
        let Some(props) = schema.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let hits: Vec<&'static str> = SURFACE_KEYS
            .into_iter()
            .filter(|key| props.contains_key(*key))
            .collect();
        if !hits.is_empty() {
            colliding.insert(verb.clone(), hits);
        }
    }

    for (verb, fields) in &colliding {
        eprintln!("SURFACE_KEY_COLLISION {verb}: {}", fields.join(", "));
    }
    assert!(
        colliding.contains_key("setting.set") && colliding.contains_key("setting.clear"),
        "expected setting.set and setting.clear among colliding verbs: {colliding:?}"
    );
}
