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
/// The entry that hears a change of a person's row (the job, and the verb only the core calls).
const HEARD: Name = Name::new("makers.heard");
/// The pack's own table: one row for each person whose row it heard change, with the last change.
const SEEN: Name = Name::new("makers.seen");

type Asked = (String, String, String, Vec<Name>);

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: MADE, guarded: false }];
    d.verbs = vec![VerbDecl::write(ADMIT, Name::new("makers.asked"), Name::new("makers.person"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[MADE])];
    d.words.error_words = vec![UNREADABLE];
    d.grant_asked = GrantAsked { powers: [ADMIT, powers::INVITE, powers::WORK, powers::READ].into_iter().collect() };
    d.kinds = vec![core_pack_api::rows::store::KindDecl::new(SEEN, SEEN, core_pack_api::rows::store::Shape::Table)];
    d.hears = vec![Name::new("people.person")];
    d.jobs = vec![core_pack_api::decls::schedule::JobDecl::hearing(HEARD).under_power(powers::WORK)];
    d.verbs.push(VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..VerbDecl::write(HEARD, Name::new("makers.heard_changes"), Name::new("makers.count"), Name::new("checkin.class.standing_grant_work"), Undo::Unstated, &[MADE]) });
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![ADMIT] }];
    d
}

struct Makers(Declaration);

impl CompiledBody for Makers {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the bytes do not read as their form");
        if name == &HEARD {
            let heard = core_pack_api::HeardChanges::read(input)?;
            let mut batch = core_pack_api::rows::store::Batch::new();
            for change in &heard.changes {
                batch = batch.put(core_pack_api::rows::store::Draft::of(core_pack_api::rows::store::RowKey::new(SEEN, change.key.key.clone()), SEEN, cx.place, &format!("{:?}", change.how)));
            }
            // For the door of "only inside a person's own act": the entry, an act the pack started itself, asks for
            // an admission too, and keeps the word it got under the key `admit`.
            let asked = AdmitOfActArgs { agent: Name::new("makers.by_its_job"), digest: ContentHash::of(b"Made by the job."), label: "By its job".into(), grant: GrantAsked { powers: [powers::READ].into_iter().collect() } };
            let word = match core.call_verb(&ADMIT_AGENT_OF_ACT, &ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode()) {
                InnerCall::Refused(refusal) => refusal.word.as_str().to_string(),
                other => format!("{other:?}"),
            };
            batch = batch.put(core_pack_api::rows::store::Draft::of(core_pack_api::rows::store::RowKey::new(SEEN, b"admit".to_vec()), SEEN, cx.place, &word));
            return Ok(Answer { batch, ..Answer::default() });
        }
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
/// may invite still gives no power past their own, refused before any ask is opened. Nothing is admitted.
#[test]
fn an_admission_inside_an_act_is_never_stronger_than_the_callers_invite() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(vault_place()));
    let member = refused(vault.call_as(&bob.key, ADMIT, &asked("drafter", "Drafts.", &[powers::READ]), vault_place()));
    assert!(member.word == Name::new("grant.missing_power") && member.why.contains("people.invite"), "the nested admission is judged under people.invite: {member}");
    vault.give(Holder::person(bob.person), None, &[powers::INVITE, ADMIT, powers::READ], Reach::Vault);
    // Judged before its ask: no ask shows a Grant past the caller's.
    let past = refused(vault.call_as(&bob.key, ADMIT, &asked("eraser", "Erases.", &[powers::READ, powers::ERASE]), vault_place()));
    assert!(past.word == Name::new("gate.outside_the_place") && past.why.contains("memory.erase"), "no power past the caller's: {past}");
    assert!(vault.open_asks().is_empty(), "and no ask was opened");
    assert!(agents(&mut vault).is_empty(), "nothing was admitted");
}

/// What the pack heard of a person's row: the last change, by the person's key.
fn heard_of(vault: &mut Vault, person: PersonId) -> Vec<String> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == SEEN && key.key.ends_with(&person.0.to_stored())).filter_map(|(_, row)| row.read::<String>()).collect()
}

/// The pack hears its agent's removal with what the core already has (need ADEF-NEW-6, last part): it names
/// `people.person` in `hears` with a job that hears; it is told the agent's row was written at the admission, and
/// changed when the Owner puts the agent out.
#[test]
fn the_pack_hears_the_removal_of_the_agent_it_admitted() {
    let mut vault = vault();
    let agent: PersonId = decode(&done(vault.owner_answer(ADMIT, &asked("drafter", "Drafts.", &[powers::READ]), vault_place()), &ADMIT).0);
    let _ = vault.ticks_and_refusals(3);
    let before = heard_of(&mut vault, agent);
    let out = vault.owner_answer(core_gate::core_body::part_b::people::PUT_OUT, &core_gate::core_body::part_b::people::PutOutArgs { person: agent, how: core_people::acts::PutOutHow::Remove }, vault_place());
    vault.done_or_confirmed(out, &core_gate::core_body::part_b::people::PUT_OUT);
    vault.ticks(4);
    assert_eq!((before, heard_of(&mut vault, agent)), (vec!["Written".to_string()], vec!["Changed".to_string()]), "told of the admission, then of the removal");
}

/// The ask of a person's admission shows what its yes admits (need ADEF-NEW-6): the agent, the digest of the
/// version, its label and its Grant, as the act names them.
#[test]
fn the_ask_of_an_admission_inside_an_act_shows_the_versions_digest_label_and_grant() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(vault_place()));
    vault.give(Holder::person(bob.person), None, &[powers::INVITE, ADMIT, powers::READ], Reach::Vault);
    let answer = vault.call_as(&bob.key, ADMIT, &asked("reader", "Reads.", &[powers::READ]), vault_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let shown: Vec<Option<AdmitOfActArgs>> = vault.open_asks().into_iter().map(|ask| ask.admits).collect();
    let admits = AdmitOfActArgs { agent: Name::new("makers.reader"), digest: ContentHash::of(b"Reads."), label: "The reader".to_string(), grant: GrantAsked { powers: [powers::READ].into_iter().collect() } };
    assert_eq!(shown, vec![Some(admits)], "the one ask shows the agent, the version's digest, its label and its Grant");
}

/// The other side of "only inside a person's own act" (the reading of c-gate-22, MED 4): the pack's own entry that
/// hears, an act the pack started itself, asks for an admission when it is told of a person let in. It is refused
/// `pack.agent_not_tapped` and nobody is admitted.
#[test]
fn an_admission_asked_in_an_act_the_pack_started_itself_is_refused() {
    let mut vault = vault();
    let _bob = vault.let_in("Bob", Some(vault_place()));
    let _ = vault.ticks_and_refusals(3);
    let rows = vault.stored_rows();
    vault.reopen();
    let words: Vec<String> = rows.into_iter().filter(|(key, _)| key.table == SEEN && key.key == b"admit").filter_map(|(_, row)| row.read::<String>()).collect();
    assert_eq!(words, vec![core_pack::words::AGENT_NOT_TAPPED.as_str().to_string()], "the entry that hears was refused the admission");
    assert!(agents(&mut vault).is_empty(), "nobody was admitted");
}

/// The other side of "signed with that person's key" (the reading of c-gate-22, MED 4): a member who may invite
/// admits an agent inside their own act, and the Owner says yes to its ask. The member's key is on a device of
/// their own, not kept on this machine: the admission is refused `gate.no_key_here`, no other key (the Owner's, the
/// machine's) signs it in their place, and nobody is admitted.
#[test]
fn a_members_admission_is_signed_with_no_key_but_the_members() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(vault_place()));
    vault.give(Holder::person(bob.person), None, &[powers::INVITE, ADMIT, powers::READ], Reach::Vault);
    let answer = vault.call_as(&bob.key, ADMIT, &asked("reader", "Reads.", &[powers::READ]), vault_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.iter().any(|r| r.word == Name::new("gate.no_key_here") && r.why.contains("admits the agent")), "refused for the member's key: {refusals:?}");
    assert!(agents(&mut vault).is_empty(), "nobody was admitted");
}
