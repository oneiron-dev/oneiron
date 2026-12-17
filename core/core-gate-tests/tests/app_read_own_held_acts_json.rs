//! Read the Gate's postcard answer as the type registered for the verb, then go through JSON.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{OWN_HELD_ACTS, OwnHeldActSeen};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::forms::{FormNames, FormWalker, Walked};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::any::type_name;

const OUTPUT: &str = "checkin.own_held_acts_seen";

fn check_forms(gate: &Gate) {
    let decl = &gate.tables.verbs.get(&OWN_HELD_ACTS).unwrap().decl;
    assert_eq!(decl.input.as_str(), "checkin.nothing");
    assert_eq!(decl.output.as_str(), OUTPUT);

    let mut forms = FormNames::default();
    core_gate_bodies::forms::all(&mut forms);
    for (name, ty) in [
        (&decl.input, type_name::<()>()),
        (&decl.output, type_name::<Vec<OwnHeldActSeen>>()),
    ] {
        assert!(forms.0.contains(&(name.clone(), Walked::Form(ty))));
        assert!(!forms.twice().contains(name));
    }
}

struct HeldJson {
    bytes: Vec<u8>,
    values: Vec<Value>,
}

impl FormWalker for HeldJson {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name.as_str() != OUTPUT {
            return;
        }
        let val: T = postcard::from_bytes(&self.bytes).unwrap();
        let value = serde_json::to_value(&val).unwrap();
        let json = serde_json::to_string(&val).unwrap();
        let back = serde_json::from_str::<T>(&json).unwrap();
        assert_eq!(postcard::to_allocvec(&back).unwrap(), self.bytes);
        self.values.push(value);
    }

    fn bytes(&mut self, _name: Name) {}
}

fn own_held_json(gate: &mut Gate, who: Caller<'_>, ms: u64) -> Value {
    let bytes = done(call(gate, who, ms, OWN_HELD_ACTS, &(), vault_place()));
    assert!(!bytes.is_empty());
    let mut walker = HeldJson {
        bytes,
        values: Vec::new(),
    };
    core_gate_bodies::forms::all(&mut walker);
    assert_eq!(walker.values.len(), 1, "one visit to {OUTPUT}");
    walker.values.pop().unwrap()
}

fn expected_json(act: &OwnHeldActSeen) -> Value {
    serde_json::json!({
        "verb": act.verb,
        "place": act.place,
        "since": act.since,
        "ask": act.ask,
    })
}

#[test]
fn walked_json_shows_only_the_callers_waiting_acts_in_order() {
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap();
    check_forms(&gate);
    let x = member(&mut gate, 2_000, "X");
    let y = member(&mut gate, 2_400, "Y");
    let first = held_erase(&mut gate, &x, 3_000, "x first");
    let other = held_erase(&mut gate, &y, 3_200, "y only");
    let second = held_erase(&mut gate, &x, 3_400, "x second");
    let mut expected = [first, second];
    expected.sort_by_key(|act| (act.since, act.ask));

    let value = own_held_json(&mut gate, Caller::Member(&x), 4_000);
    let acts = value.as_array().expect("an array of held acts");
    assert_eq!(acts.len(), 2);
    assert_eq!(acts[0], expected_json(&expected[0]));
    assert_eq!(acts[1], expected_json(&expected[1]));
    let y_ask = serde_json::to_value(other.ask).unwrap();
    assert!(acts.iter().all(|act| act["ask"] != y_ask), "none of Y's");

    let owner = own_held_json(&mut gate, Caller::Owner, 4_100);
    assert_eq!(owner, serde_json::json!([]));
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

struct Device {
    keys: Keystore,
    key: KeyHandle,
}

#[derive(Clone, Copy)]
enum Caller<'a> {
    Owner,
    Member(&'a Device),
}

fn call(
    gate: &mut Gate,
    who: Caller<'_>,
    ms: u64,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let presented = match who {
        Caller::Owner => gate.present_signing_key(call, at(ms)).unwrap(),
        Caller::Member(Device { keys, key }) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: keys.public(key).unwrap(),
                signature: keys.sign(key, purpose, &message).unwrap(),
            }
        }
    };
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}");
    };
    output
}

fn member(gate: &mut Gate, ms: u64, label: &str) -> Device {
    let place = vault_place();
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(call(gate, Caller::Owner, ms, INVITE, &invite, place));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let join = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        secret,
        label,
        place,
        at(ms + 100),
    );
    done(join.unwrap());
    let give = Give {
        holder: Holder::person(invited.person),
        role: Some(roles::MEMBER),
        powers: [powers::WORK, powers::ERASE, powers::READ]
            .into_iter()
            .collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(gate, Caller::Owner, ms + 200, GIVE, &give, place));
    Device { keys, key }
}

/// Build the expectation from the held row and its waiting ask, not from the list response.
fn held_erase(gate: &mut Gate, device: &Device, ms: u64, text: &str) -> OwnHeldActSeen {
    let purpose = Purpose::new("test.app_read_own_held_acts_json");
    let place = Place::whole_world(Id::of(purpose, &[text.as_bytes()]));
    let record = memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: ms.to_le_bytes().to_vec(),
    };
    let who = Caller::Member(device);
    let out = done(call(gate, who, ms, memory::PUT_RECORD, &record, place));
    let key: RowKey = postcard::from_bytes(&out).unwrap();
    let answer = call(gate, who, ms + 100, memory::ERASE, &key, place);
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected held: {answer:?}");
    };
    let view = gate.store.snapshot();
    let (row, _) = read_held(&view, &held).unwrap();
    let (ask, _) = core_checkin::read_ask(&view, row.ask).unwrap();
    assert!(ask.state.is_waiting());
    OwnHeldActSeen {
        verb: row.verb,
        place: row.place,
        since: ask.opened_at,
        ask: row.ask,
    }
}
