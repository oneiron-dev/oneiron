//! Exercise inline help through a real code runner and the MCP help tool under
//! the same seat and grants. Only the TypeScript diagnostics port is simulated.
use core_gate::core_body::part_b::people;
use core_gate::types::LocalPort;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_node::door::{self, OwnKey};
use host_node::forms::{Forms, WalkForms};
use host_node::{code_mode_guide, program::fenced_runner_with_forms};
use pack_code_mode::forms::{self, CheckerRequest, TypeDiagnostics};
use pack_code_mode::{checker, keys, verbs, words};
use proofs_host::{Build, Vault, models::id, program::wait_within};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const NOTES: &str = "notes";
const WRITES: &str = "writes";
const BLIND: &str = "blind";
const WALKS: &[WalkForms] = &[pack_notes::forms, pack_code_mode::forms];

fn place(label: &str) -> Place {
    Place::whole_world(id(label))
}

#[derive(Default)]
struct Declared(Mutex<Vec<String>>);

impl LocalPort for Declared {
    fn call(&self, _: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let request: CheckerRequest = forms::read(request).unwrap();
        self.0.lock().unwrap().push(request.declarations_dts);
        Ok(forms::encode(&TypeDiagnostics::default()))
    }
}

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

// Keep these vaults sequential. The Python readiness probe briefly inherits
// descriptors, including any other vault's keystore lock.
#[test]
fn help_in_a_program_is_the_text_of_the_help_tool() {
    for kind in [PersonKind::Agent, PersonKind::Human] {
        live(kind);
    }
}

fn live(kind: PersonKind) {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body());
    let mut v = Vault::open(build);
    v.install(&pack_notes::declaration());
    v.install(&pack_code_mode::declaration());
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
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, home),
        &people::ACCEPT,
    );
    let key = v.machine.folder().join("seat-key");
    let vault = v.host().gate().open_report().unwrap().vault;
    let enrol = OwnKey::make(&key)
        .unwrap()
        .enrol_args(vault, invited.person);
    let enrolled = v.owner_answer(people::ENROL_KEY, &enrol, home);
    v.done_or_confirmed(enrolled, &people::ENROL_KEY);
    if kind == PersonKind::Agent {
        v.name_agent(invited.person);
    }
    let seat = Holder::person(invited.person);
    for (at, more) in [
        (
            NOTES,
            &[
                powers::READ,
                pack_notes::verbs::FIND,
                pack_notes::verbs::LIST,
            ][..],
        ),
        (WRITES, &[powers::READ, pack_notes::verbs::CREATE]),
        (BLIND, &[]),
    ] {
        let given = [&[verbs::EXECUTE, verbs::RESUME][..], more].concat();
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
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    opening.forms = WALKS.to_vec();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &opening.compiled, WALKS);
    opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
    opening
        .ports
        .local
        .insert(checker::PORT, live.declared.clone());
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            proofs_host::open(opening)
                .serve_with_seats(&live.owner, Some(&live.seats))
                .unwrap();
        });
        wait_within(Duration::from_secs(30), "seat door", || {
            assert!(!server.is_finished());
            UnixStream::connect(&live.seats).ok().map(drop)
        });
        let _stop = Stop(live.owner.clone());
        live.set(keys::OUTSIDE_CODE_REVIEW, json!({"Bool": false}));
        compare_help(&live);
        if kind == PersonKind::Agent {
            language_and_source_mapping(&live);
            replay(&live);
            permissions_and_detail(&live);
        }
    });
}

fn done(mut reply: Value) -> Value {
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    reply["result"]["output"].take()
}

fn text(run: &Value) -> String {
    String::from_utf8(Vec::<u8>::deserialize(&run["output"]).unwrap()).unwrap()
}

impl Live {
    fn set(&self, key: Name, value: Value) {
        let args = json!({"key": key, "place": "Vault", "value": value});
        let params = json!({"verb": "setting.set", "args": args, "place": place(NOTES)});
        done(door::ask(&self.owner, "call", &params).unwrap());
    }

    fn call(&self, at: &str, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.key).unwrap();
        let params = json!({"verb": verb, "args": args, "place": place(at)});
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }

    fn execute(&self, at: &str, language: &str, code: &str, imports: &[&str]) -> Value {
        let args = json!({"code": code, "language": language, "imports": imports,
            "input": [], "framed": [], "source": "Vault"});
        self.call(at, "codemode.execute", args)
    }

    fn finished(&self, at: &str, language: &str, code: &str) -> String {
        let run = done(self.execute(at, language, code, &[]));
        assert_eq!(run["state"], "Finished", "{code}: {run}");
        assert_eq!(run["calls"], 0, "{code}: {run}");
        text(&run)
    }

    fn program(&self, at: &str, expression: &str) -> Said {
        let code = format!(
            "try {{
            finish(JSON.stringify([{expression}]));
        }} catch (e) {{
            if (!(e instanceof Denied)) throw e;
            finish(JSON.stringify([e.word, e.message]));
        }}"
        );
        let text = self.finished(at, "javascript", &code);
        let said: Vec<String> = serde_json::from_str(&text).unwrap();
        match said.as_slice() {
            [text] => Ok(text.clone()),
            [word, why] => Err((word.clone(), why.clone())),
            _ => panic!("unexpected help reply {said:?}"),
        }
    }

    fn tool(&self, at: &str, fields: Value) -> Said {
        let server = host_mcp::Server {
            door: self.seats.clone(),
            key: Some(OwnKey::open(&self.key).unwrap()),
            folder: None,
            place: Some(json!(place(at)).to_string()),
            forms: Forms::walked(WALKS),
        };
        let params = json!({"name": code_mode_guide::HELP_TOOL, "arguments": fields});
        let line = json!({"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":params});
        let reply = server.answer(&line.to_string()).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        if result["isError"] == true {
            let word = result["structuredContent"]["error"]["word"]
                .as_str()
                .unwrap();
            return Err((word.into(), text));
        }
        Ok(text)
    }

    #[track_caller]
    fn help(&self, at: &str, argument: Value) -> Said {
        let raw = argument.to_string();
        let fields = if argument.is_object() {
            argument
        } else {
            json!({"path": argument})
        };
        let said = self.program(at, &format!("await help({raw})"));
        assert_eq!(said, self.tool(at, fields), "{at} help({raw})");
        said
    }

    fn guide(&self, at: &str) -> (String, BTreeMap<String, Vec<String>>) {
        let text = self.program(at, "await help()").unwrap();
        assert_eq!(self.tool(at, json!({})), Ok(text.clone()));
        let listed = done(self.call(at, "pack.list_verbs", Value::Null));
        let mut branches = BTreeMap::<String, Vec<String>>::new();
        for item in listed
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["granted"] == true)
        {
            let name = item["name"].as_str().unwrap();
            let branch = name.split('.').next().unwrap();
            branches.entry(branch.into()).or_default().push(name.into());
        }
        let (_, lines) = text.rsplit_once("Granted verbs:\n").unwrap();
        let shown = lines
            .lines()
            .map(|line| entry(line, ": "))
            .collect::<Vec<_>>();
        let counts = branches
            .iter()
            .map(|(b, v)| format!("{b} ({})", v.len()))
            .collect::<Vec<_>>();
        assert_eq!(shown, counts);
        (text, branches)
    }
}

fn entry<'a>(line: &'a str, sep: &str) -> &'a str {
    let (name, words) = line.split_once(sep).unwrap();
    assert!(!words.is_empty(), "{line}");
    name
}

fn under(text: &str) -> Vec<&str> {
    text.lines().skip(1).map(|line| entry(line, " ")).collect()
}

fn compare_help(door: &Live) {
    let (told, grants) = door.guide(NOTES);
    let guide = code_mode_guide::lines().join("\n");
    assert!(told.starts_with(&guide));
    assert!(!told.contains("notes.archive"));
    for own in ["checkin.request_opening", "codemode.execute", "notes.find"] {
        assert!(grants.values().flatten().any(|name| name == own), "{own}");
    }
    let branches: Vec<_> = grants.keys().collect();
    let each = format!(
        "await (async () => {{
        const all = [];
        for (const branch of {branches:?}) all.push(await help(branch));
        return JSON.stringify(all);
    }})()"
    );
    let each: Vec<String> = serde_json::from_str(&door.program(NOTES, &each).unwrap()).unwrap();
    assert_eq!(each.len(), grants.len());
    for ((branch, mut expected), text) in grants.into_iter().zip(each) {
        assert_eq!(door.tool(NOTES, json!({"path": branch})).unwrap(), text);
        let mut listed = under(&text);
        listed.sort();
        expected.sort();
        assert_eq!(listed, expected, "{branch}");
    }

    let find = door.help(NOTES, json!("notes.find")).unwrap();
    for phrase in [
        "notes.find (reads): ",
        "\ntype Input = {\n",
        "\n  words: string; // ",
        "\ntype Output = {\n  excerpt: string;\n",
        "Its args are an object of the fields count, kind, words; required: words.",
        "await notes.find(input)",
    ] {
        assert!(find.contains(phrase), "{phrase}: {find}");
    }
    assert!(!find.contains(" input: {") && !find.contains("notes.form.found"));
    let raw = door
        .help(NOTES, json!({"path": "notes.find", "schema": true}))
        .unwrap();
    let (_, input) = raw.lines().next().unwrap().split_once(" input: ").unwrap();
    let schema: Value = serde_json::from_str(input).unwrap();
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["required"], json!(["words"]));
    assert_eq!(schema["properties"]["words"]["type"], "string");
    for field in ["words", "count", "kind"] {
        let description = schema["properties"][field]["description"].as_str().unwrap();
        assert!(!description.trim().is_empty(), "{field}");
    }
    let examples = guide
        .split('`')
        .filter(|part| part.contains("help("))
        .collect::<Vec<_>>();
    assert_eq!(examples.len(), 2);
    for (example, expected) in examples.into_iter().zip([told, find]) {
        assert_eq!(door.program(NOTES, example), Ok(expected), "{example}");
    }
    let undefined = door.program(NOTES, "await help(undefined)");
    assert!(undefined.is_ok());
    assert_eq!(undefined, door.tool(NOTES, json!({})));
    for argument in [
        json!(null),
        json!({}),
        json!(" "),
        json!("notes"),
        json!("checkin"),
        json!(" notes.list "),
        json!({"path":"notes.list"}),
        json!({"path":"notes.list","schema":false}),
        json!({"path":"notes.list","schema":null}),
        json!({"schema":true}),
        json!("grant.missing_power"),
        json!({"search":"FIND"}),
        json!({"search":"excerpt"}),
        json!({"search":"zebra"}),
    ] {
        door.help(NOTES, argument).unwrap();
    }
}

fn permissions_and_detail(door: &Live) {
    for argument in [
        json!("notes.archive"),
        json!("no.such.verb"),
        json!("note"),
        json!(5),
        json!(["notes"]),
        json!({"path":"notes.find","schema":1}),
        json!({"path":"notes","search":"find"}),
    ] {
        assert_eq!(door.help(NOTES, argument).unwrap_err().0, "help.refused");
    }
    door.guide(WRITES);
    let writes = door.help(WRITES, json!("notes")).unwrap();
    let verbs = under(&writes);
    assert!(verbs.contains(&"notes.create") && !verbs.contains(&"notes.find"));
    assert_eq!(
        door.help(WRITES, json!("notes.find")).unwrap_err().0,
        "help.refused"
    );
    assert_eq!(
        door.program(BLIND, "await help()").unwrap_err().0,
        "grant.missing_power"
    );

    let (before, _) = door.guide(NOTES);
    let named = |line: &&str| line.starts_with("notes.") || line.starts_with("codemode.");
    assert!(!before.lines().any(|line| named(&line)));
    door.set(
        keys::SETUP_DETAIL,
        json!({"Map":{"codemode":{"Text":"lines"},"notes.find":{"Text":"names"}}}),
    );
    let after = door.program(NOTES, "await help()");
    assert_eq!(after, door.tool(NOTES, json!({})));
    let after = after.unwrap();
    assert!(after.contains("\nnotes.find\n") && after.contains("\ncodemode.execute (writes): "));
    assert!(after.lines().filter(|line| !named(line)).eq(before.lines()));
}

fn replay(door: &Live) {
    let code = r#"
const before = await help("notes.find");
const plans = await notes.find({ words: "plan", kind: null, count: 1 });
const after = await help("notes.find");
const lists = await notes.list({ kind: null, count: 1 });
throw new Error(JSON.stringify([before === after, plans, lists, after]));
"#;
    let run = done(door.execute(NOTES, "javascript", code, &["notes.find", "notes.list"]));
    let told = door.tool(NOTES, json!({"path": "notes.find"})).unwrap();
    let why = format!("Error: {} (at line 6:11)", json!([true, [], [], told]));
    assert_eq!(text(&run), why);
    assert_eq!(run["calls"], 2);
    let again = done(door.call(NOTES, "codemode.resume", json!({"run": run["run"]})));
    assert_eq!(text(&again), why);
    assert_eq!(again["state"], run["state"]);
    assert_eq!(again["calls"], 2);
}

fn language_and_source_mapping(door: &Live) {
    let code = "const told: string = await help(\"notes.find\");\nfinish(told);";
    let tool = door.tool(NOTES, json!({"path":"notes.find"})).unwrap();
    assert_eq!(door.finished(NOTES, "typescript", code), tool);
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
        assert_eq!(door.finished(NOTES, "javascript", &code), "my own notes");
    }
    let refused = door.execute(NOTES, "python", "answer = help()\n", &[]);
    assert_eq!(
        refused["error"]["data"]["word"],
        words::SCRIPT_REFUSED.as_str()
    );

    let trap = |code| {
        let run = done(door.execute(NOTES, "javascript", code, &[]));
        assert_eq!(run["state"]["Failed"]["word"], "host.code_guest_trapped");
        text(&run)
    };
    let denied = "Denied: help.refused: no granted verb or branch \"notes.archive\"; ";
    let detail = trap("await help(\"notes.archive\");");
    assert!(detail.starts_with(denied), "{detail}");
    let mapped = trap("\nawait help(\"notes.archive\");");
    assert!(
        mapped.starts_with(denied) && mapped.ends_with(" (at line 2:7)"),
        "{mapped}"
    );
    let error = trap("await help();\n\n// after the call\nthrow new RangeError('outside');");
    assert!(error.contains("RangeError: outside (at line 4:"), "{error}");
}
