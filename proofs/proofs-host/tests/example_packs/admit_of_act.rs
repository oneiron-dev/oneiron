//! Need ADEF-NEW-6 through the base host in a rooted vault: the example pack `makers` makes an agent from a definition
//! a person hands in after the install, which no declaration brings, by the core's `pack.admit_agent_of_act` inside
//! that person's own act. Its body holds no key; the Gate signs the admission and the give with the person's key.

use super::vault_place;
use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::store::View;
use core_pack_api::{ADMIT_AGENT_OF_ACT, ActContext, ActInput, AdmitOfActArgs, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeSet;

const PACK: Name = Name::new("makers");
/// A write: makes one agent. Input: its name under the pack's, its definition, its label, its powers.
const ADMIT: Name = Name::new("makers.admit");
const MADE: Name = Name::new("makers.made");
const UNREADABLE: Name = Name::new("makers.unreadable");

type Asked = (String, String, String, Vec<Name>);

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: MADE, guarded: false }];
    d.verbs = vec![VerbDecl::write(ADMIT, Name::new("makers.asked"), Name::new("makers.person"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[MADE])];
    d.words.error_words = vec![UNREADABLE];
    d.grant_asked = GrantAsked { powers: [ADMIT, powers::INVITE].into_iter().collect() };
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![ADMIT] }];
    d
}

struct Makers(Declaration);

impl CompiledBody for Makers {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the bytes do not read as their form");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let (name, definition, label, powers): Asked = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        let agent = Name::parse(&format!("makers.{name}")).map_err(|_| unreadable())?;
        let asked = AdmitOfActArgs { agent, digest: ContentHash::of(definition.as_bytes()), label, grant: GrantAsked { powers: powers.into_iter().collect() } };
        let input = ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode();
        match core.call_verb(&ADMIT_AGENT_OF_ACT, &input) {
            InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Err(unreadable()),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), Makers(declaration())));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn asked(name: &str, definition: &str, powers: &[Name]) -> Asked {
    (name.to_string(), definition.to_string(), format!("The {name}"), powers.to_vec())
}

fn agents(vault: &mut Vault) -> Vec<PersonId> {
    let who: WhoIsIn = vault.owner(Name::new("people.read"), &(), vault_place());
    who.people.into_iter().filter(|(_, kind)| *kind == PersonKind::Agent).map(|(person, _)| person).collect()
}

fn powers_of(vault: &mut Vault, person: PersonId) -> BTreeSet<Name> {
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
    shown.grants.into_iter().filter(|(g, _)| g.holder == Holder::person(person)).flat_map(|(g, _)| g.powers).collect()
}

/// The promise of ADEF-NEW-6: the Owner's own act of a verb of the pack makes ONE agent from a definition he hands
/// in after the install, with exactly the Grant the act names, the pack's body holding no key. The same version is
/// admitted once (`pack.agent_admitted_already`); another version is another agent.
#[test]
fn a_persons_own_act_admits_one_agent_from_a_definition_saved_after_the_install_once() {
    let mut vault = vault();
    let drafter = asked("drafter", "Drafts notes from what it is told.", &[powers::READ, powers::WORK]);
    let agent: PersonId = decode(&done(vault.owner_answer(ADMIT, &drafter, vault_place()), &ADMIT).0);
    assert_eq!(agents(&mut vault), vec![agent], "one agent is in");
    assert_eq!(powers_of(&mut vault, agent), [powers::READ, powers::WORK].into_iter().collect(), "with exactly the Grant the act names");
    assert_eq!(refused(vault.owner_answer(ADMIT, &drafter, vault_place())).word, Name::new("pack.agent_admitted_already"));
    let second: PersonId = decode(&done(vault.owner_answer(ADMIT, &asked("drafter", "Drafts notes, shorter.", &[powers::READ]), vault_place()), &ADMIT).0);
    assert!(second != agent && agents(&mut vault).len() == 2, "another version is another agent");
}

/// Never stronger than the core's invite: a member who may not add an agent member admits none, and a person who
/// may invite still gives no power past their own. Nothing is admitted.
#[test]
fn an_admission_inside_an_act_is_never_stronger_than_the_callers_invite() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(vault_place()));
    let member = refused(vault.call_as(&bob.key, ADMIT, &asked("drafter", "Drafts.", &[powers::READ]), vault_place()));
    assert!(member.word == Name::new("grant.missing_power") && member.why.contains("people.invite"), "the nested admission is judged under people.invite: {member}");
    vault.give(Holder::person(bob.person), None, &[powers::INVITE, ADMIT, powers::READ], Reach::Vault);
    // A person's admission of an agent asks the Owner; confirmed, it is refused at its resume.
    let answer = vault.call_as(&bob.key, ADMIT, &asked("eraser", "Erases.", &[powers::READ, powers::ERASE]), vault_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.iter().any(|r| r.word == Name::new("gate.outside_the_place") && r.why.contains("memory.erase")), "no power past the caller's: {refusals:?}");
    assert!(agents(&mut vault).is_empty(), "nothing was admitted");
}
