//! Scope, custody and wire redaction of secret.list over a live WebSocket.
use super::{PROGRAM, socket::Session};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::Name;
use core_gate_bodies::core_body::part_b::secret::{LIST, PutDone, SecretList, custody_record_of};
use core_grant::words::MISSING_POWER;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::View;
use core_secret::broker::{Binding, Destination, Placement, PlacementKind};
use core_secret::custody::{ListedSecret, TABLE_CUSTODY};
use core_secret::{Keystore, SecretId, ValueState};
use host_node::door::fresh_name;
use host_node::program::Linked;
use proofs_harness::recording::{Taken, holds};
use proofs_host::program::{Seat, output, program_is, read, text, word};
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const FAR_OFF: Moment = Moment(4_102_444_800_000);

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.secret.list"), &[label.as_bytes()])
}

fn facet(home: &Served, label: &str) -> Place {
    Place {
        facet: Axis::One(test_id(label)),
        ..read(&home.place)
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

struct Put {
    done: PutDone,
    value: Vec<u8>,
    bindings: Vec<Binding>,
}

fn home(ports: Option<(Taken, Taken)>) -> (Served, Seat) {
    program_is(PROGRAM);
    let home = Served::changed(Linked::default, "", move |opening| {
        if let Some((sandbox, recipient)) = &ports {
            opening.ports.sandbox = Some(Box::new(sandbox.clone()));
            opening.ports.reveal_recipient = Some(Box::new(recipient.clone()));
        }
    });
    let owner = home.owner_key("owner-ws");
    (home, owner)
}

impl Session<'_> {
    fn put(
        &mut self,
        place: Place,
        bindings: Vec<Binding>,
        placement: Placement,
        paid: bool,
    ) -> Put {
        let value = Keystore::random(32);
        let args = json!({"bindings":bindings,"placement":placement,"paid":paid,"value":value});
        let (_, reply) = self.ask(&json!({"verb":"secret.put","place":place,"args":args}));
        Put {
            done: read(&output(reply)),
            value,
            bindings,
        }
    }

    fn bearer(&mut self, place: Place, account: &str, host: &str) -> Put {
        let binding = binding(account, host, false, "gce.account.connect");
        self.put(place, vec![binding], Placement::BearerHeader, false)
    }

    fn confirm(&mut self, place: Place, verb: &str, args: Value) {
        let req = json!({"verb":verb,"place":place,"args":args,"call":fresh_name()});
        let (_, mut reply) = self.ask(&req);
        if reply["result"]["answer"] == "held" {
            let world = self.home.place.clone();
            let open = json!({"verb":"checkin.open_asks","place":world,"args":null});
            let asks = output(self.ask(&open).1);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("one open ask for {verb}")
            };
            let args = json!({"ask":ask["ask"],"effect":ask["effect"],
                "reply":"ApproveOnce","proof":"ConfirmByHand"});
            output(
                self.ask(&json!({"verb":"checkin.answer","place":world,"args":args}))
                    .1,
            );
            self.home.pass();
            reply = self.ask(&req).1;
        }
        output(reply);
    }

    fn list(
        &mut self,
        place: Place,
        puts: &[&Put],
    ) -> Result<BTreeMap<SecretId, ListedSecret>, String> {
        let (raw, reply) = self.ask(&json!({"verb":LIST,"place":place,"args":null}));
        let line = std::str::from_utf8(&raw).unwrap();
        let lower = line.to_ascii_lowercase();
        let bytes = reply
            .pointer("/result/output_raw")
            .and_then(Value::as_str)
            .map(|hex| hex::decode_vec_any_case(hex).expect("output_raw hex"));
        assert!(!line.contains("x-private-header-name"));
        for put in puts {
            for value in [put.value.as_slice(), &put.value[..8]] {
                let nums = value
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                assert!(!holds(&raw, value));
                assert!(!lower.contains(&hex::encode(value)));
                assert!(!line.contains(&STANDARD_NO_PAD.encode(value)));
                assert!(!line.contains(&nums));
                assert!(bytes.as_ref().is_none_or(|raw| !holds(raw, value)));
            }
        }
        if !reply["error"].is_null() {
            for put in puts {
                assert!(!line.contains(&put.done.secret.0.to_hex()));
                assert!(!line.contains(&put.done.handle));
            }
            return Err(word(&reply).to_owned());
        }
        let out = output(reply);
        let json = out["secrets"].as_array().expect("secrets array");
        for item in json {
            assert_eq!(text(&item["secret"]).len(), 66);
            assert!(text(&item["handle"]).starts_with("[secret:"));
            assert!(item["state"].is_string() && item["placement"].is_string());
        }
        let listed: SecretList = read(&out);
        let by_id: BTreeMap<_, _> = listed
            .secrets
            .into_iter()
            .map(|row| (row.secret, row))
            .collect();
        assert_eq!(by_id.len(), json.len(), "each secret appears once");
        Ok(by_id)
    }
}

#[test]
fn the_owners_list_at_a_place_hands_its_two_kept_secrets_with_their_ids_handles_and_bindings_and_no_value()
 {
    let (home, owner) = home(None);
    let mut ws = Session::connect(&home, &owner);
    let a = facet(&home, "place-a");
    let b = facet(&home, "place-b");
    let first = ws.bearer(a, "acct-1", "compute.googleapis.com");
    let bindings = vec![
        binding("acct-2a", "api.example.com", true, "mail.message.send"),
        binding("acct-2b", "smtp.example.com", false, "mail.message.send"),
    ];
    let second = ws.put(
        a,
        bindings,
        Placement::Header("x-private-header-name".into()),
        true,
    );
    let issuer = Destination {
        host: "auth.example.com".into(),
        subdomains: false,
    };
    let other = ws.put(
        b,
        vec![binding("acct-3", "other.example.com", false, "other.use")],
        Placement::ClientSecret { issuer },
        false,
    );
    let listed = ws.list(a, &[&first, &second, &other]).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(!listed.contains_key(&other.done.secret));
    for (put, placement, paid) in [
        (first, PlacementKind::BearerHeader, false),
        (second, PlacementKind::Header, true),
    ] {
        let expected = ListedSecret {
            secret: put.done.secret,
            handle: put.done.handle,
            state: ValueState::Kept,
            place: a,
            bindings: put.bindings,
            placement,
            paid,
            version: 1,
            open_lends: 0,
            reveals: 0,
        };
        assert_eq!(listed[&expected.secret], expected);
    }
}

#[test]
fn a_member_without_a_grant_of_the_read_is_refused_and_with_one_lists() {
    let (home, owner) = home(None);
    let mut ws = Session::connect(&home, &owner);
    let a = facet(&home, "member-place-a");
    let b = facet(&home, "member-place-b");
    let first = ws.bearer(a, "acct-m1", "api.example.com");
    let other = ws.bearer(b, "acct-m2", "other.example.com");
    let puts = [&first, &other];

    let mia = home.person("mia");
    home.member(&mia);
    let mut member = Session::connect(&home, &mia);
    assert_eq!(member.list(a, &puts).unwrap_err(), MISSING_POWER.as_str());
    home.give_at(&json!(a), mia.holder(), &[LIST.as_str()], json!("Ordinary"));
    let listed = member.list(a, &puts).unwrap();
    assert_eq!(listed.len(), 1);
    let found = &listed[&first.done.secret];
    assert_eq!(found.handle, first.done.handle);
    assert_eq!(found.bindings, first.bindings);
    assert_eq!(member.list(b, &puts).unwrap_err(), MISSING_POWER.as_str());
}

#[test]
fn a_taken_back_or_erased_secret_is_never_listed_as_kept() {
    use ValueState::*;
    let (home, owner) = home(None);
    let mut ws = Session::connect(&home, &owner);
    let place = facet(&home, "lifecycle-place");
    let puts = [(); 3].map(|_| ws.bearer(place, "acct-lc", "api.example.com"));
    let [kept, back, erased] = puts.each_ref().map(|put| put.done.secret);
    for (verb, id, states) in [
        ("secret.take_back", back, [Kept, TakenBack, Kept]),
        ("secret.erase", erased, [Kept, TakenBack, Erased]),
    ] {
        ws.confirm(place, verb, json!({"secret":id}));
        let rows = ws.list(place, &puts.each_ref()).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!([kept, back, erased].map(|id| rows[&id].state), states);
    }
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
    let (mut home, owner) = home(Some((sandbox.clone(), recipient.clone())));
    let place = facet(&home, "readonly-place");
    let mut ws = Session::connect(&home, &owner);
    let puts = [(); 2].map(|_| ws.bearer(place, "acct-ro", "api.example.com"));
    let [plain, busy] = puts.each_ref().map(|put| put.done.secret);
    ws.confirm(
        place,
        "secret.reveal",
        json!({
            "secret":busy,"why":"baseline reveal before list",
            "basis":{"OwnerYes":test_id("yes-reveal")}
        }),
    );
    ws.confirm(
        place,
        "secret.lend",
        json!({
            "secret":busy,"holder":test_id("sandbox-holder"),
            "target":{"Sandbox":test_id("sandbox-id")},"until":FAR_OFF,
            "basis":{"OwnerYes":test_id("yes-lend")}
        }),
    );
    drop(ws);
    // Settle the post-write feed cursor before comparing snapshots.
    home.passes(2);
    let before = home.stop().gate().store_snapshot();
    let counts = custody_counts(&before);
    assert_eq!(counts[&plain], (ValueState::Kept, 0, 0));
    assert_eq!(counts[&busy], (ValueState::Kept, 1, 1));
    let delivered = || (sandbox.bytes().len(), recipient.bytes().len());
    let taken = delivered();

    home.serve();
    let mut ws = Session::connect(&home, &owner);
    for _ in 0..2 {
        let listed = ws.list(place, &puts.each_ref()).unwrap();
        assert_eq!(listed.len(), 2);
        for (id, n) in [(plain, 0), (busy, 1)] {
            let item = &listed[&id];
            assert_eq!((item.reveals, item.open_lends), (n, n));
        }
    }
    drop(ws);
    home.pass();
    let after = home.stop().gate().store_snapshot();
    assert_eq!(after.seq(), before.seq());
    assert!(
        after.raw_rows().eq(before.raw_rows()),
        "secret.list changed stored rows"
    );
    assert_eq!(custody_counts(&after), counts);
    assert_eq!(delivered(), taken, "secret.list handed out bytes");
}
