//! The window between the Owner's confirm of an erase and the next tick (the packs' need MR18-1; the design's rule
//! "an erase leaves nothing", chapter 3, section 1.5). Both the confirm of the erase and a yes to a held act are
//! taken on by the tick; the tick takes the erase on before it reads any yes, so a held act whose chain read the
//! row is ended by the erase's mark and nothing made from the row leaves. And what the Gate kept of a send made
//! from the row BEFORE the erase (its kept answer) leaves with the erase. Through the base host in a rooted vault:
//! install, call, the Owner's erase and yes, ticks.

use super::held_act_that_read_an_erased_row::{WORDS, quote_held, vault};
use super::platform_filler::{Encodes, table_encoded};
use super::home;
use super::platforms::verbs;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};

/// A yes given in the window resumes nothing and nothing leaves: Bea's quote of a page waits on its held send (the
/// platform's entry is a send, whose answer the Gate keeps). The Owner confirms the erase of the page and says yes
/// to the send, in either order, before any tick. After the ticks the platform was never reached, the held send
/// ended dropped for the row it was made from, the quote was not applied, and no row holds the page's words.
/// Several pages and both orders, so that the asks' ids come in both orders too.
#[test]
fn a_yes_given_between_the_owners_confirm_of_an_erase_and_the_next_tick_resumes_nothing_and_nothing_leaves() {
    for yes_first in [false, true] {
        for text in ["the owl said zebra-quartz", "zebra-quartz, the heron said", "a wren: zebra-quartz"] {
            let (mut vault, bea) = vault(Encodes::Sending);
            let page = quote_held(&mut vault, &bea, text);
            if yes_first {
                vault.answer_the_one_open_ask();
                vault.erase_confirmed(&record_key(RecordId(page)), home());
            } else {
                vault.erase_confirmed(&record_key(RecordId(page)), home());
                vault.answer_the_one_open_ask();
            }
            let (receipts, _) = vault.ticks_and_refusals(8);
            let kept = vault.tables_holding(WORDS);
            vault.reopen();
            let entry = Name::new("platform-a.encode");
            let ends: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == entry).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
            assert_eq!(ends, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))], "{yes_first} {text}: the held send ends once, dropped for the row it was made from");
            assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "{yes_first} {text}: nothing left: the platform was not reached");
            assert!(receipts.iter().all(|receipt| receipt.verb != verbs::QUOTE_PAGE || receipt.end != ReceiptEnd::Applied), "{yes_first} {text}: the quote was not applied: {receipts:?}");
            assert_eq!(kept, Vec::<String>::new(), "{yes_first} {text}: no row holds the erased page's words");
            vault.reopen();
            assert!(vault.open_asks().is_empty(), "{yes_first} {text}: nothing asks");
        }
    }
}

/// The purge takes a kept call made from the row before the erase: Bea's quote waits on its held send, the Owner
/// says yes and the ticks send it (the platform is reached once, the quote lands, the send's answer, made from the
/// page's words, is kept by the Gate for a repeat). Then the Owner erases the page. After the ticks no row holds the
/// page's words: not the kept answer of the send, not the quote's.
#[test]
fn the_kept_answer_of_a_send_made_from_a_row_before_its_erase_leaves_with_the_erase() {
    let (mut vault, bea) = vault(Encodes::Sending);
    let page = quote_held(&mut vault, &bea, "the owl said zebra-quartz");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::QUOTE_PAGE && receipt.end == ReceiptEnd::Applied).count(), 1, "the quote lands once after the yes: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once");
    let before: Vec<String> = vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.call")).collect();
    vault.reopen();
    assert!(!before.is_empty(), "the Gate keeps an answer made from the page's words");
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "the erase's sweep landed once, with nothing refused and tried again: {refused:?}");
    let kept = vault.tables_holding(WORDS);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no row holds the erased page's words");
}
