//! The installed verbs, at real Owner and seats doors. All hosts and keys live under T.
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::{Declaration, Version};
use pack_talk::{declaration, keys, kinds, verbs};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const OWNER: &str = "owner";
const LEAD: &str = "lead-P";
const CARRIER: &str = "carrier-P";
const KEY: &str = "talk.wake.clock";

// Reuse the carrier seat fixture, including the normal enrolment confirmations.
// Both copies are local. Only the stage names leave the shell, never key material.
const HOST: &str = r#"
umask 077
. tools/m3/carrier.sh
. tools/m2/seat.sh
m1_config
trap 'stop_b; stop_a' EXIT
attach_seats() {
    need_pack notes && need_b || return 1
    PA=$M1_PROGRAM
    DOOR_A=$T/a.keys/door
    PB=$TB/o
    DOOR_B=$TB/b.keys/door
    FA=$T
    SEAT_A=$T/a.seat
    SEAT_B=$TB/b.seat
    move_company_in P "$T/NEW" && carrier_make P && move_company_in Q "$T/isolation"
}
need_a >/dev/null || exit 1
echo ready
while read -r step; do
    case $step in
        reopen) stop_a && start_a >/dev/null || exit 2 ;;
        seats) attach_seats </dev/null >/dev/null || exit 3 ;;
        restart) stop_b && stop_a && start_a >/dev/null || exit 4 ;;
        *) exit 5 ;;
    esac
    echo "$step"
done
"#;

struct Vault {
    root: PathBuf,
    program: PathBuf,
    host: Child,
    start: Instant,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        self.host.wait().unwrap();
        fs::remove_dir_all(&self.root).unwrap();
    }
}

impl Vault {
    fn new() -> Self {
        let tmp = Command::new("/usr/bin/mktemp").arg("-d").output().unwrap();
        assert!(tmp.status.success());
        let root = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        for dir in [OWNER, CARRIER, LEAD] {
            fs::create_dir(root.join(format!("home-{dir}"))).unwrap();
        }
        fs::create_dir(root.join("NEW")).unwrap();
        fs::create_dir(root.join("isolation")).unwrap();
        fs::write(
            root.join("NEW/HANDOVER.md"),
            "# Ledger\nNEXT: check the totals.\n",
        )
        .unwrap();
        // The ordinary workspace test run builds host-home beside the test binaries.
        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let exe = env::current_exe().unwrap();
                exe.parent().unwrap().parent().unwrap().join("oneiron")
            });
        assert!(program.is_file());
        let host = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", HOST])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("HOME", root.join("home-owner"))
            .env("T", &root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut vault = Self {
            root,
            program,
            host,
            start: Instant::now(),
        };
        vault.stage("ready");
        vault
    }

    fn stage(&mut self, step: &str) {
        if step != "ready" {
            writeln!(self.host.stdin.as_mut().unwrap(), "{step}").unwrap();
        }
        let mut line = String::new();
        BufReader::new(self.host.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), step, "local vault stage");
        eprintln!("{:?} {step}", self.start.elapsed());
    }

    fn run(&self, who: &str, args: &[&str]) -> Value {
        let mut cmd = Command::new(&self.program);
        let door = if who == OWNER {
            "a.keys/door"
        } else {
            cmd.arg("--as").arg(self.root.join(who));
            "a.seat"
        };
        let out = cmd
            .current_dir(self.root.join("NEW"))
            .env_clear()
            .env("HOME", self.root.join(format!("home-{who}")))
            .env("ONEIRON_DOOR", self.root.join(door))
            .args(args)
            .output()
            .unwrap();
        let response: Value = serde_json::from_slice(&out.stdout).expect("door answer");
        let word = &response["data"]["word"];
        let verb = args.get(1).unwrap_or(&args[0]);
        eprintln!(
            "{:?} {who} {verb} {} {word}",
            self.start.elapsed(),
            response["answer"]
        );
        assert_eq!(out.status.success(), word.is_null(), "{verb}");
        response
    }

    fn call(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        self.run(
            who,
            &["call", verb, "--place", &at.to_string(), &args.to_string()],
        )
    }

    fn done(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        let answer = self.call(who, at, verb, args);
        assert_eq!(
            answer["answer"], "done",
            "{verb}: {}",
            answer["data"]["word"]
        );
        answer["output"].clone()
    }

    fn denied(&self, who: &str, at: &Value, verb: &str, args: Value) {
        let refused = self.call(who, at, verb, args);
        assert_eq!(refused["data"]["word"], "grant.missing_power", "{verb}");
    }

    fn field(&self, seat: &str, field: &str) -> String {
        let record = fs::read_to_string(self.root.join(format!("{seat}.made"))).unwrap();
        record
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{field}=")))
            .unwrap()
            .to_owned()
    }
}

// Install the actual old declaration via the same raw arguments as `install`, then
// close and reopen the vault before looking for the changed pack.
fn standing(old: &Declaration, digest: &str) -> Vault {
    assert_eq!(hex::encode(&old.content_hash().0), digest);
    let mut v = Vault::new();
    let bytes = hex::encode(&old.encode());
    let installed = v.run(OWNER, &["call", "pack.install", "--args-raw", &bytes]);
    assert_eq!(installed["answer"], "done");
    v.stage("reopen");
    let status = v.run(OWNER, &["status"]);
    let changes = status["packs_changed"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["pack"], "talk");
    assert_eq!(changes[0]["in_force"], old.version.to_string());
    assert_eq!(changes[0]["act"], "pack.accept_upgrade");
    let place = v.run(OWNER, &["id"]);
    let args = json!({"room":place["world"], "lead":status["first_person"], "page":64});
    let blocked = v.call(OWNER, &place, "talk.wake.read", args);
    assert_eq!(blocked["data"]["word"], "gate.not_available_here");
    assert!(
        blocked["data"]["why"]
            .as_str()
            .unwrap()
            .contains("pack.accept_upgrade")
    );
    v
}

fn upgraded() -> Vault {
    let mut old = declaration();
    let added_since_0_8 = [
        keys::WAKE_CLOCK,
        keys::LEAD_DEFAULTS,
        keys::LEAD_PLACES,
        keys::CARRY,
        keys::WATCH_RULES,
        keys::WAKE_PLACEMENT,
    ];
    let added_kinds = [kinds::WATCH_HIT, kinds::WAKE_SLOT];
    old.keys.retain(|k| !added_since_0_8.contains(&k.name));
    old.verbs.retain(|verb| verb.name != verbs::WATCH_SAMPLE);
    if let Some(job_end) = old.verbs.iter_mut().find(|verb| verb.name == verbs::TURN_JOB_END) {
        job_end.input = pack_talk::forms::names::POST_ARGS;
    }
    old.kinds.retain(|kind| !added_kinds.contains(&kind.name));
    old.grant_asked
        .powers
        .remove(&core_pack_api::base::register::Name::new("gpu.result.delivery"));
    old.words
        .error_words
        .retain(|word| word != &pack_talk::words::INVALID_JOB_END);
    old.version = Version::new(0, 8, 0);
    let mut v = standing(
        &old,
        "119bb37474752042911c88e060844463899930351df417d1375625644df9fc5b",
    );
    let accept = ["accept-upgrade", "talk"];
    // Before stamping, the real 0.8.0 cannot be replaced by another 0.8.0. Prove
    // this refusal too, then exercise acceptance from the previous distinct pin.
    // Once stamped, all subsequent calls use the upgraded 0.8.0 vault itself.
    if pack_talk::VERSION == old.version {
        let refused = v.run(OWNER, &accept);
        assert_eq!(refused["data"]["word"], "pack.version_not_newer");
        assert_eq!(
            v.run(OWNER, &["status"])["packs_changed"][0]["pack"],
            "talk"
        );
        drop(v);
        old.verbs
            .retain(|verb| verb.name != verbs::READ_LAST_ACTIVITY);
        old.version = Version::new(0, 7, 0);
        v = standing(
            &old,
            "ec24760734ead31175832c94a00676622e24b0b1a122dd925d210cc3b5ebef43",
        );
    }
    assert_eq!(v.run(OWNER, &accept)["answer"], "done");
    v.stage("reopen");
    assert_eq!(v.run(OWNER, &["status"])["packs_changed"], json!([]));
    v.stage("seats");
    v
}

struct Company {
    at: Value,
    room: String,
    lead: String,
}

impl Company {
    fn load(v: &Vault, seat: &str) -> Self {
        let at: Value = serde_json::from_str(&v.field(seat, "place")).unwrap();
        for axis in ["project", "facet", "relationship"] {
            assert_eq!(at[axis], "Whole");
        }
        Self {
            at,
            room: v.field(seat, "room"),
            lead: v.field(seat, "person"),
        }
    }

    fn wake(&self, v: &Vault, who: &str, verb: &str) -> Value {
        let args = json!({"room":self.room, "lead":self.lead, "page":64});
        let answer = v.done(who, &self.at, verb, args);
        assert!(answer["rows"].is_u64());
        eprintln!(
            "{:?} takes {} taken {}",
            v.start.elapsed(),
            answer["takes"],
            answer["taken"]
        );
        answer
    }

    fn read(&self, v: &Vault) -> Value {
        self.wake(v, CARRIER, "talk.wake.read")
    }

    // The stand-in observes actual winning takes, not a prediction from the read.
    fn take(&self, v: &Vault) -> Value {
        let out = self.wake(v, CARRIER, "talk.wake.take");
        if out["taken"] == true && !out["clock"].is_null() {
            let ran = Command::new("/usr/bin/python3")
                .current_dir(v.root.join("NEW"))
                .env_clear()
                .env("HOME", v.root.join("home-lead-P"))
                .args([
                    "-I",
                    "-c",
                    "import time\nprint(time.monotonic_ns(), file=open('ran','a'))",
                ])
                .status()
                .unwrap();
            assert!(ran.success());
        }
        out
    }

    fn paused(&self, v: &Vault) {
        for answer in [
            self.read(v),
            self.take(v),
            self.wake(v, OWNER, "talk.wake.read"),
        ] {
            assert_eq!(answer["line"], "paused");
            assert_eq!(answer["taken"], false);
            assert_eq!(answer["takes"], 1);
        }
        assert!(!v.root.join("NEW/ran").exists());
    }

    fn note(&self, v: &Vault, who: &str, title: &str, tag: &str) -> Value {
        let created = v.done(who, &self.at, "notes.create", plan(title, tag));
        assert!(created["note"].is_string());
        created["note"].clone()
    }
}

fn plan(title: &str, tag: &str) -> Value {
    json!({
        "kind":"plan", "title":title, "tags":[tag], "about":[],
        "text":"the next wake's reason: verify the totals in the ledger",
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
        "source":"Observed", "written_from":[], "origin":null
    })
}

fn post(room: &str, head: &Value) -> Value {
    json!({
        "placing":{"room":room,"thread":null,"head":head,"answers":null,
            "addressed":[],"once_for":null,"continues":null,"regenerates":null,
            "started_session":null},
        "parts":[{"text":"the same answer","quote":null}], "end":"Complete"
    })
}

fn denials(v: &Vault, p: &Company, q: &Company) {
    let handover = v
        .field(LEAD, "handover")
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned();
    let mut private = plan("held", "ledger");
    private["overrides"]["level"] = json!("writer_only");
    let held = v.done(LEAD, &p.at, "notes.create", private);
    assert!(held["note"].is_string());
    let page = json!({"room":p.room, "after":null, "rows":1});
    let head = v.done(OWNER, &p.at, "talk.read.room", page.clone());
    let post = post(&p.room, &head["head"]);
    let role = json!({"holder":{"kind":"Person","id":v.field(CARRIER,"person")},
        "role":"member","reach":{"At":p.at}});
    for (verb, args) in [
        ("talk.read.room", page),
        ("notes.brief.view", json!({"note":handover})),
        ("notes.brief.view", json!({"note":held["note"]})),
        ("people.read", Value::Null),
        ("talk.turn.post", post),
        ("notes.create", plan("carrier", "ledger")),
        ("notes.archive", json!({"note":handover})),
        ("grant.give_role", role),
        ("pack.list_verbs", Value::Null),
    ] {
        v.denied(CARRIER, &p.at, verb, args);
    }
    let other = json!({"room":q.room,"after":null,"rows":1});
    v.denied(CARRIER, &q.at, "talk.read.room", other);
}

fn enroll(v: &Vault, p: &Company, q: &Company) {
    let world = p.at["world"].as_str().unwrap();
    let fields = json!({"gap_s":{"Int":73},"per_hour":{"Int":9},"deadline_s":{"Int":4181}});
    let setting = json!({"key":KEY,"place":"Vault","value":{"Map":{(world):{"Map":fields}}}});
    v.done(OWNER, &p.at, "setting.set", setting.clone());
    p.paused(v);
    for who in [LEAD, CARRIER] {
        v.denied(who, &p.at, "setting.set", setting.clone());
        v.denied(
            who,
            &p.at,
            "setting.clear",
            json!({"key":KEY,"place":"Vault"}),
        );
    }
    let resume = p.note(v, OWNER, "resumed", "wake-pause");
    let answer = p.read(v);
    let clock = &answer["clock"];
    assert_eq!(clock["gap_s"], 73);
    assert_eq!(clock["per_hour"], 9);
    assert_eq!(clock["deadline_s"], 4181);
    assert_eq!(clock["stop_revision"], resume);
    assert!(clock["due_token"].is_string());
    let other = q.wake(v, OWNER, "talk.wake.read");
    assert!(other["clock"].is_null());
    assert_eq!(other["line"], "nothing due");
}

fn stops(v: &mut Vault, p: &Company) {
    let due = p.read(v);
    let pause = p.note(v, OWNER, "paused", "wake-pause");
    p.paused(v);
    v.stage("restart");
    p.paused(v);
    let archive = json!({"note":pause});
    let attempt = v.call(LEAD, &p.at, "notes.archive", archive.clone());
    if attempt["answer"] != "done" {
        assert!(attempt["data"]["word"].is_string());
        v.done(OWNER, &p.at, "notes.archive", archive);
    }
    // Even with the actual pause archived, the earlier resume is not current.
    p.paused(v);
    v.stage("reopen");
    p.paused(v);
    let stop = p.note(v, OWNER, "paused", "wake-pause");
    p.note(v, LEAD, "resumed", "wake-pause");
    p.paused(v);
    let tried = v.call(LEAD, &p.at, "notes.archive", json!({"note":stop}));
    assert!(tried["answer"] == "done" || tried["data"]["word"].is_string());
    p.paused(v);
    v.stage("reopen");
    p.paused(v);
    let resume = p.note(v, OWNER, "resumed", "wake-pause");
    let read = p.read(v);
    assert_eq!(read["line"], due["line"]);
    assert_eq!(read["clock"]["due_token"], due["clock"]["due_token"]);
    assert_eq!(read["clock"]["stop_revision"], resume);
    assert_ne!(
        read["clock"]["stop_revision"],
        due["clock"]["stop_revision"]
    );
    let again = p.note(v, OWNER, "resumed", "wake-pause");
    assert_ne!(resume, again);
    let winning = p.read(v);
    assert_eq!(winning["clock"]["stop_revision"], again);
    let taken = p.take(v);
    assert_eq!(taken["clock"], winning["clock"]);
    assert_eq!(taken["taken"], true);
    assert_eq!(taken["takes"], 2);
    assert_eq!(
        taken["line"],
        "taken: the wake the lead set: verify the totals in the ledger"
    );
    v.stage("reopen");
    let next = p.take(v);
    assert_eq!(next["line"], "nothing due");
    assert_eq!(next["taken"], false);
    assert_eq!(next["clock"]["stop_revision"], again);
    assert!(next["clock"]["due_token"].is_null());
    assert_eq!(p.wake(v, OWNER, "talk.wake.read")["takes"], 2);
    let runs = fs::read_to_string(v.root.join("NEW/ran")).unwrap();
    assert_eq!(runs.lines().count(), 1);
    assert!(runs.trim().parse::<u64>().unwrap() > 0);
}

// Vary each id independently while the displayed words stay the same. An answer
// still takes precedence over a timed wake even when both contribute to the token.
fn due_identity(v: &Vault, p: &Company) {
    let mut head = Value::Null;
    let mut token = Value::Null;
    for _ in 0..2 {
        let post = post(&p.room, &head);
        head = v.done(OWNER, &p.at, "talk.turn.post", post)["turn"].clone();
        assert!(head.is_string());
        let read = p.read(v);
        assert_eq!(read["line"], "due now: an answer in the room");
        assert_ne!(read["clock"]["due_token"], token);
        token = read["clock"]["due_token"].clone();
        assert!(token.is_string());
    }
    for _ in 0..2 {
        p.note(v, LEAD, "wake not before 1", "wake");
        let read = p.read(v);
        assert_eq!(read["line"], "due now: an answer in the room");
        assert_ne!(read["clock"]["due_token"], token);
        token = read["clock"]["due_token"].clone();
        assert!(token.is_string());
    }
    let paged = json!({"room":p.room,"lead":p.lead,"page":1});
    let read = v.done(CARRIER, &p.at, "talk.wake.read", paged);
    assert_eq!(read["clock"]["due_token"], token);
}

#[test]
fn clock_controls() {
    let mut v = upgraded();
    let p = Company::load(&v, LEAD);
    let q = Company::load(&v, "lead-Q");
    assert_ne!(p.at, q.at);
    assert_ne!(p.lead, v.field(CARRIER, "person"));
    denials(&v, &p, &q);
    p.note(&v, LEAD, "wake not before 1", "wake");
    let due = p.read(&v);
    assert_eq!(
        due["line"],
        "due now: the wake the lead set: verify the totals in the ledger"
    );
    assert!(due["clock"].is_null());
    let manual = p.take(&v);
    assert_eq!(
        manual["line"],
        "taken: the wake the lead set: verify the totals in the ledger"
    );
    assert!(manual["clock"].is_null());
    assert_eq!(manual["takes"], 1);
    p.note(&v, LEAD, "wake not before 1", "wake");
    assert_eq!(p.read(&v)["line"], due["line"]);
    enroll(&v, &p, &q);
    stops(&mut v, &p);
    due_identity(&v, &p);
    v.done(
        OWNER,
        &p.at,
        "setting.clear",
        json!({"key":KEY,"place":"Vault"}),
    );
    assert!(p.read(&v)["clock"].is_null());
}

// The carrier's read and take and the Owner's read all say paused; nothing is taken.
fn shut(v: &Vault, p: &Company, takes: u64) {
    for answer in [p.read(v), p.take(v), p.wake(v, OWNER, "talk.wake.read")] {
        assert_eq!(answer["line"], "paused");
        assert_eq!(answer["taken"], false);
        assert_eq!(answer["takes"], takes);
    }
}

// The Owner's yes, by his hand, to the one ask that his held act opened.
fn confirm(v: &Vault, held: &Value) {
    assert_eq!(held["receipt"]["end"], "Held", "{held}");
    let asks: Vec<String> = held["receipt"]["changed"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["table"] == "checkin.ask")
        .map(|row| hex::encode(&serde_json::from_value::<Vec<u8>>(row["key"].clone()).unwrap()))
        .collect();
    assert_eq!(asks.len(), 1, "the held act opened one ask: {held}");
    let open = v.run(OWNER, &["call", "checkin.open_asks", "null"]);
    let seen = open["output"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["ask"] == asks[0].as_str());
    let effect = &seen.expect("the held act's ask is open")["effect"];
    let yes =
        json!({"ask":asks[0], "reply":"ApproveOnce", "proof":"ConfirmByHand", "effect":effect});
    let told = v.run(OWNER, &["call", "checkin.answer", &yes.to_string()]);
    assert_eq!(told["answer"], "done", "checkin.answer: {told}");
}

// The Owner removes a note that is no wake's: `memory.delete` of its row, confirmed when the
// vault holds it for his yes. The note read before; it reads no more.
fn remove(v: &Vault, p: &Company, note: &Value) {
    let named = json!({ "note": note });
    v.done(OWNER, &p.at, "notes.brief.view", named.clone());
    let id = note.as_str().unwrap();
    let row = json!({"table":TABLE_ENTITY.as_str(), "key":hex::decode_vec(id).unwrap()});
    let (name, at, row) = (format!("remove {id}"), p.at.to_string(), row.to_string());
    let call = [
        "call",
        "memory.delete",
        "--call",
        &name,
        "--place",
        &at,
        &row,
    ];
    let mut answer = v.run(OWNER, &call);
    if answer["answer"] == "held" {
        confirm(v, &answer);
        let start = Instant::now();
        while answer["answer"] == "held" && start.elapsed() < Duration::from_secs(30) {
            thread::sleep(Duration::from_millis(200));
            answer = v.run(OWNER, &call);
        }
    }
    assert_eq!(answer["answer"], "done", "memory.delete: {answer}");
    let gone = v.call(OWNER, &p.at, "notes.brief.view", named);
    assert_eq!(gone["data"]["word"], "notes.no_such_note");
}

// Row m3-clock-manual-wake-survives-removal. With no clock set, the newest wake-pause note is
// the decision: a removal elsewhere in the world does not pause the place again. Only an
// enrolled place asks that its resume be the last decision, archives and removals counted.
#[test]
fn manual_wake_survives_unrelated_note_removal() {
    let v = upgraded();
    let p = Company::load(&v, LEAD);
    let ledger: Vec<Value> = (0..3)
        .map(|_| p.note(&v, LEAD, "the totals", "ledger"))
        .collect();
    let wake = "the wake the lead set: verify the totals in the ledger";
    let due = format!("due now: {wake}");

    // Manual: the Owner pauses and resumes; then he removes a note that is no wake's.
    p.note(&v, LEAD, "wake not before 1", "wake");
    p.note(&v, OWNER, "paused", "wake-pause");
    shut(&v, &p, 0);
    p.note(&v, OWNER, "resumed", "wake-pause");
    assert_eq!(p.read(&v)["line"], due);
    remove(&v, &p, &ledger[0]);
    let read = p.read(&v);
    assert_eq!(read["line"], due);
    assert!(read["clock"].is_null());
    let taken = p.take(&v);
    assert_eq!(taken["line"], format!("taken: {wake}"));
    assert_eq!(taken["taken"], true);
    assert_eq!(taken["takes"], 1);
    assert!(taken["clock"].is_null());
    assert_eq!(p.read(&v)["line"], "nothing due");
    let next = p.take(&v);
    assert_eq!(next["line"], "nothing due");
    assert_eq!(next["taken"], false);
    assert_eq!(next["takes"], 1);

    // Manual: the lead's lookalike resume undoes no pause of the Owner's, before a removal or
    // after it. A fresh resume of the Owner's reopens the place.
    p.note(&v, LEAD, "wake not before 1", "wake");
    assert_eq!(p.read(&v)["line"], due);
    p.note(&v, OWNER, "paused", "wake-pause");
    shut(&v, &p, 1);
    p.note(&v, LEAD, "resumed", "wake-pause");
    shut(&v, &p, 1);
    remove(&v, &p, &ledger[1]);
    shut(&v, &p, 1);
    p.note(&v, OWNER, "resumed", "wake-pause");
    let reopened = p.take(&v);
    assert_eq!(reopened["line"], format!("taken: {wake}"));
    assert_eq!(reopened["taken"], true);
    assert_eq!(reopened["takes"], 2);
    assert!(reopened["clock"].is_null());

    // Enrolled: the clock returns with the Owner's resume, a later removal fails shut, a fresh
    // resume reopens it, and an archived pause of the Owner's fails shut again.
    let world = p.at["world"].as_str().unwrap();
    let fields = json!({"gap_s":{"Int":73},"per_hour":{"Int":9},"deadline_s":{"Int":4181}});
    let setting = json!({"key":KEY,"place":"Vault","value":{"Map":{(world):{"Map":fields}}}});
    v.done(OWNER, &p.at, "setting.set", setting);
    p.note(&v, LEAD, "wake not before 1", "wake");
    p.note(&v, OWNER, "paused", "wake-pause");
    shut(&v, &p, 2);
    let resume = p.note(&v, OWNER, "resumed", "wake-pause");
    let read = p.read(&v);
    assert_eq!(read["line"], due);
    assert_eq!(read["clock"]["gap_s"], 73);
    assert_eq!(read["clock"]["per_hour"], 9);
    assert_eq!(read["clock"]["deadline_s"], 4181);
    assert_eq!(read["clock"]["stop_revision"], resume);
    remove(&v, &p, &ledger[2]);
    shut(&v, &p, 2);
    let fresh = p.note(&v, OWNER, "resumed", "wake-pause");
    let read = p.read(&v);
    assert_eq!(read["line"], due);
    assert_eq!(read["clock"]["stop_revision"], fresh);
    let pause = p.note(&v, OWNER, "paused", "wake-pause");
    v.done(OWNER, &p.at, "notes.archive", json!({ "note": pause }));
    shut(&v, &p, 2);
}
