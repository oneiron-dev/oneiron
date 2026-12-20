//! The declaration's own tests.

use crate::{body, declaration, words};
use core_pack_api::{CompiledBody, Declaration, Undo};

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_refusal_ends_in_a_declared_word() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
    for verb in &decl.verbs {
        if let core_pack_api::Access::Write { undo: Undo::ByVerb { verb: undone_by }, .. } = &verb.access {
            assert!(decl.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
    }
}

/// (the outside reading's MED 29) `fold.unmark` deletes the mark's row; `fold.mark` makes a new fold with a new number
/// and handle, so it is no undo of the unmark: the unmark declares no undo. Run red: it declared `ByVerb fold.mark`.
#[test]
fn fold_unmark_declares_no_undo_since_a_new_mark_is_a_new_fold() {
    let decl = declaration();
    let unmark = decl.verbs.iter().find(|verb| verb.name == crate::verbs::UNMARK).expect("declared");
    assert!(matches!(&unmark.access, core_pack_api::Access::Write { undo: Undo::Unstated, .. }), "{:?}", unmark.access);
}

mod body_rules {
    use crate::body::ledger_rows::span_sources;
    use crate::body::window::percent_of;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    use proptest::prelude::*;

    fn log(len: usize) -> Vec<RowKey> {
        (0..len).map(|turn| RowKey::new(Name::new("notes.note"), vec![turn as u8, (turn >> 8) as u8])).collect()
    }

    proptest! {
        /// A span's sources are exactly its turns, in order; a span past the log or running backward names none.
        #[test]
        fn a_spans_sources_are_its_turns_and_a_span_past_the_log_is_refused(len in 0usize..64, from in 0u64..80, width in 0u64..80) {
            let turns = log(len);
            let through = from.saturating_add(width);
            match span_sources(&turns, from, through) {
                Ok(sources) => {
                    prop_assert!((through as usize) < len);
                    prop_assert_eq!(sources, turns[from as usize..=through as usize].to_vec());
                }
                Err(refusal) => {
                    prop_assert!(through as usize >= len);
                    prop_assert_eq!(refusal.word.as_str(), "fold.overlap");
                }
            }
            prop_assert!(span_sources(&turns, through.saturating_add(1), through).is_err() || through == u64::MAX);
        }

        /// A share of the window never overflows, rounds down, and a share below zero is none of it.
        #[test]
        fn a_percent_of_the_window_rounds_down_and_never_overflows(window in any::<u64>(), percent in -100i64..=400) {
            let share = percent_of(window, percent);
            let exact = u128::from(window) * u128::try_from(percent.max(0)).unwrap() / 100;
            prop_assert_eq!(u128::from(share), exact.min(u128::from(u64::MAX)));
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 cc90aead86c76611b8066e71356539d48d7dc6e69979386d1f1b9b89f9e01c3a",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
