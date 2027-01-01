//! Only the Owner's settled map for an exact external destination may narrow visible places.
use super::{Id, Ledger, Place, id, world};
use core_base::register::Name;
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_rows::scope::{
    Axis,
    level::{PRIVATE, PUBLIC, RESTRICTED, SEALED, SENSITIVE},
};
use core_rows::store::{Batch, Draft};
use core_setting::*;
use std::collections::BTreeSet;

const ROUTE: Name = Name::new("model.route.alpha");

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

fn authored(bounds: &[(Place, Option<u8>)]) -> Option<Value> {
    model_routes::preview(&empty(), &ROUTE, target(), bounds, &[]).map(|(map, _)| map)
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

type Bench = Ledger<KeyTable>;

impl Bench {
    fn new() -> Self {
        let mut bench = Self::open(key_table(core_pack::CORE), 0);
        bench.apply(first_commit(&bench.tables));
        bench
    }

    fn set(&mut self, map: Value) {
        let batch = set(
            &self.rows(),
            &self.tables,
            &KEY_MODEL_ROUTES,
            SettingPlace::Vault,
            map,
        );
        self.apply(batch.unwrap());
    }

    fn carried(&self, visible: &[Place]) -> Vec<(Place, u8)> {
        self.carried_to(Destination::External(target()), &self.tables, visible)
    }

    fn carried_to(&self, to: Destination, keys: &KeyTable, visible: &[Place]) -> Vec<(Place, u8)> {
        let elsewhere = matches!(to, Destination::External(_));
        let (route, revision) = model_routes::read(&self.rows(), keys, &ROUTE, to, visible);
        assert_eq!(route.name, ROUTE);
        assert_eq!(revision.is_some(), elsewhere && !route.carries.is_empty());

        route
            .carries
            .into_iter()
            .map(|c| (c.bound, c.floor))
            .collect()
    }
}

#[test]
fn gate_reads_chosen_model_places() {
    let mut bench = Bench::new();
    let (a, b) = (world("a"), world("b"));
    let both = [a, b];
    let at_home = |bench: &Bench| bench.carried_to(Destination::Home, &bench.tables, &both);

    let both_at = |left, right| {
        let mut expected = [(a, left), (b, right)];
        expected.sort();
        expected
    };
    assert_eq!(at_home(&bench), both_at(SEALED, SEALED));
    assert!(bench.carried(&both).is_empty(), "nothing set");
    let map = authored(&[(a, None), (b, Some(PUBLIC))]).unwrap();
    // A default that was accepted is no choice of the Owner's.
    let accepted = accept_default(&bench.rows(), &bench.tables, &KEY_MODEL_ROUTES, map.clone());
    bench.apply(accepted.unwrap());
    assert!(bench.carried(&both).is_empty());

    bench.set(map.clone());

    assert_eq!(bench.carried(&both), both_at(PRIVATE, PUBLIC));
    assert_eq!(at_home(&bench), both_at(SEALED, SEALED));
    for missing in [key_table(Name::new("some.pack")), KeyTable::empty()] {
        let to = Destination::External(target());
        assert!(bench.carried_to(to, &missing, &both).is_empty());
    }
    let other = Endpoint {
        host: "other.example.test",
        ..endpoint()
    };
    let other = Destination::External(model_routes::target(&ROUTE, &other));
    assert!(bench.carried_to(other, &bench.tables, &both).is_empty());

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

#[test]
fn work_vector_route_previews_and_reads_for_exact_external_target() {
    use core_memory::index::WORK_VECTOR;
    use core_scope::route::Carry;

    let mut bench = Bench::new();
    let a = world("permitted");
    let b = world("unlisted");
    let service = Endpoint {
        server: None,
        ..endpoint()
    };
    let target = model_routes::target(&WORK_VECTOR, &service);
    let other = model_routes::target(
        &WORK_VECTOR,
        &Endpoint {
            host: "other.example.test",
            ..service
        },
    );
    let (map, _) =
        model_routes::preview(&empty(), &WORK_VECTOR, target, &[(a, None)], &[]).unwrap();
    bench.set(map);

    let read = |id| {
        model_routes::read(
            &bench.rows(),
            &bench.tables,
            &WORK_VECTOR,
            Destination::External(id),
            &[a, b],
        )
    };
    let (route, rev) = read(target);
    assert!(rev.is_some());
    assert_eq!(
        route.carries,
        [Carry {
            bound: a,
            floor: PRIVATE
        }]
    );
    assert!(route.may_carry(&a, PRIVATE));
    assert!(!route.may_carry(&a, SENSITIVE));
    assert!(!route.may_carry(&b, PUBLIC));

    let (wrong, rev) = read(other);
    assert!(wrong.carries.is_empty());
    assert!(rev.is_none());
}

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

    let other = model_routes::target(&Name::new("model.route.b"), &endpoint());
    let mut targets = BTreeSet::from([other]);
    for (field, change) in changes.into_iter().enumerate() {
        let mut endpoint = endpoint();
        change(&mut endpoint);
        assert!(
            targets.insert(model_routes::target(&ROUTE, &endpoint)),
            "field {field}"
        );
    }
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
    bench.set(authored(&[(a, Some(SENSITIVE)), (b, Some(PUBLIC))]).unwrap());
    assert!(bench.carried(&[]).is_empty() && bench.carried(&[world("c")]).is_empty());

    let near = facet(a, "near");
    let far = facet(a, "far");
    assert_eq!(bench.carried(&[near]), [(near, SENSITIVE)]);
    let mut visible = [(b, PUBLIC), (near, SENSITIVE), (far, SENSITIVE)];
    visible.sort();
    assert_eq!(bench.carried(&[b, near, b, far, near]), visible);
    bench.set(authored(&[(near, None)]).unwrap());
    assert_eq!(bench.carried(&[a]), [(near, PRIVATE)]);
    assert!(bench.carried(&[far]).is_empty());
    let crossing = project(a, "one");
    let overlap = project(near, "one");
    assert_eq!(bench.carried(&[crossing]), [(overlap, PRIVATE)]);
    bench.set(authored(&[(near, None), (crossing, Some(PRIVATE))]).unwrap());
    assert_eq!(bench.carried(&[overlap]), [(overlap, PRIVATE)]);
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
        vec![(a, None), (near, Some(PUBLIC))],
        vec![(near, Some(RESTRICTED)), (a, None)],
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

#[test]
fn a_map_that_is_not_well_formed_carries_nothing() {
    use Value::{Absent, Int, List, Map, Text};
    let mut bench = Bench::new();
    let a = world("a");
    let good = authored(&[(a, None)]).unwrap();
    let name = ROUTE;
    let route = name.as_str();
    let routes = good.as_map().unwrap();
    let entry = routes[route].as_map().unwrap();
    let mut check = |label: &str, map: Value| {
        bench.set(map);
        assert!(bench.carried(&[a]).is_empty(), "{label}");
        bench.set(good.clone());
        assert_eq!(bench.carried(&[a]), [(a, PRIVATE)]);
    };
    for name in ["Model.Route.A", "", "alpha", "model.route"] {
        let mut broken = routes.clone();
        broken.insert(name.to_owned(), routes[route].clone());
        check(name, Map(broken));
    }

    let single = |fields| Map([(route.into(), Map(fields))].into());
    let hex = target().to_hex();
    let List(bounds) = &entry["bounds"] else {
        panic!("expected list of bounds")
    };
    let bound = bounds[0].clone();
    for (key, value) in [
        ("target", Text(hex.to_uppercase())),
        ("target", Text(hex[2..].into())),
        ("target", Text(format!("02{}", &hex[2..]))),
        ("target", Int(7)),
        ("bounds", Text("none".into())),
        ("bounds", List(vec![bound.clone(), bound.clone()])),
        ("extra", Int(1)),
    ] {
        let mut altered = entry.clone();
        altered.insert(key.into(), value);
        check(key, single(altered));
    }
    for (key, value) in [
        ("project", None),
        ("extra", Some(Int(1))),
        ("world", Some(Text("*".into()))),
        ("facet", Some(Text("whole".into()))),
        ("floor", Some(Int(-1))),
        ("floor", Some(Int(4))),
        ("floor", Some(Int(256))),
        ("floor", Some(Text("1".into()))),
        ("floor", Some(Absent)),
    ] {
        let mut altered = bound.as_map().unwrap().clone();
        altered.remove(key);
        if let Some(value) = value {
            altered.insert(key.into(), value);
        }
        let mut entry = entry.clone();
        entry.insert("bounds".into(), List(vec![Map(altered)]));
        check(key, single(entry));
    }
}
