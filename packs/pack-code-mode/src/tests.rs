//! The declaration and the bridge's pure parts.

use crate::body::{hex, unhex};
use crate::{PACK, call_key, declaration, end_key, keys, words};
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::setting::SetBy;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("codemode.unit_tests");

#[test]
fn the_pin_is_stable_and_every_error_word_is_under_the_packs_name() {
    assert_eq!(declaration().pin(), declaration().pin());
    let prefix = format!("{PACK}.");
    assert!(words::ERROR_ALL.iter().all(|word| word.as_str().starts_with(&prefix)));
    assert_eq!(declaration().words.error_words, words::ERROR_ALL.to_vec());
}

/// Ruling (a): the review of outside code is the one RISKY key; the other three are NORMAL.
#[test]
fn the_outside_code_review_key_is_the_one_risky_key() {
    let d = declaration();
    let risky: Vec<_> = d.keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::OUTSIDE_CODE_REVIEW]);
    assert_eq!(d.keys.len(), 4);
}

/// R6: the saved program has no settled home and is not declared; the pack asks for no Grant of its own (CMODE-2).
#[test]
fn no_saved_program_kind_and_no_grant_of_its_own() {
    let d = declaration();
    assert!(d.kinds.iter().all(|kind| kind.name.as_str() != "codemode.program"));
    assert!(d.grant_asked.powers.is_empty());
}

proptest! {
    /// The journal is read by a scan of the run's call rows: their keys sort in the order of the call's number, and
    /// no call row of one run starts with another run's prefix or its end row.
    #[test]
    fn call_keys_sort_by_number_and_stay_inside_their_run(a in any::<u64>(), b in any::<u64>(), seed in any::<[u8; 8]>()) {
        let run = Id::of(TEST, &[&seed]);
        let other = Id::of(TEST, &[&seed, b"other"]);
        prop_assert_eq!(call_key(run, a).key.cmp(&call_key(run, b).key), a.cmp(&b));
        prop_assert!(!call_key(run, a).key.starts_with(&call_key(other, 0).key[..34]));
        prop_assert_ne!(call_key(run, a).key, end_key(run).key);
    }

    /// The run's input and seed are kept in the record's fields as hex, read back exactly.
    #[test]
    fn hex_reads_back_what_it_wrote(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        prop_assert_eq!(unhex(&hex(&bytes)), Some(bytes));
    }
}

#[test]
fn hex_of_odd_length_or_not_hex_does_not_read() {
    assert_eq!(unhex("abc"), None);
    assert_eq!(unhex("zz"), None);
}
