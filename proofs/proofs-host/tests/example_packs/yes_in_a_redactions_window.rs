//! The window between the Owner's confirm of a REDACTION and the next tick (the design's rule "an erase leaves
//! nothing", chapter 3, section 1.5; the fan-out's ruling REDACTION-SWEEP): a redaction takes words back as an erase
//! does, so the tick takes it on before it reads any yes, and a held act made from the words before the redaction
//! sends nothing. Through the base host in a rooted vault: install, call, the Owner's redaction and yes, ticks.

use super::held_act_that_read_an_erased_row::{WORDS, vault};
use super::library::{self, PageArgs};
use super::platform_filler::{Encodes, table_encoded};
use super::platforms::verbs;
use super::home;
use core_gate::core_body::part_a::memory::{REDACT, Redaction};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};

/// Bea's quote of a page waits on its held send. The Owner redacts the page (his redaction is done at once) and says
/// yes to the send, in either order, before any tick. After the ticks the platform was never reached, the held send
/// ended dropped for the words taken back, and no sweep was refused and tried again (the one refusal told is the
/// quote's own end, for the send it waited on).
#[test]
fn a_yes_given_in_a_redactions_window_resumes_nothing_and_nothing_leaves() {
    for yes_first in [false, true] {
        let (mut vault, bea) = vault(Encodes::Sending);
        let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
        let held = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
        assert!(matches!(held, CallAnswer::Held { .. }), "{yes_first}: the quote waits on its held send: {held:?}");
        let redaction = Redaction { key: record_key(RecordId(page)), text: "taken back".into() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() };
        if yes_first {
            vault.answer_the_one_open_ask();
        }
        let redacted = vault.owner_frame(REDACT, frame, home());
        assert!(matches!(redacted, CallAnswer::Done { .. }), "{yes_first}: the Owner's redaction is done at once: {redacted:?}");
        if !yes_first {
            vault.answer_the_one_open_ask();
        }
        let (receipts, refused) = vault.ticks_and_refusals(8);
        vault.reopen();
        let entry = Name::new("platform-a.encode");
        let ends: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == entry).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
        assert_eq!(ends, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))], "{yes_first}: the held send ends once, dropped for the words taken back");
        assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "{yes_first}: nothing left: the platform was not reached");
        assert!(refused.iter().all(|refusal| refusal.word.as_str() == "gate.envelope_changed"), "{yes_first}: no sweep was refused and tried again; the quote ends for its dropped send: {refused:?}");
        assert!(vault.tables_holding(WORDS).iter().all(|table| !table.starts_with("gate.")), "{yes_first}: no row of the Gate's keeps the words");
    }
}
