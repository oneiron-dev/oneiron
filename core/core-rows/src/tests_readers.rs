//! The readers of a row: the type's canonical bytes and meet, and the field on a row in every form (the served floor,
//! decision D1 and D2).

use super::*;
use crate::store::{Draft, Row, RowKey};
use core_base::fingerprint::Purpose;
use core_base::hex;
use core_base::register::Name;
use proptest::prelude::*;

const P: Purpose = Purpose::new("test.rows.readers");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

/// A row written by a build before the readers: the golden row of `store`'s tests, its stored form frozen on 1 Dec 2026.
const GOLDEN_ROW_V1: &str = "0184a4626f6479c4130182a57469746c65a3746561a5776f72647303a46b696e64aa6e6f7465732e6e6f7465a5706c61636584a56661636574a557686f6c65a5776f726c64c42101d0778e103ec7e3fe9229ad54a3a1626a05e1ac70af308b40cb28ec5fd7b5365fa770726f6a65637481a34f6e65c42101d9658b211d596c85d55b1cead3bc2c5ea75f842b330882231150fe177e368417ac72656c6174696f6e73686970a557686f6c65a57374616d7084a377686fc42101ef56d386ccd91e3cb265363bc61034db05a93adc1a4e73979f3c64d30a11307ea47768656ecf0000019ad7358400a56261736973c42101c44f134556f92c83007fa0a6d8bf207794e3099962144b929be81d4fb37924a4a76d616368696e65c42101e4568bf82ed31ea4aa4e646619fddbd5e43df0651c5e6f9931f837d26af2b0f6";
/// `Row::version` of that row: the id of its four parts (kind, place, stamp, body), as the build before the readers made it.
const GOLDEN_ROW_POSITIONAL_VERSION: &str = "01b84adb06205adbbad9841c7e54c14304433684ef61c527be18e3b14b347ffdae";

fn golden() -> Row {
    Row::from_stored(&hex::decode_vec(GOLDEN_ROW_V1).unwrap()).expect("the golden row reads")
}

#[test]
fn servedfloor_an_old_row_reads_absent_and_keeps_its_bytes_and_both_versions() {
    let frozen = hex::decode_vec(GOLDEN_ROW_V1).unwrap();
    let row = golden();
    assert_eq!(row.readers, None, "a row of a build before the readers reads as not held");
    assert_eq!(row.to_stored(), frozen, "written again, byte for byte");
    assert_eq!(row.version().to_hex(), GOLDEN_ROW_POSITIONAL_VERSION, "its version does not move");
    // The positional bytes (what a unit's digest hashes) are the four parts and nothing after them.
    let positional = postcard::to_allocvec(&row).unwrap();
    let four = postcard::to_allocvec(&(&row.kind, &row.place, &row.stamp, serde_bytes_of(&row.body))).unwrap();
    assert_eq!(positional, four);
}

fn serde_bytes_of(b: &[u8]) -> Wrap<'_> {
    Wrap(b)
}
struct Wrap<'a>(&'a [u8]);
impl serde::Serialize for Wrap<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bytes(self.0)
    }
}

#[test]
fn servedfloor_absent_and_the_empty_named_set_differ_in_every_form() {
    let open = golden();
    let owner_alone = golden().with_readers(Some(Readers::named([])));
    assert!(owner_alone.readers.as_ref().unwrap().owner_alone());
    // The stored (named) form, and its pin.
    assert_ne!(open.to_stored(), owner_alone.to_stored());
    assert_eq!(Row::from_stored(&owner_alone.to_stored()), Ok(owner_alone.clone()), "the empty set reads back as the empty set");
    assert_eq!(Row::from_stored(&open.to_stored()).unwrap().readers, None, "absent reads back as absent");
    assert_ne!(Row::version_of_stored(&open.to_stored()), Row::version_of_stored(&owner_alone.to_stored()));
    // The version.
    assert_ne!(open.version(), owner_alone.version());
    // The positional bytes a digest hashes.
    assert_ne!(postcard::to_allocvec(&open).unwrap(), postcard::to_allocvec(&owner_alone).unwrap());
    // A draft keeps the difference into its row.
    let draft = |r: Option<Readers>| Draft::new(RowKey::new(Name::new("notes.note"), b"k".to_vec()), open.kind.clone(), open.place, open.body.clone()).with_readers(r);
    assert_eq!(draft(None).stamped(&open.stamp).1, open);
    assert_eq!(draft(Some(Readers::named([]))).stamped(&open.stamp).1, owner_alone);
}

#[test]
fn servedfloor_two_rows_that_differ_only_in_readers_have_two_versions() {
    let a = golden().with_readers(Some(Readers::named([id("ann")])));
    let b = golden().with_readers(Some(Readers::named([id("ben")])));
    let r = golden().with_readers(Some(Readers::roster(id("ann"))));
    assert_ne!(a.version(), b.version());
    assert_ne!(a.version(), r.version(), "a person and a roster of the same id are two readers");
    assert_ne!(Row::version_of_stored(&a.to_stored()), Row::version_of_stored(&b.to_stored()));
    assert_eq!(Row::from_stored(&a.to_stored()), Ok(a.clone()));
}

#[test]
fn servedfloor_a_later_term_reads_as_the_owner_alone_and_keeps_its_bytes() {
    // A made-up term number 9 of a later build, with three bytes, beside a named term of one person.
    let ann = id("ann");
    let named = TermWire(TERM_NAMED, ann.to_stored().to_vec());
    let later = TermWire(9, vec![7, 7, 7]);
    let bytes = postcard::to_allocvec(&vec![named, later]).unwrap();
    let read: Readers = postcard::from_bytes(&bytes).expect("a term of a later build reads");
    assert_eq!(read.terms()[1], Term::Later { number: 9, bytes: vec![7, 7, 7] });
    assert!(read.owner_alone(), "a term this build does not know admits the Owner alone");
    assert_eq!(read.named_persons(), Some(&[ann][..]));
    assert_eq!(read.to_bytes(), bytes, "written again, byte for byte");
    // In the stored form of a row too, and the meet keeps it.
    let row = golden().with_readers(Some(read.clone()));
    assert_eq!(Row::from_stored(&row.to_stored()), Ok(row));
    assert!(read.meet(&Readers::named([ann])).owner_alone());
}

#[test]
fn servedfloor_readers_bytes_that_are_not_canonical_do_not_read() {
    let (a, b) = (id("ann").to_stored(), id("ben").to_stored());
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let read = |terms: Vec<TermWire>| postcard::from_bytes::<Readers>(&postcard::to_allocvec(&terms).unwrap());
    assert!(read(vec![]).is_err(), "no term would admit everyone");
    assert!(read(vec![TermWire(TERM_NAMED, [hi, lo].concat())]).is_err(), "persons out of order");
    assert!(read(vec![TermWire(TERM_NAMED, [lo, lo].concat())]).is_err(), "a person twice");
    assert!(read(vec![TermWire(TERM_NAMED, lo.to_vec()), TermWire(TERM_NAMED, hi.to_vec())]).is_err(), "two named terms");
    assert!(read(vec![TermWire(TERM_ROSTER, lo.to_vec()), TermWire(TERM_NAMED, lo.to_vec())]).is_err(), "terms out of order");
    assert!(read(vec![TermWire(TERM_ROSTER, lo.to_vec()), TermWire(TERM_ROSTER, lo.to_vec())]).is_err(), "a term twice");
    assert!(read(vec![TermWire(TERM_ROSTER, [lo, hi].concat())]).is_err(), "a roster names one id");
    assert!(read(vec![TermWire(TERM_ROSTER, lo[..20].to_vec())]).is_err(), "a part of an id");
    assert!(read(vec![TermWire(TERM_LEVEL, vec![1]), TermWire(TERM_LEVEL, vec![2])]).is_err(), "two level terms");
    assert!(read(vec![TermWire(TERM_LEVEL, vec![1, 2])]).is_err(), "a level is one byte");
    assert!(read(vec![TermWire(TERM_NAMED, Vec::new())]).is_ok(), "the empty named set is a value");
}

fn term() -> impl Strategy<Value = Term> {
    let person = (0u8..6).prop_map(|n| id(&format!("p{n}")));
    prop_oneof![
        prop::collection::vec(person.clone(), 0..4).prop_map(Term::Named),
        person.prop_map(Term::Roster),
        (0u8..4).prop_map(Term::Level),
        (4u32..6, prop::collection::vec(0u8..3, 0..3)).prop_map(|(number, bytes)| Term::Later { number, bytes }),
    ]
}

fn readers() -> impl Strategy<Value = Readers> {
    prop::collection::vec(term(), 1..4).prop_map(Readers::of_terms)
}

proptest! {
    #[test]
    fn servedfloor_meet_is_associative_commutative_and_idempotent(a in readers(), b in readers(), c in readers()) {
        prop_assert_eq!(a.meet(&b), b.meet(&a));
        prop_assert_eq!(a.meet(&b).meet(&c), a.meet(&b.meet(&c)));
        prop_assert_eq!(a.meet(&a), a.clone());
        // The meet is never wider: its band is the stricter, and every named person of the meet is named by each side that names persons.
        if let (Some(x), Some(y)) = (a.level_band(), b.level_band()) {
            prop_assert_eq!(a.meet(&b).level_band(), Some(x.max(y)));
        }
        if let Some(met) = a.meet(&b).named_persons() {
            for side in [&a, &b] {
                if let Some(named) = side.named_persons() {
                    prop_assert!(met.iter().all(|p| named.contains(p)));
                }
            }
        }
    }

    #[test]
    fn servedfloor_readers_read_back_byte_for_byte_in_both_encodings(r in readers()) {
        let bytes = r.to_bytes();
        let read: Readers = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&read, &r);
        prop_assert_eq!(read.to_bytes(), bytes);
        let stored = crate::form::encode(&r).unwrap();
        prop_assert_eq!(crate::form::decode::<Readers>(&stored), Ok(r.clone()));
        prop_assert!(r.terms().iter().filter(|t| matches!(t, Term::Named(_))).count() <= 1, "named sets are met into one");
        prop_assert!(r.terms().iter().filter(|t| matches!(t, Term::Level(_))).count() <= 1, "levels are met into one");
    }
}

/// The readers the fixtures of this line hold: one named person, one roster and one band.
pub(crate) fn three_terms() -> Readers {
    Readers::named([id("ann")]).meet(&Readers::roster(id("thread"))).meet(&Readers::level(crate::scope::level::SENSITIVE))
}

/// The stored form of the golden row held by [`three_terms`], frozen on 6 Dec 2026: these bytes cannot change.
const HELD_ROW_V1: &str = "0185a4626f6479c4130182a57469746c65a3746561a5776f72647303a46b696e64aa6e6f7465732e6e6f7465a5706c61636584a56661636574a557686f6c65a5776f726c64c42101d0778e103ec7e3fe9229ad54a3a1626a05e1ac70af308b40cb28ec5fd7b5365fa770726f6a65637481a34f6e65c42101d9658b211d596c85d55b1cead3bc2c5ea75f842b330882231150fe177e368417ac72656c6174696f6e73686970a557686f6c65a57374616d7084a377686fc42101ef56d386ccd91e3cb265363bc61034db05a93adc1a4e73979f3c64d30a11307ea47768656ecf0000019ad7358400a56261736973c42101c44f134556f92c83007fa0a6d8bf207794e3099962144b929be81d4fb37924a4a76d616368696e65c42101e4568bf82ed31ea4aa4e646619fddbd5e43df0651c5e6f9931f837d26af2b0f6a772656164657273939201c42101eec1990173c8f269efcc31d1b71146731c98f4286bb1355bc2d4c8373f2d61599202c42101027afa93b60ce4d398d9182d5aaffc55544ca3d1aeb54b7d41571edd01a0b1b79203c40102";
/// Its `Row::version`.
const HELD_ROW_POSITIONAL_VERSION: &str = "01465172b5da13071eda7ddd457e045edaa7111f18de7dd7e36d74a76d601c1a19";

#[test]
fn servedfloor_a_row_held_by_three_terms_keeps_its_frozen_bytes_and_version() {
    let row = golden().with_readers(Some(three_terms()));
    assert_eq!(hex::encode(&row.to_stored()), HELD_ROW_V1, "the stored form of the readers changed: that is a new form, beside this one");
    assert_eq!(row.version().to_hex(), HELD_ROW_POSITIONAL_VERSION);
    assert_eq!(Row::from_stored(&hex::decode_vec(HELD_ROW_V1).unwrap()), Ok(row));
}

/// A list of rows in a positional answer (a read verb's `Vec<SeenRow>`): the derive of `Row` skips an absent field, so
/// only the positional form reads such a list back, absent and the empty named set apart.
#[test]
fn servedfloor_rows_in_a_positional_answer_read_back_through_row_positional() {
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Seen {
        #[serde(with = "crate::store::row_positional")]
        row: Row,
    }
    let rows = vec![Seen { row: golden() }, Seen { row: golden().with_readers(Some(Readers::named([]))) }, Seen { row: golden().with_readers(Some(three_terms())) }];
    let bytes = postcard::to_allocvec(&rows).unwrap();
    assert_eq!(postcard::from_bytes::<Vec<Seen>>(&bytes).unwrap(), rows);
}
