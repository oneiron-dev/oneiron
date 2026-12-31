//! A program's own `help(...)`, held against the `help` tool (row code-run-has-help-as-a-function). The vault, its door,
//! the fence and the MCP server are the real ones. The two callers are one seat: the tool's words come from the MCP
//! server under the seat's key, and the program goes to the door by that key with no MCP server between.
use core_gate::core_body::part_b::{machine::NAME_AGENT, people};
use core_gate::types::LocalPort;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_node::door::{self, OwnKey};
use host_node::forms::{Forms, WalkForms};
use host_node::{code_mode_guide, program::fenced_runner_with_forms};
use pack_code_mode::forms::{self, CheckerRequest, TypeDiagnostics};
use pack_code_mode::{checker, keys, verbs, words};
use proofs_host::{Build, Vault};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Where the seat may run programs: beside its reads of notes, beside other verbs, and with no read of any kind.
const NOTES: &str = "notes";
const WRITES: &str = "writes";
const BLIND: &str = "blind";

const WALKS: &[WalkForms] = &[pack_notes::forms, pack_code_mode::forms];

fn place(label: &str) -> Place {
    Place::whole_world(Id::of(Purpose::new("codemode.help"), &[label.as_bytes()]))
}

/// One test of this file at a time: a JavaScript load proves the Python fence in a child process, which for a moment
/// holds a copy of this process's descriptors, the keystore lock of another test's vault among them.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stands for the type checker, and keeps the declarations it was told.
#[derive(Default)]
struct Declared(Mutex<Vec<String>>);

impl LocalPort for Declared {
    fn call(&self, _: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let request: CheckerRequest = forms::read(request).expect("the checker's request");
        self.0.lock().unwrap().push(request.declarations_dts);
        Ok(forms::encode(&TypeDiagnostics::default()))
    }
}

/// What `help` says: its text, or its refusal as a word and a message.
type Said = Result<String, (String, String)>;

struct Live {
    owner: PathBuf,
    seats: PathBuf,
    key: PathBuf,
    declared: Arc<Declared>,
}

struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

/// `test` at the live door of a vault with notes and Code Mode, where one person, the seat, holds the Grants of each
/// place.
fn live(kind: PersonKind, test: impl FnOnce(&Live)) {
    let _one = one_at_a_time();
    let packs = [pack_notes::declaration(), pack_code_mode::declaration()];
    let build = Build::default()
        .with_pack(packs[0].clone(), pack_notes::body())
        .with_pack(packs[1].clone(), pack_code_mode::body());
    let mut v = Vault::open(build);
    for pack in &packs {
        v.install(pack);
    }
    v.never_ask_for_reversible_work();
    let home = place(NOTES);
    let invite = people::InviteArgs {
        kind,
        label: "Helped".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, home);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    let accepted = v.owner_answer(people::ACCEPT, &accept, home);
    proofs_host::done(accepted, &people::ACCEPT);
    let key = v.machine.folder().join("seat-key");
    let vault = v.host().gate().open_report().unwrap().vault;
    let made = OwnKey::make(&key).unwrap();
    let enrolled = v.owner_answer(
        people::ENROL_KEY,
        &made.enrol_args(vault, invited.person),
        home,
    );
    v.done_or_confirmed(enrolled, &people::ENROL_KEY);
    if kind == PersonKind::Agent {
        // An agent only proposes on a machine the Owner has not named for it: each write, a run too, would wait.
        let machine = v.host().gate().machine();
        let naming = (invited.person, machine, None::<Id>);
        let named = v.owner_answer(NAME_AGENT, &naming, core_vault::log::log_place());
        v.done_or_confirmed(named, &NAME_AGENT);
    }
    let runs = [verbs::EXECUTE, verbs::RESUME];
    let finds = [pack_notes::verbs::FIND, pack_notes::verbs::LIST];
    let creates = [pack_notes::verbs::CREATE];
    for (at, reads, own) in [
        (NOTES, &[powers::READ][..], &finds[..]),
        (WRITES, &[powers::READ], &creates),
        (BLIND, &[], &[]),
    ] {
        let given = [&runs, reads, own].concat();
        let seat = Holder::person(invited.person);
        v.give(seat, None, &given, Reach::At(place(at)));
    }
    v.close();

    let dir = tempfile::tempdir().unwrap();
    let live = Live {
        owner: dir.path().join("owner"),
        seats: dir.path().join("seats"),
        key,
        declared: Arc::default(),
    };
    let (machine, build) = (&v.machine, v.build.clone());
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut opening = machine.opening();
            opening.compiled = build.compiled;
            opening.bodies = build.bodies;
            opening.forms = WALKS.to_vec();
            let core = core_gate::tables::core_decl().unwrap();
            let forms = Forms::of(&core, &opening.compiled, WALKS);
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
            let checker = live.declared.clone();
            opening.ports.local.insert(checker::PORT, checker);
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
        let off = json!({"Bool": false});
        live.set(keys::OUTSIDE_CODE_REVIEW, off);
        test(&live);
    });
}

fn done(verb: &str, mut reply: Value) -> Value {
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].take()
}

fn text(run: &Value) -> String {
    String::from_utf8(Vec::<u8>::deserialize(&run["output"]).unwrap()).unwrap()
}

impl Live {
    /// The Owner sets a value for the whole vault.
    fn set(&self, key: Name, value: Value) {
        let args = json!({"key": key, "place": "Vault", "value": value});
        let params = json!({"verb": "setting.set", "args": args, "place": place(NOTES)});
        let set = door::ask(&self.owner, "call", &params).unwrap();
        done("setting.set", set);
    }

    /// One call of the seat's, at the door itself.
    fn call(&self, at: &str, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.key).unwrap();
        let params = json!({"verb": verb, "args": args, "place": place(at)});
        let (reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        reply
    }

    /// A run of `code` that names no import.
    fn run(&self, at: &str, language: &str, code: &str) -> Value {
        let args = json!({"code": code, "language": language, "imports": [], "input": [],
            "framed": [], "source": "Vault"});
        done("codemode.execute", self.call(at, "codemode.execute", args))
    }

    /// The text a program finished with; it made no call of the run.
    fn finished(&self, at: &str, code: &str) -> String {
        let run = self.run(at, "javascript", code);
        assert_eq!(run["state"], "Finished", "{code}: {run}");
        assert_eq!(run["calls"], 0, "{code}: {run}");
        text(&run)
    }

    /// What `asking`, an expression of a program's, is handed; a refusal is the `Denied` it throws.
    fn program(&self, at: &str, asking: &str) -> Said {
        let code = format!(
            "try {{
  finish(JSON.stringify([{asking}]));
}} catch (e) {{
  if (!(e instanceof Denied)) throw e;
  finish(JSON.stringify([e.word, e.message]));
}}"
        );
        let said: Vec<String> = serde_json::from_str(&self.finished(at, &code)).unwrap();
        match <[String; 1]>::try_from(said) {
            Ok([text]) => Ok(text),
            Err(denied) => Err((denied[0].clone(), denied[1].clone())),
        }
    }

    /// What the `help` tool answers the same seat at the same place.
    fn tool(&self, at: &str, fields: Value) -> Said {
        let server = host_mcp::Server {
            door: self.seats.clone(),
            key: Some(OwnKey::open(&self.key).unwrap()),
            folder: None,
            place: Some(json!(place(at)).to_string()),
            forms: Forms::walked(WALKS),
        };
        let params = json!({"name": code_mode_guide::HELP_TOOL, "arguments": fields});
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
        let reply = server.answer(&line.to_string()).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        let result = &reply["result"];
        let said = |value: &Value| value.as_str().expect("a text").to_owned();
        let text = said(&result["content"][0]["text"]);
        if result["isError"] == true {
            return Err((said(&result["structuredContent"]["error"]["word"]), text));
        }
        Ok(text)
    }

    /// The names of the verbs the Gate lists as the seat's own, in order.
    fn granted(&self, at: &str) -> Vec<String> {
        let listed = done("the listing", self.call(at, "pack.list_verbs", Value::Null));
        let own = listed.as_array().unwrap().iter();
        let own = own.filter(|verb| verb["granted"] == true);
        let mut own: Vec<String> = own
            .map(|verb| verb["name"].as_str().unwrap().to_owned())
            .collect();
        own.sort();
        own
    }
}

/// The branches a list shows, each with its number of verbs, by its lines: words follow them on each.
fn shown(text: &str) -> Vec<String> {
    let (_, lines) = text.rsplit_once("Granted verbs:\n").expect("a list");
    let branch = |line: &str| {
        let (branch, words) = line.split_once(": ").expect("a branch and its words");
        assert!(!words.is_empty(), "{line}");
        branch.to_owned()
    };
    lines.lines().map(branch).collect()
}

/// What [`shown`] is of a seat that holds the verbs `granted`.
fn counted(granted: &[String]) -> Vec<String> {
    let mut branches = BTreeMap::<&str, usize>::new();
    for verb in granted {
        *branches.entry(verb.split('.').next().unwrap()).or_default() += 1;
    }
    let branches = branches.iter();
    branches
        .map(|(branch, verbs)| format!("{branch} ({verbs})"))
        .collect()
}

/// The verbs under a branch, by the lines of its list: each begins with a verb's name, and words follow it.
fn verbs_under(text: &str) -> Vec<String> {
    let name = |line: &str| {
        let (name, words) = line.split_once(' ').expect("a verb and its words");
        assert!(!words.is_empty(), "{line}");
        name.to_owned()
    };
    text.lines().skip(1).map(name).collect()
}

/// The two are the same to the letter. The texts are long: a failure names the first line that differs.
#[track_caller]
fn same(asked: &str, program: &Said, tool: &Said) {
    let lines = |said: &Said| match said {
        Ok(text) => text.lines().map(str::to_owned).collect(),
        Err((word, why)) => vec![format!("{word}: {why}")],
    };
    let (told, says) = (lines(program), lines(tool));
    let differs = told.iter().zip(&says).position(|(told, says)| told != says);
    let at = differs.unwrap_or(told.len().min(says.len()));
    let (told, says) = (told.get(at), says.get(at));
    assert_eq!(
        told, says,
        "{asked}: line {at} of a program, and of the tool"
    );
    assert!(program == tool, "{asked}");
}

/// Oneiron's own seat is an agent's; a human's is told as much.
#[test]
fn help_in_a_program_is_the_text_of_the_help_tool() {
    for kind in [PersonKind::Agent, PersonKind::Human] {
        live(kind, help_is_the_tool_s);
    }
}

fn help_is_the_tool_s(door: &Live) {
    // The guide, then every branch of the seat's, and under each its verbs and no other. The Gate marks one of them by
    // who asks for the list: a person may ask for an opening by a call of their own, and a listing inside a run is none.
    let told = door.program(NOTES, "await help()");
    same("help()", &told, &door.tool(NOTES, json!({})));
    let told = told.unwrap();
    let guide = code_mode_guide::lines().join("\n");
    assert!(told.starts_with(&guide), "{told}");
    let granted = door.granted(NOTES);
    assert_eq!(shown(&told), counted(&granted));
    let mut branches = shown(&told);
    for branch in &mut branches {
        branch.truncate(branch.find(' ').unwrap());
    }
    let each = format!(
        "await (async () => {{
  const all = [];
  for (const branch of {branches:?}) all.push(await help(branch));
  return JSON.stringify(all);
}})()"
    );
    let each: Vec<String> = serde_json::from_str(&door.program(NOTES, &each).unwrap()).unwrap();
    let mut listed = Vec::new();
    for (branch, text) in branches.iter().zip(each) {
        listed.extend(verbs_under(&text));
        same(
            branch,
            &Ok(text),
            &door.tool(NOTES, json!({"path": branch})),
        );
    }
    listed.sort();
    assert_eq!(listed, granted);
    for own in ["checkin.request_opening", "codemode.execute", "notes.find"] {
        assert!(granted.contains(&own.to_owned()), "{own}: {granted:?}");
    }
    assert!(!told.contains("notes.archive"), "{told}");

    // One verb: the types of what it takes and answers.
    let find = door.program(NOTES, r#"await help("notes.find")"#);
    let tool = door.tool(NOTES, json!({"path": "notes.find"}));
    same("help(\"notes.find\")", &find, &tool);
    let find = find.unwrap();
    for said in [
        "notes.find (reads): ",
        "\ntype Input = {\n",
        "\n  words: string; // ",
        "\ntype Output = {\n  excerpt: string;\n",
        "Its args are an object of the fields count, kind, words; required: words.",
        "await notes.find(input)",
    ] {
        assert!(find.contains(said), "{said}: {find}");
    }
    for unasked in [" input: {", "notes.form.found"] {
        assert!(!find.contains(unasked), "{unasked}: {find}");
    }

    // Its input as JSON Schema too, for a caller that asks for it.
    let raw = door.program(NOTES, r#"await help({ path: "notes.find", schema: true })"#);
    let tool = door.tool(NOTES, json!({"path": "notes.find", "schema": true}));
    same("notes.find with its schema", &raw, &tool);
    let raw = raw.unwrap();
    let first_line = raw.lines().next().expect("help output has a first line");
    let (_, schema_json) = first_line
        .split_once(" input: ")
        .expect("help first line carries input schema");
    let schema = serde_json::from_str::<Value>(schema_json)
        .unwrap_or_else(|err| panic!("invalid input schema JSON ({err}): {schema_json}"));
    assert_eq!(schema["type"], json!("object"), "{schema}");
    assert_eq!(schema["required"], json!(["words"]), "{schema}");
    assert_eq!(
        schema["properties"]["words"]["type"],
        json!("string"),
        "{schema}"
    );
    for field in ["words", "count", "kind"] {
        assert!(
            schema["properties"][field]["description"]
                .as_str()
                .is_some_and(|d| !d.trim().is_empty()),
            "missing description for {field}: {schema}"
        );
    }

    // The two calls the guide tells a program, as they stand in it.
    let calls: Vec<&str> = guide
        .split('`')
        .filter(|part| part.contains("help("))
        .collect();
    assert_eq!(calls.len(), 2, "{calls:?}");
    for (call, text) in calls.into_iter().zip([told, find]) {
        same(call, &door.program(NOTES, call), &Ok(text));
    }

    // Whatever else is asked: a path as it stands, or the tool's own fields.
    for (asked, fields) in [
        ("undefined", json!({})),
        ("null", json!({"path": null})),
        ("{}", json!({})),
        ("\" \"", json!({"path": " "})),
        ("\"notes\"", json!({"path": "notes"})),
        ("\"checkin\"", json!({"path": "checkin"})),
        ("\" notes.list \"", json!({"path": " notes.list "})),
        ("{ path: \"notes.list\" }", json!({"path": "notes.list"})),
        (
            "{ path: \"notes.list\", schema: false }",
            json!({"path": "notes.list", "schema": false}),
        ),
        (
            "{ path: \"notes.list\", schema: null }",
            json!({"path": "notes.list", "schema": null}),
        ),
        ("{ schema: true }", json!({"schema": true})),
        (
            "\"grant.missing_power\"",
            json!({"path": "grant.missing_power"}),
        ),
        ("{ search: \"FIND\" }", json!({"search": "FIND"})),
        ("{ search: \"excerpt\" }", json!({"search": "excerpt"})),
        ("{ search: \"zebra\" }", json!({"search": "zebra"})),
    ] {
        let said = door.program(NOTES, &format!("await help({asked})"));
        assert!(said.is_ok(), "{asked}: {said:?}");
        same(asked, &said, &door.tool(NOTES, fields));
    }
}

#[test]
fn help_shows_a_program_the_grants_of_its_caller_and_the_detail_in_force() {
    live(PersonKind::Agent, |door| {
        // Refused in the tool's words, thrown as a refused call is: a verb in force that is not granted reads as one
        // that is not there.
        for (asked, fields) in [
            ("\"notes.archive\"", json!({"path": "notes.archive"})),
            ("\"no.such.verb\"", json!({"path": "no.such.verb"})),
            ("\"note\"", json!({"path": "note"})),
            ("5", json!({"path": 5})),
            ("[\"notes\"]", json!({"path": ["notes"]})),
            (
                "{ path: \"notes.find\", schema: 1 }",
                json!({"path": "notes.find", "schema": 1}),
            ),
            (
                "{ path: \"notes\", search: \"find\" }",
                json!({"path": "notes", "search": "find"}),
            ),
        ] {
            let said = door.program(NOTES, &format!("await help({asked})"));
            same(asked, &said, &door.tool(NOTES, fields));
            assert_eq!(said.unwrap_err().0, "help.refused", "{asked}");
        }
        let run = door.run(NOTES, "javascript", "await help(\"notes.archive\");");
        assert!(run["state"]["Failed"]["word"].is_string(), "{run}");
        let why = "Denied: help.refused: no granted verb or branch \"notes.archive\"; ";
        assert!(text(&run).starts_with(why), "{}", text(&run));

        // Another place, other Grants: another list.
        let writes = door.program(WRITES, "await help()");
        same("help()", &writes, &door.tool(WRITES, json!({})));
        assert_eq!(shown(&writes.unwrap()), counted(&door.granted(WRITES)));
        let writes = door.program(WRITES, r#"await help("notes")"#).unwrap();
        let writes = verbs_under(&writes);
        assert!(writes.contains(&"notes.create".to_owned()), "{writes:?}");
        assert!(!writes.contains(&"notes.find".to_owned()), "{writes:?}");
        let denied = door.program(WRITES, r#"await help("notes.find")"#);
        assert_eq!(denied.unwrap_err().0, "help.refused");

        // A seat the Gate shows no list is told so by the Gate's own word.
        let (word, _) = door.program(BLIND, "await help()").unwrap_err();
        assert_eq!(word, "grant.missing_power");

        // How much of each verb is shown is the setting in force, not what the declaration presets.
        let before = door.program(NOTES, "await help()").unwrap();
        let named = |line: &&str| line.starts_with("notes.") || line.starts_with("codemode.");
        assert!(!before.lines().any(|line| named(&line)), "{before}");
        let detail =
            json!({"Map": {"codemode": {"Text": "lines"}, "notes.find": {"Text": "names"}}});
        door.set(keys::SETUP_DETAIL, detail);
        let after = door.program(NOTES, "await help()");
        same("help()", &after, &door.tool(NOTES, json!({})));
        let after = after.unwrap();
        assert!(after.contains("\nnotes.find\n"), "{after}");
        assert!(after.contains("\ncodemode.execute (writes): "), "{after}");
        let rest: Vec<&str> = after.lines().filter(|line| !named(line)).collect();
        assert_eq!(rest, before.lines().collect::<Vec<_>>());
    });
}

/// A resume replays the calls of the run by their numbers. `help` is none of them: it is answered anew, and the calls
/// around it keep their numbers.
#[test]
fn help_is_no_call_of_the_run_and_a_resume_answers_it_again() {
    live(PersonKind::Agent, |door| {
        let code = r#"
const before = await help("notes.find");
const plans = await notes.find({ words: "plan", kind: null, count: 1 });
const after = await help("notes.find");
const lists = await notes.list({ kind: null, count: 1 });
throw new Error(JSON.stringify([before === after, plans, lists, after]));
"#;
        let args = json!({"code": code, "language": "javascript", "input": [], "framed": [],
            "source": "Vault", "imports": ["notes.find", "notes.list"]});
        let run = door.call(NOTES, "codemode.execute", args);
        let run = done("codemode.execute", run);
        let told = door.tool(NOTES, json!({"path": "notes.find"})).unwrap();
        let why = format!("Error: {} (at line 6:11)", json!([true, [], [], told]));
        assert_eq!(text(&run), why, "{run}");
        assert_eq!(run["calls"], 2, "{run}");

        let named = json!({"run": run["run"]});
        let again = door.call(NOTES, "codemode.resume", named);
        let again = done("codemode.resume", again);
        assert_eq!(text(&again), why, "{again}");
        assert_eq!(again["state"], run["state"]);
        assert_eq!(again["calls"], 2, "{again}");
    });
}

#[test]
fn a_typescript_program_has_help_and_a_name_of_the_program_s_own_shadows_it() {
    live(PersonKind::Agent, |door| {
        let code = "const told: string = await help(\"notes.find\");\nfinish(told);";
        let run = door.run(NOTES, "typescript", code);
        assert_eq!(run["state"], "Finished", "{run}");
        let tool = door.tool(NOTES, json!({"path": "notes.find"}));
        same("in TypeScript", &Ok(text(&run)), &tool);
        let declared = door.declared.0.lock().unwrap().concat();
        let help = concat!(
            "declare function help(asked?: string | { path?: string; search?: string })",
            ": Promise<string>;\n"
        );
        assert_eq!(declared.matches(help).count(), 1, "{declared}");
        assert!(declared.contains("namespace notes"), "{declared}");

        for own in [
            "const help = async (asked) => `my own ${asked}`;",
            "async function help(asked) { return `my own ${asked}`; }",
        ] {
            let code = format!("{own}\nfinish(await help(\"notes\"));");
            assert_eq!(door.finished(NOTES, &code), "my own notes");
        }
    });
}

/// Code Mode's guide is of JavaScript and TypeScript. The closed screen of a Python program admits the calls of its
/// imports alone, and `help` is no verb to import.
#[test]
fn todays_limit_a_python_program_has_no_help() {
    live(PersonKind::Agent, |door| {
        let args = json!({"code": "answer = help()\n", "language": "python", "imports": [],
            "input": [], "framed": [], "source": "Vault"});
        let refused = door.call(NOTES, "codemode.execute", args);
        let word = &refused["error"]["data"]["word"];
        assert_eq!(*word, words::SCRIPT_REFUSED.as_str(), "{refused}");
    });
}

#[test]
fn a_trap_after_help_points_into_the_original_source_not_the_caller_surface() {
    live(PersonKind::Agent, |door| {
        let code = "await help();\n\n// after the call\nthrow new RangeError('outside');";
        let run = door.run(NOTES, "javascript", code);
        assert_eq!(run["state"]["Failed"]["word"], "host.code_guest_trapped");
        let said = text(&run);
        assert!(said.contains("RangeError: outside (at line 4:"), "{said}");
    });
}

#[test]
fn uncaught_refusal_through_caller_surface_preserves_user_line_and_column() {
    live(PersonKind::Agent, |door| {
        let code = "\nawait help(\"notes.archive\");";
        let run = door.run(NOTES, "javascript", code);
        assert_eq!(run["state"]["Failed"]["word"], "host.code_guest_trapped");
        let said = text(&run);
        assert!(said.starts_with("Denied: help.refused:"), "{said}");
        assert!(said.ends_with(" (at line 2:7)"), "{said}");
    });
}
