//! The declaration and the board's own pure parts. (The properties of the four ported modules arrive with their
//! bodies.)

use crate::{body, declaration, keys, kinds, port, verbs, words};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};
use proptest::prelude::*;

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_refusal_ends_in_a_declared_word() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
    assert_eq!(decl.words.receipt_words, vec![words::NONE]);
}

#[test]
fn the_port_has_one_operation_inside_the_vault_and_a_member_holds_every_verb_but_the_fold() {
    let decl = declaration();
    let [offered] = decl.ports_offered.as_slice() else { panic!("one port") };
    assert_eq!((offered.name.clone(), offered.operations.len(), offered.operation(&port::FILL).map(|operation| operation.reach)), (port::SECTION, 1, Some(Reach::Inside)));
    let [member] = decl.words.role_presets.as_slice() else { panic!("one preset") };
    assert_eq!(member.role, roles::MEMBER);
    assert!(!member.powers.contains(&verbs::FRAME_FOLD) && member.powers.len() == decl.verbs.len() - 1);
    // Every undo names a verb the pack declares.
    for verb in &decl.verbs {
        if let core_pack_api::Access::Write { undo: Undo::ByVerb { verb: undone_by }, .. } = &verb.access {
            assert!(decl.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
    }
}

#[test]
fn a_frame_and_a_pin_are_shown_to_readers_of_their_sources_and_the_one_risky_key_is_the_fence() {
    let decl = declaration();
    let rule = |kind| decl.kinds.iter().find(|declared| declared.name == kind).map(|declared| declared.readers);
    assert_eq!((rule(kinds::FRAME), rule(kinds::PIN), rule(kinds::LAYOUT)), (Some(ReaderRule::ReadersOfSources), Some(ReaderRule::ReadersOfSources), Some(ReaderRule::Undeclared)));
    let risky: Vec<_> = decl.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::OUTSIDE_TEXT_FENCED_AS_DATA]);
}

proptest! {
    /// The board's count of tokens never shrinks when text is added, and an empty text counts nothing.
    #[test]
    fn the_count_of_tokens_grows_with_the_text(text in ".{0,200}", more in ".{0,50}") {
        let count = crate::body::count_tokens;
        prop_assert_eq!(count(""), 0);
        let longer = [text.as_str(), more.as_str()].concat();
        prop_assert!(count(&longer) >= count(&text));
        prop_assert!(count(&text) * 4 >= text.len());
    }
}
