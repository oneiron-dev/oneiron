//! The stock program links `views`, inert in every vault until the Owner installs it.

use core_memory::TABLE_ENTITY;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
use host_home as _;
use host_node::door;
use pack_notes::forms::{CreateArgs, Created, Overrides};
use pack_vault_views::forms::{ActivityAddArgs, ActivityAdded, ItemSort, ViewPage};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const ACTIVITY_ARGS: &str = r#"{"page":null,"after":null}"#;
const VIEWS_PREFIX: &str = "views.";
const TEST: Purpose = Purpose::new("home.link_pack_vault_views");
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);
const EXPECTED_LINKED: [&str; 19] = [
    "talk",
    "notes",
    "recall",
    "consolidate",
    "dreamer",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "git",
    "codemode",
    "code",
    "workspace",
    "board",
    "lens",
    "views",
];

fn make() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    vault
}

fn a_place() -> String {
    let id = output_of(&mut Command::new(PROGRAM).arg("id"));
    assert!(id.status.success(), "id: {id:?}");
    String::from_utf8_lossy(&id.stdout).trim().to_string()
}

struct Host {
    child: Child,
    door: PathBuf,
}

impl Host {
    fn run(vault: &Machine) -> Self {
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(vault.data())
            .arg(vault.keys())
            .stdout(Stdio::null())
            .spawn()
            .expect("start oneiron");
        let mut host = Self {
            child,
            door: door::door_in(&vault.keys()),
        };
        let start = Instant::now();
        while UnixStream::connect(&host.door).is_err() {
            assert_eq!(host.child.try_wait().unwrap(), None, "host exited early");
            assert!(start.elapsed() < HOST_WAIT, "waiting for the door");
            std::thread::sleep(POLL);
        }
        host
    }

    fn client(&self, args: &[&str], exit: i32) -> Value {
        let out = output_of(
            Command::new(PROGRAM)
                .args(args)
                .env(door::DOOR_VAR, &self.door),
        );
        assert_eq!(out.status.code(), Some(exit), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).expect("oneiron answers in JSON")
    }

    fn done(&self, args: &[&str]) -> Value {
        let reply = self.client(args, 0);
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    fn commit(&self) -> u64 {
        self.client(&["status"], 0)["commit"]
            .as_u64()
            .expect("vault commit")
    }

    fn assert_activity_refused(&self, place: &str) {
        let reply = self.client(
            &["call", "views.activity", ACTIVITY_ARGS, "--place", place],
            1,
        );
        assert_eq!(reply["data"]["word"], "gate.no_such_verb", "{reply}");
        assert_eq!(reply["data"].get("receipt"), Some(&Value::Null), "{reply}");
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "host exited with {status}");
                return;
            }
            assert!(start.elapsed() < HOST_WAIT, "waiting for the host to exit");
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn assert_views_linked(host: &Host) {
    let linked = door::ask(&host.door, "linked", &json!({})).expect("linked packs");
    let names: Vec<_> = linked["result"]["packs"]
        .as_array()
        .expect("pack list")
        .iter()
        .map(|pack| pack["name"].as_str().expect("pack name"))
        .collect();
    assert!(names.starts_with(&EXPECTED_LINKED), "linked: {names:?}");
}

fn views_rows(vault: &Machine) -> Vec<String> {
    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    rows.into_iter()
        .filter(|(key, row)| {
            key.table.as_str().starts_with(VIEWS_PREFIX)
                || row.kind.as_str().starts_with(VIEWS_PREFIX)
        })
        .map(|(key, row)| format!("table {} kind {}", key.table.as_str(), row.kind.as_str()))
        .collect()
}

fn assert_no_views_rows(vault: &Machine, what: &str) {
    let found = views_rows(vault);
    assert!(
        found.is_empty(),
        "{what}: unexpected views.* rows: {found:?}"
    );
}

fn create_note(host: &Host, place: &str) -> RowKey {
    let args = CreateArgs {
        kind: "observation".into(),
        title: "Garden".into(),
        text: "the heirloom tomatoes ripen in august".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let raw = serde_json::to_string(&args).expect("note create args JSON");
    let reply = host.done(&["call", "notes.create", &raw, "--place", place]);
    let created: Created =
        serde_json::from_value(reply["output"].clone()).expect("notes.create output");
    RowKey::by_id(TABLE_ENTITY, created.note)
}

fn add_activity(host: &Host, place: &str, about: RowKey) -> RowKey {
    let args = ActivityAddArgs {
        about,
        what: Name::new("notes.note_written"),
        event: Id::of(TEST, &[b"note-created"]),
        line: "garden note added".into(),
        concerns: Vec::new(),
    };
    let raw = serde_json::to_string(&args).expect("views.activity.add args JSON");
    let reply = host.done(&["call", "views.activity.add", &raw, "--place", place]);
    let added: ActivityAdded =
        serde_json::from_value(reply["output"].clone()).expect("views.activity.add output");
    assert!(
        added.written,
        "expected activity item to be written: {added:?}"
    );
    added.item
}

fn read_activity(host: &Host, place: &str) -> ViewPage {
    let reply = host.done(&["call", "views.activity", ACTIVITY_ARGS, "--place", place]);
    serde_json::from_value(reply["output"].clone()).expect("views.activity output")
}

#[test]
fn views_is_inert_until_installed_in_this_vault() {
    let place = a_place();
    let vault_a = make();
    let a = Host::run(&vault_a);
    assert_views_linked(&a);
    let before_a = a.commit();
    a.assert_activity_refused(&place);
    assert_eq!(a.commit(), before_a, "the refused call wrote nothing");
    // Stop vault A right after refusal and before install to scan its persisted Store rows.
    a.stop();
    assert_no_views_rows(&vault_a, "vault A before install");

    let a = Host::run(&vault_a);
    a.done(&["install", "notes"]);
    a.done(&["install", "views"]);
    let note = create_note(&a, &place);
    let item = add_activity(&a, &place, note);
    let page = read_activity(&a, &place);
    let items: Vec<_> = page.groups.iter().flat_map(|group| &group.items).collect();
    assert_eq!(items.len(), 1, "expected one activity item: {page:?}");
    assert_eq!(items[0].key, item, "expected the added item: {page:?}");
    assert_eq!(items[0].sort, ItemSort::Activity, "{page:?}");
    assert!(page.next.is_none(), "{page:?}");

    let vault_b = make();
    let b = Host::run(&vault_b);
    assert_views_linked(&b);
    let before_b = b.commit();
    b.assert_activity_refused(&place);
    assert_eq!(
        b.commit(),
        before_b,
        "the refused call in vault B wrote nothing"
    );
    b.stop();
    assert_no_views_rows(&vault_b, "vault B without install");

    a.stop();
    assert!(
        !views_rows(&vault_a).is_empty(),
        "vault A persisted its activity item under views."
    );
}
