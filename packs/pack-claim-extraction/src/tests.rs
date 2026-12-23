//! The declaration and the pure rules the body adds (the ported modules carry their own cases).

use crate::body::owed::{RECHECK_AT_MOST, owed_key, recheck_window, state_of};
use crate::body::reads::{per_mille, phrase_refused};
use crate::forms::{OwedRow, OwedState, PhraseRead, SourceAt, Speaker};
use crate::{body, declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::temporal::{
    TEMPORAL_MAX_PHRASES, TemporalExpression, TemporalReference, WeekdayRelation,
    temporal_phrase_spans,
};
use proptest::prelude::*;

#[test]
fn the_declaration_holds_every_verb_its_body_ends_in_and_one_risky_key() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "its pin is stable");
    let names: Vec<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    for verb in [verbs::CANDIDATES, verbs::SCREEN, verbs::PHRASE_READ, verbs::OWED_PAGE, verbs::OWED_DONE, verbs::OWED_REOPEN, verbs::HINT_PUT, verbs::HINT_DROP, verbs::SWEEP] {
        assert!(names.contains(&verb), "{verb} is declared");
    }
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::SPEAKERS], "extract.speakers alone is risky (ruling (a))");
    assert!(d.verbs.iter().find(|v| v.name == verbs::CANDIDATES).is_some_and(|v| v.answer_not_kept), "the candidates' words are kept nowhere");
    let _ = body();
}

/// The declaration is true: the hint drop keeps the words it deletes nowhere, so it says it is one way; a put
/// states no undo, since the core's undo by verb could not name only the rows that very put made.
#[test]
fn the_hint_drop_is_declared_one_way_and_the_hint_put_states_no_undo() {
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let undo = |verb| match d.verbs.iter().find(|v| v.name == verb).map(|v| v.access.clone()) {
        Some(Access::Write { undo, .. }) => undo,
        other => panic!("{verb} is a declared write: {other:?}"),
    };
    assert_eq!(undo(verbs::HINT_DROP), Undo::OneWay);
    assert_eq!(undo(verbs::HINT_PUT), Undo::Unstated);
    let drop = d.verbs.iter().find(|v| v.name == verbs::HINT_DROP).expect("declared");
    assert_eq!(drop.losses, vec![core_pack_api::decls::setting::Loss::DataWithNoCopy], "the drop says the loss of the delete under it");
    assert!(matches!(&drop.access, Access::Write { class, .. } if *class == core_pack_api::decls::checkin::classes::DELETE_ITEMS), "{:?}", drop.access);
}

/// CHOICE[CE2-NOVELTY]: with the weights in force by default the novelty axis, whose window the sweep cannot read,
/// ranks nothing: a text scores the same with no window and with a window that holds it already.
#[test]
fn with_the_default_weights_the_novelty_axis_ranks_nothing() {
    use crate::screen_score::{NoveltyWindow, PrefilterConfig, SpeakerRole, prefilter_turn, validate_prefilter_config};
    let config = PrefilterConfig { threshold: 0.0, weights: crate::body::reads::default_weights() };
    assert!(validate_prefilter_config(&config).is_ok());
    let text = "Ingrid moved the heron survey to Tuesday because the marsh flooded near Lisbon.";
    let mut seen = NoveltyWindow::new();
    seen.observe(text);
    let known = std::collections::BTreeSet::new();
    let alone = prefilter_turn(&config, text, SpeakerRole::User, &known, &NoveltyWindow::new()).score;
    let repeated = prefilter_turn(&config, text, SpeakerRole::User, &known, &seen).score;
    assert_eq!(alone, repeated, "novelty does not move the score");
}

fn id(n: u64) -> Id {
    Id::of(Purpose::new("extract.test"), &[&n.to_be_bytes()])
}

#[test]
fn every_speakers_word_reads_back_as_that_speaker() {
    for s in [Speaker::Person, Speaker::Agent, Speaker::Counterparty, Speaker::System, Speaker::Tool, Speaker::Injected, Speaker::Unknown] {
        assert_eq!(Speaker::from_word(s.word()), Some(s));
    }
    assert_eq!(Speaker::from_word("Person"), None, "a word is read as written");
}

/// A weekday past Sunday, which only an expression built by hand holds, is answered as no phrase, not as another day.
#[test]
fn a_weekday_past_sunday_is_answered_unsupported_not_as_another_day() {
    let built = TemporalExpression::Weekday {
        weekday: 7,
        relation: WeekdayRelation::Next,
    };
    let refusal = built
        .resolve(TemporalReference::utc(1_710_504_000))
        .expect_err("no such day");
    assert_eq!(
        phrase_refused(refusal),
        Ok(PhraseRead::Unsupported {
            expression: "weekday 7".into()
        })
    );
}

/// A text of one phrase more than a reading of a whole text reports is refused, and the sentence names the ceiling.
#[test]
fn a_text_of_more_phrases_than_a_reading_reports_is_refused_over_its_ceiling() {
    let over = "today ".repeat(TEMPORAL_MAX_PHRASES + 1);
    let refusal = temporal_phrase_spans(&over).expect_err("one phrase too many");
    let refused = phrase_refused(refusal).expect_err("a refusal, not an answer");
    assert_eq!(refused.word, words::OVER_CEILING);
    assert!(refused.why.contains("4096"), "{refused:?}");
}

proptest! {
    /// Two sources never share an owed row, and one source's key never begins another's (the stored key form is
    /// prefix-free), so a scan of one never takes in the other.
    #[test]
    fn two_sources_have_two_owed_keys_and_neither_begins_the_other(a in proptest::collection::vec(any::<u8>(), 0..40), b in proptest::collection::vec(any::<u8>(), 0..40)) {
        prop_assume!(a != b);
        let (ka, kb) = (owed_key(&RowKey::new(kinds::OWED, a), &[]), owed_key(&RowKey::new(kinds::OWED, b), &[]));
        prop_assert_ne!(&ka, &kb);
        prop_assert!(!kb.key.starts_with(&ka.key) && !ka.key.starts_with(&kb.key));
    }

    /// CHOICE[EXTR-3]: a span read at its version is Read whatever the floor; otherwise it is Owed exactly when its
    /// score reaches the floor in force, and Skipped below it (still listed).
    #[test]
    fn a_spans_state_is_read_at_its_version_else_owed_at_or_above_the_floor(score in 0u16..=1000, floor in 0u16..=1000, read in 0u8..3) {
        let version = id(1);
        let mark = match read { 0 => None, 1 => Some(version.clone()), _ => Some(id(2)) };
        let row = OwedRow { source: SourceAt { key: RowKey::new(kinds::OWED, vec![1]), version }, score, features: Vec::new(), scored_at: Moment(0), read: mark, scored_from: Vec::new(), checked_at: None };
        let want = if read == 1 { OwedState::Read } else if score >= floor { OwedState::Owed } else { OwedState::Skipped };
        prop_assert_eq!(state_of(&row, floor), want);
    }

    #[test]
    fn a_score_reads_per_mille_within_0_and_1000_and_keeps_its_order(a in -2.0f32..2.0, b in -2.0f32..2.0) {
        prop_assert!(per_mille(a) <= 1000);
        if a <= b { prop_assert!(per_mille(a) <= per_mille(b)); }
    }
}

/// The Gate asks before it holds an act: a frame of a holdable verb whose arguments do not read EXACTLY as its form
/// (here a hint drop with trailing words of the caller's) is refused before it is frozen in an ask.
#[test]
fn a_frame_whose_arguments_do_not_read_exactly_as_the_verbs_form_is_not_read_before_a_hold() {
    use crate::forms::HintNamed;
    use core_pack_api::rows::store::RowKey;
    use core_pack_api::{ActInput, CompiledBody};
    let named = HintNamed { claim: RowKey::new(core_pack_api::rows::memory::TABLE_CLAIM, vec![1]), hint: RowKey::new(core_pack_api::rows::memory::TABLE_RECORD, vec![2]) };
    let frame = |args: Vec<u8>| ActInput { args, ..ActInput::default() }.encode();
    let body = crate::body();
    assert!(body.reads_input(&verbs::HINT_DROP, &frame(postcard::to_allocvec(&named).unwrap())));
    let trailing = postcard::to_allocvec(&(named, "and the caller's own words")).unwrap();
    assert!(!body.reads_input(&verbs::HINT_DROP, &frame(trailing)));
    assert!(!body.reads_input(&verbs::OWED_DONE, &frame(vec![0xff, 0xff])));
}

proptest! {
    /// The closing reading's second MED line: a stretch of the sweep reads the owed table from the last key the
    /// stretch before looked at, never the whole table. Over as many stretches as the table has windows, every row is
    /// looked at; no stretch reads more than RECHECK_AT_MOST rows, and none looks at a row twice.
    #[test]
    fn the_recheck_looks_at_every_owed_row_in_turn_and_reads_a_bounded_number_a_stretch(
        keys in prop::collection::btree_set(prop::collection::vec(any::<u8>(), 1..6), 0..80),
        start in prop::option::of(prop::collection::vec(any::<u8>(), 1..6)),
    ) {
        let read = std::cell::Cell::new(0usize);
        let range = |from: &[u8], to: Option<&[u8]>, limit: usize| {
            let rows: Vec<(Vec<u8>, ())> = keys.iter().filter(|k| k.as_slice() >= from && to.is_none_or(|to| k.as_slice() < to)).take(limit).map(|k| (k.clone(), ())).collect();
            read.set(read.get() + rows.len());
            rows
        };
        let (mut after, mut seen) = (start, std::collections::BTreeSet::new());
        for _ in 0..keys.len().div_ceil(RECHECK_AT_MOST) {
            read.set(0);
            let window = recheck_window(after.as_deref(), range);
            prop_assert!(read.get() <= RECHECK_AT_MOST, "a stretch read {} rows", read.get());
            prop_assert_eq!(window.len(), keys.len().min(RECHECK_AT_MOST));
            let distinct: std::collections::BTreeSet<_> = window.iter().map(|(k, _)| k.clone()).collect();
            prop_assert_eq!(distinct.len(), window.len(), "no row twice in a stretch");
            seen.extend(distinct);
            after = window.last().map(|(k, _)| k.clone()).or(after);
        }
        prop_assert_eq!(seen, keys);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 04cebb75bc24010658e1d7c4fdd0fc2f869e30ea6f0d62f23b133e2d6744a2d5");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
