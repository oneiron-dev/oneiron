//! The pack's own tests, run alone: the declaration, and the pure parts.

use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::{CompiledBody, Declaration, Version};

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the lens pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
}

#[test]
fn the_pack_goes_into_a_build_beside_the_core_with_no_change_to_it() {
    let mut core = Declaration::new(CORE, Version::new(0, 0, 1));
    core.kinds = core_memory::kinds();
    let tables = put_together(&core, &[declaration()]).expect("the pack fits a build of the core");
    assert_eq!(tables.verbs_of(&PACK).count(), declaration().verbs.len());
    assert_eq!(tables.kinds.owner_of(&kinds::LENS), Some(&PACK));
    let holds = |verb: &core_pack_api::base::register::Name| tables.verbs.get(verb).expect("declared").holds_on_silence;
    assert!(!holds(&verbs::RENDER), "a read is never asked");
    assert!(!holds(&verbs::PROPOSE), "a proposal is undone by a withdrawal");
}
