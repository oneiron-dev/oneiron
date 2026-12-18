//! Talk's lead-kit catalogue as seen from the Owner's door and an enrolled lead's seat.
use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value as Setting};
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULTS: &str = "talk.lead.defaults";
const PLACES: &str = "talk.lead.places";
const CLOCK: &str = "talk.wake.clock";

struct Home {
    machine: Machine,
    host: Child,
    owner: PathBuf,
    seats: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn output(mut reply: Value) -> Value {
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    reply["result"]["output"].take()
}

impl Home {
    fn start() -> Self {
        let machine = Machine::new();
        let program =
            std::env::var_os("M1_PROGRAM").unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let command = || {
            let mut cmd = Command::new(&program);
            cmd.env_clear().env("HOME", machine.folder());
            cmd
        };
        let made = output_of(
            command()
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "{made:?}");
        let owner = door::door_in(&machine.keys());
        let seats = machine.folder().join("seats");
        let host = command()
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Self {
            machine,
            host,
            owner,
            seats,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&home.owner).is_err()
        {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        let installed = output_of(
            Command::new(program)
                .env_clear()
                .env("HOME", home.machine.folder())
                .env(door::DOOR_VAR, &home.owner)
                .args(["install", "talk"]),
        );
        assert!(installed.status.success(), "{installed:?}");
        home
    }

    fn owner(&self, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "args":args, "place":place, "call":door::fresh_name()});
        let call = || door::ask(&self.owner, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let open = self.owner(place, "checkin.open_asks", Value::Null);
            let [ask] = open.as_array().unwrap().as_slice() else {
                panic!("{open}")
            };
            self.owner(
                place,
                "checkin.answer",
                json!({
                    "ask":ask["ask"], "effect":ask["effect"],
                    "reply":"ApproveOnce", "proof":"ConfirmByHand"
                }),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30), "{verb}: {reply}");
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        output(reply)
    }

    fn enrol_lead(&self, place: &Value) -> OwnKey {
        let invite = self.owner(
            place,
            "people.invite",
            json!({
                "kind":"Agent", "label":"lead", "lasts":86_400_000,
                "by_link":false, "asks_account":false
            }),
        );
        let person = &invite["person"];
        self.owner(
            place,
            "people.accept",
            json!({"invitation":invite["invitation"]}),
        );
        self.owner(
            place,
            "grant.give_role",
            json!({
                "holder":{"kind":"Person", "id":person}, "role":"member", "reach":{"At":place}
            }),
        );
        let status = door::ask(&self.owner, "status", &json!({})).unwrap();
        self.owner(
            place,
            "machine.name_agent",
            json!({
                "agent":person, "machine":status["result"]["machine"], "moved_from":null
            }),
        );
        let lead = OwnKey::make(&self.machine.folder().join("lead")).unwrap();
        let args = lead.enrol_args(
            serde_json::from_value(status["result"]["vault"].clone()).unwrap(),
            serde_json::from_value(person.clone()).unwrap(),
        );
        self.owner(place, "people.enrol_key", json!(args));
        lead
    }

    fn read(&self, at: &Value, key: &str) -> Value {
        let mut seen = self.owner(at, "setting.read", json!(key));
        assert_eq!(seen["mark"], "Risky", "{key}");
        seen["value"].take()
    }
}

fn check_catalogue(home: &Home, at: &Value) -> Value {
    let linked = door::ask(&home.owner, "linked", &json!({})).unwrap();
    let talk = linked["result"]["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pack| pack["name"] == "talk")
        .unwrap();
    let raw = hex::decode_vec(talk["declaration_raw"].as_str().unwrap()).unwrap();
    let declaration = Declaration::decode(&raw).unwrap();
    let empty = Setting::Map(Default::default());
    for name in [DEFAULTS, PLACES, CLOCK] {
        let key = declaration
            .keys
            .iter()
            .find(|k| k.name.as_str() == name)
            .unwrap();
        assert_eq!(key.set_by, SetBy::Risky);
        assert_eq!(key.places, [PlaceKind::Vault]);
        assert_eq!(key.rule, CompareRule::NotComparable);
        assert_eq!(key.strictest, empty);
        if name != DEFAULTS {
            assert_eq!(key.default, empty);
        }
        assert_eq!(home.read(at, name), json!(key.default));
    }
    let defaults = home.read(at, DEFAULTS);
    let groups = &defaults["Map"];
    assert_eq!(
        groups["memory"]["Map"],
        json!({
            "index_bytes":{"Int":8000}, "link_bytes":{"Int":200}, "page_bytes":{"Int":4000}
        })
    );
    assert_eq!(groups["desk"]["Map"]["report_lines_per_day"]["Int"], 40);
    assert_eq!(groups["bus"]["Map"]["writes_per_min"]["Int"], 30);
    assert_eq!(groups["helpers"]["Map"]["pool_slots"]["Int"], 6);
    assert_eq!(groups["phone"]["Map"]["panel_px"]["Int"], 1800);
    defaults
}

fn setting(key: &str, value: &Value) -> Value {
    json!({"key":key, "place":"Vault", "value":value})
}

#[test]
fn kit_piece() {
    let home = Home::start();
    let w: Value = serde_json::from_str(&door::new_world_place()).unwrap();
    let q: Value = serde_json::from_str(&door::new_world_place()).unwrap();
    let defaults = check_catalogue(&home, &w);
    let lead = home.enrol_lead(&w);
    let w_id = w["world"].as_str().unwrap();
    let q_id = q["world"].as_str().unwrap();
    assert_ne!(w_id, q_id);

    // Q has a clock but no lead kit. W has the lead kit but no clock.
    let clock = json!({"Map":{(q_id):{"Map":{
        "gap_s":{"Int":73}, "per_hour":{"Int":9}, "deadline_s":{"Int":4181}
    }}}});
    let places = json!({"Map":{(w_id):{"Bool":true}}});
    let mut changed = defaults.clone();
    changed["Map"]["memory"]["Map"]["page_bytes"] = json!({"Int":3200});
    home.owner(&q, "setting.set", setting(CLOCK, &clock));
    assert_eq!(home.read(&w, PLACES), json!({"Map":{}}));
    home.owner(&w, "setting.set", setting(PLACES, &places));
    home.owner(&w, "setting.set", setting(DEFAULTS, &changed));
    assert_eq!(home.read(&w, DEFAULTS), changed);
    assert_eq!(home.read(&w, PLACES), places);
    let from_q = home.read(&q, PLACES);
    assert_eq!(from_q, places);
    assert!(from_q["Map"].get(q_id).is_none());
    assert_eq!(home.read(&q, CLOCK), clock);

    for key in [DEFAULTS, PLACES] {
        home.owner(&w, "setting.clear", json!({"key":key, "place":"Vault"}));
    }
    let as_lead = |verb: &str, args: Value| {
        let params = json!({"verb":verb, "place":w, "args":args});
        door::call_as(&home.seats, &lead, &params.to_string())
            .unwrap()
            .0
    };
    for (key, original, attempted) in [
        (PLACES, json!({"Map":{}}), places),
        (DEFAULTS, defaults, changed),
    ] {
        let read = output(as_lead("setting.read", json!(key)));
        assert_eq!(read["source"], "Default");
        assert_eq!(read["value"], original);
        let denied = as_lead("setting.set", setting(key, &attempted));
        assert_eq!(
            denied["error"]["data"]["word"], "grant.missing_power",
            "{denied}"
        );
        assert_eq!(home.read(&w, key), original);
    }
    assert_eq!(home.read(&q, CLOCK), clock);
}
