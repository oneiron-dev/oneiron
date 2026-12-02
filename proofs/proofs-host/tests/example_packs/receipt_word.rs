//! The word a done act's receipt ends in, through the Gate: the door of `Answer::ends_in` in the `library` pack.

use super::home;
use super::library::{BareArgs, SHELVED, verbs};
use super::memory_from_a_body::vault;
use core_pack_api::base::register::Name;
use proofs_host::{done, refused_with_receipt};

fn shelf(key: &str) -> BareArgs {
    BareArgs { key: key.as_bytes().to_vec(), note: "a shelf".into() }
}

/// Needs SLATE-CR-3 and CLIP-N3: a body's answer names the word its done act's receipt ends in, and the receipt
/// carries it. The word is one the body's own pack declared in `words.receipt_words`: an error word of the same
/// pack, a word of the core and a word nobody declared refuse the whole act, and nothing of its batch lands. A
/// body that names no word leaves a receipt without one, as before.
#[test]
fn a_done_acts_receipt_ends_in_the_declared_word_its_body_names_and_an_undeclared_word_is_refused() {
    let mut vault = vault();
    let (_, receipt) = done(vault.owner_answer(verbs::PUT_SHELF_SAYING, &(shelf("east"), SHELVED.as_str()), home()), &verbs::PUT_SHELF_SAYING);
    assert_eq!((receipt.word, receipt.end), (Some(SHELVED), core_gate::ReceiptEnd::Applied), "the done act's receipt names the declared word");
    let (_, plain) = done(vault.owner_answer(verbs::PUT_SHELF, &shelf("west"), home()), &verbs::PUT_SHELF);
    assert_eq!(plain.word, None, "a body that names no word leaves none");
    for (n, word) in ["library.unreadable", "gate.stale", "library.never_declared"].into_iter().enumerate() {
        let (refusal, receipt) = refused_with_receipt(vault.owner_answer(verbs::PUT_SHELF_SAYING, &(shelf(&format!("north {n}")), word), home()));
        assert_eq!(refusal.word.as_str(), "gate.receipt_word_not_declared", "{word}: {}", refusal.why);
        assert_eq!(receipt.and_then(|receipt| receipt.word), Some(Name::new("gate.receipt_word_not_declared")), "the refusal's receipt ends in the refusal's own word");
    }
    let shelves = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("library.shelf")).count();
    assert_eq!(shelves, 2, "the two done puts landed, and no row of a refused one");
}
