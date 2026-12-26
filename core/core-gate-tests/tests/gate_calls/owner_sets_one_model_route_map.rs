//! `scope.model_routes`: the one map by which the Owner lets a model elsewhere read places of his. Empty until he sets
//! it, his alone or his whom he opens it to, and read strictly: what is not well formed carries nothing.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::setting::{SetBy, SlotValue, Value};
use core_gate::core_body::part_a::setting::{CLEAR, MOVE_MARK, MarkMove, SET, Slot};
use core_gate::core_body::part_b::grant::TAKE_BACK;
use core_gate::open::vault_place;
use core_gate::words::SIGN_THIS_FIRST;
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_grant::fold::TakeBack;
use core_grant::judge::setting_key_power;
use core_rows::scope::level;
use core_scope::route::Carry;
use core_setting::{SettingPlace, words};
use laboratory::*;

const ROUTE: Name = Name::new("model.route.alpha");

fn endpoint(host: &str) -> Endpoint<'_> {
    Endpoint {
        provider: "provider",
        filler: "filler",
        codec: "codec",
        scheme: "https",
        host,
        port: 443,
        base_path: "/v1",
        account: None,
        custody: None,
        server: None,
    }
}

fn target(host: &str) -> Id {
    model_routes::target(&ROUTE, &endpoint(host))
}

/// The map that carries the world of this label to the one host.
fn carries(label: &str, floor: Option<u8>) -> Value {
    let (empty, bounds) = (Value::Map(Default::default()), [(world(label), floor)]);
    let host = target("models.example.test");
    model_routes::preview(&empty, &ROUTE, host, &bounds, &[])
        .unwrap()
        .0
}

fn slot(place: SettingPlace, value: Value) -> SlotValue {
    SlotValue {
        key: KEY_MODEL_ROUTES,
        place,
        value,
    }
}

/// What a model at `host` is let read of the two worlds.
fn read(gate: &core_gate::Gate, host: &str) -> Vec<Carry> {
    let (view, keys) = (gate.store_snapshot(), &gate.tables.keys);
    let to = Destination::External(target(host));
    let (route, _) = model_routes::read(&view, keys, &ROUTE, to, &[world("a"), world("b")]);
    route.carries
}

#[test]
fn owner_sets_one_model_route_map() {
    const HOST: &str = "models.example.test";
    let mut lab = Lab::rooted();
    let mut peer = lab.pair();
    let mina = lab.let_in("Mina", &[SET, CLEAR, MOVE_MARK]);
    let carry = |label, floor| {
        vec![Carry {
            bound: world(label),
            floor,
        }]
    };
    assert!(read(&lab.gate, HOST).is_empty());
    let vault = SettingPlace::Vault;
    let wrong = [
        (slot(vault, Value::Bool(true)), words::WRONG_TYPE),
        (
            slot(
                SettingPlace::Machine(lab.gate.machine()),
                carries("a", None),
            ),
            words::PLACE_NOT_ADMITTED,
        ),
    ];
    for (slot, word) in wrong {
        assert_eq!(refused(lab.call(OWNER, SET, &slot)).word, word);
    }
    lab.set(KEY_MODEL_ROUTES, carries("a", None));
    assert_eq!(read(&lab.gate, HOST), carry("a", level::PRIVATE));
    assert!(
        read(&lab.gate, "other.example.test").is_empty(),
        "to that host alone"
    );
    let malformed = [("no route".to_string(), Value::Text("x".into()))];
    lab.set(KEY_MODEL_ROUTES, Value::Map(malformed.into()));
    assert!(read(&lab.gate, HOST).is_empty());
    lab.set(KEY_MODEL_ROUTES, carries("a", Some(level::SEALED)));
    lab.exchange(&mut peer);
    assert_eq!(read(&peer, HOST), carry("a", level::SEALED));

    // Whoever holds the verbs is no Owner; his Grant that names this key makes them one for it, while it stands.
    let hers = slot(vault, carries("b", None));
    let clear = Slot {
        key: KEY_MODEL_ROUTES,
        place: vault,
    };
    let mark = |to| MarkMove {
        key: KEY_MODEL_ROUTES,
        to,
    };
    let closed = |lab: &mut Lab| {
        for answer in [lab.call(&mina, SET, &hers), lab.call(&mina, CLEAR, &clear)] {
            assert_eq!(refused(answer).word, words::RISKY_NEEDS_OWNER);
        }
    };
    closed(&mut lab);
    let moves = refused(lab.call(&mina, MOVE_MARK, &mark(SetBy::Normal)));
    assert_eq!(moves.word, words::MARK_NEEDS_OWNER);
    let other = setting_key_power(&core_setting::KEY_UNDO_SEND_WINDOW_MS).unwrap();
    lab.give(mina.holder(), &[other]);
    closed(&mut lab);
    let grant = lab.give(
        mina.holder(),
        &[setting_key_power(&KEY_MODEL_ROUTES).unwrap()],
    );
    done(lab.call(&mina, SET, &hers));
    assert_eq!(read(&lab.gate, HOST), carry("b", level::PRIVATE));
    // Taken back between her signature and the write: nothing is written.
    let again = slot(vault, carries("a", None));
    let frame = lab.frame(&SET, encode(&again), vault_place());
    let request = lab.request(SET, frame, vault_place());
    let signed = lab.signed_in_advance(&mina, &request);
    lab.gate.hand_signed_acts(request.call, signed);
    done(lab.call(OWNER, TAKE_BACK, &TakeBack { grant }));
    let late = refused(lab.tell(&mina, &request));
    assert_ne!(late.word, SIGN_THIS_FIRST);
    assert_eq!(late.word, words::RISKY_NEEDS_OWNER);
    closed(&mut lab);
    assert_eq!(read(&lab.gate, HOST), carry("b", level::PRIVATE));

    // Marked normal by the Owner, everybody with the verb sets it; marked risky again, nobody.
    lab.owner(MOVE_MARK, &mark(SetBy::Normal));
    done(lab.call(&mina, CLEAR, &clear));
    assert!(read(&lab.gate, HOST).is_empty());
    done(lab.call(&mina, SET, &hers));
    lab.owner(MOVE_MARK, &mark(SetBy::Risky));
    let mut lab = lab.reopen();
    closed(&mut lab);
    assert_eq!(read(&lab.gate, HOST), carry("b", level::PRIVATE));
    lab.owner(CLEAR, &clear);
    assert!(read(&lab.gate, HOST).is_empty());
}
