//! A pack's body ACCEPTS and WITHDRAWS a Claim of its own kind, and is told how the sources of its own row stand to
//! its caller (`MemoryCalls::accept_claim`, `withdraw_claim`, `sources_seen`), through the Gate in a rooted vault.
//! Each is judged over the view of the act: a caller who is not shown the claim moves nothing and learns nothing.
//!
//! Both tests are IGNORED until the Gate's door answers the three calls (they are defaults of the contract until
//! then: a refusal `memory.move_not_made`, and `None`). They were run green with the door's lines applied.

use super::library::{FactArgs, TopicArgs, verbs};
use super::memory_from_a_body::{elsewhere, page, vault};
use super::sealed_edit_then_erase::frame;
use super::home;
use core_gate::core_body::part_a::memory::{DELETE, STATE_CLAIM, StateClaimInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

/// The claim as the Store holds it.
fn stored(vault: &mut Vault, key: &RowKey) -> ClaimBody {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(at, _)| at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the claim is stored and reads")
}

/// The promises "a proposed claim shows only after a person's accept" and "after a retract the value no longer
/// stands", at the Gate's door: a fact brought in by an import waits; a member who is not shown it can neither
/// accept nor withdraw it (one word, the claim unchanged); the Owner accepts it and it is believed; the Owner
/// withdraws it and it is closed. A claim of a kind the pack did not declare is not withdrawn through the pack.
#[test]
#[ignore = "waits for the Gate's door: ActMemory answers accept_claim, withdraw_claim and sources_seen once the lines of the fan-out's need c-memory-3 DOOR-1 are in core-gate-read; with them both tests pass"]
fn a_packs_body_accepts_and_withdraws_a_claim_of_its_own_kind_that_its_caller_is_shown_and_no_other() {
    let mut vault = vault();
    let hidden_page: Id = vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page elsewhere".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page: hidden_page, made_up_view: false }, elsewhere());
    let fact: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are cool".into(), page: hidden_page }, elsewhere());
    let key = claim_key(EntityId(topic), ClaimId(fact));
    assert_eq!(stored(&mut vault, &key).approval, ApprovalState::Proposed, "what an import brings waits for a person");

    let bob = vault.let_in("Bob", Some(home()));
    for verb in [verbs::ACCEPT_FACT, verbs::WITHDRAW_FACT] {
        let refusal = refused(vault.call_as(&bob.key, verb.clone(), &(topic, fact), home()));
        assert_eq!(refusal.word.as_str(), "memory.not_shown", "{verb} by a member who is not shown the claim");
    }
    assert_eq!(stored(&mut vault, &key).approval, ApprovalState::Proposed, "the claim is as it was");

    let () = vault.owner(verbs::ACCEPT_FACT, &(topic, fact), elsewhere());
    let accepted = stored(&mut vault, &key);
    assert!(accepted.approval == ApprovalState::Approved && accepted.belief == BeliefState::Believed, "the Owner's accept: believed");
    let () = vault.owner(verbs::WITHDRAW_FACT, &(topic, fact), elsewhere());
    assert_eq!(stored(&mut vault, &key).belief, BeliefState::Withdrawn, "the Owner's withdrawal: closed, and kept");

    // A claim of the core's own kind about the same topic, stated with the core's verb: the pack's door does not withdraw it.
    let state = StateClaimInput { kind: Name::new("memory.claim"), subject: EntityId(topic), predicate: Name::new("library.says"), value: "cellars are dry".into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: b"the core's own claim".to_vec() };
    let cores: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(STATE_CLAIM, frame_at(&state), elsewhere()), &STATE_CLAIM).0);
    let (_, cores_id) = core_pack_api::rows::memory::claim_of_key(&cores).expect("a claim's key");
    assert_eq!(cores.table, TABLE_CLAIM);
    let refusal = refused(vault.owner_answer(verbs::WITHDRAW_FACT, &(topic, cores_id.0), elsewhere()));
    assert_eq!(refusal.word.as_str(), "memory.not_shown", "a claim of a kind the pack did not declare");
    assert_eq!(stored(&mut vault, &cores).belief, BeliefState::Believed, "and it stands");
}

fn frame_at<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(elsewhere()), ..frame(args) }
}

/// The promise "evidence out of this reader's reach is told apart from evidence that is no more" (needs SQ-N5 and
/// CORR-WITHHELD): a card at home is made from a topic kept elsewhere. The Owner is told its one source is shown; a
/// member who does not reach the topic is told one source is withheld; after the topic is deleted, that it is gone.
/// Counts only: no key and no word of the topic.
#[test]
#[ignore = "waits for the Gate's door: ActMemory answers accept_claim, withdraw_claim and sources_seen once the lines of the fan-out's need c-memory-3 DOOR-1 are in core-gate-read; with them both tests pass"]
fn a_packs_body_is_told_that_a_source_of_its_card_is_withheld_from_its_caller_and_later_that_it_is_gone() {
    let mut vault = vault();
    let hidden_page = page_at_elsewhere(&mut vault);
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page: hidden_page, made_up_view: false }, elsewhere());
    let home_page = page(&mut vault, "a page at home");
    // The card is made at home by the Owner, who is shown the topic: a row at home whose source sits elsewhere.
    let () = vault.owner(verbs::CARD_OF_TOPIC, &(topic, "a card of the topic".to_string()), home());
    let bob = vault.let_in("Bob", Some(home()));
    let counts = |vault: &mut Vault, by_bob: bool, of: Id| -> Option<(usize, usize, usize)> { vault.done_by(by_bob.then_some(bob.key), verbs::CARD_SOURCES, &of, home()) };
    assert_eq!(counts(&mut vault, false, topic), Some((1, 0, 0)), "the Owner is shown the card's one source");
    assert_eq!(counts(&mut vault, true, topic), Some((0, 1, 0)), "the member: one source stands and is withheld");
    assert_eq!(counts(&mut vault, true, home_page), None, "no card stands under this key: nothing is answered");

    let deleted = vault.owner_frame(DELETE, core_pack_api::ActInput { place: Some(elsewhere()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, topic)).expect("plain data"), ..Default::default() }, elsewhere());
    vault.done_or_confirmed(deleted, &DELETE);
    assert_eq!(counts(&mut vault, true, topic), Some((0, 0, 1)), "after the delete of the topic: the source is gone, not withheld");
    assert_eq!(counts(&mut vault, false, topic), Some((0, 0, 1)), "and so for the Owner");
}

fn page_at_elsewhere(vault: &mut Vault) -> Id {
    vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page elsewhere".into() }, elsewhere())
}
