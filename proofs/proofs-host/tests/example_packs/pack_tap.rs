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
