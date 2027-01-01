//! The same agent definition can return with fewer declared powers.

use super::{Act, Example};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::{
    ADMIT_AGENT, ActInput, AdmitAgentArgs, AgentBrought, Answer, BodyForm, ContentHash, CoreCalls, Declaration,
    EffectDecl, GrantAsked, InnerCall, Undo, VerbDecl, Version,
};
use proofs_host::openings::plain;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const PACK: Name = Name::new("scouts");

pub const ADMIT: Name = Name::new("scouts.admit");

pub const WIDEN: Name = Name::new("scouts.widen");
pub const READER: Name = Name::new("scouts.reader");
pub const WRITER: Name = Name::new("scouts.writer");
const EFFECT_SCOUTS: Name = Name::new("scouts.scouts");
const GRANT_GIVE: Name = Name::new("grant.give");
const UNREADABLE: Name = Name::new("scouts.unreadable");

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
        VerbDecl::write(
            ADMIT,
            Name::new("scouts.agent"),
            Name::new("scouts.person"),
            class.clone(),
            Undo::Unstated,
            &[EFFECT_SCOUTS],
        ),
        VerbDecl::write(
            WIDEN,
            Name::new("scouts.widen_args"),
            Name::new("scouts.nothing"),
            class,
            Undo::Unstated,
            &[EFFECT_SCOUTS],
        ),
    ];
    d.words.error_words = vec![UNREADABLE];
    // The pack is on the way of every nested call: it asks for the power of each verb it calls.
    d.grant_asked = GrantAsked { powers: [ADMIT, WIDEN, powers::INVITE, GRANT_GIVE].into_iter().collect() };
    d.agents = agents();
    d
}

pub fn digest_of(agent: &Name) -> ContentHash {
    agents()
        .into_iter()
        .find(|a| &a.name == agent)
        .expect("an agent of the pack")
        .digest()
}

pub(super) fn body_of(declaration: Declaration) -> Example {
    Example(declaration, call)
}

fn unreadable<E>(_: E) -> Refusal {
    Refusal::new(UNREADABLE, "the bytes do not read as their form")
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(unreadable)?;
    postcard::from_bytes(&frame.args).map_err(unreadable)
}

fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, form: &T) -> Result<Answer, Refusal> {
    match core.call_verb(verb, &plain(form).encode()) {
        InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => {
            Err(Refusal::new(UNREADABLE, "the answer of an inner act that is done is not at hand"))
        }
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

fn call(Act { name, input, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
    if name == &ADMIT {
        let (agent, digest): (Name, ContentHash) = args(input)?;
        return nested(core, &ADMIT_AGENT, &AdmitAgentArgs { agent, digest });
    }
    let (agent, power): (PersonId, Name) = args(input)?;
    let give = Give::new(Holder::person(agent), None, [power].into_iter().collect(), Reach::Vault, GrantKind::Ordinary);
    nested(core, &GRANT_GIVE, &give)
}
