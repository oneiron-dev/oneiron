//! The declaration and the pure parts.

use crate::{body, declaration, words};
use core_pack_api::{CompiledBody, Declaration};

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
}
