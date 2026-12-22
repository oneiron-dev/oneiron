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

/// What the pack heard of a person's row: the last change, by the person's key.
fn heard_of(vault: &mut Vault, person: PersonId) -> Vec<String> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == SEEN && key.key.ends_with(&person.0.to_stored())).filter_map(|(_, row)| row.read::<String>()).collect()
}
