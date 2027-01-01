//! A peer may carry a row's own lineage, subject to the parent's carriage and the writer's removal cut.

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

fn note_with(with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(note_key("n"), row_by("a", 1, NOTE, world("w1"), "x"), MergeRule::LaterStamp, with))
}

fn lineage_row(machine: &str, at: u64, place: Place) -> Row {
    let mut row = row_by(machine, at, KIND_LINEAGE, place, "");
    row.body = postcard::to_allocvec(&Lineage::default()).expect("a lineage encodes");
    row
}

/// Each invalid companion has a later stamp than the row it could overwrite.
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
fn a_fresh_state_lands_beside_a_row_only_that_rows_lineage() {
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    let own = (lineage_key(&note_key("n")), lineage_row("a", 2, world("w1")));
    let mut with = rows_that_may_not_ride();
    with.push(own.clone());
    let alone = Unit::Row(CarriedRow::new(lineage_key(&note_key("other")), lineage_row("a", 2, world("w1")), MergeRule::LaterStamp, Vec::new()));
    let as_catalogue = Unit::Catalogue(CatalogueUnit::new(lineage_key(&note_key("other")), lineage_row("a", 2, world("w1"))));
    b.replace_from(mid("a"), &[note_with(with), alone, as_catalogue], 50);
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine", "the row held here stands");
    for (key, _) in rows_that_may_not_ride() {
        assert_eq!(b.view().get(&key).is_some(), key == tag, "nothing of {} landed", key.table);
    }
    assert!(b.view().get(&note_key("n")).is_some() && b.view().get(&own.0).is_some(), "the row and its own lineage landed");
}

fn lineage_from(machine: &str, at: u64, sources: &[&str], sealed: Option<SealCause>) -> Row {
    let mut row = lineage_row(machine, at, world("w1"));
    let sources = sources.iter().map(|s| (note_key(s), SourceMark::Unknown)).collect();
    row.body = postcard::to_allocvec(&Lineage { sources, sealed, ..Lineage::default() }).expect("a lineage encodes");
    row
}

/// A post-removal lineage may supply sources to a local seal, never its own authority.
#[test]
fn a_lineage_past_the_removal_cut_lands_its_row_and_is_written_sealed_here() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.removed_through.insert(mid("c"), Moment(5));
    let own = lineage_key(&note_key("n"));
    let mut b = Copy::new("b", true, false);
    let late = note_with(vec![(own.clone(), lineage_from("c", 6, &["s"], Some(SealCause::SourceErased)))]);
    assert_eq!(b.take(&v, mid("a"), &late).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert!(b.view().get(&note_key("n")).is_some(), "the row of a standing machine landed");
    assert_eq!(b.view().get(&own).unwrap().stamp.machine, mid("b").0, "the lineage is this machine's own write");
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!((here.sealed, here.sources.contains_key(&note_key("s"))), (Some(SealCause::SourceErased), true));
    assert_eq!(b.take(&v, mid("a"), &late).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Unchanged), "the next exchange writes nothing");
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("c", 6, &["s"], None))])).expect("the row is not refused");
    let here = lineage_of(&b.view(), &note_key("n")).unwrap();
    assert_eq!((here.sealed, here.sources.contains_key(&note_key("s"))), (Some(SealCause::SourceRedacted), true));
    let mut elsewhere = lineage_from("c", 6, &[], None);
    elsewhere.place = world("w2");
    assert_eq!(b.take(&v, mid("a"), &note_with(vec![(own.clone(), elsewhere)])).unwrap_err().word, words::NOT_ITS_LINEAGE);
}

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

/// Deleting metadata could remove a seal or revive content suppressed by another mark.
#[test]
fn a_mark_that_arrives_names_content_never_a_lineage_a_mark_or_a_row_of_the_cores_own() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let own = lineage_key(&note_key("n"));
    b.take(&v, mid("a"), &note_with(vec![(own.clone(), lineage_from("a", 2, &["s"], Some(SealCause::SourceErased)))])).expect("a row with its sealed lineage");
    let redaction = mark_key_of(&note_key("s"));
    let grant = RowKey::new(Name::new("grant.grant"), b"k".to_vec());
    b.write(1, Batch::new().put(Draft::of(redaction.clone(), KIND_REDACTION_MARK, world("w1"), &Mark::Redacted { at: Moment(1) })).put(Draft::of(grant.clone(), Name::new("grant.grant"), world("w1"), &"mine".to_string())));
    b.take(&v, mid("a"), &delete_mark_unit("a", 3, &note_key("gone"), world("w1"))).expect("a delete mark of a note");
    let delete_mark = mark_key_in(TABLE_DELETE_MARK, &note_key("gone"));
    let held: Vec<(RowKey, Row)> = [&own, &redaction, &grant, &delete_mark].into_iter().map(|k| (k.clone(), b.view().get(k).expect("held here"))).collect();
    for (key, row) in &held {
        let refused = b.take(&v, mid("a"), &delete_mark_unit("a", 9_000_000, key, world("w1")));
        assert_eq!(b.view().get(key).as_ref(), Some(row), "Replica's delete mark took out a row of {}", key.table);
        assert_eq!(refused.map(|t| t.0).map_err(|r| r.word), Err(words::NOT_A_MARK), "Replica's delete mark for a row of {}", key.table);
    }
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
    // Older stamps may still add sources.
    let earlier = note_with(vec![(own.clone(), lineage_from("a", 1, &["s", "t", "u"], Some(SealCause::SourceErased)))]);
    assert_eq!(b.take(&v, mid("a"), &earlier).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert_eq!(lineage_of(&b.view(), &note_key("n")).unwrap().sources.len(), 3, "a lineage sealed here only grows, whatever the stamps say");
}

/// A shared source at different places has unknown sensitivity. At one place the stricter level wins.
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

/// Redaction marks travel at world scope. Their grant cannot authorize attached rows.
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

/// Only a change in the standing row warrants replacing its local seal.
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
