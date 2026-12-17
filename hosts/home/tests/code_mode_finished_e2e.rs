//! Finished code mode, end to end (row m3-code-mode-finished-e2e). The real program `oneiron`
//! through its live door: a member's TypeScript program reads its input, writes and reads notes and
//! catches a refusal, each inner call receipted to the member, with the auto-attached checker's
//! feedback; a runaway program is stopped and the host serves the next; a member's guarded erase
//! waits for the Owner across a stop and a run. The real Gate with the host's own runner in
//! process: a held import ends the run (short-run rule) or is caught as `Held`, never as `Denied`,
//! and only a hold the host gave ends a run on one; a JavaScript run resumes after a reopen; a
//! host-filled port operation reaches its tool only on its open route. Only the target packs are
//! fixtures.

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::vault::{ReceiptsAsk, ReceiptsPage};
use core_gate::types::{HeldId, LocalPort, LocalRunner, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::{classes, effects};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach, powers};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{RecordBody, RecordId, TABLE_ENTITY, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::runner::{
    FENCE_JS_IN_PROGRAM, GuestStep, IMPORT_HELD, ImportAnswer, InProgramFence, InProgramGuest,
};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, PlaceFrom, PortAnswer, PortCall, PortDecl, PortOperation, RunnerInstance,
    RunnerStart, RunnerStep, Undo, VerbDecl, Version,
};
use host_node::Host;
use host_node::fenced_code::GUEST_TRAPPED;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use host_node::typecheck::{DEFAULT_TSRS_REL_PATH, TSRS_BIN_ENV};
use pack_code_mode::call_journal::{CallAnswer, JournalEntry};
use pack_code_mode::forms::TypecheckStatus;
use pack_code_mode::forms::{
    self as code_forms, Execute, RunAnswer, RunNamed, RunState, RunStatus,
};
use pack_code_mode::{call_key, keys, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, owner_call, refused};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs::File;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

/// The Owner turns the review of outside code off for his scratch vault: the programs come through
/// the door.
const REVIEW_OFF: &str =
    r#"{"key":"codemode.outside_code.review","place":"Vault","value":{"Bool":false}}"#;

/// What the member's program writes, reads and is refused, through the live door. It declares the
/// run's input itself (the declaration is erased before it runs): the checker reads it as `string`,
/// so the mismatch on line 4 is reported as TS2322.
const MEMBER_TS: &str = r#"declare const input: string;
declare function finish(value: string): void;
declare class Denied extends Error { word: string; }
const bad: number = input;
const made = (await notes.create({
  kind: "observation", title: "Quince", text: "the quince by the gate fruits late, " + input,
  tags: [], about: [],
  overrides: { extraction: null, level: null, retention: null, archive_after_days: null },
  source: "Generated", written_from: [], origin: null,
})) as { note: string };
const found = (await notes.find({ words: "quince", kind: null, count: null })) as {
  note: { note: string };
}[];
let denied = "";
try {
  await (globalThis as any).__callVerb("notes.archive", { note: made.note });
} catch (e) {
  if (e instanceof Denied && e.word === "grant.missing_power") denied = e.word;
}
finish(JSON.stringify({ input, created: made.note, found: found.map((f) => f.note.note), denied }));
"#;

/// The verbs the member's narrow Grant names: code mode's, the two of notes its program calls, the
/// erase it asks for itself, and the read power the caller surface needs (`pack.list_verbs`).
/// `notes.archive` is not among them.
fn member_powers() -> Vec<String> {
    let verbs = [
        "codemode.execute",
        "codemode.status",
        "codemode.resume",
        "codemode.result.read",
        "notes.create",
        "notes.find",
        "memory.erase",
    ];
    let mut names: Vec<String> = verbs.map(String::from).to_vec();
    names.push(powers::READ.as_str().to_string());
    names
}

/// One test of this file at a time. Each JavaScript load proves the Python fence beside it in a
/// child process, which holds a copy of this process's descriptors for a moment: a keystore lock
/// among them makes a vault that another test reopens just then refuse to open
/// (`secret.keystore_locked`).
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What a run of the program printed, for a message.
fn said(output: &Output) -> String {
    let short = |bytes: &[u8]| text(bytes).chars().take(3000).collect::<String>();
    let (out, err) = (short(&output.stdout), short(&output.stderr));
    format!("exit {:?}: {out} {err}", output.status.code())
}

fn path(at: &Path) -> &str {
    at.to_str().expect("a path in UTF-8")
}

/// The program run to its end with `args`, its door at `door`. No key folder or session of the
/// test's own environment is lent to it.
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
fn done_at_door(output: &Output, what: &str) -> Value {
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

fn run_answer(answer: &Value) -> RunAnswer {
    code_forms::read(&output_raw(answer)).expect("the run's answer reads")
}

/// A row's key, as a receipt lists its bytes, in hex.
fn key_hex(key: &Value) -> String {
    let bytes = key.as_array().expect("the bytes of a key");
    bytes
        .iter()
        .map(|byte| format!("{:02x}", byte.as_u64().expect("a byte")))
        .collect()
}

/// The arguments of `notes.create` for an agent's note, as the door reads them.
fn note_args(title: &str, text: &str) -> String {
    let overrides =
        json!({"extraction": null, "level": null, "retention": null, "archive_after_days": null});
    let args = json!({
        "kind": "observation", "title": title, "text": text, "tags": [], "about": [],
        "overrides": overrides, "source": "Generated", "written_from": [], "origin": null,
    });
    args.to_string()
}

/// The arguments of `codemode.execute` as the door reads them.
fn execute_args(language: &str, code: &str, input: &str, imports: &[&str]) -> String {
    let args = json!({
        "code": code, "input": input.as_bytes(), "imports": imports,
        "source": "Vault", "framed": [], "language": language,
    });
    args.to_string()
}

/// The environment of a live host for the checker: the sealed box has a scratch HOME, with the
/// read-only tools beside Cargo's home. Where neither `ONEIRON_TSRS_BIN` nor `$HOME` holds tsrs,
/// the host is pointed at that one.
fn tsrs_env() -> Option<(&'static str, OsString)> {
    let named = std::env::var_os(TSRS_BIN_ENV).is_some_and(|bin| !bin.is_empty());
    let at_home = std::env::var_os("HOME")
        .is_some_and(|home| Path::new(&home).join(DEFAULT_TSRS_REL_PATH).is_file());
    let beside_cargo = std::env::var_os("CARGO_HOME")
        .and_then(|cargo| Some(Path::new(&cargo).parent()?.join(DEFAULT_TSRS_REL_PATH)))
        .filter(|tsrs| tsrs.is_file());
    beside_cargo
        .filter(|_| !named && !at_home)
        .map(|tsrs| (TSRS_BIN_ENV, tsrs.into_os_string()))
}

/// A member let in at the live door: its person and the folder of its own key.
struct Agent {
    person: String,
    key: PathBuf,
}

/// A vault made by `oneiron make` in a folder of its own, served by `oneiron run` with the seats'
/// side of its door, and a place of a world to call at.
struct Live {
    dir: tempfile::TempDir,
    host: Option<Child>,
    machine: String,
    place: String,
}

impl Live {
    fn made() -> Live {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let at = |name: &str| dir.path().join(name);
        let door = at("keys").join("door");
        let first = ["--first-person", "Ann"];
        let made = oneiron(
            &door,
            &[&["make", path(&at("vault")), path(&at("keys"))], &first[..]].concat(),
        );
        assert!(made.status.success(), "make: {}", said(&made));
        // `made vault <id> on machine <id>, commit N`
        let printed = text(&made.stdout);
        let machine = printed
            .split_whitespace()
            .skip_while(|word| *word != "machine")
            .nth(1);
        let machine = machine
            .expect("the machine")
            .trim_end_matches(',')
            .to_string();
        let id = oneiron(&door, &["id"]);
        assert!(id.status.success(), "id: {}", said(&id));
        let place = text(&id.stdout).trim().to_string();
        Live {
            dir,
            host: None,
            machine,
            place,
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The Owner's side of the door.
    fn door(&self) -> PathBuf {
        self.at("keys").join("door")
    }

    /// The seats' side, where a caller is proved by its own key.
    fn seats(&self) -> PathBuf {
        self.at("seats")
    }

    fn host_said(&self) -> String {
        let read = |name: &str| std::fs::read_to_string(self.at(name)).unwrap_or_default();
        format!("{} {}", read("host.out"), read("host.err"))
    }

    /// `oneiron run`, with `env` beside the test's own, once both sides of its door answer.
    fn start(&mut self, env: Option<(&str, OsString)>) {
        let log = |name: &str| File::create(self.at(name)).expect("a log file");
        let mut run = Command::new(PROGRAM);
        run.arg("run")
            .arg(self.at("vault"))
            .arg(self.at("keys"))
            .arg("--seats")
            .arg(self.seats());
        run.envs(env)
            .stdout(log("host.out"))
            .stderr(log("host.err"));
        self.host = Some(run.spawn().expect("the host starts"));
        let start = Instant::now();
        let answers = |at: PathBuf| UnixStream::connect(at).is_ok();
        while !(answers(self.door()) && answers(self.seats())) {
            let host = self.host.as_mut().expect("the host runs");
            let ended = host.try_wait().expect("the host's state");
            assert!(
                ended.is_none(),
                "the host ended ({ended:?}): {}",
                self.host_said()
            );
            let waited = start.elapsed();
            assert!(
                waited < Duration::from_secs(60),
                "no door in 60 s: {}",
                self.host_said()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The host's startup line of its code runner.
    fn runner_line(&self) -> String {
        let out = std::fs::read_to_string(self.at("host.out")).unwrap_or_default();
        let line = out.lines().find(|line| line.starts_with("code runner:"));
        line.unwrap_or_else(|| panic!("no runner line: {}", self.host_said()))
            .to_string()
    }

    /// Stops the host through the door and waits for its end, which closes the vault.
    fn stop(&mut self) {
        let stopped = self.owner(&["stop"]);
        assert!(stopped.status.success(), "stop: {}", said(&stopped));
        let mut host = self.host.take().expect("the host runs");
        let start = Instant::now();
        while host.try_wait().expect("the host's state").is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "the host ends after its stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let closed = self.host_said().contains("closed at commit");
        assert!(closed, "the host ends well: {}", self.host_said());
    }

    fn owner(&self, args: &[&str]) -> Output {
        oneiron(&self.door(), args)
    }

    fn agent(&self, agent: &Agent, args: &[&str]) -> Output {
        oneiron(&self.seats(), &[&["--as", path(&agent.key)], args].concat())
    }

    fn owner_done(&self, args: &[&str], what: &str) -> Value {
        done_at_door(&self.owner(args), what)
    }

    /// The Owner's act at the door that is done, the first time or, as the vault holds some acts
    /// for his one confirm, once he confirmed it: told again under its own name until done.
    fn owner_confirmed(&self, verb: &str, args: &str, what: &str) -> Value {
        let call = ["call", verb, "--call", what, args];
        let first = answer(&self.owner(&call));
        if first["answer"] == "held" {
            self.answer_ask(&self.ask_of(&first), "ApproveOnce");
            let start = Instant::now();
            while answer(&self.owner(&call))["answer"] != "done" {
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "{what} is done once confirmed"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        done_at_door(&self.owner(&call), what)
    }

    /// The one ask a held act's receipt opened.
    fn ask_of(&self, held: &Value) -> String {
        let changed = held["receipt"]["changed"]
            .as_array()
            .expect("the rows the held act changed");
        let asks: Vec<String> = changed
            .iter()
            .filter(|row| row["table"] == "checkin.ask")
            .map(|row| key_hex(&row["key"]))
            .collect();
        assert_eq!(asks.len(), 1, "the held act opened one ask: {held}");
        asks[0].clone()
    }

    fn open_asks(&self) -> Vec<Value> {
        let open = self.owner_done(&["call", "checkin.open_asks", "null"], "checkin.open_asks");
        open["output"].as_array().expect("the open asks").clone()
    }

    /// The Owner's reply to an open ask, confirmed by his hand.
    fn answer_ask(&self, ask: &str, reply: &str) {
        let open = self.open_asks();
        let seen = open.iter().find(|seen| seen["ask"] == ask);
        let seen = seen.unwrap_or_else(|| panic!("the ask {ask} is open: {open:?}"));
        let yes =
            json!({"ask": ask, "reply": reply, "proof": "ConfirmByHand", "effect": seen["effect"]});
        self.owner_done(
            &["call", "checkin.answer", &yes.to_string()],
            "checkin.answer",
        );
    }

    /// The Owner installs `packs` (codemode among them) and turns the review of outside code off,
    /// told again until codemode, installed for the host's next turn, is in force to take the
    /// setting.
    fn code_mode(&self, packs: &[&str]) {
        for pack in packs {
            self.owner_done(&["install", pack], pack);
        }
        let start = Instant::now();
        while !self
            .owner(&["call", "setting.set", REVIEW_OFF])
            .status
            .success()
        {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "codemode comes into force"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// An agent that holds no role is asked for each act of reversible work (the class of
    /// `codemode.execute` and of the notes it writes). Its first such act, a note of its own at the
    /// place, is held, and the Owner answers that ask "stop asking": a go, and the core's standing
    /// row that this member's reversible work there is not asked again (the in-process tests write
    /// the same "never ask" row).
    fn stop_asking(&self, agent: &Agent) {
        let note = note_args("Pear", "the pear by the wall flowers early");
        let first = ["call", "notes.create", "--place", &self.place, &note];
        let held = answer(&self.agent(agent, &first));
        assert_eq!(
            held["answer"], "held",
            "an agent with no role is asked: {held}"
        );
        self.answer_ask(&self.ask_of(&held), "StopAsking");
    }

    /// The Owner lets an agent in: invited and accepted, its machine named as this one, its own key
    /// made with `key new` and enrolled (with his one confirm), and a narrow Grant of `powers` over
    /// the whole vault.
    fn let_in_an_agent(&self, powers: &[String]) -> Agent {
        let invite = json!({
            "kind": "Agent", "label": "member", "lasts": 86_400_000, "by_link": false,
            "asks_account": false,
        });
        let invited = self.owner_done(&["call", "people.invite", &invite.to_string()], "invite");
        let person = invited["output"]["person"]
            .as_str()
            .expect("the person")
            .to_string();
        let accept = json!({"invitation": invited["output"]["invitation"]});
        self.owner_done(
            &["call", "people.accept", &accept.to_string()],
            "people.accept",
        );
        let named = json!({"agent": person, "machine": self.machine, "moved_from": null});
        self.owner_done(
            &["call", "machine.name_agent", &named.to_string()],
            "name_agent",
        );
        let key = self.at("agent-key");
        let made = self.owner(&["key", "new", path(&key), "--person", &person]);
        assert!(made.status.success(), "key new: {}", said(&made));
        let enrol = answer(&made)["args_raw"]
            .as_str()
            .expect("the enrolment")
            .to_string();
        let call = [
            "call",
            "people.enrol_key",
            "--call",
            "the agent's key",
            "--args-raw",
            &enrol,
        ];
        let enrolled = answer(&self.owner(&call));
        if enrolled["answer"] == "held" {
            self.answer_ask(&self.ask_of(&enrolled), "ApproveOnce");
        }
        let start = Instant::now();
        while answer(&self.owner(&call))["answer"] != "done" {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the enrolment is done"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
        let give = json!({
            "holder": {"kind": "Person", "id": person}, "role": null, "powers": powers,
            "reach": "Vault", "kind": "Ordinary", "line_maxima": {}, "widens": null,
        });
        self.owner_confirmed("grant.give", &give.to_string(), "the member's narrow grant");
        Agent { person, key }
    }

    /// Every receipt the Owner's `vault.receipts` lists, page by page.
    fn receipts(&self) -> ReceiptsPage {
        let mut all = ReceiptsPage {
            receipts: Vec::new(),
            next: None,
        };
        let mut after = None;
        loop {
            let ask = ReceiptsAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
            };
            let raw = hex::encode(&postcard::to_allocvec(&ask).expect("plain data"));
            let page = self.owner_done(&["call", "vault.receipts", "--args-raw", &raw], "receipts");
            let page: ReceiptsPage = postcard::from_bytes(&output_raw(&page)).expect("a page");
            all.receipts.extend(page.receipts);
            after = page.next;
            if after.is_none() {
                break all;
            }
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

/// The member's TypeScript program through the live door with the checker the host attaches by
/// itself: it reads its input, writes a note and finds it, catches the Grant's refusal of the verb
/// it was not given as `Denied`, and finishes; every inner receipt names the member. Then the
/// member's direct erase of that note is held for the Owner, its ask outlives a stop and a run of
/// the host, and his one yes applies the erase once.
#[test]
fn a_members_typescript_program_runs_through_the_live_door_and_its_erase_waits_for_the_owner() {
    let _one = one_at_a_time();
    let mut live = Live::made();
    live.start(tsrs_env());
    let line = live.runner_line();
    assert!(
        line.starts_with("code runner: python3 behind host.fence.linux_landlock_run")
            && line.contains("QuickJS"),
        "{line}"
    );
    live.code_mode(&["notes", "codemode"]);
    let agent = live.let_in_an_agent(&member_powers());
    live.stop_asking(&agent);
    let imports = ["notes.create", "notes.find", "notes.archive"];
    let execute = execute_args("typescript", MEMBER_TS, "pear", &imports);
    let call = ["call", "codemode.execute", "--place", &live.place, &execute];
    let ran = done_at_door(&live.agent(&agent, &call), "the member's codemode.execute");
    let ran = run_answer(&ran);
    assert_eq!(ran.state, RunState::Finished, "{ran:?}");
    let output: Value = serde_json::from_slice(&ran.output).expect("the program's JSON");
    assert_eq!(output["input"], "pear", "{output}");
    let created = output["created"].clone();
    assert!(created.is_string(), "{output}");
    assert!(
        output["found"]
            .as_array()
            .expect("found")
            .contains(&created),
        "{output}"
    );
    assert_eq!(output["denied"], "grant.missing_power", "{output}");
    let checked = &ran.type_diagnostics;
    assert_eq!(checked.status, TypecheckStatus::Checked, "{checked:?}");
    let mismatch = checked.diagnostics.iter().find(|d| d.code == "TS2322");
    let mismatch = mismatch.unwrap_or_else(|| panic!("no TS2322: {checked:?}"));
    assert_eq!((mismatch.line, mismatch.column), (4, 7), "{checked:?}");

    let member = Holder {
        kind: HolderKind::Person,
        id: serde_json::from_value(json!(agent.person)).expect("the member's id"),
    };
    let receipts = live.receipts().receipts;
    let outer: Vec<_> = receipts
        .iter()
        .filter(|r| r.verb == verbs::EXECUTE && r.actor == member)
        .collect();
    assert_eq!(outer.len(), 1, "{receipts:?}");
    let inner: Vec<_> = receipts
        .iter()
        .filter(|r| r.outer == Some(outer[0].call))
        .collect();
    for verb in ["notes.create", "notes.find"] {
        let applied = inner
            .iter()
            .any(|r| r.verb.as_str() == verb && r.end == ReceiptEnd::Applied);
        assert!(applied, "{verb} has its receipt: {inner:?}");
    }
    assert!(
        inner.iter().all(|r| r.actor == member),
        "every inner call is the member's: {inner:?}"
    );

    // The member's own erase of the note's row is guarded: held for the Owner, across a stop and a
    // run.
    let note: Id = serde_json::from_value(created).expect("the note's id");
    let row =
        hex::encode(&postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, note)).expect("a key"));
    let place = live.place.clone();
    let erase = [
        "call",
        "memory.erase",
        "--call",
        "the member's erase",
        "--place",
        &place,
    ];
    let erase = [&erase[..], &["--args-raw", &row]].concat();
    let before: Vec<Value> = live.open_asks();
    let held = answer(&live.agent(&agent, &erase));
    assert_eq!(
        held["answer"], "held",
        "the erase waits for the Owner: {held}"
    );
    let opened: Vec<Value> = live
        .open_asks()
        .into_iter()
        .filter(|a| !before.contains(a))
        .collect();
    assert_eq!(opened.len(), 1, "the erase opened one ask: {opened:?}");
    let ask = opened[0]["ask"].as_str().expect("the ask's id").to_string();
    live.stop();
    live.start(tsrs_env());
    let still = live.open_asks();
    assert!(
        still.iter().any(|a| a["ask"] == ask.as_str()),
        "the ask outlives the stop: {still:?}"
    );
    live.answer_ask(&ask, "ApproveOnce");
    let start = Instant::now();
    while answer(&live.agent(&agent, &erase))["answer"] != "done" {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the approved erase is done"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    let receipts = live.receipts().receipts;
    let erased: Vec<_> = receipts
        .iter()
        .filter(|r| r.verb.as_str() == "memory.erase" && r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(erased.len(), 1, "the erase is applied once: {receipts:?}");
    assert_eq!(erased[0].actor, member);
    live.stop();
}

/// A runaway TypeScript program and one that allocates past its bounds both fail within seconds,
/// and the same live host finishes the next program. That host was started with a checker that is
/// missing: its feedback says so.
#[test]
fn a_runaway_program_is_stopped_through_the_live_door_and_the_host_serves_the_next() {
    let _one = one_at_a_time();
    let mut live = Live::made();
    live.start(Some((TSRS_BIN_ENV, OsString::from("/nonexistent/tsrs"))));
    live.code_mode(&["codemode"]);
    let execute = |code: &str| {
        let args = execute_args("typescript", code, "", &[]);
        let call = ["call", "codemode.execute", "--place", &live.place, &args];
        run_answer(&live.owner_done(&call, "codemode.execute"))
    };
    for code in ["while (true) {}", ALLOCATES] {
        let start = Instant::now();
        let stopped = execute(code);
        let took = start.elapsed();
        assert!(
            matches!(stopped.state, RunState::Failed { .. }),
            "{code}: {stopped:?}"
        );
        assert!(took < Duration::from_secs(10), "{code} ran {took:?}");
    }
    let next = execute("const n: number = 41;\nfinish(String(n + 1));");
    assert_eq!(
        (next.state, next.output),
        (RunState::Finished, b"42".to_vec())
    );
    assert_eq!(next.type_diagnostics.status, TypecheckStatus::Unavailable);
    live.stop();
}

/// A TypeScript program that allocates past the guest's memory bound.
const ALLOCATES: &str = r#"const parts: string[] = [];
while (true) parts.push("x".repeat(1 << 20) + parts.length);"#;

const READ: Name = Name::new("probe.read");
const REMOVE: Name = Name::new("probe.remove");

fn probe() -> Declaration {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(READ, READ, READ));
    // A guarded erase at the call's place: a program's unframed import reaches it, and Check-in
    // holds it.
    let remove = VerbDecl::write(
        REMOVE,
        READ,
        READ,
        classes::ERASE,
        Undo::OneWay,
        &[effects::ERASE],
    );
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Call,
        ..remove
    });
    d
}

struct Probe;

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        probe().pin()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // The erase's body runs only once the Owner said yes to its hold.
        let output = if verb == &READ {
            b"ok".to_vec()
        } else {
            Vec::new()
        };
        Ok(Answer {
            output,
            ..Default::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("the pack declares no hook")
    }
}

/// The host's registered runner, with the host's own forms of the core.
fn js_runner() -> Box<dyn LocalRunner> {
    let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
    fenced_runner_with_forms(Arc::new(forms)).expect("the host's runner")
}

fn started(runner: &mut dyn LocalRunner, source: &str) -> RunnerStep {
    let code = source.as_bytes();
    let imports = vec![READ, REMOVE];
    let start = RunnerStart::new(ContentHash::of(code), vec![], FENCE_JS_IN_PROGRAM, imports);
    runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code)
}

/// The step after the program's erase was answered with a hold.
fn after_a_hold(source: &str) -> RunnerStep {
    let mut runner = js_runner();
    let waiting = started(&mut *runner, source);
    let asked = matches!(&waiting, RunnerStep::Import { import, .. } if *import == REMOVE);
    assert!(asked, "{waiting:?}");
    let resume = waiting
        .resume_with(ImportAnswer::held())
        .expect("it waits on its import");
    runner.resume([1; 32], &resume)
}

const REMOVE_JS: &str = "await globalThis.__callVerb('probe.remove', null);";

/// QuickJS, driven directly with `ImportAnswer::held()`: a hold is thrown as `Held`, never
/// `Denied`; caught, the program goes on; escaping (as thrown, or caught and thrown again), it ends
/// the guest on the hold. A `Held` the program made itself, or a hold it reports with no hold
/// given, traps as any guest error does.
#[test]
fn quickjs_throws_a_hold_as_held_and_only_a_hold_the_host_gave_ends_the_guest_on_it() {
    let _one = one_at_a_time();
    let held = RunnerStep::Trapped { word: IMPORT_HELD };
    let trapped = RunnerStep::Trapped {
        word: GUEST_TRAPPED,
    };
    assert_eq!(
        after_a_hold(&format!("{REMOVE_JS} finish('not reached');")),
        held
    );
    let rethrown = format!("try {{ {REMOVE_JS} }} catch (e) {{ throw e; }}");
    assert_eq!(after_a_hold(&rethrown), held);
    let caught = format!(
        "try {{ {REMOVE_JS} }} catch (e) {{
            finish(JSON.stringify([e instanceof Held, e instanceof Denied, e instanceof Error,
                                   e.name, e.word, e.message]));
        }}"
    );
    let RunnerStep::Done { output } = after_a_hold(&caught) else {
        panic!("{caught}")
    };
    let seen: Value = serde_json::from_slice(&output).expect("JSON");
    let held_word = IMPORT_HELD;
    let word = held_word.as_str();
    assert_eq!(seen, json!([true, false, true, "Held", word, word]));
    let made_after =
        format!("try {{ {REMOVE_JS} }} catch (e) {{}} throw new Held('{word}', 'made');");
    assert_eq!(after_a_hold(&made_after), trapped);
    let mut runner = js_runner();
    for spoof in [
        format!("throw new Held('{word}', 'spoof');"),
        "await runnerHeld();".into(),
    ] {
        assert_eq!(started(&mut *runner, &spoof), trapped, "{spoof}");
    }
}

// Build takes individual fences: the host's registered runner, adapted to that interface. The outer
// runner still checks each program's own import list.
struct HostRunner;

struct Guest {
    runner: Box<dyn LocalRunner>,
    step: RunnerStep,
}

impl InProgramFence for HostRunner {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let mut runner = js_runner();
        let imports = vec![READ, REMOVE];
        let start = RunnerStart::new(
            ContentHash::of(code),
            input.to_vec(),
            FENCE_JS_IN_PROGRAM,
            imports,
        );
        let step = runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code);
        Ok(Box::new(Guest { runner, step }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        if let Some(answer) = answer {
            let resume = self
                .step
                .resume_with(answer)
                .expect("the guest waits on an import");
            self.step = self.runner.resume([1; 32], &resume);
        }
        match self.step.clone() {
            RunnerStep::Done { output } => GuestStep::Done { output },
            RunnerStep::Import { import, args, .. } => GuestStep::Import { import, args },
            RunnerStep::Trapped { word } => GuestStep::Trapped { word },
            RunnerStep::OutOfBudget { .. } => GuestStep::OutOfFuel,
        }
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("codemode.finished_e2e"), &[b"home"]))
}

fn setup() -> Vault {
    let build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(probe(), Probe)
        .with_in_program_runner(FENCE_JS_IN_PROGRAM, Arc::new(HostRunner));
    let mut v = Vault::open(build);
    v.install(&pack_code_mode::declaration());
    v.install(&probe());
    v.never_ask_for_reversible_work();
    let off = v.set(None, keys::OUTSIDE_CODE_REVIEW, SettingValue::Bool(false));
    done(off, &setting::SET);
    v
}

/// A member with a Grant of `powers` at home, and no role.
fn member(v: &mut Vault, label: &str, powers: &[Name]) -> LetIn {
    let member = v.let_in(label, None);
    v.give(
        Holder::person(member.person),
        None,
        powers,
        Reach::At(home()),
    );
    member
}

fn program(language: &str, code: &str, imports: &[Name]) -> Execute {
    let args = json!({
        "source": "Vault", "code": code, "input": b"", "imports": imports, "framed": [],
        "language": language,
    });
    serde_json::from_value(args).unwrap()
}

/// The run's first call as its journal keeps it, read after a reopen.
fn first_call(v: &mut Vault, run: Id) -> CallAnswer {
    let rows = v.stored_rows();
    let (_, row) = rows
        .into_iter()
        .find(|(key, _)| *key == call_key(run, 0))
        .unwrap();
    v.reopen();
    row.read_in_form::<JournalEntry>().unwrap().answer
}

fn receipts(v: &mut Vault) -> Vec<Receipt> {
    let rows = v.stored_rows().into_iter();
    let rows = rows.filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT);
    rows.map(|(_, row)| row.read_in_form().unwrap()).collect()
}

/// A member's JavaScript program that lets its held erase escape ends on the hold, the short-run
/// rule: its id is withheld from the member and shown to the Owner, the end outlives a reopen, a
/// resume is refused, and the Owner's yes applies the erase once, with no second run.
#[test]
fn an_uncaught_held_import_ends_the_run_on_held_and_the_owners_yes_applies_it_once() {
    let _one = one_at_a_time();
    let mut v = setup();
    let powers = [
        verbs::EXECUTE,
        verbs::STATUS,
        verbs::RESUME,
        REMOVE,
        powers::READ,
    ];
    let starter = member(&mut v, "starter-finished-e2e", &powers);
    let code = "const gone = await probe.remove(null);\nfinish('not reached: ' + gone);";
    let args = program("javascript", code, &[REMOVE]);
    let (bytes, _) = done(
        v.call_as(&starter.key, verbs::EXECUTE, &args, home()),
        &verbs::EXECUTE,
    );
    let answer: RunAnswer = proofs_host::decode(&bytes);
    assert_eq!(answer.state, RunState::EndedOnHeld { held: None });
    assert_eq!(answer.calls, 1);
    assert_eq!(first_call(&mut v, answer.run), CallAnswer::Held);
    let named = RunNamed { run: answer.run };
    let theirs: RunStatus = v.done_by(Some(starter.key), verbs::STATUS, &named, home());
    assert_eq!(theirs.state, RunState::EndedOnHeld { held: None });
    v.reopen();
    let seen: RunStatus = v.owner(verbs::STATUS, &named, home());
    let RunState::EndedOnHeld { held: Some(id) } = seen.state else {
        panic!("{seen:?}")
    };
    let resume = v.call_as(&starter.key, verbs::RESUME, &named, home());
    assert_eq!(refused(resume).word, words::RUN_ENDED);
    v.answer_the_ask_of(HeldId(id));
    v.ticks(8);
    let after: RunStatus = v.owner(verbs::STATUS, &named, home());
    assert_eq!(after, seen);
    let receipts = receipts(&mut v);
    let applied = receipts
        .iter()
        .filter(|r| r.verb == REMOVE && r.end == ReceiptEnd::Applied);
    assert_eq!(applied.count(), 1);
    assert_eq!(
        receipts.iter().filter(|r| r.verb == verbs::EXECUTE).count(),
        1
    );
}

/// A TypeScript program that catches the hold as `Held` (which is not a `Denied`) goes on and
/// finishes; the call is journalled as held.
#[test]
fn a_caught_hold_lets_the_program_finish_with_the_call_journalled_as_held() {
    let _one = one_at_a_time();
    let mut v = setup();
    let code = r#"let seen: unknown[] = [];
        try {
            await probe.remove(null);
        } catch (e) {
            seen = [e instanceof Held && !(e instanceof Denied), e.name, e.word];
        }
        finish(JSON.stringify(seen) + " then " + (await probe.read(null)));"#;
    let args = program("typescript", code, &[REMOVE, READ]);
    let answer: RunAnswer = v.owner(verbs::EXECUTE, &args, home());
    assert_eq!(answer.state, RunState::Finished, "{answer:?}");
    let shown = text(&answer.output);
    assert_eq!(
        shown,
        format!(r#"[true,"Held","{}"] then ok"#, IMPORT_HELD.as_str())
    );
    assert_eq!(answer.calls, 2);
    assert_eq!(first_call(&mut v, answer.run), CallAnswer::Held);
}

/// A `Held` a program throws with no hold from the host fails the run; it never ends on a hold.
#[test]
fn a_spoofed_held_fails_the_run_and_never_ends_on_a_hold() {
    let _one = one_at_a_time();
    let mut v = setup();
    let spoof = r#"throw new Held("gate.runner_import_held", "spoof");"#;
    for (language, code) in [
        ("javascript", spoof),
        ("typescript", spoof),
        ("javascript", "await runnerHeld();"),
    ] {
        let answer: RunAnswer = v.owner(verbs::EXECUTE, &program(language, code, &[]), home());
        assert_eq!(
            answer.state,
            RunState::Failed {
                word: GUEST_TRAPPED
            },
            "{language}: {code}"
        );
    }
}

/// A JavaScript program stopped before its end (its read not granted yet) resumes after a reopen,
/// once granted, as the starter: the output is what QuickJS computes, so the resumed run was read
/// back as JavaScript.
#[test]
fn a_javascript_run_stopped_before_its_end_resumes_after_a_reopen() {
    let _one = one_at_a_time();
    let mut v = setup();
    let starter = member(
        &mut v,
        "resumer-finished-e2e",
        &[verbs::EXECUTE, verbs::RESUME, powers::READ],
    );
    let code = r#"const triple = (n) => n * 3;
        if (typeof probe === "undefined") throw new Error("probe.read is not granted yet");
        const got = await probe.read(null);
        const parts = [1, 2, 3].map(triple);
        finish(`${parts.join("+")}=${parts.reduce((a, b) => a + b, 0)}:${got}`);"#;
    let args = program("javascript", code, &[READ]);
    let stopped: RunAnswer = v.done_by(Some(starter.key), verbs::EXECUTE, &args, home());
    assert!(
        matches!(stopped.state, RunState::Failed { .. }),
        "{stopped:?}"
    );
    assert_eq!(stopped.calls, 0);
    let rows = v.stored_rows();
    let record = rows
        .into_iter()
        .find(|(key, _)| *key == record_key(RecordId(stopped.run)));
    let record = record
        .expect("the run's record")
        .1
        .read::<RecordBody>()
        .unwrap();
    assert_eq!(
        record.fields.get("language").map(String::as_str),
        Some("javascript")
    );
    v.reopen();
    v.give(
        Holder::person(starter.person),
        None,
        &[READ],
        Reach::At(home()),
    );
    let named = RunNamed { run: stopped.run };
    let resumed: RunAnswer = v.done_by(Some(starter.key), verbs::RESUME, &named, home());
    assert_eq!(resumed.state, RunState::Finished, "{resumed:?}");
    assert_eq!(text(&resumed.output), "3+6+9=18:ok");
    assert_eq!(resumed.calls, 1);
}

const SHELF: Name = Name::new("shelf.port");
const LOCAL: Name = Name::new("shelf.port.local");
const BYTES: Name = Name::new("shelf.bytes");
const ROUTE: Name = Name::new("router.ask");

fn shelf() -> Declaration {
    let mut d = Declaration::new(Name::new("shelf"), Version::new(1, 0, 0));
    let local = PortOperation::new(LOCAL, core_pack_api::Reach::Inside, BYTES, BYTES);
    d.ports_offered
        .push(PortDecl::new(SHELF, BYTES, BYTES).with(local.host_filled()));
    d
}

fn router() -> Declaration {
    let mut d = Declaration::new(Name::new("router"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs
        .push(VerbDecl::read(ROUTE, BYTES, BYTES).calling(SHELF, LOCAL));
    d
}

/// A tool of the host that counts its calls.
struct Counting(Arc<AtomicUsize>);

impl LocalPort for Counting {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        assert_eq!(operation, &LOCAL);
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(request.to_vec())
    }
}

/// Calls the host-filled operation filled by a pack, at a place, and on its open route, and says
/// what each answered and how often the tool was called before the open one and after it.
struct Router(Arc<AtomicUsize>);

impl CompiledBody for Router {
    fn pin(&self) -> Pin {
        router().pin()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let call = |line: &PortCall| match core.call_port(line, b"counted", None) {
            PortAnswer::Answered(bytes) => text(&bytes),
            PortAnswer::Refused(refusal) => refusal.word.as_str().to_string(),
            other => panic!("unexpected local answer: {other:?}"),
        };
        let open = PortCall::new(SHELF, LOCAL);
        let filled = call(&open.clone().filled_by(Name::new("router")));
        let placed = call(&open.clone().at(cx.place));
        let before = self.0.load(Ordering::SeqCst);
        let opened = call(&open);
        let after = self.0.load(Ordering::SeqCst);
        let said = format!("{filled} {placed} {before} {opened} {after}");
        Ok(Answer {
            output: said.into_bytes(),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("the pack declares no hook")
    }
}

/// A counting tool on a host-filled operation: a call filled by a pack and one at a place are
/// refused before it (zero calls), the open route reaches it once, and with no tool the open route
/// is refused.
#[test]
fn a_host_filled_operation_reaches_its_counting_tool_only_on_its_open_route() {
    let _one = one_at_a_time();
    let count = Arc::new(AtomicUsize::new(0));
    let build = Build::default()
        .with_declaration(shelf())
        .with_pack(router(), Router(count.clone()));
    let mut v = Vault::open(build);
    v.install(&shelf());
    v.install(&router());
    let ask = |host: &mut Host, id: &str| text(&owner_call(host, id, "router.ask", &()).0);
    let no = core_gate::words::NOT_AVAILABLE_HERE.as_str().to_string();
    assert_eq!(ask(v.host(), "no tool"), format!("{no} {no} 0 {no} 0"));
    assert_eq!(count.load(Ordering::SeqCst), 0);
    v.close();
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    opening
        .ports
        .local
        .insert(SHELF, Arc::new(Counting(count.clone())));
    let mut host = proofs_host::open(opening);
    assert_eq!(
        ask(&mut host, "with tool"),
        format!("{no} {no} 0 counted 1")
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
