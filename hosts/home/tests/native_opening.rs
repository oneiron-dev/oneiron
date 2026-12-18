//! The caller supplies already-won inputs. The actual start hook opens the turn.
#[path = "../src/native/opening.rs"]
mod opening;

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::scope::Place;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use opening::{Input, open};
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::os::unix::{fs::PermissionsExt, net::UnixStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const REASON: &str = "  amber 調査\nkeep $HOME and 'quotes'  \nsession: decoy";

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
}

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("native.opening"), &[label]))
}

struct Door<'a> {
    socket: &'a Path,
    key: OwnKey,
    server: Child,
}

impl Drop for Door<'_> {
    fn drop(&mut self) {
        if door::ask(self.socket, "stop", &json!({})).is_err() {
            let _ = self.server.kill();
        }
        let _ = self.server.wait();
    }
}

impl<'a> Door<'a> {
    fn start(vault: &Vault, socket: &'a Path, key: OwnKey) -> Self {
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
        let mut d = Self {
            socket,
            key,
            server,
        };
        let begun = Instant::now();
        while UnixStream::connect(socket).is_err() {
            assert!(
                d.server.try_wait().unwrap().is_none() && begun.elapsed() < Duration::from_secs(20),
                "{}",
                fs::read_to_string(&log).unwrap()
            );
            thread::yield_now();
        }
        d
    }

    fn call(&self, as_builder: bool, at: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":at});
        let reply = if as_builder {
            door::call_as(self.socket, &self.key, &params.to_string())
                .unwrap()
                .0
        } else {
            door::ask(self.socket, "call", &params).unwrap()
        };
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn note(&self, at: Place, tag: &str, text: &str) {
        self.call(true, at, "notes.create", json!({
            "kind":"plan","title":tag,"text":text,"tags":[tag],"about":[],
            "source":"UserStated","written_from":[],"origin":null,
            "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}
        }));
    }

    fn earlier_try(&self, table: Place, builder: &str) {
        let task = self.call(
            false,
            table,
            "tasks.create",
            json!({
                "line":"repair the ledger", "role":"Task", "assignee":builder,
                "brief":{"objective":"repair","intent":"readable","limits":[],
                    "read_first":[],"done_means":["green"],"ask_when":[]},
                "parent":null,"waits_on":[],"due":null,"type_ref":null,
                "open_to_take":false,"watch":false,"origin":null,"written_from":[]
            }),
        )["task"]
            .clone();
        let taken = self.call(true, table, "tasks.take", json!({"task":task}));
        self.call(
            true,
            table,
            "tasks.give_back",
            json!({"task":task,"attempt":taken["attempt"],
            "text":"earlier state\ncheck the last column"}),
        );
    }
}

#[test]
fn native_opening() {
    let (p, t, q) = (place(b"builder"), place(b"table"), place(b"other"));
    let mut vault = Vault::open(build());
    vault.install(&pack_notes::declaration());
    vault.install(&pack_talk::declaration());
    vault.install(&pack_tasks::declaration());
    vault.never_ask_for_reversible_work();
    // The hook's key must be the builder's first enrolled device.
    let invite = people::InviteArgs {
        kind: core_pack_api::decls::people::PersonKind::Human,
        label: "Builder".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = vault.owner(people::INVITE, &invite, p);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        vault.owner_answer(people::ACCEPT, &accept, p),
        &people::ACCEPT,
    );
    for at in [p, t, q] {
        vault.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &[],
            Reach::At(at),
        );
    }
    let folder = vault.machine.folder().join("builder");
    let key = OwnKey::make(&folder).unwrap();
    let id = vault.host().gate().open_report().unwrap().vault;
    let enrol = vault.owner_answer(people::ENROL_KEY, &key.enrol_args(id, person), p);
    vault.done_or_confirmed(enrol, &people::ENROL_KEY);
    vault.close();
    let socket = vault.machine.keys().join("door");
    let d = Door::start(&vault, &socket, key);
    let builder = json!(person);
    let builder = builder.as_str().unwrap();
    let room = d.call(false, p, "scope.make_room", Value::Null);
    d.call(
        false,
        p,
        "scope.add_to_room",
        json!({"room":room,"who":builder,"history":"Full","role":null}),
    );
    d.call(
        false,
        p,
        "notes.kind.register",
        json!({"kind":"plan","name":"Plan","level":"vault",
            "extraction":"allowed","retention":"durable","archive_after_days":null}),
    );
    d.note(p, "charter", "outdated charter");
    d.note(
        p,
        "charter",
        &format!("new charter\n{}\ncharter end", "字".repeat(64_100)),
    );
    d.note(
        t,
        "direction",
        &format!("direction begins\n{}\ndirection end", "木".repeat(8100)),
    );
    d.note(q, "charter", "Q-ONLY amber");
    d.earlier_try(t, builder);
    let input = Input {
        program: Path::new(PROGRAM),
        door: &socket,
        key: &folder,
        builder,
        room: room.as_str().unwrap(),
        place: &json!(p).to_string(),
        table: &json!(t).to_string(),
        session: "new-seat",
        instructions: "approved instructions",
        contract: "fixed contract",
        entries: "entry descriptions",
        notice: Some("notice"),
        reason: REASON,
        brief: "verified brief: fresh marker",
        extracts: &["extract B", "extract A"],
        window: 500_000,
        reserve: 4096,
        measure: |s, d| s.len() + d.len(),
    };
    let first = open(&input).unwrap();
    assert_eq!(first.system, "approved instructions\nfixed contract");
    assert!(!first.data.contains("Q-ONLY"));
    assert!(!first.data.contains("outdated charter"));
    let mut rest = first.data.as_str();
    for part in [
        "direction begins",
        "direction end",
        "new charter",
        "charter end",
        "repair the ledger",
        "earlier state",
        "check the last column",
        input.entries,
        "notice",
        REASON,
        input.brief,
        "extract B",
        "extract A",
    ] {
        rest = rest
            .split_once(part)
            .unwrap_or_else(|| panic!("missing or out of order: {part}"))
            .1;
    }
    assert!(
        first.data.contains("tasks.tries --place"),
        "the shortened head's map"
    );
    assert!(open(&input).is_err(), "the session is no longer fresh");
    let page = d.call(
        true,
        p,
        "talk.read.room",
        json!({"room":room,"after":null,"rows":null}),
    );
    assert_eq!(page["turns"].as_array().unwrap().len(), 1);
    let turn = &page["turns"][0];
    assert_eq!(turn["turn"], first.turn);
    assert_eq!(turn["row"]["author"], builder);
    assert_eq!(turn["row"]["room"], room);
    assert_eq!(turn["end"], "Incomplete");
    let text = turn["messages"][0]["text"].as_str().unwrap();
    assert!(text.starts_with(hook::OPENED));
    assert_eq!(text.lines().nth(1), Some("session: new-seat"));
    assert!(text.ends_with(&format!("asked: {REASON}")));
    check_owner_words(&d, p, &input, &first.turn);
    failures(&input);
}

fn check_owner_words(d: &Door<'_>, p: Place, i: &Input<'_>, head: &str) {
    let words = format!("amber: {}\nthe Owner's last word", "橙".repeat(500));
    d.call(
        false,
        p,
        "talk.turn.post",
        json!({
            "placing":{"room":i.room,"thread":null,"head":head,"answers":null,"addressed":[],
                "once_for":null,"continues":null,"regenerates":null,"started_session":null},
            "parts":[{"text":words,"quote":null}],"end":"Complete"
        }),
    );
    let next = open(&Input {
        session: "next",
        notice: None,
        window: i.reserve + 1,
        measure: |system, data| {
            assert!(system.contains("fixed contract"));
            assert!(data.contains("the Owner's last word"));
            assert!(data.ends_with("extract A"));
            1
        },
        ..*i
    })
    .unwrap();
    assert_ne!(next.turn, head);
    assert!(next.data.contains(&words));
}

fn failures(i: &Input<'_>) {
    assert!(
        open(&Input {
            session: "no-brief",
            brief: " ",
            ..*i
        })
        .is_err()
    );
    assert!(
        open(&Input {
            session: "wrong-key",
            builder: "someone else",
            ..*i
        })
        .is_err()
    );
    // The real hook still prints a full recall when no room is given, or when
    // a different session opens a perfectly good turn. Neither proves our post.
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("changed-start");
    for flag in ["--room ''", "--session foreign"] {
        fs::write(
            &path,
            format!("#!/bin/sh\nexec '{PROGRAM}' \"$@\" {flag}\n"),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            open(&Input {
                program: &path,
                session: "decoy",
                ..*i
            })
            .is_err()
        );
    }
    assert!(
        open(&Input {
            session: "short",
            window: i.reserve + 1,
            measure: |_, _| 2,
            ..*i
        })
        .is_err()
    );
    assert!(
        open(&Input {
            session: "overflow",
            window: usize::MAX,
            measure: |_, _| usize::MAX,
            ..*i
        })
        .is_err()
    );
}
