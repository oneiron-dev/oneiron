//! The short Code Mode tools (row mcp-execute-code-alone-and-a-verbs-tool): `execute` needs its code
//! alone, the pair speaks text where the bytes are text, and `help` shows a seat the verbs its Grant
//! gives and no other. The text of the pair's reply is its run's own (row
//! mcp-execute-reply-is-the-programs-text): a finished run's output and nothing else, the state, error
//! and run id of any other.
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
fn execute_takes_its_code_alone_and_the_rest_is_filled() {
    let door = Door::new(verbs(), ran(b"ok"));
    let server = door.server();
    // Granted or not, a verb the code names is an import: the Gate judges its call. A chain broken before
    // its dot is one name; a longer word that holds a verb's name is another name.
    let code = "// Look them up.\nnotes.find.call(null, {words: input});\n\
                await globalThis.__callVerb(\"notes.archive\", {note});\n\
                await memory\n  .search({limit: 1});\n\
                my_notes.create({})\n\
                a.notes.create({})\n\
                notes.creates({})\n\
                notesy\n\
                finish(\"done\");";
    for speak in BOTH {
        let answer = call(&server, speak, "execute", json!({"code": code}));
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        let run = door.run();
        assert_eq!(run["verb"], "codemode.execute");
        let imports = ["memory.search", "notes.archive", "notes.find"];
        let whole = json!({"code": code, "input": [], "framed": [], "source": "Vault",
                           "imports": imports});
        assert_eq!(run["args"], whole, "the form fills its own language");
    }
    // The ordinary envelope, its args an object or a text that holds one, is filled alike.
    let code = "finish(String(await notes.find({})))";
    let args = json!({"code": code});
    for args in [args.clone(), json!(args.to_string())] {
        call(
            &server,
            legacy,
            "execute",
            json!({"args": args, "call": "n"}),
        );
        let run = door.run();
        assert_eq!(run["call"], "n");
        assert_eq!(run["args"]["imports"], json!(["notes.find"]), "{run}");
        assert_eq!(run["args"]["source"], "Vault");
    }
}

#[test]
fn a_field_given_to_execute_is_taken_as_given() {
    let door = Door::new(verbs(), ran(b"ok"));
    let server = door.server();
    let given = json!({
        "code": "await notes.find({}); await notes.create({})",
        "input": [255, 0],
        "imports": ["notes.create"],
        "framed": ["notes.create"],
        "source": {"Outside": {"origin": "a page"}},
        "language": "javascript",
    });
    call(&server, legacy, "execute", given.clone());
    let calls = door.calls();
    assert_eq!(
        calls.len(),
        1,
        "imports given ask for no listing: {calls:?}"
    );
    assert_eq!(calls[0]["args"], given);
    for (field, filled) in [
        ("input", json!([])),
        ("imports", json!(["notes.create", "notes.find"])),
        ("framed", json!([])),
        ("source", json!("Vault")),
    ] {
        let mut args = given.clone();
        args.as_object_mut().unwrap().remove(field);
        call(&server, legacy, "execute", args.clone());
        args[field] = filled;
        assert_eq!(door.run()["args"], args, "only {field} is filled");
    }
    // An empty list is given too: this program may call nothing.
    let none = json!({"code": "await notes.find({})", "imports": []});
    call(&server, legacy, "execute", none);
    assert_eq!(door.run()["args"]["imports"], json!([]));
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
            format!("// Look them up.\n{found}"),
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
fn a_spaced_member_chain_keeps_its_receiver() {
    let door = Door::new(verbs(), ran(b"ok"));
    for chain in [
        "a.notes.create",
        "a. notes. create",
        "a . notes . create",
        "a.\n notes.\n create",
        "a\n  .notes\n  .create",
        // A receiver that is no name is one too.
        "[a][0]. notes. create",
        "(a). notes. create",
        "a?. notes. create",
    ] {
        let own = "const a = {notes: {create: () => 1}};";
        let code = format!("{own} finish(String({chain}({{}})));");
        assert_eq!(inferred(&door, &json!({"code": code})), json!([]), "{code}");
    }
    for code in [
        "// Look.\nnotes.find({})",
        "/* Look. */ notes.find({})",
        "notes. find({})",
        "notes.\n  find({})",
        "notes . find({})",
        // Dots that make no member: three spread what follows them, and one ends a number.
        "finish(String([... notes. find({})]))",
        "const whole = 1.\nnotes.find({})",
    ] {
        let imports = inferred(&door, &json!({"code": code}));
        assert_eq!(imports, json!(["notes.find"]), "{code}");
    }
}

/// Space and comments say nothing beside a dot: a chain broken there imports what it does unbroken.
#[test]
fn what_stands_beside_its_dots_changes_no_import() {
    const BESIDE: [&str; 6] = [
        "",
        " ",
        "\r\n\t",
        " /* my notes. */ ",
        "/* a.\n */",
        " // My notes.\n  ",
    ];
    let door = Door::new(verbs(), ran(b"ok"));
    for before in BESIDE {
        for after in BESIDE {
            for (chain, imports) in [
                ("notes.find", json!(["notes.find"])),
                ("notes.find.call", json!(["notes.find"])),
                ("a.notes.create", json!([])),
            ] {
                let chain = chain.replace('.', &format!("{before}.{after}"));
                let code = format!("// Look.\nawait {chain}({{}});");
                assert_eq!(inferred(&door, &json!({"code": code})), imports, "{code}");
            }
        }
    }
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
fn a_number_before_a_member_dot_is_the_receiver() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "Number.prototype.notes = {create: () => 1}; finish(String(1 .notes.create({})));",
        "1/* gap */.notes.create({})",
        "1..notes.create({})",
        "1.0. notes.create({})",
        "1_000 .notes.create({})",
    ] {
        assert_eq!(inferred(&door, &json!({"code": code})), json!([]), "{code}");
    }
}

#[test]
fn a_decimal_point_ends_the_number_not_a_member_access() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "const n = 1_000.\n// Look.\nnotes.find({})",
        "const n = 1_000./* Look. */\nnotes.find({})",
    ] {
        let imports = inferred(&door, &json!({"code": code}));
        assert_eq!(imports, json!(["notes.find"]), "{code}");
    }
}

#[test]
fn a_regular_expression_can_follow_a_control_condition() {
    let door = Door::new(verbs(), ran(b"ok"));
    for code in [
        "if (input) /[/*]/.test(input); await notes. find({});",
        "while /* loop */ (ready(input)) /* test */ /[/*]/.test(input); notes.find({})",
        "for (const x of items()) /[/*]/.test(x); notes.find({})",
        "with (input) /[/*]/.test(input); notes.find({})",
        // A method call still ends a value, even when the method has a keyword's name.
        "const half = obj.if(input) / 2; // notes.create({})\nnotes.find({})",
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
fn the_short_pair_speaks_text_and_the_dotted_names_speak_bytes() {
    let words = "caf\u{e9} \u{96ea} \"\n";
    let bytes = json!(words.as_bytes());
    let program = |input: Value| json!({"code": "finish(input)", "input": input, "imports": []});
    let named = json!({"run_ref": "01"});
    for (output, shown, told) in [
        (words.as_bytes(), json!(words), words),
        (b"".as_slice(), json!(""), ""),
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

/// What a program says may look like an answer, a part of a long reply or another run's end: it is told as it is.
#[test]
fn a_finished_run_says_its_output_alone_and_the_copy_keeps_every_field() {
    for told in [
        "",
        " two\nlines\t\"\\\u{1}\u{96ea} ",
        r#"{"answer":"done","output":null}"#,
        "[reply_more: 9 bytes left, cursor r1-x@3: next]\nx",
        "state: Failed\nrun: 02",
    ] {
        let mut result = done(&ran(told.as_bytes()));
        result["receipt"] = json!({"id": "r1", "end": "Applied"});
        let door = Door::answering(verbs(), json!({"result": result}));
        let server = door.server();
        result["output"]["output"] = json!(told);
        for speak in BOTH {
            for (tool, arguments) in short_calls() {
                let answer = call(&server, speak, tool, arguments);
                assert_eq!(text(&answer), (false, told.to_owned()), "{tool}");
                assert_eq!(answer["result"]["structuredContent"], result, "{tool}");
            }
        }
    }
}

#[test]
fn a_run_that_did_not_finish_says_its_state_its_error_and_its_run() {
    for (state, told) in [
        (
            json!({"Failed": {"word": "codemode.diverged"}}),
            "state: Failed\nword: codemode.diverged\nrun: 01ab",
        ),
        (
            json!({"EndedOnHeld": {"held": "02cd"}}),
            "state: EndedOnHeld\nheld: 02cd\nrun: 01ab",
        ),
        (
            json!({"EndedOnHeld": {"held": null}}),
            "state: EndedOnHeld\nrun: 01ab",
        ),
        (json!("AwaitingReview"), "state: AwaitingReview\nrun: 01ab"),
        (json!("Expired"), "state: Expired\nrun: 01ab"),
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
                assert_eq!(text(&answer), (false, told.to_owned()), "{tool}");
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

/// A named call told again: the Gate kept no output of it, so its answer tells no run. An empty text would pass for a
/// program that finished and said nothing.
#[test]
fn an_answer_that_tells_no_run_stays_whole_in_the_text() {
    let result =
        json!({"answer": "done", "output": null, "output_raw": "", "receipt": {"id": "r1"}});
    let door = Door::answering(verbs(), json!({"result": result}));
    let server = door.server();
    for speak in BOTH {
        for (tool, arguments) in short_calls() {
            let answer = call(&server, speak, tool, arguments);
            let whole: Value = serde_json::from_str(&text(&answer).1).unwrap();
            assert_eq!(whole, result, "{tool}");
            assert_eq!(answer["result"]["structuredContent"], result, "{tool}");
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
fn short_resume_forwards_string_empty_and_array_inputs() {
    let door = Door::new(verbs(), ran(b"ok"));
    let server = door.server();
    for speak in BOTH {
        for (input, told) in [
            (json!("continue"), json!("continue".as_bytes())),
            (json!(""), json!([])),
            (json!([1, 2, 3]), json!([1, 2, 3])),
        ] {
            let named = json!({"run_ref": "01", "input": input});
            let answer = call(&server, speak, "resume", named);
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            let run = door.run();
            assert_eq!(run["verb"], "codemode.resume");
            assert_eq!(run["args"], json!({"run": "01", "input": told}));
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
    let mut full = Replies::new(0);
    full.full = true;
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
        assert!(
            takes.get("required").is_none(),
            "both are optional: {takes}"
        );
        for (door, replies, first) in [
            (&door, &full, "codemode_execute"),
            (&without_code_mode, &short, "memory_search"),
            (&resume_alone, &short, "reply_more"),
        ] {
            let server = door.server();
            let tools = listed(&server, replies, speak);
            assert_eq!(names(&tools)[0], first);
            assert!(!names(&tools).contains(&"help"), "{:?}", names(&tools));
            // What is not listed is no tool, in the words of any other name.
            let asked = |name| {
                let params = json!({"name": name, "arguments": {}});
                said(&server, replies, &speak("tools/call", params))["error"].clone()
            };
            let (help, other) = (asked("help"), asked("helper"));
            assert_eq!(help["code"], -32602, "{help}");
            let word = help["message"].as_str().unwrap();
            assert_eq!(word.replace("help", "helper"), other["message"]);
        }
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
        assert!(!failed && all.contains("Granted verbs:\ncodemode.execute\n"));
        assert!(
            all.contains("\nnotes.find (reads): "),
            "as the setting says: {all}"
        );
        assert!(
            setup.ends_with(&all),
            "one text at the start and here: {setup}"
        );
        for nothing in [
            json!({"path": null, "search": " "}),
            json!({"args": {}}),
            json!({"place": {}}),
        ] {
            assert_eq!(help(nothing), (false, all.clone()));
        }

        let (failed, one) = help(json!({"path": "memory.search"}));
        assert!(
            !failed && one.starts_with("memory.search (reads): "),
            "{one}"
        );
        let form = host_node::forms::form_name("memory.search_query").unwrap();
        let fields = server.forms.schema(&form).unwrap();
        assert!(one.contains(&fields.to_string()), "its whole schema: {one}");
        assert!(one.contains("await memory.search(input)"), "{one}");
        assert!(
            one.contains("__callVerb(\"memory.search\", input)"),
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
        let help = |path: &str| call(&server, speak, "help", json!({"path": path}));
        let answer = help("notes.find");
        let why = "help.refused: input schema for notes.find (notes.form.find) is not available in \
                   this server's walked forms";
        assert_eq!(text(&answer), (true, why.to_owned()));
        let error = &answer["result"]["structuredContent"]["error"];
        assert_eq!(*error, json!({"word": "help.refused", "message": why}));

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
            let (failed, whole) = text(&help(verb));
            assert!(!failed, "{whole}");
            let form = host_node::forms::form_name(form).unwrap();
            let schema = server.forms.schema(&form).unwrap();
            for part in [
                format!(" input: {schema}\n"),
                format!("await {verb}({input})."),
                format!("__callVerb(\"{verb}\", {input}).{fields}"),
            ] {
                assert!(whole.contains(&part), "{part} is told: {whole}");
            }
        }

        // The schema holds the names of the fields too, and so do the words of which are required. The
        // listing between the two names each field itself.
        let (_, whole) = text(&help("memory.search"));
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

#[test]
fn a_long_help_comes_in_parts_by_reply_more() {
    let mut many = verbs();
    many.as_array_mut().unwrap().extend((0..60).map(|n| {
        json!({"name": format!("work.step_{n}"), "input": "a.form.input", "output": "a.form.output",
               "writes": false, "power": "a.power", "owner": "work", "granted": true})
    }));
    let door = Door::new(many, Value::Null);
    let server = door.server();
    for speak in BOTH {
        let replies = Replies::new(700);
        let ask = |tool: &str, arguments: Value| {
            let params = json!({"name": tool, "arguments": arguments});
            text(&said(&server, &replies, &speak("tools/call", params)))
        };
        for arguments in [
            json!({}),
            json!({"path": "work"}),
            json!({"search": "step"}),
        ] {
            let whole = text(&call(&server, speak, "help", arguments.clone())).1;
            let (mut joined, mut parts) = (String::new(), 0);
            let mut part = ask("help", arguments).1;
            loop {
                let (line, body) = part.split_once('\n').unwrap();
                joined += body;
                parts += 1;
                let (_, cursor) = line.split_once(", cursor ").unwrap();
                let (cursor, _) = cursor.split_once(':').unwrap();
                if cursor == "none" {
                    break;
                }
                part = ask("reply_more", json!({"cursor": cursor})).1;
            }
            assert!(parts > 1, "{whole}");
            assert_eq!(joined, whole);
        }
    }
}
