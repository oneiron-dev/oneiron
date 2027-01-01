//! Session import through the CLI and Gate. Keep all synthetic secrets out of failure diagnostics.
use core_gate::call::words::VALUE_NEVER_HELD;
use core_gate::kinds::{
    TABLE_HELD, TABLE_SESSION_BINDING, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD, TABLE_WAITING,
};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, Reach, powers as grant_powers};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::conversation::{ConversationId, SessionId, TABLE_SESSION, session_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, GrantAsked, HeldAct,
    HookOutcome, HookPoint, InnerCall, Pin, VerbDecl, Version,
};
use pack_source_import::{
    forms::{
        Adapter, Attach, Format, Ran, Run, SessionAsked, SessionImported, SourceStated, UploadPut,
        Uploaded,
    },
    verbs::{RUN, SESSION, SOURCE_ATTACH, UPLOAD_PUT},
};
use pack_talk::{
    session::{IngestSession, Ingested, ReadSessionArgs, SessionRead},
    verbs::{READ_SESSION, SESSION_INGEST},
};
use proofs_host::{
    Build, KeyHandle, Steered, Steps, Vault, decode, done,
    program::{Home, Seat, fed, program_is, said, wait_for},
    refused,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn synth_secret(tag: char) -> String {
    format!("sk-proj-{}", tag.to_string().repeat(40))
}

fn synth_pem(tag: &str) -> String {
    let dashes = "-".repeat(5);
    let label = ["RSA ", "PRIVATE ", "KEY"].concat();
    let body = format!("MIIEowIBAAKCAQEA{tag}").repeat(4);
    format!("{dashes}BEGIN {label}{dashes}\n{body}\n{dashes}END {label}{dashes}")
}

fn lines(rows: &[Value]) -> String {
    let mut out = String::new();
    for row in rows {
        out.push_str(&row.to_string());
        out.push('\n');
    }
    out
}

fn tool_result(id: &str, tool: &str, result: &str) -> Value {
    json!({
        "type": "user", "uuid": id, "timestamp": "2026-10-01T10:00:02Z",
        "message": {"role": "user", "content": [{
            "type": "tool_result", "tool_use_id": tool, "content": result, "is_error": false
        }]}
    })
}

const THOUGHT: &str = "Inspecting the vault status carefully.";
const CLAUDE: &str = "claude-code";

fn transcript(secret: &str) -> String {
    let mut result = tool_result(
        "tr-1",
        "toolu_1",
        &format!("prefix-words {secret} suffix-words"),
    );
    result["parentUuid"] = json!("a-1");
    lines(&[
        json!({
            "type": "user", "uuid": "u-1", "timestamp": "2026-10-01T10:00:00Z",
            "message": {"role": "user", "content": "check the status file"}
        }),
        json!({
            "type": "assistant", "uuid": "a-1", "parentUuid": "u-1",
            "timestamp": "2026-10-01T10:00:01Z",
            "message": {"role": "assistant", "model": "claude-sonnet-4", "content": [
                {"type": "thinking", "thinking": THOUGHT, "signature": "sig-1"},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file",
                "input": {"path": "status.txt"}}
            ]}
        }),
        result,
        json!({
            "type": "assistant", "uuid": "a-2", "parentUuid": "tr-1",
            "timestamp": "2026-10-01T10:00:03Z",
            "message": {"role": "assistant", "model": "claude-sonnet-4",
                "content": [{"type": "text", "text": "Status checked and logged."}]}
        }),
    ])
}

fn read_bytes(start: u64, mut read: impl FnMut(u64) -> Value) -> Vec<u8> {
    let mut out = Vec::new();
    let mut offset = start;
    loop {
        let mut page = read(offset);
        let bytes: Vec<u8> = serde_json::from_value(page["bytes"].take()).unwrap();
        out.extend(bytes);
        let Some(next) = page["next"].as_u64() else {
            return out;
        };
        assert!(next > offset);
        assert_eq!(next, start + out.len() as u64);
        offset = next;
    }
}

struct Live {
    home: Home,
    place: String,
}

impl Live {
    fn member(&self, kind: &str, label: &str) -> Seat {
        let home = &self.home;
        let invite = json!({
            "kind": kind, "label": label, "lasts": 86_400_000, "by_link": false, "asks_account": false
        });
        let issued = home.owner("people.invite", invite);
        home.owner("people.accept", json!({"invitation": issued["invitation"]}));
        let seat = Seat {
            id: issued["person"].clone(),
            folder: home.file(label),
        };
        // Member is the only role. Granting ingest explicitly here would bypass the check.
        home.owner(
            "grant.give_role",
            json!({"holder": seat.holder(), "role": "member", "reach": "Vault"}),
        );
        if kind == "Agent" {
            home.owner(
                "machine.name_agent",
                json!({
                    "agent": seat.id, "machine": home.status["machine"], "moved_from": null
                }),
            );
        }

        let folder = seat.folder.to_str().unwrap();
        let key = home.run(["key", "new", folder, "--person", text(&seat.id)]);
        assert!(key.status.success());
        let made: Value = serde_json::from_slice(&key.stdout).unwrap();
        let name = format!("enrol-{label}");
        let enrol = || {
            let out = home.run([
                "call",
                "people.enrol_key",
                "--call",
                &name,
                "--args-raw",
                text(&made["args_raw"]),
            ]);
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };
        let mut reply = enrol();
        if reply["answer"] == "held" {
            home.confirm_the_open_ask();
            reply = wait_for("key enrolment", || {
                Some(enrol()).filter(|r| r["answer"] != "held")
            });
        }
        assert_eq!(reply["answer"], "done");
        seat
    }

    fn call(&self, who: Option<&Seat>, verb: &str, args: Value) -> Result<Value, String> {
        let mut command = self.home.program();
        if let Some(seat) = who {
            command
                .env("ONEIRON_DOOR", &self.home.seats)
                .arg("--as")
                .arg(&seat.folder);
        }
        command.args(["call", verb, "--place", &self.place, "--args-stdin"]);
        let out = fed(&mut command, &serde_json::to_vec(&args).unwrap());
        let mut reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        if let Some(word) = reply
            .pointer("/refusal/word")
            .or_else(|| reply.pointer("/data/word"))
        {
            return Err(text(word).to_owned());
        }
        assert!(out.status.success(), "{verb}: {}", out.status);
        assert_eq!(reply["answer"], "done", "{verb}");
        Ok(reply["output"].take())
    }

    fn read(&self, who: Option<&Seat>, session: &str) -> Value {
        let page = json!({"session": session, "after": null, "binding": null, "offset": null});
        self.call(who, "talk.read.session", page).unwrap()
    }

    fn raw(&self, who: Option<&Seat>, session: &str, binding: &str, start: usize) -> Vec<u8> {
        read_bytes(start as u64, |offset| {
            let range =
                json!({"session": session, "after": null, "binding": binding, "offset": offset});
            self.call(who, "talk.read.session", range).unwrap()
        })
    }
}

#[test]
fn resumes_growing_session_and_masks_only_matched_spans_through_real_door() {
    program_is(env!("CARGO_BIN_EXE_oneiron"));
    let home = Home::of_its_own(&[]);
    let place = said(home.run(["id"])).trim().to_owned();
    let mut live = Live { home, place };
    let inert = json!({"harness": CLAUDE, "native": "inert", "bytes": b"{}"});
    assert!(
        matches!(live.call(None, "import.session", inert), Err(word) if word == "gate.no_such_verb")
    );
    for pack in ["talk", "import"] {
        let installed: Value =
            serde_json::from_str(&said(live.home.run(["install", pack]))).unwrap();
        assert_eq!(installed["answer"], "done");
    }
    let room = live.call(None, "scope.make_room", Value::Null).unwrap();
    let seat = live.member("Agent", "seat");
    let reader = live.member("Human", "reader");
    for person in [&seat, &reader] {
        let add = json!({"room": room, "who": person.id, "history": "Full", "role": null});
        live.call(None, "scope.add_to_room", add).unwrap();
    }
    let agent = Some(&seat);
    let people = [Some(&reader), agent, None];
    let post = |head: Option<&str>, message: &str| {
        let args = json!({
            "placing": {"room": room, "thread": null, "head": head, "answers": null, "addressed": [],
                "once_for": null, "continues": null, "regenerates": null, "started_session": null},
            "parts": [{"text": message, "quote": null}], "end": "Complete"
        });
        live.call(agent, "talk.turn.post", args)
    };
    let first = post(None, "Seat stopped at checkpoint 1.").unwrap();
    let second = post(Some(text(&first["turn"])), "Seat stopped at checkpoint 2.").unwrap();

    let a = synth_secret('A');
    let v1 = transcript(&a);
    let v2 = v1.clone()
        + &lines(&[
            json!({
                "type": "user", "uuid": "u-2", "parentUuid": "a-2", "timestamp": "2026-10-01T10:01:00Z",
                "message": {"role": "user", "content": "summarize next steps"}
            }),
            json!({
                "type": "assistant", "uuid": "a-3", "parentUuid": "u-2",
                "timestamp": "2026-10-01T10:01:02Z",
                "message": {"role": "assistant", "model": "claude-sonnet-4",
                    "content": [{"type": "text", "text": "Proceed with deployment."}]}
            }),
        ]);
    let upload =
        |log: &str| json!({"harness": CLAUDE, "native": "sess-grow-1", "bytes": log.as_bytes()});
    let mut initial = upload(&v1);
    initial["actor"] = seat.id.clone();
    initial["parent"] = Value::Null;
    let imported = live.call(agent, "import.session", initial).unwrap();
    let sid = text(&imported["session"]);
    assert_eq!(imported["added"], 4);
    let submit = |live: &Live, who, args, added: u64| {
        let out = live.call(who, "import.session", args).unwrap();
        assert_eq!(out["session"], sid);
        assert_eq!(out["added"], added);
    };
    submit(&live, agent, upload(&v1), 0);
    submit(&live, agent, upload(&v2), 2);
    submit(&live, agent, upload(&v2), 0);
    for turn in [&first, &second] {
        let mut args = upload(&v2);
        args["room"] = room.clone();
        args["turn"] = turn["turn"].clone();
        submit(&live, agent, args, 0);
    }
    submit(&live, None, upload(&v2), 0);

    let page = live
        .call(
            Some(&reader),
            "talk.read.room",
            json!({"room": room, "after": null, "rows": null}),
        )
        .unwrap();
    let turns = page["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 2);
    for turn in turns {
        assert_eq!(turn["row"]["started_session"], sid);
        assert!(!turn["messages"].to_string().contains("prefix-words"));
    }

    let views = people.map(|key| live.read(key, sid));
    let binding = text(&views[0]["raw"]["binding"]);
    let mask = "*".repeat(a.len());
    let redacted = v2.replace(&a, &mask);
    let mid = v2.find(&a).unwrap() + 10;
    for (who, view, raw, token) in [
        (Some(&reader), &views[0], &redacted, &mask),
        (agent, &views[1], &v2, &a),
        (None, &views[2], &v2, &a),
    ] {
        let messages = view["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 6);
        let parts = &messages[1]["parts"];
        assert_eq!(parts[0]["kind"], "reasoning");
        assert_eq!(parts[0]["text"], THOUGHT);
        assert_eq!(parts[1]["kind"], "tool_call");
        assert_eq!(parts[1]["name"], "read_file");
        assert!(messages[2]["parts"][0]["output"] == format!("prefix-words {token} suffix-words"));
        assert_eq!(view["links"].as_array().unwrap().len(), 2);
        for start in [0, mid] {
            assert!(live.raw(who, sid, binding, start) == raw.as_bytes()[start..]);
        }
    }
    assert!(!views[0].to_string().contains(&a));

    let b = synth_secret('B');
    let v3 = v2.replace(&a, &b);
    assert_eq!(v2.len(), v3.len());
    submit(&live, agent, upload(&v3), 1);
    let revised = live.read(None, sid);
    assert_ne!(text(&revised["raw"]["binding"]), binding);
    let latest = format!("prefix-words {b} suffix-words");
    assert!(revised["messages"][2]["parts"][0]["output"] == latest);

    // Split a Unicode escape between the two writes. The raw and decoded masks differ in size.
    let c = synth_secret('C');
    let spelled = format!("sk-proj-\\u0043{}", "C".repeat(39));
    let escaped =
        lines(&[tool_result("eu-1", "t1", &format!("left {c} right"))]).replace(&c, &spelled);
    let split = escaped.find(&spelled).unwrap() + 10;
    let chunk = |offset: usize, end: usize| {
        let args = json!({
            "harness": CLAUDE, "native": "sess-chunked-esc", "snapshot": "snap-v1",
            "offset": offset, "total": escaped.len(), "bytes": &escaped.as_bytes()[offset..end]
        });
        live.call(agent, "import.session", args).unwrap()
    };
    let ack = chunk(0, split);
    assert_eq!(ack["next"], split);
    assert!(ack.get("session").is_none());
    let final_part = chunk(split, escaped.len());
    assert_eq!(final_part["added"], 1);
    let chunk_id = text(&final_part["session"]);
    let masked = escaped.replace(&spelled, &"*".repeat(spelled.len()));
    let chunk_views = people.map(|key| live.read(key, chunk_id));
    let raw_id = text(&chunk_views[0]["raw"]["binding"]);
    for (who, view, raw, token) in [
        (Some(&reader), &chunk_views[0], &masked, &mask),
        (agent, &chunk_views[1], &escaped, &c),
        (None, &chunk_views[2], &escaped, &c),
    ] {
        assert!(view["messages"][0]["parts"][0]["output"] == format!("left {token} right"));
        assert!(live.raw(who, chunk_id, raw_id, 0) == raw.as_bytes());
    }

    let write = post(Some(text(&second["turn"])), &format!("leak {a}"));
    assert!(matches!(write, Err(word) if word == "secret.content_holds_a_secret"));
    let missing = Id::of(Purpose::new("test.bogus"), &[b"not-a-task"]).to_hex();
    for (field, id) in [("actor", reader.id.clone()), ("task", json!(missing))] {
        let mut args = upload(&v1);
        args["native"] = json!(format!("sess-forged-{field}"));
        args[field] = id;
        let result = live.call(agent, "import.session", args);
        assert!(matches!(result, Err(word) if word == "import.attach_refused"));
    }

    live.home.restart();
    submit(&live, agent, upload(&v3), 0);
    assert!(live.read(agent, sid)["messages"][2]["parts"][0]["output"] == latest);

    let known = views[2]["messages"].as_array().unwrap()[..4].to_vec();
    let mut incoming = known.clone();
    incoming.swap(1, 2);
    incoming[0]["conversationId"] = json!("forked-file-99");
    incoming[0]["occurredAt"] = json!(9_999_999_999u64);
    incoming[0]["recordedAt"] = json!(9_999_999_999u64);
    incoming[1]["parts"][0]["output"] = json!("prefix-words updated-result suffix-words");
    incoming[2]["parts"][0]["text"] = json!("Revised reasoning step.");
    incoming[3]["messageId"] = json!("a-2-copy-new-id");
    let body = pack_source_import::body();
    assert_eq!(body.session_delta(&known, &incoming), vec![1, 2, 3]);
    let settled = incoming.split_off(1);
    assert!(body.session_delta(&settled, &settled).is_empty());
}

const PROBE_READ: Name = Name::new("sessionprobe.read");

struct Probe(Declaration);

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // The nested reader has exactly the same request, but never inherits the Owner's visibility.
        match core.call_verb(&READ_SESSION, input) {
            InnerCall::Done(output) => Ok(Answer {
                output,
                ..Answer::default()
            }),
            InnerCall::Refused(reason) => Err(reason),
            _ => panic!("unexpected nested read"),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("test.imported_session"), &[tag.as_bytes()])
}

fn child(parent: Place, tag: &str) -> Place {
    Place {
        relationship: Axis::One(test_id(tag)),
        ..parent
    }
}

fn request(harness: &str, native: &str, raw: &str) -> SessionAsked {
    SessionAsked {
        harness: harness.into(),
        native: native.into(),
        bytes: raw.as_bytes().to_vec(),
        parent: None,
        room: None,
        turn: None,
        snapshot: None,
        offset: None,
        total: None,
        project: None,
        task: None,
        task_type_revision: None,
        attempt: None,
        actor: None,
        call: None,
    }
}

fn with_talk(import: impl CompiledBody + Send + Sync + 'static) -> Build {
    Build::default()
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(pack_source_import::declaration(), import)
}

fn open(build: Build) -> Vault {
    let mut v = Vault::open(build);
    v.install(&pack_talk::declaration());
    v.install(&pack_source_import::declaration());
    v
}

struct Sessions {
    v: Vault,
    place: Place,
    seat: KeyHandle,
    reader: KeyHandle,
}

impl Sessions {
    fn new() -> Self {
        let mut probe = Declaration::new(Name::new("sessionprobe"), Version::new(1, 0, 0));
        probe.body = BodyForm::Compiled;
        probe.verbs = vec![VerbDecl::read(
            PROBE_READ,
            Name::new("sessionprobe.in"),
            Name::new("sessionprobe.out"),
        )];
        probe.grant_asked = GrantAsked {
            powers: [pack_talk::powers::READ, grant_powers::READ]
                .into_iter()
                .collect(),
        };
        let build =
            with_talk(pack_source_import::body()).with_pack(probe.clone(), Probe(probe.clone()));
        let mut v = open(build);
        v.install(&probe);
        v.never_ask_for_reversible_work();
        let place = child(Place::whole_world(test_id("world")), "study");
        let room = v.make_room(place, &[]);
        let seat = v.let_in_agent("seat", Some(place));
        v.name_agent(seat.person);
        let reader = v.let_in("reader", Some(place));
        for who in [seat.person, reader.person] {
            v.add_to_room(place, room, who);
        }
        Self {
            v,
            place,
            seat: seat.key,
            reader: reader.key,
        }
    }

    fn import(&mut self, input: &SessionAsked) -> SessionImported {
        self.v.done_by(Some(self.seat), SESSION, input, self.place)
    }

    fn page(&mut self, who: Option<KeyHandle>, sid: Id) -> Value {
        let page: SessionRead =
            self.v
                .done_by(who, READ_SESSION, &ReadSessionArgs::start(sid), self.place);
        page.0
    }

    fn views(&mut self, sid: Id) -> [Value; 3] {
        [Some(self.reader), Some(self.seat), None].map(|key| self.page(key, sid))
    }

    fn split_large_fields(&mut self) {
        self.v
            .put_setting(pack_talk::keys::MESSAGE_SPLIT_AT, SettingValue::Int(256));
    }

    fn range(
        &mut self,
        who: Option<KeyHandle>,
        verb: Name,
        sid: Id,
        binding: Id,
        start: u64,
    ) -> Vec<u8> {
        read_bytes(start, |offset| {
            let args = ReadSessionArgs {
                session: sid,
                after: None,
                binding: Some(binding),
                offset: Some(offset),
            };
            let page: SessionRead = self.v.done_by(who, verb.clone(), &args, self.place);
            page.0
        })
    }
}

fn erase(v: &mut Vault, place: Place, sid: Id, view: &Value) {
    let conversation = serde_json::from_value(view["conversation"].clone()).unwrap();
    v.erase(
        &session_key(ConversationId(conversation), SessionId(sid)),
        place,
    );
}

fn run_upload(v: &mut Vault, place: Place, format: Format, stem: &str, log: &str) -> Ran {
    let put = UploadPut {
        bytes: log.as_bytes().to_vec(),
    };
    let up: Uploaded = v.owner(UPLOAD_PUT, &put, place);
    let attach = Attach {
        adapter: Adapter::Shipped(format),
        standing: false,
    };
    let source: SourceStated = v.owner(SOURCE_ATTACH, &attach, place);
    let run = Run {
        source: source.source,
        upload: Some(up.upload),
        file_stem: Some(stem.into()),
        lose_unlanded: false,
    };
    v.owner(RUN, &run, place)
}

fn copilot(session: &str) -> String {
    lines(&[
        json!({"type": "session.start", "id": "e0", "timestamp": "2026-10-01T10:00:00Z",
            "data": {"sessionId": session}}),
        json!({"type": "user.message", "id": "e1", "timestamp": "2026-10-01T10:00:01Z",
            "data": {"content": "copilot hello"}}),
        json!({"type": "assistant.message", "id": "e2", "parentId": "e1",
            "timestamp": "2026-10-01T10:00:02Z",
            "data": {"content": "copilot reply"}}),
    ])
}

#[test]
fn adapters_helpers_raw_only_interruption_nested_mask_bound_range_and_erase_fences() {
    let mut sessions = Sessions::new();
    let place = sessions.place;
    let claude = transcript("safe-token");
    let codex = lines(&[
        json!({"type": "session_meta", "payload": {"id": "codex-sess-1", "cwd": "/repo"}}),
        json!({"type": "response_item", "payload": {
            "type": "message", "id": "cm-1", "role": "user",
            "content": [{"type": "input_text", "text": "codex hello"}]
        }}),
        json!({"type": "response_item", "payload": {
            "type": "message", "id": "cm-2", "role": "assistant",
            "content": [{"type": "output_text", "text": "codex reply"}]
        }}),
    ]);
    let cursor = lines(&[
        json!({"role": "user", "message": {"content": [{"type": "text", "text": "cursor hello"}]}}),
        json!({"role": "assistant",
            "message": {"content": [{"type": "text", "text": "cursor reply"}]}}),
    ]);
    let antigravity = lines(&[
        json!({"step_index": 0, "source": "user", "type": "USER_INPUT",
            "status": "DONE", "created_at": "2026-10-01T10:00:00Z", "content": "ag hello"}),
        json!({"step_index": 1, "source": "model", "type": "PLANNER_RESPONSE",
            "status": "DONE", "created_at": "2026-10-01T10:00:01Z",
            "thinking": "ag thought", "content": "ag reply"}),
    ]);
    for (harness, native, raw, min) in [
        (CLAUDE, "all-claude", &claude, 4u64),
        ("codex", "rollout-2026-10-01", &codex, 2),
        ("cursor", "all-cursor", &cursor, 2),
        ("copilot", "events", &copilot("cop-1"), 2),
        ("antigravity", "brain-all-1", &antigravity, 2),
    ] {
        let res = sessions.import(&request(harness, native, raw));
        let sid = res.session.unwrap();
        assert!(res.added.unwrap() >= min, "{harness}");
        let seen = sessions.page(Some(sessions.reader), sid);
        assert!(
            seen["messages"].as_array().unwrap().len() >= min as usize,
            "{harness}"
        );
        if harness == "codex" {
            let live = sessions.import(&request(harness, "codex-sess-1", raw));
            assert_eq!(live.session, Some(sid));
            assert_eq!(live.added, Some(0));
        }
    }

    let parent_log = lines(&[
        json!({"type": "user", "uuid": "p-u1", "timestamp": "2026-10-01T10:00:00Z",
            "message": {"role": "user", "content": "spawn helper"}}),
        json!({"type": "assistant", "uuid": "p-a1", "parentUuid": "p-u1",
            "timestamp": "2026-10-01T10:00:01Z",
        "message": {"role": "assistant", "content": [{
            "type": "tool_use", "id": "spawn-42", "name": "Agent", "input": {"task": "help"}
        }]}}),
    ]);
    let helper_log = lines(&[
        json!({"type": "user", "uuid": "h-u1", "parentToolUseID": "spawn-42",
            "timestamp": "2026-10-01T10:00:02Z",
            "message": {"role": "user", "content": "do helper work"}}),
        json!({"type": "assistant", "uuid": "h-a1", "parentUuid": "h-u1",
            "timestamp": "2026-10-01T10:00:03Z",
            "message": {"role": "assistant", "content": [{"type": "text", "text": "helper done"}]}}),
    ]);
    for (parent, agent, first) in [
        ("parent-a", "agent-early", true),
        ("parent-b", "agent-late", false),
    ] {
        let main = request(CLAUDE, parent, &parent_log);
        let mut helper = request(CLAUDE, agent, &helper_log);
        helper.parent = Some(parent.into());
        let order = if first {
            [&helper, &main]
        } else {
            [&main, &helper]
        };
        let ids = order.map(|log| sessions.import(log).session.unwrap());
        let [main, helper] = if first { [ids[1], ids[0]] } else { ids };
        let main = sessions.page(Some(sessions.reader), main);
        let helper = sessions.page(Some(sessions.reader), helper);
        assert_eq!(helper["conversation"], main["conversation"]);
        assert!(!helper["anchor"].is_null());
    }

    let line = lines(&[
        json!({"role": "user", "message": {"content": [{"type": "text", "text": "steady words"}]}}),
    ]);
    let first = sessions.import(&request("cursor", "raw-only", &line));
    let second = sessions.import(&request("cursor", "raw-only", &format!("{line}\n")));
    assert_eq!(first.added, Some(1));
    assert_eq!(second.added, Some(0));
    assert_eq!(first.session, second.session);
    let seen = sessions.page(Some(sessions.reader), first.session.unwrap());
    assert_eq!(seen["versions"].as_array().unwrap().len(), 2);
    assert_eq!(seen["messages"].as_array().unwrap().len(), 1);

    // Talk already committed, but the outer importer did not record its ledger entry.
    let raw = lines(&[
        json!({"step_index": 0, "source": "user", "type": "USER_INPUT",
        "status": "DONE", "created_at": "2026-10-01T10:00:00Z", "content": "interrupted hello"}),
    ]);
    let history = pack_source_import::history::HistoryFile {
        stem: "inter-1".into(),
        parent: None,
    };
    let ingest = IngestSession {
        source: "antigravity".into(),
        native_session: "inter-1".into(),
        root: None,
        parent: None,
        thread: None,
        links: Vec::new(),
        messages: history.antigravity_messages(&raw, 100).unwrap(),
        raw: raw.as_bytes().to_vec(),
        metadata: json!({}),
        spans: Vec::new(),
    };
    let frame = proofs_host::openings::at(place, &ingest);
    let inner = sessions
        .v
        .call(Some(sessions.seat), SESSION_INGEST, frame, place);
    let saved: Ingested = decode(&done(inner, &SESSION_INGEST).0);
    assert_eq!(saved.added, 1);
    let reconciled = sessions.import(&request("antigravity", "inter-1", &raw));
    assert_eq!(reconciled.session, Some(saved.session));
    assert_eq!(reconciled.added, Some(0));

    sessions.split_large_fields();
    let secret = synth_secret('D');
    let pad = "x".repeat(400);
    let original = format!("{pad} {secret} tail");
    let masked = format!("{pad} {} tail", "*".repeat(secret.len()));
    let log = lines(&[tool_result("big-1", "bt1", &original)]);
    let sid = sessions
        .import(&request(CLAUDE, "big-bound", &log))
        .session
        .unwrap();
    let owner = sessions.page(None, sid);
    let binding =
        serde_json::from_value(owner["messages"][0]["parts"][0]["output"]["binding"].clone())
            .unwrap();
    let start = pad.len() + 1 + 8;
    for (who, verb, expected) in [
        (None, READ_SESSION, &original),
        (Some(sessions.reader), READ_SESSION, &masked),
        (None, PROBE_READ, &masked),
    ] {
        let tail = sessions.range(who, verb, sid, binding, start as u64);
        assert!(tail == expected.as_bytes()[start..]);
    }

    let kept = run_upload(
        &mut sessions.v,
        place,
        Format::ClaudeCodeLog,
        "via-run-1",
        &claude,
    );
    assert!(!kept.upload_kept);
    assert_eq!(kept.counts.landed, 1);

    let doomed = request("cursor", "to-erase", &cursor);
    let sid = sessions.import(&doomed).session.unwrap();
    let page = sessions.page(None, sid);
    erase(&mut sessions.v, place, sid, &page);
    assert_eq!(sessions.import(&doomed).added, Some(0));
    refused(
        sessions
            .v
            .owner_answer(READ_SESSION, &ReadSessionArgs::start(sid), place),
    );

    let import = pack_source_import::declaration();
    let mut isolated =
        Vault::open(Build::default().with_pack(import.clone(), pack_source_import::body()));
    isolated.install(&import);
    isolated.never_ask_for_reversible_work();
    let missing = isolated.owner_answer(SESSION, &request("cursor", "iso-1", &cursor), place);
    assert_eq!(
        refused(missing).word,
        pack_source_import::words::KEEPER_UNAVAILABLE
    );
    let fallback = run_upload(
        &mut isolated,
        place,
        Format::HookTranscript,
        "iso-doc",
        &cursor,
    );
    assert_eq!(fallback.counts.landed, 1);
}

fn no_cleartext(v: &mut Vault, secrets: &[&str]) {
    for secret in secrets {
        assert!(v.tables_holding(secret.as_bytes()).is_empty());
        assert!(v.large_bytes_holding(secret.as_bytes()).is_empty());
    }
}

#[test]
fn nested_hold_during_secret_import_fails_closed_without_persisting_plaintext() {
    let place = child(Place::whole_world(test_id("hold-world")), "hold-study");
    let mut v = open(with_talk(pack_source_import::body()));
    v.never_ask_for_reversible_work();
    let room = v.make_room(place, &[]);
    let proposer = v.let_in_agent("proposer", None);
    v.name_agent(proposer.person);
    v.add_to_room(place, room, proposer.person);

    // The importer itself can run. Only its nested call to Talk needs a decision.
    v.give(
        Holder::person(proposer.person),
        None,
        &[SESSION, pack_talk::powers::READ, grant_powers::READ],
        Reach::At(place),
    );
    v.give_of_kind(
        Holder::person(proposer.person),
        None,
        &[pack_talk::powers::SESSION_INGEST],
        Reach::At(place),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );

    let blocked = |v: &mut Vault, key: &KeyHandle, args: &SessionAsked, secret: &str| {
        let call = v.call_as(key, SESSION, args, place);
        assert_eq!(refused(call).word, VALUE_NEVER_HELD);
        assert!(v.open_asks().is_empty());
        let rows = v.stored_rows();
        for table in [
            TABLE_WAITING,
            TABLE_HELD,
            TABLE_SESSION,
            TABLE_SESSION_SPAN,
            TABLE_SESSION_BINDING,
            TABLE_SESSION_UPLOAD,
        ] {
            assert!(!rows.iter().any(|(k, _)| k.table == table), "{table}");
        }
        no_cleartext(v, &[secret]);
        v.reopen();
    };
    let secret = synth_secret('H');
    let raw = transcript(&secret);
    let single = request(CLAUDE, "held-secret-1", &raw);
    blocked(&mut v, &proposer.key, &single, &secret);

    let split = raw.find(&secret).unwrap() + 12;
    let piece = |offset: usize, part: &str| SessionAsked {
        snapshot: Some("snap-held-1".into()),
        offset: Some(offset as u64),
        total: Some(raw.len() as u64),
        ..request(CLAUDE, "held-secret-piecewise", part)
    };
    let first = piece(0, &raw[..split]);
    let ack: SessionImported = v.done_by(Some(proposer.key), SESSION, &first, place);
    assert_eq!(ack.next, Some(split as u64));
    assert!(ack.session.is_none());
    blocked(&mut v, &proposer.key, &piece(split, &raw[split..]), &secret);

    let plain = request(
        CLAUDE,
        "held-control-clean",
        &transcript("safe-control-token"),
    );
    let control = v.call_as(&proposer.key, SESSION, &plain, place);
    assert!(matches!(control, CallAnswer::Held { .. }));

    let steps = Steps::default();
    let steered = Steered::new(pack_source_import::body(), steps.clone());
    let mut other = open(with_talk(steered));
    other.never_ask_for_reversible_work();
    let seat = other.let_in_agent("steered-seat", Some(place));
    other.name_agent(seat.person);
    other.make_room(place, &[seat.person]);
    let held = HeldAct(test_id("direct-waits-on"));
    steps.next(SESSION, move |_| Ok(Answer::waiting_on(held)));
    let secret = synth_secret('W');
    let direct = request(CLAUDE, "direct-waits", &transcript(&secret));
    blocked(&mut other, &seat.key, &direct, &secret);
}

#[test]
fn session_ledger_is_scoped_by_place_across_siblings_and_parent_child() {
    let parent = Place::whole_world(test_id("place-scope-world"));
    let a = child(parent, "rel-sibling-a");
    let b = child(parent, "rel-sibling-b");
    assert!(a.is_inside(&parent) && b.is_inside(&parent));
    assert!(!a.is_inside(&b));

    let mut v = open(with_talk(pack_source_import::body()));
    v.never_ask_for_reversible_work();
    let seat = v.let_in_agent("multi-place-seat", Some(parent));
    v.name_agent(seat.person);
    let who = Some(seat.key);
    for place in [parent, a, b] {
        v.make_room(place, &[seat.person]);
    }
    let import = |v: &mut Vault, place, raw: &str, count: u64| {
        let input = request("copilot", "events", raw);
        let imported: SessionImported = v.done_by(who, SESSION, &input, place);
        assert_eq!(imported.added, Some(count));
        imported.session.unwrap()
    };
    let read = |v: &mut Vault, place, id| {
        let result: SessionRead = v.done_by(who, READ_SESSION, &ReadSessionArgs::start(id), place);
        result.0
    };
    let remove = |v: &mut Vault, place, id| {
        let page = read(v, place, id);
        erase(v, place, id, &page);
    };

    let original = copilot("shared-cop");
    let grown = original.clone()
        + &lines(&[json!({
            "type": "user.message", "id": "e3", "parentId": "e2",
            "timestamp": "2026-10-01T10:00:03Z", "data": {"content": "follow-up at sibling b"}
        })]);
    let left = import(&mut v, a, &original, 2);
    let right = import(&mut v, b, &original, 2);
    assert_ne!(left, right);
    assert_eq!(import(&mut v, a, &original, 0), left);

    remove(&mut v, a, left);
    assert_eq!(import(&mut v, a, &grown, 0), left);
    refused(v.call_as(&seat.key, READ_SESSION, &ReadSessionArgs::start(left), a));
    assert_eq!(import(&mut v, b, &grown, 1), right);
    assert_eq!(
        read(&mut v, b, right)["messages"].as_array().unwrap().len(),
        3
    );
    assert_ne!(import(&mut v, parent, &original, 2), right);
    assert_eq!(import(&mut v, b, &grown, 0), right);

    let fenced = lines(&[
        json!({"type": "session.start", "id": "f0", "timestamp": "2026-10-01T11:00:00Z",
            "data": {"sessionId": "fenced-cop"}}),
        json!({"type": "user.message", "id": "f1", "timestamp": "2026-10-01T11:00:01Z",
            "data": {"content": "child erased first"}}),
        json!({"type": "assistant.message", "id": "f2", "parentId": "f1",
            "timestamp": "2026-10-01T11:00:02Z",
            "data": {"content": "child reply"}}),
    ]);
    let erased = import(&mut v, a, &fenced, 2);
    remove(&mut v, a, erased);
    assert_eq!(import(&mut v, a, &fenced, 0), erased);
    assert_ne!(import(&mut v, parent, &fenced, 2), erased);
}

fn nested(field: &Value) -> Value {
    serde_json::from_str(text(field)).expect("valid JSON inside a string")
}

fn masked(field: &Value) {
    let s = text(field);
    assert!(!s.is_empty() && s.bytes().all(|b| b == b'*'));
}

fn token_escape() -> String {
    format!("sk-proj-\\u0041{}", "A".repeat(39))
}

fn codex_call(id: &str, tool: &str, args: &str) -> Value {
    json!({"type": "response_item", "payload": {
        "type": "function_call", "call_id": id, "name": tool, "arguments": args
    }})
}

#[test]
fn nested_json_encoded_secrets_in_non_arguments_fields_reconstruct_verbatim() {
    let mut sessions = Sessions::new();
    let pem_output = synth_pem("OUT1");
    let pem_text = synth_pem("TXT2");
    let token = synth_secret('A');
    let output = json!({"pem": pem_output, "tok": token})
        .to_string()
        .replace(&token, &token_escape());
    let wrapped = json!({"wrapped_pem": pem_text}).to_string();
    let raw = lines(&[
        tool_result("nj-u1", "nj-t1", &output),
        json!({"type": "assistant", "uuid": "nj-a1", "parentUuid": "nj-u1",
            "timestamp": "2026-10-01T10:00:03Z",
            "message": {"role": "assistant", "content": [{"type": "text", "text": wrapped}]}
        }),
    ]);
    let landed = sessions.import(&request(CLAUDE, "nested-non-args", &raw));
    assert_eq!(landed.added, Some(2));
    let [reader, seat, owner] = sessions.views(landed.session.unwrap());
    let first = &reader["messages"][0]["parts"][0]["output"];
    let clean = nested(first);
    masked(&clean["pem"]);
    masked(&clean["tok"]);
    assert!(!text(first).contains("BEGIN"));
    assert!(!text(first).contains("sk-proj-"));
    let second = &reader["messages"][1];
    for field in [&second["parts"][0]["text"], &second["content"]] {
        masked(&nested(field)["wrapped_pem"]);
    }
    for page in [seat, owner] {
        let messages = &page["messages"];
        let result = &messages[0]["parts"][0]["output"];
        assert!(*result == output);
        let parsed = nested(result);
        assert!(parsed["pem"] == pem_output);
        assert!(parsed["tok"] == token);
        let part = &messages[1]["parts"][0]["text"];
        assert!(*part == wrapped);
        assert!(messages[1]["content"] == wrapped);
        assert!(nested(part)["wrapped_pem"] == pem_text);
    }

    let pem = synth_pem("CDX3");
    let meta = json!({"hdr_pem": pem}).to_string();
    let arguments = json!({"pem": pem}).to_string();
    let raw = lines(&[
        json!({"type": "session_meta",
            "payload": {"id": "codex-nested-1", "cwd": "/repo", "note": meta}}),
        codex_call("fc-1", "deploy", &arguments),
    ]);
    let id = sessions
        .import(&request("codex", "codex-nested-1", &raw))
        .session
        .unwrap();
    let owner = sessions.page(None, id);
    let note = &owner["metadata"]["session_meta"]["note"];
    assert!(*note == meta);
    assert!(nested(note)["hdr_pem"] == pem);
    assert!(owner["messages"][0]["parts"][0]["input"]["pem"] == pem);
}

fn quoted_password() -> String {
    ["Ab91", "\"cd", "\\ef", "82Gh"].concat()
}

#[test]
fn large_bound_json_payload_escapes_reconstructed_secrets_cleanly() {
    let mut sessions = Sessions::new();
    sessions.split_large_fields();
    let pem_obj = synth_pem("OBJ1");
    let pem_nested = synth_pem("NST2");
    let pem_arr = synth_pem("ARR3");
    // The marker used by older versions is ordinary caller text, even next to a masked span.
    const PREFIX: &str = "__ONEIRON_LOCATE_SPAN_SENTINEL_7F3A";
    let edge = synth_pem("EDGE");
    let password = quoted_password();
    let pad = "p".repeat(320);
    let input = json!({
        "pad": pad, "pem": pem_obj, "password": password,
        "edge": format!("{PREFIX}{edge}"),
        "nested_json": json!({"inner_pem": pem_nested}).to_string(),
        "z_note": "line1\n\"quoted\"\\slash"
    });
    let output = json!([
        {"type": "text", "text": format!("{pad} tail"), "password": password},
        {"type": "text", "text": pem_arr}
    ]);
    let raw = lines(&[
        json!({"type": "assistant", "uuid": "bj-a1", "timestamp": "2026-10-01T10:00:00Z",
        "message": {"role": "assistant", "content": [{
            "type": "tool_use", "id": "bj-call-1", "name": "configure", "input": input
        }]}}),
        json!({"type": "user", "uuid": "bj-u1", "parentUuid": "bj-a1",
            "timestamp": "2026-10-01T10:00:01Z",
        "message": {"role": "user", "content": [{
            "type": "tool_result", "tool_use_id": "bj-call-1", "content": output, "is_error": false
        }]}}),
    ]);
    let landed = sessions.import(&request(CLAUDE, "big-bound-json", &raw));
    assert_eq!(landed.added, Some(2));
    let sid = landed.session.unwrap();
    let [reader, seat, owner] = sessions.views(sid);
    for (index, field, original) in [(0, "input", &input), (1, "output", &output)] {
        let descriptor = &reader["messages"][index]["parts"][0][field];
        assert_eq!(descriptor["kind"], "json");
        let binding = serde_json::from_value(descriptor["binding"].clone()).unwrap();
        let bytes = sessions.range(Some(sessions.reader), READ_SESSION, sid, binding, 0);
        assert_eq!(descriptor["length"], bytes.len());
        let public: Value = serde_json::from_slice(&bytes).unwrap();
        if field == "input" {
            masked(&public["pem"]);
            assert!(public["edge"] == format!("{PREFIX}{}", "*".repeat(edge.len())));
            masked(&public["password"]);
            masked(&nested(&public["nested_json"])["inner_pem"]);
        } else {
            masked(&public[0]["password"]);
            masked(&public[1]["text"]);
        }
        let via_pack = sessions.range(None, PROBE_READ, sid, binding, 0);
        assert!(bytes == via_pack);
        for marker in ["BEGIN", "Ab91"] {
            assert!(!String::from_utf8_lossy(&bytes).contains(marker));
        }

        for (key, page) in [(Some(sessions.seat), &seat), (None, &owner)] {
            let bytes = sessions.range(key, READ_SESSION, sid, binding, 0);
            let desc = &page["messages"][index]["parts"][0][field];
            assert_eq!(desc["length"], bytes.len());
            assert!(bytes == original.to_string().as_bytes());
            let decoded: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(decoded == *original);
            if field == "input" {
                assert!(nested(&decoded["nested_json"])["inner_pem"] == pem_nested);
            }
        }
    }
    no_cleartext(
        &mut sessions.v,
        &[&pem_obj, &pem_nested, &pem_arr, &password, &edge],
    );
}

#[test]
fn codex_reparsed_quoted_arguments_use_decoded_while_depth_0_json_uses_outer_decoded() {
    let mut sessions = Sessions::new();
    let pem = synth_pem("QCDX");
    let token = synth_secret('A');
    let password = quoted_password();
    let pem_outer = pem.replace('\n', "\\n");
    let token_outer = token_escape();
    let pwd_outer = ["Ab91", "\\\"cd", "\\\\ef", "82Gh"].concat();

    let cmd_pem = format!("echo \"{pem}\"");
    let cmd_token = format!("curl -H \"Authorization: Bearer {token}\"");
    let cmd_pwd = format!("export password=\"{password}\"");
    let args = json!({"cmd": cmd_token})
        .to_string()
        .replace(&token, &token_outer);
    let quoted = format!("\"{pem}\"");
    let snippet = json!({"tok": token}).to_string();

    // 1.00 differs from its normalized spelling, so this call keeps both the raw
    // JSON arguments and a second copy parsed into input fields.
    let both = format!(
        r#"{{"x":1.00,"quoted":{},"snippet":{}}}"#,
        json!(quoted),
        json!(snippet)
    )
    .replace(&token, &token_outer);
    let metadata = format!(r#"{{"token":"{token_outer}"}}"#);
    let payload = format!(r#"{{"pem":"{pem_outer}"}}"#);
    let mut last = codex_call("fc-both", "shell", &both);
    last["payload"]["raw_payload"] = json!(payload);
    let log = lines(&[
        json!({"type": "session_meta", "payload": {
            "id": "codex-quoted-1", "cwd": "/repo", "raw_payload": metadata
        }}),
        codex_call("fc-pem", "shell", &json!({"cmd": cmd_pem}).to_string()),
        codex_call("fc-u41", "shell", &args),
        codex_call("fc-esc", "shell", &json!({"cmd": cmd_pwd}).to_string()),
        last,
    ]);
    let imported = sessions.import(&request("codex", "codex-quoted-1", &log));
    assert_eq!(imported.added, Some(4));
    let sid = imported.session.unwrap();
    let [reader, seat, owner] = sessions.views(sid);
    let public = &reader["messages"];
    let masked_pem = "*".repeat(pem.len());
    let masked_token = "*".repeat(token.len());
    let masked_pwd = "*".repeat(password.len());
    for (index, expected) in [
        (0, format!("echo \"{masked_pem}\"")),
        (
            1,
            format!("curl -H \"Authorization: Bearer {masked_token}\""),
        ),
        (2, format!("export password=\"{masked_pwd}\"")),
    ] {
        assert!(public[index]["parts"][0]["input"]["cmd"] == expected);
    }
    let input = &public[3]["parts"][0]["input"];
    assert!(input["quoted"] == format!("\"{masked_pem}\""));
    assert!(input["snippet"] == format!(r#"{{"tok":"{masked_token}"}}"#));

    let meta = nested(&reader["metadata"]["session_meta"]["raw_payload"]);
    assert!(meta["token"] == "*".repeat(token_outer.len()));
    let body = nested(&public[3]["payload"]["raw_payload"]);
    assert!(body["pem"] == "*".repeat(pem_outer.len()));
    let raw = nested(&public[3]["parts"][0]["arguments"]);
    assert!(raw["quoted"] == format!("\"{}\"", "*".repeat(pem_outer.len())));

    for page in [&seat, &owner] {
        let messages = &page["messages"];
        for (index, expected) in [&cmd_pem, &cmd_token, &cmd_pwd].into_iter().enumerate() {
            assert!(text(&messages[index]["parts"][0]["input"]["cmd"]) == expected);
        }
        let part = &messages[3]["parts"][0];
        assert!(part["input"]["quoted"] == quoted);
        assert!(part["input"]["snippet"] == snippet);
        assert!(part["arguments"] == both);
        let body = &messages[3]["payload"]["raw_payload"];
        assert!(*body == payload);
        assert!(nested(body)["pem"] == pem);
        let meta = &page["metadata"]["session_meta"]["raw_payload"];
        assert!(*meta == metadata);
        assert!(nested(meta)["token"] == token);
    }

    // On-disk bindings must preserve which byte range belongs to each representation.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    enum Kind {
        Raw,
        Decoded,
        OuterDecoded,
        JsonStringDecoded,
        JsonStringOuterDecoded,
    }
    use Kind::{Decoded, OuterDecoded};

    #[derive(Serialize, Deserialize)]
    struct Span {
        pointer: String,
        offset: u64,
        length: u64,
        reference: Id,
        kind: Kind,
    }

    #[derive(Serialize, Deserialize)]
    struct Binding {
        place: Place,
        fields: Vec<Span>,
    }

    let ids: [Id; 4] = std::array::from_fn(|i| {
        serde_json::from_value(owner["messages"][i]["message"].clone()).unwrap()
    });
    let mut messages: [Vec<Span>; 4] = std::array::from_fn(|_| Vec::new());
    let mut meta = Vec::new();
    for (key, row) in sessions.v.stored_rows() {
        if key.table != TABLE_SESSION_BINDING
            || key.key.len() < 70
            || !key.key.starts_with(&sid.to_stored())
        {
            continue;
        }
        let target = match &key.key[33..37] {
            b"meta" => &mut meta,
            b"msg\0" => {
                let id = Id::from_stored(&key.key[37..70]).unwrap();
                let Some(index) = ids.iter().position(|m| *m == id) else {
                    continue;
                };
                &mut messages[index]
            }
            _ => continue,
        };
        target.extend(row.read_in_form::<Binding>().unwrap().fields);
    }
    let single = |spans: &[Span], ptr: &str, kind: Kind, size: usize| {
        let [field] = spans else {
            panic!("expected one binding for {ptr}")
        };
        assert_eq!(field.pointer, ptr);
        assert_eq!(field.kind, kind);
        assert_eq!(field.length, size as u64);
    };
    for (index, value) in [&pem, &token, &password].into_iter().enumerate() {
        single(&messages[index], "/parts/0/input/cmd", Decoded, value.len());
    }
    single(
        &meta,
        "/session_meta/raw_payload",
        OuterDecoded,
        token_outer.len(),
    );

    for (pointer, expected, lengths) in [
        ("/parts/0/input/quoted", Decoded, vec![pem.len()]),
        ("/parts/0/input/snippet", Decoded, vec![token.len()]),
        ("/payload/raw_payload", OuterDecoded, vec![pem_outer.len()]),
        (
            "/parts/0/arguments",
            OuterDecoded,
            vec![pem_outer.len(), token_outer.len()],
        ),
    ] {
        let mut found: Vec<_> = messages[3]
            .iter()
            .filter(|s| s.pointer == pointer)
            .map(|s| (s.kind, s.length))
            .collect();
        let mut wanted: Vec<_> = lengths.into_iter().map(|n| (expected, n as u64)).collect();
        found.sort_by_key(|pair| pair.1);
        wanted.sort_by_key(|pair| pair.1);
        assert_eq!(found, wanted, "{pointer}");
    }
    no_cleartext(
        &mut sessions.v,
        &[
            &pem,
            &pem_outer,
            &token,
            &token_outer,
            &password,
            &pwd_outer,
        ],
    );
}
