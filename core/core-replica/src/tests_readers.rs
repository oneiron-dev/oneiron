//! A row's readers in what travels (the served floor, run 1): the unit's format 4, the digests, and the rows Replica
//! makes from a row it holds (a conflict copy, a set-aside row). Each fails without the field carried.

use crate::behind::holding_digest;
use crate::tests::{NOTE, id, note_key, row_by, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, RowBefore, RowForm, UNIT_FORMAT_NAMES_READERS, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION, Unit, decode, digest_of, encode};
use crate::{MergeRule, words};
use core_base::register::Name;
use core_rows::readers::Readers;
use core_rows::store::{BlobHash, Row, RowKey};

fn three_terms() -> Readers {
    Readers::named([id("ann")]).meet(&Readers::roster(id("thread"))).meet(&Readers::level(core_rows::scope::level::SENSITIVE))
}
fn note(readers: Option<Readers>) -> Row {
    row_by("a", 10, NOTE, world("w1"), "hello").with_readers(readers)
}
fn unit(row: Row, with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(note_key("n1"), row, MergeRule::LaterStamp, with))
}

#[test]
fn servedfloor_a_unit_whose_rows_name_no_readers_keeps_the_bytes_of_a_build_from_before() {
    let u = unit(note(None), vec![(note_key("beside"), note(None))]);
    // A build from before wrote the derive of the unit, whose row had four parts; the derive of `Row` writes the same
    // four parts when the field is absent.
    let before = [vec![UNIT_FORMAT_VERSION], postcard::to_allocvec(&u).unwrap()].concat();
    assert_eq!(encode(&u), before);
    assert_eq!(decode(&before), Ok(u.clone()));
    let Unit::Row(c) = u else { unreachable!() };
    let used = Unit::Row(c.using(vec![CarriedUse { hash: BlobHash::of(b"bytes"), len: 5 }]));
    assert_eq!(encode(&used)[0], UNIT_FORMAT_USES_BYTES, "a row that uses bytes and names no readers stays in format 3");
    assert_eq!(decode(&encode(&used)), Ok(used));
}

#[test]
fn servedfloor_a_row_naming_readers_travels_in_format_4_with_its_readers_and_reads_back() {
    for u in [
        unit(note(Some(three_terms())), Vec::new()),
        unit(note(None), vec![(note_key("beside"), note(Some(Readers::named([]))))]),
        Unit::DeleteMark(MarkUnit::new(note_key("m"), note(Some(Readers::named([]))))),
    ] {
        let bytes = encode(&u);
        assert_eq!(bytes[0], UNIT_FORMAT_NAMES_READERS);
        assert_eq!(decode(&bytes), Ok(u.clone()), "the readers come back unchanged, the empty named set as itself");
    }
    let Unit::Row(c) = unit(note(Some(three_terms())), Vec::new()) else { unreachable!() };
    let used = Unit::Row(c.using(vec![CarriedUse { hash: BlobHash::of(b"bytes"), len: 5 }]));
    assert_eq!(decode(&encode(&used)), Ok(used.clone()), "a held row that uses bytes keeps both");
    // One way of writing it: format 4 holding no readers, or with bytes after it, is refused by its word.
    let plain = encode(&unit(note(None), Vec::new()));
    let as_four = [&[UNIT_FORMAT_NAMES_READERS][..], &postcard::to_allocvec(&Unit::Row(match unit(note(None), Vec::new()) { Unit::Row(c) => c, _ => unreachable!() })).unwrap(), &[0]].concat();
    assert_ne!(plain, as_four);
    assert_eq!(decode(&as_four).unwrap_err().word, words::UNIT_FORMAT);
    let mut trailing = encode(&used);
    trailing.push(0);
    assert_eq!(decode(&trailing).unwrap_err().word, words::UNIT_FORMAT);
}


#[test]
fn opened_row_clears_peer_lineage_readers_without_stripping_non_named_floors() {
    use crate::tests::{Copy, Vault, mid};
    use core_memory::{Lineage, SealCause, SourceMark, holders_key, lineage_key};
    use core_rows::memory::{Holders, KIND_HOLDERS};
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Batch, Draft, Stamp, View};
    use std::collections::{BTreeMap, BTreeSet};

    let v = Vault::of(&["a", "b"]);
    let mut peer = Copy::new("b", true, true);
    let place = world("w1");
    let src_key = note_key("src");
    let base_lineage = Lineage {
        written_from: BTreeSet::from([src_key.clone()]),
        sources: BTreeMap::from([(
            src_key.clone(),
            SourceMark::Seen {
                place,
                written: Moment(5),
                level: level::PRIVATE,
            },
        )]),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };

    // Case 1: Peer holds a named-only held row + lineage + holders list; arriving opened row
    // with identical Lineage payload and `readers: None` clears lineage `readers` and drops holders.
    let key1 = note_key("opened-carried");
    let lkey1 = lineage_key(&key1);
    let hkey1 = holders_key(&key1);
    let alice_only = Some(Readers::named([id("alice")]));
    peer.write(
        10,
        Batch::new()
            .put(Draft::of(key1.clone(), NOTE, place, &"hello".to_string()).with_readers(alice_only.clone()))
            .put(
                Draft::of(lkey1.clone(), core_memory::shapes::KIND_LINEAGE, place, &base_lineage)
                    .with_readers(alice_only.clone()),
            )
            .put(
                Draft::of(hkey1.clone(), KIND_HOLDERS, place, &Holders::of_writer(id("alice")))
                    .with_readers(alice_only.clone()),
            ),
    );
    let opened_row1 = Row::new(
        NOTE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(20),
            basis: id("open-1"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&"hello".to_string()).unwrap(),
    );
    let opened_lin1 = Row::new(
        core_memory::shapes::KIND_LINEAGE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(20),
            basis: id("open-1"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&base_lineage).unwrap(),
    );
    let u1 = Unit::Row(CarriedRow::new(
        key1.clone(),
        opened_row1,
        MergeRule::LaterStamp,
        vec![(lkey1.clone(), opened_lin1)],
    ));
    peer.take(&v, mid("a"), &u1).expect("opened row lands on peer");
    let view = peer.view();
    assert_eq!(view.get(&key1).expect("row").readers, None);
    assert_eq!(
        view.get(&lkey1).expect("lineage").readers,
        None,
        "carried path clears named-only lineage readers when parent opens"
    );
    assert!(view.get(&hkey1).is_none(), "stale holders row is deleted");

    // Case 2: Peer holds a sealed lineage with named-only readers; arriving opened row takes
    // the join/seal path, keeps the seal, and still clears the named-only readers to `None`.
    let key2 = note_key("opened-joined");
    let lkey2 = lineage_key(&key2);
    let sealed_lineage = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..base_lineage.clone()
    };
    peer.write(
        10,
        Batch::new()
            .put(Draft::of(key2.clone(), NOTE, place, &"sealed".to_string()).with_readers(alice_only.clone()))
            .put(
                Draft::of(lkey2.clone(), core_memory::shapes::KIND_LINEAGE, place, &sealed_lineage)
                    .with_readers(alice_only.clone()),
            ),
    );
    let opened_row2 = Row::new(
        NOTE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(25),
            basis: id("open-2"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&"sealed".to_string()).unwrap(),
    );
    let opened_lin2 = Row::new(
        core_memory::shapes::KIND_LINEAGE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(25),
            basis: id("open-2"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&base_lineage).unwrap(),
    );
    let u2 = Unit::Row(CarriedRow::new(
        key2.clone(),
        opened_row2,
        MergeRule::LaterStamp,
        vec![(lkey2.clone(), opened_lin2)],
    ));
    peer.take(&v, mid("a"), &u2).expect("opened sealed row lands");
    let view2 = peer.view();
    let lin2 = view2.get(&lkey2).expect("joined lineage");
    assert_eq!(
        lin2.readers, None,
        "join/seal path clears named-only lineage readers when parent opens"
    );
    assert_eq!(
        lin2.read::<Lineage>().expect("decodes").sealed,
        Some(SealCause::SourceRedacted),
        "existing seal is preserved"
    );

    // Case 3: Peer holds a lineage with a non-named roster floor; arriving `readers: None`
    // MUST NOT strip the roster floor.
    let key3 = note_key("rostered");
    let lkey3 = lineage_key(&key3);
    let roster_floor = Some(Readers::named([id("alice")]).meet(&Readers::roster(id("room-1"))));
    peer.write(
        10,
        Batch::new()
            .put(Draft::of(key3.clone(), NOTE, place, &"rostered".to_string()).with_readers(roster_floor.clone()))
            .put(
                Draft::of(lkey3.clone(), core_memory::shapes::KIND_LINEAGE, place, &base_lineage)
                    .with_readers(roster_floor.clone()),
            ),
    );
    let arriving_row3 = Row::new(
        NOTE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(30),
            basis: id("open-3"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&"rostered".to_string()).unwrap(),
    );
    let arriving_lin3 = Row::new(
        core_memory::shapes::KIND_LINEAGE,
        place,
        Stamp {
            who: id("alice"),
            when: Moment(30),
            basis: id("open-3"),
            machine: mid("a").0,
        },
        postcard::to_allocvec(&base_lineage).unwrap(),
    );
    let u3 = Unit::Row(CarriedRow::new(
        key3.clone(),
        arriving_row3,
        MergeRule::LaterStamp,
        vec![(lkey3.clone(), arriving_lin3)],
    ));
    peer.take(&v, mid("a"), &u3).expect("rostered unit processed");
    let view3 = peer.view();
    assert_eq!(
        view3.get(&lkey3).expect("rostered lineage").readers,
        roster_floor,
        "non-named roster floor on lineage must never be stripped"
    );
}
