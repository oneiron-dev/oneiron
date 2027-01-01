use crate::declaration;
use core_pack::validate;

#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), core_pack_api::CompiledBody::pin(&crate::body()));
    assert_eq!(core_pack_api::Declaration::decode(&d.encode()).expect("it reads back"), d.canonical());
}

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
    let repeated = [(b.clone(), here), (a.clone(), here), (a.clone(), here)];
    assert_eq!(two_live_replacements(repeated), [both.clone()]);
    assert!(two_live_replacements([(a.clone(), here), (b.clone(), there)]).is_empty());

    let c = RowKey::by_id(TABLE_CLAIM, id(3));
    assert_eq!(two_live_replacements([(a, here), (b, here), (c, there)]), vec![both], "grouped by place first");
}

proptest::proptest! {
    #[test]
    fn the_one_deadline_of_quiet_is_the_later_of_activity_plus_quiet_and_a_restores_window(
        restore in 1u64..1<<48, quiet in 1u64..1<<40, later in 1u64..1<<40
    ) {
        use crate::body::quiet_from;
        let until = restore + quiet;
        let deadline = quiet_from(0, Some(until), quiet);
        proptest::prop_assert_eq!(deadline, until);
        proptest::prop_assert_eq!(quiet_from(restore + later, Some(until), quiet), until + later);
        proptest::prop_assert_eq!(quiet_from(restore, None, quiet), until);
        proptest::prop_assert_eq!(quiet_from(u64::MAX, None, quiet), u64::MAX);
    }

    #[test]
    fn the_window_of_a_pass_ends_at_its_fixed_cutoff_and_the_next_passes_window_begins_there(
        cut in 1u64..1<<48, gap in 2u64..1<<40, key in proptest::collection::vec(0u8..=255, 1..65)
    ) {
        use crate::body::{cursor_written_from, pass_window};
        use crate::forms::CursorRow;
        use core_pack_api::rows::{memory::TABLE_CLAIM, scope::Moment, store::RowKey};
        let cursor = CursorRow { after: Some(key.clone()), pass_began: Some(cut), ..CursorRow::default() };
        proptest::prop_assert_eq!(cursor_written_from(&cursor), Some(RowKey::new(TABLE_CLAIM, key)));
        proptest::prop_assert_eq!(cursor_written_from(&CursorRow::default()), None);
        let end = cut + gap;
        let first = pass_window(&CursorRow::default(), cut);
        proptest::prop_assert_eq!(pass_window(&cursor, end - 1), first);
        let next = pass_window(&CursorRow { counted_until: cut, ..CursorRow::default() }, end);
        for at in [0, cut - 1, cut, cut + 1, end - 1, end] {
            let count = u8::from(first.contains(Moment(at))) + u8::from(next.contains(Moment(at)));
            proptest::prop_assert_eq!(first.contains(Moment(at)), at < cut);
            proptest::prop_assert_eq!(count, u8::from(at < end));
        }
    }

    #[test]
    fn a_candidates_trust_is_never_above_the_label_of_any_record_it_cites_or_its_speakers_class(
        speaker in 0usize..7, imported in proptest::bool::ANY,
        cited in proptest::collection::vec(0usize..7, 0..6)
    ) {
        use crate::forms::Speaker::*;
        use core_pack_api::rows::memory::Source::*;
        let speakers = [Person, Agent, Counterparty, System, Tool, Injected, Unknown];
        let labels = [UserStated, Observed, Inferred, Generated, ToolOutput, Imported, PeerStated];
        let cited: Vec<_> = cited.into_iter().map(|i| labels[i]).collect();
        let alone = match (speakers[speaker], imported) {
            (Person, false) => UserStated,
            (Agent, false) => Generated,
            (Counterparty, _) | (Person | Agent, true) => Imported,
            _ => ToolOutput,
        };
        let spoken = crate::body::candidate_evidence(speakers[speaker], imported, &[]);
        proptest::prop_assert_eq!(spoken, alone);
        let bounded = crate::body::candidate_evidence(speakers[speaker], imported, &cited);
        let least = std::iter::once(alone).chain(cited).min_by_key(|s| crate::trust::source_rank(*s));
        proptest::prop_assert_eq!(Some(bounded), least);
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(16))]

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
    declaration_pin::holds(&[crate::declaration()], "0.4.0 970a1c25f8b555a0cb843e764190c4a5534cd87594ad960b666374eb2435a14d");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
