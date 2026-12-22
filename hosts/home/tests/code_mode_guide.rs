//! The Code Mode guide at a live seat door (row code-mode-guide-at-the-start-and-in-verbs). A guide that teaches a
//! false thing is worse than none, so what it says is proved here: its example is cut out of the text as `help` gives
//! it and run as it stands, and each claim has a program that shows it. A keyframe start shows the guide to a seat that
//! may run programs; every other start stands as it was, byte for byte. The only clients are the two a harness has:
//! `oneiron --as <key> hook` and `oneiron --as <key> mcp`.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::hook::stream::StartReceipt;
use host_node::{code_mode_guide, forms::Forms, hook, program::fenced_runner_with_forms};
use pack_code_mode::{keys, verbs};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Once Code Mode is in force the person may run programs at one place and not at the other.
const HOME: &str = "home";
const DESK: &str = "desk";

const LIST_VERBS: &str = "pack.list_verbs";
/// The text of the page that a start names by its read alone.
const RULES: &str = "Ask before you cut a tree.";
/// The guide's line on short IDs, word for word as the row gives it.
const SHORT_IDS: &str = "Vault IDs like pr12 (person) and tn17 (turn) work wherever an ID is asked for here; full IDs still work. Use the issuing vault.";

fn place(label: &str) -> Place {
    Place::whole_world(Id::of(Purpose::new("code.mode.guide"), &[label.as_bytes()]))
}

/// The guide as a start prints it: whole lines.
fn guide() -> String {
    let lines = code_mode_guide::lines().iter();
    lines.map(|line| format!("{line}\n")).collect()
}

/// One test of this file at a time: a JavaScript load proves the Python fence in a child process, which for a moment
/// holds a copy of this process's descriptors, the keystore lock of another test's vault among them.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A vault with a person let in who works at both places, each with a room, a plan of theirs and a page of rules.
struct Fixture {
    v: Vault,
    person: PersonId,
    owner: PersonId,
    key: PathBuf,
    rooms: BTreeMap<&'static str, String>,
}

impl Fixture {
    fn new(board: bool) -> Fixture {
        let build = Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            )
            .with_pack(pack_code_mode::declaration(), pack_code_mode::body());
        let mut v = Vault::open(build);
        v.install(&pack_notes::declaration());
        v.install(&pack_talk::declaration());
        if board {
            v.install(&pack_context_board::declaration());
        }
        v.never_ask_for_reversible_work();
        let home = place(HOME);
        let invite = people::InviteArgs {
            kind: PersonKind::Human,
            label: "Guided".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: people::Invited = v.owner(people::INVITE, &invite, home);
        let person = invited.person;
        let accept = people::InvitationArgs {
            invitation: invited.invitation,
        };
        let accepted = v.owner_answer(people::ACCEPT, &accept, home);
        proofs_host::done(accepted, &people::ACCEPT);
        let key = v.machine.folder().join("seat-key");
        let vault = v.host().gate().open_report().unwrap().vault;
        let enrol = OwnKey::make(&key).unwrap().enrol_args(vault, person);
        let enrolled = v.owner_answer(people::ENROL_KEY, &enrol, home);
        v.done_or_confirmed(enrolled, &people::ENROL_KEY);
        let owner = v.owner_person();
        let mut fixture = Fixture {
            v,
            person,
            owner,
            key,
            rooms: BTreeMap::new(),
        };
        // No role: a member's would hold the powers of Code Mode too.
        let powers = [
            powers::READ,
            pack_notes::verbs::CREATE,
            pack_notes::verbs::FIND,
            pack_notes::verbs::LIST,
            pack_talk::powers::POST,
            pack_talk::powers::READ,
        ];
        fixture.give(HOME, &powers);
        fixture.give(DESK, &powers);
        let rooms = fixture.serve(|door| {
            let plan = json!({"kind": "plan", "name": "Plan", "level": "vault", "extraction": "allowed",
                "retention": "durable", "archive_after_days": null});
            door.owner(HOME, "notes.kind.register", plan.clone());
            door.owner(DESK, "notes.kind.register", plan);
            let title = json!({"key": "notes.start.charter", "place": "Vault", "value": {"Text": "title"}});
            door.owner(HOME, "setting.set", title);
            let furnish = |at| {
                let room = door.owner(at, "scope.make_room", Value::Null);
                let add = json!({"room": room, "who": person, "history": "Full", "role": null});
                door.owner(at, "scope.add_to_room", add);
                let room = room.as_str().unwrap().to_owned();
                door.note(at, "plan", "Orchard plan", "Prune the quince.", &[]);
                door.note(at, "observation", "Rules", RULES, &[hook::CHARTER_TAG]);
                (at, room)
            };
            BTreeMap::from([HOME, DESK].map(furnish))
        });
        fixture.rooms = rooms;
        fixture
    }

    fn give(&mut self, at: &str, powers: &[Name]) {
        let person = Holder::person(self.person);
        self.v.give(person, None, powers, Reach::At(place(at)));
    }

    /// Code Mode comes into force, and the person may run programs at HOME.
    fn code_mode(&mut self) {
        self.v.reopen();
        self.v.install(&pack_code_mode::declaration());
        self.give(HOME, &[verbs::EXECUTE, verbs::RESUME]);
    }

    fn serve<T>(&mut self, test: impl FnOnce(&Door) -> T) -> T {
        self.v.close();
        let dir = tempfile::tempdir().unwrap();
        let machine = &self.v.machine;
        let build = self.v.build.clone();
        let live = Door {
            owner: dir.path().join("owner"),
            seats: dir.path().join("seats"),
            watch: dir.path().join("watch"),
            key: self.key.clone(),
            rooms: self.rooms.clone(),
            machine,
        };
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut opening = machine.opening();
                opening.compiled = build.compiled;
                opening.bodies = build.bodies;
                opening.forms = vec![
                    pack_notes::forms,
                    pack_talk::forms,
                    pack_context_board::forms,
                    pack_code_mode::forms,
                ];
                let core = core_gate::tables::core_decl().unwrap();
                let forms = Forms::of(&core, &opening.compiled, &opening.forms);
                opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
                proofs_host::open(opening)
                    .serve_with_seats(&live.owner, Some(&live.seats))
                    .unwrap();
            });
            let start = Instant::now();
            while UnixStream::connect(&live.seats).is_err() {
                assert!(!server.is_finished() && start.elapsed() < Duration::from_secs(30));
                thread::sleep(Duration::from_millis(10));
            }
            let _stop = Stop(live.owner.clone());
            test(&live)
        })
    }
}

struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

struct Door<'a> {
    owner: PathBuf,
    seats: PathBuf,
    /// Where a test stands between a hook and the seats' door.
    watch: PathBuf,
    key: PathBuf,
    rooms: BTreeMap<&'static str, String>,
    machine: &'a Machine,
}

/// The person's seat at one place: what their harness runs there.
struct Seat<'a> {
    door: &'a Door<'a>,
    at: &'static str,
}

fn output(verb: &str, mut reply: Value) -> Value {
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].take()
}

impl Door<'_> {
    fn owner(&self, at: &str, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place(at)});
        output(verb, door::ask(&self.owner, "call", &params).unwrap())
    }

    /// Programs run without a reviewer's yes.
    fn no_review(&self) {
        let off =
            json!({"key": keys::OUTSIDE_CODE_REVIEW, "place": "Vault", "value": {"Bool": false}});
        self.owner(HOME, "setting.set", off);
    }

    /// A note the person writes at the place.
    fn note(&self, at: &str, kind: &str, title: &str, text: &str, tags: &[&str]) {
        self.machine.later(1);
        let args = json!({"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "source": "UserStated", "written_from": [], "origin": null, "overrides": {"extraction": null,
            "level": null, "retention": null, "archive_after_days": null}});
        let params = json!({"verb": "notes.create", "args": args, "place": place(at)});
        let key = OwnKey::open(&self.key).unwrap();
        let (reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        output("notes.create", reply);
    }

    fn seat(&self, at: &'static str) -> Seat<'_> {
        Seat { door: self, at }
    }
}

/// What a start printed, and how many of its reads at the door were the listing of verbs.
struct Started {
    text: String,
    listings: usize,
}

impl Seat<'_> {
    fn program(&self, seats: &Path) -> Command {
        let mut program = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        program
            .arg("--as")
            .arg(&self.door.key)
            .env(door::DOOR_VAR, seats)
            .env(hook::PLACE_VAR, json!(place(self.at)).to_string())
            .env(hook::ROOM_VAR, &self.door.rooms[self.at])
            .env_remove(hook::AS_VAR)
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR)
            .env(host_mcp::BUDGET_VAR, "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        program
    }

    fn hook_at(&self, seats: &Path, args: &[&str], event: Value) -> String {
        self.door.machine.later(1);
        let mut hook = self.program(seats);
        let mut hook = hook.arg("hook").args(args).spawn().unwrap();
        writeln!(hook.stdin.take().unwrap(), "{event}").unwrap();
        let said = hook.wait_with_output().unwrap();
        assert!(said.status.success(), "{args:?}");
        String::from_utf8(said.stdout).unwrap()
    }

    /// The start a harness gets for `event`, each of its requests seen on the way; `deaf`: the listing of verbs is
    /// answered with a refusal.
    fn started(&self, args: &[&str], event: Value, deaf: bool) -> Started {
        let path = &self.door.watch;
        let listener = UnixListener::bind(path).unwrap();
        thread::scope(|scope| {
            let watching = scope.spawn(|| {
                let mut listings = 0;
                for caller in listener.incoming() {
                    let mut caller = caller.unwrap();
                    let mut line = String::new();
                    if BufReader::new(&caller).read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let batch = request["params"]["calls"].as_array().into_iter().flatten();
                    let mut calls = batch.chain([&request["params"]]);
                    let lists = calls.any(|call| call["verb"] == LIST_VERBS);
                    listings += usize::from(lists);
                    if lists && deaf {
                        let why = "refused (gate.not_available_here): read unavailable";
                        line = json!({"error": {"code": 1, "message": why}}).to_string() + "\n";
                    } else {
                        let mut real = UnixStream::connect(&self.door.seats).unwrap();
                        real.write_all(line.as_bytes()).unwrap();
                        line.clear();
                        BufReader::new(real).read_line(&mut line).unwrap();
                    }
                    let _ = caller.write_all(line.as_bytes());
                }
                listings
            });
            let text = self.hook_at(path, &[&["start"], args].concat(), event);
            drop(UnixStream::connect(path).unwrap());
            let listings = watching.join().unwrap();
            fs::remove_file(path).unwrap();
            Started { text, listings }
        })
    }

    /// A start of `session`; its words find nothing, so it recalls nothing of the turns before it.
    fn start(&self, session: &str) -> Started {
        let event = json!({"session_id": session, "prompt": "zebra"});
        self.started(&[], event, false)
    }

    /// The first start after the harness compacted the session.
    fn compacted(&self, session: &str) -> Started {
        let event =
            json!({"session_id": session, "hook_event_name": "SessionStart", "source": "compact"});
        self.started(&[], event, false)
    }

    /// Ends the session's turn, whose start printed `text`. Its receipt counts that text whole.
    fn end(&self, session: &str, text: &str) -> StartReceipt {
        let turn = self.ended(session);
        let path = self.door.key.join(format!("start-receipts/{turn}.json"));
        let receipt: StartReceipt = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(receipt.bytes, text.len());
        assert_eq!(receipt.blake3, hex::encode(&file_hash(text.as_bytes())));
        receipt
    }

    fn ended(&self, session: &str) -> String {
        let event = json!({"session_id": session, "said": "done"});
        let kept = self.hook_at(&self.door.seats, &["end"], event);
        assert!(kept.starts_with("kept turn "), "{kept}");
        kept.split_whitespace().nth(2).unwrap().into()
    }

    fn mcp(&self, flags: &[&str]) -> Client {
        let mut server = self.program(&self.door.seats);
        let mut child = server.arg("mcp").args(flags).spawn().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            reader,
            id: 0,
        }
    }
}

struct Client {
    child: Child,
    reader: BufReader<ChildStdout>,
    id: u32,
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

impl Client {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let message = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).expect("an MCP reply");
        assert_eq!(reply["id"], self.id);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].take()
    }

    fn setup(&mut self) -> String {
        let answer = self.rpc("initialize", json!({}));
        answer["instructions"].as_str().unwrap().into()
    }

    /// The description of each tool listed.
    fn tools(&mut self) -> BTreeMap<String, String> {
        let answer = self.rpc("tools/list", json!({}));
        let tools = answer["tools"].as_array().unwrap().iter();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        tools
            .map(|tool| (text(&tool["name"]), text(&tool["description"])))
            .collect()
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name": tool, "arguments": args}))
    }

    fn help(&mut self, asked: Value) -> String {
        let reply = self.call("help", asked);
        assert_eq!(reply["isError"], false, "{reply}");
        reply["content"][0]["text"].as_str().unwrap().into()
    }

    /// A run of `code` by the real `execute`, given nothing but its code: the run as it ended.
    fn run(&mut self, code: &str) -> Value {
        let mut reply = self.call("execute", json!({"code": code}));
        assert_eq!(reply["isError"], false, "{code}: {reply}");
        output(code, json!({"result": reply["structuredContent"].take()}))
    }

    /// The reply of a program that finished.
    fn finished(&mut self, code: &str) -> String {
        let run = self.run(code);
        assert_eq!(run["state"], "Finished", "{code}: {run}");
        run["output"].as_str().unwrap().into()
    }
}

/// The guide's own example: the lines between its fences, as the text holds them.
fn example(text: &str) -> &str {
    let (_, rest) = text.split_once("\n```js\n").expect("the example's fence");
    let (code, _) = rest.split_once("\n```\n").expect("the end of the fence");
    assert_eq!(code.lines().count(), 3, "{code}");
    code
}

#[test]
fn a_keyframe_start_shows_the_guide_to_a_seat_that_may_run_programs_and_no_other_start_changes() {
    let _one = one_at_a_time();
    assert!(guide().len() <= 1_500, "{}", guide().len());
    let mut f = Fixture::new(true);
    let before = f.serve(|door| {
        BTreeMap::from([HOME, DESK].map(|at| {
            let start = door.seat(at).start("before");
            assert!(start.text.contains("Orchard plan"), "{}", start.text);
            assert_eq!(start.listings, 0, "no Code Mode, no read more");
            door.seat(at).end("before", &start.text);
            (at, start.text)
        }))
    });
    assert!(before.values().all(|text| !text.contains("Code Mode")));
    f.code_mode();
    f.serve(|door| {
        // At DESK the person may run no program: the start is the one it was before Code Mode was there.
        let desk = door.seat(DESK);
        let start = desk.start("one");
        assert_eq!(start.text, before[DESK]);
        assert_eq!(desk.end("one", &start.text).frame, "keyframe");
        assert_eq!(desk.start("one").listings, 0, "a delta asks for no listing");
        desk.ended("one");
        assert!(!desk.mcp(&["--start-at-door"]).setup().contains(&guide()));

        // At HOME a session's first start is that start and the guide, one block more.
        let home = door.seat(HOME);
        let whole = |start: &Started| {
            assert_eq!(start.text.matches(&guide()).count(), 1, "{}", start.text);
            assert_eq!(start.text.replace(&guide(), ""), before[HOME]);
            assert_eq!(start.listings, 1);
        };
        let first = home.start("one");
        whole(&first);
        let receipt = home.end("one", &first.text);
        assert_eq!((receipt.frame.as_str(), receipt.sequence), ("keyframe", 1));
        assert!(receipt.state.contains(&"guide:codemode".to_owned()));
        assert!(receipt.recovery.is_empty());

        // The next is a delta: no guide, and no listing asked for.
        let next = home.start("one");
        assert!(!next.text.contains("Code Mode"), "{}", next.text);
        assert_eq!(next.listings, 0);
        let receipt = home.end("one", &next.text);
        assert_eq!((receipt.frame.as_str(), receipt.sequence), ("delta", 2));
        assert!(!receipt.state.contains(&"guide:codemode".to_owned()));

        // The first after a compaction is a keyframe again, and the one after that a delta.
        let again = home.compacted("one");
        whole(&again);
        assert_eq!(home.end("one", &again.text).frame, "keyframe");
        let next = home.start("one");
        assert!(!next.text.contains("Code Mode") && next.listings == 0);
        assert_eq!(home.end("one", &next.text).frame, "delta");

        // With no hook the door gives the same start: in the instructions, then in the first reply.
        let mut client = home.mcp(&["--start-at-door"]);
        let setup = client.setup();
        let (_, start) = setup.split_once("THE START AT THE DOOR").unwrap();
        assert!(start.contains(&guide()), "{start}");
        let reply = client.call("notes.list", json!({}));
        let texts = reply["content"].as_array().unwrap().iter();
        let given = texts.filter(|part| part["text"].as_str().unwrap().contains(&guide()));
        assert_eq!(given.count(), 1, "{reply}");
        drop(client);
        let reply = home.mcp(&[]).call("notes.list", json!({}));
        assert!(reply["content"].to_string().contains("Code Mode: "));

        // A listing that does not come takes nothing from the start.
        let event = json!({"session_id": "deaf", "prompt": "zebra"});
        let deaf = home.started(&[], event, true);
        assert_eq!((deaf.text, deaf.listings), (before[HOME].clone(), 1));
        home.ended("deaf");

        // A block like any other: one that does not fit is named by the call that reads it.
        let bytes = json!({"key": "board.start.bytes", "place": "Vault", "value": {"Int": 900}});
        door.owner(HOME, "setting.set", bytes);
        let tight = home.start("tight");
        assert!(tight.text.len() <= 900 && !tight.text.contains("Code Mode"));
        assert!(tight.text.lines().any(|line| line == "help {}"));
        assert_eq!(home.end("tight", &tight.text).recovery, ["guide:codemode"]);
    });
}

/// With no Board there are no frames and no receipt; a session still has a first start, and a first after a compaction.
#[test]
fn without_a_board_the_first_start_of_a_session_shows_the_guide_and_the_next_does_not() {
    let _one = one_at_a_time();
    let mut f = Fixture::new(false);
    let before = f.serve(|door| {
        BTreeMap::from([HOME, DESK].map(|at| {
            let start = door.seat(at).start("before");
            assert!(start.text.contains(" (2 lines):\n"), "{}", start.text);
            assert_eq!(start.listings, 0);
            door.seat(at).ended("before");
            (at, start.text)
        }))
    });
    f.code_mode();
    f.serve(|door| {
        let desk = door.seat(DESK);
        for listings in [1, 0] {
            let start = desk.start("one");
            assert_eq!(
                (start.text, start.listings),
                (before[DESK].clone(), listings)
            );
            desk.ended("one");
        }
        // The recall's head stays the first line and counts every line below it.
        let home = door.seat(HOME);
        let count = format!(" ({} lines):\n", 2 + guide().lines().count());
        let guided = before[HOME].replace(" (2 lines):\n", &(count + &guide()));
        let first = home.start("one");
        assert_eq!((first.text, first.listings), (guided.clone(), 1));
        home.ended("one");
        let next = home.start("one");
        assert_eq!((next.text, next.listings), (before[HOME].clone(), 0));
        home.ended("one");
        let again = home.compacted("one");
        assert_eq!((again.text, again.listings), (guided, 1));
        home.ended("one");
        let next = home.start("one");
        assert_eq!((next.text, next.listings), (before[HOME].clone(), 0));
        home.ended("one");
        let setup = home.mcp(&["--start-at-door"]).setup();
        let (_, start) = setup.split_once("THE START AT THE DOOR").unwrap();
        assert!(start.contains(&guide()), "{start}");
    });
}

#[test]
fn help_gives_the_guide_first_and_execute_carries_its_opening() {
    let _one = one_at_a_time();
    let mut f = Fixture::new(false);
    f.code_mode();
    f.serve(|door| {
        let mut home = door.seat(HOME).mcp(&[]);
        let help = home.help(json!({}));
        let view = help.strip_prefix(&guide()).expect("the guide first");
        assert!(view.contains("Granted verbs:\n") && view.contains("\nnotes.create\n"));
        assert!(help.lines().any(|line| line == SHORT_IDS), "{help}");
        assert_eq!(help, home.help(json!({"path": null, "search": " "})));
        assert!(
            home.setup().ends_with(&help),
            "one text at the start and here"
        );
        let tools = home.tools();
        assert!(tools["help"].starts_with("Read this first"));
        let (opening, _) = help.split_once("\n```\n").unwrap();
        assert!(tools["execute"].starts_with(opening), "{tools:?}");
        assert!(tools["execute"].contains(example(&help)));

        // Where no program may run there is nothing to teach.
        let mut desk = door.seat(DESK).mcp(&[]);
        assert!(!desk.setup().contains(example(&help)));
        assert_eq!(desk.tools().into_keys().collect::<Vec<_>>(), ["reply_more"]);
    });
}

#[test]
fn what_the_guide_says_is_so() {
    let _one = one_at_a_time();
    let mut f = Fixture::new(true);
    f.code_mode();
    let owner = f.owner;
    f.serve(|door| {
        door.no_review();
        let start = door.seat(HOME).start("reads");
        door.seat(HOME).ended("reads");
        let mut home = door.seat(HOME).mcp(&[]);
        let help = home.help(json!({}));

        // Its own example, as it stands: the plan of the place, its fields picked.
        let code = example(&help);
        let picked: Value = serde_json::from_str(&home.finished(code)).unwrap();
        assert_eq!(picked[0]["title"], "Orchard plan", "{picked}");
        assert!(start.text.contains(picked[0]["id"].as_str().unwrap()));

        // JavaScript or TypeScript.
        assert_eq!(home.finished("const n: number = 41; finish(String(n + 1));"), "42");
        let script = json!({"code": "finish(String(41 + 1));", "language": "javascript"});
        let reply = home.call("execute", script);
        assert_eq!(reply["structuredContent"]["output"]["output"], "42", "{reply}");

        // A verb is an async function by its dotted name.
        let verb = r#"const called = notes.find({ words: "plan" });
            const promised = typeof called.then;
            finish(`${typeof notes.find} ${promised} ${(await called).length}`);"#;
        assert_eq!(home.finished(verb), "function function 1");

        // Without `finish` the output is empty; at the top `return` is no way to give one.
        let (unfinished, last) = code.rsplit_once('\n').unwrap();
        assert!(last.starts_with("finish("), "{code}");
        assert_eq!(home.finished(unfinished), "");
        let returned = home.call("execute", json!({"code": format!("{unfinished}\nreturn picked;")}));
        assert_eq!(returned["isError"], true, "{returned}");
        let word = &returned["structuredContent"]["error"]["data"]["word"];
        assert_eq!(word, "codemode.script_refused");

        // A refused call throws `Denied` with its word and message; not caught, the run fails.
        let unknown = format!("memory.read_document_at({{ document: {{ entity: \"{}\" }} }})", "01".repeat(33));
        let archive = format!(r#"globalThis.__callVerb("notes.archive", {{ note: "{}" }})"#, "01".repeat(33));
        for (call, word) in [(unknown, "memory.not_shown"), (archive, "grant.missing_power")] {
            let caught = format!(
                "try {{ await {call}; }} catch (e) {{ finish(`${{e instanceof Denied}} ${{e.word}} ${{e.message}}`); }}"
            );
            let said = home.finished(&caught);
            assert!(said.starts_with(&format!("true {word} {word}")), "{said}");
            let run = home.run(&format!("await {call}; finish(\"not reached\");"));
            assert!(run["state"]["Failed"].is_object(), "{run}");
            let output = run["output"].as_str().expect("the failure text");
            assert!(output.starts_with(&format!("Denied: {word}")), "{run}");
            assert!(!output.contains("not reached"), "{run}");
        }

        // A call as the start prints it is a call in a program, its arguments as they stand.
        let printed = start.text.lines().find_map(|line| Some(line.split_once("\"Rules\"")?.1));
        let (_, printed) = printed.unwrap().split_once("Z: ").unwrap();
        let (verb, args) = printed.split_once(' ').unwrap();
        let read = format!("const read = await {verb}({args}); finish(read.text);");
        assert_eq!(home.finished(&read), RULES);

        // The calls of `help` it names, as it writes them.
        let named = help.lines().find(|line| line.starts_with("`help` lists")).unwrap();
        let mut asked = named.split("`help ").skip(1).map(|call| {
            let (args, _) = call.split_once('`').unwrap();
            serde_json::from_str::<Value>(args).unwrap()
        });
        let one = asked.next().unwrap();
        assert_eq!(one["path"], "notes.find");
        assert!(home.help(one).contains("\"words\""));
        let some = asked.next().unwrap();
        assert_eq!(some["search"], "note");
        let found = home.help(some);
        assert!(found.contains("\nnotes.find") && found.contains("\nnotes.create"), "{found}");
        assert!(asked.next().is_none());

        // Several calls in one program: it reads, decides, writes and reads again.
        let create = r#"notes.create({ kind: "observation", title: "Medlar", text: "The medlar is late.",
            tags: [], about: [], source: "UserStated", written_from: [], origin: null,
            overrides: { extraction: null, level: null, retention: null, archive_after_days: null } })"#;
        let several = format!(
            r#"const known = await notes.find({{ words: "medlar" }});
            if (known.length === 0) await {create};
            const now = await notes.list({{}});
            finish(`${{known.length}} ${{now.filter((note) => note.title === "Medlar").length}}`);"#
        );
        let run = home.run(&several);
        assert_eq!((&run["output"], &run["calls"]), (&json!("0 1"), &json!(3)), "{run}");

        // A held call throws `Held`; not caught, the run ends there.
        let id = Id::of(Purpose::new("code.mode.guide"), &[b"notes ask first"]);
        let asks = json!({"Put": {"id": id, "about": {"Effect": "notes.rows"}, "at": "Vault", "whom": "Everyone",
            "mode": "AlwaysAsk", "author": {"PolicyHolder": owner}}});
        door.owner(HOME, "checkin.write_mode_row", asks);
        let caught = format!(
            "try {{ await {create}; }} catch (e) {{ finish(`${{e instanceof Held}} ${{e instanceof Denied}}`); }}"
        );
        assert_eq!(home.finished(&caught), "true false");
        let run = home.run(&format!("await {create}; finish(\"not reached\");"));
        assert!(run["state"]["EndedOnHeld"].is_object() && run["output"] == "", "{run}");
    });
}
