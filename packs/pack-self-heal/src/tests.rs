//! The promises of the declaration.

/// A model's finding lands as proposed and every other writer's as open: the one rule `heal.observe` and the finding
/// `heal.report_blocked` files beside its issue both write by (the first build wrote the second as open for an agent).
#[test]
fn a_finding_lands_as_proposed_for_an_agent_and_as_open_for_every_other_writer() {
    use crate::forms::DiagnosticState;
    use core_pack_api::rows::memory::WriterClass;
    assert_eq!(crate::body::finding_state(WriterClass::Agent), DiagnosticState::Proposed);
    assert_eq!(crate::body::finding_state(WriterClass::Human), DiagnosticState::Open);
}

mod properties {
    use crate::body::{observed_tier, repair_id, task_and_result_of};
    use crate::forms::{Mended, MendedBy};

    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn id(seed: u64) -> Id {
        Id::of(Purpose::new("heal.test.spine"), &[&seed.to_le_bytes()])
    }

    /// One id as an act and as a proposal are two repairs (the bug the gate's test of sentence 5 found).
    #[test]
    fn an_act_and_a_proposal_of_one_id_are_two_repairs() {
        let (case, by) = (Mended::Case(id(1)), id(2));
        let one = repair_id(&case, &MendedBy::Act(by));
        assert_ne!(one, repair_id(&case, &MendedBy::Proposal(by)));
        assert_ne!(one, repair_id(&Mended::Case(id(3)), &MendedBy::Act(by)));
    }

    /// `heal.observe` writes tier 2 or 3, whatever the caller's wish.
    #[test]
    fn an_observed_finding_is_tier_2_or_3() {
        assert_eq!([0, 1, 2, 3, u8::MAX].map(observed_tier), [2, 2, 2, 3, 3]);
    }

    /// A key of `tasks.result` is cut at the stored id's length, not at a `/` that an id may hold.
    #[test]
    fn a_heard_results_key_gives_back_its_task_and_result() {
        let (task, result) = (0..).map(id).filter(|id| id.to_stored().contains(&b'/')).map(|id| (id, id)).next().unwrap();
        let key = [task.to_stored().as_slice(), b"/", &result.to_stored()].concat();
        assert_eq!(task_and_result_of(&key), Some((task, result)));
        assert_eq!(task_and_result_of(&key[1..]), None);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 60320c8bfb9c40d6cc53dd2f0ec98d085723f777dc8ea35a83ed077a91aacfe3");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
