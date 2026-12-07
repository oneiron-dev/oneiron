//! The declaration and the forms on a bench.

use crate::forms::*;
use crate::{body, declaration, verbs};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;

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

fn id(word: &[u8]) -> Id {
    Id::of(core_pack_api::base::fingerprint::Purpose::new("attribution.test"), &[word])
}

/// `attribution.reliability` reads the bytes the REAL `critic-review` writes, and answers the bytes it reads.
#[test]
fn the_reliability_forms_are_the_bytes_the_critic_pack_writes_and_reads() {
    let (executor, work_type) = (id(b"critic"), Some(id(b"type")));
    let theirs = postcard::to_allocvec(&pack_critic_review::forms::ReliabilityAsked { executor, work_type }).unwrap();
    assert_eq!(postcard::from_bytes::<ReliabilityAsked>(&theirs).unwrap(), ReliabilityAsked { executor, work_type });
    let ours = postcard::to_allocvec(&ReliabilityAnswer { alpha_milli: 3000, beta_milli: 1000, runs: 2 }).unwrap();
    let read: pack_critic_review::forms::ReliabilityAnswer = postcard::from_bytes(&ours).unwrap();
    assert_eq!((read.alpha_milli, read.beta_milli, read.runs), (3000, 1000, 2));
}

/// The axis of a winner is `task-types`' own `Axis`, byte for byte, and a judgment's key reads as `task-types`'
/// `RowKey` in a proposal's `rests_on`.
#[test]
fn the_axis_of_a_winner_is_the_bytes_of_the_task_types_axis() {
    use pack_task_types::forms::Axis as Theirs;
    for (ours, theirs) in [(Axis::WinningPattern, Theirs::WinningPattern), (Axis::WinningModel, Theirs::WinningModel), (Axis::TrustedCritic, Theirs::TrustedCritic)] {
        assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    }
}

/// The port's request of `skills` (its published form, a fixture) decodes as the filler's form.
// NAMES[skills]: `pack-skills` is not on the branch; the fixture spells the page's fields in their order.
#[test]
fn the_rank_request_of_skills_decodes_as_the_published_form() {
    #[derive(serde::Serialize)]
    struct Fixture {
        task_type: Option<Name>,
        found: Vec<(Id, String, String)>,
    }
    let skill = Id::of(core_pack_api::base::fingerprint::Purpose::new("attribution.test"), &[b"skill"]);
    let fixture = Fixture { task_type: Some(Name::new("solve")), found: vec![(skill, "triage".into(), "0".repeat(64))] };
    let request: RankRequest = postcard::from_bytes(&postcard::to_allocvec(&fixture).unwrap()).unwrap();
    assert_eq!(request.found[0].skill, skill);
    let answer = postcard::to_allocvec(&RankAnswer { scores: vec![RankScore { skill, score: -3 }] }).unwrap();
    assert_eq!(postcard::from_bytes::<Vec<(Id, i64)>>(&answer).unwrap(), vec![(skill, -3)]);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 ef8b3ed14df6a9bd3c14a14d61349ef432f266d6bb09c4659fe14abcdf2d38f3");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
