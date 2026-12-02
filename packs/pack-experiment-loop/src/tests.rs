//! The declaration, and the pack's own pure parts.

use crate::{axis, body, declaration, target, words};
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_word_is_declared() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
    assert_eq!(decl.words.receipt_words, words::RECEIPTS.to_vec());
}

#[test]
fn both_ports_stay_inside_the_vault_and_every_undo_names_a_declared_verb() {
    let decl = declaration();
    let [targets, axes] = decl.ports_offered.as_slice() else { panic!("two ports") };
    assert_eq!((targets.name.clone(), targets.operations.len()), (target::PORT, 3));
    assert_eq!((axes.name.clone(), axes.operations.len()), (axis::PORT, 1));
    for operation in targets.operations.iter().chain(&axes.operations) {
        assert_eq!(operation.reach, Reach::Inside, "{} stays inside the vault", operation.name);
    }
    for verb in &decl.verbs {
        if let core_pack_api::Access::Write { undo: Undo::ByVerb { verb: undone_by }, .. } = &verb.access {
            assert!(decl.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
    }
    // The job is a declared write of the same name, and its power is in the Grant the pack asks for itself.
    for job in &decl.jobs {
        assert!(decl.verbs.iter().any(|verb| verb.name == job.name) && decl.grant_asked.powers.contains(&job.name));
    }
}
