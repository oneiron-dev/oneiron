//! The door of Vault's refusal words: the Gate takes `words()` as Vault's error words (its tables), so a word that
//! a refusal of Vault ends in and `words()` leaves out has no row there.

use super::*;

/// Every word declared in `pub mod words` of the crate's root is in `words()`: read from the source, so a word added
/// to the module and not to the list fails here.
#[test]
fn every_word_of_the_words_module_is_in_the_list_the_gate_reads() {
    let src = include_str!("../lib.rs");
    let start = src.find("pub mod words {").expect("the words module");
    let body = &src[start..start + src[start..].find("\n}").expect("its end")];
    let listed: BTreeSet<String> = words().iter().map(|n| n.as_str().to_string()).collect();
    let declared: Vec<&str> = body.split("Name::new(\"").skip(1).map(|t| &t[..t.find('"').unwrap()]).collect();
    assert!(declared.len() >= 31, "{declared:?}");
    for d in declared {
        assert!(listed.contains(d), "{d} is declared and not in words()");
    }
}
