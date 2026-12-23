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

mod body_rules {
    use crate::body::ledger_rows::span_sources;

    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;

    fn log(len: usize) -> Vec<RowKey> {
        (0..len).map(|turn| RowKey::new(Name::new("notes.note"), vec![turn as u8, (turn >> 8) as u8])).collect()
    }

    /// A span's sources are exactly its turns, in order; a span past the log or running backward names none.
    #[test]
    fn a_spans_sources_are_its_turns_and_a_span_past_the_log_is_refused() {
        let turns = log(4);
        assert_eq!(span_sources(&turns, 1, 3).unwrap(), turns[1..]);
        assert!([(1, 4), (3, 2), (0, u64::MAX)].iter().all(|(from, through)| span_sources(&turns, *from, *through).is_err()));
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 256acbf10c4010064882cd86e59129d4bdbcaa226411af4ef69c907ce33085b9",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
