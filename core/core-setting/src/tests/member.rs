use super::*;
use proptest::prelude::*;

const TASKS: Name = Name::new("tasks");
const KEY: Name = KEY_FORK_TEMPLATE;
const ONE: Name = Name::new("test.one_kind");

fn empty() -> Value {
    Value::Map(Default::default())
}

fn templates() -> KeyTable {
    use PlaceKind::{Person, Project, Vault};
    let decl = |name| KeyDecl::new(name, empty(), empty(), CompareRule::NotComparable)
        .at(&[Vault, Project, Person])
        .sync(Sync::Install);
    KeyTable::build([(TASKS, decl(KEY).map_holds_names()), (CORE, decl(ONE))]).unwrap()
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
        let keys = templates();
        let mut s = Settings::new(&keys);
        let places = [
            SettingPlace::Vault,
            project("a"),
            project("b"),
            project("child"),
            SettingPlace::Person(id("agent")),
        ];
        for (place, (name, other)) in places.into_iter().zip(rows) {
            let mut map = BTreeMap::new();
            if let Some(n) = name {
                map.insert("solo".to_string(), text(&n.to_string()));
                s.set(ONE, place, Value::Map(map.clone()));
            }
            if other {
                map.insert("review".to_string(), text(&format!("{place:?}")));
            }
            s.set(KEY, place, Value::Map(map));
        }
        let mut expected = s.read(ONE, &reader());
        if expected.source == Source::Default {
            expected.value = Value::Absent;
        } else if let Source::Row(_) = expected.source {
            expected.value = expected.value.as_map().unwrap()["solo"].clone();
        }
        let got = reader().member_in_force(&s.store.snapshot(), &keys, &KEY, "solo").unwrap();
        prop_assert_eq!(got, expected);
    }
}

#[test]
fn disagreement_and_unreadable_standing_do_not_fall_back() {
    let keys = templates();
    let mut s = Settings::new(&keys);
    let b = project("b");
    for (slot, value) in [(SettingPlace::Vault, "wide"), (project("a"), "first"), (b, "second")] {
        s.set(KEY, slot, Value::Map([("solo".into(), text(value))].into()));
    }
    let check = |s: &Settings, source, standing| {
        let got = reader().member_in_force(&s.store.snapshot(), &keys, &KEY, "solo").unwrap();
        assert_eq!(got, InForce { value: empty(), source, standing });
    };
    check(&s, Source::Conflict, SlotStanding::Conflict);
    let damaged = ValueRow {
        key: KEY,
        place: b,
        standing: SlotStanding::Unreadable,
        value: RowValue::Set(empty()),
    };
    let row = Draft::of(value_row_key(&KEY, &b), KIND_VALUE, store_place(&b), &damaged);
    s.apply(Batch::new().put(row));
    check(&s, Source::Unreadable(Some(b)), SlotStanding::Unreadable);
}

#[test]
fn only_the_name_family_rejects_structured_values() {
    let keys = templates();
    let mut s = Settings::new(&keys);
    let slot = SettingPlace::Vault;
    let map = Value::Map([("function".into(), list(&["instructions"]))].into());
    let err = set(&s.store.snapshot(), &keys, &KEY, slot, map.clone()).unwrap_err();
    assert_eq!(err.word, words::WRONG_TYPE);
    s.set(ONE, slot, map.clone());
    assert_eq!(s.read(ONE, &reader()).value, map);
    assert_eq!(s.read(KEY, &reader()).value, empty());
}
