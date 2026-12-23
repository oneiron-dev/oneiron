//! The single-kind read follows the existing Setting walk, including its evidence.

use super::*;
use proptest::prelude::*;

const TASKS: Name = Name::new("tasks");
const KEY: Name = KEY_FORK_TEMPLATE;
const ONE: Name = Name::new("test.one_kind");

fn empty() -> Value {
    Value::Map(Default::default())
}

fn decl(name: Name) -> KeyDecl {
    use PlaceKind::{Person, Project, Vault};
    KeyDecl::new(name, empty(), empty(), CompareRule::NotComparable)
        .at(&[Vault, Project, Person])
        .sync(Sync::Install)
}

fn vault() -> (Store, WriteHandle, KeyTable) {
    let keys = [(TASKS, decl(KEY).map_holds_names()), (CORE, decl(ONE))];
    let keys = KeyTable::build(keys).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "defaults");
    (store, w, keys)
}

fn reader() -> ReadAt {
    ReadAt {
        person: Some(id("agent")),
        ..at(&[(0, "child"), (1, "a"), (1, "b")])
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn unrelated_members_never_change_the_decider(
        rows in prop::array::uniform5((prop::option::of(1..4u8), any::<bool>()))
    ) {
        let (store, mut w, keys) = vault();
        let places = [
            SettingPlace::Vault,
            project("a"),
            project("b"),
            project("child"),
            SettingPlace::Person(id("agent")),
        ];
        for (place, (name, other)) in places.into_iter().zip(rows) {
            let mut map = std::collections::BTreeMap::new();
            if let Some(n) = name {
                map.insert("solo".to_string(), text(&n.to_string()));
                set_now(&store, &mut w, &keys, &ONE, place, Value::Map(map.clone()));
            }
            if other {
                map.insert("review".to_string(), text(&format!("{place:?}")));
            }
            set_now(&store, &mut w, &keys, &KEY, place, Value::Map(map));
        }
        let mut expected = read(&store, &keys, &ONE, &reader());
        if expected.source == Source::Default {
            expected.value = Value::Absent;
        } else if let Source::Row(_) = expected.source {
            expected.value = expected.value.as_map().unwrap()["solo"].clone();
        }
        let got = reader().member_in_force(&store.snapshot(), &keys, &KEY, "solo").unwrap();
        prop_assert_eq!(got, expected);
    }
}

#[test]
fn disagreement_and_unreadable_standing_do_not_fall_back() {
    let (store, mut w, keys) = vault();
    let map = |name| Value::Map([("solo".into(), text(name))].into());
    let get = || {
        reader()
            .member_in_force(&store.snapshot(), &keys, &KEY, "solo")
            .unwrap()
    };
    set_now(
        &store,
        &mut w,
        &keys,
        &KEY,
        SettingPlace::Vault,
        map("wide"),
    );
    set_now(&store, &mut w, &keys, &KEY, project("a"), map("first"));
    set_now(&store, &mut w, &keys, &KEY, project("b"), map("second"));
    assert_eq!(
        get(),
        InForce {
            value: empty(),
            source: Source::Conflict,
            standing: SlotStanding::Conflict,
        }
    );
    let place = project("b");
    let body = ValueRow {
        key: KEY,
        place,
        standing: SlotStanding::Unreadable,
        value: RowValue::Set(empty()),
    };
    let draft = crate::row::value_draft(keys.get(&KEY).unwrap(), &body);
    apply(&mut w, Batch::new().put(draft), "damaged");
    assert_eq!(
        get(),
        InForce {
            value: empty(),
            source: Source::Unreadable(Some(place)),
            standing: SlotStanding::Unreadable,
        }
    );
}

#[test]
fn only_the_name_family_rejects_structured_values() {
    let (store, mut w, keys) = vault();
    let slot = SettingPlace::Vault;
    let map = Value::Map([("function".into(), list(&["instructions"]))].into());
    let err = set(&store.snapshot(), &keys, &KEY, slot, map.clone()).unwrap_err();
    assert_eq!(err.word, words::WRONG_TYPE);
    set_now(&store, &mut w, &keys, &ONE, slot, map.clone());
    assert_eq!(read(&store, &keys, &ONE, &reader()).value, map);
    assert_eq!(read(&store, &keys, &KEY, &reader()).value, empty());
}
