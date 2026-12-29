//! The door of the own-hand mark: the pack tap takes an installer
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

/// B3 (good defaults, 28 Dec 2026): an agent made from a definition inside a person's own act (`pack.admit_agent_of_act`)
/// holds the engine's resident agent role, `delegate`, at the admission's place, beside its bound's own Grant (at the
/// whole vault, with no role, as before). The role Grant names no power of its own: the role table and the packs'
/// presets give them.
#[test]
fn an_agent_admitted_in_a_persons_act_holds_the_delegate_role_at_its_place_beside_its_bound() {
    use core_decls::grant::{Give, Reach, powers, roles};
    let bed = installed(true);
    let bound: std::collections::BTreeSet<Name> = [powers::READ].into_iter().collect();
    let asked = core_pack_api::AdmitOfActArgs {
        agent: Name::new("scouts.def_resident"),
        digest: core_pack_api::ContentHash::of(b"the saved version"),
        label: "A resident".into(),
        grant: GrantAsked { powers: bound.clone() },
    };
    let facts = crate::types::CoreFacts { called_by: Some(&SCOUTS), ..bed.facts() };
    let tapped = super::act_admission(&bed.cx(person("ann"), "agentdef.admit"), &bed.store.snapshot(), &frame(&asked), &facts)
        .expect("the Owner's own act admits the agent");
    let gives: Vec<Give> = tapped
        .acts
        .iter()
        .filter(|act| act.kind == core_grant::act_kinds::GIVE)
        .map(|act| postcard::from_bytes(&act.payload).expect("a give's payload"))
        .collect();
    assert_eq!(gives.len(), 2, "the bound's Grant and the role Grant");
    let holder = Holder::person(tapped.person);
    assert!(gives.iter().all(|g| g.holder == holder), "both are the agent's");
    assert!(
        gives.iter().any(|g| g.role.is_none() && g.reach == Reach::Vault && g.powers == bound),
        "the bound's Grant stands as before: its powers at the whole vault, with no role"
    );
    assert!(
        gives.iter().any(|g| g.role == Some(roles::DELEGATE) && g.reach == Reach::At(place()) && g.powers.is_empty()),
        "the delegate role at the admission's place, naming no power of its own"
    );
}
