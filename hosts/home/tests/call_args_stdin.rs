//! `oneiron call <verb> --args-stdin` (row m3-call-args-from-stdin): the whole arguments of a call, as JSON, read
//! from the standard input, so that no word of them is on the command line of the process: other processes of the
//! machine may read that line, and Linux takes at most 131,072 bytes in one word of it. Each test runs the real
//! program against a live `oneiron run`, both ways in: the Owner at his side of the door, and an agent, let in with
//! its own key, at the seats' side. In front of each side is a socket of the test that hands every byte on, both
//! ways, and keeps each line a client wrote, so that what reached the door is compared byte for byte.

use host_home as _;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

/// The most bytes Linux takes in one word of a process's command line (`MAX_ARG_STRLEN`).
const ONE_WORD_AT_MOST: usize = 131_072;

/// The arguments of `notes.find` for the word quince, their fields in an order of their own (neither the form's
/// nor sorted).
const FIND_QUINCE: &str = r#"{"words":"quince","count":null,"kind":null}"#;

/// The two ways in: the Owner at his side of the door (`ONEIRON_DOOR`, no `--as`), and an agent at the seats' side,
/// its calls proved by its own key, which the Owner enrolled (`--as <folder>`).
#[derive(Clone, Copy, Debug)]
enum Way {
    Owner,
    Agent,
}

impl Way {
    /// The source a note written this way says: an agent states nothing in a person's name.
    fn source(self) -> &'static str {
        match self {
            Way::Owner => "UserStated",
            Way::Agent => "Generated",
        }
    }
}

/// A socket of the test in front of one side of the door: each connection to it is handed on to the door, every
/// byte both ways, and each line the client wrote is kept, in the order the lines came.
struct Kept {
    path: PathBuf,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Kept {
    fn before(door: &Path, path: PathBuf) -> Kept {
        let listener = UnixListener::bind(&path).expect("the test's socket binds");
        let lines = Arc::new(Mutex::new(Vec::new()));
        let (door, kept) = (door.to_path_buf(), lines.clone());
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let (door, kept) = (door.clone(), kept.clone());
                std::thread::spawn(move || hand_on(client, &door, &kept));
            }
        });
        Kept { path, lines }
    }

    /// Every line written through this socket since the last look, as it was written.
    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().expect("the kept lines"))
    }

    /// The one `call` line written since the last look (its beats and challenges left out).
    fn one_call(&self) -> String {
        let calls: Vec<String> = self
            .taken()
            .into_iter()
            .filter(|line| method(line) == "call")
            .collect();
        assert_eq!(
            calls.len(),
            1,
            "one call reached the door, not {}",
            calls.len()
        );
        calls.into_iter().next().expect("one call")
    }
}

/// One connection to the test's socket, handed on to the door: the door's bytes go back as they come, and each line
/// of the client's is kept before it is handed on.
fn hand_on(client: UnixStream, door: &Path, kept: &Mutex<Vec<String>>) {
    let Ok(mut to_door) = UnixStream::connect(door) else {
        return;
    };
    let (Ok(mut answers), Ok(mut to_client)) = (to_door.try_clone(), client.try_clone()) else {
        return;
    };
    let back = std::thread::spawn(move || {
        let _ = std::io::copy(&mut answers, &mut to_client);
        let _ = to_client.shutdown(Shutdown::Write);
    });
    let mut lines = BufReader::new(client);
    let mut line = Vec::new();
    while lines
        .read_until(b'\n', &mut line)
        .is_ok_and(|read| read > 0)
    {
        kept.lock()
            .expect("the kept lines")
            .push(String::from_utf8_lossy(&line).into_owned());
        if to_door.write_all(&line).is_err() {
            break;
        }
        line.clear();
    }
    let _ = to_door.shutdown(Shutdown::Write);
    let _ = back.join();
}

/// The method of a request line.
fn method(line: &str) -> String {
    let request: Value = serde_json::from_str(line).unwrap_or_default();
    request["method"].as_str().unwrap_or_default().to_string()
}

/// The params of a call line: each field by its name, as the raw JSON text the client wrote for it.
fn params_of(line: &str) -> BTreeMap<String, String> {
    let request: BTreeMap<String, &RawValue> =
        serde_json::from_str(line).expect("a request is JSON");
    let params: BTreeMap<String, &RawValue> =
        serde_json::from_str(request["params"].get()).expect("its params are an object");
    params
        .into_iter()
        .map(|(name, value)| (name, value.get().to_string()))
        .collect()
}

/// The program run to its end with `args`, its door at `door` (as `ONEIRON_DOOR`), and `input` on its standard
/// input. No key folder or harness session of the environment it runs in is lent to it.
fn program(door: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(PROGRAM)
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut stdin = child.stdin.take().expect("its standard input");
    let input = input.to_vec();
    // Handed over beside the wait: a program that ends before it reads it all has closed its end, and no more is
    // taken.
    let writer = std::thread::spawn(move || drop(stdin.write_all(&input)));
    let output = child.wait_with_output().expect("the program ends");
    writer.join().expect("the input is handed over");
    output
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What a run printed, for a message (its first 2000 characters of each).
fn said(output: &Output) -> String {
    let short = |bytes: &[u8]| text(bytes).chars().take(2000).collect::<String>();
    format!(
        "exit {:?}: {} {}",
        output.status.code(),
        short(&output.stdout),
        short(&output.stderr)
    )
}

fn path(at: &Path) -> &str {
    at.to_str().expect("a path in UTF-8")
}

/// `args` with `more` after them.
fn and<'a>(args: &[&'a str], more: &[&'a str]) -> Vec<&'a str> {
    [args, more].concat()
}

/// The answer a run printed, as JSON.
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

/// The arguments of `notes.create` for a note of `title`, without its text, from `source`.
fn note_without_text(title: &str, source: &str) -> Value {
    let overrides =
        json!({"extraction": null, "level": null, "retention": null, "archive_after_days": null});
    json!({
        "kind": "observation",
        "title": title,
        "tags": [],
        "about": [],
        "overrides": overrides,
        "source": source,
        "written_from": [],
        "origin": null,
    })
}

/// The arguments of `notes.create` for a note of `title` and `text`, from `source`, as JSON text.
fn note(title: &str, text: &str, source: &str) -> String {
    let mut args = note_without_text(title, source);
    args["text"] = json!(text);
    args.to_string()
}

/// The arguments of `notes.find` for `words` in the form's plain bytes, in hex, as `--args-raw` takes them.
fn find_raw(words: &str) -> String {
    let args = pack_notes::forms::FindArgs {
        words: words.into(),
        kind: None,
        count: None,
    };
    core_pack_api::base::hex::encode(&postcard::to_allocvec(&args).expect("plain data"))
}

/// A row's key, as a receipt lists its bytes, in hex.
fn hex(key: &Value) -> String {
    let bytes = key.as_array().expect("the bytes of a key");
    bytes
        .iter()
        .map(|byte| format!("{:02x}", byte.as_u64().expect("a byte")))
        .collect()
}

/// A vault made in a folder of its own and served by `oneiron run` with the seats' side of its door, the pack notes
/// installed, and an agent the Owner let in with its own key; a socket of the test in front of each side.
struct Vault {
    dir: tempfile::TempDir,
    host: Option<Child>,
    place: String,
    /// The folder of the agent's own key.
    key: PathBuf,
    owners: Kept,
    seats: Kept,
}

impl Vault {
    fn new() -> Vault {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let at = |name: &str| dir.path().join(name);
        let (data, keys, seats) = (at("vault"), at("keys"), at("seats"));
        let door = keys.join("door");
        let made = program(
            &door,
            &["make", path(&data), path(&keys), "--first-person", "Ann"],
            b"",
        );
        assert!(made.status.success(), "make: {}", said(&made));
        // `made vault <id> on machine <id>, commit N`
        let printed = text(&made.stdout);
        let words = printed.split_whitespace();
        let machine = words
            .skip_while(|word| *word != "machine")
            .nth(1)
            .expect("the machine");
        let machine = machine.trim_end_matches(',').to_string();
        let log = |name: &str| File::create(at(name)).expect("a log file");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .arg("--seats")
            .arg(&seats)
            .stdout(log("host.out"))
            .stderr(log("host.err"))
            .spawn()
            .expect("the host starts");
        let (owners, seats_kept) = (
            Kept::before(&door, at("owners.kept")),
            Kept::before(&seats, at("seats.kept")),
        );
        let mut vault = Vault {
            dir,
            host: Some(host),
            place: String::new(),
            key: PathBuf::new(),
            owners,
            seats: seats_kept,
        };
        vault.wait_for_the_door(&seats);
        vault.owners_act(&["install", "notes"], "install notes");
        let id = program(&door, &["id"], b"");
        assert!(id.status.success(), "id: {}", said(&id));
        vault.place = text(&id.stdout).trim().to_string();
        vault.key = vault.let_in_an_agent(&machine);
        vault
    }

    /// The Owner's side of the door, `<keys>/door`.
    fn door(&self) -> PathBuf {
        self.dir.path().join("keys").join("door")
    }

    /// What the host printed, for a message.
    fn host_said(&self) -> String {
        let read =
            |name: &str| std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default();
        format!("{} {}", read("host.out"), read("host.err"))
    }

    fn wait_for_the_door(&mut self, seats: &Path) {
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err() || UnixStream::connect(seats).is_err() {
            let host = self.host.as_mut().expect("the host runs");
            if let Some(ended) = host.try_wait().expect("the host's state") {
                panic!(
                    "the host ended before its door answered ({ended}): {}",
                    self.host_said()
                );
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the door answers within 30 s: {}",
                self.host_said()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// An act of the Owner's at his side of the door, straight (no socket of the test): its answer, done.
    fn owners_act(&self, args: &[&str], what: &str) -> Value {
        done(&program(&self.door(), args, b""), what)
    }

    /// The Owner lets an agent in at his side of the door: invited and accepted, given the role member in the
    /// vault, its machine named as this one, and its own key, made with `key new` in a folder of its own, enrolled
    /// (with his one confirm where the enrolment is held). The folder of the key.
    fn let_in_an_agent(&self, machine: &str) -> PathBuf {
        let invite = json!({
            "kind": "Agent",
            "label": "seat",
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false,
        });
        let invited = self.owners_act(
            &["call", "people.invite", &invite.to_string()],
            "people.invite",
        );
        let person = invited["output"]["person"]
            .as_str()
            .expect("the person invited")
            .to_string();
        let accept = json!({"invitation": invited["output"]["invitation"]});
        self.owners_act(
            &["call", "people.accept", &accept.to_string()],
            "people.accept",
        );
        let role =
            json!({"holder": {"kind": "Person", "id": person}, "role": "member", "reach": "Vault"});
        self.owners_act(
            &["call", "grant.give_role", &role.to_string()],
            "grant.give_role",
        );
        let named = json!({"agent": person, "machine": machine, "moved_from": null});
        self.owners_act(
            &["call", "machine.name_agent", &named.to_string()],
            "machine.name_agent",
        );
        let folder = self.dir.path().join("agent-key");
        let made = program(
            &self.door(),
            &["key", "new", path(&folder), "--person", &person],
            b"",
        );
        assert!(made.status.success(), "key new: {}", said(&made));
        let enrol_args = answer(&made)["args_raw"]
            .as_str()
            .expect("the arguments of the enrolment")
            .to_string();
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            "the agent's key enrolled",
            "--args-raw",
            &enrol_args,
        ];
        let enrolled = answer(&program(&self.door(), &enrol, b""));
        if enrolled["answer"] == "held" {
            self.confirm(&enrolled);
            let start = Instant::now();
            while answer(&program(&self.door(), &enrol, b""))["answer"] != "done" {
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "the confirmed enrolment is done within 30 s"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        } else {
            assert_eq!(enrolled["answer"], "done", "people.enrol_key: {enrolled}");
        }
        folder
    }

    /// The Owner's one confirm, at his side of the door, of a held act: the one ask its receipt opened, answered
    /// yes.
    fn confirm(&self, held: &Value) {
        let changed = held["receipt"]["changed"]
            .as_array()
            .expect("the rows the held act changed");
        let asks: Vec<String> = changed
            .iter()
            .filter(|row| row["table"] == "checkin.ask")
            .map(|row| hex(&row["key"]))
            .collect();
        assert_eq!(asks.len(), 1, "the held act opened one ask: {held}");
        let open = self.owners_act(&["call", "checkin.open_asks", "null"], "checkin.open_asks");
        let open = open["output"].as_array().expect("the open asks");
        let ask = open
            .iter()
            .find(|ask| ask["ask"] == asks[0].as_str())
            .expect("the held act's ask is open");
        let yes = json!({
            "ask": asks[0],
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
            "effect": ask["effect"],
        });
        self.owners_act(
            &["call", "checkin.answer", &yes.to_string()],
            "checkin.answer",
        );
    }

    /// One run of the program the way `way` goes in, through the test's socket in front of that side of the door.
    fn call(&self, way: Way, args: &[&str], input: &[u8]) -> Output {
        match way {
            Way::Owner => program(&self.owners.path, args, input),
            Way::Agent => program(
                &self.seats.path,
                &and(&["--as", path(&self.key)], args),
                input,
            ),
        }
    }

    /// The test's socket in front of the side of the door `way` goes in at.
    fn kept(&self, way: Way) -> &Kept {
        match way {
            Way::Owner => &self.owners,
            Way::Agent => &self.seats,
        }
    }

    /// The ids of the notes `notes.find` finds for `words`, read by the Owner.
    fn found(&self, words: &str) -> Vec<Value> {
        let find = json!({"words": words, "kind": null, "count": null}).to_string();
        let found = self.owners_act(
            &["call", "notes.find", "--place", &self.place, &find],
            "notes.find",
        );
        let found = found["output"].as_array().expect("the notes found");
        found
            .iter()
            .map(|seen| seen["note"]["note"].clone())
            .collect()
    }

    /// The text of the note `note` (its id), read whole by the Owner.
    fn text_of(&self, note: &Value) -> String {
        let view = json!({"note": note}).to_string();
        let read = self.owners_act(
            &["call", "notes.brief.view", "--place", &self.place, &view],
            "notes.brief.view",
        );
        read["output"]["text"]
            .as_str()
            .expect("the note's text")
            .to_string()
    }

    /// Stops the host through the door and waits for its end, which closes the vault.
    fn stop(mut self) {
        let stopped = program(&self.door(), &["stop"], b"");
        assert!(stopped.status.success(), "stop: {}", said(&stopped));
        let start = Instant::now();
        while self
            .host
            .as_mut()
            .expect("the host runs")
            .try_wait()
            .expect("the host's state")
            .is_none()
        {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the host ends within 30 s of the stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        self.host = None;
        assert!(
            self.host_said().contains("closed at commit"),
            "the host ends well: {}",
            self.host_said()
        );
    }
}

impl Drop for Vault {
    /// A test that failed leaves no host running.
    fn drop(&mut self) {
        if let Some(host) = self.host.as_mut() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

/// The same call, its arguments on the command line or on the standard input (as they are, with a line break after
/// them, or with spaces and line breaks around them), reaches the door as the same line, byte for byte, and is
/// answered the same. Arguments written over several lines reach it on one line, their fields in their order. A
/// write told again under its own name from the standard input is the first one: one note, and the first answer.
#[test]
fn a_call_with_its_arguments_on_the_standard_input_reaches_the_door_as_from_the_command_line() {
    let v = Vault::new();
    let quince = note(
        "Quince",
        "the quince by the gate fruits late",
        Way::Owner.source(),
    );
    let created = v.call(
        Way::Owner,
        &["call", "notes.create", "--place", &v.place, &quince],
        b"",
    );
    done(&created, "notes.create on the command line");
    v.owners.taken();

    let find = ["call", "notes.find", "--place", v.place.as_str()];
    let on_the_line = v.call(Way::Owner, &and(&find, &[FIND_QUINCE]), b"");
    let on_the_line = done(&on_the_line, "notes.find on the command line");
    let line = v.owners.one_call();
    assert_eq!(
        params_of(&line)["args"],
        FIND_QUINCE,
        "the arguments on the command line travel as written"
    );
    assert_eq!(
        on_the_line["output"].as_array().map(Vec::len),
        Some(1),
        "the quince is found: {on_the_line}"
    );
    let from_stdin = and(&find, &["--args-stdin"]);
    let inputs = [
        FIND_QUINCE.to_string(),
        format!("{FIND_QUINCE}\n"),
        format!("{FIND_QUINCE}\r\n"),
        format!(" \t\n{FIND_QUINCE}\n\n"),
    ];
    for input in inputs {
        let read = done(
            &v.call(Way::Owner, &from_stdin, input.as_bytes()),
            "notes.find from the standard input",
        );
        assert_eq!(
            v.owners.one_call(),
            line,
            "{input:?} reaches the door as on the command line, byte for byte"
        );
        assert_eq!(
            read["output"], on_the_line["output"],
            "{input:?} is answered the same"
        );
    }

    let pretty = "{\n  \"words\": \"quince\",\r\n  \"count\": null,\n  \"kind\": null\n}\n";
    let read = done(
        &v.call(Way::Owner, &from_stdin, pretty.as_bytes()),
        "notes.find over several lines",
    );
    let (sent, first) = (params_of(&v.owners.one_call()), params_of(&line));
    let one_line = "{   \"words\": \"quince\",    \"count\": null,   \"kind\": null }";
    assert_eq!(
        sent["args"], one_line,
        "the arguments travel on one line, their fields in their order"
    );
    assert_eq!(
        (&sent["verb"], &sent["place"]),
        (&first["verb"], &first["place"]),
        "the same verb at the same place"
    );
    assert_eq!(
        read["output"], on_the_line["output"],
        "arguments over several lines are answered the same"
    );

    let medlar = note(
        "Medlar",
        "the medlar by the shed is picked after the first frost",
        Way::Owner.source(),
    );
    let create = [
        "call",
        "notes.create",
        "--place",
        v.place.as_str(),
        "--call",
        "the medlar, once",
    ];
    let first = v.call(Way::Owner, &and(&create, &[medlar.as_str()]), b"");
    let first_answer = done(&first, "notes.create on the command line");
    let first_line = v.owners.one_call();
    let again = v.call(
        Way::Owner,
        &and(&create, &["--args-stdin"]),
        format!("{medlar}\n").as_bytes(),
    );
    assert_eq!(
        v.owners.one_call(),
        first_line,
        "the same call reached the door, byte for byte"
    );
    assert_eq!(
        text(&again.stdout),
        text(&first.stdout),
        "the write told again is answered with the first answer"
    );
    assert_eq!(
        v.found("medlar"),
        vec![first_answer["output"]["note"].clone()],
        "one note, not two"
    );
    v.stop();
}

/// Arguments longer than Linux takes in one word of a command line travel on the standard input, both ways in: they
/// reach the door whole, the write is done, and the note reads back intact.
#[test]
fn arguments_longer_than_one_word_of_a_command_line_are_written_whole_from_the_standard_input() {
    let v = Vault::new();
    for way in [Way::Owner, Way::Agent] {
        let words = "the medlar by the shed is picked after the first frost ".repeat(2_700);
        let long = format!("{way:?} writes {words}and that is all");
        let args = note("Long", &long, way.source());
        assert!(
            args.len() > ONE_WORD_AT_MOST,
            "{way:?}: {} bytes of arguments",
            args.len()
        );
        let written = v.call(
            way,
            &["call", "notes.create", "--place", &v.place, "--args-stdin"],
            args.as_bytes(),
        );
        let written = done(&written, "a long notes.create from the standard input");
        let sent = params_of(&v.kept(way).one_call());
        assert!(
            sent["args"] == args,
            "{way:?}: the arguments reach the door whole"
        );
        assert_eq!(
            written["output"]["bytes"],
            long.len(),
            "{way:?}: the note holds every byte of its text"
        );
        assert!(
            v.text_of(&written["output"]["note"]) == long,
            "{way:?}: the note reads back intact"
        );
    }
    v.stop();
}

/// `--args-stdin` takes the whole arguments: beside JSON on the command line (before it or after it), `--stdin
/// <field>`, `--args-raw <hex>`, `--raw <hex>` or a second `--args-stdin`, the command line does not read (exit 2),
/// and a standard input that holds no JSON, or nothing, is refused (exit 2) as arguments that are no JSON. Both ways
/// in, nothing of any of them reaches the door; a call that reads does, through the same socket.
#[test]
fn args_stdin_beside_other_arguments_or_without_json_is_refused_and_nothing_reaches_the_door() {
    let v = Vault::new();
    let raw = find_raw("quince");
    for way in [Way::Owner, Way::Agent] {
        let find = ["call", "notes.find", "--place", v.place.as_str()];
        let beside: [&[&str]; 6] = [
            &[FIND_QUINCE, "--args-stdin"],
            &["--args-stdin", FIND_QUINCE],
            &["--args-stdin", "--stdin", "words"],
            &["--args-stdin", "--args-raw", &raw],
            &["--raw", &raw, "--args-stdin"],
            &["--args-stdin", "--args-stdin"],
        ];
        for flags in beside {
            let refused = v.call(way, &and(&find, flags), FIND_QUINCE.as_bytes());
            assert_eq!(
                refused.status.code(),
                Some(2),
                "{way:?} {flags:?} does not read: {}",
                said(&refused)
            );
            assert!(
                refused.stdout.is_empty() && !refused.stderr.is_empty(),
                "{way:?} {flags:?}: {}",
                said(&refused)
            );
        }
        let no_json = [
            "",
            " \n",
            "{\"words\":",
            "quince",
            "{\"words\":\"quince\"}\n{\"words\":\"medlar\"}",
        ];
        for input in no_json {
            let refused = v.call(way, &and(&find, &["--args-stdin"]), input.as_bytes());
            assert_eq!(
                refused.status.code(),
                Some(2),
                "{way:?} {input:?} is refused: {}",
                said(&refused)
            );
            let words = text(&refused.stderr);
            assert!(
                words.contains("the arguments are no JSON"),
                "{way:?} {input:?}: {}",
                said(&refused)
            );
        }
        assert_eq!(
            v.kept(way).taken(),
            Vec::<String>::new(),
            "{way:?}: nothing of a refused call reached the door"
        );
        let read = v.call(way, &and(&find, &["--args-stdin"]), FIND_QUINCE.as_bytes());
        done(&read, "notes.find from the standard input");
        assert_eq!(
            params_of(&v.kept(way).one_call())["args"],
            FIND_QUINCE,
            "{way:?}: a call that reads reaches it"
        );
    }
    v.stop();
}

/// The agent's calls, proved by its own key at the seats' side, take `--args-stdin` as the Owner's do: the call
/// that reaches the door carries the same verb, place, name and arguments as from the command line, is answered the
/// same, and a write told again under its own name is the first one. The other ways of giving arguments are as they
/// were: JSON on the command line travels as written, `--stdin <field>` adds its field to it, and `--args-raw <hex>`
/// and `--raw <hex>` carry the form's plain bytes.
#[test]
fn args_stdin_goes_in_both_ways_and_the_other_ways_of_giving_arguments_are_as_they_were() {
    let v = Vault::new();
    let quince = note(
        "Quince",
        "the agent writes of the quince by the gate",
        Way::Agent.source(),
    );
    let create = [
        "call",
        "notes.create",
        "--place",
        v.place.as_str(),
        "--call",
        "the agent's quince",
    ];
    let first = v.call(Way::Agent, &and(&create, &[quince.as_str()]), b"");
    let first_answer = done(&first, "the agent's notes.create on the command line");
    let first_sent = params_of(&v.seats.one_call());
    let again = v.call(
        Way::Agent,
        &and(&create, &["--args-stdin"]),
        format!("{quince}\n").as_bytes(),
    );
    let again_sent = params_of(&v.seats.one_call());
    for field in ["verb", "place", "call", "args"] {
        assert_eq!(
            again_sent[field], first_sent[field],
            "the agent's {field} reaches the door the same"
        );
    }
    assert_eq!(
        text(&again.stdout),
        text(&first.stdout),
        "the write told again is answered with the first answer"
    );
    assert_eq!(
        v.found("quince"),
        vec![first_answer["output"]["note"].clone()],
        "one note, not two"
    );

    let find = ["call", "notes.find", "--place", v.place.as_str()];
    let on_the_line = done(
        &v.call(Way::Agent, &and(&find, &[FIND_QUINCE]), b""),
        "the agent's notes.find",
    );
    let line = params_of(&v.seats.one_call());
    let from_stdin = v.call(
        Way::Agent,
        &and(&find, &["--args-stdin"]),
        FIND_QUINCE.as_bytes(),
    );
    let read = done(
        &from_stdin,
        "the agent's notes.find from the standard input",
    );
    let sent = params_of(&v.seats.one_call());
    for field in ["verb", "place", "args"] {
        assert_eq!(
            sent[field], line[field],
            "the agent's {field} reaches the door the same"
        );
    }
    assert_eq!(
        read["output"], on_the_line["output"],
        "the agent's read is answered the same"
    );

    let found = done(
        &v.call(Way::Owner, &and(&find, &[FIND_QUINCE]), b""),
        "notes.find on the command line",
    );
    assert_eq!(
        params_of(&v.owners.one_call())["args"],
        FIND_QUINCE,
        "JSON on the command line travels as written"
    );
    let raw = find_raw("quince");
    for flag in ["--args-raw", "--raw"] {
        let by_raw = done(
            &v.call(Way::Owner, &and(&find, &[flag, &raw]), b""),
            "notes.find in plain bytes",
        );
        let sent = params_of(&v.owners.one_call());
        assert_eq!(
            sent.get("args_raw"),
            Some(&format!("\"{raw}\"")),
            "{flag} carries the plain bytes"
        );
        assert!(
            !sent.contains_key("args"),
            "{flag} carries no JSON arguments: {sent:?}"
        );
        assert_eq!(
            by_raw["output_raw"], found["output_raw"],
            "{flag} finds what the JSON arguments find"
        );
    }

    let without_text = note_without_text("Plum", Way::Owner.source()).to_string();
    let plum = "the plum tree on the north wall flowers first";
    let field = [
        "call",
        "notes.create",
        "--place",
        v.place.as_str(),
        without_text.as_str(),
        "--stdin",
        "text",
    ];
    let created = done(
        &v.call(Way::Owner, &field, plum.as_bytes()),
        "notes.create with --stdin text",
    );
    let sent = params_of(&v.owners.one_call());
    let with_text = format!(
        "{},\"text\":{}}}",
        &without_text[..without_text.len() - 1],
        json!(plum)
    );
    assert_eq!(
        sent["args"], with_text,
        "--stdin adds its field, last, to the arguments on the command line"
    );
    assert_eq!(
        sent["stdin"], "\"text\"",
        "--stdin names its field to the door"
    );
    assert_eq!(
        v.text_of(&created["output"]["note"]),
        plum,
        "the note holds the standard input as its text"
    );
    v.stop();
}
