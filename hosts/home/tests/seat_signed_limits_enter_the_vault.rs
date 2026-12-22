//! The Owner's signed limits through the real Home door. `budget` is linked before `gpu` (which stays
//! last) and is inert until the Owner installs it with `oneiron install budget`. Then the Owner writes
//! an Authority with `budget.limits.change`, the Home is closed and opened again on the same vault
//! folders, and `budget.limits.read` and `limits_snapshot` (from the closed store) give back the same
//! `policy::Snapshot`. The same named call told twice keeps one entry, and refusals of the policy come
//! back through the door with their word and keep nothing.

use core_pack_api::FormNames;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Moment, Place};
use host_home as _;
use host_node::{door, forms::Forms};
use pack_budget_presets::policy::{Change, Class, Entry, Kind, Limit, LineKey, Scope, Snapshot};
use pack_budget_presets::{declaration, kinds, limits_snapshot, verbs, words};
use proofs_host::{Machine, output_of};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

fn make() -> Machine {
    let copy = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(copy.data())
            .arg(copy.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    copy
}

struct Home {
    child: Child,
    owner: PathBuf,
}

impl Home {
    fn run(copy: &Machine) -> Self {
        let owner = door::door_in(&copy.keys());
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let home = Home { child, owner };
        let start = Instant::now();
        while UnixStream::connect(&home.owner).is_err() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for the door"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        home
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.owner, method, &params).unwrap()
    }

    /// One call of the Owner's, named `call` when a name is given (the same name is the same call).
    fn call(&self, verb: &Name, args: Value, call: Option<&str>) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(name) = call {
            params["call"] = json!(name);
        }
        self.ask("call", params)
    }

    /// A call that is done: its output, read as its form, and the actor its receipt names.
    fn done<T: DeserializeOwned>(
        &self,
        verb: &Name,
        args: Value,
        call: Option<&str>,
    ) -> (T, Holder) {
        let reply = self.call(verb, args, call);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let output = serde_json::from_value(reply["result"]["output"].clone()).unwrap();
        let actor = serde_json::from_value(reply["result"]["receipt"]["actor"].clone()).unwrap();
        (output, actor)
    }

    fn read(&self) -> Snapshot {
        self.done(&verbs::LIMITS_READ, Value::Null, None).0
    }

    /// The word a refused call ends in.
    fn refused(&self, verb: &Name, args: Value) -> String {
        let reply = self.call(verb, args, None);
        let word = reply["error"]["data"]["word"].as_str();
        word.unwrap_or_else(|| panic!("{verb} is refused: {reply}"))
            .to_owned()
    }

    fn stop(mut self) {
        assert_eq!(self.ask("stop", json!({}))["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn install(home: &Home) {
    let install = output_of(
        Command::new(PROGRAM)
            .args(["install", "budget"])
            .env(door::DOOR_VAR, &home.owner),
    );
    assert!(install.status.success(), "install: {install:?}");
    let installed: Value = serde_json::from_slice(&install.stdout).unwrap();
    assert_eq!(installed["answer"], "done", "{installed}");
}

fn id(name: &str) -> Id {
    Id::of(
        Purpose::new("test.signed_limits_at_the_door"),
        &[name.as_bytes()],
    )
}

fn home_place() -> Place {
    Place::whole_world(id("home"))
}

fn authority(cap: u64) -> Limit {
    let line = LineKey {
        provider: "Acorn".into(),
        payer: id("house"),
        class: Class::Cash,
        unit: Name::new("usd.cent"),
    };
    let scope = Scope {
        line,
        place: home_place(),
        account: None,
        person: None,
        tree: None,
        project: None,
        purpose: None,
    };
    Limit {
        scope,
        aliases: vec!["ac".into()],
        owner: id("owner"),
        kind: Kind::Authority,
        from: Moment(10),
        until: Moment(500),
        zone: "Europe/London".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

fn document(source: &str, cap: u64) -> Change {
    Change {
        source: source.into(),
        place: home_place(),
        revision: 1,
        replaces: None,
        words: "Keep the account inside the cap.".into(),
        spoken_at: Moment(9),
        limits: vec![authority(cap)],
    }
}

/// The door reads a change as the form its verb names, word for word, and walks every form of the
/// pack's declaration once.
fn check_forms(change: &Change) {
    let declaration = declaration();
    let mut walked = FormNames::default();
    pack_budget_presets::forms(&mut walked);
    walked.against(&declaration).unwrap();
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration],
        &[pack_budget_presets::forms],
    );
    let text = json!(change).to_string();
    let bytes = forms
        .args(&verbs::LIMITS_CHANGE, &text, None)
        .unwrap()
        .unwrap();
    assert_eq!(bytes, postcard::to_allocvec(change).unwrap());
}

#[test]
fn the_owner_installs_budget_and_reads_back_the_same_limits_after_a_reopen() {
    let copy = make();
    let home = Home::run(&copy);
    let linked = home.ask("linked", json!({}));
    let packs = linked["result"]["packs"].as_array().unwrap();
    let names: Vec<&str> = packs.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(
        names.last().copied(),
        Some("gpu"),
        "gpu is linked last: {names:?}"
    );
    let pos = names
        .iter()
        .position(|&n| n == "budget")
        .expect("budget is linked");
    assert!(pos < names.len() - 1, "budget comes before gpu: {names:?}");
    let raw = hex::encode(&declaration().encode());
    assert_eq!(
        packs[pos]["declaration_raw"], raw,
        "the budget entry carries its exact raw declaration"
    );
    let inert = home.call(&verbs::LIMITS_READ, Value::Null, None);
    assert_eq!(
        inert["error"]["data"]["word"], "gate.no_such_verb",
        "inert: {inert}"
    );

    install(&home);
    let change = document("card", 40);
    check_forms(&change);
    let named = Some("the owner's first limits");
    let (entry, owner): (Entry, Holder) = home.done(&verbs::LIMITS_CHANGE, json!(change), named);
    assert_eq!(entry.change, change, "kept word for word");
    assert_eq!(entry.signed.who, owner, "signed by the Owner who called");
    let (again, _): (Entry, Holder) = home.done(&verbs::LIMITS_CHANGE, json!(change), named);
    assert_eq!(again, entry, "the same call again answers the same entry");
    assert_eq!(home.read().history, [entry.clone()], "and keeps one");
    home.stop();

    let home = Home::run(&copy);
    let read = home.read();
    assert_eq!(read.history, [entry.clone()], "the same after a reopen");
    let mut swapped = Change {
        revision: 2,
        replaces: Some(entry.signed.act),
        ..change.clone()
    };
    swapped.limits[0].scope.line.unit = Name::new("eur");
    let refusals = [
        (document("", 40), words::LIMITS_INVALID),
        (document("card", 30), words::LIMITS_CONFLICT),
        (swapped, words::LIMITS_WRONG_UNIT),
    ];
    for (refused, word) in refusals {
        assert_eq!(
            home.refused(&verbs::LIMITS_CHANGE, json!(refused)),
            word.as_str()
        );
    }
    assert_eq!(home.read(), read, "no refused change keeps anything");
    home.stop();

    let kept = limits_snapshot(&copy.closed_store().snapshot()).unwrap();
    assert_eq!(
        kept, read,
        "the issuer's read of the closed vault is the verb's"
    );
    let rows = copy.stored_rows();
    let limits = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::TABLE_LIMITS);
    assert!(
        limits.map(|(_, row)| &row.kind).eq([&kinds::LIMITS]),
        "one row of budget.limits"
    );
}
