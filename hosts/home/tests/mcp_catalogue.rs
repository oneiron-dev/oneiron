//! Talk's `mcp` lead-defaults group as declared, from the Owner's door, and from a lead seat.
use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value as Setting};
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULTS: &str = "talk.lead.defaults";
const PLACES: &str = "talk.lead.places";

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

fn setting(key: &str, value: &Value) -> Value {
    json!({"key": key, "place": "Vault", "value": value})
}

fn clear_setting(key: &str) -> Value {
    json!({"key": key, "place": "Vault"})
}

impl Home {
    fn start(declaration_hex: &str) -> Self {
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
        // `pack.install` runs `core_pack::validate` on the canonical declaration bytes.
        let installed = door::ask(
            &home.owner,
            "call",
            &json!({
                "verb": "pack.install",
                "args_raw": declaration_hex,
                "call": door::fresh_name(),
            }),
        )
        .unwrap();
        output(installed);
        home
    }

    fn owner(&self, place: &Value, verb: &str, args: Value) -> Value {
        let params =
            json!({"verb": verb, "args": args, "place": place, "call": door::fresh_name()});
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
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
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
                "kind": "Agent",
                "label": "lead",
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let person = &invite["person"];
        self.owner(
            place,
            "people.accept",
            json!({"invitation": invite["invitation"]}),
        );
        self.owner(
            place,
            "grant.give_role",
            json!({
                "holder": {"kind": "Person", "id": person},
                "role": "member",
                "reach": {"At": place},
            }),
        );
        let status = door::ask(&self.owner, "status", &json!({})).unwrap();
        self.owner(
            place,
            "machine.name_agent",
            json!({
                "agent": person,
                "machine": status["result"]["machine"],
                "moved_from": null,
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

    fn read_owner(&self, at: &Value, key: &str) -> Value {
        let seen = self.owner(at, "setting.read", json!(key));
        assert_eq!(seen["key"], key, "{seen}");
        assert_eq!(seen["mark"], "Risky", "{seen}");
        seen
    }

    fn call_as_lead(&self, lead: &OwnKey, at: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "place": at, "args": args});
        door::call_as(&self.seats, lead, &params.to_string())
            .unwrap()
            .0
    }
}

fn int_group(entries: &[(&str, i64)]) -> Setting {
    let map: BTreeMap<String, Setting> = entries
        .iter()
        .map(|&(k, v)| (k.into(), Setting::Int(v)))
        .collect();
    Setting::Map(map)
}

fn assert_lead_defaults_shape(declaration: &Declaration) -> Setting {
    let key = declaration
        .keys
        .iter()
        .find(|k| k.name.as_str() == DEFAULTS)
        .expect("talk.lead.defaults is declared");
    assert_eq!(key.set_by, SetBy::Risky);
    assert_eq!(key.places, [PlaceKind::Vault]);
    assert_eq!(key.rule, CompareRule::NotComparable);
    assert_eq!(key.strictest, Setting::Map(Default::default()));

    let Setting::Map(groups) = &key.default else {
        panic!("expected Map default, got {:?}", key.default);
    };
    let expected_siblings = [
        (
            "memory",
            int_group(&[
                ("index_bytes", 8_000),
                ("link_bytes", 200),
                ("page_bytes", 4_000),
            ]),
        ),
        (
            "desk",
            int_group(&[
                ("report_lines_per_day", 40),
                ("refresh_min", 2),
                ("blocks_wakes", 2),
                ("blocks_min", 60),
                ("stale_hours", 24),
                ("stack_delay_min", 60),
                ("gap_min", 30),
                ("research_refresh_hours", 4),
            ]),
        ),
        (
            "bus",
            int_group(&[
                ("title_chars", 200),
                ("task_chars", 4_000),
                ("message_chars", 1_500),
                ("cancel_chars", 1_500),
                ("max_parts", 12),
                ("writes_per_min", 30),
                ("tasks_per_day", 40),
                ("messages_per_day", 200),
                ("pending_per_receiver", 20),
                ("outbox_files_per_turn", 6),
                ("company_outbox_files_per_turn", 4),
                ("company_outside_messages", 2),
            ]),
        ),
        (
            "helpers",
            int_group(&[
                ("intake_min", 2),
                ("request_id_chars", 80),
                ("default_min", 120),
                ("pool_slots", 6),
                ("ageing_min", 30),
                ("fable_kib", 400),
                ("fable_settle_min", 1),
            ]),
        ),
        (
            "phone",
            int_group(&[
                ("working_min", 2),
                ("short_reply_chars", 1_500),
                ("outbox_items", 6),
                ("outbox_mib", 45),
                ("photo_mib", 10),
                ("panel_px", 1_800),
            ]),
        ),
    ];
    assert_eq!(groups.len(), expected_siblings.len() + 1);
    for (name, expected) in expected_siblings {
        assert_eq!(groups.get(name), Some(&expected), "sibling group {name}");
    }

    let Some(Setting::Map(mcp)) = groups.get("mcp") else {
        panic!("expected mcp group map in talk.lead.defaults");
    };
    assert_eq!(mcp.len(), 1, "mcp must carry poll_ms only: {mcp:?}");
    assert_eq!(mcp.get("poll_ms"), Some(&Setting::Int(5_000)));
    for forbidden in ["http_header_bytes", "http_body_bytes", "http_io_ms"] {
        assert!(
            !mcp.contains_key(forbidden),
            "unexpected field {forbidden} in mcp group"
        );
    }
    key.default.clone()
}

fn assert_linked_declaration(home: &Home, expected_hex: &str, expected_default: &Setting) {
    let linked = door::ask(&home.owner, "linked", &json!({})).unwrap();
    let talk = linked["result"]["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pack| pack["name"] == "talk")
        .expect("talk is linked in home");
    let linked_hex = talk["declaration_raw"].as_str().unwrap();
    assert_eq!(linked_hex, expected_hex);
    let raw = hex::decode_vec(linked_hex).unwrap();
    let declaration = Declaration::decode(&raw).unwrap();
    let linked_default = assert_lead_defaults_shape(&declaration);
    assert_eq!(&linked_default, expected_default);
}

fn assert_lead_refused(reply: &Value) {
    assert_eq!(
        reply["error"]["data"]["word"], "grant.missing_power",
        "{reply}"
    );
}

#[test]
fn settings_round_trip_as_owner_and_seat() {
    let declared = pack_talk::declaration();
    let expected_default = assert_lead_defaults_shape(&declared);
    let declared_hex = hex::encode(&declared.encode());

    let home = Home::start(&declared_hex);
    assert_linked_declaration(&home, &declared_hex, &expected_default);
    let place: Value = serde_json::from_str(&door::new_world_place()).unwrap();
    let lead = home.enrol_lead(&place);

    // Owner and enrolled lead see the declared default (`mcp.poll_ms == 5000`), unenrolled.
    let owner_default = home.read_owner(&place, DEFAULTS);
    assert_eq!(owner_default["source"], "Default");
    let defaults = owner_default["value"].clone();
    assert_eq!(defaults, json!(expected_default));
    assert_eq!(
        defaults["Map"]["mcp"]["Map"],
        json!({"poll_ms": {"Int": 5000}})
    );
    assert_eq!(home.read_owner(&place, PLACES)["value"], json!({"Map": {}}));

    let lead_default = output(home.call_as_lead(&lead, &place, "setting.read", json!(DEFAULTS)));
    assert_eq!(lead_default["mark"], "Risky");
    assert_eq!(lead_default["source"], "Default");
    assert_eq!(lead_default["value"], defaults);

    // Owner overrides `mcp.poll_ms`; Owner and lead read the override; lead writes are refused.
    let mut overridden = defaults.clone();
    overridden["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 12_500});
    home.owner(&place, "setting.set", setting(DEFAULTS, &overridden));

    let owner_overridden = home.read_owner(&place, DEFAULTS);
    assert_eq!(owner_overridden["source"], json!({"Row": "Vault"}));
    assert_eq!(owner_overridden["value"], overridden);

    let lead_overridden = output(home.call_as_lead(&lead, &place, "setting.read", json!(DEFAULTS)));
    assert_eq!(lead_overridden["source"], json!({"Row": "Vault"}));
    assert_eq!(lead_overridden["value"], overridden);

    let mut lead_attempt = overridden.clone();
    lead_attempt["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 1_000});
    assert_lead_refused(&home.call_as_lead(
        &lead,
        &place,
        "setting.set",
        setting(DEFAULTS, &lead_attempt),
    ));
    assert_lead_refused(&home.call_as_lead(
        &lead,
        &place,
        "setting.clear",
        clear_setting(DEFAULTS),
    ));
    assert_eq!(home.read_owner(&place, DEFAULTS)["value"], overridden);

    // Map override without `mcp` stays as written; missing `mcp` stays absent and enables nothing.
    let mut without_mcp = defaults.clone();
    without_mcp["Map"].as_object_mut().unwrap().remove("mcp");
    without_mcp["Map"]["memory"]["Map"]["page_bytes"] = json!({"Int": 3_200});
    home.owner(&place, "setting.set", setting(DEFAULTS, &without_mcp));

    let owner_without_mcp = home.read_owner(&place, DEFAULTS);
    assert_eq!(owner_without_mcp["source"], json!({"Row": "Vault"}));
    assert_eq!(owner_without_mcp["value"], without_mcp);
    assert!(owner_without_mcp["value"]["Map"].get("mcp").is_none());
    assert_eq!(home.read_owner(&place, PLACES)["value"], json!({"Map": {}}));

    let lead_without_mcp =
        output(home.call_as_lead(&lead, &place, "setting.read", json!(DEFAULTS)));
    assert_eq!(lead_without_mcp["source"], json!({"Row": "Vault"}));
    assert_eq!(lead_without_mcp["value"], without_mcp);
    assert!(lead_without_mcp["value"]["Map"].get("mcp").is_none());

    // Owner clears the override; default (`mcp.poll_ms == 5000`) returns; lead write is refused.
    home.owner(&place, "setting.clear", clear_setting(DEFAULTS));

    let owner_cleared = home.read_owner(&place, DEFAULTS);
    assert_eq!(owner_cleared["source"], "Default");
    assert_eq!(owner_cleared["value"], defaults);

    let lead_cleared = output(home.call_as_lead(&lead, &place, "setting.read", json!(DEFAULTS)));
    assert_eq!(lead_cleared["source"], "Default");
    assert_eq!(lead_cleared["value"], defaults);

    assert_lead_refused(&home.call_as_lead(
        &lead,
        &place,
        "setting.set",
        setting(DEFAULTS, &overridden),
    ));
    assert_eq!(home.read_owner(&place, DEFAULTS)["source"], "Default");
    assert_eq!(home.read_owner(&place, DEFAULTS)["value"], defaults);
}
