//! The pack tap (one act per pack names its agents, each shown with its definition), through the base host in a
//! rooted vault, with the example pack [`scouts`], which brings two agents.

use super::scouts::{self, ADMIT, READER, WIDEN, WRITER, digest_of};
use super::vault_place;
use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ADMIT_AGENT, AGENTS_BROUGHT, ActContext, ActInput, AdmitAgentArgs, AgentOnScreen, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_pack_api::base::register::Refusal;
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeSet;

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(scouts::declaration(), scouts::body()));
    vault.install(&scouts::declaration());
    vault.never_ask_for_reversible_work();
    vault
}

/// The permissions screen of a declaration, as the Owner reads it before he signs its install or upgrade.
fn screen(vault: &mut Vault, declaration: &Declaration) -> Vec<AgentOnScreen> {
    let answer = vault.owner_frame(AGENTS_BROUGHT, ActInput { args: declaration.encode(), ..ActInput::default() }, vault_place());
    decode(&done(answer, &AGENTS_BROUGHT).0)
}

fn roster(vault: &mut Vault) -> Vec<(PersonId, PersonKind)> {
    vault.owner::<_, WhoIsIn>(Name::new("people.read"), &(), vault_place()).people
}

/// The powers every Grant the person holds gives them.
fn powers_of(vault: &mut Vault, person: PersonId) -> BTreeSet<Name> {
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
    shown.grants.into_iter().filter(|(g, _)| g.holder == Holder::person(person)).flat_map(|(g, _)| g.powers).collect()
}

fn admit(vault: &mut Vault, agent: Name, digest: ContentHash) -> core_gate::types::CallAnswer {
    vault.owner_answer(ADMIT, &(agent, digest), vault_place())
}

#[test]
fn the_owner_sees_every_agent_a_pack_brings_with_its_digest_grant_and_definition_before_he_signs_its_install() {
    let mut vault = Vault::open(Build::default().with_pack(scouts::declaration(), scouts::body()));
    let lines = screen(&mut vault, &scouts::declaration());
    let seen: Vec<(Name, ContentHash, Vec<Name>, bool)> = lines.iter().map(|l| (l.name.clone(), l.digest, l.powers.clone(), l.tapped_before)).collect();
    assert_eq!(
        seen,
        vec![(READER, digest_of(&READER), vec![powers::READ], false), (WRITER, digest_of(&WRITER), vec![powers::READ, powers::WORK], false)],
        "both agents, each by its digest and with the Grant it declares, none tapped before the install"
    );
    assert_eq!(lines[0].definition, scouts::agents()[0].definition, "the definition opens on the screen");
    vault.install(&scouts::declaration());
    assert!(screen(&mut vault, &scouts::declaration()).iter().all(|l| l.tapped_before), "the install's act tapped them");
}

#[test]
fn after_the_owners_install_names_them_a_body_admits_an_agent_with_no_key_of_its_own_and_exactly_its_declared_grant() {
    let mut vault = vault();
    let before = roster(&mut vault);
    let agent: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    let added: Vec<_> = roster(&mut vault).into_iter().filter(|p| !before.contains(p)).collect();
    assert_eq!(added, vec![(agent, PersonKind::Agent)], "one more person, the agent the body was answered");
    assert_eq!(powers_of(&mut vault, agent), [powers::READ, powers::WORK].into_iter().collect(), "the Grant its declaration declares, no other");
    // The second agent the same act named goes the same way, with no second tap.
    let reader: PersonId = decode(&done(admit(&mut vault, READER, digest_of(&READER)), &ADMIT).0);
    assert_eq!(powers_of(&mut vault, reader), [powers::READ].into_iter().collect());
    assert!(vault.open_asks().is_empty(), "no ask was opened for either admission");
}

#[test]
fn a_body_cannot_admit_an_agent_the_install_did_not_name_nor_one_whose_definition_changed() {
    let mut vault = vault();
    let before = roster(&mut vault);
    let stranger = refused(admit(&mut vault, Name::new("scouts.stranger"), digest_of(&READER)));
    assert_eq!(stranger.word, Name::new("pack.agent_not_tapped"), "{stranger:?}");
    let changed = refused(admit(&mut vault, READER, ContentHash::of(b"another definition")));
    assert_eq!(changed.word, Name::new("pack.agent_not_tapped"), "{changed:?}");
    assert_eq!(roster(&mut vault), before, "nobody was let in");
}

#[test]
fn a_wider_grant_for_an_admitted_agent_is_still_refused_no_key_here() {
    let mut vault = vault();
    let agent: PersonId = decode(&done(admit(&mut vault, READER, digest_of(&READER)), &ADMIT).0);
    let wider = refused(vault.owner_answer(WIDEN, &(agent, powers::WORK), vault_place()));
    assert_eq!(wider.word, Name::new("gate.no_key_here"), "{wider:?}");
    assert_eq!(powers_of(&mut vault, agent), [powers::READ].into_iter().collect());
}

/// The tap's give again reads what the agent holds NOW. The admitted agent holds
/// its declared Grant, and the Owner gives it one other power by hand, in the admission's form. A second admission
/// takes the hand Grant back and gives no second declared Grant beside the one that stands.
#[test]
fn a_second_admission_gives_no_declared_grant_beside_one_that_stands() {
    let mut vault = vault();
    let agent: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    vault.give(Holder::person(agent), None, &[Name::new("grant.show")], core_pack_api::decls::grant::Reach::Vault);
    let _ = admit(&mut vault, WRITER, digest_of(&WRITER));
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
    let declared = shown.grants.iter().filter(|(g, _)| g.holder == Holder::person(agent) && g.powers.contains(&powers::READ)).count();
    assert_eq!(declared, 1, "one declared Grant stands, never two");
}

/// The other half of the give again: the Owner took the admission's declared Grant back and gave the agent one other
/// power by hand, in the admission's form. A second admission takes the hand Grant back and gives nothing again (the
/// agent held no declared power in it): the agent ends holding no power, and the Owner's narrowing stands.
#[test]
fn a_second_admission_after_the_owner_took_the_declared_grant_back_gives_no_power_again() {
    let mut vault = vault();
    let agent: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    let standing = |vault: &mut Vault| -> Vec<core_grant::Grant> {
        let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
        shown.grants.into_iter().filter(|(g, state)| g.holder == Holder::person(agent) && *state == core_grant::GrantState::Standing).map(|(g, _)| g).collect()
    };
    let [declared] = standing(&mut vault).try_into().expect("the one declared Grant");
    let taken = vault.owner_answer(Name::new("grant.take_back"), &core_grant::fold::TakeBack { grant: declared.id }, vault_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(Holder::person(agent), None, &[Name::new("grant.show")], core_pack_api::decls::grant::Reach::Vault);
    done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT);
    let left: Vec<BTreeSet<Name>> = standing(&mut vault).into_iter().map(|grant| grant.powers).collect();
    assert!(left.is_empty(), "the hand Grant is taken back and no declared power is given again: {left:?}");
}

#[test]
fn only_the_body_of_the_pack_that_brings_an_agent_admits_it() {
    let mut vault = vault();
    let direct = refused(vault.owner_answer(ADMIT_AGENT, &AdmitAgentArgs { agent: READER, digest: digest_of(&READER) }, vault_place()));
    assert_eq!(direct.word, Name::new("pack.agent_not_tapped"), "{direct:?}");
}

#[test]
fn an_upgrade_that_brings_a_new_or_changed_agent_shows_it_untapped_and_its_body_cannot_admit_it_yet() {
    let mut vault = vault();
    let mut upgrade = scouts::declaration();
    upgrade.version = Version::new(0, 2, 0);
    upgrade.agents[1].definition.push_str(" It also files them.");
    let mut mapper = upgrade.agents[0].clone();
    (mapper.name, mapper.label) = (Name::new("scouts.mapper"), "Mapper".to_string());
    upgrade.agents.push(mapper.clone());
    let tapped: Vec<(Name, bool)> = screen(&mut vault, &upgrade).into_iter().map(|l| (l.name, l.tapped_before)).collect();
    assert_eq!(tapped, vec![(mapper.name.clone(), false), (READER, true), (WRITER, false)], "the new agent and the changed one ask the upgrade's tap");
    let not_yet = refused(admit(&mut vault, mapper.name.clone(), mapper.digest()));
    assert_eq!(not_yet.word, Name::new("pack.agent_not_tapped"), "{not_yet:?}");
}

#[test]
fn one_install_act_admits_each_agent_it_named_once() {
    let mut vault = vault();
    let before = roster(&mut vault);
    let agent: PersonId = decode(&done(admit(&mut vault, READER, digest_of(&READER)), &ADMIT).0);
    let again = refused(admit(&mut vault, READER, digest_of(&READER)));
    assert_eq!(again.word, Name::new("pack.agent_admitted_already"), "{again:?}");
    let added: Vec<_> = roster(&mut vault).into_iter().filter(|p| !before.contains(p)).collect();
    assert_eq!(added, vec![(agent, PersonKind::Agent)], "one person for the agent, never a second");
}

/// The example pack `porter`: its one verb installs the declaration it is handed by a nested call of `pack.install`.
const PORTER: Name = Name::new("porter");
const PORTER_INSTALL: Name = Name::new("porter.install");
const PORTER_UNREADABLE: Name = Name::new("porter.unreadable");

fn porter() -> Declaration {
    let mut d = Declaration::new(PORTER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: Name::new("porter.porter"), guarded: false }];
    let class = Name::new("checkin.class.reversible_work");
    d.verbs = vec![VerbDecl::write(PORTER_INSTALL, Name::new("porter.declaration"), Name::new("porter.nothing"), class, Undo::Unstated, &[Name::new("porter.porter")])];
    d.words.error_words = vec![PORTER_UNREADABLE];
    d.grant_asked = GrantAsked { powers: [core_pack::verbs::INSTALL].into_iter().collect() };
    d
}

struct Porter;

impl CompiledBody for Porter {
    fn pin(&self) -> Pin {
        porter().pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(PORTER_UNREADABLE, "the bytes do not read as a frame"))?;
        match core.call_verb(&core_pack::verbs::INSTALL, &ActInput { args: frame.args, ..ActInput::default() }.encode()) {
            InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
            InnerCall::Refused(refusal) => Err(refusal),
            _ => Err(Refusal::new(PORTER_UNREADABLE, "the nested install did not end at once")),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn an_install_a_body_made_inside_the_owners_act_names_no_agent_its_body_may_admit() {
    let mut vault = Vault::open(Build::default().with_pack(scouts::declaration(), scouts::body()).with_pack(porter(), Porter));
    vault.install(&porter());
    vault.never_ask_for_reversible_work();
    let before = roster(&mut vault);
    // The install act names the declaration's hash and is signed: a body holds no key, and the Owner's key signs only
    // what his own hand made. The catalogue also records the tap only for an install no body called.
    let nested = refused(vault.owner_frame(PORTER_INSTALL, ActInput { args: scouts::declaration().encode(), ..ActInput::default() }, vault_place()));
    assert_eq!(nested.word, Name::new("gate.no_key_here"), "{nested:?}");
    vault.tick_after(100);
    assert!(!screen(&mut vault, &scouts::declaration()).iter().any(|l| l.tapped_before), "no declaration of scouts came into force");
    assert_eq!(refused(admit(&mut vault, READER, digest_of(&READER))).word, Name::new("gate.no_such_verb"), "its body runs no verb");
    assert_eq!(roster(&mut vault), before, "nobody was let in");
}
