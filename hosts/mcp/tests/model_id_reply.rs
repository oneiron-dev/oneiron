//! The model's view of a tool's reply at the public server (row mcp-shows-vault-ids-for-models): a call that asks for
//! it, or a session that has it, shows the vault's short IDs in the reply's text, its structured copy and its parts.
//!
//! The door is a stand-in on a Unix socket. It gives the model's output beside the full one to a call told with
//! `id_view`, as the door's own projection stands there, and keeps what each call told it. The server is the real one:
//! [`Server::answer`], a session of its own ([`Server::answer_within`]), and [`host_mcp::command`] in a process of its
//! own for what a command line and the environment say.

use host_door_client::OwnKey;
use host_mcp::{Replies, Server};
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A full ID as the door writes one: its rule's byte, then 32 bytes, in hex.
fn full(byte: u8) -> String {
    format!("01{}", format!("{byte:02x}").repeat(32))
}

const NOTE: u8 = 0xa1;
const PERSON: u8 = 0xb2;
const RUN: u8 = 0xc3;
const FRAME: u8 = 0xd4;

/// A path of this process's own under the system's temporary folder.
fn fresh_path() -> PathBuf {
    static TAKEN: AtomicUsize = AtomicUsize::new(0);
    let n = TAKEN.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("mcp-model-id-{}-{n}", std::process::id()))
}

/// A door that answers each call by its params, and the params of every call it was told.
struct Door {
    at: PathBuf,
    told: Arc<Mutex<Vec<Value>>>,
}

impl Door {
    fn new(answer: impl Fn(&Value) -> Value + Send + 'static) -> Door {
        let at = fresh_path();
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).expect("the stand-in door binds");
        let told = Arc::new(Mutex::new(Vec::new()));
        let calls = told.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a connection");
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let Ok(request) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let mut reply = match request["method"].as_str() {
                    Some("call") => {
                        calls.lock().unwrap().push(request["params"].clone());
                        answer(&request["params"])
                    }
                    Some("challenge") => json!({"result": {"challenge": {
                        "vault": null, "machine": full(7), "nonce": vec![7; 32], "at": 1
                    }}}),
                    _ => json!({"result": {}}),
                };
                reply["jsonrpc"] = json!("2.0");
                reply["id"] = json!(1);
                let _ = writeln!(stream, "{reply}");
            }
        });
        Door { at, told }
    }

    /// The params of the calls of `verb`, oldest first.
    fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.told.lock().unwrap();
        told.iter().filter(|p| p["verb"] == verb).cloned().collect()
    }

    fn server(&self, place: Option<&str>) -> Server {
        Server {
            door: self.at.clone(),
            key: None,
            folder: None,
            place: place.map(str::to_owned),
            forms: Forms::walked(&[]),
        }
    }

    /// The whole reply to one request, in a session of its own that has no view.
    fn reply(&self, request: &Value) -> Value {
        ask(&self.server(None), &Replies::new(0), request)
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.at);
    }
}

fn ask(server: &Server, replies: &Replies, request: &Value) -> Value {
    let line = server.answer_within(replies, &request.to_string());
    serde_json::from_str(&line.expect("a request is answered")).expect("a reply is JSON")
}

/// A done answer: the full output and its bytes, and the model's output beside them for a call that asks for it.
fn done(params: &Value, output: Value, model: Value) -> Value {
    let mut result = json!({
        "answer": "done", "output": output, "output_raw": "a1b2", "receipt": {"written": 0}
    });
    if params["id_view"] == "model" {
        result["model_output"] = model;
    }
    json!({ "result": result })
}

fn verb(name: &str) -> Value {
    json!({
        "name": name, "input": "notes.form.note_named", "output": "notes.form.brief",
        "writes": false, "power": "memory.read", "granted": true
    })
}

const VIEW: &str = "notes.brief.view";

/// The output of [`VIEW`]: an ID nested in a record beside its title, and one in a list.
fn brief(note: &str, person: &str) -> Value {
    json!({"note": {"note": note, "title": "Tide tables for pr12"}, "readers": [person], "open": 2})
}

fn whole_brief() -> Value {
    brief(&full(NOTE), &full(PERSON))
}

fn short_brief() -> Value {
    brief("nt5", "pr12")
}

/// A door that knows the model's view.
fn brief_door() -> Door {
    Door::new(|params| match params["verb"].as_str() {
        Some(VIEW) => done(params, whole_brief(), short_brief()),
        _ => done(params, json!([verb(VIEW)]), Value::Null),
    })
}

fn call(name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}
    })
}

/// The same request in revision 2026-07-28, which each request names.
fn current(mut request: Value) -> Value {
    request["params"]["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    request
}

/// A request in the revisions a session's `initialize` decides, and in the one each request names.
const REVISIONS: [fn(Value) -> Value; 2] = [|request| request, current];

/// The text of a reply.
fn text(reply: &Value) -> &str {
    let text = reply["result"]["content"][0]["text"].as_str();
    text.unwrap_or_else(|| panic!("no text: {reply}"))
}

/// The structured copy of an ordinary tool's reply, which its text says in JSON.
fn copy(reply: &Value) -> &Value {
    let copy = &reply["result"]["structuredContent"];
    assert_eq!(text(reply), copy.to_string(), "{reply}");
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    copy
}

#[test]
fn a_model_view_call_shows_the_short_note_id_and_its_title() {
    let door = brief_door();
    let args = json!({"note": "nt5", "readers": [full(PERSON)]});
    for revision in REVISIONS {
        for name in [VIEW, "notes_brief_view"] {
            let request = revision(call(name, json!({"args": args, "view": "model"})));
            let reply = door.reply(&request);
            let shown = json!({
                "answer": "done", "output": short_brief(), "receipt": {"written": 0}
            });
            assert_eq!(copy(&reply), &shown, "no side field, no bytes, no twin");
            assert_eq!(shown["output"]["note"]["title"], "Tide tables for pr12");
            for displaced in [full(NOTE), full(PERSON), "model_output".into()] {
                assert!(!reply.to_string().contains(&displaced), "{reply}");
            }
        }
    }
    let told = door.told(VIEW);
    assert_eq!(told.len(), 4);
    for params in told {
        assert_eq!(params["id_view"], "model", "{params}");
        assert_eq!(
            params["args"], args,
            "an ID in a call goes as it was written"
        );
        assert!(params.get("view").is_none(), "{params}");
    }
    let listings = door.told("pack.list_verbs");
    assert_eq!(listings.len(), 2, "one for each name written without dots");
    assert!(listings.iter().all(|p| p.get("id_view").is_none()));
}

#[test]
fn a_call_in_the_whole_view_is_told_and_shown_as_before() {
    let door = brief_door();
    let args = json!({"note": full(NOTE), "view": "model"});
    let today = json!({"answer": "done", "output": whole_brief(), "receipt": {"written": 0}});
    // Off, whole, and what names no view: none is refused.
    let views = [None, Some("whole"), Some("short"), Some("Model"), Some("")];
    let views = views.map(|view| view.map(|word| json!(word)));
    let odd = [Value::Null, json!(1), json!({"id_view": "model"})].map(Some);
    for revision in REVISIONS {
        for view in views.iter().chain(&odd) {
            let mut arguments = json!({ "args": args });
            if let Some(view) = view {
                arguments["view"] = view.clone();
            }
            let reply = door.reply(&revision(call(VIEW, arguments)));
            assert_eq!(copy(&reply), &today, "{view:?}");
        }
    }
    let told = door.told(VIEW);
    assert_eq!(told.len(), 16);
    for params in told {
        let asked = json!({"verb": VIEW, "args": args});
        assert_eq!(
            params, asked,
            "a view inside a verb's args is the verb's own"
        );
    }
}

/// A call may give its verb's fields bare. A `view` is no field of the verb then either: beside it, as beside a
/// `place`, the fields go in `args`.
#[test]
fn a_view_beside_bare_fields_is_not_told_as_the_verbs_own() {
    let door = brief_door();
    for arguments in [
        json!({"note": "nt5"}),
        json!({"view": "model"}),
        json!({"note": "nt5", "view": "model"}),
    ] {
        door.reply(&call(VIEW, arguments));
    }
    let bare = json!({"verb": VIEW, "args": {"note": "nt5"}});
    let viewed = json!({"verb": VIEW, "id_view": "model"});
    assert_eq!(door.told(VIEW), [bare, viewed.clone(), viewed]);
}

/// A door that gives the side field unasked shows it in no view.
#[test]
fn the_side_field_is_in_no_reply() {
    let door = Door::new(|_| {
        let asked = json!({"id_view": "model"});
        done(&asked, whole_brief(), short_brief())
    });
    for (view, output) in [("whole", whole_brief()), ("model", short_brief())] {
        let reply = door.reply(&call(VIEW, json!({"view": view})));
        let shown = json!({"answer": "done", "output": output, "receipt": {"written": 0}});
        assert_eq!(copy(&reply), &shown, "{view}");
    }
}

/// No short ID yet: a door from before the view, one that has no projection of this answer, and one whose projection
/// leaves a thing that has no number under its full ID.
#[test]
fn an_answer_with_no_short_id_is_shown_with_its_full_one() {
    let unnumbered = brief(&full(NOTE), "pr12");
    let shown = unnumbered.clone();
    let old = Door::new(|_| done(&Value::Null, whole_brief(), Value::Null));
    let none = Door::new(|params| done(params, whole_brief(), Value::Null));
    let part = Door::new(move |params| done(params, whole_brief(), unnumbered.clone()));
    for (door, output) in [(old, whole_brief()), (none, whole_brief()), (part, shown)] {
        for revision in REVISIONS {
            let reply = door.reply(&revision(call(VIEW, json!({"view": "model"}))));
            let today = json!({"answer": "done", "output": output, "receipt": {"written": 0}});
            assert_eq!(copy(&reply), &today);
        }
        assert_eq!(door.told(VIEW).len(), 2);
    }
}

/// An output the door could not read keeps its bytes, and an output of nothing is no missing projection.
#[test]
fn an_unread_output_keeps_its_bytes_in_both_views() {
    let door = Door::new(|params| done(params, Value::Null, Value::Null));
    for view in ["whole", "model"] {
        let reply = door.reply(&call(VIEW, json!({ "view": view })));
        let shown = json!({
            "answer": "done", "output": null, "output_raw": "a1b2", "receipt": {"written": 0}
        });
        assert_eq!(copy(&reply), &shown, "{view}");
    }
}

#[test]
fn a_refusal_and_a_held_call_are_shown_word_for_word_in_both_views() {
    let why = format!(
        "grant.missing_power: {} may not read {}",
        full(PERSON),
        full(NOTE)
    );
    let error = json!({"code": 1, "message": why, "data": {"word": "grant.missing_power"}});
    let refusal = json!({ "error": error });
    let held = json!({"result": {"answer": "held", "held": {"act": full(NOTE)}, "receipt": null}});
    for answer in [refusal, held.clone()] {
        let given = answer.clone();
        let door = Door::new(move |_| given.clone());
        for revision in REVISIONS {
            let [whole, model] = ["whole", "model"]
                .map(|view| door.reply(&revision(call(VIEW, json!({ "view": view })))));
            assert_eq!(whole, model);
            let copy = &model["result"]["structuredContent"];
            if answer == held {
                assert_eq!(copy, &held["result"]);
            } else {
                assert_eq!(text(&model), why);
                assert_eq!(copy["error"], error);
                assert_eq!(model["result"]["isError"], true);
            }
        }
        assert_eq!(door.told(VIEW).len(), 4, "a refused call is not told again");
    }
    // The door is gone: the server's own words, in both views.
    let gone = Door::new(|_| Value::Null);
    let _ = std::fs::remove_file(&gone.at);
    let [whole, model] =
        ["whole", "model"].map(|view| gone.reply(&call(VIEW, json!({ "view": view }))));
    assert_eq!(model["result"]["isError"], true, "{model}");
    assert_eq!(whole, model);
}

const PLACE: &str = r#"{"Vault":null}"#;

/// The cursor that a part's first line names, and the slice of the reply after that line.
fn part(reply: &Value) -> (String, String) {
    let (line, slice) = text(reply).split_once('\n').expect("a part's line");
    let (_, cursor) = line.split_once(", cursor ").expect("a cursor");
    let (cursor, _) = cursor.split_once(':').expect("the cursor's end");
    (cursor.to_owned(), slice.to_owned())
}

#[test]
fn a_long_reply_and_its_board_come_in_parts_of_the_view_shown() {
    const BUDGET: usize = 1_200;
    let long = |note: &str| {
        let mut output = brief(note, note);
        output["lines"] = json!(vec!["\"high\" water é 日本"; 90]);
        output
    };
    let answer = move |params: &Value| match params["verb"].as_str() {
        Some("board.frame.build") => {
            let state = format!("BOARD: 1 open task {}", full(FRAME));
            let frame = json!({
                "frame": full(FRAME), "none": false, "state_text": state, "sections": [],
                "delta": null, "cut": {"sections_left_out": []}
            });
            done(params, frame, json!({"frame": "short"}))
        }
        Some("board.frame.read") => done(params, json!({"frame": full(FRAME)}), Value::Null),
        _ if params["args"]["long"] == true => done(params, long(&full(NOTE)), long("nt5")),
        _ => done(params, whole_brief(), short_brief()),
    };
    for revision in REVISIONS {
        let door = Door::new(answer);
        let server = door.server(Some(PLACE));
        let replies = Replies::new(BUDGET);
        let asked = |name, arguments| ask(&server, &replies, &revision(call(name, arguments)));

        let mut reply = asked(VIEW, json!({"args": {"long": true}, "view": "model"}));
        let (mut joined, mut parts) = (String::new(), 0);
        loop {
            assert!(!reply.to_string().contains(&full(NOTE)), "{reply}");
            assert!(reply["result"].get("structuredContent").is_none());
            assert!(reply.to_string().len() <= BUDGET, "{reply}");
            let (cursor, slice) = part(&reply);
            joined += &slice;
            parts += 1;
            if cursor == "none" {
                break;
            }
            reply = asked("reply_more", json!({ "cursor": cursor }));
        }
        assert!(parts > 2, "{parts}");
        let read: Value = serde_json::from_str(&joined).expect("the parts are the reply");
        assert_eq!(read["output"], long("nt5"));
        assert_eq!(
            read["board"]["frame"],
            full(FRAME),
            "the board keeps its own IDs"
        );
        assert!(read.get("model_output").is_none() && read.get("output_raw").is_none());

        // A small reply: the board stands in both copies, and builds on the frame that the last part handed over.
        let small = asked(VIEW, json!({"view": "model"}));
        assert_eq!(copy(&small)["output"], short_brief());
        assert_eq!(copy(&small)["board"]["frame"], full(FRAME));
        let builds = door.told("board.frame.build");
        let bases: Vec<&Value> = builds.iter().map(|p| &p["args"]["base"]).collect();
        assert_eq!(bases, [&Value::Null, &json!(full(FRAME))]);
        let reads = door.told("board.frame.read");
        assert_eq!(
            reads.len(),
            parts - 1,
            "each later part reads the frame again"
        );
        for params in builds.iter().chain(&reads) {
            assert!(params.get("id_view").is_none(), "{params}");
        }
    }
}

#[test]
fn a_run_shows_its_short_id_and_its_programs_text_as_it_is() {
    let said = format!("wrote {} as nt5", full(NOTE));
    let bytes = said.clone().into_bytes();
    let door = Door::new(move |params| {
        let (state, output) = match params["args"]["code"].as_str() {
            Some("ends") => (json!("Finished"), bytes.clone()),
            Some(_) => (json!("Running"), Vec::new()),
            None => (json!({"Failed": {"word": "codemode.diverged"}}), Vec::new()),
        };
        let run = |run: &str| json!({"run": run, "state": state, "calls": 1, "output": output});
        done(params, run(&full(RUN)), run("rn3"))
    });
    for revision in REVISIONS {
        for (view, run) in [("model", "rn3".to_owned()), ("whole", full(RUN))] {
            // A finished run's text is its program's own, whatever IDs the program wrote.
            let ends = json!({"code": "ends", "view": view});
            let ended = door.reply(&revision(call("execute", ends)));
            assert_eq!(text(&ended), said);
            let copy = &ended["result"]["structuredContent"];
            assert_eq!(copy["output"]["run"], run);
            assert_eq!(copy["output"]["output"], said);
            assert!(copy.get("model_output").is_none(), "{copy}");

            // One that has not finished is named by the ID to resume it by.
            let stops = json!({"args": {"code": "stops"}, "view": view});
            let stopped = door.reply(&revision(call("execute", stops)));
            assert_eq!(text(&stopped), format!("state: Running\nrun: {run}"));
            assert_eq!(stopped["result"]["structuredContent"]["output"]["run"], run);
            for resume in [
                json!({"run_ref": run, "view": view}),
                json!({"args": {"run_ref": run}, "view": view}),
            ] {
                let failed = door.reply(&revision(call("resume", resume)));
                let told = format!("state: Failed\nword: codemode.diverged\nrun: {run}");
                assert_eq!(text(&failed), told);
            }
            let resumed = door.told("codemode.resume");
            for params in resumed.iter().rev().take(2) {
                assert_eq!(
                    params["args"],
                    json!({ "run": run }),
                    "the ID as it was given"
                );
            }
        }
    }
    let mut views = Vec::new();
    for params in [door.told("codemode.execute"), door.told("codemode.resume")].concat() {
        assert!(params["args"].get("view").is_none(), "{params}");
        views.push(params["id_view"] == "model");
    }
    assert_eq!(views.iter().filter(|model| **model).count(), 8);
    assert_eq!(views.len(), 16);
}

/// A resume the Gate refuses says the run as the caller named it.
#[test]
fn a_refused_resume_names_the_run_as_it_was_asked() {
    let why = "codemode.no_run: no run of yours";
    let door = Door::new(move |_| json!({"error": {"code": 1, "message": why}}));
    for run in ["rn3".to_owned(), full(RUN)] {
        for view in ["model", "whole"] {
            let reply = door.reply(&call("resume", json!({"run_ref": run, "view": view})));
            assert_eq!(
                text(&reply),
                format!("state: refused\nerror: {why}\nrun: {run}")
            );
        }
    }
}

#[test]
fn every_tool_offers_the_view_beside_its_args() {
    let code = json!([
        verb("codemode.execute"),
        verb("codemode.resume"),
        verb(VIEW)
    ]);
    let listings = [
        (json!([verb(VIEW)]), vec!["notes_brief_view"]),
        (code, vec!["execute", "resume"]),
    ];
    for (verbs, named) in listings {
        let door = Door::new(move |params| done(params, verbs.clone(), Value::Null));
        let reply = door.reply(&json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}));
        let tools = reply["result"]["tools"].as_array().expect("tools");
        for name in named {
            let tool = tools.iter().find(|tool| tool["name"] == name);
            let schema = &tool.unwrap_or_else(|| panic!("{name}: {reply}"))["inputSchema"];
            let view = &schema["properties"]["view"];
            assert_eq!(view["enum"], json!(["model", "whole"]), "{name}");
            let required = schema["required"].as_array();
            assert!(required.is_none_or(|fields| !fields.contains(&json!("view"))));
        }
    }
}

/// The rule of the IDs is one line of the one guide, which `help` with no field says and the keyframe shows.
#[test]
fn the_guide_says_the_rule_of_the_ids_once() {
    const RULE: &str = "Vault IDs like pr12 (person) and tn17 (turn) work wherever an ID is asked \
        for here; full IDs still work. Use the issuing vault.";
    let guide = host_node::code_mode_guide::lines();
    assert_eq!(guide.iter().filter(|line| **line == RULE).count(), 1);
    let door = Door::new(|params| match params["verb"].as_str() {
        Some("pack.list_verbs") => done(params, json!([verb("codemode.execute")]), Value::Null),
        _ => json!({"error": {"code": 1, "message": "setting.none"}}),
    });
    for revision in REVISIONS {
        let help = door.reply(&revision(call("help", json!({}))));
        let said = text(&help).lines().filter(|line| *line == RULE).count();
        assert_eq!(said, 1, "{help}");
    }
}

/// Set in a process that is to be the server of a command line: its words, as JSON.
const SERVES: &str = "MODEL_ID_REPLY_SERVES";

/// Whether this process was started to be a server, which it then was, to the end of its input.
fn served() -> bool {
    let Ok(words) = std::env::var(SERVES) else {
        return false;
    };
    let words: Vec<String> = serde_json::from_str(&words).expect("the words are JSON");
    host_mcp::command(&words, Vec::new).expect("the words are the server's");
    true
}

/// What `oneiron <words>` with `env` alone in its environment answers `requests`, and what it says on its standard
/// error: this program again, at the test `name`, which asks [`served`] first.
fn serve(
    name: &str,
    door: &Door,
    words: &[&str],
    env: &[(&str, &str)],
    requests: &[Value],
) -> (Vec<Value>, String) {
    let mut server = Command::new(std::env::current_exe().expect("this program"))
        .args([name, "--exact", "--nocapture"])
        .env_clear()
        .env(SERVES, json!(words).to_string())
        .env("ONEIRON_DOOR", &door.at)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server starts");
    let input: String = requests.iter().map(|line| format!("{line}\n")).collect();
    // A server that refuses its words has ended, and reads nothing.
    let _ = server.stdin.take().unwrap().write_all(input.as_bytes());
    let out = server.wait_with_output().expect("the server ends");
    let said = String::from_utf8(out.stdout).expect("UTF-8");
    let lines = said.lines().filter(|line| line.starts_with('{'));
    let replies = lines.map(|line| serde_json::from_str(line).expect("a reply is JSON"));
    let errors = String::from_utf8_lossy(&out.stderr).into_owned();
    (replies.collect(), errors)
}

#[test]
fn a_sessions_view_is_its_flag_then_its_environment_then_whole() {
    if served() {
        return;
    }
    let serve = |door: &Door, words: &[&str], env: &[(&str, &str)], requests: &[Value]| {
        let name = "a_sessions_view_is_its_flag_then_its_environment_then_whole";
        serve(name, door, words, env, requests)
    };
    let views = [
        json!({}),
        json!({"note": "nt5"}),
        json!({"view": "whole"}),
        json!({"view": "model"}),
    ];
    let asked = |revision: fn(Value) -> Value| views.clone().map(|view| revision(call(VIEW, view)));
    let requests = REVISIONS.map(asked).concat();
    for (flag, variable, model) in [
        (None, None, false),
        (Some("model"), None, true),
        (None, Some("model"), true),
        (Some("whole"), Some("model"), false),
        (Some("model"), Some("whole"), true),
        (None, Some("short"), false),
    ] {
        let door = brief_door();
        let mut words = vec!["mcp"];
        words.extend(flag.iter().flat_map(|flag| ["--reply-view", flag]));
        let env = variable.map(|word| ("ONEIRON_REPLY_VIEW", word));
        let (replies, errors) = serve(&door, &words, env.as_slice(), &requests);
        assert_eq!(replies.len(), requests.len(), "{errors}");
        let told = door.told(VIEW);
        assert_eq!(told.len(), requests.len());
        let views = [model, model, false, true].repeat(REVISIONS.len());
        for ((reply, params), model) in replies.iter().zip(told).zip(views) {
            let case = format!("{flag:?} {variable:?}: {reply}");
            let shown = if model { short_brief() } else { whole_brief() };
            assert_eq!(params["id_view"] == "model", model, "{case}");
            assert_eq!(
                reply["result"]["structuredContent"]["output"], shown,
                "{case}"
            );
            let said: Value = serde_json::from_str(text(reply)).expect("the text is JSON");
            assert_eq!(said["output"], shown, "{case}");
        }
    }
    for flag in [&["--reply-view", "short"][..], &["--reply-view"][..]] {
        let door = brief_door();
        let (replies, errors) = serve(&door, &[&["mcp"], flag].concat(), &[], &requests);
        assert!(replies.is_empty(), "{replies:?}");
        assert!(errors.contains("[--reply-view model|whole]"), "{errors}");
        assert!(door.told(VIEW).is_empty());
    }
}

/// The session's note of what it wrote is under the full ID, which is how the end of its turn books it.
#[test]
fn a_write_shown_short_is_noted_whole_as_its_sessions() {
    if served() {
        return;
    }
    let folder = fresh_path();
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a key folder");
    OwnKey::make(&folder).expect("a key");
    let door = Door::new(|params| {
        let created = |note: &str| json!({"note": note, "version": 1});
        done(params, created(&full(NOTE)), created("nt5"))
    });
    let key = folder.to_str().expect("UTF-8");
    let (replies, errors) = serve(
        "a_write_shown_short_is_noted_whole_as_its_sessions",
        &door,
        &["--as", key, "mcp", "--reply-view", "model"],
        &[("ONEIRON_SESSION", "s1")],
        &[call("notes.create", json!({"args": {"title": "Tides"}}))],
    );
    let [reply] = replies.as_slice() else {
        panic!("{replies:?} {errors}");
    };
    let shown = &reply["result"]["structuredContent"]["output"];
    assert_eq!(shown, &json!({"note": "nt5", "version": 1}), "{reply}");
    assert!(!reply.to_string().contains(&full(NOTE)), "{reply}");
    let told = door.told("notes.create");
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0]["id_view"], "model",
        "a call proved by a key is told the view too"
    );
    assert!(told[0]["as"].is_object(), "{}", told[0]);
    assert_eq!(noted(&folder), [full(NOTE)]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The notes that the key folder says its one session wrote.
fn noted(folder: &Path) -> Vec<String> {
    let sessions = std::fs::read_dir(folder.join(host_node::hook::SESSIONS));
    let files = sessions.expect("a session's note").flatten();
    let texts = files.map(|file| std::fs::read_to_string(file.path()).expect("its notes"));
    texts
        .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
        .collect()
}
