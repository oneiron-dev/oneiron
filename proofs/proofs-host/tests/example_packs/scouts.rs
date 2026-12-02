//! The example pack `scouts`, built from a pack's seat: it names `core-pack-api` and nothing else of the core.
//!
//! It BRINGS TWO AGENTS (the pack tap): a reader and a writer, each with its definition and the Grant it declares.
//! The Owner's install of the pack names both; its body then admits one of them by a nested call of the core's
//! `pack.admit_agent`, with no key of its own. It also tries to widen an admitted agent's Grant by a nested
//! `grant.give`, which the tap does not cover.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ADMIT_AGENT, ActContext, ActInput, AdmitAgentArgs, AgentBrought, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, GrantAsked,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const PACK: Name = Name::new("scouts");
/// A write: admits one agent the pack brings. Input: the agent's name and the digest of its definition. Output: the
/// agent's id.
pub const ADMIT: Name = Name::new("scouts.admit");
/// A write: gives an admitted agent one more power at the vault by a nested `grant.give`. Input: the agent and the
/// power.
pub const WIDEN: Name = Name::new("scouts.widen");
pub const READER: Name = Name::new("scouts.reader");
pub const WRITER: Name = Name::new("scouts.writer");
const EFFECT_SCOUTS: Name = Name::new("scouts.scouts");
const GRANT_GIVE: Name = Name::new("grant.give");
const UNREADABLE: Name = Name::new("scouts.unreadable");

/// The agents the pack brings: a reader that reads, and a writer that reads and writes.
pub fn agents() -> Vec<AgentBrought> {
    let agent = |name: Name, label: &str, definition: &str, powers: &[Name]| AgentBrought {
        name,
        label: label.to_string(),
        definition: definition.to_string(),
        grant: GrantAsked { powers: powers.iter().cloned().collect() },
    };
    vec![
        agent(READER, "Reader", "Reads the notes of the vault and answers questions about them.", &[powers::READ]),
        agent(WRITER, "Writer", "Drafts notes from what the reader found.", &[powers::READ, powers::WORK]),
    ]
}

pub fn declaration() -> Declaration {
    let class = Name::new("checkin.class.reversible_work");
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT_SCOUTS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(ADMIT, Name::new("scouts.agent"), Name::new("scouts.person"), class.clone(), Undo::Unstated, &[EFFECT_SCOUTS]),
        VerbDecl::write(WIDEN, Name::new("scouts.widen_args"), Name::new("scouts.nothing"), class, Undo::Unstated, &[EFFECT_SCOUTS]),
    ];
    d.words.error_words = vec![UNREADABLE];
    // The pack is on the way of every nested call: it asks for the power of each verb it calls.
    d.grant_asked = GrantAsked { powers: [ADMIT, WIDEN, powers::INVITE, GRANT_GIVE].into_iter().collect() };
    d.agents = agents();
    d
}

/// The digest of one of the pack's agents, as the install act names it.
pub fn digest_of(agent: &Name) -> ContentHash {
    agents().into_iter().find(|a| &a.name == agent).expect("an agent of the pack").digest()
}

pub fn body() -> Scouts {
    Scouts(declaration())
}

/// The body compiled with another declaration of the pack (a later version).
pub fn body_of(declaration: Declaration) -> Scouts {
    Scouts(declaration)
}

pub struct Scouts(Declaration);

fn unreadable<E>(_: E) -> Refusal {
    Refusal::new(UNREADABLE, "the bytes do not read as their form")
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(unreadable)?;
    postcard::from_bytes(&frame.args).map_err(unreadable)
}

fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, form: &T) -> Result<Answer, Refusal> {
    let input = ActInput { args: postcard::to_allocvec(form).expect("plain data"), ..ActInput::default() }.encode();
    match core.call_verb(verb, &input) {
        InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(UNREADABLE, "the answer of an inner act that is done is not at hand")),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

impl CompiledBody for Scouts {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &ADMIT {
            let (agent, digest): (Name, ContentHash) = args(input)?;
            return nested(core, &ADMIT_AGENT, &AdmitAgentArgs { agent, digest });
        }
        let (agent, power): (PersonId, Name) = args(input)?;
        let give = Give::new(Holder::person(agent), None, [power].into_iter().collect(), Reach::Vault, GrantKind::Ordinary);
        nested(core, &GRANT_GIVE, &give)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
