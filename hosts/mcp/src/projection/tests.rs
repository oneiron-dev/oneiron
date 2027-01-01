//! Code Mode and its fallback tool catalogue, checked over both MCP revisions.

use crate::{
    Replies, Server,
    door_tests::{
        Door, Wire,
        Wire::{Current, Legacy},
        pages,
    },
};
use host_node::forms::Forms;
use proofs_host::seats::shows;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const BOTH: [Wire; 2] = [Legacy, Current];

impl Door {
    fn run(&self) -> Value {
        let mut runs = self.calls();
        runs.retain(|call| {
            call["verb"]
                .as_str()
                .is_some_and(|v| v.starts_with("codemode."))
        });
        assert_eq!(runs.len(), 1, "one run reaches the door: {runs:?}");
        runs.remove(0)
    }
}

/// The core form memory.search_query lets the server walk this pack's input schema.
fn verbs() -> Value {
    let verb = |name: &str, input: &str, granted: bool| {
        json!({"name": name, "owner": "a", "power": "a.power", "writes": name == "notes.create",
               "input": input, "output": "a.form.output", "granted": granted})
    };
    json!([
        verb("codemode.execute", "memory.search_query", true),
        verb("codemode.resume", "codemode.form.run_named", true),
        verb("grant.give_role", "grant.role_args", false),
        verb("memory.search", "memory.search_query", true),
        verb("notes.archive", "notes.form.archive", false),
        verb("notes.create", "notes.form.create", true),
        verb("notes.find", "notes.form.find", true),
        verb("notesy.list", "notesy.form.list", true),
    ])
}

const NOT_GRANTED: [&str; 2] = ["grant.give_role", "notes.archive"];

fn verbs_with(changed: impl Fn(&mut Value) -> bool) -> Value {
    let mut verbs = verbs();
    verbs.as_array_mut().unwrap().retain_mut(changed);
    verbs
}

fn ran(output: &[u8]) -> Value {
    json!({"run": "01", "state": "Finished", "calls": 0, "output": output, "type_diagnostics": {}})
}

fn short_calls() -> [(&'static str, Value); 2] {
    [
        ("execute", json!({"code": "finish(input)"})),
        ("resume", json!({"run_ref": "01ab"})),
    ]
}

fn call(server: &Server, wire: Wire, tool: &str, arguments: Value) -> Value {
    wire.tool(server, &Replies::new(0), 1, tool, arguments)
}

fn setup(server: &Server, r: &Replies) -> String {
    let frame = Legacy.ask(server, r, 1, "initialize", json!({}));
    frame["result"]["instructions"].as_str().unwrap().to_owned()
}

fn text(answer: &Value) -> (bool, String) {
    let result = &answer["result"];
    let content = result["content"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"));
    assert_eq!(content.len(), 1, "{answer}");
    let text = content[0]["text"].as_str().unwrap().to_owned();
    (result["isError"].as_bool().unwrap(), text)
}

fn listed(server: &Server, replies: &Replies, wire: Wire) -> Vec<Value> {
    let mut frame = wire.ask(server, replies, 1, "tools/list", json!({}));
    serde_json::from_value(frame["result"]["tools"].take()).unwrap_or_else(|_| panic!("{frame}"))
}

fn names(tools: &[Value]) -> Vec<&str> {
    tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
}

#[test]
fn a_program_is_not_run_with_its_imports_unknown() {
    let door = Door::new(json!("no listing"), ran(b"ok"));
    let server = door.server();
    let named = json!({"code": "await notes.find({})"});
    for speak in BOTH {
        let answer = call(&server, speak, "execute", named.clone());
        let why = answer["error"]["message"].as_str().unwrap_or_default();
        assert!(why.contains("imports"), "{answer}");
        let calls = door.calls();
        assert!(calls.iter().all(|c| c["verb"] == "pack.list_verbs"));
        // Code that names nothing dotted has no import to look for.
        let answer = call(&server, speak, "execute", json!({"code": "finish(input)"}));
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        assert_eq!(door.run()["args"]["imports"], json!([]));
    }
}

#[test]
fn cm1_mcp_surface_skill_or_record_source_without_code_fills_all_granted_imports() {
    let mut listing = verbs();
    let list = listing.as_array_mut().unwrap();
    list.reverse();
    list.push(list[0].clone());
    let door = Door::new(listing, ran(b"ok"));
    let server = door.server();
    let granted = json!([
        "codemode.execute",
        "codemode.resume",
        "memory.search",
        "notes.create",
        "notes.find",
        "notesy.list"
    ]);
    for source in [
        json!({"Skill": {"skill": "01ab"}}),
        json!({"Record": {"record": "02cd"}}),
    ] {
        for speak in BOTH {
            let answer = call(&server, speak, "execute", json!({"source": source}));
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            let args = &door.run()["args"];
            assert_eq!(args["source"], source);
            assert_eq!(args["code"], "");
            assert_eq!(args["imports"], granted);
        }
    }
}

#[test]
fn execute_infers_only_live_imports_and_preserves_the_program_bytes() {
    let door = Door::new(verbs(), ran(b"ok"));
    let server = door.server();
    let check = |arguments: Value| {
        for wire in BOTH {
            let answer = call(&server, wire, "execute", arguments.clone());
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            let args = &door.run()["args"];
            assert_eq!(args["imports"], json!(["notes.find"]), "{arguments}");
            assert_eq!(args["code"], arguments["code"]);
        }
    };
    for before in ["", " ", "\n  "] {
        for after in ["", " ", "\n  "] {
            for tail in ["", ". call"] {
                let call = format!("notes{before}.{after}find{tail}({{words:'cedar'}})");
                for code in [
                    format!("const hits = await {call}; finish(String(hits.length));"),
                    format!("// Look through my notes.\n{call}"),
                ] {
                    check(json!({"code":code}));
                }
            }
        }
    }
    for code in [
        "// notes.create({})\nnotes.find({})",
        "/* notes.create({});\n   notes.archive({}) */ notes.find({})",
        "const at = 'https://a.b'; notes.find({}) // notes.create({})",
        "const at = \"\\\"//\"; notes.find({}) // notes.create({})",
        "const at = `//${host}//`; notes.find({}) // notes.create({})",
        "finish(`${/* } */ {n: await notes. find({})}.n}//${1}`) // notes.create({})",
        "input.replace(/^https?:\\/\\//, ''); notes.find({}) // notes.create({})",
        "const quoted = /[/*'\"`]/.test(input); notes.find({}) // notes.create({})",
        "() => { return /\\//.test(input) }; notes.find({}) // notes.create({})",
        "const half = (a + b) / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const rate = made.new / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const half = sum! / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const half = n++ / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const s = \"first\\\r\n// still in string\"; notes.find({}) // notes.create({})",
        "const s = 'first\\\r\n// still in string'; notes.find({}) // notes.create({})",
        "const s = \"first\\\\\\\r\n// still in string\"; notes.find({}) // notes.create({})",
        "const s = \"a\\\r\n//b\\\r\n\\\"//c\"; notes.find({}) // notes.create({})",
        "const s = \"first\\\\\r\n// notes.create({})\nnotes.find({})",
        "const s = \"first\\\r\"; notes.find({}) // notes.create({})",
        "for await (const x of items()) /[/*]/.test(x); notes.find({})",
        "for\n  await(const x of items()) /[/*]/.test(x); notes.find({})",
        "for/* each */await /* of */ (const x of items()) /[/*]/.test(x); notes.find({})",
    ] {
        check(json!({"code":code}));
    }
    for code in [
        "# Look.\nnotes.find('a')",
        "# notes.create('a')\nnotes.find('#') # notes.create('a')",
        "half = 1 // len(notes. find('a'))",
        "a. notes. create('a')\nnotes.find('a')",
        "s = \"first\\\r\n# still in string\"\nnotes.find('a') # notes.create('b')",
        "s = 'first\\\r\n# still in string'\nnotes.find('a') # notes.create('b')",
        "s = \"\"\"first\n# last\"\"\"; notes.find('a')",
        "s = '''first\n# last'''; notes.find('a')",
        "s = r'''first\\'''\n# last'''; notes.find('a') # notes.create('b')",
        "s = f\"\"\"{input}\\\"\"\"\n# last\"\"\"; notes.find('a')",
        "s = b'''first\n# last'''; notes.find('a')",
        "s = u\"\"\"first\n# last\"\"\"; notes.find('a')",
    ] {
        check(json!({"code":code,"language":"python"}));
    }
}

#[test]
fn cm1_mcp_surface_finished_empty_output_hints_finish_and_omits_python_language() {
    let words = "caf\u{e9} \u{96ea} \"\n";
    let bytes = json!(words.as_bytes());
    let program = |input: Value| json!({"code": "finish(input)", "input": input, "imports": []});
    let named = json!({"run_ref": "01"});
    for (output, shown, told) in [
        (words.as_bytes(), json!(words), words),
        (
            b"".as_slice(),
            json!(""),
            "(finished with no output; call finish(text) to return output)",
        ),
        (&[0xff, 0x00, 0x41], json!([0xff, 0x00, 0x41]), "[255,0,65]"),
    ] {
        let door = Door::new(verbs(), ran(output));
        let server = door.server();
        for speak in BOTH {
            let tools = listed(&server, &Replies::new(0), speak);
            let execute = tools.iter().find(|t| t["name"] == "execute").unwrap();
            let language = &execute["inputSchema"]["properties"]["language"];
            assert_eq!(language["enum"], json!(["javascript", "typescript"]));
            assert!(!language.to_string().contains("python"), "{language}");
            for (tool, arguments) in short_calls().into_iter().chain([
                ("execute", program(json!(words))),
                ("resume", named.clone()),
            ]) {
                let answer = call(&server, speak, tool, arguments);
                let copy = &answer["result"]["structuredContent"];
                assert_eq!(copy["output"]["output"], shown, "{tool}: {answer}");
                assert_eq!(copy["output"]["state"], "Finished");
                assert_eq!(text(&answer), (false, told.to_owned()), "{tool}: {answer}");
            }
            for (verb, arguments) in [
                ("codemode.execute", program(bytes.clone())),
                ("codemode.resume", json!({"run": "01"})),
            ] {
                for tool in [verb.to_owned(), verb.replace('.', "_")] {
                    let answer = call(&server, speak, &tool, json!({"args": arguments}));
                    let copy = &answer["result"]["structuredContent"]["output"];
                    assert_eq!(copy["output"], json!(output), "{tool}: {answer}");
                    let text: Value = serde_json::from_str(&text(&answer).1).unwrap();
                    let copy = &answer["result"]["structuredContent"];
                    assert_eq!(text, *copy, "both copies say the same");
                }
            }
        }
    }
    let door = Door::new(verbs(), ran(b""));
    let server = door.server();
    for (input, told) in [
        (json!(words), bytes.clone()),
        (json!(""), json!([])),
        (bytes.clone(), bytes.clone()),
        (json!([]), json!([])),
    ] {
        call(&server, Legacy, "execute", program(input));
        assert_eq!(door.run()["args"]["input"], told);
    }
    // A direct call keeps the JSON it was given: only the short names translate.
    let direct = json!({"args": program(json!(words))});
    call(&server, Legacy, "codemode_execute", direct.clone());
    assert_eq!(door.run()["args"], direct["args"]);
}

#[test]
fn cm1_mcp_surface_failed_and_expired_set_is_error_and_include_output_text() {
    let message = "Error: missing field `words`\n    at notes.find";
    for (state, failed, description) in [
        (
            json!({"Failed":{"word":"host.code_guest_trapped"}}),
            true,
            "Failed\nword: host.code_guest_trapped",
        ),
        (
            json!({"Failed":{"word":"codemode.diverged"}}),
            true,
            "Failed\nword: codemode.diverged",
        ),
        (
            json!({"EndedOnHeld":{"held":"02cd"}}),
            false,
            "EndedOnHeld\nheld: 02cd",
        ),
        (json!({"EndedOnHeld":{"held":null}}), false, "EndedOnHeld"),
        (json!("AwaitingReview"), false, "AwaitingReview"),
        (json!("Expired"), true, "Expired"),
        (json!("Running"), false, "Running"),
    ] {
        for output in ["", message] {
            let mut copy = json!({
                "answer":"done","receipt":{"id":"r1","end":"Applied"},
                "output":{"run":"01ab","state":state,"calls":2,"output":output.as_bytes(),"type_diagnostics":{}}
            });
            let door = Door::answering(verbs(), json!({"result":copy}));
            let s = door.server();
            let mut expected = format!("state: {description}\nrun: 01ab");
            if failed && !output.is_empty() {
                expected += &format!("\nerror: {message}");
            }
            for wire in BOTH {
                let whole = call(&s, wire, "codemode.resume", json!({"args":{"run":"01ab"}}));
                copy["output"]["output"] = json!(output.as_bytes());
                assert_eq!(whole["result"]["structuredContent"], copy);
                assert_eq!(
                    serde_json::from_str::<Value>(&text(&whole).1).unwrap(),
                    copy
                );
                copy["output"]["output"] = json!(output);
                for (tool, args) in short_calls() {
                    let answer = call(&s, wire, tool, args);
                    assert_eq!(text(&answer), (failed, expected.clone()), "{tool}");
                    assert_eq!(answer["result"]["structuredContent"], copy, "{tool}");
                }
            }
        }
    }
}

#[test]
fn a_call_held_or_refused_says_so_and_a_resume_names_its_run() {
    let held = json!({"answer": "held", "held": "02cd", "receipt": {"id": "r1", "end": "Held"}});
    let why = "refused (codemode.run_ended): the run has ended";
    let error = json!({"code": 1, "message": why, "data": {"word": "codemode.run_ended"}});
    let refused = json!({"error": error});
    for (answer, copy, failed, told) in [
        (
            json!({"result": held}),
            &held,
            false,
            "state: held\nheld: 02cd".to_owned(),
        ),
        (
            refused.clone(),
            &refused,
            true,
            format!("state: refused\nerror: {why}"),
        ),
    ] {
        let door = Door::answering(verbs(), answer);
        let server = door.server();
        for speak in BOTH {
            for (tool, arguments) in short_calls() {
                let run = if tool == "resume" { "\nrun: 01ab" } else { "" };
                let answer = call(&server, speak, tool, arguments);
                assert_eq!(text(&answer), (failed, format!("{told}{run}")), "{tool}");
                assert_eq!(answer["result"]["structuredContent"], *copy, "{tool}");
            }
        }
    }
}

#[test]
fn a_call_the_door_did_not_answer_leaves_its_run_unknown() {
    let gone = crate::door_tests::server();
    for speak in BOTH {
        for (tool, arguments) in short_calls() {
            let run = if tool == "resume" { "\nrun: 01ab" } else { "" };
            let answer = call(&gone, speak, tool, arguments);
            let why = answer["result"]["structuredContent"]["error"]["message"].as_str();
            let why = why.unwrap_or_else(|| panic!("{answer}"));
            assert!(why.starts_with("host.door: "), "{why}");
            let told = format!("state: unknown\nerror: {why}{run}");
            assert_eq!(text(&answer), (true, told), "{tool}");
        }
    }
}

#[test]
fn a_board_not_delivered_with_run_text_is_still_due_on_the_next_structured_reply() {
    let marker = "[reply_more: 9 bytes left, cursor r1-x@3: ";
    for output in [
        "word ".repeat(84),
        marker.repeat(420 / marker.len()),
        "café \"\n".repeat(300),
    ] {
        let door = Door::new(verbs(), ran(output.as_bytes()));
        let server = door.at(json!({}));
        for wire in BOTH {
            for (tool, args) in short_calls() {
                let mut r = Replies::new(700);
                let ask =
                    |r: &Replies| wire.tool(&server, r, 1, tool, args.clone())["result"].take();
                let first = ask(&r);
                assert!(first.get("structuredContent").is_none());
                assert_eq!(first["isError"], false);
                if output.len() > r.budget {
                    let (joined, parts) = pages(first, |cursor| {
                        wire.more(&server, &r, 1, cursor)["result"].take()
                    });
                    assert!(parts.len() > 1);
                    assert_eq!(joined, output);
                } else {
                    assert_eq!(crate::door_tests::text(&first), output);
                }
                r.budget = 0;
                for keyframe in [Some("one task"), None] {
                    let result = ask(&r);
                    assert_eq!(result["isError"], false);
                    assert_eq!(crate::door_tests::text(&result), output);
                    assert!(result["structuredContent"].is_object());
                    assert_eq!(
                        result["structuredContent"]["board"]["keyframe"].as_str(),
                        keyframe
                    );
                }
            }
            let dotted = call(
                &server,
                wire,
                "codemode_resume",
                json!({"args":{"run":"01"}}),
            );
            let copy = &dotted["result"]["structuredContent"];
            assert_eq!(copy["board"]["keyframe"], "one task");
            assert_eq!(
                &serde_json::from_str::<Value>(&text(&dotted).1).unwrap(),
                copy
            );
        }
    }
}

#[test]
fn tools_and_help_follow_granted_code_mode_and_selected_packs() {
    let ready = Door::new(verbs(), ran(b"ok"));
    let absent = Door::new(
        verbs_with(|v| !v["name"].as_str().unwrap().starts_with("codemode.")),
        Value::Null,
    );
    let disabled = |resume| {
        Door::new(
            verbs_with(|v| {
                match v["name"].as_str() {
                    Some("codemode.execute") => v["granted"] = json!(false),
                    Some("codemode.resume") => v["granted"] = json!(resume),
                    _ => {}
                }
                true
            }),
            json!({"ok":true}),
        )
    };
    let neither = disabled(false);
    let resume = disabled(true);
    let short = Replies::new(0);
    for wire in BOTH {
        for (selection, flat) in [
            (&[][..], &[][..]),
            (&["notes.find"], &["notes_find"]),
            (&["notes"], &["notes_create", "notes_find"]),
            (
                &["memory.search", "notesy"],
                &["memory_search", "notesy_list"],
            ),
            (
                &["codemode.execute", "notes"],
                &["codemode_execute", "notes_create", "notes_find"],
            ),
        ] {
            let r = Replies::new(0).with_exposed_tools(selection.iter().copied());
            let s = ready.server();
            let tools = listed(&s, &r, wire);
            let mut expected = flat.to_vec();
            expected.extend(["execute", "help", "reply_more", "resume"]);
            expected.sort();
            assert_eq!(names(&tools), expected, "{selection:?}");
            let entry = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();
            let execute = &entry("execute")["inputSchema"];
            shows(
                execute,
                json!({"required":["code"],
                "properties":{"limit":{},"tables":{},"place":{},"call":{}}}),
            );
            let help = entry("help");
            assert_eq!(help["_meta"], json!({"server":true}));
            assert_eq!(help["annotations"], json!({"readOnlyHint":true}));
            assert!(
                help["description"]
                    .as_str()
                    .unwrap()
                    .starts_with("Read this first")
            );
            shows(
                help,
                json!({"inputSchema":{"properties":{
                    "path":{"type":"string"},"search":{"type":"string"},"schema":{"type":"boolean"}
                }}}),
            );
            assert!(help["inputSchema"].get("required").is_none());
            let (failed, guide) = text(&wire.tool(&s, &r, 1, "help", json!({})));
            assert!(
                !failed && guide.contains("notes.find") && !guide.contains("notes.archive"),
                "{guide}"
            );
            assert!(guide.contains("\nnotes (2): ") && guide.contains("\nmemory (1): "));
            assert!(!guide.contains("\nnotes.create\n"));
            let instructions = setup(&s, &r);
            assert_eq!(
                instructions.contains("Code Mode's own tools are listed too"),
                !selection.is_empty()
            );
            assert!(!instructions.contains("no tool `help`"));
            ready.calls();
            let run = wire.tool(&s, &r, 1, "execute", json!({"code":"finish(input)"}));
            assert!(!text(&run).0);
            assert_eq!(ready.run()["verb"], "codemode.execute");
            unknown_names(&s, &r, wire);
        }

        for door in [&absent, &resume, &neither] {
            let s = door.server();
            let tools = listed(&s, &short, wire);
            assert_eq!(names(&tools), ["call", "help", "reply_more"]);
            assert!(
                tools[1]["description"]
                    .as_str()
                    .unwrap()
                    .starts_with("Code Mode is off")
            );
            let schema = &tools[0]["inputSchema"];
            shows(
                schema,
                json!({"required":["verb"],
                "properties":{"verb":{"type":"string"},"args":{},"place":{},"call":{},"view":{}}}),
            );
            let props = &schema["properties"];
            assert!(props["args"].get("type").is_none());
            assert!(
                props["args"]["description"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            let all = help(&s, wire, json!({})).unwrap();
            assert!(all.contains("Code Mode is off") && all.contains("call(verb, args)"));
            assert!(
                all.contains("notes.find")
                    && all.contains("memory.search")
                    && all.contains("\nnotes.create\n")
            );
            for hidden in ["notes.archive", "codemode.execute", "\nnotes (2): "] {
                assert!(!all.contains(hidden));
            }
            let found = help(&s, wire, json!({"search":"NOTES"})).unwrap();
            assert!(
                found.contains("notes.find")
                    && !found.contains("memory.search")
                    && !found.contains("notes.archive")
            );
            assert!(setup(&s, &short).contains("Code Mode is off"));
            unknown_names(&s, &short, wire);
            door.calls();
            let answer = call(&s, wire, "call", json!({"verb":"notes.find","args":{}}));
            assert_eq!(answer["result"]["isError"], false);
            assert!(door.calls().iter().any(|p| p["verb"] == "notes.find"));
        }
        let r = Replies::new(0).with_exposed_tools(["notes"]);
        let s = absent.server();
        assert_eq!(
            names(&listed(&s, &r, wire)),
            ["notes_create", "notes_find", "reply_more"]
        );
        assert!(!setup(&s, &r).contains("Code Mode's own tools"));
    }
}

fn unknown_names(s: &Server, r: &Replies, wire: Wire) {
    let error = |name: &str| wire.tool(s, r, 1, name, json!({}))["error"].take();
    let first = error("helper");
    assert_eq!(first["code"], -32602);
    let message = first["message"].as_str().unwrap();
    assert_eq!(
        message.replace("helper", "helpers"),
        error("helpers")["message"]
    );
}

fn bare_reader() -> (proofs_host::seats::Served, Server) {
    let home = proofs_host::seats::Served::opening_bare(|_| {});
    home.never_ask();
    let seat = home.seat("reader");
    home.give(seat.holder(), &["memory.read"]);
    let server = Server {
        door: home.seats.clone(),
        key: Some(seat.key()),
        folder: None,
        place: Some(home.place.to_string()),
        forms: Forms::walked(&[]),
    };
    (home, server)
}

#[test]
fn call_help_single_verb_includes_parseable_schema_example() {
    let (_home, server) = bare_reader();
    for (name, args) in [
        ("memory.search", json!({"tables": ["<text>"], "limit": 0})),
        (
            "scope.read_roster",
            json!({"of": "<id>", "within": {}, "labels": false}),
        ),
        ("grant.badges", json!({"kind": "Person", "id": "<id>"})),
        ("setting.list", Value::Null),
    ] {
        for speak in BOTH {
            let (failed, help) = text(&call(&server, speak, "help", json!({"path": name})));
            assert!(!failed, "{help}");
            let (input, example) = help.split_once("\ncall: ").unwrap();
            assert!(input.contains(&format!("{name} input: ")), "{input}");
            let envelope: Value = serde_json::from_str(example).unwrap();
            assert_eq!(envelope["verb"], name);
            assert_eq!(envelope["view"], "model");
            assert_eq!(envelope.get("args"), Some(&args), "{input}");
        }
    }
}

#[test]
fn indirect_calls_preserve_the_same_argument_shapes_as_direct_calls() {
    let key = "pack.hold_code_until_its_tests_pass";
    let query = json!({"words":"quince", "tables":["memory.record"], "limit":1});
    let (_home, server) = bare_reader();
    for speak in BOTH {
        for (tool, args) in [
            ("call", json!({"verb":"scope.make_room"})),
            ("scope_make_room", json!({})),
        ] {
            let denied = call(&server, speak, tool, args);
            assert_eq!(denied["result"]["isError"], true);
            assert_eq!(
                proofs_host::program::word(&denied["result"]["structuredContent"]),
                "grant.missing_power"
            );
        }
        let checked = |verb: &str, tool: &str, args: Value| {
            let indirect = call(&server, speak, "call", json!({"verb":verb,"args":args}));
            let direct = call(&server, speak, tool, json!({"args":args}));
            for reply in [&indirect, &direct] {
                let result = &reply["result"];
                assert_eq!(result["isError"], false, "{reply}");
                assert_eq!(result["structuredContent"]["answer"], "done", "{reply}");
            }
            let output = &direct["result"]["structuredContent"]["output"];
            assert_eq!(
                output, &indirect["result"]["structuredContent"]["output"],
                "{verb}"
            );
            output.clone()
        };
        assert_eq!(
            checked("setting.read", "setting_read", json!(key))["key"],
            key
        );
        assert!(checked("memory.search", "memory_search", json!(query.to_string())).is_array());
        assert!(checked("memory.search", "memory_search", query.clone()).is_array());
        let list = checked("setting.list", "setting_list", Value::Null);
        assert!(list.as_array().is_some_and(|rows| !rows.is_empty()));
    }
}

#[test]
fn a_scope_is_limited_before_and_after_expanding_packs() {
    use super::MAX_EXPOSED_TOOLS;
    let verbs: Vec<_> = (0..=MAX_EXPOSED_TOOLS)
        .map(|i| json!({"name": format!("notes.read{i}"), "granted": true}))
        .collect();
    let selectors = verbs
        .iter()
        .take(MAX_EXPOSED_TOOLS)
        .map(|v| v["name"].as_str().unwrap());
    let exact = Replies::new(0).with_exposed_tools(selectors.clone());
    let excess = Replies::new(0).with_exposed_tools(selectors.chain(["other"]));
    let pack = Replies::new(0).with_exposed_tools(["notes"]);
    let door = Door::new(Value::Array(verbs), Value::Null);
    let server = door.server();
    let tools = listed(&server, &exact.shared(), Legacy);
    assert_eq!(tools.len(), MAX_EXPOSED_TOOLS + 1); // plus reply_more
    for scope in [&excess, &pack] {
        let reply = Legacy.ask(&server, scope, 1, "tools/list", json!({}));
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
}

fn help(server: &Server, wire: Wire, arguments: Value) -> Result<String, String> {
    let reply = call(server, wire, "help", arguments);
    let (failed, text) = text(&reply);
    if failed {
        let expected = json!({"word":"help.refused","message":text});
        assert_eq!(reply["result"]["structuredContent"]["error"], expected);
        Err(text)
    } else {
        Ok(text)
    }
}

#[test]
fn help_shows_the_verbs_granted_and_no_other() {
    let door = Door::new(verbs(), Value::Null);
    let server = door.server();
    let setup = setup(&server, &Replies::new(0));
    door.calls();
    for wire in BOTH {
        let ask = |args| help(&server, wire, args);
        let all = ask(json!({})).unwrap();
        assert!(setup.ends_with(&all), "{setup}");
        let (_, list) = all.split_once("Granted verbs:\n").unwrap();
        let branches = [
            "codemode (2): ",
            "memory (1): ",
            "notes (2): ",
            "notes.find (reads): ",
            "notesy (1): ",
        ];
        assert_eq!(list.lines().count(), branches.len(), "{all}");
        for (line, start) in list.lines().zip(branches) {
            assert!(line.len() > start.len() && line.starts_with(start), "{all}");
        }
        for blank in [
            json!({"path":""}),
            json!({"search":" "}),
            json!({"path":"","search":null}),
            json!({"path":null,"search":" "}),
            json!({"args":{}}),
            json!({"place":{}}),
            json!({"schema":true}),
        ] {
            assert_eq!(ask(blank).unwrap(), all);
        }
        let one = ask(json!({"path":"memory.search"})).unwrap();
        assert!(one.starts_with("memory.search (reads): "), "{one}");
        assert!(one.contains("required: tables, limit"), "{one}");
        for shown in [all, one, ask(json!({"search":"e"})).unwrap()] {
            for hidden in NOT_GRANTED {
                assert!(!shown.contains(hidden), "{hidden} in {shown}");
            }
        }
        for (args, expected) in [
            (json!({"path":"notes"}), &["notes.create", "notes.find"][..]),
            (
                json!({"path":"notes","search":null}),
                &["notes.create", "notes.find"],
            ),
            (
                json!({"path":" codemode "}),
                &["codemode.execute", "codemode.resume"],
            ),
            (json!({"search":"NoTes.F"}), &["notes.find"]),
            (json!({"search":"find note"}), &["notes.find"]),
            (json!({"args":{"search":"search"}}), &["memory.search"]),
        ] {
            let answer = ask(args).unwrap();
            let mut lines = answer.lines();
            let heading = lines.next().unwrap();
            if expected[0] == "notes.create" {
                assert!(heading.starts_with("Granted verbs under notes:"));
            }
            let found: BTreeSet<_> = lines.map(|l| l.split(' ').next().unwrap()).collect();
            assert_eq!(found, expected.iter().copied().collect(), "{answer}");
        }
        let word = ask(json!({"path":"grant.missing_power"})).unwrap();
        assert!(word.starts_with("grant.missing_power is "), "{word}");
        let tops = "codemode, memory, notes, notesy";
        assert!(ask(json!({"search":"archive"})).unwrap().contains(tops));
        let unknown = ask(json!({"path":"no.such"})).unwrap_err();
        assert!(unknown.contains(tops));
        for path in [
            "grant.give_role",
            "notes.archive",
            "grant",
            "note",
            "notes.find.x",
            "x",
        ] {
            let why = ask(json!({"path":path})).unwrap_err();
            assert_eq!(why.replace(&format!("{path:?}"), "\"no.such\""), unknown);
        }
        let both = "give only one of path and search";
        let path = "path is a text; it was given a number";
        let search = "search is a text; it was given a list";
        for (wrong, expected) in [
            (json!({"path":"notes","search":"find"}), both),
            (json!({"path":"notes","search":""}), both),
            (json!({"path":"","search":"find"}), both),
            (json!({"path":"notes","search":" \n"}), both),
            (json!({"path":"","search":""}), both),
            (json!({"args":{"path":"notes","search":""}}), both),
            (json!({"path":5}), path),
            (json!({"path":5,"search":""}), path),
            (json!({"search":["find"]}), search),
            (json!({"path":"","search":["find"]}), search),
            (
                json!({"path":"notes","schema":"true"}),
                "schema is a boolean; it was given a text",
            ),
        ] {
            assert_eq!(ask(wrong).unwrap_err(), format!("help.refused: {expected}"));
        }
        let asked = door.calls();
        let reads = |c: &Value| c["verb"] == "pack.list_verbs" || c["verb"] == "setting.read";
        assert!(!asked.is_empty() && asked.iter().all(reads), "{asked:?}");
    }
}

#[test]
fn help_exact_paths_expose_only_walked_input_schemas() {
    let mut listing = verbs();
    listing.as_array_mut().unwrap().push(json!({
        "name":"pack.list_catalogue","owner":"pack","power":"memory.read","writes":false,
        "input":"pack.nothing","output":"pack.catalogue","granted":true}));
    let door = Door::new(listing, Value::Null);
    let server = door.server();
    for wire in BOTH {
        let ask =
            |path: &str, schema: Value| help(&server, wire, json!({"path":path,"schema":schema}));
        for schema in [Value::Null, json!(true)] {
            let why = "help.refused: input schema for notes.find (notes.form.find) is not available \
                       in this server's walked forms";
            assert_eq!(ask("notes.find", schema).unwrap_err(), why);
        }
        for (verb, form, input) in [
            ("memory.search", "memory.search_query", "input"),
            ("pack.list_catalogue", "pack.nothing", "null"),
        ] {
            let form = host_node::forms::form_name(form).unwrap();
            let schema = server.forms.schema(&form).unwrap();
            let raw = format!(" input: {schema}\n");
            for requested in [Value::Null, json!(false), json!(true)] {
                let shown = requested == true;
                let text = ask(verb, requested).unwrap();
                for part in [
                    "\ntype Input = ",
                    "\ntype Output = ",
                    &format!("await {verb}({input})."),
                    &format!("__callVerb(\"{verb}\", {input})."),
                ] {
                    assert!(text.contains(part), "{part} absent from {text}");
                }
                assert_eq!(text.contains(&raw), shown, "{text}");
                assert_eq!(text.contains(" input: {"), shown, "{text}");
                if verb == "memory.search" {
                    let marker = "__callVerb(\"memory.search\", input). Its args are an object of the fields ";
                    let (_, listed) = text.split_once(marker).unwrap();
                    let (fields, _) = listed.split_once("; required: ").unwrap();
                    let names: BTreeSet<_> = fields.split(", ").collect();
                    let walked = schema["properties"].as_object().unwrap();
                    assert_eq!(names, walked.keys().map(String::as_str).collect());
                    for name in ["tables", "limit", "words", "vector"] {
                        assert!(names.contains(name), "{fields}");
                    }
                }
            }
        }
    }
}

#[test]
fn initialize_stays_under_8000_bytes_with_every_pack_granted() {
    let mut listing = verbs();
    let list = listing.as_array_mut().unwrap();
    let names = (0..700).map(|at| format!("pack{}.read{at}", at % 100));
    for name in names.chain(["talk.turn.post".to_owned()]) {
        list.push(
            json!({"name": name, "owner": "a", "power": "a.power", "writes": false,
                         "input": "a.form.input", "output": "a.form.output", "granted": true}),
        );
    }
    let door = Door::new(listing, Value::Null);
    let server = door.server();
    for scope in [&[][..], &["notes"]] {
        let replies = Replies::new(100_000).with_exposed_tools(scope.iter().copied());
        let setup = setup(&server, &replies);
        assert!(setup.contains("ASKS the Owner") && setup.contains("\npack99 (7)"));
        assert!(setup.len() <= 8_000, "{} bytes: {setup}", setup.len());
    }
}
