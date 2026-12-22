//! The promises of the declaration.

use crate::{body, declaration};
use core_pack::validate;
use core_pack_api::CompiledBody;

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

mod properties {


    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    fn id(seed: u64) -> Id {
        Id::of(Purpose::new("heal.test.spine"), &[&seed.to_le_bytes()])
    }

    proptest! {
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
