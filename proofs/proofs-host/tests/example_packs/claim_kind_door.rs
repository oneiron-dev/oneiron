//! Need CLAIM-KIND-DOOR of the fan-out, through the Gate in a rooted vault: a Claim kind a PACK declares is stated,
//! superseded and withdrawn only by that pack's own acts and its body's Memory door. The core's generic claim verbs
//! refuse it to whoever holds the core's power to write, the Owner included, as a delete of a row of a pack's table
//! is refused (`gate.row_of_a_packs_kind`); a claim of the core's own kind still goes through them.

use super::library::{FactArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::sealed_edit_then_erase::frame;
use core_gate::core_body::part_a::memory::{ARCHIVE, ClaimRef, DELETE, DELETE_OWN, RESTORE, STATE_CLAIM, SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput, WITHDRAW_CLAIM};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, Source, Stake, claim_key};
use core_pack_api::rows::scope::{Window, level};
use proofs_host::refused;

fn claim(kind: Name, topic: Id, value: &str) -> StateClaimInput {
    let origin = format!("a claim of {} words", value.split(' ').count() + kind.as_str().len()).into_bytes();
    StateClaimInput { kind, subject: EntityId(topic), predicate: Name::new("library.says"), value: value.into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin }
}

fn at<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(elsewhere()), ..frame(args) }
}

/// The same door for the core's verbs that take a row out: `memory.archive`, `memory.delete` and `memory.delete_own`
/// of a claim of the pack's kind are refused to the Owner, who wrote the claim himself through the pack's verb; the
/// claim is still stored. `memory.restore` asks the same door (c-gate-13c's reading, MED 11): a claim the pack
/// archived is not turned back by the core's verb.
#[test]
fn the_cores_archive_and_deletes_refuse_a_claim_kind_a_pack_declares() {
    let mut vault = vault();
    let page: Id = vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text".into(), page, made_up_view: false }, elsewhere());
    let fact: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are cool".into(), page }, elsewhere());
    let key = claim_key(EntityId(topic), ClaimId(fact));
    for verb in [ARCHIVE, RESTORE, DELETE, DELETE_OWN] {
        let taken_out = refused(vault.owner_frame(verb.clone(), at(&key), elsewhere()));
        assert_eq!(taken_out.word.as_str(), "gate.row_of_a_packs_kind", "the pack's claim taken out by {verb}: {taken_out}");
    }
    let rows = vault.stored_rows();
    vault.reopen();
    let kept = rows.into_iter().find(|(at, _)| *at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the pack's claim is still stored");
    assert_ne!(kept.belief, BeliefState::Withdrawn, "the pack's claim is as it was");
}

#[test]
fn the_cores_generic_claim_verbs_refuse_a_claim_kind_a_pack_declares_and_take_the_cores_own() {
    let mut vault = vault();
    let page: Id = vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text".into(), page, made_up_view: false }, elsewhere());
    let fact: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are cool".into(), page }, elsewhere());

    let stated = refused(vault.owner_frame(STATE_CLAIM, at(&claim(kinds::FACT, topic, "cellars are warm")), elsewhere()));
    assert_eq!(stated.word.as_str(), "gate.row_of_a_packs_kind", "a new claim of the pack's kind through the core's verb: {stated}");
    let newer = SupersedeClaimInput { old: ClaimId(fact), claim: claim(Name::new("memory.claim"), topic, "cellars are damp") };
    let superseded = refused(vault.owner_frame(SUPERSEDE_CLAIM, at(&newer), elsewhere()));
    assert_eq!(superseded.word.as_str(), "gate.row_of_a_packs_kind", "the pack's claim superseded through the core's verb: {superseded}");
    let withdrawn = refused(vault.owner_frame(WITHDRAW_CLAIM, at(&ClaimRef { subject: EntityId(topic), id: ClaimId(fact) }), elsewhere()));
    assert_eq!(withdrawn.word.as_str(), "gate.row_of_a_packs_kind", "the pack's claim withdrawn through the core's verb: {withdrawn}");
    let rows = vault.stored_rows();
    vault.reopen();
    let kept = rows.into_iter().find(|(key, _)| *key == claim_key(EntityId(topic), ClaimId(fact))).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the pack's claim stands");
    assert_ne!(kept.belief, BeliefState::Withdrawn, "the pack's claim is as it was");

    let cores = vault.owner_frame(STATE_CLAIM, at(&claim(Name::new("memory.claim"), topic, "cellars are dry")), elsewhere());
    proofs_host::done(cores, &STATE_CLAIM);
}

/// c-gate-13c's reading, MED 14: `memory.delete` of the ENTITY a claim of the pack's kind is about would take that
/// claim with it (`KindDecl::erased_with`); the claim is the pack's to take out, so the Owner's delete through the
/// core's verb is refused whole, and the claim stands. An erase still reaches every row.
#[test]
fn the_cores_delete_of_an_entity_refuses_to_take_a_claim_of_a_packs_kind_with_it() {
    let mut vault = vault();
    let page: Id = vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text".into(), page, made_up_view: false }, elsewhere());
    let fact: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are cool".into(), page }, elsewhere());
    let entity = core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, topic);
    let deleted = refused(vault.owner_frame(DELETE, at(&entity), elsewhere()));
    assert_eq!(deleted.word.as_str(), "gate.row_of_a_packs_kind", "the entity's delete would take the pack's claim: {deleted}");
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(key, _)| *key == claim_key(EntityId(topic), ClaimId(fact))), "the pack's claim stands");
}
