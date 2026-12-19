//! Integration tests for `core_gate_read::model_routes`: canonical target fingerprints, Home vs
//! External route resolution, `InForce` provenance and standing checks, strict malformed-map and
//! overlap-conflict rejection, canonical authoring with default C and shared-route preview, and
//! real unrooted, folded and restarted store reads.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES, PURPOSE_TARGET};
use core_rows::act::{ActParts, FoldRule};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Change, Draft, Stamp, View};
use core_secret::FileKey;
use core_setting::{
    ACT_MOVE_MARK, ACT_SET, ActProofs, Actor, CompareRule, Doubt, KIND_VALUE, KeyDecl, KeyTable,
    Kin, MarkMove, OwnerGrant, ReadAt, RowValue, SetBy, SettingActPayload, SettingFold,
    SettingHanded, SettingPart, SettingPlace, SlotStanding, SlotWrite, Source, Value, ValueRow,
    accept_default, clear, first_commit, projection, set, store_place, value_in_force,
    value_row_key,
};
use core_store::{Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.model_routes");

fn id(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

fn route_name(text: &'static str) -> Name {
    Name::new(text)
}

fn key_table() -> KeyTable {
    let decl = KeyDecl::new(
        KEY_MODEL_ROUTES,
        Value::Map(BTreeMap::new()),
        Value::Map(BTreeMap::new()),
        CompareRule::NotComparable,
    )
    .risky();
    KeyTable::build([(core_pack::CORE, decl)]).expect("private key table builds")
}

fn stamp(at: u64, basis: &str) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(at),
        basis: id(basis),
        machine: id("machine-a"),
    }
}

fn apply(writer: &mut WriteHandle, at: u64, basis: &str, batch: Batch) {
    if batch.is_empty() {
        return;
    }
    writer
        .apply(Change::from_batch(batch, &stamp(at, basis)))
        .expect("batch applies");
}

fn sample_endpoint() -> Endpoint<'static> {
    Endpoint {
        provider: "provider-a",
        filler: "filler-a",
        codec: "codec-a",
        scheme: "https",
        host: "api.example.test",
        port: 443,
        base_path: "/v1",
        account: Some("acct-ref-1"),
        custody: Some("custody-ref-1"),
        server: Some(("srv-key-1", "srv-name-1", id("server-entry-1"))),
    }
}

fn bound_map(
    world: &str,
    facet: &str,
    relationship: &str,
    project: &str,
    floor: Option<Value>,
) -> Value {
    let mut map = BTreeMap::new();
    map.insert("world".to_string(), Value::Text(world.to_string()));
    map.insert("facet".to_string(), Value::Text(facet.to_string()));
    map.insert(
        "relationship".to_string(),
        Value::Text(relationship.to_string()),
    );
    map.insert("project".to_string(), Value::Text(project.to_string()));
    if let Some(value) = floor {
        map.insert("floor".to_string(), value);
    }
    Value::Map(map)
}

fn routes_map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn entry_map(target: Value, bounds: Value) -> Value {
    let mut map = BTreeMap::new();
    map.insert("target".to_string(), target);
    map.insert("bounds".to_string(), bounds);
    Value::Map(map)
}

fn check_target_fingerprint() {
    let alpha = route_name("model.route.alpha");
    let beta = route_name("model.route.beta");
    let base = sample_endpoint();
    let t0 = model_routes::target(&alpha, &base);
    assert_eq!(t0, model_routes::target(&alpha, &base));
    assert_eq!(t0.to_hex().len(), 66);
    assert!(Name::parse(PURPOSE_TARGET.as_str()).is_ok());

    assert_ne!(t0, model_routes::target(&beta, &base), "route binds target");
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                provider: "provider-b",
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                filler: "filler-b",
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                codec: "codec-b",
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                scheme: "http",
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                host: "sub.api.example.test",
                ..base
            }
        ),
        "no subdomain inheritance"
    );
    assert_ne!(
        t0,
        model_routes::target(&alpha, &Endpoint { port: 8443, ..base })
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                base_path: "/v2",
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                account: Some("acct-ref-2"),
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                custody: Some("custody-ref-2"),
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                server: Some(("srv-key-2", "srv-name-1", id("server-entry-1"))),
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                server: Some(("srv-key-1", "srv-name-2", id("server-entry-1"))),
                ..base
            }
        )
    );
    assert_ne!(
        t0,
        model_routes::target(
            &alpha,
            &Endpoint {
                server: Some(("srv-key-1", "srv-name-1", id("server-entry-2"))),
                ..base
            }
        )
    );

    // Explicit absence must never collide with Some("").
    let no_account = model_routes::target(
        &alpha,
        &Endpoint {
            account: None,
            ..base
        },
    );
    let empty_account = model_routes::target(
        &alpha,
        &Endpoint {
            account: Some(""),
            ..base
        },
    );
    assert_ne!(no_account, empty_account);

    let no_custody = model_routes::target(
        &alpha,
        &Endpoint {
            custody: None,
            ..base
        },
    );
    let empty_custody = model_routes::target(
        &alpha,
        &Endpoint {
            custody: Some(""),
            ..base
        },
    );
    assert_ne!(no_custody, empty_custody);

    let no_server = model_routes::target(
        &alpha,
        &Endpoint {
            server: None,
            ..base
        },
    );
    let empty_server = model_routes::target(
        &alpha,
        &Endpoint {
            server: Some(("", "", id("server-entry-1"))),
            ..base
        },
    );
    assert_ne!(no_server, empty_server);

    // Length framing prevents adjacent-field boundary collisions.
    let split_a = model_routes::target(
        &alpha,
        &Endpoint {
            provider: "ab",
            filler: "c",
            ..base
        },
    );
    let split_b = model_routes::target(
        &alpha,
        &Endpoint {
            provider: "a",
            filler: "bc",
            ..base
        },
    );
    assert_ne!(split_a, split_b);
}

fn check_home_destination() {
    let (store, mut writer) = Store::open_in_memory();
    let keys = key_table();
    apply(&mut writer, 1, "init", first_commit(&keys));

    let alpha = route_name("model.route.alpha");
    let w1 = id("world-1");
    let w2 = id("world-2");
    let p1 = Place {
        project: Axis::One(id("proj-1")),
        ..Place::whole_world(w1)
    };
    let p2 = Place {
        facet: Axis::One(id("facet-1")),
        ..Place::whole_world(w1)
    };

    // Home builds whole-world SEALED carries for just the proved visible worlds, even when
    // scope.model_routes is uninstalled or unset.
    let (home, rev) = model_routes::read(
        &store.snapshot(),
        &KeyTable::empty(),
        &alpha,
        Destination::Home,
        &[p1, p2],
    );
    assert_eq!(home.name, alpha);
    assert_eq!(rev, None);
    assert_eq!(home.carries.len(), 1);
    assert!(home.may_carry(&Place::whole_world(w1), level::SEALED));
    assert!(home.may_carry(&p1, level::SEALED));
    assert!(!home.may_carry(&Place::whole_world(w2), level::PUBLIC));

    // Empty visible slice carries nothing.
    let (empty_home, empty_rev) =
        model_routes::read(&store.snapshot(), &keys, &alpha, Destination::Home, &[]);
    assert!(empty_home.carries.is_empty());
    assert_eq!(empty_rev, None);

    // A stricter external entry for the same route name never caps Home.
    let t = model_routes::target(&alpha, &sample_endpoint());
    let (authored, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t,
        &[(Place::whole_world(w1), Some(level::PUBLIC))],
        &[],
    )
    .expect("valid external selection");
    let batch = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        authored,
    )
    .expect("set succeeds");
    apply(&mut writer, 2, "set-external", batch);

    let (home_after, rev_after) =
        model_routes::read(&store.snapshot(), &keys, &alpha, Destination::Home, &[p1]);
    assert!(home_after.may_carry(&Place::whole_world(w1), level::SEALED));
    assert_eq!(rev_after, None);
}

fn check_unrooted_provenance_and_standing() {
    let (store, mut writer) = Store::open_in_memory();
    let keys = key_table();
    apply(&mut writer, 1, "init", first_commit(&keys));

    let alpha = route_name("model.route.alpha");
    let beta = route_name("model.route.beta");
    let t_alpha = model_routes::target(&alpha, &sample_endpoint());
    let t_other = model_routes::target(
        &alpha,
        &Endpoint {
            host: "alt.example.test",
            ..sample_endpoint()
        },
    );
    let w1 = id("world-a");
    let w2 = id("world-b");
    let p_w1 = Place::whole_world(w1);
    let p_w2 = Place::whole_world(w2);
    let p_sub = Place {
        project: Axis::One(id("proj-a")),
        ..p_w1
    };

    // Uninstalled key => no external carries.
    let (r, rev) = model_routes::read(
        &store.snapshot(),
        &KeyTable::empty(),
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert_eq!(r.name, alpha);
    assert!(r.carries.is_empty());
    assert_eq!(rev, None);

    // Accepted non-empty default MUST NOT authorize external carries (Source::Default).
    let (default_map, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w1, None)],
        &[],
    )
    .expect("valid preview");
    let acc = accept_default(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        default_map.clone(),
    )
    .expect("accept_default succeeds");
    apply(&mut writer, 2, "accept-default", acc);

    let in_force = value_in_force(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        &ReadAt::vault(),
    )
    .expect("value_in_force reads accepted default");
    assert_eq!(in_force.source, Source::Default);
    assert_eq!(in_force.standing, SlotStanding::Settled);
    assert_eq!(in_force.value, default_map);

    let (from_default, rev_default) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(from_default.carries.is_empty());
    assert_eq!(rev_default, None);

    // Actual settled Vault row authorizes external carries with stable revision evidence.
    let (authored, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w2, Some(level::PUBLIC)), (p_sub, None)],
        &[],
    )
    .expect("valid preview");
    let set_batch = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        authored.clone(),
    )
    .expect("set succeeds");
    apply(&mut writer, 3, "set-v1", set_batch);

    let snap1 = store.snapshot();
    let (r1, rev1) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1, p_w2],
    );
    let (r1_again, rev1_again) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1, p_w2],
    );
    assert_eq!(r1, r1_again);
    assert!(rev1.is_some());
    assert_eq!(rev1, rev1_again);

    // A pack-owned key declaration of scope.model_routes MUST NOT authorize external carries.
    let pack_decl = KeyDecl::new(
        KEY_MODEL_ROUTES,
        Value::Map(BTreeMap::new()),
        Value::Map(BTreeMap::new()),
        CompareRule::NotComparable,
    )
    .risky();
    let pack_keys =
        KeyTable::build([(Name::new("pack.external"), pack_decl)]).expect("pack key table builds");
    let (from_pack, rev_pack) = model_routes::read(
        &snap1,
        &pack_keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1, p_w2],
    );
    assert!(from_pack.carries.is_empty());
    assert_eq!(rev_pack, None);

    // Default C (omitted floor) => PRIVATE on p_sub; explicit PUBLIC on p_w2.
    assert!(r1.may_carry(&p_sub, level::PUBLIC));
    assert!(r1.may_carry(&p_sub, level::PRIVATE));
    assert!(!r1.may_carry(&p_sub, level::SENSITIVE));
    assert!(!r1.may_carry(&p_sub, level::SEALED));
    assert!(!r1.may_carry(&p_w1, level::PUBLIC));
    assert!(r1.may_carry(&p_w2, level::PUBLIC));
    assert!(!r1.may_carry(&p_w2, level::PRIVATE));

    // Another host with the same route name gets nothing, not C.
    let (wrong_target, wrong_rev) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_other),
        &[p_w1],
    );
    assert!(wrong_target.carries.is_empty());
    assert_eq!(wrong_rev, None);

    // Unselected route name gets nothing.
    let (missing_route, missing_rev) = model_routes::read(
        &snap1,
        &keys,
        &beta,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(missing_route.carries.is_empty());
    assert_eq!(missing_rev, None);

    // Updating to a new revision changes the revision evidence and supports explicit SEALED.
    let (sealed_map, _) = model_routes::preview(
        &authored,
        &alpha,
        t_alpha,
        &[(p_w1, Some(level::SEALED))],
        &[],
    )
    .expect("valid sealed preview");
    let set_batch2 = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        sealed_map,
    )
    .expect("set v2 succeeds");
    apply(&mut writer, 4, "set-v2", set_batch2);

    let (r2, rev2) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(r2.may_carry(&p_w1, level::SEALED));
    assert!(rev2.is_some());
    assert_ne!(rev2, rev1);

    // Empty bounds carry nothing, while leaving sibling routes intact.
    let (with_beta, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &beta,
        model_routes::target(&beta, &sample_endpoint()),
        &[(p_w2, Some(level::RESTRICTED))],
        &[],
    )
    .expect("beta preview");
    let (empty_alpha, _) =
        model_routes::preview(&with_beta, &alpha, t_alpha, &[], &[]).expect("empty bounds valid");
    let set_empty = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        empty_alpha,
    )
    .expect("set empty bounds");
    apply(&mut writer, 5, "set-empty-bounds", set_empty);

    let (r_empty, rev_empty) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(r_empty.carries.is_empty());
    assert!(!r_empty.may_carry(&p_w1, level::PUBLIC));
    assert_eq!(rev_empty, None);

    let (r_beta, rev_beta) = model_routes::read(
        &store.snapshot(),
        &keys,
        &beta,
        Destination::External(model_routes::target(&beta, &sample_endpoint())),
        &[p_w2],
    );
    assert!(r_beta.may_carry(&p_w2, level::RESTRICTED));
    assert!(!r_beta.may_carry(&p_w2, level::SEALED));
    assert!(rev_beta.is_some());

    // Non-settled standings (Held, Pending, Conflict, Unreadable) and corrupt bytes => no carries.
    let rk = value_row_key(&KEY_MODEL_ROUTES, &SettingPlace::Vault);
    let vp = store_place(&SettingPlace::Vault);
    for (idx, standing) in [
        SlotStanding::Held,
        SlotStanding::Pending,
        SlotStanding::Conflict,
        SlotStanding::Unreadable,
    ]
    .into_iter()
    .enumerate()
    {
        let body = ValueRow {
            key: KEY_MODEL_ROUTES,
            place: SettingPlace::Vault,
            value: RowValue::Set(authored.clone()),
            standing,
        };
        let batch = Batch::new().put(Draft::of(rk.clone(), KIND_VALUE, vp, &body));
        apply(&mut writer, 10 + idx as u64, "non-settled", batch);
        let (got, rev_got) = model_routes::read(
            &store.snapshot(),
            &keys,
            &alpha,
            Destination::External(t_alpha),
            &[p_w1],
        );
        assert!(
            got.carries.is_empty(),
            "standing {standing:?} must not carry"
        );
        assert_eq!(rev_got, None);
    }

    let corrupt = Batch::new().put(Draft::new(rk, KIND_VALUE, vp, b"not-postcard-row".to_vec()));
    apply(&mut writer, 20, "corrupt", corrupt);
    let (got_corrupt, rev_corrupt) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(got_corrupt.carries.is_empty());
    assert_eq!(rev_corrupt, None);

    // Restore valid settled row, then clear (withdrawal) => no carries even with accepted default.
    let restore = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        authored,
    )
    .expect("restore valid row");
    apply(&mut writer, 21, "restore", restore);
    assert!(
        model_routes::read(
            &store.snapshot(),
            &keys,
            &alpha,
            Destination::External(t_alpha),
            &[p_w1],
        )
        .1
        .is_some()
    );

    let cleared = clear(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
    )
    .expect("clear");
    apply(&mut writer, 22, "clear", cleared);
    let (after_clear, rev_clear) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(after_clear.carries.is_empty());
    assert_eq!(rev_clear, None);
}

fn check_preview_and_authoring() {
    let alpha = route_name("model.route.alpha");
    let beta = route_name("model.route.beta");
    let t_alpha = model_routes::target(&alpha, &sample_endpoint());
    let t_beta = model_routes::target(&beta, &sample_endpoint());

    let w1 = id("world-one");
    let w2 = id("world-two");
    let mut places = vec![
        Place::whole_world(w1),
        Place::whole_world(w2),
        Place {
            project: Axis::One(id("p-only")),
            ..Place::whole_world(id("world-three"))
        },
    ];
    places.sort();
    let unsorted = vec![
        (places[2], Some(level::SENSITIVE)),
        (places[0], None),
        (places[1], Some(level::PUBLIC)),
    ];

    let users = vec![
        (id("alice"), alpha.clone()),
        (id("bob"), beta.clone()),
        (id("carol"), alpha.clone()),
        (id("alice"), alpha.clone()),
    ];
    let (proposed, shared) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &unsorted,
        &users,
    )
    .expect("valid preview");

    let shared_set: BTreeSet<Id> = shared.into_iter().collect();
    assert_eq!(shared_set, BTreeSet::from([id("alice"), id("carol")]));

    // Check canonical Place ordering and omitted vs explicit floor fields.
    let map = proposed.as_map().expect("top-level map");
    let entry = map
        .get(alpha.as_str())
        .and_then(Value::as_map)
        .expect("route entry");
    assert_eq!(entry.get("target"), Some(&Value::Text(t_alpha.to_hex())));
    let encoded_bounds = entry
        .get("bounds")
        .and_then(Value::as_list)
        .expect("bounds list");
    assert_eq!(encoded_bounds.len(), 3);
    assert_eq!(
        encoded_bounds[0].as_map().and_then(|m| m.get("world")),
        Some(&Value::Text(places[0].world.to_hex()))
    );
    assert_eq!(
        encoded_bounds[0].as_map().and_then(|m| m.get("floor")),
        None,
        "omitted floor writes no floor field"
    );
    let (explicit_private, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(places[0], Some(level::PRIVATE))],
        &[],
    )
    .expect("explicit private preview");
    let explicit_floor = explicit_private
        .as_map()
        .and_then(|m| m.get(alpha.as_str()))
        .and_then(Value::as_map)
        .and_then(|m| m.get("bounds"))
        .and_then(Value::as_list)
        .and_then(|l| l.first())
        .and_then(Value::as_map)
        .and_then(|m| m.get("floor"));
    assert_eq!(explicit_floor, Some(&Value::Int(i64::from(level::PRIVATE))));
    assert_eq!(
        encoded_bounds[1].as_map().and_then(|m| m.get("world")),
        Some(&Value::Text(places[1].world.to_hex()))
    );
    assert_eq!(
        encoded_bounds[1].as_map().and_then(|m| m.get("floor")),
        Some(&Value::Int(i64::from(level::PUBLIC)))
    );
    assert_eq!(
        encoded_bounds[2].as_map().and_then(|m| m.get("world")),
        Some(&Value::Text(places[2].world.to_hex()))
    );
    assert_eq!(
        encoded_bounds[2].as_map().and_then(|m| m.get("floor")),
        Some(&Value::Int(i64::from(level::SENSITIVE)))
    );

    // Adding a second route preserves the first; replacing the first replaces its whole bounds.
    let (with_two, shared_beta) = model_routes::preview(
        &proposed,
        &beta,
        t_beta,
        &[(Place::whole_world(w1), Some(level::RESTRICTED))],
        &users,
    )
    .expect("add beta");
    assert_eq!(shared_beta, vec![id("bob")]);

    let sub = Place {
        facet: Axis::One(id("facet-narrow")),
        ..places[0]
    };
    let (replaced, _) = model_routes::preview(
        &with_two,
        &alpha,
        t_alpha,
        &[(sub, Some(level::PUBLIC))],
        &users,
    )
    .expect("replace alpha");
    assert_eq!(
        replaced.as_map().and_then(|m| m.get(beta.as_str())),
        with_two.as_map().and_then(|m| m.get(beta.as_str()))
    );
    let alpha_bounds = replaced
        .as_map()
        .and_then(|m| m.get(alpha.as_str()))
        .and_then(Value::as_map)
        .and_then(|m| m.get("bounds"))
        .and_then(Value::as_list)
        .expect("replaced alpha bounds");
    assert_eq!(alpha_bounds.len(), 1);

    // Disjoint bounds in the same world (even with different floors) and distinct overlapping
    // bounds with the same effective floor are accepted; conflicting overlapping floors and
    // duplicate places are rejected.
    let facet_bound = Place {
        facet: Axis::One(id("f-overlap")),
        ..Place::whole_world(w1)
    };
    let proj_bound = Place {
        project: Axis::One(id("p-overlap")),
        ..Place::whole_world(w1)
    };
    let proj_other = Place {
        project: Axis::One(id("p-disjoint")),
        ..Place::whole_world(w1)
    };
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[(proj_bound, None), (proj_other, Some(level::PUBLIC))],
            &[],
        )
        .is_some()
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[(facet_bound, None), (proj_bound, Some(level::PRIVATE))],
            &[],
        )
        .is_some(),
        "crossing axes with equal effective floor have no conflict"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[(Place::whole_world(w1), None), (proj_bound, None)],
            &[],
        )
        .is_some(),
        "nested distinct places with equal effective floor have no conflict"
    );

    // Invalid preview inputs are rejected.
    assert!(
        model_routes::preview(&Value::Int(1), &alpha, t_alpha, &[], &[]).is_none(),
        "malformed current"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[(Place::whole_world(w1), Some(4))],
            &[],
        )
        .is_none(),
        "out-of-domain band"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[
                (Place::whole_world(w1), None),
                (Place::whole_world(w1), None)
            ],
            &[],
        )
        .is_none(),
        "duplicate place"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[
                (Place::whole_world(w1), Some(level::RESTRICTED)),
                (sub, Some(level::PUBLIC))
            ],
            &[],
        )
        .is_none(),
        "broader higher overlapping narrower lower"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[
                (Place::whole_world(w1), None),
                (sub, Some(level::RESTRICTED))
            ],
            &[],
        )
        .is_none(),
        "broader lower overlapping narrower higher"
    );
    assert!(
        model_routes::preview(
            &Value::Map(BTreeMap::new()),
            &alpha,
            t_alpha,
            &[(facet_bound, Some(level::PUBLIC)), (proj_bound, None)],
            &[],
        )
        .is_none(),
        "crossing axes with conflicting floors"
    );

    // No fixed entry count: many routes coexist cleanly.
    let mut many = Value::Map(BTreeMap::new());
    for i in 0..12 {
        let name = Name::parse(&format!("model.route.many-{i}")).expect("valid route name");
        let t = model_routes::target(&name, &sample_endpoint());
        let w = id(&format!("many-world-{i}"));
        let (next, _) =
            model_routes::preview(&many, &name, t, &[(Place::whole_world(w), None)], &[])
                .expect("many preview");
        many = next;
    }
    assert_eq!(many.as_map().expect("map").len(), 12);

    // Clone and train derived route names are accepted; bare/other spellings are rejected.
    let clone_route = route_name("model.clone.voice-service");
    let train_route = route_name("model.train.lora-service");
    let t_clone = model_routes::target(&clone_route, &sample_endpoint());
    let t_train = model_routes::target(&train_route, &sample_endpoint());
    let (with_clone, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &clone_route,
        t_clone,
        &[(Place::whole_world(id("world-derived")), None)],
        &[],
    )
    .expect("model.clone.<service> accepted");
    assert!(
        model_routes::preview(
            &with_clone,
            &train_route,
            t_train,
            &[(Place::whole_world(id("world-derived")), Some(level::PUBLIC))],
            &[],
        )
        .is_some(),
        "model.train.<service> accepted"
    );
    for bad in ["alpha", "offer.alpha", "model.route", "model.other.alpha"] {
        let bad_name = route_name(bad);
        assert!(
            model_routes::preview(
                &Value::Map(BTreeMap::new()),
                &bad_name,
                t_alpha,
                &[(Place::whole_world(id("world-derived")), None)],
                &[],
            )
            .is_none(),
            "non-derived route name rejected by preview: {bad}"
        );
    }
}

fn check_malformed_maps_rejected() {
    let (store, mut writer) = Store::open_in_memory();
    let keys = key_table();
    apply(&mut writer, 1, "init", first_commit(&keys));

    let alpha = route_name("model.route.alpha");
    let t_alpha = model_routes::target(&alpha, &sample_endpoint());
    let w = id("world-malformed");
    let w_hex = w.to_hex();
    let t_hex = t_alpha.to_hex();
    let f_hex = id("facet-m").to_hex();
    let p_hex = id("proj-m").to_hex();
    let valid_bound = bound_map(&w_hex, "*", "*", "*", None);
    let valid_entry = entry_map(
        Value::Text(t_hex.clone()),
        Value::List(vec![valid_bound.clone()]),
    );

    let mut extra_entry = valid_entry.as_map().expect("map").clone();
    extra_entry.insert("extra".to_string(), Value::Bool(true));

    let mut extra_bound = valid_bound.as_map().expect("map").clone();
    extra_bound.insert("unknown".to_string(), Value::Int(1));

    let mut missing_axis = valid_bound.as_map().expect("map").clone();
    missing_axis.remove("project");

    let bad_rule_hex = format!("02{}", &t_hex[2..]);
    let zero_rule_hex = format!("00{}", &t_hex[2..]);

    let malformed_cases: Vec<(&str, Value)> = vec![
        (
            "invalid route key name",
            routes_map(vec![("Model.Route.A", valid_entry.clone())]),
        ),
        (
            "empty route key",
            routes_map(vec![("", valid_entry.clone())]),
        ),
        (
            "entry not map",
            routes_map(vec![(alpha.as_str(), Value::List(vec![]))]),
        ),
        (
            "entry unknown field",
            routes_map(vec![(alpha.as_str(), Value::Map(extra_entry))]),
        ),
        (
            "target uppercase hex",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.to_uppercase()),
                    Value::List(vec![valid_bound.clone()]),
                ),
            )]),
        ),
        (
            "target 64 hex",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex[2..].to_string()),
                    Value::List(vec![valid_bound.clone()]),
                ),
            )]),
        ),
        (
            "target bad rule version",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(bad_rule_hex),
                    Value::List(vec![valid_bound.clone()]),
                ),
            )]),
        ),
        (
            "target zero rule version",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(zero_rule_hex),
                    Value::List(vec![valid_bound.clone()]),
                ),
            )]),
        ),
        (
            "target wrong type",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(Value::Int(7), Value::List(vec![valid_bound.clone()])),
            )]),
        ),
        (
            "bounds wrong type",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(Value::Text(t_hex.clone()), Value::Text("none".into())),
            )]),
        ),
        (
            "bound unknown field",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![Value::Map(extra_bound)]),
                ),
            )]),
        ),
        (
            "bound missing axis",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![Value::Map(missing_axis)]),
                ),
            )]),
        ),
        (
            "wildcard world",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map("*", "*", "*", "*", None)]),
                ),
            )]),
        ),
        (
            "uppercase world hex",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(&w_hex.to_uppercase(), "*", "*", "*", None)]),
                ),
            )]),
        ),
        (
            "bad axis spelling",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(&w_hex, "whole", "*", "*", None)]),
                ),
            )]),
        ),
        (
            "floor negative wrap",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(&w_hex, "*", "*", "*", Some(Value::Int(-1)))]),
                ),
            )]),
        ),
        (
            "floor 256 wrap",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(
                        &w_hex,
                        "*",
                        "*",
                        "*",
                        Some(Value::Int(256)),
                    )]),
                ),
            )]),
        ),
        (
            "floor out of domain 4",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(&w_hex, "*", "*", "*", Some(Value::Int(4)))]),
                ),
            )]),
        ),
        (
            "floor out of domain 254",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(
                        &w_hex,
                        "*",
                        "*",
                        "*",
                        Some(Value::Int(254)),
                    )]),
                ),
            )]),
        ),
        (
            "floor wrong type absent",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(&w_hex, "*", "*", "*", Some(Value::Absent))]),
                ),
            )]),
        ),
        (
            "floor wrong type text",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![bound_map(
                        &w_hex,
                        "*",
                        "*",
                        "*",
                        Some(Value::Text("1".into())),
                    )]),
                ),
            )]),
        ),
        (
            "duplicate decoded place",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![
                        bound_map(&w_hex, "*", "*", "*", None),
                        bound_map(
                            &w_hex,
                            "*",
                            "*",
                            "*",
                            Some(Value::Int(i64::from(level::PRIVATE))),
                        ),
                    ]),
                ),
            )]),
        ),
        (
            "overlapping broader high and narrower low",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![
                        bound_map(
                            &w_hex,
                            "*",
                            "*",
                            "*",
                            Some(Value::Int(i64::from(level::RESTRICTED))),
                        ),
                        bound_map(
                            &w_hex,
                            "*",
                            "*",
                            &p_hex,
                            Some(Value::Int(i64::from(level::PRIVATE))),
                        ),
                    ]),
                ),
            )]),
        ),
        (
            "overlapping crossing axes conflicting floors",
            routes_map(vec![(
                alpha.as_str(),
                entry_map(
                    Value::Text(t_hex.clone()),
                    Value::List(vec![
                        bound_map(
                            &w_hex,
                            &f_hex,
                            "*",
                            "*",
                            Some(Value::Int(i64::from(level::PUBLIC))),
                        ),
                        bound_map(&w_hex, "*", "*", &p_hex, None),
                    ]),
                ),
            )]),
        ),
        (
            "non-derived bare route key",
            routes_map(vec![
                (alpha.as_str(), valid_entry.clone()),
                ("alpha", valid_entry.clone()),
            ]),
        ),
        (
            "non-derived offer prefix route key",
            routes_map(vec![
                (alpha.as_str(), valid_entry.clone()),
                ("offer.alpha", valid_entry.clone()),
            ]),
        ),
        (
            "incomplete model.route key without offer segment",
            routes_map(vec![
                (alpha.as_str(), valid_entry.clone()),
                ("model.route", valid_entry.clone()),
            ]),
        ),
        (
            "malformed sibling entry invalidates whole map",
            routes_map(vec![
                (alpha.as_str(), valid_entry),
                (
                    "model.route.broken",
                    entry_map(Value::Text("bad".into()), Value::List(vec![])),
                ),
            ]),
        ),
    ];

    for (idx, (label, bad_map)) in malformed_cases.into_iter().enumerate() {
        let batch = set(
            &store.snapshot(),
            &keys,
            &KEY_MODEL_ROUTES,
            SettingPlace::Vault,
            bad_map,
        )
        .expect("setting type-checks Value::Map");
        apply(&mut writer, 100 + idx as u64, label, batch);
        let (got, rev) = model_routes::read(
            &store.snapshot(),
            &keys,
            &alpha,
            Destination::External(t_alpha),
            &[Place::whole_world(w)],
        );
        assert!(
            got.carries.is_empty(),
            "malformed case must carry nothing: {label}"
        );
        assert_eq!(rev, None, "malformed case must give no revision: {label}");
    }
}

fn make_act(id_label: &str, kind: Name, signer: Id, seq: u64, payload: Vec<u8>) -> ActParts {
    ActParts {
        id: id(id_label),
        vault: None,
        kind,
        signer,
        seq,
        parents: Vec::new(),
        at: Moment(seq * 10),
        payload,
    }
}

fn check_folded_slot_reads_and_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file_key = Arc::new(FileKey::generate());
    let format_stamp = "test-model-routes-v1";
    let keys = key_table();
    let alpha = route_name("model.route.alpha");
    let t_alpha = model_routes::target(&alpha, &sample_endpoint());
    let w1 = id("world-folded-1");
    let w2 = id("world-folded-2");
    let p_w1 = Place::whole_world(w1);
    let p_w2 = Place::whole_world(w2);
    let owner = id("owner");
    let member = id("member");

    let (map_w1, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w1, None)],
        &[],
    )
    .expect("map_w1");
    let (map_w2, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w2, Some(level::SENSITIVE))],
        &[],
    )
    .expect("map_w2");

    let mut part = SettingPart::new();
    let empty_ancestors = BTreeSet::new();
    let empty_rows = BTreeMap::new();
    let proofs_for = |who: Id| ActProofs {
        decider: Some(Actor::Person(who)),
        power_live: true,
        doubt: Doubt::None,
        kin: Kin::default(),
    };

    let (store, mut writer) =
        Store::open(dir.path(), Arc::clone(&file_key), format_stamp).expect("open store");
    apply(&mut writer, 1, "init", first_commit(&keys));

    // 1. Ordinary non-Owner cannot write risky scope.model_routes (proposal only).
    let p_member = proofs_for(member);
    let act_non_owner = make_act(
        "act-non-owner",
        ACT_SET,
        member,
        1,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                KEY_MODEL_ROUTES,
                SettingPlace::Vault,
                &map_w1,
                vec![],
            )],
        }
        .encode(),
    );
    let wrong_grant = OwnerGrant {
        grant: id("grant-other-key"),
        keys: vec![Name::new("scope.other_key")],
    };
    SettingFold
        .fold_act(
            &mut part,
            &act_non_owner,
            &SettingHanded {
                keys: &keys,
                proofs: &p_member,
                signer_is_owner: false,
                owner_grants: &[wrong_grant],
                ancestors: &empty_ancestors,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold non-owner proposal");
    apply(
        &mut writer,
        2,
        "proj-1",
        projection(&store.snapshot(), &part, &keys),
    );
    let (r, rev) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(r.carries.is_empty());
    assert_eq!(rev, None);

    // 2. Owner grant explicitly naming scope.model_routes settles the write.
    let live_grant = OwnerGrant {
        grant: id("grant-model-routes"),
        keys: vec![KEY_MODEL_ROUTES],
    };
    let act_granted = make_act(
        "act-granted",
        ACT_SET,
        member,
        2,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                KEY_MODEL_ROUTES,
                SettingPlace::Vault,
                &map_w1,
                vec![act_non_owner.id],
            )],
        }
        .encode(),
    );
    SettingFold
        .fold_act(
            &mut part,
            &act_granted,
            &SettingHanded {
                keys: &keys,
                proofs: &p_member,
                signer_is_owner: false,
                owner_grants: &[live_grant],
                ancestors: &empty_ancestors,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold granted write");
    apply(
        &mut writer,
        3,
        "proj-2",
        projection(&store.snapshot(), &part, &keys),
    );
    let (r_grant, rev_grant) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(r_grant.may_carry(&p_w1, level::PRIVATE));
    assert!(!r_grant.may_carry(&p_w1, level::SENSITIVE));
    assert!(rev_grant.is_some());

    // 3. Concurrent disagreement (two settled writes not seeing each other) => Conflict => no carries.
    let p_owner = proofs_for(owner);
    let act_conflict = make_act(
        "act-conflict",
        ACT_SET,
        owner,
        3,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                KEY_MODEL_ROUTES,
                SettingPlace::Vault,
                &map_w2,
                vec![],
            )],
        }
        .encode(),
    );
    SettingFold
        .fold_act(
            &mut part,
            &act_conflict,
            &SettingHanded {
                keys: &keys,
                proofs: &p_owner,
                signer_is_owner: true,
                owner_grants: &[],
                ancestors: &empty_ancestors,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold concurrent conflict");
    apply(
        &mut writer,
        4,
        "proj-3",
        projection(&store.snapshot(), &part, &keys),
    );
    let (r_conflict, rev_conflict) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1, p_w2],
    );
    assert!(r_conflict.carries.is_empty());
    assert_eq!(rev_conflict, None);

    // 4. Owner moves mark to SetBy::Normal; ordinary non-Owner then resolves and settles.
    let act_move = make_act(
        "act-move-normal",
        ACT_MOVE_MARK,
        owner,
        4,
        MarkMove {
            key: KEY_MODEL_ROUTES,
            to: SetBy::Normal,
        }
        .encode(),
    );
    SettingFold
        .fold_act(
            &mut part,
            &act_move,
            &SettingHanded {
                keys: &keys,
                proofs: &p_owner,
                signer_is_owner: true,
                owner_grants: &[],
                ancestors: &empty_ancestors,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold mark move to normal");

    let ancestors_with_move = BTreeSet::from([act_move.id]);
    let act_normal_write = make_act(
        "act-normal-write",
        ACT_SET,
        member,
        5,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                KEY_MODEL_ROUTES,
                SettingPlace::Vault,
                &map_w2,
                vec![act_granted.id, act_conflict.id],
            )],
        }
        .encode(),
    );
    SettingFold
        .fold_act(
            &mut part,
            &act_normal_write,
            &SettingHanded {
                keys: &keys,
                proofs: &p_member,
                signer_is_owner: false,
                owner_grants: &[],
                ancestors: &ancestors_with_move,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold normal write after mark move");
    apply(
        &mut writer,
        5,
        "proj-4",
        projection(&store.snapshot(), &part, &keys),
    );
    let (r_before_restart, rev_before_restart) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w2],
    );
    assert!(r_before_restart.may_carry(&p_w2, level::SENSITIVE));
    assert!(!r_before_restart.may_carry(&p_w2, level::RESTRICTED));
    assert!(rev_before_restart.is_some());
    assert_ne!(rev_before_restart, rev_grant);

    // 5. Restart store from disk: settled selection and revision evidence persist identically.
    drop(writer);
    drop(store);
    let (reopened, mut reopened_writer) =
        Store::open(dir.path(), Arc::clone(&file_key), format_stamp).expect("reopen store");
    let (r_after_restart, rev_after_restart) = model_routes::read(
        &reopened.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w2],
    );
    assert_eq!(r_after_restart, r_before_restart);
    assert_eq!(rev_after_restart, rev_before_restart);

    // 6. Folded withdrawal (clear) persists across restart and leaves no external carries.
    let act_clear = make_act(
        "act-clear",
        ACT_SET,
        owner,
        6,
        SettingActPayload {
            writes: vec![SlotWrite::clear(
                KEY_MODEL_ROUTES,
                SettingPlace::Vault,
                vec![act_normal_write.id],
            )],
        }
        .encode(),
    );
    SettingFold
        .fold_act(
            &mut part,
            &act_clear,
            &SettingHanded {
                keys: &keys,
                proofs: &p_owner,
                signer_is_owner: true,
                owner_grants: &[],
                ancestors: &ancestors_with_move,
                rows: &empty_rows,
                rootings_batch: false,
            },
        )
        .expect("fold clear");
    apply(
        &mut reopened_writer,
        6,
        "proj-clear",
        projection(&reopened.snapshot(), &part, &keys),
    );
    drop(reopened_writer);
    drop(reopened);

    let (reopened_after_clear, _w) =
        Store::open(dir.path(), file_key, format_stamp).expect("reopen after clear");
    let (r_cleared, rev_cleared) = model_routes::read(
        &reopened_after_clear.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w2],
    );
    assert!(r_cleared.carries.is_empty());
    assert_eq!(rev_cleared, None);
}

#[test]
fn gate_reads_chosen_model_places() {
    check_target_fingerprint();
    check_home_destination();
    check_unrooted_provenance_and_standing();
    check_preview_and_authoring();
    check_malformed_maps_rejected();
    check_folded_slot_reads_and_restart();
}

#[test]
fn external_read_respects_visible_places() {
    let (store, mut writer) = Store::open_in_memory();
    let keys = key_table();
    apply(&mut writer, 1, "init", first_commit(&keys));

    let alpha = route_name("model.route.alpha");
    let t_alpha = model_routes::target(&alpha, &sample_endpoint());

    let w1 = id("vis-world-1");
    let w2 = id("vis-world-2");
    let w3 = id("vis-world-3");
    let p_w1 = Place::whole_world(w1);
    let p_w2 = Place::whole_world(w2);
    let p_w3 = Place::whole_world(w3);

    let f1 = id("vis-facet-1");
    let f2 = id("vis-facet-2");
    let r1 = id("vis-rel-1");
    let r2 = id("vis-rel-2");
    let pr1 = id("vis-proj-1");
    let pr2 = id("vis-proj-2");

    let p_w1_f1 = Place {
        facet: Axis::One(f1),
        ..p_w1
    };
    let p_w1_f2 = Place {
        facet: Axis::One(f2),
        ..p_w1
    };
    let p_w1_pr1 = Place {
        project: Axis::One(pr1),
        ..p_w1
    };
    let p_w1_f1_pr1 = Place {
        facet: Axis::One(f1),
        project: Axis::One(pr1),
        ..p_w1
    };
    let p_w1_r1_pr1 = Place {
        relationship: Axis::One(r1),
        project: Axis::One(pr1),
        ..p_w1
    };
    let p_w1_f1_r1_pr1 = Place {
        facet: Axis::One(f1),
        relationship: Axis::One(r1),
        project: Axis::One(pr1),
        ..p_w1
    };
    let p_w1_f1_r2_pr1 = Place {
        facet: Axis::One(f1),
        relationship: Axis::One(r2),
        project: Axis::One(pr1),
        ..p_w1
    };
    let p_w2_pr1 = Place {
        project: Axis::One(pr1),
        ..p_w2
    };
    let p_w2_pr2 = Place {
        project: Axis::One(pr2),
        ..p_w2
    };

    // 1. Multi-world selection: empty and disjoint visibility return empty carries and None rev.
    let (multi_world, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w1, Some(level::SENSITIVE)), (p_w2, Some(level::PUBLIC))],
        &[],
    )
    .expect("valid multi-world selection");
    let batch1 = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        multi_world,
    )
    .expect("set multi-world");
    apply(&mut writer, 2, "set-multi-world", batch1);

    let snap1 = store.snapshot();
    let row_ver1 = snap1
        .get(&value_row_key(&KEY_MODEL_ROUTES, &SettingPlace::Vault))
        .expect("settled vault row")
        .version();

    let (empty_vis, rev_empty) =
        model_routes::read(&snap1, &keys, &alpha, Destination::External(t_alpha), &[]);
    assert_eq!(empty_vis.name, alpha);
    assert!(empty_vis.carries.is_empty());
    assert!(!empty_vis.may_carry(&p_w1, level::PUBLIC));
    assert!(!empty_vis.may_carry(&p_w2, level::PUBLIC));
    assert_eq!(rev_empty, None);

    let (disjoint_world, rev_disjoint_world) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w3],
    );
    assert!(disjoint_world.carries.is_empty());
    assert_eq!(rev_disjoint_world, None);

    // 2. Visibility limited to world 1 denies world 2 while keeping world 1 and Some(rev).
    let (w1_only, rev_w1) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert_eq!(rev_w1, Some(row_ver1));
    assert_eq!(w1_only.carries.len(), 1);
    assert_eq!(w1_only.carries[0].bound, p_w1);
    assert_eq!(w1_only.carries[0].floor, level::SENSITIVE);
    assert!(w1_only.may_carry(&p_w1, level::SENSITIVE));
    assert!(!w1_only.may_carry(&p_w1, level::RESTRICTED));
    assert!(!w1_only.may_carry(&p_w2, level::PUBLIC));

    // 3. Narrower visible subplace narrows stored whole-world carry without widening and keeps floor.
    let (narrowed, rev_narrowed) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1_f1],
    );
    assert_eq!(rev_narrowed, Some(row_ver1));
    assert_eq!(narrowed.carries.len(), 1);
    assert_eq!(narrowed.carries[0].bound, p_w1_f1);
    assert_eq!(narrowed.carries[0].floor, level::SENSITIVE);
    assert!(narrowed.may_carry(&p_w1_f1, level::SENSITIVE));
    assert!(narrowed.may_carry(&p_w1_f1_pr1, level::SENSITIVE));
    assert!(!narrowed.may_carry(&p_w1_f1, level::RESTRICTED));
    assert!(!narrowed.may_carry(&p_w1_f2, level::PUBLIC));
    assert!(!narrowed.may_carry(&p_w1, level::PUBLIC));
    assert!(!narrowed.may_carry(&p_w2, level::PUBLIC));

    // Duplicate and unsorted visible places deduplicate and preserve canonical Place order.
    let (dedup_a, rev_a) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w2, p_w1_f2, p_w1_f1, p_w1_f2, p_w2],
    );
    let (dedup_b, rev_b) = model_routes::read(
        &snap1,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1_f1, p_w1_f2, p_w2],
    );
    assert_eq!(rev_a, Some(row_ver1));
    assert_eq!(rev_b, Some(row_ver1));
    assert_eq!(dedup_a, dedup_b);
    assert_eq!(dedup_a.carries.len(), 3);
    assert!(
        dedup_a
            .carries
            .windows(2)
            .all(|pair| pair[0].bound < pair[1].bound)
    );

    // 4. Disjoint same-world axes, wider visible not widening narrow bound, and crossing axes.
    let (narrow_bounds, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[
            (p_w1_f1, Some(level::PRIVATE)),
            (p_w2_pr1, Some(level::PUBLIC)),
        ],
        &[],
    )
    .expect("valid narrow bounds");
    let batch2 = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        narrow_bounds,
    )
    .expect("set narrow bounds");
    apply(&mut writer, 3, "set-narrow-bounds", batch2);

    let snap2 = store.snapshot();
    let row_ver2 = snap2
        .get(&value_row_key(&KEY_MODEL_ROUTES, &SettingPlace::Vault))
        .expect("settled vault row v2")
        .version();

    let (disjoint_axes, rev_disjoint_axes) = model_routes::read(
        &snap2,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1_f2, p_w2_pr2],
    );
    assert!(disjoint_axes.carries.is_empty());
    assert_eq!(rev_disjoint_axes, None);

    let (no_widen, rev_no_widen) = model_routes::read(
        &snap2,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert_eq!(rev_no_widen, Some(row_ver2));
    assert_eq!(no_widen.carries.len(), 1);
    assert_eq!(no_widen.carries[0].bound, p_w1_f1);
    assert_eq!(no_widen.carries[0].floor, level::PRIVATE);
    assert!(no_widen.may_carry(&p_w1_f1, level::PRIVATE));
    assert!(!no_widen.may_carry(&p_w1_f1, level::SENSITIVE));
    assert!(!no_widen.may_carry(&p_w1_f2, level::PUBLIC));
    assert!(!no_widen.may_carry(&p_w1, level::PUBLIC));

    let (crossed, rev_crossed) = model_routes::read(
        &snap2,
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1_r1_pr1],
    );
    assert_eq!(rev_crossed, Some(row_ver2));
    assert_eq!(crossed.carries.len(), 1);
    assert_eq!(crossed.carries[0].bound, p_w1_f1_r1_pr1);
    assert_eq!(crossed.carries[0].floor, level::PRIVATE);
    assert!(crossed.may_carry(&p_w1_f1_r1_pr1, level::PRIVATE));
    assert!(!crossed.may_carry(&p_w1_f1_r1_pr1, level::SENSITIVE));
    assert!(!crossed.may_carry(&p_w1_f1, level::PUBLIC));
    assert!(!crossed.may_carry(&p_w1_r1_pr1, level::PUBLIC));
    assert!(!crossed.may_carry(&p_w1_f1_r2_pr1, level::PUBLIC));

    // Overlapping same-floor stored carries intersecting to the same place deduplicate cleanly.
    let (overlapping_same_floor, _) = model_routes::preview(
        &Value::Map(BTreeMap::new()),
        &alpha,
        t_alpha,
        &[(p_w1_f1, None), (p_w1_pr1, Some(level::PRIVATE))],
        &[],
    )
    .expect("valid overlapping same-floor bounds");
    let batch3 = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        overlapping_same_floor,
    )
    .expect("set overlapping same-floor");
    apply(&mut writer, 4, "set-overlap-same-floor", batch3);

    let (dedup_overlap, rev_overlap) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1_f1_pr1],
    );
    assert!(rev_overlap.is_some());
    assert_eq!(dedup_overlap.carries.len(), 1);
    assert_eq!(dedup_overlap.carries[0].bound, p_w1_f1_pr1);
    assert_eq!(dedup_overlap.carries[0].floor, level::PRIVATE);

    // 5. Malformed sibling route still invalidates the whole map even for a visible matching route.
    let valid_entry = entry_map(
        Value::Text(t_alpha.to_hex()),
        Value::List(vec![bound_map(&w1.to_hex(), "*", "*", "*", None)]),
    );
    let bad_sibling = entry_map(
        Value::Text("not-a-valid-target".into()),
        Value::List(vec![]),
    );
    let malformed_map = routes_map(vec![
        (alpha.as_str(), valid_entry),
        ("model.route.broken", bad_sibling),
    ]);
    let batch4 = set(
        &store.snapshot(),
        &keys,
        &KEY_MODEL_ROUTES,
        SettingPlace::Vault,
        malformed_map,
    )
    .expect("set malformed sibling map");
    apply(&mut writer, 5, "set-malformed-sibling", batch4);

    let (from_malformed, rev_malformed) = model_routes::read(
        &store.snapshot(),
        &keys,
        &alpha,
        Destination::External(t_alpha),
        &[p_w1],
    );
    assert!(from_malformed.carries.is_empty());
    assert!(!from_malformed.may_carry(&p_w1, level::PUBLIC));
    assert_eq!(rev_malformed, None);
}
