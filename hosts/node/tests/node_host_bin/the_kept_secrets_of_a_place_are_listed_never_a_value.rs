//! `secret.list` at the WebSocket door: lists the kept secrets standing at a place with their
//! ids, handles, bindings, placement kind and counts, never a value byte; requires the
//! `secret.list` power (Owner or explicit Grant); never shows taken-back or erased secrets as
//! `Kept`; and writes nothing, counts no reveal or lend, and opens no keystore.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::Name;
use core_gate_bodies::core_body::part_b::secret::{LIST, PutDone, SecretList, custody_record_of};
use core_grant::words::MISSING_POWER;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Row, RowKey, View};
use core_secret::broker::{Binding, Destination, Placement, PlacementKind};
use core_secret::custody::TABLE_CUSTODY;
use core_secret::{Keystore, SecretId, ValueState};
use host_node::door::fresh_name;
use host_node::door::ws_client::Wire;
use host_node::program::Linked;
use proofs_harness::recording::{Taken, holds};
use proofs_host::program::{Seat, program_is};
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpStream;

const MINUTE: u64 = 60_000;
const FAR_OFF: Moment = Moment(4_102_444_800_000);

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.secret.list"), &[label.as_bytes()])
}

fn facet_place(world: &Place, label: &str) -> Place {
    Place {
        facet: Axis::One(test_id(label)),
        ..*world
    }
}

fn binding(account_label: &str, host: &str, subdomains: bool, purpose: &'static str) -> Binding {
    Binding {
        account: test_id(account_label),
        destination: Destination {
            host: host.into(),
            subdomains,
        },
        purpose: Name::new(purpose),
    }
}

/// Asserts that `raw` (exact JSON-RPC wire bytes), its text encodings (hex, base64, decimal byte
/// arrays), and decoded `output_raw` postcard bytes hold neither any full value nor the first 8
/// bytes of any value in `values`.
#[track_caller]
fn assert_no_value_bytes(raw: &[u8], answer: &Value, values: &[&[u8]]) {
    let text = std::str::from_utf8(raw).expect("JSON-RPC reply is UTF-8");
    let text_lower = text.to_ascii_lowercase();
    let decoded_raw = answer
        .pointer("/result/output_raw")
        .and_then(Value::as_str)
        .map(|h| hex::decode_vec_any_case(h).expect("output_raw is valid hex"));

    for value in values {
        assert!(value.len() >= 8, "checked values must be at least 8 bytes");
        let prefix = &value[..8];
        assert!(!holds(raw, value), "raw reply holds whole secret value");
        assert!(
            !holds(raw, prefix),
            "raw reply holds first 8 bytes of secret value"
        );
        for slice in [*value, prefix] {
            let as_hex = hex::encode(slice);
            assert!(
                !text_lower.contains(&as_hex),
                "reply text holds hex-encoded secret bytes"
            );
            let as_b64 = STANDARD_NO_PAD.encode(slice);
            assert!(
                !text.contains(&as_b64),
                "reply text holds base64-encoded secret bytes"
            );
            let as_nums = slice
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",");
            assert!(
                !text.contains(&as_nums),
                "reply text holds JSON byte array of secret bytes"
            );
            if let Some(ref bytes) = decoded_raw {
                assert!(
                    !holds(bytes, slice),
                    "decoded output_raw holds secret bytes"
                );
            }
        }
    }
}

struct WsDoor {
    home: Served,
    world: Place,
    owner: Seat,
    asked: u64,
}

impl WsDoor {
    fn open(sandbox: Option<Taken>, recipient: Option<Taken>) -> WsDoor {
        program_is(env!("CARGO_BIN_EXE_host-node"));
        let home = Served::changed(Linked::default, "", move |opening| {
            if let Some(ref sb) = sandbox {
                opening.ports.sandbox = Some(Box::new(sb.clone()));
            }
            if let Some(ref rc) = recipient {
                opening.ports.reveal_recipient = Some(Box::new(rc.clone()));
            }
        });
        let world: Place = serde_json::from_value(home.place.clone()).expect("home world place");
        let owner = home.owner_key("owner-ws");
        WsDoor {
            home,
            world,
            owner,
            asked: 0,
        }
    }

    fn connect(&self, seat: &Seat) -> Wire<TcpStream> {
        // The Gate binds no key on a connection asked for no later than open.
        self.home.machine.later(MINUTE);
        self.home
            .connect_ws(seat, &self.home.ws_door(), Some("https://app.example"))
    }

    fn call_raw(
        &mut self,
        seat: &Seat,
        wire: &mut Wire<TcpStream>,
        place: &Place,
        verb: &str,
        args: Value,
        call_name: Option<&str>,
    ) -> (Vec<u8>, Value) {
        self.home.machine.later(MINUTE);
        self.asked += 1;
        let mut req = json!({
            "verb": verb,
            "args": args,
            "place": place,
        });
        if let Some(name) = call_name {
            req["call"] = json!(name);
        }
        let body = req.to_string();
        let raw = wire
            .call_reply(&seat.key(), self.asked, body.as_bytes())
            .expect("the WebSocket door answers");
        let answer: Value = serde_json::from_slice(&raw).expect("JSON-RPC reply");
        (raw, answer)
    }

    fn call_done(
        &mut self,
        seat: &Seat,
        wire: &mut Wire<TcpStream>,
        place: &Place,
        verb: &str,
        args: Value,
    ) -> (Vec<u8>, Value) {
        let (raw, answer) = self.call_raw(seat, wire, place, verb, args, None);
        assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
        (raw, answer)
    }

    /// Calls a verb as the Owner over the WebSocket door; if Check-in holds it for the Owner's
    /// confirmation, approves the open ask, ticks once via `home.pass()`, and completes the same
    /// named call deterministically.
    fn owner_call_confirming(
        &mut self,
        wire: &mut Wire<TcpStream>,
        place: &Place,
        verb: &str,
        args: Value,
    ) -> (Vec<u8>, Value) {
        let owner = self.owner.clone();
        let name = fresh_name();
        let (mut raw, mut answer) =
            self.call_raw(&owner, wire, place, verb, args.clone(), Some(&name));
        if answer["result"]["answer"] == "held" {
            let world = self.world;
            let (_, asks_reply) =
                self.call_done(&owner, wire, &world, "checkin.open_asks", Value::Null);
            let asks = asks_reply["result"]["output"]
                .as_array()
                .expect("open asks array");
            assert_eq!(
                asks.len(),
                1,
                "expected one open ask for {verb}: {asks_reply}"
            );
            let ask = &asks[0];
            self.call_done(
                &owner,
                wire,
                &world,
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            self.home.pass();
            (raw, answer) = self.call_raw(&owner, wire, place, verb, args, Some(&name));
        }
        assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
        (raw, answer)
    }

    fn put_secret(
        &mut self,
        wire: &mut Wire<TcpStream>,
        place: &Place,
        bindings: &[Binding],
        placement: &Placement,
        paid: bool,
        value: &[u8],
    ) -> PutDone {
        let owner = self.owner.clone();
        let (_, answer) = self.call_done(
            &owner,
            wire,
            place,
            "secret.put",
            json!({
                "bindings": bindings,
                "placement": placement,
                "paid": paid,
                "value": value,
            }),
        );
        serde_json::from_value(answer["result"]["output"].clone()).expect("PutDone output")
    }
}

#[test]
fn the_owners_list_at_a_place_hands_its_two_kept_secrets_with_their_ids_handles_and_bindings_and_no_value()
 {
    let mut door = WsDoor::open(None, None);
    let mut owner_ws = door.connect(&door.owner);

    let place_a = facet_place(&door.world, "place-a");
    let place_b = facet_place(&door.world, "place-b");

    let v1 = Keystore::random(32);
    let v2 = Keystore::random(32);
    let v3 = Keystore::random(32);

    let b1 = vec![binding(
        "acct-1",
        "compute.googleapis.com",
        false,
        "gce.account.connect",
    )];
    let b2 = vec![
        binding("acct-2a", "api.example.com", true, "mail.message.send"),
        binding("acct-2b", "smtp.example.com", false, "mail.message.send"),
    ];
    let b3 = vec![binding("acct-3", "other.example.com", false, "other.use")];

    let put1 = door.put_secret(
        &mut owner_ws,
        &place_a,
        &b1,
        &Placement::BearerHeader,
        false,
        &v1,
    );
    let put2 = door.put_secret(
        &mut owner_ws,
        &place_a,
        &b2,
        &Placement::Header("x-private-header-name".into()),
        true,
        &v2,
    );
    let put3 = door.put_secret(
        &mut owner_ws,
        &place_b,
        &b3,
        &Placement::ClientSecret {
            issuer: Destination {
                host: "auth.example.com".into(),
                subdomains: false,
            },
        },
        false,
        &v3,
    );

    let owner = door.owner.clone();
    let (raw, answer) = door.call_done(&owner, &mut owner_ws, &place_a, LIST.as_str(), Value::Null);

    // L1: raw wire reply holds no secret value whole and no first 8 bytes of any of the three,
    // and carries no placement member (such as the Header string).
    assert_no_value_bytes(&raw, &answer, &[&v1, &v2, &v3]);
    let raw_text = std::str::from_utf8(&raw).expect("UTF-8 reply");
    assert!(
        !raw_text.contains("x-private-header-name"),
        "placement Header member must not appear in list reply"
    );

    // Door form is plain JSON text for ids, handles, states, bindings and placement kind.
    let output = &answer["result"]["output"];
    let json_items = output["secrets"].as_array().expect("secrets JSON array");
    assert_eq!(json_items.len(), 2, "only the two secrets at place_a");
    for item in json_items {
        assert_eq!(
            item["secret"].as_str().map(str::len),
            Some(66),
            "secret id is 66-char hex text"
        );
        assert!(
            item["handle"]
                .as_str()
                .is_some_and(|h| h.starts_with("[secret:")),
            "handle is plain text"
        );
        assert_eq!(item["state"], "Kept");
        assert!(
            item["placement"].is_string(),
            "placement kind is plain text"
        );
    }

    let listed: SecretList = serde_json::from_value(output.clone()).expect("SecretList JSON");
    assert_eq!(listed.secrets.len(), 2);
    assert!(
        listed.secrets.iter().all(|s| s.secret != put3.secret),
        "secret at place_b must not appear in place_a's list"
    );

    let got1 = listed
        .secrets
        .iter()
        .find(|s| s.secret == put1.secret)
        .expect("put1 listed");
    assert_eq!(got1.handle, put1.handle);
    assert_eq!(got1.state, ValueState::Kept);
    assert_eq!(got1.place, place_a);
    assert_eq!(got1.bindings, b1);
    assert_eq!(got1.placement, PlacementKind::BearerHeader);
    assert!(!got1.paid);
    assert_eq!(got1.version, 1);
    assert_eq!(got1.open_lends, 0);
    assert_eq!(got1.reveals, 0);

    let got2 = listed
        .secrets
        .iter()
        .find(|s| s.secret == put2.secret)
        .expect("put2 listed");
    assert_eq!(got2.handle, put2.handle);
    assert_eq!(got2.state, ValueState::Kept);
    assert_eq!(got2.place, place_a);
    assert_eq!(got2.bindings, b2);
    assert_eq!(got2.placement, PlacementKind::Header);
    assert!(got2.paid);
    assert_eq!(got2.version, 1);
    assert_eq!(got2.open_lends, 0);
    assert_eq!(got2.reveals, 0);
}

#[test]
fn a_member_without_a_grant_of_the_read_is_refused_and_with_one_lists() {
    let mut door = WsDoor::open(None, None);
    let mut owner_ws = door.connect(&door.owner);

    let place_a = facet_place(&door.world, "member-place-a");
    let place_b = facet_place(&door.world, "member-place-b");

    let v1 = Keystore::random(32);
    let v2 = Keystore::random(32);
    let b1 = vec![binding(
        "acct-m1",
        "api.example.com",
        false,
        "gce.account.connect",
    )];
    let b2 = vec![binding(
        "acct-m2",
        "other.example.com",
        false,
        "gce.account.connect",
    )];

    let put1 = door.put_secret(
        &mut owner_ws,
        &place_a,
        &b1,
        &Placement::BearerHeader,
        false,
        &v1,
    );
    let put2 = door.put_secret(
        &mut owner_ws,
        &place_b,
        &b2,
        &Placement::BearerHeader,
        false,
        &v2,
    );

    let mia = door.home.person("mia");
    door.home.member(&mia);
    let mut mia_ws = door.connect(&mia);

    // Without a Grant of `secret.list`, the member is refused with the Gate's ordinary word
    // (`grant.missing_power`), and the refusal text holds no secret value or secret id/handle.
    let (refused_raw, refused_answer) = door.call_raw(
        &mia,
        &mut mia_ws,
        &place_a,
        LIST.as_str(),
        Value::Null,
        None,
    );
    assert_eq!(
        refused_answer["error"]["data"]["word"],
        MISSING_POWER.as_str(),
        "expected grant.missing_power: {refused_answer}"
    );
    assert_no_value_bytes(&refused_raw, &refused_answer, &[&v1, &v2]);
    let refused_text = std::str::from_utf8(&refused_raw).expect("UTF-8 refusal");
    assert!(!refused_text.contains(&put1.secret.0.to_hex()));
    assert!(!refused_text.contains(&put1.handle));

    // Give `mia` a Grant of `secret.list` at `place_a` only.
    door.home.give_at(
        &json!(place_a),
        mia.holder(),
        &[LIST.as_str()],
        json!("Ordinary"),
    );

    // With that Grant, `mia` lists `place_a` and gets `put1` (never `put2` and never a value).
    let (ok_raw, ok_answer) =
        door.call_done(&mia, &mut mia_ws, &place_a, LIST.as_str(), Value::Null);
    assert_no_value_bytes(&ok_raw, &ok_answer, &[&v1, &v2]);
    let listed: SecretList =
        serde_json::from_value(ok_answer["result"]["output"].clone()).expect("SecretList");
    assert_eq!(listed.secrets.len(), 1);
    assert_eq!(listed.secrets[0].secret, put1.secret);
    assert_eq!(listed.secrets[0].handle, put1.handle);
    assert_eq!(listed.secrets[0].bindings, b1);

    // At `place_b` (outside `mia`'s Grant), `mia` is still refused with `grant.missing_power`.
    let (other_raw, other_refused) = door.call_raw(
        &mia,
        &mut mia_ws,
        &place_b,
        LIST.as_str(),
        Value::Null,
        None,
    );
    assert_eq!(
        other_refused["error"]["data"]["word"],
        MISSING_POWER.as_str(),
        "expected grant.missing_power at place_b: {other_refused}"
    );
    assert_no_value_bytes(&other_raw, &other_refused, &[&v1, &v2]);
    let other_text = std::str::from_utf8(&other_raw).expect("UTF-8 refusal");
    assert!(!other_text.contains(&put2.secret.0.to_hex()));
}

#[test]
fn a_taken_back_or_erased_secret_is_never_listed_as_kept() {
    let mut door = WsDoor::open(None, None);
    let mut owner_ws = door.connect(&door.owner);
    let place = facet_place(&door.world, "lifecycle-place");

    let v_kept = Keystore::random(32);
    let v_tb = Keystore::random(32);
    let v_erased = Keystore::random(32);
    let b = vec![binding(
        "acct-lc",
        "api.example.com",
        false,
        "gce.account.connect",
    )];

    let s_kept = door.put_secret(
        &mut owner_ws,
        &place,
        &b,
        &Placement::BearerHeader,
        false,
        &v_kept,
    );
    let s_tb = door.put_secret(
        &mut owner_ws,
        &place,
        &b,
        &Placement::BearerHeader,
        false,
        &v_tb,
    );
    let s_erased = door.put_secret(
        &mut owner_ws,
        &place,
        &b,
        &Placement::BearerHeader,
        false,
        &v_erased,
    );

    // Take back `s_tb`.
    door.owner_call_confirming(
        &mut owner_ws,
        &place,
        "secret.take_back",
        json!({"secret": s_tb.secret}),
    );

    let owner = door.owner.clone();
    let (raw_after_tb, ans_after_tb) =
        door.call_done(&owner, &mut owner_ws, &place, LIST.as_str(), Value::Null);
    assert_no_value_bytes(&raw_after_tb, &ans_after_tb, &[&v_kept, &v_tb, &v_erased]);
    let list_after_tb: SecretList =
        serde_json::from_value(ans_after_tb["result"]["output"].clone()).expect("SecretList");
    let tb_entry = list_after_tb
        .secrets
        .iter()
        .find(|s| s.secret == s_tb.secret)
        .expect("taken-back custody row still stands");
    assert_ne!(tb_entry.state, ValueState::Kept);
    assert_eq!(tb_entry.state, ValueState::TakenBack);

    // Erase `s_erased` (Check-in holds erase for the Owner's confirmation).
    door.owner_call_confirming(
        &mut owner_ws,
        &place,
        "secret.erase",
        json!({"secret": s_erased.secret}),
    );

    let (raw_after_erase, ans_after_erase) =
        door.call_done(&owner, &mut owner_ws, &place, LIST.as_str(), Value::Null);
    assert_no_value_bytes(
        &raw_after_erase,
        &ans_after_erase,
        &[&v_kept, &v_tb, &v_erased],
    );
    let list_after_erase: SecretList =
        serde_json::from_value(ans_after_erase["result"]["output"].clone()).expect("SecretList");

    let by_id: BTreeMap<SecretId, ValueState> = list_after_erase
        .secrets
        .iter()
        .map(|s| (s.secret, s.state))
        .collect();
    assert_eq!(by_id.get(&s_kept.secret), Some(&ValueState::Kept));
    assert_eq!(by_id.get(&s_tb.secret), Some(&ValueState::TakenBack));
    assert_eq!(by_id.get(&s_erased.secret), Some(&ValueState::Erased));
    let kept_ids: BTreeSet<SecretId> = list_after_erase
        .secrets
        .iter()
        .filter(|s| s.state == ValueState::Kept)
        .map(|s| s.secret)
        .collect();
    assert_eq!(kept_ids, BTreeSet::from([s_kept.secret]));
}

fn custody_counts(snap: &core_store::Snapshot) -> BTreeMap<SecretId, (ValueState, u32, usize)> {
    snap.scan(&TABLE_CUSTODY, b"")
        .into_iter()
        .filter_map(|(_, row)| custody_record_of(&row))
        .map(|rec| (rec.id, (rec.state, rec.reveals, rec.open_lends.len())))
        .collect()
}

#[test]
fn the_list_writes_nothing_and_counts_no_reveal_or_lend() {
    let sandbox = Taken::default();
    let recipient = Taken::default();
    let mut door = WsDoor::open(Some(sandbox.clone()), Some(recipient.clone()));
    let mut owner_ws = door.connect(&door.owner);
    let place = facet_place(&door.world, "readonly-place");

    let v1 = Keystore::random(32);
    let v2 = Keystore::random(32);
    let b = vec![binding(
        "acct-ro",
        "api.example.com",
        false,
        "gce.account.connect",
    )];

    let s1 = door.put_secret(
        &mut owner_ws,
        &place,
        &b,
        &Placement::BearerHeader,
        false,
        &v1,
    );
    let s2 = door.put_secret(
        &mut owner_ws,
        &place,
        &b,
        &Placement::BearerHeader,
        false,
        &v2,
    );

    // Give `s2` one reveal and one open lend so we verify both zero and non-zero counts stay exact.
    door.owner_call_confirming(
        &mut owner_ws,
        &place,
        "secret.reveal",
        json!({
            "secret": s2.secret,
            "why": "baseline reveal before list",
            "basis": {"OwnerYes": test_id("yes-reveal")},
        }),
    );
    door.owner_call_confirming(
        &mut owner_ws,
        &place,
        "secret.lend",
        json!({
            "secret": s2.secret,
            "holder": test_id("sandbox-holder"),
            "target": {"Sandbox": test_id("sandbox-id")},
            "until": FAR_OFF,
            "basis": {"OwnerYes": test_id("yes-lend")},
        }),
    );

    // Close the WebSocket and settle any post-write `gate.tick` feed-cursor commit before
    // capturing the baseline snapshot.
    drop(owner_ws);
    door.home.passes(2);

    let (before_seq, before_rows, before_counts) = {
        let host = door.home.stop();
        let snap = host.gate().store_snapshot();
        let rows: Vec<(RowKey, Row)> = snap.raw_rows().collect();
        let counts = custody_counts(&snap);
        (snap.seq(), rows, counts)
    };
    assert_eq!(
        before_counts.get(&s1.secret),
        Some(&(ValueState::Kept, 0, 0))
    );
    assert_eq!(
        before_counts.get(&s2.secret),
        Some(&(ValueState::Kept, 1, 1))
    );
    let before_sandbox_bytes = sandbox.bytes().len();
    let before_recipient_bytes = recipient.bytes().len();

    // Serve again and call `secret.list` twice over the WebSocket door.
    door.home.serve();
    let mut owner_ws = door.connect(&door.owner);
    let owner = door.owner.clone();
    for _ in 0..2 {
        let (raw, answer) =
            door.call_done(&owner, &mut owner_ws, &place, LIST.as_str(), Value::Null);
        assert_no_value_bytes(&raw, &answer, &[&v1, &v2]);
        let listed: SecretList =
            serde_json::from_value(answer["result"]["output"].clone()).expect("SecretList");
        assert_eq!(listed.secrets.len(), 2);
        let l1 = listed
            .secrets
            .iter()
            .find(|s| s.secret == s1.secret)
            .expect("s1 listed");
        assert_eq!((l1.reveals, l1.open_lends), (0, 0));
        let l2 = listed
            .secrets
            .iter()
            .find(|s| s.secret == s2.secret)
            .expect("s2 listed");
        assert_eq!((l2.reveals, l2.open_lends), (1, 1));
    }
    drop(owner_ws);
    door.home.pass();

    let (after_seq, after_rows, after_counts) = {
        let host = door.home.stop();
        let snap = host.gate().store_snapshot();
        let rows: Vec<(RowKey, Row)> = snap.raw_rows().collect();
        let counts = custody_counts(&snap);
        (snap.seq(), rows, counts)
    };

    assert_eq!(after_seq, before_seq, "secret.list must commit nothing");
    assert_eq!(
        after_rows, before_rows,
        "secret.list must add, remove, or change no row"
    );
    assert_eq!(
        after_counts, before_counts,
        "secret.list must not change reveals or open_lends"
    );
    assert_eq!(
        sandbox.bytes().len(),
        before_sandbox_bytes,
        "secret.list must hand no bytes to sandbox"
    );
    assert_eq!(
        recipient.bytes().len(),
        before_recipient_bytes,
        "secret.list must hand no bytes to reveal recipient"
    );
}
