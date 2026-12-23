//! What stays of the notice (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact_notice.rs`)
//! while the send is closed: the closed `trust.propose`, and the entry that hears a route to help and says, in its
//! receipt, that nothing was staged and nothing left. The send itself is not in this crate (NOTES.md, "What the
//! open send must do"); its pure rules are in [`crate::send_rules`].

use super::relation::{Act, end_for_a_party_put_out, is_live};
use super::{done, unreadable};
use crate::forms::{HelpRow, ProposeById, Relation};
use crate::{kinds, others, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, HeardChanges, HeardHow};

/// `trust.propose`: an agent with a person hands in the id of one message (never its words) and no verdict. A READ
/// that refuses: `egress.judge` takes the text whole, and nothing binds a nested call to its source row (TRUST-N4).
pub fn propose(args: ProposeById) -> Result<Answer, Refusal> {
    Err(Refusal::new(words::PROPOSE_CLOSED, format!("the message {:?} is judged by its id, and no call hands egress.judge an id today", args.message)))
}

/// The entry that hears. A `people.person` row written or changed that shows the person out of the vault ends every
/// relation they are a party of (the chief's ruling of 3 Dec 2026); an erase takes the relation by `goes_with`.
/// `egress.help` (written or changed): for each route to help the view gives, ONE keyed read of its person's
/// relations (old `trusted_contact.rs` line 507, the person's prefix). Nothing is staged or armed; the receipt
/// ends `trust.send_closed` where a live relation stands, else `trust.no_live_relation`. A row the pack is not
/// told (a kind read by the readers of its sources: C-2) asks for nothing.
pub fn heard(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let (view, heard) = (act.view, HeardChanges::read(input)?);
    let mut batch = Batch::new();
    for change in heard.changes.iter().filter(|change| change.kind == others::PERSON && matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
        let Some(person) = Id::from_stored(&change.key.key) else { continue };
        batch = batch.and(end_for_a_party_put_out(act, person)?);
    }
    let (mut routes, mut live) = (0u32, 0u32);
    for change in heard.changes.iter().filter(|change| change.kind == others::EGRESS_HELP && matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
        // The heard row as the view gives it, in its published stored form; `egress.help.read` answers a second pack
        // no row today (EGRESS-CR-4). It is taken apart whole: a field added to it stops this build.
        let help = view.get(&change.key).and_then(|row| row.read_in_form::<HelpRow>().ok());
        let Some(HelpRow { act: _, rule: _, tier: _, person }) = help else { continue };
        routes += 1;
        for (_, row) in view.scan(&kinds::RELATION, &person.to_stored()) {
            let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
            if relation.person == person && is_live(view, &relation) {
                live += 1;
                break;
            }
        }
    }
    let answer = done(&(), batch);
    Ok(match (routes, live) {
        (0, _) => answer,
        (_, 0) => answer.ending_in(receipts::NO_LIVE_RELATION),
        _ => answer.ending_in(receipts::SEND_CLOSED),
    })
}
