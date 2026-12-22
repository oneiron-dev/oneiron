//! A scratch vault behind a real seat door. The only client is oneiron --as ... mcp.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::decls::setting::{CompareRule, Value as Setting};
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::{door, forms::Forms, hook, program::fenced_runner_with_forms};
use pack_code_mode::{keys, verbs};
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("mcp.projection"), &[label]))
}

struct Door {
    owner: PathBuf,
    seats: PathBuf,
    key: PathBuf,
}

struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

fn serve(v: &mut Vault, test: impl FnOnce(&Door)) {
    v.close();
    let dir = tempfile::tempdir().unwrap();
    let live = Door {
        owner: dir.path().join("owner"),
        seats: dir.path().join("seats"),
        key: v.machine.folder().join("seat-key"),
    };
    let machine = &v.machine;
    let build = v.build.clone();
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut opening = machine.opening();
            opening.compiled = build.compiled;
            opening.bodies = build.bodies;
            opening.forms = vec![pack_notes::forms, pack_code_mode::forms];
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
        test(&live);
    });
}

impl Door {
    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "args":args, "place":place(b"home")});
        let mut reply = door::ask(&self.owner, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }

    fn mcp(&self, at: Place, flags: &[&str]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_oneiron"))
            .arg("--as")
            .arg(&self.key)
            .arg("mcp")
            .args(flags)
            .env(door::DOOR_VAR, &self.seats)
            .env(hook::PLACE_VAR, json!(at).to_string())
            .env_remove(hook::ROOM_VAR)
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR)
            .env(host_mcp::BUDGET_VAR, "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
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
        let _ = self.child.wait();
    }
}

impl Client {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let msg = json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}").unwrap();
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).expect("MCP reply");
        assert_eq!(reply["id"], self.id);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].take()
    }

    fn setup(&mut self) -> String {
        self.rpc("initialize", json!({}))["instructions"]
            .as_str()
            .unwrap()
            .into()
    }

    fn list(&mut self) -> Vec<Value> {
        let mut list = self.rpc("tools/list", json!({}));
        serde_json::from_value(list["tools"].take()).unwrap()
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))
    }

    fn output(&mut self, name: &str, args: Value) -> Value {
        let mut reply = self.call(name, args);
        assert_eq!(reply["isError"], false, "{name}: {reply}");
        let answer = &mut reply["structuredContent"];
        assert_eq!(answer["answer"], "done", "{answer}");
        answer["output"].take()
    }
}

fn names(tools: &[Value]) -> Vec<&str> {
    tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
}

fn check_projection(door: &Door) {
    let home = place(b"home");
    let mut client = door.mcp(home, &[]);
    let setup = client.setup();
    assert!(setup.contains("codemode.execute\n"), "{setup}");
    let find = setup.lines().find(|l| l.starts_with("notes.find")).unwrap();
    assert!(find.contains("\"words\""), "{find}");
    assert!(!setup.contains("notes.archive"));
    assert!(!setup.contains("codemode.cancel"));
    let tools = client.list();
    assert_eq!(names(&tools), ["execute", "help", "reply_more", "resume"]);
    assert_eq!(tools, client.list());
    assert_eq!(tools[1]["_meta"], json!({"server":true}));
    assert_eq!(tools[2]["_meta"], json!({"server":true}));
    let execute = &tools[0]["inputSchema"];
    let resume = &tools[3]["inputSchema"];
    assert_eq!(resume["required"], json!(["run_ref"]));
    let full = door.mcp(home, &["--full"]).list();
    let all = names(&full);
    assert!(all.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(all.contains(&"notes_find") && all.contains(&"reply_more"));
    assert!(!all.contains(&"notes_archive"));
    let schema = |name| {
        let tool = full.iter().find(|v| v["name"] == name).unwrap();
        &tool["inputSchema"]["properties"]["args"]["properties"]
    };
    for field in ["code", "imports", "source", "framed", "input", "language"] {
        let actual = &execute["properties"][field];
        assert!(actual.is_object(), "{field}: {execute}");
        assert_eq!(actual, &schema("codemode_execute")[field]);
    }
    assert_eq!(
        resume["properties"]["run_ref"],
        schema("codemode_resume")["run"]
    );

    let key = keys::SETUP_DETAIL;
    let setting = door.owner("setting.read", json!(key));
    assert_eq!(setting["value"]["Map"]["notes.find"]["Text"], "full");
    let value = json!({"Map":{"notes":{"Text":"names"},"codemode":{"Text":"lines"}}});
    door.owner(
        "setting.set",
        json!({"key":key,"place":"Vault","value":value}),
    );
    assert_eq!(door.owner("setting.read", json!(key))["value"], value);
    let changed = client.setup();
    assert!(changed.contains("\nnotes.find\n"), "{changed}");
    let line = changed
        .lines()
        .find(|l| l.starts_with("codemode.execute"))
        .unwrap();
    assert!(
        line.contains("codemode.form.execute") && !line.contains("\"code\""),
        "{line}"
    );
    assert_eq!(client.list(), tools);
    check_calls(&mut client);
}

fn program(code: &str, input: &str, imports: &[&str]) -> Value {
    json!({"code":code,"imports":imports,"input":input.as_bytes(),"source":"Vault",
           "framed":[],"language":"javascript"})
}

fn check_calls(client: &mut Client) {
    let made=client.output("notes_create",json!({"args":{
        "title":"Quince", "text":"Quince in flower", "kind":"observation", "tags":[], "about":[],
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
        "source":"UserStated", "origin":null, "written_from":[]
    }}));
    let find = json!({"args":{"words":"quince","kind":null,"count":null}});
    let before = client.output("notes.find", find.clone());
    assert_eq!(before[0]["note"]["note"], made["note"]);
    let code = r#"let word = "not denied";
        try { await globalThis.__callVerb("notes.archive", {note: input}); }
        catch (e) { if (e instanceof Denied) word = e.word; }
        finish(word);"#;
    let args = program(code, made["note"].as_str().unwrap(), &["notes.archive"]);
    let run = client.output("execute", args);
    assert_eq!(run["state"], "Finished", "{run}");
    assert_eq!(run["output"], "grant.missing_power");
    assert_eq!(client.output("notes_find", find), before);
    // A finished run cannot resume. This distinguishes a resolved run from an unknown id.
    let ended = client.call("resume", json!({"run_ref":run["run"]}));
    assert_eq!(ended["isError"], true, "{ended}");
    assert_eq!(
        ended["structuredContent"]["error"]["data"]["word"],
        "codemode.run_ended"
    );
    for name in ["codemode.execute", "codemode_execute"] {
        let args = program("finish(input)", "hello", &[]);
        let direct = client.output(name, json!({"args":args}));
        assert_eq!(direct["output"], json!(b"hello"));
    }
}

fn check_transport(door: &Door) {
    let mut client = door.mcp(place(b"read"), &["--reply-budget", "800"]);
    let map = door.key.join(hook::START_MAP);
    let text = "café, 雪 \" \n".repeat(350);
    std::fs::write(&map, &text).unwrap();
    assert_eq!(names(&client.list()), ["reply_more", "start_map"]);
    let mut reply = client.call("start_map", json!({}));
    let mut joined = String::new();
    loop {
        assert!(host_mcp::line_of(&json!(client.id), &reply).len() <= 800);
        let part = reply["content"][0]["text"].as_str().unwrap();
        let (header, body) = part.split_once('\n').unwrap();
        joined += body;
        let (_, cursor) = header.split_once("cursor ").unwrap();
        let (cursor, _) = cursor.split_once(':').unwrap();
        if cursor == "none" {
            break;
        }
        reply = client.call("reply_more", json!({"cursor":cursor}));
    }
    assert_eq!(joined, text);
    std::fs::remove_file(map).unwrap();
    assert_eq!(names(&client.list()), ["reply_more"]);
}

#[test]
fn mcp_initial_projection() {
    let code = pack_code_mode::declaration();
    let key = code
        .keys
        .iter()
        .find(|k| k.name.as_str() == "codemode.setup_detail")
        .unwrap();
    assert_eq!(key.rule, CompareRule::NotComparable);
    assert!(matches!(key.default, Setting::Map(_)));
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(code.clone(), pack_code_mode::body());
    let mut v = Vault::open(build);
    v.install(&pack_notes::declaration());
    v.never_ask_for_reversible_work();
    let home = place(b"home");
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Projection".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, home);
    let who = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, home),
        &people::ACCEPT,
    );
    let folder = v.machine.folder().join("seat-key");
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = door::OwnKey::make(&folder).unwrap().enrol_args(vault, who);
    let enrol = v.owner_answer(people::ENROL_KEY, &args, home);
    v.done_or_confirmed(enrol, &people::ENROL_KEY);
    let seat = Holder::person(who);
    v.give(
        seat,
        None,
        &[powers::READ, pack_notes::verbs::FIND],
        Reach::Vault,
    );
    serve(&mut v, |door| {
        let legacy = door.mcp(home, &[]).list();
        assert!(names(&legacy).contains(&"notes_find"));
        assert_eq!(legacy, door.mcp(home, &["--full"]).list());
    });
    v.reopen();
    v.install(&code);
    v.give(
        seat,
        None,
        &[verbs::EXECUTE, verbs::RESUME, pack_notes::verbs::CREATE],
        Reach::At(home),
    );
    v.give(seat, None, &[verbs::RESUME], Reach::At(place(b"partial")));
    serve(&mut v, |door| {
        let mut partial = door.mcp(place(b"partial"), &[]);
        assert_eq!(names(&partial.list()), ["reply_more", "resume"]);
        assert!(!partial.setup().contains("codemode.execute"));
        let refused = partial.call("execute", program("finish(input)", "", &[]));
        assert_eq!(
            refused["structuredContent"]["error"]["data"]["word"],
            "grant.missing_power"
        );
        assert_eq!(names(&partial.list()), ["reply_more", "resume"]);
        drop(partial);
        check_transport(door);
        door.owner(
            "setting.set",
            json!({"key":keys::OUTSIDE_CODE_REVIEW,
                   "place":"Vault","value":{"Bool":false}}),
        );
        check_projection(door);
    });
}
