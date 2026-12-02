//! The declaration, and the body on its own values.

use crate::{declaration, words};

#[test]
fn the_declaration_has_one_pin_and_every_refusal_word_once() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "the same declaration gives the same pin");
    let mut seen = std::collections::BTreeSet::new();
    assert!(words::ALL.iter().all(|w| seen.insert(w.clone())), "no word twice");
    assert!(d.words.receipt_words.iter().all(|w| !d.words.error_words.contains(w)), "no word is both a receipt's and a refusal's");
}
