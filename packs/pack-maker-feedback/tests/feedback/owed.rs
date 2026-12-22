//! What every pack owes: a second reader who must not see does not see; an erase reaches everything, with the
//! body switched off; and the forms the pack copies of the packs it leans on are those packs' own bytes.

use crate::harness::*;
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{verbs, words};

/// Sender and taker share one wire form: the exact bytes one vault's send carried are what a maker's inbox
/// takes with the bundle's encoding, and they land as the note they hold. Other bytes under that token do not.
#[test]
fn the_bytes_a_send_carries_are_what_a_makers_inbox_takes() {
    use core_pack_api::decls::setting::Value;
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    vault.ticks(6);
    let (encoding, left) = vault.filed_bytes(0);
    // The same vault stands in for the maker's: its inbox is another place.
    done(vault.set(None, pack_maker_feedback::keys::INBOX_OPEN, Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    vault.ticks(1);
    let arrives = |bytes: Vec<u8>| TakeArgs { note: None, category: None, bundle: Some(bytes), encoding: Some(encoding.clone()) };
    let taken: Taken = vault.owner(verbs::TAKE, &arrives(left.clone()), elsewhere());
    let arrived: Vec<ArrivedSeen> = vault.owner(verbs::ARRIVED_LIST, &ListArgs::default(), elsewhere());
    assert_eq!(arrived.len(), 1);
    assert_eq!((arrived[0].arrived, arrived[0].how, arrived[0].text.as_str(), arrived[0].category.as_deref()), (taken.arrived, ArrivedHow::Bundle, NOTE, Some("bug")));
    assert_eq!(arrived[0].digest, kept.previewed.digest, "the taker's digest of the bytes is the sender's");
    let mut cut = left;
    cut.pop();
    assert_eq!(refused(vault.owner_answer(verbs::TAKE, &arrives(cut), elsewhere())).word, words::BUNDLE_REFUSED, "bytes that do not read as a bundle land nothing");
}
