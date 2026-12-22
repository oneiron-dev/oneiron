//! First starts on real vaults. The serial control sends each item through `call`.
use core_gate::core_body::{part_a::memory::*, part_b::people};
use core_gate::{CallId, Receipt};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::{
    document::{DocumentId, Version},
    memory::{EntityId, Source},
    scope::Place,
    store::View,
};
use host_home as _;
use pack_notes::{
    forms::{CreateArgs, Created},
    verbs,
};
use proofs_host::{Build, Machine, Vault, decode, done};
use serde_json::{Value, json};

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("briefing.test"), &[label]))
}
fn home() -> Place {
    place(b"company")
}
fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
}
fn setup(v: &mut Vault) {
    v.install(&pack_notes::declaration());
    v.never_ask_for_reversible_work();
}
fn note(kind: &str, title: &str, tags: &[&str]) -> Value {
    json!({"kind":kind,"title":title,"text":format!("content of {title}"),
 "tags":tags,"about":[],"source":"UserStated","written_from":[],"origin":null,
 "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}})
}
fn create(v: &mut Vault, args: Value) -> Created {
    v.owner(
        verbs::CREATE,
        &serde_json::from_value::<CreateArgs>(args).unwrap(),
        home(),
    )
}
fn document(entity: EntityId, at: Option<Version>) -> DocumentReadForm {
    DocumentReadForm {
        document: DocumentId::head(entity),
        at,
        slice: Slice::default(),
    }
}
fn splice(v: &mut Vault, entity: EntityId, text: &str) -> DocumentEdited {
    let splice = DocumentEditForm::splice(entity, 0, 0, text.into(), Source::UserStated, vec![]);
    let frame = core_pack_api::ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&splice).unwrap(),
        ..Default::default()
    };
    decode(&done(v.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT).0)
}
fn receipts(m: &Machine, after: u64) -> Vec<Receipt> {
    let store = m.closed_store();
    let snapshot = store.snapshot();
    store
        .feed_since(after)
        .into_iter()
        .filter(|e| e.kind == core_gate::kinds::KIND_RECEIPT)
        .map(|e| snapshot.get(&e.key).unwrap().read_in_form().unwrap())
        .collect()
}

use host_node::{
    door::{self, OwnKey},
    hook,
};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Fixture {
    machine: Machine,
    seat: PathBuf,
    other: PathBuf,
    socket: PathBuf,
    person: Value,
    room: Value,
}
fn table() -> Place {
    place(b"table")
}
fn forward(socket: &Path, method: &str, p: &Value) -> Value {
    door::ask(socket, method, p).unwrap()
}
struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}
impl Fixture {
    fn new() -> Self {
        let mut v = Vault::open(build());
        setup(&mut v);
        v.install(&pack_talk::declaration());
        v.install(&pack_tasks::declaration());
        let person = v.owner_person();
        let invite = people::InviteArgs {
            kind: core_pack_api::decls::people::PersonKind::Human,
            label: "Sam".into(),
            lasts: 86400000,
            by_link: false,
            asks_account: false,
        };
        let invited: people::Invited = v.owner(people::INVITE, &invite, home());
        let other_person = invited.person;
        let input = people::InvitationArgs {
            invitation: invited.invitation,
        };
        done(
            v.owner_answer(people::ACCEPT, &input, home()),
            &people::ACCEPT,
        );
        v.give(
            Holder::person(other_person),
            Some(core_pack_api::decls::grant::roles::MEMBER),
            &[],
            Reach::At(home()),
        );
        let seat = v.machine.folder().join("seat");
        let other = v.machine.folder().join("other");
        let vault = v.host().gate().open_report().unwrap().vault;
        for (folder, who) in [(&seat, person), (&other, other_person)] {
            let args = OwnKey::make(folder).unwrap().enrol_args(vault, who);
            let answer = v.owner_answer(people::ENROL_KEY, &args, home());
            v.done_or_confirmed(answer, &people::ENROL_KEY);
        }
        v.close();
        let socket = v.machine.folder().join("serve");
        let mut f = Self {
            machine: v.machine,
            seat,
            other,
            socket,
            person: json!(person),
            room: Value::Null,
        };
        f.room = f.serve(|| {
            for kind in ["plan", "decision", "result", "memory"] {
                f.call(
                    "notes.kind.register",
                    json!({"kind":kind,"name":kind,"level":"vault",
 "extraction":"allowed","retention":"durable","archive_after_days":null}),
                );
            }
            let room = f.call("scope.make_room", Value::Null);
            f.call(
                "scope.add_to_room",
                json!({"room":room,"who":other_person,"history":"Full","role":null}),
            );
            room
        });
        f
    }
    fn serve<T>(&self, run: impl FnOnce() -> T) -> T {
        thread::scope(|s| {
            let server = s.spawn(|| {
                let mut opening = self.machine.opening();
                let b = build();
                opening.compiled = b.compiled;
                opening.bodies = b.bodies;
                opening.forms = vec![pack_notes::forms, pack_talk::forms, pack_tasks::forms];
                proofs_host::open(opening).serve(&self.socket).unwrap();
            });
            let at = Instant::now();
            while UnixStream::connect(&self.socket).is_err() {
                assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
                thread::yield_now();
            }
            let _stop = Stop(&self.socket);
            run()
        })
    }
    fn call(&self, verb: &str, args: Value) -> Value {
        self.at(home(), verb, args)
    }
    fn at(&self, place: Place, verb: &str, args: Value) -> Value {
        let reply = forward(
            &self.socket,
            "call",
            &json!({"verb":verb,"args":args,"place":place}),
        );
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }
    fn other(&self, verb: &str, args: Value) {
        let key = OwnKey::open(&self.other).unwrap();
        let params = json!({"verb":verb,"place":home(),"args":args});
        let (answer, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
    }
    fn page(&self) -> Value {
        let ask = json!({"call":"check-head","verb":"talk.read.room","place":home(),
 "args":{"room":self.room,"after":null,"rows":64,"order":"NewestFirst"}});
        let reply = forward(&self.socket, "call", &ask);
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].clone()
    }
    fn post(&self, words: &str, addressed: bool) {
        let head = self.page()["head"].clone();
        let to = if addressed {
            json!([{"Person":self.person}])
        } else {
            json!([])
        };
        let args = json!({"placing":{"room":self.room,"thread":null,"head":head,"answers":null,
 "addressed":to,"once_for":null,"continues":null,"regenerates":null,"started_session":null},
 "parts":[{"text":words,"quote":null}],"end":"Complete"});
        if addressed {
            self.other("talk.turn.post", args);
        } else {
            self.call("talk.turn.post", args);
        }
    }
    fn starts(&self) -> Vec<String> {
        self.page()["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["messages"][0]["text"].as_str())
            .filter(|text| text.starts_with(hook::OPENED))
            .map(String::from)
            .collect()
    }
    fn program(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        c.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.seat)
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env(hook::PLACE_VAR, json!(home()).to_string())
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR);
        c
    }
    fn start(&self, session: &str, query: &str) -> Command {
        let mut c = self.program();
        c.args([
            "hook",
            "start",
            "--session",
            session,
            "--query",
            query,
            "--count",
            "4",
        ]);
        c
    }
}

fn stdout(output: Output) -> String {
    assert!(output.status.success());
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

// A transport adapter, not a mock Gate: in the control run each item goes
// to the real single-call door. Use the same call names for the challenges
// and calls on both runs, so even the complete receipts can be compared.
#[derive(Default)]
struct Walk {
    names: std::collections::BTreeMap<String, String>,
    replies: Vec<Value>,
    serial: bool,
    race: bool,
    refuse_one: bool,
}
impl Walk {
    fn name(&mut self, field: &mut Value) {
        if let Some(s) = field.as_str() {
            let next = format!("walk-{}", self.names.len());
            *field = json!(self.names.entry(s.to_string()).or_insert(next));
        }
    }
    fn ask(&mut self, f: &Fixture, method: &str, p: &mut Value) -> Value {
        let socket = &f.socket;
        if let Some(call) = p.get_mut("call") {
            self.name(call);
        }
        if method == "challenge" {
            for name in p["calls"].as_array_mut().into_iter().flatten() {
                self.name(name);
            }
        }
        if method != "calls" {
            let reply = forward(socket, method, p);
            if method == "call" {
                self.replies.push(reply.clone());
            }
            return reply;
        }
        let calls = p["calls"].as_array_mut().unwrap();
        if self.refuse_one {
            let decision = calls
                .iter()
                .position(|item| item["args"]["kind"] == "decision")
                .unwrap();
            calls[decision]["as"] = calls[0]["as"].clone();
            self.refuse_one = false;
        }
        for item in &mut *calls {
            self.name(&mut item["call"]);
            if self.race && item["verb"] == "talk.turn.post" {
                self.race = false;
                f.post("competing head", false);
            }
        }
        let mut reply = if self.serial {
            let items: Vec<_> = calls
                .iter()
                .map(|item| {
                    let mut answer = forward(socket, "call", item);
                    answer
                        .as_object_mut()
                        .unwrap()
                        .retain(|k, _| k == "result" || k == "error");
                    answer
                })
                .collect();
            let mut result = json!({"answers":items});
            if let Some(a) = p.get("arrived") {
                let sent = forward(socket, "arrived", a);
                result["arrived"] = json!({"result":sent["result"]});
            }
            json!({"result":result})
        } else {
            forward(socket, method, p)
        };
        self.replies.extend(
            reply["result"]["answers"]
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
        reply["jsonrpc"] = json!("2.0");
        reply["id"] = json!(1);
        reply
    }
    fn start(&mut self, f: &Fixture, table_session: bool) -> String {
        let path = f.machine.folder().join("adapter");
        let listener = UnixListener::bind(&path).unwrap();
        let mut start = f.start("new", "tie");
        if table_session {
            start.env(hook::TABLE_VAR, json!(table()).to_string());
        }
        thread::scope(|scope| {
            let client = scope.spawn(|| {
                let out = start.env(door::DOOR_VAR, &path).output().unwrap();
                UnixStream::connect(&path).unwrap();
                stdout(out)
            });
            for conn in listener.incoming() {
                let mut conn = conn.unwrap();
                let mut line = String::new();
                if BufReader::new(&conn).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let mut msg: Value = serde_json::from_str(&line).unwrap();
                let method = msg["method"].as_str().unwrap().to_owned();
                let answer = self.ask(f, &method, &mut msg["params"]);
                writeln!(conn, "{answer}").unwrap();
            }
            fs::remove_file(&path).unwrap();
            client.join().unwrap()
        })
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    fs::set_permissions(to, fs::metadata(from).unwrap().permissions()).unwrap();
    for item in fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        let dest = to.join(item.file_name());
        if item.file_type().unwrap().is_dir() {
            copy(&item.path(), &dest);
        } else if item.file_type().unwrap().is_file() {
            fs::copy(item.path(), dest).unwrap();
        }
    }
}

// `serve` ticks between lines. ST-8 can prune any prefix (even the whole
// feed) at a tick. Inspect the permanent receipts, including their lines,
// and independently check the commit order of the feed suffix. The direct
// Gate test above has no pruning and checks the whole feed in commit order.
use core_gate::ReceiptId;
use std::collections::{BTreeMap, BTreeSet};
struct Audit {
    before: u64,
    existing: BTreeSet<ReceiptId>,
}
impl Audit {
    fn start(m: &Machine) -> Self {
        let store = m.closed_store();
        let view = store.snapshot();
        Self {
            before: view.seq(),
            existing: core_gate::commit::every_receipt(&view)
                .into_iter()
                .map(|r| r.id)
                .collect(),
        }
    }
    fn logged(self, m: &Machine, returned: Vec<ReceiptId>) -> Vec<Receipt> {
        let store = m.closed_store();
        let view = store.snapshot();
        let mut kept: BTreeMap<_, _> = core_gate::commit::every_receipt(&view)
            .into_iter()
            .filter(|r| {
                !self.existing.contains(&r.id)
                    && !matches!(r.verb.as_str(), "gate.tick" | "gate.hear")
            })
            .map(|r| (r.id, r))
            .collect();
        let feed = store
            .feed_since(self.before)
            .into_iter()
            .filter(|e| e.kind == core_gate::kinds::KIND_RECEIPT)
            .map(|e| {
                view.get(&e.key)
                    .unwrap()
                    .read_in_form::<Receipt>()
                    .unwrap()
                    .id
            })
            .filter(|id| kept.contains_key(id))
            .collect::<Vec<_>>();
        let pruned = store.feed_pruned_through().saturating_sub(self.before);
        assert!(returned.len().abs_diff(feed.len()) as u64 <= pruned);
        assert!(
            returned.ends_with(&feed),
            "returned {returned:?}, recorded {feed:?}"
        );
        let ordered = returned.iter().map(|id| kept.remove(id).unwrap()).collect();
        assert!(kept.is_empty(), "unaccounted receipts: {kept:?}");
        ordered
    }
}

#[test]
fn same_state_same_lists_scores_text_opening_and_every_receipt() {
    let f = Fixture::new();
    let id = f.serve(|| {
        f.call("notes.create", note("decision", "old decision", &[]));
        f.call("notes.create", note("result", "old result", &[]));
        f.call("notes.create", note("plan", "carried from yesterday", &[]));
        f.machine.later(10);
        f.post(
            &format!("{}: 0 lines\nsession: prior\nasked: before", hook::OPENED),
            false,
        );
        // Exactly at the opening, and after it: both belong to this turn.
        for kind in ["decision", "result"] {
            f.call("notes.create", note(kind, &format!("boundary {kind}"), &[]));
        }
        f.machine.later(10);
        for kind in ["decision", "result"] {
            f.call("notes.create", note(kind, &format!("new {kind}"), &[]));
        }
        let plan = f.call("notes.create", note("plan", "north", &["charter"]));
        f.at(
            table(),
            "notes.create",
            note("observation", "table direction", &["direction"]),
        );
        f.call("notes.create", note("memory", "carried index", &[]));
        f.machine.later(10);
        for title in ["tie alpha", "tie bravo", "unrelated noise"] {
            f.call("notes.create", note("observation", title, &[]));
        }
        let mut hidden = note("observation", "tie private", &[]);
        hidden["overrides"]["level"] = json!("writer_only");
        f.other("notes.create", hidden);
        plan["note"].clone()
    });
    let dir = tempfile::tempdir().unwrap();
    let root = f.machine.folder();
    copy(root, dir.path());
    let run = |serial| {
        let mut walk = Walk {
            serial,
            ..Walk::default()
        };
        let audit = Audit::start(&f.machine);
        let shown = f.serve(|| walk.start(&f, true));
        let returned = walk
            .replies
            .iter()
            .map(|r| serde_json::from_value(r["result"]["receipt"]["id"].clone()).unwrap())
            .collect();
        let kept = audit.logged(&f.machine, returned);
        let starts = f.serve(|| f.starts());
        (shown, starts, walk.replies, kept)
    };
    let control = run(true);
    fs::remove_dir_all(root).unwrap();
    copy(dir.path(), root);
    let actual = run(false);
    assert_eq!(control, actual);
    let (shown, opened, replies, _) = actual;
    assert!(!shown.starts_with("partial: "), "{shown}");
    for text in [
        "north",
        "content of north",
        "table direction",
        "boundary decision",
        "new decision",
        "boundary result",
        "new result",
        "tie alpha",
        "tie bravo",
        id.as_str().unwrap(),
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    for text in ["private", "unrelated noise", "old decision", "old result"] {
        assert!(!shown.contains(text), "{shown}");
    }
    assert!(
        replies
            .iter()
            .any(|r| r["result"]["receipt"]["verb"] == "talk.read.turn")
    );
    let hits = replies[0]["result"]["output"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["score"], hits[1]["score"]);
    assert!(
        shown.find(hits[0]["note"]["title"].as_str().unwrap())
            < shown.find(hits[1]["note"]["title"].as_str().unwrap())
    );
    assert_eq!(opened.len(), 2);
    assert!(opened[0].contains(id.as_str().unwrap()));
    assert!(opened[0].contains(hook::CARRIED_SHOWN), "{opened:?}");
}

#[test]
fn roster_read_is_a_barrier_not_an_empty_turn_or_a_dropped_tail() {
    let f = Fixture::new();
    let audit = Audit::start(&f.machine);
    let replies = f.serve(|| {
        let missing = Id::of(Purpose::new("briefing.test"), &[b"missing"]);
        let key = OwnKey::open(&f.seat).unwrap();
        let names = ["before", "missing", "after"].map(String::from);
        let proofs = door::proofs_as(&f.socket, &key, &names).unwrap();
        let list = json!({"kind":"plan","tag":null,"about":null,"count":16});
        let read = json!({"room":missing,"turn":missing});
        let calls = [
            ("notes.list", &list),
            ("talk.read.turn", &read),
            ("notes.list", &list),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (verb, args))| {
            json!({"call":names[i],"as":proofs[i],
 "verb":verb,"place":home(),"args":args})
            .to_string()
        })
        .collect::<Vec<_>>();
        let replies = door::ask_calls(&f.socket, &calls).unwrap();
        assert_eq!(replies[0]["result"]["answer"], "done");
        assert_eq!(
            replies[1]["error"]["data"]["word"], "talk.not_in_room",
            "{replies:?}"
        );
        assert_eq!(replies[2]["result"]["answer"], "done");
        replies
    });
    let missing = CallId::of(&[b"missing"]);
    let nested = core_gate::commit::every_receipt(&f.machine.closed_store().snapshot())
        .into_iter()
        .find(|r| r.outer == Some(missing))
        .unwrap();
    let id = |v: &Value| serde_json::from_value(v["receipt"]["id"].clone()).unwrap();
    let logged = audit.logged(
        &f.machine,
        vec![
            id(&replies[0]["result"]),
            nested.id,
            id(&replies[1]["error"]["data"]),
            id(&replies[2]["result"]),
        ],
    );
    let verbs = logged
        .iter()
        .map(|r| r.verb.as_str())
        .filter(|v| !v.starts_with("gate."))
        .collect::<Vec<_>>();
    assert_eq!(
        verbs,
        [
            "notes.list",
            "scope.read_roster",
            "talk.read.turn",
            "notes.list"
        ]
    );
}

#[test]
fn cut_before_filter_and_failed_reads_do_not_disclose_or_replace_other_parts() {
    let f = Fixture::new();
    f.serve(|| {
        f.call("notes.create", note("plan", "past the cut", &[]));
        f.machine.later(1);
        for i in 0..16 {
            f.other("notes.create", note("plan", &format!("visible {i}"), &[]));
        }
        f.call("notes.create", note("decision", "under refusal", &[]));
        f.call("notes.create", note("result", "still here", &[]));
        let mut w = Walk {
            refuse_one: true,
            race: true,
            ..Walk::default()
        };
        let shown = w.start(&f, false);
        let plan = &w.replies[1]["result"]["output"];
        assert_eq!(plan.as_array().unwrap().len(), 16);
        assert!(!shown.contains("past the cut"));
        assert!(!shown.contains("under refusal"));
        assert!(
            shown.starts_with("partial: ") && shown.lines().next().unwrap().contains("decision"),
            "{shown}"
        );
        assert!(shown.contains("still here"));
        assert!(!w.race);
        assert!(
            w.replies
                .iter()
                .any(|r| r["error"]["data"]["word"] == "talk.shape_refused")
        );
        assert_eq!(f.starts().len(), 1);
        let stranger = f.machine.folder().join("stranger");
        OwnKey::make(&stranger).unwrap();
        let all = f
            .start("denied", "")
            .env(hook::AS_VAR, stranger)
            .output()
            .unwrap();
        assert!(all.status.success() && all.stdout.is_empty());
        let message = String::from_utf8(all.stderr).unwrap();
        assert_eq!(message.lines().count(), 1);
        assert!(message.contains("oneiron hook:") && !message.contains("still here"));
        assert_eq!(f.starts().len(), 1);
    });
}

fn mcp(f: &Fixture, session: Option<&str>, run: impl FnOnce(&mut dyn FnMut(&str, Value) -> Value)) {
    let mut command = f.program();
    if let Some(id) = session {
        command.env(hook::SESSION_VAR, id);
    }
    let mut server = command
        .args(["mcp", "--reply-budget", "0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut number = 0;
    let mut rpc = |method: &str, params: Value| {
        number += 1;
        let line = json!({"jsonrpc":"2.0","method":method,"id":number,"params":params});
        writeln!(input, "{line}").unwrap();
        let mut raw = String::new();
        output.read_line(&mut raw).unwrap();
        let answer: Value = serde_json::from_str(&raw).unwrap();
        assert!(
            answer["error"].is_null() && answer["result"]["isError"] != true,
            "{answer}"
        );
        answer["result"].clone()
    };
    let init = rpc("initialize", json!({}));
    assert!(!init.to_string().contains("THE START AT THE DOOR"));
    rpc("tools/list", json!({}));
    run(&mut |name, args| {
        rpc("tools/call", json!({"name":name,"arguments":{"args":args}}))["structuredContent"]
            .clone()
    });
    drop(input);
    assert!(server.wait().unwrap().success());
}
