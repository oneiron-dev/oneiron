//! A row that rides beside a unit's own row (`CarriedRow::with`) is that row's lineage and nothing
//! else, at that row's place (which both Grants were asked for). A lineage a removed machine
//! wrote after its cut does not refuse its row: this machine writes it sealed where it holds none,
//! and keeps the one it holds. A lineage sealed here is never unsealed by one that arrives. A
//! lineage never lands as a unit's own row, nor any row of another table as a catalogue unit. A
//! fresh state of a part (`take_replacement`) takes beside a row only its lineage too.

use crate::behind::{move_copy, take_replacement};
use crate::life::{BehindMove, BehindState};
use crate::holding::Carriage;
use crate::tests::{Copy, NOTE, TAG, Vault, delete_mark_unit, mid, note_key, row_by, world};
use crate::unit::{CarriedRow, CatalogueUnit, MarkUnit, Unit, mark_key_in};
use crate::{MergeRule, TABLE_DELETE_MARK, words};
use core_base::register::Name;
use crate::receive::Outcome;
use core_memory::{Lineage, Mark, PresenceState, SealCause, SourceMark, lineage_key, lineage_of, mark_key_of};
use core_memory::shapes::{KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_REDACTION_MARK};
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use std::collections::BTreeSet;

/// The note "n" of machine A at world w1, with `with` beside it.
fn note_with(with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(note_key("n"), row_by("a", 1, NOTE, world("w1"), "x"), MergeRule::LaterStamp, with))
}

/// A lineage row as machine `machine` would send it, at `place`.
fn lineage_row(machine: &str, at: u64, place: Place) -> Row {
    let mut row = row_by(machine, at, KIND_LINEAGE, place, "");
    row.body = postcard::to_allocvec(&Lineage::default()).expect("a lineage encodes");
    row
}

/// One row of each table a peer must not write beside its own row, stamped far ahead: a kind that
/// stays on one machine, a secret's custody, a Setting's value and its mark, a view of the fold, an
/// act no frame verified, a plain row of another key, and the lineage of another row.
fn rows_that_may_not_ride() -> Vec<(RowKey, Row)> {
    let ahead = 9_000_000;
    let by_table = |table: &'static str| {
        let name = Name::new(table);
        (RowKey::new(name.clone(), b"k".to_vec()), row_by("a", ahead, name, world("w1"), "theirs"))
    };
    vec![
        (RowKey::new(TAG, b"t".to_vec()), row_by("a", ahead, TAG, world("w1"), "theirs")),
        by_table("secret.custody"),
        by_table("setting.value"),
        by_table("setting.mark"),
        by_table("grant.grant"),
        (RowKey::new(core_vault::log::TABLE_ACT, b"k".to_vec()), row_by("a", ahead, Name::new("vault.act"), core_vault::log::log_place(), "theirs")),
        (note_key("other"), row_by("a", ahead, NOTE, world("w1"), "theirs")),
        (lineage_key(&note_key("other")), lineage_row("a", ahead, world("w1"))),
    ]
}

#[test]
fn a_row_that_lands_with_a_unit_passes_the_checks_of_a_row() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    for (key, row) in rows_that_may_not_ride() {
        let refused = b.take(&v, mid("a"), &note_with(vec![(key.clone(), row)]));
        assert_eq!(refused.map_err(|r| r.word), Err(words::NOT_ITS_LINEAGE), "a row of {} beside a note", key.table);
        assert!(b.view().get(&note_key("n")).is_none(), "the unit is refused whole");
        assert_eq!(b.view().get(&key).is_some(), key == tag, "nothing of {} landed", key.table);
    }
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine", "the row held here stands");
}

#[test]
fn the_lineage_beside_a_row_sits_at_the_rows_place() {
    let own = lineage_key(&note_key("n"));
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    // At another place, also one both Grants admit: it is not the row's lineage.
    let elsewhere = note_with(vec![(own.clone(), lineage_row("a", 2, world("w2")))]);
    assert_eq!(b.take(&v, mid("a"), &elsewhere).unwrap_err().word, words::NOT_ITS_LINEAGE);
    assert!(b.view().get(&note_key("n")).is_none() && b.view().get(&own).is_none(), "nothing of the unit landed");
    // The row's own lineage, at the row's place, lands with it as before.
    let whole = note_with(vec![(own.clone(), lineage_row("a", 2, world("w1")))]);
    b.take(&v, mid("a"), &whole).expect("a row with its own lineage");
    assert_eq!(lineage_of(&b.view(), &note_key("n")), Some(Lineage::default()));
}

/// The twin of the fault: a fresh state of a part lands the rows of its units, and took whatever
/// rode beside one.
#[test]
fn a_fresh_state_lands_beside_a_row_only_that_rows_lineage() {
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    for (at, by, to) in [(2, BehindMove::Fill, BehindState::Behind), (3, BehindMove::FallBehindErase, BehindState::BehindErase)] {
        let moved = move_copy(&b.view(), mid("a"), by, to, None).expect("the copy falls behind an erase");
        b.write(at, moved);
    }
    let own = (lineage_key(&note_key("n")), lineage_row("a", 2, world("w1")));
    let mut with = rows_that_may_not_ride();
    with.push(own.clone());
    // A lineage as a unit's own row is left out of a fresh state.
    let alone = Unit::Row(CarriedRow::new(lineage_key(&note_key("other")), lineage_row("a", 2, world("w1")), MergeRule::LaterStamp, Vec::new()));
    // Nor does one land as a catalogue unit.
    let as_catalogue = Unit::Catalogue(CatalogueUnit::new(lineage_key(&note_key("other")), lineage_row("a", 2, world("w1"))));
    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &[note_with(with), alone, as_catalogue], &BTreeSet::new()).expect("a fresh state");
    let stamp = b.stamp(50);
    b.handle.apply(taken.into_change(&stamp)).expect("the fresh state lands");
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine", "the row held here stands");
    for (key, _) in rows_that_may_not_ride() {
        assert_eq!(b.view().get(&key).is_some(), key == tag, "nothing of {} landed", key.table);
    }
    assert!(b.view().get(&note_key("n")).is_some() && b.view().get(&own.0).is_some(), "the row and its own lineage landed");
}

/// A lineage with these sources, sealed or not, as machine `machine` would send it at w1.
fn lineage_from(machine: &str, at: u64, sources: &[&str], sealed: Option<SealCause>) -> Row {
    let mut row = lineage_row(machine, at, world("w1"));
    let sources = sources.iter().map(|s| (note_key(s), SourceMark::Unknown)).collect();
    row.body = postcard::to_allocvec(&Lineage { sources, sealed, ..Lineage::default() }).expect("a lineage encodes");
    row
}

/// The door of the second reading (MED 1): a lineage sent as a unit's OWN row landed by the later
/// stamp over a lineage sealed here, and the row read as not sealed again.
#[test]
fn a_lineage_never_lands_as_a_units_own_row() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let own = lineage_key(&note_key("n"));
    let sealed = lineage_from("a", 2, &["s"], Some(SealCause::SourceErased));
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), sealed)])).expect("a row with its sealed lineage");
    let unsealed = Unit::Row(CarriedRow::new(own.clone(), lineage_from("a", 9_000_000, &[], None), MergeRule::LaterStamp, Vec::new()));
    assert_eq!(b.take(&v, mid("a"), &unsealed).unwrap_err().word, words::NOT_ITS_LINEAGE);
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sealed, Some(SealCause::SourceErased), "the seal held here stands");
}

/// The promise of the second reading (MED 2): a lineage that fails ONLY the removal cut (a removed
/// machine wrote it after the point its remover saw) does not keep its row out. The row lands, and
/// this machine writes the lineage itself, sealed, with every source the two name.
#[test]
fn a_lineage_past_the_removal_cut_lands_its_row_and_is_written_sealed_here() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.removed_through.insert(mid("c"), Moment(5));
    let own = lineage_key(&note_key("n"));
    // The case that is met: C sealed the lineage after its cut, and A still holds it so.
    let mut b = Copy::new("b", true, false);
    let late = note_with(vec![(own.clone(), lineage_from("c", 6, &["s"], Some(SealCause::SourceErased)))]);
    assert_eq!(b.take(&v, mid("a"), &late).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert!(b.view().get(&note_key("n")).is_some(), "the row of a standing machine landed");
    assert_eq!(b.view().get(&own).unwrap().stamp.machine, mid("b").0, "the lineage is this machine's own write");
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!((here.sealed, here.sources.contains_key(&note_key("s"))), (Some(SealCause::SourceErased), true));
    assert_eq!(b.take(&v, mid("a"), &late).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the next exchange writes nothing");
    // One that is not sealed and has no lineage held here still lands its row sealed, as by a redaction.
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("c", 6, &["s"], None))])).expect("the row is not refused");
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!((here.sealed, here.sources.contains_key(&note_key("s"))), (Some(SealCause::SourceRedacted), true));
    // Past the cut or not, a lineage at another place than its row's still refuses the unit.
    let mut elsewhere = lineage_from("c", 6, &[], None);
    elsewhere.place = world("w2");
    assert_eq!(b.take(&v, mid("a"), &note_with(vec![(own.clone(), elsewhere)])).unwrap_err().word, words::NOT_ITS_LINEAGE);
}

/// A lineage sealed here on arrival is written ONCE: while the sender's copy is still unsealed,
/// the next exchange of the same unit writes nothing (no new stamp, no index upkeep).
#[test]
fn a_lineage_sealed_here_is_not_written_again_at_the_next_exchange() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    // The source "s" is redacted here; A's copy of the lineage of "n" does not know it.
    let redacted = Draft::of(mark_key_of(&note_key("s")), KIND_REDACTION_MARK, world("w1"), &Mark::Redacted { at: Moment(1) });
    b.write(1, Batch::new().put(redacted));
    let unit = note_with(vec![(lineage_key(&note_key("n")), lineage_from("a", 2, &["s"], None))]);
    assert_eq!(b.take(&v, mid("a"), &unit).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sealed, Some(SealCause::SourceRedacted));
    assert_eq!(b.take(&v, mid("a"), &unit).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the seal is written once");
}

/// The door of the third reading (HIGH): a catalogue unit was asked no table, so a row of any
/// table landed as one by the later stamp: a lineage over the one sealed here, a Grant, a Setting,
/// a secret's custody. It lands only at a key of the catalogue's own table.
#[test]
fn a_catalogue_unit_lands_only_in_the_catalogues_table() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let own = lineage_key(&note_key("n"));
    let sealed = lineage_from("a", 2, &["s"], Some(SealCause::SourceErased));
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), sealed)])).expect("a row with its sealed lineage");
    let mut elsewhere = rows_that_may_not_ride();
    elsewhere.push((own.clone(), lineage_from("a", 9_000_000, &[], None)));
    for (key, row) in elsewhere {
        let refused = b.take(&v, mid("a"), &Unit::Catalogue(CatalogueUnit::new(key.clone(), row)));
        assert_eq!(refused.map_err(|r| r.word), Err(words::NOT_IN_THE_CATALOGUE), "a row of {} as a catalogue unit", key.table);
        assert_eq!(b.view().get(&key).is_some(), key == own, "nothing of {} landed", key.table);
    }
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sealed, Some(SealCause::SourceErased), "the seal held here stands");
}

/// The door of the fourth reading (HIGH): a mark names content. A peer's delete mark whose key was the KEY OF A
/// LINEAGE took the lineage sealed here out, and its row, with no lineage, read as ground truth again; one that
/// named a mark took the mark out, and the row it kept out could come back. No mark that arrives names a side row
/// of Memory's (a lineage, a mark) or a row of a table only the core's own moves take out (a Grant, Replica's own
/// delete mark): Replica's mark is refused here, Memory's mark by Memory's own move.
#[test]
fn a_mark_that_arrives_names_content_never_a_lineage_a_mark_or_a_row_of_the_cores_own() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let own = lineage_key(&note_key("n"));
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("a", 2, &["s"], Some(SealCause::SourceErased)))])).expect("a row with its sealed lineage");
    // A redaction mark of Memory's, a delete mark of Replica's and a Grant's row, each held here.
    let redaction = mark_key_of(&note_key("s"));
    let grant = RowKey::new(Name::new("grant.grant"), b"k".to_vec());
    b.write(1, Batch::new().put(Draft::of(redaction.clone(), KIND_REDACTION_MARK, world("w1"), &Mark::Redacted { at: Moment(1) })).put(Draft::of(grant.clone(), Name::new("grant.grant"), world("w1"), &"mine".to_string())));
    b.take(&v, mid("a"), &delete_mark_unit("a", 3, &note_key("gone"), world("w1"))).expect("a delete mark of a note");
    let delete_mark = mark_key_in(TABLE_DELETE_MARK, &note_key("gone"));
    let held: Vec<(RowKey, Row)> = [&own, &redaction, &grant, &delete_mark].into_iter().map(|k| (k.clone(), b.view().get(k).expect("held here"))).collect();
    // Replica's delete mark, stamped far ahead, for each of them.
    for (key, row) in &held {
        let refused = b.take(&v, mid("a"), &delete_mark_unit("a", 9_000_000, key, world("w1")));
        assert_eq!(b.view().get(key).as_ref(), Some(row), "Replica's delete mark took out a row of {}", key.table);
        assert_eq!(refused.map(|t| t.0).map_err(|r| r.word), Err(words::NOT_A_MARK), "Replica's delete mark for a row of {}", key.table);
    }
    // Memory's delete mark and Memory's erase mark for the lineage, as a machine that is in would send them.
    let deleted = Mark::Deleted { at: Moment(9), by_retention: false, parts: Vec::new(), kind: None };
    let erased = Mark::Erased { at: Moment(9), case: own.clone(), stage: PresenceState::EraseBegun, detail: None, kind: None };
    for (at, kind, mark) in [(10, KIND_DELETE_MARK, deleted), (11, KIND_ERASE_MARK, erased)] {
        let erase = matches!(mark, Mark::Erased { .. });
        a.write(at, Batch::new().put(Draft::of(mark_key_of(&own), kind, world("w1"), &mark)));
        let unit = MarkUnit::new(mark_key_of(&own), a.view().get(&mark_key_of(&own)).expect("the sender holds the mark"));
        let refused = b.take(&v, mid("a"), &if erase { Unit::EraseMark(unit) } else { Unit::DeleteMark(unit) });
        assert_eq!(refused.map(|t| t.0).map_err(|r| r.word), Err(core_memory::words::NOT_A_MARK), "Memory's mark for a lineage (erase: {erase})");
    }
    for (key, row) in held {
        assert_eq!(b.view().get(&key), Some(row), "the row of {} held here stands as it was", key.table);
    }
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sealed, Some(SealCause::SourceErased), "the seal held here stands");
}

/// The door of the third reading (MED 1): a lineage only grows. One that arrives BESIDE its row,
/// believed, stamped ahead, unsealed and naming fewer sources, replaced the lineage sealed here by
/// the later stamp. The seal and the sources held here stay; a source it adds is joined in.
#[test]
fn a_lineage_beside_its_row_never_unseals_the_one_sealed_here() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let own = lineage_key(&note_key("n"));
    let sealed = lineage_from("a", 2, &["s"], Some(SealCause::SourceErased));
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), sealed)])).expect("a row with its sealed lineage");
    let held = b.view().get(&own).unwrap();
    let empty = note_with(vec![(own.clone(), lineage_from("a", 9_000_000, &[], None))]);
    assert_eq!(b.take(&v, mid("a"), &empty).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "it adds nothing: nothing is written");
    assert_eq!(b.view().get(&own).unwrap(), held, "the lineage sealed here stands as it was");
    let other = note_with(vec![(own.clone(), lineage_from("a", 9_000_001, &["t"], None))]);
    assert_eq!(b.take(&v, mid("a"), &other).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!((here.sealed, here.sources.len()), (Some(SealCause::SourceErased), 2), "joined: the seal and both sources");
    assert_eq!(b.take(&v, mid("a"), &other).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the join is written once");
    // One that names every source held and one more, sealed alike, under an EARLIER stamp than the
    // one held: by the later stamp it would be dropped whole. Its source is joined in too.
    let earlier = note_with(vec![(own.clone(), lineage_from("a", 1, &["s", "t", "u"], Some(SealCause::SourceErased)))]);
    assert_eq!(b.take(&v, mid("a"), &earlier).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sources.len(), 3, "a lineage sealed here only grows, whatever the stamps say");
}

/// The door of the fourth reading (MED 1): the join under a lineage sealed here is Memory's rule for two writes of
/// one row. A source both read stands at the HIGHER of the two levels where both saw it at one place, and is
/// unknown where they saw it at two: the held reading alone admitted, once the Owner opened the seal, a reader the
/// arriving reading refused.
#[test]
fn a_join_under_a_seal_held_here_never_lowers_a_sources_level() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let own = lineage_key(&note_key("n"));
    let seen = |place: Place, level: u8| SourceMark::Seen { place, written: Moment(1), level };
    let reading = |at: u64, sources: &[(&str, SourceMark)], sealed: Option<SealCause>| {
        let mut row = lineage_row("a", at, world("w1"));
        let sources = sources.iter().map(|(s, m)| (note_key(s), *m)).collect();
        row.body = postcard::to_allocvec(&Lineage { sources, sealed, ..Lineage::default() }).expect("a lineage encodes");
        note_with(vec![(own.clone(), row)])
    };
    let held = [("s", seen(world("w1"), 1)), ("t", seen(world("w1"), 1)), ("u", seen(world("w1"), 2))];
    b.take(&v, mid("a"), &reading(2, &held, Some(SealCause::SourceErased))).expect("a row with its sealed lineage");
    let later = [("s", seen(world("w1"), 2)), ("t", seen(world("w2"), 1)), ("u", seen(world("w1"), 1))];
    assert_eq!(b.take(&v, mid("a"), &reading(9, &later, None)).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!(here.sealed, Some(SealCause::SourceErased), "the seal held here stands");
    assert_eq!(here.sources[&note_key("s")], seen(world("w1"), 2), "the higher level of the two readings");
    assert_eq!(here.sources[&note_key("t")], SourceMark::Unknown, "two places: no one place stands for both");
    assert_eq!(here.sources[&note_key("u")], seen(world("w1"), 2), "a lower arriving level lowers nothing");
    assert_eq!(b.take(&v, mid("a"), &reading(9, &later, None)).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the join is written once");
}

/// The door of the third reading (MED 2): a lineage that is NOT believed (a removed machine wrote
/// it after its cut) sealed a row whose own believed lineage is held here, and the seal, this
/// machine's own write, then spread to every peer. The lineage held here stays as it is.
#[test]
fn a_lineage_past_the_removal_cut_never_seals_a_row_whose_lineage_is_held_here() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.removed_through.insert(mid("c"), Moment(5));
    let own = lineage_key(&note_key("n"));
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("a", 2, &["s"], None))])).expect("a row with its lineage");
    let held = b.view().get(&own).unwrap();
    for late in [lineage_from("c", 6, &[], None), lineage_from("c", 6, &["t"], Some(SealCause::SourceErased))] {
        let unit = note_with(vec![(own.clone(), late)]);
        assert_eq!(b.take(&v, mid("a"), &unit).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the row is not refused, nothing is written");
        assert_eq!(b.view().get(&own).unwrap(), held, "the believed lineage held here stands, not sealed");
    }
}

/// A redaction mark travels as a row and is carried by its row's WORLD, so the two Grants were not
/// asked for the place of a row beside it. A mark has no lineage: nothing rides beside one.
#[test]
fn nothing_rides_beside_a_mark_sent_as_a_row() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, false);
    let mut b = Copy::new("b", true, false);
    let key = mark_key_of(&note_key("s"));
    a.write(3, Batch::new().put(Draft::of(key.clone(), KIND_REDACTION_MARK, world("w1"), &Mark::Redacted { at: Moment(1) })));
    let mark = a.view().get(&key).unwrap();
    let beside = vec![(lineage_key(&key), lineage_row("a", 4, world("w1")))];
    let unit = Unit::Row(CarriedRow::new(key.clone(), mark.clone(), MergeRule::StrongerMark, beside));
    assert_eq!(b.take(&v, mid("a"), &unit).unwrap_err().word, words::NOT_ITS_LINEAGE);
    assert!(b.view().get(&key).is_none() && b.view().get(&lineage_key(&key)).is_none(), "nothing of the unit landed");
    let alone = Unit::Row(CarriedRow::new(key.clone(), mark, MergeRule::StrongerMark, Vec::new()));
    assert_eq!(b.take(&v, mid("a"), &alone).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied), "the mark alone lands as before");
}

/// The door of the fourth reading (MED 2): a row that LANDS as a new version beside a lineage that is not believed
/// kept the lineage held here for its OLD words, unsealed, so the sources of the new words were on no lineage here.
/// The row lands sealed, as where no lineage is held (the Owner opens), with the sources of both; the lineage held
/// is kept as it is only where the unit's own row did not land.
#[test]
fn a_row_that_lands_anew_beside_a_lineage_past_the_removal_cut_is_sealed_here() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.removed_through.insert(mid("c"), Moment(5));
    let own = lineage_key(&note_key("n"));
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("a", 2, &["s"], None))])).expect("a row with its lineage");
    let anew = Unit::Row(CarriedRow::new(note_key("n"), row_by("a", 7, NOTE, world("w1"), "new words"), MergeRule::LaterStamp, vec![(own.clone(), lineage_from("c", 6, &["t"], None))]));
    assert_eq!(b.take(&v, mid("a"), &anew).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert_eq!(b.view().get(&note_key("n")).unwrap().read::<String>().unwrap(), "new words", "the believed row landed");
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!(here.sealed, Some(SealCause::SourceRedacted), "the new words are sealed here until the Owner opens them");
    assert_eq!(here.sources.keys().collect::<Vec<_>>(), [&note_key("s"), &note_key("t")], "the sources held here and the ones it carried");
    assert_eq!(b.view().get(&own).unwrap().stamp.machine, mid("b").0, "the lineage is this machine's own write");
    assert_eq!(b.take(&v, mid("a"), &anew).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the row is held now: nothing more is written");
}
