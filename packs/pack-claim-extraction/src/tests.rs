//! The declaration and the pure rules the body adds (the ported modules carry their own cases).

use crate::body::owed::{owed_key, state_of};
use crate::body::reads::per_mille;
use crate::forms::{OwedRow, OwedState, SourceAt, Speaker};
use crate::{body, declaration, keys, kinds, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

#[test]
fn the_declaration_holds_every_verb_its_body_ends_in_and_one_risky_key() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "its pin is stable");
    let names: Vec<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    for verb in [
        verbs::CANDIDATES,
        verbs::SCREEN,
        verbs::PHRASE_READ,
        verbs::OWED_PAGE,
        verbs::OWED_DONE,
        verbs::OWED_REOPEN,
        verbs::HINT_PUT,
        verbs::HINT_DROP,
        verbs::SWEEP,
    ] {
        assert!(names.contains(&verb), "{verb} is declared");
    }
    let risky: Vec<_> = d
        .keys
        .iter()
        .filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky)
        .map(|k| k.name.clone())
        .collect();
    assert_eq!(
        risky,
        vec![keys::SPEAKERS],
        "extract.speakers alone is risky (ruling (a))"
    );
    assert!(
        d.verbs
            .iter()
            .find(|v| v.name == verbs::CANDIDATES)
            .is_some_and(|v| v.answer_not_kept),
        "the candidates' words are kept nowhere"
    );
    let _ = body();
}

fn id(n: u64) -> Id {
    Id::of(Purpose::new("extract.test"), &[&n.to_be_bytes()])
}

#[test]
fn every_speakers_word_reads_back_as_that_speaker() {
    for s in [
        Speaker::Person,
        Speaker::Agent,
        Speaker::Counterparty,
        Speaker::System,
        Speaker::Tool,
        Speaker::Injected,
        Speaker::Unknown,
    ] {
        assert_eq!(Speaker::from_word(s.word()), Some(s));
    }
    assert_eq!(
        Speaker::from_word("Person"),
        None,
        "a word is read as written"
    );
}

proptest! {
    /// Two sources never share an owed row, and one source's key never begins another's (the stored key form is
    /// prefix-free), so a scan of one never takes in the other.
    #[test]
    fn two_sources_have_two_owed_keys_and_neither_begins_the_other(a in proptest::collection::vec(any::<u8>(), 0..40), b in proptest::collection::vec(any::<u8>(), 0..40)) {
        prop_assume!(a != b);
        let (ka, kb) = (owed_key(&RowKey::new(kinds::OWED, a)), owed_key(&RowKey::new(kinds::OWED, b)));
        prop_assert_ne!(&ka, &kb);
        prop_assert!(!kb.key.starts_with(&ka.key) && !ka.key.starts_with(&kb.key));
    }

    /// CHOICE[EXTR-3]: a span read at its version is Read whatever the floor; otherwise it is Owed exactly when its
    /// score reaches the floor in force, and Skipped below it (still listed).
    #[test]
    fn a_spans_state_is_read_at_its_version_else_owed_at_or_above_the_floor(score in 0u16..=1000, floor in 0u16..=1000, read in 0u8..3) {
        let version = id(1);
        let mark = match read { 0 => None, 1 => Some(version.clone()), _ => Some(id(2)) };
        let row = OwedRow { source: SourceAt { key: RowKey::new(kinds::OWED, vec![1]), version }, score, scored_at: Moment(0), read: mark };
        let want = if read == 1 { OwedState::Read } else if score >= floor { OwedState::Owed } else { OwedState::Skipped };
        prop_assert_eq!(state_of(&row, floor), want);
    }

    #[test]
    fn a_score_reads_per_mille_within_0_and_1000_and_keeps_its_order(a in -2.0f32..2.0, b in -2.0f32..2.0) {
        prop_assert!(per_mille(a) <= 1000);
        if a <= b { prop_assert!(per_mille(a) <= per_mille(b)); }
    }
}
