//! The short Code Mode tools: `execute` takes code alone or a saved source, the pair speaks text
//! where the bytes are text, and `help` shows a seat the verbs its Grant gives and no other. A
//! finished run shows its output alone or a hint if empty; other runs show the state, error and id.
//!
//! The door is a stand-in: it lists the verbs it is handed, answers every other call with one output
//! and keeps what it was told. Legacy messages and those of revision 2026-07-28 reach a tool by paths
//! of their own, so each check speaks both.

use super::super::{Replies, Server};
use super::Forms;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

struct Door {
    at: PathBuf,
    told: Receiver<Value>,
}

impl Door {
    fn new(verbs: Value, output: Value) -> Door {
        Door::answering(verbs, json!({"result": done(&output)}))
    }

    /// A door that answers every other call with `answer`, a result or an error as the Gate gives it. A
    /// server with a place finds a task board here, which has not changed for a reader who names its frame.
    fn answering(verbs: Value, answer: Value) -> Door {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let at = std::env::temp_dir().join(format!("host-mcp-short-{}-{made}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).unwrap();
        let (tell, told) = channel();
        let detail = json!({"value": {"Map": {"notes.find": {"Text": "lines"}}}});
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() {
                    continue;
                }
                let request: Value = serde_json::from_str(&line).unwrap_or_default();
                let params = &request["params"];
                let mut answer = match params["verb"].as_str() {
                    Some("pack.list_verbs") => json!({"result": done(&verbs)}),
                    Some("setting.read") => json!({"result": done(&detail)}),
                    Some("board.frame.build") => {
                        json!({"result": done(&board(&params["args"]["base"]))})
                    }
                    _ => answer.clone(),
                };
                // The client's beat before each request is answered, not told.
                if request["method"] == "call" {
                    let _ = tell.send(request["params"].clone());
                }
                answer["jsonrpc"] = json!("2.0");
                answer["id"] = json!(1);
                let _ = writeln!(&stream, "{answer}");
            }
        });
        Door { at, told }
    }

    fn server(&self) -> Server {
        Server {
            door: self.at.clone(),
            key: None,
            folder: None,
            place: None,
            forms: Forms::walked(&[]),
        }
    }

    /// Every call the door was told since it was last asked.
    fn calls(&self) -> Vec<Value> {
        self.told.try_iter().collect()
    }

    /// The one run among them.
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

impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.at);
    }
}

fn done(output: &Value) -> Value {
    json!({"answer": "done", "output": output})
}

/// The one frame of the stand-in's board: whole, or no change of it to a reader who has it.
fn board(base: &Value) -> Value {
    let delta = (!base.is_null()).then(|| json!({"base": base, "lines": []}));
    json!({"frame": "f1", "none": false, "state_text": "one task", "sections": [], "delta": delta,
           "cut": {"sections_left_out": []}})
}

/// The verbs in force as the Gate lists them to a seat that runs code, searches and works on notes.
/// `memory.search_query` is a core form this crate can walk, so it stands in for the pack's own.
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

/// The listing with `changed` applied to each verb.
fn verbs_with(changed: impl Fn(&mut Value) -> bool) -> Value {
    let mut verbs = verbs();
    verbs.as_array_mut().unwrap().retain_mut(changed);
    verbs
}

/// A run's answer as the door gives it, its output a list of bytes.
fn ran(output: &[u8]) -> Value {
    json!({"run": "01", "state": "Finished", "calls": 0, "output": output, "type_diagnostics": {}})
}

/// The same of a run that did not finish: it has no output.
fn stopped(state: Value) -> Value {
    json!({"run": "01ab", "state": state, "calls": 2, "output": [], "type_diagnostics": {}})
}

/// A call of each short tool; the run `resume` is asked for is that of [`stopped`].
fn short_calls() -> [(&'static str, Value); 2] {
    [
        ("execute", json!({"code": "finish(input)"})),
        ("resume", json!({"run_ref": "01ab"})),
    ]
}

type Speak = fn(&str, Value) -> String;

fn legacy(method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()
}

fn current(method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    legacy(method, params)
}

const BOTH: [Speak; 2] = [legacy, current];

/// The answer to one line, which is never longer than the budget.
fn said(server: &Server, replies: &Replies, line: &str) -> Value {
    let answer = server.answer_within(replies, line).unwrap();
    assert!(
        replies.budget == 0 || answer.len() <= replies.budget,
        "{} bytes over the budget {}: {answer}",
        answer.len(),
        replies.budget
    );
    serde_json::from_str(&answer).unwrap()
}

fn call(server: &Server, speak: Speak, tool: &str, arguments: Value) -> Value {
    let line = speak("tools/call", json!({"name": tool, "arguments": arguments}));
    said(server, &Replies::new(0), &line)
}

/// What a tool said: whether it failed, and its one text.
fn text(answer: &Value) -> (bool, String) {
    let result = &answer["result"];
    let content = result["content"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"));
    assert_eq!(content.len(), 1, "{answer}");
    let text = content[0]["text"].as_str().unwrap().to_owned();
    (result["isError"].as_bool().unwrap(), text)
}

fn listed(server: &Server, replies: &Replies, speak: Speak) -> Vec<Value> {
    let mut answer = said(server, replies, &speak("tools/list", json!({})));
    let tools = answer["result"]["tools"].take();
    serde_json::from_value(tools).unwrap_or_else(|_| panic!("{answer}"))
}

fn names(tools: &[Value]) -> Vec<&str> {
    tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
}

#[test]
fn a_program_is_not_run_with_its_imports_unknown() {
    // The door's listing does not read, so what the code names cannot be told from what it does not.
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
fn code_only_execute_infers_imports_with_whitespace_after_dot() {
    let door = Door::new(verbs(), ran(b"ok"));
    let server = door.server();
    for chain in [
        "notes. find",
        "notes . find",
        "notes.\n  find",
        "notes\n  .\n  find",
        "notes. find. call",
    ] {
        let found = format!("{chain}({{words:'cedar'}})");
        for code in [
            format!("const hits = await {found}; finish(String(hits.length));"),
            // The dot that ends the sentence above joins nothing, though its word may start a verb's name.
            format!("// Look through my notes.\n{found}"),
        ] {
            for speak in BOTH {
                call(&server, speak, "execute", json!({"code": code}));
                let run = door.run();
                assert_eq!(run["args"]["imports"], json!(["notes.find"]), "{code}");
                assert_eq!(run["args"]["code"], code, "the code is told as written");
            }
        }
    }
}

/// The imports a run is given when its call leaves them out, by either path.
fn inferred(door: &Door, arguments: &Value) -> Value {
    let [first, second] = BOTH.map(|speak| {
        let answer = call(&door.server(), speak, "execute", arguments.clone());
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        door.run()["args"]["imports"].clone()
    });
    assert_eq!(first, second, "{arguments}");
    first
}

#[test]
fn a_comment_names_no_import_and_what_only_looks_like_one_hides_none() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "// notes.create({})\nnotes.find({})",
        "/* notes.create({});\n   notes.archive({}) */ notes.find({})",
        // Text, however it is quoted.
        "const at = 'https://a.b'; notes.find({}) // notes.create({})",
        "const at = \"\\\"//\"; notes.find({}) // notes.create({})",
        "const at = `//${host}//`; notes.find({}) // notes.create({})",
        "finish(`${/* } */ {n: await notes. find({})}.n}//${1}`) // notes.create({})",
        // A regular expression, and the divisions that are none.
        "input.replace(/^https?:\\/\\//, ''); notes.find({}) // notes.create({})",
        "const quoted = /[/*'\"`]/.test(input); notes.find({}) // notes.create({})",
        "() => { return /\\//.test(input) }; notes.find({}) // notes.create({})",
        "const half = (a + b) / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const rate = made.new / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const half = sum! / 2; // Half.\nnotes.find({}) // notes.create({})",
        "const half = n++ / 2; // Half.\nnotes.find({}) // notes.create({})",
    ] {
        let imports = inferred(&door, &json!({"code": code}));
        assert_eq!(imports, json!(["notes.find"]), "{code}");
    }
    // Python's comment starts at a `#`, and its `//` divides.
    for code in [
        "# Look.\nnotes.find('a')",
        "# notes.create('a')\nnotes.find('#') # notes.create('a')",
        "half = 1 // len(notes. find('a'))",
        "a. notes. create('a')\nnotes.find('a')",
    ] {
        let arguments = json!({"code": code, "language": "python"});
        let imports = inferred(&door, &arguments);
        assert_eq!(imports, json!(["notes.find"]), "{code}");
    }
}

#[test]
fn projection_scanner_handles_backslash_crlf_string_continuation() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        // Double- and single-quoted JS CRLF line continuations containing `//`:
        // the string stays open across `\r\n`, so `//` does not swallow `notes.find({})`.
        "const s = \"first\\\r\n// still in string\"; notes.find({}) // notes.create({})",
        "const s = 'first\\\r\n// still in string'; notes.find({}) // notes.create({})",
        // Odd number of backslashes before CRLF (`\\\\\\\r\n`) continues the string.
        "const s = \"first\\\\\\\r\n// still in string\"; notes.find({}) // notes.create({})",
        // Multiple CRLF continuations and an escaped quote after CRLF stay inside the string.
        "const s = \"a\\\r\n//b\\\r\n\\\"//c\"; notes.find({}) // notes.create({})",
        // Escaped backslash before CRLF (`\\\\\r\n`) does NOT continue the string, so a real `//`
        // comment on the next line still hides `notes.create({})`.
        "const s = \"first\\\\\r\n// notes.create({})\nnotes.find({})",
        // Standalone `\r` escaped by `\` does not escape an immediately following closing quote.
        "const s = \"first\\\r\"; notes.find({}) // notes.create({})",
    ] {
        let imports = inferred(&door, &json!({"code": code}));
        assert_eq!(imports, json!(["notes.find"]), "{code:?}");
    }
    for code in [
        "s = \"first\\\r\n# still in string\"\nnotes.find('a') # notes.create('b')",
        "s = 'first\\\r\n# still in string'\nnotes.find('a') # notes.create('b')",
    ] {
        let arguments = json!({"code": code, "language": "python"});
        let imports = inferred(&door, &arguments);
        assert_eq!(imports, json!(["notes.find"]), "{code:?}");
    }
}

#[test]
fn a_regular_expression_can_follow_a_for_await() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "for await (const x of items()) /[/*]/.test(x); notes.find({})",
        "for\n  await(const x of items()) /[/*]/.test(x); notes.find({})",
        "for/* each */await /* of */ (const x of items()) /[/*]/.test(x); notes.find({})",
    ] {
        let imports = inferred(&door, &json!({"code": code}));
        assert_eq!(imports, json!(["notes.find"]), "{code}");
    }
}

#[test]
fn a_hash_in_a_python_triple_quoted_string_starts_no_comment() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "s = \"\"\"first\n# last\"\"\"; notes.find('a')",
        "s = '''first\n# last'''; notes.find('a')",
        "s = r'''first\\'''\n# last'''; notes.find('a') # notes.create('b')",
        "s = f\"\"\"{input}\\\"\"\"\n# last\"\"\"; notes.find('a')",
        "s = b'''first\n# last'''; notes.find('a')",
        "s = u\"\"\"first\n# last\"\"\"; notes.find('a')",
    ] {
        let arguments = json!({"code": code, "language": "python"});
        assert_eq!(inferred(&door, &arguments), json!(["notes.find"]), "{code}");
    }
}

#[test]
fn cm1_mcp_surface_finished_empty_output_hints_finish_and_omits_python_language() {
    let door = Door::new(verbs(), ran(b""));
    let server = door.server();
    for speak in BOTH {
        let tools = listed(&server, &Replies::new(0), speak);
        let execute = tools.iter().find(|t| t["name"] == "execute").unwrap();
        let language = &execute["inputSchema"]["properties"]["language"];
        assert_eq!(language["enum"], json!(["javascript", "typescript"]));
        assert!(!language.to_string().contains("python"), "{language}");
        for (tool, arguments) in short_calls() {
            let answer = call(&server, speak, tool, arguments);
            let (failed, told) = text(&answer);
            assert!(!failed && told.contains("finish(text)"), "{answer}");
            assert_eq!(
                answer["result"]["structuredContent"]["output"]["output"],
                ""
            );
        }
    }
}

#[test]
fn the_short_pair_speaks_text_and_the_dotted_names_speak_bytes() {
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
            for (tool, arguments) in [
                ("execute", program(json!(words))),
                ("resume", named.clone()),
            ] {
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
        call(&server, legacy, "execute", program(input));
        assert_eq!(door.run()["args"]["input"], told);
    }
    // A direct call keeps the JSON it was given: only the short names translate.
    let direct = json!({"args": program(json!(words))});
    call(&server, legacy, "codemode_execute", direct.clone());
    assert_eq!(door.run()["args"], direct["args"]);
}

#[test]
fn cm1_mcp_surface_failed_and_expired_set_is_error_and_include_output_text() {
    let message = "Error: missing field `words`\n    at notes.find";
    for (state, failed, heading) in [
        (
            json!({"Failed": {"word": "host.code_guest_trapped"}}),
            true,
            "state: Failed\nword: host.code_guest_trapped",
        ),
        (json!("Expired"), true, "state: Expired"),
        (
            json!({"EndedOnHeld": {"held": "02cd"}}),
            false,
            "state: EndedOnHeld",
        ),
        (json!("AwaitingReview"), false, "state: AwaitingReview"),
        (json!("Running"), false, "state: Running"),
    ] {
        let mut run = stopped(state);
        run["output"] = json!(message.as_bytes());
        let door = Door::new(verbs(), run);
        let server = door.server();
        for speak in BOTH {
            for (tool, arguments) in short_calls() {
                let answer = call(&server, speak, tool, arguments);
                let (is_error, told) = text(&answer);
                assert_eq!(is_error, failed, "{answer}");
                assert!(
                    told.contains(heading) && told.contains("run: 01ab"),
                    "{told}"
                );
                if failed {
                    assert!(told.contains(message), "{told}");
                }
            }
        }
    }
}

#[test]
fn a_run_that_did_not_finish_says_its_state_its_error_and_its_run() {
    for (state, failed, told) in [
        (
            json!({"Failed": {"word": "codemode.diverged"}}),
            true,
            "state: Failed\nword: codemode.diverged\nrun: 01ab",
        ),
        (
            json!({"EndedOnHeld": {"held": "02cd"}}),
            false,
            "state: EndedOnHeld\nheld: 02cd\nrun: 01ab",
        ),
        (
            json!({"EndedOnHeld": {"held": null}}),
            false,
            "state: EndedOnHeld\nrun: 01ab",
        ),
        (
            json!("AwaitingReview"),
            false,
            "state: AwaitingReview\nrun: 01ab",
        ),
        (json!("Expired"), true, "state: Expired\nrun: 01ab"),
    ] {
        let mut result = done(&stopped(state));
        result["receipt"] = json!({"id": "r1", "end": "Applied"});
        let door = Door::answering(verbs(), json!({"result": result}));
        let server = door.server();
        for speak in BOTH {
            let dotted = json!({"args": {"run": "01ab"}});
            let answer = call(&server, speak, "codemode.resume", dotted);
            assert_eq!(answer["result"]["structuredContent"], result);
            let whole: Value = serde_json::from_str(&text(&answer).1).unwrap();
            assert_eq!(whole, result, "a dotted name says it all, as before");
            result["output"]["output"] = json!("");
            for (tool, arguments) in short_calls() {
                let answer = call(&server, speak, tool, arguments);
                assert_eq!(text(&answer), (failed, told.to_owned()), "{tool}");
                assert_eq!(answer["result"]["structuredContent"], result, "{tool}");
            }
            result["output"]["output"] = json!([]);
        }
    }
}

/// The Gate held or refused the call itself, so the answer names no run: a `resume` names the one it was asked for,
/// and an `execute` made none.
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
    let gone = Door::new(verbs(), Value::Null).server();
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

/// The board stands in the structured copy, never in a run's text. A reply over the budget leaves its copy out, and the
/// board with it: the next reply that keeps its copy still brings it, once, also where a program's text starts as a
/// part of a long reply does.
#[test]
fn the_board_stays_out_of_a_runs_text_and_is_not_lost_with_the_copy() {
    for output in ["word ", "[reply_more: 9 bytes left, cursor r1-x@3: "] {
        let output = output.repeat(420 / output.len());
        let door = Door::new(verbs(), ran(output.as_bytes()));
        let mut server = door.server();
        server.place = Some("{}".into());
        for speak in BOTH {
            for (tool, arguments) in short_calls() {
                let line = speak("tools/call", json!({"name": tool, "arguments": arguments}));
                let mut replies = Replies::new(700);
                for (budget, brought) in [(700, None), (0, Some("one task")), (0, None)] {
                    replies.budget = budget;
                    let answer = said(&server, &replies, &line);
                    assert_eq!(text(&answer), (false, output.clone()), "{tool}");
                    let copy = answer["result"].get("structuredContent");
                    assert_eq!(copy.is_some(), budget == 0, "{tool}: {answer}");
                    let board = copy.and_then(|copy| copy["board"]["keyframe"].as_str());
                    assert_eq!(board, brought, "{tool}: {answer}");
                }
            }
            let dotted = json!({"args": {"run": "01"}});
            let answer = call(&server, speak, "codemode_resume", dotted);
            let copy = &answer["result"]["structuredContent"];
            assert_eq!(copy["board"]["keyframe"], "one task", "{answer}");
            let whole: Value = serde_json::from_str(&text(&answer).1).unwrap();
            assert_eq!(whole, *copy, "a dotted name tells the board in both");
        }
    }
}

/// The parts joined are the program's output. None of them tells the board, so a board that no longer reads refuses none
/// of them, and the last does not count it as brought.
#[test]
fn a_long_output_comes_in_parts_that_are_the_output_alone() {
    let output = "caf\u{e9} \"\n".repeat(300);
    let door = Door::new(verbs(), ran(output.as_bytes()));
    let mut server = door.server();
    server.place = Some("{}".into());
    for speak in BOTH {
        for (tool, arguments) in short_calls() {
            let mut replies = Replies::new(700);
            let ask = |replies: &Replies, tool: &str, arguments: Value| {
                let params = json!({"name": tool, "arguments": arguments});
                said(&server, replies, &speak("tools/call", params))
            };
            let (mut joined, mut parts) = (String::new(), 1);
            let mut answer = ask(&replies, tool, arguments.clone());
            loop {
                let (failed, part) = text(&answer);
                assert!(!failed, "{tool}: {part}");
                let (line, body) = part.split_once('\n').unwrap();
                joined += body;
                let (_, cursor) = line.split_once(", cursor ").unwrap();
                let (cursor, _) = cursor.split_once(':').unwrap();
                if cursor == "none" {
                    break;
                }
                parts += 1;
                answer = ask(&replies, "reply_more", json!({"cursor": cursor}));
            }
            assert!(parts > 1, "{tool}");
            assert_eq!(joined, output, "{tool}");
            replies.budget = 0;
            let next = ask(&replies, tool, arguments);
            let copy = &next["result"]["structuredContent"];
            assert_eq!(copy["board"]["keyframe"], "one task", "{tool}");
        }
    }
}

#[test]
fn help_is_listed_beside_a_short_execute_alone() {
    let door = Door::new(verbs(), Value::Null);
    let without_code_mode = Door::new(
        verbs_with(|v| !v["name"].as_str().unwrap().starts_with("codemode.")),
        Value::Null,
    );
    let resume_alone = Door::new(
        verbs_with(|v| {
            if v["name"] == "codemode.execute" {
                v["granted"] = json!(false);
            }
            true
        }),
        Value::Null,
    );
    let short = Replies::new(0);
    let scoped = Replies::new(0).with_exposed_tools(["codemode.execute", "notes"]);
    let neither = Door::new(
        verbs_with(|v| {
            if v["name"].as_str().unwrap().starts_with("codemode.") {
                v["granted"] = json!(false);
            }
            true
        }),
        Value::Null,
    );
    for speak in BOTH {
        let tools = listed(&door.server(), &short, speak);
        assert_eq!(names(&tools), ["execute", "help", "reply_more", "resume"]);
        let execute = &tools[0]["inputSchema"];
        assert_eq!(execute["required"], json!(["code"]));
        for field in ["limit", "tables", "place", "call"] {
            let kept = &execute["properties"][field];
            assert!(kept.is_object(), "{field} is kept: {execute}");
        }
        let help = &tools[1];
        assert_eq!(help["_meta"], json!({"server": true}));
        assert_eq!(help["annotations"], json!({"readOnlyHint": true}));
        let says = help["description"].as_str().unwrap();
        assert!(says.starts_with("Read this first"), "{says}");
        let takes = &help["inputSchema"];
        assert_eq!(takes["properties"]["path"]["type"], "string");
        assert_eq!(takes["properties"]["search"]["type"], "string");
        assert_eq!(takes["properties"]["schema"]["type"], "boolean");
        assert!(
            takes.get("required").is_none(),
            "both are optional: {takes}"
        );
        let server = without_code_mode.server();
        let tools = listed(&server, &short, speak);
        assert_eq!(names(&tools), ["call", "help", "reply_more"]);
        let schema = &tools[0]["inputSchema"];
        assert_eq!(schema["required"], json!(["verb"]));
        assert_eq!(schema["properties"]["verb"]["type"], "string");
        let args = &schema["properties"]["args"];
        assert!(args.is_object(), "args schema is present: {schema}");
        assert!(
            args.get("type").is_none(),
            "args schema must not restrict type to object: {args}"
        );
        assert!(
            args["description"].as_str().is_some_and(|s| !s.is_empty()),
            "args schema keeps a description: {args}"
        );
        for key in ["place", "call", "view"] {
            assert!(schema["properties"][key].is_object());
        }
        let (failed, all) = text(&call(&server, speak, "help", json!({})));
        assert!(!failed && all.contains("Code Mode is off") && all.contains("call(verb, args)"));
        assert!(all.contains("notes.find") && all.contains("memory.search"));
        assert!(!all.contains("notes.archive"));
        let (failed, found) = text(&call(&server, speak, "help", json!({"search":"NOTES"})));
        assert!(!failed && found.contains("notes.find") && !found.contains("memory.search"));
        assert!(!found.contains("notes.archive"));

        // B5 (good defaults, 28 Dec 2026): a `--tools` list keeps Code Mode's tools beside the verbs it
        // chooses, and a seat that holds no `codemode.execute` (Code Mode installed, not granted) gets
        // `call` and `help` rather than no usable tool.
        for (door, replies, expected) in [
            (
                &door,
                &scoped,
                &[
                    "codemode_execute",
                    "execute",
                    "help",
                    "notes_create",
                    "notes_find",
                    "reply_more",
                    "resume",
                ][..],
            ),
            (&resume_alone, &short, &["call", "help", "reply_more"]),
            (&neither, &short, &["call", "help", "reply_more"]),
        ] {
            let server = door.server();
            let tools = listed(&server, replies, speak);
            assert_eq!(names(&tools), expected);
            let help = tools.iter().find(|t| t["name"] == "help").unwrap();
            let says = help["description"].as_str().unwrap();
            let code_mode = names(&tools).contains(&"execute");
            assert_eq!(says.starts_with("Read this first"), code_mode, "{says}");
            assert_eq!(says.starts_with("Code Mode is off"), !code_mode, "{says}");
            let (failed, all) = text(&call(&server, speak, "help", json!({})));
            assert!(!failed, "{all}");
            assert!(
                all.contains("notes.find") && !all.contains("notes.archive"),
                "{all}"
            );
            // A program's help lists the branches; that of `call` lists the verbs.
            assert_eq!(all.contains("\nnotes (2): "), code_mode, "{all}");
            assert_eq!(all.contains("\nnotes.create\n"), !code_mode, "{all}");
            // What is not listed is no tool, in the words of any other name.
            let asked = |name| {
                let params = json!({"name": name, "arguments": {}});
                said(&server, replies, &speak("tools/call", params))["error"].clone()
            };
            let (helper, other) = (asked("helper"), asked("helpers"));
            assert_eq!(helper["code"], -32602, "{helper}");
            let word = helper["message"].as_str().unwrap();
            assert_eq!(word.replace("helper", "helpers"), other["message"]);
        }
    }
}

/// B5: with Code Mode granted, a `--tools` list of any size never hides `execute`, `resume` and
/// `help`; it only chooses the flat verbs listed beside them, and the setup says so. A `--tools` list
/// on a seat with no Code Mode lists its verbs alone, as before.
#[test]
fn a_tools_list_never_hides_code_mode_and_only_chooses_the_verbs_beside_it() {
    let door = Door::new(verbs(), Value::Null);
    let no_code_mode = Door::new(
        verbs_with(|v| !v["name"].as_str().unwrap().starts_with("codemode.")),
        Value::Null,
    );
    for speak in BOTH {
        for (selection, flat) in [
            (&["notes.find"][..], &["notes_find"][..]),
            (&["notes"][..], &["notes_create", "notes_find"][..]),
            (
                &["memory.search", "notesy"][..],
                &["memory_search", "notesy_list"][..],
            ),
        ] {
            let replies = Replies::new(0).with_exposed_tools(selection.iter().copied());
            let server = door.server();
            let tools = listed(&server, &replies, speak);
            let mut expected: Vec<&str> = flat.to_vec();
            expected.extend(["execute", "help", "reply_more", "resume"]);
            expected.sort();
            assert_eq!(names(&tools), expected, "{selection:?}");
            let execute = tools.iter().find(|t| t["name"] == "execute").unwrap();
            assert_eq!(execute["inputSchema"]["required"], json!(["code"]));
            // The run goes to the door as the seat's own, judged by the Gate.
            let _ = door.calls();
            let (failed, _) = text(&call(
                &server,
                speak,
                "execute",
                json!({"code": "finish(input)"}),
            ));
            assert!(!failed);
            assert_eq!(door.run()["verb"], "codemode.execute");
            let (failed, guide) = text(&call(&server, speak, "help", json!({})));
            assert!(
                !failed && guide.contains("\nnotes (2): ") && guide.contains("\nmemory (1): "),
                "{guide}"
            );
            assert!(
                !guide.contains("notes.archive"),
                "only granted verbs: {guide}"
            );
            let setup = server.setup(&replies);
            assert!(
                setup.contains("Code Mode's own tools are listed too"),
                "{setup}"
            );
            assert!(!setup.contains("no tool `help`"), "{setup}");
        }
        let replies = Replies::new(0).with_exposed_tools(["notes"]);
        let server = no_code_mode.server();
        let tools = listed(&server, &replies, speak);
        assert_eq!(names(&tools), ["notes_create", "notes_find", "reply_more"]);
        assert!(!server.setup(&replies).contains("Code Mode's own tools"));
    }
}

/// B5: Code Mode installed and not granted is no cliff. The seat gets `call` and `help`; `help` lists
/// the verbs it holds and `call` reaches one of them at the door.
#[test]
fn code_mode_installed_and_not_granted_falls_back_to_call_and_help() {
    let door = Door::new(
        verbs_with(|v| {
            if v["name"].as_str().unwrap().starts_with("codemode.") {
                v["granted"] = json!(false);
            }
            true
        }),
        json!({"ok": true}),
    );
    for speak in BOTH {
        let server = door.server();
        let tools = listed(&server, &Replies::new(0), speak);
        assert_eq!(names(&tools), ["call", "help", "reply_more"]);
        let (failed, all) = text(&call(&server, speak, "help", json!({})));
        assert!(!failed && all.contains("Code Mode is off"), "{all}");
        assert!(
            all.contains("notes.find") && !all.contains("codemode.execute"),
            "{all}"
        );
        let _ = door.calls();
        let answer = call(
            &server,
            speak,
            "call",
            json!({"verb": "notes.find", "args": {}}),
        );
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        let calls = door.calls();
        assert!(calls.iter().any(|c| c["verb"] == "notes.find"), "{calls:?}");
        assert!(server.setup(&Replies::new(0)).contains("Code Mode is off"));
    }
}

#[test]
fn call_and_direct_tools_use_the_same_seat_at_the_gate() {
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
    let query = json!({"words":"quince", "tables":["memory.record"], "limit":1});
    for speak in BOTH {
        for (tool, arguments) in [
            ("call", json!({"verb":"memory.search", "args":query})),
            ("memory_search", json!({"args":query})),
        ] {
            let reply = call(&server, speak, tool, arguments);
            let copy = &reply["result"]["structuredContent"];
            assert_eq!(copy["answer"], "done", "{reply}");
            assert!(copy["output"].is_array(), "{reply}");
        }
        for (tool, arguments) in [
            ("call", json!({"verb":"scope.make_room"})),
            ("scope_make_room", json!({})),
        ] {
            let reply = call(&server, speak, tool, arguments);
            let result = &reply["result"];
            assert_eq!(result["isError"], true, "{reply}");
            assert_eq!(
                proofs_host::program::word(&result["structuredContent"]),
                "grant.missing_power"
            );
        }
    }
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
fn call_dispatches_non_object_string_args() {
    let (_home, server) = bare_reader();
    let key = "pack.hold_code_until_its_tests_pass";
    for speak in BOTH {
        let via_call = call(
            &server,
            speak,
            "call",
            json!({"verb": "setting.read", "args": key}),
        );
        let direct = call(&server, speak, "setting_read", json!({"args": key}));
        for reply in [&via_call, &direct] {
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            assert_eq!(
                reply["result"]["structuredContent"]["answer"], "done",
                "{reply}"
            );
        }
        let call_out = &via_call["result"]["structuredContent"]["output"];
        let direct_out = &direct["result"]["structuredContent"]["output"];
        assert_eq!(call_out["key"], key, "{via_call}");
        assert_eq!(call_out, direct_out, "call matches direct setting_read");
    }
}

#[test]
fn call_dispatches_stringified_object_args() {
    let (_home, server) = bare_reader();
    let query = json!({"words": "quince", "tables": ["memory.record"], "limit": 1}).to_string();
    for speak in BOTH {
        let via_call = call(
            &server,
            speak,
            "call",
            json!({"verb": "memory.search", "args": query}),
        );
        let direct = call(&server, speak, "memory_search", json!({"args": query}));
        for reply in [&via_call, &direct] {
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            let copy = &reply["result"]["structuredContent"];
            assert_eq!(copy["answer"], "done", "{reply}");
            assert!(copy["output"].is_array(), "{reply}");
        }
        assert_eq!(
            via_call["result"]["structuredContent"]["output"],
            direct["result"]["structuredContent"]["output"],
            "call matches direct memory_search"
        );
    }
}

#[test]
fn call_dispatches_null_args() {
    let (_home, server) = bare_reader();
    for speak in BOTH {
        let via_call = call(
            &server,
            speak,
            "call",
            json!({"verb": "setting.list", "args": null}),
        );
        let direct = call(&server, speak, "setting_list", json!({"args": null}));
        for reply in [&via_call, &direct] {
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            let copy = &reply["result"]["structuredContent"];
            assert_eq!(copy["answer"], "done", "{reply}");
            assert!(
                copy["output"].as_array().is_some_and(|a| !a.is_empty()),
                "{reply}"
            );
        }
        assert_eq!(
            via_call["result"]["structuredContent"]["output"],
            direct["result"]["structuredContent"]["output"],
            "call matches direct setting_list"
        );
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
    let tools = listed(&server, &exact.shared(), legacy);
    assert_eq!(tools.len(), MAX_EXPOSED_TOOLS + 1); // plus reply_more
    for scope in [&excess, &pack] {
        let reply = said(&server, scope, &legacy("tools/list", json!({})));
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
}

#[test]
fn help_shows_the_verbs_granted_and_no_other() {
    let door = Door::new(verbs(), Value::Null);
    let server = door.server();
    let setup = said(&server, &Replies::new(0), &legacy("initialize", json!({})));
    let setup = setup["result"]["instructions"].as_str().unwrap();
    door.calls();
    for speak in BOTH {
        let help = |arguments: Value| text(&call(&server, speak, "help", arguments));
        let (failed, all) = help(json!({}));
        let (_, listing) = all.split_once("Granted verbs:\n").unwrap();
        let starts = [
            "codemode (2): ",
            "memory (1): ",
            "notes (2): ",
            "notes.find (reads): ",
            "notesy (1): ",
        ];
        let listing: Vec<&str> = listing.lines().collect();
        assert!(
            !failed && listing.len() == starts.len(),
            "a line a branch, and one the setting asks for: {all}"
        );
        for (line, start) in listing.iter().zip(starts) {
            assert!(line.len() > start.len() && line.starts_with(start), "{all}");
        }
        assert!(
            setup.ends_with(&all),
            "one text at the start and here: {setup}"
        );
        for nothing in [
            json!({"path": null, "search": " "}),
            json!({"args": {}}),
            json!({"place": {}}),
            json!({"schema": true}),
        ] {
            assert_eq!(help(nothing), (false, all.clone()));
        }

        let (failed, one) = help(json!({"path": "memory.search"}));
        assert!(
            !failed && one.starts_with("memory.search (reads): "),
            "{one}"
        );
        assert!(one.contains("required: tables, limit"), "{one}");

        let lines = |text: &str| -> BTreeSet<String> {
            let verbs = text.lines().skip(1);
            verbs
                .map(|l| l.split(' ').next().unwrap().to_owned())
                .collect()
        };
        let named = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        for (asked, found) in [
            (
                json!({"path": "notes"}),
                named(&["notes.create", "notes.find"]),
            ),
            (
                json!({"path": " codemode "}),
                named(&["codemode.execute", "codemode.resume"]),
            ),
            (json!({"search": "NoTes.F"}), named(&["notes.find"])),
            (json!({"search": "find note"}), named(&["notes.find"])),
            (
                json!({"args": {"search": "search"}}),
                named(&["memory.search"]),
            ),
        ] {
            let (failed, text) = help(asked.clone());
            assert!(!failed, "{asked}: {text}");
            assert_eq!(lines(&text), found, "{asked}: {text}");
        }

        // The word of a refusal is told, granted or not.
        let (failed, word) = help(json!({"path": "grant.missing_power"}));
        assert!(
            !failed && word.starts_with("grant.missing_power is "),
            "{word}"
        );

        // A verb the Grant does not give is refused in the words of one that is not there.
        let tops = "codemode, memory, notes, notesy";
        for path in [
            "grant.give_role",
            "notes.archive",
            "grant",
            "note",
            "notes.find.x",
            "x",
        ] {
            let (failed, why) = help(json!({"path": path}));
            assert!(failed && why.contains(tops), "{path}: {why}");
            let (_, unknown) = help(json!({"path": "no.such"}));
            assert_eq!(why.replace(&format!("{path:?}"), "\"no.such\""), unknown);
        }
        let (failed, none) = help(json!({"search": "archive"}));
        assert!(
            !failed && none.contains(tops),
            "nothing found is no fault: {none}"
        );

        for (wrong, word) in [
            (json!({"path": "notes", "search": "find"}), "only one"),
            (json!({"path": 5}), "path"),
            (json!({"search": ["find"]}), "search"),
            (json!({"path": "notes", "schema": "true"}), "schema"),
        ] {
            let answer = call(&server, speak, "help", wrong);
            let (failed, why) = text(&answer);
            assert!(failed && why.contains(word), "{why}");
            let error = &answer["result"]["structuredContent"]["error"];
            assert_eq!(error["word"], "help.refused");
        }
        for shown in [all, one, help(json!({"search": "e"})).1] {
            for hidden in NOT_GRANTED {
                assert!(
                    !shown.contains(hidden),
                    "{hidden} is not this seat's: {shown}"
                );
            }
        }
        let asked = door.calls();
        let reads = |c: &Value| c["verb"] == "pack.list_verbs" || c["verb"] == "setting.read";
        assert!(
            !asked.is_empty() && asked.iter().all(reads),
            "help only reads: {asked:?}"
        );
    }
}

/// The instructions are the server's own words, at their longest here, and then the guide and the branches, as many as a
/// vault may run.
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
        let setup = said(&server, &replies, &legacy("initialize", json!({})));
        let setup = setup["result"]["instructions"].as_str().unwrap();
        assert!(setup.contains("ASKS the Owner") && setup.contains("\npack99 (7)"));
        assert!(setup.len() <= 8_000, "{} bytes: {setup}", setup.len());
    }
}

#[test]
fn help_refuses_when_both_path_and_blank_search_are_supplied() {
    let door = Door::new(verbs(), Value::Null);
    let server = door.server();
    let only_one = "help.refused: give only one of path and search";
    for speak in BOTH {
        let help = |arguments: Value| call(&server, speak, "help", arguments);
        for (both, why) in [
            (json!({"path": "notes", "search": ""}), only_one),
            (json!({"path": "", "search": "find"}), only_one),
            (json!({"path": "notes", "search": " \n"}), only_one),
            (json!({"path": "", "search": ""}), only_one),
            (json!({"args": {"path": "notes", "search": ""}}), only_one),
            // A value of the wrong kind is told before that.
            (
                json!({"path": 5, "search": ""}),
                "help.refused: path is a text; it was given a number",
            ),
            (
                json!({"path": "", "search": ["find"]}),
                "help.refused: search is a text; it was given a list",
            ),
        ] {
            let answer = help(both.clone());
            assert_eq!(text(&answer), (true, why.to_owned()), "{both}");
            let error = &answer["result"]["structuredContent"]["error"];
            assert_eq!(error["word"], "help.refused", "{both}");
        }
        // One alone, or beside a null, is read as before: blank, it asks for nothing.
        let all = text(&help(json!({})));
        for blank in [
            json!({"path": ""}),
            json!({"search": " "}),
            json!({"path": "", "search": null}),
        ] {
            assert_eq!(text(&help(blank.clone())), all, "{blank}");
        }
        let (failed, notes) = text(&help(json!({"path": "notes", "search": null})));
        assert!(
            !failed && notes.starts_with("Granted verbs under notes:"),
            "{notes}"
        );
    }
}

#[test]
fn help_exact_path_refuses_when_input_schema_was_not_walked() {
    let mut listing = verbs();
    listing.as_array_mut().unwrap().push(json!({
        "name": "pack.list_catalogue", "owner": "pack", "power": "memory.read", "writes": false,
        "input": "pack.nothing", "output": "pack.catalogue", "granted": true}));
    let door = Door::new(listing, Value::Null);
    // It walked the core's forms alone, so the form of a pack's verb is a name to it and no more.
    let server = door.server();
    for speak in BOTH {
        let help = |path: &str, schema: Value| {
            let asked = json!({"path": path, "schema": schema});
            call(&server, speak, "help", asked)
        };
        for schema in [json!(null), json!(true)] {
            let answer = help("notes.find", schema);
            let why = "help.refused: input schema for notes.find (notes.form.find) is not available \
                       in this server's walked forms";
            assert_eq!(text(&answer), (true, why.to_owned()));
            let error = &answer["result"]["structuredContent"]["error"];
            assert_eq!(*error, json!({"word": "help.refused", "message": why}));
        }

        // A walked form is told whole, and so is one that takes nothing.
        for (verb, form, input, fields) in [
            (
                "memory.search",
                "memory.search_query",
                "input",
                " Its args are an object of the fields ",
            ),
            ("pack.list_catalogue", "pack.nothing", "null", ""),
        ] {
            let form = host_node::forms::form_name(form).unwrap();
            let schema = server.forms.schema(&form).unwrap();
            let raw = format!(" input: {schema}\n");
            for (asked, shown) in [
                (json!(null), false),
                (json!(false), false),
                (json!(true), true),
            ] {
                let (failed, whole) = text(&help(verb, asked));
                assert!(!failed, "{whole}");
                for part in [
                    "\ntype Input = ".to_owned(),
                    "\ntype Output = ".to_owned(),
                    format!("await {verb}({input})."),
                    format!("__callVerb(\"{verb}\", {input}).{fields}"),
                ] {
                    assert!(whole.contains(&part), "{part} is told: {whole}");
                }
                assert_eq!(
                    whole.contains(&raw),
                    shown,
                    "only when it is asked for: {whole}"
                );
                assert_eq!(whole.contains(" input: {"), shown, "{whole}");
            }
        }

        // The schema holds the names of the fields too, and so do the words of which are required. The
        // listing between the two names each field itself.
        let (_, whole) = text(&help("memory.search", json!(true)));
        let (_, listing) = whole
            .split_once(" Its args are an object of the fields ")
            .unwrap();
        let (listing, _) = listing.split_once("; required: ").unwrap();
        let listed: BTreeSet<&str> = listing.split(", ").collect();
        let form = host_node::forms::form_name("memory.search_query").unwrap();
        let schema = server.forms.schema(&form).unwrap();
        let walked = schema["properties"].as_object().unwrap();
        let walked: BTreeSet<&str> = walked.keys().map(String::as_str).collect();
        assert_eq!(listed, walked, "every walked field is listed: {whole}");
        for field in ["tables", "limit", "words", "vector"] {
            assert!(listed.contains(field), "{field} is listed: {listing}");
        }
    }
}
