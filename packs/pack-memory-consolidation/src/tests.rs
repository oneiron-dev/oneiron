//! The declaration's own tests.

use crate::{declaration, keys};
use core_pack::validate;

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(d.pin(), core_pack_api::CompiledBody::pin(&crate::body()));
    assert_eq!(core_pack_api::Declaration::decode(&d.encode()).expect("it reads back"), d.canonical());
}

/// Two keys are risky and every other is normal (the brief's ruling (a)).
#[test]
fn the_two_risky_keys_are_marked_and_no_other() {
    let d = declaration();
    let risky: Vec<_> = d.keys.iter().filter(|k| !k.set_by.is_normal()).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::FANOUT_TAINTED, keys::MAY_LIFT_RESTRICTION]);
}

/// The candidate is the form the pack `extract` answers, byte for byte: a caller hands `consolidate.settle` what
/// `extract.candidates` gave it, unchanged (both subjects, every field filled).
#[test]
fn the_candidate_reads_the_bytes_of_the_extractors_candidate() {
    use crate::forms as ours;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::RowKey;
    use pack_claim_extraction::forms as theirs;
    let id = |n: u8| Id::of(Purpose::new("consolidate.test"), &[&[n]]);
    let (source, text, entity) = (RowKey::by_id(TABLE_RECORD, id(1)), RowKey::by_id(TABLE_RECORD, id(2)), RowKey::by_id(TABLE_ENTITY, id(3)));
    for named in [false, true] {
        let extracted = theirs::Candidate {
            source: theirs::SourceAt { key: source.clone(), version: id(4) },
            place: Place::whole_world(id(5)),
            text_row: text.clone(),
            passage: theirs::ByteSpan { start: 3, end: 90 },
            quote: theirs::ByteSpan { start: 10, end: 25 },
            whitespace_folded: true,
            subject: if named { theirs::Subject::Named { kind: "person".into(), name: "Ana".into() } } else { theirs::Subject::Entity { entity: entity.clone() } },
            predicate: "lives_in".into(),
            value: "Porto".into(),
            confidence: 870,
            speaker: theirs::Speaker::Counterparty,
            imported: true,
            made_from: theirs::MadeFrom::Model,
            hints: vec!["where does Ana live".into()],
            evidence: vec![theirs::Cited { text: theirs::SourceAt { key: text.clone(), version: id(6) }, quote: theirs::ByteSpan { start: 10, end: 25 }, whitespace_folded: false }],
            witnesses: vec![theirs::SourceAt { key: text.clone(), version: id(6) }],
        };
        let bytes = postcard::to_allocvec(&extracted).expect("plain data");
        let read: ours::Candidate = postcard::from_bytes(&bytes).expect("this pack reads the extractor's candidate");
        assert_eq!(postcard::to_allocvec(&read).expect("plain data"), bytes);
        assert_eq!((read.quote.start, read.confidence, read.speaker, read.made_from), (10, 870, ours::Speaker::Counterparty, ours::MadeFrom::Model));
        assert_eq!(matches!(read.subject, ours::Subject::Named { .. }), named);
    }
}

/// The upkeep's marker rule: two or more live replacements of one claim, all at one place; never across two places.
#[test]
fn a_marker_is_due_for_two_live_replacements_at_one_place_and_never_across_two() {
    use crate::body::two_live_replacements;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::TABLE_CLAIM;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::RowKey;
    let id = |n: u8| Id::of(Purpose::new("consolidate.test"), &[&[n]]);
    let (a, b) = (RowKey::by_id(TABLE_CLAIM, id(1)), RowKey::by_id(TABLE_CLAIM, id(2)));
    let (here, there) = (Place::whole_world(id(8)), Place::whole_world(id(9)));
    assert_eq!(two_live_replacements([(a.clone(), here)]), Vec::<Vec<RowKey>>::new(), "one live replacement is no conflict");
    assert_eq!(two_live_replacements([]), Vec::<Vec<RowKey>>::new());
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(two_live_replacements([(b.clone(), here), (a.clone(), here), (a.clone(), here)]), vec![both], "the members once each, in key order");
    assert_eq!(two_live_replacements([(a.clone(), here), (b.clone(), there)]), Vec::<Vec<RowKey>>::new(), "a marker sits at one place and joins no two");
    // Line 16 of the reading: a third live replacement at another place leaves the two of one place their marker.
    let c = RowKey::by_id(TABLE_CLAIM, id(3));
    let mut two = vec![a.clone(), b.clone()];
    two.sort();
    assert_eq!(two_live_replacements([(a, here), (b, here), (c, there)]), vec![two], "grouped by place first");
}

/// Line 3 of the reading: one deadline of quiet, read by the page and the archive alike. A restore at T with the
/// quiet time Q makes a claim whose activity is long past quiet again at exactly T+Q, not at T+2Q.
#[test]
fn the_one_deadline_of_quiet_is_the_later_of_activity_plus_quiet_and_a_restores_window() {
    use crate::body::quiet_from;
    let (restore, quiet) = (1_000_000u64, 30u64);
    let until = Some(restore + quiet);
    assert_eq!(quiet_from(10, until, quiet), restore + quiet, "activity long past: the restore's window decides");
    let quiet_at = |at: u64| at >= quiet_from(10, until, quiet);
    assert_eq!((quiet_at(restore + quiet - 1), quiet_at(restore + quiet), quiet_at(restore + quiet + 1)), (false, true, true), "just before T+Q, at it, after it");
    assert_eq!(quiet_from(restore + 5, until, quiet), restore + 5 + quiet, "later activity: activity plus Q decides");
    assert_eq!(quiet_from(10, None, quiet), 10 + quiet, "no restore: activity plus Q");
}

/// Line 9 of the reading: an unfinished pass has a fixed, exclusive cutoff kept in the cursor row. A claim written
/// after the pass began, whatever its key, is outside every run of that pass and inside the next pass: counted once.
#[test]
fn the_window_of_a_pass_ends_at_its_fixed_cutoff_and_the_next_passes_window_begins_there() {
    use crate::body::pass_window;
    use crate::forms::CursorRow;
    use core_pack_api::rows::scope::Moment;
    let first = pass_window(&CursorRow::default(), 100);
    assert!(first.contains(Moment(0)) && first.contains(Moment(99)) && !first.contains(Moment(100)), "the first run's cutoff is its own moment, exclusive");
    // The pass goes on at a later run (a key to go on after, the moment it began): the cutoff stays where it began.
    let going_on = CursorRow { after: Some(vec![7]), pass_began: Some(100), ..CursorRow::default() };
    let later = pass_window(&going_on, 500);
    assert!(later.contains(Moment(99)) && !later.contains(Moment(100)) && !later.contains(Moment(250)), "a claim written at 250 is not this pass's");
    // The pass ended: the cursor moved to the cutoff, and the next pass counts from it.
    let next = pass_window(&CursorRow { counted_until: 100, ..CursorRow::default() }, 600);
    assert!(next.contains(Moment(100)) && next.contains(Moment(250)) && !next.contains(Moment(99)), "counted by the next pass, once");
}

proptest::proptest! {
    /// What arrives is data: whatever speaker a caller names, a candidate's trust is never above the label of ANY
    /// record it cites (line 18 of the reading), nor above its speaker's own class; with no label the speaker's class
    /// stands.
    #[test]
    fn a_candidates_trust_is_never_above_the_label_of_any_record_it_cites_or_its_speakers_class(speaker in 0usize..7, imported in proptest::bool::ANY, cited in proptest::collection::vec(0usize..6, 0..4)) {
        use crate::forms::Speaker;
        use core_pack_api::rows::memory::Source;
        let speakers = [Speaker::Person, Speaker::Agent, Speaker::Counterparty, Speaker::System, Speaker::Tool, Speaker::Injected, Speaker::Unknown];
        let labels = [Source::UserStated, Source::Observed, Source::Inferred, Source::Generated, Source::ToolOutput, Source::Imported];
        let cited: Vec<Source> = cited.into_iter().map(|i| labels[i]).collect();
        let alone = crate::body::candidate_evidence(speakers[speaker], imported, &[]);
        let bounded = crate::body::candidate_evidence(speakers[speaker], imported, &cited);
        proptest::prop_assert!(crate::trust::source_rank(bounded) <= crate::trust::source_rank(alone));
        for label in &cited {
            proptest::prop_assert!(crate::trust::source_rank(bounded) <= crate::trust::source_rank(*label));
        }
        if cited.is_empty() {
            proptest::prop_assert_eq!(bounded, alone);
        }
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(16))]
    /// Line 14 of the second reading: on a subject of up to 4,096 claims replacing up to 1,000 claims, the one pass
    /// lists under each replaced claim exactly the heads that replace it, in order: what a filter of the whole subject
    /// for each replaced claim gave, with one walk of the subject instead of one for each.
    #[test]
    fn one_pass_over_a_large_subject_lists_the_live_replacements_of_each_claim_as_a_filter_per_claim_would(olds in proptest::collection::vec(proptest::option::of(0u16..1_000), 0..4_096)) {
        use core_pack_api::base::Id;
        use core_pack_api::rows::scope::Place;
        use core_pack_api::rows::store::RowKey;
        let purpose = core_pack_api::base::fingerprint::Purpose::new("consolidate.test");
        let old_id = |n: u16| Id::of(purpose, &[&n.to_be_bytes()]);
        let place = Place::whole_world(Id::of(purpose, &[b"world"]));
        let keys: Vec<RowKey> = (0..olds.len() as u32).map(|i| RowKey::new(core_pack_api::rows::memory::TABLE_CLAIM, i.to_be_bytes().to_vec())).collect();
        let by_old = crate::body::live_replacements_by_old(keys.iter().zip(&olds).map(|(key, old)| (key, place, old.map(old_id))));
        let replaced: std::collections::BTreeSet<u16> = olds.iter().flatten().copied().collect();
        proptest::prop_assert_eq!(by_old.len(), replaced.len());
        for n in replaced {
            let filtered: Vec<&RowKey> = keys.iter().zip(&olds).filter(|(_, old)| **old == Some(n)).map(|(key, _)| key).collect();
            proptest::prop_assert_eq!(by_old[&old_id(n)].iter().map(|(key, _)| *key).collect::<Vec<_>>(), filtered);
        }
    }
}

/// Line 29 of the second reading: a cursor that goes on after a claim's key is written from that claim (an erase of
/// the claim takes it); a cursor that holds no key is written from nothing.
#[test]
fn the_claim_a_cursor_is_written_from_is_the_one_whose_key_it_holds_and_none_without_a_key() {
    use crate::forms::CursorRow;
    use core_pack_api::rows::store::RowKey;
    let after = vec![7u8; 66];
    let cursor = CursorRow { after: Some(after.clone()), ..CursorRow::default() };
    assert_eq!(crate::body::cursor_written_from(&cursor), Some(RowKey::new(core_pack_api::rows::memory::TABLE_CLAIM, after)));
    assert_eq!(crate::body::cursor_written_from(&CursorRow::default()), None);
}

/// Line 5 of the third reading: a run stops BEFORE the first claim of a subject it could not finish (a refused read
/// of the subject's claims, as a refused strength write), wherever in the run that subject's claims stand; a subject
/// with no claim in the run stops nothing.
#[test]
fn a_run_stops_before_the_first_claim_of_the_subject_it_could_not_finish() {
    use crate::body::stop_before_subject;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::{ClaimId, EntityId, claim_key};
    let id = |n: &str| Id::of(Purpose::new("consolidate.test"), &[n.as_bytes()]);
    let (ana, bo, cy) = (EntityId(id("ana")), EntityId(id("bo")), EntityId(id("cy")));
    let mut read = vec![claim_key(ana, ClaimId(id("1"))), claim_key(ana, ClaimId(id("2"))), claim_key(bo, ClaimId(id("3"))), claim_key(bo, ClaimId(id("4")))];
    read.sort();
    let of = |key: &core_pack_api::rows::store::RowKey| core_pack_api::rows::memory::claim_of_key(key).map(|(subject, _)| subject);
    for subject in [ana, bo] {
        let at = stop_before_subject(&read, subject).expect("the subject was read");
        assert_eq!(of(&read[at]), Some(subject), "the stop is at a claim of that subject");
        assert!(read[..at].iter().all(|key| of(key) != Some(subject)), "and before every other claim of it");
    }
    assert!(stop_before_subject(&read, ana).max(stop_before_subject(&read, bo)) == Some(2), "the later subject stops after the two claims of the first");
    assert_eq!(stop_before_subject(&read, cy), None, "a subject the run did not read stops nothing");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 ff79ea13cf6b021b8d549328978af1bfa8c70e1b9f333ae606fe8354f5f9ef52");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
