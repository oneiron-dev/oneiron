//! What every pack owes: a second reader who must not see does not see; an erase reaches everything, with the
//! body switched off; and the forms the pack copies of the packs it leans on are those packs' own bytes.

use crate::harness::*;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{verbs, words};

/// A reader who must not see does not see: a member of another world, who holds the pack's preset there, is
/// answered a bundle of the home world as one that is not there; a member of the home world reads it.
#[test]
fn a_member_of_another_world_does_not_read_a_bundle_and_a_member_of_its_world_does() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    let noor = vault.let_in("Noor", Some(elsewhere()));
    let unseen = refused(vault.call_as(&noor.key, verbs::BUNDLE_READ, &BundleRef { bundle: kept.previewed.bundle }, elsewhere()));
    assert_eq!(unseen.word, words::NO_SUCH_BUNDLE, "{}", unseen.why);
    let not_hers = refused(vault.call_as(&noor.key, verbs::BUNDLE_DROP, &BundleRef { bundle: kept.previewed.bundle }, elsewhere()));
    assert_eq!(not_hers.word, words::NO_SUCH_BUNDLE);
    let no_reach = vault.call_as(&noor.key, verbs::BUNDLE_READ, &BundleRef { bundle: kept.previewed.bundle }, home());
    assert!(matches!(no_reach, core_gate::types::CallAnswer::Refused { .. }), "she holds no power at the home world: {no_reach:?}");
    assert_eq!(vault.read_bundle(Some(mia.key.clone()), kept.previewed.bundle).bytes.len() as u64, kept.previewed.bytes);
    let dropped: DeliveryMoved = vault.done_by(Some(mia.key), verbs::BUNDLE_DROP, &BundleRef { bundle: kept.previewed.bundle }, home());
    assert_eq!(dropped.state, DeliveryState::Dropped);
    assert_eq!(refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest)).word, words::NO_SUCH_BUNDLE, "a dropped bundle is gone: it is not sent");
    use base64::Engine;
    let left = vault.tables_holding(base64::engine::general_purpose::STANDARD.encode(NOTE).as_bytes());
    assert!(left.is_empty(), "the drop took the kept bytes: {left:?}");
}

/// Sentence 7, its second half for a bundle, and the erase every pack owes: the Owner erases the issue with the
/// pack switched off; the bundle's bytes and the state of its send are gone from every stored row.
#[test]
fn an_erase_of_an_issue_reaches_its_bundle_with_the_pack_switched_off() {
    use base64::Engine;
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    // The kept bytes sit in the record as base64: assert first that the scan sees them.
    let encoded = base64::engine::general_purpose::STANDARD.encode(&shown.bytes);
    let before = vault.tables_holding(encoded.as_bytes());
    assert!(before.iter().any(|table| table.starts_with("memory.record")), "the bundle's bytes sit in its record before the erase: {before:?}");
    vault.reopen();
    assert!(!vault.tables_holding(kept.previewed.digest.as_bytes()).is_empty(), "the digest sits in the pack's row before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_maker_feedback::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, kept.issue), home());
    vault.ticks(4);
    let left = vault.tables_holding(encoded.as_bytes());
    assert!(left.is_empty(), "no stored row keeps the bundle's bytes: {left:?}");
    vault.reopen();
    let left = vault.tables_holding(kept.previewed.digest.as_bytes());
    assert!(left.is_empty(), "no stored row keeps the digest of the erased bundle: {left:?}");
    vault.reopen();
    let left = vault.tables_holding(NOTE.as_bytes());
    assert!(left.is_empty(), "no stored row keeps the note's words: {left:?}");
}

/// The forms this pack copies from the packs it leans on are their bytes: one request and one answer of each,
/// compared with the real crate's own forms.
#[test]
fn the_copied_forms_of_self_heal_and_hubs_are_those_packs_own_bytes() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let (hub, hash) = vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\n");
    let issue = vault.report(Some(mia.key.clone()), &hash, NOTE);
    // The route the pack answers is made from self-heal's and hubs' answers as their own crates encode them.
    let routed: Routed = vault.done_by(Some(mia.key), verbs::ROUTE, &IssueRef { issue }, home());
    assert_eq!(routed.route, RouteSeen::Maker { maker: pack_maker_feedback::maker_of_hub(hub), hub, bound: false });
    // A subject no hub names stays local, and its preview is refused with the pack's word.
    let local = vault.report(None, "a-skill-the-owner-made", "it is slow");
    let routed: Routed = vault.owner(verbs::ROUTE, &IssueRef { issue: local }, home());
    assert_eq!(routed.route, RouteSeen::Local);
    let stays = refused(vault.owner_answer(verbs::PREVIEW, &PreviewArgs { issue: local, category: "bug".into() }, home()));
    assert_eq!(stays.word, words::LOCAL_REPORT, "{}", stays.why);
}

/// The undo the declaration names is true: after an unbind the same maker is bound again, and a send reads the
/// address that stands.
#[test]
fn a_maker_unbound_is_bound_again_and_a_send_waits_while_no_address_stands() {
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    let unbound: MakerMoved = vault.owner(verbs::MAKER_UNBIND, &MakerRef { maker: kept.maker }, home());
    assert!(!unbound.bound);
    let waits = refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest));
    assert_eq!(waits.word, words::MAKER_NOT_BOUND, "{}", waits.why);
    assert_eq!(refused(vault.owner_answer(verbs::MAKER_UNBIND, &MakerRef { maker: kept.maker }, home())).word, words::MAKER_NOT_BOUND);
    vault.bind_maker(kept.maker);
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1);
    let sent: Vec<SentSeen> = vault.owner(verbs::SENT_LIST, &ListArgs::default(), home());
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].row, sent[0].what, sent[0].state, sent[0].sends), (kept.previewed.bundle, SentWhat::Bundle, DeliveryState::Sent, 1));
}
