//! Sentence 5 of the gate and the doors of the push: an event written to the calendar of an account through the
//! port `calendar.wire`, its pending state, the look-up that settles it and the echo that writes nothing.

use crate::set_up::*;
use crate::wire_filler::{PUTS_SENT};
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_gate::{Receipt, ReceiptEnd};
use pack_calendar::forms::{PushArgs};
use pack_calendar::{verbs};
use proofs_host::{Vault};

const PLANNED_UID: &str = "planning-0001@example.com";

/// Every request to put the far calendar was SENT, the refused ones too: no row while it was sent none.
fn puts_sent(vault: &mut Vault) -> Vec<u32> {
    stored(vault).into_iter().filter(|(key, _)| key.table == PUTS_SENT).filter_map(|(_, row)| row.read::<u32>()).collect()
}

/// What a caller names when it asks for a push: the event's version as it reads it now, and the revision the
/// destination holds as the event's passports of the account's system say it (none: nothing is there).
fn approval(vault: &mut Vault, event: Id, account: Id) -> PushArgs {
    let seen = read(vault, event);
    PushArgs { event, account, version: seen.version, destination_revision: seen.passports.iter().filter(|passport| passport.present).map(|passport| passport.revision).max() }
}

/// The Owner's push up to the commit of its own act and NO further: done at once, or held for his confirm and
/// then resumed by single ticks until the push's own receipt. The receipts of those ticks, in their order.
fn committed(vault: &mut Vault, named: &PushArgs) -> Vec<Receipt> {
    match vault.owner_answer(verbs::PUSH, named, home()) {
        CallAnswer::Done { receipt, .. } => vec![receipt],
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let mut all = Vec::new();
            for _ in 0..8 {
                let report = vault.tick_reports(1).remove(0);
                assert!(report.refused.is_empty(), "{:?}", report.refused);
                let applied = report.receipts.iter().any(|told| told.call == receipt.call && told.end == ReceiptEnd::Applied);
                all.extend(report.receipts);
                if applied {
                    return all;
                }
            }
            panic!("the held push is applied within eight ticks of the Owner's confirm: {all:?}")
        }
        other => panic!("the Owner's push is done or held for his confirm: {other:?}"),
    }
}

/// The Owner's push: his own act, done at once or after his own confirm, applied once.
fn pushed(vault: &mut Vault, event: Id, account: Id) {
    let named = approval(vault, event, account);
    let answer = vault.owner_answer(verbs::PUSH, &named, home());
    vault.done_or_confirmed(answer, &verbs::PUSH);
    // The ticks that run the try of the pack's own work: the text is handed to the connector.
    vault.ticks(8);
}
