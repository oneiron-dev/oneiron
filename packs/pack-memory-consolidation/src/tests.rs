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
    assert_eq!(two_live_replacements([(a.clone(), here)]), None, "one live replacement is no conflict");
    assert_eq!(two_live_replacements([]), None);
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(two_live_replacements([(b.clone(), here), (a.clone(), here), (a.clone(), here)]), Some(both), "the members once each, in key order");
    assert_eq!(two_live_replacements([(a, here), (b, there)]), None, "a marker sits at one place and joins no two");
}

proptest::proptest! {
    /// What arrives is data: whatever speaker a caller names, a candidate's trust is never above the label of the
    /// record it was read from, nor above its speaker's own class; with no label the speaker's class stands.
    #[test]
    fn a_candidates_trust_is_never_above_its_records_label_or_its_speakers_class(speaker in 0usize..7, imported in proptest::bool::ANY, label in proptest::option::of(0usize..6)) {
        use crate::forms::Speaker;
        use core_pack_api::rows::memory::Source;
        let speakers = [Speaker::Person, Speaker::Agent, Speaker::Counterparty, Speaker::System, Speaker::Tool, Speaker::Injected, Speaker::Unknown];
        let labels = [Source::UserStated, Source::Observed, Source::Inferred, Source::Generated, Source::ToolOutput, Source::Imported];
        let label = label.map(|i| labels[i]);
        let alone = crate::body::candidate_evidence(speakers[speaker], imported, None);
        let bounded = crate::body::candidate_evidence(speakers[speaker], imported, label);
        proptest::prop_assert!(crate::trust::source_rank(bounded) <= crate::trust::source_rank(alone));
        if let Some(label) = label {
            proptest::prop_assert!(crate::trust::source_rank(bounded) <= crate::trust::source_rank(label));
        } else {
            proptest::prop_assert_eq!(bounded, alone);
        }
    }
}
