//! The promises of the declaration.

use crate::{body, declaration, keys};
use core_pack::validate;
use core_pack_api::CompiledBody;
use core_pack_api::decls::setting::SetBy;

/// The declaration validates, its pin is stable and the body's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the heal pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
}

/// A model's finding lands as proposed and every other writer's as open: the one rule `heal.observe` and the finding
/// `heal.report_blocked` files beside its issue both write by (the first build wrote the second as open for an agent).
#[test]
fn a_finding_lands_as_proposed_for_an_agent_and_as_open_for_every_other_writer() {
    use crate::forms::DiagnosticState;
    use core_pack_api::rows::memory::WriterClass;
    assert_eq!(crate::body::finding_state(WriterClass::Agent), DiagnosticState::Proposed);
    assert_eq!(crate::body::finding_state(WriterClass::Human), DiagnosticState::Open);
}

/// A declared undo is one the act's own author can run: who proposed a repair never settles it, so the link names
/// no undo (the first build named `heal.repair.settle`).
#[test]
fn the_link_of_a_repair_names_no_undo_its_proposer_cannot_run() {
    let decl = declaration();
    let link = decl.verbs.iter().find(|verb| verb.name == crate::verbs::REPAIR_LINK).expect("declared");
    assert!(matches!(&link.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }), "{:?}", link.access);
}

/// A key no code reads is not declared (HEAL-UNREAD-KEYS): the one key declared is the cadence Schedule reads to fire
/// the two jobs, and it is normal. Ruling (a)'s risky `heal.auto` is declared with its reader, the hook (G77, G91).
#[test]
fn the_one_key_declared_is_the_cadence_the_jobs_are_fired_by_and_it_is_normal() {
    let decl = declaration();
    assert_eq!(decl.keys.iter().map(|key| (key.name.clone(), key.set_by == SetBy::Risky)).collect::<Vec<_>>(), vec![(keys::DETECT_EVERY, false)]);
}

mod properties {
    use crate::body::{observed_tier, repair_id, task_and_result_of};
    use crate::forms::{Mended, MendedBy};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    fn id(seed: u64) -> Id {
        Id::of(Purpose::new("heal.test.spine"), &[&seed.to_le_bytes()])
    }

    proptest! {
        /// A key of `tasks.result` is cut at the stored id's length: an id that holds the byte `/` reads back whole.
        #[test]
        fn a_heard_results_key_gives_back_its_task_and_result_whatever_bytes_the_ids_hold(task in any::<u64>(), result in any::<u64>()) {
            let (task, result) = (id(task), id(result));
            let key = [task.to_stored().as_slice(), b"/", &result.to_stored()].concat();
            prop_assert_eq!(task_and_result_of(&key), Some((task, result)));
            prop_assert_eq!(task_and_result_of(&key[1..]), None);
        }

        /// `heal.observe` writes tier 2 or 3, whatever the caller's wish.
        #[test]
        fn an_observed_finding_is_tier_2_or_3_whatever_the_input_says(wish in any::<u8>()) {
            let tier = observed_tier(wish);
            prop_assert!(tier == 2 || tier == 3);
            prop_assert_eq!(tier == 3, wish >= 3);
        }

        /// A repair is keyed by what it mends and by the act or the proposal: the same id as an act and as a
        /// proposal are two repairs (the bug the gate's test of sentence 5 found), and another mended thing is
        /// another repair.
        #[test]
        fn an_act_and_a_proposal_of_one_id_are_two_repairs(mended in any::<u64>(), by in any::<u64>(), other in any::<u64>()) {
            prop_assume!(mended != other);
            let (mended, by, other) = (id(mended), id(by), id(other));
            let case = Mended::Case(mended);
            prop_assert_ne!(repair_id(&case, &MendedBy::Act(by)), repair_id(&case, &MendedBy::Proposal(by)));
            prop_assert_ne!(repair_id(&case, &MendedBy::Act(by)), repair_id(&Mended::Case(other), &MendedBy::Act(by)));
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 9349ba7bc6148df618e8d3a08e9cd39b29947dee619403def01797a51e22305e");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
