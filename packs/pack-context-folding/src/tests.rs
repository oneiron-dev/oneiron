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


    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    use proptest::prelude::*;

    fn log(len: usize) -> Vec<RowKey> {
        (0..len).map(|turn| RowKey::new(Name::new("notes.note"), vec![turn as u8, (turn >> 8) as u8])).collect()
    }

    proptest! {
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 2f7e3081439a1c341343227b6d139f0221c0a28015c54d416ebe2ab9d298bc7d",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
