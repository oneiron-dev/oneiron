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
    for verb in [verbs::RELIABILITY, verbs::OUTCOMES, verbs::LESSONS, verbs::RANK, verbs::JUDGE, verbs::LABEL] {
        assert!(d.verbs.iter().any(|v| v.name == verb), "{verb} is declared");
    }
}

/// `attribution.reliability` reads the bytes `critic-review` writes, and answers the bytes it reads: the forms are
/// spelt again here as that pack spells them (`ReliabilityAsked { executor, work_type }`,
/// `ReliabilityAnswer { alpha_milli, beta_milli, runs }`).
#[test]
fn the_reliability_forms_are_the_bytes_critic_review_writes_and_reads() {
    let executor = Id::of(core_pack_api::base::fingerprint::Purpose::new("attribution.test"), &[b"critic"]);
    let asked = ReliabilityAsked { executor, work_type: None };
    let bytes = postcard::to_allocvec(&asked).unwrap();
    let mut expected = postcard::to_allocvec(&executor).unwrap();
    expected.push(0);
    assert_eq!(bytes, expected);
    let answer = postcard::to_allocvec(&ReliabilityAnswer { alpha_milli: 3000, beta_milli: 1000, runs: 2 }).unwrap();
    assert_eq!(postcard::from_bytes::<(u64, u64, u64)>(&answer).unwrap(), (3000, 1000, 2));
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
