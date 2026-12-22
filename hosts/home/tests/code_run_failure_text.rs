//! What a failed program said, through the live door (row code-run-says-why-a-program-failed). A
//! member's program that ends on an uncaught error ends `Failed` with the word it always had, and
//! the run's `output` is the error's own text: at most 4,096 bytes of UTF-8, never half a character.
//! The text is on the run's end row: a resume that comes to no other end answers it again, also
//! after a stop of the host, and `codemode.result.read` still reads finished runs alone. A run that
//! finishes, ends on a hold, or runs out of its budget or its time ends as it did before.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::runner::{FENCE_IN_PROGRAM, TRAP_TEXT_BYTES, TrapText, with_trap_text};
use core_pack_api::{ActInput, ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_home as _;
use host_node::child::FENCE_NOT_PROVED;
use host_node::fenced_code::{GUEST_BUDGET, GUEST_TRAPPED};
use host_node::forms::DOOR_FRAME;
use host_node::program::fenced_runner;
use pack_code_mode::forms::{
    self as code_forms, ResultRead, RunAnswer, RunEnd, RunNamed, RunState, TypeDiagnostics,
};
use pack_code_mode::{end_key, verbs, words};
use proofs_host::Machine;
use serde_json::{Value, json};
use std::fs::File;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

/// The most the row lets a run's output hold of an error's text.
const MOST: usize = 4_096;

const REVIEW_OFF: &str =
    r#"{"key":"codemode.outside_code.review","place":"Vault","value":{"Bool":false}}"#;
const NO_TIME: &str = r#"{"key":"codemode.run_deadline_ms","place":"Vault","value":{"Int":1}}"#;

/// One test of this file at a time: each reads its vault's rows in this process once its host has
/// stopped, and a process another test starts just then holds a copy of the lock for a moment.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("whole characters of UTF-8")
}

/// What a run of the program printed, for a message.
fn said(output: &Output) -> String {
    let short = |bytes: &[u8]| -> String {
        let whole = String::from_utf8_lossy(bytes);
        whole.chars().take(3000).collect()
    };
    let (out, err) = (short(&output.stdout), short(&output.stderr));
    format!("exit {:?}: {out} {err}", output.status.code())
}

fn path(at: &Path) -> &str {
    at.to_str().expect("a path in UTF-8")
}

/// The program run to its end with `args`, its door at `door`.
fn oneiron(door: &Path, args: &[&str]) -> Output {
    Command::new(PROGRAM)
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::null())
        .output()
        .expect("the program runs")
}

/// The answer a call printed, as JSON.
fn answer(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("the answer is JSON ({e}): {}", said(output)))
}

/// The answer of a call that is done.
fn done(output: &Output, what: &str) -> Value {
    assert!(output.status.success(), "{what}: {}", said(output));
    let answer = answer(output);
    assert_eq!(answer["answer"], "done", "{what}: {}", said(output));
    answer
}

/// A done answer's output in its form's plain bytes.
fn output_raw(answer: &Value) -> Vec<u8> {
    let raw = answer["output_raw"].as_str().expect("the output in hex");
    hex::decode_vec_any_case(raw).expect("hex")
}

/// Asks again until `ready`, for a while.
fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A vault made by `oneiron make`, served by `oneiron run` with the seats' side of its door, and a
/// member let in who runs programs there with a key of its own.
struct Live {
    machine: Machine,
    host: Option<Child>,
    place: String,
    member: PathBuf,
}

impl Live {
    /// Code mode and notes installed, the review of outside code off, and an agent let in with a
    /// narrow Grant: `notes.archive` is not in it.
    fn open() -> Live {
        let machine = Machine::new();
        let door = machine.keys().join("door");
        let (vault, keys) = (machine.data(), machine.keys());
        let first = ["make", path(&vault), path(&keys), "--first-person", "Ann"];
        let made = oneiron(&door, &first);
        assert!(made.status.success(), "make: {}", said(&made));
        // `made vault <id> on machine <id>, commit N`
        let printed = text(&made.stdout);
        let mut after = printed.split_whitespace().skip_while(|w| *w != "machine");
        let id = after.nth(1).expect("the machine").trim_end_matches(',');
        let member = machine.folder().join("member-key");
        let place = text(&oneiron(&door, &["id"]).stdout).trim().to_string();
        let mut live = Live {
            machine,
            host: None,
            place,
            member,
        };
        live.start();
        for pack in ["notes", "codemode"] {
            live.owner_done(&["install", pack], pack);
        }
        until("codemode comes into force", || {
            let off = live.owner(&["call", "setting.set", REVIEW_OFF]);
            off.status.success()
        });
        live.let_in(id);
        live
    }

    fn door(&self) -> PathBuf {
        self.machine.keys().join("door")
    }

    fn seats(&self) -> PathBuf {
        self.machine.folder().join("seats")
    }

    fn host_said(&self) -> String {
        let read = |name: &str| std::fs::read_to_string(self.machine.folder().join(name));
        let read = |name: &str| read(name).unwrap_or_default();
        format!("{} {}", read("host.out"), read("host.err"))
    }

    /// `oneiron run`, once both sides of its door answer.
    fn start(&mut self) {
        let log = |name: &str| File::create(self.machine.folder().join(name)).expect("a log");
        let mut run = Command::new(PROGRAM);
        run.arg("run")
            .args([self.machine.data(), self.machine.keys()])
            .arg("--seats")
            .arg(self.seats());
        run.stdout(log("host.out")).stderr(log("host.err"));
        self.host = Some(run.spawn().expect("the host starts"));
        until("the door answers", || {
            let open = |at: PathBuf| UnixStream::connect(at).is_ok();
            open(self.door()) && open(self.seats())
        });
    }

    /// Stops the host through the door and waits for its end, which closes the vault.
    fn stop(&mut self) {
        let stopped = self.owner(&["stop"]);
        assert!(stopped.status.success(), "stop: {}", said(&stopped));
        let mut host = self.host.take().expect("the host runs");
        until("the host ends after its stop", || {
            host.try_wait().expect("the host's state").is_some()
        });
        let closed = self.host_said().contains("closed at commit");
        assert!(closed, "the host ends well: {}", self.host_said());
    }

    fn owner(&self, args: &[&str]) -> Output {
        oneiron(&self.door(), args)
    }

    fn owner_done(&self, args: &[&str], what: &str) -> Value {
        done(&self.owner(args), what)
    }

    /// A call of the member's at the seats' side, at the vault's place.
    fn call(&self, verb: &str, args: &Value) -> Output {
        let (key, args) = (path(&self.member), args.to_string());
        let call = ["--as", key, "call", verb, "--place", &self.place, &args];
        oneiron(&self.seats(), &call)
    }

    /// The Owner's reply to the one ask a held act opened, confirmed by his hand.
    fn answer_ask_of(&self, held: &Value, reply: &str) {
        assert_eq!(held["answer"], "held", "{held}");
        let changed = held["receipt"]["changed"].as_array().expect("changed rows");
        let ask = changed.iter().find(|row| row["table"] == "checkin.ask");
        let key = ask.expect("the held act opened an ask")["key"].as_array();
        let byte = |byte: &Value| format!("{:02x}", byte.as_u64().expect("a byte"));
        let ask: String = key.expect("its key").iter().map(byte).collect();
        let open = self.owner_done(&["call", "checkin.open_asks", "null"], "open_asks");
        let open = open["output"].as_array().expect("the open asks").clone();
        let seen = open.iter().find(|seen| seen["ask"] == *ask);
        let effect = &seen.expect("the ask is open")["effect"];
        let yes = json!({"ask": ask, "reply": reply, "proof": "ConfirmByHand", "effect": effect});
        self.owner_done(&["call", "checkin.answer", &yes.to_string()], "answer");
    }

    /// The Owner's act, confirmed by him where the vault holds it for that.
    fn owner_confirmed(&self, verb: &str, args: &[&str]) {
        let call = [&["call", verb, "--call", verb], args].concat();
        let first = answer(&self.owner(&call));
        if first["answer"] == "held" {
            self.answer_ask_of(&first, "ApproveOnce");
        }
        until(verb, || answer(&self.owner(&call))["answer"] == "done");
    }

    /// The Owner lets the member in: its person, its machine, its own key and its narrow Grant.
    /// With no role and no mode row, the member's first note goes through without an ask.
    fn let_in(&self, machine: &str) {
        let call = |verb: &str, args: Value| {
            self.owner_done(&["call", verb, &args.to_string()], verb)["output"].clone()
        };
        let invited = call(
            "people.invite",
            json!({"kind": "Agent", "label": "member", "lasts": 86_400_000, "by_link": false,
                "asks_account": false}),
        );
        let person = invited["person"].as_str().expect("the person");
        call(
            "people.accept",
            json!({"invitation": invited["invitation"]}),
        );
        call(
            "machine.name_agent",
            json!({"agent": person, "machine": machine, "moved_from": null}),
        );
        let made = self.owner(&["key", "new", path(&self.member), "--person", person]);
        assert!(made.status.success(), "key new: {}", said(&made));
        let made = answer(&made);
        let enrol = made["args_raw"].as_str().expect("the enrolment");
        self.owner_confirmed("people.enrol_key", &["--args-raw", enrol]);
        let granted = json!([
            verbs::EXECUTE,
            verbs::RESUME,
            verbs::RESULT_READ,
            powers::READ,
            "notes.create",
            "notes.find",
            "memory.erase"
        ]);
        let give = json!({
            "holder": {"kind": "Person", "id": person}, "role": null, "powers": granted,
            "reach": "Vault", "kind": "Ordinary", "line_maxima": {}, "widens": null,
        });
        self.owner_confirmed("grant.give", &[&give.to_string()]);
        done(&self.call("notes.create", &note("Pear")), "a first note");
    }

    /// The member's program run, and the door's whole answer.
    fn execute(&self, language: &str, code: &str, imports: &[&str]) -> (RunAnswer, Value) {
        self.execute_framed(language, code, imports, &[])
    }

    /// [`Live::execute`], the program calling its imports `framed` with whole frames of its own.
    fn execute_framed(
        &self,
        language: &str,
        code: &str,
        imports: &[&str],
        framed: &[&str],
    ) -> (RunAnswer, Value) {
        let args = json!({"code": code, "input": [], "imports": imports, "source": "Vault",
            "framed": framed, "language": language});
        let answer = done(&self.call(verbs::EXECUTE.as_str(), &args), code);
        let ran = code_forms::read(&output_raw(&answer)).expect("the run's answer reads");
        (ran, answer)
    }

    /// Whether this host admits a Python runner, as its startup line says.
    fn runs_python(&self) -> bool {
        let line = "code runner: python3 behind host.fence.linux_landlock_run";
        self.host_said().contains(line)
    }

    fn resume(&self, run: Id) -> RunAnswer {
        let args = serde_json::to_value(RunNamed { run }).expect("JSON");
        let resumed = done(&self.call(verbs::RESUME.as_str(), &args), "codemode.resume");
        code_forms::read(&output_raw(&resumed)).expect("the run's answer reads")
    }

    /// Every row of the vault, read while its host is stopped.
    fn stored(&mut self) -> Vec<(RowKey, Row)> {
        self.stop();
        let rows = self.machine.stored_rows();
        self.start();
        rows
    }

    /// The member's program fails with the word of a guest's error, the text `said` its output. A
    /// resume answers the same, and there is no result to read.
    fn fails(
        &self,
        language: &str,
        code: &str,
        imports: &[&str],
        calls: u64,
        said: &str,
    ) -> Failed {
        let (ran, answer) = self.execute(language, code, imports);
        assert_eq!(receipt(&answer), receipt_of_a_run(calls), "{code}");
        assert!(
            ran.output.len() <= MOST,
            "{code}: {} bytes",
            ran.output.len()
        );
        let failed = Failed::of(&ran);
        let word = GUEST_TRAPPED;
        let state = RunState::Failed { word };
        assert_eq!(
            (&failed.state, failed.calls),
            (&state, calls),
            "{code}: {ran:?}"
        );
        assert_eq!(failed.said, said, "{code}");
        assert_eq!(Failed::of(&self.resume(ran.run)), failed, "{code}: resumed");
        let (run, from, len) = (ran.run, 0, 1 << 20);
        let read = serde_json::to_value(ResultRead { run, from, len }).expect("JSON");
        let read = self.call(verbs::RESULT_READ.as_str(), &read);
        let none = words::NO_RESULT;
        assert!(!read.status.success(), "{code}: {}", self::said(&read));
        assert!(
            self::said(&read).contains(none.as_str()),
            "{code}: {}",
            self::said(&read)
        );
        failed
    }

    /// Each failure's text is on its run's end row, in the row's own `output`, and a resume after
    /// the stop of the host answers it once more.
    fn are_kept(&mut self, failures: &[Failed]) {
        let rows = self.stored();
        for failed in failures {
            let kept = RunEnd {
                state: failed.state.clone(),
                output: failed.said.clone().into_bytes(),
                kept: None,
            };
            assert_eq!(end_row(&rows, failed.run), kept);
            assert_eq!(&Failed::of(&self.resume(failed.run)), failed);
        }
    }
}

impl Drop for Live {
    /// A test that failed leaves no host running.
    fn drop(&mut self) {
        if let Some(host) = self.host.as_mut() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

/// What the answer of a failed run tells, on the run itself and on each resume of it.
#[derive(Clone, Debug, PartialEq)]
struct Failed {
    run: Id,
    state: RunState,
    calls: u64,
    said: String,
}

impl Failed {
    fn of(ran: &RunAnswer) -> Failed {
        Failed {
            run: ran.run,
            state: ran.state.clone(),
            calls: ran.calls,
            said: text(&ran.output),
        }
    }
}

fn end_row(rows: &[(RowKey, Row)], run: Id) -> RunEnd {
    let end = rows.iter().find(|(key, _)| *key == end_key(run));
    let (_, row) = end.expect("the run's end row");
    row.read_in_form().expect("it reads in its form")
}

/// What the receipt of a run says in every vault alike: its verb, its end, its word, the acts in it
/// and the tables of the rows it changed.
fn receipt(answer: &Value) -> Value {
    let receipt = &answer["receipt"];
    let changed = receipt["changed"].as_array().expect("changed rows");
    let tables: Vec<_> = changed.iter().map(|row| &row["table"]).collect();
    let [verb, end, word, acts] = ["verb", "end", "word", "acts"].map(|name| &receipt[name]);
    json!([verb, end, word, acts, tables])
}

/// [`receipt`] of a run with no call of its program's, or with one, however it ended.
fn receipt_of_a_run(calls: u64) -> Value {
    let tables = match calls {
        0 => vec![
            "codemode.result",
            "gate.call",
            "grant.nonce",
            "memory.lineage",
            "memory.record",
        ],
        1 => vec![
            "codemode.call",
            "codemode.result",
            "gate.call",
            "grant.nonce",
            "memory.lineage",
            "memory.lineage",
            "memory.record",
        ],
        more => panic!("no program here makes {more} calls"),
    };
    json!([verbs::EXECUTE, "Applied", null, [], tables])
}

/// The arguments of `notes.create` for an agent's note.
fn note(title: &str) -> Value {
    json!({
        "kind": "observation", "title": title, "text": "the tree by the wall flowers early", "tags": [], "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null,
            "archive_after_days": null},
        "source": "Generated", "written_from": [], "origin": null,
    })
}

/// The text of an error whose message is `character` over and over: `head`, then as many as fit.
fn cut(head: &str, character: char) -> String {
    let fits = (MOST - head.len()) / character.len_utf8();
    format!("{head}{}", character.to_string().repeat(fits))
}

/// (a) and (b) for JavaScript.
#[test]
fn a_members_javascript_says_why_it_failed_and_its_resume_says_it_again() {
    let _one = one_at_a_time();
    let mut live = Live::open();
    let js = |code: &str, imports: &[&str], calls: u64, said: &str| {
        live.fails("javascript", code, imports, calls, said)
    };
    let id = Id::of(Purpose::new("code_run_failure_text"), &[b"note"]);
    let archive = json!({ "note": id });
    let archive = format!(r#"await globalThis.__callVerb("notes.archive", {archive})"#);
    let archives = ["notes.archive"];
    let mut failures = vec![
        // Its name and its message.
        js(
            r#"throw new Error("no such note");"#,
            &[],
            0,
            "Error: no such note",
        ),
        js("const x = 1; x();", &[], 0, "TypeError: not a function"),
        // A refused verb's `Denied`, with the Gate's word: as thrown, and thrown on in other words.
        js(
            &format!("{archive};"),
            &archives,
            1,
            "Denied: grant.missing_power",
        ),
        js(
            &format!(
                "try {{ {archive}; }} catch (e) {{ throw new Denied(e.word, 'not archived'); }}"
            ),
            &archives,
            1,
            "Denied: grant.missing_power: not archived",
        ),
        // The call before the error is answered in this run alone: a replay is handed a marker in
        // its answer's place, and would fail on that.
        js(
            r#"const found = await notes.find({ words: "quince", kind: null, count: null });
               throw new Error("no such note, of " + found.length);"#,
            &["notes.find"],
            1,
            "Error: no such note, of 0",
        ),
        // Said before the error, or finished before it: neither is what the error says.
        js(
            "console.log('looking'); finish('found'); throw new RangeError('too far');",
            &[],
            0,
            "RangeError: too far",
        ),
        // Text no component of the host could hand over as it is.
        js(
            r#"throw new Error("cut \ud83d here\0, and on");"#,
            &[],
            0,
            "Error: cut \u{fffd} here\u{fffd}, and on",
        ),
        js(
            "throw new Error('y'.repeat(3 << 20));",
            &[],
            0,
            &cut("Error: ", 'y'),
        ),
    ];
    // Characters of two, three and four bytes. The bound falls inside the first and the last.
    for (character, bytes) in [('é', 4_095), ('雪', 4_096), ('🐈', 4_095)] {
        let said = cut("Error: ", character);
        assert_eq!(said.len(), bytes, "{character}");
        let code = format!("throw new Error('{character}'.repeat(5000));");
        failures.push(js(&code, &[], 0, &said));
    }
    // Arguments that are not the verb's form never reach the Gate: the host's own word says so.
    let code = r#"await globalThis.__callVerb("notes.archive", { nope: 1 });"#;
    let (ran, _) = live.execute("javascript", code, &archives);
    let unread = text(&ran.output);
    assert!(
        unread.starts_with(&format!("Denied: {DOOR_FRAME}: ")),
        "{unread}"
    );
    assert_eq!(unread.matches(DOOR_FRAME).count(), 1, "{unread}");
    failures.push(js(code, &archives, 0, &unread));

    live.are_kept(&failures);
    live.stop();
}

/// (c), and (b) for Python. A host that admits no Python runner starts no Python program, and its
/// run says nothing.
#[test]
fn a_members_python_says_why_it_failed_and_its_resume_says_it_again() {
    let _one = one_at_a_time();
    let mut live = Live::open();
    if !live.runs_python() {
        let (ran, _) = live.execute("python", "1/0", &[]);
        let word = FENCE_NOT_PROVED;
        assert_eq!(
            (ran.state, ran.output),
            (RunState::Failed { word }, Vec::new())
        );
        return;
    }
    let python = |code: &str, imports: &[&str], calls: u64, said: &str| {
        live.fails("python", code, imports, calls, said)
    };
    let wrong = |name: &str| format!("def {name}(a):\n    return a\n{name}()");
    let mut failures = vec![
        python("1/0", &[], 0, "ZeroDivisionError: division by zero"),
        // The whole name of the error, as the last line of its traceback has it.
        python(
            "import json\njson.loads('')",
            &["json.loads"],
            0,
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)",
        ),
        // Printed before the error: not what the error says.
        python(
            "print('looking')\nlen(5)",
            &["print", "len"],
            0,
            "TypeError: object of type 'int' has no len()",
        ),
        // A refused verb's, with the Gate's word.
        python(
            "notes.archive('')",
            &["notes.archive"],
            1,
            "Refused: grant.missing_power",
        ),
        // The traceback of this one says where it is just before the last line.
        python(
            "def found(a, a):\n    return a",
            &[],
            0,
            "SyntaxError: duplicate argument 'a' in function definition",
        ),
        python(
            &wrong("found"),
            &[],
            0,
            "TypeError: found() missing 1 required positional argument: 'a'",
        ),
        python(&wrong(&"f".repeat(5000)), &[], 0, &cut("TypeError: ", 'f')),
    ];
    // Characters of two and three bytes, in the note that Python has under this error from 3.14 on:
    // the error's own line is first. The bound falls inside the first of them.
    let own = "TypeError: Object of type bytes is not JSON serializable";
    for (character, bytes) in [('é', 4_095), ('雪', 4_096)] {
        let noted = cut(&format!("{own}\nwhen serializing dict item '"), character);
        assert_eq!(noted.len(), bytes, "{character}");
        let key = character.to_string().repeat(5000);
        let code = format!("import json\njson.dumps({{'{key}': b''}})");
        let (ran, _) = live.execute("python", &code, &["json.dumps"]);
        let told = text(&ran.output);
        assert!(told == noted || told == own, "{told}");
        failures.push(python(&code, &["json.dumps"], 0, &told));
    }

    live.are_kept(&failures);
    live.stop();
}

/// (d) The answer, the end row and the receipt of a run that finishes, of one that ends on a hold
/// and of ones that run out of budget or time, in the bytes they had before a failed run said why.
#[test]
fn a_run_that_finishes_is_held_or_runs_out_ends_in_the_bytes_it_did() {
    let _one = one_at_a_time();
    let mut live = Live::open();
    let finishes = "console.log('no'); finish('forty-two');";
    let mut runs = vec![
        live.execute("javascript", finishes, &[]),
        live.execute("javascript", "while (true) {}", &[]),
    ];
    assert_eq!(runs[0].0.state, RunState::Finished);
    assert_eq!(runs[1].0.state, RunState::Failed { word: GUEST_BUDGET });
    // An erase is asked of the Owner. It names its place in the frame, which only bytes can hold.
    if live.runs_python() {
        let place = serde_json::from_value(runs[0].1["receipt"]["place"].clone());
        let id = Id::of(Purpose::new("code_run_failure_text"), &[b"row"]);
        let row = postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, id)).expect("plain data");
        let frame = ActInput {
            place: Some(place.expect("the act's place")),
            args: row,
            ..ActInput::default()
        };
        let bytes: String = frame
            .encode()
            .iter()
            .map(|b| format!("\\x{b:02x}"))
            .collect();
        let erase = format!("memory.erase(b'{bytes}')\nprint('gone')");
        let imports = ["memory.erase", "print"];
        let held = live.execute_framed("python", &erase, &imports, &imports[..1]);
        assert_eq!(held.0.state, RunState::EndedOnHeld { held: None });
        runs.push(held);
    }
    // Exercise a real hold even on a host without Python.
    let owner = live.owner_done(&["call", "vault.read", "null"], "the Owner");
    let id = Id::of(Purpose::new("code_run_failure_text"), &[b"ask for notes"]);
    let ask = json!({"Put": {"id": id, "about": {"Effect": "notes.rows"}, "at": "Vault",
        "whom": "Everyone", "mode": "AlwaysAsk",
        "author": {"PolicyHolder": owner["receipt"]["actor"]["id"]}}});
    live.owner_confirmed("checkin.write_mode_row", &[&ask.to_string()]);
    let create = format!("await notes.create({}); finish('created');", note("Medlar"));
    let held = live.execute("javascript", &create, &["notes.create"]);
    assert_eq!(held.0.state, RunState::EndedOnHeld { held: None });
    runs.push(held);

    live.owner_done(&["call", "setting.set", NO_TIME], "the deadline");
    let expired = live.execute("javascript", "finish('late');", &[]);
    assert_eq!(expired.0.state, RunState::Expired);
    runs.push(expired);

    let rows = live.stored();
    let word = GUEST_BUDGET;
    let out = [&[2, word.as_str().len() as u8], word.as_str().as_bytes()].concat();
    let unchecked = code_forms::encode(&TypeDiagnostics::not_checked());
    for (ran, answer) in &runs {
        let end = end_row(&rows, ran.run);
        // The state as the member is told it and as the row has it, the calls and the output.
        let (told, kept, calls, output) = match &end.state {
            RunState::Finished => (vec![1], vec![1], 0, b"\x09forty-two".to_vec()),
            RunState::Failed { .. } => (out.clone(), out.clone(), 0, vec![0]),
            // The act's id is kept, and not told to the member.
            RunState::EndedOnHeld { held: Some(held) } => (
                vec![5, 0],
                [vec![5, 1], code_forms::encode(held)].concat(),
                1,
                vec![0],
            ),
            RunState::Expired => (vec![6], vec![6], 0, vec![0]),
            other => panic!("{other:?}"),
        };
        let run = code_forms::encode(&ran.run);
        let whole = [&run[..], &told, &[calls], &output, &unchecked].concat();
        assert_eq!(output_raw(answer), whole, "{ran:?}");
        // No large bytes are kept.
        assert_eq!(
            code_forms::encode(&end),
            [kept, output, vec![0]].concat(),
            "{ran:?}"
        );
        assert_eq!(receipt(answer), receipt_of_a_run(ran.calls), "{ran:?}");
    }
    live.stop();
}

/// Holds all the memory it is given, down to the last few bytes, and asks for more.
const ALL_THE_MEMORY: &str = "
held = []
for size in (1 << 28, 1 << 24, 1 << 20, 1 << 16, 1 << 12, 1 << 8, 1 << 5):
    try:
        while True: held.append(bytes(size))
    except MemoryError: pass
while True: held.append([held])
";

/// What no Python program at the door can end on today (its screen refuses `raise` and loops),
/// asked of the host's own runner: an error with no message is its name, also where no memory is
/// left to word more of it, and half a surrogate pair is spelled out.
#[test]
fn a_python_error_has_its_text_whatever_is_in_it_and_however_little_memory_is_left() {
    let _one = one_at_a_time();
    let mut runner = fenced_runner().expect("the host's runner");
    for (code, said) in [
        ("raise ValueError()", "ValueError"),
        ("raise ValueError('cut \\ud83d')", "ValueError: cut \\ud83d"),
        ("raise ValueError('one\\ntwo')", "ValueError: one\ntwo"),
        ("raise ValueError('é' * 5000)", &cut("ValueError: ", 'é')),
        ("raise ValueError('雪' * 5000)", &cut("ValueError: ", '雪')),
        (ALL_THE_MEMORY, "MemoryError"),
    ] {
        let guest = ContentHash::of(code.as_bytes());
        let start = RunnerStart::new(guest, Vec::new(), FENCE_IN_PROGRAM, Vec::new());
        let instance = RunnerInstance::new([2; 32]);
        let (step, told) =
            with_trap_text(|| runner.start([1; 32], instance, &start, code.as_bytes()));
        let RunnerStep::Trapped { word } = step else {
            panic!("{code}: {step:?}")
        };
        if word == FENCE_NOT_PROVED {
            assert_eq!(told, None, "no Python runner on this host");
            continue;
        }
        let told = told.map(|told| text(&told.into_bytes()));
        assert_eq!(
            (word, told.as_deref()),
            (GUEST_TRAPPED, Some(said)),
            "{code}"
        );
    }
}

/// The bound itself, at every width of a character and every place it can fall in one: never over
/// it, never half a character, and nothing left out that would have fitted.
#[test]
fn a_trap_text_is_the_longest_run_of_whole_characters_within_the_bound() {
    assert_eq!(TRAP_TEXT_BYTES, MOST);
    for character in ['y', 'é', '雪', '🐈'] {
        for before in 0..4 {
            for around in MOST - 8..MOST + 8 {
                let long = character.to_string().repeat(around / character.len_utf8());
                let whole = format!("{}{long}", "x".repeat(before));
                let kept = text(&TrapText::new(&whole).into_bytes());
                assert!(whole.starts_with(&kept) && kept.len() <= MOST);
                let next = whole[kept.len()..].chars().next();
                assert!(next.is_none_or(|next| kept.len() + next.len_utf8() > MOST));
            }
        }
    }
}
