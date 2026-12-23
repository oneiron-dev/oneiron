//! The declaration on a bench.

use crate::{body, declaration, verbs};
use core_pack_api::CompiledBody;

/// The declaration validates, its pin is stable, and every verb the brief names is declared.
#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(body().pin(), d.pin());
    for verb in [verbs::RELIABILITY, verbs::OUTCOMES, verbs::RANK, verbs::JUDGE, verbs::LABEL] {
        assert!(d.verbs.iter().any(|v| v.name == verb), "{verb} is declared");
    }
}

/// Declare what is built (G99): the lesson's two verbs always refused, so they are neither declared nor in a preset
/// until a claim held at birth about an agent lands; and withdraw's undo is said truly: no verb brings a person's
/// withdrawn label back (a judge after it writes the rule tier's judgment), so it is Unstated.
#[test]
fn the_lesson_verbs_are_not_declared_and_the_withdraws_undo_is_unstated() {
    let d = declaration();
    for verb in [verbs::LESSON_PROPOSE, verbs::LESSONS] {
        assert!(!d.verbs.iter().any(|v| v.name == verb), "{verb} is not declared");
        assert!(!d.words.role_presets.iter().any(|preset| preset.powers.contains(&verb)), "{verb} is in no preset");
    }
    let withdraw = d.verbs.iter().find(|v| v.name == verbs::JUDGE_WITHDRAW).expect("withdraw is declared");
    assert!(
        matches!(withdraw.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }),
        "withdraw's undo is Unstated: {:?}",
        withdraw.access
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 4902d1e7c76199991950895446aa06cd76002231f1b750d50f1abd7bf55151a2");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
