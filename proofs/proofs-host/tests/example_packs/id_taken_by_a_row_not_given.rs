//! A body's move at an id where a row stands that the act's view does not give, through the Gate's door (needs
//! TAKEN-ID-NOT-GIVEN, P2-ENTITY-WITHHELD): the `library` pack's fact, archived, then stated again at its id.

use super::home;
use super::library::{TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use proofs_host::refused;

/// The door: `state_claim` at the id of a claim of the pack's own that is archived, which the act's view does not
/// give (meetings: a member's claim of the outcome at the id its hearing states, then archived). The promise:
/// Memory's move answers `memory.id_taken` to the body before anything is drafted, so the body can choose another
/// id, and the stretch is not refused at the commit as stale; at another origin the claim is stated.
#[test]
fn a_claim_stated_at_the_id_of_an_archived_claim_is_answered_id_taken_and_another_id_is_stated() {
    let mut vault = vault();
    let source = page(&mut vault, "the page of a meeting");
    let meeting: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "a topic".into(), text: "the text of the topic".into(), page: source, made_up_view: false }, home());
    let at = |origin: &str| (origin.to_string(), Some(meeting));
    let member: Id = vault.owner(verbs::PUT_AT_ORIGIN, &at("hearing/outcome"), home());
    let () = vault.owner(verbs::ARCHIVE_FACT, &(meeting, member), home());

    let word = refused(vault.owner_answer(verbs::PUT_AT_ORIGIN, &at("hearing/outcome"), home())).word;
    assert_eq!(word.as_str(), "memory.id_taken", "the body hears the id is taken, not the commit's stale");
    let other: Id = vault.owner(verbs::PUT_AT_ORIGIN, &at("hearing/outcome-2"), home());
    assert_ne!(other, member, "another origin is another id, and it is stated");
}
