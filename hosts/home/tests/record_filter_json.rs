//! JSON schema, FormWalker round-trip, and live `oneiron` door tests for `vault.receipts`
//! Record filtering (`ReceiptsFilterAsk`) and counted pages (`ReceiptsCountedPage`).

use core_gate::core_body::part_b::vault::{
    Did, RECEIPTS, ReceiptListed, ReceiptsCountedPage, ReceiptsCursor, ReceiptsFilterAsk,
    ReceiptsOrder, ReceiptsPage,
};
use core_gate::types::{CallId, ReceiptEnd, ReceiptId};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home as _;
use host_node::forms::Forms;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.record_filter_json"), &[name.as_bytes()])
}

#[test]
fn vault_receipts_forms_and_schema_expose_fullest_ask_and_counted_page() {
    let core = core_gate::tables::core_decl().expect("core declaration");
    let forms = Forms::of(&core, &[], &[]);
    let (input_form, output_form) = forms.of_verb(&RECEIPTS).expect("vault.receipts verb");
    assert_eq!(input_form.as_str(), "vault.receipts_ask");
    assert_eq!(output_form.as_str(), "vault.receipts_page");

    let ask_schema = forms.schema(input_form).expect("ask schema");
    let ask_props = ask_schema["properties"].as_object().expect("ask fields");
    for field in [
        "from",
        "to",
        "after",
        "under",
        "order",
        "size",
        "acts_only",
        "actor",
        "non_applied",
    ] {
        assert!(
            ask_props.contains_key(field),
            "missing {field} in {ask_schema}"
        );
    }
    assert_eq!(ask_schema["required"], json!(["from", "to"]));

    let page_schema = forms.schema(output_form).expect("page schema");
    let page_props = page_schema["properties"].as_object().expect("page fields");
    for field in ["receipts", "next", "upkeep"] {
        assert!(
            page_props.contains_key(field),
            "missing {field} in {page_schema}"
        );
    }

    // MCP tools/list exposes the new optional selectors on `vault.receipts`.
    let listed = host_mcp::tools_of(
        &[json!({"name": RECEIPTS.as_str(), "input": input_form.as_str()})],
        &forms,
    );
    let tool_props =
        &listed.values().next().unwrap()["inputSchema"]["properties"]["args"]["properties"];
    for field in ["acts_only", "actor", "non_applied"] {
        assert!(!tool_props[field].is_null(), "MCP schema missing {field}");
    }

    // RPC projection carries both schemas.
    let binding = forms.rpc_binding(&RECEIPTS).expect("rpc binding");
    assert_eq!(binding.input_schema, ask_schema);
    assert_eq!(binding.output_schema, page_schema);

    // JSON -> postcard for legacy, order/size, explicit false opt-in, and full filters.
    let plain_bytes = forms
        .args(&RECEIPTS, &json!({"from": 10, "to": 20}).to_string(), None)
        .unwrap()
        .expect("legacy json");
    let plain_ask: ReceiptsFilterAsk = postcard::from_bytes(&plain_bytes).unwrap();
    assert!(!plain_ask.is_counted());
    assert_eq!(plain_ask.order, ReceiptsOrder::Oldest);

    let ordered_bytes = forms
        .args(
            &RECEIPTS,
            &json!({"from": 10, "to": 20, "order": "newest", "size": 5}).to_string(),
            None,
        )
        .unwrap()
        .expect("ordered json");
    let ordered_ask: ReceiptsFilterAsk = postcard::from_bytes(&ordered_bytes).unwrap();
    assert!(!ordered_ask.is_counted());
    assert_eq!(ordered_ask.order, ReceiptsOrder::Newest);
    assert_eq!(ordered_ask.size, Some(5));

    let opt_in_bytes = forms
        .args(
            &RECEIPTS,
            &json!({"from": 10, "to": 20, "acts_only": false}).to_string(),
            None,
        )
        .unwrap()
        .expect("opt-in json");
    let opt_in_ask: ReceiptsFilterAsk = postcard::from_bytes(&opt_in_bytes).unwrap();
    assert!(opt_in_ask.is_counted());
    assert_eq!(opt_in_ask.acts_only, Some(false));

    let actor = Holder::person(id("ann"));
    let full_json = json!({
        "from": 10,
        "to": 20,
        "order": "newest",
        "size": 3,
        "acts_only": true,
        "actor": actor,
        "non_applied": true,
    });
    let full_bytes = forms
        .args(&RECEIPTS, &full_json.to_string(), None)
        .unwrap()
        .expect("full filter json");
    let full_ask: ReceiptsFilterAsk = postcard::from_bytes(&full_bytes).unwrap();
    assert_eq!(full_ask.acts_only, Some(true));
    assert_eq!(full_ask.actor, Some(actor));
    assert_eq!(full_ask.non_applied, Some(true));

    // Stray fields and bad types are refused before reaching the Gate.
    assert!(
        forms
            .args(
                &RECEIPTS,
                &json!({"from": 10, "to": 20, "stray": true}).to_string(),
                None,
            )
            .unwrap()
            .is_err()
    );
    assert!(
        forms
            .args(
                &RECEIPTS,
                &json!({"from": 10, "to": 20, "acts_only": "yes"}).to_string(),
                None,
            )
            .unwrap()
            .is_err()
    );

    // Output decoding: legacy ReceiptsPage bytes omit `upkeep` in JSON; counted bytes carry it.
    let item = ReceiptListed {
        at: Moment(15),
        did: Did::Act,
        verb: Name::new("notes.create"),
        actor,
        call: CallId(id("call")),
        outer: None,
        end: ReceiptEnd::Applied,
        receipt: ReceiptId(id("receipt")),
    };
    let cursor = ReceiptsCursor {
        at: item.at,
        receipt: item.receipt,
    };
    let legacy_out = postcard::to_allocvec(&ReceiptsPage {
        receipts: vec![item.clone()],
        next: Some(cursor),
    })
    .unwrap();
    let legacy_val = forms.output(&RECEIPTS, &legacy_out).expect("legacy output");
    assert!(
        !legacy_val.as_object().unwrap().contains_key("upkeep"),
        "legacy JSON must omit upkeep: {legacy_val}"
    );
    assert_eq!(
        forms.rpc_result_value(&RECEIPTS, &legacy_out),
        Some(legacy_val)
    );

    let counted_out = postcard::to_allocvec(&ReceiptsCountedPage {
        receipts: vec![item],
        next: Some(cursor),
        upkeep: Some(4),
    })
    .unwrap();
    let counted_val = forms
        .output(&RECEIPTS, &counted_out)
        .expect("counted output");
    assert_eq!(counted_val["upkeep"], json!(4));
    assert_eq!(
        forms.rpc_result_value(&RECEIPTS, &counted_out),
        Some(counted_val)
    );
}

struct Door {
    machine: Machine,
    host: Child,
}

impl Door {
    fn start() -> Self {
        let machine = Machine::new();
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Anne"]),
        );
        assert!(made.status.success(), "{made:?}");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .spawn()
            .unwrap();
        let mut door = Self { machine, host };
        let start = Instant::now();
        while UnixStream::connect(door.machine.keys().join("door")).is_err() {
            assert!(door.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        door
    }

    fn raw_client(&self, args: &[&str]) -> Value {
        let result = output_of(
            Command::new(PROGRAM)
                .env("ONEIRON_DOOR", self.machine.keys().join("door"))
                .args(args),
        );
        serde_json::from_slice(&result.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: bad json ({e}): {result:?}"))
    }

    fn done(&self, args: &[&str]) -> Value {
        let reply = self.raw_client(args);
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn output_raw(reply: &Value) -> Vec<u8> {
    let raw = reply["output_raw"].as_str().expect("output_raw hex");
    hex::decode_vec_any_case(raw).expect("valid hex")
}

#[test]
fn live_oneiron_door_round_trips_legacy_and_counted_filtered_record_json() {
    let door = Door::start();
    // Install `talk` and make several calls (writes, read, refused call) to populate the Record.
    door.done(&["install", "talk"]);
    let world = Place::whole_world(id("world"));
    let whole = json!(world).to_string();
    let place = Place {
        relationship: Axis::One(id("garden")),
        ..world
    };
    let place_json = json!(place).to_string();
    let room =
        door.done(&["call", "scope.make_room", "--place", &place_json, "null"])["output"].clone();
    let post = json!({
        "placing": {
            "room": room, "thread": null, "head": null, "answers": null, "addressed": [],
            "once_for": null, "continues": null, "regenerates": null, "started_session": null
        },
        "parts": [{"text": "record filter test turn", "quote": null}],
        "end": "Complete"
    });
    door.done(&[
        "call",
        "talk.turn.post",
        "--place",
        &place_json,
        &post.to_string(),
    ]);
    door.done(&["call", "vault.read", "--place", &whole, "null"]);
    // Trigger a Gate-level refusal so we have a real `Refused` receipt in the Record.
    let bad_size = door.raw_client(&[
        "call",
        "vault.receipts",
        "--place",
        &whole,
        &json!({"from": 0, "to": 100, "size": 0}).to_string(),
    ]);
    assert_eq!(
        bad_size["data"]["word"],
        json!("gate.verb_input_unreadable"),
        "{bad_size}"
    );
    assert_eq!(
        bad_size["data"]["receipt"]["end"],
        json!("Refused"),
        "{bad_size}"
    );
    // Unknown fields are refused at the door before reaching the Gate.
    let stray = door.raw_client(&[
        "call",
        "vault.receipts",
        "--place",
        &whole,
        &json!({"from": 0, "to": 100, "bogus": true}).to_string(),
    ]);
    assert_eq!(stray["data"]["word"], json!("host.door_frame"), "{stray}");

    // Wait briefly so subsequent queries land strictly after `window_to`.
    std::thread::sleep(Duration::from_millis(20));
    let snapshot_reply = door.done(&[
        "call",
        "vault.receipts",
        "--place",
        &whole,
        &json!({"from": 0, "to": u64::MAX}).to_string(),
    ]);
    let all_before: ReceiptsPage = postcard::from_bytes(&output_raw(&snapshot_reply)).unwrap();
    let window_to = all_before
        .receipts
        .iter()
        .map(|r| r.at.0)
        .max()
        .expect("setup produced receipts");
    std::thread::sleep(Duration::from_millis(20));

    let call_receipts = |args: Value| {
        door.done(&[
            "call",
            "vault.receipts",
            "--place",
            &whole,
            &args.to_string(),
        ])
    };

    // 1. Legacy JSON (no new selector) and `order`/`size` alone omit `upkeep` and preserve legacy bytes.
    let legacy = call_receipts(json!({"from": 0, "to": window_to}));
    assert!(!legacy["output"].as_object().unwrap().contains_key("upkeep"));
    let legacy_raw = output_raw(&legacy);
    let legacy_page: ReceiptsPage = postcard::from_bytes(&legacy_raw).unwrap();
    assert_eq!(legacy_raw, postcard::to_allocvec(&legacy_page).unwrap());

    let ordered_only =
        call_receipts(json!({"from": 0, "to": window_to, "order": "newest", "size": 3}));
    assert!(
        !ordered_only["output"]
            .as_object()
            .unwrap()
            .contains_key("upkeep")
    );
    let ordered_raw = output_raw(&ordered_only);
    let ordered_page: ReceiptsPage = postcard::from_bytes(&ordered_raw).unwrap();
    assert_eq!(ordered_raw, postcard::to_allocvec(&ordered_page).unwrap());

    let expected_upkeep: u64 = legacy_page
        .receipts
        .iter()
        .filter(|r| matches!(r.verb.as_str(), "gate.tick" | "gate.hear"))
        .count() as u64;
    assert!(
        expected_upkeep >= 1,
        "live host setup must produce real upkeep receipts"
    );

    // 2. Explicit `acts_only: false` and `non_applied: false` opt into counted Record mode.
    for selector in [
        json!({"from": 0, "to": window_to, "acts_only": false}),
        json!({"from": 0, "to": window_to, "non_applied": false}),
    ] {
        let reply = call_receipts(selector);
        let out = &reply["output"];
        assert_eq!(out["upkeep"], json!(expected_upkeep));
        let receipts = out["receipts"].as_array().unwrap();
        assert!(
            receipts
                .iter()
                .all(|r| !matches!(r["verb"].as_str(), Some("gate.tick" | "gate.hear")))
        );
        assert_eq!(
            receipts.len() as u64 + expected_upkeep,
            legacy_page.receipts.len() as u64
        );
    }

    // 3. `acts_only: true` returns only `did == "act"`, and `actor` round-trips from JSON output.
    let acts = call_receipts(json!({"from": 0, "to": window_to, "acts_only": true}));
    let acts_list = acts["output"]["receipts"].as_array().unwrap();
    assert!(!acts_list.is_empty());
    assert!(acts_list.iter().all(|r| r["did"] == json!("act")));
    assert_eq!(acts["output"]["upkeep"], json!(expected_upkeep));

    let owner_actor = acts_list
        .iter()
        .find(|r| r["verb"] == json!("scope.make_room"))
        .expect("scope.make_room receipt")["actor"]
        .clone();
    let by_actor = call_receipts(json!({
        "from": 0,
        "to": window_to,
        "actor": owner_actor,
        "acts_only": true,
    }));
    let by_actor_list = by_actor["output"]["receipts"].as_array().unwrap();
    assert!(!by_actor_list.is_empty());
    assert!(by_actor_list.iter().all(|r| r["actor"] == owner_actor));
    assert!(by_actor_list.iter().all(|r| r["did"] == json!("act")));

    // 4. `non_applied: true` includes the refused receipt and excludes `Applied`.
    let non_app = call_receipts(json!({"from": 0, "to": window_to, "non_applied": true}));
    let non_app_list = non_app["output"]["receipts"].as_array().unwrap();
    assert!(!non_app_list.is_empty());
    assert!(non_app_list.iter().all(|r| r["end"] != json!("Applied")));
    assert!(non_app_list.iter().any(|r| r["end"] == json!("Refused")));
    assert_eq!(non_app["output"]["upkeep"], json!(expected_upkeep));

    // 5. Paging with `size: 2` in both `"oldest"` and `"newest"` matches full `acts_only` list
    //    and sums per-page `upkeep` to `expected_upkeep` with zero double counting.
    let want_ids: Vec<Value> = acts_list.iter().map(|r| r["receipt"].clone()).collect();
    for order in ["oldest", "newest"] {
        let mut after = Value::Null;
        let mut got_ids = Vec::new();
        let mut upkeep_sum = 0u64;
        loop {
            let reply = call_receipts(json!({
                "from": 0,
                "to": window_to,
                "after": after,
                "order": order,
                "size": 2,
                "acts_only": true,
            }));
            let out = &reply["output"];
            for r in out["receipts"].as_array().unwrap() {
                got_ids.push(r["receipt"].clone());
            }
            upkeep_sum += out["upkeep"].as_u64().expect("counted upkeep");
            if out["next"].is_null() {
                break;
            }
            after = out["next"].clone();
        }
        let mut expected = want_ids.clone();
        if order == "newest" {
            expected.reverse();
        }
        assert_eq!(got_ids, expected, "order {order}");
        assert_eq!(upkeep_sum, expected_upkeep, "upkeep sum for {order}");
    }
}
