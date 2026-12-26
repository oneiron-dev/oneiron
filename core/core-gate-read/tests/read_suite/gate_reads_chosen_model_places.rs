//! `scope.model_routes` read for one route: at home every place the reader sees, elsewhere only what the Owner's own
//! settled map names for exactly that target, cut to what is visible. A map that is not well formed in any part, or
//! that says two things of one place, carries nothing.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Change, Draft, Stamp};
use core_scope::route::Carry;
use core_setting::*;
use core_store::{Store, WriteHandle};
use std::collections::BTreeSet;

const ROUTE: Name = Name::new("model.route.alpha");

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.model_routes"), &[label.as_bytes()])
}

fn world(label: &str) -> Place {
    Place::whole_world(id(label))
}

fn endpoint() -> Endpoint<'static> {
    Endpoint {
        provider: "provider",
        filler: "filler",
        codec: "codec",
        scheme: "https",
        host: "api.example.test",
        port: 443,
        base_path: "/v1",
        account: Some("account"),
        custody: Some("custody"),
        server: Some(("server-key", "server-name", id("server"))),
    }
}

fn target() -> Id {
    model_routes::target(&ROUTE, &endpoint())
}

fn empty() -> Value {
    Value::Map(Default::default())
}

/// The map as the Owner's own page writes it; `None` where it refuses the bounds.
fn authored(bounds: &[(Place, Option<u8>)]) -> Option<Value> {
    let written = model_routes::preview(&empty(), &ROUTE, target(), bounds, &[]);
    written.map(|(map, _)| map)
}

fn key_table(owner: Name) -> KeyTable {
    let decl = KeyDecl::new(
        KEY_MODEL_ROUTES,
        empty(),
        empty(),
        CompareRule::NotComparable,
    );
    KeyTable::build([(owner, decl.risky())]).unwrap()
}

struct Bench {
    store: Store,
    writer: WriteHandle,
    keys: KeyTable,
    at: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, writer) = Store::open_in_memory();
        let keys = key_table(core_pack::CORE);
        let mut bench = Bench {
            store,
            writer,
            at: 0,
            keys,
        };
        bench.apply(first_commit(&bench.keys));
        bench
    }

    fn apply(&mut self, batch: Batch) {
        self.at += 1;
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(self.at),
            basis: id("basis"),
            machine: id("machine"),
        };
        if !batch.is_empty() {
            self.writer
                .apply(Change::from_batch(batch, &stamp))
                .unwrap();
        }
    }

    fn set(&mut self, map: Value) {
        let (view, vault) = (self.store.snapshot(), SettingPlace::Vault);
        let batch = set(&view, &self.keys, &KEY_MODEL_ROUTES, vault, map);
        self.apply(batch.unwrap());
    }

    /// What the target elsewhere is carried of these places. A revision stands beside it when there is anything.
    fn carried(&self, visible: &[Place]) -> Vec<(Place, u8)> {
        let to = Destination::External(target());
        self.carried_to(to, &self.keys, visible)
    }

    fn carried_to(&self, to: Destination, keys: &KeyTable, visible: &[Place]) -> Vec<(Place, u8)> {
        let elsewhere = matches!(to, Destination::External(_));
        let (route, revision) =
            model_routes::read(&self.store.snapshot(), keys, &ROUTE, to, visible);
        assert_eq!(route.name, ROUTE);
        assert_eq!(revision.is_some(), elsewhere && !route.carries.is_empty());
        let pair = |carry: &Carry| (carry.bound, carry.floor);
        route.carries.iter().map(pair).collect()
    }
}

#[test]
fn gate_reads_chosen_model_places() {
    let mut bench = Bench::new();
    let (a, b) = (world("a"), world("b"));
    let both = [a, b];
    let at_home = |bench: &Bench| bench.carried_to(Destination::Home, &bench.keys, &both);
    let mut whole = vec![(a, level::SEALED), (b, level::SEALED)];
    whole.sort();
    assert_eq!(at_home(&bench), whole);
    assert!(bench.carried(&both).is_empty(), "nothing set");
    let map = authored(&[(a, None), (b, Some(level::PUBLIC))]).unwrap();
    // A default that was accepted is no choice of the Owner's.
    let accepted = accept_default(
        &bench.store.snapshot(),
        &bench.keys,
        &KEY_MODEL_ROUTES,
        map.clone(),
    );
    bench.apply(accepted.unwrap());
    assert!(bench.carried(&both).is_empty());

    bench.set(map.clone());
    let mut chosen = vec![(a, level::PRIVATE), (b, level::PUBLIC)];
    chosen.sort();
    assert_eq!(bench.carried(&both), chosen);
    assert_eq!(
        at_home(&bench),
        whole,
        "what is set for elsewhere caps nothing at home"
    );
    let to = || Destination::External(target());
    let of_a_pack = key_table(Name::new("some.pack"));
    assert!(bench.carried_to(to(), &of_a_pack, &both).is_empty());
    assert!(bench.carried_to(to(), &KeyTable::empty(), &both).is_empty());
    let other = Endpoint {
        host: "other.example.test",
        ..endpoint()
    };
    let other = Destination::External(model_routes::target(&ROUTE, &other));
    assert!(bench.carried_to(other, &bench.keys, &both).is_empty());

    // A value that is not settled is none.
    use SlotStanding::{Conflict, Held, Pending, Unreadable};
    for standing in [Held, Pending, Conflict, Unreadable] {
        let row = ValueRow {
            key: KEY_MODEL_ROUTES,
            place: SettingPlace::Vault,
            value: RowValue::Set(map.clone()),
            standing,
        };
        let key = value_row_key(&KEY_MODEL_ROUTES, &SettingPlace::Vault);
        let at = store_place(&SettingPlace::Vault);
        bench.apply(Batch::new().put(Draft::of(key, KIND_VALUE, at, &row)));
        assert!(bench.carried(&both).is_empty(), "{standing:?}");
    }
}

/// Every part of an endpoint is in its fingerprint, and what is absent is not what is empty.
#[test]
fn a_target_is_one_exact_endpoint() {
    let changes: [fn(&mut Endpoint); 13] = [
        |_| (),
        |e| e.provider = "other",
        |e| e.filler = "other",
        |e| e.codec = "other",
        |e| e.scheme = "http",
        |e| e.host = "other",
        |e| e.port = 444,
        |e| e.base_path = "/v2",
        |e| e.account = None,
        |e| e.account = Some(""),
        |e| e.custody = None,
        |e| e.server = None,
        // The same letters, parted elsewhere.
        |e| (e.provider, e.filler) = ("providerf", "iller"),
    ];
    let mut targets = BTreeSet::from([model_routes::target(
        &Name::new("model.route.b"),
        &endpoint(),
    )]);
    for change in &changes {
        let mut endpoint = endpoint();
        change(&mut endpoint);
        targets.insert(model_routes::target(&ROUTE, &endpoint));
    }
    assert_eq!(targets.len(), changes.len() + 1);
}

#[test]
fn external_read_respects_visible_places() {
    let mut bench = Bench::new();
    let (a, b) = (world("a"), world("b"));
    let facet = |of: Place, label: &str| Place {
        facet: Axis::One(id(label)),
        ..of
    };
    let project = |of: Place, label: &str| Place {
        project: Axis::One(id(label)),
        ..of
    };
    bench.set(authored(&[(a, Some(level::SENSITIVE)), (b, Some(level::PUBLIC))]).unwrap());
    assert!(bench.carried(&[]).is_empty() && bench.carried(&[world("c")]).is_empty());
    let near = facet(a, "near");
    assert_eq!(
        bench.carried(&[near]),
        [(near, level::SENSITIVE)],
        "cut to what is seen"
    );
    let twice = bench.carried(&[b, near, b, facet(a, "far"), near]);
    assert!(twice.len() == 3 && twice.is_sorted());

    bench.set(authored(&[(near, None)]).unwrap());
    assert_eq!(
        bench.carried(&[a]),
        [(near, level::PRIVATE)],
        "and never wider than chosen"
    );
    assert!(bench.carried(&[facet(a, "far")]).is_empty());
    let crossing = project(a, "one");
    assert_eq!(
        bench.carried(&[crossing]),
        [(project(near, "one"), level::PRIVATE)]
    );
    bench.set(authored(&[(near, None), (crossing, Some(level::PRIVATE))]).unwrap());
    assert_eq!(
        bench.carried(&[project(near, "one")]).len(),
        1,
        "one place, said twice alike"
    );
}

#[test]
fn what_is_written_is_shown_first_and_what_cannot_hold_is_not_written() {
    let (a, near) = (
        world("a"),
        Place {
            facet: Axis::One(id("near")),
            ..world("a")
        },
    );
    for refused in [
        vec![(a, Some(4))],
        vec![(a, None), (a, None)],
        vec![(a, None), (near, Some(level::PUBLIC))],
        vec![(near, Some(level::RESTRICTED)), (a, None)],
    ] {
        assert!(authored(&refused).is_none(), "{refused:?}");
    }
    let preview = |on: &Value, route: &'static str, users: &[(Id, Name)]| {
        model_routes::preview(on, &Name::new(route), target(), &[(a, None)], users)
    };
    assert!(preview(&Value::Int(1), "model.route.alpha", &[]).is_none());
    for bad in ["alpha", "offer.alpha", "model.route", "model.other.alpha"] {
        assert!(preview(&empty(), bad, &[]).is_none(), "{bad}");
    }
    let users = [
        (id("one"), ROUTE),
        (id("two"), Name::new("model.clone.voice")),
    ];
    let (one, shared) = preview(&empty(), "model.route.alpha", &users).unwrap();
    assert_eq!(shared, [id("one")], "whom the change reaches");
    let (two, _) = preview(&one, "model.clone.voice", &[]).unwrap();
    assert!(preview(&two, "model.train.lora", &[]).is_some());
    let routes = two.as_map().unwrap();
    assert!(
        routes.len() == 2
            && routes["model.route.alpha"] == one.as_map().unwrap()["model.route.alpha"]
    );
}

/// One thing wrong anywhere in the map, and no route of it carries anything.
#[test]
fn a_map_that_is_not_well_formed_carries_nothing() {
    let mut bench = Bench::new();
    let a = world("a");
    let good = authored(&[(a, None)]).unwrap();
    let text = |text: &str| Value::Text(text.into());
    let hex = target().to_hex();
    let mut check = |label: &str, map: Value| {
        bench.set(map);
        assert!(bench.carried(&[a]).is_empty(), "{label}");
        bench.set(good.clone());
        assert_eq!(bench.carried(&[a]).len(), 1);
    };
    type Fields = std::collections::BTreeMap<String, Value>;
    let entry = |change: &dyn Fn(&mut Fields)| {
        let Value::Map(mut routes) = good.clone() else {
            unreachable!()
        };
        let Some(Value::Map(entry)) = routes.get_mut(ROUTE.as_str()) else {
            unreachable!()
        };
        change(entry);
        Value::Map(routes)
    };
    let bound = |change: &dyn Fn(&mut Fields)| {
        entry(&|entry| {
            let Some(Value::List(bounds)) = entry.get_mut("bounds") else {
                unreachable!()
            };
            let Value::Map(bound) = &mut bounds[0] else {
                unreachable!()
            };
            change(bound);
        })
    };
    let targets = [
        text(&hex.to_uppercase()),
        text(&hex[2..]),
        text(&format!("02{}", &hex[2..])),
        Value::Int(7),
    ];
    for target in targets {
        check(
            "a target",
            entry(&|e| drop(e.insert("target".into(), target.clone()))),
        );
    }
    check(
        "bounds that are no list",
        entry(&|e| drop(e.insert("bounds".into(), text("none")))),
    );
    check(
        "a field nobody knows",
        entry(&|e| drop(e.insert("extra".into(), Value::Int(1)))),
    );
    check(
        "the same in a bound",
        bound(&|b| drop(b.insert("extra".into(), Value::Int(1)))),
    );
    check("an axis missing", bound(&|b| drop(b.remove("project"))));
    check(
        "every world",
        bound(&|b| drop(b.insert("world".into(), text("*")))),
    );
    check(
        "an axis misspelt",
        bound(&|b| drop(b.insert("facet".into(), text("whole")))),
    );
    for floor in [
        Value::Int(-1),
        Value::Int(4),
        Value::Int(256),
        text("1"),
        Value::Absent,
    ] {
        check(
            "a floor",
            bound(&|b| drop(b.insert("floor".into(), floor.clone()))),
        );
    }
    check(
        "one place twice",
        entry(&|e| {
            let Some(Value::List(bounds)) = e.get_mut("bounds") else {
                unreachable!()
            };
            bounds.push(bounds[0].clone());
        }),
    );
    for name in ["Model.Route.A", "", "alpha", "model.route"] {
        let Value::Map(mut routes) = good.clone() else {
            unreachable!()
        };
        routes.insert(name.into(), routes[ROUTE.as_str()].clone());
        check("a route's name", Value::Map(routes));
    }
}
