//! Public hooks and MCP against a real door, with a clock we can keep in one second.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const BODY: &str = "Stand under the amber bough.";
const READ: &str = "memory.read_document_at";

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

struct Seat {
    machine: Machine,
    place: Place,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
}

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

fn attached(test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("charter.test"), &[b"grove"]));
    let mut v = Vault::open(build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    v.never_ask_for_reversible_work();
    // Invite without a device key: the CLI seat enrolls its own first key below.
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
    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    v.close();
    let socket = v.machine.folder().join("door");
    let mut f = Seat {
        machine: v.machine,
        place,
        folder,
        socket,
        room: Value::Null,
    };
    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = f.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![pack_notes::forms, pack_talk::forms];
            proofs_host::open(opening).serve(&f.socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&f.socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&f.socket);
        f.owner(
            "notes.kind.register",
            json!({"kind":"plan","name":"Plan","level":"vault",
            "extraction":"allowed","retention":"durable","archive_after_days":null}),
        );
        f.room = f.owner("scope.make_room", Value::Null);
        f.owner(
            "scope.add_to_room",
            json!({"room":f.room,"who":person,"history":"Full","role":null}),
        );
        test(&f);
    });
}

impl Seat {
    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn charter(&self, title: &str, text: &str) -> Value {
        self.machine.later(1);
        self.call("notes.create", plan(title, text, &["charter"]))["note"].clone()
    }

    fn policy(&self, mode: &str) {
        self.owner(
            "setting.set",
            json!({"key":"notes.start.charter","place":"Vault","value":{"Text":mode}}),
        );
    }

    fn turns(&self) -> usize {
        let page = self.call(
            "talk.read.room",
            json!({"room":self.room,"after":null,"rows":null}),
        );
        page["turns"].as_array().unwrap().len()
    }

    fn program(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        cmd.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.folder)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR);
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

    fn end(&self, session: &str) {
        let kept = self.hook(
            &["end"],
            json!({"session_id":session,"asked":"amber","said":"done"}),
        );
        assert!(kept.starts_with("kept turn "), "{kept}");
    }

    fn turn(&self, session: &str) -> String {
        let text = self.hook(&["start"], json!({"session_id":session,"prompt":"amber"}));
        self.end(session);
        text
    }
}

fn plan(title: &str, text: &str, tags: &[&str]) -> Value {
    json!({"kind":"plan","title":title,"text":text,"tags":tags,"about":[],
        "source":"UserStated","written_from":[],"origin":null,
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}})
}

fn reference(start: &str) -> Value {
    assert!(!start.contains(BODY) && !start.contains("  | "), "{start}");
    let mut calls = start
        .lines()
        .filter_map(|l| l.split_once("memory.read_document_at "));
    let (_, args) = calls.next().expect("a runnable reference");
    assert!(calls.next().is_none(), "{start}");
    let args: Value = serde_json::from_str(args).unwrap();
    assert!(!args["at"].is_null());
    args
}

#[test]
fn whole_once_then_an_exact_read_even_after_an_edit_or_replacement() {
    attached(|f| {
        let body = format!("{BODY}\n{}\nLast rule.", "木".repeat(12_000));
        let id = f.charter("Grove\n\"charter\"", &body);
        let first = f.turn("alpha");
        assert_eq!(first.matches(BODY).count(), 1);
        assert!(first.contains(&format!("  | {}\n", body.replace('\n', "\n  | "))));
        let mapped = first
            .lines()
            .find(|l| l.contains("the charter, note "))
            .unwrap();
        let second = f.turn("alpha");
        let args = reference(&second);
        assert_eq!(args["document"]["entity"], id);
        let line = second.lines().find(|l| l.contains(READ)).unwrap();
        assert!(
            line.contains(r#"Grove\n\"charter\""#) && line.contains("1970-01-01"),
            "{line}"
        );
        assert!(mapped.ends_with(&args.to_string()), "{mapped}");
        // Both versions were recorded within one second.
        f.machine.later(1);
        f.call(
            "memory.edit_document",
            json!({"entity":id,"replace":"Revised.","at":null,
            "source":"UserStated","written_from":[]}),
        );
        assert_eq!(f.call(READ, args.clone())["text"], body);
        assert!(f.turn("alpha").contains("  | Revised.\n"));
        let edited = reference(&f.turn("alpha"));
        assert_ne!(edited["at"], args["at"]);
        assert_eq!(f.call(READ, edited)["text"], "Revised.");
        let replacement = f.charter("Grove\n\"charter\"", "Replacement.");
        let next = f.turn("alpha");
        assert!(next.contains("  | Replacement.\n") && !next.contains("Revised."));
        assert_eq!(
            reference(&f.turn("alpha"))["document"]["entity"],
            replacement
        );
    });
}

#[test]
fn compaction_rotates_only_this_session_and_is_not_a_turn() {
    attached(|f| {
        f.charter("Rules", BODY);
        for s in ["ax", "b"] {
            assert!(f.turn(s).contains(BODY));
        }
        reference(&f.turn("ax"));
        let turns = f.turns();
        let file = f.folder.join("start-epochs/6178");
        assert!(!file.exists());
        assert!(f.hook(&["compact"], json!({"session_id":"ax"})).is_empty());
        assert_eq!(f.turns(), turns);
        let generation = fs::read_to_string(&file).unwrap();
        assert_eq!(generation.len(), 64);
        assert!(
            generation
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        reference(&f.turn("b"));
        assert!(f.turn("ax").contains(BODY));
        reference(&f.turn("ax"));
        let event = json!({"session_id":"ax","hook_event_name":"SessionStart","source":"compact"});
        let before = f.turns();
        assert!(f.hook(&["start"], event).contains(BODY));
        assert_eq!(f.turns(), before + 1);
        f.end("ax");
        assert_ne!(generation, fs::read_to_string(file).unwrap());
        reference(&f.hook(
            &["start"],
            json!({"session_id":"ax","hook_event_name":"UserPromptSubmit",
            "source":"compact", "prompt":"SessionStart compact"}),
        ));
        f.end("ax");
        let flags = [
            "start",
            "--session",
            "ax",
            "--query",
            "amber",
            "--cause",
            "compact",
        ];
        assert!(f.hook(&flags, Value::Null).contains(BODY));
        f.end("ax");
        reference(&f.turn("ax"));
    });
}

#[test]
fn title_forgets_full_delivery_and_only_first_reuses_it() {
    attached(|f| {
        f.charter("Rules", BODY);
        assert!(f.turn("a").contains(BODY));
        f.policy("title");
        reference(&f.turn("a"));
        reference(&f.turn("fresh"));
        f.policy("first");
        assert!(f.turn("a").contains(BODY));
        reference(&f.turn("a"));
        f.policy("each");
        assert!(f.turn("a").contains(BODY));
        assert!(f.turn("a").contains(BODY));
        f.policy("TITLE");
        assert!(f.turn("a").contains(BODY));
        assert!(f.turn("a").contains(BODY));
        f.policy("title");
        f.charter("Next", BODY);
        assert!(
            f.hook(&["compact", "--session", "a"], Value::Null)
                .is_empty()
        );
        reference(&f.turn("a"));
        f.policy("first");
        assert!(f.turn("a").contains(BODY));
    });
}

#[test]
fn other_writers_cannot_hide_the_page_or_leak_through_search_or_plans() {
    attached(|f| {
        let foreign = || {
            f.machine.later(1);
            f.owner(
                "notes.create",
                plan("Amber foreign", "Foreign rules", &["charter"]),
            );
        };
        foreign();
        let none = f.turn("no-page");
        assert!(
            !none.contains("foreign") && !none.contains("charter"),
            "{none}"
        );
        f.call("notes.create", plan("Ordinary", "Unrelated plan", &[]));
        f.call(
            "notes.create",
            plan("carried amber", BODY, &["project", "amber", "charter"]),
        );
        for _ in 0..5 {
            foreign();
        }
        let start = f.turn("writer");
        assert_eq!(start.matches(BODY).count(), 1, "{start}");
        assert!(start.contains("Unrelated plan") && !start.contains("foreign"));
        let next = f.turn("writer");
        reference(&next);
        assert_eq!(next.matches("carried amber").count(), 1);
        assert!(
            !next.contains("foreign") && !next.contains("- project "),
            "{next}"
        );
    });
}

#[test]
fn interrupted_stdout_cannot_acknowledge_a_delivery() {
    attached(|f| {
        f.charter("Rules", BODY);
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let failed = f
            .program()
            .args(["hook", "start", "--session", "a", "--query", "amber"])
            .stdout(writer)
            .output()
            .unwrap();
        assert!(!failed.stderr.is_empty());
        assert!(f.turn("a").contains(BODY));
        reference(&f.turn("a"));
        for _ in 0..2 {
            assert!(
                f.hook(&["start", "--query", ""], Value::Null)
                    .contains(BODY)
            );
        }
    });
}

#[test]
fn compact_before_mcp_join_leaves_a_refresh_not_another_opening() {
    attached(|f| {
        f.charter("Rules", BODY);
        assert!(f.turn("conversation").contains(BODY));
        reference(&f.turn("conversation"));
        let turns = f.turns();
        let mut server = f
            .program()
            .args(["mcp", "--start-at-door"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
        let mut input = server.stdin.take().unwrap();
        writeln!(input, "{init}").unwrap();
        let mut reply = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut reply)
            .unwrap();
        assert!(reply.contains(BODY), "{reply}");
        assert_eq!(f.turns(), turns + 1);
        let joined = f.hook(
            &["start", "--cause", "compact"],
            json!({"conversationId":"conversation","prompt":"amber"}),
        );
        assert!(joined.contains(hook::GIVEN_AT_DOOR), "{joined}");
        assert_eq!(f.turns(), turns + 1);
        f.end("conversation");
        drop(input);
        assert!(server.wait().unwrap().success());
        assert_eq!(f.turns(), turns + 1);
        assert!(f.turn("conversation").contains(BODY));
        reference(&f.turn("conversation"));
    });
}
