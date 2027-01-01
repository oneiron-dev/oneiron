use crate::readers::{Readers, Term};
use crate::scope::level;
use crate::store::{Draft, GOLDEN_ROW_V1, Row, RowKey};
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use proptest::prelude::*;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.rows.readers"), &[s.as_bytes()])
}

const GOLDEN_ROW_POSITIONAL_VERSION: &str = "01b84adb06205adbbad9841c7e54c14304433684ef61c527be18e3b14b347ffdae";

// The same row with a person, roster and level, frozen on 6 Dec 2026.
const HELD_ROW_V1: &str = "0185a4626f6479c4130182a57469746c65a3746561a5776f72647303a46b696e64aa6e6f7465732e6e6f7465a5706c61636584a56661636574a557686f6c65a5776f726c64c42101d0778e103ec7e3fe9229ad54a3a1626a05e1ac70af308b40cb28ec5fd7b5365fa770726f6a65637481a34f6e65c42101d9658b211d596c85d55b1cead3bc2c5ea75f842b330882231150fe177e368417ac72656c6174696f6e73686970a557686f6c65a57374616d7084a377686fc42101ef56d386ccd91e3cb265363bc61034db05a93adc1a4e73979f3c64d30a11307ea47768656ecf0000019ad7358400a56261736973c42101c44f134556f92c83007fa0a6d8bf207794e3099962144b929be81d4fb37924a4a76d616368696e65c42101e4568bf82ed31ea4aa4e646619fddbd5e43df0651c5e6f9931f837d26af2b0f6a772656164657273939201c42101eec1990173c8f269efcc31d1b71146731c98f4286bb1355bc2d4c8373f2d61599202c42101027afa93b60ce4d398d9182d5aaffc55544ca3d1aeb54b7d41571edd01a0b1b79203c40102";
/// Its `Row::version`.
const HELD_ROW_POSITIONAL_VERSION: &str = "01465172b5da13071eda7ddd457e045edaa7111f18de7dd7e36d74a76d601c1a19";

fn golden() -> Row {
    Row::from_stored(&hex::decode_vec(GOLDEN_ROW_V1).unwrap()).unwrap()
}

#[test]
fn absent_empty_and_held_reader_fields_have_distinct_versions_and_bytes() {
    let old = golden();
    let positional = |row: &Row| postcard::to_allocvec(row).unwrap();
    let four_parts = (&old.kind, &old.place, &old.stamp, &old.body);
    assert_eq!(positional(&old), postcard::to_allocvec(&four_parts).unwrap());
    assert_eq!(old.readers, None);
    assert_eq!(hex::encode(&old.to_stored()), GOLDEN_ROW_V1);
    assert_eq!(old.version().to_hex(), GOLDEN_ROW_POSITIONAL_VERSION);
    let ann = Readers::named([id("ann")]);
    let held = ann.meet(&Readers::roster(id("thread"))).meet(&Readers::level(level::SENSITIVE));
    let row = old.clone().with_readers(Some(held.clone()));
    assert_eq!(hex::encode(&row.to_stored()), HELD_ROW_V1);
    assert_eq!(row.version().to_hex(), HELD_ROW_POSITIONAL_VERSION);

    let key = RowKey::new(old.kind.clone(), b"k".to_vec());
    let draft = Draft::new(key, old.kind.clone(), old.place, old.body.clone());
    let mut versions = std::collections::BTreeSet::new();
    let mut bytes = std::collections::BTreeSet::new();
    for field in [None, Some(Readers::named([])), Some(ann), Some(Readers::named([id("ben")])),
                  Some(Readers::roster(id("ann"))), Some(held)] {
        let row = old.clone().with_readers(field.clone());
        assert_eq!(draft.clone().with_readers(field).stamped(&old.stamp).1, row);
        assert!(versions.insert(row.version()));
        assert!(bytes.insert(positional(&row)));
        assert_eq!(Row::from_stored(&row.to_stored()), Ok(row));
    }
}

fn wire(terms: &[(u32, Vec<u8>)]) -> Vec<u8> {
    postcard::to_allocvec(terms).unwrap()
}

#[test]
fn a_future_term_survives_a_meet_and_limits_the_row_to_the_owner() {
    let ann = id("ann");
    let bytes = wire(&[(1, ann.to_stored().to_vec()), (9, vec![7; 3])]);
    let read: Readers = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(read.terms(), &[Term::Named(vec![ann]), Term::Later { number: 9, bytes: vec![7; 3] }]);
    assert!(read.owner_alone());
    assert_eq!(read.to_bytes(), bytes);
    assert_eq!(read.meet(&Readers::named([ann])), read);
    let row = golden().with_readers(Some(read));
    assert_eq!(Row::from_stored(&row.to_stored()), Ok(row));
}

#[test]
fn reader_terms_require_a_unique_canonical_encoding() {
    let mut ids = [id("ann").to_stored(), id("ben").to_stored()];
    ids.sort();
    let [lo, hi] = ids;
    for terms in [
        vec![],
        vec![(1, [hi, lo].concat())],
        vec![(1, [lo, lo].concat())],
        vec![(1, lo.to_vec()), (1, hi.to_vec())],
        vec![(2, lo.to_vec()), (1, lo.to_vec())],
        vec![(2, lo.to_vec()), (2, lo.to_vec())],
        vec![(2, [lo, hi].concat())],
        vec![(2, lo[..20].to_vec())],
        vec![(2, vec![0; 33])],
        vec![(3, vec![1]), (3, vec![2])],
        vec![(3, vec![1, 2])],
    ] {
        assert!(postcard::from_bytes::<Readers>(&wire(&terms)).is_err(), "{terms:?}");
    }
    assert_eq!(postcard::from_bytes(&wire(&[(1, vec![])])), Ok(Readers::named([])));
}

#[test]
fn a_named_meet_keeps_exactly_the_common_people() {
    let [a, b, c] = ["ann", "ben", "cal"].map(id);
    let left = Readers::named([b, a, b]);
    assert_eq!(left.meet(&Readers::named([b, c])), Readers::named([b]));
    let disjoint = left.meet(&Readers::named([c]));
    assert_eq!(disjoint.terms(), &[Term::Named(vec![])]);
    assert!(disjoint.owner_alone());
    assert_eq!(Readers::meet_fields(None, Some(&disjoint)), Some(disjoint));
    assert!(Readers::level(level::SEALED).owner_alone());
}

fn readers() -> impl Strategy<Value = Readers> {
    let person = (0u8..6).prop_map(|n| id(&format!("p{n}")));
    let term = prop_oneof![
        prop::collection::vec(person.clone(), 0..4).prop_map(Readers::named),
        person.prop_map(Readers::roster),
        (0u8..4).prop_map(Readers::level),
        (4u32..6, prop::collection::vec(0u8..3, 0..3)).prop_map(|term| {
            postcard::from_bytes::<Readers>(&wire(&[term])).unwrap()
        }),
    ];
    prop::collection::vec(term, 1..4)
        .prop_map(|terms| terms.into_iter().reduce(|a, b| a.meet(&b)).unwrap())
}

proptest! {
    #[test]
    fn servedfloor_meet_is_associative_commutative_and_idempotent(a in readers(), b in readers(), c in readers()) {
        let meet = a.meet(&b);
        prop_assert_eq!(&meet, &b.meet(&a));
        prop_assert_eq!(meet.meet(&c), a.meet(&b.meet(&c)));
        prop_assert_eq!(&a.meet(&a), &a);
        let band = |r: &Readers| r.terms().iter().find_map(|t| match t { Term::Level(x) => Some(*x), _ => None });
        prop_assert_eq!(band(&meet), band(&a).max(band(&b)));
        let people = |r: &Readers| r.terms().iter().find_map(|t| match t { Term::Named(p) => Some(p.clone()), _ => None });
        let expected = match (people(&a), people(&b)) {
            (Some(x), Some(y)) => Some(x.into_iter().filter(|p| y.contains(p)).collect()),
            (x, y) => x.or(y),
        };
        prop_assert_eq!(people(&meet), expected);
    }

    #[test]
    fn servedfloor_readers_read_back_byte_for_byte_in_both_encodings(r in readers()) {
        let bytes = r.to_bytes();
        let read: Readers = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&read, &r);
        prop_assert_eq!(read.to_bytes(), bytes);
        let stored = crate::form::encode(&r).unwrap();
        prop_assert_eq!(crate::form::decode::<Readers>(&stored), Ok(r.clone()));
        prop_assert!(r.terms().iter().filter(|t| matches!(t, Term::Named(_))).count() <= 1);
        prop_assert!(r.terms().iter().filter(|t| matches!(t, Term::Level(_))).count() <= 1);
    }
}
