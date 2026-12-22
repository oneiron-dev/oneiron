//! Row tasks-repeat-shows-result-and-check: a task finished, set aside by `tasks.redo` or the table's reopen
//! (`tasks.steer` Reopen) and taken by ANOTHER worker starts that worker's turn (`hook start --table`, and the native
//! opening) with the result kept from the earlier try: whole, marked set aside, with only the check recorded with it
//! (the ask or the review behind it, the revision it was judged against, who judged, that revision's done means) and
//! the reason whoever set it aside gave, as their word; no reason line when none was given, and nothing in its place.
//! A later try's hand-back, a later revision's done means and the other results stay out. The starter's
//! ONEIRON_TASK_HANDOFF chooses `result` (unset), `none` or `history`; a word the hook does not know never widens, and
//! the native opening passes on only a word it knows. A rooted, offline vault of each test's own, synthetic people
//! with keys of their own, no account.
#[path = "../src/native/opening.rs"]
mod opening;

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::hook::{HANDOFF_VAR, Handoff};
use opening::{Input, open};
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::os::unix::{fs::PermissionsExt, net::UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
/// The native test: this binary runs it again with each word a starter may set.
const NATIVE: &str = "the_native_opening_passes_on_only_a_choice_the_hook_knows";
const RESULT: &str = "the ledger balances\ncolumns summed by hand";
const MEANS: [&str; 2] = ["the totals match", "every column is summed"];
const LATER_MEANS: &str = "a later criterion that judged nothing";
const REASON: &str = "the totals are off by one\nthe header row is missing";
const HANDED_BACK: &str =
    "branch: row/ledger at 0123abcd\nworking place: /work/earlier\nlog: run 7 red";
const EXPORT: &str = "the export is written";
const LEFT: &str = "the export misses the footer";
const REPORT: &str = "the report is printed";
const STATE: &str = "done: the first half\nnext: the second half";
const ASKED: &str = "go on with the rows given to me";
/// The words that caption a reason.
const CAPTIONS: [&str; 5] = ["reason", "why", "because", "rationale", "explanation"];

fn place_of(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("repeat.task.start"), &[label]))
}

fn hex(person: PersonId) -> String {
    let id: Id = person.into();
    id.to_hex()
}

/// A person of the vault with a key of their own (their first enrolled device), a member at each place of `at`.
struct Seat {
    person: String,
    folder: PathBuf,
}

fn seat(vault: &mut Vault, label: &str, at: &[Place]) -> Seat {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = vault.owner(people::INVITE, &invite, at[0]);
    proofs_host::done(
        vault.owner_answer(
            people::ACCEPT,
            &people::InvitationArgs {
                invitation: invited.invitation,
            },
            at[0],
        ),
        &people::ACCEPT,
    );
    for place in at {
        vault.give(
            Holder::person(invited.person),
            Some(roles::MEMBER),
            &[],
            Reach::At(*place),
        );
    }
    let folder = vault.machine.folder().join(label);
    let key = OwnKey::make(&folder).unwrap();
    let id = vault.host().gate().open_report().unwrap().vault;
    let enrol = vault.owner_answer(
        people::ENROL_KEY,
        &key.enrol_args(id, invited.person),
        at[0],
    );
    vault.done_or_confirmed(enrol, &people::ENROL_KEY);
    Seat {
        person: hex(invited.person),
        folder,
    }
}

/// The vault's door, run by the program on the closed vault's folders, stopped when dropped.
struct Door {
    socket: PathBuf,
    server: Child,
}

impl Drop for Door {
    fn drop(&mut self) {
        if door::ask(&self.socket, "stop", &json!({})).is_err() {
            let _ = self.server.kill();
        }
        let _ = self.server.wait();
    }
}

impl Door {
    fn start(vault: &Vault) -> Door {
        let log = vault.machine.folder().join("door.log");
        let server = Command::new(PROGRAM)
            .env_clear()
            .arg("run")
            .arg(vault.machine.data())
            .arg(vault.machine.keys())
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let mut door = Door {
            socket: vault.machine.keys().join("door"),
            server,
        };
        let begun = Instant::now();
        while UnixStream::connect(&door.socket).is_err() {
            assert!(
                door.server.try_wait().unwrap().is_none()
                    && begun.elapsed() < Duration::from_secs(20),
                "{}",
                fs::read_to_string(&log).unwrap()
            );
            thread::yield_now();
        }
        door
    }

    /// One call, as `who` (none: the Owner, the door's own holder): its output.
    fn call(&self, who: Option<&Seat>, at: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": at});
        let reply = match who {
            Some(seat) => {
                door::call_as(
                    &self.socket,
                    &OwnKey::open(&seat.folder).unwrap(),
                    &params.to_string(),
                )
                .unwrap()
                .0
            }
            None => door::ask(&self.socket, "call", &params).unwrap(),
        };
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn create(&self, table: Place, line: &str, to: &str, means: &[&str]) -> Value {
        let brief = json!({
            "objective": line, "intent": "the row's piece", "limits": [], "read_first": [],
            "done_means": means, "ask_when": []
        });
        let args = json!({
            "line": line, "role": "Task", "assignee": to, "brief": brief, "parent": null,
            "waits_on": [], "due": null, "type_ref": null, "open_to_take": false, "watch": false,
            "origin": null, "written_from": []
        });
        self.call(None, table, "tasks.create", args)["task"].clone()
    }

    /// The task given to `who` taken by them: their try.
    fn take(&self, who: &Seat, table: Place, task: &Value) -> Value {
        self.call(Some(who), table, "tasks.take", json!({"task": task}))["attempt"].clone()
    }

    /// The task given to `who` accepted and finished by them, judged against the brief's first revision.
    fn finish(
        &self,
        who: &Seat,
        table: Place,
        task: &Value,
        result: &str,
        behind: Option<&str>,
        judge: &str,
    ) {
        let attempt =
            self.call(Some(who), table, "tasks.accept", json!({"task": task}))["attempt"].clone();
        let args = json!({
            "task": task, "attempt": attempt, "result": result, "behind": behind,
            "judged": {"by": judge, "brief_revision": 1}
        });
        self.call(Some(who), table, "tasks.finish", args);
    }
}

/// The door first: it stops before the vault's folders go.
struct Scene {
    door: Door,
    vault: Vault,
    owner: String,
    earlier: Seat,
    next: Seat,
    place: Place,
    table: Place,
    room: String,
    review: String,
    second_review: String,
    /// Finished, set aside by a redo WITH a reason after a later revision of its brief, given back by the earlier
    /// worker after the redo, then given to and taken by the next worker.
    ledger: Value,
    /// Finished, opened again by the table with what is left, then given to and taken by the next worker.
    export: Value,
    /// Finished, set aside by a redo with NO reason, then given to and taken by the next worker.
    report: Value,
    /// Given back mid-row with its state, no result: the hand-back as before.
    folded: Value,
    /// No earlier work.
    fresh: Value,
}

fn scene() -> Scene {
    let (place, table) = (place_of(b"the next worker's place"), place_of(b"the table"));
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_talk::declaration());
    vault.install(&pack_tasks::declaration());
    vault.never_ask_for_reversible_work();
    let owner = hex(vault.owner_person());
    let earlier = seat(&mut vault, "earlier", &[table]);
    let next = seat(&mut vault, "next", &[place, table]);
    vault.close();
    let door = Door::start(&vault);
    let room = door
        .call(None, place, "scope.make_room", Value::Null)
        .as_str()
        .unwrap()
        .to_owned();
    door.call(
        None,
        place,
        "scope.add_to_room",
        json!({"room": room, "who": next.person, "history": "Full", "role": null}),
    );
    let plan = json!({
        "kind": "plan", "name": "Plan", "level": "vault", "extraction": "allowed",
        "retention": "durable", "archive_after_days": null
    });
    door.call(None, place, "notes.kind.register", plan);
    let review = Id::of(Purpose::new("repeat.task.start"), &[b"the review"]).to_hex();
    let second_review = Id::of(Purpose::new("repeat.task.start"), &[b"the second review"]).to_hex();

    let ledger = door.create(table, "balance the ledger", &earlier.person, &MEANS);
    door.finish(&earlier, table, &ledger, RESULT, Some(&review), &owner);
    let revise = json!({
        "task": ledger, "line": null, "objective": null, "intent": null, "limits": null,
        "read_first": null, "done_means": [LATER_MEANS], "ask_when": null, "priority": null
    });
    assert_eq!(
        door.call(None, table, "tasks.revise", revise)["revision"],
        2
    );
    door.call(
        None,
        table,
        "tasks.redo",
        json!({"task": ledger, "text": REASON}),
    );
    let again = door.take(&earlier, table, &ledger);
    door.call(
        Some(&earlier),
        table,
        "tasks.give_back",
        json!({"task": ledger, "attempt": again, "text": HANDED_BACK}),
    );
    door.call(
        None,
        table,
        "tasks.reassign",
        json!({"task": ledger, "to": next.person}),
    );
    door.take(&next, table, &ledger);

    let export = door.create(
        table,
        "write the export",
        &earlier.person,
        &["the export opens"],
    );
    door.finish(&earlier, table, &export, EXPORT, None, &owner);
    door.call(
        None,
        table,
        "tasks.steer",
        json!({"Reopen": {"task": export, "left": LEFT}}),
    );
    door.call(
        None,
        table,
        "tasks.assign",
        json!({"task": export, "to": next.person}),
    );
    door.take(&next, table, &export);

    let report = door.create(
        table,
        "print the report",
        &earlier.person,
        &["the report prints"],
    );
    door.finish(
        &earlier,
        table,
        &report,
        REPORT,
        Some(&second_review),
        &earlier.person,
    );
    door.call(
        None,
        table,
        "tasks.redo",
        json!({"task": report, "text": ""}),
    );
    door.call(
        None,
        table,
        "tasks.reassign",
        json!({"task": report, "to": next.person}),
    );
    door.take(&next, table, &report);

    let folded = door.create(
        table,
        "fold the second half",
        &earlier.person,
        &["the halves meet"],
    );
    let first = door.take(&earlier, table, &folded);
    door.call(
        Some(&earlier),
        table,
        "tasks.give_back",
        json!({"task": folded, "attempt": first, "text": STATE}),
    );
    door.call(
        None,
        table,
        "tasks.reassign",
        json!({"task": folded, "to": next.person}),
    );
    door.take(&next, table, &folded);

    let fresh = door.create(table, "start fresh", &next.person, &["it begins"]);
    door.take(&next, table, &fresh);
    Scene {
        door,
        vault,
        owner,
        earlier,
        next,
        place,
        table,
        room,
        review,
        second_review,
        ledger,
        export,
        report,
        folded,
        fresh,
    }
}

impl Scene {
    /// `hook start --table` as the next worker in a cleared environment, with the starter's word `handoff` (none:
    /// unset): what it prints.
    fn start(&self, session: &str, handoff: Option<&str>) -> String {
        let (place, table) = (json!(self.place).to_string(), json!(self.table).to_string());
        let out = Command::new(PROGRAM)
            .env_clear()
            .env(door::DOOR_VAR, &self.door.socket)
            .envs(handoff.map(|word| (HANDOFF_VAR, word)))
            .arg("--as")
            .arg(&self.next.folder)
            .args([
                "hook",
                "start",
                "--place",
                &place,
                "--room",
                &self.room,
                "--table",
                &table,
                "--session",
                session,
                "--query",
                ASKED,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn tries(&self, task: &Value) -> Value {
        self.door
            .call(None, self.table, "tasks.tries", json!({"task": task}))
    }

    fn tasks(&self) -> [&Value; 5] {
        [
            &self.ledger,
            &self.export,
            &self.report,
            &self.folded,
            &self.fresh,
        ]
    }
}

/// The lines a start shows of the task `task`: its line, and every line under it.
fn block<'a>(start: &'a str, task: &Value) -> Vec<&'a str> {
    let head = format!(
        "- task {} given to you by name at the table, ",
        task.as_str().unwrap()
    );
    let mut lines = start.lines().skip_while(|line| !line.starts_with(&head));
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("no line of the task {task} in:\n{start}"));
    std::iter::once(first)
        .chain(lines.take_while(|line| line.starts_with("  ")))
        .collect()
}

/// Every line of `text` stands in a line of `lines`, whatever stands around it.
fn holds(lines: &[&str], text: &str) -> bool {
    text.lines()
        .all(|want| lines.iter().any(|line| line.contains(want)))
}

fn captioned(line: &str) -> bool {
    CAPTIONS
        .iter()
        .any(|word| line.to_lowercase().contains(word))
}

/// Every line of the reason stands in a line its caption marks.
fn reason_shown(lines: &[&str], reason: &str) -> bool {
    reason.lines().all(|want| {
        lines
            .iter()
            .any(|line| line.contains(want) && captioned(line))
    })
}

/// The native opening clears the hook's environment: the starter's choice reaches it only as a word the hook knows,
/// and the opening shows what that choice shows. Run with no choice, this test runs itself again with each word.
#[test]
fn the_native_opening_passes_on_only_a_choice_the_hook_knows() {
    let choice = env::var(HANDOFF_VAR).ok();
    if choice.is_none() {
        for word in ["result", "none", "history", "every word"] {
            let run = Command::new(env::current_exe().unwrap())
                .args(["--exact", NATIVE, "--nocapture"])
                .env(HANDOFF_VAR, word)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&run.stdout);
            assert!(
                run.status.success() && said.contains("test result: ok. 1 passed"),
                "{HANDOFF_VAR}={word}:\n{said}\n{}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
    let scene = scene();
    let (passed, program) = (
        scene.vault.machine.folder().join("handoff-passed"),
        scene.vault.machine.folder().join("hook-start"),
    );
    fs::write(
        &program,
        format!(
            "#!/bin/sh\nprintf '%s' \"${{{HANDOFF_VAR}-unset}}\" > '{}'\nexec '{PROGRAM}' \"$@\"\n",
            passed.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let (place, table) = (
        json!(scene.place).to_string(),
        json!(scene.table).to_string(),
    );
    let input = Input {
        program: &program,
        door: &scene.door.socket,
        key: &scene.next.folder,
        builder: &scene.next.person,
        place: &place,
        room: &scene.room,
        table: &table,
        session: "native",
        instructions: "approved instructions",
        contract: "fixed contract",
        entries: "entry descriptions",
        notice: None,
        reason: ASKED,
        brief: "verified brief",
        extracts: &[],
        window: 500_000,
        reserve: 4096,
        measure: |system, data| system.len() + data.len(),
    };
    let first = open(&input).unwrap();
    assert_eq!(first.system, "approved instructions\nfixed contract");
    let page = scene.door.call(
        Some(&scene.next),
        scene.place,
        "talk.read.room",
        json!({"room": scene.room, "after": null, "rows": null}),
    );
    assert!(
        page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .any(|turn| turn["turn"] == first.turn.as_str()),
        "the opening's turn stands in the room: {page}"
    );
    let known = Handoff::named(choice.as_deref());
    assert_eq!(
        fs::read_to_string(&passed).unwrap(),
        known.map_or("unset", Handoff::word),
        "{choice:?}"
    );
    let data: Vec<&str> = first.data.lines().collect();
    assert!(
        data.contains(
            &format!(
                "- task {} given to you by name at the table, taken: balance the ledger",
                scene.ledger.as_str().unwrap()
            )
            .as_str()
        ),
        "{}",
        first.data
    );
    let shown = known.unwrap_or_default();
    let kept = holds(&data, RESULT)
        && reason_shown(&data, REASON)
        && MEANS.iter().all(|means| holds(&data, means))
        && holds(&data, &scene.review);
    assert_eq!(
        kept,
        shown != Handoff::Nothing,
        "{choice:?}: {}",
        first.data
    );
    assert_eq!(
        holds(&data, HANDED_BACK),
        shown == Handoff::History,
        "{choice:?}: {}",
        first.data
    );
    assert!(!holds(&data, LATER_MEANS), "{}", first.data);
}
