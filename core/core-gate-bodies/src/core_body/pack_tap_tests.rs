//! The door of the own-hand mark (the second reading of c-gate-15b, its second MED): the pack tap takes an installer
//! only from an install no pack's body made. A rooted vault, the pack `scouts` in force with one agent; its install's
//! give carried as made by a body (`by_own_hand == false`) names no installer, so the body's admission of that agent
//! is refused `pack.agent_not_tapped`; the same give carried as made by a person's own hand admits it.

use super::super::testing::*;
use super::tapped_admission;
use core_base::register::Name;
use core_decls::grant::Holder;
use core_pack_api::{AdmitAgentArgs, AgentBrought, BodyForm, Declaration, GrantAsked, Version};

const SCOUTS: Name = Name::new("scouts");

fn scouts() -> Declaration {
    let mut d = Declaration::new(SCOUTS, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let grant = GrantAsked { powers: [core_decls::grant::powers::READ].into_iter().collect() };
    d.agents = vec![AgentBrought { name: Name::new("scouts.reader"), label: "Reader".into(), definition: "Reads the notes.".into(), grant }];
    d
}

/// A rooted vault whose Owner is `ann`, with `scouts` in force: its install's give carried with `by_own_hand`.
fn installed(by_own_hand: bool) -> Bed {
    let mut bed = Bed::with_owner("ann");
    bed.folded.rooted = true;
    let decl = scouts();
    let (_, batch) = core_pack::install(&bed.store.snapshot(), &decl, place()).expect("the install's batch");
    bed.apply(core_pack::carry_give(batch, &decl, Holder::person(person("ann")), by_own_hand));
    let verdict = core_pack::Verdict { hash: decl.content_hash(), passed: true };
    let active = core_pack::record_verdict(&bed.store.snapshot(), &SCOUTS, verdict, place()).expect("the verdict lands");
    bed.apply(active);
    bed
}

fn admitted(bed: &Bed) -> Result<super::TappedAdmission, core_base::register::Refusal> {
    let agent = &scouts().agents[0];
    let args = frame(&AdmitAgentArgs { agent: agent.name.clone(), digest: agent.digest() });
    let facts = crate::types::CoreFacts { called_by: Some(&SCOUTS), ..bed.facts() };
    tapped_admission(&bed.cx(person("ann"), "admit"), &bed.store.snapshot(), &args, &facts)
}

#[test]
fn an_install_a_body_made_names_no_installer_and_its_agent_is_not_tapped() {
    assert_eq!(admitted(&installed(false)).err().map(|r| r.word), Some(core_pack::words::AGENT_NOT_TAPPED), "a give a body carried names no installer");
    let tapped = admitted(&installed(true)).expect("a give of a person's own hand names the installer");
    assert_eq!(tapped.signer, person("ann"), "the installer signs the admission");
}
